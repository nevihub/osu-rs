//! Play input handling: the play's keys, pause, and lazers pause/fail/replay overlays over a play.

use super::*;

impl App {
    pub(super) fn key(&mut self, code: KeyCode, pressed: bool, repeat: bool) {
        if let Some(m) = self.watch.menus.as_mut() {
            m.key_activity(pressed, repeat);
        }
        if matches!(code, KeyCode::AltLeft | KeyCode::AltRight) {
            self.modifiers.alt = pressed;
        }
        if matches!(code, KeyCode::ControlLeft | KeyCode::ControlRight) {
            self.modifiers.ctrl = pressed;
        }
        if matches!(code, KeyCode::ShiftLeft | KeyCode::ShiftRight) {
            self.modifiers.shift = pressed;
            if !pressed { self.end_fast_forward(); }
        }
        if pressed && self.consistency_key(code, repeat) { return; }
        // lazer: ReplayOverlay.OnPressed(GlobalAction.ToggleReplaySettings): Ctrl+H
        if pressed && !repeat && code == KeyCode::KeyH && self.modifiers.ctrl && self.screen == PlayPhase::Play && let Some(m) = self.watch.menus.as_mut() {
            m.toggle_settings();
            return;
        }
        // With the raw input thread, Z and X come from it (stamped when Windows reported them), not from here.
        if self.feed.raw.is_none() {
            // hook (options/overlay): the two keys are the ones in the settings (Z and X unless rebound)
            match crate::settings::button_of_key(code) {
                Some(false) => self.winit_event(InputKind::Button { button: Button::Z, down: pressed }),
                Some(true) => self.winit_event(InputKind::Button { button: Button::X, down: pressed }),
                None => {}
            }
        }
        if self.lazer_overlay_key(code, pressed, repeat) {
            return;
        }
        let keys = crate::keys::active();
        // lazer: `ReplayPlayer`'s `FastForwardReplay` doubles `UserPlaybackRate` while the key is held and gives it back on release.
        if (code == KeyCode::ShiftLeft || code == KeyCode::ShiftRight) && self.watching_replay() && self.screen == PlayPhase::Play {
            if pressed && !repeat && self.watch.before_fast_forward.is_none() {
                let user_rate = self.replay_user_rate();
                self.watch.before_fast_forward = Some(user_rate);
                self.set_replay_user_rate(user_rate * 2.0);
            }
            return;
        }
        if !pressed {
            if code == keys.quick_retry {
                self.holds.retry.release_with(self.clock_ms(), crate::settings::hold_delay());
            }
            // lazer: HoldButton.OnReleased(Back / PauseGameplay): AbortConfirm
            if code == keys.pause {
                self.holds.pause.release_with(self.clock_ms(), crate::settings::hold_delay());
            }
            return;
        }
        // lazer: `HotkeyRetryOverlay` is a child of the gameplay clock and stays live while the fail animation runs (`Player.onFailComplete`
        // stops the clock only after its 2.5 s), so the quick-retry key starts its hold there too.
        if code == keys.quick_retry && self.fail_sweep_live() {
            if !repeat {
                self.holds.retry.press(self.clock_ms(), crate::settings::hold_delay());
            }
            return;
        }
        if self.screen != PlayPhase::Play {
            return self.menu_key(code, repeat);
        }
        // The two hit keys are not hotkeys, whatever they are bound to.
        if crate::settings::button_of_key(code).is_some() {
            return;
        }
        let live = self.fail_at.is_none();
        // osu-rs practice tools over the replay's shared analysis (`replay_stats`), for every
        // replay the player is playing (a watched replay, an own play rewatched, autoplay):
        // F8/F9 seek 1000 ms before the previous/next mistake (Shift held also stops at 50s
        // and 100s), F6 leaves the replay and practises the nearest mistake's section. No
        // analysis (an Autopilot replay, say) or no mistake (autoplay's perfect play): the
        // keys do nothing.
        let mistake_keys = self.watch.replay.is_some() && !crate::edition::pure();
        if mistake_keys && (code == crate::replay_stats::PREV_MISTAKE_KEY || code == crate::replay_stats::NEXT_MISTAKE_KEY) {
            if !repeat
                && live
                && let t = self.map_time()
                && let Some(to) = self.watch.stats.mistake_seek(t, code == crate::replay_stats::NEXT_MISTAKE_KEY, self.modifiers.shift || self.watch.before_fast_forward.is_some(), self.lead_in)
            {
                self.seek_to(to);
            }
            return;
        }
        if mistake_keys && code == crate::replay_stats::PRACTICE_THIS_KEY {
            if !repeat && live {
                self.practice_this_mistake();
            }
            return;
        }
        // lazer: ReplayPlayer.OnPressed (the default bindings of `GlobalAction.TogglePauseReplay`, `StepReplayBackward` / `Forward` and
        // `SeekReplayBackward` / `Forward`); they replace the practice keys of the same name while a replay is watched
        if self.watching_replay() {
            match code {
                KeyCode::Space if !repeat => {
                    self.toggle_pause();
                    return;
                }
                KeyCode::Comma | KeyCode::Period => {
                    // lazer: `StepFrame` stops the clock, then seeks to the neighbouring frame
                    if !self.pause.flow.paused() {
                        self.toggle_pause();
                    }
                    let t = self.map_time();
                    if let Some(to) = self.watch.replay.as_ref().and_then(|r| r.step_frame_time(t, if code == KeyCode::Comma { -1 } else { 1 })) {
                        self.seek_to(to);
                    }
                    return;
                }
                KeyCode::ArrowLeft | KeyCode::ArrowRight if live => {
                    // lazer: `SeekInDirection(+-5 * UserPlaybackRate)` seconds, within the map's last object
                    let to = (self.map_time() + if code == KeyCode::ArrowLeft { -1.0 } else { 1.0 } * 5.0 * self.replay_user_rate() * 1000.0).clamp(0.0, self.pf.end_ms());
                    self.seek_to(to);
                    return;
                }
                _ => {}
            }
        }
        // The keys stable binds (the user's own bindings, see [`crate::keys`]).
        if code == keys.pause {
            // lazer: HoldForMenuButton.HoldButton.OnPressed ignores key repeats before either Back/Pause action.
            if repeat {
                return;
            }
            // lazer: HoldButton.OnPressed: with `AlwaysRequireHoldingForPause` the pause waits for `UIHoldActivationDelay` (BeginConfirm), else it is
            // at once (Confirm).
            if live && crate::play_keys::pause_key_action(crate::settings::require_hold()) == crate::play_keys::PauseKeyAction::BeginHold {
                self.holds.pause.press(self.clock_ms(), crate::settings::hold_delay());
                return;
            }
            // stable: opens the pause menu (Continue, Retry, Back); leaving is from there.
            if live {
                // lazer: Player.Pause (`!IsResuming && PauseCooldownActive` refuses the pause)
                if self.pause_cooldown_active() {
                    return;
                }
                self.holds.confirm = Some(0.0);
            }
            return self.open_pause();
        }
        if code == keys.skip {
            if !repeat {
                self.skip_intro();
            }
            return;
        }
        if code == keys.quick_retry {
            if !repeat && live {
                self.holds.retry.press(self.clock_ms(), crate::settings::hold_delay());
            }
            return;
        }
        // lazer cycles it with Ctrl+F7 on every screen (`play_keys::cycles_frame_sync`).
        if code == keys.frame_limiter && !crate::edition::pure() {
            if !repeat {
                let next = crate::play_keys::next_frame_limit(crate::settings::frame_limit());
                crate::settings::update(|s| s.frame_limit = next);
                self.notify(format!("frame limiter: {}", next.label()));
            }
            return;
        }
        if code == keys.disable_mouse {
            if !repeat {
                self.toggle_mouse_buttons();
            }
            return;
        }
        if code == keys.toggle_scoreboard {
            if !repeat {
                self.board.show = !self.board.show;
            }
            return;
        }
        // shortcut: stable's keyScreenshot (F12) has nothing to act on here (no screenshot);
        // keyVolumeIncrease / keyVolumeDecrease (Up, Down) stay the practice AR keys below.
        match code {
            _ if (code == keys.increase_offset || code == keys.decrease_offset) && !self.critical_settings_allowed() => {}
            _ if code == keys.increase_offset => self.nudge_beatmap_offset(offsets::key_step_ms(self.modifiers.alt)),
            _ if code == keys.decrease_offset => self.nudge_beatmap_offset(-offsets::key_step_ms(self.modifiers.alt)),
            // Keep the bound offset keys and replay transport above, skip practice shortcuts.
            _ if crate::edition::pure() => {}
            KeyCode::NumpadAdd => self.nudge_beatmap_offset(offsets::key_step_ms(self.modifiers.alt)),
            KeyCode::NumpadSubtract => self.nudge_beatmap_offset(-offsets::key_step_ms(self.modifiers.alt)),
            // lazer: GlobalActionContainer.cs EditorSeekToPreviousBookmark / EditorSeekToNextBookmark.
            KeyCode::ArrowLeft | KeyCode::ArrowRight if live && self.modifiers.alt => {
                if !repeat {
                    self.seek_bookmark(code == KeyCode::ArrowLeft);
                }
            }
            KeyCode::ArrowLeft if live => self.seek_by(-SEEK_MS),
            KeyCode::ArrowRight if live => self.seek_by(SEEK_MS),
            KeyCode::BracketLeft | KeyCode::BracketRight => {
                // Round away the drift of repeated 0.05 steps only for the speed keys.
                let delta = if code == KeyCode::BracketLeft { -RATE_STEP } else { RATE_STEP };
                self.set_rate(((self.rate + delta) * 100.0).round() / 100.0);
            }
            KeyCode::F1 if !repeat => self.debug = !self.debug,
            KeyCode::Comma => self.nudge_offset(-1.0),
            KeyCode::Period => self.nudge_offset(1.0),
            KeyCode::KeyI if !repeat => self.set_loop_point(false),
            KeyCode::KeyO if !repeat => self.set_loop_point(true),
            KeyCode::KeyP if !repeat => self.clear_loop(),
            // Each step builds the whole map again, so a held key does not repeat.
            KeyCode::ArrowUp if live && !repeat => self.nudge_difficulty(Knob::Ar, DIFFICULTY_STEP),
            KeyCode::ArrowDown if live && !repeat => self.nudge_difficulty(Knob::Ar, -DIFFICULTY_STEP),
            KeyCode::PageUp if live && !repeat => self.nudge_difficulty(Knob::Cs, DIFFICULTY_STEP),
            KeyCode::PageDown if live && !repeat => self.nudge_difficulty(Knob::Cs, -DIFFICULTY_STEP),
            KeyCode::KeyT if !repeat => self.toggle_pitch(),
            KeyCode::KeyU if !repeat => self.show_ur = !self.show_ur,
            KeyCode::KeyM if !repeat => self.toggle_mouse_buttons(),
            _ => {}
        }
    }

