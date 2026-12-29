//! The next play's skin, read on a thread and uploaded a little per frame while the player loader shows (see [`SkinAhead`]).

use super::*;
use crate::lazer_hud::{FileSkin, LazerHud};
use crate::legacy::{LegacyLoad, LoadScope, OpenedSkin};
use osu_render::UiImage;
use osu_lazer::{hud::legacy::LegacyHudSkin, legacy::LegacyFieldSkin, song_select::background};

/// A skin on its way into the [`Kit`]. It goes in under the keys [`App::attach`] checks (`Kit::skin_for`, the HUD's and playfield's
/// `load_key`), so a play that wants another skin after all does not find it and loads its own, as without a loader.
pub(crate) struct SkinAhead {
    /// [`crate::legacy::skin_key`] and the parts it is read for.
    key: Option<String>,
    scope: LoadScope,
    thread: Option<std::thread::JoinHandle<Result<Option<SkinRead>, String>>>,
    /// The legacy part, once read, until its last picture is uploaded.
    legacy: Option<(OpenedSkin, LegacyLoad)>,
    /// The HUD's and playfield's pictures still to upload.
    ui: std::collections::VecDeque<UiImage>,
}

struct SkinRead {
    opened: OpenedSkin,
    /// `None`: the kit's skin of the play before serves this one too, and only the opened files were missing.
    legacy: Option<LegacyLoad>,
    hud: Option<FileSkin<LegacyHudSkin>>,
    field: Option<FileSkin<LegacyFieldSkin>>,
    ui: Vec<UiImage>,
}

/// Everything of the skin that needs no renderer, in the order `attach` registers it. `Ok(None)` for a built-in skin. An error is left to
/// `attach`, which meets it in its own load and reports it. With `reuse` the skin is only opened: the kit has its pictures.
fn read(choice: Option<&str>, map: Option<&crate::legacy::beatmap::MapSkin>, scope: LoadScope, reuse: bool) -> Result<Option<SkinRead>, String> {
    let Some(opened) = crate::legacy::open_skin(choice, map)? else { return Ok(None) };
    if reuse {
        return Ok(Some(SkinRead { opened, legacy: None, hud: None, field: None, ui: Vec::new() }));
    }
    let ((hud, field), ui) = osu_render::capture_ui_registrations(|| {
        let hud = (!scope.hud).then(|| LazerHud::read_file_skin(&opened).ok()).flatten();
        (hud, (!scope.field).then(|| crate::lazer_field::LazerField::read_file_skin(&opened.load_key, &opened.stack).ok()).flatten())
    });
    let legacy = LegacyLoad::read(&opened.stack, &opened.index, scope)?;
    Ok(Some(SkinRead { opened, legacy: Some(legacy), hud, field, ui }))
}

impl Kit {
    #[cfg(test)]
    pub(crate) fn skin_read(&self) -> bool {
        self.skin_ahead.as_ref().is_none_or(|a| a.thread.as_ref().is_none_or(|t| t.is_finished()))
    }

    /// Starts reading the skin of a play the loader holds. Of one the kit has from the play before, a file skin is only opened again (its
    /// readers and `attach` ask for that, see [`OpenedSkin`]), and a built-in one needs nothing.
    pub(crate) fn start_skin_ahead(&mut self, choice: Option<&str>, map: Option<&Arc<crate::legacy::beatmap::MapSkin>>) {
        self.drop_skin_ahead();
        let key = crate::legacy::skin_key(choice, map.map(|m| &**m));
        let scope = LoadScope::for_play(crate::settings::presentation(), choice, true);
        let reuse = self.skin.is_some() && crate::legacy::skin_reusable(self.skin_for.as_deref(), key.as_deref(), self.skin.as_ref().and_then(Option::as_ref), scope);
        if reuse && matches!(self.skin, Some(None)) {
            return;
        }
        let (choice, map) = (choice.map(str::to_owned), map.cloned());
        let thread = std::thread::Builder::new().name("skin-ahead".into()).spawn(move || read(choice.as_deref(), map.as_deref(), scope, reuse)).ok();
        self.skin_ahead = Some(SkinAhead { key, scope, thread, legacy: None, ui: Default::default() });
    }

    /// The play is not coming, or wants another skin: a running read is thrown away when it ends, and the pictures already on the
    /// renderer go with [`Kit::free_stale_skins`].
    pub(crate) fn drop_skin_ahead(&mut self) {
        self.loads_stale.extend(self.skin_ahead.take().and_then(|a| a.legacy).map(|(_, load)| load));
    }

    /// Frees the pictures of the skins let go since the last call.
    pub(crate) fn free_stale_skins(&mut self, r: &mut Renderer) {
        self.skin_stale.drain(..).for_each(|l| l.free(r));
        self.loads_stale.drain(..).for_each(|l| l.cancel(r));
        if let Some(background) = self.background_stale.take() { background.release(r) }
    }

