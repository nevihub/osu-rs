//! osu!standard performance points as lazer's `OsuPerformanceCalculator` computes them (difficulty version 20260706).
//!
//! lazer: osu.Game.Rulesets.Osu/Difficulty/OsuPerformanceCalculator.cs (CreatePerformanceAttributes and its helpers)
//!
//! shortcut: the legacy score miss estimate (`OsuLegacyScoreMissCalculator`, used only for Classic scores with a legacy total score) is not
//! ported; the combo-based estimate is used, so a classic score from stable can differ. Blinds is not representable here. Upgrade when
//! either matters.

use super::util::*;
use super::{flashlight_difficulty_to_performance, sum_cognition_difficulty, PERFORMANCE_BASE_MULTIPLIER, PERFORMANCE_NORM_EXPONENT};
use super::{DiffAttributes, DiffMods};
use osu_core::{difficulty_range, inverse_difficulty_range, HitWindows, PlayableBeatmap, PREEMPT_RANGE};

/// What the calculator reads of a score (lazer: `ScoreInfo` and its mods).
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct PerfScore {
    pub accuracy: f64,
    pub max_combo: i32,
    pub great: i32,
    pub ok: i32,
    pub meh: i32,
    pub miss: i32,
    pub slider_tail_hit: i32,
    pub large_tick_miss: i32,
    pub no_fail: bool,
    pub spun_out: bool,
    pub relax: bool,
    pub autopilot: bool,
    pub traceable: bool,
    /// Classic with "no slider head accuracy".
    pub classic_slider_accuracy: bool,
    pub score_v2: bool,
}

/// lazer: OsuPerformanceAttributes.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct PerfAttributes {
    pub aim: f64,
    pub speed: f64,
    pub accuracy: f64,
    pub flashlight: f64,
    pub reading: f64,
    pub effective_miss_count: f64,
    pub combo_based_estimated_miss_count: f64,
    pub aim_estimated_slider_breaks: f64,
    pub speed_estimated_slider_breaks: f64,
    pub speed_deviation: Option<f64>,
    pub total: f64,
}

struct Calc<'a> {
    s: &'a PerfScore,
    a: &'a DiffAttributes,
    accuracy: f64,
    score_max_combo: i32,
    slider_ends_dropped: i32,
    effective_miss: f64,
    great_window: f64,
    ok_window: f64,
    meh_window: f64,
    od: f64,
    ar: f64,
    speed_deviation: Option<f64>,
    aim_breaks: f64,
    speed_breaks: f64,
}

impl Calc<'_> {
    fn total_hits(&self) -> i32 {
        self.s.great + self.s.ok + self.s.meh + self.s.miss
    }
    fn total_successful(&self) -> i32 {
        self.s.great + self.s.ok + self.s.meh
    }
    fn total_imperfect(&self) -> i32 {
        self.s.ok + self.s.meh + self.s.miss
    }
}

/// lazer: OsuPerformanceCalculator.calculateRateAdjustedApproachRate
fn rate_adjusted_ar(ar: f64, clock_rate: f64) -> f64 {
    let preempt = difficulty_range(ar, PREEMPT_RANGE.min, PREEMPT_RANGE.mid, PREEMPT_RANGE.max) / clock_rate;
    inverse_difficulty_range(preempt, PREEMPT_RANGE.min, PREEMPT_RANGE.mid, PREEMPT_RANGE.max)
}

