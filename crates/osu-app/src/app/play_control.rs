//! The play's controls: seeking, restarting, the practice tools (speed, section loop, difficulty tweaks)
//! and saving the finished play's score.

use super::*;

/// Only a direct play polls finished imports itself: a menu play's outcome belongs to the menu loop, which also
/// swaps in the refreshed library (`Game::tick_scan`).
pub(super) fn import_poll_wanted(from_menu: bool) -> bool {
    !from_menu
}

/// Whether a kept import line may show now: lazer's notification processing is off exactly while the local user is
/// playing (`Player.updateGameplayState` → `OverlayActivationMode.Disabled`; `NotificationOverlay.Update` holds the
/// post scheduler then). A break, a pause, a fail and the results are on again.
pub(super) fn import_notices_ready(state: crate::input_modes::LocalUserPlayingState) -> bool {
    state != crate::input_modes::LocalUserPlayingState::Playing
}

/// The judge's left/right buttons for `input` as it stands (Z or the left mouse button, X or the right), the same
/// derivation `PlayMode` judges with, for baselining a fresh judge with the keys held through a jump.
fn held_buttons(input: &InputFrame) -> (bool, bool) {
    (input.z || input.mouse_left, input.x || input.mouse_right)
}

/// Whether the move at `i` only places the press after it (`drain_input` puts one in front of each press, with its stamp):
/// the device sent no report then.
fn is_press_position(events: &[TimedInput], i: usize) -> bool {
    events.get(i + 1).is_some_and(|next| matches!(next.kind, InputKind::Button { .. }) && next.stamp_qpc == events[i].stamp_qpc)
}

#[test]
fn only_the_devices_own_moves_count_as_reports() {
    let at = |kind, stamp_qpc| TimedInput { time_ms: 0.0, kind, stamp_qpc };
    let cursor = InputKind::Move { cursor: Default::default() };
    let press = InputKind::Button { button: Button::Z, down: true };
    // A report, a key press with its position, and a mouse packet that both moved and pressed.
    let events = [at(cursor, 1), at(cursor, 2), at(press, 2), at(cursor, 3), at(cursor, 3), at(press, 3)];
    let reports: Vec<usize> = (0..events.len()).filter(|&i| matches!(events[i].kind, InputKind::Move { .. }) && !is_press_position(&events, i)).collect();
    assert_eq!(reports, [0, 3]);
}

// lazer: OsuResumeOverlay.cs OsuResumeOverlayInputBlocker.OnPressed blocks the hit
// behind the cursor. InputTrigger.Activate still observes the action until its release.
fn hud_input(mut judged: InputFrame, resume: Option<Button>) -> InputFrame {
    match resume {
        Some(Button::Z) => judged.z = true,
        Some(Button::X) => judged.x = true,
        Some(Button::MouseLeft) => judged.mouse_left = true,
        Some(Button::MouseRight) => judged.mouse_right = true,
        None => {}
    }
    judged
}

/// The mods' own playback speed (`Mods::rate`), used as the base under a replay's user playback rate.
fn replay_base_rate(mod_rate: f64) -> f64 {
    if mod_rate > 0.0 { mod_rate } else { 1.0 }
}

/// lazer: `PlaybackSettings.UserPlaybackRate` / `MasterGameplayClockContainer.UserPlaybackRate` is a
/// `BindableDouble` with MinValue 0.05, MaxValue 2 and Precision 0.01: the bindable clamps and rounds it (half to even).
fn replay_user_rate_value(user_rate: f64) -> f64 {
    use osu_lazer::replay_overlay::{RATE_MAX, RATE_MIN, RATE_PRECISION};
    let mut v = user_rate.clamp(RATE_MIN, RATE_MAX);
    if RATE_PRECISION > 0.0 {
        v = (v / RATE_PRECISION).round_ties_even() * RATE_PRECISION;
        v = (v * 1e9).round() / 1e9;
        v = v.clamp(RATE_MIN, RATE_MAX);
    }
    v
}

impl App {
    /// Map time now: the music clock plus the offsets (a positive offset puts gameplay time later than the audio, so
    /// the notes come earlier; see [`crate::offsets`]).
    pub(super) fn map_time(&self) -> f64 {
        self.timing.offsets.map_time(self.clock.now_ms(), self.rate)
    }

    /// Starts and stops the sounds the judge asked for.
    pub(super) fn play_sounds(&mut self) {
        let Some(p) = self.sound.player.as_mut() else { return };
        self.judge.take_sounds(&mut self.sound.buf);
        p.apply(&self.audio, &self.sound.buf);
        self.sound.buf.clear();
    }

    // lazer: GameHost.cs populateInputHandlers, WindowsGameHost.cs CreateAvailableInputHandlers,
    // InputManager.cs GetPendingInputs and FrameStabilityContainer.cs UpdateSubTree. The parent
    // delivers keys before the mouse, while the gameplay clock still holds the preceding update.
    pub(super) fn feed_events(&mut self, events: &[TimedInput]) {
        self.feed_from(events, self.input_path());
    }

    pub(super) fn feed_from(&mut self, events: &[TimedInput], path: probe::Path) {
        let time_ms = self.feed.feeder.fed_to();
        if !self.args.lazer_input_timing || !time_ms.is_finite() || self.pause.flow.paused() || self.pause.flow.waiting()
            || self.entry.practice.holding || !self.play || self.screen != PlayPhase::Play || self.watch.replay.is_some() || self.over
        {
            self.apply_events(events, path, true);
            return;
        }
        self.note_reports(events, false);
        let step = self.live_step();
        for (i, &ev) in events.iter().enumerate() {
            if let Some(step) = step {
                self.advance_live(ev.time_ms, step, false);
            }
            if matches!(ev.kind, InputKind::Button { button: Button::Z | Button::X, .. }) {
                self.apply_events(&[ev], path, false);
            } else {
                // Bound pending input if redraws stall even as the window continues to receive motion.
                if self.feed.frame_mouse.len() == DRAIN_BATCH {
                    self.flush_frame_mouse();
                }
                let press_position = matches!(ev.kind, InputKind::Move { .. }) && is_press_position(events, i);
                self.feed.frame_mouse.push(PendingPointer { event: ev, path, press_position });
            }
        }
    }

