//! osu!standard star rating as lazer computes it (`OsuDifficultyCalculator`, difficulty version 20260706).
//!
//! Ported from lazer's source (MIT), because `rosu-pp` 4.0.1 follows lazer's difficulty calculator of October 2025 and
//! lazer 2026.1203 has a new aim model (snap, flow and agility), a reading skill, harmonic summation and a new star formula.
//! The hit objects come from `osu-core` (so stacking, HR and the other object changes are lazer's, proven against the oracle).
//!
//! lazer: osu.Game.Rulesets.Osu/Difficulty/OsuDifficultyCalculator.cs (CreateDifficultyAttributes, CreateDifficultyHitObjects, CreateSkills)
//! lazer: osu.Game/Rulesets/Difficulty/DifficultyCalculator.cs (Calculate)
//!
//! shortcut: the legacy score attributes (`OsuLegacyScoreSimulator`, `NestedScorePerObject`, ...) are not computed: they feed the
//! performance calculation only, never the star rating. Mods other than rate, EZ, HR, HD, FL and difficulty adjust (TD, RX, AP,
//! Magnetised, Deflate) are not representable here. Upgrade when a mod that needs them can be selected.

mod eval;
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
    /// Difficulty adjust values (CS, AR, OD, HP).
    pub overrides: osu_core::DifficultyOverrides,
}

impl DiffMods {
    pub const NONE: Self = Self {
        easy: false,
        hard_rock: false,
        hidden: false,
        hidden_only_fade_approach_circles: false,
        flashlight: false,
        clock_rate: 1.0,
        overrides: osu_core::DifficultyOverrides { cs: None, ar: None, od: None, hp: None },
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

/// lazer: DifficultyCalculator.Calculate, for the playable beatmap `beatmap` (already built for the mods' difficulty changes).
pub fn calculate(beatmap: &PlayableBeatmap, mods: &DiffMods) -> DiffAttributes {
    let map = &beatmap.objects;
    let clock_rate = mods.clock_rate;

    // lazer: CreateDifficultyHitObjects. The first jump is formed by the first two hitobjects of the map.
    let mut d = Vec::with_capacity(map.len().saturating_sub(1));
    for _ in 1..map.len() {
        let o = object::build(map, &d, clock_rate);
        d.push(o);
    }
    let objects = Objects { map, d };

    let hidden_fades_body = mods.hidden && !mods.hidden_only_fade_approach_circles;

    // lazer: CreateSkills
    let mut aim = skills::Aim::new(true);
    let mut aim_without_sliders = skills::Aim::new(false);
    let mut speed = skills::Speed::new();
    let mut reading = skills::Reading::new(hidden_fades_body);
    let mut flashlight = mods.flashlight.then(|| skills::Flashlight::new(map.len(), mods.hidden, hidden_fades_body));

    if map.is_empty() {
        return DiffAttributes { flashlight_difficulty: flashlight.is_some().then_some(0.0), ..DiffAttributes::default() };
    }

    for i in 0..objects.d.len() {
        aim.process(&objects, i);
        aim_without_sliders.process(&objects, i);
        speed.process(&objects, i);
        reading.process(&objects, i);
        if let Some(f) = flashlight.as_mut() {
            f.process(&objects, i);
        }
    }

    // lazer: OsuDifficultyCalculator.CreateDifficultyAttributes
    let aim_difficulty_value = aim.difficulty_value();
    let aim_no_sliders_difficulty_value = aim_without_sliders.difficulty_value();
    let speed_difficulty_value = speed.difficulty_value();
    let reading_difficulty_value = reading.difficulty_value();

    let aim_difficult_strain_count = aim.count_top_weighted_strains(aim_difficulty_value);
    let speed_difficult_strain_count = speed.count_top_weighted_object_difficulties(speed_difficulty_value);
    let reading_difficult_note_count = reading.count_top_weighted_object_difficulties(reading_difficulty_value);

    let speed_notes = speed.relevant_object_count();

    let aim_no_sliders_top_weighted_slider_count = aim_without_sliders.count_top_weighted_sliders(aim_no_sliders_difficulty_value);
    let aim_no_sliders_difficult_strain_count = aim_without_sliders.count_top_weighted_strains(aim_no_sliders_difficulty_value);
    let aim_top_weighted_slider_factor =
        aim_no_sliders_top_weighted_slider_count / mmax(1.0, aim_no_sliders_difficult_strain_count - aim_no_sliders_top_weighted_slider_count);

    let speed_top_weighted_slider_count = speed.count_top_weighted_sliders(speed_difficulty_value);
    let speed_top_weighted_slider_factor =
        speed_top_weighted_slider_count / mmax(1.0, speed_difficult_strain_count - speed_top_weighted_slider_count);

    let count_of = |f: fn(&HitObjectKind) -> bool| map.iter().filter(|o| f(&o.kind)).count() as u32;
    let hit_circle_count = count_of(|k| matches!(k, HitObjectKind::Circle));
    let slider_count = count_of(|k| matches!(k, HitObjectKind::Slider(_)));
    let spinner_count = count_of(|k| matches!(k, HitObjectKind::Spinner(_)));

    let difficult_sliders = aim.get_difficult_sliders();

    let aim_rating = calculate_aim_difficulty_rating(aim_difficulty_value);
    let aim_no_sliders_rating = calculate_aim_difficulty_rating(aim_no_sliders_difficulty_value);

    let slider_factor = if aim_difficulty_value > 0.0 { aim_no_sliders_rating / aim_rating } else { 1.0 };

    let speed_rating = calculate_difficulty_rating(speed_difficulty_value);
    let reading_rating = calculate_difficulty_rating(reading_difficulty_value);

    let flashlight_rating = flashlight.as_ref().map(|f| calculate_difficulty_rating(f.difficulty_value()));

    let base_aim_performance = difficulty_to_performance_cubic(aim_rating);
    let base_speed_performance = difficulty_to_performance_cubic(speed_rating);
    let base_reading_performance = difficulty_to_performance_cubic(reading_rating);

    let base_flashlight_performance = flashlight_rating.map_or(0.0, flashlight_difficulty_to_performance);

    let base_cognition_performance = sum_cognition_difficulty(base_reading_performance, base_flashlight_performance);

    let base_performance = norm(PERFORMANCE_NORM_EXPONENT, &[base_aim_performance, base_speed_performance, base_cognition_performance]);

    let star_rating = calculate_star_rating(base_performance);

    DiffAttributes {
        star_rating,
        max_combo: max_combo(beatmap),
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
        hit_circle_count,
        slider_count,
        spinner_count,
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

/// lazer: `beatmap.GetMaxCombo()`: every judgement that affects the combo (circles, spinners, and a slider's head, ticks, repeats and tail).
fn max_combo(beatmap: &PlayableBeatmap) -> u32 {
    beatmap
        .objects
        .iter()
        .map(|o| match &o.kind {
            HitObjectKind::Slider(s) => s.nested.len() as u32,
            _ => 1,
        })
        .sum()
}

/// The playable beatmap of `osu` for the difficulty-changing mods in `mods` (lazer: `WorkingBeatmap.GetPlayableBeatmap`).
pub fn playable(osu: &[u8], mods: &DiffMods) -> Result<PlayableBeatmap, osu_core::Error> {
    let core_mods = osu_core::Mods { hard_rock: mods.hard_rock, easy: mods.easy, hidden: mods.hidden, rate: 1.0, overrides: mods.overrides, ..osu_core::Mods::none() };
    osu_core::load_playable(osu, &core_mods)
}
