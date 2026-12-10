//! Software breakdown of the delay from a key press to its hit sound, measured per hit sound.
//!
//! Method. Every number is a difference of two `QueryPerformanceCounter` (QPC) readings, the one clock that the
//! raw-input thread, the game thread and the audio callback all read, so the differences are comparable and no
//! clock needs converting. The four parts of one hit sound:
//!
//! 1. **input**: the raw-input thread's QPC stamp of the key (taken when Windows delivered `WM_INPUT` to it) to the
//!    game thread's QPC reading when it took the event off the queue (`seen`).
//! 2. **game**: `seen` to the QPC reading inside `play_sample_timed`, taken just before the trigger is pushed to
//!    the mixer's queue (`queued`). It is the judging and sound planning of the event.
//! 3. **mix**: `queued` to the QPC reading in the audio callback right after it takes the trigger off the queue
//!    (`rendered`). A voice starts with the first frame of the block the callback is about to write, so there is
//!    no offset inside the block: this part is the wait for the next callback.
//! 4. **device**: the delay the backend reports for the first frame of that block, from the moment it is written
//!    into the output buffer until it reaches the endpoint's output: the audio still queued in the buffer ahead
//!    of it plus the Windows-reported stream latency (`IAudioClient::GetStreamLatency`; in shared mode the engine,
//!    driver and DAC part after the buffer, in exclusive mode the hardware path beyond one buffer period). See
//!    `wasapi::measure_output_delay`. This is what Windows reports; the speaker or headphone part (the
//!    Bluetooth radio, the driver of the speaker, the sound travelling through air) is NOT included, and neither
//!    is the time from the key switch closing to Windows seeing the event (USB polling, debounce).
//!
//! Total = input + game + mix + device. Hit sounds that no key press caused (autoplay, replays, sounds of slider
//! ticks) carry no input stamps: they count in the mix and device series only.
//!
//! Cost: one QPC read per hit on the game thread, one per callback that starts a voice on the audio thread, and a
//! few relaxed atomic adds per hit. Nothing allocates after construction; the histograms are fixed arrays.

use std::sync::atomic::{AtomicU32, AtomicU64, Ordering};

/// QPC readings of a key press the game passes along with a hit sound. A zero reading means "not known".
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct HitStamps {
    /// The raw-input thread's QPC stamp of the key press.
    pub input_qpc: i64,
    /// The game thread's QPC reading when it took that event.
    pub seen_qpc: i64,
}

/// `QueryPerformanceCounter` now (ticks). Off Windows: nanoseconds since the first call.
pub fn qpc_now() -> i64 {
    imp::now()
}

/// `QueryPerformanceFrequency`: ticks per second.
pub fn qpc_freq() -> i64 {
    imp::freq()
}

#[cfg(windows)]
mod imp {
    use std::sync::OnceLock;
    use windows::Win32::System::Performance::{QueryPerformanceCounter, QueryPerformanceFrequency};

    pub fn now() -> i64 {
        let mut c = 0i64;
        // SAFETY: `c` is a valid out-parameter.
        let _ = unsafe { QueryPerformanceCounter(&mut c) };
        c
    }

    pub fn freq() -> i64 {
        static F: OnceLock<i64> = OnceLock::new();
        *F.get_or_init(|| {
            let mut f = 0i64;
            // SAFETY: `f` is a valid out-parameter.
            let _ = unsafe { QueryPerformanceFrequency(&mut f) };
            f.max(1)
        })
    }
}

#[cfg(not(windows))]
mod imp {
    use std::sync::OnceLock;
    use std::time::Instant;

    // QPC on Windows counts from a system epoch far in the past, so a synthetic stamp a few ms before
    // "now" is still positive early in a run. These are nanoseconds since the first call, which is near
    // zero at process start: `now - 4 ms` went negative and was read as "not known" (keyed hits lost at
    // the start of every run, `latency_view`'s test included). Offsetting the epoch keeps every stamp
    // positive with all differences unchanged.
    const EPOCH_OFFSET: i64 = 1 << 62;

    pub fn now() -> i64 {
        static T0: OnceLock<Instant> = OnceLock::new();
        EPOCH_OFFSET + T0.get_or_init(Instant::now).elapsed().as_nanos() as i64 + 1
    }

    pub fn freq() -> i64 {
        1_000_000_000
    }
}

/// Ticks to nanoseconds, never negative.
#[inline]
fn ticks_to_ns(ticks: i64, freq: i64) -> u64 {
    (i128::from(ticks.max(0)) * 1_000_000_000 / i128::from(freq.max(1))) as u64
}

/// The four parts of one hit sound, nanoseconds.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct Parts {
    /// `None` when the hit has no key press stamps.
    pub input: Option<u64>,
    pub game: Option<u64>,
    pub mix: u64,
    pub device: u64,
}

