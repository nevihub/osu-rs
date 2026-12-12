//! lazer's mod select (`osu_lazer::mod_select`) on the game's practice options: which selected mods the game plays, and the mods a set of
//! options stands for.
//!
//! The game takes `osu_menu::PlayOptions` (speed, Easy, Hard Rock, Hidden, Auto, AR/CS/OD/HP). Wired mods:
//!
//! | mod | becomes |
//! |---|---|
//! | Double Time, Nightcore, Half Time, Daycore | `speed` (the mod's Speed change, 0.5 to 2.0), `nightcore` (NC and DC) and `adjust_pitch` (DT and HT) |
//! | Easy, Hard Rock, Hidden | `easy`, `hard_rock`, `hidden` (+ `only_fade_approach_circles`) |
//! | Traceable, Flashlight | `traceable`, `flashlight` (+ its size, combo-based size and follow delay) |
//! | No Fail, Sudden Death, Perfect | `no_fail`, `sudden_death`, `perfect` |
//! | Classic | `classic` (with its five settings) |
//! | Autoplay | `auto` |
//! | Relax, Autopilot, Spun Out, Strict Tracking, Alternate, Single Tap | `assist` (the judge reads them: `osu_core::AssistMods`) |
//! | Accuracy Challenge | `assist.accuracy_challenge` (with its three settings) |
//! | Difficulty Adjust | `ar`, `cs`, `od`, `hp` (the values set; each clamped to 0 to 10, or to 11 and AR to -10 with "Extended limits") |
//! | Mirror, Random, Target Practice | `map_mods.mirror`, `.random`, `.target_practice` (the map is built with them: `osu_core::Mods`) |
//!
//! Every other mod can be selected and counts in the score multiplier shown, but changes nothing in the game ([`unwired`] lists them so
//! the app can say so).

use osu_lazer::mod_select::model::{check_compatible_set, rate_of, Mod, ModDef, SettingValue};
use osu_menu::{MapModOptions, Override, PlayOptions, RandomOptions, TargetPracticeOptions};

// `osu_menu::options::SPEED_MIN/MAX` (not exported by osu-menu)
const SPEED_MIN: f64 = 0.5;
const SPEED_MAX: f64 = 2.0;

/// The acronyms of the mods the game applies.
pub const WIRED: [&str; 28] = ["EZ", "HR", "HD", "TC", "FL", "NF", "SD", "PF", "DT", "NC", "HT", "DC", "DA", "AT", "CL", "CN", "TD", "BL", "RX", "AP", "SO", "ST", "AL", "SG", "AC", "MR", "RD", "TP"];

/// The options the selected `mods` stand for.
// Nightcore's drum pattern and the Target Practice metronome play from `beat_sounds.rs` (STRONG, read from lazer's BeatSyncedContainer).
// Nightcore, Daycore and "Adjust pitch" are kept in `PlayOptions` and change the music's pitch.
pub fn options_from_mods(mods: &[Mod]) -> PlayOptions {
    let mut o = PlayOptions::default();
    let has = |a: &str| mods.iter().any(|m| m.def.acronym == a);
    if let Some(rate) = rate_of(mods) {
        o.speed = rate.clamp(SPEED_MIN, SPEED_MAX);
    }
    // the chosen speed mod and its setting stay, not only the speed they make
    o.nightcore = has("NC") || has("DC");
    o.adjust_pitch = mods.iter().any(|m| matches!(m.def.acronym, "DT" | "HT") && m.bool("AdjustPitch"));
    o.easy = has("EZ");
    o.hard_rock = has("HR");
    o.hidden = has("HD");
    o.only_fade_approach_circles = mods.iter().any(|m| m.def.acronym == "HD" && m.bool("OnlyFadeApproachCircles"));
    o.traceable = has("TC");
    o.no_fail = has("NF");
    o.sudden_death = has("SD");
    o.perfect = has("PF");
    // lazer: ModFailCondition.Restart, ModEasyWithExtraLives.Retries
    if let Some(m) = mods.iter().find(|m| m.def.acronym == "SD") {
        o.sudden_death_restart = m.bool("Restart");
        // lazer: OsuModSuddenDeath.cs OsuModSuddenDeath.FailOnSliderTail
        o.sudden_death_slider_tail = m.bool("FailOnSliderTail");
    }
    if let Some(m) = mods.iter().find(|m| m.def.acronym == "PF") {
        o.perfect_restart = m.bool("Restart");
    }
    if let Some(m) = mods.iter().find(|m| m.def.acronym == "EZ")
        && let Some(SettingValue::Int(n)) = m.setting("Retries")
    {
        o.easy_retries = n.max(0) as u32;
    }
    if let Some(fl) = mods.iter().find(|m| m.def.acronym == "FL") {
        o.flashlight = true;
        o.flashlight_size = fl.double("SizeMultiplier") as f32;
        o.flashlight_combo_size = fl.bool("ComboBasedSize");
        o.flashlight_follow_delay = fl.double("FollowDelay");
    }
    o.auto = has("AT");
    // Cinema is Autoplay with the playfield hidden; Touch Device changes no rule of the map (its resume is the delayed countdown)
    o.cinema = has("CN");
    o.touch_device = has("TD");
    o.blinds = has("BL");
    if let Some(cl) = mods.iter().find(|m| m.def.acronym == "CL") {
        o.classic = Some(osu_menu::ClassicOptions {
            no_slider_head_accuracy: cl.bool("NoSliderHeadAccuracy"),
            classic_note_lock: cl.bool("ClassicNoteLock"),
            always_play_tail_sample: cl.bool("AlwaysPlayTailSample"),
            fade_hit_circle_early: cl.bool("FadeHitCircleEarly"),
            classic_health: cl.bool("ClassicHealth"),
        });
    }
    o.map_mods = map_mod_options(mods);
    o.assist.relax = has("RX");
    o.assist.autopilot = has("AP");
    o.assist.spun_out = has("SO");
    o.assist.strict_tracking = has("ST");
    o.assist.alternate = has("AL");
    o.assist.single_tap = has("SG");
    if let Some(ac) = mods.iter().find(|m| m.def.acronym == "AC") {
        o.assist.accuracy_challenge = Some(osu_menu::AccuracyChallengeOptions {
            minimum_accuracy: ac.double("MinimumAccuracy"),
            // lazer: AccuracyMode.MaximumAchievable is the first value of the enum
            maximum_achievable: !matches!(ac.setting("AccuracyJudgeMode"), Some(SettingValue::Enum(1))),
            restart: ac.bool("Restart"),
        });
    }
    if let Some(da) = mods.iter().find(|m| m.def.acronym == "DA") {
        o.map_mods.extended_limits = da.bool("ExtendedLimits");
        for (property, which) in [("ApproachRate", Override::Ar), ("CircleSize", Override::Cs), ("OverallDifficulty", Override::Od), ("DrainRate", Override::Hp)] {
            if let Some(SettingValue::Difficulty(Some(v))) = da.setting(property) {
                o.set(which, Some(v));
            }
        }
    }
    o
}

