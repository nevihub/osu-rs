//! A binary copy of the parsed lazer index, so start-up does not parse 8 MB of JSON.
//!
//! A plain file under a cache folder (by default `%APPDATA%\osu-rs\cache`; never `reference/` or lazer's folder),
//! keyed by the index's full stamp (size, modified time, header bytes). A differing stamp or unparsable cache is
//! ignored and rewritten after the load; writing is best effort (a read-only disk only costs the speed-up).

use crate::lazer::Loaded;
use crate::{BeatmapSet, Collection, Difficulty, LazerFiles, OsuFiles, SetFiles, Source, ThemedSet};
use osu_core::{SongSet, Text};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::UNIX_EPOCH;

const MAGIC: &[u8; 8] = b"OSRSLIB\0";
/// Bump when the layout changes.
const VERSION: u32 = 8; // 3: root is stored resolved (a relative files_root is relative to the index folder); 4: AR, CS, OD, HP; 5: tags, source, user tags; 6: collection id; 7: the themed (Protected) sets, so the realm path can use the cache too; 8: title_unicode, artist_unicode (an older cache is refused, never served stale)
const END: u64 = 0x4F53_5253_454E_4421;

/// What identifies the index file a cache was made from.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) struct Stamp {
    pub len: u64,
    pub secs: u64,
    pub nanos: u32,
    /// The file's first bytes: Realm rewrites its 24-byte header at every commit, even in place.
    pub head: [u8; HEAD_LEN],
}
/// Leading bytes the stamp keeps (Realm's file header).
const HEAD_LEN: usize = 24;

impl Stamp {
    pub fn of(path: &Path) -> Option<Self> {
        let m = std::fs::metadata(path).ok()?;
        let d = m.modified().ok()?.duration_since(UNIX_EPOCH).ok()?;
        // Read-only and shared, like the realm copy in `lazer_data`; a shorter file leaves zeros.
        let mut head = [0u8; HEAD_LEN];
        let mut f = std::fs::File::open(path).ok()?;
        let mut got = 0;
        while got < HEAD_LEN {
            match std::io::Read::read(&mut f, &mut head[got..]) {
                Ok(0) => break,
                Ok(n) => got += n,
                Err(_) => return None,
            }
        }
        Some(Self { len: m.len(), secs: d.as_secs(), nanos: d.subsec_nanos(), head })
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
    /// Writes strings back to back, in the order given (the metadata runs the caches store).
    pub(crate) fn strs(&mut self, ss: &[&str]) {
        for s in ss {
            self.str(s);
        }
    }
    pub(crate) fn opt<T>(&mut self, value: Option<T>, write: impl FnOnce(&mut Self, T)) {
        self.u8(u8::from(value.is_some()));
        if let Some(value) = value {
            write(self, value);
        }
    }
    /// A file for memory, not for a cache file: 32 bytes for a sha256 in lower case, else the text.
    pub(crate) fn file(&mut self, file: &str) {
        if file.len() == 64 && file.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f')) {
            let digit = |b: u8| (b & 15) + 9 * (b >> 6);
            self.u8(1);
            self.0.extend(file.as_bytes().as_chunks().0.iter().map(|&[h, l]| digit(h) << 4 | digit(l)));
        } else {
            self.u8(2);
            self.str(file);
        }
    }
    /// Appends the checksum and end marker every cache file ends with.
    pub(crate) fn finish(self, end: u64) -> Vec<u8> {
        let mut o = self;
        let sum = checksum(&o.0);
        o.u64(sum);
        o.u64(end);
        o.0
    }
}

/// The difficulties of a set and their `.osu` files as the caches store them, shared by all three layouts.
/// The lazer cache (`full`) also keeps the
/// star rating and last-played time; the stable and imported caches never have them, so they store neither and
/// those read back as `None`. The field order is each cache's existing wire format: do not reorder.
pub(crate) fn encode_diffs(o: &mut Out, set: &SongSet, files: &OsuFiles, full: bool) {
    o.u32(set.difficulties.len() as u32);
    for (n, d) in set.difficulties.iter().enumerate() {
        encode_diff(o, d, &files.get(set, n).expect("a file for each difficulty"), full);
    }
}

