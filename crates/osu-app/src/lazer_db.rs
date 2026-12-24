//! The skins and the timing offsets of the player's lazer, read from lazer's own database (`client.realm`, through
//! `osu-library`'s temp-copy reader) so the game needs no .NET tool. When there is no database, or it cannot be read,
//! the oracle's files `reference/library/skins.json` and `offsets.json` are used as before.
//!
//! Safety: lazer's data folder is only read, and only the keys the oracle reads are taken from `game.ini` (it also
//! holds a login token, which is never read into memory beyond the line being skipped).

use osu_skin::{Skin, SkinEntry, SkinError, SkinFiles, SkinIndex};
use std::path::Path;
use std::sync::{Arc, Mutex};
use std::time::SystemTime;

/// The skins every lazer starts with, for a PC without lazer's database: lazer's own three look-alikes. Argon and
/// Triangles have no files here (their drawing is ported); Classic's files are the resources' `lazer-classic` folder.
/// Nothing is selected (the Argon look is drawn), and lazer's gameplay settings are empty (their defaults apply).
// lazer: SkinInfo.ARGON_SKIN / TRIANGLES_SKIN / CLASSIC_SKIN and the CreateInfo of ArgonSkin, TrianglesSkin, DefaultLegacySkin
pub fn builtin_index() -> SkinIndex {
    let entry = |id: &str, name: &str, class: &str| SkinEntry {
        id: id.to_string(),
        name: name.to_string(),
        creator: "team osu!".to_string(),
        protected: true,
        delete_pending: false,
        selected: false,
        class: class.to_string(),
        files: SkinFiles::default(),
    };
    SkinIndex {
        lazer_version: String::new(),
        files_root: std::path::PathBuf::new(),
        selected_skin_id: None,
        selected_skin_found: false,
        settings: Default::default(),
        skins: vec![
            entry("cffa69de-b3e3-4dee-8563-3c4f425c05d0", "osu! \"argon\" (2022)", "osu.Game.Skinning.ArgonSkin"),
            entry("2991cfd8-2140-469a-bcb9-2ec23fbce4ad", "osu! \"triangles\" (2017)", "osu.Game.Skinning.TrianglesSkin"),
            entry("81f02cd3-eec6-4865-ac23-fae26a386187", "osu! \"classic\" (2013)", "osu.Game.Skinning.DefaultLegacySkin"),
        ],
    }
}

/// The skin index of the database, in the shape `skins.json` gives.
pub fn index_from_database(d: osu_library::LazerSkins) -> SkinIndex {
    SkinIndex {
        // The database does not say which lazer wrote it; nothing reads this.
        lazer_version: String::new(),
        files_root: d.files_root,
        selected_skin_id: d.selected_skin_id,
        selected_skin_found: d.selected_skin_found,
        settings: d.settings,
        skins: d
            .skins
            .into_iter()
            .map(|s| SkinEntry {
                id: s.id,
                name: s.name,
                creator: s.creator,
                protected: s.protected,
                delete_pending: s.delete_pending,
                selected: s.selected,
                class: s.class,
                files: SkinFiles::compact(s.files),
            })
            .collect(),
    }
}

/// What a built index was made from: the file and its size and modified time. A changed file means a new index
/// (lazer writes `client.realm` while it runs; a parse of 100 000 file names is about 80 ms, so it is kept otherwise).
type Stamp = (std::path::PathBuf, u64, Option<SystemTime>);

fn stamp_of(path: &Path) -> Stamp {
    let meta = std::fs::metadata(path).ok();
    (path.to_path_buf(), meta.as_ref().map_or(0, std::fs::Metadata::len), meta.and_then(|m| m.modified().ok()))
}

/// The index read last. A play lets the file lists of the skins it does not draw go; they are read again when another skin is opened,
/// or ahead of that when the settings panel opens.
struct SkinCache(Mutex<Option<(Stamp, Arc<SkinIndex>)>>);

static SKINS: SkinCache = SkinCache(Mutex::new(None));

