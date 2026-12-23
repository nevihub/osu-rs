//! A binary copy of the parsed skin index, so start-up does not parse 9 MB of JSON.
//!
//! Same approach as osu-library's `cache.rs`: a plain file under `%APPDATA%\osu-rs\cache` (never `reference/` and never
//! lazer's own folder) that holds the index file's size and modified time. When either differs from the index file now,
//! or the checksum, the end marker or anything in the layout does not hold, the cache is ignored and written again after
//! the JSON load. Writing is best effort: a read-only disk only costs the speed-up.

use crate::index::{SkinEntry, SkinFiles, SkinIndex};
use std::sync::Arc;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::time::UNIX_EPOCH;

const MAGIC: &[u8; 8] = b"OSRSSKN\0";
/// Bump when the layout changes.
const VERSION: u32 = 2; // 2: files_root is stored resolved (a relative root in skins.json is relative to its folder)
const END: u64 = 0x4F53_5253_454E_4421;

/// What identifies the index file a cache was made from.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) struct Stamp {
    pub len: u64,
    pub secs: u64,
    pub nanos: u32,
}

impl Stamp {
    pub fn of(path: &Path) -> Option<Self> {
        let m = std::fs::metadata(path).ok()?;
        let d = m.modified().ok()?.duration_since(UNIX_EPOCH).ok()?;
        Some(Self { len: m.len(), secs: d.as_secs(), nanos: d.subsec_nanos() })
    }
}

/// Where the default cache lives: `%APPDATA%\osu-rs\cache` (Windows), else `$XDG_CACHE_HOME/osu-rs` or
/// `$HOME/.cache/osu-rs`. `None` when the environment names none.
///
/// Test and example builds (cargo puts them in `deps` and `examples`) get `None`: tests that opened a big index made in a temp folder
/// each left one more cache file in the player's folder (227 files, 800 MB by 2026-12-06). A test of the cache passes its own folder.
pub fn default_cache_dir() -> Option<PathBuf> {
    if built_for_tests() {
        return None;
    }
    #[cfg(windows)]
    if let Some(a) = std::env::var_os("APPDATA").filter(|a| !a.is_empty()) {
        return Some(PathBuf::from(a).join("osu-rs").join("cache"));
    }
    // XDG: an empty or relative value is invalid and ignored (the XDG basedir spec).
    if let Some(x) = std::env::var_os("XDG_CACHE_HOME").filter(|x| !x.is_empty()) {
        let x = PathBuf::from(x);
        if x.is_absolute() {
            return Some(x.join("osu-rs"));
        }
    }
    std::env::var_os("HOME").filter(|h| !h.is_empty()).map(|h| PathBuf::from(h).join(".cache").join("osu-rs"))
}

/// Whether this program is a cargo test or example binary (its folder is `deps` or `examples`).
fn built_for_tests() -> bool {
    cfg!(test)
        || std::env::current_exe().ok().and_then(|e| e.parent().and_then(|d| d.file_name()).map(|n| n == "deps" || n == "examples")).unwrap_or(false)
}

/// The cache file for an index file: one per index path.
pub(crate) fn cache_file(dir: &Path, index: &Path) -> PathBuf {
    let key = std::fs::canonicalize(index).unwrap_or_else(|_| index.to_path_buf());
    // FNV-1a of the path text: stable across runs, no extra crate.
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for b in key.to_string_lossy().bytes() {
        h = (h ^ u64::from(b)).wrapping_mul(0x0000_0100_0000_01b3);
    }
    dir.join(format!("skin-index-{h:016x}.bin"))
}

// ---- writing ----

struct Out(Vec<u8>);

impl Out {
    fn u8(&mut self, v: u8) {
        self.0.push(v);
    }
    fn u32(&mut self, v: u32) {
        self.0.extend_from_slice(&v.to_le_bytes());
    }
    fn u64(&mut self, v: u64) {
        self.0.extend_from_slice(&v.to_le_bytes());
    }
    fn str(&mut self, s: &str) {
        self.u32(s.len() as u32);
        self.0.extend_from_slice(s.as_bytes());
    }
    fn opt_str(&mut self, v: &Option<String>) {
        match v {
            Some(s) => {
                self.u8(1);
                self.str(s);
            }
            None => self.u8(0),
        }
    }
}

