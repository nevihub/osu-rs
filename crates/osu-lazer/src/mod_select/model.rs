//! The mods of osu!standard as the mod select overlay sees them: the definitions (generated from lazer's own objects, `table.rs`), a selected
//! mod with its settings, compatibility, the selection rule of the user's overlay and the score multiplier.
//!
//! lazer: osu.Game/Rulesets/Mods/Mod.cs Mod, osu.Game/Utils/ModUtils.cs ModUtils.CheckCompatibleSet,
//! osu.Game/Overlays/Mods/UserModSelectOverlay.cs UserModSelectOverlay.ComputeNewModsFromSelection,
//! osu.Game.Rulesets.Osu/Scoring/OsuScoreMultiplierCalculatorV2.cs, osu.Game/Rulesets/Scoring/ScoreMultiplierCalculator.cs

use super::table::MODS;

/// lazer: ModType
#[derive(Clone, Copy, PartialEq, Eq, Debug, Hash)]
pub enum ModType {
    DifficultyReduction,
    DifficultyIncrease,
    Automation,
    Conversion,
    Fun,
    System,
}

impl ModType {
    /// The columns of the overlay, left to right (`ModSelectOverlay.createColumns`).
    pub const COLUMNS: [ModType; 5] = [ModType::DifficultyReduction, ModType::DifficultyIncrease, ModType::Automation, ModType::Conversion, ModType::Fun];

    /// lazer: `ModType.Humanize(LetterCasing.Title)`
    pub fn title(self) -> &'static str {
        match self {
            ModType::DifficultyReduction => "Difficulty Reduction",
            ModType::DifficultyIncrease => "Difficulty Increase",
            ModType::Automation => "Automation",
            ModType::Conversion => "Conversion",
            ModType::Fun => "Fun",
            ModType::System => "System",
        }
    }
}

/// What a setting is and its range (lazer: the bindable type of the `[SettingSource]` property).
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum SettingKind {
    Int { default: i32, min: i32, max: i32, precision: i32 },
    Float { default: f32, min: f32, max: f32, precision: f32 },
    Double { default: f64, min: f64, max: f64, precision: f64 },
    Bool { default: bool },
    Enum { values: &'static [&'static str], default: &'static str },
    /// `DifficultyBindable`: a nullable difficulty value 0..10 (`ExtendedLimits` raises the range)
    Difficulty,
    /// `Bindable<int?>` seed
    Seed,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SettingDef {
    pub property: &'static str,
    pub label: &'static str,
    pub description: &'static str,
    pub kind: SettingKind,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ModDef {
    pub acronym: &'static str,
    pub name: &'static str,
    pub description: &'static str,
    pub ty: ModType,
    /// The `OsuIcon` texture (`Mods/mod-easy`)
    pub icon: &'static str,
    pub ranked: bool,
    pub user_playable: bool,
    pub has_implementation: bool,
    pub incompatible: &'static [&'static str],
    pub settings: &'static [SettingDef],
}

impl ModDef {
    pub fn all() -> &'static [ModDef] {
        MODS
    }

    pub fn find(acronym: &str) -> Option<&'static ModDef> {
        MODS.iter().find(|m| m.acronym == acronym)
    }

    /// The mods of a column in lazer's order.
    pub fn of_type(ty: ModType) -> impl Iterator<Item = &'static ModDef> {
        MODS.iter().filter(move |m| m.ty == ty)
    }

    /// Whether the mod is out of reach in osu-rs: every `ModType.Fun` mod. The panel is greyed out as an incompatible one is
    /// (`IncompatibilityDisplayingModPanel`) and cannot be switched on, and no play takes the mod.
    // osu-rs: lazer lets the user pick these; this game does not port the Fun mods.
    pub fn is_unavailable(&self) -> bool {
        self.ty == ModType::Fun
    }

    pub fn index(&self) -> usize {
        MODS.iter().position(|m| m.acronym == self.acronym).expect("a mod of the table")
    }
}

/// The current value of one setting.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum SettingValue {
    Int(i32),
    Float(f32),
    Double(f64),
    Bool(bool),
    /// index into the enum's values
    Enum(usize),
    /// `DifficultyBindable.Value` (`None`: not overridden)
    Difficulty(Option<f32>),
    Seed(Option<i32>),
}

impl SettingKind {
    pub fn default_value(&self) -> SettingValue {
        match *self {
            SettingKind::Int { default, .. } => SettingValue::Int(default),
            SettingKind::Float { default, .. } => SettingValue::Float(default),
            SettingKind::Double { default, .. } => SettingValue::Double(default),
            SettingKind::Bool { default } => SettingValue::Bool(default),
            SettingKind::Enum { values, default } => SettingValue::Enum(values.iter().position(|v| *v == default).unwrap_or(0)),
            SettingKind::Difficulty => SettingValue::Difficulty(None),
            SettingKind::Seed => SettingValue::Seed(None),
        }
    }
}

