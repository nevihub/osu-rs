//! Low-latency sound output and audio-driven game clock for `osu-rs`.
//!
//! In a rhythm game the sound card is the master clock: the audio callback
//! renders music and hit sounds lock-free, tracks exact sample progress, and
//! publishes interpolation anchors via a wait-free seqlock so [`Clock::now_ms`]
//! is smooth at 1000+ Hz, strictly monotonic while playing (except on `seek`),
//! and accounts for device output delay.
#[cfg(test)]
pub(crate) fn manifest_dir() -> std::path::PathBuf {
    std::env::var_os("CARGO_MANIFEST_DIR").map_or_else(|| std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")), std::path::PathBuf::from)
}


mod backend;
mod clock;
pub mod fail;
mod filter;
mod decode;
mod latency;
mod hit_trace;
pub use hit_trace::{HitTrace, MixedHit};
mod levels;
mod mixer;
mod resample;
mod riff_fallback;
mod stats;
mod stream;
mod voices;
mod control;
mod create;
mod music;
mod reopen;
mod samples;
mod transport;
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
pub use crate::clock::{CallbackDuration, Clock};
pub use crate::decode::Bytes;
pub use crate::filter::{FILTER_Q, FILTER_SLOTS, MAX_LOWPASS_CUTOFF, MIN_HIGHPASS_CUTOFF};
pub use crate::levels::{FFT_SIZE, FREQUENCY_BINS, MusicLevels};
pub use crate::mixer::MAX_SAMPLES;
pub use crate::latency::{HitLatency, HitLatencyBuckets, HitStamps, LATENCY_BUCKET_NS, LATENCY_BUCKETS, PartStats, Percentile, qpc_freq, qpc_now};
pub use crate::resample::SpeedMode;
pub use crate::samples::DecodedSample;
pub use crate::samples::PreparedUiSample;
pub use crate::stats::AudioStats;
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
use crate::decode::{ProbeInfo, decode_sample_bytes, resample_stereo_offline};
use crate::stream::{CHUNK_SHIFT, Loaded, MusicBuffer, Plan, WINDOW_SHIFT, WindowCfg, load_streaming, load_virtual, load_whole};
use crate::mixer::{
    CMD_QUEUE_CAPACITY, Cmd, GARBAGE_QUEUE_CAPACITY, Garbage, Mixer, SAMPLE_SLOTS,
    SampleBuffer,
};
use crate::resample::make_speed_processor;
use crate::voices::{
    LoopBank, TRIGGER_QUEUE_CAPACITY, Trigger, TriggerQueue, clean_balance, clean_ratio, clean_volume,
};
use crate::control::{ControlState, SampleSource, Shared, Streams, exclusive_refusal, next_epoch, open_stream};

/// Smallest wait between two automatic re-open attempts of [`AudioEngine::recover`].
const RECOVER_BACKOFF: Duration = Duration::from_millis(1000);

/// Minimum allowed playback rate: the slowest mod speed a play may use (0.25x) times the replay
/// player's slowest user playback rate (0.05x, lazer's `MasterGameplayClockContainer.UserPlaybackRate`).
pub const MIN_RATE: f64 = 0.0125;
/// Maximum allowed playback rate: the fastest mod speed a play may use (3x) times the replay
/// player's fastest user playback rate (2x, lazer's `MasterGameplayClockContainer.UserPlaybackRate`).
pub const MAX_RATE: f64 = 6.0;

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

pub(crate) type SampleIds = [AtomicU32; SAMPLE_SLOTS];

fn sample_is_loaded(ids: &SampleIds, id: SampleId) -> bool {
    id.0 != mixer::NOT_WATCHED && ids[id.slot()].load(Ordering::Acquire) == id.0
}

/// Handle to a looping sound started with [`AudioEngine::start_loop`]. Copy it
/// freely; after [`AudioEngine::stop_loop`] it goes stale and every call with it
/// does nothing.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LoopHandle {
    slot: u8,
    generation: u32,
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

#[cfg(test)]
mod tests;
#[cfg(test)]
mod voice_tests;
#[cfg(test)]
mod exclusive_tests;
