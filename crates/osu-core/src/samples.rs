//! Hit sounds: which samples lazer attaches to every hit object and nested object, and the file names
//! it asks the skin for.
//!
//! lazer: osu.Game/Audio/HitSampleInfo.cs, osu.Game/Rulesets/Objects/Legacy/ConvertHitObjectParser.cs
//! (`LegacyHitSampleInfo`, `FileHitSampleInfo`, `convertSoundType`, `readCustomSampleBanks`),
//! osu.Game/Beatmaps/ControlPoints/SampleControlPoint.cs and LegacyBeatmapDecoder.cs
//! (`LegacySampleControlPoint`). The oracle's `samples` command checks all of it.
//!
//! Which of these sounds plays when is decided by lazer's drawables, not by its objects. The words the
//! oracle writes for that are documented in `reference/golden/SCHEMA.md`.

use std::fmt;
use std::sync::Arc;

use crate::legacy::{parse_i32, LineError};

/// lazer: `LegacySampleBank` as the decoder turns it into a bank name: 0 ("none") and 1 are `normal`.
/// Any other number keeps its digits as the name, as `LegacySampleBank.ToString()` does.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum Bank {
    Normal,
    Soft,
    Drum,
    /// A number the legacy enum does not define (only a timing point can carry one).
    Other(i32),
}

impl Bank {
    /// The bank of timing point sample set number `n`. lazer: handleTimingPoint (`none` becomes `normal`).
    pub(crate) fn from_sample_set(n: i32) -> Bank {
        match n {
            0 | 1 => Bank::Normal,
            2 => Bank::Soft,
            3 => Bank::Drum,
            n => Bank::Other(n),
        }
    }
}

impl fmt::Display for Bank {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Bank::Normal => f.write_str("normal"),
            Bank::Soft => f.write_str("soft"),
            Bank::Drum => f.write_str("drum"),
            Bank::Other(n) => write!(f, "{n}"),
        }
    }
}

/// The name of a sample: the first part of the file name lazer looks up.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum SampleName {
    HitNormal,
    HitWhistle,
    HitFinish,
    HitClap,
    /// A slider tick (the slider's normal sample, renamed).
    SliderTick,
    /// The sliding loop of a slider body.
    SliderSlide,
    /// The whistle loop of a slider body.
    SliderWhistle,
    /// The spinning loop of a spinner.
    SpinnerSpin,
    /// A spinner bonus tick.
    SpinnerBonus,
    /// The sound of a spin completed after the last bonus tick.
    SpinnerBonusMax,
}

impl SampleName {
    pub fn as_str(self) -> &'static str {
        match self {
            SampleName::HitNormal => "hitnormal",
            SampleName::HitWhistle => "hitwhistle",
            SampleName::HitFinish => "hitfinish",
            SampleName::HitClap => "hitclap",
            SampleName::SliderTick => "slidertick",
            SampleName::SliderSlide => "sliderslide",
            SampleName::SliderWhistle => "sliderwhistle",
            SampleName::SpinnerSpin => "spinnerspin",
            SampleName::SpinnerBonus => "spinnerbonus",
            SampleName::SpinnerBonusMax => "spinnerbonus-max",
        }
    }

    /// lazer: `name.Replace("-max", "")` in `SpinnerBonusMaxSampleInfo.LookupNames`.
    fn without_max(self) -> &'static str {
        match self {
            SampleName::SpinnerBonusMax => "spinnerbonus",
            other => other.as_str(),
        }
    }
}

/// Which lazer class a sample is.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum SampleClass {
    /// `LegacyHitSampleInfo`: a sample read from a `.osu` file, or made from one.
    Legacy,
    /// `FileHitSampleInfo`: a per-object file name overrides the sample.
    File,
    /// Plain `HitSampleInfo`: made by lazer's drawables (the spinner's max bonus sound).
    Plain,
}

/// lazer: HitSampleInfo and its subclasses, with every field lazer keeps.
#[derive(Clone, PartialEq, Eq, Hash, Debug)]
pub struct HitSample {
    pub name: SampleName,
    pub bank: Bank,
    /// lazer: `Suffix`. A legacy sample has one when its custom sample bank is 2 or more.
    pub suffix: Option<i32>,
    pub volume: i32,
    /// lazer: `UseBeatmapSamples` (a legacy sample: custom sample bank 1 or more).
    pub use_beatmap_samples: bool,
    pub editor_auto_bank: bool,
    pub class: SampleClass,
    /// lazer: `LegacyHitSampleInfo.IsLayered`. False for non-legacy samples.
    pub layered: bool,
    /// lazer: `LegacyHitSampleInfo.BankSpecified`. False for non-legacy samples.
    pub bank_specified: bool,
    /// lazer: `FileHitSampleInfo.Filename`.
    pub filename: Option<Arc<str>>,
}

