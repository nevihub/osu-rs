//! The evaluators: how hard one object is for each skill.
//!
//! lazer: osu.Game.Rulesets.Osu/Difficulty/Evaluators/Aim/SnapAimEvaluator.cs, FlowAimEvaluator.cs, AgilityEvaluator.cs,
//! Evaluators/Speed/SpeedEvaluator.cs, RhythmEvaluator.cs, Evaluators/ReadingEvaluator.cs, FlashlightEvaluator.cs (ported, MIT)

use super::object::*;
use super::util::*;
use osu_core::Vec2;

/// How hard it is to tell the objects apart, for the shared parts of the aim evaluators.
fn small_circle_bonus(o: &Objects, i: usize) -> f64 {
    Dho::small_circle_bonus(o.base(i).radius())
}

/// lazer: SnapAimEvaluator.CalcAngleAcuteness.
pub fn calc_angle_acuteness(angle: f64) -> f64 {
    smoothstep(angle, deg_to_rad(140.0), deg_to_rad(40.0))
}

/// lazer: SnapAimEvaluator.calcAngleWideness.
fn calc_angle_wideness(angle: f64) -> f64 {
    smoothstep(angle, deg_to_rad(40.0), deg_to_rad(140.0))
}

/// The parts of the aim evaluators that do not depend on the with/without-slider-travel variant: `Skills::process`
/// (in `mod.rs`) makes this once per object and passes it to both aim skills, where the same expressions used to run
/// twice (bit-identical CSE: every field is the value the corresponding expression produced). Fields whose evaluator
/// is not entered for this object (spinner, first objects, no angle) hold harmless defaults the evaluators' early
/// returns and guards keep them from using.
pub struct AimShared {
    /// lazer: AgilityEvaluator.EvaluateDifficultyOf.
    pub agility: f64,
    /// `pow(0.2, adjusted_delta_time / 1000)` of this object: the agility decay and both aim skills' strain decay
    /// of the same object, made once here instead of three times (the same libm result, bit for bit).
    pub decay: f64,
    /// `small_circle_bonus` of this object (snap uses it raw, flow its sqrt, agility its 1.5 power).
    pub small_circle_bonus: f64,
    /// `high_bpm_bonus_snap` of this object.
    pub high_bpm_bonus_snap: f64,
    /// `vector_angle_repetition` of this object against the previous one.
    pub vector_angle_repetition: f64,
    /// `calc_angle_acuteness` of this object's angle (0 when it has none).
    pub angle_acuteness_curr: f64,
    /// `calc_angle_acuteness` of the previous object's angle.
    pub angle_acuteness_last: f64,
    /// `calc_angle_wideness` of this object's angle.
    pub angle_wideness_curr: f64,
    /// `calc_angle_wideness` of the previous object's angle.
    pub angle_wideness_last: f64,
    /// The acute-angle repetition penalty factor `0.08 + 0.92 * (1 - min(ac_curr, ac_last^3))` (snap applies it only
    /// when the rhythms match, as before).
    pub acute_penalty: f64,
    /// The wide-angle repetition penalty factor `0.25 + 0.75 * (1 - min(wide_curr, wide_last^3))`.
    pub wide_penalty: f64,
    /// `smootherstep(milliseconds_to_bpm(adjusted_delta_time, 2), 300, 400)` for the acute bonus.
    pub bpm_smoother: f64,
    /// `smootherstep(curr_angle, 110deg, 60deg)` for the wiggle bonus.
    pub wiggle_curr_smoother: f64,
    /// `smootherstep(last_angle, 110deg, 60deg)` for the wiggle bonus.
    pub wiggle_last_smoother: f64,
}

/// Makes the [`AimShared`] of object `i`: the variant-independent evaluator parts, each computed with the same
/// expression the evaluators used.
pub fn aim_shared(o: &Objects, i: usize) -> AimShared {
    let bonus = small_circle_bonus(o, i);
    let curr = &o.d[i];

    let decay = pow(0.2, curr.adjusted_delta_time / 1000.0);
    // lazer: AgilityEvaluator.EvaluateDifficultyOf (with `bonus` in place of recomputing it).
    let agility = if o.base(i).is_spinner() {
        0.0
    } else {
        // 1.2 circles distance between centers
        let distance_cap = NORMALISED_DIAMETER as f64 * 1.2;
        let prev = if i > 0 { Some(&o.d[i - 1]) } else { None };
        let travel_distance = prev.map_or(0.0, |p| p.lazy_travel_distance);
        let distance = travel_distance + curr.lazy_jump_distance;
        let distance_scaled = mmin(distance, distance_cap) / distance_cap;
        let mut agility_difficulty = distance_scaled * 1000.0 / curr.adjusted_delta_time;
        agility_difficulty *= pow(bonus, 1.5);
        agility_difficulty *= 1.0 / (1.0 - decay);
        agility_difficulty
    };

    let mut shared = AimShared {
        agility,
        decay,
        small_circle_bonus: bonus,
        high_bpm_bonus_snap: high_bpm_bonus_snap(curr.adjusted_delta_time),
        vector_angle_repetition: 1.0,
        angle_acuteness_curr: 0.0,
        angle_acuteness_last: 0.0,
        angle_wideness_curr: 0.0,
        angle_wideness_last: 0.0,
        acute_penalty: 0.0,
        wide_penalty: 0.0,
        bpm_smoother: 0.0,
        wiggle_curr_smoother: 0.0,
        wiggle_last_smoother: 0.0,
    };

    if i > 1 && !o.base(i).is_spinner() && !o.base(i - 1).is_spinner() {
        let last = &o.d[i - 1];
        if let (Some(curr_angle), Some(last_angle)) = (curr.angle, last.angle) {
            shared.angle_acuteness_curr = calc_angle_acuteness(curr_angle);
            shared.angle_acuteness_last = calc_angle_acuteness(last_angle);
            shared.angle_wideness_curr = calc_angle_wideness(curr_angle);
            shared.angle_wideness_last = calc_angle_wideness(last_angle);
            shared.acute_penalty = 0.08 + 0.92 * (1.0 - mmin(shared.angle_acuteness_curr, powi(shared.angle_acuteness_last, 3)));
            shared.wide_penalty = 0.25 + 0.75 * (1.0 - mmin(shared.angle_wideness_curr, powi(shared.angle_wideness_last, 3)));
            shared.bpm_smoother = smootherstep(milliseconds_to_bpm(curr.adjusted_delta_time, 2), 300.0, 400.0);
            shared.wiggle_curr_smoother = smootherstep(curr_angle, deg_to_rad(110.0), deg_to_rad(60.0));
            shared.wiggle_last_smoother = smootherstep(last_angle, deg_to_rad(110.0), deg_to_rad(60.0));
            shared.vector_angle_repetition = vector_angle_repetition(o, i, i - 1, Some(shared.angle_acuteness_last));
        } else if let Some(curr_angle) = curr.angle {
            // flow still uses this object's acuteness when only it has an angle
            shared.angle_acuteness_curr = calc_angle_acuteness(curr_angle);
        }
    }
    shared
}

