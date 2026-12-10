//! The dialog overlay's mouse and key behaviour against lazer's source (STRONG: no oracle recording of these paths): click outside, the
//! dangerous button's hold when the pointer leaves and returns, keys on a dangerous dialog (the osu-rs difference below), the tick gate
//! and the display title.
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

/// The captured-release path (the bug this guards): the player presses the dangerous button, then lets
/// go — but the `MouseUp` never reaches this tree because an overlay above it (the notification panel)
/// captured it, or the window lost focus and the release happened elsewhere. The host aborts the hold
/// against the window's real button/focus state (`DialogOverlay::abort_current_danger_holds`, which is
/// what `osu-app`'s frames call): past the 500 ms the hold must not fire, coming back over the button
/// while still holding must not resume it, and a fresh press still confirms.
#[test]
fn a_release_captured_by_another_overlay_aborts_the_hold() {
    let Some(mut s) = slice(false) else { return };
    let mut t = 0.0;
    run_to(&mut s, &mut t, 1000.0);
    let on = button_centre(&s, 0);
    frame(&mut s, &mut t, vec![Input::MouseMove(on)]);
    frame(&mut s, &mut t, vec![Input::MouseButton(MouseButton::Left, true)]);
    let down = t;
    run_to(&mut s, &mut t, down + 200.0);
    assert!(s.overlay.danger_hold_active(), "the hold is running");
    // the release is captured outside this tree: the host aborts it (as its frame does on the window's
    // real state) instead of delivering a MouseUp here
    s.overlay.abort_current_danger_holds(t);
    assert!(!s.overlay.danger_hold_active(), "the captured release aborts the hold");
    run_to(&mut s, &mut t, down + 1500.0);
    assert!(answers(&s).is_empty(), "a hold whose release was captured must not confirm after the player let go");
    // back over the button, button still (physically) down: the abort forgot the press, so no resume
    frame(&mut s, &mut t, vec![Input::MouseMove(on)]);
    let hover_end = t + 700.0;
    run_to(&mut s, &mut t, hover_end);
    assert!(answers(&s).is_empty(), "hover after an abort must not resume the hold");
    // a fresh press holds and confirms as before
    frame(&mut s, &mut t, vec![Input::MouseButton(MouseButton::Left, false)]);
    frame(&mut s, &mut t, vec![Input::MouseButton(MouseButton::Left, true)]);
    let down2 = t;
    run_to(&mut s, &mut t, down2 + 700.0);
    assert_eq!(answers(&s), vec![Answer::Confirmed], "a fresh press still confirms");
}

/// Hiding the dialog mid-hold (Escape, a click outside, the panel closing) aborts the hold: it must not
/// complete behind the pop-out and fire the destructive action.
#[test]
fn hiding_the_dialog_mid_hold_never_confirms() {
    let Some(mut s) = slice(false) else { return };
    let mut t = 0.0;
    run_to(&mut s, &mut t, 1000.0);
    let on = button_centre(&s, 0);
    frame(&mut s, &mut t, vec![Input::MouseMove(on)]);
    frame(&mut s, &mut t, vec![Input::MouseButton(MouseButton::Left, true)]);
    let down = t;
    run_to(&mut s, &mut t, down + 200.0);
    assert!(s.overlay.danger_hold_active(), "the hold is running");
    frame(&mut s, &mut t, vec![Input::Key(Key::ESCAPE, true), Input::Key(Key::ESCAPE, false)]);
    assert!(!s.overlay.is_visible(), "Escape hides the overlay");
    run_to(&mut s, &mut t, down + 1500.0);
    assert!(answers(&s).is_empty(), "a hold hidden mid-way must not confirm");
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

/// osu-rs difference (user decision 2026-12-09): lazer's `DialogOverlay.OnPressed` (Select) and `PopupDialog.OnKeyDown` (1-9)
/// `TriggerClick` a dangerous first button, running its action at once; here keys never press a dangerous button. Enter, Space and `1`
/// on a delete dialog are handled but do nothing (the dialog stays open, no action, no tick or `dialog-dangerous-select`, no pop-out);
/// Escape still cancels (it hides the overlay, which presses the last, cancel, button: no confirm recorded for this dialog).
#[test]
fn keys_on_a_dangerous_dialog_do_nothing_and_leave_it_open() {
    let Some(mut s) = slice(false) else { return };
    let mut t = 0.0;
    run_to(&mut s, &mut t, 1000.0);
    for key in [Key::ENTER, Key::SPACE, Key::parse("Number1")] {
        frame(&mut s, &mut t, vec![Input::Key(key, true), Input::Key(key, false)]);
        assert!(answers(&s).is_empty(), "{key:?} must not run the dangerous action: {:?}", answers(&s));
        assert!(s.overlay.is_visible(), "{key:?} leaves the overlay open");
        assert!(s.overlay.current_dialog().is_some_and(|d| d.is_visible()), "{key:?} leaves the dialog open");
    }
    let later = t + 500.0;
    run_to(&mut s, &mut t, later);
    assert!(answers(&s).is_empty());
    assert!(s.overlay.current_dialog().is_some_and(|d| d.is_visible()));
    let names: Vec<&str> = s.samples.iter().map(|x| x.1.as_str()).collect();
    assert!(!names.contains(&"UI/dialog-dangerous-select") && !names.contains(&"UI/dialog-dangerous-tick"), "{names:?}");
    assert!(!names.contains(&"UI/dialog-pop-out"), "{names:?}");
    frame(&mut s, &mut t, vec![Input::Key(Key::ESCAPE, true), Input::Key(Key::ESCAPE, false)]);
    assert!(answers(&s).is_empty(), "Escape cancels, it must not delete");
    assert!(!s.overlay.is_visible(), "Escape still cancels (hides the overlay)");
}

/// Enter on a dialog with an Ok button still clicks it (lazer: DialogOverlay.OnPressed): the difference above applies only to dangerous
/// buttons.
#[test]
fn enter_on_an_ok_dialog_still_clicks_ok() {
    let Some(mut s) = slice(true) else { return };
    let mut t = 0.0;
    run_to(&mut s, &mut t, 1000.0);
    frame(&mut s, &mut t, vec![Input::Key(Key::ENTER, true), Input::Key(Key::ENTER, false)]);
    assert_eq!(answers(&s), vec![Answer::Confirmed], "Enter still clicks the Ok button");
    run_to(&mut s, &mut t, 2000.0);
    assert_eq!(answers(&s).len(), 1);
    assert!(s.overlay.current_dialog().is_none());
}

/// Only the mouse hold deletes (osu-rs difference, user decision 2026-12-09): holding the dangerous button still runs its action after
/// the 500 ms hold, with the dangerous tick and select samples.
#[test]
fn a_mouse_hold_on_the_dangerous_button_still_runs_it() {
    let Some(mut s) = slice(false) else { return };
    let mut t = 0.0;
    run_to(&mut s, &mut t, 1000.0);
    let on = button_centre(&s, 0);
    frame(&mut s, &mut t, vec![Input::MouseMove(on)]);
    frame(&mut s, &mut t, vec![Input::MouseButton(MouseButton::Left, true)]);
    let down = t;
    run_to(&mut s, &mut t, down + 700.0);
    assert_eq!(answers(&s), vec![Answer::Confirmed], "the mouse hold still runs the dangerous action");
    let names: Vec<&str> = s.samples.iter().map(|x| x.1.as_str()).collect();
    assert!(names.contains(&"UI/dialog-dangerous-tick") && names.contains(&"UI/dialog-dangerous-select"), "{names:?}");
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
