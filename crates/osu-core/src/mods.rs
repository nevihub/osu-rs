//! The mods that change what the map builder produces.
//!
//! lazer: OsuModHardRock.cs, OsuModEasy.cs (ModEasy.cs, ModHardRock.cs), OsuModDifficultyAdjust.cs
//! (ModDifficultyAdjust.cs), OsuModHidden.cs. Double time and half time only change the audio
//! rate; they alter no object value, so they appear here as `rate` alone.

use crate::difficulty::Difficulty;
use crate::error::Error;

/// Optional absolute difficulty values, like lazer's Difficulty Adjust mod.
#[derive(Clone, Copy, Default, PartialEq, Debug)]
pub struct DifficultyOverrides {
    pub cs: Option<f32>,
    pub ar: Option<f32>,
    pub od: Option<f32>,
    pub hp: Option<f32>,
}

impl DifficultyOverrides {
    pub fn is_empty(&self) -> bool {
        self.cs.is_none() && self.ar.is_none() && self.od.is_none() && self.hp.is_none()
    }
}

/// The settings of the Classic mod (`CL`). Every default is on, like lazer's.
///
/// lazer: OsuModClassic.cs (`NoSliderHeadAccuracy`, `ClassicNoteLock`, `AlwaysPlayTailSample`, `FadeHitCircleEarly`, `ClassicHealth`).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct ClassicMod {
    /// Scores sliders proportionally to the number of ticks hit (`Slider.ClassicSliderBehaviour`).
    pub no_slider_head_accuracy: bool,
    /// Applies note lock to the full hit window (`LegacyHitPolicy`) and keeps a hit slider head blocking input.
    pub classic_note_lock: bool,
    /// Always plays a slider's tail sample (`DrawableSliderTail.SamplePlaysOnlyOnHit` off).
    pub always_play_tail_sample: bool,
    /// Fade hit circles out into a miss, rather than after it.
    pub fade_hit_circle_early: bool,
    /// `OsuLegacyHealthProcessor` instead of `OsuHealthProcessor`.
    pub classic_health: bool,
}

impl Default for ClassicMod {
    fn default() -> Self {
        Self { no_slider_head_accuracy: true, classic_note_lock: true, always_play_tail_sample: true, fade_hit_circle_early: true, classic_health: true }
    }
}

impl ClassicMod {
    /// Sets the setting named like lazer's property (`NoSliderHeadAccuracy`, ...) from `"true"` or `"false"`.
    pub fn set(&mut self, property: &str, value: &str) -> Result<(), Error> {
        let v = match value.to_ascii_lowercase().as_str() {
            "true" => true,
            "false" => false,
            other => return Err(Error::InvalidMods(format!("Classic setting {property} needs true or false, got {other:?}"))),
        };
        match property {
            "NoSliderHeadAccuracy" => self.no_slider_head_accuracy = v,
            "ClassicNoteLock" => self.classic_note_lock = v,
            "AlwaysPlayTailSample" => self.always_play_tail_sample = v,
            "FadeHitCircleEarly" => self.fade_hit_circle_early = v,
            "ClassicHealth" => self.classic_health = v,
            other => return Err(Error::InvalidMods(format!("the Classic mod has no setting {other:?}"))),
        }
        Ok(())
    }
}

/// Which of lazer's two input-blocking mods is on. lazer: InputBlockingMod (OsuModAlternate, OsuModSingleTap).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum InputBlock {
    /// lazer: OsuModAlternate: a press of the key that was accepted last is blocked.
    Alternate,
    /// lazer: OsuModSingleTap: a press of any key but the first accepted one is blocked.
    SingleTap,
}

/// Which accuracy Accuracy Challenge watches. lazer: ModAccuracyChallenge.AccuracyMode (the default is the first value).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum AccuracyMode {
    MaximumAchievable,
    Standard,
}

/// lazer: ModAccuracyChallenge and its three settings.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct AccuracyChallenge {
    /// `MinimumAccuracy`, 0.6 to 0.999 in steps of 0.001; the play fails when the accuracy goes below it.
    pub minimum_accuracy: f64,
    /// `AccuracyJudgeMode`
    pub mode: AccuracyMode,
    /// `Restart` (ModFailCondition): restart the play automatically when it fails.
    pub restart: bool,
}

