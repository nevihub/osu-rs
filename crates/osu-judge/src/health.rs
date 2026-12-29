//! Health: the drain rate lazer finds before play, the drain over time, and the change per result.
//!
//! lazer: osu.Game/Rulesets/Scoring/HealthProcessor.cs, DrainingHealthProcessor.cs,
//! osu.Game.Rulesets.Osu/Scoring/OsuHealthProcessor.cs (the osu! ruleset's `CreateHealthProcessor`),
//! osu.Game.Rulesets.Osu/Scoring/OsuLegacyHealthProcessor.cs and osu.Game/Rulesets/Scoring/LegacyDrainingHealthProcessor.cs
//! (the Classic mod's `ClassicHealth`),
//! osu.Game/Rulesets/Judgements/Judgement.cs `HealthIncreaseFor`, osu.Game/Utils/PeriodTracker.cs.

use osu_core::{difficulty_range, HitObject, HitObjectKind, NestedKind as CoreNested, PlayableBeatmap};

use crate::result::HitResult;

/// lazer: DrainingHealthProcessor.minimum_health_error.
const MINIMUM_HEALTH_ERROR: f64 = 0.01;
/// lazer: DrainingHealthProcessor.min_health_target / mid_health_target / max_health_target.
const MIN_HEALTH_TARGET: f64 = 0.99;
const MID_HEALTH_TARGET: f64 = 0.9;
const MAX_HEALTH_TARGET: f64 = 0.4;
/// lazer: Judgement.DEFAULT_MAX_HEALTH_INCREASE.
const DEFAULT_MAX_HEALTH_INCREASE: f64 = 0.05;
/// lazer: Precision.DOUBLE_EPSILON, the default of `Precision.AlmostBigger(double, double)`.
const DOUBLE_EPSILON: f64 = 1e-7;

/// lazer: OsuHealthProcessor.currentComboResult values (`ComboResult`), ordered so that `min` is lazer's.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug)]
enum ComboResult {
    None,
    Good,
    Perfect,
}

/// The kind of lazer hit object a result belongs to, as far as the health rules look (`result.HitObject is ...`).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum HealthClass {
    Circle,
    Slider,
    Spinner,
    SliderHead,
    SliderTick,
    SliderRepeat,
    SliderTail,
    SpinnerTick,
}

impl HealthClass {
    pub(crate) fn of_nested(kind: CoreNested) -> HealthClass {
        match kind {
            CoreNested::Head => HealthClass::SliderHead,
            CoreNested::Tick => HealthClass::SliderTick,
            CoreNested::Repeat => HealthClass::SliderRepeat,
            CoreNested::Tail => HealthClass::SliderTail,
        }
    }
}

/// What lazer's health processor works out before the first note (`ApplyBeatmap`).
#[derive(Clone, Debug, PartialEq)]
pub struct HealthSetup {
    /// lazer: `DrainStartTime`: the start time of the first object.
    pub drain_start_time: f64,
    /// lazer: `DrainLenience` (the osu! ruleset uses 0).
    pub drain_lenience: f64,
    /// The map's HP after mods (lazer: `Beatmap.Difficulty.DrainRate`).
    pub hp: f64,
    /// lazer: `targetMinimumHealth`: the lowest health a perfect play should reach.
    pub target_minimum_health: f64,
    /// lazer: `DrainRate`: health lost per ms of play.
    pub drain_rate: f64,
    /// lazer: `gameplayEndTime`: the end time of the last object in the list.
    pub gameplay_end_time: f64,
    /// How many health increases the drain-rate search ran over (lazer: `healthIncreases.Count`).
    pub increase_count: usize,
    /// Their sum, added in order.
    pub increase_sum: f64,
    pub first_increase_time: f64,
    pub last_increase_time: f64,
    /// The map's break periods `(start, end)` as the health processor reads them (lazer: `Beatmap.Breaks`).
    pub breaks: Vec<(f64, f64)>,
    /// The periods without drain `(start, end)`, sorted by start (lazer: `noDrainPeriodTracker`'s periods): from the
    /// end of the last object before a break to the start of the first object after it.
    pub no_drain_periods: Vec<(f64, f64)>,
    /// lazer: `LegacyDrainingHealthProcessor.HpMultiplierNormal` after the drain-rate search. `None` for the default
    /// health processor, which has none.
    pub hp_multiplier_normal: Option<f64>,
}

