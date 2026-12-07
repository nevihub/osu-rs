//! The skills: aim, speed, reading and flashlight, with the strain and harmonic summations they sit on.
//!
//! lazer: osu.Game.Rulesets.Osu/Difficulty/Skills/Aim.cs, Speed.cs, Reading.cs, Flashlight.cs
//! lazer: osu.Game/Rulesets/Difficulty/Skills/Skill.cs, StrainSkill.cs, VariableLengthStrainSkill.cs, HarmonicSkill.cs (ported, MIT)

use super::eval;
use super::object::Objects;
use super::util::*;
use super::DiffMods;

/// The mods the skills look at (lazer: `Skill.Mods`).
#[derive(Clone, Copy)]
struct SkillMods {
    relax: bool,
    autopilot: bool,
    touch_device: bool,
    magnetised: Option<f32>,
    deflate: Option<f32>,
}

impl SkillMods {
    fn of(m: &DiffMods) -> Self {
        Self { relax: m.relax, autopilot: m.autopilot, touch_device: m.touch_device, magnetised: m.magnetised, deflate: m.deflate }
    }
}

// ---------------------------------------------------------------------------------------------------------------------
// Aim (VariableLengthStrainSkill)
// ---------------------------------------------------------------------------------------------------------------------

/// lazer: VariableLengthStrainSkill.StrainPeak. `section_length` is rounded the way `Math.Round` does (half to even).
#[derive(Clone, Copy, PartialEq, Debug)]
struct StrainPeak {
    value: f64,
    section_length: f64,
}

impl StrainPeak {
    fn new(value: f64, section_length: f64) -> Self {
        Self { value, section_length: section_length.round_ties_even() }
    }

    /// `CompareTo`: reverse sort, highest is first.
    fn compare_to(&self, other: &StrainPeak) -> std::cmp::Ordering {
        // `other.Value.CompareTo(Value)`; NaN sorts before everything in .NET
        compare_f64(other.value, self.value)
    }
}

/// .NET `double.CompareTo`: NaN is smaller than every number and equal to itself.
fn compare_f64(a: f64, b: f64) -> std::cmp::Ordering {
    use std::cmp::Ordering::*;
    if a < b {
        Less
    } else if a > b {
        Greater
    } else if a == b {
        Equal
    } else if a.is_nan() {
        if b.is_nan() { Equal } else { Less }
    } else {
        Greater
    }
}

/// `List<StrainPeak>.AddInPlace`: `BinarySearch` (the .NET algorithm, so equal values land where lazer puts them), then `Insert`.
fn add_in_place(list: &mut Vec<StrainPeak>, item: StrainPeak) {
    let (mut lo, mut hi) = (0isize, list.len() as isize - 1);
    let mut found = None;
    while lo <= hi {
        let i = lo + ((hi - lo) >> 1);
        match list[i as usize].compare_to(&item) {
            std::cmp::Ordering::Equal => {
                found = Some(i as usize);
                break;
            }
            std::cmp::Ordering::Less => lo = i + 1,
            std::cmp::Ordering::Greater => hi = i - 1,
        }
    }
    list.insert(found.unwrap_or(lo as usize), item);
}

pub struct Aim {
    pub include_sliders: bool,
    mods: SkillMods,
    /// lazer: Skill.ObjectDifficulties
    pub object_difficulties: Vec<f64>,
    slider_strains: Vec<f64>,
    current_strain: f64,
    // VariableLengthStrainSkill
    decay_weight: f64,
    max_section_length: i32,
    current_section_peak: f64,
    current_section_begin: f64,
    current_section_end: f64,
    max_stored_length: f64,
    strain_peaks: Vec<StrainPeak>,
    total_length: f64,
    queued_strains: Vec<(f64, f64)>,
    final_peak: Option<StrainPeak>,
}

impl Aim {
    pub fn new(include_sliders: bool, mods: &DiffMods) -> Self {
        let decay_weight = 0.9;
        Self {
            include_sliders,
            mods: SkillMods::of(mods),
            object_difficulties: Vec::new(),
            slider_strains: Vec::new(),
            current_strain: 0.0,
            decay_weight,
            max_section_length: 400,
            current_section_peak: 0.0,
            current_section_begin: 0.0,
            current_section_end: 0.0,
            max_stored_length: 11.0 / (1.0 - decay_weight),
            strain_peaks: Vec::new(),
            total_length: 0.0,
            queued_strains: Vec::new(),
            final_peak: None,
        }
    }

