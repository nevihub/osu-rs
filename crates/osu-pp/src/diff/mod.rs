//! osu!standard star rating as lazer computes it (`OsuDifficultyCalculator`, difficulty version 20260706).
//!
//! Ported from lazer's source (MIT), because `rosu-pp` 4.0.1 follows lazer's difficulty calculator of October 2025 and
//! lazer 2026.1203 has a new aim model (snap, flow and agility), a reading skill, harmonic summation and a new star formula.
//! The hit objects come from `osu-core` (so stacking, HR and the other object changes are lazer's, proven against the oracle).
//!
//! lazer: osu.Game.Rulesets.Osu/Difficulty/OsuDifficultyCalculator.cs (CreateDifficultyAttributes, CreateDifficultyHitObjects, CreateSkills)
//! lazer: osu.Game/Rulesets/Difficulty/DifficultyCalculator.cs (Calculate)
//!
//! The legacy score attributes (`OsuLegacyScoreSimulator`, `NestedScorePerObject`, ...) are in `legacy`; [`Timed`] is
//! `CalculateTimed`, the difficulty after N objects.
//!
//! Mods: lazer's difficulty calculator reads `OsuModTouchDevice`, `OsuModRelax`, `OsuModAutopilot`, `OsuModMagnetised`, `OsuModDeflate`,
//! `OsuModFlashlight` and `OsuModHidden` in its skills (see [`DiffMods`]); the mods that change the map (`EZ`, `HR`, difficulty adjust,
//! Mirror, Random, Target Practice) reach it through [`playable`]; the rate comes from `DT`, `NC`, `HT`, `DC` or a custom rate.
//! lazer's other mods (No Fail, Sudden Death, Perfect, Spun Out, Strict Tracking, Alternate, Single Tap, Accuracy Challenge, Autoplay,
//! Cinema, Classic, the Fun mods ...) change no skill, only (some of them) the performance calculator (see [`perf`]).

mod eval;
pub(crate) mod legacy;
pub mod perf;
mod object;
mod skills;
mod util;

use object::Objects;
use osu_core::{HitObjectKind, PlayableBeatmap};
use util::*;

/// What lazer's `OsuDifficultyCalculator` needs to know about the mods.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct DiffMods {
    pub easy: bool,
    pub hard_rock: bool,
    pub hidden: bool,
    /// Hidden's "only fade approach circles" setting.
    pub hidden_only_fade_approach_circles: bool,
    pub flashlight: bool,
    /// The clock rate (`ModUtils.CalculateRateWithMods`).
    pub clock_rate: f64,
    /// The rate is a plain speed change, not a Half Time, Daycore, Double Time or Nightcore mod (`Mods::plain_rate`): lazer's score
    /// calculators, which look at the mods, do not see it.
    pub plain_rate: bool,
    /// Difficulty adjust values (CS, AR, OD, HP).
    pub overrides: osu_core::DifficultyOverrides,
    /// lazer: `OsuModRelax` (the skills take 0 for speed and scale aim, reading and flashlight).
    pub relax: bool,
    /// lazer: `OsuModAutopilot` (no aim at all, less speed, reading and flashlight).
    pub autopilot: bool,
    /// lazer: `OsuModTouchDevice`.
    pub touch_device: bool,
    /// lazer: `OsuModMagnetised.AttractionStrength` when Magnetised is on.
    pub magnetised: Option<f32>,
    /// lazer: `OsuModDeflate.StartScale` when Deflate is on.
    pub deflate: Option<f32>,
    /// lazer: `OsuModMirror`, `OsuModRandom`, `OsuModTargetPractice`: they rebuild the objects the difficulty is rated on.
    pub mirror: Option<osu_core::MirrorMod>,
    pub random: Option<osu_core::RandomMod>,
    pub target_practice: Option<osu_core::TargetPracticeMod>,
    /// lazer: `OsuModFreezeFrame`: it stretches every object's `TimePreempt` (see [`apply_freeze_frame`]).
    pub freeze_frame: bool,
}

