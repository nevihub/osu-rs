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
                assert!(app.pause.flow.paused() && app.screen == PlayPhase::Pause, "a fresh Escape pauses (hold={require_hold}, timing={timing})");
            };

            press_pause(&mut app);
            app.key(KeyCode::Escape, false, false);
            app.key(KeyCode::Escape, true, false);
            assert!(!app.pause.flow.paused() && app.screen == PlayPhase::Play, "Escape on the pause menu continues");
            app.key(KeyCode::Escape, false, false);

            app.key(KeyCode::Escape, true, true);
            assert!(!app.pause.flow.paused() && app.screen == PlayPhase::Play, "a repeat must not pause after Continue (hold={require_hold}, timing={timing})");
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
    app.pause.flow = PauseFlow::Resuming;
    app.overlays.menus.as_mut().unwrap().show_resume(target, target, 1.0, [false; 4]);

    app.key(KeyCode::Escape, true, true);
    assert!(app.pause.flow.waiting() && app.pause.flow.paused() && app.screen == PlayPhase::Pause, "a repeat Escape must not cancel the resume overlay");

    app.key(KeyCode::Escape, false, false);
    app.key(KeyCode::Escape, true, false);
    assert!(!app.pause.flow.waiting() && app.pause.flow.paused() && app.screen == PlayPhase::Pause, "a fresh Escape cancels the resume back to the pause menu");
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
                app.pause.flow = PauseFlow::Resuming;
                app.overlays.menus.as_mut().unwrap().show_resume(target, off_target, 1.0, [false; 4]);

                // Hold Z off the orange cursor through the resume overlay, then lose focus: the held binding is
                // released and the resume is cancelled back to the pause menu.
                send_fake_edge(&mut app, order, Button::Z, true, t_hit - 490.0);
                assert!(app.pause.flow.waiting() && app.pause.flow.paused(), "off-target Z must not confirm ({ctx})");
                app.window_event(WindowEvent::Focused(false));
                assert!(!app.pause.flow.waiting() && app.pause.flow.paused() && app.screen == PlayPhase::Pause, "focus loss cancels the resume and keeps the pause menu ({ctx})");
                assert!(!app.input.z, "focus loss releases the held Z ({ctx})");
                app.window_event(WindowEvent::Focused(true));

                // Continue again: resume overlay at the gameplay target, no hit key held after the focus loss.
                app.pointer = target;
                app.pause.flow = PauseFlow::Resuming;
                let held = [app.input.z, app.input.x, app.feed.mouse_buttons && app.input.mouse_left, app.feed.mouse_buttons && app.input.mouse_right];
                assert_eq!(held, [false; 4], "focus loss cleared every held hit binding ({ctx})");
                app.overlays.menus.as_mut().unwrap().show_resume(target, target, 1.0, held);

                // The confirming binding is blocked from the circle behind the orange cursor.
                send_fake_edge(&mut app, order, confirm, true, t_hit - 30.0);
                assert!(!app.pause.flow.waiting() && !app.pause.flow.paused() && app.screen == PlayPhase::Play, "confirmation resumes ({ctx})");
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

const GENERATED_PAUSE_MAP: &[u8] = b"osu file format v14\n\n[General]\nAudioFilename: a.mp3\nMode: 0\n\n[Metadata]\nTitle:Test\nArtist:Test\nCreator:Test\nVersion:Normal\n\n[Difficulty]\nHPDrainRate:5\nCircleSize:4\nOverallDifficulty:5\nApproachRate:5\nSliderMultiplier:1.4\nSliderTickRate:1\n\n[HitObjects]\n256,192,3000,1,0,0:0:0:0:\n";

const GENERATED_BREAK_END_MS: f64 = 1000.0;
const GENERATED_COOLDOWN_MS: f64 = 1000.0;

#[derive(Clone, Copy)]
struct PropertyRng(u64);

impl PropertyRng {
    fn new(seed: u64) -> Self {
        Self((seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) ^ 0xD1B5_4A32_D192_ED03) | 1)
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

#[derive(Clone, Copy, Debug)]
struct PauseModel {
    paused: bool,
    screen: PlayPhase,
    waiting: bool,
    focus_pending: bool,
    last_at: Option<f64>,
    clock: f64,
    focused: bool,
    restarts: u32,
}

impl PauseModel {
    fn new() -> Self {
        Self {
            paused: false,
            screen: PlayPhase::Play,
            waiting: false,
            focus_pending: false,
            last_at: None,
            clock: 0.0,
            focused: true,
            restarts: 0,
        }
    }

