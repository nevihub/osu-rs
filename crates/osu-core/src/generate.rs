//! The mods that move or make hit objects: Mirror, Random and Target Practice.
//!
//! lazer: osu.Game.Rulesets.Osu/Mods/OsuModMirror.cs, OsuModRandom.cs, OsuModTargetPractice.cs and
//! osu.Game.Rulesets.Osu/Utils/OsuHitObjectGenerationUtils.cs (+ `.Reposition.cs`).
//!
//! Float types follow lazer: positions, angles and offsets are `f32` (`float`), times are `f64`.

use crate::beatmap::{HitObject, HitObjectKind, Slider, PLAYFIELD_SIZE};
use crate::difficulty::Difficulty;
use crate::dotnet_random::DotNetRandom;
use crate::legacy::BreakPeriod;
use crate::path::PathControlPoint;
use crate::samples::{HitSample, SampleName};
use crate::timing::ControlPoints;
use crate::vec2::Vec2;
use std::f32::consts::PI;

// On Windows, .NET's `MathF.Sin`/`Cos`/`Atan2` forward to UCRT `sinf`/`cosf`/`atan2f`, the same OS calls
// Rust makes, so the Random/Target Practice goldens match to the last bit. Off Windows no open libm returns
// UCRT's bits (it is 1 ulp from correctly rounded for some inputs, e.g. `sinf(0x3f462872)` is `0x3f32f450`
// on UCRT), which moved RD/TP positions by ~1e-3 px and stars by ~2e-6. `ucrt_trig` therefore reproduces
// UCRT's answers in pure Rust off Windows; its own tests check the recorded UCRT vectors bit for bit.
// On Windows the module is used only by those tests.
#[allow(dead_code)]
#[path = "ucrt_trig.rs"]
mod ucrt_trig;

#[cfg(windows)]
fn sin_f(x: f32) -> f32 { x.sin() }
#[cfg(not(windows))]
fn sin_f(x: f32) -> f32 { ucrt_trig::sinf(x) }
#[cfg(windows)]
fn cos_f(x: f32) -> f32 { x.cos() }
#[cfg(not(windows))]
fn cos_f(x: f32) -> f32 { ucrt_trig::cosf(x) }
#[cfg(windows)]
fn atan2_f(y: f32, x: f32) -> f32 { y.atan2(x) }
#[cfg(not(windows))]
fn atan2_f(y: f32, x: f32) -> f32 { ucrt_trig::atan2f(y, x) }
fn sin_d(x: f64) -> f64 { x.sin() }
fn ln_d(x: f64) -> f64 { x.ln() }
fn exp_d(x: f64) -> f64 { x.exp() }

/// The axes Mirror flips. lazer: `OsuModMirror.MirrorType`.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum MirrorType {
    Horizontal,
    Vertical,
    Both,
}

/// Mirror with its setting. lazer: OsuModMirror (`Reflection`).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct MirrorMod {
    pub reflection: MirrorType,
}

/// Random with its settings. lazer: OsuModRandom (`AngleSharpness`, `Seed`). The seed is always set here: the app draws one
/// (`Seed.Value ??= RNG.Next()`) when the player left it empty.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct RandomMod {
    pub seed: i32,
    /// 1 to 10, default 7.
    pub angle_sharpness: f32,
}

impl RandomMod {
    pub const ANGLE_SHARPNESS_DEFAULT: f32 = 7.0;
    pub const ANGLE_SHARPNESS_MAX: f32 = 10.0;
}

/// Target Practice with its settings. lazer: OsuModTargetPractice (`Seed`, `Metronome`).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct TargetPracticeMod {
    pub seed: i32,
    pub metronome: bool,
}

const PLAYFIELD_EDGE_RATIO: f32 = 0.375;
const BORDER_DISTANCE_X: f32 = PLAYFIELD_SIZE.x * PLAYFIELD_EDGE_RATIO;
const BORDER_DISTANCE_Y: f32 = PLAYFIELD_SIZE.y * PLAYFIELD_EDGE_RATIO;
const PLAYFIELD_MIDDLE: Vec2 = Vec2::new(PLAYFIELD_SIZE.x / 2.0, PLAYFIELD_SIZE.y / 2.0);
const PRECEDING_HITOBJECTS_TO_SHIFT: usize = 10;

/// osuTK `MathHelper.InverseSqrtFast`: the bit trick with one Newton step.
fn inverse_sqrt_fast(x: f32) -> f32 {
    let xhalf = 0.5f32 * x;
    let i = x.to_bits() as i32;
    let i = 0x5f37_5a86i32.wrapping_sub(i >> 1);
    let x = f32::from_bits(i as u32);
    x * (1.5f32 - xhalf * x * x)
}

/// osuTK `Vector2.LengthFast`.
fn length_fast(v: Vec2) -> f32 {
    1.0f32 / inverse_sqrt_fast(v.x * v.x + v.y * v.y)
}

// ---------------------------------------------------------------------------------------------------------------------
// OsuHitObjectGenerationUtils
// ---------------------------------------------------------------------------------------------------------------------

