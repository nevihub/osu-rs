use super::*;

/// lazer: HoldForMenuButton.HoldButton.OnPressed (`if (e.Repeat) return false`): after pausing and continuing
/// with Escape, an auto-repeat of the held key does not pause again (whether holding to pause is on or off), while
/// releasing and pressing fresh pauses again. The opening break is used so the pause cooldown is not active.
#[test]
fn repeat_escape_after_continue_does_not_pause_but_a_fresh_press_does() {
    let saved = crate::settings::current();
    for require_hold in [false, true] {
        for timing in [false, true] {
            crate::settings::update_live(|s| {
                s.require_hold = require_hold;
                s.hold_delay = 0.0;
            });
            let (mut app, _dev) = test_app_with_map(ONE_CIRCLE_AT_10S);
            app.entry.practice.holding = false;
            app.args.lazer_input_timing = timing;
            let press_pause = |app: &mut App| {
                app.key(KeyCode::Escape, true, false);
                if require_hold {
                    assert!(matches!(app.holds.pause, crate::play_keys::RetryHold::Holding { .. }), "a fresh Escape starts the hold");
                    let now = app.clock_ms();
                    if crate::app::tick_retry_hold(&mut app.holds.pause, app.screen == PlayPhase::Play, now) {
                        app.holds.pause = crate::play_keys::RetryHold::default();
                        if !app.pause_cooldown_active() {
                            app.holds.confirm = Some(1.0);
                            app.open_pause();
                        }
                    }
                }
                assert!(app.pause.paused && app.screen == PlayPhase::Pause, "a fresh Escape pauses (hold={require_hold}, timing={timing})");
            };

            press_pause(&mut app);
            app.key(KeyCode::Escape, false, false);
            app.key(KeyCode::Escape, true, false);
            assert!(!app.pause.paused && app.screen == PlayPhase::Play, "Escape on the pause menu continues");
            app.key(KeyCode::Escape, false, false);

            app.key(KeyCode::Escape, true, true);
            assert!(!app.pause.paused && app.screen == PlayPhase::Play, "a repeat must not pause after Continue (hold={require_hold}, timing={timing})");
            assert!(!matches!(app.holds.pause, crate::play_keys::RetryHold::Holding { .. }), "a repeat must not start the hold");

            app.key(KeyCode::Escape, false, false);
            press_pause(&mut app);
            app.key(KeyCode::Escape, false, false);
        }
    }
    crate::settings::update_live(|s| *s = saved);
}

