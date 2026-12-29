//! Changes music speed while keeping its pitch. See AGENTS.md.
//!
//! Method: WSOLA (waveform-similarity overlap-add), written here in plain Rust.
//! lazer gets its tempo change from BASS_FX, whose tempo stream is SoundTouch,
//! which is also a WSOLA stretcher (see `reference/upstream/osu-framework`,
//! `TrackBass.cs`). This one differs in using Hann windows with a 50% overlap
//! and a short (20 ms) window, so no stretch of input is skipped at rates up
//! to 2.0 and a click is never dropped.
//!
//! Sharp hits (drum hits, clicks) are handled apart from the steady sound, by
//! transient/sustained separation (an idea from the time-scale literature: Duxbury,
//! Davies and Sandler on phase handling at transients; Rubber Band describes resets
//! at percussive onsets; SoundTouch has no transient handling). A streaming detector
//! finds an onset in the incoming music. A short *hole* around it (about 5 ms) is
//! replaced, in the input store, by a periodic continuation of the sound just before
//! it, so the WSOLA path stretches sustained sound only and can neither drop,
//! repeat nor double the hit. What was taken out (the hit itself) is kept as an
//! *overlay* and added to the output 1:1, with its first sharp sample at exactly
//! the output frame the straight line `input = rate * output` gives. At rate 1.0
//! (exact pass-through) nothing of this runs.
//!
//! Two ways to add the hit back, chosen per hit from the sound around it. Where the
//! sound before the hit keeps going through it (a tone, silence) and the sum cannot
//! come out louder than the hole held, the hit is only what the continuation does
//! not explain, added on top. Otherwise (a kick replacing a bass note, loud dense
//! music) the stretched sound is faded out under the hit for its ~5 ms and the hit
//! is the original sound whole, so the output never exceeds the louder of the two.
//!
//! Nothing allocates after [`Stretcher::new`]. [`Stretcher::process`] takes no
//! lock and makes no system call.
//!
//! Terms: a *frame* is one sample for every channel. Positions are in input
//! frames counted from the last [`Stretcher::reset`] (or construction).

#![cfg_attr(not(test), forbid(unsafe_code))]

use std::f64::consts::PI;

/// Slowest and fastest rate accepted by [`Stretcher::set_rate`].
pub const MIN_RATE: f64 = 0.25;
pub const MAX_RATE: f64 = 3.0;

const HALF_MS: f64 = 10.0; // output hop; the window is twice this
const SEEK_MS: f64 = 4.0; // search for the best splice within +/- this far
const PENALTY: f64 = 0.02;

// Transient handling (milliseconds; converted to frames in `new`).
const DET_SHORT_MS: f64 = 0.2; // energy window that must jump
const DET_LONG_MS: f64 = 12.0; // background it is compared with
const DET_RATIO: f64 = 8.0; // jump of the mean squared sample difference (about 9 dB)
const DET_FLOOR: f64 = 2e-5; // ...and it must exceed this (about -47 dBFS)
const PRE_MS: f64 = 0.6; // hole starts this long before the onset
const RAMP_IN_MS: f64 = 0.5;
const POST_MS: f64 = 4.5; // hole ends this long after the onset
const RAMP_OUT_MS: f64 = 1.0;
const LAG_MIN_MS: f64 = 0.5; // periodic continuation: shortest repeat length
const LAG_MAX_MS: f64 = 12.0;
const MATCH_MS: f64 = 4.0; // how much sound before the hole is matched
const JUDGE_WAIT_MS: f64 = 1.0; // wait this long after onset before judging the hole
const JUDGE_SKIP_MS: f64 = 0.5; // skip the sharp attack when fitting the continuation
const MAX_SEGS: usize = 6;
/// Continuation gain below which the sound before a hit is not trusted to go
/// on through it: the hit then replaces the stretched sound for its ~5 ms
/// (cross-faded, so the output never exceeds the louder of the two).
const GAIN_MIN: f32 = 0.95;
const HEADROOM: f32 = 1.3;

/// A taken-out hit, waiting to be added to the output.
struct Seg {
    used: bool,
    /// Absolute input frame of the onset, and of the first frame of the hole.
    p: usize,
    a: usize,
    len: usize,
    /// Frames of `data` that are final.
    avail: usize,
    /// First output frame of the hole, once fixed.
    out_start: Option<i64>,
    /// The stretched sound is faded out under the hit, which then carries the
    /// original sound whole (see `GAIN_MIN`).
    duck: bool,
    /// `len` frames, interleaved: original minus continuation.
    data: Vec<f32>,
}

