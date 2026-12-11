//! The user's osu! stable `Songs` folder: one folder per set, each with `.osu` files, read in place and never written.
//!
//! Scanning ~25k folders cold is slow, so the result is kept in a cache file (`stable-index-v1.bin` in the cache
//! folder). [`Library::open_with_stable`](crate::Library::open_with_stable) only reads that file (fast);
//! [`refresh_stable_cache`] brings it up to date by re-reading the folders whose modified time changed (a folder's
//! time changes when a file is added, removed or renamed in it) or whose `.osu` files' size or modified time
//! changed (saving a `.osu` in place does not change its folder's time on NTFS), and is meant to run on a
//! background thread.

use crate::cache::{In, Out, checked_body, many};
use crate::{osu_header, BeatmapSet, Difficulty, LibraryError, SetFiles, Source};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Condvar, Mutex};
use std::time::UNIX_EPOCH;

const MAGIC: &[u8; 8] = b"OSRSSTB\0";
const VERSION: u32 = 4; // 2: AR, CS, OD, HP; 3: tags and source; 4: per-.osu size and modified time
const END: u64 = 0x4F53_5253_5354_4221;

/// What identifies one `.osu` file of a set folder: its name, size and modified time
/// (nanoseconds since 1970). Compared on every refresh, so editing a `.osu` in place —
/// which leaves the folder's modified time unchanged on NTFS — is still seen.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct OsuStamp {
    pub name: String,
    pub len: u64,
    pub mtime_ns: u64,
}

/// What was read from one set folder.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct FolderRec {
    pub name: String,
    /// Folder modified time, nanoseconds since 1970.
    pub mtime_ns: u64,
    /// Size and modified time of each `.osu` file read, in file-name order.
    pub osu_stamps: Vec<OsuStamp>,
    pub title: String,
    pub artist: String,
    pub creator: String,
    pub tags: String,
    pub song_source: String,
    pub online_id: Option<u64>,
    /// osu!standard difficulties only (empty for a folder without any); `osu_ref` is the `.osu` file name.
    pub diffs: Vec<Difficulty>,
}

/// What a [`refresh_stable_cache`] did.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct StableRefresh {
    /// Set folders found in the Songs folder.
    pub folders: usize,
    /// Folders read again (new, their modified time changed, or a `.osu` file's size or time changed).
    pub rescanned: usize,
    /// Cached folders that no longer exist.
    pub removed: usize,
    /// Whether the cache file was written.
    pub written: bool,
}

/// A live view of a [`refresh_stable_cache_with`] run, shared with the thread that watches it (put it in an `Arc`):
/// how many folders are read, whether it is done, and a pause switch the scan threads obey between folders.
#[derive(Debug, Default)]
pub struct ScanProgress {
    done: AtomicUsize,
    total: AtomicUsize,
    finished: AtomicBool,
    paused: Mutex<bool>,
    resume: Condvar,
    result: Mutex<Option<Result<StableRefresh, String>>>,
}

impl ScanProgress {
    pub fn new() -> Self {
        Self::default()
    }

    /// Folders read so far, and the number to read in all (0 until the cache is compared with the folder).
    pub fn counts(&self) -> (usize, usize) {
        (self.done.load(Ordering::Relaxed), self.total.load(Ordering::Relaxed))
    }

    /// The run has ended (with a result or an error, see [`ScanProgress::take_result`]).
    pub fn is_finished(&self) -> bool {
        self.finished.load(Ordering::Acquire)
    }

    /// Stops the scan threads before their next folder (`true`), or lets them go on (`false`). A folder already being
    /// read is finished first.
    pub fn set_paused(&self, paused: bool) {
        *self.paused.lock().unwrap_or_else(|e| e.into_inner()) = paused;
        if !paused {
            self.resume.notify_all();
        }
    }

    /// Blocks (asleep, no spinning) while paused.
    fn wait_while_paused(&self) {
        let mut g = self.paused.lock().unwrap_or_else(|e| e.into_inner());
        while *g {
            g = self.resume.wait(g).unwrap_or_else(|e| e.into_inner());
        }
    }

    /// The outcome once finished; taken once (a second call gives `None`).
    pub fn take_result(&self) -> Option<Result<StableRefresh, String>> {
        self.result.lock().unwrap_or_else(|e| e.into_inner()).take()
    }
}

/// The cache file inside `cache_dir`.
pub fn stable_cache_file(cache_dir: &Path) -> PathBuf {
    cache_dir.join("stable-index-v1.bin")
}

