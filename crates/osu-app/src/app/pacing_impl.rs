//! The play's frame pacing: when the next frame is drawn, occluded or not (see `crate::pacing`).

use super::*;
use winit::event_loop::ControlFlow;

/// Final spin for fresh input that must keep its distance from the last frame.
const FRESH_SPIN: Duration = Duration::from_micros(400);

fn spin_override() -> Option<Duration> {
    static OVERRIDE: std::sync::OnceLock<Option<Duration>> = std::sync::OnceLock::new();
    *OVERRIDE.get_or_init(|| {
        std::env::var("OSU_RS_SPIN_US")
            .ok()
            .and_then(|v| v.trim().parse::<u64>().ok())
            .map(|us| Duration::from_micros(us.min(1000)))
    })
}

/// Final spin of the frame-rate cap: the event loop sleeps until this long before the frame is due.
fn spin_margin(cap: f64) -> Duration {
    if let Some(d) = spin_override() {
        return d;
    }
    // On Windows a wait ends up to one clock tick late (see [`crate::wake_clock`]): the spin starts early enough to take that
    // in, and leaves half of a short period to the sleep.
    #[cfg(windows)]
    return crate::wake_clock::MARGIN.min(Duration::from_secs_f64(0.5 / cap));
    // A zero margin also arms the strict dispatch timer on macOS. The ordinary
    // event-loop timer can oversleep by several frames even at a 120 Hz cap.
    #[cfg(not(windows))]
    {
        let _ = cap;
        if cfg!(target_os = "macos") { Duration::ZERO } else { Duration::from_micros(300) }
    }
}

/// Window input waits in the message queue. A play that takes its input from the window must not spin past it.
#[cfg(windows)]
fn window_input_waiting() -> bool {
    use windows::Win32::UI::WindowsAndMessaging::{GetQueueStatus, QS_INPUT};
    // SAFETY: plain call on the calling thread's own queue. The high word holds the kinds of messages waiting now.
    unsafe { GetQueueStatus(QS_INPUT) >> 16 != 0 }
}

/// On macOS winit uses a CFRunLoopTimer. Its wakeups can land several frames
/// late. A strict one-shot on the main queue wakes the same loop
/// closer to the deadline. Keep WaitUntil as a fallback and let winit handle
/// input until the frame is due. No callback owns application state.
#[cfg(target_os = "macos")]
fn wake_at(deadline: Instant) {
    use dispatch2::{DispatchObject, DispatchQueue, DispatchRetained, DispatchSource, DispatchTime};
    extern "C" fn wake(_: *mut std::ffi::c_void) {}
    thread_local! {
        static TIMER: DispatchRetained<DispatchSource> = {
            let flags = dispatch2::dispatch_source_timer_flags_t::DISPATCH_TIMER_STRICT;
            // SAFETY: libdispatch's static timer type requires a zero handle and
            // a timer flag mask. The main queue and handler live for the process.
            let source = unsafe {
                DispatchSource::new(std::ptr::addr_of!(dispatch2::_dispatch_source_type_timer).cast_mut(),
                                    0, flags.0 as usize, Some(DispatchQueue::main()))
            };
            source.set_event_handler_f(wake);
            source.activate();
            source
        };
    }
    TIMER.with(|timer| {
        if let Ok(start) = DispatchTime::try_from(deadline.saturating_duration_since(Instant::now())) {
            timer.set_timer(start, u64::MAX, 0);
        }
    });
}

impl App {
    /// The window cannot be seen (the window owner tracks it, see [`crate::pacing::Visibility`]).
    pub(crate) fn set_occluded(&mut self, occluded: bool) {
        // The hidden ticks moved the frame deadline on a period each: shown again, the next frame is due now.
        if self.occluded && !occluded {
            self.next_frame = Instant::now();
        }
        self.occluded = occluded;
    }

