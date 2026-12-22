use super::*;

fn diff(name: &str) -> Difficulty {
    Difficulty {
        name: name.to_string(),
        audio_file: "audio.mp3".to_string(),
        background_file: String::new(),
        length_ms: 1234.5,
        bpm: 180.0,
        star_rating: Some(6.25),
        md5: Some("0123456789abcdef0123456789abcdef".to_string()),
        last_played_ms: Some(-1),
        preview_time_ms: None,
        approach_rate: 9.0,
        circle_size: 4.5,
        overall_difficulty: 8.0,
        drain_rate: 6.0,
        osu_ref: "hash-a".to_string(),
    }
}

fn set(title: &str) -> BeatmapSet {
    BeatmapSet {
        title: title.to_string(),
        title_unicode: format!("{title}\u{8a9e}"),
        artist: "Artist".to_string(),
        artist_unicode: "\u{6b4c}\u{624b}".to_string(),
        creator: "Creator".to_string(),
        online_id: Some(42),
        date_added_ms: Some(1_700_000_000_000),
        source: Source::Lazer,
        tags: "alpha beta".to_string(),
        song_source: "Some Game".to_string(),
        user_tags: vec!["speed".to_string()],
        difficulties: vec![diff("Hard"), diff("Insane")],
        files: SetFiles::Lazer(LazerFiles::from_blob("a.osu\0hash-a\0audio.mp3\0hash-b\0".to_string())),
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
