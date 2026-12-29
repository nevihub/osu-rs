//! One frame of a play: input, clock, judging, drawing and presenting, in that order.
use super::*;

/// The QPC stamps of a key press for the audio latency breakdown. With winit's events (raw input not started) the stamp is made in the
/// event handler, a moment before the game takes the event, so it is no reading of when the key went down: the input and game parts and
/// the total are unavailable (zero stamps, "not known") on that path.
pub(super) fn hit_stamps(path: probe::Path, input_qpc: i64, seen_qpc: i64) -> osu_audio::HitStamps {
    if path == probe::Path::Raw {
        osu_audio::HitStamps { input_qpc, seen_qpc }
    } else {
        osu_audio::HitStamps::default()
    }
}

/// Per-frame quick-retry hold check (lock-free, no allocation). Returns `true` when the hold fires a restart.
pub fn tick_retry_hold(retry_hold: &mut crate::play_keys::RetryHold, holdable: bool, hold_now: f64) -> bool {
    if !holdable {
        *retry_hold = crate::play_keys::RetryHold::default();
        false
    } else {
        retry_hold.fired_with(hold_now, crate::settings::hold_delay())
    }
}

/// Per-frame quick-retry black fade alpha (lock-free, no allocation).
pub fn retry_hold_fade(retry_hold: &crate::play_keys::RetryHold, hold_now: f64) -> f32 {
    retry_hold.progress_with(hold_now, crate::settings::hold_delay()) as f32
}

/// The screen opens `RESULTS_OPEN_MS` (real time) after the last object, as stable's does; the fade to black before it
/// is `black_after_end` in `screens`.
#[cfg(test)]
pub(super) fn results_due(play: bool, result_shown: bool, failed: bool, t: f64, end_ms: f64, rate: f64) -> bool {
    results_due_after(play, result_shown, failed, t, end_ms, rate, RESULTS_OPEN_MS)
}

/// [`results_due`] with the delay as a parameter (lazer's is shorter than stable's).
pub(super) fn results_due_after(play: bool, result_shown: bool, failed: bool, t: f64, end_ms: f64, rate: f64, open_ms: f64) -> bool {
    play && !result_shown && !failed && since_end_ms(t, end_ms, rate) >= open_ms
}

impl App {
    pub(super) fn frame(&mut self) {
        self.frame_at(None);
    }

