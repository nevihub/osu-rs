use super::*;
use std::io::Write;

fn osk(files: &[(&str, &[u8])]) -> Vec<u8> {
    let mut z = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
    let opts = zip::write::SimpleFileOptions::default();
    for (n, d) in files {
        z.start_file(*n, opts).unwrap();
        z.write_all(d).unwrap();
    }
    z.finish().unwrap().into_inner()
}

fn write(dir: &Path, name: &str, bytes: &[u8]) -> PathBuf {
    let p = dir.join(name);
    std::fs::write(&p, bytes).unwrap();
    p
}

#[test]
fn a_skin_is_unpacked_named_by_its_ini_and_listed() {
    let tmp = tempfile::tempdir().unwrap();
    let skins = tmp.path().join("skins");
    let f = write(tmp.path(), "download123.osk", &osk(&[("skin.ini", b"[General]\r\nName: My Skin\r\nAuthor: me\r\n"), ("hitcircle.png", b"PNG"), ("sounds/pop.wav", b"WAV")]));
    let name = import_osk(&f, &skins).unwrap();
    assert_eq!(name, "My Skin");
    assert_eq!(std::fs::read(skins.join("My Skin/hitcircle.png")).unwrap(), b"PNG");
    assert_eq!(std::fs::read(skins.join("My Skin/sounds/pop.wav")).unwrap(), b"WAV");
    assert_eq!(names_in(Some(&skins)), ["My Skin"]);
    assert_eq!(path_in(Some(&skins), "my skin"), Some(skins.join("My Skin")));
    assert_eq!(path_in(Some(&skins), "other"), None);
    // The scratch folder is gone.
    assert_eq!(std::fs::read_dir(&skins).unwrap().count(), 1);
}

#[test]
fn without_a_name_the_file_name_is_used_and_a_wrapping_folder_is_dropped() {
    let tmp = tempfile::tempdir().unwrap();
    let skins = tmp.path().join("skins");
    let f = write(tmp.path(), "Cool Skin v2.osk", &osk(&[("Cool/skin.ini", b"[General]\nVersion: 2.5\n"), ("Cool/cursor.png", b"C")]));
    let name = import_osk(&f, &skins).unwrap();
    assert_eq!(name, "Cool Skin v2");
    assert!(skins.join("Cool Skin v2/skin.ini").is_file() && skins.join("Cool Skin v2/cursor.png").is_file());
}

#[test]
fn importing_again_replaces_the_skin() {
    let tmp = tempfile::tempdir().unwrap();
    let skins = tmp.path().join("skins");
    let a = write(tmp.path(), "a.osk", &osk(&[("skin.ini", b"[General]\nName: S\n"), ("old.png", b"1")]));
    let b = write(tmp.path(), "b.osk", &osk(&[("skin.ini", b"[General]\nName: S\n"), ("new.png", b"2")]));
    import_osk(&a, &skins).unwrap();
    import_osk(&b, &skins).unwrap();
    assert!(skins.join("S/new.png").is_file() && !skins.join("S/old.png").exists());
    assert_eq!(names_in(Some(&skins)), ["S"]);
}

#[test]
fn a_failed_move_keeps_the_old_skin() {
    let tmp = tempfile::tempdir().unwrap();
    let dest = tmp.path().join("S");
    let new = tmp.path().join("new");
    std::fs::create_dir_all(&dest).unwrap();
    std::fs::write(dest.join("old.png"), b"1").unwrap();
    std::fs::create_dir_all(&new).unwrap();
    std::fs::write(new.join("new.png"), b"2").unwrap();
    // the move of the new skin fails; the old rename (dest -> aside) works
    let err = swap_in(&new, &dest, &|a, b| if a == new { Err(std::io::Error::other("boom")) } else { std::fs::rename(a, b) });
    assert!(err.is_err());
    assert!(dest.join("old.png").is_file() && !dest.join("new.png").exists(), "the old skin is back");
    let leftovers: Vec<_> = std::fs::read_dir(tmp.path()).unwrap().map(|e| e.unwrap().file_name()).collect();
    assert_eq!(leftovers.len(), 1, "no aside folder or temp left: {leftovers:?}");
    // and a move that works replaces it and leaves nothing behind
    std::fs::create_dir_all(&new).unwrap();
    std::fs::write(new.join("new.png"), b"2").unwrap();
    swap_in(&new, &dest, &|a, b| std::fs::rename(a, b)).unwrap();
    assert!(dest.join("new.png").is_file() && !dest.join("old.png").exists());
    assert_eq!(std::fs::read_dir(tmp.path()).unwrap().count(), 1);
}

#[test]
fn bad_archives_are_refused_and_leave_nothing() {
    let tmp = tempfile::tempdir().unwrap();
    let skins = tmp.path().join("skins");
    let not_zip = write(tmp.path(), "x.osk", b"hello");
    assert!(import_osk(&not_zip, &skins).unwrap_err().contains("not a skin archive"));
    let escape = write(tmp.path(), "e.osk", &osk(&[("..\\evil.txt", b"x")]));
    assert!(import_osk(&escape, &skins).unwrap_err().contains("leave the skin's folder"));
    let empty = write(tmp.path(), "n.osk", &osk(&[]));
    assert!(import_osk(&empty, &skins).unwrap_err().contains("no files"));
    assert!(import_osk(&tmp.path().join("missing.osk"), &skins).is_err());
    assert!(!tmp.path().join("evil.txt").exists());
    assert!(names_in(Some(&skins)).is_empty());
}

#[test]
fn windows_invalid_entry_names_are_refused_and_write_nothing_outside() {
    let bad = [
        ".. /evil.txt",
        ".. ./evil.txt",
        ".../evil.txt",
        "CON.txt",
        "con",
        "a/NUL",
        "aux.json",
        "COM1.txt",
        "lpt9.dat",
        "evil.txt.",
        "evil.txt ",
        "file:stream.txt",
        "../evil.txt",
        "/evil.txt",
    ];
    for name in bad {
        let tmp = tempfile::tempdir().unwrap();
        let skins = tmp.path().join("skins");
        let f = write(tmp.path(), "e.osk", &osk(&[("skin.ini", b"[General]\nName: S\n"), (name, b"x")]));
        let err = import_osk(&f, &skins).unwrap_err();
        assert!(err.contains("leave the skin's folder"), "{name:?}: {err}");
        assert!(!tmp.path().join("evil.txt").exists(), "{name:?}");
        assert!(names_in(Some(&skins)).is_empty(), "{name:?}");
        if skins.exists() {
            assert_eq!(std::fs::read_dir(&skins).unwrap().count(), 0, "{name:?}");
        }
    }
    // A long component and an illegal character are refused too.
    let long = format!("{}.png", "a".repeat(260));
    let tmp = tempfile::tempdir().unwrap();
    let skins = tmp.path().join("skins");
    let f = write(tmp.path(), "e.osk", &osk(&[("skin.ini", b"[General]\nName: S\n"), (long.as_str(), b"x")]));
    assert!(import_osk(&f, &skins).is_err());
    assert!(names_in(Some(&skins)).is_empty());
}

#[test]
fn folder_names_are_made_safe() {
    assert_eq!(folder_name("a/b:c*"), "a_b_c_");
    assert_eq!(folder_name("  .. "), "skin");
    assert_eq!(folder_name(&"x".repeat(200)).len(), 80);
}
