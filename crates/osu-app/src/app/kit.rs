//! What the plays of one run share ([`Kit`]): the audio engine, skin and lazer parts kept between plays.
use super::*;

/// What the plays of one run share, so a play does not upload its pictures again: the pictures of the game and the
/// menus, the skin, and the slot the map's background is drawn from. Lives as long as the window and its renderer.
#[derive(Default)]
pub struct Kit {
    pub(crate) assets: Option<Assets>,
    pub(crate) ui: Option<UiAssets>,
    /// The skin once chosen: `Some(None)` is the Argon look.
    pub(crate) skin: Option<Option<crate::legacy::Legacy>>,
    /// The skin setting `skin` was loaded for.
    pub(crate) skin_for: Option<String>,
    /// The skin opened for this attach, shared by its legacy load, HUD and playfield (dropped at the end
    /// of the attach, when those readers are done; see `attach`).
    pub(crate) skin_opened: Option<crate::legacy::OpenedSkin>,
    /// Skins no longer selected; their pictures are freed at the next `attach` (a renderer is needed).
    pub(crate) skin_stale: Vec<crate::legacy::Legacy>,
    /// The skin of the play the loader holds, being read and uploaded ahead of its `attach`.
    pub(super) skin_ahead: Option<skin_ahead::SkinAhead>,
    /// Loads of it that were dropped halfway; freed like `skin_stale`.
    pub(super) loads_stale: Vec<crate::legacy::LegacyLoad>,
    /// The picture of a play that never started, freed like `skin_stale`.
    pub(super) background_stale: Option<crate::lazer_select::PlayBackground>,
    pub(crate) play_bg: Option<osu_menu::Img>,
    /// The sound engine, opened once: the menu's preview and every play use it, so a play start never opens a device.
    pub(crate) audio: Option<Rc<AudioEngine>>,
    /// Whether `audio` was opened in exclusive mode (a changed setting opens it again).
    pub(crate) audio_exclusive: bool,
    /// The skin's hit sounds that stay loaded in `audio` between plays.
    pub(crate) samples: crate::session::SampleCache,
    /// The raw input thread, kept between plays; it is pointed at no window while the menu is up.
    pub(crate) raw: Option<RawInput>,
    /// When the menu pick that starts the next play was made (for the first-frame timing line).
    pub(crate) pick_at: Option<Instant>,
    /// lazer's HUD fonts, textures and node tree, loaded on the first play that draws it.
    pub(crate) lazer_hud: Option<crate::lazer_hud::LazerHud>,
    /// Loading it failed (the files are missing): the plays keep the legacy HUD.
    pub(crate) lazer_hud_failed: bool,
    /// The thread reading lazer's HUD files while the menu is up (see [`Kit::preload_lazer_hud`]).
    pub(super) lazer_hud_parts: Option<std::thread::JoinHandle<HudPreload>>,
    /// lazer's playfield, fonts and textures loaded, and its tree.
    pub(crate) lazer_field: Option<crate::lazer_field::LazerField>,
    pub(crate) lazer_field_failed: bool,
    pub(crate) lazer_field_parts: Option<std::thread::JoinHandle<Result<crate::lazer_field::Parts, String>>>,
    pub(super) hud_uploaded: usize,
    pub(super) field_uploaded: usize,
    pub(super) text_upload: Option<crate::skin::BitmapUpload>,
}

pub(super) struct HudPreload {
    pub(super) hud: Result<crate::lazer_hud::Parts, String>,
    pub(super) text: Option<crate::skin::BitmapUpload>,
}