/// A mod with the values of its settings (lazer: a `Mod` instance).
#[derive(Clone, Debug, PartialEq)]
pub struct Mod {
    pub def: &'static ModDef,
    pub values: Vec<SettingValue>,
}

impl Mod {
    /// `new OsuModX()`: every setting at its default.
    pub fn new(def: &'static ModDef) -> Mod {
        Mod { def, values: def.settings.iter().map(|s| s.kind.default_value()).collect() }
    }

    pub fn acronym(&self) -> &'static str {
        self.def.acronym
    }

    /// lazer: Mod.ResetSettingsToDefaults
    pub fn reset(&mut self) {
        self.values = self.def.settings.iter().map(|s| s.kind.default_value()).collect();
    }

    /// lazer: Mod.UsesDefaultConfiguration
    pub fn uses_default_configuration(&self) -> bool {
        self.def.settings.iter().zip(&self.values).all(|(s, v)| *v == s.kind.default_value())
    }

    pub fn setting(&self, property: &str) -> Option<SettingValue> {
        self.def.settings.iter().position(|s| s.property == property).map(|i| self.values[i])
    }

    pub fn set_setting(&mut self, property: &str, value: SettingValue) -> bool {
        match self.def.settings.iter().position(|s| s.property == property) {
            Some(i) => {
                self.values[i] = value;
                true
            }
            None => false,
        }
    }

    pub fn double(&self, property: &str) -> f64 {
        match self.setting(property) {
            Some(SettingValue::Double(v)) => v,
            Some(SettingValue::Float(v)) => v as f64,
            Some(SettingValue::Int(v)) => v as f64,
            other => panic!("{} has no numeric setting {property}: {other:?}", self.def.acronym),
        }
    }

    pub fn bool(&self, property: &str) -> bool {
        matches!(self.setting(property), Some(SettingValue::Bool(true)))
    }

    /// lazer: `Mod.SettingDescription`, the part the event trace prints: the settings that are not at their default, as lazer's mods
    /// describe them (the rate mods say "Speed change", Difficulty Adjust "HP drain" and "Accuracy", Easy its extra lives).
    pub fn setting_description(&self) -> Vec<(&'static str, String)> {
        let at = |property: &str| self.def.settings.iter().position(|s| s.property == property);
        let changed = |property: &str| at(property).is_some_and(|i| self.values[i] != self.def.settings[i].kind.default_value());
        let on_off = |b: bool| (if b { "On" } else { "Off" }).to_string();
        let mut out: Vec<(&'static str, String)> = Vec::new();
        match self.def.acronym {
            // lazer: ModRateAdjust.SettingDescription, then ModDoubleTime / ModHalfTime's `Adjust pitch`
            "DT" | "NC" | "HT" | "DC" => {
                if changed("SpeedChange") {
                    out.push(("Speed change", format!("{:.2}x", self.double("SpeedChange"))));
                }
                if changed("AdjustPitch") {
                    out.push(("Adjust pitch", on_off(self.bool("AdjustPitch"))));
                }
            }
            // lazer: OsuModDifficultyAdjust.SettingDescription: circle size, the base's drain and accuracy, then approach rate
            "DA" => {
                for (property, label) in [("CircleSize", "Circle size"), ("DrainRate", "HP drain"), ("OverallDifficulty", "Accuracy"), ("ApproachRate", "Approach rate")] {
                    if changed(property)
                        && let Some(SettingValue::Difficulty(Some(v))) = self.setting(property)
                    {
                        out.push((label, format!("{v:.1}")));
                    }
                }
            }
            // lazer: ModEasyWithExtraLives.SettingDescription
            "EZ" => {
                if changed("Retries")
                    && let Some(SettingValue::Int(n)) = self.setting("Retries")
                {
                    out.push(("Extra lives", format!("{n} {}", if n == 1 { "life" } else { "lives" })));
                }
            }
            // lazer: ModAccuracyChallenge.SettingDescription: the minimum accuracy as `P1`, the mode's description, "On"
            "AC" => {
                if changed("MinimumAccuracy") {
                    out.push(("Minimum accuracy", format!("{:.1}%", self.double("MinimumAccuracy") * 100.0)));
                }
                if changed("AccuracyJudgeMode")
                    && let Some(SettingValue::Enum(i)) = self.setting("AccuracyJudgeMode")
                {
                    // AccuracyMode's `LocalisableDescription` (GameplayAccuracyCounterStrings)
                    out.push(("Accuracy mode", (if i == 0 { "Maximum achievable" } else { "Standard" }).to_string()));
                }
                if changed("Restart") {
                    out.push(("Restart on fail", "On".to_string()));
                }
            }
            // lazer: ModBarrelRoll.SettingDescription: `{SpinSpeed:N2} rpm`, the direction's description
            "BR" => {
                if changed("SpinSpeed") {
                    out.push(("Roll speed", format!("{:.2} rpm", self.double("SpinSpeed"))));
                }
                if changed("Direction")
                    && let Some(SettingValue::Enum(i)) = self.setting("Direction")
                {
                    out.push(("Direction", (if i == 0 { "Clockwise" } else { "Counterclockwise" }).to_string()));
                }
            }
            // lazer: ModTimeRamp.SettingDescription: both rates in one row, then the pitch
            "WU" | "WD" => {
                if changed("InitialRate") || changed("FinalRate") {
                    out.push(("Speed change", format!("{:.2}x to {:.2}x", self.double("InitialRate"), self.double("FinalRate"))));
                }
                if changed("AdjustPitch") {
                    out.push(("Adjust pitch", on_off(self.bool("AdjustPitch"))));
                }
            }
            // lazer: ModMuted.GetSettingTooltipText (`MuteComboSlider.FormatMuteComboValue`) and ModNoScope's (`FormatHiddenComboValue`)
            "MU" | "NS" => {
                for (s, v) in self.def.settings.iter().zip(&self.values) {
                    if *v == s.kind.default_value() {
                        continue;
                    }
                    let text = match v {
                        SettingValue::Int(0) if s.property == "MuteComboCount" => "always muted".to_string(),
                        SettingValue::Int(0) if s.property == "HiddenComboCount" => "always hidden".to_string(),
                        _ => setting_text(&s.kind, v),
                    };
                    out.push((s.label, text));
                }
            }
            // the other mods use `Mod.SettingDescription`: the label and `bindable.ToString()` of every setting not at its default
            _ => {
                for (s, v) in self.def.settings.iter().zip(&self.values) {
                    if *v != s.kind.default_value() {
                        out.push((s.label, setting_text(&s.kind, v)));
                    }
                }
            }
        }
        out
    }
}

