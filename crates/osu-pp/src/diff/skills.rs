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

/// A running sum of `logistic(s / div, ..)` over the values of a skill, resumed where it stopped while `div` stays the same: the terms are
/// added in the same order as a full pass adds them, so the sum is bit-identical to the full recomputation. `subset` sums the terms of the
/// values flagged (the slider strains, which are some of the object difficulties, with the same divisor).
#[derive(Default)]
struct TermCache {
    valid: bool,
    div_bits: u64,
    n: usize,
    all: f64,
    subset: f64,
}

impl TermCache {
    /// `(sum over all values, sum over the flagged ones)`; `flags` is as long as `values` or empty.
    fn sums(&mut self, div: f64, values: &[f64], flags: &[bool], midpoint: f64, multiplier: f64, max_value: f64) -> (f64, f64) {
        let (mut n, mut all, mut subset) = (0, 0.0, 0.0);
        if self.valid && self.div_bits == div.to_bits() && self.n <= values.len() {
            (n, all, subset) = (self.n, self.all, self.subset);
        }
        if flags.is_empty() {
            for &s in &values[n..] {
                all += logistic(s / div, midpoint, multiplier, max_value);
            }
        } else {
            for (&s, &flag) in values[n..].iter().zip(&flags[n..]) {
                let t = logistic(s / div, midpoint, multiplier, max_value);
                all += t;
                if flag {
                    subset += t;
                }
            }
        }
        *self = TermCache { valid: true, div_bits: div.to_bits(), n: values.len(), all, subset };
        (all, subset)
    }
}

/// `HarmonicSkill.DifficultyValue` over the positive object difficulties, which the skill keeps sorted (highest first) as they come, with the
/// weights by index made once: the sum has the terms and the order of the full recomputation.
struct Harmonic {
    harmonic_scale: f64,
    decay_exponent: f64,
    sorted: Vec<f64>,
    weights: Vec<f64>,
    /// `weight_prefix[k]` is the sum of the first `k` weights, added in order (lazer's `objectWeightSum` for `k` positive difficulties).
    weight_prefix: Vec<f64>,
}

impl Harmonic {
    fn new(harmonic_scale: f64, decay_exponent: f64) -> Self {
        Self { harmonic_scale, decay_exponent, sorted: Vec::new(), weights: Vec::new(), weight_prefix: vec![0.0] }
    }

    /// Keeps `v` if it counts (`> 0`), in its place of the descending order (equal values are the same bits, so their order is no matter).
    fn insert(&mut self, v: f64) {
        if v > 0.0 {
            let at = self.sorted.partition_point(|&x| x > v);
            self.sorted.insert(at, v);
        }
    }

    /// Several at once, when most of the list is new.
    fn insert_many(&mut self, values: impl Iterator<Item = f64>) {
        self.sorted.extend(values.filter(|&v| v > 0.0));
        self.sorted.sort_unstable_by(|a, b| compare_f64(*b, *a));
    }

    fn grow_weights(&mut self, n: usize) {
        while self.weights.len() < n {
            let index = self.weights.len();
            // Use a harmonic sum that considers each object of the map according to a predefined weight.
            let weight = (1.0 + (self.harmonic_scale / (1.0 + index as f64)))
                / (pow(index as f64, self.decay_exponent) + 1.0 + (self.harmonic_scale / (1.0 + index as f64)));
            let prefix = self.weight_prefix[index] + weight;
            self.weights.push(weight);
            self.weight_prefix.push(prefix);
        }
    }

    /// `(difficulty, object weight sum)` of the kept difficulties.
    fn value(&mut self) -> (f64, f64) {
        let sorted = std::mem::take(&mut self.sorted);
        let r = self.value_of(&sorted);
        self.sorted = sorted;
        r
    }

    /// The same for `sorted`: positive values, highest first.
    fn value_of(&mut self, sorted: &[f64]) -> (f64, f64) {
        self.grow_weights(sorted.len());
        let mut difficulty = 0.0;
        for (&obj, &weight) in sorted.iter().zip(&self.weights) {
            difficulty += obj * weight;
        }
        (difficulty, self.weight_prefix[sorted.len()])
    }
}

