//! lazer's gameplay HUD (`osu_lazer::hud`) in a play: the host side of its feed.
//!
//! Under Presentation=Lazer and an Argon or Triangles skin the play draws `HUDOverlay` as lazer builds it instead of the legacy
//! HUD of `hud.rs`. The fonts and textures load once per session ([`LazerHud::load`], kept in the `Kit`); each play builds only
//! the node tree of its HUD ([`LazerHud::begin_play`] drops the last one). The HUD is built again when the judge forgets
//! (instant restart, seek) or is replaced (a difficulty change), which `Judging::hud_epoch` tells.
//!
//! The tree lives in window pixels under lazer's `ScalingContainer` (1366x768 target); the play's `Scene` gets the HUD after the
//! playfield and the cursor, and the practice read-outs of `hud.rs` after that.

use crate::input::{InputFrame, Judging};
use crate::legacy::overlay::KeyOverlay;
use crate::legacy::BuiltinHud;
use crate::mod_extras::ModExtras;
use crate::playfield::Playfield;
use osu_core::Mods;
use osu_lazer::hud::counter_text::CounterStores;
use osu_lazer::hud::fonts::CounterFonts;
use osu_lazer::hud::legacy::{LegacyHudConfig, LegacyHudSkin, LegacySkinSource, SkinAnimation, SkinImage};
use osu_lazer::hud::overlay::HudConfig;
use osu_lazer::hud::mods::HudMod;
use osu_lazer::hud::{Hud, HudFrame, HudJudgement, HudSetup, HudSkin, HudTextures, KeyState};
use osu_lazer::song_select::host::{container, scaling_content, set_scaling, ui_scale};
use osu_render::{FontStore, Scene, UiImage};
use osu_ui::{v2, Anchor, ClockId, EmitOptions, Emitter, NodeId, Tree, Vec2};
use std::cell::RefCell;
use std::collections::{HashMap, VecDeque};
use std::path::Path;
use std::sync::Arc;

/// `OsuHitObject.OBJECT_RADIUS`
const OBJECT_RADIUS: f32 = 64.0;
/// The leaderboard row of a player who is not logged in (`APIAccess.LocalUser` offline).
pub(crate) const GUEST: &str = "Guest";

/// Which HUD a play draws: lazer's, with the layout of the skin, or the app's own legacy one (`None`).
///
/// `presentation` is the player's choice; `legacy_skin` is true when a skin of image files is loaded; `skin_choice` is the skin
/// setting (`--skin`). Stable presentation keeps the app's own HUD; a file skin gets lazer's `LegacySkin` layout.
pub fn choose(presentation: crate::settings::Presentation, legacy_skin: bool, skin_choice: Option<&str>) -> Option<HudSkin> {
    if presentation != crate::settings::Presentation::Lazer {
        return None;
    }
    if legacy_skin {
        return Some(HudSkin::Legacy);
    }
    Some(match crate::legacy::builtin_hud(skin_choice)? {
        BuiltinHud::Argon => HudSkin::Argon,
        BuiltinHud::Triangles => HudSkin::Triangles,
    })
}

/// A file skin's pictures as lazer's HUD or playfield draws them, with the glyph stores that still go into its tree.
pub(crate) type FileSkin<S> = (S, Vec<(u32, osu_render::FontStore)>);

/// The skin chain of a file skin as the HUD reads it (`ISkinSource` over `DefaultLegacySkin` and the user's skin).
/// Shared (`Arc`) so one opened skin serves a play's legacy load, HUD and playfield.
///
/// Successful probes are remembered for the rest of the reader (one `StackSource` per HUD/field load), byte-bounded:
/// the readers probe-then-consume the same pictures many times (`exists_in` then `texture_in` for the spinner and
/// cursor pieces, the circle fallback for all three main circles, animated probes then the frames), and each probe
/// used to decode the picture and evict it again. Only successes are cached: a missing or broken picture keeps the
/// stack's own negative answer and is re-asked exactly as before.
///
/// The cache holds `Weak` pixel references plus each picture's metadata, never the pixels themselves: a probe
/// whose pixels are still owned by an answer (`SkinImage`, the renderer's registry) is shared with no second
/// decode, but once those owners drop — after GPU upload with
/// `release_ui_pixels_after_upload(true)` — the pixels are freed instead of being retained beside the GPU atlas,
/// and a later probe simply decodes again. The stack's own decode-cache entry is still evicted per probe, as before.
pub(crate) struct StackSource {
    stack: Arc<osu_skin::SkinStack>,
    probes: RefCell<ProbeCache>,
}

/// One probed picture's metadata and a weak handle to its pixels (see [`StackSource`]).
struct ProbeEntry {
    name: String,
    file: String,
    source: u32,
    width: u32,
    height: u32,
    scale: f32,
    pixels: std::sync::Weak<[u8]>,
    /// `width * height * 4` at probe time: what the entry counted against the bound while it lived.
    bytes: usize,
}

/// Pictures one reader probed, by (layer, requested name): the layer is part of the key, so provider
/// order and the map skin's gate (checked before every lookup) are unchanged.
struct ProbeCache {
    entries: HashMap<(usize, String), ProbeEntry>,
    /// Insertion order, oldest first: what the bound evicts.
    order: VecDeque<(usize, String)>,
    bytes: usize,
}

/// The most decoded pixels one reader's probe cache retains (FIFO-evicted past this).
const PROBE_CACHE_MAX_BYTES: usize = 16 * 1024 * 1024;

impl StackSource {
    pub(crate) fn new(stack: Arc<osu_skin::SkinStack>) -> Self {
        StackSource { stack, probes: RefCell::new(ProbeCache { entries: HashMap::new(), order: VecDeque::new(), bytes: 0 }) }
    }

    fn image(t: &osu_skin::Texture) -> SkinImage {
        SkinImage { name: t.file.trim_end_matches(".png").to_string(), width: t.width, height: t.height, scale: t.scale, rgba: t.rgba.clone() }
    }

    /// Forgets every probed picture (called once a HUD/field load has taken what it drew from): the metadata
    /// goes, and with the weak handles the pixels are nobody's to retain here any more.
    pub(crate) fn clear_probes(&self) {
        let mut cache = self.probes.borrow_mut();
        cache.entries.clear();
        cache.order.clear();
        cache.bytes = 0;
    }

    /// The layer's decode of `name` (`None` when the layer may not answer, has no such picture, or it does not
    /// decode), from the probe cache when this reader asked before and the pixels are still alive elsewhere.
    fn probe(&self, layer: usize, name: &str) -> Option<Arc<osu_skin::Texture>> {
        if !self.stack.serves_textures(layer) {
            return None;
        }
        let key = (layer, name.to_string());
        let hit = {
            let cache = self.probes.borrow();
            cache.entries.get(&key).and_then(|e| {
                e.pixels.upgrade().map(|rgba| {
                    Arc::new(osu_skin::Texture { name: e.name.clone(), file: e.file.clone(), source: e.source, width: e.width, height: e.height, scale: e.scale, rgba })
                })
            })
        };
        if let Some(tex) = hit {
            return Some(tex);
        }
        // A miss, or a dead entry whose pixels were freed with their last owner: forget it and decode again.
        {
            let mut cache = self.probes.borrow_mut();
            if let Some(dead) = cache.entries.remove(&key) {
                cache.bytes -= dead.bytes;
            }
        }
        let tex = self.stack.layer(layer).texture(name).ok().flatten()?;
        self.cache_probe(key, &tex);
        Some(tex)
    }

    /// Remembers one successful decode in the bounded cache (a picture larger than the bound is not remembered)
    /// as metadata plus a weak pixel handle, and drops the stack's cache entry, as the probes always did: the
    /// caller's answer now holds the pixels, not this cache.
    fn cache_probe(&self, key: (usize, String), tex: &Arc<osu_skin::Texture>) {
        if tex.rgba.len() <= PROBE_CACHE_MAX_BYTES {
            let mut cache = self.probes.borrow_mut();
            if !cache.entries.contains_key(&key) {
                let entry = ProbeEntry { name: tex.name.clone(), file: tex.file.clone(), source: tex.source, width: tex.width, height: tex.height, scale: tex.scale, pixels: Arc::downgrade(&tex.rgba), bytes: tex.rgba.len() };
                cache.bytes += entry.bytes;
                cache.entries.insert(key.clone(), entry);
                cache.order.push_back(key);
                while cache.bytes > PROBE_CACHE_MAX_BYTES {
                    let Some(old) = cache.order.pop_front() else { break };
                    if let Some(evicted) = cache.entries.remove(&old) {
                        cache.bytes -= evicted.bytes;
                    }
                }
            }
        }
        self.stack.evict_texture(tex);
    }

    /// The numbered frames `name{sep}0`, ... through the probe cache, with the frame length `animation_in_layer`
    /// computes for these specs (`apply_config_frame_rate`: the layer's `AnimationFramerate`, else 1000/count;
    /// a single frame runs at 60 fps through the caller's default). `None` when frame 0 is absent, as the
    /// existence probe answered before (a plain picture is `texture_in`, never this).
    fn animation(&self, layer: usize, name: &str, sep: &str) -> Option<SkinAnimation> {
        let mut frames = Vec::new();
        let mut i = 0;
        while let Some(tex) = self.probe(layer, &format!("{name}{sep}{i}")) {
            frames.push(StackSource::image(&tex));
            i += 1;
        }
        if frames.is_empty() {
            return None;
        }
        let frame_length_ms = if frames.len() == 1 {
            1000.0 / 60.0
        } else {
            match self.stack.layer(layer).config().animation_framerate().filter(|r| *r > 0) {
                Some(rate) => (1000.0f32 / rate as f32) as f64,
                None => (1000.0f32 / frames.len() as f32) as f64,
            }
        };
        Some(SkinAnimation { frames, frame_length_ms })
    }
}

fn colour(c: osu_skin::Colour) -> osu_ui::Color4 {
    osu_ui::Color4::new(f32::from(c.r) / 255.0, f32::from(c.g) / 255.0, f32::from(c.b) / 255.0, f32::from(c.a) / 255.0)
}

