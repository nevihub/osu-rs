//! The practice options chosen in the menu and handed to the game with the play action.

/// Which difficulty value an override key changes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Override {
    Ar,
    Cs,
    Od,
    Hp,
}

impl Override {
    pub const ALL: [Override; 4] = [Override::Ar, Override::Cs, Override::Od, Override::Hp];

    pub fn label(self) -> &'static str {
        match self {
            Override::Ar => "AR",
            Override::Cs => "CS",
            Override::Od => "OD",
            Override::Hp => "HP",
        }
    }

    pub(crate) fn next(self) -> Override {
        match self {
            Override::Ar => Override::Cs,
            Override::Cs => Override::Od,
            Override::Od => Override::Hp,
            Override::Hp => Override::Ar,
        }
    }
}

pub const SPEED_MIN: f64 = 0.5;
pub const SPEED_MAX: f64 = 2.0;
pub const SPEED_STEP: f64 = 0.05;

/// The Classic mod's settings (lazer's OsuModClassic: `NoSliderHeadAccuracy`, `ClassicNoteLock`, `AlwaysPlayTailSample`,
/// `FadeHitCircleEarly`, `ClassicHealth`). Plain data; the game decides what each means.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ClassicOptions {
    pub no_slider_head_accuracy: bool,
    pub classic_note_lock: bool,
    pub always_play_tail_sample: bool,
    pub fade_hit_circle_early: bool,
    pub classic_health: bool,
}

impl Default for ClassicOptions {
    /// lazer's defaults: every setting on.
    fn default() -> Self {
        Self { no_slider_head_accuracy: true, classic_note_lock: true, always_play_tail_sample: true, fade_hit_circle_early: true, classic_health: true }
    }
}

/// The mods that change the map or the speed over time (lazer's Mirror, Random, Target Practice) and
/// Difficulty Adjust's "Extended limits". Plain data; a seed left `None` is drawn when the play starts (lazer: `Seed.Value ??= RNG.Next()`).
#[derive(Clone, Copy, Debug, PartialEq, Default)]
pub struct MapModOptions {
    /// Mirror's flipped axes: 0 horizontal, 1 vertical, 2 both.
    pub mirror: Option<u8>,
    pub random: Option<RandomOptions>,
    pub target_practice: Option<TargetPracticeOptions>,
    /// Difficulty Adjust's `ExtendedLimits`: the overrides may go to 11 (AR down to -10).
    pub extended_limits: bool,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RandomOptions {
    pub seed: Option<i32>,
    pub angle_sharpness: f32,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TargetPracticeOptions {
    pub seed: Option<i32>,
    pub metronome: bool,
}

/// Accuracy Challenge's settings (lazer's ModAccuracyChallenge: `MinimumAccuracy`, `AccuracyJudgeMode`, `Restart`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct AccuracyChallengeOptions {
    /// 0.6 to 0.999
    pub minimum_accuracy: f64,
    /// `AccuracyJudgeMode`: the maximum achievable accuracy (lazer's default) or the standard one.
    pub maximum_achievable: bool,
    pub restart: bool,
}

impl Default for AccuracyChallengeOptions {
    fn default() -> Self {
        Self { minimum_accuracy: 0.9, maximum_achievable: true, restart: false }
    }
}

/// The input, assist and judging mods. Plain data; the game decides what each means.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct AssistOptions {
    pub relax: bool,
    pub autopilot: bool,
    pub spun_out: bool,
    pub strict_tracking: bool,
    pub alternate: bool,
    pub single_tap: bool,
    pub accuracy_challenge: Option<AccuracyChallengeOptions>,
}

