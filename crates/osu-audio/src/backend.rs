//! Output backends: real WASAPI/cpal device and device-free fake test driver.

use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use cpal::{BufferSize, FromSample, OutputCallbackInfo, SampleFormat, SizedSample, StreamConfig};

use crate::mixer::Mixer;
use crate::{AudioConfig, AudioError};

/// Metadata about an opened output stream.
pub(crate) struct OpenedDeviceInfo {
    pub device_name: String,
    pub sample_rate: u32,
    pub channels: u16,
    pub buffer_frames: u32,
}

/// Active output stream handle (real sound card or fake test driver).
pub(crate) enum OutputBackend {
    Real(#[allow(dead_code)] cpal::Stream),
    Fake,
}

fn select_host() -> cpal::Host {
    #[cfg(target_os = "windows")]
    {
        if let Ok(host) = cpal::host_from_id(cpal::HostId::Wasapi) {
            return host;
        }
    }
    cpal::default_host()
}

fn build_typed_stream<T>(
    device: &cpal::Device,
    config: StreamConfig,
    mut mixer: Mixer,
) -> Result<cpal::Stream, cpal::Error>
where
    T: SizedSample + FromSample<f32>,
{
    device.build_output_stream(
        config,
        move |out: &mut [T], info: &OutputCallbackInfo| {
            let ts = info.timestamp();
            let reported = ts.playback.duration_since(ts.callback);
            mixer.render(out, reported);
        },
        move |err| {
            // Non-fatal notices (e.g., RealtimeDenied, Xrun) are ignored; fatal
            // stream errors are logged without panicking the audio thread.
            eprintln!("osu-audio stream error: {err}");
        },
        None,
    )
}

/// Opens the default real output device (WASAPI shared mode on Windows) using
/// the configured buffer size or the smallest buffer the device accepts.
pub(crate) fn open_real_device<F>(
    cfg: &AudioConfig,
    make_mixer: F,
) -> Result<(OutputBackend, OpenedDeviceInfo), AudioError>
where
    F: Fn(u32, usize) -> Mixer,
{
    let host = select_host();
    let device = host
        .default_output_device()
        .ok_or(AudioError::NoOutputDevice)?;

    let device_name = device
        .description()
        .map(|d| d.name().to_string())
        .unwrap_or_else(|_| device.to_string());

    let supported = device
        .default_output_config()
        .map_err(|e| AudioError::Device(format!("failed to query default output config: {e}")))?;

    let sample_format = supported.sample_format();
    let sample_rate = supported.sample_rate();
    let channels = supported.channels();
    let supported_buf = *supported.buffer_size();

    let requested_buf = match cfg.buffer_frames {
        Some(frames) => BufferSize::Fixed(frames.max(1)),
        None => match supported_buf {
            cpal::SupportedBufferSize::Range { min, .. } => BufferSize::Fixed(min.max(1)),
            cpal::SupportedBufferSize::Unknown => BufferSize::Fixed(1),
        },
    };

    let mut attempts: Vec<BufferSize> = vec![requested_buf];
    if let cpal::SupportedBufferSize::Range { min, max } = supported_buf
        && let BufferSize::Fixed(req) = requested_buf
    {
        let clamped = BufferSize::Fixed(req.clamp(min.max(1), max.max(1)));
        if clamped != requested_buf {
            attempts.push(clamped);
        }
    }
    if requested_buf != BufferSize::Default {
        attempts.push(BufferSize::Default);
    }

    let mut last_err = None;
    let mut built_stream = None;
    let mut chosen_buf = BufferSize::Default;

    for buf_size in attempts {
        let mut config: StreamConfig = supported.config();
        config.buffer_size = buf_size;
        let mixer = make_mixer(sample_rate, usize::from(channels));

        let res = match sample_format {
            SampleFormat::F32 => build_typed_stream::<f32>(&device, config, mixer),
            SampleFormat::I16 => build_typed_stream::<i16>(&device, config, mixer),
            SampleFormat::I32 => build_typed_stream::<i32>(&device, config, mixer),
            SampleFormat::U16 => build_typed_stream::<u16>(&device, config, mixer),
            other => {
                return Err(AudioError::Device(format!(
                    "unsupported device sample format: {other}"
                )));
            }
        };

        match res {
            Ok(stream) => {
                built_stream = Some(stream);
                chosen_buf = buf_size;
                break;
            }
            Err(e) => {
                last_err = Some(e);
            }
        }
    }

    let stream = built_stream.ok_or_else(|| {
        AudioError::Device(format!(
            "failed to open output stream: {}",
            last_err
                .map(|e| e.to_string())
                .unwrap_or_else(|| "unknown error".into())
        ))
    })?;

    let actual_buffer_frames = stream.buffer_size().unwrap_or(match chosen_buf {
        BufferSize::Fixed(n) => n,
        BufferSize::Default => match supported_buf {
            cpal::SupportedBufferSize::Range { min, .. } => min,
            cpal::SupportedBufferSize::Unknown => 0,
        },
    });

    stream
        .play()
        .map_err(|e| AudioError::Device(format!("failed to start output stream: {e}")))?;

    Ok((
        OutputBackend::Real(stream),
        OpenedDeviceInfo {
            device_name,
            sample_rate,
            channels,
            buffer_frames: actual_buffer_frames,
        },
    ))
}

/// Configuration for the device-free fake audio device used in tests and benchmarks.
#[derive(Clone, Debug)]
pub struct FakeDeviceConfig {
    pub sample_rate: u32,
    pub channels: u16,
    pub buffer_frames: u32,
    pub output_delay: Duration,
}

impl Default for FakeDeviceConfig {
    fn default() -> Self {
        Self {
            sample_rate: 48_000,
            channels: 2,
            buffer_frames: 480,
            output_delay: Duration::from_millis(10),
        }
    }
}

/// Manual driver for the device-free fake audio backend.
///
/// Lets tests control the virtual monotonic clock and pull mixed audio buffers
/// directly from the real [`Mixer`] without touching any sound card.
pub struct FakeAudioDevice {
    mixer: Mixer,
    time_ns: Arc<AtomicU64>,
    sample_rate: u32,
    channels: usize,
    buffer_frames: u32,
    output_delay: Duration,
}

impl FakeAudioDevice {
    pub(crate) fn new(
        mixer: Mixer,
        time_ns: Arc<AtomicU64>,
        cfg: &FakeDeviceConfig,
    ) -> Self {
        Self {
            mixer,
            time_ns,
            sample_rate: cfg.sample_rate.max(1),
            channels: usize::from(cfg.channels.max(1)),
            buffer_frames: cfg.buffer_frames.max(1),
            output_delay: cfg.output_delay,
        }
    }

