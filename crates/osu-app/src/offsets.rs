//! Audio offsets, the way lazer applies them.
//!
//! lazer (STRONG: read in the source, reported by the offsets worker): the gameplay clock reads
//! `track time + platform + online + global + beatmap offset`. A positive offset moves gameplay time later relative
//! to the audio, so the hit objects appear earlier. Seeking sends the audio to `target - total`. The platform,
//! online and global offsets are multiplied by the track rate (they are a fixed delay in real time); the beatmap's
//! own offset is not.
//!
//! The numbers come from `reference/library/offsets.json` (made from lazer's data, read-only): the global offset,
//! the Windows platform offset (ignored on macOS and Linux) and the beatmap offsets by
//! MD5. A change made in a play with Plus or Minus (Alt for 1 ms steps) is saved in a small file of our own
//! (`%APPDATA%\osu-rs\beatmap-offsets.json`), never in lazer's data, and wins over lazer's value for that map.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

/// How much one press of Plus or Minus moves the beatmap offset; with Alt held it is `FINE_STEP_MS`.
// lazer: BeatmapOffsetControl.OnPressed says "To match stable, this should adjust by 5 ms, or 1 ms when holding alt"
// (lazer itself uses 1 ms); the look and feel follow stable here.
pub const STEP_MS: f64 = 5.0;
/// One press of Alt and Plus or Minus.
pub const FINE_STEP_MS: f64 = 1.0;

// lazer: BeatmapOffsetControl.cs OnPressed uses one millisecond for both global actions.
pub fn key_step_ms(alt: bool) -> f64 {
    if crate::edition::pure() || alt { FINE_STEP_MS } else { STEP_MS }
}

/// The offsets in force in one play.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Offsets {
    /// Platform + online + global + tempo offset, in ms at track rate 1 (they are multiplied by the rate).
    pub fixed_ms: f64,
    /// The beatmap's own offset (not multiplied by the rate).
    pub beatmap_ms: f64,
    /// `--offset` and the `,` `.` keys: added to the beatmap offset for this run only.
    pub extra_ms: f64,
}

/// lazer's BASS_FX tempo stream (`TrackBass`: SoundTouch, quick seek, 30 ms sequence, 4 ms overlap) plays the music ahead
/// of the position it reports, by `27.6 / rate - 18.3` wall ms; at rate 1 the stream passes the music through untouched.
/// shortcut: a fit to oracle captures (tools/audio-compare `ht`, `dt`, `rate-*`: music against matched hit sounds, Mac M4)
/// at 0.5, 0.6, 0.75, 0.9, 1.25, 1.5 and 2x, within 0.8 ms at each; derive it from SoundTouch's own buffers to go further.
pub(crate) fn tempo_offset_ms(rate: f64, pitch_kept: bool) -> f64 {
    if pitch_kept && (rate - 1.0).abs() > 1e-9 { -(27.6 / rate - 18.3) } else { 0.0 }
}

impl Offsets {
    /// What is added to the audio time to get gameplay (map) time, at track rate `rate`.
    pub fn total(&self, rate: f64) -> f64 {
        self.fixed_ms * rate + self.beatmap_ms + self.extra_ms
    }

    /// Map time of the moment the audio is at `audio_ms`.
    pub fn map_time(&self, audio_ms: f64, rate: f64) -> f64 {
        audio_ms + self.total(rate)
    }

    /// Where the audio has to be for the play to be at map time `map_ms` (what a seek sends the audio to).
    pub fn audio_time(&self, map_ms: f64, rate: f64) -> f64 {
        map_ms - self.total(rate)
    }

    /// The beatmap part the player can change: what the read-out shows.
    pub fn user_ms(&self) -> f64 {
        self.beatmap_ms + self.extra_ms
    }
}

