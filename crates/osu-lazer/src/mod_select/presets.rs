//! Mod presets: a named set of configured mods (`ModPreset`), the JSON of its mods (`APIMod`), and the file form of the presets osu-rs
//! keeps itself.
//!
//! lazer: osu.Game/Rulesets/Mods/ModPreset.cs, osu.Game/Online/API/APIMod.cs, osu.Game/Overlays/Mods/ModPresetPanel.cs (`updateActiveState`)
//!
//! shortcut: an enum setting is read from a number (its index) or a name and written as its index; lazer's own JSON for an enum setting was not
//! compared, upgrade when a preset of the user's with an enum setting shows what it writes.

use super::model::*;
use serde_json::{json, Map, Value};

/// Where a preset lives. lazer's own are read-only here; osu-rs's are kept in osu-rs's settings folder.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PresetSource {
    Lazer,
    Own,
}

/// lazer: ModPreset (the fields the column shows)
#[derive(Clone, Debug, PartialEq)]
pub struct ModPreset {
    pub name: String,
    pub description: String,
    pub mods: Vec<Mod>,
    pub source: PresetSource,
}

impl ModPreset {
    /// lazer: ModPresetPanel.updateActiveState: the preset is active when its mods are exactly the selected mods without the system ones.
    pub fn matches(&self, selected: &[Mod]) -> bool {
        let selected: Vec<&Mod> = selected.iter().filter(|m| m.def.ty != ModType::System).collect();
        self.mods.len() == selected.len() && self.mods.iter().all(|m| selected.contains(&m))
    }

    /// lazer: ModPresetPanel.FilterTerms
    pub fn filter_terms(&self) -> Vec<String> {
        let mut out = vec![self.name.clone(), self.description.clone()];
        for m in &self.mods {
            out.extend([m.def.name.to_string(), m.def.acronym.to_string(), m.def.description.to_string()]);
        }
        out
    }
}

/// lazer: the preset's `Select`: the preset's mods plus the system mods that are selected and not incompatible with them.
pub fn mods_after_selecting(preset: &ModPreset, selected: &[Mod]) -> Vec<Mod> {
    let mut out = preset.mods.clone();
    out.extend(selected.iter().filter(|m| m.def.ty == ModType::System && !m.def.incompatible.iter().any(|a| preset.mods.iter().any(|p| p.def.acronym == *a))).cloned());
    out
}

/// lazer: the preset's `Deselect`: `selectedMods.Except(Preset.Mods)`.
pub fn mods_after_deselecting(preset: &ModPreset, selected: &[Mod]) -> Vec<Mod> {
    selected.iter().filter(|m| !preset.mods.contains(m)).cloned().collect()
}

/// `ToSnakeCase` of a property name, compared without the underscores and case.
fn same_key(property: &str, key: &str) -> bool {
    let norm = |s: &str| s.chars().filter(|c| *c != '_').flat_map(char::to_lowercase).collect::<String>();
    norm(property) == norm(key)
}

fn snake(property: &str) -> String {
    let mut out = String::new();
    for (i, c) in property.chars().enumerate() {
        if c.is_uppercase() {
            if i > 0 {
                out.push('_');
            }
            out.extend(c.to_lowercase());
        } else {
            out.push(c);
        }
    }
    out
}

fn value_of(kind: &SettingKind, v: &Value) -> Option<SettingValue> {
    Some(match kind {
        SettingKind::Int { .. } => SettingValue::Int(v.as_i64()? as i32),
        SettingKind::Float { .. } => SettingValue::Float(v.as_f64()? as f32),
        SettingKind::Double { .. } => SettingValue::Double(v.as_f64()?),
        SettingKind::Bool { .. } => SettingValue::Bool(v.as_bool()?),
        SettingKind::Enum { values, .. } => match v {
            Value::Number(n) => SettingValue::Enum((n.as_u64()? as usize).min(values.len().saturating_sub(1))),
            Value::String(s) => SettingValue::Enum(values.iter().position(|x| x.eq_ignore_ascii_case(s))?),
            _ => return None,
        },
        SettingKind::Difficulty => SettingValue::Difficulty(if v.is_null() { None } else { Some(v.as_f64()? as f32) }),
        SettingKind::Seed => SettingValue::Seed(if v.is_null() { None } else { Some(v.as_i64()? as i32) }),
    })
}

fn json_of(v: &SettingValue) -> Value {
    match *v {
        SettingValue::Int(i) => json!(i),
        SettingValue::Float(f) => json!(f),
        SettingValue::Double(d) => json!(d),
        SettingValue::Bool(b) => json!(b),
        SettingValue::Enum(i) => json!(i),
        SettingValue::Difficulty(d) => d.map_or(Value::Null, |d| json!(d)),
        SettingValue::Seed(s) => s.map_or(Value::Null, |s| json!(s)),
    }
}

/// lazer: `APIMod.ToMod(ruleset)` for a list of them. A mod that is not in the table is dropped, a setting that does not parse keeps its default.
pub fn mods_from_api_json(text: &str) -> Vec<Mod> {
    let Ok(Value::Array(list)) = serde_json::from_str::<Value>(text) else { return Vec::new() };
    list.iter().filter_map(mod_from_value).collect()
}

fn mod_from_value(v: &Value) -> Option<Mod> {
    let def = ModDef::find(v.get("acronym")?.as_str()?)?;
    let mut m = Mod::new(def);
    if let Some(Value::Object(settings)) = v.get("settings") {
        for (i, s) in def.settings.iter().enumerate() {
            if let Some((_, raw)) = settings.iter().find(|(k, _)| same_key(s.property, k))
                && let Some(value) = value_of(&s.kind, raw)
            {
                m.values[i] = value;
            }
        }
    }
    Some(m)
}