/// lazer: `Mod.GetSettingTooltipText` (`bindable.ToString()`, "On" / "Off" for a bool). A `BindableDouble` and `BindableFloat` print with
/// the format `0.0###` (`BindableDouble.ToString`), a `BindableInt` and the difficulty and seed bindables with the default one.
// shortcut: the rounding of the fourth decimal uses Rust's rounding of the binary value where .NET's custom format works on 15 (float: 7) digits, a difference only on an exact tie; upgrade when a setting has a step finer than 0.001
pub fn setting_text(kind: &SettingKind, v: &SettingValue) -> String {
    match (kind, v) {
        (_, SettingValue::Bool(b)) => (if *b { "On" } else { "Off" }).to_string(),
        (_, SettingValue::Int(i)) => i.to_string(),
        (_, SettingValue::Float(f)) => format_bindable_number(*f as f64),
        (_, SettingValue::Double(d)) => format_bindable_number(*d),
        (SettingKind::Enum { values, .. }, SettingValue::Enum(i)) => values[*i].to_string(),
        // `DifficultyBindable` is a `BindableNumber<float?>`: the default `float?` text, the shortest one that reads back
        (_, SettingValue::Difficulty(d)) => d.map_or(String::new(), |d| format!("{d}")),
        (_, SettingValue::Seed(s)) => s.map_or(String::new(), |s| s.to_string()),
        _ => String::new(),
    }
}

/// .NET's `0.0###`: at least one decimal, at most four, trailing zeros dropped.
fn format_bindable_number(v: f64) -> String {
    let text = format!("{v:.4}");
    let trimmed = text.trim_end_matches('0');
    if trimmed.ends_with('.') { format!("{trimmed}0") } else { trimmed.to_string() }
}

/// lazer: ModUtils.CheckCompatibleSet. `Some(invalid)`: the mods (indices into `mods`) that are not allowed, in lazer's order, with repeats.
pub fn check_compatible_set(mods: &[&Mod]) -> Option<Vec<usize>> {
    let mut invalid: Vec<usize> = Vec::new();
    // no duplicate mod definitions
    for i in 0..mods.len() {
        for j in i + 1..mods.len() {
            if mods[i].def.acronym == mods[j].def.acronym {
                invalid.push(j);
            }
        }
    }
    for (i, m) in mods.iter().enumerate() {
        for inc in m.def.incompatible {
            for (j, other) in mods.iter().enumerate() {
                if other.def.acronym == *inc && j != i {
                    invalid.push(j);
                }
            }
        }
    }
    if invalid.is_empty() {
        None
    } else {
        Some(invalid)
    }
}

