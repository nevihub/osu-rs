//! `.osz` unpacking and scanning of the songs folder.

use crate::cache::{In, Out, checked_body, decode_diffs, many, mtime_ns, write_atomic};
use crate::{osu_header, BeatmapSet, LibraryError, OsuFiles, SetFiles, Source};
use osu_core::SongSet;
use std::collections::HashMap;
use std::fs;
use std::io::Read;
use std::sync::Arc;
use std::path::{Path, PathBuf};

/// Renames the unpacked temp folder into place; when the rename fails the temp folder is
/// removed first, so a failed import leaves no `.import-<pid>-<name>` folder behind.
fn move_into_place(tmp: &Path, dest: &Path, rename: &dyn Fn(&Path, &Path) -> std::io::Result<()>) -> Result<(), std::io::Error> {
    rename(tmp, dest).inspect_err(|_| {
        let _ = fs::remove_dir_all(tmp);
    })
}

fn folder_name(osz: &Path) -> String {
    let stem = osz.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
    let clean: String = stem
        .chars()
        .map(|c| if c.is_alphanumeric() || " ._-()[]!,'&+".contains(c) { c } else { '_' })
        .collect();
    let clean: String = clean.trim_matches(|c| c == '.' || c == ' ').chars().take(80).collect();
    if clean.is_empty() { "set".to_string() } else { clean }
}

/// Whether `pid` is a process that is no longer running: on Windows the same `OpenProcess` +
/// `WaitForSingleObject(0)` check `clean_abandoned_realm_copies` uses, on Linux `/proc`.
/// Where neither can tell, the process counts as running, so only age can make a leftover stale there.
#[cfg(windows)]
pub(crate) fn pid_exited(pid: u32) -> bool {
    use windows_sys::Win32::Foundation::{CloseHandle, ERROR_INVALID_PARAMETER, GetLastError, WAIT_OBJECT_0};
    use windows_sys::Win32::System::Threading::{OpenProcess, PROCESS_SYNCHRONIZE, WaitForSingleObject};
    // SAFETY: a handle from OpenProcess is closed again below; every other value is only compared.
    unsafe {
        let handle = OpenProcess(PROCESS_SYNCHRONIZE, 0, pid);
        if handle.is_null() {
            return GetLastError() == ERROR_INVALID_PARAMETER;
        }
        let exited = WaitForSingleObject(handle, 0) == WAIT_OBJECT_0;
        CloseHandle(handle);
        exited
    }
}

#[cfg(target_os = "linux")]
pub(crate) fn pid_exited(pid: u32) -> bool {
    !Path::new(&format!("/proc/{pid}")).exists()
}

#[cfg(not(any(windows, target_os = "linux")))]
pub(crate) fn pid_exited(_pid: u32) -> bool {
    false
}

/// The pid of a `.import-<pid>-<name>` folder name (see [`import_osz`]), when it has the shape.
fn import_pid(name: &str) -> Option<u32> {
    let rest = name.strip_prefix(".import-")?;
    let digits = rest.split('-').next()?;
    if digits.is_empty() || !digits.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    match digits.parse::<u32>() {
        Ok(0) | Err(_) => None,
        Ok(pid) => Some(pid),
    }
}

/// Removes `.import-<pid>-<name>` folders (see [`import_osz`]) left by a process that is no longer running, or
/// unchanged for an hour (the age osu-skin's `remove_stale_extracts` waits), from `dir`. This process's own
/// import folders, symlinks, files with that name and every real set folder are never touched: closing the game
/// mid-import otherwise leaves the hidden folder (up to the unpack limits) behind for good. Best-effort: a
/// folder that cannot be read or removed is left for the next sweep. Returns how many went.
pub fn sweep_stale_import_dirs(dir: &Path) -> usize {
    let Ok(rd) = fs::read_dir(dir) else { return 0 };
    let mut n = 0;
    for e in rd.flatten() {
        let Some(pid) = e.file_name().to_str().and_then(import_pid) else { continue };
        if pid == std::process::id() {
            continue;
        }
        if !e.file_type().is_ok_and(|t| t.is_dir() && !t.is_symlink()) {
            continue;
        }
        // Where the pid can be asked (Windows, Linux) only a gone process makes the folder stale: an import still running in
        // another copy of the game must keep its folder however old it is (a laptop that slept mid-import). Elsewhere age decides.
        let stale = if cfg!(any(windows, target_os = "linux")) {
            pid_exited(pid)
        } else {
            e.metadata().and_then(|m| m.modified()).is_ok_and(|t| t.elapsed().is_ok_and(|d| d >= std::time::Duration::from_secs(3600)))
        };
        if stale && fs::remove_dir_all(e.path()).is_ok() {
            n += 1;
        }
    }
    n
}

