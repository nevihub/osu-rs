//! Low-latency sound output and audio-driven game clock for `osu-rs`.
//!
//! In a rhythm game the sound card is the master clock: the audio callback
//! renders music and hit sounds lock-free, tracks exact sample progress, and
//! publishes interpolation anchors via a wait-free seqlock so [`Clock::now_ms`]
//! is smooth at 1000+ Hz, strictly monotonic while playing (except on `seek`),
//! and accounts for device output delay.

mod backend;
mod clock;
pub mod fail;
mod filter;
mod decode;
mod latency;
mod levels;
mod mixer;
mod resample;
mod riff_fallback;
mod stream;
mod voices;
#[cfg(target_os = "windows")]
mod wasapi;

use std::collections::HashMap;
use std::fmt;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use rtrb::{Consumer, Producer, RingBuffer};
use thiserror::Error;

pub use crate::backend::{list_output_device_entries, FakeAudioDevice, FakeDeviceConfig, OutputDevice};
pub use crate::clock::Clock;
pub use crate::filter::{FILTER_Q, FILTER_SLOTS, MAX_LOWPASS_CUTOFF, MIN_HIGHPASS_CUTOFF};
pub use crate::levels::{FFT_SIZE, FREQUENCY_BINS, MusicLevels};
pub use crate::latency::{HitLatency, HitStamps, PartStats, qpc_freq, qpc_now};
pub use crate::resample::SpeedMode;
pub use crate::voices::{LOOP_FADE_OUT_MS, LOOP_MAX_RATIO, LOOP_MIN_RATIO, MAX_LOOPS};

/// Number of one-shot hit-sound voices that can sound at once. When all are busy, a
/// new [`AudioEngine::play_sample_with`] replaces the oldest voice of the same
/// sample (or, if that sample has no voice, the oldest voice of any sample).
pub const MAX_VOICES: usize = crate::mixer::MAX_VOICES;
/// osu-framework's `Sample.DEFAULT_CONCURRENCY`: how many copies of a sample sound at once when nothing sets it.
pub const DEFAULT_CONCURRENCY: usize = 2;
/// lazer's `OsuGameBase.SAMPLE_CONCURRENCY`, set on every sample store (the game's, the skin's and the beatmap's).
pub const SAMPLE_CONCURRENCY: usize = 6;

use crate::backend::{OpenedDeviceInfo, OutputBackend, StreamErrorSlot, open_real_device};
use crate::clock::{ClockShared, ClockSnapshot, StatsShared, TimeSource};
use crate::decode::{Bytes, ProbeInfo, decode_sample_bytes, resample_stereo_offline};
use crate::stream::{CHUNK_SHIFT, Loaded, MusicBuffer, Plan, WINDOW_SHIFT, WindowCfg, load_streaming, load_virtual, load_whole};
use crate::mixer::{
    CMD_QUEUE_CAPACITY, Cmd, GARBAGE_QUEUE_CAPACITY, Garbage, MAX_SAMPLES, Mixer, SAMPLE_SLOTS,
    SampleBuffer,
};
use crate::resample::make_speed_processor;
use crate::voices::{
    LoopBank, TRIGGER_QUEUE_CAPACITY, Trigger, TriggerQueue, clean_balance, clean_ratio, clean_volume,
};

/// Smallest wait between two automatic re-open attempts of [`AudioEngine::recover`].
const RECOVER_BACKOFF: Duration = Duration::from_millis(1000);

/// Minimum allowed playback rate.
pub const MIN_RATE: f64 = 0.25;
/// Maximum allowed playback rate.
pub const MAX_RATE: f64 = 3.0;

/// How much music [`AudioEngine::load_music_streaming`] decodes before it returns, from the start position.
pub const STREAM_HEAD_MS: f64 = 4000.0;
/// Chunk size of a preview: 8192 frames (186 ms at 44.1 kHz), so a short head is not rounded up to seconds.
const PREVIEW_CHUNK_SHIFT: u32 = 13;

/// Active output backend path reported by [`AudioStats`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OutputPath {
    /// Direct WASAPI low-latency shared mode (`IAudioClient3::InitializeSharedAudioStream`).
    WasapiSharedLowLatency,
    /// Direct WASAPI event-driven shared mode (`IAudioClient::Initialize`).
    WasapiShared,
    /// Direct WASAPI exclusive event-driven mode (`AUDCLNT_SHAREMODE_EXCLUSIVE`).
    WasapiExclusive,
    /// Fallback `cpal` output stream.
    Cpal,
    /// Device-free fake audio driver for tests and benchmarks.
    Fake,
}

impl fmt::Display for OutputPath {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::WasapiSharedLowLatency => f.write_str("WASAPI IAudioClient3 shared (low-latency)"),
            Self::WasapiShared => f.write_str("WASAPI IAudioClient shared"),
            Self::WasapiExclusive => f.write_str("WASAPI exclusive"),
            Self::Cpal => f.write_str("cpal"),
            Self::Fake => f.write_str("fake"),
        }
    }
}

/// Requested output backend selection policy on [`AudioConfig`].
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum BackendPreference {
    /// Default: on Windows try `IAudioClient3` low-latency shared -> plain
    /// `IAudioClient` shared -> `cpal` (or WASAPI exclusive when `exclusive` is `true`).
    /// On non-Windows platforms uses `cpal`.
    #[default]
    Auto,
    /// Force plain WASAPI `IAudioClient` event-driven shared mode (skips `IAudioClient3`).
    WasapiShared,
    /// Force the `cpal` output path.
    Cpal,
}

/// Configuration for [`AudioEngine`].
#[derive(Clone, Debug)]
pub struct AudioConfig {
    /// Requested output period / buffer size in frames.
    ///
    /// `None` requests the smallest period/buffer the device allows.
    pub buffer_frames: Option<u32>,
    /// Global music timing offset in milliseconds.
    ///
    /// Positive values advance the reported clock relative to the audio stream
    /// (`clock_ms = raw_audible_ms + music_offset_ms`), matching osu!lazer's
    /// `FramedBeatmapClock` offset convention
    /// (`// lazer: osu.Game/Beatmaps/FramedBeatmapClock.cs FramedBeatmapClock.Seek`).
    pub music_offset_ms: f64,
    /// Whether `symphonia` trims encoder delay / padding frames when decoding
    /// (e.g., LAME Xing/Info gapless metadata in MP3 files). Defaults to `true`.
    pub gapless: bool,
    /// Speed-change processing mode. Defaults to [`SpeedMode::PreservePitch`].
    pub speed_mode: SpeedMode,
    /// Opt-in WASAPI exclusive event-driven mode (off by default, because it
    /// silences every other application on the output device).
    ///
    /// When `true`, opening fails with [`AudioError::ExclusiveMode`] naming the
    /// reason rather than silently falling back to shared mode.
    pub exclusive: bool,
    /// Output backend selection override. Defaults to [`BackendPreference::Auto`].
    pub backend: BackendPreference,
    /// Ask Windows for a raw shared stream (`AUDCLNT_STREAMOPTIONS_RAW`): no system effects or enhancements on the
    /// way out (a driver that does not support it falls back to the normal stream; see
    /// [`AudioStats::raw_mode`]). Defaults to `true`.
    pub raw_mode: bool,
    /// Optional output device endpoint ID (`None` = system default).
    pub device_id: Option<String>,
}

impl Default for AudioConfig {
    fn default() -> Self {
        Self {
            buffer_frames: None,
            music_offset_ms: 0.0,
            gapless: true,
            speed_mode: SpeedMode::default(),
            exclusive: false,
            backend: BackendPreference::Auto,
            raw_mode: true,
            device_id: None,
        }
    }
}

/// Errors returned by [`AudioEngine`].
#[derive(Debug, Error)]
pub enum AudioError {
    #[error("no audio output device available")]
    NoOutputDevice,
    #[error("exclusive audio mode failed: {0}")]
    ExclusiveMode(String),
    #[error("audio device error: {0}")]
    Device(String),
    #[error("audio decode error: {0}")]
    Decode(String),
    #[error("sample bank full (maximum {MAX_SAMPLES} samples per bank)")]
    SampleBankFull,
    #[error("sample ID space exhausted")]
    SampleIdsExhausted,
    #[error("could not read sample: {0}")]
    SampleFile(#[from] std::io::Error),
    #[error("audio command queue is full")]
    CommandQueueFull,
}

/// Fatal runtime stream error reported after an active output stream stops unexpectedly.
#[derive(Clone, Debug, PartialEq, Eq, Error)]
pub enum StreamError {
    #[error("audio device was disconnected or invalidated")]
    DeviceLost,
    #[error("default audio output device changed")]
    DefaultDeviceChanged,
    #[error("audio device stalled (no render event for {timeout_ms} ms)")]
    DeviceStalled { timeout_ms: u64 },
    #[error("audio stream error: {0}")]
    Other(String),
}

/// A stretch of a track decoded by [`AudioEngine::decode_music_segment`] or
/// [`AudioEngine::decode_music_preview`], ready for [`AudioEngine::install_music`]. A preview may still be
/// filling in behind the head ([`is_complete`](Self::is_complete)); playing it is safe at any time.
pub struct DecodedMusic {
    buffer: Arc<MusicBuffer>,
    info: ProbeInfo,
    /// What the stretch is bounded by (`decode_music_segment`'s `max_ms`), for the length estimate while it loads.
    max_ms: Option<f64>,
    bytes_len: usize,
}

impl DecodedMusic {
    /// Where in the track the first decoded frame is, in ms.
    pub fn starts_at_ms(&self) -> f64 {
        let rate = self.buffer.sample_rate();
        match self.buffer.origin_frame() {
            0 => 0.0,
            f => f as f64 * 1000.0 / f64::from(rate.max(1)),
        }
    }

    /// Length of the decoded stretch in ms: exact when [`is_complete`](Self::is_complete), else an estimate.
    pub fn duration_ms(&self) -> f64 {
        music_length(&self.buffer, &self.info, self.max_ms, self.bytes_len).1
    }

    /// True when the whole stretch is decoded (always the case for [`AudioEngine::decode_music_segment`]).
    pub fn is_complete(&self) -> bool {
        self.buffer.is_complete()
    }
}

/// Metadata returned when loading music.
#[derive(Clone, Copy, Debug)]
pub struct MusicInfo {
    pub sample_rate: u32,
    pub channels: u16,
    /// Frames in the track. An estimate while `complete` is false (see [`AudioEngine::music_progress`]).
    pub frames: usize,
    pub duration_ms: f64,
    /// Leading encoder delay reported by the container/demuxer, if any (frames).
    pub encoder_delay_frames: Option<u32>,
    /// False when the rest of the track is still being decoded in the background; `frames` and `duration_ms`
    /// are then estimates from the container (or the file size).
    pub complete: bool,
}

/// How far a streamed music load is, from [`AudioEngine::music_progress`].
#[derive(Clone, Debug, PartialEq)]
pub struct MusicProgress {
    /// The whole track is decoded.
    pub complete: bool,
    /// Frames in the track when `complete`, else the estimate (see [`MusicInfo::frames`]).
    pub frames: usize,
    pub duration_ms: f64,
    /// Why the background decode stopped early (the rest of the track is then silent).
    pub error: Option<String>,
}

/// Frames and ms of a loaded or loading buffer: exact when complete, else from the container, else the file size at
/// 128 kbit/s.
fn music_length(buf: &MusicBuffer, info: &ProbeInfo, max_ms: Option<f64>, bytes_len: usize) -> (usize, f64) {
    let rate = f64::from(buf.sample_rate().max(1));
    let frames = match buf.state.total_frames() {
        Some(t) => t,
        None => {
            let track = info.frames.map_or_else(|| (bytes_len as f64 * 8.0 / 128_000.0 * rate) as usize, |f| f as usize);
            let mut est = track.saturating_sub(buf.origin_frame());
            if let Some(m) = max_ms {
                est = est.min((m / 1000.0 * rate) as usize);
            }
            est.max(buf.frames_so_far())
        }
    };
    (frames, (frames as f64 / rate) * 1000.0)
}

/// Opaque identifier for a loaded short hit-sound sample.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct SampleId(pub(crate) u32);

impl SampleId {
    fn slot(self) -> usize {
        self.0 as usize % SAMPLE_SLOTS
    }
}

type SampleIds = [AtomicU32; SAMPLE_SLOTS];

fn sample_is_loaded(ids: &SampleIds, id: SampleId) -> bool {
    id.0 != mixer::NOT_WATCHED && ids[id.slot()].load(Ordering::Acquire) == id.0
}

/// Runtime audio stream statistics.
#[derive(Clone, Debug)]
pub struct AudioStats {
    pub device_name: String,
    /// Active output backend path (`IAudioClient3` shared, `IAudioClient` shared,
    /// exclusive, `cpal`, or fake).
    pub output_path: OutputPath,
    /// Reason a fallback backend was selected, or `None` when the preferred path opened.
    pub fallback_reason: Option<String>,
    pub sample_rate: u32,
    pub channels: u16,
    /// Engine/device callback period in frames.
    pub period_frames: u32,
    /// Engine/device callback period in milliseconds (`period_frames / sample_rate * 1000`).
    pub period_ms: f64,
    /// Endpoint buffer capacity in frames.
    pub buffer_frames: u32,
    /// Output delay in milliseconds currently used by the clock.
    pub output_delay_ms: f64,
    pub callback_count: u64,
    pub max_callback_gap_ms: f64,
    /// Output callbacks that could not fill their buffer in time. Source: see [`Self::underrun_source`].
    pub underruns: u64,
    /// Where `underruns` comes from: "backend" (WASAPI shared reported an empty queue at a wake-up) or
    /// "late callbacks" (no backend report; the mixer counts callbacks that came more than twice their own
    /// duration after the previous one).
    pub underrun_source: &'static str,
    /// Fatal stream error if the output device was lost or stopped unexpectedly.
    pub stream_error: Option<StreamError>,
    /// How many times the output was re-opened after a loss (see [`AudioEngine::reopen`]).
    pub reopen_count: u64,
    /// Hit-sound voices playing at the end of the last callback (at most 64).
    pub active_voices: u32,
    /// Looping sounds running at the end of the last callback.
    pub active_loops: u32,
    /// The shared stream bypasses the Windows audio effects (`AUDCLNT_STREAMOPTIONS_RAW`).
    pub raw_mode: bool,
    /// `IAudioClient::GetStreamLatency` of the open WASAPI stream, ms (`None` on other paths): what Windows reports
    /// for the engine, driver and DAC after the buffer (shared), or the hardware path including one buffer (exclusive).
    pub windows_stream_latency_ms: Option<f64>,
}

/// Handle to a looping sound started with [`AudioEngine::start_loop`]. Copy it
/// freely; after [`AudioEngine::stop_loop`] it goes stale and every call with it
/// does nothing.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LoopHandle {
    slot: u8,
    generation: u32,
}

/// A loaded sample as decoded (stereo, at the file's own rate), kept so it can be
/// converted again when the device rate changes.
struct SampleSource {
    samples: Vec<f32>,
    rate: u32,
    /// `Sample.PlaybackConcurrency`
    concurrency: usize,
}

impl SampleSource {
    fn for_device(&self, device_rate: u32) -> Arc<SampleBuffer> {
        let samples = resample_stereo_offline(&self.samples, self.rate, device_rate);
        let frames = samples.len() / 2;
        Arc::new(SampleBuffer { samples, frames, concurrency: self.concurrency })
    }
}

/// Everything the engine shares with the sound callback (all of it survives a re-open).
#[derive(Clone)]
struct Shared {
    clock: Arc<ClockShared>,
    stats: Arc<StatsShared>,
    error_slot: Arc<StreamErrorSlot>,
    volumes: Arc<[AtomicU32; 3]>,
    track_fx: Arc<filter::TrackFx>,
    triggers: Arc<TriggerQueue>,
    loops: Arc<LoopBank>,
    sample_ids: Arc<SampleIds>,
}

impl Shared {
    fn new(time: TimeSource, buffer_frames: u32, period_frames: u32) -> Self {
        Self {
            clock: Arc::new(ClockShared::new(time)),
            stats: Arc::new(StatsShared::new(buffer_frames, period_frames)),
            error_slot: Arc::new(StreamErrorSlot::new()),
            volumes: Arc::new([
                AtomicU32::new(1.0f32.to_bits()),
                AtomicU32::new(1.0f32.to_bits()),
                AtomicU32::new(1.0f32.to_bits()),
            ]),
            track_fx: Arc::new(filter::TrackFx::new()),
            triggers: Arc::new(TriggerQueue::new(TRIGGER_QUEUE_CAPACITY)),
            loops: Arc::new(LoopBank::new()),
            sample_ids: Arc::new(std::array::from_fn(|_| AtomicU32::new(mixer::NOT_WATCHED))),
        }
    }

    fn mixer(
        &self,
        cmd_rx: Consumer<Cmd>,
        garbage_tx: Producer<Garbage>,
        rate: u32,
        channels: usize,
        cfg: &AudioConfig,
        steady_latency: bool,
    ) -> Mixer {
        Mixer::new(
            cmd_rx,
            garbage_tx,
            Arc::clone(&self.clock),
            Arc::clone(&self.stats),
            Arc::clone(&self.volumes),
            Arc::clone(&self.track_fx),
            Arc::clone(&self.triggers),
            Arc::clone(&self.loops),
            Arc::clone(&self.sample_ids),
            rate,
            channels,
            cfg.music_offset_ms,
            cfg.speed_mode,
            steady_latency,
        )
    }
}

struct ControlState {
    cmd_tx: Producer<Cmd>,
    garbage_rx: Consumer<Garbage>,
    /// Upper bound on `Garbage` items either queued in `cmd_tx` (as pending replacements)
    /// or waiting in `garbage_rx`, bounded to `GARBAGE_QUEUE_CAPACITY` so the sound
    /// thread never drops an `Arc`.
    in_flight_garbage: usize,
    epoch: u64,
    seek_epoch: u64,
    playing: bool,
    rate: f64,
    sample_generation: u32,
    backend: OutputBackend,
    info: OpenedDeviceInfo,
    music: Option<Arc<MusicBuffer>>,
    /// What the music was loaded from, for the length estimate while it still loads.
    music_meta: Option<(ProbeInfo, Option<f64>, usize)>,
    /// The speed mode in use (it can change after the engine is opened).
    speed_mode: SpeedMode,
    /// Whether the device is (to be) opened in exclusive mode; `set_exclusive` changes it and reopens.
    exclusive: bool,
    sources: Vec<(SampleId, SampleSource)>,
    ui_sources: HashMap<PathBuf, (SampleId, SampleSource)>,
    reopen_count: u64,
    last_recover: Option<Instant>,
}

/// Increments an epoch while skipping `0` so a live control epoch never collides
/// with a freshly constructed mixer's initial `applied_epoch == 0`.
#[inline]
fn next_epoch(epoch: u64) -> u64 {
    let n = epoch.wrapping_add(1);
    if n == 0 { 1 } else { n }
}

impl ControlState {
    fn drain_garbage(&mut self) {
        while self.garbage_rx.pop().is_ok() {
            self.in_flight_garbage = self.in_flight_garbage.saturating_sub(1);
        }
    }

