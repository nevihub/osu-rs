//! Minimal uses lazer's bottom-right FPS counter and its hover tooltip.
//! Full uses the tooltip styling for the diagnostic rows beside the playfield.
//!
//! lazer: OsuGame.cs `fpsCounter` (Anchor and Origin BottomRight, Margin 5, in the scaled content)

use crate::settings::FrameLimit;
use osu_lazer::fps_counter::{FpsCounter, FpsFrame, FpsTooltip};
use osu_lazer::song_select::host::{scaling_content, set_scaling};
use osu_render::Scene;
use osu_ui::*;
use std::sync::atomic::{AtomicU32, Ordering};
use std::time::Instant;

/// The display's refresh in millihertz (VSync aims at it).
static MONITOR_MILLIHERTZ: AtomicU32 = AtomicU32::new(60_000);

static WINDOW_ACTIVE: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(true);

pub(crate) fn set_window_active(active: bool) {
    WINDOW_ACTIVE.store(active, Ordering::Relaxed);
}

/// The cap `limit` puts on the next frame. Pure drops to 60 Hz while its window is inactive.
/// lazer: GameThread.updateMaximumHz (`DEFAULT_INACTIVE_HZ`)
pub(crate) fn cap_hz(limit: FrameLimit) -> Option<f64> {
    if crate::edition::pure() && !WINDOW_ACTIVE.load(Ordering::Relaxed) { return Some(60.0); }
    limit.cap_at(monitor_hz())
}

/// The window moved to a display refreshing at `hz`.
pub fn set_monitor_hz(hz: f64) {
    let rate = if hz > 0.0 { (hz * 1000.0).round() as u32 } else { 60_000 };
    MONITOR_MILLIHERTZ.store(rate, Ordering::Relaxed);
}

pub fn monitor_hz() -> f64 {
    // lazer: DisplayMode.RefreshRate is a float before GameHost promotes it to double.
    f64::from((f64::from(MONITOR_MILLIHERTZ.load(Ordering::Relaxed)) / 1000.0) as f32)
}

pub(crate) fn refresh_monitor(w: &winit::window::Window) {
    let mhz = w.current_monitor().and_then(|m| m.refresh_rate_millihertz()).unwrap_or(60_000);
    set_monitor_hz(f64::from(mhz) / 1000.0);
}

/// The rate lazer's frame limiter aims at (`ThrottledFrameClock.MaximumUpdateHz`; unlimited is the 1000 Hz input thread's).
pub fn aim_hz(limit: FrameLimit) -> f64 {
    // lazer's VSync leaves the draw clock at 1000 Hz, and the counter aims at that. The extended edition aims at the refresh rate.
    if limit == FrameLimit::VSync && !crate::edition::pure() { monitor_hz() } else { cap_hz(limit).unwrap_or(1000.0) }
}

/// What the overlay measured over its window, for one frame of the counter.
#[derive(Clone, Copy, Debug)]
pub struct Measured {
    /// the frame interval of the latest frame (ms)
    pub frame_ms: f64,
    /// the frame rate over the window
    pub fps: f64,
}

pub struct FpsView {
    tree: Tree,
    emitter: Emitter,
    counter: FpsCounter,
    tooltip: FpsTooltip,
    content: NodeId,
    started: Instant,
    last_ms: Option<f64>,
    size: Vec2,
}

impl FpsView {
    /// Builds the counter for a window of `size`; `None` without lazer's fonts (the overlay then draws its plain read-out).
    pub fn build(size: (u32, u32)) -> Option<FpsView> {
        let assets = crate::skin::asset_dir()?;
        let fonts = match crate::lazer_select::read_fonts(&assets) {
            Ok(f) => f,
            Err(e) => {
                crate::diag_warn!("fps counter: {e}");
                return None;
            }
        };
        let size = v2(size.0 as f32, size.1 as f32);
        let mut tree = Tree::new();
        tree.set_fonts(fonts);
        let root = tree.root();
        tree.set_size(root, size);
        let content = scaling_content(&mut tree, root);
        // the counter in the corner and the tooltip's box above it
        let counter = FpsCounter::build(&mut tree, content);
        tree.set_anchor(counter.root, Anchor::BOTTOM_RIGHT);
        tree.set_origin(counter.root, Anchor::BOTTOM_RIGHT);
        tree.set_margin(counter.root, MarginPadding::all(5.0));
        let tooltip = FpsTooltip::build(&mut tree, content);
        tree.set_anchor(tooltip.root, Anchor::BOTTOM_RIGHT);
        tree.set_origin(tooltip.root, Anchor::BOTTOM_RIGHT);
        // Margin 5 around the counter, its box is 26 high: the tooltip sits 5 above that
        tree.set_margin(tooltip.root, MarginPadding { left: 0.0, top: 0.0, right: 5.0, bottom: 5.0 + 26.0 + 5.0 });
        Some(FpsView { tree, emitter: Emitter::new(), counter, tooltip, content, started: Instant::now(), last_ms: None, size })
    }

    /// Whether the window-pixel `pointer` is over the counter's box (last frame's layout).
    pub fn hovers(&self, pointer: [f32; 2]) -> bool {
        self.tree.contains(self.counter.root, v2(pointer[0], pointer[1]))
    }

