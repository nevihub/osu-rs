//! Experimental Windows early-redraw pacing for fresh raw mouse motion in focused active normal gameplay at 1000 FPS.
//!
//! Opt in with `OSU_EXPERIMENTAL_MOTION_EARLY_REDRAW=1`, `adaptive` or `adaptive-wait` (off by default).
//!
//! Why: at a 1000 FPS cap, `App::about_to_wait` normally waits until `next_frame` even when a fresh raw mouse move
//! has already been dequeued, and movement-only raw input reports do not wake the event loop. When enabled, this
//! module coalesces movement wakeups to at most one wakeup per sleep interval (preventing 8 kHz event storms) and
//! lets a fresh raw move pull the next frame forward by at most `MAX_DEBT` (1 ms = 1 frame period) while respecting
//! `MIN_EARLY_INTERVAL` (0.25 ms) and the existing `schedule_next_frame` deadline, so long-term FPS remains capped
//! at 1000 FPS. The separate `adaptive` experiment only activates for sustained near-1 kHz input,
//! with a two-period lead limit and 825 µs minimum spacing. `adaptive-wait`
//! sleeps on the input thread's notification. If the spacing floor holds
//! fresh input back, it allows a 400 µs recovery interval (250 µs for
//! the first report after a pause in a recently confirmed stream).
//! If motion stops, it gives back any remaining lead over several frames.

use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

/// Process opt-in environment variable (Windows only).
pub const ENV_VAR: &str = "OSU_EXPERIMENTAL_MOTION_EARLY_REDRAW";

/// Only 1000 FPS LowestLatency gameplay is eligible.
pub const TARGET_FPS: f64 = 1000.0;

/// Maximum time an early redraw may borrow ahead of `next_frame` (1 frame period at 1000 FPS).
pub const MAX_DEBT: Duration = Duration::from_micros(1000);

/// Minimum spacing from the previous frame's entry before an early redraw may fire.
pub const MIN_EARLY_INTERVAL: Duration = Duration::from_micros(250);

/// Past this point a 1 kHz report is overdue. The remaining frames only
/// return borrowed time and should not hold a new image while waiting.
const REPORT_WINDOW: Duration = Duration::from_micros(1400);

/// Process-only Windows experiments. Other platforms retain normal pacing.
fn mode() -> u8 {
    #[cfg(windows)]
    {
        static MODE: std::sync::OnceLock<u8> = std::sync::OnceLock::new();
        *MODE.get_or_init(|| match std::env::var(ENV_VAR).as_deref() {
            Ok("1") => 1,
            Ok("adaptive") => 2,
            Ok("adaptive-wait") => 3,
            _ => 0,
        })
    }
    #[cfg(not(windows))]
    {
        0
    }
}

pub fn enabled() -> bool { mode() != 0 }
pub fn adaptive() -> bool { matches!(mode(), 2 | 3) }
pub fn input_wait_enabled() -> bool { mode() == 3 }

/// True only when the active frame cap is 1000 FPS in LowestLatency mode (excludes VSync, VRR, Unlimited, and other caps).
pub fn is_target_cap(cap: f64, lowest_latency: bool) -> bool {
    lowest_latency && cap.is_finite() && (cap - TARGET_FPS).abs() < 0.5
}

/// A millisecond timeout can round up to a whole scheduler tick when the
/// mouse stops. Race an auto-reset input event against a high-resolution
/// timer instead. If unavailable, keep the existing short polling loop.
#[cfg(windows)]
mod input_wait {
    use super::*;
    use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
    use windows::Win32::Foundation::HANDLE;
    use windows::Win32::Media::{timeBeginPeriod, timeEndPeriod};
    use windows::Win32::System::Threading::{
        CreateEventW, CreateWaitableTimerExW, SetEvent, SetWaitableTimer, WaitForMultipleObjects,
        CREATE_WAITABLE_TIMER_HIGH_RESOLUTION, TIMER_ALL_ACCESS,
    };

    pub(super) struct InputWait {
        event: OwnedHandle,
        timer: OwnedHandle,
        waiting: AtomicBool,
    }

    impl Drop for InputWait {
        fn drop(&mut self) {
            // SAFETY: creation succeeded with exactly one matching request.
            unsafe { timeEndPeriod(1); }
        }
    }

    impl InputWait {
        pub(super) fn new() -> Option<Self> {
            // SAFETY: unnamed objects with default security. Transfer each
            // successful handle to its sole owner before the next fallible call.
            unsafe {
                let timer = CreateWaitableTimerExW(None, None, CREATE_WAITABLE_TIMER_HIGH_RESOLUTION, TIMER_ALL_ACCESS.0).ok()?;
                let timer = OwnedHandle::from_raw_handle(timer.0);
                let event = OwnedHandle::from_raw_handle(CreateEventW(None, false, false, None).ok()?.0);
                // Keep the backup wait from rounding up to a full system tick
                // when a stream ends. Only requested by the adaptive experiment.
                if timeBeginPeriod(1) != 0 { return None; }
                Some(Self { event, timer, waiting: AtomicBool::new(false) })
            }
        }