// ---------------------------------------------------------------------------------------------------------------------
// aim
// ---------------------------------------------------------------------------------------------------------------------

/// lazer: SnapAimEvaluator.EvaluateDifficultyOf
pub fn snap_aim(o: &Objects, i: usize, with_slider_travel_distance: bool, shared: &AimShared) -> f64 {
    let curr = &o.d[i];
    if o.base(i).is_spinner() || i <= 1 {
        return 0.0;
    }
    let last_i = i - 1;
    let last = &o.d[last_i];
    if o.base(last_i).is_spinner() {
        return 0.0;
    }

    const WIDE_ANGLE_MULTIPLIER: f64 = 9.67;
    const ACUTE_ANGLE_MULTIPLIER: f64 = 2.41;
    const SLIDER_MULTIPLIER: f64 = 1.5;
    const VELOCITY_CHANGE_MULTIPLIER: f64 = 0.9;
    // WARNING: Increasing this multiplier beyond 1.02 reduces difficulty as distance increases.
    const WIGGLE_MULTIPLIER: f64 = 1.02;

    let last2 = o.prev(i, 2);

    let radius = NORMALISED_RADIUS as f64;
    let diameter = NORMALISED_DIAMETER as f64;

    // Calculate the velocity to the current hitobject, which starts with a base distance / time assuming the last object is a hitcircle.
    let curr_distance = if with_slider_travel_distance { curr.lazy_jump_distance } else { curr.jump_distance };
    let mut curr_velocity = curr_distance / curr.adjusted_delta_time;

    // But if the last object is a slider, then we extend the travel velocity through the slider into the current object.
    if o.base(last_i).as_slider().is_some() && with_slider_travel_distance {
        let slider_distance = last.lazy_travel_distance + curr.lazy_jump_distance;
        curr_velocity = mmax(curr_velocity, slider_distance / curr.adjusted_delta_time);
    }

    let prev_distance = if with_slider_travel_distance { last.lazy_jump_distance } else { last.jump_distance };
    let prev_velocity = prev_distance / last.adjusted_delta_time;

    let mut snap_difficulty = curr_velocity; // Start difficulty with regular velocity.

    // Penalize angle repetition.
    snap_difficulty *= shared.vector_angle_repetition;

    if let (Some(_curr_angle), Some(_last_angle)) = (curr.angle, last.angle) {
        // Rewarding angles, take the smaller velocity as base.
        let velocity_influence = mmin(curr_velocity, prev_velocity);

        let mut acute_angle_bonus = 0.0;

        // If rhythms are the same.
        if mmax(curr.adjusted_delta_time, last.adjusted_delta_time) < 1.25 * mmin(curr.adjusted_delta_time, last.adjusted_delta_time) {
            acute_angle_bonus = shared.angle_acuteness_curr;

            // Penalize angle repetition. It is important to do it _before_ multiplying by anything because we compare raw acuteness here
            acute_angle_bonus *= shared.acute_penalty;

            // Apply acute angle bonus for BPM above 300 1/2 and distance more than one diameter
            acute_angle_bonus *= velocity_influence * shared.bpm_smoother * smootherstep(curr_distance, 0.0, diameter * 2.0);
        }

        let mut wide_angle_bonus = shared.angle_wideness_curr;

        // Penalize angle repetition. It is important to do it _before_ multiplying by velocity because we compare raw wideness here
        wide_angle_bonus *= shared.wide_penalty;

        // Rescaling velocity for the wide angle bonus
        const WIDE_ANGLE_TIME_SCALE: f64 = 1.45;
        let mut wide_angle_curr_velocity = curr_distance / pow(curr.adjusted_delta_time, WIDE_ANGLE_TIME_SCALE);
        let wide_angle_prev_velocity = prev_distance / pow(last.adjusted_delta_time, WIDE_ANGLE_TIME_SCALE);

        if o.base(last_i).as_slider().is_some() && with_slider_travel_distance {
            let slider_distance = last.lazy_travel_distance + curr.lazy_jump_distance;
            wide_angle_curr_velocity = mmax(wide_angle_curr_velocity, slider_distance / pow(curr.adjusted_delta_time, WIDE_ANGLE_TIME_SCALE));
        }

        wide_angle_bonus *= mmin(wide_angle_curr_velocity, wide_angle_prev_velocity);

        if let Some(l2) = last2 {
            // If objects just go back and forth through a middle point - don't give as much wide bonus
            let distance: f32 = (o.base(l2).stacked_position() - o.base(last_i).stacked_position()).length();
            if distance < 1.0 {
                wide_angle_bonus *= 1.0 - 0.55 * (1.0 - distance as f64);
            }
        }

        // Add in acute angle bonus or wide angle bonus, whichever is larger.
        snap_difficulty += mmax(acute_angle_bonus * ACUTE_ANGLE_MULTIPLIER, wide_angle_bonus * WIDE_ANGLE_MULTIPLIER);

        // Apply wiggle bonus for jumps that are [radius, 3*diameter] in distance, with < 110 angle
        let wiggle_bonus = velocity_influence
            * smootherstep(curr_distance, radius, diameter)
            * pow(reverse_lerp(curr_distance, diameter * 3.0, diameter), 1.8)
            * shared.wiggle_curr_smoother
            * smootherstep(prev_distance, radius, diameter)
            * pow(reverse_lerp(prev_distance, diameter * 3.0, diameter), 1.8)
            * shared.wiggle_last_smoother;

        snap_difficulty += wiggle_bonus * WIGGLE_MULTIPLIER;
    }

    if mmax(prev_velocity, curr_velocity) != 0.0 {
        if with_slider_travel_distance {
            // We want to use just the object jump without slider velocity when awarding differences
            curr_velocity = curr_distance / curr.adjusted_delta_time;
        }

        // Scale with ratio of difference compared to 0.5 * max dist.
        let dist_ratio = smoothstep((prev_velocity - curr_velocity).abs() / mmax(prev_velocity, curr_velocity), 0.0, 1.0);

        // Reward for % distance up to 125 / strainTime for overlaps where velocity is still changing.
        let overlap_velocity_buff = mmin(diameter * 1.25 / mmin(curr.adjusted_delta_time, last.adjusted_delta_time), (prev_velocity - curr_velocity).abs());

        let mut velocity_change_bonus = overlap_velocity_buff * dist_ratio;

        // Penalize for rhythm changes.
        velocity_change_bonus *= powi(mmin(curr.adjusted_delta_time, last.adjusted_delta_time) / mmax(curr.adjusted_delta_time, last.adjusted_delta_time), 2);

        snap_difficulty += velocity_change_bonus * VELOCITY_CHANGE_MULTIPLIER;
    }

    // Reward sliders based on velocity.
    if o.base(i).as_slider().is_some() && with_slider_travel_distance {
        let slider_bonus = curr.travel_distance / curr.travel_time;
        snap_difficulty += (if slider_bonus < 1.0 { slider_bonus } else { pow(slider_bonus, 0.75) }) * SLIDER_MULTIPLIER;
    }

    // Apply high circle size bonus
    snap_difficulty *= shared.small_circle_bonus;

    snap_difficulty *= shared.high_bpm_bonus_snap;

    snap_difficulty
}

