use osu_app::input_modes::*;
use osu_app::settings::DisplayMode;

/// Review finding 5: a fractional exit past the left or top edge (x = -0.25) must warp the physical
/// cursor outside the client area, not round it back inside, where a stationary click would count as a
/// re-entry; inside positions (the pause handoff) stay inside.
#[test]
fn the_exit_warp_lands_outside_the_window_for_a_fractional_exit() {
    let b = Some([800.0, 600.0]);
    for c in [[-0.25, 100.0], [100.0, -0.4], [800.25, 100.0], [100.0, 600.0], [-0.25, -0.25], [-3.5, 700.2]] {
        let p = client_warp_pixel(c, b);
        assert!(cursor_outside_window([p[0] as f32, p[1] as f32], b), "{c:?} warped to {p:?}, inside the window");
    }
    for c in [[0.0, 0.0], [0.4, 599.6], [799.6, 100.5], [410.0, 280.0]] {
        let p = client_warp_pixel(c, b);
        assert!(!cursor_outside_window([p[0] as f32, p[1] as f32], b), "{c:?} warped to {p:?}, outside the window");
    }
    assert_eq!(client_warp_pixel([810.0, 280.0], b), [810, 280], "the golden exit candidate is unchanged");
}


use LocalUserPlayingState::{Break, NotPlaying, Playing};

#[test]
fn a_windows_key_release_is_swallowed_only_after_its_press_was() {
    // held before the block started: the press reached Windows, so the release must too
    let mut down = false;
    assert!(!win_key_message_swallowed(true, true, &mut down));
    // pressed and released while blocked in front: both swallowed
    assert!(win_key_message_swallowed(false, true, &mut down));
    assert!(win_key_message_swallowed(true, true, &mut down));
    assert!(!down);
    // pressed while another window is in front: both pass
    assert!(!win_key_message_swallowed(false, false, &mut down));
    assert!(!win_key_message_swallowed(true, true, &mut down));
    // swallowed press, focus moves away before the release: the release is still swallowed (Windows never saw the press)
    assert!(win_key_message_swallowed(false, true, &mut down));
    assert!(win_key_message_swallowed(true, false, &mut down));
    assert!(is_key_up_message(0x101) && is_key_up_message(0x105) && !is_key_up_message(0x100));
}

#[test]
fn the_windows_key_is_blocked_only_while_playing_focused_with_the_setting_on() {
    // lazer: GameplayWinKeyBlocker.updateBlocking (`isActive && disableWinKey && Playing`)
    for state in [Playing, Break, NotPlaying] {
        for setting in [true, false] {
            for active in [true, false] {
                assert_eq!(win_key_should_block(setting, active, state), setting && active && state == Playing, "{setting} {active} {state:?}");
            }
        }
    }
    assert!(is_win_key_vk(0x5B) && is_win_key_vk(0x5C), "both Windows keys");
    assert!(!is_win_key_vk(0x14), "not Caps Lock");
    assert!(is_keyboard_message(256) && is_keyboard_message(261) && !is_keyboard_message(262), "the key message range");
    // The hook swallows a Windows key only while our window is in front (a panic dialog or another app in
    // front gets the key back), and never swallows any other key.
    assert!(win_key_press_should_be_swallowed(true, true));
    assert!(!win_key_press_should_be_swallowed(true, false), "another window in front: the key is handed back");
    assert!(!win_key_press_should_be_swallowed(false, true));
    assert!(!win_key_press_should_be_swallowed(false, false));
}

#[test]
fn the_playing_state_is_break_when_paused_or_in_a_break() {
    // lazer: Player.updateGameplayState
    assert_eq!(local_user_playing_state_of(true, false), Playing);
    assert_eq!(local_user_playing_state_of(true, true), Break, "a break or the pause");
    assert_eq!(local_user_playing_state_of(false, false), NotPlaying);
    assert_eq!(local_user_playing_state_of(false, true), NotPlaying, "a replay or a finished play is never Break");
}

