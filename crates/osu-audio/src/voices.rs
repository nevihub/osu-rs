//! Lock-free voice triggers and looping voices shared by the game thread and the
//! audio callback.
//!
//! Nothing here allocates or locks after construction:
//!
//! * One-shot plays go through [`TriggerQueue`], a bounded lock-free queue
//!   (Vyukov's array queue: one atomic per cell, a CAS on the head or tail).
//! * Looping voices live in a fixed bank of [`LoopSlot`]s made only of atomics.
//!   The game thread claims a slot and writes the parameters; the callback
//!   notices the slot, starts playing it, and frees it again after the fade-out.

use std::cell::UnsafeCell;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, AtomicUsize, Ordering};

use crate::latency::HitStamps;
use crate::mixer::SampleBuffer;
use crate::resample::catmull_rom;

/// Number of looping voices that can run at once.
pub const MAX_LOOPS: usize = 8;
/// Capacity of the trigger queue (power of two).
pub(crate) const TRIGGER_QUEUE_CAPACITY: usize = 512;

/// Fade-in applied when a loop starts, so a sample that does not begin at zero does not click.
const LOOP_FADE_IN_MS: f64 = 2.0;
/// Fade-out applied when a loop is stopped.
pub const LOOP_FADE_OUT_MS: f64 = 8.0;
/// Playback frequency ratio limits for loops.
pub const LOOP_MIN_RATIO: f32 = 0.25;
pub const LOOP_MAX_RATIO: f32 = 4.0;

/// Left and right gain for a balance in `-1.0..=1.0`: the far channel is turned
/// down linearly, the near one stays at full level (BASS pan law, which lazer uses).
#[inline]
pub(crate) fn pan_gains(balance: f32) -> (f32, f32) {
    let b = balance.clamp(-1.0, 1.0);
    ((1.0 - b).min(1.0), (1.0 + b).min(1.0))
}

#[inline]
pub(crate) fn clean_volume(v: f32) -> f32 {
    if v.is_finite() { v.max(0.0) } else { 0.0 }
}

/// A playback frequency ratio inside the limits loops use; anything not finite plays at the file's own pitch.
#[inline]
pub(crate) fn clean_ratio(r: f32) -> f32 {
    if r.is_finite() { r.clamp(LOOP_MIN_RATIO, LOOP_MAX_RATIO) } else { 1.0 }
}