    /// One frame: the counter's numbers, the tooltip's rows, and the drawing into `scene` (window pixels).
    pub fn paint(&mut self, scene: &mut Scene, window: (u32, u32), m: Measured, aim: f64, rows: &[(String, String)], pointer: [f32; 2]) {
        let size = v2(window.0 as f32, window.1 as f32);
        if size != self.size {
            self.size = size;
            let root = self.tree.root();
            self.tree.set_size(root, size);
            set_scaling(&mut self.tree, self.content, size);
        }
        let t = self.started.elapsed().as_secs_f64() * 1000.0;
        let dt = self.last_ms.map_or(0.0, |l| (t - l).max(0.0));
        self.last_ms = Some(t);
        self.tree.set_clock_time(ClockId(0), t);
        // lazer: FPSCounter.cs `IHasCustomTooltip`: the tooltip shows only while the counter is hovered (STRONG). The hit test uses
        // the last frame's layout.
        let hovered = self.hovers(pointer);
        self.tree.set_alpha(self.tooltip.root, if hovered { 1.0 } else { 0.0 });
        if hovered {
            self.tooltip.set_rows(&mut self.tree, rows);
        }
        self.counter.update(
            &mut self.tree,
            &FpsFrame { time: t, elapsed: dt, update_elapsed: m.frame_ms, draw_elapsed: m.frame_ms, draw_fps: m.fps, aim_draw_fps: aim, aim_update_fps: aim, hovered },
        );
        self.tree.update();
        if hovered {
            self.tooltip.fit_columns(&mut self.tree);
            self.tree.update();
        }
        scene.set_window_space(true);
        self.emitter.emit(&self.tree, scene, EmitOptions::default());
        scene.set_window_space(false);
    }
}

/// The detail rows of the stats overlay in lazer's FPS tooltip look (`FPSCounterTooltip`: Gray1 rounded box, SemiBold names, fixed
/// width numbers in two columns), always shown, placed and scaled by the caller. The tree is in window pixels, no screen scaling.
pub struct DetailsView {
    tree: Tree,
    emitter: Emitter,
    tooltip: FpsTooltip,
    /// the box's size at scale 1, as laid out for the rows last set
    natural: [f32; 2],
    last: Vec<(String, String)>,
    size: Vec2,
    /// the widest numbers column so far, in characters
    value_chars: usize,
}

/// The tooltip's numbers column is 190 wide for lazer's thread rates; osu-rs's values are shorter, so the column is as wide as the
/// longest value (a digit of the fixed-width font is about this wide at lazer's 16 px).
const VALUE_CHAR_W: f32 = 9.0;

impl DetailsView {
    /// `None` without lazer's fonts (the overlay then draws its plain rows).
    pub fn build(size: (u32, u32)) -> Option<DetailsView> {
        let assets = crate::skin::asset_dir()?;
        let fonts = match crate::lazer_select::read_fonts(&assets) {
            Ok(f) => f,
            Err(e) => {
                crate::diag_warn!("stats details: {e}");
                return None;
            }
        };
        let size = v2(size.0 as f32, size.1 as f32);
        let mut tree = Tree::new();
        tree.set_fonts(fonts);
        let root = tree.root();
        tree.set_size(root, size);
        let tooltip = FpsTooltip::build(&mut tree, root);
        // the box (the tooltip's first child) a little see-through, so play shows behind it; the text stays solid
        if let Some(&panel) = tree.node(tooltip.root).children.first() {
            tree.set_alpha(panel, 0.7);
        }
        Some(DetailsView { tree, emitter: Emitter::new(), tooltip, natural: [0.0, 0.0], last: Vec::new(), size, value_chars: 0 })
    }

    /// The box's size at scale 1 (as of the last `set_rows`).
    pub fn natural(&self) -> [f32; 2] {
        self.natural
    }

    /// Fills the rows (nothing is rebuilt while they equal the last ones) and measures the box.
    pub fn set_rows(&mut self, rows: &[(String, String)]) {
        if self.natural != [0.0, 0.0] && self.last == rows {
            return;
        }
        self.tooltip.set_rows(&mut self.tree, rows);
        self.last = rows.to_vec();
        // the numbers column only grows (at least 15 characters, "3.42 / 68.11 ms"), so the box keeps its size while values change
        let longest = rows.iter().map(|r| r.1.chars().count()).max().unwrap_or(0);
        self.value_chars = self.value_chars.max(longest).max(15);
        let value_chars = self.value_chars;
        // the tooltip's children: the box, the names flow, the numbers flow
        let kids = self.tree.node(self.tooltip.root).children.clone();
        if let Some(&numbers) = kids.get(2) {
            self.tree.set_width(numbers, value_chars as f32 * VALUE_CHAR_W);
        }
        self.tree.set_scale(self.tooltip.root, Vec2::ONE);
        self.tree.update();
        self.tooltip.fit_columns(&mut self.tree);
        self.tree.update();
        let d = self.tree.draw_size(self.tooltip.root);
        self.natural = [d.x, d.y];
    }

    /// Draws the box with its top left corner at `pos` (window pixels), `scale` times its natural size.
    pub fn paint(&mut self, scene: &mut Scene, window: (u32, u32), pos: [f32; 2], scale: f32) {
        let size = v2(window.0 as f32, window.1 as f32);
        if size != self.size {
            self.size = size;
            let root = self.tree.root();
            self.tree.set_size(root, size);
        }
        self.tree.set_position(self.tooltip.root, v2(pos[0], pos[1]));
        self.tree.set_scale(self.tooltip.root, Vec2::splat(scale));
        self.tree.update();
        scene.set_window_space(true);
        self.emitter.emit(&self.tree, scene, EmitOptions::default());
        scene.set_window_space(false);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_aim_follows_the_frame_limiter() {
        set_monitor_hz(144.0);
        assert_eq!(aim_hz(FrameLimit::Unlimited), 1000.0);
        assert_eq!(aim_hz(FrameLimit::Fps(240)), 240.0);
        assert_eq!(aim_hz(FrameLimit::VSync), 144.0);
    }
}