pub(crate) fn import_osz(songs_dir: &Path, osz: &Path) -> Result<BeatmapSet, LibraryError> {
    let file = fs::File::open(osz).map_err(|e| LibraryError::io(osz, e))?;
    let zerr = |e| LibraryError::Zip { path: osz.to_path_buf(), source: e };
    let mut zip = zip::ZipArchive::new(file).map_err(zerr)?;

    if zip.len() > LIMITS.entries {
        return Err(LibraryError::TooLarge { path: osz.to_path_buf(), reason: format!("{} entries, more than the {} allowed", zip.len(), LIMITS.entries) });
    }
    // Check every entry before writing anything.
    let mut entries = Vec::new();
    for i in 0..zip.len() {
        let f = zip.by_index(i).map_err(zerr)?;
        let raw = f.name().map_err(zerr)?.into_owned();
        // Both must accept the entry and agree: the zip crate's enclosed_name (escape and,
        // on Windows, invalid components) and the shared strict check in crate::safe_path
        // (refuses `.. `, `...`, device names and other Windows-invalid components on the raw name).
        let enclosed = f.enclosed_name();
        let parts = crate::safe_relative_parts(&raw);
        let rel = match (&enclosed, &parts) {
            (Some(e), Some(p)) if crate::enclosed_agrees(p, e) => p.join("/"),
            _ => return Err(LibraryError::UnsafeEntry(raw)),
        };
        if !f.is_dir() && !rel.is_empty() {
            entries.push((i, rel));
        }
    }

    fs::create_dir_all(songs_dir).map_err(|e| LibraryError::io(songs_dir, e))?;
    sweep_stale_import_dirs(songs_dir);
    let name = folder_name(osz);
    let tmp = songs_dir.join(format!(".import-{}-{}", std::process::id(), name));
    if tmp.exists() {
        fs::remove_dir_all(&tmp).map_err(|e| LibraryError::io(&tmp, e))?;
    }
    let result = unpack(&mut zip, &entries, &tmp, osz);
    let set = result.and_then(|()| {
        // Fail before replacing an existing set if this one has no standard difficulty.
        scan_set_dir(&tmp)?.ok_or_else(|| LibraryError::NoStandardDifficulty(osz.to_path_buf()))
    });
    if let Err(e) = set {
        let _ = fs::remove_dir_all(&tmp);
        return Err(e);
    }
    // Never delete an existing folder: an identical extracted tree is reused even when the
    // archive was renamed, and a different set with the same file name gets a free name
    // `name (2)`, `name (3)`, ...
    let natural = songs_dir.join(&name);
    let mut existing = list_set_dirs(songs_dir).inspect_err(|_| {
        let _ = fs::remove_dir_all(&tmp);
    })?;
    if let Some(i) = existing.iter().position(|d| *d == natural) {
        existing.swap(0, i);
    }
    let tmp_shape = tree_shape(&tmp).ok().flatten();
    let representative = tmp_shape.as_deref().and_then(representative_file);
    for dir in &existing {
        let Some(shape) = &tmp_shape else { break };
        // Most existing sets are unrelated: a single metadata check rejects them without
        // walking their folders. The natural name is already first in `existing`.
        if !candidate_may_match(dir, representative) {
            continue;
        }
        if compare_tree(&tmp, shape, dir).unwrap_or(false) {
            let _ = fs::remove_dir_all(&tmp);
            return scan_set_dir(dir)?.ok_or_else(|| LibraryError::NoStandardDifficulty(osz.to_path_buf()));
        }
    }
    let mut dest = natural;
    let mut n = 2;
    while dest.exists() {
        dest = songs_dir.join(format!("{name} ({n})"));
        n += 1;
    }
    move_into_place(&tmp, &dest, &|a, b| fs::rename(a, b)).map_err(|e| LibraryError::io(&dest, e))?;
    scan_set_dir(&dest)?.ok_or_else(|| LibraryError::NoStandardDifficulty(osz.to_path_buf()))
}

/// Whether metadata describes a link or Windows reparse point (never followed).
fn is_linked(m: &fs::Metadata) -> bool {
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        const REPARSE_POINT: u32 = 0x400;
        if m.file_attributes() & REPARSE_POINT != 0 {
            return true;
        }
    }
    m.is_symlink()
}

/// What an extracted tree holds: each relative path and its file length (`None` for a
/// directory), or `None` when a link, reparse point or other special file is found.
type TreeShape = Vec<(PathBuf, Option<u64>)>;

