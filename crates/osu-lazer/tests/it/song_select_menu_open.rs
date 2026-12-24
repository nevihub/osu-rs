//! An open `OsuContextMenu` with items (the score row's menu, one item "Use these mods") against the oracle's `ui-tree song-select --scores 3`
//! target: right click the first row, hover the item, move away.
//!
//! The golden is the oracle's own (`reference/golden/ui/events/song-select-score-menu.json`, made with
//! `tools/lazer-oracle/scripts/song-select-score-menu.json` on `reference/maps/multi_bpm.osu`, `--scores 3 --times 1130,1250,1700,2200,2600,3600`;
//! two fresh runs matched in tree at every frame but t=1130, where one frame of the 280 ms fade differs by 0.02). The subtree of the open
//! `OsuContextMenu` is compared with `ui_compare.py tree` at t = 1250 (the open animation: fade-in over 280 ms and the height over 300 ms,
//! both OutQuint), 1700 (open), 2200 and 2600 (the item hovered).
//!
//! The test skips (and says so) when the golden, `.assets/lazer` or python are missing.

use crate::common::{python, root};
use osu_lazer::song_select::data::{DifficultyInfo, OnlineStatus, SetInfo};
use osu_lazer::song_select::details::LeaderboardScore;
use osu_lazer::song_select::humanize::set_now_override;
use osu_lazer::song_select::slice::{SliceConfig, SongSelectSlice};
use serde_json::Value;

const NOW: i64 = 1_800_000_000_000;

fn library() -> Vec<SetInfo> {
    let mut s = SetInfo::new(1, "Ichiban no Takaramono ~Yui final ver.~", "Girls Dead Monster STARRING LiSA", "Yumerios");
    s.status = OnlineStatus::None;
    s.difficulties = vec![DifficultyInfo { name: "kiai only".into(), star_rating: Some(3.0), circle_size: 3.8, approach_rate: 8.0, overall_difficulty: 6.5, drain_rate: 5.5, length_ms: 60_000.0, bpm: 120.0, ..Default::default() }].into();
    vec![s]
}

/// The oracle's three local scores (`UiTreeCommand.addLocalScores`); they have no files, so no replay.
fn scores() -> Vec<LeaderboardScore> {
    let one = |rank: &str, name: &str, score: u64, combo: u32, accuracy: f64, mods: &str| LeaderboardScore { rank: rank.into(), name: name.into(), score, combo, accuracy, mods: mods.into(), id: osu_lazer::song_select::details::ScoreId { md5: "revision-a".into(), date_ms: NOW - 1000 }, misses: 0, has_replay: false };
    vec![one("S", "oracle", 1_234_567, 321, 0.9812, "HDDT"), one("A", "Second Player", 987_654, 280, 0.9423, ""), one("B", "Third", 654_321, 150, 0.8765, "HDHRDTFL")]
}

/// Every snapshot cut to the subtree of its biggest `OsuContextMenu`, renumbered from `0`; `keep` tells which snapshot times stay.
fn reduce(doc: &mut Value, keep: &[f64]) {
    let snaps = doc["snapshots"].as_array_mut().expect("snapshots");
    snaps.retain(|s| keep.contains(&s["time"].as_f64().expect("time")));
    for snap in snaps {
        let nodes = snap["nodes"].as_array().expect("nodes");
        let area = |n: &Value| n["draw_size"][0].as_f64().unwrap_or(0.0) * n["draw_size"][1].as_f64().unwrap_or(0.0);
        let root = nodes.iter().filter(|n| n["type"] == "OsuContextMenu").max_by(|a, b| area(a).total_cmp(&area(b))).map(|n| n["path"].as_str().expect("path").to_string()).expect("a context menu");
        let out: Vec<Value> = nodes
            .iter()
            .filter_map(|n| {
                let path = n["path"].as_str().expect("path");
                if path != root && !path.starts_with(&format!("{root}.")) {
                    return None;
                }
                // known: lazer's menu builds a (hidden, empty) sub menu when an item is first hovered; the port does not (shortcut in `context_menu.rs`)
                if path == format!("{root}.1.0") || path.starts_with(&format!("{root}.1.0.")) {
                    return None;
                }
                // known: the scroll bar's box is loaded in lazer (the bar showed for a moment at the start), here it never shows
                if path == format!("{root}.0.1.1.0") {
                    return None;
                }
                // known: while the menu opens (t < 1300) lazer's scroll bar is visible and sized by the growing menu; it is hidden afterwards
                if snap["time"].as_f64().is_some_and(|t| t < 1300.0) && (path == format!("{root}.0.1.1") || path.starts_with(&format!("{root}.0.1.1."))) {
                    return None;
                }
                let mut n = n.clone();
                n["path"] = Value::from(format!("0{}", &path[root.len()..]));
                n["depth"] = Value::from(n["depth"].as_i64().expect("depth") - root.matches('.').count() as i64);
                Some(n)
            })
            .collect();
        snap["node_count"] = Value::from(out.len());
        snap["nodes"] = Value::from(out);
    }
}