/// A slider's end, ticks and repeats follow its position and path (lazer: `Slider.updateNestedPositions`).
pub(crate) fn sync_slider_positions(obj: &mut HitObject) {
    let pos = obj.position;
    let HitObjectKind::Slider(s) = &mut obj.kind else {
        return;
    };
    s.end_position = pos + s.curve_position_at(1.0);
    let end = s.end_position;
    for n in s.nested.iter_mut() {
        n.position = match n.kind {
            crate::beatmap::NestedKind::Head => pos,
            crate::beatmap::NestedKind::Tail => end,
            crate::beatmap::NestedKind::Tick | crate::beatmap::NestedKind::Repeat => pos + s.path.position_at(n.path_progress),
        };
    }
}

/// lazer: OsuHitObjectGenerationUtils.modifySlider.
fn modify_slider(obj: &mut HitObject, f: impl Fn(PathControlPoint) -> PathControlPoint) {
    if let HitObjectKind::Slider(s) = &mut obj.kind {
        // lazer: `PathControlPoint.Position`'s setter returns when `value == position`, and `-0f == 0f`, so a component that
        // stays equal keeps its bits (a flipped zero does not become -0).
        s.path = s.path.map_control_points(|p| {
            let q = f(p);
            if q.position == p.position {
                p
            } else {
                q
            }
        });
    }
    sync_slider_positions(obj);
}

fn rotate_vector(v: Vec2, rotation: f32) -> Vec2 {
    let angle = atan2_f(v.y, v.x) + rotation;
    let length = v.length();
    Vec2::new(length * cos_f(angle), length * sin_f(angle))
}

/// lazer: OsuHitObjectGenerationUtils.ReflectHorizontallyAlongPlayfield.
pub(crate) fn reflect_horizontally(obj: &mut HitObject) {
    obj.position = Vec2::new(PLAYFIELD_SIZE.x - obj.position.x, obj.position.y);
    modify_slider(obj, |p| PathControlPoint::new(Vec2::new(-p.position.x, p.position.y), p.path_type));
}

/// lazer: OsuHitObjectGenerationUtils.ReflectVerticallyAlongPlayfield.
pub(crate) fn reflect_vertically(obj: &mut HitObject) {
    obj.position = Vec2::new(obj.position.x, PLAYFIELD_SIZE.y - obj.position.y);
    modify_slider(obj, |p| PathControlPoint::new(Vec2::new(p.position.x, -p.position.y), p.path_type));
}

/// lazer: OsuHitObjectGenerationUtils.FlipSliderInPlaceHorizontally.
fn flip_slider_in_place_horizontally(obj: &mut HitObject) {
    modify_slider(obj, |p| PathControlPoint::new(Vec2::new(-p.position.x, p.position.y), p.path_type));
}

/// lazer: OsuHitObjectGenerationUtils.RotateSlider.
fn rotate_slider(obj: &mut HitObject, rotation: f32) {
    modify_slider(obj, |p| PathControlPoint::new(rotate_vector(p.position, rotation), p.path_type));
}

/// lazer: OsuHitObjectGenerationUtils.RotateVectorTowardsVector.
fn rotate_vector_towards_vector(initial: Vec2, destination: Vec2, rotation_ratio: f32) -> Vec2 {
    let initial_angle = atan2_f(initial.y, initial.x);
    let dest_angle = atan2_f(destination.y, destination.x);
    let mut diff = dest_angle - initial_angle;
    while diff < -PI {
        diff += 2.0 * PI;
    }
    while diff > PI {
        diff -= 2.0 * PI;
    }
    let final_angle = initial_angle + rotation_ratio * diff;
    Vec2::new(initial.length() * cos_f(final_angle), initial.length() * sin_f(final_angle))
}

/// lazer: OsuHitObjectGenerationUtils.RotateAwayFromEdge.
pub(crate) fn rotate_away_from_edge(prev_object_pos: Vec2, pos_relative_to_prev: Vec2, rotation_ratio: f32) -> Vec2 {
    let mut relative_rotation_distance = 0.0f32;

    if prev_object_pos.x < PLAYFIELD_MIDDLE.x {
        relative_rotation_distance = ((BORDER_DISTANCE_X - prev_object_pos.x) / BORDER_DISTANCE_X).max(relative_rotation_distance);
    } else {
        relative_rotation_distance =
            ((prev_object_pos.x - (PLAYFIELD_SIZE.x - BORDER_DISTANCE_X)) / BORDER_DISTANCE_X).max(relative_rotation_distance);
    }

    if prev_object_pos.y < PLAYFIELD_MIDDLE.y {
        relative_rotation_distance = ((BORDER_DISTANCE_Y - prev_object_pos.y) / BORDER_DISTANCE_Y).max(relative_rotation_distance);
    } else {
        relative_rotation_distance =
            ((prev_object_pos.y - (PLAYFIELD_SIZE.y - BORDER_DISTANCE_Y)) / BORDER_DISTANCE_Y).max(relative_rotation_distance);
    }

    rotate_vector_towards_vector(pos_relative_to_prev, PLAYFIELD_MIDDLE - prev_object_pos, (relative_rotation_distance * rotation_ratio).min(1.0))
}

