//! Files dropped on the window: `.osz` beatmap sets go into this program's songs folder and show up in the song list
//! without a restart; `.osk` skins go into this program's skins folder and show up in the skin picker.
//!
//! The work runs on a thread so the window never stops: a short wait gathers the files of one drop (winit sends one
//! event per file), the songs folder gets the sets, and the library is opened again with them (the same way the
//! stable scan hands over a new library, see [`crate::loader::take_fresh_library`]). [`take`] hands the result to the
//! window thread once, with the line to show the player.

use crate::args::Args;
use osu_library::Library;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

/// What one batch of dropped files did.
pub struct Outcome {
    /// The library with the new sets and the song menu's model of it; `None` when no set was added.
    pub library: Option<(Library, osu_menu::PreparedModel)>,
    /// What to tell the player.
    pub message: String,
    /// A skin was added: the skin names for the settings overlay's list, read on the worker.
    pub skin_names: Option<Vec<String>>,
}

/// Files waiting for the worker: dropped files and the skin browser's finished downloads, paths only (nothing is opened here).
static QUEUE: Mutex<Vec<PathBuf>> = Mutex::new(Vec::new());
/// Held by the import worker for a whole round (its batching wait included) and by the downloads clear for its whole scan, so a
/// file is never deleted between being queued and being read.
pub static IO: Mutex<()> = Mutex::new(());
static RUNNING: AtomicBool = AtomicBool::new(false);
static DONE: Mutex<Vec<Outcome>> = Mutex::new(Vec::new());

/// True while files wait for the worker or a batch is being imported.
pub fn busy() -> bool {
    RUNNING.load(Ordering::SeqCst) || !QUEUE.lock().unwrap_or_else(|e| e.into_inner()).is_empty()
}

/// True while `p` waits in the import queue.
pub fn is_queued(p: &Path) -> bool {
    QUEUE.lock().unwrap_or_else(|e| e.into_inner()).iter().any(|q| q == p)
}

/// What a dropped file is, by its extension.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Beatmap,
    Skin,
    Other,
}

pub fn kind_of(p: &Path) -> Kind {
    match p.extension().and_then(|e| e.to_str()).map(str::to_ascii_lowercase).as_deref() {
        Some("osz") => Kind::Beatmap,
        Some("osk") => Kind::Skin,
        _ => Kind::Other,
    }
}

/// A file was dropped on the window, or the skin browser finished a download. Starts the import thread when none runs.
pub fn drop_file(path: PathBuf, args: &Args) {
    QUEUE.lock().unwrap_or_else(|e| e.into_inner()).push(path);
    if RUNNING.swap(true, Ordering::SeqCst) {
        return;
    }
    let args = args.clone();
    let spawned = std::thread::Builder::new().name("drop-import".into()).spawn(move || {
        loop {
            let _io = IO.lock().unwrap_or_else(|e| e.into_inner());
            // The other files of the same drop arrive within a few milliseconds.
            std::thread::sleep(Duration::from_millis(250));
            let batch = std::mem::take(&mut *QUEUE.lock().unwrap_or_else(|e| e.into_inner()));
            if batch.is_empty() {
                RUNNING.store(false, Ordering::SeqCst);
                // A file that came in between the last look and the flag going down starts the next round.
                let more = !QUEUE.lock().unwrap_or_else(|e| e.into_inner()).is_empty();
                if more && RUNNING.compare_exchange(false, true, Ordering::SeqCst, Ordering::SeqCst).is_ok() {
                    continue;
                }
                return;
            }
            let outcome = import_batch(batch, &args);
            DONE.lock().unwrap_or_else(|e| e.into_inner()).push(outcome);
        }
    });
    if spawned.is_err() {
        RUNNING.store(false, Ordering::SeqCst);
        DONE.lock().unwrap_or_else(|e| e.into_inner()).push(Outcome { library: None, message: "Cannot import: no thread could be started".into(), skin_names: None });
    }
}

/// One round of the worker: a file queued twice (the same path, any letter case) is imported once.
fn import_batch(mut batch: Vec<PathBuf>, args: &Args) -> Outcome {
    let mut seen = std::collections::HashSet::new();
    batch.retain(|p| seen.insert(p.to_string_lossy().replace('/', "\\").to_lowercase()));
    import_all(&batch, || crate::loader::open_library(args), crate::own_skins::dir().as_deref())
}

/// The finished import, once. Poll it from the window thread.
pub fn take() -> Option<Outcome> {
    let mut d = DONE.lock().unwrap_or_else(|e| e.into_inner());
    if d.is_empty() { None } else { Some(d.remove(0)) }
}

/// Imports `files`: skins into `skins_dir`, sets into the songs folder through a freshly opened library.
pub fn import_all(files: &[PathBuf], open_library: impl FnOnce() -> Result<Library, String>, skins_dir: Option<&Path>) -> Outcome {
    let mut notes: Vec<String> = Vec::new();
    let mut skins = Vec::new();
    for f in files.iter().filter(|f| kind_of(f) == Kind::Skin) {
        match skins_dir {
            Some(dir) => match crate::own_skins::import_osk(f, dir) {
                Ok(name) => skins.push(name),
                Err(e) => notes.push(e),
            },
            None => notes.push("cannot import a skin: no app-data folder is set".into()),
        }
    }
    let sets: Vec<&PathBuf> = files.iter().filter(|f| kind_of(f) == Kind::Beatmap).collect();
    let mut library = None;
    let mut added = 0usize;
    if !sets.is_empty() {
        match open_library() {
            Ok(mut lib) => {
                for s in &sets {
                    match lib.import_osz(s) {
                        Ok(_) => added += 1,
                        Err(e) => notes.push(format!("{}: {e}", s.file_name().map_or_else(|| s.display().to_string(), |n| n.to_string_lossy().into_owned()))),
                    }
                }
                if added > 0 {
                    let model = osu_menu::PreparedModel::new(&lib);
                    library = Some((lib, model));
                }
            }
            Err(e) => notes.push(e),
        }
    }
    let others = files.iter().filter(|f| kind_of(f) == Kind::Other).count();
    if others > 0 {
        notes.push(format!("{others} dropped file{} ignored: only .osz and .osk files are imported", if others == 1 { " was" } else { "s were" }));
    }
    let mut parts = Vec::new();
    if added > 0 {
        parts.push(format!("Imported {added} beatmap set{}", if added == 1 { "" } else { "s" }));
    }
    if !skins.is_empty() {
        parts.push(format!("Imported skin{} {}", if skins.len() == 1 { "" } else { "s" }, skins.join(", ")));
    }
    parts.extend(notes);
    let message = if parts.is_empty() { "Nothing to import".to_string() } else { parts.join(". ") };
    Outcome { library, message, skin_names: (!skins.is_empty()).then(crate::settings::skin_names) }
}

#[cfg(test)]
mod tests;