    fn strain_decay(ms: f64) -> f64 {
        pow(0.2, ms / 1000.0)
    }

    fn calculate_initial_strain(&self, o: &Objects, time: f64, current: usize) -> f64 {
        self.current_strain * Self::strain_decay(time - o.d[current - 1].start_time)
    }

    fn strain_value_at(&mut self, o: &Objects, current: usize) -> f64 {
        if self.mods.autopilot {
            return 0.0;
        }

        let decay = Self::strain_decay(o.d[current].adjusted_delta_time);

        self.current_strain *= decay;
        self.current_strain += self.calculate_adjusted_difficulty(o, current) * (1.0 - decay);

        if o.base(current).as_slider().is_some() {
            self.slider_strains.push(self.current_strain);
        }

        self.current_strain
    }

    fn calculate_adjusted_difficulty(&self, o: &Objects, current: usize) -> f64 {
        const SKILL_MULTIPLIER_SNAP: f64 = 70.9;
        const SKILL_MULTIPLIER_AGILITY: f64 = 2.35;
        const SKILL_MULTIPLIER_FLOW: f64 = 242.0;

        let snap_difficulty = eval::snap_aim(o, current, self.include_sliders) * SKILL_MULTIPLIER_SNAP;
        let agility_difficulty = eval::agility(o, current) * SKILL_MULTIPLIER_AGILITY;
        let flow_difficulty = eval::flow_aim(o, current, self.include_sliders) * SKILL_MULTIPLIER_FLOW;

        let mut total_difficulty = self.calculate_total_value(snap_difficulty, agility_difficulty, flow_difficulty);

        if let Some(strength) = self.mods.magnetised {
            total_difficulty *= 1.0 - f64::from(strength);
        }

        total_difficulty *= 0.985 + powi(mmax(0.0, o.d[current].overall_difficulty()), 2) / 4000.0;

        total_difficulty
    }

    fn calculate_total_value(&self, mut snap_difficulty: f64, agility_difficulty: f64, mut flow_difficulty: f64) -> f64 {
        const SKILL_MULTIPLIER_TOTAL: f64 = 1.12;
        const COMBINED_SNAP_NORM_EXPONENT: f64 = 1.2;

        // We compare flow to combined snap and agility because snap by itself doesn't have enough difficulty to be above flow on streams
        let mut combined_snap_difficulty = norm(COMBINED_SNAP_NORM_EXPONENT, &[snap_difficulty, agility_difficulty]);

        let p_snap = Self::calculate_snap_flow_probability(flow_difficulty / combined_snap_difficulty);
        let p_flow = 1.0 - p_snap;

        if self.mods.touch_device {
            // we don't adjust agility here since agility represents TD difficulty in a decent enough way
            snap_difficulty = pow(snap_difficulty, 0.89);
            combined_snap_difficulty = norm(COMBINED_SNAP_NORM_EXPONENT, &[snap_difficulty, agility_difficulty]);
        }

        if self.mods.relax {
            combined_snap_difficulty *= 0.75;
            flow_difficulty *= 0.6;
        }

        let total_difficulty = combined_snap_difficulty * p_snap + flow_difficulty * p_flow;

        total_difficulty * SKILL_MULTIPLIER_TOTAL
    }

    /// A function that turns the ratio of snap : flow into the probability of snapping/flowing.
    fn calculate_snap_flow_probability(ratio: f64) -> f64 {
        const K: f64 = 7.27;

        if ratio == 0.0 {
            return 0.0;
        }
        if ratio.is_nan() {
            return 1.0;
        }

        logistic_exp(-K * ratio.ln())
    }

    /// lazer: Skill.Process + VariableLengthStrainSkill.ProcessInternal
    pub fn process(&mut self, o: &Objects, current: usize) {
        let v = self.process_internal(o, current);
        self.object_difficulties.push(v);
    }

