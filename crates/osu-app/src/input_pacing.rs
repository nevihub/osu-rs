//! When a capped play draws its next frame: as soon as there is fresh input to show, at the cap's average rate.
//!
//! A plain cap draws at fixed times, so a cursor report or a press waits up to a whole period before a frame shows it
//! (half on average). Here fresh input draws at once and borrows the time from the frames after it; frames without input
//! pay it back. The rule knows nothing about the device: a mouse at 125 Hz or 8 kHz, a tablet's absolute reports and the
//! window's own cursor events all go through it.
//!
//! - Fresh input: draw now, but not sooner than [`MIN_GAP`] of a period after the last frame, nor more than [`LEAD`]
//!   periods ahead of the cap's own schedule.
//! - Nothing new: draw at the cap's schedule. Borrowed time is paid back by frames at most [`REPAY`] of a period apart, so
//!   a cursor that stops leaves no visible gap.
//! - Reports that come at a steady rate can be predicted, and the frames then keep step with them: the frames between two
//!   reports are spread evenly, and the one that would come just before a report waits for it, to show the new position
//!   instead of the old one.
//!
//! Pure arithmetic on times. `App::about_to_wait` does the waiting.

use std::time::{Duration, Instant};

/// Shortest distance between two frames, in periods.
const MIN_GAP: f64 = 0.4;
/// How far fresh input may run ahead of the cap's schedule, in periods.
const LEAD: f64 = 2.0;
/// Longest distance between frames without input while borrowed time is paid back, in periods.
const REPAY: f64 = 1.25;
/// Longest distance between frames in step with the reports, in periods: past it one more frame goes between two reports.
const STRETCH: f64 = 1.35;
/// How far keeping step may exceed the cap. A 1000 Hz mouse whose clock runs a little fast still gets a frame for each
/// report at a 1000 fps cap, instead of slipping slowly out of step, and a 133 Hz tablet gets two even frames a report at
/// a 240 fps cap (266 fps), instead of losing one of them now and then, which shows as a stutter.
const OVERRUN: f64 = 1.15;
/// How far keeping step may fall behind the cap before one more frame goes between two reports.
const SHORT: f64 = 1.03;
/// Longest wait for a report that is late by its usual jitter, in periods.
const SLACK: f64 = 0.3;
/// Longest report interval that counts as the cap's own rate, in periods.
const MATCHED: f64 = 1.03;
/// Longest distance between frames while a report at the cap's own rate is late, in periods.
const PATIENCE: f64 = 1.5;
/// How long the lead may hold back a report that comes at the cap's own rate, in periods.
const HELD: f64 = 0.15;
/// Report intervals looked at to predict the next report.
const INTERVALS: usize = 5;

#[derive(Clone, Copy, Debug, Default)]
pub struct InputPacing {
    last_frame: Option<Instant>,
    last_report: Option<Instant>,
    /// The latest report intervals in seconds, newest at `at - 1`.
    intervals: [f64; INTERVALS],
    at: usize,
    /// Input came since the last frame looked.
    fresh: bool,
    /// A button change must not be held for the next cursor report.
    button_pending: bool,
}

impl InputPacing {
    /// A cursor report the device sent at `stamp`.
    pub fn report(&mut self, stamp: Instant) {
        if let Some(last) = self.last_report {
            // Two reports read in one go (the window's events) carry no rate.
            let gap = stamp.saturating_duration_since(last).as_secs_f64();
            if gap < 20e-6 {
                self.fresh = true;
                return;
            }
            self.intervals[self.at % INTERVALS] = gap;
            self.at = self.at % INTERVALS + 1;
        }
        self.last_report = Some(stamp);
        self.fresh = true;
    }

    /// A press or release: worth a frame, no report rate.
    pub fn press(&mut self) {
        self.button_pending = true;
        self.fresh = true;
    }

