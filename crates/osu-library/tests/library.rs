include!(concat!(env!("CARGO_MANIFEST_DIR"), "/../../tools/test-support/skip.rs"));

use osu_library::{IndexSource, Library, LibraryError, Source};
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
fn import_refuses_windows_invalid_entry_names_through_the_real_import() {
    let bad: Vec<String> = [
        ".. /evil.txt",
        ".. ./evil.txt",
        ".../evil.txt",
        "a/.../evil.txt",
        "../evil.txt",
        "a/../evil.txt",
        "/evil.txt",
        "C:/evil.txt",
        "..\\evil.txt",
        "CON.txt",
        "con",
        "a/NUL",
        "aux.json",
        "PRN.txt",
        "COM1.txt",
        "com9",
        "LPT1.dat",
        "lpt9.txt",
        "evil.txt.",
        "evil.txt ",
        "a/evil.txt.",
        "file:stream.txt",
        "bad<name>.txt",
        "bad|name.txt",
        "bad?name.txt",
        "bad*name.txt",
        "bad\"name.txt",
    ]
    .iter()
    .map(|s| s.to_string())
    .chain(std::iter::once(format!("{}.txt", "a".repeat(260))))
    .collect();
    for name in &bad {
        let tmp = tempfile::tempdir().unwrap();
        let songs = tmp.path().join("songs");
        let osz = tmp.path().join("evil.osz");
        write_osz(&osz, &[("std.osu", osu_text(0, "X").into_bytes()), (name.as_str(), b"x".to_vec())]);
        let mut lib = Library::open(None, &songs).unwrap();
        let err = lib.import_osz(&osz).unwrap_err();
        assert!(matches!(err, LibraryError::UnsafeEntry(_)), "{name:?}: {err}");
        assert!(!tmp.path().join("evil.txt").exists(), "{name:?}: wrote outside songs");
        assert!(!songs.join("evil.txt").exists(), "{name:?}");
        if songs.exists() {
            assert_eq!(std::fs::read_dir(&songs).unwrap().count(), 0, "{name:?}: nothing was unpacked");
        }
        assert!(lib.sets().is_empty(), "{name:?}");
    }
}

