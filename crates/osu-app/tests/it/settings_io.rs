//! Public settings file format, migrations, error recovery and precedence over defaults.
use osu_app::settings::*;
use serde_json::json;
use std::path::{Path, PathBuf};

#[test]
fn the_overlay_settings_survive_the_file() {
    let s = Settings {
        menu_cursor_size: 1.8,
        hold_delay: 350.0,
        menu_voice: false,
        song_select_blur: false,
        show_converted_beatmaps: false,
        song_select_collection_filter: "11111111-2222-3333-4444-555555555555".into(),
        display_stars_minimum: 3.4,
        display_stars_maximum: 6.7,
        true_random: true,
        classic_score: true,
        positional: Some(0.6),
        beatmap_hitsounds: Some(false),
        first_combo_break: Some(false),
        ..Settings::default()
    };
    let back = Settings::from_json(&s.to_json(), &Settings::default());
    assert_eq!((back.menu_cursor_size, back.hold_delay, back.positional), (1.8, 350.0, Some(0.6)));
    assert!(!back.menu_voice && !back.song_select_blur && back.true_random && back.classic_score);
    assert!(!back.show_converted_beatmaps);
    assert_eq!(back.song_select_collection_filter, "11111111-2222-3333-4444-555555555555");
    assert_eq!((back.display_stars_minimum, back.display_stars_maximum), (3.4, 6.7));
    assert_eq!(s.to_json()["score_display_mode"], "Classic");
    assert_eq!((back.beatmap_hitsounds, back.first_combo_break), (Some(false), Some(false)));
    // a file without them (written by an older build) keeps the defaults; `null` means lazer's value
    let old = Settings::from_json(&serde_json::json!({"volume_master": 0.5}), &Settings::default());
    assert_eq!((old.menu_cursor_size, old.hold_delay, old.positional, old.menu_voice), (1.0, 200.0, None, true));
    assert!(!old.classic_score, "lazer's default is Standardised");
    // out-of-range values are clamped
    let wild = Settings::from_json(&serde_json::json!({"menu_cursor_size": 9.0, "ui_hold_activation_delay": -5.0}), &Settings::default());
    assert_eq!((wild.menu_cursor_size, wild.hold_delay), (2.0, 0.0));
}

/// lazer: `OsuGame.GetFrameworkConfigDefaults` sets `VolumeUniversal`, `VolumeMusic` and `VolumeEffect` to 0.6, and
/// `OsuConfigManager.InitialiseDefaults` sets `HitsoundVolume` to 0.6.
#[test]
fn volume_defaults_are_lazers() {
    let d = Settings::default();
    assert_eq!((d.master, d.music, d.hitsound, d.sample), (0.6, 0.6, 0.6, 0.6));
    // Only the defaults change: a saved value stays as it is.
    let old = Settings::from_json(&json!({"volume_master": 0.5, "volume_music": 0.4, "volume_hitsound": 0.3, "volume_sample": 0.2}), &d);
    assert_eq!((old.master, old.music, old.hitsound, old.sample), (0.5, 0.4, 0.3, 0.2));
}

/// lazer: `OsuConfigManager.InitialiseDefaults` defaults `SongSelectSortingMode` to `SortMode.Title` and
/// `SongSelectGroupMode` to `GroupMode.None`; the stored numbers are the enums' ordinals.
#[test]
fn song_select_sort_and_group_modes_default_and_round_trip() {
    let d = Settings::default();
    assert_eq!((d.song_select_sorting_mode, d.song_select_group_mode), (10, 0));
    let s = Settings { song_select_sorting_mode: 6, song_select_group_mode: 4, ..Settings::default() };
    let back = Settings::from_json(&s.to_json(), &Settings::default());
    assert_eq!((back.song_select_sorting_mode, back.song_select_group_mode), (6, 4));
    // A file without them keeps the defaults; out-of-range numbers clamp to the enums' ranges.
    let old = Settings::from_json(&json!({"song_select_sorting_mode": 99, "song_select_group_mode": 99}), &d);
    assert_eq!((old.song_select_sorting_mode, old.song_select_group_mode), (10, 16));
}