    /// Milliseconds on a steady clock, for the quick-retry hold.
    /// True while lazer's fail animation runs (the gameplay clock has not stopped yet).
    // lazer: Player.cs onFailComplete (`GameplayClockContainer.Stop()` ends the sweep, 2.5 s after `FailAnimationContainer.Start`)
    pub(super) fn fail_sweep_live(&self) -> bool {
        fail_sweep_live_at(self.screen, self.fail_started.map(|s| s.elapsed()))
    }

    pub(super) fn clock_ms(&self) -> f64 {
        self.start.elapsed().as_secs_f64() * 1000.0
    }

    /// Mouse buttons hit or do not hit (stable: `keyDisableMouseButtons`; here also M).
    pub(super) fn toggle_mouse_buttons(&mut self) {
        self.flush_frame_mouse();
        self.feed.mouse_buttons = !self.feed.mouse_buttons;
        // lazer: OsuGame / GlobalAction.ToggleGameplayMouseButtons flips the saved OsuSetting.MouseDisableButtons
        let disabled = !self.feed.mouse_buttons;
        crate::settings::update(|s| s.disable_mouse_buttons = disabled);
        // RulesetInputManager.Handle filters new downs. Changing the setting
        // neither releases accepted buttons nor presses ignored ones.
        self.notify(format!("mouse buttons {}", if self.feed.mouse_buttons { "hit" } else { "do not hit" }));
    }

