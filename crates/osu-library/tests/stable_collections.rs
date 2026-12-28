//! The stable `collection.db` reader: hand-written byte fixtures typed from the format description
//! (little-endian int32s; per string a marker byte, a 7-bit-encoded byte length and UTF-8 bytes), never
//! produced by an encoder written for these tests.

use osu_library::{merge_stable_collections, parse_stable_collections, read_stable_collections, StableCollection};

/// Four collections: "Favourites" with two md5s, an empty one, a Japanese-named one with one md5, and one whose
/// name is 130 bytes (two-byte length prefix 0x82 0x01) with no maps.
const FIXTURE: &[u8] = &[
    0x01, 0x00, 0x00, 0x00, // version (ignored)
    0x04, 0x00, 0x00, 0x00, // collection count = 4
    // "Favourites", 2 maps
    0x0b, 0x0a, b'F', b'a', b'v', b'o', b'u', b'r', b'i', b't', b'e', b's',
    0x02, 0x00, 0x00, 0x00,
    0x0b, 0x20, b'0', b'1', b'2', b'3', b'4', b'5', b'6', b'7', b'8', b'9', b'a', b'b', b'c', b'd', b'e', b'f',
    b'0', b'1', b'2', b'3', b'4', b'5', b'6', b'7', b'8', b'9', b'a', b'b', b'c', b'd', b'e', b'f',
    0x0b, 0x20, b'f', b'e', b'd', b'c', b'b', b'a', b'9', b'8', b'7', b'6', b'5', b'4', b'3', b'2', b'1', b'0',
    b'f', b'e', b'd', b'c', b'b', b'a', b'9', b'8', b'7', b'6', b'5', b'4', b'3', b'2', b'1', b'0',
    // "Empty", 0 maps
    0x0b, 0x05, b'E', b'm', b'p', b't', b'y',
    0x00, 0x00, 0x00, 0x00,
    // "お気に入り" (15 UTF-8 bytes), 1 map
    0x0b, 0x0f, 0xe3, 0x81, 0x8a, 0xe6, 0xb0, 0x97, 0xe3, 0x81, 0xab, 0xe5, 0x85, 0xa5, 0xe3, 0x82, 0x8a,
    0x01, 0x00, 0x00, 0x00,
    0x0b, 0x20, b'0', b'0', b'1', b'1', b'2', b'2', b'3', b'3', b'4', b'4', b'5', b'5', b'6', b'6', b'7', b'7',
    b'8', b'8', b'9', b'9', b'a', b'a', b'b', b'b', b'c', b'c', b'd', b'd', b'e', b'e', b'f', b'f',
    // 130-byte name of 'a's (two-byte length prefix 0x82 0x01 = 130), 0 maps: 13 rows of 10
    0x0b, 0x82, 0x01,
    b'a', b'a', b'a', b'a', b'a', b'a', b'a', b'a', b'a', b'a',
    b'a', b'a', b'a', b'a', b'a', b'a', b'a', b'a', b'a', b'a',
    b'a', b'a', b'a', b'a', b'a', b'a', b'a', b'a', b'a', b'a',
    b'a', b'a', b'a', b'a', b'a', b'a', b'a', b'a', b'a', b'a',
    b'a', b'a', b'a', b'a', b'a', b'a', b'a', b'a', b'a', b'a',
    b'a', b'a', b'a', b'a', b'a', b'a', b'a', b'a', b'a', b'a',
    b'a', b'a', b'a', b'a', b'a', b'a', b'a', b'a', b'a', b'a',
    b'a', b'a', b'a', b'a', b'a', b'a', b'a', b'a', b'a', b'a',
    b'a', b'a', b'a', b'a', b'a', b'a', b'a', b'a', b'a', b'a',
    b'a', b'a', b'a', b'a', b'a', b'a', b'a', b'a', b'a', b'a',
    b'a', b'a', b'a', b'a', b'a', b'a', b'a', b'a', b'a', b'a',
    b'a', b'a', b'a', b'a', b'a', b'a', b'a', b'a', b'a', b'a',
    b'a', b'a', b'a', b'a', b'a', b'a', b'a', b'a', b'a', b'a',
    0x00, 0x00, 0x00, 0x00,
];