/// What lazer has: the global and platform offsets and the beatmap offsets by MD5.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct LazerOffsets {
    pub global_ms: f64,
    /// Raw Windows value from the read-only index. Only the Windows clock applies it.
    pub windows_platform_ms: f64,
    pub beatmaps: BTreeMap<String, f64>,
    /// The beatmap set's `OnlineOffset` by the MD5 of each of its difficulties (non-zero only).
    pub online: BTreeMap<String, f64>,
}

impl LazerOffsets {
    /// lazer: FramedBeatmapClock `onlineOffsetClock.Offset = -beatmapInfo?.BeatmapSet?.OnlineOffset ?? 0`: the minus sign is there
    /// because stable's `AudioEngine` does the same (see the comment in the lazer source); this is the value that is added to the
    /// fixed (rate-scaled) offset, 0 for a map with none.
    // lazer: FramedBeatmapClock.cs (the beatmap offset subscription in LoadComplete)
    pub fn online_clock_offset(&self, md5: &str) -> f64 {
        -self.online.get(&md5.to_ascii_lowercase()).copied().unwrap_or(0.0)
    }

    pub fn from_json(doc: &serde_json::Value) -> Result<Self, String> {
        let num = |k: &str| doc.get(k).and_then(serde_json::Value::as_f64).ok_or_else(|| format!("offsets file: no number {k:?}"));
        let mut beatmaps = BTreeMap::new();
        if let Some(m) = doc.get("beatmap_user_offsets_ms").and_then(serde_json::Value::as_object) {
            for (md5, v) in m {
                if let Some(v) = v.as_f64().filter(|v| v.is_finite()) {
                    beatmaps.insert(md5.to_ascii_lowercase(), v);
                }
            }
        }
        let mut online = BTreeMap::new();
        if let Some(m) = doc.get("set_online_offsets_ms").and_then(serde_json::Value::as_object) {
            for (md5, v) in m {
                if let Some(v) = v.as_f64().filter(|v| v.is_finite()) {
                    online.insert(md5.to_ascii_lowercase(), v);
                }
            }
        }
        Ok(Self { global_ms: num("global_audio_offset_ms")?, windows_platform_ms: num("platform_offset_ms_windows")?, beatmaps, online })
    }

    /// The offsets of this PC's lazer, read from its database (`client.realm`, a temporary copy, read only) and, with
    /// no database or one that cannot be read, from `reference/library/offsets.json`. With neither there are no
    /// offsets, and the second value says why.
    pub fn load() -> (Self, Option<String>) {
        crate::lazer_db::lazer_offsets()
    }

    /// Non-blocking cached lookup for song picks on the window thread: returns cached database offsets when present,
    /// refreshes off-thread if stale or cold, and never blocks on copying/parsing `client.realm`.
    pub fn load_cached() -> (Self, Option<String>) {
        crate::lazer_db::lazer_offsets_cached()
    }

    /// Reads `reference/library/offsets.json`; with no such file (or a bad one) there are no offsets, and the second
    /// value says why.
    pub fn load_json() -> (Self, Option<String>) {
        let path = match crate::paths::find("reference/library/offsets.json") {
            Ok(p) => p,
            Err(e) => return (Self::default(), Some(e)),
        };
        let read = || -> Result<Self, String> {
            let text = std::fs::read_to_string(&path).map_err(|e| format!("cannot read {}: {e}", path.display()))?;
            let doc = serde_json::from_str(&text).map_err(|e| format!("{}: {e}", path.display()))?;
            Self::from_json(&doc)
        };
        match read() {
            Ok(l) => (l, None),
            Err(e) => (Self::default(), Some(e)),
        }
    }

    // lazer: FramedBeatmapClock.cs FramedBeatmapClock.updatePlatformOffset.
    pub fn platform_clock_offset(&self) -> f64 {
        if cfg!(windows) { self.windows_platform_ms } else { 0.0 }
    }

    /// The part of the offset that does not depend on the map.
    pub fn fixed_ms(&self) -> f64 {
        self.platform_clock_offset() + self.global_ms
    }
}