pub fn is_compatible_set(mods: &[Mod]) -> bool {
    let refs: Vec<&Mod> = mods.iter().collect();
    check_compatible_set(&refs).is_none()
}

/// lazer: UserModSelectOverlay.ComputeNewModsFromSelection: a newly selected mod removes every selected mod it is incompatible with.
/// Mods are compared by their type (acronym), as the overlay's `Except` compares the instances it owns.
pub fn compute_new_mods_from_selection(old: &[Mod], new: &[Mod]) -> Vec<Mod> {
    let in_old = |m: &Mod| old.iter().any(|o| o.def.acronym == m.def.acronym);
    let in_new = |m: &Mod| new.iter().any(|o| o.def.acronym == m.def.acronym);
    let added: Vec<&Mod> = new.iter().filter(|m| !in_old(m)).collect();
    let removed: Vec<&Mod> = old.iter().filter(|m| !in_new(m)).collect();
    // new.Except(removed)
    let mut after: Vec<Mod> = new.iter().filter(|m| !removed.iter().any(|r| r.def.acronym == m.def.acronym)).cloned().collect();
    for a in added {
        let mut with: Vec<&Mod> = after.iter().collect();
        with.push(a);
        if let Some(bad) = check_compatible_set(&with) {
            let bad_acronyms: Vec<&str> = bad.iter().map(|&i| with[i].def.acronym).collect();
            after.retain(|m| !bad_acronyms.contains(&m.def.acronym));
        }
        after.push(a.clone());
    }
    after
}

/// The beatmap's difficulty before mods (lazer: `ScoreMultiplierContext.BeatmapDifficultyWithoutMods`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Difficulty {
    pub circle_size: f32,
    pub drain_rate: f32,
    pub overall_difficulty: f32,
    pub approach_rate: f32,
}

/// lazer: OsuScoreMultiplierCalculatorV2 + ScoreMultiplierCalculator.CalculateFor
pub fn score_multiplier(mods: &[Mod], difficulty: &Difficulty) -> f64 {
    if mods.is_empty() {
        return 1.0;
    }
    let get = |a: &str| mods.iter().find(|m| m.def.acronym == a);
    let mut remaining: Vec<&str> = mods.iter().map(|m| m.def.acronym).collect();
    let mut result = 1.0;

    // lazer: ScoreMultiplierCalculator.CalculateFor: combinations first (in registration order), only with more than one mod
    if mods.len() > 1 {
        let combo = |a: &str, b: &str, f: &dyn Fn(&Mod, &Mod) -> f64, remaining: &mut Vec<&str>, result: &mut f64| {
            if remaining.contains(&a) && remaining.contains(&b) {
                *result *= f(get(a).unwrap(), get(b).unwrap());
                remaining.retain(|r| *r != a && *r != b);
            }
        };
        const BLINDS: f64 = 1.24;
        combo("HD", "BL", &|_, _| BLINDS, &mut remaining, &mut result);
        for other in ["WG", "GR", "RP", "DP"] {
            combo("HD", other, &|h, _| hidden_multiplier(h, true), &mut remaining, &mut result);
        }
        combo("HD", "DF", &|h, d| hidden_multiplier(h, true) * deflate_multiplier(d), &mut remaining, &mut result);
        combo("TC", "BL", &|_, _| BLINDS, &mut remaining, &mut result);
        combo("FL", "FR", &|f, _| 1.0 + (flashlight_multiplier(f) - 1.0) / 2.0, &mut remaining, &mut result);
    }

    for acronym in remaining {
        let m = get(acronym).unwrap();
        result *= match acronym {
            "EZ" => easy_multiplier(m),
            "NF" => 0.5,
            "HT" | "DC" => half_time_multiplier(m.double("SpeedChange")),
            "HR" => 1.09,
            "DT" | "NC" => double_time_multiplier(m.double("SpeedChange")),
            "HD" => hidden_multiplier(m, false),
            "TC" => 1.02,
            "FL" => flashlight_multiplier(m),
            "BL" => 1.24,
            "TP" => 0.01,
            "DA" => difficulty_adjust_multiplier(m, difficulty),
            "CL" => {
                if m.bool("ClassicNoteLock") {
                    0.985
                } else {
                    0.96
                }
            }
            "RD" => 0.7,
            "RX" | "AP" => 0.1,
            "SO" => 0.95,
            "DF" => deflate_multiplier(m),
            "WU" | "WD" => time_ramp_multiplier(m),
            "AD" => 0.7,
            "MG" => 0.7 - m.double("AttractionStrength") * 0.6,
            "AS" => 0.1,
            "SY" => 0.99,
            _ => 1.0,
        };
    }
    result
}

