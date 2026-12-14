//! A stable (score v1) total score converted to lazers standardised score, as lazer stores it for a freshly imported stable replay.
//!
//! Proof level: PROVEN against the oracle command `legacy-score-convert` (golden
//! `reference/golden/stable-import/legacy-score-convert.json`, test `tests/legacy_score_golden.rs`: 333 cases over
//! 9 maps, both totals and the accuracy compared exactly, no tolerance). The parts it reuses are proven ones too —
//! the simulator in [`crate::diff::legacy`] (peppy stars, combo score) is the code the pp goldens compare, and the accuracy counts are
//! the ones stable's `.osr` stores.
//!
//! lazer: osu.Game/Database/StandardisedScoreMigrationTools.cs (UpdateFromLegacy, convertFromLegacyTotalScore, case 0 only)
//! lazer: osu.Game/Scoring/Legacy/LegacyScoreDecoder.cs (Parse: the counts, mods and LegacyTotalScore a fresh import carries)
//! lazer: osu.Game.Rulesets.Osu/Difficulty/OsuLegacyScoreSimulator.cs (Simulate, GetLegacyScoreMultiplier)
//! lazer: osu.Game.Rulesets.Osu/Scoring/OsuScoreMultiplierCalculatorV2.cs (the standardised mod multiplier, default settings)

use crate::diff;
use crate::PpError;

/// Stable mod bits (`LegacyMods`), as stored in a `.osr`.
const NO_FAIL: u32 = 1 << 0;
const EASY: u32 = 1 << 1;
const HIDDEN: u32 = 1 << 3;
const HARD_ROCK: u32 = 1 << 4;
const DOUBLE_TIME: u32 = 1 << 6;
const RELAX: u32 = 1 << 7;
const HALF_TIME: u32 = 1 << 8;
const NIGHTCORE: u32 = 1 << 9;
const FLASHLIGHT: u32 = 1 << 10;
const SPUN_OUT: u32 = 1 << 12;
const AUTOPILOT: u32 = 1 << 13;
const TARGET: u32 = 1 << 23;
const SCORE_V2: u32 = 1 << 29;

/// What a stable replay stores of a play (lazer: `LegacyScoreDecoder.Parse` reads the same fields from the `.osr`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LegacyScoreInput {
    /// lazer: `ScoreInfo.LegacyTotalScore` (stable's score v1; the decoder copies `TotalScore`, read as an `int32`, into it).
    pub legacy_total_score: i64,
    /// Stable mod bits (`LegacyMods`), as in the `.osr`.
    pub legacy_mods: u32,
    pub n300: u32,
    pub n100: u32,
    pub n50: u32,
    pub miss: u32,
    /// lazer: `ScoreInfo.MaxCombo` (a `uint16` in the `.osr`).
    pub max_combo: u32,
}

/// What lazer stores for the play after the conversion.
///
/// lazer: `ScoreInfo.TotalScore` and `ScoreInfo.TotalScoreWithoutMods` after `StandardisedScoreMigrationTools.UpdateFromLegacy`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct StandardisedScore {
    pub total_score: i64,
    pub total_score_without_mods: i64,
    /// lazer: `ScoreInfo.Accuracy`, recomputed by `StandardisedScoreMigrationTools.ComputeAccuracy` from the counts
    /// before the totals are converted (also on the Score V2 path, `UpdateFromLegacy` sets it first).
    pub accuracy: f64,
}

/// The standardised score lazer gives a freshly imported stable osu!standard play of the map in `osu_bytes` with the stable score in
/// `input`.
///
/// The path this mirrors, for a score `LegacyScoreDecoder.Parse` just decoded (file and line in the lazer source):
/// `IsLegacyScore` is set from the file version (`LegacyScoreDecoder.cs:57`, stable versions are below `FIRST_LAZER_VERSION` =
/// 30000000), the counts, total and combo are read (`:76-84`), the mods come from `ConvertFromLegacyMods` with Classic appended
/// (`:89-93`), and `LegacyTotalScore` copies the stable total (`:152-153`). `UpdateToLatestScoring` then takes the legacy branch
/// (`StandardisedScoreMigrationTools.cs:30-31`) straight to `UpdateFromLegacy` (`:58-67`): accuracy is recomputed from the counts
/// (`:64`, through `ComputeAccuracy` at `:441-452`; the `LegacyComboIncrease` padding `PopulateMaximumStatistics` adds at
/// `LegacyScoreDecoder.cs:266-278` does not affect accuracy, `HitResult.AffectsAccuracy` excludes it), and `convertFromLegacyTotalScore`
/// builds the playable beatmap for the mods (throwing on an empty one, `:110-111`), simulates the stable score attributes (`:113-115`),
/// and — Score V2 aside — runs the osu! case (`:132-350`). No version check of the database migration kind sits on this path: a fresh
/// import is always `IsLegacyScore`, so it always converts. The server overload (`UpdateFromLegacy` at `:83`, precomputed attributes)
/// is not the import path and differs only in where the attributes come from.
///
/// Errors, where lazer throws or has no deterministic answer: a map that does not decode or is not osu!standard (`PpError::Decode` /
/// `NotStandard`, as the crate's other entry points), a beatmap with no hit objects (lazer throws `InvalidOperationException`,
/// `PpError::InvalidScore`), a converted total below zero (lazer throws likewise), and the Target Practice bit, whose playable beatmap
/// lazer builds with a seed drawn at random (`OsuModTargetPractice.ApplyToBeatmap`), so lazer's own result varies per import.
///
/// Proof: PROVEN by `tests/legacy_score_golden.rs` against `reference/golden/stable-import/legacy-score-convert.json`
/// (oracle command `legacy-score-convert`: lazers own `PopulateMaximumStatistics` + `UpdateFromLegacy` over fixed inputs —
/// 9 maps including circles/slider/spinner synthetics, mod sets None / HD / HR / DT / HD+DT / EZ / HT / NF / SO / FL /
/// ScoreV2 / Relax, plays fc/mid/bad/zero — with `Accuracy`, `TotalScoreWithoutMods` and `TotalScore` compared exactly).
pub fn standardised_from_legacy(osu_bytes: &[u8], input: &LegacyScoreInput) -> Result<StandardisedScore, PpError> {
    LegacyScoreConverter::new(osu_bytes).convert(input)
}

