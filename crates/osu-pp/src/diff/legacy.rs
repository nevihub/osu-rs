//! The legacy score attributes of `OsuDifficultyAttributes` (`NestedScorePerObject`, `LegacyScoreBaseMultiplier`, `MaximumLegacyComboScore`):
//! what stable's score v1 would give for the map. They feed the legacy score miss estimate of a Classic score, never the star rating.
//! The simulator also counts the accuracy and bonus scores and the max combo: `OsuDifficultyCalculator` never reads those, but the
//! conversion of a stable score to standardised scoring does (see the crate's `legacy_score` module).
//!
//! lazer: osu.Game.Rulesets.Osu/Difficulty/OsuLegacyScoreSimulator.cs (Simulate, simulateHit: the combo score, which the difficulty
//! calculator reads, and the accuracy and bonus scores, which only the conversion reads)
//! lazer: osu.Game.Rulesets.Osu/Difficulty/Utils/LegacyScoreUtils.cs (CalculateNestedScorePerObject, CalculateDifficultyPeppyStars)
//! lazer: osu.Game/Rulesets/Objects/Legacy/LegacyRulesetExtensions.cs (CalculateDifficultyPeppyStars)

use osu_core::{HitObject, HitObjectKind, PlayableBeatmap};

/// lazer: LegacyRulesetExtensions.CalculateDifficultyPeppyStars, for `LegacyScoreUtils.CalculateDifficultyPeppyStars(WorkingBeatmap.Beatmap)` and the
/// simulator's `scoreMultiplier`: the map as written in the file (`original_difficulty`, no mods), its object count and its drain length.
pub fn peppy_stars(beatmap: &PlayableBeatmap) -> i32 {
    let object_count = beatmap.objects.len() as i32;
    let mut drain_length = 0i32;

    if let (Some(first), Some(last)) = (beatmap.objects.first(), beatmap.objects.last()) {
        let break_length: i32 = beatmap.breaks.iter().map(|b| b.end_time.round_ties_even() as i32 - b.start_time.round_ties_even() as i32).sum();
        // C# integer division truncates toward zero, as Rust's does
        drain_length = (last.start_time.round_ties_even() as i32 - first.start_time.round_ties_even() as i32 - break_length) / 1000;
    }

    let d = &beatmap.original_difficulty;
    // float objectToDrainRatio = drainLength != 0 ? Math.Clamp((float)((double)objectCount / drainLength * 8), 0, 16) : 16;
    let object_to_drain_ratio: f32 = if drain_length != 0 { ((f64::from(object_count) / f64::from(drain_length) * 8.0) as f32).clamp(0.0, 16.0) } else { 16.0 };

    // (int)Math.Round(((double)DrainRate + OverallDifficulty + CircleSize + objectToDrainRatio) / 38 * 5)
    ((f64::from(d.hp) + f64::from(d.od) + f64::from(d.cs) + f64::from(object_to_drain_ratio)) / 38.0 * 5.0).round_ties_even() as i32
}

/// lazer: LegacyScoreUtils.calculateSpinnerScore
fn spinner_score(duration: f64) -> f64 {
    const SPIN_SCORE: i64 = 100;
    const BONUS_SPIN_SCORE: i64 = 1000;
    const MAXIMUM_ROTATIONS_PER_SECOND: f64 = 477.0 / 60.0;
    const MINIMUM_ROTATIONS_PER_SECOND: f64 = 3.0;

    let seconds_duration = duration / 1000.0;
    let total_half_spins_possible = (seconds_duration * MAXIMUM_ROTATIONS_PER_SECOND * 2.0) as i32;
    let half_spins_required_for_completion = (seconds_duration * MINIMUM_ROTATIONS_PER_SECOND) as i32;
    let half_spins_required_before_bonus = half_spins_required_for_completion + 3;

    let full_spins = total_half_spins_possible / 2;
    let mut score = SPIN_SCORE * i64::from(full_spins);

    let bonus_spins = (total_half_spins_possible - half_spins_required_before_bonus) / 2;
    // Reduce amount of bonus spins because we want to represent the more average case, rather than the best one.
    let bonus_spins = 0.max(bonus_spins - full_spins / 2);
    score += BONUS_SPIN_SCORE * i64::from(bonus_spins);

    score as f64
}

