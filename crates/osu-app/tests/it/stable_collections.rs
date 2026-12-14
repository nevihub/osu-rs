//! osu! stable's `collection.db` collections in the app's list, beside lazers and osu-rs own: merged by name
//! into the base list, edits saved only in osu-rs own file, the stable file never written. The parser itself
//! (hand-written byte fixtures, truncated files) is proved in `osu-library`'s `stable_collections` tests; here
//! the `collection.db` files are hand-built from the same format (little-endian int32s; per string a 0x0b
//! marker, a plain byte length for these short strings and the UTF-8 bytes) in a fake stable folder, and paths
//! are passed in explicitly (tests share one process: no environment variables are touched).
use osu_app::own_collections::{applied, apply_change_to, load_deleted_from, load_own_from};
use osu_app::stable_collections::{base_collections, load_from_install, stable_id};
use osu_lazer::song_select::collections::CollectionChange;
use osu_lazer::song_select::data::CollectionInfo;
use std::path::{Path, PathBuf};

fn coll(id: &str, name: &str, md5s: &[&str]) -> CollectionInfo {
    CollectionInfo { id: id.into(), name: name.into(), md5s: md5s.iter().map(|s| s.to_string()).collect() }
}

/// A `collection.db` holding `collections` (name, md5s), built byte by byte from the format above.
fn db_bytes(collections: &[(&str, &[&str])]) -> Vec<u8> {
    fn put_string(out: &mut Vec<u8>, s: &str) {
        assert!(s.len() < 128, "one-byte length only in this fixture builder");
        out.push(0x0b);
        out.push(s.len() as u8);
        out.extend_from_slice(s.as_bytes());
    }
    let mut out = Vec::new();
    out.extend_from_slice(&1i32.to_le_bytes()); // version (ignored)
    out.extend_from_slice(&(collections.len() as i32).to_le_bytes());
    for (name, md5s) in collections {
        put_string(&mut out, name);
        out.extend_from_slice(&(md5s.len() as i32).to_le_bytes());
        for md5 in *md5s {
            put_string(&mut out, md5);
        }
    }
    out
}

/// A fake stable install folder in `dir` holding `collection.db` with `bytes` (or none when `None`).
fn fake_stable(dir: &Path, bytes: Option<&[u8]>) -> PathBuf {
    let install = dir.join("stable");
    std::fs::create_dir_all(&install).unwrap();
    if let Some(bytes) = bytes {
        std::fs::write(install.join("collection.db"), bytes).unwrap();
    }
    install
}

/// The list the UI sees: lazers collections with stable's merged in by name, osu-rs own over them by ID and
/// its deletions left out (exactly `lazer_select::current_collections` over an explicit stable folder).
fn shown(lib: &[CollectionInfo], install: &Path, own_file: &Path) -> Vec<CollectionInfo> {
    applied(&base_collections(lib, &load_from_install(install)), &load_own_from(own_file), &load_deleted_from(own_file))
}

#[test]
fn a_stable_only_collection_appears_with_its_maps() {
    let dir = tempfile::tempdir().unwrap();
    // "unknown" is the hash of no map in any library: it stays in the collection, as in lazers.
    let install = fake_stable(dir.path(), Some(&db_bytes(&[("Practice", &["m1", "unknown"]), ("Empty", &[])])));
    let own = dir.path().join("collections.json");
    let got = shown(&[coll("laz-1", "Favourites", &["m1"])], &install, &own);
    assert_eq!(
        got,
        vec![
            coll("laz-1", "Favourites", &["m1"]),
            coll(&stable_id("Practice"), "Practice", &["m1", "unknown"]),
            coll(&stable_id("Empty"), "Empty", &[]),
        ]
    );
    // The ID comes from the name alone: same on every run, distinct per name.
    assert_eq!(stable_id("Practice"), "stable:Practice");
    assert_ne!(stable_id("Practice"), stable_id("Empty"));
}

#[test]
fn a_same_named_lazer_collection_gains_the_missing_hashes_and_keeps_its_id() {
    let dir = tempfile::tempdir().unwrap();
    let install = fake_stable(
        dir.path(),
        Some(&db_bytes(&[("Favourites", &["b", "a", "d"]), ("Practice", &["c"])])),
    );
    let own = dir.path().join("collections.json");
    let lib = vec![coll("laz-1", "Favourites", &["a", "c"]), coll("laz-2", "HR practice", &["c"])];
    // "a" is already held; "b" and "d" join in stable's order, after lazers own hashes.
    assert_eq!(
        shown(&lib, &install, &own),
        vec![
            coll("laz-1", "Favourites", &["a", "c", "b", "d"]),
            coll("laz-2", "HR practice", &["c"]),
            coll(&stable_id("Practice"), "Practice", &["c"]),
        ]
    );
}

