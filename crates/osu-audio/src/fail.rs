//! The music during lazer's fail animation: the track's frequency runs down to zero, a low-pass filter closes and a
//! high-pass filter is set, and the music is half as loud.
//!
//! lazer: osu.Game/Screens/Play/FailAnimationContainer.cs `Start`, over osu.Game/Audio/Effects/AudioFilter.cs and
//! osu.Framework `BassRelativeFrequencyHandler`:
//! - `TransformBindableTo(trackFreq, 0, 2500)` (linear, `Easing.None`) is a `Frequency` adjustment of the track, so pitch
//!   and speed fall together (a tape stop). The track plays at `tempo * frequency`.
//! - `failHighPassFilter.CutoffTo(300)`: a high-pass biquad (`fQ` 0.7) at 300 Hz at once.
//! - `failLowPassFilter.CutoffTo(300, 2500, Easing.OutCubic)`: a low-pass biquad (`fQ` 0.7) whose integer cutoff goes from
//!   22049 (`MAX_LOWPASS_CUTOFF`, where the filter is off) to 300; an `int` transform rounds (`Interpolation.ValueAt`).
//! - `AddAdjustment(Volume, 0.5)`: the track plays at half volume.
//! - Both filters sit on the track mixer, so only the music passes through them; hit sounds do not.
//!
//! The ramp runs on the update thread's wall clock in lazer; here it counts the frames rendered since it started, which
//! is the same wall time at the device's rate and cannot jitter.
//!
//! STRONG: the transforms, easings, cutoffs, 100 Hz floor and volume are read in the source. LEAD: the BASS FX biquad
//! (closed source) is taken to be the RBJ cookbook one with `Q = fQ`, and the filters work at the device rate here where
//! BASS's mixer runs at 44100 Hz.

use crate::resample::{read_music, MusicBuffer};

/// lazer: `FailAnimationContainer.duration`.
pub const DURATION_MS: f64 = 2500.0;
/// lazer: `volumeAdjustment` (`BindableDouble(0.5)`).
pub const VOLUME: f32 = 0.5;
/// lazer: `failHighPassFilter.CutoffTo(300)`.
pub const HIGH_PASS_CUTOFF: i32 = 300;
/// lazer: `failLowPassFilter.CutoffTo(300, ..)`.
pub const LOW_PASS_END_CUTOFF: i32 = 300;
/// lazer: `AudioFilter.MAX_LOWPASS_CUTOFF` (nyquist - 1 Hz): the low-pass filter's start, where it is detached.
pub const MAX_LOW_PASS_CUTOFF: i32 = 22049;
/// lazer: `AudioFilter` `fQ`.
pub const FILTER_Q: f64 = 0.7;
/// lazer: `BassRelativeFrequencyHandler.SetFrequency`: the channel's frequency never goes below this many Hz (until it is zero).
pub const MIN_CHANNEL_HZ: f64 = 100.0;

/// The track's relative `Frequency` adjustment `elapsed_ms` after `Start` (1 to 0, linear).
pub fn frequency(elapsed_ms: f64) -> f64 {
    (1.0 - elapsed_ms / DURATION_MS).clamp(0.0, 1.0)
}

/// How fast the channel really plays for a relative frequency, with `source_hz` the file's sample rate
/// (`BassRelativeFrequencyHandler.SetFrequency`: `(int)Math.Max(100, Math.Abs(initialFrequency * relativeFrequency))` Hz; exactly 0 pauses).
pub fn channel_ratio(relative: f64, source_hz: f64) -> f64 {
    if relative <= 0.0 || source_hz <= 0.0 {
        return 0.0;
    }
    (source_hz * relative).trunc().max(MIN_CHANNEL_HZ) / source_hz
}