/// The hole being filled while its input arrives.
struct Hole {
    a: usize,
    b: usize,
    lag: usize,
    /// Gain of the continuation: how much of the sound before the hole repeats.
    gain: f32,
    duck: bool,
    next: usize,
    seg: usize,
}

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
    /// Half-rate (pair-summed) copies for the coarse splice search, as in `find_lag`.
    ref_dec: Vec<f32>,
    cand_dec: Vec<f32>,
    cand_dec_energy: Vec<f64>,

    // Transient handling.
    transients: bool,
    ls: usize,
    ll: usize,
    pre: usize,
    rin: usize,
    post: usize,
    rout: usize,
    lag_min: usize,
    lag_max: usize,
    match_len: usize,
    judge_wait: usize,
    judge_skip: usize,
    ramp_in: Vec<f32>,
    ramp_out: Vec<f32>,
    det_live: bool,
    det_start: usize,
    /// Wrapping slots of the detector ring for the next frame and for the frame `ls` before it (no per-frame
    /// `% size` division in the detector loop).
    det_slot: usize,
    det_slot_lag: usize,
    d_ring: Vec<f32>,
    sum_s: f64,
    sum_l: f64,
    prev: Vec<f32>,
    quiet_until: usize,
    hole: Option<Hole>,
    /// An onset whose hole waits for a few more input frames before it is judged.
    pending: Option<usize>,
    segs: Vec<Seg>,
    lag_mono: Vec<f32>,
    lag_energy: Vec<f64>,
    lag_dec: Vec<f32>,
    lag_dec_energy: Vec<f64>,
    ext: Vec<f32>,
    /// Loudest frame (channel mean) of the sound matched before the last hole.
    pk_pre: f32,

    // Output bookkeeping.
    out_t: u64,
    /// Straight-line input position of the start of the next block.
    h_next: f64,
    blk_h: f64,
    blk_rate: f64,
    blk_old: f64,
    blk_new: usize,
    blk_first: bool,
    runs: [(usize, usize, f64); 2],
    nruns: usize,
}

