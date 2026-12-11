//! Hit results, the judgements the judge raises, and combo / accuracy bookkeeping.
//!
//! lazer: osu.Game/Rulesets/Scoring/HitResult.cs (the `HitResultExtensions` helpers),
//! osu.Game/Rulesets/Scoring/ScoreProcessor.cs (`ApplyResultInternal`, `GetBaseScoreForResult`, `updateScore`,
//! `ComputeTotalScore`), osu.Game.Rulesets.Osu/Scoring/OsuScoreMultiplierCalculatorV2.cs.

use osu_core::{Difficulty, FlashlightMod, HitObject, HitObjectKind, Mods, NestedKind as CoreNested, PlayableBeatmap};

/// lazer: `HitResult`. `None` is not a variant: an object without a result holds `Option::None`.
///
/// The declaration order is lazer's declaration order (it matters for `IsScorable`).
#[derive(Clone, Copy, PartialEq, Eq, Debug, Hash)]
pub enum HitResult {
    Miss,
    Meh,
    Ok,
    Good,
    Great,
    Perfect,
    SmallTickMiss,
    SmallTickHit,
    LargeTickMiss,
    LargeTickHit,
    SmallBonus,
    LargeBonus,
    IgnoreMiss,
    IgnoreHit,
    ComboBreak,
    SliderTailHit,
}

impl HitResult {
    /// Every result, in declaration order. `index()` is the position in this list.
    pub const ALL: [HitResult; 16] = [
        HitResult::Miss,
        HitResult::Meh,
        HitResult::Ok,
        HitResult::Good,
        HitResult::Great,
        HitResult::Perfect,
        HitResult::SmallTickMiss,
        HitResult::SmallTickHit,
        HitResult::LargeTickMiss,
        HitResult::LargeTickHit,
        HitResult::SmallBonus,
        HitResult::LargeBonus,
        HitResult::IgnoreMiss,
        HitResult::IgnoreHit,
        HitResult::ComboBreak,
        HitResult::SliderTailHit,
    ];

    pub const COUNT: usize = 16;

    pub fn index(self) -> usize {
        self as usize
    }

