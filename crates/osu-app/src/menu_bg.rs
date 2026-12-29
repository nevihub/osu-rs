//! Main menu background loader and renderer (`BackgroundScreenDefault`).
//!
//! lazer: `osu.Game/Screens/Backgrounds/BackgroundScreenDefault.cs`,
//! `osu.Game/Graphics/Backgrounds/SkinBackground.cs`, `BeatmapBackground.cs`.

use osu_lazer::main_menu::background::{
    BackgroundSource, DefaultFade, MenuBackgroundTarget, NEXT_DELAY_MS, PendingNext, SeasonalBackgrounds,
};
use osu_library::{Library, SetId};
use osu_render::{Blend, Corners, PictureId, Renderer, Scene, UiQuad, UiTexture};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, TryRecvError, channel};

/// Longest side of a decoded background texture (matches `lazer_select::MAX_PICTURE_SIDE`).
const MAX_PICTURE_SIDE: u32 = 4096;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MenuBgInputs {
    pub source: BackgroundSource,
    pub seasonal: u8,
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
    tx: Sender<MenuBgJob>,
    season: SeasonalBackgrounds,
    rx: Receiver<MenuBgDone>,
    latest: Arc<AtomicU64>,
    next_id: u64,
    slots: Vec<Option<Picture>>,
    fade: DefaultFade,
    pending: PendingNext,
    current_display: Option<u32>,
    active: Option<MenuBackgroundTarget>,
    in_flight: bool,
    last_inputs: Option<MenuBgInputs>,
    first_load_async: bool,
    /// When the first picture was queued. Past [`FIRST_WAIT_AFTER`] with nothing shown,
    /// the window thread waits for it, so the intro never reveals a black menu.
    first_asked: Option<std::time::Instant>,
    /// The picture a play let go of, until the menu is back.
    away: Option<Away>,
}

type Pixels = (Vec<u8>, [u32; 2]);