    fn in_break(clock: f64) -> bool {
        clock < GENERATED_BREAK_END_MS
    }

    fn cooldown(&self) -> bool {
        self.screen == PlayPhase::Play
            && !self.paused
            && !Self::in_break(self.clock)
            && self.last_at.is_some_and(|t| self.clock < t + GENERATED_COOLDOWN_MS)
    }

    fn tick_focus(&mut self) {
        if !self.focus_pending {
            return;
        }
        if self.paused || self.screen != PlayPhase::Play {
            self.focus_pending = false;
            return;
        }
        if Self::in_break(self.clock) || self.cooldown() {
            return;
        }
        self.focus_pending = false;
        self.paused = true;
        self.last_at = Some(self.clock);
    }

    fn focus_lost(&mut self) {
        self.focused = false;
        if self.waiting {
            self.waiting = false;
            self.screen = PlayPhase::Pause;
        } else if self.screen == PlayPhase::Play && !self.paused {
            if Self::in_break(self.clock) || self.cooldown() {
                self.focus_pending = true;
            } else {
                self.paused = true;
                self.last_at = Some(self.clock);
            }
        }
    }

    fn focus_gained(&mut self) {
        self.tick_focus();
        self.focus_pending = false;
        self.focused = true;
    }

    fn escape(&mut self) {
        match self.screen {
            PlayPhase::Pause => {
                if self.waiting {
                    self.waiting = false;
                } else {
                    self.paused = false;
                    self.screen = PlayPhase::Play;
                }
            }
            PlayPhase::Play if !self.paused && !self.cooldown() => {
                self.paused = true;
                self.last_at = Some(self.clock);
                self.screen = PlayPhase::Pause;
                self.waiting = false;
            }
            _ => {}
        }
    }

    fn open_pause(&mut self) {
        if !self.paused {
            self.paused = true;
            self.last_at = Some(self.clock);
        }
        self.screen = PlayPhase::Pause;
        self.waiting = false;
    }

