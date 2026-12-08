//! A binary copy of the parsed lazer index, so start-up does not parse 8 MB of JSON.
//!
//! The cache is a plain file under a cache folder (by default `%APPDATA%\osu-rs\cache`; never `reference/` and never
//! lazer's own folder). It holds the index's size and modified time; when either differs from the index file now, or
//! anything in the cache does not parse, the cache is ignored and written again after the JSON load. Writing is best
//! effort: a read-only disk only costs the speed-up.

use crate::lazer::Loaded;
use crate::{BeatmapSet, Collection, Difficulty, LazerFiles, SetFiles, Source};
use std::path::{Path, PathBuf};
use std::time::UNIX_EPOCH;

const MAGIC: &[u8; 8] = b"OSRSLIB\0";
/// Bump when the layout changes.
const VERSION: u32 = 6; // 3: root is stored resolved (a relative files_root is relative to the index folder); 4: AR, CS, OD, HP; 5: tags, source, user tags; 6: collection id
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
    if let Some(a) = std::env::var_os("APPDATA") {
        return Some(PathBuf::from(a).join("osu-rs").join("cache"));
    }
    if let Some(x) = std::env::var_os("XDG_CACHE_HOME") {
        return Some(PathBuf::from(x).join("osu-rs"));
    }
    std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".cache").join("osu-rs"))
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
    dir.join(format!("lazer-index-{h:016x}.bin"))
}

// ---- writing ----

pub(crate) struct Out(pub(crate) Vec<u8>);

impl Out {
    pub(crate) fn u8(&mut self, v: u8) {
        self.0.push(v);
    }
    pub(crate) fn u32(&mut self, v: u32) {
        self.0.extend_from_slice(&v.to_le_bytes());
    }
    pub(crate) fn u64(&mut self, v: u64) {
        self.0.extend_from_slice(&v.to_le_bytes());
    }
    pub(crate) fn i64(&mut self, v: i64) {
        self.0.extend_from_slice(&v.to_le_bytes());
    }
    pub(crate) fn f64(&mut self, v: f64) {
        self.0.extend_from_slice(&v.to_bits().to_le_bytes());
    }
    pub(crate) fn f32(&mut self, v: f32) {
        self.0.extend_from_slice(&v.to_bits().to_le_bytes());
    }
    pub(crate) fn str(&mut self, s: &str) {
        self.u32(s.len() as u32);
        self.0.extend_from_slice(s.as_bytes());
    }
    pub(crate) fn opt_i64(&mut self, v: Option<i64>) {
        match v {
            Some(v) => {
                self.u8(1);
                self.i64(v);
            }
            None => self.u8(0),
        }
    }
    pub(crate) fn opt_u64(&mut self, v: Option<u64>) {
        match v {
            Some(v) => {
                self.u8(1);
                self.u64(v);
            }
            None => self.u8(0),
        }
    }
    pub(crate) fn opt_f64(&mut self, v: Option<f64>) {
        match v {
            Some(v) => {
                self.u8(1);
                self.f64(v);
            }
            None => self.u8(0),
        }
    }
    pub(crate) fn opt_str(&mut self, v: &Option<String>) {
        match v {
            Some(s) => {
                self.u8(1);
                self.str(s);
            }
            None => self.u8(0),
        }
    }
}