#[test]
#[cfg_attr(not(windows), ignore = "needs the user's lazer data folder (client.realm), which only exists on the Windows PC; without it the test's skipped! guard fails")]
fn real_index() {
    let index = manifest_dir().join("../../reference/library/index.json");
    if !index.exists() {
        skipped!("real_index: {} is absent", index.display());
        return;
    }
    let raw: serde_json::Value = serde_json::from_slice(&std::fs::read(&index).unwrap()).unwrap();
    // The stored root may name another OS's lazer folder (the fixture was written on Windows): its files are a
    // missing prerequisite here, exactly like the absent index above.
    let stored_root = raw["files_root"].as_str().unwrap_or_default().replace('\\', "/");
    if !Path::new(&stored_root).exists() {
        skipped!("real_index: {} is absent", stored_root);
        return;
    }
    let want_sets = raw["set_count"].as_u64().unwrap() as usize;
    let want_diffs = raw["difficulty_count"].as_u64().unwrap() as usize;
    let tmp = tempfile::tempdir().unwrap();
    let lib = Library::open_with_cache(Some(&index), tmp.path(), None).unwrap();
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
    assert!(s.title_unicode.is_empty() && s.artist_unicode.is_empty(), "an index without the unicode fields loads them empty");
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

// ---- binary cache of the parsed index ----

/// A fake index with every optional field both present and absent, non-ASCII text and a collection.
fn fake_index(root: &Path, sets: usize) -> serde_json::Value {
    let mut out = Vec::new();
    for n in 0..sets {
        let mut diffs = Vec::new();
        for d in 0..(n % 4 + 1) {
            let mut o = serde_json::json!({
                "difficulty_name": format!("Diff {n}/{d} \u{3042}"), "md5": format!("md5-{n}-{d}"), "osu_sha256": fake_hash((n % 200) as u8),
                "audio_file": "audio.mp3", "background_file": if d % 2 == 0 { "bg.jpg" } else { "" },
                "approach_rate": 4.5 + (n % 11) as f64 * 0.5, "circle_size": 3.25 + d as f64, "overall_difficulty": 8.0 - d as f64 * 0.5, "drain_rate": 6.5,
                "length_ms": 1000.5 + n as f64, "bpm": 140.25, "star_rating": if d == 0 { serde_json::Value::Null } else { serde_json::json!(d as f64 + 0.123456789012345) },
            });
            if n % 3 != 0 {
                o["last_played_ms"] = serde_json::json!(1_700_000_000_000i64 + n as i64);
            }
            if n % 2 == 0 {
                o["preview_time_ms"] = serde_json::json!(30_000 + n);
            }
            diffs.push(o);
        }
        let mut s = serde_json::json!({
            "online_id": if n % 5 == 0 { serde_json::Value::Null } else { serde_json::json!(1000 + n) },
            "title": format!("Title \u{30c6}{n}"), "artist": format!("Artist {n}"), "creator": "Mapper",
            "files": { "audio.mp3": fake_hash(1), "bg.jpg": fake_hash(2), format!("a{n}.osu"): fake_hash((n % 200) as u8) },
            "difficulties": diffs,
        });
        if n % 3 == 0 {
            s["title_unicode"] = serde_json::json!(format!("\u{984c}\u{540d}{n}"));
            s["artist_unicode"] = serde_json::json!(format!("\u{539f}\u{624b}{n}"));
        } else if n % 3 == 1 {
            // An original repeating the romanised text is no distinct original (stored empty).
            s["title_unicode"] = serde_json::json!(format!("Title \u{30c6}{n}"));
            s["artist_unicode"] = serde_json::json!(format!("Artist {n}"));
        }
        if n % 4 != 0 {
            s["date_added_ms"] = serde_json::json!(1_650_000_000_000i64 + n as i64);
        }
        if n % 3 != 1 {
            s["tags"] = serde_json::json!(format!("tag{n} \u{30bf}\u{30b0} vocaloid"));
            s["song_source"] = serde_json::json!(format!("Source {n}"));
            s["user_tags"] = serde_json::json!(["speed", format!("u{n}")]);
        }
        out.push(s);
    }
    serde_json::json!({
        "schema": 1, "files_root": root, "collections": [{"name":"Favs","md5s":["md5-1-0","md5-2-0"]},{"name":"Empty","md5s":[]}],
        "sets": out
    })
}

fn assert_same(a: &Library, b: &Library) {
    assert_eq!(a.sets(), b.sets());
    assert_eq!(a.collections(), b.collections());
    assert_eq!(a.search(""), b.search(""));
    assert_eq!(a.search("title \u{30c6}7"), b.search("title \u{30c6}7"));
}

#[test]
fn cache_round_trip_equals_the_json_load() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path().join("files");
    put_store(&root, &fake_hash(1), b"audio bytes");
    let index = tmp.path().join("index.json");
    std::fs::write(&index, fake_index(&root, 300).to_string()).unwrap();
    let (cache, songs) = (tmp.path().join("cache"), tmp.path().join("songs"));

    let plain = Library::open_with_cache(Some(&index), &songs, None).unwrap();
    assert_eq!(plain.index_source(), IndexSource::Json);
    assert!(!cache.exists(), "no cache folder without a cache dir");

    let first = Library::open_with_cache(Some(&index), &songs, Some(&cache)).unwrap();
    assert_eq!(first.index_source(), IndexSource::Json, "nothing cached yet");
    assert_eq!(std::fs::read_dir(&cache).unwrap().count(), 1, "one cache file, no leftovers");
    let second = Library::open_with_cache(Some(&index), &songs, Some(&cache)).unwrap();
    assert_eq!(second.index_source(), IndexSource::Cache);
    assert_same(&plain, &second);
    assert_same(&first, &second);
    // Files are read through the restored root and file lists.
    let some = second.search("")[0];
    assert_eq!(second.read_file(some.set, "AUDIO.mp3").unwrap(), b"audio bytes");
    // the metadata the search matches survives the cache (an older index has none: empty)
    assert_eq!(second.sets()[0].tags, "tag0 \u{30bf}\u{30b0} vocaloid");
    assert_eq!(second.sets()[0].song_source, "Source 0");
    assert_eq!(second.sets()[0].user_tags, ["speed", "u0"]);
    assert!(second.sets()[1].tags.is_empty() && second.sets()[1].user_tags.is_empty());
    assert_eq!(second.sets()[1].difficulties[0].preview_time_ms, None);
    assert_eq!(second.sets()[0].difficulties[0].preview_time_ms, Some(30_000));
    // The original-language fields: distinct ones survive JSON and cache, equal or absent ones are empty.
    assert_eq!((second.sets()[0].title_unicode.as_str(), second.sets()[0].artist_unicode.as_str()), ("\u{984c}\u{540d}0", "\u{539f}\u{624b}0"));
    assert!(second.sets()[1].title_unicode.is_empty() && second.sets()[1].artist_unicode.is_empty(), "an original equal to the romanised text is stored empty");
    assert!(second.sets()[2].title_unicode.is_empty() && second.sets()[2].artist_unicode.is_empty(), "a set without the fields is empty");
    assert_eq!(second.sets()[0].title, "Title \u{30c6}0", "the romanised title is unchanged");
    assert_eq!(second.search("\u{984c}\u{540d}0").len(), 1, "the original title searches");
    assert_eq!(second.search("\u{539f}\u{624b}0").len(), 1, "the original artist searches");
    assert_eq!(second.search("title \u{30c6}0").len(), 1, "the romanised search still works");
}