    pub(super) fn frame_at(&mut self, wait_until: Option<Instant>) {
        self.poll_dropped_imports();
        if !self.modifiers.shift && self.watch.before_fast_forward.is_some() { self.end_fast_forward(); }
        if let Some(limit) = self.args.exit_after
            && self.start.elapsed().as_secs_f64() >= limit
        {
            self.done = true;
            self.finish(PlayEnd::ExitAfter);
            return;
        }
        let started = Instant::now();
        self.disarm_motion_wake();
        // The swap chain's wait (frame latency, vsync) happens here, before input and the
        // clock are read: the frame is then drawn from data as fresh as it can be and presented as soon as it is
        // composed. Occluded no image is taken (a dropped acquired frame stalls the next acquire); the update
        // below still runs, so judging by audio time, sounds and the clock go on exactly as they did when a
        // minimised window's acquire first came back undrawable (which still skips the scene build below).
        let image = match self.renderer.as_ref().filter(|_| !self.pace.occluded) {
            Some(_) => match self.acquire_for_play() {
                Ok(f) => Some(f),
                Err(e) => {
                    crate::diag_warn!("render error: {e}");
                    self.finish(PlayEnd::Closed);
                    return;
                }
            },
            None => None,
        };
        let acquired = Instant::now();
        // Keep a prepared image on the stack for this frame only. The cap
        // follows the update, even if we acquired during the preceding wait.
        let (entered, after_acquire) = if let Some(target) = wait_until {
            self.wait_after_acquire(target);
            let now = Instant::now();
            (now, now)
        } else {
            (started, acquired)
        };
        self.pace.early_redraw.on_frame_enter(entered);
        self.schedule_next_frame(entered);
        self.pace.input.frame_entered(entered);
        self.checks.frame(entered, !self.pause.flow.paused() && !self.pace.occluded && self.screen == PlayPhase::Play);
        self.tick_lazer_overlays();
        self.tick_replay_overlay();
        // Hold to retry: the restart comes once the key has been held for lazer's hold time.
        let hold_now = self.clock_ms();
        // The results screen of the stable look takes the hold too (lazer: `HotkeyRetryOverlay` of the results screen).
        let on_results = self.screen == PlayPhase::Results && !self.lazer_results();
        let retry_holdable = self.screen == PlayPhase::Play || on_results || self.fail_sweep_live();
        if tick_retry_hold(&mut self.holds.retry, retry_holdable, hold_now) {
            if self.quick_retry() {
                return;
            }
            if on_results {
                self.close_menu();
            }
        }
        // lazer: HoldToConfirmOverlay.audioVolume = 1 - progress on the tracks and on the samples; the track mixer's filters and volume
        // adjustments (dialog, loader) move with this frame's clock
        if tick_retry_hold(&mut self.holds.pause, self.screen == PlayPhase::Play, hold_now) {
            self.holds.pause = crate::play_keys::RetryHold::default();
            // lazer: Player.Pause (`PauseCooldownActive` refuses a completed hold's pause too)
            if !self.pause_cooldown_active() {
                // Judge reports queued before the hold completed before the pause snapshots held keys.
                self.drain_input();
                self.holds.confirm = Some(1.0);
                self.open_pause();
            }
        }
        self.tick_focus_pause();
        crate::track_fx::set_hold_progress(Some(f64::from(retry_hold_fade(&self.holds.retry, hold_now))).filter(|p| *p > 0.0));
        crate::track_fx::apply(&self.audio);
        crate::track_fx::set_volumes(&self.audio, &self.sound.settings);
        // Drain both input sources before the frame's gameplay clock advances.
        self.drain_input();
        if self.live_step().is_none() {
            self.flush_frame_mouse();
        }
        self.pace.input.input_taken();
        self.pace.early_redraw.on_frame_input_consumed();
        // The pen reports this frame's input took (the stats overlay's pen timing).
        crate::hub::feed_tablet(rawinput::qpc_now());
        let now = Instant::now();
        let dt = now - self.pace.last_frame;
        self.pace.last_frame = now;
        let s = &mut self.stats;
        if s.frames > 0 {
            s.sum_frame += dt;
            s.worst_frame = s.worst_frame.max(dt);
            s.ema_frame_ms += (dt.as_secs_f32() * 1000.0 - s.ema_frame_ms) * 0.05;
            s.d.frame_interval(dt);
        }
        s.d.tick_mem(now);

        let raw = self.clock.now_ms();
        if raw < s.last_clock && !s.expect_jump {
            s.backwards += 1;
            s.worst_back_ms = s.worst_back_ms.max(s.last_clock - raw);
            s.d.clock_back(s.last_clock - raw);
            s.first_back_at.get_or_insert(raw);
        }
        s.last_clock = raw;
        s.expect_jump = false;
        s.frames += 1;
        let mut t = self.timing.offsets.map_time(raw, self.rate);
        // hook (options/overlay): the stats overlay's audio and clock numbers
        crate::hub::feed_audio(&self.audio, raw, self.rate, !self.pause.flow.paused());

        self.poll_music();
        self.timing.store.flush_if_idle(offsets::SAVE_IDLE);
        if let Some(Ok(())) = self.audio.recover() {
            self.stats.audio_reopens += 1;
            crate::diag::info("audio_recover", "audio output re-opened during a play");
            print_audio_output(&self.audio, "audio output re-opened");
        }
        self.watch.passes.clear();
        if self.watch.replay.is_some() {
            // A replay is fed pass by pass, the way lazer's frame stability runs it: a pass for each replay frame met on
            // the way and a last one at `t`, the cursor interpolated between the frames around each. Nothing while paused.
            // Past the last frame the cursor stays where it was and the passes go on to `t`, so the objects after it are
            // judged (missed) and the result comes.
            if !self.pause.flow.paused() && !self.entry.practice.holding {
                let mut passes = std::mem::take(&mut self.watch.passes);
                let mut mouse = false;
                if let Some(r) = self.watch.replay.as_mut() {
                    mouse = r.drives_mouse();
                    r.advance(t, |f| passes.push(*f));
                }
                for f in &passes {
                    self.input = Replay::input_as(f, mouse);
                    let counting = self.pf.keys_counting(f.time, self.judge.score_completed());
                    self.key_overlay.observe_counting(&self.input, f.time, counting);
                    self.judge.replay_frame(f.time, &self.input, t);
                    self.trail.push(f.time, self.input.cursor, self.key_overlay.cursor.scale(f.time));
                    self.play_sounds();
                }
                self.watch.passes = passes;
            }
        } else {
            // A live play's cursor starts where the pointer is (carried over from song select) and moves only with input; the auto
            // cursor along the objects is for Auto and the offscreen paths.
            self.seed_live_cursor();
            if let Some(step) = self.live_step() {
                self.advance_live(t, step, true);
            } else if !self.entry.practice.holding {
                // A click the window has not delivered yet keeps the judge at its time, so it can still be judged there.
                let judge_t = self.waiting_click_time().map_or(t, |click| t.min(click.max(self.feed.feeder.fed_to())));
                self.feed.feeder.frame(self.judge.as_mut(), &self.input, judge_t);
            }
            // lazer: Autopilot moves the cursor; the player's mouse does not.
            if let Some(c) = self.judge.cursor_override() {
                self.input.cursor = c;
                self.input.mouse_seen = true;
            }
        }
        self.play_sounds();
        if let Some(b) = self.sound.beats.as_mut() {
            b.tick_with_sample_state(&self.audio, t, self.pause.flow.paused() || self.entry.practice.holding, self.judge.beat_samples_disabled(t));
        }
        // lazer: Player.onFail restarts at once when a fail condition mod has "Restart on fail" (`ModFailCondition.RestartOnFail`).
        if (self.args.mods.assist.accuracy_challenge.is_some_and(|a| a.restart) || self.args.extras.restart_on_fail)
            && self.fail_at.is_none() && self.judge.is_failed() && self.quick_retry()
        {
            return;
        }
        // `--fail`: the play stops where lazer's health runs out.
        if self.args.enforce_fail() && self.fail_at.is_none() && self.judge.is_failed() {
            self.begin_fail(t);
        }
        self.tick_stable_fail_sweep();
        // The section loop: at point B the play goes back to a little before point A.
        if self.fail_at.is_none()
            && !self.pause.flow.paused()
            && !self.entry.practice.holding
            && self.section.range().is_some_and(|(_, b)| t >= b)
        {
            t = self.finish_loop_attempt(t);
        }
        if self.play && self.watch.replay.is_none() && self.input.mouse_seen {
            self.trail.push(t, self.input.cursor, self.key_overlay.cursor.scale(t));
        }
        let lazer_results = self.lazer_results();
        // A section spanning the final note can outlast the results delay (zero in fast mode).
        // Finish its attempt before offering results or fading out the field.
        let looping = self.section.range().is_some();
        let open_ms = results_open_delay(crate::settings::fast_mode(), lazer_results);
        let art_ready = !looping && crate::play_ui::preload_results_art(&mut self.ui, &mut self.renderer, t, self.pf.end_ms(), self.rate);
        let due = if lazer_results {
            !looping && self.lazer_results_due(now, open_ms)
        } else {
            results_due_after(self.play, self.results.shown, self.fail_at.is_some(), t, self.pf.end_ms(), self.rate, open_ms)
        };
        if due && art_ready
            && let Some(s) = self.judge.summary()
        {
            self.open_results(s, lazer_results);
        }
        if self.backdrop.decoding.is_some()
            && let Some(mut r) = self.renderer.take()
        {
            self.upload_background(&mut r);
            self.begin_background(&mut r);
            self.renderer = Some(r);
        }
        self.poll_prewarm();
        let mut practice = self.practice_view();
        // Both menus present failure themselves. The practice HUD's full-screen FAILED
        // banner would otherwise put 55% black over the entire stable run-down.
        let lazer_menus = self.overlays.menus.is_some() && self.lazer_results();
        if lazer_menus || self.ui.is_some() {
            practice.failed = None;
        }
        if self.board.version != crate::scores::version() {
            self.board.version = crate::scores::version();
            self.board.scores = crate::scores::board_for(&self.map_info.md5).into();
        }
        let mod_list = self.mod_list;
        let kind_now = self.menu_kind();
        let controls = self.pause_controls();
        // Minimised or hidden: nothing is drawn (the play went on above).
        if !image.as_ref().is_some_and(osu_render::Frame::is_drawable) {
            self.stats.d.skip_present();
            if let Some(trace) = &mut self.stats.trace {
                trace.submitted(self.stats.frames, None, None);
            }
            self.stats.pending_stamp = None;
            self.stats.pending_motion = None;
            return;
        }
        self.sync_replay_timeline(crate::settings::replay_timeline_marks());
        self.refresh_checks(entered);
        let Some((w, h)) = self.renderer.as_ref().map(Renderer::size) else { return };
        let ms = self.stats.ema_frame_ms;
        let info = HudInfo {
            fail_ms: self.fail_started.filter(|_| self.screen == PlayPhase::Fail).map(|s| s.elapsed().as_secs_f64() * 1000.0),
            time_ms: t,
            rate: self.rate,
            paused: self.pause.flow.paused() && !lazer_menus,
            fps: if ms > 0.0 { 1000.0 / ms } else { 0.0 },
            frame_ms: ms,
            window: [w as f32, h as f32],
            offset_ms: self.timing.offsets.user_ms(),
            offset_age_ms: self.timing.changed_at.map(|c| c.elapsed().as_secs_f64() * 1000.0),
            auto: self.args.auto,
            debug: self.debug,
            practice,
            keys: self.key_overlay,
            mods: mod_list,
            board: self.board.show.then(|| Arc::clone(&self.board.scores)),
        };
        // lazer: a press Alternate or Single Tap blocked flashes the cursor red (`InputBlockingMod`): the legacy cursor reads it from the trail
        let mut blocked = std::mem::take(&mut self.sound.blocked_buf);
        self.judge.take_blocked(&mut blocked);
        for &at in &blocked {
            self.trail.flash(at);
            if let Some(f) = self.lazer_field.as_mut() {
                f.flash_cursor();
            }
        }
        blocked.clear();
        self.sound.blocked_buf = blocked;
        // lazer: Player.cs Player.OnEntering. The entry animation and the HUD see the same
        // host frame as the gameplay clock, including on frames that spend time catching up.
        let elapsed = now.saturating_duration_since(self.start).as_secs_f64() * 1000.0;
        let (scale, alpha) = if lazer_results && !crate::settings::fast_mode() { crate::frame::player_entry(elapsed) } else { (1.0, 1.0) };
        let player = crate::frame::PlayerTransform { scale, alpha };
        // Apply the entry transform before the normal cache refresh and trail/particle geometry generation.
        let drawable_player = player.for_tree_update();
        let hud_ms = self.entry.practice.hud_time(player, elapsed);
        self.update_pieces(t, info.window, drawable_player, (lazer_results && alpha > 0.0).then_some(hud_ms), Some(hud_ms));
        let Some(host) = self.renderer.as_mut() else { return };
        if elapsed >= if crate::settings::fast_mode() { 0.0 } else { 2.0 * osu_lazer::player_loader::screen::CONTENT_OUT_DURATION } {
            if let Some((run, _)) = self.entry.outgoing.take() {
                crate::menu_bg::MenuBackground::evict_menu_logo(host);
                self.entry.unused = Some(run);
            } else if self.entry.unused.as_mut().is_some_and(|run| !run.free_some()) {
                self.entry.unused = None; // a part a frame until here: with the logo's texture all at once cost up to 1 ms
            }
        }
        let loader = self.entry.outgoing.as_mut().map(|(run, time_at_push)| {
            run.set_transition_time(*time_at_push + elapsed);
            run
        });
        let ctx = DrawCtx { assets: &self.assets, judge: self.judge.as_ref(), legacy: self.legacy.as_ref() };
        let started = Instant::now();
        compose_with_loader(&mut self.scene, &mut self.pf, t, &self.input, &self.trail, &info, &ctx, self.lazer_hud.as_mut(), self.lazer_field.as_mut(), loader, player, Some(elapsed));
        self.stats.d.compose_us(started.elapsed().as_micros() as u64);
        if let Some(background) = self.pf.background.as_mut() { background.end_reserve(host) }
        // Keep horizontal replay readings just above the meter. Vertical HUDs own their counters.
        let lazer_counters = self.lazer_hud.as_ref().is_some_and(|h| h.skin() != osu_lazer::hud::HudSkin::Legacy);
        if self.watch.replay.is_some() && self.screen == PlayPhase::Play && !lazer_counters {
            self.watch.stats.paint(&mut self.scene, [w as f32, h as f32], self.pointer, t);
        }
        if self.screen != PlayPhase::Play
            && !(lazer_menus && kind_now.is_some())
            && let Some(ui) = self.ui.as_mut()
        {
            let v = crate::screens::View::new(w as f32, h as f32);
            let [px, py] = self.pointer;
            if self.pause.flow.waiting() {
                let target = host.playfield_to_screen(self.input.cursor);
                let elapsed = self.pf.screen_opened.map_or(0.0, |stamp| stamp.elapsed().as_secs_f64() * 1000.0);
                crate::screens::draw_resume(&mut self.scene, ui, &v, target, self.pointer, elapsed);
            } else if let Some(kind) = kind_now {
                let hover = self.sel.or_else(|| crate::screens::hit_choice(&v, kind, px, py));
                let text = (kind == crate::screens::PauseKind::Fail).then(|| format!("Failed at {:.1} s", self.fail_at.unwrap_or(t) / 1000.0));
                crate::screens::draw_pause_faded(&mut self.scene, ui, &v, kind, hover, text.as_deref(), stable_fail::screen_fade(&self.pf, kind));
            } else if let Some(sm) = &self.results.summary {
                let codes = self.args.extras.play_codes(&self.mods);
                let rank = crate::screens::rank_of(sm.accuracy, sm.miss, crate::scores::silver_mods(&codes));
                // Autoplay and the NoFail a play gets without `--fail` (see `score_record`) show as stable shows them.
                let has = |name: &str| match name {
                    "easy" => codes.contains(&"EZ"),
                    "halftime" => codes.contains(&"HT") || codes.contains(&"DC"),
                    "hardrock" => codes.contains(&"HR"),
                    "doubletime" => codes.contains(&"DT") || codes.contains(&"NC"),
                    "hidden" => codes.contains(&"HD"),
                    "nofail" => self.args.extras.no_fail || (!self.args.enforce_fail() && sm.would_fail_ms.is_some()),
                    "autoplay" => self.args.auto,
                    _ => false,
                };
                let mods: Vec<&'static str> = crate::screens::mod_icon_order().iter().copied().filter(|m| has(m)).collect();
                let since_open_ms = if crate::settings::fast_mode() { crate::screens::LIFE_REVEALED_MS } else { since_end_ms(t, self.pf.end_ms(), self.rate) - RESULTS_OPEN_MS };
                let rv = crate::screens::ResultView {
                    title: &self.map_info.title,
                    creator: &self.map_info.creator,
                    played: &self.results.played,
                    summary: sm,
                    rank,
                    mods,
                    life: &self.results.life,
                    geki_katu: self.results.geki_katu,
                    watched: self.args.auto || self.watch.replay.is_some(),
                    since_open_ms,
                    attempts: (self.section.attempts > 0).then_some((self.section.attempts, self.section.best.map(|b| b.accuracy))),
                    background: self.backdrop.image,
                    new_best: self.score.new_best,
                    pointer: self.pointer,
                };
                // The shown rank's one letter and the back button's current frame go up now (the results art
                // itself was pumped before this screen was allowed to open).
                ui.ensure_rank(host, rank);
                ui.sync_back_frame(host, since_open_ms);
                let back = crate::screens::back_hit(ui, &v).contains(px, py);
                crate::screens::draw_results(&mut self.scene, ui, &v, &rv, back);
                self.misses.paint(&mut self.scene, (w, h), self.pointer, crate::miss_picker::View::Stable);
            }
            if let Some(c) = controls {
                c.paint(&mut self.scene, (w, h), self.pointer);
            }
            if !self.pause.flow.waiting() && ui.tex.contains_key("cursor") && crate::screenshot::cursor_visible() {
                crate::screens::draw_screen_cursor(&mut self.scene, ui, &v, self.pointer);
            }
        }
        if self.screen == PlayPhase::Play || self.screen == PlayPhase::Pause {
            // lazer: the replay overlay is a child of the gameplay clock container, under the pause overlay
            if let Some(m) = self.watch.menus.as_mut() {
                m.resize(w as f32, h as f32);
                m.player_transform(player);
                m.draw(&mut self.scene, self.screen == PlayPhase::Play);
            }
        }
        if let Some(m) = self.overlays.menus.as_mut() {
            m.resize(w as f32, h as f32);
            m.draw(&mut self.scene);
        }
        if lazer_menus && let Some(c) = controls {
            c.paint(&mut self.scene, (w, h), self.pointer);
        }
        // stable: after the last object the picture fades to black, the results open from black.
        if self.play && !looping && self.fail_at.is_none() && self.pf.end_ms().is_finite() {
            let black = crate::screens::black_after_end_fast(since_end_ms(t, self.pf.end_ms(), self.rate), crate::settings::fast_mode());
            if black > 0.0 {
                self.scene.set_window_space(true);
                self.scene.rect([0.0, 0.0], [w as f32, h as f32], [0.0, 0.0, 0.0, black]);
                self.scene.set_window_space(false);
            }
        }
        // lazer: HotkeyRetryOverlay fades the screen to black while the quick-retry key is held (the music and hit sounds fade with it, see above).
        let fade = retry_hold_fade(&self.holds.retry, hold_now);
        if fade > 0.0 {
            self.scene.rect([0.0, 0.0], [w as f32, h as f32], [0.0, 0.0, 0.0, fade]);
        }
        // hook (options/overlay): the stats overlay and the options panel go on top
        self.checks.paint(&mut self.scene, w, h);
        crate::hub::paint_host(&mut self.scene, host);
        {
            let r = host;
            let image = image.expect("acquired frame");
            crate::screenshot::before_frame(r);
            let trace_start = self.stats.trace.as_ref().map(|_| rawinput::qpc_now());
            let render_started = Instant::now();
            let rendered = r.render_to(image, &self.scene);
            let returned = Instant::now();
            let presented = rawinput::qpc_now();
            if let Some(trace) = &mut self.stats.trace {
                let submitted = rendered.as_ref().is_ok_and(|s| s.presented);
                trace.submitted(self.stats.frames, trace_start, submitted.then_some(presented));
            }
            self.stats.d.render_us((returned - render_started).as_micros() as u64);
            crate::screenshot::after_frame(r);
            if let Ok(s) = &rendered {
                crate::hub::frame_rendered(s, r);
                self.stats.d.render_phases(s);
                self.stats.d.render_return(entered, after_acquire, returned, s);
            }
            let stamp = self.stats.pending_stamp.take();
            if let Some(moved) = self.stats.pending_motion.take()
                && rendered.as_ref().is_ok_and(|s| s.presented)
            {
                self.stats.d.motion.record_ms(self.feed.qpc.ms_between(moved, presented));
            }
            if rendered.as_ref().is_ok_and(|s| s.presented) && let Some(stamp) = stamp {
                let d = self.feed.qpc.ms_between(stamp, presented);
                self.stats.present_frames += 1;
                self.stats.present_delay_sum_ms += d;
                self.stats.present_delay_max_ms = self.stats.present_delay_max_ms.max(d);
                self.stats.d.present.record_ms(d);
            }
            if let Err(e) = rendered {
                crate::diag_warn!("render error: {e}");
                self.finish(PlayEnd::Closed);
            }
        }
        self.finish_player_entry(player);
        self.stats.d.frame_work(now.elapsed());
        if !self.marks.first_music_noted
            && let Some(at) = self.marks.pick_at
            && let Some(d) = self.audio.first_music_after(at)
        {
            self.marks.first_music_noted = true;
            crate::say!("timing: first music sample {:.1} ms after the menu pick (written to the device buffer; the device plays it about {:.1} ms later)", d.as_secs_f64() * 1000.0, self.audio.stats().output_delay_ms);
        }
        if !self.marks.first_frame_noted {
            self.note_first_frame();
        }
    }

