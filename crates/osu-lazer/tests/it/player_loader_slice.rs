//! The player loader (`osu_lazer::player_loader`) against the oracle (`docs/LAZER-PORT.md`) and as a screen that works.
//!
//! * tree: `tools/ui-compare/ui_compare.py tree` between the oracle dump `reference/golden/ui/player-loader/{a,a720}/player-loader.json`
//!   and the slice, at 0, 100, 500, 1000 and 2000 ms, 1080p and 720p. Once the screen has settled (1000 ms and later) the only nodes
//!   that differ are known (see `KNOWN_STEADY`); before that the masked settings pane differs (its layout at frame 0 is partial in the
//!   oracle), and the number of failing nodes may not grow past what is known.
//! * timing: the loader's minimum time and what moves it (player load time, an inactive window, a focused overlay, disclaimers,
//!   quick restart, skip_waiting).
//! * behaviour: the settings controls send their events, the offset keys adjust.
//!
//! The tree checks skip (and say so) when the goldens, `.assets/lazer` or python are missing.

use osu_lazer::player_loader::slice::{PlayerLoaderSlice, SliceConfig};
use osu_lazer::player_loader::{LoaderConfig, PlayerLoaderEvent};
use std::path::{Path, PathBuf};
use std::process::Command;
use crate::common::{root};

fn slice_with(width: u32, height: u32, times: &[f64], map: &Path, load_ms: f64, config: LoaderConfig) -> Option<PlayerLoaderSlice> {
    let assets = root().join(".assets/lazer");
    if !assets.join("Fonts.Torus.Torus-Regular.bin").exists() || !map.exists() {
        skipped!(".assets/lazer has no fonts, or the map is missing");
        return None;
    }
    Some(PlayerLoaderSlice::new(SliceConfig { width, height, snapshot_times: times.to_vec(), assets, map: map.to_path_buf(), player_load_ms: load_ms, config }))
}

fn linear() -> PathBuf {
    root().join("reference/maps/linear.osu")
}

fn quick(config: LoaderConfig, load_ms: f64) -> Option<PlayerLoaderSlice> {
    slice_with(1920, 1080, &[], &linear(), load_ms, config)
}

fn python(args: &[&str]) -> Option<(bool, String)> {
    // no python is a failure, never a pass
    let py = ["python", "python3"].into_iter().find(|p| Command::new(p).arg("--version").output().is_ok_and(|o| o.status.success())).expect("python is needed for the compare scripts");
    let out = Command::new(py).arg("-I").args(args).current_dir(root()).output().expect("python runs");
    let text = format!("{}{}", String::from_utf8_lossy(&out.stdout), String::from_utf8_lossy(&out.stderr));
    Some((out.status.success(), text))
}

/// The nodes that differ from the oracle once the screen has settled, and why (PROVEN by the compare output):
/// * `0.1.0.0.5*`: the metadata grid's source line: the oracle's source is Japanese (CJK glyphs of the fallback font, not in `.assets`).
/// * Circle, Box and SpriteIcon under `0.3.*`: the settings' revert buttons. The oracle's buttons were built in the same frame as the
///   pane and never updated (the pane is masked away), so they keep the quads of the frame-0 layout; the slice lays them out in full.
fn known_steady(name: &str, path: &str) -> bool {
    path.starts_with("0.1.0.0.5") || (path.starts_with("0.3.") && matches!(name, "Circle" | "Box" | "SpriteIcon"))
}