#[test]
fn cache_is_ignored_when_the_index_changes_or_the_file_is_damaged() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path().join("files");
    let index = tmp.path().join("index.json");
    std::fs::write(&index, fake_index(&root, 50).to_string()).unwrap();
    let (cache, songs) = (tmp.path().join("cache"), tmp.path().join("songs"));
    let open = || Library::open_with_cache(Some(&index), &songs, Some(&cache)).unwrap();
    assert_eq!(open().index_source(), IndexSource::Json);
    assert_eq!(open().index_source(), IndexSource::Cache);

    // The index changes size: JSON again, with the new content, and the cache is made again.
    std::fs::write(&index, fake_index(&root, 51).to_string()).unwrap();
    let l = open();
    assert_eq!((l.index_source(), l.sets().len()), (IndexSource::Json, 51));
    let l = open();
    assert_eq!((l.index_source(), l.sets().len()), (IndexSource::Cache, 51));

    // A damaged cache (truncated; one byte flipped in the middle; garbage) is never trusted.
    let file = std::fs::read_dir(&cache).unwrap().next().unwrap().unwrap().path();
    let good = std::fs::read(&file).unwrap();
    let variants: Vec<Vec<u8>> = vec![
        good[..good.len() / 2].to_vec(),
        { let mut v = good.clone(); let m = v.len() / 2; v[m] ^= 0x01; v },
        { let mut v = good.clone(); let n = v.len(); v[n - 1] ^= 0xff; v },
        b"not a cache".to_vec(),
        Vec::new(),
    ];
    for (i, bad) in variants.into_iter().enumerate() {
        std::fs::write(&file, bad).unwrap();
        let l = open();
        assert_eq!((l.index_source(), l.sets().len()), (IndexSource::Json, 51), "damage {i}");
        assert_eq!(open().index_source(), IndexSource::Cache, "rebuilt after damage {i}");
    }

    // A cache folder that cannot be made (a file is in the way) costs nothing but the speed-up.
    let blocked = tmp.path().join("blocked");
    std::fs::write(&blocked, b"file").unwrap();
    let l = Library::open_with_cache(Some(&index), &songs, Some(&blocked.join("sub"))).unwrap();
    assert_eq!((l.index_source(), l.sets().len()), (IndexSource::Json, 51));
}

#[test]
fn real_index_cache_equals_the_json_load() {
    let index = manifest_dir().join("../../reference/library/index.json");
    if !index.exists() {
        skipped!("real_index_cache_equals_the_json_load: {} is absent", index.display());
        return;
    }
    let tmp = tempfile::tempdir().unwrap();
    let cache = tmp.path().join("cache");
    let songs = tmp.path().join("songs");
    let plain = Library::open_with_cache(Some(&index), &songs, None).unwrap();
    let built = Library::open_with_cache(Some(&index), &songs, Some(&cache)).unwrap();
    let cached = Library::open_with_cache(Some(&index), &songs, Some(&cache)).unwrap();
    assert_eq!(built.index_source(), IndexSource::Json);
    assert_eq!(cached.index_source(), IndexSource::Cache);
    assert_same(&plain, &cached);
    assert_same(&built, &cached);
    assert!(cached.sets().len() > 100, "the real library has sets");
}

#[test]
fn imported_sets_carry_their_tags_and_source() {
    let tmp = tempfile::tempdir().unwrap();
    let songs = tmp.path().join("songs");
    let mut lib = Library::open(None, &songs).unwrap();
    let osu = "osu file format v14\n\n[General]\nAudioFilename: a.mp3\nMode: 0\n\n[Metadata]\nTitle:T\nArtist:A\nCreator:C\nVersion:V\nSource:Some Game: Part 2\nTags:alpha beta  gamma\n\n[HitObjects]\n256,192,1000,1,0\n";
    let osz = tmp.path().join("t.osz");
    write_osz(&osz, &[("m.osu", osu.as_bytes().to_vec())]);
    let id = lib.import_osz(&osz).unwrap();
    assert_eq!(lib.sets()[id.0].tags, "alpha beta  gamma");
    assert_eq!(lib.sets()[id.0].song_source, "Some Game: Part 2");
}

#[test]
fn imported_sets_carry_their_preview_point() {
    let tmp = tempfile::tempdir().unwrap();
    let songs = tmp.path().join("songs");
    let mut lib = Library::open(None, &songs).unwrap();
    let with = |version: u32, extra: &str| {
        format!("osu file format v{version}\n\n[General]\nAudioFilename: a.mp3\nMode: 0\n{extra}\n[Metadata]\nTitle:T\nArtist:A\nCreator:C\nVersion:V\n\n[HitObjects]\n256,192,1000,1,0\n")
    };
    for (name, version, extra, want) in [
        ("new.osz", 14, "PreviewTime: 12345\n", Some(12345)),
        ("old.osz", 4, "PreviewTime: 12345\n", Some(12369)), // lazer moves format < 5 by 24 ms
        ("none.osz", 14, "PreviewTime: -1\n", None),
        ("absent.osz", 14, "", None),
    ] {
        let osz = tmp.path().join(name);
        write_osz(&osz, &[("m.osu", with(version, extra).into_bytes())]);
        let id = lib.import_osz(&osz).unwrap();
        assert_eq!(lib.sets()[id.0].difficulties[0].preview_time_ms, want, "{name}");
    }
}

