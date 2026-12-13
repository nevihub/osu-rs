//! The music's output levels: osu-framework's `Track.CurrentAmplitudes` (`ChannelAmplitudes`).
//!
//! lazer: osu.Framework/Audio/BassAmplitudeProcessor.cs `Update` (left and right peak over the last 1/60 s via
//! `ChannelGetLevel(..., 1 / 60f, LevelRetrievalFlags.Stereo)`; 256 frequency bins via `ChannelGetData(..., DataFlags.FFT512)`;
//! a track that is not playing gives `ChannelAmplitudes.Empty`), osu.Framework/Audio/Track/ChannelAmplitudes.cs.
//!
//! How it works without costing the sound callback anything it could stumble on: the callback computes the block's peaks in
//! registers and copies only the newest 512 frames into a ring of atomics ([`LevelRing::push`], a handful of relaxed stores
//! per block, no allocation, no lock, no wait). The game thread asks
//! for the levels once per frame ([`LevelRing::read`]): it takes the peak over the newest 1/60 s and runs a 512-point FFT of the
//! newest 512 frames itself, so the FFT never runs on the sound thread. Like BASS ("no guarantee it is in a consistent state") a
//! read may mix two neighbouring blocks, and the read looks at the head again after copying and tries once more if the writer lapped.
//!
//! What is copied from BASS and how sure that is:
//! - STRONG (BASS docs, `BASS_DATA_FFT512`): 512 input samples, 256 magnitudes out, a Hann window, the channels mixed to one.
//! - STRONG (framework source above): peaks are over 1/60 s, `Maximum` is `max(left, right)`, a stopped track reads as all zeros.
//! - LEAD: the scale of the magnitudes. BASS does not document it; here a full-scale sine centred on a bin reads 1.0 (`2 / sum(window)`),
//!   which puts loud music around 0.05 to 0.3, the range lazer's `LogoVisualisation` bar lengths are tuned for. Change [`FFT_SCALE`] if a
//!   side-by-side with lazer shows bars too short or too long.
//! - LEAD: bin `k` here is the `k`-th FFT bin (`k * rate / 512` Hz), the first one being DC. At the device rate (48 kHz usually) not
//!   lazer's 44.1 kHz, so the bins are 93.75 Hz apart instead of 86.13 Hz.
//! - LEAD: the levels are taken before the music volume (the mixer's source level), so turning the music down does not stop the visualiser.

use std::sync::OnceLock;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};

/// `ChannelAmplitudes.AMPLITUDES_SIZE`
pub const FREQUENCY_BINS: usize = 256;
/// `DataFlags.FFT512`: the number of input frames of the transform.
pub const FFT_SIZE: usize = 512;
/// Frames the ring keeps (a power of two, more than 1/60 s at any rate up to 240 kHz and more than `FFT_SIZE`).
const RING_FRAMES: usize = 4096;
const RING_MASK: usize = RING_FRAMES - 1;
/// A ring not written for this long (the device stopped) reads as silence.
const STALE_NS: u64 = 250_000_000;
/// Magnitude scale: `2 / sum(hann)`, so a full-scale sine on a bin reads 1.0.
const FFT_SCALE: f32 = 2.0 / (FFT_SIZE as f32 / 2.0);

/// What `Track.CurrentAmplitudes` holds.
#[derive(Clone, Debug, PartialEq)]
pub struct MusicLevels {
    /// The track plays (BASS: `ChannelIsActive == Playing`). When false everything below is zero (`ChannelAmplitudes.Empty`).
    pub active: bool,
    /// Left peak over the newest 1/60 s, `0.0..=1.0`.
    pub left: f32,
    /// Right peak over the newest 1/60 s, `0.0..=1.0`.
    pub right: f32,
    /// `FrequencyAmplitudes`: magnitudes of a 512-point FFT of the newest 512 frames, both channels mixed.
    pub frequency: [f32; FREQUENCY_BINS],
}

impl Default for MusicLevels {
    fn default() -> Self {
        MusicLevels { active: false, left: 0.0, right: 0.0, frequency: [0.0; FREQUENCY_BINS] }
    }
}

impl MusicLevels {
    /// `ChannelAmplitudes.Maximum`
    pub fn maximum(&self) -> f32 {
        self.left.max(self.right)
    }