    /// A frame starts.
    pub fn frame_entered(&mut self, now: Instant) {
        self.last_frame = Some(now);
    }

    /// More than half a period late: something other than this schedule holds the frame back.
    pub fn is_overdue(&self, now: Instant, period: Duration) -> bool {
        self.last_frame.is_some_and(|last| now.saturating_duration_since(last) > period.mul_f64(1.5))
    }

    /// The frame took all the input there was.
    pub fn input_taken(&mut self) {
        self.fresh = false;
        self.button_pending = false;
    }

    pub fn is_fresh(&self) -> bool {
        self.fresh
    }

    /// The report interval in seconds, how far single ones stray from it, and the last report, while the last intervals agree. The mean, as the
    /// jitter of the reports in between cancels out.
    fn steady(&self, now: Instant) -> Option<(f64, f64, Instant)> {
        let report = self.last_report?;
        let mean = self.intervals.iter().sum::<f64>() / INTERVALS as f64;
        let stray = self.intervals.iter().map(|i| (i - mean).abs()).fold(0.0, f64::max);
        // Once a report is overdue by half an interval the device has stopped: its rate says nothing about the frames to come.
        let live = now.saturating_duration_since(report).as_secs_f64() < mean * 1.5;
        (live && stray < mean * 0.25).then_some((mean, stray, report))
    }

    /// Frames from one report to the next when each report gets a frame, for a report interval of `m` periods.
    fn frames_per_report(m: f64) -> f64 {
        let under = m.floor().max(1.0);
        let fit = if m > under * SHORT && under + 1.0 <= m * OVERRUN { under + 1.0 } else { under };
        if m > fit * STRETCH { fit + 1.0 } else { fit }
    }

    /// The time the cap's schedule moves on for one frame: a period, or slightly less while frames keep step with reports
    /// that come slightly too fast for the cap (see [`OVERRUN`]).
    pub fn cost(&self, now: Instant, period: Duration) -> Duration {
        let Some((m, ..)) = self.steady(now) else { return period };
        let p = period.as_secs_f64();
        let step = if m * OVERRUN >= p {
            m / Self::frames_per_report(m / p)
        } else {
            (p / m).round() * m
        };
        if step < p && step * OVERRUN >= p { Duration::from_secs_f64(step) } else { period }
    }