impl SkinCache {
    fn slot(&self) -> std::sync::MutexGuard<'_, Option<(Stamp, Arc<SkinIndex>)>> {
        self.0.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn get(&self, path: &Path, build: impl FnOnce() -> Result<SkinIndex, String>) -> Result<Arc<SkinIndex>, String> {
        let stamp = stamp_of(path);
        let mut slot = self.slot();
        if let Some((s, index)) = slot.as_ref()
            && *s == stamp
            && stamp.2.is_some()
        {
            return Ok(Arc::clone(index));
        }
        let index = Arc::new(build()?);
        *slot = Some((stamp, Arc::clone(&index)));
        Ok(index)
    }

    fn release(&self, keep: impl FnOnce(&SkinIndex) -> Option<String>) {
        if let Some((_, index)) = self.slot().as_mut() {
            let keep = keep(index);
            Arc::make_mut(index).release_files(keep.as_deref());
        }
    }

    /// Forgets an index with released lists, so that the next [`Self::get`] reads it whole. Whether it did.
    fn forget_released(&self) -> bool {
        self.slot().take_if(|(_, index)| index.has_released_files()).is_some()
    }
}

/// A play has started: keeps only the file list of the skin whose id `keep` gives.
pub(crate) fn release_skin_files(keep: impl FnOnce(&SkinIndex) -> Option<String>) {
    SKINS.release(keep);
}

/// Reads the lists [`release_skin_files`] let go again (a copy and parse of the database), if it did.
pub(crate) fn restore_skin_files() {
    if SKINS.forget_released() {
        let _ = skin_index();
    }
}

/// Opens a skin of `index`, from the index read again when this one no longer has the skin's files.
pub(crate) fn open_skin(index: &SkinIndex, entry: &SkinEntry) -> Result<Skin, String> {
    open_with(index, entry, || {
        SKINS.forget_released();
        skin_index()
    })
}

fn open_with(index: &SkinIndex, entry: &SkinEntry, whole: impl FnOnce() -> Result<Arc<SkinIndex>, String>) -> Result<Skin, String> {
    match index.open_entry(entry) {
        Err(SkinError::FilesReleased(_)) => whole()?.open(&entry.id),
        opened => opened,
    }
    .map_err(|e| e.to_string())
}

/// The skin index of this PC's lazer: its database first, else `reference/library/skins.json`.
pub fn skin_index() -> Result<Arc<SkinIndex>, String> {
    skin_index_in(osu_library::find_lazer_data_dir().as_deref())
}

/// Like [`skin_index`] with lazer's data folder given (`None`: no database, only the file). A folder without a
/// `client.realm` is the same as none.
pub fn skin_index_in(data_dir: Option<&Path>) -> Result<Arc<SkinIndex>, String> {
    let mut why = None;
    if let Some(dir) = data_dir.filter(|d| d.join("client.realm").is_file()) {
        match SKINS.get(&dir.join("client.realm"), || osu_library::read_lazer_skins(dir).map(index_from_database).map_err(|e| e.to_string())) {
            Ok(index) => return Ok(index),
            Err(e) => {
                crate::diag_warn!("skins: cannot read lazer's database ({e}); trying skins.json");
                why = Some(e);
            }
        }
    }
    match crate::paths::skin_index() {
        Ok(path) => SKINS.get(&path, || SkinIndex::load(&path).map_err(|e| e.to_string())),
        // Neither a database nor `skins.json` exists: a PC without lazer, which still has lazer's three built-in skins.
        Err(_) if why.is_none() => Ok(Arc::new(builtin_index())),
        Err(e) => Err(format!("{}; {e}", why.unwrap_or_default())),
    }
}

type SkinNamesCache = Mutex<Option<(Stamp, Vec<String>)>>;

fn cached_skin_names(cache: &SkinNamesCache, path: &Path, load: impl FnOnce() -> Result<Vec<String>, String>) -> Result<Vec<String>, String> {
    let stamp = stamp_of(path);
    let mut slot = cache.lock().unwrap_or_else(|e| e.into_inner());
    if let Some((cached, names)) = slot.as_ref()
        && *cached == stamp
        && stamp.2.is_some()
    {
        return Ok(names.clone());
    }
    let names = load()?;
    *slot = Some((stamp, names.clone()));
    Ok(names)
}