/// The bonus score a spinner contributes in the simulator, counted closed-form instead of tick by tick.
///
/// lazer: OsuLegacyScoreSimulator.simulateHit, `Spinner` case: synthesised `SpinnerTick`s (100 legacy, `SmallBonus` standardised) and
/// `SpinnerBonusTick`s (1100 legacy, `LargeBonus` standardised) for every half spin. The standardised values are lazers
/// `ScoreProcessor.GetBaseScoreForResult` (`SmallBonus` 10, `LargeBonus` 50). C#'s `int` casts saturate in modern .NET, as Rust's `as` does,
/// and its `int` additions wrap, as the `as i32` truncation of the exact i64 product does.
pub(crate) fn spinner_simulated_bonus(duration: f64) -> (i32, i32) {
    const MAXIMUM_ROTATIONS_PER_SECOND: f64 = 477.0 / 60.0;
    const MINIMUM_ROTATIONS_PER_SECOND: f64 = 3.0;

    let seconds_duration = duration / 1000.0;
    let total_half_spins_possible = (seconds_duration * MAXIMUM_ROTATIONS_PER_SECOND * 2.0) as i32;
    let half_spins_required_for_completion = (seconds_duration * MINIMUM_ROTATIONS_PER_SECOND) as i32;
    let half_spins_required_before_bonus = half_spins_required_for_completion.wrapping_add(3);

    if total_half_spins_possible < 0 {
        return (0, 0);
    }
    let total = i64::from(total_half_spins_possible);
    let required = i64::from(half_spins_required_before_bonus);

    // Bonus ticks: the half spins `i` in `0..=total` with `i > required` and `(i - required)` even.
    let lo = (required + 1).max(0);
    let first_bonus = lo + (required.rem_euclid(2) - lo.rem_euclid(2)).rem_euclid(2);
    let bonus_ticks: i64 = if first_bonus > total { 0 } else { (total - first_bonus) / 2 + 1 };

    // Small ticks: the even half spins `i` in `2..=total` that are not bonus ticks. Bonus ticks share `required`'s parity, so they
    // overlap the small ticks only when `required` is even (and then only from `i = 2` on: a bonus tick at `i = 0`, possible only for a
    // wrapped-negative `required`, is no small tick either way).
    let small_ticks: i64 = total / 2 - if required.rem_euclid(2) == 0 { bonus_ticks - i64::from(first_bonus == 0) } else { 0 };

    const LEGACY_SMALL_TICK: i64 = 100;
    const LEGACY_BONUS_TICK: i64 = 1100;
    const STANDARDISED_SMALL_TICK: i64 = 10;
    const STANDARDISED_BONUS_TICK: i64 = 50;
    (
        (LEGACY_BONUS_TICK * bonus_ticks + LEGACY_SMALL_TICK * small_ticks) as i32,
        (STANDARDISED_BONUS_TICK * bonus_ticks + STANDARDISED_SMALL_TICK * small_ticks) as i32,
    )
}

/// The legacy score attributes after the objects added so far (a prefix of the playable beatmap, as `CalculateTimed` builds them).
#[derive(Debug, Clone)]
pub struct LegacyPrefix {
    /// lazer: `scoreMultiplier` of the simulator (`CalculateDifficultyPeppyStars`).
    multiplier: f64,
    objects: usize,
    big_ticks: i64,
    small_ticks: i64,
    spinner_score: f64,
    combo: i32,
    combo_score: i32,
    /// lazer: `LegacyScoreAttributes.ComboScore` as the simulator's `long` (the `i32` above is what `OsuDifficultyCalculator` sums, as
    /// its `MaximumLegacyComboScore` does).
    combo_score_long: i64,
    /// lazer: `LegacyScoreAttributes.AccuracyScore`.
    accuracy_score: i32,
    /// lazer: the simulator's `legacyBonusScore`.
    legacy_bonus_score: i32,
    /// lazer: the simulator's `standardisedBonusScore`.
    standardised_bonus_score: i32,
}

impl LegacyPrefix {
    pub fn new(peppy_stars: i32) -> Self {
        Self {
            multiplier: f64::from(peppy_stars),
            objects: 0,
            big_ticks: 0,
            small_ticks: 0,
            spinner_score: 0.0,
            combo: 0,
            combo_score: 0,
            combo_score_long: 0,
            accuracy_score: 0,
            legacy_bonus_score: 0,
            standardised_bonus_score: 0,
        }
    }

    /// lazer: OsuLegacyScoreSimulator.simulateHit for a top-level object and its nested objects (slider heads, ticks, repeats and tails and
    /// spinner ticks add no combo score of their own: only the nested count moves the combo), and the nested score sums.
    pub fn add(&mut self, o: &HitObject) {
        self.objects += 1;

        // `scoreIncrease / 25 * scoreMultiplier` for a circle, slider or spinner (300): the integer division gives 12
        let per_combo = f64::from(300 / 25) * self.multiplier;
        let mut increase_combo = true;

        match &o.kind {
            HitObjectKind::Circle => {
                self.accuracy_score = self.accuracy_score.wrapping_add(300);
            }
            HitObjectKind::Slider(s) => {
                // the nested objects each add one combo; the slider itself adds none
                self.combo = self.combo.wrapping_add(s.nested.len() as i32);
                increase_combo = false;
                // lazer: LegacyScoreUtils.CalculateNestedScorePerObject: 1 for the head, 1 for the tail, plus repeats
                self.big_ticks += 2 + i64::from(s.repeat_count);
                let ticks = s.nested.iter().filter(|n| n.kind == osu_core::NestedKind::Tick).count() as i64;
                self.small_ticks += ticks;
                // the simulator: 30 per head/repeat/tail, 10 per tick, 300 for the slider itself
                self.accuracy_score = self.accuracy_score.wrapping_add(300 + (30 * (2 + i64::from(s.repeat_count)) + 10 * ticks) as i32);
            }
            HitObjectKind::Spinner(sp) => {
                // the simulator's ticks and bonus ticks add no combo
                self.spinner_score += spinner_score(sp.duration);
                self.accuracy_score = self.accuracy_score.wrapping_add(300);
                let (legacy_bonus, standardised_bonus) = spinner_simulated_bonus(sp.duration);
                self.legacy_bonus_score = self.legacy_bonus_score.wrapping_add(legacy_bonus);
                self.standardised_bonus_score = self.standardised_bonus_score.wrapping_add(standardised_bonus);
            }
        }

        // ComboScore += (int)(Math.Max(0, combo - 1) * (scoreIncrease / 25 * scoreMultiplier))
        let combo_term = (f64::from(0.max(self.combo.wrapping_sub(1))) * per_combo) as i32;
        self.combo_score = self.combo_score.wrapping_add(combo_term);
        self.combo_score_long = self.combo_score_long.wrapping_add(i64::from(combo_term));

        if increase_combo {
            self.combo = self.combo.wrapping_add(1);
        }
    }

