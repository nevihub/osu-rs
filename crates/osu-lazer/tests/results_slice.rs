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
use std::path::PathBuf;

fn root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn slice(player: bool, with_events: bool, script: serde_json::Value, times: Vec<f64>) -> Option<ResultsSlice> {
    let assets = root().join(".assets/lazer");
    if !assets.join("Fonts.Torus.Torus-Regular.bin").exists() {
        eprintln!("SKIPPED: .assets/lazer has no fonts");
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
            score.hit_events.push(HitEvent { time_offset: offset, result, timed: true, gameplay_rate: 1.0 });
        }
        score.hit_events.push(HitEvent { time_offset: 0.0, result: HitResult::Miss, timed: true, gameplay_rate: 1.0 });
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
    // the two items of the osu! ruleset with the oracle's score: the breakdown and the distribution
    assert_eq!(count_type(&s, "StatisticItemContainer"), 2);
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
