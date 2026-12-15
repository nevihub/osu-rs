//! Headless capture of the playfield's tree at the oracle's snapshot times: what the `playfield_check` example and
//! `tests/it/argon_playfield.rs` compare with the oracle's `ui-tree player --skin argon --step-ms 4` dump. No GPU needed.

use crate::argon::{ArgonSkin, SkinKind};
use crate::triangles::TrianglesTextures;
use crate::break_tracker::{gameplay_start_time, BreakTracker};
use crate::playfield::{Playfield, PlayfieldAssets};
use osu_core::{load_playable, Mods};
use osu_judge::{golden, Judge, Judgement, ReplayPasses};
use osu_render::FontStore;
use osu_ui::*;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;

/// The oracle's frame step (`--step-ms 4`).
pub const STEP_MS: f64 = 4.0;

fn manifest_dir() -> std::path::PathBuf {
    std::env::var_os("CARGO_MANIFEST_DIR").map_or_else(|| std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")), std::path::PathBuf::from)
}

/// The repository root (the folder with `reference/`): the nearest ancestor of the crate that has `reference/maps`, so a git
/// worktree whose `reference/` is a link to the main checkout's works as well.
pub fn root() -> PathBuf {
    let mut dir = manifest_dir().join("../..");
    for _ in 0..8 {
        if dir.join("reference/maps").is_dir() {
            return dir;
        }
        dir = dir.join("..");
    }
    manifest_dir().join("../..")
}

pub fn assets() -> PathBuf {
    root().join(".assets/lazer")
}

pub fn fonts() -> FontStore {
    let dir = assets();
    let mut store = FontStore::new(100.0);
    for w in ["Regular", "Light", "SemiBold", "Bold"] {
        store.add_font_files(&dir, &format!("Fonts.Torus.Torus-{w}")).expect("lazer fonts in .assets/lazer");
    }
    // `OsuFont.Numeric` (the Triangles skin's hit circle numbers and judgements)
    for w in ["Bold", "Light", "Black"] {
        store.add_font_files(&dir, &format!("Fonts.Venera.Venera-{w}")).expect("lazer fonts in .assets/lazer");
    }
    store
}

pub struct Snap {
    pub time: f64,
    pub gameplay: f64,
}

/// The snapshot times of an oracle dump (`time`, `gameplay_time`).
pub fn oracle_snaps(path: &Path) -> Vec<Snap> {
    let text = std::fs::read_to_string(path).expect("oracle dump");
    let v: serde_json::Value = serde_json::from_str(&text).expect("oracle json");
    v["snapshots"].as_array().expect("snapshots").iter().map(|s| Snap { time: s["time"].as_f64().expect("time"), gameplay: s["gameplay_time"].as_f64().expect("gameplay_time") }).collect()
}

/// The types of the playfield layers kept besides the hit objects, and the prefix their paths get: a path relative to the
/// `OsuPlayfield` node (`pf.<child index>...`), as `check/subset_objects.py` rewrites the golden's, so the comparison does not depend
/// on how deep the playfield sits in the player's tree.
pub const LAYER_TYPES: [&str; 3] = ["FollowPointRenderer", "JudgementContainer", "OsuCursorContainer"];

/// The hit object subtrees of the tree and the follow point and judgement layers of the playfield, as the oracle writes them with
/// `--only-present` (a node that is not present is left out with everything under it).
///
/// `only`: keeps only those hit object and layer types (a check of a port that is not finished; `check/subset_objects.py` reads
/// `OSU_LAZER_PF_ONLY` with the same list for the golden). `None` keeps them all.
pub fn object_lines(tree: &Tree, stale: &mut HashMap<String, serde_json::Value>, only: Option<&[String]>) -> Vec<String> {
    let allowed = |ty: &str| only.as_ref().is_none_or(|o| o.iter().any(|t| t == ty));
    let mut all = Vec::new();
    osu_ui::dump::dump_node(tree, tree.root(), &|id| osu_ui::dump::lifetime_state(tree, id), &mut all);
    let mut out = Vec::new();
    let mut top: Option<String> = None;
    let mut top_ho = String::new();
    let mut skip: Option<String> = None;
    let mut playfield: Option<String> = None;
    let mut layer: Option<String> = None;
    let mut layer_is_cursor = false;
    for line in all {
        let mut v: serde_json::Value = serde_json::from_str(&line).expect("dump line");
        let path = v["path"].as_str().expect("path").to_string();
        let ty = v["type"].as_str().unwrap_or("").to_string();
        let ty = ty.as_str();
        if playfield.is_none() && ty == "OsuPlayfield" {
            playfield = Some(path.clone());
        }
        if layer.as_ref().is_some_and(|l| path != *l && !path.starts_with(&format!("{l}."))) {
            layer = None;
        }
        if layer.is_none() && top.is_none() && LAYER_TYPES.contains(&ty) && allowed(ty) && playfield.as_ref().is_some_and(|p| path.starts_with(&format!("{p}."))) {
            layer = Some(path.clone());
            layer_is_cursor = ty == "OsuCursorContainer";
            skip = None;
        }
        if let Some(layer_root) = &layer {
            if let Some(s) = &skip {
                if path.starts_with(s.as_str()) {
                    continue;
                }
                skip = None;
            }
            if v["present"] != true && std::env::var_os("DUMP_ALL").is_none() {
                skip = Some(format!("{path}."));
                continue;
            }
            // the cursor container is keyed by its own subtree (its index among the playfield's children differs from lazer's)
            let renamed = if layer_is_cursor { format!("cursor{}", &path[layer_root.len()..]) } else { format!("pf{}", &path[playfield.as_ref().expect("playfield").len()..]) };
            v["path"] = serde_json::Value::String(renamed);
            out.push(v.to_string());
            continue;
        }
        if v.get("hit_object").is_some() && matches!(ty, "DrawableHitCircle" | "DrawableSlider" | "DrawableSpinner") && allowed(ty) && top.as_ref().is_none_or(|t| !path.starts_with(&format!("{t}."))) {
            top = Some(path.clone());
            top_ho = v["hit_object"].to_string();
            skip = None;
        } else if top.as_ref().is_some_and(|c| !path.starts_with(&format!("{c}."))) {
            top = None;
        }
        if top.is_none() {
            continue;
        }
        if let Some(s) = &skip {
            if path.starts_with(s.as_str()) {
                continue;
            }
            skip = None;
        }
        if v["present"] != true && std::env::var_os("DUMP_ALL").is_none() {
            skip = Some(format!("{path}."));
            continue;
        }
        // shortcut: lazer creates a `SkinnableSound`'s pooled samples in `LoadComplete`; our `add_samples` makes them at construction, so
        // under a node that is only `Ready` (never alive yet) they are left out of the dump, as the oracle's tree has none there.
        if ty == "PoolableSkinnableSample" && v["load_state"] == "Ready" {
            skip = Some(format!("{path}."));
            continue;
        }
        // shortcut: a node that was never alive keeps the `DrawColourInfo` it had when it was first read: the framework does not carry
        // colour invalidations to children that are not alive. The oracle first reads it in its first dump that shows the node, so
        // the first dump's value is kept for the later ones (PROVEN: linear.osu, repeat at 6213 ms, dim 0.7647 still shown at 5900 ms
        // when its container is white).
        let top_path = top.clone().expect("inside an object");
        let rel = path.strip_prefix(top_path.as_str()).unwrap_or(&path).to_string();
        let key = format!("{top_ho}|{rel}");
        if v["load_state"] == "Ready" && v.get("draw_colour").is_some() {
            match stale.get(&key) {
                Some(colour) => {
                    let mut v2 = v.clone();
                    v2["draw_colour"] = colour.clone();
                    out.push(v2.to_string());
                    continue;
                }
                None => {
                    stale.insert(key, v["draw_colour"].clone());
                }
            }
        } else {
            stale.remove(&key);
        }
        out.push(line);
    }
    out
}

thread_local! {
    static USER_SKIN_DIR: std::cell::RefCell<Option<std::path::PathBuf>> = const { std::cell::RefCell::new(None) };
}

/// The folder of a user skin that the `SkinKind::Legacy` captures of this thread put in front of the classic skin (the oracle's
/// `--skin-folder`); `None` (the default) is the classic skin alone.
pub fn set_user_skin_dir(dir: Option<std::path::PathBuf>) {
    USER_SKIN_DIR.with(|d| *d.borrow_mut() = dir);
}

/// The gameplay settings a capture can change, the ones the oracle's `--setting` sets (lazer's defaults).
#[derive(Clone, Copy, Debug)]
pub struct PlaySettings {
    /// `OsuSetting.HitLighting`
    pub hit_lighting: bool,
    /// `OsuRulesetSetting.HitAnimations`
    pub hit_animations: bool,
    /// `OsuRulesetSetting.SnakingInSliders`
    pub snaking_in: bool,
    /// `OsuRulesetSetting.SnakingOutSliders`
    pub snaking_out: bool,
    /// `OsuSetting.IncreaseFirstObjectVisibility`
    pub first_object_vis: bool,
    /// `OsuSetting.ComboColourNormalisationAmount`
    pub combo_norm: f32,
    /// `Playfield.DisplayJudgements`
    pub display_judgements: bool,
    /// `OsuRulesetSetting.ShowCursorTrail`
    pub cursor_trail: bool,
    /// `OsuRulesetSetting.ShowCursorRipples` (lazer's default is off)
    pub cursor_ripples: bool,
    /// `OsuSetting.GameplayCursorSize` (lazer's default is 1)
    pub cursor_size: f32,
    /// `OsuSetting.AutoCursorSize` (lazer's default is off)
    pub auto_cursor_size: bool,
    /// Use the live judgement's particle draw node for pixel comparisons.
    /// Tree-only captures keep a single drawable to match the oracle hierarchy.
    pub particle_quads: bool,
    /// The capture host's base audio offset in ms. Original fixtures used Windows.
    pub platform_offset: f64,
}

impl Default for PlaySettings {
    fn default() -> Self {
        PlaySettings { hit_lighting: true, hit_animations: true, snaking_in: true, snaking_out: true, first_object_vis: true, combo_norm: 0.2, display_judgements: true, cursor_trail: true, cursor_ripples: false, cursor_size: 1.0, auto_cursor_size: false, particle_quads: false, platform_offset: osu_judge::ReferenceClock::WINDOWS_BASE_AUDIO_OFFSET }
    }
}

/// A map played by lazer's autoplay replay through the playfield.
pub struct Capture {
    pub tree: Tree,
    pub playfield: Playfield,
    pub judge: Judge,
    pub driver: ReplayPasses,
    pub out: Vec<Judgement>,
    pub passes: u64,
    /// A file skin's capture: the skip overlay's four triangle draws follow the first pass (`pass`).
    legacy_draws: bool,
    /// Whether the last pass ended its host frame (`ReplayPass::time == reference`): the oracle's snapshot comes after the whole frame.
    frame_done: bool,
    /// The host frame the passes are in (one per distinct `ReplayPass::reference`), for the trail's step clock.
    host_frame: u64,
    /// The reference of the current host frame (the trail clock stands still within it).
    trail_reference: Option<f64>,
    /// On a negative gameplay start, the reference past which the step clock lags the frame count by one (see
    /// `advance_trail_clock`): the rate-adjusted platform offset, or `None` when the gameplay start is not negative.
    trail_lag_after: Option<f64>,
    trail_lagged: bool,
    /// The Flashlight mod (`--mods FL`): updated by every pass; the caller draws it with `Flashlight::draw`.
    pub flashlight: Option<crate::playfield::flashlight::Flashlight>,
    /// The flashlight's node and the shaders the emit walk reads (`Emitter::shaders`): the caller copies them to its emitter.
    pub flashlight_node: Option<NodeId>,
    pub shaders: QuadShaders,
    /// `Player`'s `BreakTracker` (`IsBreakTime` feeds the flashlight).
    pub breaks: BreakTracker,
    window: [f32; 2],
    live: Vec<crate::playfield::flashlight::LiveSlider>,
    stale: HashMap<String, serde_json::Value>,
    /// the hit object and layer types a snapshot keeps (`None`: all), see `object_lines`
    pub only: Option<Vec<String>>,
}

/// The headless fixtures ship PCM WAVs. Use their frame counts in place of the live
/// audio engine's sample bank for PausableSkinnableSound.Length.
fn pcm_duration(bytes: &[u8]) -> Option<f64> {
    if bytes.get(..4)? != b"RIFF" || bytes.get(8..12)? != b"WAVE" {
        return None;
    }
    let mut chunks = bytes.get(12..)?;
    let mut format = None;
    while chunks.len() >= 8 {
        let len = u32::from_le_bytes(chunks[4..8].try_into().ok()?) as usize;
        let data = chunks.get(8..8 + len)?;
        match &chunks[..4] {
            b"fmt " if data.get(..2)? == [1, 0] => {
                let rate = u32::from_le_bytes(data.get(4..8)?.try_into().ok()?);
                let align = u16::from_le_bytes(data.get(12..14)?.try_into().ok()?);
                format = Some((rate, align));
            }
            b"data" => {
                let (rate, align) = format?;
                let frames = len.checked_div(usize::from(align))?;
                return (rate != 0).then(|| frames as f64 / f64::from(rate) * 1000.0);
            }
            _ => {}
        }
        chunks = chunks.get(8 + len + (len & 1)..)?;
    }
    None
}

fn fixture_sample_lengths(skin: &ArgonSkin, dirs: &[PathBuf], map: &osu_core::PlayableBeatmap) -> crate::argon::SampleLengths {
    let resources = assets();
    let mut lengths = crate::argon::SampleLengths::new();
    for o in &map.objects {
        let osu_core::HitObjectKind::Slider(sl) = &o.kind else { continue };
        for k in 0..sl.nested.len() {
            if sl.nested[k].kind == osu_core::NestedKind::Head {
                continue;
            }
            for sample in sl.nested_samples(k) {
                lengths.entry(sample.clone()).or_insert_with(|| {
                    if skin.kind != SkinKind::Legacy {
                        let name = crate::argon::samples::sample_name_for(Some(skin), sample).replace('/', ".");
                        let wav = resources.join(format!("Samples.{name}.wav"));
                        return std::fs::read(wav).ok().and_then(|b| pcm_duration(&b)).unwrap_or(0.0);
                    }
                    dirs.iter().find_map(|dir| sample.lookup_names().find_map(|lookup| {
                        let name = lookup.to_string();
                        let file = format!("{}.wav", name.rsplit('/').next()?);
                        pcm_duration(&std::fs::read(dir.join(file)).ok()?)
                    })).unwrap_or(0.0)
                });
            }
        }
    }
    lengths
}

fn stage(map: &str, playable: &Arc<osu_core::PlayableBeatmap>, [width, height]: [u32; 2], kind: SkinKind, codes: &str, cfg: &PlaySettings) -> (Tree, Playfield, BreakTracker) {
    let first = &playable.objects[0];
    let root = root();
    let visibility = crate::argon::visibility::VisibilityMods { hidden: codes.contains("HD"), only_fade_approach_circles: false, traceable: codes.contains("TC"), increase_first_object_visibility: cfg.first_object_vis, target_practice: codes.contains("TP") };
    let mut tree = Tree::new();
    tree.set_fonts(fonts());
    let mut textures = TextureStore::new(assets(), "resources", 2.0);
    let approach = textures.get("Gameplay/osu/approachcircle").expect("approach circle texture in .assets/lazer");
    let mut dirs = Vec::new();
    let skin = match kind {
        SkinKind::Argon => ArgonSkin::new(approach).with_spinner_glow(textures.get("Gameplay/osu/spinner-glow").expect("spinner-glow texture in .assets/lazer")),
        SkinKind::Triangles => {
            let disc = textures.get("Gameplay/osu/disc").expect("disc texture in .assets/lazer");
            let ring_glow = textures.get("Gameplay/osu/ring-glow").expect("ring-glow texture in .assets/lazer");
            let fa = root.join("reference/upstream/osu-framework/osu.Framework/Resources/Fonts/FontAwesome5");
            let asterisk = crate::triangles::load_asterisk(&fa).expect("asterisk glyph");
            ArgonSkin::triangles(approach, TrianglesTextures { disc, ring_glow, asterisk, pools: Default::default() })
        }
        SkinKind::Legacy => {
            // lazer's DefaultLegacySkin ("classic"): the pictures are the skin's files in `.assets/lazer-classic`
            // (`set_user_skin_dir`: a user skin of image files in front of it, as the oracle's `--skin-folder`)
            dirs.extend(USER_SKIN_DIR.with(|d| d.borrow().clone()));
            // The oracle appends [oracle-skin] to the imported skin's name.
            // LegacyFieldSkin records the classic store for its fallback textures.
            let user_name = dirs.first().and_then(|d| std::fs::read_to_string(d.join("skin.ini")).ok()).and_then(|ini| {
                ini.lines().find_map(|l| l.strip_prefix("Name:").map(|n| n.trim().to_string()))
            });
            let label = user_name.map_or_else(|| "skin:osu! \"classic\" (2013)".to_string(), |n| format!("skin:{n} [oracle-skin]"));
            dirs.push(root.join(".assets/lazer-classic"));
            let folder = crate::hud::legacy::FolderSkinStack::new(&dirs);
            let mut legacy = crate::legacy::LegacyFieldSkin::load(&mut tree, &folder, &label).expect("the classic skin's pictures");
            legacy.particle_quads = cfg.particle_quads;
            ArgonSkin::legacy(approach, Arc::new(legacy))
        }
    };
    let mut skin = skin;
    skin.sample_lengths = Some(Arc::new(fixture_sample_lengths(&skin, &dirs, playable)));
    skin.hit_lighting = cfg.hit_lighting;
    skin.hit_animations = cfg.hit_animations;
    skin.snaking_in = cfg.snaking_in;
    skin.snaking_out = cfg.snaking_out;
    skin.combo_colour_normalisation = cfg.combo_norm;
    let fa = root.join("reference/upstream/osu-framework/osu.Framework/Resources/Fonts/FontAwesome5");
    let pf_assets = PlayfieldAssets::load(&mut textures, &fa).expect("playfield assets");

    // shortcut: lazer's other drawables draw from the framework `RNG` before the first judgement (the player's load, the cursor smoke
    // and whatever else is not ported); the numbers are fitted per map to the oracle's ring explosions (PROVEN by the explosions'
    // directions: linear 14, repeat_sliders 10, spinner_heavy 14). Upgrade when those drawables are ported and draw for themselves.
    crate::rng::reseed(crate::rng::ORACLE_SEED);
    // (the Triangles skin's pieces draw from seeded generators, and its judgements from none)
    let predraws = match (kind, map) {
        (SkinKind::Triangles, _) => 0,
        // PROVEN (`ORACLE_RNG_LOG` of the old-style spinner run): the file skin's smoke trail takes ten draws when its `SmokeSegment`s are
        // built at load (`OsuLegacySkinTransformer.GetDrawableComponent`); the skip overlay's triangles take four more after the cursor's first
        // particle (`pass`)
        (SkinKind::Legacy, _) => 10,
        (_, "linear" | "spinner_heavy") => 14,
        (_, "repeat_sliders") => 10,
        _ => 10,
    };
    for _ in 0..predraws {
        crate::rng::next_single();
    }
    let tree_root = tree.root();
    tree.set_size(tree_root, v2(width as f32, height as f32));
    // lazer's gameplay clock starts at `Math.Min(0, GameplayStartTime)` and the player's drawables load there (the legacy cursor's spin
    // starts at its `LoadComplete`; PROVEN: oracle repeat_sliders, whose rotation is 0 at -1968 ms)
    tree.set_clock_time(ClockId(0), gameplay_start_time(Some((first.start_time, first.time_preempt))).min(0.0));
    let mut playfield = Playfield::new(&mut tree, tree_root, ClockId(0), Arc::clone(playable), skin, pf_assets, 0);
    playfield.set_visibility(visibility);
    playfield.display_judgements = cfg.display_judgements;
    playfield.set_show_cursor_trail(&mut tree, cfg.cursor_trail);
    playfield.set_show_cursor_ripples(cfg.cursor_ripples);
    // `OsuCursor.CalculateCursorScale` (the app sets it each frame from the settings; lazer applies it at load)
    let cursor_scale = Playfield::cursor_scale_for(cfg.cursor_size, cfg.auto_cursor_size, playable.difficulty.cs);
    if cursor_scale != 1.0 {
        playfield.set_cursor_scale(&mut tree, cursor_scale);
    }
    let breaks = BreakTracker::new(gameplay_start_time(Some((first.start_time, first.time_preempt))), playable.breaks.iter().map(|b| (b.start_time, b.end_time)));
    (tree, playfield, breaks)
}

fn load_skip_overlay(start_time: f64, display_time: f64) {
    if !crate::hud::skip::has_skip_period(start_time, display_time) {
        return;
    }
    // lazer: `TrianglesV2.LoadComplete` of the skip overlay's button: `addTriangles` draws four numbers for its first triangle, right after the
    // cursor's first particle (the break spewer spawns it in the first update; PROVEN: the oracle's draws 10 to 13, then 14 to 17)
    for _ in 0..4 {
        crate::rng::next_single();
    }
}

/// The flat fixture painter has no drawable tree to advance the framework RNG.
/// Run the classic skin's effects on the same input passes and judgements. Only
/// the raw random angles cross over. The painter evaluates its own transforms.
pub struct ClassicEffects {
    tree: Tree,
    field: Playfield,
    breaks: BreakTracker,
    first: bool,
}

impl ClassicEffects {
    pub fn new(map: &Arc<osu_core::PlayableBeatmap>, size: [u32; 2]) -> Self {
        let (tree, mut field, breaks) = stage("", map, size, SkinKind::Legacy, "", &PlaySettings::default());
        field.judgements.miss_rolls = Some(Vec::new());
        Self { tree, field, breaks, first: true }
    }

    pub fn pass(&mut self, input: &osu_judge::ReplayFrame, judge: &Judge, raised: &[Judgement]) {
        self.field.set_clock(&mut self.tree, input.time);
        self.field.set_break_time(self.breaks.update(input.time, judge.all_judged()));
        self.field.set_input(&mut self.tree, input.x, input.y, input.left, input.right);
        self.field.begin_frame(&mut self.tree, judge, raised);
        if std::mem::take(&mut self.first) {
            load_skip_overlay(self.breaks.gameplay_start_time(), input.time);
        }
    }

    pub fn finish_frame(&mut self) -> impl Iterator<Item = (usize, f32)> + '_ {
        self.field.finish_frame(&mut self.tree);
        self.field.judgements.miss_rolls.as_mut().expect("recording angles").drain(..)
    }
}

