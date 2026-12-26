//! Output backends: direct WASAPI on Windows, `cpal` fallback, and device-free fake driver.

use std::cell::Cell;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use cpal::{
    BufferSize, ErrorKind, FromSample, OutputCallbackInfo, SampleFormat, SizedSample, StreamConfig,
};

use crate::mixer::Mixer;
use crate::{AudioConfig, AudioError, BackendPreference, OutputPath, StreamError};

/// Shared stream-health slot.
///
/// Checking [`StreamErrorSlot::get`] is lock-free while the stream is healthy
/// (single `AtomicBool` load). The mutex is only touched once if/when a stream
/// terminates due to device loss or a fatal backend error.
pub(crate) struct StreamErrorSlot {
    has_error: AtomicBool,
    error: Mutex<Option<StreamError>>,
    /// `cpal` error callbacks reporting lost realtime priority (off the render path; cumulative for the
    /// life of the slot, which outlives streams, so re-opens do not reset it).
    pub cpal_realtime_denied: AtomicU64,
    /// `cpal` error callbacks reporting an xrun (off the render path, same lifetime as above).
    pub cpal_xruns: AtomicU64,
}

impl StreamErrorSlot {
    pub fn new() -> Self {
        Self {
            has_error: AtomicBool::new(false),
            error: Mutex::new(None),
            cpal_realtime_denied: AtomicU64::new(0),
            cpal_xruns: AtomicU64::new(0),
        }
    }

    pub fn set(&self, err: StreamError) {
        let mut slot = self.error.lock().unwrap_or_else(|e| e.into_inner());
        if slot.is_none() {
            *slot = Some(err);
            self.has_error.store(true, Ordering::Release);
        }
    }

    /// True once a fatal error has been latched (one atomic load).
    pub fn has_error(&self) -> bool {
        self.has_error.load(Ordering::Acquire)
    }

    /// Clears the latched error and returns it (for a fresh stream).
    pub fn take(&self) -> Option<StreamError> {
        let mut slot = self.error.lock().unwrap_or_else(|e| e.into_inner());
        self.has_error.store(false, Ordering::Release);
        slot.take()
    }

    pub fn get(&self) -> Option<StreamError> {
        if !self.has_error.load(Ordering::Acquire) {
            return None;
        }
        self.error.lock().unwrap_or_else(|e| e.into_inner()).clone()
    }
}

/// Metadata about an opened output stream.
pub(crate) struct OpenedDeviceInfo {
    pub device_name: String,
    pub output_path: OutputPath,
    pub fallback_reason: Option<String>,
    pub sample_rate: u32,
    pub channels: u16,
    pub period_frames: u32,
    pub buffer_frames: u32,
    /// The stream was opened with `AUDCLNT_STREAMOPTIONS_RAW` (no Windows audio effects).
    pub raw_mode: bool,
}