impl Default for AccuracyChallenge {
    fn default() -> Self {
        Self { minimum_accuracy: 0.9, mode: AccuracyMode::MaximumAchievable, restart: false }
    }
}

impl AccuracyChallenge {
    /// Sets the setting named like lazer's property (`MinimumAccuracy`, `AccuracyJudgeMode`, `Restart`) from text.
    pub fn set(&mut self, property: &str, value: &str) -> Result<(), Error> {
        match property {
            "MinimumAccuracy" => {
                let v: f64 = value.parse().map_err(|_| Error::InvalidMods(format!("Accuracy Challenge setting MinimumAccuracy needs a number, got {value:?}")))?;
                // lazer: BindableDouble MinValue 0.6, MaxValue 0.999, Precision 0.001
                self.minimum_accuracy = ((v.clamp(0.6, 0.999) / 0.001).round() * 0.001).clamp(0.6, 0.999);
            }
            "AccuracyJudgeMode" => {
                self.mode = match value {
                    "MaximumAchievable" => AccuracyMode::MaximumAchievable,
                    "Standard" => AccuracyMode::Standard,
                    other => return Err(Error::InvalidMods(format!("Accuracy Challenge setting AccuracyJudgeMode is MaximumAchievable or Standard, got {other:?}"))),
                }
            }
            "Restart" => self.restart = parse_bool("Accuracy Challenge", property, value)?,
            other => return Err(Error::InvalidMods(format!("the Accuracy Challenge mod has no setting {other:?}"))),
        }
        Ok(())
    }
}

fn parse_bool(mod_name: &str, property: &str, value: &str) -> Result<bool, Error> {
    match value.to_ascii_lowercase().as_str() {
        "true" => Ok(true),
        "false" => Ok(false),
        other => Err(Error::InvalidMods(format!("{mod_name} setting {property} needs true or false, got {other:?}"))),
    }
}

/// The input, assist and judging mods: Relax, Autopilot, Spun Out, Strict Tracking, Alternate, Single Tap and Accuracy Challenge.
/// They change no object, only how the judge reads input and what it counts (Strict Tracking: the slider tail).
///
/// lazer: OsuModRelax, OsuModAutopilot, OsuModSpunOut, OsuModStrictTracking, OsuModAlternate, OsuModSingleTap, OsuModAccuracyChallenge.
#[derive(Clone, Copy, PartialEq, Debug, Default)]
pub struct AssistMods {
    pub relax: bool,
    pub autopilot: bool,
    pub spun_out: bool,
    pub strict_tracking: bool,
    pub input_block: Option<InputBlock>,
    pub accuracy_challenge: Option<AccuracyChallenge>,
}

impl AssistMods {
    pub const fn none() -> Self {
        Self { relax: false, autopilot: false, spun_out: false, strict_tracking: false, input_block: None, accuracy_challenge: None }
    }

    /// Whether none of the mods is on.
    pub fn is_none(&self) -> bool {
        *self == Self::none()
    }
}

/// A set of mods. `rate` is 1.0 normally, 1.5 for double time and 0.75 for half time.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Mods {
    pub hard_rock: bool,
    pub easy: bool,
    pub hidden: bool,
    pub rate: f64,
    pub overrides: DifficultyOverrides,
    /// The Classic mod, with its settings, when it is on.
    pub classic: Option<ClassicMod>,
    /// The input, assist and judging mods.
    pub assist: AssistMods,
}

impl Default for Mods {
    fn default() -> Self {
        Self::none()
    }
}

impl Mods {
    /// No mods.
    pub const fn none() -> Self {
        Self {
            hard_rock: false,
            easy: false,
            hidden: false,
            rate: 1.0,
            overrides: DifficultyOverrides { cs: None, ar: None, od: None, hp: None },
            classic: None,
            assist: AssistMods::none(),
        }
    }

