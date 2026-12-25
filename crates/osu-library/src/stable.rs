//! The user's osu! stable `Songs` folder: one folder per set, each with `.osu` files, read in place and never written.
//!
//! Scanning ~25k folders cold is slow, so the result is kept in a cache file (`stable-index-v1.bin` in the cache
//! folder). [`Library::open_with_stable`](crate::Library::open_with_stable) only reads that file (fast);
//! [`refresh_stable_cache`] brings it up to date by re-reading the folders whose modified time changed (a folder's
//! time changes when a file is added, removed or renamed in it) or whose `.osu` files' size or modified time
//! changed (saving a `.osu` in place does not change its folder's time on NTFS), and is meant to run on a
//! background thread.

use crate::cache::{In, Out, checked_body, decode_diffs, encode_diffs, many, mtime_ns};
use crate::{osu_header, BeatmapSet, Difficulty, LibraryError, OsuFiles, SetFiles, Source};
use osu_core::{SongSet, Text};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Condvar, Mutex};

const MAGIC: &[u8; 8] = b"OSRSSTB\0";
const VERSION: u32 = 5; // 2: AR, CS, OD, HP; 3: tags and source; 4: per-.osu size and modified time; 5: title_unicode, artist_unicode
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
    /// osu!standard difficulties only (none for a folder without any).
    pub info: SongSet,
    pub osu_files: OsuFiles,
}

impl FolderRec {
    /// Drops the difficulties `keep` refuses.
    pub fn retain(&mut self, mut keep: impl FnMut(&Difficulty) -> bool) {
        let rows = &self.info.difficulties;
        let refused: Vec<usize> = (0..rows.len()).filter(|&i| !keep(&rows[i])).collect();
        if !refused.is_empty() {
            let kept = |i: &usize| !refused.contains(i);
            let files: Vec<_> = (0..rows.len()).filter(kept).filter_map(|i| self.osu_files.get(&self.info, i)).collect();
            self.info.difficulties = rows.iter().enumerate().filter(|(i, _)| kept(i)).map(|(_, d)| d.clone()).collect();
            self.osu_files = OsuFiles::of(&self.info, files);
        }
    }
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

/// Reads the `.osu` files directly in the folder. Unreadable files are skipped. Read-only.
fn scan_folder(songs: &Path, name: &str, folder_mtime_ns: u64, files: Vec<OsuStamp>) -> FolderRec {
    let dir = songs.join(name);
    let mut rec = FolderRec { name: name.to_string(), mtime_ns: folder_mtime_ns, osu_stamps: Vec::new(), info: SongSet::default(), osu_files: OsuFiles::default() };
    let (mut rows, mut kept) = (Vec::new(), Vec::new());
    for stamp in &files {
        let Ok(Some(bytes)) = crate::import::read_capped(&dir.join(&stamp.name), crate::import::MAX_OSU_BYTES) else { continue };
        let h = osu_header::parse(&bytes);
        if h.mode != 0 {
            continue;
        }
        if rows.is_empty() {
            rec.info = h.info();
        }
        rows.push(h.row(&bytes));
        kept.push(&stamp.name);
    }
    rec.info.difficulties = rows.into();
    rec.osu_files = OsuFiles::of(&rec.info, kept);
    rec.osu_stamps = files;
    rec
}

struct Folder {
    name: String,
    modified: u64,
    /// [`digest`] of its `.osu` file stamps.
    digest: md5::Digest,
    /// The stamps, on a cold scan only: a play can hold the scan paused for its whole length, and for 20k folders they are over
    /// 10 MB. `None` for a list compared with a cache: the few folders that changed are listed again when they are read.
    files: Option<Vec<OsuStamp>>,
}

/// Changes with any file added, removed, renamed, resized or saved again.
fn digest(files: &[OsuStamp]) -> md5::Digest {
    let mut all = md5::Context::new();
    for f in files {
        for part in [&(f.name.len() as u64).to_le_bytes(), f.name.as_bytes(), &f.len.to_le_bytes(), &f.mtime_ns.to_le_bytes()] { all.consume(part); }
    }
    all.finalize()
}

fn linked(m: &std::fs::Metadata) -> bool {
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        if m.file_attributes() & 0x400 != 0 { return true; } // reparse point, including a junction
    }
    m.is_symlink()
}

/// The `.osu` files directly in `dir`, by name; `on_dir` gets the name and modified time of each folder in it.
fn list_files(dir: &Path, mut on_dir: impl FnMut(String, u64)) -> std::io::Result<Vec<OsuStamp>> {
    let mut files = Vec::new();
    for e in std::fs::read_dir(dir)?.flatten() {
        let Ok(kind) = e.file_type() else { continue };
        let Ok(name) = e.file_name().into_string() else { continue };
        if !kind.is_dir() && !(kind.is_file() && name.to_ascii_lowercase().ends_with(".osu")) { continue; }
        // NTFS directory enumeration can return stale timestamps.
        let Ok(m) = std::fs::symlink_metadata(e.path()) else { continue };
        if linked(&m) { continue; }
        if m.is_dir() {
            on_dir(name, mtime_ns(&m));
        } else if m.is_file() {
            files.push(OsuStamp { name, len: m.len(), mtime_ns: mtime_ns(&m) });
        }
    }
    files.sort_by(|a, b| a.name.cmp(&b.name));
    Ok(files)
}