fn high_bpm_bonus_snap(ms: f64) -> f64 {
    1.0 / (1.0 - pow(0.03, pow(ms / 1000.0, 0.65)))
}

fn vector_angle_repetition(o: &Objects, current: usize, previous: usize, acuteness_last: Option<f64>) -> f64 {
    let (cur, prev) = (&o.d[current], &o.d[previous]);
    let (Some(curr_angle), Some(last_angle)) = (cur.angle, prev.angle) else { return 1.0 };

    const NOTE_LIMIT: i32 = 6;
    const MAXIMUM_REPETITION_NERF: f64 = 0.15;
    const MAXIMUM_VECTOR_INFLUENCE: f64 = 0.5;

    let mut constant_angle_count = 0.0;

    for index in 0..NOTE_LIMIT {
        let Some(p) = o.prev(current, index as usize) else { break };
        let prev_obj = &o.d[p];

        // Only consider vectors in the same jump section, stopping to change rhythm ruins momentum
        if mmax(cur.adjusted_delta_time, prev_obj.adjusted_delta_time) > 1.1 * mmin(cur.adjusted_delta_time, prev_obj.adjusted_delta_time) {
            break;
        }

        if let (Some(pa), Some(ca)) = (prev_obj.normalised_vector_angle, cur.normalised_vector_angle) {
            let angle_difference = (ca - pa).abs();
            // Refer to this desmos for tuning, constants need to be precise so that values stay within the range of 0 and 1.
            constant_angle_count += (8.0 * mmin(deg_to_rad(11.25), angle_difference)).cos();
        }
    }

    let vector_repetition = powi(mmin(0.5 / constant_angle_count, 1.0), 2);

    let stack_factor = smootherstep(cur.lazy_jump_distance, 0.0, NORMALISED_DIAMETER as f64);

    let angle_difference_adjusted = (2.0 * mmin(deg_to_rad(45.0), (curr_angle - last_angle).abs() * stack_factor)).cos();

    let base_nerf = 1.0 - MAXIMUM_REPETITION_NERF * acuteness_last.unwrap_or_else(|| calc_angle_acuteness(last_angle)) * angle_difference_adjusted;

    powi(base_nerf + (1.0 - base_nerf) * vector_repetition * MAXIMUM_VECTOR_INFLUENCE * stack_factor, 2)
}

fn calculate_overlap_factor(o: &Objects, first: usize, second: usize) -> f64 {
    let object_radius = o.base(first).radius();
    let distance = Vec2::distance(o.base(first).stacked_position(), o.base(second).stacked_position()) as f64;
    (1.0 - powi(mmax(distance - object_radius, 0.0) / object_radius, 2)).clamp(0.0, 1.0)
}

