//! Whether the window can be seen at all, and the menu's pace cap.
//!
//! The window owner tracks visibility here (nothing is drawn while the window is minimised);
//! the menu's pace cap lives here so both screens ask one lock-free question.

use std::sync::Arc;
use std::time::{Duration, Instant};
use winit::event::WindowEvent;
use winit::event_loop::{ActiveEventLoop, ControlFlow};
use winit::window::Window;

/// The menu's per-frame pace cap from an explicit FPS cap and the cached monitor refresh rate (lock-free).
/// Without an explicit cap the menu paces at the monitor's refresh (clamped to [60, 240]) instead of burning a
/// core at twice the refresh; gameplay keeps its own cap (1000 fps, see `app`).
pub fn pace_cap_of(fps_cap: Option<f64>, monitor_hz: f64) -> Option<f64> {
    if fps_cap.is_some() {
        return fps_cap;
    }
    if crate::settings::frame_limit() == crate::settings::FrameLimit::VSync {
        return None;
    }
    Some(monitor_hz.clamp(60.0, 240.0))
}

/// How often an occluded window still ticks its update (judging sounds and clocks by audio time, the menu's
/// preview and workers): slow enough to sleep through, frequent enough that nothing time-based goes stale.
pub const OCCLUDED_TICK: Duration = Duration::from_millis(20);

/// The occluded wait both screens share: sleep until the next slow tick, then ask for one redraw (the update
/// running on it draws nothing; see `Visibility`). Returns whether the caller is done for this loop turn —
/// requesting the redraw and the sleep in the same turn would wake at once for the redraw and never sleep.
pub fn occluded_wait(el: &ActiveEventLoop, window: &Option<Arc<Window>>, tick: &mut Instant, occluded: bool) -> bool {
    if !occluded {
        return false;
    }
    let now = Instant::now();
    if now < *tick {
        el.set_control_flow(ControlFlow::WaitUntil(*tick));
        return true;
    }
    *tick = now + OCCLUDED_TICK;
    el.set_control_flow(ControlFlow::WaitUntil(*tick));
    if let Some(w) = window {
        w.request_redraw();
    }
    true
}

/// Whether the window can be seen: minimised, or hidden by the operating system (`WindowEvent::Occluded`).
/// While it is, nothing is drawn or presented; a play keeps judging by audio time on slow update ticks (see
/// `App::about_to_wait`), and the menu only ticks its updates.
///
/// winit 0.30 never sends `Occluded` on Windows, so there the minimised state comes from
/// `Window::is_minimized` or a zero inner size. A window covered by other windows keeps drawing.
/// shortcut: no cover detection (sampling with WindowFromPoint froze partly covered windows), upgrade when
/// winit reports `Occluded` on Windows.
#[derive(Clone, Debug, Default)]
pub struct Visibility {
    /// Reported by `WindowEvent::Occluded` (other platforms, and any future Windows support).
    event_occluded: bool,
    /// The window is minimised (`is_minimized`, or an inner size of zero while minimising).
    minimized: bool,
}

impl Visibility {
    /// Whether nothing can be seen of the window right now.
    pub fn occluded(&self) -> bool {
        self.event_occluded || self.minimized
    }

    /// Notes a window event. Returns whether the occluded answer changed.
    pub fn on_event(&mut self, event: &WindowEvent) -> bool {
        let was = self.occluded();
        match event {
            WindowEvent::Occluded(occluded) => self.event_occluded = *occluded,
            WindowEvent::Resized(size) => self.minimized = size.width == 0 || size.height == 0,
            _ => {}
        }
        self.noted(was)
    }

    /// Refreshes the minimised state from the window. Returns whether the occluded answer changed.
    pub fn refresh(&mut self, window: &Window) -> bool {
        let was = self.occluded();
        let size = window.inner_size();
        self.minimized = window.is_minimized() == Some(true) || size.width == 0 || size.height == 0;
        self.noted(was)
    }

    fn noted(&self, was: bool) -> bool {
        let changed = self.occluded() != was;
        if changed {
            crate::diag_warn!("window visibility: occluded={} (minimized={}, event={})", self.occluded(), self.minimized, self.event_occluded);
        }
        changed
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn visibility_follows_occluded_and_resize_events() {
        let mut v = Visibility::default();
        assert!(!v.occluded());
        assert!(v.on_event(&WindowEvent::Occluded(true)));
        assert!(v.occluded());
        assert!(v.on_event(&WindowEvent::Occluded(false)));
        assert!(!v.occluded());
        assert!(v.on_event(&WindowEvent::Resized(winit::dpi::PhysicalSize::new(0, 0))));
        assert!(v.occluded(), "a zero size is the minimised window");
        assert!(v.on_event(&WindowEvent::Resized(winit::dpi::PhysicalSize::new(800, 600))));
        assert!(!v.occluded());
    }

    #[test]
    fn the_menu_pace_cap_prefers_an_explicit_cap() {
        assert_eq!(pace_cap_of(Some(144.0), 60.0), Some(144.0));
        // No explicit cap: the monitor's refresh, clamped to [60, 240] (not twice the refresh).
        assert_eq!(pace_cap_of(None, 60.0), Some(60.0));
        assert_eq!(pace_cap_of(None, 144.0), Some(144.0));
        assert_eq!(pace_cap_of(None, 30.0), Some(60.0));
        assert_eq!(pace_cap_of(None, 280.0), Some(240.0));
    }
}