/// The dropdown only needs names. The gameplay skin loader maintains its own full index.
pub(crate) fn skin_names() -> Vec<String> {
    static DATABASE_NAMES: SkinNamesCache = Mutex::new(None);
    static JSON_NAMES: SkinNamesCache = Mutex::new(None);
    let data_dir = osu_library::find_lazer_data_dir();
    if let Some(dir) = &data_dir {
        let path = dir.join("client.realm");
        match cached_skin_names(&DATABASE_NAMES, &path, || osu_library::read_lazer_skin_names(dir).map_err(|e| e.to_string())) {
            Ok(names) => return names,
            Err(e) => crate::diag_warn!("skins: cannot read lazer's skin names ({e}); trying skins.json"),
        }
    }
    match crate::paths::skin_index() {
        Ok(path) => match cached_skin_names(&JSON_NAMES, &path, || SkinIndex::load(&path).map(names_from_index).map_err(|e| e.to_string())) {
            Ok(names) => names,
            Err(e) => {
                crate::diag_warn!("skins: {e}");
                Vec::new()
            }
        },
        Err(_) if data_dir.is_none() => names_from_index(builtin_index()),
        Err(_) => Vec::new(),
    }
}

fn names_from_index(index: SkinIndex) -> Vec<String> {
    index.skins.into_iter().map(|skin| skin.name).collect()
}

/// The same offsets as `offsets.json`, from the database.
pub fn offsets_from_database(d: &osu_library::LazerOffsets) -> crate::offsets::LazerOffsets {
    crate::offsets::LazerOffsets {
        global_ms: d.global_audio_offset_ms,
        windows_platform_ms: d.platform_offset_ms_windows,
        beatmaps: d.beatmap_user_offsets_ms.iter().map(|(md5, v)| (md5.to_ascii_lowercase(), *v)).collect(),
        online: d.set_online_offsets_ms.iter().map(|(md5, v)| (md5.to_ascii_lowercase(), *v)).collect(),
    }
}

/// Revision stamp for the files `read_lazer_offsets` reads: `client.realm`, `game.ini`, and `framework.ini`.
type OffsetsStamp = (Stamp, Stamp, Stamp);

fn offsets_stamp_of(dir: &Path) -> OffsetsStamp {
    (stamp_of(&dir.join("client.realm")), stamp_of(&dir.join("game.ini")), stamp_of(&dir.join("framework.ini")))
}

struct OffsetCache {
    db: Option<(OffsetsStamp, crate::offsets::LazerOffsets)>,
    refreshing: bool,
}

static OFFSET_CACHE: Mutex<OffsetCache> = Mutex::new(OffsetCache { db: None, refreshing: false });

fn load_json_cached() -> (crate::offsets::LazerOffsets, Option<String>) {
    static JSON_CACHE: Mutex<Option<(Stamp, crate::offsets::LazerOffsets)>> = Mutex::new(None);
    let path = match crate::paths::find("reference/library/offsets.json") {
        Ok(p) => p,
        Err(e) => return (crate::offsets::LazerOffsets::default(), Some(e)),
    };
    let stamp = stamp_of(&path);
    {
        let slot = JSON_CACHE.lock().unwrap_or_else(|e| e.into_inner());
        if let Some((s, off)) = slot.as_ref()
            && *s == stamp
            && stamp.2.is_some()
        {
            return (off.clone(), None);
        }
    }
    let (offsets, why) = crate::offsets::LazerOffsets::load_json();
    if why.is_none() {
        let mut slot = JSON_CACHE.lock().unwrap_or_else(|e| e.into_inner());
        *slot = Some((stamp, offsets.clone()));
    }
    (offsets, why)
}

/// Spawns a background thread to copy and parse `dir/client.realm` (plus `game.ini` / `framework.ini`) if no refresh
/// is already running. Never blocks the caller.
fn spawn_offsets_refresh(dir: std::path::PathBuf, stamp: OffsetsStamp) {
    struct ResetGuard;
    impl Drop for ResetGuard {
        fn drop(&mut self) {
            let mut cache = OFFSET_CACHE.lock().unwrap_or_else(|e| e.into_inner());
            cache.refreshing = false;
        }
    }
    if std::thread::Builder::new()
        .name("lazer-offsets".into())
        .spawn(move || {
            let _guard = ResetGuard;
            if let Ok(d) = osu_library::read_lazer_offsets(&dir) {
                let parsed = offsets_from_database(&d);
                let mut cache = OFFSET_CACHE.lock().unwrap_or_else(|e| e.into_inner());
                cache.db = Some((stamp, parsed));
            }
        })
        .is_err()
    {
        let mut cache = OFFSET_CACHE.lock().unwrap_or_else(|e| e.into_inner());
        cache.refreshing = false;
    }
}