impl DiffMods {
    pub const NONE: Self = Self {
        easy: false,
        hard_rock: false,
        hidden: false,
        hidden_only_fade_approach_circles: false,
        flashlight: false,
        clock_rate: 1.0,
        plain_rate: false,
        overrides: osu_core::DifficultyOverrides { cs: None, ar: None, od: None, hp: None },
        relax: false,
        autopilot: false,
        touch_device: false,
        magnetised: None,
        deflate: None,
        mirror: None,
        random: None,
        target_practice: None,
        freeze_frame: false,
    };
}

/// lazer: OsuDifficultyAttributes (the fields the star rating and the song select use).
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct DiffAttributes {
    pub star_rating: f64,
    pub max_combo: u32,
    pub aim_difficulty: f64,
    pub aim_difficult_slider_count: f64,
    pub speed_difficulty: f64,
    pub speed_note_count: f64,
    pub flashlight_difficulty: Option<f64>,
    pub reading_difficulty: f64,
    pub slider_factor: f64,
    pub aim_difficult_strain_count: f64,
    pub speed_difficult_strain_count: f64,
    pub reading_difficult_note_count: f64,
    pub aim_top_weighted_slider_factor: f64,
    pub speed_top_weighted_slider_factor: f64,
    pub hit_circle_count: u32,
    pub slider_count: u32,
    pub spinner_count: u32,
    /// lazer: `NestedScorePerObject`, the average score per object of the sliders' nested objects and the spinners (stable's score v1).
    pub nested_score_per_object: f64,
    /// lazer: `LegacyScoreBaseMultiplier` (the map's "peppy stars").
    pub legacy_score_base_multiplier: f64,
    /// lazer: `MaximumLegacyComboScore` (the combo part of stable's score v1 for a full combo).
    pub maximum_legacy_combo_score: f64,
}

/// lazer: OsuPerformanceCalculator.PERFORMANCE_BASE_MULTIPLIER
const PERFORMANCE_BASE_MULTIPLIER: f64 = 1.12;
/// lazer: OsuPerformanceCalculator.PERFORMANCE_NORM_EXPONENT
const PERFORMANCE_NORM_EXPONENT: f64 = 1.1;

/// lazer: `OsuPerformanceCalculator.DifficultyToPerformance` and `HarmonicSkill.DifficultyToPerformance`.
fn difficulty_to_performance_cubic(difficulty: f64) -> f64 {
    4.0 * powi(difficulty, 3)
}

/// lazer: `Flashlight.DifficultyToPerformance`.
fn flashlight_difficulty_to_performance(difficulty: f64) -> f64 {
    25.0 * powi(difficulty, 2)
}

/// lazer: OsuDifficultyCalculator.SumCognitionDifficulty
fn sum_cognition_difficulty(reading: f64, flashlight: f64) -> f64 {
    if reading <= 0.0 {
        return flashlight;
    }
    if flashlight <= 0.0 {
        return reading;
    }
    // Nerf flashlight value in cognition sum when reading is greater than flashlight
    norm(PERFORMANCE_NORM_EXPONENT, &[reading, flashlight * (flashlight / reading).clamp(0.25, 1.0)])
}

/// The skills of `OsuDifficultyCalculator.CreateSkills`.
struct Skills {
    aim: skills::Aim,
    aim_without_sliders: skills::Aim,
    speed: skills::Speed,
    reading: skills::Reading,
    flashlight: Option<skills::Flashlight>,
}

impl Skills {
    /// lazer: CreateSkills (`object_count` is the whole beatmap's `HitObjects.Count`, as the flashlight skill takes it)
    fn new(object_count: usize, mods: &DiffMods) -> Self {
        let hidden_fades_body = mods.hidden && !mods.hidden_only_fade_approach_circles;
        Self {
            aim: skills::Aim::new(true, mods),
            aim_without_sliders: skills::Aim::new(false, mods),
            speed: skills::Speed::new(mods),
            reading: skills::Reading::new(hidden_fades_body, mods),
            flashlight: mods.flashlight.then(|| skills::Flashlight::new(object_count, mods.hidden, hidden_fades_body, mods)),
        }
    }

