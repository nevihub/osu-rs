//! Malformed-input regression tests for the `.osu` beatmap parser (`osu_core::load_playable`).
//!
//! Every fixture is synthetic and small. Malformed lines are expected to be rejected or skipped the way
//! lazer's decoder falls back, and whenever a map still loads its geometry and control points must stay
//! finite and in range. Inputs are bounded; no test reads reference data or real user files.

use osu_core::{load_playable, Error, HitObjectKind, Mods, PlayableBeatmap};

fn synthetic_map(timing: &[&str], objects: &[&str]) -> String {
    format!(
        "osu file format v14\n\n\
         [General]\n\
         AudioFilename: audio.mp3\n\
         AudioLeadIn: 0\n\
         PreviewTime: 500\n\
         SampleSet: Soft\n\
         SampleVolume: 60\n\
         StackLeniency: 0.7\n\
         Mode: 0\n\n\
         [Metadata]\n\
         Title: Synthetic Map\n\
         TitleUnicode: Synthetic Map\n\
         Artist: Tester\n\
         ArtistUnicode: Tester\n\
         Creator: Tester\n\
         Version: Normal\n\
         Source: tests\n\
         Tags: synthetic malformed\n\
         BeatmapID: 1\n\
         BeatmapSetID: 2\n\n\
         [Difficulty]\n\
         HPDrainRate: 5\n\
         CircleSize: 4\n\
         OverallDifficulty: 6\n\
         ApproachRate: 8\n\
         SliderMultiplier: 1.4\n\
         SliderTickRate: 1\n\n\
         [Events]\n\
         0,0,\"bg.png\",0,0\n\n\
         [Colours]\n\
         Combo1: 255,128,0\n\n\
         [TimingPoints]\n{}\n\n\
         [HitObjects]\n{}\n",
        timing.join("\n"),
        objects.join("\n")
    )
}

fn valid_map() -> String {
    synthetic_map(
        &["0,500,4,1,0,100,1,0", "1000,-50,4,1,0,70,0,0"],
        &[
            "100,100,1000,5,0",
            "200,200,2000,2,0,L|300:200,1,100",
            "256,192,3000,12,0,4000",
            "100,100,4500,1,0",
        ],
    )
}

fn load(bytes: &[u8]) -> Result<PlayableBeatmap, Error> {
    load_playable(bytes, &Mods::none())
}

/// Valid invariants every successfully loaded synthetic map must satisfy.
fn assert_sane(map: &PlayableBeatmap, label: &str) {
    let d = &map.original_difficulty;
    for (name, v) in [("hp", d.hp), ("cs", d.cs), ("od", d.od), ("ar", d.ar)] {
        assert!(v.is_finite() && (0.0..=10.0).contains(&v), "{label}: {name}={v}");
    }
    assert!(
        d.slider_multiplier.is_finite() && (0.4..=3.6).contains(&d.slider_multiplier),
        "{label}: slider_multiplier={}",
        d.slider_multiplier
    );
    assert!(
        d.slider_tick_rate.is_finite() && (0.5..=8.0).contains(&d.slider_tick_rate),
        "{label}: slider_tick_rate={}",
        d.slider_tick_rate
    );
    assert!(map.stack_leniency.is_finite(), "{label}: stack_leniency={}", map.stack_leniency);

    for tp in map.control_points.timing_points() {
        assert!(tp.time.is_finite(), "{label}: timing time={}", tp.time);
        assert!(
            tp.beat_length.is_finite() && (6.0..=60000.0).contains(&tp.beat_length),
            "{label}: beat_length={}",
            tp.beat_length
        );
        assert!(tp.time_signature > 0, "{label}: time_signature={}", tp.time_signature);
    }
    for t in [0.0, 1000.0, 4500.0] {
        let tp = map.control_points.timing_point_at(t);
        assert!(tp.beat_length.is_finite() && tp.beat_length > 0.0, "{label}: default timing at {t}");
        let dp = map.control_points.difficulty_point_at(t);
        assert!(
            dp.slider_velocity.is_finite() && (0.1..=10.0).contains(&dp.slider_velocity),
            "{label}: slider velocity at {t} = {}",
            dp.slider_velocity
        );
    }

    for (i, obj) in map.objects.iter().enumerate() {
        assert!(obj.start_time.is_finite(), "{label}: object {i} start");
        assert!(obj.end_time.is_finite(), "{label}: object {i} end");
        assert!(obj.end_time >= obj.start_time, "{label}: object {i} end before start");
        assert!(obj.position.x.is_finite() && obj.position.y.is_finite(), "{label}: object {i} position");
        assert!(obj.time_preempt.is_finite() && obj.time_preempt > 0.0, "{label}: object {i} preempt");
        assert!(obj.time_fade_in.is_finite() && obj.time_fade_in >= 0.0, "{label}: object {i} fade");
        assert!(obj.scale.is_finite() && obj.scale > 0.0, "{label}: object {i} scale");
        if let Some(s) = obj.as_slider() {
            assert!(s.velocity.is_finite(), "{label}: object {i} slider velocity");
            assert!(s.span_duration.is_finite(), "{label}: object {i} span duration");
            assert!(s.end_position.x.is_finite() && s.end_position.y.is_finite(), "{label}: object {i} end position");
            assert!(!s.nested.is_empty(), "{label}: object {i} has no nested objects");
            for n in &s.nested {
                assert!(n.start_time.is_finite() && n.span_start_time.is_finite(), "{label}: object {i} nested time");
                assert!(n.position.x.is_finite() && n.position.y.is_finite(), "{label}: object {i} nested position");
                assert!(n.path_progress.is_finite(), "{label}: object {i} nested progress");
                assert!(n.time_preempt.is_finite() && n.time_fade_in.is_finite(), "{label}: object {i} nested fades");
            }
        }
        if let HitObjectKind::Spinner(sp) = &obj.kind {
            assert!(sp.duration.is_finite() && sp.duration >= 0.0, "{label}: spinner duration");
            assert!(sp.spins_required >= 0 && sp.maximum_bonus_spins >= 0, "{label}: spinner counts");
        }
    }
}