fn encode(stamp: Stamp, ix: &SkinIndex) -> Option<Vec<u8>> {
    let files: usize = ix.skins.iter().map(|s| s.files.len()).sum();
    let mut o = Out(Vec::with_capacity(files * 90 + 4096));
    o.0.extend_from_slice(MAGIC);
    o.u32(VERSION);
    o.u64(stamp.len);
    o.u64(stamp.secs);
    o.u32(stamp.nanos);
    o.str(&ix.lazer_version);
    o.str(&ix.files_root.to_string_lossy());
    o.opt_str(&ix.selected_skin_id);
    o.u8(u8::from(ix.selected_skin_found));
    o.u32(ix.settings.len() as u32);
    for (k, v) in &ix.settings {
        o.str(k);
        o.str(&serde_json::to_string(v).ok()?);
    }
    o.u32(ix.skins.len() as u32);
    for s in &ix.skins {
        o.str(&s.id);
        o.str(&s.name);
        o.str(&s.creator);
        o.u8(u8::from(s.protected) | u8::from(s.delete_pending) << 1 | u8::from(s.selected) << 2);
        o.str(&s.class);
        o.u32(s.files.len() as u32);
        for (name, hash) in &s.files {
            o.str(name);
            o.str(&hash);
        }
    }
    let sum = checksum(&o.0);
    o.u64(sum);
    o.u64(END);
    Some(o.0)
}

/// A fast 64-bit hash over 8-byte lanes (about 0.1 ms per MB): a damaged cache must not load as a wrong index.
fn checksum(b: &[u8]) -> u64 {
    let mut h: u64 = 0x9E37_79B9_7F4A_7C15 ^ b.len() as u64;
    let (lanes, rem) = b.as_chunks::<8>();
    for l in lanes {
        let w = u64::from_le_bytes(*l);
        h = (h ^ w).rotate_left(29).wrapping_mul(0xFF51_AFD7_ED55_8CCD);
    }
    for &x in rem {
        h = (h ^ u64::from(x)).rotate_left(29).wrapping_mul(0xFF51_AFD7_ED55_8CCD);
    }
    h ^ (h >> 32)
}

/// Writes the cache for `index` (best effort). Returns whether it was written.
pub(crate) fn write(dir: &Path, index: &Path, stamp: Stamp, ix: &SkinIndex) -> bool {
    let Some(bytes) = encode(stamp, ix) else { return false };
    if std::fs::create_dir_all(dir).is_err() {
        return false;
    }
    let file = cache_file(dir, index);
    let tmp = file.with_extension(format!("tmp{}", std::process::id()));
    if std::fs::write(&tmp, bytes).is_err() {
        return false;
    }
    if std::fs::rename(&tmp, &file).is_err() {
        let _ = std::fs::remove_file(&tmp);
        return false;
    }
    true
}

// ---- reading ----

struct In<'a> {
    b: &'a [u8],
    at: usize,
}

impl<'a> In<'a> {
    fn take(&mut self, n: usize) -> Option<&'a [u8]> {
        let end = self.at.checked_add(n)?;
        let s = self.b.get(self.at..end)?;
        self.at = end;
        Some(s)
    }
    fn u8(&mut self) -> Option<u8> {
        Some(self.take(1)?[0])
    }
    fn u32(&mut self) -> Option<u32> {
        Some(u32::from_le_bytes(self.take(4)?.try_into().ok()?))
    }
    fn u64(&mut self) -> Option<u64> {
        Some(u64::from_le_bytes(self.take(8)?.try_into().ok()?))
    }
    fn str(&mut self) -> Option<String> {
        let n = self.u32()? as usize;
        Some(std::str::from_utf8(self.take(n)?).ok()?.to_owned())
    }
    /// A count that is plausible for the bytes left (each item takes at least `min` bytes).
    fn count(&mut self, min: usize) -> Option<usize> {
        let n = self.u32()? as usize;
        (n.checked_mul(min)? <= self.b.len() - self.at).then_some(n)
    }
    fn flag(&mut self) -> Option<bool> {
        match self.u8()? {
            0 => Some(false),
            1 => Some(true),
            _ => None,
        }
    }
}

