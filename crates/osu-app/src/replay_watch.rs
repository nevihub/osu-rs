//! Replay folder watcher, app side (osu-rs only, a practice tool): the polling thread and the
//! launch a found replay opens. The headless watcher itself — the folder poll, the MD5
//! lookups — is osu-practice's `replay_watch`, re-exported here.
//!
//! The player points the game at one folder (for example stable's `Replays`
//! folder or the folder lazer exports to). While the game sits in the main
//! menu or song select, a new `.osr` file that appears there is offered as a
//! notification ("click to watch"); clicking it opens the replay on the
//! matching map. A replay whose map is not in the library is reported as
//! such and opens nothing. Off by default (no folder set, no thread).
//!
//! The folder is only ever read, never written. Polling is `std::fs` on a
//! worker thread about once a second (the same shape as the dropped-file
//! importer and the updater: the work runs off the frame path and the window
//! thread takes the finished events once), and never while a play runs.

use osu_library::Library;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

pub use osu_practice::replay_watch::{difficulty_for_md5, title_for_md5, Event, Found, Watcher, POLL_INTERVAL_MS};

/// What starts the replay file at `path` on its map in `lib`: the file's own
/// mods and speed, the file as the input (the road a saved score's replay
/// takes in `menu_screen::replay_launch`). A replay whose map is not in the
/// library is refused here, so nothing opens for it.
pub fn launch_for(lib: &Library, path: &Path) -> Result<crate::screen_flow::Launch, String> {
    let osr = crate::replays::read(path)?;
    let difficulty = difficulty_for_md5(lib, &osr.beatmap_md5).ok_or_else(|| format!("{}: its map is not in your library", path.display()))?;
    let setup = crate::replays::setup_of(&osr)?;
    Ok(crate::screen_flow::Launch {
        difficulty,
        rate: setup.mods.rate,
        mods: setup.mods,
        extras: setup.extras,
        auto: false,
        replay: Some(path.to_path_buf()),
        quick_restart: false,
    })
}

// ---- the background thread --------------------------------------------------------

/// The running watcher: a thread polling the folder about once a second
/// (never while `paused`, which the window thread sets during a play) and
/// the events it has finished, taken once by the window thread.
pub struct Handle {
    events: Arc<Mutex<Vec<Event>>>,
    paused: Arc<AtomicBool>,
    stop: Arc<AtomicBool>,
    lib: Arc<Mutex<Option<Arc<Library>>>>,
}

impl Handle {
    /// Starts the polling thread for `folder`, matching replay MD5s against
    /// `lib` (the window thread hands over a newer library with [`Handle::set_lib`]).
    /// `None` when no thread could be started; the caller says so loudly.
    pub fn start(folder: PathBuf, lib: Option<Arc<Library>>) -> Option<Self> {
        let events = Arc::new(Mutex::new(Vec::new()));
        let paused = Arc::new(AtomicBool::new(false));
        let stop = Arc::new(AtomicBool::new(false));
        let slot = Arc::new(Mutex::new(lib));
        let (ev, pa, st, lb) = (Arc::clone(&events), Arc::clone(&paused), Arc::clone(&stop), Arc::clone(&slot));
        let spawned = std::thread::Builder::new().name("replay-watch".into()).spawn(move || {
            let mut watcher = Watcher::new(folder);
            let started = Instant::now();
            while !st.load(Ordering::SeqCst) {
                std::thread::sleep(Duration::from_millis(POLL_INTERVAL_MS));
                if st.load(Ordering::SeqCst) || pa.load(Ordering::SeqCst) {
                    continue;
                }
                let lookup = |md5: &str| -> Option<String> {
                    let guard = lb.lock().unwrap_or_else(|e| e.into_inner());
                    guard.as_deref().and_then(|l| title_for_md5(l, md5))
                };
                let now_ms = started.elapsed().as_millis().min(u64::MAX as u128) as u64;
                for event in watcher.poll(now_ms, &lookup) {
                    ev.lock().unwrap_or_else(|e| e.into_inner()).push(event);
                }
            }
        });
        spawned.ok()?;
        Some(Handle { events, paused, stop, lib: slot })
    }

    /// Hands the watcher the library now in force (its MD5 matching follows it).
    pub fn set_lib(&self, lib: Arc<Library>) {
        *self.lib.lock().unwrap_or_else(|e| e.into_inner()) = Some(lib);
    }

    /// Whether polling is paused (a play is running: no folder reads then).
    pub fn set_paused(&self, paused: bool) {
        self.paused.store(paused, Ordering::SeqCst);
    }

    /// The finished events since the last call. Poll it from the window thread.
    pub fn take(&self) -> Vec<Event> {
        std::mem::take(&mut *self.events.lock().unwrap_or_else(|e| e.into_inner()))
    }
}

impl Drop for Handle {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::SeqCst);
    }
}
