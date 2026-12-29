//! Taking and giving back the window: loading, uploads, teardown.
use super::*;

/// The slider meshes of a play, tessellated ahead: the ones of lazer's playfield when the play draws it (the same choice as
/// `attach_lazer_field`), else the legacy painter's. Lazer's sliders are numbered from the map's own id base, so a map built again
/// (another difficulty) never finds the meshes of the one before under its ids.
pub(super) fn start_prewarm(pf: &Playfield, args: &Args) -> crate::prewarm::Prewarm {
    // the skin is not loaded yet: a skin that is no built-in one is a file skin, as the attach has it from `legacy`
    if crate::lazer_field::choose(crate::settings::presentation(), crate::legacy::builtin_hud(args.skin.as_deref()).is_none(), args.skin.as_deref()) {
        crate::prewarm::Prewarm::start_lazer(osu_lazer::playfield::slider_mesh_jobs(&pf.map.objects, pf.slider_id_base()))
    } else {
        crate::prewarm::Prewarm::start(pf.slider_jobs())
    }
}

/// The mods the HUD lists: Auto first, then the play's own.
pub(super) fn hud_mod_list(auto: bool, mods: &Mods, extras: &crate::mod_extras::ModExtras) -> crate::legacy::overlay::ModList {
    let mut list = crate::legacy::overlay::ModList::default();
    if auto {
        list.push("AT");
    }
    for c in extras.play_codes(mods) {
        list.push(c);
    }
    list
}

/// Whether the loader's beatmap toggles now (`skins`, `colours`, effective `hitsounds`) differ from the triple a
/// prepared play was made with: any one moved means the window owner makes the play again at `Start`.
pub(super) fn beatmap_toggles_differ(built: (bool, bool, bool), now: (bool, bool, bool)) -> bool {
    built != now
}

pub(super) fn stop_overlay_loops(
    audio: &AudioEngine,
    menus: Option<&mut crate::lazer_play::PlayMenus>,
) {
    if let Some(menus) = menus {
        menus.stop_sounds(audio);
    }
}

impl App {
    /// Uploads the map's picture once its decode thread is done. The picture is always decoded (the intro shows it even
    /// at 100 % dim), off the frame path.
    pub(super) fn upload_background(&mut self, host: &mut Renderer) {
        let Some(rx) = self.backdrop.decoding.as_ref() else { return };
        let px = match rx.try_recv() {
            Ok(px) => px,
            Err(std::sync::mpsc::TryRecvError::Empty) => return,
            Err(_) => None,
        };
        self.backdrop.decoding = None;
        if let Some(px) = px {
            if crate::lazer_select::wanted() {
                self.pf.background = crate::lazer_select::PlayBackground::upload(host, &px, [1280, 720], 0.0);
            }
            self.backdrop.image = self.backdrop.slot.filter(|s| host.update_image(s.id, &px, 1280, 720));
            crate::hub::set_background(self.backdrop.image);
        }
    }

    pub(crate) fn retain_loader(&mut self, loader: Option<(crate::lazer_flow::LoaderRun, f64)>, retries: u32) {
        self.stats.d.restarts = retries;
        if let Some((run, at)) = &loader {
            self.pf.break_dim = run.player_dim(*at);
        }
        self.entry.outgoing = loader;
    }

    pub(crate) fn take_outgoing_player(&mut self) -> crate::frame::OutgoingPlayer {
        let since = Instant::now();
        let cinema = self.pf.cinema;
        let background_level = self.background_level_at(since);
        let background_blur = if cinema { 0.0 } else { self.pf.background.as_ref().map_or(0.0, |bg| bg.current_blur()) };
        let menus = if self.exits_with_overlay() {
            stop_overlay_loops(&self.audio, self.overlays.menus.as_mut());
            self.overlays.menus.take()
        } else {
            None
        };
        crate::frame::OutgoingPlayer {
            field: self.lazer_field.take(), hud: self.lazer_hud.take(), menus, since, background_level, background_blur, cinema, fast: crate::settings::fast_mode(),
        }
    }