impl Parts {
    /// The parts from QPC readings. `device_ns` is the backend's reported delay. A reading that runs backwards
    /// (clamped to 0) can only come from a stamp of another clock or a trigger pushed after `rendered` was read.
    pub fn of(stamps: HitStamps, queued: i64, rendered: i64, device_ns: u64, freq: i64) -> Self {
        let keyed = stamps.input_qpc > 0 && stamps.seen_qpc > 0;
        Self {
            input: keyed.then(|| ticks_to_ns(stamps.seen_qpc - stamps.input_qpc, freq)),
            game: keyed.then(|| ticks_to_ns(queued - stamps.seen_qpc, freq)),
            mix: ticks_to_ns(rendered - queued, freq),
            device: device_ns,
        }
    }

    pub fn total(&self) -> Option<u64> {
        Some(self.input? + self.game? + self.mix + self.device)
    }
}

/// Histogram bucket width, ns (0.1 ms).
const BUCKET_NS: u64 = 100_000;
/// Buckets: 0 to 200 ms, plus one for everything above.
const BUCKETS: usize = 2001;

/// One series: a count, a sum, a maximum and a fixed histogram. One writer (the audio thread), any readers.
struct Series {
    n: AtomicU64,
    sum_ns: AtomicU64,
    max_ns: AtomicU64,
    buckets: Box<[AtomicU32]>,
}

impl Series {
    fn new() -> Self {
        Self {
            n: AtomicU64::new(0),
            sum_ns: AtomicU64::new(0),
            max_ns: AtomicU64::new(0),
            buckets: (0..BUCKETS).map(|_| AtomicU32::new(0)).collect(),
        }
    }

    #[inline]
    fn record(&self, ns: u64) {
        self.n.fetch_add(1, Ordering::Relaxed);
        self.sum_ns.fetch_add(ns, Ordering::Relaxed);
        self.max_ns.fetch_max(ns, Ordering::Relaxed);
        let b = ((ns / BUCKET_NS) as usize).min(BUCKETS - 1);
        self.buckets[b].fetch_add(1, Ordering::Relaxed);
    }

    fn snapshot(&self) -> PartStats {
        let n = self.n.load(Ordering::Relaxed);
        if n == 0 {
            return PartStats::default();
        }
        let max_ns = self.max_ns.load(Ordering::Relaxed);
        let rank = ((n as f64 * 0.99).ceil() as u64).clamp(1, n);
        let mut seen = 0u64;
        let mut p99_ns = max_ns;
        for (i, b) in self.buckets.iter().enumerate() {
            seen += u64::from(b.load(Ordering::Relaxed));
            if seen >= rank {
                // The top of the bucket, never above the maximum (the last bucket has no top: the maximum).
                p99_ns = if i == BUCKETS - 1 { max_ns } else { ((i as u64 + 1) * BUCKET_NS).min(max_ns) };
                break;
            }
        }
        PartStats {
            n,
            mean_ms: self.sum_ns.load(Ordering::Relaxed) as f64 / n as f64 / 1e6,
            p99_ms: p99_ns as f64 / 1e6,
            max_ms: max_ns as f64 / 1e6,
        }
    }
}

/// Mean, 99th percentile and maximum of one part, milliseconds.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct PartStats {
    pub n: u64,
    pub mean_ms: f64,
    pub p99_ms: f64,
    pub max_ms: f64,
}

/// The breakdown over every hit sound so far. `input`, `game`, `mix`, `device` and `total` look at the hits a key
/// press caused (`keyed`), so the four means add up to the total's mean; `mix_all` and `device_all` look at all
/// hit sounds.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct HitLatency {
    /// Hit sounds the mixer started.
    pub hits: u64,
    /// Of those, the ones with key press stamps.
    pub keyed: u64,
    pub input: PartStats,
    pub game: PartStats,
    pub mix: PartStats,
    pub device: PartStats,
    pub total: PartStats,
    pub mix_all: PartStats,
    pub device_all: PartStats,
}

/// Lock-free recorder, written by the audio callback, read by anyone.
pub(crate) struct LatencyRecorder {
    freq: i64,
    hits: AtomicU64,
    keyed: AtomicU64,
    input: Series,
    game: Series,
    mix: Series,
    device: Series,
    total: Series,
    mix_all: Series,
    device_all: Series,
}

impl LatencyRecorder {
    pub fn new() -> Self {
        Self {
            freq: qpc_freq(),
            hits: AtomicU64::new(0),
            keyed: AtomicU64::new(0),
            input: Series::new(),
            game: Series::new(),
            mix: Series::new(),
            device: Series::new(),
            total: Series::new(),
            mix_all: Series::new(),
            device_all: Series::new(),
        }
    }

    /// Records one hit sound the mixer started. `queued` is the trigger's own reading, `rendered` the callback's.
    #[inline]
    pub fn record(&self, stamps: HitStamps, queued: i64, rendered: i64, device_ns: u64) {
        self.record_parts(Parts::of(stamps, queued, rendered, device_ns, self.freq));
    }

