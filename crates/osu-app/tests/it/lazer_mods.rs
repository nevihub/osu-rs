use osu_app::lazer_mods::*;
use osu_lazer::mod_select::model::{Mod, ModDef, SettingValue};
use osu_menu::{PlayOptions, Override, RandomOptions, TargetPracticeOptions};

fn m(a: &str) -> Mod {
    Mod::new(ModDef::find(a).expect("mod"))
}

#[test]
fn restart_on_fail_and_extra_lives_survive_the_round_trip() {
    let mut sd = m("SD");
    sd.set_setting("Restart", SettingValue::Bool(true));
    let mut pf = m("PF");
    pf.set_setting("Restart", SettingValue::Bool(false));
    let mut ez = m("EZ");
    ez.set_setting("Retries", SettingValue::Int(5));
    let o = options_from_mods(&[ez.clone(), sd.clone()]);
    assert!(o.sudden_death && o.sudden_death_restart && o.easy && o.easy_retries == 5);
    let back = mods_from_options(&o);
    assert_eq!(back.iter().find(|x| x.def.acronym == "EZ").and_then(|x| x.setting("Retries")), Some(SettingValue::Int(5)));
    assert!(back.iter().find(|x| x.def.acronym == "SD").unwrap().bool("Restart"));
    let o = options_from_mods(&[pf]);
    assert!(o.perfect && !o.perfect_restart);
    assert_eq!(PlayOptions::default().easy_retries, 2);
    assert!(PlayOptions::default().perfect_restart && !PlayOptions::default().sudden_death_restart);
}

#[test]
fn sudden_death_slider_tail_setting_reaches_play_and_round_trips() {
    use osu_app::mod_extras::ModExtras;
    use osu_judge::HitResult;

    for enabled in [false, true] {
        let mut sd = m("SD");
        sd.set_setting("FailOnSliderTail", SettingValue::Bool(enabled));
        let options = options_from_mods(&[sd]);
        let extras = ModExtras::from_options(&options);
        let conditions = extras.fail_conditions();
        assert!(extras.enforce_fail(false));
        assert!(conditions.met_by(HitResult::Miss, HitResult::Great));
        assert_eq!(conditions.slider_tail, enabled);
        assert_eq!(mods_from_options(&options)[0].bool("FailOnSliderTail"), enabled);
    }
}

/// lazer: SoloSongSelect.OnStart (Ctrl+Enter): the autoplay mod joins the play's mods; a set that does not allow
/// it drops the incompatible mods and keeps autoplay.
#[test]
fn autoplay_options_adds_autoplay_and_drops_incompatible_mods() {
    let o = autoplay_options(&options_from_mods(&[m("DT"), m("RX"), m("AP")]));
    assert!(o.auto && !o.cinema && !o.assist.relax && !o.assist.autopilot, "{o:?}");
    assert_eq!(o.speed, 1.5);
    let o = autoplay_options(&options_from_mods(&[m("CN")]));
    assert!(o.auto && !o.cinema, "{o:?}");
    let o = autoplay_options(&PlayOptions::default());
    assert!(o.auto && !o.cinema);
}

#[test]
fn the_mods_become_options() {
    let mut dt = m("DT");
    dt.set_setting("SpeedChange", SettingValue::Double(1.25));
    let o = options_from_mods(&[dt, m("HD"), m("AT")]);
    assert_eq!((o.speed, o.hidden, o.auto, o.easy, o.hard_rock), (1.25, true, true, false, false));
    let mut da = m("DA");
    da.set_setting("ApproachRate", SettingValue::Difficulty(Some(9.5)));
    da.set_setting("CircleSize", SettingValue::Difficulty(Some(3.0)));
    let o = options_from_mods(&[da]);
    assert_eq!((o.ar, o.cs, o.od, o.hp), (Some(9.5), Some(3.0), None, None));
    let o = options_from_mods(&[m("EZ"), m("HT")]);
    assert_eq!((o.easy, o.speed), (true, 0.75));
    assert_eq!(options_from_mods(&[]), PlayOptions::default());
}

#[test]
fn options_round_trip_through_the_mods() {
    let o = PlayOptions { speed: 1.5, hard_rock: true, hidden: true, ..PlayOptions::default() };
    assert_eq!(options_from_mods(&mods_from_options(&o)), o);
    let mut o = PlayOptions { speed: 0.8, ..PlayOptions::default() };
    o.set(Override::Ar, Some(7.0));
    o.set(Override::Hp, Some(2.5));
    assert_eq!(options_from_mods(&mods_from_options(&o)), o);
    assert!(mods_from_options(&PlayOptions::default()).is_empty());
}

