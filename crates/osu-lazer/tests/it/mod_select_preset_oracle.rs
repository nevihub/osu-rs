//! The "Personal Presets" column, its tooltip, the add preset popover and the edit preset popover of the mod select overlay against
//! `reference/golden/mod-select-presets/presets.json`: the oracle's run (`ORACLE_MOD_PRESETS=1 ORACLE_MOD_TOOLTIPS=1`, three `ModPreset`s in a scratch
//! realm, `ShowPresets = true`) of `tools/lazer-oracle/scripts/mod-select-presets.json` (twice, identical apart from `wall_ms`):
//! hover the first preset, type "zen" into the search box and delete it again, click the first preset, open the add popover with the + button,
//! type a name and a description, save, right-click the new preset, "Edit...", change its name, "Use current mods", Save.
//!
//! Compared node by node at the times of `TIMES`: the whole column (panels, their texts, hover and active states, the filter, the + button), and
//! each popover, the preset tooltip and the context menu from their own root (the oracle's containers around them differ from ours), plus the
//! selected mods of the oracle's trace.
//!
//! lazer: osu.Game/Overlays/Mods/ModPresetColumn.cs, ModPresetPanel.cs, AddPresetButton.cs, AddPresetPopover.cs, EditPresetPopover.cs, ModPresetTooltip.cs

use super::mod_select_footer_map::tooltips_only;
use super::mod_select_panels::{compare_under, selected_trace};
use crate::common::root;
use osu_lazer::mod_select::presets::{mods_from_api_json, ModPreset, PresetSource};
use osu_lazer::mod_select::slice::{ModSelectSlice, SliceConfig, ORACLE_MAP};

pub(crate) const TIMES: [f64; 26] = [
    3000.0, 3400.0, 4000.0, 4500.0, 5400.0, 6100.0, 6400.0, 6900.0, 8000.0, 9000.0, 10500.0, 11000.0, 11700.0, 12000.0, 12700.0, 13700.0, 14500.0, 15800.0,
    16700.0, 17400.0, 17800.0, 18800.0, 19900.0, 20800.0, 21800.0, 22500.0,
];

/// The three presets the oracle writes to its realm (`UiTreeCommand.addModPresets`).
fn seeded() -> Vec<ModPreset> {
    let p = |name: &str, description: &str, json: &str| ModPreset { name: name.into(), description: description.into(), mods: mods_from_api_json(json), source: PresetSource::Own };
    vec![
        p("Speed practice", "Faster, with hidden", r#"[{"acronym":"DT","settings":{"speed_change":1.25}},{"acronym":"HD"}]"#),
        p("Easy farm", "", r#"[{"acronym":"EZ"},{"acronym":"NF"}]"#),
        p("Zen", "Hard rock and flashlight for a long description that does not fit on the panel", r#"[{"acronym":"HR"},{"acronym":"FL"}]"#),
    ]
}

fn golden() -> Option<serde_json::Value> {
    let g = std::fs::read_to_string(root().join("reference/golden/mod-select-presets/presets.json")).ok()?;
    Some(serde_json::from_str(&g).expect("golden json"))
}

pub(crate) fn run(times: &[f64], until: f64) -> Option<ModSelectSlice> {
    let script_file = root().join("tools/lazer-oracle/scripts/mod-select-presets.json");
    let assets = root().join(".assets/lazer");
    let Ok(sc) = std::fs::read_to_string(&script_file) else {
        skipped!("no script");
        return None;
    };
    if !assets.join("Fonts.Torus.Torus-Regular.bin").exists() {
        skipped!(".assets/lazer has no fonts");
        return None;
    }
    let script: serde_json::Value = serde_json::from_str(&sc).expect("script json");
    let mut s = ModSelectSlice::new(SliceConfig { width: 1920, height: 1080, snapshot_times: times.to_vec(), assets, script, map: ORACLE_MAP });
    s.enable_tooltips();
    s.enable_presets(seeded());
    s.run(until);
    Some(s)
}

/// The differences of the column and of everything else the script shows at the given times, from the roots in `roots`.
fn problems(times: &[f64], roots: &[&str], own_path: bool) -> Option<Vec<String>> {
    let want = golden()?;
    let _lock = crate::common::pixel_lock();
    let s = run(times, 22500.0)?;
    let keep = |d: &serde_json::Value| {
        let mut d = d.clone();
        d["snapshots"].as_array_mut().expect("snapshots").retain(|s| times.contains(&s["time"].as_f64().expect("time")));
        d
    };
    let (want, got) = (keep(&want), s.document("mod-select"));
    if let Ok(dir) = std::env::var("OSU_DUMP_DIR") {
        std::fs::write(std::path::Path::new(&dir).join("ours.json"), got.to_string()).expect("write dump");
    }
    Some(if own_path { compare_under(&want, &got, roots, &["OsuScrollbar"]) } else { compare_under(&tooltips_only(&want, roots), &tooltips_only(&got, roots), roots, &["OsuScrollbar"]) })
}

fn show(p: Vec<String>) {
    assert!(p.is_empty(), "{} differences:\n{}", p.len(), p.iter().take(std::env::var("OSU_DIFF_LIMIT").ok().and_then(|v| v.parse().ok()).unwrap_or(100)).cloned().collect::<Vec<_>>().join("\n"));
}

#[test]
fn preset_column_matches_the_oracle() {
    let Some(p) = problems(&TIMES, &["ModPresetColumn"], false) else {
        skipped!("no golden");
        return;
    };
    show(p);
}

#[test]
fn preset_tooltip_matches_the_oracle() {
    let Some(p) = problems(&TIMES, &["ModPresetTooltip"], false) else {
        skipped!("no golden");
        return;
    };
    show(p);
}

#[test]
fn add_preset_popover_matches_the_oracle() {
    let Some(p) = problems(&TIMES, &["AddPresetPopover"], false) else {
        skipped!("no golden");
        return;
    };
    show(p);
}

#[test]
fn edit_preset_popover_and_menu_match_the_oracle() {
    let Some(p) = problems(&TIMES, &["EditPresetPopover", "OsuContextMenu"], false) else {
        skipped!("no golden");
        return;
    };
    show(p);
}

#[test]
fn selected_mods_match_the_oracle() {
    let Some(want) = golden() else {
        skipped!("no golden");
        return;
    };
    let _lock = crate::common::pixel_lock();
    let Some(s) = run(&[3000.0], 22500.0) else { return };
    assert_eq!(s.selected_log, selected_trace(&want));
}

#[test]
#[ignore]
fn debug_dump() {
    let times: Vec<f64> = std::env::var("OSU_TIMES").unwrap_or_default().split(',').filter_map(|t| t.parse().ok()).collect();
    let _lock = crate::common::pixel_lock();
    let Some(s) = run(&times, std::env::var("OSU_UNTIL").ok().and_then(|v| v.parse().ok()).unwrap_or(22500.0)) else { return };
    let dir = std::env::var("OSU_DUMP_DIR").expect("dir");
    std::fs::write(std::path::Path::new(&dir).join("ours.json"), s.document("mod-select").to_string()).expect("write dump");
}