#[cfg(test)]
thread_local! {
    static TREE_SHAPE_CALLS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

fn tree_shape(root: &Path) -> std::io::Result<Option<TreeShape>> {
    #[cfg(test)]
    TREE_SHAPE_CALLS.with(|c| c.set(c.get() + 1));
    let mut out = Vec::new();
    let mut pending = vec![PathBuf::new()];
    while let Some(rel) = pending.pop() {
        let path = root.join(&rel);
        let meta = fs::symlink_metadata(&path)?;
        if is_linked(&meta) {
            return Ok(None);
        }
        if meta.is_dir() {
            for entry in fs::read_dir(path)? {
                pending.push(rel.join(entry?.file_name()));
            }
            if !rel.as_os_str().is_empty() {
                out.push((rel, None));
            }
        } else if meta.is_file() && !rel.as_os_str().is_empty() {
            out.push((rel, Some(meta.len())));
        } else {
            return Ok(None);
        }
    }
    out.sort();
    Ok(Some(out))
}

/// The largest regular file directly at the tree root: a cheap representative whose path and
/// length can be checked in any candidate without walking any folder or following links.
fn representative_file(shape: &[(PathBuf, Option<u64>)]) -> Option<(&Path, u64)> {
    let mut best: Option<(&Path, u64)> = None;
    for (rel, len) in shape {
        let Some(len) = *len else { continue };
        if rel.components().count() != 1 {
            continue;
        }
        let rel = rel.as_path();
        let replace = match best {
            None => true,
            Some((best_rel, best_len)) => len > best_len || (len == best_len && rel < best_rel),
        };
        if replace {
            best = Some((rel, len));
        }
    }
    best
}

/// Cheap rejection before [`tree_shape`] walks an existing folder: a byte-identical tree must
/// have an unlinked directory and the same representative root file with the same length.
/// Uses `symlink_metadata` so links and reparse points are never followed.
fn candidate_may_match(dir: &Path, representative: Option<(&Path, u64)>) -> bool {
    let Ok(meta) = fs::symlink_metadata(dir) else { return false };
    if is_linked(&meta) || !meta.is_dir() {
        return false;
    }
    let Some((rel, len)) = representative else { return true };
    let Ok(meta) = fs::symlink_metadata(dir.join(rel)) else { return false };
    !is_linked(&meta) && meta.is_file() && meta.len() == len
}

/// Compare tree `a` (with its [`tree_shape`] already read) to `b` without following links
/// or reading media into memory until both trees have the same entries, names and lengths.
fn compare_tree(a: &Path, sa: &[(PathBuf, Option<u64>)], b: &Path) -> std::io::Result<bool> {
    let Some(sb) = tree_shape(b)? else { return Ok(false) };
    if sa != sb.as_slice() {
        return Ok(false);
    }
    for (rel, len) in sa {
        if len.is_some() && !same_file_bytes(&a.join(rel), &b.join(rel))? {
            return Ok(false);
        }
    }
    Ok(true)
}

fn same_file_bytes(a: &Path, b: &Path) -> std::io::Result<bool> {
    use std::io::{BufRead, BufReader};
    let mut a = BufReader::with_capacity(64 * 1024, fs::File::open(a)?);
    let mut b = BufReader::with_capacity(64 * 1024, fs::File::open(b)?);
    loop {
        let (x, y) = (a.fill_buf()?, b.fill_buf()?);
        let n = x.len().min(y.len());
        if n == 0 {
            return Ok(x.len() == y.len());
        }
        if x[..n] != y[..n] {
            return Ok(false);
        }
        a.consume(n);
        b.consume(n);
    }
}

/// Limits on one `.osz`, so a hostile or broken archive cannot fill the disk or memory. Far above any real set (a set with a
/// video is about 200 MB and a few hundred files).
#[derive(Clone, Copy)]
struct UnpackLimits {
    per_entry: u64,
    total: u64,
    entries: usize,
}

const LIMITS: UnpackLimits = UnpackLimits { per_entry: 1 << 30, total: 2 << 30, entries: 10_000 };

fn unpack(zip: &mut zip::ZipArchive<fs::File>, entries: &[(usize, String)], tmp: &Path, osz: &Path) -> Result<(), LibraryError> {
    unpack_with(zip, entries, tmp, osz, LIMITS)
}

fn unpack_with(
    zip: &mut zip::ZipArchive<fs::File>,
    entries: &[(usize, String)],
    tmp: &Path,
    osz: &Path,
    limits: UnpackLimits,
) -> Result<(), LibraryError> {
    let too_large = |reason: String| LibraryError::TooLarge { path: osz.to_path_buf(), reason };
    if entries.len() > limits.entries {
        return Err(too_large(format!("{} entries, more than the {} allowed", entries.len(), limits.entries)));
    }
    fs::create_dir_all(tmp).map_err(|e| LibraryError::io(tmp, e))?;
    let mut total = 0u64;
    for (i, rel) in entries {
        let f = zip
            .by_index(*i)
            .map_err(|e| LibraryError::Zip { path: osz.to_path_buf(), source: e })?;
        let out = tmp.join(rel);
        if let Some(parent) = out.parent() {
            fs::create_dir_all(parent).map_err(|e| LibraryError::io(parent, e))?;
        }
        // the declared size is not trusted: the copy itself stops one byte past the cap
        let cap = limits.per_entry.min(limits.total - total);
        let mut file = fs::File::create(&out).map_err(|e| LibraryError::io(&out, e))?;
        let n = std::io::copy(&mut f.take(cap + 1), &mut file).map_err(|e| LibraryError::io(osz, e))?;
        if n > limits.per_entry {
            return Err(too_large(format!("entry {rel:?} is larger than {} bytes", limits.per_entry)));
        }
        total += n;
        if total > limits.total {
            return Err(too_large(format!("the contents are larger than {} bytes", limits.total)));
        }
    }
    Ok(())
}

/// The set folders of `songs_dir` (sub-folders not starting with `.`), sorted. A missing folder is empty.
fn list_set_dirs(songs_dir: &Path) -> Result<Vec<PathBuf>, LibraryError> {
    let rd = match fs::read_dir(songs_dir) {
        Ok(rd) => rd,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(e) => return Err(LibraryError::io(songs_dir, e)),
    };
    let mut dirs: Vec<PathBuf> = rd
        .filter_map(Result::ok)
        .filter(|e| e.file_type().map(|t| t.is_dir()).unwrap_or(false))
        .filter(|e| !e.file_name().to_string_lossy().starts_with('.'))
        .map(|e| e.path())
        .collect();
    dirs.sort();
    Ok(dirs)
}

/// Every sub-folder of `songs_dir` that holds at least one osu!standard difficulty.
pub(crate) fn scan_songs_dir(songs_dir: &Path) -> Result<Vec<BeatmapSet>, LibraryError> {
    let mut sets = Vec::new();
    for d in list_set_dirs(songs_dir)? {
        if let Some(s) = scan_set_dir(&d)? {
            sets.push(s);
        }
    }
    Ok(sets)
}

// ---- the imported-songs cache ----
//
// Reading and MD5-hashing every `.osu` file on every start-up gated the first frame once the songs folder held
// thousands of sets. The scan result is kept in a binary cache file (`imported-index-v1.bin` in the cache folder,
// next to the lazer and stable caches), keyed per set folder by its file list and by each `.osu` file's size and
// modified time — the same stamp the stable cache uses, because saving a `.osu` in place does not change its
// folder's time. A folder whose list and stamps still match is not read again; a new, changed or removed folder is
// rescanned (or dropped). A damaged cache file fails its checksum and is ignored and rewritten, never an error;
// writing is best effort, like the lazer cache.

const IMPORTED_MAGIC: &[u8; 8] = b"OSRSIMP\0";
const IMPORTED_VERSION: u32 = 2; // 2: title_unicode, artist_unicode (an older cache is refused, never served stale)
const IMPORTED_END: u64 = 0x4F53_5253_494D_5021;

/// The cache file inside `cache_dir`.
fn imported_cache_file(cache_dir: &Path) -> PathBuf {
    cache_dir.join("imported-index-v1.bin")
}

/// What was read from one set folder, stamped by its file list and its `.osu` files' size and modified time.
#[derive(Debug, Clone, PartialEq)]
struct ImportedRec {
    /// Folder name inside the songs folder.
    dir_name: String,
    /// Every file of the folder (relative, `/` separated), sorted: an added or removed file changes this.
    names: Vec<String>,
    /// (file name, size, modified time in ns) of each `.osu` file directly in the folder, in name order.
    stamps: Vec<(String, u64, u64)>,
    /// osu!standard difficulties only (none for a folder without any).
    info: Arc<SongSet>,
    osu_files: OsuFiles,
}

impl ImportedRec {
    /// The folder as a set; `None` when it has no osu!standard difficulty.
    fn to_set(&self, dir: &Path) -> Option<BeatmapSet> {
        let files = SetFiles::Dir(Box::new(crate::DirFiles { dir: dir.to_path_buf(), names: self.names.clone() }));
        (!self.info.difficulties.is_empty()).then(|| BeatmapSet { info: self.info.clone(), source: Source::Imported, files, osu_files: self.osu_files.clone() })
    }
}

/// Size and modified time of each `.osu` file named in `names` (already sorted), or `None` when one cannot be
/// stated (the caller then treats the folder as changed, exactly as a stamp mismatch does).
fn osu_stamps(dir: &Path, names: &[String]) -> Option<Vec<(String, u64, u64)>> {
    let mut v = Vec::new();
    for n in names.iter().filter(|n| !n.contains('/') && n.to_lowercase().ends_with(".osu")) {
        let m = fs::metadata(dir.join(n)).ok()?;
        v.push((n.clone(), m.len(), mtime_ns(&m)));
    }
    Some(v)
}

/// [`scan_songs_dir`] with the parsed result reused from the cache file in `cache_dir` where a folder is unchanged
/// (see the section comment). `cache_dir` `None` is a plain scan. Cache read and write failures never fail the
/// scan: only an unreadable songs folder does, as before.
pub(crate) fn scan_songs_dir_cached(songs_dir: &Path, cache_dir: Option<&Path>) -> Result<Vec<BeatmapSet>, LibraryError> {
    let Some(cache_dir) = cache_dir else {
        return scan_songs_dir(songs_dir);
    };
    let dirs = list_set_dirs(songs_dir)?;
    let (cached, mut dirty) = match read_imported_cache(cache_dir, songs_dir) {
        Some(recs) => (recs.into_iter().map(|r| (r.dir_name.clone(), r)).collect::<HashMap<_, _>>(), false),
        None => (HashMap::new(), true),
    };
    let mut recs: Vec<ImportedRec> = Vec::with_capacity(dirs.len());
    let mut sets = Vec::new();
    for dir in &dirs {
        let dir_name = dir.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        let mut names = Vec::new();
        list_files(dir, dir, &mut names)?;
        names.sort();
        let stamps = osu_stamps(dir, &names);
        if let (Some(rec), Some(st)) = (cached.get(&dir_name), &stamps)
            && rec.names == names
            && rec.stamps == *st
        {
            if let Some(s) = rec.to_set(dir) {
                sets.push(s);
            }
            recs.push(rec.clone());
            continue;
        }
        // New, changed, or unstamped: read the folder as a plain scan does, and remember what was read.
        dirty = true;
        match scan_set_dir(dir)? {
            Some(set) => {
                let SetFiles::Dir(d) = &set.files else { unreachable!("scan_set_dir makes Dir sets") };
                let set_names = &d.names;
                if let Some(st) = &stamps {
                    recs.push(ImportedRec {
                        dir_name: dir_name.clone(),
                        names: set_names.clone(),
                        stamps: st.clone(),
                        info: set.info.clone(),
                        osu_files: set.osu_files.clone(),
                    });
                }
                sets.push(set);
            }
            None => {
                if let Some(st) = &stamps {
                    recs.push(ImportedRec { dir_name: dir_name.clone(), names, stamps: st.clone(), info: Arc::default(), osu_files: OsuFiles::default() });
                }
            }
        }
    }
    // A cached folder that is no longer there changes the file too.
    if cached.len() != recs.len() {
        dirty = true;
    }
    // No set folders, no cache file: an empty scan costs nothing to repeat, and not writing keeps a lazer-only
    // library's cache folder to the one file it had.
    if dirty && !recs.is_empty() {
        write_imported_cache(cache_dir, songs_dir, &recs);
    }
    Ok(sets)
}

fn encode_imported(songs_dir: &Path, recs: &[ImportedRec]) -> Vec<u8> {
    let mut o = Out(Vec::with_capacity(recs.len() * 300 + 4096));
    o.0.extend_from_slice(IMPORTED_MAGIC);
    o.u32(IMPORTED_VERSION);
    o.str(&songs_dir.to_string_lossy());
    o.u32(recs.len() as u32);
    for r in recs {
        o.str(&r.dir_name);
        o.u32(r.names.len() as u32);
        for n in &r.names {
            o.str(n);
        }
        o.u32(r.stamps.len() as u32);
        for (name, len, mtime) in &r.stamps {
            o.str(name);
            o.u64(*len);
            o.u64(*mtime);
        }
        crate::stable::encode_info(&mut o, &r.info, &r.osu_files);
    }
    o.finish(IMPORTED_END)
}

fn decode_imported(b: &[u8], songs_dir: &Path) -> Option<Vec<ImportedRec>> {
    let mut i = In::new(checked_body(b, IMPORTED_END)?);
    if i.take(8)? != IMPORTED_MAGIC || i.u32()? != IMPORTED_VERSION || Path::new(&i.str()?) != songs_dir {
        return None;
    }
    let recs = many(&mut i, 30, |i| {
        let dir_name = i.str()?;
        let names = many(i, 4, |i| i.str())?;
        let stamps = many(i, 20, |i| Some((i.str()?, i.u64()?, i.u64()?)))?;
        let [title, title_unicode, artist, artist_unicode, creator, tags, song_source] = i.strs()?;
        let online_id = i.opt(|i| i.u64())?;
        let (difficulties, files) = decode_diffs(i, false)?;
        let info = SongSet { title, title_unicode, artist, artist_unicode, creator, tags, song_source, online_id, difficulties, ..Default::default() };
        let osu_files = OsuFiles::of(&info, files);
        Some(ImportedRec { dir_name, names, stamps, info: info.into(), osu_files })
    })?;
    (i.at == i.b.len()).then_some(recs)
}

/// The records of the cache file for `songs_dir`; `None` without a usable cache (missing, for another folder, or
/// damaged), which the caller treats as a cold scan.
fn read_imported_cache(cache_dir: &Path, songs_dir: &Path) -> Option<Vec<ImportedRec>> {
    decode_imported(&fs::read(imported_cache_file(cache_dir)).ok()?, songs_dir)
}

/// Writes the cache (atomically, best effort): a folder that cannot be written only costs the speed-up.
fn write_imported_cache(cache_dir: &Path, songs_dir: &Path, recs: &[ImportedRec]) -> bool {
    write_atomic(cache_dir, &imported_cache_file(cache_dir), &encode_imported(songs_dir, recs))
}

fn list_files(root: &Path, dir: &Path, out: &mut Vec<String>) -> Result<(), LibraryError> {
    for e in fs::read_dir(dir).map_err(|e| LibraryError::io(dir, e))?.filter_map(Result::ok) {
        let path = e.path();
        let ft = e.file_type().map_err(|e| LibraryError::io(&path, e))?;
        if ft.is_dir() {
            list_files(root, &path, out)?;
        } else if ft.is_file() {
            let rel = path.strip_prefix(root).unwrap_or(&path);
            out.push(rel.to_string_lossy().replace('\\', "/"));
        }
    }
    Ok(())
}

/// The most of one `.osu` file a scan reads, in bytes: far above any real map (a marathon with tens of
/// thousands of objects is a few MiB of text), far below a file that would wedge a scan by being read whole.
pub(crate) const MAX_OSU_BYTES: u64 = 16 << 20;

/// Reads `path` whole when it is at most `cap` bytes; `None` when it is larger (the read itself stops one byte
/// past the cap, so a file that grows or lies about its size is still bounded).
pub(crate) fn read_capped(path: &Path, cap: u64) -> std::io::Result<Option<Vec<u8>>> {
    let mut buf = Vec::new();
    fs::File::open(path)?.take(cap.saturating_add(1)).read_to_end(&mut buf)?;
    Ok((buf.len() as u64 <= cap).then_some(buf))
}

impl BeatmapSet {
    /// Only an import managed by this client has a movable backing directory.
    pub fn imported_dir(&self) -> Option<&Path> {
        match (&self.files, self.source) {
            (SetFiles::Dir(d), Source::Imported) => Some(&d.dir),
            _ => None,
        }
    }

    /// Re-read the map files without the cache. The folder may have been
    /// replaced, renamed or edited since the carousel took its snapshot.
    pub fn import_is_current(&self) -> bool {
        let Some(dir) = self.imported_dir() else { return false };
        let Ok(Some(now)) = scan_set_dir(dir) else { return false };
        now.difficulties.len() == self.difficulties.len() && now.difficulties.iter().zip(self.difficulties.iter())
            .all(|(a, b)| a.md5.is_some() && a.md5 == b.md5) && now.osu_files == self.osu_files
    }
}

/// Reads the headers of the `.osu` files directly in `dir`. `None` if no osu!standard one.
fn scan_set_dir(dir: &Path) -> Result<Option<BeatmapSet>, LibraryError> {
    let mut names = Vec::new();
    list_files(dir, dir, &mut names)?;
    names.sort();
    let (mut info, mut rows, mut kept) = (SongSet::default(), Vec::new(), Vec::new());
    for n in names.iter().filter(|n| !n.contains('/') && n.to_lowercase().ends_with(".osu")) {
        let p = dir.join(n);
        // A giant or broken `.osu` is skipped, not read whole: the set's other difficulties still list.
        let Some(bytes) = read_capped(&p, MAX_OSU_BYTES).map_err(|e| LibraryError::io(&p, e))? else { continue };
        let h = osu_header::parse(&bytes);
        if h.mode != 0 {
            continue;
        }
        if rows.is_empty() {
            info = h.info();
        }
        rows.push(h.row(&bytes));
        kept.push(n);
    }
    if rows.is_empty() {
        return Ok(None);
    }
    info.difficulties = rows.into();
    let osu_files = OsuFiles::of(&info, kept);
    Ok(Some(BeatmapSet { info: info.into(), source: Source::Imported, files: SetFiles::Dir(Box::new(crate::DirFiles { dir: dir.to_path_buf(), names })), osu_files }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    fn make_zip(path: &Path, entries: &[(&str, usize)]) {
        let mut z = zip::ZipWriter::new(fs::File::create(path).unwrap());
        let opts = zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Deflated);
        for (name, len) in entries {
            z.start_file(*name, opts).unwrap();
            z.write_all(&vec![b'a'; *len]).unwrap();
        }
        z.finish().unwrap();
    }

    fn run(entries: &[(&str, usize)], limits: UnpackLimits) -> (Result<(), LibraryError>, tempfile::TempDir) {
        let dir = tempfile::tempdir().unwrap();
        let osz = dir.path().join("a.osz");
        make_zip(&osz, entries);
        let mut zip = zip::ZipArchive::new(fs::File::open(&osz).unwrap()).unwrap();
        let list: Vec<(usize, String)> = (0..zip.len()).map(|i| (i, entries[i].0.to_string())).collect();
        let tmp = dir.path().join("tmp");
        let r = unpack_with(&mut zip, &list, &tmp, &osz, limits);
        (r, dir)
    }

    const SMALL: UnpackLimits = UnpackLimits { per_entry: 1000, total: 1500, entries: 3 };

    #[test]
    fn within_limits_unpacks() {
        let (r, dir) = run(&[("a.osu", 900), ("b.png", 500)], SMALL);
        r.unwrap();
        assert_eq!(fs::metadata(dir.path().join("tmp/a.osu")).unwrap().len(), 900);
    }

    #[test]
    fn one_entry_over_the_cap_is_refused_and_stops_writing() {
        let (r, dir) = run(&[("a.osu", 1_000_000)], SMALL);
        assert!(matches!(r, Err(LibraryError::TooLarge { .. })), "{r:?}");
        assert!(fs::metadata(dir.path().join("tmp/a.osu")).unwrap().len() <= 1001);
    }

    #[test]
    fn the_total_over_the_cap_is_refused() {
        let (r, _d) = run(&[("a", 900), ("b", 900)], SMALL);
        assert!(matches!(r, Err(LibraryError::TooLarge { .. })), "{r:?}");
    }

    #[test]
    fn safe_entry_name_refuses_windows_invalid_components() {
        let safe = |n: &str| crate::safe_relative_parts(n).map(|p| p.join("/"));
        for good in ["a.osu", "sub dir/Song.MP3", "a/./b.osu", "contact.txt", "com0.txt", "sb\\bg.jpg"] {
            assert!(safe(good).is_some(), "{good:?}");
        }
        assert_eq!(safe("a/./b.osu").unwrap(), "a/b.osu");
        for bad in [
            ".. /evil.txt",
            ".. ./evil.txt",
            ".../evil.txt",
            "../evil.txt",
            "a/../evil.txt",
            "/evil.txt",
            "C:/evil.txt",
            "..\\evil.txt",
            "CON.txt",
            "con",
            "a/NUL",
            "aux.json",
            "COM1.txt",
            "lpt9.dat",
            "evil.txt.",
            "evil.txt ",
            "file:stream.txt",
            "bad<name>.txt",
        ] {
            assert_eq!(safe(bad), None, "{bad:?}");
        }
        assert_eq!(safe(&format!("{}.txt", "a".repeat(260))), None);
    }

    #[test]
    fn a_failed_rename_into_place_removes_the_temp_folder() {
        let dir = tempfile::tempdir().unwrap();
        let tmp = dir.path().join(".import-1-set");
        fs::create_dir_all(&tmp).unwrap();
        fs::write(tmp.join("a.osu"), b"x").unwrap();
        let dest = dir.path().join("set");
        // The rename the real import uses (`move_into_place`) with a failing rename, as in
        // own_skins' swap_in test: a real rename onto a free name in the same folder cannot fail.
        let err = move_into_place(&tmp, &dest, &|_, _| Err(std::io::Error::other("boom")));
        assert!(err.is_err());
        assert!(!tmp.exists(), "the temp folder is gone");
        assert!(!dest.exists());
        // A working rename leaves the set in place and no temp folder.
        fs::create_dir_all(&tmp).unwrap();
        fs::write(tmp.join("a.osu"), b"x").unwrap();
        move_into_place(&tmp, &dest, &|a, b| fs::rename(a, b)).unwrap();
        assert!(dest.join("a.osu").is_file() && !tmp.exists());
    }

    #[test]
    fn too_many_entries_are_refused() {
        let (r, _d) = run(&[("a", 1), ("b", 1), ("c", 1), ("d", 1)], SMALL);
        assert!(matches!(r, Err(LibraryError::TooLarge { .. })), "{r:?}");
    }

    #[test]
    fn unrelated_existing_sets_are_rejected_before_tree_shape() {
        let dir = tempfile::tempdir().unwrap();
        let songs = dir.path().join("songs");
        let osu = b"osu file format v14\n\n[General]\nAudioFilename: song.mp3\nMode: 0\n\n[Metadata]\nTitle:T\nArtist:A\nCreator:C\nVersion:V\n\n[HitObjects]\n256,192,1000,1,0\n";
        let osz = dir.path().join("new song.osz");
        let mut z = zip::ZipWriter::new(fs::File::create(&osz).unwrap());
        let opts = zip::write::SimpleFileOptions::default();
        for (name, data) in [("std.osu", osu.as_slice()), ("song.mp3", b"audio".as_slice())] {
            z.start_file(name, opts).unwrap();
            z.write_all(data).unwrap();
        }
        z.finish().unwrap();

        // One has the representative path with a different length, the other only nested
        // files: both are cheaply rejected without recursing into either folder.
        for (set, file, data) in [
            ("other one", "std.osu", b"much shorter".as_slice()),
            ("other two", "nested/layer.mp3", b"audio".as_slice()),
        ] {
            let p = songs.join(set).join(file);
            fs::create_dir_all(p.parent().unwrap()).unwrap();
            fs::write(p, data).unwrap();
        }
        TREE_SHAPE_CALLS.with(|c| c.set(0));
        import_osz(&songs, &osz).unwrap();
        assert_eq!(TREE_SHAPE_CALLS.with(|c| c.get()), 1, "only the new temp tree is walked; existing sets are metadata-rejected");
    }

    #[test]
    fn a_giant_osu_in_a_set_dir_is_skipped_while_the_rest_list() {
        let dir = tempfile::tempdir().unwrap();
        let set = dir.path().join("set");
        fs::create_dir_all(&set).unwrap();
        fs::write(set.join("a.osu"), b"osu file format v14\n\n[General]\nAudioFilename: a.mp3\nMode: 0\n\n[Metadata]\nTitle:T\nArtist:A\nCreator:C\nVersion:Easy\n\n[HitObjects]\n256,192,1000,1,0\n").unwrap();
        // A sparse 100 MB `x.osu`: read whole it would parse as an empty extra difficulty.
        let giant = fs::File::create(set.join("x.osu")).unwrap();
        giant.set_len(100 << 20).unwrap();
        drop(giant);
        let sets = scan_songs_dir(dir.path()).unwrap();
        assert_eq!(sets.len(), 1);
        assert_eq!(sets[0].difficulties.len(), 1, "only the real difficulty lists");
        assert_eq!(sets[0].difficulties[0].name, "Easy");
    }

    /// Measurement for the imported-songs cache: a temp songs folder with a few thousand generated `.osu` files,
    /// opened cold (no cache file) and warm (the cache the cold open wrote). Set `OSU_MEASURE_SETS` to change the
    /// set count (default 1500 sets x 4 difficulties).
    /// `cargo nextest run --profile fasttest -p osu-library measure_imported_scan -- --ignored --nocapture`
    #[test]
    #[ignore = "measurement: generates thousands of .osu files"]
    fn measure_imported_scan_cold_and_warm() {
        let n_sets: usize = std::env::var("OSU_MEASURE_SETS").ok().and_then(|v| v.parse().ok()).unwrap_or(1500);
        let dir = tempfile::tempdir().unwrap();
        let songs = dir.path().join("songs");
        let cache = dir.path().join("cache");
        fs::create_dir_all(&songs).unwrap();
        let mut body = String::from("osu file format v14\n\n[General]\nAudioFilename: audio.mp3\nMode: 0\n\n[Metadata]\nTitle:Song {} Artist:Artist {} Creator:Creator Version:{name}\n\n[Difficulty]\nHPDrainRate:5\nCircleSize:4\nOverallDifficulty:8\nApproachRate:9\n\n[TimingPoints]\n0,500,4,2,1,100,1,0\n\n[HitObjects]\n");
        body.push_str(&"256,192,1000,1,0,0:0:0:0:\n".repeat(150));
        for s in 0..n_sets {
            let set = songs.join(format!("set {s}"));
            fs::create_dir_all(&set).unwrap();
            for d in ["Easy", "Normal", "Hard", "Insane"] {
                fs::write(set.join(format!("song ({d}).osu")), body.replace("{}", &s.to_string()).replace("{name}", d)).unwrap();
            }
            fs::write(set.join("audio.mp3"), b"not audio").unwrap();
        }
        let t = std::time::Instant::now();
        let cold = crate::Library::open_with_cache(None, &songs, Some(&cache)).unwrap();
        let cold_ms = t.elapsed().as_secs_f64() * 1000.0;
        let t = std::time::Instant::now();
        let warm = crate::Library::open_with_cache(None, &songs, Some(&cache)).unwrap();
        let warm_ms = t.elapsed().as_secs_f64() * 1000.0;
        assert_eq!(cold.sets().len(), n_sets);
        assert_eq!(warm.sets(), cold.sets());
        println!("MEASURE imported scan: {n_sets} sets x 4 .osu files: cold {cold_ms:.1} ms, warm {warm_ms:.1} ms");
    }

    fn write_set(songs: &Path, dir_name: &str, title: &str, version: &str) -> PathBuf {
        let set = songs.join(dir_name);
        fs::create_dir_all(&set).unwrap();
        fs::write(
            set.join("song (Hard).osu"),
            format!("osu file format v14\n\n[General]\nAudioFilename: audio.mp3\nMode: 0\n\n[Metadata]\nTitle:{title}\nTitleUnicode:{title}\u{8a9e}\nArtist:A\nArtistUnicode:\u{7532}\nCreator:C\nVersion:{version}\n\n[HitObjects]\n256,192,1000,1,0\n"),
        )
        .unwrap();
        fs::write(set.join("audio.mp3"), b"not audio").unwrap();
        set
    }

    fn open_imported(songs: &Path, cache: &Path) -> Vec<BeatmapSet> {
        crate::Library::open_with_cache(None, songs, Some(cache)).unwrap().sets().to_vec()
    }

    #[test]
    fn imported_cache_hit_miss_after_edit_and_damaged_cache() {
        let dir = tempfile::tempdir().unwrap();
        let songs = dir.path().join("songs");
        let cache = dir.path().join("cache");
        fs::create_dir_all(&songs).unwrap();
        let set = write_set(&songs, "set one", "Alpha", "Hard");
        let osu_path = set.join("song (Hard).osu");

        // Cold open scans and writes the cache; the warm open is the same library.
        let cold = open_imported(&songs, &cache);
        assert_eq!(cold.len(), 1);
        assert_eq!(cold[0].title, "Alpha");
        assert_eq!((cold[0].title_unicode.as_str(), cold[0].artist_unicode.as_str()), ("Alpha\u{8a9e}", "\u{7532}"), "the .osu unicode fields list");
        assert!(imported_cache_file(&cache).is_file(), "the cold open wrote the cache");
        assert_eq!(open_imported(&songs, &cache), cold);

        // A cache hit does not re-read the file: same-size garbage with the original modified time still lists the
        // cached title and md5.
        let meta = fs::metadata(&osu_path).unwrap();
        let (len, modified) = (meta.len(), meta.modified().unwrap());
        fs::write(&osu_path, vec![b'x'; len as usize]).unwrap();
        fs::File::options()
            .write(true)
            .open(&osu_path)
            .unwrap()
            .set_times(fs::FileTimes::new().set_modified(modified))
            .unwrap();
        let hit = open_imported(&songs, &cache);
        assert_eq!(hit, cold, "an unchanged stamp (path, size, modified time) is a cache hit");

        // Editing the file (size changes) is picked up again.
        fs::write(
            &osu_path,
            "osu file format v14\n\n[General]\nAudioFilename: audio.mp3\nMode: 0\n\n[Metadata]\nTitle:Beta!\nArtist:A\nCreator:C\nVersion:Hard\n\n[HitObjects]\n256,192,1000,1,0\n",
        )
        .unwrap();
        let edited = open_imported(&songs, &cache);
        assert_eq!(edited[0].title, "Beta!", "an edited .osu is rescanned");
        assert_eq!(edited[0].title_unicode, "", "the edit dropped TitleUnicode, so the cache does not serve the stale original");
        assert_eq!(edited[0].artist_unicode, "");
        assert_ne!(edited[0].difficulties[0].md5, cold[0].difficulties[0].md5);

        // An added set folder appears, a removed one goes away.
        write_set(&songs, "set two", "Gamma", "Insane");
        let grown = open_imported(&songs, &cache);
        assert_eq!(grown.len(), 2, "the added set is listed: {:?}", grown.iter().map(|s| &s.title).collect::<Vec<_>>());
        fs::remove_dir_all(songs.join("set one")).unwrap();
        let shrunk = open_imported(&songs, &cache);
        assert_eq!(shrunk.len(), 1);
        assert_eq!(shrunk[0].title, "Gamma");

        // A damaged cache file is ignored and rebuilt, never an error.
        fs::write(imported_cache_file(&cache), b"not a cache file at all").unwrap();
        let rebuilt = open_imported(&songs, &cache);
        assert_eq!(rebuilt, shrunk);
        assert_eq!(open_imported(&songs, &cache), shrunk, "the rebuilt cache serves the next open");
    }
}