/// lazer: OsuPerformanceCalculator.CreatePerformanceAttributes. `beatmap` is built for the score's mods, `mods` are the difficulty mods.
pub fn calculate(beatmap: &PlayableBeatmap, mods: &DiffMods, attributes: &DiffAttributes, score: &PerfScore) -> PerfAttributes {
    let clock_rate = mods.clock_rate;
    let hw = HitWindows::for_overall_difficulty(f64::from(beatmap.difficulty.od));
    let great_window = hw.great / clock_rate;
    let mut c = Calc {
        s: score,
        a: attributes,
        accuracy: score.accuracy.clamp(0.0, 1.0),
        score_max_combo: score.max_combo.clamp(0, attributes.max_combo as i32),
        slider_ends_dropped: attributes.slider_count as i32 - score.slider_tail_hit,
        effective_miss: f64::from(score.miss),
        great_window,
        ok_window: hw.ok / clock_rate,
        meh_window: hw.meh / clock_rate,
        od: (79.5 - great_window) / 6.0,
        ar: rate_adjusted_ar(f64::from(beatmap.difficulty.ar), clock_rate),
        speed_deviation: None,
        aim_breaks: 0.0,
        speed_breaks: 0.0,
    };

    let combo_based = c.combo_based_estimated_miss_count();
    c.effective_miss = combo_based;
    c.effective_miss = mmax(f64::from(score.miss), c.effective_miss);
    c.effective_miss = mmin(f64::from(c.total_hits()), c.effective_miss);
    c.effective_miss = mmax(0.0, c.effective_miss);

    if c.effective_miss > 0.0 {
        c.aim_breaks = c.estimated_slider_breaks(attributes.aim_top_weighted_slider_factor);
        c.speed_breaks = c.estimated_slider_breaks(attributes.speed_top_weighted_slider_factor);
    }

    let mut multiplier = PERFORMANCE_BASE_MULTIPLIER;
    if score.no_fail {
        multiplier *= mmax(0.90, 1.0 - 0.02 * c.effective_miss);
    }
    if score.spun_out && c.total_hits() > 0 {
        multiplier *= 1.0 - pow(f64::from(attributes.spinner_count) / f64::from(c.total_hits()), 0.85);
    }
    if score.relax {
        let ok_mult = 0.75 * mmax(0.0, if c.od > 0.0 { 1.0 - c.od / 13.33 } else { 1.0 });
        let meh_mult = mmax(0.0, if c.od > 0.0 { 1.0 - pow(c.od / 13.33, 5.0) } else { 1.0 });
        c.effective_miss = mmin(c.effective_miss + f64::from(score.ok) * ok_mult + f64::from(score.meh) * meh_mult, f64::from(c.total_hits()));
    }

    c.speed_deviation = c.calculate_speed_deviation();

    let aim = c.aim_value();
    let speed = c.speed_value();
    let accuracy = c.accuracy_value();
    let reading = c.reading_value();
    let flashlight = c.flashlight_value(mods);
    let cognition = sum_cognition_difficulty(reading, flashlight);
    let total = norm(PERFORMANCE_NORM_EXPONENT, &[aim, speed, accuracy, cognition]) * multiplier;

    PerfAttributes {
        aim,
        speed,
        accuracy,
        flashlight,
        reading,
        effective_miss_count: c.effective_miss,
        combo_based_estimated_miss_count: combo_based,
        aim_estimated_slider_breaks: c.aim_breaks,
        speed_estimated_slider_breaks: c.speed_breaks,
        speed_deviation: c.speed_deviation,
        total,
    }
}

