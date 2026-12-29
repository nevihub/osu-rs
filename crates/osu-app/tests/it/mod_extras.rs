use osu_app::mod_extras::ModExtras;

#[test]
fn the_codes_split() {
    let (core, e) = ModExtras::split_codes("HD+FL+NF+DT").unwrap();
    // FL also stays in the core codes now: osu-core carries its settings for the score multiplier
    assert_eq!(core, "HD+FL+DT");
    assert!(e.flashlight.is_some() && e.no_fail && !e.traceable);
    assert!(ModExtras::split_codes("HD+TC").is_err());
    assert!(ModExtras::split_codes("SD+PF").is_err());
    assert!(ModExtras::split_codes("NF+SD").is_err());
}

#[test]
fn nightcore_changes_the_pitch_and_names_the_play() {
    use osu_audio::SpeedMode;
    let nc = ModExtras { nightcore: true, ..ModExtras::default() };
    let mut mods = osu_core::Mods::none();
    mods.rate = 1.3;
    assert_eq!(nc.play_codes(&mods), vec!["NC"]);
    assert_eq!(nc.speed_mode(1.3), SpeedMode::pitch_shifted(1.5));
    assert_eq!(nc.speed_mode(0.8), SpeedMode::pitch_shifted(0.75));
    assert_eq!(nc.speed_mode(1.0), SpeedMode::PreservePitch);
    assert_eq!(ModExtras::default().play_codes(&mods), vec!["DT"]);
    assert_eq!(ModExtras::default().speed_mode(1.3), SpeedMode::PreservePitch);
    assert_eq!(ModExtras { adjust_pitch: true, ..ModExtras::default() }.speed_mode(1.3), SpeedMode::Resample);
}

#[test]
fn replay_speed_settings_choose_the_playback_pitch_mode() {
    use osu_audio::SpeedMode;
    use osu_replay::{ApiMod, Osr, SoloScoreInfo};
    use std::collections::BTreeMap;
    let replay = |acronym: &str, settings: &[(&str, serde_json::Value)]| {
        let mut osr = Osr::new(&"a".repeat(32), "tester");
        osr.version = osu_replay::FIRST_LAZER_VERSION;
        osr.info = Some(SoloScoreInfo {
            mods: vec![ApiMod { acronym: acronym.to_string(), settings: settings.iter().map(|(k, v)| ((*k).to_string(), v.clone())).collect::<BTreeMap<_, _>>() }],
            ..SoloScoreInfo::default()
        });
        osr
    };
    // lazer: ModDoubleTime/ModHalfTime AdjustPitch is a replay mod setting; false scales Tempo (pitch kept), true Frequency.
    let dt = osu_app::replays::setup_of(&replay("DT", &[("speed_change", serde_json::json!(1.25))])).unwrap();
    assert_eq!(dt.mods.rate, 1.25);
    assert!(!dt.extras.adjust_pitch);
    assert_eq!(dt.extras.speed_mode(1.25), SpeedMode::PreservePitch);
    let dt_pitch = osu_app::replays::setup_of(&replay("DT", &[("speed_change", serde_json::json!(1.25)), ("adjust_pitch", serde_json::json!(true))])).unwrap();
    assert!(dt_pitch.extras.adjust_pitch);
    assert_eq!(dt_pitch.extras.speed_mode(1.25), SpeedMode::Resample);
    let ht_pitch = osu_app::replays::setup_of(&replay("HT", &[("speed_change", serde_json::json!(0.8)), ("adjust_pitch", serde_json::json!(true))])).unwrap();
    assert!(ht_pitch.extras.adjust_pitch);
    assert_eq!(ht_pitch.extras.speed_mode(0.8), SpeedMode::Resample);
    // --mods carries the same setting to the extras (and the core still parses its SpeedChange).
    let (core, e) = ModExtras::split_codes("DT:SpeedChange=1.25;AdjustPitch=true").unwrap();
    assert!(e.adjust_pitch);
    assert_eq!(e.speed_mode(1.25), SpeedMode::Resample);
    assert_eq!(osu_core::Mods::from_codes(&core).unwrap().rate, 1.25);
    // Accuracy Challenge's numeric enum from lazer's APIMod settings opens too (0 MaximumAchievable, 1 Standard).
    let ac = osu_app::replays::setup_of(&replay("AC", &[("accuracy_judge_mode", serde_json::json!(1))])).unwrap();
    assert_eq!(ac.mods.assist.accuracy_challenge.unwrap().mode, osu_core::AccuracyMode::Standard);
}