    /// lazer's own HUD and playfield pictures are read and on the renderer.
    pub(super) fn uploaded(&self) -> bool {
        self.lazer_hud.as_ref().is_some_and(|h| self.hud_uploaded >= h.prewarm_images().len()) && self.lazer_field.as_ref().is_some_and(|f| self.field_uploaded >= f.prewarm_images().len())
    }

    /// The loader was left: what is loaded of the play's skin so far goes (a skin loaded whole stays for the next play, as after a
    /// play), and so do the HUD and playfield built for it.
    pub(crate) fn loader_left(&mut self, r: &mut Renderer) {
        self.drop_skin_ahead();
        self.skin_opened = None;
        self.free_stale_skins(r);
        if let Some(h) = self.lazer_hud.as_mut() { h.end_play() }
        if let Some(f) = self.lazer_field.as_mut() { f.end_play() }
    }

    /// `attach`'s call: finishes the skin when it is the one the play wants, else drops it.
    pub(crate) fn finish_skin_ahead(&mut self, r: &mut Renderer, want: Option<&str>, scope: LoadScope) {
        if self.skin_ahead.as_ref().is_some_and(|a| a.key.as_deref() == want && a.scope == scope) {
            self.step_skin_ahead(r, None);
        } else {
            self.drop_skin_ahead();
        }
    }

    /// The loader's share of one frame: takes over what the thread has read, then uploads pictures until `until` (`None`: all of it,
    /// waiting for the thread). The stable look only reads ahead: its menu pictures still hold the places the skin's get in a play.
    pub(crate) fn step_skin_ahead(&mut self, r: &mut Renderer, until: Option<Instant>) {
        if until.is_some() && crate::settings::presentation() == crate::settings::Presentation::Stable { return }
        let Some(mut ahead) = self.skin_ahead.take() else { return };
        if let Some(thread) = ahead.thread.take() {
            let parts_reading = self.lazer_hud_parts.as_ref().is_some_and(|t| !t.is_finished()) || self.lazer_field_parts.as_ref().is_some_and(|t| !t.is_finished());
            if until.is_some() && (parts_reading || !thread.is_finished()) {
                ahead.thread = Some(thread);
                self.skin_ahead = Some(ahead);
                return;
            }
            let Ok(Ok(read)) = thread.join() else { return };
            if read.as_ref().is_none_or(|read| read.legacy.is_some()) {
                // the kit's skin of the play before goes first, so that the two are never on the renderer together
                self.discard_skin();
                self.free_stale_skins(r);
            }
            let Some(read) = read else {
                (self.skin, self.skin_for) = (Some(None), ahead.key);
                return;
            };
            if let Some(skin) = read.hud {
                self.load_lazer_hud();
                if let Some(h) = self.lazer_hud.as_mut() { h.install_file_skin(&read.opened.load_key, skin) }
            }
            if let Some(skin) = read.field {
                self.load_lazer_field();
                if let Some(f) = self.lazer_field.as_mut() { f.install_file_skin(&read.opened.load_key, skin) }
            }
            match read.legacy {
                Some(legacy) => ahead.legacy = Some((read.opened, legacy)),
                None => self.skin_opened = Some(read.opened),
            }
            r.presize_ui_images(&read.ui);
            ahead.ui = read.ui.into();
        }
        let more = |until: Option<Instant>| until.is_none_or(|t| Instant::now() < t);
        while more(until) && let Some((_, load)) = ahead.legacy.as_mut() {
            let stepped = load.step(r);
            if stepped == Ok(true) {
                continue;
            }
            let (opened, load) = ahead.legacy.take().expect("just stepped");
            if stepped.is_err() {
                // `attach` meets the same error in its own load, and reports it
                return load.cancel(r);
            }
            let Ok(legacy) = load.finish(r, &opened.stack, &opened.index) else { return };
            crate::say!("skin: {} ({} pictures uploaded behind the loader)", legacy.name, legacy.uploaded);
            (self.skin, self.skin_for, self.skin_opened) = (Some(Some(legacy)), ahead.key.clone(), Some(opened));
        }
        while more(until) && let Some(picture) = ahead.ui.pop_front() {
            r.prewarm_ui_images(&[picture]);
        }
        if ahead.legacy.is_some() || !ahead.ui.is_empty() {
            self.skin_ahead = Some(ahead);
        }
    }
}

impl App {
    /// The loader has this play: its skin and picture start loading.
    pub(crate) fn start_skin_ahead(&mut self, kit: &mut Kit) {
        self.decode_background();
        kit.start_skin_ahead(self.args.skin.as_deref(), self.map_info.skin.as_ref());
    }

