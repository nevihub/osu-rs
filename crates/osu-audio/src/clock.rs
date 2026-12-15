//! Monotonic, latency-compensated game clock.
//!
//! The audio callback is the master clock: it publishes its playback position
//! via a single-writer seqlock (`SeqlockSlot`) using only atomic operations.
//! Between callbacks, [`Clock::now_ms`] interpolates from a monotonic timer
//! (`TimeSource`) with gentle rate steering (PLL) so reads at 1000+ Hz are
//! smooth, strictly monotonic while playing (except on `seek`), and drift-free.
//!
//! Progress guarantee: the audio callback only ever calls `SeqlockSlot::write`
//! (wait-free, no lock, no allocation). It never reads the clock and never takes
//! the monotonic-floor spin lock. Game-thread readers are not lock-free: a seqlock
//! read retries while a write is in flight, and `now_ms_and_time_ns` and
//! `reset_floor_for_seek` take a short spin lock (a few instructions) on the
//! floor. A reader can therefore spin if the holder is preempted, but that only
//! delays game-side threads, never the audio callback.

use std::sync::Arc;
use std::sync::atomic::{AtomicI64, AtomicU32, AtomicU64, Ordering, fence};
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

    /// Signed nanoseconds from the source's origin to `at`. `None` on the fake source, which has no `Instant`s.
    pub fn ns_at(&self, at: Instant) -> Option<i128> {
        match self {
            Self::Real { origin } => Some(match at.checked_duration_since(*origin) {
                Some(d) => d.as_nanos() as i128,
                None => -(origin.duration_since(at).as_nanos() as i128),
            }),
            Self::Fake(_) => None,
        }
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
    /// Next buffered speed change, with the time it reaches the speakers.
    pub next_rate: Option<(u64, f64)>,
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
            next_rate: None,
            playing: false,
        }
    }

    #[inline]
    pub fn eval_at(&self, now_ns: i128) -> f64 {
        if !self.playing {
            return self.anchor_map_ms;
        }
        let dt_ns = now_ns - self.anchor_time_ns as i128;
        let mut pos = self.anchor_map_ms + (dt_ns as f64 / 1_000_000.0) * self.effective_rate;
        if let Some((at_ns, rate)) = self.next_rate {
            let after = (now_ns - at_ns as i128).max(0);
            pos += (after as f64 / 1_000_000.0) * (rate - self.effective_rate);
        }
        pos
    }
}

/// Single-writer seqlock slot using only safe atomics.
///
/// The writer is wait-free (never blocks). Readers are not lock-free: they retry
/// (spin) while a write is in flight, so a writer preempted mid-write stalls them.
pub(crate) struct SeqlockSlot {
    seq: AtomicU64,
    epoch: AtomicU64,
    seek_epoch: AtomicU64,
    anchor_map_ms_bits: AtomicU64,
    anchor_time_ns: AtomicU64,
    effective_rate_bits: AtomicU64,
    next_rate_ns: AtomicU64, // u64::MAX when no change is queued
    next_rate_bits: AtomicU64,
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
            next_rate_ns: AtomicU64::new(initial.next_rate.map_or(u64::MAX, |v| v.0)),
            next_rate_bits: AtomicU64::new(initial.next_rate.map_or(0, |v| v.1.to_bits())),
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
        let (at_ns, rate) = snap.next_rate.unwrap_or((u64::MAX, 0.0));
        self.next_rate_ns.store(at_ns, Ordering::Relaxed);
        self.next_rate_bits.store(rate.to_bits(), Ordering::Relaxed);
        self.playing.store(u64::from(snap.playing), Ordering::Relaxed);

        // Publish even sequence number.
        self.seq.store(s.wrapping_add(2), Ordering::Release);
    }

    /// Consistent read; spins while a write is in flight (see the type docs).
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
            let at_ns = self.next_rate_ns.load(Ordering::Relaxed);
            let rate = f64::from_bits(self.next_rate_bits.load(Ordering::Relaxed));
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
                    next_rate: (at_ns != u64::MAX).then_some((at_ns, rate)),
                    playing,
                };
            }
        }
    }
}

/// Low bit of `floor_state` serializes floor updates against `reset_floor_for_seek`.
const FLOOR_LOCK_BIT: u64 = 1;
const FLOOR_EPOCH_MASK: u64 = !FLOOR_LOCK_BIT;