    /// The skip key: during the intro, to a second before the gameplay start (see [`crate::play_keys::skip_target`]).
    /// Nothing is skipped over, so the play stays a score (`seek_to` would clear that).
    pub(super) fn skip_intro(&mut self) {
        if self.pause.flow.paused() || self.fail_at.is_some() {
            return;
        }
        let first = self.pf.map.objects.first().map(|o| (o.start_time, o.time_preempt));
        if let Some(target) = crate::play_keys::skip_target_from(first, self.map_time(), self.lead_in) {
            let scorable = self.score.scorable;
            let valid = self.checks.valid;
            self.seek_to(target);
            self.score.scorable = scorable;
            self.checks.valid = valid;
        }
    }

    /// Z, X, the mouse buttons, Alt and Ctrl count as released (the window lost the focus, or an overlay took the keys);
    /// the quick-retry and pause holds abort, and a replay's Shift fast-forward gives its rate back.
    // lazer: Player.updatePauseOnFocusLostState's focus loss: the framework releases every held key, so the hold
    // overlays abort their confirm (`HoldToConfirmContainer.AbortConfirm`) and no key stays down over the alt-tab.
    pub(super) fn forget_held_keys(&mut self) {
        self.settle_window_click();
        self.flush_frame_mouse();
        self.input.z = false;
        self.input.x = false;
        self.input.mouse_left = false;
        self.input.mouse_right = false;
        // lazer: PassThroughInputManager.syncReleasedInputs. During a break or the pause
        // cooldown, focus can return without a resume step to release the live HUD keys.
        if self.play && !self.pause.flow.paused() && self.watch.replay.is_none() {
            self.key_overlay.observe_counting(&self.input, self.map_time(), false);
        }
        self.modifiers.alt = false;
        self.modifiers.ctrl = false;
        self.modifiers.shift = false;
        self.holds.mouse = None;
        self.end_fast_forward();
        let now = self.clock_ms();
        self.holds.retry.release_with(now, crate::settings::hold_delay());
        self.holds.pause.release_with(now, crate::settings::hold_delay());
        self.resume.cursor = None;
        // Focus loss releases held buttons, but the window can still deliver a copy of a raw
        // resume click. Keep only pending copies until the mouse handler consumes or expires them.
        if self.feed.sens.focused || self.resume.left_down_balance <= 0 {
            self.resume.left_down_balance = 0;
            self.resume.left_down_at = None;
        }
        self.resume.hud_button = None;
        self.feed.feeder.clear_held_before_pause();
        if let Some(m) = self.overlays.menus.as_mut() {
            m.release_held_inputs();
        }
    }

