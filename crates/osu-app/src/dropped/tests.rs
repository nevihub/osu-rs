use super::*;
use std::io::Write;

fn osu_text(version: &str, title: &str) -> String {
    format!(
        "osu file format v14\n\n[General]\nAudioFilename: Song.MP3\nMode: 0\n\n[Metadata]\nTitle:{title}\nArtist:Some Artist\nCreator:Mapper\nVersion:{version}\nBeatmapSetID:777\n\n[TimingPoints]\n0,500,4,2,0,60,1,0\n\n[HitObjects]\n256,192,1000,1,0\n"
    )
}

fn zip_file(path: &Path, entries: &[(&str, Vec<u8>)]) {
    let mut z = zip::ZipWriter::new(std::fs::File::create(path).unwrap());
    let opts = zip::write::SimpleFileOptions::default();
    for (n, d) in entries {
        z.start_file(*n, opts).unwrap();
        z.write_all(d).unwrap();
    }
    z.finish().unwrap();
}

fn open_in(songs: &Path) -> impl FnOnce() -> Result<Library, String> + use<> {
    let songs = songs.to_path_buf();
    move || Library::open_with_stable(None, &songs, None, None).map_err(|e| e.to_string())
}

#[test]
fn files_are_sorted_by_extension() {
    assert_eq!(kind_of(Path::new("a/b.OSZ")), Kind::Beatmap);
    assert_eq!(kind_of(Path::new("x.osk")), Kind::Skin);
    assert_eq!(kind_of(Path::new("x.zip")), Kind::Other);
    assert_eq!(kind_of(Path::new("noext")), Kind::Other);
}

/// An empty library (a PC without lazer) gets sets from dropped files, and the library handed over lists them.
#[test]
fn dropped_sets_and_skins_are_imported_and_listed() {
    let tmp = tempfile::tempdir().unwrap();
    let songs = tmp.path().join("songs");
    let skins = tmp.path().join("skins");
    let empty = Library::open_with_stable(None, &songs, None, None).unwrap();
    assert!(empty.sets().is_empty(), "a PC without lazer starts with no sets");

    let a = tmp.path().join("1 Some Artist - First.osz");
    let b = tmp.path().join("2 Some Artist - Second.osz");
    let bad = tmp.path().join("3 Broken.osz");
    let skin = tmp.path().join("pretty.osk");
    zip_file(&a, &[("a.osu", osu_text("Easy", "First").into_bytes()), ("Song.MP3", b"mp3".to_vec())]);
    zip_file(&b, &[("b.osu", osu_text("Hard", "Second").into_bytes()), ("Song.MP3", b"mp3".to_vec())]);
    std::fs::write(&bad, b"not a zip").unwrap();
    zip_file(&skin, &[("skin.ini", b"[General]\nName: Pretty\n".to_vec()), ("cursor.png", b"x".to_vec())]);
    let notes = tmp.path().join("readme.txt");
    std::fs::write(&notes, b"x").unwrap();

    let out = import_all(&[a, b, bad, skin, notes], open_in(&songs), Some(&skins));
    let (lib, _model) = out.library.expect("two sets were added");
    assert_eq!(lib.sets().len(), 2);
    assert!(!lib.search("first").is_empty() && !lib.search("second").is_empty());
    assert!(out.message.contains("Imported 2 beatmap sets"), "{}", out.message);
    assert!(out.message.contains("Imported skin Pretty"), "{}", out.message);
    assert!(out.message.contains("3 Broken.osz"), "the failure is named: {}", out.message);
    assert!(out.message.contains("1 dropped file was ignored"), "{}", out.message);
    assert_eq!(crate::own_skins::names_in(Some(&skins)), ["Pretty"]);

    // They are in the songs folder, so the next start lists them without anything dropped.
    assert_eq!(Library::open_with_stable(None, &songs, None, None).unwrap().sets().len(), 2);
}

#[test]
fn only_failures_hand_over_no_library() {
    let tmp = tempfile::tempdir().unwrap();
    let bad = tmp.path().join("x.osz");
    std::fs::write(&bad, b"nope").unwrap();
    let out = import_all(&[bad], open_in(&tmp.path().join("songs")), None);
    assert!(out.library.is_none());
    assert!(out.message.contains("x.osz"), "{}", out.message);
    let none = import_all(&[], open_in(&tmp.path().join("songs")), None);
    assert_eq!(none.message, "Nothing to import");
}

#[test]
fn a_library_that_cannot_open_says_so() {
    let tmp = tempfile::tempdir().unwrap();
    let a = tmp.path().join("a.osz");
    zip_file(&a, &[("a.osu", osu_text("E", "T").into_bytes())]);
    let out = import_all(&[a], || Err("cannot open the songs folder: denied".to_string()), None);
    assert!(out.library.is_none() && out.message.contains("denied"), "{}", out.message);
}

/// A finished browser download is queued like a dropped file: it imports, is listed, and stays where it is (nothing deletes it).
#[test]
fn a_completed_download_imports_like_a_drop_and_stays() {
    let tmp = tempfile::tempdir().unwrap();
    let skins = tmp.path().join("skins");
    let dl = tmp.path().join("downloads");
    std::fs::create_dir_all(&dl).unwrap();
    let skin = dl.join("pretty.osk");
    zip_file(&skin, &[("skin.ini", b"[General]\nName: Pretty\n".to_vec()), ("cursor.png", b"x".to_vec())]);
    let out = import_all(std::slice::from_ref(&skin), open_in(&tmp.path().join("songs")), Some(&skins));
    assert!(out.message.contains("Imported skin Pretty"), "{}", out.message);
    assert!(skin.exists(), "the download stays in the downloads folder");
}

/// A file waiting in the import queue is not deleted by the downloads clear.
#[test]
fn the_clear_keeps_files_waiting_for_the_import() {
    let tmp = tempfile::tempdir().unwrap();
    let (queued, other) = (tmp.path().join("queued.osk"), tmp.path().join("other.osk"));
    std::fs::write(&queued, b"x").unwrap();
    std::fs::write(&other, b"x").unwrap();
    QUEUE.lock().unwrap().push(queued.clone());
    let cleared = crate::skin_browser::clear_downloads(tmp.path());
    QUEUE.lock().unwrap().clear();
    assert_eq!(cleared.map(|c| c.0), Some(1));
    assert!(queued.exists() && !other.exists());
}
