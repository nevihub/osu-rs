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
}

impl LazerOffsets {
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
        Ok(Self { global_ms: num("global_audio_offset_ms")?, platform_ms: num("platform_offset_ms_windows")?, beatmaps })
    }

    /// Reads `reference/library/offsets.json`; with no such file (or a bad one) there are no offsets, and the second
    /// value says why.
    pub fn load() -> (Self, Option<String>) {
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
}

impl OffsetStore {
    /// `%APPDATA%\osu-rs\beatmap-offsets.json`, next to the settings of this program.
    pub fn default_path() -> Option<PathBuf> {
        std::env::var_os("APPDATA").map(|a| PathBuf::from(a).join("osu-rs").join("beatmap-offsets.json"))
    }

    /// Opens the file at `path` (no file yet: an empty store that saves there). A file that cannot be read is
    /// left alone and an empty store is returned, which will not overwrite it until a value is set.
    pub fn open(path: Option<PathBuf>) -> Self {
        let mut offsets = BTreeMap::new();
        if let Some(p) = &path
            && let Ok(text) = std::fs::read_to_string(p)
            && let Ok(doc) = serde_json::from_str::<serde_json::Value>(&text)
            && let Some(m) = doc.get("offsets_ms").and_then(serde_json::Value::as_object)
        {
            for (k, v) in m {
                if let Some(v) = v.as_f64().filter(|v| v.is_finite()) {
                    offsets.insert(k.to_ascii_lowercase(), v);
                }
            }
        }
        Self { path, offsets }
    }

    pub fn get(&self, md5: &str) -> Option<f64> {
        self.offsets.get(&md5.to_ascii_lowercase()).copied()
    }

    /// Sets the offset of a map and saves the file (whole, through a temporary file).
    pub fn set(&mut self, md5: &str, ms: f64) -> Result<(), String> {
        self.offsets.insert(md5.to_ascii_lowercase(), ms);
        self.save()
    }

    fn save(&self) -> Result<(), String> {
        let Some(path) = &self.path else { return Err("no place to save offsets (APPDATA is not set)".into()) };
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir).map_err(|e| format!("cannot create {}: {e}", dir.display()))?;
        }
        let doc = serde_json::json!({ "schema": 1, "offsets_ms": self.offsets });
        let tmp = path.with_extension("json.tmp");
        let text = serde_json::to_string_pretty(&doc).map_err(|e| e.to_string())?;
        std::fs::write(&tmp, text).map_err(|e| format!("cannot write {}: {e}", tmp.display()))?;
        std::fs::rename(&tmp, path).map_err(|e| format!("cannot replace {}: {e}", path.display()))
    }

    pub fn path(&self) -> Option<&Path> {
        self.path.as_deref()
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