/// lazer: OsuHitObjectGenerationUtils.IsHitObjectOnBeat.
fn is_hit_object_on_beat(cp: &ControlPoints, obj: &HitObject, downbeats_only: bool) -> bool {
    let timing_point = cp.timing_point_at(obj.start_time);
    let time_since_timing_point = obj.start_time - timing_point.time;
    let mut beat_length = timing_point.beat_length;
    if downbeats_only {
        beat_length *= timing_point.time_signature as f64;
    }
    // Ensure within 1ms of expected location. C# `%` is a remainder with the sign of the left side, as Rust's.
    (time_since_timing_point + 1.0).abs() % beat_length < 2.0
}

/// lazer: OsuHitObjectGenerationUtils.RandomGaussian (Box-Muller).
fn random_gaussian(rng: &mut DotNetRandom, mean: f32, std_dev: f32) -> f32 {
    let x1 = 1.0 - rng.next_double();
    let x2 = 1.0 - rng.next_double();
    let std_normal = (-2.0 * ln_d(x1)).sqrt() * sin_d(2.0 * std::f64::consts::PI * x2);
    mean + std_dev * (std_normal as f32)
}

fn slider_of(obj: &HitObject) -> Option<&Slider> {
    obj.as_slider()
}

/// lazer: OsuHitObjectGenerationUtils.getSliderRotation.
fn get_slider_rotation(s: &Slider) -> f32 {
    let p = s.path.position_at(1.0);
    atan2_f(p.y, p.x)
}

/// lazer: OsuHitObjectGenerationUtils.calculateCentreOfMass.
fn calculate_centre_of_mass(s: &Slider) -> Vec2 {
    const SAMPLE_STEP: f64 = 50.0;
    // just sample the start and end positions if the slider is too short
    if s.path.distance() <= SAMPLE_STEP {
        return s.path.position_at(1.0) / 2.0;
    }
    let mut count = 0;
    let mut sum = Vec2::ZERO;
    let path_distance = s.path.distance();
    let mut i = 0.0f64;
    while i < path_distance {
        sum += s.path.position_at(i / path_distance);
        count += 1;
        i += SAMPLE_STEP;
    }
    sum / count as f32
}

fn get_angle_difference(a1: f32, a2: f32) -> f32 {
    let diff = (a1 - a2).abs() % (PI * 2.0);
    diff.min(PI * 2.0 - diff)
}

fn clamp_to_playfield_with_padding(position: Vec2, padding: f32) -> Vec2 {
    Vec2::new(position.x.clamp(padding, PLAYFIELD_SIZE.x - padding), position.y.clamp(padding, PLAYFIELD_SIZE.y - padding))
}

/// lazer: `RectangleF` as the possible movement bounds: x, y, width, height.
struct Bounds {
    x: f32,
    y: f32,
    width: f32,
    height: f32,
}

impl Bounds {
    fn right(&self) -> f32 {
        self.x + self.width
    }
    fn bottom(&self) -> f32 {
        self.y + self.height
    }
}

/// lazer: OsuHitObjectGenerationUtils.CalculatePossibleMovementBounds.
fn calculate_possible_movement_bounds(obj: &HitObject) -> Bounds {
    let s = obj.as_slider().expect("a slider");
    let (mut min_x, mut max_x, mut min_y, mut max_y) = (f32::INFINITY, f32::NEG_INFINITY, f32::INFINITY, f32::NEG_INFINITY);
    for pos in s.path.calculated_path() {
        min_x = min_x.min(pos.x);
        max_x = max_x.max(pos.x);
        min_y = min_y.min(pos.y);
        max_y = max_y.max(pos.y);
    }
    let radius = obj.radius() as f32;
    min_x -= radius;
    min_y -= radius;
    max_x += radius;
    max_y += radius;
    let left = -min_x;
    let right = PLAYFIELD_SIZE.x - max_x;
    let top = -min_y;
    let bottom = PLAYFIELD_SIZE.y - max_y;
    Bounds { x: left, y: top, width: right - left, height: bottom - top }
}

/// lazer: OsuHitObjectGenerationUtils.ObjectPositionInfo.
#[derive(Clone, Copy, Debug, Default)]
struct PositionInfo {
    relative_angle: f32,
    distance_from_previous: f32,
    rotation: f32,
}

/// lazer: OsuHitObjectGenerationUtils.GeneratePositionInfos.
fn generate_position_infos(objects: &[HitObject]) -> Vec<PositionInfo> {
    let mut infos = Vec::with_capacity(objects.len());
    let mut previous_position = PLAYFIELD_MIDDLE;
    let mut previous_angle = 0.0f32;

    for obj in objects {
        let relative_position = obj.position - previous_position;
        let mut absolute_angle = atan2_f(relative_position.y, relative_position.x);
        let relative_angle = absolute_angle - previous_angle;
        let mut info = PositionInfo { relative_angle, distance_from_previous: relative_position.length(), rotation: 0.0 };

        if let Some(s) = slider_of(obj) {
            let absolute_rotation = get_slider_rotation(s);
            info.rotation = absolute_rotation - absolute_angle;
            absolute_angle = absolute_rotation;
        }
        infos.push(info);

        previous_position = obj.end_position();
        previous_angle = absolute_angle;
    }
    infos
}

/// lazer: OsuHitObjectGenerationUtils.WorkingObject.
struct WorkingObject {
    rotation_original: f32,
    position_modified: Vec2,
    end_position_modified: Vec2,
}