impl LegacySkinSource for StackSource {
    fn version_in(&self, layer: usize) -> Option<f32> {
        // lazer: LegacyBeatmapSkin.cs LegacyBeatmapSkin.GetConfig: a map's skin never answers its version
        (!self.stack.is_map_layer(layer)).then(|| self.stack.layer(layer).config().version() as f32)
    }

    fn layers(&self) -> usize {
        self.stack.layers().len()
    }

    fn texture_in(&self, layer: usize, name: &str) -> Option<SkinImage> {
        // lazer: `BeatmapSkinProvidingContainer.AllowTextureLookup`: the map layer answers only with `BeatmapSkins` on
        // (`probe` checks the gate); the answer's pixels are shared with the probe cache while they live.
        self.probe(layer, name).map(|t| StackSource::image(&t))
    }

    /// Existence through the probe cache: a picture probed here answers `texture_in` later without decoding again.
    fn exists_in(&self, layer: usize, name: &str) -> bool {
        self.probe(layer, name).is_some()
    }

    /// The numbered frames exist when `name{sep}0` probes (and stays cached for the `frames_in` that follows).
    fn animated_in(&self, layer: usize, name: &str, sep: &str) -> bool {
        self.probe(layer, &format!("{name}{sep}0")).is_some()
    }

    fn animation_in(&self, layer: usize, name: &str) -> Option<SkinAnimation> {
        // the numbered frames only: a plain image is `texture_in`
        self.animation(layer, name, "-")
    }

    fn frames_in(&self, layer: usize, name: &str, sep: &str) -> Option<SkinAnimation> {
        // `GetTextures(name, animatable: true, animationSeparator: sep)`: the numbered frames only (a plain image is `texture_in`)
        self.animation(layer, name, sep)
    }

    fn is_default_layer(&self, layer: usize) -> bool {
        self.stack.layer(layer).options().is_classic_default
    }

    // lazer: OsuLegacySkinTransformer.cs OsuLegacySkinTransformer.GetDrawableComponent (`new LegacySliderBall(this)`, `new LegacyCursor(this)`):
    // the one skin's own answers, past the gates `BeatmapSkinProvidingContainer` puts on the map's
    fn source_config(&self, layer: usize) -> osu_lazer::legacy::LegacySourceConfig {
        let c = self.stack.layer(layer).config();
        osu_lazer::legacy::LegacySourceConfig {
            slider_ball: c.slider_ball().map_or(osu_ui::Color4::WHITE, colour),
            allow_slider_ball_tint: c.allow_slider_ball_tint() == Some(true),
            cursor_rotate: c.cursor_rotate().unwrap_or(true),
            cursor_centre: c.cursor_centre().unwrap_or(true),
            cursor_trail_rotate: c.cursor_trail_rotate().unwrap_or(true),
        }
    }

    /// The settings of the osu! ruleset's pieces over the chain (`ISkinSource.GetConfig`: the first source that answers).
    fn field_config(&self) -> osu_lazer::legacy::LegacyFieldConfig {
        let stack = &self.stack;
        let hit_circle = stack.font(osu_skin::Font::HitCircle);
        let score = stack.font(osu_skin::Font::Score);
        osu_lazer::legacy::LegacyFieldConfig {
            version: Some(stack.version() as f32),
            hit_circle_prefix: hit_circle.prefix,
            hit_circle_overlap: hit_circle.overlap,
            overlay_above_number: stack.config(|c| c.hit_circle_overlay_above_number()).is_none_or(|l| l.value),
            combo_colours: stack.combo_colours().iter().map(|&c| colour(c)).collect(),
            slider_border: colour(stack.slider_border()),
            slider_track_override: stack.slider_track_override().map(colour),
            spinner_no_blink: stack.config(|c| c.spinner_no_blink()).is_some_and(|l| l.value),
            spinner_background: colour(stack.spinner_background()),
            score_prefix: score.prefix,
            score_overlap: score.overlap,
            cursor_expand: stack.cursor_expand(),
            star_break_additive: colour(stack.star_break_additive()),
        }
    }

    fn config(&self) -> LegacyHudConfig {
        let score = self.stack.font(osu_skin::Font::Score);
        let combo = self.stack.font(osu_skin::Font::Combo);
        let text = self.stack.custom_colour("InputOverlayText").map(|l| l.value);
        LegacyHudConfig {
            score_prefix: score.prefix,
            score_overlap: score.overlap,
            combo_prefix: combo.prefix,
            combo_overlap: combo.overlap,
            input_overlay_text: text.map_or(osu_ui::Color4::BLACK, colour),
        }
    }
}

struct PpEvent {
    object_end_time: f64,
    judged: osu_pp::Judged,
    generation: u32,
}

/// Live performance points of the play in progress (`osu_pp::LivePp`), fed per judgement with the score state at that
/// judgement. The calculator is not `Send`, so it is built and run on a thread of its own (it decodes the map and rates its
/// difficulty once): the frame sends each `HudJudgement` raised since the last frame and reads the latest number back, and the
/// counter shows nothing until the calculator is ready.
pub struct PpFeed {
    tx: rtrb::Producer<PpEvent>,
    resp_rx: rtrb::Consumer<(u32, f64)>,
    worker: Option<std::thread::JoinHandle<()>>,
    closed: Arc<std::sync::atomic::AtomicBool>,
    /// Current generation on the frame thread; incremented on `reset_value` so stale worker responses are ignored.
    cur_gen: u32,
    /// Shared generation counter so the worker can skip computing already-superseded events.
    generation: Arc<std::sync::atomic::AtomicU32>,
    /// Judgements sent to the calculator.
    fed: u32,
    /// Judgements the calculator has taken (`u32::MAX`: it could not start).
    done: Arc<std::sync::atomic::AtomicU32>,
    /// Cumulative worker nanoseconds spent evaluating judgements.
    work_ns: Arc<std::sync::atomic::AtomicU64>,
    /// Number of judgements evaluated via `LivePp::at`.
    evals: Arc<std::sync::atomic::AtomicU32>,
    /// Full sequence of pp values computed by the worker, recorded only when `wait` (`set_pp_sync(true)`) is enabled for tests.
    history: Option<Arc<std::sync::Mutex<Vec<f64>>>>,
    /// Offscreen pictures wait for the calculator after each feed, so a picture does not depend on thread timing.
    wait: bool,
    last: Option<f64>,
    /// The speed the calculator rates the map at.
    rate: f64,
    /// Top-level object end times (`HitObject::end_time`), shared via `Arc` across worker and rate changes.
    end_times: Arc<[f64]>,
    /// The newest judgement that found the ring full; sent first on the next feed, so the last judgement of a frame is never lost
    /// (lazer shows the pp of the latest judgement, the ones before it are superseded).
    overflow: Option<PpEvent>,
}

impl Drop for PpFeed {
    fn drop(&mut self) {
        self.closed.store(true, std::sync::atomic::Ordering::Release);
        if let Some(h) = self.worker.take() {
            h.thread().unpark();
        }
    }
}

fn judged_of(score: osu_judge::JudgementScore) -> osu_pp::Judged {
    osu_pp::Judged {
        max_combo: score.max_combo,
        n300: score.great,
        n100: score.ok,
        n50: score.meh,
        misses: score.miss,
        slider_end_hits: score.slider_tail_hit,
        large_tick_hits: score.large_tick_hit,
        large_tick_misses: score.large_tick_miss,
        accuracy: Some(score.accuracy),
        legacy_total_score: None,
    }
}

/// The play's mods as a HUD `ModIcon` shows them: each mod rebuilt with the settings the play
/// carries, then its `ExtendedIconInformation` text and whether it has non-default settings.
///
/// lazer: osu.Game/Rulesets/UI/ModIcon.cs ModIcon.updateExtendedInformation (`mod.ExtendedIconInformation`,
/// `mod.HasNonDefaultSettings` — every setting at its default is `Mod.UsesDefaultConfiguration`),
/// ModRateAdjust / OsuModDifficultyAdjust `ExtendedIconInformation` (`footer_mods::extended_information`).
/// Difficulty Adjust is rebuilt when the play carries an override (`Mods::codes` does not name it).
/// shortcut: a DA with only `ExtendedLimits` set rebuilds to nothing, because `osu_core::Mods` carries
/// no such flag; upgrade when it does (or when the play keeps its `Vec<Mod>`).
pub(crate) fn hud_mods(mods: &Mods, extras: &ModExtras, auto: bool) -> Vec<HudMod<'static>> {
    use osu_lazer::mod_select::model::{Mod, ModDef, SettingValue};
    let mut codes = extras.play_codes(mods);
    if !mods.overrides.is_empty() && !codes.contains(&"DA") {
        codes.push("DA");
    }
    if auto && !codes.contains(&"AT") {
        codes.push("AT");
    }
    codes
        .iter()
        .map(|code| {
            let def = ModDef::find(code).expect("a code the play carries is a mod of the table");
            let mut m = Mod::new(def);
            let set = |m: &mut Mod, property: &str, value: SettingValue| {
                m.set_setting(property, value);
            };
            match def.acronym {
                "DT" | "NC" | "HT" | "DC" => {
                    set(&mut m, "SpeedChange", SettingValue::Double(mods.rate));
                    if matches!(def.acronym, "DT" | "HT") {
                        set(&mut m, "AdjustPitch", SettingValue::Bool(extras.adjust_pitch));
                    }
                }
                "DA" => {
                    for (property, value) in [("CircleSize", mods.overrides.cs), ("ApproachRate", mods.overrides.ar), ("OverallDifficulty", mods.overrides.od), ("DrainRate", mods.overrides.hp)] {
                        if let Some(v) = value {
                            set(&mut m, property, SettingValue::Difficulty(Some(v)));
                        }
                    }
                }
                "EZ" => set(&mut m, "Retries", SettingValue::Int(mods.easy_retries as i32)),
                "HD" => set(&mut m, "OnlyFadeApproachCircles", SettingValue::Bool(mods.only_fade_approach_circles || extras.only_fade_approach_circles)),
                "FL" => {
                    if let Some(fl) = extras.flashlight.or_else(|| mods.flashlight.map(|f| osu_lazer::playfield::flashlight::FlashlightSettings { size_multiplier: f.size_multiplier, combo_based_size: f.combo_based_size, follow_delay: f.follow_delay })) {
                        set(&mut m, "SizeMultiplier", SettingValue::Float(fl.size_multiplier));
                        set(&mut m, "ComboBasedSize", SettingValue::Bool(fl.combo_based_size));
                        set(&mut m, "FollowDelay", SettingValue::Double(fl.follow_delay));
                    }
                }
                "CL" => {
                    if let Some(c) = mods.classic {
                        set(&mut m, "NoSliderHeadAccuracy", SettingValue::Bool(c.no_slider_head_accuracy));
                        set(&mut m, "ClassicNoteLock", SettingValue::Bool(c.classic_note_lock));
                        set(&mut m, "AlwaysPlayTailSample", SettingValue::Bool(c.always_play_tail_sample));
                        set(&mut m, "FadeHitCircleEarly", SettingValue::Bool(c.fade_hit_circle_early));
                        set(&mut m, "ClassicHealth", SettingValue::Bool(c.classic_health));
                    }
                }
                "AC" => {
                    if let Some(c) = mods.assist.accuracy_challenge {
                        set(&mut m, "MinimumAccuracy", SettingValue::Double(c.minimum_accuracy));
                        set(&mut m, "AccuracyJudgeMode", SettingValue::Enum(match c.mode { osu_core::AccuracyMode::MaximumAchievable => 0, osu_core::AccuracyMode::Standard => 1 }));
                        set(&mut m, "Restart", SettingValue::Bool(c.restart));
                    }
                }
                "MR" => {
                    if let Some(mr) = mods.mirror {
                        set(&mut m, "Reflection", SettingValue::Enum(match mr.reflection { osu_core::MirrorType::Horizontal => 0, osu_core::MirrorType::Vertical => 1, osu_core::MirrorType::Both => 2 }));
                    }
                }
                "RD" => {
                    if let Some(r) = mods.random {
                        set(&mut m, "AngleSharpness", SettingValue::Float(r.angle_sharpness));
                        set(&mut m, "Seed", SettingValue::Seed(Some(r.seed)));
                    }
                }
                "TP" => {
                    if let Some(tp) = mods.target_practice {
                        set(&mut m, "Seed", SettingValue::Seed(Some(tp.seed)));
                        set(&mut m, "Metronome", SettingValue::Bool(tp.metronome));
                    } else if extras.target_practice {
                        set(&mut m, "Metronome", SettingValue::Bool(extras.metronome));
                    }
                }
                "SD" => {
                    set(&mut m, "Restart", SettingValue::Bool(extras.restart_on_fail));
                    set(&mut m, "FailOnSliderTail", SettingValue::Bool(extras.sudden_death_slider_tail));
                }
                "PF" => set(&mut m, "Restart", SettingValue::Bool(extras.restart_on_fail)),
                _ => {}
            }
            HudMod { acronym: def.acronym, extended: osu_lazer::song_select::footer_mods::extended_information(&m), has_non_default_settings: !m.uses_default_configuration() }
        })
        .collect()
}

