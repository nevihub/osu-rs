//! The results screen (`osu_lazer::results`) run headless: the statistics panel with hit events, the key actions, and the retry flow.
//!
//! The layout compare against the oracle's `ui-tree results` dumps is run with `tools/ui-compare/ui_compare.py` (see
//! `examples/results_check.rs`). These tests skip (and say so) when `.assets/lazer` has no fonts.

use osu_judge::HitResult;
use osu_lazer::results::data::HitEvent;
use osu_lazer::results::events::ResultsEvent;
use osu_lazer::results::screen::ScreenConfig;
use osu_lazer::results::slice::{oracle_score, ResultsSlice, SliceConfig};
use osu_lazer::results::Config;
use crate::common::{python, root};

fn slice(player: bool, with_events: bool, script: serde_json::Value, times: Vec<f64>) -> Option<ResultsSlice> {
    let assets = root().join(".assets/lazer");
    if !assets.join("Fonts.Torus.Torus-Regular.bin").exists() {
        skipped!(".assets/lazer has no fonts");
        return None;
    }
    let mut score = oracle_score();
    if with_events {
        // a deterministic spread of offsets: mostly Great near zero, some Ok / Meh, a miss
        for i in 0..200u32 {
            let offset = ((i * 37) % 61) as f64 - 30.0 + if i % 17 == 0 { 40.0 } else { 0.0 };
            let result = match offset.abs() {
                o if o < 25.0 => HitResult::Great,
                o if o < 50.0 => HitResult::Ok,
                _ => HitResult::Meh,
            };
            score.hit_events.push(HitEvent { time_offset: offset, result, timed: true, windows: true, gameplay_rate: 1.0, position: None, object_end: osu_core::Vec2::ZERO, last_object_end: None });
        }
        score.hit_events.push(HitEvent { time_offset: 0.0, result: HitResult::Miss, timed: true, windows: true, gameplay_rate: 1.0, position: None, object_end: osu_core::Vec2::ZERO, last_object_end: None });
    }
    Some(ResultsSlice::new(SliceConfig {
        width: 1920,
        height: 1080,
        snapshot_times: times,
        assets,
        script,
        score,
        screen: ScreenConfig { has_player: player, allow_retry: player, ..ScreenConfig::default() },
        config: Config { prefer_unicode: false, prefer_24_hour: true },
    }))
}

fn count_type(slice: &ResultsSlice, name: &str) -> usize {
    slice
        .dump()
        .iter()
        .filter(|l| serde_json::from_str::<serde_json::Value>(l).map(|v| v["type"] == name).unwrap_or(false))
        .count()
}

#[test]
fn statistics_panel_builds_the_timing_distribution() {
    let script = serde_json::json!({ "events": [{ "t": 500, "type": "key", "key": "Enter" }] });
    let Some(mut s) = slice(false, true, script, vec![]) else { return };
    s.run(3000.0);
    assert!(s.events.iter().any(|(_, e)| *e == ResultsEvent::StatisticsToggled { shown: true }), "{:?}", s.events);
    assert_eq!(count_type(&s, "HitEventTimingDistributionGraph"), 1);
    assert_eq!(count_type(&s, "Bar"), 101);
    // the three items of the osu! ruleset with hit events: the breakdown, the distribution and the heatmap
    assert_eq!(count_type(&s, "StatisticItemContainer"), 3);
    assert_eq!(count_type(&s, "AccuracyHeatmap"), 1);
    assert_eq!(count_type(&s, "PerformanceBreakdownChart"), 1);
    assert_eq!(count_type(&s, "AverageHitError"), 1);
    assert_eq!(count_type(&s, "UnstableRate"), 1);
}

#[test]
fn statistics_without_hit_events_offer_the_replay_notice() {
    let script = serde_json::json!({ "events": [{ "t": 500, "type": "key", "key": "Enter" }] });
    let Some(mut s) = slice(false, false, script, vec![]) else { return };
    s.run(3000.0);
    assert_eq!(count_type(&s, "MessagePlaceholder"), 1);
    assert!(count_type(&s, "ReplayDownloadButton") >= 1);
    assert_eq!(count_type(&s, "HitEventTimingDistributionGraph"), 0);
    assert_eq!(count_type(&s, "StatisticItemContainer"), 1);
}

