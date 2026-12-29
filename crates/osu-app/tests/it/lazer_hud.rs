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
    let bytes = std::fs::read(crate::common::manifest_dir().join("../../reference/maps/linear.osu")).expect("reference map");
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
    let bytes = std::fs::read(crate::common::manifest_dir().join("../../reference/maps/linear.osu")).expect("reference map");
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
    let bytes = std::fs::read(crate::common::manifest_dir().join("../../reference/maps/linear.osu")).expect("reference map");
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

/// Per-object live pp matches lazer's `pp-replay` oracle around slider heads, ticks/repeats, tails, and slider ends.
#[test]
fn live_pp_matches_lazer_per_judgement_around_slider_head_tick_tail() {
    let root = crate::common::manifest_dir().join("../..");
    let bytes = std::fs::read(root.join("reference/maps/repeat_sliders.osu")).expect("repeat_sliders map");
    let map = Arc::new(load_playable(&bytes, &Mods::none()).expect("map"));
    let frames_json: serde_json::Value = serde_json::from_slice(&std::fs::read(root.join("reference/golden/repeat_sliders.NM.mixed.frames.json")).expect("frames")).unwrap();
    let judge_json: serde_json::Value = serde_json::from_slice(&std::fs::read(root.join("reference/golden/repeat_sliders.NM.mixed.judge.json")).expect("judge")).unwrap();
    let pp_path = root.join("reference/golden/repeat_sliders.NM.mixed.pp-replay.json");
    if !pp_path.is_file() {
        skipped!("no golden {}", pp_path.display());
        return;
    }
    let pp_json: serde_json::Value = serde_json::from_slice(&std::fs::read(&pp_path).unwrap()).unwrap();

    let frames = osu_judge::golden::parse_frames(&frames_json).unwrap().frames;
    let judge_file = osu_judge::golden::parse_judge(&judge_json).unwrap();
    let passes = judge_file.passes.as_ref().expect("passes");
    let inputs = osu_judge::replay_inputs_at(&frames, passes);
    let expected = pp_json["judgements"].as_array().expect("judgements array");

    let window = [1280.0, 720.0];
    let pf = Playfield::new((*map).clone());
    let mut play = PlayMode::new(Arc::clone(&map));
    let keys = KeyOverlay::new();
    let mods = Mods::none();
    let mut hud = LazerHud::load(&assets()).expect("lazer's HUD fonts and textures");
    hud.begin_play(HudSkin::Argon);
    hud.set_pp_sync(true);
    hud.set_map_bytes(Arc::from(bytes.as_slice()));

    // Collect the full sequence of expected lazer pp events (every NewJudgement and JudgementReverted, in order),
    // rather than keeping only the last value per pass.
    let mut want_seq: Vec<(usize, &str, &str, f64, i64)> = Vec::with_capacity(expected.len());
    let mut seen_head = false;
    let mut seen_repeat_or_tick = false;
    let mut seen_tail = false;
    let mut seen_slider_end = false;
    for j in expected {
        let pass = j["pass"].as_u64().unwrap() as usize;
        let event = j["event"].as_str().unwrap();
        let pp = j["pp"].as_f64().unwrap();
        let rounded = j["rounded"].as_i64().unwrap();
        let nested = j["nested"].as_str().unwrap_or("null");
        match nested {
            "head" => seen_head = true,
            "repeat" | "tick" => seen_repeat_or_tick = true,
            "tail" => seen_tail = true,
            "null" => seen_slider_end = true,
            _ => {}
        }
        want_seq.push((pass, event, nested, pp, rounded));
    }
    assert!(seen_head && seen_repeat_or_tick && seen_tail && seen_slider_end, "golden must cover head, repeat/tick, tail, and slider end");

    let input_zero = InputFrame::default();
    hud.update(&mut play, &PlayView { pf: &pf, t: passes[0] - 16.0, input: &input_zero, keys: &keys, window, mods: &mods, rate: mods.rate, auto: false, hold: Default::default() });

    let mut got_seq: Vec<(usize, f64)> = Vec::with_capacity(want_seq.len());
    for (pass_idx, (&t, f)) in passes.iter().zip(inputs.iter()).enumerate() {
        let input = InputFrame { cursor: [f.x, f.y], mouse_seen: true, z: f.left, x: f.right, ..InputFrame::default() };
        play.frame(t, &input);
        hud.update(&mut play, &PlayView { pf: &pf, t, input: &input, keys: &keys, window, mods: &mods, rate: mods.rate, auto: false, hold: Default::default() });
        for p in hud.take_pp_history() {
            got_seq.push((pass_idx, p));
        }
    }
    assert_eq!(got_seq.len(), want_seq.len(), "judgement pp sequence length mismatch: got {}, want {}", got_seq.len(), want_seq.len());

    let mut max_rel_diff = 0.0_f64;
    for (i, (&(got_pass, got), &(want_pass, event, kind, want_pp, want_rounded))) in got_seq.iter().zip(want_seq.iter()).enumerate() {
        assert_eq!(got_pass, want_pass, "event #{i} ({event} {kind}): pass mismatch got {got_pass}, want {want_pass}");
        let rel = (got - want_pp).abs() / want_pp.abs().max(1.0);
        max_rel_diff = max_rel_diff.max(rel);
        assert!(rel < 1e-9, "event #{i} pass {want_pass} ({event} {kind}): got pp {got}, want {want_pp} (rel {rel:.3e})");
        assert_eq!(got.round() as i64, want_rounded, "event #{i} pass {want_pass} ({event} {kind}): rounded pp mismatch");
    }
    println!("repeat_sliders.NM.mixed: {} judgements checked in full sequence, max rel diff {max_rel_diff:.3e}", want_seq.len());
}

