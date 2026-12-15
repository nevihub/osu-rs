//! Real-time safe audio mixer executed inside the audio output callback.
//!
//! Real-time invariants upheld in [`Mixer::render`]:
//! - Zero heap allocations and zero deallocations (old `Arc` buffers are sent
//!   back to the control thread over a preallocated lock-free `rtrb` ring).
//! - Zero mutexes or locks.
//! - Zero blocking system calls.

use std::sync::Arc;
use std::sync::atomic::{AtomicU32, Ordering};
use std::time::Duration;

use cpal::{FromSample, SizedSample};
use rtrb::{Consumer, Producer};

use crate::{SampleId, SampleIds, sample_is_loaded};
use crate::fail::FailTape;
use crate::filter::{AudioFilter, FILTER_SLOTS, TrackFx};
use crate::clock::{ClockShared, ClockSnapshot, StatsShared, SteadyLatency};
use crate::resample::{catmull_rom, MusicBuffer, SpeedMode, SpeedProcessor, make_speed_processor};
use crate::voices::{
    LoopBank, LoopPlayer, MAX_LOOPS, Trigger, TriggerQueue, clean_balance, clean_ratio, clean_volume, pan_gains,
};

pub(crate) const MAX_SAMPLES: usize = 256;
pub(crate) const SAMPLE_SLOTS: usize = MAX_SAMPLES * 2;
/// Number of one-shot voices. When all are busy a new play replaces the oldest
/// voice of the same sample (or, if that sample has none, the oldest voice).
pub(crate) const MAX_VOICES: usize = 64;
/// lazer: `OsuGameBase.global_track_volume_adjust`: every track plays at this share of the music volume (PROVEN by the audio compare: 0.7992 against a plain decode).
pub const GLOBAL_TRACK_VOLUME_ADJUST: f32 = 0.8;
/// Music is rendered into the scratch buffer in chunks of this many frames.
const MUSIC_CHUNK_FRAMES: usize = 1024;
pub(crate) const CMD_QUEUE_CAPACITY: usize = 1024;
pub(crate) const GARBAGE_QUEUE_CAPACITY: usize = 128;

/// PLL rate-steering time constant in milliseconds.
/// Long enough that ±0.5 ms OS callback jitter is invisible, fast enough that
/// any clock crystal skew is eliminated within ~0.2 s.
const PLL_TAU_MS: f64 = 100.0;

/// Maximum fractional rate adjustment for gentle jitter/skew correction.
const PLL_MAX_CORR_FRAC: f64 = 0.05;

/// Larger correction cap when recovering from a medium glitch (> 20 ms).
const PLL_LARGE_CORR_FRAC: f64 = 0.20;

/// Forward snap threshold (ms) for extreme stalls (e.g. OS sleep/wake).
/// Never snaps backwards.
const SNAP_FORWARD_THRESHOLD_MS: f64 = 100.0;

/// Pre-resampled interleaved stereo `f32` hit-sound buffer at the device rate (`samples` frozen/shared).
pub(crate) struct SampleBuffer {
    pub samples: Arc<[f32]>,
    pub frames: usize,
    /// How many copies of this sample sound at once (`Sample.PlaybackConcurrency`, BASS's `SampleLoad` `max`): a play beyond it silences
    /// the longest-playing copy of the same sample (`BassFlags.SampleOverrideLongestPlaying`).
    pub concurrency: usize,
}

struct RegisteredSample {
    id: SampleId,
    buffer: Arc<SampleBuffer>,
}

/// Commands pushed from the control thread to the audio callback via `rtrb`.
pub(crate) enum Cmd {
    SetMusic {
        music: Arc<MusicBuffer>,
        epoch: u64,
        seek_epoch: u64,
        at_time_ns: u64,
    },
    Play {
        epoch: u64,
        at_time_ns: u64,
        map_ms: f64,
    },
    Pause {
        epoch: u64,
        map_ms: f64,
    },
    Seek {
        playing: bool,
        epoch: u64,
        seek_epoch: u64,
        at_time_ns: u64,
        map_ms: f64,
    },
    /// Starts lazer's fail animation on the music (`FailAnimationContainer.Start`); a transport command ends it.
    FailStart,
    SetRate {
        epoch: u64,
        at_time_ns: u64,
        map_ms: f64,
        rate: f64,
    },
    /// Switches the speed processor (built on the control thread) and restarts the stream at `map_ms`.
    SetSpeedProcessor {
        epoch: u64,
        at_time_ns: u64,
        map_ms: f64,
        processor: Box<dyn SpeedProcessor>,
    },
    /// Removes clearable samples from slot `from` up; the removed buffers go into `bin` (preallocated by the sender
    /// with room for all of them) and the bin goes back as garbage.
    ClearSamplesFrom {
        from: usize,
        bin: Vec<Arc<SampleBuffer>>,
    },
    RegisterSample {
        id: SampleId,
        sample: Arc<SampleBuffer>,
    },
    /// Atomically restores music and transport state after stream re-open so no
    /// callback can observe an intermediate `playing=false, anchor=0` state.
    Restore {
        music: Option<Arc<MusicBuffer>>,
        epoch: u64,
        seek_epoch: u64,
        at_time_ns: u64,
        map_ms: f64,
        rate: f64,
        playing: bool,
    },
}

/// Replaced buffers returned from the audio thread so deallocation stays off-thread.
#[allow(dead_code)]
pub(crate) enum Garbage {
    Music(Arc<MusicBuffer>),
    Sample(Arc<SampleBuffer>),
    Processor(Box<dyn SpeedProcessor>),
    Bin(Vec<Arc<SampleBuffer>>),
}

/// Adds one voice's next `n` frames (fewer when its sample ends) to the interleaved stereo `bus` and moves it on.
fn add_voice(v: &mut Voice, sample: &SampleBuffer, bus: &mut [f32], n: usize, gl: f32, gr: f32) {
    if v.step == ONE_FRAME {
        let pos = ((v.pos >> FRAC_BITS) as usize).min(sample.frames);
        let left = sample.frames - pos;
        let m = left.min(n);
        let src = &sample.samples[pos * 2..(pos + m) * 2];
        for (o, s) in bus.as_chunks_mut::<2>().0.iter_mut().zip(src.as_chunks::<2>().0.iter()) {
            o[0] += s[0] * gl;
            o[1] += s[1] * gr;
        }
        v.pos += (m as u64) << FRAC_BITS;
    } else {
        v.pos = add_pitched(bus, sample, v.pos, v.step, gl, gr);
    }
}

/// `StatsShared::watched_sample` when no sample is watched.
pub(crate) const NOT_WATCHED: u32 = u32::MAX;

/// Bits of a one-shot voice's fractional position.
const FRAC_BITS: u32 = 32;
/// One frame in the voice's fixed-point position.
const ONE_FRAME: u64 = 1 << FRAC_BITS;