fn decode(all: Vec<u8>, want: Stamp) -> Option<SkinIndex> {
    // Checksum and end marker are the last 16 bytes.
    let body_len = all.len().checked_sub(16)?;
    if u64::from_le_bytes(all[body_len + 8..].try_into().ok()?) != END
        || u64::from_le_bytes(all[body_len..body_len + 8].try_into().ok()?) != checksum(&all[..body_len])
    {
        return None;
    }
    let blob = Arc::new(all);
    let b = &blob[..body_len];
    let mut i = In { b, at: 0 };
    if i.take(8)? != MAGIC || i.u32()? != VERSION {
        return None;
    }
    let got = Stamp { len: i.u64()?, secs: i.u64()?, nanos: i.u32()? };
    if got != want {
        return None;
    }
    let lazer_version = i.str()?;
    let files_root = PathBuf::from(i.str()?);
    let selected_skin_id = match i.u8()? {
        0 => None,
        1 => Some(i.str()?),
        _ => return None,
    };
    let selected_skin_found = i.flag()?;
    let nset = i.count(8)?;
    let mut settings = BTreeMap::new();
    for _ in 0..nset {
        let k = i.str()?;
        let v = serde_json::from_str(&i.str()?).ok()?;
        settings.insert(k, v);
    }
    let nskins = i.count(17)?;
    let mut skins = Vec::with_capacity(nskins);
    for _ in 0..nskins {
        let id = i.str()?;
        let name = i.str()?;
        let creator = i.str()?;
        let bits = i.u8()?;
        if bits > 7 {
            return None;
        }
        let class = i.str()?;
        let nfiles = i.count(8)?;
        // Walk the lengths only: the strings are made when the skin's files are listed.
        let start = i.at;
        for _ in 0..nfiles {
            for _ in 0..2 {
                let n = i.u32()? as usize;
                i.take(n)?;
            }
        }
        let files = SkinFiles::Packed { blob: Arc::clone(&blob), start, end: i.at, count: nfiles };
        skins.push(SkinEntry {
            id,
            name,
            creator,
            protected: bits & 1 != 0,
            delete_pending: bits & 2 != 0,
            selected: bits & 4 != 0,
            class,
            files,
        });
    }
    (i.at == b.len()).then_some(SkinIndex { lazer_version, files_root, selected_skin_id, selected_skin_found, settings, skins })
}

/// The cached index if there is one that matches the index file as it is now.
pub(crate) fn read(dir: &Path, index: &Path, stamp: Stamp) -> Option<SkinIndex> {
    let bytes = std::fs::read(cache_file(dir, index)).ok()?;
    decode(bytes, stamp)
}

#[cfg(test)]
mod tests {
    use super::*;

