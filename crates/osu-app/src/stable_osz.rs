//! `.osz` files that osu! stable has downloaded into its Songs folder but not extracted yet (stable does that on its next
//! run). The song list cannot see them, so each one is offered once to the normal import ([`crate::dropped`]), which
//! unpacks a copy into this program's own songs folder. Stable's folder is only read.
//!
//! "Once": the files already offered are kept in a small ledger next to the settings file, one line per file
//! (`name<TAB>size<TAB>modified seconds`), so a file is not imported again on every start. A file that changes is new.

use std::collections::HashSet;
use std::path::{Path, PathBuf};

fn key_of(p: &Path) -> Option<String> {
    let m = std::fs::metadata(p).ok()?;
    let secs = m.modified().ok()?.duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs());
    Some(format!("{}\t{}\t{secs}", p.file_name()?.to_string_lossy().to_lowercase(), m.len()))
}

/// The `.osz` files directly inside `songs` that the ledger at `ledger` does not list yet.
pub fn pending(songs: &Path, ledger: &Path) -> Vec<PathBuf> {
    let seen: HashSet<String> = std::fs::read_to_string(ledger).map(|s| s.lines().map(str::to_owned).collect()).unwrap_or_default();
    let Ok(rd) = std::fs::read_dir(songs) else { return Vec::new() };
    let mut out: Vec<PathBuf> = rd
        .flatten()
        .filter(|e| e.file_type().is_ok_and(|t| t.is_file()))
        .map(|e| e.path())
        .filter(|p| crate::dropped::kind_of(p) == crate::dropped::Kind::Beatmap)
        .filter(|p| key_of(p).is_some_and(|k| !seen.contains(&k)))
        .collect();
    out.sort();
    out
}

/// Adds `files` to the ledger. A ledger that cannot be written only means the files are offered again next start.
pub fn mark(ledger: &Path, files: &[PathBuf]) {
    use std::io::Write;
    if let Some(dir) = ledger.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(ledger) else { return };
    for p in files {
        if let Some(k) = key_of(p) {
            let _ = writeln!(f, "{k}");
        }
    }
}

/// The ledger: `stable-osz-seen.txt` next to the settings file.
pub fn ledger_path() -> Option<PathBuf> {
    crate::settings::file_path().and_then(|f| f.parent().map(|d| d.join("stable-osz-seen.txt")))
}

/// At start-up: offers the not-yet-extracted `.osz` files of stable's Songs folder to the import, once each. Returns how many.
pub fn offer_new(songs: &Path, ledger: &Path, args: &crate::args::Args) -> usize {
    let files = pending(songs, ledger);
    mark(ledger, &files);
    for f in &files {
        crate::dropped::drop_file(f.clone(), args);
    }
    files.len()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_osz_is_offered_once_and_stable_is_left_alone() {
        let tmp = tempfile::tempdir().unwrap();
        let songs = tmp.path().join("Songs");
        std::fs::create_dir_all(songs.join("1 Extracted Set")).unwrap();
        std::fs::write(songs.join("1 Extracted Set").join("inner.osz"), b"x").unwrap();
        std::fs::write(songs.join("2 New Set.osz"), b"aaa").unwrap();
        std::fs::write(songs.join("3 Other.OSZ"), b"bb").unwrap();
        std::fs::write(songs.join("notes.txt"), b"c").unwrap();
        let ledger = tmp.path().join("cfg").join("stable-osz-seen.txt");
        let first = pending(&songs, &ledger);
        let names: Vec<_> = first.iter().map(|p| p.file_name().unwrap().to_string_lossy().into_owned()).collect();
        assert_eq!(names, ["2 New Set.osz", "3 Other.OSZ"], "top level .osz only");
        mark(&ledger, &first);
        assert!(pending(&songs, &ledger).is_empty(), "not offered again");
        // a new file, and a file whose size changed, are offered
        std::fs::write(songs.join("4 Later.osz"), b"d").unwrap();
        std::fs::write(songs.join("2 New Set.osz"), b"aaaa").unwrap();
        assert_eq!(pending(&songs, &ledger).len(), 2);
        // stable's files are untouched
        assert_eq!(std::fs::read(songs.join("3 Other.OSZ")).unwrap(), b"bb");
    }
}
