//! What the screens share without owning each other: the pointer, the stats overlay, the options panel and the
//! settings. The window owner (`game`) feeds it events; each screen calls [`paint`] once before it renders, so the
//! overlay and the panel show on the menu and on a play alike.

use crate::options::Options;
use crate::overlay::StatsOverlay;
use crate::overlay::AudioSample;
use crate::tablet_view::Tablet;
use osu_audio::AudioEngine;
use osu_render::{Renderer, Scene};
use std::cell::RefCell;
use std::time::Instant;
use winit::event::WindowEvent;

pub struct Hub {
    /// The pointer in window pixels.
    pub pointer: [f32; 2],
    /// The play's drawn cursor in the same space while high-precision relative play (or the resume
    /// overlay) owns the pointer: the physical cursor is locked away from it, so overlay hit-tests
    /// (volume, notifications) must read this instead of `pointer`. `None` on every other route.
    pub drawn_pointer: Option<[f32; 2]>,
    /// The left mouse button's real (window-level) state, recorded by the window owner from every
    /// `MouseInput` before any overlay is offered the event. Overlays route to separate trees, so a
    /// release captured by the notification panel, a toast or the toolbar never reaches the tree whose
    /// hold it should abort; this is the state that tree's host checks instead (see `physical_left_down`).
    pub mouse_left_down: bool,
    /// Whether the window has keyboard focus (recorded the same way). A release outside the window
    /// (alt-tab while held) may never arrive as an event at all; focus loss is the abort signal then.
    pub window_focused: bool,
    pub overlay: StatsOverlay,
    pub options: Options,
    /// Presentation=Lazer: lazer's settings overlay in place of `options` (built the first time it is asked for).
    pub lazer_options: Option<crate::lazer_settings::LazerSettings>,
    pub pending_skin_names: Option<Vec<String>>,
    /// Presentation=Lazer: lazer's beatmap listing (built the first time it is opened, with the downloads setting on).
    pub lazer_listing: Option<crate::lazer_listing::LazerListing>,
    /// Presentation=Lazer: osu-rs's local profile page (built the first time the toolbar's user button opens it).
    pub lazer_profile: Option<crate::lazer_profile::LazerProfile>,
    /// Presentation=Lazer: lazer's toolbar over the lazer screens (built the first time a screen wants it).
    pub lazer_toolbar: Option<crate::lazer_toolbar::LazerToolbar>,
    /// Presentation=Lazer: lazer's volume overlay above every screen (built the first time a volume key or Alt+scroll asks for it).
    pub lazer_volume: Option<crate::lazer_volume::LazerVolume>,
    /// The size of the window that painted last (the volume overlay is built for it).
    pub window_size: [f32; 2],
    /// The picture of the map that is being played (for a background dim below 100 %).
    pub background: Option<osu_menu::Img>,
    /// Whether GPU timing is switched on in the renderer (only while the overlay shows).
    pub gpu_on: bool,
    /// Pen report timing (see `tablet_view`); runs whether or not the overlay shows, since the run file wants the whole run.
    pub tablet: Tablet,
    /// The tablet was fed this frame by [`feed_tablet`], so `paint` need not.
    tablet_fed: bool,
    /// Counter ticks per ms, read once.
    ticks_per_ms: f64,
    tablet_epoch: std::time::Instant,
}

static START: std::sync::OnceLock<std::time::Instant> = std::sync::OnceLock::new();

/// Notes the moment the process began (the first call; `main` makes it) for the `startup:` lines.
pub fn mark_start() {
    START.get_or_init(std::time::Instant::now);
}

/// Milliseconds since [`mark_start`].
pub fn since_start_ms() -> f64 {
    START.get_or_init(std::time::Instant::now).elapsed().as_secs_f64() * 1000.0
}

thread_local! {
    static HUB: RefCell<Hub> = RefCell::new(Hub { pointer: [-1.0, -1.0], drawn_pointer: None, mouse_left_down: false, window_focused: true, overlay: StatsOverlay::default(), options: Options::default(), lazer_options: None, pending_skin_names: None, lazer_listing: None, lazer_profile: None, lazer_toolbar: None, lazer_volume: None, window_size: [1280.0, 720.0], background: None, gpu_on: false, tablet: Tablet::default(), tablet_fed: false, ticks_per_ms: crate::rawinput::qpc_ticks_per_ms(), tablet_epoch: std::time::Instant::now() });
}

/// Runs `f` on the hub (one per thread: the window thread uses it).
pub fn with<R>(f: impl FnOnce(&mut Hub) -> R) -> R {
    HUB.with(|h| f(&mut h.borrow_mut()))
}

