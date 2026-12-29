//! Tests that click-to-resume routes every hit-key and mouse-button edge through the same ordered queue
//! as gameplay, in both winit-first and raw-first orders, following lazer's input and sync rules.

use osu_app::input::InputFrame;
use osu_app::lazer_play::{route_overlay_key, OverlayKeyAction, OverlayKeyState, PlayMenuEvent, PlayMenus};
use osu_app::play::PlayMode;
use osu_app::timed::{Button, Feeder, InputKind, TimedInput};
use osu_audio::{AudioConfig, AudioEngine, FakeDeviceConfig};
use osu_core::{load_playable, Mods};
use osu_lazer::overlay::PlayInfo;
use osu_render::FontStore;
use osu_ui::MouseButton;
use std::sync::Arc;
use winit::keyboard::KeyCode;

fn map() -> Arc<osu_core::PlayableBeatmap> {
    let p = crate::common::manifest_dir().join("../../reference/maps/catmull.osu");
    Arc::new(load_playable(&std::fs::read(p).unwrap(), &Mods::none()).unwrap())
}

fn ev(time_ms: f64, kind: InputKind) -> TimedInput {
    TimedInput { time_ms, kind, stamp_qpc: 0 }
}

fn btn_ev(time_ms: f64, button: Button, down: bool) -> TimedInput {
    ev(time_ms, InputKind::Button { button, down })
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum PathOrder {
    /// Winit window events arrive before the raw-input drain (or winit-only).
    WinitFirst,
    /// Raw-input queue drains before winit window events arrive.
    RawFirst,
}

/// Mirrors `App`'s pause/resume input routing over `PlayMenus`, `Feeder`, and `PlayMode`.
struct ResumeHarness {
    play: PlayMode,
    feeder: Feeder,
    input: InputFrame,
    menus: PlayMenus,
    audio: AudioEngine,
    _dev: Box<dyn std::any::Any>,
    paused: bool,
    resume_wait: bool,
    mouse_buttons: bool,
    pointer: [f32; 2],
    pause_key: KeyCode,
    raw_queue: Vec<TimedInput>,
}

impl ResumeHarness {
    fn new(map: Arc<osu_core::PlayableBeatmap>, mouse_buttons: bool, pause_key: KeyCode) -> Self {
        let assets = osu_app::skin::asset_dir().expect("lazer assets");
        let (audio, dev) = AudioEngine::new_fake(AudioConfig::default(), FakeDeviceConfig::default());
        let menus = PlayMenus::new(FontStore::new(100.0), &assets, [1366.0, 768.0], None, None);
        Self {
            play: PlayMode::new(map),
            feeder: Feeder::new(),
            input: InputFrame::default(),
            menus,
            audio,
            _dev: Box::new(dev),
            paused: false,
            resume_wait: false,
            mouse_buttons,
            pointer: [0.0, 0.0],
            pause_key,
            raw_queue: Vec::new(),
        }
    }

    fn open_pause(&mut self) {
        if !self.paused {
            self.paused = true;
            self.feeder.pause(&self.input);
        }
        self.resume_wait = false;
        self.menus.show_pause(0, PlayInfo { progress: None, accuracy: None });
        std::thread::sleep(std::time::Duration::from_millis(5));
        let _ = self.menus.frame(&self.audio);
    }

    fn begin_resume(&mut self, at: [f32; 2]) {
        let held = [
            self.input.z,
            self.input.x,
            self.mouse_buttons && self.input.mouse_left,
            self.mouse_buttons && self.input.mouse_right,
        ];
        self.resume_wait = true;
        self.menus.show_resume(at, self.pointer, 1.0, held);
    }

    fn close_menu(&mut self) {
        self.menus.hide_all();
        self.resume_wait = false;
        if self.paused {
            self.paused = false;
            self.feeder.resume_from_pause(&mut self.play, &self.input);
        }
    }

    fn feed_events(&mut self, events: &[TimedInput]) {
        let mut start = 0;
        if self.resume_wait {
            while start < events.len() && self.resume_wait {
                let ev = events[start];
                start += 1;
                match ev.kind {
                    InputKind::Move { cursor } => {
                        // lazer: DrawableRuleset.cs IsPaused (`UseParentInput = !paused`): overlay moves update only the local cursor.
                        self.pointer = cursor;
                        self.menus.resume_move(cursor);
                    }
                    InputKind::Button { button, down } => {
                        let confirmed = self.menus.resume_button(button, down, self.mouse_buttons);
                        self.feeder.track_input(&mut self.input, ev.kind, self.mouse_buttons);
                        if confirmed {
                            self.feeder.block_resume_action(button);
                            self.close_menu();
                        }
                    }
                }
            }
            if start >= events.len() {
                return;
            }
        }
        if self.paused {
            for ev in &events[start..] {
                self.feeder.track_input(&mut self.input, ev.kind, self.mouse_buttons);
            }
            return;
        }
        self.feeder.run(&mut self.play, &mut self.input, &events[start..], self.mouse_buttons, |_, _, _, _| {});
    }

    fn drain_raw(&mut self) {
        if !self.raw_queue.is_empty() {
            let events = std::mem::take(&mut self.raw_queue);
            self.feed_events(&events);
        }
    }

    fn winit_move(&mut self, pos: [f32; 2], raw_enabled: bool) {
        self.pointer = pos;
        if self.paused && !self.resume_wait {
            self.menus.mouse_move(pos[0], pos[1]);
            return;
        }
        if !raw_enabled {
            self.feed_events(&[ev(self.feeder.fed_to().max(0.0), InputKind::Move { cursor: pos })]);
        }
    }

    fn winit_mouse_button(&mut self, button: Button, down: bool, time_ms: f64, raw_enabled: bool) {
        if self.paused && !self.resume_wait {
            let mb = match button {
                Button::MouseLeft => MouseButton::Left,
                Button::MouseRight => MouseButton::Right,
                _ => return,
            };
            self.menus.mouse_button(mb, down);
        }
        if !raw_enabled {
            self.feed_events(&[btn_ev(time_ms, button, down)]);
        }
    }

    fn winit_key(&mut self, code: KeyCode, pressed: bool, time_ms: f64, raw_enabled: bool) {
        if !raw_enabled {
            let btn = match code {
                KeyCode::KeyZ => Some(Button::Z),
                KeyCode::KeyX => Some(Button::X),
                _ => None,
            };
            if let Some(button) = btn {
                self.feed_events(&[btn_ev(time_ms, button, pressed)]);
            }
        }
        let state = OverlayKeyState {
            overlay_up: self.paused || self.resume_wait,
            resume_wait: self.resume_wait,
            in_pause_phase: self.paused && !self.resume_wait,
            pause_key: self.pause_key,
            fail_animating: false,
        };
        match route_overlay_key(Some(&mut self.menus), state, code, pressed, false) {
            OverlayKeyAction::PassThrough => {
                if pressed && code == self.pause_key && !self.paused {
                    self.open_pause();
                }
            }
            OverlayKeyAction::Consumed => {}
            OverlayKeyAction::CancelResumeToPause => self.open_pause(),
            OverlayKeyAction::ShowFailNow => {}
        }
    }

    fn tick_menus(&mut self, resume_at: [f32; 2]) -> Vec<PlayMenuEvent> {
        let evs = self.menus.frame(&self.audio);
        for &e in &evs {
            match e {
                PlayMenuEvent::Resume => self.begin_resume(resume_at),
                PlayMenuEvent::ResumeConfirmed(_) => self.close_menu(),
                PlayMenuEvent::Retry | PlayMenuEvent::Quit | PlayMenuEvent::CancelResume => {}
            }
        }
        evs
    }

    /// Drives one edge through both winit and raw paths in the requested order.
    fn send_button_edge(&mut self, order: PathOrder, button: Button, down: bool, time_ms: f64) {
        let code = match button {
            Button::Z => Some(KeyCode::KeyZ),
            Button::X => Some(KeyCode::KeyX),
            _ => None,
        };
        match order {
            PathOrder::WinitFirst => {
                if let Some(c) = code {
                    self.winit_key(c, down, time_ms, true);
                } else {
                    self.winit_mouse_button(button, down, time_ms, true);
                }
                self.raw_queue.push(btn_ev(time_ms, button, down));
                self.drain_raw();
            }
            PathOrder::RawFirst => {
                self.raw_queue.push(btn_ev(time_ms, button, down));
                self.drain_raw();
                if let Some(c) = code {
                    self.winit_key(c, down, time_ms, true);
                } else {
                    self.winit_mouse_button(button, down, time_ms, true);
                }
            }
        }
    }
}

#[test]
fn play_menus_resume_accepts_each_hit_key_and_mouse_button_only_on_target() {
    let assets = osu_app::skin::asset_dir().expect("lazer assets");
    let (audio, _dev) = AudioEngine::new_fake(AudioConfig::default(), FakeDeviceConfig::default());
    let target = [683.0_f32, 384.0];
    let off_target = [40.0_f32, 40.0];

    for button in [Button::Z, Button::X, Button::MouseLeft, Button::MouseRight] {
        let mut menus = PlayMenus::new(FontStore::new(100.0), &assets, [1366.0, 768.0], None, None);
        menus.show_resume(target, off_target, 1.0, [false; 4]);
        assert!(menus.is_active());

        // Off target: must not confirm
        assert!(!menus.resume_button(button, true, true), "{button:?} off target must not confirm");
        assert!(!menus.resume_button(button, false, true));
        assert!(menus.is_active());

        // Move onto target: must confirm
        menus.resume_move(target);
        assert!(menus.resume_button(button, true, true), "{button:?} on target must confirm");
        assert!(!menus.is_active());
        let _ = menus.frame(&audio);
    }
}

#[test]
fn quick_confirming_tap_followed_by_real_press_judges_in_both_orders() {
    let map = map();
    let first = &map.objects[0];
    let circle_pos = [first.position.x, first.position.y];
    let t_hit = first.start_time;
    let target = [683.0_f32, 384.0];

    for order in [PathOrder::WinitFirst, PathOrder::RawFirst] {
        for button in [Button::Z, Button::X, Button::MouseLeft, Button::MouseRight] {
            let mut h = ResumeHarness::new(Arc::clone(&map), true, KeyCode::Escape);
            h.feeder.event(&mut h.play, &mut h.input, &ev(t_hit - 40.0, InputKind::Move { cursor: circle_pos }), true);
            h.feeder.frame(&mut h.play, &h.input, t_hit - 30.0);

            h.open_pause();
            h.pointer = target;
            h.begin_resume(target);
            // Set gameplay cursor over the first circle before resuming.
            h.input.cursor = circle_pos;

            // Quick confirming tap (down + up), then real press at t_hit.
            h.send_button_edge(order, button, true, t_hit - 20.0);
            assert!(!h.resume_wait, "confirming tap must close resume overlay ({order:?}, {button:?})");
            assert!(h.play.judge().object_result(0).is_none(), "confirming press must not judge");

            h.send_button_edge(order, button, false, t_hit - 10.0);
            assert!(h.play.judge().object_result(0).is_none(), "release of confirming press must not judge");

            h.send_button_edge(order, button, true, t_hit);
            assert!(
                h.play.judge().object_result(0).is_some(),
                "real press after quick confirming tap must judge ({order:?}, {button:?})"
            );
        }
    }
}

#[test]
fn off_target_press_during_overlay_never_judges_in_both_orders() {
    let map = map();
    let first = &map.objects[0];
    let circle_pos = [first.position.x, first.position.y];
    let t_hit = first.start_time;
    let target = [683.0_f32, 384.0];
    let off_target = [40.0_f32, 40.0];

    for order in [PathOrder::WinitFirst, PathOrder::RawFirst] {
        let mut h = ResumeHarness::new(Arc::clone(&map), true, KeyCode::Escape);
        h.feeder.event(&mut h.play, &mut h.input, &ev(t_hit - 40.0, InputKind::Move { cursor: circle_pos }), true);
        h.feeder.frame(&mut h.play, &h.input, t_hit - 30.0);

        h.open_pause();
        h.pointer = off_target;
        h.begin_resume(target);

        // Press X off-target, then move to target, then confirm with Z (even if X arrives in raw batch).
        h.send_button_edge(order, Button::X, true, t_hit - 20.0);
        assert!(h.resume_wait, "off-target X must not confirm ({order:?})");

        h.raw_queue.push(ev(t_hit - 15.0, InputKind::Move { cursor: target }));
        h.drain_raw();
        h.input.cursor = circle_pos;

        h.send_button_edge(order, Button::Z, true, t_hit - 10.0);
        assert!(!h.resume_wait, "on-target Z must confirm ({order:?})");
        h.feeder.frame(&mut h.play, &h.input, t_hit);

        assert!(
            h.play.judge().object_result(0).is_none(),
            "off-target X pressed while overlay was up must never judge ({order:?})"
        );

        // Releasing X and Z goes nowhere.
        h.send_button_edge(order, Button::X, false, t_hit + 5.0);
        h.send_button_edge(order, Button::Z, false, t_hit + 5.0);
        assert!(h.play.judge().object_result(0).is_none());
    }
}

#[test]
fn release_and_repress_of_held_key_while_paused_survives_in_both_orders() {
    let map = map();
    // Index 1 in catmull.osu is a slider from (128, 160) to (352, 160).
    let slider = &map.objects[1];
    let t_start = slider.start_time;
    let t_end = slider.end_time;
    let target = [683.0_f32, 384.0];

    for order in [PathOrder::WinitFirst, PathOrder::RawFirst] {
        let mut h = ResumeHarness::new(Arc::clone(&map), true, KeyCode::Escape);
        h.feeder.event(&mut h.play, &mut h.input, &ev(t_start - 10.0, InputKind::Move { cursor: [slider.position.x, slider.position.y] }), true);
        h.feeder.frame(&mut h.play, &h.input, t_start - 5.0);
        h.feeder.event(&mut h.play, &mut h.input, &btn_ev(t_start, Button::Z, true), true);
        h.feeder.frame(&mut h.play, &h.input, t_start + 20.0);

        // Pause while Z is held, then release Z and re-press Z while paused.
        h.open_pause();
        h.send_button_edge(order, Button::Z, false, t_start + 21.0);
        h.send_button_edge(order, Button::Z, true, t_start + 22.0);

        // Continue with X on target while Z is held again.
        h.pointer = target;
        h.begin_resume(target);
        h.send_button_edge(order, Button::X, true, t_start + 25.0);
        assert!(!h.resume_wait);

        // Follow slider to the end: Z hold must survive!
        let steps = 10;
        for i in 1..=steps {
            let frac = i as f64 / steps as f64;
            let t = (t_start + 25.0) + (t_end - (t_start + 25.0)) * frac;
            let x = 128.0 + (352.0 - 128.0) * frac as f32;
            h.feeder.event(&mut h.play, &mut h.input, &ev(t, InputKind::Move { cursor: [x, 160.0] }), true);
            h.feeder.frame(&mut h.play, &h.input, t);
        }
        h.feeder.frame(&mut h.play, &h.input, t_end + 10.0);

        let combo = h.play.judge().score().combo;
        assert!(combo >= 2, "release & re-press of held Z while paused must keep slider held ({order:?}, combo={combo})");
    }
}

#[test]
fn same_action_second_binding_after_resume_confirmation_never_hits_in_both_orders() {
    let bytes = b"osu file format v14\n[General]\nMode:0\n[Difficulty]\nCircleSize:4\nOverallDifficulty:5\n[TimingPoints]\n0,500,4,2,0,100,1,0\n[HitObjects]\n256,192,1000,1,0\n";
    let map = Arc::new(load_playable(bytes, &Mods::none()).unwrap());
    let first = &map.objects[0];
    let circle_pos = [first.position.x, first.position.y];
    let t_hit = first.start_time;
    let target = [683.0_f32, 384.0];

    for order in [PathOrder::WinitFirst, PathOrder::RawFirst] {
        for (confirm, second) in [(Button::Z, Button::MouseLeft), (Button::MouseLeft, Button::Z)] {
            let mut h = ResumeHarness::new(Arc::clone(&map), true, KeyCode::Escape);
            h.feeder.event(&mut h.play, &mut h.input, &ev(t_hit - 40.0, InputKind::Move { cursor: circle_pos }), true);
            h.feeder.frame(&mut h.play, &h.input, t_hit - 30.0);

            h.open_pause();
            h.pointer = target;
            h.begin_resume(target);
            h.input.cursor = circle_pos;

            // The confirming binding resumes without hitting the circle behind the orange cursor.
            h.send_button_edge(order, confirm, true, t_hit - 20.0);
            assert!(!h.resume_wait, "on-target {confirm:?} must confirm ({order:?})");
            assert!(h.play.judge().object_result(0).is_none(), "confirming {confirm:?} must not hit ({order:?})");

            // A second binding of the same action while the confirming binding is held is the same press (Unique).
            h.send_button_edge(order, second, true, t_hit);
            assert!(h.play.judge().object_result(0).is_none(), "same-action {second:?} while {confirm:?} is held must not hit ({order:?})");

            // Releasing one binding while the other stays held does not release the action.
            h.send_button_edge(order, confirm, false, t_hit + 1.0);
            assert!(h.play.judge().object_result(0).is_none(), "releasing {confirm:?} while {second:?} is held must not hit ({order:?})");
            h.send_button_edge(order, second, false, t_hit + 2.0);
            assert!(h.play.judge().object_result(0).is_none(), "releasing {second:?} must not hit ({order:?})");

            // A real fresh press after every binding was released hits the circle.
            h.send_button_edge(order, second, true, t_hit + 10.0);
            assert!(h.play.judge().object_result(0).is_some(), "fresh {second:?} after release must hit ({order:?})");
        }
    }
}

#[test]
fn mouse_confirm_with_mouse_buttons_disabled_does_not_resume_in_both_orders() {
    let map = map();
    let target = [683.0_f32, 384.0];

    for order in [PathOrder::WinitFirst, PathOrder::RawFirst] {
        let mut h = ResumeHarness::new(Arc::clone(&map), false, KeyCode::Escape);
        h.open_pause();
        h.pointer = target;
        h.begin_resume(target);

        h.send_button_edge(order, Button::MouseLeft, true, 100.0);
        h.send_button_edge(order, Button::MouseLeft, false, 110.0);
        h.send_button_edge(order, Button::MouseRight, true, 120.0);
        assert!(h.resume_wait, "mouse click with mouse_buttons=false must not resume ({order:?})");

        // Z still confirms.
        h.send_button_edge(order, Button::Z, true, 130.0);
        assert!(!h.resume_wait);
    }
}

#[test]
fn second_binding_of_already_held_action_does_not_confirm() {
    let map = map();
    let target = [683.0_f32, 384.0];

    for order in [PathOrder::WinitFirst, PathOrder::RawFirst] {
        let mut h = ResumeHarness::new(Arc::clone(&map), true, KeyCode::Escape);
        // Hold Z before pausing.
        h.feeder.event(&mut h.play, &mut h.input, &btn_ev(50.0, Button::Z, true), true);
        h.open_pause();
        h.pointer = target;
        h.begin_resume(target);

        // Clicking MouseLeft (second binding of LeftButton while Z is already held) must NOT confirm.
        h.send_button_edge(order, Button::MouseLeft, true, 60.0);
        assert!(h.resume_wait, "MouseLeft while Z is already held must not confirm ({order:?})");

        // Clicking MouseRight (RightButton, not held) DOES confirm.
        h.send_button_edge(order, Button::MouseRight, true, 70.0);
        assert!(!h.resume_wait, "MouseRight while only Z is held must confirm ({order:?})");
    }
}

#[test]
fn keyboard_continue_with_pointer_parked_on_target_resumes_with_z() {
    let map = map();
    let target = [683.0_f32, 384.0];

    for order in [PathOrder::WinitFirst, PathOrder::RawFirst] {
        let mut h = ResumeHarness::new(Arc::clone(&map), true, KeyCode::Escape);
        // Pointer is already parked on target in gameplay before pausing (never moved while paused).
        h.winit_move(target, false);
        h.open_pause();

        // Keyboard Continue (Escape).
        h.winit_key(KeyCode::Escape, true, 100.0, true);
        h.winit_key(KeyCode::Escape, false, 105.0, true);
        h.tick_menus(target);
        assert!(h.resume_wait, "Escape on pause menu must open resume overlay");

        // Local cursor must start at `target`, not (0, 0) (lazer's new cursor container takes the pointer from its third update on).
        for _ in 0..3 {
            h.tick_menus(target);
        }
        let drawn = h.menus.resume_local_cursor_pos();
        assert!(
            (drawn[0] - target[0]).abs() < 1.0 && (drawn[1] - target[1]).abs() < 1.0,
            "local cursor {drawn:?} must start at parked pointer {target:?}"
        );

        // Pressing Z immediately (without moving mouse) must confirm resume!
        h.send_button_edge(order, Button::Z, true, 120.0);
        assert!(!h.resume_wait, "Z with pointer parked on target after keyboard Continue must resume ({order:?})");
    }
}

#[test]
fn rebound_pause_key_works_twice_for_continue() {
    let map = map();
    let target = [683.0_f32, 384.0];

    let mut h = ResumeHarness::new(Arc::clone(&map), true, KeyCode::KeyP);
    h.pointer = target;

    for cycle in 1..=2 {
        // Pause with rebound key P.
        h.winit_key(KeyCode::KeyP, true, cycle as f64 * 100.0, true);
        h.winit_key(KeyCode::KeyP, false, cycle as f64 * 100.0 + 5.0, true);
        h.tick_menus(target);
        assert!(h.paused && !h.resume_wait, "cycle {cycle}: P must open pause");

        // Continue with rebound key P.
        h.winit_key(KeyCode::KeyP, true, cycle as f64 * 100.0 + 10.0, true);
        h.tick_menus(target);
        assert!(h.resume_wait, "cycle {cycle}: P on pause overlay must trigger Continue");
        h.winit_key(KeyCode::KeyP, false, cycle as f64 * 100.0 + 15.0, true);
        h.tick_menus(target);

        // Confirm resume with Z.
        h.send_button_edge(PathOrder::RawFirst, Button::Z, true, cycle as f64 * 100.0 + 20.0);
        h.send_button_edge(PathOrder::RawFirst, Button::Z, false, cycle as f64 * 100.0 + 25.0);
        assert!(!h.paused && !h.resume_wait, "cycle {cycle}: Z must finish resume");
    }
}

#[test]
fn blocker_5_local_cursor_and_hit_testing_use_same_position() {
    let assets = osu_app::skin::asset_dir().expect("lazer assets");
    let (audio, _dev) = AudioEngine::new_fake(AudioConfig::default(), FakeDeviceConfig::default());
    let target = [683.0_f32, 384.0];
    let continue_pos = [200.0_f32, 200.0];
    let mut menus = PlayMenus::new(FontStore::new(100.0), &assets, [1366.0, 768.0], None, None);

    // Pointer is away from target (e.g. at Continue), then resume overlay opens.
    menus.show_resume(target, continue_pos, 1.0, [false; 4]);
    // like lazer's new `OsuCursorContainer`, the local cursor follows the pointer from its third update on (oracle: resume.json)
    for _ in 0..3 {
        menus.frame(&audio);
    }

    // Mouse stayed still: drawn local cursor must be at continue_pos (same as hit-testing), NOT warped to target.
    let drawn = menus.resume_local_cursor_pos();
    assert!(
        (drawn[0] - continue_pos[0]).abs() < 1.0 && (drawn[1] - continue_pos[1]).abs() < 1.0,
        "drawn local cursor {drawn:?} must match pointer {continue_pos:?}, not target {target:?}"
    );
    assert!(!menus.resume_button(Button::Z, true, true), "Z at continue_pos must not resume");
    assert!(!menus.resume_button(Button::Z, false, true));

    // Move to target: drawn cursor and hit-testing both move to target, and Z resumes.
    menus.resume_move(target);
    let drawn = menus.resume_local_cursor_pos();
    assert!(
        (drawn[0] - target[0]).abs() < 1.0 && (drawn[1] - target[1]).abs() < 1.0,
        "drawn local cursor {drawn:?} must move to target {target:?}"
    );
    assert!(menus.resume_button(Button::Z, true, true));
    let _ = menus.frame(&audio);
}

#[test]
fn blocker_1_held_key_released_while_paused_resumes_and_hits_at_equal_time() {
    let map = map();
    let first = &map.objects[0];
    let circle_pos = [first.position.x, first.position.y];
    let away_pos = [circle_pos[0] + 200.0, circle_pos[1] + 200.0];
    let t_hit = first.start_time;
    let target = [683.0_f32, 384.0];

    let mut h = ResumeHarness::new(Arc::clone(&map), true, KeyCode::Escape);
    // Hold Z away from the circle, then move onto the circle and reach t_hit.
    h.feeder.event(&mut h.play, &mut h.input, &ev(t_hit - 50.0, InputKind::Move { cursor: away_pos }), true);
    h.feeder.event(&mut h.play, &mut h.input, &btn_ev(t_hit - 40.0, Button::Z, true), true);
    h.feeder.event(&mut h.play, &mut h.input, &ev(t_hit - 10.0, InputKind::Move { cursor: circle_pos }), true);
    h.feeder.frame(&mut h.play, &h.input, t_hit);
    assert!(h.play.judge().object_result(0).is_none());

    // Pause while Z is held, release Z while paused, then Continue.
    h.open_pause();
    h.send_button_edge(PathOrder::RawFirst, Button::Z, false, t_hit);
    h.pointer = target;
    h.begin_resume(target);
    h.input.cursor = circle_pos;

    // Confirm with X and tap Z in one Raw Input batch sharing the frozen map time t_hit.
    h.raw_queue.push(btn_ev(t_hit, Button::X, true));
    h.raw_queue.push(btn_ev(t_hit, Button::Z, true));
    h.drain_raw();

    assert!(!h.resume_wait, "X on target must confirm resume");
    assert!(
        h.play.judge().object_result(0).is_some(),
        "Z tap in the same frozen-time batch after releasing Z while paused must judge the circle"
    );
}

