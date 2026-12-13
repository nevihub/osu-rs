//! Telling an installed copy from a portable one, and putting a downloaded update in place.
//!
//! Installed: the Inno Setup installer is run silently over the existing install (`tools/installer/osu-rs.iss`), after the game has
//! quit. Portable: the new files of the portable zip (`osu-rs-portable.zip` on Windows, `osu-rs-linux.zip` on Linux) replace the old
//! ones; a running exe cannot be overwritten on Windows but it can be renamed, so each file in the way is renamed to `<name>.osu-rs-old`
//! first and the leftovers are deleted on the next start. On Linux the binary's mode from the zip is kept on the staged file.
//! On macOS, exchange the whole signed application with its replacement in one filesystem operation.
//!
//! lazer: osu.Desktop/Updater/VelopackUpdateManager.cs `restartToApplyUpdate` (`WaitExitThenApplyUpdates`: the update is applied after
//! the game has exited, and lazer restarts into it)

use crate::release::InstallKind;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

/// The name Inno Setup gives the uninstaller it writes beside the exe (`unins000.exe`).
const UNINSTALLER: &str = "unins000.exe";
/// The suffix of a file a portable swap moved out of the way.
pub const OLD_SUFFIX: &str = ".osu-rs-old";

#[derive(Debug, thiserror::Error)]
pub enum InstallError {
    #[error("io: {0}")]
    Io(#[from] io::Error),
    #[error("zip: {0}")]
    Zip(#[from] zip::result::ZipError),
    #[error("the package has no osu-rs.exe")]
    NoExe,
    #[error("the package has no osu-rs binary")]
    NoBinary,
}

/// Installed when the installer's uninstaller sits beside the exe, portable otherwise. (The portable zip holds no `unins000.exe`.)
/// Off Windows always portable: a Linux binary unpacked beside a Wine install must not take that install's uninstaller as its own.
pub fn install_kind(exe: &Path) -> InstallKind {
    if cfg!(windows) && exe.parent().is_some_and(|d| d.join(UNINSTALLER).is_file()) {
        InstallKind::Installed
    } else {
        InstallKind::Portable
    }
}

/// Runs the downloaded setup silently and returns at once; the setup carries on after this process has exited.
///
/// `relaunch`: the setup starts osu-rs again when it is done (the `[Run]` entry of the script that checks `/RELAUNCH=1`).
///
/// The setup starts by path: a caller that checked it keeps an [`crate::updater::open_locked`] handle open across this call,
/// so the file cannot be changed between the check and the start.
pub fn run_installer(setup: &Path, relaunch: bool) -> io::Result<()> {
    let mut cmd = std::process::Command::new(setup);
    cmd.args(["/VERYSILENT", "/SUPPRESSMSGBOXES", "/NORESTART", "/SP-", "/CLOSEAPPLICATIONS"]);
    if relaunch {
        cmd.arg("/RELAUNCH=1");
    }
    detach(&mut cmd);
    cmd.spawn().map(|_| ())
}

/// Starts `exe` again (the portable copy after its swap).
pub fn relaunch(exe: &Path) -> io::Result<()> {
    let mut cmd = std::process::Command::new(exe);
    if let Some(d) = exe.parent() {
        cmd.current_dir(d);
    }
    detach(&mut cmd);
    cmd.spawn().map(|_| ())
}

#[cfg(windows)]
fn detach(cmd: &mut std::process::Command) {
    use std::os::windows::process::CommandExt;
    // DETACHED_PROCESS | CREATE_NEW_PROCESS_GROUP | CREATE_NO_WINDOW: the child outlives this process and shares no console
    cmd.creation_flags(0x0000_0008 | 0x0000_0200 | 0x0800_0000);
}

#[cfg(not(windows))]
fn detach(_cmd: &mut std::process::Command) {}

#[cfg(target_os = "macos")]
mod macos;

#[cfg(target_os = "macos")]
pub use macos::{can_stage_update, swap_portable_file};
#[cfg(not(target_os = "macos"))]
pub use swap_flat_zip as swap_portable_file;

/// Unpack a flat Windows or Linux package using the same open file the caller hashed.
pub fn swap_flat_zip(zip: fs::File, exe: &Path) -> Result<(), InstallError> {
    let dir = exe.parent().ok_or_else(|| io::Error::other("the exe has no folder"))?;
    let mut archive = zip::ZipArchive::new(io::BufReader::new(zip))?;
    // the package may be one folder deep (`osu-rs-portable/osu-rs.exe`)
    let mut names: Vec<(usize, PathBuf)> = Vec::new();
    for i in 0..archive.len() {
        let f = archive.by_index(i)?;
        // regular files only: no directories, symlinks or other types (a type of 0 is a zip with no unix type)
        if !f.is_file() || f.unix_mode().is_some_and(|m| m & 0o170000 != 0 && m & 0o170000 != 0o100000) {
            continue;
        }
        // On Linux a `..` is refused outright: `enclosed_name` would normalise `a/../b` to `b`
        if cfg!(unix) && f.name().is_ok_and(|n| Path::new(n.as_ref()).components().any(|c| matches!(c, std::path::Component::ParentDir))) {
            continue;
        }
        // `enclosed_name` refuses `..` and absolute paths
        if let Some(p) = f.enclosed_name() {
            names.push((i, p));
        }
    }
    let one_folder = one_folder_deep(&names.iter().map(|(_, p)| p.clone()).collect::<Vec<_>>());
    let mut plan: Vec<(usize, PathBuf)> = Vec::new();
    let mut has_exe = false;
    for (i, p) in names {
        let rel: PathBuf = if one_folder { p.components().skip(1).collect() } else { p };
        // the binary is `osu-rs` (exact) on Linux, `osu-rs.exe` (any case, as before) on Windows
        let binary = if cfg!(unix) { rel == Path::new("osu-rs") } else { rel.as_os_str().eq_ignore_ascii_case("osu-rs.exe") };
        let target = if binary {
            has_exe = true;
            exe.to_path_buf()
        } else {
            dir.join(&rel)
        };
        plan.push((i, target));
    }
    if !has_exe {
        return Err(if cfg!(unix) { InstallError::NoBinary } else { InstallError::NoExe });
    }

    // 1. unpack beside the targets under a temporary name, so a failure here changes nothing
    let mut staged: Vec<(PathBuf, PathBuf)> = Vec::new(); // (staged, target)
    let mut stage = |staged: &mut Vec<(PathBuf, PathBuf)>, i: usize, target: &Path| -> Result<(), InstallError> {
        // Linux: a symlinked folder in the install (the install folder itself included) would carry the swap outside
        // it. Not on Windows, where a moved install left behind as a junction updated through it before (and must still).
        for anc in target.ancestors().skip(1).filter(|_| cfg!(not(windows))) {
            if fs::symlink_metadata(anc).is_ok_and(|m| m.file_type().is_symlink()) {
                return Err(io::Error::other(format!("{} is a symlink; not updating through it", anc.display())).into());
            }
            if anc == dir {
                break;
            }
        }
        if let Some(d) = target.parent() {
            fs::create_dir_all(d)?;
        }
        let tmp = with_suffix(target, ".osu-rs-new");
        let mut f = archive.by_index(i)?;
        #[cfg(unix)]
        let mode = f.unix_mode();
        let mut out = fs::File::create(&tmp)?;
        staged.push((tmp.clone(), target.to_path_buf()));
        io::copy(&mut f, &mut out)?;
        out.sync_all()?; // a write error that surfaces only at writeback must fail before the swap
        drop(out);
        #[cfg(unix)]
        if let Some(m) = mode && m & 0o777 != 0 {
            use std::os::unix::fs::PermissionsExt;
            fs::set_permissions(&tmp, fs::Permissions::from_mode(m & 0o777))?;
        }
        Ok(())
    };
    for (i, target) in &plan {
        if let Err(e) = stage(&mut staged, *i, target) {
            for (s, _) in &staged {
                let _ = fs::remove_file(s);
            }
            return Err(e);
        }
    }

    // 2. rename what is in the way, then move the new files in
    move_staged_into_place(staged)
}

/// Whether every path sits under one shared first folder, so the package is one folder deep.
fn one_folder_deep(paths: &[PathBuf]) -> bool {
    let top = paths.first().and_then(|p| p.components().next()).map(|c| c.as_os_str().to_owned());
    paths.len() > 1 && paths.iter().all(|p| p.components().count() > 1 && p.components().next().map(|c| c.as_os_str().to_owned()) == top)
}

/// Renames what is in the way to `<name>.osu-rs-old`, then moves each staged file in. On failure the old files are
/// put back (newest first) and the leftovers removed, so a half-applied swap keeps the old version running next start.
fn move_staged_into_place(staged: Vec<(PathBuf, PathBuf)>) -> Result<(), InstallError> {
    let mut moved: Vec<(PathBuf, Option<PathBuf>)> = Vec::new(); // (target, where the old file went)
    let result = (|| -> io::Result<()> {
        for (tmp, target) in &staged {
            let old = if target.exists() {
                let old = with_suffix(target, OLD_SUFFIX);
                let _ = fs::remove_file(&old);
                fs::rename(target, &old)?;
                Some(old)
            } else {
                None
            };
            moved.push((target.clone(), old));
            fs::rename(tmp, target)?;
        }
        Ok(())
    })();
    if let Err(e) = result {
        // undo, newest first
        for (target, old) in moved.into_iter().rev() {
            let _ = fs::remove_file(&target);
            if let Some(old) = old {
                let _ = fs::rename(old, target);
            }
        }
        for (s, _) in &staged {
            let _ = fs::remove_file(s);
        }
        return Err(e.into());
    }
    Ok(())
}

fn with_suffix(p: &Path, suffix: &str) -> PathBuf {
    let mut s = p.as_os_str().to_owned();
    s.push(suffix);
    PathBuf::from(s)
}

/// Deletes what an earlier swap left (`*.osu-rs-old`) in `dir` and one folder level below. Errors are ignored: the file may still be
/// in use by a process that is on its way out, and the next start tries again.
pub fn remove_leftovers(dir: &Path) {
    fn walk(dir: &Path, depth: u32) {
        let Ok(rd) = fs::read_dir(dir) else { return };
        for e in rd.flatten() {
            let p = e.path();
            if p.is_dir() {
                if depth < 2 {
                    walk(&p, depth + 1);
                }
            } else if p.file_name().and_then(|n| n.to_str()).is_some_and(|n| n.ends_with(OLD_SUFFIX) || n.ends_with(".osu-rs-new")) {
                let _ = fs::remove_file(&p);
            }
        }
    }
    walk(dir, 0);
}
