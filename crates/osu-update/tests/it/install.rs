//! The portable zip swap and the install-kind pick, against temp folders.

use osu_update::install::{install_kind, remove_leftovers, swap_portable_file, InstallError};
use osu_update::InstallKind;
use std::fs;
use std::io::Write;
use std::path::Path;

/// The binary name in the portable package on this host (`osu-rs` on Linux, `osu-rs.exe` elsewhere).
fn binary_name() -> &'static str {
    if cfg!(target_os = "linux") { "osu-rs" } else { "osu-rs.exe" }
}

fn make_zip(path: &Path, files: &[(&str, &[u8], u32)]) {
    let mut w = zip::ZipWriter::new(fs::File::create(path).unwrap());
    for (n, b, mode) in files {
        let opts = zip::write::SimpleFileOptions::default().unix_permissions(*mode);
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
    // off Windows the uninstaller belongs to some Wine install, not to this binary
    let want = if cfg!(windows) { InstallKind::Installed } else { InstallKind::Portable };
    assert_eq!(install_kind(&exe), want);
}

#[test]
fn the_swap_replaces_the_exe_and_keeps_the_old_one_aside_until_the_next_start() {
    let bin = binary_name();
    let d = tempfile::tempdir().unwrap();
    let app = d.path().join("app");
    fs::create_dir_all(app.join("LICENSES")).unwrap();
    fs::write(app.join(bin), "old exe").unwrap();
    fs::write(app.join("README.txt"), "old readme").unwrap();
    fs::write(app.join("LICENSES").join("a.txt"), "old a").unwrap();
    fs::write(app.join("user-notes.txt"), "mine").unwrap();
    let zip = d.path().join("osu-rs-portable.zip");
    make_zip(&zip, &[(bin, b"new exe", 0o644), ("README.txt", b"new readme", 0o644), ("LICENSES/a.txt", b"new a", 0o644), ("LICENSES/b.txt", b"new b", 0o644)]);

    swap_portable_file(fs::File::open(&zip).unwrap(), &app.join(bin)).unwrap();

    assert_eq!(read(&app.join(bin)), "new exe");
    assert_eq!(read(&app.join("README.txt")), "new readme");
    assert_eq!(read(&app.join("LICENSES").join("a.txt")), "new a");
    assert_eq!(read(&app.join("LICENSES").join("b.txt")), "new b");
    assert_eq!(read(&app.join("user-notes.txt")), "mine", "files the package does not hold are left alone");
    assert_eq!(read(&app.join(format!("{bin}.osu-rs-old"))), "old exe", "the running exe was renamed, not overwritten");

    remove_leftovers(&app);
    assert!(!app.join(format!("{bin}.osu-rs-old")).exists());
    assert!(!app.join("LICENSES").join("a.txt.osu-rs-old").exists());
    assert_eq!(read(&app.join(bin)), "new exe");
    assert_eq!(read(&app.join("user-notes.txt")), "mine");
}

#[test]
fn a_package_one_folder_deep_and_an_exe_with_another_name() {
    let bin = binary_name();
    let other = if cfg!(target_os = "linux") { "osu-app" } else { "osu-app.exe" };
    let d = tempfile::tempdir().unwrap();
    let exe = d.path().join(other);
    fs::write(&exe, "old").unwrap();
    let zip = d.path().join("p.zip");
    let entry = format!("osu-rs-portable/{bin}");
    make_zip(&zip, &[(entry.as_str(), b"new", 0o644), ("osu-rs-portable/README.txt", b"r", 0o644)]);
    swap_portable_file(fs::File::open(&zip).unwrap(), &exe).unwrap();
    assert_eq!(read(&exe), "new", "the package's exe replaces the running one by path");
    assert_eq!(read(&d.path().join("README.txt")), "r");
    assert!(!d.path().join("osu-rs-portable").exists());
}

#[test]
fn a_package_without_an_exe_or_a_broken_zip_changes_nothing() {
    let bin = binary_name();
    let d = tempfile::tempdir().unwrap();
    let exe = d.path().join(bin);
    fs::write(&exe, "old").unwrap();
    let zip = d.path().join("p.zip");
    make_zip(&zip, &[("README.txt", b"r", 0o644)]);
    let missing = swap_portable_file(fs::File::open(&zip).unwrap(), &exe);
    #[cfg(target_os = "linux")]
    assert!(matches!(missing, Err(InstallError::NoBinary)), "{missing:?}");
    #[cfg(not(target_os = "linux"))]
    assert!(matches!(missing, Err(InstallError::NoExe)), "{missing:?}");
    fs::write(&zip, "this is not a zip").unwrap();
    assert!(matches!(swap_portable_file(fs::File::open(&zip).unwrap(), &exe), Err(InstallError::Zip(_))));
    assert_eq!(read(&exe), "old");
    assert_eq!(fs::read_dir(d.path()).unwrap().count(), 2, "no staged or renamed files are left");
}

#[test]
fn a_failure_halfway_puts_the_old_files_back() {
    let bin = binary_name();
    let d = tempfile::tempdir().unwrap();
    let exe = d.path().join(bin);
    fs::write(&exe, "old exe").unwrap();
    // the second file cannot be moved aside (a folder holds the name its old copy would get): the exe's move is undone
    fs::write(d.path().join("README.txt"), "old readme").unwrap();
    fs::create_dir(d.path().join("README.txt.osu-rs-old")).unwrap();
    fs::write(d.path().join("README.txt.osu-rs-old").join("keep"), "x").unwrap();
    let zip = d.path().join("p.zip");
    make_zip(&zip, &[(bin, b"new exe", 0o644), ("README.txt", b"r", 0o644)]);
    assert!(swap_portable_file(fs::File::open(&zip).unwrap(), &exe).is_err());
    assert_eq!(read(&exe), "old exe");
    assert_eq!(read(&d.path().join("README.txt")), "old readme");
    assert!(!d.path().join(format!("{bin}.osu-rs-old")).exists());
    assert!(!d.path().join(format!("{bin}.osu-rs-new")).exists());
}

#[test]
fn names_that_climb_out_of_the_folder_are_skipped() {
    let bin = binary_name();
    let d = tempfile::tempdir().unwrap();
    let app = d.path().join("app");
    fs::create_dir(&app).unwrap();
    let exe = app.join(bin);
    fs::write(&exe, "old").unwrap();
    let zip = d.path().join("p.zip");
    make_zip(&zip, &[(bin, b"new", 0o644), ("../evil.txt", b"x", 0o644)]);
    swap_portable_file(fs::File::open(&zip).unwrap(), &exe).unwrap();
    assert_eq!(read(&exe), "new");
    assert!(!d.path().join("evil.txt").exists());
}

#[cfg(not(target_os = "linux"))]
#[test]
fn an_exe_name_in_any_case_replaces_the_running_one() {
    let d = tempfile::tempdir().unwrap();
    let exe = d.path().join("osu-rs.exe");
    fs::write(&exe, "old").unwrap();
    let zip = d.path().join("p.zip");
    make_zip(&zip, &[("OSU-RS.EXE", b"new", 0o644)]);
    swap_portable_file(fs::File::open(&zip).unwrap(), &exe).unwrap();
    assert_eq!(read(&exe), "new");
}

#[cfg(target_os = "linux")]
#[test]
fn the_linux_zip_swap_replaces_the_binary_keeps_its_mode_and_leaves_other_files() {
    let d = tempfile::tempdir().unwrap();
    let app = d.path().join("app");
    fs::create_dir_all(app.join("LICENSES")).unwrap();
    fs::write(app.join("osu-rs"), "old binary").unwrap();
    fs::write(app.join("README.txt"), "old readme").unwrap();
    fs::write(app.join("LICENSES").join("a.txt"), "old a").unwrap();
    fs::write(app.join("user-notes.txt"), "mine").unwrap();
    let zip = d.path().join("osu-rs-linux.zip");
    make_zip(&zip, &[("osu-rs", b"new binary", 0o755), ("README.txt", b"new readme", 0o644), ("LICENSES/b.txt", b"new b", 0o644)]);

    swap_portable_file(fs::File::open(&zip).unwrap(), &app.join("osu-rs")).unwrap();

    assert_eq!(read(&app.join("osu-rs")), "new binary");
    assert_eq!(read(&app.join("README.txt")), "new readme");
    assert_eq!(read(&app.join("LICENSES").join("b.txt")), "new b");
    assert_eq!(read(&app.join("user-notes.txt")), "mine", "files the package does not hold are left alone");
    assert_eq!(read(&app.join("osu-rs.osu-rs-old")), "old binary", "the running binary was renamed, not overwritten");
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = fs::metadata(app.join("osu-rs")).unwrap().permissions().mode();
        assert_eq!(mode & 0o777, 0o755, "the new binary is executable with the zip's mode: {mode:o}");
    }

    remove_leftovers(&app);
    assert!(!app.join("osu-rs.osu-rs-old").exists());
    assert_eq!(read(&app.join("osu-rs")), "new binary");
}