    /// lazer's enum name, as the golden files write it.
    pub fn name(self) -> &'static str {
        match self {
            HitResult::Miss => "Miss",
            HitResult::Meh => "Meh",
            HitResult::Ok => "Ok",
            HitResult::Good => "Good",
            HitResult::Great => "Great",
            HitResult::Perfect => "Perfect",
            HitResult::SmallTickMiss => "SmallTickMiss",
            HitResult::SmallTickHit => "SmallTickHit",
            HitResult::LargeTickMiss => "LargeTickMiss",
            HitResult::LargeTickHit => "LargeTickHit",
            HitResult::SmallBonus => "SmallBonus",
            HitResult::LargeBonus => "LargeBonus",
            HitResult::IgnoreMiss => "IgnoreMiss",
            HitResult::IgnoreHit => "IgnoreHit",
            HitResult::ComboBreak => "ComboBreak",
            HitResult::SliderTailHit => "SliderTailHit",
        }
    }

    pub fn from_name(name: &str) -> Option<HitResult> {
        HitResult::ALL.iter().copied().find(|r| r.name() == name)
    }

    /// lazer: `HitResultExtensions.IsHit`.
    pub fn is_hit(self) -> bool {
        !matches!(
            self,
            HitResult::IgnoreMiss | HitResult::Miss | HitResult::SmallTickMiss | HitResult::LargeTickMiss | HitResult::ComboBreak
        )
    }

    /// lazer: `HitResultExtensions.AffectsCombo`.
    pub fn affects_combo(self) -> bool {
        matches!(
            self,
            HitResult::Miss
                | HitResult::Meh
                | HitResult::Ok
                | HitResult::Good
                | HitResult::Great
                | HitResult::Perfect
                | HitResult::LargeTickHit
                | HitResult::LargeTickMiss
                | HitResult::ComboBreak
                | HitResult::SliderTailHit
        )
    }

    /// lazer: `HitResultExtensions.IncreasesCombo`.
    pub fn increases_combo(self) -> bool {
        self.affects_combo() && self.is_hit()
    }

    /// lazer: `HitResultExtensions.BreaksCombo`.
    pub fn breaks_combo(self) -> bool {
        self.affects_combo() && !self.is_hit()
    }

    /// lazer: `HitResultExtensions.IsBonus`.
    pub fn is_bonus(self) -> bool {
        matches!(self, HitResult::SmallBonus | HitResult::LargeBonus)
    }

    /// lazer: `HitResultExtensions.IsTick`.
    pub fn is_tick(self) -> bool {
        matches!(self, HitResult::LargeTickHit | HitResult::LargeTickMiss | HitResult::SmallTickHit | HitResult::SmallTickMiss | HitResult::SliderTailHit)
    }

    /// lazer: `HitResultExtensions.IsBasic`: a scorable result that is neither a tick nor a bonus (`ComboBreak` is none of these).
    pub fn is_basic(self) -> bool {
        self != HitResult::ComboBreak && self.is_scorable() && !self.is_tick() && !self.is_bonus()
    }

    /// lazer: `HitResultExtensions.IsScorable`. lazer compares the enum numbers
    /// (`result >= Miss && result < IgnoreMiss`), which in declaration order is Miss up to LargeBonus.
    pub fn is_scorable(self) -> bool {
        match self {
            HitResult::ComboBreak | HitResult::SliderTailHit => true,
            HitResult::IgnoreMiss | HitResult::IgnoreHit => false,
            _ => true,
        }
    }

    /// lazer: `HitResultExtensions.AffectsAccuracy`.
    pub fn affects_accuracy(self) -> bool {
        match self {
            HitResult::ComboBreak => false,
            _ => self.is_scorable() && !self.is_bonus(),
        }
    }

    /// lazer: `ScoreProcessor.GetBaseScoreForResult`.
    pub fn base_score(self) -> i64 {
        match self {
            HitResult::SmallTickHit => 10,
            HitResult::LargeTickHit => 30,
            HitResult::SliderTailHit => 150,
            HitResult::Meh => 50,
            HitResult::Ok => 100,
            HitResult::Good => 200,
            HitResult::Great | HitResult::Perfect => 300,
            HitResult::SmallBonus => 10,
            HitResult::LargeBonus => 50,
            _ => 0,
        }
    }

    /// lazer: `Judgement.MinResult` for a judgement with this `MaxResult`.
    pub fn min_result(self) -> HitResult {
        match self {
            HitResult::SmallBonus | HitResult::LargeBonus | HitResult::IgnoreHit => HitResult::IgnoreMiss,
            HitResult::SmallTickHit => HitResult::SmallTickMiss,
            HitResult::LargeTickHit => HitResult::LargeTickMiss,
            HitResult::SliderTailHit => HitResult::IgnoreMiss,
            _ => HitResult::Miss,
        }
    }
}

/// What part of an object a judgement belongs to. `None` in [`Judgement::nested`] means the object itself.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum NestedKind {
    Head,
    Tick,
    Repeat,
    Tail,
    /// A spinner tick or bonus tick.
    SpinnerTick,
}

impl NestedKind {
    pub fn name(self) -> &'static str {
        match self {
            NestedKind::Head => "head",
            NestedKind::Tick => "tick",
            NestedKind::Repeat => "repeat",
            NestedKind::Tail => "tail",
            NestedKind::SpinnerTick => "spinner_tick",
        }
    }

    pub fn from_name(name: &str) -> Option<NestedKind> {
        [NestedKind::Head, NestedKind::Tick, NestedKind::Repeat, NestedKind::Tail, NestedKind::SpinnerTick]
            .into_iter()
            .find(|k| k.name() == name)
    }
}

impl From<CoreNested> for NestedKind {
    fn from(k: CoreNested) -> Self {
        match k {
            CoreNested::Head => NestedKind::Head,
            CoreNested::Tick => NestedKind::Tick,
            CoreNested::Repeat => NestedKind::Repeat,
            CoreNested::Tail => NestedKind::Tail,
        }
    }
}

/// Score processor counts at the moment a [`Judgement`] was applied (lazer: `ScoreProcessor.PopulateScore`).
#[derive(Clone, Copy, PartialEq, Debug, Default)]
pub struct JudgementScore {
    pub max_combo: u32,
    pub great: u32,
    pub ok: u32,
    pub meh: u32,
    pub miss: u32,
    pub slider_tail_hit: u32,
    pub large_tick_hit: u32,
    pub large_tick_miss: u32,
    pub accuracy: f64,
}

