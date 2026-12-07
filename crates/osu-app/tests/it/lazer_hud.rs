//! Presentation=Lazer draws lazer's HUD in a play; Presentation=Stable and file skins keep the legacy one.
//!
//! Needs lazer's extracted resources (`.assets/lazer`, or `OSU_RS_ASSETS`), as the HUD's fonts and textures come from there.

use osu_app::cursor::Trail;
use osu_app::frame::compose;
use osu_app::hud::{HudInfo, PracticeView};
use osu_app::input::{InputFrame, Judging};
use osu_app::lazer_hud::{choose, LazerHud, PlayView};
use osu_app::legacy::overlay::{KeyOverlay, ModList};
use osu_app::legacy::{builtin_of_class, BuiltinHud};
use osu_app::play::PlayMode;
use osu_app::playfield::{DrawCtx, Playfield};
use osu_app::settings::Presentation;
use osu_app::skin::Assets;
use osu_core::{load_playable, Mods};
use osu_lazer::hud::HudSkin;
use osu_render::Scene;
use std::path::Path;
use std::sync::Arc;

fn assets() -> std::path::PathBuf {
    osu_app::skin::asset_dir().expect("lazer's extracted resources: set OSU_RS_ASSETS to the .assets/lazer folder")
}

fn info(t: f64, window: [f32; 2]) -> HudInfo {
    HudInfo {
        fail_ms: None,
        time_ms: t,
        rate: 1.0,
        paused: false,
        fps: 240.0,
        frame_ms: 4.2,
        window,
        offset_ms: 0.0,
        offset_age_ms: None,
        auto: false,
        debug: false,
        practice: PracticeView::default(),
        keys: KeyOverlay::new(),
        mods: ModList::default(),
        board: None,
    }
}

#[test]
fn the_skin_and_the_presentation_choose_the_hud() {
    assert_eq!(choose(Presentation::Lazer, false, Some("argon")), Some(HudSkin::Argon));
    assert_eq!(choose(Presentation::Stable, false, Some("argon")), None, "Stable keeps the legacy HUD");
    assert_eq!(choose(Presentation::Lazer, true, Some("argon")), Some(HudSkin::Legacy), "a loaded file skin gets lazer's LegacySkin layout");
    assert_eq!(choose(Presentation::Stable, true, None), None, "Stable keeps the app's own HUD with a file skin too");
    assert_eq!(builtin_of_class("osu.Game.Skinning.ArgonSkin"), Some(BuiltinHud::Argon));
    assert_eq!(builtin_of_class("osu.Game.Skinning.ArgonProSkin"), Some(BuiltinHud::Argon));
    assert_eq!(builtin_of_class("osu.Game.Skinning.TrianglesSkin"), Some(BuiltinHud::Triangles));
    assert_eq!(builtin_of_class("osu.Game.Skinning.DefaultLegacySkin"), None);
    assert_eq!(builtin_of_class(""), None);
}

/// A Lazer play builds lazer's HUD tree and draws it; with no HUD (Stable) the legacy one is drawn, as before.
#[test]
fn a_lazer_play_builds_lazer_hud_and_a_stable_play_the_old_one() {
    let bytes = std::fs::read(Path::new(env!("CARGO_MANIFEST_DIR")).join("../../reference/maps/linear.osu")).expect("reference map");
    let map = Arc::new(load_playable(&bytes, &Mods::none()).expect("map"));
    let window = [1280.0, 720.0];
    let mut pf = Playfield::new((*map).clone());
    let mut play = PlayMode::new(Arc::clone(&map));
    let assets_none = Assets::default();
    let trail = Trail::new();
    let keys = KeyOverlay::new();
    let mods = Mods::none();
    let mut hud = LazerHud::load(&assets()).expect("lazer's HUD fonts and textures");
    hud.begin_play(HudSkin::Argon);
    assert!(!hud.is_built(), "nothing is built before the first frame");
    let (mut lazer_scene, mut stable_scene, mut unbuilt_scene) = (Scene::new(), Scene::new(), Scene::new());
    let mut unbuilt = LazerHud::load(&assets()).expect("second copy");
    let t0 = map.objects[0].start_time;
    for i in 0..60 {
        let t = t0 - 1500.0 + f64::from(i) * 50.0;
        let input = InputFrame { cursor: [256.0, 192.0], mouse_seen: true, z: i % 3 == 0, ..InputFrame::default() };
        play.frame(t, &input);
        let hi = info(t, window);
        let view = PlayView { pf: &pf, t, input: &input, keys: &keys, window, mods: &mods, rate: mods.rate, auto: false, hold: Default::default() };
        let started = std::time::Instant::now();
        hud.update(&mut play, &view);
        if i == 0 {
            println!("first frame of a play (HUD built): {:.2} ms", started.elapsed().as_secs_f64() * 1000.0);
        }
        let ctx = DrawCtx { assets: &assets_none, judge: &play, legacy: None };
        compose(&mut lazer_scene, &mut pf, t, &input, &trail, &hi, &ctx, Some(&mut hud), None);
        compose(&mut stable_scene, &mut pf, t, &input, &trail, &hi, &ctx, None, None);
        // a HUD that is not built draws nothing and the legacy one stays
        compose(&mut unbuilt_scene, &mut pf, t, &input, &trail, &hi, &ctx, Some(&mut unbuilt), None);
    }
    assert!(hud.is_built());
    assert!(!unbuilt.is_built());
    assert_eq!(stable_scene.len(), unbuilt_scene.len(), "without lazer's HUD the legacy HUD is drawn");
    assert_ne!(lazer_scene.len(), stable_scene.len(), "lazer's HUD replaces the legacy one");
    let nodes = hud.tree().node_count();
    assert!(nodes > 150, "lazer's HUDOverlay is a tree of hundreds of nodes, got {nodes}");
    println!("lazer scene {} commands, legacy scene {} commands, {nodes} nodes", lazer_scene.len(), stable_scene.len());
}

