//! What the Pure edition (lazer one to one) must not show or do during a play, against the extended edition's behaviour.

use super::resume_tests::test_app_with_map;
use super::*;
use crate::edition::TestPure;
use crate::settings::{self, FrameLimit};
use winit::keyboard::{ModifiersState, PhysicalKey};

/// Circles at 1 s, 20 s and 30 s with a break between the last two: gameplay starts at -1000 ms.
const MAP: &[u8] = b"osu file format v14\n\n[General]\nMode:0\n\n[Events]\n2,21000,29000\n\n[Difficulty]\nHPDrainRate:5\nCircleSize:4\nOverallDifficulty:5\nApproachRate:5\nSliderMultiplier:1.4\nSliderTickRate:1\n\n[TimingPoints]\n0,500,4,1,0,100,1,0\n\n[HitObjects]\n100,100,1000,1,0\n100,200,20000,1,0\n480,100,30000,1,0\n";

#[test]
fn ctrl_j_opens_no_consistency_panel() {
    let (mut app, _dev) = test_app_with_map(MAP);
    app.modifiers.ctrl = true;
    {
        let _pure = TestPure::start();
        assert!(!app.consistency_key(KeyCode::KeyJ, false));
    }
    assert!(app.consistency_key(KeyCode::KeyJ, false), "the extended edition has it");
}

#[test]
fn replay_mistake_keys_do_nothing() {
    use osu_judge::{HitResult, Judgement, JudgementScore};
    let (mut app, _dev) = test_app_with_map(MAP);
    app.entry.practice.holding = false;
    app.watch.replay = Some(Replay::from_frames(&app.pf.map, &[]));
    let miss = Judgement {
        index: 1, nested: None, nested_index: None, time: 20_000.0, end_time: 20_000.0, time_offset: 0.0,
        result: HitResult::Miss, max_result: HitResult::Great, total_score: 0, combo: 0, health_before: 0.0,
        health_change: 0.0, health: 0.0, gameplay_rate: 1.0, position: None, score: JudgementScore::default(),
    };
    let analysis = crate::replay_analysis::ReplayAnalysis::from_judgements(&app.pf.map, vec![miss]);
    app.watch.stats = crate::replay_stats::ReplayStatsHolder::from_analysis(analysis);
    let pure = TestPure::start();
    for (from, key) in [(0.0, KeyCode::F9), (25_000.0, KeyCode::F8), (20_000.0, KeyCode::F6)] {
        app.seek_to(from);
        app.key(key, true, false);
        assert!((app.map_time() - from).abs() < 100.0, "{key:?} moved to {}", app.map_time());
        assert!(app.watch.replay.is_some() && app.section.range().is_none(), "{key:?} left the replay");
    }
    drop(pure);
    app.seek_to(0.0);
    app.key(KeyCode::F9, true, false);
    assert!((app.map_time() - 19_000.0).abs() < 100.0, "the extended edition seeks, at {}", app.map_time());
}

#[test]
fn only_ctrl_f7_cycles_the_limiter_and_in_lazers_order() {
    use crate::play_keys::{cycles_frame_sync, next_frame_limit};
    use FrameLimit::{Limit2x, Limit4x, Limit8x, Unlimited, VSync, VSyncVRR};
    let (mut app, _dev) = test_app_with_map(MAP);
    let _pure = TestPure::start();
    let before = settings::frame_limit();
    app.key(KeyCode::F7, true, false);
    assert_eq!(settings::frame_limit(), before, "F7 alone does nothing");

    let f7 = PhysicalKey::Code(KeyCode::F7);
    assert!(cycles_frame_sync(f7, ModifiersState::CONTROL, false));
    assert!(!cycles_frame_sync(f7, ModifiersState::empty(), false));
    assert!(!cycles_frame_sync(f7, ModifiersState::CONTROL | ModifiersState::ALT, false), "lazer's threading mode");
    assert!(!cycles_frame_sync(f7, ModifiersState::CONTROL, true), "a key binding row takes it");
    let order = [VSync, VSyncVRR, Limit2x, Limit4x, Limit8x, Unlimited];
    for (i, limit) in order.into_iter().enumerate() {
        assert_eq!(next_frame_limit(limit), order[(i + 1) % order.len()]);
    }
}

#[test]
fn the_limiter_offers_lazers_list_and_unlimited_stops_at_1000() {
    use crate::fps_view;
    let _pure = TestPure::start();
    let choices = FrameLimit::Unlimited.choices_with_current();
    assert_eq!(
        FrameLimit::labels(&choices, None),
        ["VSync", "VSync (VRR low latency)", "2x refresh rate", "4x refresh rate", "8x refresh rate", "Basically unlimited"]
    );
    assert_eq!(FrameLimit::from_lazer("Unlimited"), Some(FrameLimit::Unlimited));
    for hz in [60.0, 280.0] {
        assert_eq!(FrameLimit::Unlimited.cap_at(hz), Some(1000.0));
    }
    assert_eq!(fps_view::aim_hz(FrameLimit::VSync), 1000.0);
    // lazer: GameThread.updateMaximumHz
    fps_view::set_window_active(false);
    assert_eq!(fps_view::cap_hz(FrameLimit::Unlimited), Some(60.0));
    fps_view::set_window_active(true);
    assert_eq!(fps_view::cap_hz(FrameLimit::Unlimited), Some(1000.0));
}