    #[inline]
    pub fn record_parts(&self, p: Parts) {
        self.hits.fetch_add(1, Ordering::Relaxed);
        self.mix_all.record(p.mix);
        self.device_all.record(p.device);
        if let (Some(i), Some(g), Some(t)) = (p.input, p.game, p.total()) {
            self.keyed.fetch_add(1, Ordering::Relaxed);
            self.input.record(i);
            self.game.record(g);
            self.mix.record(p.mix);
            self.device.record(p.device);
            self.total.record(t);
        }
    }

    pub fn snapshot(&self) -> HitLatency {
        HitLatency {
            hits: self.hits.load(Ordering::Relaxed),
            keyed: self.keyed.load(Ordering::Relaxed),
            input: self.input.snapshot(),
            game: self.game.snapshot(),
            mix: self.mix.snapshot(),
            device: self.device.snapshot(),
            total: self.total.snapshot(),
            mix_all: self.mix_all.snapshot(),
            device_all: self.device_all.snapshot(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const F: i64 = 10_000_000; // 10 MHz, a common QPC frequency: 1 tick = 100 ns.

    fn ms(v: f64) -> i64 {
        (v * F as f64 / 1000.0) as i64
    }

    #[test]
    fn parts_are_differences_of_the_readings() {
        let s = HitStamps { input_qpc: 1_000, seen_qpc: 1_000 + ms(1.5) };
        let queued = s.seen_qpc + ms(0.25);
        let rendered = queued + ms(2.0);
        let p = Parts::of(s, queued, rendered, 12_500_000, F);
        assert_eq!(p.input, Some(1_500_000));
        assert_eq!(p.game, Some(250_000));
        assert_eq!(p.mix, 2_000_000);
        assert_eq!(p.device, 12_500_000);
        assert_eq!(p.total(), Some(16_250_000));
    }

    #[test]
    fn a_hit_without_stamps_has_no_input_game_or_total() {
        let p = Parts::of(HitStamps::default(), 500, 500 + ms(1.0), 3_000_000, F);
        assert_eq!((p.input, p.game, p.total()), (None, None, None));
        assert_eq!(p.mix, 1_000_000);
        // Only one of the two stamps is not enough either.
        let half = Parts::of(HitStamps { input_qpc: 10, seen_qpc: 0 }, 500, 600, 0, F);
        assert_eq!(half.input, None);
    }

    #[test]
    fn a_reading_that_runs_backwards_counts_as_zero() {
        let s = HitStamps { input_qpc: 5_000, seen_qpc: 4_000 };
        let p = Parts::of(s, 3_000, 2_000, 0, F);
        assert_eq!((p.input, p.game, p.mix), (Some(0), Some(0), 0));
    }

    #[test]
    fn mean_and_p99_come_from_the_histogram() {
        let r = LatencyRecorder::new();
        // 100 keyed hits: totals 1.0 .. 100.0 ms in 1 ms steps, split input 10 %, game 10 %, mix 20 %, device 60 %.
        for k in 1..=100u64 {
            let t = k * 1_000_000;
            r.record_parts(Parts { input: Some(t / 10), game: Some(t / 10), mix: t / 5, device: t - t / 10 - t / 10 - t / 5 });
        }
        let s = r.snapshot();
        assert_eq!((s.hits, s.keyed), (100, 100));
        assert!((s.total.mean_ms - 50.5).abs() < 1e-9, "{}", s.total.mean_ms);
        assert!((s.input.mean_ms - 5.05).abs() < 1e-9);
        assert!((s.device.mean_ms - 30.3).abs() < 1e-9);
        let sum = s.input.mean_ms + s.game.mean_ms + s.mix.mean_ms + s.device.mean_ms;
        assert!((sum - s.total.mean_ms).abs() < 1e-9, "means add up");
        // Rank 99 of 100 is the 99 ms hit; its bucket tops at 99.0 ms.
        assert!((s.total.p99_ms - 99.0).abs() < 0.11, "{}", s.total.p99_ms);
        assert_eq!(s.total.max_ms, 100.0);
    }

    #[test]
    fn unkeyed_hits_count_only_in_the_all_series() {
        let r = LatencyRecorder::new();
        r.record_parts(Parts { input: None, game: None, mix: 1_000_000, device: 5_000_000 });
        r.record_parts(Parts { input: Some(1_000_000), game: Some(0), mix: 3_000_000, device: 5_000_000 });
        let s = r.snapshot();
        assert_eq!((s.hits, s.keyed), (2, 1));
        assert_eq!(s.mix.n, 1);
        assert_eq!(s.mix_all.n, 2);
        assert!((s.mix.mean_ms - 3.0).abs() < 1e-9);
        assert!((s.mix_all.mean_ms - 2.0).abs() < 1e-9);
    }

    #[test]
    fn values_past_200_ms_land_in_the_last_bucket_and_p99_is_the_maximum() {
        let r = LatencyRecorder::new();
        r.record_parts(Parts { input: Some(0), game: Some(0), mix: 500_000_000, device: 0 });
        let s = r.snapshot();
        assert_eq!(s.mix.p99_ms, 500.0);
    }

    #[test]
    fn an_empty_recorder_reads_zero() {
        assert_eq!(LatencyRecorder::new().snapshot(), HitLatency::default());
    }
}