/// The fail conditions the mods add on top of an empty health bar (lazer: `ModFailCondition.FailCondition`, subscribed to
/// `HealthProcessor.FailConditions`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct FailConditions {
    /// lazer: ModSuddenDeath: `result.Type.AffectsCombo() && !result.IsHit`. 
    pub sudden_death: bool,
    /// lazer: `OsuModSuddenDeath.FailOnSliderTail` (with Sudden Death): also a slider tail that is not hit, which only counts as `IgnoreMiss`.
    pub slider_tail: bool,
    /// lazer: ModPerfect: a result that is not the judgement's maximum, for every judgement that has to do with combo or accuracy.
    pub perfect: bool,
}

impl FailConditions {
    /// Whether `result` (of a judgement whose best result is `max_result`) meets one of the conditions.
    pub fn met_by(&self, result: HitResult, max_result: HitResult) -> bool {
        self.met_by_class(result, max_result, false)
    }

    /// [`FailConditions::met_by`] knowing whether the result belongs to a slider tail.
    pub(crate) fn met_by_class(&self, result: HitResult, max_result: HitResult, slider_tail: bool) -> bool {
        if self.sudden_death && result.affects_combo() && !result.is_hit() {
            return true;
        }
        // lazer: OsuModSuddenDeath.FailCondition: `FailOnSliderTail.Value && result.HitObject is SliderTailCircle && !result.IsHit`
        if self.sudden_death && self.slider_tail && slider_tail && !result.is_hit() {
            return true;
        }
        let relevant = |r: HitResult| r.affects_accuracy() || r.affects_combo();
        self.perfect && (relevant(max_result.min_result()) || relevant(max_result) || relevant(result)) && result != max_result
    }
}

/// The first moment health reached the fail condition (lazer: `HealthProcessor.TriggerFailure`).
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct FailInfo {
    /// Position of the judgement that did it, counting from 0 in the order the judge raised them since the last reset.
    pub judgement: usize,
    /// `Time.Current` of the pass that raised it, in map ms.
    pub time: f64,
}

/// lazer: Judgement.HealthIncreaseFor, the default table (what `JudgementResult.HealthIncrease` gives).
fn judgement_health_increase(result: HitResult) -> f64 {
    match result {
        HitResult::SmallTickHit => DEFAULT_MAX_HEALTH_INCREASE * 0.5,
        HitResult::SmallTickMiss => -DEFAULT_MAX_HEALTH_INCREASE * 0.5,
        HitResult::SliderTailHit | HitResult::LargeTickHit => DEFAULT_MAX_HEALTH_INCREASE,
        HitResult::LargeTickMiss => -DEFAULT_MAX_HEALTH_INCREASE,
        HitResult::Miss => -DEFAULT_MAX_HEALTH_INCREASE * 2.0,
        HitResult::Meh => DEFAULT_MAX_HEALTH_INCREASE * 0.05,
        HitResult::Ok => DEFAULT_MAX_HEALTH_INCREASE * 0.5,
        HitResult::Good => DEFAULT_MAX_HEALTH_INCREASE * 0.75,
        HitResult::Great => DEFAULT_MAX_HEALTH_INCREASE,
        HitResult::Perfect => DEFAULT_MAX_HEALTH_INCREASE * 1.05,
        HitResult::SmallBonus => DEFAULT_MAX_HEALTH_INCREASE * 0.5,
        HitResult::LargeBonus => DEFAULT_MAX_HEALTH_INCREASE,
        _ => 0.0,
    }
}

