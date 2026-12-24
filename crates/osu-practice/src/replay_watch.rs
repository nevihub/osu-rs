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
//! The folder is only ever read, never written. Polling is `std::fs` on
//! the caller's clock (the app drives it from a worker thread about once a
//! second, never while a play runs; see the app's `replay_watch::Handle`).
//! A file is reported only once its size has been the same on two polls in a
//! row and it parses as a replay, so a half-written file is never opened.
//! An unreadable folder or a broken file yields one error event, never a
//! panic and never a per-frame retry.

use osu_library::{DifficultyRef, Library, SetId};
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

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
        if let Some(index) = set.difficulties.iter().position(|d| d.md5.as_ref().is_some_and(|m| m.with_str(|m| m.eq_ignore_ascii_case(md5)))) {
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
