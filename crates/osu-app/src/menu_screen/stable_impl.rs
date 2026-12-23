//! The stable look's main-menu methods of `MenuApp`, and the key paths they share with lazer's screens.
//! Moved here so `menu_screen.rs` does not grow (see `tools/check/bloat-budgets.json`).

use super::*;

impl<'r, 's> MenuApp<'r, 's> {
    /// Whether the stable look's main menu is the screen on show. Lazer's menu may be built and suspended
    /// underneath (kept across a switch to Stable, restored on the switch back); under Presentation=Stable
    /// `main_active` is false anyway, so this alone decides.
    pub(super) fn stable_main_on(&self) -> bool {
        self.screens.stable_main() && self.screens.screen() == Shown::MainMenu
    }

    /// Whether the stable look is on show (Presentation=Stable, or its main menu is the one under the
    /// current screen): the only case the stable fade and wipes run in. Lazer's path never sees them.
    pub(super) fn stable_look(&self) -> bool {
        crate::settings::presentation() == crate::settings::Presentation::Stable || self.screens.stable_main()
    }

    /// Gives the stable menu its fonts, pictures and image slots (once per renderer).
    pub(super) fn set_up_stable_menu(&mut self, host: &mut Renderer, kit: &Kit) {
        if !self.images.slots_reserved {
            self.list.menu.clear_ui();
            if let Some(u) = kit.ui.as_ref().and_then(|u| u.menu_ui()) {
                self.list.menu.set_ui(u);
            }
            menu_images::reserve_slots(host, &mut self.list.menu);
            self.images.slots_reserved = true;
        }
        crate::ui_assets::install_menu_pictures();
    }

    /// The player switched to Presentation=Stable with the menu up: loads the stable art and gives the menu its use.
    /// The replaced set's pictures are freed first, so two loads never sit on the renderer together (the old
    /// set's pages leaked short of this), and the menu's own handle tracks the new set.
    pub(crate) fn load_stable_ui(&mut self, kit: &mut Kit) {
        let Some(mut host) = self.renderer.take() else { return };
        if let Some(mut old) = kit.ui.take() {
            old.free_pictures(&mut host);
        }
        kit.ui = Some(crate::ui_assets::UiAssets::load(&mut host));
        self.set_up_stable_menu(&mut host, kit);
        self.stable_ui = kit.ui.clone();
        self.renderer = Some(host);
    }

    /// Builds the stable song list when it can first be on show (a run in the lazer look makes none), with the star ratings that
    /// came before; `sync_scores` gives it its ranks.
    pub(super) fn ensure_stable_list(&mut self) {
        if !self.lazer_on() && self.list.ensure_listed() {
            self.list.menu.apply_stars(&self.stars_seen);
            self.ranks_seen = 0;
        }
    }

    /// Starts a stable screen-change fade (stable look on, fast mode off; lazer's path never fades here).
    pub(super) fn start_stable_fade(&mut self, fade: fn(Instant) -> StableFade) {
        if crate::app::stable_transition::wanted(self.stable_look()) {
            self.stable_fade = Some(fade(Instant::now()));
        }
    }

    /// Song select arrives with its source already gone (a play ended, the loader was left): the fade-in from black
    /// and the panels' wipe-in run now. A fade started by `enter_select` covers its own arrival, so this skips then.
    pub(super) fn stable_select_arrives(&mut self) {
        if self.stable_fade.is_none() && self.screens.screen() == Shown::SongSelect {
            self.start_stable_fade(StableFade::arriving_select);
            if self.stable_fade.is_some() {
                self.list.menu.wipe.begin_in();
            }
        }
    }

    /// One frame of the stable screen-change fade: begins the song-select wipe-in when the fade-in
    /// starts, and drops the fade when it is done. Non-stable looks have no fade here.
    pub(super) fn tick_stable_fade(&mut self) {
        if !self.stable_look() {
            self.stable_fade = None;
            return;
        }
        let Some(fade) = self.stable_fade.as_mut() else { return };
        let now = Instant::now();
        if fade.dest_is_select() && fade.begin_wipe_in_due(now) {
            self.list.menu.wipe.begin_in();
        }
        // `fade` is no longer borrowed across the assignment below (its answers are taken first).
        let done = fade.elapsed_ms(now) >= crate::app::stable_transition::TOTAL_MS;
        if done {
            self.stable_fade = None;
        }
    }