#[test]
fn back_closes_the_statistics_first_then_leaves() {
    let script = serde_json::json!({ "events": [
        { "t": 500, "type": "key", "key": "Enter" },
        { "t": 1500, "type": "key", "key": "Escape" },
        { "t": 2500, "type": "key", "key": "Escape" },
    ] });
    let Some(mut s) = slice(false, false, script, vec![]) else { return };
    s.run(3000.0);
    let kinds: Vec<&ResultsEvent> = s.events.iter().map(|(_, e)| e).filter(|e| matches!(e, ResultsEvent::StatisticsToggled { .. } | ResultsEvent::Back)).collect();
    assert_eq!(kinds, vec![&ResultsEvent::StatisticsToggled { shown: true }, &ResultsEvent::StatisticsToggled { shown: false }, &ResultsEvent::Back]);
}

#[test]
fn a_frame_of_the_idle_screen_is_stable() {
    let Some(mut s) = slice(true, false, serde_json::Value::Null, vec![]) else { return };
    s.run(3000.0);
    let nodes = s.tree.node_count();
    s.run(4000.0);
    assert_eq!(s.tree.node_count(), nodes, "an idle frame must not create nodes");
}

#[test]
fn the_chart_shows_a_row_for_every_attribute_with_a_maximum() {
    let assets = root().join(".assets/lazer");
    if !assets.join("Fonts.Torus.Torus-Regular.bin").exists() {
        skipped!(".assets/lazer has no fonts");
        return;
    }
    let mut score = oracle_score();
    score.breakdown = Some(osu_lazer::results::data::PerformanceBreakdown {
        total: 123.5,
        perfect_total: 250.4,
        // Flashlight has no maximum without the mod: no row
        attributes: vec![("Aim".into(), 50.0, 100.0), ("Speed".into(), 30.0, 120.0), ("Accuracy".into(), 20.0, 40.0), ("Flashlight Bonus".into(), 0.0, 0.0)],
    });
    let mut s = ResultsSlice::new(SliceConfig {
        width: 1920,
        height: 1080,
        snapshot_times: vec![],
        assets,
        script: serde_json::json!({ "events": [{ "t": 500, "type": "key", "key": "Enter" }] }),
        score,
        screen: ScreenConfig::default(),
        config: Config { prefer_unicode: false, prefer_24_hour: true },
    });
    s.run(3000.0);
    let texts: Vec<String> = s.dump().iter().map(|l| serde_json::from_str::<serde_json::Value>(l).unwrap()).filter(|n| n["type"] == "OsuSpriteText").filter_map(|n| n["text"].as_str().map(str::to_string)).collect();
    for want in ["Achieved PP", "124", "Maximum", "250", "Aim", "50%", "Speed", "25%", "Accuracy", "50%"] {
        assert!(texts.iter().any(|t| t == want), "{want:?} not in {texts:?}");
    }
    assert!(!texts.iter().any(|t| t == "Flashlight Bonus"), "{texts:?}");
    assert_eq!(count_type(&s, "Bar"), 3);
}

