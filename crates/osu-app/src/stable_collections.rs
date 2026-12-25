//! The collections of the player's osu! stable install (`<install>\collection.db`), shown beside lazers
//! collections and osu-rs's own with no import step: song select's collection filter and manage dialog, the
//! panel menu and the results screen's collection button all read the one list [`crate::lazer_select::current_collections`]
//! builds, and this module makes stable's collections part of its base.
//!
//! The file is read once per run, off the window thread ([`start`]), and opened for reading only; nothing is
//! ever written to the stable folder. Lazers collections and stable's are merged by name exactly as lazers
//! legacy importer merges an imported `collection.db` into its database: a stable collection whose name equals
//! a lazer one's gains only the hashes that one lacks and keeps its ID, any other is added as a new collection
//! (see [`base_collections`]). Edits made here (rename, delete, add or remove a map) are saved only in
//! osu-rs's own collections file, exactly as edits of a lazer collection are today
//! ([`crate::own_collections::apply_change`]); a deleted stable collection stays deleted across restarts and a
//! renamed one keeps its new name, because its ID below is derived from its name alone.
//!
//! lazer: `LegacyCollectionImporter.cs` `LegacyCollectionImporter.importCollections` (the merge by name, ported
//! in `osu_library::merge_stable_collections`)

use osu_lazer::song_select::data::CollectionInfo;
use osu_library::StableCollection;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, Once};

/// The `collection.db` of the stable install at `install` (directly in the install folder).
pub fn collection_db_in(install: &Path) -> PathBuf {
    install.join("collection.db")
}

/// The stable collections of the install at `install`, read in place; a missing or unreadable file is none
/// (no error is shown for it), and a damaged one yields the collections completed before the damage, exactly as
/// lazers own read does (`osu_library::read_stable_collections`).
pub fn load_from_install(install: &Path) -> Vec<StableCollection> {
    osu_library::read_stable_collections(&collection_db_in(install)).unwrap_or_default()
}

/// The ID of a stable-only collection: derived from its name alone, verbatim after a `stable:` prefix, so the
/// same stable collection gets the same ID on every run and every distinct name a distinct ID (no hash, so no
/// collisions to reason about). Lazers IDs are GUID-shaped and osu-rs own created IDs are GUID-shaped too
/// (`osu_lazer::song_select::collections`), so this namespace never meets either. Because the ID comes from
/// the stable name, a rename or deletion recorded in osu-rs own file under this ID keeps applying after a
/// restart: the renamed copy stands in for the base entry by ID, and the tombstone of a deleted one leaves
/// the base entry out.
pub fn stable_id(name: &str) -> String {
    format!("stable:{name}")
}

/// Lazers collections with `stable` merged in by name, as lazers importer merges an imported `collection.db`
/// (`osu_library::merge_stable_collections`): a same-named stable collection adds only the hashes the lazer
/// one lacks and keeps the lazer collection's ID; a stable-only one is appended with [`stable_id`]. Hashes of
/// maps that are not in the library stay in the collection, as in a lazer collection; they simply match no
/// difficulty in the counts and filters.
// lazer: LegacyCollectionImporter.cs LegacyCollectionImporter.importCollections
pub fn base_collections(lib: &[CollectionInfo], stable: &[StableCollection]) -> Vec<CollectionInfo> {
    let mut merged: Vec<StableCollection> = lib
        .iter()
        .map(|c| StableCollection { name: c.name.clone(), md5s: c.md5s.clone() })
        .collect();
    osu_library::merge_stable_collections(&mut merged, stable.to_vec());
    // `merge_stable_collections` only mutates the entries it found and appends the rest, so the first
    // `lib.len()` entries are lazers collections in their own order and keep their IDs (even when two lazer
    // collections share a name); everything after them is stable-only.
    merged
        .into_iter()
        .enumerate()
        .map(|(i, c)| {
            let id = lib.get(i).map_or_else(|| stable_id(&c.name), |l| l.id.clone());
            CollectionInfo { id, name: c.name, md5s: c.md5s }
        })
        .collect()
}

/// The stable collections read at startup, once per run. Empty until [`start`]s background read lands (and
/// forever in a test build, which reads nothing): song select then starts without them and updates when they
/// arrive, because publishing them bumps the own-collections version the open dropdown watches.
static CACHE: Mutex<Vec<StableCollection>> = Mutex::new(Vec::new());

/// The stable collections read so far this run (see the cache above).
pub fn cached() -> Vec<StableCollection> {
    CACHE.lock().unwrap_or_else(|e| e.into_inner()).clone()
}

/// Keeps `collections` as the run's stable collections and tells any open song select to re-read its list
/// (the same external-change version Maintenance's bulk delete bumps).
fn publish(collections: Vec<StableCollection>) {
    *CACHE.lock().unwrap_or_else(|e| e.into_inner()) = collections;
    crate::own_collections::note_own_collections_changed_externally();
}

/// Reads `<stable install>\collection.db` once per run on a thread of its own, so song select never waits for
/// it; when the read lands the collection list updates behind the open screen (see [`publish`]). Test builds
/// read nothing, and neither does a run on a named index (`--index`: tests and fakes, as for stable's Songs
/// folder in [`crate::loader::stable_songs_dir`]). No stable install, no `collection.db` or a damaged one is
/// not an error shown to the player: the collections that could be read are used. The file is only ever opened
/// for reading.
pub fn start(args: &crate::args::Args) {
    if crate::settings::built_for_tests() || args.index.is_some() || crate::edition::pure() {
        return;
    }
    static ONCE: Once = Once::new();
    ONCE.call_once(|| {
        let _ = std::thread::Builder::new().name("stable-collections".into()).spawn(|| {
            let Some(install) = crate::stable::install() else { return };
            let path = collection_db_in(install);
            let t = std::time::Instant::now();
            match osu_library::read_stable_collections(&path) {
                Ok(collections) => {
                    crate::say!("stable collections: {} collection(s) read in {:.0} ms", collections.len(), t.elapsed().as_secs_f64() * 1000.0);
                    publish(collections);
                }
                Err(e) => crate::diag_warn!("stable collections: cannot read {}: {e}", path.display()),
            }
        });
    });
}