    fn has_room(&self, garbage_needed: usize) -> bool {
        !self.cmd_tx.is_full() && self.in_flight_garbage + garbage_needed <= GARBAGE_QUEUE_CAPACITY
    }

    fn push_cmd(&mut self, cmd: Cmd) -> Result<(), AudioError> {
        self.cmd_tx.push(cmd).map_err(|_| AudioError::CommandQueueFull)
    }
}

type Streams = (
    OutputBackend,
    OpenedDeviceInfo,
    Producer<Cmd>,
    Consumer<Garbage>,
);

/// The reason Windows gave when it would not open the exclusive device for a reason that shared mode does not share:
/// exclusive mode switched off for the device (`AUDCLNT_E_EXCLUSIVE_MODE_NOT_ALLOWED`), or another program holding it
/// (`AUDCLNT_E_DEVICE_IN_USE`). Any other error (a device switch in the middle of the open, a format Windows does not
/// accept, a lost service) is not a refusal and keeps failing the open as before.
fn exclusive_refusal(e: &AudioError) -> Option<String> {
    match e {
        AudioError::ExclusiveMode(why)
            if !why.starts_with("no supported exclusive-mode format")
                && (why.contains("AUDCLNT_E_EXCLUSIVE_MODE_NOT_ALLOWED") || why.contains("AUDCLNT_E_DEVICE_IN_USE")) =>
        {
            Some(why.clone())
        }
        _ => None,
    }
}

/// Opens the default output device with a new mixer wired to `sh`.
fn open_stream(cfg: &AudioConfig, sh: &Shared) -> Result<Streams, AudioError> {
    type ControlChannels = (Producer<Cmd>, Consumer<Garbage>);
    let control_channels: Arc<Mutex<Option<ControlChannels>>> = Arc::new(Mutex::new(None));
    let channels_for_mixer = Arc::clone(&control_channels);
    let sh_for_mixer = sh.clone();
    let cfg_for_mixer = cfg.clone();

    let (backend, info) = open_real_device(
        cfg,
        Arc::clone(&sh.error_slot),
        move |dev_rate, dev_channels| {
            let (cmd_tx, cmd_rx) = RingBuffer::new(CMD_QUEUE_CAPACITY);
            let (garbage_tx, garbage_rx) = RingBuffer::new(GARBAGE_QUEUE_CAPACITY);
            *channels_for_mixer.lock().unwrap_or_else(|e| e.into_inner()) =
                Some((cmd_tx, garbage_rx));
            sh_for_mixer.mixer(
                cmd_rx,
                garbage_tx,
                dev_rate,
                dev_channels,
                &cfg_for_mixer,
                cfg!(windows),
            )
        },
    )?;

    let (cmd_tx, garbage_rx) = control_channels
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .take()
        .expect("open_real_device always constructs a mixer on Ok");
    Ok((backend, info, cmd_tx, garbage_rx))
}

/// Main audio engine owning the output stream and exposing lock-free playback control.
///
/// Thread rules: every method takes `&self`. The sound triggers and loop controls
/// ([`play_sample_with`](Self::play_sample_with), [`start_loop`](Self::start_loop) and
/// friends) never allocate, never lock and never wait, and may be called from any
/// thread. The transport and loading methods take a short internal lock.
pub struct AudioEngine {
    cfg: AudioConfig,
    shared: Shared,
    /// The fake driver's time source, when this engine was made by [`AudioEngine::new_fake`].
    fake_time: Option<Arc<AtomicU64>>,
    /// Set by [`AudioEngine::new_silent`]: no device at all. A helper thread pulls the mixer in real time (so the
    /// clock runs and hit sounds are consumed) and throws the sound away; this flag stops it.
    silent_stop: Option<Arc<AtomicBool>>,
    /// Why exclusive mode was asked for but the engine opened in shared mode (see [`AudioEngine::new`]).
    exclusive_refused: Option<String>,
    /// Number of clearable samples (hit sounds and skin sounds).
    sample_count: AtomicU32,
    playing_flag: AtomicBool,
    control: Mutex<ControlState>,
}

const SILENT_RATE: u32 = 48_000;
const SILENT_CHANNELS: u16 = 2;
/// The silent device's period: 10 ms.
const SILENT_BUFFER: u32 = 480;
/// The most one wake of the silent thread renders: a few periods. A thread that was late by more skips the rest.
const SILENT_MAX_PULL: u64 = SILENT_BUFFER as u64 * 4;

/// What the silent device's thread does at a wake-up: `(frames to render now, new count of frames accounted for)`.
/// `due` is the number of frames wall time has made due since the start, `pulled` those accounted for so far.
/// A late thread must not catch up in a burst: the mixer puts the first frames after a seek or a start at the moment
/// they are read, so a backlog rendered after that point would run the clock ahead of real time. Up to a few periods
/// of backlog go out in one pull; more is skipped (one period is rendered), like a real device's underrun.
fn silent_pull_plan(due: u64, pulled: u64) -> (u64, u64) {
    let backlog = due.saturating_sub(pulled);
    if backlog < u64::from(SILENT_BUFFER) {
        (0, pulled)
    } else if backlog <= SILENT_MAX_PULL {
        (backlog, due)
    } else {
        (u64::from(SILENT_BUFFER), due)
    }
}

impl Drop for AudioEngine {
    fn drop(&mut self) {
        if let Some(stop) = &self.silent_stop {
            stop.store(true, Ordering::Release);
        }
    }
}

impl AudioEngine {
    /// Creates an [`AudioEngine`] connected to the system's default output device
    /// (direct WASAPI `IAudioClient3` low-latency shared mode by default on Windows,
    /// with automatic fallback to plain `IAudioClient` shared and then `cpal`).
    ///
    /// With `cfg.exclusive` the exclusive device is tried first. When Windows refuses it (exclusive mode switched
    /// off for the device, or another program holds it) the engine opens in shared mode instead and
    /// [`exclusive_refused`](Self::exclusive_refused) says why: the caller must show that, never swallow it.
    pub fn new(cfg: AudioConfig) -> Result<Self, AudioError> {
        Self::new_with(cfg, open_stream)
    }

    /// [`new`](Self::new) with the device opener injected (tests make exclusive fail without touching the device).
    fn new_with(cfg: AudioConfig, open: impl Fn(&AudioConfig, &Shared) -> Result<Streams, AudioError>) -> Result<Self, AudioError> {
        // Exact buffer/period frames are written once the device opens.
        let shared = Shared::new(TimeSource::real(), cfg.buffer_frames.unwrap_or(0), 0);
        let mut cfg = cfg;
        let orig_exclusive = cfg.exclusive;
        let mut refused = None;
        let open_default = |cfg: &mut AudioConfig, refused: &mut Option<String>| -> Result<Streams, AudioError> {
            match open(cfg, &shared) {
                Err(e) if cfg.exclusive && cfg.backend == BackendPreference::Auto && exclusive_refusal(&e).is_some() => {
                    // lazer has no exclusive switch for this; a player who has it on must still be able to play.
                    *refused = exclusive_refusal(&e);
                    cfg.exclusive = false;
                    open(cfg, &shared)
                }
                other => other,
            }
        };
        let opened = if cfg.device_id.is_some() {
            match open_default(&mut cfg, &mut refused) {
                Ok(opened) => opened,
                Err(_) => {
                    cfg.device_id = None;
                    cfg.exclusive = orig_exclusive;
                    refused = None;
                    open_default(&mut cfg, &mut refused)?
                }
            }
        } else {
            open_default(&mut cfg, &mut refused)?
        };
        let (backend, mut info, cmd_tx, garbage_rx) = opened;
        if let Some(why) = &refused {
            info.fallback_reason = Some(format!("exclusive mode refused ({why}); using shared mode"));
        }
        shared.stats.buffer_frames.store(u64::from(info.buffer_frames), Ordering::Relaxed);
        shared.stats.period_frames.store(u64::from(info.period_frames), Ordering::Relaxed);
        let mut engine = Self::from_parts(cfg, shared, None, backend, info, cmd_tx, garbage_rx);
        engine.exclusive_refused = refused;
        Ok(engine)
    }

    /// Why the exclusive device was not used although it was asked for (`None` when it was, or was not asked for).
    pub fn exclusive_refused(&self) -> Option<&str> {
        self.exclusive_refused.as_deref()
    }

    /// An engine with no output device, like lazer's "No sound" device: the clock runs in real time, music and
    /// hit sounds are mixed and thrown away, nothing is heard. For a PC with no sound output (none plugged in,
    /// all disabled, a remote session).
    ///
    /// Fails (with [`AudioError::Device`]) when its helper thread cannot be started: without it nothing would read
    /// the command queue.
    pub fn new_silent(cfg: AudioConfig) -> Result<Self, AudioError> {
        Self::new_silent_with(cfg, Arc::new(AtomicBool::new(false)), |name, job| {
            std::thread::Builder::new().name(name).spawn(job).map(|_| ())
        })
    }

    /// [`new_silent`](Self::new_silent) with the thread start injected, and a `hold` flag that stalls the helper
    /// thread while set (tests: a late thread).
    fn new_silent_with(
        cfg: AudioConfig,
        hold: Arc<AtomicBool>,
        spawn: impl FnOnce(String, Box<dyn FnOnce() + Send>) -> std::io::Result<()>,
    ) -> Result<Self, AudioError> {
        let shared = Shared::new(TimeSource::real(), SILENT_BUFFER, SILENT_BUFFER);
        let device_cfg = FakeDeviceConfig { sample_rate: SILENT_RATE, channels: SILENT_CHANNELS, buffer_frames: SILENT_BUFFER, output_delay: Duration::ZERO };
        let (mut device, mut info, cmd_tx, garbage_rx) = Self::fake_stream(&cfg, &shared, &Arc::new(AtomicU64::new(0)), &device_cfg);
        info.device_name = "No sound".to_string();
        info.fallback_reason = Some("no audio output device; the sound is switched off".to_string());
        let stop = Arc::new(AtomicBool::new(false));
        let thread_stop = Arc::clone(&stop);
        let started = Instant::now();
        spawn(
            "audio-silent".to_string(),
            Box::new(move || {
                let mut buf = vec![0.0f32; SILENT_MAX_PULL as usize * usize::from(SILENT_CHANNELS)];
                let mut pulled: u64 = 0;
                while !thread_stop.load(Ordering::Acquire) {
                    if !hold.load(Ordering::Acquire) {
                        let due = (started.elapsed().as_nanos() * u128::from(SILENT_RATE) / 1_000_000_000) as u64;
                        let (frames, now_pulled) = silent_pull_plan(due, pulled);
                        pulled = now_pulled;
                        if frames > 0 {
                            device.pull_into(&mut buf[..frames as usize * usize::from(SILENT_CHANNELS)]);
                        }
                    }
                    std::thread::sleep(Duration::from_millis(2));
                }
            }),
        )
        .map_err(|e| AudioError::Device(format!("cannot start the silent audio thread: {e}")))?;
        let mut engine = Self::from_parts(cfg, shared, None, OutputBackend::Fake, info, cmd_tx, garbage_rx);
        engine.silent_stop = Some(stop);
        Ok(engine)
    }

    /// Whether this engine has no real device (made by [`new_silent`](Self::new_silent)).
    pub fn is_silent(&self) -> bool {
        self.silent_stop.is_some()
    }

    /// Creates a device-free [`AudioEngine`] paired with a [`FakeAudioDevice`]
    /// for deterministic testing and benchmarking with no sound card.
    pub fn new_fake(cfg: AudioConfig, device_cfg: FakeDeviceConfig) -> (Self, FakeAudioDevice) {
        let (time, time_ns) = TimeSource::fake();
        let shared = Shared::new(time, device_cfg.buffer_frames, device_cfg.buffer_frames);
        let (device, info, cmd_tx, garbage_rx) =
            Self::fake_stream(&cfg, &shared, &time_ns, &device_cfg);
        let engine = Self::from_parts(
            cfg,
            shared,
            Some(time_ns),
            OutputBackend::Fake,
            info,
            cmd_tx,
            garbage_rx,
        );
        (engine, device)
    }

    fn fake_stream(
        cfg: &AudioConfig,
        sh: &Shared,
        time_ns: &Arc<AtomicU64>,
        device_cfg: &FakeDeviceConfig,
    ) -> (FakeAudioDevice, OpenedDeviceInfo, Producer<Cmd>, Consumer<Garbage>) {
        let (cmd_tx, cmd_rx) = RingBuffer::new(CMD_QUEUE_CAPACITY);
        let (garbage_tx, garbage_rx) = RingBuffer::new(GARBAGE_QUEUE_CAPACITY);
        let mixer = sh.mixer(
            cmd_rx,
            garbage_tx,
            device_cfg.sample_rate,
            usize::from(device_cfg.channels),
            cfg,
            false,
        );
        let device = FakeAudioDevice::new(
            mixer,
            Arc::clone(time_ns),
            device_cfg,
            Arc::clone(&sh.error_slot),
        );
        let info = OpenedDeviceInfo {
            device_name: "FakeAudioDevice".to_string(),
            output_path: OutputPath::Fake,
            fallback_reason: None,
            sample_rate: device_cfg.sample_rate,
            channels: device_cfg.channels,
            period_frames: device_cfg.buffer_frames,
            buffer_frames: device_cfg.buffer_frames,
            raw_mode: false,
        };
        (device, info, cmd_tx, garbage_rx)
    }