#[cfg(target_os = "linux")]
#[test]
fn a_linux_zip_without_the_exact_binary_changes_nothing() {
    let d = tempfile::tempdir().unwrap();
    let exe = d.path().join("osu-rs");
    fs::write(&exe, "old").unwrap();
    let zip = d.path().join("p.zip");
    // `OSU-RS` and `osu-rs.exe` are not the Linux binary name
    make_zip(&zip, &[("OSU-RS", b"new", 0o755), ("osu-rs.exe", b"windows", 0o755)]);
    assert!(matches!(swap_portable_file(fs::File::open(&zip).unwrap(), &exe), Err(InstallError::NoBinary)));
    assert_eq!(read(&exe), "old");
}

#[cfg(target_os = "linux")]
#[test]
fn linux_names_with_a_dotdot_component_are_skipped_not_normalised() {
    let d = tempfile::tempdir().unwrap();
    let app = d.path().join("app");
    fs::create_dir(&app).unwrap();
    let exe = app.join("osu-rs");
    fs::write(&exe, "old").unwrap();
    let zip = d.path().join("p.zip");
    make_zip(&zip, &[("osu-rs", b"new", 0o755), ("a/../evil.txt", b"x", 0o644)]);
    swap_portable_file(fs::File::open(&zip).unwrap(), &exe).unwrap();
    assert_eq!(read(&exe), "new");
    assert!(!app.join("evil.txt").exists(), "`a/../evil.txt` was not normalised to `evil.txt`");
    assert!(!app.join("a").exists());
}

