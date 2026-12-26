//! Exercise the actual release packager and atomic update on scratch bundles, without launching them.
use osu_update::install::{can_stage_update, swap_portable_file};
use std::io::Write;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::{fs, process::Command};

const EXE: &str = "Contents/MacOS/osu-rs";

fn run(command: &mut Command) {
    assert!(command.status().unwrap().success(), "{command:?}");
}

/// Builds with the real packager, then gives the bundle the practice edition's identity. The packager ships Pure, which has its own
/// names and no updates; the updater only accepts the practice edition.
fn package(dir: &Path, version: &str) -> (PathBuf, PathBuf) {
    let out = dir.join(version);
    let archive = dir.join(format!("{version}.zip"));
    let fixture = dir.join("fixture.c");
    let binary = dir.join("fixture");
    fs::write(&fixture, "int main(void) { return 0; }").unwrap();
    assert!(Command::new("cc").args(["-arch", "arm64"]).arg(fixture).arg("-o").arg(&binary).status().unwrap().success());
    let status = Command::new("python3")
        .arg("-I")
        .arg(Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tools/make-pack.py"))
        .arg(&out)
        .arg("--exe").arg(binary).args(["--version", version])
        .status().unwrap();
    assert!(status.success());
    let app = out.join("osu-rs.app");
    fs::rename(out.join("osu-pure.app"), &app).unwrap();
    fs::rename(app.join("Contents/MacOS/osu-pure"), app.join(EXE)).unwrap();
    for set in ["Set :CFBundleExecutable osu-rs", "Set :CFBundleIdentifier org.nevihub.osu-rs"] {
        run(Command::new("/usr/libexec/PlistBuddy").args(["-c", set]).arg(app.join("Contents/Info.plist")));
    }
    run(Command::new("/usr/bin/codesign").args(["--force", "-s", "-"]).arg(&app));
    // -D: files only, as the packager writes them
    run(Command::new("/usr/bin/zip").current_dir(&out).arg("-qrD").arg(&archive).arg("osu-rs.app"));
    (app, archive)
}

#[test]
fn mac_update_exchanges_the_sealed_bundle_even_if_renamed() {
    let temp = tempfile::tempdir().unwrap();
    let (app, _) = package(temp.path(), "2026.1212.1-beta");
    let (next, archive) = package(temp.path(), "2026.1213.2-beta");
    let renamed = temp.path().join("My practice.app");
    fs::rename(app, &renamed).unwrap();
    fs::write(temp.path().join("notes"), "mine").unwrap();
    let exe = renamed.join(EXE);
    assert!(can_stage_update(&exe));
    swap_portable_file(fs::File::open(archive).unwrap(), &exe).unwrap();
    assert_eq!(fs::read(renamed.join("Contents/Info.plist")).unwrap(), fs::read(next.join("Contents/Info.plist")).unwrap());
    assert_ne!(fs::metadata(exe).unwrap().permissions().mode() & 0o111, 0);
    assert!(Command::new("/usr/bin/codesign").args(["--verify", "--deep", "--strict"]).arg(&renamed).status().unwrap().success());
    assert_eq!(fs::read_to_string(temp.path().join("notes")).unwrap(), "mine");
    assert!(!temp.path().join(format!(".osu-rs-update-{}", std::process::id())).exists());
}

#[test]
fn ordinary_directory_entries_in_a_repacked_archive_are_accepted() {
    let temp = tempfile::tempdir().unwrap();
    let (app, _) = package(temp.path(), "2026.1212.1-beta");
    let (next, _) = package(temp.path(), "2026.1213.2-beta");
    let archive = temp.path().join("repacked.zip");
    assert!(Command::new("/usr/bin/zip").current_dir(next.parent().unwrap())
        .arg("-qr").arg(&archive).arg("osu-rs.app").status().unwrap().success());
    swap_portable_file(fs::File::open(archive).unwrap(), &app.join(EXE)).unwrap();
    assert_eq!(fs::read(app.join("Contents/Info.plist")).unwrap(), fs::read(next.join("Contents/Info.plist")).unwrap());
}

#[test]
fn no_restart_offer_if_a_bundle_cannot_be_staged() {
    let temp = tempfile::tempdir().unwrap();
    let exe = temp.path().join("shared.app").join(EXE);
    assert!(!can_stage_update(&temp.path().join("osu-rs")));
    let stage = temp.path().join(format!(".osu-rs-update-{}", std::process::id()));
    fs::create_dir(&stage).unwrap();
    assert!(!can_stage_update(&exe));
    assert!(stage.exists(), "never remove a staging folder left by someone else");
    fs::remove_dir(stage).unwrap();
    fs::set_permissions(temp.path(), fs::Permissions::from_mode(0o555)).unwrap();
    let can_write = fs::write(temp.path().join("probe"), b"").is_ok();
    let can_stage = can_stage_update(&exe);
    fs::set_permissions(temp.path(), fs::Permissions::from_mode(0o755)).unwrap();
    assert_eq!(can_stage, can_write, "respect actual permissions, including privileged test users");
}

#[test]
fn malformed_bundle_never_replaces_or_writes_outside_the_old_install() {
    let temp = tempfile::tempdir().unwrap();
    let (app, archive) = package(temp.path(), "2026.1212.1-beta");
    let exe = app.join(EXE);
    let before = fs::read(&exe).unwrap();
    for path in ["osu-rs.exe", "osu-rs.app/Contents/../../../escape", "osu-rs.app/Contents/MacOS/osu-rs"] {
        let mut zip = zip::ZipWriter::new(fs::File::create(&archive).unwrap());
        zip.start_file(path, zip::write::SimpleFileOptions::default()).unwrap();
        zip.write_all(b"bad update").unwrap();
        zip.finish().unwrap();
        assert!(swap_portable_file(fs::File::open(&archive).unwrap(), &exe).is_err());
        assert_eq!(fs::read(&exe).unwrap(), before);
        assert!(!app.parent().unwrap().join("escape").exists());
        assert_eq!(fs::read_dir(app.parent().unwrap()).unwrap().count(), 1);
    }
}
