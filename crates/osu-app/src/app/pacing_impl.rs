//! The play's frame pacing: when the next frame is drawn, occluded or not (see `crate::pacing`).

use super::*;
use winit::event_loop::ControlFlow;

/// Final spin of the frame-rate cap: the event loop sleeps until this long before the frame is due. winit's
/// `WaitUntil` on Windows waits on a high-resolution waitable timer, so a short margin is enough; a margin
/// longer than a frame (1.5 ms used to be, against 1 ms at a 1000 fps cap) spins the whole time and keeps a
/// core at 100 %. (A learned-overshoot Sunrise wait was measured against this and reverted: at the 1000 fps
/// cap its p99 frame interval was worse and its CPU no lower on this machine. A 450 us Windows margin was
/// also measured and reverted on 2026-12-13: 8 paired borderless DX12 rounds gave p99 1.70 vs 1.69 ms and
/// CPU 65.3 % vs 55.5 % of one core.)
const SPIN: Duration = Duration::from_micros(300);

fn spin_override() -> Option<Duration> {
    static OVERRIDE: std::sync::OnceLock<Option<Duration>> = std::sync::OnceLock::new();
    *OVERRIDE.get_or_init(|| {
        std::env::var("OSU_RS_SPIN_US")
            .ok()
            .and_then(|v| v.trim().parse::<u64>().ok())
            .map(|us| Duration::from_micros(us.min(1000)))
    })
}

fn spin_margin(cap: f64) -> Duration {
    if let Some(d) = spin_override() {
        return d;
    }
    // A zero margin also arms the strict dispatch timer on macOS. The ordinary
    // event-loop timer can oversleep by several frames even at a 120 Hz cap.
    if cfg!(target_os = "macos") || (cfg!(windows) && cap >= 1000.0) { Duration::ZERO } else { SPIN }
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

    /// Decides when the next frame is drawn. The event thread never sleeps inside a handler: with a frame-rate
    /// cap it waits in the event loop (`WaitUntil`, which any event cuts short) until just before the frame is
    /// due, spins up to 0.3 ms (taking in input the whole time) and then asks for the redraw. Occluded,
    /// nothing is drawn: a slow tick keeps the update running (judging by audio time) and the redraw is ready
    /// at once when the window is uncovered again.
    /// Returns `true` when the loop is going back to sleep (`WaitUntil` or occluded) without requesting a redraw.
    pub(crate) fn about_to_wait(&mut self, el: &ActiveEventLoop) -> bool {
        self.drain_input();
        if self.window.is_none() || crate::pacing::occluded_wait(el, &self.window, &mut self.occluded_tick, self.occluded) {
            return true;
        }
        if let Some(cap) = self.args.active_cap() {
            let now = Instant::now();
            let spin = spin_margin(cap);
            if self.next_frame > now + spin {
                #[cfg(target_os = "macos")]
                if spin.is_zero() {
                    wake_at(self.next_frame);
                }
                el.set_control_flow(ControlFlow::WaitUntil(self.next_frame - spin));
                return true;
            }
            while Instant::now() < self.next_frame {
                // The event loop cannot change modes here. Check only the producer's
                // queue until an event arrives, avoiding an atomic swap on every spin.
                if self.raw.as_ref().is_some_and(|raw| !raw.is_empty()) {
                    self.drain_input();
                }
                std::hint::spin_loop();
            }
        }
        el.set_control_flow(ControlFlow::Poll);
        if let Some(w) = &self.window { w.request_redraw(); }
        false
    }

}

#[test]
fn spin_margin_tracks_platform_and_cap() {
    let regular = if cfg!(target_os = "macos") { Duration::ZERO } else { SPIN };
    assert_eq!(spin_margin(120.0), regular);
    assert_eq!(spin_margin(480.0), regular);
    let margin = if cfg!(target_os = "macos") || cfg!(windows) { Duration::ZERO } else { SPIN };
    assert_eq!(spin_margin(1000.0), margin);
    assert_eq!(spin_margin(2000.0), margin);
}
