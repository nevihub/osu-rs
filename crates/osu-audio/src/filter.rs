//! The track mixer's filters: osu!lazer's `AudioFilter` (a BASS FX biquad low-pass or high-pass on the music), and the track volume
//! adjustment that sits next to them (`MusicController.audioDuckVolume`, `PlayerLoader.volumeAdjustment`).
//!
//! lazer: osu.Game/Audio/Effects/AudioFilter.cs (`Cutoff`, `updateFilter`, `ensureAttached`, `ensureDetached`, `getInitialCutoff`) over
//! osu.Framework `BassAudioMixer.AddEffect` / `UpdateEffect` / `RemoveEffect` with `BQFParameters { lFilter, fBandwidth = 0, fQ = 0.7 }`.
//!
//! - STRONG (source): a low-pass at or above `MAX_LOWPASS_CUTOFF` (22049) is detached, a high-pass at or below 1 is detached; any other
//!   cutoff attaches it (a fresh effect: its memory starts empty) and sets `fCenter` to the integer cutoff.
//! - LEAD: the BASS FX biquad is closed source. It is taken to be the RBJ cookbook biquad with `Q = fQ` (`fBandwidth = 0` makes BASS use
//!   `fQ`), and it runs at the device rate here where BASS's mixer runs at 44100 Hz. A cutoff over the Nyquist frequency of the device
//!   is held just under it.
//!
//! The game thread sets the two cutoffs and the volume in [`TrackFx`] (atomics); the sound callback reads them once per block, so the
//! callback allocates and waits for nothing, and a detached filter costs one integer compare per block.

use std::sync::atomic::{AtomicBool, AtomicI32, AtomicU32, Ordering};

/// lazer: `AudioFilter.MAX_LOWPASS_CUTOFF` (nyquist - 1 Hz): the low-pass filter's start, where it is detached.
pub const MAX_LOWPASS_CUTOFF: i32 = 22049;
/// lazer: `AudioFilter.getInitialCutoff(HighPass)`: where a high-pass filter is detached (at or below).
pub const MIN_HIGHPASS_CUTOFF: i32 = 1;
/// lazer: `AudioFilter` `BQFParameters.fQ`.
pub const FILTER_Q: f64 = 0.7;

/// How many filters of each kind the track bus has. lazer has one `AudioFilter` per user, all attached to the track mixer in series:
/// slot 0 is `MusicController`'s duck (low-pass) and the player loader's high-pass, slot 1 is the player loader's low-pass.
pub const FILTER_SLOTS: usize = 2;

/// What the game thread asks of the track bus: the cutoffs of its low-pass and high-pass filters and a volume multiplier.
pub struct TrackFx {
    low: [AtomicI32; FILTER_SLOTS],
    high: [AtomicI32; FILTER_SLOTS],
    volume: AtomicU32,
    muted: AtomicBool,
}

impl TrackFx {
    pub(crate) fn new() -> TrackFx {
        TrackFx {
            low: std::array::from_fn(|_| AtomicI32::new(MAX_LOWPASS_CUTOFF)),
            high: std::array::from_fn(|_| AtomicI32::new(MIN_HIGHPASS_CUTOFF)),
            volume: AtomicU32::new(1.0f32.to_bits()),
            muted: AtomicBool::new(false),
        }
    }

    pub(crate) fn set_muted(&self, muted: bool) {
        self.muted.store(muted, Ordering::Relaxed);
    }

    pub(crate) fn muted(&self) -> bool {
        self.muted.load(Ordering::Relaxed)
    }

    pub(crate) fn set_low(&self, slot: usize, cutoff: i32) {
        if let Some(c) = self.low.get(slot) {
            c.store(cutoff, Ordering::Relaxed);
        }
    }

    pub(crate) fn set_high(&self, slot: usize, cutoff: i32) {
        if let Some(c) = self.high.get(slot) {
            c.store(cutoff, Ordering::Relaxed);
        }
    }

    pub(crate) fn set_volume(&self, volume: f32) {
        let v = if volume.is_finite() { volume.max(0.0) } else { 0.0 };
        self.volume.store(v.to_bits(), Ordering::Relaxed);
    }

    pub(crate) fn low(&self, slot: usize) -> i32 {
        self.low[slot].load(Ordering::Relaxed)
    }

    pub(crate) fn high(&self, slot: usize) -> i32 {
        self.high[slot].load(Ordering::Relaxed)
    }

    pub(crate) fn volume(&self) -> f32 {
        f32::from_bits(self.volume.load(Ordering::Relaxed))
    }
}

/// Biquad coefficients, normalised by `a0`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Coeffs {
    pub b0: f64,
    pub b1: f64,
    pub b2: f64,
    pub a1: f64,
    pub a2: f64,
}