/// lazer: `osu.Game/Screens/Play/HUD/PerformancePointsCounter.cs` `PerformancePointsCounter.getAttributeAtTime`
/// Ports .NET `List<T>.BinarySearch` (`ArraySortHelper<T>.InternalBinarySearch`) probe order (`lo + ((hi - lo) >> 1)`)
/// and `~idx - 1` fallback so unsorted overlapping objects pick the exact same index as lazer.
fn attrib_index(end_times: &[f64], judgement_end_time: f64) -> Option<usize> {
    if end_times.is_empty() {
        return None;
    }
    let mut lo: isize = 0;
    let mut hi: isize = end_times.len() as isize - 1;
    let mut found: isize = !0;
    while lo <= hi {
        let i = lo + ((hi - lo) >> 1);
        let t = end_times[i as usize];
        // .NET `Double.CompareTo`
        let cmp = if t < judgement_end_time {
            -1
        } else if t > judgement_end_time {
            1
        } else if t == judgement_end_time {
            0
        } else if t.is_nan() {
            if judgement_end_time.is_nan() { 0 } else { -1 }
        } else {
            1
        };
        if cmp == 0 {
            found = i;
            break;
        }
        if cmp < 0 {
            lo = i + 1;
        } else {
            hi = i - 1;
        }
        found = !lo;
    }
    let idx = if found < 0 { !found - 1 } else { found };
    Some(idx.clamp(0, end_times.len() as isize - 1) as usize)
}

/// Judgements in flight to the pp worker. The worker drains the ring each wake, so it fills only when a frame raises more
/// judgements than this while the worker is busy; the newest then waits in `PpFeed::overflow`.
const PP_RING: usize = 1024;

impl PpFeed {
    fn start(bytes: Arc<[u8]>, end_times: Arc<[f64]>, mods: &Mods, extras: &ModExtras, rate: f64, wait: bool) -> Option<Self> {
        let m = pp_mods(mods, extras, rate);
        // A fixed size, so a speed change does not allocate map-sized buffers: a full ring keeps the newest judgement in `overflow`.
        let (tx, mut rx) = rtrb::RingBuffer::<PpEvent>::new(PP_RING);
        let (mut resp_tx, resp_rx) = rtrb::RingBuffer::<(u32, f64)>::new(PP_RING);
        let closed = Arc::new(std::sync::atomic::AtomicBool::new(false));
        let closed_worker = Arc::clone(&closed);
        let generation = Arc::new(std::sync::atomic::AtomicU32::new(0));
        let gen_worker = Arc::clone(&generation);
        let done = Arc::new(std::sync::atomic::AtomicU32::new(0));
        let done_put = Arc::clone(&done);
        let work_ns = Arc::new(std::sync::atomic::AtomicU64::new(0));
        let work_put = Arc::clone(&work_ns);
        let evals = Arc::new(std::sync::atomic::AtomicU32::new(0));
        let evals_put = Arc::clone(&evals);
        let history = wait.then(|| Arc::new(std::sync::Mutex::new(Vec::new())));
        let history_put = history.as_ref().map(Arc::clone);
        let worker_end_times = Arc::clone(&end_times);
        let worker = std::thread::Builder::new()
            .name("live-pp".into())
            .spawn(move || {
                let started = std::time::Instant::now();
                let Ok(mut calc) = osu_pp::LivePp::new(&bytes, &m) else {
                    done_put.store(u32::MAX, std::sync::atomic::Ordering::Release);
                    return;
                };
                crate::say!("timing: live pp calculator ready in {:.1} ms (on its own thread)", started.elapsed().as_secs_f64() * 1000.0);
                // lazer: osu.Game/Screens/Play/HUD/PerformancePointsCounter.cs PerformancePointsCounter.onJudgementChanged
                loop {
                    while rx.is_empty() && !closed_worker.load(std::sync::atomic::Ordering::Acquire) {
                        std::thread::park();
                    }
                    if rx.is_empty() && closed_worker.load(std::sync::atomic::Ordering::Acquire) {
                        break;
                    }
                    let mut drained = 0u32;
                    let mut latest: Option<PpEvent> = None;
                    let mut history_last: Option<(u32, f64)> = None;
                    while let Ok(ev) = rx.pop() {
                        drained += 1;
                        if history_put.is_some() {
                            let t0 = std::time::Instant::now();
                            if let Some(target) = attrib_index(&worker_end_times, ev.object_end_time)
                                && let Some(p) = calc.at(target, ev.judged)
                            {
                                evals_put.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                                history_last = Some((ev.generation, p));
                                if let Some(h) = history_put.as_ref()
                                    && let Ok(mut guard) = h.lock()
                                {
                                    guard.push(p);
                                }
                            }
                            work_put.fetch_add(t0.elapsed().as_nanos() as u64, std::sync::atomic::Ordering::Relaxed);
                        } else {
                            latest = Some(ev);
                        }
                    }
                    if let Some((g, p)) = history_last
                        && g == gen_worker.load(std::sync::atomic::Ordering::Acquire)
                    {
                        let _ = resp_tx.push((g, p));
                    }
                    if let Some(ev) = latest {
                        // lazer: PerformancePointsCounter.cs ~62: after draining backlog, evaluate only the latest event.
                        let t0 = std::time::Instant::now();
                        if let Some(target) = attrib_index(&worker_end_times, ev.object_end_time)
                            && let Some(p) = calc.at(target, ev.judged)
                        {
                            evals_put.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                            if ev.generation == gen_worker.load(std::sync::atomic::Ordering::Acquire) {
                                let _ = resp_tx.push((ev.generation, p));
                            }
                        }
                        work_put.fetch_add(t0.elapsed().as_nanos() as u64, std::sync::atomic::Ordering::Relaxed);
                    }
                    done_put.fetch_add(drained, std::sync::atomic::Ordering::Release);
                }
            })
            .ok()?;
        Some(Self { tx, resp_rx, worker: Some(worker), closed, cur_gen: 0, generation, fed: 0, done, work_ns, evals, history, wait, last: None, rate, end_times, overflow: None })
    }

    fn reset_value(&mut self) {
        self.overflow = None;
        self.cur_gen = self.cur_gen.wrapping_add(1);
        self.generation.store(self.cur_gen, std::sync::atomic::Ordering::Release);
        while self.resp_rx.pop().is_ok() {}
        self.last = None;
    }

    fn push_one(&mut self, object_end_time: f64, judged: osu_pp::Judged) {
        self.flush_overflow();
        self.send(PpEvent { object_end_time, judged, generation: self.cur_gen });
        self.wake();
    }

    fn wake(&self) {
        if let Some(h) = self.worker.as_ref() {
            h.thread().unpark();
        }
    }

    /// Sends one judgement. A full ring: tests that wait for every value wait for room; play keeps the newest in `overflow`.
    fn send(&mut self, ev: PpEvent) {
        let mut ev = ev;
        loop {
            match self.tx.push(ev) {
                Ok(()) => {
                    self.fed += 1;
                    return;
                }
                Err(rtrb::PushError::Full(back)) if self.wait => {
                    ev = back;
                    self.wake();
                    std::thread::yield_now();
                }
                Err(rtrb::PushError::Full(back)) => {
                    self.overflow = Some(back);
                    return;
                }
            }
        }
    }

    fn flush_overflow(&mut self) {
        // `reset_value` clears it, so it is always of the current generation
        if let Some(ev) = self.overflow.take() {
            self.send(ev);
        }
    }

