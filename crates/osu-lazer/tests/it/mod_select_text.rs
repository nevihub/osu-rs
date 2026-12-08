//! The text lazer's mod select shows for mods and their settings, against `reference/golden/mod-select-text/text.json` (the oracle's
//! `mod-text` run, twice, identical): `Mod.SettingDescription` of every osu!standard mod with each setting changed alone and all together
//! (the footer's and the preset tooltips' lines), and `ModUtils.CalculateRateWithMods` of a few sets of mods (the rate the footer counts).

use crate::common::root;
use osu_lazer::mod_select::model::{rate_of, Mod, ModDef, SettingKind, SettingValue};

fn value_of(kind: &SettingKind, v: &serde_json::Value) -> SettingValue {
    match kind {
        SettingKind::Int { .. } => SettingValue::Int(v.as_i64().expect("int") as i32),
        SettingKind::Float { .. } => SettingValue::Float(v.as_f64().expect("float") as f32),
        SettingKind::Double { .. } => SettingValue::Double(v.as_f64().expect("double")),
        SettingKind::Bool { .. } => SettingValue::Bool(v.as_bool().expect("bool")),
        SettingKind::Enum { values, .. } => SettingValue::Enum(values.iter().position(|n| *n == v.as_str().expect("enum name")).expect("a known enum name")),
        SettingKind::Difficulty => SettingValue::Difficulty(Some(v.as_f64().expect("difficulty") as f32)),
        SettingKind::Seed => SettingValue::Seed(Some(v.as_i64().expect("seed") as i32)),
    }
}

fn build(m: &serde_json::Value) -> Mod {
    let acronym = m["acronym"].as_str().expect("acronym");
    let mut ours = Mod::new(ModDef::find(acronym).unwrap_or_else(|| panic!("no mod {acronym}")));
    for s in m["settings"].as_array().expect("settings") {
        let property = s["property"].as_str().expect("property");
        let kind = ours.def.settings.iter().find(|d| d.property == property).unwrap_or_else(|| panic!("{acronym} has no setting {property}")).kind;
        assert!(ours.set_setting(property, value_of(&kind, &s["value"])));
    }
    ours
}

fn golden() -> Option<serde_json::Value> {
    let path = root().join("reference/golden/mod-select-text/text.json");
    let Ok(text) = std::fs::read_to_string(&path) else {
        skipped!("no golden {}", path.display());
        return None;
    };
    Some(serde_json::from_str(&text).expect("golden json"))
}

#[test]
fn setting_descriptions_match_lazer() {
    let Some(g) = golden() else { return };
    let mut problems = Vec::new();
    let mut checked = 0;
    for case in g["cases"].as_array().expect("cases") {
        for m in case["mods"].as_array().expect("mods") {
            let ours = build(m);
            // `ModAccuracyChallenge` formats the minimum accuracy as `P1` into a `LocalisableString`; the oracle (no localisation manager) calls
            // `ToString()` on it, which is the invariant culture's percent ("90.3 %"). The game's English locale prints "90.3%".
            let want: Vec<(String, String)> = m["description"]
                .as_array()
                .expect("description")
                .iter()
                .map(|p| (p[0].as_str().expect("label").to_string(), p[1].as_str().expect("value").replace(" %", "%")))
                .collect();
            let got: Vec<(String, String)> = ours.setting_description().into_iter().map(|(a, b)| (a.to_string(), b)).collect();
            if want != got {
                problems.push(format!("{}: lazer {want:?}, ours {got:?}", case["name"]));
            }
            checked += 1;
        }
    }
    assert!(checked >= 100, "only {checked} mods checked");
    assert!(problems.is_empty(), "{} differences:\n{}", problems.len(), problems.join("\n"));
}

#[test]
fn rate_matches_lazer() {
    let Some(g) = golden() else { return };
    let mut problems = Vec::new();
    for case in g["cases"].as_array().expect("cases") {
        let mods: Vec<Mod> = case["mods"].as_array().expect("mods").iter().map(build).collect();
        let want = case["rate"].as_f64().expect("rate");
        let got = rate_of(&mods).unwrap_or(1.0);
        if want != got {
            problems.push(format!("{}: lazer {want}, ours {got}", case["name"]));
        }
    }
    assert!(problems.is_empty(), "{} differences:\n{}", problems.len(), problems.join("\n"));
}
