use super::*;
use crate::skin::Judgement;

fn play(lazer: bool) -> (App, Box<dyn std::any::Any>) {
    let (mut app, device) = super::resume_tests::test_app_with_map(
        b"osu file format v14\n[General]\nMode:0\n[Difficulty]\nOverallDifficulty:5\n[TimingPoints]\n0,500,4,2,0,100,1,0\n[HitObjects]\n256,192,1000,1,0\n192,192,2000,1,0\n",
    );
    assert!(!app.args.lazer_input_timing);
    app.args.lazer_input_timing = lazer;
    app.entry.practice.holding = false;
    app.input.seed_pointer([256.0, 192.0]);
    app.feed.feeder.frame(app.judge.as_mut(), &app.input, 1048.75);
    (app, device)
}

fn button(button: Button, down: bool) -> TimedInput {
    TimedInput { time_ms: 1051.25, kind: InputKind::Button { button, down }, stamp_qpc: 0 }
}

fn moved() -> TimedInput {
    TimedInput { time_ms: 1050.0, kind: InputKind::Move { cursor: [64.0, 32.0] }, stamp_qpc: 0 }
}

#[test]
fn frame_timing_uses_the_completed_clock_for_judgement_and_replay_only_when_selected() {
    for (lazer, time, grade) in [(false, 1051.25, Judgement::Ok), (true, 1048.75, Judgement::Great)] {
        let (mut app, _device) = play(lazer);
        app.feed_events(&[button(Button::Z, true)]);
        app.flush_frame_mouse();
        let head = app.judge.result(0).unwrap();
        assert_eq!((head.time_ms, head.kind), (time, grade));
        let frames = app.judge.recorded_frames().unwrap();
        assert_eq!(frames.iter().find(|f| f.left).unwrap().time, time);
    }
}

#[test]
fn frame_timing_orders_keyboard_before_mouse_across_window_and_raw_drains() {
    for separate in [false, true] {
        let (mut app, _device) = play(true);
        let events = [moved(), button(Button::MouseRight, true), button(Button::Z, true), button(Button::Z, false)];
        for part in events.chunks(if separate { 1 } else { events.len() }) {
            app.feed_events(part);
        }
        app.flush_frame_mouse();
        assert_eq!(app.judge.result(0).unwrap().kind, Judgement::Great);
        let frames = app.judge.recorded_frames().unwrap();
        let changes: Vec<_> = frames.iter().skip(1).map(|f| (f.time, f.x, f.left, f.right)).collect();
        assert_eq!(changes, [(1048.75, 256.0, true, false), (1048.75, 256.0, false, false), (1048.75, 64.0, false, true)]);
        assert_eq!(app.input.cursor, [64.0, 32.0]);
        app.feed.feeder.frame(app.judge.as_mut(), &app.input, 1070.25);
        app.feed_events(&[button(Button::MouseRight, false)]);
        app.flush_frame_mouse();
        let up = app.judge.recorded_frames().unwrap().pop().unwrap();
        assert!(!up.right);
        assert_eq!(up.time, 1070.25);
    }
}

#[test]
fn event_timing_keeps_the_current_position_and_press_time() {
    let (mut app, _device) = play(false);
    app.feed_events(&[moved(), button(Button::Z, true)]);
    assert!(app.judge.result(0).is_none());
    let frame = app.judge.recorded_frames().unwrap().pop().unwrap();
    assert_eq!((frame.x, frame.time), (64.0, 1051.25));
}