    fn process_internal(&mut self, o: &Objects, current: usize) -> f64 {
        let cur_start = o.d[current].start_time;

        // If we're on the first object, set up the first section to end `MaxSectionLength` after it.
        if current == 0 {
            self.current_section_begin = cur_start;
            self.current_section_end = self.current_section_begin + self.max_section_length as f64;

            // No work is required for first object after calculating difficulty
            self.current_section_peak = self.strain_value_at(o, current);
            return self.current_section_peak;
        }

        self.backfill_peaks(o, current);

        let current_strain = self.strain_value_at(o, current);

        // If the current strain is larger than the current peak, begin a new peak
        // Otherwise, add the current strain to the queue
        if current_strain > self.current_section_peak {
            // Clear the queue since none of the strains inside of it will be contributing to the difficulty.
            self.queued_strains.clear();

            // End the current section with the new peak
            self.save_current_peak(cur_start - self.current_section_begin);

            // Set up the new section to start at the current object with the current strain
            self.current_section_begin = cur_start;
            self.current_section_end = self.current_section_begin + self.max_section_length as f64;
            self.current_section_peak = current_strain;
        } else {
            // Empty the queue of smaller elements as they won't be relevant to difficulty
            while let Some(&(strain, _)) = self.queued_strains.last() {
                if strain < current_strain {
                    self.queued_strains.pop();
                } else {
                    break;
                }
            }

            self.queued_strains.push((current_strain, cur_start));
        }

        current_strain
    }

    fn backfill_peaks(&mut self, o: &Objects, current: usize) {
        let cur_start = o.d[current].start_time;
        while cur_start > self.current_section_end {
            // Save the current peak, marking the end of the section.
            self.save_current_peak(self.current_section_end - self.current_section_begin);
            self.current_section_begin = self.current_section_end;

            // If we have any strains queued, then we will use those until the object falls into the new section.
            if !self.queued_strains.is_empty() {
                let (strain, start_time) = self.queued_strains.remove(0);

                // We want the section to end `MaxSectionLength` after the strain we're using as an influence.
                self.current_section_end = start_time + self.max_section_length as f64;
                self.current_section_peak = self.calculate_initial_strain(o, self.current_section_begin, current);

                // Only use the queued strain if it contributes more difficulty.
                self.current_section_peak = mmax(self.current_section_peak, strain);
            } else {
                // We don't have any prior strains to take as a reference, so end the new section `MaxSectionLength` after it starts.
                self.current_section_end = self.current_section_begin + self.max_section_length as f64;
                self.current_section_peak = self.calculate_initial_strain(o, self.current_section_begin, current);
            }
        }
    }

    fn save_current_peak(&mut self, section_length: f64) {
        if let Some(fp) = self.final_peak.take()
            && let Some(pos) = self.strain_peaks.iter().position(|p| *p == fp)
        {
            self.strain_peaks.remove(pos);
        }

        let peak = StrainPeak::new(self.current_section_peak, section_length);

        add_in_place(&mut self.strain_peaks, peak);
        self.total_length += section_length;

        // Remove from the back of our strain peaks if there's any which are too deep to contribute to difficulty.
        while self.total_length > self.max_stored_length * self.max_section_length as f64 {
            let last = self.strain_peaks.pop().expect("the stored length is positive");
            self.total_length -= last.section_length;
        }
    }

    /// lazer: GetCurrentStrainPeaks (adds the unfinished section once).
    fn current_strain_peaks(&mut self) -> &[StrainPeak] {
        if self.final_peak.is_none() {
            let fp = StrainPeak::new(self.current_section_peak, self.current_section_end - self.current_section_begin);
            self.final_peak = Some(fp);
            add_in_place(&mut self.strain_peaks, fp);
        }
        &self.strain_peaks
    }

    /// lazer: VariableLengthStrainSkill.CountTopWeightedStrains
    pub fn count_top_weighted_strains(&self, difficulty_value: f64) -> f64 {
        if self.object_difficulties.is_empty() {
            return 0.0;
        }

        // What would the top strain be if all strain values were identical
        let consistent_top_strain = difficulty_value * (1.0 - self.decay_weight);

        if consistent_top_strain == 0.0 {
            return self.object_difficulties.len() as f64;
        }

        // Use a weighted sum of all strains. Constants are arbitrary and give nice values
        let mut sum = 0.0;
        for &s in &self.object_difficulties {
            sum += logistic(s / consistent_top_strain, 0.88, 10.0, 1.1);
        }
        sum
    }