fn utf16(text: &str, little_endian: bool) -> Vec<u8> {
    let mut out = if little_endian { vec![0xFF, 0xFE] } else { vec![0xFE, 0xFF] };
    for unit in text.encode_utf16() {
        if little_endian {
            out.extend_from_slice(&unit.to_le_bytes());
        } else {
            out.extend_from_slice(&unit.to_be_bytes());
        }
    }
    out
}

#[test]
fn a_small_valid_map_loads_with_sane_geometry() {
    let map = load(valid_map().as_bytes()).expect("the synthetic base map loads");
    assert_eq!(map.format_version, 14);
    assert_eq!(map.metadata.title, "Synthetic Map");
    assert_eq!(map.objects.len(), 4);
    assert!(map.objects[0].as_slider().is_none() && !map.objects[0].is_spinner());
    assert!(map.objects[1].as_slider().is_some());
    assert!(map.objects[2].is_spinner());
    assert_sane(&map, "valid");
}

#[test]
fn empty_whitespace_and_bom_only_maps_are_rejected() {
    let cases: [(&str, Vec<u8>); 7] = [
        ("empty", vec![]),
        ("newlines", b"\n\r\n\t \n".to_vec()),
        ("utf8 bom and spaces", b"\xEF\xBB\xBF \n\t".to_vec()),
        ("utf16le bom only", vec![0xFF, 0xFE]),
        ("utf16be bom only", vec![0xFE, 0xFF]),
        ("utf16le bom and odd byte", vec![0xFF, 0xFE, 0x00]),
        ("utf16le whitespace", utf16(" \r\n\t", true)),
    ];
    for (name, bytes) in cases {
        for mods in [Mods::none(), Mods::from_codes("DT").expect("valid mods")] {
            let err = load_playable(&bytes, &mods).expect_err(name);
            assert!(matches!(err, Error::Read(_)), "{name}: {err}");
            assert!(err.to_string().contains("no content"), "{name}: {err}");
        }
    }
}

#[test]
fn non_map_garbage_and_invalid_utf8_fall_back_to_an_empty_map() {
    let cases: [(&str, Vec<u8>); 4] = [
        ("plain text", b"not a beatmap at all\n".to_vec()),
        ("nul bytes", vec![0; 32]),
        ("invalid utf8", vec![0xFF, 0x80, 0x00, 0xFE, b'x', b'\n']),
        ("short garbage", b"@@@\n".to_vec()),
    ];
    for (name, bytes) in cases {
        let map = load(&bytes).unwrap_or_else(|e| panic!("{name}: {e}"));
        assert!(map.objects.is_empty(), "{name}: mapped unexpected objects");
        assert_eq!(map.format_version, 14, "{name}");
        assert!(map.metadata.title.is_empty(), "{name}: {}", map.metadata.title);
        assert_sane(&map, name);
    }
}