/// The low-pass filter's cutoff in Hz `elapsed_ms` after `Start` (`OutCubic`, rounded to an `int` as .NET `Math.Round`).
pub fn low_pass_cutoff(elapsed_ms: f64) -> i32 {
    let p = (elapsed_ms / DURATION_MS).clamp(0.0, 1.0);
    let t = p - 1.0;
    let eased = t * t * t + 1.0;
    let start = f64::from(MAX_LOW_PASS_CUTOFF);
    (start + (f64::from(LOW_PASS_END_CUTOFF) - start) * eased).round_ties_even() as i32
}

#[derive(Clone, Copy)]
struct Coeffs {
    b0: f64,
    b1: f64,
    b2: f64,
    a1: f64,
    a2: f64,
}

impl Coeffs {
    const PASS: Coeffs = Coeffs { b0: 1.0, b1: 0.0, b2: 0.0, a1: 0.0, a2: 0.0 };

    fn new(high: bool, cutoff_hz: f64, rate: f64) -> Coeffs {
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
struct Biquad {
    x1: f64,
    x2: f64,
    y1: f64,
    y2: f64,
}

impl Biquad {
    #[inline]
    fn run(&mut self, c: &Coeffs, x: f64) -> f64 {
        let y = c.b0 * x + c.b1 * self.x1 + c.b2 * self.x2 - c.a1 * self.y1 - c.a2 * self.y2;
        self.x2 = self.x1;
        self.x1 = x;
        self.y2 = self.y1;
        self.y1 = y;
        y
    }
}

/// Frames between two updates of the filter coefficients (the cutoff moves by far less than a hertz per update at the end,
/// and by about a hundred at the very start, where lazer's own update loop steps by a whole frame of the game).
const COEFF_STEP: u64 = 32;

/// The music while the fail animation runs, rendered by the mixer in place of the speed processor.
pub(crate) struct FailTape {
    /// Output frames rendered since `Start`.
    frames: u64,
    /// Raw music position (ms) of the next frame to read.
    pos_raw_ms: f64,
    lp: [Biquad; 2],
    hp: [Biquad; 2],
    lp_coeffs: Coeffs,
    hp_coeffs: Coeffs,
}

impl FailTape {
    /// Starts the animation with the music at `pos_raw_ms` (raw music time).
    pub fn new(pos_raw_ms: f64) -> FailTape {
        FailTape { frames: 0, pos_raw_ms, lp: [Biquad::default(); 2], hp: [Biquad::default(); 2], lp_coeffs: Coeffs::PASS, hp_coeffs: Coeffs::PASS }
    }

    /// Raw music position (ms) of the next frame.
    pub fn position_ms(&self) -> f64 {
        self.pos_raw_ms
    }

    pub fn elapsed_ms(&self, device_rate: u32) -> f64 {
        self.frames as f64 * 1000.0 / f64::from(device_rate)
    }

    /// The music's speed factor (`tempo * frequency`) at `elapsed_ms`, with `rate` the tempo.
    pub fn speed_at(elapsed_ms: f64, rate: f64, source_hz: u32) -> f64 {
        rate * channel_ratio(frequency(elapsed_ms), f64::from(source_hz))
    }

    /// Renders `out.len() / 2` stereo frames of the music at `rate` (tempo), filtered and at half volume.
    pub fn render(&mut self, music: &MusicBuffer, device_rate: u32, rate: f64, out: &mut [f32]) {
        let dev = f64::from(device_rate);
        let source = music.sample_rate();
        for f in out.chunks_exact_mut(2) {
            let elapsed = self.frames as f64 * 1000.0 / dev;
            if self.frames.is_multiple_of(COEFF_STEP) {
                self.hp_coeffs = Coeffs::new(true, f64::from(HIGH_PASS_CUTOFF), dev);
                let cutoff = low_pass_cutoff(elapsed);
                // lazer: a low-pass at 22049 Hz is detached
                self.lp_coeffs = if cutoff >= MAX_LOW_PASS_CUTOFF { Coeffs::PASS } else { Coeffs::new(false, f64::from(cutoff), dev) };
            }
            let ratio = channel_ratio(frequency(elapsed), f64::from(source));
            let (l, r) = if ratio > 0.0 { read_music(music, self.pos_raw_ms) } else { (0.0, 0.0) };
            let l = self.hp[0].run(&self.hp_coeffs, self.lp[0].run(&self.lp_coeffs, f64::from(l)));
            let r = self.hp[1].run(&self.hp_coeffs, self.lp[1].run(&self.lp_coeffs, f64::from(r)));
            f[0] = l as f32 * VOLUME;
            f[1] = r as f32 * VOLUME;
            self.pos_raw_ms += 1000.0 / dev * rate * ratio;
            self.frames += 1;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn frequency_runs_linearly_to_zero() {
        assert_eq!(frequency(0.0), 1.0);
        assert_eq!(frequency(625.0), 0.75);
        assert_eq!(frequency(1250.0), 0.5);
        assert_eq!(frequency(2500.0), 0.0);
        assert_eq!(frequency(9000.0), 0.0);
        assert_eq!(frequency(-5.0), 1.0);
    }

    #[test]
    fn the_channel_never_plays_below_100_hz_until_it_stops() {
        assert_eq!(channel_ratio(1.0, 44100.0), 1.0);
        // 44100 * 0.5 = 22050 Hz
        assert_eq!(channel_ratio(0.5, 44100.0), 0.5);
        // (int) of 44100 * 0.3333 = 14698
        assert_eq!(channel_ratio(0.3333, 44100.0), 14698.0 / 44100.0);
        // 44100 * 0.001 = 44.1 Hz is lifted to 100 Hz
        assert_eq!(channel_ratio(0.001, 44100.0), 100.0 / 44100.0);
        assert_eq!(channel_ratio(0.0, 44100.0), 0.0);
    }

    #[test]
    fn the_low_pass_cutoff_follows_out_cubic() {
        // the start is where the filter is off
        assert_eq!(low_pass_cutoff(0.0), 22049);
        assert_eq!(low_pass_cutoff(2500.0), 300);
        assert_eq!(low_pass_cutoff(7000.0), 300);
        // p = 0.1: 1 - 0.9^3 = 0.271; 22049 - 21749 * 0.271 = 16155.021 -> 16155
        assert_eq!(low_pass_cutoff(250.0), 16155);
        // p = 0.5: 1 - 0.5^3 = 0.875; 22049 - 21749 * 0.875 = 3018.625 -> 3019
        assert_eq!(low_pass_cutoff(1250.0), 3019);
        // p = 0.8: 1 - 0.2^3 = 0.992; 22049 - 21749 * 0.992 = 473.99 -> 474
        assert_eq!(low_pass_cutoff(2000.0), 474);
        // never rises
        let mut prev = i32::MAX;
        for ms in (0..=2600).step_by(10) {
            let c = low_pass_cutoff(f64::from(ms));
            assert!(c <= prev);
            prev = c;
        }
    }

    #[test]
    fn the_biquads_pass_and_cut_where_they_should() {
        // a 100 Hz sine through the high-pass at 300 Hz loses most of its power, a 5 kHz sine passes; the low-pass does the opposite
        let rate = 48_000.0;
        let gain = |high: bool, cutoff: f64, hz: f64| {
            let c = Coeffs::new(high, cutoff, rate);
            let mut b = Biquad::default();
            let mut peak: f64 = 0.0;
            for n in 0..48_000 {
                let x = (2.0 * std::f64::consts::PI * hz * f64::from(n) / rate).sin();
                let y = b.run(&c, x);
                if n > 24_000 {
                    peak = peak.max(y.abs());
                }
            }
            peak
        };
        assert!(gain(true, 300.0, 100.0) < 0.2);
        assert!(gain(true, 300.0, 5000.0) > 0.95);
        assert!(gain(false, 300.0, 5000.0) < 0.01);
        assert!(gain(false, 300.0, 100.0) > 0.9);
    }
}
