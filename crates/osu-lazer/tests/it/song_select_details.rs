//! The details area's Details tab (lazer's `BeatmapMetadataWedge`, ported on `osu-ui`) against the oracle's `ui-tree song-select` target: click the
//! Details tab (the metadata wedge replaces the leaderboard wedge), click the Ranking tab again.
//!
//! The golden is the oracle's own (`reference/golden/ui/events/song-select-details.json`, made with `tools/lazer-oracle/scripts/song-select-details.json`
//! on `reference/maps/multi_bpm.osu`: `ui-tree song-select --map reference/maps/multi_bpm.osu --script ... --times 0,900,1500,2500,3100,4200`;
//! two fresh runs were identical, trees and trace). The `BeatmapDetailsArea` subtree is compared with `ui_compare.py tree` at the three frames where
//! the Details tab shows (t = 1500, 2500, 3100). The frames of the Ranking tab (t = 0, 900, 4200) are not compared as trees: the leaderboard
//! wedge's own differences (the hidden loading layer, the dropdown menus) are listed with its shortcuts in `details.rs`; the test checks which
//! wedge is in the tree instead.
//!
//! The hidden online wedges of the metadata wedge (`ratingsWedge`, `failRetryWedge`: no online beatmap, `Alpha 0`) are built as shells, so the
//! nodes under their `WedgeBackground` are cut from the golden (see the shortcut in `details_metadata.rs`).
//!
//! The test skips (and says so) when the golden, `.assets/lazer` or python are missing.

use crate::common::{python, root};
use osu_lazer::song_select::data::{DifficultyInfo, OnlineStatus, SetInfo};
use osu_lazer::song_select::slice::{SliceConfig, SongSelectSlice};
use serde_json::Value;
use std::path::Path;
use std::process::Command;

/// Nodes the golden has under the header's dropdown menus (re-rooted paths) that the port does not build yet.
const KNOWN_DROPDOWN_BOXES: [&str; 2] = ["0.1.0.0.1.1.0.0.2.0.1.1.0.0", "0.1.0.0.1.2.0.0.2.0.1.1.0.0"];

/// `reference/maps/multi_bpm.osu`'s metadata as the library lists it.
fn library() -> Vec<SetInfo> {
    let mut s = SetInfo::new(1, "Ichiban no Takaramono ~Yui final ver.~", "Girls Dead Monster STARRING LiSA", "Yumerios");
    s.status = OnlineStatus::None;
    s.source = "Angel Beats!".into();
    s.tags = "Anime pop jpop j-pop ballad My Most Precious Treasure Ending full ver ed version episode ep 10 Japanese Female vocalist sad love song".into();
    s.difficulties = vec![DifficultyInfo { name: "kiai only".into(), star_rating: 3.0, circle_size: 3.8, approach_rate: 8.0, overall_difficulty: 6.5, drain_rate: 5.5, length_ms: 60_000.0, bpm: 120.0, ..Default::default() }];
    vec![s]
}

/// Every snapshot cut to the subtree of its first `BeatmapDetailsArea`, renumbered from `0`; `keep` tells which snapshot times stay. The nodes under the
/// two hidden wedges' backgrounds are dropped (`.0.1` below their wrapper).
fn reduce(doc: &mut Value, keep: &[f64]) {
    let snaps = doc["snapshots"].as_array_mut().expect("snapshots");
    snaps.retain(|s| keep.contains(&s["time"].as_f64().expect("time")));
    for snap in snaps {
        let nodes = snap["nodes"].as_array().expect("nodes");
        let Some(root) = nodes.iter().find(|n| n["type"] == "BeatmapDetailsArea").map(|n| n["path"].as_str().expect("path").to_string()) else { panic!("no details area") };
        let wedge = nodes.iter().find(|n| n["type"] == "BeatmapMetadataWedge").map(|n| n["path"].as_str().expect("path").to_string());
        let cut: Vec<String> = wedge.iter().flat_map(|w| [format!("{w}.0.1.0.1"), format!("{w}.0.2.0.1")]).collect();
        let out: Vec<Value> = nodes
            .iter()
            .filter_map(|n| {
                let path = n["path"].as_str().expect("path");
                if path != root && !path.starts_with(&format!("{root}.")) {
                    return None;
                }
                if cut.iter().any(|c| path == c || path.starts_with(&format!("{c}."))) {
                    return None;
                }
                let new_path = format!("0{}", &path[root.len()..]);
                // known: the header's two dropdown menus (Sort and Scope) lack the highlight box of their items' content in the unopened state; the
                // shortcut is the one in `filter_control.rs` (`sheared_dropdown`, the layout the hidden menu never runs)
                if KNOWN_DROPDOWN_BOXES.contains(&new_path.as_str()) {
                    return None;
                }
                let mut n = n.clone();
                n["path"] = Value::from(new_path);
                n["depth"] = Value::from(n["depth"].as_i64().expect("depth") - root.matches('.').count() as i64);
                Some(n)
            })
            .collect();
        snap["node_count"] = Value::from(out.len());
        snap["nodes"] = Value::from(out);
    }
}

