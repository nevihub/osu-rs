//! lazer's data folder: finding it, and reading its `client.realm` through a temporary copy.
//!
//! SAFETY: the user's lazer data is read-only. `client.realm` is opened for reading only (sharing with a running
//! lazer), copied into a fresh folder under the system temp folder, and that copy is what [`crate::realm`] reads.
//! The copy and its folder are removed afterwards; nothing under the data folder is created, changed or locked.

use crate::lazer::Loaded;
use crate::{realm, LibraryError};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};

const REALM_FILE: &str = "client.realm";

/// A copy of `client.realm` in its own temporary folder, removed when dropped. Only the file and the folder this
/// value created are removed, never recursively.
struct TempCopy {
    dir: PathBuf,
    file: PathBuf,
}

impl TempCopy {
    fn make(src: &Path) -> std::io::Result<Self> {
        let nanos = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_nanos());
        let dir = std::env::temp_dir().join(format!("osu-rs-realm-{}-{nanos:x}", std::process::id()));
        // `create_dir` (not `_all`) fails when the folder exists, so a copy never lands in someone else's folder.
        std::fs::create_dir(&dir)?;
        let file = dir.join(REALM_FILE);
        let copy = TempCopy { dir, file };
        // Rust opens files on Windows with all share modes, so a running lazer is not disturbed.
        let mut from = std::fs::File::open(src)?;
        let mut to = std::fs::File::create(&copy.file)?;
        // A big buffer: `io::copy` moves 8 KiB at a time here, which is slow for a database of tens of MB.
        let mut buf = vec![0u8; 4 << 20];
        loop {
            let n = from.read(&mut buf)?;
            if n == 0 {
                break;
            }
            to.write_all(&buf[..n])?;
        }
        Ok(copy)
    }
}

impl Drop for TempCopy {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.file);
        let _ = std::fs::remove_dir(&self.dir);
    }
}

/// How often the copy is made again when it does not parse (lazer may have committed while the file was copied).
const ATTEMPTS: usize = 3;

/// The bytes of `dir/client.realm`, read from a temporary copy (the copy is removed before this returns).
pub(crate) fn snapshot(dir: &Path) -> Result<Vec<u8>, LibraryError> {
    let src = dir.join(REALM_FILE);
    let copy = TempCopy::make(&src).map_err(|e| LibraryError::io(&src, e))?;
    let mut bytes = Vec::new();
    std::fs::File::open(&copy.file).and_then(|mut f| f.read_to_end(&mut bytes)).map_err(|e| LibraryError::io(&copy.file, e))?;
    Ok(bytes)
}

/// Reads the library of the lazer data folder `dir`.
pub(crate) fn load(dir: &Path) -> Result<Loaded, LibraryError> {
    let src = dir.join(REALM_FILE);
    let mut last = None;
    for attempt in 0..ATTEMPTS {
        let bytes = snapshot(dir)?;
        match realm::read(&bytes) {
            Ok(lib) => return Ok(Loaded { root: dir.join("files"), sets: lib.sets, collections: lib.collections }),
            Err(e) => {
                last = Some(e);
                if attempt + 1 < ATTEMPTS {
                    std::thread::sleep(std::time::Duration::from_millis(150));
                }
            }
        }
    }
    let reason = last.map_or_else(|| "unknown error".to_string(), |e| e.to_string());
    Err(LibraryError::Realm { path: src, reason })
}

/// lazer's default data folder: `%APPDATA%\osu` on Windows, `~/Library/Application Support/osu` on macOS,
/// `$XDG_DATA_HOME/osu` or `~/.local/share/osu` elsewhere.
fn default_data_dir() -> Option<PathBuf> {
    if cfg!(windows) {
        return std::env::var_os("APPDATA").map(|a| PathBuf::from(a).join("osu"));
    }
    if cfg!(target_os = "macos") {
        return std::env::var_os("HOME").map(|h| PathBuf::from(h).join("Library").join("Application Support").join("osu"));
    }
    if let Some(x) = std::env::var_os("XDG_DATA_HOME").filter(|x| !x.is_empty()) {
        return Some(PathBuf::from(x).join("osu"));
    }
    std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".local").join("share").join("osu"))
}

/// The custom data folder lazer was told to use: `FullPath = <folder>` in `storage.ini` of the default folder
/// (lazer: osu.Game/Configuration/StorageConfigManager.cs, osu.Game/IO/OsuStorage.cs).
fn custom_path(default_dir: &Path) -> Option<PathBuf> {
    let text = std::fs::read_to_string(default_dir.join("storage.ini")).ok()?;
    text.lines().find_map(|line| {
        let (k, v) = line.split_once('=')?;
        let v = v.trim();
        (k.trim() == "FullPath" && !v.is_empty()).then(|| PathBuf::from(v))
    })
}

