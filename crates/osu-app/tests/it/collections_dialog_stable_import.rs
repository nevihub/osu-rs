//! Stable's collections in the manage-collections dialog against lazer's own answer: the oracle target
//! `collections-dialog --import-collection-db reference/oracle-inputs/stable-import/collection-normal.db`
//! (`tools/lazer-oracle/CollectionsDialogTarget.cs`), golden
//! `reference/golden/collections-dialog/manage-collections-stable-import.json` (captured without a script: the
//! merged names and counts are the whole point; the scripted edits stay proven by the sibling golden
//! `manage-collections.json` and its test `collections_dialog_oracle.rs` in osu-lazer).
//!
//! The oracle seeds its scratch realm with `StableCollectionsCommand`'s collections ("Favourites" holding one
//! md5 that is also in the file and one that is not, and "Other", fixed GUIDs `11111111-...`/`22222222-...`) and
//! runs lazers real `LegacyCollectionImporter.Import` over the file, so lazer shows: Favourites merged to 3
//! hashes, Other 1, and the file's Empty 0, Japanese-named 1 and 130-`A`-named 0. This test feeds osu-rs the
//! same seeds as its lazer collections and the same `.db` (through `osu_library::read_stable_collections`, the
//! reader `stable_collections::load_from_install` uses) through `stable_collections::base_collections` and
//! `own_collections::applied` with nothing of its own, then builds the same dialog the sibling test builds
//! (`osu_lazer::collections_slice::CollectionsSlice`) and compares the tree with `ui_compare.py tree` at the
//! golden's snapshots, with exactly the sibling test's cuts (see `reduce`).
//!
//! IDs are not compared: they differ by design. Lazers file-created collections carry random GUIDs (its
//! `BeatmapCollection` constructor), osu-rs's carry `stable:<name>`; neither reaches the dump (no collection IDs
//! or dates are in it: the dialog shows only names and hash counts), and this test asserts names and counts only.
//!
//! lazer: `LegacyCollectionImporter.cs` `LegacyCollectionImporter.importCollections` (the merge by name, ported
//! in `osu_library::merge_stable_collections` and `osu_app::stable_collections::base_collections`).

use crate::common::{python, root};
use osu_app::own_collections::applied;
use osu_app::stable_collections::{base_collections, stable_id};
use osu_lazer::collections_slice::{CollectionsSlice, SliceConfig};
use osu_lazer::song_select::data::CollectionInfo;
use serde_json::Value;
use std::path::PathBuf;
use std::sync::Mutex;

/// Must match `StableCollectionsCommand.cs` and `make_collection_inputs.py`.
const SHARED_MD5: &str = "0123456789abcdef0123456789abcdef";
const SEED_ONLY_MD5: &str = "99999999999999999999999999999999";
const OTHER_MD5: &str = "55555555555555555555555555555555";
const FILE_SECOND_MD5: &str = "fedcba9876543210fedcba9876543210";
const FILE_JAPANESE_MD5: &str = "33333333333333333333333333333333";
const JAPANESE_NAME: &str = "お気に入り";

fn long_name() -> String {
    "A".repeat(130)
}

/// The oracle's seeded lazer collections (`StableCollectionsCommand`'s seeds and GUIDs).
fn seeded_lazer() -> Vec<CollectionInfo> {
    vec![
        CollectionInfo { id: "11111111-1111-1111-1111-111111111111".into(), name: "Favourites".into(), md5s: vec![SHARED_MD5.into(), SEED_ONLY_MD5.into()] },
        CollectionInfo { id: "22222222-2222-2222-2222-222222222222".into(), name: "Other".into(), md5s: vec![OTHER_MD5.into()] },
    ]
}

fn collection_db() -> PathBuf {
    root().join("reference/oracle-inputs/stable-import/collection-normal.db")
}

/// The list the player sees: lazers seeded collections with stable's merged in by name, nothing of osu-rs own
/// over them (`lazer_select::current_collections` with empty own/deleted files).
fn merged_collections() -> Vec<CollectionInfo> {
    let stable = osu_library::read_stable_collections(&collection_db()).expect("the stable-import collection.db reads");
    applied(&base_collections(&seeded_lazer(), &stable), &[], &[])
}

/// The merged list handed to the dialog, before its own by-name sort: lazers entries first (Favourites gains
/// only the file hash it lacks, keeps its seeded ID), then the stable-only collections in file order with
/// `stable:<name>` IDs. This is the app-side merge the golden compare below relies on, proved without a golden.
#[test]
fn the_merged_list_is_name_correct_for_the_dialog() {
    let got: Vec<(String, String, Vec<String>)> = merged_collections()
        .iter()
        .map(|c| (c.id.clone(), c.name.clone(), c.md5s.clone()))
        .collect();
    assert_eq!(
        got,
        vec![
            ("11111111-1111-1111-1111-111111111111".to_string(), "Favourites".to_string(), vec![SHARED_MD5.to_string(), SEED_ONLY_MD5.to_string(), FILE_SECOND_MD5.to_string()]),
            ("22222222-2222-2222-2222-222222222222".to_string(), "Other".to_string(), vec![OTHER_MD5.to_string()]),
            (stable_id("Empty"), "Empty".to_string(), Vec::new()),
            (stable_id(JAPANESE_NAME), JAPANESE_NAME.to_string(), vec![FILE_JAPANESE_MD5.to_string()]),
            (stable_id(&long_name()), long_name(), Vec::new()),
        ]
    );
}