/// A map prepared to convert many stable scores: the playable beatmap is parsed and simulated at most once per
/// Easy/Hard Rock variant (of the mods `ConvertFromLegacyMods` can yield, only Easy, Hard Rock and Target Practice
/// rebuild the playable beatmap - Classic only flags sliders, which changes no object, nested object or duration the
/// simulator reads - and the rate mods do not move its times; every other bit only changes the multipliers and the
/// accuracy/combo arithmetic of [`LegacyScoreConverter::convert`], which needs no map). Variants are built lazily on
/// first use, so one plain play parses the map once. [`standardised_from_legacy`] is this with a fresh converter per
/// call, so the two are bit-identical by construction.
pub struct LegacyScoreConverter {
    osu: Vec<u8>,
    /// One slot per (Easy, Hard Rock) pair, in that order: `None` until that variant was parsed and simulated.
    variants: [Option<Result<diff::legacy::LegacyPrefix, PpError>>; 4],
}

impl LegacyScoreConverter {
    /// A converter for the map in `osu_bytes`, nothing parsed yet (see the type docs).
    pub fn new(osu_bytes: &[u8]) -> Self {
        Self { osu: osu_bytes.to_vec(), variants: std::array::from_fn(|_| None) }
    }

    /// How many (Easy, Hard Rock) variants have been parsed and simulated so far (0..=4): the test hook for
    /// "one map, one parse".
    pub fn prepared_variants(&self) -> usize {
        self.variants.iter().filter(|v| v.is_some()).count()
    }

    /// [`standardised_from_legacy`] for this converter's map, reusing the variant `input`'s Easy/Hard Rock bits need.
    pub fn convert(&mut self, input: &LegacyScoreInput) -> Result<StandardisedScore, PpError> {
        let easy = input.legacy_mods & EASY != 0;
        let hard_rock = input.legacy_mods & HARD_ROCK != 0;
        let at = (usize::from(easy) << 1) | usize::from(hard_rock);
        if self.variants[at].is_none() {
            self.variants[at] = Some(simulate_variant(&self.osu, easy, hard_rock));
        }
        let attributes = self.variants[at].as_ref().expect("just filled").clone()?;
        if input.legacy_mods & TARGET != 0 {
            return Err(PpError::InvalidScore(
                "Target Practice seed is drawn at random by lazer, so the converted score is not deterministic".into(),
            ));
        }
        convert_with_attributes(input, &attributes)
    }
}

/// The simulator attributes of the map in `osu` under one Easy/Hard Rock variant (the parse [`standardised_from_legacy`] made per call).
fn simulate_variant(osu: &[u8], easy: bool, hard_rock: bool) -> Result<diff::legacy::LegacyPrefix, PpError> {
    // The playable beatmap for the converted mods (lazer: `beatmap.GetPlayableBeatmap(ruleset.RulesetInfo, score.Mods)`).
    // `Mods::diff_mods` reads exactly the Easy/Hard Rock bits for this (Hidden only changes fade-in, which the simulator
    // never reads, and the rate is forced to 1 in `diff::playable`). Unlike the crate's rating entry points there is no
    // suspicion refusal: lazer has none, and the simulator below is one linear pass.
    let mods = diff::DiffMods { easy, hard_rock, ..diff::DiffMods::NONE };
    let beatmap = diff::playable(osu, &mods).map_err(|e| match e {
        osu_core::Error::Unsupported(m) if m.starts_with("beatmap is for game mode") => PpError::NotStandard,
        e => PpError::Decode(e.to_string()),
    })?;
    if beatmap.objects.is_empty() {
        return Err(PpError::InvalidScore("Beatmap contains no hit objects!".into()));
    }
    // lazer: `sv1Simulator.Simulate(beatmap, playableBeatmap)` — peppy stars and drain from the map as written, the hits counted on the
    // playable beatmap (see `diff::legacy`, whose `peppy_stars` reads the original difficulty and the same object count and times).
    let mut attributes = diff::legacy::LegacyPrefix::new(diff::legacy::peppy_stars(&beatmap));
    for object in &beatmap.objects {
        attributes.add(object);
    }
    Ok(attributes)
}

