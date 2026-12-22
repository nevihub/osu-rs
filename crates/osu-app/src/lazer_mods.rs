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

/// lazer: BeatmapLeaderboardScore.cs copies the configured mods, including custom speeds.
/// Reuse the replay writer and the preset reader so the same settings survive both routes.
pub(crate) fn mods_of_record(rec: &crate::scores::ScoreRecord) -> Vec<Mod> {
    let mut mods: Vec<osu_replay::ApiMod> = Vec::new();
    for m in crate::replays::api_mods(&rec.mods, rec.rate, &rec.mod_specs) {
        // Overrides can add a second DA to a score which already names it.
        if let Some(existing) = mods.iter_mut().find(|old| old.acronym == m.acronym) {
            existing.settings.extend(m.settings);
        } else {
            mods.push(m);
        }
    }
    let json = serde_json::to_string(&mods).expect("API mods use JSON values");
    osu_lazer::mod_select::presets::mods_from_api_json(&json)
}

/// The mods of the saved score `id` names (the leaderboard row's "Use these mods"); `None` when no listed score has
/// that id (the row's own lookup, as `watch_score` resolves it).
pub fn mods_of_score(id: &osu_lazer::song_select::details::ScoreId) -> Option<Vec<Mod>> {
    crate::scores::records_for(&id.md5).into_iter().find(|r| r.date_ms == id.date_ms).map(|r| mods_of_record(&r))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn record(mods: &[&str], rate: f64, specs: &[&str]) -> crate::scores::ScoreRecord {
        let mut r = crate::scores::tests::sample("aaaa", 1, 1, true);
        r.mods = mods.iter().map(|s| s.to_string()).collect();
        r.rate = rate;
        r.mod_specs = specs.iter().map(|s| s.to_string()).collect();
        r
    }

    fn find<'a>(mods: &'a [Mod], acronym: &str) -> &'a Mod {
        mods.iter().find(|m| m.def.acronym == acronym).expect("the mod")
    }

    /// "Use these mods": the score's custom rate, its Difficulty Adjust values and its mod settings come back, and
    /// become the play's options; the `AR9.5` codes themselves are not mods.
    #[test]
    fn a_saved_scores_mods_keep_their_rate_difficulty_adjust_and_settings() {
        let r = record(&["HD", "DT", "RD", "AR9.5", "CS5.0"], 1.3, &["HD:OnlyFadeApproachCircles=true", "RD:Seed=77;AngleSharpness=9"]);
        let mods = mods_of_record(&r);
        assert_eq!(find(&mods, "DT").double("SpeedChange"), 1.3);
        let da = find(&mods, "DA");
        assert_eq!(da.setting("ApproachRate"), Some(SettingValue::Difficulty(Some(9.5))));
        assert_eq!(da.setting("CircleSize"), Some(SettingValue::Difficulty(Some(5.0))));
        assert_eq!(da.setting("OverallDifficulty"), Some(SettingValue::Difficulty(None)));
        assert!(!da.bool("ExtendedLimits"));
        assert!(find(&mods, "HD").bool("OnlyFadeApproachCircles"));
        let rd = find(&mods, "RD");
        assert_eq!(rd.setting("Seed"), Some(SettingValue::Seed(Some(77))));
        assert_eq!(rd.double("AngleSharpness"), 9.0);
        assert!(mods.iter().all(|x| !matches!(x.def.acronym, "AR" | "CS")), "{mods:?}");

        let o = options_from_mods(&mods);
        assert_eq!(o.speed, 1.3);
        assert!(o.hidden && o.only_fade_approach_circles);
        assert_eq!((o.ar, o.cs, o.od, o.hp), (Some(9.5), Some(5.0), None, None));
        assert_eq!(o.map_mods.random, Some(RandomOptions { seed: Some(77), angle_sharpness: 9.0 }));
        assert!(!o.map_mods.extended_limits);
    }

    #[test]
    fn results_keep_custom_rates_and_difficulty_overrides() {
        let score = |codes: &[&str], rate| crate::lazer_flow::results_score(&record(codes, rate, &[]), vec![], &Default::default(), false, false);
        let custom = score(&["DT"], 1.3);
        assert!(custom.has_unranked_mods());
        assert_eq!(osu_lazer::song_select::footer_mods::extended_information(custom.configured_mod("DT").unwrap()), "1.30x");
        assert!(!score(&["DT"], 1.5).has_unranked_mods());
        assert_eq!(score(&["AR9.5"], 1.0).mods, ["DA"]);
        assert_eq!(score(&[], 1.25).mods, ["DT"]);
    }

    #[test]
    fn extended_difficulty_adjust_values_keep_extended_limits() {
        for (code, ar) in [("AR10.5", 10.5), ("AR-5.0", -5.0)] {
            let mods = mods_of_record(&record(&[code], 1.0, &[]));
            let da = find(&mods, "DA");
            assert!(da.bool("ExtendedLimits"), "{code}");
            assert_eq!(da.setting("ApproachRate"), Some(SettingValue::Difficulty(Some(ar))), "{code}");
            let o = options_from_mods(&mods);
            assert!(o.map_mods.extended_limits, "{code}");
            assert_eq!(o.ar, Some(ar), "{code}");
        }
    }

    #[test]
    fn the_saved_rate_stays_on_the_speed_mod_it_was_played_with() {
        // Nightcore keeps its name and its custom rate, Halftime likewise
        let mods = mods_of_record(&record(&["NC"], 1.25, &[]));
        assert_eq!(find(&mods, "NC").double("SpeedChange"), 1.25);
        let o = options_from_mods(&mods);
        assert!(o.nightcore);
        assert_eq!(o.speed, 1.25);
        let mods = mods_of_record(&record(&["HT"], 0.8, &[]));
        assert_eq!(find(&mods, "HT").double("SpeedChange"), 0.8);
        // a recorded rate with no speed mod gets the Double/Half Time that carries it (as its replay does)
        let mods = mods_of_record(&record(&["HD"], 0.8, &[]));
        assert_eq!(find(&mods, "HT").double("SpeedChange"), 0.8);
        // no mods and 1x: nothing
        assert!(mods_of_record(&record(&[], 1.0, &[])).is_empty());
    }

    /// The `mod_specs` a lazer-imported record carries (an enum as its index or its name, the other settings as
    /// written by lazer) come back as the mods' settings and reach the play's options.
    #[test]
    fn settings_written_by_the_lazer_import_come_back() {
        for reflection in ["MR:Reflection=1", "MR:Reflection=Vertical"] {
            let r = record(
                &["MR", "FL", "EZ"],
                1.0,
                &[reflection, "FL:SizeMultiplier=1.5;ComboBasedSize=false;FollowDelay=360", "EZ:Retries=5"],
            );
            let mods = mods_of_record(&r);
            assert_eq!(find(&mods, "MR").setting("Reflection"), Some(SettingValue::Enum(1)), "{reflection}");
            let fl = find(&mods, "FL");
            assert_eq!(fl.setting("SizeMultiplier"), Some(SettingValue::Float(1.5)));
            assert!(!fl.bool("ComboBasedSize"));
            assert_eq!(fl.double("FollowDelay"), 360.0);
            let o = options_from_mods(&mods);
            assert_eq!(o.map_mods.mirror, Some(1), "{reflection}");
            assert_eq!((o.flashlight_size, o.flashlight_combo_size, o.flashlight_follow_delay), (1.5, false, 360.0));
            assert_eq!(o.easy_retries, 5);
        }
    }

    #[test]
    fn use_these_mods_resolves_the_score_by_its_id() {
        use osu_lazer::song_select::details::ScoreId;
        // The score store is process-wide: hold the tests' lock (see `scores::test_lock`) for the whole test.
        let _lock = crate::scores::test_lock();
        let mut r = record(&["DT", "AR9.5"], 1.3, &[]);
        r.date_ms = 42;
        crate::scores::import_lazer(vec![r]);
        let id = ScoreId { md5: "aaaa".into(), date_ms: 42 };
        let mods = mods_of_score(&id).expect("the score resolves");
        assert_eq!(find(&mods, "DT").double("SpeedChange"), 1.3);
        assert_eq!(find(&mods, "DA").setting("ApproachRate"), Some(SettingValue::Difficulty(Some(9.5))));
        assert!(mods_of_score(&ScoreId { md5: "aaaa".into(), date_ms: 43 }).is_none());
        assert!(mods_of_score(&ScoreId { md5: "bbbb".into(), date_ms: 42 }).is_none());
        crate::scores::import_lazer(Vec::new());
    }
}
