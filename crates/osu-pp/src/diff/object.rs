//! `OsuDifficultyHitObject`: a hit object with the distances, times and angles the skills read.
//!
//! lazer: osu.Game.Rulesets.Osu/Difficulty/Preprocessing/OsuDifficultyHitObject.cs (ported, MIT)
//! lazer: osu.Game/Rulesets/Difficulty/Preprocessing/DifficultyHitObject.cs (ported, MIT)

use super::util::*;
use osu_core::{HitObject, HitObjectKind, NestedKind, SliderNested, Vec2, TAIL_LENIENCY};

/// lazer: OsuDifficultyHitObject.NORMALISED_RADIUS (int).
pub const NORMALISED_RADIUS: i32 = 50;
/// lazer: OsuDifficultyHitObject.NORMALISED_DIAMETER (int).
pub const NORMALISED_DIAMETER: i32 = NORMALISED_RADIUS * 2;
/// lazer: OsuDifficultyHitObject.MIN_DELTA_TIME (int).
pub const MIN_DELTA_TIME: i32 = 25;

/// lazer: `OsuDifficultyHitObject.maximum_slider_radius` (float: `NORMALISED_RADIUS * 2.4f`).
const MAXIMUM_SLIDER_RADIUS: f32 = NORMALISED_RADIUS as f32 * 2.4f32;
/// lazer: `OsuDifficultyHitObject.assumed_slider_radius` (float: `NORMALISED_RADIUS * 1.8f`).
const ASSUMED_SLIDER_RADIUS: f32 = NORMALISED_RADIUS as f32 * 1.8f32;

/// lazer: OsuHitObject.PREEMPT_MIN.
const PREEMPT_MIN: f64 = 450.0;
/// lazer: OsuModHidden.FADE_OUT_DURATION_MULTIPLIER.
const HIDDEN_FADE_OUT_DURATION_MULTIPLIER: f64 = 0.3;

/// All the difficulty hit objects of a map. `d[i]` wraps `map[i + 1]` and its last object is `map[i]`
/// (lazer's `CreateDifficultyHitObjects` starts at the second object).
pub struct Objects<'a> {
    pub map: &'a [HitObject],
    pub d: Vec<Dho>,
}

impl Objects<'_> {
    /// lazer: `DifficultyHitObject.BaseObject`.
    #[inline]
    pub fn base(&self, i: usize) -> &HitObject {
        &self.map[i + 1]
    }

    /// lazer: `DifficultyHitObject.Previous(skip)`.
    #[inline]
    pub fn prev(&self, i: usize, skip: usize) -> Option<usize> {
        i.checked_sub(skip + 1)
    }

    /// lazer: `DifficultyHitObject.Next(skip)`.
    #[inline]
    pub fn next(&self, i: usize, skip: usize) -> Option<usize> {
        let n = i + skip + 1;
        (n < self.d.len()).then_some(n)
    }

    /// lazer: `OsuDifficultyHitObject.OpacityAt`.
    pub fn opacity_at(&self, i: usize, time: f64, hidden: bool) -> f64 {
        let b = self.base(i);
        if time > b.start_time {
            // Consider a hitobject as being invisible when its start time is passed.
            return 0.0;
        }
        let fade_in_start_time = b.start_time - b.time_preempt;
        // Equal to `OsuHitObject.TimeFadeIn` minus any adjustments from the HD mod.
        let fade_in_duration = 400.0 * mmin(1.0, b.time_preempt / PREEMPT_MIN);
        if hidden {
            // Taken from OsuModHidden.
            let fade_out_start_time = b.start_time - b.time_preempt + b.time_fade_in;
            let fade_out_duration = b.time_preempt * HIDDEN_FADE_OUT_DURATION_MULTIPLIER;
            return mmin(
                ((time - fade_in_start_time) / fade_in_duration).clamp(0.0, 1.0),
                1.0 - ((time - fade_out_start_time) / fade_out_duration).clamp(0.0, 1.0),
            );
        }
        ((time - fade_in_start_time) / fade_in_duration).clamp(0.0, 1.0)
    }

    /// lazer: `OsuDifficultyHitObject.Preempt` (`TimePreempt / ClockRate`).
    #[inline]
    pub fn preempt(&self, i: usize) -> f64 {
        self.base(i).time_preempt / self.d[i].clock_rate
    }
}