        pub(super) fn until(&self, target: Instant, empty: impl FnOnce() -> bool) {
            // Leave room for timer dispatch and spin the final fraction if
            // input stops. Negative due times are relative in 100 ns units.
            let remaining = target.saturating_duration_since(Instant::now());
            let ticks = remaining.saturating_sub(Duration::from_micros(360)).as_nanos() / 100;
            if ticks == 0 { return; }
            let timer = HANDLE(self.timer.as_raw_handle());
            let event = HANDLE(self.event.as_raw_handle());
            // SAFETY: the handles are live throughout the wait. Only the game
            // thread rearms the one-shot timer. No callback or context escapes.
            unsafe {
                if SetWaitableTimer(timer, &-(ticks as i64), 0, None, None, false).is_err() { return; }
                // Arm before checking the queue. A racing report either
                // prevents sleep or leaves the auto-reset event signalled.
                self.waiting.store(true, Ordering::SeqCst);
                if empty() {
                    WaitForMultipleObjects(&[event, timer], false, 1);
                }
                self.waiting.store(false, Ordering::SeqCst);
            }
        }

        pub(super) fn notify(&self) {
            if self.waiting.swap(false, Ordering::SeqCst) {
                // SAFETY: the input thread shares ownership via the raw queue.
                let _ = unsafe { SetEvent(HANDLE(self.event.as_raw_handle())) };
            }
        }
    }
}

/// One-shot atomic wakeup latch shared between the game thread and the raw input thread.
///
/// The game thread arms the latch right before sleeping in `WaitUntil` and verifies the queue is empty afterwards
/// (Dekker protocol). The raw input thread atomically takes (`swap(false, SeqCst)`) the latch after pushing a
/// movement-only report, guaranteeing at most one wakeup per sleep interval even under an 8 kHz mouse flood.
/// Button/key events never wait on this latch; they wake immediately and disarm it.
#[derive(Default)]
#[cfg_attr(not(windows), allow(dead_code))]
pub struct MotionWakeLatch {
    armed: AtomicBool,
    #[cfg(windows)]
    input_wait: std::sync::OnceLock<Option<input_wait::InputWait>>,
}

#[cfg_attr(not(windows), allow(dead_code))]
impl MotionWakeLatch {
    #[cfg(windows)]
    pub fn wait_for_input(&self, target: Instant, empty: impl FnOnce() -> bool) {
        if let Some(wait) = self.input_wait.get_or_init(input_wait::InputWait::new) {
            wait.until(target, empty);
        }
    }

    #[cfg(windows)]
    pub fn notify_input(&self) {
        if let Some(Some(wait)) = self.input_wait.get() {
            wait.notify();
        }
    }

    /// Arms or disarms the latch from the game thread.
    pub fn set_armed(&self, armed: bool) {
        self.armed.store(armed, Ordering::SeqCst);
    }

    /// Disarms the latch (e.g. when a button event already triggered a wakeup or when detaching).
    pub fn disarm(&self) {
        self.armed.store(false, Ordering::Release);
    }

    /// Atomically consumes an armed latch after pushing a raw motion event.
    /// Returns `true` at most once per arm, with `SeqCst` ordering against the game thread's post-arm queue check.
    pub fn take_for_motion(&self) -> bool {
        self.armed.swap(false, Ordering::SeqCst)
    }

    #[cfg(test)]
    pub fn is_armed(&self) -> bool {
        self.armed.load(Ordering::Acquire)
    }
}

/// Snapshot of gameplay state used to guard early redraw.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Eligibility {
    pub opt_in: bool,
    pub focused: bool,
    pub occluded: bool,
    pub in_play: bool,
    pub play_phase: bool,
    pub paused: bool,
    pub resume_wait: bool,
    pub over_or_done: bool,
    pub failed: bool,
    pub auto_or_replay: bool,
    pub offscreen: bool,
    pub practice_holding: bool,
    pub raw_relative: bool,
    pub overlay_open: bool,
    pub cap_hz: Option<f64>,
    pub lowest_latency: bool,
}

impl Eligibility {
    /// True only for opted-in, focused, visible, active normal gameplay at 1000 FPS LowestLatency with raw relative mouse.
    pub fn allowed(self) -> bool {
        self.opt_in
            && self.focused
            && !self.occluded
            && self.in_play
            && self.play_phase
            && !self.paused
            && !self.resume_wait
            && !self.over_or_done
            && !self.failed
            && !self.auto_or_replay
            && !self.offscreen
            && !self.practice_holding
            && self.raw_relative
            && !self.overlay_open
            && self.cap_hz.is_some_and(|cap| is_target_cap(cap, self.lowest_latency))
    }
}