    /// The pp after every judgement the calculator has taken so far.
    fn update(&mut self, judgements: &[HudJudgement]) -> Option<f64> {
        let had_overflow = self.overflow.is_some();
        self.flush_overflow();
        for j in judgements {
            if self.overflow.is_some() {
                // the ring is full: only the newest judgement matters to the counter
                self.overflow = Some(PpEvent { object_end_time: j.object_end_time, judged: judged_of(j.score), generation: self.cur_gen });
            } else {
                self.send(PpEvent { object_end_time: j.object_end_time, judged: judged_of(j.score), generation: self.cur_gen });
            }
        }
        if had_overflow || !judgements.is_empty() {
            self.wake();
        }
        self.sync_and_read()
    }

    fn sync_and_read(&mut self) -> Option<f64> {
        if self.wait {
            let until = std::time::Instant::now() + std::time::Duration::from_secs(20);
            loop {
                let d = self.done.load(std::sync::atomic::Ordering::Acquire);
                if d >= self.fed || std::time::Instant::now() > until {
                    break;
                }
                std::thread::yield_now();
            }
        }
        while let Ok((gen_id, p)) = self.resp_rx.pop() {
            if gen_id == self.cur_gen {
                self.last = Some(p);
            }
        }
        self.last
    }

    #[doc(hidden)]
    pub fn start_test(bytes: Arc<[u8]>, end_times: Arc<[f64]>, rate: f64, wait: bool) -> Option<Self> {
        Self::start(bytes, end_times, &Mods::none(), &ModExtras::default(), rate, wait)
    }

    #[doc(hidden)]
    pub fn update_test(&mut self, judgements: &[HudJudgement]) -> Option<f64> {
        self.update(judgements)
    }


    #[doc(hidden)]
    pub fn done_count_test(&self) -> u32 {
        self.done.load(std::sync::atomic::Ordering::Acquire)
    }

    #[doc(hidden)]
    pub fn eval_count_test(&self) -> u32 {
        self.evals.load(std::sync::atomic::Ordering::Acquire)
    }

    #[doc(hidden)]
    pub fn sync_and_read_test(&mut self) -> Option<f64> {
        self.sync_and_read()
    }
}

/// The play's mods as `osu-pp` takes them (legacy bits, the rate, the overrides, Traceable).
// lazer: OsuPerformanceCalculator reads NF (the miss multiplier), SO, RX, AP, BL, HD, TC, FL and Classic's NoSliderHeadAccuracy (lazer's
// usingClassicSliderAccuracy) from `score.Mods`, and the difficulty calculator HD, TC, FL, RX and AP for the ratings and EZ, HR and difficulty
// adjust, Mirror, Random and Target Practice through the playable beatmap; Sudden Death, Perfect, Strict Tracking, Alternate, Single Tap,
// Accuracy Challenge, Autoplay and Cinema change nothing in either, so they are not passed.
pub(crate) fn pp_mods(m: &Mods, extras: &ModExtras, rate: f64) -> osu_pp::Mods {
    let mut bits = 0;
    if extras.no_fail {
        bits |= 1;
    }
    if extras.flashlight.is_some() {
        bits |= 1024;
    }
    if m.easy {
        bits |= 2;
    }
    if m.hidden {
        bits |= 8;
    }
    if m.hard_rock {
        bits |= 16;
    }
    if m.assist.relax {
        bits |= 128;
    }
    if m.assist.spun_out {
        bits |= 4096;
    }
    if m.assist.autopilot {
        bits |= 8192;
    }
    // the same rule as the saved score's pp (`lazer_flow`): a speed with no DT, NC, HT or DC among the play's codes is a
    // practice speed, no mod, so lazer's score multiplier does not see it
    let plain_rate = !extras.play_codes(m).iter().any(|c| matches!(*c, "DT" | "NC" | "HT" | "DC"));
    let mut mods = osu_pp::Mods {
        bits,
        plain_rate,
        clock_rate: ((rate - 1.0).abs() > 1e-9).then_some(rate),
        ar: m.overrides.ar,
        cs: m.overrides.cs,
        od: m.overrides.od,
        hp: m.overrides.hp,
        traceable: extras.traceable,
        hd_only_fade_approach_circles: m.hidden && extras.only_fade_approach_circles,
        classic: m.classic.is_some_and(|c| c.no_slider_head_accuracy),
        blinds: extras.blinds,
        ..osu_pp::Mods::NOMOD
    };
    // the play's own mirror, random and target practice (their seeds are the ones the play drew)
    mods.set_map_mods(m.mirror, m.random, m.target_practice);
    mods
}

/// Convert the existing analysis once when the player enables the marks or the replay changes.
pub(crate) fn replay_timeline_data(analysis: &osu_practice::replay_analysis::ReplayAnalysis) -> osu_lazer::replay_timeline::ReplayTimelineData {
    use osu_practice::replay_analysis::EventKind;
    use osu_lazer::replay_timeline::{ReplayTimelineData, TimelineKind};
    let kind = |k: EventKind| match k {
        EventKind::Miss => TimelineKind::Miss,
        EventKind::SliderBreak => TimelineKind::SliderBreak,
        EventKind::Meh => TimelineKind::Meh,
        EventKind::Ok => TimelineKind::Ok,
    };
    let events = analysis.events().iter().map(|e| (e.time, kind(e.kind))).collect();
    ReplayTimelineData { events }
}

/// What a play gives the HUD for one frame.
pub struct PlayView<'a> {
    pub pf: &'a Playfield,
    /// Map time (ms): the gameplay clock.
    pub t: f64,
    pub input: &'a InputFrame,
    pub keys: &'a KeyOverlay,
    pub window: [f32; 2],
    pub mods: &'a Mods,
    /// The play's speed now: the mods' rate, or the practice speed a `--rate` or the speed keys set. The live pp rates the map at it.
    pub rate: f64,
    /// The game plays itself (a replay is loaded).
    pub auto: bool,
    /// The hold-for-menu button's hold and the pointer (`osu_lazer::hud::hold::HoldFrame`).
    pub hold: osu_lazer::hud::hold::HoldFrame,
}

/// What loads from disk: lazer's fonts, the counter glyphs and the textures of the HUD. It is `Send`, so a thread can read it while
/// the menu is up ([`LazerHud::from_parts`] then costs nothing).
pub struct Parts {
    fonts: FontStore,
    counter: CounterFonts,
    textures: HudTextures,
    prewarm_images: Vec<UiImage>,
}

impl Parts {
    /// Reads the files of `assets` (`.assets/lazer`).
    pub fn read(assets: &Path) -> Result<Parts, String> {
        let mut fonts = osu_lazer::results::slice::try_load_results_fonts(assets)?;
        let mut counter = CounterFonts::load(assets).map_err(|e| e.to_string())?;
        let textures = HudTextures::load(assets);
        // Pre-extract HUD counter, label glyphs and textures so the first frames of play do not spike on glyph extraction or atlas upload.
        let mut prewarm_images = Vec::new();
        textures.ui_images(&mut prewarm_images);
        counter.text.prewarm_chars(osu_lazer::hud::fonts::FONT_NAME, "0123456789.%x", &mut prewarm_images);
        counter.wireframes.prewarm_chars(osu_lazer::hud::fonts::FONT_NAME, "#.", &mut prewarm_images);
        const HUD_CHARS: &str = "ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789.,%x+-: ()/";
        fonts.prewarm_chars("Torus-Bold", HUD_CHARS, &mut prewarm_images);
        fonts.prewarm_chars("Torus-Regular", HUD_CHARS, &mut prewarm_images);
        fonts.prewarm_chars("Torus-SemiBold", HUD_CHARS, &mut prewarm_images);
        Ok(Parts { fonts, counter, textures, prewarm_images })
    }
}

/// What one play has built.
struct Built {
    host: NodeId,
    failing: bool,
    hud: Hud,
    epoch: u64,
}

/// The fonts, textures and node tree of lazer's HUD, and the HUD of the play in progress.
pub struct LazerHud {
    tree: Tree,
    clock: ClockId,
    stores: CounterStores,
    textures: HudTextures,
    emitter: Emitter,
    /// `ScalingContainer`'s content: where the HUD of a play goes.
    content: NodeId,
    size: [f32; 2],
    skin: HudSkin,
    /// The pictures and glyph stores of the file skin `skin` is `Legacy` with, by the skin's name.
    legacy: Option<(String, LegacyHudSkin)>,
    built: Option<Built>,
    /// The map file of the play, for the live performance points (`None`: the counter shows no number).
    map_bytes: Option<Arc<[u8]>>,
    pp: Option<PpFeed>,
    /// Offscreen pictures: the pp calculator is waited for (see `PpFeed::wait`).
    pp_sync: bool,
    /// Number of `PpFeed` worker threads spawned (for tests verifying worker/cache reuse across seeks).
    pp_spawns: u32,
    /// Last `(object_end_time, judged)` sent to `PpFeed`, for immediate recalculation on rate change during a break.
    last_pp_input: Option<(f64, osu_pp::Judged)>,
    /// The mods of the play that `Mods` does not hold (Traceable, Flashlight, No Fail, Sudden Death, Perfect): shown in the mod display, passed to pp.
    extras: ModExtras,
    recording: Option<(String, bool)>,
    local_scores: Option<osu_lazer::hud::leaderboard::LocalScores>,
    /// The watched replay's timeline marks (from the holder's one analysis, see `replay_timeline_data`).
    timeline: Option<osu_lazer::replay_timeline::ReplayTimelineData>,
    /// The watched replay's hit-error figures for the UR/MEAN counters (`None`: counters hidden).
    hit_error_readout: Option<(Option<f64>, Option<f64>)>,
    /// Presence of marks and generation at the last handover.
    timeline_applied_on: Option<(bool, u64)>,
    /// Reused each frame.
    judgements: Vec<HudJudgement>,
    /// Glyph UI images to upload into the renderer's atlas before the first frame of play.
    prewarm_images: Vec<UiImage>,
    triangles_prewarmed: bool,
    /// The last play state the host reported (`LocalUserPlayingState.Playing` and Control held), for the HUD visibility mode.
    hud_playing: bool,
    hud_holding: bool,
}

