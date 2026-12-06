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
    /// Nightcore (speed above 1) or Daycore (below 1) instead of Double Time or Half Time: the speed is in `Mods::rate`
    pub nightcore: bool,
    /// lazer: ModDoubleTime / ModHalfTime `AdjustPitch`
    pub adjust_pitch: bool,
    /// Target Practice: a miss fails like Sudden Death (lazer: `OsuModTargetPractice.ApplyToHealthProcessor`).
    pub target_practice: bool,
    /// Target Practice's metronome ticks (`Metronome`).
    pub metronome: bool,
    /// Blinds (BL): the panels that close in from the sides of the playfield with the health
    pub blinds: bool,
    /// Cinema (CN): Autoplay with the playfield and the HUD hidden and the picture undimmed
    pub cinema: bool,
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
            nightcore: o.nightcore,
            adjust_pitch: o.adjust_pitch,
            target_practice: o.map_mods.target_practice.is_some(),
            metronome: o.map_mods.target_practice.is_some_and(|t| t.metronome),
            blinds: o.blinds,
            cinema: o.cinema,
        }
    }

    /// How the music plays at `rate`. lazer: `ModNightcore` / `ModDaycore` `ApplyToTrack` add Frequency = the mod's default speed
    /// change (1.5 / 0.75) and Tempo = rate / default, so the pitch is always that of the default and the speed is the chosen one;
    /// `RateAdjustModHelper.HandleAudioAdjustments`: DT and HT with `AdjustPitch` scale the frequency by the rate (pitch follows the
    /// speed), without it the tempo (pitch kept).
    // lazer: ModNightcore.cs ModNightcore(), RateAdjustModHelper.cs HandleAudioAdjustments
    pub fn speed_mode(&self, rate: f64) -> osu_audio::SpeedMode {
        use osu_audio::SpeedMode;
        if (rate - 1.0).abs() < 1e-9 {
            SpeedMode::PreservePitch
        } else if self.nightcore {
            SpeedMode::pitch_shifted(if rate > 1.0 { 1.5 } else { 0.75 })
        } else if self.adjust_pitch {
            SpeedMode::Resample
        } else {
            SpeedMode::PreservePitch
        }
    }

    /// The mod codes of a play: osu-core's (Nightcore and Daycore stand where Double Time and Half Time would), then the extras'.
    pub fn play_codes(&self, mods: &osu_core::Mods) -> Vec<&'static str> {
        let mut v: Vec<&'static str> = mods
            .codes()
            .into_iter()
            .map(|c| match c {
                "DT" if self.nightcore => "NC",
                "HT" if self.nightcore => "DC",
                c => c,
            })
            .collect();
        v.extend(self.codes());
        v
    }

    /// Splits `--mods` codes (`HD+FL+NF`): the codes osu-core knows stay in the returned string, the others fill the extras (with
    /// their default settings).
    pub fn split_codes(codes: &str) -> Result<(String, ModExtras), String> {
        let mut extras = ModExtras::default();
        let mut core: Vec<&str> = Vec::new();
        for code in codes.split(|c: char| c == '+' || c == ',' || c.is_whitespace()).filter(|s| !s.is_empty()) {
            // osu-rs: the Fun mods are not ported (lazer lets them be picked)
            let acronym = code.split(':').next().unwrap_or(code).to_ascii_uppercase();
            if let Some(def) = osu_lazer::mod_select::model::ModDef::find(&acronym).filter(|d| d.is_unavailable()) {
                return Err(format!("{} ({}) is a Fun mod, which this game does not play", def.name, def.acronym));
            }
            match code.to_ascii_uppercase().as_str() {
                "TC" => extras.traceable = true,
                "FL" => extras.flashlight = Some(FlashlightSettings::default()),
                "NF" => extras.no_fail = true,
                "SD" => extras.sudden_death = true,
                "PF" => extras.perfect = true,
                up if up == "TP" || up.starts_with("TP:") => {
                    // `--mods TP:Seed=1;Metronome=false`: osu-core builds the map; the play needs the fail rule and the metronome
                    extras.target_practice = true;
                    extras.metronome = !up.contains("METRONOME=FALSE");
                    core.push(code);
                }
                "BL" => extras.blinds = true,
                "CN" => extras.cinema = true,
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
        FailConditions { sudden_death: self.sudden_death || self.target_practice, perfect: self.perfect }
    }

    /// Whether the play really ends when it fails: `--fail`, or Sudden Death or Perfect, and never with No Fail.
    pub fn enforce_fail(&self, cli_fail: bool) -> bool {
        (cli_fail || self.sudden_death || self.perfect || self.target_practice) && !self.no_fail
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
        if self.blinds {
            v.push("BL");
        }
        if self.cinema {
            v.push("CN");
        }
        v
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
    fn nightcore_changes_the_pitch_and_names_the_play() {
        use osu_audio::SpeedMode;
        let nc = ModExtras { nightcore: true, ..ModExtras::default() };
        let mut mods = osu_core::Mods::none();
        mods.rate = 1.3;
        assert_eq!(nc.play_codes(&mods), vec!["NC"]);
        assert_eq!(nc.speed_mode(1.3), SpeedMode::pitch_shifted(1.5));
        assert_eq!(nc.speed_mode(0.8), SpeedMode::pitch_shifted(0.75));
        assert_eq!(nc.speed_mode(1.0), SpeedMode::PreservePitch);
        assert_eq!(ModExtras::default().play_codes(&mods), vec!["DT"]);
        assert_eq!(ModExtras::default().speed_mode(1.3), SpeedMode::PreservePitch);
        assert_eq!(ModExtras { adjust_pitch: true, ..ModExtras::default() }.speed_mode(1.3), SpeedMode::Resample);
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