/// One `OsuDifficultyHitObject` (the fields of `DifficultyHitObject` and of the osu! subclass).
#[derive(Clone, Debug, Default)]
pub struct Dho {
    // DifficultyHitObject
    pub delta_time: f64,
    pub start_time: f64,
    pub end_time: f64,
    pub clock_rate: f64,
    pub hit_window_great: f64,
    // OsuDifficultyHitObject
    pub adjusted_delta_time: f64,
    pub last_object_end_delta_time: f64,
    pub jump_distance: f64,
    pub lazy_jump_distance: f64,
    pub minimum_jump_distance: f64,
    pub minimum_jump_time: f64,
    pub travel_distance: f64,
    pub travel_time: f64,
    pub lazy_end_position: Option<Vec2>,
    pub lazy_travel_distance: f64,
    pub lazy_travel_time: f64,
    pub angle: Option<f64>,
    pub normalised_vector_angle: Option<f64>,
}

impl Dho {
    /// lazer: `OsuDifficultyHitObject.SmallCircleBonus` (needs the base object's radius).
    pub fn small_circle_bonus(radius: f64) -> f64 {
        mmax(1.0, 1.0 + (30.0 - radius) / 70.0)
    }

    /// lazer: `OsuDifficultyHitObject.OverallDifficulty`.
    pub fn overall_difficulty(&self) -> f64 {
        (79.5 - self.hit_window_great / 2.0) / 6.0
    }

    /// lazer: `OsuDifficultyHitObject.CalculateDoubleTapFeasibility`.
    pub fn double_tap_feasibility(&self, next: Option<&Dho>) -> f64 {
        let Some(next) = next else { return 0.0 };
        let curr_delta_time = mmax(1.0, self.delta_time);
        let next_delta_time = mmax(1.0, next.delta_time);
        let delta_difference = (next_delta_time - curr_delta_time).abs();
        let speed_ratio = curr_delta_time / mmax(curr_delta_time, delta_difference);
        let window_ratio = powi(mmin(1.0, curr_delta_time / self.hit_window_great), 5);
        // Can't doubletap if circles don't intersect
        let distance_factor = powi(reverse_lerp(self.lazy_jump_distance, NORMALISED_DIAMETER as f64, NORMALISED_RADIUS as f64), 2);
        1.0 - pow(speed_ratio, distance_factor * (1.0 - window_ratio))
    }
}

/// lazer: `HitWindow(HitResult.Great)` of `DifficultyHitObject`: `2 * window / clockRate`, 0 for an object without hit windows.
fn hit_window_great(b: &HitObject, clock_rate: f64) -> f64 {
    2.0 * b.hit_windows.map_or(0.0, |w| w.great) / clock_rate
}

/// The stacked position of a nested slider object (lazer: `StackedPosition` of a nested object: its stack height is the slider's).
#[inline]
fn nested_stacked(slider: &HitObject, n: &SliderNested) -> Vec2 {
    n.position + slider.stack_offset()
}

/// lazer: `OsuDifficultyHitObject` constructor. `prior` are the difficulty objects before this one.
pub fn build(map: &[HitObject], prior: &[Dho], clock_rate: f64) -> Dho {
    let index = prior.len();
    let base = &map[index + 1];
    let last = &map[index];
    let mut o = Dho {
        delta_time: (base.start_time - last.start_time) / clock_rate,
        start_time: base.start_time / clock_rate,
        end_time: base.end_time / clock_rate,
        clock_rate,
        hit_window_great: hit_window_great(base, clock_rate),
        ..Dho::default()
    };
    // Capped to 25ms to prevent difficulty calculation breaking from simultaneous objects.
    o.adjusted_delta_time = mmax(o.delta_time, MIN_DELTA_TIME as f64);
    o.last_object_end_delta_time = match prior.last() {
        Some(l) => mmax(o.start_time - l.end_time, MIN_DELTA_TIME as f64),
        None => o.adjusted_delta_time,
    };
    compute_slider_cursor_position(&mut o, base);
    set_distances(&mut o, map, prior, index, clock_rate);
    o
}