impl Hub {
    /// The pointer every overlay hit-tests at: the play's drawn cursor while it owns the pointer
    /// (`drawn_pointer`), the window's otherwise. Overlays read this, never `pointer` itself.
    pub fn seen_pointer(&self) -> [f32; 2] {
        self.drawn_pointer.unwrap_or(self.pointer)
    }
}

/// The pointer in window pixels as the overlays see it (`[-1, -1]` before it has moved over the window).
pub fn pointer() -> [f32; 2] {
    with(|h| h.seen_pointer())
}

fn pointer_move(p: [f32; 2]) -> WindowEvent {
    WindowEvent::CursorMoved { device_id: winit::event::DeviceId::dummy(), position: winit::dpi::PhysicalPosition::new(p[0] as f64, p[1] as f64) }
}

/// Records the play's drawn cursor (`None`: the window's pointer stands) and returns the pointer move the
/// window owner must route to the overlays when it changed. The physical cursor is clipped to the window
/// under relative play and may never move again, so winit's own `CursorMoved` cannot be what tells the
/// overlay trees (volume, notifications, toolbar) where the pointer is: this is.
// lazer: osu-framework/osu.Framework/Input/Handlers/Mouse/MouseHandler.cs MouseHandler.HandleMouseMoveRelative
// (one `MousePositionRelativeInput` moves the one mouse position every drawable sees)
pub fn set_drawn_pointer(drawn: Option<[f32; 2]>) -> Option<WindowEvent> {
    let changed = with(|h| std::mem::replace(&mut h.drawn_pointer, drawn) != drawn);
    drawn.filter(|_| changed).map(pointer_move)
}

/// A window event as the overlays must see it: while the play's drawn cursor owns the pointer, a physical
/// `CursorMoved` reads as the drawn cursor's position, so no overlay tree is ever fed physical coordinates
/// then. `None`: the event stands as it is.
pub fn overlay_event(event: &WindowEvent) -> Option<WindowEvent> {
    let drawn = with(|h| h.drawn_pointer)?;
    matches!(event, WindowEvent::CursorMoved { .. }).then(|| pointer_move(drawn))
}

/// The left mouse button's real state at the window, whether or not an overlay captured the press or the
/// release (see [`Hub::mouse_left_down`]).
pub fn physical_left_down() -> bool {
    with(|h| h.mouse_left_down)
}

/// Whether the window has keyboard focus.
pub fn window_focused() -> bool {
    with(|h| h.window_focused)
}

fn gpu_timing_env() -> bool {
    static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ON.get_or_init(|| std::env::var_os("OSU_RS_GPU_TIMING").is_some())
}

/// Draws the options panel and the stats overlay on top of `scene`. Costs nothing but two flag checks while both are
/// hidden. Call it after the screen has built its scene and before `Renderer::render`.
pub fn paint(scene: &mut Scene, r: &mut Renderer) {
    // lazer's `ExcludeOverlays`: the overlays are drawn over the whole window, after the scaled screens
    let split = crate::scaling::overlays_unscaled();
    let size = if split { r.surface_size() } else { r.size() };
    crate::scaling::paint_backdrop(scene, r.surface_size(), |px, w, h| r.create_picture(px, w, h));
    let target: &mut Scene = if split { scene.over_scene() } else { &mut *scene };
    crate::lazer_listing::paint(target, size);
    crate::lazer_profile::paint(target, size);
    crate::lazer_settings::paint(target, size);
    crate::lazer_toolbar::paint(target, size);
    crate::lazer_volume::paint(target, size);
    // the changelog panel draws under the update toasts, which take their clicks first (`updater::route`)
    crate::changelog::paint(target, size);
    crate::updater::paint(target, size);
    // A frame whose screen did not call `feed_tablet` is read here, a little after it read input.
    with(|h| {
        if !std::mem::take(&mut h.tablet_fed) {
            h.feed_tablet(crate::rawinput::qpc_now());
        }
    });
    with(|h| {
        // `OSU_RS_GPU_TIMING=1` times the GPU for the diagnostics log without the overlay
        let want = h.overlay.visible() || gpu_timing_env();
        if want != h.gpu_on {
            h.gpu_on = r.set_gpu_timing(want);
        }
        if h.options.visible() {
            h.options.paint(target, r, h.pointer);
        }
        if h.overlay.visible() {
            h.overlay.paint(target, size, h.pointer);
        }
        paint_fps_counter(target, size, h);
    });
    paint_cursor(target, split);
}

/// lazer's FPS counter (`OsuSetting.ShowFpsDisplay`) in the topmost overlay content, as `OsuGame` places it.
/// Costs one atomic load while off. While the stats overlay itself shows as the FPS box it already draws the
/// counter, so the dedicated one stands down.
fn paint_fps_counter(target: &mut Scene, size: (u32, u32), h: &mut Hub) {
    if !crate::settings::show_fps_display() {
        return;
    }
    if h.overlay.visible() && !crate::settings::stats_beside() {
        return;
    }
    h.overlay.paint_fps_counter(target, size, h.pointer);
}

