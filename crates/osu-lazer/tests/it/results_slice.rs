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
use crate::common::{root};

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
            score.hit_events.push(HitEvent { time_offset: offset, result, timed: true, gameplay_rate: 1.0, position: None, object_end: osu_core::Vec2::ZERO, last_object_end: None });
        }
        score.hit_events.push(HitEvent { time_offset: 0.0, result: HitResult::Miss, timed: true, gameplay_rate: 1.0, position: None, object_end: osu_core::Vec2::ZERO, last_object_end: None });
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
        // a point nobody hit is at alpha 0 here (it is not present in lazer): the shown points are the ones with an alpha
        let shown: Vec<(usize, &&serde_json::Value)> = points.iter().enumerate().filter(|(_, n)| n["alpha"].as_f64().unwrap() > 0.0).collect();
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