    fn process(&mut self, objects: &Objects, i: usize) {
        // The variant-independent parts of the aim evaluators (agility, angle repetition and acuteness, the circle
        // size and high-BPM bonuses) are made once here and shared by both aim skills.
        let shared = eval::aim_shared(objects, i);
        self.aim.process(objects, i, &shared);
        self.aim_without_sliders.process(objects, i, &shared);
        self.speed.process(objects, i);
        self.reading.process(objects, i);
        if let Some(f) = self.flashlight.as_mut() {
            f.process(objects, i);
        }
    }

    /// The skills' sums for the objects added so far.
    fn sums(&mut self) -> Sums {
        let (aim, aim_without_sliders, speed, reading, flashlight) = (&mut self.aim, &mut self.aim_without_sliders, &mut self.speed, &mut self.reading, &self.flashlight);

        let aim_difficulty_value = aim.difficulty_value();
        let aim_no_sliders_difficulty_value = aim_without_sliders.difficulty_value();
        let speed_difficulty_value = speed.difficulty_value();
        let reading_difficulty_value = reading.difficulty_value();

        let (aim_difficult_strain_count, _) = aim.count_top_weighted(aim_difficulty_value);
        let (speed_difficult_strain_count, speed_top_weighted_slider_count) = speed.count_top_weighted(speed_difficulty_value);
        let reading_difficult_note_count = reading.count_top_weighted_object_difficulties(reading_difficulty_value);

        let speed_notes = speed.relevant_object_count();

        let (aim_no_sliders_difficult_strain_count, aim_no_sliders_top_weighted_slider_count) = aim_without_sliders.count_top_weighted(aim_no_sliders_difficulty_value);

        let difficult_sliders = aim.get_difficult_sliders();

        Sums {
            aim_difficulty_value,
            aim_no_sliders_difficulty_value,
            speed_difficulty_value,
            reading_difficulty_value,
            aim_difficult_strain_count,
            speed_difficult_strain_count,
            reading_difficult_note_count,
            speed_notes,
            aim_no_sliders_top_weighted_slider_count,
            aim_no_sliders_difficult_strain_count,
            speed_top_weighted_slider_count,
            difficult_sliders,
            flashlight_difficulty_value: flashlight.as_ref().map(|f| f.difficulty_value()),
        }
    }

    /// lazer: OsuDifficultyCalculator.CreateDifficultyAttributes, for the objects `counts` and `legacy` hold.
    fn attributes(&mut self, counts: &Counts, legacy: &legacy::LegacyPrefix) -> DiffAttributes {
        let sums = self.sums();
        Self::attributes_of(&sums, counts, legacy)
    }