fn mod_to_value(m: &Mod) -> Value {
    let mut settings = Map::new();
    // `new APIMod(mod)` lists the settings that are not at their default
    for (s, v) in m.def.settings.iter().zip(&m.values) {
        if *v != s.kind.default_value() {
            settings.insert(snake(s.property), json_of(v));
        }
    }
    json!({ "acronym": m.def.acronym, "settings": settings })
}

/// lazer: `JsonConvert.SerializeObject(mods.Select(m => new APIMod(m)))`
pub fn mods_to_api_json(mods: &[Mod]) -> String {
    Value::Array(mods.iter().map(mod_to_value).collect()).to_string()
}

/// The file osu-rs keeps its own presets in: a list of `{ name, description, mods: [APIMod] }`.
pub fn own_presets_to_json(presets: &[ModPreset]) -> String {
    let list: Vec<Value> = presets
        .iter()
        .filter(|p| p.source == PresetSource::Own)
        .map(|p| json!({ "name": p.name, "description": p.description, "mods": Value::Array(p.mods.iter().map(mod_to_value).collect()) }))
        .collect();
    serde_json::to_string_pretty(&json!({ "presets": list })).unwrap_or_default()
}

/// The presets of the file above (an unreadable file gives none).
pub fn own_presets_from_json(text: &str) -> Vec<ModPreset> {
    let Ok(v) = serde_json::from_str::<Value>(text) else { return Vec::new() };
    let Some(list) = v.get("presets").and_then(Value::as_array) else { return Vec::new() };
    list.iter()
        .filter_map(|p| {
            let mods = p.get("mods")?.as_array()?.iter().filter_map(mod_from_value).collect();
            Some(ModPreset { name: p.get("name")?.as_str()?.to_string(), description: p.get("description").and_then(Value::as_str).unwrap_or_default().to_string(), mods, source: PresetSource::Own })
        })
        .collect()
}

/// lazer: `ModPreset.Mods` of a database row (`Name`, `Description`, the `Mods` JSON). A preset with no known mod is dropped.
pub fn lazer_preset(name: &str, description: &str, mods_json: &str) -> Option<ModPreset> {
    let mods = mods_from_api_json(mods_json);
    (!mods.is_empty()).then(|| ModPreset { name: name.to_string(), description: description.to_string(), mods, source: PresetSource::Lazer })
}

/// The name a preset made from `mods` gets (the add button has no name box): the acronyms joined, numbered when it is taken.
// shortcut: lazer's `AddPresetPopover` asks for a name and a description; upgrade with a popover once the framework's popover is ported
pub fn default_name(mods: &[Mod], taken: &[ModPreset]) -> String {
    let base: String = mods.iter().map(|m| m.def.acronym).collect::<Vec<_>>().join("");
    let mut name = base.clone();
    let mut n = 2;
    while taken.iter().any(|p| p.name == name) {
        name = format!("{base} {n}");
        n += 1;
    }
    name
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn api_mods_round_trip_with_settings() {
        let json = r#"[{"acronym":"DT","settings":{"speed_change":1.3,"adjust_pitch":true}},{"acronym":"HD"},{"acronym":"ZZ"}]"#;
        let mods = mods_from_api_json(json);
        assert_eq!(mods.len(), 2, "the unknown ZZ is dropped");
        assert_eq!(mods[0].def.acronym, "DT");
        assert_eq!(mods[0].double("SpeedChange"), 1.3);
        assert!(mods[0].bool("AdjustPitch"));
        assert!(mods[1].uses_default_configuration());
        // written back: only what differs from the default
        let back = mods_from_api_json(&mods_to_api_json(&mods));
        assert_eq!(back, mods);
        assert!(mods_to_api_json(&mods[1..]).contains("\"settings\":{}"));
    }

    #[test]
    fn a_preset_is_active_when_its_mods_are_the_selection() {
        let p = lazer_preset("x", "", r#"[{"acronym":"HD"},{"acronym":"DT"}]"#).unwrap();
        let hd = Mod::new(ModDef::find("HD").unwrap());
        let dt = Mod::new(ModDef::find("DT").unwrap());
        assert!(p.matches(&[dt.clone(), hd.clone()]));
        assert!(!p.matches(std::slice::from_ref(&hd)));
        let mut dt2 = dt.clone();
        dt2.set_setting("SpeedChange", SettingValue::Double(1.4));
        assert!(!p.matches(&[hd.clone(), dt2]), "a changed setting is another mod");
        // deselecting removes the preset's mods only
        let ez = Mod::new(ModDef::find("EZ").unwrap());
        assert_eq!(mods_after_deselecting(&p, &[hd, dt, ez.clone()]), vec![ez]);
    }

    #[test]
    fn a_taken_default_name_is_numbered() {
        let mods = mods_from_api_json(r#"[{"acronym":"HR"}]"#);
        let a = ModPreset { name: "HR".into(), description: String::new(), mods: mods.clone(), source: PresetSource::Own };
        assert_eq!(default_name(&mods, &[]), "HR");
        assert_eq!(default_name(&mods, std::slice::from_ref(&a)), "HR 2");
        let b = ModPreset { name: "HR 2".into(), ..a.clone() };
        assert_eq!(default_name(&mods, &[a, b]), "HR 3");
    }

    #[test]
    fn own_presets_file_round_trips() {
        let p = ModPreset { name: "mine".into(), description: "d".into(), mods: mods_from_api_json(r#"[{"acronym":"HR"}]"#), source: PresetSource::Own };
        let lazer = ModPreset { source: PresetSource::Lazer, ..p.clone() };
        let text = own_presets_to_json(&[p.clone(), lazer]);
        assert_eq!(own_presets_from_json(&text), vec![p]);
        assert!(own_presets_from_json("not json").is_empty());
    }
}