impl Kit {
    /// Only global assets are warmed here. The skin and settings are resolved by attach.
    pub(crate) fn prewarm_loader_atlas(&mut self, host: &mut Renderer) {
        if crate::settings::presentation() != crate::settings::Presentation::Lazer {
            return;
        }
        self.preload_lazer_hud();
        self.preload_lazer_field();
        if self.lazer_hud_parts.as_ref().is_some_and(|thread| thread.is_finished()) {
            self.load_lazer_hud();
        }
        if self.lazer_field_parts.as_ref().is_some_and(|thread| thread.is_finished()) {
            self.load_lazer_field();
        }
        let assets = self.assets.get_or_insert_with(Assets::default);
        let hud = self.lazer_hud.as_ref().map_or(&[][..], |h| h.prewarm_images());
        let field = self.lazer_field.as_ref().map_or(&[][..], |f| f.prewarm_images());
        if self.hud_uploaded >= hud.len() && self.field_uploaded >= field.len() && self.text_upload.is_none() {
            return;
        }
        {
            let r = &mut *host;
            let started = Instant::now();
            // Batch the prewarm: up to 12 pictures per loader call as before, but submitted in small contiguous
            // slices (HUD first, then field, then the text-font steps) so each call flushes the atlas once per
            // slice instead of once per picture. The existing 2 ms allowance is checked between slices.
            let mut remaining = 12;
            while remaining > 0 {
                if self.hud_uploaded < hud.len() {
                    let n = (hud.len() - self.hud_uploaded).min(remaining).min(4);
                    r.prewarm_ui_images(&hud[self.hud_uploaded..self.hud_uploaded + n]);
                    self.hud_uploaded += n;
                    remaining -= n;
                } else if self.field_uploaded < field.len() {
                    let n = (field.len() - self.field_uploaded).min(remaining).min(4);
                    r.prewarm_ui_images(&field[self.field_uploaded..self.field_uploaded + n]);
                    self.field_uploaded += n;
                    remaining -= n;
                } else if let Some(text) = self.text_upload.as_mut() {
                    remaining -= 1;
                    match text.step(r) {
                        Some(true) => {}
                        Some(false) => assets.set_text(self.text_upload.take()),
                        None => {
                            self.text_upload = None;
                            assets.set_text(None);
                        }
                    }
                } else {
                    break;
                }
                if started.elapsed() >= Duration::from_millis(2) {
                    break;
                }
            }
        }
    }
    /// [`Kit::preload_lazer_hud`] for lazer's playfield (the Torus fonts and the FontAwesome pages take about as long to read).
    pub(crate) fn preload_lazer_field(&mut self) {
        if self.lazer_field.is_some() || self.lazer_field_parts.is_some() || self.lazer_field_failed || crate::settings::presentation() != crate::settings::Presentation::Lazer {
            return;
        }
        let Some(dir) = crate::skin::asset_dir() else { return };
        self.lazer_field_parts = std::thread::Builder::new().name("lazer-field-load".into()).spawn(move || crate::lazer_field::Parts::read(&dir)).ok();
    }

    /// Reads lazer's HUD fonts and textures on a thread, so the first play that draws that HUD finds them ready (they take about
    /// 75 ms to read, which a pick to first frame under 100 ms cannot spare). Under Presentation=Stable nothing is read.
    pub(crate) fn preload_lazer_hud(&mut self) {
        if self.lazer_hud.is_some() || self.lazer_hud_parts.is_some() || self.lazer_hud_failed || crate::settings::presentation() != crate::settings::Presentation::Lazer {
            return;
        }
        let Some(dir) = crate::skin::asset_dir() else { return };
        self.lazer_hud_parts = std::thread::Builder::new().name("lazer-hud-load".into()).spawn(move || HudPreload {
            hud: crate::lazer_hud::Parts::read(&dir),
            text: crate::skin::BitmapFont::read(&dir, "Fonts.Torus.Torus-Bold", crate::skin::BitmapFont::CHARSET),
        }).ok();
    }
    pub(super) fn load_lazer_hud(&mut self) {
        if self.lazer_hud.is_some() || self.lazer_hud_failed {
            return;
        }
        let started = Instant::now();
        let ahead = self.lazer_hud_parts.is_some();
        let parts = match self.lazer_hud_parts.take() {
            Some(t) => match t.join() {
                Ok(preload) => {
                    if !self.assets.as_ref().is_some_and(Assets::text_loaded) {
                        self.text_upload = preload.text;
                    }
                    preload.hud
                }
                Err(_) => Err("the loading thread stopped".to_string()),
            },
            None => crate::skin::asset_dir().ok_or_else(|| "the folder .assets/lazer is missing".to_string()).and_then(|d| crate::lazer_hud::Parts::read(&d)),
        };
        match parts.map(crate::lazer_hud::LazerHud::from_parts) {
            Ok(h) => {
                let ms = started.elapsed().as_secs_f64() * 1000.0;
                crate::say!("startup: lazer HUD fonts and textures {ms:.1} ms ({})", if ahead { "read ahead on a thread" } else { "read now" });
                crate::diag::load_stage("lazer_hud_load_ms", ms);
                self.lazer_hud = Some(h);
            }
            Err(e) => {
                self.lazer_hud_failed = true;
                crate::diag_warn!("osu-app: lazer's HUD is not available ({e}); the legacy HUD is drawn");
            }
        }
    }