#[test]
fn confinement_follows_the_setting_and_the_playing_state() {
    let d = DisplayMode::Windowed;
    // Never: free in every state.
    for state in [Playing, Break, NotPlaying] {
        assert!(!confine_grab_wanted(OsuConfineMouseMode::Never, state, d, true), "Never {state:?}");
        assert!(confine_grab_wanted(OsuConfineMouseMode::Always, state, d, true), "Always {state:?}");
    }
    // During Gameplay: confined only in active play (not in a break or paused, not in the menus).
    assert!(confine_grab_wanted(OsuConfineMouseMode::DuringGameplay, Playing, d, true));
    assert!(!confine_grab_wanted(OsuConfineMouseMode::DuringGameplay, Break, d, true));
    assert!(!confine_grab_wanted(OsuConfineMouseMode::DuringGameplay, NotPlaying, d, true));
    // No focus, no confinement in any mode: a clip left on after alt-tab would trap the desktop pointer.
    for mode in [OsuConfineMouseMode::Never, OsuConfineMouseMode::DuringGameplay, OsuConfineMouseMode::Always] {
        for state in [Playing, Break, NotPlaying] {
            assert!(!confine_grab_wanted(mode, state, d, false), "unfocused {mode:?} {state:?}");
            assert!(!confine_grab_wanted(mode, state, DisplayMode::Fullscreen, false), "unfocused fullscreen override {mode:?} {state:?}");
        }
    }
    // The clip we set ourselves covers the whole client area on screen, not winit's 1x1 centre point.
    assert_eq!(client_clip_rect([100, 50], [800, 600]), [100, 50, 900, 650]);
    assert_eq!(client_clip_rect([-800, 0], [1920, 1080]), [-800, 0, 1120, 1080], "a monitor left of the primary");
    assert_eq!(OsuConfineMouseMode::from_index(0), OsuConfineMouseMode::Never);
    assert_eq!(OsuConfineMouseMode::from_index(1), OsuConfineMouseMode::DuringGameplay);
    assert_eq!(OsuConfineMouseMode::from_index(2), OsuConfineMouseMode::Always);
    assert_eq!(OsuConfineMouseMode::from_index(9), OsuConfineMouseMode::DuringGameplay);
}

#[test]
fn exclusive_fullscreen_overrides_the_confine_setting() {
    // lazer: ConfineMouseTracker.updateConfineMode: exclusive fullscreen with minimise-on-focus-loss confines
    // whenever the window is not windowed, whatever the setting says (and the row is greyed there).
    for state in [Playing, Break, NotPlaying] {
        assert!(confine_grab_wanted(OsuConfineMouseMode::Never, state, DisplayMode::Fullscreen, true), "override {state:?}");
    }
    // Borderless is lazer's WindowMode.Fullscreen? No: it is its own mode, so the setting still decides there.
    assert!(!confine_grab_wanted(OsuConfineMouseMode::Never, Playing, DisplayMode::Borderless, true));
    assert!(confine_grab_wanted(OsuConfineMouseMode::DuringGameplay, Playing, DisplayMode::Borderless, true));
    // Without the override the framework's Fullscreen mode itself confines only outside Windowed.
    assert_eq!(framework_confine_mode(OsuConfineMouseMode::Never, Playing, DisplayMode::Fullscreen, false), FrameworkConfineMouseMode::Never);
    assert!(confine_grabs_cursor(FrameworkConfineMouseMode::Fullscreen, DisplayMode::Borderless));
    assert!(!confine_grabs_cursor(FrameworkConfineMouseMode::Fullscreen, DisplayMode::Windowed));
}

