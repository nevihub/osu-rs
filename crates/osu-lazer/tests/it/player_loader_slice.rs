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

pub(crate) fn slice_with(width: u32, height: u32, times: &[f64], map: &Path, load_ms: f64, config: LoaderConfig) -> Option<PlayerLoaderSlice> {
    let assets = root().join(".assets/lazer");
    if !assets.join("Fonts.Torus.Torus-Regular.bin").exists() || !map.exists() {
        skipped!(".assets/lazer has no fonts, or the map is missing");
        return None;
    }
    Some(PlayerLoaderSlice::new(SliceConfig { width, height, snapshot_times: times.to_vec(), assets, map: map.to_path_buf(), player_load_ms: load_ms, config }))
}

pub(crate) fn linear() -> PathBuf {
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

// ---- BeatmapOffsetControl's reference score, against the oracle's `player-loader --reference-score` captures ----
//
// `crates/osu-lazer/check/capture_player_loader_reference.sh` makes `reference/golden/ui/player-loader/{ref,ref-offset,ref-few}` (1080p, 0, 100, 500
// and 1000 ms; later frames carry the player's loading spinner, whose rotation is wall-time dependent in the oracle). The score is the oracle's
// made-up one: `n` timed hits at offset `mean + 2 * ((k % 41) - 20)` (Great under 25 ms, Ok under 50, else Meh).

fn reference_events(hits: usize, mean: f64) -> Vec<osu_lazer::results::data::HitEvent> {
    use osu_judge::HitResult;
    (0..hits)
        .map(|k| {
            let offset = mean + 2.0 * ((k % 41) as f64 - 20.0);
            let result = if offset.abs() < 25.0 {
                HitResult::Great
            } else if offset.abs() < 50.0 {
                HitResult::Ok
            } else {
                HitResult::Meh
            };
            osu_lazer::results::data::HitEvent { time_offset: offset, result, timed: true, windows: true, gameplay_rate: 1.0, position: None, object_end: osu_core::Vec2::ZERO, last_object_end: None }
        })
        .collect()
}

fn nodes_of(s: &PlayerLoaderSlice, type_name: &str) -> Vec<serde_json::Value> {
    s.dump().iter().filter_map(|l| serde_json::from_str::<serde_json::Value>(l).ok()).filter(|v| v["type"] == type_name).collect()
}

fn texts_of(s: &PlayerLoaderSlice) -> Vec<String> {
    s.dump().iter().filter_map(|l| serde_json::from_str::<serde_json::Value>(l).ok()).filter_map(|v| v["text"].as_str().map(str::to_string)).collect()
}

/// The slice with the oracle's reference score of `hits` hits (8 ms late on average) set before the first frame, run to 1000 ms with the
/// snapshots at 0, 100, 500 and 1000; `step` is the offset change `(delta, time)` made before the frame at that time. `on_frame` runs
/// after every frame.
pub(crate) fn reference_slice_with(hits: usize, step: Option<(f64, f64)>, on_frame: &mut dyn FnMut(&PlayerLoaderSlice)) -> Option<PlayerLoaderSlice> {
    let mut s = slice_with(1920, 1080, &[0.0, 100.0, 500.0, 1000.0], &linear(), 1.0e6, LoaderConfig::default())?;
    let score = osu_lazer::player_loader::settings::ReferenceScore::from_events(&reference_events(hits, 8.0));
    s.screen.set_reference_score(&mut s.tree, &mut s.input, score);
    let mut i = 0i64;
    loop {
        let t = i as f64 * osu_lazer::player_loader::slice::STEP_MS;
        if t > 1000.0 {
            break;
        }
        if let Some((delta, at)) = step
            && t >= at
            && s.time() < at
        {
            s.screen.adjust_offset(delta);
        }
        s.step(t);
        on_frame(&s);
        i += 1;
    }
    Some(s)
}

fn reference_slice(hits: usize, step: Option<(f64, f64)>) -> Option<PlayerLoaderSlice> {
    reference_slice_with(hits, step, &mut |_| {})
}

/// The golden without its `DrawableLinkCompiler`s (and their children), the paths after each shifted down by one.
// shortcut: the slice has no `DrawableLinkCompiler` (`LinkFlow.FlowingChildren` leaves it out of the layout, which osu-ui's flow cannot do:
// proposal for osu-ui, `Tree::flowing_children` skips a node named `DrawableLinkCompiler`); upgrade by comparing the golden as it is.
fn without_link_compilers(golden: &Path, out: &Path) {
    let mut doc: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(golden).expect("golden")).expect("json");
    for snap in doc["snapshots"].as_array_mut().expect("snapshots") {
        let nodes = snap["nodes"].as_array().expect("nodes").clone();
        // (parent path, index) of each compiler
        let compilers: Vec<(String, usize)> = nodes
            .iter()
            .filter(|n| n["type"] == "DrawableLinkCompiler")
            .map(|n| {
                let (parent, idx) = n["path"].as_str().expect("path").rsplit_once('.').expect("a compiler has a parent");
                (parent.to_string(), idx.parse().expect("index"))
            })
            .collect();
        let mut kept = Vec::new();
        for mut n in nodes {
            let mut parts: Vec<String> = n["path"].as_str().expect("path").split('.').map(str::to_string).collect();
            let mut dropped = false;
            for (parent, idx) in &compilers {
                let depth = parent.split('.').count();
                if parts.len() > depth && parts[..depth].join(".") == *parent {
                    let here: usize = parts[depth].parse().expect("index");
                    if here == *idx {
                        dropped = true;
                    } else if here > *idx {
                        parts[depth] = (here - 1).to_string();
                    }
                }
            }
            if !dropped {
                n["path"] = serde_json::json!(parts.join("."));
                kept.push(n);
            }
        }
        snap["node_count"] = serde_json::json!(kept.len());
        snap["nodes"] = serde_json::Value::Array(kept);
    }
    std::fs::write(out, serde_json::to_string(&doc).expect("serialise")).expect("write");
}