/// lazer: FlowAimEvaluator.EvaluateDifficultyOf
pub fn flow_aim(o: &Objects, i: usize, with_slider_travel_distance: bool, shared: &AimShared) -> f64 {
    let curr = &o.d[i];
    if o.base(i).is_spinner() || i <= 1 {
        return 0.0;
    }
    let last_i = i - 1;
    let last = &o.d[last_i];
    if o.base(last_i).is_spinner() {
        return 0.0;
    }

    const VELOCITY_CHANGE_MULTIPLIER: f64 = 0.52;

    // lazer names this `osuLastLastObj` but reads `Previous(1)`, which is two objects back
    let last_last_i = o.prev(i, 1).expect("index > 1");

    let curr_distance = if with_slider_travel_distance { curr.lazy_jump_distance } else { curr.jump_distance };
    let prev_distance = if with_slider_travel_distance { last.lazy_jump_distance } else { last.jump_distance };

    let mut curr_velocity = curr_distance / curr.adjusted_delta_time;

    if o.base(last_i).as_slider().is_some() && with_slider_travel_distance {
        // If the last object is a slider, then we extend the travel velocity through the slider into the current object.
        let slider_distance = last.lazy_travel_distance + curr.lazy_jump_distance;
        curr_velocity = mmax(curr_velocity, slider_distance / curr.adjusted_delta_time);
    }

    let prev_velocity = prev_distance / last.adjusted_delta_time;

    let mut flow_difficulty = curr_velocity;

    // Apply high circle size bonus to the base velocity.
    // We use reduced CS bonus here because the bonus was made for an evaluator with a different d/t scaling
    flow_difficulty *= shared.small_circle_bonus.sqrt();

    // Rhythm changes are harder to flow
    flow_difficulty *= 1.0
        + mmin(
            0.25,
            powi((mmax(curr.adjusted_delta_time, last.adjusted_delta_time) - mmin(curr.adjusted_delta_time, last.adjusted_delta_time)) / 50.0, 4),
        );

    if let (Some(ca), Some(la)) = (curr.angle, last.angle) {
        let angle_difference = (ca - la).abs();
        let angle_difference_adjusted = (angle_difference / 2.0).sin() * 180.0;
        let angular_velocity = angle_difference_adjusted / (curr.adjusted_delta_time * 0.1);

        // Low angular velocity flow (angles are consistent) is easier to follow than erratic flow
        flow_difficulty *= 0.8 + (angular_velocity / 270.0).sqrt();
    }

    // If all three notes are overlapping - don't reward bonuses as you don't have to do additional movement
    let mut overlapped_notes_weight = 1.0;

    if i > 2 {
        let o1 = calculate_overlap_factor(o, i, last_i);
        let o2 = calculate_overlap_factor(o, i, last_last_i);
        let o3 = calculate_overlap_factor(o, last_i, last_last_i);

        overlapped_notes_weight = 1.0 - o1 * o2 * o3;
    }

    if curr.angle.is_some() {
        // Acute angles are also hard to flow
        flow_difficulty += curr_velocity * shared.angle_acuteness_curr * overlapped_notes_weight;
    }

    if mmax(prev_velocity, curr_velocity) != 0.0 {
        if with_slider_travel_distance {
            curr_velocity = curr_distance / curr.adjusted_delta_time;
        }

        // Scale with ratio of difference compared to 0.5 * max dist.
        let dist_ratio = smoothstep((prev_velocity - curr_velocity).abs() / mmax(prev_velocity, curr_velocity), 0.0, 1.0);

        // Reward for % distance up to 125 / strainTime for overlaps where velocity is still changing.
        let overlap_velocity_buff = mmin(
            NORMALISED_DIAMETER as f64 * 1.25 / mmin(curr.adjusted_delta_time, last.adjusted_delta_time),
            (prev_velocity - curr_velocity).abs(),
        );

        flow_difficulty += overlap_velocity_buff * dist_ratio * overlapped_notes_weight * VELOCITY_CHANGE_MULTIPLIER;
    }

    if o.base(i).as_slider().is_some() && with_slider_travel_distance {
        // Include slider velocity to make velocity more consistent with snap
        flow_difficulty += curr.travel_distance / curr.travel_time;
    }

    // Final velocity is being raised to a power because flow difficulty scales harder with both high distance and time, and we want to account for that
    flow_difficulty = pow(flow_difficulty, 1.45);

    // Reduce difficulty for low spacing since spacing below radius is always to be flowed
    flow_difficulty * smootherstep(curr_distance, 0.0, NORMALISED_RADIUS as f64)
}

// (AgilityEvaluator is part of `aim_shared` above: its value is variant-independent.)

// ---------------------------------------------------------------------------------------------------------------------
// speed
// ---------------------------------------------------------------------------------------------------------------------

/// lazer: SpeedEvaluator.EvaluateDifficultyOf
pub fn speed(o: &Objects, i: usize, decay: f64) -> f64 {
    if o.base(i).is_spinner() {
        return 0.0;
    }

    const MIN_SPEED_BONUS: f64 = 200.0; // 200 BPM 1/4th
    const SPEED_BALANCING_FACTOR: f64 = 40.0;

    let curr = &o.d[i];

    let mut strain_time = curr.adjusted_delta_time;
    let double_tap_feasibility = 1.0 - curr.double_tap_feasibility(o.next(i, 0).map(|n| &o.d[n]));

    // Cap deltatime to the OD 300 hitwindow.
    // 0.93 is derived from making sure 260bpm OD8 streams aren't nerfed harshly, whilst 0.92 limits the effect of the cap.
    strain_time /= ((strain_time / curr.hit_window_great) / 0.93).clamp(0.92, 1.0);

    // speedBonus will be 0.0 for BPM < 200
    let mut speed_bonus = 0.0;

    // Add additional scaling bonus for streams/bursts higher than 200bpm
    if milliseconds_to_bpm(strain_time, 4) > MIN_SPEED_BONUS {
        speed_bonus = 0.75 * powi((bpm_to_milliseconds(MIN_SPEED_BONUS, 4) - strain_time) / SPEED_BALANCING_FACTOR, 2);
    }

    // Base difficulty with all bonuses
    let mut speed_difficulty = (1.0 + speed_bonus) * 1000.0 / strain_time;

    speed_difficulty *= 1.0 / (1.0 - decay);

    // Apply penalty if there's doubletappable doubles
    speed_difficulty * double_tap_feasibility
}

/// An island is a group of consecutive objects with the same delta time (lazer: RhythmEvaluator.Island, a class: the
/// islands live in an arena and are referred to by index).
#[derive(Clone, Copy)]
struct Island {
    delta: i32,
    delta_count: i32,
    occurrences: i32,
}

impl Island {
    fn new(delta: i32) -> Self {
        Self { delta: delta.max(MIN_DELTA_TIME), delta_count: 1, occurrences: 1 }
    }

    fn add_delta(&mut self, delta: i32) {
        if self.delta == i32::MAX {
            self.delta = delta.max(MIN_DELTA_TIME);
        }
        self.delta_count += 1;
    }

    fn is_similar_polarity(&self, other: &Island, epsilon: f64) -> bool {
        // single delta islands shouldn't be compared
        if self.delta_count <= 1 || other.delta_count <= 1 {
            return false;
        }
        ((self.delta as i64 - other.delta as i64) as f64).abs() < epsilon && self.delta_count % 2 == other.delta_count % 2
    }

