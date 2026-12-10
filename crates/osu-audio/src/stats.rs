//! Runtime audio stream statistics: the [`AudioStats`] snapshot type and the engine accessors that fill it
//! ([`AudioEngine::stats`], the hit-latency bucket export and reset). Split out of `lib.rs`; the measuring
//! itself lives in `latency` (hit sounds), `clock` (callback durations and counters) and `stream` (missing
//! music frames).

use std::sync::atomic::Ordering;

use crate::clock::CallbackDuration;
use crate::{AudioEngine, HitLatencyBuckets, OutputPath, StreamError};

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
    /// How long the callbacks themselves took (one QPC pair around the render), over every callback so far:
    /// the work, as opposed to [`Self::max_callback_gap_ms`] (how late they woke).
    pub callback_duration: CallbackDuration,
    /// Source reads whose chunk was not decoded yet (silence played), one per resampler tap. Reads past the
    /// known track end and of virtual tracks do not count. See `stream::MusicBuffer::frame`.
    pub missing_source_reads: u64,
    /// `cpal` lost-realtime notices over every `cpal` stream. Not emitted on the cpal WASAPI path (0 there
    /// means "not reported", not "no incidents").
    pub cpal_realtime_denied: u64,
    /// `cpal` xrun notices, same availability as above.
    pub cpal_xruns: u64,
}

impl AudioEngine {
    /// The histogram bucket counts behind [`hit_latency`](Self::hit_latency) (allocates; call it when a run ends,
    /// not per frame). Add the buckets of several runs together to pool them exactly; each bucket is
    /// [`crate::LATENCY_BUCKET_NS`] wide over [`crate::LATENCY_BUCKETS`] buckets (see [`HitLatencyBuckets`]).
    pub fn hit_latency_buckets(&self) -> HitLatencyBuckets {
        self.shared.stats.hits.buckets_snapshot()
    }

    /// Starts a new run for the latency breakdown: zeroes every hit-latency series and the attempted/dropped
    /// hit-sound counters (the counters in [`stats`](Self::stats) are not touched). Call it when a run starts;
    /// a hit recording at exactly that moment may land in either run.
    pub fn reset_hit_latency(&self) {
        self.shared.stats.hits.reset();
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
            callback_duration: CallbackDuration::from(st.callback_duration.stats()),
            missing_source_reads: st.missing_source_reads.load(Ordering::Relaxed),
            cpal_realtime_denied: self.shared.error_slot.cpal_realtime_denied.load(Ordering::Relaxed),
            cpal_xruns: self.shared.error_slot.cpal_xruns.load(Ordering::Relaxed),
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
