//! How a play ends or restarts, and what its owner takes from it.
use super::*;

/// lazer: `Player.PauseCooldownDuration`: the amount of gameplay time after a pause in which a second pause is refused.
pub(super) const PAUSE_COOLDOWN_MS: f64 = 1000.0;

/// Whether a pause at gameplay time `now` falls inside the cooldown after the pause at `last_pause_at`.
/// Only an actually playing play has a cooldown (lazer's `PlayingState`); the time is gameplay time, so the
/// pause itself (which stops the clock) does not count towards it.
// lazer: Player.PauseCooldownActive
pub(super) fn pause_cooldown_active_at(playing: bool, last_pause_at: Option<f64>, now: f64) -> bool {
    playing && last_pause_at.is_some_and(|t| now < t + PAUSE_COOLDOWN_MS)
}

/// Whether lazer's fail animation is still running: the fail screen, less than 2.5 s after it started.
pub(super) fn fail_sweep_live_at(screen: PlayPhase, since_fail: Option<Duration>) -> bool {
    screen == PlayPhase::Fail && since_fail.is_some_and(|s| s < Duration::from_millis(2500))
}

/// Whether a play is scorable after an instant restart: the play must have been scorable at the start and still
/// run at the rate it started with (a practice speed change makes it practice, as `set_rate` does).
pub(super) fn scorable_after_restart(base: bool, rate: f64, start_rate: f64) -> bool {
    base && rate == start_rate
}

impl App {
    // lazer: Player.cs Player.Restart, HotkeyRetryOverlay.Action and Player.onFail
    // Pure goes back through the suspended loader, including its sound and black layer.
    // The practice client keeps its instant in-place restart and the current section.
    pub(super) fn quick_retry(&mut self) -> bool {
        if crate::edition::pure() && self.lazer_results() {
            crate::track_fx::set_hold_progress(None);
            self.finish(PlayEnd::QuickRetry);
            true
        } else {
            self.restart(true);
            false
        }
    }

    /// The play is over for this reason; whoever owns the window takes it from here.
    pub(super) fn finish(&mut self, end: PlayEnd) {
        self.flush_frame_mouse();
        self.end = end;
        self.over = true;
    }

    /// Plays started from the lazer menu use its results screen.
    pub(super) fn lazer_results(&self) -> bool {
        self.from_menu && self.play && crate::lazer_select::wanted()
    }

    /// The menu reuses the player's decoded song, including the preview point for its next loop.
    pub(crate) fn preview_restart(&self) -> Option<f64> {
        if !self.lazer_results() || self.music.pending.is_some() {
            return None;
        }
        Some(crate::menu_screen::preview_time(&self.map_info.osu_bytes).unwrap_or(self.pf.end_ms() * 0.4).max(0.0))
    }

    pub(crate) fn exits_with_overlay(&self) -> bool {
        self.lazer_results() && matches!(self.end, PlayEnd::Esc | PlayEnd::Retry)
            && matches!(self.screen, PlayPhase::Pause | PlayPhase::Fail) && self.overlays.menus.is_some()
    }

    // lazer: Player.cs Player.fadeOut. The beatmap background survives the screen change.
    pub(crate) fn background_level_at(&self, now: Instant) -> f32 {
        let elapsed = now.saturating_duration_since(self.start).as_secs_f64() * 1000.0;
        if self.pf.cinema { 1.0 } else { self.pf.break_dim.content_at(elapsed) }
    }

    /// The score of a play that ended with [`PlayEnd::Results`], for lazer's results screen.
    pub(crate) fn take_results(&mut self) -> Option<crate::lazer_flow::ResultsHandoff> {
        self.results.handoff.take()
    }

    // lazer: SubmittingPlayer.cs SubmittingPlayer.OnExiting also publishes a partial play.
    // BeatmapOffsetControl.scoreChanged ignores replays, Autoplay and mods with no timed inputs.
    pub(crate) fn unfinished_attempt(&self) -> Option<(&str, Vec<osu_lazer::results::data::HitEvent>)> {
        if !self.lazer_results() || !self.score.scorable || self.args.auto || self.watch.replay.is_some() || self.mods.assist.relax {
            return None;
        }
        let snapshot = self.judge.snapshot()?;
        Some((&self.map_info.md5, snapshot.hit_events.iter().map(Into::into).collect()))
    }

    /// The loader slider and in-play keys set the same offset. Key repeats
    /// are written once the value rests or the play ends.
    // lazer: BeatmapOffsetControl.cs writeOffsetToBeatmap
    pub(crate) fn set_beatmap_offset(&mut self, ms: f64) {
        let ms = (ms * 10.0).round() / 10.0;
        self.timing.offsets.beatmap_ms = ms;
        self.timing.store.set_for_audio(&self.map_info.md5, &self.timing.siblings, ms);
    }

    /// How the play ended, once it has.
    pub(crate) fn over(&self) -> Option<PlayEnd> {
        self.over.then_some(self.end)
    }

    /// The error that stopped the play at its start, if there was one.
    pub(crate) fn take_failure(&mut self) -> Option<String> {
        self.failed.take()
    }
}
