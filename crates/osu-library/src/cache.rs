//! A binary copy of the parsed lazer index, so start-up does not parse 8 MB of JSON.
//!
//! A plain file under a cache folder (by default `%APPDATA%\osu-rs\cache`; never `reference/` or lazer's folder),
//! keyed by the index's full stamp (size, modified time, header bytes). A differing stamp or unparsable cache is
//! ignored and rewritten after the load; writing is best effort (a read-only disk only costs the speed-up).

use crate::lazer::Loaded;
use crate::{BeatmapSet, Collection, Difficulty, LazerFiles, SetFiles, Source, ThemedSet};
use std::path::{Path, PathBuf};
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
    /// Appends the checksum and end marker every cache file ends with.
    pub(crate) fn finish(self, end: u64) -> Vec<u8> {
        let mut o = self;
        let sum = checksum(&o.0);
        o.u64(sum);
        o.u64(end);
        o.0
    }
}

/// One difficulty as the caches store it, shared by all three layouts. The lazer cache (`full`) also keeps the
/// star rating and last-played time; the stable and imported caches never have them, so they store neither and
/// those read back as `None`. The field order is each cache's existing wire format: do not reorder.
pub(crate) fn encode_diff(o: &mut Out, d: &Difficulty, full: bool) {
    o.str(&d.name);
    o.str(&d.audio_file);
    o.str(&d.background_file);
    o.f64(d.length_ms);
    o.f64(d.bpm);
    if full {
        o.opt(d.star_rating, Out::f64);
    }
    o.opt(d.md5.as_deref(), Out::str);
    if full {
        o.opt(d.last_played_ms, Out::i64);
    }
    o.opt(d.preview_time_ms, Out::i64);
    o.f32(d.approach_rate);
    o.f32(d.circle_size);
    o.f32(d.overall_difficulty);
    o.f32(d.drain_rate);
    o.str(&d.osu_ref);
}