    pub(super) fn flush_frame_mouse(&mut self) {
        if !self.feed.frame_mouse.is_empty() {
            let mut events = std::mem::take(&mut self.feed.frame_mouse);
            // Keep every position and button in mouse handler order.
            for PendingPointer { event, path, press_position } in events.drain(..) {
                if matches!(event.kind, InputKind::Move { .. }) && !press_position {
                    self.stats.pending_motion.get_or_insert(event.stamp_qpc);
                }
                self.apply_events(&[event], path, false);
            }
            self.feed.frame_mouse = events;
        }
    }

    /// Tells the frame pacing and the stats what the devices sent. Once per event, when it arrives: input held back for
    /// lazer's update timing counts from its report, not from the frame that applies it.
    fn note_reports(&mut self, events: &[TimedInput], direct: bool) {
        for (i, ev) in events.iter().enumerate() {
            match ev.kind {
                InputKind::Move { .. } if is_press_position(events, i) => {}
                InputKind::Move { .. } => {
                    self.pace.input.report(self.feed.qpc.instant_of(ev.stamp_qpc));
                    if direct {
                        self.stats.pending_motion.get_or_insert(ev.stamp_qpc);
                    }
                }
                InputKind::Button { .. } => self.pace.input.press(),
            }
        }
    }

    /// `arriving` means the reports still need counting and use event-time judging.
    fn apply_events(&mut self, events: &[TimedInput], path: probe::Path, arriving: bool) {
        if events.is_empty() || !self.play || self.watch.replay.is_some() {
            return;
        }
        let mut start = 0;
        if self.pause.flow.waiting() {
            while start < events.len() && self.pause.flow.waiting() {
                let ev = events[start];
                start += 1;
                match ev.kind {
                    InputKind::Move { cursor } => {
                        // lazer: DrawableRuleset.cs IsPaused (`UseParentInput = !paused`): overlay moves update only the local cursor,
                        // keeping the gameplay cursor at the pause position if resume is cancelled.
                        self.resume.cursor = Some(cursor);
                        if let Some(pos) = self.renderer.as_ref().map(|r| r.playfield_to_screen(cursor)) {
                            self.pointer = pos;
                            if let Some(m) = self.overlays.menus.as_mut() {
                                m.resume_move(pos);
                            }
                        }
                    }
                    InputKind::Button { button, down } => {
                        let confirmed = self.resume_button_confirmed(button, down);
                        if button == Button::MouseLeft && down && (confirmed || self.pointer_in_client_area()) {
                            self.resume.left_down_balance += 1;
                            self.resume.left_down_at = (self.resume.left_down_balance > 0).then(Instant::now);
                        }
                        self.feed.feeder.track_input(&mut self.input, ev.kind, self.feed.mouse_buttons);
                        if confirmed {
                            self.feed.feeder.block_resume_action(button);
                            if self.args.lazer_input_timing && self.overlays.menus.is_some() {
                                self.resume.hud_button = Some(button);
                            }
                            self.close_menu();
                            if self.args.lazer_input_timing && start < events.len() {
                                // Later events in the same drain are already live gameplay.
                                return self.feed_from(&events[start..], path);
                            }
                        }
                    }
                }
            }
            if start >= events.len() {
                return;
            }
        }
        if self.entry.practice.holding || self.pause.flow.paused() {
            for ev in &events[start..] {
                self.feed.feeder.track_input(&mut self.input, ev.kind, self.feed.mouse_buttons);
            }
            return;
        }
        let events = &events[start..];
        if arriving {
            self.note_reports(events, true);
        }
        // lazer: OsuFlashlight and LegacyCursorParticleSpewer receive every OnMouseMove before judge input merging.
        // Autopilot moves the cursor itself (lazer: OsuModAutopilot disables the mouse's position input), so the light follows that.
        if !self.mods.assist.autopilot
            && let Some(f) = self.lazer_field.as_mut().filter(|f| f.wants_cursor_moves())
        {
            for ev in events {
                if let InputKind::Move { cursor } = ev.kind {
                    f.push_live_move(cursor);
                }
            }
        }
        let qpc = self.feed.qpc;
        let (audio, stats, trail) = (&self.audio, &mut self.stats, &mut self.trail);
        let (sounds, sound_buf) = (&mut self.sound.player, &mut self.sound.buf);
        let key_overlay = &mut self.key_overlay;
        let resume = &mut self.resume.hud_button;
        let pf = &mut self.pf;
        // Feeder calls us after judging. Give the completing press the state from before
        // that event, even if a second button arrives in the same raw input batch.
        let mut completed = self.judge.score_completed();
        let mut outcomes = stats.trace.as_ref().map_or(0, |_| self.judge.played_judgements().len());
        let after = |judge: &mut dyn Judging, input: &InputFrame, ev: &TimedInput, t: f64| {
            let seen = if stats.trace.is_some() || matches!(ev.kind, InputKind::Button { .. }) { rawinput::qpc_now() } else { 0 };
            if let InputKind::Button { button, down: false } = ev.kind && *resume == Some(button) {
                *resume = None;
            }
            key_overlay.observe_counting(&hud_input(*input, *resume), t, pf.keys_counting(t, completed));
            completed = judge.score_completed();
            // The stamps of a key press, for the audio latency breakdown: the raw-input thread's reading and ours now.
            let mut stamps = osu_audio::HitStamps::default();
            if let InputKind::Button { down, .. } = ev.kind {
                if down {
                    stamps = hit_stamps(path, ev.stamp_qpc, seen);
                }
                if path == probe::Path::Raw {
                    let d = qpc.ms_between(ev.stamp_qpc, seen);
                    stats.raw_buttons += 1;
                    stats.raw_delay_sum_ms += d;
                    stats.raw_delay_max_ms = stats.raw_delay_max_ms.max(d);
                    stats.d.input.record_ms(d);
                    // hook (options/overlay): the stats overlay's input delay
                    crate::hub::feed_input_delay(d);
                }
                // the end-to-end latency (input to presented frame) is known only from the raw-input thread's own stamp
                if path == probe::Path::Raw {
                    stats.pending_stamp.get_or_insert(ev.stamp_qpc);
                }
            }
            if let Some(trace) = stats.trace.as_mut() {
                let played = judge.played_judgements();
                trace.record(ev, path, input.cursor, t, seen, &played[outcomes..]);
                outcomes = played.len();
            }
            if let Some(p) = sounds.as_mut() {
                judge.take_sounds(sound_buf);
                p.apply_timed(audio, sound_buf, stamps);
                sound_buf.clear();
            }
            if input.mouse_seen {
                trail.push(t, input.cursor, key_overlay.cursor.scale(t));
            }
        };
        if arriving {
            self.feed.feeder.run(self.judge.as_mut(), &mut self.input, events, self.feed.mouse_buttons, after);
        } else {
            self.feed.feeder.before_update(self.judge.as_mut(), &mut self.input, events, self.feed.mouse_buttons, after);
        }
    }