#[test]
fn sensitivity_scales_raw_deltas_only_in_relative_mode() {
    // lazer: MouseHandler.HandleMouseMoveRelative (`delta * Sensitivity`), gated on UseRelativeMode.
    assert_eq!(scaled_delta([10.0, -4.0], 2.5, true), [25.0, -10.0]);
    assert_eq!(scaled_delta([10.0, -4.0], 2.5, false), [10.0, -4.0], "high precision off: no scaling");
    assert_eq!(scaled_delta([3.0, 3.0], 99.0, true), [30.0, 30.0], "the slider's range caps the scale");
    assert_eq!(scaled_delta([10.0, -4.0], 1.0, true), [10.0, -4.0], "at 1.00x the relative delta passes *1, still raw");

    let bounds = Some([800.0, 600.0]);
    let confined = true;
    let mut c = SensitivityCursor::default();
    // Seeds from the OS position, then accumulates the scaled raw deltas (the OS sample is far off at
    // [999, 999] from here on: the virtual cursor must not be pulled back to it).
    assert_eq!(c.apply([100.0, 100.0], Some([0.0, 0.0]), 2.0, true, bounds, confined), [100.0, 100.0]);
    assert_eq!(c.apply([999.0, 999.0], Some([5.0, -2.0]), 2.0, true, bounds, confined), [110.0, 96.0]);
    assert_eq!(c.apply([999.0, 999.0], Some([5.0, -2.0]), 2.0, true, bounds, confined), [120.0, 92.0]);
    assert!(c.last_was_relative());
    // A button judges at the virtual position, not at the OS sample.
    assert_eq!(c.current_or([999.0, 999.0], true, bounds), [120.0, 92.0]);
    // While confined, overshoot past an edge clamps and is forgotten: the next report starts from the edge
    // (lazer's UserInputManager clamps the stored position while confined).
    assert_eq!(c.apply([999.0, 999.0], Some([1000.0, -1000.0]), 2.0, true, bounds, confined), [799.0, 0.0]);
    assert_eq!(c.apply([999.0, 999.0], Some([-5.0, 5.0]), 2.0, true, bounds, confined), [789.0, 10.0], "back inside at once, no overshoot to undo");
    assert_eq!(c.current_or([999.0, 999.0], true, bounds), [789.0, 10.0]);

    // At 1.00x relative mode still accumulates raw deltas (an unscaled *1): sensitivity 1 and 1.01 take the
    // same raw path, and the far-off OS sample does not pull the virtual position back to itself.
    c.reset();
    assert_eq!(c.apply([100.0, 100.0], Some([0.0, 0.0]), 1.0, true, bounds, confined), [100.0, 100.0], "seeded");
    assert_eq!(c.apply([999.0, 999.0], Some([5.0, -2.0]), 1.0, true, bounds, confined), [105.0, 98.0], "1.00x: the raw delta accumulated");
    assert_eq!(c.current_or([999.0, 999.0], true, bounds), [105.0, 98.0], "a button at 1.00x judges at the virtual position too");
    assert_eq!(c.apply([999.0, 999.0], Some([1.0, -1.0]), 1.01, true, bounds, confined), [106.01, 96.99], "1.01x steps on the same path");

    // High precision off: the OS cursor stands as-is whatever the sensitivity, and nothing is stored.
    c.reset();
    assert_eq!(c.apply([40.0, 50.0], Some([9.0, 9.0]), 1.0, false, bounds, confined), [40.0, 50.0]);
    assert_eq!(c.apply([40.0, 50.0], Some([9.0, 9.0]), 2.0, false, bounds, confined), [40.0, 50.0]);
    assert_eq!(c.current_or([40.0, 50.0], false, bounds), [40.0, 50.0]);
    assert!(!c.last_was_relative() && c.virtual_position().is_none());

    // Unconfined: fractional positions inside the window stand — repeated 0.5px steps at 0.5x reach the
    // last pixel (799) instead of sticking there — and the first candidate that leaves the window is the
    // `Never` exit: retained once, fractional and unclamped (the host-handoff target), then absolute
    // tracking follows the OS sample, accumulating nothing, until re-entry reseeds from the actual
    // re-entry position.
    let never = false;
    c.reset();
    assert_eq!(c.apply([798.0, 300.0], Some([0.0, 0.0]), 0.5, true, bounds, never), [798.0, 300.0], "seed");
    for want in [798.5, 799.0, 799.5] {
        assert_eq!(c.apply([0.0, 0.0], Some([1.0, 0.0]), 0.5, true, bounds, never), [want, 300.0], "0.5px steps are never stranded at 799");
    }
    assert_eq!(c.apply([0.0, 0.0], Some([1.0, 0.0]), 0.5, true, bounds, never), [800.0, 300.0], "the exit report retains the scaled candidate outside");
    assert!(c.exited_window() && c.virtual_position().is_none(), "relative tracking has ended");
    assert_eq!(c.apply([850.0, 300.0], Some([10.0, 0.0]), 0.5, true, bounds, never), [850.0, 300.0], "while exited the OS sample stands as-is, nothing accumulates");
    assert_eq!(c.apply([860.0, 300.0], Some([-100.0, 0.0]), 0.5, true, bounds, never), [860.0, 300.0], "outside deltas cannot drift the cursor back");
    assert!(c.exited_window());
    assert_eq!(c.current_or([860.0, 300.0], true, bounds), [860.0, 300.0], "a button while exited judges at the OS sample");
    assert_eq!(c.apply([790.0, 300.0], Some([10.0, 0.0]), 0.5, true, bounds, never), [790.0, 300.0], "re-entry reseeds from the actual OS position");
    assert!(!c.exited_window());
    assert_eq!(c.apply([999.0, 999.0], Some([5.0, 0.0]), 0.5, true, bounds, never), [792.5, 300.0], "and accumulates from the reseed");
    // Seeding from outside under `Never` exits at once.
    c.reset();
    assert_eq!(c.apply([900.0, 300.0], Some([0.0, 0.0]), 0.5, true, bounds, never), [900.0, 300.0]);
    assert!(c.exited_window() && c.virtual_position().is_none());

    // An absolute report (a tablet) is never scaled: it resyncs as-is (clamped only while confined),
    // whatever the sensitivity, and ends the relative route.
    c.reset();
    assert_eq!(c.apply([10.0, 10.0], Some([0.0, 0.0]), 2.0, true, bounds, confined), [10.0, 10.0], "seeded");
    assert_eq!(c.apply([11.0, 12.0], None, 2.0, true, bounds, confined), [11.0, 12.0], "absolute: the position itself, unscaled");
    assert!(!c.last_was_relative());
    assert_eq!(c.current_or([0.0, 0.0], true, bounds), [11.0, 12.0], "the absolute resync is the stored position");
    assert_eq!(c.apply([11.0, 12.0], Some([5.0, 0.0]), 2.0, true, bounds, confined), [21.0, 12.0], "a relative report after it scales from there");
    assert_eq!(c.apply([900.0, -5.0], None, 2.0, true, bounds, never), [900.0, -5.0], "unconfined absolute resync stands unclamped");
    c.reset();
    assert_eq!(c.apply([7.0, 8.0], Some([3.0, 3.0]), 2.0, true, bounds, confined), [7.0, 8.0], "after a reset the position seeds again");
    // Without known bounds nothing is clamped.
    assert_eq!(c.apply([7.0, 8.0], Some([1000.0, 0.0]), 2.0, true, None, never), [2007.0, 8.0]);
}