/// Two objects judged in a single HUD update frame each advance with their own score state, not reusing the frame's final state.
#[test]
fn live_pp_handles_two_objects_judged_in_one_frame() {
    let root = crate::common::manifest_dir().join("../..");
    let bytes = std::fs::read(root.join("reference/maps/linear.osu")).expect("linear map");
    let map = Arc::new(load_playable(&bytes, &Mods::none()).expect("map"));
    let window = [1280.0, 720.0];
    let pf = Playfield::new((*map).clone());
    let mut play = PlayMode::new(Arc::clone(&map));
    let keys = KeyOverlay::new();
    let mods = Mods::none();
    let mut hud = LazerHud::load(&assets()).expect("lazer's HUD fonts and textures");
    hud.begin_play(HudSkin::Argon);
    hud.set_pp_sync(true);
    hud.set_map_bytes(Arc::from(bytes.as_slice()));

    let mut replay = osu_app::autoplay::replay(&map);
    let input = InputFrame { cursor: [256.0, 192.0], mouse_seen: true, ..InputFrame::default() };
    let t0 = map.objects[0].start_time - 100.0;
    hud.update(&mut play, &PlayView { pf: &pf, t: t0, input: &input, keys: &keys, window, mods: &mods, rate: mods.rate, auto: true, hold: Default::default() });

    // Advance play across objects 0 and 1 BEFORE calling hud.update once, so both judgements arrive in the same HUD frame.
    let after_two = map.objects[1].end_time + 20.0;
    let mut t = t0;
    while t <= after_two {
        replay.advance(t, |f| play.frame(f.time, &osu_app::offscreen::Replay::input_of(f)));
        t += 16.0;
    }
    hud.update(&mut play, &PlayView { pf: &pf, t: after_two, input: &input, keys: &keys, window, mods: &mods, rate: mods.rate, auto: true, hold: Default::default() });
    let got = hud.performance_points().expect("pp after two objects in one frame");

    // Reference: LivePp advanced through objects 0 and 1 with the exact final score state.
    let mut ref_calc = osu_pp::LivePp::new(&bytes, &osu_pp::Mods::NOMOD).unwrap();
    let s = play.field_judge().unwrap().score();
    let judged = osu_pp::Judged {
        max_combo: s.max_combo,
        n300: s.count(osu_judge::HitResult::Great),
        n100: s.count(osu_judge::HitResult::Ok),
        n50: s.count(osu_judge::HitResult::Meh),
        misses: s.count(osu_judge::HitResult::Miss),
        slider_end_hits: s.count(osu_judge::HitResult::SliderTailHit),
        large_tick_hits: s.count(osu_judge::HitResult::LargeTickHit),
        large_tick_misses: s.count(osu_judge::HitResult::LargeTickMiss),
        accuracy: Some(s.accuracy()),
        legacy_total_score: None,
    };
    ref_calc.next(judged);
    let want = ref_calc.next(judged).unwrap();
    assert!((got - want).abs() < 1e-12, "two objects in one frame: got {got}, want {want}");
}

/// After a practice seek, live pp uses the timed difficulty attributes at the seeked object index (not object 0).
#[test]
fn live_pp_after_practice_seek_matches_lazer_at_that_object() {
    let root = crate::common::manifest_dir().join("../..");
    let bytes = std::fs::read(root.join("reference/maps/repeat_sliders.osu")).expect("repeat_sliders map");
    let map = Arc::new(load_playable(&bytes, &Mods::none()).expect("map"));
    let window = [1280.0, 720.0];
    let pf = Playfield::new((*map).clone());
    let mut play = PlayMode::new(Arc::clone(&map));
    let keys = KeyOverlay::new();
    let mods = Mods::none();
    let mut hud = LazerHud::load(&assets()).expect("lazer's HUD fonts and textures");
    hud.begin_play(HudSkin::Argon);
    hud.set_pp_sync(true);
    hud.set_map_bytes(Arc::from(bytes.as_slice()));

    let target_obj = 30;
    let seek_time = map.objects[target_obj].start_time - 500.0;
    play.seek(seek_time);

    let mut replay = osu_app::autoplay::replay(&map);
    let input = InputFrame { cursor: [256.0, 192.0], mouse_seen: true, ..InputFrame::default() };
    hud.update(&mut play, &PlayView { pf: &pf, t: seek_time, input: &input, keys: &keys, window, mods: &mods, rate: mods.rate, auto: true, hold: Default::default() });

    let end_obj = target_obj + 2;
    let until = map.objects[end_obj].end_time + 20.0;
    let mut t = seek_time;
    while t <= until {
        replay.advance(t, |f| if f.time >= seek_time { play.frame(f.time, &osu_app::offscreen::Replay::input_of(f)); });
        hud.update(&mut play, &PlayView { pf: &pf, t, input: &input, keys: &keys, window, mods: &mods, rate: mods.rate, auto: true, hold: Default::default() });
        t += 16.0;
    }
    let got = hud.performance_points().expect("pp after practice seek");

    // Reference: LivePp advanced from object 0 to `end_obj`, evaluated with the post-seek score state.
    let mut ref_calc = osu_pp::LivePp::new(&bytes, &osu_pp::Mods::NOMOD).unwrap();
    let s = play.field_judge().unwrap().score();
    let judged = osu_pp::Judged {
        max_combo: s.max_combo,
        n300: s.count(osu_judge::HitResult::Great),
        n100: s.count(osu_judge::HitResult::Ok),
        n50: s.count(osu_judge::HitResult::Meh),
        misses: s.count(osu_judge::HitResult::Miss),
        slider_end_hits: s.count(osu_judge::HitResult::SliderTailHit),
        large_tick_hits: s.count(osu_judge::HitResult::LargeTickHit),
        large_tick_misses: s.count(osu_judge::HitResult::LargeTickMiss),
        accuracy: Some(s.accuracy()),
        legacy_total_score: None,
    };
    let mut want = 0.0;
    for _ in 0..=end_obj {
        want = ref_calc.next(judged).unwrap();
    }
    // Also verify it differs from object-0 attributes (which was the old bug).
    let mut bug_calc = osu_pp::LivePp::new(&bytes, &osu_pp::Mods::NOMOD).unwrap();
    let old_bug = bug_calc.next(judged).unwrap();
    assert!((got - want).abs() < 1e-12, "after seek to {target_obj}..={end_obj}: got {got}, want {want}");
    assert!((got - old_bug).abs() > 1e-3, "seek pp {got} should differ from object-0 bug {old_bug}");
}