fn seed_of(m: &Mod) -> Option<i32> {
    match m.setting("Seed") {
        Some(SettingValue::Seed(s)) => s,
        _ => None,
    }
}

/// lazer: the Mirror, Random and Target Practice mods with their settings.
fn map_mod_options(mods: &[Mod]) -> MapModOptions {
    let mut o = MapModOptions::default();
    for m in mods {
        match m.def.acronym {
            "MR" => {
                o.mirror = Some(match m.setting("Reflection") {
                    Some(SettingValue::Enum(i)) => i as u8,
                    _ => 0,
                })
            }
            "RD" => o.random = Some(RandomOptions { seed: seed_of(m), angle_sharpness: m.double("AngleSharpness") as f32 }),
            "TP" => o.target_practice = Some(TargetPracticeOptions { seed: seed_of(m), metronome: m.bool("Metronome") }),
            _ => {}
        }
    }
    o
}

/// The mods that stand for `o`, in the overlay's selection order (the order of the table).
pub fn mods_from_options(o: &PlayOptions) -> Vec<Mod> {
    let mut mods: Vec<Mod> = Vec::new();
    fn add(mods: &mut Vec<Mod>, acronym: &str) -> usize {
        mods.push(Mod::new(ModDef::find(acronym).expect("a mod of the table")));
        mods.len() - 1
    }
    if o.easy {
        let i = add(&mut mods, "EZ");
        mods[i].set_setting("Retries", SettingValue::Int(o.easy_retries as i32));
    }
    if o.hard_rock {
        add(&mut mods, "HR");
    }
    if (o.speed - 1.0).abs() >= 0.005 {
        let (acronym, rate) = match (o.speed > 1.0, o.nightcore) {
            (true, false) => ("DT", o.speed.clamp(1.01, 2.0)),
            (true, true) => ("NC", o.speed.clamp(1.01, 2.0)),
            (false, false) => ("HT", o.speed.clamp(0.5, 0.99)),
            (false, true) => ("DC", o.speed.clamp(0.5, 0.99)),
        };
        let i = add(&mut mods, acronym);
        mods[i].set_setting("SpeedChange", SettingValue::Double(rate));
        if !o.nightcore {
            mods[i].set_setting("AdjustPitch", SettingValue::Bool(o.adjust_pitch));
        }
    }
    if o.hidden {
        let i = add(&mut mods, "HD");
        mods[i].set_setting("OnlyFadeApproachCircles", SettingValue::Bool(o.only_fade_approach_circles));
    }
    if o.traceable {
        add(&mut mods, "TC");
    }
    if o.flashlight {
        let i = add(&mut mods, "FL");
        mods[i].set_setting("SizeMultiplier", SettingValue::Float(o.flashlight_size));
        mods[i].set_setting("ComboBasedSize", SettingValue::Bool(o.flashlight_combo_size));
        mods[i].set_setting("FollowDelay", SettingValue::Double(o.flashlight_follow_delay));
    }
    for (on, acronym, restart) in [(o.no_fail, "NF", None), (o.sudden_death, "SD", Some(o.sudden_death_restart)), (o.perfect, "PF", Some(o.perfect_restart))] {
        if on {
            let i = add(&mut mods, acronym);
            if let Some(r) = restart {
                mods[i].set_setting("Restart", SettingValue::Bool(r));
            }
            if acronym == "SD" {
                mods[i].set_setting("FailOnSliderTail", SettingValue::Bool(o.sudden_death_slider_tail));
            }
        }
    }
    let overrides = [("ApproachRate", Override::Ar), ("CircleSize", Override::Cs), ("OverallDifficulty", Override::Od), ("DrainRate", Override::Hp)];
    if overrides.iter().any(|(_, w)| o.get(*w).is_some()) {
        let i = add(&mut mods, "DA");
        for (property, which) in overrides {
            if let Some(v) = o.get(which) {
                mods[i].set_setting(property, SettingValue::Difficulty(Some(v)));
            }
        }
    }
    if let Some(c) = o.classic {
        let i = add(&mut mods, "CL");
        for (property, on) in [
            ("NoSliderHeadAccuracy", c.no_slider_head_accuracy),
            ("ClassicNoteLock", c.classic_note_lock),
            ("AlwaysPlayTailSample", c.always_play_tail_sample),
            ("FadeHitCircleEarly", c.fade_hit_circle_early),
            ("ClassicHealth", c.classic_health),
        ] {
            mods[i].set_setting(property, SettingValue::Bool(on));
        }
    }
    if o.blinds {
        add(&mut mods, "BL");
    }
    for (on, acronym) in [
        (o.assist.relax, "RX"),
        (o.assist.autopilot, "AP"),
        (o.assist.spun_out, "SO"),
        (o.assist.strict_tracking, "ST"),
        (o.assist.alternate, "AL"),
        (o.assist.single_tap, "SG"),
    ] {
        if on {
            add(&mut mods, acronym);
        }
    }
    if let Some(c) = o.assist.accuracy_challenge {
        let i = add(&mut mods, "AC");
        mods[i].set_setting("MinimumAccuracy", SettingValue::Double(c.minimum_accuracy));
        mods[i].set_setting("AccuracyJudgeMode", SettingValue::Enum(usize::from(!c.maximum_achievable)));
        mods[i].set_setting("Restart", SettingValue::Bool(c.restart));
    }
    if o.touch_device {
        add(&mut mods, "TD");
    }
    if o.cinema {
        add(&mut mods, "CN");
    } else if o.auto {
        add(&mut mods, "AT");
    }
    let mm = &o.map_mods;
    if let Some(r) = mm.mirror {
        let i = add(&mut mods, "MR");
        mods[i].set_setting("Reflection", SettingValue::Enum(r as usize));
    }
    if let Some(r) = mm.random {
        let i = add(&mut mods, "RD");
        mods[i].set_setting("AngleSharpness", SettingValue::Float(r.angle_sharpness));
        mods[i].set_setting("Seed", SettingValue::Seed(r.seed));
    }
    if let Some(t) = mm.target_practice {
        let i = add(&mut mods, "TP");
        mods[i].set_setting("Seed", SettingValue::Seed(t.seed));
        mods[i].set_setting("Metronome", SettingValue::Bool(t.metronome));
    }
    if mm.extended_limits {
        let i = match mods.iter().position(|m| m.def.acronym == "DA") {
            Some(i) => i,
            None => add(&mut mods, "DA"),
        };
        mods[i].set_setting("ExtendedLimits", SettingValue::Bool(true));
    }
    mods
}