    /// lazer: LegacyScoreUtils.CalculateNestedScorePerObject
    pub fn nested_score_per_object(&self) -> f64 {
        const BIG_TICK_SCORE: f64 = 30.0;
        const SMALL_TICK_SCORE: f64 = 10.0;
        let slider_score = self.big_ticks as f64 * BIG_TICK_SCORE + self.small_ticks as f64 * SMALL_TICK_SCORE;
        (slider_score + self.spinner_score) / self.objects as f64
    }

    /// lazer: `LegacyScoreBaseMultiplier`.
    pub fn base_multiplier(&self) -> f64 {
        self.multiplier
    }

    /// lazer: `MaximumLegacyComboScore` (`LegacyScoreAttributes.ComboScore`).
    pub fn maximum_combo_score(&self) -> f64 {
        f64::from(self.combo_score)
    }

    /// lazer: `LegacyScoreAttributes.ComboScore` (the simulator's `long` accumulation of the same per-hit terms).
    pub fn combo_score_long(&self) -> i64 {
        self.combo_score_long
    }

    /// lazer: `LegacyScoreAttributes.AccuracyScore`.
    pub fn accuracy_score(&self) -> i32 {
        self.accuracy_score
    }

    /// lazer: `LegacyScoreAttributes.BonusScore` (the simulator's `legacyBonusScore`).
    pub fn bonus_score(&self) -> i32 {
        self.legacy_bonus_score
    }

    /// lazer: the simulator's `standardisedBonusScore` (the numerator of `LegacyScoreAttributes.BonusScoreRatio`).
    pub fn standardised_bonus_score(&self) -> i32 {
        self.standardised_bonus_score
    }

    /// lazer: `LegacyScoreAttributes.MaxCombo` (the simulator's combo, which only ever rises: every object is hit).
    pub fn max_combo(&self) -> i32 {
        self.combo
    }
}

#[cfg(test)]
mod tests {
    use super::spinner_simulated_bonus;

    /// The simulator's own tick loop, transcribed (`SpinnerBonusTick` 1100 legacy / 50 standardised, `SpinnerTick` 100 / 10), against the
    /// closed form in [`super::spinner_simulated_bonus`] over plain, wrapped-negative and saturating durations.
    fn brute_force(duration: f64) -> (i32, i32) {
        let total_half_spins_possible = (duration / 1000.0 * (477.0 / 60.0) * 2.0) as i32;
        let half_spins_required_for_completion = (duration / 1000.0 * 3.0) as i32;
        let half_spins_required_before_bonus = half_spins_required_for_completion.wrapping_add(3);
        let (mut legacy, mut standardised) = (0i32, 0i32);
        for i in 0..=total_half_spins_possible {
            if i > half_spins_required_before_bonus && (i - half_spins_required_before_bonus) % 2 == 0 {
                legacy = legacy.wrapping_add(1100);
                standardised = standardised.wrapping_add(50);
            } else if i > 1 && i % 2 == 0 {
                legacy = legacy.wrapping_add(100);
                standardised = standardised.wrapping_add(10);
            }
        }
        (legacy, standardised)
    }

    #[test]
    fn spinner_bonus_closed_form_matches_the_simulators_loop() {
        for duration in [0.0, 1.0, 100.0, 999.0, 1000.0, 2500.0, 4000.0, 12_345.0, 60_000.0, -1000.0, -1.0] {
            assert_eq!(spinner_simulated_bonus(duration), brute_force(duration), "duration {duration}");
        }
        // a four-second spinner by hand: 63 half spins possible, bonus from half spin 17 every other (24 bonus ticks), the 31 even
        // half spins from 2 on are small ticks (the bonus ones are odd)
        assert_eq!(spinner_simulated_bonus(4000.0), (24 * 1100 + 31 * 100, 24 * 50 + 31 * 10));
    }
}