#[test]
fn frame_timing_preserves_mouse_order_and_a_release_after_disabling_mouse_buttons() {
    let (mut app, _device) = play(true);
    let hit = button(Button::MouseLeft, true);
    app.feed_events(&[hit, moved()]);
    let saved = crate::settings::current().disable_mouse_buttons;
    app.toggle_mouse_buttons();
    crate::settings::update_live(|s| s.disable_mouse_buttons = saved);
    assert!(app.input.mouse_left);
    assert_eq!(app.judge.result(0).unwrap().kind, Judgement::Great);
    assert_eq!(app.input.cursor, [64.0, 32.0]);
    app.feed.feeder.frame(app.judge.as_mut(), &app.input, 1054.375);
    app.feed_events(&[button(Button::MouseLeft, false), hit]);
    app.flush_frame_mouse();
    assert!(!app.input.mouse_left);
    let up = app.judge.recorded_frames().unwrap().pop().unwrap();
    assert!(!up.left);
    assert_eq!(up.time, 1054.375);
}

#[test]
fn frame_timing_never_resamples_a_replay_or_lets_live_moves_leak_into_it() {
    let (mut app, _device) = play(false);
    app.feed_events(&[button(Button::Z, true), button(Button::Z, false)]);
    app.feed.feeder.frame(app.judge.as_mut(), &app.input, 2500.0);
    app.args.lazer_input_timing = true;
    app.screen = PlayPhase::Results;
    app.watch_result();
    assert!(app.watching_replay());
    app.feed_events(&[moved(), button(Button::X, true)]);
    assert!(app.feed.frame_mouse.is_empty() && !app.input.x);
    let mut press_time = None;
    app.watch.replay.as_mut().unwrap().advance(2500.0, |f| {
        if Replay::input_of(f).z {
            press_time.get_or_insert(f.time);
        }
    });
    assert_eq!(press_time, Some(1051.25));
}

#[test]
fn frame_timing_does_not_carry_pointer_input_across_a_play_boundary() {
    for boundary in [App::forget_held_keys as fn(&mut App), App::toggle_pause, |a| a.restart(false), |a| { a.seek_to(1200.0); }] {
        let (mut app, _device) = play(true);
        app.feed_events(&[moved(), button(Button::MouseLeft, true)]);
        assert!(!app.feed.frame_mouse.is_empty());
        boundary(&mut app);
        assert!(app.feed.frame_mouse.is_empty());
        app.feed_events(&[button(Button::MouseLeft, false)]);
        app.flush_frame_mouse();
        assert!(!app.input.mouse_left);
    }
}

fn paused_at_target() -> (App, Box<dyn std::any::Any>) {
    let (mut app, device) = play(true);
    let assets = crate::skin::asset_dir().expect("lazer assets");
    let mut menus = crate::lazer_play::PlayMenus::new(osu_render::FontStore::new(100.0), &assets, [1280.0, 720.0], None, None);
    menus.show_resume([640.0, 360.0], [640.0, 360.0], 1.0, [false; 4]);
    app.overlays.menus = Some(menus);
    app.toggle_pause();
    app.screen = PlayPhase::Pause;
    app.resume.waiting = true;
    (app, device)
}

#[test]
fn resume_action_counts_once_in_the_hud_and_never_hits_the_circle_behind_it() {
    for (index, key) in [Button::Z, Button::X, Button::MouseLeft, Button::MouseRight].into_iter().enumerate() {
        let (mut app, _device) = paused_at_target();
        app.feed_events(&[button(key, true), moved()]);
        assert!(!app.resume.waiting && !app.pause.paused);
        app.flush_frame_mouse();
        assert!(app.judge.result(0).is_none());
        assert!(app.key_overlay.down[index]);
        assert_eq!(app.key_overlay.count[index], 1);
        app.feed_events(&[button(key, false)]);
        app.flush_frame_mouse();
        assert!(!app.key_overlay.down[index]);
        assert_eq!(app.key_overlay.count.iter().sum::<u32>(), 1);
        assert!(app.resume.hud_button.is_none());
        assert!(app.judge.result(0).is_none());
    }
}

#[test]
fn first_live_key_after_confirming_resume_uses_the_paused_clock_and_aim() {
    let (mut app, _device) = paused_at_target();
    app.feed_events(&[button(Button::MouseLeft, true), moved(), button(Button::X, true)]);
    app.flush_frame_mouse();
    let result = app.judge.result(0).unwrap();
    assert_eq!((result.time_ms, result.kind), (1048.75, Judgement::Great));
    assert_eq!(app.key_overlay.count, [0, 1, 1, 0]);
    assert_eq!(app.input.cursor, [64.0, 32.0]);
    app.restart(false);
    assert!(app.resume.hud_button.is_none());
}