fn has(doc: &Value, time: f64, ty: &str) -> bool {
    doc["snapshots"].as_array().expect("snapshots").iter().find(|s| s["time"].as_f64() == Some(time)).is_some_and(|s| s["nodes"].as_array().expect("nodes").iter().any(|n| n["type"] == ty))
}

#[test]
fn details_tab_matches_the_oracle() {
    let Some(py) = python() else {
        skipped!("python is missing");
        return;
    };
    let golden_path = root().join("reference/golden/ui/events/song-select-details.json");
    let assets = root().join(".assets/lazer");
    if !golden_path.exists() || !assets.exists() {
        skipped!("{} or .assets/lazer is missing", golden_path.display());
        return;
    }
    let mut golden: Value = serde_json::from_str(&std::fs::read_to_string(&golden_path).expect("golden")).expect("golden json");
    let script: Value = serde_json::from_str(&std::fs::read_to_string(root().join("tools/lazer-oracle/scripts/song-select-details.json")).expect("script")).expect("script json");
    let times: Vec<f64> = golden["snapshots"].as_array().expect("snapshots").iter().map(|s| s["time"].as_f64().expect("time")).collect();
    let _guard = crate::common::pixel_lock();
    let cfg = SliceConfig { width: 1920, height: 1080, snapshot_times: times.clone(), assets, sets: library(), select: Some((0, 0)), script };
    let mut slice = SongSelectSlice::new(cfg);
    // the oracle's selected map: multi_bpm.osu
    slice.screen.object_counts = Box::new(|_, _| (111, 133, 1));
    slice.screen.set_global_beatmap(&mut slice.tree, Some((0, 0)));
    slice.run(times.iter().cloned().fold(0.0, f64::max));
    let mut ours = slice.document("song-select-details");

    // which wedge is in the tree: Ranking at the start, Details after the click, Ranking after the second click
    for (t, details) in [(900.0, false), (1500.0, true), (2500.0, true), (3100.0, true), (4200.0, false)] {
        for (name, doc) in [("oracle", &golden), ("ours", &ours)] {
            assert_eq!(has(doc, t, "BeatmapMetadataWedge"), details, "{name} t={t}: metadata wedge");
            assert_eq!(has(doc, t, "BeatmapLeaderboardWedge"), !details, "{name} t={t}: leaderboard wedge");
        }
    }

    let compared = [1500.0, 2500.0, 3100.0];
    reduce(&mut golden, &compared);
    reduce(&mut ours, &compared);
    let pid = std::process::id();
    let (g, o) = (std::env::temp_dir().join(format!("osu-lazer-details-golden-{pid}.json")), std::env::temp_dir().join(format!("osu-lazer-details-{pid}.json")));
    std::fs::write(&g, serde_json::to_string(&golden).expect("json")).expect("write");
    std::fs::write(&o, serde_json::to_string(&ours).expect("json")).expect("write");
    let out = Command::new(py).arg("-I").arg(root().join("tools/ui-compare/ui_compare.py")).arg("tree").arg(&g).arg(&o).output().expect("python runs");
    let text = String::from_utf8_lossy(&out.stdout).to_string() + &String::from_utf8_lossy(&out.stderr);
    if std::env::var_os("OSU_LAZER_KEEP_DUMPS").is_some() {
        eprintln!("dumps kept at {} and {}", g.display(), o.display());
    } else {
        cleanup(&g, &o);
    }
    assert!(out.status.code().is_some_and(|c| c <= 1) && !text.contains("Traceback"), "ui_compare.py failed ({}):\n{text}", out.status);
    let mut checked = 0;
    for line in text.lines() {
        let Some(rest) = line.strip_prefix("tree t=") else { continue };
        assert!(!line.contains("FAIL"), "t={}:\n{text}", rest.split_whitespace().next().unwrap_or("?"));
        checked += 1;
    }
    assert_eq!(checked, compared.len(), "every Details frame is compared:\n{text}");
}

fn cleanup(a: &Path, b: &Path) {
    std::fs::remove_file(a).ok();
    std::fs::remove_file(b).ok();
}