/// Starts loading lazer's offsets on a background thread so song picks hit the cache immediately.
pub fn warm_offsets() {
    warm_offsets_in(osu_library::find_lazer_data_dir().as_deref());
}

/// Like [`warm_offsets`] with lazer's data folder given.
pub fn warm_offsets_in(data_dir: Option<&Path>) {
    let Some(dir) = data_dir.filter(|d| d.join("client.realm").is_file()) else {
        return;
    };
    let stamp = offsets_stamp_of(dir);
    let mut cache = OFFSET_CACHE.lock().unwrap_or_else(|e| e.into_inner());
    if cache.refreshing {
        return;
    }
    if let Some((s, _)) = cache.db.as_ref()
        && *s == stamp
        && stamp.0.2.is_some()
    {
        return;
    }
    cache.refreshing = true;
    drop(cache);
    spawn_offsets_refresh(dir.to_path_buf(), stamp);
}

/// Non-blocking offset lookup for song picks on the window thread: returns cached database offsets when present,
/// refreshes off-thread if `client.realm` / `game.ini` / `framework.ini` changed or the cache is cold, and falls back
/// to `reference/library/offsets.json` while a cold refresh runs. Never copies `client.realm` or sleeps on the caller.
pub fn lazer_offsets_cached() -> (crate::offsets::LazerOffsets, Option<String>) {
    lazer_offsets_cached_in(osu_library::find_lazer_data_dir().as_deref())
}

/// Like [`lazer_offsets_cached`] with lazer's data folder given.
pub fn lazer_offsets_cached_in(data_dir: Option<&Path>) -> (crate::offsets::LazerOffsets, Option<String>) {
    if let Some(dir) = data_dir.filter(|d| d.join("client.realm").is_file()) {
        let stamp = offsets_stamp_of(dir);
        let mut cache = OFFSET_CACHE.lock().unwrap_or_else(|e| e.into_inner());
        let cached = match cache.db.as_ref() {
            Some((s, off)) if *s == stamp && stamp.0.2.is_some() => return (off.clone(), None),
            Some((s, off)) if s.0.0 == stamp.0.0 => Some(off.clone()),
            _ => None,
        };
        if !cache.refreshing {
            cache.refreshing = true;
            drop(cache);
            spawn_offsets_refresh(dir.to_path_buf(), stamp);
        } else {
            drop(cache);
        }
        if let Some(off) = cached {
            return (off, None);
        }
        let (fallback, why) = load_json_cached();
        let note = why.map(|j| format!("lazer offsets loading in background; {j}"));
        return (fallback, note);
    }
    load_json_cached()
}

/// The offsets of this PC's lazer: its database first, else `reference/library/offsets.json`. The second value says
/// why there are none (or why the database was not used and the file was).
pub fn lazer_offsets() -> (crate::offsets::LazerOffsets, Option<String>) {
    lazer_offsets_in(osu_library::find_lazer_data_dir().as_deref())
}

/// Like [`lazer_offsets`] with lazer's data folder given.
pub fn lazer_offsets_in(data_dir: Option<&Path>) -> (crate::offsets::LazerOffsets, Option<String>) {
    let mut why = None;
    if let Some(dir) = data_dir.filter(|d| d.join("client.realm").is_file()) {
        let stamp = offsets_stamp_of(dir);
        {
            let cache = OFFSET_CACHE.lock().unwrap_or_else(|e| e.into_inner());
            if let Some((s, off)) = cache.db.as_ref()
                && *s == stamp
                && stamp.0.2.is_some()
            {
                return (off.clone(), None);
            }
        }
        match osu_library::read_lazer_offsets(dir) {
            Ok(d) => {
                let off = offsets_from_database(&d);
                let mut cache = OFFSET_CACHE.lock().unwrap_or_else(|e| e.into_inner());
                cache.db = Some((stamp, off.clone()));
                return (off, None);
            }
            Err(e) => why = Some(format!("cannot read lazer's database: {e}")),
        }
    }
    let (offsets, json_why) = load_json_cached();
    let note = match (why, json_why) {
        (_, None) => None,
        (Some(w), Some(j)) => Some(format!("{w}; {j}")),
        (None, Some(j)) => Some(j),
    };
    (offsets, note)
}