    /// An overlay (options, settings) opened over the play: the play pauses through the pause key's own path (`open_pause`), and
    /// the keys held for it count as released, as they do when the window loses the focus.
    pub(crate) fn pause_for_options(&mut self) {
        self.forget_held_keys();
        if (!self.pause.flow.paused() && self.screen == PlayPhase::Play) || self.pause.flow.waiting() {
            // shortcut: lazer keeps the resume target under the settings panel and the panel takes the clicks over it; here the
            // pause menu comes back instead, so a click on the panel never resumes the play behind it. Upgrade when overlays share
            // one input order with the resume target.
            self.open_pause();
        }
    }

    /// Esc during a play: the pause menu.
    pub(super) fn open_pause(&mut self) {
        // Stable's fail slowdown is not pausable: the fail screen follows it on its own.
        if self.stable_fail_sweeping() {
            return;
        }
        // Leaving focused relative play for the pause menu (the settings panel reaches here through
        // `pause_for_options`): hand the virtual position to the host cursor before it is forgotten, so the
        // menu's pointer stands where the drawn cursor was. A focus-loss pause never warps (`sens.focused`
        // is already cleared there). Movements in the pause menu are OS-driven and not fed to the play, so
        // the next segment reseeds the virtual cursor from the OS cursor.
        self.hand_off_relative_cursor();
        self.feed.sens.cursor.reset();
        let flow = self.pause.flow;
        if !flow.paused() {
            self.toggle_pause();
        }
        let next = if self.pause.flow.paused() { flow.on_pause() } else { flow };
        self.pause.flow = next;
        self.screen = PlayPhase::Pause;
        self.sel = None;
        self.resume.cursor = None;
        if self.lazer_overlays() {
            // lazer: Player.Pause shows the PauseOverlay (CancelResume hides the resume overlay)
            let (retries, info) = (self.lazer_retries(), self.lazer_play_info());
            if let Some(m) = self.overlays.menus.as_mut() {
                m.show_pause(retries, info);
                m.mouse_move(self.pointer[0], self.pointer[1]);
            }
        }
        if let Some(w) = &self.window {
            w.set_cursor_visible(self.want_cursor());
        }
    }

    /// Whether the play is in a break at its current time.
    // lazer: BreakTracker.IsBreakTime (`Player.IsBreakTime`)
    pub(super) fn in_break(&mut self) -> bool {
        let t = self.map_time();
        self.pf.break_for_score(t, self.judge.score_completed())
    }

    /// Whether the beatmap offset may change now. The extended edition always allows it.
    // lazer: SubmittingPlayer.cs SubmittingPlayer.AllowCriticalSettingsAdjustment (replays and autoplay use Player's, always true)
    pub(super) fn critical_settings_allowed(&mut self) -> bool {
        if !crate::edition::pure() || self.watch.replay.is_some() || self.args.auto {
            return true;
        }
        !self.pause.flow.paused() && (self.in_break() || self.map_time() - self.pf.gameplay_start_ms() <= 10_000.0)
    }

    /// Whether a pause now would fall inside the cooldown after the last pause.
    // lazer: Player.PauseCooldownActive (the `Playing` state excludes breaks, replays and a failed or passed play)
    pub(super) fn pause_cooldown_active(&mut self) -> bool {
        let t = self.map_time();
        let playing = self.screen == PlayPhase::Play && self.watch.replay.is_none() && self.fail_at.is_none() && !self.pf.break_for_score(t, self.judge.score_completed());
        pause_cooldown_active_at(playing, self.pause.last_at, t)
    }

    /// A focus-loss pause that had to wait (a break, or the pause cooldown) happens as soon as it may.
    // lazer: Player.updatePauseOnFocusLostState (`if (!paused) Scheduler.AddOnce(updatePauseOnFocusLostState)`)
    pub(super) fn tick_focus_pause(&mut self) {
        if !self.pause.flow.focus_pending() {
            return;
        }
        let flow = self.pause.flow;
        if flow != PauseFlow::FocusPending || self.screen != PlayPhase::Play {
            self.pause.flow = flow.cancel_focus_pause();
            return;
        }
        if self.in_break() || self.pause_cooldown_active() {
            return;
        }
        self.pause.flow = flow.cancel_focus_pause();
        if self.lazer_overlays() {
            self.open_pause();
        } else {
            self.toggle_pause();
            self.notify("paused: the window lost the focus");
        }
    }

