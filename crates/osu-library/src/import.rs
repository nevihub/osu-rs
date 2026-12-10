//! `.osz` unpacking and scanning of the songs folder.

use crate::{osu_header, BeatmapSet, Difficulty, LibraryError, SetFiles, Source};
use std::fs;
use std::io::Read;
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
    // Never delete an existing folder: an identical extracted tree is reused, a different
    // set with the same file name gets a free name `name (2)`, `name (3)`, ...
    let mut dest = songs_dir.join(&name);
    let mut n = 2;
    while dest.exists() {
        if compare_tree(&tmp, &dest).unwrap_or(false) {
            let _ = fs::remove_dir_all(&tmp);
            return scan_set_dir(&dest)?.ok_or_else(|| LibraryError::NoStandardDifficulty(osz.to_path_buf()));
        }
        dest = songs_dir.join(format!("{name} ({n})"));
        n += 1;
    }
    move_into_place(&tmp, &dest, &|a, b| fs::rename(a, b)).map_err(|e| LibraryError::io(&dest, e))?;
    scan_set_dir(&dest)?.ok_or_else(|| LibraryError::NoStandardDifficulty(osz.to_path_buf()))
}

/// Compare the extracted files without following links or reading media into memory.
fn compare_tree(a: &Path, b: &Path) -> std::io::Result<bool> {
    let mut pending = vec![(a.to_path_buf(), b.to_path_buf())];
    while let Some((a, b)) = pending.pop() {
        let (ma, mb) = (fs::symlink_metadata(&a)?, fs::symlink_metadata(&b)?);
        #[cfg(windows)]
        {
            use std::os::windows::fs::MetadataExt;
            const REPARSE_POINT: u32 = 0x400;
            if (ma.file_attributes() | mb.file_attributes()) & REPARSE_POINT != 0 {
                return Ok(false);
            }
        }
        if ma.is_dir() && mb.is_dir() {
            let mut names = fs::read_dir(&b)?.map(|entry| entry.map(|entry| entry.file_name())).collect::<Result<std::collections::HashSet<_>, _>>()?;
            for child in fs::read_dir(&a)? {
                let child = child?;
                let name = child.file_name();
                if !names.remove(&name) {
                    return Ok(false);
                }
                pending.push((child.path(), b.join(name)));
            }
            if !names.is_empty() {
                return Ok(false);
            }
        } else if !ma.is_file() || !mb.is_file() || ma.len() != mb.len() || !same_file_bytes(&a, &b)? {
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

/// Every sub-folder of `songs_dir` that holds at least one osu!standard difficulty.
pub(crate) fn scan_songs_dir(songs_dir: &Path) -> Result<Vec<BeatmapSet>, LibraryError> {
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
    let mut sets = Vec::new();
    for d in dirs {
        if let Some(s) = scan_set_dir(&d)? {
            sets.push(s);
        }
    }
    Ok(sets)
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

/// Reads the headers of the `.osu` files directly in `dir`. `None` if no osu!standard one.
fn scan_set_dir(dir: &Path) -> Result<Option<BeatmapSet>, LibraryError> {
    let mut names = Vec::new();
    list_files(dir, dir, &mut names)?;
    names.sort();
    let mut set = BeatmapSet {
        title: String::new(),
        artist: String::new(),
        creator: String::new(),
        online_id: None,
        date_added_ms: None,
        source: Source::Imported,
        tags: String::new(),
        song_source: String::new(),
        user_tags: Vec::new(),
        difficulties: Vec::new(),
        files: SetFiles::Dir { dir: dir.to_path_buf(), names: Vec::new() },
    };
    for n in names.iter().filter(|n| !n.contains('/') && n.to_lowercase().ends_with(".osu")) {
        let p = dir.join(n);
        let bytes = fs::read(&p).map_err(|e| LibraryError::io(&p, e))?;
        let h = osu_header::parse(&bytes);
        if h.mode != 0 {
            continue;
        }
        if set.difficulties.is_empty() {
            set.title = h.title;
            set.artist = h.artist;
            set.creator = h.creator;
            set.online_id = h.set_id;
            set.tags = h.tags;
            set.song_source = h.song_source;
        }
        set.difficulties.push(Difficulty {
            name: h.version,
            audio_file: h.audio,
            background_file: h.background,
            length_ms: h.length_ms,
            bpm: h.bpm,
            star_rating: None,
            // lazer's `MD5Hash` of the file: the star rater and the md5 lookups (collections, scores) need it
            md5: Some(format!("{:x}", md5::compute(&bytes))),
            last_played_ms: None,
            preview_time_ms: h.preview_time_ms,
            approach_rate: h.approach_rate,
            circle_size: h.circle_size,
            overall_difficulty: h.overall_difficulty,
            drain_rate: h.drain_rate,
            osu_ref: n.clone(),
        });
    }
    if set.difficulties.is_empty() {
        return Ok(None);
    }
    set.files = SetFiles::Dir { dir: dir.to_path_buf(), names };
    Ok(Some(set))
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
}