/// One judgement lazer would raise (lazer: `JudgementResult` as seen by `ScoreProcessor.NewJudgement`).
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Judgement {
    /// Index of the top-level object in `PlayableBeatmap::objects`.
    pub index: usize,
    pub nested: Option<NestedKind>,
    /// Where the nested object sits: the index into `Slider::nested` for a slider's head, tick, repeat or tail, and
    /// into `Spinner::ticks` for a spinner tick. `None` for the object itself. (The golden files do not hold it:
    /// `golden::parse_judge` leaves it `None`.)
    pub nested_index: Option<usize>,
    /// The judged object's own start time (lazer: `HitObject.StartTime`).
    pub time: f64,
    /// The judged object's own end time (lazer: `HitObject.GetEndTime()`).
    pub end_time: f64,
    /// lazer: `JudgementResult.TimeOffset`: how early (negative) or late the result was, clamped by
    /// `HitObject.MaximumJudgementOffset`.
    pub time_offset: f64,
    pub result: HitResult,
    pub max_result: HitResult,
    /// lazer: `ScoreProcessor.TotalScore` right after this result was applied.
    pub total_score: i64,
    /// lazer: `ScoreProcessor.Combo` right after this result was applied.
    pub combo: u32,
    /// lazer: `HealthProcessor.Health` just before this result was applied (after the drain of the pass).
    pub health_before: f64,
    /// The health increase the health processor computed for this result (lazer: `GetHealthIncreaseFor`), before
    /// the health was clamped to 0..=1. Zero for a result applied after an enforced failure.
    pub health_change: f64,
    /// lazer: `HealthProcessor.Health` right after this result was applied.
    pub health: f64,
    /// lazer: `JudgementResult.GameplayRate`: the speed of the song when the result was applied
    /// ([`crate::Judge::rate`]). lazer divides time offsets by it for the unstable rate. The golden files do not hold
    /// it: `golden::parse_judge` leaves 1.
    pub gameplay_rate: f64,
    /// lazer: `OsuHitCircleJudgementResult.CursorPositionAtHit`, for a hit circle or slider head: the press nearest the object's
    /// centre that reached it (the hit itself, or an earlier press that did not hit), in playfield coordinates. `None`: no press
    /// reached it (a miss with no click), and for every other kind of object.
    pub position: Option<osu_core::Vec2>,
    /// Score processor counts right after this result was applied (lazer: `ScoreProcessor.PopulateScore`).
    pub score: JudgementScore,
}

/// What lazer's `ScoreProcessor.ApplyBeatmap` works out before the first note: it simulates a perfect play (every
/// judged thing gets its max result, nested objects before their parent) and keeps the totals.
///
/// lazer: JudgementProcessor.SimulateAutoplay, ScoreProcessor.Reset(storeResults: true).
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct ScoreSetup {
    /// lazer: `scoreMultiplier` (the mods).
    pub multiplier: f64,
    /// lazer: `maximumBaseScore`.
    pub maximum_base_score: f64,
    /// lazer: `maximumAccuracyJudgementCount`.
    pub maximum_accuracy_judgement_count: i32,
    /// lazer: `maximumComboPortion`.
    pub maximum_combo_portion: f64,
    /// lazer: `MaximumTotalScore` (a perfect play, bonus included).
    pub maximum_total_score: i64,
    /// lazer: `MaximumCombo`.
    pub maximum_combo: u32,
    /// lazer: the sum of `MaximumStatistics` over the basic results (`ScoreInfoExtensions.getDisplayScore`'s `maxBasicJudgements`):
    /// what the classic score conversion needs.
    pub max_basic_judgements: u32,
    /// lazer: `ScoreProcessor.MaximumStatistics`: how many results of each kind a perfect play raises (by max result), indexed by
    /// [`HitResult::index`]. The results screen's statistics rows read it (`maximum_statistics` of `ScoreInfo`).
    pub maximum_statistics: [u32; HitResult::COUNT],
}