    fn almost_equals(&self, other: &Island, epsilon: f64) -> bool {
        ((self.delta as i64 - other.delta as i64) as f64).abs() < epsilon && self.delta_count == other.delta_count
    }
}

fn get_effective_difficulty(delta_difference_ratio: f64) -> f64 {
    const RHYTHM_RATIO_DIFFICULTY_MULTIPLIER: f64 = 26.0;

    // Take only the fractional part of the value since we're only interested in punishing multiples
    let delta_difference_fraction = delta_difference_ratio - delta_difference_ratio.trunc();

    1.0 + RHYTHM_RATIO_DIFFICULTY_MULTIPLIER * mmin(0.5, smoothstep_bell_curve(delta_difference_fraction))
}

/// lazer: RhythmEvaluator.EvaluateDifficultyOf
pub fn rhythm(o: &Objects, i: usize) -> f64 {
    if o.base(i).is_spinner() {
        return 0.0;
    }

    const HISTORY_TIME_MAX: i32 = 5 * 1000; // 5 seconds
    const HISTORY_OBJECTS_MAX: usize = 32;
    const RHYTHM_OVERALL_MULTIPLIER: f64 = 0.95;

    let current = &o.d[i];
    let mut rhythm_complexity_sum = 0.0;

    let delta_difference_epsilon = current.hit_window_great * 0.3;

    // The arena and island list live on the stack: the history loop below runs at most HISTORY_OBJECTS_MAX times and
    // pushes at most a couple of islands per iteration, so 64 slots each are ample (and this runs per object).
    let mut arena: [Island; 64] = [Island::new(i32::MAX); 64];
    let mut arena_len = 2usize;
    let mut island = 0usize;
    let mut previous_island = 1usize;

    let mut islands: [usize; 64] = [0; 64];
    let mut islands_len = 0usize;

    let mut start_difficulty = 0.0; // store the difficulty of the current start of an island to buff for tighter rhythms

    let mut first_delta_switch = false;

    let historical_note_count = i.min(HISTORY_OBJECTS_MAX);

    let mut rhythm_start = 0usize;

    while (rhythm_start as i64) < historical_note_count as i64 - 2 && current.start_time - o.d[o.prev(i, rhythm_start).unwrap()].start_time < HISTORY_TIME_MAX as f64 {
        rhythm_start += 1;
    }

    // `Previous(rhythmStart)` and `Previous(rhythmStart + 1)`; both are only read inside the loop below, which runs when rhythmStart > 0
    let mut prev_obj = o.prev(i, rhythm_start);
    let mut prev_prev_obj = o.prev(i, rhythm_start + 1);

    // we go from the furthest object back to the current one
    for k in (1..=rhythm_start).rev() {
        let curr_i = o.prev(i, k - 1).unwrap();
        let curr_obj = &o.d[curr_i];

        if o.base(curr_i).is_spinner() {
            continue;
        }
        let prev_i = prev_obj.unwrap();
        let prev_o = &o.d[prev_i];
        let prev_prev_o = &o.d[prev_prev_obj.unwrap()];

        // scales note 0 to 1 from history to now
        let time_decay = (HISTORY_TIME_MAX as f64 - (current.start_time - curr_obj.start_time)) / HISTORY_TIME_MAX as f64;
        let note_decay = (historical_note_count - k) as f64 / historical_note_count as f64;

        let curr_historical_decay = mmin(note_decay, time_decay); // either we're limited by time or limited by object count.

        // Use custom cap value to ensure that at this point delta time is actually zero
        const DELTA_MIN_VALUE: f64 = 1e-7;

        let curr_delta = mmax(curr_obj.delta_time, DELTA_MIN_VALUE);
        let prev_delta = mmax(prev_o.delta_time, DELTA_MIN_VALUE);

        let delta_difference = (prev_delta - curr_delta).abs();

        // Make sure to always have the current island initialised - if we don't do it here it will only initialise on the next rhythm change
        if arena[island].delta == i32::MAX {
            arena[arena_len] = Island::new(curr_delta as i32);
            arena_len += 1;
            island = arena_len - 1;
        }

        // calculate how much current delta difference deserves a rhythm bonus
        // this function is meant to reduce rhythm bonus for deltas that are multiples of each other (i.e 100 and 200)
        let delta_difference_ratio = mmax(prev_delta, curr_delta) / mmin(prev_delta, curr_delta);

        // reduce ratio bonus if delta difference is too big
        let difference_multiplier = (2.0 - delta_difference_ratio / 8.0).clamp(0.0, 1.0);

        let window_penalty = ((delta_difference - delta_difference_epsilon) / delta_difference_epsilon).clamp(0.0, 1.0);

        let mut effective_difficulty = get_effective_difficulty(delta_difference_ratio) * window_penalty * difference_multiplier;

        // if previous object is a slider it might be easier to tap since you don't have to do a whole tapping motion
        // while a full deltatime might end up some weird ratio the "unpress->tap" motion might be simple
        // for example a slider-circle-circle pattern should be evaluated as a regular triple and not as a single->double
        if o.base(prev_i).as_slider().is_some() {
            let slider_lazy_end_delta = curr_obj.minimum_jump_time;
            let slider_lazy_delta_difference_ratio = mmax(slider_lazy_end_delta, curr_delta) / mmin(slider_lazy_end_delta, curr_delta);

            let slider_real_end_delta = curr_obj.last_object_end_delta_time;
            let slider_real_delta_difference_ratio = mmax(slider_real_end_delta, curr_delta) / mmin(slider_real_end_delta, curr_delta);

            let slider_effective_difficulty = mmin(
                get_effective_difficulty(slider_lazy_delta_difference_ratio),
                get_effective_difficulty(slider_real_delta_difference_ratio),
            );
            effective_difficulty = mmin(slider_effective_difficulty, effective_difficulty);
        }

        if delta_difference < delta_difference_epsilon {
            // island is still progressing
            arena[island].add_delta(curr_delta as i32);
        }

        if first_delta_switch {
            if delta_difference > delta_difference_epsilon {
                // bpm change is into slider, this is easy acc window
                if o.base(curr_i).as_slider().is_some() {
                    effective_difficulty *= 0.5;
                }

                // repeated island polarity (2 -> 4, 3 -> 5)
                if arena[island].is_similar_polarity(&arena[previous_island], delta_difference_epsilon) {
                    effective_difficulty *= 0.5;
                }

                // previous increase happened a note ago, 1/1->1/2-1/4, dont want to buff this.
                if mmax(prev_prev_o.delta_time, DELTA_MIN_VALUE) > prev_delta + delta_difference_epsilon && prev_delta > curr_delta + delta_difference_epsilon {
                    effective_difficulty *= 0.125;
                }

                // repeated island size (ex: triplet -> triplet)
                if arena[previous_island].delta_count == arena[island].delta_count {
                    effective_difficulty *= 0.5;
                }

                let is_speeding_up = prev_delta > curr_delta + delta_difference_epsilon;

                if is_speeding_up {
                    effective_difficulty *= 0.65;
                }

                let mut found = false;

                for &existing in &islands[..islands_len] {
                    if arena[existing].almost_equals(&arena[island], delta_difference_epsilon) {
                        // only increase island occurrences if they're going one after another
                        if arena[previous_island].almost_equals(&arena[island], delta_difference_epsilon) {
                            arena[existing].occurrences += 1;
                        }

                        // repeated island (ex: triplet -> triplet)
                        let power = logistic(arena[island].delta as f64, 58.33, 0.24, 2.75);
                        let occ = arena[existing].occurrences as f64;
                        effective_difficulty *= mmin(3.0 / occ, pow(1.0 / occ, power));

                        found = true;
                        break;
                    }
                }

                if !found && arena[island].delta_count > 0 {
                    islands[islands_len] = island;
                    islands_len += 1;
                }

                // scale down the difficulty if the object is double-tappable
                effective_difficulty *= 1.0 - prev_o.double_tap_feasibility(Some(curr_obj)) * 0.75;

                if arena[island].delta_count > 1 {
                    rhythm_complexity_sum += (effective_difficulty * start_difficulty).sqrt() * curr_historical_decay;
                } else {
                    // constant difficulty for single-note islands
                    rhythm_complexity_sum += 0.7 * curr_historical_decay;
                }

                start_difficulty = effective_difficulty;

                if prev_delta + delta_difference_epsilon < curr_delta {
                    // we're slowing down, stop counting
                    first_delta_switch = false; // if we're speeding up, this stays true and we keep counting island size.
                }

                previous_island = island;
                arena[arena_len] = Island::new(curr_delta as i32);
                arena_len += 1;
                island = arena_len - 1;
            }
        } else if prev_delta > curr_delta + delta_difference_epsilon {
            // we're speeding up
            // Begin counting island until we change speed again.
            first_delta_switch = true;

            // bpm change is into slider, this is easy acc window
            if o.base(curr_i).as_slider().is_some() {
                effective_difficulty *= 0.6;
            }

            // bpm change was from a slider, this is easier typically than circle -> circle
            // unintentional side effect is that bursts with kicksliders at the ends might have lower difficulty than bursts without sliders
            if o.base(prev_i).as_slider().is_some() {
                effective_difficulty *= 0.6;
            }

            start_difficulty = effective_difficulty;

            arena[arena_len] = Island::new(curr_delta as i32);
            arena_len += 1;
            island = arena_len - 1;
        }

        prev_prev_obj = prev_obj;
        prev_obj = Some(curr_i);
    }

    // If the current island is long we don't want the sum to have as big of an effect
    rhythm_complexity_sum *= reverse_lerp(arena[island].delta_count as f64, 22.0, 3.0);

    // produces multiplier that can be applied to strain. range [1, infinity) (not really though)
    (4.0 + rhythm_complexity_sum * RHYTHM_OVERALL_MULTIPLIER).sqrt() / 2.0
}