/// lazer: OsuHealthProcessor.getHealthIncreaseFor (the part that does not look at the combo).
fn osu_health_increase(hp: f64, result: HitResult, class: HealthClass) -> f64 {
    match result {
        HitResult::SmallTickMiss | HitResult::LargeTickMiss => difficulty_range(hp, -0.02, -0.075, -0.14),
        HitResult::Miss => difficulty_range(hp, -0.03, -0.125, -0.2),
        HitResult::SmallTickHit => 0.02,
        HitResult::SliderTailHit | HitResult::LargeTickHit => match class {
            HealthClass::SliderTick => 0.015,
            HealthClass::SliderHead | HealthClass::SliderTail | HealthClass::SliderRepeat => 0.02,
            _ => judgement_health_increase(result),
        },
        HitResult::Meh => 0.002,
        HitResult::Ok => 0.011,
        HitResult::Great => 0.03,
        HitResult::SmallBonus => 0.0085,
        HitResult::LargeBonus => 0.01,
        _ => judgement_health_increase(result),
    }
}

/// lazer: OsuLegacyHealthProcessor.GetHealthIncreaseFor, with `hp_multiplier_normal` as `HpMultiplierNormal`.
fn legacy_health_increase(hp: f64, hp_multiplier_normal: f64, result: HitResult, class: HealthClass) -> f64 {
    let increase = match result {
        HitResult::SmallTickMiss | HitResult::LargeTickMiss => return difficulty_range(hp, -0.02, -0.075, -0.14),
        HitResult::Miss => return difficulty_range(hp, -0.03, -0.125, -0.2),
        // This result always comes from the slider tail, which is judged the same as a repeat.
        HitResult::SmallTickHit => 0.02,
        // This result comes from either a slider tick or repeat.
        HitResult::SliderTailHit | HitResult::LargeTickHit => {
            if class == HealthClass::SliderTick {
                0.015
            } else {
                0.02
            }
        }
        HitResult::Meh => 0.002,
        HitResult::Ok => 0.011,
        HitResult::Great => 0.03,
        HitResult::SmallBonus => 0.0085,
        HitResult::LargeBonus => 0.01,
        _ => 0.0,
    };

    hp_multiplier_normal * increase
}

/// The nested judged things of `o` in lazer's `NestedHitObjects` order, with their max result, health class and time
/// (`classic_sliders` is `Slider.ClassicSliderBehaviour`). Spinner ticks are all there, bonus ticks too (`bonus`).
pub(crate) fn visit_nested_maxes(o: &HitObject, classic_sliders: bool, mut visit: impl FnMut(f64, HitResult, HealthClass, bool)) {
    match &o.kind {
        HitObjectKind::Circle => {}
        HitObjectKind::Slider(s) => {
            for n in &s.nested {
                let result = match n.kind {
                    CoreNested::Head if classic_sliders => HitResult::LargeTickHit,
                    CoreNested::Head => HitResult::Great,
                    CoreNested::Tick | CoreNested::Repeat => HitResult::LargeTickHit,
                    CoreNested::Tail if classic_sliders => HitResult::SmallTickHit,
                    CoreNested::Tail => HitResult::SliderTailHit,
                };
                visit(n.start_time, result, HealthClass::of_nested(n.kind), false);
            }
        }
        HitObjectKind::Spinner(sp) => {
            for t in &sp.ticks {
                visit(t.start_time, if t.bonus { HitResult::LargeBonus } else { HitResult::SmallBonus }, HealthClass::SpinnerTick, t.bonus);
            }
        }
    }
}

/// The max result and health class of the object `o` itself.
pub(crate) fn top_max(o: &HitObject, classic_sliders: bool) -> (HitResult, HealthClass) {
    match &o.kind {
        HitObjectKind::Circle => (HitResult::Great, HealthClass::Circle),
        HitObjectKind::Slider(_) => (if classic_sliders { HitResult::Great } else { HitResult::IgnoreHit }, HealthClass::Slider),
        HitObjectKind::Spinner(_) => (HitResult::Great, HealthClass::Spinner),
    }
}

