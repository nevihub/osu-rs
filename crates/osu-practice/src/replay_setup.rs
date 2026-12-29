//! What a replay file sets up for the play that shows it, without the app: the file's mods as
//! osu-core's [`Mods`] plus the headless extras the judge's fail rule reads (Sudden Death,
//! Perfect, Target Practice). This is the headless half of the app's `replays::setup_of`: the
//! app reuses it and maps [`Extras`] onto its own play-only extras for the playfield.
//!
//! The one judgement this crate cannot make itself is which acronyms are Fun mods this game
//! does not play (that table lives in osu-lazer, which this crate must not depend on): callers
//! that need it pass it as `unavailable` to [`setup_of_with`]; [`setup_of`] drops none, and a
//! Fun mod in a replay then refuses at [`Mods::from_codes`] with its unknown-code error instead
//! of being dropped. The app passes the real table, so a watched replay behaves as it always did.

use osu_core::{FlashlightMod, Mods};
use osu_judge::FailConditions;
use osu_replay::{legacy_mod_codes, ApiMod, Osr};
use std::collections::BTreeMap;
use std::path::Path;

pub fn read(path: &Path) -> Result<Osr, String> {
    let bytes = std::fs::read(path).map_err(|e| format!("cannot read {}: {e}", path.display()))?;
    Osr::decode(&bytes).map_err(|e| format!("{}: {e}", path.display()))
}

/// Whether a Difficulty Adjust settings map holds a value outside the plain 0 to 10 ranges: only extended limits let such a
/// value be played (Approach Rate below 0, any of them above 10), so the flag is implied by the value itself.
fn da_settings_need_extended(settings: &BTreeMap<String, serde_json::Value>) -> bool {
    settings.iter().any(|(k, v)| {
        let Some(v) = v.as_f64() else { return false };
        matches!(k.as_str(), "circle_size" | "approach_rate" | "overall_difficulty" | "drain_rate") && !(0.0..=10.0).contains(&v)
    })
}

/// The mods of a play that osu-core's `Mods` does not hold, headless: exactly the booleans the
/// score flags, the fail rule and the app's play-only extras are built from.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Extras {
    pub only_fade_approach_circles: bool,
    pub traceable: bool,
    pub flashlight: Option<FlashlightMod>,
    pub no_fail: bool,
    pub sudden_death: bool,
    /// lazer: `OsuModSuddenDeath.FailOnSliderTail`.
    pub sudden_death_slider_tail: bool,
    pub perfect: bool,
    /// Sudden Death or Perfect restarting at once on fail.
    pub restart_on_fail: bool,
    /// Nightcore (speed above 1) or Daycore (below 1) instead of Double Time or Half Time.
    pub nightcore: bool,
    /// lazer: `OsuModDoubleTime.AdjustPitch` / `OsuModHalfTime.AdjustPitch`: the speed change is a
    /// frequency adjustment (pitch follows the speed) rather than a tempo adjustment (pitch kept).
    pub adjust_pitch: bool,
    pub target_practice: bool,
    /// Target Practice's metronome ticks.
    pub metronome: bool,
    pub blinds: bool,
    pub cinema: bool,
    pub touch_device: bool,
}

impl Extras {
    /// Puts No Fail, Blinds, Flashlight, Traceable and Hidden's "only fade approach circles" into
    /// the play's [`Mods`], which reads them for the score multiplier (lazer's
    /// `OsuScoreMultiplierCalculatorV2`). A Flashlight or only-fade already parsed into `mods` from
    /// codes is kept when the extras do not carry it.
    pub fn apply_score_flags(&self, mods: &mut Mods) {
        mods.no_fail = self.no_fail;
        mods.blinds = self.blinds;
        // lazer: OsuScoreMultiplierCalculatorV2 `Single<OsuModTraceable>` 1.02
        mods.traceable = self.traceable;
        if self.only_fade_approach_circles {
            mods.only_fade_approach_circles = true;
        }
        if let Some(fl) = self.flashlight {
            mods.flashlight = Some(fl.normalized());
        }
    }

