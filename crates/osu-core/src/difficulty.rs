//! Difficulty settings, difficulty ranges and hit windows.
//!
//! lazer: osu.Game/Beatmaps/BeatmapDifficulty.cs, IBeatmapDifficultyInfo.cs (DifficultyRange),
//! osu.Game.Rulesets.Osu/Scoring/OsuHitWindows.cs, osu.Game/Rulesets/Scoring/HitWindows.cs and
//! osu.Game/Rulesets/Objects/Legacy/LegacyRulesetExtensions.cs (CalculateScaleFromCircleSize).

/// lazer: BeatmapDifficulty. `cs`, `ar`, `od` and `hp` are `float` in lazer, so `f32` here.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Difficulty {
    pub cs: f32,
    pub ar: f32,
    pub od: f32,
    pub hp: f32,
    pub slider_multiplier: f64,
    pub slider_tick_rate: f64,
}

impl Default for Difficulty {
    fn default() -> Self {
        Self {
            cs: 5.0,
            ar: 5.0,
            od: 5.0,
            hp: 5.0,
            slider_multiplier: 1.4,
            slider_tick_rate: 1.0,
        }
    }
}

/// lazer: DifficultyRange. Values reached at difficulty 0, 5 and 10.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct DifficultyRange {
    pub min: f64,
    pub mid: f64,
    pub max: f64,
}

impl DifficultyRange {
    pub const fn new(min: f64, mid: f64, max: f64) -> Self {
        Self { min, mid, max }
    }
}

/// Approach time (ms) at AR 0, 5 and 10. lazer: OsuHitObject.PREEMPT_RANGE.
pub const PREEMPT_RANGE: DifficultyRange = DifficultyRange::new(1800.0, 1200.0, 450.0);
/// lazer: OsuHitObject.PREEMPT_MIN.
pub const PREEMPT_MIN: f64 = 450.0;
/// RPM needed to clear a spinner at OD 0, 5 and 10. lazer: Spinner.CLEAR_RPM_RANGE.
pub const CLEAR_RPM_RANGE: DifficultyRange = DifficultyRange::new(90.0, 150.0, 225.0);
/// RPM needed for full score on a spinner at OD 0, 5 and 10. lazer: Spinner.COMPLETE_RPM_RANGE.
pub const COMPLETE_RPM_RANGE: DifficultyRange = DifficultyRange::new(250.0, 380.0, 430.0);

/// lazer: IBeatmapDifficultyInfo.DifficultyRange(difficulty): maps 0..=10 to -1..=1.
pub fn difficulty_unit(difficulty: f64) -> f64 {
    (difficulty - 5.0) / 5.0
}

/// lazer: IBeatmapDifficultyInfo.DifficultyRange(difficulty, min, mid, max).
pub fn difficulty_range(difficulty: f64, min: f64, mid: f64, max: f64) -> f64 {
    if difficulty > 5.0 {
        return mid + (max - mid) * difficulty_unit(difficulty);
    }
    if difficulty < 5.0 {
        return mid + (mid - min) * difficulty_unit(difficulty);
    }
    mid
}

/// lazer: IBeatmapDifficultyInfo.DifficultyRange(difficulty, range).
pub fn difficulty_range_of(difficulty: f64, range: DifficultyRange) -> f64 {
    difficulty_range(difficulty, range.min, range.mid, range.max)
}

/// lazer: IBeatmapDifficultyInfo.DifficultyRangeInt. Truncates toward zero like a C# `(int)` cast.
pub fn difficulty_range_int(difficulty: f64, range: DifficultyRange) -> i32 {
    difficulty_range_of(difficulty, range) as i32
}

/// lazer: IBeatmapDifficultyInfo.InverseDifficultyRange.
pub fn inverse_difficulty_range(value: f64, diff0: f64, diff5: f64, diff10: f64) -> f64 {
    if (value - diff5).signum_c() == (diff10 - diff5).signum_c() {
        (value - diff5) / (diff10 - diff5) * 5.0 + 5.0
    } else {
        (value - diff5) / (diff5 - diff0) * 5.0 + 5.0
    }
}

/// C# `Math.Sign` for doubles: -1, 0 or 1.
trait SignumC {
    fn signum_c(self) -> i32;
}

impl SignumC for f64 {
    fn signum_c(self) -> i32 {
        if self > 0.0 {
            1
        } else if self < 0.0 {
            -1
        } else {
            0
        }
    }
}

/// Circle radius in osu! pixels at scale 1. lazer: OsuHitObject.OBJECT_RADIUS.
pub const OBJECT_RADIUS: f32 = 64.0;

/// lazer: LegacyRulesetExtensions.CalculateScaleFromCircleSize.
pub fn calculate_scale_from_circle_size(circle_size: f32, apply_fudge: bool) -> f32 {
    // Builds of osu! up to 2013-05-04 had the gamefield rounded down, which changed the radius in widescreen.
    // The ratio below keeps old replays working; it is under one game pixel.
    const BROKEN_GAMEFIELD_ROUNDING_ALLOWANCE: f32 = 1.00041;
    let fudge = if apply_fudge { BROKEN_GAMEFIELD_ROUNDING_ALLOWANCE } else { 1.0 };
    // (float)(1.0f - 0.7f * DifficultyRange(cs)) / 2 * fudge, with the inner expression in double.
    let inner = (1.0f32 as f64 - (0.7f32 as f64) * difficulty_unit(circle_size as f64)) as f32;
    inner / 2.0 * fudge
}