/// Visit each directory once, including sets inside packs. A `cold` scan reads every folder, so it keeps the file stamps.
fn list_folders(songs: &Path, cold: bool, progress: &ScanProgress) -> Result<Vec<Folder>, LibraryError> {
    let mut pending = vec![(PathBuf::new(), 0)];
    let mut folders = Vec::new();
    while let Some((relative, modified)) = pending.pop() {
        if !relative.as_os_str().is_empty() { progress.wait_while_paused(); }
        let dir = songs.join(&relative);
        let files = match list_files(&dir, |name, modified| pending.push((relative.join(name), modified))) {
            Ok(files) => files,
            Err(e) if relative.as_os_str().is_empty() => return Err(LibraryError::io(songs, e)),
            Err(_) => continue,
        };
        if relative.as_os_str().is_empty() {
            // Report the top-level count while the scan is paused. The exact number of
            // changed folders (including nested sets) replaces it after comparison.
            progress.total.store(pending.len(), Ordering::Relaxed);
        } else if relative.components().count() == 1 || !files.is_empty() {
            folders.push(Folder { name: relative.to_string_lossy().into_owned(), modified, digest: digest(&files), files: cold.then_some(files) });
        }
    }
    folders.sort_by(|a, b| a.name.cmp(&b.name));
    Ok(folders)
}

/// Reads the listed folders on several threads, results in the order given.
fn scan_many(songs: &Path, todo: &[Folder], progress: &ScanProgress) -> Vec<FolderRec> {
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
                        let Some(folder) = todo.get(i) else { break };
                        let files = folder.files.clone().unwrap_or_else(|| list_files(&songs.join(&folder.name), |_, _| {}).unwrap_or_default());
                        out.push((i, scan_folder(songs, &folder.name, folder.modified, files)));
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
    let file = stable_cache_file(cache_dir);
    let listed = list_folders(songs, !file.exists(), progress)?;
    let cached = std::fs::read(&file).ok().and_then(|b| decode(&b, songs, true));
    let had_cache = cached.is_some();
    let mut old: HashMap<String, FolderRec> = cached.unwrap_or_default().into_iter().map(|r| (r.name.clone(), r)).collect();
    let mut keep: Vec<Option<FolderRec>> = Vec::with_capacity(listed.len());
    let mut todo = Vec::new();
    for folder in listed {
        match old.remove(&folder.name) {
            Some(r) if r.mtime_ns == folder.modified && digest(&r.osu_stamps) == folder.digest => keep.push(Some(r)),
            _ => {
                keep.push(None);
                todo.push(folder);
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
pub(crate) fn to_set(root: u16, r: FolderRec) -> Option<BeatmapSet> {
    if r.info.difficulties.is_empty() {
        return None;
    }
    Some(BeatmapSet { info: r.info.into(), source: Source::Stable, files: SetFiles::Folder { root, name: r.name.into_boxed_str() }, osu_files: r.osu_files })
}

/// A scanned set as the stable and imported caches store it.
pub(crate) fn encode_info(o: &mut Out, s: &SongSet, files: &OsuFiles) {
    o.strs(&[&s.title, &s.title_unicode, &s.artist, &s.artist_unicode, &s.creator, &s.tags, &s.song_source]);
    o.opt(s.online_id, Out::u64);
    encode_diffs(o, s, files, false);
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
        encode_info(&mut o, &r.info, &r.osu_files);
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
    let mut i = In::new(checked_body(b, END)?);
    if i.take(8)? != MAGIC { return None; }
    let version = i.u32()?;
    // Serve v4 immediately on startup. Only v5 can satisfy a background refresh, so
    // Unicode fields are populated from disk before the upgraded cache is published.
    if (version != VERSION && (with_stamps || version != 4)) || Path::new(&i.str()?) != songs {
        return None;
    }
    let recs = many(&mut i, 30, |i| {
        let name = i.str()?;
        if name.is_empty() || !Path::new(&name).components().all(|c| matches!(c, std::path::Component::Normal(_))) { return None; }
        let mtime_ns = i.u64()?;
        let [title, title_unicode, artist, artist_unicode, creator, tags, song_source] = if version == 4 {
            let [title, artist, creator, tags, source] = i.strs()?;
            [title, Text::default(), artist, Text::default(), creator, tags, source]
        } else { i.strs()? };
        let online_id = i.opt(|i| i.u64())?;
        let (difficulties, files) = decode_diffs(i, false)?;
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
        let info = SongSet { title, title_unicode, artist, artist_unicode, creator, tags, song_source, online_id, difficulties, ..Default::default() };
        Some(FolderRec { name, mtime_ns, osu_stamps, osu_files: OsuFiles::of(&info, files), info })
    })?;
    (i.at == i.b.len()).then_some(recs)
}

#[test]
fn version_four_is_visible_while_the_unicode_refresh_runs() {
    let songs = Path::new("Songs");
    let mut o = Out(MAGIC.to_vec());
    o.u32(4);
    o.str("Songs");
    o.u32(1);
    o.str("Set");
    o.u64(1);
    o.strs(&["Short", "Artist", "Mapper", "tags", "source"]);
    o.opt(None, Out::u64);
    o.u32(0);
    o.u32(0);
    let bytes = o.finish(END);
    let recs = decode(&bytes, songs, false).unwrap();
    assert_eq!(recs[0].info.artist, "Artist");
    assert_eq!(recs[0].info.title, "Short");
    assert!(decode(&bytes, songs, true).is_none());
    assert!(decode(&bytes, Path::new("Other"), false).is_none());
}
