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
