//! Malformed-input regression tests for `skin.ini` parsing (`osu_skin::SkinConfig` and `Skin::from_files`).
//!
//! All inputs are small, synthetic byte strings: truncated files, BOM/encoding edges, broken lines,
//! malformed colours, numbers and section headers. The parser returns a `SkinConfig` rather than an error,
//! so the checks are "never panics, drops only the bad entry and keeps valid defaults / later entries".

use osu_skin::{Colour, FileSet, Skin, SkinConfig, SkinOptions, DEFAULT_COMBO_COLOURS};

const VALID_INI: &str = "[General]\n\
Name: Synthetic Skin\n\
Author: Tester\n\
Version: 2.5\n\
CursorRotate: 0\n\
HitCircleOverlap: -2\n\
\n\
[Colours]\n\
Combo1: 10,20,30\n\
Combo2: 40,50,60\n\
SliderBorder: 255,255,255\n\
\n\
[Fonts]\n\
HitCirclePrefix: numbers\n";

fn assert_same_config(label: &str, a: &SkinConfig, b: &SkinConfig) {
    assert_eq!(a.name, b.name, "{label}: name");
    assert_eq!(a.author, b.author, "{label}: author");
    assert_eq!(a.legacy_version, b.legacy_version, "{label}: version");
    assert_eq!(a.is_latest_version, b.is_latest_version, "{label}: latest flag");
    assert_eq!(a.custom_combo_colours, b.custom_combo_colours, "{label}: combo colours");
    assert_eq!(a.custom_colours, b.custom_colours, "{label}: named colours");
    assert_eq!(a.values, b.values, "{label}: values");
    assert_eq!(a.allow_default_combo_colours, b.allow_default_combo_colours, "{label}: fallback flag");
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

fn utf32(text: &str, little_endian: bool) -> Vec<u8> {
    let mut out = if little_endian { vec![0xFF, 0xFE, 0, 0] } else { vec![0, 0, 0xFE, 0xFF] };
    for c in text.chars() {
        let v = c as u32;
        if little_endian {
            out.extend_from_slice(&v.to_le_bytes());
        } else {
            out.extend_from_slice(&v.to_be_bytes());
        }
    }
    out
}

#[test]
fn a_small_valid_config_parses_as_expected() {
    let c = SkinConfig::parse(VALID_INI.as_bytes());
    assert_eq!(c.name.as_deref(), Some("Synthetic Skin"));
    assert_eq!(c.author.as_deref(), Some("Tester"));
    assert_eq!(c.version(), 2.5);
    assert!(!c.is_latest_version);
    assert_eq!(c.cursor_rotate(), Some(false));
    assert_eq!(c.hit_circle_overlap(), Some(-2.0));
    assert_eq!(
        c.custom_combo_colours,
        vec![Colour::new(10, 20, 30, 255), Colour::new(40, 50, 60, 255)]
    );
    assert_eq!(c.combo_colour(0), Some(Colour::new(10, 20, 30, 255)));
    assert_eq!(c.combo_colour(3), Some(Colour::new(40, 50, 60, 255)));
    assert_eq!(c.slider_border(), Some(Colour::WHITE));
    assert_eq!(c.hit_circle_prefix(), Some("numbers"));
}

#[test]
fn empty_and_bom_only_inputs_fall_back_to_template_defaults() {
    let cases: [(&str, Vec<u8>); 10] = [
        ("empty", vec![]),
        ("whitespace", b"\n\r\n\t \r".to_vec()),
        ("utf8 bom spaces", b"\xEF\xBB\xBF  \n".to_vec()),
        ("comment only", b"// just a comment\n".to_vec()),
        ("utf8 bom only", b"\xEF\xBB\xBF".to_vec()),
        ("utf16le bom only", vec![0xFF, 0xFE]),
        ("utf16be bom only", vec![0xFE, 0xFF]),
        ("utf16le bom odd byte", vec![0xFF, 0xFE, 0x00]),
        ("utf32le bom only", vec![0xFF, 0xFE, 0, 0]),
        ("utf32be bom only", vec![0, 0, 0xFE, 0xFF]),
    ];
    for (name, bytes) in cases {
        let c = SkinConfig::parse(&bytes);
        assert_eq!(c.name, None, "{name}");
        assert_eq!(c.author, None, "{name}");
        assert_eq!(c.legacy_version, Some(1.0), "{name}");
        assert_eq!(c.version(), 1.0, "{name}");
        assert!(!c.is_latest_version, "{name}");
        assert!(c.custom_combo_colours.is_empty(), "{name}");
        assert!(c.custom_colours.is_empty(), "{name}");
        assert!(c.values.is_empty(), "{name}");
        assert_eq!(c.combo_colours(), Some(&DEFAULT_COMBO_COLOURS[..]), "{name}");
    }
    // The no-file constructor remains the latest template.
    let latest = SkinConfig::latest();
    assert_eq!(latest.version(), 2.7);
    assert!(latest.is_latest_version);
}

#[test]
fn every_byte_prefix_and_complete_line_prefix_is_safe() {
    let bytes = VALID_INI.as_bytes();
    assert!(bytes.is_ascii());
    for cut in 0..=bytes.len() {
        let c = SkinConfig::parse(&bytes[..cut]);
        assert!(c.version().is_finite() && c.version() > 0.0, "cut {cut}: version {}", c.version());
        assert!(c.custom_combo_colours.len() <= 2, "cut {cut}: too many combo colours");
        assert!(c.custom_colours.len() <= 1, "cut {cut}: too many named colours");
        assert!(c.combo_colours().is_some(), "cut {cut}: no combo colours");
    }

    let lines: Vec<&str> = VALID_INI.lines().collect();
    for count in 0..=lines.len() {
        let text = lines[..count].join("\n");
        let c = SkinConfig::parse(text.as_bytes());
        if count >= 2 {
            assert_eq!(c.name.as_deref(), Some("Synthetic Skin"), "after {count} lines");
        }
        if count >= 3 {
            assert_eq!(c.author.as_deref(), Some("Tester"), "after {count} lines");
        }
        if count >= 4 {
            assert_eq!(c.version(), 2.5, "after {count} lines");
        }
        assert_eq!(c.custom_combo_colours.len(), count.saturating_sub(8).min(2), "after {count} lines");
        if count >= 11 {
            assert_eq!(c.slider_border(), Some(Colour::WHITE), "after {count} lines");
        }
        if count >= 14 {
            assert_eq!(c.hit_circle_prefix(), Some("numbers"), "after {count} lines");
        }
    }
}

#[test]
fn line_endings_and_unicode_encodings_parse_the_same_config() {
    let base = SkinConfig::parse(VALID_INI.as_bytes());
    let variants: [(&str, Vec<u8>); 10] = [
        ("crlf", VALID_INI.replace('\n', "\r\n").into_bytes()),
        ("cr", VALID_INI.replace('\n', "\r").into_bytes()),
        ("mixed", VALID_INI.replace("\n\n", "\r\n\r").into_bytes()),
        ("no trailing newline", VALID_INI.strip_suffix('\n').unwrap().as_bytes().to_vec()),
        ("utf8 bom", [b"\xEF\xBB\xBF".as_slice(), VALID_INI.as_bytes()].concat()),
        ("utf16le", utf16(VALID_INI, true)),
        ("utf16be", utf16(VALID_INI, false)),
        ("utf16le odd trailing byte", utf16(VALID_INI, true).into_iter().chain([0x41]).collect()),
        ("utf32le", utf32(VALID_INI, true)),
        ("utf32be", utf32(VALID_INI, false)),
    ];
    for (name, bytes) in variants {
        let c = SkinConfig::parse(&bytes);
        assert_same_config(name, &c, &base);
    }
}

#[test]
fn invalid_utf8_control_bytes_and_long_lines_are_contained() {
    let c = SkinConfig::parse(b"[General]\nName: bad \xFF byte\nCursorRotate: 0\n[Colours]\nCombo1: 1,2,3\n");
    assert_eq!(c.name.as_deref(), Some("bad \u{FFFD} byte"));
    assert_eq!(c.cursor_rotate(), Some(false));
    assert_eq!(c.custom_combo_colours, vec![Colour::new(1, 2, 3, 255)]);

    let c = SkinConfig::parse(b"[General]\nName: a\0b\nCursorRotate: 1\n");
    assert_eq!(c.name.as_deref(), Some("a\0b"));
    assert_eq!(c.cursor_rotate(), Some(true));

    let long = "x".repeat(4096);
    let c = SkinConfig::parse(format!("[General]\nHitCirclePrefix: {long}\nCursorRotate: 1\n").as_bytes());
    assert_eq!(c.hit_circle_prefix(), Some(long.as_str()));
    assert_eq!(c.cursor_rotate(), Some(true));

    // A NUL in a line ending is ordinary text on the next line, not a missing value or a panic.
    let c = SkinConfig::parse(b"[General]\r\0Name: x\r\0CursorRotate: 1\r");
    assert_eq!(c.name, None);
    assert_eq!(c.cursor_rotate(), None);
    assert_eq!(c.version(), 1.0);

    // A truncated UTF-16 code unit becomes the replacement character instead of panicking.
    let c = SkinConfig::parse(b"\xFF\xFE[\x00G\x00e\x00n\x00e\x00r\x00a\x00l\x00]\x00\n\x00N\x00a\x00m\x00e\x00:\x00 \x00\x00\xD8\n\x00");
    assert!(c.name.is_some());
}

#[test]
fn malformed_section_headers_keep_the_current_section() {
    let text = "[General]\n\
Name: First\n\
[Unclosed\n\
Name: Second\n\
[]\n\
Name: Third\n\
[Colours\n\
Combo1: 1,2,3\n\
[Colours]\n\
Combo1: 4,5,6\n\
Bad: 1,2\n\
\n\
[99]\n\
Hidden: value\n\
[General]\n\
CursorRotate: 0\n";
    let c = SkinConfig::parse(text.as_bytes());
    assert_eq!(c.name.as_deref(), Some("Third"));
    assert_eq!(c.cursor_rotate(), Some(false));
    // `[Unclosed`, `[]` and `[Colours` are not headers, so they stay lines of the current section.
    assert_eq!(c.get_string("[Unclosed"), Some(""));
    assert_eq!(c.get_string("[Colours"), Some(""));
    assert_eq!(c.get_string("Combo1"), Some("1,2,3"));
    assert!(c.colour("Combo1").is_none());
    // Only the real [Colours] section contributes colours; its malformed line is dropped.
    assert_eq!(c.custom_combo_colours, vec![Colour::new(4, 5, 6, 255)]);
    assert_eq!(c.colour("Bad"), None);
    // Unknown numeric section is not [General]; its keys still land in the flat dictionary.
    assert_eq!(c.get_string("Hidden"), Some("value"));
}

#[test]
fn malformed_colours_are_dropped_and_later_valid_ones_survive() {
    let text = "[Colours]\n\
Combo1: 10, 20, 30\n\
Combo2: 1,2\n\
Combo3: 1,2,3,4,5\n\
Combo4: 256,0,0\n\
Combo5: -1,0,0\n\
Combo6: 1,2,99999999999999999999\n\
Combo7: a,b,c\n\
Combo8: 1,,3\n\
Combo9: 9,9,9\n\
Combo0: 8,8,8\n\
ComboX: 7,7,7\n\
Combo2: 40,50,60\n\
SliderBorder: 255, 255, 255\n\
SliderTrackOverride: 1,2,3,4\n\
Bad1: 1,2,3,4,5\n\
\n\
[CatchTheBeat]\n\
HyperDash: 1,2,3,200\n\
BadAlpha: 1,2,3,256\n\
BadAlphaNeg: 1,2,3,-1\n\
BadShort: 1,2\n\
";
    let c = SkinConfig::parse(text.as_bytes());
    assert_eq!(
        c.custom_combo_colours,
        vec![Colour::new(10, 20, 30, 255), Colour::new(40, 50, 60, 255)]
    );
    assert_eq!(
        c.combo_colours(),
        Some(&[Colour::new(10, 20, 30, 255), Colour::new(40, 50, 60, 255)][..])
    );
    assert_eq!(c.combo_colour(4), Some(Colour::new(10, 20, 30, 255)));
    assert_eq!(c.slider_border(), Some(Colour::WHITE));
    // Outside [CatchTheBeat] the fourth component is ignored (alpha stays 255).
    assert_eq!(c.slider_track_override(), Some(Colour::new(1, 2, 3, 255)));
    // Out-of-range Combo names are ordinary named colours, not combo colours.
    assert_eq!(c.colour("Combo9"), Some(Colour::new(9, 9, 9, 255)));
    assert_eq!(c.colour("Combo0"), Some(Colour::new(8, 8, 8, 255)));
    assert_eq!(c.colour("ComboX"), Some(Colour::new(7, 7, 7, 255)));
    for bad in ["Combo2", "Combo3", "Combo4", "Combo5", "Combo6", "Combo7", "Combo8", "Bad1"] {
        // The later valid Combo2 is in the combo list; the rest never enter either table.
        assert_eq!(c.colour(bad), None, "{bad}");
    }
    assert!(c.custom_combo_colours.iter().all(|col| col.a == 255));
    assert_eq!(c.colour("HyperDash"), Some(Colour::new(1, 2, 3, 200)));
    assert_eq!(c.colour("BadAlpha"), None);
    assert_eq!(c.colour("BadAlphaNeg"), None);
    assert_eq!(c.colour("BadShort"), None);
}

#[test]
fn malformed_booleans_numbers_and_versions_fall_back_safely() {
    let text = "[General]\n\
BoolJunk: maybe\n\
BoolDot: 1.0\n\
BoolEmpty:\n\
BoolComma: 2,0\n\
BoolYes: yes\n\
IntOverflow: 2147483648\n\
IntUnderflow: -2147483649\n\
IntSpacedSign: - 1\n\
IntUnderscore: 1_000\n\
IntHex: 0x10\n\
IntFloat: 1.5\n\
FloatE: 1e\n\
FloatEPlus: 1e+\n\
FloatDots: 1..2\n\
FloatDoubleMinus: --1\n\
FloatDot: .\n\
FloatEmpty:\n\
AnimationFramerate: 2147483648\n\
HitCircleOverlap: 1e+\n\
ScoreOverlap: nope\n\
Version: 2.5.1\n";
    let c = SkinConfig::parse(text.as_bytes());
    for key in ["BoolJunk", "BoolDot", "BoolEmpty", "BoolComma", "BoolYes", "IntFloat"] {
        assert_eq!(c.get_bool(key), None, "{key}");
    }
    for key in [
        "IntOverflow",
        "IntUnderflow",
        "IntSpacedSign",
        "IntUnderscore",
        "IntHex",
        "IntFloat",
        "AnimationFramerate",
    ] {
        assert_eq!(c.get_i32(key), None, "{key}");
    }
    for key in [
        "FloatE",
        "FloatEPlus",
        "FloatDots",
        "FloatDoubleMinus",
        "FloatDot",
        "FloatEmpty",
        "HitCircleOverlap",
        "ScoreOverlap",
        "BoolJunk",
    ] {
        assert_eq!(c.get_f32(key), None, "{key}");
    }
    assert_eq!(c.animation_framerate(), None);
    assert_eq!(c.hit_circle_overlap(), None);
    assert_eq!(c.score_overlap(), None);
    assert_eq!(c.version(), 1.0);
    assert_eq!(c.get_string("Version"), None);

    for bad in ["2.5.1", "+2.5", "1e2", ".", "2,5", "abc", "", "Latest"] {
        let c = SkinConfig::parse(format!("[General]\nVersion: {bad}\n").as_bytes());
        assert_eq!(c.version(), 1.0, "Version: {bad:?}");
        assert!(!c.is_latest_version, "Version: {bad:?}");
        assert_eq!(c.get_string("Version"), None, "Version: {bad:?}");
    }
    // A later valid version still applies after a bad one; a later bad one keeps the earlier value.
    assert_eq!(SkinConfig::parse(b"[General]\nVersion: bad\nVersion: 2.5\n").version(), 2.5);
    assert_eq!(SkinConfig::parse(b"[General]\nVersion: 2.5\nVersion: bad\n").version(), 2.5);
    let latest = SkinConfig::parse(b"[General]\nVersion: latest\n");
    assert_eq!(latest.version(), 2.7);
    assert!(latest.is_latest_version);
}

#[test]
fn malformed_skin_ini_through_skin_from_files_is_handled() {
    let mut files = FileSet::new();
    files.insert_memory(
        "skin.ini",
        b"[General]\nName: bad \xFF byte\nVersion: bogus\nCursorRotate: notabool\n\
          [Colours]\nCombo1: 1,2\nSliderBorder: 300,0,0\n[Unclosed\nStillGeneral: 1\n"
            .to_vec(),
    );
    let skin = Skin::from_files("malformed", files, SkinOptions::default()).expect("a malformed skin.ini does not fail the skin");
    let config = skin.config();
    assert_eq!(config.name.as_deref(), Some("bad \u{FFFD} byte"));
    assert_eq!(config.version(), 1.0);
    assert_eq!(config.cursor_rotate(), None);
    assert!(config.custom_combo_colours.is_empty());
    assert_eq!(config.slider_border(), None);
    assert_eq!(config.combo_colours(), Some(&DEFAULT_COMBO_COLOURS[..]));

    let mut no_fallback_files = FileSet::new();
    no_fallback_files.insert_memory("skin.ini", b"[Colours]\nCombo1: 1,2\nBad: 999,0,0\n".to_vec());
    let options = SkinOptions { allow_default_combo_colours: false, ..SkinOptions::default() };
    let skin = Skin::from_files("beatmap", no_fallback_files, options).expect("malformed beatmap skin config loads");
    assert_eq!(skin.config().combo_colours(), None);
    assert_eq!(skin.config().combo_colour(0), None);
    assert!(skin.config().custom_combo_colours.is_empty());
}
