//! The live Pure playfield can update several times between displayed frames.
//! Keep deadlines on the song clock. A late draw must not move them or combine input
//! from distinct updates. Replays carry their own clock and never enter this path.
use super::*;
use crate::settings::FrameLimit;

/// lazer: osu.Framework/Threading/GameThread.cs GameThread.DEFAULT_INACTIVE_HZ.
/// A background window's threads, including the multi-threaded update thread, use this target
/// whatever the frame sync mode (GameThread.updateMaximumHz: `IsActive ? activeHz : inactiveHz`).
const INACTIVE_HZ: f64 = 60.0;

// lazer: osu.Framework/Platform/GameHost.cs GameHost.updateFrameSyncMode (multi-threaded).
pub(super) fn update_hz(limit: FrameLimit, hz: f64) -> f64 {
    let hz = if hz > 0.0 { hz } else { 60.0 };
    match limit {
        FrameLimit::VSync | FrameLimit::Limit2x => 4.0 * hz,
        FrameLimit::VSyncVRR => 4.0 * (hz * 0.985).min((hz - 2.0).max(0.0)),
        FrameLimit::Limit4x => 8.0 * hz,
        FrameLimit::Limit8x => 16.0 * hz,
        FrameLimit::Unlimited | FrameLimit::Fps(_) => 1000.0,
    }.clamp(1.0, 1000.0)
}

impl App {
    pub(super) fn acquire_for_play(&mut self) -> Result<osu_render::Frame, osu_render::RenderError> {
        #[cfg(windows)]
        if self.feed.raw.is_some() && self.live_step().is_some() {
            self.tick_focus_pause();
            self.drain_input();
            if let Some(deadline) = self.tick_while_waiting() {
                let mut waiter = std::mem::take(&mut self.pace.frame_waiter);
                let frame = waiter.acquire(self, |app| app.renderer.as_ref().unwrap(), deadline, |app| {
                    app.tick_focus_pause();
                    app.drain_input();
                    app.tick_while_waiting()
                });
                self.pace.frame_waiter = waiter;
                return frame;
            }
        }
        self.renderer.as_ref().unwrap().acquire()
    }

    pub(super) fn live_step(&self) -> Option<f64> {
        if !self.args.lazer_input_timing || !crate::edition::pure() || !self.play || self.over
            || self.screen != PlayPhase::Play || self.pause.flow.paused() || self.pause.flow.waiting()
            || self.entry.practice.holding || self.watch.replay.is_some() || self.fail_at.is_some()
            || !self.feed.feeder.fed_to().is_finite() || !self.rate.is_finite() || self.rate <= 0.0
        {
            return None;
        }
        let hz = if self.feed.sens.focused {
            update_hz(crate::settings::frame_limit(), crate::fps_view::monitor_hz())
        } else {
            INACTIVE_HZ
        };
        Some(1000.0 * self.rate / hz)
    }

    // An event exactly on the boundary joins the input batch that precedes that update.
    // When draining is complete the update itself can run (inclusive).
    pub(super) fn advance_live(&mut self, to: f64, step: f64, inclusive: bool) {
        // lazer: Player.updatePauseOnFocusLostState (the deferred pause retried on the update clock).
        // A focus-loss pause deferred out of a break or pause cooldown is still due while live updates
        // run during a draw or surface wait; it must precede the queued reports and updates here.
        self.tick_focus_pause();
        if self.live_step().is_none() {
            return;
        }
        let mut at = self.feed.feeder.fed_to();
        if !to.is_finite() || !at.is_finite() {
            return;
        }
        // The raw thread sees a pending window report before winit can dispatch it.
        // Leave that update open, including when the report lies exactly on its edge.
        let (to, inclusive) = match self.pending_window_time() {
            Some(time) if time <= to => (time, false),
            _ => (to, inclusive),
        };
        // Keep the last 64 ticks at full resolution after a long interruption. The judge's
        // normal FrameStabilityContainer stepping covers the earlier gap. Never drop reports.
        let skip = ((to - at) / step).floor() - 64.0;
        if skip > 0.0 {
            at += skip * step;
            self.live_tick(at, step, (skip as u64).saturating_sub(1));
        }
        loop {
            let next = at + step;
            if next <= at || next > to || (!inclusive && next == to) {
                break;
            }
            self.live_tick(next, step, 0);
            at = next;
        }
    }

    fn live_tick(&mut self, at: f64, step: f64, coalesced: u64) {
        if let Some(trace) = &mut self.stats.trace {
            trace.updated(step, coalesced);
        }
        self.flush_frame_mouse();
        self.feed.feeder.frame(self.judge.as_mut(), &self.input, at);
        self.play_sounds();
        if let Some(c) = self.judge.cursor_override() {
            self.input.cursor = c;
            self.input.mouse_seen = true;
        }
    }

    /// Called after draining input while waiting for the draw limiter or a new image.
    pub(super) fn tick_while_waiting(&mut self) -> Option<Instant> {
        let step = self.live_step()?;
        let now = Instant::now();
        let t = self.map_time();
        self.advance_live(t, step, true);
        self.live_step()?;
        if self.pending_window_time().is_some() {
            // Only returning to the window loop can make progress.
            return None;
        }
        let remaining = (self.feed.feeder.fed_to() + step - t).clamp(0.0, step);
        Some(now + Duration::from_secs_f64(remaining / (1000.0 * self.rate)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn multithreaded_update_rates_are_independent_of_draw_limits() {
        use FrameLimit::*;
        for (limit, at_60, at_280) in [
            (VSync, 240.0, 1000.0), (VSyncVRR, 232.0, 1000.0), (Limit2x, 240.0, 1000.0),
            (Limit4x, 480.0, 1000.0), (Limit8x, 960.0, 1000.0), (Unlimited, 1000.0, 1000.0),
        ] {
            assert_eq!(update_hz(limit, 60.0), at_60);
            assert_eq!(update_hz(limit, 0.0), at_60);
            assert_eq!(update_hz(limit, 280.0), at_280);
        }
        assert_eq!(update_hz(VSyncVRR, 144.0), 4.0 * 144.0 * 0.985);
    }
}