fn mtime_ns(m: &std::fs::Metadata) -> u64 {
    m.modified()
        .ok()
        .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
        .map_or(0, |d| d.as_nanos().min(u128::from(u64::MAX)) as u64)
}

/// Reads the `.osu` files directly in the folder. Unreadable files are skipped. Read-only.
fn scan_folder(songs: &Path, name: &str, folder_mtime_ns: u64) -> FolderRec {
    let dir = songs.join(name);
    let mut rec = FolderRec { name: name.to_string(), mtime_ns: folder_mtime_ns, osu_stamps: Vec::new(), title: String::new(), artist: String::new(), creator: String::new(), tags: String::new(), song_source: String::new(), online_id: None, diffs: Vec::new() };
    let Ok(rd) = std::fs::read_dir(&dir) else { return rec };
    let mut files: Vec<String> = rd
        .filter_map(Result::ok)
        .filter(|e| e.file_type().is_ok_and(|t| t.is_file()))
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .filter(|n| n.to_ascii_lowercase().ends_with(".osu"))
        .collect();
    files.sort();
    for f in files {
        let Ok(meta) = std::fs::metadata(dir.join(&f)) else { continue };
        // A giant `.osu` is stamped but never read, so a later refresh knows it is unchanged and skips it again.
        rec.osu_stamps.push(OsuStamp { name: f.clone(), len: meta.len(), mtime_ns: mtime_ns(&meta) });
        let Ok(Some(bytes)) = crate::import::read_capped(&dir.join(&f), crate::import::MAX_OSU_BYTES) else { continue };
        let h = osu_header::parse(&bytes);
        if h.mode != 0 {
            continue;
        }
        if rec.diffs.is_empty() {
            rec.title = h.title;
            rec.artist = h.artist;
            rec.creator = h.creator;
            rec.tags = h.tags;
            rec.song_source = h.song_source;
            rec.online_id = h.set_id;
        }
        rec.diffs.push(Difficulty {
            name: h.version,
            audio_file: h.audio,
            background_file: h.background,
            length_ms: h.length_ms,
            bpm: h.bpm,
            star_rating: None,
            md5: Some(format!("{:x}", md5::compute(&bytes))),
            last_played_ms: None,
            preview_time_ms: h.preview_time_ms,
            approach_rate: h.approach_rate,
            circle_size: h.circle_size,
            overall_difficulty: h.overall_difficulty,
            drain_rate: h.drain_rate,
            osu_ref: f,
        });
    }
    rec
}

/// The set folders of `songs` with their modified times, sorted by name.
fn list_folders(songs: &Path) -> Result<Vec<(String, u64)>, LibraryError> {
    let rd = std::fs::read_dir(songs).map_err(|e| LibraryError::io(songs, e))?;
    let mut v: Vec<(String, u64)> = rd
        .filter_map(Result::ok)
        .filter(|e| e.file_type().is_ok_and(|t| t.is_dir()))
        .filter_map(|e| {
            let name = e.file_name().to_string_lossy().into_owned();
            // Not `e.metadata()`: NTFS lists a folder's modified time late; the folder itself has it right.
            let m = std::fs::metadata(e.path()).ok()?;
            Some((name, mtime_ns(&m)))
        })
        .collect();
    v.sort();
    Ok(v)
}

/// Size and modified time of each `.osu` file directly in `dir`, in file-name order (a cheap
/// `stat` per file, no reading). `None` when the folder or a file cannot be stated, which the
/// caller treats as changed.
fn osu_stamps_of(dir: &Path) -> Option<Vec<OsuStamp>> {
    let rd = std::fs::read_dir(dir).ok()?;
    let mut v = Vec::new();
    for e in rd.filter_map(Result::ok) {
        if !e.file_type().is_ok_and(|t| t.is_file()) {
            continue;
        }
        let name = e.file_name().to_string_lossy().into_owned();
        if !name.to_ascii_lowercase().ends_with(".osu") {
            continue;
        }
        let m = std::fs::metadata(e.path()).ok()?;
        v.push(OsuStamp { name, len: m.len(), mtime_ns: mtime_ns(&m) });
    }
    v.sort_by(|a, b| a.name.cmp(&b.name));
    Some(v)
}

/// Whether the `.osu` files of `songs/<name>` are exactly the ones a cached record was read from.
fn osu_stamps_match(songs: &Path, name: &str, cached: &[OsuStamp]) -> bool {
    osu_stamps_of(&songs.join(name)).is_some_and(|cur| cur == cached)
}

