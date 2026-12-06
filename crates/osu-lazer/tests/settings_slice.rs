//! The settings overlay (`osu_lazer::settings`) run headless: its node count against the oracle's, and what the model and the keys do. The
//! tree compare with the oracle's `settings` target is `examples/settings_check.rs` + `tools/ui-compare/ui_compare.py tree`. Skips (and says
//! so) without `.assets/lazer`; the golden count is checked only when `reference/golden/ui/settings` is there.

use osu_lazer::settings::model::SettingChange;
use osu_lazer::settings::slice::{oracle_model, SettingsSlice, SliceConfig};
use std::path::PathBuf;

fn root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn slice(times: Vec<f64>, script: serde_json::Value) -> Option<SettingsSlice> {
    let assets = root().join(".assets/lazer");
    if !assets.join("Fonts.Torus.Torus-Regular.bin").exists() {
        eprintln!("SKIPPED: .assets/lazer has no fonts");
        return None;
    }
    Some(SettingsSlice::new(SliceConfig { width: 1920, height: 1080, snapshot_times: times, assets, script }, oracle_model()))
}

/// PROVEN: the oracle's present nodes of the settled panel at 1920x1080 are the ones this panel has.
#[test]
fn the_settled_panel_has_the_oracles_node_count() {
    let golden = root().join("reference/golden/ui/settings/settings.json");
    let Ok(text) = std::fs::read_to_string(&golden) else {
        eprintln!("SKIPPED: no golden {}", golden.display());
        return;
    };
    let g: serde_json::Value = serde_json::from_str(&text).expect("golden json");
    let want = g["snapshots"][1]["node_count"].as_u64().expect("node_count") as usize;
    let Some(mut s) = slice(vec![3000.0], serde_json::Value::Null) else { return };
    s.run(3000.0);
    assert_eq!(s.snapshots[0].lines.len(), want);
}

/// A value changed in the panel's model is shown and reported once.
#[test]
fn a_changed_value_is_shown_and_reported_once() {
    let Some(mut s) = slice(vec![], serde_json::Value::Null) else { return };
    s.run(400.0);
    assert!(s.panel.model.take_changes().is_empty(), "building the panel changes nothing");
    s.panel.model.music.set(0.3);
    s.panel.model.hit_lighting.set(false);
    s.step(404.0);
    assert_eq!(s.panel.model.take_changes(), vec![SettingChange::MusicVolume(0.3), SettingChange::HitLighting(false)]);
    assert!(s.panel.model.take_changes().is_empty());
    s.tree.read_all();
    let lines = s.dump().join("\n");
    assert!(lines.contains("\"text\":\"30%\"") || lines.contains("\"text\": \"30%\""), "the slider's label shows the new value");
}

/// The search box filters the items by caption.
#[test]
fn typing_in_the_search_box_hides_what_does_not_match() {
    let Some(mut s) = slice(vec![], serde_json::Value::Null) else { return };
    s.run(400.0);
    let before = s.dump().len();
    s.panel.type_text(&mut s.tree, "offset");
    s.step(404.0);
    s.step(808.0);
    let after = s.dump().len();
    assert!(after < before, "{after} < {before}");
    assert_eq!(s.panel.search_text(), "offset");
    s.panel.backspace(&mut s.tree);
    s.panel.backspace(&mut s.tree);
    s.panel.backspace(&mut s.tree);
    s.panel.backspace(&mut s.tree);
    s.panel.backspace(&mut s.tree);
    s.panel.backspace(&mut s.tree);
    s.step(1212.0);
    s.step(1616.0);
    assert_eq!(s.dump().len(), before, "an empty search shows everything again");
}

/// Escape closes the panel, a step at a time: the key panel first, then the overlay.
#[test]
fn escape_goes_back_one_step() {
    let Some(mut s) = slice(vec![], serde_json::Value::Null) else { return };
    s.run(400.0);
    s.panel.open_keys(&mut s.tree);
    assert!(s.panel.keys.is_shown());
    assert!(!s.panel.escape(&mut s.tree), "the first Escape closes the key panel only");
    assert!(!s.panel.keys.is_shown() && s.panel.is_shown());
    assert!(s.panel.escape(&mut s.tree), "the second closes the overlay");
    assert!(!s.panel.is_shown());
    // it slides out and is gone
    s.run(1400.0);
    assert!(!s.panel.is_visible(&s.tree));
}