#[test]
fn two_lazer_collections_with_one_name_keep_their_own_ids() {
    let dir = tempfile::tempdir().unwrap();
    let install = fake_stable(dir.path(), Some(&db_bytes(&[("Dup", &["b"])])));
    let own = dir.path().join("collections.json");
    let lib = vec![coll("laz-1", "Dup", &["a"]), coll("laz-2", "Dup", &["z"])];
    // The stable hashes merge into the first collection of that name (lazers importer's first match); the
    // second keeps its own ID and hashes, so neither stands in for the other.
    assert_eq!(shown(&lib, &install, &own), vec![coll("laz-1", "Dup", &["a", "b"]), coll("laz-2", "Dup", &["z"])]);
}

#[test]
fn delete_then_reload_keeps_it_deleted() {
    let dir = tempfile::tempdir().unwrap();
    let install = fake_stable(
        dir.path(),
        Some(&db_bytes(&[("Practice", &["m1"]), ("Favourites", &["b"])])),
    );
    let own = dir.path().join("collections.json");
    let lib = vec![coll("laz-1", "Favourites", &["a"])];
    assert_eq!(shown(&lib, &install, &own).len(), 2);

    // Deleting the stable-only collection: its name-only ID is tombstoned in osu-rs own file, so the next
    // run (the stable file re-read) does not bring it back.
    apply_change_to(&own, CollectionChange::Deleted(stable_id("Practice"))).unwrap();
    assert_eq!(load_deleted_from(&own), vec![stable_id("Practice")]);
    assert_eq!(shown(&lib, &install, &own), vec![coll("laz-1", "Favourites", &["a", "b"])]);

    // Deleting the same-named lazer collection keeps the merged collection (and its stable hashes) deleted.
    apply_change_to(&own, CollectionChange::Deleted("laz-1".into())).unwrap();
    assert!(shown(&lib, &install, &own).is_empty());
}

#[test]
fn rename_then_reload_keeps_the_new_name_without_a_duplicate() {
    let dir = tempfile::tempdir().unwrap();
    let install = fake_stable(dir.path(), Some(&db_bytes(&[("Practice", &["m1", "m2"])])));
    let own = dir.path().join("collections.json");
    let renamed = coll(&stable_id("Practice"), "Training", &["m1", "m2"]);
    apply_change_to(&own, CollectionChange::Renamed(renamed.clone())).unwrap();
    // Reloaded against the unchanged stable file: the own copy stands in for the stable entry by ID, so the
    // collection appears once, under its new name, and never again as "Practice".
    assert_eq!(shown(&[], &install, &own), vec![renamed]);
}

#[test]
fn adding_a_map_saves_in_the_own_file_and_the_stable_file_is_unchanged() {
    let dir = tempfile::tempdir().unwrap();
    let bytes = db_bytes(&[("Practice", &["m1"])]);
    let install = fake_stable(dir.path(), Some(&bytes));
    let own = dir.path().join("collections.json");
    let before = std::fs::read(install.join("collection.db")).unwrap();
    assert_eq!(before, bytes);

    let toggled = coll(&stable_id("Practice"), "Practice", &["m1", "m2"]);
    apply_change_to(&own, CollectionChange::Toggled(toggled.clone())).unwrap();

    // The change lives in osu-rs own file and survives a reload over the unchanged stable base...
    assert_eq!(load_own_from(&own), vec![toggled.clone()]);
    assert_eq!(shown(&[], &install, &own), vec![toggled]);
    // ...and stable's file was only ever read.
    assert_eq!(std::fs::read(install.join("collection.db")).unwrap(), before);
    assert_eq!(load_from_install(&install)[0].md5s, ["m1"]);
}

#[test]
fn missing_empty_and_truncated_collection_db() {
    let dir = tempfile::tempdir().unwrap();
    let own = dir.path().join("collections.json");
    let lib = vec![coll("laz-1", "Favourites", &["a"])];

    // No collection.db at all, and an empty one: lazers collections are all there is, no error.
    let missing = fake_stable(&dir.path().join("a"), None);
    assert_eq!(shown(&lib, &missing, &own), lib);
    let empty = fake_stable(&dir.path().join("b"), Some(b""));
    assert_eq!(shown(&lib, &empty, &own), lib);

    // Truncated mid-second-collection (hand-written bytes, cut inside its name): the completed first
    // collection survives, the half-read one does not, and nothing errors.
    let truncated: &[u8] = b"\x01\x00\x00\x00\x02\x00\x00\x00\x0b\x03One\x01\x00\x00\x00\x0b\x02ab\x0b\x05Sec";
    let cut = fake_stable(&dir.path().join("c"), Some(truncated));
    assert_eq!(shown(&lib, &cut, &own), vec![coll("laz-1", "Favourites", &["a"]), coll(&stable_id("One"), "One", &["ab"])]);
}