/// A play on a running clock without a sound device, with high precision mouse off and the raw thread's `queue`.
/// Stamps are milliseconds before now.
mod window_mouse {
    use super::*;
    use crate::rawinput::{qpc_now, qpc_ticks_per_ms, RawEvent, RawInput, RawKind};
    use winit::event::{DeviceId, MouseButton};

    fn ago(ms: f64) -> i64 {
        qpc_now() - (ms * qpc_ticks_per_ms()) as i64
    }

    fn raw(button: Button, down: bool, qpc: i64) -> RawEvent {
        RawEvent { qpc, kind: RawKind::Button { button, down, client: [10, 10] } }
    }

    fn live(lazer: bool) -> (App, Box<dyn std::any::Any>) {
        crate::settings::update_live(|s| s.raw_input = false);
        let (mut app, device) = play(lazer);
        app.audio = Rc::new(osu_audio::AudioEngine::new_silent(osu_audio::AudioConfig::default()).unwrap());
        app.clock = app.audio.clock();
        app.audio.play();
        let t0 = Instant::now();
        while app.map_time() < 60.0 {
            assert!(t0.elapsed().as_secs() < 10, "the silent clock does not run");
            std::thread::sleep(std::time::Duration::from_millis(1));
        }
        app.feed.sens.raw_thread_active = true;
        app.feed.feeder.reset();
        app.judge.reset();
        let update = app.map_time() - 50.0;
        app.feed.feeder.frame(app.judge.as_mut(), &app.input, update);
        (app, device)
    }

    fn queue(app: &mut App, events: Vec<RawEvent>) {
        app.feed.raw = Some(RawInput::test_queue(events));
    }

    fn click(app: &mut App, button: MouseButton, down: bool) {
        let state = if down { ElementState::Pressed } else { ElementState::Released };
        app.window_event(WindowEvent::MouseInput { device_id: DeviceId::dummy(), state, button });
    }

    /// Recorded button changes as (left, right).
    fn changes(app: &App) -> Vec<(f64, bool, bool)> {
        let mut out: Vec<(f64, bool, bool)> = Vec::new();
        for f in app.judge.recorded_frames().unwrap() {
            if out.last().map_or(f.left || f.right, |l| (l.1, l.2) != (f.left, f.right)) {
                out.push((f.time, f.left, f.right));
            }
        }
        out
    }

    fn near(a: f64, b: f64) {
        assert!((a - b).abs() < 2.0, "{a} is not {b}");
    }

    #[test]
    fn a_window_click_after_its_raw_report_is_judged_at_the_stamp_and_before_a_later_key() {
        let (mut app, _device) = live(false);
        let (down, key, up) = (ago(30.0), ago(20.0), ago(10.0));
        queue(&mut app, vec![raw(Button::MouseLeft, true, down), raw(Button::X, true, key), raw(Button::MouseLeft, false, up)]);
        app.user_event();
        assert!(!app.input.mouse_left && !app.input.x, "the window decides whether the click counts, and the key waits behind it");
        near(app.waiting_click_time().unwrap(), app.stamp_time(down));
        click(&mut app, MouseButton::Left, true);
        assert!(app.input.mouse_left && app.input.x);
        click(&mut app, MouseButton::Left, false);
        let c = changes(&app);
        assert_eq!(c.iter().map(|c| (c.1, c.2)).collect::<Vec<_>>(), [(true, false), (true, true), (false, true)]);
        for (c, qpc) in c.iter().zip([down, key, up]) {
            near(c.0, app.stamp_time(qpc));
        }
        assert!(app.feed.sens.clicks.waiting.is_none());
        assert_eq!(app.key_overlay.count.iter().sum::<u32>(), 2);
    }