/// The accuracy heatmap and the breakdown chart against the oracle (`reference/golden/<map>.results-heatmap.json`, made by
/// `tools/lazer-oracle/scripts/make-results-heatmap-golden.py`): the same synthetic hit events over the map; every point somebody hit shows
/// with lazer's cell, alpha and colour, and the chart shows the oracle's "Achieved PP" and "Maximum".
#[test]
fn the_heatmap_and_the_chart_match_the_oracle() {
    let assets = root().join(".assets/lazer");
    if !assets.join("Fonts.Torus.Torus-Regular.bin").exists() {
        skipped!(".assets/lazer has no fonts");
        return;
    }
    for map_name in ["catmull", "repeat_sliders"] {
        let golden: serde_json::Value = serde_json::from_slice(&std::fs::read(root().join(format!("reference/golden/{map_name}.results-heatmap.json"))).unwrap()).unwrap();
        let osu = std::fs::read(root().join(format!("reference/maps/{map_name}.osu"))).unwrap();
        let mut score = oracle_score();
        score.hit_events = osu_lazer::results::slice::synthetic_hit_events(&osu);
        score.circle_size = osu_core::load_playable(&osu, &osu_core::Mods::none()).unwrap().difficulty.cs;
        let mut s = ResultsSlice::new(SliceConfig {
            width: 1920,
            height: 1080,
            snapshot_times: vec![],
            assets: assets.clone(),
            script: serde_json::json!({ "events": [{ "t": 1500, "type": "key", "key": "Enter" }] }),
            score,
            screen: ScreenConfig::default(),
            config: Config { prefer_unicode: false, prefer_24_hour: true },
        });
        s.run(5000.0);
        let nodes: Vec<serde_json::Value> = s.dump().iter().map(|l| serde_json::from_str(l).unwrap()).collect();
        let heat = nodes.iter().find(|n| n["type"] == "AccuracyHeatmap").expect("a heatmap")["path"].as_str().unwrap().to_string();
        let points: Vec<&serde_json::Value> = nodes.iter().filter(|n| n["path"].as_str().unwrap().starts_with(&format!("{heat}.")) && (n["type"] == "HitPoint" || n["type"] == "MissPoint")).collect();
        assert_eq!(points.len(), 33 * 33, "{map_name}");
        // a point nobody hit is not present (`GridPoint.IsPresent => Count > 0`): the shown points are the present ones, and the rest keep alpha 1
        let shown: Vec<(usize, &&serde_json::Value)> = points.iter().enumerate().filter(|(_, n)| n["present"].as_bool().unwrap()).collect();
        let want = golden["points"].as_array().unwrap();
        assert_eq!(shown.len(), want.len(), "{map_name}: points shown");
        for ((i, got), w) in shown.iter().zip(want) {
            assert_eq!((*i / 33, *i % 33), (w["row"].as_u64().unwrap() as usize, w["column"].as_u64().unwrap() as usize), "{map_name}: cell");
            assert_eq!(got["type"], w["type"], "{map_name}: point {i}");
            assert!((got["alpha"].as_f64().unwrap() - w["alpha"].as_f64().unwrap()).abs() < 1e-6, "{map_name}: alpha of point {i}");
            for (g, e) in got["colour"].as_array().unwrap().iter().zip(w["colour"].as_array().unwrap()) {
                assert!((g.as_f64().unwrap() - e.as_f64().unwrap()).abs() < 1e-6, "{map_name}: colour of point {i}: {:?} vs {:?}", got["colour"], w["colour"]);
            }
        }
        let chart = nodes.iter().find(|n| n["type"] == "PerformanceBreakdownChart").expect("a chart")["path"].as_str().unwrap().to_string();
        let texts: Vec<&str> = nodes.iter().filter(|n| n["path"].as_str().unwrap().starts_with(&format!("{chart}.")) && n["type"] == "OsuSpriteText").map(|n| n["text"].as_str().unwrap()).collect();
        let want: Vec<&str> = golden["chart_texts"].as_array().unwrap().iter().map(|t| t.as_str().unwrap()).collect();
        assert_eq!(texts, want, "{map_name}: the chart's texts");
    }
}

