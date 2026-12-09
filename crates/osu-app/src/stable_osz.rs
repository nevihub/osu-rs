//! `.osz` files that osu! stable has downloaded into its Songs folder but not extracted yet (stable does that on its next
//! run). The song list cannot see them, so each one is imported into this program's own songs folder. Stable's
//! folder is only read.
//!
//! "Once": the files already imported are kept in a small ledger next to the settings file, one line per file
//! (`name<TAB>size<TAB>modified seconds`), so a file is not imported again on every start. A file that changes is
//! new. A file is recorded only after its import succeeded: quitting before it ran, or a locked or broken file,
//! means it is offered again on the next start.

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

/// Offers each pending `.osz` to `import_one`, recording a file in the ledger only after
/// `import_one` succeeded for it. A failure is left pending for the next start. Returns how
/// many were imported.
pub fn offer_new_with(songs: &Path, ledger: &Path, mut import_one: impl FnMut(&Path) -> Result<(), String>) -> usize {
    let mut imported = 0;
    for f in pending(songs, ledger) {
        match import_one(&f) {
            Ok(()) => {
                mark(ledger, std::slice::from_ref(&f));
                imported += 1;
            }
            Err(e) => eprintln!("stable songs: {} was not imported, so it will be offered again: {e}", f.display()),
        }
    }
    imported
}

/// At start-up: imports the not-yet-extracted `.osz` files of stable's Songs folder, once each
/// (see [`offer_new_with`]), then has the library reopened in the background so the menu lists the
/// new sets without a restart. Returns how many were imported.
pub fn offer_new(songs: &Path, ledger: &Path, args: &crate::args::Args) -> usize {
    if pending(songs, ledger).is_empty() {
        return 0;
    }
    // Serialised with dropped-file imports and downloads (the same lock the drop worker holds).
    let _io = crate::dropped::IO.lock().unwrap_or_else(|e| e.into_inner());
    let mut lib = match crate::loader::open_library(args) {
        Ok(lib) => lib,
        Err(e) => {
            eprintln!("stable songs: the library could not be opened, so no .osz was imported: {e}");
            return 0;
        }
    };
    let mut any = false;
    let imported = offer_new_with(songs, ledger, |f| match lib.import_osz(f) {
        Ok(_) => {
            any = true;
            Ok(())
        }
        Err(e) => Err(e.to_string()),
    });
    drop(_io);
    if any {
        crate::loader::reopen_in_background(args);
    }
    imported
}