/// The off-Windows route feeds the same cursor through [`winit_relative_delta`] (winit's `MouseMotion`
/// `f64` delta times the window's scale factor, as lazer's SDL3 window does) that the Windows raw
/// thread feeds through its `i32` delta: seeding, scaling at every sensitivity and the confined clamp
/// agree step for step with `sensitivity_scales_raw_deltas_only_in_relative_mode`, whatever the OS
/// sample parked at. A scale factor other than 1 scales the delta before sensitivity.
#[test]
fn winit_relative_deltas_drive_the_shared_cursor_like_windows_raw_deltas() {
    assert_eq!(winit_relative_delta((5.0, -2.0), 1.0), [5.0, -2.0]);
    assert_eq!(winit_relative_delta((0.5, -0.25), 1.0), [0.5, -0.25]);
    // lazer: SDL3Window.handleMouseMotionEvent scales evtMotion.xrel by the window Scale (drawableW / w).
    assert_eq!(winit_relative_delta((5.0, -2.0), 1.5), [7.5, -3.0]);
    assert_eq!(winit_relative_delta((5.0, -2.0), 2.0), [10.0, -4.0]);
    assert_eq!(winit_relative_delta((0.5, -0.25), 1.25), [0.625, -0.3125]);
    let bounds = Some([800.0, 600.0]);
    let mut c = SensitivityCursor::default();
    // Seed report (delta already in the OS position), then scaled accumulation at 2x.
    assert_eq!(c.apply([100.0, 100.0], Some(winit_relative_delta((0.0, 0.0), 1.0)), 2.0, true, bounds, true), [100.0, 100.0]);
    assert_eq!(c.apply([999.0, 999.0], Some(winit_relative_delta((5.0, -2.0), 1.0)), 2.0, true, bounds, true), [110.0, 96.0]);
    assert_eq!(c.current_or([999.0, 999.0], true, bounds), [110.0, 96.0], "a button judges at the virtual position");
    // Confined overshoot clamps and is forgotten, as on the Windows route.
    assert_eq!(c.apply([999.0, 999.0], Some(winit_relative_delta((1000.0, -1000.0), 1.0)), 2.0, true, bounds, true), [799.0, 0.0]);
    // At 0.5x repeated fractional deltas step 0.5px and are never stranded at an edge pixel.
    c.reset();
    assert_eq!(c.apply([798.0, 300.0], Some(winit_relative_delta((0.0, 0.0), 1.0)), 0.5, true, bounds, false), [798.0, 300.0]);
    for want in [798.5, 799.0, 799.5, 800.0] {
        assert_eq!(c.apply([0.0, 0.0], Some(winit_relative_delta((1.0, 0.0), 1.0)), 0.5, true, bounds, false), [want, 300.0]);
    }
    assert!(c.exited_window(), "the candidate that left under Confine Never ends relative tracking, as on Windows");
}

