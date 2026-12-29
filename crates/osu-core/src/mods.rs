//! The mods that change what the map builder produces.
//!
//! lazer: OsuModHardRock.cs, OsuModEasy.cs (ModEasy.cs, ModHardRock.cs), OsuModDifficultyAdjust.cs
//! (ModDifficultyAdjust.cs), OsuModHidden.cs. Double time and half time only change the audio
//! rate; they alter no object value, so they appear here as `rate` alone.

use crate::difficulty::Difficulty;
use crate::error::Error;
use crate::generate::{MirrorMod, MirrorType, RandomMod, TargetPracticeMod};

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

/// The settings of the Flashlight mod (`FL`).
///
/// lazer: OsuModFlashlight.cs (`SizeMultiplier` 0.5 to 2, `ComboBasedSize` default true, `FollowDelay` 120 to 1200).
/// Only `SizeMultiplier` and `ComboBasedSize` change the score multiplier; `FollowDelay` is carried so the visuals and
/// the judge see the same mod.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct FlashlightMod {
    pub size_multiplier: f32,
    pub combo_based_size: bool,
    pub follow_delay: f64,
}

impl Default for FlashlightMod {
    fn default() -> Self {
        Self { size_multiplier: 1.0, combo_based_size: true, follow_delay: 120.0 }
    }
}

/// lazer: `BindableNumber<T>.setValue`: clamp to Min/Max, then round to a multiple of Precision
/// (`Math.Round` on decimals, ties to even). Emulated in f64, which agrees except on exact binary ties.
fn clamped_rounded_f64(v: f64, min: f64, max: f64, precision: f64) -> f64 {
    ((v.clamp(min, max) / precision).round_ties_even() * precision).clamp(min, max)
}

fn clamped_rounded_f32(v: f32, min: f32, max: f32, precision: f32) -> f32 {
    clamped_rounded_f64(f64::from(v), f64::from(min), f64::from(max), f64::from(precision)) as f32
}

impl FlashlightMod {
    /// The settings as lazer's bindables hold them: clamped to their range, then rounded to their precision
    /// (lazer: OsuModFlashlight `SizeMultiplier` 0.5 to 2 by 0.1, `FollowDelay` 120 to 1200 by 120; `BindableNumber.setValue`).
    pub fn normalized(self) -> Self {
        Self {
            size_multiplier: clamped_rounded_f32(self.size_multiplier, 0.5, 2.0, 0.1),
            combo_based_size: self.combo_based_size,
            follow_delay: clamped_rounded_f64(self.follow_delay, 120.0, 1200.0, 120.0),
        }
    }