#[test]
fn malformed_format_version_lines_fall_back_to_the_default_version() {
    let valid = valid_map();
    let after_header = valid.lines().skip(1).collect::<Vec<_>>().join("\n");
    let cases: [(&str, String); 6] = [
        ("missing header", after_header.clone()),
        ("empty version", format!("osu file format v\n{after_header}")),
        ("non-numeric version", format!("osu file format vNaN\n{after_header}")),
        ("overflowing version", format!("osu file format v99999999999999999999\n{after_header}")),
        ("trailing junk on header", format!("osu file format v14 extra\n{after_header}")),
        ("leading garbage line", format!("// synthetic prefix\n\n{valid}")),
    ];
    for (name, text) in cases {
        let map = load(text.as_bytes()).unwrap_or_else(|e| panic!("{name}: {e}"));
        assert_eq!(map.format_version, 14, "{name}");
        assert_eq!(map.objects.len(), 4, "{name}");
        assert_sane(&map, name);
    }
}

#[test]
fn wrong_or_invalid_game_modes_are_unsupported_or_left_at_standard() {
    let valid = valid_map();
    for mode in 1..=3 {
        let text = valid.replace("Mode: 0", &format!("Mode: {mode}"));
        let err = load(text.as_bytes()).expect_err("another ruleset is refused");
        assert!(matches!(err, Error::Unsupported(_)), "mode {mode}: {err}");
    }
    // rosu-map ignores the unparsable line, so the default (osu!standard) remains.
    let text = valid.replace("Mode: 0", "Mode: not-a-mode");
    let map = load(text.as_bytes()).expect("an invalid Mode line is ignored");
    assert_eq!(map.objects.len(), 4);
    assert_sane(&map, "invalid mode");
}

#[test]
fn every_prefix_of_a_valid_map_is_rejected_or_still_sane() {
    let valid = valid_map();
    let bytes = valid.as_bytes();
    let mut cuts: Vec<usize> = (0..=bytes.len()).step_by(13).collect();
    for line in valid.split_inclusive('\n') {
        let start = line.as_ptr() as usize - bytes.as_ptr() as usize;
        for cut in [start, start + line.len().saturating_sub(1), start + line.len()] {
            if cut <= bytes.len() {
                cuts.push(cut);
            }
        }
    }
    cuts.extend([bytes.len().saturating_sub(1), bytes.len()]);
    cuts.sort_unstable();
    cuts.dedup();
    assert!(cuts.len() <= bytes.len() + 1, "cuts stay bounded by the input length");

    for cut in cuts {
        let prefix = &bytes[..cut];
        if let Ok(map) = load(prefix) {
            assert_sane(&map, &format!("prefix cut at {cut}"));
        }
    }
    assert_eq!(load(bytes).expect("full map loads").objects.len(), 4);
}

#[test]
fn malformed_encodings_and_truncated_utf16_stay_bounded() {
    let valid = valid_map();

    for little_endian in [true, false] {
        let encoded = utf16(&valid, little_endian);
        let map = load(&encoded).unwrap_or_else(|e| panic!("utf16 {little_endian}: {e}"));
        assert_eq!(map.objects.len(), 4, "utf16 little={little_endian}");
        assert_sane(&map, "utf16 map");

        for remove in [1usize, 2, 3, 17] {
            let cut = encoded.len().saturating_sub(remove);
            if let Ok(map) = load(&encoded[..cut]) {
                assert_sane(&map, "truncated utf16");
            }
        }
    }

    // Invalid bytes inside a metadata value become the replacement character, not an error.
    let mut with_invalid_title = valid.clone().into_bytes();
    let pos = valid.find("Synthetic Map").expect("title in base map");
    with_invalid_title.splice(pos..pos + "Synthetic Map".len(), [0xC3, 0x28]);
    let map = load(&with_invalid_title).expect("invalid UTF-8 in metadata is decoded lossily");
    assert_eq!(map.objects.len(), 4);
    assert!(map.metadata.title.contains('\u{FFFD}'), "title was {:?}", map.metadata.title);
    assert_sane(&map, "invalid metadata byte");
}