    /// Uploads the skin's `menu-background` picture and cursor pictures for the stable main menu, once per
    /// skin choice.
    pub(super) fn ensure_stable_main_art(&mut self) {
        let choice = crate::settings::current().skin;
        if self.stable_bg_tried && self.stable_bg_choice == choice {
            return;
        }
        let Some(r) = self.renderer.as_mut() else { return };
        self.stable_bg_tried = true;
        self.stable_bg_choice = choice.clone();
        if let Some(old) = self.stable_bg.take() {
            r.remove_image(old.id);
        }
        self.stable_bg = crate::legacy::menu_background_texture(choice.as_deref())
            .filter(|(_, [w, h])| *w > 1 && *h > 1)
            .or_else(|| crate::menu_bg::default_texture_picture(&crate::skin::asset_dir()?, "Backgrounds/bg4"))
            .and_then(|(px, [w, h])| {
                let (px, [w, h]) = crate::menu_bg::clamp_rgba_size(px, [w, h]);
                r.add_image(&px, w, h).map(|id| osu_menu::Img { id, size: [w as f32, h as f32] })
            });
        if let Some(pics) = self.stable_cursor.take() {
            r.remove_picture(pics.cursor.0);
            if let Some(m) = pics.middle {
                r.remove_picture(m.0);
            }
        }
        let pic = |r: &mut Renderer, name: &str| {
            crate::legacy::skin_texture(choice.as_deref(), name).and_then(|(px, [w, h], disp)| r.create_picture(&px, w, h).map(|id| (id, disp)))
        };
        self.stable_cursor = pic(r, "cursor").map(|cursor| crate::stable_main::CursorPics { cursor, middle: pic(r, "cursormiddle") });
    }

    /// One frame of the stable main menu: the music's beat for the cookie, and the welcome sound the first time.
    pub(super) fn update_stable_main(&mut self) {
        let _ = self.sync_beat();
        lazer_menu::set_clock(&mut self.beat, self.preview.track_time_ms());
        match self.preview.engine.as_ref() {
            Some(e) => e.music_levels(&mut self.levels),
            None => self.levels = osu_audio::MusicLevels::default(),
        }
        lazer_menu::set_levels(&mut self.beat, &self.levels);
        let own = self.stable_main.elapsed_ms(Instant::now());
        self.stable_pulse = self.stable_main.pulse(&self.beat, own);
        self.play_stable_welcome();
    }

    /// The welcome sound, only when the player's skin has one (`welcome` in the skin): silent otherwise, as stable.
    pub(super) fn play_stable_welcome(&mut self) {
        if !self.stable_main.take_welcome() {
            return;
        }
        let Some(e) = self.preview.engine.clone() else { return };
        let choice = crate::settings::current().skin;
        if let Some(bytes) = crate::legacy::skin_sound(choice.as_deref(), "welcome")
            && let Ok(id) = e.load_ui_sample_bytes(&std::path::PathBuf::from("skin/stable-menu-welcome"), bytes)
        {
            e.play_sample_pitched(id, 1.0, 0.0, 1.0);
        }
    }

    /// A click on the stable main menu: a bar acts, the cookie toggles the bars (measured in stable:
    /// open about 430 ms, shut about 1830 ms), anything else does nothing. Play swaps to the Solo/Multi/Back
    /// row (about 170 ms cross-fade, measured); Solo starts song select, Back returns to the first row, and
    /// the greyed Multi (online play, out of scope) does nothing.
    pub(super) fn stable_main_click_at(&mut self, px: f32, py: f32) {
        if !self.stable_main_on() {
            return;
        }
        let Some(r) = self.renderer.as_ref() else { return };
        let (w, h) = r.size();
        let v = crate::screens::View::new(w as f32, h as f32);
        let now = Instant::now();
        let layout = self.stable_main.layout(now);
        match crate::stable_main::hit_bar(&v, layout, px, py) {
            Some(crate::stable_main::BarHit::Main(crate::stable_main::MainButton::Play)) => {
                self.stable_main.open_play_row(now);
            }
            Some(crate::stable_main::BarHit::Main(crate::stable_main::MainButton::Options)) => self.want_options = Some(OptionsTarget::Default),
            Some(crate::stable_main::BarHit::Main(crate::stable_main::MainButton::Exit)) => self.exit = Some(self.screens.quit()),
            Some(crate::stable_main::BarHit::Sub(crate::stable_main::SubButton::Solo)) => {
                // Back on the first row for the return from song select (stable's Solo->select fade runs
                // from the submenu; the row is swapped back here, long settled by the time the player returns).
                self.stable_main.back_to_main_row(now);
                self.enter_select();
            }
            Some(crate::stable_main::BarHit::Sub(crate::stable_main::SubButton::Multi)) => {}
            Some(crate::stable_main::BarHit::Sub(crate::stable_main::SubButton::Back)) => {
                self.stable_main.back_to_main_row(now);
            }
            None => {
                if crate::stable_main::hit_cookie(&v, layout, self.stable_pulse, px, py) {
                    self.stable_main.toggle_cookie(now);
                }
            }
        }
    }

