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

use std::sync::atomic::{AtomicU64, Ordering};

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

/// Nanoseconds between two QPC readings, never negative (the second callback bracket: see `mixer::Mixer::render`).
#[inline]
pub(crate) fn qpc_elapsed_ns(start: i64, end: i64) -> u64 {
    ticks_to_ns(end - start, qpc_freq())
}

/// Ticks to nanoseconds, never negative.
#[inline]
pub(crate) fn ticks_to_ns(ticks: i64, freq: i64) -> u64 {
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

/// Histogram bucket width, ns (0.1 ms). Published so exported bucket counts ([`HitLatencyBuckets`]) can be pooled
/// exactly across runs and their percentiles recomputed.
pub const LATENCY_BUCKET_NS: u64 = 100_000;
/// Buckets: 0 to 200 ms, plus one for everything above.
pub const LATENCY_BUCKETS: usize = 2001;
const BUCKET_NS: u64 = LATENCY_BUCKET_NS;
const BUCKETS: usize = LATENCY_BUCKETS;

/// One percentile of a duration distribution: milliseconds, or `Over` when it lands in the histogram's
/// open-ended last bucket and has no bucket top to report (the maximum would misstate it).
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Percentile {
    Ms(f64),
    Over,
}

impl Default for Percentile {
    fn default() -> Self {
        Self::Ms(0.0)
    }
}

impl Percentile {
    fn of(ms: f64, over: bool) -> Self {
        if over { Self::Over } else { Self::Ms(ms) }
    }
}

/// Summary of a [`Histogram`]: count, mean, nearest-rank p50/p95/p99 and maximum in milliseconds (each reported
/// as the top of its bucket, never above the maximum).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(crate) struct HistStats {
    pub n: u64,
    pub mean_ms: f64,
    pub p50: Percentile,
    pub p95: Percentile,
    pub p99: Percentile,
    pub max_ms: f64,
}

/// One fixed-bucket series: a count, a sum, a maximum and a histogram of `BUCKETS` buckets `BUCKET_NS` wide
/// (the last bucket open-ended). One writer (the audio thread), any readers; nothing allocates after
/// construction. Used for the hit-latency parts (0.1 ms buckets) and for callback durations (10 us buckets).
pub(crate) struct Histogram<const BUCKET_NS: u64, const BUCKETS: usize> {
    n: AtomicU64,
    sum_ns: AtomicU64,
    max_ns: AtomicU64,
    buckets: Box<[AtomicU64]>,
}

impl<const BUCKET_NS: u64, const BUCKETS: usize> Histogram<BUCKET_NS, BUCKETS> {
    pub fn new() -> Self {
        Self {
            n: AtomicU64::new(0),
            sum_ns: AtomicU64::new(0),
            max_ns: AtomicU64::new(0),
            buckets: (0..BUCKETS).map(|_| AtomicU64::new(0)).collect(),
        }
    }

    #[inline]
    pub fn record(&self, ns: u64) {
        self.n.fetch_add(1, Ordering::Relaxed);
        self.sum_ns.fetch_add(ns, Ordering::Relaxed);
        self.max_ns.fetch_max(ns, Ordering::Relaxed);
        let b = ((ns / BUCKET_NS) as usize).min(BUCKETS - 1);
        self.buckets[b].fetch_add(1, Ordering::Relaxed);
    }

    /// Nearest-rank percentiles (`0 < p <= 1`): the reading at rank `ceil(p * n)`, reported as the top of its
    /// bucket (never above the maximum; the last bucket has no top, reported as the maximum and flagged over).
    pub fn stats(&self) -> HistStats {
        let n = self.n.load(Ordering::Relaxed);
        if n == 0 {
            return HistStats::default();
        }
        let max_ns = self.max_ns.load(Ordering::Relaxed);
        let rank = |p: f64| ((n as f64 * p).ceil() as u64).clamp(1, n);
        let (r50, r95, r99) = (rank(0.50), rank(0.95), rank(0.99));
        let (mut p50_ns, mut p95_ns, mut p99_ns) = (max_ns, max_ns, max_ns);
        let (mut done50, mut done95) = (false, false);
        let (mut p50_over, mut p95_over, mut p99_over) = (false, false, false);
        let mut seen = 0u64;
        for (i, b) in self.buckets.iter().enumerate() {
            seen += b.load(Ordering::Relaxed);
            if seen < r50 {
                continue;
            }
            // The top of the bucket, never above the maximum (the last bucket has no top: the maximum).
            let over = i == BUCKETS - 1;
            let top = if over { max_ns } else { ((i as u64 + 1) * BUCKET_NS).min(max_ns) };
            if !done50 {
                p50_ns = top;
                p50_over = over;
                done50 = true;
            }
            if !done95 && seen >= r95 {
                p95_ns = top;
                p95_over = over;
                done95 = true;
            }
            if seen >= r99 {
                p99_ns = top;
                p99_over = over;
                break;
            }
        }
        HistStats {
            n,
            mean_ms: self.sum_ns.load(Ordering::Relaxed) as f64 / n as f64 / 1e6,
            p50: Percentile::of(p50_ns as f64 / 1e6, p50_over),
            p95: Percentile::of(p95_ns as f64 / 1e6, p95_over),
            p99: Percentile::of(p99_ns as f64 / 1e6, p99_over),
            max_ms: max_ns as f64 / 1e6,
        }
    }