fn expected() -> Vec<StableCollection> {
    vec![
        StableCollection {
            name: "Favourites".to_string(),
            md5s: vec!["0123456789abcdef0123456789abcdef".to_string(), "fedcba9876543210fedcba9876543210".to_string()],
        },
        StableCollection { name: "Empty".to_string(), md5s: Vec::new() },
        StableCollection {
            name: "お気に入り".to_string(),
            md5s: vec!["00112233445566778899aabbccddeeff".to_string()],
        },
        StableCollection { name: "a".repeat(130), md5s: Vec::new() },
    ]
}

#[test]
fn hand_written_fixture_parses() {
    let got = parse_stable_collections(FIXTURE).unwrap();
    assert_eq!(got, expected());
    assert_eq!(got[3].name.len(), 130);
}

#[test]
fn missing_file_is_empty_and_existing_file_parses() {
    let tmp = tempfile::tempdir().unwrap();
    let path = tmp.path().join("collection.db");
    assert_eq!(read_stable_collections(&path).unwrap(), Vec::<StableCollection>::new());
    std::fs::write(&path, FIXTURE).unwrap();
    assert_eq!(read_stable_collections(&path).unwrap(), expected());
    // A directory is a real read error, not "nothing to import".
    assert!(read_stable_collections(tmp.path()).is_err());
}

#[test]
fn empty_and_truncated_files_yield_what_was_completed() {
    // Empty file, and a file cut inside the version.
    assert_eq!(parse_stable_collections(b"").unwrap(), Vec::<StableCollection>::new());
    assert_eq!(parse_stable_collections(b"\x01\x00").unwrap(), Vec::<StableCollection>::new());
    // Truncated right after the collection count.
    assert_eq!(
        parse_stable_collections(b"\x01\x00\x00\x00\x01\x00\x00\x00").unwrap(),
        Vec::<StableCollection>::new()
    );
    // Truncated in the middle of the first collection's name (length 5, only "ab" present).
    assert_eq!(
        parse_stable_collections(b"\x01\x00\x00\x00\x01\x00\x00\x00\x0b\x05ab").unwrap(),
        Vec::<StableCollection>::new()
    );
    // Truncated in the middle of the second collection's name: the completed first collection survives,
    // the half-read second one does not (lazer adds a collection only after all its hashes are read).
    let got = parse_stable_collections(
        b"\x01\x00\x00\x00\x02\x00\x00\x00\x0b\x03One\x01\x00\x00\x00\x0b\x02ab\x0b\x05Sec",
    )
    .unwrap();
    assert_eq!(got, vec![StableCollection { name: "One".to_string(), md5s: vec!["ab".to_string()] }]);
}

#[test]
fn lying_counts_do_not_allocate_or_loop() {
    // Collection count 0x7fffffff with no data after it.
    let got = parse_stable_collections(b"\x01\x00\x00\x00\xff\xff\xff\x7f").unwrap();
    assert_eq!(got, Vec::<StableCollection>::new());
    // Negative collection count.
    let got = parse_stable_collections(b"\x01\x00\x00\x00\xff\xff\xff\xff").unwrap();
    assert_eq!(got, Vec::<StableCollection>::new());
    // A huge map count with no hashes after it: the collection itself is not completed.
    let got = parse_stable_collections(b"\x01\x00\x00\x00\x01\x00\x00\x00\x0b\x03Big\xff\xff\xff\x7f").unwrap();
    assert_eq!(got, Vec::<StableCollection>::new());
    // Negative map count: no hashes, and the collection is kept (lazer's loop simply never runs).
    let got = parse_stable_collections(b"\x01\x00\x00\x00\x01\x00\x00\x00\x0b\x03Neg\xff\xff\xff\xff").unwrap();
    assert_eq!(got, vec![StableCollection { name: "Neg".to_string(), md5s: Vec::new() }]);
}

#[test]
fn null_strings_become_empty() {
    // Marker byte 0x00 for the name and for the single md5 hash.
    let got = parse_stable_collections(b"\x01\x00\x00\x00\x01\x00\x00\x00\x00\x01\x00\x00\x00\x00").unwrap();
    assert_eq!(got, vec![StableCollection { name: String::new(), md5s: vec![String::new()] }]);
    // A zero-length (but non-null) name.
    let got = parse_stable_collections(b"\x01\x00\x00\x00\x01\x00\x00\x00\x0b\x00\x00\x00\x00\x00").unwrap();
    assert_eq!(got, vec![StableCollection { name: String::new(), md5s: Vec::new() }]);
}