/// The results screen as after a play (`--results-flair`: a `SoloPlayer` is cached, `AllowRetry`): the accuracy circle's rolls and the
/// counters, compared with the oracle's tree (`reference/golden/results-flair/a`, 1280x720, 0 to 4500 ms, every 100 ms and every 20 ms
/// from 760 to 1000) by `tools/ui-compare/ui_compare.py tree`: text exact, geometry, alpha and colour within the tolerances. The oracle's
/// avatar (network, differs between two runs) is cut by `results_subset.py`. What still differs is listed in `flair_known`.
#[test]
fn tree_results_with_flair_matches_the_oracle() {
    let golden = root().join("reference/golden/results-flair/a/results.json");
    let assets = root().join(".assets/lazer");
    let Some(py) = python() else {
        skipped!("no python (tried python3, python, py -3)");
        return;
    };
    if !golden.exists() || !assets.join("Fonts.Torus.Torus-Regular.bin").exists() {
        skipped!("no golden or no .assets/lazer fonts");
        return;
    }
    let tmp = std::env::temp_dir().join(format!("osu-rs-results-flair-{}", std::process::id()));
    std::fs::create_dir_all(&tmp).expect("temp dir");
    let subset = tmp.join("oracle.json");
    let run = |args: &[&str]| {
        let o = py.command().arg("-I").args(args).current_dir(root()).output().expect("python runs");
        (o.status.success(), format!("{}{}", String::from_utf8_lossy(&o.stdout), String::from_utf8_lossy(&o.stderr)))
    };
    let (ok, text) = run(&["crates/osu-lazer/check/results_subset.py", golden.to_str().expect("path"), subset.to_str().expect("path")]);
    assert!(ok, "results_subset.py:\n{text}");
    let mut times: Vec<f64> = (0..46).map(|i| f64::from(i) * 100.0).collect();
    times.extend((760..1000).step_by(20).map(f64::from));
    times.sort_by(f64::total_cmp);
    times.dedup();
    let mut s = ResultsSlice::new(SliceConfig {
        width: 1280,
        height: 720,
        snapshot_times: times.clone(),
        assets,
        script: serde_json::Value::Null,
        score: oracle_score(),
        screen: ScreenConfig { has_player: true, allow_retry: true, ..ScreenConfig::default() },
        config: Config { prefer_unicode: false, prefer_24_hour: true },
    });
    s.run(4500.0);
    let ours = tmp.join("ours.json");
    s.write_document(&ours).expect("write the dump");
    let (_, text) = run(&["tools/ui-compare/ui_compare.py", "tree", subset.to_str().expect("path"), ours.to_str().expect("path"), "--show", "100000"]);
    assert!(!text.contains("Traceback"), "ui_compare.py crashed:\n{text}");
    let mut time = -1.0f64;
    let mut seen = 0;
    let mut unknown = Vec::new();
    for line in text.lines() {
        if let Some(rest) = line.strip_prefix("tree t=") {
            time = rest.split_whitespace().next().and_then(|t| t.parse().ok()).expect("time");
            seen += 1;
        } else if let Some(rest) = line.trim_start().strip_prefix('[') {
            let (category, rest) = rest.split_once("] ").expect("category");
            let (name, rest) = rest.split_once(" [p:").expect("name");
            let path = rest.split_once(']').expect("path").0;
            if !flair_known(category, name, path, time) {
                unknown.push(format!("t={time} {line}"));
            }
        }
    }
    let _ = std::fs::remove_dir_all(&tmp);
    assert_eq!(seen, times.len(), "snapshots compared:\n{text}");
    assert!(unknown.is_empty(), "{} differences that are not known (first 20):\n{}", unknown.len(), unknown.iter().take(20).cloned().collect::<Vec<_>>().join("\n"));
}

/// The differences from the oracle that remain (each is invisible or tiny):
/// * the oracle's avatar subtree (a network load whose fade differs between two oracle runs, and ours is the guest avatar);
/// * the applause sample's nodes (`0.2`): lazer adds them when `LoadComponentAsync` completes, a wall-clock moment between 2800 and 2900 ms in
///   the oracle (the node is there at 2900 ms); ours appears at the cue, the frame the 2800 ms snapshot sees (LEAD: no oracle run pins the
///   moment, and no picture depends on it);
/// * the oracle's `DrawableSample` nodes sit at the geometry of their first, unlaid-out frame until about 300 ms.
///
/// (`HotkeyRetryOverlay` and the scroll bar's handle are no longer listed: they match.)
fn flair_known(category: &str, name: &str, path: &str, time: f64) -> bool {
    path.starts_with("0.0.0.0.0.0.0.0.0.1.0.0.0.0.0.0.0.0.1.0.0.0.0")
        || (path.starts_with("0.2") && category == "structure" && time == 2800.0)
        || (name.starts_with("DrawableSample(") && category == "geometry" && time <= 300.0)
}

/// `HotkeyRetryOverlay` (`HoldToConfirmOverlay`): a play's results that allow the retry have it, its black box follows the host's progress
/// (alpha = progress), and a screen without a play or without `AllowRetry` has none. Tree shape PROVEN by the oracle compare above (path `0.1`).
#[test]
fn hotkey_retry_overlay_follows_the_progress() {
    let Some(mut s) = slice(true, false, serde_json::Value::Null, vec![]) else { return };
    assert!(s.screen.has_hotkey_retry(), "a play's results with AllowRetry have the overlay");
    s.step(0.0);
    s.screen.set_hotkey_retry_progress(&mut s.tree, 0.5);
    s.step(4.0);
    let nodes: Vec<serde_json::Value> = s.dump().iter().filter_map(|l| serde_json::from_str(l).ok()).collect();
    let overlay = nodes.iter().find(|n| n["type"] == "HotkeyRetryOverlay").expect("the overlay is in the tree")["path"].as_str().unwrap().to_string();
    let fill = nodes.iter().find(|n| n["path"] == format!("{overlay}.0")).expect("its box");
    assert!((fill["alpha"].as_f64().unwrap() - 0.5).abs() < 1e-6, "{fill}");
    let Some(plain) = slice(false, false, serde_json::Value::Null, vec![]) else { return };
    assert!(!plain.screen.has_hotkey_retry());
}