/// Compares the slice with `golden` (a folder of `reference/golden/ui/player-loader`) and returns the failing nodes `(time, category, name, path)`.
fn compare_to(s: &PlayerLoaderSlice, golden: &str) -> Vec<(f64, String, String, String)> {
    let golden_path = root().join(format!("reference/golden/ui/player-loader/{golden}/player-loader.json"));
    assert!(golden_path.exists(), "no golden {}", golden_path.display());
    let dir_tmp = std::env::temp_dir().join("osu-rs-player-loader-tests");
    std::fs::create_dir_all(&dir_tmp).expect("temp dir");
    let ours = dir_tmp.join(format!("pl-ref-{golden}.json"));
    s.write_document(&ours).expect("write the dump");
    let theirs = dir_tmp.join(format!("pl-ref-{golden}-golden.json"));
    without_link_compilers(&golden_path, &theirs);
    let (ok, text) = python(&["tools/ui-compare/ui_compare.py", "tree", theirs.to_str().expect("path"), ours.to_str().expect("path"), "--show", "2000"]).expect("python");
    assert!(ok || !text.contains("Traceback"), "ui_compare.py crashed:\n{text}");
    assert!(text.lines().any(|l| l.starts_with("RESULT: ")), "ui_compare.py printed no RESULT line:\n{text}");
    let mut time = -1.0f64;
    let mut fails = Vec::new();
    for line in text.lines() {
        if let Some(rest) = line.strip_prefix("tree t=") {
            time = rest.split_whitespace().next().and_then(|t| t.parse().ok()).expect("time");
        } else if let Some(rest) = line.trim_start().strip_prefix('[') {
            let (category, rest) = rest.split_once("] ").expect("category");
            let (name, rest) = rest.split_once(" [p:").expect("name");
            fails.push((time, category.to_string(), name.to_string(), rest.split_once(']').expect("path").0.to_string()));
        }
    }
    fails
}

/// The path of the offset control's reference part in the golden (the node after the slider, in the control's flow).
fn reference_part(golden: &str) -> String {
    let path = root().join(format!("reference/golden/ui/player-loader/{golden}/player-loader.json"));
    let doc: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(path).expect("golden")).expect("json");
    let nodes = doc["snapshots"].as_array().expect("snapshots").last().expect("snapshot")["nodes"].as_array().expect("nodes").clone();
    let control = nodes.iter().find(|n| n["type"] == "BeatmapOffsetControl").expect("BeatmapOffsetControl")["path"].as_str().expect("path").to_string();
    // control.0 = the flow, flow.0 = the slider, flow.1 = the reference container
    format!("{control}.0.1")
}

