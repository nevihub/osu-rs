//! The manage-collections dialog against lazer's own answer: `reference/golden/collections-dialog/manage-collections.json`,
//! made by the oracle target `collections-dialog` (`tools/lazer-oracle/CollectionsDialogTarget.cs`, script
//! `tools/lazer-oracle/scripts/collections-dialog.json`): lazers `ManageCollectionsDialog` shown at t=0 over three
//! collections with fixed IDs (Favourites with 2 beatmap hashes, Practice with 0, To farm with 1) next to its
//! `DialogOverlay`. The script creates "Newby" through the new-collection entry, renames Favourites to Renamed in
//! place, filters the list with the search box, deletes Practice at once (no beatmaps) and To farm after holding
//! the `DeleteCollectionDialog`'s dangerous button. Two fresh oracle runs agree on every field except the values
//! listed in `reduce` (the scrollbar at 600 ms, whose fade follows the async row loads in wall time) and float
//! layout values within 0.15 px; the trace is identical.
//!
//! The whole holder tree (MusicController, the dialog, the dialog overlay) is compared with `ui_compare.py tree`
//! at the golden's 11 snapshots. Row order in the dump is creation order (a renamed row is remade at the end),
//! with layout positions by name, as lazers `DrawableCollectionList` does.
//!
//! lazer: osu.Game/Collections/ManageCollectionsDialog.cs, DrawableCollectionList.cs,
//! osu.Game/Collections/DrawableCollectionListItem.cs (ItemContent, ItemTextBox, DeleteButton), DeleteCollectionDialog.cs.

use crate::common::{pixel_lock, python, root};
use osu_lazer::collections_slice::{CollectionsSlice, SliceConfig};
use osu_lazer::song_select::collections::CollectionChange;
use osu_lazer::song_select::data::CollectionInfo;
use serde_json::{json, Value};
use std::process::Command;

/// The oracle target's seeded collections (fixed IDs, dummy hashes: only the counts show).
fn seeded() -> Vec<CollectionInfo> {
    vec![
        CollectionInfo { id: "00000000-0000-0000-0000-000000000001".into(), name: "Favourites".into(), md5s: vec!["oracle-md5-1".into(), "oracle-md5-2".into()] },
        CollectionInfo { id: "00000000-0000-0000-0000-000000000002".into(), name: "Practice".into(), md5s: Vec::new() },
        CollectionInfo { id: "00000000-0000-0000-0000-000000000003".into(), name: "To farm".into(), md5s: vec!["oracle-md5-3".into()] },
    ]
}

/// The oracle script with its `move to` resolved to the positions its trace was given (the slice takes absolute
/// moves), as in `overlays_oracle_dialog.rs`.
fn slice_script(g: &Value) -> Value {
    let mut events = Vec::new();
    for e in g["script"].as_array().expect("script") {
        let t = e["t"].as_f64().expect("t");
        match e["type"].as_str().expect("type") {
            "move" => {
                let input = g["trace"]
                    .as_array()
                    .expect("trace")
                    .iter()
                    .find(|x| x["kind"] == "input" && x["input"] == "move" && x["t"].as_f64() == Some(t))
                    .expect("the resolved move in the trace");
                events.push(json!({ "t": t, "type": "move", "x": input["x"], "y": input["y"] }));
            }
            "click" | "mouse_down" | "mouse_up" => events.push(json!({ "t": t, "type": e["type"], "button": e["button"] })),
            "key" | "key_down" | "key_up" => events.push(json!({ "t": t, "type": e["type"], "key": e["key"] })),
            "text" => events.push(json!({ "t": t, "type": "text", "text": e["text"] })),
            other => panic!("script event {other}"),
        }
    }
    json!({ "events": events })
}