#[test]
fn json_round_trip() {
    let s = Settings {
        offset_ms: -12.5,
        skin: Some("My skin".into()),
        frame_limit: FrameLimit::Fps(480),
        display: DisplayMode::Windowed,
        key_left: KeyBinding { scan: 0x1E, label: "A".into() },
        raw_input: false,
        disable_mouse_buttons: false,
        ..Settings::default()
    };
    assert_eq!(Settings::from_json(&s.to_json(), &Settings::default()), s);
}

/// The intro flash dims by default, and each choice survives a save and load under its name.
#[test]
fn intro_flash_defaults_to_dimmed_and_round_trips() {
    assert_eq!(Settings::default().intro_flash, 1);
    assert_eq!(Settings::default().to_json()["intro_flash"], "Dimmed");
    for (i, name) in ["Full", "Dimmed", "Off"].iter().enumerate() {
        let s = Settings { intro_flash: i as u8, ..Settings::default() };
        assert_eq!(s.to_json()["intro_flash"], *name);
        assert_eq!(Settings::from_json(&s.to_json(), &Settings::default()), s);
    }
}

/// The gameplay settings of lazer's defaults (cursor rotation, red fade, no border, map colours, no hold) and a file with them changed.
#[test]
fn gameplay_settings_default_and_round_trip() {
    let d = Settings::default();
    assert_eq!((d.cursor_rotation, d.fade_playfield, d.playfield_border, d.require_hold, d.beatmap_colours), (true, true, 0, false, true));
    let s = Settings { cursor_rotation: false, fade_playfield: false, playfield_border: 2, require_hold: true, beatmap_colours: false, ..Settings::default() };
    assert_eq!(Settings::from_json(&s.to_json(), &Settings::default()), s);
    let named = Settings::from_json(&serde_json::json!({"playfield_border_style": "corners"}), &Settings::default());
    assert_eq!(named.playfield_border, 1);
}

#[test]
fn stable_rules_default_on_and_round_trip() {
    assert!(Settings::default().stable_rules);
    let s = Settings { presentation: Presentation::Stable, stable_rules: false, ..Settings::default() };
    let back = Settings::from_json(&s.to_json(), &Settings::default());
    assert!(!back.stable_rules && back.presentation == Presentation::Stable);
    // a file without the field (written by an older build) keeps the default, on
    let old = Settings::from_json(&json!({"presentation": "stable"}), &Settings::default());
    assert!(old.stable_rules);
    let on = Settings::from_json(&Settings::default().to_json(), &Settings::default());
    assert!(on.stable_rules);
}

#[test]
fn an_old_file_without_the_choices_loads_as_lazer() {
    let out = tempfile::tempdir().unwrap();
    let file = out.path().join("settings.json");
    std::fs::write(&file, r#"{"schema": 2, "volume_master": 0.3}"#).unwrap();
    let s = load_from(&file, None, None);
    assert_eq!((s.presentation, s.controls), (Presentation::Lazer, Controls::Lazer));
    assert_eq!(s.master, 0.3);
    // An unknown value keeps the default too.
    let v = json!({"presentation": "bogus", "controls": 3});
    let s = Settings::from_json(&v, &Settings::default());
    assert_eq!((s.presentation, s.controls), (Presentation::Lazer, Controls::Lazer));
}

#[test]
fn bad_values_keep_the_base() {
    let v = json!({"volume_master": "loud", "cursor_size": 99.0, "frame_limit": 3, "key_left": {"scan": 0xE01C, "label": "x"}});
    let s = Settings::from_json(&v, &Settings::default());
    assert_eq!(s.master, 0.6);
    assert_eq!(s.cursor_size, 2.0);
    assert_eq!(s.frame_limit, Settings::default().frame_limit);
    assert_eq!(s.key_left.scan, 0x2C);
}

#[test]
fn seeds_from_lazer_files_and_writes_our_own() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join("framework.ini"), "VolumeUniversal = 0.2\nVolumeMusic = 0.28\nVolumeEffect = 1.0\nFrameSync = VSync\nWindowMode = Fullscreen\n").unwrap();
    std::fs::write(dir.path().join("game.ini"), "AudioOffset = -5.5\nGameplayCursorSize = 0.69\nDimLevel = 0.8\nLightenDuringBreaks = False\nToken = SECRET\n").unwrap();
    let out = tempfile::tempdir().unwrap();
    let file = out.path().join("sub").join("settings.json");
    let s = load_from(&file, Some(dir.path()), None);
    assert_eq!((s.master, s.music), (0.2, 0.28));
    assert_eq!(s.offset_ms, -5.5);
    assert_eq!(s.cursor_size, 0.69);
    assert_eq!(s.dim, 0.8);
    assert!(!s.lighten_during_breaks);
    assert_eq!(s.frame_limit, FrameLimit::VSync);
    assert_eq!(s.display, DisplayMode::Fullscreen);
    let text = std::fs::read_to_string(&file).unwrap();
    assert!(!text.contains("SECRET"));
    // The second load reads our file, not lazer's.
    assert_eq!(load_from(&file, None, None), s);
}