#[test]
fn imported_osu_unicode_fields_list_search_and_empty_when_absent_or_equal() {
    let tmp = tempfile::tempdir().unwrap();
    let songs = tmp.path().join("songs");
    let mut lib = Library::open(None, &songs).unwrap();
    let with_unicode = "osu file format v14\n\n[General]\nAudioFilename: a.mp3\nMode: 0\n\n[Metadata]\nTitle:RomajiTitleXYZ\nTitleUnicode:\u{539f}\u{984c}XYZ\nArtist:RomajiArtistXYZ\nArtistUnicode:\u{539f}\u{624b}XYZ\nCreator:C\nVersion:V\n\n[HitObjects]\n256,192,1000,1,0\n";
    let osz = tmp.path().join("unicode.osz");
    write_osz(&osz, &[("m.osu", with_unicode.as_bytes().to_vec())]);
    let id = lib.import_osz(&osz).unwrap();
    let set = &lib.sets()[id.0];
    assert_eq!((set.title.as_str(), set.artist.as_str()), ("RomajiTitleXYZ", "RomajiArtistXYZ"), "the romanised fields are unchanged");
    assert_eq!((set.title_unicode.as_str(), set.artist_unicode.as_str()), ("\u{539f}\u{984c}XYZ", "\u{539f}\u{624b}XYZ"));
    assert_eq!(lib.search("\u{539f}\u{984c}xyz").len(), 1, "the original title searches");
    assert_eq!(lib.search("\u{539f}\u{624b}xyz").len(), 1, "the original artist searches");
    assert_eq!(lib.search("romajititlexyz").len(), 1, "the romanised search still works");

    // No such lines in the .osu: empty, and the romanised search is unaffected.
    let plain = with_unicode.replace("TitleUnicode:\u{539f}\u{984c}XYZ\n", "").replace("ArtistUnicode:\u{539f}\u{624b}XYZ\n", "");
    let osz = tmp.path().join("plain.osz");
    write_osz(&osz, &[("m.osu", plain.as_bytes().to_vec())]);
    let id = lib.import_osz(&osz).unwrap();
    assert!(lib.sets()[id.0].title_unicode.is_empty() && lib.sets()[id.0].artist_unicode.is_empty());

    // Unicode lines repeating the romanised text: no distinct original, so empty too.
    let equal = with_unicode.replace("TitleUnicode:\u{539f}\u{984c}XYZ", "TitleUnicode:RomajiTitleXYZ").replace("ArtistUnicode:\u{539f}\u{624b}XYZ", "ArtistUnicode:RomajiArtistXYZ");
    let osz = tmp.path().join("equal.osz");
    write_osz(&osz, &[("m.osu", equal.as_bytes().to_vec())]);
    let id = lib.import_osz(&osz).unwrap();
    assert!(lib.sets()[id.0].title_unicode.is_empty() && lib.sets()[id.0].artist_unicode.is_empty());
}

#[test]
fn a_relative_files_root_is_relative_to_the_index_folder() {
    // A portable pack: `pack/library/index.json` with `"files_root": "files"` reads from `pack/library/files`.
    let tmp = tempfile::tempdir().unwrap();
    let lib_dir = tmp.path().join("library");
    let h = fake_hash(0x12);
    put_store(&lib_dir.join("files"), &h, b"osu file format v14 packed");
    let index = serde_json::json!({
        "schema": 1, "files_root": "files",
        "sets": [{"online_id": 1, "title": "T", "artist": "A", "creator": "C", "files": {"a.osu": h},
            "difficulties": [{"difficulty_name":"N","md5":"m","osu_sha256":h,"audio_file":"x.mp3","background_file":"","length_ms":0,"bpm":0,"star_rating":null}]}]
    });
    let index_path = lib_dir.join("index.json");
    std::fs::write(&index_path, index.to_string()).unwrap();
    let lib = Library::open(Some(&index_path), &tmp.path().join("songs")).unwrap();
    let hit = lib.search("T")[0];
    assert_eq!(lib.read_osu(hit).unwrap(), b"osu file format v14 packed");
}

#[test]
fn import_same_file_name_different_set_keeps_both() {
    let tmp = tempfile::tempdir().unwrap();
    let songs = tmp.path().join("songs");
    let (a, b) = (tmp.path().join("a"), tmp.path().join("b"));
    std::fs::create_dir_all(&a).unwrap();
    std::fs::create_dir_all(&b).unwrap();
    let (osz_a, osz_b) = (a.join("same.osz"), b.join("same.osz"));
    write_osz(&osz_a, &[("x.osu", osu_text(0, "First").into_bytes()), ("song.mp3", b"A".to_vec())]);
    write_osz(&osz_b, &[("y.osu", osu_text(0, "Second").into_bytes()), ("song.mp3", b"B".to_vec())]);
    let mut lib = Library::open(None, &songs).unwrap();
    let ia = lib.import_osz(&osz_a).unwrap();
    let ib = lib.import_osz(&osz_b).unwrap();
    assert_ne!(ia, ib);
    assert_eq!(lib.sets().len(), 2);
    assert_eq!(lib.read_file(ia, "song.mp3").unwrap(), b"A");
    assert_eq!(lib.read_file(ib, "song.mp3").unwrap(), b"B");
    assert_eq!(lib.sets()[ia.0].difficulties[0].name, "First");
    assert_eq!(Library::open(None, &songs).unwrap().sets().len(), 2);
    // Importing the first again is the same set.
    assert_eq!(lib.import_osz(&osz_a).unwrap(), ia);
    assert_eq!(lib.sets().len(), 2);
}