impl Capture {
    /// The real player-driven kiai spewer and its activation state, for
    /// comparison with the oracle's player_kiai_particles samples.
    pub fn kiai_spewer(&self) -> Option<(&super::particles::Spewer, bool)> {
        let spewer = &self.playfield.cursor.particles.as_ref()?.kiai_spewer;
        Some((spewer, spewer.active))
    }

    /// `map`: the name of `reference/maps/<map>.osu` and `reference/golden/<map>.NM.autoplay.json`.
    pub fn new(map: &str, width: u32, height: u32) -> Capture {
        Self::with_skin(map, width, height, SkinKind::Argon)
    }

    /// `new` with the skin of the oracle's `--skin` (`argon` or `triangles`).
    pub fn with_skin(map: &str, width: u32, height: u32, kind: SkinKind) -> Capture {
        Self::with_mods(map, width, height, kind, "")
    }

    /// `with_skin` with the oracle's `--mods` (`HD`, `TC`, `HD+TC`, ...: the mods that change what the objects look like). The replay
    /// is the autoplay of the map without mods (the same frames: Hidden changes no timing).
    pub fn with_mods(map: &str, width: u32, height: u32, kind: SkinKind, codes: &str) -> Capture {
        let root = root();
        let map_bytes = std::fs::read(root.join(format!("reference/maps/{map}.osu"))).expect("reference map");
        let frames_doc: serde_json::Value = serde_json::from_slice(&std::fs::read(root.join(format!("reference/golden/{map}.NM.autoplay.json"))).expect("autoplay golden")).expect("autoplay json");
        let frames = golden::parse_frames(&frames_doc).expect("autoplay frames").frames;
        Self::from_parts(map, &map_bytes, frames, width, height, kind, codes)
    }