/// Plain data; the game decides what each field means for its rules.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PlayOptions {
    /// Playback rate, 0.5 to 2.0 in steps of 0.05.
    pub speed: f64,
    /// lazer: Nightcore (speed above 1) or Daycore (speed below 1) instead of Double Time or Half Time. Same speed; the pitch
    /// follows `ModNightcore` / `ModDaycore` (it rises or falls by the mod's default speed change, 1.5 or 0.75).
    pub nightcore: bool,
    /// lazer: ModDoubleTime / ModHalfTime `AdjustPitch` (the pitch follows the speed)
    pub adjust_pitch: bool,
    pub easy: bool,
    pub hard_rock: bool,
    pub hidden: bool,
    /// lazer: OsuModHidden.OnlyFadeApproachCircles (Hidden's setting)
    pub only_fade_approach_circles: bool,
    /// Traceable
    pub traceable: bool,
    /// Flashlight, with its three settings (lazer: ModFlashlight `SizeMultiplier` 0.5 to 2, `ComboBasedSize`, `FollowDelay` in ms)
    pub flashlight: bool,
    pub flashlight_size: f32,
    pub flashlight_combo_size: bool,
    pub flashlight_follow_delay: f64,
    /// No Fail (never fail, even with the fail rule on), Sudden Death and Perfect (fail on a break / on anything but the best result)
    pub no_fail: bool,
    pub sudden_death: bool,
    /// Also fail on a missed slider tail when Sudden Death is selected.
    pub sudden_death_slider_tail: bool,
    pub perfect: bool,
    /// lazer: `ModFailCondition.Restart` ("Restart on fail") of Sudden Death (default off) and of Perfect (default on)
    pub sudden_death_restart: bool,
    pub perfect_restart: bool,
    /// lazer: `ModEasyWithExtraLives.Retries` (default 2): the extra lives of Easy
    pub easy_retries: u32,
    /// Auto (stable's Auto mod): watch the game play the map itself. The app decides how to start it.
    pub auto: bool,
    /// Cinema (lazer's CN): Autoplay with the playfield, the HUD and the dim hidden (only the picture and the sound).
    pub cinema: bool,
    /// Touch Device (lazer's TD): changes no rule of the map; its resume overlay is the delayed countdown
    /// (`DrawableOsuRuleset.CreateResumeOverlay`).
    pub touch_device: bool,
    /// Blinds (lazer's BL): panels close in from the sides of the playfield as health rises.
    pub blinds: bool,
    /// Difficulty values that replace the map's own, 0 to 10.
    pub ar: Option<f32>,
    pub cs: Option<f32>,
    pub od: Option<f32>,
    pub hp: Option<f32>,
    /// The Classic mod, with its settings, when it is on.
    pub classic: Option<ClassicOptions>,
    /// Mirror, Random, Target Practice and Extended limits.
    pub map_mods: MapModOptions,
    /// The input, assist and judging mods (Relax, Autopilot, Spun Out, Strict Tracking, Alternate, Single Tap, Accuracy Challenge).
    pub assist: AssistOptions,
}

impl Default for PlayOptions {
    fn default() -> Self {
        Self {
            speed: 1.0,
            nightcore: false,
            adjust_pitch: false,
            easy: false,
            hard_rock: false,
            hidden: false,
            only_fade_approach_circles: false,
            traceable: false,
            flashlight: false,
            flashlight_size: 1.0,
            flashlight_combo_size: true,
            flashlight_follow_delay: 120.0,
            no_fail: false,
            sudden_death: false,
            sudden_death_slider_tail: false,
            perfect: false,
            sudden_death_restart: false,
            perfect_restart: true,
            easy_retries: 2,
            auto: false,
            cinema: false,
            touch_device: false,
            blinds: false,
            ar: None,
            cs: None,
            od: None,
            hp: None,
            classic: None,
            map_mods: MapModOptions::default(),
            assist: AssistOptions::default(),
        }
    }
}

impl PlayOptions {
    pub fn get(&self, o: Override) -> Option<f32> {
        match o {
            Override::Ar => self.ar,
            Override::Cs => self.cs,
            Override::Od => self.od,
            Override::Hp => self.hp,
        }
    }