/// Overlapping objects: a long slider ending after the next circle makes `timedAttributes` unsorted by end time;
/// lazer's `List<T>.BinarySearch` probes `lo + ((hi - lo) >> 1)` and falls back to `~idx - 1`, not Rust's `slice::binary_search_by`.
#[test]
fn live_pp_overlapping_objects_matches_lazer_binary_search() {
    // 4 objects with end_times [1000, 3000, 2000, 4000] in beatmap order:
    // 0: circle at 1000
    // 1: slider at 1500..3000 (1500ms, 1 repeat, at 100px/beat and BeatLength=500 -> 300px)
    // 2: circle at 2000
    // 3: circle at 4000
    let osu = "\
osu file format v14

[General]
AudioFilename: none.mp3
Mode: 0

[Difficulty]
HPDrainRate:5
CircleSize:4
OverallDifficulty:8
ApproachRate:9
SliderMultiplier:1
SliderTickRate:1

[TimingPoints]
0,500,4,1,0,100,1,0

[HitObjects]
100,100,1000,1,0,0:0:0:0:
200,100,1500,2,0,L|500:100,1,300
300,200,2000,1,0,0:0:0:0:
400,200,4000,1,0,0:0:0:0:
";
    let bytes = osu.as_bytes();
    let map = Arc::new(load_playable(bytes, &Mods::none()).expect("map"));
    assert_eq!(map.objects.len(), 4);
    assert!((map.objects[0].end_time - 1000.0).abs() < 1e-6);
    assert!((map.objects[1].end_time - 3000.0).abs() < 1e-6);
    assert!((map.objects[2].end_time - 2000.0).abs() < 1e-6);
    assert!((map.objects[3].end_time - 4000.0).abs() < 1e-6);

    let window = [1280.0, 720.0];
    let pf = Playfield::new((*map).clone());
    let mut play = PlayMode::new(Arc::clone(&map));
    let keys = KeyOverlay::new();
    let mods = Mods::none();
    let mut hud = LazerHud::load(&assets()).expect("lazer's HUD fonts and textures");
    hud.begin_play(HudSkin::Argon);
    hud.set_pp_sync(true);
    hud.set_map_bytes(Arc::from(bytes));

    let mut replay = osu_app::autoplay::replay(&map);
    let input = InputFrame { cursor: [256.0, 192.0], mouse_seen: true, ..InputFrame::default() };
    let mut t = 900.0;
    while t <= 2050.0 {
        replay.advance(t, |f| play.frame(f.time, &osu_app::offscreen::Replay::input_of(f)));
        hud.update(&mut play, &PlayView { pf: &pf, t, input: &input, keys: &keys, window, mods: &mods, rate: mods.rate, auto: true, hold: Default::default() });
        t += 16.0;
    }
    let got = hud.performance_points().expect("pp after overlapping circle at 2000");

    // Reference: lazer's List<T>.BinarySearch on [1000, 3000, 2000, 4000] for 2000 probes index 1 (3000 > 2000),
    // then index 0 (1000 < 2000), returns ~1, so ~(~1) - 1 = 0 (index 0 attributes, NOT index 2).
    let mut ref_calc = osu_pp::LivePp::new(bytes, &osu_pp::Mods::NOMOD).unwrap();
    let s = play.field_judge().unwrap().score();
    let judged = osu_pp::Judged {
        max_combo: s.max_combo,
        n300: s.count(osu_judge::HitResult::Great),
        n100: s.count(osu_judge::HitResult::Ok),
        n50: s.count(osu_judge::HitResult::Meh),
        misses: s.count(osu_judge::HitResult::Miss),
        slider_end_hits: s.count(osu_judge::HitResult::SliderTailHit),
        large_tick_hits: s.count(osu_judge::HitResult::LargeTickHit),
        large_tick_misses: s.count(osu_judge::HitResult::LargeTickMiss),
        accuracy: Some(s.accuracy()),
        legacy_total_score: None,
    };
    let want_idx0 = ref_calc.next(judged).unwrap();
    let _idx1 = ref_calc.next(judged).unwrap();
    let wrong_idx2 = ref_calc.next(judged).unwrap();
    assert!((want_idx0 - wrong_idx2).abs() > 1e-6, "test map must distinguish index 0 ({want_idx0}) from index 2 ({wrong_idx2})");
    assert!((got - want_idx0).abs() < 1e-12, "overlapping circle at 2000: got {got}, want index 0 pp {want_idx0} (wrong index 2 is {wrong_idx2})");
}