    /// Parses codes such as `"HR+DT"`, `"NM"` or `"EZ HT"`. Accepted: NM, HR, EZ, HD, DT, HT, CL and the assist mods RX, AP, SO, ST, AL,
    /// SG and AC. `CL` and `AC` take settings: `CL:ClassicNoteLock=false;ClassicHealth=false`, `AC:MinimumAccuracy=0.95;Restart=true`
    /// (lazer's property names; no `+`, `,` or space inside).
    pub fn from_codes(codes: &str) -> Result<Self, Error> {
        let mut m = Mods::none();
        for code in codes.split(|c: char| c == '+' || c == ',' || c.is_whitespace()).filter(|s| !s.is_empty()) {
            let (acronym, settings) = match code.split_once(':') {
                Some((a, s)) => (a, Some(s)),
                None => (code, None),
            };
            let acronym = acronym.to_ascii_uppercase();

            if settings.is_some() && !matches!(acronym.as_str(), "CL" | "AC") {
                return Err(Error::InvalidMods(format!("mod {acronym:?} has no settings here")));
            }

            let assignments = |settings: Option<&str>| -> Result<Vec<(String, String)>, Error> {
                settings
                    .unwrap_or("")
                    .split(';')
                    .filter(|s| !s.is_empty())
                    .map(|a| a.split_once('=').map(|(k, v)| (k.to_string(), v.to_string())).ok_or_else(|| Error::InvalidMods(format!("setting {a:?} is not name=value"))))
                    .collect()
            };

            match acronym.as_str() {
                "NM" => {}
                "CL" => {
                    let mut c = ClassicMod::default();
                    for (k, v) in assignments(settings)? {
                        c.set(&k, &v)?;
                    }
                    m.classic = Some(c);
                }
                "AC" => {
                    let mut c = AccuracyChallenge::default();
                    for (k, v) in assignments(settings)? {
                        c.set(&k, &v)?;
                    }
                    m.assist.accuracy_challenge = Some(c);
                }
                "HR" => m.hard_rock = true,
                "EZ" => m.easy = true,
                "HD" => m.hidden = true,
                "DT" => m.rate = 1.5,
                "HT" => m.rate = 0.75,
                "RX" => m.assist.relax = true,
                "AP" => m.assist.autopilot = true,
                "SO" => m.assist.spun_out = true,
                "ST" => m.assist.strict_tracking = true,
                "AL" | "SG" => {
                    let block = if acronym == "AL" { InputBlock::Alternate } else { InputBlock::SingleTap };
                    if m.assist.input_block.is_some_and(|b| b != block) {
                        return Err(Error::InvalidMods("AL and SG cannot be combined".into()));
                    }
                    m.assist.input_block = Some(block);
                }
                other => return Err(Error::InvalidMods(format!("unknown mod code {other:?}"))),
            }
        }
        m.check()?;
        Ok(m)
    }

