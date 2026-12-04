//! Changes music speed while keeping its pitch. See AGENTS.md.
//!
//! Method: WSOLA (waveform-similarity overlap-add), written here in plain Rust.
//! lazer gets its tempo change from BASS_FX, whose tempo stream is SoundTouch,
//! which is also a WSOLA stretcher (see `reference/upstream/osu-framework`,
//! `TrackBass.cs`). This one differs in using Hann windows with a 50% overlap
//! and a short (20 ms) window, so no stretch of input is skipped at rates up
//! to 2.0 and a click is never dropped.
//!
//! Nothing allocates after [`Stretcher::new`]. [`Stretcher::process`] takes no
//! lock and makes no system call.
//!
//! Terms: a *frame* is one sample for every channel. Positions are in input
//! frames counted from the last [`Stretcher::reset`] (or construction).

use std::f64::consts::PI;

/// Slowest and fastest rate accepted by [`Stretcher::set_rate`].
pub const MIN_RATE: f64 = 0.25;
pub const MAX_RATE: f64 = 3.0;

const HALF_MS: f64 = 10.0; // output hop; the window is twice this
const SEEK_MS: f64 = 4.0; // search for the best splice within +/- this far
const COARSE_STEP: usize = 4;
const PENALTY: f64 = 0.02;

pub struct Stretcher {
    channels: usize,
    rate: f64,
    /// Output hop in frames. Window length is `2 * hop`.
    hop: usize,
    /// Search half range in frames.
    seek: usize,
    rise: Vec<f32>,
    fall: Vec<f32>,

    // Input store: absolute input frames `base .. base + len`.
    buf: Vec<f32>,
    cap_frames: usize,
    base: usize,
    len: usize,
    consumed_total: u64,

    // Splice state.
    /// Tail of the last window, already faded out. `hop` frames.
    tail: Vec<f32>,
    /// Where the natural continuation of the last window starts (absolute).
    ref_pos: usize,
    /// Ideal start of the next window.
    pos: f64,
    /// Start of the window used last (absolute), for the clock.
    last_start: usize,
    started: bool,

    // Output hop waiting to be delivered.
    out_q: Vec<f32>,
    out_read: usize, // frames already delivered from out_q
    out_len: usize,  // frames valid in out_q (0 or hop)

    // Search scratch.
    ref_mono: Vec<f32>,
    cand_mono: Vec<f32>,
    energy: Vec<f64>,
}

impl Stretcher {
    /// All memory is allocated here.
    pub fn new(sample_rate: u32, channels: usize) -> Self {
        assert!(channels >= 1, "need at least one channel");
        assert!(sample_rate >= 8000, "sample rate too low");
        let hop = ((sample_rate as f64 * HALF_MS / 1000.0).round() as usize).max(16);
        let seek = ((sample_rate as f64 * SEEK_MS / 1000.0).round() as usize).max(8);
        let win = 2 * hop;
        let cap_frames = 4 * (win + 2 * seek) + 1024;
        let mut rise = vec![0.0f32; hop];
        let mut fall = vec![0.0f32; hop];
        for i in 0..hop {
            let r = 0.5 * (1.0 - (PI * i as f64 / hop as f64).cos());
            rise[i] = r as f32;
            fall[i] = 1.0 - rise[i];
        }
        let cand_len = 2 * seek + 1 + hop;
        Self {
            channels,
            rate: 1.0,
            hop,
            seek,
            rise,
            fall,
            buf: vec![0.0; cap_frames * channels],
            cap_frames,
            base: 0,
            len: 0,
            consumed_total: 0,
            tail: vec![0.0; hop * channels],
            ref_pos: 0,
            pos: 0.0,
            last_start: 0,
            started: false,
            out_q: vec![0.0; hop * channels],
            out_read: 0,
            out_len: 0,
            ref_mono: vec![0.0; hop],
            cand_mono: vec![0.0; cand_len],
            energy: vec![0.0; cand_len + 1],
        }
    }

    /// Input frames consumed per output frame. Clamped to `0.25..=3.0`.
    /// 1.0 means pass-through. NaN is ignored. Takes effect from the next
    /// window; the overlap-add makes the change click-free.
    pub fn set_rate(&mut self, rate: f64) {
        if rate.is_finite() {
            self.rate = rate.clamp(MIN_RATE, MAX_RATE);
        }
    }

    pub fn rate(&self) -> f64 {
        self.rate
    }