    /// `--fail`: stops the play where lazer's health ran out and starts the fail screen of the look in use.
    pub(super) fn begin_fail(&mut self, t: f64) {
        let at = self.judge.would_fail().map_or(t, |f| f.time);
        self.fail_at = Some(at);
        if self.lazer_results() {
            // lazer: FailAnimationContainer.Start: the track keeps playing while its frequency runs down (the clock follows it
            // and stops at the end), through the low-pass and high-pass filters at half volume.
            self.audio.start_fail_effect();
        }
        // Stable keeps the music running and runs it down first (`stable_fail.rs`).
        let next = self.pause.flow.on_pause();
        self.pause.flow = next;
        self.judge.set_paused(next.paused());
        self.play_sounds();
        crate::diag::set_live(Some(self.diag_record("failed")));
        crate::say!("failed at {:.1} s (judgement {}); R restarts", at / 1000.0, self.judge.would_fail().map_or(0, |f| f.judgement));
        if let Some(sm) = self.judge.snapshot() {
            self.save_score(&sm, true);
        }
        if !self.lazer_results() {
            self.start_stable_fail_sweep();
        }
        // Leaving focused relative play for the fail screen: hand the virtual position to the host
        // cursor (the fail overlay's pointer stands where the drawn cursor was), then forget it — a
        // retry from here reseeds from the handed-off OS cursor.
        if self.lazer_results() {
            self.hand_off_relative_cursor();
            self.feed.sens.cursor.reset();
            self.screen = PlayPhase::Fail;
            self.sel = None;
        }
        if self.lazer_overlays() {
            // lazer: FailAnimationContainer.Start (2.5 s of effects and the fail sound), then the FailOverlay
            self.fail_started = Some(Instant::now());
            if let (Some(m), Some(sound)) = (self.overlays.menus.as_mut(), &self.sound.fail) {
                m.play_fail_sound(&self.audio, sound);
            }
        }
        if self.lazer_results()
            && let Some(w) = &self.window
        {
            w.set_cursor_visible(true);
        }
    }

