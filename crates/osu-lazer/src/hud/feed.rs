//! What the HUD reads each frame, from whatever plays the map (the headless runners here, `osu-app` later).
//!
//! lazer's HUD binds to the `ScoreProcessor` (total score, accuracy, combo), the `HealthProcessor`, the `GameplayState`'s
//! judgement results and the `InputCountController`'s triggers. [`HudFrame`] is the same information for one update frame:
//! the values after every judgement the playfield applied up to the frame's time, the judgements applied since the last frame
//! and the state of the three osu! input actions. [`HudSetup`] is what lazer's `Player` knows before the first frame.
//!
//! A host fills a [`HudFrame`] from `osu-judge`'s `Judge` with [`HudState::from_judge`] and the `Judgement`s its `update` returned;
//! nothing here changes `osu-judge`.

use osu_core::{HitObject, HitObjectKind, HitWindows};
use osu_judge::{HitResult, Judge, Judgement, JudgementScore, NestedKind};

/// One input action's trigger (`KeyCounterActionTrigger`): `Activate` counts a press, `Deactivate` ends it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct KeyState {
    /// `InputTrigger.ActivationCount`
    pub count: i32,
    /// `InputTrigger.IsActive`
    pub down: bool,
}

/// `ScoreProcessor` / `HealthProcessor` values at one moment.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct HudState {
    /// `ScoreProcessor.TotalScore` (standardised: what the HUD shows with `ScoringMode.Standardised`, lazer's default).
    pub total_score: i64,
    /// `ScoreInfoExtensions.GetDisplayScore(ScoringMode.Classic)` of the same processor: what the HUD shows with `ScoringMode.Classic`.
    pub classic_score: i64,
    /// `ScoreProcessor.Accuracy`, 0..1.
    pub accuracy: f64,
    /// `ScoreProcessor.Combo`
    pub combo: i32,
    /// `HealthProcessor.Health`, 0..1.
    pub health: f64,
    /// The performance points the play is worth now (`PerformancePointsCounter`), `None` while the host has none (the counter then
    /// shows 0 and dims, as lazer's does until its difficulty attributes are calculated).
    // the host supplies the number: osu-app runs the ported `OsuPerformanceCalculator` per judgement (lazer `PerformancePointsCounter`)
    // (the headless check feeds the oracle's own counter values), upgrade when `osu-core` has the calculator.
    pub performance_points: Option<f64>,
    /// `ScoreProcessor.ScoreResultCounts[HitResult.Miss]` (the rank of the break overlay's grade line).
    pub miss_count: u32,
    /// `OsuAction.LeftButton`, `RightButton`, `Smoke` ("B1", "B2", "B3").
    pub keys: [KeyState; 3],
}

impl Default for HudState {
    fn default() -> Self {
        HudState { total_score: 0, classic_score: 0, accuracy: 1.0, combo: 0, health: 1.0, performance_points: None, miss_count: 0, keys: [KeyState::default(); 3] }
    }
}

impl HudState {
    /// The score, accuracy, combo and health of an `osu-judge` judge (keys and performance points are the host's).
    pub fn from_judge(judge: &Judge) -> HudState {
        let s = judge.score();
        HudState { total_score: s.total_score(), classic_score: s.classic_score(), accuracy: s.accuracy(), combo: s.combo as i32, health: judge.health(), miss_count: s.count(HitResult::Miss), ..HudState::default() }
    }

    /// The state at the frame `to` when the judge last ran a pass at `from`: lazer's `DrainingHealthProcessor` is a component that
    /// drains at every frame, while the judge drains at its passes (a replay plays at its own frame times). Returns the health the
    /// processor has at `to`.
    // lazer: osu.Game/Rulesets/Scoring/DrainingHealthProcessor.cs Update
    pub fn with_drain(mut self, setup: &osu_judge::HealthSetup, from: f64, to: f64) -> HudState {
        if to <= from || setup.drain_lenience >= 1.0 || setup.no_drain_periods.iter().any(|&(s, e)| to >= s && to <= e) {
            return self;
        }
        let clamp = |x: f64| x.clamp(setup.drain_start_time, setup.gameplay_end_time);
        let (a, b) = (clamp(from), clamp(to));
        if a != b {
            self.health = (self.health - setup.drain_rate * (b - a)).clamp(0.0, 1.0);
        }
        self
    }
}