    /// lazer: DrawableOsuRuleset.load adds the analysis overlay for a ReplayPlayer.
    /// A new recording, a rebuilt map and F6 each replace the source without a window attach.
    pub(super) fn bind_replay_source(&mut self) {
        self.watch.passes.clear();
        self.pf.stable_tools = None;
        self.pf.stable_timeline_gen = 0;
        if let Some(hud) = &mut self.lazer_hud {
            hud.set_play_source(self.args.extras, self.watch.replay.as_ref());
            if hud.replay_timeline_gen() != 0 {
                hud.set_replay_timeline(0, None);
            }
        }
        let frames = self.watch.replay.as_ref().map(|r| r.analysis_frames().to_vec());
        if let Some(field) = &mut self.lazer_field {
            field.begin_play();
            if let Some(frames) = frames { field.set_replay_frames(frames); }
        } else if let Some(frames) = frames {
            self.pf.set_stable_replay(frames);
        }
    }

    /// Generation zero means there are no marks on screen. An unfinished analysis is polled
    /// until it lands. The ticks are only built once per enabled generation.
    pub(super) fn sync_replay_timeline(&mut self, enabled: bool) {
        let generation = if enabled { self.watch.stats.generation() } else { 0 };
        let shown = self.lazer_hud.as_ref().map_or(self.pf.stable_timeline_gen, |h| h.replay_timeline_gen());
        if shown == generation { return }
        let data = if generation == 0 {
            None
        } else {
            let Some(a) = self.watch.stats.analysis() else { return };
            Some(crate::lazer_hud::replay_timeline_data(&a))
        };
        match self.lazer_hud.as_mut() {
            Some(hud) => hud.set_replay_timeline(generation, data),
            None => self.pf.set_stable_timeline(generation, data),
        }
    }

    /// A new practice attempt, difficulty rebuild or rewatch must use the active input source.
    fn replace_judge(&mut self, map: Arc<PlayableBeatmap>, at: f64) {
        let holding = self.watch.replay.as_ref().map_or_else(|| held_buttons(&self.input), |r| r.held_before(at));
        let failure = (self.args.enforce_fail(), self.args.extras.fail_conditions());
        let play = practice::fresh_play(map, self.sound.plan.clone(), at, self.rate, failure, self.section.range(), Some(holding));
        self.judge = Box::new(crate::replay_source::reapplied(play, self.watch.replay.as_ref().map(Replay::source), self.watch.replay.is_some()));
        self.resume.hud_button = None;
        self.feed.feeder.reset();
        self.judge.set_paused(self.pause.flow.paused());
    }

    /// Watch the recording already in memory. Rewatching an Auto or file replay just
    /// rewinds its existing stepper. Playback must never save a second score.
    pub(super) fn watch_result(&mut self) {
        let recording = if self.watch.replay.is_none() {
            let Some(frames) = self.judge.recorded_frames().filter(|frames| !frames.is_empty()) else {
                return self.notify("No replay was recorded for this attempt");
            };
            Some(Replay::from_frames_with_source(&self.pf.map, &frames, Some(osu_judge::InputSource::Replay)))
        } else {
            None
        };
        // Keep the result and its recording intact until the audio engine accepts the rewind.
        let Some(start) = self.seek_restart(false) else { return };
        if let Some(replay) = recording {
            let map = &self.pf.map;
            // This rewatch's one analysis, from the frames and map just put in the player.
            self.watch.stats = crate::replay_stats::ReplayStatsHolder::for_player(&replay, map, &self.args.extras);
            self.watch.replay = Some(replay);
            self.watch.user_rate = self.rate / replay_base_rate(self.args.mods.rate);
            self.replace_judge(Arc::clone(map), self.lead_in);
            self.bind_replay_source();
        }
        self.score.scorable_base = false;
        self.finish_restart(start);
        self.close_menu();
    }

    pub(super) fn restart(&mut self, quick_restart: bool) {
        if let Some(start) = self.seek_restart(quick_restart) {
            self.finish_restart(start);
        }
    }

    fn seek_restart(&mut self, quick_restart: bool) -> Option<f64> {
        self.drain_input();
        self.settle_window_click();
        self.flush_frame_mouse();
        let start = crate::play_keys::restart_start_time(self.pf.map.objects.first().map(|o| (o.start_time, o.time_preempt)), self.lead_in, quick_restart); // lazer: Player.Restart(quickRestart) -> PlayerLoader.QuickRestart -> the new player auto-skips its intro
        self.audio_seek(self.timing.offsets.audio_time(start, self.rate), true).then_some(start)
    }

