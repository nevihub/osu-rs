//! Malformed-input regression tests for the `.osr` replay parser (`osu_replay::Osr`).
//!
//! Fixtures are built in memory from a small valid replay and from raw header bytes. Every malformed case
//! must return an `OsrError` without panicking or allocating from an untrusted declared size, while the few
//! deliberately lenient/legacy cases must still decode to bounded, valid values.

use osu_judge::ReplayFrame;
use osu_replay::{legacy_mod_bits, ApiMod, Osr, OsrError, OsrHeader, SoloScoreInfo, LATEST_VERSION};
use std::collections::BTreeMap;
use std::io::Write;

fn sample_replay() -> Osr {
    let mut o = Osr::new("0123456789abcdef0123456789abcdef", "tester");
    o.version = LATEST_VERSION;
    o.frames = vec![
        ReplayFrame { time: 1000.0, x: 100.0, y: 200.0, left: true, right: false },
        ReplayFrame { time: 1016.0, x: 104.0, y: 198.0, left: false, right: true },
    ];
    o.n300 = 2;
    o.total_score = 12_345;
    o.max_combo = 2;
    o.perfect = true;
    o.legacy_mods = legacy_mod_bits(&["HD"]);
    o.health_graph = "0|100,".into();
    o.set_date_ms(1_700_000_000_000);
    o.info = Some(SoloScoreInfo {
        mods: vec![ApiMod { acronym: "DT".into(), settings: BTreeMap::new() }],
        statistics: BTreeMap::from([("great".to_string(), 2)]),
        rank: Some("S".into()),
        client_version: "synthetic-test".into(),
        ..SoloScoreInfo::default()
    });
    o
}

fn put_string(out: &mut Vec<u8>, s: &[u8]) {
    out.push(0x0B);
    let mut len = s.len();
    loop {
        let b = (len & 0x7F) as u8;
        len >>= 7;
        if len == 0 {
            out.push(b);
            break;
        }
        out.push(b | 0x80);
    }
    out.extend_from_slice(s);
}

fn put_byte_array(out: &mut Vec<u8>, data: &[u8]) {
    out.extend_from_slice(&(data.len() as i32).to_le_bytes());
    out.extend_from_slice(data);
}

/// A valid header (every field zero except a fixed md5 and username), stopping before the compressed replay.
fn header(version: i32) -> Vec<u8> {
    let mut out = Vec::new();
    out.push(0);
    out.extend_from_slice(&version.to_le_bytes());
    put_string(&mut out, b"0123456789abcdef0123456789abcdef");
    put_string(&mut out, b"tester");
    put_string(&mut out, b"00000000000000000000000000000000");
    for _ in 0..6 {
        out.extend_from_slice(&0u16.to_le_bytes());
    }
    out.extend_from_slice(&0i32.to_le_bytes());
    out.extend_from_slice(&0u16.to_le_bytes());
    out.push(0);
    out.extend_from_slice(&0i32.to_le_bytes());
    put_string(&mut out, b"");
    out.extend_from_slice(&0i64.to_le_bytes());
    out
}

fn raw_replay(version: i32, replay_payload: &[u8], info_payload: Option<&[u8]>) -> Vec<u8> {
    let mut out = header(version);
    put_byte_array(&mut out, replay_payload);
    if version >= 20140721 {
        out.extend_from_slice(&(-1i64).to_le_bytes());
    } else if version >= 20121008 {
        out.extend_from_slice(&(-1i32).to_le_bytes());
    }
    if version >= 30000001 {
        put_byte_array(&mut out, info_payload.unwrap_or(&[]));
    }
    out
}

fn lzma(data: &[u8]) -> Vec<u8> {
    let opts = lzma_rust2::LzmaOptions::with_preset(0);
    let mut out = Vec::new();
    let mut writer = lzma_rust2::LzmaWriter::new_use_header(&mut out, &opts, Some(data.len() as u64)).expect("lzma header");
    writer.write_all(data).expect("lzma write");
    writer.finish().expect("lzma finish");
    out
}

fn decode_with_frames_text(text: &str) -> Result<Osr, OsrError> {
    Osr::decode(&raw_replay(LATEST_VERSION, &lzma(text.as_bytes()), Some(&[])))
}

fn decode_with_info_json(json: &[u8]) -> Result<Osr, OsrError> {
    Osr::decode(&raw_replay(LATEST_VERSION, &lzma(b"-12345|0|0|0"), Some(&lzma(json))))
}

