//! The settings overlay (`osu_lazer::settings`) run headless: its nodes (path, type, text) against the oracle's, and what the model and the keys
//! do. The geometry compare with the oracle's `settings` target is `examples/settings_check.rs` + `tools/ui-compare/ui_compare.py tree`. Skips
//! (and says so) without `.assets/lazer`; the goldens (`settings-sections.json`, `settings-sections-<n>.json`: the oracle's `ui-tree settings
//! --only-present --times 1500,3000 --size 1920x1080`, the second kind with the sidebar click of `SECTION_BUTTONS` as `--script`) are read only
//! when `reference/golden/ui/settings` has them.

use osu_lazer::settings::model::SettingChange;
use osu_lazer::settings::slice::{oracle_model, SettingsSlice, SliceConfig};
use crate::common::{root};

fn slice(times: Vec<f64>, script: serde_json::Value) -> Option<SettingsSlice> {
    let assets = root().join(".assets/lazer");
    if !assets.join("Fonts.Torus.Torus-Regular.bin").exists() {
        skipped!(".assets/lazer has no fonts");
        return None;
    }
    Some(SettingsSlice::new(SliceConfig { width: 1920, height: 1080, snapshot_times: times, assets, script }, oracle_model()))
}

type Node = (String, String, String);

/// The oracle's nodes of snapshot `index` of golden `name` as `(path, type, text)`, or `None` (with a note) when the golden is not there.
fn golden_nodes(name: &str, index: usize) -> Option<Vec<Node>> {
    let golden = root().join("reference/golden/ui/settings").join(name);
    let Ok(text) = std::fs::read_to_string(&golden) else {
        skipped!("no golden {}", golden.display());
        return None;
    };
    let g: serde_json::Value = serde_json::from_str(&text).expect("golden json");
    let nodes = g["snapshots"][index]["nodes"].as_array().expect("nodes");
    Some(nodes.iter().map(|n| (n["path"].as_str().unwrap().to_string(), n["type"].as_str().unwrap().to_string(), n["text"].as_str().unwrap_or("").to_string())).collect())
}

fn rust_nodes(s: &SettingsSlice) -> Vec<Node> {
    s.snapshots[0]
        .lines
        .iter()
        .map(|l| {
            let n: serde_json::Value = serde_json::from_str(l).expect("dump line");
            (n["path"].as_str().unwrap().to_string(), n["type"].as_str().unwrap().to_string(), n["text"].as_str().unwrap_or("").to_string())
        })
        .collect()
}

/// The nodes only the oracle has, the nodes only this panel has, and the paths both have with a different type or text, restricted to
/// the paths under `prefix` (all with `""`).
type Diff = (Vec<(String, String)>, Vec<(String, String)>, Vec<String>);

fn differences(oracle: &[Node], rust: &[Node], prefix: &str) -> Diff {
    let under = |p: &str| prefix.is_empty() || p == prefix || p.starts_with(&format!("{prefix}."));
    let o: std::collections::HashMap<&str, &Node> = oracle.iter().filter(|n| under(&n.0)).map(|n| (n.0.as_str(), n)).collect();
    let r: std::collections::HashMap<&str, &Node> = rust.iter().filter(|n| under(&n.0)).map(|n| (n.0.as_str(), n)).collect();
    let mut only_oracle: Vec<(String, String)> = o.iter().filter(|(p, _)| !r.contains_key(*p)).map(|(p, n)| (p.to_string(), n.1.clone())).collect();
    let mut only_rust: Vec<(String, String)> = r.iter().filter(|(p, _)| !o.contains_key(*p)).map(|(p, n)| (p.to_string(), n.1.clone())).collect();
    let mut changed: Vec<String> = o.iter().filter(|(p, n)| r.get(*p).is_some_and(|m| m.1 != n.1 || m.2 != n.2)).map(|(p, _)| p.to_string()).collect();
    only_oracle.sort();
    only_rust.sort();
    changed.sort();
    (only_oracle, only_rust, changed)
}

/// What differs, and why (each is known, none is a rule of the panel):
/// - nothing is only in the oracle: the hint icon of "Hit animations" (`ArbitraryDrawableWrapper`) is drawn too.
/// - sections the oracle never scrolled to are frozen in their first frame (their animations never advance), so a `SettingsRevertToDefaultButton`
///   that should have faded in is not present there: its nodes are only here. A scripted dump of the section (below) has none of these.
fn assert_only_known(only_oracle: &[(String, String)], only_rust: &[(String, String)], reverts: &[String], what: &str) {
    assert!(only_oracle.is_empty(), "{what}: nodes only the oracle has: {only_oracle:?}");
    for (p, t) in only_rust {
        assert!(reverts.iter().any(|r| p == r || p.starts_with(&format!("{r}."))), "{what}: only this panel has {p} ({t})");
    }
}

