//! macOS seals the executable, Info.plist and resources together. Stage a complete bundle
//! beside the live one so a bad download or a failed exchange leaves the original intact.
use super::InstallError;
use std::ffi::{CString, c_char, c_int, c_uint};
use std::os::unix::ffi::OsStrExt;
use std::os::unix::fs::{DirBuilderExt, OpenOptionsExt};
use std::path::{Component, Path};
use std::{fs, io, process};

const BUNDLE: &str = "osu-rs.app";
const BINARY: &str = "Contents/MacOS/osu-rs";

fn stage_beside(exe: &Path) -> io::Result<(&Path, std::path::PathBuf)> {
    let app = exe.ancestors().nth(3)
        .filter(|p| p.extension().is_some_and(|e| e == "app") && p.join(BINARY) == exe && !p.is_symlink())
        .ok_or_else(|| io::Error::other("not running inside an osu-rs application bundle"))?;
    let parent = app.parent().ok_or_else(|| io::Error::other("application has no parent"))?;
    let stage = parent.join(format!(".osu-rs-update-{}", process::id()));
    fs::DirBuilder::new().mode(0o700).create(&stage)?;
    Ok((app, stage))
}

/// Test the actual parent directory before offering to quit. A shared or translocated app
/// can be executable while its containing directory is read-only to this user.
pub fn can_stage_update(exe: &Path) -> bool {
    stage_beside(exe).and_then(|(_, stage)| fs::remove_dir(stage)).is_ok()
}

/// The caller verifies the release digest on this same open handle before updating.
pub fn swap_portable_file(zip: fs::File, exe: &Path) -> Result<(), InstallError> {
    let (app, stage) = stage_beside(exe)?;
    let new = stage.join(BUNDLE);
    let result = verify(app).and_then(|()| unpack(zip, &new)).and_then(|()| {
        verify(&new)?;
        exchange(app, &new)?;
        Ok(())
    });
    // Only our private staging directory is removed. After a successful swap it holds the old app.
    let _ = fs::remove_dir_all(stage);
    result
}

fn unpack(zip: fs::File, app: &Path) -> Result<(), InstallError> {
    let mut archive = zip::ZipArchive::new(io::BufReader::new(zip))?;
    for i in 0..archive.len() {
        let mut entry = archive.by_index(i)?;
        let name = entry.name()?;
        let file = Path::new(name.as_ref());
        let rel = file.strip_prefix(BUNDLE).ok().filter(|rel| {
            (rel.starts_with("Contents") || rel.as_os_str().is_empty()) && rel.components().all(|c| matches!(c, Component::Normal(_)))
        }).ok_or_else(|| io::Error::other("unexpected path in update bundle"))?;
        // zip -r records directories explicitly. Only create them as parents of actual files.
        if entry.is_dir() && entry.unix_mode().is_none_or(|m| matches!(m & 0o170000, 0 | 0o040000)) {
            continue;
        }
        if rel.as_os_str().is_empty() || !entry.is_file() || entry.unix_mode().is_some_and(|m| !matches!(m & 0o170000, 0 | 0o100000)) {
            return Err(io::Error::other("expected a regular file in update bundle").into());
        }
        let dest = app.join(rel);
        fs::create_dir_all(dest.parent().unwrap())?;
        let mode = if rel == Path::new(BINARY) { 0o755 } else { 0o644 };
        let mut out = fs::OpenOptions::new().create_new(true).write(true).mode(mode).open(dest)?;
        io::copy(&mut entry, &mut out)?;
        out.sync_all()?;
    }
    Ok(())
}

fn verify(app: &Path) -> Result<(), InstallError> {
    if !app.join(BINARY).is_file() {
        return Err(InstallError::NoBinary);
    }
    // The digest authenticates the asset. Check that the ad-hoc signature still seals the
    // extracted bundle, including its identity and resource files, before making it live.
    let check = process::Command::new("/usr/bin/codesign")
        .args(["--verify", "--deep", "--strict", "-R=identifier \"org.nevihub.osu-rs\""])
        .arg(app).output()?;
    if !check.status.success() {
        return Err(io::Error::other(String::from_utf8_lossy(&check.stderr).into_owned()).into());
    }
    Ok(())
}

fn exchange(a: &Path, b: &Path) -> io::Result<()> {
    // Darwin stdio.h: RENAME_SWAP exchanges two existing names atomically, including directories.
    const RENAME_SWAP: c_uint = 2;
    unsafe extern "C" {
        fn renamex_np(from: *const c_char, to: *const c_char, flags: c_uint) -> c_int;
    }
    let (a, b) = (CString::new(a.as_os_str().as_bytes())?, CString::new(b.as_os_str().as_bytes())?);
    // SAFETY: both NUL-terminated paths live for the call. Darwin retains neither pointer.
    if unsafe { renamex_np(a.as_ptr(), b.as_ptr(), RENAME_SWAP) } == 0 { Ok(()) } else { Err(io::Error::last_os_error()) }
}