#[test]
fn a_resized_window_rebases_the_virtual_cursor_before_any_stationary_tap() {
    // Alt+Enter / fullscreen to a smaller window: the virtual position was kept in the old window's pixels.
    // At this layer a bounds change forgets it — a tap with no movement in between judges at its own OS
    // sample, never at the stale place, and the next movement reseeds there. (The app layer rebases onto
    // the drawn cursor first on the real resize/stationary-tap paths; see `sens_rebase_if_bounds_changed`.)
    let big = Some([800.0, 600.0]);
    let small = Some([400.0, 300.0]);
    let mut c = SensitivityCursor::default();
    assert_eq!(c.apply([100.0, 100.0], Some([0.0, 0.0]), 2.0, true, big, true), [100.0, 100.0], "seeded in the big window");
    assert_eq!(c.apply([999.0, 999.0], Some([25.0, 0.0]), 2.0, true, big, true), [150.0, 100.0], "accumulated, far from the hidden OS cursor");
    assert!(!c.note_bounds(big), "the same size is no change");
    assert_eq!(c.current_or([37.0, 42.0], true, small), [37.0, 42.0], "a stationary tap after the resize judges at its own OS sample");
    assert_eq!(c.apply([37.0, 42.0], Some([10.0, 0.0]), 2.0, true, small, true), [37.0, 42.0], "the first report at the new size reseeds (its delta is already in the OS sample)");
    assert_eq!(c.apply([999.0, 999.0], Some([5.0, 0.0]), 2.0, true, small, true), [47.0, 42.0], "and accumulates from the reseed");
    assert!(c.note_bounds(big), "back to the big size is a change again");
    assert_eq!(c.current_or([37.0, 42.0], true, big), [37.0, 42.0]);
    assert!(!c.note_bounds(None), "unknown bounds never count as a change");
}