    fn attributes_of(sums: &Sums, counts: &Counts, legacy: &legacy::LegacyPrefix) -> DiffAttributes {
        let Sums {
            aim_difficulty_value,
            aim_no_sliders_difficulty_value,
            speed_difficulty_value,
            reading_difficulty_value,
            aim_difficult_strain_count,
            speed_difficult_strain_count,
            reading_difficult_note_count,
            speed_notes,
            aim_no_sliders_top_weighted_slider_count,
            aim_no_sliders_difficult_strain_count,
            speed_top_weighted_slider_count,
            difficult_sliders,
            flashlight_difficulty_value,
        } = *sums;

        let aim_top_weighted_slider_factor =
            aim_no_sliders_top_weighted_slider_count / mmax(1.0, aim_no_sliders_difficult_strain_count - aim_no_sliders_top_weighted_slider_count);

        let speed_top_weighted_slider_factor =
            speed_top_weighted_slider_count / mmax(1.0, speed_difficult_strain_count - speed_top_weighted_slider_count);

        let aim_rating = calculate_aim_difficulty_rating(aim_difficulty_value);
        let aim_no_sliders_rating = calculate_aim_difficulty_rating(aim_no_sliders_difficulty_value);

        let slider_factor = if aim_difficulty_value > 0.0 { aim_no_sliders_rating / aim_rating } else { 1.0 };

        let speed_rating = calculate_difficulty_rating(speed_difficulty_value);
        let reading_rating = calculate_difficulty_rating(reading_difficulty_value);

        let flashlight_rating = flashlight_difficulty_value.map(calculate_difficulty_rating);

        let base_aim_performance = difficulty_to_performance_cubic(aim_rating);
        let base_speed_performance = difficulty_to_performance_cubic(speed_rating);
        let base_reading_performance = difficulty_to_performance_cubic(reading_rating);

        let base_flashlight_performance = flashlight_rating.map_or(0.0, flashlight_difficulty_to_performance);

        let base_cognition_performance = sum_cognition_difficulty(base_reading_performance, base_flashlight_performance);

        let base_performance = norm(PERFORMANCE_NORM_EXPONENT, &[base_aim_performance, base_speed_performance, base_cognition_performance]);

        let star_rating = calculate_star_rating(base_performance);

        DiffAttributes {
            star_rating,
            max_combo: counts.max_combo,
            aim_difficulty: aim_rating,
            aim_difficult_slider_count: difficult_sliders,
            speed_difficulty: speed_rating,
            speed_note_count: speed_notes,
            flashlight_difficulty: flashlight_rating,
            reading_difficulty: reading_rating,
            slider_factor,
            aim_difficult_strain_count,
            speed_difficult_strain_count,
            reading_difficult_note_count,
            aim_top_weighted_slider_factor,
            speed_top_weighted_slider_factor,
            hit_circle_count: counts.hit_circles,
            slider_count: counts.sliders,
            spinner_count: counts.spinners,
            nested_score_per_object: legacy.nested_score_per_object(),
            legacy_score_base_multiplier: legacy.base_multiplier(),
            maximum_legacy_combo_score: legacy.maximum_combo_score(),
        }
    }
}

/// What the skills sum up for the objects so far (the inputs of `CreateDifficultyAttributes`).
#[derive(Debug, Clone, Copy, PartialEq)]
struct Sums {
    aim_difficulty_value: f64,
    aim_no_sliders_difficulty_value: f64,
    speed_difficulty_value: f64,
    reading_difficulty_value: f64,
    aim_difficult_strain_count: f64,
    speed_difficult_strain_count: f64,
    reading_difficult_note_count: f64,
    speed_notes: f64,
    aim_no_sliders_top_weighted_slider_count: f64,
    aim_no_sliders_difficult_strain_count: f64,
    speed_top_weighted_slider_count: f64,
    difficult_sliders: f64,
    flashlight_difficulty_value: Option<f64>,
}

/// What the objects of a (prefix of a) beatmap count.
#[derive(Default)]
struct Counts {
    max_combo: u32,
    hit_circles: u32,
    sliders: u32,
    spinners: u32,
}

impl Counts {
    fn add(&mut self, o: &osu_core::HitObject) {
        match &o.kind {
            HitObjectKind::Circle => {
                self.hit_circles += 1;
                self.max_combo += 1;
            }
            // lazer: `beatmap.GetMaxCombo()`: every judgement that affects the combo (a slider's head, ticks, repeats and tail)
            HitObjectKind::Slider(s) => {
                self.sliders += 1;
                self.max_combo += s.nested.len() as u32;
            }
            HitObjectKind::Spinner(_) => {
                self.spinners += 1;
                self.max_combo += 1;
            }
        }
    }
}

/// lazer: CreateDifficultyHitObjects. The first jump is formed by the first two hitobjects of the map.
fn difficulty_objects(map: &[osu_core::HitObject], clock_rate: f64) -> Vec<object::Dho> {
    let mut d = Vec::with_capacity(map.len().saturating_sub(1));
    for _ in 1..map.len() {
        let o = object::build(map, &d, clock_rate);
        d.push(o);
    }
    d
}