/// With the HUD active, seeking to a circle and judging it before the next `hud.update` must not drop that first pp update.
#[test]
fn live_pp_after_seek_judged_before_hud_update_is_not_dropped() {
    let root = crate::common::manifest_dir().join("../..");
    let bytes = std::fs::read(root.join("reference/maps/linear.osu")).expect("linear map");
    let map = Arc::new(load_playable(&bytes, &Mods::none()).expect("map"));
    let window = [1280.0, 720.0];
    let pf = Playfield::new((*map).clone());
    let mut play = PlayMode::new(Arc::clone(&map));
    let keys = KeyOverlay::new();
    let mods = Mods::none();
    let mut hud = LazerHud::load(&assets()).expect("lazer's HUD fonts and textures");
    hud.begin_play(HudSkin::Argon);
    hud.set_pp_sync(true);
    hud.set_map_bytes(Arc::from(bytes.as_slice()));

    let mut replay = osu_app::autoplay::replay(&map);
    let input = InputFrame { cursor: [256.0, 192.0], mouse_seen: true, ..InputFrame::default() };
    let t0 = map.objects[0].start_time - 100.0;
    hud.update(&mut play, &PlayView { pf: &pf, t: t0, input: &input, keys: &keys, window, mods: &mods, rate: mods.rate, auto: true, hold: Default::default() });
    assert!(hud.is_built());

    let target_obj = 5;
    let seek_time = map.objects[target_obj].start_time - 100.0;
    play.seek(seek_time);

    // Judge object `target_obj` BEFORE calling `hud.update`.
    let after_hit = map.objects[target_obj].end_time + 20.0;
    let mut t = seek_time;
    while t <= after_hit {
        replay.advance(t, |f| if f.time >= seek_time { play.frame(f.time, &osu_app::offscreen::Replay::input_of(f)); });
        t += 16.0;
    }

    hud.update(&mut play, &PlayView { pf: &pf, t: after_hit, input: &input, keys: &keys, window, mods: &mods, rate: mods.rate, auto: true, hold: Default::default() });
    let got = hud.performance_points().expect("first pp update after seek must not be dropped");
    assert!(got > 0.0 && got.is_finite(), "expected positive pp after seek hit, got {got}");
}

/// Long map where circles finish just before the previous slider ends (causing backward `attrib_index` lookups):
/// the worker must not rebuild the calculator from object zero on each backward lookup.
#[test]
fn live_pp_backward_lookup_on_long_map_is_fast() {
    use std::fmt::Write;
    let mut osu = String::from(
        "osu file format v14\n\n[General]\nAudioFilename: none.mp3\nMode: 0\n\n\
         [Difficulty]\nHPDrainRate:5\nCircleSize:4\nOverallDifficulty:8\nApproachRate:9\n\
         SliderMultiplier:1\nSliderTickRate:1\n\n[TimingPoints]\n0,500,4,1,0,100,1,0\n\n[HitObjects]\n",
    );
    // 2000 objects: pairs of (long slider 0..900ms, circle at 850ms) spaced by 1000ms.
    // Every circle ends 50ms before the preceding slider, so `attrib_index` steps backward on every circle.
    let pairs = 1000;
    for i in 0..pairs {
        let base = i * 1000;
        let _ = writeln!(osu, "100,100,{},2,0,L|280:100,1,180", base + 1000);
        let _ = writeln!(osu, "350,200,{},1,0,0:0:0:0:", base + 1850);
    }
    let bytes = osu.as_bytes();
    let map = Arc::new(load_playable(bytes, &Mods::none()).expect("map"));
    assert_eq!(map.objects.len(), pairs * 2);

    let window = [1280.0, 720.0];
    let pf = Playfield::new((*map).clone());
    let mut play = PlayMode::new(Arc::clone(&map));
    let keys = KeyOverlay::new();
    let mods = Mods::none();
    let mut hud = LazerHud::load(&assets()).expect("lazer's HUD fonts and textures");
    hud.begin_play(HudSkin::Argon);
    hud.set_pp_sync(true);
    hud.set_map_bytes(Arc::from(bytes));

    let input = InputFrame { cursor: [256.0, 192.0], mouse_seen: true, ..InputFrame::default() };
    hud.update(&mut play, &PlayView { pf: &pf, t: 0.0, input: &input, keys: &keys, window, mods: &mods, rate: mods.rate, auto: false, hold: Default::default() });

    let mut replay = osu_app::autoplay::replay(&map);
    let end = map.objects.last().unwrap().end_time + 50.0;
    let started = std::time::Instant::now();
    let mut t = 500.0;
    while t <= end {
        replay.advance(t, |f| play.frame(f.time, &osu_app::offscreen::Replay::input_of(f)));
        hud.update(&mut play, &PlayView { pf: &pf, t, input: &input, keys: &keys, window, mods: &mods, rate: mods.rate, auto: true, hold: Default::default() });
        t += 100.0;
    }
    let elapsed = started.elapsed();
    let total_judgements = pairs * 2;
    let worker_ns = hud.pp_worker_ns().expect("worker ns");
    let worker_ms = worker_ns as f64 / 1e6;
    let us_per_object = worker_ns as f64 / 1000.0 / total_judgements as f64;
    println!("long overlapping map ({total_judgements} objects): worker {worker_ms:.2} ms ({us_per_object:.2} us/object), wall {:.2} ms", elapsed.as_secs_f64() * 1000.0);
    assert!(hud.performance_points().is_some_and(|p| p > 0.0 && p.is_finite()));
    // With cached timed attributes, worker time for 2000 objects (4000+ judgements incl. slider heads/tails) is
    // well under 50 ms on a quiet machine but measured 92 to 118 ms on a loaded 8-thread laptop, so the limit is
    // 150 ms: the regression this guards (rebuilding the calculator from object zero on every backward lookup)
    // costs seconds, not tens of ms, and stays far above this limit.
    assert!(worker_ms < 150.0, "worker backward lookup too slow: {worker_ms:.2} ms ({us_per_object:.2} us/object)");
}

