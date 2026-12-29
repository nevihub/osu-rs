//! Skin-sweep renderer (`tools/skin-sweep/sweep.py`): renders osu-rs's Lazer
//! (Legacy/classic) playfield for one arbitrary user skin folder at the
//! snapshot times of an oracle dump, writing `<map>.t<time>.png` frames for
//! the python side to diff against the oracle's own pixels.
//!
//! Ignored by default; driven entirely by environment variables:
//! - `SKIN_SWEEP_SKIN`: skin folder (absolute, or relative to the repo root);
//!   `none` renders the classic skin alone (the harness sanity baseline).
//! - `SKIN_SWEEP_DUMP`: oracle `ui-tree player ... --pixels` dump JSON.
//! - `SKIN_SWEEP_MAP`: reference map name (`reference/maps/<map>.osu`).
//! - `SKIN_SWEEP_OUT`: folder the PNGs are written to (created if missing).
//! - `SKIN_SWEEP_PLAIN=1`: render through `playfield::capture::Capture` and
//!   its `FolderSkinStack` instead (the pre-sweep harness path, kept for A/B
//!   evidence: that stack's `field_config` is the trait default, so a user
//!   skin's `skin.ini` settings are ignored there).
//!
//! The default path replicates `capture::stage` and `Capture::pass`/
//! `advance_to` (same replay driver, judge, RNG pre-draws, particle quads,
//! platform offset 0 off Windows as `legacy_pixels.rs`), but over a source
//! that resolves the user skin's `skin.ini` the way the app does
//! (`osu-app`'s `StackSource::field_config` over `osu-skin`'s config chain):
//! the ini is parsed here with `osu-skin`'s `LegacySkinDecoder` semantics
//! (comment stripping, `[Colours]` combo list in file order, flat values
//! dictionary, version template 1.0 / `latest` = 2.7) and animation frame
//! lengths follow the providing layer's `AnimationFramerate`. The goal is
//! player-facing presentation, which is what the app draws.
//!
//! Driven by `tools/skin-sweep/sweep.py`, e.g.:
//! `cargo test --profile fasttest -p osu-lazer --test it skin_sweep::render -- --ignored --nocapture --exact`
//! with `CARGO_TARGET_DIR=$HOME/cargo-target-skinsweep`.
//! Failures (a skin our loader cannot read, a missing dump) panic loudly so
//! the sweep records them per skin.

use osu_lazer::argon::visibility::VisibilityMods;
use osu_lazer::argon::ArgonSkin;
use osu_lazer::break_tracker::{gameplay_start_time, BreakTracker};
use osu_lazer::hud::legacy::{FolderSkinStack, LegacyHudConfig, LegacySkinSource, SkinAnimation, SkinImage};
use osu_lazer::legacy::{LegacyFieldConfig, LegacyFieldSkin};
use osu_lazer::playfield::capture::{assets, fonts, oracle_snaps, root, STEP_MS};
use osu_lazer::playfield::{Playfield, PlayfieldAssets};
use osu_render::{RenderConfig, Renderer, Scene};
use osu_ui::{ClockId, Color4, EmitOptions, Emitter, TextureStore, Tree};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;

fn required_path(name: &str) -> PathBuf {
    std::env::var_os(name).map(PathBuf::from).unwrap_or_else(|| panic!("skin_sweep: {name} is not set"))
}

fn skin_folder(base: &Path, path: PathBuf) -> Option<PathBuf> {
    (path.as_os_str() != "none").then(|| base.join(path))
}

#[test]
fn only_bare_none_selects_classic_without_a_skin_folder() {
    let base = Path::new("repo");
    assert_eq!(skin_folder(base, "none".into()), None);
    assert_eq!(skin_folder(base, "./none".into()), Some(base.join("none")));
    let absolute = Path::new(env!("CARGO_MANIFEST_DIR")).join("skins/none");
    assert_eq!(skin_folder(base, absolute.clone()), Some(absolute));
}

// ---------------------------------------------------------------------------
// skin.ini subset (osu-skin ini.rs semantics for the keys the playfield reads)
// ---------------------------------------------------------------------------