/// The conversion arithmetic of [`standardised_from_legacy`] over one variant's simulator attributes.
fn convert_with_attributes(input: &LegacyScoreInput, attributes: &diff::legacy::LegacyPrefix) -> Result<StandardisedScore, PpError> {

    let score_v2 = input.legacy_mods & SCORE_V2 != 0;
    let legacy_mod_multiplier = legacy_score_multiplier(input.legacy_mods, score_v2);

    // lazer: `ComputeAccuracy` (`StandardisedScoreMigrationTools.cs:441-452`), which `UpdateFromLegacy` runs before the conversion on
    // every path (Score V2 included): integer base scores (300/100/50/0) over the decoder's statistics, whose maximum folds every
    // judgement into Great (the `LegacyComboIncrease` padding `PopulateMaximumStatistics` adds does not affect accuracy), so the
    // maximum is 300 a judgement and the result is 1 when there are none. The `.osr` counts are `uint16`, so lazers `int` sums cannot
    // wrap; in `i64` here the sums stay exact for every `u32` count this API accepts.
    let accuracy = {
        let base_score =
            i64::from(input.n300) * 300 + i64::from(input.n100) * 100 + i64::from(input.n50) * 50;
        let max_base_score = (i64::from(input.n300) + i64::from(input.n100) + i64::from(input.n50) + i64::from(input.miss)) * 300;
        if max_base_score == 0 { 1.0 } else { base_score as f64 / max_base_score as f64 }
    };

    // lazer: the `ModScoreV2` early return of the `WorkingBeatmap` overload (a stable score can carry the bit): the stable total is
    // kept, and the without-mods total is it divided by the legacy multiplier. A zero multiplier (Relax/Autopilot) divides by zero in
    // lazer too; the float-to-int casts then saturate (`NaN` to 0), as Rust's `as` casts do.
    if score_v2 {
        return Ok(StandardisedScore {
            total_score: input.legacy_total_score,
            total_score_without_mods: (input.legacy_total_score as f64 / legacy_mod_multiplier).round_ties_even() as i64,
            accuracy,
        });
    }

    // lazer: convertFromLegacyTotalScore(score, ruleset, difficulty, attributes), osu! case. `Math.Round` is round-half-to-even.
    let maximum_legacy_accuracy_score = i64::from(attributes.accuracy_score());
    let maximum_legacy_combo_score = (attributes.combo_score_long() as f64 * legacy_mod_multiplier).round_ties_even() as i64;
    // lazer: `attributes.BonusScoreRatio`, set by the simulator to `standardisedBonusScore / legacyBonusScore`, 0 when there is none.
    let maximum_legacy_bonus_ratio = if attributes.bonus_score() == 0 {
        0.0
    } else {
        f64::from(attributes.standardised_bonus_score()) / f64::from(attributes.bonus_score())
    };
    let maximum_legacy_bonus_score = i64::from(attributes.bonus_score());

    let legacy_accuracy_score = maximum_legacy_accuracy_score as f64 * accuracy;

    let combo_denominator = maximum_legacy_combo_score.wrapping_add(maximum_legacy_bonus_score);
    let combo_proportion = if combo_denominator > 0 {
        cmax(input.legacy_total_score as f64 - legacy_accuracy_score, 0.0) / combo_denominator as f64
    } else {
        // No combo score to take a proportion of: 0 when the mods zero the legacy multiplier, 1 otherwise.
        if legacy_mod_multiplier == 0.0 { 0.0 } else { 1.0 }
    };

    let maximum_legacy_base_score = maximum_legacy_accuracy_score.wrapping_add(maximum_legacy_combo_score);
    let bonus_proportion = cmax(0.0, input.legacy_total_score.wrapping_sub(maximum_legacy_base_score) as f64 * maximum_legacy_bonus_ratio);

    // lazer: `ScoreProcessor.COMBO_EXPONENT` is 0.5.
    const COMBO_EXPONENT: f64 = 0.5;
    // lazer: `score.MaxCombo` and `attributes.MaxCombo` as doubles in `Math.Pow`.
    let score_max_combo = f64::from(input.max_combo);
    let maximum_legacy_combo = f64::from(attributes.max_combo());

    let converted_total_score_without_mods = if input.max_combo == 0 || accuracy == 0.0 {
        (500000.0 * accuracy.powf(5.0) + bonus_proportion).round_ties_even() as i64
    } else if combo_denominator == 0 {
        (500000.0 * combo_proportion + 500000.0 * accuracy.powf(5.0) + bonus_proportion).round_ties_even() as i64
    } else {
        let maximum_achievable_combo_portion_in_score_v1 = maximum_legacy_combo.powf(2.0);
        let maximum_achievable_combo_portion_in_standardised_score = maximum_legacy_combo.powf(1.0 + COMBO_EXPONENT);

        let combo_portion_from_longest_combo_in_score_v1 = score_max_combo.powf(2.0);
        let combo_portion_from_longest_combo_in_standardised_score = score_max_combo.powf(1.0 + COMBO_EXPONENT);

        let combo_portion_in_score_v1 = cmax(
            maximum_achievable_combo_portion_in_score_v1 * combo_proportion / accuracy,
            combo_portion_from_longest_combo_in_score_v1,
        );

        let maximum_occurrences_of_longest_combo = (combo_portion_in_score_v1 / combo_portion_from_longest_combo_in_score_v1).floor();
        let combo_portion_from_repeated_longest_combos_in_score_v1 = maximum_occurrences_of_longest_combo * combo_portion_from_longest_combo_in_score_v1;

        let remaining_combo_portion_in_score_v1 = combo_portion_in_score_v1 - combo_portion_from_repeated_longest_combos_in_score_v1;
        let remaining_combo = remaining_combo_portion_in_score_v1.sqrt();
        let remaining_combo_portion_in_standardised_score = remaining_combo.powf(1.0 + COMBO_EXPONENT);

        let score_based_estimate_of_combo_portion_in_standardised_score = maximum_occurrences_of_longest_combo * combo_portion_from_longest_combo_in_standardised_score
            + remaining_combo_portion_in_standardised_score;

        let remaining_combo_portion_in_score_v1 = combo_portion_in_score_v1 - combo_portion_from_longest_combo_in_score_v1;
        let remaining_count_of_objects_giving_combo = i64::from(attributes.max_combo())
            .wrapping_sub(i64::from(input.max_combo))
            .wrapping_sub(i64::from(input.miss));
        let length_of_remaining_combos = if remaining_count_of_objects_giving_combo > 0 {
            remaining_combo_portion_in_score_v1 / remaining_count_of_objects_giving_combo as f64
        } else {
            0.0
        };
        let remaining_combo_portion_in_standardised_score = remaining_count_of_objects_giving_combo as f64 * length_of_remaining_combos.powf(COMBO_EXPONENT);

        let object_count_based_estimate_of_combo_portion_in_standardised_score =
            combo_portion_from_longest_combo_in_standardised_score + remaining_combo_portion_in_standardised_score;

        let score_based_estimate_of_combo_portion_in_standardised_score = cclamp(
            score_based_estimate_of_combo_portion_in_standardised_score,
            0.0,
            maximum_achievable_combo_portion_in_standardised_score,
        );
        let object_count_based_estimate_of_combo_portion_in_standardised_score = cclamp(
            object_count_based_estimate_of_combo_portion_in_standardised_score,
            0.0,
            maximum_achievable_combo_portion_in_standardised_score,
        );

        let lower_estimate_of_combo_portion_in_standardised_score =
            cmin(score_based_estimate_of_combo_portion_in_standardised_score, object_count_based_estimate_of_combo_portion_in_standardised_score);
        let upper_estimate_of_combo_portion_in_standardised_score =
            cmax(score_based_estimate_of_combo_portion_in_standardised_score, object_count_based_estimate_of_combo_portion_in_standardised_score);

        let estimated_combo_portion_in_standardised_score = cmin(
            0.3 * lower_estimate_of_combo_portion_in_standardised_score + 0.7 * upper_estimate_of_combo_portion_in_standardised_score,
            1.2 * (lower_estimate_of_combo_portion_in_standardised_score + upper_estimate_of_combo_portion_in_standardised_score) / 2.0,
        );

        let new_combo_score_proportion = estimated_combo_portion_in_standardised_score / maximum_achievable_combo_portion_in_standardised_score;

        (500000.0 * new_combo_score_proportion * accuracy + 500000.0 * accuracy.powf(5.0) + bonus_proportion).round_ties_even() as i64
    };

    if converted_total_score_without_mods < 0 {
        return Err(PpError::InvalidScore(format!(
            "Total score conversion operation returned invalid total of {converted_total_score_without_mods}"
        )));
    }

    let mod_multiplier = standardised_score_multiplier(input.legacy_mods);
    Ok(StandardisedScore {
        total_score: (converted_total_score_without_mods as f64 * mod_multiplier).round_ties_even() as i64,
        total_score_without_mods: converted_total_score_without_mods,
        accuracy,
    })
}