#[test]
fn renamed_byte_identical_osz_reuses_its_set_while_a_differing_renamed_archive_gets_its_own() {
    let tmp = tempfile::tempdir().unwrap();
    let (songs, cache, downloads) = (tmp.path().join("songs"), tmp.path().join("cache"), tmp.path().join("downloads"));
    std::fs::create_dir_all(&downloads).unwrap();
    let original = downloads.join("Original Name.osz");
    let osu = osu_text(0, "Hard").replace("[General]\n", "[General]\nPreviewTime: 12345\n");
    write_osz(&original, &[("std.osu", osu.as_bytes().to_vec()), ("song.mp3", b"audio-v1".to_vec()), ("bg.jpg", b"bg-v1".to_vec())]);
    let folder_count = || std::fs::read_dir(&songs).unwrap().filter(|e| e.as_ref().is_ok_and(|e| e.file_type().is_ok_and(|t| t.is_dir()))).count();

    let mut lib = Library::open_with_cache(None, &songs, Some(&cache)).unwrap();
    let id = lib.import_osz(&original).unwrap();
    assert_eq!((lib.sets().len(), folder_count()), (1, 1));
    assert_eq!(lib.sets()[id.0].difficulties[0].preview_time_ms, Some(12345));

    // The same archive bytes under another name is the same set, not a second folder.
    let renamed = downloads.join("Renamed Copy.osz");
    std::fs::copy(&original, &renamed).unwrap();
    assert_eq!(lib.import_osz(&renamed).unwrap(), id);
    assert_eq!((lib.sets().len(), folder_count()), (1, 1));
    assert!(!songs.join("Renamed Copy").exists());

    // A renamed archive with different media (same file names and lengths, one byte apart)
    // gets its own folder and never replaces the existing set.
    let differing = downloads.join("Differing Name.osz");
    write_osz(&differing, &[("std.osu", osu.as_bytes().to_vec()), ("song.mp3", b"audio-v2".to_vec()), ("bg.jpg", b"bg-v1".to_vec())]);
    let other = lib.import_osz(&differing).unwrap();
    assert_ne!(other, id);
    assert_eq!((lib.sets().len(), folder_count()), (2, 2));
    assert_eq!(lib.read_file(id, "song.mp3").unwrap(), b"audio-v1");
    assert_eq!(lib.read_file(other, "song.mp3").unwrap(), b"audio-v2");
    assert_eq!(std::fs::read(songs.join("Original Name/song.mp3")).unwrap(), b"audio-v1");
    assert_eq!(std::fs::read(songs.join("Differing Name/song.mp3")).unwrap(), b"audio-v2");

    // A refresh through the imported-songs cache keeps both sets and their preview points;
    // another renamed copy of the original archive still reuses the original set.
    let refreshed = Library::open_with_cache(None, &songs, Some(&cache)).unwrap();
    assert_eq!(refreshed.sets().len(), 2);
    assert!(refreshed.sets().iter().all(|s| s.difficulties[0].preview_time_ms == Some(12345)));
    let cached = Library::open_with_cache(None, &songs, Some(&cache)).unwrap();
    assert_eq!(cached.sets(), refreshed.sets());
    let second_copy = downloads.join("Another Name.osz");
    std::fs::copy(&original, &second_copy).unwrap();
    assert_eq!(lib.import_osz(&second_copy).unwrap(), id);
    assert_eq!((lib.sets().len(), folder_count()), (2, 2));
    assert!(!songs.join("Another Name").exists());

    // Editing the .osu's preview point and refreshing surfaces the new point, not the cached one.
    let changed = osu.replacen("PreviewTime: 12345", "PreviewTime: 543210", 1);
    std::fs::write(songs.join("Original Name/std.osu"), changed).unwrap();
    let edited = Library::open_with_cache(None, &songs, Some(&cache)).unwrap();
    let points: Vec<_> = edited.sets().iter().map(|s| s.difficulties[0].preview_time_ms).collect();
    assert_eq!(points, vec![Some(12345), Some(543210)]);
    let edited_cached = Library::open_with_cache(None, &songs, Some(&cache)).unwrap();
    assert_eq!(edited_cached.sets(), edited.sets());
}

