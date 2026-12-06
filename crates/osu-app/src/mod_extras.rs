//! The mods of a play that osu-core's `Mods` does not hold: Traceable, Flashlight, No Fail, Sudden Death, Perfect and Hidden's
//! "only fade approach circles". They come from the mod select (`PlayOptions`) or from `--mods`, and reach the lazer playfield
//! (`osu_lazer::playfield`) and the judge's fail rule.

use osu_judge::FailConditions;
use osu_lazer::argon::visibility::VisibilityMods;
use osu_lazer::playfield::flashlight::FlashlightSettings;
use osu_menu::PlayOptions;

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct ModExtras {
    /// lazer: OsuModHidden.OnlyFadeApproachCircles
    pub only_fade_approach_circles: bool,
    pub traceable: bool,
    pub flashlight: Option<FlashlightSettings>,
    pub no_fail: bool,
    pub sudden_death: bool,
    pub perfect: bool,
}

impl ModExtras {
    pub fn from_options(o: &PlayOptions) -> ModExtras {
        ModExtras {
            only_fade_approach_circles: o.hidden && o.only_fade_approach_circles,
            traceable: o.traceable,
            flashlight: o.flashlight.then_some(FlashlightSettings {
                size_multiplier: o.flashlight_size,
                combo_based_size: o.flashlight_combo_size,
                follow_delay: o.flashlight_follow_delay,
            }),
            no_fail: o.no_fail,
            sudden_death: o.sudden_death,
            perfect: o.perfect,
        }
    }

    /// Splits `--mods` codes (`HD+FL+NF`): the codes osu-core knows stay in the returned string, the others fill the extras (with
    /// their default settings).
    pub fn split_codes(codes: &str) -> Result<(String, ModExtras), String> {
        let mut extras = ModExtras::default();
        let mut core: Vec<&str> = Vec::new();
        for code in codes.split(|c: char| c == '+' || c == ',' || c.is_whitespace()).filter(|s| !s.is_empty()) {
            match code.to_ascii_uppercase().as_str() {
                "TC" => extras.traceable = true,
                "FL" => extras.flashlight = Some(FlashlightSettings::default()),
                "NF" => extras.no_fail = true,
                "SD" => extras.sudden_death = true,
                "PF" => extras.perfect = true,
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

    /// lazer: `ModWithVisibilityAdjustment` mods for the playfield. `hidden` is the play's Hidden.
    pub fn visibility(&self, hidden: bool) -> VisibilityMods {
        VisibilityMods { hidden, only_fade_approach_circles: self.only_fade_approach_circles, traceable: self.traceable, increase_first_object_visibility: true }
    }

    pub fn fail_conditions(&self) -> FailConditions {
        FailConditions { sudden_death: self.sudden_death, perfect: self.perfect }
    }

    /// Whether the play really ends when it fails: `--fail`, or Sudden Death or Perfect, and never with No Fail.
    pub fn enforce_fail(&self, cli_fail: bool) -> bool {
        (cli_fail || self.sudden_death || self.perfect) && !self.no_fail
    }

    /// The mod codes, for the HUD and the score.
    pub fn codes(&self) -> Vec<&'static str> {
        let mut v = Vec::new();
        if self.no_fail {
            v.push("NF");
        }
        if self.sudden_death {
            v.push("SD");
        }
        if self.perfect {
            v.push("PF");
        }
        if self.traceable {
            v.push("TC");
        }
        if self.flashlight.is_some() {
            v.push("FL");
        }
        v
    }

    /// Whether the mods draw something (the legacy painter cannot).
    pub fn draws(&self) -> bool {
        self.traceable || self.flashlight.is_some()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_codes_split() {
        let (core, e) = ModExtras::split_codes("HD+FL+NF+DT").unwrap();
        assert_eq!(core, "HD+DT");
        assert!(e.flashlight.is_some() && e.no_fail && !e.traceable);
        assert!(ModExtras::split_codes("HD+TC").is_err());
        assert!(ModExtras::split_codes("SD+PF").is_err());
        assert!(ModExtras::split_codes("NF+SD").is_err());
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
}