// ---------------------------------------------------------------------------------------------------------------------
// reading
// ---------------------------------------------------------------------------------------------------------------------

const READING_WINDOW_SIZE: f64 = 3000.0; // 3 seconds
const DISTANCE_INFLUENCE_THRESHOLD: f64 = NORMALISED_DIAMETER as f64 * 1.5; // 1.5 circles distance between centers

/// lazer: ReadingEvaluator.EvaluateDifficultyOf
pub fn reading(o: &Objects, i: usize, hidden: bool, decay: f64) -> f64 {
    if o.base(i).is_spinner() || i == 0 {
        return 0.0;
    }

    let curr = &o.d[i];
    let next_obj = o.next(i, 0);

    // Only allow velocity to buff
    let velocity = mmax(1.0, curr.lazy_jump_distance / curr.adjusted_delta_time);

    let current_visible_object_density = retrieve_current_visible_object_density(o, i);
    let past_object_difficulty_influence = get_past_object_difficulty_influence(o, i);

    let constant_angle_nerf_factor = get_constant_angle_nerf_factor(o, i);

    let note_density_difficulty =
        calculate_density_difficulty(o, next_obj, velocity, constant_angle_nerf_factor, past_object_difficulty_influence, current_visible_object_density);

    let hidden_difficulty = if hidden {
        calculate_hidden_difficulty(o, i, past_object_difficulty_influence, current_visible_object_density, velocity, constant_angle_nerf_factor)
    } else {
        0.0
    };

    let preempt_difficulty = calculate_preempt_difficulty(velocity, constant_angle_nerf_factor, o.preempt(i));

    let mut reading_difficulty = norm(1.5, &[preempt_difficulty, hidden_difficulty, note_density_difficulty]);

    // Having less time to process information is harder
    reading_difficulty *= 1.0 / (1.0 - decay);

    reading_difficulty
}

