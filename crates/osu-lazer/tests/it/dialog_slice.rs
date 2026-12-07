//! The dialog overlay (`osu_lazer::dialog`) run headless: what the keys and clicks do, and the overlay's own state. The tree compare with the
//! oracle's `dialog` target is `examples/dialog_check.rs` + `tools/ui-compare/ui_compare.py tree`. Skips (and says so) without `.assets/lazer`.

use osu_lazer::dialog_slice::{Answer, DialogSlice, SliceConfig};
use crate::common::{root};

fn slice(script: serde_json::Value) -> Option<DialogSlice> {
    let assets = root().join(".assets/lazer");
    if !assets.join("Fonts.Torus.Torus-Regular.bin").exists() {
        skipped!(".assets/lazer has no fonts");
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

fn press_at_button(s: &mut DialogSlice, t: f64, down: bool) {
    use osu_ui::{Input, MouseButton};
    let b = s.overlay.current_dialog().unwrap().buttons()[0].node();
    let size = s.tree.node(b).size;
    let p = s.tree.to_screen_space(b, osu_ui::v2(size.x / 2.0, size.y / 2.0));
    s.extra_inputs.push(Input::MouseMove(p));
    s.extra_inputs.push(Input::MouseButton(MouseButton::Left, down));
    s.step(t, None);
}

fn run_to(s: &mut DialogSlice, t: &mut f64, end: f64) {
    while *t < end {
        *t += 16.0;
        s.step(*t, None);
    }
}

#[test]
fn the_dangerous_button_confirms_only_after_a_half_second_hold() {
    let assets = root().join(".assets/lazer");
    if !assets.join("Fonts.Torus.Torus-Regular.bin").exists() {
        skipped!(".assets/lazer has no fonts");
        return;
    }
    let mut s = DialogSlice::new(SliceConfig { width: 1920, height: 1080, snapshot_times: vec![], assets, script: serde_json::json!({ "events": [] }), push_at: None });
    s.step(0.0, None);
    s.push_local_score_delete();
    let mut t = 0.0;
    run_to(&mut s, &mut t, 1000.0);
    // a 300 ms press is aborted: nothing is deleted
    press_at_button(&mut s, t, true);
    let down = t;
    run_to(&mut s, &mut t, down + 300.0);
    press_at_button(&mut s, t, false);
    run_to(&mut s, &mut t, down + 1500.0);
    assert!(s.answers.borrow().is_empty(), "a 300 ms press must not delete");
    // a full hold deletes once, 500 ms after the press
    press_at_button(&mut s, t, true);
    let down = t;
    run_to(&mut s, &mut t, down + 700.0);
    let answers = s.answers.borrow().clone();
    assert_eq!(answers.len(), 1, "a held press deletes once: {answers:?}");
    assert!((answers[0].0 - down - 500.0).abs() < 20.0, "confirmed {} ms after the press", answers[0].0 - down);
    let names: Vec<&str> = s.samples.iter().map(|x| x.1.as_str()).collect();
    assert!(names.contains(&"UI/dialog-dangerous-tick") && names.contains(&"UI/dialog-dangerous-select"), "{names:?}");
}
