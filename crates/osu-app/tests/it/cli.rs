//! The public command-line parser, including file arguments passed as raw OS strings.
use osu_app::args::{parse, parse_os, Args};
use std::path::PathBuf;

fn parse_words(s: &str) -> Result<Args, String> {
    parse(s.split_whitespace().map(String::from))
}

#[test]
fn screen_pictures_need_a_map_a_folder_and_times() {
    let a = parse_words("--screen results --osu m.osu --png-dir out --times 0,4").unwrap();
    assert_eq!(a.screen.as_deref(), Some("results"));
    assert!(a.offscreen() && a.fixture_times == [0.0, 4.0]);
    assert!(parse_words("--screen results --osu m.osu --png-dir out").is_err());
    assert!(parse_words("--screen toolbar --osu m.osu --png-dir out --times 0").is_err());
}

#[test]
fn a_command_line_fps_cap_survives_an_options_change() {
    let cli = parse_words("song --fps-cap 144").unwrap();
    assert_eq!(cli.cap_after_settings(Some(60.0)), Some(144.0));
    let none = parse_words("song").unwrap();
    assert_eq!(none.cap_after_settings(Some(60.0)), Some(60.0));
    assert_eq!(none.cap_after_settings(None), None);
}

#[test]
fn rate_is_the_mods_rate() {
    assert_eq!(parse_words("song --rate 0.75").unwrap().mods.rate, 0.75);
    assert_eq!(parse_words("song --mods DT").unwrap().mods.rate, 1.5);
    assert_eq!(parse_words("song --mods DT --rate 1.5").unwrap().mods.rate, 1.5);
    assert!(parse_words("song --mods DT --rate 1.2").is_err(), "two different speeds");
}

#[test]
fn nightcore_and_daycore_get_the_nightcore_flag_and_rate() {
    for (code, rate, play_code) in [
        ("NC", 1.5, "NC"),
        ("NC:SpeedChange=1.3", 1.3, "NC"),
        ("DC", 0.75, "DC"),
        ("DC:SpeedChange=0.8", 0.8, "DC"),
    ] {
        let a = parse_words(&format!("song --mods {code}")).unwrap();
        assert!(a.extras.nightcore, "{code}");
        assert_eq!(a.mods.rate, rate, "{code}");
        assert_eq!(a.extras.play_codes(&a.mods), vec![play_code], "{code}");
    }
    let a = parse_words("song --mods HD+FL+NF+NC").unwrap();
    assert!(a.extras.nightcore && a.extras.no_fail && a.extras.flashlight.is_some());
    assert!(a.mods.hidden && a.mods.no_fail && a.mods.flashlight.is_some());
    assert_eq!(a.mods.rate, 1.5);
    let a = parse_words("song --mods NC --rate 1.5").unwrap();
    assert!(a.extras.nightcore);
    assert_eq!(a.mods.rate, 1.5);
    let a = parse_words("song --mods DC --rate 0.75").unwrap();
    assert!(a.extras.nightcore);
    assert_eq!(a.mods.rate, 0.75);
    let a = parse_words("song --mods NC:SpeedChange=1.3 --rate 1.3").unwrap();
    assert!(a.extras.nightcore);
    assert_eq!(a.mods.rate, 1.3);
    assert!(parse_words("song --mods NC --rate 1.2").is_err(), "two different speeds");
    assert!(parse_words("song --mods DC --rate 0.8").is_err(), "two different speeds");
    assert!(parse_words("song --mods NC --rate 1.0").is_err(), "two different speeds");
}

#[test]
fn practice_reports_require_an_explicit_map_and_primary_recording() {
    for bad in ["--compare a.osr", "--practice-report a.osr", "--osu m.osu --practice-report a.osr --list"] {
        assert!(parse_words(bad).is_err());
    }
    let args = parse_words("--osu m.osu --practice-report a.osr --compare b.osr").unwrap();
    assert_eq!(args.practice_report.unwrap(), PathBuf::from("a.osr"));
    assert_eq!(args.compare.unwrap(), PathBuf::from("b.osr"));
}

