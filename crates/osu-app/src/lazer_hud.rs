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
use osu_lazer::hud::{Hud, HudFrame, HudJudgement, HudSetup, HudSkin, HudTextures, KeyState};
use osu_render::{FontStore, Scene, UiImage};
use osu_ui::{v2, Axes, ClockId, EmitOptions, Emitter, Kind, NodeId, Tree, Vec2};
use osu_judge::HitResult;
use std::path::Path;
use std::sync::Arc;

/// `OsuHitObject.OBJECT_RADIUS`
const OBJECT_RADIUS: f32 = 64.0;
/// The leaderboard row of a player who is not logged in (`APIAccess.LocalUser` offline).
const GUEST: &str = "Guest";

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

/// The skin chain of a file skin as the HUD reads it (`ISkinSource` over `DefaultLegacySkin` and the user's skin).
pub(crate) struct StackSource(pub(crate) osu_skin::SkinStack);

impl StackSource {
    fn image(t: &osu_skin::Texture) -> SkinImage {
        SkinImage { name: t.file.trim_end_matches(".png").to_string(), width: t.width, height: t.height, scale: t.scale, rgba: t.rgba.clone() }
    }
}

impl LegacySkinSource for StackSource {
    fn layers(&self) -> usize {
        self.0.layers().len()
    }

    fn texture_in(&self, layer: usize, name: &str) -> Option<SkinImage> {
        // lazer: `BeatmapSkinProvidingContainer.AllowTextureLookup`: the map's skin answers only with `BeatmapSkins` on
        if !self.0.serves_textures(layer) {
            return None;
        }
        self.0.layer(layer).texture(name).ok().flatten().map(|t| StackSource::image(&t))
    }

    fn animation_in(&self, layer: usize, name: &str) -> Option<SkinAnimation> {
        // the numbered frames only: a plain image is `texture_in`
        if !self.0.serves_textures(layer) {
            return None;
        }
        self.0.layer(layer).texture(&format!("{name}-0")).ok().flatten()?;
        let spec = osu_skin::AnimationSpec { apply_config_frame_rate: true, ..osu_skin::AnimationSpec::new(name, true, true) };
        let anim = self.0.animation_in_layer(layer, &spec).ok().flatten()?;
        Some(SkinAnimation { frames: anim.frames.iter().map(|t| StackSource::image(t)).collect(), frame_length_ms: anim.frame_length_ms.unwrap_or(1000.0 / 60.0) })
    }

    fn frames_in(&self, layer: usize, name: &str, sep: &str) -> Option<SkinAnimation> {
        // `GetTextures(name, animatable: true, animationSeparator: sep)`: the numbered frames only (a plain image is `texture_in`)
        if !self.0.serves_textures(layer) {
            return None;
        }
        self.0.layer(layer).texture(&format!("{name}{sep}0")).ok().flatten()?;
        let spec = osu_skin::AnimationSpec { separator: sep, apply_config_frame_rate: true, ..osu_skin::AnimationSpec::new(name, true, true) };
        let anim = self.0.animation_in_layer(layer, &spec).ok().flatten()?;
        Some(SkinAnimation { frames: anim.frames.iter().map(|t| StackSource::image(t)).collect(), frame_length_ms: anim.frame_length_ms.unwrap_or(1000.0 / 60.0) })
    }

    fn is_default_layer(&self, layer: usize) -> bool {
        self.0.layer(layer).options().is_classic_default
    }

    /// The settings of the osu! ruleset's pieces over the chain (`ISkinSource.GetConfig`: the first source that answers).
    fn field_config(&self) -> osu_lazer::legacy::LegacyFieldConfig {
        let stack = &self.0;
        let colour = |c: osu_skin::Colour| osu_ui::Color4::new(f32::from(c.r) / 255.0, f32::from(c.g) / 255.0, f32::from(c.b) / 255.0, f32::from(c.a) / 255.0);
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
            slider_ball: stack.custom_colour("SliderBall").map_or(osu_ui::Color4::WHITE, |l| colour(l.value)),
            allow_slider_ball_tint: stack.config(|c| c.allow_slider_ball_tint()).is_some_and(|l| l.value),
            spinner_no_blink: stack.config(|c| c.spinner_no_blink()).is_some_and(|l| l.value),
            spinner_background: colour(stack.spinner_background()),
            score_prefix: score.prefix,
            score_overlap: score.overlap,
            cursor_expand: stack.cursor_expand(),
            cursor_rotate: stack.cursor_rotate(),
            cursor_centre: stack.cursor_centre(),
            cursor_trail_rotate: stack.config(|c| c.cursor_trail_rotate()).is_none_or(|l| l.value),
            star_break_additive: colour(stack.star_break_additive()),
        }
    }

    fn config(&self) -> LegacyHudConfig {
        let score = self.0.font(osu_skin::Font::Score);
        let combo = self.0.font(osu_skin::Font::Combo);
        let text = self.0.custom_colour("InputOverlayText").map(|l| l.value);
        LegacyHudConfig {
            score_prefix: score.prefix,
            score_overlap: score.overlap,
            combo_prefix: combo.prefix,
            combo_overlap: combo.overlap,
            input_overlay_text: text.map_or(osu_ui::Color4::BLACK, |c| osu_ui::Color4::new(f32::from(c.r) / 255.0, f32::from(c.g) / 255.0, f32::from(c.b) / 255.0, f32::from(c.a) / 255.0)),
        }
    }
}