/// Runs the slice to 2000 ms and compares; the results are `(time, failing (name, path) list, failures total)`.
fn tree_check(width: u32, height: u32, dir: &str) {
    let golden = root().join(format!("reference/golden/ui/player-loader/{dir}/player-loader.json"));
    if !golden.exists() {
        skipped!("no golden {}", golden.display());
        return;
    }
    let times = [0.0, 100.0, 500.0, 1000.0, 2000.0];
    // a player that is never ready, so nothing leaves the screen while it is compared
    let Some(mut s) = slice_with(width, height, &times, &linear(), 1.0e6, LoaderConfig::default()) else { return };
    s.run(2000.0);
    let dir_tmp = std::env::temp_dir().join("osu-rs-player-loader-tests");
    std::fs::create_dir_all(&dir_tmp).expect("temp dir");
    let ours = dir_tmp.join(format!("pl-{width}.json"));
    s.write_document(&ours).expect("write the dump");
    let Some((ok, text)) = python(&["tools/ui-compare/ui_compare.py", "tree", golden.to_str().expect("path"), ours.to_str().expect("path"), "--show", "600"]) else {
        skipped!("no python");
        return;
    };
    // exit 1 is "some nodes differ" (judged below against the known list); a crash prints a traceback
    assert!(ok || !text.contains("Traceback"), "ui_compare.py crashed:\n{text}");
    assert!(text.lines().any(|l| l.starts_with("RESULT: ")), "ui_compare.py printed no RESULT line:\n{text}");
    let mut time = -1.0f64;
    let mut seen = 0;
    let mut fails: Vec<(f64, String, String, String)> = Vec::new();
    for line in text.lines() {
        if let Some(rest) = line.strip_prefix("tree t=") {
            time = rest.split_whitespace().next().and_then(|t| t.parse().ok()).expect("time");
            seen += 1;
        } else if let Some(rest) = line.trim_start().strip_prefix('[') {
            // `[geometry] Name [p:0.1.2]: quad differs ...`
            let (category, rest) = rest.split_once("] ").expect("category");
            let (name, rest) = rest.split_once(" [p:").expect("name");
            let path = rest.split_once(']').expect("path").0;
            fails.push((time, category.to_string(), name.to_string(), path.to_string()));
        }
    }
    assert_eq!(seen, 5, "five snapshots compared:\n{text}");
    for t in [1000.0, 2000.0] {
        let unknown: Vec<_> = fails.iter().filter(|f| f.0 == t && !known_steady(&f.2, &f.3)).collect();
        assert!(unknown.is_empty(), "{width}x{height} t={t}: nodes that differ and are not known to: {unknown:?}\n{text}");
        let n = fails.iter().filter(|f| f.0 == t).count();
        assert!(n <= 32, "{width}x{height} t={t}: {n} failing nodes, 32 are known");
    }
    // the masked pane differs before the screen has settled (the oracle's three settings groups stand at the heights of their first
    // frames, partway through the 250 ms auto size, which the slice does not reproduce: 111 geometry at 0 and 100 ms); the count may not grow
    for t in [0.0, 100.0, 500.0] {
        let n = fails.iter().filter(|f| f.0 == t).count();
        assert!(n <= 111, "{width}x{height} t={t}: {n} failing nodes, 111 are known");
        let outside: Vec<_> = fails.iter().filter(|f| f.0 == t && !f.3.starts_with("0.3.") && !known_steady(&f.2, &f.3)).collect();
        assert!(outside.is_empty(), "{width}x{height} t={t}: nodes outside the settings pane differ: {outside:?}");
    }
}

#[test]
fn tree_player_loader_1080p() {
    tree_check(1920, 1080, "a");
}

#[test]
fn tree_player_loader_720p() {
    tree_check(1280, 720, "a720");
}

fn event_time(s: &PlayerLoaderSlice, f: impl Fn(&PlayerLoaderEvent) -> bool) -> Option<f64> {
    s.events.iter().find(|(_, e)| f(e)).map(|(t, _)| *t)
}

fn prepare(s: &PlayerLoaderSlice) -> Option<f64> {
    event_time(s, |e| matches!(e, PlayerLoaderEvent::PreparePlayer { .. }))
}

fn ready(s: &PlayerLoaderSlice) -> Option<f64> {
    event_time(s, |e| matches!(e, PlayerLoaderEvent::Ready))
}

#[test]
fn minimum_time_without_disclaimers() {
    let Some(mut s) = quick(LoaderConfig::default(), 0.0) else { return };
    s.run(4000.0);
    // `prepareNewPlayer` at the end of the content's scale-in (about 650 ms)
    let p = prepare(&s).expect("the player is asked for");
    assert!((600.0..=700.0).contains(&p), "PreparePlayer at {p}");
    // PlayerPushDelay 1800 ms, the 500 ms debounce, one frame (4 ms steps)
    assert_eq!(ready(&s), Some(2304.0), "Ready; events {:?}", s.events);
    assert_eq!(s.events.iter().filter(|(_, e)| matches!(e, PlayerLoaderEvent::Ready)).count(), 1, "Ready once");
    assert_eq!(s.screen.minimum_time(), 2300.0);
}

#[test]
fn a_slow_player_moves_ready() {
    let Some(mut s) = quick(LoaderConfig::default(), 3000.0) else { return };
    s.run(8000.0);
    let p = prepare(&s).expect("prepare");
    let r = ready(&s).expect("ready");
    // the player is loaded `3000` ms after it was asked for, then the 500 ms debounce and a frame
    assert!(r >= p + 3000.0 + 500.0, "Ready at {r}, prepare at {p}");
    assert!(r <= p + 3000.0 + 500.0 + 16.0, "Ready at {r}, prepare at {p}");
}