/// Shared state between `AudioEngine`, `Mixer`, and all cloned `Clock` handles.
pub(crate) struct ClockShared {
    pub time: TimeSource,
    /// Written solely by the audio callback thread.
    pub audio_slot: SeqlockSlot,
    /// Written solely by the control thread (serialized by control mutex).
    pub ctrl_slot: SeqlockSlot,
    /// Packed `(seek_epoch << 1) | lock_bit` tying `floor_ms_bits` atomically to `seek_epoch`.
    floor_state: AtomicU64,
    /// Monotonic high-water mark as `f64::to_bits()`, touched only while `FLOOR_LOCK_BIT` is held.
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
            floor_state: AtomicU64::new(0),
            floor_ms_bits: AtomicU64::new(f64::NEG_INFINITY.to_bits()),
        }
    }

    /// Resets the monotonicity floor for a new `seek_epoch` before publishing
    /// the new `ctrl_slot`.
    pub fn reset_floor_for_seek(&self, new_seek_epoch: u64) {
        let target = new_seek_epoch << 1;
        loop {
            let st = self.floor_state.load(Ordering::Acquire);
            if st & FLOOR_LOCK_BIT != 0 {
                std::hint::spin_loop();
                continue;
            }
            if self
                .floor_state
                .compare_exchange_weak(
                    st,
                    st | FLOOR_LOCK_BIT,
                    Ordering::Acquire,
                    Ordering::Relaxed,
                )
                .is_ok()
            {
                self.floor_ms_bits
                    .store(f64::NEG_INFINITY.to_bits(), Ordering::Relaxed);
                self.floor_state.store(target, Ordering::Release);
                return;
            }
        }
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

    /// Reads `(map_ms, now_ns)` consistently: snapshot is read before `now_ns` so
    /// `dt` is never negative, and the monotonic floor is tied atomically to `seek_epoch`.
    #[inline]
    pub fn now_ms_and_time_ns(&self) -> (f64, u64) {
        let snap = self.active_snapshot();
        let now_ns = self.time.now_ns();
        let raw_ms = snap.eval_at(now_ns as i128);

        if !snap.playing {
            return (raw_ms, now_ns);
        }

        let unlocked = snap.seek_epoch << 1;
        let locked = unlocked | FLOOR_LOCK_BIT;
        loop {
            let st = self.floor_state.load(Ordering::Acquire);
            if (st & FLOOR_EPOCH_MASK) != unlocked {
                // A concurrent seek moved the floor to another epoch; never clobber it.
                return (raw_ms, now_ns);
            }
            if st == unlocked
                && self
                    .floor_state
                    .compare_exchange_weak(unlocked, locked, Ordering::Acquire, Ordering::Relaxed)
                    .is_ok()
            {
                let cur = f64::from_bits(self.floor_ms_bits.load(Ordering::Relaxed));
                let res = if raw_ms > cur {
                    self.floor_ms_bits.store(raw_ms.to_bits(), Ordering::Relaxed);
                    raw_ms
                } else {
                    cur
                };
                self.floor_state.store(unlocked, Ordering::Release);
                return (res, now_ns);
            }
            std::hint::spin_loop();
        }
    }
}

/// Cheap, thread-safe handle to the music playback clock.
///
/// Reading [`Clock::now_ms`] uses atomics and arithmetic plus a short spin lock on
/// the monotonic floor (not lock-free; the audio callback never takes it).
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
        self.shared.now_ms_and_time_ns().0
    }
}