/// The play hands the HUD every judgement with the time of the update that applied it, once, and again nothing after a restart.
#[test]
fn the_play_keeps_judgements_for_the_hud_with_their_update_times() {
    let bytes = std::fs::read(Path::new(env!("CARGO_MANIFEST_DIR")).join("../../reference/maps/linear.osu")).expect("reference map");
    let map = Arc::new(load_playable(&bytes, &Mods::none()).expect("map"));
    let mut play = PlayMode::new(Arc::clone(&map));
    let epoch = play.hud_epoch();
    let mut out = Vec::new();
    // feed off: nothing is kept
    play.frame(map.objects[0].start_time + 500.0, &InputFrame::default());
    play.take_hud_judgements(&mut out);
    assert!(out.is_empty());
    play.reset();
    assert_ne!(play.hud_epoch(), epoch, "a reset is a new epoch");
    play.set_hud_feed(true);
    let t = map.objects[0].start_time + 500.0;
    let mut times = Vec::new();
    let mut at = map.objects[0].start_time - 200.0;
    while at < t {
        play.frame(at, &InputFrame::default());
        times.push(at);
        at += 50.0;
    }
    play.take_hud_judgements(&mut out);
    assert!(!out.is_empty(), "the first object is missed");
    assert!(out.iter().all(|j| times.contains(&j.applied_at)), "stamped with the update time: {out:?}");
    let n = out.len();
    play.take_hud_judgements(&mut out);
    assert_eq!(out.len(), n, "taken once");
    let state = play.hud_state(t);
    assert_eq!(state.miss_count as usize, out.iter().filter(|j| j.result == osu_judge::HitResult::Miss).count());
}

/// The HUD gets live performance points once the calculator (built on a thread) is ready: an autoplay of the map shows a number.
#[test]
fn live_performance_points_reach_the_hud() {
    let bytes = std::fs::read(Path::new(env!("CARGO_MANIFEST_DIR")).join("../../reference/maps/linear.osu")).expect("reference map");
    let map = Arc::new(load_playable(&bytes, &Mods::none()).expect("map"));
    let window = [1280.0, 720.0];
    let pf = Playfield::new((*map).clone());
    let mut play = PlayMode::new(Arc::clone(&map));
    let keys = KeyOverlay::new();
    let mods = Mods::none();
    let mut hud = LazerHud::load(&assets()).expect("lazer's HUD fonts and textures");
    hud.begin_play(HudSkin::Argon);
    hud.set_map_bytes(Arc::from(bytes.as_slice()));
    assert_eq!(hud.performance_points(), None);
    let mut replay = osu_app::autoplay::replay(&map);
    let end = map.objects.iter().map(|o| o.end_time).fold(0.0, f64::max) + 500.0;
    let mut t = map.objects[0].start_time - 1500.0;
    let input = InputFrame { cursor: [256.0, 192.0], mouse_seen: true, ..InputFrame::default() };
    while t <= end {
        replay.advance(t, |f| play.frame(f.time, &osu_app::offscreen::Replay::input_of(f)));
        hud.update(&mut play, &PlayView { pf: &pf, t, input: &input, keys: &keys, window, mods: &mods, rate: mods.rate, auto: true, hold: Default::default() });
        t += 16.0;
    }
    // the calculator runs on its own thread: the last numbers arrive a moment after the last object
    let mut pp = None;
    for _ in 0..400 {
        hud.update(&mut play, &PlayView { pf: &pf, t: end, input: &input, keys: &keys, window, mods: &mods, rate: mods.rate, auto: true, hold: Default::default() });
        pp = hud.performance_points();
        if pp.is_some_and(|p| p > 1.0) {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    let pp = pp.expect("pp after an autoplay of the whole map");
    assert!(pp > 1.0 && pp.is_finite(), "pp {pp}");
    println!("autoplay of linear: {pp:.2} pp");
}
