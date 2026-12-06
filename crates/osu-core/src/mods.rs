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
        }
    }

    /// Parses codes such as `"HR+DT"`, `"NM"` or `"EZ HT"`. Accepted: NM, HR, EZ, HD, DT, HT, CL. `CL` takes settings:
    /// `CL:ClassicNoteLock=false;ClassicHealth=false` (lazer's property names; no `+`, `,` or space inside).
    pub fn from_codes(codes: &str) -> Result<Self, Error> {
        let mut m = Mods::none();
        for code in codes.split(|c: char| c == '+' || c == ',' || c.is_whitespace()).filter(|s| !s.is_empty()) {
            if let Some((acronym, settings)) = code.split_once(':') {
                if !acronym.eq_ignore_ascii_case("CL") {
                    return Err(Error::InvalidMods(format!("mod {acronym:?} has no settings here")));
                }
                let mut c = ClassicMod::default();
                for assignment in settings.split(';').filter(|s| !s.is_empty()) {
                    let (k, v) = assignment.split_once('=').ok_or_else(|| Error::InvalidMods(format!("setting {assignment:?} is not name=value")))?;
                    c.set(k, v)?;
                }
                m.classic = Some(c);
                continue;
            }
            match code.to_ascii_uppercase().as_str() {
                "NM" => {}
                "CL" => m.classic = Some(ClassicMod::default()),
                "HR" => m.hard_rock = true,
                "EZ" => m.easy = true,
                "HD" => m.hidden = true,
                "DT" => m.rate = 1.5,
                "HT" => m.rate = 0.75,
                other => return Err(Error::InvalidMods(format!("unknown mod code {other:?}"))),
            }
        }
        m.check()?;
        Ok(m)
    }

    /// Mod codes in alphabetical order, as used in golden file names. Empty for no mods.
    pub fn codes(&self) -> Vec<&'static str> {
        let mut v = Vec::new();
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
        v
    }

    /// Rejects the combinations lazer calls incompatible.
    pub fn check(&self) -> Result<(), Error> {
        if self.hard_rock && self.easy {
            return Err(Error::InvalidMods("HR and EZ cannot be combined".into()));
        }
        if (self.hard_rock || self.easy) && !self.overrides.is_empty() {
            return Err(Error::InvalidMods("difficulty overrides cannot be combined with HR or EZ".into()));
        }
        if !(self.rate > 0.0 && self.rate.is_finite()) {
            return Err(Error::InvalidMods(format!("rate must be positive, got {}", self.rate)));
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
