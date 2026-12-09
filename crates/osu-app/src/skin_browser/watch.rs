//! The system-browser mode of "Browse skins": the player downloads in their own browser, and the game picks up the new `.osk` /
//! `.osz` file from the Downloads folder by itself (the `.osk` file association belongs to another program on many PCs, so a
//! double click would open that one). Files stay in Downloads; the import copies, like a dropped file.
//!
//! [`Tracker`] holds the rules (pure, tested in `tests/it/skin_browser.rs`); [`Watcher`] polls the folder on a thread of its own.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant, SystemTime};

/// A file is imported once its size has not changed for this long.
pub const STABLE_FOR: Duration = Duration::from_secs(1);
/// The watch ends this long after the browser was opened (or opened again).
pub const WATCH_FOR: Duration = Duration::from_secs(15 * 60);
const POLL: Duration = Duration::from_millis(300);
/// Names browsers give a download that is still coming in.
const PARTIAL: [&str; 6] = ["crdownload", "part", "tmp", "download", "partial", "opdownload"];

/// True for a finished-looking `.osk` / `.osz` name: right extension, not a partial-download name (`x.osk.crdownload`,
/// `x.osk.part` and the like end in another extension, so they fail the first test; the list is a second guard).
pub fn counts(path: &Path) -> bool {
    let ext = path.extension().and_then(|e| e.to_str()).map(str::to_ascii_lowercase);
    if !matches!(ext.as_deref(), Some("osk" | "osz")) {
        return false;
    }
    let name = path.file_name().and_then(|n| n.to_str()).map(str::to_ascii_lowercase).unwrap_or_default();
    !PARTIAL.iter().any(|p| name.contains(&format!(".{p}")))
}

/// One file of the folder listing: path, size, last write.
pub type Entry = (PathBuf, u64, Option<SystemTime>);

/// Decides which files in a folder are new, finished downloads. Feed it listings with [`Tracker::observe`].
pub struct Tracker {
    /// What was in the folder before the browser opened: the same file with the same size and time is not new.
    before: HashMap<PathBuf, (u64, Option<SystemTime>)>,
    /// New files still growing: last size and when it was first seen at that size.
    waiting: HashMap<PathBuf, (u64, Instant)>,
    done: HashSet<PathBuf>,
}

impl Tracker {
    /// `listing`: the folder as it is when the browser opens.
    pub fn new(listing: &[Entry]) -> Self {
        Tracker { before: listing.iter().map(|(p, n, t)| (p.clone(), (*n, *t))).collect(), waiting: HashMap::new(), done: HashSet::new() }
    }

    /// The files that are now ready to import, each returned once in all: new since the start, a skin or beatmap name, not empty,
    /// and the same size for [`STABLE_FOR`].
    pub fn observe(&mut self, now: Instant, listing: &[Entry]) -> Vec<PathBuf> {
        let mut ready = Vec::new();
        let present: HashSet<&PathBuf> = listing.iter().map(|e| &e.0).collect();
        self.waiting.retain(|p, _| present.contains(p)); // renamed or deleted: the wait starts again if it comes back
        for (path, len, time) in listing {
            if !counts(path) || self.done.contains(path) || self.before.get(path) == Some(&(*len, *time)) {
                continue;
            }
            let entry = self.waiting.entry(path.clone()).or_insert((*len, now));
            if entry.0 != *len {
                *entry = (*len, now);
            }
            if *len > 0 && now.saturating_duration_since(entry.1) >= STABLE_FOR {
                self.waiting.remove(path);
                self.done.insert(path.clone());
                ready.push(path.clone());
            }
        }
        ready
    }
}

/// The folder's files (no subfolders), skipping what cannot be read.
pub fn list(dir: &Path) -> Vec<Entry> {
    std::fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|e| {
            let m = e.metadata().ok().filter(|m| m.is_file())?;
            Some((e.path(), m.len(), m.modified().ok()))
        })
        .collect()
}

struct Shared {
    ready: Mutex<Vec<PathBuf>>,
    stop: AtomicBool,
    until: Mutex<Instant>,
}

/// Polls a folder on a thread of its own; dropping it stops the thread.
pub struct Watcher {
    shared: Arc<Shared>,
}

impl Watcher {
    /// Starts watching `dir`. `None` when no thread could be started.
    pub fn start(dir: PathBuf) -> Option<Watcher> {
        let shared = Arc::new(Shared { ready: Mutex::new(Vec::new()), stop: AtomicBool::new(false), until: Mutex::new(Instant::now() + WATCH_FOR) });
        let s = shared.clone();
        std::thread::Builder::new()
            .name("downloads-watch".into())
            .spawn(move || {
                let mut tracker = Tracker::new(&list(&dir));
                loop {
                    std::thread::sleep(POLL);
                    let until = *s.until.lock().unwrap_or_else(|e| e.into_inner());
                    if s.stop.load(Ordering::SeqCst) || Instant::now() >= until {
                        s.stop.store(true, Ordering::SeqCst);
                        return;
                    }
                    let ready = tracker.observe(Instant::now(), &list(&dir));
                    if !ready.is_empty() {
                        s.ready.lock().unwrap_or_else(|e| e.into_inner()).extend(ready);
                    }
                }
            })
            .ok()?;
        Some(Watcher { shared })
    }

    /// True while the thread still runs (it ends after [`WATCH_FOR`]).
    pub fn is_running(&self) -> bool {
        !self.shared.stop.load(Ordering::SeqCst)
    }

    /// Browse was pressed again: the watch runs [`WATCH_FOR`] from now.
    pub fn extend(&self) {
        *self.shared.until.lock().unwrap_or_else(|e| e.into_inner()) = Instant::now() + WATCH_FOR;
    }

    /// The files that finished downloading since the last call.
    pub fn take_ready(&self) -> Vec<PathBuf> {
        std::mem::take(&mut *self.shared.ready.lock().unwrap_or_else(|e| e.into_inner()))
    }
}

impl Drop for Watcher {
    fn drop(&mut self) {
        self.shared.stop.store(true, Ordering::SeqCst);
    }
}

/// The user's Downloads folder.
pub fn downloads_folder() -> Option<PathBuf> {
    #[cfg(windows)]
    {
        use windows::Win32::System::Com::CoTaskMemFree;
        use windows::Win32::UI::Shell::{FOLDERID_Downloads, KF_FLAG_DEFAULT, SHGetKnownFolderPath};
        // SAFETY: the returned string is read once and freed with `CoTaskMemFree`, as the API requires.
        unsafe {
            let p = SHGetKnownFolderPath(&FOLDERID_Downloads, KF_FLAG_DEFAULT, None).ok()?;
            let dir = p.to_string().ok().map(PathBuf::from);
            CoTaskMemFree(Some(p.as_ptr() as *const _));
            dir
        }
    }
    #[cfg(not(windows))]
    std::env::var_os("HOME").map(|h| PathBuf::from(h).join("Downloads"))
}
