//! The stats overlay (Ctrl+F11) as lazer's FPS counter: `osu_lazer::fps_counter` on its own small tree, drawn in the bottom right corner
//! of the window with lazer's margin, font, colours and corner radius. osu-rs's own rows (frame times, audio and input delays) go in the
//! tooltip's two columns above the counter, shown only while the pointer is over the counter, as lazer shows its tooltip on hover.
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

/// The window moved to a display refreshing at `hz`.
pub fn set_monitor_hz(hz: f64) {
    MONITOR_MILLIHERTZ.store((hz * 1000.0).round().clamp(1000.0, 1_000_000.0) as u32, Ordering::Relaxed);
}

/// The rate lazer's frame limiter aims at (`ThrottledFrameClock.MaximumUpdateHz`; unlimited is the 1000 Hz input thread's).
pub fn aim_hz(limit: FrameLimit) -> f64 {
    match limit {
        FrameLimit::Unlimited => 1000.0,
        FrameLimit::Fps(n) => f64::from(n),
        FrameLimit::VSync => f64::from(MONITOR_MILLIHERTZ.load(Ordering::Relaxed)) / 1000.0,
    }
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