    fn finish_restart(&mut self, start: f64) {
        let flow = self.pause.flow;
        stop_overlay_loops(&self.audio, self.overlays.menus.as_mut());
        // No virtual-cursor reset here: an in-place restart (Quick Retry, restart-on-fail) is the same play
        // segment with the same drawn cursor, and the hidden OS cursor may sit far from it, so the next key
        // tap must still judge at the virtual position. Segments that left relative play (pause, fail,
        // results) already handed off and reset, so a retry from those reseeds from the handed-off OS cursor.
        self.checks.begin(&self.audio);
        self.judge.reset();
        // Quick Retry is a new attempt in the same play segment: its hit-latency numbers start from zero,
        // like a fresh play's (see `new_play`).
        self.audio.reset_hit_latency();
        if let Some(beats) = self.sound.beats.as_mut() {
            beats.restart();
        }
        self.feed.feeder.reset();
        // A fresh attempt must not inherit tracking or recorded presses from the old attempt.
        self.feed.feeder.hold_through(&self.input);
        self.resume.hud_button = None;
        self.key_overlay.reset(&self.input);
        if let Some(r) = self.watch.replay.as_mut() {
            r.seek_to(start);
        }
        self.trail.clear();
        self.results.shown = false;
        self.results.completed_at = None;
        self.results.summary = None;
        self.score.scorable = scorable_after_restart(self.score.scorable_base, self.rate, self.score.start_rate) && self.section.range().is_none();
        self.score.saved = false;
        self.score.new_best = false;
        self.screen = PlayPhase::Play;
        self.restore_sweep_audio(); // a retry during the stable fail sweep gives its rate and pitch mode back
        self.fail_at = None;
        // lazer: a retry makes a new `Player`, whose pause cooldown starts unset
        self.pause.last_at = None;
        self.fail_started = None;
        // lazer: Player.Restart creates a new Player with idle hold buttons.
        self.holds.retry = crate::play_keys::RetryHold::default();
        self.holds.pause = crate::play_keys::RetryHold::default();
        self.holds.mouse = None;
        self.holds.confirm = None;
        self.resume.cursor = None;
        self.resume.left_down_balance = 0;
        self.resume.left_down_at = None;
        self.pf.fail_alpha = 1.0;
        if let Some(f) = self.lazer_field.as_mut() {
            f.restart();
        }
        // lazer: a restart is a new `Player`, so the light starts again at 0, 0
        if let Some(fl) = self.pf.flashlight.as_mut() {
            *fl = crate::legacy_flashlight::LegacyFlashlight::new(fl.light().settings());
        }
        if let Some(m) = self.overlays.menus.as_mut() {
            m.hide_all();
        }
        self.stats.expect_jump = true;
        self.stats.d.restarts += 1;
        crate::diag::set_live(None);
        if self.pause.flow.paused() {
            self.judge.set_paused(false);
        }
        self.pause.flow = flow.on_retry();
        self.play_sounds();
    }

    /// Moves the music to audio time `a`. Music that is not decoded there yet would play as silence, so the clock
    /// waits instead (see [`MusicGate`]) until the decode has caught up (see [`App::poll_music`]).
    fn audio_seek(&mut self, a: f64, restarting: bool) -> bool {
        let may_play = (restarting || !self.pause.flow.paused()) && !self.entry.practice.holding;
        let play = self.music.gate.ready_at(a) && may_play;
        if self.audio.try_seek_with_playback(a, Some(play)).is_err() {
            self.notify("Audio busy, try seeking again");
            return false;
        }
        if self.music.gate.after_seek(&*self.audio, a, may_play) {
            self.notify("loading the music ...");
        }
        true
    }

    /// Once per frame while the streamed music load is not complete: notes the end of it, and lets a clock that waited
    /// for it go on.
    pub(super) fn poll_music(&mut self) {
        let may_play = !self.pause.flow.paused() && !self.entry.practice.holding && self.fail_at.is_none();
        match self.music.gate.poll(&*self.audio, may_play) {
            Poll::Idle => {}
            Poll::Finished { duration_ms, error } => {
                self.music.length_ms = duration_ms;
                match error {
                    Some(e) => {
                        crate::diag_warn!("osu-app: the music stopped decoding ({e}); the rest of it is silent");
                        self.notify("the music could not be decoded to its end");
                    }
                    None => crate::say!("music: fully decoded {:.0} ms after the start of the load (length {:.1} s)", self.music.load_started.elapsed().as_secs_f64() * 1000.0, duration_ms / 1000.0),
                }
            }
        }
    }

    /// Seek the music, judge, sounds and replay together. A refused seek leaves the play in place.
    /// A watched replay's state is rebuilt from its recorded input, keeping earlier verdicts and
    /// active sliders or spinners.
    pub(super) fn seek_to(&mut self, t: f64) -> bool {
        self.seek_together(t, false)
    }

    /// A practice seek: in a live play or a watched replay it forgets the play and skips objects
    /// before `t` (section loops and recalled drills).
    pub(super) fn seek_to_practice(&mut self, t: f64) -> bool {
        self.seek_together(t, true)
    }

    fn seek_together(&mut self, t: f64, practice: bool) -> bool {
        let t = t.max(self.lead_in).min(self.pf.end_ms()); // within the map, like the replay arrow-key seek: no jumping past the last notes
        self.drain_input();
        self.settle_window_click();
        self.flush_frame_mouse();
        // A practice rewind must neither restart nor extend the one-second pause cooldown.
        let paused_at = self.pause.last_at.map(|last| last + (t - self.map_time()).min(0.0));
        if !self.audio_seek(self.timing.offsets.audio_time(t, self.rate), false) {
            return false;
        }
        self.checks.valid = false;
        self.pause.last_at = paused_at;
        // Carry held keys across the jump from the same source that will play the next frame.
        if let Some(r) = self.watch.replay.as_mut() {
            if practice {
                r.seek_practice(t, self.judge.as_mut());
            } else {
                let (at, countable) = r.seek_play(t, self.judge.as_mut());
                // The audio seek removed gameplay voices, including the player's old handles.
                if let Some(player) = self.sound.player.as_mut() {
                    player.stop_all(&self.audio);
                }
                self.input = InputFrame::default();
                self.key_overlay.reset(&self.input);
                let mouse = r.drives_mouse();
                for (i, f) in r.rebuilt_passes().iter().enumerate() {
                    self.input = Replay::input_as(f, mouse);
                    self.key_overlay.observe_counting(&self.input, f.time, self.pf.keys_counting(f.time, i >= countable));
                }
                // The passes can stop short of the target, and while paused no frame follows to move the cursor there.
                // lazer: FrameStabilityContainer.updateClock (a paused replay still updates up to the reference time)
                self.input = Replay::input_as(&at, mouse);
                self.key_overlay.observe_counting(&self.input, t, self.pf.keys_counting(t, self.judge.score_completed()));
            }
        } else {
            let (left, right) = held_buttons(&self.input);
            self.judge.seek_holding(t, left, right);
        }
        self.watch.passes.clear();
        // A seek makes what follows practice, not a score (a watched replay is never scored).
        self.score.scorable = false;
        self.resume.hud_button = None;
        self.feed.feeder.reset();
        if !practice && self.watch.replay.is_some() && self.pause.flow.paused() {
            // The replay owns these holds. Resume must not mask them as fresh live presses.
            self.feed.feeder.pause(&self.input);
        }
        self.play_sounds();
        self.trail.clear();
        self.results.shown = false;
        self.results.completed_at = None;
        self.stats.expect_jump = true;
        true
    }

