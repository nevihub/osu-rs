//! What the screens share without owning each other: the pointer, the stats overlay, the options panel and the
//! settings. The window owner (`game`) feeds it events; each screen calls [`paint`] once before it renders, so the
//! overlay and the panel show on the menu and on a play alike.

use crate::options::Options;
use crate::overlay::StatsOverlay;
use crate::overlay::AudioSample;
use osu_audio::AudioEngine;
use osu_render::{Renderer, Scene};
use std::cell::RefCell;

pub struct Hub {
    /// The pointer in window pixels.
    pub pointer: [f32; 2],
    pub overlay: StatsOverlay,
    pub options: Options,
    /// The picture of the map that is being played (for a background dim below 100 %).
    pub background: Option<osu_menu::Img>,
    /// Whether GPU timing is switched on in the renderer (only while the overlay shows).
    pub gpu_on: bool,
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
    static HUB: RefCell<Hub> = RefCell::new(Hub { pointer: [-1.0, -1.0], overlay: StatsOverlay::default(), options: Options::default(), background: None, gpu_on: false });
}

/// Runs `f` on the hub (one per thread: the window thread uses it).
pub fn with<R>(f: impl FnOnce(&mut Hub) -> R) -> R {
    HUB.with(|h| f(&mut h.borrow_mut()))
}

/// The pointer in window pixels (`[-1, -1]` before it has moved over the window).
pub fn pointer() -> [f32; 2] {
    with(|h| h.pointer)
}

pub fn set_pointer(p: [f32; 2]) {
    with(|h| h.pointer = p);
}

/// Draws the options panel and the stats overlay on top of `scene`. Costs nothing but two flag checks while both are
/// hidden. Call it after the screen has built its scene and before `Renderer::render`.
pub fn paint(scene: &mut Scene, r: &mut Renderer) {
    with(|h| {
        let want = h.overlay.visible();
        if want != h.gpu_on {
            h.gpu_on = r.set_gpu_timing(want);
        }
        if h.options.visible() {
            h.options.paint(scene, r, h.pointer);
        }
        if h.overlay.visible() {
            let size = r.size();
            h.overlay.paint(scene, size);
        }
    });
}

/// The audio side for the overlay, once per frame by the screen that has an engine. Does nothing while the overlay
/// is hidden. `clock_ms` is the game clock (ms of music) read this frame.
/// The GPU time of the frame just rendered (about two frames old; `None` while not timed).
pub fn feed_gpu(t: Option<std::time::Duration>) {
    with(|h| h.overlay.gpu(t.map(|d| d.as_secs_f64() * 1000.0)));
}

pub fn feed_audio(audio: &AudioEngine, clock_ms: f64, rate: f64, playing: bool) {
    with(|h| {
        if h.overlay.visible() {
            let a = audio.stats();
            h.overlay.audio(AudioSample { output_delay_ms: a.output_delay_ms, period_ms: a.period_ms, clock_ms, rate, playing, voices: Some(a.active_voices + a.active_loops) });
            // The breakdown scans histograms: only when the overlay is about to rebuild its lines.
            if h.overlay.hit_latency_due() {
                h.overlay.hit_latency(audio.hit_latency());
            }
        }
    });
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