#[test]
fn the_visibility_and_fail_mods_become_options() {
    let mut hd = m("HD");
    hd.set_setting("OnlyFadeApproachCircles", SettingValue::Bool(true));
    let mut fl = m("FL");
    fl.set_setting("SizeMultiplier", SettingValue::Float(1.5));
    fl.set_setting("ComboBasedSize", SettingValue::Bool(false));
    fl.set_setting("FollowDelay", SettingValue::Double(360.0));
    let o = options_from_mods(&[hd, fl, m("SD")]);
    assert!(o.hidden && o.only_fade_approach_circles && o.flashlight && o.sudden_death && !o.perfect && !o.no_fail && !o.traceable);
    assert_eq!((o.flashlight_size, o.flashlight_combo_size, o.flashlight_follow_delay), (1.5, false, 360.0));
    assert_eq!(options_from_mods(&mods_from_options(&o)), o);
    let o = options_from_mods(&[m("TC"), m("NF")]);
    assert!(o.traceable && o.no_fail && !o.flashlight);
    assert_eq!(options_from_mods(&mods_from_options(&o)), o);
}

#[test]
fn nightcore_daycore_and_adjust_pitch_stay_the_chosen_mods() {
    let mut nc = m("NC");
    nc.set_setting("SpeedChange", SettingValue::Double(1.3));
    let o = options_from_mods(&[nc]);
    assert!(o.nightcore && o.speed == 1.3);
    let back = mods_from_options(&o);
    assert_eq!(back.iter().map(|m| m.def.acronym).collect::<Vec<_>>(), vec!["NC"]);
    assert_eq!(back[0].double("SpeedChange"), 1.3);
    assert_eq!(options_from_mods(&back), o);
    let o = options_from_mods(&[m("DC")]);
    assert!(o.nightcore && o.speed == 0.75);
    assert_eq!(mods_from_options(&o)[0].def.acronym, "DC");
    let mut dt = m("DT");
    dt.set_setting("AdjustPitch", SettingValue::Bool(true));
    let o = options_from_mods(&[dt]);
    assert!(o.adjust_pitch && !o.nightcore);
    let back = mods_from_options(&o);
    assert!(back[0].def.acronym == "DT" && back[0].bool("AdjustPitch"));
    // a speed that no longer fits the mod (set by the stable keys) falls back to the plain mod
    let o = PlayOptions { speed: 0.8, nightcore: true, ..PlayOptions::default() };
    assert_eq!(mods_from_options(&o)[0].def.acronym, "DC");
}

#[test]
fn the_map_mods_become_options_and_back() {
    let mut mr = m("MR");
    mr.set_setting("Reflection", SettingValue::Enum(2));
    let mut rd = m("RD");
    rd.set_setting("Seed", SettingValue::Seed(Some(1234)));
    rd.set_setting("AngleSharpness", SettingValue::Double(5.0));
    let o = options_from_mods(&[mr, rd]);
    assert_eq!(o.map_mods.mirror, Some(2));
    assert_eq!(o.map_mods.random, Some(RandomOptions { seed: Some(1234), angle_sharpness: 5.0 }));
    assert_eq!(options_from_mods(&mods_from_options(&o)), o);
    let mut tp = m("TP");
    tp.set_setting("Metronome", SettingValue::Bool(false));
    let o = options_from_mods(&[tp]);
    assert_eq!(o.map_mods.target_practice, Some(TargetPracticeOptions { seed: None, metronome: false }));
    assert_eq!(options_from_mods(&mods_from_options(&o)), o);
    let mut da = m("DA");
    da.set_setting("ExtendedLimits", SettingValue::Bool(true));
    da.set_setting("ApproachRate", SettingValue::Difficulty(Some(11.0)));
    let o = options_from_mods(&[da]);
    assert!(o.map_mods.extended_limits);
    assert_eq!(o.ar, Some(11.0));
    assert_eq!(options_from_mods(&mods_from_options(&o)), o);
}

#[test]
fn the_mods_the_game_ignores_are_named() {
    assert_eq!(unwired(&[m("DT"), m("FL"), m("NF"), m("RX"), m("SD"), m("MU")]), vec!["Muted"]);
    assert!(unwired(&[m("RX"), m("SO"), m("ST"), m("AL"), m("AC")]).is_empty());
}

#[test]
fn the_assist_mods_become_options_and_back() {
    let mut ac = m("AC");
    ac.set_setting("MinimumAccuracy", SettingValue::Double(0.95));
    ac.set_setting("AccuracyJudgeMode", SettingValue::Enum(1));
    ac.set_setting("Restart", SettingValue::Bool(true));
    let o = options_from_mods(&[m("SO"), m("ST"), m("SG"), ac]);
    assert!(o.assist.spun_out && o.assist.strict_tracking && o.assist.single_tap && !o.assist.alternate && !o.assist.relax);
    let c = o.assist.accuracy_challenge.expect("accuracy challenge");
    assert_eq!((c.minimum_accuracy, c.maximum_achievable, c.restart), (0.95, false, true));
    assert_eq!(options_from_mods(&mods_from_options(&o)), o);
    let o = options_from_mods(&[m("AC"), m("RX")]);
    assert_eq!(o.assist.accuracy_challenge, Some(osu_menu::AccuracyChallengeOptions::default()));
    assert!(o.assist.relax && !o.assist.autopilot);
    assert_eq!(options_from_mods(&mods_from_options(&o)), o);
}