/// Cut known run-varying parts:
/// - the scrollbar subtree at 600 ms: its fade-in follows the async row loads in wall time (two oracle runs
///   differ there by up to 0.14 px in its quad). It is the last child of its scroll container, so no path shifts.
/// - the search box's caret beat container at 5400/5852 ms: the beat at 5000 ms falls exactly a frame after
///   the confirmation dialog takes the focus (the caret's 200 ms fade-out ends that frame), so lazers frozen
///   beat alpha there depends on the push's scheduled frame; ours freezes a beat earlier. The caret itself is
///   hidden then, so nothing shows. It is the caret's only child, so no path shifts.
fn reduce(doc: &mut Value) {
    for snap in doc["snapshots"].as_array_mut().expect("snapshots") {
        let t = snap["time"].as_f64().expect("time");
        let nodes = snap["nodes"].as_array_mut().expect("nodes");
        let cut: Option<String> = if t == 600.0 {
            nodes.iter().find(|n| n["type"] == "OsuScrollbar").map(|n| n["path"].as_str().expect("path").to_string())
        } else if (5400.0..6000.0).contains(&t) {
            let search = nodes.iter().find(|n| n["type"] == "BasicSearchTextBox").map(|n| n["path"].as_str().expect("path").to_string());
            search.and_then(|prefix| {
                nodes
                    .iter()
                    .find(|n| n["type"] == "CaretBeatSyncedContainer" && n["path"].as_str().is_some_and(|p| p.starts_with(&prefix)))
                    .map(|n| n["path"].as_str().expect("path").to_string())
            })
        } else {
            None
        };
        let Some(cut) = cut else { continue };
        nodes.retain(|n| {
            let p = n["path"].as_str().expect("path");
            p != cut && !p.starts_with(&format!("{cut}."))
        });
        snap["node_count"] = Value::from(nodes.len());
    }
}

/// PROVEN against the oracle: open, create through the new entry, rename in place, search-filter, delete with
/// and without the confirmation.
#[test]
fn manage_collections_dialog_matches_the_oracle() {
    let Some(py) = python() else {
        skipped!("python is missing");
        return;
    };
    let root = root();
    let golden_path = root.join("reference/golden/collections-dialog/manage-collections.json");
    let assets = root.join(".assets/lazer");
    if !golden_path.exists() || !assets.exists() {
        skipped!("{} or .assets/lazer is missing", golden_path.display());
        return;
    }
    let mut golden: Value = serde_json::from_str(&std::fs::read_to_string(&golden_path).expect("golden")).expect("golden json");
    let times: Vec<f64> = golden["snapshots"].as_array().expect("snapshots").iter().map(|s| s["time"].as_f64().expect("time")).collect();
    let _guard = pixel_lock();
    let cfg = SliceConfig { width: 1920, height: 1080, snapshot_times: times.clone(), assets, script: slice_script(&golden), collections: seeded() };
    let mut slice = CollectionsSlice::new(cfg);
    slice.run(times.iter().cloned().fold(0.0, f64::max));
    let mut ours = slice.document("collections-dialog");

    // what the script did, as the dialog reported it
    let kinds: Vec<String> = slice
        .changes
        .iter()
        .map(|c| match c {
            CollectionChange::Created(coll) => format!("created {} ({})", coll.name, coll.md5s.len()),
            CollectionChange::Renamed(coll) => format!("renamed {} ({})", coll.name, coll.md5s.len()),
            CollectionChange::Deleted(id) => format!("deleted {id}"),
        })
        .collect();
    assert_eq!(
        kinds,
        [
            "created Newby (0)".to_string(),
            "renamed Renamed (2)".to_string(),
            "deleted 00000000-0000-0000-0000-000000000002".to_string(),
            "deleted 00000000-0000-0000-0000-000000000003".to_string(),
        ],
        "the dialog's changes: {kinds:?} (ours kept in the slice)"
    );
    let left: Vec<(String, usize)> = slice.dialog.collections().iter().map(|c| (c.name.clone(), c.md5s.len())).collect();
    assert_eq!(left, [("Newby".to_string(), 0), ("Renamed".to_string(), 2)]);

    reduce(&mut golden);
    reduce(&mut ours);
    let pid = std::process::id();
    let (g, o) = (
        std::env::temp_dir().join(format!("osu-lazer-collections-golden-{pid}.json")),
        std::env::temp_dir().join(format!("osu-lazer-collections-{pid}.json")),
    );
    std::fs::write(&g, serde_json::to_string(&golden).expect("json")).expect("write");
    std::fs::write(&o, serde_json::to_string(&ours).expect("json")).expect("write");
    let out = Command::new(py).arg("-I").arg(root.join("tools/ui-compare/ui_compare.py")).arg("tree").arg(&g).arg(&o).arg("--show").arg("40").output().expect("python runs");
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
    assert_eq!(checked, times.len(), "every compared frame is compared:\n{text}");
}
