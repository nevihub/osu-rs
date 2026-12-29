//! Window events, settings changed live, and the system cursor.
use super::*;

/// The HUD's hold-for-menu button takes a mouse press on it while `AlwaysShowHoldForMenuButton` is on: the press begins the hold (the same
/// `Progress` the pause key moves) and neither it nor its release reaches the judge, as `HoldButton.OnMouseDown` returns true. A press needs
/// no other button held (`Buttons.Count() == 1`). Returns whether the event was taken.
// lazer: osu.Game/Screens/Play/HUD/HoldForMenuButton.cs HoldButton.OnMouseDown, OnMouseUp
#[allow(clippy::too_many_arguments)]
pub(super) fn hold_mouse_event(hud: Option<&crate::lazer_hud::LazerHud>, playing: bool, pointer: [f32; 2], hold: &mut crate::play_keys::RetryHold, started: &mut Option<Button>, held: (bool, bool), now_ms: f64, button: Button, down: bool) -> bool {
    if !matches!(button, Button::MouseLeft | Button::MouseRight) {
        return false;
    }
    if !down {
        if *started == Some(button) {
            // AbortConfirm (`!e.HasAnyButtonPressed`)
            *started = None;
            hold.release_with(now_ms, crate::settings::hold_delay());
            return true;
        }
        return false;
    }
    if !playing || !crate::settings::show_hold_button() || !hud.is_some_and(|h| h.hold_button_hit(pointer, true)) {
        return false;
    }
    if started.is_none() && !held.0 && !held.1 {
        *started = Some(button);
        hold.press(now_ms, crate::settings::hold_delay());
    }
    true
}

/// Whether the results screen opens now. lazer: Player.checkScoreCompleted / the fail path: a failed play goes to the
/// fail screen only, it never completes (no results, no pass saved).
/// Whether R picks Retry on the pause and fail screens. Stable: yes. Lazer: no (`GameplayMenuOverlay.OnPressed` binds
/// only Back, Select and the previous/next arrows; retrying is the quick-retry key or the Retry button).
// lazer: GameplayMenuOverlay.OnPressed
pub(super) fn overlay_retry_key(controls: crate::settings::Controls) -> bool {
    controls == crate::settings::Controls::Stable
}

/// What a key does on the results screen.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum ResultsKey {
    Back,
    Retry,
    /// The quick-retry key went down: the hold begins.
    RetryHold,
}

/// Stable: Esc or Enter go back, R plays again. Lazer: Esc goes back (`GlobalAction.Back`), the quick-retry key plays
/// again, Enter (`GlobalAction.Select`) only toggles the statistics panel, and R is not bound.
// lazer: ResultsScreen.OnPressed (QuickExit, Select), HotkeyRetryOverlay (retry on the QuickRetry key)
// This is the stable-look results screen, which has no statistics panel (so Enter does nothing with the lazer keys); the quick-retry key
// starts the hold (`BeginConfirm`) and `tick_retry_hold` restarts when it is full. lazer's own results screen (Presentation=Lazer,
// `menu_screen.rs`) has the same hold and Enter toggling the statistics.
pub(super) fn results_key(controls: crate::settings::Controls, code: KeyCode, quick_retry: KeyCode) -> Option<ResultsKey> {
    use crate::settings::Controls;
    match (controls, code) {
        (_, KeyCode::Escape) | (Controls::Stable, KeyCode::Enter) => Some(ResultsKey::Back),
        (Controls::Stable, KeyCode::KeyR) => Some(ResultsKey::Retry),
        (Controls::Lazer, c) if c == quick_retry => Some(ResultsKey::RetryHold),
        _ => None,
    }
}

impl App {
    pub(crate) fn overlay_pointer(&self) -> Option<[f32; 2]> {
        self.exits_with_overlay().then_some(self.pointer)
    }

    /// The window stopped being the foreground window.
    fn focus_lost(&mut self) {
        // The play waits while another window has the focus; held keys cannot be released from here.
        // Clear the focus flag first, so the queued reports and the pause never warp the host cursor
        // (another window owns the desktop pointer now).
        self.feed.sens.focused = false;
        self.clear_early_redraw();
        // Reports stamped before the loss are still judged first, as for any other window event.
        self.drain_input();
        self.forget_held_keys();
        // Timed, muted autoplay runs unattended. Window activation can briefly lose focus on startup.
        if self.args.auto && self.args.mute && self.args.exit_after.is_some() {
            return;
        }
        match self.pause.flow {
            PauseFlow::Resuming => {
                // lazer: Player.Pause while IsResuming: CancelResume, then the PauseOverlay again
                self.open_pause();
            }
            PauseFlow::Playing | PauseFlow::FocusPending if self.screen == PlayPhase::Play => {
                // lazer: Player.updatePauseOnFocusLostState: no pause during a break, and a pause the
                // cooldown refuses is rescheduled until it can happen (see `tick_focus_pause`)
                if self.in_break() || self.pause_cooldown_active() {
                    let next = self.pause.flow.defer_focus_pause();
                    self.pause.flow = next;
                } else if self.lazer_overlays() {
                    // lazer: Player.OnDeactivated pauses and shows the PauseOverlay
                    self.open_pause();
                } else {
                    self.toggle_pause();
                    self.notify("paused: the window lost the focus");
                }
            }
            _ => {}
        }
    }