/// lazer: LegacyDrainingHealthProcessor.ComputeDrainRate. Returns the drain rate and the final `HpMultiplierNormal`.
fn compute_legacy_drain_rate(map: &PlayableBeatmap, hp: f64, drain_start_time: f64, classic_sliders: bool) -> (f64, f64) {
    let lowest_hp_ever = difficulty_range(hp, 0.975, 0.8, 0.3);
    let lowest_hp_end = difficulty_range(hp, 0.99, 0.9, 0.4);
    let hp_recovery_available = difficulty_range(hp, 0.04, 0.02, 0.0);

    // lazer: Reset sets HpMultiplierNormal to 1 before the search.
    let mut hp_multiplier_normal = 1.0_f64;
    let mut test_drop = 0.00025_f64;

    loop {
        let mut current_hp = 1.0_f64;
        let mut current_hp_uncapped = 1.0_f64;
        let mut lowest_hp = current_hp;
        let mut last_time = drain_start_time;
        let mut current_break = 0usize;
        let mut fail = false;
        let mut top_level_object_count = 0i32;

        for h in &map.objects {
            top_level_object_count += 1;

            while current_break < map.breaks.len() && map.breaks[current_break].end_time <= h.start_time {
                // If two hitobjects are separated by a break period, there is no drain for the full duration between the hitobjects.
                last_time = h.start_time;
                current_break += 1;
            }

            let amount = test_drop * (h.start_time - last_time);
            current_hp_uncapped = (current_hp_uncapped - amount).max(0.0);
            current_hp = (current_hp - amount).max(0.0);

            last_time = h.end_time;

            if current_hp < lowest_hp {
                lowest_hp = current_hp;
            }

            if current_hp <= lowest_hp_ever {
                fail = true;
                test_drop *= 0.96;
                break;
            }

            let hp_reduction = test_drop * (h.end_time - h.start_time);
            let hp_overkill = (hp_reduction - current_hp).max(0.0);
            current_hp_uncapped = (current_hp_uncapped - hp_reduction).max(0.0);
            current_hp = (current_hp - hp_reduction).max(0.0);

            // lazer: OsuLegacyHealthProcessor.EnumerateNestedHitObjects: a spinner's bonus ticks are left out.
            visit_nested_maxes(h, classic_sliders, |_, result, class, bonus| {
                if bonus {
                    return;
                }
                let amount = legacy_health_increase(hp, hp_multiplier_normal, result, class);
                current_hp_uncapped += amount;
                current_hp = (current_hp + amount).clamp(0.0, 1.0);
            });

            // Note: Because HP is capped during the above increases, long sliders (with many ticks) or spinners
            // will appear to overkill at lower drain levels than they should.
            if hp_overkill > 0.0 && current_hp - hp_overkill <= lowest_hp_ever {
                fail = true;
                test_drop *= 0.96;
                break;
            }

            let (result, class) = top_max(h, classic_sliders);
            let amount = legacy_health_increase(hp, hp_multiplier_normal, result, class);
            current_hp_uncapped += amount;
            current_hp = (current_hp + amount).clamp(0.0, 1.0);
        }

        if top_level_object_count == 0 {
            return (test_drop, hp_multiplier_normal);
        }

        if !fail && current_hp < lowest_hp_end {
            fail = true;
            test_drop *= 0.94;
            hp_multiplier_normal *= 1.01;
        }

        let recovery = (current_hp_uncapped - 1.0) / f64::from(top_level_object_count.max(1));

        if !fail && recovery < hp_recovery_available {
            fail = true;
            test_drop *= 0.96;
            hp_multiplier_normal *= 1.01;
        }

        if !fail && hp_multiplier_normal.is_infinite() {
            // Drain computation algorithm diverged to infinity. PASSING with zero drop, resetting HP multiplier to 1.
            return (0.0, 1.0);
        }

        if !fail {
            return (test_drop, hp_multiplier_normal);
        }
    }
}