    /// A replay (not the auto player) drives this play: lazer's `ReplayPlayer`.
    pub(crate) fn watching_replay(&self) -> bool {
        self.watch.replay.is_some() && !self.args.auto
    }

    pub(super) fn seek_by(&mut self, delta: f64) {
        self.seek_to(self.map_time() + delta);
    }

    /// lazer: Screens/Edit/BookmarkController.cs BookmarkController.seekBookmark.
    /// While playing, allow a second to press Previous again after crossing a marker.
    pub(super) fn seek_bookmark(&mut self, previous: bool) {
        let now = self.map_time();
        let lenience = if self.pause.flow.paused() || self.entry.practice.holding { 0.0 } else { 1000.0 * self.rate };
        let playable = self.lead_in..=self.pf.end_ms();
        let mut times = self.pf.map.bookmarks.iter().copied().map(f64::from).filter(|t| playable.contains(t));
        let target = if previous { times.rfind(|&t| t < now - lenience) } else { times.find(|&t| t > now) };
        let Some(t) = target else {
            return self.notify(if previous { "no earlier bookmark" } else { "no later bookmark" });
        };
        if !self.seek_to(t) { return }
        if self.section.range().is_some_and(|(a, b)| !(a..b).contains(&t)) {
            self.clear_loop();
        }
        self.notify(format!("bookmark at {:.2} s", t / 1000.0));
    }

    /// The health at `LIFE_SAMPLES` even steps over the play's span, for the results graph.
    pub(super) fn life_curve(&self, span: (f64, f64)) -> Vec<f32> {
        const LIFE_SAMPLES: usize = 200;
        let (t0, t1) = span;
        if t1.partial_cmp(&t0) != Some(std::cmp::Ordering::Greater) {
            return Vec::new();
        }
        (0..LIFE_SAMPLES)
            .map(|i| {
                let at = t0 + (t1 - t0) * i as f64 / (LIFE_SAMPLES - 1) as f64;
                self.judge.stats(at).health as f32
            })
            .collect()
    }

    /// stable's geki and katu counts over the objects' results (see [`crate::screens::geki_katu_of`]).
    pub(super) fn geki_katu_counts(&self) -> (u32, u32) {
        crate::screens::geki_katu_of(&self.pf.map.objects, |i| self.judge.result(i))
    }

    /// Saves this play to the local scores (see [`crate::scores`]), once, if it counts as a score. A play that beat the
    /// best saved before it sets `new_best`. A failed save is told to the player.
    pub(super) fn save_score(&mut self, sm: &crate::input::Summary, failed: bool) -> crate::scores::ScoreRecord {
        let rec = self.score_record(sm, failed);
        if !self.score.scorable || self.score.saved || self.args.exit_after.is_some() {
            // Scripted test runs leave no scores.
            return rec;
        }
        self.score.saved = true;
        let previous = crate::scores::best_score(&rec.md5);
        self.score.new_best = !failed && previous.is_some_and(|p| rec.score > p);
        // lazer keeps the replay of every score it saves: the input of this play goes beside it (`replays.rs`)
        if let Some(frames) = self.judge.recorded_frames() {
            crate::replays::save_background(&rec, frames, self.pf.map.format_version);
        }
        match crate::scores::record(rec.clone()) {
            Ok(()) => crate::say!("score saved{}", if self.score.new_best { " (new personal best)" } else { "" }),
            Err(e) => {
                crate::diag_warn!("osu-app: {e}");
                self.notify(format!("score not saved: {e}"));
            }
        }
        rec
    }

    pub(super) fn score_record(&self, sm: &crate::input::Summary, failed: bool) -> crate::scores::ScoreRecord {
        let mut mods: Vec<String> = self.args.extras.play_codes(&self.mods).into_iter().map(str::to_string).collect();
        for (name, v) in [("CS", self.mods.overrides.cs), ("AR", self.mods.overrides.ar), ("OD", self.mods.overrides.od), ("HP", self.mods.overrides.hp)] {
            if let Some(v) = v {
                mods.push(format!("{name}{v:.1}"));
            }
        }
        if !failed && sm.would_fail_ms.is_some() {
            mods.push("NF".to_string());
        }
        let silver = crate::scores::silver_mods(&mods);
        crate::scores::ScoreRecord {
            md5: self.map_info.md5.clone(),
            set_id: self.map_info.set_id,
            title: self.map_info.title.clone(),
            difficulty: self.map_info.diff_name.clone(),
            date_ms: crate::scores::now_ms(),
            score: sm.total_score,
            accuracy: sm.accuracy,
            max_combo: sm.max_combo,
            great: sm.great,
            ok: sm.ok,
            meh: sm.meh,
            miss: sm.miss,
            tick_hit: sm.tick_hit,
            tick_miss: sm.tick_miss,
            tail_hit: sm.tail_hit,
            tail_miss: sm.tail_miss,
            max_basic: sm.max_basic,
            max_tick: sm.max_tick,
            max_tail: sm.max_tail,
            mods,
            mod_specs: crate::scores::mod_specs_of(&self.mods, self.args.extras.only_fade_approach_circles, self.args.extras.adjust_pitch),
            rate: self.rate,
            offset_fixed_ms: self.timing.offsets.fixed_ms,
            offset_beatmap_ms: self.timing.offsets.beatmap_ms,
            offset_extra_ms: self.timing.offsets.extra_ms,
            passed: !failed,
            rank: crate::scores::grade(sm.accuracy, sm.miss, silver, failed).to_string(),
            unstable_rate: sm.unstable_rate,
            hit_errors: sm.hit_errors.iter().map(|h| (h.time_ms.round() as i64, h.error_ms)).collect(),
            hit_results: sm.hit_errors.iter().map(|h| h.result.index() as u8).collect(),
            spinner: sm.spinner,
        }
    }