    /// When to draw, seen from `now`. `next` is the cap's schedule. A time that has passed means now.
    pub fn target(&self, now: Instant, next: Instant, period: Duration) -> Instant {
        let Some(last) = self.last_frame else { return next };
        let p = period.as_secs_f64();
        let secs = Duration::from_secs_f64;
        let earliest = next.checked_sub(period.mul_f64(LEAD)).unwrap_or(last).max(last + secs(p * MIN_GAP)).min(next);
        let idle = next.min((last + secs(p * REPAY)).max(now));
        let Some((m, stray, report)) = self.steady(now) else {
            return if self.fresh { earliest } else { idle };
        };
        // Room for the report's own jitter; its arrival ends the wait, so this costs only when it does not come.
        let slack = (m * 0.1).min(p * 0.15).max(stray.min(p * SLACK));
        if m * OVERRUN >= p {
            // A frame for every report, and even steps between them.
            let per_report = Self::frames_per_report(m / p);
            let expected = report + secs(m);
            // Reports at the cap's own rate leave no spare frame to pay the lead back with.
            let matched = per_report == 1.0 && m <= p * MATCHED;
            if self.fresh {
                // The lead is used up, and frames would stay this far behind every report from here on. Fall back to the
                // next report instead, over two frames when one gap would be too long.
                if matched && !self.button_pending && earliest > report + secs(p * HELD) && earliest > last + secs(p * MIN_GAP) {
                    let stretched = last + secs(p * STRETCH);
                    return earliest.max(if expected <= stretched { expected + secs(slack) } else { stretched });
                }
                return earliest;
            }
            let step = m / per_report;
            let done = (last.saturating_duration_since(report).as_secs_f64() / step).round();
            let at = report + secs((done + 1.0) * step);
            if matched {
                // A frame just before a late report shows the pen where it was and costs the reports after it their place.
                return (expected + secs(slack)).max(last + secs(p * PATIENCE));
            }
            // The frame before the report is left out when the cap has no room for it.
            let full = step * OVERRUN < p && next > at + period;
            return if at + secs(step * 0.5) > expected || full { at.max(expected + secs(slack)) } else { at };
        }
        // More reports than frames: at the cap's rate, each frame right after a report.
        let due = if self.fresh { earliest } else { idle };
        let since = due.max(now).saturating_duration_since(report).as_secs_f64();
        let expected = report + secs((since / m).floor() * m + m + slack);
        if (!self.fresh || since > m * 0.5) && expected <= last + secs(p * STRETCH) { due.max(expected) } else { due }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Input-to-frame delays (ms, sorted), frame gaps (ms, sorted) and frames per second of a simulated play.
    struct Run {
        delay: Vec<f64>,
        gaps: Vec<f64>,
        fps: f64,
    }

    fn at(v: &[f64], q: f64) -> f64 {
        v[((v.len() - 1) as f64 * q) as usize]
    }

    /// Ten seconds at `cap` with a device at `hz` that jitters by up to `jitter` ms, moving during `moving` of each second.
    /// Waits end up to 60 us late and a frame takes `work` ms.
    fn simulate(cap: f64, hz: f64, jitter: f64, moving: f64, adaptive: bool) -> Run {
        simulate_late(cap, hz, jitter, moving, adaptive, 0.0, 0.0)
    }

    /// [`simulate`] with a share `late` of the reports up to `by` ms later than their jitter (USB polling, a busy driver).
    fn simulate_late(cap: f64, hz: f64, jitter: f64, moving: f64, adaptive: bool, late: f64, by: f64) -> Run {
        let mut seed = 0x2545_f491_4f6c_dd1du64;
        let mut rnd = move || {
            seed ^= seed << 13;
            seed ^= seed >> 7;
            seed ^= seed << 17;
            (seed >> 11) as f64 / (1u64 << 53) as f64
        };
        let work = 0.25;
        let t0 = Instant::now();
        let ms = |t: f64| t0 + Duration::from_secs_f64(t / 1000.0);
        let reports: Vec<f64> = (0..(hz * 10.0) as usize)
            .map(|i| 0.37 + i as f64 * 1000.0 / hz + (rnd() - 0.5) * 2.0 * jitter + if late > 0.0 && rnd() < late { rnd() * by } else { 0.0 })
            .filter(|t| (t / 1000.0).fract() < moving)
            .collect();
        let period = Duration::from_secs_f64(1.0 / cap);
        let mut pacing = InputPacing::default();
        let (mut now, mut next, mut read) = (0.0f64, t0, 0usize);
        let (mut delay, mut frames) = (Vec::new(), Vec::new());
        let mut waiting: Vec<f64> = Vec::new();
        while now < 10_000.0 {
            while read < reports.len() && reports[read] <= now {
                pacing.report(ms(reports[read]));
                waiting.push(reports[read]);
                read += 1;
            }
            let target = if adaptive { pacing.target(ms(now), next, period) } else { next };
            if ms(now) < target {
                let due = target.duration_since(t0).as_secs_f64() * 1000.0 + rnd() * 0.06;
                // a report ends the wait
                now = match reports.get(read) {
                    Some(&r) if adaptive && r + 0.02 < due => (r + 0.02).max(now),
                    _ => due.max(now + 1e-6),
                };
                continue;
            }
            pacing.frame_entered(ms(now));
            let cost = if adaptive { pacing.cost(ms(now), period) } else { period };
            let due = next + cost;
            next = if ms(now) >= due { ms(now) + cost } else { due };
            pacing.input_taken();
            delay.extend(waiting.drain(..).map(|r| now - r));
            frames.push(now);
            now += work;
        }
        let mut gaps: Vec<f64> = frames.windows(2).map(|w| w[1] - w[0]).collect();
        gaps.sort_unstable_by(f64::total_cmp);
        delay.sort_unstable_by(f64::total_cmp);
        Run { delay, gaps, fps: frames.len() as f64 / 10.0 }
    }

    #[test]
    fn fresh_input_is_shown_at_once_at_every_report_rate_without_beating_the_cap() {
        for cap in [240.0, 480.0, 1000.0, 1120.0] {
            let p = 1000.0 / cap;
            for hz in [125.0, 133.0, 200.0, 250.0, 300.0, 500.0, 999.5, 1000.0, 1000.6, 2000.0, 4000.0, 8000.0] {
                for moving in [1.0, 0.55] {
                    let plain = simulate(cap, hz, 0.04, moving, false);
                    let run = simulate(cap, hz, 0.04, moving, true);
                    let what = format!("cap {cap} reports {hz} moving {moving}");
                    eprintln!(
                        "{what}: delay p50 {:.3} p95 {:.3} max {:.3} (plain {:.3} {:.3} {:.3}), gap p99 {:.3} max {:.3}, fps {:.1}",
                        at(&run.delay, 0.5), at(&run.delay, 0.95), at(&run.delay, 1.0),
                        at(&plain.delay, 0.5), at(&plain.delay, 0.95), at(&plain.delay, 1.0),
                        at(&run.gaps, 0.99), at(&run.gaps, 1.0), run.fps
                    );
                    assert!(run.fps <= cap * 1.155 && run.fps >= cap.min(if hz > cap { cap } else { (cap / hz * OVERRUN).floor() * hz }) * 0.965, "{what}: {} fps", run.fps);
                    // Between 1.35 and 1.92 periods a report, now and then a report interval has no frame of its own inside.
                    let longest = if (STRETCH..2.0).contains(&(cap / hz)) { 2.0 } else { 1.6 };
                    assert!(at(&run.gaps, 1.0) <= p * longest + 0.15, "{what}: a gap of {} ms", at(&run.gaps, 1.0));
                    // Reports at or under the cap's rate are each drawn at once.
                    if hz <= cap * 1.001 {
                        assert!(at(&run.delay, 0.95) < (0.12 * p).max(0.15), "{what}: p95 {}", at(&run.delay, 0.95));
                    }
                    assert!(at(&run.delay, 0.95) <= at(&plain.delay, 0.95) + 0.1, "{what}: worse than a plain cap");
                }
            }
        }
    }

    /// A jittery report clock (a busy PC, a Bluetooth tablet) must not cost evenness: no more doubled frames than one in 200.
    #[test]
    fn jittery_reports_leave_the_frames_even() {
        for (cap, hz) in [(240.0f64, 125.0f64), (240.0, 133.0), (240.0, 1000.0), (480.0, 125.0), (1000.0, 125.0), (1000.0, 133.0), (1000.0, 1000.0)] {
            let p = 1000.0 / cap;
            let jitter = (100.0 / hz).min(0.5);
            let plain = simulate(cap, hz, jitter, 1.0, false);
            let run = simulate(cap, hz, jitter, 1.0, true);
            let what = format!("cap {cap} reports {hz} jitter {jitter}");
            eprintln!(
                "{what}: delay p50 {:.3} p95 {:.3} (plain {:.3} {:.3}), gap p99 {:.3} p99.5 {:.3} max {:.3}, fps {:.1}",
                at(&run.delay, 0.5), at(&run.delay, 0.95), at(&plain.delay, 0.5), at(&plain.delay, 0.95),
                at(&run.gaps, 0.99), at(&run.gaps, 0.995), at(&run.gaps, 1.0), run.fps
            );
            assert!(at(&run.gaps, 0.995) <= p * 1.5 + 0.1, "{what}: a gap of {} ms", at(&run.gaps, 0.995));
            // A plain cap out of step with the reports: up to a period, evenly spread.
            assert!(at(&run.delay, 0.5) <= p * 0.5 && at(&run.delay, 0.95) <= p * 0.95, "{what}: worse than a plain cap");
        }
    }

    /// OpenTabletDriver at 1000 Hz and a 1000 fps cap, with the report gaps of a real play (p99 1.09 to 1.15 ms): a late report
    /// used to bring an extra frame, and once those had used up the lead every report waited up to a period.
    #[test]
    fn late_reports_of_a_1000_hz_pen_do_not_hold_the_later_ones_back() {
        for hz in [999.9, 1000.0, 1000.1, 1000.6] {
            for (late, by) in [(0.01, 0.3), (0.03, 0.3), (0.01, 0.8)] {
                let run = simulate_late(1000.0, hz, 0.03, 1.0, true, late, by);
                let what = format!("reports {hz} late {late} by {by}");
                eprintln!(
                    "{what}: delay p50 {:.3} p95 {:.3} p99 {:.3} max {:.3}, gap p99 {:.3} p99.9 {:.3} max {:.3}, fps {:.1}",
                    at(&run.delay, 0.5), at(&run.delay, 0.95), at(&run.delay, 0.99), at(&run.delay, 1.0),
                    at(&run.gaps, 0.99), at(&run.gaps, 0.999), at(&run.gaps, 1.0), run.fps
                );
                assert!(at(&run.delay, 0.95) < 0.1 && at(&run.delay, 0.99) < 0.5, "{what}: reports wait");
                assert!(at(&run.gaps, 0.99) < 1.3 && at(&run.gaps, 1.0) < 1.6, "{what}: uneven frames");
                assert!(run.fps > 990.0 && run.fps < 1003.0, "{what}: {} fps", run.fps);
            }
        }
    }

    #[test]
    fn a_button_does_not_wait_for_the_next_pen_report_to_realign_frames() {
        let period = Duration::from_millis(1);
        let mut pacing = InputPacing::default();
        let start = Instant::now();
        let last = start + period * INTERVALS as u32;
        for i in 0..=INTERVALS as u32 {
            pacing.report(start + period * i);
        }
        pacing.frame_entered(last - Duration::from_micros(800));
        let next = last + Duration::from_micros(2250);
        let earliest = last + Duration::from_micros(250);
        assert!(pacing.target(last, next, period) > earliest);
        pacing.press();
        assert_eq!(pacing.target(last, next, period), earliest);
        pacing.input_taken();
        pacing.frame_entered(last + Duration::from_micros(200));
        pacing.report(last + period);
        assert!(pacing.target(last + period, next + period, period) > earliest + period);
    }

    /// The rate of reports that have stopped must not let the frames run past the cap from then on.
    #[test]
    fn a_cursor_that_stops_leaves_the_plain_cap() {
        let (t0, period) = (Instant::now(), Duration::from_secs_f64(1.0 / 240.0));
        let mut pacing = InputPacing::default();
        let report = |i: u32| t0 + Duration::from_secs_f64(f64::from(i) / 133.0);
        (0..=INTERVALS as u32).for_each(|i| pacing.report(report(i)));
        let last = report(INTERVALS as u32);
        assert!(pacing.cost(last, period) < period, "in step with the tablet");
        assert_eq!(pacing.cost(last + Duration::from_millis(20), period), period, "after it stopped");
    }

    #[test]
    fn a_play_without_input_keeps_the_plain_cap() {
        let run = simulate(1000.0, 0.0, 0.0, 0.0, true);
        assert!((run.fps - 1000.0).abs() < 1.0 && at(&run.gaps, 1.0) < 1.1, "{} fps, longest gap {}", run.fps, at(&run.gaps, 1.0));
    }
}