/// Offscreen `--hud-warmup 0`: advancing the replay past the first hit before `hud.update` attaches must not lose that pp update.
#[test]
fn live_pp_before_hud_attaches_is_not_lost() {
    let root = crate::common::manifest_dir().join("../..");
    let bytes = std::fs::read(root.join("reference/maps/linear.osu")).expect("linear map");
    let map = Arc::new(load_playable(&bytes, &Mods::none()).expect("map"));
    let window = [1280.0, 720.0];
    let pf = Playfield::new((*map).clone());
    let mut play = PlayMode::new(Arc::clone(&map));
    let keys = KeyOverlay::new();
    let mods = Mods::none();
    let mut hud = LazerHud::load(&assets()).expect("lazer's HUD fonts and textures");
    hud.begin_play(HudSkin::Argon);
    hud.set_pp_sync(true);
    hud.set_map_bytes(Arc::from(bytes.as_slice()));

    let mut replay = osu_app::autoplay::replay(&map);
    let after_first = map.objects[0].end_time + 20.0;
    let mut t = map.objects[0].start_time - 100.0;
    while t <= after_first {
        replay.advance(t, |f| play.frame(f.time, &osu_app::offscreen::Replay::input_of(f)));
        t += 16.0;
    }
    assert!(!hud.is_built());

    let input = InputFrame { cursor: [256.0, 192.0], mouse_seen: true, ..InputFrame::default() };
    hud.update(&mut play, &PlayView { pf: &pf, t: after_first, input: &input, keys: &keys, window, mods: &mods, rate: mods.rate, auto: true, hold: Default::default() });
    let got = hud.performance_points().expect("pp must not be lost when HUD attaches after first hit");

    let mut ref_calc = osu_pp::LivePp::new(&bytes, &osu_pp::Mods::NOMOD).unwrap();
    let s = play.field_judge().unwrap().score();
    let judged = osu_pp::Judged {
        max_combo: s.max_combo,
        n300: s.count(osu_judge::HitResult::Great),
        n100: s.count(osu_judge::HitResult::Ok),
        n50: s.count(osu_judge::HitResult::Meh),
        misses: s.count(osu_judge::HitResult::Miss),
        slider_end_hits: s.count(osu_judge::HitResult::SliderTailHit),
        large_tick_hits: s.count(osu_judge::HitResult::LargeTickHit),
        large_tick_misses: s.count(osu_judge::HitResult::LargeTickMiss),
        accuracy: Some(s.accuracy()),
        legacy_total_score: None,
    };
    let want = ref_calc.next(judged).unwrap();
    assert!((got - want).abs() < 1e-12, "pre-HUD first hit: got {got}, want {want}");
}

