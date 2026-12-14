//! Replay folder watcher (osu-rs only, a practice tool; the idea is from the
//! "Rewind" replay analyzer, MIT — ideas only, no code copied).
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
//! A file is reported only once its size has been the same on two polls in a
//! row and it parses as a replay, so a half-written file is never opened.
//! An unreadable folder or a broken file yields one error event, never a
//! panic and never a per-frame retry.

use osu_library::{DifficultyRef, Library, SetId};
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

/// How often the folder is looked at, in ms of the watcher's clock.
pub const POLL_INTERVAL_MS: u64 = 1000;

/// One new replay found in the folder.
#[derive(Clone, Debug, PartialEq)]
pub struct Found {
    pub path: PathBuf,
    pub username: String,
    pub beatmap_md5: String,
    /// "Artist - Title [Difficulty]" of the matching library difficulty;
    /// `None` when no difficulty in the library has this replay's MD5.
    pub title: Option<String>,
}

impl Found {
    /// The notification line for this replay.
    pub fn notification_text(&self) -> String {
        match &self.title {
            // The map is known: the player can click through to watch it.
            Some(title) => format!("New replay: {} on {title} - click to watch", self.username),
            None => format!("New replay: {} - its map is not in your library", self.username),
        }
    }
}

/// What one poll turned up. `Error` is shown once (the watcher does not
/// repeat it while the same problem lasts).
#[derive(Clone, Debug, PartialEq)]
pub enum Event {
    Found(Box<Found>),
    Error(String),
}

/// The headless watcher: a folder, the set of files already dealt with, and
/// the size each still-pending file had at its last poll. `poll` is driven
/// by the caller's clock (a fake one in tests).
pub struct Watcher {
    folder: PathBuf,
    seen: HashSet<PathBuf>,
    pending: HashMap<PathBuf, u64>,
    seeded: bool,
    folder_error_shown: bool,
    last_poll_ms: Option<u64>,
}

impl Watcher {
    pub fn new(folder: impl Into<PathBuf>) -> Self {
        Watcher { folder: folder.into(), seen: HashSet::new(), pending: HashMap::new(), seeded: false, folder_error_shown: false, last_poll_ms: None }
    }

    pub fn folder(&self) -> &Path {
        &self.folder
    }

    /// The files already seeded, reported or refused.
    pub fn seen(&self) -> &HashSet<PathBuf> {
        &self.seen
    }

    /// Looks at the folder once (at most once per [`POLL_INTERVAL_MS`] of
    /// `now_ms`). `lookup` maps a beatmap MD5 to "Artist - Title
    /// [Difficulty]", or `None` when the map is not in the library.
    pub fn poll(&mut self, now_ms: u64, lookup: &dyn Fn(&str) -> Option<String>) -> Vec<Event> {
        if self.last_poll_ms.is_some_and(|last| now_ms < last.saturating_add(POLL_INTERVAL_MS)) {
            return Vec::new();
        }
        self.last_poll_ms = Some(now_ms);
        let rd = match std::fs::read_dir(&self.folder) {
            Ok(rd) => rd,
            Err(e) => {
                if self.folder_error_shown {
                    return Vec::new();
                }
                self.folder_error_shown = true;
                return vec![Event::Error(format!("Cannot watch replay folder {}: {e}", self.folder.display()))];
            }
        };
        self.folder_error_shown = false;
        let mut present: Vec<(PathBuf, u64)> = Vec::new();
        for entry in rd {
            let Ok(entry) = entry else { continue };
            let path = entry.path();
            if !path.extension().is_some_and(|e| e.eq_ignore_ascii_case("osr")) {
                continue;
            }
            let Ok(meta) = entry.metadata() else { continue };
            if meta.is_file() {
                present.push((path, meta.len()));
            }
        }
        present.sort();
        // The first successful look seeds the set: files already there are
        // the player's old replays, not news.
        if !self.seeded {
            self.seeded = true;
            self.seen = present.into_iter().map(|(p, _)| p).collect();
            self.pending.clear();
            return Vec::new();
        }
        let current: HashSet<&PathBuf> = present.iter().map(|(p, _)| p).collect();
        self.pending.retain(|p, _| current.contains(p));
        let mut events = Vec::new();
        for (path, size) in present {
            if self.seen.contains(&path) {
                continue;
            }
            match self.pending.get(&path) {
                // First sighting, or still growing: remember this size and
                // wait for the next poll to agree with it.
                None => {
                    self.pending.insert(path, size);
                }
                Some(&prev) if prev != size => {
                    self.pending.insert(path, size);
                }
                // The same size twice in a row: the writer is done. Deal
                // with the file now, once, whatever it turns out to be.
                Some(_) => {
                    self.pending.remove(&path);
                    self.seen.insert(path.clone());
                    let name = path.file_name().map_or_else(|| path.display().to_string(), |n| n.to_string_lossy().into_owned());
                    match read_osr(&path) {
                        Ok(osr) => events.push(Event::Found(Box::new(Found {
                            path: path.clone(),
                            username: osr.username.clone(),
                            beatmap_md5: osr.beatmap_md5.clone(),
                            title: lookup(&osr.beatmap_md5),
                        }))),
                        Err(e) => events.push(Event::Error(format!("{name}: {e}"))),
                    }
                }
            }
        }
        events
    }
}

fn read_osr(path: &Path) -> Result<osu_replay::Osr, String> {
    let bytes = std::fs::read(path).map_err(|e| e.to_string())?;
    osu_replay::Osr::decode(&bytes).map_err(|e| e.to_string())
}

/// The library difficulty whose `.osu` file has this MD5 (the same lookup
/// the dropped-replay import uses for a replay's names), or `None`.
pub fn difficulty_for_md5(lib: &Library, md5: &str) -> Option<DifficultyRef> {
    for (si, set) in lib.sets().iter().enumerate() {
        if let Some(index) = set.difficulties.iter().position(|d| d.md5.as_deref().is_some_and(|m| m.eq_ignore_ascii_case(md5))) {
            return Some(DifficultyRef { set: SetId(si), index });
        }
    }
    None
}

/// "Artist - Title [Difficulty]" for the difficulty with `md5`, or `None`.
pub fn title_for_md5(lib: &Library, md5: &str) -> Option<String> {
    let d = difficulty_for_md5(lib, md5)?;
    let set = lib.sets().get(d.set.0)?;
    Some(format!("{} - {} [{}]", set.artist, set.title, set.difficulties[d.index].name))
}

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