    /// A key on the stable main menu: Esc on the Solo row goes back to the first row (as Back does), Enter
    /// works like the bars (Play opens the second row, then Solo starts song select). Repeats are not sent.
    pub(super) fn stable_main_key(&mut self, event: &winit::event::KeyEvent) {
        if event.repeat || event.state != ElementState::Pressed {
            return;
        }
        let PhysicalKey::Code(code) = event.physical_key else { return };
        match code {
            winit::keyboard::KeyCode::Escape => self.stable_main_escape_key(),
            winit::keyboard::KeyCode::Enter => self.stable_main_enter_key(),
            _ => {}
        }
    }

    /// Esc on the stable main menu: back to the first row from the Solo row, nothing on the first row
    /// (Exit quits there).
    pub(super) fn stable_main_escape_key(&mut self) {
        if self.stable_main_on() {
            self.stable_main.press_escape(Instant::now());
        }
    }

    /// Enter on the stable main menu, once the bars are out: Play on the first row, Solo on the second.
    pub(super) fn stable_main_enter_key(&mut self) {
        if !self.stable_main_on() {
            return;
        }
        let now = Instant::now();
        if self.stable_main.layout(now).open < 0.98 {
            return;
        }
        match self.stable_main.row() {
            crate::stable_main::MenuRow::Main => {
                self.stable_main.open_play_row(now);
            }
            crate::stable_main::MenuRow::Play => {
                self.stable_main.back_to_main_row(now);
                self.enter_select();
            }
        }
    }

    /// A key on lazer's main menu. Repeats are not sent (nothing in the menu uses them; the hold of Esc is timed by the screen).
    pub(super) fn main_key(&mut self, event: &winit::event::KeyEvent) {
        if event.repeat || !self.main_idle() {
            return;
        }
        let PhysicalKey::Code(code) = event.physical_key else { return };
        if let (Some(k), Some(m)) = (lazer_menu::ui_key(code), self.lazer_menu.as_mut()) {
            m.key(k, event.state == ElementState::Pressed);
        }
    }

    /// A `--menu-script` word on lazer's main menu: a key (a letter, `enter`, `esc`), `hold` (Esc held for 600 ms), `solo` (straight to
    /// the song select).
    pub(super) fn main_script_word(&mut self, word: &str) {
        match word.to_ascii_lowercase().as_str() {
            "solo" => {
                if let Some(m) = self.lazer_menu.as_mut() {
                    m.suspend();
                }
                self.enter_select();
            }
            // test only: the music jumps to 1 s before its end (the menu then plays the next track)
            "end" => {
                if let Some(e) = self.preview.engine.as_ref()
                    && self.preview.segment_done
                {
                    e.seek((self.preview.segment_ms - 1000.0).max(0.0));
                }
            }
            "hold" => {
                if let Some(m) = self.lazer_menu.as_mut() {
                    m.key(osu_ui::Key::ESCAPE, true);
                    self.script_release = Some((Instant::now() + Duration::from_millis(600), osu_ui::Key::ESCAPE));
                }
            }
            w => {
                if let (Some(k), Some(m)) = (lazer_menu::script_ui_key(w), self.lazer_menu.as_mut()) {
                    m.key(k, true);
                    m.key(k, false);
                }
            }
        }
    }