    /// lazer: Aim.CountTopWeightedSliders
    pub fn count_top_weighted_sliders(&self, difficulty_value: f64) -> f64 {
        if self.slider_strains.is_empty() {
            return 0.0;
        }
        // What would the top strain be if all strain values were identical
        let consistent_top_strain = difficulty_value * (1.0 - self.decay_weight);
        if consistent_top_strain == 0.0 {
            return 0.0;
        }
        let mut sum = 0.0;
        for &s in &self.slider_strains {
            sum += logistic(s / consistent_top_strain, 0.88, 10.0, 1.1);
        }
        sum
    }

    /// lazer: Aim.GetDifficultSliders
    pub fn get_difficult_sliders(&self) -> f64 {
        if self.slider_strains.is_empty() {
            return 0.0;
        }

        let max_slider_strain = self.slider_strains.iter().copied().fold(f64::NEG_INFINITY, mmax);

        if max_slider_strain == 0.0 {
            return 0.0;
        }

        let mut sum = 0.0;
        for &s in &self.slider_strains {
            sum += logistic(s / max_slider_strain, 0.5, 12.0, 1.0);
        }
        sum
    }

    /// lazer: Aim.DifficultyValue
    pub fn difficulty_value(&mut self) -> f64 {
        let mut difficulty = 0.0;
        let mut time = 0.0;

        let strains = self.reduced_strain_peaks();
        let (decay_weight, max_section_length) = (self.decay_weight, self.max_section_length as f64);

        // Difficulty is a continuous weighted sum of the sorted strains
        for strain in strains {
            // See the comment in lazer's Aim.DifficultyValue for why the weight is this integral of `DecayWeight^x`.
            let start_time = time;
            let end_time = time + strain.section_length / max_section_length;

            let weight = pow(decay_weight, start_time) - pow(decay_weight, end_time);

            difficulty += strain.value * weight;
            time = end_time;
        }

        difficulty / (1.0 - decay_weight)
    }

    /// lazer: Aim.getReducedStrainPeaks. A sorted list of strain peaks with the highest values reduced.
    fn reduced_strain_peaks(&mut self) -> Vec<StrainPeak> {
        const REDUCED_SECTION_TIME: i32 = 4000;
        const REDUCED_STRAIN_BASELINE: f64 = 0.727;

        // Sections with 0 strain are excluded to avoid worst-case time complexity of the following sort.
        let mut strains: Vec<StrainPeak> = self.current_strain_peaks().iter().copied().filter(|p| p.value > 0.0).collect();

        const CHUNK_SIZE: i32 = 20;
        let mut time = 0.0;
        let mut skip_count = 0usize;

        // We are reducing the highest strains first to account for extreme difficulty spikes
        // Strains are split into 20ms chunks to try to mitigate inconsistencies caused by reducing strains
        while strains.len() > skip_count && time < REDUCED_SECTION_TIME as f64 {
            let strain = strains[skip_count];

            let mut added_time = 0.0;
            while added_time < strain.section_length {
                let scale = lerp(1.0, 10.0, ((time + added_time) / REDUCED_SECTION_TIME as f64).clamp(0.0, 1.0)).log10();

                // intentionally add at end and sort afterwards, should be cheaper.
                strains.push(StrainPeak::new(
                    strain.value * lerp(REDUCED_STRAIN_BASELINE, 1.0, scale),
                    mmin(CHUNK_SIZE as f64, strain.section_length - added_time),
                ));
                added_time += CHUNK_SIZE as f64;
            }

            time += strain.section_length;
            skip_count += 1;
        }

        let mut rest: Vec<StrainPeak> = strains.split_off(skip_count);
        // `OrderByDescending(p => p.Value)`: stable
        rest.sort_by(|a, b| compare_f64(b.value, a.value));
        rest
    }
}

// ---------------------------------------------------------------------------------------------------------------------
// Harmonic skills (Speed, Reading)
// ---------------------------------------------------------------------------------------------------------------------

