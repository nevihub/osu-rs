//! Lock-free, monotonic, latency-compensated game clock.
//!
//! The audio callback is the master clock: it publishes its playback position
//! via a single-writer seqlock (`SeqlockSlot`) using only atomic operations.
//! Between callbacks, [`Clock::now_ms`] interpolates from a monotonic timer
//! (`TimeSource`) with gentle rate steering (PLL) so reads at 1000+ Hz are
//! smooth, strictly monotonic while playing (except on `seek`), and drift-free.

use std::sync::Arc;
use std::sync::atomic::{AtomicI64, AtomicU64, Ordering, fence};
use std::time::{Duration, Instant};

/// Monotonic nanosecond clock source.
///
/// Uses `Instant` on real devices and an injectable atomic counter on the fake
/// test device, with zero dynamic dispatch overhead.
#[derive(Clone)]
pub enum TimeSource {
    Real { origin: Instant },
    Fake(Arc<AtomicU64>),
}

impl TimeSource {
    pub fn real() -> Self {
        Self::Real {
            origin: Instant::now(),
        }
    }

    pub fn fake() -> (Self, Arc<AtomicU64>) {
        let nanos = Arc::new(AtomicU64::new(0));
        (Self::Fake(Arc::clone(&nanos)), nanos)
    }

    #[inline]
    pub fn now_ns(&self) -> u64 {
        match self {
            Self::Real { origin } => origin.elapsed().as_nanos() as u64,
            Self::Fake(nanos) => nanos.load(Ordering::Acquire),
        }
    }
}

/// Snapshot of clock interpolation parameters at a point in time.
#[derive(Clone, Copy, Debug)]
pub(crate) struct ClockSnapshot {
    pub epoch: u64,
    pub seek_epoch: u64,
    pub anchor_map_ms: f64,
    pub anchor_time_ns: u64,
    pub effective_rate: f64,
    pub playing: bool,
}

impl ClockSnapshot {
    pub const fn paused_at(map_ms: f64, at_ns: u64, epoch: u64, seek_epoch: u64) -> Self {
        Self {
            epoch,
            seek_epoch,
            anchor_map_ms: map_ms,
            anchor_time_ns: at_ns,
            effective_rate: 0.0,
            playing: false,
        }
    }

    #[inline]
    pub fn eval_at(&self, now_ns: u64) -> f64 {
        if !self.playing {
            return self.anchor_map_ms;
        }
        let dt_ns = now_ns as i128 - self.anchor_time_ns as i128;
        self.anchor_map_ms + (dt_ns as f64 / 1_000_000.0) * self.effective_rate
    }
}

/// Wait-free single-writer, lock-free multi-reader seqlock slot using only safe atomics.
///
/// Writer never blocks; readers retry only if a write occurred concurrently.
pub(crate) struct SeqlockSlot {
    seq: AtomicU64,
    epoch: AtomicU64,
    seek_epoch: AtomicU64,
    anchor_map_ms_bits: AtomicU64,
    anchor_time_ns: AtomicU64,
    effective_rate_bits: AtomicU64,
    playing: AtomicU64,
}

impl SeqlockSlot {
    pub fn new(initial: ClockSnapshot) -> Self {
        Self {
            seq: AtomicU64::new(0),
            epoch: AtomicU64::new(initial.epoch),
            seek_epoch: AtomicU64::new(initial.seek_epoch),
            anchor_map_ms_bits: AtomicU64::new(initial.anchor_map_ms.to_bits()),
            anchor_time_ns: AtomicU64::new(initial.anchor_time_ns),
            effective_rate_bits: AtomicU64::new(initial.effective_rate.to_bits()),
            playing: AtomicU64::new(u64::from(initial.playing)),
        }
    }

    /// Wait-free publish from the sole writer for this slot.
    #[inline]
    pub fn write(&self, snap: ClockSnapshot) {
        let s = self.seq.load(Ordering::Relaxed);
        // Mark odd (write in progress).
        self.seq.store(s.wrapping_add(1), Ordering::Relaxed);
        fence(Ordering::Release);

        self.epoch.store(snap.epoch, Ordering::Relaxed);
        self.seek_epoch.store(snap.seek_epoch, Ordering::Relaxed);
        self.anchor_map_ms_bits
            .store(snap.anchor_map_ms.to_bits(), Ordering::Relaxed);
        self.anchor_time_ns
            .store(snap.anchor_time_ns, Ordering::Relaxed);
        self.effective_rate_bits
            .store(snap.effective_rate.to_bits(), Ordering::Relaxed);
        self.playing
            .store(u64::from(snap.playing), Ordering::Relaxed);

        // Publish even sequence number.
        self.seq.store(s.wrapping_add(2), Ordering::Release);
    }