    /// The bucket counts now (allocates; never on the sound thread). Sum per series across runs to pool them exactly.
    pub fn buckets_snapshot(&self) -> Vec<u64> {
        self.buckets.iter().map(|b| b.load(Ordering::Relaxed)).collect()
    }

    /// Zeroes with swaps, so a record racing the reset lands in either run, never torn.
    pub fn reset(&self) {
        self.n.swap(0, Ordering::Relaxed);
        self.sum_ns.swap(0, Ordering::Relaxed);
        self.max_ns.swap(0, Ordering::Relaxed);
        for b in self.buckets.iter() {
            b.swap(0, Ordering::Relaxed);
        }
    }
}

/// The hit-latency series: 0.1 ms buckets over 0-200 ms plus overflow.
type Series = Histogram<BUCKET_NS, BUCKETS>;

/// Mean, median, 95th and 99th percentiles and maximum of one part, milliseconds (nearest-rank, top of bucket).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct PartStats {
    pub n: u64,
    pub mean_ms: f64,
    pub p50_ms: f64,
    pub p95_ms: f64,
    pub p99_ms: f64,
    pub max_ms: f64,
}

impl From<HistStats> for PartStats {
    /// A percentile in the open-ended last bucket reports the maximum (the latency series' long-standing rule;
    /// callback durations keep [`Percentile::Over`] instead).
    fn from(s: HistStats) -> Self {
        let ms = |p: Percentile| match p {
            Percentile::Ms(v) => v,
            Percentile::Over => s.max_ms,
        };
        Self { n: s.n, mean_ms: s.mean_ms, p50_ms: ms(s.p50), p95_ms: ms(s.p95), p99_ms: ms(s.p99), max_ms: s.max_ms }
    }
}

/// The breakdown over every hit sound so far. `input`, `game`, `mix`, `device` and `total` look at the hits a key
/// press caused (`keyed`), so the four means add up to the total's mean; `mix_all` and `device_all` look at all
/// hit sounds.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct HitLatency {
    /// Hit sounds the mixer started (the ones that reached the recorder).
    pub hits: u64,
    /// Of those, the ones with key press stamps.
    pub keyed: u64,
    /// Gameplay hit-sound plays handed to [`crate::AudioEngine`] (loaded samples only; metronome, nightcore and
    /// UI one-shots are not counted): every such play that was queued or dropped. At a quiet moment
    /// `attempted == hits + dropped_queue_full + dropped_no_voice` (plays still waiting in the trigger queue
    /// are attempted but not yet recorded or dropped).
    pub attempted_hitsounds: u64,
    /// Plays dropped because the trigger queue was full.
    pub dropped_queue_full: u64,
    /// Plays dropped in the callback because no voice could start (the sample is unknown or empty by then; the
    /// voice pool itself replaces its oldest voice, so it never refuses a loaded sample).
    pub dropped_no_voice: u64,
    pub input: PartStats,
    pub game: PartStats,
    pub mix: PartStats,
    pub device: PartStats,
    pub total: PartStats,
    pub mix_all: PartStats,
    pub device_all: PartStats,
}

impl HitLatency {
    /// Plays that never sounded: trigger queue full plus no voice started.
    pub fn dropped_hitsounds(&self) -> u64 {
        self.dropped_queue_full.saturating_add(self.dropped_no_voice)
    }
}

/// The histogram bucket counts behind a [`HitLatency`], for exact pooling: add two exports bucket by bucket and the
/// percentiles of the sum are the percentiles of the pooled runs (percentiles themselves cannot be averaged).
/// Bucket `i` covers `[i * bucket_ns, (i + 1) * bucket_ns)` ns; the last bucket holds everything above the range.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct HitLatencyBuckets {
    pub bucket_ns: u64,
    pub input: Vec<u64>,
    pub game: Vec<u64>,
    pub mix: Vec<u64>,
    pub device: Vec<u64>,
    pub total: Vec<u64>,
    pub mix_all: Vec<u64>,
    pub device_all: Vec<u64>,
}