    pub(super) fn load_lazer_field(&mut self) {
        if self.lazer_field.is_some() || self.lazer_field_failed {
            return;
        }
        let started = Instant::now();
        let ahead = self.lazer_field_parts.is_some();
        let parts = match self.lazer_field_parts.take() {
            Some(t) => t.join().unwrap_or_else(|_| Err("the loading thread stopped".to_string())),
            None => crate::skin::asset_dir().ok_or_else(|| "the folder .assets/lazer is missing".to_string()).and_then(|d| crate::lazer_field::Parts::read(&d)),
        };
        match parts.map(crate::lazer_field::LazerField::from_parts) {
            Ok(f) => {
                let ms = started.elapsed().as_secs_f64() * 1000.0;
                crate::say!("startup: lazer playfield fonts and textures {ms:.1} ms ({})", if ahead { "read ahead on a thread" } else { "read now" });
                crate::diag::load_stage("lazer_field_load_ms", ms);
                self.lazer_field = Some(f);
            }
            Err(e) => {
                self.lazer_field_failed = true;
                crate::diag_warn!("osu-app: lazer's playfield is not available ({e}); the legacy painter draws");
            }
        }
    }

    /// The opened skin for `choice` and `map`: the one opened earlier in this attach when it was opened
    /// for the same setting, else a fresh open. `attach` drops it when the play's readers are done.
    pub(crate) fn skin_opened_for(&mut self, choice: Option<&str>, map: Option<&crate::legacy::beatmap::MapSkin>) -> Result<Option<crate::legacy::OpenedSkin>, String> {
        let want = crate::legacy::skin_key(choice, map);
        if self.skin_opened.as_ref().is_some_and(|o| o.skin_key == want) {
            return Ok(self.skin_opened.clone());
        }
        let opened = crate::legacy::open_skin(choice, map)?;
        self.skin_opened = opened.clone();
        Ok(opened)
    }

    /// Takes back lazer's HUD and playfield of a play that has faded out, with the skin they hold.
    pub(crate) fn reuse_player(&mut self, outgoing: crate::frame::OutgoingPlayer) {
        if let Some(mut field) = outgoing.field {
            field.end_play();
            self.lazer_field.get_or_insert(field);
        }
        if let Some(mut hud) = outgoing.hud {
            hud.end_play();
            self.lazer_hud.get_or_insert(hud);
        }
    }

    /// The selected skin changed: the cached skin goes to the to-free list.
    pub(crate) fn discard_skin(&mut self) {
        self.drop_skin_ahead();
        self.skin_opened = None;
        if let Some(Some(l)) = self.skin.take() {
            self.skin_stale.push(l);
        }
        self.skin = None;
    }

    /// Puts the sound engine of the run in place: the one open already, or a new one when there is none or the
    /// exclusive setting changed.
    pub(crate) fn engine(&mut self, args: &Args) -> Result<Rc<AudioEngine>, String> {
        if let Some(a) = &self.audio
            && self.audio_exclusive == args.exclusive
        {
            return Ok(Rc::clone(a));
        }
        // The old one (and its samples) goes first: an exclusive device cannot be opened twice.
        self.audio = None;
        self.samples = crate::session::SampleCache::default();
        let a = crate::session::open_engine(args).map_err(|e| format!("audio: {e}"))?;
        self.audio_exclusive = args.exclusive;
        self.audio = Some(Rc::clone(&a));
        Ok(a)
    }

    /// Whether the open engine must be replaced to honour `args` (the menu then lets go of its copy first).
    pub(crate) fn engine_stale(&self, args: &Args) -> bool {
        self.audio.is_some() && self.audio_exclusive != args.exclusive
    }
}

/// Prints where the sound goes: the output path, the callback period and the delay the clock allows for.
pub(super) fn print_audio_output(audio: &AudioEngine, what: &str) {
    let a = audio.stats();
    crate::say!(
        "{what}: {} on {:?}, {} Hz, {} ch, period {:.2} ms ({} frames), output delay {:.2} ms{}",
        a.output_path,
        a.device_name,
        a.sample_rate,
        a.channels,
        a.period_ms,
        a.period_frames,
        a.output_delay_ms,
        a.fallback_reason.as_ref().map_or(String::new(), |r| format!(" (fall-back: {r})"))
    );
}