fn compute_slider_cursor_position(o: &mut Dho, base: &HitObject) {
    let HitObjectKind::Slider(slider) = &base.kind else { return };
    if o.lazy_end_position.is_some() {
        return;
    }

    // lazer: the commented-out "correct" version is intentionally not used by the difficulty calculator.
    let duration = slider.duration();
    let mut tracking_end_time = mmax(slider.start_time + duration + TAIL_LENIENCY, slider.start_time + duration / 2.0);

    // Nested objects in lazer's order; the last tick may move to the end.
    let mut nested: Vec<usize> = (0..slider.nested.len()).collect();
    let last_real_tick = slider.nested.iter().rposition(|n| n.kind == NestedKind::Tick);
    if let Some(t) = last_real_tick
        && slider.nested[t].start_time > tracking_end_time
    {
        tracking_end_time = slider.nested[t].start_time;
        // When the last tick falls after the tracking end time, the nested objects are re-sorted: the tick goes last.
        nested.retain(|&k| k != t);
        nested.push(t);
    }

    o.lazy_travel_time = tracking_end_time - slider.start_time;

    let mut end_time_min = o.lazy_travel_time / slider.span_duration;
    if end_time_min % 2.0 >= 1.0 {
        end_time_min = 1.0 - end_time_min % 1.0;
    } else {
        end_time_min %= 1.0;
    }

    let stacked = base.stacked_position();
    // temporary lazy end position until a real result can be derived
    let mut lazy_end = stacked + slider.path.position_at(end_time_min);

    let mut curr_cursor_position = stacked;
    // lazySliderDistance is coded to be sensitive to scaling, this makes the maths easier with the thresholds being used.
    let scaling_factor = NORMALISED_RADIUS as f64 / base.radius();

    for i in 1..nested.len() {
        let n = &slider.nested[nested[i]];
        let mut curr_movement = nested_stacked(base, n) - curr_cursor_position;
        let mut curr_movement_length = scaling_factor * curr_movement.length() as f64;

        // Amount of movement required so that the cursor position needs to be updated.
        let mut required_movement = ASSUMED_SLIDER_RADIUS as f64;

        if i == nested.len() - 1 {
            // The end of a slider has special aim rules due to the relaxed time constraint on position.
            let lazy_movement = lazy_end - curr_cursor_position;
            if lazy_movement.length() < curr_movement.length() {
                curr_movement = lazy_movement;
            }
            curr_movement_length = scaling_factor * curr_movement.length() as f64;
        } else if n.kind == NestedKind::Repeat {
            // For a slider repeat, assume a tighter movement threshold to better assess repeat sliders.
            required_movement = NORMALISED_RADIUS as f64;
        }

        if curr_movement_length > required_movement {
            // this finds the positional delta from the required radius and the current position, and updates the currCursorPosition accordingly, as well as rewarding distance.
            curr_cursor_position += curr_movement * ((curr_movement_length - required_movement) / curr_movement_length) as f32;
            curr_movement_length *= (curr_movement_length - required_movement) / curr_movement_length;
            o.lazy_travel_distance += curr_movement_length;
        }

        if i == nested.len() - 1 {
            lazy_end = curr_cursor_position;
        }
    }
    o.lazy_end_position = Some(lazy_end);
}

fn calculate_angle(current: Vec2, last: Vec2, last_last: Vec2) -> f64 {
    let v1 = last_last - last;
    let v2 = current - last;
    let dot = Vec2::dot(v1, v2);
    let det = v1.x * v2.y - v1.y * v2.x;
    (det as f64).atan2(dot as f64).abs()
}

fn end_cursor_position(map: &[HitObject], d: &Dho, base_index: usize) -> Vec2 {
    d.lazy_end_position.unwrap_or_else(|| map[base_index].stacked_position())
}

