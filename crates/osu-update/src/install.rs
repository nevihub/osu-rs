//! Telling an installed copy from a portable one, and putting a downloaded update in place.
//!
//! Installed: the Inno Setup installer is run silently over the existing install (`tools/installer/osu-rs.iss`), after the game has
//! quit. Portable: the new files of `osu-rs-portable.zip` replace the old ones; a running exe cannot be overwritten on Windows but it
//! can be renamed, so each file in the way is renamed to `<name>.osu-rs-old` first and the leftovers are deleted on the next start.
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
}

/// Installed when the installer's uninstaller sits beside the exe, portable otherwise. (The portable zip holds no `unins000.exe`.)
pub fn install_kind(exe: &Path) -> InstallKind {
    if exe.parent().is_some_and(|d| d.join(UNINSTALLER).is_file()) {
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

/// Unpacks `zip` over the portable copy that `exe` belongs to. The package's `osu-rs.exe` replaces `exe` (whatever it is called);
/// every other file replaces the file of that name in `exe`'s folder. A file that exists is renamed to `<name>.osu-rs-old` first. When
/// something fails, the renames are undone and the new files that were put in are removed.
pub fn swap_portable(zip: &Path, exe: &Path) -> Result<(), InstallError> {
    swap_portable_file(fs::File::open(zip)?, exe)
}

/// Like [`swap_portable`] for a zip that is already open, so the caller can hash and unpack the very same handle.
pub fn swap_portable_file(zip: fs::File, exe: &Path) -> Result<(), InstallError> {
    let dir = exe.parent().ok_or_else(|| io::Error::other("the exe has no folder"))?;
    let mut archive = zip::ZipArchive::new(io::BufReader::new(zip))?;
    // the package may be one folder deep (`osu-rs-portable/osu-rs.exe`)
    let mut names: Vec<(usize, PathBuf)> = Vec::new();
    for i in 0..archive.len() {
        let f = archive.by_index(i)?;
        if f.is_dir() {
            continue;
        }
        // `enclosed_name` refuses `..` and absolute paths
        if let Some(p) = f.enclosed_name() {
            names.push((i, p));
        }
    }
    let top = names.first().and_then(|(_, p)| p.components().next()).map(|c| c.as_os_str().to_owned());
    let one_folder = names.len() > 1 && names.iter().all(|(_, p)| p.components().count() > 1 && p.components().next().map(|c| c.as_os_str().to_owned()) == top);
    let mut plan: Vec<(usize, PathBuf)> = Vec::new();
    let mut has_exe = false;
    for (i, p) in names {
        let rel: PathBuf = if one_folder { p.components().skip(1).collect() } else { p };
        let target = if rel.as_os_str().eq_ignore_ascii_case("osu-rs.exe") {
            has_exe = true;
            exe.to_path_buf()
        } else {
            dir.join(&rel)
        };
        plan.push((i, target));
    }
    if !has_exe {
        return Err(InstallError::NoExe);
    }

    // 1. unpack beside the targets under a temporary name, so a failure here changes nothing
    let mut staged: Vec<(PathBuf, PathBuf)> = Vec::new(); // (staged, target)
    let mut stage = |staged: &mut Vec<(PathBuf, PathBuf)>, i: usize, target: &Path| -> Result<(), InstallError> {
        if let Some(d) = target.parent() {
            fs::create_dir_all(d)?;
        }
        let tmp = with_suffix(target, ".osu-rs-new");
        let mut f = archive.by_index(i)?;
        let mut out = fs::File::create(&tmp)?;
        staged.push((tmp, target.to_path_buf()));
        io::copy(&mut f, &mut out)?;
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

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    fn make_zip(path: &Path, files: &[(&str, &[u8])]) {
        let mut w = zip::ZipWriter::new(fs::File::create(path).unwrap());
        let opts = zip::write::SimpleFileOptions::default();
        for (n, b) in files {
            w.start_file(*n, opts).unwrap();
            w.write_all(b).unwrap();
        }
        w.finish().unwrap();
    }

    fn read(p: &Path) -> String {
        fs::read_to_string(p).unwrap()
    }

    #[test]
    fn an_uninstaller_beside_the_exe_means_installed() {
        let d = tempfile::tempdir().unwrap();
        let exe = d.path().join("osu-rs.exe");
        fs::write(&exe, "x").unwrap();
        assert_eq!(install_kind(&exe), InstallKind::Portable);
        fs::write(d.path().join("unins000.exe"), "x").unwrap();
        assert_eq!(install_kind(&exe), InstallKind::Installed);
    }

    #[test]
    fn the_swap_replaces_the_exe_and_keeps_the_old_one_aside_until_the_next_start() {
        let d = tempfile::tempdir().unwrap();
        let app = d.path().join("app");
        fs::create_dir_all(app.join("LICENSES")).unwrap();
        fs::write(app.join("osu-rs.exe"), "old exe").unwrap();
        fs::write(app.join("README.txt"), "old readme").unwrap();
        fs::write(app.join("LICENSES").join("a.txt"), "old a").unwrap();
        fs::write(app.join("user-notes.txt"), "mine").unwrap();
        let zip = d.path().join("osu-rs-portable.zip");
        make_zip(&zip, &[("osu-rs.exe", b"new exe"), ("README.txt", b"new readme"), ("LICENSES/a.txt", b"new a"), ("LICENSES/b.txt", b"new b")]);

        swap_portable(&zip, &app.join("osu-rs.exe")).unwrap();

        assert_eq!(read(&app.join("osu-rs.exe")), "new exe");
        assert_eq!(read(&app.join("README.txt")), "new readme");
        assert_eq!(read(&app.join("LICENSES").join("a.txt")), "new a");
        assert_eq!(read(&app.join("LICENSES").join("b.txt")), "new b");
        assert_eq!(read(&app.join("user-notes.txt")), "mine", "files the package does not hold are left alone");
        assert_eq!(read(&app.join("osu-rs.exe.osu-rs-old")), "old exe", "the running exe was renamed, not overwritten");

        remove_leftovers(&app);
        assert!(!app.join("osu-rs.exe.osu-rs-old").exists());
        assert!(!app.join("LICENSES").join("a.txt.osu-rs-old").exists());
        assert_eq!(read(&app.join("osu-rs.exe")), "new exe");
        assert_eq!(read(&app.join("user-notes.txt")), "mine");
    }

    #[test]
    fn a_package_one_folder_deep_and_an_exe_with_another_name() {
        let d = tempfile::tempdir().unwrap();
        let exe = d.path().join("osu-app.exe");
        fs::write(&exe, "old").unwrap();
        let zip = d.path().join("p.zip");
        make_zip(&zip, &[("osu-rs-portable/osu-rs.exe", b"new"), ("osu-rs-portable/README.txt", b"r")]);
        swap_portable(&zip, &exe).unwrap();
        assert_eq!(read(&exe), "new", "the package's exe replaces the running one by path");
        assert_eq!(read(&d.path().join("README.txt")), "r");
        assert!(!d.path().join("osu-rs-portable").exists());
    }

    #[test]
    fn a_package_without_an_exe_or_a_broken_zip_changes_nothing() {
        let d = tempfile::tempdir().unwrap();
        let exe = d.path().join("osu-rs.exe");
        fs::write(&exe, "old").unwrap();
        let zip = d.path().join("p.zip");
        make_zip(&zip, &[("README.txt", b"r")]);
        assert!(matches!(swap_portable(&zip, &exe), Err(InstallError::NoExe)));
        fs::write(&zip, "this is not a zip").unwrap();
        assert!(matches!(swap_portable(&zip, &exe), Err(InstallError::Zip(_))));
        assert_eq!(read(&exe), "old");
        assert_eq!(fs::read_dir(d.path()).unwrap().count(), 2, "no staged or renamed files are left");
    }

    #[test]
    fn a_failure_halfway_puts_the_old_files_back() {
        let d = tempfile::tempdir().unwrap();
        let exe = d.path().join("osu-rs.exe");
        fs::write(&exe, "old exe").unwrap();
        // the second file cannot be moved aside (a folder holds the name its old copy would get): the exe's move is undone
        fs::write(d.path().join("README.txt"), "old readme").unwrap();
        fs::create_dir(d.path().join("README.txt.osu-rs-old")).unwrap();
        fs::write(d.path().join("README.txt.osu-rs-old").join("keep"), "x").unwrap();
        let zip = d.path().join("p.zip");
        make_zip(&zip, &[("osu-rs.exe", b"new exe"), ("README.txt", b"r")]);
        assert!(swap_portable(&zip, &exe).is_err());
        assert_eq!(read(&exe), "old exe");
        assert_eq!(read(&d.path().join("README.txt")), "old readme");
        assert!(!d.path().join("osu-rs.exe.osu-rs-old").exists());
        assert!(!d.path().join("osu-rs.exe.osu-rs-new").exists());
    }

    #[test]
    fn names_that_climb_out_of_the_folder_are_skipped() {
        let d = tempfile::tempdir().unwrap();
        let app = d.path().join("app");
        fs::create_dir(&app).unwrap();
        let exe = app.join("osu-rs.exe");
        fs::write(&exe, "old").unwrap();
        let zip = d.path().join("p.zip");
        make_zip(&zip, &[("osu-rs.exe", b"new"), ("../evil.txt", b"x")]);
        swap_portable(&zip, &exe).unwrap();
        assert_eq!(read(&exe), "new");
        assert!(!d.path().join("evil.txt").exists());
    }
}