    /// `with_mods` for a map given as text and a replay given as frames (`name`: what the fitted RNG draws are keyed by).
    pub fn from_parts(map: &str, map_bytes: &[u8], frames: Vec<osu_judge::ReplayFrame>, width: u32, height: u32, kind: SkinKind, codes: &str) -> Capture {
        Self::from_parts_with(map, map_bytes, frames, width, height, kind, codes, &PlaySettings::default())
    }

    /// `with_mods` with the gameplay settings of the oracle's `--setting` (lazer's defaults are `PlaySettings::default()`).
    pub fn with_settings(map: &str, width: u32, height: u32, kind: SkinKind, codes: &str, cfg: &PlaySettings) -> Capture {
        let root = root();
        let map_bytes = std::fs::read(root.join(format!("reference/maps/{map}.osu"))).expect("reference map");
        let frames_doc: serde_json::Value = serde_json::from_slice(&std::fs::read(root.join(format!("reference/golden/{map}.NM.autoplay.json"))).expect("autoplay golden")).expect("autoplay json");
        let frames = golden::parse_frames(&frames_doc).expect("autoplay frames").frames;
        Self::from_parts_with(map, &map_bytes, frames, width, height, kind, codes, cfg)
    }

    /// `from_parts` with gameplay settings.
    #[allow(clippy::too_many_arguments)]
    pub fn from_parts_with(map: &str, map_bytes: &[u8], frames: Vec<osu_judge::ReplayFrame>, width: u32, height: u32, kind: SkinKind, codes: &str, cfg: &PlaySettings) -> Capture {
        // (osu-core knows the difficulty and rate mods; the others change what is drawn only)
        let core_codes: Vec<&str> = codes.split('+').filter(|c| matches!(c.split(':').next(), Some("HR" | "EZ" | "DT" | "HT" | "HD")) || c.starts_with("CL") || c.starts_with("TP")).collect();
        let mods = Mods::from_codes(&core_codes.join("+")).expect("mod codes");
        let playable = Arc::new(load_playable(map_bytes, &mods).expect("map"));
        let judge = Judge::new(Arc::clone(&playable));
        let first = &playable.objects[0];
        // lazer: the reference clock runs at the mods' rate (`ReferenceClock::with_start_rate` in osu-judge, the
        // derived hand-over: the track takes over when the time minus the host platform offset, rate-adjusted,
        // reaches 0). At rate 1 this is the sequence the NM captures were taken with, unchanged.
        let driver = ReplayPasses::new_with_offset(&frames, first.start_time, first.time_preempt, STEP_MS, playable.mods.rate, cfg.platform_offset);

        let (mut tree, playfield, breaks) = stage(map, &playable, [width, height], kind, codes, cfg);
        let tree_root = tree.root();
        // DrawableRuleset: the flashlight is an overlay above the ruleset; the cursor draws above it (a proxy, as the golden's pixels show)
        let flashlight_node = codes.contains("FL").then(|| {
            let node = crate::playfield::flashlight::add_node(&mut tree, tree_root);
            let layer = tree.add(tree_root, Kind::Container);
            tree.create_proxy(layer, playfield.cursor_node());
            node
        });
        let flashlight = codes.contains("FL").then(|| crate::playfield::flashlight::Flashlight::new(crate::playfield::flashlight::FlashlightSettings::default()));
        let trail_lag_after = (first.start_time - first.time_preempt.max(2000.0) < 0.0).then_some(cfg.platform_offset * playable.mods.rate);
        Capture { tree, playfield, judge, driver, out: Vec::new(), passes: 0, legacy_draws: matches!(kind, SkinKind::Legacy), frame_done: true, host_frame: 0, trail_reference: None, trail_lag_after, trail_lagged: false, flashlight, flashlight_node, shaders: QuadShaders::default(), breaks, window: [width as f32, height as f32], live: Vec::new(), stale: HashMap::new(), only: None }
    }

