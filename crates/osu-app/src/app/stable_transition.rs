//! Stable's screen-change fade (Presentation=Stable only): the old screen fades to black, the new one is
//! built behind a hold of pure black, then fades in. Measured frame by frame from the owner's stable
//! recordings (`.assets/stable-ref/stable-walkthrough.mp4` and `stable-play-and-results.mp4`, native
//! frames, PTS at 30 fps): see `docs/research/stable-transitions.md` for the per-frame tables.
//!
//! Instances measured: menu -> song select (walkthrough t=52.233-53.067), fail screen -> song select
//! (t=344.200-345.167) and play -> song select (play-and-results t=73.300-74.167) all show the same
//! shape: fade-out alpha 0, .25, .42, .60, .78, .95, 1 over six 33 ms steps (about 200 ms, linear);
//! 7 consecutive pure-black frames in the clean 30 fps instance (about 230 ms between the first black
//! frame and the first fading-in frame); fade-in reaching the settled picture in about 366-467 ms
//! (400 ms in the clean instance). Song select -> play does *not* fade: its panels wipe off in about
//! 230 ms straight into the gameplay background (handled in `osu-menu`'s wipe, not here).
//! Select -> main menu has no captured instance in any of the three recordings; it uses this same
//! fade (the player-visible assumption, flagged LEAD in the research doc).
// stable: matched to the owner's stable recordings (stable has no source to port); counted in stable_lines, tools/check/bloat_budget.py

use std::time::{Duration, Instant};

/// How long the outgoing screen takes to fade to black (ms).
pub const FADE_OUT_MS: f64 = 200.0;
/// How long the screen stays pure black while the next one is built (ms).
pub const BLACK_HOLD_MS: f64 = 230.0;
/// How long the incoming screen takes to fade in (ms).
pub const FADE_IN_MS: f64 = 400.0;
/// When the fade-in begins, and the drawing switches from the outgoing screen to the incoming one (ms).
pub const FADE_IN_START_MS: f64 = FADE_OUT_MS + BLACK_HOLD_MS;
/// The whole transition (ms).
pub const TOTAL_MS: f64 = FADE_IN_START_MS + FADE_IN_MS;

/// The black overlay's alpha `elapsed_ms` into the transition: linear out over [`FADE_OUT_MS`], full
/// through the hold, linear in over [`FADE_IN_MS`]. Outside the transition it is 0.
pub fn black_alpha_at(elapsed_ms: f64) -> f32 {
    if elapsed_ms <= 0.0 || elapsed_ms >= TOTAL_MS {
        return 0.0;
    }
    if elapsed_ms < FADE_OUT_MS {
        return (elapsed_ms / FADE_OUT_MS) as f32;
    }
    if elapsed_ms < FADE_IN_START_MS {
        return 1.0;
    }
    (1.0 - (elapsed_ms - FADE_IN_START_MS) / FADE_IN_MS) as f32
}

/// One stable screen-change fade, started at a click (or, for [`StableFade::arriving_select`], already
/// part-way through: the outgoing screen is gone, only the fade-in + the panels' wipe-in remain, as
/// when a play ends back into song select).
pub struct StableFade {
    started: Instant,
    /// The incoming screen is the stable main menu (`false`: song select).
    dest_main_menu: bool,
    /// The song-select wipe-in has been begun (set by [`StableFade::begin_wipe_in_due`]).
    wipe_begun: bool,
}

impl StableFade {
    /// A fade from the other screen to song select, starting now.
    pub fn to_select(now: Instant) -> Self {
        StableFade { started: now, dest_main_menu: false, wipe_begun: false }
    }

    /// A fade from song select to the stable main menu, starting now.
    pub fn to_main_menu(now: Instant) -> Self {
        StableFade { started: now, dest_main_menu: true, wipe_begun: true }
    }

    /// Song select is arriving with its source already gone (a play or the loader ended): start as if
    /// the fade-out and black hold had just finished, so the fade-in and the panel wipe-in run now.
    pub fn arriving_select(now: Instant) -> Self {
        StableFade { started: now - Duration::from_millis(FADE_IN_START_MS as u64), dest_main_menu: false, wipe_begun: true }
    }

    pub fn elapsed_ms(&self, now: Instant) -> f64 {
        now.duration_since(self.started).as_secs_f64() * 1000.0
    }

    /// The black overlay's alpha now.
    pub fn black_alpha(&self, now: Instant) -> f32 {
        black_alpha_at(self.elapsed_ms(now))
    }

    /// Whether this frame draws the main menu: the outgoing screen until the fade-in begins (after the
    /// black hold), then the incoming one.
    pub fn draws_main_menu(&self, now: Instant) -> bool {
        if self.elapsed_ms(now) < FADE_IN_START_MS {
            !self.dest_main_menu
        } else {
            self.dest_main_menu
        }
    }