fn encode(stamp: Stamp, l: &Loaded) -> Option<Vec<u8>> {
    let mut o = Out(Vec::with_capacity(stamp.len as usize / 2 + 4096));
    o.0.extend_from_slice(MAGIC);
    o.u32(VERSION);
    o.u64(stamp.len);
    o.u64(stamp.secs);
    o.u32(stamp.nanos);
    o.str(&l.root.to_string_lossy());
    o.u32(l.collections.len() as u32);
    for c in &l.collections {
        o.str(&c.id);
        o.str(&c.name);
        o.u32(c.md5s.len() as u32);
        for m in &c.md5s {
            o.str(m);
        }
    }
    o.u32(l.sets.len() as u32);
    for s in &l.sets {
        o.str(&s.title);
        o.str(&s.artist);
        o.str(&s.creator);
        o.opt_u64(s.online_id);
        o.opt_i64(s.date_added_ms);
        o.str(&s.tags);
        o.str(&s.song_source);
        o.u32(s.user_tags.len() as u32);
        for t in &s.user_tags {
            o.str(t);
        }
        let SetFiles::Lazer(files) = &s.files else { return None };
        o.str(files.blob());
        o.u32(s.difficulties.len() as u32);
        for d in &s.difficulties {
            o.str(&d.name);
            o.str(&d.audio_file);
            o.str(&d.background_file);
            o.f64(d.length_ms);
            o.f64(d.bpm);
            o.opt_f64(d.star_rating);
            o.opt_str(&d.md5);
            o.opt_i64(d.last_played_ms);
            o.opt_i64(d.preview_time_ms);
            o.f32(d.approach_rate);
            o.f32(d.circle_size);
            o.f32(d.overall_difficulty);
            o.f32(d.drain_rate);
            o.str(&d.osu_ref);
        }
    }
    let sum = checksum(&o.0);
    o.u64(sum);
    o.u64(END);
    Some(o.0)
}

/// A fast 64-bit hash over 8-byte lanes (about 0.1 ms per MB): a damaged cache must not load as a wrong library.
pub(crate) fn checksum(b: &[u8]) -> u64 {
    let mut h: u64 = 0x9E37_79B9_7F4A_7C15 ^ b.len() as u64;
    let mut lanes = b.chunks_exact(8);
    for l in &mut lanes {
        let w = u64::from_le_bytes(l.try_into().expect("8 bytes"));
        h = (h ^ w).rotate_left(29).wrapping_mul(0xFF51_AFD7_ED55_8CCD);
    }
    for &x in lanes.remainder() {
        h = (h ^ u64::from(x)).rotate_left(29).wrapping_mul(0xFF51_AFD7_ED55_8CCD);
    }
    h ^ (h >> 32)
}

/// Writes the cache for `index` (best effort). Returns whether it was written.
pub(crate) fn write(dir: &Path, index: &Path, stamp: Stamp, l: &Loaded) -> bool {
    let Some(bytes) = encode(stamp, l) else { return false };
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

pub(crate) struct In<'a> {
    pub(crate) b: &'a [u8],
    pub(crate) at: usize,
}

impl<'a> In<'a> {
    pub(crate) fn take(&mut self, n: usize) -> Option<&'a [u8]> {
        let end = self.at.checked_add(n)?;
        let s = self.b.get(self.at..end)?;
        self.at = end;
        Some(s)
    }
    pub(crate) fn u8(&mut self) -> Option<u8> {
        Some(self.take(1)?[0])
    }
    pub(crate) fn u32(&mut self) -> Option<u32> {
        Some(u32::from_le_bytes(self.take(4)?.try_into().ok()?))
    }
    pub(crate) fn u64(&mut self) -> Option<u64> {
        Some(u64::from_le_bytes(self.take(8)?.try_into().ok()?))
    }
    pub(crate) fn i64(&mut self) -> Option<i64> {
        Some(i64::from_le_bytes(self.take(8)?.try_into().ok()?))
    }
    pub(crate) fn f64(&mut self) -> Option<f64> {
        Some(f64::from_bits(self.u64()?))
    }
    pub(crate) fn f32(&mut self) -> Option<f32> {
        Some(f32::from_bits(self.u32()?))
    }
    pub(crate) fn str(&mut self) -> Option<String> {
        let n = self.u32()? as usize;
        Some(std::str::from_utf8(self.take(n)?).ok()?.to_owned())
    }
    /// A count that is plausible for the bytes left (each item takes at least `min` bytes).
    pub(crate) fn count(&mut self, min: usize) -> Option<usize> {
        let n = self.u32()? as usize;
        (n.checked_mul(min)? <= self.b.len() - self.at).then_some(n)
    }
    pub(crate) fn opt<T>(&mut self, f: impl FnOnce(&mut Self) -> Option<T>) -> Option<Option<T>> {
        match self.u8()? {
            0 => Some(None),
            1 => Some(Some(f(self)?)),
            _ => None,
        }
    }
}