/// lazer: DrainingHealthProcessor.ComputeDrainRate. `increases` are `(time, amount)` in simulation order.
fn compute_drain_rate(map: &PlayableBeatmap, increases: &mut [(f64, f64)], drain_start_time: f64, target_minimum_health: f64) -> f64 {
    if increases.len() <= 1 {
        return 0.0;
    }

    // Each trial uses the same elapsed times. Replace the timestamps in place once, in simulation
    // order (not chronological order: nested objects on overlapping sliders can run past the next head).
    let mut last_time = drain_start_time;
    let mut current_break = 0;
    for (time, _) in &mut *increases {
        while current_break < map.breaks.len() && map.breaks[current_break].end_time <= *time {
            last_time = *time;
            current_break += 1;
        }
        let current_time = *time;
        *time = current_time - last_time;
        last_time = current_time;
    }

    // lazer's `int adjustment`; it overflows to a negative number after 31 doublings, which ends the loop.
    let mut adjustment: i32 = 1;
    let mut result = 1.0_f64;

    while adjustment > 0 {
        let mut current_health = 1.0_f64;
        let mut lowest_health = 1.0_f64;

        for &(elapsed, amount) in increases.iter() {
            current_health -= elapsed * result;
            lowest_health = lowest_health.min(current_health);
            current_health = (current_health + amount).min(1.0);

            // Common scenario for when the drain rate is definitely too harsh
            if lowest_health < 0.0 {
                break;
            }
        }

        // Stop if the resulting health is within a reasonable offset from the target
        if (lowest_health - target_minimum_health).abs() <= MINIMUM_HEALTH_ERROR {
            break;
        }

        // This effectively works like a binary search.
        adjustment = adjustment.wrapping_mul(2);
        let diff = lowest_health - target_minimum_health;
        let sign = if diff > 0.0 {
            1.0
        } else if diff < 0.0 {
            -1.0
        } else {
            0.0
        };
        result += 1.0 / f64::from(adjustment) * sign;
    }

    result
}

/// The health processor of one play.
#[derive(Clone, Debug)]
pub(crate) struct HealthState {
    setup: HealthSetup,
    value: f64,
    /// The Classic mod's `ClassicHealth`: lazer's `OsuLegacyHealthProcessor` instead of `OsuHealthProcessor`.
    legacy: bool,
    /// lazer: `LegacyDrainingHealthProcessor.HpMultiplierNormal` (1 for the default processor).
    hp_multiplier_normal: f64,
    /// lazer: `PeriodTracker.nearestIndex`.
    nearest: usize,
    combo_result: ComboResult,
    /// Judgements raised since the last reset.
    judged: usize,
    would_fail: Option<FailInfo>,
    enforce_fail: bool,
    conditions: FailConditions,
    /// lazer: `ModEasyWithExtraLives.Retries` as set at the start of the play (`ApplyToPlayer`), and what is left of it.
    start_lives: u32,
    lives: u32,
    /// lazer: `ModNoFail.PerformFail` (always false). `OsuRuleset.GetModsFor(DifficultyReduction)` lists Easy before
    /// No Fail, and `All(...)` short-circuits, so Easy's `PerformFail` runs first when both mods are on.
    no_fail: bool,
    /// lazer: `HasFailed` (only when a caller enforces failing).
    failed: bool,
}