    /// The window became the foreground window again.
    fn focus_gained(&mut self) {
        // lazer: Player.updatePauseOnFocusLostState. A pause deferred out of a break or pause cooldown
        // that became due while unfocused (perhaps during a stalled frame) happens before focus return
        // cancels it, and before the queued reports after the regain can reach gameplay.
        self.tick_focus_pause();
        let next = self.pause.flow.cancel_focus_pause();
        self.pause.flow = next;
        self.feed.sens.focused = true;
        self.clear_early_redraw();
        self.drain_input();
    }

    pub(crate) fn window_event(&mut self, event: WindowEvent) {
        if let WindowEvent::Focused(focused) = &event {
            if *focused {
                self.focus_gained();
            } else {
                self.focus_lost();
            }
            return;
        }
        // Anything the input thread stamped before this event is judged first, so a seek, pause or focus change
        // below never gets in front of a press that came earlier.
        self.drain_input();
        match event {
            // During a play the close still ends the program at once (as before). Lazer's AttemptExit instead
            // walks back to the main menu and confirms there (`PerformFromMenuRunner` + `MainMenu.OnExiting`);
            // that needs the window owner's play-ended handling, a proposal in the report.
            WindowEvent::CloseRequested => self.finish(PlayEnd::Closed),
            WindowEvent::Resized(s) => {
                crate::diag::window_resized(s.width, s.height);
                if let Some(r) = self.renderer.as_mut() {
                    r.resize(s.width, s.height);
                }
                // An actual geometry change (Alt+Enter, fullscreen to a smaller window) rebases the virtual
                // cursor onto the drawn cursor at the new geometry at once, before any stationary tap can
                // judge at the stale pre-resize place or at the hidden physical cursor's sample.
                let bounds = self.sens_bounds().or(Some([s.width as f32, s.height as f32]));
                if self.raw_mode_active() {
                    crate::scaling::update((s.width, s.height));
                }
                self.sens_rebase_for_resize(bounds);
            }
            WindowEvent::CursorMoved { position, .. } => {
                // The raw queue, the relative route's seed and the window's edges are all in surface pixels.
                let os = crate::scaling::surface_position(position);
                self.feed.sens.os.note(os);
                // While relative mode owns the play (or the resume overlay), the raw drain sets `pointer` to
                // the virtual cursor, so window-space hit-tests judge where the cursor is drawn; winit's OS
                // position would only diverge from it. Everywhere else — high precision off, the menus, the
                // pause and settings overlays, a replay, the winit fallback — the OS pointer stands, as before.
                if !(self.feed.sens.relative && (self.screen == PlayPhase::Play || self.pause.flow.waiting())) {
                    self.pointer = [position.x as f32, position.y as f32];
                }
                if let Some(m) = self.watch.menus.as_mut() {
                    m.mouse_move(position.x as f32, position.y as f32);
                }
                if self.screen != PlayPhase::Play && !self.pause.flow.waiting() {
                    self.sel = None;
                    if self.lazer_overlay_up()
                        && let Some(m) = self.overlays.menus.as_mut()
                    {
                        m.mouse_move(position.x as f32, position.y as f32);
                    }
                    return;
                }
                self.os_cursor_after_exit(os);
                // Winit owns the mouse moves while high precision mouse is off (whether or not the raw thread
                // runs for the keyboard stamps), and when there is no raw thread at all.
                if !self.feed.sens.relative
                    && let Some(r) = self.renderer.as_ref()
                    && self.play
                    && self.watch.replay.is_none()
                {
                    let cursor = r.screen_to_playfield([position.x as f32, position.y as f32]);
                    self.winit_event(InputKind::Move { cursor });
                }
            }
            // framework: `CursorInWindow` going false clears hover in every tree the window feeds (the replay
            // overlay's always, the play menus' while an overlay is up, as their CursorMoved arms above)
            WindowEvent::CursorLeft { .. } => {
                if let Some(m) = self.watch.menus.as_mut() {
                    m.mouse_leave();
                }
                if self.screen != PlayPhase::Play
                    && !self.pause.flow.waiting()
                    && self.lazer_overlay_up()
                    && let Some(m) = self.overlays.menus.as_mut()
                {
                    m.mouse_leave();
                }
            }
            // lazer: Screens/Play/GameplayScrollWheelHandling. While the gameplay clock is paused the wheel adjusts the volume; while it runs it
            // does too, unless `MouseDisableWheel` is on (then the scroll is swallowed; Alt+scroll was taken by the global handler already).
            WindowEvent::MouseWheel { delta, .. } if matches!(self.screen, PlayPhase::Play | PlayPhase::Pause | PlayPhase::Fail) => {
                let (delta, precise) = crate::scroll_input::from_winit(&delta);
                let n = delta.y;
                let paused = self.pause.flow.paused() || self.screen != PlayPhase::Play;
                if crate::scroll_input::gameplay_volume(n, paused, crate::settings::mouse_disable_wheel()) {
                    let window = self.renderer.as_ref().map_or([1280.0, 720.0], |r| {
                        let (w, h) = r.size();
                        [w as f32, h as f32]
                    });
                    crate::lazer_volume::adjust(osu_lazer::volume::VolumeAction::IncreaseVolume, n, precise, window);
                }
            }
            WindowEvent::MouseInput { state, button, .. } => {
                // The raw thread owns the mouse buttons only while high precision mouse is in force; with it
                // off, or with no raw thread (off Windows, where only the motion is relative), winit's buttons
                // judge, at the raw thread's stamp when it has one.
                let down = state == ElementState::Pressed;
                self.feed.sens.clicks.arrived = self.take_window_click(button, down);
                self.handle_winit_mouse_input(button, down, self.feed.sens.relative && self.feed.sens.raw_thread_active);
                self.feed.sens.clicks.arrived = None;
                self.drain_input(); // the keys that waited behind this click
            }
            WindowEvent::KeyboardInput { event, .. } => {
                if let PhysicalKey::Code(code) = event.physical_key {
                    self.key(code, event.state == ElementState::Pressed, event.repeat);
                }
            }
            WindowEvent::RedrawRequested => self.frame(),
            _ => {}
        }
    }