#[cfg(test)]
#[path = "../tests/it/skin_release_tests.rs"]
mod skin_release_tests;

#[cfg(test)]
mod tests {
    include!(concat!(env!("CARGO_MANIFEST_DIR"), "/../../tools/test-support/skip.rs"));
    use super::*;

    #[test]
    fn skin_dropdown_names_refresh_when_source_changes() {
        let temp = tempfile::tempdir().unwrap();
        let path = temp.path().join("skin-names");
        let cache = Mutex::new(None);
        let read = || cached_skin_names(&cache, &path, || {
            std::fs::read_to_string(&path).map(|name| vec![name]).map_err(|e| e.to_string())
        });

        std::fs::write(&path, "first").unwrap();
        assert_eq!(read().unwrap(), ["first"]);
        assert_eq!(cached_skin_names(&cache, &path, || panic!("unchanged source")).unwrap(), ["first"]);
        std::fs::write(&path, "second skin").unwrap();
        assert_eq!(read().unwrap(), ["second skin"]);
    }

    /// The index made from the database is the index `skins.json` gives, entry by entry.
    #[test]
    #[cfg_attr(not(windows), ignore = "needs the user's lazer data folder (client.realm), which only exists on the Windows PC; without it the test's skipped! guard fails")]
    fn the_database_index_equals_the_oracle_index() {
        let Some(dir) = osu_library::find_lazer_data_dir() else {
            skipped!("no lazer data folder");
            return;
        };
        let json = std::env::var_os("OSU_REALM_ORACLE_SKINS")
            .map_or_else(osu_skin::SkinIndex::default_path, std::path::PathBuf::from);
        if !json.is_file() {
            skipped!("no {}", json.display());
            return;
        }
        let want = SkinIndex::load_with_cache(&json, None).expect("skins.json loads");
        let got = index_from_database(osu_library::read_lazer_skins(&dir).expect("the database is read"));
        assert_eq!(want.selected_skin_id, got.selected_skin_id);
        assert_eq!(want.selected_skin_found, got.selected_skin_found);
        assert_eq!(want.skins.len(), got.skins.len());
        let (mut files, mut bad) = (0, Vec::new());
        for (w, g) in want.skins.iter().zip(&got.skins) {
            let same = (&w.id, &w.name, &w.creator, w.protected, w.delete_pending, w.selected, &w.class)
                == (&g.id, &g.name, &g.creator, g.protected, g.delete_pending, g.selected, &g.class)
                && w.files.iter().eq(g.files.iter());
            files += g.files.len();
            if !same {
                bad.push(w.name.clone());
            }
        }
        // serde_json without `float_roundtrip` may differ from the exact value in the last bit; the exact compare
        // is in osu-library's tests.
        assert_eq!(want.settings.keys().collect::<Vec<_>>(), got.settings.keys().collect::<Vec<_>>());
        for (k, w) in &want.settings {
            let g = &got.settings[k];
            match (w.as_f64(), g.as_f64()) {
                (Some(a), Some(b)) => assert!((a - b).abs() <= 1e-12 * a.abs().max(1.0), "{k}: {a} vs {b}"),
                _ => assert_eq!(w, g, "{k}"),
            }
        }
        eprintln!("compared {} skins, {files} files, {} settings: {} skins differ", got.skins.len(), got.settings.len(), bad.len());
        assert!(bad.is_empty(), "skins that differ: {bad:?}");
        assert_eq!(got.selected().map(|s| s.id.clone()), want.selected().map(|s| s.id.clone()));
    }