impl HealthState {
    /// lazer: DrainingHealthProcessor.ApplyBeatmap (for `OsuHealthProcessor(drainStartTime: first object start)`).
    pub(crate) fn new(map: &PlayableBeatmap) -> HealthState {
        let hp = f64::from(map.difficulty.hp);
        let drain_start_time = map.objects.first().map_or(0.0, |o| o.start_time);
        let gameplay_end_time = map.objects.last().map_or(0.0, |o| o.end_time);

        let mut periods: Vec<(f64, f64)> = map
            .breaks
            .iter()
            .map(|b| {
                (
                    map.objects.iter().map(|o| o.end_time).rfind(|&e| e <= b.start_time).unwrap_or(f64::MIN),
                    map.objects.iter().map(|o| o.start_time).find(|&s| s >= b.end_time).unwrap_or(f64::MAX),
                )
            })
            .collect();
        // lazer: `OrderBy(period => period.Start)` is a stable sort.
        periods.sort_by(|a, b| a.0.total_cmp(&b.0));

        let drain_lenience = 0.0_f64;
        let mut target = difficulty_range(hp, MIN_HEALTH_TARGET, MID_HEALTH_TARGET, MAX_HEALTH_TARGET);
        // Add back a portion of the amount of HP to be drained, depending on the lenience requested.
        target += drain_lenience * (1.0 - target);
        target = target.clamp(0.0, 1.0);

        // lazer: JudgementProcessor.SimulateAutoplay, with the health increases `DrainingHealthProcessor.ApplyResultInternal`
        // keeps: every result but a bonus, at `GetEndTime() + TimeOffset` (the offset is 0 in the simulation). The simulation
        // runs with `HpMultiplierNormal` at 1.
        let classic_sliders = map.mods.classic.is_some_and(|c| c.no_slider_head_accuracy);
        let legacy = map.mods.classic.is_some_and(|c| c.classic_health);
        let increase_of = |result: HitResult, class: HealthClass| if legacy { legacy_health_increase(hp, 1.0, result, class) } else { osu_health_increase(hp, result, class) };
        let mut increases = Vec::with_capacity(map.objects.len());

        for o in &map.objects {
            visit_nested_maxes(o, classic_sliders, |time, result, class, _| {
                if !result.is_bonus() {
                    increases.push((time + 0.0, increase_of(result, class)));
                }
            });

            let (result, class) = top_max(o, classic_sliders);
            increases.push((o.end_time + 0.0, increase_of(result, class)));
        }

        // The regular drain search reuses the timestamp storage for elapsed times.
        let first_increase_time = increases.first().map_or(0.0, |i| i.0);
        let last_increase_time = increases.last().map_or(0.0, |i| i.0);
        let (drain_rate, hp_multiplier_normal) = if legacy {
            let (rate, multiplier) = compute_legacy_drain_rate(map, hp, drain_start_time, classic_sliders);
            (rate, multiplier)
        } else {
            (compute_drain_rate(map, &mut increases, drain_start_time, target), 1.0)
        };

        let mut increase_sum = 0.0;
        for &(_, a) in &increases {
            increase_sum += a;
        }

        let setup = HealthSetup {
            drain_start_time,
            drain_lenience,
            hp,
            target_minimum_health: target,
            drain_rate,
            gameplay_end_time,
            increase_count: increases.len(),
            increase_sum,
            first_increase_time,
            last_increase_time,
            breaks: map.breaks.iter().map(|b| (b.start_time, b.end_time)).collect(),
            no_drain_periods: periods,
            hp_multiplier_normal: legacy.then_some(hp_multiplier_normal),
        };

        // lazer: ModEasyWithExtraLives.Retries (`Mods::easy_retries`, default 2); only the Easy mod has them.
        let lives = if map.mods.easy { map.mods.easy_retries } else { 0 };

        HealthState { setup, value: 1.0, legacy, hp_multiplier_normal, nearest: 0, combo_result: ComboResult::Perfect, judged: 0, would_fail: None, enforce_fail: false, conditions: FailConditions::default(), start_lives: lives, lives, no_fail: map.mods.no_fail, failed: false }
    }

    pub(crate) fn setup(&self) -> &HealthSetup {
        &self.setup
    }

    pub(crate) fn value(&self) -> f64 {
        self.value
    }

    pub(crate) fn would_fail(&self) -> Option<FailInfo> {
        self.would_fail
    }

    pub(crate) fn is_failed(&self) -> bool {
        self.failed
    }

    pub(crate) fn set_enforce_fail(&mut self, on: bool) {
        self.enforce_fail = on;
    }

    pub(crate) fn set_conditions(&mut self, c: FailConditions) {
        self.conditions = c;
    }