/// An in-flight background offset save, so `flush_if_idle` never does disk I/O on the gameplay thread.
struct BgSave {
    rx: std::sync::mpsc::Receiver<Result<BTreeMap<String, f64>, String>>,
    batch: BTreeMap<String, f64>,
    handle: Option<std::thread::JoinHandle<()>>,
}

/// Our own per-beatmap offsets, saved by MD5.
#[derive(Default)]
pub struct OffsetStore {
    path: Option<PathBuf>,
    offsets: BTreeMap<String, f64>,
    /// The values set since the last successful save. A save merges only these over the file as it is now, so two stores
    /// (the menu's and a play's) never write back each other's old values.
    pending: BTreeMap<String, f64>,
    /// When the in-memory values last changed without being saved (a key held down changes them every repeat).
    dirty_since: Option<std::time::Instant>,
    /// Failed saves in a row, and when the next try may be (the dirty flag stays set until a save succeeds).
    failed_saves: u32,
    retry_at: Option<std::time::Instant>,
    saving: Option<BgSave>,
}

impl std::fmt::Debug for OffsetStore {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("OffsetStore")
            .field("path", &self.path)
            .field("offsets", &self.offsets)
            .field("pending", &self.pending)
            .field("dirty", &self.dirty_since.is_some())
            .field("saving", &self.saving.is_some())
            .finish()
    }
}

impl Clone for OffsetStore {
    fn clone(&self) -> Self {
        let mut pending = self.pending.clone();
        if let Some(bg) = &self.saving {
            for (k, v) in &bg.batch {
                pending.entry(k.clone()).or_insert(*v);
            }
        }
        Self {
            path: self.path.clone(),
            offsets: self.offsets.clone(),
            pending,
            dirty_since: self.dirty_since,
            failed_saves: self.failed_saves,
            retry_at: self.retry_at,
            saving: None,
        }
    }
}

/// How long the offsets sit unchanged before the file is written.
pub const SAVE_IDLE: std::time::Duration = std::time::Duration::from_millis(500);

/// The longest wait between two tries to save offsets that could not be written.
pub const MAX_RETRY_BACKOFF: std::time::Duration = std::time::Duration::from_secs(30);

/// The offsets in the file at `p` (no file: none). An error when the file exists but cannot be read or parsed.
fn read_file(p: &Path) -> Result<BTreeMap<String, f64>, String> {
    let mut offsets = BTreeMap::new();
    if !p.exists() {
        return Ok(offsets);
    }
    let text = std::fs::read_to_string(p).map_err(|e| e.to_string())?;
    let doc = serde_json::from_str::<serde_json::Value>(&text).map_err(|e| e.to_string())?;
    let m = doc.get("offsets_ms").and_then(serde_json::Value::as_object).ok_or_else(|| "no \"offsets_ms\" object".to_string())?;
    for (k, v) in m {
        if let Some(v) = v.as_f64().filter(|v| v.is_finite()) {
            offsets.insert(k.to_ascii_lowercase(), v);
        }
    }
    Ok(offsets)
}

/// Moves a file that cannot be parsed to `<name>.bad` (`.bad-2`, ... when that exists) so a later save does not
/// destroy it. Returns where it went.
fn move_aside(p: &Path) -> Option<PathBuf> {
    let name = p.file_name()?.to_string_lossy().into_owned();
    let mut to = p.with_file_name(format!("{name}.bad"));
    let mut n = 2;
    while to.exists() {
        to = p.with_file_name(format!("{name}.bad-{n}"));
        n += 1;
    }
    std::fs::rename(p, &to).ok()?;
    Some(to)
}

impl OffsetStore {
    /// `%APPDATA%\osu-rs\beatmap-offsets.json`, next to the settings of this program.
    pub fn default_path() -> Option<PathBuf> {
        // Test and example builds never touch the player's file.
        if crate::settings::built_for_tests() {
            return None;
        }
        crate::paths::app_data_dir().map(|d| d.join("beatmap-offsets.json"))
    }

