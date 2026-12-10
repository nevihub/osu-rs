//! Maintenance (the settings panel's last section): delete and restore osu-rs's OWN data only.
//!
//! lazer: `osu.Game/Overlays/Settings/Sections/Maintenance/*.cs` (BeatmapSettings, SkinSettings,
//! CollectionsSettings, ScoreSettings, ModPresetSettings) over its realm. osu-rs's realm is the player's
//! lazer library, which is read-only here, so every button acts only on what osu-rs itself saved or
//! imported: the scores in [`crate::scores`] (and their replay files), the beatmap sets unpacked into
//! [`crate::loader::songs_dir`], the skins in [`crate::own_skins::dir`], its own collections and mod
//! presets files, and its own beatmap offsets. Lazer-library maps, skins, scores, collections and presets
//! are never passed to these functions and never changed.
//!
//! Shipped scope (user decision 2026-12-09): "Delete ALL skins" and "Delete ALL scores" are built disabled
//! and are unreachable — the section does not wire them, the panel drops their kind, the host refuses their
//! dialog, and [`run_delete`] refuses them again here. Their folders cannot be proved app-owned: the skins
//! folder (`OSU_RS_SKINS_DIR`, or a junctioned `%APPDATA%\osu-rs\skins`) can be an unrecognised portable
//! stable `Skins` folder, whose skins are indistinguishable from imported ones by the `skin.ini` test, and
//! deleting them is irreversible; the replay folder can be linked to a lazer/stable replays folder, and
//! [`delete_replay_files`] removes every `.osr` in it by extension alone. The helpers below stay (tested on
//! fake data, for a future re-enable behind an ownership guard) but no shipped path calls them.
//!
//! Deletes follow lazer's shapes: beatmaps and mod presets are soft deletes (a restore button undoes them, as
//! lazer's `DeletePending` + `UndeleteAll` do); beatmap videos lose their first video file per set
//! (`BeatmapManager.DeleteVideos`); skins, collections and scores are gone for good (lazer has no restore
//! for them either).
//!
//! Beatmap maintenance requires osu-rs's default songs folder. The default folder and its osu-rs parent
//! cannot be links. Other root checks still apply: a configurable path, a relative path or a
//! junction could name the lazer or stable data. The root is resolved canonically and refused wholesale
//! when it equals, sits inside or contains the lazer data folder or a stable install folder, and only
//! folders that are osu-rs's own imports (a beatmap set holds a `.osu` file directly; a skin holds a
//! `skin.ini` directly) are moved or deleted. Links and junctions inside a root are skipped, never
//! followed, and the `.maintenance-deleted` trash must itself be a plain folder.

use osu_lazer::settings::panel::{MaintenanceKind, MaintenanceRestore};
use std::path::{Path, PathBuf};

/// Where soft-deleted beatmap sets wait for "Restore all recently deleted beatmaps": a dot folder inside
/// the songs folder, which the library scan skips (`osu_library` lists only non-dot sub-folders).
const DELETED_SETS: &str = ".maintenance-deleted";

/// lazer: `SupportedExtensions.VIDEO_EXTENSIONS`.
const VIDEO_EXTENSIONS: &[&str] = &[".mp4", ".mov", ".avi", ".flv", ".mpg", ".wmv", ".m4v"];

fn is_link(m: &std::fs::Metadata) -> bool {
    #[cfg(windows)]
    return std::os::windows::fs::MetadataExt::file_attributes(m) & 0x400 != 0 || m.file_type().is_symlink(); // FILE_ATTRIBUTE_REPARSE_POINT
    #[cfg(not(windows))]
    m.file_type().is_symlink()
}

fn path_is_link(p: &Path) -> bool {
    std::fs::symlink_metadata(p).is_ok_and(|m| is_link(&m))
}

fn entry_is_link(e: &std::fs::DirEntry) -> bool {
    e.file_type().is_ok_and(|t| t.is_symlink()) || path_is_link(&e.path())
}

/// `p` with the `\\?\` / `\\.\` verbatim prefix a canonicalized Windows path carries stripped, so paths
/// from different sources compare alike.
fn strip_verbatim(p: PathBuf) -> PathBuf {
    let s = p.to_string_lossy();
    for prefix in [r"\\?\", r"\\.\"] {
        if let Some(rest) = s.strip_prefix(prefix) {
            return PathBuf::from(rest);
        }
    }
    p
}

/// The absolute form of `path` with its existing part canonicalized (junctions and `..` in it resolved)
/// and the rest appended component by component.
fn resolved_path(path: &Path) -> PathBuf {
    let abs = if path.is_absolute() { path.to_path_buf() } else { std::env::current_dir().unwrap_or_default().join(path) };
    let mut prefixes: Vec<PathBuf> = Vec::new();
    let mut cur = PathBuf::new();
    for c in abs.components() {
        cur.push(c.as_os_str());
        prefixes.push(cur.clone());
    }
    for (i, pre) in prefixes.iter().enumerate().rev() {
        if pre.exists()
            && let Ok(c) = std::fs::canonicalize(pre)
        {
            let mut out = strip_verbatim(c);
            for comp in abs.components().skip(i + 1) {
                match comp {
                    std::path::Component::Normal(name) => out.push(name),
                    std::path::Component::ParentDir => {
                        out.pop();
                    }
                    _ => {}
                }
            }
            return out;
        }
    }
    abs
}

/// The comparison form of a path: resolved, and on Windows lower case (its paths ignore case).
fn path_key(p: &Path) -> PathBuf {
    let r = resolved_path(p);
    #[cfg(windows)]
    {
        PathBuf::from(r.to_string_lossy().to_lowercase())
    }
    #[cfg(not(windows))]
    {
        r
    }
}

fn is_direct_child(child: &Path, parent: &Path) -> bool {
    let pk = path_key(parent);
    path_key(child).parent().is_some_and(|p| p == pk)
}