    /// The offsets made from the database are the ones `offsets.json` gives.
    #[test]
    #[cfg_attr(not(windows), ignore = "needs the user's lazer data folder (client.realm), which only exists on the Windows PC; without it the test's skipped! guard fails")]
    fn the_database_offsets_equal_the_oracle_offsets() {
        let Some(dir) = osu_library::find_lazer_data_dir() else {
            skipped!("no lazer data folder");
            return;
        };
        let json = std::env::var_os("OSU_REALM_ORACLE_OFFSETS")
            .map_or_else(|| crate::paths::find("reference/library/offsets.json").unwrap_or_default(), std::path::PathBuf::from);
        let Ok(text) = std::fs::read_to_string(&json) else {
            skipped!("no {}", json.display());
            return;
        };
        let want = crate::offsets::LazerOffsets::from_json(&serde_json::from_str(&text).unwrap()).unwrap();
        let got = offsets_from_database(&osu_library::read_lazer_offsets(&dir).expect("the database is read"));
        assert_eq!(want.global_ms.to_bits(), got.global_ms.to_bits());
        assert_eq!(want.windows_platform_ms.to_bits(), got.windows_platform_ms.to_bits());
        assert_eq!(want.beatmaps.len(), got.beatmaps.len());
        for (md5, w) in &want.beatmaps {
            // serde_json without `float_roundtrip` may be one bit off in the file's text.
            let g = got.beatmaps.get(md5).unwrap_or_else(|| panic!("no offset for {md5}"));
            assert!((w - g).abs() <= 1e-12 * w.abs().max(1.0), "{md5}: {w} vs {g}");
        }
        eprintln!("offsets: global {} platform {} {} per-map", got.global_ms, got.windows_platform_ms, got.beatmaps.len());
    }

    /// A database that cannot be read is no reason to lose the offsets and skins the files have, and it is said why.
    #[test]
    fn an_unreadable_database_falls_back_to_the_files() {
        let tmp = tempfile::tempdir().unwrap();
        std::fs::write(tmp.path().join("client.realm"), vec![7u8; 4096]).unwrap();
        let (got, _) = lazer_offsets_in(Some(tmp.path()));
        let (files, files_why) = lazer_offsets_in(None);
        assert_eq!(got, files, "the same offsets as the file");
        if files_why.is_none() {
            let index = skin_index_in(Some(tmp.path())).expect("skins.json is there when offsets.json is");
            assert!(!index.skins.is_empty());
        }
        assert_eq!(std::fs::read(tmp.path().join("client.realm")).unwrap(), vec![7u8; 4096], "the source is untouched");
    }

    #[test]
    fn a_folder_without_a_database_uses_the_files() {
        let tmp = tempfile::tempdir().unwrap();
        let (a, _) = lazer_offsets_in(Some(tmp.path()));
        let (b, _) = lazer_offsets_in(None);
        assert_eq!(a, b);
    }

    #[test]
    fn cached_offsets_never_block_on_an_unreadable_database() {
        let tmp = tempfile::tempdir().unwrap();
        std::fs::write(tmp.path().join("client.realm"), vec![7u8; 4096]).unwrap();
        let t0 = std::time::Instant::now();
        let (got, _) = lazer_offsets_cached_in(Some(tmp.path()));
        let elapsed_ms = t0.elapsed().as_secs_f64() * 1000.0;
        assert!(elapsed_ms < 100.0, "non-blocking lookup took {elapsed_ms:.1} ms");
        let (files, _) = lazer_offsets_in(None);
        assert_eq!(got, files);
    }
}

#[cfg(test)]
mod online_offset_tests {
    use super::*;

    /// A set's `OnlineOffset` (a synthetic value: lazer 2026.1203.0's database has no such column) reaches the clock's fixed offset.
    #[test]
    fn the_online_offset_of_a_set_is_carried_into_the_clock() {
        let mut d = osu_library::LazerOffsets {
            global_audio_offset_ms: 0.0,
            global_audio_offset_in_game_ini: false,
            adjust_beatmap_offset_automatically: false,
            audio_use_experimental_wasapi: true,
            platform_offset_ms_windows: -10.0,
            beatmap_count: 1,
            beatmaps_with_user_settings: 0,
            online_offset_available: true,
            beatmap_user_offsets_ms: Default::default(),
            set_online_offsets_ms: Default::default(),
        };
        d.set_online_offsets_ms.insert("ABCDEF".into(), 6.0);
        let o = offsets_from_database(&d);
        assert_eq!(o.online_clock_offset("abcdef"), -6.0);
        assert_eq!(o.online_clock_offset("other"), 0.0);
    }
}