    /// Point B of the section loop: records the attempt and seeks to a little before point A. Returns the map time to go on from.
    pub(super) fn finish_loop_attempt(&mut self, mut t: f64) -> f64 {
        // Stage the attempt only at B. A busy audio queue can delay the jump by
        // several frames, but those frames still belong to the same attempt.
        let mut section = self.section.clone();
        let valid = self.checks.valid;
        if let Some(target) = section.check_settled(t, self.judge.as_ref(), self.lead_in, &self.pf.map) {
            let finished = self.judge.section_stats();
            if self.seek_to_practice(target) {
                let comparison = self.record_attempt(finished, valid);
                self.checks.begin(&self.audio);
                self.stats.loop_jumps += 1;
                t = target;
                self.notify(comparison.unwrap_or_else(|| format!("attempt {}", section.attempts)));
                self.section = section;
            }
        }
        t
    }

    /// Saves the finished play and opens the results of the look in use.
    pub(super) fn open_results(&mut self, s: crate::input::Summary, lazer_results: bool) {
        self.results.shown = true;
        self.record_complete_map(&s);
        self.misses = crate::miss_picker::MissPicker::from_play(&self.pf.map, self.judge.as_ref());
        let mut played_mods = self.mods;
        played_mods.rate = self.rate;
        self.misses.setup = Some((played_mods, self.args.extras));
        if lazer_results {
            // lazer: Player.cs Player.progressToResults queues Results once the delay and score preparation finish.
            s.print(&self.map_info.title);
            let mut rec = self.save_score(&s, false);
            // lazer: ReplayPlayer uses the watched ScoreInfo's identity for the local replay button
            // and score list, while retaining the statistics from this playback.
            if let Some((_, date, _)) = self.watch.replay.as_ref().and_then(|r| r.recording.as_ref()) {
                rec.date_ms = *date;
            }
            self.results.handoff = Some(crate::lazer_flow::ResultsHandoff {
                misses: std::mem::take(&mut self.misses),
                recording: self.watch.replay.as_ref().and_then(|r| r.recording.as_ref()).map(|(name, date, _)| (name.clone(), *date)),
                record: rec,
                map_bytes: Some(Arc::clone(&self.map_info.osu_bytes)),
                hits: s.hit_errors.iter().map(|h| (h.time_ms, h.error_ms)).collect(),
                events: s.hit_events.to_vec(),
                od: f64::from(self.pf.map.difficulty.od),
                auto: self.args.auto,
            });
            self.results.summary = Some(s);
            // Leaving focused relative play for lazer's results screen: hand the virtual position to
            // the host cursor, then forget it (the next play is a new `App` anyway).
            self.hand_off_relative_cursor();
            self.feed.sens.cursor.reset();
            // (the frame goes on: its swap chain image is drawn and presented, never dropped)
            self.finish(PlayEnd::Results);
        } else {
            self.results.life = self.life_curve(s.span_ms);
            self.results.geki_katu = self.geki_katu_counts();
            self.results.played = format!("Played by {PLAYER_NAME} on {}.", crate::screens::played_on_now());
            s.print(&self.map_info.title);
            // Without `--fail` a play cannot fail, like stable's NoFail: a play whose health would have run out is kept as a
            // pass marked NF (stable lists NoFail plays in its local ranking).
            self.save_score(&s, false);
            self.results.summary = Some(s);
            // Leaving focused relative play for the results screen: hand the virtual position to the
            // host cursor, then forget it — a retry from here reseeds from the handed-off OS cursor.
            self.hand_off_relative_cursor();
            self.feed.sens.cursor.reset();
            self.screen = PlayPhase::Results;
            crate::diag::set_live(Some(self.diag_record("results")));
            if let Some(w) = &self.window {
                w.set_cursor_visible(self.want_cursor());
            }
        }
    }