/// `PerformanceStatistic.hasUnrankedMods`: on a ranked map the pp statistic is dimmed to 0.5 by an unranked mod (RX) and stays at 1 with a
/// ranked one (HD). Oracle: `reference/golden/results-flair/m` (RX) and `h` (HD); `n` and `i` are second runs, identical but for `wall_ms`:
///
/// ```text
/// lazer-oracle ui-tree results --map reference/maps/linear.osu --size 1280x720 --step-ms 4 --results-flair --mods RX --window hidden ///   --times 4000,4500 -o reference/golden/results-flair/m/results.json
/// ```
#[test]
fn performance_statistic_is_dimmed_by_unranked_mods_only() {
    let assets = root().join(".assets/lazer");
    if !assets.join("Fonts.Torus.Torus-Regular.bin").exists() {
        skipped!(".assets/lazer has no fonts");
        return;
    }
    for (set, mods) in [("m", "RX"), ("h", "HD")] {
        let golden = root().join("reference/golden/results-flair").join(set).join("results.json");
        if !golden.exists() {
            skipped!("no golden {}", golden.display());
            return;
        }
        let golden: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(&golden).expect("golden")).expect("json");
        let last = golden["snapshots"].as_array().and_then(|s| s.last()).expect("a snapshot");
        let want = last["nodes"].as_array().expect("nodes").iter().find(|n| n["type"] == "PerformanceStatistic").expect("oracle pp statistic")["alpha"].as_f64().unwrap();
        let mut score = oracle_score();
        score.mods = vec![mods.to_string()];
        score.beatmap.grants_performance_points = true;
        let mut s = ResultsSlice::new(SliceConfig {
            width: 1280,
            height: 720,
            snapshot_times: vec![],
            assets: assets.clone(),
            script: serde_json::Value::Null,
            score,
            screen: ScreenConfig { has_player: true, allow_retry: true, ..ScreenConfig::default() },
            config: Config { prefer_unicode: false, prefer_24_hour: true },
        });
        s.run(4500.0);
        let got = s
            .dump()
            .iter()
            .map(|l| serde_json::from_str::<serde_json::Value>(l).unwrap())
            .find(|n| n["type"] == "PerformanceStatistic")
            .expect("our pp statistic")["alpha"]
            .as_f64()
            .unwrap();
        assert!((got - want).abs() < 1e-6, "{mods}: alpha {got} vs oracle {want}");
        assert_eq!(want, if mods == "RX" { 0.5 } else { 1.0 });
    }
}

/// lazer: Screens/Ranking/ReplayDownloadButton.cs `updateState` (tooltip, `Enabled`) and Graphics/UserInterface/DownloadButton.cs `updateState`
/// (`LocallyAvailable`: green, icon at -8, check mark at 13; `NotDownloaded`: grey, icon at 0, no check mark), both read in the source: the
/// oracle's results dump covers only the `NotAvailable` state the button has offline.
#[test]
fn the_replay_button_follows_the_local_replay() {
    use osu_ui::NodeId;
    fn below(tree: &osu_ui::Tree, id: NodeId, out: &mut Vec<NodeId>) {
        for &c in &tree.node(id).children {
            out.push(c);
            below(tree, c, out);
        }
    }
    let Some(mut s) = slice(false, false, serde_json::Value::Null, vec![]) else { return };
    let mut all = Vec::new();
    below(&s.tree, s.screen.node(), &mut all);
    let button = *all.iter().find(|&&n| s.tree.node(n).type_name == Some("DownloadButton")).expect("the replay button");
    let tip = |s: &ResultsSlice| format!("{:?}", s.tree.valid_tooltip_content(button));
    // what the button shows in its parts: (the icon's x, the biggest scale of a part)
    let look = |s: &ResultsSlice| {
        let mut parts = Vec::new();
        below(&s.tree, button, &mut parts);
        let x = parts.iter().map(|&p| s.tree.node(p).position.x).fold(0.0f32, f32::min);
        let scale = parts.iter().map(|&p| s.tree.node(p).scale.x).fold(0.0f32, f32::max);
        (x, scale)
    };
    // frames go on from where the last run stopped (`run` starts over at 0)
    let advance = |s: &mut ResultsSlice, ms: f64| {
        let end = s.time() + ms;
        let mut t = s.time();
        while t < end {
            t += osu_lazer::results::slice::STEP_MS;
            s.step(t);
        }
    };
    s.run(2000.0);
    assert_eq!(tip(&s), "Some(Text(\"replay unavailable\"))");
    let (x0, scale0) = look(&s);
    assert!(x0 > -8.0 && scale0 < 13.0, "{x0} {scale0}");

    s.screen.set_replay_available(&mut s.tree, true);
    advance(&mut s, 1000.0);
    assert_eq!(tip(&s), "Some(Text(\"watch replay\"))");
    assert_eq!(look(&s), (-8.0, 13.0), "the icon moved left and the check mark grew");

    s.screen.set_replay_available(&mut s.tree, false);
    advance(&mut s, 1000.0);
    assert_eq!(tip(&s), "Some(Text(\"replay unavailable\"))");
    assert_eq!(look(&s), (x0, scale0), "back to the unavailable look");
}