/// lazer: OsuHitObjectGenerationUtils.RepositionHitObjects. Moves the objects in place.
fn reposition_hit_objects(objects: &mut [HitObject], infos: &[PositionInfo]) {
    let mut working: Vec<WorkingObject> = objects
        .iter()
        .map(|o| WorkingObject {
            rotation_original: slider_of(o).map_or(0.0, get_slider_rotation),
            position_modified: o.position,
            end_position_modified: o.end_position(),
        })
        .collect();
    let mut previous: Option<usize> = None;

    for i in 0..objects.len() {
        if objects[i].is_spinner() {
            previous = Some(i);
            continue;
        }

        compute_modified_position(objects, &mut working, infos, i, previous, if i > 1 { Some(i - 2) } else { None });

        // Move hit objects back into the playfield if they are outside of it
        let shift = match objects[i].kind {
            HitObjectKind::Circle => clamp_hit_circle_to_playfield(&mut objects[i], &mut working[i]),
            HitObjectKind::Slider(_) => clamp_slider_to_playfield(&mut objects[i], &mut working[i]),
            HitObjectKind::Spinner(_) => Vec2::ZERO,
        };

        if shift != Vec2::ZERO {
            let mut to_be_shifted: Vec<usize> = Vec::new();
            let mut j = i as isize - 1;
            while j >= i as isize - PRECEDING_HITOBJECTS_TO_SHIFT as isize && j >= 0 {
                // only shift hit circles
                if !matches!(objects[j as usize].kind, HitObjectKind::Circle) {
                    break;
                }
                to_be_shifted.push(j as usize);
                j -= 1;
            }
            if !to_be_shifted.is_empty() {
                apply_decreasing_shift(objects, &to_be_shifted, shift);
            }
        }

        previous = Some(i);
    }
}

/// lazer: OsuHitObjectGenerationUtils.computeModifiedPosition.
fn compute_modified_position(objects: &mut [HitObject], working: &mut [WorkingObject], infos: &[PositionInfo], current: usize, previous: Option<usize>, before_previous: Option<usize>) {
    let mut previous_absolute_angle = 0.0f32;

    if let Some(p) = previous {
        if let Some(s) = slider_of(&objects[p]) {
            previous_absolute_angle = get_slider_rotation(s);
        } else {
            let earliest_position = before_previous.map_or(PLAYFIELD_MIDDLE, |b| objects[b].end_position());
            let relative_position = objects[p].position - earliest_position;
            previous_absolute_angle = atan2_f(relative_position.y, relative_position.x);
        }
    }

    let info = infos[current];
    let mut absolute_angle = previous_absolute_angle + info.relative_angle;

    let mut pos_relative_to_prev = Vec2::new(info.distance_from_previous * cos_f(absolute_angle), info.distance_from_previous * sin_f(absolute_angle));

    let last_end_position = previous.map_or(PLAYFIELD_MIDDLE, |p| working[p].end_position_modified);

    pos_relative_to_prev = rotate_away_from_edge(last_end_position, pos_relative_to_prev, 0.5);

    working[current].position_modified = last_end_position + pos_relative_to_prev;

    let Some(slider) = slider_of(&objects[current]) else {
        return;
    };

    absolute_angle = atan2_f(pos_relative_to_prev.y, pos_relative_to_prev.x);

    let centre_of_mass_original = calculate_centre_of_mass(slider);
    let mut centre_of_mass_modified = rotate_vector(centre_of_mass_original, info.rotation + absolute_angle - get_slider_rotation(slider));
    centre_of_mass_modified = rotate_away_from_edge(working[current].position_modified, centre_of_mass_modified, 0.5);

    let relative_rotation = atan2_f(centre_of_mass_modified.y, centre_of_mass_modified.x) - atan2_f(centre_of_mass_original.y, centre_of_mass_original.x);
    // osu-framework Precision.AlmostEquals(float, float): acceptableDifference 1e-3
    if (relative_rotation - 0.0f32).abs() > 1e-3f32 {
        rotate_slider(&mut objects[current], relative_rotation);
    }
}

/// lazer: OsuHitObjectGenerationUtils.clampHitCircleToPlayfield. Returns the deviation from the computed position.
fn clamp_hit_circle_to_playfield(obj: &mut HitObject, w: &mut WorkingObject) -> Vec2 {
    let previous_position = w.position_modified;
    let clamped = clamp_to_playfield_with_padding(w.position_modified, obj.radius() as f32);
    w.position_modified = clamped;
    w.end_position_modified = clamped;
    obj.position = clamped;
    w.position_modified - previous_position
}