    /// Opens the file at `path` (no file yet: an empty store that saves there). A file that exists but cannot be
    /// parsed is moved aside to `<name>.bad` (a message says so) and an empty store is returned, so the next save
    /// does not destroy it.
    pub fn open(path: Option<PathBuf>) -> Self {
        let mut offsets = BTreeMap::new();
        if let Some(p) = &path {
            match read_file(p) {
                Ok(m) => offsets = m,
                Err(why) => match move_aside(p) {
                    Some(to) => crate::diag_warn!("offsets: {} is damaged ({why}); moved to {}, starting empty", p.display(), to.display()),
                    None => crate::diag_warn!("offsets: {} is damaged ({why}) and could not be moved aside", p.display()),
                },
            }
        }
        Self { path, offsets, pending: BTreeMap::new(), dirty_since: None, failed_saves: 0, retry_at: None, saving: None }
    }

    /// Reads the file again (values another store saved since this one opened), keeping this store's unsaved values over it.
    /// A file that cannot be read now leaves the values as they are.
    pub fn refresh(&mut self) {
        if let Some(p) = &self.path
            && let Ok(mut m) = read_file(p)
        {
            m.extend(self.pending.iter().map(|(k, v)| (k.clone(), *v)));
            self.offsets = m;
        }
    }

    pub fn get(&self, md5: &str) -> Option<f64> {
        self.offsets.get(&md5.to_ascii_lowercase()).copied()
    }

    /// Sets the offset of a map and saves the file (whole, through a temporary file).
    pub fn set(&mut self, md5: &str, ms: f64) -> Result<(), String> {
        self.finish_saving();
        self.offsets.insert(md5.to_ascii_lowercase(), ms);
        self.pending.insert(md5.to_ascii_lowercase(), ms);
        self.save()
    }

    /// Sets the offset of a map in memory; the file is written by `flush_if_idle` / `flush` (or when the store drops),
    /// so a held key does not write the file on every repeat.
    pub fn set_deferred(&mut self, md5: &str, ms: f64) {
        self.offsets.insert(md5.to_ascii_lowercase(), ms);
        self.pending.insert(md5.to_ascii_lowercase(), ms);
        self.dirty_since = Some(std::time::Instant::now());
    }

    /// Apply a beatmap offset to the picked file and the other difficulties
    /// in its set with the same audio. No files are read during a key repeat.
    // lazer: BeatmapOffsetControl.cs writeOffsetToBeatmap
    pub(crate) fn set_for_audio(&mut self, md5: &str, siblings: &[osu_core::Md5], ms: f64) {
        self.set_deferred(md5, ms);
        for other in siblings {
            other.with_str(|m| self.set_deferred(m, ms));
        }
    }

    fn apply_bg_result(&mut self, batch: BTreeMap<String, f64>, res: Result<BTreeMap<String, f64>, String>) {
        match res {
            Ok(mut merged) => {
                merged.extend(self.pending.iter().map(|(k, v)| (k.clone(), *v)));
                self.offsets = merged;
                if self.pending.is_empty() {
                    self.dirty_since = None;
                }
                self.failed_saves = 0;
                self.retry_at = None;
            }
            Err(e) => {
                for (k, v) in batch {
                    self.pending.entry(k).or_insert(v);
                }
                self.failed_saves = self.failed_saves.saturating_add(1);
                let wait = SAVE_IDLE.saturating_mul(1u32 << self.failed_saves.min(16)).min(MAX_RETRY_BACKOFF);
                self.retry_at = Some(std::time::Instant::now() + wait);
                crate::diag_warn!("offsets: not saved ({e}); trying again in {:.1} s", wait.as_secs_f32());
            }
        }
    }