    pub fn fail_conditions(&self) -> FailConditions {
        FailConditions { sudden_death: self.sudden_death || self.target_practice, slider_tail: self.sudden_death && self.sudden_death_slider_tail, perfect: self.perfect }
    }
}

/// Splits mod codes (`HD+FL+NF+DT`): the codes osu-core knows stay in the returned string, the
/// others fill the headless extras (with their default settings). The Fun-mod refusal the app's
/// `--mods` parsing adds is a caller-supplied `fun_error` (see [`split_codes_with`]), checked per
/// code in order, so an unknown setting in an early code still errors before a Fun mod later on.
pub fn split_codes(codes: &str) -> Result<(String, Extras), String> {
    split_codes_with(codes, &|_| None)
}

/// As [`split_codes`], with `fun_error(acronym)` naming the refusal for a code this game does not
/// play (`None` to let it fall through to the split below).
pub fn split_codes_with(codes: &str, fun_error: &dyn Fn(&str) -> Option<String>) -> Result<(String, Extras), String> {
    let mut extras = Extras::default();
    let mut core: Vec<&str> = Vec::new();
    for code in codes.split(|c: char| c == '+' || c == ',' || c.is_whitespace()).filter(|s| !s.is_empty()) {
        let acronym = code.split(':').next().unwrap_or(code).to_ascii_uppercase();
        if let Some(e) = fun_error(&acronym) {
            return Err(e);
        }
        match code.to_ascii_uppercase().as_str() {
            "TC" => extras.traceable = true,
            up if up == "FL" || up.starts_with("FL:") => {
                // `--mods FL:SizeMultiplier=1.5;ComboBasedSize=false;FollowDelay=240`: the settings
                // also go to osu-core, which carries them for the score multiplier
                let mut fl = FlashlightMod::default();
                for a in code.split_once(':').map_or("", |(_, s)| s).split(';').filter(|s| !s.is_empty()) {
                    match a.split_once('=') {
                        Some((k, v)) if k.eq_ignore_ascii_case("SizeMultiplier") => {
                            fl.size_multiplier = v.parse::<f32>().map_err(|_| format!("{up}: SizeMultiplier needs a number, got {v:?}"))?;
                        }
                        Some((k, v)) if k.eq_ignore_ascii_case("ComboBasedSize") => {
                            fl.combo_based_size = v.parse::<bool>().map_err(|_| format!("{up}: ComboBasedSize needs true or false, got {v:?}"))?;
                        }
                        Some((k, v)) if k.eq_ignore_ascii_case("FollowDelay") => {
                            fl.follow_delay = v.parse::<f64>().map_err(|_| format!("{up}: FollowDelay needs a number, got {v:?}"))?;
                        }
                        _ => return Err(format!("{up}: unknown setting {a:?}")),
                    }
                }
                // lazer: the mod's bindables clamp and round what they are given (`FlashlightMod::normalized`)
                extras.flashlight = Some(fl.normalized());
                core.push(code);
            }
            up if up.starts_with("HD:") => {
                // `HD:OnlyFadeApproachCircles=true`: osu-core carries it for the multiplier too
                for a in code.split_once(':').map_or("", |(_, s)| s).split(';').filter(|s| !s.is_empty()) {
                    match a.split_once('=') {
                        Some((k, v)) if k.eq_ignore_ascii_case("OnlyFadeApproachCircles") => {
                            extras.only_fade_approach_circles = v.parse::<bool>().map_err(|_| format!("{up}: OnlyFadeApproachCircles needs true or false, got {v:?}"))?;
                        }
                        _ => return Err(format!("{up}: unknown setting {a:?}")),
                    }
                }
                core.push(code);
            }
            up if up == "DT" || up.starts_with("DT:") || up == "HT" || up.starts_with("HT:") => {
                // lazer: OsuModDoubleTime/OsuModHalfTime `AdjustPitch` (a replay also carries it in its ApiMod settings)
                if let Some((_, settings)) = code.split_once(':') {
                    for a in settings.split(';').filter(|s| !s.is_empty()) {
                        if let Some((k, v)) = a.split_once('=')
                            && k.eq_ignore_ascii_case("AdjustPitch")
                        {
                            extras.adjust_pitch = match v.to_ascii_lowercase().as_str() {
                                "true" => true,
                                "false" => false,
                                _ => return Err(format!("{up}: AdjustPitch needs true or false, got {v:?}")),
                            };
                        }
                    }
                }
                core.push(code);
            }
            "NF" => extras.no_fail = true,
            up if up == "SD" || up.starts_with("SD:") || up == "PF" || up.starts_with("PF:") => {
                // `SD:Restart=true` (lazer's property names; PF restarts by default, SD does not)
                let sd = up.starts_with("SD");
                if sd {
                    extras.sudden_death = true;
                } else {
                    extras.perfect = true;
                }
                let mut restart = !sd;
                for a in code.split_once(':').map_or("", |(_, s)| s).split(';').filter(|s| !s.is_empty()) {
                    match a.split_once('=') {
                        Some((k, v)) if k.eq_ignore_ascii_case("Restart") => {
                            restart = v.parse::<bool>().map_err(|_| format!("{up}: Restart needs true or false, got {v:?}"))?
                        }
                        // lazer: OsuModSuddenDeath.FailOnSliderTail (proven against the oracle by `reference/golden/mods-proof/*.SDT.*`)
                        Some((k, v)) if sd && k.eq_ignore_ascii_case("FailOnSliderTail") => {
                            extras.sudden_death_slider_tail = v.parse::<bool>().map_err(|_| format!("{up}: FailOnSliderTail needs true or false, got {v:?}"))?
                        }
                        _ => return Err(format!("{up}: unknown setting {a:?}")),
                    }
                }
                extras.restart_on_fail = restart;
            }
            up if up == "TP" || up.starts_with("TP:") => {
                // `--mods TP:Seed=1;Metronome=false`: osu-core builds the map; the fail rule and the metronome are extras
                extras.target_practice = true;
                extras.metronome = !up.contains("METRONOME=FALSE");
                core.push(code);
            }
            up if up == "NC" || up.starts_with("NC:") || up == "DC" || up.starts_with("DC:") => {
                // osu-core applies the speed; the nightcore/daycore pitch and beats are an extra (as menu/replay set them)
                extras.nightcore = true;
                core.push(code);
            }
            "BL" => extras.blinds = true,
            "CN" => extras.cinema = true,
            "TD" => extras.touch_device = true,
            _ => core.push(code),
        }
    }
    if extras.traceable && core.iter().any(|c| c.eq_ignore_ascii_case("HD")) {
        return Err("Hidden and Traceable exclude each other".to_string());
    }
    if extras.no_fail && (extras.sudden_death || extras.perfect) || extras.sudden_death && extras.perfect {
        return Err("No Fail, Sudden Death and Perfect exclude each other".to_string());
    }
    Ok((core.join("+"), extras))
}