    fn from_parts(
        cfg: AudioConfig,
        shared: Shared,
        fake_time: Option<Arc<AtomicU64>>,
        backend: OutputBackend,
        info: OpenedDeviceInfo,
        cmd_tx: Producer<Cmd>,
        garbage_rx: Consumer<Garbage>,
    ) -> Self {
        let speed_mode = cfg.speed_mode;
        let exclusive = cfg.exclusive;
        Self {
            cfg,
            shared,
            fake_time,
            silent_stop: None,
            exclusive_refused: None,
            sample_count: AtomicU32::new(0),
            playing_flag: AtomicBool::new(false),
            control: Mutex::new(ControlState {
                cmd_tx,
                garbage_rx,
                in_flight_garbage: 0,
                epoch: 0,
                seek_epoch: 0,
                playing: false,
                rate: 1.0,
                sample_generation: 0,
                backend,
                info,
                music: None,
                music_meta: None,
                speed_mode,
                exclusive,
                sources: Vec::new(),
                ui_sources: HashMap::new(),
                reopen_count: 0,
                last_recover: None,
            }),
        }
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, ControlState> {
        self.control.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Decodes an MP3, OGG Vorbis, or WAV track fully into memory and installs it
    /// as the active music buffer (paused at `0.0` ms).
    pub fn load_music(&self, bytes: Vec<u8>) -> Result<MusicInfo, AudioError> {
        let bytes_len = bytes.len();
        let plan = Plan { gapless: self.cfg.gapless, start_ms: None, max_ms: None, shift: CHUNK_SHIFT, window: None };
        let loaded = load_whole(&Bytes::new(bytes), plan, &|| false)?;
        self.install_loaded(loaded, None, bytes_len)
    }

    /// Like [`load_music`](Self::load_music), but returns as soon as the music from `start_ms` on has been
    /// decoded for [`STREAM_HEAD_MS`]; the rest of the track is decoded on a worker thread and appears in the
    /// player behind it, in the same coordinates (frame 0 of the track is 0 ms) and with exactly the same samples
    /// as a full decode makes. The track can be played, paused and sought at once: a part the worker has not
    /// reached yet is silent (the worker decodes far faster than real time, a long song in about a quarter of a
    /// second). While it works, `MusicInfo::duration_ms` is an estimate; [`music_progress`](Self::music_progress)
    /// tells when it is exact. The worker ends by itself when the music is replaced.
    ///
    /// Only a window of the decoded music is kept in memory: 10 s behind the playhead and 20 s ahead of it, the place
    /// the load started at and the last few jumps. The compressed file stays in memory; a seek out of the window
    /// decodes from there (a few ms: [`seek`](Self::seek) waits for it), and the samples are the same as a full
    /// decode's. Like osu!lazer's `TrackBass`, which streams from the file and holds no decoded music.
    pub fn load_music_streaming(&self, bytes: Vec<u8>, start_ms: f64) -> Result<MusicInfo, AudioError> {
        let music = self.decode_music_streaming(bytes, start_ms)?;
        self.install_music(music)
    }

    /// Like [`load_music_streaming`](Self::load_music_streaming) but decodes without installing: the engine's
    /// current music (the menu preview under the player loader) keeps playing untouched, and the caller
    /// installs the result later with [`install_music`](Self::install_music). The head from `start_ms` is
    /// decoded before this returns ([`STREAM_HEAD_MS`]); the rest fills in behind it, exactly as a streamed
    /// load's does, whether or not it is installed yet (the decode worker ends when the result is dropped).
    // lazer: PlayerLoader.prepareNewPlayer loads the Player (its track decoded) while the preview track keeps
    // playing under the loader's filters; the player's track takes over when the loader suspends.
    pub fn decode_music_streaming(&self, bytes: Vec<u8>, start_ms: f64) -> Result<DecodedMusic, AudioError> {
        let bytes_len = bytes.len();
        let plan = Plan { gapless: self.cfg.gapless, start_ms: Some(start_ms.max(0.0)), max_ms: None, shift: WINDOW_SHIFT, window: Some(WindowCfg::PLAY) };
        let loaded = load_streaming(&Bytes::new(bytes), plan, false, STREAM_HEAD_MS, &|| false)?;
        Ok(DecodedMusic { buffer: loaded.buffer, info: loaded.info, max_ms: None, bytes_len })
    }

    /// For a song preview: decodes the track from `start_ms` on a worker thread and returns once `head_ms` of
    /// it (from the preview point) is ready, which takes a few milliseconds; the worker carries on for `max_ms` in
    /// all (or the end of the track). Install the result with [`install_music`](Self::install_music): it can be
    /// played at once, 0 ms of it is [`DecodedMusic::starts_at_ms`] of the track. Needs no engine, so any thread can
    /// call it. `cancel` is asked between packets and ends the decode with an error; the worker stops by itself
    /// when the result is dropped or replaced.
    pub fn decode_music_preview(
        bytes: Vec<u8>,
        gapless: bool,
        start_ms: f64,
        head_ms: f64,
        max_ms: f64,
        cancel: &dyn Fn() -> bool,
    ) -> Result<DecodedMusic, AudioError> {
        let bytes_len = bytes.len();
        let plan = Plan { gapless, start_ms: Some(start_ms.max(0.0)), max_ms: Some(max_ms), shift: PREVIEW_CHUNK_SHIFT, window: Some(WindowCfg::PLAY) };
        let loaded = load_streaming(&Bytes::new(bytes), plan, true, head_ms, cancel)?;
        Ok(DecodedMusic { buffer: loaded.buffer, info: loaded.info, max_ms: Some(max_ms), bytes_len })
    }

    /// How far the background decode of the current music is (`None` with no music loaded).
    pub fn music_progress(&self) -> Option<MusicProgress> {
        let ctrl = self.lock();
        let m = ctrl.music.as_ref()?;
        let (info, max_ms, bytes_len) = ctrl.music_meta?;
        let (frames, duration_ms) = music_length(m, &info, max_ms, bytes_len);
        Some(MusicProgress { complete: m.is_complete(), frames, duration_ms, error: m.state.error() })
    }

    /// Decodes a stretch of a track without an engine, on any thread: from `start_ms` (the container is seeked
    /// first, so the part before it is not decoded) for at most `max_ms`. `cancel` is asked between packets; when it
    /// says true the decode stops with an error. Install the result with [`AudioEngine::install_music`].
    pub fn decode_music_segment(
        bytes: Vec<u8>,
        gapless: bool,
        start_ms: f64,
        max_ms: f64,
        cancel: &dyn Fn() -> bool,
    ) -> Result<DecodedMusic, AudioError> {
        let bytes_len = bytes.len();
        let plan = Plan { gapless, start_ms: Some(start_ms), max_ms: Some(max_ms), shift: CHUNK_SHIFT, window: None };
        let loaded = load_whole(&Bytes::new(bytes), plan, cancel)?;
        Ok(DecodedMusic { buffer: loaded.buffer, info: loaded.info, max_ms: Some(max_ms), bytes_len })
    }

    /// A virtual track: the silent clock of a beatmap with no usable audio file.
    // lazer: WorkingBeatmapCache.cs BeatmapManagerWorkingBeatmap.GetBeatmapTrack returns null for the
    // `virtual` filename, an empty name and a file that is not there; WorkingBeatmap.LoadTrack
    // (WorkingBeatmap.cs) then falls back to GetVirtualTrack(1000), a silent track of
    // BeatmapInfo.Length + 1000 ms. Nothing is decoded and no samples are held: the stretch from
    // `start_ms`, bounded by `max_ms` when given, reads as silence while the clock runs over it.
    // With `start_ms` 0 it is the whole track, so an absolute seek lands as usual.
    pub fn decode_virtual_music(length_ms: f64, start_ms: f64, max_ms: Option<f64>) -> DecodedMusic {
        let loaded = load_virtual(length_ms, start_ms, max_ms, CHUNK_SHIFT);
        DecodedMusic { buffer: loaded.buffer, info: loaded.info, max_ms, bytes_len: 0 }
    }

    /// Installs a decoded segment as the active music buffer (paused at `0.0` ms, which is the segment's first
    /// frame: [`DecodedMusic::starts_at_ms`] says where in the track that is).
    pub fn install_music(&self, music: DecodedMusic) -> Result<MusicInfo, AudioError> {
        self.install_buffer(music.buffer, music.info, music.max_ms, music.bytes_len)
    }

    fn install_loaded(&self, loaded: Loaded, max_ms: Option<f64>, bytes_len: usize) -> Result<MusicInfo, AudioError> {
        self.install_buffer(loaded.buffer, loaded.info, max_ms, bytes_len)
    }

    fn install_buffer(&self, music: Arc<MusicBuffer>, probe: ProbeInfo, max_ms: Option<f64>, bytes_len: usize) -> Result<MusicInfo, AudioError> {
        let (frames, duration_ms) = music_length(&music, &probe, max_ms, bytes_len);
        let info = MusicInfo {
            sample_rate: music.sample_rate(),
            channels: probe.channels.max(1),
            frames,
            duration_ms,
            encoder_delay_frames: probe.delay,
            complete: music.is_complete(),
        };

        let mut ctrl = self.lock();
        ctrl.drain_garbage();
        let garbage_needed = usize::from(ctrl.music.is_some());
        if !ctrl.has_room(garbage_needed) {
            self.shared
                .stats
                .dropped_commands
                .fetch_add(1, Ordering::Relaxed);
            return Err(AudioError::CommandQueueFull);
        }

        let now_ns = self.shared.clock.time.now_ns();
        let epoch = next_epoch(ctrl.epoch);
        let seek_epoch = ctrl.seek_epoch.wrapping_add(1);
        self.shared.stats.first_music_ns.store(u64::MAX, Ordering::Release);
        ctrl.push_cmd(Cmd::SetMusic {
            music: Arc::clone(&music),
            epoch,
            seek_epoch,
            at_time_ns: now_ns,
        })?;

        ctrl.in_flight_garbage += garbage_needed;
        ctrl.music = Some(music);
        ctrl.music_meta = Some((probe, max_ms, bytes_len));
        ctrl.epoch = epoch;
        ctrl.seek_epoch = seek_epoch;
        ctrl.playing = false;
        self.playing_flag.store(false, Ordering::Release);

        self.shared.clock.reset_floor_for_seek(seek_epoch);
        self.shared
            .clock
            .ctrl_slot
            .write(ClockSnapshot::paused_at(0.0, now_ns, epoch, seek_epoch));

        Ok(info)
    }

    /// Lets go of the music: the decoded track is freed (once the audio thread has handed its copy back, at the next call
    /// of this engine) and the engine is paused at 0 with no music, as before the first
    /// [`install_music`](Self::install_music). The menu does this when a play starts, so that the menu's whole track and
    /// the play's are never in memory together.
    pub fn unload_music(&self) -> Result<(), AudioError> {
        let mut ctrl = self.lock();
        ctrl.drain_garbage();
        let Some(old) = ctrl.music.take() else { return Ok(()) };
        if !ctrl.has_room(1) {
            self.shared.stats.dropped_commands.fetch_add(1, Ordering::Relaxed);
            ctrl.music = Some(old);
            return Err(AudioError::CommandQueueFull);
        }
        let now_ns = self.shared.clock.time.now_ns();
        let epoch = next_epoch(ctrl.epoch);
        let seek_epoch = ctrl.seek_epoch.wrapping_add(1);
        let rate = ctrl.rate;
        if let Err(e) = ctrl.push_cmd(Cmd::Restore { music: None, epoch, seek_epoch, at_time_ns: now_ns, map_ms: 0.0, rate, playing: false }) {
            ctrl.music = Some(old);
            return Err(e);
        }
        // the audio thread's copy comes back as garbage; ours goes now
        ctrl.in_flight_garbage += 1;
        drop(old);
        ctrl.music_meta = None;
        ctrl.epoch = epoch;
        ctrl.seek_epoch = seek_epoch;
        ctrl.playing = false;
        self.playing_flag.store(false, Ordering::Release);
        self.shared.clock.reset_floor_for_seek(seek_epoch);
        self.shared.clock.ctrl_slot.write(ClockSnapshot::paused_at(0.0, now_ns, epoch, seek_epoch));
        Ok(())
    }

    /// Starts or resumes playback from the current clock position.
    ///
    /// Returns [`AudioError::CommandQueueFull`] without modifying playback state if
    /// the audio command queue is full.
    pub fn try_play(&self) -> Result<(), AudioError> {
        let mut ctrl = self.lock();
        ctrl.drain_garbage();
        if ctrl.playing {
            return Ok(());
        }
        if !ctrl.has_room(0) {
            self.shared
                .stats
                .dropped_commands
                .fetch_add(1, Ordering::Relaxed);
            return Err(AudioError::CommandQueueFull);
        }

        let (pos_ms, now_ns) = self.shared.clock.now_ms_and_time_ns();
        let epoch = next_epoch(ctrl.epoch);
        let seek_epoch = ctrl.seek_epoch;
        let rate = ctrl.rate;

        ctrl.push_cmd(Cmd::Play {
            epoch,
            at_time_ns: now_ns,
            map_ms: pos_ms,
        })?;

        ctrl.epoch = epoch;
        ctrl.playing = true;
        self.playing_flag.store(true, Ordering::Release);
        self.shared.clock.ctrl_slot.write(ClockSnapshot {
            epoch,
            seek_epoch,
            anchor_map_ms: pos_ms,
            anchor_time_ns: now_ns,
            effective_rate: rate,
            playing: true,
        });
        Ok(())
    }

    /// Starts or resumes playback from the current clock position.
    ///
    /// If the command queue is full, state is left unchanged and
    /// [`dropped_commands`](Self::dropped_commands) is incremented.
    pub fn play(&self) {
        let _ = self.try_play();
    }

    /// Pauses playback and holds the clock at the current position.
    ///
    /// Returns [`AudioError::CommandQueueFull`] without modifying playback state if
    /// the audio command queue is full.
    pub fn try_pause(&self) -> Result<(), AudioError> {
        let mut ctrl = self.lock();
        ctrl.drain_garbage();
        if !ctrl.playing {
            return Ok(());
        }
        if !ctrl.has_room(0) {
            self.shared
                .stats
                .dropped_commands
                .fetch_add(1, Ordering::Relaxed);
            return Err(AudioError::CommandQueueFull);
        }

        let (pos_ms, now_ns) = self.shared.clock.now_ms_and_time_ns();
        let epoch = next_epoch(ctrl.epoch);
        let seek_epoch = ctrl.seek_epoch;

        ctrl.push_cmd(Cmd::Pause {
            epoch,
            map_ms: pos_ms,
        })?;

        ctrl.epoch = epoch;
        ctrl.playing = false;
        self.playing_flag.store(false, Ordering::Release);
        self.shared.clock.ctrl_slot.write(ClockSnapshot::paused_at(
            pos_ms,
            now_ns,
            epoch,
            seek_epoch,
        ));
        Ok(())
    }

    /// Pauses playback and holds the clock at the current position.
    ///
    /// If the command queue is full, state is left unchanged and
    /// [`dropped_commands`](Self::dropped_commands) is incremented.
    pub fn pause(&self) {
        let _ = self.try_pause();
    }

    /// Returns `true` if music playback is currently running.
    pub fn is_playing(&self) -> bool {
        self.playing_flag.load(Ordering::Acquire)
    }

    /// Seeks to `map_ms` milliseconds. Negative values produce a silent lead-in
    /// until `0.0` ms.
    ///
    /// Returns [`AudioError::CommandQueueFull`] without modifying playback state if
    /// the audio command queue is full.
    pub fn try_seek(&self, map_ms: f64) -> Result<(), AudioError> {
        assert!(map_ms.is_finite(), "seek position must be finite");
        // A windowed music buffer decodes the target first (and waits a moment for it), so the seek plays real audio.
        let music = self.lock().music.clone();
        if let Some(m) = music {
            m.prepare_seek(map_ms - self.cfg.music_offset_ms);
        }
        let mut ctrl = self.lock();
        ctrl.drain_garbage();
        if !ctrl.has_room(0) {
            self.shared
                .stats
                .dropped_commands
                .fetch_add(1, Ordering::Relaxed);
            return Err(AudioError::CommandQueueFull);
        }

        let now_ns = self.shared.clock.time.now_ns();
        let epoch = next_epoch(ctrl.epoch);
        let seek_epoch = ctrl.seek_epoch.wrapping_add(1);
        let playing = ctrl.playing;
        let rate = ctrl.rate;

        ctrl.push_cmd(Cmd::Seek {
            epoch,
            seek_epoch,
            at_time_ns: now_ns,
            map_ms,
        })?;

        ctrl.epoch = epoch;
        ctrl.seek_epoch = seek_epoch;
        self.shared.clock.reset_floor_for_seek(seek_epoch);
        self.shared.clock.ctrl_slot.write(ClockSnapshot {
            epoch,
            seek_epoch,
            anchor_map_ms: map_ms,
            anchor_time_ns: now_ns,
            effective_rate: if playing { rate } else { 0.0 },
            playing,
        });
        Ok(())
    }

    /// Seeks to `map_ms` milliseconds. Negative values produce a silent lead-in
    /// until `0.0` ms.
    ///
    /// If the command queue is full, state is left unchanged and
    /// [`dropped_commands`](Self::dropped_commands) is incremented.
    pub fn seek(&self, map_ms: f64) {
        let _ = self.try_seek(map_ms);
    }

    /// Sets playback speed (`0.25..=3.0`, clamped to range).
    ///
    /// Returns [`AudioError::CommandQueueFull`] without modifying playback state if
    /// the audio command queue is full.
    pub fn try_set_rate(&self, rate: f64) -> Result<(), AudioError> {
        assert!(rate.is_finite(), "playback rate must be finite");
        let rate = rate.clamp(MIN_RATE, MAX_RATE);

        let mut ctrl = self.lock();
        ctrl.drain_garbage();
        if !ctrl.has_room(0) {
            self.shared
                .stats
                .dropped_commands
                .fetch_add(1, Ordering::Relaxed);
            return Err(AudioError::CommandQueueFull);
        }

        let (pos_ms, now_ns) = self.shared.clock.now_ms_and_time_ns();
        let epoch = next_epoch(ctrl.epoch);
        let seek_epoch = ctrl.seek_epoch;
        let playing = ctrl.playing;

        ctrl.push_cmd(Cmd::SetRate {
            epoch,
            at_time_ns: now_ns,
            map_ms: pos_ms,
            rate,
        })?;

        ctrl.epoch = epoch;
        ctrl.rate = rate;
        self.shared.clock.ctrl_slot.write(ClockSnapshot {
            epoch,
            seek_epoch,
            anchor_map_ms: pos_ms,
            anchor_time_ns: now_ns,
            effective_rate: if playing { rate } else { 0.0 },
            playing,
        });
        Ok(())
    }

    /// Starts lazer's fail animation on the music: the track's frequency runs down to zero over 2.5 s, a low-pass filter
    /// closes while a high-pass filter sits at 300 Hz, and the music is half as loud (see [`fail`]). The clock follows the
    /// slowing music and stops where it stops. Hit sounds are not touched. Does nothing unless music is playing; pausing,
    /// seeking, a new rate or a new track ends the animation.
    ///
    /// If the command queue is full, [`dropped_commands`](Self::dropped_commands) is incremented.
    pub fn start_fail_effect(&self) {
        let mut ctrl = self.lock();
        ctrl.drain_garbage();
        if ctrl.push_cmd(Cmd::FailStart).is_err() {
            self.shared.stats.dropped_commands.fetch_add(1, Ordering::Relaxed);
        }
    }

    /// `FailAnimationContainer.Stop`: removes the filters and the frequency adjustment; the music carries on at its normal
    /// speed from where the animation left it.
    pub fn stop_fail_effect(&self) {
        let mut ctrl = self.lock();
        ctrl.drain_garbage();
        if ctrl.push_cmd(Cmd::FailStop).is_err() {
            self.shared.stats.dropped_commands.fetch_add(1, Ordering::Relaxed);
        }
    }

    /// Sets playback speed (`0.25..=3.0`, clamped to range).
    ///
    /// If the command queue is full, state is left unchanged and
    /// [`dropped_commands`](Self::dropped_commands) is incremented.
    pub fn set_rate(&self, rate: f64) {
        let _ = self.try_set_rate(rate);
    }

    /// Switches between keeping the pitch and changing it with the speed, without opening the device again. The
    /// music carries on from the clock position (the stream restarts there, so there can be a click at the
    /// switch); the clock does not jump. The new processor is built here, on the calling thread; the sound thread
    /// only swaps it in and hands the old one back, so it never allocates or frees.
    ///
    /// Returns [`AudioError::CommandQueueFull`] without changing anything if the command or garbage ring is full.
    pub fn set_speed_mode(&self, mode: SpeedMode) -> Result<(), AudioError> {
        let mut ctrl = self.lock();
        ctrl.drain_garbage();
        if ctrl.speed_mode == mode {
            return Ok(());
        }
        if !ctrl.has_room(1) {
            self.shared.stats.dropped_commands.fetch_add(1, Ordering::Relaxed);
            return Err(AudioError::CommandQueueFull);
        }
        let processor = make_speed_processor(mode, ctrl.info.sample_rate.max(1));
        let (pos_ms, now_ns) = self.shared.clock.now_ms_and_time_ns();
        let epoch = next_epoch(ctrl.epoch);
        let seek_epoch = ctrl.seek_epoch;
        let playing = ctrl.playing;
        let rate = ctrl.rate;
        ctrl.push_cmd(Cmd::SetSpeedProcessor { epoch, at_time_ns: now_ns, map_ms: pos_ms, processor })?;
        ctrl.in_flight_garbage += 1;
        ctrl.epoch = epoch;
        ctrl.speed_mode = mode;
        self.shared.clock.ctrl_slot.write(ClockSnapshot {
            epoch,
            seek_epoch,
            anchor_map_ms: pos_ms,
            anchor_time_ns: now_ns,
            effective_rate: if playing { rate } else { 0.0 },
            playing,
        });
        Ok(())
    }

    /// The speed mode in use.
    pub fn speed_mode(&self) -> SpeedMode {
        self.lock().speed_mode
    }

    /// Switches the output between exclusive and shared mode by reopening the device (see [`reopen`](Self::reopen):
    /// music, position, clock and samples carry over). Returns `Ok(true)` when the device was reopened and
    /// `Ok(false)` when it already was in that mode. When exclusive mode cannot be opened, the engine goes back to
    /// shared mode (so sound keeps working) and the error is returned. A fake engine only records the mode.
    pub fn set_exclusive(&self, on: bool) -> Result<bool, AudioError> {
        {
            let mut ctrl = self.lock();
            if ctrl.exclusive == on {
                return Ok(false);
            }
            ctrl.exclusive = on;
            if self.fake_time.is_some() || self.silent_stop.is_some() {
                return Ok(false);
            }
        }
        match self.reopen() {
            Ok(()) => Ok(true),
            Err(e) => {
                if on {
                    self.lock().exclusive = false;
                    // Back to shared so sound keeps working; its own failure leaves the error slot set for `recover`.
                    let _ = self.reopen();
                }
                Err(e)
            }
        }
    }

    /// Whether the device is (asked to be) in exclusive mode.
    pub fn exclusive(&self) -> bool {
        self.lock().exclusive
    }

    /// Number of hit-sound samples loaded (the next [`load_sample`](Self::load_sample) gets this index).
    pub fn sample_count(&self) -> usize {
        self.sample_count.load(Ordering::Acquire) as usize
    }

    /// Unloads the samples loaded from number `from` on (in loading order; `sample_count()` before a map's samples
    /// were loaded is the `from` that removes exactly those), and keeps the ones before: load the skin's sounds
    /// first, then a map's, and clear the map's when it ends. UI samples are kept. Cleared IDs expire
    /// permanently and any voices or loops using them are cut. The sound thread returns their buffers
    /// to the control thread for disposal.
    ///
    /// Returns [`AudioError::CommandQueueFull`] without changing anything if the command or garbage ring is full.
    pub fn clear_samples_from(&self, from: usize) -> Result<(), AudioError> {
        let mut ctrl = self.lock();
        ctrl.drain_garbage();
        let count = ctrl.sources.len();
        if from >= count {
            return Ok(());
        }
        if !ctrl.has_room(1) {
            self.shared.stats.dropped_commands.fetch_add(1, Ordering::Relaxed);
            return Err(AudioError::CommandQueueFull);
        }
        let bin = Vec::with_capacity(count - from);
        ctrl.push_cmd(Cmd::ClearSamplesFrom { from, bin })?;
        ctrl.in_flight_garbage += 1;
        for id in &self.shared.sample_ids[from..count] {
            id.store(mixer::NOT_WATCHED, Ordering::Release);
        }
        ctrl.sources.truncate(from);
        self.sample_count.store(from as u32, Ordering::Release);
        Ok(())
    }

    /// Number of control commands rejected because the command or garbage ring was full.
    pub fn dropped_commands(&self) -> u64 {
        self.shared.stats.dropped_commands.load(Ordering::Relaxed)
    }

    /// Returns a cheap, lock-free [`Clock`] handle (`Send + Sync + Clone`).
    pub fn clock(&self) -> Clock {
        Clock::new(Arc::clone(&self.shared.clock))
    }

    /// Decodes a short sound (hit sound, skin sound) into memory and converts it to
    /// the device rate (pitch and length are kept). WAV (8/16/24/32-bit PCM and float,
    /// mono or stereo), GSM 6.10 and Microsoft ADPCM WAV (bit-exact with BASS), MP3 and OGG Vorbis load. An empty file and a WAV that has a
    /// header and no audio load as a silent sample: playing it does nothing. Any other
    /// file that does not decode is an error.
    ///
    /// The sample sounds up to [`SAMPLE_CONCURRENCY`] times at once, as lazer sets it for every sample store it has.
    pub fn load_sample(&self, bytes: Vec<u8>) -> Result<SampleId, AudioError> {
        self.load_sample_with_concurrency(bytes, SAMPLE_CONCURRENCY)
    }

    /// Like [`load_sample`](Self::load_sample) with the number of copies of the sample that sound at once
    /// (`Sample.PlaybackConcurrency`; [`DEFAULT_CONCURRENCY`] is the framework's own default, [`SAMPLE_CONCURRENCY`] lazer's). A play
    /// beyond it silences the copy that has played longest (BASS's `SampleOverrideLongestPlaying`). Clamped to `1..=MAX_VOICES`.
    pub fn load_sample_with_concurrency(&self, bytes: Vec<u8>, concurrency: usize) -> Result<SampleId, AudioError> {
        let source = self.decode_sample(bytes, concurrency)?;
        let mut ctrl = self.lock();
        let slot = ctrl.sources.len();
        if slot == MAX_SAMPLES {
            return Err(AudioError::SampleBankFull);
        }
        let id = self.register_sample(&mut ctrl, slot, &source)?;
        ctrl.sources.push((id, source));
        self.sample_count.store(ctrl.sources.len() as u32, Ordering::Release);
        Ok(id)
    }

    /// Loads an immutable UI resource once per path and keeps it across gameplay sample clears
    /// and audio device changes.
    pub fn load_ui_sample(&self, path: &Path) -> Result<SampleId, AudioError> {
        if let Some((id, _)) = self.lock().ui_sources.get(path) {
            return Ok(*id);
        }
        let bytes = std::fs::read(path)?;
        self.load_ui_sample_bytes(path, bytes)
    }

    /// Loads an immutable UI sample from encoded bytes, cached by `key`.
    pub fn load_ui_sample_bytes(&self, key: &Path, bytes: Vec<u8>) -> Result<SampleId, AudioError> {
        if let Some((id, _)) = self.lock().ui_sources.get(key) {
            return Ok(*id);
        }
        let source = self.decode_sample(bytes, SAMPLE_CONCURRENCY)?;
        let mut ctrl = self.lock();
        if let Some((id, _)) = ctrl.ui_sources.get(key) {
            return Ok(*id);
        }
        let slot = MAX_SAMPLES + ctrl.ui_sources.len();
        let id = self.register_sample(&mut ctrl, slot, &source)?;
        ctrl.ui_sources.insert(key.to_owned(), (id, source));
        Ok(id)
    }

    fn decode_sample(&self, bytes: Vec<u8>, concurrency: usize) -> Result<SampleSource, AudioError> {
        let decoded = decode_sample_bytes(bytes, self.cfg.gapless)?;
        Ok(SampleSource {
            samples: decoded.samples,
            rate: decoded.sample_rate,
            concurrency: concurrency.clamp(1, MAX_VOICES),
        })
    }

    fn register_sample(&self, ctrl: &mut ControlState, slot: usize, source: &SampleSource) -> Result<SampleId, AudioError> {
        ctrl.drain_garbage();
        if slot >= SAMPLE_SLOTS {
            return Err(AudioError::SampleBankFull);
        }
        if !ctrl.has_room(0) {
            self.shared
                .stats
                .dropped_commands
                .fetch_add(1, Ordering::Relaxed);
            return Err(AudioError::CommandQueueFull);
        }
        let raw = ctrl.sample_generation.checked_mul(SAMPLE_SLOTS as u32)
            .and_then(|base| base.checked_add(slot as u32))
            .filter(|&raw| raw != mixer::NOT_WATCHED)
            .ok_or(AudioError::SampleIdsExhausted)?;
        let id = SampleId(raw);
        let sample = source.for_device(ctrl.info.sample_rate);
        ctrl.push_cmd(Cmd::RegisterSample { id, sample })?;
        ctrl.sample_generation += 1;
        self.shared.sample_ids[slot].store(raw, Ordering::Release);
        Ok(id)
    }

    /// The length in ms of a short sound as [`load_sample`](Self::load_sample) decodes it (lazer: `DrawableSample.Length`,
    /// `Bass.ChannelBytes2Seconds(SampleId, Bass.ChannelGetLength(SampleId))`). No engine is needed.
    pub fn sample_duration_ms(bytes: Vec<u8>) -> Result<f64, AudioError> {
        let d = decode_sample_bytes(bytes, AudioConfig::default().gapless)?;
        Ok(d.samples.len() as f64 / 2.0 * 1000.0 / f64::from(d.sample_rate.max(1)))
    }

    /// Triggers a previously loaded hit-sound sample at `volume` (`0.0..=1.0+`), centred.
    /// Same as [`play_sample_with`](Self::play_sample_with) with balance 0.
    pub fn play_sample(&self, id: SampleId, volume: f32) {
        self.play_sample_with(id, volume, 0.0);
    }

    /// Plays a sample once with its own `volume` (`0.0..=1.0`, higher is allowed and
    /// can clip) and left-right `balance` (`-1.0` left, `0.0` centre, `1.0` right; the
    /// far channel is turned down linearly, the near one stays at full level).
    ///
    /// Never allocates, locks or waits; callable from any thread. Returns `false` if
    /// the trigger was dropped because the queue (512 triggers per callback) was full.
    ///
    /// Voices: at most [`MAX_VOICES`] sound at once. When all are busy, the new sound
    /// replaces the oldest voice of the *same* sample; if that sample has no voice
    /// running, the oldest voice of any sample is replaced.
    ///
    /// Latency: the sound starts with the first frame of the next callback (triggers
    /// are taken at the top of a callback), so it waits for at most one device period
    /// (plus the time the current callback needs to finish) before it is mixed, and
    /// then the device's output delay before it is heard.
    pub fn play_sample_with(&self, id: SampleId, volume: f32, balance: f32) -> bool {
        self.play_sample_timed(id, volume, balance, HitStamps::default())
    }

    /// Like [`play_sample_with`](Self::play_sample_with), for a hit sound a key press caused: `stamps` are the QPC
    /// readings of the press (see [`HitStamps`]), so the audio latency breakdown ([`hit_latency`](Self::hit_latency))
    /// can cover it. Costs one QPC read more; allocates nothing.
    pub fn play_sample_timed(&self, id: SampleId, volume: f32, balance: f32, stamps: HitStamps) -> bool {
        self.play_sample_full(id, volume, balance, 1.0, stamps)
    }

    /// Plays a sample once at a playback frequency `ratio` (1.0 is the file's own pitch; clamped to [`LOOP_MIN_RATIO`]..=
    /// [`LOOP_MAX_RATIO`], anything not finite plays at 1.0). The voice is resampled, so pitch and speed change together and a
    /// ratio of 2.0 sounds an octave up and ends in half the time: what lazer's `SampleChannel.Frequency` does to a UI sound
    /// (the hover and select pitch variations of song select, the menu buttons). Otherwise the same as
    /// [`play_sample_with`](Self::play_sample_with): never allocates, locks or waits, callable from any thread.
    pub fn play_sample_pitched(&self, id: SampleId, volume: f32, balance: f32, ratio: f32) -> bool {
        self.play_sample_full(id, volume, balance, ratio, HitStamps::default())
    }

    fn play_sample_full(&self, id: SampleId, volume: f32, balance: f32, ratio: f32, stamps: HitStamps) -> bool {
        if !sample_is_loaded(&self.shared.sample_ids, id) {
            return false;
        }
        self.shared.triggers.push(Trigger {
            sample: id.0,
            volume: clean_volume(volume),
            balance: clean_balance(balance),
            ratio: clean_ratio(ratio),
            stamps,
            queued_qpc: qpc_now(),
        })
    }

    /// The delay from key press to hit sound, split into input, game, mix and device parts, over every hit sound
    /// since the engine was made (it survives a re-open of the device). Method and limits: see the `latency` module.
    pub fn hit_latency(&self) -> HitLatency {
        self.shared.stats.hits.snapshot()
    }

    /// Starts a looping sound (slider slide, spinner spin) at `volume`, `balance`
    /// and playback frequency `ratio` (1.0 is the file's own pitch; clamped to
    /// [`LOOP_MIN_RATIO`]..=[`LOOP_MAX_RATIO`]; the sound is resampled, so its pitch
    /// and speed change together). It begins at the sample's first frame with a 2 ms
    /// fade-in at the next callback and loops without a gap until stopped.
    ///
    /// Returns `None` if all [`MAX_LOOPS`] loops are busy or `id` is not a loaded
    /// sample. A silent sample returns a handle and plays nothing. Never allocates,
    /// locks or waits.
    pub fn start_loop(
        &self,
        id: SampleId,
        volume: f32,
        balance: f32,
        ratio: f32,
    ) -> Option<LoopHandle> {
        if !sample_is_loaded(&self.shared.sample_ids, id) {
            return None;
        }
        let (slot, generation) = self.shared.loops.start(id.0, volume, balance, ratio)?;
        Some(LoopHandle { slot, generation })
    }

    /// Stops a loop with a short fade-out ([`LOOP_FADE_OUT_MS`]) so there is no
    /// click, then frees its slot. The handle is stale from now on.
    pub fn stop_loop(&self, handle: LoopHandle) {
        self.shared.loops.stop(handle.slot, handle.generation);
    }

    /// Sets a running loop's volume (`0.0..=1.0`). Changes ramp over one callback.
    pub fn set_loop_volume(&self, handle: LoopHandle, volume: f32) {
        if let Some(s) = self.shared.loops.live(handle.slot, handle.generation) {
            s.set_volume(volume);
        }
    }

    /// Sets a running loop's balance (`-1.0..=1.0`). Changes ramp over one callback.
    pub fn set_loop_balance(&self, handle: LoopHandle, balance: f32) {
        if let Some(s) = self.shared.loops.live(handle.slot, handle.generation) {
            s.set_balance(balance);
        }
    }

    /// Sets a running loop's playback frequency ratio (0.25 to 4.0; 2.0 plays an
    /// octave up and twice as fast). Changes ramp over one callback.
    pub fn set_loop_ratio(&self, handle: LoopHandle, ratio: f32) {
        if let Some(s) = self.shared.loops.live(handle.slot, handle.generation) {
            s.set_ratio(ratio);
        }
    }

    /// The music's output levels now: left and right peak over the newest 1/60 s and 256 frequency bins of a 512-point FFT of the
    /// newest 512 frames (osu-framework's `Track.CurrentAmplitudes`; see the `levels` module for what is copied from BASS and how
    /// sure that is). Call it once per frame from the game thread; it reads the callback's ring, runs the FFT on the calling
    /// thread (about 10 microseconds) and allocates, locks and waits for nothing. `out.active` is false (and everything zero) while
    /// the music is paused, stopped or not loaded, like `ChannelAmplitudes.Empty`.
    pub fn music_levels(&self, out: &mut MusicLevels) {
        self.shared.stats.levels.read(self.shared.clock.time.now_ns(), out);
    }

    /// Picks the sample whose playing voice [`sample_levels`](Self::sample_levels) reads (`None`: no sample). Only the newest voice of that
    /// sample is tapped. lazer: the `ChannelAmplitudes` of one `SampleChannel` that `LogoVisualisation.AddAmplitudeSource` takes
    /// (`IntroWelcome`'s piano). Cheap; callable from any thread.
    pub fn watch_sample(&self, id: Option<SampleId>) {
        self.shared.stats.watched_sample.store(id.map_or(mixer::NOT_WATCHED, |i| i.0), Ordering::Relaxed);
    }

    /// The levels of the watched sample's newest voice at the position the mixer has played it to: peaks over the newest 1/60 s and the
    /// 256 bins of a 512-point FFT of its newest 512 frames, the same transform and scale as [`music_levels`](Self::music_levels), taken
    /// before the voice's volume and balance. `out.active` is false (all zero) while no voice of the watched sample sounds, as for a
    /// stopped `SampleChannel` (`ChannelAmplitudes.Empty`). Allocates, locks and waits for nothing; call it once per frame.
    ///
    /// shortcut: the position is the end of the last mixed callback, not what the speakers play now (output delay not subtracted, as
    /// for the music's levels), so the bars lead the sound by the device's output delay (ms); upgrade: read the ring that far back.
    pub fn sample_levels(&self, out: &mut MusicLevels) {
        self.shared.stats.sample_levels.read(self.shared.clock.time.now_ns(), out);
    }

    /// Sets linear gain multipliers (`>= 0.0`) for master, music, and effects buses.
    pub fn set_volumes(&self, master: f32, music: f32, effects: f32) {
        let clamp_vol = |v: f32| if v.is_finite() { v.max(0.0) } else { 0.0 };
        self.shared.volumes[0].store(clamp_vol(master).to_bits(), Ordering::Relaxed);
        self.shared.volumes[1].store(clamp_vol(music).to_bits(), Ordering::Relaxed);
        self.shared.volumes[2].store(clamp_vol(effects).to_bits(), Ordering::Relaxed);
    }

    /// lazer: the `AudioFilter`s of `AudioManager.TrackMixer` (`MusicController`'s duck, `PlayerLoader`; `FailAnimationContainer`'s are
    /// part of [`start_fail_effect`](Self::start_fail_effect)): the low-pass cutoff of `slot` in Hz as an integer (`slot < FILTER_SLOTS`).
    /// At or above [`MAX_LOWPASS_CUTOFF`] the filter is off and costs nothing. Only the music passes through the filters; hit sounds do not.
    pub fn set_track_low_pass(&self, slot: usize, cutoff: i32) {
        self.shared.track_fx.set_low(slot, cutoff);
    }

    /// Like [`set_track_low_pass`](Self::set_track_low_pass) for a high-pass filter; at or below [`MIN_HIGHPASS_CUTOFF`] it is off.
    pub fn set_track_high_pass(&self, slot: usize, cutoff: i32) {
        self.shared.track_fx.set_high(slot, cutoff);
    }

    /// Both cutoffs of slot 0 (a convenience over the two calls above).
    pub fn set_track_filters(&self, low_pass_cutoff: i32, high_pass_cutoff: i32) {
        self.set_track_low_pass(0, low_pass_cutoff);
        self.set_track_high_pass(0, high_pass_cutoff);
    }

    /// lazer: `VolumeOverlay.IsMuted`: a `Volume` adjustment of 0 on the whole audio manager (the music and every sample).
    pub fn set_muted(&self, muted: bool) {
        self.shared.track_fx.set_muted(muted);
    }

    /// lazer: the product of the `Volume` adjustments on the track (the duck volume, the player loader's fade), `1.0` for none.
    pub fn set_track_volume(&self, volume: f32) {
        self.shared.track_fx.set_volume(volume);
    }

    /// Returns the fatal runtime stream error if the output stream has stopped
    /// unexpectedly (e.g. device unplugged or default device changed), or `None`
    /// while the stream is healthy.
    ///
    /// Lock-free on the healthy fast path.
    pub fn stream_error(&self) -> Option<StreamError> {
        self.shared.error_slot.get()
    }

    /// Opens the current default output device again and carries on where the music
    /// was: music, position, speed, play/pause state, volumes and loaded samples are
    /// kept (samples are converted again if the new device's rate differs); running
    /// loops start again from their beginning; one-shot sounds in flight are lost.
    ///
    /// The clock keeps running while the device is gone (at the playback rate, from
    /// real time), so on re-open the music resumes where it would have been and the
    /// clock never jumps backwards. Clears [`stream_error`](Self::stream_error) on
    /// success; on failure the error stays set and the call can be repeated. Opens a
    /// device, so call it from the game thread, not from a sound callback. Fake
    /// engines use [`reopen_fake`](Self::reopen_fake) instead.
    pub fn reopen(&self) -> Result<(), AudioError> {
        if self.silent_stop.is_some() {
            return Ok(());
        }
        if self.fake_time.is_some() {
            return Err(AudioError::Device(
                "this is a fake engine: use reopen_fake".into(),
            ));
        }
        let mut ctrl = self.lock();
        ctrl.drain_garbage();
        self.anchor_ctrl_for_reopen(&mut ctrl);

        // Stop the old stream first: only one mixer may read the trigger queue, and
        // exclusive mode needs the device back before a new stream can open it.
        drop(std::mem::replace(&mut ctrl.backend, OutputBackend::Fake));
        let previous_error = self.shared.error_slot.take();
        let cfg = AudioConfig { speed_mode: ctrl.speed_mode, exclusive: ctrl.exclusive, ..self.cfg.clone() };
        // A chosen device that is gone (unplugged, or held by another program) falls back to Default, as the first open
        // does: the sound comes back on the device that works.
        let opened = match open_stream(&cfg, &self.shared) {
            Err(_) if cfg.device_id.is_some() => open_stream(&AudioConfig { device_id: None, ..cfg }, &self.shared),
            other => other,
        };
        match opened {
            Ok((backend, info, cmd_tx, garbage_rx)) => {
                self.install(&mut ctrl, backend, info, cmd_tx, garbage_rx)
            }
            Err(e) => {
                self.shared.error_slot.set(previous_error.unwrap_or_else(|| {
                    StreamError::Other(format!("re-open failed: {e}"))
                }));
                Err(e)
            }
        }
    }

    /// Call once per frame: does nothing (one atomic load) while the stream is
    /// healthy; after a stream error it calls [`reopen`](Self::reopen), at most once
    /// per second. Returns the result of an attempt that was made, or `None` when
    /// nothing was tried. [`reopen`](Self::reopen) is there for a "retry" button; this
    /// is for the main loop, so a pulled-out headset only costs the sound for a
    /// moment. Not for fake engines (returns `None`; use `reopen_fake`).
    pub fn recover(&self) -> Option<Result<(), AudioError>> {
        if self.fake_time.is_some() || self.silent_stop.is_some() || !self.shared.error_slot.has_error() {
            return None;
        }
        {
            let mut ctrl = self.lock();
            if ctrl
                .last_recover
                .is_some_and(|t| t.elapsed() < RECOVER_BACKOFF)
            {
                return None;
            }
            ctrl.last_recover = Some(Instant::now());
        }
        Some(self.reopen())
    }

    /// [`reopen`](Self::reopen) for a fake engine: builds a new [`FakeAudioDevice`]
    /// (with `device_cfg`, possibly another rate or channel count) on the same virtual
    /// clock and carries everything over as `reopen` does. The old fake device is
    /// dead from now on and should be dropped.
    pub fn reopen_fake(&self, device_cfg: FakeDeviceConfig) -> Result<FakeAudioDevice, AudioError> {
        self.reopen_fake_with(device_cfg, |_| {})
    }

    /// Shared implementation for `reopen_fake`; tests can pass a hook that runs while
    /// the device is re-opening (after anchoring the clock and creating the new stream,
    /// before `install` restores state) to simulate a slow `open_stream` and early callbacks.
    fn reopen_fake_with(
        &self,
        device_cfg: FakeDeviceConfig,
        during_open: impl FnOnce(&mut FakeAudioDevice),
    ) -> Result<FakeAudioDevice, AudioError> {
        let Some(time_ns) = self.fake_time.as_ref() else {
            return Err(AudioError::Device("this is a real engine: use reopen".into()));
        };
        let mut ctrl = self.lock();
        ctrl.drain_garbage();
        self.anchor_ctrl_for_reopen(&mut ctrl);
        self.shared.error_slot.take();
        let (mut device, info, cmd_tx, garbage_rx) =
            Self::fake_stream(&AudioConfig { speed_mode: ctrl.speed_mode, exclusive: ctrl.exclusive, ..self.cfg.clone() }, &self.shared, time_ns, &device_cfg);
        during_open(&mut device);
        self.install(&mut ctrl, OutputBackend::Fake, info, cmd_tx, garbage_rx)?;
        Ok(device)
    }

    /// Anchors `ctrl_slot` at the live clock position with a fresh non-zero epoch so
    /// the clock keeps advancing smoothly while the old stream shuts down and the new
    /// device opens (even if the new mixer begins firing callbacks at `applied_epoch == 0`).
    fn anchor_ctrl_for_reopen(&self, ctrl: &mut ControlState) {
        let (pos_ms, now_ns) = self.shared.clock.now_ms_and_time_ns();
        let epoch = next_epoch(ctrl.epoch);
        let was_playing = ctrl.playing;
        ctrl.epoch = epoch;
        self.shared.clock.ctrl_slot.write(ClockSnapshot {
            epoch,
            seek_epoch: ctrl.seek_epoch,
            anchor_map_ms: pos_ms,
            anchor_time_ns: now_ns,
            effective_rate: if was_playing { ctrl.rate } else { 0.0 },
            playing: was_playing,
        });
    }

    /// Wires a freshly opened stream into the engine: samples converted for the new
    /// rate, and music + transport restored atomically at the live clock position.
    fn install(
        &self,
        ctrl: &mut ControlState,
        backend: OutputBackend,
        info: OpenedDeviceInfo,
        cmd_tx: Producer<Cmd>,
        garbage_rx: Consumer<Garbage>,
    ) -> Result<(), AudioError> {
        let stats = &self.shared.stats;
        stats
            .buffer_frames
            .store(u64::from(info.buffer_frames), Ordering::Relaxed);
        stats
            .period_frames
            .store(u64::from(info.period_frames), Ordering::Relaxed);
        let device_rate = info.sample_rate;
        ctrl.backend = backend;
        ctrl.info = info;
        ctrl.cmd_tx = cmd_tx;
        ctrl.garbage_rx = garbage_rx;
        ctrl.in_flight_garbage = 0;
        ctrl.reopen_count += 1;

        for (id, source) in ctrl.sources.iter().chain(ctrl.ui_sources.values()) {
            let sample = source.for_device(device_rate);
            ctrl.cmd_tx.push(Cmd::RegisterSample { id: *id, sample }).map_err(|_| AudioError::CommandQueueFull)?;
        }

        // Sample the live clock AFTER device open and sample resampling so time elapsed
        // during re-open is preserved, and push ONE atomic `Cmd::Restore` command so a
        // callback can never publish an intermediate `playing=false, anchor=0` state.
        let (pos_ms, now_ns) = self.shared.clock.now_ms_and_time_ns();
        let epoch = next_epoch(ctrl.epoch);
        let seek_epoch = ctrl.seek_epoch;
        let rate = ctrl.rate;
        let was_playing = ctrl.playing;

        ctrl.push_cmd(Cmd::Restore {
            music: ctrl.music.clone(),
            epoch,
            seek_epoch,
            at_time_ns: now_ns,
            map_ms: pos_ms,
            rate,
            playing: was_playing,
        })?;

        ctrl.epoch = epoch;
        self.shared.clock.ctrl_slot.write(ClockSnapshot {
            epoch,
            seek_epoch,
            anchor_map_ms: pos_ms,
            anchor_time_ns: now_ns,
            effective_rate: if was_playing { rate } else { 0.0 },
            playing: was_playing,
        });
        Ok(())
    }

    /// How long after `since` the first callback rendered the music installed last (the music is written into the
    /// device buffer then; the device plays it [`AudioStats::output_delay_ms`] later). `None` until that callback ran,
    /// and on the fake clock, which has no `Instant`s. A play that starts at once reads this after the pick.
    pub fn first_music_after(&self, since: Instant) -> Option<Duration> {
        let at = self.shared.stats.first_music_ns.load(Ordering::Acquire);
        if at == u64::MAX {
            return None;
        }
        let from = self.shared.clock.time.ns_at(since)?;
        Some(Duration::from_nanos((at as i128 - from).max(0) as u64))
    }

    /// The engine's clock now, ns (the time base of [`first_music_ns`](Self::first_music_ns)).
    pub fn now_ns(&self) -> u64 {
        self.shared.clock.time.now_ns()
    }

    /// The engine clock time of the first callback that rendered the music installed last (see
    /// [`first_music_after`](Self::first_music_after)); `None` until then.
    pub fn first_music_ns(&self) -> Option<u64> {
        let at = self.shared.stats.first_music_ns.load(Ordering::Acquire);
        (at != u64::MAX).then_some(at)
    }

    /// Returns a snapshot of current device and callback telemetry.
    pub fn stats(&self) -> AudioStats {
        let (device_name, output_path, fallback_reason, sample_rate, channels, reopen_count, raw_mode) = {
            let ctrl = self.lock();
            (
                ctrl.info.device_name.clone(),
                ctrl.info.output_path,
                ctrl.info.fallback_reason.clone(),
                ctrl.info.sample_rate,
                ctrl.info.channels,
                ctrl.reopen_count,
                ctrl.info.raw_mode,
            )
        };
        let st = &self.shared.stats;
        let period_frames = st.period_frames.load(Ordering::Relaxed) as u32;
        let period_ms = f64::from(period_frames) / f64::from(sample_rate.max(1)) * 1000.0;
        AudioStats {
            device_name,
            output_path,
            fallback_reason,
            sample_rate,
            channels,
            period_frames,
            period_ms,
            buffer_frames: st.buffer_frames.load(Ordering::Relaxed) as u32,
            output_delay_ms: f64::from_bits(st.output_delay_ms_bits.load(Ordering::Relaxed)),
            callback_count: st.callback_count.load(Ordering::Relaxed),
            max_callback_gap_ms: st.max_callback_gap_ns.load(Ordering::Relaxed) as f64
                / 1_000_000.0,
            underruns: st.underruns.load(Ordering::Relaxed),
            underrun_source: if st.backend_reports.load(Ordering::Relaxed) { "backend" } else { "late callbacks" },
            stream_error: self.shared.error_slot.get(),
            reopen_count,
            active_voices: st.active_voices.load(Ordering::Relaxed),
            active_loops: st.active_loops.load(Ordering::Relaxed),
            raw_mode,
            windows_stream_latency_ms: matches!(
                output_path,
                OutputPath::WasapiSharedLowLatency | OutputPath::WasapiShared | OutputPath::WasapiExclusive
            )
            .then(wasapi_stream_latency_ms)
            .flatten(),
        }
    }
}

#[cfg(windows)]
fn wasapi_stream_latency_ms() -> Option<f64> {
    let us = crate::wasapi::STREAM_LATENCY_US.load(Ordering::Relaxed);
    (us != u32::MAX).then(|| f64::from(us) / 1000.0)
}

#[cfg(not(windows))]
fn wasapi_stream_latency_ms() -> Option<f64> {
    None
}

#[cfg(test)]
mod voice_tests;

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    /// Builds a valid uncompressed stereo 32-bit float PCM WAV file in memory.
    fn make_wav_f32_stereo(sample_rate: u32, frames: &[(f32, f32)]) -> Vec<u8> {
        let channels: u16 = 2;
        let bits_per_sample: u16 = 32;
        let byte_rate = sample_rate * u32::from(channels) * u32::from(bits_per_sample / 8);
        let block_align = channels * (bits_per_sample / 8);
        let data_size = (frames.len() * usize::from(block_align)) as u32;
        let riff_size = 36 + data_size;

        let mut out = Vec::with_capacity(44 + data_size as usize);
        out.extend_from_slice(b"RIFF");
        out.extend_from_slice(&riff_size.to_le_bytes());
        out.extend_from_slice(b"WAVE");

        // fmt chunk (IEEE float = format tag 3)
        out.extend_from_slice(b"fmt ");
        out.extend_from_slice(&16u32.to_le_bytes());
        out.extend_from_slice(&3u16.to_le_bytes());
        out.extend_from_slice(&channels.to_le_bytes());
        out.extend_from_slice(&sample_rate.to_le_bytes());
        out.extend_from_slice(&byte_rate.to_le_bytes());
        out.extend_from_slice(&block_align.to_le_bytes());
        out.extend_from_slice(&bits_per_sample.to_le_bytes());

        // data chunk
        out.extend_from_slice(b"data");
        out.extend_from_slice(&data_size.to_le_bytes());
        for &(l, r) in frames {
            out.extend_from_slice(&l.to_le_bytes());
            out.extend_from_slice(&r.to_le_bytes());
        }
        out
    }

    #[test]
    fn a_late_silent_thread_skips_instead_of_catching_up() {
        let b = u64::from(SILENT_BUFFER);
        assert_eq!(silent_pull_plan(100, 0), (0, 0), "less than a period: nothing yet");
        assert_eq!(silent_pull_plan(b * 2, 0), (b * 2, b * 2), "a small backlog goes out in one pull");
        let (frames, pulled) = silent_pull_plan(12_000, 0); // 250 ms late
        assert!(frames <= SILENT_MAX_PULL, "{frames}");
        assert_eq!(pulled, 12_000, "the backlog is dropped, not owed");
        assert_eq!(silent_pull_plan(12_000, pulled), (0, 12_000));
    }

    #[test]
    fn a_silent_clock_does_not_jump_when_the_thread_is_late_across_a_seek() {
        let hold = Arc::new(AtomicBool::new(false));
        let engine = AudioEngine::new_silent_with(AudioConfig::default(), Arc::clone(&hold), |name, job| std::thread::Builder::new().name(name).spawn(job).map(|_| ())).expect("starts");
        engine.load_music(sine_wav(44_100, 440.0, 5)).expect("music loads");
        engine.play();
        std::thread::sleep(Duration::from_millis(100));
        hold.store(true, Ordering::Release);
        engine.seek(2000.0);
        let t0 = Instant::now();
        std::thread::sleep(Duration::from_millis(300)); // the thread is late by 300 ms across the seek
        hold.store(false, Ordering::Release);
        std::thread::sleep(Duration::from_millis(250));
        let wall = t0.elapsed().as_secs_f64() * 1000.0;
        let pos = engine.clock().now_ms();
        let expected = 2000.0 + wall;
        assert!((pos - expected).abs() < 90.0, "clock {pos:.0} ms, real time says about {expected:.0} ms");
    }

    #[test]
    fn a_silent_engine_that_cannot_start_its_thread_is_an_error() {
        let r = AudioEngine::new_silent_with(AudioConfig::default(), Arc::new(AtomicBool::new(false)), |_, _| Err(std::io::Error::other("no threads")));
        assert!(matches!(r, Err(AudioError::Device(m)) if m.contains("no threads")));
    }

    #[test]
    fn only_the_two_exclusive_refusals_fall_back_to_shared() {
        // (is it the ExclusiveMode variant, its text)
        let engine_for = |exclusive_variant: bool, text: &'static str| {
            AudioEngine::new_with(AudioConfig { exclusive: true, ..AudioConfig::default() }, move |cfg, sh| {
                if cfg.exclusive {
                    return Err(if exclusive_variant { AudioError::ExclusiveMode(text.into()) } else { AudioError::Device(text.into()) });
                }
                let (_d, info, tx, rx) = AudioEngine::fake_stream(cfg, sh, &Arc::new(AtomicU64::new(0)), &FakeDeviceConfig::default());
                Ok((OutputBackend::Fake, info, tx, rx))
            })
        };
        for text in [
            "device is already in exclusive use by another application (AUDCLNT_E_DEVICE_IN_USE) [0x8889000A]",
            "exclusive mode is disabled for this device in Windows Sound settings (AUDCLNT_E_EXCLUSIVE_MODE_NOT_ALLOWED) [0x88890004]",
        ] {
            assert!(engine_for(true, text).is_ok(), "{text}");
        }
        for (variant, text) in [
            (false, "IAudioClient::Start: audio device was disconnected or invalidated (AUDCLNT_E_DEVICE_INVALIDATED) [0x88890004]"),
            (true, "GetMixFormat: interface not supported on this Windows version/driver (E_NOINTERFACE) [0x80004002]"),
            (true, "no supported exclusive-mode format/period succeeded (24 bit @ 3ms: buffer size not aligned)"),
            (true, "invalid mix format: x"),
            (false, "exclusive in use AUDCLNT_E_DEVICE_IN_USE but as a plain device error"),
        ] {
            assert!(engine_for(variant, text).is_err(), "{text} must keep failing the open");
        }
    }