impl Stretcher {
    /// All memory is allocated here.
    pub fn new(sample_rate: u32, channels: usize) -> Self {
        assert!(channels >= 1, "need at least one channel");
        assert!(sample_rate >= 8000, "sample rate too low");
        let hop = ((sample_rate as f64 * HALF_MS / 1000.0).round() as usize).max(16);
        let seek = ((sample_rate as f64 * SEEK_MS / 1000.0).round() as usize).max(8);
        let win = 2 * hop;
        let fr = |ms: f64| ((sample_rate as f64 * ms / 1000.0).round() as usize).max(1);
        let (ls, ll) = (fr(DET_SHORT_MS), fr(DET_LONG_MS));
        let (pre, rin, post, rout) = (fr(PRE_MS), fr(RAMP_IN_MS).min(fr(PRE_MS)), fr(POST_MS), fr(RAMP_OUT_MS));
        let (lag_min, lag_max, match_len) = (fr(LAG_MIN_MS), fr(LAG_MAX_MS), fr(MATCH_MS));
        let judge_wait = fr(JUDGE_WAIT_MS).min(post);
        let judge_skip = fr(JUDGE_SKIP_MS).min(judge_wait.saturating_sub(1));
        let hole_len = pre + post;
        let cap_frames = 4 * (win + 2 * seek) + 1024 + lag_max + match_len;
        let mut rise = vec![0.0f32; hop];
        // One coefficient per interleaved sample keeps the tail multiply contiguous.
        let mut fall = vec![0.0f32; hop * channels];
        for i in 0..hop {
            let r = 0.5 * (1.0 - (PI * i as f64 / hop as f64).cos());
            rise[i] = r as f32;
            fall[i * channels..(i + 1) * channels].fill(1.0 - rise[i]);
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
            ref_dec: vec![0.0; hop / 2 + 1],
            cand_dec: vec![0.0; cand_len / 2 + 1],
            cand_dec_energy: vec![0.0; cand_len / 2 + 2],
            transients: true,
            ls,
            ll,
            pre,
            rin,
            post,
            rout,
            lag_min,
            lag_max,
            match_len,
            judge_wait,
            judge_skip,
            ramp_in: (0..rin).map(|k| (0.5 * (1.0 - (PI * (k as f64 + 0.5) / rin as f64).cos())) as f32).collect(),
            ramp_out: (0..rout).map(|k| (0.5 * (1.0 + (PI * (k as f64 + 0.5) / rout as f64).cos())) as f32).collect(),
            det_live: false,
            det_start: 0,
            det_slot: 0,
            det_slot_lag: 0,
            d_ring: vec![0.0; ls + ll],
            sum_s: 0.0,
            sum_l: 0.0,
            prev: vec![0.0; channels],
            quiet_until: 0,
            hole: None,
            pending: None,
            segs: (0..MAX_SEGS)
                .map(|_| Seg { used: false, p: 0, a: 0, len: 0, avail: 0, out_start: None, duck: false, data: vec![0.0; hole_len * channels] })
                .collect(),
            lag_mono: vec![0.0; match_len + lag_max + 8],
            lag_energy: vec![0.0; match_len + lag_max + 9],
            lag_dec: vec![0.0; (match_len + lag_max) / 2 + 2],
            lag_dec_energy: vec![0.0; (match_len + lag_max) / 2 + 3],
            ext: vec![0.0; hole_len],
            pk_pre: 0.0,
            out_t: 0,
            h_next: 0.0,
            blk_h: 0.0,
            blk_rate: 1.0,
            blk_old: 0.0,
            blk_new: 0,
            blk_first: true,
            runs: [(0, 0, 0.0); 2],
            nruns: 0,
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
        self.det_live = false;
        self.hole = None;
        self.pending = None;
        for g in &mut self.segs {
            g.used = false;
        }
        self.quiet_until = 0;
        self.out_t = 0;
        self.h_next = 0.0;
        self.blk_h = 0.0;
        self.blk_old = 0.0;
        self.blk_new = 0;
        self.blk_first = true;
        self.nruns = 0;
    }

    /// Output hop in frames (10 ms). `process` makes sound in hops, and the
    /// splice state of [`Stretcher::source_position`] changes at hop edges.
    pub fn hop_frames(&self) -> usize {
        self.hop
    }

    /// Switches transient handling (on by default). Off, sharp hits are
    /// stretched like everything else (and can be lost or doubled).
    pub fn set_transients(&mut self, on: bool) {
        self.transients = on;
    }

    pub fn transients(&self) -> bool {
        self.transients
    }

    /// The input position (frames since the last reset) whose sound the most
    /// recently delivered output frame carries. Fractional during a splice:
    /// inside a cross-fade it is the weighted mean of the two sources
    /// `(1 - w) * (old + i) + w * (new + i)`, `w` being the fade weight of that
    /// frame. Inside a taken-out hit (see the module doc) it is the exact input
    /// frame of that hit, because the hit is passed through 1:1. 0.0 before the
    /// first frame. This is the position of the frame itself;
    /// [`Stretcher::source_position`] is the playhead, one frame later.
    pub fn heard_position(&self) -> f64 {
        if !self.started {
            return 0.0;
        }
        let i = self.out_read.clamp(1, self.hop) - 1;
        for &(lo, hi, at) in &self.runs[..self.nruns] {
            if (lo..hi).contains(&i) {
                return at + (i - lo) as f64;
            }
        }
        let new = self.blk_new as f64;
        let w = if self.blk_first { 1.0 } else { f64::from(self.rise[i]) };
        self.blk_old + i as f64 + w * (new - self.blk_old)
    }

    /// Where the straight line `input = rate * output` (integrated over rate
    /// changes, starting at 0 at the last reset) puts the most recently
    /// delivered output frame. Sharp hits are passed through at exactly this
    /// position, so this is the clock to line hits up with; the sustained
    /// sound wanders around it by the splice search (a few ms).
    pub fn straight_position(&self) -> f64 {
        if !self.started {
            return 0.0;
        }
        let i = self.out_read.clamp(1, self.hop) - 1;
        self.blk_h + self.blk_rate * i as f64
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
        if !self.started {
            // First window: start at 0, no splice.
            self.ensure(win, 0, read);
            let c = 0usize;
            let b = self.index(c);
            self.out_q.copy_from_slice(&self.buf[b * ch..(b + hop) * ch]);
            self.store_tail(c);
            self.blk_first = true;
            self.blk_old = c as f64;
            self.blk_new = c;
            self.blk_h = 0.0;
            self.blk_rate = self.rate;
            self.h_next = self.rate * hop as f64;
            self.ref_pos = c + hop;
            self.last_start = c;
            // Window j is centred so that output block j sits at the right
            // music time: start = h_next + (rate - 1) * hop.
            self.pos = self.h_next + (self.rate - 1.0) * hop as f64;
            self.started = true;
        } else {
            // Re-anchor the WSOLA read position to the straight line for the current
            // rate so a rate step never leaves sustained sound permanently offset.
            self.pos = self.h_next + (self.rate - 1.0) * hop as f64;
            let nominal = self.pos.round().max(0.0) as usize;
            let lo = nominal.saturating_sub(self.seek).max(self.base);
            let hi = (nominal + self.seek).max(lo);
            let nominal = nominal.clamp(lo, hi);
            let next_h = if exact {
                (self.ref_pos + hop) as f64
            } else {
                self.h_next + self.rate * hop as f64
            };
            let future_lo = (next_h + (MIN_RATE - 1.0) * hop as f64)
                .floor()
                .max(0.0) as usize;
            let keep = self
                .ref_pos
                .min(lo)
                .min(future_lo.saturating_sub(self.seek));
            let need = hi.max(self.ref_pos) + win;
            self.ensure(need, keep, read);

            let c = if exact {
                self.ref_pos
            } else {
                self.best_start(lo, hi, nominal)
            };
            let b = self.index(c);
            self.blk_first = false;
            self.blk_old = self.ref_pos as f64;
            self.blk_new = c;
            if exact {
                // Continue the straight line from where it was and slew it onto the audio position over this
                // block, so the reported position does not jump when stepping back to 1.0x. Steady 1.0x has
                // h_next == ref_pos, so the rate is exactly 1.
                let target = (c + hop) as f64;
                let slew = (target - self.h_next) / hop as f64;
                self.blk_h = self.h_next;
                self.blk_rate = if slew > 0.25 { slew } else { 1.0 };
                if slew <= 0.25 {
                    self.blk_h = self.ref_pos as f64;
                }
                self.h_next = target;
            } else {
                self.blk_h = self.h_next;
                self.blk_rate = self.rate;
                self.h_next += self.rate * hop as f64;
            }
            if c == self.ref_pos {
                // The continuation is contiguous: splice is the signal itself.
                self.out_q.copy_from_slice(&self.buf[b * ch..(b + hop) * ch]);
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
                self.pos = self.h_next + (self.rate - 1.0) * hop as f64;
            }
        }
        self.add_overlays();
        self.out_t += hop as u64;
        self.out_read = 0;
        self.out_len = hop;
    }

    /// `keep` lowered so that the sound a hole is still copied from stays stored.
    fn keep_bound(&self, keep: usize) -> usize {
        match &self.hole {
            Some(h) => keep.min(h.next.saturating_sub(h.lag)),
            None => keep,
        }
    }

    /// Adds the taken-out hits that fall in the hop just made (output frames
    /// `out_t .. out_t + hop`), fixing where each one goes the first time.
    fn add_overlays(&mut self) {
        let ch = self.channels;
        let t0 = self.out_t as i64;
        let t1 = t0 + self.hop as i64;
        self.nruns = 0;
        for gi in 0..self.segs.len() {
            if !self.segs[gi].used {
                continue;
            }
            let (p, a, len, avail) = {
                let g = &self.segs[gi];
                (g.p, g.a, g.len, g.avail)
            };
            let start = match self.segs[gi].out_start {
                Some(st) => st,
                None => {
                    // The onset lands on the straight line; the rest goes 1:1 around it.
                    let o = t0 as f64 + (p as f64 - self.blk_h) / self.blk_rate;
                    let st = o.round() as i64 - (p - a) as i64;
                    if st >= t1 {
                        continue;
                    }
                    self.segs[gi].out_start = Some(st);
                    st
                }
            };
            let lo = start.max(t0);
            let hi = (start + avail as i64).min(t1);
            if hi > lo {
                let g = &self.segs[gi];
                for t in lo..hi {
                    let k = (t - start) as usize;
                    let o = (t - t0) as usize;
                    let keep = if g.duck { 1.0 - self.ramp(k, len) } else { 1.0 };
                    for c in 0..ch {
                        self.out_q[o * ch + c] = keep * self.out_q[o * ch + c] + g.data[k * ch + c];
                    }
                }
                if self.nruns < self.runs.len() {
                    self.runs[self.nruns] = ((lo - t0) as usize, (hi - t0) as usize, (a as i64 + lo - start) as f64);
                    self.nruns += 1;
                }
            }
            let open = self.hole.as_ref().is_some_and(|h| h.seg == gi);
            if start + avail as i64 <= t1 && !open {
                self.segs[gi].used = false;
            }
        }
    }

    /// Weight of a hole's frame `k` of `len`: 0 outside, ramps at both ends, 1 inside.
    fn ramp(&self, k: usize, len: usize) -> f32 {
        let r_in = if k < self.rin { self.ramp_in[k] } else { 1.0 };
        let out_start = len.saturating_sub(self.rout);
        let r_out = if k >= out_start {
            let idx = (k - out_start) + self.rout.saturating_sub(len);
            if idx < self.rout {
                self.ramp_out[idx]
            } else {
                0.0
            }
        } else {
            1.0
        };
        r_in.min(r_out)
    }

    /// Called with every batch of new input frames (absolute `from..to`).
    fn after_read(&mut self, from: usize, to: usize) {
        let active = self.transients && (self.rate - 1.0).abs() >= 1e-9;
        if !active {
            self.det_live = false;
            self.pending = None;
            if let Some(h) = self.hole.take() {
                // Keep what was filled; the rest of the hit stays in the sound.
                // Preserve `g.len` so `ramp` matches the weights `fill_hole` applied.
                let g = &mut self.segs[h.seg];
                g.avail = h.next - h.a;
                g.used = g.avail > 0;
            }
            return;
        }
        let ch = self.channels;
        if !self.det_live {
            self.det_live = true;
            self.det_start = from;
            let size = self.ls + self.ll;
            self.det_slot = from % size;
            self.det_slot_lag = (self.det_slot + size - self.ls % size) % size;
            self.sum_s = 0.0;
            self.sum_l = 0.0;
            self.d_ring.fill(0.0);
            for k in 0..ch {
                self.prev[k] = if from > self.base { self.buf[(from - self.base - 1) * ch + k] } else { 0.0 };
            }
            self.quiet_until = from;
        }
        if let Some(p) = self.pending.take() {
            self.open_hole(p, to);
        }
        let size = self.ls + self.ll;
        let (ls, ll) = (self.ls, self.ll);
        for n in from..to {
            let idx = n - self.base;
            let mut d = 0.0f32;
            for k in 0..ch {
                let v = self.buf[idx * ch + k];
                let df = v - self.prev[k];
                d += df * df;
                self.prev[k] = v;
            }
            d /= ch as f32;
            let slot = self.det_slot;
            let d_l_out = f64::from(self.d_ring[slot]);
            let d_s_out = if n >= ls { f64::from(self.d_ring[self.det_slot_lag]) } else { 0.0 };
            self.sum_s = (self.sum_s + f64::from(d) - d_s_out).max(0.0);
            self.sum_l = (self.sum_l + d_s_out - d_l_out).max(0.0);
            self.d_ring[slot] = d;
            if n >= self.det_start + size
                && n >= self.quiet_until
                && self.hole.is_none()
                && self.pending.is_none()
                && self.sum_s / ls as f64 > DET_RATIO * (self.sum_l / ll as f64) + DET_FLOOR
            {
                self.begin_hole(n, to, slot);
            }
            self.det_slot = if slot + 1 >= size { 0 } else { slot + 1 };
            let lag_next = self.det_slot_lag + 1;
            self.det_slot_lag = if lag_next >= size { 0 } else { lag_next };
        }
        self.fill_hole(to);
    }

    /// An onset was detected with the newest frame `n` (in detector-ring slot `slot_n`): find its first
    /// sharp frame (walking the ring backwards with wrapping slots, no divisions), pick the repeat length
    /// and open a hole.
    fn begin_hole(&mut self, n: usize, arrived: usize, slot_n: usize) {
        let size = self.ls + self.ll;
        let step_back = |slot: usize| if slot == 0 { size - 1 } else { slot - 1 };
        let mut peak = 0.0f32;
        let mut slot = slot_n;
        for _ in 0..self.ls {
            peak = peak.max(self.d_ring[slot]);
            slot = step_back(slot);
        }
        // Slot of frame `n - (ls - 1)`, then forwards as `i` counts down to 0.
        let mut slot = slot_n;
        for _ in 1..self.ls {
            slot = step_back(slot);
        }
        let mut p = n;
        for i in (0..self.ls).rev() {
            if self.d_ring[slot] >= 0.1 * peak {
                p = n - i;
                break;
            }
            slot = if slot + 1 >= size { 0 } else { slot + 1 };
        }
        self.quiet_until = n + self.ls;
        self.open_hole(p, arrived);
    }

    /// Opens the hole for an onset at input frame `p`, once `judge_wait` frames of it
    /// have arrived to judge it by (`arrived` is the end of the input held).
    fn open_hole(&mut self, p: usize, arrived: usize) {
        if arrived < p + self.judge_wait {
            self.pending = Some(p);
            return;
        }
        if p < self.pre {
            return;
        }
        let a = p - self.pre;
        if a < self.base + self.match_len + self.lag_min {
            return;
        }
        let lag_max = self.lag_max.min(a - self.base - self.match_len);
        let Some(si) = self.segs.iter().position(|g| !g.used) else { return };
        let len = self.pre + self.post;
        let (lag, gain_pre) = self.find_lag(a, lag_max);
        let (gain_hole, roomy) = self.judge_hole(a, p, a + len, lag, arrived);
        let judged = gain_pre.min(gain_hole);
        let duck = judged < GAIN_MIN || !roomy;
        let gain = if duck { 1.0 } else { judged };
        let g = &mut self.segs[si];
        g.used = true;
        g.p = p;
        g.a = a;
        g.len = len;
        g.avail = 0;
        g.out_start = None;
        g.duck = duck;
        self.hole = Some(Hole { a, b: a + len, lag, gain, duck, next: a, seg: si });
        self.quiet_until = a + len + self.pre;
    }

    /// Repeat length (frames) at which the sound just before `a` best matches itself.
    fn find_lag(&mut self, a: usize, lag_max: usize) -> (usize, f32) {
        let ch = self.channels;
        let m = self.match_len;
        let total = m + lag_max;
        let s0 = a - total - self.base;
        for i in 0..total {
            let mut v = 0.0;
            for k in 0..ch {
                v += self.buf[(s0 + i) * ch + k];
            }
            self.lag_mono[i] = v;
        }
        self.lag_energy[0] = 0.0;
        for i in 0..total {
            let v = f64::from(self.lag_mono[i]);
            self.lag_energy[i + 1] = self.lag_energy[i] + v * v;
        }
        let target = &self.lag_mono[lag_max..lag_max + m];
        self.pk_pre = target.iter().fold(0.0f32, |a, v| a.max(v.abs())) / ch as f32;
        // Coarse: both sounds halved in rate (sum of frame pairs, same end alignment
        // for every even lag), then the best few lags are refined at full rate.
        let half = total / 2;
        let off = total - 2 * half; // keep the pairs aligned to the end of the window
        for i in 0..half {
            self.lag_dec[i] = self.lag_mono[off + 2 * i] + self.lag_mono[off + 2 * i + 1];
        }
        self.lag_dec_energy[0] = 0.0;
        for i in 0..half {
            let v = f64::from(self.lag_dec[i]);
            self.lag_dec_energy[i + 1] = self.lag_dec_energy[i] + v * v;
        }
        let md = m / 2;
        let tgt_dec = half - md;
        let mut best_dec = (self.lag_min / 2).max(1);
        let mut best_dec_score = f64::NEG_INFINITY;
        for ld in (self.lag_min / 2).max(1)..=(lag_max / 2) {
            let at = tgt_dec - ld;
            let dp = f64::from(dot(&self.lag_dec[tgt_dec..tgt_dec + md], &self.lag_dec[at..at + md]));
            let e = self.lag_dec_energy[at + md] - self.lag_dec_energy[at];
            let score = dp / (e + 1e-12).sqrt();
            if score > best_dec_score {
                best_dec_score = score;
                best_dec = ld;
            }
        }
        let mut best = self.lag_min;
        let mut best_gain = 0.0f64;
        let mut best_score = f64::NEG_INFINITY;
        let from = (2 * best_dec).saturating_sub(2).max(self.lag_min);
        let to = (2 * best_dec + 2).min(lag_max);
        for lag in from..=to {
            let at = lag_max - lag;
            let dp = f64::from(dot(target, &self.lag_mono[at..at + m]));
            let e = self.lag_energy[at + m] - self.lag_energy[at];
            let score = dp / (e + 1e-12).sqrt();
            if score > best_score {
                best_score = score;
                best = lag;
                best_gain = dp / (e + 1e-12);
            }
        }
        // Least-squares gain of the repeat, kept in 0..=1: a tone repeats fully,
        // noise hardly at all (then the hit carries the sound with it).
        (best, best_gain.clamp(0.0, 1.0) as f32)
    }

    /// Unit-gain repeat of the sound before the hole over its arrived frames
    /// (channel mean), into `ext`; returns how many frames.
    fn fill_ext(&mut self, a: usize, b: usize, lag: usize, arrived: usize) -> usize {
        let end = b.min(arrived);
        let inv = 1.0 / self.channels as f32;
        for n in a..end {
            let k = n - a;
            self.ext[k] = if k >= lag { self.ext[k - lag] } else { self.mono_at(n - lag) * inv };
        }
        end.saturating_sub(a)
    }

    /// Gain of the repeat judged on the hole itself: the sound just before a hit
    /// often does not continue through it (a kick replacing a bass note), and
    /// then repeating it would add sound that is not there. Least squares over
    /// the arrived frames from the onset on; 1.0 if too few have arrived.
    /// Also tells whether predicted sound plus hit stay within the loudness the
    /// hole held (beyond a margin they would land on each other's peaks).
    fn judge_hole(&mut self, a: usize, p: usize, b: usize, lag: usize, arrived: usize) -> (f32, bool) {
        let cnt = self.fill_ext(a, b, lag, arrived);
        if a + cnt < p + self.judge_wait {
            return (0.0, false);
        }
        let inv = 1.0 / self.channels as f32;
        let (mut dp, mut ee) = (0.0f64, 0.0f64);
        // From 0.5 ms after the onset: the sharp attack itself would skew the fit.
        for k in (p - a + self.judge_skip)..cnt {
            let x = self.mono_at(a + k) * inv;
            dp += f64::from(x) * f64::from(self.ext[k]);
            ee += f64::from(self.ext[k]).powi(2);
        }
        let gain = (dp / (ee + 1e-12)).clamp(0.0, 1.0) as f32;
        let (mut pk_f, mut pk_r, mut pk_x) = (0.0f32, 0.0f32, 0.0f32);
        for k in 0..cnt {
            let x = self.mono_at(a + k) * inv;
            pk_f = pk_f.max((gain * self.ext[k]).abs());
            pk_r = pk_r.max((x - gain * self.ext[k]).abs());
            pk_x = pk_x.max(x.abs());
        }
        (gain, self.pk_pre.max(pk_f) + pk_r <= (HEADROOM * pk_x).max(1.0))
    }

    fn mono_at(&self, abs: usize) -> f32 {
        let ch = self.channels;
        let i = abs - self.base;
        (0..ch).map(|k| self.buf[i * ch + k]).sum()
    }

    /// Replaces the arrived frames of the open hole (up to absolute `avail_end`)
    /// by the periodic continuation and stores the difference in its overlay.
    fn fill_hole(&mut self, avail_end: usize) {
        let Some(h) = &self.hole else { return };
        let (a, b, lag, gain, duck, next, si) = (h.a, h.b, h.lag, h.gain, h.duck, h.next, h.seg);
        let end = b.min(avail_end);
        let ch = self.channels;
        let len = b - a;
        for n in next..end {
            let k = n - a;
            let hh = self.ramp(k, len);
            let idx = n - self.base;
            for c in 0..ch {
                let orig = self.buf[idx * ch + c];
                let fx = self.buf[(idx - lag) * ch + c];
                if duck {
                    // The hit is the whole original; the stretched sound gets a repeat.
                    self.buf[idx * ch + c] = orig + hh * (gain * fx - orig);
                    self.segs[si].data[k * ch + c] = hh * orig;
                } else {
                    let r = hh * (orig - gain * fx);
                    self.buf[idx * ch + c] = orig - r;
                    self.segs[si].data[k * ch + c] = r;
                }
            }
        }
        if end > next {
            self.segs[si].avail = end - a;
        }
        if end >= b {
            self.hole = None;
        } else if let Some(h) = &mut self.hole {
            h.next = end;
        }
    }

    /// Faded-out second half of the window starting at absolute `c`.
    fn store_tail(&mut self, c: usize) {
        let ch = self.channels;
        let b = self.index(c + self.hop);
        let src = &self.buf[b * ch..(b + self.hop) * ch];
        for ((dst, &sample), &weight) in self.tail.iter_mut().zip(src).zip(&self.fall) {
            *dst = weight * sample;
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
            let keep = self.keep_bound(keep);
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
            let end = self.base + self.len;
            self.after_read(end - want, end);
        }
        // Compact even when nothing more was needed, to keep headroom.
        let keep = self.keep_bound(keep);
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
        let n_cand = hi - lo + 1;
        let nom_rel = nominal - lo;
        // Full-rate score for the refine candidates only: window energy computed directly per candidate
        // (a handful of candidates, four independent accumulators) instead of a whole-span prefix-sum
        // chain whose latency the old coarse pass amortized but the refine cannot.
        let score = |this: &Self, j: usize| -> f64 {
            let d = dot(&this.ref_mono[..hop], &this.cand_mono[j..j + hop]) as f64;
            let seg = &this.cand_mono[j..j + hop];
            let (chunks, rem) = seg.as_chunks::<4>();
            let mut acc = [0.0f64; 4];
            for c in chunks {
                for (i, &v) in c.iter().enumerate() {
                    let v = f64::from(v);
                    acc[i] += v * v;
                }
            }
            let mut e = acc[0] + acc[1] + acc[2] + acc[3];
            for &v in rem {
                let v = f64::from(v);
                e += v * v;
            }
            let dist = (j as f64 - nom_rel as f64).abs() / this.seek as f64;
            d / (e + 1e-9).sqrt() - PENALTY * dist
        };
        // Coarse search at half rate, mirroring `find_lag`: both sounds pair-summed (aligned to `lo`, so
        // every even candidate shares the decimation), scored against the decimated energy prefix. The
        // best few are then refined at full rate within +/- 2 frames of the coarse winner.
        let half_hop = hop / 2;
        for i in 0..half_hop {
            self.ref_dec[i] = self.ref_mono[2 * i] + self.ref_mono[2 * i + 1];
        }
        let half_span = span / 2;
        for i in 0..half_span {
            self.cand_dec[i] = self.cand_mono[2 * i] + self.cand_mono[2 * i + 1];
        }
        self.cand_dec_energy[0] = 0.0;
        for i in 0..half_span {
            let v = f64::from(self.cand_dec[i]);
            self.cand_dec_energy[i + 1] = self.cand_dec_energy[i] + v * v;
        }
        let d_max = (n_cand - 1) / 2;
        let mut best_dec = (nom_rel / 2).min(d_max);
        let mut best_dec_score = f64::NEG_INFINITY;
        // Every second decimated candidate (every 4th frame, the old coarse grid): at half rate that is
        // half the multiply-adds of the full-rate coarse pass this replaces. The pair-sum smoothing widens
        // correlation peaks, so the +/- 2 full-rate refine below still lands on the peak the grid found.
        let mut d = 0usize;
        loop {
            let dp = f64::from(dot(&self.ref_dec[..half_hop], &self.cand_dec[d..d + half_hop]));
            let e = self.cand_dec_energy[d + half_hop] - self.cand_dec_energy[d];
            let dist = ((2 * d) as f64 - nom_rel as f64).abs() / self.seek as f64;
            let s = dp / (e + 1e-12).sqrt() - PENALTY * dist;
            if s > best_dec_score {
                best_dec_score = s;
                best_dec = d;
            }
            if d >= d_max {
                break;
            }
            d = (d + 2).min(d_max);
        }
        let mut best = nom_rel.min(n_cand - 1);
        let mut best_score = f64::NEG_INFINITY;
        let from = (2 * best_dec).saturating_sub(2);
        let to = (2 * best_dec + 2).min(n_cand - 1);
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
    let (ca, ra) = a.as_chunks::<8>();
    let (cb, rb) = b.as_chunks::<8>();
    for (x, y) in ca.iter().zip(cb) {
        for i in 0..8 {
            acc[i] += x[i] * y[i];
        }
    }
    let mut s: f32 = acc.iter().sum();
    for (x, y) in ra.iter().zip(rb) {
        s += x * y;
    }
    s
}

#[cfg(test)]
mod tests;
