//! The Ranking tab's score rows (`BeatmapLeaderboardScore`: mod icons, humanised date, hover highlight) against the oracle's
//! `ui-tree song-select --scores 3` target with the hover script `tools/lazer-oracle/scripts/song-select-scores.json`.
//!
//! The golden is the oracle's own (`reference/golden/ui/events/song-select-scores.json`, `--map reference/maps/multi_bpm.osu --scores 3 --times
//! 1700,2200,2800,3600`; two fresh runs had identical trees, 1/4096 geometry noise; the trace differs only in the wall-time arrival of the
//! async row loads). The rows are not compared node for node: the avatars, flags and the cover of lazer's row are not built (see the
//! shortcut in `details.rs`). Compared per row and frame: the texts (the date, the name, the statistics, the score, the rank letter, the mod
//! acronyms) and the colour of the row's background box, which the pointer lightens by 1.2 over 200 ms.
//!
//! The test skips (and says so) when the golden or `.assets/lazer` is missing.

use crate::common::root;
use osu_lazer::song_select::data::{DifficultyInfo, OnlineStatus, SetInfo};
use osu_lazer::song_select::details::LeaderboardScore;
use osu_lazer::song_select::humanize::set_now_override;
use osu_lazer::song_select::slice::{SliceConfig, SongSelectSlice};
use serde_json::Value;
use std::collections::BTreeSet;

const NOW: i64 = 1_800_000_000_000;

fn library() -> Vec<SetInfo> {
    let mut s = SetInfo::new(1, "Ichiban no Takaramono ~Yui final ver.~", "Girls Dead Monster STARRING LiSA", "Yumerios");
    s.status = OnlineStatus::None;
    s.difficulties = vec![DifficultyInfo { name: "kiai only".into(), star_rating: 3.0, circle_size: 3.8, approach_rate: 8.0, overall_difficulty: 6.5, drain_rate: 5.5, length_ms: 60_000.0, bpm: 120.0, ..Default::default() }];
    vec![s]
}

/// The three scores the oracle writes into its scratch realm (`UiTreeCommand.addLocalScores`).
fn scores() -> Vec<LeaderboardScore> {
    let day = 86_400_000.0;
    let one = |rank: &str, name: &str, score: u64, combo: u32, accuracy: f64, mods: &str, age_ms: f64| LeaderboardScore {
        rank: rank.into(),
        name: name.into(),
        score,
        combo,
        accuracy,
        mods: mods.into(),
        date_ms: NOW - age_ms as i64,
        misses: 0,
        has_replay: false,
    };
    vec![
        one("S", "oracle", 1_234_567, 321, 0.9812, "HDDT", 3.5 * day),
        one("A", "Second Player", 987_654, 280, 0.9423, "", 2.5 * 3_600_000.0),
        one("B", "Third", 654_321, 150, 0.8765, "HDHRDTFL", 200.0 * day),
    ]
}

/// The non-empty texts under each `BeatmapLeaderboardScore` and the colour of the row's first box, per row.
fn rows(doc: &Value, time: f64) -> Vec<(BTreeSet<String>, [f64; 4])> {
    let snap = doc["snapshots"].as_array().expect("snapshots").iter().find(|s| s["time"].as_f64() == Some(time)).unwrap_or_else(|| panic!("no snapshot at {time}"));
    let nodes = snap["nodes"].as_array().expect("nodes");
    let mut out = Vec::new();
    for row in nodes.iter().filter(|n| n["type"] == "BeatmapLeaderboardScore") {
        let path = row["path"].as_str().expect("path");
        let prefix = format!("{path}.");
        let under = || nodes.iter().filter(|n| n["path"].as_str().is_some_and(|p| p.starts_with(&prefix)));
        let texts = under().filter_map(|n| n["text"].as_str()).filter(|t| !t.is_empty()).map(str::to_string).collect();
        let b = under().find(|n| n["type"] == "Box").expect("a box")["draw_colour"].as_array().expect("draw_colour").iter().map(|v| v.as_f64().expect("number")).collect::<Vec<_>>();
        out.push((texts, [b[0], b[1], b[2], b[3]]));
    }
    out
}

#[test]
fn score_rows_match_the_oracle() {
    let golden_path = root().join("reference/golden/ui/events/song-select-scores.json");
    let assets = root().join(".assets/lazer");
    if !golden_path.exists() || !assets.exists() {
        skipped!("{} or .assets/lazer is missing", golden_path.display());
        return;
    }
    let golden: Value = serde_json::from_str(&std::fs::read_to_string(&golden_path).expect("golden")).expect("golden json");
    let script: Value = serde_json::from_str(&std::fs::read_to_string(root().join("tools/lazer-oracle/scripts/song-select-scores.json")).expect("script")).expect("script json");
    let times: Vec<f64> = golden["snapshots"].as_array().expect("snapshots").iter().map(|s| s["time"].as_f64().expect("time")).collect();
    let _guard = crate::common::pixel_lock();
    set_now_override(Some(NOW));
    let cfg = SliceConfig { width: 1920, height: 1080, snapshot_times: times.clone(), assets, sets: library(), select: Some((0, 0)), script };
    let mut slice = SongSelectSlice::new(cfg);
    slice.screen.object_counts = Box::new(|_, _| (111, 133, 1));
    slice.screen.set_global_beatmap(&mut slice.tree, Some((0, 0)));
    slice.screen.details.set_scores(&mut slice.tree, &mut slice.input, &scores());
    slice.run(times.iter().cloned().fold(0.0, f64::max));
    let ours = slice.document("song-select-scores");
    set_now_override(None);
    if std::env::var_os("OSU_LAZER_KEEP_DUMPS").is_some() {
        let path = std::env::temp_dir().join(format!("osu-lazer-score-rows-{}.json", std::process::id()));
        std::fs::write(&path, serde_json::to_string(&ours).expect("json")).expect("write");
        eprintln!("our dump kept at {}", path.display());
    }

    // which row the pointer is on: the first at 1700 and 2200, the second at 2800 and 3600
    for (t, hovered) in [(1700.0, 0), (2200.0, 0), (2800.0, 1), (3600.0, 1)] {
        let (g, o) = (rows(&golden, t), rows(&ours, t));
        assert_eq!(g.len(), 3, "oracle t={t}: rows");
        assert_eq!(o.len(), g.len(), "t={t}: row count");
        for (i, ((gt, gc), (ot, oc))) in g.iter().zip(&o).enumerate() {
            // the oracle's texts that the port builds: its avatar, flag and overlay texts are the "#n" rank label twice
            let missing: Vec<&String> = gt.difference(ot).collect();
            assert!(missing.is_empty(), "t={t} row {i}: texts the oracle has and the port lacks: {missing:?}\n oracle {gt:?}\n ours   {ot:?}");
            let extra: Vec<&String> = ot.difference(gt).collect();
            assert!(extra.is_empty(), "t={t} row {i}: texts only the port has: {extra:?}");
            for k in 0..4 {
                assert!((gc[k] - oc[k]).abs() < 0.006, "t={t} row {i} (hovered {hovered}): background colour oracle {gc:?} ours {oc:?}");
            }
        }
    }
}
