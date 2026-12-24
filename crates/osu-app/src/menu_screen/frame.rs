//! Drawing a menu frame: acquiring a picture and presenting it, the layer above the frame, and the
//! window events that drive the menu.

use super::*;

impl<'r, 's> MenuApp<'r, 's> {
    /// osu-rs: a click on a row of the local profile page selects that play's map: the main menu enters song select (as Solo does), song select
    /// changes its selection (the music keys' road: `change_track`).
    pub(super) fn profile_jump(&mut self) {
        if !matches!(self.screens.screen(), Shown::MainMenu | Shown::SongSelect) {
            return;
        }
        let Some(d) = crate::lazer_profile::take_jump() else { return };
        if !self.list.menu.select(d) {
            return;
        }
        let set = d.set.0 as u32;
        if let Some(l) = self.lazer.as_mut() {
            l.select(set, d.index as u16);
        }
        let set_changed = self.lazer_set != Some(set);
        self.lazer_set = Some(set);
        self.preview.selected_lazer(d, set_changed);
        if self.screens.screen() == Shown::MainMenu {
            self.enter_select();
        }
    }

    pub(super) fn frame(&mut self) {
        let t0 = Instant::now();
        let gap = (t0 - self.last).as_secs_f64() * 1000.0;
        // The next frame is one period after this one's due time (so the average rate holds), never in the past.
        if let Some(cap) = self.args.active_cap() {
            self.next_frame = (self.next_frame + Duration::from_secs_f64(1.0 / cap)).max(t0);
        }
        self.frame_inner();
        let ms = t0.elapsed().as_secs_f64() * 1000.0;
        let st = &mut self.frame_stats;
        if st.0 == 0 {
            crate::say!("startup: first frame() (update, draw, present) {ms:.1} ms (at {:.0} ms)", crate::hub::since_start_ms());
        }
        st.0 += 1;
        st.1 += ms;
        // The first frames pay for start-up (pipelines, first upload); they are not the scroll.
        if st.0 > 120 {
            st.2 = st.2.max(ms);
        }
        if st.0 > 120 {
            st.3 = st.3.max(gap);
        }
    }

    /// Fills the local ranking panel when the selection or the saved scores changed.
    pub(super) fn sync_scores(&mut self) {
        // lazer: BeatmapLeaderboardWedge.cs BeatmapLeaderboardWedge.RefetchScores
        // Song select is preloaded here. Start the rows' entry fades when the player can see them.
        if self.main_active() {
            return;
        }
        let Some(d) = self.list.menu.selection() else { return };
        let ver = crate::scores::version();
        if !self.lazer_on() && self.ranks_seen != ver {
            self.list.menu.set_local_ranks(&crate::scores::top_ranks());
            if self.ranks_seen == 0 {
                let collections = self.list.collections();
                self.list.menu.refresh_collections(&collections);
            }
            self.ranks_seen = ver;
        }
        let moved = self.scores_seen.0 != Some(d);
        if moved && let Some(l) = self.lazer.as_mut() {
            // a new difficulty: the footer's map numbers and the mod-adjusted stars follow it
            let options = *self.list.menu.options();
            l.mods_changed(&options);
        }
        if !moved && self.scores_seen.2 != ver && let Some(l) = self.lazer.as_mut() {
            // a score was saved (back from a play): the played file may be a newer revision than the one selected
            l.reread_selection();
        }
        let (md5, max_combo) = if self.lazer_on() && let Some(l) = self.lazer.as_ref() {
            l.selection_score_details(d)
        } else {
            (None, None)
        };
        let key = (Some(d), md5, ver);
        if self.scores_seen == key {
            return;
        }
        self.scores_seen = key;
        let rows = if self.lazer_on() && let Some(l) = self.lazer.as_mut() {
            let md5 = self.scores_seen.1.clone();
            let records = md5.as_deref().map(crate::scores::records_for).unwrap_or_default();
            let rows: Vec<_> = records.iter().map(crate::scores::ScoreRecord::row).collect();
            let misses: Vec<_> = records.iter().map(|r| r.miss).collect();
            let replays: Vec<_> = records.iter().map(|r| crate::replays::path_of(r).is_some()).collect();
            l.set_map_max_combo(max_combo);
            l.set_scores(md5, &rows, &misses, &replays);
            rows
        } else {
            let md5 = self.lib.difficulty(d).and_then(|(_, diff)| diff.md5.as_ref().map(ToString::to_string))
                .or_else(|| self.lib.read_osu(d).ok().map(|b| osu_core::golden::md5_hex(&b)));
            md5.as_deref().map(crate::scores::rows_for).unwrap_or_default()
        };
        self.list.menu.set_scores(d, rows);
    }

