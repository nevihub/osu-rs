//! The mod presets of the mod select's preset column: lazer's own (read from a copy of the user's `client.realm`, never written) and the ones
//! osu-rs keeps itself in `mod-presets.json` next to its settings file.
//!
//! lazer: osu.Game/Rulesets/Mods/ModPreset.cs, osu.Game/Overlays/Mods/ModPresetColumn.cs

use osu_lazer::mod_select::presets::{lazer_preset, own_presets_from_json, own_presets_to_json, ModPreset};
use std::path::PathBuf;
use std::sync::OnceLock;
use std::sync::atomic::{AtomicBool, Ordering};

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

/// lazer's osu!standard presets, read only from a temporary database copy.
fn load_lazer() -> Option<Vec<ModPreset>> {
    let dir = osu_library::find_lazer_data_dir()?;
    match osu_library::read_lazer_mod_presets(&dir, "osu") {
        Ok(rows) => Some(rows.iter().filter_map(|r| lazer_preset(&r.name, &r.description, &r.mods_json)).collect()),
        Err(e) => {
            crate::diag_warn!("mod presets: {e}");
            None
        }
    }
}

struct PresetCache {
    ready: OnceLock<Vec<ModPreset>>,
    loading: AtomicBool,
}

impl PresetCache {
    const fn new() -> Self {
        Self { ready: OnceLock::new(), loading: AtomicBool::new(false) }
    }

    fn start(&'static self, load: impl FnOnce() -> Option<Vec<ModPreset>> + Send + 'static) -> Option<std::thread::JoinHandle<()>> {
        if self.ready.get().is_some() || self.loading.swap(true, Ordering::AcqRel) {
            return None;
        }
        match std::thread::Builder::new().name("lazer-mod-presets".into()).spawn(move || {
            if self.ready.get().is_none()
                && let Some(presets) = load()
            {
                let _ = self.ready.set(without_fun_mods(presets));
            }
            self.loading.store(false, Ordering::Release);
        }) {
            Ok(worker) => Some(worker),
            Err(e) => {
                self.loading.store(false, Ordering::Release);
                crate::diag_warn!("mod presets worker: {e}");
                None
            }
        }
    }
}

static LAZER_PRESETS: PresetCache = PresetCache::new();

pub fn warm_up() {
    LAZER_PRESETS.start(load_lazer);
}

pub(crate) fn cached_lazer() -> Option<&'static [ModPreset]> {
    LAZER_PRESETS.ready.get().map(Vec::as_slice)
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

    #[test]
    fn failed_preset_warmup_can_retry_on_open() {
        static CACHE: PresetCache = PresetCache::new();
        CACHE.start(|| None).unwrap().join().unwrap();
        assert!(CACHE.ready.get().is_none());
        CACHE.start(|| Some(vec![preset("recovered", &["HD"])])).unwrap().join().unwrap();
        assert_eq!(CACHE.ready.get().unwrap()[0].name, "recovered");
        assert!(CACHE.start(|| panic!("successful reads are cached")).is_none());
    }

    #[test]
    #[ignore = "mod select timings with local resources"]
    fn mod_open_timing() {
        use osu_lazer::mod_select::footer::MapInfo;
        use osu_lazer::song_select::host::SongSelectHost;
        use std::time::Instant;
        let assets = crate::skin::asset_dir().expect("local resources");
        let fonts = crate::lazer_select::read_fonts(&assets).unwrap();
        let make_host = || SongSelectHost::new(fonts.clone(), &assets, [1280.0, 720.0], Vec::new());
        let map = MapInfo { stars: 0.0, bpm: 0.0, cs: 5.0, ar: 5.0, od: 5.0, hp: 5.0 };
        let mut cold = make_host();
        cold.frame(0.0);
        let start = Instant::now();
        let presets = without_fun_mods(load_lazer().unwrap_or_default().into_iter().chain(load_own()).collect());
        cold.set_presets(presets.clone());
        cold.open_mods(&[], map);
        let cold_open = start.elapsed();
        let start = Instant::now();
        cold.frame(16.0);
        let cold_frame = start.elapsed();

        let mut warm = make_host();
        warm.set_presets(presets);
        warm.prepare_mods(map);
        warm.frame(0.0);
        let start = Instant::now();
        warm.open_mods(&[], map);
        let warm_open = start.elapsed();
        let start = Instant::now();
        warm.frame(16.0);
        let warm_frame = start.elapsed();
        assert!(cold.mods_open() && warm.mods_open());
        println!("mod open: {:.2} -> {:.2} ms; first frame {:.2} -> {:.2} ms", cold_open.as_secs_f64() * 1000.0, warm_open.as_secs_f64() * 1000.0, cold_frame.as_secs_f64() * 1000.0, warm_frame.as_secs_f64() * 1000.0);
    }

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