    /// The input thread has something: it is judged now, not at the next frame.
    pub(crate) fn user_event(&mut self) {
        self.drain_input();
    }

    // hook (options/overlay): what the options panel changes while a play is up.
    /// Gives the play the settings the options panel changed: offset, all four volumes, the frame-rate cap,
    /// the cursor size and the high-precision mouse mode. (Exclusive audio and the skin start
    /// with the next play.) The mode syncs at once (`sync_raw_mode`); the sensitivity slider keeps following
    /// the retained setting as before (hidden greyed while high precision mouse is off).
    pub(crate) fn apply_settings(&mut self, s: &crate::settings::Settings) {
        self.sync_raw_mode();
        let fixed_ms = self.timing.platform_ms + s.offset_ms + offsets::tempo_offset_ms(self.rate, self.music.pitch_kept);
        if (fixed_ms - self.timing.offsets.fixed_ms).abs() > 1e-6 {
            self.checks.valid = false;
        }
        self.timing.offsets.fixed_ms = fixed_ms;
        if !self.args.mute {
            self.sound.settings.update_volumes(s);
            crate::track_fx::set_volumes(&self.audio, &self.sound.settings);
        }
        if let Some(r) = &mut self.renderer {
            r.set_present_mode(self.args.present_for(s.frame_limit));
        }
        self.flush_frame_mouse();
        self.feed.mouse_buttons = !(self.args.no_mouse_buttons || s.disable_mouse_buttons);
        self.configure_cursor(s);
    }

    pub(super) fn configure_cursor(&mut self, s: &crate::settings::Settings) {
        if let Some(l) = self.legacy.as_mut() {
            l.apply_play_settings(s, self.pf.map.difficulty.cs, &mut self.trail);
        } else {
            let mode = crate::cursor::TrailMode::Spaced { interval: crate::cursor::argon_interval(self.gameplay_cursor_scale()), avoid_near_cursor: false };
            self.trail.set_mode(mode, 300.0);
        }
    }

    /// lazer: OsuCursor.CalculateCursorScale for the play's map (`GameplayCursorSize`, `AutoCursorSize`).
    pub(super) fn gameplay_cursor_scale(&self) -> f32 {
        let s = crate::settings::current();
        osu_lazer::playfield::Playfield::cursor_scale_for(s.cursor_size, s.auto_cursor_size, self.pf.map.difficulty.cs)
    }

    pub(crate) fn draws_menu_cursor(&self) -> bool {
        if self.screen != PlayPhase::Play && !self.pause.flow.waiting() && self.ui.as_ref().is_some_and(|ui| ui.tex.contains_key("cursor")) {
            return true;
        }
        match self.screen {
            PlayPhase::Play => self.watch.menus.as_ref().is_some_and(|m| m.draws_menu_cursor()),
            PlayPhase::Pause | PlayPhase::Fail if !self.pause.flow.waiting() => self.overlays.menus.as_ref().is_some_and(|m| m.draws_menu_cursor()),
            _ => false,
        }
    }

    /// Gameplay, click-to-resume and the lazer pause/fail menus supply their own cursors.
    pub(crate) fn want_cursor(&self) -> bool {
        !self.draws_menu_cursor() && (!self.hides_cursor() || (self.screen != PlayPhase::Play && !self.pause.flow.waiting()))
    }

    /// Whether the play takes the place of the pointer. lazer: `DrawableRuleset.ProvidingUserCursor` is false once a replay is loaded
    /// (Auto is one too), so the player's own cursor stays usable while watching.
    /// In replay mode the menu cursor follows that pointer independently of the recorded playfield cursor.
    pub(super) fn hides_cursor(&self) -> bool {
        self.play && self.watch.replay.is_none() && !self.args.auto
    }
}
