//! osu-rs's own collections: the collection memberships its song select changed with the collection dropdown's
//! +/- buttons, kept in `collections.json` beside its settings file.
//!
//! Lazer's collections are read from its library index (read-only); a membership change copies that collection
//! into this file, and an own collection with the same ID stands in its place here. Lazer's files are never written.
//!
//! lazer: osu.Game/Collections/BeatmapCollection.cs BeatmapCollection (ID, Name, BeatmapMD5Hashes),
//! osu.Game/Screens/Select/CollectionDropdown.cs DrawableCollectionMenuItem.addOrRemove (there: the realm write)

use osu_lazer::song_select::data::CollectionInfo;
use std::path::{Path, PathBuf};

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

/// Writes osu-rs's own collections to `path`.
pub fn save_own_to(path: &Path, collections: &[CollectionInfo]) {
    if let Some(dir) = path.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    let v = serde_json::json!({"collections": collections.iter().map(|c| serde_json::json!({"id": c.id, "name": c.name, "md5s": c.md5s})).collect::<Vec<_>>()});
    // through a temporary file, so a failed write (a full disk) leaves the old file whole
    let tmp = path.with_extension("json.tmp");
    if let Err(e) = std::fs::write(&tmp, v.to_string()).and_then(|()| std::fs::rename(&tmp, path)) {
        let _ = std::fs::remove_file(&tmp);
        crate::diag_warn!("own collections: {e}");
    }
}

/// osu-rs's own collections.
pub fn load_own() -> Vec<CollectionInfo> {
    own_file().map(|p| load_own_from(&p)).unwrap_or_default()
}

/// Replaces the collection with `collection`'s ID in `own`, or adds it.
pub fn upsert(own: &mut Vec<CollectionInfo>, collection: CollectionInfo) {
    if let Some(slot) = own.iter_mut().find(|c| c.id == collection.id) {
        *slot = collection;
    } else {
        own.push(collection);
    }
}

/// Saves one changed collection among osu-rs's own (the +/- button's whole new membership).
pub fn upsert_and_save(collection: &CollectionInfo) {
    if crate::settings::built_for_tests() {
        return;
    }
    let Some(path) = own_file() else { return };
    let mut own = load_own_from(&path);
    upsert(&mut own, collection.clone());
    save_own_to(&path, &own);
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
    }
}