/// Action returned by [`EarlyRedraw::decide`] for `App::about_to_wait`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PacingAction {
    /// Not eligible (or opt-in disabled): run the existing unmodified pacing path and keep motion wake disarmed.
    Normal,
    /// A redraw was already requested and `App::frame` has not entered yet; do not request a duplicate redraw.
    AlreadyRequested,
    /// Request a redraw immediately (`ControlFlow::Poll` + `window.request_redraw()`).
    RequestRedrawNow,
    /// Wait in the event loop until `deadline`. If `arm_motion_wake` is true, arm the wakeup latch and re-check the queue.
    WaitUntil { deadline: Instant, arm_motion_wake: bool },
    /// Spin until `target` while draining input; if `allow_early_break` is true, break early if fresh motion arrives
    /// and passes the debt/spacing floor.
    SpinUntil { target: Instant, allow_early_break: bool },
}

/// Per-play early-redraw state owned by `App`.
#[derive(Clone, Copy, Debug, Default)]
pub struct EarlyRedraw {
    last_report: Option<Instant>,
    last_confirmed_rate: Option<Instant>,
    resumed: bool,
    regular_intervals: u8,
    /// At least one eligible raw move was drained since the last frame's pre-render `drain_input()`.
    fresh_motion: bool,
    /// `window.request_redraw()` was issued by the early-redraw path and `App::frame()` has not entered yet.
    redraw_requested: bool,
    /// Timestamp of the last `App::frame()` entry, used to enforce `MIN_EARLY_INTERVAL`.
    last_frame_enter: Option<Instant>,
}

impl EarlyRedraw {
    pub fn observe_report(&mut self, stamp: Instant) {
        self.resumed = self.last_report.is_some_and(|last| stamp.saturating_duration_since(last) >= Duration::from_millis(8));
        let regular = self.last_report.is_some_and(|prev| {
            (Duration::from_micros(750)..=Duration::from_micros(1300)).contains(&stamp.saturating_duration_since(prev))
        });
        self.regular_intervals = if regular { self.regular_intervals.saturating_add(1) } else { 0 };
        if self.regular_intervals >= 3 {
            self.last_confirmed_rate = Some(stamp);
        }
        self.last_report = Some(stamp);
    }

    /// Only prepare an image for the next expected report. Once a burst has
    /// stopped, keep the image and timer out of the idle recovery intervals.
    pub fn may_wait_for_report(&self, target: Instant) -> bool {
        self.last_report.is_some_and(|stamp| target.saturating_duration_since(stamp) <= REPORT_WINDOW)
    }

    /// At sustained 1 kHz, wait briefly for the next report instead of submitting
    /// a stale frame just before it arrives. If frame and report periods match,
    /// an exhausted one-period allowance can preserve a late phase indefinitely.
    /// Allow one additional period during sustained motion, without advancing
    /// the scheduled deadlines or changing the long-run cap.
    pub fn adaptive_target(&self, now: Instant, next: Instant, input_wait: bool) -> Option<Instant> {
        let stamp = self.last_report?;
        // Recover immediately on a new burst, or ride through a brief
        // timing disturbance. Only three regular intervals confirm the rate.
        let reacquired = input_wait && self.last_confirmed_rate.is_some_and(|last| {
            let age = now.saturating_duration_since(last);
            age <= Duration::from_millis(4)
                || (age <= Duration::from_millis(100) && (self.regular_intervals > 0 || self.resumed))
        });
        if self.regular_intervals < 3 && !reacquired {
            return None;
        }
        let age = now.saturating_duration_since(stamp);
        if age > REPORT_WINDOW {
            // When a sustained burst stops, returning to the cap in one
            // frame can leave a 3 ms gap. Pay back 250 µs per idle frame
            // for at most eight frames. Never extend a scheduled deadline.
            if input_wait && !self.fresh_motion && self.regular_intervals >= 3
                && age <= Duration::from_millis(10)
                && let Some(last) = self.last_frame_enter
            {
                let recovery = last + Duration::from_micros(1250);
                if next > recovery {
                    return Some(recovery.max(next.checked_sub(2 * MAX_DEBT).unwrap_or(now)));
                }
            }
            return None;
        }
        // Waking already consumed part of the report budget. Draw fresh
        // motion immediately, subject to spacing and the usual debt floor.
        let target = match (input_wait, self.fresh_motion) {
            (true, true) => stamp,
            // Two empty frames can spend the entire lead and hold every
            // later 1 kHz report at the same late phase. Leave room for
            // the 1300 µs regular-report window and 50 µs of notification
            // time. A real report can interrupt this wait at any point.
            (true, false) => stamp + Duration::from_micros(1350),
            (false, true) => stamp + Duration::from_micros(60),
            (false, false) => stamp + Duration::from_micros(1250),
        };
        let spacing = self.last_frame_enter.map_or(now, |last| {
            let normal = last + Duration::from_micros(825);
            // A late frame can leave several subsequent reports waiting for
            // the spacing floor. Recover only when that wait would push frame
            // entry more than 150 µs past a fresh report's timestamp.
            if input_wait && self.fresh_motion && normal > stamp + Duration::from_micros(150) {
                // After a pause the preceding frame may be an idle redraw
                // immediately before the first report. Keep the usual debt
                // limit and restore the higher floor on the very next move.
                last + if self.resumed { MIN_EARLY_INTERVAL } else { Duration::from_micros(400) }
            } else {
                normal
            }
        });
        Some(target.max(spacing).max(next.checked_sub(2 * MAX_DEBT).unwrap_or(now)))
    }
    /// Records that `drain_input()` consumed a real raw motion event while `eligible` held.
    pub fn note_raw_motion(&mut self, eligible: bool) {
        if eligible {
            self.fresh_motion = true;
        }
    }