    /// Presentation=Lazer with the menu's lazer screens: the pause, fail and resume overlays are lazer's (built behind the loader, else on first use).
    pub(super) fn lazer_overlays(&mut self) -> bool {
        if !self.lazer_results() {
            return false;
        }
        if self.overlays.menus.is_none() {
            let Some(size) = self.renderer.as_ref().map(|r| r.size()) else { return false };
            self.overlays.menus = self.overlays.ahead.take().or_else(|| build_overlays(size, self.lazer_field.as_ref()));
            if let Some(m) = self.overlays.menus.as_mut() { m.begin(size) }
        }
        self.overlays.menus.is_some()
    }

    /// A lazer overlay owns the keys and the pointer now (the pause, fail or resume overlay, or the fail animation before the overlay).
    pub(super) fn lazer_overlay_up(&self) -> bool {
        self.screen != PlayPhase::Play && self.overlays.menus.as_ref().is_some_and(|m| m.is_active() || (self.screen == PlayPhase::Fail && self.fail_started.is_some()))
    }

    /// lazer: `Player.RestartCount`.
    pub(super) fn lazer_retries(&self) -> i32 {
        self.stats.d.restarts as i32
    }

    /// lazer: GameplayMenuOverlay.updateInfoText's inputs (`getSongProgress`, the score processor's accuracy).
    pub(super) fn lazer_play_info(&self) -> osu_lazer::overlay::PlayInfo {
        let first = self.pf.first_hit_ms();
        let length = self.pf.end_ms() - first;
        let progress = if length == 0.0 { 0 } else { ((self.map_time() - first) / length * 100.0).clamp(0.0, 100.0) as i32 };
        osu_lazer::overlay::PlayInfo { progress: Some(progress), accuracy: Some(self.judge.snapshot().map_or(0.0, |s| if s.great + s.ok + s.meh + s.miss + s.tick_hit + s.tick_miss + s.tail_hit + s.tail_miss == 0 { 1.0 } else { s.accuracy })) } // lazer's pause shows 100% before the first result
    }

    /// Continue on the pause overlay waits for the orange cursor's confirmation (lazer: `Player.IsResuming`).
    fn begin_resume_wait(&mut self) {
        let next = self.pause.flow.on_resume();
        self.pause.flow = next;
    }

    /// Continue on the pause overlay: `Player.Resume` -> `DrawableRuleset.RequestResume`. The orange cursor asks for a click where the gameplay
    /// cursor was; without a mouse cursor in the window (autoplay, a replay, the pointer outside) the play goes on at once.
    pub(super) fn begin_resume(&mut self) {
        let size = self.renderer.as_ref().map(Renderer::size);
        let at = self.renderer.as_ref().map(|r| r.playfield_to_screen(self.input.cursor));
        // lazer: Player.Resume: a break resumes at once (`breakTracker.IsBreakTime` -> completeResume), without the orange cursor
        let in_break = self.pf.break_for_score(self.map_time(), self.judge.score_completed());
        // lazer: DrawableOsuRuleset.CreateResumeOverlay: Autopilot and Touch Device get the DelayedResumeOverlay (the
        // countdown shows wherever the cursor is and resumes by itself; the clock restarts only when it completes)
        if self.play && self.watch.replay.is_none() && !self.args.auto && !in_break && (self.mods.assist.autopilot || self.args.extras.touch_device) && self.overlays.menus.is_some() {
            self.begin_resume_wait();
            self.resume.cursor = None;
            if let Some(m) = self.overlays.menus.as_mut() {
                m.show_delayed_resume();
            }
            return;
        }
        if let (Some((w, h)), Some(at), true) = (size, at, self.play && self.watch.replay.is_none() && !self.args.auto && self.input.mouse_seen && !in_break) {
            let inside = at[0] >= 0.0 && at[1] >= 0.0 && at[0] <= w as f32 && at[1] <= h as f32;
            if inside && self.overlays.menus.is_none() && crate::settings::presentation() == crate::settings::Presentation::Stable {
                self.begin_resume_wait();
                self.resume.cursor = None;
                self.pf.screen_opened = Some(Instant::now());
                if let Some(w) = &self.window {
                    w.set_cursor_visible(false);
                }
                return;
            }
            if inside && self.overlays.menus.is_some() {
                let scale = self.gameplay_cursor_scale();
                let held = [
                    self.input.z,
                    self.input.x,
                    self.feed.mouse_buttons && self.input.mouse_left,
                    self.feed.mouse_buttons && self.input.mouse_right,
                ];
                self.begin_resume_wait();
                self.resume.cursor = None;
                if let Some(m) = self.overlays.menus.as_mut() {
                    m.show_resume(at, self.pointer, scale, held);
                }
                if let Some(w) = &self.window {
                    w.set_cursor_visible(false);
                }
                return;
            }
        }
        self.close_menu();
    }