/// Lazer's default data folder, as `osu_library` finds it (`%APPDATA%\osu` on Windows).
fn default_lazer_dir() -> Option<PathBuf> {
    if cfg!(windows) {
        return std::env::var_os("APPDATA").map(|a| PathBuf::from(a).join("osu"));
    }
    if cfg!(target_os = "macos") {
        return std::env::var_os("HOME").map(|h| PathBuf::from(h).join("Library").join("Application Support").join("osu"));
    }
    if let Some(x) = std::env::var_os("XDG_DATA_HOME").filter(|x| !x.is_empty()) {
        return Some(PathBuf::from(x).join("osu"));
    }
    std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".local").join("share").join("osu"))
}

/// The folders maintenance must never act in: the lazer data folder (found, the default one, and a custom
/// one its `storage.ini` names) and the stable install folder with its Songs and Skins folders.
fn forbidden_roots() -> Vec<PathBuf> {
    let mut v: Vec<PathBuf> = Vec::new();
    let mut push = |p: Option<PathBuf>| {
        if let Some(p) = p
            && !v.contains(&p)
        {
            v.push(p);
        }
    };
    push(osu_library::find_lazer_data_dir());
    if let Some(def) = default_lazer_dir() {
        if let Ok(text) = std::fs::read_to_string(def.join("storage.ini")) {
            let custom = text.lines().find_map(|line| {
                let (k, val) = line.split_once('=')?;
                let val = val.trim();
                (k.trim() == "FullPath" && !val.is_empty()).then(|| PathBuf::from(val))
            });
            push(custom);
        }
        push(Some(def));
    }
    push(crate::stable::install().map(Path::to_path_buf));
    push(crate::stable::songs_dir());
    push(crate::stable::skins_dir());
    v
}

/// Resolves `root` and refuses it when it equals, sits inside or contains any of `forbidden` (the lazer
/// data folder and the stable install folders). Returns the resolved root the work then happens under.
fn validate_root_in(root: &Path, label: &str, forbidden: &[PathBuf]) -> Result<PathBuf, String> {
    let key = path_key(root);
    for f in forbidden {
        let fk = path_key(f);
        if key == fk || key.starts_with(&fk) || fk.starts_with(&key) {
            return Err(format!("Refused: the {label} folder overlaps your osu! lazer or osu! stable data, so nothing was deleted or moved."));
        }
    }
    Ok(resolved_path(root))
}

fn set_dirs(songs: &Path) -> Result<Vec<PathBuf>, String> {
    let rd = match std::fs::read_dir(songs) {
        Ok(rd) => rd,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(e) => return Err(format!("cannot read {}: {e}", songs.display())),
    };
    let mut dirs: Vec<PathBuf> = rd
        .filter_map(Result::ok)
        .filter(|e| e.file_type().is_ok_and(|t| t.is_dir()) && !entry_is_link(e))
        .filter(|e| !e.file_name().to_string_lossy().starts_with('.'))
        .map(|e| e.path())
        .collect();
    dirs.sort();
    Ok(dirs)
}

/// True when `dir` holds a plain (non-link) file directly inside it whose name satisfies `pred`.
fn has_direct_file(dir: &Path, pred: impl Fn(&str) -> bool) -> bool {
    let Ok(rd) = std::fs::read_dir(dir) else { return false };
    rd.filter_map(Result::ok).any(|e| e.file_type().is_ok_and(|t| t.is_file() && !t.is_symlink()) && !path_is_link(&e.path()) && pred(&e.file_name().to_string_lossy()))
}

/// A beatmap set folder osu-rs imported itself: osu-rs keeps no import record for its songs folder, so a
/// set is a folder holding a `.osu` file directly (what the importer unpacks).
fn is_own_set(dir: &Path) -> bool {
    has_direct_file(dir, |n| n.to_ascii_lowercase().ends_with(".osu"))
}

/// A skin folder osu-rs imported itself: osu-rs keeps no import record for its skins folder, so a skin is
/// a folder holding a `skin.ini` directly (what an `.osk` import unpacks).
fn is_own_skin(dir: &Path) -> bool {
    has_direct_file(dir, |n| n.eq_ignore_ascii_case("skin.ini"))
}

fn own_set_dirs(songs: &Path) -> Result<Vec<PathBuf>, String> {
    Ok(set_dirs(songs)?.into_iter().filter(|d| is_own_set(d)).collect())
}

/// A free name for `name` inside `dir` (`name`, `name (2)`, ...), as the .osz importer picks folders.
/// A dangling link at a candidate name counts as taken.
fn free_name(dir: &Path, name: &str) -> PathBuf {
    let mut dest = dir.join(name);
    let mut n = 2;
    while std::fs::symlink_metadata(&dest).is_ok() {
        dest = dir.join(format!("{name} ({n})"));
        n += 1;
    }
    dest
}

/// The trash folder under the resolved `root`: `Some` when it is there as a plain folder, refused when it
/// is a link or junction (a restore must never move another folder's contents through it) or a plain file.
fn checked_trash(root: &Path) -> Result<Option<PathBuf>, String> {
    let trash = root.join(DELETED_SETS);
    match std::fs::symlink_metadata(&trash) {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(format!("cannot read {}: {e}", trash.display())),
        Ok(m) if is_link(&m) => Err(format!("Refused: {} is a link, so nothing was deleted or moved.", trash.display())),
        Ok(m) if !m.is_dir() => Err(format!("Refused: {} is not a folder, so nothing was deleted or moved.", trash.display())),
        Ok(_) => Ok(Some(trash)),
    }
}

fn ensure_trash(root: &Path) -> Result<PathBuf, String> {
    if let Some(t) = checked_trash(root)? {
        return Ok(t);
    }
    let trash = root.join(DELETED_SETS);
    std::fs::create_dir_all(&trash).map_err(|e| format!("cannot create {}: {e}", trash.display()))?;
    match checked_trash(root)? {
        Some(t) => Ok(t),
        None => Err(format!("cannot create {}: it is not a folder", trash.display())),
    }
}

