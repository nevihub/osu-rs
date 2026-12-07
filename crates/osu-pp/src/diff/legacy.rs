//! The legacy score attributes of `OsuDifficultyAttributes` (`NestedScorePerObject`, `LegacyScoreBaseMultiplier`, `MaximumLegacyComboScore`):
//! what stable's score v1 would give for the map. They feed the legacy score miss estimate of a Classic score, never the star rating.
//!
//! lazer: osu.Game.Rulesets.Osu/Difficulty/OsuLegacyScoreSimulator.cs (Simulate, simulateHit: the combo score only; the accuracy and bonus
//! score it also counts are never read by `OsuDifficultyCalculator`)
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
}

impl LegacyPrefix {
    pub fn new(peppy_stars: i32) -> Self {
        Self { multiplier: f64::from(peppy_stars), objects: 0, big_ticks: 0, small_ticks: 0, spinner_score: 0.0, combo: 0, combo_score: 0 }
    }

    /// lazer: OsuLegacyScoreSimulator.simulateHit for a top-level object and its nested objects (slider heads, ticks, repeats and tails and
    /// spinner ticks add no combo score of their own: only the nested count moves the combo), and the nested score sums.
    pub fn add(&mut self, o: &HitObject) {
        self.objects += 1;

        // `scoreIncrease / 25 * scoreMultiplier` for a circle, slider or spinner (300): the integer division gives 12
        let per_combo = f64::from(300 / 25) * self.multiplier;
        let mut increase_combo = true;

        match &o.kind {
            HitObjectKind::Circle => {}
            HitObjectKind::Slider(s) => {
                // the nested objects each add one combo; the slider itself adds none
                self.combo = self.combo.wrapping_add(s.nested.len() as i32);
                increase_combo = false;
                // lazer: LegacyScoreUtils.CalculateNestedScorePerObject: 1 for the head, 1 for the tail, plus repeats
                self.big_ticks += 2 + i64::from(s.repeat_count);
                self.small_ticks += s.nested.iter().filter(|n| n.kind == osu_core::NestedKind::Tick).count() as i64;
            }
            HitObjectKind::Spinner(sp) => {
                // the simulator's ticks and bonus ticks add no combo
                self.spinner_score += spinner_score(sp.duration);
            }
        }

        // ComboScore += (int)(Math.Max(0, combo - 1) * (scoreIncrease / 25 * scoreMultiplier))
        self.combo_score = self.combo_score.wrapping_add((f64::from(0.max(self.combo.wrapping_sub(1))) * per_combo) as i32);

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
}