    /// Whether the loader's beatmap toggles (`BeatmapSkins`, `BeatmapColours`, `BeatmapHitsounds`) differ from the
    /// ones this prepared play was made with.
    // lazer: Player.load binds OsuSetting.BeatmapSkins / BeatmapColours / BeatmapHitsounds to the
    // `BeatmapSkinProvidingContainer` (`config.BindWith`), so a toggle on the loader reaches the play live; ours is
    // made once at `Prepare`, so the window owner makes it again at `Start` when this says they moved.
    pub(crate) fn loader_toggles_changed(&self) -> bool {
        let own = crate::settings::current();
        let hitsounds = AudioSettings::load().with_overrides(own.positional, own.beatmap_hitsounds, own.first_combo_break).beatmap_hitsounds;
        beatmap_toggles_differ((self.built.skins, self.built.colours, self.built.hitsounds), (crate::settings::beatmap_skins(), crate::settings::beatmap_colours(), hitsounds))
    }

    /// A prepared play that never started (the loader was left by Back): its sounds and input thread go back to the kit.
    pub(crate) fn abandon(&mut self, kit: &mut Kit) {
        kit.background_stale = self.pf.background.take();
        if let Some(p) = self.sound.player.as_mut() {
            p.stop_all(&self.audio);
        }
        stop_overlay_loops(&self.audio, self.overlays.menus.as_mut());
        // A loader-prepared play that never installed its music never touched the engine's music: what is
        // playing is the menu preview, which Back hands straight back to song select (lazer: `ContentOut`
        // only reopens the loader's filters). An installed play pauses as before.
        if self.music.pending.is_none() {
            self.audio.pause();
        }
        self.release(kit);
    }

    /// [`App::abandon`] for a play replaced by one prepared after it (the loader's toggles changed): the map samples
    /// stay loaded, because the replacement's were loaded after them and `end_play` unloads everything past the skin's. The map's picture
    /// goes on to the replacement.
    pub(crate) fn abandon_keeping_samples(&mut self, kit: &mut Kit, replacement: &mut App) {
        (replacement.pf.background, replacement.backdrop.decoding) = (self.pf.background.take(), self.backdrop.decoding.take());
        if let Some(p) = self.sound.player.as_mut() {
            p.stop_all(&self.audio);
        }
        stop_overlay_loops(&self.audio, self.overlays.menus.as_mut());
        self.sound.player = None;
        if let Some(r) = self.feed.raw.take() {
            r.set_window(0);
            kit.raw = Some(r);
        }
    }

    /// Puts the loader-decoded music into the engine with everything `new_play` deferred for it: the exclusive
    /// switch, a fresh engine's state, the play's rate and pitch mode, and the first seek. The preview track
    /// was already stopped by the menu (`PlayerLoader.OnSuspending` stops it before its filters come off).
    // lazer: PlayerLoader.cs OnSuspending (Track.Stop, filters removed) as the prepared Player takes over.
    pub(super) fn install_pending_music(&mut self, pending: PendingMusic) -> Result<(), String> {
        if pending.switch_exclusive {
            let t = Instant::now();
            match self.audio.set_exclusive(true) {
                Ok(_) => crate::say!("audio: exclusive for the play ({:.0} ms to switch)", t.elapsed().as_secs_f64() * 1000.0),
                Err(e) => crate::session::post_notice(crate::session::exclusive_refused_notice(&e.to_string())),
            }
        }
        crate::session::reset_engine(&self.audio, &self.sound.settings);
        self.audio.reset_hit_latency();
        self.audio.install_music(pending.music).map_err(|e| format!("the map's audio cannot be played: {e}"))?;
        self.audio.set_rate(pending.rate);
        self.music.pitch_kept = match self.audio.set_speed_mode(pending.mode) {
            Ok(()) => pending.mode == SpeedMode::PreservePitch,
            Err(e) => {
                crate::diag_warn!("osu-app: the music pitch mode {:?} was not set: {e}", pending.mode);
                self.audio.speed_mode() == SpeedMode::PreservePitch
            }
        };
        let delta = offsets::tempo_offset_ms(pending.rate, self.music.pitch_kept) - offsets::tempo_offset_ms(pending.rate, pending.mode == SpeedMode::PreservePitch);
        self.timing.offsets.fixed_ms += delta;
        // lazer: GameplayClockContainer.cs Reset and FramedBeatmapClock.cs Seek subtract the
        // current offset. A loader edit can put the start before the decoded stream window.
        let start = self.timing.offsets.audio_time(pending.map_first, pending.rate);
        self.audio.try_seek_with_playback(start, Some(false)).map_err(|e| format!("the map's audio could not seek to its start: {e}"))?;
        self.music.gate.after_seek(&*self.audio, start, false);
        self.clock = self.audio.clock();
        Ok(())
    }