fn easy_multiplier(m: &Mod) -> f64 {
    // 0.8x base multiplier, reduced by 0.1x per extra life
    let retries = m.double("Retries");
    let default = 2.0;
    let value = 0.8 - (0.1 * (retries - default)).max(0.0);
    value.max(0.4)
}

fn half_time_multiplier(speed_change: f64) -> f64 {
    // 0.2x at 0.5x speed, +0.07x per 0.05x speed increment
    ((speed_change * 20.0) as i32) as f64 / 20.0 * 1.4 - 0.5
}

fn double_time_multiplier(speed_change: f64) -> f64 {
    // floor to the nearest multiple of 0.1
    let value = ((speed_change * 10.0) as i32) as f64 / 10.0;
    // 0.01 penalty for non-default rates
    let penalty = if value != 1.5 && value != 1.0 { 0.01 } else { 0.0 };
    (value - 1.0) * 0.46 + 1.0 - penalty
}

fn hidden_multiplier(hidden: &Mod, other_mods_provide_timing_info: bool) -> f64 {
    let mut value = 1.04;
    if hidden.bool("OnlyFadeApproachCircles") {
        value -= 0.02;
    }
    if other_mods_provide_timing_info {
        value -= 0.02;
    }
    value
}

fn flashlight_multiplier(f: &Mod) -> f64 {
    // 1.2x, reduced by 0.02 per 0.1 increase in flashlight size
    let mut value = (1.2 - 0.2 * (f.double("SizeMultiplier") - 1.0)).clamp(1.02, 1.2);
    if !f.bool("ComboBasedSize") {
        value = 1.0 + (value - 1.0) / 5.0;
    }
    value
}

fn difficulty_adjust_multiplier(da: &Mod, d: &Difficulty) -> f64 {
    let pick = |p: &str, base: f32| match da.setting(p) {
        Some(SettingValue::Difficulty(Some(v))) => v as f64,
        _ => base as f64,
    };
    let cs = (pick("CircleSize", d.circle_size) - d.circle_size as f64).abs();
    let hp = (pick("DrainRate", d.drain_rate) - d.drain_rate as f64).abs();
    let od = (pick("OverallDifficulty", d.overall_difficulty) - d.overall_difficulty as f64).abs();
    let ar = (pick("ApproachRate", d.approach_rate) - d.approach_rate as f64).abs();
    let mult = |diff: f64| (1.0 - diff * 0.5).max(0.1);
    (mult(cs) * mult(hp) * mult(od) * mult(ar)).max(0.1)
}

fn time_ramp_multiplier(m: &Mod) -> f64 {
    let (a, b) = (m.double("InitialRate"), m.double("FinalRate"));
    let (min, max) = (a.min(b), a.max(b));
    let f = |s: f64| if s < 1.0 { half_time_multiplier(s) } else { double_time_multiplier(s) };
    0.8 * f(min) + 0.2 * f(max)
}

fn deflate_multiplier(d: &Mod) -> f64 {
    let default = 2.0;
    1.0 - (0.02 * (d.double("StartScale") - default)).max(0.0)
}

/// lazer: `ModUtils.CalculateRateWithMods`: `ApplyToRate(0, rate)` of every `IApplicableToRate` mod in order, starting from 1.
/// Rate adjust mods (DT, NC, HT, DC) multiply by `SpeedChange`; a time ramp (WU, WD) at time 0 is at its `InitialRate` (rounded to
/// two places, as `ModTimeRamp.ApplyToRate`); Adaptive Speed multiplies by its `InitialRate`. `None` when no mod changes the rate.
pub fn rate_of(mods: &[Mod]) -> Option<f64> {
    let mut rate: Option<f64> = None;
    for m in mods {
        let factor = match m.def.acronym {
            "DT" | "NC" | "HT" | "DC" => m.double("SpeedChange"),
            // lazer: ModTimeRamp.ApplyToRate: Math.Round(ramp, 2) (to even)
            "WU" | "WD" => (m.double("InitialRate") * 100.0).round_ties_even() / 100.0,
            "AS" => m.double("InitialRate"),
            _ => continue,
        };
        rate = Some(rate.unwrap_or(1.0) * factor);
    }
    rate
}

/// Whether `m` is a `ModRateAdjust` (DT, NC, HT or DC: the mods `ModSpeedHotkeyHandler` creates and removes).
pub fn is_rate_mod(m: &Mod) -> bool {
    matches!(m.def.acronym, "DT" | "NC" | "HT" | "DC")
}