impl HitSample {
    /// lazer: `new LegacyHitSampleInfo(name, bank, volume, editorAutoBank, customSampleBank, isLayered)`.
    pub(crate) fn legacy(name: SampleName, bank: Option<Bank>, volume: i32, editor_auto_bank: bool, custom_bank: i32, layered: bool) -> HitSample {
        HitSample {
            name,
            bank: bank.unwrap_or(Bank::Normal),
            suffix: if custom_bank >= 2 { Some(custom_bank) } else { None },
            volume,
            use_beatmap_samples: custom_bank >= 1,
            editor_auto_bank,
            class: SampleClass::Legacy,
            layered,
            bank_specified: bank.is_some(),
            filename: None,
        }
    }

    /// lazer: `new FileHitSampleInfo(filename, volume)`.
    pub(crate) fn file(filename: impl Into<Arc<str>>, volume: i32) -> HitSample {
        HitSample {
            filename: Some(filename.into()),
            // lazer forces custom sample bank 1 "to make sure that the LegacyBeatmapSkin does not fall back to the user skin".
            ..HitSample::legacy(SampleName::HitNormal, Some(Bank::Normal), volume, false, 1, false)
        }
        .into_file()
    }

    fn into_file(mut self) -> HitSample {
        self.class = SampleClass::File;
        self
    }

    /// lazer: `new HitSampleInfo(name)`.
    fn plain(name: SampleName) -> HitSample {
        HitSample {
            name,
            bank: Bank::Normal,
            suffix: None,
            volume: 100,
            use_beatmap_samples: false,
            editor_auto_bank: true,
            class: SampleClass::Plain,
            layered: false,
            bank_specified: false,
            filename: None,
        }
    }

    /// lazer: `LegacyHitSampleInfo.CustomSampleBank`. `None` for a plain sample.
    pub fn custom_bank(&self) -> Option<i32> {
        match self.class {
            SampleClass::Plain => None,
            _ => Some(self.suffix.unwrap_or(i32::from(self.use_beatmap_samples))),
        }
    }

    /// lazer: `HitSampleInfo.With(newName: name)`. A file sample ignores the new name (lazer's
    /// `FileHitSampleInfo.With` rebuilds itself from the file name and volume only). A legacy sample keeps
    /// its bank, volume, custom bank and layered flag; the result always counts as having a bank.
    pub(crate) fn with_name(&self, name: SampleName) -> HitSample {
        self.with_name_and_auto_bank(name, self.editor_auto_bank)
    }

    /// lazer: `With(newName: name, newEditorAutoBank: auto_bank)`.
    pub(crate) fn with_name_and_auto_bank(&self, name: SampleName, auto_bank: bool) -> HitSample {
        match self.class {
            SampleClass::File => self.clone(),
            SampleClass::Legacy => HitSample::legacy(
                name,
                Some(self.bank),
                self.volume,
                auto_bank,
                self.custom_bank().unwrap_or(0),
                self.layered,
            ),
            SampleClass::Plain => HitSample { name, editor_auto_bank: auto_bank, ..self.clone() },
        }
    }

    /// lazer: `LegacySampleControlPoint.ApplyTo` for a legacy or file sample (and `SampleControlPoint.ApplyTo`
    /// for the default control point, which gives the same result).
    pub(crate) fn applied(&self, point: &SamplePoint) -> HitSample {
        let custom_bank = if self.custom_bank().unwrap_or(0) > 0 { self.custom_bank().unwrap_or(0) } else { point.custom_bank };
        let volume = if self.volume > 0 { self.volume } else { point.volume };
        let bank = if self.bank_specified { self.bank } else { point.bank };

        match self.class {
            SampleClass::File => HitSample::file(self.filename.clone().unwrap_or_default(), volume),
            SampleClass::Legacy => HitSample::legacy(self.name, Some(bank), volume, self.editor_auto_bank, custom_bank, self.layered),
            SampleClass::Plain => HitSample { volume, ..self.clone() },
        }
    }

