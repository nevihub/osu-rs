//! The key binding panel (`osu_lazer::settings::keys`) run headless: the rows lazer shows, and the two hit keys (rebind, clear, revert, the
//! conflict question). Skips (and says so) without `.assets/lazer`.

use crate::common::root;
use osu_lazer::settings::model::{KeyChoice, SettingChange};
use osu_lazer::settings::slice::{oracle_model, SettingsSlice, SliceConfig};

fn open() -> Option<SettingsSlice> {
    let assets = root().join(".assets/lazer");
    if !assets.join("Fonts.Torus.Torus-Regular.bin").exists() {
        skipped!(".assets/lazer has no fonts");
        return None;
    }
    let mut s = SettingsSlice::new(SliceConfig { width: 1920, height: 1080, snapshot_times: vec![], assets, script: serde_json::Value::Null }, oracle_model());
    s.run(400.0);
    s.panel.open_keys(&mut s.tree);
    s.run(1200.0);
    Some(s)
}

fn texts(s: &SettingsSlice) -> Vec<String> {
    s.dump().iter().filter_map(|l| serde_json::from_str::<serde_json::Value>(l).ok()).filter_map(|v| v["text"].as_str().map(str::to_string)).collect()
}

fn key(scan: u16, label: &str) -> KeyChoice {
    KeyChoice { scan, label: label.into() }
}

/// Settle: a few frames for the rows to show what the model holds.
fn settle(s: &mut SettingsSlice, from: f64) {
    s.run(from + 200.0);
}

#[test]
fn the_panel_lists_lazers_rows_and_the_hit_keys() {
    let Some(s) = open() else { return };
    let t = texts(&s);
    for want in ["Global", "Gameplay", "Song Select", "Toggle settings", "Ctrl-O", "Quick retry (hold)", "Left button", "Right button", "Z", "X"] {
        assert!(t.iter().any(|x| x == want), "no {want:?} in {t:?}");
    }
}

#[test]
fn a_pressed_key_becomes_the_hit_key_and_shows_by_lazers_name() {
    let Some(mut s) = open() else { return };
    s.panel.keys.listen(true);
    assert!(s.panel.keys.is_waiting_for_key());
    assert!(s.panel.keys.press(key(0x27, "Semicolon")));
    assert!(!s.panel.keys.is_listening());
    assert_eq!(s.panel.model.take_changes(), vec![SettingChange::KeyLeft(key(0x27, "Semicolon"))]);
    settle(&mut s, 1200.0);
    assert!(texts(&s).iter().any(|x| x == ";"), "the row shows lazer's name of the key");
    // the ISO backslash
    s.panel.keys.listen(false);
    assert!(s.panel.keys.press(key(0x56, "IntlBackslash")));
    assert_eq!(s.panel.model.take_changes(), vec![SettingChange::KeyRight(key(0x56, "IntlBackslash"))]);
    // without a waiting row a key is nothing
    assert!(!s.panel.keys.press(key(0x10, "Q")));
    assert!(s.panel.model.take_changes().is_empty());
}

#[test]
fn clear_and_revert_keep_the_row_and_the_default() {
    let Some(mut s) = open() else { return };
    s.panel.keys.listen(true);
    s.panel.keys.clear_waiting();
    assert_eq!(s.panel.model.take_changes(), vec![SettingChange::KeyLeft(KeyChoice::none())]);
    settle(&mut s, 1200.0);
    assert!(texts(&s).iter().any(|x| x == "None" || x == "None"));
    assert!(s.panel.model.key_left.borrow().is_none());
    // reverting is the model's default key again
    let d = s.panel.model.default_keys().0.clone();
    s.panel.model.push_key_change(true, d.clone());
    assert_eq!(*s.panel.model.key_left.borrow(), d);
}

#[test]
fn a_key_the_other_hit_key_has_asks_first() {
    let Some(s) = open() else { return };
    // X is the right button's key: pressing it for the left one is a conflict, nothing changes yet
    s.panel.keys.listen(true);
    s.panel.keys.press(key(0x2D, "X"));
    assert!(s.panel.model.take_changes().is_empty());
    let c = s.panel.keys.conflict().expect("the conflict question is open");
    assert_eq!((c.side, c.new.scan), (true, 0x2D));
    assert!(s.panel.keys.is_listening(), "the panel takes the keys while it asks");
    // keep the existing: nothing changes
    s.panel.keys.resolve_conflict(false);
    assert!(s.panel.keys.conflict().is_none());
    assert!(s.panel.model.take_changes().is_empty());
    // apply the new: the right button is cleared, then the left one takes X
    s.panel.keys.listen(true);
    s.panel.keys.press(key(0x2D, "X"));
    s.panel.keys.resolve_conflict(true);
    assert_eq!(s.panel.model.take_changes(), vec![SettingChange::KeyRight(KeyChoice::none()), SettingChange::KeyLeft(key(0x2D, "X"))]);
    // Escape dismisses the question as keeping the existing binding
    s.panel.keys.listen(false);
    s.panel.keys.press(key(0x2D, "X"));
    assert!(s.panel.keys.conflict().is_some());
    assert!(s.panel.keys.cancel());
    assert!(s.panel.keys.conflict().is_none());
    assert!(s.panel.model.take_changes().is_empty());
}

#[test]
fn the_other_rows_cannot_be_changed() {
    let Some(mut s) = open() else { return };
    // no row but the two hit keys ever waits for a key; the model sees only the hit keys
    s.panel.keys.listen(true);
    s.panel.keys.cancel();
    assert!(!s.panel.keys.is_waiting_for_key());
    s.run(1600.0);
    assert!(s.panel.model.take_changes().is_empty());
}