    /// Forget all audio. Call after a seek. The next `process` starts a new
    /// stream at input position 0 and returns no sound from before.
    pub fn reset(&mut self) {
        self.base = 0;
        self.len = 0;
        self.ref_pos = 0;
        self.pos = 0.0;
        self.last_start = 0;
        self.started = false;
        self.out_read = 0;
        self.out_len = 0;
        self.consumed_total = 0;
    }

    /// Largest number of input frames the stretcher can hold read-ahead
    /// beyond the music being heard, so the clock can subtract it from the
    /// consumed total (an upper bound; for the exact value use
    /// [`Stretcher::source_position`]). Also the output delay in frames at
    /// rate 1.0 is zero: the sound is sample-aligned, only the read-ahead moves.
    pub fn latency_frames(&self) -> usize {
        2 * self.hop + 2 * self.seek + self.hop
    }

    /// Total input frames consumed since the last reset.
    pub fn consumed_total(&self) -> u64 {
        self.consumed_total
    }

    /// Input frame (since the last reset) whose sound is at the output
    /// playhead right now, i.e. the true music position. Use this for the
    /// game clock: `consumed_total() - source_position()` is the read-ahead.
    pub fn source_position(&self) -> f64 {
        if !self.started {
            return 0.0;
        }
        let delivered = self.out_read.min(self.hop);
        self.last_start as f64 + delivered as f64
    }

    /// Fills `out` (interleaved f32, `out.len()` a multiple of the channel
    /// count) and returns how many input frames were pulled from
    /// `read_input` during this call. `read_input` gets an interleaved
    /// buffer and returns how many frames it filled; a short or zero return
    /// means end of music, and silence is used from there on (silence is not
    /// counted as consumed).
    pub fn process(
        &mut self,
        read_input: &mut dyn FnMut(&mut [f32]) -> usize,
        out: &mut [f32],
    ) -> usize {
        let ch = self.channels;
        assert!(out.len().is_multiple_of(ch), "out is not whole frames");
        let before = self.consumed_total;
        let total = out.len() / ch;
        let mut done = 0;
        while done < total {
            if self.out_read >= self.out_len {
                self.make_hop(read_input);
            }
            let n = (self.out_len - self.out_read).min(total - done);
            let src = &self.out_q[self.out_read * ch..(self.out_read + n) * ch];
            out[done * ch..(done + n) * ch].copy_from_slice(src);
            self.out_read += n;
            done += n;
        }
        (self.consumed_total - before) as usize
    }

    /// Makes one more `hop` of output into `out_q`.
    fn make_hop(&mut self, read: &mut dyn FnMut(&mut [f32]) -> usize) {
        let ch = self.channels;
        let hop = self.hop;
        let win = 2 * hop;
        let exact = (self.rate - 1.0).abs() < 1e-9;

        // lazer: osu.Framework TrackBass.cs uses BASS_FX tempo (SoundTouch WSOLA); this
        // is the same family, written independently.
        let nominal = self.pos.round().max(0.0) as usize; // pos may be negative at the very start
        if !self.started {
            // First window: start at 0, no splice.
            self.ensure(win, 0, read);
            let c = 0usize;
            let b = self.index(c);
            for i in 0..hop * ch {
                self.out_q[i] = self.buf[b * ch + i];
            }
            self.store_tail(c);
            self.ref_pos = c + hop;
            self.last_start = c;
            // Window j is centred so that output block j sits at the right
            // music time: start = (j + 1) * rate * hop - hop.
            self.pos = 2.0 * self.rate * hop as f64 - hop as f64;
            self.started = true;
        } else {
            let lo = nominal.saturating_sub(self.seek);
            let hi = nominal + self.seek;
            let keep = self.ref_pos.min(lo);
            let need = hi.max(self.ref_pos) + win;
            self.ensure(need, keep, read);

            let c = if exact {
                self.ref_pos
            } else {
                self.best_start(lo, hi, nominal)
            };
            let b = self.index(c);
            if c == self.ref_pos {
                // The continuation is contiguous: splice is the signal itself.
                for i in 0..hop * ch {
                    self.out_q[i] = self.buf[b * ch + i];
                }
            } else {
                for i in 0..hop {
                    let r = self.rise[i];
                    for k in 0..ch {
                        self.out_q[i * ch + k] =
                            self.tail[i * ch + k] + r * self.buf[(b + i) * ch + k];
                    }
                }
            }
            self.store_tail(c);
            self.ref_pos = c + hop;
            self.last_start = c;
            if exact {
                self.pos = self.ref_pos as f64;
            } else {
                self.pos += self.rate * hop as f64;
            }
        }
        self.out_read = 0;
        self.out_len = hop;
    }

