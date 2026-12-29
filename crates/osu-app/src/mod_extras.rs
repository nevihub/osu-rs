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

    /// How the music plays at `rate` with the replay player's playback rate at 1 (the mod's own speed change).
    pub fn speed_mode(&self, rate: f64) -> osu_audio::SpeedMode {
        self.playback_speed_mode(rate, 1.0)
    }

    /// How the music plays when the mods set `mod_rate` and the user's playback speed is `user_rate`. lazer:
    /// `ModNightcore` / `ModDaycore` `ApplyToTrack` add Frequency = the mod's default speed change (1.5 / 0.75) and
    /// Tempo = mod_rate / default, so the pitch is always that of the default and the speed is the chosen one;
    /// `RateAdjustModHelper.HandleAudioAdjustments`: DT and HT with `AdjustPitch` scale the frequency by mod_rate (pitch
    /// follows the speed), without it the tempo (pitch kept). `MasterGameplayClockContainer.addAdjustmentsToTrack` adds
    /// `UserPlaybackRate` as Frequency on top of the mods' adjustments, so the user's playback speed scales the pitch too
    /// (a replay's playback speed changes pitch with speed, even when the mods keep it).
    // lazer: ModNightcore.cs ModNightcore(), RateAdjustModHelper.cs HandleAudioAdjustments,
    // MasterGameplayClockContainer.cs addAdjustmentsToTrack (UserPlaybackRate is Frequency)
    pub fn playback_speed_mode(&self, mod_rate: f64, user_rate: f64) -> osu_audio::SpeedMode {
        use osu_audio::SpeedMode;
        let total = mod_rate * user_rate;
        let mod_pitch = if self.nightcore && mod_rate != 1.0 {
            if mod_rate > 1.0 { 1.5 } else { 0.75 }
        } else if self.adjust_pitch {
            mod_rate
        } else {
            1.0
        };
        let pitch = mod_pitch * user_rate;
        if (pitch - 1.0).abs() < 1e-9 {
            SpeedMode::PreservePitch
        } else if self.nightcore && user_rate == 1.0 {
            // Keep the mod's fixed pitch when the selected tempo happens to match it.
            SpeedMode::pitch_shifted(pitch)
        } else if (pitch - total).abs() < 1e-9 {
            SpeedMode::Resample
        } else {
            SpeedMode::pitch_shifted(pitch)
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

    /// Splits `--mods` codes (`HD+FL+NF+DT`): the codes osu-core knows stay in the returned string, the others fill the extras (with
    /// their default settings). The split itself is osu-practice's (`replay_setup::split_codes`, the same one a
    /// replay's setup takes); what is added here is the refusal of the Fun mods, which only the app's mod table knows.
    pub fn split_codes(codes: &str) -> Result<(String, ModExtras), String> {
        // osu-rs: the Fun mods are not ported (lazer lets them be picked)
        let fun_error = |acronym: &str| osu_lazer::mod_select::model::ModDef::find(acronym).filter(|d| d.is_unavailable()).map(|def| format!("{} ({}) is a Fun mod, which this game does not play", def.name, def.acronym));
        let (core, extras) = osu_practice::replay_setup::split_codes_with(codes, &fun_error)?;
        Ok((core, ModExtras::from_replay(&extras)))
    }

    /// These extras as the playfield's: the headless `replay_setup::Extras` of a replay (or of a
    /// `--mods` split) with its Flashlight in the playfield's settings shape.
    pub fn from_replay(e: &osu_practice::replay_setup::Extras) -> ModExtras {
        ModExtras {
            only_fade_approach_circles: e.only_fade_approach_circles,
            traceable: e.traceable,
            flashlight: e.flashlight.map(|f| FlashlightSettings { size_multiplier: f.size_multiplier, combo_based_size: f.combo_based_size, follow_delay: f.follow_delay }),
            no_fail: e.no_fail,
            sudden_death: e.sudden_death,
            sudden_death_slider_tail: e.sudden_death_slider_tail,
            perfect: e.perfect,
            restart_on_fail: e.restart_on_fail,
            nightcore: e.nightcore,
            adjust_pitch: e.adjust_pitch,
            target_practice: e.target_practice,
            metronome: e.metronome,
            blinds: e.blinds,
            cinema: e.cinema,
            touch_device: e.touch_device,
        }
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