    pub(super) fn frame_inner(&mut self) {
        // the first frame is timed in steps (`startup:` laps); later frames are not
        let mut ft = (!self.first_frame_noted).then(Instant::now);
        macro_rules! fl {
            ($what:expr) => {
                if let Some(t) = ft.as_mut() {
                    lap(concat!("first frame: ", $what), t);
                }
            };
        }
        let script_done = self.script_at >= self.script.len();
        if let Some(limit) = self.args.exit_after
            && (self.script.is_empty() || script_done)
            && self.start.elapsed().as_secs_f64() >= limit
        {
            let (n, sum, worst, gap) = self.frame_stats;
            crate::say!("menu: {n} frames, frame() average {:.3} ms, worst {worst:.2} ms, worst gap between frames {gap:.1} ms", sum / f64::from(n.max(1)));
            self.exit = Some(self.screens.quit());
            return;
        }
        self.ensure_lazer();
        self.wake_search_index();
        self.ensure_stable_list();
        fl!("ensure_lazer");
        self.profile_jump();
        self.script_step();
        if self.exit.is_some() {
            return;
        }
        // The swap chain's wait (frame latency, vsync) comes first; what the frame shows
        // is worked out after it. Occluded no image is taken (the update still runs; the drawable check below skips the build).
        let image = match self.renderer.as_ref().filter(|_| !self.occluded) {
            Some(r) => match r.acquire() {
                Ok(f) => Some(f),
                Err(e) => {
                    crate::diag_warn!("render error: {e}");
                    self.exit = Some(self.screens.quit());
                    return;
                }
            },
            None => None,
        };
        fl!("swap chain acquire");
        // A hidden launch should not advance the intro or play its voices before the first image.
        if !self.first_frame_noted && self.main_active() && !image.as_ref().is_some_and(osu_render::Frame::is_drawable) {
            return;
        }
        // The time step is read after the wait, so the motion it drives matches the moment the frame is shown.
        let now = Instant::now();
        let dt = (now - self.last).as_secs_f32();
        self.last = now;
        if self.stable_main_on() {
            self.update_stable_main();
        } else if self.main_active() {
            self.update_main();
        } else if self.flow_active() || self.stable_loader.is_some() {
            self.update_flow();
            // The list does not tick behind the loader, but a running panels wipe-out must keep moving.
            self.list.menu.wipe.advance(dt);
        } else if self.lazer_on() {
            self.update_lazer();
        } else {
            let next = self.list.update(&mut self.screens, dt);
            self.after(next);
        }
        fl!("update (menu, lazer, flow)");
        // First present the intro (or Fast mode's menu). Stable opens its buttons after the logo hold.
        if self.first_frame_noted && (!self.stable_main_on() || self.stable_main.layout(now).open > 0.0) {
            self.preview.tick(self.screens.screen());
        }
        fl!("preview.tick");
        // lazer: the track mixer's filters and volume adjustments (a dialog's duck, the loader's fade), moved by this frame's clock
        if let Some(e) = self.flow_engine() {
            crate::track_fx::apply(&e);
        }
        if self.preview.take_ended() && self.main_idle() && self.preview.outro.is_none() {
            self.change_track(false);
        }
        self.sync_scores();
        self.open_clicked_scores();
        fl!("sync_scores, open_clicked_scores");
        if self.leaving.is_some_and(|at| at.elapsed() >= MAIN_FADE_OUT) {
            if let Some(m) = self.lazer_menu.as_mut() {
                m.tick_outgoing();
            }
            self.leaving = None;
        }
        if self.select_leaving.is_some_and(|at| at.elapsed() >= SELECT_EXIT) {
            if let Some(l) = self.lazer.as_mut() {
                l.finish_outgoing();
            }
            self.select_leaving = None;
        }
        self.tick_stable_fade();
        let main_on = self.main_active();
        // During a stable fade the outgoing screen draws until the fade-in begins, then the incoming
        // one (the flow has already flipped; only the drawing lags, under the black overlay below).
        let stable_on = match self.stable_fade.as_ref() {
            Some(f) => f.draws_main_menu(Instant::now()),
            None => self.stable_main_on(),
        };
        let flow_on = self.flow_active();
        // While the panels wipe off to a play, song select draws instead of the stable loader screen.
        let wiping_out = self.stable_loader.as_ref().is_some_and(|l| !crate::settings::fast_mode() && l.elapsed_ms(Instant::now()) < osu_menu::WIPE_OUT_MS);
        let Some(host) = self.renderer.as_mut() else { return };
        // Minimised or hidden: nothing can be drawn.
        if !image.as_ref().is_some_and(osu_render::Frame::is_drawable) {
            return;
        }
        let (w, h) = host.size();
        self.scene.clear();
        if let Some(l) = self.lazer.as_mut() { l.set_pointer(Some(self.cursor)); }
        let lazer_on = self.lazer.is_some() && lazer_select::wanted();
        if flow_on {
            // the loader or the results screen over the beatmap's picture
            let level = self.flow.loader.as_ref().map(|r| r.level()).or_else(|| self.flow.results.as_ref().map(|r| r.level())).unwrap_or(1.0);
            if let Some(mut l) = self.lazer.take() {
                l.draw_picture(&mut self.scene, w as f32, h as f32, level);
                self.lazer = Some(l);
            }
            if self.select_leaving.is_some() && let Some(l) = self.lazer.as_mut() {
                l.draw_outgoing(&mut self.scene, w as f32, h as f32);
            }
            self.flow.draw_outgoing(&mut self.scene, [w as f32, h as f32]);
            if let Some(run) = self.flow.loader.as_mut() {
                run.draw(&mut self.scene);
            }
            if let Some(outgoing) = self.outgoing_player.as_mut() {
                outgoing.draw(&mut self.scene, [w as f32, h as f32]);
            }
            if let Some(run) = self.flow.results.as_mut() {
                run.draw(&mut self.scene);
            }
        } else if main_on {
            // lazer's main menu over the beatmap's picture
            if let (Some(mut l), Some(mut m)) = (self.lazer.take(), self.lazer_menu.take()) {
                l.draw_menu_picture(&mut self.scene, w as f32, h as f32, m.background_level());
                m.draw(&mut self.scene);
                if self.select_leaving.is_some() {
                    l.draw_outgoing(&mut self.scene, w as f32, h as f32);
                }
                // lazer: `Game.FadeTo(0.01, exit_delay)` after the goodbye started: everything dims to 1 %
                let black = m.exit_black();
                if black > 0.0 {
                    self.scene.rect([0.0, 0.0], [w as f32, h as f32], [0.0, 0.0, 0.0, black]);
                }
                self.lazer = Some(l);
                self.lazer_menu = Some(m);
            }
        } else if stable_on {
            // the stable look's main menu: the skin's menu background, the cookie and its bars
            let v = crate::screens::View::new(w as f32, h as f32);
            let layout = self.stable_main.layout(Instant::now());
            match self.stable_ui.as_ref() {
                Some(ui) => crate::stable_main::draw(&mut self.scene, ui, &v, self.stable_bg, layout, self.stable_pulse, self.cursor, self.stable_cursor.as_ref()),
                None => crate::stable_main::draw_background(&mut self.scene, &v, self.stable_bg, layout.open),
            }
        } else if let Some(l) = self.stable_loader.as_ref().filter(|_| !wiping_out) {
            // the stable look's loading screen before the play (after the panels' wipe-out, while a
            // slow load is still running; a ready map hands over at the wipe's end and never shows it)
            let v = crate::screens::View::new(w as f32, h as f32);
            let elapsed = l.elapsed_ms(Instant::now());
            match self.stable_ui.as_ref() {
                Some(ui) => crate::stable_main::draw_loader(&mut self.scene, ui, &v, self.stable_bg, &l.title, elapsed, self.cursor, self.stable_cursor.as_ref()),
                None => crate::stable_main::draw_background(&mut self.scene, &v, self.stable_bg, 1.0),
            }
        } else if lazer_on && let Some(mut l) = self.lazer.take() {
            // lazer's screen; the stable mods overlay (and its cursor) goes over it while it is open
            if self.leaving.is_some() && let Some(m) = self.lazer_menu.as_mut() {
                m.resize(w as f32, h as f32);
                m.tick_outgoing();
                l.draw_picture(&mut self.scene, w as f32, h as f32, osu_lazer::song_select::background::brightness());
                m.draw_content(&mut self.scene);
                l.draw_content(&mut self.scene, w as f32, h as f32);
            } else {
                l.draw(&mut self.scene, w as f32, h as f32);
            }
            if self.list.menu.overlay_open() {
                self.list.menu.draw_backdrop = false;
                self.list.menu.build(&mut self.scene, w, h);
            }
            self.lazer = Some(l);
        } else {
            self.list.menu.draw_backdrop = true;
            // The list's baked-in art can belong to a different skin. Use the same live
            // cursor as the main screen and loader, above the settings overlay.
            let shared = self.stable_cursor.is_some();
            self.list.menu.draw_cursor = !shared;
            self.list.menu.build(&mut self.scene, w, h);
            self.list.menu.draw_cursor = true;
            if shared {
                crate::stable_main::submit_cursor(self.stable_cursor.as_ref(), self.cursor);
            }
            self.images.pump(&mut self.list.menu, host);
        }
        if self.screens.screen() == Shown::Results
            && self.flow.results.as_mut().is_some_and(|run| run.shows_score_overview(self.result_misses.0))
        {
            self.result_misses.1.paint(&mut self.scene, (w, h), self.cursor, crate::miss_picker::View::Lazer);
        }
        fl!("build the scene");
        if lazer_on && !flow_on {
            self.flow.draw_outgoing(&mut self.scene, [w as f32, h as f32]);
            if !main_on && let Some(player) = self.outgoing_player.as_mut() {
                player.draw(&mut self.scene, [w as f32, h as f32]);
            }
        }
        if let Some(n) = self.screens.notice.as_ref() {
            n.draw(&mut self.scene, w as f32, h as f32);
        }
        // hook (options/overlay): the stats overlay's audio numbers (the preview), then the overlay and the options panel
        if let Some(e) = self.preview.engine.as_ref() {
            crate::hub::feed_audio(e, e.clock().now_ms(), 1.0, e.is_playing());
        }
        crate::hub::paint_host(&mut self.scene, host);
        crate::app::stable_transition::paint_black(&mut self.scene, self.stable_fade.as_ref(), w as f32, h as f32);
        fl!("overlay paint");
        {
            let r = host;
            let image = image.expect("acquired frame");
            crate::screenshot::before_frame(r);
            let rendered = r.render_to(image, &self.scene);
            crate::screenshot::after_frame(r);
            if let Ok(s) = &rendered {
                crate::hub::frame_rendered(s, r);
            }
            if let Err(e) = rendered {
                crate::diag_warn!("render error: {e}");
                self.exit = Some(self.screens.quit());
            }
        }
        fl!("render (scene to GPU, present)");
        if !self.first_frame_noted {
            self.first_frame_noted = true;
            crate::hub::first_frame_done();
            let mb = crate::overlay::working_set_mb().unwrap_or(0.0);
            crate::say!("startup: first menu frame {:.0} ms after process start, working set {mb:.0} MB", crate::hub::since_start_ms());
            crate::diag::session_set("first_menu_frame_ms", serde_json::json!(crate::hub::since_start_ms().round()));
        }
    }