/// lazer: DifficultyCalculator.Calculate, for the playable beatmap `beatmap` (already built for the mods' difficulty changes).
pub fn calculate(beatmap: &PlayableBeatmap, mods: &DiffMods) -> DiffAttributes {
    let map = &beatmap.objects;
    let objects = Objects { map, d: difficulty_objects(map, mods.clock_rate) };

    let mut skills = Skills::new(map.len(), mods);

    if map.is_empty() {
        return DiffAttributes { flashlight_difficulty: skills.flashlight.is_some().then_some(0.0), ..DiffAttributes::default() };
    }

    for i in 0..objects.d.len() {
        skills.process(&objects, i);
    }

    let mut counts = Counts::default();
    let mut legacy = legacy::LegacyPrefix::new(legacy::peppy_stars(beatmap));
    for o in map {
        counts.add(o);
        legacy.add(o);
    }

    skills.attributes(&counts, &legacy)
}

/// The strain peaks of a difficulty calculation: the aim section peaks and the speed object strains, in time order.
///
/// Times are map times (the `.osu` timeline, before clock-rate scaling): an aim time is the section's begin in the
/// calculator's rate-adjusted time multiplied back by the clock rate, a speed time is the object's own start time.
/// An aim section length is in rate-adjusted milliseconds, the unit `Aim.DifficultyValue` reads. Aim is lazer's
/// variable-length strain skill (sections of at most 400 rate-adjusted ms); Speed is a harmonic skill in current
/// lazer and has no sections, so its per-object strains are handed out instead of section peaks.
/// lazer: osu.Game/Rulesets/Difficulty/Skills/VariableLengthStrainSkill.cs GetCurrentStrainPeaks, osu.Game.Rulesets.Osu/Difficulty/Skills/Speed.cs ObjectDifficultyOf
pub struct StrainPeaks {
    /// (section begin in map time, peak value, section length in rate-adjusted ms), in time order.
    pub aim: Vec<(f64, f64, f64)>,
    /// (object start time in map time, object strain), in object order.
    pub speed: Vec<(f64, f64)>,
}

/// lazer: VariableLengthStrainSkill.GetCurrentStrainPeaks and HarmonicSkill.ObjectDifficultyOf, as [`StrainPeaks`]:
/// the skills are the calculator's own, run exactly as [`calculate`] runs them.
pub fn strain_peaks(beatmap: &PlayableBeatmap, mods: &DiffMods) -> StrainPeaks {
    let map = &beatmap.objects;
    if map.len() < 2 {
        return StrainPeaks { aim: Vec::new(), speed: Vec::new() };
    }
    let objects = Objects { map, d: difficulty_objects(map, mods.clock_rate) };
    let mut skills = Skills::new(map.len(), mods);
    for i in 0..objects.d.len() {
        skills.process(&objects, i);
    }
    let aim = skills.aim.timed_peaks().iter().map(|&(begin, value, section_length)| (begin * mods.clock_rate, value, section_length)).collect();
    let speed = skills.speed.object_difficulties.iter().zip(&map[1..]).map(|(&value, object)| (object.start_time, value)).collect();
    StrainPeaks { aim, speed }
}

/// lazer: DifficultyCalculator.CalculateTimed, one object at a time: the difficulty after the first N objects of the beatmap, which
/// `PerformancePointsCounter` reads for the pp of a play so far. The skills take the objects as lazer's loop feeds them, and each
/// [`Timed::advance`] makes the attributes of the next object, so a play pays for them as it goes.
pub struct Timed {
    beatmap: PlayableBeatmap,
    d: Vec<object::Dho>,
    skills: Skills,
    /// Difficulty objects processed so far (lazer: `currentIndex`).
    processed: usize,
    /// Objects added to the prefix so far.
    added: usize,
    counts: Counts,
    legacy: legacy::LegacyPrefix,
}