impl Coeffs {
    pub const PASS: Coeffs = Coeffs { b0: 1.0, b1: 0.0, b2: 0.0, a1: 0.0, a2: 0.0 };

    /// The RBJ cookbook low-pass or high-pass biquad (`Q = FILTER_Q`).
    pub fn new(high: bool, cutoff_hz: f64, rate: f64) -> Coeffs {
        let w0 = 2.0 * std::f64::consts::PI * cutoff_hz / rate;
        let (sin, cos) = w0.sin_cos();
        let alpha = sin / (2.0 * FILTER_Q);
        let a0 = 1.0 + alpha;
        let (b0, b1, b2) = if high { ((1.0 + cos) / 2.0, -(1.0 + cos), (1.0 + cos) / 2.0) } else { ((1.0 - cos) / 2.0, 1.0 - cos, (1.0 - cos) / 2.0) };
        Coeffs { b0: b0 / a0, b1: b1 / a0, b2: b2 / a0, a1: -2.0 * cos / a0, a2: (1.0 - alpha) / a0 }
    }
}

/// One channel of a biquad (direct form 1).
#[derive(Clone, Copy, Default)]
pub(crate) struct Biquad {
    x1: f64,
    x2: f64,
    y1: f64,
    y2: f64,
}

impl Biquad {
    #[inline]
    pub fn run(&mut self, c: &Coeffs, x: f64) -> f64 {
        let y = c.b0 * x + c.b1 * self.x1 + c.b2 * self.x2 - c.a1 * self.y1 - c.a2 * self.y2;
        self.x2 = self.x1;
        self.x1 = x;
        self.y2 = self.y1;
        self.y1 = y;
        y
    }
}

/// lazer's `AudioFilter` on a stereo bus: the attach and detach rules, and the biquad while attached.
pub(crate) struct AudioFilter {
    high: bool,
    rate: f64,
    cutoff: i32,
    attached: bool,
    coeffs: Coeffs,
    state: [Biquad; 2],
}

impl AudioFilter {
    pub fn new(high: bool, rate: u32) -> AudioFilter {
        // lazer: `AudioFilter.getInitialCutoff`
        let cutoff = if high { MIN_HIGHPASS_CUTOFF } else { MAX_LOWPASS_CUTOFF };
        AudioFilter { high, rate: f64::from(rate.max(1)), cutoff, attached: false, coeffs: Coeffs::PASS, state: [Biquad::default(); 2] }
    }

    #[cfg(test)]
    pub fn is_attached(&self) -> bool {
        self.attached
    }

    #[cfg(test)]
    pub fn cutoff(&self) -> i32 {
        self.cutoff
    }

    /// lazer: `AudioFilter.Cutoff` setter and `updateFilter`.
    pub fn set_cutoff(&mut self, value: i32) {
        if value == self.cutoff {
            return;
        }
        self.cutoff = value;
        // lazer: a low-pass at nyquist - 1 Hz and a high-pass at 1 Hz misbehave in BASS, so they are detached instead
        let off = if self.high { value <= MIN_HIGHPASS_CUTOFF } else { value >= MAX_LOWPASS_CUTOFF };
        if off {
            self.attached = false;
            return;
        }
        if !self.attached {
            // `ensureAttached`: `AddEffect` makes a new effect, with no memory of the signal before
            self.attached = true;
            self.state = [Biquad::default(); 2];
        }
        // `mixer.UpdateEffect(filter)` with `fCenter = Cutoff`
        let hz = f64::from(value).min(self.rate / 2.0 - 1.0).max(1.0);
        self.coeffs = Coeffs::new(self.high, hz, self.rate);
    }