    /// Takes over the window and its renderer and starts the play. The pictures in `kit` are used if they are there
    /// and uploaded (into `kit`) if not. Fails when the skin cannot be drawn. (Tests attach
    /// without a window.)
    pub(crate) fn attach(&mut self, window: impl Into<Option<Arc<Window>>>, mut host: Renderer, kit: &mut Kit) -> Result<(), String> {
        let (window, assets_started) = (window.into(), Instant::now());
        self.install_sounds(kit, true);
        self.assets = kit.assets.take().unwrap_or_default();
        let attach_res: Result<(), String> = (|| {
            let r = &mut host;
            // Under lazer's screens the stable pause, fail and results art is never drawn (see `lazer_menus` in the frame):
            // its pictures (a 64 MB image page and the skin's art) are not loaded then.
            self.ui = kit.ui.take().or_else(|| (!self.lazer_results()).then(|| crate::play_ui::load_for_play(r, crate::settings::presentation() == crate::settings::Presentation::Stable)));
            // Entering gameplay: a fully loaded set (the menu's, taken above) leaves the GPU for the play's
            // length — just the pause art comes straight back; the results art pumps back before results open.
            if let Some(ui) = self.ui.as_mut()
                && ui.results_loaded
            {
                ui.free_pictures(r);
                ui.restore_pause_pictures(r);
            }
            // Entering gameplay: the menu's decoded skin-art pixels are uploaded (or unused under lazer) and
            // go now; a later screen re-decodes lazily. (`LazerHud::begin_play` does the same on its path.)
            crate::ui_assets::clear_skin_art_cache();
            self.decode_background();
            // Only the stable play or results painter needs an atlas sprite.
            if self.backdrop.decoding.is_some() && !self.lazer_results() {
                if kit.play_bg.is_none() {
                    kit.play_bg = r.reserve_image(1280, 720).map(|id| osu_menu::Img { id, size: [1280.0, 720.0] });
                }
                self.backdrop.slot = kit.play_bg;
            }
            self.begin_background(r);
            // A map with its own skin gets its own chain (the map's pictures before the user's, `BeatmapSkinProvidingContainer`): the pictures
            // are loaded for that map and dropped with the next play. Only the parts the legacy painter draws in this play are uploaded.
            let scope = crate::legacy::LoadScope::for_play(crate::settings::presentation(), self.args.skin.as_deref(), true);
            let skin_want = crate::legacy::skin_key(self.args.skin.as_deref(), self.map_info.skin.as_deref());
            kit.finish_skin_ahead(r, skin_want.as_deref(), scope);
            if !crate::legacy::skin_reusable(kit.skin_for.as_deref(), skin_want.as_deref(), kit.skin.as_ref().and_then(Option::as_ref), scope) {
                kit.discard_skin();
            }
            kit.free_stale_skins(r);
            if kit.skin.is_none() {
                kit.skin_for = skin_want;
                // One opened skin for this play: the legacy load below, lazer's HUD and playfield and a
                // widen all read it, each dropping its decodes after uploading (and a retry reuses the kept copy).
                let skin_started = Instant::now();
                let opened = match kit.skin_opened_for(self.args.skin.as_deref(), self.map_info.skin.as_deref()) {
                    Ok(opened) => opened,
                    Err(e) => {
                        crate::diag_warn!("osu-app: {e}");
                        self.skin_failed = true;
                        return Err(e);
                    }
                };
                match opened {
                    Some(opened) => match crate::legacy::load_opened(r, &opened, scope) {
                        Ok(crate::legacy::Selection::Legacy(mut l)) => {
                            l.load_ms = skin_started.elapsed().as_secs_f64() * 1000.0;
                            crate::say!("skin: {} ({} pictures uploaded, loaded in {:.0} ms)", l.name, l.uploaded, l.load_ms);
                            crate::diag::info("skin_load", format!("{} loaded in {:.0} ms", l.name, l.load_ms));
                            self.stats.d.skin_load_ms = Some(l.load_ms);
                            kit.skin = Some(Some(*l));
                        }
                        Ok(crate::legacy::Selection::Argon) => {
                            crate::say!("skin: Argon");
                            self.stats.d.skin_load_ms = Some(0.0);
                            kit.skin = Some(None);
                        }
                        Err(e) => {
                            crate::diag_warn!("osu-app: {e}");
                            self.skin_failed = true;
                            kit.skin_opened = None;
                            return Err(e);
                        }
                    },
                    None => {
                        crate::say!("skin: Argon");
                        self.stats.d.skin_load_ms = Some(0.0);
                        kit.skin = Some(None);
                    }
                }
            }
            self.legacy = kit.skin.as_mut().and_then(Option::take);
            // The opened skin of this play: lazer's HUD and playfield read it below, and a widen reloads from it. A cached
            // skin whose files are no longer a skin (lazer switched to a built-in one) plays as Argon, as a fresh load would.
            let opened_for_play = if self.legacy.is_some() {
                match kit.skin_opened_for(self.args.skin.as_deref(), self.map_info.skin.as_deref()) {
                    Ok(Some(opened)) => Some(opened),
                    Ok(None) => {
                        if let Some(l) = self.legacy.take() { l.free(r); }
                        crate::say!("skin: Argon");
                        None
                    }
                    Err(e) => {
                        crate::diag_warn!("osu-app: {e}");
                        None
                    }
                }
            } else {
                None
            };
            self.stats.d.skin_name = Some(self.legacy.as_ref().map_or_else(|| "argon".to_string(), |l| l.name.clone()));
            // The skin is cached across plays: the player's settings, not the skin file's or an earlier play's, rule these.
            self.configure_cursor(&crate::settings::current());
            let argon_started = Instant::now();
            if self.built.warmed_for.take().is_some_and(|w| w == (crate::settings::current(), r.size())) {
                (self.lazer_hud, self.lazer_field) = (kit.lazer_hud.take(), kit.lazer_field.take());
            } else {
                self.watch.ahead = None;
                self.attach_pieces(kit, r, opened_for_play.as_ref());
            }
            crate::legacy::widen(r, &mut self.legacy, crate::legacy::LoadScope { field: self.lazer_field.is_none(), hud: self.lazer_hud.is_none() }, opened_for_play.as_ref());
            // The play's three readers are done: let the decoded pictures go before the rest of the
            // attach uploads (the legacy, HUD and playfield caches keep what they uploaded, so a plain
            // retry opens nothing again).
            drop(opened_for_play);
            kit.skin_opened = None;
            crate::legacy::release_other_skins(self.args.skin.as_deref());
            if let Some(mut text) = kit.text_upload.take() && !self.assets.text_loaded() {
                loop {
                    match text.step(r) {
                        Some(true) => {}
                        Some(false) => {
                            self.assets.set_text(Some(text));
                            break;
                        }
                        None => {
                            self.assets.set_text(None);
                            break;
                        }
                    }
                }
            }
            self.assets.ensure(
                r,
                self.legacy.is_none() && self.lazer_field.is_none(),
                self.legacy.is_none() && self.lazer_hud.is_none(),
                self.args.extras.blinds,
            );
            self.attach_legacy_mods();
            let assets_ms = argon_started.elapsed().as_secs_f64() * 1000.0;
            crate::say!("startup: play attach: pictures of the play {assets_ms:.1} ms, whole attach {:.1} ms", assets_started.elapsed().as_secs_f64() * 1000.0);
            crate::diag::load_stage("attach_ms", assets_started.elapsed().as_secs_f64() * 1000.0);
            // The play's own colour behind everything (100 % dim: black), so the frame needs no full-screen quad.
            r.set_clear_color(BLACK);
            let settle_started = Instant::now();
            r.settle();
            osu_lazer::lang::rest_font_pages();
            crate::say!("startup: play attach: settled the renderer in {:.1} ms", settle_started.elapsed().as_secs_f64() * 1000.0);
            Ok(())
        })();
        if let Err(e) = attach_res {
            // The owner takes the window and renderer back with `detach` and shows the menu again.
            self.renderer = Some(host);
            self.window = window;
            return Err(e);
        }
        if let Some(l) = &self.legacy {
            self.pf.recolour(l);
        }
        if self.hides_cursor() && let Some(window) = &window {
            // The system cursor is replaced by the game's own.
            window.set_cursor_visible(false);
        }
        if let (Some(raw), Some(id)) = (self.feed.raw.as_ref(), window.as_ref().and_then(|w| rawinput::window_id(w))) {
            raw.set_window(id);
        }
        self.renderer = Some(host);
        self.window = window;
        self.init_consistency();
        self.poll_prewarm();
        self.entry.practice.attach(self.lazer_results(), crate::settings::fast_mode());
        // The loader is gone (the menu stopped the preview track as it suspended): the play's own music,
        // decoded beside it, takes the engine now.
        if let Some(pending) = self.music.pending.take()
            && let Err(e) = self.install_pending_music(pending)
        {
            // The window and renderer are already in `self`: the owner takes them back with `detach`, as for
            // a skin that cannot be drawn above.
            return Err(e);
        }
        if !self.entry.practice.holding && !self.music.gate.waiting() {
            self.audio.play();
        }
        let now = Instant::now();
        self.start = now;
        self.pace.last_frame = now;
        self.pace.next_frame = now;
        self.stats.d.begin();
        Ok(())
    }

