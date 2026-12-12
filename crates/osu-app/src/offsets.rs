//! Audio offsets, the way lazer applies them.
//!
//! lazer (STRONG: read in the source, reported by the offsets worker): the gameplay clock reads
//! `track time + platform + online + global + beatmap offset`. A positive offset moves gameplay time later relative
//! to the audio, so the hit objects appear earlier. Seeking sends the audio to `target - total`. The platform,
//! online and global offsets are multiplied by the track rate (they are a fixed delay in real time); the beatmap's
//! own offset is not.
//!
//! The numbers come from `reference/library/offsets.json` (made from lazer's data, read-only): the global offset,
//! the platform offset of this PC (Windows, -10 ms with lazer's experimental WASAPI on) and the beatmap offsets by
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

/// The offsets in force in one play.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Offsets {
    /// Platform + online + global offset, in ms at track rate 1 (they are multiplied by the rate).
    pub fixed_ms: f64,
    /// The beatmap's own offset (not multiplied by the rate).
    pub beatmap_ms: f64,
    /// `--offset` and the `,` `.` keys: added to the beatmap offset for this run only.
    pub extra_ms: f64,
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
    pub platform_ms: f64,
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
        Ok(Self { global_ms: num("global_audio_offset_ms")?, platform_ms: num("platform_offset_ms_windows")?, beatmaps, online })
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

    /// The part of the offset that does not depend on the map.
    pub fn fixed_ms(&self) -> f64 {
        self.platform_ms + self.global_ms
    }
}

/// Our own per-beatmap offsets, saved by MD5.
#[derive(Clone, Debug, Default)]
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
        Self { path, offsets, pending: BTreeMap::new(), dirty_since: None, failed_saves: 0, retry_at: None }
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

    /// Writes the file when values changed and `idle` has passed since the last change.
    pub fn flush_if_idle(&mut self, idle: std::time::Duration) {
        if self.dirty_since.is_some_and(|t| t.elapsed() >= idle) && self.retry_at.is_none_or(|t| std::time::Instant::now() >= t) {
            self.flush();
        }
    }

    /// Writes the file now if values changed since the last write. The values count as unsaved until the write succeeds: a failed
    /// write is tried again later (`flush_if_idle` waits longer after each failure, up to [`MAX_RETRY_BACKOFF`]).
    pub fn flush(&mut self) {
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
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir).map_err(|e| format!("cannot create {}: {e}", dir.display()))?;
        }
        let mut merged = read_file(path).unwrap_or_else(|_| self.offsets.clone());
        merged.extend(self.pending.iter().map(|(k, v)| (k.clone(), *v)));
        let doc = serde_json::json!({ "schema": 1, "offsets_ms": merged });
        let tmp = path.with_extension("json.tmp");
        let text = serde_json::to_string_pretty(&doc).map_err(|e| e.to_string())?;
        std::fs::write(&tmp, text).map_err(|e| format!("cannot write {}: {e}", tmp.display()))?;
        std::fs::rename(&tmp, path).map_err(|e| format!("cannot replace {}: {e}", path.display()))?;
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