struct Away {
    slot: usize,
    target: MenuBackgroundTarget,
    lib: Arc<Library>,
    assets: PathBuf,
    decode: Option<Receiver<Option<Pixels>>>,
    waited: bool,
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
                    if l.load(Ordering::Acquire) != job.id {
                        continue;
                    }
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
            .expect("start menu background worker");
        let season = crate::settings::file_path().and_then(|p| p.parent().map(|dir| {
            read_season(&dir.join("seasonal-backgrounds")).unwrap_or_else(|e| {
                eprintln!("seasonal backgrounds: {e}");
                SeasonalBackgrounds::default()
            })
        })).unwrap_or_default();
        Self {
            tx,
            season,
            rx,
            latest,
            next_id: 0,
            slots: vec![None, None],
            fade: DefaultFade::default(),
            pending: PendingNext::default(),
            current_display: None,
            active: None,
            in_flight: false,
            last_inputs: None,
            first_load_async: true,
            first_asked: None,
            away: None,
        }
    }

    /// A play has the window: the picture leaves the GPU (35 MB for a 3840x2400 one). Not while two of them cross-fade.
    pub fn rest(&mut self, host: &mut Renderer, lib: &Arc<Library>, assets: &Path) {
        if let Some(a) = &mut self.away {
            a.decode = None;
            a.waited = false;
        } else if let [(slot, _)] = self.active_layers()[..]
            && let Some(target) = self.active.clone()
            && let Some(pic) = self.slots[slot].take()
        {
            host.remove_picture(pic.id);
            self.away = Some(Away { slot, target, lib: Arc::clone(lib), assets: assets.to_path_buf(), decode: None, waited: false });
        }
    }

    /// Drops waiting menu-only UI icon pixels from the registry during a play.
    pub fn rest_ui_images() {
        osu_render::rest_ui_images(|file| {
            file.file_name().and_then(|n| n.to_str()).is_some_and(|n| n.starts_with("Textures.Icons.") || n.starts_with("Textures.Online."))
        });
    }

    /// Evicts standalone menu GPU textures (e.g. the 1024px logo) once the outgoing loader has finished fading out.
    pub fn evict_menu_logo(host: &mut Renderer) {
        host.evict_standalone_ui_images(|file| {
            file.file_name().and_then(|n| n.to_str()).is_some_and(|n| n.starts_with("Textures.Menu."))
        });
    }

    /// Decodes the menu-only UI icon pixels again on a background thread when the menu returns.
    pub fn wake_ui_images() {
        if let Err(e) = std::thread::Builder::new().name("osu-rs menu pictures".into()).spawn(osu_render::wake_ui_images) {
            crate::diag_warn!("menu pictures worker: {e}"); // each is read when it is drawn
        }
    }

    /// The menu has the window again: decodes the picture a play let go of on a thread.
    pub fn wake(&mut self) {
        if let Some(a) = self.away.as_mut().filter(|a| a.decode.is_none()) {
            let (tx, rx) = channel();
            let (target, lib, assets) = (a.target.clone(), Arc::clone(&a.lib), a.assets.clone());
            a.decode = std::thread::Builder::new().name("osu-rs menu background".into())
                .spawn(move || { let _ = tx.send(load_target_picture(&target, &lib, &assets)); }).ok().map(|_| rx);
        }
    }

    /// Uploads the woken picture once it is decoded; `wait` bounds one frame's wait when the menu draws it.
    pub fn pump_wake(&mut self, host: &mut Renderer, wait: bool) {
        if wait { self.wake() }
        let Some(a) = self.away.as_mut() else { return };
        let got = match &a.decode {
            Some(rx) if wait && !a.waited => {
                a.waited = true;
                match rx.recv_timeout(std::time::Duration::from_millis(250)) {
                    Err(RecvTimeoutError::Timeout) => return,
                    got => got.ok().flatten(),
                }
            }
            Some(rx) => match rx.try_recv() {
                Err(TryRecvError::Empty) => return,
                got => got.ok().flatten(),
            },
            None if wait => load_target_picture(&a.target, &a.lib, &a.assets),
            None => return,
        };
        self.slots[a.slot] = got.and_then(|(rgba, size)| Some(Picture { id: host.create_picture(&rgba, size[0], size[1])?, size }));
        if self.slots[a.slot].is_none() {
            self.active = None; // the file is gone: `pump` asks for a picture anew
            self.last_inputs = None;
        }
        self.away = None;
    }

    /// The window reads and decodes the first picture on the worker like every later one, so the first frame does not wait for
    /// it: the intro keeps the picture hidden (`background_level` 0) for its first seconds. Offscreen stills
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

    fn cancel_pending(&mut self) {
        self.next_id += 1;
        self.latest.store(self.next_id, Ordering::Release);
        self.pending.cancel();
        self.in_flight = false;
        self.first_asked = None;
    }

    pub fn reset(&mut self) {
        self.cancel_pending();
        self.active = None;
        self.last_inputs = None;
    }

    /// Requests a transition to the background dictated by `inputs` (`BackgroundScreenDefault.Next`).
    /// Returns `true` if a new background was queued.
    // lazer: BackgroundScreenDefault.Next / createBackground
    pub fn next(&mut self, inputs: &MenuBgInputs) -> bool {
        let display = *self
            .current_display
            .get_or_insert_with(|| osu_lazer::rng::next_int_range(0, 8) as u32);
        self.cancel_pending();
        self.last_inputs = Some(inputs.clone());
        let now = std::time::UNIX_EPOCH.elapsed().unwrap_or_default().as_secs();
        let target = self.season.next_at(inputs.seasonal, now).unwrap_or_else(|| {
            let skin = inputs.skin.as_deref();
            MenuBackgroundTarget::resolve(
                inputs.source,
                Some(skin.unwrap_or("")),
                is_skin_default(skin),
                inputs.beatmap.as_ref().map(|(s, f)| (*s, f.as_str())),
                display,
                inputs.intro_is_welcome,
            )
        });
        if self.active.as_ref().is_some_and(|a| a.is_equivalent(&target)) {
            return false;
        }
        if self.active.is_none() && self.first_load_async {
            self.first_asked = Some(std::time::Instant::now());
        }
        self.pending.schedule(target, NEXT_DELAY_MS);
        true
    }

    /// Advances the 500 ms queue, uploads finished pictures, and advances the 800 ms fade-out.
    pub fn pump(
        &mut self,
        host: &mut Renderer,
        lib: &Arc<Library>,
        assets: &Path,
        inputs: &MenuBgInputs,
        dt_ms: f64,
    ) {
        self.pump_wake(host, true);
        let changed = self.last_inputs.as_ref() != Some(inputs);
        if changed {
            self.next(inputs);
        }

        // the fades under way move first: a picture shown below starts its fade at this frame's time, not `dt_ms` into it
        self.fade.advance(dt_ms);
        for slot in 0..self.slots.len() {
            if self.fade.is_idle(slot)
                && let Some(old) = self.slots[slot].take()
            {
                host.remove_picture(old.id);
            }
        }

        if self.active.is_none() && !self.first_load_async {
            if let Some(target) = self.pending.advance(f64::INFINITY)
                && let Some((rgba, size)) = load_target_picture(&target, lib, assets)
            {
                self.show_loaded(host, target, &rgba, size);
            }
            return;
        }
        if let Some(target) = self.pending.advance(if changed { 0.0 } else { dt_ms }) {
            self.in_flight = true;
            self.tx.send(MenuBgJob {
                id: self.next_id,
                target,
                lib: Arc::clone(lib),
                assets: assets.to_path_buf(),
            }).expect("menu background worker stopped");
        }
        // Even a cancelled decode can have raced the switch and left a picture
        // in the channel. Drain it before it can pin a large buffer on this menu.
        let wait = self.in_flight && self.first_asked.is_some_and(|at| at.elapsed() > FIRST_WAIT_AFTER);
        let mut t = wait.then(std::time::Instant::now);
        loop {
            let done = if let Some(start) = t {
                self.rx.recv_timeout(FIRST_WAIT_MAX.saturating_sub(start.elapsed())).ok()
            } else {
                self.rx.try_recv().ok()
            };
            let Some(done) = done else { break };
            if done.id != self.next_id {
                continue;
            }
            self.in_flight = false;
            self.first_asked = None;
            if let Some((rgba, size)) = done.picture {
                self.show_loaded(host, done.target, &rgba, size);
            }
            break;
        }
        if let Some(start) = t.as_mut() {
            self.first_asked = None; // bound the wait to one frame, even on a slow drive
            crate::hub::startup_lap("menu background: waited for the first picture at the intro's end", start);
        }
    }

    fn show_loaded(
        &mut self,
        host: &mut Renderer,
        target: MenuBackgroundTarget,
        rgba: &[u8],
        size: [u32; 2],
    ) {
        let Some(id) = host.create_picture(rgba, size[0], size[1]) else {
            return;
        };
        let slot = self.fade.show_new();
        while self.slots.len() <= slot {
            self.slots.push(None);
        }
        if let Some(old) = self.slots[slot].replace(Picture { id, size }) {
            host.remove_picture(old.id);
        }
        self.active = Some(target);
        *self.current_display.get_or_insert(0) += 1;
    }

    /// Draws the main menu background at brightness `b` (`0.0..=1.0`).
    /// `stack` places it as lazer's background screen stack does (the parallax and `BackgroundScreen`'s own scale).
    pub fn draw(&self, scene: &mut Scene, w: f32, h: f32, b: f32, stack: &osu_lazer::song_select::background::BackgroundStack) {
        scene.set_window_space(true);
        scene.rect([0.0, 0.0], [w, h], [0.0, 0.0, 0.0, 1.0]);
        let [x, y, rw, rh] = stack.rect([w, h]);
        let rect = Corners { tl: [x, y], tr: [x + rw, y], bl: [x, y + rh], br: [x + rw, y + rh] };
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

/// Optional offline session list. Accept only plain file names under the local
/// folder. No network requests, absolute paths, links or parent traversal.
pub fn read_season(dir: &Path) -> Result<SeasonalBackgrounds, String> {
    let path = dir.join("index.json");
    if dir.is_symlink() || path.is_symlink() {
        return Err(format!("{} must be a local list", path.display()));
    }
    let bytes = match std::fs::read(&path) {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(SeasonalBackgrounds::default()),
        Err(e) => return Err(format!("{}: {e}", path.display())),
        Ok(bytes) => bytes,
    };
    let data: serde_json::Value = serde_json::from_slice(&bytes).map_err(|e| format!("{}: {e}", path.display()))?;
    let end = data["ends_at"].as_u64().ok_or("ends_at must be a Unix timestamp in seconds")?;
    let list = data["backgrounds"].as_array().ok_or("missing backgrounds array")?;
    let mut files = Vec::with_capacity(list.len());
    for value in list {
        let name = value.as_str().ok_or("expected a file name")?;
        if name.contains(['/', '\\', ':', '\0']) || Path::new(name).file_name().is_none() {
            return Err(format!("invalid background name {name:?}"));
        }
        files.push(dir.join(name));
    }
    Ok(SeasonalBackgrounds::new(files, end))
}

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
        MenuBackgroundTarget::Seasonal { file } => {
            std::fs::symlink_metadata(file).ok().filter(|m| m.is_file())
                .and_then(|_| std::fs::read(file).ok())
                .and_then(|bytes| decode_rgba(&bytes))
                .or_else(|| default_texture_picture(assets, target.fallback_texture()))
        }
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

pub(crate) fn default_texture_picture(assets: &Path, name: &str) -> Option<(Vec<u8>, [u32; 2])> {
    let base = format!("Textures.{}", name.replace('/', "."));
    for ext in ["jpg", "png"] {
        let path = assets.join(format!("{base}.{ext}"));
        if let Ok(img) = image::open(&path) {
            let rgba = img.into_rgba8();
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
    let rgba = img.into_rgba8();
    let size = [rgba.width(), rgba.height()];
    Some((rgba.into_raw(), size))
}

pub(crate) fn clamp_rgba_size(rgba: Vec<u8>, size: [u32; 2]) -> (Vec<u8>, [u32; 2]) {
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