#[test]
fn marker_byte_is_only_checked_for_zero() {
    // Lazer's SerializationReader.ReadString reads one byte and branches only on it being 0; any other
    // marker (here 0x2a, not stable's 0x0b) is followed by a BinaryReader.ReadString.
    let got = parse_stable_collections(b"\x01\x00\x00\x00\x01\x00\x00\x00\x2a\x01X\x00\x00\x00\x00").unwrap();
    assert_eq!(got, vec![StableCollection { name: "X".to_string(), md5s: Vec::new() }]);
}

#[test]
fn corrupt_length_prefix_keeps_completed_collections() {
    // Six continuation bytes in the 7-bit length: .NET throws, lazer keeps what it had (here: nothing).
    let got = parse_stable_collections(b"\x01\x00\x00\x00\x01\x00\x00\x00\x0b\x80\x80\x80\x80\x80\x80\x01abc").unwrap();
    assert_eq!(got, Vec::<StableCollection>::new());
    // Invalid UTF-8 in a name is replaced, as .NET's UTF-8 encoding does, not an error.
    let got = parse_stable_collections(b"\x01\x00\x00\x00\x01\x00\x00\x00\x0b\x01\xff\x00\x00\x00\x00").unwrap();
    assert_eq!(got, vec![StableCollection { name: "\u{fffd}".to_string(), md5s: Vec::new() }]);
}

/// Oracle proof for the stable `collection.db` reader and merge: `reference/golden/stable-import/collections.json`
/// (lazer-oracle command `stable-collections`, `tools/lazer-oracle/StableCollectionsCommand.cs`, over the fixed inputs
/// in `reference/oracle-inputs/stable-import/`). Every file is parsed by `parse_stable_collections` and compared
/// exactly (names, md5 lists, order) with the golden's output for lazers private `readCollections`; nothing is
/// masked. Inputs come from the golden's `file` fields, expected values from its collections.
#[test]
fn stable_collections_match_the_lazer_oracle_golden() {
    let root = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..");
    let golden: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(root.join("reference/golden/stable-import/collections.json")).unwrap()).unwrap();
    let inputs = root.join("reference/oracle-inputs/stable-import");

    let mut parsed_normal = None;
    for entry in golden["files"].as_array().unwrap() {
        let file = entry["file"].as_str().unwrap();
        let bytes = std::fs::read(inputs.join(file)).unwrap_or_else(|e| panic!("{file}: {e}"));
        let got = parse_stable_collections(&bytes).unwrap_or_else(|e| panic!("{file}: {e:?}"));
        assert!(entry.get("error").is_none(), "{file}: the golden records a lazer error: {}", entry["error"]);
        let want: Vec<StableCollection> = entry["collections"]
            .as_array()
            .unwrap()
            .iter()
            .map(|c| StableCollection {
                name: c["name"].as_str().unwrap_or_else(|| panic!("{file}: name is not a string: {c}")).to_string(),
                md5s: c["md5s"].as_array().unwrap().iter().map(|m| m.as_str().unwrap().to_string()).collect(),
            })
            .collect();
        assert_eq!(got, want, "{file}");
        if file == "collection-normal.db" {
            parsed_normal = Some(got);
        }
    }
    let parsed_normal = parsed_normal.expect("the golden's normal file");

    // The collections the oracle seeds before lazers public `Import(stream)` runs (StableCollectionsCommand.cs:32-34,185-189):
    // "Favourites" first, then "Other". The golden's seeded ids are fixed GUIDs; file-created collections get random
    // GUIDs in lazer and the oracle prints null for them, and `StableCollection` holds no id, so ids are not compared.
    const SHARED_MD5: &str = "0123456789abcdef0123456789abcdef";
    const SEED_ONLY_MD5: &str = "99999999999999999999999999999999";
    const OTHER_MD5: &str = "55555555555555555555555555555555";
    let mut existing = vec![
        StableCollection { name: "Favourites".to_string(), md5s: vec![SHARED_MD5.to_string(), SEED_ONLY_MD5.to_string()] },
        StableCollection { name: "Other".to_string(), md5s: vec![OTHER_MD5.to_string()] },
    ];
    merge_stable_collections(&mut existing, parsed_normal);

    // The golden's `after_import` order is NOT lazers stored order: the oracle prints the Realm sorted by name with
    // `StringComparer.Ordinal` (StableCollectionsCommand.cs:201). Lazers own import appends file-created collections
    // after the seeded ones (`LegacyCollectionImporter.importCollections`: a same-named collection merges in place,
    // any other is `r.Add`ed), which is the stored order asserted here. The order a player sees is by name in both
    // programs (lazer's CollectionDropdown/DrawableCollectionList/BeatmapCarousel sort by name; osu-rs sorts in
    // `osu_lazer::song_select::collections::sort_collections`), so the golden compare sorts by name exactly as the
    // oracle does and the stored order is checked separately above/below, not hidden.
    let stored_want: Vec<StableCollection> = vec![
        StableCollection {
            name: "Favourites".to_string(),
            md5s: vec![SHARED_MD5.to_string(), SEED_ONLY_MD5.to_string(), "fedcba9876543210fedcba9876543210".to_string()],
        },
        StableCollection { name: "Other".to_string(), md5s: vec![OTHER_MD5.to_string()] },
        StableCollection { name: "Empty".to_string(), md5s: Vec::new() },
        StableCollection { name: "お気に入り".to_string(), md5s: vec!["33333333333333333333333333333333".to_string()] },
        StableCollection { name: "A".repeat(130), md5s: Vec::new() },
    ];
    assert_eq!(existing, stored_want, "stored (append) order after the merge");

    let mut sorted = existing.clone();
    sorted.sort_by(|a, b| a.name.cmp(&b.name));
    let want: Vec<StableCollection> = golden["after_import"]["collections"]
        .as_array()
        .unwrap()
        .iter()
        .map(|c| StableCollection {
            name: c["name"].as_str().unwrap().to_string(),
            md5s: c["md5s"].as_array().unwrap().iter().map(|m| m.as_str().unwrap().to_string()).collect(),
        })
        .collect();
    assert_eq!(sorted, want, "after_import, in the oracle's name order");
}