    /// lazer's HUD and playfield for this play, with nothing built yet.
    pub(super) fn attach_pieces(&mut self, kit: &mut Kit, r: &mut Renderer, opened: Option<&crate::legacy::OpenedSkin>) {
        r.prewarm_new_ui_images(|r| {
            self.attach_lazer_hud(kit, r, opened);
            self.attach_lazer_field(kit, r, opened);
            self.bind_replay_source();
        });
    }

    /// Presentation=Lazer: this play draws lazer's HUD (the layout of the Argon or Triangles skin, or `LegacySkin`'s for a file skin).
    /// Its fonts and textures are loaded on the first such play of the run and kept in `kit`; each play builds only its node tree.
    pub(super) fn attach_lazer_hud(&mut self, kit: &mut Kit, r: &mut osu_render::Renderer, opened: Option<&crate::legacy::OpenedSkin>) {
        self.lazer_hud = None;
        let Some(skin) = crate::lazer_hud::choose(crate::settings::presentation(), self.legacy.is_some(), self.args.skin.as_deref()) else { return };
        kit.load_lazer_hud();
        let Some(mut hud) = kit.lazer_hud.take() else { return };
        if skin == osu_lazer::hud::HudSkin::Legacy {
            let name = self.legacy.as_ref().map_or("", |l| l.name.as_str());
            if let Err(e) = hud.load_file_skin(opened, name) {
                crate::diag_warn!("osu-app: lazer's HUD for the skin {name} is not available ({e}); the legacy HUD is drawn");
                kit.lazer_hud = Some(hud);
                return;
            }
        } else {
            // the cached HUD still holds the last file skin's pictures; this play does not use them
            hud.clear_file_skin();
        }
        hud.begin_play(skin);
        if self.watch.replay.is_none() && !self.args.auto {
            hud.compare_local_scores(&self.map_info.md5);
        }
        hud.set_map_bytes(Arc::clone(&self.map_info.osu_bytes));
        // osu-rs practice tool: the watched replay's timeline marks are handed over below, once
        // the holder's one analysis lands (never analysed here, never per frame).
        r.prewarm_ui_images(hud.prewarm_images());
        kit.hud_uploaded = hud.prewarm_images().len();
        self.lazer_hud = Some(hud);
    }