/// lazer: HarmonicSkill.DifficultyValue. Returns the difficulty and the sum of the object weights.
fn harmonic_difficulty_value(difficulties: &[f64], harmonic_scale: f64, decay_exponent: f64) -> (f64, f64) {
    let mut object_weight_sum = 0.0;
    if difficulties.is_empty() {
        return (0.0, object_weight_sum);
    }

    let mut difficulty = 0.0;

    // Objects with 0 difficulty are excluded to avoid worst-case time complexity of the following sort.
    let mut sorted: Vec<f64> = difficulties.to_vec();
    sorted.sort_by(|a, b| compare_f64(*b, *a));
    for (index, obj) in sorted.into_iter().filter(|&v| v > 0.0).enumerate() {
        // Use a harmonic sum that considers each object of the map according to a predefined weight.
        let weight = (1.0 + (harmonic_scale / (1.0 + index as f64))) / (pow(index as f64, decay_exponent) + 1.0 + (harmonic_scale / (1.0 + index as f64)));

        object_weight_sum += weight;

        difficulty += obj * weight;
    }

    (difficulty, object_weight_sum)
}

/// lazer: HarmonicSkill.CountTopWeightedObjectDifficulties (the Speed version; Reading has its own constants below).
fn count_top_weighted(object_difficulties: &[f64], object_weight_sum: f64, difficulty_value: f64, midpoint: f64, multiplier: f64) -> f64 {
    if object_difficulties.is_empty() {
        return 0.0;
    }
    if object_weight_sum == 0.0 {
        return 0.0;
    }

    // What would the top difficulty be if all object difficulties were identical
    let consistent_top_object = difficulty_value / object_weight_sum;

    if consistent_top_object == 0.0 {
        return 0.0;
    }

    let mut sum = 0.0;
    for &d in object_difficulties {
        sum += logistic(d / consistent_top_object, midpoint, multiplier, 1.1);
    }
    sum
}

pub struct Speed {
    mods: SkillMods,
    pub object_difficulties: Vec<f64>,
    slider_strains: Vec<f64>,
    object_weight_sum: f64,
    current_strain: f64,
}

impl Speed {
    const HARMONIC_SCALE: f64 = 20.0;
    const DECAY_EXPONENT: f64 = 0.9;

    pub fn new(mods: &DiffMods) -> Self {
        Self { mods: SkillMods::of(mods), object_difficulties: Vec::new(), slider_strains: Vec::new(), object_weight_sum: 0.0, current_strain: 0.0 }
    }

    fn strain_decay(ms: f64) -> f64 {
        pow(0.3, ms / 1000.0)
    }

    pub fn process(&mut self, o: &Objects, current: usize) {
        const SKILL_MULTIPLIER: f64 = 1.16;

        if self.mods.relax {
            // lazer: `ObjectDifficultyOf` returns 0 (the difficulty is still recorded)
            self.object_difficulties.push(0.0);
            return;
        }

        let decay = Self::strain_decay(o.d[current].adjusted_delta_time);

        let mut difficulty = eval::speed(o, current);
        if self.mods.autopilot {
            difficulty *= 0.5;
        }

        self.current_strain *= decay;
        self.current_strain += difficulty * (1.0 - decay) * SKILL_MULTIPLIER;

        let current_rhythm = eval::rhythm(o, current);

        let total_strain = self.current_strain * current_rhythm;

        if o.base(current).as_slider().is_some() {
            self.slider_strains.push(total_strain);
        }

        self.object_difficulties.push(total_strain);
    }

    /// lazer: Speed.CountTopWeightedSliders
    pub fn count_top_weighted_sliders(&self, difficulty_value: f64) -> f64 {
        if self.slider_strains.is_empty() || self.object_weight_sum == 0.0 {
            return 0.0;
        }
        // What would the top note be if all note values were identical
        let consistent_top_object = difficulty_value / self.object_weight_sum;
        if consistent_top_object == 0.0 {
            return 0.0;
        }
        let mut sum = 0.0;
        for &s in &self.slider_strains {
            sum += logistic(s / consistent_top_object, 0.88, 10.0, 1.1);
        }
        sum
    }

    pub fn difficulty_value(&mut self) -> f64 {
        let (v, w) = harmonic_difficulty_value(&self.object_difficulties, Self::HARMONIC_SCALE, Self::DECAY_EXPONENT);
        self.object_weight_sum = w;
        v
    }