fn check_reference(golden: &str, s: &PlayerLoaderSlice) {
    let fails = compare_to(s, golden);
    let part = reference_part(golden);
    let in_part = |f: &&(f64, String, String, String)| f.3 == part || f.3.starts_with(&format!("{part}."));
    // once the screen has settled (1000 ms) the reference part is exact, and so is everything else except what `tree_check` knows
    // (the revert buttons, the metadata grid) and the pane's scrollbar: its fade restarts with every change of the content's height,
    // and the oracle's groups grow partway through their 250 ms auto size, which the slice does not reproduce (`tree_check`), so the
    // fade stands about 1.7 ms apart (alpha 0.589 in the oracle, 0.597 here, in a 200 ms fade)
    let scrollbar_fade = |f: &(f64, String, String, String)| f.3.starts_with("0.3.0.0.1") && matches!(f.1.as_str(), "alpha" | "colour") && matches!(f.2.as_str(), "OsuScrollbar" | "Box");
    // (`known_steady` covers every Circle, Box and SpriteIcon under the pane: it is not applied to the reference part)
    let steady: Vec<_> = fails.iter().filter(|f| f.0 == 1000.0 && !(known_steady(&f.2, &f.3) && !in_part(f)) && !scrollbar_fade(f)).collect();
    assert!(steady.is_empty(), "{golden}: nodes that differ at 1000 ms and are not known to: {steady:#?}");
    // before that the masked pane's layout is partway (the geometry of the groups differs, `tree_check`); everything but geometry
    // (structure, text, colour, alpha, state) of the reference part is exact from the first frame
    let early: Vec<_> = fails.iter().filter(|f| f.0 < 1000.0 && in_part(f) && f.1 != "geometry").collect();
    assert!(early.is_empty(), "{golden}: nodes of the reference part ({part}) that differ before 1000 ms apart from their geometry: {early:#?}");
}

#[test]
fn reference_score_tree_matches_the_oracle() {
    let Some(s) = reference_slice(205, None) else { return };
    check_reference("ref", &s);
}

#[test]
fn reference_score_graph_after_an_offset_step_matches_the_oracle() {
    // +3 ms at 900 ms (the pane has slid in by then: before, the oracle's masked pane does not update): the red additive bars (`Bar.UpdateOffset`) are mid-animation at 1000 ms
    let Some(s) = reference_slice(205, Some((3.0, 900.0))) else { return };
    check_reference("ref-offset", &s);
}

#[test]
fn a_short_reference_score_matches_the_oracle() {
    let Some(s) = reference_slice(10, None) else { return };
    check_reference("ref-few", &s);
    assert!(nodes_of(&s, "HitEventTimingDistributionGraph").is_empty());
    assert!(nodes_of(&s, "SettingsButton").is_empty());
    assert!(texts_of(&s).join(" ").contains("too  short"));
}