#[test]
fn malformed_timing_lines_are_skipped_and_control_points_stay_safe() {
    let malformed_timing = [
        "not a timing point",
        "abc,500,4,1,0,100,1,0",
        "0,abc,4,1,0,100,1,0",
        "0,500,abc,1,0,100,1,0",
        "0,500,-4,1,0,100,1,0",
        "0,500,,1,0,100,1,0",
        "0,500,4,abc,0,100,1,0",
        "0,500,4,1,abc,100,1,0",
        "0,500,4,1,0,abc,1,0",
        "0,500,4,1,0,100,,0",
        "0,500,4,1,0,100,1,abc",
        "0,NaN,4,1,0,100,1,0",
        "0,1e999,4,1,0,100,1,0",
        "NaN,500,4,1,0,100,1,0",
    ];
    let mut timing = vec!["0,500,4,1,0,100,1,0"];
    timing.extend_from_slice(&malformed_timing);
    // A NaN beat length on an inherited line disables ticks instead of failing the map.
    timing.push("1000,NaN,4,1,0,70,0,0");

    let text = synthetic_map(&timing, &["100,100,1000,1,0"]);
    let map = load(text.as_bytes()).expect("bad timing lines are skipped like lazer");
    assert_eq!(map.objects.len(), 1);
    assert_eq!(map.control_points.timing_points().len(), 1);
    assert_eq!(map.control_points.timing_points()[0].beat_length, 500.0);
    assert!(!map.control_points.difficulty_point_at(1000.0).generate_ticks);
    assert_sane(&map, "malformed timing");
}

#[test]
fn malformed_hit_object_lines_are_skipped_without_corrupting_valid_ones() {
    let malformed_objects = [
        "1,2,3",
        "abc,100,1100,1,0",
        "100,100,NaN,1,0",
        "100,100,1200,0,0",
        "100,100,1300,2,0,L|200:100,999999,100",
        "100,100,1400,2,0,L|200:100",
        "100,100,1500,2,0,L|100:100|,1,100",
        "256,192,1600,12,0",
        "131073,100,1700,1,0",
        "100,NaN,1800,1,0",
        "100,100,1900,1,0,0",
        "100,100,1950,1,999999999999999",
    ];
    let mut objects = vec!["100,100,1000,1,0"];
    objects.extend_from_slice(&malformed_objects);
    objects.extend_from_slice(&[
        "200,200,2000,2,0,L|300:200,1,100",
        "256,192,3000,8,0,4000",
        "100,100,4500,1,0 // trailing comment",
    ]);

    let text = synthetic_map(&["0,500,4,1,0,100,1,0"], &objects);
    let map = load(text.as_bytes()).expect("bad hit objects are skipped like lazer");
    assert_eq!(map.objects.len(), 4);
    assert_eq!(
        map.objects.iter().map(|o| (o.start_time, o.is_spinner(), o.as_slider().is_some())).collect::<Vec<_>>(),
        vec![
            (1000.0, false, false),
            (2000.0, false, true),
            (3000.0, true, false),
            (4500.0, false, false),
        ]
    );
    assert_sane(&map, "malformed objects");
}

#[test]
fn bounded_line_mutations_never_panic_and_keep_valid_invariants() {
    let valid = valid_map();
    let lines: Vec<&str> = valid.lines().collect();
    let replacements = ["", "@", "[", ",", "NaN", "0,NaN"];
    let mut loaded = 0usize;
    let mut refused = 0usize;
    let mut generated = 0usize;

    for index in 1..lines.len() {
        for replacement in replacements {
            let mut mutated = lines.clone();
            mutated[index] = replacement;
            let text = mutated.join("\n");
            generated += 1;
            match load(text.as_bytes()) {
                Ok(map) => {
                    assert_eq!(map.format_version, 14, "line {index} replaced with {replacement:?}");
                    assert_sane(&map, &format!("line {index} replacement {replacement:?}"));
                    loaded += 1;
                }
                Err(_) => refused += 1,
            }
        }
        let line = lines[index];
        if !line.is_empty() {
            let mut mutated = lines.clone();
            let half = &line[..line.len() / 2];
            mutated[index] = half;
            generated += 1;
            match load(mutated.join("\n").as_bytes()) {
                Ok(map) => {
                    assert!(map.format_version == 14, "line {index} truncated to {half:?}");
                    assert_sane(&map, &format!("line {index} truncated to {half:?}"));
                    loaded += 1;
                }
                Err(_) => refused += 1,
            }
        }
    }

    assert_eq!(loaded + refused, generated, "every generated variant was checked");
    assert!(generated >= 100, "the mutation corpus stays bounded but non-trivial: {generated}");
    assert!(loaded > 0, "the mutation corpus should still load some maps");
}
