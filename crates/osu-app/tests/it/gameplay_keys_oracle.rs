//! Gameplay keys (the two hit keys) against lazer's own defaults: oracle `settings-b`
//! (`reference/golden/settings-b/settings-b.json`, two fresh runs byte-identical and equal to the golden; the osu! section is
//! `OsuRuleset.GetDefaultKeyBindings(0)`): LeftButton is Z and M1, RightButton X and M2, Smoke C. What the actions judge is proven
//! by the judge goldens; here the keyboard defaults are compared with the app's own defaults (the settings file defaults and the
//! lazer-keys table), and a rebinding is shown to take effect through the live path every key press reads
//! (`settings::update_live` -> the lock-free scans -> `button_of_key`, which `App` turns into the left/right hit button), including the
//! one-shot "hit keys rebound" report the play uses to let go of a button held on the old key. The live settings are restored.

use crate::common::root;
use osu_app::keys::{key_of_name, lazer};
use osu_app::settings::{button_of_key, scan_of_key, take_hit_keys_rebound, update_live, KeyBinding, Settings};
use osu_lazer::settings::keys::readable_key;
use std::collections::HashMap;
use winit::keyboard::KeyCode;

fn golden_rows() -> Option<HashMap<String, Vec<String>>> {
    let path = root().join("reference/golden/settings-b/settings-b.json");
    let Ok(text) = std::fs::read_to_string(&path) else {
        skipped!("no golden {}", path.display());
        return None;
    };
    let g: serde_json::Value = serde_json::from_str(&text).expect("golden json");
    let mut rows = HashMap::new();
    for r in g["key_bindings"].as_array().expect("key_bindings") {
        if matches!(r["action"].as_str(), Some("LeftButton" | "RightButton" | "Smoke")) {
            rows.insert(
                r["action"].as_str().expect("action").to_string(),
                r["bindings"].as_array().expect("bindings").iter().map(|b| b.as_str().expect("binding").to_string()).collect(),
            );
        }
    }
    assert_eq!(rows.len(), 3, "the golden holds the osu! section's three actions");
    Some(rows)
}

/// The binding of a golden readable name ("Z") as our settings store it: the stable name's key, its scan code and its label.
fn binding_of(golden_name: &str) -> (KeyCode, KeyBinding) {
    let code = key_of_name(golden_name).unwrap_or_else(|| panic!("{golden_name} is a key name we know"));
    let scan = scan_of_key(code).expect("a plain key has a scan code");
    (code, KeyBinding { scan, label: golden_name.to_string() })
}

#[test]
fn hit_key_defaults_match_lazers_bindings() {
    let Some(rows) = golden_rows() else { return };
    let d = Settings::default();
    for (action, ours, lazer_key) in [
        ("LeftButton", &d.key_left, lazer().osu_left),
        ("RightButton", &d.key_right, lazer().osu_right),
    ] {
        let bindings = &rows[action];
        let (code, want) = binding_of(&bindings[0]);
        assert_eq!(ours.scan, want.scan, "{action}: our default scan is lazer's {} key", bindings[0]);
        assert_eq!(readable_key(&ours.label), bindings[0], "{action}: our default key reads as lazer's");
        assert_eq!(lazer_key, code, "{action}: the lazer-keys table holds the same key");
    }
    // The second bindings are the mouse buttons (M1/M2); Smoke's C is the read-only row the settings panel shows.
    assert_eq!(rows["LeftButton"][1], "M1", "LeftButton's mouse binding");
    assert_eq!(rows["RightButton"][1], "M2", "RightButton's mouse binding");
    assert_eq!(rows["Smoke"], vec!["C".to_string()], "Smoke's default binding");
}

#[test]
fn a_rebound_hit_key_takes_effect_and_is_reported_once() {
    if golden_rows().is_none() {
        return;
    }
    let saved = osu_app::settings::current();
    let set = |left: KeyCode, right: KeyCode| {
        let (lc, rc) = (scan_of_key(left).expect("left scan"), scan_of_key(right).expect("right scan"));
        update_live(|s| {
            s.key_left = KeyBinding { scan: lc, label: format!("{left:?}").trim_start_matches("Key").to_string() };
            s.key_right = KeyBinding { scan: rc, label: format!("{right:?}").trim_start_matches("Key").to_string() };
        });
    };
    // Start from the defaults (whatever the live file holds), forget any earlier report, then rebind.
    set(KeyCode::KeyZ, KeyCode::KeyX);
    let _ = take_hit_keys_rebound();
    set(KeyCode::KeyV, KeyCode::KeyC);
    let scans = (osu_app::settings::scan_left(), osu_app::settings::scan_right());
    let mapped = (button_of_key(KeyCode::KeyV), button_of_key(KeyCode::KeyC), button_of_key(KeyCode::KeyZ), button_of_key(KeyCode::KeyX));
    let reported = (take_hit_keys_rebound(), take_hit_keys_rebound());
    update_live(|s| *s = saved);
    let _ = take_hit_keys_rebound();

    let want_scans = (scan_of_key(KeyCode::KeyV).expect("V"), scan_of_key(KeyCode::KeyC).expect("C"));
    assert_eq!(scans, want_scans, "the live scans are the rebound keys");
    assert_eq!(mapped, (Some(false), Some(true), None, None), "V is the left hit button, C the right, Z/X no longer hit");
    assert_eq!(reported, (true, false), "the rebound is reported exactly once");
}
