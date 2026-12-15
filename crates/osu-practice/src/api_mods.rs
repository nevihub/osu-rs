//! A play's mods as the `.osr` score info's API mods (acronym plus settings).
use osu_replay::ApiMod;
use std::collections::BTreeMap;

/// Whether a mod code is a difficulty override (`AR9.5`): a Difficulty Adjust prefix and then a number, signed when extended
/// limits let it go below zero (`AR-5.0`).
fn is_override(code: &str) -> bool {
    let Some(rest) = ["CS", "AR", "OD", "HP"].iter().find_map(|&p| code.strip_prefix(p)) else {
        return false;
    };
    let mut chars = rest.chars();
    match chars.next() {
        Some(c) if c.is_ascii_digit() => true,
        Some('-' | '+') => chars.next().is_some_and(|c| c.is_ascii_digit()),
        _ => false,
    }
}

/// `AngleSharpness` -> `angle_sharpness`.
fn snake_case(name: &str) -> String {
    let mut out = String::new();
    for (i, c) in name.chars().enumerate() {
        if c.is_ascii_uppercase() {
            if i > 0 {
                out.push('_');
            }
            out.push(c.to_ascii_lowercase());
        } else {
            out.push(c);
        }
    }
    out
}

/// The JSON value of a setting written as text: a boolean, a whole number or a number when it reads as one, else the text.
fn setting_value(v: &str) -> serde_json::Value {
    if let Ok(b) = v.parse::<bool>() {
        serde_json::json!(b)
    } else if let Ok(n) = v.parse::<i64>() {
        serde_json::json!(n)
    } else if let Some(n) = v.parse::<f64>().ok().filter(|n| n.is_finite()) {
        serde_json::json!(n)
    } else {
        serde_json::json!(v)
    }
}

/// lazer: `APIMod`s of a saved play. The difficulty overrides become one Difficulty Adjust (`DA`), the speed a `speed_change` of the
/// speed mod (a speed other than the mod's own gets a Double Time or Half Time that carries it). `specs` (`ScoreRecord::mod_specs`) give the
/// other settings: Random's seed, Mirror's reflection, Hidden's `only_fade_approach_circles` ... so the replay plays the map it was played on.
pub fn api_mods(codes: &[String], rate: f64, specs: &[String]) -> Vec<ApiMod> {
    let mut out: Vec<ApiMod> = Vec::new();
    let mut da: BTreeMap<String, serde_json::Value> = BTreeMap::new();
    let mut da_extended = false;
    let mut has_speed = false;
    for c in codes {
        if is_override(c) {
            let (name, v) = c.split_at(2);
            if let Ok(v) = v.parse::<f64>() {
                da_extended |= !(0.0..=10.0).contains(&v);
                let key = match name {
                    "CS" => "circle_size",
                    "AR" => "approach_rate",
                    "OD" => "overall_difficulty",
                    _ => "drain_rate",
                };
                da.insert(key.to_string(), serde_json::json!(v));
            }
            continue;
        }
        let mut settings = BTreeMap::new();
        for (k, v) in spec_settings(specs, c).unwrap_or_default() {
            settings.insert(snake_case(k), setting_value(v));
        }
        if matches!(c.as_str(), "DT" | "NC" | "HT" | "DC") {
            has_speed = true;
            settings.insert("speed_change".to_string(), serde_json::json!(rate));
        }
        out.push(ApiMod { acronym: c.clone(), settings });
    }
    if !has_speed && (rate - 1.0).abs() > 1e-9 {
        out.push(ApiMod { acronym: if rate > 1.0 { "DT" } else { "HT" }.to_string(), settings: BTreeMap::from([("speed_change".to_string(), serde_json::json!(rate))]) });
    }
    if !da.is_empty() {
        // lazer: `OsuModDifficultyAdjust.ExtendedLimits` is one of its settings: without it the reader refuses the values
        // above 10 (or an Approach Rate below 0) that extended limits alone let a play carry, so persist it with them.
        if da_extended {
            da.insert("extended_limits".to_string(), serde_json::json!(true));
        }
        out.push(ApiMod { acronym: "DA".to_string(), settings: da });
    }
    out
}

/// The settings `specs` hold for the mod `acronym`, as (name, value) pairs; `None` when no entry names that mod.
pub fn spec_settings<'a>(specs: &'a [String], acronym: &str) -> Option<Vec<(&'a str, &'a str)>> {
    let spec = specs.iter().find(|s| s.split(':').next() == Some(acronym))?;
    Some(spec.split_once(':').map_or("", |(_, rest)| rest).split(';').filter_map(|a| a.split_once('=')).collect())
}
