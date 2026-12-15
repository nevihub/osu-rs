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
