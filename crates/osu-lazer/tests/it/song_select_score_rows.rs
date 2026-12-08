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
        id: osu_lazer::song_select::details::ScoreId { md5: "revision-a".into(), date_ms: NOW - age_ms as i64 },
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

/// Runs the slice as the oracle's `song-select --scores 3` target does; `None` (and a note) when the golden or the assets are missing.
fn run() -> Option<(Value, Value)> {
    run_with(None)
}

fn run_with(map_max_combo: Option<u32>) -> Option<(Value, Value)> {
    let golden_path = root().join("reference/golden/ui/events/song-select-scores.json");
    let assets = root().join(".assets/lazer");
    if !golden_path.exists() || !assets.exists() {
        skipped!("{} or .assets/lazer is missing", golden_path.display());
        return None;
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
    slice.screen.details.map_max_combo = map_max_combo;
    slice.screen.details.set_scores(&mut slice.tree, &mut slice.input, &scores());
    slice.run(times.iter().cloned().fold(0.0, f64::max));
    let ours = slice.document("song-select-scores");
    set_now_override(None);
    if std::env::var_os("OSU_LAZER_KEEP_DUMPS").is_some() {
        let path = std::env::temp_dir().join(format!("osu-lazer-score-rows-{}.json", std::process::id()));
        std::fs::write(&path, serde_json::to_string(&ours).expect("json")).expect("write");
        eprintln!("our dump kept at {}", path.display());
    }
    Some((golden, ours))
}

/// The first row's nodes at `time`: (path under the row, node).
fn first_row(doc: &Value, time: f64) -> Vec<(String, Value)> {
    let snap = doc["snapshots"].as_array().expect("snapshots").iter().find(|s| s["time"].as_f64() == Some(time)).unwrap_or_else(|| panic!("no snapshot at {time}"));
    let nodes = snap["nodes"].as_array().expect("nodes");
    let row = nodes.iter().find(|n| n["type"] == "BeatmapLeaderboardScore").expect("a row");
    let p = row["path"].as_str().expect("path");
    nodes
        .iter()
        .filter_map(|n| {
            let q = n["path"].as_str()?;
            (q == p || q.starts_with(&format!("{p}."))).then(|| (q[p.len()..].to_string(), n.clone()))
        })
        .collect()
}

/// The first score row, node for node: the same classes in the same order (flag, team flag, date label, avatar with its hover sounds, rank
/// labels, statistics, triangles), the same fonts and texts, the same sizes (to 0.6 px) and the same shear on the texts.
#[test]
fn first_row_tree_matches_the_oracle() {
    let Some((golden, ours)) = run() else { return };
    let (g, o) = (first_row(&golden, 1700.0), first_row(&ours, 1700.0));
    assert_eq!(g.len(), o.len(), "node count: oracle {} ours {}", g.len(), o.len());
    for ((gp, gn), (op, on)) in g.iter().zip(&o) {
        assert_eq!(gp, op, "path");
        assert_eq!(gn["type"], on["type"], "{gp}: class");
        assert_eq!(gn["text"], on["text"], "{gp}: text");
        assert_eq!(gn["font"], on["font"], "{gp}: font");
        let shear = |n: &Value| n["shear"].as_array().map(|v| v.iter().map(|x| x.as_f64().expect("n")).collect::<Vec<_>>()).unwrap_or_else(|| vec![0.0, 0.0]);
        let (gsh, osh) = (shear(gn), shear(on));
        assert!(gsh.iter().zip(&osh).all(|(a, b)| (a - b).abs() < 1e-6), "{gp}: shear oracle {gsh:?} ours {osh:?}");
        let (gs, os) = (gn["draw_size"].as_array().expect("size"), on["draw_size"].as_array().expect("size"));
        for k in 0..2 {
            let (a, b) = (gs[k].as_f64().expect("n"), os[k].as_f64().expect("n"));
            assert!((a - b).abs() < 0.6, "{gp} ({}): draw_size oracle {gs:?} ours {os:?}", gn["type"]);
        }
    }
}

#[test]
fn score_rows_match_the_oracle() {
    let Some((golden, ours)) = run() else { return };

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

/// lazer's font store (`Game.addFont` of FontAwesome, then `OsuGameBase.AddFont`): the menu tip's light bulb (`TextFlowContainer.AddIcon` is the
/// icon's character as text, found by the store's fallback) and Venera's letters (the rank letter) come from a font of the store.
#[test]
fn the_font_store_has_the_icon_and_venera_glyphs() {
    let assets = root().join(".assets/lazer");
    if !assets.join("Fonts.Torus.Torus-Regular.bin").exists() {
        skipped!(".assets/lazer has no fonts");
        return;
    }
    let mut fonts = osu_lazer::main_menu::events::try_load_fonts(&assets).expect("fonts");
    let bulb = fonts.get("", '\u{f0eb}').expect("the light bulb glyph of FontAwesome-Solid");
    assert!(bulb.width > 0.0 && bulb.height > 0.0);
    assert!(fonts.get("Torus-Regular", '\u{f0eb}').is_none(), "Torus has no light bulb of its own");
    let venera = fonts.get("Venera-Bold", 'S').expect("Venera-Bold S");
    let torus = fonts.get("Torus-Bold", 'S').expect("Torus-Bold S");
    assert_ne!(venera.font, torus.font, "Venera's S is its own glyph, not a Torus one");
}

/// lazer: `Score.IsPerfect()` (`MaxCombo == maximum achievable combo`) turns the combo text `Colours.Lime1`; STRONG (the oracle's made-up
/// scores are never perfect, so there is no oracle colour to compare).
#[test]
fn perfect_combo_is_lime() {
    let Some((_, ours)) = run_with(Some(321)) else { return };
    let snap = ours["snapshots"].as_array().expect("snapshots").iter().find(|s| s["time"].as_f64() == Some(1700.0)).expect("snapshot");
    let nodes = snap["nodes"].as_array().expect("nodes");
    let colour = |text: &str| nodes.iter().find(|n| n["text"] == text).unwrap_or_else(|| panic!("no {text}"))["draw_colour"].as_array().expect("colour").iter().map(|v| v.as_f64().expect("n")).collect::<Vec<_>>();
    let lime = colour("321x");
    assert!((lime[0] - 178.0 / 255.0).abs() < 0.01 && (lime[1] - 1.0).abs() < 0.01 && (lime[2] - 102.0 / 255.0).abs() < 0.01, "321x: {lime:?}");
    assert!(colour("280x").iter().take(3).all(|c| (c - 1.0).abs() < 0.01), "280x is white");
}