    fn restart(&mut self) {
        self.paused = false;
        self.screen = PlayPhase::Play;
        self.waiting = false;
        self.focus_pending = false;
        self.last_at = None;
        self.clock = 0.0;
        self.restarts += 1;
    }
}

#[derive(Clone, Copy, Debug)]
enum PauseAction {
    FreshEscape,
    RepeatEscape,
    OpenPause,
    FocusLost,
    FocusGained,
    TickFocus,
    Advance(u64),
    ResumeWait,
    Restart(bool),
}

fn pick_pause_action(rng: &mut PropertyRng, m: &PauseModel) -> PauseAction {
    let advance = PauseAction::Advance([0, 1, 333, 500, 999, 1000, 1500][rng.below(7)]);
    if !m.focused {
        return match rng.below(4) {
            0 | 1 => PauseAction::FocusGained,
            2 => PauseAction::TickFocus,
            _ => advance,
        };
    }
    let mut options = vec![PauseAction::RepeatEscape, PauseAction::OpenPause, PauseAction::FocusLost, PauseAction::TickFocus, advance];
    if m.screen != PlayPhase::Play || !m.paused {
        options.push(PauseAction::FreshEscape);
        options.push(PauseAction::FreshEscape);
    }
    if m.screen == PlayPhase::Pause && m.paused && !m.waiting {
        options.push(PauseAction::ResumeWait);
        options.push(PauseAction::ResumeWait);
    }
    if !m.focus_pending {
        options.push(PauseAction::Restart(rng.below(2) == 0));
    }
    options[rng.below(options.len())]
}

#[derive(Debug, PartialEq)]
struct PauseSnapshot {
    paused: bool,
    screen: PlayPhase,
    waiting: bool,
    focus_pending: bool,
    last_at: Option<f64>,
    clock: f64,
    pause_hold: crate::play_keys::RetryHold,
    retry_hold: crate::play_keys::RetryHold,
    confirm: Option<f64>,
    input: [bool; 4],
}

fn pause_snapshot(app: &App) -> PauseSnapshot {
    PauseSnapshot {
        paused: app.pause.flow.paused(),
        screen: app.screen,
        waiting: app.pause.flow.waiting(),
        focus_pending: app.pause.flow.focus_pending(),
        last_at: app.pause.last_at,
        clock: app.map_time(),
        pause_hold: app.holds.pause,
        retry_hold: app.holds.retry,
        confirm: app.holds.confirm,
        input: [app.input.z, app.input.x, app.input.mouse_left, app.input.mouse_right],
    }
}

fn assert_pause_model(app: &App, m: &PauseModel, seed: u64, step: usize, history: &[PauseAction]) {
    let ctx = format!("seed {seed} step {step} history {history:?}");
    assert_eq!(app.pause.flow.paused(), m.paused, "{ctx}: paused");
    assert_eq!(app.screen, m.screen, "{ctx}: screen");
    assert_eq!(app.pause.flow.waiting(), m.waiting, "{ctx}: resume waiting");
    assert_eq!(app.pause.flow.focus_pending(), m.focus_pending, "{ctx}: focus pending");
    match (app.pause.last_at, m.last_at) {
        (None, None) => {}
        (Some(a), Some(b)) => assert!((a - b).abs() < 1e-6, "{ctx}: last pause at {a} vs {b}"),
        (a, b) => panic!("{ctx}: last pause presence differs: {a:?} vs {b:?}"),
    }
    assert!((app.map_time() - m.clock).abs() < 1e-6, "{ctx}: map time {} vs {}", app.map_time(), m.clock);
    assert_eq!(app.audio.is_playing(), !m.paused, "{ctx}: playback follows pause");
    assert_eq!(app.stats.d.restarts, m.restarts, "{ctx}: restart count");
    assert_eq!(
        [app.input.z, app.input.x, app.input.mouse_left, app.input.mouse_right],
        [false; 4],
        "{ctx}: focus loss and restart clear held hit inputs"
    );
    assert!(matches!(app.holds.pause, crate::play_keys::RetryHold::Idle), "{ctx}: pause hold is idle");
    assert!(matches!(app.holds.retry, crate::play_keys::RetryHold::Idle), "{ctx}: retry hold is idle");
    if m.waiting {
        assert!(m.paused && m.screen == PlayPhase::Pause, "{ctx}: a waiting resume implies the paused pause menu");
    }
    if m.screen == PlayPhase::Pause {
        assert!(m.paused, "{ctx}: the pause screen is paused");
    }
    if m.focus_pending {
        assert!(!m.focused, "{ctx}: a deferred focus pause waits until focus returns or is ticked");
    }
}

/// lazer: Player.updatePauseOnFocusLostState, Player.PauseCooldownActive, HoldForMenuButton and
/// GameplayMenuOverlay.OnPressed: generated Escape, focus, menu and retry transitions are checked against an
/// independent model of the paused/playing, resume, cooldown and deferred-focus state.
#[test]
fn generated_pause_focus_and_retry_transitions_follow_the_lazer_state_rules() {
    let saved = crate::settings::current();
    crate::settings::update_live(|s| {
        s.presentation = crate::settings::Presentation::Stable;
        s.require_hold = false;
        s.hold_delay = 0.0;
    });
    for seed in 1..=16u64 {
        let mut rng = PropertyRng::new(seed);
        let (mut app, dev) = test_app_with_map(GENERATED_PAUSE_MAP);
        let dev = dev.downcast::<osu_audio::FakeAudioDevice>().expect("the harness device");
        app.entry.practice.holding = false;
        assert!(app.seek_to(0.0), "seed {seed}: seek to the start");
        assert!(app.in_break(), "seed {seed}: the map opens in its lead-in break");
        let mut m = PauseModel::new();
        let mut history = Vec::new();
        for step in 0..24 {
            let action = pick_pause_action(&mut rng, &m);
            history.push(action);
            let before_clock = app.map_time();
            match action {
                PauseAction::FreshEscape => {
                    assert!(m.focused, "seed {seed} step {step}: keyboard input needs focus");
                    let refused = m.screen == PlayPhase::Play && !m.paused && m.cooldown();
                    app.key(KeyCode::Escape, true, false);
                    app.key(KeyCode::Escape, false, false);
                    m.escape();
                    if refused {
                        assert!(!app.pause.flow.paused() && app.screen == PlayPhase::Play, "seed {seed} step {step}: cooldown refuses a pause");
                        assert!((app.map_time() - before_clock).abs() < 1e-6, "seed {seed} step {step}: refused pause keeps the clock");
                    }
                }
                PauseAction::RepeatEscape => {
                    let snapshot = pause_snapshot(&app);
                    app.key(KeyCode::Escape, true, true);
                    assert_eq!(pause_snapshot(&app), snapshot, "seed {seed} step {step}: repeat press changes nothing");
                    app.key(KeyCode::Escape, false, false);
                    assert_eq!(pause_snapshot(&app), snapshot, "seed {seed} step {step}: repeat release changes nothing");
                }
                PauseAction::OpenPause => {
                    assert!(m.focused, "seed {seed} step {step}: menu input needs focus");
                    app.open_pause();
                    m.open_pause();
                }
                PauseAction::FocusLost => {
                    assert!(m.focused, "seed {seed} step {step}: focus loss needs focus");
                    let playing = m.screen == PlayPhase::Play && !m.paused;
                    let deferred = playing && (PauseModel::in_break(m.clock) || m.cooldown());
                    app.window_event(WindowEvent::Focused(false));
                    m.focus_lost();
                    if playing {
                        assert_eq!(app.pause.flow.paused(), !deferred, "seed {seed} step {step}: immediate vs deferred focus pause");
                        assert_eq!(app.pause.flow.focus_pending(), deferred, "seed {seed} step {step}: deferred focus flag");
                    }
                }
                PauseAction::FocusGained => {
                    assert!(!m.focused, "seed {seed} step {step}: focus gain needs lost focus");
                    app.window_event(WindowEvent::Focused(true));
                    m.focus_gained();
                    assert!(!app.pause.flow.focus_pending(), "seed {seed} step {step}: focus gain clears the deferred flag");
                }
                PauseAction::TickFocus => {
                    app.tick_focus_pause();
                    m.tick_focus();
                }
                PauseAction::Advance(dt_ms) => {
                    dev.advance_time(std::time::Duration::from_millis(dt_ms));
                    if !m.paused {
                        m.clock += dt_ms as f64;
                    }
                    if m.paused {
                        assert!((app.map_time() - before_clock).abs() < 1e-6, "seed {seed} step {step}: a paused clock does not advance");
                    }
                }
                PauseAction::ResumeWait => {
                    assert!(m.focused, "seed {seed} step {step}: continue input needs focus");
                    app.pause.flow = PauseFlow::Resuming;
                    m.waiting = true;
                }
                PauseAction::Restart(quick) => {
                    assert!(m.focused, "seed {seed} step {step}: retry input needs focus");
                    app.restart(quick);
                    m.restart();
                }
            }
            assert_pause_model(&app, &m, seed, step, &history);
        }
    }
    crate::settings::update_live(|s| *s = saved);
}

/// lazer: HoldToConfirmContainer (BeginConfirm/AbortConfirm/Update) and HoldForMenuButton.HoldButton.OnPressed:
/// generated press, repeat, release and time advances only fire a held pause/retry once the full delay has elapsed,
/// never on a repeat or release, and a release always drains before the hold becomes idle.
#[test]
fn generated_hold_transitions_only_complete_after_the_full_delay() {
    use crate::play_keys::{RetryHold, RETRY_FADE_OUT_MS, RETRY_HOLD_MS, RETRY_RELEASE_HOLD_MS};

    for seed in 1..=32u64 {
        let mut rng = PropertyRng::new(seed ^ 0xA5A5_5A5A_1234_5678);
        let mut hold = RetryHold::default();
        let hold_ms = [0.0, 50.0, RETRY_HOLD_MS, 350.0][rng.below(4)];
        let mut now = 0.0f64;
        for step in 0..40 {
            let before = hold;
            let ctx = format!("seed {seed} step {step} hold_ms {hold_ms} now {now}");
            match rng.below(5) {
                0 | 1 => {
                    hold.press(now, hold_ms);
                    if matches!(before, RetryHold::Holding { .. }) {
                        assert_eq!(hold, before, "{ctx}: a repeat press while holding does not restart the hold");
                    } else {
                        match hold {
                            RetryHold::Holding { since, from } => {
                                assert_eq!(since, now, "{ctx}: the hold begins at its press");
                                assert!((0.0..=1.0).contains(&from), "{ctx}: hold start progress {from} out of range");
                                let progress = hold.progress_with(now, hold_ms);
                                assert!((0.0..=1.0).contains(&progress), "{ctx}: progress {progress} out of range");
                                if hold_ms > 0.0 {
                                    assert!((progress - from).abs() < 1e-12, "{ctx}: progress continues from {from}, got {progress}");
                                } else {
                                    assert!((progress - 1.0).abs() < 1e-12, "{ctx}: a zero hold delay is complete at once");
                                }
                            }
                            other => panic!("{ctx}: press from {before:?} must start a hold, got {other:?}"),
                        }
                    }
                }
                2 => {
                    hold.release_with(now, hold_ms);
                    match (before, hold) {
                        (RetryHold::Holding { .. }, RetryHold::Released { at, progress }) => {
                            assert_eq!(at, now, "{ctx}: the release records its time");
                            assert!((0.0..=1.0).contains(&progress), "{ctx}: released progress {progress} out of range");
                            let held = before.progress_with(now, hold_ms);
                            assert!((progress - held).abs() < 1e-12, "{ctx}: release keeps progress {held}, got {progress}");
                        }
                        (RetryHold::Holding { .. }, other) => panic!("{ctx}: releasing a hold must release it, got {other:?}"),
                        _ => assert_eq!(hold, before, "{ctx}: releasing an inactive hold changes nothing"),
                    }
                }
                3 => {
                    let mut probe = hold;
                    let fired = probe.fired_with(now, hold_ms);
                    match hold {
                        RetryHold::Holding { since, from } => {
                            let needed = hold_ms * (1.0 - from);
                            let expected = now - since >= needed;
                            assert_eq!(fired, expected, "{ctx}: fire at {now} for a hold since {since} needing {needed}");
                            assert_eq!(probe, if fired { RetryHold::Idle } else { hold }, "{ctx}: a fired hold becomes idle");
                        }
                        RetryHold::Released { at, .. } => {
                            let drained = now - at >= RETRY_RELEASE_HOLD_MS + RETRY_FADE_OUT_MS;
                            assert!(!fired, "{ctx}: a released hold never fires");
                            assert_eq!(probe, if drained { RetryHold::Idle } else { hold }, "{ctx}: release drains to idle after {} ms", RETRY_RELEASE_HOLD_MS + RETRY_FADE_OUT_MS);
                        }
                        RetryHold::Idle => {
                            assert!(!fired, "{ctx}: idle never fires");
                            assert_eq!(probe, RetryHold::Idle, "{ctx}: idle stays idle");
                        }
                    }
                    hold = probe;
                }
                _ => {
                    let before_progress = hold.progress_with(now, hold_ms);
                    let dt = [0.0, 0.5, 5.0, 50.0, 199.0, 200.0, 250.0, 400.0][rng.below(8)];
                    now += dt;
                    let progress = hold.progress_with(now, hold_ms);
                    assert!(progress.is_finite() && (0.0..=1.0).contains(&progress), "{ctx}: progress {progress} at {now}");
                    match hold {
                        RetryHold::Idle => assert_eq!(progress, 0.0, "{ctx}: idle progress"),
                        RetryHold::Holding { .. } => assert!(progress + 1e-12 >= before_progress, "{ctx}: holding progress fell from {before_progress} to {progress}"),
                        RetryHold::Released { .. } => assert!(progress <= before_progress + 1e-12, "{ctx}: released progress rose from {before_progress} to {progress}"),
                    }
                    if let RetryHold::Holding { since, from } = hold {
                        let needed = hold_ms * (1.0 - from);
                        if needed > 2e-6 {
                            let mut early = hold;
                            assert!(!early.fired_with(since + needed - 1e-6, hold_ms), "{ctx}: fires before the hold completes");
                            assert_eq!(early, hold, "{ctx}: an early probe leaves the hold unchanged");
                        }
                        let mut done = hold;
                        assert!(done.fired_with(since + needed + 1e-6, hold_ms), "{ctx}: misses the hold completion");
                        assert_eq!(done, RetryHold::Idle, "{ctx}: completing a hold fires once and clears it");
                    } else if let RetryHold::Released { at, progress } = hold {
                        let mut before_drain = hold;
                        assert!(!before_drain.fired_with(at + RETRY_RELEASE_HOLD_MS - 1e-6, hold_ms), "{ctx}: release drains for {} ms", RETRY_RELEASE_HOLD_MS);
                        assert_eq!(before_drain, hold, "{ctx}: release drains too early");
                        assert!((hold.progress_with(at + RETRY_RELEASE_HOLD_MS - 1e-6, hold_ms) - progress).abs() < 1e-12, "{ctx}: released progress holds before the drain");
                        let mut drained = hold;
                        assert!(!drained.fired_with(at + RETRY_RELEASE_HOLD_MS + RETRY_FADE_OUT_MS + 1e-6, hold_ms), "{ctx}: drain completion never fires");
                        assert_eq!(drained, RetryHold::Idle, "{ctx}: the release drain clears to idle");
                        assert!(hold.progress_with(at + RETRY_RELEASE_HOLD_MS + RETRY_FADE_OUT_MS + 1e-6, hold_ms).abs() < 1e-12, "{ctx}: released progress reaches zero");
                    }
                }
            }
            let progress = hold.progress_with(now, hold_ms);
            assert!(progress.is_finite() && (0.0..=1.0).contains(&progress), "{ctx}: final progress {progress}");
            if matches!(hold, RetryHold::Idle) {
                assert_eq!(progress, 0.0, "{ctx}: idle progress");
                let mut idle = hold;
                assert!(!idle.fired_with(now, hold_ms), "{ctx}: idle never fires");
            }
        }
    }
}