/// lazer: OsuScreen.OnExiting plays `UI/screen-back` when the results screen is left by Back: once, just before the exit, and not for the
/// press that only closes the statistics. STRONG: read in the source, no oracle trace of a results exit.
#[test]
fn leaving_by_back_plays_the_screen_back_sound_once() {
    let script = serde_json::json!({ "events": [
        { "t": 500, "type": "key", "key": "Enter" },
        { "t": 1500, "type": "key", "key": "Escape" },
        { "t": 2500, "type": "key", "key": "Escape" },
    ] });
    let Some(mut s) = slice(false, false, script, vec![]) else { return };
    s.run(3000.0);
    let backs: Vec<(f64, &str)> = s.events.iter().filter_map(|(t, e)| match e {
        ResultsEvent::Sound(p) if p.name == "UI/screen-back" => Some((*t, "sound")),
        ResultsEvent::Back => Some((*t, "back")),
        _ => None,
    }).collect();
    assert_eq!(backs.len(), 2, "{backs:?}");
    assert_eq!((backs[0].1, backs[1].1), ("sound", "back"));
    assert_eq!(backs[0].0, backs[1].0, "the same frame");
    assert!(backs[0].0 >= 2500.0, "the first Escape only closed the statistics");
}

/// A star rating that arrives after the panel was built (the host calculates the played score's modded rating in the background) reaches
/// the expanded panel's star display: the oracle score's `-1` shows first, then the arrived value.
#[test]
fn a_late_star_rating_reaches_the_expanded_panel() {
    // lazer: ExpandedPanelMiddleContent.load gives the icon the beatmap and the number the modded rating.
    fn icon_fill(tree: &osu_ui::Tree, id: osu_ui::NodeId) -> Option<osu_ui::NodeId> {
        let n = tree.node(id);
        if n.type_name == Some("DifficultyIcon") {
            let circle = tree.node(n.children[0]).children[0];
            return Some(tree.node(circle).children[0]);
        }
        n.children.iter().find_map(|&child| icon_fill(tree, child))
    }
    let Some(mut s) = slice(true, false, serde_json::json!({ "events": [] }), vec![]) else { return };
    s.run(1000.0);
    let fill = icon_fill(&s.tree, s.screen.node()).expect("difficulty icon");
    let base_colour = s.tree.node(fill).colour;
    let texts = |s: &ResultsSlice| -> Vec<String> {
        s.dump().iter().map(|l| serde_json::from_str::<serde_json::Value>(l).unwrap()).filter_map(|n| n["text"].as_str().map(str::to_string)).collect()
    };
    assert!(texts(&s).iter().any(|t| t == "-"), "the stored rating shows first: {:?}", texts(&s));
    let now = s.time();
    s.screen.set_stars(&mut s.tree, 9.3359, now);
    for k in 1..=10 {
        s.step(now + k as f64 * osu_lazer::results::slice::STEP_MS);
    }
    assert!(texts(&s).iter().any(|t| t == "9.33"), "the arrived rating shows: {:?}", texts(&s));
    assert_eq!(s.screen.list.panels[0].score.beatmap.stars, 9.3359);
    assert_eq!(s.tree.node(fill).colour, base_colour);
}