fn encode_diff(o: &mut Out, d: &Difficulty, file: &str, full: bool) {
    o.str(&d.name);
    o.str(&d.audio_file);
    o.str(&d.background_file);
    o.f64(d.length_ms);
    o.f64(d.bpm);
    if full {
        o.opt(d.star_rating, Out::f64);
    }
    o.opt(d.md5.as_ref(), |o, m| m.with_str(|s| o.str(s)));
    if full {
        o.opt(d.last_played_ms, Out::i64);
    }
    o.opt(d.preview_time_ms, Out::i64);
    o.f32(d.approach_rate);
    o.f32(d.circle_size);
    o.f32(d.overall_difficulty);
    o.f32(d.drain_rate);
    o.str(file);
}

/// What [`encode_diffs`] wrote, the files for [`OsuFiles::of`]. The difficulties mostly name one song and one background: those share their text.
pub(crate) fn decode_diffs<'a>(i: &mut In<'a>, full: bool) -> Option<(Arc<[Difficulty]>, Vec<&'a str>)> {
    let (mut audio, mut background) = (Text::default(), Text::default());
    let mut files = Vec::with_capacity(16);
    let rows = many(i, 30, |i| {
        let row = decode_diff(i, full, &mut audio, &mut background)?;
        files.push(i.text()?);
        Some(row)
    })?;
    Some((rows.into(), files))
}

fn decode_diff(i: &mut In<'_>, full: bool, audio: &mut Text, background: &mut Text) -> Option<Difficulty> {
    Some(Difficulty {
        name: i.shared(&Text::default())?,
        audio_file: i.text_after(audio)?,
        background_file: i.text_after(background)?,
        length_ms: i.f64()?,
        bpm: i.f64()?,
        star_rating: if full { i.opt(|i| i.f64())? } else { None },
        md5: i.opt(|i| i.text())?,
        last_played_ms: if full { i.opt(|i| i.i64())? } else { None },
        preview_time_ms: i.opt(|i| i.i64())?,
        approach_rate: i.f32()?,
        circle_size: i.f32()?,
        overall_difficulty: i.f32()?,
        drain_rate: i.f32()?,
        rare: None,
    })
}

/// Modified time of `m` in nanoseconds since 1970 (0 when the filesystem gives none): the stamp the stable and
/// imported caches key a `.osu` file by.
pub(crate) fn mtime_ns(m: &std::fs::Metadata) -> u64 {
    m.modified().ok().and_then(|t| t.duration_since(UNIX_EPOCH).ok()).map_or(0, |d| d.as_nanos().min(u128::from(u64::MAX)) as u64)
}

/// One lazer set (`SetFiles::Lazer` only: imported and stable sets are rebuilt from disk, never cached).
fn encode_set(o: &mut Out, s: &BeatmapSet) -> Option<()> {
    o.strs(&[&s.title, &s.title_unicode, &s.artist, &s.artist_unicode, &s.creator]);
    o.opt(s.online_id, Out::u64);
    o.opt(s.date_added_ms, Out::i64);
    o.strs(&[&s.tags, &s.song_source]);
    o.u32(s.user_tags.len() as u32);
    for t in &s.user_tags {
        o.str(t);
    }
    let SetFiles::Lazer(files) = &s.files else { return None };
    o.str(&files.blob());
    encode_diffs(o, s, &s.osu_files, true);
    Some(())
}

fn encode(stamp: Stamp, l: &Loaded) -> Option<Vec<u8>> {
    let mut o = Out(Vec::with_capacity(stamp.len as usize / 2 + 4096));
    o.0.extend_from_slice(MAGIC);
    o.u32(VERSION);
    o.u64(stamp.len);
    o.u64(stamp.secs);
    o.u32(stamp.nanos);
    o.0.extend_from_slice(&stamp.head);
    o.str(&l.root.to_string_lossy());
    o.u32(l.collections.len() as u32);
    for c in &l.collections {
        o.str(&c.id);
        o.str(&c.name);
        o.u32(c.md5s.len() as u32);
        for m in &c.md5s { o.str(m); }
    }
    o.u32(l.sets.len() as u32);
    for s in &l.sets {
        encode_set(&mut o, s)?;
    }
    o.u32(l.themed.len() as u32);
    for t in &l.themed {
        o.str(&t.hash);
        encode_set(&mut o, &t.set)?;
    }
    Some(o.finish(END))
}

