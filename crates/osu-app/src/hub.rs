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
}

thread_local! {
    static HUB: RefCell<Hub> = RefCell::new(Hub { pointer: [-1.0, -1.0], overlay: StatsOverlay::default(), options: Options::default(), background: None });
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
pub fn feed_audio(audio: &AudioEngine, clock_ms: f64, rate: f64, playing: bool) {
    with(|h| {
        if h.overlay.visible() {
            let a = audio.stats();
            h.overlay.audio(AudioSample { output_delay_ms: a.output_delay_ms, period_ms: a.period_ms, clock_ms, rate, playing, voices: None });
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