#[test]
fn an_inactive_window_or_a_focused_overlay_holds_the_play() {
    let Some(mut s) = quick(LoaderConfig::default(), 0.0) else { return };
    s.host.window_active = false;
    s.run(3000.0);
    assert_eq!(ready(&s), None, "no play while the window is not active");
    s.host.window_active = true;
    s.host.focused_overlay = true;
    s.step(3004.0);
    s.step(5000.0);
    assert_eq!(ready(&s), None, "no play while an overlay has the focus");
    s.host.focused_overlay = false;
    s.step(5004.0);
    s.step(5508.0);
    s.step(5512.0);
    let r = ready(&s).expect("ready once nothing blocks");
    assert!(r >= 5504.0, "Ready at {r}: the debounce of 500 ms starts when nothing blocks");
}

#[test]
fn quick_restart_skips_the_wait_for_content() {
    let cfg = LoaderConfig { quick_restart: true, ..LoaderConfig::default() };
    let Some(mut s) = quick(cfg, 0.0) else { return };
    s.run(4000.0);
    let r = ready(&s).expect("ready");
    assert!(r <= 2304.0, "a quick restart is never slower than the normal loader: {r}");
}

#[test]
fn skip_waiting_is_the_practice_path() {
    let cfg = LoaderConfig { skip_waiting: true, ..LoaderConfig::default() };
    let Some(mut s) = quick(cfg, 0.0) else { return };
    s.run(100.0);
    assert_eq!(prepare(&s), Some(0.0));
    let r = ready(&s).expect("ready at once");
    assert!(r <= 16.0, "Ready at {r}");
    assert_eq!(s.screen.minimum_time(), 0.0);
}

#[test]
fn a_disclaimer_adds_500_ms() {
    let dir = std::env::temp_dir().join("osu-rs-player-loader-tests");
    std::fs::create_dir_all(&dir).expect("temp dir");
    let Ok(text) = std::fs::read_to_string(linear()) else { return };
    let map = dir.join("epilepsy.osu");
    std::fs::write(&map, text.replacen("[General]", "[General]\nEpilepsyWarning: 1", 1)).expect("write the map");
    let Some(mut s) = slice_with(1920, 1080, &[], &map, 0.0, LoaderConfig::default()) else { return };
    assert_eq!(s.screen.player_push_delay(), 2300.0);
    assert_eq!(s.screen.minimum_time(), 2800.0);
    s.run(4000.0);
    assert_eq!(ready(&s), Some(2804.0));
}

#[test]
fn settings_send_their_events() {
    let Some(mut s) = quick(LoaderConfig::default(), 1.0e6) else { return };
    s.run(1000.0);
    s.screen.adjust_offset(1.0);
    s.screen.adjust_offset(1.0);
    s.screen.groups.dim.set(0.25);
    s.screen.groups.blur.set(0.5);
    s.screen.groups.show_storyboard.set(false);
    s.screen.groups.hitsound_volume.set(0.3);
    s.step(1004.0);
    let has = |f: &dyn Fn(&PlayerLoaderEvent) -> bool| s.events.iter().any(|(_, e)| f(e));
    assert!(has(&|e| matches!(e, PlayerLoaderEvent::OffsetChanged(v) if (*v - 2.0).abs() < 1e-9)), "{:?}", s.events);
    assert!(has(&|e| matches!(e, PlayerLoaderEvent::DimChanged(v) if (*v - 0.25).abs() < 1e-9)));
    assert!(has(&|e| matches!(e, PlayerLoaderEvent::BlurChanged(v) if (*v - 0.5).abs() < 1e-9)));
    assert!(has(&|e| matches!(e, PlayerLoaderEvent::ShowStoryboardChanged(false))));
    assert!(has(&|e| matches!(e, PlayerLoaderEvent::HitsoundVolumeChanged(v) if (*v - 0.3).abs() < 1e-9)));
}

#[test]
fn the_offset_does_not_move_when_it_is_disabled() {
    let cfg = LoaderConfig { allow_offset_adjust: false, ..LoaderConfig::default() };
    let Some(mut s) = quick(cfg, 1.0e6) else { return };
    s.run(1000.0);
    s.screen.adjust_offset(1.0);
    s.step(1004.0);
    assert!(!s.events.iter().any(|(_, e)| matches!(e, PlayerLoaderEvent::OffsetChanged(_))), "{:?}", s.events);
}