    #[test]
    fn a_silent_engine_runs_its_clock_in_real_time() {
        let engine = AudioEngine::new_silent(AudioConfig::default()).expect("starts");
        assert!(engine.is_silent());
        assert_eq!(engine.stats().device_name, "No sound");
        engine.load_music(sine_wav(44_100, 440.0, 3)).expect("music loads");
        engine.play();
        let clock = engine.clock();
        std::thread::sleep(Duration::from_millis(100));
        let a = clock.now_ms();
        std::thread::sleep(Duration::from_millis(400));
        let b = clock.now_ms();
        assert!(a > 0.0, "the clock started: {a}");
        assert!((380.0..=700.0).contains(&(b - a)), "400 ms of wall time moved the clock by {} ms", b - a);
        assert!(engine.stats().callback_count > 10, "the mixer is pulled");
        // the device-only calls are harmless
        assert_eq!(engine.set_exclusive(true).ok(), Some(false));
        assert!(engine.reopen().is_ok());
        assert!(engine.recover().is_none());
    }

    /// Opener that refuses the exclusive device with `err` and opens a device-free "shared" one otherwise.
    fn refusing_opener(err: &'static str) -> impl Fn(&AudioConfig, &Shared) -> Result<Streams, AudioError> {
        move |cfg, sh| {
            if cfg.exclusive {
                return Err(AudioError::ExclusiveMode(err.to_string()));
            }
            let dev = FakeDeviceConfig::default();
            let (_device, info, tx, rx) = AudioEngine::fake_stream(cfg, sh, &Arc::new(AtomicU64::new(0)), &dev);
            Ok((OutputBackend::Fake, info, tx, rx))
        }
    }