/// The lazer data folder that holds a `client.realm`, given lazer's default folder `default_dir`: the custom folder
/// named by its `storage.ini` when that has a `client.realm`, else `default_dir` itself when it has one.
pub fn lazer_data_dir_in(default_dir: &Path) -> Option<PathBuf> {
    if let Some(c) = custom_path(default_dir)
        && c.join(REALM_FILE).is_file()
    {
        return Some(c);
    }
    default_dir.join(REALM_FILE).is_file().then(|| default_dir.to_path_buf())
}

/// The folder of this PC's lazer data (`client.realm` and `files/`): a custom location from `storage.ini` or the
/// default one. `None` when lazer has not been run here. Nothing is opened but `storage.ini` and the folder listing.
pub fn find_lazer_data_dir() -> Option<PathBuf> {
    lazer_data_dir_in(&default_data_dir()?)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::lazer::load_index;

    fn copies_here() -> usize {
        let prefix = format!("osu-rs-realm-{}-", std::process::id());
        std::fs::read_dir(std::env::temp_dir())
            .unwrap()
            .filter(|e| e.as_ref().is_ok_and(|e| e.file_name().to_string_lossy().starts_with(&prefix)))
            .count()
    }

    #[test]
    fn storage_ini_names_a_custom_folder_only_when_it_holds_a_database() {
        let tmp = tempfile::tempdir().unwrap();
        let default = tmp.path().join("osu");
        let custom = tmp.path().join("elsewhere");
        std::fs::create_dir_all(&default).unwrap();
        std::fs::create_dir_all(&custom).unwrap();
        assert_eq!(lazer_data_dir_in(&default), None, "no database anywhere");
        std::fs::write(default.join("client.realm"), b"x").unwrap();
        assert_eq!(lazer_data_dir_in(&default), Some(default.clone()));
        std::fs::write(default.join("storage.ini"), format!("FullPath = {}\r\n", custom.display())).unwrap();
        assert_eq!(lazer_data_dir_in(&default), Some(default.clone()), "the custom folder has no database yet");
        std::fs::write(custom.join("client.realm"), b"y").unwrap();
        assert_eq!(lazer_data_dir_in(&default), Some(custom.clone()));
        std::fs::write(default.join("storage.ini"), "FullPath = \n").unwrap();
        assert_eq!(lazer_data_dir_in(&default), Some(default), "an empty FullPath means the default folder");
    }

    #[test]
    fn a_file_that_is_not_a_realm_is_an_error_and_the_copy_is_gone() {
        let tmp = tempfile::tempdir().unwrap();
        std::fs::write(tmp.path().join("client.realm"), vec![7u8; 4096]).unwrap();
        let e = load(tmp.path()).err().expect("not a realm file");
        assert!(matches!(e, LibraryError::Realm { .. }), "{e}");
        assert_eq!(copies_here(), 0, "the temporary copy is removed");
        assert_eq!(std::fs::read(tmp.path().join("client.realm")).unwrap(), vec![7u8; 4096], "the source is untouched");
    }

    /// A damaged file is an error or a different library, never a panic or a runaway allocation: the real file cut short
    /// at many lengths and with bytes overwritten at many places.
    #[test]
    fn a_damaged_database_does_not_panic() {
        let Some(data) = std::env::var_os("OSU_REALM_ORACLE_DATA").map(PathBuf::from).or_else(find_lazer_data_dir) else {
            eprintln!("skipped: no lazer data folder");
            return;
        };
        let good = snapshot(&data).expect("snapshot");
        assert!(realm::read(&good).is_ok());
        let mut failed = 0usize;
        for i in 0..32u64 {
            let cut = (good.len() as u64 * i / 32) as usize;
            failed += usize::from(realm::read(&good[..cut]).is_err());
        }
        // A tiny xorshift: the same damage on every run.
        let mut x = 0x9E37_79B9_7F4A_7C15u64;
        let mut next = move || {
            x ^= x << 13;
            x ^= x >> 7;
            x ^= x << 17;
            x
        };
        let mut bad = good.clone();
        for round in 0..100 {
            let n = 1 + (next() % 8) as usize;
            let saved: Vec<(usize, u8)> = (0..n)
                .map(|_| {
                    // Half the damage lands in the first 8 MB (the structure), half anywhere.
                    let span = if next() % 2 == 0 { good.len().min(8 << 20) } else { good.len() };
                    let at = (next() % span as u64) as usize;
                    let old = bad[at];
                    bad[at] = (next() & 0xFF) as u8;
                    (at, old)
                })
                .collect();
            failed += usize::from(realm::read(&bad).is_err());
            for (at, old) in saved.into_iter().rev() {
                bad[at] = old;
            }
            assert_eq!(bad[..4096], good[..4096], "round {round}");
        }
        eprintln!("damaged reads that were errors: {failed} of 132");
        assert!(failed > 0, "the damage never mattered: the test proves nothing");
    }

    /// PROVEN against the oracle: the pure-Rust reader of this PC's `client.realm` gives exactly what the C# tool wrote to
    /// `reference/library/index.json` from the same database. Skipped (with a message) when either is missing: both are
    /// local data. `OSU_REALM_ORACLE_INDEX` names a freshly written index elsewhere, `OSU_REALM_ORACLE_DATA` another
    /// data folder.
    #[test]
    fn matches_the_oracle_index_field_by_field() {
        let index = std::env::var_os("OSU_REALM_ORACLE_INDEX")
            .map_or_else(|| Path::new(env!("CARGO_MANIFEST_DIR")).join("../../reference/library/index.json"), PathBuf::from);
        let data = std::env::var_os("OSU_REALM_ORACLE_DATA").map(PathBuf::from).or_else(find_lazer_data_dir);
        let Some(data) = data.filter(|_| index.is_file()) else {
            eprintln!("skipped: no lazer data folder or no {}", index.display());
            return;
        };
        let want = load_index(&index).expect("the oracle index loads");
        let t = std::time::Instant::now();
        let got = load(&data).expect("the Rust reader loads client.realm");
        eprintln!("realm read: {} sets in {:.1} ms", got.sets.len(), t.elapsed().as_secs_f64() * 1000.0);

        let mut mismatches: Vec<String> = Vec::new();
        let mut count = 0usize;
        let mut note = |s: String| {
            count += 1;
            if mismatches.len() < 50 {
                mismatches.push(s);
            }
        };
        if want.sets.len() != got.sets.len() {
            note(format!("set count: oracle {} rust {}", want.sets.len(), got.sets.len()));
        }
        for (i, (w, g)) in want.sets.iter().zip(&got.sets).enumerate() {
            macro_rules! cmp {
                ($f:ident) => {
                    if w.$f != g.$f {
                        note(format!("set {i} ({:?}) {}: oracle {:?} rust {:?}", w.title, stringify!($f), w.$f, g.$f));
                    }
                };
            }
            cmp!(title);
            cmp!(artist);
            cmp!(creator);
            cmp!(online_id);
            cmp!(date_added_ms);
            cmp!(files);
            if w.difficulties.len() != g.difficulties.len() {
                note(format!("set {i} difficulty count: oracle {} rust {}", w.difficulties.len(), g.difficulties.len()));
            }
            for (j, (wd, gd)) in w.difficulties.iter().zip(&g.difficulties).enumerate() {
                macro_rules! dcmp {
                    ($f:ident) => {
                        // Compared as debug text: the doubles are bit-exact (shortest round-trip text) and NaN equals NaN.
                        if format!("{:?}", wd.$f) != format!("{:?}", gd.$f) {
                            note(format!("set {i} diff {j} ({:?}) {}: oracle {:?} rust {:?}", wd.name, stringify!($f), wd.$f, gd.$f));
                        }
                    };
                }
                dcmp!(name);
                dcmp!(audio_file);
                dcmp!(background_file);
                dcmp!(length_ms);
                dcmp!(bpm);
                dcmp!(star_rating);
                dcmp!(md5);
                dcmp!(last_played_ms);
                dcmp!(preview_time_ms);
                dcmp!(osu_ref);
            }
        }
        if want.collections != got.collections {
            note(format!("collections: oracle {:?} rust {:?}", want.collections, got.collections));
        }
        if want.root != got.root {
            eprintln!("note: files root differs: oracle {:?} rust {:?}", want.root, got.root);
        }
        let diffs: usize = got.sets.iter().map(|s| s.difficulties.len()).sum();
        eprintln!("compared {} sets, {diffs} difficulties, {} collections: {count} mismatches", got.sets.len(), got.collections.len());
        assert_eq!(count, 0, "{count} mismatches, first ones:\n{}", mismatches.join("\n"));
    }
}