impl ScoreSetup {
    /// No map: nothing to normalise by (progress is 1 until a result counts), multiplier 1.
    pub const NONE: ScoreSetup =
        ScoreSetup { multiplier: 1.0, maximum_base_score: 0.0, maximum_accuracy_judgement_count: 0, maximum_combo_portion: 0.0, maximum_total_score: 0, maximum_combo: 0, max_basic_judgements: 0, maximum_statistics: [0; HitResult::COUNT] };

    /// The simulated perfect play of `map`.
    pub fn simulate(map: &PlayableBeatmap) -> ScoreSetup {
        let multiplier = score_multiplier(&map.mods, &map.original_difficulty);
        // lazer: the first Reset (storeResults false) leaves every maximum at 0, so `updateScore` inside the second
        // Reset sees both progress values as 1.
        let mut sim = ScoreState { setup: ScoreSetup { multiplier, ..ScoreSetup::NONE }, ..ScoreState::new() };

        for o in &map.objects {
            // lazer: JudgementProcessor.EnumerateHitObjects: nested objects first, then the object.
            for max in max_results_of(o, map.mods.classic.is_some_and(|c| c.no_slider_head_accuracy)) {
                sim.apply(max, max);
            }
        }

        sim.update_total();

        ScoreSetup {
            multiplier,
            maximum_base_score: sim.current_base_score as f64,
            maximum_accuracy_judgement_count: sim.current_accuracy_judgement_count,
            maximum_combo_portion: sim.current_combo_portion,
            maximum_total_score: sim.total_score,
            maximum_combo: sim.max_combo,
            max_basic_judgements: (0..HitResult::COUNT).filter(|&i| HitResult::ALL[i].is_basic()).map(|i| sim.counts[i]).sum(),
            maximum_statistics: sim.counts,
        }
    }
}

/// The max result of everything lazer judges on `o`, nested objects first, in lazer's order. `classic_sliders` is
/// `Slider.ClassicSliderBehaviour` (the Classic mod's `NoSliderHeadAccuracy`).
pub(crate) fn max_results_of(o: &HitObject, classic_sliders: bool) -> Vec<HitResult> {
    let mut v = Vec::new();

    match &o.kind {
        HitObjectKind::Circle => v.push(HitResult::Great),
        HitObjectKind::Slider(s) => {
            for n in &s.nested {
                v.push(match n.kind {
                    // lazer: SliderHeadCircle / SliderTailCircle.CreateJudgement with ClassicSliderBehaviour.
                    CoreNested::Head if classic_sliders => HitResult::LargeTickHit,
                    CoreNested::Head => HitResult::Great,
                    CoreNested::Tick | CoreNested::Repeat => HitResult::LargeTickHit,
                    CoreNested::Tail if classic_sliders => HitResult::SmallTickHit,
                    CoreNested::Tail => HitResult::SliderTailHit,
                });
            }
            // lazer: Slider.CreateJudgement.
            v.push(if classic_sliders { HitResult::Great } else { HitResult::IgnoreHit });
        }
        HitObjectKind::Spinner(s) => {
            for t in &s.ticks {
                v.push(if t.bonus { HitResult::LargeBonus } else { HitResult::SmallBonus });
            }
            v.push(HitResult::Great);
        }
    }

    v
}

