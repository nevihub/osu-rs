//! Main menu background loader and renderer (`BackgroundScreenDefault`).
//!
//! lazer: `osu.Game/Screens/Backgrounds/BackgroundScreenDefault.cs`,
//! `osu.Game/Graphics/Backgrounds/SkinBackground.cs`, `BeatmapBackground.cs`.

use osu_lazer::main_menu::background::{
    DefaultFade, MenuBackgroundTarget, NEXT_DELAY_MS, PendingNext, BackgroundSource,
};
use osu_library::{Library, SetId};
use osu_render::{Blend, Corners, PictureId, Scene, UiQuad, UiTexture};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::{Receiver, Sender, channel};

/// Longest side of a decoded background texture (matches `lazer_select::MAX_PICTURE_SIDE`).
const MAX_PICTURE_SIDE: u32 = 4096;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MenuBgInputs {
    pub source: BackgroundSource,
    pub skin: Option<String>,
    pub beatmap: Option<(usize, String)>,
    pub intro_is_welcome: bool,
}

struct Picture {
    id: PictureId,
    size: [u32; 2],
}

struct MenuBgJob {
    id: u64,
    target: MenuBackgroundTarget,
    lib: Arc<Library>,
    assets: PathBuf,
}

struct MenuBgDone {
    id: u64,
    target: MenuBackgroundTarget,
    picture: Option<(Vec<u8>, [u32; 2])>,
}

/// Host state for `BackgroundScreenDefault`.
pub struct MenuBackground {
    tx: Option<Sender<MenuBgJob>>,
    rx: Receiver<MenuBgDone>,
    latest: Arc<AtomicU64>,
    next_id: u64,
    asked_id: u64,
    slots: Vec<Option<Picture>>,
    fade: DefaultFade,
    pending: PendingNext,
    current_display: Option<u32>,
    active: Option<MenuBackgroundTarget>,
    in_flight: Option<MenuBackgroundTarget>,
    last_inputs: Option<MenuBgInputs>,
    first_load_async: bool,
    /// When the first picture was asked of the worker (async first load only): past [`FIRST_WAIT_AFTER`] with nothing shown,
    /// the window thread waits for it, so the intro never reveals a black menu.
    first_asked: Option<std::time::Instant>,
}

/// The intro reveals the menu about 2.9 s after it starts; a first picture still loading by then is waited for (up to
/// [`FIRST_WAIT_MAX`]) instead of revealing black.
const FIRST_WAIT_AFTER: std::time::Duration = std::time::Duration::from_millis(2500);
const FIRST_WAIT_MAX: std::time::Duration = std::time::Duration::from_secs(3);

impl MenuBackground {
    pub fn new() -> Self {
        let (tx, jobs) = channel::<MenuBgJob>();
        let (done_tx, rx) = channel::<MenuBgDone>();
        let latest = Arc::new(AtomicU64::new(0));
        let l = Arc::clone(&latest);
        std::thread::Builder::new()
            .name("osu-rs menu background".into())
            .spawn(move || {
                while let Ok(mut job) = jobs.recv() {
                    while let Ok(newer) = jobs.try_recv() {
                        job = newer;
                    }
                    if l.load(Ordering::Acquire) != job.id {
                        continue;
                    }
                    let picture = load_target_picture(&job.target, &job.lib, &job.assets);
                    if done_tx
                        .send(MenuBgDone {
                            id: job.id,
                            target: job.target,
                            picture,
                        })
                        .is_err()
                    {
                        return;
                    }
                }
            })
            .ok();
        Self {
            tx: Some(tx),
            rx,
            latest,
            next_id: 0,
            asked_id: 0,
            slots: vec![None, None],
            fade: DefaultFade::default(),
            pending: PendingNext::default(),
            current_display: None,
            active: None,
            in_flight: None,
            last_inputs: None,
            first_load_async: false,
            first_asked: None,
        }
    }