    /// Faded-out second half of the window starting at absolute `c`.
    fn store_tail(&mut self, c: usize) {
        let ch = self.channels;
        let b = self.index(c + self.hop);
        for i in 0..self.hop {
            let f = self.fall[i];
            for k in 0..ch {
                self.tail[i * ch + k] = f * self.buf[(b + i) * ch + k];
            }
        }
    }

    fn index(&self, abs: usize) -> usize {
        debug_assert!(abs >= self.base && abs <= self.base + self.len);
        abs - self.base
    }

    /// Makes the input store cover absolute frames up to `need_end`, dropping
    /// everything before `keep`. Reads from the caller as needed.
    fn ensure(&mut self, need_end: usize, keep: usize, read: &mut dyn FnMut(&mut [f32]) -> usize) {
        let ch = self.channels;
        while self.base + self.len < need_end {
            let drop = keep.min(self.base + self.len).saturating_sub(self.base);
            if drop > 0 {
                if drop < self.len {
                    self.buf.copy_within(drop * ch..self.len * ch, 0);
                }
                self.len -= drop;
                self.base += drop;
            }
            let space = self.cap_frames - self.len;
            assert!(space > 0, "osu-stretch: input store overflow");
            let want = space.min(need_end - (self.base + self.len));
            let dst = &mut self.buf[self.len * ch..(self.len + want) * ch];
            let got = read(dst).min(want);
            dst[got * ch..].fill(0.0);
            self.consumed_total += got as u64;
            self.len += want;
        }
        // Compact even when nothing more was needed, to keep headroom.
        let drop = keep.min(self.base + self.len).saturating_sub(self.base);
        if drop > 0 {
            if drop < self.len {
                self.buf.copy_within(drop * ch..self.len * ch, 0);
            }
            self.len -= drop;
            self.base += drop;
        }
    }

    /// Absolute start in `lo..=hi` whose first `hop` frames best match the
    /// natural continuation `ref_pos`. Coarse search, then refine.
    fn best_start(&mut self, lo: usize, hi: usize, nominal: usize) -> usize {
        let ch = self.channels;
        let hop = self.hop;
        let inv = 1.0 / ch as f32;
        let rb = self.index(self.ref_pos);
        for i in 0..hop {
            let mut s = 0.0;
            for k in 0..ch {
                s += self.buf[(rb + i) * ch + k];
            }
            self.ref_mono[i] = s * inv;
        }
        let span = hi - lo + hop;
        let cb = self.index(lo);
        for i in 0..span {
            let mut s = 0.0;
            for k in 0..ch {
                s += self.buf[(cb + i) * ch + k];
            }
            self.cand_mono[i] = s * inv;
        }
        // Prefix sums of squares for the window energy.
        self.energy[0] = 0.0;
        for i in 0..span {
            let v = self.cand_mono[i] as f64;
            self.energy[i + 1] = self.energy[i] + v * v;
        }
        let n_cand = hi - lo + 1;
        let nom_rel = nominal - lo;
        let score = |this: &Self, j: usize| -> f64 {
            let d = dot(&this.ref_mono[..hop], &this.cand_mono[j..j + hop]) as f64;
            let e = this.energy[j + hop] - this.energy[j];
            let dist = (j as f64 - nom_rel as f64).abs() / this.seek as f64;
            d / (e + 1e-9).sqrt() - PENALTY * dist
        };
        let mut best = nom_rel.min(n_cand - 1);
        let mut best_score = f64::NEG_INFINITY;
        let mut j = 0;
        while j < n_cand {
            let s = score(self, j);
            if s > best_score {
                best_score = s;
                best = j;
            }
            j += COARSE_STEP;
        }
        let from = best.saturating_sub(COARSE_STEP - 1);
        let to = (best + COARSE_STEP - 1).min(n_cand - 1);
        for j in from..=to {
            let s = score(self, j);
            if s > best_score {
                best_score = s;
                best = j;
            }
        }
        lo + best
    }
}

fn dot(a: &[f32], b: &[f32]) -> f32 {
    let mut acc = [0.0f32; 8];
    let mut ca = a.chunks_exact(8);
    let mut cb = b.chunks_exact(8);
    for (x, y) in (&mut ca).zip(&mut cb) {
        for i in 0..8 {
            acc[i] += x[i] * y[i];
        }
    }
    let mut s: f32 = acc.iter().sum();
    for (x, y) in ca.remainder().iter().zip(cb.remainder()) {
        s += x * y;
    }
    s
}

#[cfg(test)]
mod tests;