/// Reads the listed folders on several threads, results in the order given.
fn scan_many(songs: &Path, todo: &[(String, u64)], progress: &ScanProgress) -> Vec<FolderRec> {
    let threads = std::thread::available_parallelism().map_or(4, |n| n.get()).clamp(1, 8).min(todo.len().max(1));
    let next = AtomicUsize::new(0);
    let mut parts: Vec<Vec<(usize, FolderRec)>> = Vec::new();
    std::thread::scope(|s| {
        let handles: Vec<_> = (0..threads)
            .map(|_| {
                s.spawn(|| {
                    let mut out = Vec::new();
                    loop {
                        progress.wait_while_paused();
                        let i = next.fetch_add(1, Ordering::Relaxed);
                        let Some((name, t)) = todo.get(i) else { break };
                        out.push((i, scan_folder(songs, name, *t)));
                        progress.done.fetch_add(1, Ordering::Relaxed);
                    }
                    out
                })
            })
            .collect();
        for h in handles {
            parts.push(h.join().unwrap_or_default());
        }
    });
    let mut all: Vec<(usize, FolderRec)> = parts.into_iter().flatten().collect();
    all.sort_by_key(|(i, _)| *i);
    all.into_iter().map(|(_, r)| r).collect()
}

/// Brings the cache file for `songs` up to date: reads only the folders that are new or whose modified time changed,
/// drops the ones that are gone, and writes the file (atomically) when anything changed. `songs` is only read.
pub fn refresh_stable_cache(songs: &Path, cache_dir: &Path) -> Result<StableRefresh, LibraryError> {
    refresh_stable_cache_with(songs, cache_dir, &ScanProgress::new())
}

/// [`refresh_stable_cache`] that reports through `progress` (and obeys its pause switch). `progress` is marked
/// finished on every way out, with the result kept for [`ScanProgress::take_result`].
pub fn refresh_stable_cache_with(songs: &Path, cache_dir: &Path, progress: &ScanProgress) -> Result<StableRefresh, LibraryError> {
    let r = refresh_inner(songs, cache_dir, progress);
    *progress.result.lock().unwrap_or_else(|e| e.into_inner()) = Some(r.as_ref().copied().map_err(ToString::to_string));
    progress.finished.store(true, Ordering::Release);
    r
}

fn refresh_inner(songs: &Path, cache_dir: &Path, progress: &ScanProgress) -> Result<StableRefresh, LibraryError> {
    let listed = list_folders(songs)?;
    let file = stable_cache_file(cache_dir);
    let cached = std::fs::read(&file).ok().and_then(|b| decode(&b, songs, true));
    let had_cache = cached.is_some();
    let mut old: HashMap<String, FolderRec> = cached.unwrap_or_default().into_iter().map(|r| (r.name.clone(), r)).collect();
    let mut keep: Vec<Option<FolderRec>> = Vec::with_capacity(listed.len());
    let mut todo: Vec<(String, u64)> = Vec::new();
    for (name, t) in &listed {
        match old.remove(name) {
            Some(r) if r.mtime_ns == *t && osu_stamps_match(songs, name, &r.osu_stamps) => keep.push(Some(r)),
            _ => {
                keep.push(None);
                todo.push((name.clone(), *t));
            }
        }
    }
    let removed = old.len();
    progress.total.store(todo.len(), Ordering::Relaxed);
    let mut fresh = scan_many(songs, &todo, progress).into_iter();
    let recs: Vec<FolderRec> = keep.into_iter().map(|k| k.or_else(|| fresh.next()).expect("one fresh record per gap")).collect();
    let mut stats = StableRefresh { folders: recs.len(), rescanned: todo.len(), removed, written: false };
    if todo.is_empty() && removed == 0 && had_cache {
        return Ok(stats);
    }
    std::fs::create_dir_all(cache_dir).map_err(|e| LibraryError::io(cache_dir, e))?;
    let tmp = file.with_extension(format!("tmp{}", std::process::id()));
    std::fs::write(&tmp, encode(songs, &recs)).map_err(|e| LibraryError::io(&tmp, e))?;
    if let Err(e) = std::fs::rename(&tmp, &file) {
        let _ = std::fs::remove_file(&tmp);
        return Err(LibraryError::io(&file, e));
    }
    stats.written = true;
    Ok(stats)
}