#[test]
fn a_small_valid_replay_round_trips_and_matches_its_header() {
    let original = sample_replay();
    let bytes = original.encode().expect("the sample encodes");
    let decoded = Osr::decode(&bytes).expect("the sample decodes");
    assert_eq!(decoded.frames, original.frames);
    assert_eq!(decoded.beatmap_md5, original.beatmap_md5);
    assert_eq!(decoded.username, original.username);
    assert_eq!(decoded.n300, 2);
    assert_eq!(decoded.total_score, 12_345);
    assert_eq!(decoded.date_ms(), 1_700_000_000_000);
    assert_eq!(decoded.mod_codes(), "DT");
    assert_eq!(decoded.info, original.info);

    let header = Osr::decode_header(&bytes).expect("the sample header decodes");
    assert_eq!(
        header,
        OsrHeader {
            version: original.version,
            beatmap_md5: original.beatmap_md5.clone(),
            username: original.username.clone(),
            n300: original.n300,
            n100: original.n100,
            n50: original.n50,
            geki: original.geki,
            katu: original.katu,
            miss: original.miss,
            total_score: original.total_score,
            max_combo: original.max_combo,
            perfect: original.perfect,
            legacy_mods: original.legacy_mods,
            health_graph: original.health_graph.clone(),
            date_ticks: original.date_ticks,
        }
    );
    assert_eq!(header.date_ms(), original.date_ms());
}

#[test]
fn short_and_zeroed_inputs_are_safe() {
    // The header is exactly 40 bytes when ruleset/version are 0 and all strings are null (one zero byte).
    for len in 0..40 {
        let bytes = vec![0u8; len];
        assert!(
            matches!(Osr::decode_header(&bytes), Err(OsrError::Truncated(_))),
            "header len {len}"
        );
        assert!(matches!(Osr::decode(&bytes), Err(OsrError::Truncated(_))), "decode len {len}");
    }
    for len in 40..44 {
        let bytes = vec![0u8; len];
        assert!(Osr::decode_header(&bytes).is_ok(), "header len {len}");
        assert!(matches!(Osr::decode(&bytes), Err(OsrError::Truncated(_))), "decode len {len}");
    }
    let bytes = vec![0u8; 64];
    let decoded = Osr::decode(&bytes).expect("zeroed empty replay");
    assert_eq!(decoded.version, 0);
    assert!(decoded.beatmap_md5.is_empty());
    assert!(decoded.username.is_empty());
    assert!(decoded.health_graph.is_empty());
    assert!(decoded.frames.is_empty());
    assert!(decoded.info.is_none());

    for ruleset in [1u8, 2, 3, 4, 255] {
        let mut bytes = vec![0u8; 64];
        bytes[0] = ruleset;
        assert!(matches!(Osr::decode_header(&bytes), Err(OsrError::Ruleset(r)) if r == ruleset));
        assert!(matches!(Osr::decode(&bytes), Err(OsrError::Ruleset(r)) if r == ruleset));
    }
}

#[test]
fn every_truncation_of_a_valid_replay_is_refused() {
    let bytes = sample_replay().encode().expect("sample encodes");
    let decoded = Osr::decode(&bytes).expect("sample decodes");
    let header = Osr::decode_header(&bytes).expect("sample header decodes");
    let header_len = (0..=bytes.len())
        .find(|&n| Osr::decode_header(&bytes[..n]).is_ok())
        .expect("the header ends at some prefix");
    assert!(header_len > 0 && header_len < bytes.len());

    for n in 0..header_len {
        assert!(
            matches!(Osr::decode_header(&bytes[..n]), Err(OsrError::Truncated(_))),
            "header prefix {n}"
        );
        assert!(matches!(Osr::decode(&bytes[..n]), Err(OsrError::Truncated(_))), "decode prefix {n}");
    }
    for n in header_len..bytes.len() {
        assert_eq!(Osr::decode_header(&bytes[..n]).unwrap(), header, "header prefix {n}");
        let err = Osr::decode(&bytes[..n]).expect_err(&format!("decode prefix {n} must be refused"));
        assert!(matches!(err, OsrError::Truncated(_)), "decode prefix {n}: {err}");
    }
    assert_eq!(Osr::decode(&bytes).unwrap(), decoded);
}