// ---- BeatmapOffsetControl's reference score (no oracle capture: `// shortcut`, see below) ----

fn timed_event(offset: f64) -> osu_lazer::results::data::HitEvent {
    osu_lazer::results::data::HitEvent { time_offset: offset, result: osu_judge::HitResult::Great, timed: true, gameplay_rate: 1.0, position: None, object_end: osu_core::Vec2::ZERO, last_object_end: None }
}

/// 60 hits, 5 ms late on average: the median is 5.
fn reference_events() -> Vec<osu_lazer::results::data::HitEvent> {
    (0..60).map(|i| timed_event(5.0 + (i % 7) as f64 - 3.0)).collect()
}

fn nodes_of(s: &PlayerLoaderSlice, type_name: &str) -> Vec<serde_json::Value> {
    s.dump().iter().filter_map(|l| serde_json::from_str::<serde_json::Value>(l).ok()).filter(|v| v["type"] == type_name).collect()
}

fn texts_of(s: &PlayerLoaderSlice) -> Vec<String> {
    s.dump().iter().filter_map(|l| serde_json::from_str::<serde_json::Value>(l).ok()).filter_map(|v| v["text"].as_str().map(str::to_string)).collect()
}

// shortcut: no oracle capture of `BeatmapOffsetControl` with a reference score (the ui-tree host would need a ScoreInfo with hit
// events in `SessionStatics.LastLocalUserScore`); the layout is checked against lazer's source: graph 50 high, then the average hit
// error, then the calibrate button. Upgrade with an oracle `player-loader --reference-score` capture.
#[test]
fn reference_score_shows_the_graph_the_average_error_and_the_button() {
    let Some(mut s) = quick(LoaderConfig::default(), 1.0e6) else { return };
    s.run(1000.0);
    assert!(nodes_of(&s, "HitEventTimingDistributionGraph").is_empty());
    let score = osu_lazer::player_loader::settings::ReferenceScore::from_events(&reference_events());
    assert_eq!(score.as_ref().map(|r| r.median_hit_error), Some(5.0));
    s.screen.set_reference_score(&mut s.tree, &mut s.input, score);
    for i in 1..=60 {
        s.step(1000.0 + i as f64 * 4.0);
    }
    let graph = nodes_of(&s, "HitEventTimingDistributionGraph");
    assert_eq!(graph.len(), 1);
    assert_eq!(graph[0]["draw_size"][1].as_f64(), Some(50.0), "{}", graph[0]);
    assert_eq!(nodes_of(&s, "AverageHitError").len(), 1);
    assert_eq!(nodes_of(&s, "SettingsButton").len(), 1);
    // the mean offset is 5 ms late
    let texts = texts_of(&s);
    assert!(texts.iter().any(|t| t.ends_with("ms late")), "{texts:?}");
    assert!(texts.iter().any(|t| t == "Previous play"));
}

#[test]
fn reference_score_graph_follows_the_offset() {
    let Some(mut s) = quick(LoaderConfig::default(), 1.0e6) else { return };
    s.run(1000.0);
    let score = osu_lazer::player_loader::settings::ReferenceScore::from_events(&reference_events());
    s.screen.set_reference_score(&mut s.tree, &mut s.input, score);
    for i in 1..=60 {
        s.step(1000.0 + i as f64 * 4.0);
    }
    let circles_before = nodes_of(&s, "Circle").len();
    // the offset moves: a red adjustment bar is added to each of the 101 bars (`Bar.UpdateOffset`)
    s.screen.adjust_offset(1.0);
    for i in 1..=120 {
        s.step(1300.0 + i as f64 * 4.0);
    }
    assert_eq!(nodes_of(&s, "Circle").len(), circles_before + 101);
}

#[test]
fn a_short_play_shows_the_too_short_notice_and_no_graph() {
    let Some(mut s) = quick(LoaderConfig::default(), 1.0e6) else { return };
    s.run(1000.0);
    let few: Vec<_> = (0..10).map(|i| timed_event(i as f64)).collect();
    let score = osu_lazer::player_loader::settings::ReferenceScore::from_events(&few);
    s.screen.set_reference_score(&mut s.tree, &mut s.input, score);
    s.step(1004.0);
    s.step(1008.0);
    assert!(nodes_of(&s, "HitEventTimingDistributionGraph").is_empty());
    assert!(nodes_of(&s, "SettingsButton").is_empty());
    let texts = texts_of(&s).join(" ");
    assert!(texts.contains("too  short"), "{texts}");
}