/// lazer: OsuHitObjectGenerationUtils.clampSliderToPlayfield. Returns the deviation from the computed position.
fn clamp_slider_to_playfield(obj: &mut HitObject, w: &mut WorkingObject) -> Vec2 {
    let mut bounds = calculate_possible_movement_bounds(obj);

    // The slider rotation applied in computeModifiedPosition might make it impossible to fit the slider into the playfield.
    // For example, a long horizontal slider will be off-screen when rotated by 90 degrees.
    if bounds.width < 0.0 || bounds.height < 0.0 {
        let current_rotation = get_slider_rotation(obj.as_slider().expect("a slider"));
        // Try to rotate the slider such that it fits into the playfield again: first by its original rotation, then 180 degrees flipped.
        let diff1 = get_angle_difference(w.rotation_original, current_rotation);
        let diff2 = get_angle_difference(w.rotation_original + PI, current_rotation);
        if diff1 < diff2 {
            let r = w.rotation_original - get_slider_rotation(obj.as_slider().expect("a slider"));
            rotate_slider(obj, r);
        } else {
            let r = w.rotation_original + PI - get_slider_rotation(obj.as_slider().expect("a slider"));
            rotate_slider(obj, r);
        }
        bounds = calculate_possible_movement_bounds(obj);
    }

    let previous_position = w.position_modified;

    // Clamp slider position to the placement area. If the slider is larger than the playfield, at least make sure that the head
    // circle is inside the playfield.
    let new_x = if bounds.width < 0.0 {
        bounds.x.clamp(0.0, PLAYFIELD_SIZE.x)
    } else {
        previous_position.x.clamp(bounds.x, bounds.right())
    };
    let new_y = if bounds.height < 0.0 {
        bounds.y.clamp(0.0, PLAYFIELD_SIZE.y)
    } else {
        previous_position.y.clamp(bounds.y, bounds.bottom())
    };

    obj.position = Vec2::new(new_x, new_y);
    sync_slider_positions(obj);
    w.position_modified = obj.position;
    w.end_position_modified = obj.end_position();
    w.position_modified - previous_position
}

/// lazer: OsuHitObjectGenerationUtils.applyDecreasingShift.
fn apply_decreasing_shift(objects: &mut [HitObject], indices: &[usize], shift: Vec2) {
    let count = indices.len();
    for (i, &idx) in indices.iter().enumerate() {
        let obj = &mut objects[idx];
        // The first object is shifted by a vector slightly smaller than shift; the last by a vector slightly larger than zero.
        let position = obj.position + shift * ((count - i) as f32 / (count + 1) as f32);
        obj.position = clamp_to_playfield_with_padding(position, obj.radius() as f32);
    }
}

// ---------------------------------------------------------------------------------------------------------------------
// Mirror
// ---------------------------------------------------------------------------------------------------------------------

/// lazer: OsuModMirror.ApplyToHitObject.
pub(crate) fn apply_mirror(obj: &mut HitObject, reflection: MirrorType) {
    match reflection {
        MirrorType::Horizontal => reflect_horizontally(obj),
        MirrorType::Vertical => reflect_vertically(obj),
        MirrorType::Both => {
            reflect_horizontally(obj);
            reflect_vertically(obj);
        }
    }
}

// ---------------------------------------------------------------------------------------------------------------------
// Random
// ---------------------------------------------------------------------------------------------------------------------

struct RandomState {
    random: DotNetRandom,
    angle_sharpness: f32,
}

impl RandomState {
    /// lazer: OsuModRandom.getRandomOffset.
    fn get_random_offset(&mut self, std_dev: f32) -> f32 {
        // Range: [0.5, 2]. Higher angle sharpness -> lower multiplier.
        let max = RandomMod::ANGLE_SHARPNESS_MAX;
        let custom_multiplier = (1.5f32 * max - self.angle_sharpness) / (1.5f32 * max - RandomMod::ANGLE_SHARPNESS_DEFAULT);
        random_gaussian(&mut self.random, 0.0, std_dev * custom_multiplier)
    }

    /// lazer: OsuModRandom.getRelativeTargetAngle.
    fn get_relative_target_angle(&self, target_distance: f32, offset: f32, flow_direction: bool) -> f32 {
        // Range: [0.1, 1]
        let angle_sharpness = self.angle_sharpness / RandomMod::ANGLE_SHARPNESS_MAX;
        // Range: [0, 0.9]
        let angle_wideness = 1.0 - angle_sharpness;
        // Range: [-60, 30]
        let custom_offset_x = angle_sharpness * 100.0 - 70.0;
        // Range: [-0.075, 0.15]
        let custom_offset_y = angle_wideness * 0.25f32 - 0.075f32;

        let target_distance = target_distance + custom_offset_x;
        let mut angle = (2.16f64 / (1.0 + 200.0 * exp_d(0.036f64 * ((target_distance - 310.0 + custom_offset_x) as f64))) + 0.5) as f32;
        angle += offset + custom_offset_y;

        let relative_angle = PI - angle;
        if flow_direction { -relative_angle } else { relative_angle }
    }

    /// lazer: OsuModRandom.shouldStartNewSection.
    fn should_start_new_section(&mut self, objects: &[HitObject], cp: &ControlPoints, i: usize) -> bool {
        if i == 0 {
            return true;
        }
        // Exclude new-combo-spam and 1-2-combos.
        let previous_object_started_combo = objects[i.saturating_sub(2)].index_in_combo > 1 && objects[i - 1].new_combo;
        let previous_object_was_on_downbeat = is_hit_object_on_beat(cp, &objects[i - 1], true);
        let previous_object_was_on_beat = is_hit_object_on_beat(cp, &objects[i - 1], false);

        (previous_object_started_combo && self.random.next_double() < 0.6f32 as f64)
            || previous_object_was_on_downbeat
            || (previous_object_was_on_beat && self.random.next_double() < 0.4f32 as f64)
    }