    /// One frame of lazer's overlays: the fail overlay after the fail animation, the buttons' answers.
    pub(super) fn tick_lazer_overlays(&mut self) {
        let Some(mut m) = self.overlays.menus.take() else { return };
        if self.screen == PlayPhase::Fail
            && !m.fail_visible()
            && self.fail_started.is_some_and(|s| s.elapsed() >= Duration::from_millis(2500))
        {
            // FailAnimationContainer.OnComplete -> Player.onFailComplete: failOverlay.Show()
            m.show_fail(self.lazer_retries(), self.lazer_play_info());
            m.mouse_move(self.pointer[0], self.pointer[1]);
            if let Some(w) = &self.window {
                w.set_cursor_visible(!m.draws_menu_cursor());
            }
        }
        let mut events = std::mem::take(&mut self.overlays.events);
        events.clear();
        if m.needs_frame() {
            m.frame_into(&self.audio, &mut events);
        }
        self.overlays.events = events;
        self.overlays.menus = Some(m);
        for i in 0..self.overlays.events.len() {
            use crate::lazer_play::PlayMenuEvent;
            match self.overlays.events[i] {
                PlayMenuEvent::Resume => self.begin_resume(),
                PlayMenuEvent::ResumeConfirmed(btn) => {
                    if let Some(button) = btn {
                        self.feed.feeder.block_resume_action(button);
                    }
                    self.close_menu();
                }
                // lazer: Player.Pause while resuming (a completed hold): CancelResume, then the pause overlay shows
                PlayMenuEvent::CancelResume => {
                    self.open_pause();
                }
                // `Player.Restart` through the loader (lazer: a new `PlayerLoader` with the same beatmap)
                PlayMenuEvent::Retry => self.finish(PlayEnd::Retry),
                // `PerformExit`
                PlayMenuEvent::Quit => self.finish(PlayEnd::Esc),
            }
        }
    }

    /// One frame of lazer's replay overlay (built on first use) and what its buttons chose.
    pub(super) fn tick_replay_overlay(&mut self) {
        use osu_lazer::replay_overlay::{seek_target, ReplayOverlayEvent};
        if self.watch.replay.is_none() || !self.play || !matches!(self.screen, PlayPhase::Play | PlayPhase::Pause) || !crate::lazer_select::wanted() {
            return;
        }
        if self.watch.menus.is_none() {
            let (Some(r), Some(message)) = (self.renderer.as_ref(), self.watch.message.as_ref()) else { return };
            let ahead = self.watch.ahead.take().map(|m| m.begin(r.size()));
            let mut menus = match ahead.map_or_else(|| crate::lazer_replay::ReplayMenus::load(r.size(), message), Ok) {
                Ok(m) => m,
                Err(e) => {
                    crate::diag_warn!("replay overlay: {e}");
                    self.watch.message = None;
                    return;
                }
            };
            if self.pointer != [0.0, 0.0] {
                menus.mouse_move(self.pointer[0], self.pointer[1]);
            }
            self.watch.menus = Some(menus);
            if let Some(w) = &self.window {
                w.set_cursor_visible(self.want_cursor());
            }
        }
        let Some(mut m) = self.watch.menus.take() else { return };
        m.sync(self.replay_user_rate(), self.pause.flow.paused());
        m.set_settings_visible(crate::settings::replay_overlay());
        let events = m.frame_live(self.lazer_hud.as_ref().and_then(|h| h.top_right_bottom()), self.feed.sens.focused);
        self.watch.menus = Some(m);
        if self.screen != PlayPhase::Play {
            return;
        }
        for e in events {
            match e {
                // lazer: ReplayPlayer.SeekInDirection
                ReplayOverlayEvent::Seek(a) => {
                    let to = seek_target(self.map_time(), a, self.pf.end_ms());
                    self.seek_to(to);
                }
                // lazer: ReplayPlayer.StepFrame: stops the clock, then seeks to the neighbouring frame
                ReplayOverlayEvent::Step(d) => {
                    if !self.pause.flow.paused() {
                        self.toggle_pause();
                    }
                    let t = self.map_time();
                    if let Some(to) = self.watch.replay.as_ref().and_then(|r| r.step_frame_time(t, d)) {
                        self.seek_to(to);
                    }
                }
                ReplayOverlayEvent::TogglePause => self.toggle_pause(),
                // `UserPlaybackRate`: the user's speed is applied on top of the mods' speed
                ReplayOverlayEvent::Rate(r) => self.set_replay_user_rate(r),
                // `ReplayAnalysisSettings`: persist the five Replay* values (lazer binds them to the ruleset config)
                ReplayOverlayEvent::AnalysisChanged => {
                    if let Some(m) = self.watch.menus.as_ref() {
                        let (click, frame, path, hide, len) = m.analysis_values();
                        crate::settings::update(|s| {
                            s.replay_click_markers = click;
                            s.replay_frame_markers = frame;
                            s.replay_cursor_path = path;
                            s.replay_hide_cursor = hide;
                            s.replay_display_length = len as i32;
                        });
                    }
                }
            }
        }
    }