    pub fn count_top_weighted_object_difficulties(&self, difficulty_value: f64) -> f64 {
        count_top_weighted(&self.object_difficulties, self.object_weight_sum, difficulty_value, 0.88, 10.0)
    }

    /// lazer: Speed.RelevantObjectCount
    pub fn relevant_object_count(&self) -> f64 {
        if self.object_difficulties.is_empty() {
            return 0.0;
        }

        let max_strain = self.object_difficulties.iter().copied().fold(f64::NEG_INFINITY, mmax);

        if max_strain == 0.0 {
            return 0.0;
        }

        let mut sum = 0.0;
        for &s in &self.object_difficulties {
            sum += logistic(s / max_strain, 0.5, 12.0, 1.0);
        }
        sum
    }
}

pub struct Reading {
    mods: SkillMods,
    pub object_difficulties: Vec<f64>,
    object_weight_sum: f64,
    has_hidden_mod: bool,
    current_strain: f64,
    reduced_note_count: f64,
    reduced_duration: Option<f64>,
}

impl Reading {
    const HARMONIC_SCALE: f64 = 1.0;
    const DECAY_EXPONENT: f64 = 0.9;

    /// `has_hidden_mod`: Hidden is on and its "only fade approach circles" setting is off.
    pub fn new(has_hidden_mod: bool, mods: &DiffMods) -> Self {
        Self { mods: SkillMods::of(mods), object_difficulties: Vec::new(), object_weight_sum: 0.0, has_hidden_mod, current_strain: 0.0, reduced_note_count: 0.0, reduced_duration: None }
    }

    fn strain_decay(ms: f64) -> f64 {
        pow(0.8, ms / 1000.0)
    }

    pub fn process(&mut self, o: &Objects, current: usize) {
        const SKILL_MULTIPLIER: f64 = 2.5;
        const REDUCED_DIFFICULTY_DURATION: f64 = 60.0 * 1000.0;

        let decay = Self::strain_decay(o.d[current].delta_time);

        self.current_strain *= decay;
        self.current_strain += self.calculate_adjusted_difficulty(o, current) * (1.0 - decay) * SKILL_MULTIPLIER;

        // `current.StartTime` refers to the start time of the first object in the case that `reducedDuration` is yet to be set.
        let reduced_duration = *self.reduced_duration.get_or_insert(o.d[current].start_time + REDUCED_DIFFICULTY_DURATION);

        if o.d[current].start_time <= reduced_duration {
            self.reduced_note_count += 1.0;
        }

        self.object_difficulties.push(self.current_strain);
    }

    fn calculate_adjusted_difficulty(&self, o: &Objects, current: usize) -> f64 {
        let mut difficulty = eval::reading(o, current, self.has_hidden_mod);

        if self.mods.touch_device {
            difficulty = pow(difficulty, 0.89);
        }
        if let Some(strength) = self.mods.magnetised {
            difficulty *= 1.0 - f64::from(strength);
        }
        if self.mods.relax {
            difficulty *= 0.4;
        }
        if self.mods.autopilot {
            difficulty *= 0.1;
        }

        difficulty *= 0.825 + pow(mmax(0.0, o.d[current].overall_difficulty()), 2.2) / 1125.0;

        difficulty
    }

    /// lazer: Reading.GetTransformedDifficulties
    fn transformed_difficulties(&self) -> Vec<f64> {
        let mut difficulties: Vec<f64> = self.object_difficulties.iter().copied().filter(|&v| v > 0.0).collect();

        const REDUCED_DIFFICULTY_BASE_LINE: f64 = 0.0; // Assume the first seconds are completely memorised

        let mut i = 0usize;
        while (i as f64) < mmin(difficulties.len() as f64, self.reduced_note_count) {
            let scale = lerp(1.0, 10.0, (i as f64 / self.reduced_note_count).clamp(0.0, 1.0)).log10();
            difficulties[i] *= lerp(REDUCED_DIFFICULTY_BASE_LINE, 1.0, scale);
            i += 1;
        }

        difficulties
    }

    pub fn difficulty_value(&mut self) -> f64 {
        let transformed = self.transformed_difficulties();
        let (v, w) = harmonic_difficulty_value(&transformed, Self::HARMONIC_SCALE, Self::DECAY_EXPONENT);
        self.object_weight_sum = w;
        v
    }

