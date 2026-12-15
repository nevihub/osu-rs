//! How the audio latency breakdown of `osu_audio::HitLatency` is shown: the rows of the stats overlay
//! (Ctrl+F11) and the `audio_latency` object of the diagnostics run file. The measuring is in `osu-audio`
//! (`latency` module: method, clocks and limits); this file only formats.
//!
//! What it says, and what it does not: input, game and mix are measured on this PC with one clock (QPC). The device
//! part is what Windows reports for the output (the audio queued in the buffer plus `GetStreamLatency`). It stops
//! at the end of the Windows audio path: the speaker or headphone part (a Bluetooth radio, the driver of the
//! speaker, sound travelling through air) and the time from the key switch to Windows seeing the press are not in
//! it.

use osu_audio::{AudioStats, HitLatency, HitLatencyBuckets, OutputPath, PartStats, Percentile};
use serde_json::{json, Value};

/// The value shown when no key press has caused a hit sound yet.
pub const NO_DATA: &str = "-";

/// The overlay rows, label and value like the rest of the stats overlay: the total (average, p50, p95 and p99),
/// the four parts' averages, and the hit-sound attempt/drop counts. The device part is what Windows reports;
/// speaker and headphone time is not in it (the run file's `note` says so in full).
pub fn overlay_rows(h: &HitLatency) -> Vec<(&'static str, String)> {
    if h.keyed == 0 {
        // No keyed breakdown (e.g. autoplay, which carries no stamps), but the attempt/drop counts still
        // belong on the overlay: they are the only hit-sound numbers this mode produces.
        let mut rows = vec![("Hit sound", NO_DATA.into())];
        if h.attempted_hitsounds > 0 {
            rows.push(("  hitsounds tried / dropped", format!("{} / {}", h.attempted_hitsounds, h.dropped_hitsounds())));
        }
        return rows;
    }
    vec![
        ("Hit sound avg/p50/p95/p99", format!("{:.1} / {:.1} / {:.1} / {:.1} ms", h.total.mean_ms, h.total.p50_ms, h.total.p95_ms, h.total.p99_ms)),
        ("  key hits", h.keyed.to_string()),
        ("  input / game", format!("{:.1} / {:.1} ms", h.input.mean_ms, h.game.mean_ms)),
        ("  mix / device (Win)", format!("{:.1} / {:.1} ms", h.mix.mean_ms, h.device.mean_ms)),
        ("  hitsounds tried / dropped", format!("{} / {}", h.attempted_hitsounds, h.dropped_hitsounds())),
    ]
}

fn part_json(p: &PartStats) -> Value {
    json!({ "n": p.n, "avg_ms": r3(p.mean_ms), "p50_ms": r3(p.p50_ms), "p95_ms": r3(p.p95_ms), "p99_ms": r3(p.p99_ms), "max_ms": r3(p.max_ms) })
}

fn r3(v: f64) -> f64 {
    if v.is_finite() { (v * 1000.0).round() / 1000.0 } else { 0.0 }
}

/// A callback-duration percentile as a number without its unit (`0.040`), or `>=20.000` when it lands in the
/// histogram's open-ended last bucket (>= 20 ms): there is no bucket top, and the maximum must not pose as it.
pub(crate) fn pct_ms(p: Percentile) -> String {
    match p {
        Percentile::Ms(v) => format!("{v:.3}"),
        Percentile::Over => ">=20.000".into(),
    }
}

fn pct_json(p: Percentile) -> Value {
    match p {
        Percentile::Ms(v) => json!(r3(v)),
        Percentile::Over => json!(">=20.0"),
    }
}

/// The cpal realtime-denied/xrun counters are only where cpal emits them: cpal 0.18.2 on its Windows (WASAPI)
/// output never emits an xrun and reports realtime-promotion failures as other errors, so a 0 there is
/// "not reported", not "no incidents".
fn cpal_counters_available(a: &AudioStats) -> bool {
    !(cfg!(windows) && a.output_path == OutputPath::Cpal)
}

/// The run file object: every part (mean, p50, p95, p99, max), the hit-sound attempt/drop counts and the bucket
/// counts (add them across runs to pool exactly), the device's own numbers and the note on what is not included.
/// Callback duration, missing reads and the cpal counters live once under `audio` ([`audio_json`]).
pub fn to_json(h: &HitLatency, b: &HitLatencyBuckets, a: &AudioStats) -> Value {
    json!({
        "note": if !cfg!(windows) {
            "No raw key timestamps. For all hits, mix measures queue to callback, device is the audio backend's output delay estimate. Physical key and speaker latency are NOT included."
        } else { "input = raw-input stamp to the game seeing it; game = seen to queued in the mixer; mix = queued to the callback that starts the voice (the voice starts at the block's first frame); device = Windows-reported output delay (audio queued in the buffer + GetStreamLatency) for that frame. All QPC. Speaker/headphone latency and the key switch to Windows time are NOT included. Cumulative since the reset at the start of the play. Percentiles are nearest-rank, top of the 0.1 ms bucket." },
        "hits": h.hits,
        "key_hits": h.keyed,
        "hit_sound_counts": {
            "attempted": h.attempted_hitsounds,
            "dropped": h.dropped_hitsounds(),
            "dropped_queue_full": h.dropped_queue_full,
            "dropped_no_voice": h.dropped_no_voice,
        },
        "buckets": {
            "bucket_ns": b.bucket_ns,
            "input": b.input, "game": b.game, "mix": b.mix, "device": b.device, "total": b.total,
            "mix_all": b.mix_all, "device_all": b.device_all,
        },
        "total_ms": part_json(&h.total),
        "input_ms": part_json(&h.input),
        "game_ms": part_json(&h.game),
        "mix_ms": part_json(&h.mix),
        "device_ms": part_json(&h.device),
        "all_hits": { "mix_ms": part_json(&h.mix_all), "device_ms": part_json(&h.device_all) },
        "device": {
            "path": a.output_path.to_string(),
            "windows_reported": cfg!(windows),
            "stream_latency_ms": a.windows_stream_latency_ms.map(r3),
            "period_ms": r3(a.period_ms),
            "buffer_ms": r3(f64::from(a.buffer_frames) / f64::from(a.sample_rate.max(1)) * 1000.0),
            "output_delay_now_ms": r3(a.output_delay_ms),
        },
    })
}