    /// The light and visibility mods for a play that lazer's playfield does not draw (a file skin, Presentation Stable, or lazer's
    /// playfield not available): the Flashlight goes over the legacy painter, and Traceable hides the circle pieces the painter draws.
    pub(super) fn attach_legacy_mods(&mut self) {
        self.pf.flashlight = None;
        self.pf.traceable = false;
        self.pf.cinema = self.args.extras.cinema;
        if self.lazer_field.is_some() {
            return;
        }
        if let Some(settings) = self.args.extras.flashlight {
            self.pf.flashlight = Some(crate::legacy_flashlight::LegacyFlashlight::new(settings));
        }
        self.pf.traceable = self.args.extras.traceable;
    }

    /// Presentation=Lazer with the Argon or Triangles skin: this play draws lazer's playfield. Its fonts and textures are loaded on
    /// the first such play of the run and kept in `kit`; each play builds only its playfield.
    pub(super) fn attach_lazer_field(&mut self, kit: &mut Kit, r: &mut osu_render::Renderer, opened: Option<&crate::legacy::OpenedSkin>) {
        self.lazer_field = None;
        if !crate::lazer_field::choose(crate::settings::presentation(), self.legacy.is_some(), self.args.skin.as_deref()) {
            return;
        }
        kit.load_lazer_field();
        let Some(mut field) = kit.lazer_field.take() else { return };
        if let Some(l) = &self.legacy
            && let Err(e) = field.load_file_skin(opened, &l.name)
        {
            crate::diag_warn!("osu-app: lazer's playfield for the skin {} is not available ({e}); the legacy painter draws", l.name);
            kit.lazer_field = Some(field);
            return;
        }
        if self.legacy.is_none() {
            field.clear_file_skin();
        }
        let kind =crate::lazer_field::skin_kind(self.args.skin.as_deref(), self.legacy.is_some());
        field.set_skin(kind);
        field.set_classic_combo_colours(self.map_info.skin.as_deref().and_then(|m| m.classic_combo_colours()));
        field.set_sample_lengths(self.sound.player.as_ref().map(|s| Arc::new(s.sample_lengths(&self.audio, &self.pf.map))));
        field.set_mods(self.pf.map.mods.hidden, self.args.extras);
        r.prewarm_ui_images(field.prewarm_images());
        kit.field_uploaded = field.prewarm_images().len();
        self.lazer_field = Some(field);
    }