/// The dialog itself sorts what it is handed by name (lowercase, then ordinal): the 130-`A` name first, the
/// Japanese name last. Building the slice here -- no golden needed -- proves the merged list survives the
/// dialog (long and Japanese names included) before the golden exists to compare against.
#[test]
fn the_dialog_lists_the_merged_collections_by_name() {
    let assets = root().join(".assets/lazer");
    if !assets.exists() {
        skipped!(".assets/lazer is missing");
        return;
    }
    let _guard = PIXEL_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let cfg = SliceConfig { width: 1920, height: 1080, snapshot_times: vec![600.0], assets, script: Value::Null, collections: merged_collections() };
    let mut slice = CollectionsSlice::new(cfg);
    slice.run(600.0);
    assert!(slice.changes.is_empty(), "no script, so no changes: {:?}", slice.changes);
    let shown: Vec<(String, usize)> = slice.dialog.collections().iter().map(|c| (c.name.clone(), c.md5s.len())).collect();
    assert_eq!(
        shown,
        [
            (long_name(), 0),
            ("Empty".to_string(), 0),
            ("Favourites".to_string(), 3),
            ("Other".to_string(), 1),
            (JAPANESE_NAME.to_string(), 1),
        ]
    );
}

/// Cut known run-varying parts, exactly as the sibling test (`collections_dialog_oracle.rs`) does, no new cuts:
/// - the scrollbar subtree at 600 ms: its fade-in follows the async row loads in wall time (two oracle runs
///   differ there by up to 0.14 px in its quad). It is the last child of its scroll container, so no path shifts.
/// - the search box's caret beat container at 5400/5852 ms: the beat at 5000 ms falls exactly a frame after
///   the confirmation dialog takes the focus (the caret's 200 ms fade-out ends that frame), so lazers frozen
///   beat alpha there depends on the push's scheduled frame; ours freezes a beat earlier. The caret itself is
///   hidden then, so nothing shows. It is the caret's only child, so no path shifts. (No snapshot of the
///   stable-import golden falls in this range; the cut stays so the two tests cut identically.)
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

/// The atlas order is process-wide (`osu-render`), so rendering offscreen takes a lock, as in osu-lazer's
/// `tests/common::pixel_lock`: this binary has no shared one, so the lock lives here (nextest runs each test in
/// its own process; under plain `cargo test` it still serialises this file's own slice builds).
static PIXEL_LOCK: Mutex<()> = Mutex::new(());

/// PROVEN against the oracle (once the golden is captured): after its real import, lazer's dialog lists the
/// same merged collections -- same names, same counts, same by-name order -- that osu-rs lists with no import.
#[test]
fn manage_collections_dialog_with_stable_collections_matches_the_oracle() {
    let Some(py) = python() else {
        skipped!("no python (tried python3, python, py -3)");
        return;
    };
    let root = root();
    let golden_path = root.join("reference/golden/collections-dialog/manage-collections-stable-import.json");
    let assets = root.join(".assets/lazer");
    if !golden_path.exists() || !assets.exists() {
        skipped!("{} or .assets/lazer is missing", golden_path.display());
        return;
    }
    let mut golden: Value = serde_json::from_str(&std::fs::read_to_string(&golden_path).expect("golden")).expect("golden json");
    let times: Vec<f64> = golden["snapshots"].as_array().expect("snapshots").iter().map(|s| s["time"].as_f64().expect("time")).collect();
    let _guard = PIXEL_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let cfg = SliceConfig { width: 1920, height: 1080, snapshot_times: times.clone(), assets, script: Value::Null, collections: merged_collections() };
    let mut slice = CollectionsSlice::new(cfg);
    slice.run(times.iter().cloned().fold(0.0, f64::max));
    let mut ours = slice.document("collections-dialog");

    // No script ran: the dialog reported no changes, and the list it holds is the merged one by name -- the
    // dialog sorts by name (lowercase, then ordinal), which puts the 130-`A` name first and the Japanese last.
    assert!(slice.changes.is_empty(), "no script, so no changes: {:?}", slice.changes);
    let shown: Vec<(String, usize)> = slice.dialog.collections().iter().map(|c| (c.name.clone(), c.md5s.len())).collect();
    assert_eq!(
        shown,
        [
            (long_name(), 0),
            ("Empty".to_string(), 0),
            ("Favourites".to_string(), 3),
            ("Other".to_string(), 1),
            (JAPANESE_NAME.to_string(), 1),
        ]
    );

    reduce(&mut golden);
    reduce(&mut ours);
    let pid = std::process::id();
    let (g, o) = (
        std::env::temp_dir().join(format!("osu-app-collections-stable-import-golden-{pid}.json")),
        std::env::temp_dir().join(format!("osu-app-collections-stable-import-{pid}.json")),
    );
    std::fs::write(&g, serde_json::to_string(&golden).expect("json")).expect("write");
    std::fs::write(&o, serde_json::to_string(&ours).expect("json")).expect("write");
    let out = py.command().arg("-I").arg(root.join("tools/ui-compare/ui_compare.py")).arg("tree").arg(&g).arg(&o).arg("--show").arg("40").output().expect("python runs");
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