#[test]
fn merge_adds_only_missing_hashes_by_name() {
    let coll = |name: &str, md5s: &[&str]| StableCollection {
        name: name.to_string(),
        md5s: md5s.iter().map(|s| s.to_string()).collect(),
    };
    let mut existing = vec![coll("Favourites", &["a", "b"]), coll("Practice", &["c"])];
    merge_stable_collections(
        &mut existing,
        vec![
            // "b" is already held and the repeated "d" is added once; order is kept.
            coll("Favourites", &["b", "d", "d"]),
            coll("New", &["e"]),
            // A repeated name inside the new list merges into the entry just appended.
            coll("New", &["f", "e"]),
            coll("Practice", &[]),
        ],
    );
    assert_eq!(existing, vec![coll("Favourites", &["a", "b", "d"]), coll("Practice", &["c"]), coll("New", &["e", "f"])]);
    // Merging into an empty list appends as-is, duplicates inside one collection included.
    let mut empty: Vec<StableCollection> = Vec::new();
    merge_stable_collections(&mut empty, vec![coll("X", &["a", "a"])]);
    assert_eq!(empty, vec![coll("X", &["a", "a"])]);
}

#[test]
fn merge_updates_only_the_first_matching_collection_and_preserves_order() {
    let coll = |name: &str, md5s: &[&str]| StableCollection {
        name: name.to_string(),
        md5s: md5s.iter().map(|s| s.to_string()).collect(),
    };
    let mut existing = vec![coll("Mix", &["a", "a"]), coll("Mix", &["b"])];
    merge_stable_collections(
        &mut existing,
        vec![
            coll("Mix", &["b", "a", "B", "b"]),
            coll("mix", &["x", "x"]),
            coll("Other", &[]),
            coll("Mix", &["B", "c", "b", "c", "a", "d", "B"]),
            coll("mix", &["x", "y"]),
        ],
    );
    assert_eq!(existing, vec![
        coll("Mix", &["a", "a", "b", "B", "c", "d"]),
        coll("Mix", &["b"]),
        coll("mix", &["x", "x", "y"]),
        coll("Other", &[]),
    ]);
}