    /// The window reads and decodes the first picture on the worker like every later one, so the first frame does not wait for
    /// it: the intro keeps the picture hidden (`background_level` 0) for its first seconds. Offscreen pictures (the default)
    /// have it on the first frame.
    pub fn set_first_load_async(&mut self, on: bool) {
        self.first_load_async = on;
    }

    pub fn set_display(&mut self, display: u32) {
        self.current_display = Some(display);
    }

    pub fn active_target(&self) -> Option<&MenuBackgroundTarget> {
        self.active.as_ref()
    }

    pub fn pending_target(&self) -> Option<&MenuBackgroundTarget> {
        self.pending.target()
    }

    pub fn active_layers(&self) -> Vec<(usize, f32)> {
        self.fade.layers().collect()
    }

    pub fn reset(&mut self) {
        self.next_id += 1;
        self.latest.store(self.next_id, Ordering::Release);
        self.asked_id = self.next_id;
        self.pending.cancel();
        self.active = None;
        self.in_flight = None;
        self.last_inputs = None;
    }

    /// Requests a transition to the background dictated by `inputs` (`BackgroundScreenDefault.Next`).
    /// Returns `true` if a new background was queued.
    // lazer: BackgroundScreenDefault.Next / createBackground
    pub fn next(&mut self, inputs: &MenuBgInputs) -> bool {
        let display = *self
            .current_display
            .get_or_insert_with(|| osu_lazer::rng::next_int_range(0, 8) as u32);
        let skin_is_default = is_skin_default(inputs.skin.as_deref());
        let skin_key = inputs.skin.as_deref().unwrap_or("");
        let target = MenuBackgroundTarget::resolve(
            inputs.source,
            (!skin_is_default).then_some(skin_key),
            skin_is_default,
            inputs.beatmap.as_ref().map(|(s, f)| (*s, f.as_str())),
            display,
            inputs.intro_is_welcome,
        );

        // If we are already showing an equivalent background, cancel any pending switch and keep it.
        if self.active.as_ref().is_some_and(|a| a.is_equivalent(&target)) {
            self.pending.cancel();
            if self.in_flight.is_some() {
                self.next_id += 1;
                self.latest.store(self.next_id, Ordering::Release);
                self.asked_id = self.next_id;
                self.in_flight = None;
            }
            return false;
        }

        // Avoid cancelling an identical pending or in-flight load.
        if self.pending.target().is_some_and(|p| p.is_equivalent(&target))
            || self.in_flight.as_ref().is_some_and(|f| f.is_equivalent(&target))
        {
            return false;
        }

        // Cancel any previous pending or in-flight load.
        self.next_id += 1;
        self.latest.store(self.next_id, Ordering::Release);
        self.asked_id = self.next_id;
        self.in_flight = None;
        let delay = if self.active.is_none() { 0.0 } else { NEXT_DELAY_MS };
        self.pending.schedule(target, delay);
        true
    }