#[test]
fn malformed_string_lengths_are_refused_without_allocating() {
    let prefix = |extra: &[u8]| {
        let mut bytes = header(LATEST_VERSION);
        bytes.truncate(1 + 4); // ruleset + version, then the beatmap_md5 string starts
        bytes.extend_from_slice(extra);
        bytes
    };

    let mut overlong_varint = prefix(&[0x0B]);
    overlong_varint.extend_from_slice(&[0x80; 5]);
    let mut huge_length = prefix(&[0x0B, 0xFF, 0xFF, 0xFF, 0xFF, 0x0F]);
    huge_length.extend_from_slice(&[1, 2, 3]);
    let mut short_body = prefix(&[0x0B, 0x0A]);
    short_body.extend_from_slice(b"abc");

    for (name, bytes) in [
        ("overlong varint", &overlong_varint),
        ("huge declared length", &huge_length),
        ("body shorter than length", &short_body),
    ] {
        let err = Osr::decode_header(bytes).expect_err(name);
        assert!(matches!(err, OsrError::Truncated(_)), "{name} header: {err}");
        let err = Osr::decode(bytes).expect_err(name);
        assert!(matches!(err, OsrError::Truncated(_)), "{name} decode: {err}");
    }
    assert!(matches!(
        Osr::decode_header(&overlong_varint),
        Err(OsrError::Truncated(ref m)) if m.contains("string length")
    ));
}

#[test]
fn huge_or_negative_byte_array_lengths_are_safe() {
    let mut huge_replay = header(LATEST_VERSION);
    huge_replay.extend_from_slice(&i32::MAX.to_le_bytes());
    assert!(Osr::decode_header(&huge_replay).is_ok());
    assert!(matches!(Osr::decode(&huge_replay), Err(OsrError::Truncated(_))));

    let mut huge_info = header(LATEST_VERSION);
    huge_info.extend_from_slice(&0i32.to_le_bytes());
    huge_info.extend_from_slice(&(-1i64).to_le_bytes());
    huge_info.extend_from_slice(&i32::MAX.to_le_bytes());
    assert!(Osr::decode_header(&huge_info).is_ok());
    assert!(matches!(Osr::decode(&huge_info), Err(OsrError::Truncated(_))));

    // A negative byte-array length is lazer's null array: treated as empty, not an allocation.
    let mut stable_negative = header(20140721);
    stable_negative.extend_from_slice(&(-1i32).to_le_bytes());
    stable_negative.extend_from_slice(&(-1i64).to_le_bytes());
    let decoded = Osr::decode(&stable_negative).expect("negative replay length is null");
    assert!(decoded.frames.is_empty());
    assert!(decoded.info.is_none());

    let mut latest_negative = header(LATEST_VERSION);
    latest_negative.extend_from_slice(&(-7i32).to_le_bytes());
    latest_negative.extend_from_slice(&(-1i64).to_le_bytes());
    latest_negative.extend_from_slice(&0i32.to_le_bytes());
    let decoded = Osr::decode(&latest_negative).expect("negative replay and empty info");
    assert!(decoded.frames.is_empty());
    assert!(decoded.info.is_none());
}

#[test]
fn malformed_lzma_payloads_are_refused() {
    let mut invalid_props = vec![0u8; 32];
    invalid_props[0] = 0xFF;
    let mut declared_too_large = vec![0x5D, 0, 0, 0x10, 0];
    declared_too_large.extend_from_slice(&((256u64 << 20) + 1).to_le_bytes());
    declared_too_large.extend_from_slice(&[0u8; 8]);
    let mut corrupted_lzma = lzma(b"0|1|2|0,-12345|0|0|0");
    corrupted_lzma[0] = 0xFF;

    let cases: [(&str, Vec<u8>); 4] = [
        ("too short", vec![0u8; 12]),
        ("invalid lzma properties", invalid_props),
        ("declared size above limit", declared_too_large),
        ("corrupted lzma property byte", corrupted_lzma),
    ];
    for (name, payload) in cases {
        let bytes = raw_replay(LATEST_VERSION, &payload, Some(&[]));
        assert!(Osr::decode_header(&bytes).is_ok(), "{name}: the header still reads");
        let err = Osr::decode(&bytes).expect_err(name);
        assert!(matches!(err, OsrError::Lzma(_)), "{name}: {err}");
    }

    // A malformed compressed score-info blob fails at the same layer, after the frames decode.
    let bytes = raw_replay(LATEST_VERSION, &lzma(b"-12345|0|0|0"), Some(&[0u8; 12]));
    assert!(Osr::decode_header(&bytes).is_ok());
    assert!(matches!(Osr::decode(&bytes), Err(OsrError::Lzma(_))));
}