/// lazer: `ModSpeedHotkeyHandler.ChangeSpeed` (the handler of `GlobalAction.IncreaseModSpeed` / `DecreaseModSpeed`,
/// ±0.05 a press, from `SongSelect.OnPressed` and `UserModSelectOverlay.OnPressed`).
///
/// `mods` is the current selection, `last_rate_mod` the last rate adjust mod seen selected (with its latest settings:
/// lazer's `lastActiveRateAdjustMod`, kept by `storeLastActiveRateAdjustMod` and the setting-change tracker; a single
/// rate mod in `mods` refreshes it here, which is what those callbacks amount to between two presses). Returns the new
/// selection, the speed the toast shows (`SpeedChangeToast`), and the new last rate mod to keep; `None` when the
/// intended set would be incompatible (lazer's `CheckCompatibleSet` refuses it and the selection is unchanged).
pub fn change_speed(mods: &[Mod], delta: f64, last_rate_mod: Option<&Mod>) -> Option<(Vec<Mod>, f64, Option<Mod>)> {
    let rates: Vec<&Mod> = mods.iter().filter(|m| is_rate_mod(m)).collect();
    let last = if rates.len() == 1 { Some(rates[0].clone()) } else { last_rate_mod.cloned() };
    let current = if rates.len() == 1 { rates[0].double("SpeedChange") } else { 1.0 };
    let target_speed = current + delta;

    // lazer: `Precision.AlmostEquals(targetSpeed, 1, 0.005)`: the rate mods go away, the toast still shows.
    if (target_speed - 1.0).abs() <= 0.005 {
        let kept: Vec<Mod> = mods.iter().filter(|m| !is_rate_mod(m)).cloned().collect();
        return Some((kept, target_speed, last));
    }

    let acronym = match last.as_ref().map(|m| m.def.acronym) {
        // lazer: a Daycore or Nightcore was last active: stay within that pair
        Some("DC" | "NC") => {
            if target_speed < 1.0 { "DC" } else { "NC" }
        }
        _ => {
            if target_speed < 1.0 { "HT" } else { "DT" }
        }
    };
    let def = ModDef::find(acronym)?;
    let mut target = Mod::new(def);
    // lazer: preserve the other settings of the last rate adjust mod (e.g. DT's AdjustPitch on the HT it becomes)
    if let Some(last) = &last {
        for (i, s) in target.def.settings.iter().enumerate() {
            if s.property == "SpeedChange" {
                continue;
            }
            if let Some(v) = last.setting(s.property)
                && std::mem::discriminant(&v) == std::mem::discriminant(&target.values[i])
            {
                target.values[i] = v;
            }
        }
    }
    // lazer: the setting's bindable clamps to its range (HT 0.5..0.99, DT 1.01..2.0)
    let speed = match target.def.settings.iter().find(|s| s.property == "SpeedChange").map(|s| s.kind) {
        // lazer: `BindableNumber.Value` set: clamped, then rounded to the setting's precision (0.01)
        Some(SettingKind::Double { min, max, precision, .. }) => {
            let mut v = target_speed.clamp(min, max);
            if precision > 0.0 {
                v = (v / precision).round_ties_even() * precision;
                v = ((v * 1e9).round() / 1e9).clamp(min, max);
            }
            v
        }
        _ => target_speed,
    };
    target.set_setting("SpeedChange", SettingValue::Double(speed));

    let mut intended: Vec<Mod> = mods.iter().filter(|m| !is_rate_mod(m)).cloned().collect();
    intended.push(target.clone());
    let refs: Vec<&Mod> = intended.iter().collect();
    if check_compatible_set(&refs).is_some() {
        return None;
    }
    Some((intended, speed, Some(target)))
}