/// A fast 64-bit hash over 8-byte lanes (about 0.1 ms per MB): a damaged cache must not load as a wrong library.
pub(crate) fn checksum(b: &[u8]) -> u64 {
    let mut h: u64 = 0x9E37_79B9_7F4A_7C15 ^ b.len() as u64;
    let mut i = 0;
    while i + 8 <= b.len() {
        let w = u64::from_le_bytes(b[i..i + 8].try_into().expect("8 bytes"));
        h = (h ^ w).rotate_left(29).wrapping_mul(0xFF51_AFD7_ED55_8CCD);
        i += 8;
    }
    for &x in &b[i..] {
        h = (h ^ u64::from(x)).rotate_left(29).wrapping_mul(0xFF51_AFD7_ED55_8CCD);
    }
    h ^ (h >> 32)
}

/// The body of a cache file (everything before the checksum and `end` trailer), when the trailer checks out.
pub(crate) fn checked_body(b: &[u8], end: u64) -> Option<&[u8]> {
    let body_len = b.len().checked_sub(16)?;
    (u64::from_le_bytes(b[body_len + 8..].try_into().ok()?) == end && u64::from_le_bytes(b[body_len..body_len + 8].try_into().ok()?) == checksum(&b[..body_len])).then_some(&b[..body_len])
}

/// Writes `bytes` to `file` (in `dir`, created when missing) by way of a sibling temp file and a rename, the
/// atomic best-effort write every cache file shares. `false` when any step fails; the temp file is removed then.
pub(crate) fn write_atomic(dir: &Path, file: &Path, bytes: &[u8]) -> bool {
    if std::fs::create_dir_all(dir).is_err() {
        return false;
    }
    let tmp = file.with_extension(format!("tmp{}", std::process::id()));
    if std::fs::write(&tmp, bytes).is_err() {
        return false;
    }
    if std::fs::rename(&tmp, file).is_err() {
        let _ = std::fs::remove_file(&tmp);
        return false;
    }
    true
}

/// Writes the cache for `index` (best effort). Returns whether it was written.
pub(crate) fn write(dir: &Path, index: &Path, stamp: Stamp, l: &Loaded) -> bool {
    encode(stamp, l).is_some_and(|bytes| write_atomic(dir, &cache_file(dir, index), &bytes))
}

// ---- reading ----

/// An in-memory file reference from `Out::file`. Scanning a set only needs
/// the names, so leave the hashes packed until a file is requested.
pub(crate) enum FileRef<'a> {
    Hash(&'a [u8]),
    Text(&'a str),
}

impl FileRef<'_> {
    pub(crate) fn append_to(self, out: &mut String) {
        match self {
            Self::Hash(bytes) => {
                out.reserve(64);
                for &b in bytes {
                    let hex = b"0123456789abcdef";
                    out.push(hex[usize::from(b >> 4)] as char);
                    out.push(hex[usize::from(b & 15)] as char);
                }
            }
            Self::Text(name) => out.push_str(name),
        }
    }

    pub(crate) fn into_string(self) -> String {
        let mut out = String::new();
        self.append_to(&mut out);
        out
    }
}

pub(crate) struct In<'a> {
    pub(crate) b: &'a [u8],
    pub(crate) at: usize,
    /// Texts read lately with their hashes, by hash (see [`Self::shared`]).
    seen: Vec<(u64, Text)>,
}
/// Slots of [`In::seen`]: few enough to stay in the processor's cache (65,536 made a start-up 20 ms slower).
const SEEN: usize = 1 << 12;

