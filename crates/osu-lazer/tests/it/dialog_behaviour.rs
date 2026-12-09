//! The dialog overlay's mouse and key behaviour against lazer's source (STRONG: no oracle recording of these paths): click outside, the
//! dangerous button's hold when the pointer leaves and returns, Enter on a dangerous dialog, the tick gate and the display title.
//! Skips (and says so) without `.assets/lazer`.

use crate::common::root;
use osu_lazer::dialog_slice::{Answer, DialogSlice, SliceConfig};
use osu_ui::{v2, Input, Key, MouseButton, Vec2};

fn slice(push_exit: bool) -> Option<DialogSlice> {
    let assets = root().join(".assets/lazer");
    if !assets.join("Fonts.Torus.Torus-Regular.bin").exists() {
        skipped!(".assets/lazer has no fonts");
        return None;
    }
    let mut s = DialogSlice::new(SliceConfig { width: 1920, height: 1080, snapshot_times: vec![], assets, script: serde_json::json!({ "events": [] }), push_at: None });
    s.step(0.0, None);
    if push_exit {
        s.push_confirm_exit(None);
    } else {
        s.push_local_score_delete();
    }
    Some(s)
}

fn run_to(s: &mut DialogSlice, t: &mut f64, end: f64) {
    while *t < end {
        *t += 16.0;
        s.step(*t, None);
    }
}

/// One frame with the given inputs.
fn frame(s: &mut DialogSlice, t: &mut f64, inputs: Vec<Input>) {
    s.extra_inputs.extend(inputs);
    *t += 16.0;
    s.step(*t, None);
}

fn button_centre(s: &DialogSlice, index: usize) -> Vec2 {
    let b = s.overlay.current_dialog().unwrap().buttons()[index].node();
    let size = s.tree.node(b).size;
    s.tree.to_screen_space(b, v2(size.x / 2.0, size.y / 2.0))
}

fn answers(s: &DialogSlice) -> Vec<Answer> {
    s.answers.borrow().iter().map(|a| a.1).collect()
}

/// lazer: DialogOverlay.cs DialogOverlay.OnMouseDown / OnMouseUp: a press and a release outside the dialog hide the overlay, which presses
/// the dialog's last button (PopupDialog.PopOut).
#[test]
fn a_click_outside_the_dialog_presses_the_last_button() {
    let Some(mut s) = slice(true) else { return };
    let mut t = 0.0;
    run_to(&mut s, &mut t, 1000.0);
    frame(&mut s, &mut t, vec![Input::MouseMove(v2(20.0, 20.0))]);
    frame(&mut s, &mut t, vec![Input::MouseButton(MouseButton::Left, true)]);
    assert!(answers(&s).is_empty(), "nothing happens on the press");
    frame(&mut s, &mut t, vec![Input::MouseButton(MouseButton::Left, false)]);
    assert_eq!(answers(&s), vec![Answer::Cancelled], "the last button (cancel) is pressed once");
}

/// A press inside the dialog and a release outside it does not dismiss (`closeOnMouseUp` is set on press only outside).
#[test]
fn a_press_inside_and_release_outside_keeps_the_dialog() {
    let Some(mut s) = slice(true) else { return };
    let mut t = 0.0;
    run_to(&mut s, &mut t, 1000.0);
    let inside = button_centre(&s, 0);
    frame(&mut s, &mut t, vec![Input::MouseMove(inside)]);
    frame(&mut s, &mut t, vec![Input::MouseButton(MouseButton::Left, true)]);
    frame(&mut s, &mut t, vec![Input::MouseMove(v2(20.0, 20.0))]);
    frame(&mut s, &mut t, vec![Input::MouseButton(MouseButton::Left, false)]);
    assert!(answers(&s).is_empty(), "{:?}", answers(&s));
}