/// Hit windows of an object, in milliseconds either side of the hit time. lazer: OsuHitWindows.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct HitWindows {
    pub great: f64,
    pub ok: f64,
    pub meh: f64,
    pub miss: f64,
}

impl HitWindows {
    /// lazer: OsuHitWindows.GREAT_WINDOW_RANGE.
    pub const GREAT_RANGE: DifficultyRange = DifficultyRange::new(80.0, 50.0, 20.0);
    /// lazer: OsuHitWindows.OK_WINDOW_RANGE.
    pub const OK_RANGE: DifficultyRange = DifficultyRange::new(140.0, 100.0, 60.0);
    /// lazer: OsuHitWindows.MEH_WINDOW_RANGE.
    pub const MEH_RANGE: DifficultyRange = DifficultyRange::new(200.0, 150.0, 100.0);
    /// The osu! ruleset has a fixed miss window. lazer: OsuHitWindows.MISS_WINDOW.
    pub const MISS_WINDOW: f64 = 400.0;

    /// lazer: OsuHitWindows.SetDifficulty. The floor and the half millisecond match stable.
    pub fn for_overall_difficulty(od: f64) -> Self {
        Self {
            great: difficulty_range_of(od, Self::GREAT_RANGE).floor() - 0.5,
            ok: difficulty_range_of(od, Self::OK_RANGE).floor() - 0.5,
            meh: difficulty_range_of(od, Self::MEH_RANGE).floor() - 0.5,
            miss: Self::MISS_WINDOW,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn range_is_piecewise_linear() {
        // AR 0 / 5 / 10 hit the three anchors.
        assert_eq!(difficulty_range_of(0.0, PREEMPT_RANGE), 1800.0);
        assert_eq!(difficulty_range_of(5.0, PREEMPT_RANGE), 1200.0);
        assert_eq!(difficulty_range_of(10.0, PREEMPT_RANGE), 450.0);
        // AR 9: 1200 + (450 - 1200) * (9 - 5) / 5 = 600.
        assert_eq!(difficulty_range_of(9.0, PREEMPT_RANGE), 600.0);
        // AR 2: 1200 + (1200 - 1800) * (2 - 5) / 5 = 1560.
        assert!((difficulty_range_of(2.0, PREEMPT_RANGE) - 1560.0).abs() < 1e-9);
        // Beyond 10 the upper line continues: AR 11 = 1200 + (-750) * 1.2 = 300.
        assert!((difficulty_range_of(11.0, PREEMPT_RANGE) - 300.0).abs() < 1e-9);
    }

    #[test]
    fn range_int_truncates() {
        // AR 4.5 -> 1200 + (1200 - 1800) * (-0.1) = 1260.
        assert_eq!(difficulty_range_int(4.5, PREEMPT_RANGE), 1260);
        // AR 9.3 as f32 is 9.30000019...: 1200 - 750 * 0.86000003... = 554.99997, which truncates to 554.
        assert_eq!(difficulty_range_int(9.3f32 as f64, PREEMPT_RANGE), 554);
    }

    #[test]
    fn inverse_range_round_trips() {
        for od in [0.0, 2.5, 5.0, 7.0, 10.0] {
            let v = difficulty_range(od, 80.0, 50.0, 20.0);
            let back = inverse_difficulty_range(v, 80.0, 50.0, 20.0);
            assert!((back - od).abs() < 1e-9, "od {od} -> {v} -> {back}");
        }
    }

    #[test]
    fn hit_windows_od8() {
        // OD 8: great = floor(50 + (20 - 50) * 0.6) - 0.5 = floor(32) - 0.5 = 31.5, ok 100 - 40*0.6 = 76 -> 75.5,
        // meh 150 - 50*0.6 = 120 -> 119.5.
        let w = HitWindows::for_overall_difficulty(8.0);
        assert_eq!(w.great, 31.5);
        assert_eq!(w.ok, 75.5);
        assert_eq!(w.meh, 119.5);
        assert_eq!(w.miss, 400.0);
    }

    #[test]
    fn hit_windows_od0_and_od10() {
        let w = HitWindows::for_overall_difficulty(0.0);
        assert_eq!((w.great, w.ok, w.meh), (79.5, 139.5, 199.5));
        let w = HitWindows::for_overall_difficulty(10.0);
        assert_eq!((w.great, w.ok, w.meh), (19.5, 59.5, 99.5));
    }

    #[test]
    fn hit_windows_floor_fractional_od() {
        // OD 5.5: great 50 - 30*0.1 = 47 -> 46.5; ok 100 - 4 = 96 -> 95.5; meh 150 - 5 = 145 -> 144.5.
        let w = HitWindows::for_overall_difficulty(5.5);
        assert_eq!((w.great, w.ok, w.meh), (46.5, 95.5, 144.5));
        // OD 7.3 (f32): great = 50 - 30 * 0.46 = 36.2 -> 35.5.
        let w = HitWindows::for_overall_difficulty(7.3f32 as f64);
        assert_eq!(w.great, 35.5);
    }

    #[test]
    fn circle_scale_at_cs5_and_cs4() {
        // CS 5 -> unit 0 -> (1 - 0) / 2 = 0.5, times the 1.00041 fudge.
        assert_eq!(calculate_scale_from_circle_size(5.0, true), 0.5f32 * 1.00041f32);
        assert_eq!(calculate_scale_from_circle_size(5.0, false), 0.5);
        // CS 4 -> unit -0.2 -> (1 + 0.14) / 2 = 0.57 (float rounding of 0.7f included) times the fudge.
        let s = calculate_scale_from_circle_size(4.0, true);
        assert!((s - 0.57 * 1.00041).abs() < 1e-6, "{s}");
    }
}