/// The window in the background: the oracle's `--window-inactive --freeze-player-load` runs (`reference/golden/loader-inactive/{a,b}`; `b` also
/// `--window-active-at 2500`), 100 ms apart. The player is loaded, the loader is not ready for play, and the metadata display fades in its
/// "Loading paused..." layer 500 ms after the block (lazer: PlayerLoader.Update, BeatmapMetadataDisplay.UserBlocked). The layer (`0.1.0.0.3.2`)
/// must match at every snapshot; from 1100 ms (the loading spinner's fade-out and the rating chip's arrival, which the frozen oracle clock lets
/// finish earlier, are over) only the known settings-pane nodes may differ, up to `last_compared` (the push of the player changes the tree).
fn inactive_check(dir: &str, active_at: Option<f64>, count: u32, last_compared: f64) -> String {
    let golden = root().join(format!("reference/golden/loader-inactive/{dir}/player-loader.json"));
    if !golden.exists() {
        skipped!("no golden {}", golden.display());
        return String::new();
    }
    let times: Vec<f64> = (0..count).map(|i| f64::from(i) * 100.0).collect();
    let Some(mut s) = slice_with(1920, 1080, &times, &linear(), 0.0, LoaderConfig::default()) else { return String::new() };
    s.host.window_active = false;
    let end = f64::from(count - 1) * 100.0;
    let mut i = 0i64;
    while i as f64 * 4.0 <= end {
        let t = i as f64 * 4.0;
        s.host.window_active = active_at.is_some_and(|at| t >= at);
        s.step(t);
        i += 1;
    }
    let dir_tmp = std::env::temp_dir().join("osu-rs-player-loader-tests");
    std::fs::create_dir_all(&dir_tmp).expect("temp dir");
    let ours = dir_tmp.join(format!("pl-inactive-{dir}.json"));
    s.write_document(&ours).expect("write the dump");
    let (ok, text) = python(&["tools/ui-compare/ui_compare.py", "tree", golden.to_str().expect("path"), ours.to_str().expect("path"), "--show", "600"]).expect("python");
    assert!(ok || !text.contains("Traceback"), "ui_compare.py crashed:\n{text}");
    let mut time = -1.0f64;
    let mut seen = 0;
    for line in text.lines() {
        if let Some(rest) = line.strip_prefix("tree t=") {
            time = rest.split_whitespace().next().and_then(|t| t.parse().ok()).expect("time");
            seen += 1;
        } else if let Some(rest) = line.trim_start().strip_prefix('[') {
            let (category, rest) = rest.split_once("] ").expect("category");
            let (name, rest) = rest.split_once(" [p:").expect("name");
            let path = rest.split_once(']').expect("path").0;
            // before 1100 ms the whole metadata display is a few pixels off in geometry: the rating chip arrives in the oracle at a different
            // moment (its difficulty calculation runs on a thread; the frozen clock lets it finish at once), and the display's auto size follows it
            assert!(!path.starts_with("0.1.0.0.3.2") || time > last_compared || (category == "geometry" && time < 1100.0), "t={time}: the loading-paused layer differs: {line}\n{text}");
            if (1100.0..=last_compared).contains(&time) {
                assert!(known_steady(name, path), "t={time}: a node differs and is not known to: {line}\n{text}");
            }
        }
    }
    assert_eq!(seen, count, "snapshots compared:\n{text}");
    format!("{:?}", s.events.iter().map(|(t, e)| (*t, format!("{e:?}"))).filter(|(_, e)| e.starts_with("Ready") || e.starts_with("UserBlocked")).collect::<Vec<_>>())
}

#[test]
fn tree_player_loader_inactive_window() {
    let events = inactive_check("a", None, 41, 4000.0);
    assert!(!events.contains("Ready"), "no play while the window is inactive: {events}");
}

#[test]
fn tree_player_loader_inactive_then_active_window() {
    // active at 2500 ms: the layer fades out (500 ms OutQuint), the debounce of 500 ms runs, the player is pushed at about 3000 ms (compared to 3300 ms: the oracle then stops updating the loader, which its screen stack takes off once the player is in; the slice has no stack)
    let events = inactive_check("b", Some(2500.0), 61, 3300.0);
    assert!(events.contains("UserBlocked(true)") && events.contains("UserBlocked(false)") && events.contains("Ready"), "{events}");
}