/// The beatmap offset of a map: our saved value if there is one, else lazer's, else 0.
pub fn beatmap_offset(md5: &str, lazer: &LazerOffsets, ours: &OffsetStore) -> f64 {
    ours.get(md5).or_else(|| lazer.beatmaps.get(&md5.to_ascii_lowercase()).copied()).unwrap_or(0.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn lazer() -> LazerOffsets {
        let doc = serde_json::json!({
            "global_audio_offset_ms": 0,
            "platform_offset_ms_windows": -10,
            "beatmap_user_offsets_ms": { "22E758C998DFD69050B54E4BBEFCBDCA": 12.1 }
        });
        LazerOffsets::from_json(&doc).unwrap()
    }

    #[test]
    fn the_platform_and_global_offsets_scale_with_the_rate_and_the_beatmap_offset_does_not() {
        let o = Offsets { fixed_ms: -10.0, beatmap_ms: 12.1, extra_ms: 0.0 };
        assert!((o.total(1.0) - 2.1).abs() < 1e-12);
        assert!((o.total(1.5) - (-15.0 + 12.1)).abs() < 1e-12);
        // Seek: the audio goes to target - total; reading the clock back gives the target.
        for rate in [0.75, 1.0, 1.5] {
            let audio = o.audio_time(5000.0, rate);
            assert!((o.map_time(audio, rate) - 5000.0).abs() < 1e-9);
        }
    }

    #[test]
    fn the_sets_online_offset_is_applied_with_lazers_minus_sign() {
        let mut l = lazer();
        let md5 = "22e758c998dfd69050b54e4bbefcbdca";
        assert_eq!(l.online_clock_offset(md5), 0.0);
        l.online.insert(md5.to_string(), 7.0);
        assert_eq!(l.online_clock_offset(md5), -7.0);
        assert_eq!(l.online_clock_offset("22E758C998DFD69050B54E4BBEFCBDCA"), -7.0);
        assert_eq!(l.online_clock_offset("0000"), 0.0);
        let doc = serde_json::json!({ "global_audio_offset_ms": 0, "platform_offset_ms_windows": -10, "set_online_offsets_ms": { "AB": 12 } });
        assert_eq!(LazerOffsets::from_json(&doc).unwrap().online_clock_offset("ab"), -12.0);
        // gameplay time = audio + (platform + global + online clock offset) * rate + beatmap offset
        let o = Offsets { fixed_ms: l.platform_ms + l.global_ms + l.online_clock_offset(md5), beatmap_ms: 0.0, extra_ms: 0.0 };
        assert_eq!(o.map_time(1000.0, 1.0), 1000.0 - 10.0 - 7.0);
        assert_eq!(o.map_time(1000.0, 1.5), 1000.0 + 1.5 * -17.0);
    }

    #[test]
    fn lazers_offsets_are_read_by_md5_and_ours_win() {
        let l = lazer();
        assert_eq!(l.fixed_ms(), -10.0);
        let md5 = "22e758c998dfd69050b54e4bbefcbdca";
        assert_eq!(beatmap_offset(md5, &l, &OffsetStore::default()), 12.1);
        assert_eq!(beatmap_offset("0000", &l, &OffsetStore::default()), 0.0);
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("osu-rs").join("beatmap-offsets.json");
        let mut store = OffsetStore::open(Some(path.clone()));
        store.set(md5, 17.1).unwrap();
        assert_eq!(beatmap_offset(md5, &l, &store), 17.1);
        // Saved, and read again by a new store.
        let again = OffsetStore::open(Some(path));
        assert_eq!(again.get(md5), Some(17.1));
        assert_eq!(beatmap_offset(md5, &l, &again), 17.1);
    }

    #[test]
    fn a_damaged_file_is_moved_aside_not_overwritten() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("beatmap-offsets.json");
        std::fs::write(&path, "{ not json").unwrap();
        let mut store = OffsetStore::open(Some(path.clone()));
        assert_eq!(store.get("aa"), None);
        assert_eq!(std::fs::read_to_string(dir.path().join("beatmap-offsets.json.bad")).unwrap(), "{ not json");
        store.set("aa", 5.0).unwrap();
        assert_eq!(OffsetStore::open(Some(path.clone())).get("aa"), Some(5.0));
        // A second damaged file does not replace the first copy.
        std::fs::write(&path, "[]").unwrap();
        let _ = OffsetStore::open(Some(path));
        assert!(dir.path().join("beatmap-offsets.json.bad-2").exists());
        assert_eq!(std::fs::read_to_string(dir.path().join("beatmap-offsets.json.bad")).unwrap(), "{ not json");
    }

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
        assert!(!store.unsaved());
        assert_eq!(OffsetStore::open(Some(path)).get("aa"), Some(4.0));
    }

    #[test]
    fn deferred_sets_write_once_when_idle_and_on_drop() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("o.json");
        let mut store = OffsetStore::open(Some(path.clone()));
        store.set_deferred("aa", 1.0);
        store.set_deferred("aa", 2.0);
        assert!(!path.exists(), "nothing is written while the value is still changing");
        store.flush_if_idle(std::time::Duration::from_secs(3600));
        assert!(!path.exists());
        store.flush_if_idle(std::time::Duration::ZERO);
        assert_eq!(OffsetStore::open(Some(path.clone())).get("aa"), Some(2.0));
        store.set_deferred("bb", 3.0);
        drop(store);
        assert_eq!(OffsetStore::open(Some(path)).get("bb"), Some(3.0));
    }

    #[test]
    fn two_stores_never_write_back_each_others_old_values() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("o.json");
        // the menu's store and a play's store, both opened before either saves
        let mut menu = OffsetStore::open(Some(path.clone()));
        let mut play = OffsetStore::open(Some(path.clone()));
        play.set_deferred("aa", 5.0);
        play.flush();
        menu.set_deferred("bb", 7.0);
        menu.flush();
        let file = OffsetStore::open(Some(path.clone()));
        assert_eq!((file.get("aa"), file.get("bb")), (Some(5.0), Some(7.0)), "the menu's save kept the play's value");
        // and the other way: the play saves after the menu changed a sibling difficulty
        play.set_deferred("aa", 6.0);
        play.flush();
        let file = OffsetStore::open(Some(path.clone()));
        assert_eq!((file.get("aa"), file.get("bb")), (Some(6.0), Some(7.0)), "the play's save kept the menu's value");
        // a refresh sees the other store's saves
        assert_eq!(menu.get("aa"), Some(5.0));
        menu.refresh();
        assert_eq!(menu.get("aa"), Some(6.0));
    }

    /// Maintenance's reset: our saved offsets go from the file; lazer's value for the same map (read separately)
    /// then applies again, untouched.
    #[test]
    fn clearing_all_offsets_removes_only_ours() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("osu-rs").join("beatmap-offsets.json");
        let mut store = OffsetStore::open(Some(path.clone()));
        store.set("aa", 5.0).unwrap();
        store.set("bb", -3.0).unwrap();
        assert_eq!(store.clear_all(), Ok(2));
        assert_eq!(store.clear_all(), Ok(0));
        let again = OffsetStore::open(Some(path));
        assert_eq!(again.get("aa"), None);
        assert_eq!(again.get("bb"), None);
        // the value lazer holds for a map is in a different store (lazer's, read-only): it still reads
        let l = lazer();
        assert_eq!(beatmap_offset("22e758c998dfd69050b54e4bbefcbdca", &l, &again), 12.1);
    }

    // The values checked are the Windows PC's own lazer data (3 beatmap offsets of 12.1 ms); another machine's
    // lazer data legitimately differs, as the lazer_db tests above already say for the same data folder.
    #[cfg_attr(not(windows), ignore = "checks this Windows PC's lazer values; another machine's data differs")]
    #[test]
    fn the_real_offsets_file_has_the_values_of_this_pc() {
        let (l, why) = LazerOffsets::load();
        if let Some(why) = why {
            // The file is local data; without it there is nothing to check.
            assert!(why.contains("offsets.json"), "{why}");
            return;
        }
        assert_eq!(l.global_ms, 0.0);
        assert_eq!(l.platform_ms, -10.0);
        assert_eq!(l.beatmaps.len(), 3);
        assert!(l.beatmaps.values().all(|v| (*v - 12.1).abs() < 1e-9));
    }
}