#[test]
fn a_file_without_the_lighten_key_takes_lazers_value() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join("game.ini"), "LightenDuringBreaks = False\n").unwrap();
    let out = tempfile::tempdir().unwrap();
    let file = out.path().join("settings.json");
    std::fs::write(&file, r#"{"background_dim": 0.5}"#).unwrap();
    let s = load_from(&file, Some(dir.path()), None);
    assert!(!s.lighten_during_breaks);
    assert_eq!(s.dim, 0.5);
    // A file that has the key keeps its own value.
    std::fs::write(&file, r#"{"lighten_during_breaks": true}"#).unwrap();
    assert!(load_from(&file, Some(dir.path()), None).lighten_during_breaks);
}

fn fake_stable(dir: &Path, left: &str) -> PathBuf {
    let p = dir.join("osu!.me.cfg");
    std::fs::write(&p, format!("Username = me\nPassword = secret\nkeyOsuLeft = {left}\nkeyOsuRight = B\nkeyPause = Escape\n")).unwrap();
    p
}

/// A file main wrote (the hit keys with their scan codes and labels, nothing about a cleared key) loads as it always did, whatever the
/// key: the semicolon, the ISO backslash 0x56, a plain letter.
#[test]
fn a_file_written_by_main_loads_unchanged() {
    let d = Settings::default();
    for (scan, label) in [(0x27u16, "Semicolon"), (0x56, "IntlBackslash"), (0x2C, "Z")] {
        let v = json!({"schema": 2, "key_left": {"scan": scan, "label": label}, "key_right": {"scan": 0x2D, "label": "X"}});
        let s = Settings::from_json(&v, &d);
        assert_eq!((s.key_left.scan, s.key_left.label.as_str()), (scan, label));
        assert_eq!(s.key_right, d.key_right);
    }
    // a code no key has is still refused, as main refuses it
    let v = json!({"key_left": {"scan": 0xE01C, "label": "x"}, "key_right": {"scan": 0, "label": "x"}});
    let s = Settings::from_json(&v, &d);
    assert_eq!((s.key_left.clone(), s.key_right.clone()), (d.key_left.clone(), d.key_right.clone()));
}

#[test]
fn a_new_file_takes_the_hit_keys_from_stable() {
    let st = tempfile::tempdir().unwrap();
    let cfg = fake_stable(st.path(), "V");
    let out = tempfile::tempdir().unwrap();
    let file = out.path().join("settings.json");
    let s = load_from(&file, None, Some(&cfg));
    assert_eq!((s.key_left.scan, s.key_left.label.as_str()), (0x2F, "V"));
    assert_eq!((s.key_right.scan, s.key_right.label.as_str()), (0x30, "B"));
    let text = std::fs::read_to_string(&file).unwrap();
    assert!(!text.contains("secret") && !text.contains("Password") && !text.contains("Username"), "{text}");
    assert!(text.contains("\"schema\": 2"));
    // Read again: our file now, stable not needed.
    assert_eq!(load_from(&file, None, None), s);
}

#[test]
fn an_older_file_is_migrated_to_stables_keys_once() {
    let st = tempfile::tempdir().unwrap();
    let cfg = fake_stable(st.path(), "V");
    let out = tempfile::tempdir().unwrap();
    let file = out.path().join("settings.json");
    // The user's file as lazer seeded it: C and X, schema 1, and a volume that must survive.
    std::fs::write(&file, r#"{"schema": 1, "volume_master": 0.3, "key_left": {"scan": 46, "label": "C"}, "key_right": {"scan": 45, "label": "X"}}"#).unwrap();
    let s = load_from(&file, None, Some(&cfg));
    assert_eq!((s.key_left.label.as_str(), s.key_right.label.as_str()), ("V", "B"));
    assert_eq!(s.master, 0.3);
    // It was written back as schema 2, so a key the player changes afterwards is kept.
    let mut mine = s.clone();
    mine.key_left = KeyBinding { scan: 0x1E, label: "A".into() };
    save_to(&file, &mine).unwrap();
    let again = load_from(&file, None, Some(&cfg));
    assert_eq!(again.key_left.label, "A");
}

#[test]
fn the_migration_waits_when_stable_is_not_there_and_unknown_names_keep_the_key() {
    let out = tempfile::tempdir().unwrap();
    let file = out.path().join("settings.json");
    std::fs::write(&file, r#"{"key_left": {"scan": 46, "label": "C"}}"#).unwrap();
    let s = load_from(&file, None, None);
    assert_eq!(s.key_left.label, "C");
    assert!(!std::fs::read_to_string(&file).unwrap().contains("schema"), "not rewritten, so it migrates later");
    let st = tempfile::tempdir().unwrap();
    let cfg = fake_stable(st.path(), "Nonsense");
    let s = load_from(&file, None, Some(&cfg));
    assert_eq!(s.key_left.label, "C", "an unknown name keeps the current key");
    assert_eq!(s.key_right.label, "B");
}

/// A truncated settings file is not replaced by the defaults: its bytes wait at `<name>.bad` (recoverable
/// by hand), the defaults are saved at the path, and the next load reads them.
#[test]
fn a_corrupt_settings_file_keeps_its_bytes_aside() {
    let out = tempfile::tempdir().unwrap();
    let file = out.path().join("settings.json");
    let torn = br#"{"schema": 2, "volume_master": 0.25, "skin": "Mi"#;
    std::fs::write(&file, torn).unwrap();
    let s = load_from(&file, None, None);
    assert_eq!(s.master, Settings::default().master, "the defaults, not the torn 0.25");
    assert_eq!(std::fs::read(file.with_file_name("settings.json.bad")).unwrap().as_slice(), torn.as_slice(), "the corrupt bytes survive aside");
    assert_eq!(load_from(&file, None, None), s, "the saved defaults load next time");
}

/// Bytes that are not even text take the same path: preserved aside, defaults saved.
#[test]
fn a_non_text_settings_file_keeps_its_bytes_aside() {
    let out = tempfile::tempdir().unwrap();
    let file = out.path().join("settings.json");
    let junk = [0xFFu8, 0xFE, 0x00, 0x41];
    std::fs::write(&file, junk).unwrap();
    let s = load_from(&file, None, None);
    assert_eq!(s, Settings::default());
    assert_eq!(std::fs::read(file.with_file_name("settings.json.bad")).unwrap().as_slice(), junk.as_slice());
    // an existing .bad is kept, the new bytes go to the next free name
    std::fs::write(&file, junk).unwrap();
    load_from(&file, None, None);
    assert_eq!(std::fs::read(file.with_file_name("settings.json.bad-2")).unwrap().as_slice(), junk.as_slice());
    assert_eq!(std::fs::read(file.with_file_name("settings.json.bad")).unwrap().as_slice(), junk.as_slice());
}

#[test]
fn saving_preserves_corrupt_settings_or_leaves_the_original_in_place() {
    let out = tempfile::tempdir().unwrap();
    let path = out.path().join("settings.json");
    let corrupt = b"{invalid settings";
    std::fs::write(&path, corrupt).unwrap();
    save_to(&path, &Settings::default()).unwrap();
    assert_eq!(std::fs::read(path.with_file_name("settings.json.bad")).unwrap(), corrupt);

    for n in 2..=100 {
        std::fs::write(path.with_file_name(format!("settings.json.bad-{n}")), b"older backup").unwrap();
    }
    std::fs::write(&path, corrupt).unwrap();
    assert!(save_to(&path, &Settings::default()).is_err());
    assert_eq!(std::fs::read(&path).unwrap(), corrupt);
}

/// A path that cannot be read at all (here: a folder where the file should be) is left untouched: the
/// defaults come back in memory only and nothing is written over it.
#[test]
fn an_unreadable_settings_path_is_left_untouched() {
    let out = tempfile::tempdir().unwrap();
    let file = out.path().join("settings.json");
    std::fs::create_dir(&file).unwrap();
    let s = load_from(&file, None, None);
    assert_eq!(s, Settings::default());
    assert!(file.is_dir(), "the folder is still there");
    assert!(std::fs::read_dir(&file).unwrap().next().is_none(), "nothing was written into it");
}

#[test]
fn command_line_wins() {
    let mut a = osu_app::args::parse(["--offset".to_string(), "7".to_string(), "--volume".to_string(), "0.5".to_string()].into_iter()).unwrap();
    let s = Settings { offset_ms: 3.0, master: 0.9, music: 0.4, frame_limit: FrameLimit::Fps(240), ..Settings::default() };
    s.apply_to_args(&mut a);
    assert_eq!(a.offset, 7.0);
    assert_eq!(a.volume, Some(0.5));
    assert_eq!(a.music_volume, Some(0.4));
    assert_eq!(a.fps_cap, Some(240.0));
}

/// lazer defaults: the Windows key is disabled in play, the cursor is confined during gameplay, sensitivity 1;
/// each survives the file (the confine mode under its enum name) and old files keep the defaults.
#[test]
fn the_input_modes_default_to_lazers_and_round_trip() {
    let d = Settings::default();
    assert_eq!((d.disable_win_key, d.confine_mouse, d.sensitivity), (true, 1, 1.0));
    let s = Settings { disable_win_key: false, confine_mouse: 2, sensitivity: 2.5, ..Settings::default() };
    assert_eq!(Settings::from_json(&s.to_json(), &d), s);
    assert_eq!(s.to_json()["confine_mouse_mode"], "Always");
    let old = Settings::from_json(&json!({"confine_mouse_mode": "never", "cursor_sensitivity": 99.0}), &d);
    assert_eq!((old.confine_mouse, old.sensitivity, old.disable_win_key), (0, 10.0, true));
    let absent = Settings::from_json(&json!({"volume_master": 0.5}), &d);
    assert_eq!((absent.confine_mouse, absent.sensitivity, absent.disable_win_key), (1, 1.0, true));
}

#[test]
fn a_settings_file_with_a_removed_key_still_loads() {
    // The threaded-renderer key was removed (2026-12-09): old files that still carry it must load fine (it is ignored).
    let key = ["render", "_thread"].concat();
    let mut v = serde_json::json!({ "schema": 2, "volume_master": 0.5 });
    v.as_object_mut().unwrap().insert(key.clone(), serde_json::Value::Bool(true));
    let out = tempfile::tempdir().unwrap();
    let file = out.path().join("settings.json");
    std::fs::write(&file, v.to_string()).unwrap();
    let s = load_from(&file, None, None);
    assert_eq!(s.master, 0.5);
    // and saving writes no such key back out
    save_to(&file, &s).unwrap();
    let text = std::fs::read_to_string(&file).unwrap();
    assert!(!text.contains(&key), "the removed key is not written again: {text}");
}

#[test]
fn inactive_master_volume_round_trips_independently_of_master_volume() {
    use osu_lazer::settings::model::SettingChange;
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join("game.ini"), "VolumeInactive = 0.41\n").unwrap();
    let mut s = seed_from_lazer(dir.path(), None);
    assert_eq!((s.master, s.inactive_volume), (0.6, 0.41));
    let old = Settings::from_json(&json!({"volume_master": 0.2}), &Settings::default());
    assert_eq!((old.master, old.inactive_volume), (0.2, 0.25));
    for (value, expected) in [(0.07, 0.07), (-1.0, 0.0), (3.0, 1.0)] {
        osu_app::lazer_settings::apply_change(&mut s, &SettingChange::InactiveVolume(value), &[], &[]);
        let back = Settings::from_json(&s.to_json(), &Settings::default());
        assert_eq!((back.master, back.inactive_volume), (0.6, expected));
    }
}
