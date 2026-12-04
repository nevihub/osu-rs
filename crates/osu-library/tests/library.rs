use osu_library::{Library, LibraryError, Source};
use std::io::Write;
use std::path::Path;

fn osu_text(mode: u8, version: &str) -> String {
    format!(
        "osu file format v14\n\n[General]\nAudioFilename: Song.MP3\nMode: {mode}\n\n[Metadata]\nTitle:Fake Song\nArtist:Some Artist\nCreator:Mapper\nVersion:{version}\nBeatmapSetID:777\n\n[Events]\n//Background and Video events\n0,0,\"BG.jpg\",0,0\n\n[TimingPoints]\n0,500,4,2,0,60,1,0\n\n[HitObjects]\n256,192,1000,1,0\n"
    )
}

/// A fake sha256 (any 64 hex chars will do).
fn fake_hash(n: u8) -> String {
    format!("{:02x}", n).repeat(32)
}

fn put_store(root: &Path, hash: &str, data: &[u8]) {
    let p = root.join(&hash[0..1]).join(&hash[0..2]).join(hash);
    std::fs::create_dir_all(p.parent().unwrap()).unwrap();
    std::fs::write(p, data).unwrap();
}

#[test]
fn fake_lazer_store() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path().join("files");
    let (h_osu, h_osu2, h_audio) = (fake_hash(0xab), fake_hash(0xcd), fake_hash(0xef));
    put_store(&root, &h_osu, b"osu file format v14 one");
    put_store(&root, &h_osu2, b"osu file format v14 two");
    put_store(&root, &h_audio, b"audio bytes");
    let index = serde_json::json!({
        "schema": 1, "files_root": root, "set_count": 1, "difficulty_count": 2,
        "sets": [{
            "online_id": 5, "title": "Blue Zenith", "artist": "xi", "creator": "Asphyxia",
            "files": { "Audio.mp3": h_audio, "sub/Hit.wav": h_audio, "a.osu": h_osu, "b.osu": h_osu2 },
            "difficulties": [
                {"difficulty_name":"FOUR DIMENSIONS","md5":"m1","osu_sha256":h_osu,"audio_file":"Audio.mp3","background_file":"","length_ms":1000.0,"bpm":200.0,"star_rating":7.5},
                {"difficulty_name":"Easy","md5":"m2","osu_sha256":h_osu2,"audio_file":"Audio.mp3","background_file":"","length_ms":0,"bpm":200,"star_rating":null}
            ]
        }]
    });
    let index_path = tmp.path().join("index.json");
    std::fs::write(&index_path, index.to_string()).unwrap();
    let lib = Library::open(Some(&index_path), &tmp.path().join("no-songs-yet")).unwrap();

    assert_eq!(lib.sets().len(), 1);
    assert_eq!(lib.sets()[0].source, Source::Lazer);
    let hits = lib.search("ASPHYXIA four");
    assert_eq!(hits.len(), 1);
    assert_eq!(lib.read_osu(hits[0]).unwrap(), b"osu file format v14 one");
    assert_eq!(lib.search("blue zenith").len(), 2);
    assert_eq!(lib.search("blue nothing").len(), 0);
    let easy = lib.search("easy")[0];
    assert_eq!(lib.read_osu(easy).unwrap(), b"osu file format v14 two");

    let set = hits[0].set;
    assert_eq!(lib.read_file(set, "audio.MP3").unwrap(), b"audio bytes");
    assert_eq!(lib.read_file(set, "SUB\\hit.wav").unwrap(), b"audio bytes");
    assert!(matches!(lib.read_file(set, "nope.png"), Err(LibraryError::FileNotFound { .. })));

    // A file listed in the index but absent from the store is an Io error, not a panic.
    std::fs::remove_file(root.join("e").join("ef").join(&h_audio)).unwrap();
    assert!(matches!(lib.read_file(set, "Audio.mp3"), Err(LibraryError::Io { .. })));
}

fn write_osz(path: &Path, entries: &[(&str, Vec<u8>)]) {
    let f = std::fs::File::create(path).unwrap();
    let mut z = zip::ZipWriter::new(f);
    let opts = zip::write::SimpleFileOptions::default();
    for (name, data) in entries {
        z.start_file(*name, opts).unwrap();
        z.write_all(data).unwrap();
    }
    z.finish().unwrap();
}