/// What a replay's mods set up for the play that shows it.
pub struct Setup {
    pub mods: Mods,
    pub extras: Extras,
}

/// The mods of a replay file, with no acronym refused as unavailable (see the module doc).
pub fn setup_of(osr: &Osr) -> Result<Setup, String> {
    setup_of_with(osr, &|_| false)
}

/// The mods of a replay file: osu-core's and the extras', with the speed the file's speed mod names (a Double Time or Half Time without
/// a `speed_change` is lazer's default 1.5 or 0.75; Nightcore and Daycore are the same speeds with the sound of the mod) and
/// Double Time / Half Time's `adjust_pitch` (frequency vs tempo). `unavailable` names the acronyms this game does not play (the Fun
/// mods): those are dropped, with a line, so the replay still opens.
pub fn setup_of_with(osr: &Osr, unavailable: &dyn Fn(&str) -> bool) -> Result<Setup, String> {
    let mut list: Vec<ApiMod> = match &osr.info {
        Some(i) if !i.mods.is_empty() || osr.legacy_mods == 0 => i.mods.clone(),
        _ => legacy_mod_codes(osr.legacy_mods).into_iter().map(|c| ApiMod { acronym: c.to_string(), settings: BTreeMap::new() }).collect(),
    };
    // lazer: LegacyScoreDecoder.Parse appends ModClassic to a stable replay's mods (as `Osr::mod_codes` does)
    if osr.version < osu_replay::FIRST_LAZER_VERSION && !list.iter().any(|m| m.acronym == "CL") {
        list.push(ApiMod { acronym: "CL".to_string(), settings: BTreeMap::new() });
    }
    // A Difficulty Adjust value outside the plain ranges could only have been played with extended limits on, so a file
    // that omits the flag (written before it was persisted) opens with it on rather than being refused by `Mods`.
    for m in &mut list {
        if m.acronym == "DA" && da_settings_need_extended(&m.settings) {
            m.settings.insert("extended_limits".to_string(), serde_json::json!(true));
        }
    }
    let mut codes: Vec<String> = Vec::new();
    let (mut rate, mut nightcore, mut adjust_pitch, mut only_fade) = (None, false, false, false);
    for m in &list {
        match m.acronym.as_str() {
            // lazer's Touch Device, Autoplay and ScoreV2 mods have no play in this game: drop them (the legacy-bits
            // path drops them in `legacy_mod_codes` already) so the replay still opens
            "TD" | "AT" | "SV2" => eprintln!("replay: dropping the {} mod, which this game does not play", m.acronym),
            // Hidden's only-fade setting is the playfield's (the app's extras); `apply_score_flags` below puts it in `Mods` too
            "HD" => {
                only_fade = m.settings.get("only_fade_approach_circles").and_then(serde_json::Value::as_bool).unwrap_or(false);
                codes.push("HD".to_string());
            }
            "DT" | "NC" | "HT" | "DC" => {
                let faster = matches!(m.acronym.as_str(), "DT" | "NC");
                nightcore |= matches!(m.acronym.as_str(), "NC" | "DC");
                if matches!(m.acronym.as_str(), "DT" | "HT") {
                    // lazer: ModDoubleTime/ModHalfTime AdjustPitch; Frequency when on, Tempo when off
                    adjust_pitch = m.settings.get("adjust_pitch").and_then(serde_json::Value::as_bool).unwrap_or(false);
                }
                rate = Some(m.settings.get("speed_change").and_then(serde_json::Value::as_f64).unwrap_or(if faster { 1.5 } else { 0.75 }));
                codes.push(if faster { "DT" } else { "HT" }.to_string());
            }
            // osu-rs: a lazer replay that carries a Fun mod still opens (docs/LAZER-PORT.md); the mod itself is not played.
            // `osr.info` keeps it, so results still show it. Picking one stays refused in the app's `split_codes`.
            a if unavailable(a) => {
                eprintln!("replay: dropping the {a} mod, which this game does not play");
            }
            _ => codes.push(m.to_code()),
        }
    }
    let (core, mut extras) = split_codes(&codes.join("+"))?;
    extras.nightcore = nightcore;
    extras.adjust_pitch = adjust_pitch;
    extras.only_fade_approach_circles = only_fade;
    let mut mods = Mods::from_codes(&core).map_err(|e| format!("the replay's mods: {e}"))?;
    if let Some(r) = rate {
        mods.rate = r;
    }
    // No Fail, Blinds, Flashlight and only-fade Hidden reach the judge's mods (the score multiplier) from the extras
    extras.apply_score_flags(&mut mods);
    Ok(Setup { mods, extras })
}

