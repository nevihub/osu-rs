//! The replay folder watcher's background thread (the poll itself is [`crate::replay_watch`]).
use crate::replay_watch::{title_for_md5, Event, Watcher, POLL_INTERVAL_MS};
use osu_library::Library;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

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