    /// lazer: `HealthProcessor.TriggerFailure` called by a mod from outside the health rules (Accuracy Challenge), while the judgement
    /// that did it (the last one applied) is being processed. The first moment is kept like in [`HealthState::apply`].
    pub(crate) fn trigger_failure(&mut self, time: f64) {
        if self.failed {
            return;
        }

        if self.would_fail.is_none() {
            self.would_fail = Some(FailInfo { judgement: self.judged.saturating_sub(1), time });
        }

        if self.enforce_fail {
            self.failed = true;
        }
    }

    pub(crate) fn set_extra_lives(&mut self, lives: u32) {
        self.start_lives = lives;
        self.lives = lives;
    }

    pub(crate) fn extra_lives_left(&self) -> u32 {
        self.lives
    }

    /// A fresh play: full health, nothing judged, failure forgotten (the enforce setting stays).
    pub(crate) fn reset(&mut self) {
        self.value = 1.0;
        self.nearest = 0;
        self.combo_result = ComboResult::Perfect;
        self.judged = 0;
        self.would_fail = None;
        self.failed = false;
        self.lives = self.start_lives;
    }

    /// lazer: PeriodTracker.IsInAny (it remembers the period it looked at last).
    fn in_no_drain_period(&mut self, time: f64) -> bool {
        let periods = &self.setup.no_drain_periods;

        if periods.is_empty() {
            return false;
        }

        if time > periods[self.nearest].1 {
            while time > periods[self.nearest].1 && self.nearest < periods.len() - 1 {
                self.nearest += 1;
            }
        } else {
            while time < periods[self.nearest].0 && self.nearest > 0 {
                self.nearest -= 1;
            }
        }

        let (start, end) = periods[self.nearest];
        time >= start && time <= end
    }

    /// lazer: DrainingHealthProcessor.Update, for a pass at `current` after one at `previous`
    /// (`Time.Current - Time.Elapsed` is the previous pass's time).
    pub(crate) fn drain(&mut self, previous: f64, current: f64) {
        if !self.setup.no_drain_periods.is_empty() && self.in_no_drain_period(current) {
            return;
        }

        // When jumping in and out of gameplay time within a single frame, health should only be drained for the
        // period within the gameplay time. (`Math.Clamp`, as plain comparisons: `f64::clamp` and `max`/`min` cost
        // several ns here, which shows in the per-update benchmark.)
        let (start, end) = (self.setup.drain_start_time, self.setup.gameplay_end_time);
        let clamp_time = |x: f64| if x < start { start } else if x > end { end } else { x };
        let last_gameplay_time = clamp_time(previous);
        let current_gameplay_time = clamp_time(current);

        // Nothing to drain (before the first object, after the last, or no time passed): the health stays as it is.
        if current_gameplay_time == last_gameplay_time {
            return;
        }

        if self.setup.drain_lenience < 1.0 {
            let drained = self.value - self.setup.drain_rate * (current_gameplay_time - last_gameplay_time);
            self.value = drained.clamp(0.0, 1.0);
        }
    }

    /// lazer: OsuHealthProcessor.GetHealthIncreaseFor (not simulating): the combo bonus on the last result of a combo.
    fn increase_for(&mut self, result: HitResult, class: HealthClass, new_combo: bool, last_in_combo: bool) -> f64 {
        // lazer: LegacyDrainingHealthProcessor.GetHealthIncreaseFor(JudgementResult) is sealed: no combo bonus.
        if self.legacy {
            return legacy_health_increase(self.setup.hp, self.hp_multiplier_normal, result, class);
        }

        let base = osu_health_increase(self.setup.hp, result, class);

        if new_combo {
            self.combo_result = ComboResult::Perfect;
        }

        match result {
            HitResult::LargeTickMiss | HitResult::Ok => self.combo_result = self.combo_result.min(ComboResult::Good),
            HitResult::Meh | HitResult::Miss => self.combo_result = self.combo_result.min(ComboResult::None),
            _ => {}
        }

        // The slider tail has a special judgement that can't accurately be described above.
        if class == HealthClass::SliderTail && !result.is_hit() {
            self.combo_result = self.combo_result.min(ComboResult::Good);
        }

        if last_in_combo && result.is_hit() {
            return match self.combo_result {
                ComboResult::Perfect => base + 0.07,
                ComboResult::Good => base + 0.05,
                ComboResult::None => base + 0.03,
            };
        }

        base
    }

