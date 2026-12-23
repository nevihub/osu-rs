//! Window visibility and the slow update tick shared by the menu and gameplay.

use std::sync::Arc;
use std::time::{Duration, Instant};
use winit::event::WindowEvent;
use winit::event_loop::{ActiveEventLoop, ControlFlow};
use winit::window::Window;

/// What the play asks of the event loop before it waits.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum PlayWait {
    /// The loop goes on: it sleeps until the time set, or looks again at once.
    Sleep,
    /// The frame is due. On Windows the caller draws it at once, elsewhere a redraw is requested.
    DrawNow,
    /// The play drew the frame itself: only what follows a frame is left to do.
    Drawn,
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

/// Raises the Windows system timer resolution to 1 ms for the lifetime of the game loop and restores it on drop.
///
/// lazer: osu-framework `Platform/Windows/TimePeriod.cs` + `WindowsGameHost.SetupForRun` (`new TimePeriod(1)`).
/// Without a 1 ms timer period, `WaitUntil` wakeups at a 1000 fps cap suffer larger scheduler overshoots.
pub struct WindowsTimerGuard {
    #[cfg(windows)]
    active: bool,
}

// lazer: osu-framework Platform/Windows/TimePeriod.cs
impl WindowsTimerGuard {
    pub fn acquire() -> Self {
        #[cfg(windows)]
        {
            // SAFETY: `timeBeginPeriod(1)` pairs with `timeEndPeriod(1)` in `Drop` when it returns TIMERR_NOERROR (0).
            let active = unsafe { windows::Win32::Media::timeBeginPeriod(1) } == 0;
            Self { active }
        }
        #[cfg(not(windows))]
        {
            Self {}
        }
    }
}

// lazer: osu-framework Platform/Windows/TimePeriod.cs
impl Drop for WindowsTimerGuard {
    fn drop(&mut self) {
        #[cfg(windows)]
        if self.active {
            // SAFETY: paired with the successful `timeBeginPeriod(1)` in `acquire`.
            unsafe {
                windows::Win32::Media::timeEndPeriod(1);
            }
        }
    }
}

/// Raises process scheduling priority while the game window is active and restores normal priority when unfocused.
///
/// lazer: osu-framework `Platform/Windows/WindowsGameHost.cs` `WindowsGameHost.setGamePriority`.
pub fn set_game_priority(active: bool) {
    #[cfg(windows)]
    {
        use windows::Win32::System::Threading::{GetCurrentProcess, HIGH_PRIORITY_CLASS, NORMAL_PRIORITY_CLASS, SetPriorityClass};
        let class = if active { HIGH_PRIORITY_CLASS } else { NORMAL_PRIORITY_CLASS };
        // SAFETY: `GetCurrentProcess()` returns a valid pseudo-handle; failure is non-critical and ignored.
        let _ = unsafe { SetPriorityClass(GetCurrentProcess(), class) };
    }
    #[cfg(not(windows))]
    {
        let _ = active;
    }
}