    /// A key while a lazer overlay is up. True when the overlay took it.
    pub(super) fn lazer_overlay_key(&mut self, code: KeyCode, pressed: bool, repeat: bool) -> bool {
        use crate::lazer_play::{route_overlay_key, OverlayKeyAction, OverlayKeyState};
        // lazer: HotkeyRetryOverlay.OnPressed/OnReleased is a child of the gameplay clock and stays live while the fail
        // animation runs (`Player.onFailComplete` stops the clock only after its 2.5 s); `route_overlay_key` would
        // consume the quick-retry key here because the sweep counts as the overlay being up. Let the press and the
        // release through to the retry hold instead (Escape and the pause key keep their ShowFailNow path).
        let keys = crate::keys::active();
        if self.fail_sweep_live()
            && code == keys.quick_retry
            && code != KeyCode::Escape
            && code != keys.pause
            && self.overlays.menus.as_ref().is_some_and(|m| !m.is_active())
        {
            if !pressed && let Some(m) = self.overlays.menus.as_mut() {
                m.key(code, false);
            }
            return false;
        }
        let state = OverlayKeyState {
            overlay_up: self.lazer_overlay_up(),
            resume_wait: self.pause.flow.waiting(),
            in_pause_phase: self.screen == PlayPhase::Pause,
            pause_key: crate::keys::active().pause,
            fail_animating: self.screen == PlayPhase::Fail && self.fail_started.is_some() && !self.overlays.menus.as_ref().is_some_and(|m| m.fail_visible()),
        };
        match route_overlay_key(self.overlays.menus.as_mut(), state, code, pressed, repeat) {
            OverlayKeyAction::PassThrough => false,
            OverlayKeyAction::Consumed => true,
            OverlayKeyAction::CancelResumeToPause => {
                self.open_pause();
                true
            }
            OverlayKeyAction::ShowFailNow => {
                // Player.OnExiting: the fail animation completes and the overlay shows (`tick_lazer_overlays` waits 2500 ms)
                self.fail_started = Some(Instant::now() - Duration::from_millis(2500));
                true
            }
        }
    }

    pub(super) fn close_menu(&mut self) {
        if let Some(m) = self.overlays.menus.as_mut() {
            m.hide_all();
        }
        let flow = self.pause.flow;
        if self.resume.left_down_balance < 0 {
            self.resume.left_down_balance = 0;
            self.resume.left_down_at = None;
        }
        // With an orange-cursor resume the cursor synced while it was up; a plain Continue (no resume cursor)
        // syncs to the real pointer here instead, so the first hit after resuming is where the mouse is.
        let had_resume_cursor = self.resume.cursor.is_some();
        let synced_cursor = self.resume.cursor.take().or_else(|| {
            self.input.mouse_seen.then(|| self.renderer.as_ref().map(|r| r.screen_to_playfield(self.pointer))).flatten()
        });
        if self.screen == PlayPhase::Pause && flow.paused() {
            if !had_resume_cursor {
                // The pause segment was OS-driven (the virtual cursor was handed off and forgotten in
                // `open_pause`, or never seeded): reseed from the OS cursor the gameplay cursor just synced
                // to, instead of accumulating the next relative delta from a stale point. A confirmed
                // resume keeps continuity: its moves already accumulated the virtual cursor to the target.
                self.feed.sens.cursor.reset();
            }
            if let Some(c) = synced_cursor {
                // lazer: osu-framework PassThroughInputManager.syncMousePosition
                self.input.cursor = c;
                self.input.mouse_seen = true;
            }
            self.toggle_pause();
            let next = if self.pause.flow.paused() { flow.on_resume_cancelled() } else { flow.on_resume_finished() };
            self.pause.flow = next;
        } else {
            self.pause.flow = flow.on_resume_cancelled();
        }
        self.screen = PlayPhase::Play;
        if let Some(w) = &self.window {
            w.set_cursor_visible(self.want_cursor());
        }
    }

    pub(super) fn choose(&mut self, c: crate::screens::Choice) {
        use crate::screens::Choice;
        match c {
            Choice::Continue => self.begin_resume(),
            Choice::Retry => {
                self.restart(false); // lazer: PauseOverlay/FailOverlay OnRetry is `Restart()` (not quick)
                self.close_menu();
            }
            Choice::Back => {
                self.finish(PlayEnd::Esc);
            }
        }
    }

    pub(super) fn menu_kind(&self) -> Option<crate::screens::PauseKind> {
        match self.screen {
            PlayPhase::Pause => Some(crate::screens::PauseKind::Pause),
            PlayPhase::Fail => Some(crate::screens::PauseKind::Fail),
            _ => None,
        }
    }