/// lazer: `ScoreMultiplierCalculator.CalculateFor` with `OsuScoreMultiplierCalculatorV2` (the version lazer uses for a
/// new score). `rate` above 1 counts as Double Time and below 1 as Half Time; difficulty overrides count as Difficulty
/// Adjust, measured against `original` (the map's difficulty before mods), with Hidden's and Flashlight's settings
/// as `Mods` carries them.
///
/// lazer: OsuScoreMultiplierCalculatorV2 `easyMultiplier`, `halfTimeMultiplier`, `doubleTimeMultiplier`,
/// `hiddenMultiplier`, `difficultyAdjustMultiplier`.
pub fn score_multiplier(mods: &Mods, original: &Difficulty) -> f64 {
    let mut result = 1.0;

    // lazer: OsuScoreMultiplierCalculatorV2 `Single<OsuModClassic>`.
    if let Some(classic) = mods.classic {
        result *= if classic.classic_note_lock { 0.985 } else { 0.96 };
    }

    if mods.easy {
        // lazer: OsuScoreMultiplierCalculatorV2.easyMultiplier: 0.8x base multiplier, reduced by 0.1x per extra life above the default (2)
        result *= (0.8 - f64::max(0.0, 0.1 * (f64::from(mods.easy_retries) - 2.0))).max(0.4);
    }

    // lazer: OsuScoreMultiplierCalculatorV2: `Single<OsuModNoFail>(hasMultiplier: 0.5)`
    if mods.no_fail {
        result *= 0.5;
    }

    if mods.hard_rock {
        result *= 1.09;
    }

    // lazer: OsuScoreMultiplierCalculatorV2: Relax and Autopilot 0.1, Spun Out 0.95; Strict Tracking, Accuracy Challenge, Alternate and
    // Single Tap are 1.0.
    if mods.assist.relax {
        result *= 0.1;
    }

    if mods.assist.autopilot {
        result *= 0.1;
    }

    if mods.assist.spun_out {
        result *= 0.95;
    }

    // lazer: `Combination<OsuModHidden, OsuModBlinds>`, `Combination<OsuModTraceable, OsuModBlinds>` and
    // `Single<OsuModBlinds>` are all 1.24 (neither Hidden's nor Traceable's own multiplier adds to it)
    if mods.blinds {
        result *= 1.24;
    } else {
        if mods.hidden {
            // lazer: OsuScoreMultiplierCalculatorV2.hiddenMultiplier (otherModsProvideTimingInfo false):
            // 1.04, minus 0.02 with OnlyFadeApproachCircles
            result *= if mods.only_fade_approach_circles { 1.02 } else { 1.04 };
        }
        // lazer: OsuScoreMultiplierCalculatorV2 `Single<OsuModTraceable>` 1.02
        if mods.traceable {
            result *= 1.02;
        }
    }

    // lazer: OsuScoreMultiplierCalculatorV2 `Single<OsuModFlashlight>` (no Freeze Frame here)
    if let Some(flashlight) = &mods.flashlight {
        result *= flashlight_multiplier(flashlight);
    }

    if mods.rate > 1.0 {
        result *= double_time_multiplier(mods.rate);
    } else if mods.rate < 1.0 {
        result *= half_time_multiplier(mods.rate);
    }

    let o = &mods.overrides;

    if !o.is_empty() {
        let diff = |selected: Option<f32>, original: f32| (f64::from(selected.unwrap_or(original)) - f64::from(original)).abs();
        let one = |d: f64| (1.0 - d * 0.5).max(0.1);
        let m = one(diff(o.cs, original.cs)) * one(diff(o.hp, original.hp)) * one(diff(o.od, original.od)) * one(diff(o.ar, original.ar));
        result *= m.max(0.1);
    }

    // lazer: OsuScoreMultiplierCalculatorV2: Target Practice 0.01, Random 0.7, (Mirror 1.0)
    if mods.target_practice.is_some() {
        result *= 0.01;
    }
    if mods.random.is_some() {
        result *= 0.7;
    }
    result
}

/// lazer: `OsuScoreMultiplierCalculatorV2.flashlightMultiplier`: 1.2x at the default size (1), reduced by 0.02x per
/// 0.1 increase in size, never below 1.02x or above 1.2x; without combo-based size only a fifth of the bonus counts.
fn flashlight_multiplier(flashlight: &FlashlightMod) -> f64 {
    let mut value = (1.2 - 0.2 * (f64::from(flashlight.size_multiplier) - 1.0)).clamp(1.02, 1.2);
    if !flashlight.combo_based_size {
        value = 1.0 + (value - 1.0) / 5.0;
    }
    value
}

/// lazer: a `BindableDouble` setting with a range and a precision of 0.01: the value is clamped to the range, then
/// rounded to the precision (`BindableNumber.setValue` rounds as a decimal, to even on a tie, and the result is the
/// double nearest to the decimal, which is what dividing the whole number of hundredths by 100 gives).
fn setting(value: f64, min: f64, max: f64) -> f64 {
    let hundredths = (value.clamp(min, max) * 100.0 * 1e9).round() / 1e9;
    hundredths.round_ties_even() / 100.0
}