    /// Forward releases even when an overlay has taken keyboard focus from song select.
    pub(crate) fn sync_select_modifiers(&mut self, event: &WindowEvent, consumed: bool) {
        use winit::keyboard::KeyCode;
        let Some(select) = &mut self.lazer else { return };
        match event {
            WindowEvent::Focused(false) => select.host.sync_released_modifiers(false, false),
            WindowEvent::ModifiersChanged(m) => select.host.sync_released_modifiers(m.state().control_key(), m.state().shift_key()),
            WindowEvent::KeyboardInput { event, .. } if consumed && event.state == ElementState::Released => match event.physical_key {
                PhysicalKey::Code(KeyCode::ControlLeft | KeyCode::ControlRight) => select.host.sync_released_modifiers(false, true),
                PhysicalKey::Code(KeyCode::ShiftLeft | KeyCode::ShiftRight) => select.host.sync_released_modifiers(true, false),
                _ => {}
            },
            _ => {}
        }
    }

    /// The window's modifier state changed (see `SongSelectHost::sync_modifiers`).
    pub(crate) fn sync_modifiers(&mut self, state: winit::keyboard::ModifiersState) {
        if let Some(l) = self.lazer.as_mut() {
            l.host.sync_modifiers(state.control_key(), state.shift_key());
        }
    }

