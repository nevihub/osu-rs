//! The mod select's column hotkeys (`ModColumn.OnKeyDown` with `SequentialModHotkeyHandler` / `ClassicModHotkeyHandler`): a key press
//! toggles or cycles the right mod in the overlay model. The key -> mod tables are checked against the lazer source in
//! `osu-lazer`'s `mod_select::overlay::hotkey_tests`.

use crate::common::root;
use osu_lazer::mod_select::overlay::{set_global_text_search_starts_active, ModSelectHotkeyStyle};
use osu_lazer::mod_select::slice::{ModSelectSlice, SliceConfig, ORACLE_MAP};

/// Runs `keys` (`"Q"`, `"+LShift"`, `"-LShift"`) one after the other, 100 ms apart, and returns the selection after each key.
fn press(style: ModSelectHotkeyStyle, keys: &[&str]) -> Option<Vec<String>> {
    let assets = root().join(".assets/lazer");
    if !assets.join("Fonts.Torus.Torus-Regular.bin").exists() {
        skipped!(".assets/lazer has no fonts");
        return None;
    }
    // letters go to the hotkeys, not to the search box (`ModSelectTextSearchStartsActive` off)
    set_global_text_search_starts_active(false);
    let events: Vec<serde_json::Value> = keys
        .iter()
        .enumerate()
        .map(|(i, k)| {
            let (kind, name) = match k.as_bytes()[0] {
                b'+' => ("key_down", &k[1..]),
                b'-' => ("key_up", &k[1..]),
                _ => ("key", *k),
            };
            serde_json::json!({"t": 2000.0 + 100.0 * i as f64, "type": kind, "key": name})
        })
        .collect();
    let script = serde_json::json!({ "events": events });
    let mut s = ModSelectSlice::new_shipped(SliceConfig { width: 1920, height: 1080, snapshot_times: vec![0.0], assets, script, map: ORACLE_MAP });
    s.overlay.set_hotkey_style(style);
    s.run(2000.0 + 100.0 * keys.len() as f64 + 100.0);
    set_global_text_search_starts_active(true);
    // the selection after each key: the last logged change at or before it
    let out = (0..keys.len())
        .map(|i| {
            let t = 2000.0 + 100.0 * i as f64 + 50.0;
            s.selected_log.iter().rfind(|(lt, _)| *lt <= t).map(|(_, d)| d.clone()).unwrap_or_default()
        })
        .collect();
    Some(out)
}

#[test]
fn sequential_keys_toggle_the_nth_mod_of_their_column() {
    use ModSelectHotkeyStyle::Sequential;
    // Q is the first difficulty reduction (Easy), W the second (No Fail), A the first increase (Hard Rock), Z the first automation column entry
    let Some(got) = press(Sequential, &["Q", "W", "A", "Z", "Q"]) else { return };
    // Easy and Hard Rock exclude each other: A replaces EZ
    assert_eq!(got[0], "EZ");
    assert_eq!(got[1], "EZ,NF");
    assert!(got[2].contains("HR") && !got[2].contains("EZ"), "{got:?}");
    let first_automation = osu_lazer::mod_select::model::ModDef::of_type(osu_lazer::mod_select::model::ModType::Automation).next().unwrap().acronym;
    assert!(got[3].contains(first_automation), "{got:?}");
    // Q again selects Easy, which takes Hard Rock out (incompatible); the other picks stay
    assert!(got[4].contains("EZ") && !got[4].contains("HR") && got[4].contains(first_automation), "{got:?}");
    // a second Q toggles it off
    let Some(got) = press(Sequential, &["Q", "Q"]) else { return };
    assert_eq!(got, ["EZ", ""]);
}

#[test]
fn classic_keys_are_stables_letters_and_cycle_incompatible_mods() {
    use ModSelectHotkeyStyle::Classic;
    // D: Double Time, again: Nightcore, again: neither. Shift+D from nothing goes to the last one (Nightcore).
    let Some(got) = press(Classic, &["D", "D", "D", "+LShift", "D", "-LShift"]) else { return };
    assert_eq!(got[0], "DT");
    assert_eq!(got[1], "NC");
    assert_eq!(got[2], "");
    assert_eq!(got[4], "NC");
    // Q (first reduction under Sequential) is Easy in both; W is No Fail (second under Sequential too); E is Half Time then Daycore
    let Some(got) = press(Classic, &["E", "E", "S", "S", "Z"]) else { return };
    assert_eq!(got[0], "HT");
    assert_eq!(got[1], "DC");
    assert_eq!(got[2], "DC,SD");
    assert_eq!(got[3], "DC,PF");
    assert!(got[4].contains("RX"), "{got:?}");
}

#[test]
fn control_and_alt_block_the_hotkeys() {
    use ModSelectHotkeyStyle::Sequential;
    let Some(got) = press(Sequential, &["+LControl", "Q", "-LControl", "+LAlt", "Q", "-LAlt"]) else { return };
    assert!(got.iter().all(|g| g.is_empty()), "{got:?}");
}