#[test]
fn identical_osu_with_changed_media_imports_as_a_new_set() {
    // Regression: de-dup used to compare only the .osu files, so a re-import whose audio,
    // background, hit sounds or another file changed was silently dropped and the old
    // media kept. Only an exactly identical extracted tree may reuse the existing folder.
    fn entries<'a>(osu: &'a [u8], audio: &'a [u8], bg: &'a [u8], hit: Option<&'a [u8]>, extra: Option<(&'a str, &'a [u8])>) -> Vec<(&'a str, Vec<u8>)> {
        let mut v = vec![("std.osu", osu.to_vec()), ("song.mp3", audio.to_vec()), ("bg.jpg", bg.to_vec())];
        if let Some(hit) = hit {
            v.push(("hit.wav", hit.to_vec()));
        }
        if let Some((name, data)) = extra {
            v.push((name, data.to_vec()));
        }
        v
    }

    let tmp = tempfile::tempdir().unwrap();
    let songs = tmp.path().join("songs");
    let osu = osu_text(0, "Hard").into_bytes();
    // Longer than one compare chunk, with only the last byte changed in the variant: a
    // length or prefix-only check would miss it.
    let audio: Vec<u8> = (0..200_000u32).map(|i| (i % 251) as u8).collect();
    let mut audio2 = audio.clone();
    *audio2.last_mut().unwrap() ^= 0xff;
    let write_variant = |sub: &str, v: &[(&str, Vec<u8>)]| {
        let d = tmp.path().join(sub);
        std::fs::create_dir_all(&d).unwrap();
        let osz = d.join("same.osz"); // same stem: every variant targets the same folder name
        write_osz(&osz, v);
        osz
    };
    let folder_count = || std::fs::read_dir(&songs).unwrap().filter(|e| e.as_ref().is_ok_and(|e| e.file_type().is_ok_and(|t| t.is_dir()))).count();

    let mut lib = Library::open(None, &songs).unwrap();
    let v1 = write_variant("v1", &entries(&osu, &audio, b"bg-v1", Some(b"hit-v1"), None));
    let id1 = lib.import_osz(&v1).unwrap();

    // Exact duplicates keep the id and add no folder: the same .osz again, and a copy of
    // it under another path with the same file name.
    assert_eq!(lib.import_osz(&v1).unwrap(), id1);
    let v1_copy = write_variant("v1copy", &entries(&osu, &audio, b"bg-v1", Some(b"hit-v1"), None));
    assert_eq!(lib.import_osz(&v1_copy).unwrap(), id1);
    assert_eq!((lib.sets().len(), folder_count()), (1, 1));

    // Identical .osu, one media change each: every one is a new set in a new folder, and
    // the first folder's files are left byte-for-byte alone.
    let variants = vec![
        ("audio", entries(&osu, &audio2, b"bg-v1", Some(b"hit-v1"), None)),
        ("background", entries(&osu, &audio, b"bg-v2", Some(b"hit-v1"), None)),
        ("hitsound", entries(&osu, &audio, b"bg-v1", Some(b"hit-v2"), None)),
        ("missing file", entries(&osu, &audio, b"bg-v1", None, None)),
        ("extra file", entries(&osu, &audio, b"bg-v1", Some(b"hit-v1"), Some(("extra.txt", b"extra".as_slice())))),
        ("extra directory file", entries(&osu, &audio, b"bg-v1", Some(b"hit-v1"), Some(("sb/layer.txt", b"layer".as_slice())))),
    ];
    let mut variant_oszs = Vec::new();
    let mut variant_ids = vec![id1];
    for (label, v) in &variants {
        let osz = write_variant(&format!("v-{label}"), v);
        let id = lib.import_osz(&osz).unwrap();
        assert!(!variant_ids.contains(&id), "{label}: must not reuse an existing set");
        match *label {
            "audio" => assert_eq!(lib.read_file(id, "song.mp3").unwrap(), audio2),
            "background" => assert_eq!(lib.read_file(id, "bg.jpg").unwrap(), b"bg-v2"),
            "hitsound" => assert_eq!(lib.read_file(id, "hit.wav").unwrap(), b"hit-v2"),
            "missing file" => assert!(matches!(lib.read_file(id, "hit.wav"), Err(LibraryError::FileNotFound { .. }))),
            "extra file" => assert_eq!(lib.read_file(id, "extra.txt").unwrap(), b"extra"),
            "extra directory file" => assert_eq!(lib.read_file(id, "sb/layer.txt").unwrap(), b"layer"),
            _ => unreachable!(),
        }
        variant_oszs.push(osz);
        variant_ids.push(id);
    }
    assert_eq!(lib.sets().len(), 1 + variants.len());
    assert_eq!(folder_count(), 1 + variants.len());
    assert_eq!(std::fs::read(songs.join("same/song.mp3")).unwrap(), audio, "the existing folder is unchanged");
    assert_eq!(std::fs::read(songs.join("same/bg.jpg")).unwrap(), b"bg-v1");
    assert_eq!(lib.read_file(id1, "song.mp3").unwrap(), audio);

    let reopened = Library::open(None, &songs).unwrap();
    let chosen = osu_library::DifficultyRef { set: variant_ids[1], index: 0 };
    let restored = reopened.restore_difficulty(&lib, chosen).unwrap();
    assert_eq!(reopened.read_file(restored.set, "song.mp3").unwrap(), audio2);

    // Re-importing a variant exactly is a duplicate again: same id, no new folder.
    assert_eq!(lib.import_osz(&v1).unwrap(), id1);
    assert_eq!(lib.import_osz(&variant_oszs[0]).unwrap(), variant_ids[1]);
    assert_eq!((lib.sets().len(), folder_count()), (1 + variants.len(), 1 + variants.len()));
}

#[cfg(any(windows, unix))]
#[test]
fn a_linked_media_file_is_not_an_exact_duplicate() {
    let dir = tempfile::tempdir().unwrap();
    let songs = dir.path().join("songs");
    let osz = dir.path().join("test.osz");
    write_osz(&osz, &[("std.osu", osu_text(0, "Hard").into_bytes()), ("song.mp3", b"same bytes".to_vec())]);
    let mut lib = Library::open(None, &songs).unwrap();
    let original = lib.import_osz(&osz).unwrap();
    let media = songs.join("test/song.mp3");
    let outside = dir.path().join("outside.mp3");
    std::fs::rename(&media, &outside).unwrap();
    #[cfg(windows)]
    let link = std::os::windows::fs::symlink_file(&outside, &media);
    #[cfg(unix)]
    let link = std::os::unix::fs::symlink(&outside, &media);
    if let Err(error) = link {
        #[cfg(windows)]
        if error.raw_os_error() == Some(1314) {
            eprintln!("Symlink test requires Windows Developer Mode or the symlink privilege");
            return;
        }
        panic!("could not create test symlink: {error}");
    }
    let imported = lib.import_osz(&osz).unwrap();
    assert_ne!(imported, original);
    assert_eq!(lib.read_file(imported, "song.mp3").unwrap(), b"same bytes");
    assert!(std::fs::symlink_metadata(media).unwrap().file_type().is_symlink());
}