/// Changing practice rate during a break (with no new judgements) must publish the recalculated pp at once instead of dimming.
#[test]
fn live_pp_rate_change_during_break_publishes_at_once() {
    let root = crate::common::manifest_dir().join("../..");
    let bytes = std::fs::read(root.join("reference/maps/repeat_sliders.osu")).expect("repeat_sliders map");
    let map = Arc::new(load_playable(&bytes, &Mods::none()).expect("map"));
    let window = [1280.0, 720.0];
    let pf = Playfield::new((*map).clone());
    let mut play = PlayMode::new(Arc::clone(&map));
    let keys = KeyOverlay::new();
    let mods = Mods::none();
    let mut hud = LazerHud::load(&assets()).expect("lazer's HUD fonts and textures");
    hud.begin_play(HudSkin::Argon);
    hud.set_pp_sync(true);
    hud.set_map_bytes(Arc::from(bytes.as_slice()));

    let mut replay = osu_app::autoplay::replay(&map);
    let input = InputFrame { cursor: [256.0, 192.0], mouse_seen: true, ..InputFrame::default() };
    let after_3 = map.objects[3].end_time + 20.0;
    let mut t = map.objects[0].start_time - 100.0;
    while t <= after_3 {
        replay.advance(t, |f| play.frame(f.time, &osu_app::offscreen::Replay::input_of(f)));
        hud.update(&mut play, &PlayView { pf: &pf, t, input: &input, keys: &keys, window, mods: &mods, rate: 1.0, auto: true, hold: Default::default() });
        t += 16.0;
    }
    let pp_1_0 = hud.performance_points().expect("pp at 1.0x");

    // Rate change with NO new judgements (simulating a break).
    hud.update(&mut play, &PlayView { pf: &pf, t: after_3 + 16.0, input: &input, keys: &keys, window, mods: &mods, rate: 1.5, auto: true, hold: Default::default() });
    let pp_1_5 = hud.performance_points().expect("pp must publish at once on rate change during break");
    assert!((pp_1_5 - pp_1_0).abs() > 1e-4, "expected 1.5x pp ({pp_1_5}) to differ from 1.0x ({pp_1_0})");

    let mut ref_calc = osu_pp::LivePp::new(&bytes, &osu_pp::Mods { clock_rate: Some(1.5), plain_rate: true, ..osu_pp::Mods::NOMOD }).unwrap();
    let s = play.field_judge().unwrap().score();
    let judged = osu_pp::Judged {
        max_combo: s.max_combo,
        n300: s.count(osu_judge::HitResult::Great),
        n100: s.count(osu_judge::HitResult::Ok),
        n50: s.count(osu_judge::HitResult::Meh),
        misses: s.count(osu_judge::HitResult::Miss),
        slider_end_hits: s.count(osu_judge::HitResult::SliderTailHit),
        large_tick_hits: s.count(osu_judge::HitResult::LargeTickHit),
        large_tick_misses: s.count(osu_judge::HitResult::LargeTickMiss),
        accuracy: Some(s.accuracy()),
        legacy_total_score: None,
    };
    let want = ref_calc.at(3, judged).unwrap();
    assert!((pp_1_5 - want).abs() < 1e-12, "1.5x during break: got {pp_1_5}, want {want}");
}

/// When several judgements arrive before timed attributes are ready (or in a backlog), only the latest is evaluated.
#[test]
fn live_pp_startup_backlog_evaluates_only_latest() {
    use osu_app::lazer_hud::PpFeed;
    use osu_lazer::hud::HudJudgement;

    let root = crate::common::manifest_dir().join("../..");
    let bytes: Arc<[u8]> = std::fs::read(root.join("reference/maps/repeat_sliders.osu")).expect("repeat_sliders map").into();
    let map = load_playable(&bytes, &Mods::none()).expect("map");
    let end_times: Arc<[f64]> = map.objects.iter().map(|o| o.end_time).collect();

    let mut feed = PpFeed::start_test(Arc::clone(&bytes), Arc::clone(&end_times), 1.0, false).expect("pp feed");
    let judgements: Vec<HudJudgement> = (0..10)
        .map(|i| HudJudgement {
            result: osu_judge::HitResult::Great,
            time_offset: 0.0,
            applied_at: end_times[i],
            has_hit_window: true,
            health_change: 0.0,
            object_end_time: end_times[i],
            score: osu_judge::JudgementScore { max_combo: i as u32 + 1, great: i as u32 + 1, accuracy: 1.0, ..Default::default() },
        })
        .collect();

    let _ = feed.update_test(&judgements);
    let until = std::time::Instant::now() + std::time::Duration::from_secs(20);
    while feed.done_count_test() < 10 && std::time::Instant::now() < until {
        std::thread::yield_now();
    }
    assert_eq!(feed.done_count_test(), 10, "worker must drain all 10 queued judgements");
    assert_eq!(feed.eval_count_test(), 1, "worker must evaluate only the latest judgement from the backlog");

    let got = feed.sync_and_read_test().expect("latest judgement pp");
    let mut ref_calc = osu_pp::LivePp::new(&bytes, &osu_pp::Mods::NOMOD).unwrap();
    let want = ref_calc.at(9, osu_pp::Judged { max_combo: 10, n300: 10, accuracy: Some(1.0), ..Default::default() }).unwrap();
    assert!((got - want).abs() < 1e-12, "got {got}, want {want}");
}

/// A frame that raises more judgements than the ring holds (a long slider's repeats and ticks in one catch-up frame) must still
/// deliver its last judgement: the counter ends on the pp of the newest one, not of one the full ring kept.
#[test]
fn live_pp_full_ring_keeps_the_last_judgement() {
    use osu_app::lazer_hud::PpFeed;
    use osu_lazer::hud::HudJudgement;

    let root = crate::common::manifest_dir().join("../..");
    let bytes: Arc<[u8]> = std::fs::read(root.join("reference/maps/repeat_sliders.osu")).expect("repeat_sliders map").into();
    let map = load_playable(&bytes, &Mods::none()).expect("map");
    let end_times: Arc<[f64]> = map.objects.iter().map(|o| o.end_time).collect();
    let last = end_times.len() - 1;

    let mut feed = PpFeed::start_test(Arc::clone(&bytes), Arc::clone(&end_times), 1.0, false).expect("pp feed");
    let n = 5000u32;
    let judgements: Vec<HudJudgement> = (0..n)
        .map(|i| HudJudgement {
            result: osu_judge::HitResult::Great,
            time_offset: 0.0,
            applied_at: end_times[last],
            has_hit_window: true,
            health_change: 0.0,
            object_end_time: end_times[(i as usize * end_times.len() / n as usize).min(last)],
            score: osu_judge::JudgementScore { max_combo: i + 1, great: i + 1, accuracy: 1.0, ..Default::default() },
        })
        .collect();
    let mut ref_calc = osu_pp::LivePp::new(&bytes, &osu_pp::Mods::NOMOD).unwrap();
    let want = ref_calc.at(last, osu_pp::Judged { max_combo: n, n300: n, accuracy: Some(1.0), ..Default::default() }).unwrap();

    let mut got = feed.update_test(&judgements);
    let until = std::time::Instant::now() + std::time::Duration::from_secs(20);
    while got.is_none_or(|g| (g - want).abs() > 1e-9) && std::time::Instant::now() < until {
        std::thread::sleep(std::time::Duration::from_millis(1));
        // later frames with no new judgement
        got = feed.update_test(&[]);
    }
    let got = got.expect("pp");
    assert!((got - want).abs() < 1e-9, "the counter ended on {got}, the last judgement gives {want}");
}