/// A judgement the HUD cares about (`HitErrorMeter.OnNewJudgement`, `HealthDisplay`, the miss animation).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct HudJudgement {
    pub result: HitResult,
    /// `JudgementResult.TimeOffset` (ms; negative: early).
    pub time_offset: f64,
    /// The gameplay time the result was applied at.
    pub applied_at: f64,
    /// The judged object has hit windows (`judgement.HitObject.HitWindows?.WindowFor(HitResult.Miss) != 0`): a hit circle or a slider
    /// head. Sliders, ticks, repeats, tails and spinners have none, and the hit error meter skips them.
    pub has_hit_window: bool,
    /// `JudgementResult.HealthIncrease`
    pub health_change: f64,
    /// `judgement.HitObject.GetEndTime()` (ms): what `PerformancePointsCounter.getAttributeAtTime` searches `timedAttributes` with.
    pub object_end_time: f64,
    /// `ScoreProcessor` counts right after this judgement was applied.
    pub score: JudgementScore,
}

impl HudJudgement {
    /// From an `osu-judge` judgement applied at gameplay time `applied_at`; `objects` is the map's `PlayableBeatmap::objects`.
    pub fn from_judge(j: &Judgement, applied_at: f64, objects: &[HitObject]) -> HudJudgement {
        let has_hit_window = match j.nested {
            None => matches!(objects.get(j.index).map(|o| &o.kind), Some(HitObjectKind::Circle)),
            Some(NestedKind::Head) => true,
            Some(_) => false,
        };
        HudJudgement { result: j.result, time_offset: j.time_offset, applied_at, has_hit_window, health_change: j.health_change, object_end_time: j.end_time, score: j.score }
    }
}

/// One update frame of the HUD.
#[derive(Clone, Copy, Debug)]
pub struct HudFrame<'a> {
    /// The gameplay clock's time (ms): `IGameplayClock.CurrentTime`, which every HUD transform runs on.
    pub time: f64,
    pub state: HudState,
    /// `InputManager.CurrentState.Mouse.Position`: where the pointer is on the screen, in pixels (the break overlay's arrows parallax
    /// with it). A play without pointer input has it at the origin, as the oracle's does.
    pub cursor: osu_ui::Vec2,
    /// Judgements applied since the previous frame, in order.
    pub judgements: &'a [HudJudgement],
}

/// What the HUD knows about the play before the first frame (`Player`, `GameplayState`, `DrawableRuleset`).
#[derive(Clone, Debug, PartialEq)]
pub struct HudSetup {
    /// `DrawableRuleset.HasReplayLoaded` (autoplay and replays: the seek bar is interactive, the key counters and mods are shown).
    pub replay_loaded: bool,
    /// `OsuSetting.KeyOverlay` (`KeyCounterDisplay.ConfigVisibility`): the key counters show in a normal play too. Lazer's default is off; osu-rs's is on.
    pub key_overlay: bool,
    /// `BeatmapExtensions.CalculatePlayableBounds`: the first object's start time and the last object's end time.
    pub first_hit_time: f64,
    pub last_hit_time: f64,
    /// Each object's `(StartTime, EndTime)` (the song progress graph counts them).
    pub objects: Vec<(f64, f64)>,
    /// `IGameplayClock.StartTime`: where the clock began (the intro of the progress bar runs from here to the first object).
    pub clock_start_time: f64,
    /// The mods' acronyms (`ModDisplay` orders them itself: `AsOrdered`).
    pub mods: Vec<&'static str>,
    /// `Beatmap.Breaks`: `(StartTime, EndTime)`.
    pub breaks: Vec<(f64, f64)>,
    /// `DrawableRuleset.FirstAvailableHitWindows` (the hit error meter's bars and positions).
    pub hit_windows: HitWindows,
    /// The name on the leaderboard's own row (`IUser.Username` of the score: the replay's player, "Autoplay" for an autoplay).
    pub username: String,
}

impl Default for HudSetup {
    fn default() -> Self {
        HudSetup { replay_loaded: false, key_overlay: false, first_hit_time: 0.0, last_hit_time: 0.0, objects: Vec::new(), clock_start_time: 0.0, mods: Vec::new(), breaks: Vec::new(), hit_windows: HitWindows::for_overall_difficulty(5.0), username: String::new() }
    }
}