impl LazerHud {
    /// Loads lazer's fonts and textures from `assets` (`.assets/lazer`). Once per session.
    pub fn load(assets: &Path) -> Result<LazerHud, String> {
        Ok(LazerHud::from_parts(Parts::read(assets)?))
    }

    /// The tree around loaded parts: cheap.
    pub fn from_parts(parts: Parts) -> LazerHud {
        let Parts { fonts, counter, textures, prewarm_images } = parts;
        let mut tree = Tree::new();
        tree.set_fonts(fonts);
        let stores = CounterStores { text: tree.add_font_store(counter.text), wireframes: tree.add_font_store(counter.wireframes) };
        let clock = tree.add_clock(0.0);
        let root = tree.root();
        let size = [1920.0, 1080.0];
        tree.set_size(root, v2(size[0], size[1]));
        let content = scaling_content(&mut tree, root);
        LazerHud { tree, clock, stores, textures, emitter: Emitter::new(), content, size, skin: HudSkin::Argon, legacy: None, built: None, map_bytes: None, pp: None, pp_sync: false, pp_spawns: 0, last_pp_input: None, extras: ModExtras::default(), recording: None, local_scores: None, timeline: None, timeline_applied_on: None, hit_error_readout: None, judgements: Vec::with_capacity(64), prewarm_images, triangles_prewarmed: false, hud_playing: false, hud_holding: false }
    }

    /// Glyph UI images that should be uploaded to the atlas before the first frame of play.
    pub fn prewarm_images(&self) -> &[UiImage] {
        &self.prewarm_images
    }

    pub fn skin(&self) -> HudSkin {
        self.skin
    }

    /// Reads the HUD pictures of the opened file skin `opened` (the chain the play's legacy load already
    /// opened), once per skin: the next play with the same skin reuses them.
    pub(crate) fn load_file_skin(&mut self, opened: Option<&crate::legacy::OpenedSkin>, name: &str) -> Result<(), String> {
        let opened = opened.ok_or_else(|| format!("{name} is not a skin of image files"))?;
        if self.legacy.as_ref().is_some_and(|(n, _)| *n == opened.load_key) {
            return Ok(());
        }
        self.install_file_skin(&opened.load_key, Self::read_file_skin(opened).map_err(|e| format!("the HUD pictures of {name}: {e}"))?);
        Ok(())
    }

    /// The reading half of [`load_file_skin`](Self::load_file_skin): on any thread.
    pub(crate) fn read_file_skin(opened: &crate::legacy::OpenedSkin) -> Result<FileSkin<LegacyHudSkin>, String> {
        let source = StackSource::new(Arc::clone(&opened.stack));
        let mut stores = Vec::new();
        let skin = LegacyHudSkin::load(&mut stores, &source, &format!("skin:{}", opened.load_key)).map_err(|e| e.to_string())?;
        // The HUD holds what it drew from: probed and uncropped decodes left in the cache go now, and the probe
        // cache's weak handles with them, so the registry's copies can be freed once the GPU upload drops them.
        source.clear_probes();
        opened.stack.clear_cache();
        Ok((skin, stores))
    }

    pub(crate) fn install_file_skin(&mut self, key: &str, (mut skin, stores): FileSkin<LegacyHudSkin>) {
        skin.adopt_fonts(&mut self.tree, stores);
        self.legacy = Some((key.to_string(), skin));
    }

    /// The HUD pictures of a skin chain already opened, as the file skin `key`. The glyph stores of the skin read before are replaced,
    /// so the tree's stores stay the same few however many skins are read.
    pub fn load_skin_stack(&mut self, key: &str, stack: osu_skin::SkinStack) -> Result<(), String> {
        let source = StackSource::new(Arc::new(stack));
        let skin = LegacyHudSkin::load(&mut self.tree, &source, &format!("skin:{key}")).map_err(|e| e.to_string())?;
        source.clear_probes();
        self.legacy = Some((key.to_string(), skin));
        Ok(())
    }

    /// Lets go of the file skin's pictures and glyph stores (a play with another skin comes next): lazer disposes a skin's textures
    /// with the skin.
    pub fn clear_file_skin(&mut self) {
        if self.legacy.take().is_some() {
            self.tree.clear_font_store_slots();
        }
    }

    /// Glyph stores in the HUD tree (tests).
    pub fn font_store_count(&self) -> usize {
        self.tree.font_store_count()
    }

    /// Whether a file skin's pictures are held (tests).
    pub fn has_file_skin(&self) -> bool {
        self.legacy.is_some()
    }

    /// A new play with the layout of `skin`: the HUD of the last play goes, the next `update` builds this play's.
    /// Entering gameplay also drops the menu's decoded skin-art pixels (they re-decode lazily when a screen
    /// needs them again), so they do not sit beside the play's GPU pages.
    pub fn begin_play(&mut self, skin: HudSkin) {
        self.end_play();
        self.skin = skin;
        if skin == HudSkin::Triangles && !self.triangles_prewarmed {
            self.triangles_prewarmed = true;
            if let Some(fonts) = self.tree.fonts_mut() {
                fonts.prewarm_chars("Venera-Bold", "0123456789.,%x", &mut self.prewarm_images);
            }
        }
        crate::ui_assets::clear_skin_art_cache();
        crate::overlay::set_classic_hud(skin == HudSkin::Legacy);
    }

    pub(crate) fn set_play_source(&mut self, extras: ModExtras, replay: Option<&crate::offscreen::Replay>) {
        self.extras = extras;
        self.local_scores = replay.and_then(|r| r.saved_score).map(|score| vec![score].into());
        self.recording = replay.and_then(|r| r.recording.as_ref()).map(|(name, _, auto)| (name.clone(), *auto));
    }

    /// Take one snapshot for a live play. Restarts reuse it without reading the store on the frame path.
    pub(crate) fn compare_local_scores(&mut self, md5: &str) {
        self.local_scores = Some(crate::scores::local_leaderboard(md5));
    }

    /// The watched replay's timeline marks for this play (the host hands them over once per
    /// holder generation, when its analysis lands; `None` in a live play, with the setting
    /// off, or when it cannot be analysed).
    pub fn set_replay_timeline(&mut self, generation: u64, data: Option<osu_lazer::replay_timeline::ReplayTimelineData>) {
        self.timeline_applied_on = Some((data.is_some(), generation));
        self.timeline = data;
        // A HUD already on screen takes the marks (or loses them) now, not at its next build.
        if let Some(b) = self.built.as_mut() {
            match &self.timeline {
                Some(d) => b.hud.set_replay_timeline(&mut self.tree, d),
                None => b.hud.clear_replay_timeline(&mut self.tree),
            }
        }
    }

    /// Whether this play's timeline marks were already handed over.
    pub fn replay_timeline_set(&self) -> bool {
        self.timeline_applied_on.is_some()
    }

    /// The setting the last timeline handover followed (see `timeline_applied_on`).
    pub fn replay_timeline_applied_on(&self) -> Option<bool> {
        self.timeline_applied_on.map(|(on, _)| on)
    }

    /// The holder generation the last timeline handover followed (`0` before any).
    pub fn replay_timeline_gen(&self) -> u64 { self.timeline_applied_on.map_or(0, |(_, g)| g) }

    /// The seek time for a click at `p` (window pixels) on the replay timeline marks, if drawn.
    pub fn timeline_seek_time(&self, p: [f32; 2]) -> Option<f64> {
        self.built.as_ref().and_then(|b| b.hud.replay_timeline_seek_time(&self.tree, v2(p[0], p[1])))
    }

    /// Offscreen pictures: after each feed the HUD waits for the pp calculator, so the counter does not depend on thread timing.
    pub fn set_pp_sync(&mut self, on: bool) {
        self.pp_sync = on;
    }

    /// The `.osu` file of the play about to start: with it the HUD shows live performance points.
    pub fn set_map_bytes(&mut self, bytes: Arc<[u8]>) {
        self.map_bytes = Some(bytes);
    }

    /// The performance points counter's number now (`None` before the calculator is ready or without a map file), for tests.
    pub fn performance_points(&self) -> Option<f64> {
        self.pp.as_ref().and_then(|p| p.last)
    }

    /// Cumulative nanoseconds spent by the live-pp worker thread evaluating judgements.
    pub fn pp_worker_ns(&self) -> Option<u64> {
        self.pp.as_ref().map(|p| p.work_ns.load(std::sync::atomic::Ordering::Relaxed))
    }

    /// Number of `PpFeed` worker threads spawned during this `LazerHud`'s lifetime, for tests.
    pub fn pp_worker_spawns(&self) -> u32 {
        self.pp_spawns
    }

    /// Drains the full sequence of pp values computed by the worker (recorded only when `set_pp_sync(true)` is enabled).
    pub fn take_pp_history(&mut self) -> Vec<f64> {
        self.pp
            .as_ref()
            .and_then(|p| p.history.as_ref())
            .and_then(|h| h.lock().ok())
            .map(|mut g| std::mem::take(&mut *g))
            .unwrap_or_default()
    }

    /// Disposes only the visual HUD tree, keeping `self.pp` alive so seeks can reuse its worker and attribute cache.
    fn end_hud(&mut self) {
        if let Some(mut b) = self.built.take() {
            b.hud.dispose_pools(&mut self.tree);
            self.tree.remove(b.host);
        }
    }

    /// The replay's `(UR, mean ms)` for the UR/MEAN counters; `None` hides them. A later-built HUD takes them too.
    pub fn set_hit_error_readout(&mut self, values: Option<(Option<f64>, Option<f64>)>) {
        if values == self.hit_error_readout { return }
        self.hit_error_readout = values;
        if let Some(b) = self.built.as_mut() { b.hud.set_hit_error_readout(&mut self.tree, values) }
    }

    /// The play is over: its HUD's nodes are freed.
    pub fn end_play(&mut self) {
        self.local_scores = None;
        self.recording = None;
        self.timeline = None;
        self.timeline_applied_on = None;
        self.hit_error_readout = None;
        self.invalidate_pp();
        self.end_hud();
    }

    /// A new difficulty needs new timed attributes. The next HUD build will
    /// start one worker with the final overrides, even after several nudges.
    pub(crate) fn invalidate_pp(&mut self) {
        self.pp = None;
        self.last_pp_input = None;
    }