    /// Mod codes in alphabetical order, as used in golden file names. Empty for no mods.
    pub fn codes(&self) -> Vec<&'static str> {
        let mut v = Vec::new();
        if self.assist.accuracy_challenge.is_some() {
            v.push("AC");
        }
        if self.assist.input_block == Some(InputBlock::Alternate) {
            v.push("AL");
        }
        if self.assist.autopilot {
            v.push("AP");
        }
        if self.classic.is_some() {
            v.push("CL");
        }
        if self.rate > 1.0 {
            v.push("DT");
        }
        if self.easy {
            v.push("EZ");
        }
        if self.hidden {
            v.push("HD");
        }
        if self.hard_rock {
            v.push("HR");
        }
        if self.rate < 1.0 {
            v.push("HT");
        }
        if self.assist.relax {
            v.push("RX");
        }
        if self.assist.input_block == Some(InputBlock::SingleTap) {
            v.push("SG");
        }
        if self.assist.spun_out {
            v.push("SO");
        }
        if self.assist.strict_tracking {
            v.push("ST");
        }
        v
    }

    /// Rejects the combinations lazer calls incompatible.
    pub fn check(&self) -> Result<(), Error> {
        let a = &self.assist;
        let bad = |what: &str| Err(Error::InvalidMods(what.into()));
        if self.hard_rock && self.easy {
            return bad("HR and EZ cannot be combined");
        }
        if (self.hard_rock || self.easy) && !self.overrides.is_empty() {
            return bad("difficulty overrides cannot be combined with HR or EZ");
        }
        if !(self.rate > 0.0 && self.rate.is_finite()) {
            return Err(Error::InvalidMods(format!("rate must be positive, got {}", self.rate)));
        }
        // lazer: OsuModRelax.IncompatibleMods (Autopilot, Alternate, Single Tap), OsuModAutopilot (Spun Out, Relax),
        // ModAccuracyChallenge (Easy with extra lives, Perfect), OsuModStrictTracking (Classic).
        if a.relax && (a.autopilot || a.input_block.is_some()) {
            return bad("RX cannot be combined with AP, AL or SG");
        }
        if a.autopilot && a.spun_out {
            return bad("AP and SO cannot be combined");
        }
        if a.accuracy_challenge.is_some() && self.easy {
            return bad("AC and EZ cannot be combined");
        }
        if a.strict_tracking && self.classic.is_some() {
            return bad("ST and CL cannot be combined");
        }
        Ok(())
    }

    /// Applies the difficulty-changing mods in lazer's order and with its float types.
    ///
    /// lazer: ModEasy.ApplyToDifficulty + OsuModEasy.ApplyToDifficulty, ModHardRock.ApplyToDifficulty +
    /// OsuModHardRock.ApplyToDifficulty, ModDifficultyAdjust/OsuModDifficultyAdjust.ApplySettings.
    pub fn apply_to_difficulty(&self, d: &mut Difficulty) {
        if self.easy {
            const ADJUST_RATIO: f32 = 0.5;
            d.cs *= ADJUST_RATIO;
            d.ar *= ADJUST_RATIO;
            d.hp *= ADJUST_RATIO;
            d.od *= ADJUST_RATIO;
        }

        if self.hard_rock {
            const ADJUST_RATIO: f32 = 1.4;
            d.hp = (d.hp * ADJUST_RATIO).min(10.0);
            d.od = (d.od * ADJUST_RATIO).min(10.0);
            d.cs = (d.cs * 1.3f32).min(10.0); // CS uses a custom 1.3 ratio.
            d.ar = (d.ar * ADJUST_RATIO).min(10.0);
        }

        let o = &self.overrides;
        if let Some(v) = o.hp {
            d.hp = v;
        }
        if let Some(v) = o.od {
            d.od = v;
        }
        if let Some(v) = o.cs {
            d.cs = v;
        }
        if let Some(v) = o.ar {
            d.ar = v;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn base() -> Difficulty {
        Difficulty { cs: 4.0, ar: 9.0, od: 8.0, hp: 5.0, slider_multiplier: 1.4, slider_tick_rate: 1.0 }
    }

    #[test]
    fn classic_parses_with_lazer_defaults_and_settings() {
        let c = Mods::from_codes("CL").unwrap().classic.expect("classic");
        assert!(c.no_slider_head_accuracy && c.classic_note_lock && c.always_play_tail_sample && c.fade_hit_circle_early && c.classic_health);
        let c = Mods::from_codes("CL:ClassicNoteLock=false;ClassicHealth=false").unwrap().classic.expect("classic");
        assert!(!c.classic_note_lock && !c.classic_health && c.no_slider_head_accuracy);
        assert!(Mods::from_codes("CL:Nope=true").is_err());
        assert!(Mods::from_codes("HR:ClassicNoteLock=false").is_err());
        assert!(Mods::from_codes("NM").unwrap().classic.is_none());
    }

    #[test]
    fn the_assist_mods_parse_and_print_back() {
        assert!(Mods::from_codes("NM").unwrap().assist.is_none());
        let a = Mods::from_codes("RX").unwrap().assist;
        assert!(a.relax && !a.autopilot && a.input_block.is_none());
        assert!(Mods::from_codes("AP").unwrap().assist.autopilot);
        assert!(Mods::from_codes("SO").unwrap().assist.spun_out);
        assert!(Mods::from_codes("ST").unwrap().assist.strict_tracking);
        assert_eq!(Mods::from_codes("AL").unwrap().assist.input_block, Some(InputBlock::Alternate));
        assert_eq!(Mods::from_codes("SG").unwrap().assist.input_block, Some(InputBlock::SingleTap));

        let m = Mods::from_codes("HD,RX,ST").unwrap();
        assert_eq!(m.codes(), ["HD", "RX", "ST"]);
    }

    #[test]
    fn accuracy_challenge_has_lazers_defaults_and_settings() {
        let c = Mods::from_codes("AC").unwrap().assist.accuracy_challenge.expect("accuracy challenge");
        assert_eq!(c.minimum_accuracy, 0.9);
        assert_eq!(c.mode, AccuracyMode::MaximumAchievable);
        assert!(!c.restart);

        let c = Mods::from_codes("AC:MinimumAccuracy=0.97;AccuracyJudgeMode=Standard;Restart=true").unwrap().assist.accuracy_challenge.unwrap();
        assert_eq!(c.minimum_accuracy, 0.97);
        assert_eq!(c.mode, AccuracyMode::Standard);
        assert!(c.restart);

        // the range is 0.6 to 0.999
        assert_eq!(Mods::from_codes("AC:MinimumAccuracy=0.1").unwrap().assist.accuracy_challenge.unwrap().minimum_accuracy, 0.6);
        assert_eq!(Mods::from_codes("AC:MinimumAccuracy=1").unwrap().assist.accuracy_challenge.unwrap().minimum_accuracy, 0.999);
        assert!(Mods::from_codes("AC:Nope=1").is_err());
        assert!(Mods::from_codes("RX:Restart=true").is_err());
    }

    #[test]
    fn assist_mods_that_lazer_excludes_each_other_are_refused() {
        for bad in ["RX,AP", "RX,AL", "RX,SG", "AP,SO", "AL,SG", "AC,EZ", "ST,CL"] {
            assert!(Mods::from_codes(bad).is_err(), "{bad} should be refused");
        }

        for good in ["RX,SO", "AP,ST", "AL,ST", "SO,ST", "AC,HR", "RX,AC"] {
            assert!(Mods::from_codes(good).is_ok(), "{good} should be accepted");
        }
    }

    #[test]
    fn hard_rock_scales_and_caps() {
        let mut d = base();
        Mods::from_codes("HR").unwrap().apply_to_difficulty(&mut d);
        assert_eq!(d.hp, 5.0f32 * 1.4f32);
        assert_eq!(d.od, 10.0); // 8 * 1.4 = 11.2 -> 10
        assert_eq!(d.cs, 4.0f32 * 1.3f32);
        assert_eq!(d.ar, 10.0); // 9 * 1.4 = 12.6 -> 10
        assert_eq!(d.slider_multiplier, 1.4);
    }

    #[test]
    fn easy_halves_everything() {
        let mut d = base();
        Mods::from_codes("EZ").unwrap().apply_to_difficulty(&mut d);
        assert_eq!((d.cs, d.ar, d.od, d.hp), (2.0, 4.5, 4.0, 2.5));
    }

    #[test]
    fn rate_mods_change_no_difficulty_value() {
        let mut d = base();
        let m = Mods::from_codes("DT").unwrap();
        m.apply_to_difficulty(&mut d);
        assert_eq!(d, base());
        assert_eq!(m.rate, 1.5);
        assert_eq!(Mods::from_codes("HT").unwrap().rate, 0.75);
    }

    #[test]
    fn overrides_replace_values() {
        let mut d = base();
        let m = Mods { overrides: DifficultyOverrides { ar: Some(10.3), cs: Some(6.5), ..Default::default() }, ..Mods::none() };
        m.check().unwrap();
        m.apply_to_difficulty(&mut d);
        assert_eq!((d.cs, d.ar, d.od, d.hp), (6.5, 10.3, 8.0, 5.0));
    }

    #[test]
    fn incompatible_combinations_fail() {
        assert!(Mods::from_codes("HR+EZ").is_err());
        assert!(Mods::from_codes("XX").is_err());
        let m = Mods { hard_rock: true, overrides: DifficultyOverrides { cs: Some(3.0), ..Default::default() }, ..Mods::none() };
        assert!(m.check().is_err());
    }

    #[test]
    fn codes_are_alphabetical() {
        assert_eq!(Mods::from_codes("HR+DT").unwrap().codes(), vec!["DT", "HR"]);
        assert_eq!(Mods::from_codes("HT+EZ").unwrap().codes(), vec!["EZ", "HT"]);
        assert!(Mods::from_codes("NM").unwrap().codes().is_empty());
    }
}