/// lazer: `BeatmapManager.Delete` (soft: `DeletePending`, protected sets kept): every set imported into
/// `songs` moves into the deleted folder, out of the library scan's sight. Returns how many sets went.
pub fn delete_all_beatmaps(songs: &Path) -> Result<usize, String> {
    delete_all_beatmaps_in(songs, &forbidden_roots())
}

fn delete_all_beatmaps_in(songs: &Path, forbidden: &[PathBuf]) -> Result<usize, String> {
    let root = validate_root_in(songs, "beatmaps", forbidden)?;
    let sets: Vec<PathBuf> = own_set_dirs(&root)?.into_iter().filter(|s| is_direct_child(s, &root)).collect();
    if sets.is_empty() {
        return Ok(0);
    }
    let trash = ensure_trash(&root)?;
    let mut moved = 0;
    for set in &sets {
        let name = set.file_name().ok_or_else(|| format!("{} has no folder name", set.display()))?.to_string_lossy().into_owned();
        let dest = free_name(&trash, &name);
        if !is_direct_child(&dest, &trash) {
            return Err(format!("Refused: {} is not inside the deleted folder, so nothing more was moved.", dest.display()));
        }
        std::fs::rename(set, &dest).map_err(|e| format!("cannot delete {}: {e}", set.display()))?;
        moved += 1;
    }
    Ok(moved)
}

/// lazer: `BeatmapManager.UndeleteAll`: every soft-deleted set comes back (a set whose folder was taken
/// again in the meantime keeps its free name). Returns how many sets came back.
pub fn restore_beatmaps(songs: &Path) -> Result<usize, String> {
    restore_beatmaps_in(songs, &forbidden_roots())
}

fn restore_beatmaps_in(songs: &Path, forbidden: &[PathBuf]) -> Result<usize, String> {
    let root = validate_root_in(songs, "beatmaps", forbidden)?;
    let Some(trash) = checked_trash(&root)? else { return Ok(0) };
    let rd = std::fs::read_dir(&trash).map_err(|e| format!("cannot read {}: {e}", trash.display()))?;
    let mut entries: Vec<_> = rd.filter_map(Result::ok).collect();
    entries.sort_by_key(|e| e.file_name());
    let mut restored = 0;
    for e in &entries {
        if !e.file_type().is_ok_and(|t| t.is_dir()) || entry_is_link(e) {
            continue;
        }
        let from = e.path();
        if !is_own_set(&from) || !is_direct_child(&from, &trash) {
            continue;
        }
        let name = e.file_name().to_string_lossy().into_owned();
        let dest = free_name(&root, &name);
        if !is_direct_child(&dest, &root) {
            return Err(format!("Refused: {} is not inside the beatmaps folder, so nothing more was restored.", dest.display()));
        }
        std::fs::rename(&from, &dest).map_err(|err| format!("cannot restore {}: {err}", from.display()))?;
        restored += 1;
    }
    let _ = std::fs::remove_dir(&trash);
    Ok(restored)
}

/// lazer: `BeatmapManager.DeleteVideos`: the first video file of each imported set is deleted (one per set).
/// Returns how many videos went.
pub fn delete_beatmap_videos(songs: &Path) -> Result<usize, String> {
    delete_beatmap_videos_in(songs, &forbidden_roots())
}

fn delete_beatmap_videos_in(songs: &Path, forbidden: &[PathBuf]) -> Result<usize, String> {
    let root = validate_root_in(songs, "beatmaps", forbidden)?;
    let mut deleted = 0;
    for set in own_set_dirs(&root)? {
        if !is_direct_child(&set, &root) {
            continue;
        }
        let rd = std::fs::read_dir(&set).map_err(|e| format!("cannot read {}: {e}", set.display()))?;
        let mut files: Vec<PathBuf> = rd.filter_map(Result::ok).filter(|e| e.file_type().is_ok_and(|t| t.is_file() && !t.is_symlink()) && !entry_is_link(e)).map(|e| e.path()).collect();
        files.sort();
        // lazer: `b.Files.FirstOrDefault(f => VIDEO_EXTENSIONS.Any(f.Filename.EndsWith(ex)))`
        if let Some(video) = files.iter().find(|p| p.extension().is_some_and(|x| VIDEO_EXTENSIONS.iter().any(|v| x.to_string_lossy().eq_ignore_ascii_case(v.trim_start_matches('.'))))) {
            std::fs::remove_file(video).map_err(|e| format!("cannot delete {}: {e}", video.display()))?;
            deleted += 1;
        }
    }
    Ok(deleted)
}

/// lazer: `BeatmapManager.RestoreAll` clears `BeatmapInfo.Hidden`. osu-rs's imported sets carry no hidden
/// marker (its scan lists every difficulty), so there is nothing of ours to unhide; lazer's hidden flags live
/// in the read-only lazer library and are never changed here. Returns how many difficulties (always none) restored.
pub fn restore_hidden_difficulties(songs: &Path) -> Result<usize, String> {
    // The scan itself is the check: every osu!standard difficulty of every imported set is listed.
    let mut _scanned = 0usize;
    for set in set_dirs(songs)? {
        if let Ok(rd) = std::fs::read_dir(&set) {
            _scanned += rd.filter_map(Result::ok).filter(|e| e.path().extension().is_some_and(|x| x.eq_ignore_ascii_case("osu"))).count();
        }
    }
    Ok(0)
}

/// lazer: `SkinManager.Delete` over every (non-protected) skin: every skin folder osu-rs imported goes.
/// Lazer's own skins and stable's live in other folders and are never passed here.
pub fn delete_all_skins(skins: &Path) -> Result<usize, String> {
    delete_all_skins_in(skins, &forbidden_roots())
}

