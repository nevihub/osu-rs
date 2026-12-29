use super::*;

fn diff(name: &str) -> Difficulty {
    Difficulty {
        name: name.into(),
        audio_file: "audio.mp3".into(),
        background_file: "".into(),
        length_ms: 1234.5,
        bpm: 180.0,
        star_rating: Some(6.25),
        md5: Some("0123456789abcdef0123456789abcdef".into()),
        last_played_ms: Some(-1),
        preview_time_ms: None,
        approach_rate: 9.0,
        circle_size: 4.5,
        overall_difficulty: 8.0,
        drain_rate: 6.0,
        rare: None,
    }
}

fn set(title: &str) -> BeatmapSet {
    let info = SongSet {
        title: title.into(),
        title_unicode: format!("{title}\u{8a9e}").into(),
        artist: "Artist".into(),
        artist_unicode: "\u{6b4c}\u{624b}".into(),
        creator: "Creator".into(),
        online_id: Some(42),
        date_added_ms: Some(1_700_000_000_000),
        tags: "alpha beta".into(),
        song_source: "Some Game".into(),
        user_tags: vec!["speed".to_string()],
        difficulties: vec![diff("Hard"), diff("Insane")].into(),
    };
    BeatmapSet {
        info: info.into(),
        source: Source::Lazer,
        osu_files: ["hash-a", "a difficulty's file: \u{8a9e}"].iter().collect(),
        files: SetFiles::Lazer(LazerFiles::from_blob("a.osu\0hash-a\0audio.mp3\0hash-b\0")),
    }
}

fn loaded(title: &str) -> Loaded {
    Loaded {
        root: PathBuf::from("/lazer/files"),
        sets: vec![set(title)],
        collections: vec![Collection { id: "c1".to_string(), name: "Favs".to_string(), md5s: vec!["m1".to_string()] }],
        themed: vec![ThemedSet { hash: "welcome-hash".to_string(), set: set("Welcome") }],
    }
}

/// A write under the realm's stamp reads back as exactly the fresh `Loaded`; any stamp change is a miss.
#[test]
fn realm_cache_round_trip_and_stamp_change() {
    let tmp = tempfile::tempdir().unwrap();
    let realm = tmp.path().join("client.realm");
    std::fs::write(&realm, b"realm bytes v1").unwrap();
    let stamp = Stamp::of(&realm).unwrap();
    let dir = tmp.path().join("cache");

    let fresh = loaded("Song v1");
    assert!(write(&dir, &realm, stamp, &fresh));

    let cached = read(&dir, &realm, stamp).expect("the cache written above");
    assert_eq!(cached, fresh, "the themed sets survive the cache");
    assert_eq!(cached.sets[0].title_unicode, "Song v1\u{8a9e}", "a distinct original title survives the cache");
    assert_eq!(cached.sets[0].artist_unicode, "\u{6b4c}\u{624b}");
    assert_eq!(cached.themed[0].set.title_unicode, "Welcome\u{8a9e}", "and so does a themed set's");

    assert!(read(&dir, &realm, Stamp { len: stamp.len + 1, ..stamp }).is_none());
    assert!(read(&dir, &realm, Stamp { secs: stamp.secs + 1, ..stamp }).is_none());
    assert!(read(&dir, &realm, Stamp { nanos: stamp.nanos + 1, ..stamp }).is_none());
    let mut head = stamp.head;
    head[0] ^= 1;
    assert!(read(&dir, &realm, Stamp { head, ..stamp }).is_none());

    std::fs::write(&realm, b"realm bytes v2, longer").unwrap();
    let stamp2 = Stamp::of(&realm).unwrap();
    assert_ne!(stamp2, stamp);
    let fresh2 = loaded("Song v2");
    assert!(write(&dir, &realm, stamp2, &fresh2));
    let cached2 = read(&dir, &realm, stamp2).expect("the rebuilt cache");
    assert_eq!(cached2, fresh2);
}

/// An md5 is stored as its text (length, then bytes), as before it was kept as 16 bytes, and every text comes back as it was.
#[test]
fn md5s_keep_the_cache_format() {
    let lower = "0123456789abcdef0123456789abcdef";
    for md5 in [Some(lower), Some("0123456789ABCDEF0123456789ABCDEF"), Some("md5-a"), Some(""), None] {
        let d = Difficulty { md5: md5.map(Into::into), ..diff("Hard") };
        let mut o = Out(Vec::new());
        let set = SongSet { difficulties: vec![d.clone()].into(), ..Default::default() };
        encode_diffs(&mut o, &set, &["hash-a"].iter().collect(), true);
        let mut before = Out(Vec::new());
        before.u32(1);
        before.strs(&["Hard", "audio.mp3", ""]);
        [1234.5, 180.0].into_iter().for_each(|v| before.f64(v));
        before.opt(Some(6.25), Out::f64);
        before.opt(md5, Out::str);
        before.opt(Some(-1), Out::i64);
        before.opt(None, Out::i64);
        [9.0, 4.5, 8.0, 6.0].into_iter().for_each(|v| before.f32(v));
        before.str("hash-a");
        assert_eq!(o.0, before.0, "{md5:?}");
        let (rows, files) = decode_diffs(&mut In::new(&o.0), true).unwrap();
        assert_eq!(*rows, [d]);
        assert_eq!(files, ["hash-a"]);
    }
}

