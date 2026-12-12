//! The mods of a play that osu-core's `Mods` does not hold: Traceable, No Fail, Sudden Death and Perfect. Flashlight and
//! Hidden's "only fade approach circles" are held by `Mods` too (for the score multiplier) and by these extras (for the
//! lazer playfield). They come from the mod select (`PlayOptions`) or from `--mods`, and reach the lazer playfield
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
    /// lazer: `OsuModSuddenDeath.FailOnSliderTail` (set by `--mods SD:FailOnSliderTail=true`; the mod screen's `PlayOptions` do not carry it yet)
    pub sudden_death_slider_tail: bool,
    pub perfect: bool,
    /// lazer: `ModFailCondition.RestartOnFail` of Sudden Death or Perfect: the play restarts at once when it fails.
    pub restart_on_fail: bool,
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
    /// Touch Device (TD): no rule of the map changes; `DrawableOsuRuleset.CreateResumeOverlay` gives its plays the
    /// delayed resume countdown instead of the click-to-resume cursor
    pub touch_device: bool,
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
            sudden_death_slider_tail: o.sudden_death_slider_tail,
            perfect: o.perfect,
            restart_on_fail: o.sudden_death && o.sudden_death_restart || o.perfect && o.perfect_restart,
            nightcore: o.nightcore,
            adjust_pitch: o.adjust_pitch,
            target_practice: o.map_mods.target_practice.is_some(),
            metronome: o.map_mods.target_practice.is_some_and(|t| t.metronome),
            blinds: o.blinds,
            cinema: o.cinema,
            touch_device: o.touch_device,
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
                up if up == "FL" || up.starts_with("FL:") => {
                    // `--mods FL:SizeMultiplier=1.5;ComboBasedSize=false;FollowDelay=240`: the playfield takes the settings
                    // here, and the code also goes to osu-core, which carries them for the score multiplier
                    let mut fl = FlashlightSettings::default();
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
                    // lazer: the mod's bindables clamp and round what they are given (`FlashlightMod::normalized`), so the
                    // light drawn and the score multiplier use the same values as lazer's
                    let n = osu_core::FlashlightMod { size_multiplier: fl.size_multiplier, combo_based_size: fl.combo_based_size, follow_delay: fl.follow_delay }.normalized();
                    fl.size_multiplier = n.size_multiplier;
                    fl.follow_delay = n.follow_delay;
                    extras.flashlight = Some(fl);
                    core.push(code);
                }
                up if up.starts_with("HD:") => {
                    // `HD:OnlyFadeApproachCircles=true`: the playfield takes it here, osu-core carries it for the multiplier below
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
                "NF" => extras.no_fail = true,
                up if up == "SD" || up.starts_with("SD:") || up == "PF" || up.starts_with("PF:") => {
                    // `--mods SD:Restart=true` (lazer's property names; PF restarts by default, SD does not)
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
                    // `--mods TP:Seed=1;Metronome=false`: osu-core builds the map; the play needs the fail rule and the metronome
                    extras.target_practice = true;
                    extras.metronome = !up.contains("METRONOME=FALSE");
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

    /// lazer: `ModWithVisibilityAdjustment` mods for the playfield. `hidden` is the play's Hidden.
    pub fn visibility(&self, hidden: bool) -> VisibilityMods {
        VisibilityMods { hidden, only_fade_approach_circles: self.only_fade_approach_circles, traceable: self.traceable, increase_first_object_visibility: true, target_practice: self.target_practice }
    }

    /// Puts No Fail, Blinds, Flashlight and Hidden's "only fade approach circles" into the play's [`osu_core::Mods`],
    /// which reads them for the score multiplier (lazer's `OsuScoreMultiplierCalculatorV2`). This is where a play's
    /// judge mods are built from the extras: `prepare_play` and the `--replay` path call it, as does `replays::setup_of`.
    /// A Flashlight or only-fade already parsed into `mods` from codes is kept when the extras do not carry it.
    pub fn apply_score_flags(&self, mods: &mut osu_core::Mods) {
        mods.no_fail = self.no_fail;
        mods.blinds = self.blinds;
        // lazer: OsuScoreMultiplierCalculatorV2 `Single<OsuModTraceable>` 1.02
        mods.traceable = self.traceable;
        if self.only_fade_approach_circles {
            mods.only_fade_approach_circles = true;
        }
        if let Some(fl) = self.flashlight {
            mods.flashlight = Some(osu_core::FlashlightMod { size_multiplier: fl.size_multiplier, combo_based_size: fl.combo_based_size, follow_delay: fl.follow_delay }.normalized());
        }
    }

    pub fn fail_conditions(&self) -> FailConditions {
        FailConditions { sudden_death: self.sudden_death || self.target_practice, slider_tail: self.sudden_death && self.sudden_death_slider_tail, perfect: self.perfect }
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
        if self.touch_device {
            v.push("TD");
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
        // FL also stays in the core codes now: osu-core carries its settings for the score multiplier
        assert_eq!(core, "HD+FL+DT");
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
    fn restart_on_fail_follows_the_setting() {
        // lazer: Sudden Death restarts only when asked, Perfect restarts by default
        assert!(!ModExtras::split_codes("SD").unwrap().1.restart_on_fail);
        assert!(ModExtras::split_codes("SD:Restart=true").unwrap().1.restart_on_fail);
        assert!(ModExtras::split_codes("PF").unwrap().1.restart_on_fail);
        assert!(!ModExtras::split_codes("PF:Restart=false").unwrap().1.restart_on_fail);
        assert!(ModExtras::split_codes("SD:Nope=1").is_err());
        let o = osu_menu::PlayOptions { sudden_death: true, sudden_death_restart: true, ..osu_menu::PlayOptions::default() };
        assert!(ModExtras::from_options(&o).restart_on_fail);
        let o = osu_menu::PlayOptions { perfect: true, perfect_restart: false, ..osu_menu::PlayOptions::default() };
        assert!(!ModExtras::from_options(&o).restart_on_fail);
        // the setting of a mod that is off does nothing
        assert!(!ModExtras::from_options(&osu_menu::PlayOptions::default()).restart_on_fail);
    }

    #[test]
    fn the_judge_mods_carry_flashlight_and_only_fade_hidden() {
        // The place that builds the judge's mods for a play: Populated from the menu's options (ModExtras::from_options),
        // the Flashlight settings and Hidden's OnlyFadeApproachCircles must reach osu_core::Mods, so the score multiplier
        // is lazer's: HD only-fade 1.02 x FL (size 1.5, no combo size) 1.02 = 1.0404.
        let o = osu_menu::PlayOptions { hidden: true, only_fade_approach_circles: true, flashlight: true, flashlight_size: 1.5, flashlight_combo_size: false, ..osu_menu::PlayOptions::default() };
        let extras = ModExtras::from_options(&o);
        let mut mods = osu_core::Mods::from_codes("HD").unwrap();
        extras.apply_score_flags(&mut mods);
        let m = osu_judge::score_multiplier(&mods, &osu_core::Difficulty::default());
        assert!((m - 1.02 * 1.02).abs() < 1e-12, "multiplier {m} through apply_score_flags");

        // Traceable reaches the judge's mods too (lazer: 1.02), and an off-grid Flashlight size is rounded as lazer's bindable does.
        let (core, e) = ModExtras::split_codes("TC+FL:SizeMultiplier=1.57;ComboBasedSize=false").unwrap();
        let mut mods = osu_core::Mods::from_codes(&core).unwrap();
        e.apply_score_flags(&mut mods);
        assert!(mods.traceable);
        assert_eq!((e.flashlight.unwrap().size_multiplier, mods.flashlight.unwrap().size_multiplier), (1.6, 1.6));

        // --mods carries the same through split_codes: FL stays in the core codes with its settings.
        let (core, e) = ModExtras::split_codes("HD:OnlyFadeApproachCircles=true+FL:SizeMultiplier=1.5;ComboBasedSize=false").unwrap();
        let mut mods = osu_core::Mods::from_codes(&core).unwrap();
        e.apply_score_flags(&mut mods);
        let m = osu_judge::score_multiplier(&mods, &osu_core::Difficulty::default());
        assert!((m - 1.02 * 1.02).abs() < 1e-12, "multiplier {m} through split_codes (core {core:?})");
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