/// Live performance points of the play in progress (`osu_pp::LivePp`), fed from the judge's counts. The calculator is not
/// `Send`, so it is built and run on a thread of its own (it decodes the map and rates its difficulty once): the frame only
/// sends the judge's counts when an object was judged and reads the last number back, and the counter shows nothing until
/// the calculator is ready.
struct PpFeed {
    tx: std::sync::mpsc::Sender<osu_pp::Judged>,
    /// The last pp as `f64` bits; `PP_NONE` before the first.
    out: Arc<std::sync::atomic::AtomicU64>,
    /// Objects sent to the calculator.
    fed: u32,
    /// Objects the calculator has taken (`u32::MAX`: it could not start).
    done: Arc<std::sync::atomic::AtomicU32>,
    /// Offscreen pictures wait for the calculator after each feed, so a picture does not depend on thread timing.
    wait: bool,
    last: Option<f64>,
    /// The speed the calculator rates the map at.
    rate: f64,
}

const PP_NONE: u64 = u64::MAX;

impl PpFeed {
    fn start(bytes: Arc<[u8]>, mods: &Mods, extras: &ModExtras, rate: f64, wait: bool) -> Option<Self> {
        let m = pp_mods(mods, extras, rate);
        let (tx, rx) = std::sync::mpsc::channel::<osu_pp::Judged>();
        let out = Arc::new(std::sync::atomic::AtomicU64::new(PP_NONE));
        let put = Arc::clone(&out);
        let done = Arc::new(std::sync::atomic::AtomicU32::new(0));
        let done_put = Arc::clone(&done);
        std::thread::Builder::new()
            .name("live-pp".into())
            .spawn(move || {
                let started = std::time::Instant::now();
                let Ok(mut calc) = osu_pp::LivePp::new(&bytes, &m) else {
                    done_put.store(u32::MAX, std::sync::atomic::Ordering::Release);
                    return;
                };
                println!("timing: live pp calculator ready in {:.1} ms (on its own thread)", started.elapsed().as_secs_f64() * 1000.0);
                while let Ok(state) = rx.recv() {
                    if let Some(p) = calc.next(state) {
                        put.store(p.to_bits(), std::sync::atomic::Ordering::Release);
                    }
                    done_put.fetch_add(1, std::sync::atomic::Ordering::Release);
                }
            })
            .ok()?;
        Some(Self { tx, out, fed: 0, done, wait, last: None, rate })
    }

    /// The pp after every object the calculator has taken so far.
    // shortcut: a slider counts when its head is judged (the judge's Great/Ok/Meh/Miss counts are per head), where lazer's
    // calculator counts it at its end; a practice seek starts the calculator again at the first object, so pp after a seek
    // rates the first objects' difficulty; upgrade with a calculator that can start at an object.
    fn update(&mut self, judge: &osu_judge::Judge) -> Option<f64> {
        let s = judge.score();
        let (n300, n100, n50, misses) = (s.count(HitResult::Great), s.count(HitResult::Ok), s.count(HitResult::Meh), s.count(HitResult::Miss));
        let judged = n300 + n100 + n50 + misses;
        if self.fed < judged {
            let state = osu_pp::Judged {
                max_combo: s.max_combo,
                n300,
                n100,
                n50,
                misses,
                slider_end_hits: s.count(HitResult::SliderTailHit),
                large_tick_hits: s.count(HitResult::LargeTickHit),
                large_tick_misses: s.count(HitResult::LargeTickMiss),
                accuracy: Some(s.accuracy()),
                legacy_total_score: None,
            };
            for _ in self.fed..judged {
                let _ = self.tx.send(state);
            }
            self.fed = judged;
        }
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
        let bits = self.out.load(std::sync::atomic::Ordering::Acquire);
        if bits != PP_NONE {
            self.last = Some(f64::from_bits(bits));
        }
        self.last
    }
}