#[cfg(test)]
mod tests {
    use super::*;
    use osu_replay::SoloScoreInfo;
    use std::collections::BTreeMap;

    fn with_mod(acronym: &str, settings: &[(&str, serde_json::Value)]) -> Osr {
        let mut osr = Osr::new(&"a".repeat(32), "tester");
        osr.version = osu_replay::FIRST_LAZER_VERSION;
        osr.info = Some(SoloScoreInfo {
            mods: vec![ApiMod { acronym: acronym.to_string(), settings: settings.iter().map(|(k, v)| ((*k).to_string(), v.clone())).collect::<BTreeMap<_, _>>() }],
            ..SoloScoreInfo::default()
        });
        osr
    }

    #[test]
    fn replay_speed_mods_keep_adjust_pitch_for_frequency_vs_tempo() {
        // lazer: ModDoubleTime/ModHalfTime AdjustPitch is a saved ApiMod setting; true scales Frequency (pitch follows
        // speed), false scales Tempo (pitch kept).
        let dt = setup_of(&with_mod("DT", &[("speed_change", serde_json::json!(1.25)), ("adjust_pitch", serde_json::json!(true))])).unwrap();
        assert_eq!(dt.mods.rate, 1.25);
        assert!(dt.extras.adjust_pitch && !dt.extras.nightcore);
        let dt_default = setup_of(&with_mod("DT", &[("speed_change", serde_json::json!(1.25))])).unwrap();
        assert!(!dt_default.extras.adjust_pitch && !dt_default.extras.nightcore);
        let ht = setup_of(&with_mod("HT", &[("speed_change", serde_json::json!(0.8)), ("adjust_pitch", serde_json::json!(true))])).unwrap();
        assert_eq!(ht.mods.rate, 0.8);
        assert!(ht.extras.adjust_pitch);
        // Nightcore and Daycore always choose their own fixed pitch, so a stray key does not turn AdjustPitch on.
        let nc = setup_of(&with_mod("NC", &[("speed_change", serde_json::json!(1.3)), ("adjust_pitch", serde_json::json!(true))])).unwrap();
        assert!(nc.extras.nightcore && !nc.extras.adjust_pitch);
        // The --mods path carries the same setting into the app's extras.
        let (_, extras) = split_codes("DT:AdjustPitch=true").unwrap();
        assert!(extras.adjust_pitch);
        let (_, extras) = split_codes("HT:AdjustPitch=false").unwrap();
        assert!(!extras.adjust_pitch);
    }