/// The options with autoplay on, as a Ctrl+Enter start has them.
///
/// lazer: osu.Game/Screens/Select/SoloSongSelect.cs SoloSongSelect.OnStart: the autoplay mod is appended to the
/// selected mods; if that set is not compatible, the incompatible mods come out and autoplay is appended again.
/// Only this play gets it: the selection the next song select shows is unchanged (lazer's `revertMods` on resuming).
pub fn autoplay_options(options: &PlayOptions) -> PlayOptions {
    let mut mods: Vec<Mod> = mods_from_options(options).into_iter().filter(|m| m.def.acronym != "AT").collect();
    let at = Mod::new(ModDef::find("AT").expect("autoplay is in the mod table"));
    mods.push(at.clone());
    let refs: Vec<&Mod> = mods.iter().collect();
    if let Some(bad) = check_compatible_set(&refs) {
        let bad_acronyms: Vec<&str> = bad.iter().map(|&i| mods[i].def.acronym).collect();
        mods.retain(|m| !bad_acronyms.contains(&m.def.acronym));
        mods.push(at);
    }
    options_from_mods(&mods)
}

/// The selected mods that are out of reach (the Fun mods, greyed out in mod select), by name: a play with one is refused.
// osu-rs: lazer plays them.
pub fn unavailable(mods: &[Mod]) -> Vec<&'static str> {
    mods.iter().filter(|m| m.def.is_unavailable()).map(|m| m.def.name).collect()
}

/// The selected mods the game does not apply, by name, in selection order.
pub fn unwired(mods: &[Mod]) -> Vec<&'static str> {
    mods.iter().filter(|m| !WIRED.contains(&m.def.acronym)).map(|m| m.def.name).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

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
        use crate::mod_extras::ModExtras;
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
}