fn calculate_density_difficulty(
    o: &Objects,
    next_obj: Option<usize>,
    velocity: f64,
    constant_angle_nerf_factor: f64,
    past_object_difficulty_influence: f64,
    current_visible_object_density: f64,
) -> f64 {
    const DENSITY_MULTIPLIER: f64 = 2.4;
    const DENSITY_DIFFICULTY_BASE: f64 = 2.5;

    // Consider future densities too because it can make the path the cursor takes less clear
    let mut future_object_difficulty_influence = current_visible_object_density.sqrt();

    if let Some(n) = next_obj {
        // Reduce difficulty if movement to next object is small
        future_object_difficulty_influence *= smootherstep(o.d[n].lazy_jump_distance, 15.0, DISTANCE_INFLUENCE_THRESHOLD);
    }

    // Value higher note densities exponentially
    let mut note_density_difficulty = pow(past_object_difficulty_influence + future_object_difficulty_influence, 1.7) * 0.4 * constant_angle_nerf_factor * velocity;

    // Award only denser than average maps.
    note_density_difficulty = mmax(0.0, note_density_difficulty - DENSITY_DIFFICULTY_BASE);

    // Apply a soft cap to general density reading to account for partial memorization
    pow(note_density_difficulty, 0.45) * DENSITY_MULTIPLIER
}

fn calculate_preempt_difficulty(velocity: f64, constant_angle_nerf_factor: f64, preempt: f64) -> f64 {
    const PREEMPT_BALANCING_FACTOR: f64 = 140000.0;
    const PREEMPT_STARTING_POINT: f64 = 500.0; // AR 9.66 in milliseconds

    // Arbitrary curve for the base value preempt difficulty should have as approach rate increases.
    let mut preempt_difficulty = pow((PREEMPT_STARTING_POINT - preempt + (preempt - PREEMPT_STARTING_POINT).abs()) / 2.0, 2.5) / PREEMPT_BALANCING_FACTOR;

    preempt_difficulty *= constant_angle_nerf_factor * velocity;

    preempt_difficulty
}

fn calculate_hidden_difficulty(
    o: &Objects,
    i: usize,
    past_object_difficulty_influence: f64,
    current_visible_object_density: f64,
    velocity: f64,
    constant_angle_nerf_factor: f64,
) -> f64 {
    const HIDDEN_MULTIPLIER: f64 = 0.28;

    let curr = &o.d[i];

    // Higher preempt means that time spent invisible is higher too, we want to reward that
    let preempt_factor = pow(o.preempt(i), 2.2) * 0.01;

    // Account for both past and current densities
    let density_factor = pow(current_visible_object_density + past_object_difficulty_influence, 3.3) * 3.0;

    let mut hidden_difficulty = (preempt_factor + density_factor) * constant_angle_nerf_factor * velocity * 0.01;

    // Apply a soft cap to general HD reading to account for partial memorization
    hidden_difficulty = pow(hidden_difficulty, 0.4) * HIDDEN_MULTIPLIER;

    let previous = i - 1;

    // Buff perfect stacks only if current note is completely invisible at the time you click the previous note.
    if curr.lazy_jump_distance == 0.0 && o.opacity_at(i, o.base(previous).start_time, true) == 0.0 && o.d[previous].start_time > curr.start_time - o.preempt(i) {
        // Perfect stacks are harder the less time between notes
        hidden_difficulty += HIDDEN_MULTIPLIER * 2500.0 / pow(curr.adjusted_delta_time, 1.5);
    }

    hidden_difficulty
}

fn get_past_object_difficulty_influence(o: &Objects, curr: usize) -> f64 {
    let mut influence = 0.0;
    let c = &o.d[curr];

    // the objects visible on screen at the point in time the current object becomes visible
    for k in 0..curr {
        let l = o.prev(curr, k).unwrap();
        let loop_obj = &o.d[l];
        if c.start_time - loop_obj.start_time > READING_WINDOW_SIZE
            || loop_obj.start_time < c.start_time - o.preempt(curr) // Current object not visible at the time object needs to be clicked
        {
            break;
        }

        let mut loop_difficulty = o.opacity_at(curr, o.base(l).start_time, false);

        // When aiming an object small distances mean previous objects may be cheesed, so it doesn't matter whether they were arranged confusingly.
        loop_difficulty *= smootherstep(loop_obj.lazy_jump_distance, 15.0, DISTANCE_INFLUENCE_THRESHOLD);

        // Account less for objects close to the max reading window
        let time_between_curr_and_loop_obj = c.start_time - loop_obj.start_time;
        let time_nerf_factor = get_time_nerf_factor(time_between_curr_and_loop_obj);

        loop_difficulty *= time_nerf_factor;
        influence += loop_difficulty;
    }

    influence
}

fn retrieve_current_visible_object_density(o: &Objects, current: usize) -> f64 {
    let mut visible_object_count = 0.0;
    let c = &o.d[current];

    let mut hit_object = o.next(current, 0);

    while let Some(h) = hit_object {
        let ho = &o.d[h];
        if ho.start_time - c.start_time > READING_WINDOW_SIZE
            || c.start_time < ho.start_time - o.preempt(h) // Object not visible at the time current object needs to be clicked.
        {
            break;
        }

        let time_between_curr_and_loop_obj = ho.start_time - c.start_time;
        let time_nerf_factor = get_time_nerf_factor(time_between_curr_and_loop_obj);

        visible_object_count += o.opacity_at(h, o.base(current).start_time, false) * time_nerf_factor;

        hit_object = o.next(h, 0);
    }

    visible_object_count
}