    /// Decodes the map's picture on a thread, unless that was started or done before. It is wanted at any dim: the lead-in and breaks can
    /// reveal it even at 100%.
    pub(crate) fn decode_background(&mut self) {
        let lazer = crate::lazer_select::wanted();
        if self.backdrop.decoding.is_some() || self.pf.background.is_some() || (self.backdrop.bytes.is_none() && !lazer) {
            return;
        }
        let bytes = self.backdrop.bytes.take();
        let (tx, rx) = std::sync::mpsc::channel();
        let spawned = std::thread::Builder::new().name("bg-decode".into()).spawn(move || {
            let _ = tx.send(crate::menu_images::play_background(bytes.as_deref(), lazer, crate::menu_images::default_play_background));
        });
        self.backdrop.decoding = spawned.is_ok().then_some(rx);
    }

    /// Whether the loader may push the play: its picture is on the renderer, so no frame of the play is without it. A map without one, or
    /// with one that cannot be read, has lazer's own; and if that is missing too the decoder's end is enough.
    pub(crate) fn loaded_behind_loader(&self) -> bool {
        self.backdrop.decoding.is_none() || !crate::lazer_select::wanted()
    }

    /// The picture on the renderer, if it is there yet, starts from the blur the loader leaves it with.
    pub(crate) fn begin_background(&mut self, r: &mut Renderer) {
        let (user, cinema) = (crate::settings::blur(), self.pf.cinema);
        let initial = self.entry.outgoing.as_ref().map_or_else(|| background::blur_target(0.0, user, cinema), |(loader, _)| loader.blur());
        if let Some(b) = self.pf.background.as_mut() { b.begin(r, initial, user, cinema) }
    }

    /// The play's own share of a loader frame, after the kit's: the decoded hit sounds go into the engine, then, once everything is
    /// loaded, the HUD and playfield are built as the first frame would build them, and wait in the kit for `attach`. Any other play that
    /// attaches builds its own, and so does this one when a setting or the window changed since.
    pub(crate) fn warm_first_frame(&mut self, kit: &mut Kit, r: &mut Renderer) {
        self.install_sounds(kit, false);
        if crate::lazer_select::wanted() {
            self.upload_background(r);
            let user = crate::settings::blur();
            if let Some(b) = self.pf.background.as_mut().filter(|b| b.reserved != Some(r.size())) {
                b.begin(r, background::blur_target(background::LOADER_BLUR, user, false), user, self.pf.cinema);
            }
        }
        let Some(start) = self.music.pending.as_ref().map(|m| self.timing.offsets.map_time(m.audio_first, m.rate)) else { return };
        let lazer = crate::settings::presentation() == crate::settings::Presentation::Lazer;
        if !lazer || self.built.warmed_for.is_some() || self.sound.ahead.is_some() || kit.skin_ahead.is_some() || kit.skin.is_none() || kit.text_upload.is_some() || !kit.uploaded() {
            return;
        }
        self.legacy = kit.skin.take().flatten();
        self.attach_pieces(kit, r, kit.skin_opened.clone().as_ref());
        let (w, h) = r.size();
        // (a piece that is not there is not waiting in the kit either: no window has the size 0)
        let built = self.lazer_hud.is_some() && self.lazer_field.is_some();
        self.built.warmed_for = Some((crate::settings::current(), if built { (w, h) } else { (0, 0) }));
        // the HUD's own clock stands at 0 until the play draws (`PracticeEntry::hud_time`), so its entry animations do not start here
        // every picture made here is uploaded, also what is still faded out: it cost the frame it first showed in up to 1 ms
        r.prewarm_new_ui_images(|_| self.update_pieces(start, [w as f32, h as f32], crate::frame::PlayerTransform::IDENTITY, None, Some(0.0)));
        let mut scene = Scene::new();
        if let Some(f) = self.lazer_field.as_mut() { f.draw(&mut scene) }
        if let Some(h) = self.lazer_hud.as_mut() { h.draw(&mut scene) }
        if self.watch.replay.is_some() { self.watch.stats.paint(&mut scene, [w as f32, h as f32], self.pointer, start) } // laying its text out first costs 0.3 ms
        // (an error comes again, and is reported, in the play)
        if self.watch.replay.is_some() && let Some(message) = &self.watch.message && let Ok(mut m) = crate::lazer_replay::ReplayMenus::load((w, h), message) {
            let hud_bottom = self.lazer_hud.as_ref().and_then(|h| h.top_right_bottom());
            let held = r.prewarm_new_ui_images(|_| m.draw_first(&mut scene, self.replay_user_rate(), hud_bottom));
            r.prewarm_ui_images(&held);
            self.watch.ahead = Some(m);
        }
        r.prewarm_scene(&scene);
        // the first pause or fail does not build them in its own frame (3 ms)
        if self.lazer_results() { self.overlays.ahead = r.prewarm_new_ui_images(|_| keys_overlays::build_overlays((w, h), self.lazer_field.as_ref())) }
        kit.skin = Some(self.legacy.take());
        kit.lazer_hud = self.lazer_hud.take().or(kit.lazer_hud.take());
        kit.lazer_field = self.lazer_field.take().or(kit.lazer_field.take());
    }
}