    /// Lock-free consistent read.
    #[inline]
    pub fn read(&self) -> ClockSnapshot {
        loop {
            let s1 = self.seq.load(Ordering::Acquire);
            if s1 & 1 != 0 {
                std::hint::spin_loop();
                continue;
            }

            let epoch = self.epoch.load(Ordering::Relaxed);
            let seek_epoch = self.seek_epoch.load(Ordering::Relaxed);
            let anchor_map_ms = f64::from_bits(self.anchor_map_ms_bits.load(Ordering::Relaxed));
            let anchor_time_ns = self.anchor_time_ns.load(Ordering::Relaxed);
            let effective_rate = f64::from_bits(self.effective_rate_bits.load(Ordering::Relaxed));
            let playing = self.playing.load(Ordering::Relaxed) != 0;

            fence(Ordering::Acquire);
            let s2 = self.seq.load(Ordering::Relaxed);
            if s1 == s2 {
                return ClockSnapshot {
                    epoch,
                    seek_epoch,
                    anchor_map_ms,
                    anchor_time_ns,
                    effective_rate,
                    playing,
                };
            }
        }
    }
}

/// Shared state between `AudioEngine`, `Mixer`, and all cloned `Clock` handles.
pub(crate) struct ClockShared {
    pub time: TimeSource,
    /// Written solely by the audio callback thread.
    pub audio_slot: SeqlockSlot,
    /// Written solely by the control thread (serialized by control mutex).
    pub ctrl_slot: SeqlockSlot,
    /// Monotonicity guard epoch (`u64::MAX` transiently during seek reset).
    floor_epoch: AtomicU64,
    /// Monotonic high-water mark as `f64::to_bits()`.
    floor_ms_bits: AtomicU64,
}

impl ClockShared {
    pub fn new(time: TimeSource) -> Self {
        let now_ns = time.now_ns();
        let init = ClockSnapshot::paused_at(0.0, now_ns, 0, 0);
        Self {
            time,
            audio_slot: SeqlockSlot::new(init),
            ctrl_slot: SeqlockSlot::new(init),
            floor_epoch: AtomicU64::new(0),
            floor_ms_bits: AtomicU64::new(f64::NEG_INFINITY.to_bits()),
        }
    }

    /// Resets the monotonicity floor for a new `seek_epoch` before publishing
    /// the new `ctrl_slot`.
    pub fn reset_floor_for_seek(&self, new_seek_epoch: u64) {
        self.floor_epoch.store(u64::MAX, Ordering::Release);
        self.floor_ms_bits
            .store(f64::NEG_INFINITY.to_bits(), Ordering::Release);
        self.floor_epoch.store(new_seek_epoch, Ordering::Release);
    }

    #[inline]
    pub fn active_snapshot(&self) -> ClockSnapshot {
        let ctrl = self.ctrl_slot.read();
        let audio = self.audio_slot.read();
        if audio.epoch == ctrl.epoch {
            audio
        } else {
            ctrl
        }
    }
}

/// Cheap, thread-safe handle to the music playback clock.
///
/// Reading [`Clock::now_ms`] uses only lock-free atomics and arithmetic.
#[derive(Clone)]
pub struct Clock {
    shared: Arc<ClockShared>,
}

impl Clock {
    pub(crate) fn new(shared: Arc<ClockShared>) -> Self {
        Self { shared }
    }

    /// Position in the music, in milliseconds, of the sound the player is
    /// hearing at this instant.
    ///
    /// - Advances at `rate` ms per real ms while playing.
    /// - Interpolated smoothly between audio callbacks from a monotonic timer.
    /// - Never moves backwards while playing except after a `seek`.
    /// - Accounts for device output delay and configured `music_offset_ms`.
    /// - Supports negative time (lead-in) and continues past the end of the track.
    #[inline]
    pub fn now_ms(&self) -> f64 {
        let now_ns = self.shared.time.now_ns();
        let snap = self.shared.active_snapshot();
        let raw_ms = snap.eval_at(now_ns);

        if !snap.playing {
            return raw_ms;
        }

        // Enforce strict monotonicity within a seek epoch without locks.
        if self.shared.floor_epoch.load(Ordering::Acquire) == snap.seek_epoch {
            let mut cur_bits = self.shared.floor_ms_bits.load(Ordering::Relaxed);
            loop {
                let cur = f64::from_bits(cur_bits);
                if raw_ms <= cur {
                    return cur;
                }
                // Re-check epoch so a concurrent seek isn't clobbered.
                if self.shared.floor_epoch.load(Ordering::Acquire) != snap.seek_epoch {
                    return raw_ms;
                }
                match self.shared.floor_ms_bits.compare_exchange_weak(
                    cur_bits,
                    raw_ms.to_bits(),
                    Ordering::Relaxed,
                    Ordering::Relaxed,
                ) {
                    Ok(_) => return raw_ms,
                    Err(actual) => cur_bits = actual,
                }
            }
        }

        raw_ms
    }
}