/// PROVEN: every present node of the settled panel at 1920x1080 is one the oracle has (same path, type and text), apart from the known few.
#[test]
fn the_settled_panel_has_the_oracles_nodes() {
    let Some(oracle) = golden_nodes("settings-sections.json", 1) else { return };
    let Some(mut s) = slice(vec![3000.0], serde_json::Value::Null) else { return };
    s.run(3000.0);
    let rust = rust_nodes(&s);
    let (only_oracle, only_rust, changed) = differences(&oracle, &rust, "");
    let reverts: Vec<String> = rust.iter().filter(|n| n.1 == "SettingsRevertToDefaultButton").map(|n| n.0.clone()).collect();
    assert_only_known(&only_oracle, &only_rust, &reverts, "settled panel");
    assert!(changed.is_empty(), "type or text differs at {changed:?}");
    assert_eq!(oracle.len() - only_oracle.len(), rust.len() - only_rust.len(), "the nodes they share");
    assert!(oracle.len() > 2000, "the golden has the new sections");
}

/// The sidebar button of each section after the first: where it is clicked (design pixels at 1920x1080) and so which section is scrolled to.
/// The oracle freezes sections that are off screen, so each is compared in a run that scrolled to it (the click).
const SECTION_BUTTONS: [(usize, f64); 7] = [(2, 161.71875), (3, 226.40625), (4, 291.09375), (5, 349.3125), (6, 407.53125), (7, 472.21875), (8, 536.90625)];

/// PROVEN: after scrolling to it, a section's nodes are the oracle's (path, type and text), for every section after the first two.
#[test]
fn each_section_has_the_oracles_nodes_once_scrolled_to() {
    for (i, y) in SECTION_BUTTONS {
        let Some(oracle) = golden_nodes(&format!("settings-sections-{i}.json"), 1) else { return };
        let script = serde_json::json!({"events": [{"t": 100, "type": "move", "x": 119.5, "y": y}, {"t": 200, "type": "click", "button": "left"}]});
        let Some(mut s) = slice(vec![3000.0], script) else { return };
        s.run(3000.0);
        let rust = rust_nodes(&s);
        let prefix = format!("0.0.3.0.0.0.0.0.{i}");
        let (only_oracle, only_rust, changed) = differences(&oracle, &rust, &prefix);
        assert_only_known(&only_oracle, &only_rust, &[], &format!("section {i}"));
        assert!(changed.is_empty(), "section {i}: type or text differs at {changed:?}");
        assert!(rust.iter().filter(|n| n.0.starts_with(&prefix)).count() > 50, "section {i} has its items");
    }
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

/// With osu-rs's own items (as the app shows the panel) the Input section has lazer's Tablet subsection, in lazer's order, all disabled, and
/// building it changes no setting. The oracle compares above run without it (`app_extras: false`).
#[test]
fn the_tablet_subsection_is_shown_disabled_and_changes_nothing() {
    let assets = root().join(".assets/lazer");
    if !assets.join("Fonts.Torus.Torus-Regular.bin").exists() {
        skipped!(".assets/lazer has no fonts");
        return;
    }
    let script = serde_json::json!({"events": [{"t": 100, "type": "move", "x": 119.5, "y": 161.71875}, {"t": 200, "type": "click", "button": "left"}]});
    let cfg = SliceConfig { width: 1920, height: 1080, snapshot_times: vec![], assets, script };
    let mut s = SettingsSlice::with_app_extras(cfg, oracle_model(), true);
    s.run(3000.0);
    let nodes: Vec<serde_json::Value> = s.dump().iter().map(|l| serde_json::from_str(l).unwrap()).collect();
    let texts: Vec<&str> = nodes.iter().filter_map(|n| n["text"].as_str()).collect();
    let captions = [
        "Device: Tablet",
        "Reset to full area",
        "Conform to current game aspect ratio",
        "X Offset",
        "Y Offset",
        "Rotation",
        "0\u{ba}",
        "270\u{ba}",
        "Aspect Ratio",
        "Lock aspect ratio",
        "Width",
        "Height",
        "Tip pressure for click",
    ];
    // the captions are drawn a word at a time: compare the words
    let words: Vec<&str> = texts.iter().flat_map(|t| t.split_whitespace()).collect();
    let mut at = 0;
    for c in captions {
        let want: Vec<&str> = c.split(' ').collect();
        let i = words[at..].windows(want.len()).position(|w| w == want.as_slice()).unwrap_or_else(|| panic!("no {c:?} after position {at}"));
        at += i + want.len();
    }
    assert!(nodes.iter().any(|n| n["type"] == "TabletAreaSelection"));
    for k in ["tablet_offset_x", "tablet_offset_y", "tablet_rotation", "tablet_aspect_ratio", "tablet_width", "tablet_height", "tablet_pressure"] {
        assert!(s.panel.model.num(k).disabled.get(), "{k} is disabled");
    }
    assert!(s.panel.model.flag("tablet_aspect_lock").disabled.get());
    assert!(s.panel.model.take_changes().is_empty(), "building the panel changes nothing");
}
