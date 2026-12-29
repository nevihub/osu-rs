//! The play's frame pacing: when the next frame is drawn, occluded or not (see `crate::pacing`).

use super::*;
use crate::pacing::PlayWait;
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
    /// Use the remaining part of an adaptive wait after acquiring the image.
    /// Input can bring the deadline forward. Never extend the wait or yield
    /// to the event loop with an acquired image outstanding.
    pub(super) fn wait_after_acquire(&mut self, mut target: Instant) {
        #[cfg(windows)]
        if target.saturating_duration_since(Instant::now()) > Duration::from_micros(550)
            && let Some(raw) = &self.feed.raw
        {
            raw.wait_for_input(target);
        }
        while Instant::now() < target {
            if self.feed.raw.as_ref().is_some_and(|raw| !raw.is_empty()) {
                self.drain_input();
                if let Some(earlier) = self.pace.early_redraw.adaptive_target(Instant::now(), self.pace.next_frame, true) {
                    target = target.min(earlier);
                }
            }
            std::hint::spin_loop();
        }
    }

    /// `None`: no confirmed report rate, so the usual pacing decides.
    fn adaptive_frame(&mut self, el: &ActiveEventLoop) -> Option<PlayWait> {
        let start = Instant::now();
        let input_wait = crate::motion_early_redraw::input_wait_enabled();
        loop {
            let now = Instant::now();
            let target = self.pace.early_redraw.adaptive_target(now, self.pace.next_frame, input_wait)?;
            if now >= target {
                if !self.early_redraw_eligible(self.args.active_cap()) { return None; }
                el.set_control_flow(ControlFlow::Poll);
                return Some(PlayWait::DrawNow);
            }
            if now.duration_since(start) >= Duration::from_millis(1) {
                el.set_control_flow(ControlFlow::Poll);
                return Some(PlayWait::Sleep);
            }
            // Acquire even in a short wait so the swap chain can be ready
            // when motion arrives. Only wait_after_acquire decides whether
            // there is enough time left to sleep on the input event.
            if input_wait
                && self.pace.early_redraw.may_wait_for_report(target)
                && self.feed.raw.is_some()
            {
                el.set_control_flow(ControlFlow::Poll);
                self.frame_at(Some(target));
                return Some(PlayWait::Drawn);
            }
            if self.feed.raw.as_ref().is_some_and(|raw| !raw.is_empty()) { self.drain_input(); }
            std::hint::spin_loop();
        }
    }

    pub(super) fn disarm_motion_wake(&self) {
        if crate::motion_early_redraw::enabled() && let Some(raw) = self.feed.raw.as_ref() {
            raw.arm_motion_wake(false);
        }
    }

    pub(super) fn clear_early_redraw(&mut self) {
        self.pace.early_redraw.reset();
        self.disarm_motion_wake();
    }

    pub(super) fn early_redraw_eligible(&self, cap: Option<f64>) -> bool {
        if !crate::motion_early_redraw::enabled() {
            return false;
        }
        crate::motion_early_redraw::Eligibility {
            opt_in: true,
            focused: self.feed.sens.focused && self.window.as_ref().is_some_and(|w| w.has_focus()),
            occluded: self.pace.occluded,
            in_play: self.play,
            play_phase: self.screen == PlayPhase::Play,
            paused: self.pause.flow.paused(),
            resume_wait: self.pause.flow.waiting(),
            over_or_done: self.over || self.done,
            failed: self.fail_at.is_some() || self.judge.is_failed(),
            auto_or_replay: self.args.auto || self.watch.replay.is_some(),
            offscreen: self.args.offscreen(),
            practice_holding: self.entry.practice.holding,
            raw_relative: self.feed.raw.is_some() && self.feed.sens.relative,
            overlay_open: crate::updater::panel_visible()
                || crate::lazer_settings::is_open()
                || crate::hub::with(|h| h.options.is_open()),
            cap_hz: cap,
            lowest_latency: self.args.present_for(crate::settings::frame_limit()) == osu_render::PresentPreference::LowestLatency,
        }
        .allowed()
    }

    /// The window cannot be seen (the window owner tracks it, see [`crate::pacing::Visibility`]).
    pub(crate) fn set_occluded(&mut self, occluded: bool) {
        // The hidden ticks moved the frame deadline on a period each: shown again, the next frame is due now.
        if self.pace.occluded && !occluded {
            self.pace.next_frame = Instant::now();
        }
        if occluded {
            self.clear_early_redraw();
        }
        self.pace.occluded = occluded;
    }

    /// The event loop empties its message queue before it asks for a frame, and a fast mouse can keep that queue filled: then
    /// the cursor messages themselves let the frame through.
    pub(crate) fn frame_overdue(&self) -> bool {
        let period = self.args.active_cap().map_or(Duration::from_millis(1), |cap| Duration::from_secs_f64(1.0 / cap));
        !self.pace.occluded && self.pace.input.is_overdue(Instant::now(), period)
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
    pub(crate) fn about_to_wait(&mut self, el: &ActiveEventLoop) -> PlayWait {
        self.expire_window_click();
        self.drain_input();
        let update = self.tick_while_waiting();
        if self.window.is_none() || crate::pacing::occluded_wait(el, &self.window, &mut self.pace.occluded_tick, self.pace.occluded) {
            self.clear_early_redraw();
            return PlayWait::Sleep;
        }
        if let Some(cap) = self.args.active_cap() {
            let spin = spin_margin(cap);
            let period = Duration::from_secs_f64(1.0 / cap);
            let eligible = self.early_redraw_eligible(Some(cap));
            if eligible && crate::motion_early_redraw::adaptive() {
                if let Some(wait) = self.adaptive_frame(el) { return wait; }
            } else if eligible {
                for attempt in 0..2 {
                    let now = Instant::now();
                    match self.pace.early_redraw.decide(true, now, self.pace.next_frame, period, spin) {
                        crate::motion_early_redraw::PacingAction::Normal => break,
                        crate::motion_early_redraw::PacingAction::AlreadyRequested | crate::motion_early_redraw::PacingAction::RequestRedrawNow => {
                            self.disarm_motion_wake();
                            el.set_control_flow(ControlFlow::Poll);
                            return PlayWait::DrawNow;
                        }
                        crate::motion_early_redraw::PacingAction::WaitUntil { deadline, arm_motion_wake } => {
                            let need_retry = if arm_motion_wake
                                && attempt == 0
                                && let Some(raw) = self.feed.raw.as_ref()
                            {
                                raw.arm_motion_wake(true);
                                // Catch an event queued just before the wake was armed.
                                if !raw.is_empty() {
                                    raw.arm_motion_wake(false);
                                    true
                                } else {
                                    false
                                }
                            } else {
                                self.disarm_motion_wake();
                                false
                            };
                            if need_retry {
                                self.drain_input();
                                continue;
                            }
                            #[cfg(windows)]
                            crate::wake_clock::hold();
                            el.set_control_flow(ControlFlow::WaitUntil(deadline));
                            return PlayWait::Sleep;
                        }
                        crate::motion_early_redraw::PacingAction::SpinUntil { target, allow_early_break } => {
                            self.disarm_motion_wake();
                            while Instant::now() < target {
                                self.drain_input();
                                if allow_early_break
                                    && self.pace.early_redraw.can_break_spin(
                                        true,
                                        Instant::now(),
                                        self.pace.next_frame,
                                        period,
                                    )
                                {
                                    break;
                                }
                                std::hint::spin_loop();
                            }
                            self.pace.early_redraw.mark_redraw_requested();
                            el.set_control_flow(ControlFlow::Poll);
                            return PlayWait::DrawNow;
                        }
                    }
                }
            }
            if !eligible || !crate::motion_early_redraw::adaptive() {
                self.clear_early_redraw();
            }
            let follow = self.follows_input();
            let due = |app: &App| if follow { app.pace.input.target(Instant::now(), app.pace.next_frame, period) } else { app.pace.next_frame };
            let mut target = due(self);
            // Fresh input waits a fraction of a period at most: too short for a timer.
            let margin = if self.pace.input.is_fresh() { spin.max(FRESH_SPIN) } else { spin };
            if target > Instant::now() + margin {
                let wake = follow && self.feed.sens.relative;
                if let Some(raw) = self.feed.raw.as_ref() {
                    raw.wake_on_move(wake && !self.pace.input.is_fresh());
                    if wake && !raw.is_empty() {
                        // A report came just before: look again at once.
                        el.set_control_flow(ControlFlow::Poll);
                        return PlayWait::Sleep;
                    }
                }
                let wake_at_time = update.map_or(target - margin, |tick| tick.min(target - margin));
                #[cfg(target_os = "macos")]
                if spin.is_zero() {
                    wake_at(wake_at_time);
                }
                #[cfg(windows)]
                crate::wake_clock::hold();
                el.set_control_flow(ControlFlow::WaitUntil(wake_at_time));
                return PlayWait::Sleep;
            }
            #[cfg(windows)]
            let window_input = self.feed.raw.is_none() || !self.feed.sens.relative;
            while Instant::now() < target {
                #[cfg(windows)]
                if window_input && window_input_waiting() {
                    el.set_control_flow(ControlFlow::Poll);
                    return PlayWait::Sleep;
                }
                // The event loop cannot change modes here. Check only the producer's
                // queue until an event arrives, avoiding an atomic swap on every spin.
                if self.feed.raw.as_ref().is_some_and(|raw| !raw.is_empty()) {
                    self.drain_input();
                    target = target.min(due(self));
                }
                std::hint::spin_loop();
            }
        } else {
            self.clear_early_redraw();
        }
        el.set_control_flow(ControlFlow::Poll);
        // On Windows the caller draws at once: a requested redraw comes as `WM_PAINT`, which Windows hands out only when no
        // other message waits, so the messages of a fast mouse would hold the frame back.
        if !cfg!(windows) && let Some(w) = &self.window { w.request_redraw(); }
        PlayWait::DrawNow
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