    fn clear(&mut self) {
        self.active = false;
        self.left = 0.0;
        self.right = 0.0;
        self.frequency.fill(0.0);
    }
}

/// Block-peak entries kept (one per `push`): enough blocks to cover the 1/60 s peak window many times over at
/// any callback size the mixer delivers (128+ frames), so the peaks read from registers, not from the ring.
const BLOCK_PEAKS: usize = 256;
const BLOCK_PEAK_MASK: usize = BLOCK_PEAKS - 1;

/// One pushed block's peak, with the frame-counter range it covers (the `head` values before and after it).
struct BlockPeak {
    start: AtomicU64,
    frames: AtomicU32,
    peak_l: AtomicU32,
    peak_r: AtomicU32,
    /// Segment the block belongs to (bumped by `idle`, so peaks from before a stop never read out).
    segment: AtomicU32,
}

/// The newest music frames, written by the sound callback and read by the game thread. All atomics; see the module docs.
pub(crate) struct LevelRing {
    /// Interleaved stereo `f32` bits: only the newest `FFT_SIZE` frames of each block are copied in (the FFT
    /// never reads deeper, and the peaks come from [`BlockPeak`] entries now).
    data: Box<[AtomicU32]>,
    peaks: Box<[BlockPeak]>,
    /// Blocks pushed in total (entry `seq & mask` holds block `seq`).
    peak_head: AtomicU64,
    segment: AtomicU32,
    /// Frames written in total (the next frame goes to `head & mask`).
    head: AtomicU64,
    /// Frames written since the music last started to sound (0 while it does not).
    valid: AtomicU64,
    active: AtomicBool,
    /// The device clock of the last callback, ns.
    last_ns: AtomicU64,
    rate: AtomicU32,
}

impl LevelRing {
    pub fn new() -> Self {
        LevelRing {
            data: (0..RING_FRAMES * 2).map(|_| AtomicU32::new(0)).collect(),
            peaks: (0..BLOCK_PEAKS)
                .map(|_| BlockPeak {
                    start: AtomicU64::new(0),
                    frames: AtomicU32::new(0),
                    peak_l: AtomicU32::new(0),
                    peak_r: AtomicU32::new(0),
                    segment: AtomicU32::new(0),
                })
                .collect(),
            peak_head: AtomicU64::new(0),
            segment: AtomicU32::new(0),
            head: AtomicU64::new(0),
            valid: AtomicU64::new(0),
            active: AtomicBool::new(false),
            last_ns: AtomicU64::new(0),
            rate: AtomicU32::new(48_000),
        }
    }

    /// Sound callback: `stereo` (interleaved) is a block of the music bus that was just rendered (before the
    /// filters and the music gain, so the levels stay the source levels). The block's peaks are computed in
    /// registers over the whole block and stored as one [`BlockPeak`] entry; only the newest `FFT_SIZE`
    /// frames are copied into the ring (all the FFT ever reads), instead of an atomic store per sample.
    #[inline]
    pub fn push(&self, stereo: &[f32], now_ns: u64, rate: u32) {
        let frames = stereo.len() / 2;
        let head = self.head.load(Ordering::Relaxed);
        let (mut peak_l, mut peak_r) = (0.0f32, 0.0f32);
        for f in stereo.as_chunks::<2>().0 {
            peak_l = peak_l.max(f[0].abs());
            peak_r = peak_r.max(f[1].abs());
        }
        let seq = self.peak_head.load(Ordering::Relaxed);
        let entry = &self.peaks[seq as usize & BLOCK_PEAK_MASK];
        entry.start.store(head, Ordering::Relaxed);
        entry.frames.store(frames as u32, Ordering::Relaxed);
        entry.peak_l.store(peak_l.to_bits(), Ordering::Relaxed);
        entry.peak_r.store(peak_r.to_bits(), Ordering::Relaxed);
        entry.segment.store(self.segment.load(Ordering::Relaxed), Ordering::Relaxed);
        self.peak_head.store(seq.wrapping_add(1), Ordering::Relaxed);
        // Only the newest `FFT_SIZE` frames can be read back (by the FFT): a longer block skips its start.
        let skip = frames.saturating_sub(FFT_SIZE);
        let mut at = head.wrapping_add(skip as u64);
        for f in stereo[skip * 2..].as_chunks::<2>().0 {
            let i = (at as usize & RING_MASK) * 2;
            self.data[i].store(f[0].to_bits(), Ordering::Relaxed);
            self.data[i + 1].store(f[1].to_bits(), Ordering::Relaxed);
            at = at.wrapping_add(1);
        }
        self.rate.store(rate, Ordering::Relaxed);
        self.last_ns.store(now_ns, Ordering::Relaxed);
        self.valid.store(self.valid.load(Ordering::Relaxed).wrapping_add(frames as u64), Ordering::Relaxed);
        self.active.store(true, Ordering::Relaxed);
        self.head.store(head.wrapping_add(frames as u64), Ordering::Release);
    }