    pub(crate) fn notify(&mut self, text: impl Into<String>) {
        self.notice = Some((std::sync::Arc::<str>::from(text.into()), Instant::now()));
    }

    /// Takes the finished dropped-file imports of a direct play (one started straight into its map, with no menu
    /// behind it to poll `dropped::take`): the line is logged at once, and the message is kept until lazer would
    /// show a notification, then posted (see [`flush_import_notices`]). A play from the menu never polls: the menu
    /// loop takes the outcome when the play ends, library and all. The refreshed library itself has no menu to swap
    /// into here, so it is dropped; the imported skins' names are kept for the skin menu, as the menu loop keeps them.
    // lazer: osu.Game/Database/RealmArchiveModelImporter.cs Import posts its ProgressNotification through
    // INotificationOverlay.Post; osu.Game/Overlays/NotificationOverlay.cs Post queues it on postScheduler and Update
    // runs that scheduler only while processingPosts (off while OverlayActivationMode is Disabled, 250 ms back on after).
    // osu.Game/Screens/Play/Player.cs updateGameplayState sets Disabled exactly while LocalUserPlayingState is Playing.
    pub(super) fn poll_dropped_imports(&mut self) {
        if !import_poll_wanted(self.from_menu) {
            return;
        }
        while let Some(done) = crate::dropped::take() {
            if let Some(names) = done.skin_names {
                crate::hub::with(|h| {
                    if let Some(panel) = &mut h.lazer_options {
                        panel.refresh_skins(names);
                    } else {
                        h.pending_skin_names = Some(names);
                    }
                });
            }
            self.note_import_outcome(done.message);
        }
        self.flush_import_notices();
    }

    /// One finished import in a direct play: the line is logged at once (the quit path shows it), and the message
    /// waits in the pending queue for [`flush_import_notices`].
    pub(super) fn note_import_outcome(&mut self, message: String) {
        crate::errsay!("import: {}", message);
        self.pending_import_notices.push(message);
        self.flush_import_notices();
    }

    /// Posts the kept import lines once the play leaves active gameplay (a break, a pause, a fail, the results):
    /// lazer's toast (`INotificationOverlay.Post`, the port's `updater::post_simple`) under Presentation=Lazer, the
    /// play's own notice otherwise and whenever the toast cannot be set up — the places the screenshot toast uses.
    pub(super) fn flush_import_notices(&mut self) {
        if self.pending_import_notices.is_empty() || !import_notices_ready(self.local_user_playing_state()) {
            return;
        }
        let size = self.renderer.as_ref().map(|r| r.size());
        for text in std::mem::take(&mut self.pending_import_notices) {
            let posted = crate::settings::presentation() == crate::settings::Presentation::Lazer && size.is_some_and(|(w, h)| crate::updater::post_simple(&text, None, [w as f32, h as f32]));
            if !posted {
                self.notify(text);
            }
        }
    }

    /// The replay player's user playback speed (`PlaybackSettings.UserPlaybackRate`). 1.0 when no replay is watched.
    pub(super) fn replay_user_rate(&self) -> f64 {
        if self.watch.replay.is_some() { self.watch.user_rate } else { 1.0 }
    }

    /// Sets the user's replay playback speed: the mods keep their speed and pitch, and the user's rate is a Frequency
    /// adjustment on top of them. lazer: `MasterGameplayClockContainer.addAdjustmentsToTrack` adds `UserPlaybackRate`
    /// to `AdjustableProperty.Frequency` beside the mods' adjustments; `UserPlaybackRate` is clamped to 0.05..2 and
    /// rounded to 0.01 by its bindable.
    pub(super) fn set_replay_user_rate(&mut self, user_rate: f64) {
        let base = replay_base_rate(self.args.mods.rate);
        let user_rate = replay_user_rate_value(user_rate);
        let rate = base * user_rate;
        let mode = if self.watch.replay.is_some() {
            Some((base, user_rate))
        } else {
            None
        };
        if self.apply_rate(rate, mode) {
            self.watch.user_rate = user_rate;
        }
    }

    pub(super) fn set_rate(&mut self, rate: f64) {
        let rate = rate.clamp(MIN_RATE, MAX_RATE);
        if self.apply_rate(rate, None) && self.watch.replay.is_some() && self.args.mods.rate > 0.0 {
            self.watch.user_rate = self.rate / self.args.mods.rate;
        }
    }

    fn apply_rate(&mut self, rate: f64, replay_user: Option<(f64, f64)>) -> bool {
        let old_tempo = offsets::tempo_offset_ms(self.rate, self.music.pitch_kept);
        if self.audio.try_set_rate(rate).is_err() {
            self.notify("Audio busy, speed unchanged");
            return false;
        }
        self.checks.valid = false;
        self.rate = rate;
        self.score.scorable = false;
        if !self.music.pitch_manual {
            let mode = match replay_user {
                Some((base, user_rate)) => self.args.extras.playback_speed_mode(base, user_rate),
                None if self.watch.replay.is_some() && self.args.mods.rate > 0.0 => {
                    let base = self.args.mods.rate;
                    self.args.extras.playback_speed_mode(base, self.rate / base)
                }
                None => self.args.extras.speed_mode(self.rate),
            };
            if self.audio.set_speed_mode(mode).is_ok() {
                self.music.pitch_kept = mode == SpeedMode::PreservePitch;
            }
        }
        self.timing.offsets.fixed_ms += offsets::tempo_offset_ms(self.rate, self.music.pitch_kept) - old_tempo;
        self.judge.set_rate(self.rate);
        self.stats.expect_jump = true;
        self.notify(format!("rate {:.2}x   pitch {}", self.rate, if self.music.pitch_kept { "kept" } else { "follows speed" }));
        true
    }