    /// Prints the start-up timing of the first frame, once.
    pub(super) fn note_first_frame(&mut self) {
        self.marks.first_frame_noted = true;
        // The startup affinity can be reset during graphics and MMCSS setup.
        #[cfg(windows)]
        crate::qos::apply_window_cpu();
        crate::hub::first_frame_done(); // a play without the menu (search words, `--osz`) ends the start-up laps here
        if let Some(at) = self.marks.pick_at { crate::diag::load_stage("first_frame_ms", at.elapsed().as_secs_f64() * 1000.0); }
        match self.marks.pick_at {
            Some(at) => crate::say!("timing: first gameplay frame {:.1} ms after the menu pick (at {:.0} ms of the run)", at.elapsed().as_secs_f64() * 1000.0, crate::hub::since_start_ms()),
            None => crate::say!("timing: first gameplay frame at {:.0} ms of the run", crate::hub::since_start_ms()),
        }
    }

    /// Moves lazer's playfield and HUD to gameplay time `t` (built at the first call), in a window of `window` pixels.
    pub(super) fn update_pieces(&mut self, t: f64, window: [f32; 2], player: crate::frame::PlayerTransform, entry_ms: Option<f64>, hud_ms: Option<f64>) {
        let fail_ms = self.fail_started.filter(|_| self.screen == PlayPhase::Fail).map(|s| s.elapsed().as_secs_f64() * 1000.0);
        if let Some(f) = self.lazer_field.as_mut() {
            let started = Instant::now();
            let (cursor, left, right) = crate::lazer_field::FieldView::input_of(&self.pf, t, &self.input);
            let break_time = self.pf.break_for_score(t, self.judge.score_completed());
            // lazer: ScalingMode.Gameplay places the playfield in the user's rectangle (the HUD stays on the window)
            let field_area = crate::scaling::field_area(window);
            f.update_for_player(self.judge.as_mut(), &crate::lazer_field::FieldView { map: &self.pf.map, mesh_id_base: self.pf.slider_id_base(), t, window: field_area.0, origin: field_area.1, cursor, left, right, in_break: break_time }, window, player, &self.watch.passes);
            f.set_cursor_visible(!self.pause.flow.waiting());
            f.set_fail_progress(fail_ms, t);
            self.stats.d.field_us(started.elapsed().as_micros() as u64);
        }
        if let Some(h) = self.lazer_hud.as_mut() {
            // lazer: Player.updateGameplayState (`LocalUserPlayingState.Playing`) and HoldForHUD (Control)
            // a watched replay is never `Playing` (lazer: ReplayPlayer keeps LocalUserPlayingState.NotPlaying)
            let playing = !self.args.auto && self.watch.replay.is_none() && !self.pause.flow.paused() && self.fail_at.is_none() && !self.pf.break_for_score(t, self.judge.score_completed());
            h.set_leaderboard_state(playing, self.modifiers.ctrl);
            let view = crate::lazer_hud::PlayView { pf: &self.pf, t, input: &self.input, keys: &self.key_overlay, window, mods: &self.mods, rate: self.rate, auto: self.args.auto, hold: osu_lazer::hud::hold::HoldFrame { progress: self.holds.pause.progress_with(self.start.elapsed().as_secs_f64() * 1000.0, crate::settings::hold_delay()), pointer: (self.pointer != [0.0, 0.0]).then(|| osu_ui::v2(self.pointer[0], self.pointer[1])), always_show: crate::settings::show_hold_button(), hold_delay: crate::settings::hold_delay(), confirm: self.holds.confirm.take(), blocked: self.pause.flow.paused() || self.screen == PlayPhase::Pause } };
            // The replay hit-error UR/MEAN counters (the legacy skin keeps the line drawn below).
            if h.skin() != osu_lazer::hud::HudSkin::Legacy {
                let values = (self.watch.replay.is_some() && self.screen == PlayPhase::Play && crate::settings::replay_hit_error_readout()).then(|| self.watch.stats.hit_error_values(t, crate::replay_stats::READOUT_REFRESH_MS)).flatten();
                h.set_hit_error_readout(values);
            }
            let started = Instant::now();
            h.update_for_player(self.judge.as_mut(), &view, player, entry_ms, hud_ms);
            h.set_fail_progress(fail_ms);
            self.stats.d.hud_us(started.elapsed().as_micros() as u64);
        }
    }

    // lazer: Player.cs Player.checkScoreCompleted / Player.progressToResults
    // The scheduler starts on the host frame of the last judgement. Playback rate, a late
    // miss and a stopped audio clock cannot move that deadline. A seek cancels it.
    pub(super) fn lazer_results_due(&mut self, now: Instant, delay_ms: f64) -> bool {
        if !self.play || self.results.shown || self.fail_at.is_some() {
            return false;
        }
        if self.results.completed_at.is_none() && self.judge.score_completed() {
            self.results.completed_at = Some(now);
        }
        self.results.completed_at.is_some_and(|at| now.saturating_duration_since(at).as_secs_f64() * 1000.0 >= delay_ms)
    }

    // lazer: GameplayClockContainer.cs GameplayClockContainer.Start (SchedulerAfterChildren)
    pub(crate) fn finish_player_entry(&mut self, player: crate::frame::PlayerTransform) {
        if self.entry.practice.ready(player) && !self.over {
            self.drain_input();
            self.feed.feeder.hold_through(&self.input);
            self.entry.practice.holding = false;
            if !self.pause.flow.paused() && !self.music.gate.waiting() {
                self.audio.play();
            }
        }
    }
}