    /// lazer: HealthProcessor.ApplyResultInternal (+ DrainingHealthProcessor.CheckDefaultFailCondition).
    /// Returns `(health before, increase, health after)`.
    pub(crate) fn apply(&mut self, result: HitResult, max_result: HitResult, class: HealthClass, new_combo: bool, last_in_combo: bool, time: f64) -> (f64, f64, f64) {
        let before = self.value;
        let position = self.judged;
        self.judged += 1;

        if self.failed {
            return (before, 0.0, before);
        }

        let change = self.increase_for(result, class, new_combo, last_in_combo);
        self.value = (before + change).clamp(0.0, 1.0);

        // lazer: the default fail condition, except for bonus results and IgnoreHit.
        let meets = (!(max_result.is_bonus() || result == HitResult::IgnoreHit) && 0.0 > self.value - DOUBLE_EPSILON) || self.conditions.met_by_class(result, max_result, class == HealthClass::SliderTail);

        if meets && self.lives > 0 {
            // lazer: Player.CheckModsAllowFailure runs IApplicableFailOverride.PerformFail in mod order with All().
            // SelectedMods keeps OsuRuleset.GetModsFor(DifficultyReduction) order (Easy before No Fail);
            // LegacyScoreDecoder.ConvertFromLegacyMods yields Easy before No Fail too.
            // ModEasyWithExtraLives.PerformFail refills health to its maximum, spends a retry and returns false,
            // short-circuiting All() before ModNoFail.PerformFail (false) is called. `HasFailed` stays false and this
            // is no fail moment.
            self.lives -= 1;
            self.value = 1.0;
        } else if meets && self.no_fail {
            // lazer: once Easy has no retries left its PerformFail returns true, then ModNoFail.PerformFail returns
            // false, so Player.onFail returns false and the play still does not fail. The health fail condition was
            // met though, so record the moment like No Fail's golden files do; the play itself never fails.
            if self.would_fail.is_none() {
                self.would_fail = Some(FailInfo { judgement: position, time });
            }
        } else if meets {
            if self.would_fail.is_none() {
                self.would_fail = Some(FailInfo { judgement: position, time });
            }

            if self.enforce_fail {
                self.failed = true;
            }
        }

        (before, change, self.value)
    }
}

#[cfg(test)]
mod fail_condition_tests {
    use super::*;

    #[test]
    fn sudden_death_fails_on_a_combo_break_only() {
        let sd = FailConditions { sudden_death: true, perfect: false, ..FailConditions::default() };
        assert!(sd.met_by(HitResult::Miss, HitResult::Great));
        assert!(!sd.met_by(HitResult::Meh, HitResult::Great));
        assert!(!sd.met_by(HitResult::Ok, HitResult::Great));
        assert!(!sd.met_by(HitResult::Great, HitResult::Great));
        assert!(!sd.met_by(HitResult::SmallTickMiss, HitResult::SmallTickHit));
    }

    #[test]
    fn perfect_fails_on_anything_below_the_maximum() {
        let pf = FailConditions { sudden_death: false, perfect: true, ..FailConditions::default() };
        assert!(pf.met_by(HitResult::Ok, HitResult::Great));
        assert!(pf.met_by(HitResult::Miss, HitResult::Great));
        assert!(pf.met_by(HitResult::LargeTickMiss, HitResult::LargeTickHit));
        assert!(!pf.met_by(HitResult::Great, HitResult::Great));
        assert!(!pf.met_by(HitResult::LargeTickHit, HitResult::LargeTickHit));
    }

    #[test]
    fn no_mod_no_condition() {
        assert!(!FailConditions::default().met_by(HitResult::Miss, HitResult::Great));
    }
}