    /// Sound callback: the music did not sound in this block (paused, no music).
    #[inline]
    pub fn idle(&self, now_ns: u64) {
        self.segment.fetch_add(1, Ordering::Relaxed);
        self.last_ns.store(now_ns, Ordering::Relaxed);
        self.valid.store(0, Ordering::Relaxed);
        self.active.store(false, Ordering::Release);
    }

    /// Game thread: the levels now (`now_ns` is the same clock the callback stamped). Allocates nothing.
    pub fn read(&self, now_ns: u64, out: &mut MusicLevels) {
        let t = tables();
        for _ in 0..2 {
            let head = self.head.load(Ordering::Acquire);
            let valid = self.valid.load(Ordering::Relaxed);
            let stale = now_ns.saturating_sub(self.last_ns.load(Ordering::Relaxed)) > STALE_NS;
            if !self.active.load(Ordering::Acquire) || stale || valid == 0 {
                out.clear();
                return;
            }
            let rate = self.rate.load(Ordering::Relaxed).max(1);
            // BASS: the level over 1/60 s, rounded to the nearest sample
            let recent = valid.min(RING_FRAMES as u64) as usize;
            let window = ((f64::from(rate) / 60.0).round() as usize).clamp(1, RING_FRAMES).min(recent);
            let (mut left, mut right) = (0.0f32, 0.0f32);
            // The newest part of the window is still in the ring frame for frame (exact at the edge that
            // moves fastest); anything older comes from the per-block peaks, which are block-granular at
            // the far edge of the window.
            let exact = window.min(FFT_SIZE);
            for k in 0..exact {
                let i = (head.wrapping_sub(1 + k as u64) as usize & RING_MASK) * 2;
                left = left.max(f32::from_bits(self.data[i].load(Ordering::Relaxed)).abs());
                right = right.max(f32::from_bits(self.data[i + 1].load(Ordering::Relaxed)).abs());
            }
            if window > exact {
                let seg = self.segment.load(Ordering::Relaxed);
                let nblocks = self.peak_head.load(Ordering::Relaxed);
                let win_start = head.wrapping_sub(window as u64);
                let to_check = (nblocks as usize).min(BLOCK_PEAKS);
                for back in 0..to_check {
                    let entry = &self.peaks[(nblocks - 1 - back as u64) as usize & BLOCK_PEAK_MASK];
                    if entry.segment.load(Ordering::Relaxed) != seg {
                        continue;
                    }
                    let start = entry.start.load(Ordering::Relaxed);
                    let count = u64::from(entry.frames.load(Ordering::Relaxed));
                    let end = start.wrapping_add(count);
                    if count == 0 || end <= win_start || start >= head {
                        continue;
                    }
                    left = left.max(f32::from_bits(entry.peak_l.load(Ordering::Relaxed)));
                    right = right.max(f32::from_bits(entry.peak_r.load(Ordering::Relaxed)));
                    if start <= win_start {
                        break;
                    }
                }
            }
            // the newest 512 frames in time order, mixed to one channel; frames from before the music started stay zero
            let mut re = [0.0f32; FFT_SIZE];
            let have = FFT_SIZE.min(recent);
            for k in 0..have {
                let i = (head.wrapping_sub(1 + k as u64) as usize & RING_MASK) * 2;
                let l = f32::from_bits(self.data[i].load(Ordering::Relaxed));
                let r = f32::from_bits(self.data[i + 1].load(Ordering::Relaxed));
                re[FFT_SIZE - 1 - k] = (l + r) * 0.5;
            }
            // the writer lapped the part that was read: read again (it only happens when the reader is descheduled for ~80 ms)
            if self.head.load(Ordering::Acquire).wrapping_sub(head) > (RING_FRAMES - window.max(FFT_SIZE)) as u64 {
                continue;
            }
            out.active = true;
            out.left = left.min(1.0);
            out.right = right.min(1.0);
            t.magnitudes(&re, &mut out.frequency);
            return;
        }
        out.clear();
    }
}