/// lazer: `SpeedChangeToast`'s text (`ToastStrings.SpeedChangedTo`: "Speed changed to {0:N2}x").
pub fn speed_toast_text(speed: f64) -> String {
    format!("Speed changed to {speed:.2}x")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn m(a: &str) -> Mod {
        Mod::new(ModDef::find(a).unwrap())
    }

    const D: Difficulty = Difficulty { circle_size: 4.0, drain_rate: 6.0, overall_difficulty: 5.0, approach_rate: 8.0 };

    #[test]
    fn table_has_the_mods_the_overlay_lists() {
        let n = |t| ModDef::of_type(t).count();
        assert_eq!((n(ModType::DifficultyReduction), n(ModType::DifficultyIncrease), n(ModType::Automation), n(ModType::Conversion), n(ModType::Fun)), (4, 11, 5, 7, 19));
    }

    #[test]
    fn default_multipliers_match_the_oracle_dump() {
        // reference/golden/ui/mod-select/mods.json `score_multiplier` of single mods at their defaults
        let cases = [("EZ", 0.8), ("NF", 0.5), ("HT", 0.5499999999999998), ("HR", 1.09), ("DT", 1.23), ("HD", 1.04), ("TC", 1.02), ("FL", 1.2), ("BL", 1.24), ("TP", 0.01), ("CL", 0.985), ("WU", 1.046), ("WD", 0.6399999999999999), ("MG", 0.39999999999999997)];
        for (a, want) in cases {
            let got = score_multiplier(&[m(a)], &D);
            assert!((got - want).abs() < 1e-12, "{a}: {got} vs {want}");
        }
    }

    #[test]
    fn hidden_with_blinds_is_one_combination() {
        let got = score_multiplier(&[m("HD"), m("BL")], &D);
        assert!((got - 1.24).abs() < 1e-12);
        let got = score_multiplier(&[m("HD"), m("DT")], &D);
        assert!((got - 1.04 * 1.23).abs() < 1e-12, "{got}");
    }

    #[test]
    fn selecting_a_mod_removes_the_incompatible_ones() {
        let old = vec![m("HR"), m("HD")];
        let new = vec![m("HR"), m("HD"), m("EZ")];
        let got = compute_new_mods_from_selection(&old, &new);
        assert_eq!(got.iter().map(|x| x.acronym()).collect::<Vec<_>>(), vec!["HD", "EZ"]);
    }

    #[test]
    fn incompatible_sets_are_refused() {
        assert!(!is_compatible_set(&[m("DT"), m("HT")]));
        assert!(!is_compatible_set(&[m("DT"), m("DT")]));
        assert!(is_compatible_set(&[m("DT"), m("HD")]));
    }

    #[test]
    fn rate_multiplies_every_rate_mod() {
        // lazer: ModUtils.CalculateRateWithMods multiplies ApplyToRate(0, rate) of each IApplicableToRate mod
        let mut wu = m("WU");
        wu.set_setting("InitialRate", SettingValue::Double(1.2));
        let mut a = m("AS");
        a.set_setting("InitialRate", SettingValue::Double(1.1));
        assert_eq!(rate_of(&[m("HD")]), None);
        assert!((rate_of(&[m("HD"), wu.clone()]).unwrap() - 1.2).abs() < 1e-12);
        assert!((rate_of(&[a.clone(), wu]).unwrap() - 1.32).abs() < 1e-12);
        assert!((rate_of(&[m("HT"), a]).unwrap() - 0.75 * 1.1).abs() < 1e-12);
    }

    #[test]
    fn setting_descriptions_follow_the_mods_overrides() {
        // STRONG: read from ModAccuracyChallenge / ModBarrelRoll / ModTimeRamp / ModMuted / ModNoScope `SettingDescription`
        let desc = |m: &Mod| m.setting_description().into_iter().map(|(a, b)| format!("{a}: {b}")).collect::<Vec<_>>();
        let mut ac = m("AC");
        assert!(desc(&ac).is_empty());
        ac.set_setting("MinimumAccuracy", SettingValue::Double(0.935));
        ac.set_setting("AccuracyJudgeMode", SettingValue::Enum(1));
        ac.set_setting("Restart", SettingValue::Bool(true));
        assert_eq!(desc(&ac), ["Minimum accuracy: 93.5%", "Accuracy mode: Standard", "Restart on fail: On"]);
        let mut br = m("BR");
        br.set_setting("SpinSpeed", SettingValue::Double(3.0));
        br.set_setting("Direction", SettingValue::Enum(1));
        assert_eq!(desc(&br), ["Roll speed: 3.00 rpm", "Direction: Counterclockwise"]);
        let mut wu = m("WU");
        wu.set_setting("FinalRate", SettingValue::Double(1.75));
        wu.set_setting("AdjustPitch", SettingValue::Bool(false));
        assert_eq!(desc(&wu), ["Speed change: 1.00x to 1.75x", "Adjust pitch: Off"]);
        let mut mu = m("MU");
        mu.set_setting("MuteComboCount", SettingValue::Int(0));
        assert_eq!(desc(&mu), ["Final volume at combo: always muted"]);
        let mut ns = m("NS");
        ns.set_setting("HiddenComboCount", SettingValue::Int(0));
        assert_eq!(desc(&ns), ["Hidden at combo: always hidden"]);
    }

    #[test]
    fn rate_follows_the_speed_setting() {
        let mut dt = m("DT");
        assert_eq!(rate_of(&[dt.clone()]), Some(1.5));
        dt.set_setting("SpeedChange", SettingValue::Double(1.25));
        assert_eq!(rate_of(&[dt.clone()]), Some(1.25));
        assert!((score_multiplier(&[dt], &D) - ((1.2 - 1.0) * 0.46 + 1.0 - 0.01)).abs() < 1e-12);
    }

    /// lazer: `ModSpeedHotkeyHandler.ChangeSpeed` (±0.05 a press): creates DT/HT from nothing, moves an existing
    /// rate mod, removes it at 1x, stays in the NC/DC pair when one was last active, copies the other settings
    /// across, clamps to the mod's range and refuses an incompatible set.
    #[test]
    fn change_speed_follows_the_hotkey_handler() {
        let rate = |mods: &[Mod]| -> Option<(&'static str, f64)> { mods.iter().find(|x| is_rate_mod(x)).map(|x| (x.def.acronym, x.double("SpeedChange"))) };
        let rate_is = |mods: &[Mod], acronym: &str, speed: f64| { rate(mods).is_some_and(|(a, s)| a == acronym && (s - speed).abs() < 1e-12) };
        // from no mods: +0.05 makes DT 1.05, -0.05 makes HT 0.95
        let (mods, toast, _) = change_speed(&[], 0.05, None).unwrap();
        assert!(rate_is(&mods, "DT", 1.05), "{:?}", rate(&mods));
        assert!((toast - 1.05).abs() < 1e-12);
        let (mods, toast, _) = change_speed(&[], -0.05, None).unwrap();
        assert!(rate_is(&mods, "HT", 0.95), "{:?}", rate(&mods));
        assert!((toast - 0.95).abs() < 1e-12);
        // an existing DT moves with the press, other mods stay
        let mut dt = m("DT");
        dt.set_setting("SpeedChange", SettingValue::Double(1.25));
        let (mods, _, last) = change_speed(&[dt, m("HD")], 0.05, None).unwrap();
        assert!(rate_is(&mods, "DT", 1.30), "{:?}", rate(&mods));
        assert_eq!(mods.iter().map(|x| x.def.acronym).collect::<Vec<_>>(), ["HD", "DT"], "the rate mod is appended, as lazer's");
        assert_eq!(last.map(|x| x.def.acronym), Some("DT"));
        // at 1x the rate mod goes away (toast 1.0)
        let mut dt = m("DT");
        dt.set_setting("SpeedChange", SettingValue::Double(1.05));
        let (mods, toast, _) = change_speed(&[dt], -0.05, None).unwrap();
        assert!(rate(&mods).is_none() && mods.is_empty());
        assert!((toast - 1.0).abs() < 1e-12);
        // Nightcore last active: below 1x becomes Daycore, not Half Time
        let mut nc = m("NC");
        nc.set_setting("SpeedChange", SettingValue::Double(1.05));
        let (mods, _, _) = change_speed(&[nc.clone()], -0.10, None).unwrap();
        assert!(rate_is(&mods, "DC", 0.95), "{:?}", rate(&mods));
        // ... and the pair is remembered after the mod was taken away by hand (last active kept)
        let (mods, _, _) = change_speed(&[m("HD")], -0.05, Some(&nc)).unwrap();
        assert!(rate_is(&mods, "DC", 0.95), "{:?}", rate(&mods));
        // DT's AdjustPitch is copied to the HT it becomes
        let mut dt = m("DT");
        dt.set_setting("SpeedChange", SettingValue::Double(1.01));
        dt.set_setting("AdjustPitch", SettingValue::Bool(true));
        let (mods, _, _) = change_speed(&[dt], -0.05, None).unwrap();
        let ht = mods.iter().find(|x| x.def.acronym == "HT").unwrap();
        assert!(ht.bool("AdjustPitch"));
        assert!((ht.double("SpeedChange") - 0.96).abs() < 1e-12);
        // clamped at the top of DT's range
        let mut dt = m("DT");
        dt.set_setting("SpeedChange", SettingValue::Double(2.0));
        let (mods, toast, _) = change_speed(&[dt], 0.05, None).unwrap();
        assert!(rate_is(&mods, "DT", 2.0), "{:?}", rate(&mods));
        assert!((toast - 2.0).abs() < 1e-12);
        // incompatible with a selected mod (Wind Up cannot be with DT): refused, nothing changes
        assert!(change_speed(&[m("WU")], 0.05, None).is_none());
        assert_eq!(speed_toast_text(1.3), "Speed changed to 1.30x");
        // rounded to the setting's 0.01 precision as the bindable does: HT 0.75 down twice is 0.65, not 0.6499999999999999
        let (mods, _, _) = change_speed(&[m("HT")], -0.05, None).unwrap();
        let (mods, _, _) = change_speed(&mods, -0.05, None).unwrap();
        assert_eq!(rate(&mods), Some(("HT", 0.65)));
    }
}