    /// lazer: OsuModRandom.shouldApplyFlowChange.
    fn should_apply_flow_change(&mut self, objects: &[HitObject], i: usize) -> bool {
        // Exclude new-combo-spam and 1-2-combos.
        let previous_object_started_combo = objects[i.saturating_sub(2)].index_in_combo > 1 && objects[i - 1].new_combo;
        previous_object_started_combo && self.random.next_double() < 0.6f32 as f64
    }
}

/// lazer: OsuModRandom.ApplyToBeatmap, on the objects after stacking.
pub(crate) fn apply_random(objects: &mut [HitObject], cp: &ControlPoints, m: &RandomMod) {
    let playfield_diagonal = length_fast(PLAYFIELD_SIZE);
    let mut st = RandomState { random: DotNetRandom::new(m.seed), angle_sharpness: m.angle_sharpness };
    let mut infos = generate_position_infos(objects);

    // Offsets the angles of all hit objects in a "section" by the same amount.
    let mut section_offset = 0.0f32;
    // Whether the angles are positive or negative (clockwise or counter-clockwise flow).
    let mut flow_direction = false;

    for i in 0..objects.len() {
        if st.should_start_new_section(objects, cp, i) {
            section_offset = st.get_random_offset(0.0008);
            flow_direction = !flow_direction;
        }

        if matches!(objects[i].kind, HitObjectKind::Slider(_)) && st.random.next_double() < 0.5 {
            flip_slider_in_place_horizontally(&mut objects[i]);
        }

        if i == 0 {
            infos[i].distance_from_previous = (st.random.next_double() * PLAYFIELD_SIZE.y as f64 / 2.0) as f32;
            infos[i].relative_angle = (st.random.next_double() * 2.0 * std::f64::consts::PI - std::f64::consts::PI) as f32;
        } else {
            // Offsets only the angle of the current hit object if a flow change occurs.
            let mut flow_change_offset = 0.0f32;
            // Offsets only the angle of the current hit object.
            let one_time_offset = st.get_random_offset(0.002);

            if st.should_apply_flow_change(objects, i) {
                flow_change_offset = st.get_random_offset(0.002);
                flow_direction = !flow_direction;
            }

            let distance = infos[i].distance_from_previous;
            let total_offset =
                // sectionOffset and oneTimeOffset should mainly affect patterns with large spacing.
                (section_offset + one_time_offset) * distance +
                // flowChangeOffset should mainly affect streams.
                flow_change_offset * (playfield_diagonal - distance);

            infos[i].relative_angle = st.get_relative_target_angle(distance, total_offset, flow_direction);
        }
    }

    reposition_hit_objects(objects, &infos);
}

// ---------------------------------------------------------------------------------------------------------------------
// Target Practice
// ---------------------------------------------------------------------------------------------------------------------

/// Jump distance for circles in the last combo.
const MAX_BASE_DISTANCE: f32 = 333.0;
/// The maximum allowed jump distance after multipliers are applied.
const DISTANCE_CAP: f32 = 380.0;
/// The extent of rotation towards playfield centre when a circle is near the edge.
const EDGE_ROTATION_MULTIPLIER: f32 = 0.75;
/// Number of recent circles to check for overlap.
const OVERLAP_CHECK_COUNT: usize = 5;
/// Acceptable difference for timing comparisons.
const TIMING_PRECISION: f64 = 1.0;

fn almost_bigger(a: f64, b: f64) -> bool {
    a > b - TIMING_PRECISION
}

fn definitely_bigger(a: f64, b: f64) -> bool {
    a - TIMING_PRECISION > b
}

fn almost_equals(a: f64, b: f64) -> bool {
    (a - b).abs() <= TIMING_PRECISION
}

/// The index lazer's `TimingPointAt` gives (the last point at or before `time`, else the first).
fn timing_index_at(cp: &ControlPoints, time: f64) -> Option<usize> {
    let pts = cp.timing_points();
    if pts.is_empty() {
        return None;
    }
    let after = pts.partition_point(|p| p.time <= time);
    Some(after.saturating_sub(1))
}

/// lazer: OsuModTargetPractice.isInsideBreakPeriod.
fn is_inside_break_period(original: &[&HitObject], breaks: &[BreakPeriod], time: f64) -> bool {
    breaks.iter().any(|b| {
        let first_after_break = original.iter().find(|o| almost_bigger(o.start_time, b.end_time));
        almost_bigger(time, b.start_time)
            // There should never really be a break section with no objects after it, but malformed beatmaps exist.
            && first_after_break.is_none_or(|f| definitely_bigger(f.start_time, time))
    })
}

/// lazer: OsuModTargetPractice.getBeatsForTimingPoint.
fn get_beats_for_timing_point(cp: &ControlPoints, timing_index: usize, map_end_time: f64) -> Vec<f64> {
    let tp = cp.timing_points()[timing_index];
    let mut beats = Vec::new();
    let mut i = 0i32;
    let mut current_time = tp.time;
    while !definitely_bigger(current_time, map_end_time) && timing_index_at(cp, current_time) == Some(timing_index) {
        beats.push(current_time.floor());
        i += 1;
        current_time = tp.time + i as f64 * tp.beat_length;
    }
    beats
}