impl Clock {
    /// Position in the music, in milliseconds, at the earlier instant `at` (an `Instant` taken on any thread).
    ///
    /// Evaluates the current playback line at `at` and nothing more: no monotonic floor, so for an instant
    /// before a seek or a rate change it follows the new line backwards. Meant for stamping input that
    /// arrived a little before it is looked at. With the fake test clock (no `Instant`s) it is [`Clock::now_ms`].
    pub fn now_ms_at(&self, at: Instant) -> f64 {
        let snap = self.shared.active_snapshot();
        match self.shared.time.ns_at(at) {
            Some(ns) => snap.eval_at(ns),
            None => self.now_ms(),
        }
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

/// Callback-duration histogram bucket width, ns (10 µs: a callback that renders a 128-frame block takes tens of
/// microseconds, so the hit-latency recorder's 0.1 ms buckets could not separate p50 from p95).
pub(crate) const CALLBACK_BUCKET_NS: u64 = 10_000;
/// Buckets: 0 to 20 ms, plus one for everything above (a callback slower than its whole period lands there).
pub(crate) const CALLBACK_BUCKETS: usize = 2001;

/// How long the audio callbacks themselves took: count, mean, median, p95, p99 and maximum (one QPC pair around
/// `Mixer::render`, see `mixer.rs`; wake-up lateness is the separate callback gap). Cumulative since engine start.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct CallbackDuration {
    pub n: u64,
    pub mean_ms: f64,
    pub p50: crate::latency::Percentile,
    pub p95: crate::latency::Percentile,
    pub p99: crate::latency::Percentile,
    pub max_ms: f64,
}

impl From<crate::latency::HistStats> for CallbackDuration {
    fn from(s: crate::latency::HistStats) -> Self {
        Self { n: s.n, mean_ms: s.mean_ms, p50: s.p50, p95: s.p95, p99: s.p99, max_ms: s.max_ms }
    }
}

/// Shared lock-free telemetry written by the audio callback and read by `AudioEngine::stats()`.
pub(crate) struct StatsShared {
    pub buffer_frames: AtomicU64,
    pub period_frames: AtomicU64,
    pub output_delay_ms_bits: AtomicU64,
    pub callback_count: AtomicU64,
    pub max_callback_gap_ns: AtomicU64,
    /// Callbacks that could not fill their buffer in time. Either counted from the backend's own report
    /// ([`Self::backend_reports`]) or as late callbacks (gap above twice the callback's own duration).
    pub underruns: AtomicU64,
    /// Time (the engine's clock, ns) of the first callback that rendered the music installed last; `u64::MAX` until then.
    pub first_music_ns: AtomicU64,
    /// Set by a backend that reports underruns itself (WASAPI shared: the queue was empty at a wake-up); the
    /// late-callback count is then not used.
    pub backend_reports: std::sync::atomic::AtomicBool,
    pub last_callback_ns: AtomicI64,
    pub dropped_commands: AtomicU64,
    /// One-shot hit-sound voices playing at the end of the last callback.
    pub active_voices: AtomicU32,
    /// Looping sounds running at the end of the last callback.
    pub active_loops: AtomicU32,
    /// Key press to hit sound breakdown ([`crate::latency`]).
    pub hits: crate::latency::LatencyRecorder,
    /// The newest music frames, for [`crate::AudioEngine::music_levels`].
    pub levels: crate::levels::LevelRing,
    /// The newest frames of the watched sample's newest voice, for [`crate::AudioEngine::sample_levels`].
    pub sample_levels: crate::levels::LevelRing,
    /// The sample id whose voice is tapped (`mixer::NOT_WATCHED`: none).
    pub watched_sample: AtomicU32,
    /// How long each callback took (one QPC pair around `Mixer::render`).
    pub callback_duration: crate::latency::Histogram<CALLBACK_BUCKET_NS, CALLBACK_BUCKETS>,
    /// Source reads the callback asked for that were not decoded yet (silence was played instead). Every music
    /// buffer is bound to this counter at install; see `stream.rs`.
    pub missing_source_reads: Arc<AtomicU64>,
}

impl StatsShared {
    pub fn new(initial_buffer_frames: u32, initial_period_frames: u32) -> Self {
        Self {
            buffer_frames: AtomicU64::new(u64::from(initial_buffer_frames)),
            period_frames: AtomicU64::new(u64::from(initial_period_frames)),
            output_delay_ms_bits: AtomicU64::new(0.0f64.to_bits()),
            callback_count: AtomicU64::new(0),
            max_callback_gap_ns: AtomicU64::new(0),
            underruns: AtomicU64::new(0),
            first_music_ns: AtomicU64::new(u64::MAX),
            backend_reports: std::sync::atomic::AtomicBool::new(false),
            last_callback_ns: AtomicI64::new(-1),
            dropped_commands: AtomicU64::new(0),
            active_voices: AtomicU32::new(0),
            active_loops: AtomicU32::new(0),
            hits: crate::latency::LatencyRecorder::new(),
            levels: crate::levels::LevelRing::new(),
            sample_levels: crate::levels::LevelRing::new(),
            watched_sample: AtomicU32::new(crate::mixer::NOT_WATCHED),
            callback_duration: crate::latency::Histogram::new(),
            missing_source_reads: Arc::new(AtomicU64::new(0)),
        }
    }

