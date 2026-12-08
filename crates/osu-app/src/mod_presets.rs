//! The mod presets of the mod select's preset column: lazer's own (read from a copy of the user's `client.realm`, never written) and the ones
//! osu-rs keeps itself in `mod-presets.json` next to its settings file.
//!
//! lazer: osu.Game/Rulesets/Mods/ModPreset.cs, osu.Game/Overlays/Mods/ModPresetColumn.cs

use osu_lazer::mod_select::presets::{lazer_preset, own_presets_from_json, own_presets_to_json, ModPreset};
use std::path::{Path, PathBuf};
use std::sync::OnceLock;
use std::sync::atomic::{AtomicBool, Ordering};

/// Where osu-rs's own presets are: beside the settings file, `None` for a test binary with no settings file.
pub fn own_file() -> Option<PathBuf> {
    crate::settings::file_path().map(|p| p.with_file_name("mod-presets.json"))
}

/// Reads osu-rs's own presets from `path`.
pub fn load_own_from(path: &Path) -> Vec<ModPreset> {
    std::fs::read_to_string(path).ok().map(|t| own_presets_from_json(&t)).unwrap_or_default()
}

/// Writes osu-rs's own presets to `path` (the lazer ones in `presets` are left out).
pub fn save_own_to(path: &Path, presets: &[ModPreset]) {
    if let Some(dir) = path.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    if let Err(e) = std::fs::write(path, own_presets_to_json(presets)) {
        crate::diag_warn!("mod presets: {e}");
    }
}

/// osu-rs's own presets.
pub fn load_own() -> Vec<ModPreset> {
    own_file().map(|p| load_own_from(&p)).unwrap_or_default()
}

/// Writes osu-rs's own presets (the lazer ones in `presets` are left out).
pub fn save_own(presets: &[ModPreset]) {
    if crate::settings::built_for_tests() {
        return;
    }
    let Some(path) = own_file() else { return };
    save_own_to(&path, presets);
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

    #[test]
    fn edited_own_preset_persists_across_reload() {
        use osu_lazer::mod_select::footer::MapInfo;
        use osu_lazer::song_select::data::{DifficultyInfo, SetInfo};
        use osu_lazer::song_select::host::{HostEvent, HostKey, SongSelectHost};
        use osu_ui::{MouseButton, NodeId, Tree};

        let Some(assets) = crate::skin::asset_dir() else { return };
        let fonts = crate::lazer_select::read_fonts(&assets).unwrap();
        let make_host = || {
            let mut set = SetInfo::new(1, "Song", "Artist", "Mapper");
            set.difficulties.push(DifficultyInfo { name: "Normal".into(), md5: "A".into(), ..Default::default() });
            SongSelectHost::new(fonts.clone(), &assets, [1366.0, 768.0], vec![set])
        };
        let run = |h: &mut SongSelectHost, t: &mut f64, ms: f64| -> Vec<HostEvent> {
            let until = *t + ms;
            let mut out = Vec::new();
            while *t < until {
                out.extend(h.frame(*t));
                *t += 4.0;
            }
            out
        };
        fn find(tree: &Tree, from: NodeId, name: &str) -> Vec<NodeId> {
            let mut out = Vec::new();
            let mut stack = vec![from];
            while let Some(n) = stack.pop() {
                let node = tree.node(n);
                if node.type_name == Some(name) || node.name == name {
                    out.push(n);
                }
                stack.extend(node.children.iter().rev());
            }
            out
        }
        fn text_of(tree: &Tree, from: NodeId) -> Vec<String> {
            let mut out = Vec::new();
            let mut stack = vec![from];
            while let Some(n) = stack.pop() {
                let node = tree.node(n);
                if node.alpha > 0.0 && let Some(t) = node.text.as_ref() {
                    out.push(t.text.clone());
                }
                stack.extend(node.children.iter().rev());
            }
            out
        }

        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("mod-presets.json");
        let lazer = lazer_preset("Lazer", "read-only", r#"[{"acronym":"HD"}]"#).unwrap();
        let own = preset("Before", &["HR"]);
        save_own_to(&path, &[own]);

        let map = MapInfo { stars: 0.0, bpm: 0.0, cs: 5.0, ar: 5.0, od: 5.0, hp: 5.0 };
        let mut h = make_host();
        let loaded: Vec<ModPreset> = std::iter::once(lazer.clone()).chain(load_own_from(&path)).collect();
        h.set_presets(loaded);
        let mut t = 0.0;
        run(&mut h, &mut t, 500.0);
        h.open_mods(&[], map);
        run(&mut h, &mut t, 2500.0);

        let panel = find(&h.tree, h.tree.root(), "ModPresetPanel").into_iter().find(|p| text_of(&h.tree, *p).iter().any(|s| s == "Before")).unwrap();
        let q = h.tree.screen_space_draw_quad(panel);
        h.mouse_move((q.tl.x + q.br.x) / 2.0, (q.tl.y + q.br.y) / 2.0);
        run(&mut h, &mut t, 40.0);
        h.mouse_button(MouseButton::Right, true);
        run(&mut h, &mut t, 40.0);
        h.mouse_button(MouseButton::Right, false);
        run(&mut h, &mut t, 40.0);

        let edit_item = find(&h.tree, h.tree.root(), "DrawableOsuMenuItem")[0];
        let q = h.tree.screen_space_draw_quad(edit_item);
        h.mouse_move((q.tl.x + q.br.x) / 2.0, (q.tl.y + q.br.y) / 2.0);
        run(&mut h, &mut t, 40.0);
        h.mouse_button(MouseButton::Left, true);
        run(&mut h, &mut t, 40.0);
        h.mouse_button(MouseButton::Left, false);
        run(&mut h, &mut t, 40.0);

        for _ in 0..6 {
            h.key(HostKey::Backspace, true);
            h.key(HostKey::Backspace, false);
        }
        h.type_text("After");
        h.key(HostKey::Tab, true);
        h.key(HostKey::Tab, false);
        h.type_text("persisted desc");
        h.key(HostKey::Enter, true);
        h.key(HostKey::Enter, false);
        let events = run(&mut h, &mut t, 400.0);
        let saved = events.iter().rev().find_map(|e| if let HostEvent::PresetsChanged(p) = e { Some(p.clone()) } else { None }).expect("saved");
        save_own_to(&path, &saved);

        let json = std::fs::read_to_string(&path).unwrap();
        assert!(!json.contains("Lazer"), "lazer presets must not be written to own file");
        let reloaded = load_own_from(&path);
        assert_eq!(reloaded.len(), 1);
        assert_eq!(reloaded[0].name, "After");
        assert_eq!(reloaded[0].description, "persisted desc");
        assert_eq!(reloaded[0].mods.iter().map(|m| m.def.acronym).collect::<Vec<_>>(), vec!["HR"]);
    }
}