impl Timed {
    /// `beatmap` is built for the score's mods (see [`playable`]).
    pub fn new(beatmap: PlayableBeatmap, mods: &DiffMods) -> Self {
        let d = difficulty_objects(&beatmap.objects, mods.clock_rate);
        let skills = Skills::new(beatmap.objects.len(), mods);
        let legacy = legacy::LegacyPrefix::new(legacy::peppy_stars(&beatmap));
        Self { beatmap, d, skills, processed: 0, added: 0, counts: Counts::default(), legacy }
    }

    /// The playable beatmap the attributes are for.
    pub fn beatmap(&self) -> &PlayableBeatmap {
        &self.beatmap
    }

    /// Objects of the beatmap: the number of times [`Timed::advance`] gives attributes.
    pub fn len(&self) -> usize {
        self.beatmap.objects.len()
    }

    pub fn is_empty(&self) -> bool {
        self.beatmap.objects.is_empty()
    }

    /// Adds the next object to the prefix and feeds the skills the difficulty objects that ended by its end time.
    fn step(&mut self) -> bool {
        let Some(obj) = self.beatmap.objects.get(self.added) else { return false };
        self.counts.add(obj);
        self.legacy.add(obj);
        let end_time = obj.end_time;
        self.added += 1;

        let objects = Objects { map: &self.beatmap.objects, d: std::mem::take(&mut self.d) };
        // `difficultyObjects[currentIndex].BaseObject.GetEndTime() <= obj.GetEndTime()`
        while self.processed < objects.d.len() && objects.base(self.processed).end_time <= end_time {
            self.skills.process(&objects, self.processed);
            self.processed += 1;
        }
        self.d = objects.d;
        true
    }

    /// The attributes after the next object (`TimedDifficultyAttributes.Attributes` of that object); `None` once every object has been added.
    pub fn advance(&mut self) -> Option<DiffAttributes> {
        self.step().then(|| self.skills.attributes(&self.counts, &self.legacy))
    }

    /// Adds every object left and gives the attributes after the last one (without making those of the ones skipped); `None` when none is left.
    pub fn last(&mut self) -> Option<DiffAttributes> {
        if self.added >= self.len() {
            return None;
        }
        while self.step() {}
        Some(self.skills.attributes(&self.counts, &self.legacy))
    }
}

fn calculate_aim_difficulty_rating(difficulty_value: f64) -> f64 {
    pow(difficulty_value, 0.63) * 0.02275
}

fn calculate_difficulty_rating(difficulty_value: f64) -> f64 {
    difficulty_value.sqrt() * 0.0675
}

fn calculate_star_rating(base_performance: f64) -> f64 {
    (base_performance * PERFORMANCE_BASE_MULTIPLIER).cbrt()
}

/// The playable beatmap of `osu` for the difficulty-changing mods in `mods` (lazer: `WorkingBeatmap.GetPlayableBeatmap`).
pub fn playable(osu: &[u8], mods: &DiffMods) -> Result<PlayableBeatmap, osu_core::Error> {
    let core_mods = osu_core::Mods {
        hard_rock: mods.hard_rock,
        easy: mods.easy,
        hidden: mods.hidden,
        rate: 1.0,
        overrides: mods.overrides,
        mirror: mods.mirror,
        random: mods.random,
        target_practice: mods.target_practice,
        ..osu_core::Mods::none()
    };
    let mut beatmap = osu_core::load_playable(osu, &core_mods)?;
    if mods.freeze_frame {
        apply_freeze_frame(&mut beatmap.objects);
    }
    Ok(beatmap)
}