    /// Advances the 500 ms queue, uploads finished pictures, and advances the 800 ms fade-out.
    pub fn pump(
        &mut self,
        host: &mut crate::render_thread::RenderHost,
        lib: &Arc<Library>,
        assets: &Path,
        inputs: &MenuBgInputs,
        dt_ms: f64,
    ) {
        if self.last_inputs.as_ref() != Some(inputs) {
            self.last_inputs = Some(inputs.clone());
            self.next(inputs);
        }

        // the fades under way move first: a picture shown below starts its fade at this frame's time, not `dt_ms` into it
        self.fade.advance(dt_ms);
        for slot in 0..self.slots.len() {
            if self.fade.is_idle(slot)
                && let Some(old) = self.slots[slot].take()
            {
                host.with_renderer(|r| r.remove_picture(old.id));
            }
        }

        if self.active.is_none()
            && self.in_flight.is_none()
            && !self.first_load_async
            && let Some(target) = self.pending.target().cloned()
        {
            self.pending.cancel();
            let mut t = std::time::Instant::now();
            let loaded = load_target_picture(&target, lib, assets);
            crate::hub::startup_lap("menu background: first picture read and decoded on the window thread", &mut t);
            if let Some((rgba, size)) = loaded {
                self.show_loaded(host, target, &rgba, size);
                crate::hub::startup_lap("menu background: first picture uploaded", &mut t);
            }
        } else if let Some(target) = self.pending.advance(if self.first_load_async && self.active.is_none() && self.first_asked.is_none() { f64::INFINITY } else { dt_ms }) {
            // the first picture goes to the worker at once (no 500 ms queue): it has the whole intro to load
            self.next_id += 1;
            self.latest.store(self.next_id, Ordering::Release);
            self.asked_id = self.next_id;
            self.in_flight = Some(target.clone());
            if self.first_load_async && self.active.is_none() && self.first_asked.is_none() {
                self.first_asked = Some(std::time::Instant::now());
            }
            if let Some(tx) = &self.tx {
                let _ = tx.send(MenuBgJob {
                    id: self.next_id,
                    target,
                    lib: Arc::clone(lib),
                    assets: assets.to_path_buf(),
                });
            }
        }

        if self.active.is_none()
            && self.in_flight.is_some()
            && let Some(at) = self.first_asked
            && at.elapsed() > FIRST_WAIT_AFTER
        {
            // the intro is about to reveal the menu and its first picture is not in yet (a slow drive): wait for it here
            let mut t = std::time::Instant::now();
            let deadline = std::time::Instant::now() + FIRST_WAIT_MAX;
            while let Some(left) = deadline.checked_duration_since(std::time::Instant::now()) {
                match self.rx.recv_timeout(left) {
                    Ok(done) if done.id == self.asked_id => {
                        self.in_flight = None;
                        if let Some((rgba, size)) = done.picture {
                            self.show_loaded(host, done.target, &rgba, size);
                        }
                        break;
                    }
                    Ok(_) => continue,
                    Err(_) => break,
                }
            }
            self.first_asked = None; // waited once; a later picture streams in as usual
            crate::hub::startup_lap("menu background: waited for the first picture at the intro's end", &mut t);
        }
        while let Ok(done) = self.rx.try_recv() {
            if done.id != self.asked_id {
                continue;
            }
            self.in_flight = None;
            if let Some((rgba, size)) = done.picture {
                self.show_loaded(host, done.target, &rgba, size);
            }
            break;
        }

    }

    fn show_loaded(
        &mut self,
        host: &mut crate::render_thread::RenderHost,
        target: MenuBackgroundTarget,
        rgba: &[u8],
        size: [u32; 2],
    ) {
        let Some(id) = host.with_renderer(|r| r.create_picture(rgba, size[0], size[1])) else {
            return;
        };
        let slot = self.fade.show_new();
        while self.slots.len() <= slot {
            self.slots.push(None);
        }
        if let Some(old) = self.slots[slot].replace(Picture { id, size }) {
            host.with_renderer(|r| r.remove_picture(old.id));
        }
        self.active = Some(target);
        *self.current_display.get_or_insert(0) += 1;
    }

    /// Draws the main menu background at brightness `b` (`0.0..=1.0`).
    pub fn draw(&self, scene: &mut Scene, w: f32, h: f32, b: f32) {
        scene.set_window_space(true);
        scene.rect([0.0, 0.0], [w, h], [0.0, 0.0, 0.0, 1.0]);
        let rect = Corners {
            tl: [0.0, 0.0],
            tr: [w, 0.0],
            bl: [0.0, h],
            br: [w, h],
        };
        for (slot, alpha) in self.fade.layers() {
            let Some(pic) = self.slots.get(slot).and_then(Option::as_ref) else {
                continue;
            };
            let [pw, ph] = pic.size.map(|v| v as f32);
            let k = (w / pw).max(h / ph);
            let (vis_w, vis_h) = (w / k, h / k);
            let mut q = UiQuad::new(
                UiTexture::Picture(pic.id),
                rect,
                Corners::splat([b, b, b, alpha]),
            );
            q.texture_rect = Some([
                (pw - vis_w) / 2.0 / pw,
                (ph - vis_h) / 2.0 / ph,
                vis_w / pw,
                vis_h / ph,
            ]);
            q.blend = Blend::Alpha;
            scene.ui_quad(&q);
        }
    }
}