#[test]
fn confine_never_exit_lock_and_outside_press_predicates() {
    let bounds = Some([800.0, 600.0]);
    // Outside is `< 0` or `>= Size` on either axis (lazer's `positionOutsideWindow`); no bounds, no outside.
    assert!(cursor_outside_window([800.0, 300.0], bounds));
    assert!(cursor_outside_window([-0.5, 300.0], bounds));
    assert!(cursor_outside_window([300.0, 600.0], bounds));
    assert!(!cursor_outside_window([799.5, 599.5], bounds));
    assert!(!cursor_outside_window([900.0, 300.0], None));
    // The physical lock holds only engaged, in relative play, focused, not exited, on a relative report.
    assert!(relative_lock_wanted(true, true, true, false, true));
    assert!(!relative_lock_wanted(false, true, true, false, true), "high precision off");
    assert!(!relative_lock_wanted(true, false, true, false, true), "the OS-driven pause menu");
    assert!(!relative_lock_wanted(true, true, false, false, true), "focus loss");
    assert!(!relative_lock_wanted(true, true, true, true, true), "the `Never` exit releases it");
    assert!(!relative_lock_wanted(true, true, true, false, false), "an absolute (tablet) report, and nothing seeded yet");
    // Outside presses are refused on the relative route and the absolute route; inside presses, the
    // tablet route while engaged, and non-mouse buttons (Z/X) always pass.
    assert!(mouse_press_outside_ignored([900.0, 300.0], bounds, true, true, true));
    assert!(mouse_press_outside_ignored([400.0, -12.0], bounds, false, false, true), "title bar, absolute route");
    assert!(!mouse_press_outside_ignored([900.0, 300.0], bounds, true, false, true), "tablet route while engaged");
    assert!(!mouse_press_outside_ignored([900.0, 300.0], bounds, true, true, false), "not a mouse button");
    assert!(!mouse_press_outside_ignored([100.0, 100.0], bounds, true, true, true), "inside");
    // The exit handoff warps only on the transition, only for a relative report, only focused relative
    // play with the cursor hidden.
    assert!(exit_handoff_wanted(true, true, true, true, true));
    assert!(!exit_handoff_wanted(false, true, true, true, true), "not the transition");
    assert!(!exit_handoff_wanted(true, false, true, true, true), "an absolute pen report never warps");
    assert!(!exit_handoff_wanted(true, true, false, true, true), "not in relative play");
    assert!(!exit_handoff_wanted(true, true, true, false, true), "focus loss never warps");
    assert!(!exit_handoff_wanted(true, true, true, true, false), "a visible cursor is the user's");
}

/// The hook installs while blocking and comes back off at once (Windows only; the predicate above is what the
/// hook proc swallows with).
#[cfg(windows)]
#[test]
fn the_windows_key_hook_installs_and_releases() {
    let mut blocker = WinKeyBlocker::new();
    assert!(!blocker.is_blocked());
    blocker.set_blocked(true);
    assert!(blocker.is_blocked(), "the hook installed");
    blocker.set_blocked(false);
    assert!(!blocker.is_blocked(), "the hook released");
    blocker.set_blocked(false);
    assert!(!blocker.is_blocked(), "releasing twice is harmless");
    // The panic handler's way out: blocking off from anywhere, then on again when asked.
    blocker.set_blocked(true);
    assert!(blocker.is_blocked());
    disable_win_key_blocking_now();
    blocker.set_blocked(true);
    assert!(blocker.is_blocked(), "reinstalls after the panic handler took it out");
    blocker.set_blocked(false);
    assert!(!blocker.is_blocked());
    // The cursor clip comes off the same way, and confining with no window does nothing.
    release_cursor_clip_now();
    let mut confiner = CursorConfiner::new();
    assert!(!confiner.set_confined(true, None), "no window, no clip");
    assert!(!confiner.is_confined());
    assert!(confiner.set_confined(false, None));
    confiner.release();
}