    /// Whether the incoming screen is song select (its panels wipe in when the fade-in begins).
    pub fn dest_is_select(&self) -> bool {
        !self.dest_main_menu
    }

    /// `true` once, when the fade-in has begun and the panels' wipe-in should start.
    pub fn begin_wipe_in_due(&mut self, now: Instant) -> bool {
        if !self.wipe_begun && self.elapsed_ms(now) >= FADE_IN_START_MS {
            self.wipe_begun = true;
            return true;
        }
        false
    }
}

/// Paints the fade's black overlay over the whole window (nothing when no fade runs or it is clear).
pub fn paint_black(scene: &mut osu_render::Scene, fade: Option<&StableFade>, w: f32, h: f32) {
    let a = fade.map_or(0.0, |f| f.black_alpha(Instant::now()));
    if a > 0.0 {
        scene.set_window_space(true);
        scene.rect([0.0, 0.0], [w, h], [0.0, 0.0, 0.0, a]);
        scene.set_window_space(false);
    }
}

/// Whether a stable fade or wipe-in should run now: the stable look is on show and fast mode (which
/// skips the lazer fades too) is off.
pub fn wanted(stable_look: bool) -> bool {
    stable_look && !crate::settings::fast_mode()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_fade_curve_matches_the_measured_frames() {
        // The constants are the measured lengths (docs/research/stable-transitions.md).
        assert_eq!((FADE_OUT_MS, BLACK_HOLD_MS, FADE_IN_MS), (200.0, 230.0, 400.0));
        assert_eq!(FADE_IN_START_MS, 430.0);
        assert_eq!(TOTAL_MS, 830.0);
        // Fade-out: linear over 200 ms (measured alphas .25/.42/.60/.78/.95 at 33 ms steps from the click).
        assert_eq!(black_alpha_at(-50.0), 0.0);
        assert_eq!(black_alpha_at(0.0), 0.0);
        assert!((black_alpha_at(50.0) - 0.25).abs() < 1e-6);
        assert!((black_alpha_at(100.0) - 0.5).abs() < 1e-6);
        assert!((black_alpha_at(150.0) - 0.75).abs() < 1e-6);
        assert_eq!(black_alpha_at(200.0), 1.0);
        // The black hold: pure black from the end of the fade-out to the start of the fade-in.
        assert_eq!(black_alpha_at(300.0), 1.0);
        assert_eq!(black_alpha_at(FADE_IN_START_MS), 1.0);
        // Fade-in: linear over 400 ms.
        assert!((black_alpha_at(FADE_IN_START_MS + 200.0) - 0.5).abs() < 1e-6);
        assert!((black_alpha_at(TOTAL_MS - 1.0) - 0.0025).abs() < 1e-3);
        assert_eq!(black_alpha_at(TOTAL_MS), 0.0);
        assert_eq!(black_alpha_at(5_000.0), 0.0);
    }

    #[test]
    fn the_drawing_switches_from_the_outgoing_screen_at_the_fade_in() {
        let t0 = Instant::now();
        let to_select = StableFade::to_select(t0);
        assert!(to_select.draws_main_menu(t0), "the main menu still shows while it fades out");
        assert!(to_select.draws_main_menu(t0 + Duration::from_millis(300)), "and through the black hold");
        assert!(!to_select.draws_main_menu(t0 + Duration::from_millis(500)), "then song select (not the main menu)");
        assert!(to_select.dest_is_select());
        let to_main = StableFade::to_main_menu(t0);
        assert!(!to_main.draws_main_menu(t0), "song select shows while it fades out");
        assert!(to_main.draws_main_menu(t0 + Duration::from_millis(500)), "then the main menu");
        assert!(!to_main.dest_is_select());
    }

    #[test]
    fn the_wipe_in_begins_once_at_the_fade_in_and_an_arriving_fade_is_already_there() {
        let t0 = Instant::now();
        let mut fade = StableFade::to_select(t0);
        assert!(!fade.begin_wipe_in_due(t0 + Duration::from_millis(429)), "not during the black hold");
        assert!(fade.begin_wipe_in_due(t0 + Duration::from_millis(430)), "at the fade-in");
        assert!(!fade.begin_wipe_in_due(t0 + Duration::from_millis(600)), "only once");
        // Arriving selects (back from a play) start inside the fade-in: fully black, already wiping.
        let arriving = StableFade::arriving_select(t0);
        assert!((arriving.black_alpha(t0) - 1.0).abs() < 1e-6);
        assert!(!arriving.draws_main_menu(t0), "song select is what fades in");
        assert!((arriving.black_alpha(t0 + Duration::from_millis(200)) - 0.5).abs() < 1e-6);
        assert_eq!(arriving.black_alpha(t0 + Duration::from_millis(400)), 0.0);
    }
}