    pub(crate) fn window_event(&mut self, event: WindowEvent) {
        match event {
            // lazer: OsuGame.AttemptExit -> MainMenu.OnExiting: in the Lazer presentation the close asks for
            // confirmation on the main menu (from song select the menu first becomes current again, as
            // PerformFromMenuRunner makes it current); a second close with the dialog up presses its Ok button.
            WindowEvent::CloseRequested => {
                if self.lazer_on() && self.lazer_menu.is_some() && matches!(self.screens.screen(), Shown::MainMenu | Shown::SongSelect) {
                    if self.screens.screen() == Shown::SongSelect {
                        self.back_to_main();
                    }
                    if let Some(m) = self.lazer_menu.as_mut() {
                        m.request_exit();
                    }
                } else {
                    self.exit = Some(self.screens.quit());
                }
            }
            WindowEvent::Resized(s) => {
                crate::diag::window_resized(s.width, s.height);
                if let Some(r) = self.renderer.as_mut() {
                    r.resize(s.width, s.height);
                }
                self.dispatch(Event::Resized { width: s.width, height: s.height });
            }
            WindowEvent::CursorMoved { position, .. } => {
                self.cursor = [position.x as f32, position.y as f32];
                self.dispatch(Event::MouseMove { x: self.cursor[0], y: self.cursor[1] });
                let open = self.list.menu.overlay_open();
                let on_select = matches!(self.screens.screen(), Shown::SongSelect | Shown::Intro);
                if let Some(m) = self.lazer_menu.as_mut().filter(|_| !on_select) {
                    m.mouse_move(self.cursor[0], self.cursor[1]);
                }
                if let Some(run) = self.flow.loader.as_mut() {
                    run.mouse_move(self.cursor[0], self.cursor[1]);
                }
                if let Some(run) = self.flow.results.as_mut() {
                    run.mouse_move(self.cursor[0], self.cursor[1]);
                }
                if let Some(l) = self.lazer.as_mut() {
                    l.host.mouse = Some(osu_ui::v2(self.cursor[0], self.cursor[1]));
                    if !open && on_select {
                        l.host.mouse_move(self.cursor[0], self.cursor[1]);
                    }
                }
            }
            // framework: `CursorInWindow` going false clears hover in every tree the window feeds, as the
            // CursorMoved arm above feeds them (the loader's and results' own screens included)
            WindowEvent::CursorLeft { .. } => {
                let on_select = matches!(self.screens.screen(), Shown::SongSelect | Shown::Intro);
                if let Some(m) = self.lazer_menu.as_mut().filter(|_| !on_select) {
                    m.mouse_leave();
                }
                if let Some(run) = self.flow.loader.as_mut() {
                    run.mouse_leave();
                }
                if let Some(run) = self.flow.results.as_mut() {
                    run.mouse_leave();
                }
                if on_select
                    && let Some(l) = self.lazer.as_mut()
                {
                    l.host.mouse_leave();
                }
            }
            WindowEvent::Focused(active) => {
                self.window_active = active;
                if let Some(run) = self.flow.loader.as_mut() {
                    run.set_window_active(active);
                }
            }
            WindowEvent::MouseInput { state, button, .. } if self.flow_active() => {
                if state == ElementState::Pressed && button == MouseButton::Left
                    && self.screens.screen() == Shown::Results
                    && self.flow.results.as_mut().is_some_and(|run| run.shows_score_overview(self.result_misses.0))
                    && let Some(r) = self.renderer.as_ref()
                    && let Some(click) = self.result_misses.1.click(r.size(), self.cursor, crate::miss_picker::View::Lazer)
                {
                    if let crate::miss_picker::Click::Practise(range) = click {
                        let built = self.screens.practise_miss(range, self.result_misses.1.setup);
                        self.ask(built);
                    }
                    return;
                }
                if let Some(b) = crate::input_modes::ui_button(button) {
                    let down = state == ElementState::Pressed;
                    if let Some(run) = self.flow.loader.as_mut() {
                        run.mouse_button(b, down);
                    }
                    if let Some(run) = self.flow.results.as_mut() {
                        run.mouse_button(b, down);
                    }
                }
            }
            WindowEvent::MouseWheel { delta, .. } if self.flow_active() => {
                let (delta, precise) = crate::scroll_input::from_winit(&delta);
                if let Some(run) = self.flow.loader.as_mut() {
                    run.scroll_delta(delta, precise);
                }
                if let Some(run) = self.flow.results.as_mut() {
                    run.scroll_delta(delta, precise);
                }
            }
            WindowEvent::Ime(ime) => self.ime_event(&ime),
            WindowEvent::KeyboardInput { event, .. } if self.flow_active() || self.stable_loader.is_some() => self.flow_key(&event),
            WindowEvent::KeyboardInput { event, .. } if self.music_key(&event) => {}
            // The stable main menu: a click acts on its bars (or opens them on the cookie); Enter and Esc
            // work as its bars do (Play row, then Solo; Esc back to the first row from the Solo row).
            WindowEvent::MouseInput { state: ElementState::Pressed, button: MouseButton::Left, .. } if self.stable_main_on() => {
                self.stable_main_click_at(self.cursor[0], self.cursor[1]);
            }
            WindowEvent::KeyboardInput { event, .. } if self.stable_main_on() => {
                self.stable_main_key(&event);
            }
            WindowEvent::MouseInput { state, button, .. } if self.main_active() => {
                let b = crate::input_modes::ui_button(button);
                if let (Some(b), true) = (b, self.main_idle())
                    && let Some(m) = self.lazer_menu.as_mut()
                {
                    m.mouse_button(b, state == ElementState::Pressed);
                }
            }
            WindowEvent::MouseWheel { delta, .. } if self.main_active() => {
                let (delta, precise) = crate::scroll_input::from_winit(&delta);
                if self.main_idle()
                    && let Some(m) = self.lazer_menu.as_mut()
                {
                    m.scroll_delta(delta, precise);
                }
            }
            WindowEvent::KeyboardInput { event, .. } if self.main_active() => self.main_key(&event),
            WindowEvent::MouseInput { state, button, .. } if self.lazer_on() => {
                let down = state == ElementState::Pressed;
                // the window-level left-button state (the window owner records it too; this keeps
                // direct/unit paths in step): a captured release aborts a dialog hold against it
                if button == MouseButton::Left {
                    crate::hub::with(|h| h.mouse_left_down = down);
                }
                if self.list.menu.overlay_open() {
                    // the stable mods overlay takes the clicks
                    if down && button == MouseButton::Left {
                        self.dispatch(Event::Click { x: self.cursor[0], y: self.cursor[1] });
                    }
                } else if let Some(l) = self.lazer.as_mut() {
                    if let Some(b) = crate::input_modes::ui_button(button) {
                        l.host.mouse_button(b, down);
                    }
                } else if down && button == MouseButton::Left {
                    self.dispatch(Event::Click { x: self.cursor[0], y: self.cursor[1] });
                }
            }
            WindowEvent::MouseInput { state: ElementState::Pressed, button: MouseButton::Left, .. } => {
                self.dispatch(Event::Click { x: self.cursor[0], y: self.cursor[1] });
            }
            WindowEvent::MouseInput { state: ElementState::Pressed, button: MouseButton::Right, .. } if !self.stable_main_on() => {
                self.dispatch(Event::RightClick { x: self.cursor[0], y: self.cursor[1] });
            }
            WindowEvent::MouseWheel { delta, .. } => {
                let (delta, precise) = crate::scroll_input::from_winit(&delta);
                match self.lazer.as_mut().filter(|_| lazer_select::wanted() && !self.list.menu.overlay_open()) {
                    Some(l) => l.host.scroll_delta(delta, precise),
                    None => self.dispatch(Event::Wheel(delta.y)),
                }
            }
            WindowEvent::KeyboardInput { event, .. } if self.lazer_on() && !self.list.menu.overlay_open() => self.lazer_key(&event),
            WindowEvent::KeyboardInput { event, .. } if event.state == ElementState::Pressed => self.stable_key(&event),
            WindowEvent::RedrawRequested => self.frame(),
            _ => {}
        }
    }

    pub(crate) fn about_to_wait(&mut self, el: &winit::event_loop::ActiveEventLoop) {
        if crate::pacing::occluded_wait(el, &self.window, &mut self.occluded_tick, self.occluded) {
            return;
        }
        // With a frame cap the loop sleeps until the next frame is due instead of drawing as fast as it can.
        if self.args.active_cap().is_some() && Instant::now() < self.next_frame {
            el.set_control_flow(winit::event_loop::ControlFlow::WaitUntil(self.next_frame));
            return;
        }
        if let Some(w) = &self.window {
            w.request_redraw();
        }
    }
}