impl Calc<'_> {
    fn aim_value(&self) -> f64 {
        if self.s.autopilot {
            return 0.0;
        }
        let a = self.a;
        let mut aim_difficulty = a.aim_difficulty;
        if a.slider_count > 0 && a.aim_difficult_slider_count > 0.0 {
            let improperly = if self.s.classic_slider_accuracy {
                let max_dropped = self.total_imperfect();
                f64::from(max_dropped.min(a.max_combo as i32 - self.score_max_combo)).clamp(0.0, a.aim_difficult_slider_count)
            } else {
                f64::from(self.slider_ends_dropped + self.s.large_tick_miss).clamp(0.0, a.aim_difficult_slider_count)
            };
            let nerf = (1.0 - a.slider_factor) * pow(1.0 - improperly / a.aim_difficult_slider_count, 3.0) + a.slider_factor;
            aim_difficulty *= nerf;
        }
        let mut aim = difficulty_to_performance(aim_difficulty);
        let th = f64::from(self.total_hits());
        let length_bonus = 0.95 + 0.35 * mmin(1.0, th / 2000.0) + if th > 2000.0 { (th / 2000.0).log10() * 0.5 } else { 0.0 };
        aim *= length_bonus;
        if self.effective_miss > 0.0 {
            let relevant = mmin(self.effective_miss + self.aim_breaks, f64::from(self.total_imperfect() + self.s.large_tick_miss));
            aim *= miss_penalty(relevant, a.aim_difficult_strain_count);
        }
        if self.s.traceable {
            aim *= 1.0 + self.traceable_bonus(a.slider_factor);
        }
        aim * self.accuracy
    }

    fn speed_value(&self) -> f64 {
        let Some(dev) = self.speed_deviation else { return 0.0 };
        if self.s.relax {
            return 0.0;
        }
        let a = self.a;
        let mut speed = difficulty_to_performance(a.speed_difficulty);
        if self.effective_miss > 0.0 {
            let relevant = mmin(self.effective_miss + self.speed_breaks, f64::from(self.total_imperfect() + self.s.large_tick_miss));
            speed *= miss_penalty(relevant, a.speed_difficult_strain_count);
        }
        speed *= self.speed_high_deviation_nerf();
        let effective_hit_window = 20.0 * pow(4.0 / a.speed_difficulty, 0.35);
        let effective_accuracy = erf(effective_hit_window / dev);
        speed * pow(effective_accuracy, 2.0)
    }

    fn accuracy_value(&self) -> f64 {
        if self.s.relax {
            return 0.0;
        }
        let a = self.a;
        let th = self.total_hits();
        let mut with_accuracy = a.hit_circle_count as i32;
        if !self.s.classic_slider_accuracy || self.s.score_v2 {
            with_accuracy += a.slider_count as i32;
        }
        let mut better = if with_accuracy > 0 {
            f64::from((self.s.great - (th - with_accuracy).max(0)) * 6 + self.s.ok * 2 + self.s.meh) / f64::from(with_accuracy * 6)
        } else {
            0.0
        };
        if better < 0.0 {
            better = 0.0;
        }
        let mut v = pow(1.52163, self.od) * pow(better, 24.0) * 2.83;
        v *= if with_accuracy < 1000 { pow(f64::from(with_accuracy) / 1000.0, 0.3) } else { pow(f64::from(with_accuracy) / 1000.0, 0.1) };
        if self.s.traceable {
            v *= 1.0 + 0.08 * reverse_lerp(self.ar, 11.5, 10.0);
        }
        v
    }

    fn flashlight_value(&self, mods: &DiffMods) -> f64 {
        if !mods.flashlight {
            return 0.0;
        }
        let mut v = flashlight_difficulty_to_performance(self.a.flashlight_difficulty.unwrap_or(0.0));
        if self.effective_miss > 0.0 {
            v *= 0.97 * pow(1.0 - pow(self.effective_miss / f64::from(self.total_hits()), 0.775), pow(self.effective_miss, 0.875));
        }
        v *= self.combo_scaling_factor();
        v * (0.5 + self.accuracy / 2.0)
    }

    fn reading_value(&self) -> f64 {
        let mut v = difficulty_to_performance(self.a.reading_difficulty);
        if self.effective_miss > 0.0 {
            v *= miss_penalty(self.effective_miss + self.aim_breaks, self.a.reading_difficult_note_count);
        }
        v * pow(self.accuracy, 3.0)
    }

    fn combo_based_estimated_miss_count(&self) -> f64 {
        let a = self.a;
        if a.slider_count == 0 {
            return f64::from(self.s.miss);
        }
        let mut miss = f64::from(self.s.miss);
        if self.s.classic_slider_accuracy {
            let likely = 0.04 + 0.06 * pow(mmin(a.aim_top_weighted_slider_factor, 1.0), 2.0);
            let threshold = f64::from(a.max_combo) - mmin(4.0 + likely * f64::from(a.slider_count), f64::from(a.slider_count));
            if f64::from(self.score_max_combo) < threshold {
                miss = threshold / mmax(1.0, f64::from(self.score_max_combo));
            }
            miss = mmin(miss, f64::from(self.total_imperfect()));
            let max_breaks = (a.slider_count as i32).min((a.max_combo as i32 - self.score_max_combo) / 2);
            let breaks = miss - f64::from(self.s.miss);
            if breaks > f64::from(max_breaks) {
                miss = f64::from(self.s.miss) + f64::from(max_breaks);
            }
        } else {
            let threshold = f64::from(a.max_combo as i32 - self.slider_ends_dropped);
            if f64::from(self.score_max_combo) < threshold {
                miss = threshold / mmax(1.0, f64::from(self.score_max_combo));
            }
            miss = mmin(miss, f64::from(self.s.large_tick_miss + self.s.miss));
        }
        miss
    }

    fn estimated_slider_breaks(&self, top_weighted_slider_factor: f64) -> f64 {
        let non_miss = self.s.ok + self.s.meh;
        if !self.s.classic_slider_accuracy || non_miss == 0 {
            return 0.0;
        }
        let missed_combo_percent = 1.0 - f64::from(self.score_max_combo) / f64::from(self.a.max_combo);
        let mut breaks = mmin(f64::from(non_miss), self.effective_miss * top_weighted_slider_factor);
        let adjustment = (f64::from(non_miss) - breaks + 4.5) / f64::from(non_miss + 4);
        breaks *= smoothstep(self.effective_miss, 1.0, 2.0);
        breaks * adjustment * logistic(missed_combo_percent, 0.33, 15.0, 1.0)
    }

    fn calculate_speed_deviation(&self) -> Option<f64> {
        if self.total_successful() == 0 {
            return None;
        }
        let th = f64::from(self.total_hits());
        let note_count = self.a.speed_note_count + (th - self.a.speed_note_count) * 0.1;
        let miss = mmin(f64::from(self.s.miss), note_count);
        let meh = mmin(f64::from(self.s.meh), note_count - miss);
        let ok = mmin(f64::from(self.s.ok), note_count - miss - meh);
        let great = mmax(0.0, note_count - miss - meh - ok);
        self.calculate_deviation(great, ok, meh)
    }

    fn calculate_deviation(&self, great: f64, ok: f64, meh: f64) -> Option<f64> {
        if great + ok + meh <= 0.0 {
            return None;
        }
        let n = mmax(1.0, great + ok);
        let p = great / n;
        const Z: f64 = 2.326_347_874_04;
        let p_lower = mmin(p, (n * p + Z * Z / 2.0) / (n + Z * Z) - Z / (n + Z * Z) * (n * p * (1.0 - p) + Z * Z / 4.0).sqrt());
        let mut deviation;
        if p_lower > 0.01 {
            deviation = self.great_window / (SQRT2 * erf_inv(p_lower));
            let tail = (2.0 / std::f64::consts::PI).sqrt() * self.ok_window * (-0.5 * pow(self.ok_window / deviation, 2.0)).exp()
                / (deviation * erf(self.ok_window / (SQRT2 * deviation)));
            deviation *= (1.0 - tail).sqrt();
        } else {
            deviation = self.ok_window / 3.0f64.sqrt();
        }
        let meh_variance = (self.meh_window * self.meh_window + self.ok_window * self.meh_window + self.ok_window * self.ok_window) / 3.0;
        Some((((great + ok) * pow(deviation, 2.0) + meh * meh_variance) / (great + ok + meh)).sqrt())
    }

    fn speed_high_deviation_nerf(&self) -> f64 {
        let Some(dev) = self.speed_deviation else { return 0.0 };
        let speed_value = difficulty_to_performance(self.a.speed_difficulty);
        let cutoff = 100.0 + 220.0 * pow(22.0 / dev, 6.5);
        if speed_value <= cutoff {
            return 1.0;
        }
        const SCALE: f64 = 50.0;
        let mut adjusted = SCALE * (((speed_value - cutoff) / SCALE + 1.0).ln() + cutoff / SCALE);
        let l = 1.0 - reverse_lerp(dev, 22.0, 27.0);
        adjusted = lerp_net(adjusted, speed_value, l);
        adjusted / speed_value
    }

    fn traceable_bonus(&self, slider_factor: f64) -> f64 {
        let high = 0.5 + pow(slider_factor, 6.0) / 2.0;
        let low = pow(slider_factor, 6.0);
        let mut bonus = 0.0275;
        bonus += 0.025 * (12.0 - mmax(self.ar, 7.0)) * high;
        if self.ar < 7.0 {
            bonus += 0.025 * (7.0 - mmax(self.ar, 0.0)) * low;
        }
        if self.ar < 0.0 {
            bonus += 0.025 * (1.0 - pow(1.5, self.ar)) * low;
        }
        bonus
    }

    fn combo_scaling_factor(&self) -> f64 {
        if self.a.max_combo == 0 {
            1.0
        } else {
            mmin(pow(f64::from(self.score_max_combo), 0.8) / pow(f64::from(self.a.max_combo), 0.8), 1.0)
        }
    }
}

/// lazer: OsuPerformanceCalculator.DifficultyToPerformance
pub fn difficulty_to_performance(difficulty: f64) -> f64 {
    4.0 * pow(difficulty, 3.0)
}

/// lazer: OsuPerformanceCalculator.calculateMissPenalty
fn miss_penalty(miss_count: f64, difficult_strain_count: f64) -> f64 {
    0.93 / (miss_count / (4.0 * mmax(1.0, difficult_strain_count).ln()) + 1.0)
}