    /// Sets or clears an override. Setting one turns Easy and Hard Rock off: osu-core refuses overrides together
    /// with them (lazer: ModEasy and ModHardRock exclude ModDifficultyAdjust).
    pub fn set(&mut self, o: Override, v: Option<f32>) {
        let (lo, hi) = match (self.map_mods.extended_limits, o) {
            (false, _) => (0.0, 10.0),
            (true, Override::Ar) => (-10.0, 11.0),
            (true, _) => (0.0, 11.0),
        };
        let v = v.map(|v| ((v.clamp(lo, hi)) * 10.0).round() / 10.0);
        if v.is_some() {
            self.easy = false;
            self.hard_rock = false;
        }
        match o {
            Override::Ar => self.ar = v,
            Override::Cs => self.cs = v,
            Override::Od => self.od = v,
            Override::Hp => self.hp = v,
        }
    }

    /// Moves the speed by `steps` times 0.05, staying in 0.5 to 2.0.
    pub fn step_speed(&mut self, steps: i32) {
        let k = ((self.speed / SPEED_STEP).round() as i32 + steps)
            .clamp((SPEED_MIN / SPEED_STEP).round() as i32, (SPEED_MAX / SPEED_STEP).round() as i32);
        self.speed = (k as f64 * SPEED_STEP * 100.0).round() / 100.0;
    }

    /// lazer: Easy and Hard Rock exclude each other (STRONG: lazer ModEasy.IncompatibleMods lists ModHardRock and ModDifficultyAdjust; the app decides what to do with overrides next to EZ or HR).
    pub fn toggle_easy(&mut self) {
        self.easy = !self.easy;
        if self.easy {
            self.hard_rock = false;
            self.clear_overrides();
        }
    }

    pub fn toggle_hard_rock(&mut self) {
        self.hard_rock = !self.hard_rock;
        if self.hard_rock {
            self.easy = false;
            self.clear_overrides();
        }
    }

    fn clear_overrides(&mut self) {
        (self.ar, self.cs, self.od, self.hp) = (None, None, None, None);
    }

    pub fn toggle_hidden(&mut self) {
        self.hidden = !self.hidden;
    }

    // The toggles below turn off what the turned-on mod excludes, among the mods these options hold.
    // lazer: ModNoFail.IncompatibleMods (ModFailCondition, ModCinema)
    pub fn toggle_no_fail(&mut self) {
        self.no_fail = !self.no_fail;
        if self.no_fail {
            (self.sudden_death, self.perfect, self.cinema) = (false, false, false);
        }
    }

    /// lazer: ModFailCondition (ModNoFail, ModCinema) + ModSuddenDeath (ModPerfect) + OsuModSuddenDeath (OsuModTargetPractice)
    pub fn toggle_sudden_death(&mut self) {
        self.sudden_death = !self.sudden_death;
        if self.sudden_death {
            (self.no_fail, self.perfect, self.cinema) = (false, false, false);
            self.map_mods.target_practice = None;
        }
    }

    /// lazer: OsuModFlashlight.IncompatibleMods (OsuModBloom, OsuModBlinds; Bloom is a Fun mod, not held here)
    pub fn toggle_flashlight(&mut self) {
        self.flashlight = !self.flashlight;
        if self.flashlight {
            self.blinds = false;
        }
    }

    /// lazer: ModRelax (ModAutoplay, so Cinema too) + OsuModRelax (OsuModAutopilot, OsuModAlternate, OsuModSingleTap; Magnetised is a Fun mod)
    pub fn toggle_relax(&mut self) {
        self.assist.relax = !self.assist.relax;
        if self.assist.relax {
            (self.auto, self.cinema) = (false, false);
            (self.assist.autopilot, self.assist.alternate, self.assist.single_tap) = (false, false, false);
        }
    }

    /// lazer: OsuModAutopilot.IncompatibleMods (OsuModSpunOut, ModRelax, ModAutoplay, ...)
    pub fn toggle_autopilot(&mut self) {
        self.assist.autopilot = !self.assist.autopilot;
        if self.assist.autopilot {
            (self.auto, self.cinema) = (false, false);
            (self.assist.spun_out, self.assist.relax) = (false, false);
        }
    }