/// Active output stream handle (direct WASAPI, `cpal`, or fake test driver).
pub(crate) enum OutputBackend {
    #[cfg(target_os = "windows")]
    Wasapi(#[allow(dead_code)] crate::wasapi::WasapiStream),
    Cpal(#[allow(dead_code)] cpal::Stream),
    Fake,
}

/// Enables Flush-To-Zero (FTZ) and Denormals-Are-Zero (DAZ) on the current thread
/// so quiet decaying audio never stalls the real-time callback with subnormal traps.
#[inline]
pub(crate) fn enable_ftz_daz() {
    #[cfg(any(target_arch = "x86", target_arch = "x86_64"))]
    {
        // MXCSR bit 15 = FTZ (0x8000), bit 6 = DAZ (0x0040).
        const FTZ_DAZ_MASK: u32 = 0x8040;
        let mut mxcsr: u32 = 0;
        // SAFETY: `stmxcsr` and `ldmxcsr` are SSE2 instructions present on all x86_64
        // (and SSE2 x86) targets; setting FTZ+DAZ only affects this thread's FP subnormal
        // handling and accesses no memory outside the local `mxcsr` variable.
        unsafe {
            std::arch::asm!(
                "stmxcsr [{0}]",
                in(reg) &mut mxcsr,
                options(nostack, preserves_flags),
            );
            mxcsr |= FTZ_DAZ_MASK;
            std::arch::asm!(
                "ldmxcsr [{0}]",
                in(reg) &mxcsr,
                options(nostack, preserves_flags),
            );
        }
    }
    #[cfg(target_arch = "aarch64")]
    {
        // FPCR bit 24 = FZ (flush-to-zero).
        const FZ_BIT: u64 = 1 << 24;
        let mut fpcr: u64;
        // SAFETY: Reading/writing this thread's AArch64 FPCR FZ bit only enables
        // flush-to-zero for subnormals on the calling thread.
        unsafe {
            std::arch::asm!("mrs {0}, fpcr", out(reg) fpcr, options(nomem, nostack, preserves_flags));
            fpcr |= FZ_BIT;
            std::arch::asm!("msr fpcr, {0}", in(reg) fpcr, options(nomem, nostack, preserves_flags));
        }
    }
}

/// Calls [`enable_ftz_daz`] at most once per OS thread (zero-alloc, lock-free).
#[inline]
pub(crate) fn enable_ftz_daz_once() {
    thread_local! {
        static ENABLED: Cell<bool> = const { Cell::new(false) };
    }
    ENABLED.with(|flag| {
        if !flag.get() {
            enable_ftz_daz();
            flag.set(true);
        }
    });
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

/// An audio output device keyed by its system endpoint ID.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OutputDevice {
    /// Unique endpoint identifier (e.g. WASAPI `IMMDevice::GetId`).
    pub id: String,
    /// Human-readable display name.
    pub name: String,
}

/// Lists the active output devices keyed by endpoint ID, in system order.
pub fn list_output_device_entries() -> Vec<OutputDevice> {
    #[cfg(target_os = "windows")]
    {
        let wasapi_devices = crate::wasapi::list_wasapi_output_devices();
        if !wasapi_devices.is_empty() {
            return wasapi_devices;
        }
    }
    let host = select_host();
    let Ok(devices) = host.output_devices() else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for device in devices {
        let name = device
            .description()
            .map(|d| d.name().to_string())
            .unwrap_or_else(|_| device.to_string());
        let id = device
            .id()
            .map(|id| id.id().to_string())
            .unwrap_or_else(|_| name.clone());
        if !id.is_empty() && !name.is_empty() && !out.iter().any(|d: &OutputDevice| d.id == id) {
            out.push(OutputDevice { id, name });
        }
    }
    out
}

fn build_typed_stream<T>(
    device: &cpal::Device,
    config: StreamConfig,
    mut mixer: Mixer,
    error_slot: Arc<StreamErrorSlot>,
) -> Result<cpal::Stream, cpal::Error>
where
    T: SizedSample + FromSample<f32>,
{
    device.build_output_stream(
        config,
        move |out: &mut [T], info: &OutputCallbackInfo| {
            enable_ftz_daz_once();
            let ts = info.timestamp();
            let reported = ts.playback.duration_since(ts.callback);
            mixer.render(out, reported);
        },
        move |err| match err.kind() {
            // Non-fatal notices are ignored without disturbing the stream, but counted: a denied realtime
            // promotion or an xrun on the fallback path must not pass silently (it looks like callback jitter).
            ErrorKind::RealtimeDenied => {
                error_slot.cpal_realtime_denied.fetch_add(1, Ordering::Relaxed);
            }
            ErrorKind::Xrun => {
                error_slot.cpal_xruns.fetch_add(1, Ordering::Relaxed);
            }
            ErrorKind::DeviceNotAvailable => {
                error_slot.set(StreamError::DeviceLost);
            }
            ErrorKind::StreamInvalidated | ErrorKind::DeviceChanged => {
                error_slot.set(StreamError::DefaultDeviceChanged);
            }
            _ => {
                error_slot.set(StreamError::Other(err.to_string()));
            }
        },
        None,
    )
}

/// Opens the default output device according to `cfg` (on Windows: direct WASAPI
/// `IAudioClient3` low-latency shared -> plain `IAudioClient` shared -> `cpal`,
/// or opt-in WASAPI exclusive mode with no silent fallback).
pub(crate) fn open_real_device<F>(
    cfg: &AudioConfig,
    error_slot: Arc<StreamErrorSlot>,
    make_mixer: F,
) -> Result<(OutputBackend, OpenedDeviceInfo), AudioError>
where
    F: Fn(u32, usize) -> Mixer + Send + Sync + 'static,
{
    if cfg.exclusive {
        if cfg.backend != BackendPreference::Auto {
            return Err(AudioError::ExclusiveMode(
                "exclusive mode cannot be combined with a non-Auto backend preference".into(),
            ));
        }
        #[cfg(target_os = "windows")]
        {
            let (stream, info) = crate::wasapi::open_wasapi(
                cfg,
                crate::wasapi::WasapiRequest::Exclusive,
                error_slot,
                make_mixer,
            )?;
            return Ok((OutputBackend::Wasapi(stream), info));
        }
        #[cfg(not(target_os = "windows"))]
        {
            return Err(AudioError::ExclusiveMode(
                "exclusive audio mode is not available on this platform (no WASAPI): shared output is used instead".into(),
            ));
        }
    }

    match cfg.backend {
        BackendPreference::Auto => {
            #[cfg(target_os = "windows")]
            {
                let make_mixer = Arc::new(make_mixer);
                let make_for_wasapi = Arc::clone(&make_mixer);
                match crate::wasapi::open_wasapi(
                    cfg,
                    crate::wasapi::WasapiRequest::AutoShared,
                    Arc::clone(&error_slot),
                    move |rate, ch| make_for_wasapi(rate, ch),
                ) {
                    Ok((stream, info)) => Ok((OutputBackend::Wasapi(stream), info)),
                    Err(AudioError::NoOutputDevice) => Err(AudioError::NoOutputDevice),
                    Err(wasapi_err) => {
                        let fallback_reason = format!("direct WASAPI failed ({wasapi_err})");
                        open_cpal_device(
                            cfg,
                            error_slot,
                            Some(fallback_reason),
                            move |rate, ch| make_mixer(rate, ch),
                        )
                    }
                }
            }
            #[cfg(not(target_os = "windows"))]
            {
                open_cpal_device(cfg, error_slot, None, make_mixer)
            }
        }
        BackendPreference::WasapiShared => {
            #[cfg(target_os = "windows")]
            {
                let (stream, info) = crate::wasapi::open_wasapi(
                    cfg,
                    crate::wasapi::WasapiRequest::PlainShared,
                    error_slot,
                    make_mixer,
                )?;
                Ok((OutputBackend::Wasapi(stream), info))
            }
            #[cfg(not(target_os = "windows"))]
            {
                Err(AudioError::Device(
                    "direct WASAPI backend is only supported on Windows".into(),
                ))
            }
        }
        BackendPreference::Cpal => open_cpal_device(cfg, error_slot, None, make_mixer),
    }
}

/// The period to ask `cpal` for when the caller did not pick one: 256 frames clamped into the device's
/// supported range. The reported minimum is no guide: PipeWire's ALSA plugin reports a minimum of 1 frame,
/// which would spin the callback at absurd wake-up rates for no latency benefit (256 frames is ~5 ms at 48 kHz).
fn default_cpal_buffer(supported_buf: &cpal::SupportedBufferSize) -> u32 {
    match supported_buf {
        cpal::SupportedBufferSize::Range { min, max } => {
            let lo = (*min).max(1);
            let hi = (*max).max(lo);
            256.clamp(lo, hi)
        }
        cpal::SupportedBufferSize::Unknown => 256,
    }
}

/// Opens the default output device through `cpal`.
fn open_cpal_device<F>(
    cfg: &AudioConfig,
    error_slot: Arc<StreamErrorSlot>,
    fallback_reason: Option<String>,
    make_mixer: F,
) -> Result<(OutputBackend, OpenedDeviceInfo), AudioError>
where
    F: Fn(u32, usize) -> Mixer,
{
    let host = select_host();
    let device = if let Some(ref wanted) = cfg.device_id {
        let devs: Vec<_> = host.output_devices().ok().map(Iterator::collect).unwrap_or_default();
        devs.iter()
            .find(|d| {
                d.id()
                    .ok()
                    .is_some_and(|id| id.id() == wanted.as_str() || id.to_string() == *wanted)
            })
            .or_else(|| {
                devs.iter().find(|d| {
                    let n = d
                        .description()
                        .map(|desc| desc.name().to_string())
                        .unwrap_or_else(|_| d.to_string());
                    n == *wanted
                })
            })
            .cloned()
            .or_else(|| host.default_output_device())
            .ok_or(AudioError::NoOutputDevice)?
    } else {
        host.default_output_device()
            .ok_or(AudioError::NoOutputDevice)?
    };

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
        None => BufferSize::Fixed(default_cpal_buffer(&supported_buf)),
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
            SampleFormat::F32 => {
                build_typed_stream::<f32>(&device, config, mixer, Arc::clone(&error_slot))
            }
            SampleFormat::I16 => {
                build_typed_stream::<i16>(&device, config, mixer, Arc::clone(&error_slot))
            }
            SampleFormat::I32 => {
                build_typed_stream::<i32>(&device, config, mixer, Arc::clone(&error_slot))
            }
            SampleFormat::U16 => {
                build_typed_stream::<u16>(&device, config, mixer, Arc::clone(&error_slot))
            }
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

    // cpal's WASAPI `Stream::buffer_size()` reports the engine period in frames;
    // cpal does not expose the underlying `IAudioClient::GetBufferSize()` separately.
    let period_frames = stream.buffer_size().unwrap_or(match chosen_buf {
        BufferSize::Fixed(n) => n,
        BufferSize::Default => default_cpal_buffer(&supported_buf),
    });

    stream
        .play()
        .map_err(|e| AudioError::Device(format!("failed to start output stream: {e}")))?;

    Ok((
        OutputBackend::Cpal(stream),
        OpenedDeviceInfo {
            device_name,
            output_path: OutputPath::Cpal,
            fallback_reason,
            sample_rate,
            channels,
            period_frames,
            buffer_frames: period_frames,
            raw_mode: false,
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
    error_slot: Arc<StreamErrorSlot>,
    dead: bool,
}

impl FakeAudioDevice {
    pub(crate) fn follow_wall_clock(&mut self) {
        self.mixer.wall_clock = true;
    }

    pub(crate) fn new(
        mixer: Mixer,
        time_ns: Arc<AtomicU64>,
        cfg: &FakeDeviceConfig,
        error_slot: Arc<StreamErrorSlot>,
    ) -> Self {
        Self {
            error_slot,
            dead: false,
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

    /// Simulates the device going away (unplugged, default device changed): the
    /// stream error is latched exactly as a real stream would latch it, and from now
    /// on this device renders nothing (every pull gives silence, no callback runs).
    pub fn fail(&mut self, err: StreamError) {
        self.dead = true;
        self.error_slot.set(err);
    }

    /// Whether [`fail`](Self::fail) was called.
    pub fn is_dead(&self) -> bool {
        self.dead
    }

    /// Pulls one buffer of `out.len() / channels` frames at the current virtual time.
    /// Does not advance virtual time.
    pub fn pull_into(&mut self, out: &mut [f32]) {
        if self.dead {
            out.fill(0.0);
            return;
        }
        self.mixer.render(out, self.output_delay);
    }

    /// Pulls `frames` frames into a newly allocated buffer at the current virtual time.
    /// Does not advance virtual time.
    pub fn pull_frames(&mut self, frames: u32) -> Vec<f32> {
        let mut buf = vec![0.0f32; frames as usize * self.channels];
        self.pull_into(&mut buf);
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
        self.pull_into(out);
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

    #[cfg(test)]
    pub(crate) fn mixer_mut(&mut self) -> &mut Mixer {
        &mut self.mixer
    }
}

/// Off Windows there is no exclusive mode: a real engine asked for it stays shared (no reopen) and says so.
#[cfg(not(windows))]
pub(crate) fn no_exclusive_here(on: bool) -> Option<crate::AudioError> {
    on.then(|| crate::AudioError::ExclusiveMode("exclusive audio mode is not available on this platform (no WASAPI): shared output is used instead".into()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::hint::black_box;
    use std::time::Instant;

    fn count_subnormals() -> usize {
        let mut x = black_box(1.0e-36f32);
        let d = black_box(0.95f32);
        let mut n = 0usize;
        for _ in 0..480 {
            x *= d;
            if x.is_subnormal() {
                n += 1;
            }
        }
        n
    }

    #[test]
    fn ftz_daz_flushes_subnormals() {
        // Run on a dedicated thread so MXCSR/FPCR changes never leak to other tests.
        std::thread::spawn(|| {
            assert!((black_box(f32::MIN_POSITIVE) * black_box(0.5f32)).is_subnormal(), "expected subnormal before enable_ftz_daz()");
            assert!(count_subnormals() > 0, "baseline block must hit subnormals");

            // Same call made on WASAPI and cpal threads.
            enable_ftz_daz_once();

            // FTZ: subnormal result flushes to zero.
            assert_eq!(black_box(f32::MIN_POSITIVE) * black_box(0.5f32), 0.0);
            // DAZ: subnormal input treated as zero.
            assert_eq!(black_box(f32::from_bits(1)) + black_box(0.0f32), 0.0);
            assert_eq!(count_subnormals(), 0, "no subnormals may remain after FTZ/DAZ");
        })
        .join()
        .unwrap();
    }

    /// Compares measured times, so it needs a quiet machine.
    #[test]
    fn ftz_daz_prevents_decaying_signal_slowdown() {
        // Run on a dedicated thread so MXCSR/FPCR changes never leak to other tests.
        std::thread::spawn(|| {
            // Pure decaying audio block (e.g. quiet fade/reverb tail crossing into subnormals)
            // with no classification overhead inside the timed loop.
            let time_decay_blocks = |start: f32, decay: f32, blocks: usize| -> (Duration, f32) {
                let mut acc = 0.0f32;
                let t0 = Instant::now();
                for _ in 0..blocks {
                    let mut x = black_box(start);
                    let d = black_box(decay);
                    for _ in 0..480 {
                        x *= d;
                        acc += x;
                    }
                }
                (t0.elapsed(), black_box(acc))
            };

            // Warm up CPU frequency, then take best-of-3 to avoid scheduler jitter.
            let best_of_3 = |start: f32, decay: f32| -> Duration {
                (0..3)
                    .map(|_| time_decay_blocks(start, decay, 4_000).0)
                    .min()
                    .unwrap()
            };
            let _ = time_decay_blocks(0.5, 0.9999, 1_000);
            let off_subnormals = count_subnormals();
            let normal_dur = best_of_3(0.5, 0.9999);
            let off_dur = best_of_3(1.0e-36, 0.95);

            enable_ftz_daz_once();
            let on_subnormals = count_subnormals();
            let on_dur = best_of_3(1.0e-36, 0.95);

            eprintln!(
                "FTZ/DAZ decaying 480-frame x4000: off={:.2} ms ({off_subnormals}/blk subnormals), on={:.2} ms ({on_subnormals}/blk subnormals), normal={:.2} ms (speedup {:.1}x)",
                off_dur.as_secs_f64() * 1000.0,
                on_dur.as_secs_f64() * 1000.0,
                normal_dur.as_secs_f64() * 1000.0,
                off_dur.as_secs_f64() / on_dur.as_secs_f64().max(1e-9),
            );
            // With FTZ/DAZ enabled, the decaying block must not suffer subnormal slowdown.
            assert!(
                on_dur < off_dur,
                "expected FTZ/DAZ decaying block ({on_dur:?}) to be faster than subnormal baseline ({off_dur:?})"
            );
        })
        .join()
        .unwrap();
    }
}