/// The Hann window, the twiddle factors and the bit reversal of the 512-point transform.
struct Tables {
    window: [f32; FFT_SIZE],
    cos: [f32; FFT_SIZE / 2],
    sin: [f32; FFT_SIZE / 2],
    rev: [u16; FFT_SIZE],
}

fn tables() -> &'static Tables {
    static T: OnceLock<Tables> = OnceLock::new();
    T.get_or_init(|| {
        let mut t = Tables { window: [0.0; FFT_SIZE], cos: [0.0; FFT_SIZE / 2], sin: [0.0; FFT_SIZE / 2], rev: [0; FFT_SIZE] };
        for n in 0..FFT_SIZE {
            t.window[n] = (0.5 - 0.5 * (std::f64::consts::TAU * n as f64 / FFT_SIZE as f64).cos()) as f32;
            t.rev[n] = (n.reverse_bits() >> (usize::BITS - FFT_SIZE.trailing_zeros())) as u16;
        }
        for k in 0..FFT_SIZE / 2 {
            let a = -std::f64::consts::TAU * k as f64 / FFT_SIZE as f64;
            t.cos[k] = a.cos() as f32;
            t.sin[k] = a.sin() as f32;
        }
        t
    })
}

impl Tables {
    /// Hann-windows `samples` (time order, `FFT_SIZE` long), transforms it and writes the first `FREQUENCY_BINS` magnitudes.
    fn magnitudes(&self, samples: &[f32; FFT_SIZE], out: &mut [f32; FREQUENCY_BINS]) {
        let mut re = [0.0f32; FFT_SIZE];
        let mut im = [0.0f32; FFT_SIZE];
        for n in 0..FFT_SIZE {
            re[usize::from(self.rev[n])] = samples[n] * self.window[n];
        }
        // iterative radix-2 decimation in time
        let mut half = 1;
        while half < FFT_SIZE {
            let step = FFT_SIZE / (half * 2);
            let mut start = 0;
            while start < FFT_SIZE {
                for j in 0..half {
                    let (wr, wi) = (self.cos[j * step], self.sin[j * step]);
                    let (a, b) = (start + j, start + j + half);
                    let tr = re[b] * wr - im[b] * wi;
                    let ti = re[b] * wi + im[b] * wr;
                    re[b] = re[a] - tr;
                    im[b] = im[a] - ti;
                    re[a] += tr;
                    im[a] += ti;
                }
                start += half * 2;
            }
            half *= 2;
        }
        for (k, o) in out.iter_mut().enumerate() {
            *o = (re[k] * re[k] + im[k] * im[k]).sqrt() * FFT_SCALE;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sine_block(frames: usize, start: usize, rate: f32, hz: f32, left: f32, right: f32) -> Vec<f32> {
        let mut v = Vec::with_capacity(frames * 2);
        for i in start..start + frames {
            let s = (std::f32::consts::TAU * hz * i as f32 / rate).sin();
            v.push(s * left);
            v.push(s * right);
        }
        v
    }

    #[test]
    fn a_stopped_track_reads_as_empty() {
        let ring = LevelRing::new();
        let mut out = MusicLevels { left: 0.5, ..MusicLevels::default() };
        ring.read(1_000, &mut out);
        assert_eq!(out, MusicLevels::default());
        ring.push(&sine_block(1024, 0, 48_000.0, 1_000.0, 0.5, 0.5), 1_000, 48_000);
        ring.read(2_000, &mut out);
        assert!(out.active && out.left > 0.4);
        ring.idle(3_000);
        ring.read(3_000, &mut out);
        assert_eq!(out, MusicLevels::default(), "paused music is Empty");
        // a device that stopped calling back
        ring.push(&sine_block(1024, 0, 48_000.0, 1_000.0, 0.5, 0.5), 10_000, 48_000);
        ring.read(10_000 + STALE_NS + 1, &mut out);
        assert!(!out.active);
    }

    #[test]
    fn peaks_are_per_channel_over_the_newest_sixtieth_of_a_second() {
        let ring = LevelRing::new();
        // 0.9 on the left long ago, then a full 1/60 s (800 frames) of 0.25 left and 0.5 right
        let mut loud = vec![0.0f32; 2000 * 2];
        loud[0] = 0.9;
        ring.push(&loud, 1, 48_000);
        let mut quiet = Vec::new();
        for _ in 0..800 {
            quiet.extend_from_slice(&[0.25, -0.5]);
        }
        ring.push(&quiet, 2, 48_000);
        let mut out = MusicLevels::default();
        ring.read(3, &mut out);
        assert_eq!((out.left, out.right), (0.25, 0.5));
        assert_eq!(out.maximum(), 0.5);
        // one frame older than the window does not count
        let mut c = vec![0.0f32; 2];
        c[0] = 0.7;
        let ring2 = LevelRing::new();
        ring2.push(&c, 1, 48_000);
        ring2.push(&vec![0.0f32; 800 * 2], 2, 48_000);
        ring2.read(3, &mut out);
        assert_eq!(out.left, 0.0);
    }

    #[test]
    fn a_full_scale_sine_on_a_bin_reads_one_in_that_bin_and_little_elsewhere() {
        let ring = LevelRing::new();
        let rate = 48_000.0;
        let bin = 20usize;
        let hz = bin as f32 * rate / FFT_SIZE as f32;
        // several blocks, as the callback delivers them
        let mut at = 0;
        for _ in 0..16 {
            ring.push(&sine_block(128, at, rate, hz, 1.0, 1.0), 5, 48_000);
            at += 128;
        }
        let mut out = MusicLevels::default();
        ring.read(6, &mut out);
        let peak = out.frequency.iter().enumerate().max_by(|a, b| a.1.total_cmp(b.1)).unwrap().0;
        assert_eq!(peak, bin);
        assert!((out.frequency[bin] - 1.0).abs() < 0.02, "bin level {}", out.frequency[bin]);
        // the Hann window leaks into the two neighbours at half and nowhere else
        assert!((out.frequency[bin + 1] - 0.5).abs() < 0.03, "{}", out.frequency[bin + 1]);
        for (k, v) in out.frequency.iter().enumerate() {
            if k.abs_diff(bin) > 2 {
                assert!(*v < 0.01, "bin {k} = {v}");
            }
        }
        // one channel only: the mix halves it
        let ring = LevelRing::new();
        ring.push(&sine_block(512, 0, rate, hz, 1.0, 0.0), 5, 48_000);
        ring.read(6, &mut out);
        assert!((out.frequency[bin] - 0.5).abs() < 0.02);
        assert!((out.left - 1.0).abs() < 0.01 && out.right == 0.0);
    }

    #[test]
    fn a_long_block_and_a_wrapped_ring_read_the_newest_frames() {
        let ring = LevelRing::new();
        let rate = 48_000.0;
        let hz = 30.0 * rate / FFT_SIZE as f32;
        // 3 rings' worth in blocks of a odd size so the head wraps in the middle of a block
        let mut at = 0;
        while at < RING_FRAMES * 3 {
            ring.push(&sine_block(1000, at, rate, hz, 0.8, 0.8), 5, 48_000);
            at += 1000;
        }
        let mut out = MusicLevels::default();
        ring.read(6, &mut out);
        assert!((out.frequency[30] - 0.8).abs() < 0.02, "{}", out.frequency[30]);
        // a block longer than the ring
        let ring = LevelRing::new();
        ring.push(&sine_block(RING_FRAMES * 2 + 17, 0, rate, hz, 0.8, 0.8), 5, 48_000);
        ring.read(6, &mut out);
        assert!((out.frequency[30] - 0.8).abs() < 0.02, "{}", out.frequency[30]);
    }

    #[test]
    fn the_start_of_the_music_does_not_read_what_was_before() {
        let ring = LevelRing::new();
        ring.push(&vec![0.9f32; 4000 * 2], 1, 48_000);
        ring.idle(2);
        ring.push(&vec![0.1f32; 100 * 2], 3, 48_000);
        let mut out = MusicLevels::default();
        ring.read(4, &mut out);
        assert!((out.left - 0.1).abs() < 1e-6, "the peak window must stop at the first frame of the new start, got {}", out.left);
    }

}