/// Texts that repeat are one text after a read, and the cache made of what was read is the same file byte for byte.
#[test]
fn repeated_texts_are_shared_and_the_cache_stays_the_same_bytes() {
    let mut fresh = loaded("Song");
    fresh.sets = (0..50).map(|n| set(&format!("Song {}", n % 5))).collect();
    let stamp = Stamp { len: 1, secs: 2, nanos: 3, head: [4; HEAD_LEN] };
    let bytes = encode(stamp, &fresh).unwrap();
    let back = decode(&bytes, stamp).unwrap();
    assert_eq!(back, fresh);
    assert_eq!(encode(stamp, &back).unwrap(), bytes);
    let same = |a: &str, b: &str| std::ptr::eq(a.as_ptr(), b.as_ptr());
    let (a, b) = (&back.sets[0], &back.sets[45]);
    assert!(same(&a.title, &b.title) && same(&a.creator, &b.creator) && same(&a.artist_unicode, &b.artist_unicode));
    assert!(same(&a.difficulties[1].name, &b.difficulties[1].name) && same(&a.difficulties[0].audio_file, &b.difficulties[1].audio_file));
    assert!(!same(&a.title, &back.sets[1].title));
}

#[test]
fn packed_file_search_keeps_exact_first_then_first_normalized_match() {
    let hash = "0123456789abcdef".repeat(4);
    let upper = hash.to_uppercase();
    let blob = format!("Sub\\HiT.wav\0{hash}\0sub/hit.wav\0{upper}\0Äudio.ogg\0track\0K.png\0kelvin\0");
    let files = LazerFiles::from_blob(&blob);
    assert_eq!(files.hash_for("sub/hit.wav"), Some(upper));
    assert_eq!(files.hash_for("SUB/hit.WAV"), Some(hash));
    assert_eq!(files.hash_for("äUDIO.ogg").as_deref(), Some("track"));
    // Lowercase can change the UTF-8 length.
    assert_eq!(files.hash_for("k.png").as_deref(), Some("kelvin"));
    assert_eq!(files.hash_for("sub/absent.wav"), None);
    assert_eq!(files.blob(), blob);
}

#[test]
fn packed_set_names_and_values_survive_a_large_round_trip() {
    let mut expected = String::new();
    for i in 0..1300 {
        expected.push_str(&format!("SB/Image-{i:04}.png\0{i:064x}\0"));
    }
    let files = LazerFiles::from_blob(&expected);
    assert_eq!(files.hash_for("sb\\Image-1299.png"), Some(format!("{:064x}", 1299)));
    assert_eq!(files.iter().count(), 1300);
    assert_eq!(files.blob(), expected);
}

/// A hash or a file name comes back as the text it was: a sha256 in lower case from 32 bytes, a name osu! gives from the set, any other
/// as it was. The usual names and the last ones after them take no room.
#[test]
fn files_come_back_as_they_were_and_take_less_room() {
    let sha = "0123456789abcdef".repeat(4);
    let odd = [sha.to_uppercase(), sha[1..].into(), format!("{sha}0"), "g".repeat(64), String::new(), "\u{e9}".repeat(32)];
    let blob: String = odd.iter().chain([&sha]).map(|h| format!("a file \u{8a9e}\0{h}\0")).collect();
    assert_eq!(LazerFiles::from_blob(&blob).blob(), blob);
    assert_eq!(LazerFiles::from_blob("").blob(), "");

    let mut info = SongSet { artist: "A/B".into(), title: "What? \u{8a9e}".into(), creator: "Me".into(), ..Default::default() };
    info.difficulties = [diff("*Hard*"), diff("Easy"), diff("Easy"), diff("")].into();
    let usual = ["AB - What \u{8a9e} (Me) [Hard].osu", "AB - What \u{8a9e} (Me) [Easy].osu", "AB - What \u{8a9e} (Me) [Easy].osu", "AB - What \u{8a9e} (Me) [].osu"];
    let back = |names: [&str; 4]| {
        let files = OsuFiles::of(&info, names);
        assert_eq!([0, 1, 2, 3].map(|n| files.get(&info, n).unwrap()), names);
        assert_eq!(files.get(&info, 4), None);
        files
    };
    assert_eq!(back(usual).0.len(), 4, "a byte for each cut name");
    assert_eq!(back([usual[0], "A/B - What? \u{8a9e} (Me) [Easy].osu", "A/B - What? \u{8a9e} (Me) [Easy].osu", "A/B - What? \u{8a9e} (Me) [].osu"]).0.len(), 1);
    // nearly the usual name: what is cut off, in another case, longer, or with a character it cannot have (a Linux folder)
    for odd in ["A/B - What? \u{8a9e} (Me) [*Hard*].osu", "ab - What \u{8a9e} (Me) [Hard].osu", "AB - What \u{8a9e} (Me) [Hard].osu.osu", "AB - What \u{8a9e} (Me) [Hard]", "", &sha] {
        back([odd, usual[1], usual[2], usual[3]]);
        back([usual[0], odd, usual[2], odd]);
    }
}
