//! The notification panel in the game (`updater::panel_input`): lazer's `NotificationOverlay` is an `OsuFocusedOverlayContainer`, so Ctrl+N
//! toggles it, Back closes it, a press outside it closes it on release, and while it shows the mouse wheel and presses never reach the
//! screen below.

use osu_app::updater::{self, PanelEvent};
use osu_render::Scene;
use std::time::Duration;

const WINDOW: (u32, u32) = (1920, 1080);

/// The panel is shown at the right edge of the window once its slide (600 ms) is done.
const INSIDE: [f32; 2] = [WINDOW.0 as f32 - 100.0, 500.0];
const OUTSIDE: [f32; 2] = [200.0, 500.0];

fn assets() -> bool {
    osu_app::skin::asset_dir().is_some()
}

fn settle() {
    // the slide, then a frame that moves the forwarded notifications into the panel and one that lays them out
    std::thread::sleep(Duration::from_millis(700));
    for _ in 0..25 {
        updater::paint(&mut Scene::new(), WINDOW);
        std::thread::sleep(Duration::from_millis(20));
    }
}

fn open() {
    assert!(updater::panel_input(PanelEvent::Toggle));
    settle();
    assert!(updater::panel_visible());
}

#[test]
fn ctrl_n_opens_and_closes_the_panel() {
    if !assets() {
        return skipped!("lazer's extracted resources");
    }
    assert!(!updater::panel_visible());
    open();
    assert!(updater::panel_input(PanelEvent::Toggle), "the second press is used up too");
    assert!(!updater::panel_visible());
}

#[test]
fn back_closes_it_and_is_used_up_only_then() {
    if !assets() {
        return skipped!("lazer's extracted resources");
    }
    assert!(!updater::panel_input(PanelEvent::Back), "hidden: the screen below gets Escape");
    open();
    assert!(updater::panel_input(PanelEvent::Select), "Select is used up while it shows");
    assert!(updater::panel_input(PanelEvent::Back));
    assert!(!updater::panel_visible());
    assert!(!updater::panel_input(PanelEvent::Back));
}

#[test]
fn a_click_outside_closes_it_on_release_and_is_used_up() {
    if !assets() {
        return skipped!("lazer's extracted resources");
    }
    open();
    assert!(updater::panel_input(PanelEvent::Down(OUTSIDE)), "the press never reaches the screen");
    assert!(updater::panel_visible(), "it closes on mouse up (`OnMouseUp`)");
    assert!(updater::panel_input(PanelEvent::Up(OUTSIDE)));
    assert!(!updater::panel_visible());
    // hidden again: the pointer is the screen's
    assert!(!updater::panel_input(PanelEvent::Down(OUTSIDE)));
    assert!(!updater::panel_input(PanelEvent::Up(OUTSIDE)));
}

#[test]
fn a_click_on_the_panel_stays_there() {
    if !assets() {
        return skipped!("lazer's extracted resources");
    }
    open();
    assert!(updater::panel_input(PanelEvent::Down(INSIDE)));
    assert!(updater::panel_input(PanelEvent::Up(INSIDE)));
    assert!(updater::panel_visible(), "a click on the panel does not close it");
}

#[test]
fn the_wheel_over_the_panel_scrolls_it_and_never_reaches_the_screen() {
    if !assets() {
        return skipped!("lazer's extracted resources");
    }
    assert!(!updater::panel_input(PanelEvent::Scroll(INSIDE, -1.0)), "hidden: the wheel is the screen's");
    for i in 0..40 {
        assert!(updater::post_simple(&format!("note {i}"), None, [WINDOW.0 as f32, WINDOW.1 as f32]));
    }
    open();
    assert_eq!(updater::panel_scroll(), 0.0);
    assert!(updater::panel_input(PanelEvent::Scroll(INSIDE, -2.0)));
    assert_eq!(updater::panel_scroll(), 160.0, "80 per notch");
    assert!(updater::panel_input(PanelEvent::Scroll(INSIDE, 1.0)));
    assert_eq!(updater::panel_scroll(), 80.0);
    // outside the panel the wheel is used up as well (`BlockScrollInput`) but does not move it
    assert!(updater::panel_input(PanelEvent::Scroll(OUTSIDE, -3.0)));
    assert_eq!(updater::panel_scroll(), 80.0);
}

#[test]
fn a_running_play_refuses_the_panel_and_closes_it() {
    if !assets() {
        return skipped!("lazer's extracted resources");
    }
    updater::set_activation_disabled(true);
    assert!(updater::panel_input(PanelEvent::Toggle), "Ctrl+N is the overlay's key, but it does not open");
    assert!(!updater::panel_visible());
    updater::set_activation_disabled(false);
    open();
    updater::set_activation_disabled(true);
    assert!(!updater::panel_visible(), "a play that starts hides it");
    updater::set_activation_disabled(false);
}

#[test]
fn each_startup_tip_is_its_own_notification() {
    if !assets() {
        return skipped!("lazer's extracted resources");
    }
    let before = updater::unread_count();
    let size = [WINDOW.0 as f32, WINDOW.1 as f32];
    assert!(updater::post_tip("Plugged in, but not best performance.", Some("ms-settings:powersleep"), size));
    assert!(updater::post_tip("Exclusive fullscreen gives the most frames.", None, size));
    updater::paint(&mut Scene::new(), WINDOW);
    assert_eq!(updater::unread_count(), before + 2);
}