    /// One IME event: to lazer's focused text box (through the song select host), else to the stable search box.
    /// On results only the collection editor takes text.
    pub(super) fn ime_event(&mut self, ime: &winit::event::Ime) {
        let event = crate::game::ime_event_of(ime);
        if self.screens.screen() == Shown::Results {
            if let Some(r) = &mut self.flow.results { r.ime(&event); }
            return;
        }
        if self.lazer_on() && !self.list.menu.overlay_open() {
            if let Some(l) = self.lazer.as_mut() {
                l.host.ime(&event);
            }
            return;
        }
        if self.list.menu.overlay_open() {
            return;
        }
        // the stable search box only exists on the song select (its last drawn caret rect must not leak IME
        // onto the loader/results/main screens)
        if self.screens.screen() != Shown::SongSelect {
            return;
        }
        match &event {
            osu_ui::ImeEvent::Preedit { text, cursor } => self.dispatch(osu_menu::Event::ImePreedit { text: text.clone(), cursor: *cursor }),
            osu_ui::ImeEvent::Commit(text) => self.dispatch(osu_menu::Event::ImeCommit(text.clone())),
            osu_ui::ImeEvent::Disabled => self.dispatch(osu_menu::Event::ImeDisabled),
            osu_ui::ImeEvent::Enabled => {}
        }
    }

    /// The focused text box's IME candidate-window rectangle (view-local pixels), if any: lazer's (through the host),
    /// else the stable search box's.
    pub(crate) fn ime_rect(&self) -> Option<(osu_ui::Vec2, osu_ui::Vec2)> {
        if self.screens.screen() == Shown::Results {
            return self.flow.results.as_ref()?.ime_rect();
        }
        if self.lazer_on() && !self.list.menu.overlay_open() {
            return self.lazer.as_ref().and_then(|l| l.host.ime_rect());
        }
        if self.screens.screen() != Shown::SongSelect {
            return None;
        }
        let (pos, size) = self.list.menu.ime_rect()?;
        Some((osu_ui::v2(pos[0], pos[1]), osu_ui::v2(size[0], size[1])))
    }

    /// A key press for the stable menu: its keys go as keys, anything typed goes to the search box.
    pub(super) fn stable_key(&mut self, event: &winit::event::KeyEvent) {
        let code = match event.physical_key {
            PhysicalKey::Code(c) => Some(c),
            _ => None,
        };
        let hotkey = code.filter(|_| self.list.menu.overlay_open()).and_then(|c| crate::keys::active().mod_of(c));
        if let Some(m) = hotkey {
            // stable's mod select hotkeys (the user's own bindings): the same toggles as the icons.
            if !event.repeat {
                let mut o = *self.list.menu.options();
                if crate::play_keys::toggle_mod(&mut o, m) {
                    self.list.menu.set_options(o);
                }
                // shortcut: a mod this client cannot play with does nothing (its icon is dimmed in the panel).
            }
        } else if let Some(k) = code.and_then(map_key) {
            self.dispatch(Event::Key(k));
        } else if let Some(t) = event.text.as_ref() {
            self.dispatch(Event::Text(t.to_string()));
        }
    }

    /// A key on lazer's screen: navigation, Enter, Esc, F1 to F3 and Shift go to the screen; F4 to F12 are the practice keys (the stable
    /// menu's: speed, Hard Rock, Hidden, AR/CS/OD/HP); anything typed goes to the search box.
    pub(super) fn lazer_key(&mut self, event: &winit::event::KeyEvent) {
        let pressed = event.state == ElementState::Pressed;
        let code = match event.physical_key {
            PhysicalKey::Code(c) => Some(c),
            _ => None,
        };
        // the open mod select: Tab, Backspace and the letters are its keys (the typed text follows below)
        if let Some(l) = self.lazer.as_mut()
            && l.host.mods_open()
            && let Some(hk) = code.and_then(lazer_select::mods_host_key)
        {
            if hk == HostKey::Ctrl {
                // the modifier of the text boxes (word jumps, Ctrl+A/C/V/X): pressed and released, a held key repeats nothing
                if !event.repeat {
                    l.host.key(hk, pressed);
                }
            } else if pressed && (!event.repeat || matches!(hk, HostKey::Backspace | HostKey::Delete)) {
                l.host.key(hk, true);
            }
        }
        // the open Options popover: the number row presses its items (`Popover.OnPressed`)
        if let Some(l) = self.lazer.as_mut()
            && l.host.options_open()
            && let Some(hk) = code.and_then(lazer_select::popover_host_key)
        {
            if !event.repeat {
                l.host.key(hk, pressed);
            }
            return;
        }
        if let Some(hk) = code.and_then(lazer_select::host_key) {
            // a held F key or Esc acts once; the navigation keys repeat (the framework repeats key bindings)
            let once = matches!(hk, HostKey::F(_) | HostKey::Escape | HostKey::Shift | HostKey::Enter);
            if pressed && event.repeat && once {
                return;
            }
            if let Some(l) = self.lazer.as_mut() {
                l.host.key(hk, pressed);
            }
            return;
        }
        if !pressed {
            return;
        }
        if let Some(k) = code.and_then(map_key) {
            match k {
                Key::Backspace => {
                    if let Some(l) = self.lazer.as_mut() {
                        l.host.backspace();
                    }
                }
                Key::F(n) if n != 10 => self.dispatch(Event::Key(k)),
                _ => {}
            }
            return;
        }
        if let Some(t) = event.text.as_ref() {
            let t: String = t.chars().filter(|c| !c.is_control()).collect();
            if !t.is_empty()
                && let Some(l) = self.lazer.as_mut()
            {
                l.host.type_text(&t);
            }
        }
    }