fn get_constant_angle_nerf_factor(o: &Objects, current: usize) -> f64 {
    const MINIMUM_ANGLE_RELEVANCY_TIME: f64 = 2000.0; // 2 seconds
    const MAXIMUM_ANGLE_RELEVANCY_TIME: f64 = 200.0;

    let cur = &o.d[current];
    let mut constant_angle_count = 0.0;
    let mut index = 0usize;
    let mut current_time_gap = 0.0;

    let mut loop_obj_prev0 = current;
    let mut loop_obj_prev1: Option<usize> = None;
    let mut loop_obj_prev2: Option<usize> = None;

    while current_time_gap < MINIMUM_ANGLE_RELEVANCY_TIME {
        let Some(l) = o.prev(current, index) else { break };
        let loop_obj = &o.d[l];

        // Account less for objects that are close to the time limit.
        let long_interval_factor = 1.0 - reverse_lerp(loop_obj.adjusted_delta_time, MAXIMUM_ANGLE_RELEVANCY_TIME, MINIMUM_ANGLE_RELEVANCY_TIME);

        if let (Some(loop_angle), Some(cur_angle)) = (loop_obj.angle, cur.angle) {
            let angle_difference = (cur_angle - loop_angle).abs();
            let mut angle_difference_alternating = std::f64::consts::PI;

            let p0_angle = o.d[loop_obj_prev0].angle;
            let p1_angle = loop_obj_prev1.and_then(|k| o.d[k].angle);
            let p2_angle = loop_obj_prev2.and_then(|k| o.d[k].angle);

            if let (Some(a0), Some(a1), Some(a2)) = (p0_angle, p1_angle, p2_angle) {
                angle_difference_alternating = (a1 - loop_angle).abs();
                angle_difference_alternating += (a2 - a0).abs();

                let mut weight = 1.0;

                // Be sure that one of the angles is very sharp, when other is wide
                weight *= reverse_lerp(mmin(loop_angle, a0) * 180.0 / std::f64::consts::PI, 20.0, 5.0);
                weight *= reverse_lerp(mmax(loop_angle, a0) * 180.0 / std::f64::consts::PI, 60.0, 120.0);

                // Lerp between max angle difference and rescaled alternating difference, with more harsh scaling compared to normal difference
                angle_difference_alternating = lerp_net(std::f64::consts::PI, 0.1 * angle_difference_alternating, weight);
            }

            let stack_factor = smootherstep(loop_obj.lazy_jump_distance, 0.0, NORMALISED_RADIUS as f64);

            constant_angle_count +=
                (3.0 * mmin(deg_to_rad(30.0), mmin(angle_difference, angle_difference_alternating) * stack_factor)).cos() * long_interval_factor;
        }

        current_time_gap = cur.start_time - loop_obj.start_time;
        index += 1;

        loop_obj_prev2 = loop_obj_prev1;
        loop_obj_prev1 = Some(loop_obj_prev0);
        loop_obj_prev0 = l;
    }

    (2.0 / constant_angle_count).clamp(0.2, 1.0)
}

fn get_time_nerf_factor(delta_time: f64) -> f64 {
    (2.0 - delta_time / (READING_WINDOW_SIZE / 2.0)).clamp(0.0, 1.0)
}

// ---------------------------------------------------------------------------------------------------------------------
// flashlight
// ---------------------------------------------------------------------------------------------------------------------

/// lazer: FlashlightEvaluator.EvaluateDifficultyOf. `hidden`: the Hidden mod is on, `hidden_fades_body`: its "only fade approach
/// circles" setting is off.
pub fn flashlight(o: &Objects, i: usize, hidden: bool, hidden_fades_body: bool) -> f64 {
    if o.base(i).is_spinner() {
        return 0.0;
    }

    const MAX_OPACITY_BONUS: f64 = 0.4;
    const HIDDEN_BONUS: f64 = 0.2;

    const MIN_VELOCITY: f64 = 0.5;
    const SLIDER_MULTIPLIER: f64 = 1.3;

    const MIN_ANGLE_MULTIPLIER: f64 = 0.2;

    let current = &o.d[i];
    let osu_hit_object = o.base(i);

    let scaling_factor = 52.0 / osu_hit_object.radius();
    let mut small_dist_nerf = 1.0;
    let mut cumulative_strain_time = 0.0;

    let mut flashlight_difficulty = 0.0;

    let mut last_obj = i;

    let mut angle_repeat_count = 0.0;

    // This is iterating backwards in time from the current object.
    for k in 0..i.min(10) {
        let ci = o.prev(i, k).unwrap();
        let current_obj = &o.d[ci];
        let current_hit_object = o.base(ci);

        cumulative_strain_time += o.d[last_obj].adjusted_delta_time;

        if !current_hit_object.is_spinner() {
            let jump_distance = (osu_hit_object.stacked_position() - current_hit_object.stacked_end_position()).length() as f64;

            // We want to nerf objects that can be easily seen within the Flashlight circle radius.
            if k == 0 {
                small_dist_nerf = mmin(1.0, jump_distance / 75.0);
            }

            // We also want to nerf stacks so that only the first object of the stack is accounted for.
            let stack_nerf = mmin(1.0, (current_obj.lazy_jump_distance / scaling_factor) / 25.0);

            // Bonus based on how visible the object is.
            let opacity_bonus = 1.0 + MAX_OPACITY_BONUS * (1.0 - o.opacity_at(i, current_hit_object.start_time, hidden && hidden_fades_body));

            flashlight_difficulty += stack_nerf * opacity_bonus * scaling_factor * jump_distance / cumulative_strain_time;

            if let (Some(ca), Some(oa)) = (current_obj.angle, current.angle) {
                // Objects further back in time should count less for the nerf.
                if (ca - oa).abs() < 0.02 {
                    angle_repeat_count += mmax(1.0 - 0.1 * k as f64, 0.0);
                }
            }
        }

        last_obj = ci;
    }

    flashlight_difficulty = powi(small_dist_nerf * flashlight_difficulty, 2);

    // Additional bonus for Hidden due to there being no approach circles.
    if hidden {
        flashlight_difficulty *= 1.0 + HIDDEN_BONUS;
    }

    // Nerf patterns with repeated angles.
    flashlight_difficulty *= MIN_ANGLE_MULTIPLIER + (1.0 - MIN_ANGLE_MULTIPLIER) / (angle_repeat_count + 1.0);

    let mut slider_bonus = 0.0;

    if let Some(slider) = osu_hit_object.as_slider() {
        // Invert the scaling factor to determine the true travel distance independent of circle size.
        let pixel_travel_distance = current.lazy_travel_distance / scaling_factor;

        // Reward sliders based on velocity.
        slider_bonus = pow(mmax(0.0, pixel_travel_distance / current.travel_time - MIN_VELOCITY), 0.5);

        // Longer sliders require more memorisation.
        slider_bonus *= pixel_travel_distance;

        // Nerf sliders with repeats, as less memorisation is required.
        if slider.repeat_count > 0 {
            slider_bonus /= (slider.repeat_count + 1) as f64;
        }
    }

    flashlight_difficulty += slider_bonus * SLIDER_MULTIPLIER;

    flashlight_difficulty
}