    /// Whether a HUD is built (after the first `update` of a play).
    pub fn is_built(&self) -> bool {
        self.built.is_some()
    }

    /// Whether `p` (window pixels) is on the hold-for-menu button while it takes the pointer (`AlwaysShowHoldForMenuButton`).
    pub fn hold_button_hit(&self, p: [f32; 2], always_show: bool) -> bool {
        self.built.as_ref().is_some_and(|b| b.hud.hold.hit(&self.tree, v2(p[0], p[1]), always_show))
    }

    /// Whether a click at `p` (window pixels) presses the on-screen Skip button (`SkipOverlay`: in the skip period, over its strip).
    pub fn skip_button_hit(&self, p: [f32; 2]) -> bool {
        self.built.as_ref().is_some_and(|b| b.hud.skip.as_ref().is_some_and(|s| s.hit(&self.tree, v2(p[0], p[1]))))
    }

    /// Screen-space bottom of the HUD's `TopRightElements` (the replay overlay's cog sits under it).
    pub fn top_right_bottom(&self) -> Option<f32> {
        let b = self.built.as_ref()?;
        Some(self.tree.screen_space_draw_quad(b.hud.top_right).aabb_float().bottom_right().y)
    }

    /// The tree, for tests.
    pub fn tree(&self) -> &Tree {
        &self.tree
    }

    /// Feeds one frame: builds the HUD when the play has none or the judge forgot, takes the judge's judgements, runs the update.
    pub fn update(&mut self, judge: &mut dyn Judging, v: &PlayView) {
        self.update_for_player(judge, v, crate::frame::PlayerTransform::IDENTITY, None, None);
    }

    pub(crate) fn update_for_player(&mut self, judge: &mut dyn Judging, v: &PlayView, player: crate::frame::PlayerTransform, entry_ms: Option<f64>, host_ms: Option<f64>) {
        judge.set_hud_feed(true);
        self.resize(v);
        let epoch = judge.hud_epoch();
        let mut epoch_changed = false;
        if self.built.as_ref().is_some_and(|b| b.epoch != epoch) {
            epoch_changed = true;
            // Keep `self.pp` alive across seeks/resets of the same play so the worker and its timed attribute cache are reused.
            self.end_hud();
            // `play.rs` already cleared `hud_pending` at the seek/reset that bumped `epoch`,
            // so any pending judgements happened after the seek and belong to this new HUD.
            self.build(v, epoch);
        } else if self.built.is_none() {
            // judgements of before the HUD existed belong to no frame
            self.judgements.clear();
            judge.take_hud_judgements(&mut self.judgements);
            self.judgements.clear();
            self.build(v, epoch);
        }
        self.judgements.clear();
        judge.take_hud_judgements(&mut self.judgements);
        let mut state = judge.hud_state(v.t);
        state.keys = [
            KeyState { count: (v.keys.count[0] + v.keys.count[2]) as i32, down: v.keys.down[0] || v.keys.down[2] },
            KeyState { count: (v.keys.count[1] + v.keys.count[3]) as i32, down: v.keys.down[1] || v.keys.down[3] },
            KeyState::default(),
        ];
        // a new practice speed rates the map again: the calculator starts over at it
        let mut rate_restarted = false;
        if self.pp.as_ref().is_some_and(|p| (p.rate - v.rate).abs() > 1e-9)
            && let Some(bytes) = self.map_bytes.as_ref()
        {
            let end_times = self.pp.as_ref().map_or_else(|| Arc::from([]), |p| Arc::clone(&p.end_times));
            self.pp = PpFeed::start(Arc::clone(bytes), end_times, v.mods, &self.extras, v.rate, self.pp_sync);
            if self.pp.is_some() {
                self.pp_spawns += 1;
                rate_restarted = true;
            }
        }
        if let Some(j) = self.judgements.last() {
            self.last_pp_input = Some((j.object_end_time, judged_of(j.score)));
        } else if epoch_changed {
            self.last_pp_input = judge.last_hud_judgement_pp().map(|(t, s)| (t, judged_of(s)));
        }
        if let Some(pp) = self.pp.as_mut() {
            if epoch_changed {
                pp.reset_value();
            }
            if !self.judgements.is_empty() {
                state.performance_points = pp.update(&self.judgements);
            } else if epoch_changed || rate_restarted || pp.fed == 0 {
                if let Some((end_time, judged)) = self.last_pp_input.or_else(|| judge.last_hud_judgement_pp().map(|(t, s)| (t, judged_of(s)))) {
                    self.last_pp_input = Some((end_time, judged));
                    pp.push_one(end_time, judged);
                    state.performance_points = pp.sync_and_read();
                } else if epoch_changed {
                    state.performance_points = None;
                } else {
                    state.performance_points = pp.sync_and_read();
                }
            } else {
                state.performance_points = pp.sync_and_read();
            }
        }
        let layout = crate::scaling::layout(v.window);
        let at = if v.input.mouse_seen { v.input.cursor } else { crate::cursor::auto_cursor(v.pf, v.t) };
        let p = layout.to_screen(at);
        self.player_transform(v.window, player.scale, player.alpha);
        if let Some(elapsed_ms) = entry_ms {
            self.update_entry_fade(elapsed_ms);
        }
        self.tree.set_clock_time(self.clock, v.t);
        let Some(b) = self.built.as_mut() else { return };
        if let Some(ms) = host_ms {
            // This tree belongs to the HUD. Reuse its default clock through seeks and leave
            // the beatmap clock on the progress, skip and break components.
            self.tree.set_clock_time(ClockId(0), ms);
            b.hud.set_animation_clock(&mut self.tree, ClockId(0));
        }
        b.hud.gameplay_leaderboard.set_play_state(&mut self.tree, self.hud_playing, self.hud_holding);
        // lazer: GameplayScoreCounter's scoreDisplayMode binding (the setting can change under the open settings overlay)
        b.hud.set_score_display_classic(&mut self.tree, crate::settings::classic_score());
        // lazer: HUDOverlay.updateVisibility (`HUDVisibilityMode`, `IsPlaying`, `HoldForHUD`)
        let hud_mode = match crate::settings::hud_visibility() {
            0 => osu_lazer::hud::HudVisibilityMode::Never,
            1 => osu_lazer::hud::HudVisibilityMode::HideDuringGameplay,
            _ => osu_lazer::hud::HudVisibilityMode::Always,
        };
        b.hud.set_visibility(&mut self.tree, hud_mode, self.hud_playing, self.hud_holding);
        let pointer = if !v.hold.blocked && b.hud.show_hud() { v.hold.pointer } else { None };
        b.hud.mod_display.update_hover(&mut self.tree, pointer);
        b.hud.set_fade_playfield(&mut self.tree, crate::settings::fade_playfield());
        // lazer: SoloPlayer.cs SoloPlayer and ReplayPlayer.cs ReplayPlayer enable ShowLeaderboard.
        b.hud.gameplay_leaderboard.set_visibility(&mut self.tree, crate::settings::gameplay_leaderboard(), true, false);
        b.hud.hold.update(&mut self.tree, &v.hold, std::time::Instant::now());
        b.hud.set_playback_rate(v.rate);
        b.hud.frame_with_host_time(&mut self.tree, &HudFrame { time: v.t, state, cursor: v2(p[0], p[1]), judgements: &self.judgements }, host_ms);
    }

    /// lazer: `LocalUserPlayingState` and `HoldForHUD` as `DrawableGameplayLeaderboard` reads them: it is expanded (the score shows) unless a
    /// play is running. `playing` is false in a replay, a pause, a fail and a break; `holding_for_hud` is Control held.
    pub fn set_leaderboard_state(&mut self, playing: bool, holding_for_hud: bool) {
        self.hud_playing = playing;
        self.hud_holding = holding_for_hud;
    }

    pub fn player_transform(&mut self, window: [f32; 2], scale: f32, alpha: f32) {
        let origin = [0.0; 2];
        crate::frame::set_player_transform(&mut self.tree, window, origin, scale, alpha);
    }

    pub(crate) fn set_fail_progress(&mut self, ms: Option<f64>) {
        if let Some(b) = self.built.as_mut()
            && (ms.is_some() || b.failing)
        {
            b.failing = ms.is_some();
            crate::frame::set_fail_transform(&mut self.tree, b.host, ms);
        }
    }

    pub fn update_entry_fade(&mut self, elapsed_ms: f64) {
        if let Some(b) = self.built.as_ref() && b.hud.show_hud() {
            b.hud.update_entry_fade(&mut self.tree, elapsed_ms);
        }
    }

    /// Appends the HUD's drawing to `scene` in window pixels (after the playfield).
    pub fn draw(&mut self, scene: &mut Scene) {
        let Some(b) = self.built.as_ref() else { return };
        self.tree.refresh();
        // the Argon bar path shaders (health bar, score panel) ride on their quads
        b.hud.set_shaders(&self.tree, &mut self.emitter.shaders);
        scene.set_window_space(true);
        self.emitter.emit(&self.tree, scene, EmitOptions::default());
    }