    /// Keys while the pause, fail or results screen is up. A repeat of the held Escape or pause key is
    /// ignored: it would close the pause menu and a further repeat open it again, flickering it.
    pub(super) fn menu_key(&mut self, code: KeyCode, repeat: bool) {
        let Some(kind) = self.menu_kind() else {
            // Results.
            match results_key(crate::settings::controls(), code, crate::keys::active().quick_retry) {
                Some(ResultsKey::Back) => {
                    self.finish(PlayEnd::Finished);
                }
                Some(ResultsKey::Retry) => {
                    self.restart(false); // lazer: the results Retry button is `Restart()` (not quick)
                    self.close_menu();
                }
                Some(ResultsKey::RetryHold) => self.holds.retry.press(self.clock_ms(), crate::settings::hold_delay()),
                None => {}
            }
            return;
        };
        if self.pause.flow.waiting() {
            if !repeat && (code == KeyCode::Escape || code == crate::keys::active().pause) {
                self.open_pause();
            }
            return;
        }
        let n = kind.choices().len();
        match code {
            KeyCode::ArrowUp => self.sel = Some((self.sel.unwrap_or(0) + n - 1) % n),
            KeyCode::ArrowDown => self.sel = Some((self.sel.unwrap_or(0) + 1) % n),
            KeyCode::Enter => self.choose(kind.choices()[self.sel.unwrap_or(0)]),
            KeyCode::KeyR if overlay_retry_key(crate::settings::controls()) => self.choose(crate::screens::Choice::Retry),
            code if !repeat && (code == KeyCode::Escape || code == crate::keys::active().pause) => {
                if kind == crate::screens::PauseKind::Pause {
                    self.begin_resume();
                } else {
                    self.choose(crate::screens::Choice::Back);
                }
            }
            _ => {}
        }
    }

    pub(super) fn menu_click(&mut self) {
        let Some(r) = self.renderer.as_ref() else { return };
        let (w, h) = r.size();
        let v = crate::screens::View::new(w as f32, h as f32);
        let [px, py] = self.pointer;
        match self.menu_kind() {
            Some(kind) => {
                if let Some(i) = crate::screens::hit_choice(&v, kind, px, py) {
                    self.choose(kind.choices()[i]);
                }
            }
            None => {
                use crate::screens::ResultButton;
                if self.screen == PlayPhase::Results && let Some(click) = self.misses.click((w, h), self.pointer, crate::miss_picker::View::Stable) {
                    if let crate::miss_picker::Click::Practise(range) = click {
                        self.practise_range(range);
                    }
                    return;
                }
                let watched = self.args.auto || self.watch.replay.is_some();
                match self.ui.as_ref().and_then(|ui| crate::screens::result_button_at(ui, &v, watched, self.pointer)) {
                    Some(ResultButton::Retry) => {
                        self.restart(false);
                        self.close_menu();
                    }
                    Some(ResultButton::Replay) => self.watch_result(),
                    None => {
                        let back = self.ui.as_ref().map_or_else(|| crate::screens::back_rect(&v), |ui| crate::screens::back_hit(ui, &v));
                        if back.contains(px, py) {
                            self.finish(PlayEnd::Finished);
                        }
                    }
                }
            }
        }
    }


    /// The frame-rate cap: when the frame just started was due, the one after it is due a period later.
    pub(super) fn schedule_next_frame(&mut self, now: Instant) {
        if let Some(cap) = self.args.active_cap() {
            let period = Duration::from_secs_f64(1.0 / cap);
            // Preserve the phase through ordinary timer jitter. If even the next
            // slot has passed, start a new cadence instead of drawing twice in a burst.
            // The early-redraw experiment keeps the cap's own schedule: it only borrows against it.
            let cost = if self.follows_input() && !self.early_redraw_eligible(Some(cap)) { self.pace.input.cost(now, period) } else { period };
            let due = self.pace.next_frame + cost;
            self.pace.next_frame = if now >= due { now + cost } else { due };
        }
    }
}

/// lazer's overlays of a play over `field`, whose skin the resume cursor wears.
pub(super) fn build_overlays((w, h): (u32, u32), field: Option<&crate::lazer_field::LazerField>) -> Option<crate::lazer_play::PlayMenus> {
    let assets = crate::skin::asset_dir()?;
    let started = Instant::now();
    let fonts = crate::lazer_select::read_fonts(&assets).inspect_err(|e| crate::diag_warn!("lazer overlays: {e}")).ok()?;
    // FontAwesome.Solid.Download: the glyph of the fail overlay's save button (one for the run: a registered picture stays)
    static ICON: std::sync::OnceLock<Option<osu_ui::Texture>> = std::sync::OnceLock::new();
    let icon = ICON.get_or_init(|| osu_ui::icons::IconStore::load(&assets).ok().and_then(|mut s| s.solid('\u{f019}'))).clone();
    let cursor_skin = field.map(|f| (f.skin_is_triangles(), f.legacy_skin()));
    let menus = crate::lazer_play::PlayMenus::new(fonts, &assets, [w as f32, h as f32], icon, cursor_skin);
    crate::say!("timing: lazer pause and fail overlays built in {:.1} ms", started.elapsed().as_secs_f64() * 1000.0);
    Some(menus)
}