/// PROVEN against the frame-sync oracle rows for single-thread draw and multi-thread update targets.
#[test]
fn every_limit_matches_the_frame_sync_oracle() {
    let path = concat!(env!("CARGO_MANIFEST_DIR"), "/../../reference/golden/frame-sync/limits.json");
    let bytes = std::fs::read(path).unwrap_or_else(|e| panic!("missing frame-sync golden {path}: {e}"));
    let golden: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
    let _pure = TestPure::start();
    let mut unlimited = 0;
    let mut update_rows = 0;
    for row in golden["rows"].as_array().unwrap() {
        let limit = FrameLimit::from_lazer(row["frame_sync"].as_str().unwrap()).unwrap();
        if row["execution"] == "MultiThreaded" {
            let hz = super::live_updates::update_hz(limit, row["refresh_hz"].as_f64().unwrap());
            assert!((hz - row["update_hz"].as_f64().unwrap()).abs() < 1e-8, "{row}");
            update_rows += 1;
            continue;
        }
        assert_eq!(row["execution"], "SingleThread");
        unlimited += usize::from(limit == FrameLimit::Unlimited);
        let cap = limit.cap_at(row["refresh_hz"].as_f64().unwrap()).unwrap();
        assert!((cap - row["draw_hz"].as_f64().unwrap()).abs() < 1e-8, "{row}");
        assert_eq!(limit.present() == osu_render::PresentPreference::Vsync, row["vsync"], "{row}");
    }
    assert!(unlimited > 0);
    assert_eq!(update_rows, 48);
}

#[test]
fn the_offset_keys_lock_ten_seconds_in_except_in_breaks_and_replays() {
    let (mut app, _dev) = test_app_with_map(MAP);
    app.entry.practice.holding = false;
    let keys = crate::keys::active();
    let (up, down) = (keys.increase_offset, keys.decrease_offset);
    let changes = |app: &mut App, at: f64| {
        app.seek_to(at);
        let before = app.timing.offsets.beatmap_ms;
        app.key(up, true, false);
        let raised = app.timing.offsets.beatmap_ms - before;
        app.key(down, true, false);
        assert_eq!(app.timing.offsets.beatmap_ms, before);
        raised != 0.0
    };
    assert!(changes(&mut app, 15_000.0), "the extended edition always allows it");
    let _pure = TestPure::start();
    assert!(changes(&mut app, 5000.0), "the first ten seconds");
    assert!(!changes(&mut app, 15_000.0), "after them");
    assert!(changes(&mut app, 25_000.0), "a break");
    app.seek_to(5000.0);
    app.pause.flow = PauseFlow::Paused;
    assert!(!app.critical_settings_allowed(), "paused");
    app.pause.flow = PauseFlow::Playing;
    app.watch.replay = Some(Replay::from_frames(&app.pf.map, &[]));
    assert!(changes(&mut app, 15_000.0), "a replay");
}

#[test]
fn a_paused_replay_draws_no_extra_text_and_no_ur_readout() {
    use crate::hud::{self, HudData, HudInfo};
    let (app, _dev) = test_app_with_map(MAP);
    let assets = crate::skin::Assets::default();
    let drawn = |paused: bool| {
        let info = HudInfo {
            fail_ms: None, time_ms: 5000.0, rate: 1.0, paused, fps: 240.0, frame_ms: 4.2,
            window: [1280.0, 720.0], offset_ms: 0.0, offset_age_ms: None, auto: false, debug: false,
            practice: Default::default(), keys: crate::legacy::overlay::KeyOverlay::new(), mods: Default::default(), board: None,
        };
        let data = HudData { stats: app.judge.stats(5000.0), errors: &[], windows: None, first_hit_ms: 1000.0, last_hit_ms: 30_000.0 };
        let mut scene = Scene::new();
        hud::draw(&mut scene, &info, &data, &assets, None, true);
        scene.len()
    };
    assert!(drawn(true) > drawn(false), "the extended edition says paused");
    let _pure = TestPure::start();
    assert_eq!(drawn(true), drawn(false));

    let old = settings::current();
    let live = settings::update_live(|s| s.replay_hit_error_readout = true);
    assert!(!live.replay_hit_error_readout && !settings::replay_hit_error_readout());
    settings::update_live(|s| *s = old);
}