/// lazer: `OsuScoreMultiplierCalculatorV2.halfTimeMultiplier` for a rate below 1. The rate is lazer's
/// `ModHalfTime.SpeedChange`, a setting from 0.5 to 0.99 in steps of 0.01; lazer has no mod for a lower rate (the
/// practice speeds of this client go down to 0.25), so a lower rate counts as 0.5x, the multiplier of lazer's slowest
/// Half Time. Without the clamp the formula goes negative below 0.357.
fn half_time_multiplier(rate: f64) -> f64 {
    let speed_change = setting(rate, 0.5, 0.99);
    // 0.2x at 0.5x speed, +0.07x per 0.05x speed increment.
    ((speed_change * 20.0) as i32) as f64 / 20.0 * 1.4 - 0.5
}

/// lazer: `OsuScoreMultiplierCalculatorV2.doubleTimeMultiplier` for a rate above 1. The rate is lazer's
/// `ModDoubleTime.SpeedChange`, a setting from 1.01 to 2 in steps of 0.01 (a higher rate counts as 2x).
fn double_time_multiplier(rate: f64) -> f64 {
    let speed_change = setting(rate, 1.01, 2.0);
    // Floor to the nearest multiple of 0.1.
    let value = ((speed_change * 10.0) as i32) as f64 / 10.0;
    // 0.01 penalty for non-default rates.
    let penalty = if value != 1.5 && value != 1.0 { 0.01 } else { 0.0 };
    // Linear from 1.0 to 1.46, minus the penalty.
    (value - 1.0) * 0.46 + 1.0 - penalty
}

/// lazer: `ScoreProcessor.MAX_SCORE`.
pub const MAX_SCORE: f64 = 1_000_000.0;

/// lazer: `ScoreInfoExtensions.convertStandardisedToClassic` for osu! (ruleset 0): a ballpark stable-style score from the standardised
/// one and the number of basic judgements of a perfect play. The classic mode of `GetDisplayScore`.
pub fn classic_score(standardised_total_score: i64, max_basic_judgements: u32) -> i64 {
    let object_count = f64::from(max_basic_judgements);
    // lazer: Math.Pow(objectCount, 2) is exact for these integers, Math.Round rounds half to even
    ((object_count.powi(2) * 32.57 + 100000.0) * standardised_total_score as f64 / MAX_SCORE).round_ties_even() as i64
}

/// Combo, accuracy, total score and result counts (lazer: `ScoreProcessor`, without health).
#[derive(Clone, Debug, PartialEq)]
pub struct ScoreState {
    pub combo: u32,
    pub max_combo: u32,
    /// Number of judgements per result kind, indexed by [`HitResult::index`].
    pub counts: [u32; HitResult::COUNT],
    /// Slider tails that were missed: results `IgnoreMiss` whose max result is `SliderTailHit`. `count(IgnoreMiss)`
    /// also holds the slider's own result and the spinner bonus ticks that were not hit, so it is not this number.
    pub slider_tail_misses: u32,
    setup: ScoreSetup,
    current_base_score: i64,
    current_max_base_score: i64,
    current_accuracy_judgement_count: i32,
    current_combo_portion: f64,
    current_bonus_portion: f64,
    total_score_without_mods: i64,
    total_score: i64,
}

impl Default for ScoreState {
    fn default() -> Self {
        Self::new()
    }
}

impl ScoreState {
    /// A fresh state with no map behind it: total score uses [`ScoreSetup::NONE`].
    pub const fn new() -> Self {
        Self::with_setup(ScoreSetup::NONE)
    }

    /// A fresh state that normalises by `setup`.
    pub const fn with_setup(setup: ScoreSetup) -> Self {
        Self {
            combo: 0,
            max_combo: 0,
            counts: [0; HitResult::COUNT],
            slider_tail_misses: 0,
            setup,
            current_base_score: 0,
            current_max_base_score: 0,
            current_accuracy_judgement_count: 0,
            current_combo_portion: 0.0,
            current_bonus_portion: 0.0,
            total_score_without_mods: 0,
            total_score: 0,
        }
    }

    /// The setup this state normalises by.
    pub fn setup(&self) -> &ScoreSetup {
        &self.setup
    }