    #[test]
    fn a_refused_exclusive_device_falls_back_to_shared_and_says_why() {
        for code in [
            "exclusive mode is disabled for this device in Windows Sound settings (AUDCLNT_E_EXCLUSIVE_MODE_NOT_ALLOWED) [0x88890004]",
            "device is already in exclusive use by another application (AUDCLNT_E_DEVICE_IN_USE) [0x8889000A]",
        ] {
            let engine = AudioEngine::new_with(AudioConfig { exclusive: true, ..AudioConfig::default() }, refusing_opener(code)).expect("shared opens");
            assert!(!engine.exclusive(), "the engine is in shared mode");
            let why = engine.exclusive_refused().expect("the refusal is reported");
            assert!(why.contains(code), "{why}");
            let reason = engine.stats().fallback_reason.expect("stats carry it too");
            assert!(reason.contains("using shared mode") && reason.contains(code), "{reason}");
        }
        // not asked for: no refusal, no fallback
        let engine = AudioEngine::new_with(AudioConfig::default(), refusing_opener("x")).expect("opens");
        assert!(engine.exclusive_refused().is_none());
        assert!(engine.stats().fallback_reason.is_none());
        // no device at all stays an error (the caller decides: silent engine)
        let none = AudioEngine::new_with(AudioConfig { exclusive: true, ..AudioConfig::default() }, |_, _| Err(AudioError::NoOutputDevice));
        assert!(matches!(none, Err(AudioError::NoOutputDevice)));
    }

    #[test]
    fn set_exclusive_records_the_mode_on_a_fake_engine() {
        let (engine, _dev) = AudioEngine::new_fake(AudioConfig::default(), FakeDeviceConfig::default());
        assert!(!engine.exclusive());
        assert!(!engine.set_exclusive(true).unwrap(), "a fake engine is not reopened");
        assert!(engine.exclusive());
        assert!(!engine.set_exclusive(true).unwrap());
        engine.set_exclusive(false).unwrap();
        assert!(!engine.exclusive());
    }

    #[test]
    fn clock_is_monotonic_while_playing_even_with_callback_jitter() {
        let (engine, mut dev) = AudioEngine::new_fake(
            AudioConfig::default(),
            FakeDeviceConfig {
                sample_rate: 48_000,
                channels: 2,
                buffer_frames: 480, // 10 ms
                output_delay: Duration::from_millis(12),
            },
        );
        let clock = engine.clock();

        engine.play();
        assert!(engine.is_playing());

        let mut prev = clock.now_ms();
        // Simulate 200 callbacks (~2 s) with alternating +/- 1.5 ms arrival jitter
        // and high-frequency reads (10 reads per callback = 1000 Hz).
        let mut buf = vec![0.0f32; 480 * 2];
        for cb in 0..200u64 {
            let jitter_us: i64 = match cb % 4 {
                0 => 0,
                1 => 1500,
                2 => -1200,
                _ => 800,
            };
            let target_ns = (cb as i64 * 10_000 + jitter_us).max(0) as u64 * 1_000;
            if target_ns > dev.time_ns() {
                let start = dev.time_ns();
                let span = target_ns - start;
                for sub in 1..=10u64 {
                    dev.set_time_ns(start + span * sub / 10);
                    let t = clock.now_ms();
                    assert!(
                        t >= prev,
                        "clock went backwards at cb {cb} sub {sub}: {prev} -> {t}"
                    );
                    prev = t;
                }
            }
            dev.pull_into(&mut buf);
            let t = clock.now_ms();
            assert!(
                t >= prev,
                "clock went backwards across callback {cb}: {prev} -> {t}"
            );
            prev = t;
        }
        assert!(prev > 1900.0 && prev < 2100.0, "unexpected final time {prev}");
    }

    #[test]
    fn seek_lands_exactly_paused_and_playing() {
        let (engine, mut dev) =
            AudioEngine::new_fake(AudioConfig::default(), FakeDeviceConfig::default());
        let clock = engine.clock();

        // Seek while paused.
        engine.seek(12_345.678);
        assert!((clock.now_ms() - 12_345.678).abs() < 1e-9);
        dev.step();
        assert!((clock.now_ms() - 12_345.678).abs() < 1e-9);

        // Seek backward while playing.
        engine.play();
        for _ in 0..10 {
            dev.step();
        }
        assert!(clock.now_ms() > 12_400.0);

        engine.seek(5_000.0);
        assert!((clock.now_ms() - 5_000.0).abs() < 1e-9);
        // Pull callback at same instant, then verify exact landing.
        let mut buf = vec![0.0f32; 480 * 2];
        dev.pull_into(&mut buf);
        assert!((clock.now_ms() - 5_000.0).abs() < 1e-9);
    }