#[test]
fn import_osz_lists_standard_only_and_guards_escape() {
    let tmp = tempfile::tempdir().unwrap();
    let songs = tmp.path().join("songs");
    let good = tmp.path().join("777 Some Artist - Fake Song.osz");
    write_osz(
        &good,
        &[
            ("std.osu", osu_text(0, "Hard").into_bytes()),
            ("taiko.osu", osu_text(1, "Oni").into_bytes()),
            ("song.mp3", b"mp3".to_vec()),
            ("sb\\bg.JPG", b"jpg".to_vec()),
        ],
    );
    let mut lib = Library::open(None, &songs).unwrap();
    let id = lib.import_osz(&good).unwrap();
    let set = &lib.sets()[id.0];
    assert_eq!(set.source, Source::Imported);
    assert_eq!((set.title.as_str(), set.artist.as_str(), set.creator.as_str()), ("Fake Song", "Some Artist", "Mapper"));
    assert_eq!(set.online_id, Some(777));
    assert_eq!(set.difficulties.len(), 1);
    let d = &set.difficulties[0];
    assert_eq!((d.name.as_str(), d.audio_file.as_str(), d.background_file.as_str()), ("Hard", "Song.MP3", "BG.jpg"));
    assert!((d.bpm - 120.0).abs() < 1e-9);
    assert_eq!(lib.read_file(id, "SONG.mp3").unwrap(), b"mp3");
    assert_eq!(lib.read_file(id, "sb/bg.jpg").unwrap(), b"jpg");
    let r = lib.search("hard fake")[0];
    assert!(lib.read_osu(r).unwrap().starts_with(b"osu file format v14"));

    // Re-importing keeps the id; reopening finds the set in the songs folder.
    assert_eq!(lib.import_osz(&good).unwrap(), id);
    assert_eq!(lib.sets().len(), 1);
    let again = Library::open(None, &songs).unwrap();
    assert_eq!(again.sets().len(), 1);
    assert_eq!(again.sets()[0].difficulties[0].name, "Hard");

    // Escaping entries: nothing is written, import fails.
    for bad in ["../evil.txt", "a/../../evil.txt", "/abs.txt", "C:/abs.txt", "..\\evil.txt"] {
        let osz = tmp.path().join("evil.osz");
        write_osz(&osz, &[("std.osu", osu_text(0, "X").into_bytes()), (bad, b"x".to_vec())]);
        let err = lib.import_osz(&osz).unwrap_err();
        assert!(matches!(err, LibraryError::UnsafeEntry(_)), "{bad}: {err}");
    }
    assert!(!tmp.path().join("evil.txt").exists());
    assert!(!songs.join("evil.txt").exists());
    assert!(!songs.join("evil").exists());
    assert_eq!(lib.sets().len(), 1);

    // A set with only non-standard difficulties is refused.
    let taiko = tmp.path().join("taiko.osz");
    write_osz(&taiko, &[("t.osu", osu_text(1, "Oni").into_bytes())]);
    assert!(matches!(lib.import_osz(&taiko), Err(LibraryError::NoStandardDifficulty(_))));
    assert!(!songs.join("taiko").exists());
}

#[test]
fn real_index() {
    let index = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../reference/library/index.json");
    if !index.exists() {
        eprintln!("SKIPPED real_index: {} is absent", index.display());
        return;
    }
    let raw: serde_json::Value = serde_json::from_slice(&std::fs::read(&index).unwrap()).unwrap();
    let want_sets = raw["set_count"].as_u64().unwrap() as usize;
    let want_diffs = raw["difficulty_count"].as_u64().unwrap() as usize;
    let tmp = tempfile::tempdir().unwrap();
    let lib = Library::open(Some(&index), tmp.path()).unwrap();
    assert_eq!(lib.sets().len(), want_sets);
    let all = lib.search("");
    assert_eq!(all.len(), want_diffs);
    assert_eq!(lib.sets().iter().map(|s| s.difficulties.len()).sum::<usize>(), want_diffs);

    let mut x: u64 = 0x2545F4914F6CDD1D; // fixed seed, xorshift64
    for _ in 0..20 {
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        let r = all[(x % all.len() as u64) as usize];
        let (set, d) = lib.difficulty(r).unwrap();
        let osu = lib.read_osu(r).unwrap_or_else(|e| panic!("{} [{}]: {e}", set.title, d.name));
        assert!(osu.starts_with(b"osu file format v") || osu.starts_with(b"\xef\xbb\xbfosu file format v"),
            "{} [{}] starts with {:?}", set.title, d.name, &osu[..20.min(osu.len())]);
        let audio = lib.read_file(r.set, &d.audio_file).unwrap_or_else(|e| panic!("{} [{}] audio {:?}: {e}", set.title, d.name, d.audio_file));
        assert!(!audio.is_empty());
    }
}

#[test]
fn collections_dates_and_old_index() {
    let tmp = tempfile::tempdir().unwrap();
    let diff = |name: &str, md5: &str, played: serde_json::Value| {
        let mut d = serde_json::json!({"difficulty_name":name,"md5":md5,"osu_sha256":fake_hash(1),"audio_file":"a.mp3","background_file":"","length_ms":1.0,"bpm":120,"star_rating":1.0});
        if !played.is_null() {
            d["last_played_ms"] = played;
        }
        d
    };
    let index = serde_json::json!({
        "schema": 1, "files_root": tmp.path(),
        "collections": [{"name":"Favs","md5s":["m1","m9"]},{"name":"Empty","md5s":[]}],
        "sets": [{
            "online_id": null, "title": "T", "artist": "A", "creator": "C", "date_added_ms": 1700000000123i64,
            "files": {}, "difficulties": [diff("x","m1",serde_json::json!(1710000000000i64)), diff("y","m2",serde_json::Value::Null)]
        }]
    });
    let p = tmp.path().join("index.json");
    std::fs::write(&p, index.to_string()).unwrap();
    let lib = Library::open(Some(&p), &tmp.path().join("songs")).unwrap();
    assert_eq!(lib.collections().len(), 2);
    assert_eq!(lib.collections()[0].name, "Favs");
    assert_eq!(lib.collections()[0].md5s, ["m1", "m9"]);
    let s = &lib.sets()[0];
    assert_eq!(s.date_added_ms, Some(1_700_000_000_123));
    assert_eq!(s.difficulties[0].last_played_ms, Some(1_710_000_000_000));
    assert_eq!(s.difficulties[1].last_played_ms, None);

    // An index written before these fields existed still loads.
    let old = serde_json::json!({"schema":1,"files_root":tmp.path(),"sets":[{"online_id":1,"title":"T","artist":"A","creator":"C","files":{},"difficulties":[diff("x","m1",serde_json::Value::Null)]}]});
    std::fs::write(&p, old.to_string()).unwrap();
    let lib = Library::open(Some(&p), &tmp.path().join("songs")).unwrap();
    assert!(lib.collections().is_empty());
    assert_eq!(lib.sets()[0].date_added_ms, None);
}