    /// lazer: `ScoreProcessor.Accuracy`: 1 while nothing counts yet.
    pub fn accuracy(&self) -> f64 {
        if self.current_max_base_score > 0 {
            self.current_base_score as f64 / self.current_max_base_score as f64
        } else {
            1.0
        }
    }

    /// Counts and accuracy right after a judgement (lazer: `ScoreProcessor.PopulateScore`).
    pub fn snapshot(&self) -> JudgementScore {
        JudgementScore {
            max_combo: self.max_combo,
            great: self.count(HitResult::Great),
            ok: self.count(HitResult::Ok),
            meh: self.count(HitResult::Meh),
            miss: self.count(HitResult::Miss),
            slider_tail_hit: self.count(HitResult::SliderTailHit),
            large_tick_hit: self.count(HitResult::LargeTickHit),
            large_tick_miss: self.count(HitResult::LargeTickMiss),
            accuracy: self.accuracy(),
        }
    }

    /// lazer: `ScoreProcessor.MaximumAccuracy`: the best accuracy still reachable, 1 while nothing counts yet.
    pub fn maximum_accuracy(&self) -> f64 {
        let maximum_base_score = self.setup.maximum_base_score;

        if maximum_base_score > 0.0 {
            (self.current_base_score as f64 + (maximum_base_score - self.current_max_base_score as f64)) / maximum_base_score
        } else {
            1.0
        }
    }

    /// lazer: `ScoreProcessor.TotalScore` (standardised score, with the mod multiplier): 0 until the first result.
    pub fn total_score(&self) -> i64 {
        self.total_score
    }

    /// lazer: `ScoreInfoExtensions.GetDisplayScore(ScoringMode.Classic)` for osu! (ruleset 0): `convertStandardisedToClassic`
    /// of `total_score` with the map's basic judgement count.
    pub fn classic_score(&self) -> i64 {
        classic_score(self.total_score, self.setup.max_basic_judgements)
    }

    /// lazer: `ScoreInfoExtensions.GetDisplayScore(mode)`.
    pub fn display_score(&self, classic: bool) -> i64 {
        if classic {
            self.classic_score()
        } else {
            self.total_score
        }
    }

    /// lazer: `ScoreProcessor.TotalScoreWithoutMods`.
    pub fn total_score_without_mods(&self) -> i64 {
        self.total_score_without_mods
    }

    pub fn count(&self, result: HitResult) -> u32 {
        self.counts[result.index()]
    }

    /// lazer: `ScoreProcessor.ApplyResultInternal`.
    pub(crate) fn apply(&mut self, result: HitResult, max_result: HitResult) {
        self.counts[result.index()] += 1;

        // Only a slider tail has SliderTailHit as its max result.
        if result == HitResult::IgnoreMiss && max_result == HitResult::SliderTailHit {
            self.slider_tail_misses += 1;
        }

        if result.increases_combo() {
            self.combo += 1;
        } else if result.breaks_combo() {
            self.combo = 0;
        }

        self.max_combo = self.max_combo.max(self.combo);

        if max_result.affects_accuracy() {
            self.current_max_base_score += max_result.base_score();
            self.current_accuracy_judgement_count += 1;
        }

        if result.affects_accuracy() {
            self.current_base_score += result.base_score();
        }

        if result.is_bonus() {
            // lazer: ScoreProcessor.GetBonusScoreChange
            self.current_bonus_portion += result.base_score() as f64;
        } else if result.is_scorable() {
            // lazer: ScoreProcessor.GetComboScoreChange; the combo is the one after this judgement.
            self.current_combo_portion += max_result.base_score() as f64 * f64::from(self.combo).powf(COMBO_EXPONENT);
        }

        self.update_total();
    }

    /// lazer: ScoreProcessor.updateScore (the score part) and `ComputeTotalScore`.
    fn update_total(&mut self) {
        let accuracy = self.accuracy();
        let combo_progress = if self.setup.maximum_combo_portion > 0.0 { self.current_combo_portion / self.setup.maximum_combo_portion } else { 1.0 };
        let accuracy_progress = if self.setup.maximum_accuracy_judgement_count > 0 {
            f64::from(self.current_accuracy_judgement_count) / f64::from(self.setup.maximum_accuracy_judgement_count)
        } else {
            1.0
        };

        let total = 500000.0 * accuracy * combo_progress + 500000.0 * accuracy.powf(5.0) * accuracy_progress + self.current_bonus_portion;

        // C# `(long)Math.Round(x)` rounds half to even.
        self.total_score_without_mods = total.round_ties_even() as i64;
        self.total_score = (self.total_score_without_mods as f64 * self.setup.multiplier).round_ties_even() as i64;
    }
}