    /// A key on the loader or the results screen (repeats are not sent).
    pub(super) fn flow_key(&mut self, event: &winit::event::KeyEvent) {
        if self.screens.screen() == Shown::Results && self.flow.results.as_mut().is_some_and(|r| r.editor_input(event)) {
            return;
        }
        if event.repeat {
            return;
        }
        let PhysicalKey::Code(code) = event.physical_key else { return };
        // The stable loading screen: Esc leaves it (Back, as lazer's loader does).
        if self.stable_loader.is_some() {
            if code == winit::keyboard::KeyCode::Escape && event.state == ElementState::Pressed {
                self.loader_action(crate::lazer_flow::LoaderAction::Back);
            }
            return;
        }
        // lazer: `ResultsScreen` adds a `HotkeyRetryOverlay` for a play's results: `BeginConfirm` on the QuickRetry key, `AbortConfirm` on its release
        if code == crate::keys::active().quick_retry && self.screens.screen() == Shown::Results && self.flow.results.as_ref().is_some_and(|r| r.has_hotkey_retry()) {
            let now = self.start.elapsed().as_secs_f64() * 1000.0;
            if event.state == ElementState::Pressed {
                self.retry_hold.press(now, crate::settings::hold_delay());
            } else {
                self.retry_hold.release_with(now, crate::settings::hold_delay());
            }
        }
        let Some(k) = crate::lazer_flow::key_of(code) else { return };
        let down = event.state == ElementState::Pressed;
        if let Some(run) = self.flow.loader.as_mut() {
            run.key(k, down);
        }
        if let Some(run) = self.flow.results.as_mut() {
            run.key(k, down);
        }
    }

    /// A `--menu-script` word on the loader or the results screen: a key (`esc`, `enter`, a letter).
    pub(super) fn flow_script_word(&mut self, word: &str) {
        if self.stable_loader.is_some() && word == "esc" {
            self.loader_action(crate::lazer_flow::LoaderAction::Back);
            return;
        }
        if let Some(k) = lazer_menu::script_ui_key(word) {
            if let Some(run) = self.flow.loader.as_mut() {
                run.key(k, true);
                run.key(k, false);
            }
            if let Some(run) = self.flow.results.as_mut() {
                run.key(k, true);
                run.key(k, false);
            }
        }
    }

    /// A move of the screen flow that needs no building. A refusal is a bug of the caller: it is logged, the screen stays.
    pub(super) fn moved(r: Result<(), Refused>) {
        if let Err(e) = r {
            crate::diag_warn!("osu-app: the screen flow refused {} on {:?}", e.call, e.screen);
        }
    }

    /// What the flow asked for goes to the window's owner (`exit`); a refusal is logged.
    pub(super) fn ask(&mut self, built: Result<Build, Refused>) {
        match built {
            Ok(Build::Nothing) => {}
            Ok(b) => self.exit = Some(b),
            Err(e) => crate::diag_warn!("osu-app: the screen flow refused {} on {:?}", e.call, e.screen),
        }
    }

}