    /// Sets the setting named like lazer's property (`SizeMultiplier`, `ComboBasedSize`, `FollowDelay`) from text.
    pub fn set(&mut self, property: &str, value: &str) -> Result<(), Error> {
        match property {
            "SizeMultiplier" => {
                // lazer: OsuModFlashlight.SizeMultiplier BindableFloat: 0.5 to 2, precision 0.1
                let v = value.parse::<f32>().map_err(|_| Error::InvalidMods(format!("Flashlight SizeMultiplier needs a number, got {value:?}")))?;
                self.size_multiplier = clamped_rounded_f32(v, 0.5, 2.0, 0.1);
            }
            "ComboBasedSize" => self.combo_based_size = parse_bool("Flashlight", property, value)?,
            "FollowDelay" => {
                // lazer: OsuModFlashlight.FollowDelay BindableDouble: 120 to 1200, precision 120
                let v = value.parse::<f64>().map_err(|_| Error::InvalidMods(format!("Flashlight FollowDelay needs a number, got {value:?}")))?;
                self.follow_delay = clamped_rounded_f64(v, 120.0, 1200.0, 120.0);
            }
            other => return Err(Error::InvalidMods(format!("the Flashlight mod has no setting {other:?}"))),
        }
        Ok(())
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
                    "MaximumAchievable" | "0" => AccuracyMode::MaximumAchievable,
                    "Standard" | "1" => AccuracyMode::Standard,
                    other => return Err(Error::InvalidMods(format!("Accuracy Challenge setting AccuracyJudgeMode is MaximumAchievable, Standard, 0 or 1, got {other:?}"))),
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
    /// lazer: `ModEasyWithExtraLives.Retries` (default 2): the extra lives of Easy. Read only with `easy`.
    pub easy_retries: u32,
    pub hidden: bool,
    /// lazer: `OsuModHidden.OnlyFadeApproachCircles`. Read only with `hidden`; it lowers Hidden's score multiplier to 1.02.
    pub only_fade_approach_circles: bool,
    /// The Flashlight mod, with its settings, when it is on. Like `no_fail` and `blinds` below it is here for the score
    /// multiplier (the game keeps the drawable with its other play-only mods, so it is not part of [`Mods::codes`]).
    pub flashlight: Option<FlashlightMod>,
    pub rate: f64,
    pub overrides: DifficultyOverrides,
    /// The Classic mod, with its settings, when it is on.
    pub classic: Option<ClassicMod>,
    /// Mirror (`MR`), with its flipped axes.
    pub mirror: Option<MirrorMod>,
    /// Random (`RD`), with its seed and angle sharpness.
    pub random: Option<RandomMod>,
    /// Target Practice (`TP`), with its seed and metronome setting.
    pub target_practice: Option<TargetPracticeMod>,
    /// The input, assist and judging mods.
    pub assist: AssistMods,
    /// No Fail (`NF`) and Blinds (`BL`) change no rule of the map or the judge; they are here for the score multiplier only
    /// (lazer: `OsuScoreMultiplierCalculatorV2`: 0.5 and 1.24). Not part of [`Mods::codes`]: the game keeps them with its other
    /// play-only mods.
    pub no_fail: bool,
    pub blinds: bool,
    /// Traceable (`TC`) is here for the score multiplier only, like `no_fail` and `blinds` above (lazer:
    /// `OsuScoreMultiplierCalculatorV2`: `Single<OsuModTraceable>` 1.02, and with Blinds the combination's 1.24 alone).
    /// Not part of [`Mods::codes`]: the game keeps it with its other play-only mods.
    pub traceable: bool,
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
            easy_retries: 2,
            hidden: false,
            only_fade_approach_circles: false,
            flashlight: None,
            rate: 1.0,
            overrides: DifficultyOverrides { cs: None, ar: None, od: None, hp: None },
            classic: None,
            mirror: None,
            random: None,
            target_practice: None,
            assist: AssistMods::none(),
            no_fail: false,
            blinds: false,
            traceable: false,
        }
    }

    /// Parses codes such as `"HR+DT"`, `"NM"` or `"EZ HT"`. Accepted: NM, HR, EZ, HD, FL, TC, NF, BL, DT, NC, HT, DC, CL and the assist mods RX, AP, SO, ST, AL,
    /// SG and AC. `CL` and `AC` take settings: `CL:ClassicNoteLock=false;ClassicHealth=false`, `AC:MinimumAccuracy=0.95;Restart=true`;
    /// `HD` and `FL` take theirs: `HD:OnlyFadeApproachCircles=true`, `FL:SizeMultiplier=1.5;ComboBasedSize=false`
    /// The rate mods take `SpeedChange` (`DT:SpeedChange=1.3`, `NC:SpeedChange=1.3`, `HT:SpeedChange=0.8`, `DC:SpeedChange=0.8`);
    /// DT and HT also take `AdjustPitch`, which `Mods` does not carry (the app's extras own the pitch mode).
    /// The map mods take settings too: `MR:Reflection=Both`, `RD:Seed=1234;AngleSharpness=5`, `TP:Seed=1234;Metronome=false`,
    /// `DA:ExtendedLimits=true;ApproachRate=11`, `EZ:Retries=5`. A Random or Target Practice code without `Seed` draws a seed
    /// (lazer: `Seed.Value ??= RNG.Next()`).
    /// (lazer's property names; no `+`, `,` or space inside).
    pub fn from_codes(codes: &str) -> Result<Self, Error> {
        let mut m = Mods::none();
        for code in codes.split(|c: char| c == '+' || c == ',' || c.is_whitespace()).filter(|s| !s.is_empty()) {
            let (acronym, settings) = match code.split_once(':') {
                Some((a, s)) => (a, Some(s)),
                None => (code, None),
            };
            let acronym = acronym.to_ascii_uppercase();

            if settings.is_some() && !matches!(acronym.as_str(), "CL" | "AC" | "MR" | "RD" | "TP" | "DA" | "EZ" | "HD" | "FL" | "DT" | "NC" | "HT" | "DC") {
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
            let owned = assignments(settings)?;
            let assigned: Vec<(&str, &str)> = owned.iter().map(|(k, v)| (k.as_str(), v.as_str())).collect();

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
                "MR" => {
                    let mut reflection = MirrorType::Horizontal;
                    for (k, v) in assigned.iter().copied() {
                        match k {
                            "Reflection" => {
                                reflection = match v.to_ascii_lowercase().as_str() {
                                    "horizontal" | "0" => MirrorType::Horizontal,
                                    "vertical" | "1" => MirrorType::Vertical,
                                    "both" | "2" => MirrorType::Both,
                                    other => return Err(Error::InvalidMods(format!("Mirror Reflection needs Horizontal, Vertical or Both, got {other:?}"))),
                                }
                            }
                            other => return Err(Error::InvalidMods(format!("the Mirror mod has no setting {other:?}"))),
                        }
                    }
                    m.mirror = Some(MirrorMod { reflection });
                }
                "RD" => {
                    let (mut seed, mut angle_sharpness) = (None, RandomMod::ANGLE_SHARPNESS_DEFAULT);
                    for (k, v) in assigned.iter().copied() {
                        match k {
                            "Seed" => seed = Some(parse_seed(v)?),
                            "AngleSharpness" => {
                                angle_sharpness = v.parse::<f32>().map_err(|_| Error::InvalidMods(format!("Random AngleSharpness needs a number, got {v:?}")))?;
                            }
                            other => return Err(Error::InvalidMods(format!("the Random mod has no setting {other:?}"))),
                        }
                    }
                    m.random = Some(RandomMod { seed: seed.unwrap_or_else(fresh_seed), angle_sharpness });
                }
                "TP" => {
                    let (mut seed, mut metronome) = (None, true);
                    for (k, v) in assigned.iter().copied() {
                        match k {
                            "Seed" => seed = Some(parse_seed(v)?),
                            "Metronome" => {
                                metronome = v.parse::<bool>().map_err(|_| Error::InvalidMods(format!("Target Practice Metronome needs true or false, got {v:?}")))?;
                            }
                            other => return Err(Error::InvalidMods(format!("the Target Practice mod has no setting {other:?}"))),
                        }
                    }
                    m.target_practice = Some(TargetPracticeMod { seed: seed.unwrap_or_else(fresh_seed), metronome });
                }
                "DA" => {
                    // lazer: OsuModDifficultyAdjust; `ExtendedLimits` only widens the ranges the bindables accept (CS, OD, HP up to 11, AR from -10
                    // to 11), which this check applies
                    let mut extended = false;
                    for (k, v) in assigned.iter().copied() {
                        if k == "ExtendedLimits" {
                            extended = v.parse::<bool>().map_err(|_| Error::InvalidMods(format!("DA ExtendedLimits needs true or false, got {v:?}")))?;
                        }
                    }
                    for (k, v) in assigned.iter().copied() {
                        let value = || v.parse::<f32>().map_err(|_| Error::InvalidMods(format!("DA {k} needs a number, got {v:?}")));
                        let (lo, hi) = if extended { if k == "ApproachRate" { (-10.0, 11.0) } else { (0.0, 11.0) } } else { (0.0, 10.0) };
                        let checked = |x: f32| if (lo..=hi).contains(&x) { Ok(x) } else { Err(Error::InvalidMods(format!("DA {k} must be {lo} to {hi}, got {x}"))) };
                        match k {
                            "ExtendedLimits" => {}
                            "CircleSize" => m.overrides.cs = Some(checked(value()?)?),
                            "ApproachRate" => m.overrides.ar = Some(checked(value()?)?),
                            "OverallDifficulty" => m.overrides.od = Some(checked(value()?)?),
                            "DrainRate" => m.overrides.hp = Some(checked(value()?)?),
                            other => return Err(Error::InvalidMods(format!("the Difficulty Adjust mod has no setting {other:?}"))),
                        }
                    }
                }
                "HR" => m.hard_rock = true,
                "EZ" => {
                    m.easy = true;
                    for (k, v) in assigned.iter().copied() {
                        match k {
                            "Retries" => {
                                m.easy_retries = v.parse::<u32>().ok().filter(|n| *n <= 10).ok_or_else(|| Error::InvalidMods(format!("Easy Retries needs a whole number 0 to 10, got {v:?}")))?;
                            }
                            other => return Err(Error::InvalidMods(format!("the Easy mod has no setting {other:?}"))),
                        }
                    }
                }
                "HD" => {
                    m.hidden = true;
                    for (k, v) in assigned.iter().copied() {
                        match k {
                            "OnlyFadeApproachCircles" => m.only_fade_approach_circles = parse_bool("Hidden", k, v)?,
                            other => return Err(Error::InvalidMods(format!("the Hidden mod has no setting {other:?}"))),
                        }
                    }
                }
                "FL" => {
                    let mut f = FlashlightMod::default();
                    for (k, v) in assigned.iter().copied() {
                        f.set(k, v)?;
                    }
                    m.flashlight = Some(f);
                }
                "NF" => m.no_fail = true,
                "BL" => m.blinds = true,
                // lazer: OsuModTraceable Acronym "TC"
                "TC" => m.traceable = true,
                "DT" | "NC" | "HT" | "DC" => {
                    // lazer: ModDoubleTime/ModNightcore SpeedChange default 1.5 (1.01 to 2, precision 0.01);
                    // ModHalfTime/ModDaycore default 0.75 (0.5 to 0.99, precision 0.01). Nightcore and Daycore
                    // are the same rates here; their pitch and beat effects are the app's extras, not `Mods`.
                    let faster = matches!(acronym.as_str(), "DT" | "NC");
                    m.rate = if faster { 1.5 } else { 0.75 };
                    for (k, v) in assigned.iter().copied() {
                        match k {
                            "SpeedChange" => {
                                let speed: f64 = v.parse().map_err(|_| Error::InvalidMods(format!("{acronym} SpeedChange needs a number, got {v:?}")))?;
                                let (lo, hi) = if faster { (1.01, 2.0) } else { (0.5, 0.99) };
                                m.rate = clamped_rounded_f64(speed, lo, hi, 0.01);
                            }
                            // lazer: ModDoubleTime/ModHalfTime AdjustPitch; `Mods` carries no pitch mode, so it is only checked here
                            "AdjustPitch" if matches!(acronym.as_str(), "DT" | "HT") => {
                                parse_bool(&acronym, k, v)?;
                            }
                            other => return Err(Error::InvalidMods(format!("the {acronym} mod has no setting {other:?}"))),
                        }
                    }
                }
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
        if self.mirror.is_some() {
            v.push("MR");
        }
        if self.random.is_some() {
            v.push("RD");
        }
        if self.target_practice.is_some() {
            v.push("TP");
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
        v.sort_unstable();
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
        if self.mirror.is_some() && self.hard_rock {
            return Err(Error::InvalidMods("MR and HR cannot be combined".into()));
        }
        if self.random.is_some() && self.target_practice.is_some() {
            return Err(Error::InvalidMods("RD and TP cannot be combined".into()));
        }
        if self.target_practice.is_some() && !self.overrides.is_empty() {
            return Err(Error::InvalidMods("TP and difficulty overrides cannot be combined".into()));
        }
        if let Some(r) = &self.random
            && !(1.0..=10.0).contains(&r.angle_sharpness)
        {
            return Err(Error::InvalidMods(format!("Random AngleSharpness must be 1 to 10, got {}", r.angle_sharpness)));
        }
        if !(self.rate > 0.0 && self.rate.is_finite()) {
            return Err(Error::InvalidMods(format!("rate must be positive, got {}", self.rate)));
        }
        // lazer: OsuModFlashlight SizeMultiplier (0.5 to 2) and FollowDelay (120 to 1200)
        if let Some(f) = &self.flashlight {
            if !(0.5..=2.0).contains(&f.size_multiplier) {
                return Err(Error::InvalidMods(format!("Flashlight SizeMultiplier must be 0.5 to 2, got {}", f.size_multiplier)));
            }
            if !(120.0..=1200.0).contains(&f.follow_delay) {
                return Err(Error::InvalidMods(format!("Flashlight FollowDelay must be 120 to 1200, got {}", f.follow_delay)));
            }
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
        // lazer: OsuModTraceable.IncompatibleMods is IHidesApproachCircles (Hidden, Target Practice and the
        // Fun scale tweens in the osu! ruleset) and OsuModDepth (a Fun mod `Mods` does not carry): Traceable
        // needs approach circles shown. PROVEN against the oracle: `TC+HD` is rejected there.
        if self.traceable && (self.hidden || self.target_practice.is_some()) {
            return bad("TC cannot be combined with HD or TP");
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

        // lazer: OsuModTargetPractice.ApplyToDifficulty (decrease AR to increase preempt time)
        if self.target_practice.is_some() {
            d.ar *= 0.5f32;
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

fn parse_seed(v: &str) -> Result<i32, Error> {
    v.parse::<i32>().map_err(|_| Error::InvalidMods(format!("Seed needs a whole number, got {v:?}")))
}

/// lazer: `RNG.Next()`, a non-negative int. Drawn from the clock; a play that needs a repeatable seed sets one.
pub fn fresh_seed() -> i32 {
    use std::sync::atomic::{AtomicU64, Ordering};
    use std::time::{SystemTime, UNIX_EPOCH};
    let nanos = SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_nanos());
    // a splitmix64 step over the clock plus a counter, so two calls in the same tick differ
    static COUNTER: AtomicU64 = AtomicU64::new(0);
    let mut z = (nanos as u64).wrapping_add(COUNTER.fetch_add(0x9E37_79B9_7F4A_7C15, Ordering::Relaxed));
    z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    ((z ^ (z >> 31)) & 0x7FFF_FFFF) as i32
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

        // lazer: Bindable<AccuracyMode>.Parse -> Enum.Parse, so lazer's numeric APIMod values read back (0 MaximumAchievable, 1 Standard)
        assert_eq!(Mods::from_codes("AC:AccuracyJudgeMode=0").unwrap().assist.accuracy_challenge.unwrap().mode, AccuracyMode::MaximumAchievable);
        assert_eq!(Mods::from_codes("AC:AccuracyJudgeMode=1").unwrap().assist.accuracy_challenge.unwrap().mode, AccuracyMode::Standard);
        assert!(Mods::from_codes("AC:AccuracyJudgeMode=2").is_err());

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
    fn flashlight_and_only_fade_hidden_parse_with_lazer_defaults() {
        let fl = Mods::from_codes("FL").unwrap().flashlight.expect("flashlight");
        assert_eq!((fl.size_multiplier, fl.combo_based_size, fl.follow_delay), (1.0, true, 120.0));
        let fl = Mods::from_codes("FL:SizeMultiplier=1.5;ComboBasedSize=false;FollowDelay=240").unwrap().flashlight.unwrap();
        assert_eq!((fl.size_multiplier, fl.combo_based_size, fl.follow_delay), (1.5, false, 240.0));
        assert!(Mods::from_codes("FL:Nope=1").is_err());
        // lazer: BindableNumber.setValue clamps to Min/Max and rounds to Precision (SizeMultiplier 0.1, FollowDelay 120)
        assert_eq!(Mods::from_codes("FL:SizeMultiplier=3").unwrap().flashlight.unwrap().size_multiplier, 2.0);
        assert_eq!(Mods::from_codes("FL:SizeMultiplier=1.57").unwrap().flashlight.unwrap().size_multiplier, 1.6);
        assert_eq!(Mods::from_codes("FL:FollowDelay=200").unwrap().flashlight.unwrap().follow_delay, 240.0);
        assert_eq!(Mods::from_codes("FL:FollowDelay=99999").unwrap().flashlight.unwrap().follow_delay, 1200.0);
        assert!(Mods::from_codes("FL:SizeMultiplier=fast").is_err());

        let m = Mods::from_codes("HD:OnlyFadeApproachCircles=true").unwrap();
        assert!(m.hidden && m.only_fade_approach_circles);
        assert!(!Mods::from_codes("HD").unwrap().only_fade_approach_circles);
        assert!(Mods::from_codes("HD:Nope=true").is_err());
    }

    #[test]
    fn traceable_parses() {
        // lazer: OsuModTraceable Acronym "TC"
        assert!(Mods::from_codes("TC").unwrap().traceable);
        assert!(Mods::from_codes("NM+TC").unwrap().traceable);
        assert!(!Mods::from_codes("NM").unwrap().traceable);
        assert!(!Mods::none().traceable);
        // lazer: OsuModTraceable.IncompatibleMods (IHidesApproachCircles: HD, TP); TC+DT and TC+BL are legal
        assert!(Mods::from_codes("TC+HD").is_err());
        assert!(Mods::from_codes("TC+TP:Seed=1").is_err());
        assert!(Mods::from_codes("TC+DT").is_ok());
        assert!(Mods::from_codes("TC+BL").is_ok());
    }

    #[test]
    fn nightcore_and_daycore_are_rate_mods_with_speed_change() {
        // lazer: ModNightcore/ModDoubleTime SpeedChange default 1.5 (1.01 to 2, precision 0.01);
        // ModDaycore/ModHalfTime default 0.75 (0.5 to 0.99, precision 0.01)
        assert_eq!(Mods::from_codes("NC").unwrap().rate, 1.5);
        assert_eq!(Mods::from_codes("DC").unwrap().rate, 0.75);
        assert_eq!(Mods::from_codes("DT:SpeedChange=1.3").unwrap().rate, 1.3);
        assert_eq!(Mods::from_codes("NC:SpeedChange=1.25").unwrap().rate, 1.25);
        assert_eq!(Mods::from_codes("HT:SpeedChange=0.8").unwrap().rate, 0.8);
        assert_eq!(Mods::from_codes("DC:SpeedChange=0.8").unwrap().rate, 0.8);
        // the bindable clamps out-of-range speeds (lazer: BindableNumber.setValue)
        assert_eq!(Mods::from_codes("DT:SpeedChange=3").unwrap().rate, 2.0);
        assert_eq!(Mods::from_codes("HT:SpeedChange=0.2").unwrap().rate, 0.5);
        assert!(Mods::from_codes("DT:SpeedChange=fast").is_err());
        assert!(Mods::from_codes("NC:Nope=1").is_err());
        assert!(Mods::from_codes("HR:SpeedChange=1.3").is_err());
    }

    #[test]
    fn codes_are_alphabetical() {
        assert_eq!(Mods::from_codes("HR+DT").unwrap().codes(), vec!["DT", "HR"]);
        assert_eq!(Mods::from_codes("HT+EZ").unwrap().codes(), vec!["EZ", "HT"]);
        assert!(Mods::from_codes("NM").unwrap().codes().is_empty());
    }
}