fn delete_all_skins_in(skins: &Path, forbidden: &[PathBuf]) -> Result<usize, String> {
    let root = validate_root_in(skins, "skins", forbidden)?;
    let rd = match std::fs::read_dir(&root) {
        Ok(rd) => rd,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(0),
        Err(e) => return Err(format!("cannot read {}: {e}", root.display())),
    };
    let mut entries: Vec<_> = rd.filter_map(Result::ok).collect();
    entries.sort_by_key(|e| e.file_name());
    let mut deleted = 0;
    for e in &entries {
        if e.file_type().is_ok_and(|t| t.is_dir()) && !entry_is_link(e) && !e.file_name().to_string_lossy().starts_with('.') {
            let p = e.path();
            if is_own_skin(&p) && is_direct_child(&p, &root) {
                std::fs::remove_dir_all(&p).map_err(|err| format!("cannot delete {}: {err}", p.display()))?;
                deleted += 1;
            }
        }
    }
    Ok(deleted)
}

/// lazer: `CollectionsSettings.deleteAllCollections` (`realm.RemoveAll<BeatmapCollection>()`): osu-rs's own
/// collections file goes empty (the tombstones of collections deleted in the manage dialog stay, so those
/// lazer collections stay deleted here). Lazer's collections are read from its library and stay. Returns how
/// many went. A successful delete bumps the collections version, so an open song select dropdown re-reads
/// the file instead of still listing the deleted own collections.
pub fn delete_all_collections(file: &Path) -> Result<usize, String> {
    let own = crate::own_collections::load_own_from(file);
    let n = own.len();
    if n > 0 {
        crate::own_collections::save_own_to_result(file, &[]).map_err(|e| format!("cannot delete the collections in {}: {e}", file.display()))?;
        crate::own_collections::note_own_collections_changed_externally();
    }
    Ok(n)
}

/// The file soft-deleted own mod presets wait in, beside the own presets file.
fn deleted_presets_file(file: &Path) -> PathBuf {
    file.with_file_name("mod-presets.deleted.json")
}

/// lazer: `ModPresetSettings.deleteAllModPresets` (soft: `DeletePending = true`): osu-rs's own presets move
/// to the deleted file (kept across a later delete, as pending ones stay pending). Returns how many went.
/// The backup is written atomically first and the own file cleared only after that write succeeded, so a
/// failed write loses nothing and is reported; if clearing the own file fails, the backup is rolled back
/// to what it held before, so a retry cannot duplicate the presets it already kept.
///
/// The copies are appended, never deduplicated: two presets with the same name and settings are two
/// presets (the column allows saving the same one twice), and a soft delete then restore must bring both
/// back — a set-membership merge would silently drop every duplicate after the first.
pub fn delete_all_mod_presets(file: &Path) -> Result<usize, String> {
    let own = crate::mod_presets::load_own_from(file);
    if own.is_empty() {
        return Ok(0);
    }
    let deleted_path = deleted_presets_file(file);
    let deleted_before = crate::mod_presets::load_own_from(&deleted_path);
    let mut deleted = deleted_before.clone();
    deleted.extend(own.iter().cloned());
    crate::mod_presets::save_own_to_result(&deleted_path, &deleted).map_err(|e| format!("cannot keep the deleted mod presets in {}: {e}", deleted_path.display()))?;
    if let Err(e) = crate::mod_presets::save_own_to_result(file, &[]) {
        // roll the backup back so a retry appends once, not twice
        let back = crate::mod_presets::save_own_to_result(&deleted_path, &deleted_before);
        return Err(match back {
            Ok(()) => format!("cannot delete the mod presets in {}: {e}", file.display()),
            Err(back) => format!("cannot delete the mod presets in {}: {e}; also cannot put the deleted-presets backup back ({back}) — the presets are in both files and were not lost", file.display()),
        });
    }
    crate::mod_presets::note_own_presets_changed_externally();
    Ok(own.len())
}

/// lazer: `ModPresetSettings.undeleteModPresets` (`DeletePending = false`): the soft-deleted own presets
/// come back (one whose name is taken again comes back alongside the new one — the column shows both).
/// Returns how many came back. The presets file is written atomically first and the backup cleared only
/// after that write succeeded, so a failed write keeps the backup whole and is reported; if clearing the
/// backup fails, the presets file is rolled back to what it held before, so a retry restores once.
///
/// The copies are appended, never deduplicated (see [`delete_all_mod_presets`]): a restored preset that is
/// identical to one already in the file — a duplicate saved twice, or the same preset made again after the
/// delete — is kept as its own entry, so delete/restore is lossless for duplicates.
pub fn restore_mod_presets(file: &Path) -> Result<usize, String> {
    let deleted_path = deleted_presets_file(file);
    let deleted = crate::mod_presets::load_own_from(&deleted_path);
    if deleted.is_empty() {
        return Ok(0);
    }
    let own_before = crate::mod_presets::load_own_from(file);
    let mut own = own_before.clone();
    own.extend(deleted.iter().cloned());
    crate::mod_presets::save_own_to_result(file, &own).map_err(|e| format!("cannot restore the mod presets into {}: {e}", file.display()))?;
    if let Err(e) = crate::mod_presets::save_own_to_result(&deleted_path, &[]) {
        // roll the presets file back so a retry appends once, not twice
        let back = crate::mod_presets::save_own_to_result(file, &own_before);
        return Err(match back {
            Ok(()) => format!("cannot clear the deleted mod presets in {}: {e}", deleted_path.display()),
            Err(back) => format!("cannot clear the deleted mod presets in {}: {e}; also cannot put the mod presets file back ({back}) — the restored presets are in both files and were not lost", deleted_path.display()),
        });
    }
    crate::mod_presets::note_own_presets_changed_externally();
    Ok(deleted.len())
}

/// Maintenance's reset-all-offsets over osu-rs's own saved offsets (see [`crate::offsets::OffsetStore::clear_all`]).
pub fn reset_offsets(path: &Path) -> Result<usize, String> {
    crate::offsets::OffsetStore::open(Some(path.to_path_buf())).clear_all()
}

/// Deletes the `.osr` files in osu-rs own replay folder `dir` (the replays of the scores just deleted).
/// Anything else in the folder stays. Returns how many files went.
pub fn delete_replay_files(dir: &Path) -> Result<usize, String> {
    let rd = match std::fs::read_dir(dir) {
        Ok(rd) => rd,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(0),
        Err(e) => return Err(format!("cannot read {}: {e}", dir.display())),
    };
    let mut deleted = 0;
    for e in rd.filter_map(Result::ok) {
        let p = e.path();
        if p.extension().is_some_and(|x| x.eq_ignore_ascii_case("osr")) {
            std::fs::remove_file(&p).map_err(|err| format!("cannot delete {}: {err}", p.display()))?;
            deleted += 1;
        }
    }
    Ok(deleted)
}