#[derive(Default)]
struct Ini {
    name: Option<String>,
    version: Option<f64>,
    combos: Vec<[u8; 3]>,
    colours: HashMap<String, [u8; 4]>,
    values: HashMap<String, String>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Sec {
    General,
    Colours,
    Catch,
    Metadata,
    Other,
}

fn parse_byte(s: &str) -> Option<u8> {
    let v: i64 = s.trim().parse().ok()?;
    u8::try_from(v).ok()
}

fn ini_bool(v: &str) -> Option<bool> {
    let t = v.trim();
    if t.eq_ignore_ascii_case("true") {
        return Some(true);
    }
    if t.eq_ignore_ascii_case("false") {
        return Some(false);
    }
    t.parse::<i64>().ok().map(|i| i != 0)
}

impl Ini {
    fn get_bool(&self, k: &str) -> Option<bool> {
        self.values.get(k).and_then(|v| ini_bool(v))
    }
    fn get_i32(&self, k: &str) -> Option<i32> {
        self.values.get(k).and_then(|v| v.trim().parse().ok())
    }
    fn get_f32(&self, k: &str) -> Option<f32> {
        self.values.get(k).and_then(|v| v.trim().parse().ok())
    }
    fn get_str(&self, k: &str) -> Option<&str> {
        self.values.get(k).map(String::as_str)
    }
    fn colour(&self, k: &str) -> Option<Color4> {
        self.colours.get(k).map(|c| {
            Color4::new(c[0] as f32 / 255.0, c[1] as f32 / 255.0, c[2] as f32 / 255.0, c[3] as f32 / 255.0)
        })
    }
    fn handle_colours(&mut self, line: &str, allow_alpha: bool) {
        let (key, value) = match line.split_once(':') {
            Some((k, v)) => (k.trim(), v.trim()),
            None => (line.trim(), ""),
        };
        let parts: Vec<&str> = value.split(',').collect();
        if parts.len() != 3 && parts.len() != 4 {
            return;
        }
        let alpha = if allow_alpha && parts.len() == 4 {
            match parse_byte(parts[3]) {
                Some(a) => a,
                None => return,
            }
        } else {
            255
        };
        let (Some(r), Some(g), Some(b)) = (parse_byte(parts[0]), parse_byte(parts[1]), parse_byte(parts[2])) else {
            return;
        };
        let is_combo = key
            .strip_prefix("Combo")
            .and_then(|rest| rest.parse::<i64>().ok())
            .is_some_and(|i| (1..=8).contains(&i));
        if is_combo {
            self.combos.push([r, g, b]);
        } else {
            self.colours.insert(key.to_string(), [r, g, b, alpha]);
        }
    }
}

fn parse_ini(bytes: &[u8]) -> Ini {
    let bytes = bytes.strip_prefix(&[0xEF, 0xBB, 0xBF]).unwrap_or(bytes);
    let text = String::from_utf8_lossy(bytes).into_owned();
    let mut ini = Ini { version: Some(1.0), ..Default::default() };
    let mut section = Sec::General;
    for raw in text.split(['\n', '\r']) {
        // lazer LegacyDecoder.ShouldSkipLine
        let trimmed_start = raw.trim_start();
        if trimmed_start.is_empty() || trimmed_start.starts_with("//") {
            continue;
        }
        let stripped = if section != Sec::Metadata {
            match raw.find("//") {
                Some(i) if i > 0 => &raw[..i],
                _ => raw,
            }
        } else {
            raw
        };
        let line = stripped.trim_end();
        if line.starts_with('[') && line.ends_with(']') && line.len() >= 2 {
            section = match &line[1..line.len() - 1] {
                "General" => Sec::General,
                "Colours" => Sec::Colours,
                "CatchTheBeat" => Sec::Catch,
                "Metadata" => Sec::Metadata,
                "Editor" | "Difficulty" | "Events" | "TimingPoints" | "HitObjects" | "Variables" | "Fonts" | "Mania" => Sec::Other,
                // numeric or unknown names: Enum.TryParse outcome we do not need beyond General
                _ => Sec::General,
            };
            continue;
        }
        match section {
            Sec::Colours => ini.handle_colours(line, false),
            Sec::Catch => ini.handle_colours(line, true),
            _ => {
                let (key, value) = match line.split_once(':') {
                    Some((k, v)) => (k.trim(), v.trim()),
                    None => (line.trim(), ""),
                };
                if section == Sec::General {
                    match key {
                        "Name" => {
                            ini.name = Some(value.to_string());
                            continue;
                        }
                        "Author" => continue,
                        "Version" => {
                            if value == "latest" {
                                ini.version = Some(2.7);
                            } else if !value.is_empty()
                                && value.bytes().all(|b| b.is_ascii_digit() || b == b'.')
                                && value.matches('.').count() <= 1
                                && value.bytes().any(|b| b.is_ascii_digit())
                            {
                                ini.version = value.parse().ok();
                            }
                            continue;
                        }
                        _ => {}
                    }
                }
                if !key.is_empty() {
                    ini.values.insert(key.to_string(), value.to_string());
                }
            }
        }
    }
    ini
}

/// The user skin's answers over lazer's classic defaults (the chain's fallback).
fn field_config(ini: Option<&Ini>) -> LegacyFieldConfig {
    let mut c = LegacyFieldConfig::default();
    let Some(ini) = ini else { return c };
    if let Some(v) = ini.version {
        c.version = Some(v as f32);
    }
    if let Some(s) = ini.get_str("HitCirclePrefix") {
        c.hit_circle_prefix = s.to_string();
    }
    if let Some(v) = ini.get_f32("HitCircleOverlap") {
        c.hit_circle_overlap = v;
    }
    if let Some(v) = ini.get_bool("HitCircleOverlayAboveNumber").or_else(|| ini.get_bool("HitCircleOverlayAboveNumer")) {
        c.overlay_above_number = v;
    }
    if !ini.combos.is_empty() {
        c.combo_colours = ini
            .combos
            .iter()
            .map(|[r, g, b]| Color4::new(*r as f32 / 255.0, *g as f32 / 255.0, *b as f32 / 255.0, 1.0))
            .collect();
    }
    if let Some(v) = ini.colour("SliderBorder") {
        c.slider_border = v;
    }
    c.slider_track_override = ini.colour("SliderTrackOverride");
    if let Some(v) = ini.get_bool("SpinnerNoBlink") {
        c.spinner_no_blink = v;
    }
    if let Some(v) = ini.colour("SpinnerBackground") {
        c.spinner_background = v;
    }
    if let Some(s) = ini.get_str("ScorePrefix") {
        c.score_prefix = s.to_string();
    }
    if let Some(v) = ini.get_f32("ScoreOverlap") {
        c.score_overlap = v;
    }
    if let Some(v) = ini.get_bool("CursorExpand") {
        c.cursor_expand = v;
    }
    if let Some(v) = ini.colour("StarBreakAdditive") {
        c.star_break_additive = v;
    }
    c
}

// ---------------------------------------------------------------------------
// the sweep source: FolderSkinStack pictures, app-resolved config/animation rate
// ---------------------------------------------------------------------------

struct SweepSource {
    inner: FolderSkinStack,
    config: LegacyFieldConfig,
    hud: LegacyHudConfig,
    framerate: Option<i32>,
}

impl SweepSource {
    fn adjust(&self, layer: usize, mut anim: SkinAnimation) -> SkinAnimation {
        // osu-app StackSource::animation: one frame 1000/60, else the layer's
        // AnimationFramerate, else 1000/frames.
        let n = anim.frames.len();
        anim.frame_length_ms = if n <= 1 {
            1000.0 / 60.0
        } else if layer == 0 {
            match self.framerate.filter(|r| *r > 0) {
                Some(rate) => f64::from(1000.0f32 / rate as f32),
                None => f64::from(1000.0f32 / n as f32),
            }
        } else {
            f64::from(1000.0f32 / n as f32)
        };
        anim
    }
}

impl LegacySkinSource for SweepSource {
    fn version_in(&self, layer: usize) -> Option<f32> {
        self.inner.version_in(layer)
    }