/// lazer: HoldForMenuButton.HoldButton.OnPressed ignores repeats while `OsuResumeOverlay` is up; a fresh Escape
/// after release still cancels the resume back to the pause menu (`Player.Pause` while `IsResuming`).
#[test]
fn repeat_escape_during_resume_overlay_does_not_cancel_but_a_fresh_press_pauses_again() {
    let assets = crate::skin::asset_dir().expect("lazer assets");
    let saved = crate::settings::current();
    crate::settings::update_live(|s| {
        s.presentation = crate::settings::Presentation::Lazer;
        s.require_hold = false;
    });
    let (mut app, _dev) = test_app_with_map(ONE_CIRCLE_AT_10S);
    app.entry.practice.holding = false;
    app.from_menu = true;
    let mut menus = crate::lazer_play::PlayMenus::new(osu_render::FontStore::new(100.0), &assets, [1280.0, 720.0], None, None);
    menus.show_pause(0, osu_lazer::overlay::PlayInfo { progress: None, accuracy: None });
    app.overlays.menus = Some(menus);
    let target = [640.0_f32, 360.0];
    app.pointer = target;
    app.open_pause();
    app.resume.waiting = true;
    app.overlays.menus.as_mut().unwrap().show_resume(target, target, 1.0, [false; 4]);

    app.key(KeyCode::Escape, true, true);
    assert!(app.resume.waiting && app.pause.paused && app.screen == PlayPhase::Pause, "a repeat Escape must not cancel the resume overlay");

    app.key(KeyCode::Escape, false, false);
    app.key(KeyCode::Escape, true, false);
    assert!(!app.resume.waiting && app.pause.paused && app.screen == PlayPhase::Pause, "a fresh Escape cancels the resume back to the pause menu");
    crate::settings::update_live(|s| *s = saved);
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum FakeArrival {
    WinitFirst,
    RawFirst,
}

/// Sends one hit-key or mouse-button edge through the winit and raw routes in `order` (the raw edge is the stamped
/// event the input thread would hand to `feed_events`, without a real device).
fn send_fake_edge(app: &mut App, order: FakeArrival, button: Button, down: bool, time_ms: f64) {
    let raw = TimedInput { time_ms, kind: InputKind::Button { button, down }, stamp_qpc: 0 };
    let winit = |app: &mut App| match button {
        Button::Z | Button::X => app.key(if button == Button::Z { KeyCode::KeyZ } else { KeyCode::KeyX }, down, false),
        Button::MouseLeft | Button::MouseRight => app.window_event(WindowEvent::MouseInput {
            device_id: winit::event::DeviceId::dummy(),
            state: if down { ElementState::Pressed } else { ElementState::Released },
            button: if button == Button::MouseLeft { MouseButton::Left } else { MouseButton::Right },
        }),
    };
    match order {
        FakeArrival::WinitFirst => {
            winit(app);
            app.feed_events(&[raw]);
        }
        FakeArrival::RawFirst => {
            app.feed_events(&[raw]);
            winit(app);
        }
    }
    app.flush_frame_mouse();
}

/// lazer: OsuResumeOverlay.OsuResumeOverlayInputBlocker (`BlockNextPress`) and OsuInputManager's
/// `SimultaneousBindingMode.Unique`: after a focus-loss pause cancels the resume overlay, the confirming press of a
/// resume (Z or MouseLeft, one action) is blocked from the circle behind the orange cursor. A second binding of the
/// same action while the first is held is not a new press and must not hit either; releasing one binding while the
/// other stays held does not release the action, and only after every binding is released does a real fresh press hit.
/// Run on both input clocks (event time and the completed update time) and both winit/raw arrival orders.
#[test]
fn same_action_confirmation_after_focus_loss_does_not_hit_and_a_fresh_press_does() {
    let assets = crate::skin::asset_dir().expect("lazer assets");
    let saved = crate::settings::current();
    crate::settings::update_live(|s| {
        s.presentation = crate::settings::Presentation::Lazer;
        s.raw_input = true;
        s.require_hold = false;
        s.disable_mouse_buttons = false;
    });
    let target = [640.0_f32, 360.0];
    let off_target = [40.0_f32, 40.0];
    let circle = [256.0_f32, 192.0];
    let t_hit = 10_000.0;
    for timing in [false, true] {
        for order in [FakeArrival::WinitFirst, FakeArrival::RawFirst] {
            for (confirm, second) in [(Button::Z, Button::MouseLeft), (Button::MouseLeft, Button::Z)] {
                let ctx = format!("timing={timing}, order={order:?}, confirm={confirm:?}, second={second:?}");
                let (mut app, _dev) = test_app_with_map(ONE_CIRCLE_AT_10S);
                app.entry.practice.holding = false;
                app.args.lazer_input_timing = timing;
                app.from_menu = true;
                app.feed.sens.raw_thread_active = true;
                app.feed.raw = Some(crate::rawinput::RawInput::test_queue(Vec::new()));
                app.sync_raw_mode();
                assert!(app.feed.sens.relative, "raw input fixture ({ctx})");
                app.seek_to(t_hit - 500.0);
                assert!(!app.in_break(), "the play must be past the opening break ({ctx})");
                app.input.cursor = circle;
                app.input.mouse_seen = true;
                app.feed.feeder.frame(app.judge.as_mut(), &app.input, t_hit - 500.0);

                let menus = crate::lazer_play::PlayMenus::new(osu_render::FontStore::new(100.0), &assets, [1280.0, 720.0], None, None);
                app.overlays.menus = Some(menus);
                app.pointer = off_target;
                app.open_pause();
                app.resume.waiting = true;
                app.overlays.menus.as_mut().unwrap().show_resume(target, off_target, 1.0, [false; 4]);

                // Hold Z off the orange cursor through the resume overlay, then lose focus: the held binding is
                // released and the resume is cancelled back to the pause menu.
                send_fake_edge(&mut app, order, Button::Z, true, t_hit - 490.0);
                assert!(app.resume.waiting && app.pause.paused, "off-target Z must not confirm ({ctx})");
                app.window_event(WindowEvent::Focused(false));
                assert!(!app.resume.waiting && app.pause.paused && app.screen == PlayPhase::Pause, "focus loss cancels the resume and keeps the pause menu ({ctx})");
                assert!(!app.input.z, "focus loss releases the held Z ({ctx})");
                app.window_event(WindowEvent::Focused(true));

                // Continue again: resume overlay at the gameplay target, no hit key held after the focus loss.
                app.pointer = target;
                app.resume.waiting = true;
                let held = [app.input.z, app.input.x, app.feed.mouse_buttons && app.input.mouse_left, app.feed.mouse_buttons && app.input.mouse_right];
                assert_eq!(held, [false; 4], "focus loss cleared every held hit binding ({ctx})");
                app.overlays.menus.as_mut().unwrap().show_resume(target, target, 1.0, held);

                // The confirming binding is blocked from the circle behind the orange cursor.
                send_fake_edge(&mut app, order, confirm, true, t_hit - 30.0);
                assert!(!app.resume.waiting && !app.pause.paused && app.screen == PlayPhase::Play, "confirmation resumes ({ctx})");
                assert!(app.judge.result(0).is_none(), "the confirming press must not hit the circle ({ctx})");

                // The second binding of the same action is not a new press while the confirming binding is held.
                app.feed.feeder.frame(app.judge.as_mut(), &app.input, t_hit - 5.0);
                send_fake_edge(&mut app, order, second, true, t_hit);
                assert!(app.judge.result(0).is_none(), "a same-action second binding must not hit while the confirming binding is held ({ctx})");

                // Release the confirming binding while the second stays held: the action is still held.
                send_fake_edge(&mut app, order, confirm, false, t_hit + 1.0);
                assert!(app.judge.result(0).is_none(), "releasing one of two bindings must not hit ({ctx})");
                send_fake_edge(&mut app, order, second, false, t_hit + 2.0);
                assert!(app.judge.result(0).is_none(), "releases must not hit ({ctx})");

                // After every binding is released, a real fresh press hits the circle.
                app.feed.feeder.frame(app.judge.as_mut(), &app.input, t_hit + 10.0);
                send_fake_edge(&mut app, order, second, true, t_hit + 10.0);
                let result = app.judge.result(0).unwrap_or_else(|| panic!("a fresh press after release must hit ({ctx})"));
                assert!(!result.skipped && result.kind != crate::skin::Judgement::Miss, "a fresh press must hit ({ctx}), got {result:?}");
            }
        }
    }
    crate::settings::update_live(|s| *s = saved);
}