#[test]
fn imported_difficulty_has_length() {
    let tmp = tempfile::tempdir().unwrap();
    let osz = tmp.path().join("len.osz");
    let text = osu_text(0, "L").replace("256,192,1000,1,0
", "256,192,1000,1,0
256,192,4000,1,0
");
    write_osz(&osz, &[("l.osu", text.into_bytes())]);
    let mut lib = Library::open(None, &tmp.path().join("songs")).unwrap();
    let id = lib.import_osz(&osz).unwrap();
    assert_eq!(lib.sets()[id.0].difficulties[0].length_ms, 3000.0);
}

#[test]
fn the_index_carries_ar_cs_od_hp_through_the_json_and_the_cache() {
    let tmp = tempfile::tempdir().unwrap();
    let index = tmp.path().join("index.json");
    std::fs::write(&index, serde_json::to_vec(&fake_index(tmp.path(), 30)).unwrap()).unwrap();
    let cache = tmp.path().join("cache");
    let from_json = Library::open_with_cache(Some(&index), &tmp.path().join("songs"), Some(&cache)).unwrap();
    let from_cache = Library::open_with_cache(Some(&index), &tmp.path().join("songs"), Some(&cache)).unwrap();
    assert_eq!(from_json.index_source(), IndexSource::Json);
    assert_eq!(from_cache.index_source(), IndexSource::Cache);
    for lib in [&from_json, &from_cache] {
        let d = &lib.sets()[7].difficulties[1];
        assert_eq!((d.approach_rate, d.circle_size, d.overall_difficulty, d.drain_rate), (4.5 + 7.0 * 0.5, 4.25, 7.5, 6.5));
    }
}

#[test]
fn imported_difficulty_has_the_settings_of_its_header() {
    let tmp = tempfile::tempdir().unwrap();
    let osz = tmp.path().join("ar.osz");
    let text = osu_text(0, "AR").replace("[Events]", "[Difficulty]\nHPDrainRate:3\nCircleSize:4.5\nOverallDifficulty:8\nApproachRate:9.7\nSliderMultiplier:1.4\n\n[Events]");
    write_osz(&osz, &[("ar.osu", text.into_bytes())]);
    let mut lib = Library::open(None, &tmp.path().join("songs")).unwrap();
    let id = lib.import_osz(&osz).unwrap();
    let d = &lib.sets()[id.0].difficulties[0];
    assert_eq!((d.approach_rate, d.circle_size, d.overall_difficulty, d.drain_rate), (9.7, 4.5, 8.0, 3.0));
}

#[test]
#[cfg_attr(not(windows), ignore = "needs the user's lazer data folder (client.realm), which only exists on the Windows PC; without it the test's skipped! guard fails")]
fn open_lazer_data_reads_the_real_database() {
    let Some(data) = osu_library::find_lazer_data_dir() else {
        skipped!("no lazer data folder on this PC");
        return;
    };
    let tmp = tempfile::tempdir().unwrap();
    let lib = Library::open_lazer_data(&data, &tmp.path().join("songs"), None, None).expect("open_lazer_data");
    assert_eq!(lib.index_source(), IndexSource::Realm);
    assert!(!lib.sets().is_empty());
    // The first difficulty's .osu file is found in lazer's file store (read only).
    let first = lib.search("").into_iter().next().expect("a difficulty");
    let bytes = lib.read_osu(first).expect("the .osu file");
    assert!(bytes.windows(15).take(8).any(|w| w == b"osu file format"), "not an .osu file");
}

/// The realm is parsed once and then read from the binary cache in osu-rs's own cache folder (never next
/// to the realm); a changed modified time rebuilds the cache, and every source gives the same library.
#[test]
#[cfg_attr(not(windows), ignore = "needs the user's lazer data folder (client.realm), which only exists on the Windows PC; without it the test's skipped! guard fails")]
fn realm_cache_rebuilds_when_the_realm_changes() {
    let Some(data) = osu_library::find_lazer_data_dir() else {
        skipped!("no lazer data folder on this PC");
        return;
    };
    let tmp = tempfile::tempdir().unwrap();
    // A copy of the database in a temp folder, so the test can rewrite it (the real one is read-only).
    let copy = tmp.path().join("lazer");
    std::fs::create_dir_all(&copy).unwrap();
    let realm = copy.join("client.realm");
    std::fs::copy(data.join("client.realm"), &realm).expect("copy the real client.realm");
    // Library::open_from only caches files of at least 256 KiB. A new lazer
    // library can be smaller. Pad only this disposable copy, leaving its
    // Realm header, tables and logical data unchanged.
    let cache_min = 256 * 1024;
    if std::fs::metadata(&realm).unwrap().len() < cache_min {
        std::fs::File::options().write(true).open(&realm).unwrap().set_len(cache_min).unwrap();
    }
    let (cache, songs) = (tmp.path().join("cache"), tmp.path().join("songs"));
    let open = |cache: Option<&Path>| Library::open_lazer_data(&copy, &songs, cache, None).expect("open_lazer_data on the copy");

    let fresh = open(None);
    assert_eq!(fresh.index_source(), IndexSource::Realm);
    assert!(!fresh.sets().is_empty());

    let first = open(Some(&cache));
    assert_eq!(first.index_source(), IndexSource::Realm, "nothing cached yet");
    assert_same(&fresh, &first);
    assert_eq!(std::fs::read_dir(&copy).unwrap().count(), 1, "the cache is never written next to the realm");

    let cached = open(Some(&cache));
    assert_eq!(cached.index_source(), IndexSource::Cache);
    assert_same(&fresh, &cached);

    // The realm changes its modified time (same bytes): the cache is rebuilt, not trusted.
    let before = std::fs::metadata(&realm).unwrap().modified().unwrap();
    let older = before - std::time::Duration::from_secs(2);
    std::fs::File::options().write(true).open(&realm).unwrap().set_modified(older).unwrap();
    assert_ne!(std::fs::metadata(&realm).unwrap().modified().unwrap(), before, "setting the time must move the modified time");
    let rebuilt = open(Some(&cache));
    assert_eq!(rebuilt.index_source(), IndexSource::Realm, "a changed realm is re-parsed");
    assert_same(&fresh, &rebuilt);
    let again = open(Some(&cache));
    assert_eq!(again.index_source(), IndexSource::Cache, "the rebuilt cache is used next time");
    assert_same(&fresh, &again);
}

#[test]
fn library_open_sweeps_dead_import_folders_and_keeps_real_sets() {
    let tmp = tempfile::tempdir().unwrap();
    let songs = tmp.path().join("songs");
    // A real imported set beside the leftovers.
    let real = songs.join("Real Set");
    std::fs::create_dir_all(&real).unwrap();
    std::fs::write(real.join("a.osu"), osu_text(0, "Hard")).unwrap();
    std::fs::write(real.join("Song.MP3"), b"mp3").unwrap();
    // Left by a process that is not running (999999), by this process (kept), and malformed names (kept).
    for name in [".import-999999-x", &format!(".import-{}-mine", std::process::id()), ".import-abc-x", ".import--x"] {
        let d = songs.join(name);
        std::fs::create_dir_all(&d).unwrap();
        std::fs::write(d.join("song.mp3"), b"partial").unwrap();
    }
    std::fs::write(songs.join(".import-999998-a-file"), b"not a folder").unwrap();

    // On platforms without a process-liveness check only an hour-old import may be swept.
    #[cfg(not(any(windows, target_os = "linux")))]
    {
        let fresh = songs.join(".import-999997-recent");
        std::fs::create_dir(&fresh).unwrap();
        let old = std::time::SystemTime::now() - std::time::Duration::from_secs(7200);
        std::fs::File::open(songs.join(".import-999999-x")).unwrap().set_modified(old).unwrap();
    }

    let lib = Library::open(None, &songs).unwrap();

    #[cfg(not(any(windows, target_os = "linux")))]
    assert!(songs.join(".import-999997-recent").exists(), "a recent import could still be running");
    assert!(!songs.join(".import-999999-x").exists(), "the dead import folder is swept at open");
    assert!(songs.join(format!(".import-{}-mine", std::process::id())).exists(), "this process's own folder stays");
    assert!(songs.join(".import-abc-x").exists() && songs.join(".import--x").exists(), "malformed names stay");
    assert!(songs.join(".import-999998-a-file").is_file(), "a file with that name stays");
    assert_eq!(lib.sets().len(), 1, "only the real set is listed");
    assert_eq!(lib.sets()[0].title, "Fake Song");
    assert_eq!(std::fs::read(real.join("Song.MP3")).unwrap(), b"mp3", "the real set is untouched");
}

fn manifest_dir() -> std::path::PathBuf {
    std::env::var_os("CARGO_MANIFEST_DIR").map_or_else(|| std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")), std::path::PathBuf::from)
}

#[test]
fn a_library_refresh_keeps_the_intro_track_when_its_slot_changes() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    let mut intro = Vec::new();
    for name in ["circles", "triangles"] {
        let osz = root.join(format!("{name}.osz"));
        write_osz(&osz, &[("map.osu", osu_text(0, name).into_bytes()), ("Song.MP3", name.as_bytes().to_vec())]);
        intro.push(osz);
    }
    let old = Library::open(None, &root.join("songs")).unwrap();
    let queued = old.themed_from_osz("circles", &intro[0], &root.join("cache")).unwrap();
    let fresh = Library::open(None, &root.join("songs")).unwrap();
    let other = fresh.themed_from_osz("triangles", &intro[1], &root.join("cache")).unwrap();
    assert_eq!(queued, other, "the old slot now belongs to a different song");
    std::fs::remove_file(&intro[0]).unwrap();
    let current = fresh.restore_difficulty(&old, queued).unwrap();
    assert_ne!(current, other);
    assert_eq!(fresh.read_file(current.set, "Song.MP3").unwrap(), b"circles");
    assert_eq!(fresh.read_file(other.set, "Song.MP3").unwrap(), b"triangles");
    assert_eq!(fresh.restore_difficulty(&old, queued), Some(current));
    assert!(fresh.sets().is_empty(), "neither intro belongs on the song carousel");
}
