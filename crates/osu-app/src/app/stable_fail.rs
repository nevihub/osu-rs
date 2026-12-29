//! Stable's fail (Presentation=Stable): the music and the objects run down over about three seconds before the fail
//! screen opens. Measured from the owner's stable recordings, `docs/research/stable-fail-resume-timings.md`.
// stable: matched to the owner's stable captures (stable has no source to port); counted in stable_lines, tools/check/bloat_budget.py
use super::*;

/// The empty health bar precedes the first dim/buttons by about 3.5 s in 25 and 2.8 s in 28.
/// shortcut: use 3 s until an undropped capture pins down the fail instant and audio rate.
const STABLE_FAIL_SLOW_MS: f64 = 3000.0;

/// The stable fail run-down factor `elapsed_ms` after the fail: 1 at the fail, 0 when the
/// music and objects have stopped. The shape is a guess (linear); only the duration is measured.
fn stable_fail_factor_at(elapsed_ms: f64) -> f64 {
    (1.0 - elapsed_ms / STABLE_FAIL_SLOW_MS).clamp(0.0, 1.0)
}

/// The pause or fail screen's fade-in progress `elapsed_ms` after the pause began (for the fail, after the
/// fail itself, so the run-down comes first). Linear in both: the fail's dim and buttons were measured
/// linear over `FAIL_SCREEN_FADE_MS` in both recorded fails, and the pause reuses the results fade-in's
/// measured ramp ([`crate::screens::PAUSE_SCREEN_FADE_MS`], a LEAD: both new recordings start already paused).
fn stable_screen_fade_at(kind: crate::screens::PauseKind, elapsed_ms: f64) -> f32 {
    let ms = match kind {
        crate::screens::PauseKind::Fail => (elapsed_ms - STABLE_FAIL_SLOW_MS) / crate::screens::FAIL_SCREEN_FADE_MS,
        crate::screens::PauseKind::Pause => elapsed_ms / crate::screens::PAUSE_SCREEN_FADE_MS,
    };
    ms.clamp(0.0, 1.0) as f32
}

/// The pause or fail screen's fade-in progress now: 1 until the first paused frame stamps the play
/// (see `frame::compose_with_loader`), then the measured ramp up. A free function on the playfield so the
/// frame's call can borrow the scene and the playfield at once.
pub(super) fn screen_fade(pf: &Playfield, kind: crate::screens::PauseKind) -> f32 {
    match pf.screen_opened {
        Some(opened) => stable_screen_fade_at(kind, opened.elapsed().as_secs_f64() * 1000.0),
        None => 1.0,
    }
}

impl App {
    /// The play just failed under the stable look: start the run-down (`tick_stable_fail_sweep` ends it).
    pub(super) fn start_stable_fail_sweep(&mut self) {
        self.fail_started = Some(Instant::now());
        self.pf.screen_opened = self.fail_started;
        self.pf.fail_alpha = 1.0;
        // The pitch falls with the speed during the run-down; the kept-pitch mode comes back at its end.
        if self.music.pitch_kept {
            self.music.fail_pitch_restore = Some(SpeedMode::PreservePitch);
            let _ = self.audio.set_speed_mode(SpeedMode::Resample);
        }
    }

    /// Gives back what the fail sweep took: the play's own rate and the pitch mode it switched away from.
    /// The sweep's end calls this; so does a retry (or a rebuilt map) while the sweep is still running,
    /// which must not start the new attempt at the swept-down rate in the switched pitch mode.
    pub(super) fn restore_sweep_audio(&mut self) {
        if self.fail_started.is_some() {
            self.audio.set_rate(self.rate);
        }
        if let Some(mode) = self.music.fail_pitch_restore.take() {
            let _ = self.audio.set_speed_mode(mode);
        }
    }

    /// Stable presentation: the fail slowdown is running (the play failed, the fail screen has not shown yet).
    pub(super) fn stable_fail_sweeping(&self) -> bool {
        !self.lazer_results() && self.fail_at.is_some() && self.screen == PlayPhase::Play && self.fail_started.is_some()
    }