/// lazer: MasterGameplayClockContainer.addAdjustmentsToTrack adds UserPlaybackRate as Frequency on top of the mods'
/// adjustments: the user's playback speed scales pitch too, while the mod's own speed (tempo or frequency, by AdjustPitch)
/// stays. Nightcore/Daycore's fixed pitch is the mod's default times the user's rate.
#[test]
fn replay_user_playback_rate_is_frequency_on_top_of_mod_speed() {
    use osu_audio::SpeedMode;
    let plain = ModExtras::default();
    assert_eq!(plain.playback_speed_mode(2.0, 0.5), SpeedMode::PitchShifted(500));
    assert_eq!(plain.playback_speed_mode(1.0, 2.0), SpeedMode::Resample);
    assert_eq!(plain.playback_speed_mode(1.0, 0.5), SpeedMode::Resample);
    assert_eq!(plain.playback_speed_mode(1.0, 0.05), SpeedMode::Resample);
    // Double Time (AdjustPitch off): tempo 1.5, user Frequency 2 -> rate 3, pitch 2; 1.75x at user 0.05 -> slow pitch 0.05.
    assert_eq!(plain.playback_speed_mode(1.5, 2.0), SpeedMode::PitchShifted(2000));
    assert_eq!(plain.playback_speed_mode(1.75, 2.0), SpeedMode::PitchShifted(2000));
    assert_eq!(plain.playback_speed_mode(1.75, 0.05), SpeedMode::PitchShifted(50));
    // Double Time with AdjustPitch: Frequency 1.5 * 2 -> pitch and rate 3.
    assert_eq!(ModExtras { adjust_pitch: true, ..plain }.playback_speed_mode(1.5, 2.0), SpeedMode::Resample);
    // Nightcore at 1.3x: fixed frequency 1.5 * user 2 = 3; tempo 1.3 / 1.5 -> rate 2.6.
    assert_eq!(ModExtras { nightcore: true, ..plain }.playback_speed_mode(1.3, 2.0), SpeedMode::PitchShifted(3000));
    // Daycore at 0.75x: frequency 0.75 * user 0.5 = 0.375, tempo 1 -> rate 0.375 (plain resampling).
    assert_eq!(ModExtras { nightcore: true, ..plain }.playback_speed_mode(0.75, 0.5), SpeedMode::Resample);
}

#[test]
fn cli_nightcore_and_daycore_keep_the_nightcore_flag_and_rate() {
    use osu_audio::SpeedMode;
    for (code, rate, pitch, play_code) in [
        ("NC", 1.5, 1.5, "NC"),
        ("NC:SpeedChange=1.3", 1.3, 1.5, "NC"),
        ("DC", 0.75, 0.75, "DC"),
        ("DC:SpeedChange=0.8", 0.8, 0.75, "DC"),
    ] {
        let (core, extras) = ModExtras::split_codes(code).unwrap();
        let mods = osu_core::Mods::from_codes(&core).unwrap();
        assert!(extras.nightcore, "{code}");
        assert_eq!(mods.rate, rate, "{code}");
        assert_eq!(extras.play_codes(&mods), vec![play_code], "{code}");
        assert_eq!(extras.speed_mode(mods.rate), SpeedMode::pitch_shifted(pitch), "{code}");
    }
    let (core, extras) = ModExtras::split_codes("HD+FL+NF+NC:SpeedChange=1.3").unwrap();
    assert_eq!(core, "HD+FL+NC:SpeedChange=1.3");
    assert!(extras.nightcore && extras.no_fail && extras.flashlight.is_some());
    let mut mods = osu_core::Mods::from_codes(&core).unwrap();
    extras.apply_score_flags(&mut mods);
    assert_eq!(mods.rate, 1.3);
    assert!(mods.no_fail && mods.hidden && mods.flashlight.is_some());
}