    /// The event loop empties its message queue before it asks for a frame, and a fast mouse can keep that queue filled: then
    /// the cursor messages themselves let the frame through.
    pub(crate) fn frame_overdue(&self) -> bool {
        let period = self.args.active_cap().map_or(Duration::from_millis(1), |cap| Duration::from_secs_f64(1.0 / cap));
        !self.occluded && self.pacing.is_overdue(Instant::now(), period)
    }

    /// Whether frames follow the input inside the cap. VSync paces the frames itself: drawing early would only queue them.
    pub(super) fn follows_input(&self) -> bool {
        self.args.present_for(crate::settings::frame_limit()) == osu_render::PresentPreference::LowestLatency
    }

    /// Decides when the next frame is drawn. The event thread never sleeps inside a handler: with a frame-rate
    /// cap it waits in the event loop (`WaitUntil`, which any event cuts short) until just before the frame is
    /// due or input comes (see [`crate::input_pacing`]), spins the last stretch (taking in input the whole time) and then asks for the redraw. Occluded,
    /// nothing is drawn: a slow tick keeps the update running (judging by audio time) and the redraw is ready
    /// at once when the window is uncovered again.
    /// Returns `true` when the loop is going back to sleep (`WaitUntil` or occluded), `false` when the frame is due: on Windows
    /// the caller draws it, elsewhere a redraw is requested.
    pub(crate) fn about_to_wait(&mut self, el: &ActiveEventLoop) -> bool {
        self.drain_input();
        if self.window.is_none() || crate::pacing::occluded_wait(el, &self.window, &mut self.occluded_tick, self.occluded) {
            return true;
        }
        if let Some(cap) = self.args.active_cap() {
            let spin = spin_margin(cap);
            let period = Duration::from_secs_f64(1.0 / cap);
            let follow = self.follows_input();
            let due = |app: &App| if follow { app.pacing.target(Instant::now(), app.next_frame, period) } else { app.next_frame };
            let mut target = due(self);
            // Fresh input waits a fraction of a period at most: too short for a timer.
            let margin = if self.pacing.is_fresh() { spin.max(FRESH_SPIN) } else { spin };
            if target > Instant::now() + margin {
                let wake = follow && self.sens.relative;
                if let Some(raw) = self.raw.as_ref() {
                    raw.wake_on_move(wake && !self.pacing.is_fresh());
                    if wake && !raw.is_empty() {
                        // A report came just before: look again at once.
                        el.set_control_flow(ControlFlow::Poll);
                        return true;
                    }
                }
                #[cfg(target_os = "macos")]
                if spin.is_zero() {
                    wake_at(target);
                }
                #[cfg(windows)]
                crate::wake_clock::hold();
                el.set_control_flow(ControlFlow::WaitUntil(target - margin));
                return true;
            }
            #[cfg(windows)]
            let window_input = self.raw.is_none() || !self.sens.relative;
            while Instant::now() < target {
                #[cfg(windows)]
                if window_input && window_input_waiting() {
                    el.set_control_flow(ControlFlow::Poll);
                    return true;
                }
                // The event loop cannot change modes here. Check only the producer's
                // queue until an event arrives, avoiding an atomic swap on every spin.
                if self.raw.as_ref().is_some_and(|raw| !raw.is_empty()) {
                    self.drain_input();
                    target = target.min(due(self));
                }
                std::hint::spin_loop();
            }
        }
        el.set_control_flow(ControlFlow::Poll);
        // On Windows the caller draws at once: a requested redraw comes as `WM_PAINT`, which Windows hands out only when no
        // other message waits, so the messages of a fast mouse would hold the frame back.
        if !cfg!(windows) && let Some(w) = &self.window { w.request_redraw(); }
        false
    }

}

#[test]
fn spin_margin_tracks_platform_and_cap() {
    let us = Duration::from_micros;
    let want = if cfg!(windows) {
        [us(400), us(400), us(400), us(250)]
    } else if cfg!(target_os = "macos") {
        [Duration::ZERO; 4]
    } else {
        [us(300); 4]
    };
    assert_eq!([120.0, 480.0, 1000.0, 2000.0].map(spin_margin), want);
}
