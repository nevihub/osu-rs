//! Stable's song-select panel slide (Presentation=Stable): the panels slide in from the right when song select
//! arrives and off to the right when a play is picked. Measured in `docs/research/stable-transitions.md`.
// stable: matched to the owner's stable recordings (stable has no source to port); counted in stable_lines, tools/check/bloat_budget.py

/// How far the panels start from their rest place when song select arrives (design px at 1080p), and the
/// shape of the slide in and out. Measured frame by frame from the owner's stable recordings (30 fps PTS;
/// `docs/research/stable-transitions.md`): on arrival every panel is displaced by the same offset (all
/// bands agree within about 3 half-scale px at every frame, so there is no per-panel stagger — the rest
/// stagger is the bend in `Geo::panel_x`) decaying exponentially, halving every about 200-230 ms
/// (fits: tau 328/299/291 ms over the three captured arrivals, offset at the fade-in's first frame
/// 912/932/876 design px). [`WIPE_PX`] 900 and [`WIPE_TAU_MS`] 300 sit inside all three fits.
pub const WIPE_PX: f32 = 900.0;
/// Exponential time constant of the arrival slide (ms): the offset halves every tau * ln 2 (about 208 ms).
pub const WIPE_TAU_MS: f64 = 300.0;
/// How long the panels take to wipe off to the right when a play starts (ms): measured about 230 ms from
/// the click to the panels gone (walkthrough t=105.733-105.900 for the visible slide; the first changed
/// frame already shows them displaced 466 design px, see the research doc for the start-time caveat).
pub const WIPE_OUT_MS: f64 = 230.0;

/// The panels' arrival offset `elapsed_ms` after song select starts fading in (design px, to the right
/// of rest): `WIPE_PX * exp(-t / WIPE_TAU_MS)`, snapped to 0 below 1 px (stable's tail reaches 1-2 px
/// at about 1.7 s, past which the creep is invisible).
pub fn wipe_in_offset(elapsed_ms: f64) -> f32 {
    if elapsed_ms <= 0.0 {
        return WIPE_PX;
    }
    let v = WIPE_PX as f64 * (-elapsed_ms / WIPE_TAU_MS).exp();
    if v < 1.0 { 0.0 } else { v as f32 }
}

/// The panels' departure offset `elapsed_ms` after a play is picked (design px): an ease-out slide to
/// [`WIPE_PX`] over [`WIPE_OUT_MS`], panels fully off the right edge by the end.
pub fn wipe_out_offset(elapsed_ms: f64) -> f32 {
    let t = (elapsed_ms / WIPE_OUT_MS).clamp(0.0, 1.0) as f32;
    WIPE_PX * (1.0 - (1.0 - t) * (1.0 - t))
}

/// The slide clocks: ms since the slide in or out began, `None` at rest.
#[derive(Debug, Default)]
pub struct Wipe {
    in_ms: Option<f64>,
    out_ms: Option<f64>,
}

impl Wipe {
    /// Song select is arriving: the panels start [`WIPE_PX`] to the right and slide in.
    pub fn begin_in(&mut self) {
        *self = Wipe { in_ms: Some(0.0), out_ms: None };
    }

    /// A play was picked: the panels slide off to the right (stable shows no loading screen for a ready map).
    pub fn begin_out(&mut self) {
        *self = Wipe { in_ms: None, out_ms: Some(0.0) };
    }

    /// Advances the clocks by `dt` seconds (clamped to 250 ms like the menu's own tick).
    pub fn advance(&mut self, dt: f32) {
        let ms = dt.clamp(0.0, 0.25) as f64 * 1000.0;
        if let Some(t) = self.in_ms {
            self.in_ms = (wipe_in_offset(t + ms) > 0.0).then_some(t + ms);
        }
        if let Some(t) = self.out_ms {
            self.out_ms = Some((t + ms).min(WIPE_OUT_MS));
        }
    }

    /// The panels' offset to the right of rest now, in design px (1080p).
    pub fn offset(&self) -> f32 {
        match (self.out_ms, self.in_ms) {
            (Some(t), _) => wipe_out_offset(t),
            (None, t) => t.map_or(0.0, wipe_in_offset),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_wipe_in_decays_like_the_measured_arrivals() {
        // The constants inside all three measured fits (docs/research/stable-transitions.md).
        assert_eq!((WIPE_PX, WIPE_TAU_MS, WIPE_OUT_MS), (900.0, 300.0, 230.0));
        assert_eq!(wipe_in_offset(-10.0), WIPE_PX);
        assert_eq!(wipe_in_offset(0.0), WIPE_PX);
        // Halving every tau * ln 2 ms (measured 200-230 ms): at one tau the offset is 900 / e.
        let at_tau = wipe_in_offset(WIPE_TAU_MS);
        assert!((at_tau - WIPE_PX / std::f32::consts::E).abs() < 0.5, "at one tau: {at_tau}");
        let half_at = WIPE_TAU_MS * std::f64::consts::LN_2;
        assert!((wipe_in_offset(half_at) - WIPE_PX / 2.0).abs() < 0.5, "halved at {half_at:.0} ms");
        // At the measured 400 ms fade-in mark the panels are still about a quarter of the way out
        // (900 * exp(-400/300) = 237 design px; stable measured 208-238 design px there), and the
        // tail snaps away below 1 px at about 2 s (stable's last visible creep was 2-4 design px at 1.7 s).
        assert!((wipe_in_offset(400.0) - 237.0).abs() < 2.0);
        assert!(wipe_in_offset(1_500.0) > 1.0);
        assert_eq!(wipe_in_offset(2_500.0), 0.0);
        // Monotone and never negative.
        let mut prev = f32::MAX;
        for t in (0..=2_000).step_by(37) {
            let v = wipe_in_offset(t as f64);
            assert!(v <= prev && v >= 0.0, "t={t}: {v} after {prev}");
            prev = v;
        }
    }

    #[test]
    fn the_wipe_out_is_gone_at_the_measured_230_ms() {
        assert_eq!(wipe_out_offset(-10.0), 0.0);
        assert_eq!(wipe_out_offset(0.0), 0.0);
        // Ease-out quadratic: three quarters out half-way through.
        let mid = wipe_out_offset(WIPE_OUT_MS / 2.0);
        assert!((mid - WIPE_PX * 0.75).abs() < 0.5, "half-way: {mid}");
        // Full offset (panels off the right edge) at the measured length, and stays there.
        assert_eq!(wipe_out_offset(WIPE_OUT_MS), WIPE_PX);
        assert_eq!(wipe_out_offset(10_000.0), WIPE_PX);
        let mut prev = -1.0;
        for t in (0..=230).step_by(23) {
            let v = wipe_out_offset(t as f64);
            assert!(v >= prev, "t={t}: {v} after {prev}");
            prev = v;
        }
    }
}