    /// Called at `App::frame()` entry: clears any pending redraw-requested guard and records entry time.
    pub fn on_frame_enter(&mut self, entered: Instant) {
        self.redraw_requested = false;
        self.last_frame_enter = Some(entered);
    }

    /// Called right after `App::frame()`'s pre-render `drain_input()`: every move drained so far will be
    /// rendered by this frame, so none remains unpresented.
    pub fn on_frame_input_consumed(&mut self) {
        self.fresh_motion = false;
        self.redraw_requested = false;
    }

    /// Clears transient motion/request state (on focus change, occlusion, or leaving eligible gameplay).
    /// Preserves `last_frame_enter` so rapid focus/pause toggles cannot defeat `MIN_EARLY_INTERVAL`.
    pub fn reset(&mut self) {
        self.last_report = None;
        self.last_confirmed_rate = None;
        self.resumed = false;
        self.regular_intervals = 0;
        self.fresh_motion = false;
        self.redraw_requested = false;
    }

    /// Marks that a redraw has been requested after a spin loop completes.
    pub fn mark_redraw_requested(&mut self) {
        self.fresh_motion = false;
        self.redraw_requested = true;
    }

    /// Earliest instant an early redraw may fire given `next_frame` and `period`, respecting both `MAX_DEBT`
    /// and `MIN_EARLY_INTERVAL`, and never exceeding `next_frame`.
    pub fn early_deadline(&self, now: Instant, next_frame: Instant, period: Duration) -> Instant {
        let debt_cap = period.min(MAX_DEBT);
        let debt_floor = next_frame.checked_sub(debt_cap).unwrap_or(now);
        let spacing_floor = self.last_frame_enter.map_or(now, |last| last + MIN_EARLY_INTERVAL);
        debt_floor.max(spacing_floor).min(next_frame)
    }

    /// Returns whether an active spin loop may break immediately for freshly drained motion.
    pub fn can_break_spin(&self, eligible: bool, now: Instant, next_frame: Instant, period: Duration) -> bool {
        eligible && self.fresh_motion && now >= self.early_deadline(now, next_frame, period)
    }