    // lazer: ReplayPlayer.OnReleased restores the exact user playback rate saved on press.
    // If the audio queue is full the next frame still needs that rate, even after focus loss.
    pub(super) fn end_fast_forward(&mut self) -> bool {
        let Some(user_rate) = self.watch.before_fast_forward else { return true };
        let user_rate = replay_user_rate_value(user_rate);
        let rate = replay_base_rate(self.args.mods.rate) * user_rate;
        if self.rate != rate { self.set_replay_user_rate(user_rate); }
        if self.rate != rate { return false }
        self.watch.before_fast_forward = None;
        true
    }

    /// Switches the music between keeping its pitch and changing it with the speed. The engine changes its speed
    /// processor in place (no new engine, no device reopen; the music goes on from the clock position, so there can be a
    /// click at the switch).
    pub(super) fn toggle_pitch(&mut self) {
        let keep = !self.music.pitch_kept;
        let mode = if keep { SpeedMode::PreservePitch } else { SpeedMode::Resample };
        match self.audio.set_speed_mode(mode) {
            Ok(()) => {
                self.timing.offsets.fixed_ms += offsets::tempo_offset_ms(self.rate, keep) - offsets::tempo_offset_ms(self.rate, self.music.pitch_kept);
                self.checks.valid = false;
                self.music.pitch_kept = keep;
                self.music.pitch_manual = true;
                self.stats.pitch_switches += 1;
                self.stats.expect_jump = true;
                self.notify(format!("pitch {}   rate {:.2}x", if keep { "kept" } else { "follows speed" }, self.rate));
            }
            Err(e) => self.notify(format!("cannot change the pitch mode: {e}")),
        }
    }

    pub(super) fn nudge_offset(&mut self, delta: f64) {
        self.checks.valid = false;
        self.timing.offsets.extra_ms += delta;
        self.timing.changed_at = Some(Instant::now());
    }

    /// Plus or Minus (Alt: finer): the beatmap's own offset moves by `delta` ms, shows for a moment and is saved by MD5 in
    /// our own file (lazer's data is never written).
    pub(super) fn nudge_beatmap_offset(&mut self, delta: f64) {
        let ms = ((self.timing.offsets.beatmap_ms + delta) * 10.0).round() / 10.0;
        self.checks.valid = false;
        self.timing.offsets.beatmap_ms = ms;
        // The file is written once the value rests (or when the play ends), not on every key repeat.
        self.timing.store.set_deferred(&self.map_info.md5, ms);
        self.notify(format!("beatmap offset {ms:+.1} ms"));
    }

    pub(super) fn toggle_pause(&mut self) {
        self.settle_window_click();
        self.flush_frame_mouse();
        if self.fail_at.is_some() {
            return;
        }
        let flow = self.pause.flow;
        let result = if !flow.paused() {
            self.audio.try_pause()
        } else if !self.entry.practice.holding && !self.music.gate.waiting() {
            self.audio.try_play()
        } else {
            Ok(())
        };
        if result.is_err() {
            self.notify("Audio busy, try again");
            return;
        }
        let next = flow.toggled();
        self.pause.flow = next;
        if next.paused() {
            // lazer: Player.Pause (`lastPauseActionTime = GameplayClockContainer.CurrentTime`)
            self.pause.last_at = Some(self.map_time());
        }
        self.judge.set_paused(next.paused());
        // A paused play is what an export made now should show; resuming takes it back.
        crate::diag::set_live(next.paused().then(|| self.diag_record("paused")));
        if next.paused() {
            self.resume.hud_button = None;
            self.feed.feeder.pause(&self.input);
        } else {
            // lazer: PassThroughInputManager.syncWithParent / syncReleasedInputs: a button held before pausing stays held
            // if never released; any button pressed while paused is masked until released.
            let synced = self.feed.feeder.resume_from_pause(self.judge.as_mut(), &self.input);
            let t = if self.feed.feeder.fed_to().is_finite() { self.feed.feeder.fed_to() } else { self.map_time() };
            self.key_overlay.observe_counting(&hud_input(synced, self.resume.hud_button), t, self.pf.keys_counting(t, self.judge.score_completed()));
        }
        self.play_sounds();
    }

    /// Point A or point B of the practice section at the current time.
    pub(super) fn set_loop_point(&mut self, b: bool) {
        let t = self.map_time();
        if b {
            if !self.section.set_b(t) {
                return self.notify("point B must be after point A");
            }
            self.notify(format!("loop point B at {:.1} s", t / 1000.0));
        } else {
            self.section.set_a(t);
            self.notify(format!("loop point A at {:.1} s", t / 1000.0));
        }
        self.score.scorable &= self.section.range().is_none();
        self.checks.valid = false;
        self.judge.set_section(self.section.range());
    }

    pub(super) fn clear_loop(&mut self) {
        self.checks.valid = false;
        self.section.clear();
        self.judge.set_section(None);
        self.notify("loop cleared");
    }

    /// "Practice this" (F6) while watching a replay: leave the replay and start a normal
    /// practice play of the same map and mods at the lead-in before point A, with the
    /// section loop set to the section around the mistake nearest the current time (the
    /// last at or before it, else the next one), exactly as `--loop` would set it. No
    /// analysis or no mistake in it: nothing happens.
    pub(super) fn practice_this_mistake(&mut self) {
        let t = self.map_time();
        let Some((a, mut b)) = self.watch.stats.practice_section_at(t) else { return };
        // The suggested range clamps to the last object. Our loop is [a, b), so include
        // a circle on that final timestamp and let the judge wait for its hit window.
        if self.pf.map.objects.last().is_some_and(|o| o.start_time == b) { b += 1.0; }
        self.practise_range((a, b));
    }