    /// lazer: OsuModSpunOut.IncompatibleMods (ModAutoplay, OsuModAutopilot, OsuModTargetPractice)
    pub fn toggle_spun_out(&mut self) {
        self.assist.spun_out = !self.assist.spun_out;
        if self.assist.spun_out {
            (self.auto, self.cinema, self.assist.autopilot) = (false, false, false);
            self.map_mods.target_practice = None;
        }
    }

    /// lazer: ModAutoplay (ModCinema, ModRelax, ModTouchDevice) + OsuModAutoplay (OsuModAutopilot, OsuModSpunOut,
    /// OsuModAlternate, OsuModSingleTap; the rest are Fun mods)
    pub fn toggle_auto(&mut self) {
        self.auto = !self.auto;
        if self.auto {
            (self.cinema, self.touch_device) = (false, false);
            let a = &mut self.assist;
            (a.relax, a.autopilot, a.spun_out, a.alternate, a.single_tap) = (false, false, false, false, false);
        }
    }

    /// Changes override `o` by `steps` times 0.1; an unset override starts from `base`.
    pub fn step_override(&mut self, o: Override, steps: i32, base: f32) {
        let cur = self.get(o).unwrap_or(base);
        self.set(o, Some(cur + steps as f32 * 0.1));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stable_mod_toggles_follow_lazers_exclusions() {
        let mut o = PlayOptions::default();
        o.toggle_sudden_death();
        o.toggle_no_fail();
        assert!(o.no_fail && !o.sudden_death);
        o.toggle_sudden_death();
        assert!(o.sudden_death && !o.no_fail);
        o.toggle_relax();
        o.toggle_autopilot();
        assert!(o.assist.autopilot && !o.assist.relax);
        o.toggle_spun_out();
        assert!(o.assist.spun_out && !o.assist.autopilot);
        o.toggle_auto();
        assert!(o.auto && !o.assist.spun_out && !o.assist.relax);
        o.toggle_relax();
        assert!(o.assist.relax && !o.auto);
        o.blinds = true;
        o.toggle_flashlight();
        assert!(o.flashlight && !o.blinds);
        o.toggle_flashlight();
        assert!(!o.flashlight);
    }

    #[test]
    fn speed_clamps_and_stays_on_grid() {
        let mut o = PlayOptions::default();
        for _ in 0..40 {
            o.step_speed(1);
        }
        assert_eq!(o.speed, 2.0);
        for _ in 0..100 {
            o.step_speed(-1);
        }
        assert_eq!(o.speed, 0.5);
        o.step_speed(5);
        assert_eq!(o.speed, 0.75);
    }

    #[test]
    fn easy_and_hard_rock_exclude_each_other() {
        let mut o = PlayOptions::default();
        o.toggle_easy();
        o.toggle_hard_rock();
        assert!(o.hard_rock && !o.easy);
        o.toggle_easy();
        assert!(o.easy && !o.hard_rock);
        o.toggle_hidden();
        assert!(o.hidden);
    }

    #[test]
    fn overrides_and_easy_or_hard_rock_exclude_each_other() {
        let mut o = PlayOptions::default();
        o.toggle_hard_rock();
        o.set(Override::Ar, Some(9.0));
        assert!(!o.hard_rock && o.ar == Some(9.0));
        o.toggle_easy();
        assert!(o.easy && o.ar.is_none());
        o.set(Override::Hp, None);
        assert!(o.easy);
    }

    #[test]
    fn overrides_start_from_base_and_clamp() {
        let mut o = PlayOptions::default();
        o.step_override(Override::Ar, 3, 8.0);
        assert_eq!(o.ar, Some(8.3));
        o.step_override(Override::Ar, 100, 8.0);
        assert_eq!(o.ar, Some(10.0));
        o.step_override(Override::Cs, -100, 4.0);
        assert_eq!(o.cs, Some(0.0));
    }
}
