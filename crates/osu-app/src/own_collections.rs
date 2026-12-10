//! osu-rs's own collections: the collection memberships its song select changed with the collection dropdown's
//! +/- buttons, and the collections its manage dialog created, renamed or deleted, kept in `collections.json`
//! beside its settings file.
//!
//! Lazer's collections are read from its library index (read-only); a membership change copies that collection
//! into this file, and an own collection with the same ID stands in its place here. A deletion cannot remove
//! lazers collection from its read-only library, so its ID is kept in this file's `deleted` list and the merged
//! list leaves it out. Lazer's files are never written.
//!
//! lazer: osu.Game/Collections/BeatmapCollection.cs BeatmapCollection (ID, Name, BeatmapMD5Hashes),
//! osu.Game/Screens/Select/CollectionDropdown.cs DrawableCollectionMenuItem.addOrRemove (there: the realm write)

use osu_lazer::song_select::data::CollectionInfo;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

/// Where osu-rs's own collections are: beside the settings file, `None` for a test binary with no settings file.
pub fn own_file() -> Option<PathBuf> {
    crate::settings::file_path().map(|p| p.with_file_name("collections.json"))
}

/// Reads osu-rs's own collections from `path`; a missing or unreadable file is none.
pub fn load_own_from(path: &Path) -> Vec<CollectionInfo> {
    let Ok(text) = std::fs::read_to_string(path) else { return Vec::new() };
    let Ok(v) = serde_json::from_str::<serde_json::Value>(&text) else { return Vec::new() };
    v.get("collections")
        .and_then(|c| c.as_array())
        .map(|arr| {
            arr.iter()
                .filter_map(|c| {
                    Some(CollectionInfo {
                        id: c.get("id")?.as_str()?.to_string(),
                        name: c.get("name")?.as_str()?.to_string(),
                        md5s: c.get("md5s")?.as_array()?.iter().filter_map(|m| m.as_str().map(str::to_string)).collect(),
                    })
                })
                .collect()
        })
        .unwrap_or_default()
}

/// The IDs of lazers collections deleted in the manage dialog, from `path` (none in an old file).
pub fn load_deleted_from(path: &Path) -> Vec<String> {
    let Ok(text) = std::fs::read_to_string(path) else { return Vec::new() };
    let Ok(v) = serde_json::from_str::<serde_json::Value>(&text) else { return Vec::new() };
    v.get("deleted")
        .and_then(|d| d.as_array())
        .map(|arr| arr.iter().filter_map(|d| d.as_str().map(str::to_string)).collect())
        .unwrap_or_default()
}

/// Writes collections and deleted IDs atomically, reporting a failed write.
fn save_all_to_result(path: &Path, collections: &[CollectionInfo], deleted: &[String]) -> Result<(), String> {
    if let Some(dir) = path.parent()
        && !dir.as_os_str().is_empty()
    {
        std::fs::create_dir_all(dir).map_err(|e| format!("cannot create {}: {e}", dir.display()))?;
    }
    let v = serde_json::json!({
        "collections": collections.iter().map(|c| serde_json::json!({"id": c.id, "name": c.name, "md5s": c.md5s})).collect::<Vec<_>>(),
        "deleted": deleted,
    });
    // through a temporary file, so a failed write (a full disk) leaves the old file whole
    let tmp = path.with_extension("json.tmp");
    std::fs::write(&tmp, v.to_string()).and_then(|()| std::fs::rename(&tmp, path)).map_err(|e| {
        let _ = std::fs::remove_file(&tmp);
        format!("cannot write {}: {e}", path.display())
    })
}

/// Writes osu-rs's own collections and deleted IDs to `path`.
pub fn save_all_to(path: &Path, collections: &[CollectionInfo], deleted: &[String]) {
    if let Err(e) = save_all_to_result(path, collections, deleted) {
        crate::diag_warn!("own collections: {e}");
    }
}

/// Writes osu-rs's own collections while keeping IDs hidden by the manage dialog.
pub fn save_own_to_result(path: &Path, collections: &[CollectionInfo]) -> Result<(), String> {
    save_all_to_result(path, collections, &load_deleted_from(path))
}

/// Writes osu-rs's own collections to `path`, keeping the deleted IDs already in the file.
pub fn save_own_to(path: &Path, collections: &[CollectionInfo]) {
    if let Err(e) = save_own_to_result(path, collections) {
        crate::diag_warn!("own collections: {e}");
    }
}

/// osu-rs's own collections.
pub fn load_own() -> Vec<CollectionInfo> {
    own_file().map(|p| load_own_from(&p)).unwrap_or_default()
}