/// lazer: PopupDialogDangerousButton.cs OnHoverLost / OnHover: a held press that leaves the button aborts, and coming back while still held
/// begins again from where the progress is.
#[test]
fn dragging_off_the_dangerous_button_aborts_and_coming_back_resumes() {
    let Some(mut s) = slice(false) else { return };
    let mut t = 0.0;
    run_to(&mut s, &mut t, 1000.0);
    let on = button_centre(&s, 0);
    frame(&mut s, &mut t, vec![Input::MouseMove(on)]);
    frame(&mut s, &mut t, vec![Input::MouseButton(MouseButton::Left, true)]);
    let down = t;
    run_to(&mut s, &mut t, down + 200.0);
    frame(&mut s, &mut t, vec![Input::MouseMove(v2(20.0, 20.0))]);
    run_to(&mut s, &mut t, down + 1500.0);
    assert!(answers(&s).is_empty(), "a hold that left the button must not confirm");
    frame(&mut s, &mut t, vec![Input::MouseMove(on)]);
    let back = t;
    run_to(&mut s, &mut t, back + 300.0);
    assert!(answers(&s).is_empty());
    run_to(&mut s, &mut t, back + 700.0);
    assert_eq!(answers(&s), vec![Answer::Confirmed]);
    let at = s.answers.borrow()[0].0;
    assert!((at - back - 500.0).abs() < 40.0, "confirmed {} ms after coming back", at - back);
}

/// A hover without a press (mouseDown false) begins nothing.
#[test]
fn hovering_the_dangerous_button_without_a_press_does_nothing() {
    let Some(mut s) = slice(false) else { return };
    let mut t = 0.0;
    run_to(&mut s, &mut t, 1000.0);
    let on = button_centre(&s, 0);
    frame(&mut s, &mut t, vec![Input::MouseMove(on)]);
    run_to(&mut s, &mut t, 2500.0);
    assert!(answers(&s).is_empty());
}

/// lazer: Drawable.TriggerClick -> DialogButton.OnClick -> `Action` (the hold container is a separate child): Enter on a dialog whose first
/// button is dangerous runs the action at once, with no hold, tick or `dialog-dangerous-select`; the hiding overlay plays its pop-out.
#[test]
fn enter_on_a_dangerous_dialog_runs_the_action_without_a_hold() {
    let Some(mut s) = slice(false) else { return };
    let mut t = 0.0;
    run_to(&mut s, &mut t, 1000.0);
    frame(&mut s, &mut t, vec![Input::Key(Key::ENTER, true)]);
    assert_eq!(answers(&s), vec![Answer::Confirmed], "Enter runs the dangerous action");
    let names: Vec<&str> = s.samples.iter().map(|x| x.1.as_str()).collect();
    assert!(!names.contains(&"UI/dialog-dangerous-select") && !names.contains(&"UI/dialog-dangerous-tick"), "{names:?}");
    assert!(names.contains(&"UI/dialog-pop-out"), "{names:?}");
    run_to(&mut s, &mut t, 2000.0);
    assert_eq!(answers(&s).len(), 1);
}

/// lazer: PopupDialogDangerousButton.DangerousConfirmContainer.progressChanged: a tick on every rise of the progress at least 40 ms after the
/// last tick, not only when the rounded tenth rises.
#[test]
fn the_dangerous_tick_follows_forty_ms_not_tenths() {
    let Some(mut s) = slice(false) else { return };
    let mut t = 0.0;
    run_to(&mut s, &mut t, 1000.0);
    let on = button_centre(&s, 0);
    frame(&mut s, &mut t, vec![Input::MouseMove(on)]);
    frame(&mut s, &mut t, vec![Input::MouseButton(MouseButton::Left, true)]);
    let down = t;
    run_to(&mut s, &mut t, down + 700.0);
    let ticks: Vec<f64> = s.samples.iter().filter(|x| x.1 == "UI/dialog-dangerous-tick").map(|x| x.0).collect();
    assert!(ticks.windows(2).all(|w| w[1] - w[0] >= 40.0), "{ticks:?}");
    // 500 ms of rising progress at 16 ms frames: a tick every third frame (48 ms), about ten; the tenths rule skipped the slow end of `Out`
    assert!(ticks.len() >= 10, "{ticks:?}");
}

#[test]
fn beatmap_display_title_has_the_author() {
    use osu_lazer::dialog::beatmap_display_title;
    assert_eq!(beatmap_display_title("Artist", "Song", "mapper", "Insane"), "Artist - Song (mapper) [Insane]");
    assert_eq!(beatmap_display_title("", "Song", "", ""), "unknown artist - Song");
}