    #[test]
    fn a_window_click_before_its_raw_report_counts_once() {
        let (mut app, _device) = live(false);
        queue(&mut app, vec![]);
        let now = app.map_time();
        click(&mut app, MouseButton::Right, true);
        queue(&mut app, vec![raw(Button::MouseRight, true, qpc_now()), raw(Button::Z, true, qpc_now())]);
        app.user_event();
        assert!(app.input.z && app.feed.sens.clicks.waiting.is_none(), "the late report is not waited for");
        click(&mut app, MouseButton::Right, false);
        queue(&mut app, vec![raw(Button::MouseRight, false, qpc_now())]);
        app.user_event();
        assert!(app.feed.sens.clicks.waiting.is_none() && !app.input.mouse_right);
        let c = changes(&app);
        assert_eq!(c.iter().map(|c| (c.1, c.2)).collect::<Vec<_>>(), [(false, true), (true, true), (true, false)]);
        near(c[0].0, now);
        assert_eq!(app.key_overlay.count.iter().sum::<u32>(), 2);
    }

    #[test]
    fn a_window_click_without_a_raw_report_still_counts() {
        for thread in [true, false] {
            let (mut app, _device) = live(false);
            if thread { queue(&mut app, vec![]) }
            app.feed.sens.raw_thread_active = thread;
            let now = app.map_time();
            click(&mut app, MouseButton::Left, true);
            click(&mut app, MouseButton::Left, false);
            let c = changes(&app);
            assert_eq!(c.len(), 2);
            near(c[0].0, now);
        }
    }

    #[test]
    fn a_raw_click_the_window_never_gets_is_not_judged_and_frees_the_keys() {
        let (mut app, _device) = live(false);
        let key = ago(25.0);
        queue(&mut app, vec![raw(Button::MouseLeft, true, ago(30.0)), raw(Button::Z, true, key), raw(Button::MouseLeft, false, ago(20.0))]);
        app.user_event();
        assert!(!app.input.z);
        app.expire_window_click();
        assert!(app.input.z && !app.input.mouse_left && app.feed.sens.clicks.waiting.is_none());
        near(changes(&app)[0].0, app.stamp_time(key));

        // Not expected at all: outside the window, or with the mouse buttons off.
        let (mut app, _device) = live(false);
        app.feed.mouse_buttons = false;
        queue(&mut app, vec![raw(Button::MouseLeft, true, ago(5.0)), raw(Button::Z, true, ago(4.0))]);
        app.user_event();
        assert!(app.input.z && app.feed.sens.clicks.waiting.is_none());
    }

    #[test]
    fn an_undelivered_or_overlay_click_does_not_lend_its_stamp_to_the_next_one() {
        let (mut app, _device) = live(false);
        let right = ago(20.0);
        queue(&mut app, vec![raw(Button::MouseLeft, true, ago(40.0)), raw(Button::MouseRight, true, right)]);
        click(&mut app, MouseButton::Right, true);
        assert!(app.input.mouse_right && !app.input.mouse_left);
        near(changes(&app)[0].0, app.stamp_time(right));

        let (mut app, _device) = live(false);
        let second = ago(10.0);
        queue(&mut app, vec![raw(Button::MouseLeft, true, ago(40.0)), raw(Button::MouseLeft, false, ago(35.0)), raw(Button::MouseLeft, true, second)]);
        app.window_click_consumed(MouseButton::Left, true);
        app.window_click_consumed(MouseButton::Left, false);
        click(&mut app, MouseButton::Left, true);
        let c = changes(&app);
        assert_eq!(c.len(), 1);
        near(c[0].0, app.stamp_time(second));
    }

