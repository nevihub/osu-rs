//! "Adjust beatmap offset automatically" against lazer's own answer: the oracle command
//! `auto-offset` (`tools/lazer-oracle/AutoOffsetCommand.cs`, golden
//! `reference/golden/auto-offset/auto-offset.json`, two identical fresh runs) feeds fixed hit
//! events to lazers `BeatmapOffsetControl` maths (median hit error, unstable rate,
//! `computeSuggestedOffset`, the `Current` bindable's range and precision) and writes the
//! suggested and applied offset of each case.
//!
//! Ours: the same hit events (built here exactly as the oracle builds them) go through
//! `ReferenceScore::from_events_with_id` and `OffsetControl::set_reference_score` on a loader
//! slice built with the case's offset in force and the case's setting. Compared exactly, no
//! tolerance: median, unstable rate, timed-event count, the raw suggested offset, the applied
//! offset the control ends at, and whether it changed; for the repeat case, a second loader
//! sharing the applied-score set ignores the same score (`lastAppliedScore`).
//!
//! lazer: osu.Game/Screens/Play/PlayerSettings/BeatmapOffsetControl.cs
//! BeatmapOffsetControl.scoreChanged / applySuggestedOffset / computeSuggestedOffset

use osu_judge::HitResult;
use osu_lazer::player_loader::settings::{compute_suggested_offset, ReferenceScore};
use osu_lazer::player_loader::slice::{PlayerLoaderSlice, SliceConfig};
use osu_lazer::player_loader::{LoaderConfig, LoaderSettings};
use super::player_loader_slice::linear;
use crate::common::{golden_json, root};
use serde_json::Value;
use std::cell::RefCell;
use std::collections::HashSet;
use std::rc::Rc;

fn result_for(offset: f64) -> HitResult {
    if offset.abs() < 25.0 {
        HitResult::Great
    } else if offset.abs() < 50.0 {
        HitResult::Ok
    } else {
        HitResult::Meh
    }
}

/// The oracle's `tight` events: `mean + ((k % 5) - 2)`, gameplay rate 1.
fn tight(mean: f64, count: usize, windows: bool) -> Vec<osu_lazer::results::data::HitEvent> {
    (0..count)
        .map(|k| {
            let offset = mean + ((k % 5) as f64 - 2.0);
            osu_lazer::results::data::HitEvent { time_offset: offset, result: result_for(offset), timed: true, windows, gameplay_rate: 1.0, position: None, object_end: osu_core::Vec2::ZERO, last_object_end: None }
        })
        .collect()
}

/// The oracle's `spread` events: offsets -50..=0, all Great.
fn spread() -> Vec<osu_lazer::results::data::HitEvent> {
    (-50..=0)
        .map(|t| osu_lazer::results::data::HitEvent { time_offset: t as f64, result: HitResult::Great, timed: true, windows: true, gameplay_rate: 1.0, position: None, object_end: osu_core::Vec2::ZERO, last_object_end: None })
        .collect()
}

fn events_of(name: &str) -> Vec<osu_lazer::results::data::HitEvent> {
    match name {
        "tight-negative" => tight(-4.5, 200, true),
        "tight-late-nonzero" => tight(18.0, 200, true),
        "high-ur-spread" => spread(),
        "auto-off" => tight(-12.0, 200, true),
        "too-few" => tight(10.0, 49, true),
        "untimed" => tight(30.0, 60, false),
        "clamp-low" => tight(80.0, 200, true),
        "already-applied" => tight(-9.0, 200, true),
        other => panic!("case {other} has no events here"),
    }
}

fn slice_with_settings(settings: LoaderSettings) -> Option<PlayerLoaderSlice> {
    let assets = root().join(".assets/lazer");
    let map = linear();
    if !assets.join("Fonts.Torus.Torus-Regular.bin").exists() || !map.exists() {
        skipped!(".assets/lazer has no fonts, or the map is missing");
        return None;
    }
    Some(PlayerLoaderSlice::new(SliceConfig { width: 1920, height: 1080, snapshot_times: vec![], assets, map, player_load_ms: 1.0e6, config: LoaderConfig::default(), settings }))
}

fn num(case: &Value, key: &str) -> Option<f64> {
    case.get(key).and_then(Value::as_f64)
}

#[test]
fn automatic_beatmap_offset_matches_the_oracle() {
    let Some(g) = golden_json(&root().join("reference/golden/auto-offset/auto-offset.json")) else { return };
    let cases = g["cases"].as_array().expect("cases");
    assert_eq!(cases.len(), 8, "the golden holds every case");

    for (i, case) in cases.iter().enumerate() {
        let name = case["name"].as_str().expect("name");
        let events = events_of(name);
        assert_eq!(events.len(), case["events"].as_u64().expect("events") as usize, "{name}: fed events");

        let current = num(case, "current_ms").expect("current");
        let auto = case["auto_adjust"].as_bool().expect("auto_adjust");
        // a nonzero score id, unique per case (the play's identity, as the app supplies its date)
        let id = 7919 + i as u64;
        let applied = Rc::new(RefCell::new(HashSet::new()));
        let settings = LoaderSettings { offset: current, auto_adjust_offset: auto, applied_offset_scores: applied.clone(), ..Default::default() };
        let Some(mut s) = slice_with_settings(settings) else { return };

        let score = ReferenceScore::from_events_with_id(&events, id);
        // median, unstable rate and the timed count are lazers, compared exactly
        match (&score, case["median_ms"].as_f64(), case["unstable_rate"].as_f64()) {
            (Some(score), Some(median), Some(ur)) => {
                assert_eq!(score.median_hit_error, median, "{name}: median hit error");
                assert_eq!(score.unstable_rate, ur, "{name}: unstable rate");
                assert_eq!(score.timed_hit_events, case["timed_events"].as_u64().expect("timed") as usize, "{name}: timed events");
                // the raw suggested offset, from the same median, unstable rate and offset in force
                if let Some(want) = num(case, "suggested_ms") {
                    assert_eq!(compute_suggested_offset(median, ur, current), want, "{name}: suggested offset");
                } else {
                    // the gate (50 timed events) fails: nothing is suggested; the score itself
                    // still carries its median and unstable rate (lazer's numbers above)
                    assert!(score.timed_hit_events < 50, "{name}: no suggestion with {} timed events", score.timed_hit_events);
                }
            }
            (None, None, None) => assert_eq!(case["timed_events"].as_u64().expect("timed"), 0, "{name}: timed events"),
            _ => panic!("{name}: score presence disagrees with the golden (median {:?}, ur {:?})", case["median_ms"], case["unstable_rate"]),
        }

        s.screen.set_reference_score(&mut s.tree, &mut s.input, score.clone());
        let got_applied = s.screen.groups.offset.current.get();
        let want_applied = num(case, "applied_ms").expect("applied");
        assert_eq!(got_applied, want_applied, "{name}: applied offset");
        let changed = (got_applied - current).abs() > 0.05;
        assert_eq!(changed, case["changed"].as_bool().expect("changed"), "{name}: changed");

        if let Some(after) = num(case, "applied_after_repeat_ms") {
            // a later loader for the same play: the score was applied, so it is ignored even
            // though the player moved the offset by hand since (lazer's lastAppliedScore)
            let settings = LoaderSettings { offset: after, auto_adjust_offset: auto, applied_offset_scores: applied.clone(), ..Default::default() };
            let Some(mut s2) = slice_with_settings(settings) else { return };
            s2.screen.set_reference_score(&mut s2.tree, &mut s2.input, score);
            assert_eq!(s2.screen.groups.offset.current.get(), after, "{name}: applied again on a later loader");
        }
    }
}
