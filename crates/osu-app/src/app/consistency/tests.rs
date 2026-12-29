use super::*;

fn player() -> (App, Box<dyn std::any::Any>) {
    let map = crate::manifest_dir().join("../../reference/maps/catmull.osu");
    let (mut app, dev) = super::super::resume_tests::test_app_with_map(&std::fs::read(map).unwrap());
    app.pause.flow = PauseFlow::Playing;
    app.key(KeyCode::ControlLeft, true, false);
    (app, dev)
}

fn sample() -> SectionStats {
    SectionStats { accuracy: 0.975, misses: 1, judged: 40, mean_error_ms: Some(-3.0), unstable_rate: Some(86.) }
}

#[test]
fn matching_only_compares_map_offsets_on_the_same_map() {
    let saved = Setup::from([("Map".into(), "a".into()), ("Map offset".into(), "8".into()), ("Output".into(), "exclusive".into())]);
    let mut live = saved.clone();
    live.insert("Map offset".into(), "0".into());
    assert_eq!(differences(&saved, &live), [("Map offset", "8", "0")]);
    live.insert("Map".into(), "b".into());
    assert!(differences(&saved, &live).is_empty());
    live.insert("Output".into(), "shared".into());
    assert_eq!(differences(&saved, &live), [("Output", "exclusive", "shared")]);
}

#[test]
fn practice_history_round_trip_pins_previous_runs_and_recalls_the_section() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("practice.json");
    let (mut app, _dev) = player();
    app.checks.store = Store::open(path.clone());
    app.key(KeyCode::KeyJ, true, false);
    assert!(app.checks.open);
    app.record_attempt(sample(), true);
    assert!(app.checks.store.book.drills.is_empty());
    app.key(KeyCode::KeyK, true, false);
    let ab = (1500., 3800.);
    app.section = SectionLoop::from_points(ab.0, ab.1);
    app.record_attempt(sample(), true);
    app.key(KeyCode::KeyL, true, false);
    let key = app.drill_key();
    for i in 0..11 {
        app.record_attempt(SectionStats { misses: i, ..sample() }, true);
    }
    drop(app);
    let (mut app, _dev2) = player();
    app.checks.store = Store::open(path);
    let d = app.checks.store.book.find(&key, Some(ab)).unwrap();
    assert_eq!(d.recent.len(), 10);
    assert_eq!(d.recent[0].misses, 10.);
    assert_eq!(d.recent[9].misses, 1.);
    assert_eq!(d.pinned.len(), 1);
    assert_eq!(d.pinned[0].misses, 1.);
    assert!(history::summary(&d.recent).contains("5.5 miss"));
    app.key(KeyCode::KeyJ, true, false);
    app.key(KeyCode::KeyG, true, false);
    assert_eq!(app.section.range(), Some(ab));
    assert!(!app.score.scorable);
    assert!(app.checks.valid);
    app.rate = 1.1;
    assert_ne!(app.drill_key(), key);
    app.rate = 1.;
    app.mods.overrides.ar = Some(9.);
    assert_ne!(app.drill_key(), key);
    app.mods.overrides.ar = None;
    app.mods.hidden = true;
    assert_ne!(app.drill_key(), key);
    assert!(app.checks.store.book.find(&key, None).is_none());
}

#[test]
fn assisted_partial_and_empty_runs_never_enter_history() {
    let (mut app, _dev) = player();
    app.checks.store.book.setup = Some(Setup::new());
    app.record_attempt(sample(), false);
    app.record_attempt(SectionStats::default(), true);
    app.args.auto = true;
    app.record_attempt(sample(), true);
    app.args.auto = false;
    app.mods.assist.relax = true;
    app.record_attempt(sample(), true);
    app.mods.assist.relax = false;
    app.mods.assist.autopilot = true;
    app.record_attempt(sample(), true);
    app.mods.assist.autopilot = false;
    app.checks.begin(&app.audio);
    assert!(app.seek_to(500.));
    assert!(!app.checks.valid);
    app.record_attempt(sample(), app.checks.valid);
    assert!(app.checks.store.book.drills.is_empty());
}

#[test]
fn broken_history_is_never_overwritten() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("old.json");
    std::fs::write(&path, "unfinished").unwrap();
    let mut store = Store::open(path.clone());
    assert!(store.problem.is_some());
    store.save();
    drop(store);
    assert_eq!(std::fs::read_to_string(path).unwrap(), "unfinished");
}