/// The play's mods as `osu-pp` takes them (legacy bits, the rate, the overrides, Traceable).
// lazer: OsuPerformanceCalculator reads NF (the miss multiplier), SO, RX, AP, BL, HD, TC, FL and Classic's NoSliderHeadAccuracy (lazer's
// usingClassicSliderAccuracy) from `score.Mods`, and the difficulty calculator HD, TC, FL, RX and AP for the ratings and EZ, HR and difficulty
// adjust, Mirror, Random and Target Practice through the playable beatmap; Sudden Death, Perfect, Strict Tracking, Alternate, Single Tap,
// Accuracy Challenge, Autoplay and Cinema change nothing in either, so they are not passed.
fn pp_mods(m: &Mods, extras: &ModExtras, rate: f64) -> osu_pp::Mods {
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
        fonts.prewarm_chars("Venera-Bold", "0123456789.,%x", &mut prewarm_images);
        Ok(Parts { fonts, counter, textures, prewarm_images })
    }
}

/// What one play has built.
struct Built {
    host: NodeId,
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
    /// The mods of the play that `Mods` does not hold (Traceable, Flashlight, No Fail, Sudden Death, Perfect): shown in the mod display, passed to pp.
    extras: ModExtras,
    /// Reused each frame.
    judgements: Vec<HudJudgement>,
    /// Glyph UI images to upload into the renderer's atlas before the first frame of play.
    prewarm_images: Vec<UiImage>,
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
        LazerHud { tree, clock, stores, textures, emitter: Emitter::new(), content, size, skin: HudSkin::Argon, legacy: None, built: None, map_bytes: None, pp: None, pp_sync: false, extras: ModExtras::default(), judgements: Vec::with_capacity(64), prewarm_images }
    }

    /// Glyph UI images that should be uploaded to the atlas before the first frame of play.
    pub fn prewarm_images(&self) -> &[UiImage] {
        &self.prewarm_images
    }

    pub fn skin(&self) -> HudSkin {
        self.skin
    }

    /// Reads the HUD pictures of the file skin `choice` (`--skin`) named `name`, once per skin: the next play with the same skin reuses them.
    pub fn load_file_skin(&mut self, choice: Option<&str>, name: &str, map: Option<&crate::legacy::beatmap::MapSkin>) -> Result<(), String> {
        let key = map.map_or_else(|| name.to_string(), |m| format!("{name}+{}", m.key()));
        if self.legacy.as_ref().is_some_and(|(n, _)| *n == key) {
            return Ok(());
        }
        let picked = crate::legacy::beatmap::pick_with(choice, map)?.ok_or_else(|| format!("{name} is not a skin of image files"))?;
        let stack = match map {
            Some(m) => m.stack(picked.user, picked.fallback),
            None => osu_skin::SkinStack::new(picked.user, picked.fallback),
        };
        let source = StackSource(stack);
        let skin = LegacyHudSkin::load(&mut self.tree, &source, &format!("skin:{key}")).map_err(|e| format!("the HUD pictures of {name}: {e}"))?;
        self.legacy = Some((key, skin));
        Ok(())
    }

    /// A new play with the layout of `skin`: the HUD of the last play goes, the next `update` builds this play's.
    pub fn begin_play(&mut self, skin: HudSkin) {
        self.end_play();
        self.skin = skin;
        crate::overlay::set_classic_hud(skin == HudSkin::Legacy);
    }

    /// The mods of the play about to start that `Mods` does not hold (call before the first `update` of the play).
    pub fn set_extra_mods(&mut self, extras: ModExtras) {
        self.extras = extras;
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

    /// The play is over: its HUD's nodes are freed.
    pub fn end_play(&mut self) {
        self.pp = None;
        if let Some(mut b) = self.built.take() {
            b.hud.dispose_pools(&mut self.tree);
            self.tree.remove(b.host);
        }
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
        self.update_for_player(judge, v, crate::frame::PlayerTransform::IDENTITY, None);
    }

    pub(crate) fn update_for_player(&mut self, judge: &mut dyn Judging, v: &PlayView, player: crate::frame::PlayerTransform, entry_ms: Option<f64>) {
        judge.set_hud_feed(true);
        self.resize(v);
        let epoch = judge.hud_epoch();
        if self.built.as_ref().is_some_and(|b| b.epoch != epoch) {
            self.end_play();
        }
        if self.built.is_none() {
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
        if self.pp.as_ref().is_some_and(|p| (p.rate - v.rate).abs() > 1e-9)
            && let Some(bytes) = self.map_bytes.as_ref()
        {
            self.pp = PpFeed::start(Arc::clone(bytes), v.mods, &self.extras, v.rate, self.pp_sync);
        }
        if let (Some(pp), Some(j)) = (self.pp.as_mut(), judge.field_judge()) {
            state.performance_points = pp.update(j);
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
        // lazer: GameplayScoreCounter's scoreDisplayMode binding (the setting can change under the open settings overlay)
        b.hud.set_score_display_classic(&mut self.tree, crate::settings::classic_score());
        b.hud.set_fade_playfield(&mut self.tree, crate::settings::fade_playfield());
        // lazer: SoloPlayer.cs SoloPlayer and ReplayPlayer.cs ReplayPlayer enable ShowLeaderboard.
        b.hud.gameplay_leaderboard.set_visibility(&mut self.tree, crate::settings::gameplay_leaderboard(), true, false);
        b.hud.hold.update(&mut self.tree, &v.hold, std::time::Instant::now());
        b.hud.frame(&mut self.tree, &HudFrame { time: v.t, state, cursor: v2(p[0], p[1]), judgements: &self.judgements });
    }

    pub fn player_transform(&mut self, window: [f32; 2], scale: f32, alpha: f32) {
        let origin = [0.0; 2];
        crate::frame::set_player_transform(&mut self.tree, window, origin, scale, alpha);
    }

    pub fn update_entry_fade(&mut self, elapsed_ms: f64) {
        if let Some(b) = self.built.as_ref() {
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
        let mut mods = self.extras.play_codes(v.mods);
        if v.auto {
            mods.push("AT");
        }
        let setup = HudSetup {
            replay_loaded: v.auto,
            key_overlay: crate::settings::key_overlay(),
            first_hit_time: pf.first_hit_ms(),
            last_hit_time: pf.end_ms(),
            objects,
            clock_start_time: pf.lead_in_ms(),
            mods,
            breaks: pf.map.breaks.iter().map(|b| (b.start_time, b.end_time)).collect(),
            hit_windows: pf.hit_windows().unwrap_or_else(|| osu_core::HitWindows::for_overall_difficulty(f64::from(pf.map.difficulty.od))),
            username: if v.auto { "Autoplay".to_string() } else { GUEST.to_string() },
        };
        let host = container(&mut self.tree, self.content, "Container");
        let layer = playfield_layer(pf, v.window);
        let hud = Hud::new(&mut self.tree, host, HudConfig { skin: self.skin, setup, counter_stores: self.stores, textures: self.textures.clone(), clock: self.clock, playfield_skin_layer: layer, legacy: self.legacy.as_ref().filter(|_| self.skin == HudSkin::Legacy).map(|(_, s)| s.clone()) });
        self.built = Some(Built { host, hud, epoch });
        self.pp = self.map_bytes.as_ref().and_then(|b| PpFeed::start(Arc::clone(b), v.mods, &self.extras, v.rate, self.pp_sync));
    }

    /// The window changed size: the root, the scaling and the playfield's place follow (a HUD in place stays).
    fn resize(&mut self, v: &PlayView) {
        if v.window != self.size {
            self.size = v.window;
            let root = self.tree.root();
            self.tree.set_size(root, v2(v.window[0], v.window[1]));
            set_scaling(&mut self.tree, self.content, v.window);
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
    let k = ui_scale(window);
    let pos = v2((l.offset[0] - pad) / k, (l.offset[1] - pad) / k);
    let size = v2((512.0 * l.scale + 2.0 * pad) / k, (384.0 * l.scale + 2.0 * pad) / k);
    (pos, size)
}

/// `ScalingContainer`'s scale: `DrawSizePreservingFillContainer` with a 1366x768 target fills the window.
fn ui_scale(window: [f32; 2]) -> f32 {
    (window[0] / 1366.0).max(window[1] / 768.0)
}

fn container(tree: &mut Tree, parent: NodeId, type_name: &'static str) -> NodeId {
    let n = tree.add(parent, Kind::Container);
    tree.set_type_name(n, type_name);
    tree.set_relative_size_axes(n, Axes::BOTH);
    tree.set_width(n, 1.0);
    tree.set_height(n, 1.0);
    n
}

/// osu.Game's `ScalingContainer` + `DrawSizePreservingFillContainer` (target 1366x768): the node the game's screens go to.
fn scaling_content(tree: &mut Tree, root: NodeId) -> NodeId {
    let sizeable = container(tree, root, "SizeableAlwaysInputContainer");
    let scaling = container(tree, sizeable, "ScalingDrawSizePreservingFillContainer");
    osu_lazer::ui_scale::apply(tree, scaling);
    let content = container(tree, scaling, "Container");
    let size = tree.node(tree.root()).size;
    set_scaling(tree, content, [size.x, size.y]);
    content
}

fn set_scaling(tree: &mut Tree, content: NodeId, window: [f32; 2]) {
    let scale = ui_scale(window);
    tree.set_scale(content, v2(scale, scale));
    let inv = 1.0 / scale;
    tree.set_width(content, inv);
    tree.set_height(content, inv);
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
}
