//! Which [`UiAssets`](crate::ui_assets::UiAssets) a play loads, and when its deferred results art follows.
//! A menu play under Presentation=Lazer loads nothing (lazer's screens replace the stable ones; the caller's
//! `lazer_results` check); under Stable it draws the stable screens. A direct command-line play draws the
//! stable pause/fail/results screens in its own window under either presentation: under Stable the pause art
//! loads before the play and the results art follows the same deferred way as under Lazer (only the pause/fail
//! fonts do up front there, a pause must appear at once), decoding on a background thread in the last
//! [`RESULTS_LEAD_MS`] of real time, uploading a few pictures a frame ([`UiAssets::pump_results`]). Results
//! opens only once that upload has finished; art still queued when the map ends is uploaded at once.

use crate::ui_assets::UiAssets;
use osu_render::Renderer;
use std::time::Duration;

/// Real time before the map's end at which the results decode starts and its paced upload begins. shortcut: a
/// seek inside this window starts the decode then (the results screen waits for the upload); widen if it outgrows it.
const RESULTS_LEAD_MS: f64 = 10_000.0;

/// Upload time one pump call may spend (one picture always goes).
const RESULTS_PUMP_BUDGET: Duration = Duration::from_micros(500);

/// The art a play loads: for Stable the pause/fail fonts and pictures (the results art follows deferred, as
/// under Lazer where only the fonts load up front; module doc).
pub(crate) fn load_for_play(r: &mut Renderer, stable_wanted: bool) -> UiAssets {
    let mut ui = UiAssets::load_play(r);
    if stable_wanted {
        ui.restore_pause_pictures(r);
    }
    ui
}

/// Whether the results art is on its way up yet: within [`RESULTS_LEAD_MS`] of real time of the map's end, or
/// past it. The clock runs `rate` map ms per real ms.
fn pump_due(t: f64, end_ms: f64, rate: f64) -> bool {
    t.is_finite() && end_ms.is_finite() && (t >= end_ms || (rate.is_finite() && rate > 0.0 && (end_ms - t) / rate <= RESULTS_LEAD_MS))
}

/// Near the map's end, moves a direct Lazer play's deferred results art one paced slice further; past the end
/// it uploads it all at once. Returns whether the results screen may open (no deferred art, or fully uploaded).
pub(crate) fn preload_results_art(ui: &mut Option<UiAssets>, host: &mut Option<Renderer>, t: f64, end_ms: f64, rate: f64) -> bool {
    if !pump_due(t, end_ms, rate) {
        return ui.as_ref().is_none_or(|u| u.results_loaded);
    }
    let (Some(ui), Some(host)) = (ui.as_mut(), host.as_mut()) else { return ui.as_ref().is_none_or(|u| u.results_loaded) };
    if t >= end_ms {
        // Map over but art still queued: finish now so results open on time (one longer frame beats seconds of delay).
        ui.load_results(host);
    } else {
        ui.pump_results(host, RESULTS_PUMP_BUDGET);
    }
    ui.results_loaded
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn preload_without_art_or_before_the_window_does_nothing() {
        let mut ui: Option<UiAssets> = None;
        let mut host: Option<Renderer> = None;
        assert!(preload_results_art(&mut ui, &mut host, 10.0, 20.0, 1.0));
        assert!(preload_results_art(&mut ui, &mut host, 30.0, 20.0, 1.0));
        assert!(preload_results_art(&mut ui, &mut host, f64::NAN, 20.0, 1.0));
        assert!(ui.is_none() && host.is_none());
    }

    #[test]
    fn the_pump_window_is_real_time_before_the_end() {
        // rate 1: the last 10 s of map time; rate 2 (DT): the last 20 s of map time is 10 s of real time.
        assert!(!pump_due(0.0, 100_000.0, 1.0));
        assert!(pump_due(95_000.0, 100_000.0, 1.0));
        assert!(!pump_due(75_000.0, 100_000.0, 2.0));
        assert!(pump_due(85_000.0, 100_000.0, 2.0));
        assert!(pump_due(100_000.0, 100_000.0, 1.0));
        assert!(pump_due(120_000.0, 100_000.0, 1.0));
        assert!(!pump_due(f64::NAN, 100_000.0, 1.0));
        assert!(!pump_due(99_000.0, f64::INFINITY, 1.0));
        assert!(!pump_due(0.0, 100_000.0, 0.0));
    }
}
