//! The skins and the timing offsets of the player's lazer, read from lazer's own database (`client.realm`, through
//! `osu-library`'s temp-copy reader) so the game needs no .NET tool. When there is no database, or it cannot be read,
//! the oracle's files `reference/library/skins.json` and `offsets.json` are used as before.
//!
//! Safety: lazer's data folder is only read, and only the keys the oracle reads are taken from `game.ini` (it also
//! holds a login token, which is never read into memory beyond the line being skipped).

use osu_skin::{SkinEntry, SkinFiles, SkinIndex};
use std::path::Path;
use std::sync::{Arc, Mutex};
use std::time::SystemTime;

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
                files: SkinFiles::Owned(s.files),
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

fn cached(path: &Path, build: impl FnOnce() -> Result<SkinIndex, String>) -> Result<Arc<SkinIndex>, String> {
    static CACHE: Mutex<Option<(Stamp, Arc<SkinIndex>)>> = Mutex::new(None);
    let stamp = stamp_of(path);
    let mut slot = CACHE.lock().unwrap_or_else(|e| e.into_inner());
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

/// The skin index of this PC's lazer: its database first, else `reference/library/skins.json`.
pub fn skin_index() -> Result<Arc<SkinIndex>, String> {
    skin_index_in(osu_library::find_lazer_data_dir().as_deref())
}

/// Like [`skin_index`] with lazer's data folder given (`None`: no database, only the file). A folder without a
/// `client.realm` is the same as none.
pub fn skin_index_in(data_dir: Option<&Path>) -> Result<Arc<SkinIndex>, String> {
    let mut why = None;
    if let Some(dir) = data_dir.filter(|d| d.join("client.realm").is_file()) {
        match cached(&dir.join("client.realm"), || osu_library::read_lazer_skins(dir).map(index_from_database).map_err(|e| e.to_string())) {
            Ok(index) => return Ok(index),
            Err(e) => {
                crate::diag_warn!("skins: cannot read lazer's database ({e}); trying skins.json");
                why = Some(e);
            }
        }
    }
    match crate::paths::skin_index() {
        Ok(path) => cached(&path, || SkinIndex::load(&path).map_err(|e| e.to_string())),
        Err(e) => Err(match why {
            Some(w) => format!("{w}; {e}"),
            None => e,
        }),
    }
}

/// The same offsets as `offsets.json`, from the database.
pub fn offsets_from_database(d: &osu_library::LazerOffsets) -> crate::offsets::LazerOffsets {
    crate::offsets::LazerOffsets {
        global_ms: d.global_audio_offset_ms,
        platform_ms: d.platform_offset_ms_windows,
        beatmaps: d.beatmap_user_offsets_ms.iter().map(|(md5, v)| (md5.to_ascii_lowercase(), *v)).collect(),
        online: d.set_online_offsets_ms.iter().map(|(md5, v)| (md5.to_ascii_lowercase(), *v)).collect(),
    }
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
        match osu_library::read_lazer_offsets(dir) {
            Ok(d) => return (offsets_from_database(&d), None),
            Err(e) => why = Some(format!("cannot read lazer's database: {e}")),
        }
    }
    let (offsets, json_why) = crate::offsets::LazerOffsets::load_json();
    let note = match (why, json_why) {
        (_, None) => None,
        (Some(w), Some(j)) => Some(format!("{w}; {j}")),
        (None, Some(j)) => Some(j),
    };
    (offsets, note)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The index made from the database is the index `skins.json` gives, entry by entry.
    #[test]
    fn the_database_index_equals_the_oracle_index() {
        let Some(dir) = osu_library::find_lazer_data_dir() else {
            eprintln!("skipped: no lazer data folder");
            return;
        };
        let json = std::env::var_os("OSU_REALM_ORACLE_SKINS")
            .map_or_else(osu_skin::SkinIndex::default_path, std::path::PathBuf::from);
        if !json.is_file() {
            eprintln!("skipped: no {}", json.display());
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
    fn the_database_offsets_equal_the_oracle_offsets() {
        let Some(dir) = osu_library::find_lazer_data_dir() else {
            eprintln!("skipped: no lazer data folder");
            return;
        };
        let json = std::env::var_os("OSU_REALM_ORACLE_OFFSETS")
            .map_or_else(|| crate::paths::find("reference/library/offsets.json").unwrap_or_default(), std::path::PathBuf::from);
        let Ok(text) = std::fs::read_to_string(&json) else {
            eprintln!("skipped: no {}", json.display());
            return;
        };
        let want = crate::offsets::LazerOffsets::from_json(&serde_json::from_str(&text).unwrap()).unwrap();
        let got = offsets_from_database(&osu_library::read_lazer_offsets(&dir).expect("the database is read"));
        assert_eq!(want.global_ms.to_bits(), got.global_ms.to_bits());
        assert_eq!(want.platform_ms.to_bits(), got.platform_ms.to_bits());
        assert_eq!(want.beatmaps.len(), got.beatmaps.len());
        for (md5, w) in &want.beatmaps {
            // serde_json without `float_roundtrip` may be one bit off in the file's text.
            let g = got.beatmaps.get(md5).unwrap_or_else(|| panic!("no offset for {md5}"));
            assert!((w - g).abs() <= 1e-12 * w.abs().max(1.0), "{md5}: {w} vs {g}");
        }
        eprintln!("offsets: global {} platform {} {} per-map", got.global_ms, got.platform_ms, got.beatmaps.len());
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