    /// Filters `bus` (interleaved stereo) in place; nothing happens while detached.
    #[inline]
    pub fn process(&mut self, bus: &mut [f32]) {
        if !self.attached {
            return;
        }
        let c = self.coeffs;
        for f in bus.as_chunks_mut::<2>().0.iter_mut() {
            f[0] = self.state[0].run(&c, f64::from(f[0])) as f32;
            f[1] = self.state[1].run(&c, f64::from(f[1])) as f32;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn gain(high: bool, cutoff: i32, hz: f64, rate: u32) -> f64 {
        let mut f = AudioFilter::new(high, rate);
        f.set_cutoff(cutoff);
        let mut peak: f64 = 0.0;
        let n = rate as usize;
        let mut buf = vec![0.0f32; 2 * 512];
        let mut t = 0usize;
        while t < n {
            for (i, fr) in buf.as_chunks_mut::<2>().0.iter_mut().enumerate() {
                let x = (2.0 * std::f64::consts::PI * hz * (t + i) as f64 / f64::from(rate)).sin() as f32;
                fr[0] = x;
                fr[1] = x;
            }
            f.process(&mut buf);
            if t > n / 2 {
                peak = buf.iter().fold(peak, |m, s| m.max(f64::from(s.abs())));
            }
            t += 512;
        }
        peak
    }

    #[test]
    fn the_initial_cutoffs_are_detached() {
        assert!(!AudioFilter::new(false, 48_000).is_attached());
        assert!(!AudioFilter::new(true, 48_000).is_attached());
        assert_eq!(AudioFilter::new(false, 48_000).cutoff(), 22049);
        assert_eq!(AudioFilter::new(true, 48_000).cutoff(), 1);
    }

    #[test]
    fn attach_and_detach_follow_audio_filter_update_filter() {
        let mut lp = AudioFilter::new(false, 48_000);
        lp.set_cutoff(1000);
        assert!(lp.is_attached());
        lp.set_cutoff(22049);
        assert!(!lp.is_attached());
        lp.set_cutoff(22048);
        assert!(lp.is_attached());
        let mut hp = AudioFilter::new(true, 48_000);
        hp.set_cutoff(300);
        assert!(hp.is_attached());
        // 1 and 0 both detach a high-pass
        hp.set_cutoff(1);
        assert!(!hp.is_attached());
        hp.set_cutoff(2);
        assert!(hp.is_attached());
        hp.set_cutoff(0);
        assert!(!hp.is_attached());
    }

    #[test]
    fn reattaching_starts_with_an_empty_memory() {
        let mut lp = AudioFilter::new(false, 48_000);
        lp.set_cutoff(500);
        let mut buf = vec![1.0f32; 2 * 64];
        lp.process(&mut buf);
        lp.set_cutoff(22049);
        lp.set_cutoff(500);
        let mut silence = vec![0.0f32; 2 * 8];
        lp.process(&mut silence);
        assert!(silence.iter().all(|s| *s == 0.0));
    }

    #[test]
    fn coefficients_are_the_rbj_ones_for_q_0_7() {
        // w0 = 2 pi 1000 / 48000; alpha = sin(w0) / (2 * 0.7); low-pass b0 = (1 - cos) / 2 / (1 + alpha)
        let c = Coeffs::new(false, 1000.0, 48_000.0);
        let w0 = 2.0 * std::f64::consts::PI * 1000.0 / 48_000.0;
        let alpha = w0.sin() / 1.4;
        let a0 = 1.0 + alpha;
        assert!((c.b0 - (1.0 - w0.cos()) / 2.0 / a0).abs() < 1e-15);
        assert!((c.b1 - (1.0 - w0.cos()) / a0).abs() < 1e-15);
        assert!((c.a1 + 2.0 * w0.cos() / a0).abs() < 1e-15);
        assert!((c.a2 - (1.0 - alpha) / a0).abs() < 1e-15);
        // the DC gain of a low-pass is 1: (b0 + b1 + b2) / (1 + a1 + a2)
        assert!(((c.b0 + c.b1 + c.b2) / (1.0 + c.a1 + c.a2) - 1.0).abs() < 1e-12);
        // the Nyquist gain of a high-pass is 1: (b0 - b1 + b2) / (1 - a1 + a2)
        let h = Coeffs::new(true, 300.0, 48_000.0);
        assert!(((h.b0 - h.b1 + h.b2) / (1.0 - h.a1 + h.a2) - 1.0).abs() < 1e-12);
    }

    #[test]
    fn the_filters_pass_and_cut_where_the_rbj_response_says() {
        // |H(w0)| of an RBJ low-pass is Q: 0.7 at the cutoff
        let at_cutoff = gain(false, 1000, 1000.0, 48_000);
        assert!((at_cutoff - 0.7).abs() < 0.02, "gain at the cutoff {at_cutoff}");
        assert!(gain(false, 300, 5000.0, 48_000) < 0.01);
        assert!(gain(false, 300, 100.0, 48_000) > 0.9);
        assert!(gain(true, 300, 100.0, 48_000) < 0.2);
        assert!(gain(true, 300, 5000.0, 48_000) > 0.95);
    }

    #[test]
    fn a_detached_filter_leaves_the_signal_alone() {
        let mut lp = AudioFilter::new(false, 48_000);
        let orig: Vec<f32> = (0..128).map(|i| (i as f32 * 0.37).sin()).collect();
        let mut buf = orig.clone();
        lp.process(&mut buf);
        assert_eq!(buf, orig);
    }

    #[test]
    fn a_cutoff_over_nyquist_is_held_under_it() {
        let mut lp = AudioFilter::new(false, 32_000);
        lp.set_cutoff(22000);
        assert!(lp.coeffs.b0.is_finite() && lp.coeffs.a1.is_finite());
    }
}