    #[inline]
    pub fn record_callback(&self, now_ns: u64, frames: u32, delay_ms: f64, expected_ns: u64) {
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
            // Mixer late-callback count: the gap is more than twice what the callback's frames last.
            if expected_ns > 0 && gap > expected_ns.saturating_mul(2) && !self.backend_reports.load(Ordering::Relaxed) {
                self.underruns.fetch_add(1, Ordering::Relaxed);
            }
        }
    }

    /// A backend with its own report: a wake-up that found nothing queued is an underrun (WASAPI shared).
    #[cfg(target_os = "windows")]
    pub fn note_wake(&self, queued_frames: u32, past_warmup: bool) {
        self.backend_reports.store(true, Ordering::Relaxed);
        if queued_frames == 0 && past_warmup {
            self.underruns.fetch_add(1, Ordering::Relaxed);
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

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::AtomicBool;

    #[test]
    fn clock_now_ms_never_sees_negative_dt_on_concurrent_update() {
        let (time, time_ns) = TimeSource::fake();
        let shared = Arc::new(ClockShared::new(time));
        let clock = Clock::new(Arc::clone(&shared));
        let done = Arc::new(AtomicBool::new(false));

        let r_clock = clock.clone();
        let r_done = Arc::clone(&done);
        let reader = std::thread::spawn(move || {
            let mut min_seen = f64::INFINITY;
            while !r_done.load(Ordering::Relaxed) {
                let v = r_clock.now_ms();
                if v > 0.0 && v < min_seen {
                    min_seen = v;
                }
            }
            min_seen
        });

        for i in 1..=80_000u64 {
            let t = time_ns.fetch_add(1_000_000, Ordering::AcqRel) + 1_000_000;
            shared.reset_floor_for_seek(i);
            shared.ctrl_slot.write(ClockSnapshot {
                epoch: i,
                seek_epoch: i,
                anchor_map_ms: 5_000.0,
                anchor_time_ns: t,
                effective_rate: 1.0,
                next_rate: None,
                playing: true,
            });
        }

        done.store(true, Ordering::Relaxed);
        let min_seen = reader.join().unwrap();
        assert!(
            min_seen >= 5_000.0,
            "negative dt observed during concurrent snapshot update: min_seen = {min_seen}"
        );
    }

    #[test]
    fn callback_duration_histogram_reports_p50_p95_and_max() {
        use crate::latency::Percentile;
        let h = crate::latency::Histogram::<CALLBACK_BUCKET_NS, CALLBACK_BUCKETS>::new();
        // 100 callbacks: 10 µs, 20 µs, ..., 1000 µs (1 ms) in 10 µs steps.
        for k in 1..=100u64 {
            h.record(k * 10_000);
        }
        let s = CallbackDuration::from(h.stats());
        assert_eq!(s.n, 100);
        assert!((s.mean_ms - 0.505).abs() < 1e-9, "{}", s.mean_ms);
        // Nearest-rank p50 is the 50th callback (500 µs) reported at the top of its 10 µs bucket.
        assert!(matches!(s.p50, Percentile::Ms(v) if (v - 0.51).abs() < 0.011), "{:?}", s.p50);
        assert!(matches!(s.p95, Percentile::Ms(v) if (v - 0.96).abs() < 0.011), "{:?}", s.p95);
        assert!(matches!(s.p99, Percentile::Ms(v) if (v - 1.0).abs() < 0.011), "{:?}", s.p99);
        assert_eq!(s.max_ms, 1.0);
        // One 50 ms callback lands in the overflow bucket and is the maximum; rank 100 of 101 is still the
        // 1 ms callback, so p99 stays a value (only the maximum sees the overflow).
        h.record(50_000_000);
        let s = CallbackDuration::from(h.stats());
        assert_eq!((s.n, s.max_ms), (101, 50.0));
        assert!(matches!(s.p99, Percentile::Ms(v) if v < 2.0), "{:?}", s.p99);

        // A percentile whose rank lands in the open-ended bucket (here: every callback at 25 ms) is `Over`,
        // never the maximum dressed up as a value.
        let h = crate::latency::Histogram::<CALLBACK_BUCKET_NS, CALLBACK_BUCKETS>::new();
        for _ in 0..100 {
            h.record(25_000_000);
        }
        let s = CallbackDuration::from(h.stats());
        assert_eq!(s.p50, Percentile::Over);
        assert_eq!(s.p95, Percentile::Over);
        assert_eq!(s.p99, Percentile::Over);
        assert_eq!(s.max_ms, 25.0);
    }

    #[test]
    fn now_ms_at_follows_the_playback_line_for_real_instants() {
        let shared = Arc::new(ClockShared::new(TimeSource::real()));
        let clock = Clock::new(Arc::clone(&shared));
        let start = Instant::now();
        let anchor = shared.time.ns_at(start).unwrap() as u64;
        shared.reset_floor_for_seek(1);
        shared.ctrl_slot.write(ClockSnapshot {
            epoch: 1, seek_epoch: 1, anchor_map_ms: 1000.0, anchor_time_ns: anchor,
            effective_rate: 1.5, next_rate: Some((anchor + 105_000_000, 0.5)), playing: true,
        });
        let at = start + Duration::from_millis(100);
        let a = clock.now_ms_at(at);
        let at_ns = shared.time.ns_at(at).unwrap();
        let expect = 1000.0 + ((at_ns - anchor as i128) as f64 / 1e6) * 1.5;
        assert!((a - expect).abs() < 1e-6, "{a} vs {expect}");
        // 10 ms earlier reads 15 ms of music earlier (rate 1.5).
        let earlier = clock.now_ms_at(at - Duration::from_millis(10));
        assert!((a - earlier - 15.0).abs() < 1e-6, "{a} {earlier}");
        // The next 10 ms straddle the switch, 5 ms each at 1.5x and 0.5x.
        let later = clock.now_ms_at(at + Duration::from_millis(10));
        assert!((later - a - 10.0).abs() < 1e-6, "{a} {later}");
    }

    #[test]
    fn clock_floor_is_never_poisoned_across_concurrent_seek() {
        let (time, time_ns) = TimeSource::fake();
        let shared = Arc::new(ClockShared::new(time));
        let clock = Clock::new(Arc::clone(&shared));
        let done = Arc::new(AtomicBool::new(false));

        let r_clock = clock.clone();
        let r_done = Arc::clone(&done);
        let reader = std::thread::spawn(move || {
            while !r_done.load(Ordering::Relaxed) {
                let _ = std::hint::black_box(r_clock.now_ms());
            }
        });

        let mut epoch = 0u64;
        for _ in 0..40_000u64 {
            let t = time_ns.load(Ordering::Acquire);
            // Jump high so the reader tries to write 10_000.0 into the floor.
            epoch += 1;
            shared.reset_floor_for_seek(epoch);
            shared.ctrl_slot.write(ClockSnapshot {
                epoch,
                seek_epoch: epoch,
                anchor_map_ms: 10_000.0,
                anchor_time_ns: t,
                effective_rate: 1.0,
                next_rate: None,
                playing: true,
            });
            // Brief spin so reader observes the high epoch before we seek down.
            for _ in 0..8 {
                std::hint::spin_loop();
            }
            // Seek backwards to 100.0 while time is frozen.
            epoch += 1;
            shared.reset_floor_for_seek(epoch);
            shared.ctrl_slot.write(ClockSnapshot {
                epoch,
                seek_epoch: epoch,
                anchor_map_ms: 100.0,
                anchor_time_ns: t,
                effective_rate: 1.0,
                next_rate: None,
                playing: true,
            });
            let got = clock.now_ms();
            if got > 100.0 + 1e-6 {
                done.store(true, Ordering::Relaxed);
                let _ = reader.join();
                panic!("monotonic floor poisoned across concurrent seek: expected 100.0, got {got}");
            }
        }

        done.store(true, Ordering::Relaxed);
        reader.join().unwrap();
    }
}