    #[test]
    fn negative_lead_in_reaches_zero_at_exact_real_time() {
        let sample_rate = 48_000u32;
        let output_delay = Duration::from_millis(20);
        let (engine, mut dev) = AudioEngine::new_fake(
            AudioConfig::default(),
            FakeDeviceConfig {
                sample_rate,
                channels: 2,
                buffer_frames: 480, // 10 ms
                output_delay,
            },
        );
        // Load a 1-second music buffer filled with 0.5 so we can also detect when sample 0 starts.
        let music_frames = vec![(0.5f32, 0.5f32); sample_rate as usize];
        let wav = make_wav_f32_stereo(sample_rate, &music_frames);
        let info = engine.load_music(wav).expect("valid wav");
        assert_eq!(info.frames, sample_rate as usize);

        let clock = engine.clock();
        engine.seek(-2_000.0);
        assert!((clock.now_ms() - (-2_000.0)).abs() < 1e-9);
        engine.play();

        // Advance 200 callbacks = 2000 ms real time.
        // Because output_delay is 20 ms, sample 0 should be written at callback 198 (t = 1980 ms)
        // so that it reaches the speakers at t = 2000 ms!
        let mut first_nonzero_cb = None;
        for cb in 0..200u32 {
            let buf = dev.step();
            if first_nonzero_cb.is_none() && buf.iter().any(|&s| s.abs() > 1e-4) {
                first_nonzero_cb = Some(cb);
            }
        }

        assert_eq!(
            first_nonzero_cb,
            Some(198),
            "sample 0 must enter the 20 ms pipeline at t=1980 ms to be heard at t=2000 ms"
        );
        assert!(
            clock.now_ms().abs() < 1e-6,
            "clock must reach 0.0 ms at exactly 2000 ms real time, got {}",
            clock.now_ms()
        );
    }

    /// lazer's fail animation on the music: the clock runs `1 - t / 2.5 s` as fast and stops, the sound loses its high end and half its
    /// level, and a hit sound played after it is not touched (the filters sit on the track mixer only).
    #[test]
    fn fail_effect_slows_the_clock_to_a_stop_and_leaves_hit_sounds_alone() {
        let sample_rate = 48_000u32;
        let (engine, mut dev) = AudioEngine::new_fake(
            AudioConfig::default(),
            FakeDeviceConfig { sample_rate, channels: 2, buffer_frames: 480, output_delay: Duration::from_millis(10) },
        );
        // 20 s of a 2 kHz sine at 0.5
        let music: Vec<(f32, f32)> = (0..sample_rate * 20)
            .map(|n| {
                let v = 0.5 * (2.0 * std::f32::consts::PI * 2000.0 * (n % sample_rate) as f32 / sample_rate as f32).sin();
                (v, v)
            })
            .collect();
        engine.load_music(make_wav_f32_stereo(sample_rate, &music)).unwrap();
        let hit = engine.load_sample(make_wav_f32_stereo(sample_rate, &vec![(0.5f32, 0.5f32); 4800])).unwrap();
        let clock = engine.clock();
        engine.seek(1_000.0);
        engine.play();
        let rms = |b: &[f32]| (b.iter().map(|s| s * s).sum::<f32>() / b.len() as f32).sqrt();
        // half a second of normal play
        let mut level_before = 0.0;
        for _ in 0..50 {
            level_before = rms(&dev.step());
        }
        assert!((level_before - MUSIC_RMS).abs() < 0.01, "plain music rms {level_before}");
        let at_start = clock.now_ms();
        engine.start_fail_effect();
        // 2.6 s: the animation runs 2.5 s
        let mut mid_level = 0.0;
        for cb in 0..260 {
            let b = dev.step();
            if cb == 10 {
                mid_level = rms(&b);
            }
        }
        // 100 ms in the low-pass is at 22049 - 21749 * (1 - 0.96^3) = 20 kHz-ish: the 2 kHz sine only loses the half volume (0.5)
        assert!((mid_level - MUSIC_RMS * 0.5).abs() < 0.03, "level 100 ms into the fail {mid_level}");
        let stopped_at = clock.now_ms();
        // the music advanced the integral of the frequency ramp (1250 ms) plus the 10 ms the output delay keeps ahead
        let advance = stopped_at - at_start;
        assert!((advance - 1260.0).abs() < 10.0, "the clock advanced {advance} ms");
        let mut tail = 0.0f32;
        for _ in 0..30 {
            tail = tail.max(dev.step().iter().fold(0.0f32, |m, s| m.max(s.abs())));
        }
        assert!(tail < 0.005, "the music is silent at the end, peak {tail}");
        assert!((clock.now_ms() - stopped_at).abs() < 1e-6, "the clock is stopped");
        // a hit sound comes through in full
        engine.play_sample(hit, 1.0);
        let b = dev.step();
        let peak = b.iter().fold(0.0f32, |m, s| m.max(s.abs()));
        assert!(peak > 0.2, "hit sound peak {peak}");
    }

    #[test]
    fn track_filters_and_volume_touch_the_music_and_leave_hit_sounds_alone() {
        let sample_rate = 48_000u32;
        let (engine, mut dev) = AudioEngine::new_fake(
            AudioConfig::default(),
            FakeDeviceConfig { sample_rate, channels: 2, buffer_frames: 480, output_delay: Duration::from_millis(10) },
        );
        // 10 s of a 5 kHz sine at 0.5: rms 0.3535 (times the global track volume adjustment)
        let music: Vec<(f32, f32)> = (0..sample_rate * 10)
            .map(|n| {
                let v = 0.5 * (2.0 * std::f32::consts::PI * 5000.0 * (n % sample_rate) as f32 / sample_rate as f32).sin();
                (v, v)
            })
            .collect();
        engine.load_music(make_wav_f32_stereo(sample_rate, &music)).unwrap();
        let hit = engine.load_sample(make_wav_f32_stereo(sample_rate, &vec![(0.5f32, 0.5f32); 4800])).unwrap();
        engine.play();
        let rms = |b: &[f32]| (b.iter().map(|s| s * s).sum::<f32>() / b.len() as f32).sqrt();
        let run = |dev: &mut FakeAudioDevice, n: usize| {
            let mut last = 0.0;
            for _ in 0..n {
                last = rms(&dev.step());
            }
            last
        };
        assert!((run(&mut dev, 30) - MUSIC_RMS).abs() < 0.01);
        // lazer: a duck's low-pass at 300 Hz takes the 5 kHz sine away
        engine.set_track_filters(300, 1);
        assert!(run(&mut dev, 30) < 0.01);
        // a high-pass at 300 Hz lets it through and a low-pass at 22049 is off again
        engine.set_track_filters(22049, 300);
        assert!((run(&mut dev, 30) - MUSIC_RMS).abs() < 0.02);
        engine.set_track_filters(22049, 1);
        assert!((run(&mut dev, 30) - MUSIC_RMS).abs() < 0.01);
        // the volume adjustment multiplies the music volume
        engine.set_track_volume(0.25);
        assert!((run(&mut dev, 30) - MUSIC_RMS * 0.25).abs() < 0.01);
        // hit sounds come through in full whatever the track does
        engine.set_track_filters(300, 1);
        engine.play_sample(hit, 1.0);
        let b = dev.step();
        let peak = b.iter().fold(0.0f32, |m, s| m.max(s.abs()));
        assert!(peak > 0.45, "hit sound peak {peak}");
        // lazer: the mute button is a volume adjustment of 0 on the whole audio manager
        engine.set_muted(true);
        engine.set_track_filters(22049, 1);
        engine.play_sample(hit, 1.0);
        dev.step();
        let b = dev.step();
        assert!(b.iter().all(|s| s.abs() < 1e-6), "muted: peak {}", b.iter().fold(0.0f32, |m, s| m.max(s.abs())));
        engine.set_muted(false);
        assert!(run(&mut dev, 5) > 0.05);
    }

    #[test]
    fn rates_1_5_and_0_75_advance_at_exact_speed() {
        let (engine, mut dev) =
            AudioEngine::new_fake(AudioConfig::default(), FakeDeviceConfig::default());
        let clock = engine.clock();

        // 1.5x for 1000 ms real time -> 1500 ms music time.
        engine.set_rate(1.5);
        engine.seek(0.0);
        engine.play();
        for _ in 0..100 {
            dev.step();
        }
        assert!(
            (clock.now_ms() - 1_500.0).abs() < 1e-6,
            "expected 1500.0 ms at 1.5x, got {}",
            clock.now_ms()
        );

        // Switch to 0.75x for 1000 ms real time -> +750 ms -> 2250 ms.
        engine.set_rate(0.75);
        for _ in 0..100 {
            dev.step();
        }
        assert!(
            (clock.now_ms() - 2_250.0).abs() < 1e-6,
            "expected 2250.0 ms after 1s at 0.75x, got {}",
            clock.now_ms()
        );
    }

    #[test]
    fn ten_simulated_minutes_zero_drift() {
        let sample_rate = 48_000u32;
        let buffer_frames = 480u32; // 10 ms per callback
        let output_delay = Duration::from_millis(15);
        let (engine, mut dev) = AudioEngine::new_fake(
            AudioConfig::default(),
            FakeDeviceConfig {
                sample_rate,
                channels: 2,
                buffer_frames,
                output_delay,
            },
        );
        let clock = engine.clock();

        engine.seek(0.0);
        engine.play();

        let callbacks = 60_000u64; // 60,000 * 10 ms = 600,000 ms = 10 minutes
        let mut buf = vec![0.0f32; buffer_frames as usize * 2];
        for _ in 0..callbacks {
            dev.step_into(&mut buf);
        }

        let expected_samples_ms =
            (callbacks * u64::from(buffer_frames)) as f64 / f64::from(sample_rate) * 1000.0;
        let actual_ms = clock.now_ms();
        assert!(
            (actual_ms - expected_samples_ms).abs() < 1e-6,
            "drift after 10 minutes: expected {expected_samples_ms} ms, got {actual_ms} ms"
        );
        assert_eq!(engine.stats().callback_count, callbacks);
    }

    #[test]
    fn late_callbacks_count_as_underruns() {
        let (engine, mut dev) = AudioEngine::new_fake(
            AudioConfig::default(),
            FakeDeviceConfig { sample_rate: 48_000, channels: 2, buffer_frames: 480, output_delay: Duration::from_millis(10) },
        );
        for _ in 0..10 {
            dev.step();
        }
        assert_eq!(engine.stats().underruns, 0);
        dev.advance_time(Duration::from_millis(40)); // a callback 50 ms after the last one (10 ms buffers)
        dev.step();
        for _ in 0..5 {
            dev.step();
        }
        let s = engine.stats();
        assert_eq!(s.underruns, 1);
        assert_eq!(s.underrun_source, "late callbacks");
    }

    #[test]
    fn first_music_callback_is_stamped_once_per_install() {
        let (engine, mut dev) = AudioEngine::new_fake(
            AudioConfig::default(),
            FakeDeviceConfig { sample_rate: 48_000, channels: 2, buffer_frames: 480, output_delay: Duration::from_millis(10) },
        );
        let mut wav = Vec::new();
        let data = 48_000usize * 4 * 2;
        wav.extend_from_slice(b"RIFF");
        wav.extend_from_slice(&((36 + data) as u32).to_le_bytes());
        wav.extend_from_slice(b"WAVEfmt ");
        wav.extend_from_slice(&16u32.to_le_bytes());
        wav.extend_from_slice(&1u16.to_le_bytes());
        wav.extend_from_slice(&2u16.to_le_bytes());
        wav.extend_from_slice(&48_000u32.to_le_bytes());
        wav.extend_from_slice(&(48_000u32 * 4).to_le_bytes());
        wav.extend_from_slice(&4u16.to_le_bytes());
        wav.extend_from_slice(&16u16.to_le_bytes());
        wav.extend_from_slice(b"data");
        wav.extend_from_slice(&(data as u32).to_le_bytes());
        wav.resize(wav.len() + data, 0);
        engine.load_music(wav).unwrap();
        dev.step(); // paused: nothing rendered
        assert_eq!(engine.first_music_ns(), None);
        engine.play();
        dev.advance_time(Duration::from_millis(5));
        let t = dev.time_ns();
        dev.step();
        assert_eq!(engine.first_music_ns(), Some(t));
        dev.step();
        assert_eq!(engine.first_music_ns(), Some(t));
    }

    #[test]
    fn samples_mix_at_requested_volume() {
        let sample_rate = 48_000u32;
        let (engine, mut dev) = AudioEngine::new_fake(
            AudioConfig::default(),
            FakeDeviceConfig {
                sample_rate,
                channels: 2,
                buffer_frames: 64,
                output_delay: Duration::ZERO,
            },
        );

        let hit_a = make_wav_f32_stereo(sample_rate, &[(0.8, 0.4); 32]);
        let hit_b = make_wav_f32_stereo(sample_rate, &[(0.5, -0.2); 32]);
        let id_a = engine.load_sample(hit_a).expect("load hit_a");
        let id_b = engine.load_sample(hit_b).expect("load hit_b");

        engine.set_volumes(0.5, 1.0, 0.8); // effective sfx bus gain = 0.4
        engine.play_sample(id_a, 0.5); // total gain = 0.2 -> (0.16, 0.08)
        engine.play_sample(id_b, 0.25); // total gain = 0.1 -> (0.05, -0.02)

        let buf = dev.step();
        let expected_l = 0.8 * 0.2 + 0.5 * 0.1; // 0.21
        let expected_r = 0.4 * 0.2 + (-0.2) * 0.1; // 0.06

        for i in 0..32 {
            assert!(
                (buf[i * 2] - expected_l).abs() < 1e-5,
                "frame {i} L: expected {expected_l}, got {}",
                buf[i * 2]
            );
            assert!(
                (buf[i * 2 + 1] - expected_r).abs() < 1e-5,
                "frame {i} R: expected {expected_r}, got {}",
                buf[i * 2 + 1]
            );
        }
        // Remaining 32 frames must be silent once the samples finish.
        for i in 32..64 {
            assert_eq!(buf[i * 2], 0.0);
            assert_eq!(buf[i * 2 + 1], 0.0);
        }
    }

    #[test]
    fn pause_holds_clock_and_resumes_smoothly() {
        let (engine, mut dev) =
            AudioEngine::new_fake(AudioConfig::default(), FakeDeviceConfig::default());
        let clock = engine.clock();

        engine.seek(1_000.0);
        engine.play();
        for _ in 0..50 {
            dev.step();
        }
        assert!((clock.now_ms() - 1_500.0).abs() < 1e-6);

        engine.pause();
        assert!(!engine.is_playing());
        let paused_at = clock.now_ms();
        assert!((paused_at - 1_500.0).abs() < 1e-6);

        // Advance 2 seconds while paused: clock must not move.
        for _ in 0..200 {
            dev.step();
            assert!((clock.now_ms() - paused_at).abs() < 1e-9);
        }

        // Resume for 0.5 seconds: advances smoothly from 1500 to 2000.
        engine.play();
        assert!(engine.is_playing());
        for _ in 0..50 {
            dev.step();
        }
        assert!(
            (clock.now_ms() - 2_000.0).abs() < 1e-6,
            "expected 2000.0 ms after resume, got {}",
            clock.now_ms()
        );
    }

    #[test]
    fn clock_keeps_advancing_after_music_ends() {
        let sample_rate = 48_000u32;
        let (engine, mut dev) = AudioEngine::new_fake(
            AudioConfig::default(),
            FakeDeviceConfig {
                sample_rate,
                channels: 2,
                buffer_frames: 480,
                output_delay: Duration::ZERO,
            },
        );
        let wav = make_wav_f32_stereo(sample_rate, &[(0.25, 0.25); 4800]); // 100 ms
        let info = engine.load_music(wav).unwrap();
        assert!((info.duration_ms - 100.0).abs() < 1e-6);

        let clock = engine.clock();
        engine.play();
        // Run 500 ms (400 ms past end of music).
        let mut last_buf = Vec::new();
        for _ in 0..50 {
            last_buf = dev.step();
        }
        assert!((clock.now_ms() - 500.0).abs() < 1e-6);
        assert!(last_buf.iter().all(|&s| s == 0.0), "audio past end must be silent");
    }

    #[test]
    fn music_offset_shifts_clock_and_seek() {
        let (engine, mut dev) = AudioEngine::new_fake(
            AudioConfig {
                music_offset_ms: 25.0,
                ..AudioConfig::default()
            },
            FakeDeviceConfig {
                sample_rate: 48_000,
                channels: 2,
                buffer_frames: 480,
                output_delay: Duration::ZERO,
            },
        );
        let wav = make_wav_f32_stereo(48_000, &[(0.5, 0.5); 48_000]);
        engine.load_music(wav).unwrap();

        let clock = engine.clock();
        engine.seek(0.0);
        engine.play();

        // With +25 ms offset, raw music starts at -25 ms when map clock is 0 ms:
        // callbacks 0 (0..10 ms) and 1 (10..20 ms) are silent; callback 2 (20..30 ms) starts audio at frame 240.
        let b0 = dev.step();
        let b1 = dev.step();
        let b2 = dev.step();
        assert!(b0.iter().all(|&s| s == 0.0));
        assert!(b1.iter().all(|&s| s == 0.0));
        assert!(b2.iter().any(|&s| s > 0.1));
        assert!((clock.now_ms() - 30.0).abs() < 1e-6);
    }

    // ---- PreservePitch (WSOLA stretcher) tests --------------------------------
    //
    // Measured with the fake device (see the report in the commit notes): against
    // `rate * real time` the clock stays within 1.2 ms for 128..441-frame buffers at
    // rates 0.75..3.0, within 3.6 ms for a 2048-frame buffer; against the ramp music
    // really coming out it stays within 0.7 ms at 1.5 (2.8 ms at 3.0). The wobble is
    // the splice search (+/- 4 ms) seen through the clock's smoothing. Bounds below
    // leave about 2x room over what was measured.

    /// Tolerated |clock - rate * real time| at 480-frame buffers (measured max 1.2 ms).
    const CLOCK_BOUND_MS: f64 = 2.5;
    /// Tolerated |clock - music really heard| at rates up to 2.0 (measured max 1.3 ms).
    const HEARD_BOUND_MS: f64 = 2.5;

    fn fake_cfg(delay_ms: u64) -> FakeDeviceConfig {
        FakeDeviceConfig {
            sample_rate: 48_000,
            channels: 2,
            buffer_frames: 480, // 10 ms
            output_delay: Duration::from_millis(delay_ms),
        }
    }

    fn sine_wav(music_rate: u32, hz: f64, seconds: u32) -> Vec<u8> {
        let frames: Vec<(f32, f32)> = (0..music_rate * seconds)
            .map(|i| {
                let v = (std::f64::consts::TAU * hz * f64::from(i) / f64::from(music_rate)).sin()
                    as f32
                    * 0.5;
                (v, v)
            })
            .collect();
        make_wav_f32_stereo(music_rate, &frames)
    }

