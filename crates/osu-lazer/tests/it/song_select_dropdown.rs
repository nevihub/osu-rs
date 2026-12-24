//! An open dropdown of the song select's filter control against lazer's own answer: `reference/golden/ui/events/song-select-dropdown.json`,
//! made by the oracle from `tools/lazer-oracle/scripts/song-select-dropdown.json` (`ui-tree song-select --collections 12 --import-maps ...`,
//! see `tools/ui-compare/capture-events.sh`; two fresh runs were identical).
//!
//! The script opens the collection dropdown (14 rows, taller than its `MaxHeight` of 200), scrolls it with the wheel, types a search term,
//! moves the preselection with Down and Up, scrolls with PageDown, Home and End, clears the term with Escape, chooses a row with Enter (the
//! carousel is filtered), and types a term no row matches. What is compared: the rows that are in the flow (their text and top edge), the
//! menu's height, and how many sets the carousel shows.
//!
//! lazer: osu-framework Dropdown.cs (`DropdownMenu`, `SearchContainer`), DropdownSearchBar.cs, osu.Game CollectionDropdown.cs.

use osu_lazer::song_select::data::{CollectionInfo, SetInfo};
use osu_lazer::song_select::slice::{SliceConfig, SongSelectSlice};
use serde_json::Value;

use super::song_select_drag::check;

/// What the oracle's `--collections 12` writes: the names, sorted as the dropdown lists them, each holding every third difficulty by MD5.
fn collections(sets: &[SetInfo]) -> Vec<CollectionInfo> {
    let names = ["Favourites", "Practice", "To farm", "Streams", "Jumps", "Old school", "Relax", "Hard maps", "Easy maps", "Marathons", "Tech", "Speed"];
    let mut hashes: Vec<String> = sets.iter().flat_map(|s| s.difficulties.iter().map(|d| d.md5.as_ref().map_or_else(String::new, ToString::to_string))).collect();
    hashes.sort();
    names
        .iter()
        .enumerate()
        .map(|(i, n)| CollectionInfo { id: format!("id-{i}"), name: n.to_string(), md5s: hashes.iter().enumerate().filter(|(j, _)| j % 3 == i % 3).map(|(_, h)| h.clone()).collect() })
        .collect()
}

/// The md5 of each oracle difficulty, in the order of `check::oracle_sets` (the files the oracle imports, in its import order).
fn with_md5(root: &std::path::Path, sets: &mut [SetInfo]) {
    let files = [
        vec!["linear.osu"],
        vec!["catmull.osu", "multi_bpm.osu", "stacks.osu"],
        vec!["perfect_curve.osu"],
        vec!["repeat_sliders.osu", "long_hard.osu"],
        vec!["snd_vol.osu"],
    ];
    for (s, fs) in sets.iter_mut().zip(files) {
        for (d, f) in std::sync::Arc::make_mut(&mut s.difficulties).iter_mut().zip(fs) {
            let bytes = std::fs::read(root.join("reference/maps").join(f)).expect("map file");
            d.md5 = Some(format!("{:x}", md5::compute(bytes)).into());
        }
    }
}

/// `(text, top edge)` of every present row of the collection menu, and the menu's bottom edge.
fn menu(nodes: &Value) -> (Vec<(String, f64)>, Option<f64>, usize) {
    let all = nodes.as_array().unwrap();
    let present = |n: &&Value| n["present"].as_bool() == Some(true);
    let rows: Vec<(String, f64)> = all
        .iter()
        .filter(present)
        .filter(|n| n["type"] == "DrawableCollectionMenuItem")
        .map(|r| {
            let p = r["path"].as_str().unwrap();
            let text = all.iter().find(|n| n["path"].as_str().is_some_and(|q| q.starts_with(p) && q != p) && n["text"].is_string()).map(|n| n["text"].as_str().unwrap().to_string()).unwrap_or_default();
            (text, r["quad"][1].as_f64().unwrap())
        })
        .collect();
    let bottom = all.iter().find(|n| n["type"] == "ShearedCollectionDropdownMenu").map(|m| m["quad"][5].as_f64().unwrap());
    let sets = all.iter().filter(present).filter(|n| n["type"] == "PanelBeatmapSet").count();
    (rows, bottom, sets)
}