    /// The file names lazer asks the skin for, best first. lazer: `LookupNames`.
    /// Walks the names without allocating; each [`LookupName`] prints as lazer writes it.
    pub fn lookup_names(&self) -> LookupNames<'_> {
        LookupNames { sample: self, step: 0 }
    }
}

/// The names of [`HitSample::lookup_names`], best first.
#[derive(Clone, Debug)]
pub struct LookupNames<'a> {
    sample: &'a HitSample,
    step: u8,
}

/// One file name lazer looks up. Implements `Display`; no text is built until it is printed.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum LookupName<'a> {
    /// The per-object file name as written in the map.
    File(&'a str),
    /// The per-object file name without its extension.
    FileNoExtension(&'a str),
    /// `Gameplay/{bank}-{name}{suffix}`
    Suffixed { bank: Bank, name: &'static str, suffix: i32 },
    /// `Gameplay/{bank}-{name}`
    Banked { bank: Bank, name: &'static str },
    /// `Gameplay/{name}`
    Bare { name: &'static str },
}

impl fmt::Display for LookupName<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match *self {
            LookupName::File(s) => f.write_str(s),
            LookupName::FileNoExtension(s) => f.write_str(s),
            LookupName::Suffixed { bank, name, suffix } => write!(f, "Gameplay/{bank}-{name}{suffix}"),
            LookupName::Banked { bank, name } => write!(f, "Gameplay/{bank}-{name}"),
            LookupName::Bare { name } => write!(f, "Gameplay/{name}"),
        }
    }
}

/// lazer: `Path.ChangeExtension(path, null)` on Windows: cut at the last `.` after the last `/` or `\`.
fn without_extension(path: &str) -> &str {
    for (i, c) in path.char_indices().rev() {
        if c == '.' {
            return &path[..i];
        }
        if c == '/' || c == '\\' {
            break;
        }
    }
    path
}

impl<'a> Iterator for LookupNames<'a> {
    type Item = LookupName<'a>;

    fn next(&mut self) -> Option<LookupName<'a>> {
        let s = self.sample;
        // lazer: HitSampleInfo.LookupNames, FileHitSampleInfo.LookupNames (names first, then the base ones),
        // SpinnerBonusMaxSampleInfo.LookupNames (the base ones, then the same without "-max").
        while self.step < 8 {
            let step = self.step;
            self.step += 1;

            match step {
                0 => {
                    if let Some(name) = s.filename.as_deref() {
                        return Some(LookupName::File(name));
                    }
                }
                1 => {
                    if let Some(name) = s.filename.as_deref() {
                        return Some(LookupName::FileNoExtension(without_extension(name)));
                    }
                }
                2 | 5 => {
                    // Suffix only counts when it is not empty; the second pass is the "-max" one.
                    if step == 5 && s.name != SampleName::SpinnerBonusMax {
                        continue;
                    }
                    if let Some(suffix) = s.suffix {
                        let name = if step == 2 { s.name.as_str() } else { s.name.without_max() };
                        return Some(LookupName::Suffixed { bank: s.bank, name, suffix });
                    }
                }
                3 | 6 => {
                    if step == 6 && s.name != SampleName::SpinnerBonusMax {
                        continue;
                    }
                    let name = if step == 3 { s.name.as_str() } else { s.name.without_max() };
                    return Some(LookupName::Banked { bank: s.bank, name });
                }
                4 | 7 => {
                    if step == 7 && s.name != SampleName::SpinnerBonusMax {
                        continue;
                    }
                    let name = if step == 4 { s.name.as_str() } else { s.name.without_max() };
                    return Some(LookupName::Bare { name });
                }
                _ => unreachable!(),
            }
        }
        None
    }
}

/// lazer: LegacySampleControlPoint (a sample control point of a legacy beatmap).
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct SamplePoint {
    pub time: f64,
    pub bank: Bank,
    /// 0 to 100 (lazer's bindable clamps it).
    pub volume: i32,
    pub custom_bank: i32,
}

impl SamplePoint {
    /// lazer: `SampleControlPoint.DEFAULT`, used when a map has no timing points.
    pub const DEFAULT: SamplePoint = SamplePoint { time: 0.0, bank: Bank::Normal, volume: 100, custom_bank: 0 };

    pub(crate) fn is_redundant(&self, existing: &SamplePoint) -> bool {
        self.bank == existing.bank && self.volume == existing.volume && self.custom_bank == existing.custom_bank
    }
}

/// lazer: `LegacyHitSoundType` bits.
pub(crate) const SOUND_NORMAL: i32 = 1;
pub(crate) const SOUND_WHISTLE: i32 = 2;
pub(crate) const SOUND_FINISH: i32 = 4;
pub(crate) const SOUND_CLAP: i32 = 8;

/// lazer: ConvertHitObjectParser.SampleBankInfo.
#[derive(Clone, Debug)]
pub(crate) struct SampleBankInfo {
    pub filename: Option<String>,
    pub bank_for_normal: Option<Bank>,
    pub bank_for_additions: Option<Bank>,
    pub volume: i32,
    pub custom_sample_bank: i32,
    pub editor_auto_bank: bool,
}

impl Default for SampleBankInfo {
    fn default() -> Self {
        SampleBankInfo {
            filename: None,
            bank_for_normal: None,
            bank_for_additions: None,
            volume: 0,
            custom_sample_bank: 0,
            editor_auto_bank: true,
        }
    }
}

fn legacy_bank(n: i32) -> Option<Bank> {
    // lazer: an undefined value becomes Normal; None (0) becomes null.
    match n {
        0 => None,
        2 => Some(Bank::Soft),
        3 => Some(Bank::Drum),
        _ => Some(Bank::Normal),
    }
}

/// lazer: ConvertHitObjectParser.readCustomSampleBanks. An error drops the whole hit object line, as an
/// exception does in lazer (a sample string with a single part is one: lazer reads `split[1]` unchecked).
pub(crate) fn read_custom_sample_banks(
    text: &str,
    info: &mut SampleBankInfo,
    banks_only: bool,
) -> Result<(), LineError> {
    if text.is_empty() {
        return Ok(());
    }

    let mut split = text.split(':');

    let bank = parse_i32(split.next().unwrap_or_default())?;
    let bank = if (0..=3).contains(&bank) { bank } else { 1 };

    let add_bank = parse_i32(split.next().ok_or_else(|| LineError("sample string has one part".into()))?)?;
    let add_bank = if (0..=3).contains(&add_bank) { add_bank } else { 1 };

    let bank_name = legacy_bank(bank);
    let add_name = legacy_bank(add_bank);

    info.editor_auto_bank = add_name.is_none();
    info.bank_for_normal = bank_name;
    info.bank_for_additions = add_name.or(bank_name);

    if banks_only {
        return Ok(());
    }

    if let Some(custom) = split.next() {
        info.custom_sample_bank = parse_i32(custom)?;
    }

    if let Some(volume) = split.next() {
        info.volume = parse_i32(volume)?.max(0);
    }

    info.filename = split.next().map(|s| s.to_owned());
    Ok(())
}

/// lazer: ConvertHitObjectParser.convertSoundType.
pub(crate) fn convert_sound_type(sound_type: i32, info: &SampleBankInfo) -> Vec<HitSample> {
    // Exact capacity: the normal (or file) sample plus one per addition flag actually set. Most
    // objects carry only the normal sample, so this avoids reserving room for all three additions.
    let additions = sound_type & (SOUND_FINISH | SOUND_WHISTLE | SOUND_CLAP);
    let mut out = Vec::with_capacity(1 + additions.count_ones() as usize);

    match info.filename.as_deref() {
        None | Some("") => out.push(HitSample::legacy(
            SampleName::HitNormal,
            info.bank_for_normal,
            info.volume,
            true,
            info.custom_sample_bank,
            // If the sound type doesn't have the Normal flag set, attach it anyway as a layered sample.
            // None also counts as a normal non-layered sample.
            sound_type != 0 && sound_type & SOUND_NORMAL == 0,
        )),
        Some(file) => out.push(HitSample::file(file, info.volume)),
    }

    for (flag, name) in [(SOUND_FINISH, SampleName::HitFinish), (SOUND_WHISTLE, SampleName::HitWhistle), (SOUND_CLAP, SampleName::HitClap)] {
        if sound_type & flag != 0 {
            out.push(HitSample::legacy(name, info.bank_for_additions, info.volume, info.editor_auto_bank, info.custom_sample_bank, false));
        }
    }

    out
}

/// lazer: HitObject.CreateHitSampleInfo.
pub(crate) fn create_hit_sample_info(samples: &[HitSample], name: SampleName) -> HitSample {
    // As per stable, all non-normal "addition" samples should use the same bank.
    if name != SampleName::HitNormal
        && let Some(addition) = samples.iter().find(|s| s.name != SampleName::HitNormal)
    {
        return addition.with_name(name);
    }

    // Fall back to using the normal sample bank otherwise.
    if let Some(normal) = samples.iter().find(|s| s.name == SampleName::HitNormal) {
        return normal.with_name_and_auto_bank(name, true);
    }

    HitSample::plain(name)
}

/// lazer: HitObject.CreateSlidingSamples.
pub(crate) fn create_sliding_samples(samples: &[HitSample]) -> Vec<HitSample> {
    let mut out = Vec::with_capacity(2);

    if let Some(normal) = samples.iter().find(|s| s.name == SampleName::HitNormal) {
        out.push(normal.with_name(SampleName::SliderSlide));
    }

    if let Some(whistle) = samples.iter().find(|s| s.name == SampleName::HitWhistle) {
        out.push(whistle.with_name(SampleName::SliderWhistle));
    }

    out
}

/// lazer: Slider.UpdateNestedSamples, the tick sample.
pub(crate) fn create_tick_sample(samples: &[HitSample]) -> Option<HitSample> {
    samples
        .iter()
        .find(|s| s.name == SampleName::HitNormal)
        .or_else(|| samples.first())
        .map(|s| s.with_name(SampleName::SliderTick))
}

/// lazer: Spinner.CreateSpinningSamples.
pub(crate) fn create_spinning_samples(samples: &[HitSample]) -> Vec<HitSample> {
    samples.first().map(|s| s.with_name(SampleName::SpinnerSpin)).into_iter().collect()
}

/// lazer: DrawableSpinner.SpinnerBonusMaxSampleInfo, made from `CreateHitSampleInfo()`.
pub(crate) fn create_bonus_max_sample(samples: &[HitSample]) -> HitSample {
    let source = create_hit_sample_info(samples, SampleName::HitNormal);

    HitSample {
        name: SampleName::SpinnerBonusMax,
        bank: source.bank,
        suffix: source.suffix,
        volume: source.volume,
        use_beatmap_samples: false,
        editor_auto_bank: true,
        class: SampleClass::Plain,
        layered: false,
        bank_specified: false,
        filename: None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn names(s: &HitSample) -> Vec<String> {
        s.lookup_names().map(|n| n.to_string()).collect()
    }

    #[test]
    fn legacy_lookup_names() {
        let s = HitSample::legacy(SampleName::HitWhistle, Some(Bank::Drum), 70, false, 3, false);
        assert_eq!(s.suffix, Some(3));
        assert_eq!(names(&s), ["Gameplay/drum-hitwhistle3", "Gameplay/drum-hitwhistle", "Gameplay/hitwhistle"]);
        // Custom bank 1 means "use beatmap samples" and adds no suffix.
        let s = HitSample::legacy(SampleName::HitNormal, None, 0, true, 1, false);
        assert_eq!(s.suffix, None);
        assert!(s.use_beatmap_samples);
        assert_eq!(s.custom_bank(), Some(1));
        assert_eq!(names(&s), ["Gameplay/normal-hitnormal", "Gameplay/hitnormal"]);
        // A negative custom bank is no custom bank at all.
        let s = HitSample::legacy(SampleName::HitNormal, None, 0, true, -4, false);
        assert_eq!(s.custom_bank(), Some(0));
    }

    #[test]
    fn file_lookup_names() {
        let s = HitSample::file("sub/Boom.wav", 40);
        assert_eq!(names(&s), ["sub/Boom.wav", "sub/Boom", "Gameplay/normal-hitnormal", "Gameplay/hitnormal"]);
        assert_eq!(s.custom_bank(), Some(1));
        // A dot in a directory name is not an extension.
        assert_eq!(without_extension("a.b/c"), "a.b/c");
        assert_eq!(without_extension("a.b\\c.wav"), "a.b\\c");
        assert_eq!(without_extension("noext"), "noext");
        assert_eq!(without_extension("x."), "x");
    }

    #[test]
    fn bonus_max_lookup_names() {
        let normal = HitSample::legacy(SampleName::HitNormal, Some(Bank::Soft), 60, true, 2, false);
        let max = create_bonus_max_sample(&[normal]);
        assert_eq!(
            names(&max),
            [
                "Gameplay/soft-spinnerbonus-max2",
                "Gameplay/soft-spinnerbonus-max",
                "Gameplay/spinnerbonus-max",
                "Gameplay/soft-spinnerbonus2",
                "Gameplay/soft-spinnerbonus",
                "Gameplay/spinnerbonus",
            ]
        );
    }

    #[test]
    fn sound_type_makes_samples_in_lazer_order() {
        let info = SampleBankInfo { bank_for_normal: Some(Bank::Soft), bank_for_additions: Some(Bank::Drum), volume: 50, ..Default::default() };
        let s = convert_sound_type(SOUND_CLAP | SOUND_WHISTLE | SOUND_FINISH | SOUND_NORMAL, &info);
        let order: Vec<&str> = s.iter().map(|s| s.name.as_str()).collect();
        assert_eq!(order, ["hitnormal", "hitfinish", "hitwhistle", "hitclap"]);
        assert!(!s[0].layered);
        assert_eq!(s[0].bank, Bank::Soft);
        assert_eq!(s[1].bank, Bank::Drum);
        // Without the Normal flag the normal sample is layered; with no flags at all it is not.
        assert!(convert_sound_type(SOUND_CLAP, &info)[0].layered);
        assert!(!convert_sound_type(0, &info)[0].layered);
    }

    #[test]
    fn control_point_fills_what_the_object_left_open() {
        let point = SamplePoint { time: 0.0, bank: Bank::Drum, volume: 80, custom_bank: 2 };
        // Nothing specified: everything comes from the point.
        let s = HitSample::legacy(SampleName::HitNormal, None, 0, true, 0, false).applied(&point);
        assert_eq!((s.bank, s.volume, s.suffix), (Bank::Drum, 80, Some(2)));
        assert!(s.bank_specified);
        // Everything specified: the object wins.
        let s = HitSample::legacy(SampleName::HitNormal, Some(Bank::Soft), 30, true, 3, false).applied(&point);
        assert_eq!((s.bank, s.volume, s.suffix), (Bank::Soft, 30, Some(3)));
        // Custom bank 1 (the object's) beats the point's 2.
        let s = HitSample::legacy(SampleName::HitNormal, None, 0, true, 1, false).applied(&point);
        assert_eq!((s.suffix, s.use_beatmap_samples), (None, true));
    }

    #[test]
    fn file_sample_ignores_new_names_and_keeps_its_file() {
        let s = HitSample::file("x.wav", 0).applied(&SamplePoint { time: 0.0, bank: Bank::Drum, volume: 55, custom_bank: 4 });
        assert_eq!((s.volume, s.bank, s.custom_bank()), (55, Bank::Normal, Some(1)));
        assert_eq!(s.with_name(SampleName::SliderTick).name, SampleName::HitNormal);
    }

    #[test]
    fn sample_bank_fields_distinguish_absent_empty_and_ignored_values() {
        let mut info = SampleBankInfo { custom_sample_bank: 7, volume: 42, filename: Some("keep.wav".into()), ..Default::default() };
        read_custom_sample_banks("2:3:bad:bad:other.wav", &mut info, true).unwrap();
        assert_eq!((info.bank_for_normal, info.bank_for_additions), (Some(Bank::Soft), Some(Bank::Drum)));
        assert_eq!((info.custom_sample_bank, info.volume, info.filename.as_deref()), (7, 42, Some("keep.wav")));
        read_custom_sample_banks("3:0", &mut info, false).unwrap();
        assert_eq!((info.custom_sample_bank, info.volume, info.filename.as_deref()), (7, 42, None));
        read_custom_sample_banks("1:2:5:60::extra", &mut info, false).unwrap();
        assert_eq!((info.custom_sample_bank, info.volume, info.filename.as_deref()), (5, 60, Some("")));
        assert!(read_custom_sample_banks("2:3:bad", &mut info, false).is_err());
        assert!(read_custom_sample_banks("2:3:5:bad", &mut info, false).is_err());
    }

    #[test]
    fn unknown_timing_point_sample_set_keeps_its_number() {
        assert_eq!(Bank::from_sample_set(0), Bank::Normal);
        assert_eq!(Bank::from_sample_set(9).to_string(), "9");
        assert_eq!(Bank::from_sample_set(-1).to_string(), "-1");
    }
}