#[test]
fn malformed_frame_text_is_refused_or_skipped_like_lazer() {
    let one = decode_with_frames_text("0|1|2|0,-12345|0|0|0").expect("minimal frames decode");
    assert_eq!(one.frames.len(), 1);
    assert_eq!((one.frames[0].time, one.frames[0].x, one.frames[0].y), (0.0, 1.0, 2.0));

    let skipped = decode_with_frames_text("garbage,,1|2|3,0|5|6|0,-12345|0|0|0").expect("bad short parts are skipped");
    assert_eq!(skipped.frames.len(), 1);
    assert_eq!((skipped.frames[0].x, skipped.frames[0].y), (5.0, 6.0));

    for text in ["", "garbage", "-12345|0|0|0", ",,,,"] {
        let decoded = decode_with_frames_text(text).unwrap_or_else(|e| panic!("{text:?}: {e}"));
        assert!(decoded.frames.is_empty(), "{text:?} produced frames");
    }

    let malformed = [
        "0|NaN|0|0",
        "0|0|Infinity|0",
        "0|0|0|NaN",
        "NaN|0|0|0",
        "0|131073|0|0",
        "0|0|-131073|0",
        "0|1|2|notanint",
        "1e999|0|0|0",
        "-1e999|0|0|0",
        "0|1e999|0|0",
    ];
    for text in malformed {
        let err = decode_with_frames_text(text).expect_err(text);
        assert!(matches!(err, OsrError::Frames(_)), "{text}: {err}");
    }
}

#[test]
fn malformed_score_info_json_is_refused_and_valid_minimal_info_loads() {
    let decoded = decode_with_info_json(b"{}").expect("empty json uses serde defaults");
    let info = decoded.info.expect("minimal json produces info");
    assert_eq!(info.user_id, -1);
    assert_eq!(info.online_id, -1);
    assert!(info.mods.is_empty());
    assert!(info.statistics.is_empty());

    // serde_json accepts an empty positional struct sequence, filling every defaulted field.
    let empty_seq = decode_with_info_json(b"[]").expect("empty json sequence uses defaults");
    assert_eq!(empty_seq.info, Some(SoloScoreInfo::default()));

    let malformed: [&[u8]; 8] = [
        b"",
        b"{not json",
        b"null",
        b"true",
        b"{\"mods\":42}",
        b"{\"statistics\":{\"great\":\"two\"}}",
        b"{\"user_id\":\"x\"}",
        b"{\"client_version\":\"\xFF\"}",
    ];
    for json in malformed {
        let err = decode_with_info_json(json).expect_err("malformed score info json is refused");
        match err {
            OsrError::Frames(message) => assert!(
                message.contains("score info json"),
                "{json:?}: unexpected frames error {message}"
            ),
            other => panic!("{json:?}: expected a frames error, got {other}"),
        }
    }

    // An empty compressed-info byte array means "no lazer score info", not an error.
    let bytes = raw_replay(LATEST_VERSION, &lzma(b"-12345|0|0|0"), Some(&[]));
    assert!(Osr::decode(&bytes).expect("empty score-info bytes decode").info.is_none());
}

#[test]
fn header_reads_do_not_decompress_damaged_payloads() {
    let bytes = raw_replay(LATEST_VERSION, &[0, 1, 2, 3], Some(&[4, 5, 6]));
    let header = Osr::decode_header(&bytes).expect("damaged payload does not stop header listing");
    assert_eq!(header.beatmap_md5, "0123456789abcdef0123456789abcdef");
    assert_eq!(header.username, "tester");
    assert!(matches!(Osr::decode(&bytes), Err(OsrError::Lzma(_))));

    let valid_frames_bad_info = raw_replay(LATEST_VERSION, &lzma(b"-12345|0|0|0"), Some(&[0, 1, 2]));
    assert!(Osr::decode_header(&valid_frames_bad_info).is_ok());
    assert!(matches!(Osr::decode(&valid_frames_bad_info), Err(OsrError::Lzma(_))));
}

#[test]
fn versioned_trailer_truncation_is_detected() {
    // Versions before 20121008 have no online id; trailing bytes after the replay payload are ignored.
    let old = raw_replay(20121007, &[], None);
    let decoded = Osr::decode(&old).expect("old version decode");
    assert!(decoded.frames.is_empty());
    assert!(decoded.info.is_none());
    let mut with_trailing = old.clone();
    with_trailing.extend_from_slice(&[0xFF; 8]);
    let again = Osr::decode(&with_trailing).expect("trailing bytes are ignored on older versions");
    assert_eq!(again.frames, decoded.frames);

    for version in [20121008, 20140721, 30000001] {
        let bytes = raw_replay(version, &[], None);
        assert!(Osr::decode(&bytes).is_ok(), "version {version} decodes intact");
        let cut = &bytes[..bytes.len() - 1];
        assert!(
            matches!(Osr::decode(cut), Err(OsrError::Truncated(_))),
            "version {version} truncated trailer"
        );
        assert!(Osr::decode_header(cut).is_ok(), "version {version} header unaffected");
    }
    // Version 30000000 is the largest version before the compressed score-info byte array appears.
    let before_info = raw_replay(30000000, &[], None);
    assert!(Osr::decode(&before_info).is_ok());
}