    /// Current virtual monotonic time in nanoseconds.
    pub fn time_ns(&self) -> u64 {
        self.time_ns.load(Ordering::Acquire)
    }

    /// Advances the virtual monotonic clock by `delta`.
    pub fn advance_time(&self, delta: Duration) {
        self.time_ns
            .fetch_add(delta.as_nanos() as u64, Ordering::AcqRel);
    }

    /// Sets the virtual monotonic clock to an exact nanosecond timestamp.
    pub fn set_time_ns(&self, ns: u64) {
        self.time_ns.store(ns, Ordering::Release);
    }

    /// Changes the reported output delay for subsequent callbacks.
    pub fn set_output_delay(&mut self, delay: Duration) {
        self.output_delay = delay;
    }

    /// Pulls one buffer of `out.len() / channels` frames at the current virtual time.
    /// Does not advance virtual time.
    pub fn pull_into(&mut self, out: &mut [f32]) {
        self.mixer.render(out, self.output_delay);
    }

    /// Pulls `frames` frames into a newly allocated buffer at the current virtual time.
    /// Does not advance virtual time.
    pub fn pull_frames(&mut self, frames: u32) -> Vec<f32> {
        let mut buf = vec![0.0f32; frames as usize * self.channels];
        self.mixer.render(&mut buf, self.output_delay);
        buf
    }

    /// Pulls one `buffer_frames` callback at the current virtual time, then
    /// advances virtual time by exact frame duration (`buffer_frames / sample_rate`).
    pub fn step(&mut self) -> Vec<f32> {
        let buf = self.pull_frames(self.buffer_frames);
        let dt_ns = (u128::from(self.buffer_frames) * 1_000_000_000) / u128::from(self.sample_rate);
        self.time_ns.fetch_add(dt_ns as u64, Ordering::AcqRel);
        buf
    }

    /// Pulls `buffer_frames` into `out` (reusing the slice for zero-alloc benchmarking),
    /// then advances virtual time by exact frame duration.
    pub fn step_into(&mut self, out: &mut [f32]) {
        let frames = (out.len() / self.channels) as u64;
        self.mixer.render(out, self.output_delay);
        let dt_ns = (u128::from(frames) * 1_000_000_000) / u128::from(self.sample_rate);
        self.time_ns.fetch_add(dt_ns as u64, Ordering::AcqRel);
    }

    pub fn sample_rate(&self) -> u32 {
        self.sample_rate
    }

    pub fn channels(&self) -> usize {
        self.channels
    }

    pub fn buffer_frames(&self) -> u32 {
        self.buffer_frames
    }
}