/// The folder shipped beatmap actions can change. A custom root may be a portable stable installation.
fn app_songs_root(app_data: &Path, selected: &Path) -> Result<PathBuf, String> {
    let own = app_data.join("osu-rs");
    let songs = own.join("songs");
    if path_is_link(&own) || path_is_link(&songs) || path_key(&songs) != path_key(selected) {
        return Err("Beatmap maintenance requires osu-rs's default songs folder and a local osu-rs data directory.".into());
    }
    Ok(songs)
}

fn maintenance_songs_root() -> Result<PathBuf, String> {
    let app_data = std::env::var_os("APPDATA").ok_or("Beatmap maintenance requires the default osu-rs AppData folder.")?;
    app_songs_root(Path::new(&app_data), &crate::loader::songs_dir())
}

/// Runs one confirmed Maintenance delete over the real folders, returning (how many went, the toast text).
/// shortcut: lazer runs these on background tasks; osu-rs runs them on the window thread (renames and small
/// file rewrites), which the player may notice as a brief pause on a very large songs folder.
pub fn run_delete(kind: MaintenanceKind) -> Result<(usize, String), String> {
    match kind {
        MaintenanceKind::Beatmaps => {
            let n = delete_all_beatmaps(&maintenance_songs_root()?)?;
            Ok((n, format!("Deleted {n} beatmap set{} imported into osu-rs.", if n == 1 { "" } else { "s" })))
        }
        MaintenanceKind::BeatmapVideos => {
            let n = delete_beatmap_videos(&maintenance_songs_root()?)?;
            // lazer: MaintenanceSettingsStrings.NoVideosFoundToDelete / "Deleted {deleted} beatmap video(s)!"
            Ok((n, if n == 0 { "No videos found to delete!".into() } else { format!("Deleted {n} beatmap video(s)!") }))
        }
        MaintenanceKind::BeatmapOffsets => {
            let path = crate::offsets::OffsetStore::default_path().ok_or("no place to save offsets (APPDATA is not set)")?;
            let n = reset_offsets(&path)?;
            // lazer: MaintenanceSettingsStrings.AllOffsetsReset (ours reset only the offsets osu-rs saved)
            let _ = n;
            Ok((n, "All offsets saved by osu-rs have been reset!".into()))
        }
        // Disabled in the shipped UI (see the module doc): refused here at the dispatch as well, so no
        // dialog, script or future caller can reach the bulk skin delete. The helper stays for a
        // re-enable behind an ownership proof.
        MaintenanceKind::Skins => Err("Delete ALL skins is disabled: the skins folder can be a linked or unrecognised stable Skins folder, so only removing one skin at a time is safe here.".into()),
        MaintenanceKind::Collections => {
            let file = crate::own_collections::own_file().ok_or("no settings file for osu-rs's collections")?;
            let n = delete_all_collections(&file)?;
            // lazers `DeletedAllCollections` says "all" because its realm write takes every collection;
            // here only osu-rs's own went (lazer's read-only collections stay), so the toast says that.
            Ok((n, if n == 0 { "No collections saved by osu-rs found to delete!".into() } else { format!("Deleted {n} collection{} saved by osu-rs. Collections from your osu! lazer library stay.", if n == 1 { "" } else { "s" }) }))
        }
        // Disabled in the shipped UI (see the module doc): refused here at the dispatch as well. The
        // score-log clear alone would be safe, but the bulk action also sweeps the replay folder, which
        // can be linked to a lazer/stable replays folder.
        MaintenanceKind::Scores => Err("Delete ALL scores is disabled: it also deletes replay files, and the replays folder can be linked to your lazer or stable replays. Delete scores one at a time instead.".into()),
        MaintenanceKind::ModPresets => {
            let file = crate::mod_presets::own_file().ok_or("no settings file for osu-rs's mod presets")?;
            let n = delete_all_mod_presets(&file)?;
            // lazer: MaintenanceSettingsStrings.DeletedAllModPresets / NoModPresetsFoundToDelete
            Ok((n, if n == 0 { "No mod presets found to delete!".into() } else { "Deleted all mod presets!".into() }))
        }
    }
}