    #[test]
    fn a_pause_seek_or_focus_loss_judges_the_waiting_keys_first_and_times_the_click_afterwards() {
        for boundary in [App::toggle_pause as fn(&mut App), |a| a.window_event(WindowEvent::Focused(false)), |a| { a.seek_to(1500.0); }, |a| a.restart(false)] {
            let (mut app, _device) = live(false);
            queue(&mut app, vec![raw(Button::MouseLeft, true, ago(30.0)), raw(Button::Z, true, ago(20.0)), raw(Button::MouseLeft, false, ago(10.0))]);
            app.user_event();
            assert!(app.feed.sens.clicks.waiting.is_some());
            boundary(&mut app);
            assert!(app.feed.sens.clicks.waiting.is_none() && app.feed.raw.as_ref().unwrap().is_empty());
            click(&mut app, MouseButton::Left, true);
            click(&mut app, MouseButton::Left, false);
            assert!(!app.input.mouse_left);
        }
    }

    #[test]
    fn a_window_move_before_a_waiting_click_does_not_push_the_click_later() {
        let (mut app, _device) = live(false);
        app.renderer = Some(pollster::block_on(osu_render::Renderer::new_offscreen(800, 600, Default::default())).unwrap());
        let (down, key) = (ago(30.0), ago(20.0));
        queue(&mut app, vec![raw(Button::MouseLeft, true, down), raw(Button::X, true, key)]);
        app.window_event(WindowEvent::CursorMoved { device_id: DeviceId::dummy(), position: winit::dpi::PhysicalPosition::new(300.0, 200.0) });
        let at = app.input.cursor;
        click(&mut app, MouseButton::Left, true);
        let c = changes(&app);
        near(c[0].0, app.stamp_time(down));
        near(c[1].0, app.stamp_time(key));
        let press = app.judge.recorded_frames().unwrap().into_iter().find(|f| f.left).unwrap();
        assert_eq!([press.x, press.y], at, "the click lands where the window's move put the cursor");
    }

    #[test]
    fn a_frame_between_the_raw_report_and_the_window_click_keeps_both_times() {
        let (mut app, _device) = live(false);
        let (down, key) = (ago(30.0), ago(20.0));
        queue(&mut app, vec![raw(Button::MouseLeft, true, down), raw(Button::X, true, key)]);
        app.frame();
        assert!(app.feed.feeder.fed_to() <= app.stamp_time(down) + 2.0);
        click(&mut app, MouseButton::Left, true);
        let c = changes(&app);
        near(c[0].0, app.stamp_time(down));
        near(c[1].0, app.stamp_time(key));
        app.frame();
        near(app.feed.feeder.fed_to(), app.map_time());
    }

    #[test]
    fn lazer_frame_timing_never_waits_and_takes_keys_before_window_clicks() {
        let (mut app, _device) = live(true);
        let update = app.feed.feeder.fed_to();
        queue(&mut app, vec![raw(Button::MouseRight, true, ago(30.0)), raw(Button::Z, true, ago(20.0))]);
        click(&mut app, MouseButton::Right, true);
        app.user_event();
        app.flush_frame_mouse();
        assert!(app.feed.sens.clicks.waiting.is_none());
        assert_eq!(changes(&app), [(update, true, false), (update, true, true)]);
    }

    #[test]
    fn high_precision_takes_raw_clicks_in_order_and_ignores_the_window_copies() {
        for lazer in [false, true] {
            let (mut app, _device) = live(lazer);
            crate::settings::update_live(|s| s.raw_input = true);
            app.sync_raw_mode();
            let update = app.feed.feeder.fed_to();
            let (down, key) = (ago(30.0), ago(20.0));
            queue(&mut app, vec![raw(Button::MouseRight, true, down), raw(Button::Z, true, key)]);
            click(&mut app, MouseButton::Right, true);
            app.flush_frame_mouse();
            let c = changes(&app);
            if lazer {
                assert_eq!(c, [(update, true, false), (update, true, true)]);
            } else {
                assert_eq!(c.iter().map(|c| (c.1, c.2)).collect::<Vec<_>>(), [(false, true), (true, true)]);
                near(c[0].0, app.stamp_time(down));
                near(c[1].0, app.stamp_time(key));
            }
        }
    }
}