#[test]
fn global_offset_link_hover_click_and_offset_volume_controls_work() {
    use osu_ui::{v2, Input, MouseButton};

    let Some(mut s) = reference_slice_with(205, None, &mut |_| {}) else { return };
    let mut t = 1000.0 + osu_lazer::player_loader::slice::STEP_MS;
    let mut step_to = |s: &mut PlayerLoaderSlice, end: f64| {
        while t <= end {
            s.step(t);
            t += osu_lazer::player_loader::slice::STEP_MS;
        }
    };

    // Hover AudioSettings to expand it so the link words are laid out in view.
    let audio_pos = s.tree.to_screen_space(s.screen.groups.audio.root, v2(20.0, 15.0));
    s.pending_inputs.push(Input::MouseMove(audio_pos));
    step_to(&mut s, 1400.0);

    let words = s.screen.groups.offset.global_offset_link_words.clone();
    assert!(!words.is_empty(), "link words should exist");
    let link_pos = s.tree.to_screen_space(words[0], s.tree.draw_size(words[0]) * 0.5);

    // Idle colour is OverlayColourProvider.Light2; hovering fades all words to OsuColour.Yellow (#ffcc22) over 500 ms.
    let close_rgb = |a: osu_ui::Color4, b: osu_ui::Color4| (a.r - b.r).abs() < 0.02 && (a.g - b.g).abs() < 0.02 && (a.b - b.b).abs() < 0.02;
    let idle = osu_lazer::player_loader::widgets::PURPLE.light2();
    let hover = osu_lazer::colour::from_hex("ffcc22");
    let col0 = s.tree.node(words[0]).colour.tl.0;
    assert!(close_rgb(col0, idle), "expected idle colour {idle:?}, got {col0:?}");

    s.pending_inputs.push(Input::MouseMove(link_pos));
    step_to(&mut s, 2000.0);
    for &w in &words {
        let c = s.tree.node(w).colour.tl.0;
        assert!(close_rgb(c, hover), "expected hover colour {hover:?}, got {c:?}");
    }

    // Moving away fades back to idle.
    s.pending_inputs.push(Input::MouseMove(v2(10.0, 10.0)));
    step_to(&mut s, 2600.0);
    let col_back = s.tree.node(words[0]).colour.tl.0;
    assert!(close_rgb(col_back, idle), "expected idle colour after hover lost, got {col_back:?}");

    // Clicking the link emits OpenGlobalOffset.
    s.pending_inputs.push(Input::MouseMove(audio_pos));
    step_to(&mut s, 3000.0);
    let link_pos = s.tree.to_screen_space(words[0], s.tree.draw_size(words[0]) * 0.5);
    s.pending_inputs.push(Input::MouseMove(link_pos));
    s.pending_inputs.push(Input::MouseButton(MouseButton::Left, true));
    s.pending_inputs.push(Input::MouseButton(MouseButton::Left, false));
    step_to(&mut s, 3100.0);
    assert!(s.events.iter().any(|(_, e)| matches!(e, PlayerLoaderEvent::OpenGlobalOffset)), "clicking link should emit OpenGlobalOffset: {:?}", s.events);

    // Other offset and volume controls still work.
    let before_offset = s.screen.groups.offset.current.get();
    assert!(s.screen.adjust_offset(1.5));
    step_to(&mut s, 3150.0);
    assert!((s.screen.groups.offset.current.get() - (before_offset + 1.5)).abs() < 1e-6);
    assert!(s.events.iter().any(|(_, e)| matches!(e, PlayerLoaderEvent::OffsetChanged(_))));

    s.screen.groups.hitsound_volume.set(0.42);
    step_to(&mut s, 3200.0);
    assert!((s.screen.groups.hitsound_volume.get() - 0.42).abs() < 1e-6);
    assert!(s.events.iter().any(|(_, e)| matches!(e, PlayerLoaderEvent::HitsoundVolumeChanged(v) if (*v - 0.42).abs() < 1e-6)));
}

/// lazer: OsuScreen.OnExiting plays `UI/screen-back` for a loader left by Back (it is still `ValidForResume`), once, before the exit
/// itself; a load that failed leaves through `exit` alone and plays nothing (`ValidForResume = false`). STRONG: read in the source, no
/// oracle trace of a loader exit.
#[test]
fn back_plays_the_screen_back_sound_once_and_a_failed_load_plays_none() {
    let sound = |s: &PlayerLoaderSlice| s.events.iter().filter(|(_, e)| matches!(e, PlayerLoaderEvent::Sound(p) if p.name == "UI/screen-back")).count();
    let Some(mut s) = quick(LoaderConfig::default(), 0.0) else { return };
    s.run(400.0);
    let at = s.time();
    s.screen.back(&mut s.tree, at);
    s.screen.back(&mut s.tree, at);
    s.step(at + 4.0);
    assert_eq!(sound(&s), 1, "{:?}", s.events.iter().map(|(_, e)| e).collect::<Vec<_>>());
    let order: Vec<bool> = s.events.iter().filter_map(|(_, e)| match e { PlayerLoaderEvent::Sound(_) => Some(true), PlayerLoaderEvent::Back => Some(false), _ => None }).collect();
    assert_eq!(order, vec![true, false], "the sound comes first, then the exit");

    let Some(mut s) = quick(LoaderConfig::default(), 0.0) else { return };
    s.run(400.0);
    let at = s.time();
    s.screen.exit(&mut s.tree, at);
    s.step(at + 4.0);
    assert_eq!(sound(&s), 0);
}
