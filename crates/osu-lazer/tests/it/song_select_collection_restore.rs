//! The collection filter restored on reopen, against lazer's own answer: two oracle captures of `ui-tree song-select` with
//! `--collections 3` (the oracle writes collections with fixed IDs `00000000-0000-0000-0000-00000000000<i+1>`) and
//! `--setting SongSelectCollectionFilter=<id>` preset before the screen loads, as a reopened game finds it:
//! `reference/golden/ui/events/song-select-collection-restore.json` (the id of "Practice": the dropdown header reads
//! "Practice" and the carousel shows the 3 sets holding a difficulty of it) and `...-fallback.json` (an id no collection
//! has: the header falls back to "All beatmaps", all 5 sets). Each capture was made twice, identical but
//! `wall_ms`/`host_time` (other pairs differed only in the beat-pulse boxes' phase, the song-select caveat in
//! `reference/golden/SCHEMA.md`).
//!
//! lazer: osu.Game/Screens/Select/CollectionDropdown.cs (`load` binds `OsuSetting.SongSelectCollectionFilter`,
//! `collectionsChanged` selects by that ID or falls back to All beatmaps, `selectionChanged` writes it back).
//!
//! What is compared: the dropdown header's value text and how many beatmap sets the carousel shows, at both snapshots.

use osu_lazer::song_select::data::{CollectionInfo, SetInfo};
use osu_lazer::song_select::slice::{SliceConfig, SongSelectSlice};
use serde_json::{json, Value};

use super::song_select_drag::check;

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

/// The oracle's `--collections 3`: the first three of its fixed names, fixed IDs, each holding every third difficulty by MD5.
fn collections(sets: &[SetInfo]) -> Vec<CollectionInfo> {
    let names = ["Favourites", "Practice", "To farm"];
    let mut hashes: Vec<String> = sets.iter().flat_map(|s| s.difficulties.iter().map(|d| d.md5.as_ref().map_or_else(String::new, ToString::to_string))).collect();
    hashes.sort();
    names
        .iter()
        .enumerate()
        .map(|(i, n)| CollectionInfo { id: format!("00000000-0000-0000-0000-{:012}", i + 1), name: n.to_string(), md5s: hashes.iter().enumerate().filter(|(j, _)| j % 3 == i % 3).map(|(_, h)| h.clone()).collect() })
        .collect()
}

/// `(header value text, present beatmap sets)` of one snapshot. The header's value is the second text under the
/// `CollectionDropdown` (the first is its "Collection" label; the menu rows follow).
fn state(nodes: &Value) -> (String, usize) {
    let all = nodes.as_array().unwrap();
    let dropdown = all.iter().find(|n| n["type"] == "CollectionDropdown").map(|n| n["path"].as_str().unwrap().to_string()).expect("the collection dropdown");
    let texts: Vec<&str> = all
        .iter()
        .filter(|n| n["path"].as_str().is_some_and(|p| p.starts_with(&dropdown)) && n["text"].is_string())
        .map(|n| n["text"].as_str().unwrap())
        .collect();
    let header = texts.get(1).copied().unwrap_or_default().to_string();
    let sets = all.iter().filter(|n| n["present"].as_bool() == Some(true) && n["type"] == "PanelBeatmapSet").count();
    (header, sets)
}

fn run_case(golden_name: &str, saved_id: &str) {
    let root = crate::common::manifest_dir().join("../..");
    let assets = root.join(".assets/lazer");
    let golden_path = root.join(format!("reference/golden/ui/events/{golden_name}.json"));
    if !assets.exists() || !golden_path.exists() {
        skipped!("no .assets/lazer or no {golden_name} golden");
        return;
    }
    let golden: Value = serde_json::from_str(&std::fs::read_to_string(&golden_path).unwrap()).unwrap();
    let times: Vec<f64> = golden["snapshots"].as_array().unwrap().iter().map(|s| s["time"].as_f64().unwrap()).collect();

    let mut sets = check::oracle_sets();
    let row = &mut std::sync::Arc::make_mut(&mut sets[0].difficulties)[0];
    (row.length_ms, row.bpm) = (93_000.0, 152.0);
    with_md5(&root, &mut sets);
    let colls = collections(&sets);
    let cfg = SliceConfig { width: 1920, height: 1080, snapshot_times: times.clone(), assets, sets, select: Some((0, 0)), script: json!({ "events": [] }) };
    let mut slice = SongSelectSlice::new(cfg);
    slice.screen.object_counts = Box::new(|_, _| (111, 133, 1));
    slice.screen.set_global_beatmap(&mut slice.tree, Some((0, 0)));
    // the reopen: the saved filter is set before the collections arrive, as the config bindable is before the realm notification
    slice.screen.filter.set_collection_filter(&mut slice.tree, saved_id);
    slice.screen.filter.set_collections(&mut slice.tree, &mut slice.input, &colls);
    slice.run(times.iter().cloned().fold(0.0, f64::max));
    let ours = slice.document(golden_name);

    let mut report = Vec::new();
    for (g, o) in golden["snapshots"].as_array().unwrap().iter().zip(ours["snapshots"].as_array().unwrap()) {
        let t = g["time"].as_f64().unwrap();
        let (want, got) = (state(&g["nodes"]), state(&o["nodes"]));
        if want != got {
            report.push(format!("t={t}: header {:?} with {} sets vs {:?} with {} sets", want.0, want.1, got.0, got.1));
        }
    }
    assert!(report.is_empty(), "{}", report.join("\n"));
}

/// PROVEN: a saved collection filter (by ID) is restored on reopen.
#[test]
fn saved_collection_filter_restores_on_reopen() {
    run_case("song-select-collection-restore", "00000000-0000-0000-0000-000000000002");
}

/// PROVEN: a saved filter whose collection was removed falls back to "All beatmaps".
#[test]
fn removed_collection_filter_falls_back_to_all_beatmaps() {
    run_case("song-select-collection-fallback", "00000000-0000-0000-0000-000000000099");
}