/// Runs one Maintenance restore over the real folders, returning (how many came back, the toast text).
pub fn run_restore(kind: MaintenanceRestore) -> Result<(usize, String), String> {
    match kind {
        MaintenanceRestore::HiddenDifficulties => {
            let n = restore_hidden_difficulties(&maintenance_songs_root()?)?;
            Ok((n, format!("Restored {n} hidden difficulties.")))
        }
        MaintenanceRestore::RecentlyDeletedBeatmaps => {
            let n = restore_beatmaps(&maintenance_songs_root()?)?;
            Ok((n, format!("Restored {n} recently deleted beatmap set{}.", if n == 1 { "" } else { "s" })))
        }
        MaintenanceRestore::RecentlyDeletedModPresets => {
            let file = crate::mod_presets::own_file().ok_or("no settings file for osu-rs's mod presets")?;
            let n = restore_mod_presets(&file)?;
            // lazer: MaintenanceSettingsStrings.RestoredAllDeletedModPresets / NoModPresetsFoundToRestore
            Ok((n, if n == 0 { "No mod presets found to restore!".into() } else { "Restored all deleted mod presets!".into() }))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use osu_lazer::mod_select::presets::PresetSource;

    fn write(path: &Path, text: &str) {
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, text).unwrap();
    }

    /// A fake lazer library folder (maps, a skin, a score file): maintenance must never touch it.
    fn lazer_witness(root: &Path) -> Vec<PathBuf> {
        let map = root.join("lazer").join("files").join("set").join("a.osu");
        let video = root.join("lazer").join("files").join("set").join("v.mp4");
        let skin = root.join("lazer").join("files").join("skin").join("skin.ini");
        write(&map, "osu file format v14");
        write(&video, "video");
        write(&skin, "[General]");
        vec![map, video, skin]
    }

    fn assert_witness(files: &[PathBuf]) {
        for f in files {
            assert!(f.is_file(), "{} must survive maintenance untouched", f.display());
        }
    }

    #[cfg(windows)]
    fn junction(link: &Path, target: &Path) {
        let made = std::process::Command::new("cmd").args(["/C", "mklink", "/J"]).arg(link).arg(target).output().unwrap();
        assert!(made.status.success(), "mklink failed");
    }

    #[test]
    fn deleting_beatmaps_soft_deletes_only_ours_and_restore_brings_them_back() {
        let dir = tempfile::tempdir().unwrap();
        let songs = dir.path().join("osu-rs").join("songs");
        write(&songs.join("Set A").join("a.osu"), "map a");
        write(&songs.join("Set B").join("b.osu"), "map b");
        write(&songs.join("Not a set").join("readme.txt"), "keep me");
        let witness = lazer_witness(dir.path());

        assert_eq!(delete_all_beatmaps(&songs), Ok(2));
        assert_eq!(set_dirs(&songs).unwrap().len(), 1, "only the non-set folder is left for the scan to list");
        assert!(songs.join("Not a set").join("readme.txt").is_file(), "a folder with no .osu file directly inside is not an imported set");
        assert!(songs.join(DELETED_SETS).join("Set A").join("a.osu").is_file(), "the sets wait in the deleted folder");
        assert_witness(&witness);

        assert_eq!(restore_beatmaps(&songs), Ok(2));
        assert_eq!(set_dirs(&songs).unwrap().len(), 3, "both sets are listed again (and the non-set folder)");
        assert!(songs.join("Set A").join("a.osu").is_file());
        assert_witness(&witness);

        assert_eq!(restore_beatmaps(&songs), Ok(0), "nothing left to restore");
        assert_eq!(delete_all_beatmaps(&dir.path().join("no-songs")), Ok(0));
    }

    #[test]
    fn beatmap_roots_overlapping_the_forbidden_folder_are_refused_wholesale() {
        let dir = tempfile::tempdir().unwrap();
        let lazer = dir.path().join("lazer");
        let witness = lazer_witness(dir.path());
        let forbidden = [lazer.clone()];

        for root in [lazer.clone(), lazer.join("files"), dir.path().to_path_buf(), lazer.join("..").join("lazer").join("files")] {
            let err = delete_all_beatmaps_in(&root, &forbidden).unwrap_err();
            assert!(err.starts_with("Refused:"), "{err}");
            assert!(delete_all_skins_in(&root, &forbidden).is_err(), "{} must be refused for skins too", root.display());
            assert_witness(&witness);
        }
    }

    #[test]
    fn maintenance_requires_the_default_songs_root() {
        let dir = tempfile::tempdir().unwrap();
        let default = dir.path().join("osu-rs").join("songs");
        let portable = dir.path().join("portable").join("Songs");
        let video = portable.join("A").join("background.mp4");
        write(&video, "witness");
        assert_eq!(app_songs_root(dir.path(), &default), Ok(default));
        assert!(app_songs_root(dir.path(), &portable).is_err());
        assert_eq!(std::fs::read_to_string(video).unwrap(), "witness");
    }

    #[cfg(windows)]
    #[test]
    fn a_junction_songs_root_into_the_forbidden_folder_is_refused() {
        let dir = tempfile::tempdir().unwrap();
        let lazer = dir.path().join("lazer");
        let witness = lazer_witness(dir.path());
        let link = dir.path().join("songs-link");
        junction(&link, &lazer.join("files"));
        let err = delete_all_beatmaps_in(&link, &[lazer]).unwrap_err();
        assert!(err.starts_with("Refused:"), "{err}");
        assert_witness(&witness);
        std::fs::remove_dir(&link).unwrap();
    }

    #[cfg(windows)]
    #[test]
    fn beatmap_and_skin_deletes_skip_junctions_and_non_imports() {
        let dir = tempfile::tempdir().unwrap();
        let songs = dir.path().join("osu-rs").join("songs");
        write(&songs.join("Set A").join("a.osu"), "map");
        write(&songs.join("Nested only").join("sub").join("a.osu"), "map");
        // a victim set outside the songs root, reached only through a junction inside it
        let victim = dir.path().join("victim-files").join("a.osu");
        write(&victim, "keep me");
        junction(&songs.join("Linked set"), victim.parent().unwrap());

        assert_eq!(delete_all_beatmaps(&songs), Ok(1), "only the real imported set moves");
        assert!(victim.is_file(), "the junction's target is never followed");
        assert!(songs.join("Nested only").join("sub").join("a.osu").is_file(), "a .osu below the top level is not an imported set here");

        let skins = dir.path().join("osu-rs").join("skins");
        write(&skins.join("Mine").join("skin.ini"), "[General]");
        write(&skins.join("No ini").join("hitcircle.png"), "png");
        let skin_victim = dir.path().join("stable-skins").join("Cool").join("skin.ini");
        write(&skin_victim, "[General]");
        junction(&skins.join("Linked skin"), skin_victim.parent().unwrap());

        assert_eq!(delete_all_skins(&skins), Ok(1), "only the real imported skin goes");
        assert!(skin_victim.is_file());
        assert!(skins.join("No ini").join("hitcircle.png").is_file(), "a folder with no skin.ini directly inside is not deleted");
        std::fs::remove_dir(songs.join("Linked set")).unwrap();
        std::fs::remove_dir(skins.join("Linked skin")).unwrap();
    }

    #[cfg(windows)]
    #[test]
    fn a_junction_trash_folder_is_refused_for_delete_and_restore() {
        let dir = tempfile::tempdir().unwrap();
        let songs = dir.path().join("osu-rs").join("songs");
        write(&songs.join("Set A").join("a.osu"), "map");
        let victim = dir.path().join("victim").join("Victim set").join("v.osu");
        write(&victim, "keep me");
        junction(&songs.join(DELETED_SETS), victim.parent().unwrap().parent().unwrap());

        let err = delete_all_beatmaps(&songs).unwrap_err();
        assert!(err.starts_with("Refused:"), "{err}");
        assert!(songs.join("Set A").join("a.osu").is_file(), "nothing was deleted");
        assert!(victim.is_file());

        let err = restore_beatmaps(&songs).unwrap_err();
        assert!(err.starts_with("Refused:"), "{err}");
        assert!(victim.is_file(), "nothing was restored out of the junction");

        std::fs::remove_dir(songs.join(DELETED_SETS)).unwrap();
        assert_eq!(delete_all_beatmaps(&songs), Ok(1));
        assert_eq!(restore_beatmaps(&songs), Ok(1));
        assert!(victim.is_file());
    }

    #[test]
    fn deleting_videos_removes_the_first_video_of_each_own_set_only() {
        let dir = tempfile::tempdir().unwrap();
        let songs = dir.path().join("osu-rs").join("songs");
        write(&songs.join("Set A").join("a.osu"), "map");
        write(&songs.join("Set A").join("a.mp4"), "video");
        write(&songs.join("Set A").join("b.mp4"), "second video");
        write(&songs.join("Set B").join("b.osu"), "map");
        write(&songs.join("Set B").join("song.mp3"), "audio");
        let witness = lazer_witness(dir.path());

        assert_eq!(delete_beatmap_videos(&songs), Ok(1), "lazer deletes one video per set");
        assert!(!songs.join("Set A").join("a.mp4").exists());
        assert!(songs.join("Set A").join("b.mp4").is_file(), "the second video stays, as lazer keeps it");
        assert!(songs.join("Set B").join("song.mp3").is_file());
        assert_witness(&witness);
    }

    #[test]
    fn deleting_skins_removes_only_the_imported_folders() {
        let dir = tempfile::tempdir().unwrap();
        let skins = dir.path().join("osu-rs").join("skins");
        write(&skins.join("Mine").join("skin.ini"), "[General]");
        write(&skins.join("Other").join("hitcircle.png"), "png");
        let witness = lazer_witness(dir.path());

        assert_eq!(delete_all_skins(&skins), Ok(1));
        assert!(skins.join("Other").join("hitcircle.png").is_file(), "a folder with no skin.ini directly inside is not an imported skin");
        assert_witness(&witness);
        assert_eq!(delete_all_skins(&skins), Ok(0));
    }

    fn preset(name: &str, codes: &[&str]) -> osu_lazer::mod_select::presets::ModPreset {
        use osu_lazer::mod_select::model::{Mod, ModDef};
        osu_lazer::mod_select::presets::ModPreset {
            name: name.into(),
            description: String::new(),
            mods: codes.iter().map(|c| Mod::new(ModDef::find(c).expect("a mod"))).collect(),
            source: PresetSource::Own,
        }
    }

    #[test]
    fn collections_and_presets_delete_only_ours_and_presets_restore() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join("osu-rs");
        let witness = lazer_witness(dir.path());
        // a lazer-side collections/presets file, never passed to the functions below
        let lazer_file = dir.path().join("lazer").join("collections.json");
        write(&lazer_file, "{\"collections\":[{\"id\":\"x\"}]}");

        let coll_file = root.join("collections.json");
        crate::own_collections::save_own_to(
            &coll_file,
            &[osu_lazer::song_select::data::CollectionInfo { id: "1".into(), name: "Own".into(), md5s: vec!["aa".into()] }],
        );
        crate::own_collections::save_all_to(&coll_file, &crate::own_collections::load_own_from(&coll_file), &["hidden-import".into()]);
        assert_eq!(delete_all_collections(&coll_file), Ok(1));
        assert_eq!(crate::own_collections::load_deleted_from(&coll_file), ["hidden-import"]);
        assert!(crate::own_collections::load_own_from(&coll_file).is_empty());
        assert_eq!(delete_all_collections(&coll_file), Ok(0));

        let preset_file = root.join("mod-presets.json");
        crate::mod_presets::save_own_to(&preset_file, &[preset("HR", &["HR"]), preset("HD", &["HD"])]);
        let version = crate::mod_presets::own_version();
        assert_eq!(delete_all_mod_presets(&preset_file), Ok(2));
        assert!(crate::mod_presets::own_version() > version, "a maintenance preset delete is an external change");
        assert!(crate::mod_presets::load_own_from(&preset_file).is_empty(), "the own presets are soft-deleted");
        assert_eq!(crate::mod_presets::load_own_from(&deleted_presets_file(&preset_file)).len(), 2, "they wait in the deleted file");
        assert_eq!(restore_mod_presets(&preset_file), Ok(2));
        let back: Vec<String> = crate::mod_presets::load_own_from(&preset_file).iter().map(|p| p.name.clone()).collect();
        assert_eq!(back, ["HR", "HD"]);
        assert_eq!(restore_mod_presets(&preset_file), Ok(0));

        assert!(lazer_file.is_file(), "the lazer-side file was never touched");
        assert_witness(&witness);
    }

    /// The bulk collections delete (own collections only) reports a failed write and loses nothing; a
    /// successful one keeps the manage-dialog tombstones and bumps the version an open dropdown polls.
    #[test]
    fn a_failed_bulk_collections_delete_keeps_everything_and_a_successful_one_bumps_the_version() {
        let dir = tempfile::tempdir().unwrap();
        let coll_file = dir.path().join("osu-rs").join("collections.json");
        crate::own_collections::save_all_to(&coll_file, &[osu_lazer::song_select::data::CollectionInfo { id: "1".into(), name: "Own".into(), md5s: vec!["aa".into()] }], &["hidden-import".into()]);

        // the temp file's path is a folder: the write must fail and lose nothing
        std::fs::create_dir_all(coll_file.with_extension("json.tmp")).unwrap();
        assert!(delete_all_collections(&coll_file).is_err());
        assert_eq!(crate::own_collections::load_own_from(&coll_file).len(), 1, "the own collection stays where it was");
        assert_eq!(crate::own_collections::load_deleted_from(&coll_file), ["hidden-import"]);

        std::fs::remove_dir(coll_file.with_extension("json.tmp")).unwrap();
        let version = crate::own_collections::own_version();
        assert_eq!(delete_all_collections(&coll_file), Ok(1));
        assert!(crate::own_collections::own_version() > version, "an open dropdown re-reads the file");
        assert!(crate::own_collections::load_own_from(&coll_file).is_empty());
        assert_eq!(crate::own_collections::load_deleted_from(&coll_file), ["hidden-import"], "the tombstone survives the bulk delete");
    }

    #[test]
    fn a_failed_preset_write_keeps_the_backup_and_the_presets() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join("osu-rs");
        let preset_file = root.join("mod-presets.json");
        crate::mod_presets::save_own_to(&preset_file, &[preset("HR", &["HR"])]);

        // the deleted-presets path is a folder: the backup write must fail and lose nothing
        std::fs::create_dir_all(deleted_presets_file(&preset_file)).unwrap();
        assert!(delete_all_mod_presets(&preset_file).is_err());
        assert_eq!(crate::mod_presets::load_own_from(&preset_file).len(), 1, "the presets stay where they were");

        // restore: back up one preset, then make the destination a folder so its write fails
        std::fs::remove_dir(deleted_presets_file(&preset_file)).unwrap();
        assert_eq!(delete_all_mod_presets(&preset_file), Ok(1));
        std::fs::remove_file(&preset_file).unwrap();
        std::fs::create_dir(&preset_file).unwrap();
        assert!(restore_mod_presets(&preset_file).is_err());
        assert_eq!(crate::mod_presets::load_own_from(&deleted_presets_file(&preset_file)).len(), 1, "the backup is not cleared after a failed restore write");

        std::fs::remove_dir(&preset_file).unwrap();
        assert_eq!(restore_mod_presets(&preset_file), Ok(1));
        assert_eq!(crate::mod_presets::load_own_from(&preset_file).len(), 1);
        assert!(crate::mod_presets::load_own_from(&deleted_presets_file(&preset_file)).is_empty());
    }

    /// Duplicate presets (same name and settings, saved twice) are two entries: a delete keeps every
    /// copy in the backup and a restore brings every copy back — including a copy identical to one made
    /// again while the deleted ones waited. A set-membership merge lost each duplicate after the first.
    #[test]
    fn duplicate_presets_survive_delete_and_restore_losslessly() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join("osu-rs");
        let preset_file = root.join("mod-presets.json");
        let dup = preset("Same", &["HR"]);
        let other = preset("Same", &["HD"]);
        // the same preset twice, plus a same-name different-settings one
        crate::mod_presets::save_own_to(&preset_file, &[dup.clone(), dup.clone(), other.clone()]);
        assert_eq!(delete_all_mod_presets(&preset_file), Ok(3));
        assert!(crate::mod_presets::load_own_from(&preset_file).is_empty());
        assert_eq!(crate::mod_presets::load_own_from(&deleted_presets_file(&preset_file)).len(), 3, "every copy waits in the backup");
        // a second delete of nothing appends nothing
        assert_eq!(delete_all_mod_presets(&preset_file), Ok(0));
        assert_eq!(crate::mod_presets::load_own_from(&deleted_presets_file(&preset_file)).len(), 3);
        // the player makes the same preset again while the deleted ones wait
        crate::mod_presets::save_own_to(&preset_file, std::slice::from_ref(&dup));
        assert_eq!(restore_mod_presets(&preset_file), Ok(3));
        // the new copy plus all three restored ones, duplicates intact
        assert_eq!(crate::mod_presets::load_own_from(&preset_file), vec![dup.clone(), dup.clone(), dup.clone(), other]);
        assert!(crate::mod_presets::load_own_from(&deleted_presets_file(&preset_file)).is_empty());
        assert_eq!(restore_mod_presets(&preset_file), Ok(0), "a second restore adds nothing");
        assert_eq!(crate::mod_presets::load_own_from(&preset_file).len(), 4);
    }

    /// The two bulk deletes that do not ship are refused at the dispatch itself, before any folder is
    /// touched (these run against the real-folder dispatch, so the refusal must come first).
    #[test]
    fn the_unshipped_bulk_deletes_are_refused_at_the_dispatch() {
        for kind in [MaintenanceKind::Skins, MaintenanceKind::Scores] {
            let err = run_delete(kind).unwrap_err();
            assert!(err.contains("disabled"), "{kind:?}: {err}");
        }
        for kind in [MaintenanceKind::Beatmaps, MaintenanceKind::BeatmapVideos, MaintenanceKind::BeatmapOffsets, MaintenanceKind::Collections, MaintenanceKind::ModPresets] {
            assert!(kind.shipped(), "{kind:?} still ships");
        }
        assert!(!MaintenanceKind::Skins.shipped() && !MaintenanceKind::Scores.shipped());
    }

    #[test]
    fn deleting_replay_files_removes_only_osr_files() {
        let dir = tempfile::tempdir().unwrap();
        write(&dir.path().join("aa-1.osr"), "replay");
        write(&dir.path().join("bb-2.osr"), "replay");
        write(&dir.path().join("notes.txt"), "keep me");
        assert_eq!(delete_replay_files(dir.path()), Ok(2));
        assert!(dir.path().join("notes.txt").is_file());
    }

    #[test]
    fn restoring_hidden_difficulties_changes_nothing_of_ours() {
        // osu-rs imported sets carry no hidden marker: the restore is a no-op over own data (and lazer's
        // hidden flags are read-only and untouched).
        let dir = tempfile::tempdir().unwrap();
        let songs = dir.path().join("songs");
        write(&songs.join("Set").join("a.osu"), "map");
        assert_eq!(restore_hidden_difficulties(&songs), Ok(0));
        assert!(songs.join("Set").join("a.osu").is_file());
    }
}