/// Practice seek clears stale pp immediately and reuses the existing pp worker and its attribute cache.
#[test]
fn live_pp_seek_clears_stale_value_and_reuses_cache() {
    let root = crate::common::manifest_dir().join("../..");
    let bytes = std::fs::read(root.join("reference/maps/repeat_sliders.osu")).expect("repeat_sliders map");
    let map = Arc::new(load_playable(&bytes, &Mods::none()).expect("map"));
    let frames_json: serde_json::Value = serde_json::from_slice(&std::fs::read(root.join("reference/golden/repeat_sliders.NM.mixed.frames.json")).expect("frames")).unwrap();
    let judge_json: serde_json::Value = serde_json::from_slice(&std::fs::read(root.join("reference/golden/repeat_sliders.NM.mixed.judge.json")).expect("judge")).unwrap();
    let frames = osu_judge::golden::parse_frames(&frames_json).unwrap().frames;
    let passes = osu_judge::golden::parse_judge(&judge_json).unwrap().passes.expect("passes");
    let inputs = osu_judge::replay_inputs_at(&frames, &passes);

    let window = [1280.0, 720.0];
    let pf = Playfield::new((*map).clone());
    let mut play = PlayMode::new(Arc::clone(&map));
    let keys = KeyOverlay::new();
    let mods = Mods::none();
    let mut hud = LazerHud::load(&assets()).expect("lazer's HUD fonts and textures");
    hud.begin_play(HudSkin::Argon);
    hud.set_pp_sync(true);
    hud.set_map_bytes(Arc::from(bytes.as_slice()));

    let mid = passes.len() / 3;
    for (&t, f) in passes[..mid].iter().zip(inputs[..mid].iter()) {
        let input = InputFrame { cursor: [f.x, f.y], mouse_seen: true, z: f.left, x: f.right, ..InputFrame::default() };
        play.frame(t, &input);
        hud.update(&mut play, &PlayView { pf: &pf, t, input: &input, keys: &keys, window, mods: &mods, rate: mods.rate, auto: false, hold: Default::default() });
    }
    assert_eq!(hud.pp_worker_spawns(), 1);
    assert!(hud.performance_points().is_some_and(|p| p > 0.0));

    // Seek forward: judge resets to empty state, stale pp is cleared, worker is reused.
    let seek_target = passes[mid + 20];
    play.seek(seek_target);
    let input_zero = InputFrame::default();
    hud.update(&mut play, &PlayView { pf: &pf, t: seek_target, input: &input_zero, keys: &keys, window, mods: &mods, rate: mods.rate, auto: false, hold: Default::default() });
    assert_eq!(hud.pp_worker_spawns(), 1, "seek must reuse the existing pp worker");
    assert_eq!(hud.performance_points(), None, "seek must clear stale pp when judge has no post-seek judgements");
}

/// lazer: PerformancePointsCounter.onJudgementChanged reads the updated score
/// and the end time of the last result popped by Playfield.Update.
#[test]
fn live_pp_replay_seek_backward_uses_earliest_reverted_end_time() {
    let bytes = b"osu file format v14\n[General]\nMode:0\n[Difficulty]\nHPDrainRate:5\nCircleSize:4\nOverallDifficulty:8\nApproachRate:9\n\
        [TimingPoints]\n0,500,4,1,0,100,1,0\n[HitObjects]\n80,100,1000,1,0\n400,150,1250,1,0\n70,260,1500,1,0\n430,120,1750,1,0\n260,220,2000,1,0\n120,140,2250,1,0\n";
    let mods = Mods::none();
    let map = Arc::new(load_playable(bytes, &mods).unwrap());
    let pf = Playfield::new(Arc::clone(&map));
    let mut play = PlayMode::new(Arc::clone(&map));
    let keys = KeyOverlay::new();
    let input = InputFrame::default();
    let view = |t| PlayView { pf: &pf, t, input: &input, keys: &keys, window: [1280.0, 720.0], mods: &mods, rate: mods.rate, auto: true, hold: Default::default() };
    let mut hud = LazerHud::load(&assets()).unwrap();
    hud.begin_play(HudSkin::Argon);
    hud.set_pp_sync(true);
    hud.set_map_bytes(Arc::from(bytes.as_slice()));
    hud.update(&mut play, &view(900.0));
    let mut replay = osu_app::autoplay::replay(&map);
    replay.advance(2100.0, |f| play.frame(f.time, &osu_app::offscreen::Replay::input_of(f)));
    hud.update(&mut play, &view(2100.0));
    assert_eq!(play.played_judgements().len(), 5);

    let mut calculator = osu_pp::LivePp::new(bytes, &osu_pp::Mods::NOMOD).unwrap();
    let judged = osu_pp::Judged { max_combo: 3, n300: 3, accuracy: Some(1.0), ..Default::default() };
    let remaining = calculator.at(2, judged).unwrap();
    let reverted = calculator.at(3, judged).unwrap();
    assert!((reverted - remaining).abs() > 1e-3);
    for t in [1600.0, 1550.0, 1650.0] {
        replay.seek_play(t, &mut play);
        hud.update(&mut play, &view(t));
        assert_eq!(play.played_judgements().len(), 3);
        assert_eq!(hud.performance_points(), Some(reverted), "at {t}");
    }
    replay.seek_play(1780.0, &mut play);
    hud.update(&mut play, &view(1780.0));
    assert_eq!(play.played_judgements().len(), 4);
    let four = osu_pp::Judged { max_combo: 4, n300: 4, accuracy: Some(1.0), ..Default::default() };
    assert_eq!(hud.performance_points(), calculator.at(3, four));
    assert_eq!(hud.pp_worker_spawns(), 1);
}