/// The `audio` object of the diagnostics run file: the device counters and callback timing of `a`, plus the
/// re-opens in this play and the sound player's own dropped one-shots.
pub fn audio_json(a: &AudioStats, reopens_in_play: u32, sound_one_shots_dropped: Option<u64>) -> Value {
    json!({
        "device": a.device_name,
        "path": a.output_path.to_string(),
        "callbacks": a.callback_count,
        "underruns": a.underruns,
        "underrun_source": a.underrun_source,
        "max_callback_gap_ms": r3(a.max_callback_gap_ms),
        "callback_duration_ms": { "n": a.callback_duration.n, "p50_ms": pct_json(a.callback_duration.p50), "p95_ms": pct_json(a.callback_duration.p95), "p99_ms": pct_json(a.callback_duration.p99), "max_ms": a.callback_duration.max_ms },
        "missing_source_reads": a.missing_source_reads,
        "cpal_realtime_denied": a.cpal_realtime_denied,
        "cpal_xruns": a.cpal_xruns,
        "cpal_counters_available": cpal_counters_available(a),
        "cpal_counters_note": (!cpal_counters_available(a)).then_some("cpal 0.18 on Windows never emits Xrun and reports realtime-promotion failures as other errors, so these counters are not available on the cpal WASAPI output path (0 there does not mean no incidents)"),
        "output_delay_ms": a.output_delay_ms,
        "device_reopens_in_run": a.reopen_count,
        "reopens_in_play": reopens_in_play,
        "stream_error": a.stream_error.as_ref().map(|e| format!("{e:?}")),
        "sound_one_shots_dropped": sound_one_shots_dropped,
    })
}

/// The audio lines of the exit summary: callbacks and their durations, underruns, missing source reads, the
/// cpal counters (where they are reported), the hit-latency breakdown and the hit-sound attempt/drop counts.
pub fn print_summary(a: &AudioStats, h: &HitLatency, audio_reopens: u32) {
    crate::say!(
        "audio: callbacks {}, max callback gap {:.2} ms, buffer {} frames, re-opened {} times",
        a.callback_count, a.max_callback_gap_ms, a.buffer_frames, audio_reopens
    );
    crate::say!("audio: underruns {} (source: {})", a.underruns, a.underrun_source);
    let cd = a.callback_duration;
    crate::say!(
        "audio: callback duration p50 {} ms, p95 {} ms, p99 {} ms, max {:.3} ms ({} callbacks)",
        pct_ms(cd.p50), pct_ms(cd.p95), pct_ms(cd.p99), cd.max_ms, cd.n
    );
    crate::say!("audio: missing source reads {}", a.missing_source_reads);
    if cpal_counters_available(a) {
        crate::say!("audio: cpal realtime-denied {}, xruns {}", a.cpal_realtime_denied, a.cpal_xruns);
    } else {
        crate::say!("audio: cpal realtime-denied/xruns not reported on the cpal WASAPI path (counters unavailable there)");
    }
    if h.keyed > 0 {
        for (label, value) in overlay_rows(h) {
            crate::say!("{label}: {value}");
        }
        crate::say!("  (device = Windows-reported; speakers/headphones not included)");
        crate::say!(
            "  device: Windows stream latency {} ms, period {:.2} ms, buffer {:.2} ms",
            a.windows_stream_latency_ms.map_or("n/a".to_string(), |v| format!("{v:.2}")),
            a.period_ms,
            f64::from(a.buffer_frames) / f64::from(a.sample_rate.max(1)) * 1000.0
        );
    } else if h.hits > 0 {
        // No key press stamps in this mode (autoplay/watch): the keyed parts have no data, but every hit
        // sound still has its mix and device parts.
        crate::say!(
            "hit sounds (no key stamps): {} recorded; mix p50 {:.2} / p95 {:.2} / p99 {:.2} ms, device p50 {:.2} / p95 {:.2} / p99 {:.2} ms",
            h.hits,
            h.mix_all.p50_ms, h.mix_all.p95_ms, h.mix_all.p99_ms,
            h.device_all.p50_ms, h.device_all.p95_ms, h.device_all.p99_ms
        );
    }
    crate::say!(
        "hit sounds: attempted {}, recorded {}, dropped {} (queue full {}, no voice {})",
        h.attempted_hitsounds, h.hits, h.dropped_hitsounds(), h.dropped_queue_full, h.dropped_no_voice
    );
}