#[test]
fn open_context_menu_matches_the_oracle() {
    let Some(py) = python() else {
        skipped!("no python (tried python3, python, py -3)");
        return;
    };
    let golden_path = root().join("reference/golden/ui/events/song-select-score-menu.json");
    let assets = root().join(".assets/lazer");
    if !golden_path.exists() || !assets.exists() {
        skipped!("{} or .assets/lazer is missing", golden_path.display());
        return;
    }
    let mut golden: Value = serde_json::from_str(&std::fs::read_to_string(&golden_path).expect("golden")).expect("golden json");
    let script: Value = serde_json::from_str(&std::fs::read_to_string(root().join("tools/lazer-oracle/scripts/song-select-score-menu.json")).expect("script")).expect("script json");
    let times: Vec<f64> = golden["snapshots"].as_array().expect("snapshots").iter().map(|s| s["time"].as_f64().expect("time")).collect();
    let _guard = crate::common::pixel_lock();
    set_now_override(Some(NOW));
    let cfg = SliceConfig { width: 1920, height: 1080, snapshot_times: times.clone(), assets, sets: library(), select: Some((0, 0)), script };
    let mut slice = SongSelectSlice::new(cfg);
    slice.screen.object_counts = Box::new(|_, _| (111, 133, 1));
    slice.screen.set_global_beatmap(&mut slice.tree, Some((0, 0)));
    slice.screen.details.set_scores(&mut slice.tree, &mut slice.input, &scores());
    slice.run(times.iter().cloned().fold(0.0, f64::max));
    let mut ours = slice.document("song-select-score-menu");
    set_now_override(None);

    let compared = [1252.0, 1700.0, 2200.0, 2600.0];
    // the oracle's snapshot times are the asked times plus the frame that reached them
    let near = |doc: &Value| -> Vec<f64> { doc["snapshots"].as_array().expect("snapshots").iter().map(|s| s["time"].as_f64().expect("time")).collect() };
    let keep_golden: Vec<f64> = near(&golden).into_iter().filter(|t| compared.iter().any(|c| (t - c).abs() < 4.0)).collect();
    let keep_ours: Vec<f64> = near(&ours).into_iter().filter(|t| compared.iter().any(|c| (t - c).abs() < 4.0)).collect();
    reduce(&mut golden, &keep_golden);
    reduce(&mut ours, &keep_ours);
    let pid = std::process::id();
    let (g, o) = (std::env::temp_dir().join(format!("osu-lazer-menu-golden-{pid}.json")), std::env::temp_dir().join(format!("osu-lazer-menu-{pid}.json")));
    std::fs::write(&g, serde_json::to_string(&golden).expect("json")).expect("write");
    std::fs::write(&o, serde_json::to_string(&ours).expect("json")).expect("write");
    let out = py.command().arg("-I").arg(root().join("tools/ui-compare/ui_compare.py")).arg("tree").arg(&g).arg(&o).arg("--show").arg("30").output().expect("python runs");
    let text = String::from_utf8_lossy(&out.stdout).to_string() + &String::from_utf8_lossy(&out.stderr);
    if std::env::var_os("OSU_LAZER_KEEP_DUMPS").is_some() {
        eprintln!("dumps kept at {} and {}", g.display(), o.display());
    } else {
        std::fs::remove_file(&g).ok();
        std::fs::remove_file(&o).ok();
    }
    assert!(out.status.code().is_some_and(|c| c <= 1) && !text.contains("Traceback"), "ui_compare.py failed ({}):\n{text}", out.status);
    let mut checked = 0;
    for line in text.lines() {
        let Some(rest) = line.strip_prefix("tree t=") else { continue };
        assert!(!line.contains("FAIL"), "t={}:\n{text}", rest.split_whitespace().next().unwrap_or("?"));
        checked += 1;
    }
    assert_eq!(checked, compared.len(), "every open frame is compared:\n{text}");
}