fn decode(b: &[u8], want: Stamp) -> Option<Loaded> {
    // Checksum and end marker are the last 16 bytes.
    let body_len = b.len().checked_sub(16)?;
    if u64::from_le_bytes(b[body_len + 8..].try_into().ok()?) != END
        || u64::from_le_bytes(b[body_len..body_len + 8].try_into().ok()?) != checksum(&b[..body_len])
    {
        return None;
    }
    let b = &b[..body_len];
    let mut i = In { b, at: 0 };
    if i.take(8)? != MAGIC || i.u32()? != VERSION {
        return None;
    }
    let got = Stamp { len: i.u64()?, secs: i.u64()?, nanos: i.u32()? };
    if got != want {
        return None;
    }
    let root = PathBuf::from(i.str()?);
    let ncoll = i.count(8)?;
    let mut collections = Vec::with_capacity(ncoll);
    for _ in 0..ncoll {
        let id = i.str()?;
        let name = i.str()?;
        let n = i.count(4)?;
        let mut md5s = Vec::with_capacity(n);
        for _ in 0..n {
            md5s.push(i.str()?);
        }
        collections.push(Collection { id, name, md5s });
    }
    let nsets = i.count(20)?;
    let mut sets = Vec::with_capacity(nsets);
    for _ in 0..nsets {
        let title = i.str()?;
        let artist = i.str()?;
        let creator = i.str()?;
        let online_id = i.opt(|i| i.u64())?;
        let date_added_ms = i.opt(|i| i.i64())?;
        let tags = i.str()?;
        let song_source = i.str()?;
        let nut = i.count(4)?;
        let mut user_tags = Vec::with_capacity(nut);
        for _ in 0..nut {
            user_tags.push(i.str()?);
        }
        let blob = i.str()?;
        // `name\0hash\0` pairs: an even number of NULs, and the blob ends with one.
        if blob.bytes().filter(|&c| c == 0).count() % 2 != 0 || (!blob.is_empty() && !blob.ends_with('\0')) {
            return None;
        }
        let files = LazerFiles::from_blob(blob);
        let nd = i.count(30)?;
        let mut difficulties = Vec::with_capacity(nd);
        for _ in 0..nd {
            difficulties.push(Difficulty {
                name: i.str()?,
                audio_file: i.str()?,
                background_file: i.str()?,
                length_ms: i.f64()?,
                bpm: i.f64()?,
                star_rating: i.opt(|i| i.f64())?,
                md5: i.opt(|i| i.str())?,
                last_played_ms: i.opt(|i| i.i64())?,
                preview_time_ms: i.opt(|i| i.i64())?,
                approach_rate: i.f32()?,
                circle_size: i.f32()?,
                overall_difficulty: i.f32()?,
                drain_rate: i.f32()?,
                osu_ref: i.str()?,
            });
        }
        sets.push(BeatmapSet {
            title,
            artist,
            creator,
            online_id,
            date_added_ms,
            source: Source::Lazer,
            tags,
            song_source,
            user_tags,
            difficulties,
            files: SetFiles::Lazer(files),
        });
    }
    (i.at == b.len()).then_some(Loaded { root, sets, collections, themed: Vec::new() })
}

/// The cached index if there is one that matches the index file as it is now.
pub(crate) fn read(dir: &Path, index: &Path, stamp: Stamp) -> Option<Loaded> {
    let bytes = std::fs::read(cache_file(dir, index)).ok()?;
    decode(&bytes, stamp)
}