    fn poll_saving(&mut self) {
        let done = match &self.saving {
            Some(bg) => match bg.rx.try_recv() {
                Ok(res) => Some(res),
                Err(std::sync::mpsc::TryRecvError::Empty) => None,
                Err(std::sync::mpsc::TryRecvError::Disconnected) => Some(Err("offset writer exited".into())),
            },
            None => None,
        };
        if let Some(res) = done
            && let Some(mut bg) = self.saving.take()
        {
            if let Some(h) = bg.handle.take() {
                let _ = h.join();
            }
            self.apply_bg_result(bg.batch, res);
        }
    }

    fn finish_saving(&mut self) {
        if let Some(mut bg) = self.saving.take() {
            let res = bg.rx.recv().unwrap_or_else(|_| Err("offset writer exited".into()));
            if let Some(h) = bg.handle.take() {
                let _ = h.join();
            }
            self.apply_bg_result(bg.batch, res);
        }
    }

    /// Starts a background write when values changed and `idle` has passed since the last change,
    /// keeping synchronous disk I/O off the gameplay thread.
    pub fn flush_if_idle(&mut self, idle: std::time::Duration) {
        self.poll_saving();
        if self.saving.is_some() {
            return;
        }
        if self.dirty_since.is_some_and(|t| t.elapsed() >= idle) && self.retry_at.is_none_or(|t| std::time::Instant::now() >= t) {
            let Some(path) = self.path.clone() else {
                self.dirty_since = None;
                crate::diag_warn!("offsets: not saved: no place to save offsets (no app-data folder is set)");
                return;
            };
            let batch = std::mem::take(&mut self.pending);
            let fallback = self.offsets.clone();
            let (tx, rx) = std::sync::mpsc::channel();
            let batch_for_thread = batch.clone();
            match std::thread::Builder::new().name("offset-save".into()).spawn(move || {
                let _ = tx.send(save_to_disk(&path, &fallback, &batch_for_thread));
            }) {
                Ok(handle) => {
                    self.saving = Some(BgSave { rx, batch, handle: Some(handle) });
                }
                Err(_) => {
                    // Thread spawn failed: restore pending and fall back to synchronous flush.
                    for (k, v) in batch {
                        self.pending.entry(k).or_insert(v);
                    }
                    self.flush();
                }
            }
        }
    }

    /// Writes the file now if values changed since the last write. The values count as unsaved until the write succeeds: a failed
    /// write is tried again later (`flush_if_idle` waits longer after each failure, up to [`MAX_RETRY_BACKOFF`]).
    pub fn flush(&mut self) {
        self.finish_saving();
        if self.dirty_since.is_none() {
            return;
        }
        if self.path.is_none() {
            // nowhere to save: retrying cannot help
            self.dirty_since = None;
            crate::diag_warn!("offsets: not saved: no place to save offsets (no app-data folder is set)");
            return;
        }
        match self.save() {
            Ok(()) => {
                self.dirty_since = None;
                self.failed_saves = 0;
                self.retry_at = None;
            }
            Err(e) => {
                self.failed_saves = self.failed_saves.saturating_add(1);
                let wait = SAVE_IDLE.saturating_mul(1u32 << self.failed_saves.min(16)).min(MAX_RETRY_BACKOFF);
                self.retry_at = Some(std::time::Instant::now() + wait);
                crate::diag_warn!("offsets: not saved ({e}); trying again in {:.1} s", wait.as_secs_f32());
            }
        }
    }