    fn layers(&self) -> usize {
        self.inner.layers()
    }
    fn texture_in(&self, layer: usize, name: &str) -> Option<SkinImage> {
        self.inner.texture_in(layer, name)
    }
    fn exists_in(&self, layer: usize, name: &str) -> bool {
        self.inner.exists_in(layer, name)
    }
    fn animated_in(&self, layer: usize, name: &str, sep: &str) -> bool {
        self.inner.animated_in(layer, name, sep)
    }
    fn animation_in(&self, layer: usize, name: &str) -> Option<SkinAnimation> {
        self.inner.animation_in(layer, name).map(|a| self.adjust(layer, a))
    }
    fn frames_in(&self, layer: usize, name: &str, sep: &str) -> Option<SkinAnimation> {
        self.inner.frames_in(layer, name, sep).map(|a| self.adjust(layer, a))
    }
    fn is_default_layer(&self, layer: usize) -> bool {
        self.inner.is_default_layer(layer)
    }
    fn config(&self) -> LegacyHudConfig {
        self.hud.clone()
    }
    fn field_config(&self) -> LegacyFieldConfig {
        self.config.clone()
    }
    fn source_config(&self, layer: usize) -> osu_lazer::legacy::LegacySourceConfig {
        self.inner.source_config(layer)
    }
}

// ---------------------------------------------------------------------------
// stage + pass replication (capture.rs, with SweepSource instead of the stack)
// ---------------------------------------------------------------------------

struct Built {
    tree: Tree,
    field: Playfield,
    judge: osu_judge::Judge,
    driver: osu_judge::ReplayPasses,
    breaks: BreakTracker,
    out: Vec<osu_judge::Judgement>,
    passes: u64,
    frame_done: bool,
    /// The host frame the passes are in (one per distinct `ReplayPass::reference`), for the trail's step clock.
    host_frame: u64,
    trail_reference: Option<f64>,
    /// On a negative gameplay start the step clock lags the reference count by one host frame once the reference passes
    /// the platform offset (the decoupled hand-over; see `Capture::advance_trail_clock`).
    trail_lag_after: Option<f64>,
    trail_lagged: bool,
    shaders: osu_ui::QuadShaders,
}

fn build(map: &str, user: Option<&PathBuf>, ini: Option<&Ini>) -> Built {
    let bytes = std::fs::read(root().join(format!("reference/maps/{map}.osu"))).expect("skin_sweep: reference map");
    let playable = Arc::new(osu_core::load_playable(&bytes, &osu_core::Mods::default()).expect("skin_sweep: map load"));
    let frames_doc: serde_json::Value =
        serde_json::from_slice(&std::fs::read(root().join(format!("reference/golden/{map}.NM.autoplay.json"))).expect("skin_sweep: autoplay golden"))
            .expect("skin_sweep: autoplay json");
    let frames = osu_judge::golden::parse_frames(&frames_doc).expect("skin_sweep: autoplay frames").frames;
    let first = &playable.objects[0];
    let platform_offset = if cfg!(windows) { osu_judge::ReferenceClock::WINDOWS_BASE_AUDIO_OFFSET } else { 0.0 };
    let driver = osu_judge::ReplayPasses::new_with_offset(&frames, first.start_time, first.time_preempt, STEP_MS, playable.mods.rate, platform_offset);
    let judge = osu_judge::Judge::new(Arc::clone(&playable));

    let mut tree = Tree::new();
    tree.set_fonts(fonts());
    let mut textures = TextureStore::new(assets(), "resources", 2.0);
    let approach = textures.get("Gameplay/osu/approachcircle").expect("skin_sweep: approach circle texture in .assets/lazer");
    let mut dirs: Vec<PathBuf> = user.cloned().into_iter().collect();
    dirs.push(root().join(".assets/lazer-classic"));
    let label = match ini.and_then(|i| i.name.as_ref()) {
        Some(n) => format!("skin:{n} [oracle-skin]"),
        None => "skin:osu! \"classic\" (2013)".to_string(),
    };
    let mut hud = LegacyHudConfig::default();
    if let Some(ini) = ini {
        if let Some(s) = ini.get_str("ScorePrefix") {
            hud.score_prefix = s.to_string();
        }
        if let Some(v) = ini.get_f32("ScoreOverlap") {
            hud.score_overlap = v;
        }
        if let Some(s) = ini.get_str("ComboPrefix") {
            hud.combo_prefix = s.to_string();
        }
        if let Some(v) = ini.get_f32("ComboOverlap") {
            hud.combo_overlap = v;
        }
        if let Some(c) = ini.colour("InputOverlayText") {
            hud.input_overlay_text = c;
        }
    }
    let source = SweepSource {
        inner: FolderSkinStack::new(&dirs),
        config: field_config(ini),
        hud,
        framerate: ini.and_then(|i| i.get_i32("AnimationFramerate")),
    };
    let mut legacy = LegacyFieldSkin::load(&mut tree, &source, &label).expect("skin_sweep: legacy skin load");
    legacy.particle_quads = true;
    let skin = ArgonSkin::legacy(approach, Arc::new(legacy));
    let fa = root().join("reference/upstream/osu-framework/osu.Framework/Resources/Fonts/FontAwesome5");
    let pf_assets = PlayfieldAssets::load(&mut textures, &fa).expect("skin_sweep: playfield assets");

    osu_lazer::rng::reseed(osu_lazer::rng::ORACLE_SEED);
    for _ in 0..10 {
        osu_lazer::rng::next_single();
    }
    let tree_root = tree.root();
    tree.set_size(tree_root, osu_ui::v2(1920.0, 1080.0));
    let start = gameplay_start_time(Some((first.start_time, first.time_preempt)));
    tree.set_clock_time(ClockId(0), start.min(0.0));
    let mut field = Playfield::new(&mut tree, tree_root, ClockId(0), Arc::clone(&playable), skin, pf_assets, 0);
    field.set_visibility(VisibilityMods {
        hidden: false,
        only_fade_approach_circles: false,
        traceable: false,
        increase_first_object_visibility: true,
        target_practice: false,
    });
    field.set_show_cursor_trail(&mut tree, true);
    field.set_show_cursor_ripples(false);
    let breaks = BreakTracker::new(start, playable.breaks.iter().map(|b| (b.start_time, b.end_time)));
    let trail_lag_after = (first.start_time - first.time_preempt.max(2000.0) < 0.0).then_some(platform_offset * playable.mods.rate);
    Built { tree, field, judge, driver, breaks, out: Vec::new(), passes: 0, frame_done: true, host_frame: 0, trail_reference: None, trail_lag_after, trail_lagged: false, shaders: osu_ui::QuadShaders::default() }
}

impl Built {
    fn advance_to(&mut self, gameplay: f64) {
        loop {
            let pass = self.driver.next().expect("skin_sweep: ReplayPasses is endless");
            let from = self.out.len();
            self.judge
                .update(pass.time, osu_core::Vec2::new(pass.input.x, pass.input.y), pass.input.left, pass.input.right, &mut self.out);
            self.field.set_clock(&mut self.tree, pass.time);
            let break_time = self.breaks.update(pass.time, self.judge.all_judged());
            self.field.set_break_time(break_time);
            self.field.set_input(&mut self.tree, pass.input.x, pass.input.y, pass.input.left, pass.input.right);
            // lazer: the trail's clock is the host step clock (`CursorTrail`'s `FramedClock` over the oracle's step source):
            // it moves `STEP_MS` once per host frame (`ReplayPass::reference`) and stands still within the frame's
            // sub-passes, so a disjoint trail adds at most one part per host frame, at the frame's first pass. On a
            // negative gameplay start it also lags one frame after the hand-over (`Capture::advance_trail_clock`).
            if self.trail_reference != Some(pass.reference) {
                if self.trail_reference.is_some() {
                    self.host_frame += 1;
                }
                self.trail_reference = Some(pass.reference);
            }
            if self.trail_lag_after.is_some_and(|o| pass.reference > o) {
                self.trail_lagged = true;
            }
            self.field.set_trail_clock((self.host_frame - u64::from(self.trail_lagged)) as f64 * STEP_MS);
            self.field.begin_frame(&mut self.tree, &self.judge, &self.out[from..]);
            if self.passes == 0 && self.breaks.gameplay_start_time() - 1000.0 > pass.time {
                // capture.rs load_skip_overlay (hud::skip::has_skip_period, MINIMUM_SKIP_TIME 1000)
                for _ in 0..4 {
                    osu_lazer::rng::next_single();
                }
            }
            self.passes += 1;
            self.frame_done = self.passes == 1 || pass.time == pass.reference;
            if pass.time >= gameplay - 1e-6 && self.frame_done {
                self.tree.flush_text();
                self.field.finish_frame(&mut self.tree);
                return;
            }
            if self.frame_done {
                self.field.finish_frame(&mut self.tree);
            }
        }
    }
}

// ---------------------------------------------------------------------------

#[test]
#[ignore = "skin sweep harness: set SKIN_SWEEP_SKIN/DUMP/MAP/OUT (see tools/skin-sweep/sweep.py)"]
fn render() {
    let base = root();
    let user = skin_folder(&base, required_path("SKIN_SWEEP_SKIN"));
    let dump = base.join(required_path("SKIN_SWEEP_DUMP"));
    let out = base.join(required_path("SKIN_SWEEP_OUT"));
    let map = std::env::var("SKIN_SWEEP_MAP").expect("skin_sweep: SKIN_SWEEP_MAP is not set");
    assert!(dump.is_file(), "skin_sweep: oracle dump missing: {}", dump.display());
    assert!(base.join(format!("reference/maps/{map}.osu")).is_file(), "skin_sweep: reference map missing: {map}");
    if let Some(skin) = &user {
        assert!(skin.join("skin.ini").is_file(), "skin_sweep: skin folder has no skin.ini: {}", skin.display());
    }
    std::fs::create_dir_all(&out).expect("skin_sweep: create out dir");

    let _lock = crate::pixel_lock();
    let cfg = RenderConfig { background: [0.0, 0.0, 0.0, 1.0], ..Default::default() };
    let mut renderer = pollster::block_on(Renderer::new_offscreen(1920, 1080, cfg))
        .expect("skin_sweep: no usable GPU adapter");

    if std::env::var_os("SKIN_SWEEP_PLAIN").is_some() {
        render_plain(&map, user, &dump, &out, &mut renderer);
        return;
    }

    let ini = user.as_ref().map(|d| {
        let bytes = std::fs::read(d.join("skin.ini")).expect("skin_sweep: read skin.ini");
        parse_ini(&bytes)
    });
    let mut built = build(&map, user.as_ref(), ini.as_ref());
    let (mut scene, mut emitter) = (Scene::new(), Emitter::new());
    let mut n = 0;
    for snap in oracle_snaps(&dump) {
        built.advance_to(snap.gameplay);
        assert!((built.field.time() - snap.gameplay).abs() < 0.001,
            "skin_sweep: replay clock missed {} ms (at {})", snap.gameplay, built.field.time());
        scene.clear();
        emitter.shaders = built.shaders.clone();
        emitter.emit(&built.tree, &mut scene, EmitOptions { strict: true });
        renderer.render(&scene).expect("skin_sweep: render");
        let t = snap.time as i64;
        renderer.read_pixels().expect("skin_sweep: read pixels")
            .save(out.join(format!("{map}.t{t}.png"))).expect("skin_sweep: save png");
        n += 1;
    }
    eprintln!("skin_sweep: wrote {n} frames for {map} to {}", out.display());
}

/// The original Capture/FolderSkinStack path (skin.ini ignored there).
fn render_plain(map: &str, user: Option<PathBuf>, dump: &std::path::Path, out: &std::path::Path, renderer: &mut Renderer) {
    use osu_lazer::argon::SkinKind;
    use osu_lazer::playfield::capture::{Capture, PlaySettings};
    osu_lazer::playfield::capture::set_user_skin_dir(user);
    let mut pcfg = PlaySettings { particle_quads: true, ..Default::default() };
    if !cfg!(windows) {
        pcfg.platform_offset = 0.0;
    }
    let cap = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        Capture::with_settings(map, 1920, 1080, SkinKind::Legacy, "", &pcfg)
    }));
    osu_lazer::playfield::capture::set_user_skin_dir(None);
    let mut cap = cap.unwrap_or_else(|_| panic!("skin_sweep(plain): Capture::with_settings panicked for map {map}"));
    let (mut scene, mut emitter) = (Scene::new(), Emitter::new());
    let mut n = 0;
    for snap in oracle_snaps(dump) {
        cap.advance_to(snap.gameplay);
        assert!((cap.playfield.time() - snap.gameplay).abs() < 0.001,
            "skin_sweep(plain): replay clock missed {} ms (at {})", snap.gameplay, cap.playfield.time());
        scene.clear();
        emitter.shaders = cap.shaders.clone();
        emitter.emit(&cap.tree, &mut scene, EmitOptions { strict: true });
        renderer.render(&scene).expect("skin_sweep: render");
        let t = snap.time as i64;
        renderer.read_pixels().expect("skin_sweep: read pixels")
            .save(out.join(format!("{map}.t{t}.png"))).expect("skin_sweep: save png");
        n += 1;
    }
    eprintln!("skin_sweep(plain): wrote {n} frames for {map} to {}", out.display());
}