/// The timeline marks setting applies to the HUD on screen at once: handing the marks over
/// after the HUD is built puts them on its bar, handing `None` (the setting off) takes them
/// off again, and handing them back restores them — no HUD rebuild in between.
#[test]
fn timeline_marks_apply_and_clear_on_the_built_hud() {
    use osu_lazer::replay_timeline::{ReplayTimelineData, TimelineKind};
    let bytes = std::fs::read(crate::common::manifest_dir().join("../../reference/maps/linear.osu")).expect("reference map");
    let map = Arc::new(load_playable(&bytes, &Mods::none()).expect("map"));
    let window = [1280.0, 720.0];
    let pf = Playfield::new((*map).clone());
    let mut play = PlayMode::new(Arc::clone(&map));
    let keys = KeyOverlay::new();
    let mods = Mods::none();
    let mut hud = LazerHud::load(&assets()).expect("lazer's HUD fonts and textures");
    hud.begin_play(HudSkin::Argon);
    let frame = |hud: &mut LazerHud, play: &mut PlayMode, t: f64| {
        let input = InputFrame { cursor: [256.0, 192.0], mouse_seen: true, ..InputFrame::default() };
        play.frame(t, &input);
        hud.update(play, &PlayView { pf: &pf, t, input: &input, keys: &keys, window, mods: &mods, rate: 1.0, auto: false, hold: Default::default() });
    };
    fn timeline_nodes(tree: &osu_ui::Tree, id: osu_ui::NodeId, out: &mut Vec<osu_ui::NodeId>) {
        let node = tree.node(id);
        if node.type_name == Some("ReplayTimeline") {
            out.push(id);
        }
        for c in node.children.clone() {
            timeline_nodes(tree, c, out);
        }
    }
    let marks = |hud: &LazerHud| {
        let mut out = Vec::new();
        timeline_nodes(hud.tree(), hud.tree().root(), &mut out);
        out
    };
    let (first, last) = (pf.first_hit_ms(), pf.end_ms());
    let mid = (first + last) / 2.0;
    let data = ReplayTimelineData {
        events: vec![(first, TimelineKind::Miss), (mid, TimelineKind::Ok), (last, TimelineKind::Miss)],
    };
    for i in 0..3 {
        frame(&mut hud, &mut play, first - 500.0 + i as f64 * 50.0);
    }
    assert!(hud.is_built());
    assert!(marks(&hud).is_empty(), "no marks before the handover");

    hud.set_replay_timeline(7, Some(data.clone()));
    assert_eq!(hud.replay_timeline_applied_on(), Some(true));
    for i in 0..2 {
        frame(&mut hud, &mut play, first - 400.0 + i as f64 * 50.0);
    }
    let on = marks(&hud);
    assert_eq!(on.len(), 1, "the marks land on the built HUD's bar at once");
    let r = hud.tree().screen_space_draw_quad(on[0]).aabb_float();
    assert!(r.w > 1.0 && r.h > 1.0, "the marks span the bar: {r:?}");
    assert!(hud.timeline_seek_time([r.x + r.w / 2.0, r.y + r.h / 2.0]).is_some(), "a click on the marks seeks");

    hud.set_replay_timeline(7, None);
    assert_eq!(hud.replay_timeline_applied_on(), Some(false), "the off handover is the one the app makes when the setting turns off");
    for i in 0..2 {
        frame(&mut hud, &mut play, first - 300.0 + i as f64 * 50.0);
    }
    assert!(marks(&hud).is_empty(), "turning the setting off takes the marks off the built HUD");

    hud.set_replay_timeline(7, Some(data));
    for i in 0..2 {
        frame(&mut hud, &mut play, first - 200.0 + i as f64 * 50.0);
    }
    assert_eq!(marks(&hud).len(), 1, "turning it back on puts them back without a rebuild");
    hud.end_play();
    assert_eq!(hud.replay_timeline_applied_on(), None, "the next play starts unhanded");
}