    const JSON: &str = r#"{
        "schema": 1, "lazer_version": "2026.1", "files_root": "C:/x/files",
        "selected_skin_id": "abc", "selected_skin_found": true,
        "settings": {"GameplayCursorSize": 1.5, "BeatmapSkins": true, "ScoreDisplayMode": "Standardised", "N": null},
        "skins": [
            {"id": "abc", "name": "Mine", "creator": "me", "selected": true, "class": "osu.Game.Skinning.LegacySkin",
             "files": {"skin.ini": "00aa", "hitcircle.png": "11bb", "Sounds/a.wav": "22cc"}},
            {"id": "def", "name": "Built in \u00e9", "protected": true, "delete_pending": true, "files": {}}
        ]
    }"#;

    fn same(a: &SkinIndex, b: &SkinIndex) -> bool {
        a.lazer_version == b.lazer_version
            && a.files_root == b.files_root
            && a.selected_skin_id == b.selected_skin_id
            && a.selected_skin_found == b.selected_skin_found
            && a.settings == b.settings
            && a.skins.len() == b.skins.len()
            && a.skins.iter().zip(&b.skins).all(|(x, y)| {
                (&x.id, &x.name, &x.creator, x.protected, x.delete_pending, x.selected, &x.class, x.files.len())
                    == (&y.id, &y.name, &y.creator, y.protected, y.delete_pending, y.selected, &y.class, y.files.len())
                    && x.files.iter().eq(y.files.iter())
            })
    }

    fn setup() -> (tempfile::TempDir, PathBuf, PathBuf) {
        let d = tempfile::tempdir().unwrap();
        let json = d.path().join("skins.json");
        std::fs::write(&json, JSON).unwrap();
        let cache = d.path().join("cache");
        (d, json, cache)
    }

    #[test]
    fn round_trip_equals_the_json_load() {
        let (_d, json, cache) = setup();
        let from_json = SkinIndex::load_with_cache(&json, None).unwrap();
        // First load writes, second reads the cache.
        let first = SkinIndex::load_with_cache(&json, Some(&cache)).unwrap();
        assert!(cache_file(&cache, &json).is_file(), "cache written");
        let stamp = Stamp::of(&json).unwrap();
        let cached = read(&cache, &json, stamp).expect("cache reads back");
        assert!(same(&from_json, &first));
        assert!(same(&from_json, &cached));
        assert_eq!(cached.skins[0].files.iter().nth(2), Some(("Sounds/a.wav", "22cc".into())));
        assert!(matches!(cached.skins[0].files, SkinFiles::Packed { .. }));
        assert!(cached.skins[1].protected && cached.skins[1].delete_pending && !cached.skins[1].selected);
    }

    #[test]
    fn changed_index_file_is_not_served_from_the_cache() {
        let (_d, json, cache) = setup();
        SkinIndex::load_with_cache(&json, Some(&cache)).unwrap();
        std::fs::write(&json, JSON.replace("Mine", "Mine2")).unwrap();
        let ix = SkinIndex::load_with_cache(&json, Some(&cache)).unwrap();
        assert_eq!(ix.skins[0].name, "Mine2");
        // And the cache now holds the new one.
        let cached = read(&cache, &json, Stamp::of(&json).unwrap()).unwrap();
        assert_eq!(cached.skins[0].name, "Mine2");
        // A stamp that differs in size or time never matches.
        let mut s = Stamp::of(&json).unwrap();
        s.nanos ^= 1;
        assert!(read(&cache, &json, s).is_none());
    }

    #[test]
    fn damaged_cache_is_ignored() {
        let (_d, json, cache) = setup();
        SkinIndex::load_with_cache(&json, Some(&cache)).unwrap();
        let file = cache_file(&cache, &json);
        let good = std::fs::read(&file).unwrap();
        let stamp = Stamp::of(&json).unwrap();
        for bad in [
            good[..good.len() - 1].to_vec(),
            good[..good.len() / 2].to_vec(),
            Vec::new(),
            {
                let mut v = good.clone();
                let m = v.len() / 2;
                v[m] ^= 0x40;
                v
            },
            {
                let mut v = good.clone();
                v[0] = b'X';
                v
            },
        ] {
            assert!(decode(bad.clone(), stamp).is_none());
            std::fs::write(&file, &bad).unwrap();
            let ix = SkinIndex::load_with_cache(&json, Some(&cache)).unwrap();
            assert_eq!(ix.skins.len(), 2, "falls back to the JSON");
            // The damaged file was replaced by a good one.
            assert!(read(&cache, &json, stamp).is_some());
        }
    }

    #[test]
    fn json_errors_are_still_errors() {
        let d = tempfile::tempdir().unwrap();
        let json = d.path().join("skins.json");
        std::fs::write(&json, r#"{"schema": 2, "files_root": "x", "skins": []}"#).unwrap();
        assert!(SkinIndex::load_with_cache(&json, Some(&d.path().join("c"))).is_err());
    }
}