/// lazer: OsuModTargetPractice.generateBeats.
fn generate_beats(objects: &[HitObject], original: &[&HitObject], cp: &ControlPoints, breaks: &[BreakPeriod]) -> Vec<f64> {
    let start_time = objects[0].start_time;
    let end_time = objects.iter().map(|o| o.end_time).fold(f64::NEG_INFINITY, f64::max);

    let mut beats: Vec<f64> = Vec::new();
    for (index, tp) in cp.timing_points().iter().enumerate() {
        // Ignore timing points after endTime
        if definitely_bigger(tp.time, end_time) {
            continue;
        }
        // Generate the beats
        beats.extend(get_beats_for_timing_point(cp, index, end_time));
    }
    // Remove beats before startTime, then beats during breaks
    beats.retain(|&b| almost_bigger(b, start_time));
    beats.retain(|&b| !is_inside_break_period(original, breaks, b));

    // Remove beats that are too close to the next one (e.g. due to timing point changes)
    for i in (0..beats.len().saturating_sub(1)).rev() {
        let beat = beats[i];
        let beat_length = cp.timing_point_at(beat).beat_length;
        if !definitely_bigger(beats[i + 1] - beat, beat_length / 2.0) {
            beats.remove(i);
        }
    }
    beats
}

/// lazer: OsuModTargetPractice.nodeIndexFromTime.
fn node_index_from_time(s: &Slider, time_since_start: f64) -> i32 {
    let span_duration = s.duration() / s.span_count() as f64;
    let node_index = time_since_start / span_duration;
    if almost_equals(node_index, node_index.round_ties_even()) {
        return node_index.round_ties_even() as i32;
    }
    -1
}

/// lazer: OsuModTargetPractice.getSamplesAtTime.
fn get_samples_at_time<'a>(original: &[&'a HitObject], time: f64) -> Option<&'a [HitSample]> {
    // Get a hit object that either has StartTime equal to the target time or has a repeat node at the target time.
    let sample_obj = original.iter().find(|h| {
        if almost_equals(time, h.start_time) {
            return true;
        }
        let Some(s) = h.as_slider() else {
            return false;
        };
        // If time is outside the duration of the IHasRepeats, then this hitObject isn't the one we want.
        if !almost_bigger(time, h.start_time) || !almost_bigger(h.end_time, time) {
            return false;
        }
        node_index_from_time(s, time - h.start_time) != -1
    })?;

    Some(match sample_obj.as_slider() {
        Some(s) => {
            let node_index = node_index_from_time(s, time - sample_obj.start_time).clamp(0, s.node_samples.len() as i32 - 1);
            &s.node_samples[node_index as usize]
        }
        None => &sample_obj.samples,
    })
}

/// lazer: OsuModTargetPractice.getClosestHitObject.
fn get_closest_hit_object<'a>(original: &[&'a HitObject], time: f64) -> &'a HitObject {
    let preceding_index = original.iter().rposition(|h| h.start_time < time).expect("an object before the beat");
    if preceding_index == original.len() - 1 {
        return original[preceding_index];
    }
    // return the closest preceding/succeeding hit object, whoever is closer in time
    if original[preceding_index + 1].start_time - time < time - original[preceding_index].start_time {
        original[preceding_index + 1]
    } else {
        original[preceding_index]
    }
}

fn is_addition(name: SampleName) -> bool {
    matches!(name, SampleName::HitWhistle | SampleName::HitFinish | SampleName::HitClap)
}