/// [`encode_diff`] read back.
pub(crate) fn decode_diff(i: &mut In<'_>, full: bool) -> Option<Difficulty> {
    Some(Difficulty {
        name: i.str()?,
        audio_file: i.str()?,
        background_file: i.str()?,
        length_ms: i.f64()?,
        bpm: i.f64()?,
        star_rating: if full { i.opt(|i| i.f64())? } else { None },
        md5: i.opt(|i| i.str())?,
        last_played_ms: if full { i.opt(|i| i.i64())? } else { None },
        preview_time_ms: i.opt(|i| i.i64())?,
        approach_rate: i.f32()?,
        circle_size: i.f32()?,
        overall_difficulty: i.f32()?,
        drain_rate: i.f32()?,
        osu_ref: i.str()?,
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
    o.str(files.blob());
    o.u32(s.difficulties.len() as u32);
    for d in &s.difficulties {
        encode_diff(o, d, true);
    }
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
    /// Reads `N` strings back to back (the run [`Out::strs`] wrote), in the order written.
    pub(crate) fn strs<const N: usize>(&mut self) -> Option<[String; N]> {
        let mut out: [String; N] = std::array::from_fn(|_| String::new());
        for slot in &mut out {
            *slot = self.str()?;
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
pub(crate) fn many<T>(i: &mut In<'_>, min: usize, mut f: impl FnMut(&mut In<'_>) -> Option<T>) -> Option<Vec<T>> {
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
    let blob = i.str()?;
    // `name\0hash\0` pairs: an even number of NULs, and the blob ends with one.
    if blob.bytes().filter(|&c| c == 0).count() % 2 != 0 || (!blob.is_empty() && !blob.ends_with('\0')) {
        return None;
    }
    let difficulties = many(i, 30, |i| decode_diff(i, true))?;
    Some(BeatmapSet {
        title,
        title_unicode,
        artist,
        artist_unicode,
        creator,
        online_id,
        date_added_ms,
        source: Source::Lazer,
        tags,
        song_source,
        user_tags,
        difficulties,
        files: SetFiles::Lazer(LazerFiles::from_blob(blob)),
    })
}

fn decode(b: &[u8], want: Stamp) -> Option<Loaded> {
    let b = checked_body(b, END)?;
    let mut i = In { b, at: 0 };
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
mod tests {
    use super::*;

    fn diff(name: &str) -> Difficulty {
        Difficulty {
            name: name.to_string(),
            audio_file: "audio.mp3".to_string(),
            background_file: String::new(),
            length_ms: 1234.5,
            bpm: 180.0,
            star_rating: Some(6.25),
            md5: Some("0123456789abcdef0123456789abcdef".to_string()),
            last_played_ms: Some(-1),
            preview_time_ms: None,
            approach_rate: 9.0,
            circle_size: 4.5,
            overall_difficulty: 8.0,
            drain_rate: 6.0,
            osu_ref: "hash-a".to_string(),
        }
    }

    fn set(title: &str) -> BeatmapSet {
        BeatmapSet {
            title: title.to_string(),
            title_unicode: format!("{title}\u{8a9e}"),
            artist: "Artist".to_string(),
            artist_unicode: "\u{6b4c}\u{624b}".to_string(),
            creator: "Creator".to_string(),
            online_id: Some(42),
            date_added_ms: Some(1_700_000_000_000),
            source: Source::Lazer,
            tags: "alpha beta".to_string(),
            song_source: "Some Game".to_string(),
            user_tags: vec!["speed".to_string()],
            difficulties: vec![diff("Hard"), diff("Insane")],
            files: SetFiles::Lazer(LazerFiles::from_blob("a.osu\0hash-a\0audio.mp3\0hash-b\0".to_string())),
        }
    }

    fn loaded(title: &str) -> Loaded {
        Loaded {
            root: PathBuf::from("/lazer/files"),
            sets: vec![set(title)],
            collections: vec![Collection { id: "c1".to_string(), name: "Favs".to_string(), md5s: vec!["m1".to_string()] }],
            themed: vec![ThemedSet { hash: "welcome-hash".to_string(), set: set("Welcome") }],
        }
    }

    /// A write under the realm's stamp reads back as exactly the fresh `Loaded`; any stamp change is a miss.
    #[test]
    fn realm_cache_round_trip_and_stamp_change() {
        let tmp = tempfile::tempdir().unwrap();
        let realm = tmp.path().join("client.realm");
        std::fs::write(&realm, b"realm bytes v1").unwrap();
        let stamp = Stamp::of(&realm).unwrap();
        let dir = tmp.path().join("cache");

        let fresh = loaded("Song v1");
        assert!(write(&dir, &realm, stamp, &fresh));

        let cached = read(&dir, &realm, stamp).expect("the cache written above");
        assert_eq!(cached, fresh, "the themed sets survive the cache");
        assert_eq!(cached.sets[0].title_unicode, "Song v1\u{8a9e}", "a distinct original title survives the cache");
        assert_eq!(cached.sets[0].artist_unicode, "\u{6b4c}\u{624b}");
        assert_eq!(cached.themed[0].set.title_unicode, "Welcome\u{8a9e}", "and so does a themed set's");

        assert!(read(&dir, &realm, Stamp { len: stamp.len + 1, ..stamp }).is_none());
        assert!(read(&dir, &realm, Stamp { secs: stamp.secs + 1, ..stamp }).is_none());
        assert!(read(&dir, &realm, Stamp { nanos: stamp.nanos + 1, ..stamp }).is_none());
        let mut head = stamp.head;
        head[0] ^= 1;
        assert!(read(&dir, &realm, Stamp { head, ..stamp }).is_none());

        std::fs::write(&realm, b"realm bytes v2, longer").unwrap();
        let stamp2 = Stamp::of(&realm).unwrap();
        assert_ne!(stamp2, stamp);
        let fresh2 = loaded("Song v2");
        assert!(write(&dir, &realm, stamp2, &fresh2));
        let cached2 = read(&dir, &realm, stamp2).expect("the rebuilt cache");
        assert_eq!(cached2, fresh2);
    }
}