    #[test]
    fn replay_accuracy_challenge_reads_lazers_numeric_enum_values() {
        // lazer: APIMod carries enums as numbers ("1" Standard, "0" MaximumAchievable); Bindable<T>.Parse uses Enum.Parse.
        for (value, want) in [(serde_json::json!(1), osu_core::AccuracyMode::Standard), (serde_json::json!(0), osu_core::AccuracyMode::MaximumAchievable), (serde_json::json!("1"), osu_core::AccuracyMode::Standard)] {
            let setup = setup_of(&with_mod("AC", &[("accuracy_judge_mode", value), ("minimum_accuracy", serde_json::json!(0.97))])).unwrap();
            let ac = setup.mods.assist.accuracy_challenge.expect("Accuracy Challenge");
            assert_eq!(ac.mode, want);
            assert_eq!(ac.minimum_accuracy, 0.97);
        }
    }

    #[test]
    fn nightcore_and_daycore_split_keep_the_flag_and_settings() {
        for (code, rate) in [("NC", 1.5), ("NC:SpeedChange=1.3", 1.3), ("DC", 0.75), ("DC:SpeedChange=0.8", 0.8)] {
            let (core, extras) = split_codes(code).unwrap();
            assert_eq!(core, code);
            assert!(extras.nightcore, "{code}");
            let mods = Mods::from_codes(&core).unwrap();
            assert_eq!(mods.rate, rate, "{code}");
        }
        let (core, extras) = split_codes("HD+NF+FL+NC").unwrap();
        assert_eq!(core, "HD+FL+NC");
        assert!(extras.nightcore && extras.no_fail && extras.flashlight.is_some());
        let (core, extras) = split_codes("hd+dc").unwrap();
        assert_eq!(core, "hd+dc");
        assert!(extras.nightcore);
        assert_eq!(Mods::from_codes(&core).unwrap().rate, 0.75);
    }

    #[test]
    fn nightcore_daycore_keep_split_conflict_checks() {
        assert!(split_codes("HD+TC+NC").is_err());
        assert!(split_codes("NF+SD+NC").is_err());
        assert!(split_codes("NC:SpeedChange=1.3+HD").unwrap().1.nightcore);
    }
}