    /// lazer: `CursorTrail`'s own clock (`new FramedClock()`, replaced by the oracle with its host step clock, which moves
    /// `STEP_MS` once per host frame: `UiHost.UpdateFrame`): the trail fades and a disjoint trail adds its parts on that
    /// clock, so it stands still within a host frame however many frame-stable sub-passes the frame has (`LegacyCursorTrail.Update`
    /// runs on each, but `Time.Current` is the host frame's). `reference` is the pass's host frame (`ReplayPass::reference`):
    /// a new value is a new host frame. The clock is relative to the first pass; the constant host offset before it cancels
    /// (the trail anchors its offset and `lastTrailTime` at its first update, as lazer's clock starts at its load).
    ///
    /// On a negative gameplay start the reference count gains one frame at the decoupled clock's hand-over to the track
    /// (lazer: `DecouplingFramedClock.ProcessFrame`, `pendingSourceRestartAfterNegativeSeek`): the oracle's dumps put the
    /// host 64 frames ahead of the reference on linear/spinner throughout, but 63 ahead on repeat_sliders once the
    /// reference passes the platform offset, so the step clock lags the count by one frame from then (it stands still
    /// for that frame). Without it a disjoint trail's parts land one frame early along the path after the hand-over.
    pub fn advance_trail_clock(&mut self, reference: f64) {
        if self.trail_reference != Some(reference) {
            if self.trail_reference.is_some() {
                self.host_frame += 1;
            }
            self.trail_reference = Some(reference);
        }
        if self.trail_lag_after.is_some_and(|o| reference > o) {
            self.trail_lagged = true;
        }
        self.playfield.set_trail_clock((self.host_frame - u64::from(self.trail_lagged)) as f64 * STEP_MS);
    }