    /// One frame of stable's fail: the music's rate runs down to a stop over `STABLE_FAIL_SLOW_MS` and the objects
    /// fade with it (the judge is already paused, so nothing is judged during the sweep); at the end the music
    /// pauses, the rate and pitch mode are given back, and the fail screen opens.
    pub(super) fn tick_stable_fail_sweep(&mut self) {
        if !self.stable_fail_sweeping() {
            return;
        }
        let started = self.fail_started.expect("sweeping implies a start");
        let elapsed_ms = started.elapsed().as_secs_f64() * 1000.0;
        let factor = stable_fail_factor_at(elapsed_ms);
        self.pf.fail_alpha = factor as f32;
        if elapsed_ms < STABLE_FAIL_SLOW_MS {
            // Keep the previous audio floor/ceiling for the run-down (the engine itself now also serves replay rates).
            self.audio.set_rate((self.rate * factor).clamp(MIN_RATE, MAX_RATE));
            return;
        }
        self.audio.pause();
        self.restore_sweep_audio();
        // Leaving focused relative play for the fail screen, as the lazer fail does at its start.
        self.hand_off_relative_cursor();
        self.feed.sens.cursor.reset();
        self.screen = PlayPhase::Fail;
        self.sel = None;
        if let Some(w) = &self.window {
            w.set_cursor_visible(self.want_cursor());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_fail_run_down_factor_runs_from_one_to_zero_over_the_slowdown() {
        assert_eq!(stable_fail_factor_at(-50.0), 1.0);
        assert_eq!(stable_fail_factor_at(0.0), 1.0);
        assert_eq!(stable_fail_factor_at(STABLE_FAIL_SLOW_MS / 2.0), 0.5);
        assert_eq!(stable_fail_factor_at(STABLE_FAIL_SLOW_MS), 0.0);
        assert_eq!(stable_fail_factor_at(STABLE_FAIL_SLOW_MS * 3.0), 0.0);
        // The two empty-bar-to-menu intervals bracket the selected duration.
        assert!((2800.0..=3500.0).contains(&STABLE_FAIL_SLOW_MS));
    }

    #[test]
    fn the_fail_screen_fades_in_over_the_measured_300_ms_after_the_slow_down() {
        use crate::screens::PauseKind;
        // Invisible through the run-down, then linear to full over the measured fade.
        assert_eq!(stable_screen_fade_at(PauseKind::Fail, 0.0), 0.0);
        assert_eq!(stable_screen_fade_at(PauseKind::Fail, STABLE_FAIL_SLOW_MS), 0.0);
        assert_eq!(stable_screen_fade_at(PauseKind::Fail, STABLE_FAIL_SLOW_MS + 150.0), 0.5);
        assert_eq!(stable_screen_fade_at(PauseKind::Fail, STABLE_FAIL_SLOW_MS + crate::screens::FAIL_SCREEN_FADE_MS), 1.0);
        assert_eq!(stable_screen_fade_at(PauseKind::Fail, 60_000.0), 1.0);
        assert_eq!(crate::screens::FAIL_SCREEN_FADE_MS, 300.0);
    }

    #[test]
    fn the_pause_screen_fades_in_over_the_results_fade_in() {
        use crate::screens::PauseKind;
        assert_eq!(stable_screen_fade_at(PauseKind::Pause, 0.0), 0.0);
        assert_eq!(stable_screen_fade_at(PauseKind::Pause, crate::screens::PAUSE_SCREEN_FADE_MS / 2.0), 0.5);
        assert_eq!(stable_screen_fade_at(PauseKind::Pause, crate::screens::PAUSE_SCREEN_FADE_MS), 1.0);
        assert_eq!(stable_screen_fade_at(PauseKind::Pause, 60_000.0), 1.0);
        // The pause ramp is the results screen's measured fade-in.
        assert_eq!(crate::screens::PAUSE_SCREEN_FADE_MS, crate::screens::FADE_IN_MS);
        assert_eq!(crate::screens::FADE_IN_MS, 450.0);
    }
}