impl<'a> In<'a> {
    pub(crate) fn new(b: &'a [u8]) -> Self {
        Self { b, at: 0, seen: Vec::new() }
    }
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
    /// What [`Out::file`] wrote; `None` at the end and for any other byte, which is passed.
    pub(crate) fn file(&mut self) -> Option<FileRef<'a>> {
        match self.u8()? {
            1 => Some(FileRef::Hash(self.take(32)?)),
            2 => Some(FileRef::Text(self.text()?)),
            _ => None,
        }
    }
    pub(crate) fn text<T: From<&'a str>>(&mut self) -> Option<T> {
        let n = self.u32()? as usize;
        Some(std::str::from_utf8(self.take(n)?).ok()?.into())
    }
    /// [`Self::text`], kept once: a library names the same artists, mappers, files and difficulties over and over, `last` first of
    /// all. A text whose slot another one took since is only kept twice.
    fn shared(&mut self, last: &Text) -> Option<Text> {
        let text: &str = self.text()?;
        let n = text.len();
        if **last == *text {
            return Some(last.clone());
        }
        if self.seen.is_empty() {
            self.seen.resize(SEEN, (0, Text::default()));
        }
        // (its length and both ends: hashing all of it would cost more than the sharing saves)
        let end = |bytes: &[u8]| bytes.iter().fold(n as u64, |h, &x| h << 8 | u64::from(x));
        let hash = (end(&text.as_bytes()[..n.min(8)]) ^ end(&text.as_bytes()[n.saturating_sub(8)..]).rotate_left(29)).wrapping_mul(0xFF51_AFD7_ED55_8CCD);
        let slot = &mut self.seen[(hash >> 32) as usize % SEEN];
        if slot.0 != hash || *slot.1 != *text {
            *slot = (hash, text.into());
        }
        Some(slot.1.clone())
    }
    /// [`Self::shared`] with the text of the row before.
    fn text_after(&mut self, last: &mut Text) -> Option<Text> {
        *last = self.shared(last)?;
        Some(last.clone())
    }
    /// Reads `N` strings back to back (the run [`Out::strs`] wrote), in the order written.
    pub(crate) fn strs<const N: usize>(&mut self) -> Option<[Text; N]> {
        let mut out: [Text; N] = std::array::from_fn(|_| Text::default());
        for k in 0..N {
            out[k] = self.shared(&out[k.saturating_sub(1)])?;
        }
        Some(out)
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

/// A counted run of items (each at least `min` bytes): the count, the reserve and the decode loop caches share.
pub(crate) fn many<'a, T>(i: &mut In<'a>, min: usize, mut f: impl FnMut(&mut In<'a>) -> Option<T>) -> Option<Vec<T>> {
    let n = i.count(min)?;
    let mut v = Vec::with_capacity(n);
    for _ in 0..n {
        v.push(f(i)?);
    }
    Some(v)
}

fn decode_set(i: &mut In<'_>) -> Option<BeatmapSet> {
    let [title, title_unicode, artist, artist_unicode, creator] = i.strs()?;
    let online_id = i.opt(|i| i.u64())?;
    let date_added_ms = i.opt(|i| i.i64())?;
    let [tags, song_source] = i.strs()?;
    let user_tags = many(i, 4, |i| i.str())?;
    let blob: &str = i.text()?;
    // `name\0hash\0` pairs: an even number of NULs, and the blob ends with one.
    if blob.bytes().filter(|&c| c == 0).count() % 2 != 0 || (!blob.is_empty() && !blob.ends_with('\0')) {
        return None;
    }
    let (difficulties, files) = decode_diffs(i, true)?;
    let info = SongSet { title, title_unicode, artist, artist_unicode, creator, online_id, date_added_ms, tags, song_source, user_tags, difficulties };
    let osu_files = OsuFiles::of(&info, files);
    Some(BeatmapSet { info: info.into(), source: Source::Lazer, files: SetFiles::Lazer(LazerFiles::from_blob(blob)), osu_files })
}

fn decode(b: &[u8], want: Stamp) -> Option<Loaded> {
    let b = checked_body(b, END)?;
    let mut i = In::new(b);
    if i.take(8)? != MAGIC || i.u32()? != VERSION {
        return None;
    }
    (Stamp { len: i.u64()?, secs: i.u64()?, nanos: i.u32()?, head: i.take(HEAD_LEN)?.try_into().ok()? } == want).then_some(())?;
    let root = PathBuf::from(i.str()?);
    let collections = many(&mut i, 8, |i| Some(Collection { id: i.str()?, name: i.str()?, md5s: many(i, 4, |i| i.str())? }))?;
    let sets = many(&mut i, 20, decode_set)?;
    let themed = many(&mut i, 20, |i| Some(ThemedSet { hash: i.str()?, set: decode_set(i)? }))?;
    (i.at == b.len()).then_some(Loaded { root, sets, collections, themed })
}

/// The cached index if there is one that matches the index file as it is now.
pub(crate) fn read(dir: &Path, index: &Path, stamp: Stamp) -> Option<Loaded> {
    let bytes = std::fs::read(cache_file(dir, index)).ok()?;
    decode(&bytes, stamp)
}

#[cfg(test)]
#[path = "../tests/it/cache_tests.rs"]
mod tests;