#[cfg(target_os = "linux")]
#[test]
fn a_swap_through_a_symlinked_folder_is_refused() {
    let d = tempfile::tempdir().unwrap();
    let app = d.path().join("app");
    let outside = d.path().join("outside");
    fs::create_dir_all(&app).unwrap();
    fs::create_dir_all(&outside).unwrap();
    std::os::unix::fs::symlink(&outside, app.join("LICENSES")).unwrap();
    let exe = app.join("osu-rs");
    fs::write(&exe, "old").unwrap();
    let zip = d.path().join("p.zip");
    make_zip(&zip, &[("osu-rs", b"new", 0o755), ("LICENSES/b.txt", b"x", 0o644)]);
    assert!(swap_portable_file(fs::File::open(&zip).unwrap(), &exe).is_err());
    assert_eq!(read(&exe), "old");
    assert!(!outside.join("b.txt").exists(), "nothing was written through the symlink");
    assert!(!app.join("osu-rs.osu-rs-new").exists(), "the staged binary was cleaned up");
}

#[cfg(target_os = "linux")]
#[test]
fn a_swap_into_a_symlinked_install_folder_is_refused() {
    let d = tempfile::tempdir().unwrap();
    let real = d.path().join("real");
    fs::create_dir_all(&real).unwrap();
    fs::write(real.join("osu-rs"), "old").unwrap();
    let link = d.path().join("link");
    std::os::unix::fs::symlink(&real, &link).unwrap();
    let zip = d.path().join("p.zip");
    make_zip(&zip, &[("osu-rs", b"new", 0o755)]);
    assert!(swap_portable_file(fs::File::open(&zip).unwrap(), &link.join("osu-rs")).is_err());
    assert_eq!(read(&real.join("osu-rs")), "old");
}

#[cfg(target_os = "linux")]
#[test]
fn a_symlink_entry_is_not_extracted() {
    let d = tempfile::tempdir().unwrap();
    let exe = d.path().join("osu-rs");
    fs::write(&exe, "old").unwrap();
    let zip = d.path().join("p.zip");
    {
        let mut w = zip::ZipWriter::new(fs::File::create(&zip).unwrap());
        let opts = zip::write::SimpleFileOptions::default().unix_permissions(0o755);
        w.start_file("osu-rs", opts).unwrap();
        w.write_all(b"new").unwrap();
        w.add_symlink("evil-link", "osu-rs", opts).unwrap();
        w.finish().unwrap();
    }
    swap_portable_file(fs::File::open(&zip).unwrap(), &exe).unwrap();
    assert_eq!(read(&exe), "new");
    assert!(!d.path().join("evil-link").exists());
}