    fn build(&mut self, v: &PlayView, epoch: u64) {
        let pf = v.pf;
        let objects: Vec<(f64, f64)> = pf.map.objects.iter().map(|o| (o.start_time, o.end_time)).collect();
        let hud_mods = hud_mods(v.mods, &self.extras, self.recording.as_ref().map_or(v.auto, |r| r.1));
        let setup = HudSetup {
            replay_loaded: v.auto || self.recording.is_some(),
            key_overlay: crate::settings::key_overlay(),
            first_hit_time: pf.first_hit_ms(),
            last_hit_time: pf.end_ms(),
            objects,
            clock_start_time: pf.lead_in_ms(),
            hud_mods,
            breaks: pf.map.breaks.iter().map(|b| (b.start_time, b.end_time)).collect(),
            hit_windows: pf.hit_windows().unwrap_or_else(|| osu_core::HitWindows::for_overall_difficulty(f64::from(pf.map.difficulty.od))),
            username: self.recording.as_ref().map_or(if v.auto { "Autoplay" } else { GUEST }, |r| &r.0).to_owned(),
        };
        // Hud::new schedules the initial transforms. A recycled tree can still be at the previous
        // play's final timestamp. The live update restores both clocks after construction.
        self.tree.set_clock_time(self.clock, 0.0);
        self.tree.set_clock_time(ClockId(0), 0.0);
        let host = container(&mut self.tree, self.content, "Container");
        self.tree.set_anchor(host, Anchor::CENTRE);
        self.tree.set_origin(host, Anchor::CENTRE);
        let layer = playfield_layer(pf, v.window);
        let mut hud = Hud::new(&mut self.tree, host, HudConfig { skin: self.skin, setup, counter_stores: self.stores, textures: self.textures.clone(), clock: self.clock, playfield_skin_layer: layer, legacy: self.legacy.as_ref().filter(|_| self.skin == HudSkin::Legacy).map(|(_, s)| s.clone()) });
        if let Some(scores) = &self.local_scores {
            hud.gameplay_leaderboard.set_local_scores(&mut self.tree, &hud.setup, &self.textures, Arc::clone(scores));
        }
        // osu-rs practice tool: the watched replay's timeline marks on the song progress bar
        if let Some(data) = self.timeline.as_ref() {
            hud.set_replay_timeline(&mut self.tree, data);
        }
        if self.hit_error_readout.is_some() { hud.set_hit_error_readout(&mut self.tree, self.hit_error_readout) }
        self.built = Some(Built { host, hud, epoch, failing: false });
        if self.pp.is_none() {
            let end_times: Arc<[f64]> = pf.map.objects.iter().map(|o| o.end_time).collect();
            self.pp = self.map_bytes.as_ref().and_then(|b| PpFeed::start(Arc::clone(b), end_times, v.mods, &self.extras, v.rate, self.pp_sync));
            if self.pp.is_some() {
                self.pp_spawns += 1;
            }
        }
    }

    /// The window changed size: the root, the scaling and the playfield's place follow (a HUD in place stays).
    fn resize(&mut self, v: &PlayView) {
        if v.window != self.size {
            self.size = v.window;
            let root = self.tree.root();
            self.tree.set_size(root, v2(v.window[0], v.window[1]));
            set_scaling(&mut self.tree, self.content, v2(v.window[0], v.window[1]));
        }
        // also when the `Gameplay` scaling rectangle moves: the border follows the playfield (the setters ignore an unchanged value)
        if let Some(b) = &self.built {
            let (pos, size) = playfield_layer(v.pf, v.window);
            self.tree.set_position(b.hud.playfield_layer, pos);
            self.tree.set_size(b.hud.playfield_layer, size);
        }
    }
}

/// `DrawableRuleset.Playfield.SkinnableComponentScreenSpaceDrawQuad` in the HUD's own units: the playfield's border, which is the
/// playfield grown by an object radius at the map's circle size on every side.
// lazer: osu.Game.Rulesets.Osu/UI/OsuPlayfield.cs OsuPlayfield.SkinnableComponentScreenSpaceDrawQuad (PlayfieldBorder) and
// OsuPlayfield.ApplyBeatmap (`borderContainer.Padding`)
fn playfield_layer(pf: &Playfield, window: [f32; 2]) -> (Vec2, Vec2) {
    let l = crate::scaling::layout(window);
    let pad = OBJECT_RADIUS * pf.map.objects.first().map_or(0.5, |o| o.scale) * l.scale;
    let k = ui_scale(v2(window[0], window[1]));
    let pos = v2((l.offset[0] - pad) / k, (l.offset[1] - pad) / k);
    let size = v2((512.0 * l.scale + 2.0 * pad) / k, (384.0 * l.scale + 2.0 * pad) / k);
    (pos, size)
}

#[cfg(test)]
mod tests {
    use super::*;
    use osu_lazer::playfield::flashlight::FlashlightSettings;

    #[test]
    fn pp_gets_the_mods_lazers_calculator_reads() {
        let mods = Mods::from_codes("HD+DT").unwrap();
        let none = pp_mods(&mods, &ModExtras::default(), mods.rate);
        assert_eq!(none.bits, 8);
        assert!(!none.traceable && !none.hd_only_fade_approach_circles);
        let extras = ModExtras { no_fail: true, flashlight: Some(FlashlightSettings::default()), only_fade_approach_circles: true, ..ModExtras::default() };
        let m = pp_mods(&mods, &extras, mods.rate);
        assert_eq!(m.bits, 8 | 1 | 1024, "HD, NF and FL");
        assert!(m.hd_only_fade_approach_circles);
        assert_eq!(m.clock_rate, Some(1.5));
        let tc = pp_mods(&Mods::none(), &ModExtras { traceable: true, ..ModExtras::default() }, 1.0);
        assert!(tc.traceable && tc.bits == 0);
        // Sudden Death and Perfect change neither calculator
        assert_eq!(pp_mods(&Mods::none(), &ModExtras { sudden_death: true, ..ModExtras::default() }, 1.0).bits, 0);
        assert!(!none.plain_rate && !m.plain_rate, "DT is a mod");
    }

    #[test]
    fn pp_gets_blinds_and_the_maps_own_mods() {
        let blinds = pp_mods(&Mods::none(), &ModExtras { blinds: true, ..ModExtras::default() }, 1.0);
        assert!(blinds.blinds && blinds.perf_score().blinds);
        // Relax and Autopilot are legacy bits the skills and the score both read
        let mut m = Mods::none();
        m.assist.relax = true;
        let rx = pp_mods(&m, &ModExtras::default(), 1.0);
        assert!(rx.bits & 128 != 0 && rx.perf_score().relax);
        // the play's own Random (with the seed it drew) and Target Practice
        let mut m = Mods::from_codes("RD:Seed=77;AngleSharpness=4").unwrap();
        let rd = pp_mods(&m, &ModExtras::default(), 1.0);
        assert_eq!(rd.random.map(|r| (r.seed, r.angle_sharpness)), Some((77, 4.0)));
        assert!(rd.bits & osu_pp::Mods::RANDOM_BIT != 0);
        m = Mods::from_codes("TP:Seed=5;Metronome=false").unwrap();
        assert_eq!(pp_mods(&m, &ModExtras::default(), 1.0).target_practice.map(|t| (t.seed, t.metronome)), Some((5, false)));
    }

    #[test]
    fn pp_takes_the_practice_speed_as_a_plain_rate() {
        // no speed mod, a practice speed (`--rate`, the speed keys)
        let m = pp_mods(&Mods::none(), &ModExtras::default(), 1.3);
        assert_eq!(m.clock_rate, Some(1.3));
        assert!(m.plain_rate);
        assert_eq!(pp_mods(&Mods::none(), &ModExtras::default(), 1.0).clock_rate, None);
    }

    /// lazer: `ModIcon.updateExtendedInformation`: a rate mod whose speed is not its default shows
    /// that speed (`Mod.ExtendedIconInformation`) and the adjustment marker
    /// (`Mod.HasNonDefaultSettings`); a default speed shows neither. Difficulty Adjust with one
    /// override shows that override (`OsuModDifficultyAdjust.ExtendedIconInformation`).
    #[test]
    fn hud_mods_carry_extended_information_and_the_non_default_marker() {
        let mut mods = Mods::from_codes("DT").unwrap();
        mods.rate = 1.25;
        let hud = hud_mods(&mods, &ModExtras::default(), false);
        assert_eq!(hud.len(), 1);
        assert_eq!(hud[0].acronym, "DT");
        assert_eq!(hud[0].extended, "1.25x");
        assert!(hud[0].has_non_default_settings);

        let mods = Mods::from_codes("DT").unwrap();
        let hud = hud_mods(&mods, &ModExtras::default(), false);
        assert_eq!(hud[0].extended, "", "the default 1.50x is not written out");
        assert!(!hud[0].has_non_default_settings);

        let mut mods = Mods::none();
        mods.overrides.ar = Some(9.5);
        let hud = hud_mods(&mods, &ModExtras::default(), false);
        assert_eq!((hud[0].acronym, hud[0].extended.as_str()), ("DA", "AR9.5"));
        assert!(hud[0].has_non_default_settings);

        // Nightcore is the Double Time code the play carries when the menu picked NC.
        let mut mods = Mods::from_codes("DT").unwrap();
        mods.rate = 1.3;
        let extras = ModExtras { nightcore: true, ..ModExtras::default() };
        let hud = hud_mods(&mods, &extras, false);
        assert_eq!((hud[0].acronym, hud[0].extended.as_str()), ("NC", "1.30x"));
    }