    pub(super) fn practise_range(&mut self, (a, b): (f64, f64)) {
        let mut section = SectionLoop::from_args(&self.args);
        section.set_a(a);
        section.set_b(b);
        let target = section.target(a, self.lead_in);
        if !self.end_fast_forward() { return }
        // A replay-only multiplier can put the clock outside the live practice range.
        // Drop that multiplier before computing the seek offset. Keep the mod speed.
        if self.watch.replay.is_some() && !(MIN_RATE..=MAX_RATE).contains(&self.rate) {
            self.set_replay_user_rate(1.0);
            if !(MIN_RATE..=MAX_RATE).contains(&self.rate) { return }
        }
        let holding = std::mem::take(&mut self.entry.practice.holding);
        if !self.audio_seek(self.timing.offsets.audio_time(target, self.rate), false) {
            self.entry.practice.holding = holding;
            return;
        }
        if self.screen == PlayPhase::Results {
            self.screen = PlayPhase::Play;
            self.pause.flow = self.pause.flow.on_retry();
            self.score.saved = false;
            self.score.new_best = false;
            self.misses = Default::default();
            self.audio.reset_hit_latency();
            if let Some(beats) = self.sound.beats.as_mut() { beats.restart(); }
            if let Some(field) = self.lazer_field.as_mut() { field.restart(); }
            crate::diag::set_live(None);
        }
        self.judge.set_paused(true);
        self.play_sounds();
        self.drain_input();
        self.settle_window_click();
        self.flush_frame_mouse();
        if self.args.lazer_input_timing {
            // A replay starts without the live input buffer.
            self.feed.frame_mouse.reserve(DRAIN_BATCH);
        }
        self.checks.begin(&self.audio);
        self.section = section;
        self.watch.replay = None;
        self.args.auto = false;
        self.args.replay = None;
        self.watch.stats.clear();
        self.watch.menus = None;
        self.watch.message = None;
        self.pause.last_at = None;
        // The replay wrote its own key states and cursor. A held replay key must not mask the first live tap.
        self.input = InputFrame::default();
        self.seed_live_cursor();
        self.key_overlay.reset(&self.input);
        self.replace_judge(Arc::clone(&self.pf.map), target);
        self.feed.feeder.hold_through(&self.input);
        self.score.scorable = false;
        self.score.scorable_base = false;
        self.trail.clear();
        self.results.shown = false;
        self.results.completed_at = None;
        self.results.summary = None;
        self.bind_replay_source();
        self.stats.expect_jump = true;
        self.notify(format!("practising {:.1} s to {:.1} s", a / 1000.0, b / 1000.0));
    }

    /// Changes AR or CS by one step: the map is built again with the new value, the judge starts over, and the play
    /// goes on at the same time of the song.
    pub(super) fn nudge_difficulty(&mut self, knob: Knob, delta: f32) {
        let mods = match practice::nudged(&self.mods, &self.pf.map, knob, delta) {
            Ok(m) => m,
            Err(e) => return self.notify(e),
        };
        let map = match practice::build_map(&self.map_info.osu_bytes, &mods) {
            Ok(m) => m,
            Err(e) => return self.notify(e),
        };
        self.install_map(mods, map);
        self.notify(practice::difficulty_text(&self.pf.map));
    }

    /// Puts a rebuilt map in place of the playing one, keeping the song position.
    pub(super) fn install_map(&mut self, mods: Mods, map: PlayableBeatmap) {
        self.checks.valid = false;
        let t = self.map_time().max(self.lead_in);
        self.score.scorable = false;
        self.score.scorable_base = false; // A retry keeps the rebuilt difficulty.
        // The old judge's loops stop first.
        self.judge.set_paused(true);
        self.play_sounds();
        let map = Arc::new(map);
        let mut pf = Playfield::new(Arc::clone(&map));
        if let Some(l) = &self.legacy {
            pf.recolour(l);
        }
        // Drain first, so the held buttons the fresh judge is baselined with are the ones physically down
        // now (the old judge is paused, so draining only tracks them).
        self.drain_input();
        self.settle_window_click();
        self.flush_frame_mouse();
        if self.args.auto {
            self.watch.replay = Some(crate::autoplay::replay(&map));
            self.watch.user_rate = self.rate / replay_base_rate(self.args.mods.rate);
        }
        self.replace_judge(Arc::clone(&map), t);
        if let Some(r) = self.watch.replay.as_mut() {
            r.seek_to(t);
        }
        self.prewarm = Some(start_prewarm(&pf, &self.args));
        pf.background = self.pf.background.take();
        self.pf = pf;
        self.attach_legacy_mods();
        self.lead_in = self.pf.lead_in_ms();
        self.mod_list = hud_mod_list(self.args.auto, &mods, &self.args.extras);
        self.mods = mods;
        // A rebuilt map (and, for autoplay, its regenerated replay) gets its own one analysis.
        if let Some(r) = self.watch.replay.as_ref() {
            self.watch.stats = crate::replay_stats::ReplayStatsHolder::for_player(r, &self.pf.map, &self.args.extras);
            self.bind_replay_source();
        }
        self.configure_cursor(&crate::settings::current());
        self.results.shown = false;
        self.results.completed_at = None;
        self.restore_sweep_audio();
        self.fail_at = None;
        self.fail_started = None;
    }

    pub(super) fn practice_view(&self) -> PracticeView {
        PracticeView {
            loop_a: self.section.a(),
            loop_b: self.section.b(),
            attempts: self.section.attempts,
            last: self.section.last,
            best: self.section.best,
            notice: self.notice.as_ref().map(|(t, at)| (std::sync::Arc::clone(t), at.elapsed().as_secs_f64() * 1000.0)),
            show_ur: self.show_ur,
            failed: self.fail_at,
            fail_on: self.args.enforce_fail(),
            mouse_buttons: self.feed.mouse_buttons,
        }
    }
}