/// lazer: OsuLegacyScoreSimulator.GetLegacyScoreMultiplier, over the mods `ConvertFromLegacyMods` yields from the stable bits (in its
/// order, with the decoder's appended Classic, which the switch does not mention): Nightcore when its bit is set, else Double Time, then
/// Autopilot, Easy, Flashlight, Half Time, Hard Rock, Hidden, No Fail, Relax, Spun Out. Relax and Autopilot zero the multiplier outright.
/// Bits the converter does not map (Sudden Death, Perfect, Autoplay, Cinema, Touch Device, Random, Mirror, the key bits, …
/// — Mirror and Random included, the converter never yields them) contribute nothing.
fn legacy_score_multiplier(bits: u32, score_v2: bool) -> f64 {
    let mut multiplier = 1.0;
    if bits & (NIGHTCORE | DOUBLE_TIME) != 0 {
        multiplier *= if score_v2 { 1.20 } else { 1.12 };
    }
    if bits & AUTOPILOT != 0 {
        return 0.0;
    }
    if bits & EASY != 0 {
        multiplier *= 0.5;
    }
    if bits & FLASHLIGHT != 0 {
        multiplier *= 1.12;
    }
    if bits & HALF_TIME != 0 {
        multiplier *= 0.3;
    }
    if bits & HARD_ROCK != 0 {
        multiplier *= if score_v2 { 1.10 } else { 1.06 };
    }
    if bits & HIDDEN != 0 {
        multiplier *= 1.06;
    }
    if bits & NO_FAIL != 0 {
        multiplier *= if score_v2 { 1.0 } else { 0.5 };
    }
    if bits & RELAX != 0 {
        return 0.0;
    }
    if bits & SPUN_OUT != 0 {
        multiplier *= 0.9;
    }
    multiplier
}

/// lazer: OsuScoreMultiplierCalculatorV2.CalculateFor over the converted mods with their default settings, Classic included (the decoder
/// appends it to every stable score; its `ClassicNoteLock` defaults on, worth 0.985). The calculator is chosen by
/// `OsuRuleset.CreateScoreMultiplierCalculator` as V2 here because the conversion's `ScoreMultiplierContext` carries no score.
/// Lazer multiplies the single-mod factors in hash-set order, which can differ from the converter order used here by an ulp; that can
/// only move the rounded total when the product lands exactly on a `.5`, which lazer itself does not settle deterministically. None of
/// the V2 combinations (Hidden with Blinds/Wiggle/…, Flashlight with Freeze Frame, …) can arise from stable bits plus Classic.
fn standardised_score_multiplier(bits: u32) -> f64 {
    let mut multiplier = 1.0;
    if bits & (NIGHTCORE | DOUBLE_TIME) != 0 {
        multiplier *= double_time_multiplier(1.5);
    }
    if bits & AUTOPILOT != 0 {
        multiplier *= 0.1;
    }
    if bits & EASY != 0 {
        multiplier *= easy_multiplier();
    }
    if bits & FLASHLIGHT != 0 {
        multiplier *= flashlight_multiplier();
    }
    if bits & HALF_TIME != 0 {
        multiplier *= half_time_multiplier(0.75);
    }
    if bits & HARD_ROCK != 0 {
        multiplier *= 1.09;
    }
    if bits & HIDDEN != 0 {
        multiplier *= 1.04;
    }
    if bits & NO_FAIL != 0 {
        multiplier *= 0.5;
    }
    if bits & RELAX != 0 {
        multiplier *= 0.1;
    }
    if bits & SPUN_OUT != 0 {
        multiplier *= 0.95;
    }
    multiplier *= 0.985;
    multiplier
}

/// lazer: OsuScoreMultiplierCalculatorV2.easyMultiplier, at `OsuModEasy`'s defaults: retries 2 is the bindable's default, so the
/// reduction `0.1 * max(0, retries - default)` is 0 and the floored-at-0.4 base is 0.8.
fn easy_multiplier() -> f64 {
    0.8
}

/// lazer: OsuScoreMultiplierCalculatorV2.flashlightMultiplier, at `OsuModFlashlight`'s defaults: size multiplier 1 gives
/// `1.2 - 0.2 * (1 - 1)`, clamped to [1.02, 1.2], and combo-based size is on, so it stands at 1.2.
fn flashlight_multiplier() -> f64 {
    1.2
}

/// lazer: OsuScoreMultiplierCalculatorV2.halfTimeMultiplier (Half Time's default speed change is 0.75).
fn half_time_multiplier(speed_change: f64) -> f64 {
    (speed_change * 20.0) as i32 as f64 / 20.0 * 1.4 - 0.5
}