/// The IDs of lazers collections deleted in the manage dialog.
pub fn load_deleted() -> Vec<String> {
    own_file().map(|p| load_deleted_from(&p)).unwrap_or_default()
}

/// Bumped when the own collections file changes behind song select's back (Maintenance's bulk
/// collections delete): the open dropdown then re-reads the file instead of listing collections
/// that are gone (and, the other way, a failed save never bumps it).
static OWN_VERSION: AtomicU64 = AtomicU64::new(0);

/// The own collections file's external-change version (see [`note_own_collections_changed_externally`]).
pub fn own_version() -> u64 {
    OWN_VERSION.load(Ordering::SeqCst)
}

pub(crate) fn note_own_collections_changed_externally() {
    OWN_VERSION.fetch_add(1, Ordering::SeqCst);
}

/// Replaces the collection with `collection`'s ID in `own`, or adds it.
pub fn upsert(own: &mut Vec<CollectionInfo>, collection: CollectionInfo) {
    if let Some(slot) = own.iter_mut().find(|c| c.id == collection.id) {
        *slot = collection;
    } else {
        own.push(collection);
    }
}

/// Saves one changed collection among osu-rs's own (the +/- button's whole new membership, or a collection
/// the manage dialog created or renamed). A failed write is returned, so the caller can tell the player and
/// put the dropdown's tentative change back (the file is whole, as [`save_all_to_result`] writes atomically).
pub fn upsert_and_save(collection: &CollectionInfo) -> Result<(), String> {
    if crate::settings::built_for_tests() {
        return Ok(());
    }
    let Some(path) = own_file() else { return Err("no place to save osu-rs's collections (no app-data folder is set)".to_string()) };
    upsert_and_save_to(&path, collection)
}

fn upsert_and_save_to(path: &Path, collection: &CollectionInfo) -> Result<(), String> {
    let mut own = load_own_from(path);
    let mut deleted = load_deleted_from(path);
    upsert(&mut own, collection.clone());
    deleted.retain(|id| id != &collection.id);
    save_all_to_result(path, &own, &deleted)
}

/// Saves a deletion from the manage dialog: the collection leaves the own list and its ID joins the deleted
/// list, so a lazers collection with that ID stays deleted here (its files are read-only). A failed write is
/// returned, as in [`upsert_and_save`].
pub fn delete_and_save(id: &str) -> Result<(), String> {
    if crate::settings::built_for_tests() {
        return Ok(());
    }
    let Some(path) = own_file() else { return Err("no place to save osu-rs's collections (no app-data folder is set)".to_string()) };
    delete_and_save_to(&path, id)
}

fn delete_and_save_to(path: &Path, id: &str) -> Result<(), String> {
    let mut own = load_own_from(path);
    let mut deleted = load_deleted_from(path);
    own.retain(|c| c.id != id);
    if !deleted.iter().any(|d| d == id) {
        deleted.push(id.to_string());
    }
    save_all_to_result(path, &own, &deleted)
}

/// Lazer's collections with osu-rs's own over them by ID and the deleted IDs left out.
pub fn applied(lib: &[CollectionInfo], own: &[CollectionInfo], deleted: &[String]) -> Vec<CollectionInfo> {
    merged(lib, own).into_iter().filter(|c| !deleted.iter().any(|id| id == &c.id)).collect()
}

/// Lazer's collections with osu-rs's own over them by ID; an own-only collection comes last (the dropdown sorts by name).
pub fn merged(lib: &[CollectionInfo], own: &[CollectionInfo]) -> Vec<CollectionInfo> {
    let mut out: Vec<CollectionInfo> = lib.iter().map(|c| own.iter().find(|o| o.id == c.id).cloned().unwrap_or_else(|| c.clone())).collect();
    for o in own {
        if !out.iter().any(|c| c.id == o.id) {
            out.push(o.clone());
        }
    }
    out
}

/// Saves what lazer's manage dialog changed as osu-rs's own: a created or renamed collection is upserted, a deleted
/// one is removed and its ID kept so a lazer collection stays deleted here. Lazer's realm is never written. A
/// failed write is returned, so the caller can reconcile the dialog's tentative change with the file.
pub fn apply_change(change: osu_lazer::song_select::collections::CollectionChange) -> Result<(), String> {
    if crate::settings::built_for_tests() {
        return Ok(());
    }
    let Some(path) = own_file() else { return Err("no place to save osu-rs's collections (no app-data folder is set)".to_string()) };
    apply_change_to(&path, change)
}