// Compile-time check that Clock is Send + Sync + Clone.
const _: () = {
    fn assert_traits<T: Send + Sync + Clone>() {}
    fn check() {
        assert_traits::<Clock>();
    }
    let _ = check;
};

/// Shared lock-free telemetry written by the audio callback and read by `AudioEngine::stats()`.
pub(crate) struct StatsShared {
    pub buffer_frames: AtomicU64,
    pub period_frames: AtomicU64,
    pub output_delay_ms_bits: AtomicU64,
    pub callback_count: AtomicU64,
    pub max_callback_gap_ns: AtomicU64,
    pub last_callback_ns: AtomicI64,
}

impl StatsShared {
    pub fn new(initial_buffer_frames: u32, initial_period_frames: u32) -> Self {
        Self {
            buffer_frames: AtomicU64::new(u64::from(initial_buffer_frames)),
            period_frames: AtomicU64::new(u64::from(initial_period_frames)),
            output_delay_ms_bits: AtomicU64::new(0.0f64.to_bits()),
            callback_count: AtomicU64::new(0),
            max_callback_gap_ns: AtomicU64::new(0),
            last_callback_ns: AtomicI64::new(-1),
        }
    }

    #[inline]
    pub fn record_callback(&self, now_ns: u64, frames: u32, delay_ms: f64) {
        self.callback_count.fetch_add(1, Ordering::Relaxed);
        // Only fill period_frames dynamically if the backend could not report it at open time.
        if self.period_frames.load(Ordering::Relaxed) == 0 && frames > 0 {
            self.period_frames
                .store(u64::from(frames), Ordering::Relaxed);
        }
        self.output_delay_ms_bits
            .store(delay_ms.to_bits(), Ordering::Relaxed);

        let now_i64 = now_ns as i64;
        let prev = self.last_callback_ns.swap(now_i64, Ordering::Relaxed);
        if prev >= 0 && now_i64 >= prev {
            let gap = (now_i64 - prev) as u64;
            self.max_callback_gap_ns.fetch_max(gap, Ordering::Relaxed);
        }
    }
}

/// Callbacks to wait before sampling WASAPI steady-state latency (~0.64 s at 10 ms periods).
const LATENCY_SETTLE_CALLBACKS: u32 = 64;
/// Number of samples used to compute the median steady-state total latency.
const LATENCY_SAMPLE_COUNT: usize = 64;

/// Locks onto the steady-state latency of a WASAPI stream to protect against
/// driver `IAudioClock::GetPosition` slip over long sessions.
///
/// Ported from `taiko-rs` (`src/audio.rs` `SteadyLatency`, MIT license),
/// using a fixed-size stack array so no heap allocation ever happens.
pub(crate) struct SteadyLatency {
    callbacks: u32,
    seen: [f64; LATENCY_SAMPLE_COUNT],
    seen_len: usize,
    total_secs: Option<f64>,
}

impl SteadyLatency {
    pub fn new() -> Self {
        Self {
            callbacks: 0,
            seen: [0.0; LATENCY_SAMPLE_COUNT],
            seen_len: 0,
            total_secs: None,
        }
    }

    /// Returns the output latency for a callback asked for `frames` at `sample_rate`.
    #[inline]
    pub fn of(&mut self, reported: Duration, frames: usize, sample_rate: u32) -> Duration {
        let asked_secs = frames as f64 / sample_rate.max(1) as f64;
        if let Some(total) = self.total_secs {
            return Duration::from_secs_f64((total - asked_secs).max(0.0));
        }

        self.callbacks = self.callbacks.saturating_add(1);
        if self.callbacks > LATENCY_SETTLE_CALLBACKS && self.seen_len < LATENCY_SAMPLE_COUNT {
            self.seen[self.seen_len] = reported.as_secs_f64() + asked_secs;
            self.seen_len += 1;
            if self.seen_len == LATENCY_SAMPLE_COUNT {
                // Insertion sort in-place on 64 elements: zero allocation, deterministic.
                for i in 1..LATENCY_SAMPLE_COUNT {
                    let key = self.seen[i];
                    let mut j = i;
                    while j > 0 && self.seen[j - 1] > key {
                        self.seen[j] = self.seen[j - 1];
                        j -= 1;
                    }
                    self.seen[j] = key;
                }
                self.total_secs = Some(self.seen[LATENCY_SAMPLE_COUNT / 2]);
            }
        }
        reported
    }
}