    /// Several non-harmonic tones plus a click train, so splices cannot all line up.
    fn rich_wav(music_rate: u32, seconds: u32) -> Vec<u8> {
        let frames: Vec<(f32, f32)> = (0..music_rate * seconds)
            .map(|i| {
                let t = f64::from(i) / f64::from(music_rate);
                let tau = std::f64::consts::TAU;
                let mut v = 0.2 * (tau * 220.0 * t).sin()
                    + 0.15 * (tau * 331.7 * t).sin()
                    + 0.1 * (tau * 1234.5 * t).sin();
                if i % (music_rate / 4) < 40 {
                    v += 0.3;
                }
                (v as f32, (v * 0.8) as f32)
            })
            .collect();
        make_wav_f32_stereo(music_rate, &frames)
    }

    /// Ramp music: sample value = music frame / 4e6 (44.1 kHz), so any output
    /// frame tells the music position it came from.
    fn ramp_wav(seconds: u32) -> Vec<u8> {
        let frames: Vec<(f32, f32)> = (0..44_100 * seconds)
            .map(|i| {
                let v = i as f32 / 4.0e6;
                (v, v)
            })
            .collect();
        make_wav_f32_stereo(44_100, &frames)
    }

    /// The rms of the 0.5 sine the tests play, as heard through lazer's global track volume adjustment.
    const MUSIC_RMS: f32 = 0.3535 * crate::mixer::GLOBAL_TRACK_VOLUME_ADJUST;

    /// The music position a ramp sample stands for (the ramp is scaled by lazer's global track volume adjustment).
    fn ramp_ms(v: f32) -> f64 {
        f64::from(v / crate::mixer::GLOBAL_TRACK_VOLUME_ADJUST) * 4.0e6 / 44.1
    }

    #[test]
    fn a_segment_is_decoded_from_its_own_start_and_plays_from_there() {
        let bytes = ramp_wav(20);
        let seg = AudioEngine::decode_music_segment(bytes.clone(), true, 10_000.0, 2_000.0, &|| false).expect("segment");
        assert!((seg.duration_ms() - 2_000.0).abs() < 200.0, "about 2 s decoded, got {}", seg.duration_ms());
        assert!((seg.starts_at_ms() - 10_000.0).abs() < 250.0, "starts near 10 s, got {}", seg.starts_at_ms());
        // The audio really is from there: the ramp's value at the first frame says which millisecond it is.
        let first = seg.buffer.frame(0).0;
        // (the buffer is the decoded file, before any volume)
        let first_ms = ramp_ms(first * crate::mixer::GLOBAL_TRACK_VOLUME_ADJUST);
        assert!((first_ms - seg.starts_at_ms()).abs() < 1.0, "first frame is at {first_ms} ms, said {}", seg.starts_at_ms());
        // A stop request ends the decode.
        assert!(AudioEngine::decode_music_segment(bytes.clone(), true, 0.0, 2_000.0, &|| true).is_err());
        // The whole track still loads as before.
        let (engine, _dev) = AudioEngine::new_fake(AudioConfig::default(), fake_cfg(0));
        let info = engine.load_music(bytes).expect("loads");
        assert!((info.duration_ms - 20_000.0).abs() < 1.0);
    }

    /// The player loader's play is decoded while the menu preview keeps playing on the same engine
    /// (lazer: `PlayerLoader.prepareNewPlayer` loads the player beside the filtered preview track):
    /// decoding alone must not touch what is playing; installing later takes over, paused at 0.
    #[test]
    fn a_streamed_decode_installs_later_without_disturbing_the_engine() {
        let (engine, _dev) = AudioEngine::new_fake(AudioConfig::default(), fake_cfg(0));
        engine.load_music(sine_wav(44_100, 440.0, 30)).expect("preview loads");
        engine.play();
        let music = engine.decode_music_streaming(sine_wav(44_100, 880.0, 20), 5_000.0).expect("streamed decode");
        assert!(music.duration_ms() > 0.0, "a length is decoded, got {}", music.duration_ms());
        // Decoding alone changed nothing: the preview is still the music on the engine, still playing.
        assert!(engine.is_playing(), "the preview keeps playing");
        let progress = engine.music_progress().expect("the preview is still installed");
        assert!((progress.duration_ms - 30_000.0).abs() < 1.0, "still the 30 s preview, got {}", progress.duration_ms);
        // Installing (the loader suspends) takes over, paused at the segment's start.
        engine.install_music(music).expect("installs");
        assert!(!engine.is_playing(), "installed paused, as load_music_streaming leaves it");
        let deadline = std::time::Instant::now() + Duration::from_secs(5);
        loop {
            let p = engine.music_progress().expect("the new track is installed");
            if p.complete {
                assert!((p.duration_ms - 20_000.0).abs() < 1.0, "the whole 20 s track, got {}", p.duration_ms);
                break;
            }
            assert!(std::time::Instant::now() < deadline, "the streamed decode finishes");
            std::thread::sleep(Duration::from_millis(20));
        }
    }

    /// Frequency of a signal from its rising zero crossings (left channel of interleaved stereo).
    fn measure_hz(buf: &[f32], sample_rate: u32) -> f64 {
        let l: Vec<f32> = buf.chunks_exact(2).map(|f| f[0]).collect();
        let mut crossings = Vec::new();
        for i in 1..l.len() {
            if l[i - 1] < 0.0 && l[i] >= 0.0 {
                crossings.push(i as f64 - 1.0 + f64::from(-l[i - 1] / (l[i] - l[i - 1])));
            }
        }
        let n = crossings.len();
        assert!(n > 10, "too few crossings: {n}");
        (n - 1) as f64 * f64::from(sample_rate) / (crossings[n - 1] - crossings[0])
    }

    fn pitch_case(rate: f64, mode: SpeedMode, expect_hz: f64) {
        let (engine, mut dev) = AudioEngine::new_fake(
            AudioConfig {
                speed_mode: mode,
                ..AudioConfig::default()
            },
            fake_cfg(15),
        );
        engine.load_music(sine_wav(44_100, 1000.0, 20)).unwrap();
        let clock = engine.clock();
        engine.set_rate(rate);
        engine.seek(0.0);
        engine.play();
        let mut heard = Vec::new();
        for cb in 0..1000 {
            let b = dev.step();
            if cb >= 100 {
                heard.extend_from_slice(&b);
            }
        }
        let hz = measure_hz(&heard, 48_000);
        assert!(
            (hz / expect_hz - 1.0).abs() < 0.01,
            "{mode:?} rate {rate}: sine came out at {hz} Hz instead of {expect_hz} Hz"
        );
        let want = 10_000.0 * rate; // 10 s of real time
        assert!(
            (clock.now_ms() - want).abs() < CLOCK_BOUND_MS,
            "{mode:?} rate {rate}: clock {} vs {want}",
            clock.now_ms()
        );
    }

    #[test]
    fn preserve_pitch_keeps_sine_frequency_at_0_75() {
        pitch_case(0.75, SpeedMode::PreservePitch, 1000.0);
    }

    #[test]
    fn preserve_pitch_keeps_sine_frequency_at_1_5() {
        pitch_case(1.5, SpeedMode::PreservePitch, 1000.0);
    }

    #[test]
    fn resample_mode_still_shifts_pitch() {
        pitch_case(1.5, SpeedMode::Resample, 1500.0);
    }

    #[test]
    fn pitch_shifted_mode_gives_the_pitch_at_any_speed_and_the_chosen_clock() {
        // lazer's Nightcore: pitch 1.5 at speeds 1.2 and 1.8, Daycore: pitch 0.75 at 0.6
        pitch_case(1.2, SpeedMode::pitch_shifted(1.5), 1500.0);
        pitch_case(1.8, SpeedMode::pitch_shifted(1.5), 1500.0);
        pitch_case(0.6, SpeedMode::pitch_shifted(0.75), 750.0);
    }

    #[test]
    fn preserve_pitch_is_the_default() {
        assert_eq!(AudioConfig::default().speed_mode, SpeedMode::PreservePitch);
    }

    #[test]
    fn ten_simulated_minutes_at_rate_1_5_track_rate_times_real_time() {
        // 11.025 kHz music (also exercises 11.025 -> 48 kHz conversion), 15.2 minutes long.
        let (engine, mut dev) = AudioEngine::new_fake(AudioConfig::default(), fake_cfg(15));
        engine.load_music(rich_wav(11_025, 912)).unwrap();
        let clock = engine.clock();
        engine.set_rate(1.5);
        engine.seek(0.0);
        engine.play();
        let mut buf = vec![0.0f32; 960];
        let (mut max_err, mut prev) = (0.0f64, f64::NEG_INFINITY);
        for cb in 0..60_000u64 {
            let t0 = dev.time_ns();
            dev.pull_into(&mut buf);
            for sub in 1..=5u64 {
                let t = t0 + 2_000_000 * sub;
                dev.set_time_ns(t);
                let now = clock.now_ms();
                assert!(now >= prev, "clock went backwards at cb {cb}: {prev} -> {now}");
                prev = now;
                if cb >= 20 {
                    max_err = max_err.max((now - 1.5 * (t as f64 / 1e6)).abs());
                }
            }
        }
        eprintln!("10 min @1.5: max |clock - rate*t| = {max_err:.3} ms");
        assert!(
            max_err < CLOCK_BOUND_MS,
            "clock strayed {max_err} ms from rate * real time"
        );
        assert!((clock.now_ms() - 900_000.0).abs() < CLOCK_BOUND_MS);
    }

    #[test]
    fn clock_matches_the_music_really_heard_for_any_buffer_size() {
        for bf in [128u32, 441, 1056] {
            for rate in [0.75, 1.5, 2.0] {
                let delay_ms = 20u64;
                let (engine, mut dev) = AudioEngine::new_fake(
                    AudioConfig::default(),
                    FakeDeviceConfig {
                        buffer_frames: bf,
                        ..fake_cfg(delay_ms)
                    },
                );
                engine.load_music(ramp_wav(60)).unwrap();
                let clock = engine.clock();
                engine.set_rate(rate);
                engine.seek(0.0);
                engine.play();
                let mut out_l: Vec<f32> = Vec::new();
                let mut buf = vec![0.0f32; bf as usize * 2];
                let step_ns = u64::from(bf) * 1_000_000_000 / 48_000;
                let mut max = 0.0f64;
                for cb in 0..400u64 {
                    let t0 = dev.time_ns();
                    dev.pull_into(&mut buf);
                    out_l.extend(buf.chunks_exact(2).map(|f| f[0]));
                    for sub in 1..=5u64 {
                        let t = t0 + step_ns * sub / 5;
                        dev.set_time_ns(t);
                        // The output frame at the speakers at `t` was written `delay` earlier;
                        // its ramp value is the music position being heard.
                        let heard_ns = t as i64 - (delay_ms * 1_000_000) as i64;
                        if cb < 30 || heard_ns < 0 {
                            continue;
                        }
                        let o = (heard_ns as f64 * 48_000.0 / 1e9).floor() as usize;
                        max = max.max((clock.now_ms() - ramp_ms(out_l[o])).abs());
                    }
                }
                eprintln!("HEARD buffer {bf} rate {rate}: max |clock - heard| = {max:.3} ms");
                assert!(
                    max < HEARD_BOUND_MS,
                    "buffer {bf} rate {rate}: clock {max} ms away from the heard music"
                );
            }
        }
    }

    #[test]
    fn rate_changes_while_playing_never_move_the_clock_backwards_or_click() {
        let (engine, mut dev) = AudioEngine::new_fake(AudioConfig::default(), fake_cfg(15));
        engine.load_music(sine_wav(44_100, 440.0, 60)).unwrap();
        let clock = engine.clock();
        engine.seek(1_000.0);
        engine.play();

        let rates = [1.0, 1.5, 0.75, 2.0, 1.0, 3.0, 0.5, 1.0, 1.25, 0.25, 1.0];
        let mut buf = vec![0.0f32; 960];
        let mut prev = clock.now_ms();
        let mut prev_sample = 0.0f32;
        let mut max_jump = 0.0f32;
        let mut max_clock_jump = 0.0f64;
        for (i, &rate) in rates.iter().enumerate() {
            let before = clock.now_ms();
            engine.set_rate(rate);
            let after = clock.now_ms();
            // set_rate takes no time in the fake device: the clock must not jump.
            assert!((after - before).abs() < 1e-6, "set_rate({rate}) jumped the clock");
            for cb in 0..60u64 {
                let t0 = dev.time_ns();
                dev.pull_into(&mut buf);
                if i > 0 || cb > 5 {
                    for f in buf.chunks_exact(2) {
                        max_jump = max_jump.max((f[0] - prev_sample).abs());
                        prev_sample = f[0];
                    }
                } else {
                    prev_sample = buf[buf.len() - 2];
                }
                for sub in 1..=10u64 {
                    dev.set_time_ns(t0 + 1_000_000 * sub);
                    let now = clock.now_ms();
                    assert!(now >= prev, "clock went backwards at rate {rate}: {prev} -> {now}");
                    max_clock_jump = max_clock_jump.max(now - prev);
                    prev = now;
                }
            }
        }
        // A 440 Hz sine at amplitude 0.5 moves at most 0.029 per frame; a click would be far larger.
        assert!(max_jump < 0.1, "audible discontinuity: {max_jump}");
        // Fastest legal step in 1 ms of real time: 3.0 ms (plus PLL steering slack).
        assert!(max_clock_jump < 3.0 * 1.2, "clock jumped {max_clock_jump} ms in 1 ms");
    }

    #[test]
    fn preserve_pitch_seek_lands_exactly_and_plays_from_there() {
        let (engine, mut dev) = AudioEngine::new_fake(AudioConfig::default(), fake_cfg(0));
        engine.load_music(ramp_wav(60)).unwrap();
        let clock = engine.clock();
        engine.set_rate(1.5);
        engine.seek(0.0);
        engine.play();
        for _ in 0..100 {
            dev.step();
        }
        assert!(clock.now_ms() > 1_000.0);

        engine.seek(20_000.5);
        assert!((clock.now_ms() - 20_000.5).abs() < 1e-9);
        let first = dev.step();
        // No stale audio from before the seek: the first frame is the music at the seek position.
        assert!(
            (ramp_ms(first[0]) - 20_000.5).abs() < 0.1,
            "first frame after seek is from {} ms",
            ramp_ms(first[0])
        );
        assert!((clock.now_ms() - (20_000.5 + 15.0)).abs() < 2.5, "{}", clock.now_ms());

        engine.seek(100.0);
        assert!((clock.now_ms() - 100.0).abs() < 1e-9);
        dev.step();
        let heard = dev.step();
        assert!(ramp_ms(heard[0]) > 100.0 && ramp_ms(heard[0]) < 140.0);
    }

    #[test]
    fn preserve_pitch_rate_1_equals_resample_mode_sample_for_sample() {
        let run = |mode: SpeedMode| -> Vec<f32> {
            let (engine, mut dev) = AudioEngine::new_fake(
                AudioConfig {
                    speed_mode: mode,
                    ..AudioConfig::default()
                },
                fake_cfg(12),
            );
            engine.load_music(rich_wav(44_100, 10)).unwrap();
            engine.seek(500.0);
            engine.play();
            let mut all = Vec::new();
            for cb in 0..400 {
                if cb == 150 {
                    engine.seek(3_000.25);
                }
                all.extend_from_slice(&dev.step());
            }
            all
        };
        let a = run(SpeedMode::Resample);
        let b = run(SpeedMode::PreservePitch);
        assert_eq!(a.len(), b.len());
        assert!(a.iter().any(|&s| s.abs() > 0.1), "test music must be audible");
        let first_diff = a.iter().zip(&b).position(|(x, y)| x.to_bits() != y.to_bits());
        assert_eq!(first_diff, None, "outputs differ at sample {first_diff:?}");
    }

    #[test]
    fn preserve_pitch_negative_lead_in_and_past_the_end() {
        let (engine, mut dev) = AudioEngine::new_fake(AudioConfig::default(), fake_cfg(20));
        let frames = vec![(0.5f32, 0.5f32); 48_000]; // 1 s of constant 0.5
        engine.load_music(make_wav_f32_stereo(48_000, &frames)).unwrap();
        let clock = engine.clock();
        engine.set_rate(1.5);
        engine.seek(-1_000.0);
        engine.play();
        // Music time 0 is heard after 1000/1.5 = 666.7 ms; it leaves the callback 20 ms earlier.
        let mut first_nonzero = None;
        let mut last = Vec::new();
        for cb in 0..200u32 {
            last = dev.step();
            if first_nonzero.is_none() && last.iter().any(|&s| s.abs() > 1e-4) {
                first_nonzero = Some(cb);
            }
        }
        let cb = first_nonzero.expect("music never started");
        assert!((63..=65).contains(&cb), "music started in callback {cb}");
        // 2000 ms real time = 3000 ms of music; the music (1000 ms) ended long ago.
        assert!((clock.now_ms() - (-1_000.0 + 3_000.0)).abs() < CLOCK_BOUND_MS);
        assert!(last.iter().all(|&s| s == 0.0), "audio past the end must be silent");
    }

    // ---- Beats against the clock (click test) ---------------------------------

    /// Silence with a 5-sample click centred exactly on every 250 ms (44.1 kHz).
    fn click_wav(seconds: u32, period: usize) -> Vec<u8> {
        let mut frames = vec![(0.0f32, 0.0f32); 44_100 * seconds as usize];
        let mut k = 1;
        while k * period + 3 < frames.len() {
            for j in 0..5 {
                frames[k * period - 2 + j] = (0.8, 0.8);
            }
            k += 1;
        }
        make_wav_f32_stereo(44_100, &frames)
    }

    /// Per-run click statistics: signed errors (ms, clock at the click minus its true
    /// map time), clicks with no output peak, and extra peaks beyond one per click.
    struct ClickStats {
        errors: Vec<f64>,
        dropped: usize,
        doubled: usize,
    }

    impl ClickStats {
        fn mean(&self) -> f64 {
            self.errors.iter().sum::<f64>() / self.errors.len() as f64
        }
        fn spread(&self) -> f64 {
            let m = self.mean();
            (self.errors.iter().map(|e| (e - m).powi(2)).sum::<f64>() / self.errors.len() as f64)
                .sqrt()
        }
        fn worst(&self) -> f64 {
            self.errors.iter().fold(0.0f64, |a, &e| a.max(e.abs()))
        }
    }