/// Adds a one-shot sample played at a frequency ratio to the interleaved stereo `bus` (as many frames as `bus` holds, fewer when
/// the sample ends first) starting at the fractional frame `pos` (32.32 fixed point), stepping `step` per output frame; returns the
/// position after the block. Catmull-Rom between the frames like the loop voices, with the edges held (a one-shot does not wrap).
// lazer: SampleChannelBass.Frequency (BASS_ATTRIB_FREQ: the sample is played at `ratio` times its own rate, pitch and speed together)
fn add_pitched(bus: &mut [f32], sample: &SampleBuffer, mut pos: u64, step: u64, gl: f32, gr: f32) -> u64 {
    let nfr = sample.frames;
    // Borrow the slice once, cut to the declared frame count so the interior indexing below is provably
    // in range (the guards on `idx` against `nfr` then cover every tap).
    let d = if sample.samples.len() >= nfr * 2 { &sample.samples[..nfr * 2] } else { &sample.samples[..] };
    for o in bus.as_chunks_mut::<2>().0.iter_mut() {
        let idx = (pos >> FRAC_BITS) as usize;
        if idx >= nfr {
            break;
        }
        // the top 24 bits of the fraction are exact in an `f32`
        let t = ((pos as u32) >> 8) as i32 as f32 * (1.0 / 16_777_216.0);
        if idx >= 1 && idx + 2 < nfr {
            // inside the sample: the four frames around `idx` indexed directly off the borrowed slice
            // (no per-frame sub-slice), the weights shared by both channels
            let b = (idx - 1) * 2;
            let (t2, t3) = (t * t, t * t * t);
            let w0 = 0.5 * (-t + 2.0 * t2 - t3);
            let w1 = 0.5 * (2.0 - 5.0 * t2 + 3.0 * t3);
            let w2 = 0.5 * (t + 4.0 * t2 - 3.0 * t3);
            let w3 = 0.5 * (t3 - t2);
            o[0] += (d[b] * w0 + d[b + 2] * w1 + d[b + 4] * w2 + d[b + 6] * w3) * gl;
            o[1] += (d[b + 1] * w0 + d[b + 3] * w1 + d[b + 5] * w2 + d[b + 7] * w3) * gr;
        } else {
            let i0 = idx.saturating_sub(1);
            let i2 = (idx + 1).min(nfr - 1);
            let i3 = (idx + 2).min(nfr - 1);
            o[0] += catmull_rom(d[i0 * 2], d[idx * 2], d[i2 * 2], d[i3 * 2], t) * gl;
            o[1] += catmull_rom(d[i0 * 2 + 1], d[idx * 2 + 1], d[i2 * 2 + 1], d[i3 * 2 + 1], t) * gr;
        }
        pos += step;
    }
    pos
}

struct Voice {
    id: SampleId,
    gameplay: bool,
    /// Next frame to play, 32.32 fixed point (a whole number while `step` is `ONE_FRAME`: a plain copy; otherwise resampled).
    pos: u64,
    /// Frames to advance per output frame, 32.32 fixed point: the playback frequency ratio (`ONE_FRAME` is the file's own pitch).
    step: u64,
    /// Left and right gain (volume and balance already applied).
    gain_l: f32,
    gain_r: f32,
    /// Start order, to find the oldest voice.
    seq: u64,
}

/// Transport transition collected while draining the command queue in one callback.
struct PendingTransport {
    epoch: u64,
    seek_epoch: u64,
    at_time_ns: u64,
    map_ms: f64,
    playing: bool,
    rate: f64,
    reset_processor: bool,
    /// The written music stream continues across this transition (only a rate
    /// and/or speed-processor change while playing, with no seek/track/pause in
    /// the same drain): the next frame to write is exactly where the previous
    /// segment left off, so a restart starts there with no skip, repeat or click.
    continuous: bool,
}

pub(crate) struct Mixer {
    commands: Consumer<Cmd>,
    garbage: Producer<Garbage>,
    clock: Arc<ClockShared>,
    stats: Arc<StatsShared>,
    /// `[master, music, effects, hitsound]` stored as `f32::to_bits()`.
    volumes: Arc<[AtomicU32; 4]>,
    /// The track bus's low-pass and high-pass filters and volume adjustment (see [`crate::filter`]).
    track_fx: Arc<TrackFx>,
    low_pass: [AudioFilter; FILTER_SLOTS],
    high_pass: [AudioFilter; FILTER_SLOTS],
    device_rate: u32,
    channels: usize,
    music_offset_ms: f64,
    use_steady_latency: bool,
    steady_latency: SteadyLatency,
    speed_processor: Box<dyn SpeedProcessor>,
    /// Preallocated interleaved stereo music chunk (`MUSIC_CHUNK_FRAMES` frames).
    music_scratch: Vec<f32>,
    /// The watched sample's voice, mixed apart (`MUSIC_CHUNK_FRAMES` frames).
    probe_scratch: Vec<f32>,

    music: Option<Arc<MusicBuffer>>,
    /// A music was installed and no callback has rendered it yet (`StatsShared::first_music_ns`).
    first_music_pending: bool,
    samples: Box<[Option<RegisteredSample>]>,
    sample_ids: Arc<SampleIds>,
    voices: Vec<Voice>,
    voice_seq: u64,
    triggers: Arc<TriggerQueue>,
    loop_bank: Arc<LoopBank>,
    loops: [LoopPlayer; MAX_LOOPS],

    playing: bool,
    rate: f64,
    /// Raw music position (ms) at `segment_frames == 0` (excluding `music_offset_ms`).
    segment_start_ms: f64,
    /// Exact count of device output frames rendered in the current continuous segment.
    segment_frames: u64,
    applied_epoch: u64,
    seek_epoch: u64,

    pll_initialized: bool,
    pll_anchor_ms: f64,
    pll_anchor_ns: u64,
    pll_effective_rate: f64,
    /// Ring of `(callback time ns, written raw ms)` samples, one per playing
    /// callback, for the history-based heard-position estimate (see
    /// `heard_raw_ms`): the music at the speakers now is the written position
    /// one output latency ago, at whatever rates were in force then. 16 samples
    /// cover ~50-160 ms of callbacks, more than any output latency.
    hist: [(u64, f64); 16],
    /// Index of the oldest sample in `hist`.
    hist_start: usize,
    /// Number of valid samples in `hist`.
    hist_len: usize,
    /// Pending clock-slope switches `(effective_from_ns, rate)`, ascending by
    /// time. At a pure rate change the slope the player hears switches one
    /// output latency after the change (the frames already in the device buffer
    /// were written at the old rate), so the published clock line keeps the old
    /// slope until then and switches at the queued time (see `process_slopes`).
    slope_q: [(u64, f64); 8],
    slope_len: usize,
    /// The music while lazer's fail animation runs (see [`crate::fail`]).
    fail: Option<FailTape>,
    /// A start (`true`) or stop (`false`) of the fail animation asked for in this callback's commands.
    fail_cmd: Option<bool>,
}