#[test]
fn numbers_must_be_finite_and_the_rate_in_range() {
    for bad in ["NaN", "nan", "inf", "-inf", "0", "-1", "0.1", "9"] {
        assert!(parse_words(&format!("song --rate {bad}")).is_err(), "--rate {bad} is refused");
    }
    assert!(parse_words("song --offset NaN").is_err());
    assert!(parse_words("song --start-at inf").is_err());
    for bad in ["--loop 1,NaN", "--loop -inf,5", "--loop 0,inf", "--loop-lead-in -1", "--loop-lead-in NaN"] {
        assert!(parse_words(bad).is_err(), "{bad}");
    }
    assert_eq!(parse_words("--loop-lead-in 0").unwrap().loop_lead_in, Some(0.0));
}

#[test]
fn stats_and_display_flags() {
    assert!(!parse_words("song").unwrap().stats);
    assert!(parse_words("song --stats").unwrap().stats);
    assert_eq!(parse_words("song --display fullscreen").unwrap().display, Some(osu_app::settings::DisplayMode::Fullscreen));
    assert!(parse_words("song --display huge").is_err());
}

#[test]
fn backend_flag_selects_preference() {
    assert_eq!(parse_words("song").unwrap().backend, osu_render::BackendPreference::Auto);
    assert_eq!(parse_words("song --backend dx12").unwrap().backend, osu_render::BackendPreference::Dx12);
    assert_eq!(parse_words("song --backend vulkan").unwrap().backend, osu_render::BackendPreference::Vulkan);
    assert_eq!(parse_words("song --backend auto").unwrap().backend, osu_render::BackendPreference::Auto);
    assert!(parse_words("song --backend metal").is_err());
}

/// A non-UTF-8 word (a file name with arbitrary bytes, or with unpaired UTF-16 units on Windows) is a
/// file word: kept losslessly as a path, never panicking `args_os` callers or joining the search words;
/// a non-UTF-8 flag value that must be text is an error, and a path-valued flag takes its value whole.
#[test]
fn a_non_unicode_word_is_a_file_word() {
    #[cfg(windows)]
    use std::os::windows::ffi::OsStringExt;
    #[cfg(unix)]
    let raw = {
        use std::os::unix::ffi::OsStringExt;
        let mut v = b"bad".to_vec();
        v.push(0xff);
        v.extend(b"name.osz");
        std::ffi::OsString::from_vec(v)
    };
    #[cfg(windows)]
    let raw = std::ffi::OsString::from_wide(&[0x62, 0x61, 0x64, 0xD800, 0x2E, 0x6F, 0x73, 0x7A]);
    #[cfg(not(any(windows, unix)))]
    let raw = std::ffi::OsString::from("song");
    let a = parse_os([std::ffi::OsString::from("song"), raw.clone(), std::ffi::OsString::from("--osu"), raw.clone()].into_iter()).unwrap();
    assert_eq!(a.words, ["song"], "the text word is a search word");
    assert_eq!(a.file_words, [PathBuf::from(&raw)], "the non-UTF-8 word is the file, intact");
    assert_eq!(a.osu.as_deref(), Some(std::path::Path::new(&raw)), "a path flag takes its value whole");
    #[cfg(any(windows, unix))]
    assert!(parse_os([std::ffi::OsString::from("--rate"), raw].into_iter()).is_err(), "a number that is not text is refused");
}

#[test]
fn audio_wav_needs_a_map_and_an_end() {
    let a = parse_words("--osu m.osu --audio-wav out.wav --audio-music m.mp3 --to 5000 --audio-step 2").unwrap();
    assert_eq!((a.audio_wav.as_deref(), a.audio_music.as_deref(), a.to, a.audio_step), (Some(std::path::Path::new("out.wav")), Some(std::path::Path::new("m.mp3")), 5000.0, 2.0));
    assert!(a.offscreen(), "no window opens");
    assert_eq!(parse_words("--osu m.osu --audio-wav out.wav --to 5000").unwrap().audio_step, 1.0);
    assert!(parse_words("--osu m.osu --audio-wav out.wav").is_err(), "no end");
    assert!(parse_words("--audio-wav out.wav --to 5000 song").is_err(), "no map file");
    assert!(parse_words("--osu m.osu --audio-wav out.wav --to 5000 --audio-step 0").is_err());
}