    /// The probe cache: a picture probed by existence, animation or frames answers later requests with the same
    /// decoded pixels (shared `Arc`, so no second decode), broken/missing names answer as before and are not
    /// retained, the byte bound holds, and layer order / the map skin's gate are unchanged.
    #[test]
    fn probe_cache_shares_decodes_and_keeps_lookup_semantics() {
        fn save(dir: &std::path::Path, name: &str, pixel: [u8; 4]) {
            image::RgbaImage::from_pixel(4, 4, image::Rgba(pixel)).save(dir.join(name)).expect("picture");
        }
        fn skin(dir: &std::path::Path) -> osu_skin::Skin {
            osu_skin::Skin::from_folder(dir, osu_skin::SkinOptions::default()).expect("skin folder")
        }
        let user_dir = tempfile::tempdir().expect("user folder");
        save(user_dir.path(), "hitcircle.png", [10, 0, 0, 255]);
        for i in 0..3 {
            save(user_dir.path(), &format!("followpoint-{i}.png"), [20 + i as u8, 0, 0, 255]);
        }
        std::fs::write(user_dir.path().join("broken.png"), b"not a picture").expect("broken picture");
        let fallback_dir = tempfile::tempdir().expect("fallback folder");
        save(fallback_dir.path(), "hitcircle.png", [30, 0, 0, 255]);
        save(fallback_dir.path(), "fallbackonly.png", [7, 0, 0, 255]);
        let stack = Arc::new(osu_skin::SkinStack::new(skin(user_dir.path()), Some(skin(fallback_dir.path()))));
        let src = StackSource::new(Arc::clone(&stack));

        // Exists then texture, twice: the same decoded pixels come back (a re-decode would allocate a new `Arc`).
        assert!(src.exists_in(0, "hitcircle"));
        let first = src.texture_in(0, "hitcircle").expect("hitcircle");
        assert_eq!(&first.rgba[0..4], &[10, 0, 0, 255], "the user's layer wins over the fallback");
        let again = src.texture_in(0, "hitcircle").expect("hitcircle again");
        assert!(Arc::ptr_eq(&first.rgba, &again.rgba), "the second texture request decoded again");

        // Animated probe, then the frames twice (and through `animation_in`): same decodes, same frame length.
        assert!(src.animated_in(0, "followpoint", "-"));
        let frames = src.frames_in(0, "followpoint", "-").expect("frames");
        assert_eq!(frames.frames.len(), 3);
        assert_eq!(frames.frame_length_ms, f64::from(1000.0f32 / 3.0), "lazer divides `1000f` by the frame count");
        let frames_again = src.animation_in(0, "followpoint").expect("frames again");
        for (a, b) in frames.frames.iter().zip(&frames_again.frames) {
            assert!(Arc::ptr_eq(&a.rgba, &b.rgba), "a frame decoded again");
        }
        assert_eq!(&frames.frames[1].rgba[0..4], &[21, 0, 0, 255]);

        // Retain only successes, within the bound; the stack's own decode cache holds no pixels after the probes.
        let cached = src.probes.borrow();
        assert_eq!(cached.bytes, 4 * 64, "hitcircle plus three followpoint frames of 4x4 RGBA");
        assert!(cached.bytes <= PROBE_CACHE_MAX_BYTES);
        drop(cached);
        assert_eq!(stack.cache_stats().1, 0);

        // Broken and missing pictures are absent, as before, and are not retained.
        assert!(!src.exists_in(0, "broken"));
        assert!(src.texture_in(0, "broken").is_none());
        assert!(!src.exists_in(0, "nosuchpicture"));
        assert_eq!(src.probes.borrow().bytes, 4 * 64);

        // Provider order through the chain: only the fallback has this picture.
        assert!(!src.exists_in(0, "fallbackonly"));
        let only = src.texture("fallbackonly").expect("the fallback's picture");
        assert_eq!(&only.rgba[0..4], &[7, 0, 0, 255]);

        // The map skin's layer answers nothing with `BeatmapSkins` off, even for a picture it has.
        let map_dir = tempfile::tempdir().expect("map folder");
        save(map_dir.path(), "hitcircle.png", [99, 0, 0, 255]);
        let gated = StackSource::new(Arc::new(
            osu_skin::SkinStack::new(skin(user_dir.path()), None).with_beatmap(skin(map_dir.path()), false, true),
        ));
        assert!(!gated.exists_in(0, "hitcircle"));
        assert!(gated.texture_in(0, "hitcircle").is_none());
        assert_eq!(&gated.texture("hitcircle").expect("the user's hitcircle").rgba[0..4], &[10, 0, 0, 255]);
    }

    fn memory_skin(ini: &str, names: &[&str], options: osu_skin::SkinOptions) -> osu_skin::Skin {
        let mut png = std::io::Cursor::new(Vec::new());
        image::RgbaImage::from_pixel(4, 4, image::Rgba([255; 4])).write_to(&mut png, image::ImageFormat::Png).unwrap();
        let mut files = osu_skin::FileSet::new();
        if !ini.is_empty() {
            files.insert_memory("skin.ini", ini.as_bytes().to_vec());
        }
        for n in names {
            files.insert_memory(&format!("{n}.png"), png.get_ref().clone());
        }
        osu_skin::Skin::from_files("test", files, options).unwrap()
    }

    fn field(stack: osu_skin::SkinStack) -> osu_lazer::legacy::LegacyFieldSkin {
        let mut stores: Vec<(u32, osu_render::FontStore)> = Vec::new();
        osu_lazer::legacy::LegacyFieldSkin::load(&mut stores, &StackSource::new(Arc::new(stack)), "test").unwrap()
    }

    fn classic() -> osu_skin::Skin {
        memory_skin("", &["sliderb", "cursor", "cursortrail"], osu_skin::SkinOptions { is_classic_default: true, ..Default::default() })
    }

    #[test]
    fn slider_ball_settings_come_from_the_skin_with_the_ball() {
        let ball = |ini: &str, names: &[&str]| {
            let b = field(osu_skin::SkinStack::new(memory_skin(ini, names, Default::default()), Some(classic()))).slider_ball.unwrap();
            (b.colour, b.allow_tint)
        };
        let white = osu_ui::Color4::WHITE;
        assert_eq!(ball("[General]\nVersion: 2.5\n", &["sliderb"]), (white, false));
        assert_eq!(ball("[General]\nAllowSliderBallTint: 0\n", &["sliderb"]), (white, false));
        assert_eq!(ball("[General]\nAllowSliderBallTint: 1\n[Colours]\nSliderBall: 255,0,0\n", &["sliderb"]), (osu_ui::Color4::new(1.0, 0.0, 0.0, 1.0), true));
        // the classic skin's ball keeps the classic settings, whatever the user's skin.ini says
        assert_eq!(ball("[General]\nAllowSliderBallTint: 0\n[Colours]\nSliderBall: 255,0,0\n", &[]), (colour(osu_skin::Colour::new(2, 170, 255, 255)), true));
    }

    #[test]
    fn cursor_settings_come_from_the_skin_with_each_picture() {
        let user = || memory_skin("[General]\nCursorRotate: 0\nCursorCentre: 0\nCursorTrailRotate: 0\n", &["cursor", "cursortrail"], Default::default());
        let get = |stack| {
            let c = field(stack).cursor;
            (c.rotate, c.centre, c.trail_rotate, c.trail_centre)
        };
        assert_eq!(get(osu_skin::SkinStack::new(user(), Some(classic()))), (false, false, false, false));
        let map = memory_skin("[General]\nMode: 0\n", &["cursor"], Default::default());
        assert_eq!(get(osu_skin::SkinStack::new(user(), Some(classic())).with_beatmap(map, true, true)), (true, true, false, false));
    }

    #[test]
    fn a_maps_slider_points_are_not_used() {
        let points = ["sliderpoint10", "sliderpoint30"];
        let user = memory_skin("[General]\nVersion: 2.5\n", &["slidertickmiss", "sliderendmiss"], Default::default());
        let map = memory_skin("osu file format v14\n[General]\nMode: 0\n", &points, Default::default());
        let f = field(osu_skin::SkinStack::new(user, Some(classic())).with_beatmap(map, true, true));
        assert!(f.slider_point_10.is_none() && f.slider_point_30.is_none());
        assert!(f.judgement("LargeTickMiss").is_some() && f.judgement("IgnoreMiss").is_some(), "the user's misses are not blocked");
        // the same pictures in an old user skin are
        let f = field(osu_skin::SkinStack::new(memory_skin("[General]\nVersion: 1.0\n", &points, Default::default()), Some(classic())));
        assert!(f.slider_point_10.is_some() && f.slider_point_30.is_some());
    }

    #[test]
    fn restart_race_ignores_stale_generation_after_reset() {
        let (tx, _rx) = rtrb::RingBuffer::<PpEvent>::new(16);
        let (mut resp_tx, resp_rx) = rtrb::RingBuffer::<(u32, f64)>::new(16);
        let mut feed = PpFeed {
            tx,
            resp_rx,
            worker: None,
            closed: Arc::new(std::sync::atomic::AtomicBool::new(false)),
            cur_gen: 0,
            generation: Arc::new(std::sync::atomic::AtomicU32::new(0)),
            fed: 0,
            done: Arc::new(std::sync::atomic::AtomicU32::new(0)),
            work_ns: Arc::new(std::sync::atomic::AtomicU64::new(0)),
            evals: Arc::new(std::sync::atomic::AtomicU32::new(0)),
            history: None,
            wait: false,
            last: Some(50.0),
            rate: 1.0,
            end_times: Arc::from([]),
            overflow: None,
        };
        // Restart bumps generation and clears the displayed value.
        feed.reset_value();
        assert_eq!(feed.sync_and_read(), None);
        // Simulate worker that checked gen == 0 before reset, got preempted, and now publishes gen 0's pp.
        resp_tx.push((0, 123.45)).unwrap();
        assert_eq!(feed.sync_and_read(), None, "stale generation response must be ignored after reset");
        // A response for the new generation (1) is accepted.
        resp_tx.push((1, 42.0)).unwrap();
        assert_eq!(feed.sync_and_read(), Some(42.0));
    }

    #[test]
    fn a_watched_replay_builds_a_replay_hud_with_its_players_name() {
        let Some(assets) = crate::skin::asset_dir() else { return };
        const CIRCLE: &[u8] = b"osu file format v14\n[General]\nMode:0\n[Difficulty]\nHPDrainRate:5\nCircleSize:4\nOverallDifficulty:5\nApproachRate:9\nSliderMultiplier:1.4\nSliderTickRate:1\n[TimingPoints]\n0,500,4,1,0,100,1,0\n[HitObjects]\n256,192,10000,1,0,0:0:0:0:\n";
        let map = Arc::new(osu_core::load_playable(CIRCLE, &Mods::none()).unwrap());
        let pf = Playfield::new(Arc::clone(&map));
        let input = InputFrame::default();
        let keys = crate::legacy::overlay::KeyOverlay::new();
        let mut hud = LazerHud::from_parts(Parts::read(&assets).unwrap());
        for (auto, replay_loaded, username, want_at) in [(false, true, "Player", false), (false, true, "Bot", true), (true, true, "Autoplay", true), (false, false, "Guest", false)] {

            hud.begin_play(HudSkin::Argon);
            if replay_loaded && !auto {
                let mut replay = crate::offscreen::Replay::from_frames(&map, &[]);
                replay.recording = Some((username.into(), 0, want_at));
                hud.set_play_source(Default::default(), Some(&replay));
            }
            let mut play = crate::play::PlayMode::new(Arc::clone(&map));
            hud.update(&mut play, &PlayView { pf: &pf, t: 9900.0, input: &input, keys: &keys, window: [1280.0, 720.0], mods: &Mods::none(), rate: 1.0, auto, hold: Default::default() });
            let setup = &hud.built.as_ref().expect("the HUD is built").hud.setup;
            assert_eq!(setup.replay_loaded, replay_loaded, "username {username}");
            assert_eq!(setup.username, username);
            assert_eq!(setup.hud_mods.iter().any(|m| m.acronym == "AT"), want_at, "username {username}");
        }
    }
}