impl Mixer {
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        commands: Consumer<Cmd>,
        garbage: Producer<Garbage>,
        clock: Arc<ClockShared>,
        stats: Arc<StatsShared>,
        volumes: Arc<[AtomicU32; 4]>,
        track_fx: Arc<TrackFx>,
        triggers: Arc<TriggerQueue>,
        loop_bank: Arc<LoopBank>,
        sample_ids: Arc<SampleIds>,
        device_rate: u32,
        channels: usize,
        music_offset_ms: f64,
        speed_mode: SpeedMode,
        use_steady_latency: bool,
    ) -> Self {
        let mut samples_vec = Vec::with_capacity(SAMPLE_SLOTS);
        samples_vec.resize_with(SAMPLE_SLOTS, || None);

        Self {
            commands,
            garbage,
            clock,
            stats,
            volumes,
            track_fx,
            low_pass: std::array::from_fn(|_| AudioFilter::new(false, device_rate.max(1))),
            high_pass: std::array::from_fn(|_| AudioFilter::new(true, device_rate.max(1))),
            device_rate: device_rate.max(1),
            channels: channels.max(1),
            music_offset_ms,
            use_steady_latency,
            steady_latency: SteadyLatency::new(),
            speed_processor: make_speed_processor(speed_mode, device_rate.max(1)),
            music_scratch: vec![0.0; MUSIC_CHUNK_FRAMES * 2],
            probe_scratch: vec![0.0; MUSIC_CHUNK_FRAMES * 2],
            music: None,
            first_music_pending: false,
            samples: samples_vec.into_boxed_slice(),
            sample_ids,
            voices: Vec::with_capacity(MAX_VOICES),
            voice_seq: 0,
            triggers,
            loop_bank,
            loops: std::array::from_fn(|_| LoopPlayer::new()),
            playing: false,
            rate: 1.0,
            segment_start_ms: 0.0,
            segment_frames: 0,
            applied_epoch: 0,
            seek_epoch: 0,
            pll_initialized: false,
            pll_anchor_ms: 0.0,
            pll_anchor_ns: 0,
            pll_effective_rate: 0.0,
            hist: [(0, 0.0); 16],
            hist_start: 0,
            hist_len: 0,
            slope_q: [(0, 0.0); 8],
            slope_len: 0,
            fail: None,
            fail_cmd: None,
        }
    }

    /// Raw music position (ms) of the next frame to be written. With music loaded
    /// it comes from the speed processor (the stretcher's heard position); without
    /// music it is pure arithmetic so the clock still runs.
    #[inline]
    fn written_raw_ms(&self) -> f64 {
        if self.music.is_some() {
            self.speed_processor.written_raw_ms(
                self.segment_start_ms,
                self.segment_frames,
                self.device_rate,
                self.rate,
            )
        } else {
            self.segment_start_ms
                + (self.segment_frames as f64 / f64::from(self.device_rate)) * 1000.0 * self.rate
        }
    }

    #[inline]
    fn send_garbage(&mut self, item: Garbage) {
        // The control thread bounds in-flight replacements to `GARBAGE_QUEUE_CAPACITY`,
        // so pushing here never overflows and never drops an `Arc` on the sound thread.
        let res = self.garbage.push(item);
        debug_assert!(res.is_ok(), "garbage ring overflowed on audio thread");
    }

    /// Records the written position at `now_ns` (the next frame to write). Only
    /// while playing with music and no fail tape: those are the samples the
    /// heard-position estimate interpolates.
    fn push_history(&mut self, now_ns: u64) {
        if !(self.playing && self.music.is_some() && self.fail.is_none()) {
            return;
        }
        let w = self.written_raw_ms();
        if self.hist_len < self.hist.len() {
            let i = (self.hist_start + self.hist_len) % self.hist.len();
            self.hist[i] = (now_ns, w);
            self.hist_len += 1;
        } else {
            self.hist[self.hist_start] = (now_ns, w);
            self.hist_start = (self.hist_start + 1) % self.hist.len();
        }
    }

    fn clear_history(&mut self) {
        self.hist_start = 0;
        self.hist_len = 0;
    }

    /// The `i`-th oldest history sample (chronological).
    fn hist_at(&self, i: usize) -> (u64, f64) {
        self.hist[(self.hist_start + i) % self.hist.len()]
    }

    /// Raw music position audible now: the written position one output latency
    /// ago, interpolated from the history ring at the rates actually in force
    /// then. Unlike `written - latency * rate`, this does not jump by
    /// `latency * drate` at a rate change (the frames in flight were written at
    /// the old rate), so the PLL sees no transient to absorb after a speed
    /// change. Falls back to `written - latency * rate` until two samples exist.
    fn heard_raw_ms(&self, now_ns: u64, latency_ms: f64) -> f64 {
        let fallback = self.written_raw_ms() - latency_ms * self.rate;
        if self.hist_len == 0 {
            return fallback;
        }
        let target = now_ns as i128 - (latency_ms * 1_000_000.0) as i128;
        let at = |i: usize| self.hist_at(i);
        if self.hist_len == 1 {
            let (t, w) = at(0);
            return w - (t as i128 - target) as f64 * (self.rate / 1_000_000.0);
        }
        // Extrapolate before the oldest sample with the first segment's slope.
        let (t0, w0) = at(0);
        if target <= t0 as i128 {
            let (t1, w1) = at(1);
            let slope = if t1 > t0 { (w1 - w0) / (t1 - t0) as f64 } else { self.rate / 1_000_000.0 };
            return w0 + (target - t0 as i128) as f64 * slope;
        }
        for i in 0..self.hist_len - 1 {
            let (ta, wa) = at(i);
            let (tb, wb) = at(i + 1);
            if target <= tb as i128 {
                if tb == ta {
                    return wb;
                }
                let f = (target - ta as i128) as f64 / (tb - ta) as f64;
                return wa + (wb - wa) * f;
            }
        }
        // Past the newest sample (only when the latency is zero): extrapolate
        // with the last segment's slope.
        let n = self.hist_len;
        let (ta, wa) = at(n - 2);
        let (tb, wb) = at(n - 1);
        let slope = if tb > ta { (wb - wa) / (tb - ta) as f64 } else { self.rate / 1_000_000.0 };
        wb + (target - tb as i128) as f64 * slope
    }

    /// Queues a clock-slope switch to `rate` at `at_ns` (a rate change heard one
    /// output latency later). Times stay ascending; a full queue replaces its
    /// last entry (only reachable when mashing the speed keys faster than the
    /// output latency, where the exact kink times no longer matter).
    fn enqueue_slope(&mut self, at_ns: u64, rate: f64) {
        let at_ns = if self.slope_len > 0 { at_ns.max(self.slope_q[self.slope_len - 1].0) } else { at_ns };
        if self.slope_len < self.slope_q.len() {
            self.slope_q[self.slope_len] = (at_ns, rate);
            self.slope_len += 1;
        } else {
            let last = self.slope_q.len() - 1;
            self.slope_q[last] = (at_ns, rate);
        }
    }

    fn clear_slopes(&mut self) {
        self.slope_len = 0;
    }

    /// Applies every queued slope switch due by `now_ns`: the anchor line is
    /// handed off continuously at each switch time, then continues at the new
    /// slope. Called before the PLL prediction each callback.
    fn process_slopes(&mut self, now_ns: u64) {
        while self.slope_len > 0 && self.slope_q[0].0 <= now_ns {
            let (at_ns, rate) = self.slope_q[0];
            self.slope_q.copy_within(1..self.slope_len, 0);
            self.slope_len -= 1;
            if at_ns > self.pll_anchor_ns {
                self.pll_anchor_ms += (at_ns - self.pll_anchor_ns) as f64 / 1_000_000.0 * self.pll_effective_rate;
                self.pll_anchor_ns = at_ns;
            }
            self.pll_effective_rate = rate;
        }
    }

    /// Starts the voice; `false` when there was nothing to start (unknown or empty sample).
    fn start_voice(&mut self, t: Trigger) -> bool {
        let id = SampleId(t.sample);
        let Some(sample) = &self.samples[id.slot()] else {
            return false;
        };
        if sample.id != id || sample.buffer.frames == 0 {
            return false;
        }
        let concurrency = sample.buffer.concurrency.max(1);
        let volume = clean_volume(t.volume);
        let (pl, pr) = pan_gains(clean_balance(t.balance));
        self.voice_seq += 1;
        let voice = Voice {
            id,
            gameplay: t.gameplay,
            pos: 0,
            step: (f64::from(clean_ratio(t.ratio)) * ONE_FRAME as f64).round() as u64,
            gain_l: volume * pl,
            gain_r: volume * pr,
            seq: self.voice_seq,
        };
        // lazer: Sample.PlaybackConcurrency with BassFlags.SampleOverrideLongestPlaying: at its limit a sample's new play takes over the
        // copy that has played longest
        let mut playing = 0;
        let longest = self.voices.iter().enumerate().filter(|(_, v)| v.id == id)
            .inspect(|_| playing += 1).min_by_key(|(_, v)| v.seq);
        if playing < concurrency && self.voices.len() < self.voices.capacity() {
            self.voices.push(voice);
        } else {
            // The sample limit and the global voice limit share the same victim.
            // Only scan the other voices if no copy of this sample is playing.
            let oldest = longest.or_else(|| self.voices.iter().enumerate().min_by_key(|(_, v)| v.seq));
            let Some((i, _)) = oldest else { return false };
            self.voices[i] = voice;
        }
        true
    }

    fn drain_commands(&mut self, callback_now_ns: u64) -> Option<PendingTransport> {
        let mut transport: Option<PendingTransport> = None;

        while let Ok(cmd) = self.commands.pop() {
            match cmd {
                Cmd::SetMusic {
                    music,
                    epoch,
                    seek_epoch,
                    at_time_ns,
                } => {
                    if let Some(old) = self.music.replace(music) {
                        self.send_garbage(Garbage::Music(old));
                    }
                    self.first_music_pending = true;
                    let rate = transport.as_ref().map_or(self.rate, |t| t.rate);
                    transport = Some(PendingTransport {
                        epoch,
                        seek_epoch,
                        at_time_ns,
                        map_ms: 0.0,
                        playing: false,
                        rate,
                        reset_processor: true,
                        continuous: false,
                    });
                }
                Cmd::Play {
                    epoch,
                    at_time_ns,
                    map_ms,
                } => {
                    let prev_seek = transport.as_ref().map_or(self.seek_epoch, |t| t.seek_epoch);
                    let prev_rate = transport.as_ref().map_or(self.rate, |t| t.rate);
                    let prev_reset = transport.as_ref().is_some_and(|t| t.reset_processor);
                    transport = Some(PendingTransport {
                        epoch,
                        seek_epoch: prev_seek,
                        at_time_ns,
                        map_ms,
                        playing: true,
                        rate: prev_rate,
                        reset_processor: prev_reset,
                        // A play carries its own position: the stream starts there, not where it left off.
                        continuous: false,
                    });
                }
                Cmd::Pause { epoch, map_ms } => {
                    let prev_seek = transport.as_ref().map_or(self.seek_epoch, |t| t.seek_epoch);
                    let prev_rate = transport.as_ref().map_or(self.rate, |t| t.rate);
                    let prev_reset = transport.as_ref().is_some_and(|t| t.reset_processor);
                    transport = Some(PendingTransport {
                        epoch,
                        seek_epoch: prev_seek,
                        at_time_ns: callback_now_ns,
                        map_ms,
                        playing: false,
                        rate: prev_rate,
                        reset_processor: prev_reset,
                        continuous: false,
                    });
                }
                Cmd::Seek {
                    playing,
                    epoch,
                    seek_epoch,
                    at_time_ns,
                    map_ms,
                } => {
                    self.voices.retain(|v| !v.gameplay);
                    let prev_rate = transport.as_ref().map_or(self.rate, |t| t.rate);
                    transport = Some(PendingTransport {
                        epoch,
                        seek_epoch,
                        at_time_ns,
                        map_ms,
                        playing,
                        rate: prev_rate,
                        reset_processor: true,
                        continuous: false,
                    });
                }
                Cmd::SetRate {
                    epoch,
                    at_time_ns,
                    map_ms,
                    rate,
                } => {
                    let prev_playing = transport.as_ref().map_or(self.playing, |t| t.playing);
                    let prev_seek = transport.as_ref().map_or(self.seek_epoch, |t| t.seek_epoch);
                    let prev_reset = transport.as_ref().is_some_and(|t| t.reset_processor);
                    let continuous = transport.as_ref().is_none_or(|t| t.continuous && !t.reset_processor);
                    transport = Some(PendingTransport {
                        epoch,
                        seek_epoch: prev_seek,
                        at_time_ns,
                        map_ms,
                        playing: prev_playing,
                        rate,
                        reset_processor: prev_reset,
                        continuous,
                    });
                }
                Cmd::SetSpeedProcessor {
                    epoch,
                    at_time_ns,
                    map_ms,
                    processor,
                } => {
                    let old = std::mem::replace(&mut self.speed_processor, processor);
                    self.send_garbage(Garbage::Processor(old));
                    let prev_playing = transport.as_ref().map_or(self.playing, |t| t.playing);
                    let prev_seek = transport.as_ref().map_or(self.seek_epoch, |t| t.seek_epoch);
                    let prev_rate = transport.as_ref().map_or(self.rate, |t| t.rate);
                    let continuous = transport.as_ref().is_none_or(|t| t.continuous && !t.reset_processor);
                    transport = Some(PendingTransport {
                        epoch,
                        seek_epoch: prev_seek,
                        at_time_ns,
                        map_ms,
                        playing: prev_playing,
                        rate: prev_rate,
                        reset_processor: true,
                        continuous,
                    });
                }
                Cmd::FailStart => self.fail_cmd = Some(true),
                Cmd::ClearSamplesFrom { from, mut bin } => {
                    self.voices.retain(|v| !(from..MAX_SAMPLES).contains(&v.id.slot()));
                    for slot in &mut self.samples[from..MAX_SAMPLES] {
                        if let Some(old) = slot.take() {
                            // The sender reserved room for all occupied slots in this range.
                            bin.push(old.buffer);
                        }
                    }
                    self.send_garbage(Garbage::Bin(bin));
                }
                Cmd::RegisterSample { id, sample } => {
                    let idx = id.slot();
                    if let Some(old) = self.samples[idx].replace(RegisteredSample { id, buffer: sample }) {
                        self.voices.retain(|v| v.id.slot() != idx);
                        self.send_garbage(Garbage::Sample(old.buffer));
                    }
                }
                Cmd::Restore {
                    music,
                    epoch,
                    seek_epoch,
                    at_time_ns,
                    map_ms,
                    rate,
                    playing,
                } => {
                    match music {
                        Some(m) => {
                            if let Some(old) = self.music.replace(m) {
                                self.send_garbage(Garbage::Music(old));
                            }
                        }
                        None => {
                            if let Some(old) = self.music.take() {
                                self.send_garbage(Garbage::Music(old));
                            }
                        }
                    }
                    transport = Some(PendingTransport {
                        epoch,
                        seek_epoch,
                        at_time_ns,
                        map_ms,
                        playing,
                        rate,
                        reset_processor: true,
                        continuous: false,
                    });
                }
            }
        }

        transport
    }

    /// A WASAPI shared wake-up that found `queued` frames in the endpoint buffer (zero after warm-up = underrun).
    #[cfg(target_os = "windows")]
    pub fn note_wake(&self, queued: u32, past_warmup: bool) {
        self.stats.note_wake(queued, past_warmup);
    }

    /// The output delay changed for good (the backend queues a different amount): the next callbacks measure the
    /// steady latency again instead of keeping the old one.
    #[cfg(target_os = "windows")]
    pub fn relock_latency(&mut self) {
        self.steady_latency = SteadyLatency::new();
    }

    /// Renders `out.len() / channels` frames into `out` and updates the shared clock.
    pub fn render<T: SizedSample + FromSample<f32>>(
        &mut self,
        out: &mut [T],
        reported_delay: Duration,
    ) {
        // One QPC pair brackets the whole callback (its duration is recorded at the end): the callback's own work
        // is then separable from how late it woke (the gap `record_callback` keeps). Two readings, no allocation.
        let render_started_qpc = crate::latency::qpc_now();
        let now_ns = self.clock.time.now_ns();
        let channels = self.channels;
        let frame_count = out.len() / channels;

        let latency = if self.use_steady_latency {
            self.steady_latency
                .of(reported_delay, frame_count, self.device_rate)
        } else {
            reported_delay
        };
        let latency_ms = latency.as_secs_f64() * 1000.0;

        let expected_ns = (frame_count as u64).saturating_mul(1_000_000_000) / u64::from(self.device_rate.max(1));
        self.stats
            .record_callback(now_ns, frame_count as u32, latency_ms, expected_ns);

        // 1. Drain control commands and update playback timeline + PLL clock.
        let had_fail = self.fail.is_some();
        let written_before = if self.music.is_some() { self.written_raw_ms() } else { 0.0 };
        let transport = self.drain_commands(now_ns);
        // any transport change (play, pause, seek, a new rate or track) ends the fail animation
        if transport.is_some() {
            self.fail = None;
        }
        if let Some(tr) = transport {
            let was_playing = self.playing;
            let old_rate = self.rate;
            self.applied_epoch = tr.epoch;
            self.seek_epoch = tr.seek_epoch;
            self.playing = tr.playing;
            self.rate = tr.rate;

            // A pure speed change while playing keeps the stretcher's stream (no
            // click, no clock jump); a pure speed change on a processor that
            // cannot continue restarts exactly where the written stream left off
            // (also no click, no skip or repeat in the heard music); everything
            // else starts a new stream.
            let continuing = was_playing
                && tr.playing
                && tr.continuous
                && !tr.reset_processor
                && !had_fail
                && self.music.is_some()
                && self.speed_processor.keeps_stream_on_rate_change();
            let continuous_restart = was_playing
                && tr.playing
                && tr.continuous
                && self.music.is_some()
                && !had_fail
                && !continuing;

            if continuing {
                // The music between the command and this callback was played at
                // the old rate, so extrapolate the anchor at the old rate. The
                // heard slope also stays at the old rate until the buffered
                // frames drain (one latency), so queue the slope switch there.
                let elapsed_ms = (now_ns as i128 - tr.at_time_ns as i128) as f64 / 1_000_000.0;
                self.process_slopes(now_ns);
                let heard_slope = self.pll_effective_rate;
                self.pll_anchor_ms = tr.map_ms + elapsed_ms * old_rate;
                self.pll_anchor_ns = now_ns;
                self.pll_effective_rate = heard_slope;
                self.pll_initialized = true;
                self.enqueue_slope(now_ns.saturating_add(latency.as_nanos() as u64), self.rate);
                self.push_history(now_ns);
            } else if continuous_restart {
                let elapsed_ms = (now_ns as i128 - tr.at_time_ns as i128) as f64 / 1_000_000.0;
                let audible_now_ms = tr.map_ms + elapsed_ms * old_rate;
                self.process_slopes(now_ns);
                let heard_slope = self.pll_effective_rate;
                self.segment_start_ms = written_before;
                self.segment_frames = 0;
                self.pll_anchor_ms = audible_now_ms;
                self.pll_anchor_ns = now_ns;
                self.pll_effective_rate = heard_slope;
                self.pll_initialized = true;
                self.speed_processor.restart(self.segment_start_ms);
                self.enqueue_slope(now_ns.saturating_add(latency.as_nanos() as u64), self.rate);
                self.push_history(now_ns);
            } else if self.playing {
                let elapsed_ms = (now_ns as i128 - tr.at_time_ns as i128) as f64 / 1_000_000.0;
                let audible_now_ms = tr.map_ms + elapsed_ms * self.rate;
                // Frame 0 written right now will reach the speakers `latency_ms` later.
                let written_raw_ms =
                    audible_now_ms + latency_ms * self.rate - self.music_offset_ms;
                self.segment_start_ms = written_raw_ms;
                self.segment_frames = 0;
                self.pll_anchor_ms = audible_now_ms;
                self.pll_anchor_ns = now_ns;
                self.pll_effective_rate = self.rate;
                self.pll_initialized = true;
                self.speed_processor.restart(self.segment_start_ms);
                self.clear_history();
                self.clear_slopes();
                self.push_history(now_ns);
            } else {
                self.segment_start_ms = tr.map_ms - self.music_offset_ms;
                self.segment_frames = 0;
                self.pll_anchor_ms = tr.map_ms;
                self.pll_anchor_ns = now_ns;
                self.pll_effective_rate = 0.0;
                self.pll_initialized = false;
                self.speed_processor.restart(self.segment_start_ms);
                self.clear_history();
                self.clear_slopes();
            }
        } else if self.playing && self.fail.is_none() {
            self.process_slopes(now_ns);
            self.push_history(now_ns);
            let audio_ms = self.heard_raw_ms(now_ns, latency_ms) + self.music_offset_ms;

            if !self.pll_initialized {
                self.pll_anchor_ms = audio_ms;
                self.pll_anchor_ns = now_ns;
                self.pll_effective_rate = self.rate;
                self.pll_initialized = true;
            } else {
                let dt_ms = (now_ns as i128 - self.pll_anchor_ns as i128) as f64 / 1_000_000.0;
                let predicted_ms = self.pll_anchor_ms + dt_ms * self.pll_effective_rate;
                let err = audio_ms - predicted_ms;

                self.pll_anchor_ns = now_ns;
                if self.music.is_some() && dt_ms > SNAP_FORWARD_THRESHOLD_MS && err < -SNAP_FORWARD_THRESHOLD_MS * self.rate {
                    // Output stopped while the gameplay clock kept running. The old device
                    // buffer has drained. Resume at the position due when this block becomes
                    // audible, as on device reopen. Ordinary callback jitter stays on the PLL.
                    self.segment_start_ms = predicted_ms + latency_ms * self.rate - self.music_offset_ms;
                    self.segment_frames = 0;
                    self.speed_processor.restart(self.segment_start_ms);
                    self.pll_anchor_ms = predicted_ms;
                    self.pll_effective_rate = self.rate;
                    self.clear_slopes();
                    self.clear_history();
                    self.push_history(now_ns);
                } else if err > SNAP_FORWARD_THRESHOLD_MS {
                    // Severe forward catch-up (e.g., after OS suspend). Still monotonic.
                    self.pll_anchor_ms = audio_ms;
                    self.pll_effective_rate = self.rate;
                    self.clear_slopes();
                } else {
                    // Anchor exactly at `predicted_ms` for 0-discontinuity handoff,
                    // and gently steer `effective_rate` to absorb `err`. The base
                    // is the line's current slope (a queued rate switch may still
                    // be pending, with the heard slope still at the old rate).
                    self.pll_anchor_ms = predicted_ms;
                    let max_frac = if err.abs() > 20.0 {
                        PLL_LARGE_CORR_FRAC
                    } else {
                        PLL_MAX_CORR_FRAC
                    };
                    let base = self.pll_effective_rate;
                    let max_corr = max_frac * base;
                    let corr = (err / PLL_TAU_MS).clamp(-max_corr, max_corr);
                    self.pll_effective_rate = (base + corr).max(0.01 * base);
                }
            }
        }

        match self.fail_cmd.take() {
            // lazer: FailAnimationContainer.Start, with the music at the position the next frame would have played
            Some(true) if self.playing && self.music.is_some() && self.fail.is_none() => {
                self.fail = Some(FailTape::new(self.written_raw_ms()));
            }
            // lazer: FailAnimationContainer.Stop: the filters and the frequency adjustment go, the stream carries on from where it is
            Some(false) => {
                if let Some(tape) = self.fail.take() {
                    self.segment_start_ms = tape.position_ms();
                    self.segment_frames = 0;
                    self.pll_anchor_ms = tape.position_ms() - latency_ms * self.rate + self.music_offset_ms;
                    self.pll_anchor_ns = now_ns;
                    self.pll_effective_rate = self.rate;
                    self.pll_initialized = true;
                    self.speed_processor.restart(self.segment_start_ms);
                    self.clear_history();
                    self.clear_slopes();
                    self.push_history(now_ns);
                }
            }
            _ => {}
        }

        // The fail animation plays the music by its own tape: the clock follows the tape, whose speed changes every frame.
        if let (Some(tape), Some(music)) = (self.fail.as_ref(), self.music.as_deref()) {
            let elapsed = tape.elapsed_ms(self.device_rate);
            let ahead = frame_count as f64 * 1000.0 / f64::from(self.device_rate) / 2.0;
            let speed_now = FailTape::speed_at(elapsed, self.rate, music.sample_rate());
            self.pll_anchor_ms = tape.position_ms() - latency_ms * speed_now + self.music_offset_ms;
            self.pll_anchor_ns = now_ns;
            self.pll_effective_rate = FailTape::speed_at(elapsed + ahead, self.rate, music.sample_rate());
            self.pll_initialized = true;
        }

        // 2. Publish lock-free clock snapshot for all `Clock::now_ms()` readers.
        // A queued slope switch inside the next callback interval cannot be
        // represented by one line; publish the interval's average slope instead
        // (exact at both ends, at most half the slope jump off in the middle).
        let publish_rate = if self.playing {
            let mut r = self.pll_effective_rate;
            if expected_ns > 0 && self.slope_len > 0 {
                let (switch_ns, switch_rate) = self.slope_q[0];
                let end_ns = now_ns.saturating_add(expected_ns);
                if switch_ns > now_ns && switch_ns < end_ns {
                    let f = (switch_ns - now_ns) as f64 / expected_ns as f64;
                    r = f * r + (1.0 - f) * switch_rate;
                }
            }
            r
        } else {
            0.0
        };
        self.clock.audio_slot.write(ClockSnapshot {
            epoch: self.applied_epoch,
            seek_epoch: self.seek_epoch,
            anchor_map_ms: self.pll_anchor_ms,
            anchor_time_ns: self.pll_anchor_ns,
            effective_rate: publish_rate,
            playing: self.playing,
        });

        // 3. Start the sounds the game asked for since the last callback. They begin
        // with the first frame of this block (this is the trigger-to-mix latency).
        // The first trigger of the block reads the clock once; the voice starts with this block's first frame, and
        // `reported_delay` is the delay of that frame (see `latency`).
        let mut rendered_qpc = 0i64;
        while let Some(t) = self.triggers.pop() {
            // A seek may have overtaken hits queued by the previous attempt. Keep UI samples
            // and hits queued after the seek, even if both queues drain in this same callback.
            if t.gameplay && t.seek_epoch < self.seek_epoch {
                continue;
            }
            if rendered_qpc == 0 {
                rendered_qpc = crate::latency::qpc_now();
            }
            if self.start_voice(t) {
                if t.gameplay {
                    self.stats.hits.record(t.stamps, t.queued_qpc, rendered_qpc, reported_delay.as_nanos() as u64);
                }
            } else if t.gameplay {
                self.stats.hits.note_no_voice_drop();
            }
        }
        for (player, slot) in self.loops.iter_mut().zip(self.loop_bank.slots.iter()) {
            player.sync(slot, |id| sample_is_loaded(&self.sample_ids, id));
        }

        // 4. Mix music, hit-sound voices and loops.
        // lazer: `MasterVolumeMeter.muteAdjustment` (a `Volume` adjustment of 0 on the audio manager) when muted
        let master = if self.track_fx.muted() { 0.0 } else { f32::from_bits(self.volumes[0].load(Ordering::Relaxed)) };
        // lazer: the track mixer's `AudioFilter`s and the track's volume adjustments (duck, player loader), set once per block
        for (slot, f) in self.low_pass.iter_mut().enumerate() {
            f.set_cutoff(self.track_fx.low(slot));
        }
        for (slot, f) in self.high_pass.iter_mut().enumerate() {
            f.set_cutoff(self.track_fx.high(slot));
        }
        // lazer: `OsuGameBase.global_track_volume_adjust`, a `Volume` adjustment of 0.8 on every track
        let music_gain = master * f32::from_bits(self.volumes[1].load(Ordering::Relaxed)) * self.track_fx.volume() * GLOBAL_TRACK_VOLUME_ADJUST;
        // lazer: Skin.cs Skin.RecycleSamples keeps hits separate from Audio.Samples.
        // Read once per callback so held slider loops and ringing tails follow both controls.
        let [_, _, effects, hitsound] = &*self.volumes;
        let effect_gain = master * f32::from_bits(effects.load(Ordering::Relaxed));
        let hit_gain = master * f32::from_bits(hitsound.load(Ordering::Relaxed));
        let sample_gain = |gameplay| if gameplay { hit_gain } else { effect_gain };

        let base_segment_frames = self.segment_frames;
        let render_music = self.playing && self.music.is_some();

        if !render_music {
            self.stats.levels.idle(now_ns);
        } else if self.first_music_pending && frame_count > 0 {
            // lazer: no counterpart; the first callback that writes this music into the device buffer
            self.first_music_pending = false;
            self.stats.first_music_ns.store(now_ns, Ordering::Release);
        }
        let mut done = 0usize;
        while done < frame_count {
            let n = (frame_count - done).min(MUSIC_CHUNK_FRAMES);
            let bus = &mut self.music_scratch[..n * 2];
            if render_music && let Some(music) = self.music.as_deref() {
                // Chunks of a windowed buffer are read only inside a guard (see `stream`).
                let _read = music.read_guard();
                if let Some(tape) = self.fail.as_mut() {
                    tape.render(music, self.device_rate, self.rate, bus);
                } else {
                    self.speed_processor.render(
                        music,
                        self.device_rate,
                        self.rate,
                        self.segment_start_ms,
                        base_segment_frames + done as u64,
                        bus,
                    );
                }
                // the levels are taken before the music volume (see `levels`)
                self.stats.levels.push(bus, now_ns, self.device_rate);
                // lazer: the filters sit on the track mixer, so only the music passes through them (detached: no work at all)
                for f in self.low_pass.iter_mut().chain(self.high_pass.iter_mut()) {
                    f.process(bus);
                }
                // `x * 1.0 == x`: a full-volume music bus needs no pass over the samples.
                if music_gain != 1.0 {
                    for x in bus.iter_mut() {
                        *x *= music_gain;
                    }
                }
            } else {
                bus.fill(0.0);
            }

            // the watched sample's newest voice is mixed apart at unit gain, so its levels can be read (see `AudioEngine::sample_levels`)
            let watched = self.stats.watched_sample.load(Ordering::Relaxed);
            let probe = (watched != NOT_WATCHED)
                .then(|| self.voices.iter().enumerate().filter(|(_, v)| v.id.0 == watched).max_by_key(|(_, v)| v.seq).map(|(i, _)| i))
                .flatten();
            if probe.is_none() {
                self.stats.sample_levels.idle(now_ns);
            }
            if let Some(probe) = probe {
                for (i, v) in self.voices.iter_mut().enumerate() {
                    if let Some(sample) = &self.samples[v.id.slot()] {
                        let sample = &sample.buffer;
                        let gain = sample_gain(v.gameplay);
                        let (gl, gr) = (v.gain_l * gain, v.gain_r * gain);
                        if probe == i {
                            let tap = &mut self.probe_scratch[..n * 2];
                            tap.fill(0.0);
                            add_voice(v, sample, tap, n, 1.0, 1.0);
                            self.stats.sample_levels.push(tap, now_ns, self.device_rate);
                            for (o, s) in bus.as_chunks_mut::<2>().0.iter_mut().zip(tap.as_chunks::<2>().0.iter()) {
                                o[0] += s[0] * gl;
                                o[1] += s[1] * gr;
                            }
                        } else {
                            add_voice(v, sample, bus, n, gl, gr);
                        }
                    }
                }
            } else {
                // nothing is watched (the usual case): no per-voice test
                for v in self.voices.iter_mut() {
                    if let Some(sample) = &self.samples[v.id.slot()] {
                        let gain = sample_gain(v.gameplay);
                        add_voice(v, &sample.buffer, bus, n, v.gain_l * gain, v.gain_r * gain);
                    }
                }
            }

            for (player, slot) in self.loops.iter_mut().zip(self.loop_bank.slots.iter()) {
                let id = player.sample;
                let sample = self.samples[id.slot()].as_ref()
                    .filter(|sample| sample.id == id)
                    .map(|sample| sample.buffer.as_ref());
                player.render_add(slot, sample, bus, n, sample_gain(player.gameplay), self.device_rate);
            }

            let dst = &mut out[done * channels..(done + n) * channels];
            if channels == 2 {
                for (frame, src) in dst.as_chunks_mut::<2>().0.iter_mut().zip(bus.as_chunks::<2>().0.iter()) {
                    frame[0] = T::from_sample(src[0].clamp(-1.0, 1.0));
                    frame[1] = T::from_sample(src[1].clamp(-1.0, 1.0));
                }
            } else {
                for (frame, src) in dst.chunks_exact_mut(channels).zip(bus.as_chunks::<2>().0.iter()) {
                    let l = src[0].clamp(-1.0, 1.0);
                    let r = src[1].clamp(-1.0, 1.0);
                    if channels == 1 {
                        frame[0] = T::from_sample((l + r) * 0.5);
                    } else {
                        frame[0] = T::from_sample(l);
                        frame[1] = T::from_sample(r);
                        for s in &mut frame[2..] {
                            *s = T::from_sample(0.0);
                        }
                    }
                }
            }
            done += n;
        }

        if self.playing {
            self.segment_frames += frame_count as u64;
        }

        // Tells a windowed music buffer where the playhead is, so it keeps the audio around it decoded.
        if self.music.is_some() {
            let pos = match self.fail.as_ref() {
                Some(tape) => tape.position_ms(),
                None => self.written_raw_ms(),
            };
            if let Some(music) = self.music.as_deref() {
                music.set_playhead_ms(pos);
            }
        }

        if !self.voices.is_empty() {
            let samples = &self.samples;
            self.voices.retain(|v| {
                samples[v.id.slot()]
                    .as_ref()
                    .is_some_and(|s| (v.pos >> FRAC_BITS) < s.buffer.frames as u64)
            });
        }
        let loops = self.loops.iter().filter(|l| l.is_running()).count();
        self.stats.active_voices.store(self.voices.len() as u32, Ordering::Relaxed);
        self.stats.active_loops.store(loops as u32, Ordering::Relaxed);
        self.stats
            .callback_duration
            .record(crate::latency::qpc_elapsed_ns(render_started_qpc, crate::latency::qpc_now()));
    }

    #[cfg(test)]
    pub(crate) fn pop_one_cmd(&mut self) -> Option<Cmd> {
        self.commands.pop().ok()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::clock::TimeSource;
    use rtrb::RingBuffer;

    #[test]
    fn pause_keeps_pending_processor_reset_from_seek() {
        let shared = crate::Shared::new(TimeSource::fake().0, 0, 0);
        let (mut tx, rx) = RingBuffer::new(16);
        let (g_tx, _g_rx) = RingBuffer::new(16);
        let mut m = Mixer::new(
            rx,
            g_tx,
            shared.clock.clone(),
            shared.stats.clone(),
            shared.volumes.clone(),
            shared.track_fx.clone(),
            shared.triggers.clone(),
            shared.loops.clone(),
            shared.sample_ids.clone(),
            48_000,
            2,
            0.0,
            SpeedMode::default(),
            false,
        );
        tx.push(Cmd::Seek { playing: false, epoch: 1, seek_epoch: 1, at_time_ns: 10, map_ms: 5_000.0 }).unwrap();
        tx.push(Cmd::Pause { epoch: 2, map_ms: 5_000.0 }).unwrap();
        tx.push(Cmd::Play { epoch: 3, at_time_ns: 20, map_ms: 5_000.0 }).unwrap();
        let tr = m.drain_commands(15).expect("a transport");
        assert!(tr.playing);
        assert!(tr.reset_processor, "seek's processor reset was lost");

        tx.push(Cmd::Seek { playing: false, epoch: 4, seek_epoch: 2, at_time_ns: 30, map_ms: 1.0 }).unwrap();
        tx.push(Cmd::Pause { epoch: 5, map_ms: 1.0 }).unwrap();
        let tr = m.drain_commands(31).expect("a transport");
        assert!(!tr.playing && tr.reset_processor);
    }

    /// A slot replaced by a shorter sample while a voice of the old one plays past the new length must not panic the
    /// audio thread (the bench rig crashed the game this way on fast map switches: "range start index 90368 out of
    /// range for slice of length 90000").
    #[test]
    fn a_shorter_sample_in_a_playing_slot_does_not_panic() {
        let shared = crate::Shared::new(TimeSource::fake().0, 0, 0);
        let (mut tx, rx) = RingBuffer::new(64);
        let (g_tx, _g_rx) = RingBuffer::new(16);
        let mut m = Mixer::new(
            rx,
            g_tx,
            shared.clock.clone(),
            shared.stats.clone(),
            shared.volumes.clone(),
            shared.track_fx.clone(),
            shared.triggers.clone(),
            shared.loops.clone(),
            shared.sample_ids.clone(),
            48_000,
            2,
            0.0,
            SpeedMode::default(),
            false,
        );
        let long = 48_000;
        tx.push(Cmd::RegisterSample { id: SampleId(0), sample: Arc::new(SampleBuffer { samples: Arc::from(vec![0.1; long * 2]), frames: long, concurrency: MAX_VOICES }) }).unwrap();
        let mut out = vec![0.0f32; 128 * 2];
        m.render(&mut out, Duration::from_millis(5));
        shared.triggers.push(Trigger { seek_epoch: 0, sample: 0, volume: 0.5, balance: 0.0, ratio: 1.0, stamps: Default::default(), queued_qpc: 0, gameplay: true });
        for _ in 0..300 {
            m.render(&mut out, Duration::from_millis(5));
        }
        assert_eq!(m.voices.len(), 1, "the voice plays past frame 38 400");
        // the voice is now beyond the new sample's length; the swap and the next callbacks must neither panic nor play it
        tx.push(Cmd::RegisterSample { id: SampleId(0), sample: Arc::new(SampleBuffer { samples: Arc::from(vec![0.2; 1000 * 2]), frames: 1000, concurrency: MAX_VOICES }) }).unwrap();
        m.render(&mut out, Duration::from_millis(5));
        assert!(m.voices.is_empty());
        assert!(out.iter().all(|x| *x == 0.0), "no part of the new sample plays for the old voice");
    }

    /// lazer: `Sample.PlaybackConcurrency` with `SampleOverrideLongestPlaying`: a sample with a limit of 3 sounds three copies at once,
    /// the fourth play takes over the copy that started first, and another sample's copies are left alone.
    #[test]
    fn a_sample_sounds_at_most_its_concurrency_and_loses_its_longest_playing_copy() {
        let shared = crate::Shared::new(TimeSource::fake().0, 0, 0);
        let (mut tx, rx) = RingBuffer::new(64);
        let (g_tx, _g_rx) = RingBuffer::new(16);
        let mut m = Mixer::new(rx, g_tx, shared.clock.clone(), shared.stats.clone(), shared.volumes.clone(), shared.track_fx.clone(), shared.triggers.clone(), shared.loops.clone(), shared.sample_ids.clone(), 48_000, 2, 0.0, SpeedMode::default(), false);
        let long = 48_000;
        for (id, concurrency) in [(0, 3), (1, 6)] {
            tx.push(Cmd::RegisterSample { id: SampleId(id), sample: Arc::new(SampleBuffer { samples: Arc::from(vec![0.1; long * 2]), frames: long, concurrency }) }).unwrap();
        }
        let mut out = vec![0.0f32; 128 * 2];
        m.render(&mut out, Duration::from_millis(5));
        let play = |sample| shared.triggers.push(Trigger { seek_epoch: 0, sample, volume: 0.5, balance: 0.0, ratio: 1.0, stamps: Default::default(), queued_qpc: 0, gameplay: true });
        play(1);
        for _ in 0..5 {
            play(0);
        }
        m.render(&mut out, Duration::from_millis(5));
        let of = |m: &Mixer, id: u32| m.voices.iter().filter(|v| v.id.0 == id).count();
        assert_eq!(of(&m, 0), 3, "a limit of 3 holds");
        assert_eq!(of(&m, 1), 1, "the other sample keeps its copy");
        // the copies that remain are the three played last (seq 4, 5, 6 of 2..=6: the first two of sample 0 were taken over)
        let mut seqs: Vec<u64> = m.voices.iter().filter(|v| v.id.0 == 0).map(|v| v.seq).collect();
        seqs.sort_unstable();
        assert_eq!(seqs, vec![4, 5, 6]);

        // Both an active hit and an unconsumed hit belong to the old timeline. A menu
        // sound and the hit from the new timeline survive the same callback.
        play(0);
        tx.push(Cmd::Seek { playing: false, epoch: 1, seek_epoch: 1, at_time_ns: 1, map_ms: 0.0 }).unwrap();
        for (sample, gameplay, seek_epoch) in [(0, false, 0), (1, true, 1)] {
            assert!(shared.triggers.push(Trigger { seek_epoch, sample, volume: 0.5, balance: 0.0, ratio: 1.0, stamps: Default::default(), queued_qpc: 0, gameplay }));
        }
        m.render(&mut out, Duration::from_millis(5));
        assert_eq!(of(&m, 0), 1);
        assert_eq!(of(&m, 1), 1);
        assert!(m.voices.iter().all(|v| v.gameplay == (v.id.0 == 1)));
    }

}