/// lazer: OsuScoreMultiplierCalculatorV2.doubleTimeMultiplier (Double Time and Nightcore default to 1.5, which takes no penalty).
fn double_time_multiplier(speed_change: f64) -> f64 {
    let value = (speed_change * 10.0) as i32 as f64 / 10.0;
    let penalty = if value != 1.5 && value != 1.0 { 0.01 } else { 0.0 };
    (value - 1.0) * 0.46 + 1.0 - penalty
}

/// lazer: `Math.Max` on doubles, which propagates `NaN` (Rust's `f64::max` would drop it).
fn cmax(a: f64, b: f64) -> f64 {
    if a.is_nan() || b.is_nan() {
        f64::NAN
    } else if a < b {
        b
    } else {
        a
    }
}

/// lazer: `Math.Min` on doubles, which propagates `NaN` (Rust's `f64::min` would drop it).
fn cmin(a: f64, b: f64) -> f64 {
    if a.is_nan() || b.is_nan() {
        f64::NAN
    } else if a > b {
        b
    } else {
        a
    }
}

/// lazer: `Math.Clamp` on doubles (a `NaN` value passes through, as the comparisons both fail).
fn cclamp(value: f64, min: f64, max: f64) -> f64 {
    if value < min {
        min
    } else if value > max {
        max
    } else {
        value
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Mods, diff};

    /// A v14 map of circles every `step` ms from `start`, difficulty HP5/CS4/OD5/AR5 — peppy stars 4 for 20 circles (drain 9 s,
    /// ratio clamped at 16: round((5+5+4+16)/38*5) = 4), so its simulator attributes by hand are accuracy 6000 and combo score
    /// 12*4*(0+0+1+…+18) = 8208 over combo 20.
    fn circles_map(count: u32) -> Vec<u8> {
        let mut s = String::from("osu file format v14\n\n[General]\nMode: 0\n\n[Difficulty]\nHPDrainRate:5\nCircleSize:4\nOverallDifficulty:5\nApproachRate:5\nSliderMultiplier:1.4\nSliderTickRate:1\n\n[TimingPoints]\n0,500,4,1,0,100,1,0\n\n[HitObjects]\n");
        for i in 0..count {
            s.push_str(&format!("256,192,{},1,0,0:0:0:0:\n", 1000 + i * 500));
        }
        s.into_bytes()
    }

    /// One 4 s spinner and nothing else (peppy stars 4, as above: drain 0 takes the same clamp).
    fn spinner_map() -> Vec<u8> {
        "osu file format v14\n\n[General]\nMode: 0\n\n[Difficulty]\nHPDrainRate:5\nCircleSize:4\nOverallDifficulty:5\nApproachRate:5\nSliderMultiplier:1.4\nSliderTickRate:1\n\n[TimingPoints]\n0,500,4,1,0,100,1,0\n\n[HitObjects]\n256,192,1000,8,0,5000,0:0:0:0:\n".into()
    }

    fn input(legacy_total_score: i64, legacy_mods: u32, n300: u32, n100: u32, n50: u32, miss: u32, max_combo: u32) -> LegacyScoreInput {
        LegacyScoreInput { legacy_total_score, legacy_mods, n300, n100, n50, miss, max_combo }
    }

    /// The simulator's attributes of a map under stable `bits`, and its object count (the counts a full combo's stable total is built from).
    fn simulator_attributes(osu: &[u8], bits: u32) -> (usize, diff::legacy::LegacyPrefix) {
        let mods = Mods { bits, ..Mods::NOMOD };
        let beatmap = diff::playable(osu, &mods.diff_mods()).unwrap();
        let mut prefix = diff::legacy::LegacyPrefix::new(diff::legacy::peppy_stars(&beatmap));
        for object in &beatmap.objects {
            prefix.add(object);
        }
        (beatmap.objects.len(), prefix)
    }

    /// A mixed play on the 20-circle map, expected values computed by transcribing lazers formulas independently (a Python mirror of
    /// `convertFromLegacyTotalScore` case 0 over the hand attributes above): accuracy (14*300 + 2*100 + 50)/6000, legacy total 9000,
    /// combo proportion (9000 − 6000·acc)/8208, then the two combo estimates.
    #[test]
    fn mixed_play_on_circles_matches_the_formulas() {
        let got = standardised_from_legacy(&circles_map(20), &input(9000, 0, 14, 2, 1, 3, 9)).unwrap();
        assert_eq!(got, StandardisedScore { total_score: 450451, total_score_without_mods: 457311, accuracy: 4450.0 / 6000.0 });
    }

    /// A full combo with accuracy 1: the combo proportion is 1, both estimates clamp to the maximum, so without mods is 500000 + 500000
    /// (plus the standardised bonus, none here); with mods is that times Classic's 0.985, the only mod a no-mod stable score carries.
    #[test]
    fn full_combo_is_a_million_without_mods() {
        let got = standardised_from_legacy(&circles_map(20), &input(14208, 0, 20, 0, 0, 0, 20)).unwrap();
        assert_eq!(got, StandardisedScore { total_score: 985000, total_score_without_mods: 1000000, accuracy: 1.0 });

        // Hidden: stable's total is (6000 + 8208) * 1.06 = 15060.48, filed as 15060; the proportion comes out above 1 and clamps back,
        // the standardised multiplier is 1.04 (Hidden) * 0.985 (Classic).
        let got = standardised_from_legacy(&circles_map(20), &input(15060, HIDDEN, 20, 0, 0, 0, 20)).unwrap();
        assert_eq!(got, StandardisedScore { total_score: 1024400, total_score_without_mods: 1000000, accuracy: 1.0 });

        // A negative stable total clamps the combo portion from below at the longest combo's own worth: still a million.
        let got = standardised_from_legacy(&circles_map(20), &input(-1000, 0, 20, 0, 0, 0, 20)).unwrap();
        assert_eq!(got, StandardisedScore { total_score: 985000, total_score_without_mods: 1000000, accuracy: 1.0 });
    }

    /// The 4 s spinner by hand: 63 half spins possible, bonus ticks at half spins 17, 19, …, 63 (24 of them), small ticks at the even
    /// half spins 2..62 (31; the bonus ones are odd) — legacy bonus 24*1100 + 31*100 = 29500, standardised 24*50 + 31*10 = 1510,
    /// accuracy score 300, combo score 0 (combo 0 when the spinner's own multiplier applies), max combo 1. A full combo's stable total
    /// is 29800; the conversion gives 500000 + 500000 + 1510 without mods.
    #[test]
    fn spinner_bonus_and_full_combo() {
        let (_, prefix) = simulator_attributes(&spinner_map(), 0);
        assert_eq!(prefix.accuracy_score(), 300);
        assert_eq!(prefix.combo_score_long(), 0);
        assert_eq!(prefix.bonus_score(), 29500);
        assert_eq!(prefix.standardised_bonus_score(), 1510);
        assert_eq!(prefix.max_combo(), 1);

        let got = standardised_from_legacy(&spinner_map(), &input(29800, 0, 1, 0, 0, 0, 1)).unwrap();
        assert_eq!(got, StandardisedScore { total_score: 986487, total_score_without_mods: 1001510, accuracy: 1.0 });

        // No bonus earned in the stable total (300 filed): the bonus proportion is 0 and the longest-combo clamp still gives a million.
        let got = standardised_from_legacy(&spinner_map(), &input(300, 0, 1, 0, 0, 0, 1)).unwrap();
        assert_eq!(got, StandardisedScore { total_score: 985000, total_score_without_mods: 1000000, accuracy: 1.0 });
    }

    /// One long slider with repeats: the simulator counts every nested object (30 a head/repeat/tail, 10 a tick, 300 the slider), and a
    /// full combo of it converts to a million, ticks and all.
    #[test]
    fn slider_ticks_and_repeats() {
        let osu: Vec<u8> = "osu file format v14\n\n[General]\nMode: 0\n\n[Difficulty]\nHPDrainRate:5\nCircleSize:4\nOverallDifficulty:5\nApproachRate:5\nSliderMultiplier:1.4\nSliderTickRate:1\n\n[TimingPoints]\n0,500,4,1,0,100,1,0\n\n[HitObjects]\n256,192,1000,2,0,B|306:192|356:192|406:192,3,800,0:0:0:0:\n".into();
        let mods = Mods::NOMOD;
        let beatmap = diff::playable(&osu, &mods.diff_mods()).unwrap();
        let slider = match &beatmap.objects[0].kind {
            osu_core::HitObjectKind::Slider(s) => s,
            other => panic!("expected a slider, got {other:?}"),
        };
        let ticks = slider.nested.iter().filter(|n| n.kind == osu_core::NestedKind::Tick).count() as i32;
        assert!(ticks > 0 && slider.repeat_count > 0, "the slider must generate ticks and repeats: {slider:?}");

        let (objects, prefix) = simulator_attributes(&osu, 0);
        assert_eq!(objects, 1);
        assert_eq!(prefix.accuracy_score(), 300 + 30 * (slider.nested.len() as i32 - ticks) + 10 * ticks);
        assert_eq!(prefix.max_combo(), slider.nested.len() as i32);
        assert_eq!(prefix.bonus_score(), 0);

        let legacy_total = i64::from(prefix.accuracy_score()) + prefix.combo_score_long() + i64::from(prefix.bonus_score());
        let got = standardised_from_legacy(&osu, &input(legacy_total, 0, 1, 0, 0, 0, prefix.max_combo() as u32)).unwrap();
        assert_eq!(got, StandardisedScore { total_score: 985000, total_score_without_mods: 1000000, accuracy: 1.0 });
    }

    /// The zero branches: no judgements at all has accuracy 1 in lazer (`ComputeAccuracy` on an empty maximum), so it converts to the
    /// accuracy half alone; max combo 0 or accuracy 0 drops the combo half; Relax zeroes the legacy multiplier, which lands in the
    /// zero-denominator branch with combo proportion 0.
    #[test]
    fn zero_branches() {
        let got = standardised_from_legacy(&circles_map(20), &input(0, 0, 0, 0, 0, 0, 0)).unwrap();
        assert_eq!(got, StandardisedScore { total_score: 492500, total_score_without_mods: 500000, accuracy: 1.0 });

        let got = standardised_from_legacy(&circles_map(20), &input(0, 0, 0, 0, 0, 20, 0)).unwrap();
        assert_eq!(got, StandardisedScore { total_score: 0, total_score_without_mods: 0, accuracy: 0.0 });

        let got = standardised_from_legacy(&circles_map(20), &input(0, 0, 20, 0, 0, 0, 0)).unwrap();
        assert_eq!(got, StandardisedScore { total_score: 492500, total_score_without_mods: 500000, accuracy: 1.0 });

        let got = standardised_from_legacy(&circles_map(20), &input(14208, RELAX, 20, 0, 0, 0, 20)).unwrap();
        assert_eq!(got, StandardisedScore { total_score: 49250, total_score_without_mods: 500000, accuracy: 1.0 });
    }

    /// Score V2 keeps the stable total and divides it by the legacy multiplier (with the Score V2 factors: Hard Rock 1.10).
    #[test]
    fn score_v2_keeps_the_stable_total() {
        let got = standardised_from_legacy(&circles_map(20), &input(14208, SCORE_V2, 20, 0, 0, 0, 20)).unwrap();
        assert_eq!(got, StandardisedScore { total_score: 14208, total_score_without_mods: 14208, accuracy: 1.0 });

        let got = standardised_from_legacy(&circles_map(20), &input(15060, SCORE_V2 | HIDDEN, 20, 0, 0, 0, 20)).unwrap();
        assert_eq!(got, StandardisedScore { total_score: 15060, total_score_without_mods: 14208, accuracy: 1.0 });

        let got = standardised_from_legacy(&circles_map(20), &input(15629, SCORE_V2 | HARD_ROCK, 20, 0, 0, 0, 20)).unwrap();
        assert_eq!(got, StandardisedScore { total_score: 15629, total_score_without_mods: 14208, accuracy: 1.0 });
    }

    /// Bits `ConvertFromLegacyMods` does not map change nothing (key bits, the sign bit); Nightcore's bit takes Nightcore's place when
    /// both rate bits are set, so DT|NC converts like NC alone.
    #[test]
    fn unmapped_bits_change_nothing() {
        let plain = standardised_from_legacy(&circles_map(20), &input(9000, 0, 14, 2, 1, 3, 9)).unwrap();
        for bits in [(1u32 << 15) | (1 << 24), 1 << 31, DOUBLE_TIME | NIGHTCORE] {
            let expected_bits = if bits == DOUBLE_TIME | NIGHTCORE { NIGHTCORE } else { bits };
            let got = standardised_from_legacy(&circles_map(20), &input(9000, expected_bits, 14, 2, 1, 3, 9)).unwrap();
            let with_bits = standardised_from_legacy(&circles_map(20), &input(9000, bits, 14, 2, 1, 3, 9)).unwrap();
            assert_eq!(with_bits, got, "bits {bits:#x}");
            if bits != DOUBLE_TIME | NIGHTCORE {
                assert_eq!(with_bits, plain, "bits {bits:#x}");
            }
        }
    }

    /// Refusals: garbage does not decode, another mode is not standard, an empty map has no objects to convert (lazer's throw), and
    /// Target Practice's random seed makes lazers own answer vary, so it is refused rather than guessed.
    #[test]
    fn refusals() {
        // The crate's decoder is lenient, so garbage decodes as an empty standard map: the same refusal as an empty map below (lazer
        // throws on decoding instead, and on the empty beatmap at conversion).
        let garbage = standardised_from_legacy(b"not a map", &input(0, 0, 0, 0, 0, 0, 0));
        assert!(matches!(garbage, Err(PpError::InvalidScore(_))), "garbage: {garbage:?}");
        let mania = b"osu file format v14\n\n[General]\nMode: 3\n\n[HitObjects]\n256,192,1000,1,0,0:0:0:0:\n";
        assert_eq!(standardised_from_legacy(mania, &input(0, 0, 1, 0, 0, 0, 1)), Err(PpError::NotStandard));
        assert!(matches!(
            standardised_from_legacy(&circles_map(0), &input(0, 0, 0, 0, 0, 0, 0)),
            Err(PpError::InvalidScore(_)) | Err(PpError::Decode(_))
        ));
        assert!(matches!(
            standardised_from_legacy(&circles_map(20), &input(9000, TARGET, 14, 2, 1, 3, 9)),
            Err(PpError::InvalidScore(_))
        ));
    }

    /// Absurd inputs convert without panicking (the `.osr` fields are narrower than these, but nothing may crash): huge counts, totals
    /// and combos saturate where lazers casts do.
    #[test]
    fn absurd_inputs_do_not_panic() {
        for (legacy, counts) in [
            (i64::MAX, (u32::MAX, u32::MAX, u32::MAX, u32::MAX, u32::MAX)),
            (i64::MIN, (0, 0, 0, u32::MAX, 0)),
            (0, (u32::MAX, 0, 0, 0, 1)),
        ] {
            let (n300, n100, n50, miss, max_combo) = counts;
            let got = standardised_from_legacy(&circles_map(20), &input(legacy, 0, n300, n100, n50, miss, max_combo));
            assert!(got.is_ok(), "legacy {legacy} counts {counts:?}: {got:?}");
        }
        // Score V2 with Relax divides by the zero legacy multiplier, as lazer does.
        let got = standardised_from_legacy(&circles_map(20), &input(14208, SCORE_V2 | RELAX, 20, 0, 0, 0, 20)).unwrap();
        assert_eq!(got.total_score, 14208);
    }

    /// The prepared converter gives bit-identical answers to the one-shot function over the maps and mods the tests
    /// above use (circles, spinner, a reference map under its mod sets, Score V2, Target Practice, both map mods at
    /// once, and the refusals).
    #[test]
    fn prepared_converter_matches_the_one_shot_function() {
        let inputs = [
            input(9000, 0, 14, 2, 1, 3, 9),
            input(14208, 0, 20, 0, 0, 0, 20),
            input(15060, HIDDEN, 20, 0, 0, 0, 20),
            input(9000, HARD_ROCK, 14, 2, 1, 3, 9),
            input(9000, EASY, 14, 2, 1, 3, 9),
            input(9000, EASY | HARD_ROCK, 14, 2, 1, 3, 9),
            input(9000, HIDDEN | DOUBLE_TIME, 14, 2, 1, 3, 9),
            input(15629, SCORE_V2 | HARD_ROCK, 20, 0, 0, 0, 20),
            input(14208, SCORE_V2 | RELAX, 20, 0, 0, 0, 20),
            input(9000, TARGET, 14, 2, 1, 3, 9),
            input(0, 0, 0, 0, 0, 0, 0),
        ];
        for osu in [circles_map(20), spinner_map(), circles_map(0)] {
            let mut converter = LegacyScoreConverter::new(&osu);
            for inp in &inputs {
                assert_eq!(converter.convert(inp), standardised_from_legacy(&osu, inp), "input {inp:?}");
            }
        }
        // garbage and another mode refuse the same way through both doors
        let mania: &[u8] = b"osu file format v14\n\n[General]\nMode: 3\n\n[HitObjects]\n256,192,1000,1,0,0:0:0:0:\n";
        for osu in [&b"not a map"[..], mania] {
            let mut converter = LegacyScoreConverter::new(osu);
            let inp = input(0, 0, 1, 0, 0, 0, 1);
            assert_eq!(converter.convert(&inp), standardised_from_legacy(osu, &inp));
        }
        // a reference map under the mod sets of `reference_map_under_mods`
        if let Ok(osu) = std::fs::read(map_dir().join("long_hard.osu")) {
            let (objects, prefix) = simulator_attributes(&osu, 0);
            let legacy_total = i64::from(prefix.accuracy_score()) + prefix.combo_score_long() + i64::from(prefix.bonus_score());
            let mut converter = LegacyScoreConverter::new(&osu);
            for bits in [0, HIDDEN, HARD_ROCK, DOUBLE_TIME, HIDDEN | DOUBLE_TIME, EASY, HALF_TIME, NO_FAIL, SPUN_OUT, FLASHLIGHT, SCORE_V2 | HARD_ROCK] {
                let inp = input(legacy_total, bits, objects as u32, 0, 0, 0, prefix.max_combo() as u32);
                assert_eq!(converter.convert(&inp), standardised_from_legacy(&osu, &inp), "bits {bits}");
            }
        }
    }

    /// One parse per Easy/Hard Rock variant: plain, Hidden and Double Time plays share one, Hard Rock and Easy each
    /// parse their own.
    #[test]
    fn prepared_converter_parses_each_variant_once() {
        let mut converter = LegacyScoreConverter::new(&circles_map(20));
        assert_eq!(converter.prepared_variants(), 0);
        converter.convert(&input(9000, 0, 14, 2, 1, 3, 9)).unwrap();
        converter.convert(&input(9000, HIDDEN, 14, 2, 1, 3, 9)).unwrap();
        converter.convert(&input(9000, DOUBLE_TIME, 14, 2, 1, 3, 9)).unwrap();
        assert_eq!(converter.prepared_variants(), 1, "no map modifier, one parse");
        converter.convert(&input(9000, HARD_ROCK, 14, 2, 1, 3, 9)).unwrap();
        converter.convert(&input(9000, HARD_ROCK | HIDDEN, 14, 2, 1, 3, 9)).unwrap();
        assert_eq!(converter.prepared_variants(), 2, "Hard Rock parses once more");
        converter.convert(&input(9000, EASY, 14, 2, 1, 3, 9)).unwrap();
        assert_eq!(converter.prepared_variants(), 3, "Easy parses once more");
    }

    fn map_dir() -> std::path::PathBuf {
        crate::manifest_dir().join("../../reference/maps")
    }

    /// On the reference maps (circles and sliders, repeats, spinners, breaks): a full combo's stable total (the simulator's accuracy +
    /// combo + bonus) converts to a million plus the standardised bonus, and the simulator's long combo score is the difficulty
    /// calculator's `MaximumLegacyComboScore` the pp goldens prove.
    #[test]
    fn full_combo_on_reference_maps() {
        let mut checked = 0;
        for name in ["linear.osu", "repeat_sliders.osu", "snd_spin.osu", "spinner_heavy.osu", "long_hard.osu", "stacks.osu"] {
            let Ok(osu) = std::fs::read(map_dir().join(name)) else { continue };
            checked += 1;
            let (objects, prefix) = simulator_attributes(&osu, 0);
            let mods = Mods::NOMOD;
            let beatmap = diff::playable(&osu, &mods.diff_mods()).unwrap();
            let difficulty = diff::calculate(&beatmap, &diff::DiffMods::NONE);
            assert_eq!(prefix.combo_score_long() as f64, difficulty.maximum_legacy_combo_score, "{name}: combo score");

            let legacy_total = i64::from(prefix.accuracy_score()) + prefix.combo_score_long() + i64::from(prefix.bonus_score());
            let got = standardised_from_legacy(&osu, &input(legacy_total, 0, objects as u32, 0, 0, 0, prefix.max_combo() as u32))
                .unwrap_or_else(|e| panic!("{name}: {e}"));
            let without = 1000000 + i64::from(prefix.standardised_bonus_score());
            assert_eq!(got.total_score_without_mods, without, "{name}: without mods");
            assert_eq!(got.total_score, (without as f64 * 0.985).round_ties_even() as i64, "{name}: with mods");
        }
        assert!(checked > 0, "no reference map was read");
    }

    /// The same play under every mod lazer's converter can yield from the brief's list: the with-mods total is the without-mods total
    /// times the standardised multiplier (factors below by hand from `OsuScoreMultiplierCalculatorV2` at default settings, in converter
    /// order, Classic's 0.985 last).
    #[test]
    fn reference_map_under_mods() {
        let Ok(osu) = std::fs::read(map_dir().join("long_hard.osu")) else { return };
        let dt = (1.5f64 - 1.0) * 0.46 + 1.0;
        let ht = (0.75f64 * 20.0) as i32 as f64 / 20.0 * 1.4 - 0.5;
        let cases: [(u32, f64); 10] = [
            (0, 0.985),
            (HIDDEN, 1.04 * 0.985),
            (HARD_ROCK, 1.09 * 0.985),
            (DOUBLE_TIME, dt * 0.985),
            (HIDDEN | DOUBLE_TIME, dt * 1.04 * 0.985),
            (EASY, 0.8 * 0.985),
            (HALF_TIME, ht * 0.985),
            (NO_FAIL, 0.5 * 0.985),
            (SPUN_OUT, 0.95 * 0.985),
            (FLASHLIGHT, 1.2 * 0.985),
        ];
        let (objects, prefix) = simulator_attributes(&osu, 0);
        let legacy_total = i64::from(prefix.accuracy_score()) + prefix.combo_score_long() + i64::from(prefix.bonus_score());
        for (bits, multiplier) in cases {
            let got = standardised_from_legacy(&osu, &input(legacy_total, bits, objects as u32, 0, 0, 0, prefix.max_combo() as u32))
                .unwrap_or_else(|e| panic!("bits {bits}: {e}"));
            assert!(got.total_score_without_mods >= 0, "bits {bits}: {got:?}");
            assert_eq!(
                got.total_score,
                (got.total_score_without_mods as f64 * multiplier).round_ties_even() as i64,
                "bits {bits}: {}",
                got.total_score_without_mods
            );
        }
    }
}