    /// One replay pass: judge, clock, playfield update. Returns the pass time; the caller ends it with `finish_frame`.
    pub fn pass(&mut self) -> f64 {
        let pass = self.driver.next().expect("ReplayPasses is endless");
        let from = self.out.len();
        self.judge.update(pass.time, osu_core::Vec2::new(pass.input.x, pass.input.y), pass.input.left, pass.input.right, &mut self.out);
        self.playfield.set_clock(&mut self.tree, pass.time);
        // lazer: Player.IsBreakTime (BreakTracker.Update on the gameplay clock; ScoreProcessor.HasCompleted once every object is judged); the
        // cursor's break particles follow it, and it changes before the frame's input
        let break_time = self.breaks.update(pass.time, self.judge.all_judged());
        self.playfield.set_break_time(break_time);
        self.playfield.set_input(&mut self.tree, pass.input.x, pass.input.y, pass.input.left, pass.input.right);
        self.advance_trail_clock(pass.reference);
        self.playfield.begin_frame(&mut self.tree, &self.judge, &self.out[from..]);
        if let Some(f) = self.flashlight.as_mut() {
            self.playfield.live_sliders(&mut self.live);
            let at = Playfield::to_window(self.window, pass.input.x, pass.input.y);
            if self.passes == 0 {
                // lazer's gameplay clock runs from 0 and the light has been following the replay's cursor since its first mouse event
                // (4 ms steps): start it where that has led by the first pass. Before the gameplay start it is break time.
                let mut pre = BreakTracker::new(self.breaks.gameplay_start_time(), std::iter::empty());
                let mut t = 0.0;
                while t < pass.time - 4.0 {
                    let in_break = pre.update(t, false);
                    f.update(t, at, 0, in_break, &[]);
                    t += 4.0;
                }
            }
            f.update(pass.time, at, self.judge.score().combo as i32, break_time, &self.live);
            if let Some(node) = self.flashlight_node {
                f.apply(&mut self.shaders, node, Playfield::pixels_per_osu_pixel(self.window));
            }
        }
        if self.passes == 0 && self.legacy_draws {
            load_skip_overlay(self.breaks.gameplay_start_time(), pass.time);
        }
        self.passes += 1;
        self.frame_done = self.passes == 1 || pass.time == pass.reference;
        pass.time
    }