impl Default for MenuBackground {
    fn default() -> Self {
        Self::new()
    }
}

impl Drop for MenuBackground {
    fn drop(&mut self) {
        self.tx.take();
    }
}

/// Whether `choice` resolves to one of lazer's built-in skins that use the default background rotation.
pub(crate) fn is_skin_default(choice: Option<&str>) -> bool {
    match crate::legacy::chosen_class(choice) {
        Some(cls) => osu_lazer::main_menu::background::is_default_skin_class(&cls),
        None => false,
    }
}

/// Decodes `target` into straight RGBA pixels.
pub fn load_target_picture(
    target: &MenuBackgroundTarget,
    lib: &Arc<Library>,
    assets: &Path,
) -> Option<(Vec<u8>, [u32; 2])> {
    match target {
        MenuBackgroundTarget::Default { texture } => default_texture_picture(assets, texture),
        MenuBackgroundTarget::Skin {
            skin_key,
            fallback_texture,
        } => {
            let choice = (!skin_key.is_empty()).then_some(skin_key.as_str());
            crate::legacy::menu_background_texture(choice)
                .map(|(rgba, size)| clamp_rgba_size(rgba, size))
                .or_else(|| default_texture_picture(assets, fallback_texture))
        }
        MenuBackgroundTarget::Beatmap {
            set,
            file,
            fallback_texture,
        } => {
            if file.is_empty() {
                None
            } else {
                lib.read_file(SetId(*set), file)
                    .ok()
                    .and_then(|b| decode_rgba(&b))
            }
            .or_else(|| default_texture_picture(assets, fallback_texture))
        }
    }
}

fn default_texture_picture(assets: &Path, name: &str) -> Option<(Vec<u8>, [u32; 2])> {
    let base = format!("Textures.{}", name.replace('/', "."));
    for ext in ["jpg", "png"] {
        let path = assets.join(format!("{base}.{ext}"));
        if let Ok(img) = image::open(&path) {
            let rgba = img.to_rgba8();
            let size = [rgba.width(), rgba.height()];
            return Some((rgba.into_raw(), size));
        }
    }
    None
}

fn decode_rgba(bytes: &[u8]) -> Option<(Vec<u8>, [u32; 2])> {
    let img = image::load_from_memory(bytes).ok()?;
    let (w, h) = (img.width(), img.height());
    let img = if w.max(h) > MAX_PICTURE_SIDE {
        let k = MAX_PICTURE_SIDE as f32 / w.max(h) as f32;
        img.resize_exact(
            ((w as f32 * k).round() as u32).max(1),
            ((h as f32 * k).round() as u32).max(1),
            image::imageops::FilterType::Triangle,
        )
    } else {
        img
    };
    let rgba = img.to_rgba8();
    let size = [rgba.width(), rgba.height()];
    Some((rgba.into_raw(), size))
}

fn clamp_rgba_size(rgba: Vec<u8>, size: [u32; 2]) -> (Vec<u8>, [u32; 2]) {
    let [w, h] = size;
    if w.max(h) <= MAX_PICTURE_SIDE {
        return (rgba, size);
    }
    let Some(src) = image::RgbaImage::from_raw(w, h, rgba.clone()) else {
        return (rgba, size);
    };
    let k = MAX_PICTURE_SIDE as f32 / w.max(h) as f32;
    let nw = ((w as f32 * k).round() as u32).max(1);
    let nh = ((h as f32 * k).round() as u32).max(1);
    let resized = image::imageops::resize(&src, nw, nh, image::imageops::FilterType::Triangle);
    (resized.into_raw(), [nw, nh])
}
