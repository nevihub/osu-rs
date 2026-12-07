//! The mod presets of the mod select's preset column: lazer's own (read from a copy of the user's `client.realm`, never written) and the ones
//! osu-rs keeps itself in `mod-presets.json` next to its settings file.
//!
//! lazer: osu.Game/Rulesets/Mods/ModPreset.cs, osu.Game/Overlays/Mods/ModPresetColumn.cs

use osu_lazer::mod_select::presets::{lazer_preset, own_presets_from_json, own_presets_to_json, ModPreset};
use std::path::PathBuf;

/// Where osu-rs's own presets are: beside the settings file, `None` for a test binary with no settings file.
pub fn own_file() -> Option<PathBuf> {
    crate::settings::file_path().map(|p| p.with_file_name("mod-presets.json"))
}

/// osu-rs's own presets.
pub fn load_own() -> Vec<ModPreset> {
    own_file().and_then(|p| std::fs::read_to_string(p).ok()).map(|t| own_presets_from_json(&t)).unwrap_or_default()
}

/// Writes osu-rs's own presets (the lazer ones in `presets` are left out).
pub fn save_own(presets: &[ModPreset]) {
    if crate::settings::built_for_tests() {
        return;
    }
    let Some(path) = own_file() else { return };
    if let Some(dir) = path.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    if let Err(e) = std::fs::write(&path, own_presets_to_json(presets)) {
        crate::diag_warn!("mod presets: {e}");
    }
}

/// lazer's osu!standard presets of the user's database (read only; none when there is no lazer data or it cannot be read).
pub fn load_lazer() -> Vec<ModPreset> {
    let Some(dir) = osu_library::find_lazer_data_dir() else { return Vec::new() };
    match osu_library::read_lazer_mod_presets(&dir, "osu") {
        Ok(rows) => rows.iter().filter_map(|r| lazer_preset(&r.name, &r.description, &r.mods_json)).collect(),
        Err(e) => {
            crate::diag_warn!("mod presets: {e}");
            Vec::new()
        }
    }
}

/// Both lists together, as the column shows them (it sorts them by name).
pub fn load_all() -> Vec<ModPreset> {
    let mut all = load_lazer();
    all.extend(load_own());
    without_fun_mods(all)
}

/// osu-rs: a preset loses its Fun mods (user decision 2026-12-07: a practice client has none), and one left with no mod is dropped.
pub fn without_fun_mods(presets: Vec<ModPreset>) -> Vec<ModPreset> {
    presets
        .into_iter()
        .filter_map(|mut p| {
            let had = p.mods.len();
            p.mods.retain(|m| !m.def.is_unavailable());
            (had == 0 || !p.mods.is_empty()).then_some(p)
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use osu_lazer::mod_select::model::{Mod, ModDef};
    use osu_lazer::mod_select::presets::PresetSource;

    fn preset(name: &str, codes: &[&str]) -> ModPreset {
        ModPreset {
            name: name.into(),
            description: String::new(),
            mods: codes.iter().map(|c| Mod::new(ModDef::find(c).expect("a mod"))).collect(),
            source: PresetSource::Own,
        }
    }

    /// User decision 2026-12-07: a preset loses its Fun mods, and one that is only Fun mods is dropped.
    #[test]
    fn presets_lose_their_fun_mods() {
        let kept = without_fun_mods(vec![preset("a", &["HD", "TR"]), preset("b", &["TR", "MG"]), preset("c", &["DT"])]);
        let got: Vec<(&str, Vec<&str>)> = kept.iter().map(|p| (p.name.as_str(), p.mods.iter().map(|m| m.def.acronym).collect())).collect();
        assert_eq!(got, vec![("a", vec!["HD"]), ("c", vec!["DT"])]);
    }

    /// An old file of own presets with a Fun mod in it still loads, and the Fun mod is gone from what the column shows.
    #[test]
    fn an_old_preset_file_with_a_fun_mod_loads() {
        let text = own_presets_to_json(&[preset("old", &["HD", "TR"])]);
        let kept = without_fun_mods(own_presets_from_json(&text));
        assert_eq!(kept.len(), 1);
        assert_eq!(kept[0].mods.iter().map(|m| m.def.acronym).collect::<Vec<_>>(), vec!["HD"]);
    }
}