fn set_distances(o: &mut Dho, map: &[HitObject], prior: &[Dho], index: usize, clock_rate: f64) {
    let base = &map[index + 1];
    let last = &map[index];

    if let HitObjectKind::Slider(s) = &base.kind {
        // Bonus for repeat sliders until a better per nested object strain system can be achieved.
        o.travel_distance = o.lazy_travel_distance * mmax(1.0, pow(s.repeat_count as f64, 0.3));
        o.travel_time = mmax(o.lazy_travel_time / clock_rate, MIN_DELTA_TIME as f64);
    }

    o.minimum_jump_time = o.adjusted_delta_time;

    // We don't need to calculate either angle or distance when one of the last->curr objects is a spinner
    if base.is_spinner() || last.is_spinner() {
        return;
    }

    // We will scale distances by this factor, so we can assume a uniform CircleSize among beatmaps.
    let scaling_factor: f32 = NORMALISED_RADIUS as f32 / base.radius() as f32;

    // `Previous()` and `Previous(1)` as indices into `prior` / `map`
    let last_d = prior.last();
    let last_last_d = if index >= 2 { Some(&prior[index - 2]) } else { None };

    // difficulty object `k` wraps map[k + 1]
    let mut last_cursor_position = match last_d {
        Some(l) => end_cursor_position(map, l, index),
        None => last.stacked_position(),
    };

    o.jump_distance = ((last.stacked_position() - base.stacked_position()).length() * scaling_factor) as f64;
    o.lazy_jump_distance = ((base.stacked_position() - last_cursor_position).length() * scaling_factor) as f64;
    o.minimum_jump_distance = o.lazy_jump_distance;

    if let (HitObjectKind::Slider(last_slider), Some(l)) = (&last.kind, last_d) {
        let last_travel_time = mmax(l.lazy_travel_time / clock_rate, MIN_DELTA_TIME as f64);
        o.minimum_jump_time = mmax(o.adjusted_delta_time - last_travel_time, MIN_DELTA_TIME as f64);

        // The player is assumed to jump the minimum of the lazy jump distance and the distance from the slider's tail.
        let tail = last_slider.nested.iter().rev().find(|n| n.kind == NestedKind::Tail).expect("a slider has a tail circle");
        let tail_jump_distance: f32 = (nested_stacked(last, tail) - base.stacked_position()).length() * scaling_factor;
        o.minimum_jump_distance = mmax(
            0.0,
            mmin(o.lazy_jump_distance - (MAXIMUM_SLIDER_RADIUS - ASSUMED_SLIDER_RADIUS) as f64, (tail_jump_distance - MAXIMUM_SLIDER_RADIUS) as f64),
        );
    }

    if let Some(ll) = last_last_d
        && !map[index - 1].is_spinner()
    {
        let l = last_d.expect("last exists when last-last does");
        // `lastDifficultyObject.BaseObject is Slider prevSlider && lastDifficultyObject.TravelDistance > 0`
        if last.as_slider().is_some() && l.travel_distance > 0.0 {
            last_cursor_position = last.stacked_position(); // prevSlider.HeadCircle.StackedPosition
        }

        let last_last_cursor_position = end_cursor_position(map, ll, index - 1);

        let angle = calculate_angle(base.stacked_position(), last_cursor_position, last_last_cursor_position);
        let slider_angle = calculate_slider_angle(map, base, l, index, last_last_cursor_position);

        let v = base.stacked_position() - last_cursor_position;
        o.normalised_vector_angle = Some((v.y.abs() as f64).atan2(v.x.abs() as f64));

        o.angle = Some(mmin(angle, slider_angle));
    }
}

fn calculate_slider_angle(map: &[HitObject], base: &HitObject, last_d: &Dho, index: usize, mut last_last_cursor_position: Vec2) -> f64 {
    let last_cursor_position = end_cursor_position(map, last_d, index);
    let last = &map[index];

    if let HitObjectKind::Slider(prev_slider) = &last.kind
        && last_d.travel_distance > 0.0
    {
        // `prevSlider.NestedHitObjects[^2]`
        let second_last = &prev_slider.nested[prev_slider.nested.len() - 2];
        last_last_cursor_position = nested_stacked(last, second_last);
    }

    calculate_angle(base.stacked_position(), last_cursor_position, last_last_cursor_position)
}