/// lazer: ScoreProcessor.COMBO_EXPONENT.
const COMBO_EXPONENT: f64 = 0.5;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn combo_rules_follow_lazer() {
        // Misses and missed ticks break the combo; a missed slider tail (IgnoreMiss) does not.
        for r in [HitResult::Miss, HitResult::LargeTickMiss, HitResult::ComboBreak] {
            assert!(r.breaks_combo(), "{r:?}");
            assert!(!r.increases_combo());
        }
        for r in [HitResult::Great, HitResult::Ok, HitResult::Meh, HitResult::LargeTickHit, HitResult::SliderTailHit] {
            assert!(r.increases_combo(), "{r:?}");
        }
        for r in [HitResult::IgnoreMiss, HitResult::IgnoreHit, HitResult::SmallBonus, HitResult::LargeBonus] {
            assert!(!r.affects_combo(), "{r:?}");
        }
    }

    #[test]
    fn bonus_and_ignore_do_not_touch_accuracy() {
        for r in [HitResult::SmallBonus, HitResult::LargeBonus, HitResult::IgnoreHit, HitResult::IgnoreMiss, HitResult::ComboBreak] {
            assert!(!r.affects_accuracy(), "{r:?}");
        }
        for r in [HitResult::Great, HitResult::Miss, HitResult::LargeTickHit, HitResult::LargeTickMiss, HitResult::SliderTailHit] {
            assert!(r.affects_accuracy(), "{r:?}");
        }
    }

    #[test]
    fn accuracy_is_current_over_maximum_base_score() {
        let mut s = ScoreState::new();
        assert_eq!(s.accuracy(), 1.0);
        s.apply(HitResult::Great, HitResult::Great);
        s.apply(HitResult::Ok, HitResult::Great);
        // (300 + 100) / (300 + 300)
        assert_eq!(s.accuracy(), 400.0 / 600.0);
        s.apply(HitResult::Miss, HitResult::Great);
        assert_eq!(s.combo, 0);
        assert_eq!(s.max_combo, 2);
        // A missed tail costs 150 of accuracy but leaves the combo alone.
        s.apply(HitResult::Great, HitResult::Great);
        s.apply(HitResult::IgnoreMiss, HitResult::SliderTailHit);
        assert_eq!(s.combo, 1);
        assert_eq!(s.accuracy(), 700.0 / 1350.0);
    }

    #[test]
    fn slider_tail_misses_do_not_count_other_ignore_misses() {
        let mut s = ScoreState::new();
        s.apply(HitResult::IgnoreMiss, HitResult::SliderTailHit);
        // the slider's own result and an unhit spinner bonus tick are IgnoreMiss too
        s.apply(HitResult::IgnoreMiss, HitResult::IgnoreHit);
        s.apply(HitResult::IgnoreMiss, HitResult::SmallBonus);
        s.apply(HitResult::SliderTailHit, HitResult::SliderTailHit);
        assert_eq!(s.count(HitResult::IgnoreMiss), 3);
        assert_eq!(s.slider_tail_misses, 1);
    }

    #[test]
    fn min_results() {
        assert_eq!(HitResult::Great.min_result(), HitResult::Miss);
        assert_eq!(HitResult::LargeTickHit.min_result(), HitResult::LargeTickMiss);
        assert_eq!(HitResult::SliderTailHit.min_result(), HitResult::IgnoreMiss);
        assert_eq!(HitResult::IgnoreHit.min_result(), HitResult::IgnoreMiss);
        assert_eq!(HitResult::SmallBonus.min_result(), HitResult::IgnoreMiss);
    }

    #[test]
    fn names_round_trip() {
        for r in HitResult::ALL {
            assert_eq!(HitResult::from_name(r.name()), Some(r));
        }
    }
}