#[test]
fn the_open_dropdown_filters_scrolls_and_chooses_like_lazer() {
    let root = crate::common::manifest_dir().join("../..");
    let assets = root.join(".assets/lazer");
    let golden_path = root.join("reference/golden/ui/events/song-select-dropdown.json");
    if !assets.exists() || !golden_path.exists() {
        skipped!("no .assets/lazer or no song-select-dropdown golden");
        return;
    }
    let golden: Value = serde_json::from_str(&std::fs::read_to_string(&golden_path).unwrap()).unwrap();
    let script: Value = serde_json::from_str(&std::fs::read_to_string(root.join("tools/lazer-oracle/scripts/song-select-dropdown.json")).unwrap()).unwrap();
    let times: Vec<f64> = golden["snapshots"].as_array().unwrap().iter().map(|s| s["time"].as_f64().unwrap()).collect();

    let mut sets = check::oracle_sets();
    let row = &mut std::sync::Arc::make_mut(&mut sets[0].difficulties)[0];
    (row.length_ms, row.bpm) = (93_000.0, 152.0);
    with_md5(&root, &mut sets);
    let colls = collections(&sets);
    let cfg = SliceConfig { width: 1920, height: 1080, snapshot_times: times.clone(), assets, sets, select: Some((0, 0)), script };
    let mut slice = SongSelectSlice::new(cfg);
    slice.screen.object_counts = Box::new(|_, _| (111, 133, 1));
    slice.screen.set_global_beatmap(&mut slice.tree, Some((0, 0)));
    slice.screen.filter.set_collections(&mut slice.tree, &mut slice.input, &colls);
    slice.run(times.iter().cloned().fold(0.0, f64::max));
    let ours = slice.document("song-select-dropdown");

    let mut report = Vec::new();
    for (g, o) in golden["snapshots"].as_array().unwrap().iter().zip(ours["snapshots"].as_array().unwrap()) {
        let t = g["time"].as_f64().unwrap();
        let (want, got) = (menu(&g["nodes"]), menu(&o["nodes"]));
        let texts = |m: &(Vec<(String, f64)>, Option<f64>, usize)| m.0.iter().map(|r| r.0.clone()).collect::<Vec<_>>();
        if texts(&want) != texts(&got) {
            report.push(format!("t={t}: rows {:?} vs {:?}", texts(&want), texts(&got)));
            continue;
        }
        // 600 ms after the Enter that chose a collection lazer's carousel still shows every set: its filter runs after a debounce, on a
        // background thread (the `LoadingLayer` hides at about 11.94 s in one oracle run and 12.04 s in the next, wall time). From 13000 on both agree.
        if want.2 != got.2 && t != 11800.0 {
            report.push(format!("t={t}: sets {} vs {}", want.2, got.2));
        }
        for (a, b) in want.0.iter().zip(&got.0) {
            if (a.1 - b.1).abs() > 1.0 {
                report.push(format!("t={t}: row {} at {:.1} vs {:.1}", a.0, a.1, b.1));
                break;
            }
        }
        if let (Some(a), Some(b)) = (want.1, got.1)
            && (a - b).abs() > 1.0
            && !want.0.is_empty()
        {
            report.push(format!("t={t}: menu bottom {a:.1} vs {b:.1}"));
        }
    }
    assert!(report.is_empty(), "{}", report.join("\n"));
}

/// The text box samples of the same run: `UI/dropdown-open` and `-close` with the menu, `Keyboard/key-press-N` for typed characters,
/// `Keyboard/key-delete` for Backspace and `Keyboard/key-confirm` for Enter, in the oracle's order. (`key-press-1..4` is a random pick of
/// four; the names compared are normalised to `key-press`, the pitch and the pick follow the process-wide RNG.)
#[test]
fn the_dropdown_plays_lazers_key_and_menu_samples() {
    let root = crate::common::manifest_dir().join("../..");
    let assets = root.join(".assets/lazer");
    let golden_path = root.join("reference/golden/ui/events/song-select-dropdown.json");
    if !assets.exists() || !golden_path.exists() {
        skipped!("no .assets/lazer or no song-select-dropdown golden");
        return;
    }
    let golden: Value = serde_json::from_str(&std::fs::read_to_string(&golden_path).unwrap()).unwrap();
    let script: Value = serde_json::from_str(&std::fs::read_to_string(root.join("tools/lazer-oracle/scripts/song-select-dropdown.json")).unwrap()).unwrap();
    let times: Vec<f64> = golden["snapshots"].as_array().unwrap().iter().map(|s| s["time"].as_f64().unwrap()).collect();
    let mut sets = check::oracle_sets();
    let row = &mut std::sync::Arc::make_mut(&mut sets[0].difficulties)[0];
    (row.length_ms, row.bpm) = (93_000.0, 152.0);
    with_md5(&root, &mut sets);
    let colls = collections(&sets);
    let cfg = SliceConfig { width: 1920, height: 1080, snapshot_times: times.clone(), assets, sets, select: Some((0, 0)), script };
    let mut slice = SongSelectSlice::new(cfg);
    slice.screen.object_counts = Box::new(|_, _| (111, 133, 1));
    slice.screen.set_global_beatmap(&mut slice.tree, Some((0, 0)));
    slice.screen.filter.set_collections(&mut slice.tree, &mut slice.input, &colls);
    slice.run(times.iter().cloned().fold(0.0, f64::max));
    let interesting = |e: &&Value| e["kind"] == "sample" && e["name"].as_str().is_some_and(|n| n.starts_with("UI/dropdown") || n.starts_with("Keyboard/"));
    let names = |trace: &Value| -> Vec<(i64, String)> {
        trace
            .as_array()
            .unwrap()
            .iter()
            .filter(interesting)
            .map(|e| {
                let n = e["name"].as_str().unwrap();
                let n = if n.starts_with("Keyboard/key-press") { "Keyboard/key-press" } else { n };
                (e["t"].as_f64().unwrap().round() as i64, n.to_string())
            })
            .collect()
    };
    let want = names(&golden["trace"]);
    let got = names(&Value::Array(slice.trace.clone()));
    // open, close, open, close; four typed texts, one Backspace, one Enter
    assert_eq!(want.len(), 9, "the oracle's samples: {want:?}");
    let strip = |v: &[(i64, String)]| v.iter().map(|(_, n)| n.clone()).collect::<Vec<_>>();
    assert_eq!(strip(&got), strip(&want), "got {got:?}\nwant {want:?}");
    // the oracle's frames are a few ms apart in wall time: a sample may land a frame later than the script time
    for ((tg, n), (tw, _)) in got.iter().zip(&want) {
        assert!((tg - tw).abs() <= 16, "{n}: at {tg} vs {tw}");
    }
}