#[inline]
pub(crate) fn clean_balance(b: f32) -> f32 {
    if b.is_finite() { b.clamp(-1.0, 1.0) } else { 0.0 }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum TriggerKind {
    #[default]
    Effect,
    /// Only gameplay hits are counted in the latency breakdown.
    Hit,
    Stop,
}

/// Stops share the trigger queue so a quick Back can cancel a sound before its first callback.
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct Trigger {
    pub seek_epoch: u64,
    pub sample: u32,
    pub volume: f32,
    pub balance: f32,
    /// Playback frequency ratio (1.0 is the file's own pitch).
    pub ratio: f32,
    /// Key press stamps the game passed (zero when none) and the QPC reading when the game queued the trigger.
    pub stamps: HitStamps,
    pub queued_qpc: i64,
    pub kind: TriggerKind,
}

struct Cell {
    seq: AtomicUsize,
    data: UnsafeCell<Trigger>,
}

/// Bounded lock-free multi-producer queue of [`Trigger`]s. `push` never blocks and
/// never allocates; it returns `false` when the queue is full.
pub(crate) struct TriggerQueue {
    cells: Box<[Cell]>,
    mask: usize,
    enqueue: AtomicUsize,
    dequeue: AtomicUsize,
}

// SAFETY: a cell's data is only written by the thread that won the CAS on `enqueue`
// for that position and only read by the thread that won the CAS on `dequeue`; the
// per-cell sequence number (release/acquire) orders the two.
unsafe impl Sync for TriggerQueue {}
// SAFETY: sending the whole queue moves it to one thread, and `Trigger` is plain data.
unsafe impl Send for TriggerQueue {}

impl TriggerQueue {
    pub fn new(capacity: usize) -> Self {
        assert!(capacity.is_power_of_two() && capacity >= 2);
        let cells = (0..capacity)
            .map(|i| Cell {
                seq: AtomicUsize::new(i),
                data: UnsafeCell::new(Trigger::default()),
            })
            .collect();
        Self {
            cells,
            mask: capacity - 1,
            enqueue: AtomicUsize::new(0),
            dequeue: AtomicUsize::new(0),
        }
    }

    pub fn push(&self, t: Trigger) -> bool {
        let mut pos = self.enqueue.load(Ordering::Relaxed);
        loop {
            let cell = &self.cells[pos & self.mask];
            let seq = cell.seq.load(Ordering::Acquire);
            let dif = seq as isize - pos as isize;
            if dif == 0 {
                match self.enqueue.compare_exchange_weak(
                    pos,
                    pos.wrapping_add(1),
                    Ordering::Relaxed,
                    Ordering::Relaxed,
                ) {
                    Ok(_) => {
                        // SAFETY: winning the CAS gives this thread the cell until `seq` is published.
                        unsafe { *cell.data.get() = t };
                        cell.seq.store(pos.wrapping_add(1), Ordering::Release);
                        return true;
                    }
                    Err(p) => pos = p,
                }
            } else if dif < 0 {
                return false;
            } else {
                pos = self.enqueue.load(Ordering::Relaxed);
            }
        }
    }

    pub fn pop(&self) -> Option<Trigger> {
        let mut pos = self.dequeue.load(Ordering::Relaxed);
        loop {
            let cell = &self.cells[pos & self.mask];
            let seq = cell.seq.load(Ordering::Acquire);
            let dif = seq as isize - pos.wrapping_add(1) as isize;
            if dif == 0 {
                match self.dequeue.compare_exchange_weak(
                    pos,
                    pos.wrapping_add(1),
                    Ordering::Relaxed,
                    Ordering::Relaxed,
                ) {
                    Ok(_) => {
                        // SAFETY: winning the CAS gives this thread the cell's data.
                        let t = unsafe { *cell.data.get() };
                        cell.seq
                            .store(pos.wrapping_add(self.mask).wrapping_add(1), Ordering::Release);
                        return Some(t);
                    }
                    Err(p) => pos = p,
                }
            } else if dif < 0 {
                return None;
            } else {
                pos = self.dequeue.load(Ordering::Relaxed);
            }
        }
    }
}

const STATE_MASK: u64 = 0b11;
pub(crate) const SLOT_FREE: u64 = 0;
pub(crate) const SLOT_CLAIMED: u64 = 1;
pub(crate) const SLOT_ACTIVE: u64 = 2;
pub(crate) const SLOT_STOPPING: u64 = 3;

#[inline]
const fn pack_state(generation: u32, state: u64) -> u64 {
    ((generation as u64) << 2) | (state & STATE_MASK)
}

#[inline]
const fn unpack_state(packed: u64) -> (u32, u64) {
    ((packed >> 2) as u32, packed & STATE_MASK)
}

/// Shared parameters of one looping voice (all atomics).
pub(crate) struct LoopSlot {
    /// Packed `(generation << 2) | state` so checking generation and changing state is one atomic op.
    pub state_gen: AtomicU64,
    pub sample: AtomicU32,
    gameplay: AtomicBool,
    volume: AtomicU32,
    balance: AtomicU32,
    ratio: AtomicU32,
}

impl LoopSlot {
    fn new() -> Self {
        Self {
            state_gen: AtomicU64::new(pack_state(0, SLOT_FREE)),
            sample: AtomicU32::new(0),
            gameplay: AtomicBool::new(false),
            volume: AtomicU32::new(0),
            balance: AtomicU32::new(0),
            ratio: AtomicU32::new(1.0f32.to_bits()),
        }
    }

    pub fn set_volume(&self, v: f32) {
        self.volume.store(clean_volume(v).to_bits(), Ordering::Relaxed);
    }
    pub fn set_balance(&self, b: f32) {
        self.balance.store(clean_balance(b).to_bits(), Ordering::Relaxed);
    }
    pub fn set_ratio(&self, r: f32) {
        self.ratio.store(clean_ratio(r).to_bits(), Ordering::Relaxed);
    }
    fn volume(&self) -> f32 {
        f32::from_bits(self.volume.load(Ordering::Relaxed))
    }
    fn balance(&self) -> f32 {
        f32::from_bits(self.balance.load(Ordering::Relaxed))
    }
    fn ratio(&self) -> f32 {
        f32::from_bits(self.ratio.load(Ordering::Relaxed))
    }
}

/// The fixed bank of looping voices.
pub(crate) struct LoopBank {
    pub slots: [LoopSlot; MAX_LOOPS],
}

impl LoopBank {
    pub fn new() -> Self {
        Self {
            slots: std::array::from_fn(|_| LoopSlot::new()),
        }
    }

    /// Claims a free slot and publishes the loop. Returns `(slot, generation)`.
    pub fn start(&self, sample: u32, volume: f32, balance: f32, ratio: f32, gameplay: bool) -> Option<(u8, u32)> {
        for (i, s) in self.slots.iter().enumerate() {
            let cur = s.state_gen.load(Ordering::Acquire);
            let (generation, st) = unpack_state(cur);
            if st == SLOT_FREE
                && s.state_gen
                    .compare_exchange(
                        cur,
                        pack_state(generation, SLOT_CLAIMED),
                        Ordering::Acquire,
                        Ordering::Relaxed,
                    )
                    .is_ok()
            {
                s.sample.store(sample, Ordering::Relaxed);
                s.gameplay.store(gameplay, Ordering::Relaxed);
                s.set_volume(volume);
                s.set_balance(balance);
                s.set_ratio(ratio);
                let next_gen = generation.wrapping_add(1);
                s.state_gen
                    .store(pack_state(next_gen, SLOT_ACTIVE), Ordering::Release);
                return Some((i as u8, next_gen));
            }
        }
        None
    }

    /// The slot if `generation` is still the one that was started (handles go stale on stop).
    pub fn live(&self, slot: u8, generation: u32) -> Option<&LoopSlot> {
        let s = self.slots.get(usize::from(slot))?;
        (s.state_gen.load(Ordering::Acquire) == pack_state(generation, SLOT_ACTIVE)).then_some(s)
    }

    /// Atomically checks that `slot` is still active at `generation` and transitions it
    /// to `SLOT_STOPPING` in one CAS so a stale handle can never stop a reused slot.
    pub fn stop(&self, slot: u8, generation: u32) {
        if let Some(s) = self.slots.get(usize::from(slot)) {
            let _ = s.state_gen.compare_exchange(
                pack_state(generation, SLOT_ACTIVE),
                pack_state(generation, SLOT_STOPPING),
                Ordering::AcqRel,
                Ordering::Relaxed,
            );
        }
    }
}

/// One frame in a loop's 32.32 fixed-point position (`1.0` ratio steps it by this much).
const LOOP_ONE: u64 = 1 << 32;

/// What one loop did to its slot in the callback (kept private to the mixer).
pub(crate) struct LoopPlayer {
    pub sample: crate::SampleId,
    pub gameplay: bool,
    generation: u32,
    running: bool,
    stopping: bool,
    /// Next frame to play, 32.32 fixed point within the sample (like a one-shot `Voice`).
    pos: u64,
    env: f32,
    vol: f32,
    bal: f32,
    ratio: f32,
    tgt_vol: f32,
    tgt_bal: f32,
    tgt_ratio: f32,
    /// Cached pan gains for `cached_bal` (recomputed only when the balance actually moves).
    cached_bal: f32,
    cached_gl: f32,
    cached_gr: f32,
    pan_valid: bool,
    /// Cached `vol * gain` for `cached_vol`/`cached_gain` (the envelope still multiplies per frame).
    cached_vol: f32,
    cached_gain: f32,
    cached_g0: f32,
    g0_valid: bool,
    /// Cached fixed-point step for `cached_ratio_bits`.
    cached_ratio_bits: u32,
    cached_step: u64,
}

impl LoopPlayer {
    /// True while the loop makes sound (including its fade-out).
    pub fn is_running(&self) -> bool {
        self.running
    }

    pub fn new() -> Self {
        Self {
            sample: crate::SampleId(0),
            gameplay: false,
            generation: 0,
            running: false,
            stopping: false,
            pos: 0,
            env: 0.0,
            vol: 0.0,
            bal: 0.0,
            ratio: 1.0,
            tgt_vol: 0.0,
            tgt_bal: 0.0,
            tgt_ratio: 1.0,
            cached_bal: 0.0,
            cached_gl: 0.0,
            cached_gr: 0.0,
            pan_valid: false,
            cached_vol: 0.0,
            cached_gain: 0.0,
            cached_g0: 0.0,
            g0_valid: false,
            cached_ratio_bits: 1.0f32.to_bits(),
            cached_step: LOOP_ONE,
        }
    }

    /// Looks at the shared slot once per callback: starts, retargets or begins the fade-out.
    pub fn sync(&mut self, slot: &LoopSlot, is_loaded: impl FnOnce(crate::SampleId) -> bool) {
        let state = slot.state_gen.load(Ordering::Acquire);
        let (generation, st) = unpack_state(state);
        if st == SLOT_ACTIVE || st == SLOT_STOPPING {
            self.sample = crate::SampleId(slot.sample.load(Ordering::Relaxed));
            if !is_loaded(self.sample) {
                self.running = false;
                let _ = slot.state_gen.compare_exchange(
                    state, pack_state(generation, SLOT_FREE), Ordering::Release, Ordering::Relaxed,
                );
                return;
            }
        }
        match st {
            SLOT_ACTIVE => {
                if !self.running || self.generation != generation {
                    self.running = true;
                    self.stopping = false;
                    self.generation = generation;
                    self.gameplay = slot.gameplay.load(Ordering::Relaxed);
                    self.pos = 0;
                    self.env = 0.0;
                    self.vol = slot.volume();
                    self.bal = slot.balance();
                    self.ratio = slot.ratio();
                }
                self.tgt_vol = slot.volume();
                self.tgt_bal = slot.balance();
                self.tgt_ratio = slot.ratio();
            }
            SLOT_STOPPING => {
                if self.running {
                    self.stopping = true;
                    self.tgt_vol = slot.volume();
                    self.tgt_bal = slot.balance();
                    self.tgt_ratio = slot.ratio();
                } else {
                    // Stopped before it ever sounded (or the stream was re-opened): just free it.
                    slot.state_gen
                        .store(pack_state(generation, SLOT_FREE), Ordering::Release);
                }
            }
            _ => {}
        }
    }

    #[inline]
    fn gains(&mut self, gain: f32) -> (f32, f32, f32) {
        // Pan gains only change when the balance moves; the volume gain only when the
        // (lerping) volume or the block gain does. The envelope still applies per frame.
        let (gl, gr) = if self.pan_valid && self.cached_bal == self.bal {
            (self.cached_gl, self.cached_gr)
        } else {
            let p = pan_gains(self.bal);
            self.cached_bal = self.bal;
            self.cached_gl = p.0;
            self.cached_gr = p.1;
            self.pan_valid = true;
            p
        };
        let g0 = if self.g0_valid && self.cached_vol == self.vol && self.cached_gain == gain {
            self.cached_g0
        } else {
            let v = self.vol * gain;
            self.cached_vol = self.vol;
            self.cached_gain = gain;
            self.cached_g0 = v;
            self.g0_valid = true;
            v
        };
        let g = g0 * self.env;
        (gl, gr, g)
    }

    /// Adds `n` frames of this loop to the interleaved stereo `acc`. `sample` is `None`
    /// when the slot's sample is missing or silent (the loop then only keeps time).
    #[allow(clippy::too_many_arguments)]
    pub fn render_add(
        &mut self,
        slot: &LoopSlot,
        sample: Option<&SampleBuffer>,
        acc: &mut [f32],
        n: usize,
        gain: f32,
        device_rate: u32,
    ) {
        if !self.running {
            return;
        }
        let fade_in = (f64::from(device_rate) * LOOP_FADE_IN_MS / 1000.0).max(1.0) as f32;
        let fade_out = (f64::from(device_rate) * LOOP_FADE_OUT_MS / 1000.0).max(1.0) as f32;
        let inv_n = 1.0 / n as f32;
        let d_vol = (self.tgt_vol - self.vol) * inv_n;
        let d_bal = (self.tgt_bal - self.bal) * inv_n;
        let d_ratio = (self.tgt_ratio - self.ratio) * inv_n;

        match sample.filter(|s| s.frames >= 2) {
            Some(s) => {
                let nfr = s.frames;
                let nfr_fixed = (nfr as u64) << 32;
                let d = &s.samples[..];
                // At unit speed a settled loop only has to mix a run up to each wrap.
                let idx = (self.pos >> 32) as usize;
                if n > 0 && !self.stopping && self.env == 1.0
                    && d_vol == 0.0 && d_bal == 0.0 && d_ratio == 0.0
                    && self.ratio == 1.0 && self.pos as u32 == 0 && idx < nfr
                {
                    // Apply the first zero increments too, to preserve the sign of zero.
                    self.vol += d_vol;
                    self.bal += d_bal;
                    self.cached_ratio_bits = self.ratio.to_bits();
                    self.cached_step = LOOP_ONE;
                    let (gl, gr, g) = self.gains(gain);
                    let samples = &d.as_chunks::<2>().0[..nfr];
                    let mut dst = &mut acc.as_chunks_mut::<2>().0[..n];
                    let mut offset = idx;
                    while !dst.is_empty() {
                        let count = (nfr - offset).min(dst.len());
                        let (head, rest) = dst.split_at_mut(count);
                        for (frame, sample) in head.iter_mut().zip(&samples[offset..offset + count]) {
                            frame[0] += sample[0] * g * gl;
                            frame[1] += sample[1] * g * gr;
                        }
                        offset += count;
                        if offset == nfr {
                            offset = 0;
                        }
                        dst = rest;
                    }
                    self.pos = (offset as u64) << 32;
                    return;
                }
                for k in 0..n {
                    self.vol += d_vol;
                    self.bal += d_bal;
                    self.ratio += d_ratio;
                    if self.stopping {
                        self.env = (self.env - 1.0 / fade_out).max(0.0);
                    } else if self.env < 1.0 {
                        self.env = (self.env + 1.0 / fade_in).min(1.0);
                    }
                    // Fixed-point step for the (possibly still lerping) ratio, cached while it is unchanged.
                    let step = {
                        let bits = self.ratio.to_bits();
                        if bits == self.cached_ratio_bits {
                            self.cached_step
                        } else {
                            let st = (f64::from(self.ratio) * LOOP_ONE as f64).round() as u64;
                            self.cached_ratio_bits = bits;
                            self.cached_step = st;
                            st
                        }
                    };
                    let idx = (self.pos >> 32) as usize;
                    let i1 = idx.min(nfr - 1);
                    let frac_bits = self.pos as u32;
                    let (l, r) = if step == LOOP_ONE && frac_bits == 0 {
                        // Ratio 1.0 on whole frames: Catmull-Rom at t = 0 is the frame itself.
                        (d[i1 * 2], d[i1 * 2 + 1])
                    } else {
                        // the top 24 bits of the fraction are exact in an `f32`
                        let frac = (frac_bits >> 8) as f32 * (1.0 / 16_777_216.0);
                        let i0 = if i1 == 0 { nfr - 1 } else { i1 - 1 };
                        let i2 = if i1 + 1 >= nfr { i1 + 1 - nfr } else { i1 + 1 };
                        let i3 = if i2 + 1 >= nfr { i2 + 1 - nfr } else { i2 + 1 };
                        let l = catmull_rom(d[i0 * 2], d[i1 * 2], d[i2 * 2], d[i3 * 2], frac);
                        let r = catmull_rom(
                            d[i0 * 2 + 1],
                            d[i1 * 2 + 1],
                            d[i2 * 2 + 1],
                            d[i3 * 2 + 1],
                            frac,
                        );
                        (l, r)
                    };
                    let (gl, gr, g) = self.gains(gain);
                    acc[k * 2] += l * g * gl;
                    acc[k * 2 + 1] += r * g * gr;
                    self.pos = self.pos.wrapping_add(step);
                    while self.pos >= nfr_fixed {
                        self.pos -= nfr_fixed;
                    }
                }
            }
            None => {
                for _ in 0..n {
                    if self.stopping {
                        self.env = (self.env - 1.0 / fade_out).max(0.0);
                    }
                }
                self.vol = self.tgt_vol;
                self.bal = self.tgt_bal;
                self.ratio = self.tgt_ratio;
            }
        }

        if self.stopping && self.env <= 0.0 {
            self.running = false;
            self.stopping = false;
            slot.state_gen
                .store(pack_state(self.generation, SLOT_FREE), Ordering::Release);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn settled_loop_matches_scalar_mix_across_wraps_and_gain_changes() {
        let bank = LoopBank::new();
        let slot = &bank.slots[0];
        let frames = 37;
        let samples = (0..frames * 2).map(|i| (i as f32 - 28.0) / 64.0).collect::<Vec<_>>();
        let sample = SampleBuffer { samples: samples.into(), frames, concurrency: 1 };
        for (vol, bal) in [(0.7, -0.3), (-0.0, -0.0), (1.0, 0.45)] {
            let mut player = LoopPlayer::new();
            player.running = true;
            player.vol = vol;
            player.tgt_vol = vol;
            player.bal = bal;
            player.tgt_bal = bal;
            player.env = 1.0;
            player.pos = 29 << 32;
            let mut at = 29;
            for (n, gain) in [(8, 0.9), (377, 0.4), (1, 1.0), (480, 0.9)] {
                let mut acc: Vec<f32> = (0..2 * n).map(|i| if i % 5 == 0 { -0.0 } else { 0.125 }).collect();
                let mut expected = acc.clone();
                let (gl, gr) = pan_gains(bal + 0.0);
                let g = (vol + 0.0) * gain;
                for frame in expected.as_chunks_mut::<2>().0 {
                    frame[0] += sample.samples[at * 2] * g * gl;
                    frame[1] += sample.samples[at * 2 + 1] * g * gr;
                    at = (at + 1) % frames;
                }
                player.render_add(slot, Some(&sample), &mut acc, n, gain, 48_000);
                assert_eq!(player.pos, (at as u64) << 32);
                assert!(acc.iter().zip(&expected).all(|(a, b)| a.to_bits() == b.to_bits()));
            }
        }
    }

    #[test]
    fn pan_law_keeps_the_near_channel_and_cuts_the_far_one() {
        assert_eq!(pan_gains(0.0), (1.0, 1.0));
        assert_eq!(pan_gains(1.0), (0.0, 1.0));
        assert_eq!(pan_gains(-1.0), (1.0, 0.0));
        assert_eq!(pan_gains(0.5), (0.5, 1.0));
        assert_eq!(pan_gains(7.0), (0.0, 1.0));
    }

    #[test]
    fn trigger_queue_is_fifo_and_bounded() {
        let q = TriggerQueue::new(4);
        for i in 0..4 {
            assert!(q.push(Trigger { sample: i, ..Trigger::default() }));
        }
        assert!(!q.push(Trigger { sample: 9, ..Trigger::default() }));
        for i in 0..4 {
            assert_eq!(q.pop().unwrap().sample, i);
        }
        assert!(q.pop().is_none());
        for round in 0..20u32 {
            assert!(q.push(Trigger { sample: round, ..Trigger::default() }));
            assert_eq!(q.pop().unwrap().sample, round);
        }
    }

    #[test]
    fn trigger_queue_survives_many_producers() {
        use std::sync::Arc;
        let q = Arc::new(TriggerQueue::new(1024));
        let producers: Vec<_> = (0..4u32)
            .map(|p| {
                let q = Arc::clone(&q);
                std::thread::spawn(move || {
                    for i in 0..200u32 {
                        while !q.push(Trigger { sample: p * 1000 + i, ..Trigger::default() }) {
                            std::thread::yield_now();
                        }
                    }
                })
            })
            .collect();
        let mut seen = [0u32; 4];
        let mut total = 0;
        while total < 800 {
            if let Some(t) = q.pop() {
                let p = (t.sample / 1000) as usize;
                // Each producer's own triggers arrive in order.
                assert_eq!(t.sample % 1000, seen[p]);
                seen[p] += 1;
                total += 1;
            } else {
                std::thread::yield_now();
            }
        }
        for p in producers {
            p.join().unwrap();
        }
    }

    #[test]
    fn stale_loop_handle_cannot_stop_a_reused_slot_under_concurrency() {
        use std::sync::Arc;
        use std::sync::atomic::AtomicBool;

        let bank = Arc::new(LoopBank::new());
        // Occupy slots 1..MAX_LOOPS so slot 0 is always the slot being recycled.
        let _pin0 = bank.start(0, 1.0, 0.0, 1.0, false).unwrap();
        let mut pins = Vec::new();
        for _ in 1..MAX_LOOPS {
            pins.push(bank.start(0, 1.0, 0.0, 1.0, false).unwrap());
        }
        // Free slot 0 to begin.
        bank.stop(_pin0.0, _pin0.1);
        bank.slots[0]
            .state_gen
            .store(pack_state(_pin0.1, SLOT_FREE), Ordering::Release);

        let stale_gen = Arc::new(AtomicU32::new(0));
        let done = Arc::new(AtomicBool::new(false));

        let b2 = Arc::clone(&bank);
        let sg2 = Arc::clone(&stale_gen);
        let d2 = Arc::clone(&done);
        let stopper = std::thread::spawn(move || {
            while !d2.load(Ordering::Relaxed) {
                let g = sg2.load(Ordering::Acquire);
                if g != 0 {
                    b2.stop(0, g);
                }
            }
        });

        for iter in 0..80_000u32 {
            let (slot, g1) = bank.start(1, 1.0, 0.0, 1.0, false).expect("slot 0 must be free");
            assert_eq!(slot, 0);
            stale_gen.store(g1, Ordering::Release);
            // Give the stale stopper thread a chance to enter `stop(0, g1)`.
            std::hint::spin_loop();
            bank.stop(0, g1);
            // Simulate audio callback completing fade and freeing slot 0.
            bank.slots[0]
                .state_gen
                .store(pack_state(g1, SLOT_FREE), Ordering::Release);

            // Immediately reuse slot 0 for a brand-new loop `g2`.
            let (slot2, g2) = bank.start(2, 1.0, 0.0, 1.0, false).expect("slot 0 must be free");
            assert_eq!(slot2, 0);
            for _ in 0..8 {
                std::hint::spin_loop();
            }
            if bank.live(0, g2).is_none() {
                done.store(true, Ordering::Relaxed);
                let _ = stopper.join();
                panic!(
                    "iter {iter}: stale handle (gen {g1}) stopped reused slot 0 (gen {g2})!"
                );
            }
            bank.stop(0, g2);
            bank.slots[0]
                .state_gen
                .store(pack_state(g2, SLOT_FREE), Ordering::Release);
        }

        done.store(true, Ordering::Relaxed);
        stopper.join().unwrap();
    }

    #[test]
    fn trigger_queue_small_concurrent_wrap_preserves_every_trigger() {
        use std::sync::Arc;

        const PRODUCERS: u32 = 2;
        const PER_PRODUCER: u32 = 4;
        let q = Arc::new(TriggerQueue::new(4));
        let producers: Vec<_> = (0..PRODUCERS)
            .map(|p| {
                let q = Arc::clone(&q);
                std::thread::spawn(move || {
                    for i in 0..PER_PRODUCER {
                        let sample = p * PER_PRODUCER + i;
                        while !q.push(Trigger { sample, ..Trigger::default() }) {
                            std::thread::yield_now();
                        }
                    }
                })
            })
            .collect();
        let mut seen = Vec::new();
        while seen.len() < (PRODUCERS * PER_PRODUCER) as usize {
            if let Some(t) = q.pop() {
                seen.push(t.sample);
            } else {
                std::thread::yield_now();
            }
        }
        for producer in producers {
            producer.join().unwrap();
        }
        seen.sort_unstable();
        let expected: Vec<u32> = (0..PRODUCERS * PER_PRODUCER).collect();
        assert_eq!(seen, expected);
    }

    #[test]
    fn trigger_queue_many_producers_and_consumers_keep_each_producers_order() {
        use std::sync::Arc;
        use std::sync::atomic::{AtomicUsize, Ordering};

        const PRODUCERS: u32 = 4;
        const PER_PRODUCER: u32 = 64;
        const CONSUMERS: usize = 2;
        const TOTAL: usize = (PRODUCERS * PER_PRODUCER) as usize;
        let q = Arc::new(TriggerQueue::new(32));
        let producers: Vec<_> = (0..PRODUCERS)
            .map(|p| {
                let q = Arc::clone(&q);
                std::thread::spawn(move || {
                    for i in 0..PER_PRODUCER {
                        let sample = p * PER_PRODUCER + i;
                        while !q.push(Trigger { sample, ..Trigger::default() }) {
                            std::thread::yield_now();
                        }
                    }
                })
            })
            .collect();
        let popped = Arc::new(AtomicUsize::new(0));
        let consumers: Vec<_> = (0..CONSUMERS)
            .map(|_| {
                let q = Arc::clone(&q);
                let popped = Arc::clone(&popped);
                std::thread::spawn(move || {
                    let mut mine = Vec::new();
                    while popped.load(Ordering::Relaxed) < TOTAL {
                        match q.pop() {
                            Some(t) => {
                                popped.fetch_add(1, Ordering::Relaxed);
                                mine.push(t.sample);
                            }
                            None => std::thread::yield_now(),
                        }
                    }
                    mine
                })
            })
            .collect();
        for producer in producers {
            producer.join().unwrap();
        }
        let mut seen = Vec::new();
        for consumer in consumers {
            let mine = consumer.join().unwrap();
            let mut last = vec![None; PRODUCERS as usize];
            for &sample in &mine {
                let p = (sample / PER_PRODUCER) as usize;
                let i = sample % PER_PRODUCER;
                if let Some(previous) = last[p] {
                    assert!(
                        i > previous,
                        "producer {p} arrived out of order to one consumer: {previous} then {i}"
                    );
                }
                last[p] = Some(i);
            }
            seen.extend(mine);
        }
        seen.sort_unstable();
        let expected: Vec<u32> = (0..PRODUCERS * PER_PRODUCER).collect();
        assert_eq!(seen, expected);
    }
}