    fn click_run(
        rate: f64,
        buffer_frames: u32,
        delay_ms: u64,
        music_secs: f64,
        period: usize,
    ) -> ClickStats {
        let pms = period as f64 / 44.1;
        let (engine, mut dev) = AudioEngine::new_fake(
            AudioConfig::default(),
            FakeDeviceConfig {
                buffer_frames,
                ..fake_cfg(delay_ms)
            },
        );
        engine.load_music(click_wav(25, period)).unwrap();
        let clock = engine.clock();
        engine.set_rate(rate);
        engine.seek(0.0);
        engine.play();

        let step_ns = u64::from(buffer_frames) * 1_000_000_000 / 48_000;
        let callbacks = (music_secs / rate * 1e9 / step_ns as f64) as u64;
        let mut buf = vec![0.0f32; buffer_frames as usize * 2];
        let mut out_l: Vec<f32> = Vec::new();
        // (time ns, clock ms) readings, 4 per callback.
        let mut table: Vec<(f64, f64)> = Vec::new();
        for _ in 0..callbacks {
            let t0 = dev.time_ns();
            dev.pull_into(&mut buf);
            out_l.extend(buf.chunks_exact(2).map(|f| f[0]));
            for sub in 1..=4u64 {
                let t = t0 + step_ns * sub / 4;
                dev.set_time_ns(t);
                table.push((t as f64, clock.now_ms()));
            }
        }
        let clock_at = |t_ns: f64| -> Option<f64> {
            let i = table.partition_point(|&(t, _)| t <= t_ns);
            if i == 0 || i >= table.len() {
                return None;
            }
            let (ta, ca) = table[i - 1];
            let (tb, cb) = table[i];
            Some(ca + (cb - ca) * (t_ns - ta) / (tb - ta))
        };

        // 1 ms boxcar energy, then local maxima over +/- 10 ms.
        let n = out_l.len();
        let mut pre = vec![0.0f64; n + 1];
        for i in 0..n {
            pre[i + 1] = pre[i] + f64::from(out_l[i]).powi(2);
        }
        let w = 48usize;
        let sm = |i: usize| pre[(i + w).min(n)] - pre[i];
        // Each click group: (energy centroid in output frames over +/- 15 ms, extra
        // echoes >= 20 % of the main peak's energy and >= 2 ms from it).
        let mut peaks: Vec<(f64, usize)> = Vec::new();
        let mut i = 0;
        while i + 480 < n {
            let e = sm(i);
            if e > 0.05 {
                let lo = i.saturating_sub(480);
                let hi = (i + 480).min(n - w);
                if (lo..=hi).all(|j| sm(j) <= e) {
                    let (from, to) = (i.saturating_sub(1920), (i + 1920).min(n));
                    let (mut num, mut den) = (0.0, 0.0);
                    for (j, &x) in out_l.iter().enumerate().take(to).skip(from) {
                        let v = f64::from(x).powi(2);
                        num += v * (j as f64 + 0.5);
                        den += v;
                    }
                    let mut echoes = 0;
                    for j in from..to.saturating_sub(w) {
                        let a = j.saturating_sub(96);
                        let b = (j + 96).min(n - w);
                        if sm(j) >= 0.2 * e && (a..=b).all(|q| sm(q) <= sm(j)) && j.abs_diff(i) >= 96
                        {
                            echoes += 1;
                        }
                    }
                    peaks.push((num / den, echoes));
                    i += 480;
                    continue;
                }
            }
            i += 1;
        }

        // Match peaks to true clicks (every 250 ms of map time) by the clock reading.
        let mut stats = ClickStats {
            errors: Vec::new(),
            dropped: 0,
            doubled: 0,
        };
        let mut per_click: std::collections::BTreeMap<i64, Vec<f64>> = Default::default();
        let mut extra_echoes: std::collections::BTreeMap<i64, usize> = Default::default();
        for &(pos, echoes) in &peaks {
            let t_ns = pos / 48_000.0 * 1e9 + delay_ms as f64 * 1e6;
            let Some(map_ms) = clock_at(t_ns) else { continue };
            let k = (map_ms / pms).round() as i64;
                        per_click.entry(k).or_default().push(map_ms - pms * k as f64);
            *extra_echoes.entry(k).or_default() += echoes;
        }
        // Clicks fully inside the measured window (skip the first second and the tail).
        let first = (1500.0 / pms) as i64 + 1;
        let last = ((music_secs * 1000.0 - 1000.0) / pms) as i64;
        for k in first..=last {
            match per_click.get(&k) {
                None => stats.dropped += 1,
                Some(v) => {
                    if v.len() > 1 || extra_echoes[&k] > 0 {
                        stats.doubled += 1;
                    }
                    stats.errors.push(v[0]);
                }
            }
        }
        stats
    }

    /// Beats against the clock. Music is silence with 5-sample clicks; every output
    /// click group's energy centre is turned into map time through the clock reading at
    /// the moment it reaches the speakers (output delay included) and compared with the
    /// click's true map time. The clock follows the stretcher's `straight_position`,
    /// where sharp hits are passed through exactly. Measured over 5 setups (buffers
    /// 128..1056, click periods 226-250 ms, 265 clicks per rate): mean range / spread /
    /// worst (ms), clicks lost / doubled:
    ///   0.5: -0.04..-0.03 / 0.00 / 0.04    0 / 0
    ///   0.75: -0.01 / 0.00 / 0.02          0 / 0
    ///   1.0: +0.01 / 0.00 / 0.01           0 / 0
    ///   1.25: +0.03..+0.04 / 0.01 / 0.05   0 / 0
    ///   1.5: +0.05 / 0.01 / 0.07           0 / 0
    ///   2.0: +0.10..+0.11 / 0.02 / 0.13    0 / 0
    /// Any lost or doubled click, or a click more than 0.5 ms off, fails the test.
    #[test]
    fn beats_line_up_with_the_clock() {
        let setups = [
            (480u32, 11_025usize),
            (480, 10_465),
            (441, 10_000),
            (1056, 9_871),
            (128, 10_465),
        ];
        for rate in [0.5, 0.75, 1.0, 1.25, 1.5, 2.0] {
            let (mut means, mut spread, mut worst) = (Vec::new(), 0.0f64, 0.0f64);
            let (mut dropped, mut doubled, mut total) = (0, 0, 0);
            for (bf, period) in setups {
                let st = click_run(rate, bf, 20, 15.0, period);
                means.push(st.mean());
                spread = spread.max(st.spread());
                worst = worst.max(st.worst());
                dropped += st.dropped;
                doubled += st.doubled;
                total += st.errors.len() + st.dropped;
            }
            let lo = means.iter().copied().fold(f64::INFINITY, f64::min);
            let hi = means.iter().copied().fold(f64::NEG_INFINITY, f64::max);
            eprintln!(
                "BEATS rate {rate}: mean {lo:+.2}..{hi:+.2} ms, spread {spread:.2}, worst {worst:.2},                  dropped {dropped}, doubled {doubled} of {total} clicks"
            );
            assert_eq!(dropped, 0, "rate {rate}: clicks lost");
            assert_eq!(doubled, 0, "rate {rate}: clicks doubled");
            assert!(worst < 0.5, "rate {rate}: worst click {worst} ms off");
            assert!(lo > -0.5 && hi < 0.5, "rate {rate}: mean error {lo}..{hi} ms");
            if rate == 1.0 {
                assert!(worst < 0.05, "rate 1.0 must be exact, got {worst} ms");
            }
        }
    }

    #[test]
    fn config_defaults_and_exclusive_validation() {
        let def = AudioConfig::default();
        assert!(!def.exclusive, "exclusive mode must be off by default");
        assert_eq!(def.backend, BackendPreference::Auto);

        // Requesting exclusive + a non-Auto backend must fail loudly rather than falling back.
        let bad = AudioEngine::new(AudioConfig {
            exclusive: true,
            backend: BackendPreference::Cpal,
            ..AudioConfig::default()
        });
        assert!(matches!(bad, Err(AudioError::ExclusiveMode(_))));
    }

    #[test]
    fn stats_report_output_path_period_and_stream_error_slot() {
        let (engine, mut dev) = AudioEngine::new_fake(
            AudioConfig::default(),
            FakeDeviceConfig {
                sample_rate: 48_000,
                channels: 2,
                buffer_frames: 128,
                output_delay: Duration::from_micros(2667),
            },
        );
        dev.step();
        let st = engine.stats();
        assert_eq!(st.output_path, OutputPath::Fake);
        assert_eq!(st.fallback_reason, None);
        assert_eq!(st.period_frames, 128);
        assert!((st.period_ms - (128.0 / 48.0)).abs() < 1e-6);
        assert_eq!(st.buffer_frames, 128);
        assert!(engine.stream_error().is_none());
        assert!(st.stream_error.is_none());

        // Verify StreamErrorSlot latches the first fatal error cleanly.
        let slot = StreamErrorSlot::new();
        assert!(slot.get().is_none());
        slot.set(StreamError::DeviceLost);
        slot.set(StreamError::DefaultDeviceChanged);
        assert_eq!(slot.get(), Some(StreamError::DeviceLost));
    }

    #[test]
    fn reopen_callback_between_commands_never_jumps_clock_backwards() {
        let (engine, mut dev) = AudioEngine::new_fake(AudioConfig::default(), fake_cfg(10));
        engine.load_music(ramp_wav(30)).unwrap();
        engine.seek(5_000.0);
        engine.play();
        for _ in 0..50 {
            dev.step();
        }
        let clock = engine.clock();
        let before = clock.now_ms();
        assert!(before > 5_400.0);

        dev.fail(StreamError::DeviceLost);
        let mut dev2 = engine.reopen_fake(fake_cfg(10)).unwrap();
        // Even if a callback wakes up after only the first command from `install`,
        // the clock must never jump backwards or return 0.
        let (mut one_tx, one_rx) = RingBuffer::new(16);
        let (g_tx, _g_rx) = RingBuffer::new(16);
        let first_cmd = dev2.mixer_mut().pop_one_cmd().expect("install pushed at least one cmd");
        one_tx.push(first_cmd).unwrap();
        let mut probe_mixer = engine.shared.mixer(one_rx, g_tx, 48_000, 2, &engine.cfg, false);
        let mut buf = vec![0.0f32; 480 * 2];
        probe_mixer.render(&mut buf, Duration::from_millis(10));
        let mid = clock.now_ms();
        assert!(
            mid >= before,
            "callback after first install command jumped clock backwards: {before} -> {mid}"
        );
    }

    #[test]
    fn reopen_keeps_clock_advancing_during_slow_open_and_early_callbacks() {
        let (engine, mut dev) = AudioEngine::new_fake(AudioConfig::default(), fake_cfg(10));
        engine.load_music(ramp_wav(60)).unwrap();
        engine.set_rate(1.5);
        engine.seek(5_000.0);
        engine.play();
        for _ in 0..50 {
            dev.step();
        }
        let clock = engine.clock();
        let before = clock.now_ms();
        assert!((before - 5_750.0).abs() < 3.0, "setup: {before}");

        dev.fail(StreamError::DeviceLost);
        let mut prev = before;
        let mut during_samples = Vec::new();
        // Simulate a 200 ms `open_stream` during which the new device already fires callbacks
        // before `install` pushes `Cmd::Restore`.
        let mut dev2 = engine
            .reopen_fake_with(fake_cfg(10), |new_dev| {
                for _ in 0..20 {
                    // Each step advances 10 ms and fires an early callback at epoch 0.
                    new_dev.step();
                    let t = clock.now_ms();
                    assert!(
                        t >= prev,
                        "clock went backwards during slow reopen: {prev} -> {t}"
                    );
                    prev = t;
                    during_samples.push(t);
                }
            })
            .unwrap();

        // Clock must have advanced by ~200 ms * 1.5 = 300 ms during the slow open (not frozen!).
        let after = clock.now_ms();
        assert!(after >= prev, "clock jumped backwards right after install: {prev} -> {after}");
        let expected = before + 200.0 * 1.5;
        assert!(
            (after - expected).abs() < 3.0,
            "clock froze or drifted during 200 ms slow reopen: expected ~{expected}, got {after}"
        );
        // Subsequent callbacks after install must stay monotonic and advance cleanly.
        for _ in 0..20 {
            dev2.step();
            let t = clock.now_ms();
            assert!(t >= prev, "clock went backwards after reopen: {prev} -> {t}");
            prev = t;
        }
        assert!((prev - (expected + 200.0 * 1.5)).abs() < 3.0);
    }

    #[test]
    fn full_command_queue_does_not_desync_control_state_from_mixer() {
        let (engine, mut dev) = AudioEngine::new_fake(AudioConfig::default(), fake_cfg(0));
        let wav = make_wav_f32_stereo(48_000, &[(0.5, 0.5); 48_000]);
        engine.load_music(wav.clone()).unwrap();
        engine.seek(1_000.0);
        engine.play();
        for _ in 0..10 {
            dev.step();
        }
        let clock = engine.clock();
        let pos_before = clock.now_ms();
        assert!((pos_before - 1_100.0).abs() < 1.0);
        assert!(engine.is_playing());
        assert_eq!(engine.dropped_commands(), 0);

        // Fill the 1024-slot command queue without stepping the device.
        for _ in 0..CMD_QUEUE_CAPACITY {
            engine.try_set_rate(1.0).unwrap();
        }

        // Now every transport / load call sees a full queue and must NOT mutate control state.
        let load_res = engine.load_music(wav);
        assert!(matches!(load_res, Err(AudioError::CommandQueueFull)));
        assert!(
            engine.is_playing(),
            "failed load_music must not flip is_playing() to false"
        );
        assert!(
            (clock.now_ms() - pos_before).abs() < 1e-6,
            "failed load_music must not reset clock: expected {pos_before}, got {}",
            clock.now_ms()
        );

        assert!(matches!(engine.try_pause(), Err(AudioError::CommandQueueFull)));
        engine.pause();
        assert!(engine.is_playing(), "pause on full queue must not flip is_playing()");

        assert!(matches!(engine.try_seek(99_000.0), Err(AudioError::CommandQueueFull)));
        engine.seek(99_000.0);
        assert!(
            (clock.now_ms() - pos_before).abs() < 1e-6,
            "seek on full queue must not move clock: got {}",
            clock.now_ms()
        );

        assert!(matches!(engine.try_set_rate(2.0), Err(AudioError::CommandQueueFull)));
        engine.set_rate(2.0);
        dev.advance_time(Duration::from_millis(100));
        // Rate must still be 1.0 (+100 ms), NOT 2.0 (+200 ms).
        assert!(
            (clock.now_ms() - (pos_before + 100.0)).abs() < 1.0,
            "set_rate on full queue mutated rate: got {}",
            clock.now_ms()
        );
        assert!(engine.dropped_commands() >= 7);

        // Drain the queue and verify mixer & control epochs are still in sync.
        dev.step();
        let ctrl_epoch = engine.shared.clock.ctrl_slot.read().epoch;
        let audio_epoch = engine.shared.clock.audio_slot.read().epoch;
        assert_eq!(
            ctrl_epoch, audio_epoch,
            "control and audio epochs diverged after full queue: {ctrl_epoch} vs {audio_epoch}"
        );

        // Also check `play` / `try_play` when paused and the queue is full.
        engine.pause();
        dev.step();
        assert!(!engine.is_playing());
        for _ in 0..CMD_QUEUE_CAPACITY {
            engine.try_set_rate(1.0).unwrap();
        }
        assert!(matches!(engine.try_play(), Err(AudioError::CommandQueueFull)));
        engine.play();
        assert!(!engine.is_playing(), "play on full queue must not flip is_playing()");
    }

    fn fake_open_with_devices(
        cfg: &AudioConfig,
        sh: &Shared,
        present: &[(&str, &str)],
        fail_id: Option<&str>,
    ) -> Result<(FakeAudioDevice, Streams), AudioError> {
        let (_time, time_ns) = TimeSource::fake();
        let dev_cfg = fake_cfg(0);
        if let Some(id) = cfg.device_id.as_deref() {
            if fail_id == Some(id) {
                return Err(AudioError::Device(format!("device failed to open: {id}")));
            }
            if let Some((_, name)) = present.iter().find(|(dev_id, _)| *dev_id == id) {
                let (dev, mut info, cmd_tx, garbage_rx) =
                    AudioEngine::fake_stream(cfg, sh, &time_ns, &dev_cfg);
                info.device_name = (*name).to_string();
                return Ok((dev, (OutputBackend::Fake, info, cmd_tx, garbage_rx)));
            }
        }
        let (dev, mut info, cmd_tx, garbage_rx) =
            AudioEngine::fake_stream(cfg, sh, &time_ns, &dev_cfg);
        info.device_name = "Default".to_string();
        Ok((dev, (OutputBackend::Fake, info, cmd_tx, garbage_rx)))
    }

    #[test]
    fn saved_device_present_opens_it_and_plays_audio() {
        let dev_slot = Arc::new(Mutex::new(None));
        let dev_slot2 = Arc::clone(&dev_slot);
        let engine = AudioEngine::new_with(
            AudioConfig { device_id: Some("dev-a".into()), ..AudioConfig::default() },
            |cfg, sh| {
                let (dev, streams) = fake_open_with_devices(cfg, sh, &[("dev-a", "Headset A")], None)?;
                *dev_slot2.lock().unwrap() = Some(dev);
                Ok(streams)
            },
        )
        .expect("saved device opens");
        assert_eq!(engine.stats().device_name, "Headset A");
        let mut dev = dev_slot.lock().unwrap().take().unwrap();
        engine.load_music(sine_wav(48_000, 440.0, 1)).unwrap();
        engine.play();
        let frames = dev.step();
        assert!(frames.iter().any(|&s| s.abs() > 1e-4));
    }

    #[test]
    fn saved_device_missing_opens_default() {
        let engine = AudioEngine::new_with(
            AudioConfig { device_id: Some("missing-id".into()), ..AudioConfig::default() },
            |cfg, sh| fake_open_with_devices(cfg, sh, &[("dev-a", "Headset A")], None).map(|(_, s)| s),
        )
        .expect("missing device falls back to default");
        assert_eq!(engine.stats().device_name, "Default");
    }

    #[test]
    fn saved_device_fails_to_open_falls_back_to_default_with_audio() {
        let dev_slot = Arc::new(Mutex::new(None));
        let dev_slot2 = Arc::clone(&dev_slot);
        let seen_ids = Arc::new(Mutex::new(Vec::new()));
        let seen_ids2 = Arc::clone(&seen_ids);
        let engine = AudioEngine::new_with(
            AudioConfig { device_id: Some("broken-id".into()), ..AudioConfig::default() },
            |cfg, sh| {
                seen_ids2.lock().unwrap().push(cfg.device_id.clone());
                let (dev, streams) = fake_open_with_devices(
                    cfg,
                    sh,
                    &[("broken-id", "Broken Headset")],
                    Some("broken-id"),
                )?;
                *dev_slot2.lock().unwrap() = Some(dev);
                Ok(streams)
            },
        )
        .expect("failing saved device falls back to default");
        assert_eq!(*seen_ids.lock().unwrap(), vec![Some("broken-id".into()), None]);
        assert_eq!(engine.stats().device_name, "Default");
        let mut dev = dev_slot.lock().unwrap().take().unwrap();
        engine.load_music(sine_wav(48_000, 440.0, 1)).unwrap();
        engine.play();
        let frames = dev.step();
        assert!(frames.iter().any(|&s| s.abs() > 1e-4));
    }

    #[test]
    fn no_saved_device_uses_identical_default_config() {
        let def = AudioConfig::default();
        assert!(def.device_id.is_none());
        let seen = Arc::new(Mutex::new(Vec::new()));
        let seen2 = Arc::clone(&seen);
        let engine = AudioEngine::new_with(def, |cfg, sh| {
            seen2.lock().unwrap().push((cfg.device_id.clone(), cfg.exclusive, cfg.raw_mode, cfg.backend));
            fake_open_with_devices(cfg, sh, &[("dev-a", "Headset A")], None).map(|(_, s)| s)
        })
        .expect("default opens");
        assert_eq!(
            *seen.lock().unwrap(),
            vec![(None, false, true, BackendPreference::Auto)]
        );
        assert_eq!(engine.stats().device_name, "Default");
    }
}