/// lazer: OsuModFreezeFrame.ApplyToBeatmap (its `applyFadeInAdjustment`): every object but a spinner appears as early as its combo's first object
/// would have shown it, so the preempt grows by the time since the last new combo. Ticks stay, and only a slider's first three repeats follow.
pub fn apply_freeze_frame(objects: &mut [osu_core::HitObject]) {
    use osu_core::{HitObjectKind, NestedKind};
    let mut last_new_combo_time = 0.0;
    for obj in objects.iter_mut() {
        if obj.new_combo {
            last_new_combo_time = obj.start_time;
        }
        if !matches!(obj.kind, HitObjectKind::Spinner(_)) {
            obj.time_preempt += obj.start_time - last_new_combo_time;
        }
        if let HitObjectKind::Slider(s) = &mut obj.kind {
            let mut repeat_count = 0;
            for n in &mut s.nested {
                match n.kind {
                    NestedKind::Tick => {}
                    NestedKind::Repeat => {
                        if repeat_count > 2 {
                            continue;
                        }
                        n.time_preempt += n.start_time - last_new_combo_time;
                        repeat_count += 1;
                    }
                    NestedKind::Head | NestedKind::Tail => n.time_preempt += n.start_time - last_new_combo_time,
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fields(s: &Sums) -> [(&'static str, f64); 13] {
        [
            ("aim_difficulty_value", s.aim_difficulty_value),
            ("aim_no_sliders_difficulty_value", s.aim_no_sliders_difficulty_value),
            ("speed_difficulty_value", s.speed_difficulty_value),
            ("reading_difficulty_value", s.reading_difficulty_value),
            ("aim_difficult_strain_count", s.aim_difficult_strain_count),
            ("speed_difficult_strain_count", s.speed_difficult_strain_count),
            ("reading_difficult_note_count", s.reading_difficult_note_count),
            ("speed_notes", s.speed_notes),
            ("aim_no_sliders_top_weighted_slider_count", s.aim_no_sliders_top_weighted_slider_count),
            ("aim_no_sliders_difficult_strain_count", s.aim_no_sliders_difficult_strain_count),
            ("speed_top_weighted_slider_count", s.speed_top_weighted_slider_count),
            ("difficult_sliders", s.difficult_sliders),
            ("flashlight_difficulty_value", s.flashlight_difficulty_value.unwrap_or(0.0)),
        ]
    }

    /// The same sums made from everything recorded so far, as lazer's loop makes them (the code before they were incremental).
    /// Run after [`Skills::sums`] (which adds the unfinished section to the aim peaks once).
    fn full_recomputation(s: &mut Skills) -> Sums {
        let aim_difficulty_value = s.aim.ref_difficulty_value();
        let aim_no_sliders_difficulty_value = s.aim_without_sliders.ref_difficulty_value();
        let speed_difficulty_value = s.speed.ref_difficulty_value();
        let reading_difficulty_value = s.reading.ref_difficulty_value();
        Sums {
            aim_difficulty_value,
            aim_no_sliders_difficulty_value,
            speed_difficulty_value,
            reading_difficulty_value,
            aim_difficult_strain_count: s.aim.ref_count_top_weighted_strains(aim_difficulty_value),
            speed_difficult_strain_count: s.speed.ref_count_top_weighted_object_difficulties(speed_difficulty_value),
            reading_difficult_note_count: s.reading.ref_count_top_weighted_object_difficulties(reading_difficulty_value),
            speed_notes: s.speed.ref_relevant_object_count(),
            aim_no_sliders_top_weighted_slider_count: s.aim_without_sliders.ref_count_top_weighted_sliders(aim_no_sliders_difficulty_value),
            aim_no_sliders_difficult_strain_count: s.aim_without_sliders.ref_count_top_weighted_strains(aim_no_sliders_difficulty_value),
            speed_top_weighted_slider_count: s.speed.ref_count_top_weighted_sliders(speed_difficulty_value),
            difficult_sliders: s.aim.ref_get_difficult_sliders(),
            flashlight_difficulty_value: s.flashlight.as_ref().map(|f| f.ref_difficulty_value()),
        }
    }

    /// Every object of several maps, under several mods: the incremental sums match the full recomputation within
    /// rounding. The incremental paths sum in lanes/blocks and evaluate `exp` by FMA polynomial where the full
    /// recomputation sums terms sequentially, so the results differ by a few ulps rather than bit for bit; the bound
    /// is the golden tests' 1e-12 (relative to `max(1, |full|)`), and the golden tests are the accuracy proof.
    #[test]
    fn incremental_sums_match_the_full_recomputation_within_rounding() {
        let dir = crate::manifest_dir().join("../../reference/maps");
        let mods_list = [
            ("NM", DiffMods::NONE),
            ("HD", DiffMods { hidden: true, ..DiffMods::NONE }),
            ("DT+FL", DiffMods { clock_rate: 1.5, flashlight: true, ..DiffMods::NONE }),
            ("HR+HD+FL", DiffMods { hard_rock: true, hidden: true, flashlight: true, ..DiffMods::NONE }),
            ("RX", DiffMods { relax: true, ..DiffMods::NONE }),
            ("AP", DiffMods { autopilot: true, ..DiffMods::NONE }),
            ("TD+HT", DiffMods { touch_device: true, clock_rate: 0.75, ..DiffMods::NONE }),
        ];
        let mut checked = 0usize;
        let mut maps = 0usize;
        for name in ["long_hard.osu", "stacks.osu", "repeat_sliders.osu", "snd_spin.osu"] {
            let Ok(osu) = std::fs::read(dir.join(name)) else { continue };
            maps += 1;
            for (label, mods) in &mods_list {
                let beatmap = playable(&osu, mods).unwrap();
                let mut timed = Timed::new(beatmap, mods);
                let mut i = 0usize;
                while timed.step() {
                    let fast = timed.skills.sums();
                    let full = full_recomputation(&mut timed.skills);
                    for ((field, got), (_, want)) in fields(&fast).into_iter().zip(fields(&full)) {
                        let diff = (got - want).abs() / want.abs().max(1.0);
                        assert!(diff <= 1e-12, "{name} {label} after object {i}: {field} {got} against {want} (diff {diff:e})");
                    }
                    i += 1;
                    checked += 1;
                }
            }
        }
        assert!(maps == 0 || checked > 1000, "only {checked} objects checked");
    }

    /// The exposed peaks are the calculator's own: pushed through the existing difficulty-value steps
    /// (Aim's reduced-strain-peak sum, Speed's harmonic sum) they give the aim and speed ratings the oracle
    /// `stars` golden holds for this map with no mods (`reference/golden/snd_old3.stars.json`). The map is
    /// 10.8 s long, under the 44 s of aim peaks the calculator stores, so no peak is pruned away.
    #[test]
    fn exposed_strain_peaks_reproduce_the_oracle_aim_and_speed_ratings() {
        let Ok(osu) = std::fs::read(crate::manifest_dir().join("../../reference/maps/snd_old3.osu")) else { return };
        let beatmap = playable(&osu, &DiffMods::NONE).unwrap();
        let peaks = strain_peaks(&beatmap, &DiffMods::NONE);
        assert!(!peaks.aim.is_empty() && !peaks.speed.is_empty(), "peaks of a played map");
        assert!(peaks.aim.windows(2).all(|w| w[0].0 <= w[1].0), "aim peaks in time order");
        let aim_peaks: Vec<(f64, f64)> = peaks.aim.iter().map(|&(_, value, section_length)| (value, section_length)).collect();
        let aim = calculate_aim_difficulty_rating(skills::Aim::ref_difficulty_value_of_peaks(&aim_peaks));
        let speed_objects: Vec<f64> = peaks.speed.iter().map(|&(_, value)| value).collect();
        let speed = calculate_difficulty_rating(skills::Speed::ref_difficulty_value_of_objects(&speed_objects));
        let close = |got: f64, want: f64| (got - want).abs() <= 1e-9 * want.abs().max(1.0);
        assert!(close(aim, 1.7809518096919792), "aim {aim} against the oracle 1.7809518096919792");
        assert!(close(speed, 1.9585802899327855), "speed {speed} against the oracle 1.9585802899327855");
    }
}