    pub fn count_top_weighted_object_difficulties(&self, difficulty_value: f64) -> f64 {
        count_top_weighted(&self.object_difficulties, self.object_weight_sum, difficulty_value, 1.15, 5.0)
    }
}

// ---------------------------------------------------------------------------------------------------------------------
// Flashlight (StrainSkill)
// ---------------------------------------------------------------------------------------------------------------------

pub struct Flashlight {
    mods: SkillMods,
    total_objects: usize,
    hidden: bool,
    hidden_fades_body: bool,
    current_strain: f64,
    // StrainSkill
    current_section_peak: f64,
    current_section_end: f64,
    strain_peaks: Vec<f64>,
}

impl Flashlight {
    const SECTION_LENGTH: i32 = 400;

    pub fn new(total_objects: usize, hidden: bool, hidden_fades_body: bool, mods: &DiffMods) -> Self {
        Self { mods: SkillMods::of(mods), total_objects, hidden, hidden_fades_body, current_strain: 0.0, current_section_peak: 0.0, current_section_end: 0.0, strain_peaks: Vec::new() }
    }

    fn strain_decay(ms: f64) -> f64 {
        pow(0.15, ms / 1000.0)
    }

    fn calculate_initial_strain(&self, o: &Objects, time: f64, current: usize) -> f64 {
        self.current_strain * Self::strain_decay(time - o.d[current - 1].start_time)
    }

    /// lazer: Skill.Process + StrainSkill.ProcessInternal
    pub fn process(&mut self, o: &Objects, current: usize) {
        let section_length = Self::SECTION_LENGTH as f64;
        let start = o.d[current].start_time;

        // The first object doesn't generate a strain, so we begin with an incremented section end
        if current == 0 {
            self.current_section_end = (start / section_length).ceil() * section_length;
        }

        while start > self.current_section_end {
            self.strain_peaks.push(self.current_section_peak);
            // startNewSectionFrom
            self.current_section_peak = self.calculate_initial_strain(o, self.current_section_end, current);
            self.current_section_end += section_length;
        }

        let strain = self.strain_value_at(o, current);
        self.current_section_peak = mmax(strain, self.current_section_peak);
    }

    fn strain_value_at(&mut self, o: &Objects, current: usize) -> f64 {
        const SKILL_MULTIPLIER: f64 = 0.058;

        self.current_strain *= Self::strain_decay(o.d[current].delta_time);
        self.current_strain += self.calculate_adjusted_difficulty(o, current) * SKILL_MULTIPLIER;

        self.current_strain
    }

    fn calculate_adjusted_difficulty(&self, o: &Objects, current: usize) -> f64 {
        let mut difficulty = eval::flashlight(o, current, self.hidden, self.hidden_fades_body);

        if self.mods.touch_device {
            difficulty = pow(difficulty, 0.9);
        }
        if let Some(strength) = self.mods.magnetised {
            difficulty *= 1.0 - f64::from(strength);
        }
        if let Some(start_scale) = self.mods.deflate {
            difficulty *= reverse_lerp(f64::from(start_scale), 11.0, 1.0).clamp(0.1, 1.0);
        }
        if self.mods.relax {
            difficulty *= 0.7;
        }
        if self.mods.autopilot {
            difficulty *= 0.4;
        }

        difficulty *= 0.985 + powi(mmax(0.0, o.d[current].overall_difficulty()), 2) / 4000.0;

        difficulty
    }

    /// lazer: Flashlight.DifficultyValue
    pub fn difficulty_value(&self) -> f64 {
        // `GetCurrentStrainPeaks().Sum()`: the finished sections, then the current one
        let mut sum = 0.0;
        for &p in &self.strain_peaks {
            sum += p;
        }
        sum += self.current_section_peak;

        let total = self.total_objects as f64;
        // Account for shorter maps having a higher ratio of 0 combo/100 combo flashlight radius.
        sum *= 0.7 + 0.1 * mmin(1.0, total / 200.0) + (if self.total_objects > 200 { 0.2 * mmin(1.0, (total - 200.0) / 200.0) } else { 0.0 });

        sum
    }
}