fn apply_change_to(path: &Path, change: osu_lazer::song_select::collections::CollectionChange) -> Result<(), String> {
    use osu_lazer::song_select::collections::CollectionChange;
    match change {
        CollectionChange::Created(c) | CollectionChange::Renamed(c) => upsert_and_save_to(path, &c),
        CollectionChange::Deleted(id) => delete_and_save_to(path, &id),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn coll(id: &str, name: &str, md5s: &[&str]) -> CollectionInfo {
        CollectionInfo { id: id.into(), name: name.into(), md5s: md5s.iter().map(|s| s.to_string()).collect() }
    }

    #[test]
    fn own_collections_round_trip_and_merge_over_lib() {
        // lazer's +/- writes the realm; ours writes this file (`addOrRemove`): the toggled collection survives a reload
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("sub").join("collections.json");
        let invisible = coll("id-a", "Alpha", &["x", "y"]);
        save_own_to(&file, std::slice::from_ref(&invisible));
        assert_eq!(load_own_from(&file), vec![invisible.clone()]);
        assert!(load_own_from(&dir.path().join("missing.json")).is_empty());
        std::fs::write(&file, "not json").unwrap();
        assert!(load_own_from(&file).is_empty(), "an unreadable file is none, not a panic");

        // own replaces lazer's by ID; own-only collections are kept
        let lib = vec![coll("id-a", "Alpha", &["x"]), coll("id-b", "Beta", &["z"])];
        let own = vec![invisible.clone(), coll("id-c", "Gamma", &["w"])];
        assert_eq!(merged(&lib, &own), vec![invisible, coll("id-b", "Beta", &["z"]), coll("id-c", "Gamma", &["w"])]);

        // upsert replaces by ID and adds new ones
        let mut own = vec![coll("id-a", "Alpha", &["x"])];
        upsert(&mut own, coll("id-a", "Alpha", &["x", "y"]));
        upsert(&mut own, coll("id-b", "Beta", &[]));
        assert_eq!(own, vec![coll("id-a", "Alpha", &["x", "y"]), coll("id-b", "Beta", &[])]);

        // a deletion from the manage dialog: the ID is kept and the merged list leaves the collection out,
        // while a later save of the own list does not lose it
        save_all_to(&file, &[coll("id-c", "Gamma", &["w"])], &["id-b".to_string()]);
        assert_eq!(load_deleted_from(&file), vec!["id-b".to_string()]);
        assert_eq!(applied(&lib, &load_own_from(&file), &load_deleted_from(&file)), vec![coll("id-a", "Alpha", &["x"]), coll("id-c", "Gamma", &["w"])]);
        save_own_to(&file, &[coll("id-c", "Gamma", &["w"])]);
        assert_eq!(load_deleted_from(&file), vec!["id-b".to_string()], "saving the own list keeps the deleted IDs");
    }

    /// A failed write (the temp file's path is a folder here) is reported by the save the dropdown and the
    /// manage dialog go through, and the old file — collections and tombstones — stays whole, so the caller
    /// can put its tentative UI back to what is on disk.
    #[test]
    fn a_failed_collection_save_is_reported_and_leaves_the_file_whole() {
        use osu_lazer::song_select::collections::CollectionChange;
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("collections.json");
        save_all_to(&file, &[coll("id-a", "Alpha", &["x"])], &["id-b".to_string()]);
        std::fs::create_dir(file.with_extension("json.tmp")).unwrap();

        assert!(upsert_and_save_to(&file, &coll("id-a", "Alpha", &["x", "y"])).is_err());
        assert!(apply_change_to(&file, CollectionChange::Deleted("id-a".into())).is_err());
        assert_eq!(load_own_from(&file), vec![coll("id-a", "Alpha", &["x"])], "the failed saves changed nothing on disk");
        assert_eq!(load_deleted_from(&file), vec!["id-b".to_string()], "the tombstone is untouched");

        std::fs::remove_dir(file.with_extension("json.tmp")).unwrap();
        apply_change_to(&file, CollectionChange::Deleted("id-a".into())).unwrap();
        assert!(load_own_from(&file).is_empty());
        assert_eq!(load_deleted_from(&file), vec!["id-b".to_string(), "id-a".to_string()], "the deletion joins the tombstones");
        // a recreated collection with a tombstoned ID clears its tombstone again
        apply_change_to(&file, CollectionChange::Created(coll("id-a", "Alpha again", &[]))).unwrap();
        assert_eq!(load_deleted_from(&file), vec!["id-b".to_string()]);
    }
}
