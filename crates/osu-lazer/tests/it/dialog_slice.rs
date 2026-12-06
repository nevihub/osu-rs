//! The dialog overlay (`osu_lazer::dialog`) run headless: what the keys and clicks do, and the overlay's own state. The tree compare with the
//! oracle's `dialog` target is `examples/dialog_check.rs` + `tools/ui-compare/ui_compare.py tree`. Skips (and says so) without `.assets/lazer`.

use osu_lazer::dialog_slice::{Answer, DialogSlice, SliceConfig};
use std::path::PathBuf;

fn root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn slice(script: serde_json::Value) -> Option<DialogSlice> {
    let assets = root().join(".assets/lazer");
    if !assets.join("Fonts.Torus.Torus-Regular.bin").exists() {
        eprintln!("SKIPPED: .assets/lazer has no fonts");
        return None;
    }
    Some(DialogSlice::new(SliceConfig { width: 1920, height: 1080, snapshot_times: vec![], assets, script, push_at: Some(0.0) }))
}

fn key(t: u32, key: &str) -> serde_json::Value {
    serde_json::json!({ "t": t, "type": "key", "key": key })
}

#[test]
fn enter_confirms_with_the_ok_button() {
    let Some(mut s) = slice(serde_json::json!({ "events": [key(1000, "Enter")] })) else { return };
    s.run(3000.0, None);
    assert_eq!(s.answers.borrow().iter().map(|a| a.1).collect::<Vec<_>>(), vec![Answer::Confirmed]);
    assert!(!s.overlay.is_visible());
    assert!(s.overlay.current_dialog().is_none());
}

#[test]
fn escape_presses_the_last_button() {
    let Some(mut s) = slice(serde_json::json!({ "events": [key(1000, "Escape")] })) else { return };
    s.run(3000.0, None);
    assert_eq!(s.answers.borrow().iter().map(|a| a.1).collect::<Vec<_>>(), vec![Answer::Cancelled]);
    assert!(!s.overlay.is_visible());
    // pop in, then pop out
    let names: Vec<&str> = s.samples.iter().map(|x| x.1.as_str()).collect();
    assert!(names.starts_with(&["UI/dialog-pop-in"]) && names.contains(&"UI/dialog-pop-out"), "{names:?}");
}

#[test]
fn number_keys_press_the_button_at_the_index() {
    let Some(mut s) = slice(serde_json::json!({ "events": [key(1000, "Number2")] })) else { return };
    s.run(2000.0, None);
    assert_eq!(s.answers.borrow().iter().map(|a| a.1).collect::<Vec<_>>(), vec![Answer::Cancelled]);
    let Some(mut s) = slice(serde_json::json!({ "events": [key(1000, "Number1")] })) else { return };
    s.run(2000.0, None);
    assert_eq!(s.answers.borrow().iter().map(|a| a.1).collect::<Vec<_>>(), vec![Answer::Confirmed]);
}

#[test]
fn other_keys_are_blocked_and_answer_nothing() {
    let Some(mut s) = slice(serde_json::json!({ "events": [key(1000, "P"), key(1100, "Up")] })) else { return };
    s.run(2000.0, None);
    assert!(s.answers.borrow().is_empty());
    assert!(s.overlay.is_visible());
}

#[test]
fn the_dismissed_dialog_leaves_the_tree() {
    let Some(mut s) = slice(serde_json::json!({ "events": [key(1000, "Enter")] })) else { return };
    let mut counts = Vec::new();
    for i in 0..=1000 {
        let t = f64::from(i) * 4.0;
        s.step(t, None);
        if [996, 1500, 3000, 4000].contains(&(i * 4)) {
            counts.push(s.tree.node_count());
        }
    }
    // the dialog expires `EXIT_DURATION` after it hid, and the tree stays the same afterwards
    assert!(counts[2] < counts[0], "{counts:?}");
    assert_eq!(counts[2], counts[3], "{counts:?}");
}