/// Lock-free recorder, written by the audio callback, read by anyone.
pub(crate) struct LatencyRecorder {
    pub trace: std::sync::OnceLock<crate::hit_trace::HitLog>,
    freq: i64,
    hits: AtomicU64,
    keyed: AtomicU64,
    attempted: AtomicU64,
    dropped_queue_full: AtomicU64,
    dropped_no_voice: AtomicU64,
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
            trace: std::sync::OnceLock::new(),
            freq: qpc_freq(),
            hits: AtomicU64::new(0),
            keyed: AtomicU64::new(0),
            attempted: AtomicU64::new(0),
            dropped_queue_full: AtomicU64::new(0),
            dropped_no_voice: AtomicU64::new(0),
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
        if let Some(log) = self.trace.get() {
            log.record(crate::MixedHit { stamps, queued_qpc: queued, rendered_qpc: rendered, device_ns });
        }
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

    /// One loaded one-shot play handed over (game thread, before the queue push).
    #[inline]
    pub fn note_attempt(&self) {
        self.attempted.fetch_add(1, Ordering::Relaxed);
    }

    /// A play dropped because the trigger queue was full (game thread).
    #[inline]
    pub fn note_queue_drop(&self) {
        self.dropped_queue_full.fetch_add(1, Ordering::Relaxed);
    }

    /// A queued play the callback could not start a voice for (audio thread).
    #[inline]
    pub fn note_no_voice_drop(&self) {
        self.dropped_no_voice.fetch_add(1, Ordering::Relaxed);
    }

    /// Starts a new run: zeroes every series and counter. Callable from any thread; a hit recording exactly while
    /// it runs may land in either run (each counter swaps atomically, so nothing is torn).
    pub fn reset(&self) {
        self.hits.swap(0, Ordering::Relaxed);
        self.keyed.swap(0, Ordering::Relaxed);
        self.attempted.swap(0, Ordering::Relaxed);
        self.dropped_queue_full.swap(0, Ordering::Relaxed);
        self.dropped_no_voice.swap(0, Ordering::Relaxed);
        self.input.reset();
        self.game.reset();
        self.mix.reset();
        self.device.reset();
        self.total.reset();
        self.mix_all.reset();
        self.device_all.reset();
    }

    /// The bucket counts now (allocates; never on the sound thread).
    pub fn buckets_snapshot(&self) -> HitLatencyBuckets {
        HitLatencyBuckets {
            bucket_ns: BUCKET_NS,
            input: self.input.buckets_snapshot(),
            game: self.game.buckets_snapshot(),
            mix: self.mix.buckets_snapshot(),
            device: self.device.buckets_snapshot(),
            total: self.total.buckets_snapshot(),
            mix_all: self.mix_all.buckets_snapshot(),
            device_all: self.device_all.buckets_snapshot(),
        }
    }

    pub fn snapshot(&self) -> HitLatency {
        HitLatency {
            hits: self.hits.load(Ordering::Relaxed),
            keyed: self.keyed.load(Ordering::Relaxed),
            attempted_hitsounds: self.attempted.load(Ordering::Relaxed),
            dropped_queue_full: self.dropped_queue_full.load(Ordering::Relaxed),
            dropped_no_voice: self.dropped_no_voice.load(Ordering::Relaxed),
            input: PartStats::from(self.input.stats()),
            game: PartStats::from(self.game.stats()),
            mix: PartStats::from(self.mix.stats()),
            device: PartStats::from(self.device.stats()),
            total: PartStats::from(self.total.stats()),
            mix_all: PartStats::from(self.mix_all.stats()),
            device_all: PartStats::from(self.device_all.stats()),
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
        // Nearest-rank p50 is the 50th hit (50.0 ms), p95 the 95th (95.0 ms), each to its bucket top.
        assert!((s.total.p50_ms - 50.0).abs() < 0.11, "{}", s.total.p50_ms);
        assert!((s.total.p95_ms - 95.0).abs() < 0.11, "{}", s.total.p95_ms);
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

    #[test]
    fn attempts_drops_and_reset_are_counted() {
        let r = LatencyRecorder::new();
        r.note_attempt();
        r.note_attempt();
        r.note_attempt();
        r.note_queue_drop();
        r.note_no_voice_drop();
        r.record_parts(Parts { input: Some(1_000_000), game: Some(0), mix: 1_000_000, device: 1_000_000 });
        let s = r.snapshot();
        assert_eq!((s.attempted_hitsounds, s.hits, s.dropped_queue_full, s.dropped_no_voice), (3, 1, 1, 1));
        assert_eq!(s.dropped_hitsounds(), 2);
        // One total of 3.0 ms lands in bucket 30 (3.0 ms / 0.1 ms); the export pools by plain addition.
        let b = r.buckets_snapshot();
        assert_eq!(b.bucket_ns, BUCKET_NS);
        assert_eq!(b.total.len(), BUCKETS);
        assert_eq!(b.total[30], 1);
        assert_eq!(b.total.iter().sum::<u64>(), 1);
        assert_eq!(b.mix_all.iter().sum::<u64>(), 1);
        r.reset();
        assert_eq!(r.snapshot(), HitLatency::default());
        assert_eq!(r.buckets_snapshot().total.iter().sum::<u64>(), 0);
    }
}