    /// Gives the window and renderer back (the play has ended) and puts what was uploaded into `kit`.
    pub(crate) fn detach(&mut self, kit: &mut Kit, outgoing: Option<&crate::frame::OutgoingPlayer>) -> Option<(Arc<Window>, Renderer)> {
        // first, so that no way out of a play (a failed attach too) leaves the fonts resting
        osu_render::restore_font_pages();
        self.audio.close_music_file(); // the song goes on in the menu, where its folder may be deleted
        kit.assets = Some(std::mem::take(&mut self.assets));
        if let Some(mut h) = self.lazer_hud.take() {
            h.end_play();
            kit.lazer_hud = Some(h);
        }
        if let Some(mut f) = self.lazer_field.take() {
            f.end_play();
            kit.lazer_field = Some(f);
        }
        kit.ui = self.ui.take();
        if !self.skin_failed {
            // Tagged with the setting it was loaded for: `attach` drops it if the setting changed meanwhile.
            kit.skin = Some(self.legacy.take());
        }
        // The music and the loops stop, the pause menu's too; the engine goes on for the menu (nothing is closed).
        if let Some(p) = self.sound.player.as_mut() {
            p.stop_all(&self.audio);
        }
        stop_overlay_loops(&self.audio, self.overlays.menus.as_mut());
        self.audio.pause();
        let (w, mut host) = (self.window.take()?, self.renderer.take()?);
        if let Some(background) = self.pf.background.take() {
            background.release(&mut host);
        }
        // A suspended field still draws cached slider bodies until the fade completes.
        // MenuApp::take_finished_player releases those meshes with the outgoing field.
        if outgoing.is_none() {
            host.clear_slider_meshes();
        }
        host.set_clear_color(crate::game::MENU_BACKGROUND);
        w.set_cursor_visible(true);
        // The play's decodes and uploads above are freed; return their heap pages before the menu draws again.
        trim_heap();
        Some((w, host))
    }

    /// After the play's report: its map's hit sounds are unloaded from the engine (the skin's stay) and the raw input
    /// thread goes back to `kit`, pointed at no window.
    pub(crate) fn release(&mut self, kit: &mut Kit) {
        self.sound.player = None;
        kit.samples.end_play(&self.audio);
        if let Some(r) = self.feed.raw.take() {
            r.set_window(0);
            kit.raw = Some(r);
        }
    }

    /// Adds the slider meshes the workers have finished (see [`crate::prewarm`]); sizes the renderer's mesh budget for
    /// the map first.
    pub(super) fn poll_prewarm(&mut self) {
        let (Some(pw), Some(r)) = (self.prewarm.as_mut(), self.renderer.as_mut()) else { return };
        if pw.poll_host(r) {
            self.prewarm = None;
        }
    }

    /// The map's picture (uploaded at the start of the play), for the background dim.
    pub(crate) fn background(&self) -> Option<osu_menu::Img> {
        self.backdrop.image
    }
}