/// The records of the cache file for `songs`; `None` without a usable cache. The per-file stamps are skipped
/// (not decoded; ~150 ms on the player's 29 MB cache): only the background refresh compares them.
pub(crate) fn load_cached(songs: &Path, cache_dir: &Path) -> Option<Vec<FolderRec>> {
    decode(&std::fs::read(stable_cache_file(cache_dir)).ok()?, songs, false)
}

/// The folder as a set; `None` when it has no osu!standard difficulty.
pub(crate) fn to_set(songs: &Path, r: FolderRec) -> Option<BeatmapSet> {
    if r.diffs.is_empty() {
        return None;
    }
    Some(BeatmapSet {
        title: r.title,
        artist: r.artist,
        creator: r.creator,
        online_id: r.online_id,
        date_added_ms: None,
        source: Source::Stable,
        tags: r.tags,
        song_source: r.song_source,
        user_tags: Vec::new(),
        difficulties: r.diffs,
        files: SetFiles::Folder(songs.join(&r.name)),
    })
}

fn encode(songs: &Path, recs: &[FolderRec]) -> Vec<u8> {
    let mut o = Out(Vec::with_capacity(recs.len() * 300));
    o.0.extend_from_slice(MAGIC);
    o.u32(VERSION);
    o.str(&songs.to_string_lossy());
    o.u32(recs.len() as u32);
    for r in recs {
        o.str(&r.name);
        o.u64(r.mtime_ns);
        o.str(&r.title);
        o.str(&r.artist);
        o.str(&r.creator);
        o.str(&r.tags);
        o.str(&r.song_source);
        o.opt(r.online_id, Out::u64);
        o.u32(r.diffs.len() as u32);
        for d in &r.diffs {
            o.str(&d.name);
            o.str(&d.audio_file);
            o.str(&d.background_file);
            o.f64(d.length_ms);
            o.f64(d.bpm);
            o.opt(d.md5.as_deref(), Out::str);
            o.opt(d.preview_time_ms, Out::i64);
            o.f32(d.approach_rate);
            o.f32(d.circle_size);
            o.f32(d.overall_difficulty);
            o.f32(d.drain_rate);
            o.str(&d.osu_ref);
        }
        o.u32(r.osu_stamps.len() as u32);
        for s in &r.osu_stamps {
            o.str(&s.name);
            o.u64(s.len);
            o.u64(s.mtime_ns);
        }
    }
    o.finish(END)
}

fn decode(b: &[u8], songs: &Path, with_stamps: bool) -> Option<Vec<FolderRec>> {
    let mut i = In { b: checked_body(b, END)?, at: 0 };
    if i.take(8)? != MAGIC || i.u32()? != VERSION || Path::new(&i.str()?) != songs {
        return None;
    }
    let recs = many(&mut i, 30, |i| {
        let name = i.str()?;
        let mtime_ns = i.u64()?;
        let (title, artist, creator, tags, song_source) = (i.str()?, i.str()?, i.str()?, i.str()?, i.str()?);
        let online_id = i.opt(|i| i.u64())?;
        let diffs = many(&mut *i, 30, |i| {
            Some(Difficulty {
                name: i.str()?,
                audio_file: i.str()?,
                background_file: i.str()?,
                length_ms: i.f64()?,
                bpm: i.f64()?,
                star_rating: None,
                md5: i.opt(|i| i.str())?,
                last_played_ms: None,
                preview_time_ms: i.opt(|i| i.i64())?,
                approach_rate: i.f32()?,
                circle_size: i.f32()?,
                overall_difficulty: i.f32()?,
                drain_rate: i.f32()?,
                osu_ref: i.str()?,
            })
        })?;
        // One loop for both paths: without stamps the name bytes are consumed without validating or allocating.
        let ns = i.count(20)?;
        let mut osu_stamps = Vec::with_capacity(if with_stamps { ns } else { 0 });
        for _ in 0..ns {
            let n = i.u32()? as usize;
            let name = i.take(n)?;
            let (len, mtime_ns) = (i.u64()?, i.u64()?);
            if with_stamps {
                osu_stamps.push(OsuStamp { name: std::str::from_utf8(name).ok()?.to_owned(), len, mtime_ns });
            }
        }
        Some(FolderRec { name, mtime_ns, osu_stamps, title, artist, creator, tags, song_source, online_id, diffs })
    })?;
    (i.at == i.b.len()).then_some(recs)
}