    /// Maintenance's "Reset ALL beatmap offsets": every offset osu-rs saved goes (the file is written again
    /// empty, through a temp file). Lazer's own offsets are never held here, so they are untouched and take
    /// effect again as the fallback. Returns how many saved offsets went.
    pub fn clear_all(&mut self) -> Result<usize, String> {
        self.finish_saving();
        let removed = self.offsets.len();
        if removed == 0 && self.pending.is_empty() {
            return Ok(0);
        }
        let Some(path) = &self.path else { return Err("no place to save offsets (no app-data folder is set)".into()) };
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir).map_err(|e| format!("cannot create {}: {e}", dir.display()))?;
        }
        let doc = serde_json::json!({ "schema": 1, "offsets_ms": {} });
        let tmp = path.with_extension("json.tmp");
        let text = serde_json::to_string_pretty(&doc).map_err(|e| e.to_string())?;
        std::fs::write(&tmp, text).map_err(|e| format!("cannot write {}: {e}", tmp.display()))?;
        std::fs::rename(&tmp, path).map_err(|e| format!("cannot replace {}: {e}", path.display()))?;
        self.offsets.clear();
        self.pending.clear();
        self.dirty_since = None;
        Ok(removed)
    }

    /// Whether values are waiting for a successful save.
    pub fn unsaved(&self) -> bool {
        self.dirty_since.is_some()
    }

    /// Writes the file as it is on disk now with this store's unsaved values over it (a file that cannot be read now is
    /// replaced by this store's values), then forgets the unsaved values.
    fn save(&mut self) -> Result<(), String> {
        let Some(path) = &self.path else { return Err("no place to save offsets (no app-data folder is set)".into()) };
        let merged = save_to_disk(path, &self.offsets, &self.pending)?;
        self.offsets = merged;
        self.pending.clear();
        Ok(())
    }

    pub fn path(&self) -> Option<&Path> {
        self.path.as_deref()
    }
}

impl Drop for OffsetStore {
    fn drop(&mut self) {
        self.flush();
    }
}

fn save_to_disk(path: &Path, fallback: &BTreeMap<String, f64>, pending: &BTreeMap<String, f64>) -> Result<BTreeMap<String, f64>, String> {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir).map_err(|e| format!("cannot create {}: {e}", dir.display()))?;
    }
    let mut merged = read_file(path).unwrap_or_else(|_| fallback.clone());
    merged.extend(pending.iter().map(|(k, v)| (k.clone(), *v)));
    let doc = serde_json::json!({ "schema": 1, "offsets_ms": merged });
    let tmp = path.with_extension("json.tmp");
    let text = serde_json::to_string_pretty(&doc).map_err(|e| e.to_string())?;
    std::fs::write(&tmp, text).map_err(|e| format!("cannot write {}: {e}", tmp.display()))?;
    std::fs::rename(&tmp, path).map_err(|e| format!("cannot replace {}: {e}", path.display()))?;
    Ok(merged)
}

/// The beatmap offset of a map: our saved value if there is one, else lazer's, else 0.
pub fn beatmap_offset(md5: &str, lazer: &LazerOffsets, ours: &OffsetStore) -> f64 {
    ours.get(md5).or_else(|| lazer.beatmaps.get(&md5.to_ascii_lowercase()).copied()).unwrap_or(0.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_failed_save_stays_unsaved_and_is_tried_again() {
        let dir = tempfile::tempdir().unwrap();
        // the folder of the file cannot be made: a file stands where the folder should be
        let blocker = dir.path().join("blocked");
        std::fs::write(&blocker, "x").unwrap();
        let path = blocker.join("o.json");
        let mut store = OffsetStore::open(Some(path.clone()));
        store.set_deferred("aa", 4.0);
        store.flush();
        assert!(store.unsaved(), "a failed write keeps the values unsaved");
        // backed off: an idle check right after does not try again
        let retry = store.retry_at.expect("a retry time");
        assert!(retry > std::time::Instant::now());
        // the problem goes away and the retry time passes: the next idle check writes the file
        std::fs::remove_file(&blocker).unwrap();
        store.flush_if_idle(std::time::Duration::ZERO);
        assert!(store.unsaved(), "still backed off");
        store.retry_at = Some(std::time::Instant::now());
        store.flush_if_idle(std::time::Duration::ZERO);
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(2);
        while store.unsaved() && std::time::Instant::now() < deadline {
            std::thread::sleep(std::time::Duration::from_millis(2));
            store.flush_if_idle(std::time::Duration::ZERO);
        }
        assert!(!store.unsaved());
        assert_eq!(OffsetStore::open(Some(path)).get("aa"), Some(4.0));
    }
}