#[test]
fn restart_on_fail_follows_the_setting() {
    // lazer: Sudden Death restarts only when asked, Perfect restarts by default
    assert!(!ModExtras::split_codes("SD").unwrap().1.restart_on_fail);
    assert!(ModExtras::split_codes("SD:Restart=true").unwrap().1.restart_on_fail);
    assert!(ModExtras::split_codes("PF").unwrap().1.restart_on_fail);
    assert!(!ModExtras::split_codes("PF:Restart=false").unwrap().1.restart_on_fail);
    assert!(ModExtras::split_codes("SD:Nope=1").is_err());
    let o = osu_menu::PlayOptions { sudden_death: true, sudden_death_restart: true, ..osu_menu::PlayOptions::default() };
    assert!(ModExtras::from_options(&o).restart_on_fail);
    let o = osu_menu::PlayOptions { perfect: true, perfect_restart: false, ..osu_menu::PlayOptions::default() };
    assert!(!ModExtras::from_options(&o).restart_on_fail);
    // the setting of a mod that is off does nothing
    assert!(!ModExtras::from_options(&osu_menu::PlayOptions::default()).restart_on_fail);
}

#[test]
fn the_judge_mods_carry_flashlight_and_only_fade_hidden() {
    // The place that builds the judge's mods for a play: Populated from the menu's options (ModExtras::from_options),
    // the Flashlight settings and Hidden's OnlyFadeApproachCircles must reach osu_core::Mods, so the score multiplier
    // is lazer's: HD only-fade 1.02 x FL (size 1.5, no combo size) 1.02 = 1.0404.
    let o = osu_menu::PlayOptions { hidden: true, only_fade_approach_circles: true, flashlight: true, flashlight_size: 1.5, flashlight_combo_size: false, ..osu_menu::PlayOptions::default() };
    let extras = ModExtras::from_options(&o);
    let mut mods = osu_core::Mods::from_codes("HD").unwrap();
    extras.apply_score_flags(&mut mods);
    let m = osu_judge::score_multiplier(&mods, &osu_core::Difficulty::default());
    assert!((m - 1.02 * 1.02).abs() < 1e-12, "multiplier {m} through apply_score_flags");

    // Traceable reaches the judge's mods too (lazer: 1.02), and an off-grid Flashlight size is rounded as lazer's bindable does.
    let (core, e) = ModExtras::split_codes("TC+FL:SizeMultiplier=1.57;ComboBasedSize=false").unwrap();
    let mut mods = osu_core::Mods::from_codes(&core).unwrap();
    e.apply_score_flags(&mut mods);
    assert!(mods.traceable);
    assert_eq!((e.flashlight.unwrap().size_multiplier, mods.flashlight.unwrap().size_multiplier), (1.6, 1.6));

    // --mods carries the same through split_codes: FL stays in the core codes with its settings.
    let (core, e) = ModExtras::split_codes("HD:OnlyFadeApproachCircles=true+FL:SizeMultiplier=1.5;ComboBasedSize=false").unwrap();
    let mut mods = osu_core::Mods::from_codes(&core).unwrap();
    e.apply_score_flags(&mut mods);
    let m = osu_judge::score_multiplier(&mods, &osu_core::Difficulty::default());
    assert!((m - 1.02 * 1.02).abs() < 1e-12, "multiplier {m} through split_codes (core {core:?})");
}

#[test]
fn the_fail_rule() {
    let none = ModExtras::default();
    assert!(!none.enforce_fail(false));
    assert!(none.enforce_fail(true));
    let sd = ModExtras { sudden_death: true, ..none };
    assert!(sd.enforce_fail(false));
    let nf = ModExtras { no_fail: true, ..none };
    assert!(!nf.enforce_fail(true));
    assert!(sd.fail_conditions().sudden_death && !sd.fail_conditions().perfect);
}
