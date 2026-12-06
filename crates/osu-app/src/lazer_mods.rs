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
//! | Difficulty Adjust | `ar`, `cs`, `od`, `hp` (the values set; each clamped to 0 to 10) |
//!
//! Every other mod can be selected and counts in the score multiplier shown, but changes nothing in the game ([`unwired`] lists them so
//! the app can say so).

use osu_lazer::mod_select::model::{rate_of, Mod, ModDef, SettingValue};
use osu_menu::{Override, PlayOptions};

// `osu_menu::options::SPEED_MIN/MAX` (not exported by osu-menu)
const SPEED_MIN: f64 = 0.5;
const SPEED_MAX: f64 = 2.0;

/// The acronyms of the mods the game applies.
pub const WIRED: [&str; 25] = ["EZ", "HR", "HD", "TC", "FL", "NF", "SD", "PF", "DT", "NC", "HT", "DC", "DA", "AT", "CL", "CN", "TD", "BL", "RX", "AP", "SO", "ST", "AL", "SG", "AC"];

/// The options the selected `mods` stand for.
// shortcut: Nightcore's hit sounds and Difficulty Adjust's "Extended limits" are not applied (overrides stay within 0 to 10); upgrade with
// the game's audio and difficulty rules. Nightcore, Daycore and "Adjust pitch" are kept in `PlayOptions` and change the music's pitch.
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
    if let Some(fl) = mods.iter().find(|m| m.def.acronym == "FL") {
        o.flashlight = true;
        o.flashlight_size = fl.double("SizeMultiplier") as f32;
        o.flashlight_combo_size = fl.bool("ComboBasedSize");
        o.flashlight_follow_delay = fl.double("FollowDelay");
    }
    o.auto = has("AT");
    // Cinema is Autoplay with the playfield hidden; Touch Device changes nothing in play
    o.cinema = has("CN");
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
        for (property, which) in [("ApproachRate", Override::Ar), ("CircleSize", Override::Cs), ("OverallDifficulty", Override::Od), ("DrainRate", Override::Hp)] {
            if let Some(SettingValue::Difficulty(Some(v))) = da.setting(property) {
                o.set(which, Some(v));
            }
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
        add(&mut mods, "EZ");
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
    for (on, acronym) in [(o.no_fail, "NF"), (o.sudden_death, "SD"), (o.perfect, "PF")] {
        if on {
            add(&mut mods, acronym);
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
    if o.cinema {
        add(&mut mods, "CN");
    } else if o.auto {
        add(&mut mods, "AT");
    }
    mods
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