    /// Decides what `App::about_to_wait` should do for this loop turn.
    pub fn decide(
        &mut self,
        eligible: bool,
        now: Instant,
        next_frame: Instant,
        period: Duration,
        spin: Duration,
    ) -> PacingAction {
        if !eligible {
            self.reset();
            return PacingAction::Normal;
        }
        if self.redraw_requested {
            return PacingAction::AlreadyRequested;
        }
        if self.fresh_motion {
            let early = self.early_deadline(now, next_frame, period);
            if now >= early {
                self.fresh_motion = false;
                self.redraw_requested = true;
                return PacingAction::RequestRedrawNow;
            }
            if early > now + spin {
                return PacingAction::WaitUntil { deadline: early - spin, arm_motion_wake: false };
            }
            return PacingAction::SpinUntil { target: early, allow_early_break: false };
        }
        if next_frame > now + spin {
            let wake_until = next_frame - spin;
            let early = self.early_deadline(now, next_frame, period);
            let arm_motion_wake = early < wake_until;
            return PacingAction::WaitUntil { deadline: wake_until, arm_motion_wake };
        }
        PacingAction::SpinUntil { target: next_frame, allow_early_break: true }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn eligible_default() -> Eligibility {
        Eligibility {
            opt_in: true,
            focused: true,
            occluded: false,
            in_play: true,
            play_phase: true,
            paused: false,
            resume_wait: false,
            over_or_done: false,
            failed: false,
            auto_or_replay: false,
            offscreen: false,
            practice_holding: false,
            raw_relative: true,
            overlay_open: false,
            cap_hz: Some(1000.0),
            lowest_latency: true,
        }
    }

    const PERIOD: Duration = Duration::from_micros(1000);
    const SPIN: Duration = Duration::from_micros(300);

    #[test]
    fn adaptive_recovers_from_a_late_phase_without_accumulating_lead() {
        let mut state = EarlyRedraw::default();
        let start = Instant::now();
        let mut next = start + PERIOD + Duration::from_micros(420);
        state.on_frame_enter(start - Duration::from_micros(580));
        for i in 1..=3 { state.observe_report(start - (4 - i) * PERIOD); }
        for i in 0..1000 {
            let report = start + PERIOD * i;
            state.observe_report(report);
            state.note_raw_motion(true);
            let entry = state.adaptive_target(report, next, false).unwrap();
            assert!(entry + 2 * PERIOD >= next);
            assert!(entry >= state.last_frame_enter.unwrap() + Duration::from_micros(825));
            if i >= 2 { assert_eq!(entry, report + Duration::from_micros(60)); }
            state.on_frame_enter(entry);
            state.on_frame_input_consumed();
            next = (next + PERIOD).max(entry);
        }
        assert_eq!(next, start + 1001 * PERIOD + Duration::from_micros(420));
    }

    #[test]
    fn adaptive_requires_sustained_motion_and_expires_after_a_gap() {
        let mut state = EarlyRedraw::default();
        let mut t = Instant::now();
        for interval in [4, 4, 2, 2, 1, 1] {
            t += PERIOD * interval;
            state.observe_report(t);
            assert!(state.adaptive_target(t, t, false).is_none());
        }
        t += PERIOD;
        state.observe_report(t);
        state.note_raw_motion(true);
        assert_eq!(state.adaptive_target(t, t, false), Some(t + Duration::from_micros(60)));
        state.on_frame_enter(t);
        assert_eq!(state.adaptive_target(t, t, false), Some(t + Duration::from_micros(825)));
        assert_eq!(state.adaptive_target(t, t + 3 * PERIOD, false), Some(t + PERIOD));
        state.on_frame_input_consumed();
        assert_eq!(state.adaptive_target(t, t, false), Some(t + Duration::from_micros(1250)));
        assert!(state.adaptive_target(t + 2 * PERIOD, t, false).is_none());
        state.observe_report(t + 2 * PERIOD);
        assert!(state.adaptive_target(t + 2 * PERIOD, t, false).is_none());
        state.reset();
        assert!(state.adaptive_target(t, t, false).is_none());
    }

    #[test]
    fn waiting_draws_fresh_reports_without_borrowing_more_time() {
        let mut state = EarlyRedraw::default();
        let t = Instant::now() + 3 * PERIOD;
        for i in (0..=3).rev() {
            state.observe_report(t - i * PERIOD);
        }
        state.note_raw_motion(true);
        assert_eq!(state.adaptive_target(t, t, true), Some(t));
        assert_eq!(state.adaptive_target(t, t + 3 * PERIOD, true), Some(t + PERIOD));
        state.on_frame_enter(t);
        assert_eq!(state.adaptive_target(t, t, true), Some(t + Duration::from_micros(400)));
        assert_eq!(state.adaptive_target(t, t + 3 * PERIOD, true), Some(t + PERIOD));
        let mut on_time = state;
        on_time.on_frame_enter(t - Duration::from_micros(675));
        assert_eq!(on_time.adaptive_target(t, t, true), Some(t + Duration::from_micros(150)));
        state.on_frame_input_consumed();
        assert_eq!(state.adaptive_target(t, t, true), Some(t + Duration::from_micros(1350)));
        assert!(state.adaptive_target(t + 2 * PERIOD, t, true).is_none());
    }

    #[test]
    fn only_the_first_move_after_a_recent_burst_can_use_the_shortest_interval() {
        let mut state = EarlyRedraw::default();
        let start = Instant::now();
        for ms in [0, 1, 2, 3, 50] {
            state.observe_report(start + ms * PERIOD);
        }
        let t = start + 50 * PERIOD;
        state.on_frame_enter(t);
        state.note_raw_motion(true);
        assert_eq!(state.adaptive_target(t, t, true), Some(t + MIN_EARLY_INTERVAL));
        assert_eq!(state.adaptive_target(t, t + 3 * PERIOD, true), Some(t + PERIOD));
        assert_eq!(state.adaptive_target(t, t, false), None);
        state.on_frame_input_consumed();
        let second = t + PERIOD;
        state.observe_report(second);
        state.on_frame_enter(second);
        state.note_raw_motion(true);
        assert_eq!(state.adaptive_target(second, second, true), Some(second + Duration::from_micros(400)));
        state.observe_report(t + 101 * PERIOD);
        assert_eq!(state.adaptive_target(t + 101 * PERIOD, t, true), None);
    }

    #[test]
    fn late_reports_replace_the_timeout_instead_of_using_up_the_frame_lead() {
        // Two reports in one Windows burst arrived 1156 and 1218 µs
        // after their predecessors. Allow 25 µs for notification. If both
        // timeouts fire first, the cap holds back the rest of the burst.
        let mut state = EarlyRedraw::default();
        let us = Duration::from_micros;
        let t = Instant::now() + 3 * PERIOD;
        for i in (0..=3).rev() {
            state.observe_report(t - i * PERIOD);
        }
        let mut last_entry = t + us(25);
        state.on_frame_enter(last_entry);
        let mut next = t + us(1191);
        for i in 1..=40 {
            let stamp = t + i * PERIOD + match i { 1 => us(156), 16 => us(218), _ => Duration::ZERO };
            let seen = stamp + us(25);
            let timeout = state.adaptive_target(last_entry + us(350), next, true).unwrap();
            assert!(timeout > seen);
            state.observe_report(stamp);
            state.note_raw_motion(true);
            let ready = state.adaptive_target(seen, next, true).unwrap();
            assert!(ready <= stamp + us(150));
            assert!(ready + 2 * PERIOD >= next);
            last_entry = seen.max(ready);
            state.on_frame_enter(last_entry);
            state.on_frame_input_consumed();
            next += PERIOD;
        }
    }

    #[test]
    fn waiting_reserves_lead_only_for_a_frame_without_fresh_motion() {
        let mut state = EarlyRedraw::default();
        let us = Duration::from_micros;
        let t = Instant::now() + 3 * PERIOD;
        for i in (0..=3).rev() {
            state.observe_report(t - i * PERIOD);
        }
        state.on_frame_enter(t + us(25));
        state.on_frame_input_consumed();
        for scheduled in [1536, 2150, 2320, 2534] {
            assert_eq!(state.adaptive_target(t + us(300), t + us(scheduled), true), Some(t + us(1350)));
        }
        // The second delayed report in the Windows trace arrived 1122 µs
        // after the last. It should replace the fallback before it fires.
        let next = t + us(2534);
        assert_eq!(state.adaptive_target(t + us(1150), next, true), Some(t + us(1350)));
        for i in 1..=110 {
            let report = t + i * PERIOD + if i == 1 { us(122) } else { Duration::ZERO };
            state.observe_report(report);
            state.note_raw_motion(true);
            let scheduled = next + (i - 1) * PERIOD;
            let entry = state.adaptive_target(report, scheduled, true).unwrap();
            assert_eq!(entry, report);
            assert!(entry + 2 * PERIOD >= scheduled);
            state.on_frame_enter(entry);
            state.on_frame_input_consumed();
        }
    }

    #[test]
    fn waiting_repays_a_full_lead_after_a_stop_without_moving_the_cap() {
        let mut state = EarlyRedraw::default();
        let start = Instant::now() + 3 * PERIOD;
        for i in (0..=3).rev() {
            state.observe_report(start - i * PERIOD);
        }
        state.on_frame_enter(start);
        state.on_frame_input_consumed();
        let mut next = start + 3 * PERIOD;
        let mut last = start;
        let mut now = start + Duration::from_micros(1450);
        // A late timer wake should not force the full 3 ms stop gap.
        assert_eq!(state.adaptive_target(now, next, false), None);
        for _ in 0..7 {
            let target = state.adaptive_target(now, next, true).unwrap();
            assert_eq!(target, last + Duration::from_micros(1250));
            if last > start {
                assert!(!state.may_wait_for_report(target));
            }
            assert!(target + 2 * PERIOD >= next);
            last = target.max(now);
            state.on_frame_enter(last);
            state.on_frame_input_consumed();
            next += PERIOD;
            now = last + Duration::from_micros(250);
        }
        assert_eq!(next - last, Duration::from_micros(1050));
        assert_eq!(state.adaptive_target(now, next, true), None);
        assert_eq!(state.adaptive_target(start + 11 * PERIOD, next + 2 * PERIOD, true), None);
    }

    #[test]
    fn image_preparation_ends_with_the_report_window_and_restarts_on_motion() {
        let mut state = EarlyRedraw::default();
        let stamp = Instant::now();
        assert!(!state.may_wait_for_report(stamp));
        state.observe_report(stamp);
        assert!(state.may_wait_for_report(stamp + REPORT_WINDOW));
        assert!(!state.may_wait_for_report(stamp + REPORT_WINDOW + Duration::from_micros(1)));
        let resumed = stamp + 50 * PERIOD;
        assert!(!state.may_wait_for_report(resumed));
        state.observe_report(resumed);
        assert!(state.may_wait_for_report(resumed + Duration::from_micros(1350)));
        state.reset();
        assert!(!state.may_wait_for_report(resumed));
    }

    #[test]
    fn fresh_input_interrupts_idle_recovery_and_a_reset_cancels_it() {
        let mut state = EarlyRedraw::default();
        let t = Instant::now() + 3 * PERIOD;
        for i in (0..=3).rev() {
            state.observe_report(t - i * PERIOD);
        }
        state.on_frame_enter(t + Duration::from_micros(1150));
        state.on_frame_input_consumed();
        let report = t + 2 * PERIOD;
        let next = t + 3 * PERIOD;
        assert_eq!(state.adaptive_target(report, next, true), Some(t + Duration::from_micros(2400)));
        let mut reset = state;
        reset.reset();
        assert_eq!(reset.adaptive_target(report, next, true), None);
        state.observe_report(report);
        state.note_raw_motion(true);
        assert_eq!(state.adaptive_target(report, next, true), Some(report));
        state.on_frame_enter(report);
        state.on_frame_input_consumed();
        assert_eq!(state.adaptive_target(report + 2 * PERIOD, next + 3 * PERIOD, true), None);
    }

    #[test]
    fn waiting_reacquires_only_a_recently_confirmed_rate() {
        let mut state = EarlyRedraw::default();
        let start = Instant::now();
        for ms in [0, 1, 2, 3, 50] {
            state.observe_report(start + ms * PERIOD);
        }
        let t = start + 50 * PERIOD;
        let mut delayed = EarlyRedraw::default();
        for ms in [0, 1, 2, 3, 5] {
            delayed.observe_report(start + ms * PERIOD);
        }
        let late = start + 5 * PERIOD;
        assert!(delayed.adaptive_target(late, late, true).is_some());
        delayed.observe_report(late + 3 * PERIOD);
        assert!(delayed.adaptive_target(late + 3 * PERIOD, late, true).is_none());
        assert!(state.adaptive_target(t, t, true).is_some());
        state.observe_report(t + PERIOD);
        assert!(state.adaptive_target(t + PERIOD, t, true).is_some());
        assert!(state.adaptive_target(t + PERIOD, t, false).is_none());
        let mut reset = state;
        reset.reset();
        reset.observe_report(t + 2 * PERIOD);
        reset.observe_report(t + 3 * PERIOD);
        assert!(reset.adaptive_target(t + 3 * PERIOD, t, true).is_none());
        for ms in [53, 55, 105, 106] {
            let now = start + ms * PERIOD;
            state.observe_report(now);
            assert!(state.adaptive_target(now, now, true).is_none());
        }
    }

    #[test]
    fn eligibility_requires_all_guards() {
        let base = eligible_default();
        assert!(base.allowed());

        let cases = [
            ("opt_in off", Eligibility { opt_in: false, ..base }),
            ("unfocused", Eligibility { focused: false, ..base }),
            ("occluded", Eligibility { occluded: true, ..base }),
            ("not in play", Eligibility { in_play: false, ..base }),
            ("not PlayPhase::Play", Eligibility { play_phase: false, ..base }),
            ("paused", Eligibility { paused: true, ..base }),
            ("resume_wait", Eligibility { resume_wait: true, ..base }),
            ("over_or_done", Eligibility { over_or_done: true, ..base }),
            ("failed", Eligibility { failed: true, ..base }),
            ("auto_or_replay", Eligibility { auto_or_replay: true, ..base }),
            ("offscreen", Eligibility { offscreen: true, ..base }),
            ("practice_holding", Eligibility { practice_holding: true, ..base }),
            ("raw_relative off", Eligibility { raw_relative: false, ..base }),
            ("overlay_open", Eligibility { overlay_open: true, ..base }),
            ("unlimited cap", Eligibility { cap_hz: None, ..base }),
            ("480 fps", Eligibility { cap_hz: Some(480.0), ..base }),
            ("1500 fps", Eligibility { cap_hz: Some(1500.0), ..base }),
            ("vsync at 1000 cap", Eligibility { lowest_latency: false, ..base }),
            ("nan cap", Eligibility { cap_hz: Some(f64::NAN), ..base }),
        ];
        for (name, c) in cases {
            assert!(!c.allowed(), "guard must reject: {name}");
        }
    }

    #[test]
    fn motion_wake_latch_coalesces_8khz_flood_to_single_wakeup() {
        let latch = MotionWakeLatch::default();
        assert!(!latch.take_for_motion(), "disarmed latch must not wake");

        latch.set_armed(true);
        assert!(latch.is_armed());
        let mut wakes = 0u32;
        for _ in 0..8_000 {
            if latch.take_for_motion() {
                wakes += 1;
            }
        }
        assert_eq!(wakes, 1, "8 kHz burst must coalesce to exactly one wakeup per sleep");
        assert!(!latch.is_armed());

        // Button wake disarms latch so a trailing move does not send a second wakeup.
        latch.set_armed(true);
        latch.disarm();
        assert!(!latch.take_for_motion());
    }

    #[test]
    fn fresh_motion_triggers_early_redraw_and_prevents_duplicate_requests() {
        let t0 = Instant::now();
        let mut er = EarlyRedraw::default();
        er.on_frame_enter(t0);
        er.on_frame_input_consumed();
        let next_frame = t0 + PERIOD;

        // Idle at +350 us: sleeps until next_frame - spin with motion wake armed.
        assert_eq!(
            er.decide(true, t0 + Duration::from_micros(350), next_frame, PERIOD, SPIN),
            PacingAction::WaitUntil { deadline: next_frame - SPIN, arm_motion_wake: true }
        );

        // Fresh raw motion arrives at +400 us: immediate early redraw.
        er.note_raw_motion(true);
        assert_eq!(
            er.decide(true, t0 + Duration::from_micros(400), next_frame, PERIOD, SPIN),
            PacingAction::RequestRedrawNow
        );

        // Another about_to_wait before RedrawRequested arrives must not duplicate request_redraw.
        er.note_raw_motion(true);
        assert_eq!(
            er.decide(true, t0 + Duration::from_micros(450), next_frame, PERIOD, SPIN),
            PacingAction::AlreadyRequested
        );

        // Frame enters and drains input: clears redraw_requested and fresh_motion.
        let t1 = t0 + Duration::from_micros(460);
        er.on_frame_enter(t1);
        er.on_frame_input_consumed();
        let next_frame = (next_frame + PERIOD).max(t1);
        assert_eq!(
            er.decide(true, t1 + Duration::from_micros(200), next_frame, PERIOD, SPIN),
            PacingAction::WaitUntil { deadline: next_frame - SPIN, arm_motion_wake: true }
        );
    }

    #[test]
    fn debt_cap_and_long_term_fps_hold_under_continuous_8khz_motion() {
        let t0 = Instant::now();
        let mut er = EarlyRedraw::default();
        let mut now = t0;
        let mut next_frame = t0;
        let mut frames = 0u32;
        let sim_duration = Duration::from_millis(200);
        let render_time = Duration::from_micros(200);
        let step = Duration::from_micros(125); // 8 kHz motion

        while now < t0 + sim_duration {
            // Simulate continuous 8 kHz motion.
            er.note_raw_motion(true);
            match er.decide(true, now, next_frame, PERIOD, SPIN) {
                PacingAction::RequestRedrawNow => {
                    let entered = now;
                    er.on_frame_enter(entered);
                    next_frame = (next_frame + PERIOD).max(entered);
                    er.on_frame_input_consumed();
                    frames += 1;
                    now += render_time;
                }
                PacingAction::SpinUntil { target, .. } => {
                    let entered = target.max(now);
                    er.mark_redraw_requested();
                    er.on_frame_enter(entered);
                    next_frame = (next_frame + PERIOD).max(entered);
                    er.on_frame_input_consumed();
                    frames += 1;
                    now = entered + render_time;
                }
                PacingAction::WaitUntil { deadline, arm_motion_wake } => {
                    assert!(!arm_motion_wake, "must not arm motion wake while already waiting out debt/spacing");
                    now = (now + step).min(deadline);
                }
                PacingAction::AlreadyRequested | PacingAction::Normal => unreachable!(),
            }
            // Debt never exceeds MAX_DEBT + PERIOD after frame entry.
            assert!(
                next_frame.saturating_duration_since(now) <= MAX_DEBT + PERIOD,
                "debt grew unbounded: {:?}",
                next_frame.saturating_duration_since(now)
            );
        }

        // In 200 ms at 1000 FPS, at most 202 frames (no runaway FPS).
        assert!((199..=202).contains(&frames), "expected ~200 frames in 200 ms, got {frames}");
    }

    #[test]
    fn min_early_interval_prevents_back_to_back_micro_frames() {
        let t0 = Instant::now();
        let mut er = EarlyRedraw::default();
        er.on_frame_enter(t0);
        er.on_frame_input_consumed();
        let next_frame = t0 + PERIOD;

        // Motion arrives only 100 us after frame entry (< MIN_EARLY_INTERVAL = 250 us).
        er.note_raw_motion(true);
        let now = t0 + Duration::from_micros(100);
        assert_eq!(
            er.decide(true, now, next_frame, PERIOD, SPIN),
            PacingAction::SpinUntil { target: t0 + MIN_EARLY_INTERVAL, allow_early_break: false }
        );
    }

    #[test]
    fn stale_motion_cleared_on_frame_drain_and_focus_or_ineligibility() {
        let t0 = Instant::now();
        let mut er = EarlyRedraw::default();
        er.on_frame_enter(t0);
        let next_frame = t0 + PERIOD;

        // Motion drained inside frame() is consumed by that frame and must not trigger an extra redraw after.
        er.note_raw_motion(true);
        er.on_frame_input_consumed();
        assert_eq!(
            er.decide(true, t0 + Duration::from_micros(400), next_frame, PERIOD, SPIN),
            PacingAction::WaitUntil { deadline: next_frame - SPIN, arm_motion_wake: true }
        );

        // Motion followed by focus loss / reset does not survive into resumed focus.
        er.note_raw_motion(true);
        er.reset();
        assert_eq!(
            er.decide(true, t0 + Duration::from_micros(450), next_frame, PERIOD, SPIN),
            PacingAction::WaitUntil { deadline: next_frame - SPIN, arm_motion_wake: true }
        );

        // Ineligible turn resets motion and falls back to Normal.
        er.note_raw_motion(true);
        assert_eq!(
            er.decide(false, t0 + Duration::from_micros(500), next_frame, PERIOD, SPIN),
            PacingAction::Normal
        );
        assert_eq!(
            er.decide(true, t0 + Duration::from_micros(550), next_frame, PERIOD, SPIN),
            PacingAction::WaitUntil { deadline: next_frame - SPIN, arm_motion_wake: true }
        );
    }

    #[test]
    fn spin_loop_breaks_early_when_fresh_motion_arrives_inside_spin_window() {
        let t0 = Instant::now();
        let mut er = EarlyRedraw::default();
        er.on_frame_enter(t0);
        er.on_frame_input_consumed();
        let next_frame = t0 + PERIOD;

        // Enter spin window at +750 us (250 us before next_frame).
        assert_eq!(
            er.decide(true, t0 + Duration::from_micros(750), next_frame, PERIOD, SPIN),
            PacingAction::SpinUntil { target: next_frame, allow_early_break: true }
        );
        assert!(!er.can_break_spin(true, t0 + Duration::from_micros(760), next_frame, PERIOD));

        // Fresh motion arrives at +780 us -> breaks spin immediately instead of waiting to +1000 us.
        er.note_raw_motion(true);
        assert!(er.can_break_spin(true, t0 + Duration::from_micros(780), next_frame, PERIOD));
        assert!(!er.can_break_spin(false, t0 + Duration::from_micros(780), next_frame, PERIOD));
    }
}