/// lazer: `MenuCursorContainer` is over every overlay and tooltip. The screens' pixels start at the frame rectangle's corner when the
/// overlays are drawn over the whole window.
fn paint_cursor(target: &mut Scene, split: bool) {
    let offset = if split { osu_render::view_state().view.map_or([0.0, 0.0], |v| [v[0], v[1]]) } else { [0.0, 0.0] };
    crate::menu_cursor::paint(target, offset);
}

static FIRST_FRAME_DONE: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// The first menu frame is on the GPU: `startup_lap` stops printing.
pub fn first_frame_done() {
    FIRST_FRAME_DONE.store(true, std::sync::atomic::Ordering::Relaxed);
}

/// Blocks a background thread until the first menu frame is on the screen (or `max` has passed, for a run that never gets one):
/// the scans and raters of the start-up wait their turn, so they do not take the disk and the cores from the window's first frame.
pub fn wait_first_frame(max: std::time::Duration) {
    let t = Instant::now();
    while !FIRST_FRAME_DONE.load(std::sync::atomic::Ordering::Relaxed) && t.elapsed() < max {
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
}

/// A `startup:` line for a step that takes 1 ms or more before the first menu frame has been presented; restarts the lap timer.
/// Once the first frame is out every lap is a no-op (the flag never clears again), so it does not even read the clock:
/// `paint_host` laps several steps per frame, and the reads were pure cost in steady play.
pub fn startup_lap(what: &str, t: &mut Instant) {
    if FIRST_FRAME_DONE.load(std::sync::atomic::Ordering::Relaxed) {
        return;
    }
    let ms = t.elapsed().as_secs_f64() * 1000.0;
    if ms >= 1.0 {
        crate::say!("startup: {what} {ms:.1} ms (at {:.0} ms)", since_start_ms());
    }
    *t = Instant::now();
}

/// Prints a `startup:` line for the scope it lives in (see `startup_lap`).
pub struct StartupScope(String, Instant);

impl Drop for StartupScope {
    fn drop(&mut self) {
        startup_lap(&self.0, &mut self.1);
    }
}

/// `StartupScope` for an event handler of the window loop; costs nothing once the first frame is out.
pub fn startup_scope(what: impl FnOnce() -> String) -> Option<StartupScope> {
    (!FIRST_FRAME_DONE.load(std::sync::atomic::Ordering::Relaxed)).then(|| StartupScope(what(), Instant::now()))
}

/// The settings panel and (when `toolbar`) the toolbar, built before any frame is presented so an idle menu never
/// pays for them. No-ops once built; a panel whose assets are not warm yet is built by its first open instead.
///
/// Also uploads the Triangles intro logo's two standalone pictures (1295x1295) here, not on the frame the logo first
/// draws (`LOGO_1`, about 2.09 s in), where their upload cost a 20-30 ms render submit in the idle probe. Their PNG
/// decode ran on the warm-up thread (`Assets::warm_intro_logos`); only the GPU upload (with its CPU mip levels) is here.
pub fn prebuild_overlays(size: (u32, u32), toolbar: bool, menu: Option<&crate::lazer_menu::LazerMenu>, host: Option<&mut Renderer>) {
    let mut t = Instant::now();
    crate::lazer_settings::prepare_panel(size);
    if toolbar {
        crate::lazer_toolbar::set_wanted(true, [size.0 as f32, size.1 as f32]);
    }
    startup_lap("attach: settings panel and toolbar built", &mut t);
    let intro_images = menu.map_or_else(Vec::new, |menu| menu.intro_prewarm_images());
    if !intro_images.is_empty()
        && let Some(host) = host
    {
        host.prewarm_ui_images(&intro_images);
        startup_lap("attach: intro logo pictures uploaded", &mut t);
    }
}

/// Like [`paint`], for screens owning the window's [`Renderer`]. Uploads no picture while the options panel is
/// closed and GPU timing has not toggled. Builds nothing: the settings panel is built at attach, before the
/// first frame (see `MenuApp::attach_inner`), not on a presented frame.
pub fn paint_host(scene: &mut Scene, host: &mut Renderer) {
    let mut t = Instant::now();
    let split = crate::scaling::overlays_unscaled();
    let size = if split { host.surface_size() } else { host.size() };
    crate::scaling::paint_preview(scene, host.surface_size());
    crate::scaling::paint_backdrop(scene, host.surface_size(), |px, w, h| host.create_picture(px, w, h));
    let target: &mut Scene = if split { scene.over_scene() } else { &mut *scene };
    crate::lazer_listing::paint(target, size);
    crate::lazer_profile::paint(target, size);
    startup_lap("paint_host: scaling preview, backdrop, listing", &mut t);
    crate::lazer_settings::paint(target, size);
    startup_lap("paint_host: settings paint", &mut t);
    crate::lazer_toolbar::paint(target, size);
    startup_lap("paint_host: toolbar paint", &mut t);
    crate::lazer_volume::paint(target, size);
    // the changelog panel draws under the update toasts, which take their clicks first (`updater::route`)
    crate::changelog::paint(target, size);
    crate::updater::paint(target, size);
    startup_lap("paint_host: volume, updater paint", &mut t);
    with(|h| {
        if !std::mem::take(&mut h.tablet_fed) {
            h.feed_tablet(crate::rawinput::qpc_now());
        }
    });
    with(|h| {
        let want = h.overlay.visible() || gpu_timing_env();
        if want != h.gpu_on {
            h.gpu_on = host.set_gpu_timing(want);
        }
        if h.options.visible() {
            h.options.paint(target, host, h.pointer);
        }
        if h.overlay.visible() {
            h.overlay.paint(target, size, h.pointer);
        }
        paint_fps_counter(target, size, h);
    });
    paint_cursor(target, split);
}

/// A window frame was rendered: its GPU time (about two frames old; `None` while not timed) goes to the overlay, and
/// the crash guard's marker goes once a frame really presents.
pub fn frame_rendered(s: &osu_render::FrameStats, r: &osu_render::Renderer) {
    with(|h| h.overlay.gpu(s.gpu_time.map(|d| d.as_secs_f64() * 1000.0)));
    crate::gpu_guard::frame_drawn(s, r);
}

/// The audio side for the overlay, once per frame by the screen that has an engine. Does nothing while the overlay
/// is hidden. `clock_ms` is the game clock (ms of music) read this frame.
pub fn feed_audio(audio: &AudioEngine, clock_ms: f64, rate: f64, playing: bool) {
    // stats() takes the engine lock and copies strings: only while the Bluetooth tip waits for a delay reading
    if crate::startup_tips::watching() {
        crate::startup_tips::observe_delay(audio.stats().output_delay_ms, playing);
    }
    crate::lazer_toolbar::play_samples(audio);
    crate::lazer_volume::play_samples(audio);
    crate::updater::play_samples(audio);
    crate::screenshot::play_samples(audio);
    crate::lazer_listing::play_samples(audio);
    crate::lazer_profile::play_samples(audio);
    with(|h| {
        // the settings overlay's hover, click and toggle sounds
        if let Some(l) = h.lazer_options.as_mut() {
            l.play_samples(audio);
        }
        if h.overlay.visible() {
            let a = audio.stats();
            h.overlay.audio(AudioSample { output_delay_ms: a.output_delay_ms, period_ms: a.period_ms, clock_ms, rate, playing, voices: Some(a.active_voices + a.active_loops), underruns: Some(a.underruns), exclusive: Some(a.output_path == osu_audio::OutputPath::WasapiExclusive), callback_duration: Some(a.callback_duration), missing_source_reads: Some(a.missing_source_reads) });
            // The breakdown scans histograms: only when the overlay is about to rebuild its lines.
            if h.overlay.hit_latency_due() {
                h.overlay.hit_latency(audio.hit_latency());
            }
        }
    });
}

impl Hub {
    fn feed_tablet(&mut self, frame_qpc: i64) {
        let now_s = self.tablet_epoch.elapsed().as_secs_f64();
        self.tablet.update(&crate::tablet_view::RING, frame_qpc, self.ticks_per_ms, now_s);
        if self.overlay.visible() {
            self.overlay.pen_rows(self.tablet.overlay_rows());
        }
    }
}

/// The frame read input at counter value `frame_qpc`: the pen reports stamped up to then are taken (once per frame;
/// without the call `paint` does it with its own time).
pub fn feed_tablet(frame_qpc: i64) {
    with(|h| {
        h.tablet_fed = true;
        h.feed_tablet(frame_qpc);
    });
}

/// The `tablet` object of the run file (the whole run so far).
pub fn tablet_json() -> serde_json::Value {
    with(|h| h.tablet.to_json())
}

/// A button was judged `ms` after the raw-input thread stamped it.
pub fn feed_input_delay(ms: f64) {
    with(|h| h.overlay.input_delay(ms));
}

/// The map's picture behind the play, if it has one and a play is up.
pub fn background() -> Option<osu_menu::Img> {
    with(|h| h.background)
}

pub fn set_background(img: Option<osu_menu::Img>) {
    with(|h| h.background = img);
}