    /// Update to the requested host frame, including any sub-frame inputs.
    /// Even a replay stamp at 43780 and a reference time at 43780.000000000007
    /// are separate passes. Only the final pass supplies the captured tree.
    pub fn advance_to(&mut self, gameplay: f64) -> Vec<String> {
        loop {
            let time = self.pass();
            if time >= gameplay - 1e-6 && self.frame_done {
                if (time - gameplay).abs() > 1e-3 {
                    eprintln!("note: wanted gameplay time {gameplay}, the passes went to {time}");
                }
                // SpriteText.Size computes the characters when it is read (the oracle reads every node)
                self.tree.flush_text();
                let lines = object_lines(&self.tree, &mut self.stale, self.only.as_deref());
                self.playfield.finish_frame(&mut self.tree);
                return lines;
            }
            // lazer: FrameStabilityContainer.UpdateSubTree can repeat within a host
            // frame. GameHost.UpdateFrame generates the draw tree just once after
            // those updates. In particular, a replay input between ticks must not
            // replace CircularContainer's radius from the previous draw.
            if self.frame_done {
                self.playfield.finish_frame(&mut self.tree);
            }
        }
    }
}

/// One snapshot of the document `playfield_check` writes (`first`: the document's head comes with it).
pub fn snapshot_json(map: &str, width: u32, height: u32, snap: &Snap, png: &str, lines: &[String], first: bool) -> String {
    snapshot_json_skin("argon", map, width, height, snap, png, lines, first)
}

/// `snapshot_json` for the oracle's `--skin` named `skin`.
#[allow(clippy::too_many_arguments)]
pub fn snapshot_json_skin(skin: &str, map: &str, width: u32, height: u32, snap: &Snap, png: &str, lines: &[String], first: bool) -> String {
    let head = if first {
        format!("{{\"schema\":1,\"target\":\"player\",\"size\":[{width},{height}],\"skin\":\"{skin}\",\"root\":\"osu-lazer playfield_check ({map})\",\"snapshots\":[")
    } else {
        ",".to_string()
    };
    format!("{head}{{\"time\":{},\"gameplay_time\":{},\"png\":\"{png}\",\"node_count\":{},\"nodes\":[{}]}}", snap.time, snap.gameplay, lines.len(), lines.join(","))
}
