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

/// A set of mods. `rate` is 1.0 normally, 1.5 for double time and 0.75 for half time.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Mods {
    pub hard_rock: bool,
    pub easy: bool,
    pub hidden: bool,
    pub rate: f64,
    pub overrides: DifficultyOverrides,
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
        }
    }

    /// Parses codes such as `"HR+DT"`, `"NM"` or `"EZ HT"`. Accepted: NM, HR, EZ, HD, DT, HT.
    pub fn from_codes(codes: &str) -> Result<Self, Error> {
        let mut m = Mods::none();
        for code in codes.split(|c: char| c == '+' || c == ',' || c.is_whitespace()).filter(|s| !s.is_empty()) {
            match code.to_ascii_uppercase().as_str() {
                "NM" => {}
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
