use super::*;
use crate::skin::Judgement;

const INTRO_CIRCLE_AT_10S: &[u8] = b"osu file format v14\n\n[General]\nAudioFilename: a.mp3\nMode: 0\n\n[Metadata]\nTitle:Test\nArtist:Test\nCreator:Test\nVersion:Normal\n\n[Difficulty]\nHPDrainRate:5\nCircleSize:4\nOverallDifficulty:5\nApproachRate:5\nSliderMultiplier:1.4\nSliderTickRate:1\n\n[HitObjects]\n256,192,10000,1,0,0:0:0:0:\n";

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
    app.pause.flow = PauseFlow::Resuming;
    (app, device)
}

#[test]
fn resume_action_counts_once_in_the_hud_and_never_hits_the_circle_behind_it() {
    for (index, key) in [Button::Z, Button::X, Button::MouseLeft, Button::MouseRight].into_iter().enumerate() {
        let (mut app, _device) = paused_at_target();
        app.feed_events(&[button(key, true), moved()]);
        assert!(!app.pause.flow.waiting() && !app.pause.flow.paused());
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

    /// At 60 Hz VSync the gameplay updates are 4.167 ms apart. Keep the audio clock
    /// running while the window thread is blocked on a frame and cannot deliver input.
    fn before_wait(app: &mut App, qpc: i64, clock: f64) -> f64 {
        crate::fps_view::set_monitor_hz(60.0);
        crate::settings::update_live(|s| s.frame_limit = crate::settings::FrameLimit::VSync);
        app.timing.offsets.extra_ms += clock + 1.0 - app.stamp_time(qpc);
        app.feed.feeder.frame(app.judge.as_mut(), &app.input, clock);
        let step = app.live_step().unwrap();
        assert_eq!(step, 1000.0 / 240.0);
        step
    }

    #[test]
    fn a_surface_wait_cannot_move_a_window_press_across_a_grade_boundary() {
        let _pure = crate::edition::TestPure::start();
        let (mut app, _device) = live(true);
        let down = ago(20.0);
        let step = before_wait(&mut app, down, 1048.0);
        queue(&mut app, vec![raw(Button::MouseLeft, true, down)]);
        app.user_event();
        app.tick_while_waiting();
        app.advance_live(1064.0, step, true);
        click(&mut app, MouseButton::Left, true);
        app.advance_live(1080.0, step, true);
        let hit = app.judge.result(0).unwrap();
        assert_eq!((hit.time_ms, hit.kind), (1048.0, Judgement::Great));
        assert_eq!(changes(&app), [(1048.0, true, false)]);
    }

    #[test]
    fn a_surface_wait_cannot_let_a_raw_key_overtake_an_earlier_window_move() {
        let _pure = crate::edition::TestPure::start();
        let (mut app, _device) = live(true);
        app.input.cursor = [12.0, 12.0];
        let motion = ago(20.0);
        let step = before_wait(&mut app, motion, 1038.0);
        let key = motion + (9.0 * qpc_ticks_per_ms()) as i64;
        assert_eq!(app.judge.field_judge().unwrap().cursor(), osu_core::Vec2::new(12.0, 12.0));
        queue(&mut app, vec![
            RawEvent { qpc: motion, kind: RawKind::Move { client: [40.0, 80.0], delta: Some([1, 1]) } },
            raw(Button::Z, true, key),
        ]);
        app.user_event();
        app.tick_while_waiting();
        app.advance_live(1054.0, step, true);
        // The OS position, not the raw packet's sampled client coordinates, owns the aim.
        app.winit_event(InputKind::Move { cursor: [256.0, 192.0] });
        app.drain_input();
        app.advance_live(1080.0, step, true);
        let hit = app.judge.result(0).expect("the previous update already moved onto the circle");
        assert_eq!(hit.kind, Judgement::Great);
        assert!((hit.time_ms - (1038.0 + 2.0 * step)).abs() < 1e-8);
    }

    #[test]
    fn undelivered_moves_do_not_invent_aim_or_stall_keys_after_the_window_queue_drains() {
        let _pure = crate::edition::TestPure::start();
        let (mut app, _device) = live(true);
        let motion = ago(20.0);
        let step = before_wait(&mut app, motion, 1038.0);
        let key = motion + (9.0 * qpc_ticks_per_ms()) as i64;
        let moved = RawEvent { qpc: motion, kind: RawKind::Move { client: [30.0, 30.0], delta: None } };
        queue(&mut app, vec![moved, moved, raw(Button::Z, true, key)]);
        app.user_event();
        app.expire_window_click();
        app.advance_live(1080.0, step, true);
        assert_eq!(app.input.cursor, [256.0, 192.0]);
        assert!(app.input.z && app.feed.raw.as_ref().unwrap().is_empty());
        assert_eq!(app.judge.result(0).unwrap().kind, Judgement::Great);
    }

    #[test]
    fn a_coalesced_window_move_cannot_aim_a_press_that_preceded_it() {
        let _pure = crate::edition::TestPure::start();
        let (mut app, _device) = live(true);
        app.input.cursor = [12.0, 12.0];
        let motion = ago(22.0);
        let step = before_wait(&mut app, motion, 1038.0);
        let at = |ms| motion + (ms * qpc_ticks_per_ms()) as i64;
        queue(&mut app, vec![
            RawEvent { qpc: motion, kind: RawKind::Move { client: [30.0, 60.0], delta: Some([1, 1]) } },
            raw(Button::Z, true, at(9.0)),
            RawEvent { qpc: at(14.0), kind: RawKind::Move { client: [400.0, 300.0], delta: Some([2, 3]) } },
        ]);
        app.user_event();
        app.tick_while_waiting();
        // Only the final position reaches CursorMoved. The key was already down.
        app.feed.sens.os.note([400.0, 300.0]);
        app.winit_event(InputKind::Move { cursor: [256.0, 192.0] });
        app.drain_input();
        app.advance_live(1080.0, step, true);
        assert!(app.input.z);
        assert_eq!(app.input.cursor, [256.0, 192.0]);
        assert!(app.judge.result(0).is_none());
    }

    /// The raw queue holds surface pixels and the scaled screens' moves do not: the coalesced position must still be found
    /// in the queue, or the key in front of it is judged at an aim it never had.
    #[test]
    fn a_coalesced_window_move_is_matched_in_surface_pixels_under_screen_scaling() {
        let _pure = crate::edition::TestPure::start();
        let (mut app, _device) = live(true);
        app.renderer = Some(pollster::block_on(osu_render::Renderer::new_offscreen(800, 600, Default::default())).unwrap());
        let _view = super::super::resume_tests::ScaledView::set([102.4, 76.8, 595.2, 446.4]);
        app.input.cursor = [12.0, 12.0];
        let motion = ago(22.0);
        let step = before_wait(&mut app, motion, 1038.0);
        let at = |ms| motion + (ms * qpc_ticks_per_ms()) as i64;
        let circle = app.renderer.as_ref().unwrap().playfield_to_screen([256.0, 192.0]);
        let circle = [(circle[0] + 102.4).round(), (circle[1] + 76.8).round()];
        queue(&mut app, vec![
            RawEvent { qpc: motion, kind: RawKind::Move { client: [130.0, 100.0], delta: Some([1, 1]) } },
            raw(Button::Z, true, at(9.0)),
            RawEvent { qpc: at(14.0), kind: RawKind::Move { client: circle, delta: Some([2, 3]) } },
        ]);
        app.user_event();
        super::super::resume_tests::window_move(&mut app, circle.map(f64::from));
        app.drain_input();
        app.advance_live(1080.0, step, true);
        assert!(app.input.z);
        assert!((app.input.cursor[0] - 256.0).abs() < 1.0 && (app.input.cursor[1] - 192.0).abs() < 1.0, "{:?}", app.input.cursor);
        assert!(app.judge.result(0).is_none(), "the key came before the cursor reached the circle");
    }

    #[test]
    fn delayed_window_clicks_in_one_live_update_still_follow_the_keyboard() {
        let _pure = crate::edition::TestPure::start();
        let (mut app, _device) = live(true);
        let down = ago(20.0);
        let step = before_wait(&mut app, down, 1048.0);
        let later = down + (0.5 * qpc_ticks_per_ms()) as i64;
        queue(&mut app, vec![
            RawEvent { qpc: down, kind: RawKind::Move { client: [10.0, 10.0], delta: Some([0, 0]) } },
            raw(Button::MouseRight, true, down), raw(Button::Z, true, later), raw(Button::MouseRight, false, later),
        ]);
        app.user_event();
        app.tick_while_waiting();
        click(&mut app, MouseButton::Right, true);
        click(&mut app, MouseButton::Right, false);
        app.advance_live(1080.0, step, true);
        assert_eq!(changes(&app), [(1048.0, true, false), (1048.0, true, true), (1048.0, true, false)]);
        assert!(app.feed.sens.clicks.waiting.is_none());
    }

    #[test]
    fn event_time_keys_use_the_window_move_before_them_even_across_a_frame() {
        let centre = [256.0, 192.0];
        let outside = [64.0, 32.0];
        for pure in [false, true] {
            let _pure = pure.then(crate::edition::TestPure::start);
            for entering in [true, false] {
                let (mut app, _device) = live(false);
                let (from, to) = if entering { (outside, centre) } else { (centre, outside) };
                app.input.cursor = from;
                app.feed.mouse_buttons = false;
                let key = ago(20.0);
                let motion = key - (3.0 * qpc_ticks_per_ms()) as i64;
                app.timing.offsets.extra_ms += 1048.0 - app.stamp_time(key);
                app.feed.feeder.frame(app.judge.as_mut(), &app.input, 1040.0);
                // A draw can run after the raw thread saw the move and tap, but before
                // CursorMoved delivers the authoritative position. Only the stamp is raw.
                queue(&mut app, vec![
                    RawEvent { qpc: motion, kind: RawKind::Move { client: [10.0, 20.0], delta: None } },
                    raw(Button::Z, true, key),
                ]);
                app.user_event();
                app.frame();
                app.winit_event(InputKind::Move { cursor: to });
                let press = app.judge.recorded_frames().unwrap().into_iter().find(|f| f.left).unwrap();
                assert_eq!([press.x, press.y], to, "pure={pure}, entering={entering}");
                near(press.time, app.stamp_time(key));
                assert_eq!(app.judge.result(0).map(|r| r.kind), entering.then_some(Judgement::Great));
                assert_eq!(app.key_overlay.count, [1, 0, 0, 0]);
            }
        }
    }

    #[test]
    fn a_pending_move_keeps_the_next_recording_sample_across_a_draw() {
        let (mut app, _device) = live(false);
        let motion = ago(20.0);
        app.timing.offsets.extra_ms += 1045.0 - app.stamp_time(motion);
        app.input.cursor = [64.0, 32.0];
        app.feed.feeder.frame(app.judge.as_mut(), &app.input, 1000.0);
        queue(&mut app, vec![RawEvent { qpc: motion, kind: RawKind::Move { client: [10.0, 20.0], delta: None } }]);
        app.user_event();
        app.frame();
        assert!(app.pending_window_time().is_some());
        let to = [256.0, 192.0];
        app.winit_event(InputKind::Move { cursor: to });
        let frames = app.judge.recorded_frames().unwrap();
        let last = frames.last().unwrap();
        assert_eq!([last.x, last.y], to);
        near(last.time, app.stamp_time(motion));
    }

    #[test]
    fn an_undelivered_window_move_cannot_steal_a_tap_or_aim_it_at_a_later_position() {
        for coalesced in [false, true] {
            let (mut app, _device) = live(false);
            let key = ago(20.0);
            let at = |ms| key + (ms * qpc_ticks_per_ms()) as i64;
            app.timing.offsets.extra_ms += 1048.0 - app.stamp_time(key);
            app.feed.feeder.frame(app.judge.as_mut(), &app.input, 1040.0);
            queue(&mut app, vec![
                RawEvent { qpc: at(-3.0), kind: RawKind::Move { client: [10.0, 20.0], delta: Some([1, 1]) } },
                raw(Button::Z, true, key),
                RawEvent { qpc: at(2.0), kind: RawKind::Move { client: [120.0, 120.0], delta: Some([2, 1]) } },
                raw(Button::Z, false, at(5.0)),
            ]);
            app.user_event();
            app.frame();
            assert!(app.judge.result(0).is_none());
            if coalesced {
                app.feed.sens.os.note([120.0, 120.0]);
                app.winit_event(InputKind::Move { cursor: [64.0, 32.0] });
            }
            app.expire_window_click();
            assert_eq!(app.input.cursor, if coalesced { [64.0, 32.0] } else { [256.0, 192.0] });
            assert_eq!(app.judge.result(0).unwrap().kind, Judgement::Great);
            let c = changes(&app);
            assert_eq!(c.iter().map(|c| (c.1, c.2)).collect::<Vec<_>>(), [(true, false), (false, false)]);
            near(c[0].0, app.stamp_time(key));
            near(c[1].0, app.stamp_time(at(5.0)));
            assert!(!app.input.z && app.pending_window_time().is_none());
        }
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
    fn completed_pause_hold_drains_a_queued_press_before_pausing() {
        let (mut app, _device) = live(false);
        let key = ago(20.0);
        let stamp = app.stamp_time(key);
        app.holds.pause.press(app.clock_ms() - 5000.0, crate::settings::hold_delay());
        queue(&mut app, vec![raw(Button::Z, true, key)]);
        app.frame_at(None);
        assert!(app.pause.flow.paused());
        let recorded = changes(&app);
        assert!(recorded.first().is_some_and(|f| f.1), "missing queued press: {recorded:?}");
        near(recorded[0].0, stamp);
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
        app.stats.trace = Some(super::super::input_trace::InputTrace::new(&app.audio, 0.0));
        let update = app.feed.feeder.fed_to();
        queue(&mut app, vec![raw(Button::MouseRight, true, ago(30.0)), raw(Button::Z, true, ago(20.0))]);
        click(&mut app, MouseButton::Right, true);
        app.user_event();
        app.flush_frame_mouse();
        assert!(app.feed.sens.clicks.waiting.is_none());
        assert_eq!(changes(&app), [(update, true, false), (update, true, true)]);
        assert_eq!(app.stats.raw_buttons, 1);
        let trace = app.stats.trace.as_ref().unwrap().export(&app.audio, app.feed.qpc);
        assert_eq!(trace["events"][0]["source"], "Raw");
        assert_eq!(trace["events"][1]["source"], "Winit");
    }

    #[test]
    fn focus_loss_judges_queued_raw_keys_behind_a_waiting_window_click_in_both_timing_modes() {
        for lazer in [false, true] {
            let _pure = lazer.then(crate::edition::TestPure::start);
            let (mut app, _device) = live(lazer);
            let anchor = qpc_now();
            app.timing.offsets.extra_ms += 1048.0 - app.stamp_time(anchor);
            let back = |ms| anchor - (ms * qpc_ticks_per_ms()) as i64;
            queue(&mut app, vec![
                raw(Button::MouseLeft, true, back(40.0)),
                raw(Button::Z, true, back(30.0)),
                raw(Button::MouseLeft, false, back(10.0)),
            ]);
            app.user_event();
            assert!(app.feed.sens.clicks.waiting.is_some() && !app.feed.raw.as_ref().unwrap().is_empty());
            if lazer {
                let step = app.live_step().unwrap();
                app.tick_while_waiting();
                app.advance_live(1080.0, step, true);
                assert!(app.judge.result(0).is_none(), "the waiting window click holds live updates at its stamp");
            }
            app.window_event(WindowEvent::Focused(false));
            assert!(app.feed.sens.clicks.waiting.is_none() && app.feed.raw.as_ref().unwrap().is_empty());
            assert_eq!(app.judge.result(0).map(|h| h.kind), Some(Judgement::Great), "the key before focus loss still counts (lazer={lazer})");
            assert!(app.pause.flow.paused(), "focus loss pauses after judging the queued reports (lazer={lazer})");
        }
    }

    #[test]
    fn focus_regain_after_a_deferred_pause_became_due_still_pauses() {
        for lazer in [false, true] {
            let _pure = lazer.then(crate::edition::TestPure::start);
            let (mut app, _device) = super::super::resume_tests::test_app_with_map(super::INTRO_CIRCLE_AT_10S);
            app.args.lazer_input_timing = lazer;
            app.entry.practice.holding = false;
            app.feed.feeder.frame(app.judge.as_mut(), &app.input, 0.0);
            assert!(app.in_break());
            app.window_event(WindowEvent::Focused(false));
            assert!(!app.pause.flow.paused() && app.pause.flow.focus_pending());
            app.seek_to(9_000.0);
            assert!(!app.in_break());
            app.window_event(WindowEvent::Focused(true));
            assert!(app.pause.flow.paused(), "a deferred pause that became due while unfocused survives regain (lazer={lazer})");
            assert!(!app.pause.flow.focus_pending());
        }
    }

    #[test]
    fn a_live_update_stall_pauses_a_deferred_focus_loss_when_the_break_ends() {
        let _pure = crate::edition::TestPure::start();
        let (mut app, _device) = super::super::resume_tests::test_app_with_map(super::INTRO_CIRCLE_AT_10S);
        crate::settings::update_live(|s| s.frame_limit = crate::settings::FrameLimit::VSync);
        crate::fps_view::set_monitor_hz(60.0);
        app.args.lazer_input_timing = true;
        app.entry.practice.holding = false;
        app.feed.feeder.frame(app.judge.as_mut(), &app.input, 0.0);
        assert!(app.in_break() && app.live_step().is_some());
        app.window_event(WindowEvent::Focused(false));
        assert!(!app.pause.flow.paused() && app.pause.flow.focus_pending());
        app.timing.offsets.extra_ms += 9_000.0;
        assert!(!app.in_break());
        assert!(app.tick_while_waiting().is_none(), "the due pause stops the live wait");
        assert!(app.pause.flow.paused(), "a live update stall still pauses when the break ends while unfocused");
        assert!(!app.pause.flow.focus_pending());
        assert!(app.feed.feeder.fed_to() < 8_000.0, "no gameplay update runs past the break-end pause");
    }

    #[test]
    fn focus_regain_does_not_judge_a_queued_raw_report_after_a_due_pause() {
        for lazer in [false, true] {
            let _pure = lazer.then(crate::edition::TestPure::start);
            let (mut app, _device) = super::super::resume_tests::test_app_with_map(super::INTRO_CIRCLE_AT_10S);
            app.args.lazer_input_timing = lazer;
            app.entry.practice.holding = false;
            app.input.seed_pointer([256.0, 192.0]);
            app.feed.feeder.frame(app.judge.as_mut(), &app.input, 0.0);
            app.window_event(WindowEvent::Focused(false));
            assert!(!app.pause.flow.paused() && app.pause.flow.focus_pending());
            let qpc = qpc_now();
            app.timing.offsets.extra_ms += 10_000.0 - app.stamp_time(qpc);
            assert!(!app.in_break());
            queue(&mut app, vec![raw(Button::Z, true, qpc)]);
            app.window_event(WindowEvent::Focused(true));
            assert!(app.pause.flow.paused(), "regain keeps the due focus-loss pause (lazer={lazer})");
            assert!(app.judge.result(0).is_none(), "the queued report after regain is not judged once the pause is due (lazer={lazer})");
        }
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

// Reuse play() at OD5, first circle at 1000 ms, previous update at 1048.75 ms.
// lazer: SDLGameHost.cs CreateAvailableInputHandlers, InputManager.cs GetPendingInputs,
// DrawableHitObject.cs UpdateResult, OsuHitWindows.cs SetDifficulty.
#[test]
fn same_grade_window_isolates_aim_when_crossing_the_circle() {
    let centre = [256.0, 192.0];
    let outside = [64.0, 32.0];
    for frame_clock in [false, true] {
        for entering in [false, true] {
            for split in [false, true] {
                let (mut app, _device) = play(frame_clock);
                let (from, to) = if entering {
                    (outside, centre)
                } else {
                    (centre, outside)
                };
                // Establish the earlier aim in a separate update, before the tested batch.
                app.feed_events(&[TimedInput {
                    time_ms: 1048.8125,
                    kind: InputKind::Move { cursor: from },
                    stamp_qpc: 0,
                }]);
                app.flush_frame_mouse();
                app.feed
                    .feeder
                    .frame(app.judge.as_mut(), &app.input, 1048.875);
                let events = [
                    TimedInput {
                        time_ms: 1049.0,
                        kind: InputKind::Move { cursor: to },
                        stamp_qpc: 0,
                    },
                    TimedInput {
                        time_ms: 1049.25,
                        ..button(Button::Z, true)
                    },
                ];
                for part in events.chunks(if split { 1 } else { 2 }) {
                    app.feed_events(part);
                }
                app.flush_frame_mouse();
                let expected_aim = if frame_clock { from } else { to };
                let frames = app.judge.recorded_frames().unwrap();
                let press = frames.iter().find(|f| f.left).unwrap();
                assert_eq!([press.x, press.y], expected_aim);
                assert_eq!(press.time, if frame_clock { 1048.875 } else { 1049.25 });
                assert_eq!(
                    app.judge.result(0).map(|h| h.kind),
                    (expected_aim == centre).then_some(Judgement::Great)
                );
                assert_eq!(app.input.cursor, to);
            }
        }
    }
}

#[test]
fn stationary_aim_isolates_the_inclusive_great_boundary() {
    for frame_clock in [false, true] {
        for stamp in [1049.375, 1049.5, 1049.625] {
            let (mut app, _device) = play(frame_clock);
            app.feed_events(&[TimedInput {
                time_ms: stamp,
                ..button(Button::Z, true)
            }]);
            app.flush_frame_mouse();
            let t = if frame_clock { 1048.75 } else { stamp };
            let hit = app.judge.result(0).unwrap();
            assert_eq!(hit.time_ms, t);
            assert_eq!(
                hit.kind,
                if t <= 1049.5 {
                    Judgement::Great
                } else {
                    Judgement::Ok
                }
            );
        }
    }
}

// lazer: SliderInputManager.OnMouseMove stores the latest position. Update checks the
// resulting action set and aim together, after all the input handlers have run.
fn slider_batch(swap_keys: bool, finish_held: bool, strict: bool) {
    let mut mods = Mods::none();
    mods.assist.strict_tracking = strict;
    let (mut app, _device) = super::resume_tests::test_app_with_mods(
        b"osu file format v14\n[General]\nMode:0\n[Difficulty]\nCircleSize:4\nOverallDifficulty:5\nSliderMultiplier:1.4\nSliderTickRate:1\n[TimingPoints]\n0,600,4,2,0,100,1,0\n[HitObjects]\n100,192,1000,2,0,L|240:192,1,140\n",
        mods,
    );
    app.args.lazer_input_timing = true;
    app.entry.practice.holding = false;
    app.input.seed_pointer([100.0, 192.0]);
    app.feed.feeder.frame(app.judge.as_mut(), &app.input, 500.0);
    app.feed.feeder.frame(app.judge.as_mut(), &app.input, 1000.0);
    let key = |button, down| TimedInput { time_ms: 1100.2, kind: InputKind::Button { button, down }, stamp_qpc: 0 };
    app.feed_events(&[TimedInput { time_ms: 1000.2, ..key(Button::Z, true) }]);
    assert_eq!(app.judge.result(0).unwrap().kind, Judgement::Great);
    app.feed.feeder.frame(app.judge.as_mut(), &app.input, 1001.0);
    // Two radii away keeps a hold, but can't recover a lost one.
    let r = app.judge.field_judge().unwrap().map().objects[0].radius() as f32;
    let aim = TimedInput { time_ms: 1099.5, kind: InputKind::Move { cursor: [123.0, 192.0 + 2.0 * r] }, stamp_qpc: 0 };
    app.feed_events(&[aim]);
    app.flush_frame_mouse();
    app.feed.feeder.frame(app.judge.as_mut(), &app.input, 1100.0);
    assert_eq!(app.judge.field_judge().unwrap().slider_tracking(0), Some(true));
    if swap_keys {
        app.feed_events(&[key(Button::Z, false)]);
        if finish_held {
            app.feed_events(&[key(Button::X, true)]);
        }
    } else {
        app.feed_events(&[TimedInput { time_ms: 1100.1, ..moved() }]);
        if finish_held {
            app.feed_events(&[TimedInput { time_ms: 1100.3, ..aim }]);
        }
    }
    app.flush_frame_mouse();
    app.feed.feeder.frame(app.judge.as_mut(), &app.input, 1101.0);
    assert_eq!(app.judge.field_judge().unwrap().slider_tracking(0), Some(finish_held));
    if strict {
        use osu_judge::{HitResult, NestedKind};
        // The slider tail is force-missed on a real break, even if we recover before the end.
        let tail = |a: &App| a.judge.played_judgements().iter()
            .find(|j| j.nested == Some(NestedKind::Tail)).map(|j| j.result);
        // lazer: DrawableSlider.Update copies the previous child update's tracking state.
        assert_eq!(tail(&app), None);
        for at in 1102..=1601 {
            let cursor = [100.0 + (at - 1000) as f32 * 140.0 / 600.0, 192.0];
            app.feed_events(&[TimedInput { time_ms: at as f64 - 0.1, kind: InputKind::Move { cursor }, stamp_qpc: 0 }]);
            app.flush_frame_mouse();
            app.feed.feeder.frame(app.judge.as_mut(), &app.input, at as f64);
            if at == 1102 {
                assert_eq!(tail(&app), (!finish_held).then_some(HitResult::LargeTickMiss));
            }
        }
        assert_eq!(tail(&app), Some(if finish_held { HitResult::SliderTailHit } else { HitResult::LargeTickMiss }));
    }
}

#[test]
fn swapping_keys_in_one_update_does_not_drop_a_slider() {
    slider_batch(true, true, false);
    slider_batch(true, false, false);
}

#[test]
fn a_pointer_excursion_in_one_update_does_not_drop_a_slider() {
    slider_batch(false, true, false);
    slider_batch(false, false, false);
}

#[test]
fn strict_tracking_misses_the_tail_only_if_a_batch_ends_out_of_tracking() {
    for swap in [true, false] {
        for held in [true, false] {
            slider_batch(swap, held, true);
        }
    }
}

// lazer: GameHost.updateFrameSyncMode, InputManager.Update, FrameStabilityContainer.UpdateSubTree.
// At 60 Hz VSync and 2x draw limits both run gameplay at 240 Hz. Deliver the same reports
// individually or as one drain after a slow present. The key belongs to the second update.
#[test]
fn pure_uses_the_previous_gameplay_update_even_when_drawing_stalls() {
    use crate::settings::FrameLimit;
    let _pure = crate::edition::TestPure::start();
    crate::fps_view::set_monitor_hz(60.0);
    for limit in [FrameLimit::VSync, FrameLimit::Limit2x] {
        crate::settings::update_live(|s| s.frame_limit = limit);
        for rate in [0.75, 1.0, 1.5] {
            for stalled in [false, true] {
                let (mut app, _device) = play(true);
                app.rate = rate;
                let start = app.feed.feeder.fed_to();
                let step = app.live_step().unwrap();
                assert_eq!(step, 1000.0 * rate / 240.0);
                let reports = [
                    TimedInput { time_ms: start + rate, ..moved() },
                    TimedInput { time_ms: start + rate * 5.0, ..button(Button::Z, true) },
                    TimedInput { time_ms: start + rate * 6.0, ..button(Button::Z, false) },
                ];
                if stalled {
                    app.feed_events(&reports);
                } else {
                    app.feed_events(&reports[..1]);
                    app.advance_live(start + step, step, true);
                    app.feed_events(&reports[1..]);
                }
                app.advance_live(start + 40.0 * rate, step, true);
                assert!(app.judge.result(0).is_none());
                let frames = app.judge.recorded_frames().unwrap();
                let down = frames.iter().find(|f| f.left).unwrap();
                assert_eq!((down.time, down.x, down.y), (start + step, 64.0, 32.0));
                assert!(!app.input.z);
            }
        }
    }
}

#[test]
fn pure_clock_does_not_round_a_press_to_the_draw_or_the_next_update() {
    let _pure = crate::edition::TestPure::start();
    crate::settings::update_live(|s| s.frame_limit = crate::settings::FrameLimit::Unlimited);
    for (delay, assigned, grade) in [(1.0, 1048.75, Judgement::Great), (1.125, 1049.75, Judgement::Ok)] {
        let (mut app, _device) = play(true);
        let start = app.feed.feeder.fed_to();
        let step = app.live_step().unwrap();
        assert_eq!(step, 1.0);
        app.advance_live(start + 0.5, step, true);
        assert_eq!(app.feed.feeder.fed_to(), start);
        app.feed_events(&[TimedInput { time_ms: start + delay, ..button(Button::Z, true) }]);
        app.advance_live(start + 16.0, step, true);
        let head = app.judge.result(0).unwrap();
        assert_eq!((head.time_ms, head.kind), (assigned, grade));
    }
}

#[test]
fn live_clock_is_isolated_from_practice_replay_pause_and_non_play_screens() {
    let (mut app, _device) = play(true);
    assert!(app.live_step().is_none());
    let _pure = crate::edition::TestPure::start();
    assert!(app.live_step().is_some());
    app.pause.flow = PauseFlow::Paused;
    assert!(app.live_step().is_none());
    app.pause.flow = PauseFlow::Playing;
    app.args.lazer_input_timing = false;
    assert!(app.live_step().is_none());
    app.args.lazer_input_timing = true;
    app.screen = PlayPhase::Results;
    assert!(app.live_step().is_none());
    app.watch_result();
    assert!(app.watching_replay());
    assert!(app.live_step().is_none());
}

#[test]
fn watching_a_result_in_pure_keeps_lazer_replay_frames_without_practice_analysis() {
    for pure in [false, true] {
        let _edition = pure.then(crate::edition::TestPure::start);
        let (mut app, _device) = play(true);
        app.feed_events(&[button(Button::Z, true)]);
        app.flush_frame_mouse();
        let recorded = app.judge.recorded_frames().unwrap();
        let press = recorded.iter().find(|f| f.left).unwrap();
        app.screen = PlayPhase::Results;
        app.watch_result();
        assert!(app.watching_replay());
        let replay = app.watch.replay.as_mut().unwrap();
        // The built-in lazer ReplayAnalysisOverlay and the replay stepper both need the input.
        assert_eq!(replay.analysis_frames().len(), recorded.len());
        let frame = std::iter::from_fn(|| replay.take_until(1100.0)).find(|f| f.left).unwrap();
        assert_eq!((frame.time, frame.x, frame.y), (press.time, press.x, press.y));
        assert_eq!(app.watch.stats.analyses(), u32::from(!pure));
        assert_eq!(app.watch.stats.generation() == 0, pure);
    }
}

#[test]
fn diagnostics_preserve_live_clock_after_a_stall_and_skip_unpresented_frames() {
    let _pure = crate::edition::TestPure::start();
    crate::settings::update_live(|s| s.frame_limit = crate::settings::FrameLimit::Unlimited);
    let (mut app, _device) = play(true);
    assert!(app.diag_record("play").get("input_trace").is_none());
    app.stats.trace = Some(super::input_trace::InputTrace::new(&app.audio, 1000.0));
    let start = app.feed.feeder.fed_to();
    app.feed_from(&[button(Button::Z, true)], probe::Path::Winit);
    app.advance_live(start + 102.0, app.live_step().unwrap(), true);
    let trace = app.stats.trace.as_mut().unwrap();
    trace.submitted(10, None, None);
    trace.submitted(11, Some(400), Some(500));
    app.over = true;
    let diag = app.diag_record("quit");
    let t = &diag["input_trace"];
    assert_eq!(t["events"][0]["next_frame"], 10);
    assert!(t["events"][0]["present_return_ms"].is_null());
    assert_eq!(t["events"][0]["source"], "Winit");
    assert_eq!(t["last_step_map_ms"], 1.0);
    assert_eq!(t["live_updates"], 67);
    assert_eq!(t["coalesced_ticks"], 35);
    assert_eq!(t["pending"], 0);
}

#[test]
fn frame_motion_latency_starts_when_a_real_report_reaches_the_drawn_cursor() {
    for lazer in [true, false] {
        let (mut app, _device) = play(lazer);
        let key = TimedInput { stamp_qpc: 12, ..button(Button::Z, true) };
        let motion = TimedInput { stamp_qpc: 13, ..moved() };
        app.feed_events(&[TimedInput { time_ms: key.time_ms, stamp_qpc: 12, ..moved() }, key]);
        app.flush_frame_mouse();
        assert!(app.stats.pending_motion.is_none());
        app.feed_events(&[motion]);
        assert_eq!(app.stats.pending_motion.is_none(), lazer);
        app.flush_frame_mouse();
        assert_eq!(app.stats.pending_motion, Some(13));
    }
}

#[cfg(windows)]
#[test]
fn a_raw_press_can_be_followed_to_judgement_fake_mixer_and_next_presentation() {
    use crate::sounds::plan::{self, Layers, PlanSettings, Resolved, Layer, Outcome};
    struct Samples;
    impl Layers for Samples {
        fn hit(&self, sample: &osu_core::HitSample) -> Result<Resolved, String> {
            self.plain(sample.name.as_str())
        }
        fn plain(&self, name: &str) -> Result<Resolved, String> {
            let data = crate::wav_bytes(1, 48_000, 32, &0.2_f32.to_le_bytes().repeat(2400));
            Ok(Resolved { outcome: Outcome::Found(Layer::Skin), lookup: name.into(), file: Some((name.into(), data)) })
        }
    }
    let (mut app, mut device) = play(true);
    let dev = device.downcast_mut::<osu_audio::FakeAudioDevice>().unwrap();
    // Exercise the same zero master gain as --mute. Mixing must still publish timing,
    // and no signal may reach even this simulated output.
    crate::track_fx::set_volumes(&app.audio, &app.sound.settings.muted());
    let map = Arc::clone(&app.pf.map);
    let plan = Arc::new(plan::build(&map, &Samples, PlanSettings {
        hitsound: 1.0, effect: 1.0, positional: 0.0, always_play_first_combo_break: true,
    }).unwrap());
    let (player, report) = SoundPlayer::load(&app.audio, Arc::clone(&plan)).unwrap();
    assert!(report.undecodable.is_empty());
    app.sound.player = Some(player);
    app.judge = Box::new(PlayMode::new(map).with_sounds(plan));
    app.feed.feeder.frame(app.judge.as_mut(), &app.input, 1048.75);
    dev.step();
    app.stats.trace = Some(super::input_trace::InputTrace::new(&app.audio, 1000.0));
    let stamp = rawinput::qpc_now() - rawinput::qpc_ticks_per_ms() as i64;
    app.feed_from(&[TimedInput { stamp_qpc: stamp, ..button(Button::Z, true) }], probe::Path::Raw);
    let pending = app.stats.trace.as_ref().unwrap().export(&app.audio, app.feed.qpc);
    assert_eq!(pending["pending"], 1);
    assert!(pending["events"][0]["present_return_ms"].is_null());
    let output = dev.step();
    assert!(!output.is_empty() && output.iter().all(|&v| v == 0.0));
    let trace = app.stats.trace.as_mut().unwrap();
    trace.submitted(71, Some(rawinput::qpc_now()), Some(rawinput::qpc_now()));
    let output = trace.export(&app.audio, app.feed.qpc);
    let e = &output["events"][0];
    assert_eq!(e["source"], "Raw");
    assert_eq!(e["kind"], "Z_down");
    assert_eq!(e["assigned_map_ms"], 1048.75);
    assert_eq!(e["report_map_ms"], 1051.25);
    assert_eq!(e["dispatch_results"][0]["grade"], "Great");
    assert_eq!(e["dispatch_results"][0]["offset_ms"], 48.75);
    assert_eq!(e["next_frame"], 71);
    assert_eq!(output["unmatched_sounds"], 0);
    let sound = &e["mixed_sounds"][0];
    let judge = e["judged_ms"].as_f64().unwrap();
    let queued = sound["queued_ms"].as_f64().unwrap();
    let mix = sound["mix_ms"].as_f64().unwrap();
    let render = e["render_start_ms"].as_f64().unwrap();
    let present = e["present_return_ms"].as_f64().unwrap();
    assert!(0.0 <= judge && judge <= queued && queued <= mix && mix <= render && render <= present);
    assert_eq!(output["pending"], 0);
}

struct TimingPropertyRng(u64);

impl TimingPropertyRng {
    fn new(seed: u64) -> Self {
        Self((seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) ^ 0x94D0_49BB_1331_11EB) | 1)
    }

    fn next(&mut self) -> u64 {
        let mut x = self.0;
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        self.0 = x;
        x
    }

    fn below(&mut self, n: usize) -> usize {
        (self.next() % n as u64) as usize
    }
}

const PROP_ON: [f32; 2] = [256.0, 192.0];
const PROP_OFF: [f32; 2] = [64.0, 32.0];

#[derive(Clone, Copy)]
struct EventTimingModel {
    cursor: [f32; 2],
    mouse_seen: bool,
    z: bool,
    x: bool,
    ml: bool,
    mr: bool,
    hit: Option<f64>,
    fed_to: f64,
}

impl EventTimingModel {
    fn seeded() -> Self {
        Self { cursor: PROP_ON, mouse_seen: true, z: false, x: false, ml: false, mr: false, hit: None, fed_to: 1048.75 }
    }

    fn apply(&mut self, ev: &TimedInput) {
        let t = ev.time_ms.max(self.fed_to);
        match ev.kind {
            InputKind::Move { cursor } => {
                if !self.mouse_seen || self.cursor != cursor {
                    self.cursor = cursor;
                    self.mouse_seen = true;
                    self.fed_to = t;
                }
            }
            InputKind::Button { button, down } => {
                let old = match button {
                    Button::Z => self.z,
                    Button::X => self.x,
                    Button::MouseLeft => self.ml,
                    Button::MouseRight => self.mr,
                };
                if old == down {
                    return;
                }
                let before_left = self.z || self.ml;
                let before_right = self.x || self.mr;
                match button {
                    Button::Z => self.z = down,
                    Button::X => self.x = down,
                    Button::MouseLeft => self.ml = down,
                    Button::MouseRight => self.mr = down,
                }
                let after_left = self.z || self.ml;
                let after_right = self.x || self.mr;
                if self.hit.is_none() && self.cursor == PROP_ON && ((!before_left && after_left) || (!before_right && after_right)) {
                    self.hit = Some(t);
                }
                self.fed_to = t;
            }
        }
    }
}

type EventTimingResult = (Option<(Judgement, f64, bool)>, [bool; 4], [f32; 2], f64);

fn run_event_timing_case(events: &[TimedInput], chunks: &[usize]) -> EventTimingResult {
    let (mut app, _device) = play(false);
    app.feed.mouse_buttons = true;
    let mut start = 0;
    for &len in chunks {
        let end = (start + len).min(events.len());
        app.feed_events(&events[start..end]);
        start = end;
    }
    if start < events.len() {
        app.feed_events(&events[start..]);
    }
    let result = app.judge.result(0).map(|r| (r.kind, r.time_ms, r.skipped));
    let inputs = [app.input.z, app.input.x, app.input.mouse_left, app.input.mouse_right];
    (result, inputs, app.input.cursor, app.feed.feeder.fed_to())
}

/// lazer: InputManager.cs GetPendingInputs and Update apply each accepted report in arrival order; an event
/// that arrives late at the feeder is judged no earlier than the clock already reached. Generated event-time
/// streams with moves and cross-binding presses must match an independent state model in any arrival order and
/// any batch split.
#[test]
fn generated_event_timing_streams_match_the_state_model_in_any_order_and_batch_split() {
    let _pure = crate::edition::TestPure::start();
    for seed in 1..=16u64 {
        let mut rng = TimingPropertyRng::new(seed);
        let mut slots: Vec<usize> = (0..13).collect();
        for i in (1..slots.len()).rev() {
            let j = rng.below(i + 1);
            slots.swap(i, j);
        }
        let count = 5 + rng.below(6);
        slots.truncate(count);
        slots.sort_unstable();
        let mut events = Vec::with_capacity(count);
        for &slot in &slots {
            let time_ms = 1040.0 + slot as f64 * 0.75;
            let kind = if rng.below(3) == 0 {
                let cursor = if rng.below(2) == 0 { PROP_ON } else { PROP_OFF };
                InputKind::Move { cursor }
            } else {
                let button = [Button::Z, Button::X, Button::MouseLeft, Button::MouseRight][rng.below(4)];
                let down = rng.below(2) == 0;
                InputKind::Button { button, down }
            };
            events.push(TimedInput { time_ms, kind, stamp_qpc: 0 });
        }
        let mut reversed = events.clone();
        reversed.reverse();
        let mut shuffled = events.clone();
        for i in (1..shuffled.len()).rev() {
            let j = rng.below(i + 1);
            shuffled.swap(i, j);
        }
        for (order_index, order) in [events.clone(), reversed, shuffled].iter().enumerate() {
            let mut expected = EventTimingModel::seeded();
            for ev in order {
                expected.apply(ev);
            }
            let expected_result = expected.hit.map(|t| (Judgement::Great, t, false));
            let mut chunkings = vec![vec![order.len()], vec![1; order.len()]];
            let mut random_chunks = Vec::new();
            let mut remaining = order.len();
            while remaining > 0 {
                let take = 1 + rng.below(remaining.min(4));
                random_chunks.push(take);
                remaining -= take;
            }
            chunkings.push(random_chunks);
            let mut signatures = Vec::new();
            for chunks in chunkings {
                let ctx = format!("seed {seed} order {order_index} chunks {chunks:?}");
                let got = run_event_timing_case(order, &chunks);
                assert_eq!(got.0, expected_result, "{ctx}: result");
                assert_eq!(got.1, [expected.z, expected.x, expected.ml, expected.mr], "{ctx}: input state");
                assert_eq!(got.2, expected.cursor, "{ctx}: cursor");
                assert!((got.3 - expected.fed_to).abs() < 1e-9, "{ctx}: fed_to {} vs {}", got.3, expected.fed_to);
                signatures.push((got.0, got.1, got.2, got.3.to_bits()));
            }
            for signature in &signatures[1..] {
                assert_eq!(signature, &signatures[0], "seed {seed} order {order_index}: batch split changes the outcome");
            }
        }
    }
}

#[derive(Clone)]
struct FrameTimingModel {
    cursor: [f32; 2],
    z: bool,
    x: bool,
    ml: bool,
    mr: bool,
    hit: bool,
    frames: Vec<(f64, f32, f32, bool, bool)>,
}

impl FrameTimingModel {
    fn new() -> Self {
        Self { cursor: PROP_ON, z: false, x: false, ml: false, mr: false, hit: false, frames: vec![(1048.75, PROP_ON[0], PROP_ON[1], false, false)] }
    }

    fn apply(&mut self, ev: &TimedInput) {
        match ev.kind {
            InputKind::Move { cursor } => self.cursor = cursor,
            InputKind::Button { button, down } => {
                let old = match button {
                    Button::Z => self.z,
                    Button::X => self.x,
                    Button::MouseLeft => self.ml,
                    Button::MouseRight => self.mr,
                };
                if old == down {
                    return;
                }
                let before_left = self.z || self.ml;
                let before_right = self.x || self.mr;
                match button {
                    Button::Z => self.z = down,
                    Button::X => self.x = down,
                    Button::MouseLeft => self.ml = down,
                    Button::MouseRight => self.mr = down,
                }
                let after_left = self.z || self.ml;
                let after_right = self.x || self.mr;
                if !self.hit && self.cursor == PROP_ON && ((!before_left && after_left) || (!before_right && after_right)) {
                    self.hit = true;
                }
                if (after_left, after_right) != (before_left, before_right) {
                    self.frames.push((1048.75, self.cursor[0], self.cursor[1], after_left, after_right));
                }
            }
        }
    }
}

type FrameSignature = (
    Option<(Judgement, f64, bool)>,
    Vec<(f64, f32, f32, bool, bool)>,
    [bool; 4],
    [f32; 2],
    f64,
);

fn run_frame_timing_case(events: &[TimedInput], chunks: &[usize]) -> FrameSignature {
    let (mut app, _device) = play(true);
    app.feed.mouse_buttons = true;
    let mut start = 0;
    for &len in chunks {
        let end = (start + len).min(events.len());
        app.feed_events(&events[start..end]);
        start = end;
    }
    if start < events.len() {
        app.feed_events(&events[start..]);
    }
    app.flush_frame_mouse();
    let result = app.judge.result(0).map(|r| (r.kind, r.time_ms, r.skipped));
    let frames = app.judge.recorded_frames().unwrap().into_iter().map(|f| (f.time, f.x, f.y, f.left, f.right)).collect();
    let inputs = [app.input.z, app.input.x, app.input.mouse_left, app.input.mouse_right];
    (result, frames, inputs, app.input.cursor, app.feed.feeder.fed_to())
}

/// lazer: the parent input handler delivers keyboard reports before pointer reports while the gameplay clock
/// holds the previous update. Generated mixed reports must judge at the completed update time with keys first
/// and pointer reports in order, independent of how the reports are split into batches (without an update between).
#[test]
fn generated_frame_timing_keeps_keyboard_before_pointer_and_matches_the_completed_update_model() {
    for seed in 1..=16u64 {
        let mut rng = TimingPropertyRng::new(seed ^ 0x7F4A_7C15_9E37_79B9);
        let count = 6 + rng.below(7);
        let mut events = Vec::with_capacity(count);
        for _ in 0..count {
            let kind = match rng.below(6) {
                0 => InputKind::Move { cursor: PROP_ON },
                1 => InputKind::Move { cursor: PROP_OFF },
                2 => InputKind::Button { button: Button::Z, down: rng.below(2) == 0 },
                3 => InputKind::Button { button: Button::X, down: rng.below(2) == 0 },
                4 => InputKind::Button { button: Button::MouseLeft, down: rng.below(2) == 0 },
                _ => InputKind::Button { button: Button::MouseRight, down: rng.below(2) == 0 },
            };
            let time_ms = 1048.75 + rng.below(4) as f64 * 0.25;
            events.push(TimedInput { time_ms, kind, stamp_qpc: 0 });
        }
        let is_key = |ev: &TimedInput| matches!(ev.kind, InputKind::Button { button: Button::Z | Button::X, .. });
        let mut canonical = Vec::with_capacity(events.len());
        for ev in &events {
            if is_key(ev) {
                canonical.push(*ev);
            }
        }
        for ev in &events {
            if !is_key(ev) {
                canonical.push(*ev);
            }
        }
        let mut model = FrameTimingModel::new();
        for ev in &canonical {
            model.apply(ev);
        }
        let expected_result = model.hit.then_some((Judgement::Great, 1048.75, false));
        let mut chunkings = vec![vec![events.len()], vec![1; events.len()]];
        let mut random_chunks = Vec::new();
        let mut remaining = events.len();
        while remaining > 0 {
            let take = 1 + rng.below(remaining.min(5));
            random_chunks.push(take);
            remaining -= take;
        }
        chunkings.push(random_chunks);
        let mut signatures = Vec::new();
        for chunks in chunkings {
            let ctx = format!("seed {seed} chunks {chunks:?}");
            let got = run_frame_timing_case(&events, &chunks);
            assert_eq!(got.0, expected_result, "{ctx}: result");
            assert_eq!(got.1, model.frames, "{ctx}: recorded frames");
            assert_eq!(got.2, [model.z, model.x, model.ml, model.mr], "{ctx}: input state");
            assert_eq!(got.3, model.cursor, "{ctx}: cursor");
            assert_eq!(got.4, 1048.75, "{ctx}: frame timing never advances the update clock on a report");
            signatures.push(got);
        }
        for signature in &signatures[1..] {
            assert_eq!(signature, &signatures[0], "seed {seed}: batch split changes the frame-timing outcome");
        }
    }
}