#[test]
fn panel_renders_and_closes_on_a_live_play() {
    let (mut app, _dev) = player();
    app.key(KeyCode::KeyJ, true, false);
    let mut r = pollster::block_on(Renderer::new_offscreen(1280, 720, Default::default())).unwrap();
    app.checks.store.book.setup = Some(app.setup_snapshot(&app.audio.stats()));
    for _ in 0..10 {
        app.checks.store.book.add(app.drill_key(), None, Attempt::new(sample(), 0, 0, 4.5));
    }
    app.refresh_checks(Instant::now());
    assert!(app.checks.rows.iter().any(|(k, v)| k == "Median (10)" && v.contains("-3.0 ms")));
    app.checks.paint(&mut app.scene, 1280, 720);
    r.render(&app.scene).unwrap();
    let pixels = r.read_pixels().unwrap();
    assert!(pixels.pixels().filter(|p| p[1] > 180).count() > 1000);
    app.key(KeyCode::KeyJ, true, false);
    assert!(!app.checks.open);
}

#[test]
fn full_maps_use_real_ms_and_pausing_tracking_keeps_the_baseline() {
    let dir = tempfile::tempdir().unwrap();
    let (mut app, _dev) = player();
    app.checks.store = Store::open(dir.path().join("history.json"));
    app.key(KeyCode::KeyJ, true, false);
    app.key(KeyCode::KeyK, true, false);
    app.rate = 1.5;
    app.checks.begin(&app.audio);
    let mut summary = app.judge.snapshot().unwrap();
    summary.great = 8;
    summary.mean_error_ms = Some(-15.);
    app.record_complete_map(&summary);
    app.key(KeyCode::KeyL, true, false);
    app.key(KeyCode::KeyT, true, false);
    assert!(!app.checks.store.book.tracking());
    app.checks.begin(&app.audio);
    summary.mean_error_ms = Some(3.);
    app.record_complete_map(&summary);
    let d = &app.checks.store.book.drills[0];
    assert_eq!(d.recent.len(), 1);
    assert_eq!(d.pinned[0].bias, Some(-10.));
    app.key(KeyCode::KeyT, true, false);
    app.checks.begin(&app.audio);
    app.record_complete_map(&summary);
    let d = &app.checks.store.book.drills[0];
    assert_eq!(d.recent[0].bias, Some(2.));
    assert_eq!(d.pinned[0].bias, Some(-10.));
}

#[test]
fn stalls_exclude_pause_time_and_missing_hits_have_no_invented_timing() {
    let mut c = Consistency::default();
    c.store.book.setup = Some(Setup::new());
    let t = Instant::now();
    c.frame(t, true);
    c.frame(t + Duration::from_millis(7), true);
    c.frame(t + Duration::from_millis(8), false);
    c.frame(t + Duration::from_secs(10), true);
    assert_eq!(c.worst, 7.);
    let good = Attempt::new(sample(), 0, 0, 0.);
    let missed = Attempt::new(SectionStats { judged: 1, misses: 1, ..Default::default() }, 0, 0, 0.);
    assert!(history::changes(&[missed], &[good]).is_none());
    let shifted = Attempt { bias: Some(2.), ur: Some(92.), ..good };
    let changes = history::changes(&[missed, shifted], &[good]).unwrap();
    assert!(changes.contains("+5.0 ms") && changes.contains("+6 UR"));
}

#[test]
fn practice_compares_ten_in_memory_without_writing_a_reference() {
    let (mut app, _dev) = player();
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("practice.json");
    app.checks.store = Store::open(path.clone());
    app.section = SectionLoop::from_points(50., 2800.);
    for _ in 0..12 {
        app.record_attempt(sample(), true);
    }
    let delta = app.record_attempt(SectionStats { accuracy: 0.985, misses: 0, ..sample() }, true).unwrap();
    assert!(delta.contains("prior 9") && delta.contains("+1.00 pts") && delta.contains("-1.0 misses"));
    assert_eq!(app.checks.store.book.drills[0].recent.len(), 10);
    app.rate = 1.25;
    assert!(app.record_attempt(sample(), true).unwrap().contains("compare loops"));
    drop(app);
    assert!(!path.exists());
}

#[test]
fn history_colours_follow_performance_not_the_sign_of_the_value() {
    use std::cmp::Ordering::{Equal as same, Greater as better, Less as worse};
    let normal = Attempt { accuracy: 95., misses: 2., bias: Some(-3.), ur: Some(90.), frame_gap: 5., ..Default::default() };
    let fast = Attempt { accuracy: 98., misses: 1., bias: Some(1.), ur: Some(84.), frame_gap: 4., ..normal };
    let slow = Attempt { accuracy: 93., misses: 3., bias: Some(-6.), ur: Some(96.), frame_gap: 6., ..normal };
    assert_eq!(history::trends(&[fast, normal, slow]), [[better; 5], [same; 5], [worse; 5]]);
    let missing = Attempt { bias: None, ur: None, accuracy: 95.001, ..normal };
    assert_eq!(history::trends(&[missing, normal]), [[same; 5]; 2]);
    let late = Attempt { bias: Some(3.), ..normal };
    assert_eq!(history::trends(&[normal, late]), [[same; 5]; 2]);
    assert_eq!(history::trends(&[fast]), [[same; 5]]);
}