/// lazer: OsuModTargetPractice.ApplyToBeatmap. Replaces the objects by one circle per beat. `difficulty` is the one after mods
/// (Target Practice halves the approach rate itself).
pub(crate) fn apply_target_practice(objects: &mut Vec<HitObject>, cp: &ControlPoints, breaks: &[BreakPeriod], difficulty: &Difficulty, m: &TargetPracticeMod) {
    let mut rng = DotNetRandom::new(m.seed);

    if objects.is_empty() {
        return;
    }

    let mut original_sorted: Vec<&HitObject> = objects.iter().collect();
    original_sorted.sort_by(|a, b| a.start_time.total_cmp(&b.start_time));

    let beats = generate_beats(objects, &original_sorted, cp, breaks);

    let mut new_objects: Vec<HitObject> = beats
        .iter()
        .map(|&beat| {
            let mut circle = HitObject {
                start_time: 0.0,
                end_time: 0.0,
                position: Vec2::ZERO,
                stack_height: 0,
                scale: 1.0,
                time_preempt: 600.0,
                time_fade_in: 400.0,
                new_combo: false,
                combo_offset: 0,
                combo_index: 0,
                combo_index_with_offsets: 0,
                index_in_combo: 0,
                last_in_combo: false,
                hit_windows: None,
                kiai: false,
                samples: Vec::new(),
                kind: HitObjectKind::Circle,
            };
            // lazer: `newCircle.ApplyDefaults(...)` runs before `StartTime = beat` is set, so the kiai flag is that of time 0.
            crate::beatmap::apply_defaults(&mut circle, cp, difficulty);
            circle.start_time = beat;
            circle.end_time = beat;
            circle
        })
        .collect();

    // addHitSamples
    for obj in new_objects.iter_mut() {
        obj.samples = match get_samples_at_time(&original_sorted, obj.start_time) {
            Some(s) => s.to_vec(),
            // If samples aren't available at the exact start time of the object, use samples (without additions) in the closest
            // original hit object instead
            None => get_closest_hit_object(&original_sorted, obj.start_time).samples.iter().filter(|s| !is_addition(s.name)).cloned().collect(),
        };
    }

    // fixComboInfo: copy combo indices from an original object at the same time or from the closest preceding object
    for obj in new_objects.iter_mut() {
        let closest = original_sorted.iter().rfind(|y| almost_bigger(obj.start_time, y.start_time));
        obj.combo_index = closest.map_or(0, |c| c.combo_index);
    }
    // The copied combo indices may not be continuous if the original map starts and ends a combo in between beats, so they are
    // reprocessed to ensure continuity (GroupBy keeps the order of first appearance).
    let mut groups: Vec<(i32, Vec<usize>)> = Vec::new();
    for (i, o) in new_objects.iter().enumerate() {
        match groups.iter_mut().find(|(k, _)| *k == o.combo_index) {
            Some((_, v)) => v.push(i),
            None => groups.push((o.combo_index, vec![i])),
        }
    }
    for (gi, (_, group)) in groups.iter().enumerate() {
        new_objects[group[0]].new_combo = true;
        new_objects[*group.last().expect("a group")].last_in_combo = true;
        for (j, &idx) in group.iter().enumerate() {
            new_objects[idx].combo_index = gi as i32;
            new_objects[idx].index_in_combo = j as i32;
        }
    }

    randomize_circle_pos(&mut new_objects, &mut rng);

    *objects = new_objects;
}

/// lazer: OsuModTargetPractice.randomizeCirclePos.
fn randomize_circle_pos(objects: &mut [HitObject], rng: &mut DotNetRandom) {
    if objects.is_empty() {
        return;
    }
    let mut next_single = |max: f32| (rng.next_double() * max as f64) as f32;
    let two_pi = PI * 2.0;

    let mut direction = two_pi * next_single(1.0);
    let max_combo_index = objects[objects.len() - 1].combo_index;

    for i in 0..objects.len() {
        let last_pos = if i == 0 { PLAYFIELD_MIDDLE } else { objects[i - 1].position };

        let radius = objects[i].radius();
        let mut distance = if max_combo_index == 0 {
            radius as f32
        } else {
            map_range(objects[i].combo_index as f32, 0.0, max_combo_index as f32, radius as f32, MAX_BASE_DISTANCE)
        };
        if objects[i].new_combo {
            distance *= 1.5;
        }
        if objects[i].kiai {
            distance *= 1.2;
        }
        distance = distance.min(DISTANCE_CAP);

        // Attempt to place the circle at a place that does not overlap with previous ones
        let mut try_count = 0;
        // for checking overlap
        let first_preceding = i.saturating_sub(OVERLAP_CHECK_COUNT);

        loop {
            if try_count > 0 {
                direction = two_pi * next_single(1.0);
            }
            let mut relative_pos = Vec2::new(distance * cos_f(direction), distance * sin_f(direction));
            // Rotate the new circle away from playfield border
            relative_pos = rotate_away_from_edge(last_pos, relative_pos, EDGE_ROTATION_MULTIPLIER);
            direction = atan2_f(relative_pos.y, relative_pos.x);

            let new_position = last_pos + relative_pos;
            objects[i].position = new_position;
            clamp_to_playfield(&mut objects[i]);

            try_count += 1;
            if try_count % 10 == 0 {
                distance *= 0.9;
            }

            let target = &objects[i];
            let again = distance as f64 >= target.radius() * 2.0
                && objects[first_preceding..i].iter().any(|h| (Vec2::distance(h.position, target.position) as f64) < target.radius() * 2.0);
            if !again {
                break;
            }
        }

        if objects[i].last_in_combo {
            direction = two_pi * next_single(1.0);
        } else {
            direction += distance / DISTANCE_CAP * (next_single(1.0) * two_pi - PI);
        }
    }
}

/// lazer: OsuModTargetPractice.clampToPlayfield.
fn clamp_to_playfield(obj: &mut HitObject) {
    let mut position = obj.position;
    let radius = obj.radius() as f32;

    if position.y < radius {
        position.y = radius;
    } else if position.y > PLAYFIELD_SIZE.y - radius {
        position.y = PLAYFIELD_SIZE.y - radius;
    }

    if position.x < radius {
        position.x = radius;
    } else if position.x > PLAYFIELD_SIZE.x - radius {
        position.x = PLAYFIELD_SIZE.x - radius;
    }

    obj.position = position;
}

fn map_range(value: f32, from_low: f32, from_high: f32, to_low: f32, to_high: f32) -> f32 {
    (value - from_low) * (to_high - to_low) / (from_high - from_low) + to_low
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn length_fast_is_osutks_fast_square_root() {
        // OsuPlayfield.BASE_SIZE.LengthFast printed by lazer's runtime (`lazer-oracle mod-probe`)
        assert_eq!(length_fast(PLAYFIELD_SIZE) as f64, 640.9950561523438);
    }
}