/// The factor of Aim.getReducedStrainPeaks for a piece starting `offset` ms into the reduced time. The pieces start at multiples of 20 ms
/// when the peaks are whole sections, which a table holds (made with the same expression, so the numbers are the same bits).
fn reduction_factor(offset: f64) -> f64 {
    const REDUCED_SECTION_TIME: i32 = 4000;
    const REDUCED_STRAIN_BASELINE: f64 = 0.727;
    const STEP: f64 = 20.0;

    fn compute(offset: f64) -> f64 {
        let scale = lerp(1.0, 10.0, (offset / REDUCED_SECTION_TIME as f64).clamp(0.0, 1.0)).log10();
        lerp(REDUCED_STRAIN_BASELINE, 1.0, scale)
    }

    static TABLE: std::sync::OnceLock<Vec<f64>> = std::sync::OnceLock::new();
    if offset >= 0.0 && offset % STEP == 0.0 {
        let table = TABLE.get_or_init(|| (0..=(REDUCED_SECTION_TIME / STEP as i32)).map(|i| compute(f64::from(i) * STEP)).collect());
        // past the reduced time the factor is the one at its end
        table[((offset / STEP) as usize).min(table.len() - 1)]
    } else {
        compute(offset)
    }
}

pub struct Aim {
    pub include_sliders: bool,
    mods: SkillMods,
    /// lazer: Skill.ObjectDifficulties
    pub object_difficulties: Vec<f64>,
    slider_strains: Vec<f64>,
    /// Per object difficulty: it is also one of `slider_strains`.
    slider_flags: Vec<bool>,
    /// The highest of `slider_strains` (`NEG_INFINITY` before one).
    slider_max: f64,
    counts: TermCache,
    sliders: TermCache,
    /// `difficulty_value` of the peaks as they are; cleared when a peak is saved or the first object starts.
    value_cache: Option<f64>,
    scratch: Vec<StrainPeak>,
    sort_scratch: Vec<StrainPeak>,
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
            slider_flags: Vec::new(),
            slider_max: f64::NEG_INFINITY,
            counts: TermCache::default(),
            sliders: TermCache::default(),
            value_cache: None,
            scratch: Vec::new(),
            sort_scratch: Vec::new(),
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
            self.slider_max = mmax(self.slider_max, self.current_strain);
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
        let sliders = self.slider_strains.len();
        let v = self.process_internal(o, current);
        self.slider_flags.push(self.slider_strains.len() > sliders);
        self.object_difficulties.push(v);
    }

    fn process_internal(&mut self, o: &Objects, current: usize) -> f64 {
        let cur_start = o.d[current].start_time;

        // If we're on the first object, set up the first section to end `MaxSectionLength` after it.
        if current == 0 {
            self.value_cache = None;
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
        self.value_cache = None;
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

    /// lazer: VariableLengthStrainSkill.CountTopWeightedStrains and Aim.CountTopWeightedSliders for one difficulty value, as `(strains, sliders)`.
    /// The slider strains are some of the object difficulties, so each term is made once.
    pub fn count_top_weighted(&mut self, difficulty_value: f64) -> (f64, f64) {
        if self.object_difficulties.is_empty() {
            return (0.0, 0.0);
        }

        // What would the top strain be if all strain values were identical
        let consistent_top_strain = difficulty_value * (1.0 - self.decay_weight);

        if consistent_top_strain == 0.0 {
            return (self.object_difficulties.len() as f64, 0.0);
        }

        // Use a weighted sum of all strains. Constants are arbitrary and give nice values
        let (all, sliders) = self.counts.sums(consistent_top_strain, &self.object_difficulties, &self.slider_flags, 0.88, 10.0, 1.1);
        (all, if self.slider_strains.is_empty() { 0.0 } else { sliders })
    }

    /// lazer: Aim.GetDifficultSliders
    pub fn get_difficult_sliders(&mut self) -> f64 {
        if self.slider_strains.is_empty() {
            return 0.0;
        }

        let max_slider_strain = self.slider_max;

        if max_slider_strain == 0.0 {
            return 0.0;
        }

        self.sliders.sums(max_slider_strain, &self.slider_strains, &[], 0.5, 12.0, 1.0).0
    }

    /// lazer: Aim.DifficultyValue. The value of the same peaks is kept until a peak is saved.
    pub fn difficulty_value(&mut self) -> f64 {
        // the unfinished section counts once (`GetCurrentStrainPeaks`)
        self.current_strain_peaks();
        if let Some(v) = self.value_cache {
            return v;
        }
        let v = self.compute_difficulty_value();
        self.value_cache = Some(v);
        v
    }

    fn compute_difficulty_value(&mut self) -> f64 {
        let mut scratch = std::mem::take(&mut self.scratch);
        let mut keyed = std::mem::take(&mut self.sort_scratch);
        self.reduced_strain_peaks(&mut scratch, &mut keyed);

        let mut difficulty = 0.0;
        let (decay_weight, max_section_length) = (self.decay_weight, self.max_section_length as f64);

        // Difficulty is a continuous weighted sum of the sorted strains. Each section starts where the one before ended, so its
        // `DecayWeight^start` is the last `DecayWeight^end`.
        let mut time = 0.0;
        let mut decay_at_start = pow(decay_weight, time);
        for strain in &keyed {
            let end_time = time + strain.section_length / max_section_length;
            let decay_at_end = pow(decay_weight, end_time);

            // See the comment in lazer's Aim.DifficultyValue for why the weight is this integral of `DecayWeight^x`.
            let weight = decay_at_start - decay_at_end;

            difficulty += strain.value * weight;
            time = end_time;
            decay_at_start = decay_at_end;
        }

        self.scratch = scratch;
        self.sort_scratch = keyed;
        difficulty / (1.0 - decay_weight)
    }

    /// lazer: Aim.getReducedStrainPeaks. A sorted list of strain peaks with the highest values reduced, made in `keyed` (`scratch` holds the
    /// peaks and the 20 ms pieces on the way).
    fn reduced_strain_peaks(&self, strains: &mut Vec<StrainPeak>, keyed: &mut Vec<StrainPeak>) {
        const REDUCED_SECTION_TIME: i32 = 4000;


        // Sections with 0 strain are excluded to avoid worst-case time complexity of the following sort.
        strains.clear();
        strains.extend(self.strain_peaks.iter().copied().filter(|p| p.value > 0.0));
        let peaks = strains.len();

        const CHUNK_SIZE: i32 = 20;
        let mut time = 0.0;
        let mut skip_count = 0usize;

        // We are reducing the highest strains first to account for extreme difficulty spikes
        // Strains are split into 20ms chunks to try to mitigate inconsistencies caused by reducing strains
        while strains.len() > skip_count && time < REDUCED_SECTION_TIME as f64 {
            let strain = strains[skip_count];

            let mut added_time = 0.0;
            while added_time < strain.section_length {
                // intentionally add at end and sort afterwards, should be cheaper.
                strains.push(StrainPeak::new(
                    strain.value * reduction_factor(time + added_time),
                    mmin(CHUNK_SIZE as f64, strain.section_length - added_time),
                ));
                added_time += CHUNK_SIZE as f64;
            }

            time += strain.section_length;
            skip_count += 1;
        }

        // `OrderByDescending(p => p.Value)` is stable. The peaks left are in order already, so only the pieces are sorted (stable, they come
        // in runs) and the two lists merged, a peak first when the values are equal. (Pieces of pieces, when the peaks run out before the
        // reduced time does, take the plain stable sort.)
        keyed.clear();
        if skip_count <= peaks {
            let (rest, pieces) = strains[skip_count..].split_at_mut(peaks - skip_count);
            pieces.sort_by(|a, b| compare_f64(b.value, a.value));
            let (mut r, mut p) = (0, 0);
            while r < rest.len() && p < pieces.len() {
                if compare_f64(pieces[p].value, rest[r].value) == std::cmp::Ordering::Greater {
                    keyed.push(pieces[p]);
                    p += 1;
                } else {
                    keyed.push(rest[r]);
                    r += 1;
                }
            }
            keyed.extend_from_slice(&rest[r..]);
            keyed.extend_from_slice(&pieces[p..]);
        } else {
            keyed.extend_from_slice(&strains[skip_count..]);
            keyed.sort_by(|a, b| compare_f64(b.value, a.value));
        }
    }
}

// ---------------------------------------------------------------------------------------------------------------------
// Harmonic skills (Speed, Reading)
// ---------------------------------------------------------------------------------------------------------------------

/// lazer: HarmonicSkill.CountTopWeightedObjectDifficulties up to its sum: `consistent_top_object`, or `None` when the count is 0.
fn consistent_top_object(object_difficulties: &[f64], object_weight_sum: f64, difficulty_value: f64) -> Option<f64> {
    if object_difficulties.is_empty() || object_weight_sum == 0.0 {
        return None;
    }

    // What would the top difficulty be if all object difficulties were identical
    let consistent_top_object = difficulty_value / object_weight_sum;

    (consistent_top_object != 0.0).then_some(consistent_top_object)
}

pub struct Speed {
    mods: SkillMods,
    pub object_difficulties: Vec<f64>,
    slider_strains: Vec<f64>,
    /// Per object difficulty: it is also one of `slider_strains`.
    slider_flags: Vec<bool>,
    /// The highest object difficulty (`NEG_INFINITY` before one).
    max_strain: f64,
    harmonic: Harmonic,
    counts: TermCache,
    relevant: TermCache,
    object_weight_sum: f64,
    current_strain: f64,
}

impl Speed {
    const HARMONIC_SCALE: f64 = 20.0;
    const DECAY_EXPONENT: f64 = 0.9;

    pub fn new(mods: &DiffMods) -> Self {
        Self {
            mods: SkillMods::of(mods),
            object_difficulties: Vec::new(),
            slider_strains: Vec::new(),
            slider_flags: Vec::new(),
            max_strain: f64::NEG_INFINITY,
            harmonic: Harmonic::new(Self::HARMONIC_SCALE, Self::DECAY_EXPONENT),
            counts: TermCache::default(),
            relevant: TermCache::default(),
            object_weight_sum: 0.0,
            current_strain: 0.0,
        }
    }

    fn strain_decay(ms: f64) -> f64 {
        pow(0.3, ms / 1000.0)
    }

    fn record(&mut self, difficulty: f64, slider: bool) {
        if slider {
            self.slider_strains.push(difficulty);
        }
        self.slider_flags.push(slider);
        self.object_difficulties.push(difficulty);
        self.max_strain = mmax(self.max_strain, difficulty);
        self.harmonic.insert(difficulty);
    }

    pub fn process(&mut self, o: &Objects, current: usize) {
        const SKILL_MULTIPLIER: f64 = 1.16;

        if self.mods.relax {
            // lazer: `ObjectDifficultyOf` returns 0 (the difficulty is still recorded)
            self.record(0.0, false);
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

        self.record(total_strain, o.base(current).as_slider().is_some());
    }

    /// lazer: HarmonicSkill.CountTopWeightedObjectDifficulties and Speed.CountTopWeightedSliders for one difficulty value, as
    /// `(objects, sliders)`: the slider strains are some of the object difficulties, so each term is made once.
    pub fn count_top_weighted(&mut self, difficulty_value: f64) -> (f64, f64) {
        let Some(consistent_top_object) = consistent_top_object(&self.object_difficulties, self.object_weight_sum, difficulty_value) else {
            return (0.0, 0.0);
        };
        let (all, sliders) = self.counts.sums(consistent_top_object, &self.object_difficulties, &self.slider_flags, 0.88, 10.0, 1.1);
        (all, if self.slider_strains.is_empty() { 0.0 } else { sliders })
    }

    pub fn difficulty_value(&mut self) -> f64 {
        let (v, w) = self.harmonic.value();
        self.object_weight_sum = w;
        v
    }

    /// lazer: Speed.RelevantObjectCount
    pub fn relevant_object_count(&mut self) -> f64 {
        if self.object_difficulties.is_empty() {
            return 0.0;
        }

        let max_strain = self.max_strain;

        if max_strain == 0.0 {
            return 0.0;
        }

        self.relevant.sums(max_strain, &self.object_difficulties, &[], 0.5, 12.0, 1.0).0
    }
}

pub struct Reading {
    mods: SkillMods,
    pub object_difficulties: Vec<f64>,
    /// The object difficulties above 0, in the order of the objects.
    positives: Vec<f64>,
    harmonic: Harmonic,
    /// `reduced_note_count` is final (an object came after `reduced_duration`): the transformed difficulties of the positives are kept
    /// sorted in `harmonic`, the first `scaled` of them.
    frozen: bool,
    scaled: usize,
    scratch: Vec<f64>,
    counts: TermCache,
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
        Self {
            mods: SkillMods::of(mods),
            object_difficulties: Vec::new(),
            positives: Vec::new(),
            harmonic: Harmonic::new(Self::HARMONIC_SCALE, Self::DECAY_EXPONENT),
            frozen: false,
            scaled: 0,
            scratch: Vec::new(),
            counts: TermCache::default(),
            object_weight_sum: 0.0,
            has_hidden_mod,
            current_strain: 0.0,
            reduced_note_count: 0.0,
            reduced_duration: None,
        }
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
        } else {
            // the objects come in order of time: no later one counts
            self.frozen = true;
        }

        self.object_difficulties.push(self.current_strain);
        if self.current_strain > 0.0 {
            self.positives.push(self.current_strain);
        }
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

    /// lazer: Reading.GetTransformedDifficulties, for the positive difficulty at `index` among the positives.
    fn transform(reduced_note_count: f64, index: usize, difficulty: f64) -> f64 {
        const REDUCED_DIFFICULTY_BASE_LINE: f64 = 0.0; // Assume the first seconds are completely memorised

        if (index as f64) < reduced_note_count {
            let scale = lerp(1.0, 10.0, (index as f64 / reduced_note_count).clamp(0.0, 1.0)).log10();
            difficulty * lerp(REDUCED_DIFFICULTY_BASE_LINE, 1.0, scale)
        } else {
            difficulty
        }
    }

    /// lazer: Reading.DifficultyValue. While the count of reduced notes still grows every transformed difficulty changes with it, so the list is
    /// made again; after that each positive is transformed once, by its place among the positives, and kept in a sorted list.
    pub fn difficulty_value(&mut self) -> f64 {
        let (v, w) = if self.frozen {
            let positives = std::mem::take(&mut self.positives);
            let rnc = self.reduced_note_count;
            if self.scaled == 0 {
                let transformed = positives.iter().enumerate().map(|(i, &d)| Self::transform(rnc, i, d));
                self.harmonic.insert_many(transformed);
            } else {
                for (i, &d) in positives.iter().enumerate().skip(self.scaled) {
                    let t = Self::transform(rnc, i, d);
                    self.harmonic.insert(t);
                }
            }
            self.scaled = positives.len();
            self.positives = positives;
            self.harmonic.value()
        } else {
            let mut scratch = std::mem::take(&mut self.scratch);
            scratch.clear();
            let rnc = self.reduced_note_count;
            scratch.extend(self.positives.iter().enumerate().map(|(i, &d)| Self::transform(rnc, i, d)));
            scratch.sort_unstable_by(|a, b| compare_f64(*b, *a));
            // Objects with 0 difficulty are excluded
            scratch.retain(|&v| v > 0.0);
            let r = self.harmonic.value_of(&scratch);
            self.scratch = scratch;
            r
        };
        self.object_weight_sum = w;
        v
    }

    pub fn count_top_weighted_object_difficulties(&mut self, difficulty_value: f64) -> f64 {
        let Some(consistent_top_object) = consistent_top_object(&self.object_difficulties, self.object_weight_sum, difficulty_value) else {
            return 0.0;
        };
        self.counts.sums(consistent_top_object, &self.object_difficulties, &[], 1.15, 5.0, 1.1).0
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
    /// The finished sections added in order (the same sum as adding the list again each time).
    peaks_sum: f64,
}

impl Flashlight {
    const SECTION_LENGTH: i32 = 400;

    pub fn new(total_objects: usize, hidden: bool, hidden_fades_body: bool, mods: &DiffMods) -> Self {
        Self { mods: SkillMods::of(mods), total_objects, hidden, hidden_fades_body, current_strain: 0.0, current_section_peak: 0.0, current_section_end: 0.0, strain_peaks: Vec::new(), peaks_sum: 0.0 }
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
            self.peaks_sum += self.current_section_peak;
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
        let mut sum = self.peaks_sum;
        sum += self.current_section_peak;

        let total = self.total_objects as f64;
        // Account for shorter maps having a higher ratio of 0 combo/100 combo flashlight radius.
        sum *= 0.7 + 0.1 * mmin(1.0, total / 200.0) + (if self.total_objects > 200 { 0.2 * mmin(1.0, (total - 200.0) / 200.0) } else { 0.0 });

        sum
    }
}

/// The skills' sums as they were before they were made incremental (full recomputation from the recorded values): the tests compare the
/// incremental ones with them bit for bit.
#[cfg(test)]
pub mod reference {
    use super::*;

    impl Aim {
    /// lazer: VariableLengthStrainSkill.CountTopWeightedStrains
    pub fn ref_count_top_weighted_strains(&self, difficulty_value: f64) -> f64 {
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
    pub fn ref_count_top_weighted_sliders(&self, difficulty_value: f64) -> f64 {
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
    pub fn ref_get_difficult_sliders(&self) -> f64 {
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
    pub fn ref_difficulty_value(&mut self) -> f64 {
        let mut difficulty = 0.0;
        let mut time = 0.0;

        let strains = self.ref_reduced_strain_peaks();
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
    fn ref_reduced_strain_peaks(&mut self) -> Vec<StrainPeak> {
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


    impl Speed {
        pub fn ref_difficulty_value(&mut self) -> f64 {
            let (v, w) = harmonic_difficulty_value(&self.object_difficulties, Self::HARMONIC_SCALE, Self::DECAY_EXPONENT);
            self.object_weight_sum = w;
            v
        }

        pub fn ref_count_top_weighted_object_difficulties(&self, difficulty_value: f64) -> f64 {
            count_top_weighted(&self.object_difficulties, self.object_weight_sum, difficulty_value, 0.88, 10.0)
        }

        pub fn ref_count_top_weighted_sliders(&self, difficulty_value: f64) -> f64 {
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

        pub fn ref_relevant_object_count(&self) -> f64 {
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

    impl Reading {
        /// lazer: Reading.GetTransformedDifficulties
        fn ref_transformed_difficulties(&self) -> Vec<f64> {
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

        pub fn ref_difficulty_value(&mut self) -> f64 {
            let transformed = self.ref_transformed_difficulties();
            let (v, w) = harmonic_difficulty_value(&transformed, Self::HARMONIC_SCALE, Self::DECAY_EXPONENT);
            self.object_weight_sum = w;
            v
        }

        pub fn ref_count_top_weighted_object_difficulties(&self, difficulty_value: f64) -> f64 {
            count_top_weighted(&self.object_difficulties, self.object_weight_sum, difficulty_value, 1.15, 5.0)
        }
    }

    impl Flashlight {
        pub fn ref_difficulty_value(&self) -> f64 {
            // `GetCurrentStrainPeaks().Sum()`: the finished sections, then the current one
            let mut sum = 0.0;
            for &p in &self.strain_peaks {
                sum += p;
            }
            sum += self.current_section_peak;

            let total = self.total_objects as f64;
            sum *= 0.7 + 0.1 * mmin(1.0, total / 200.0) + (if self.total_objects > 200 { 0.2 * mmin(1.0, (total - 200.0) / 200.0) } else { 0.0 });

            sum
        }
    }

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
}
