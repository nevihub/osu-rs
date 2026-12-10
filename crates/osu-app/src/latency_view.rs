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
        "note": "input = raw-input stamp to the game seeing it; game = seen to queued in the mixer; mix = queued to the callback that starts the voice (the voice starts at the block's first frame); device = Windows-reported output delay (audio queued in the buffer + GetStreamLatency) for that frame. All QPC. Speaker/headphone latency and the key switch to Windows time are NOT included. Cumulative since the reset at the start of the play. Percentiles are nearest-rank, top of the 0.1 ms bucket.",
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
            "windows_reported": true,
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
    println!(
        "audio: callbacks {}, max callback gap {:.2} ms, buffer {} frames, re-opened {} times",
        a.callback_count, a.max_callback_gap_ms, a.buffer_frames, audio_reopens
    );
    println!("audio: underruns {} (source: {})", a.underruns, a.underrun_source);
    let cd = a.callback_duration;
    println!(
        "audio: callback duration p50 {} ms, p95 {} ms, p99 {} ms, max {:.3} ms ({} callbacks)",
        pct_ms(cd.p50), pct_ms(cd.p95), pct_ms(cd.p99), cd.max_ms, cd.n
    );
    println!("audio: missing source reads {}", a.missing_source_reads);
    if cpal_counters_available(a) {
        println!("audio: cpal realtime-denied {}, xruns {}", a.cpal_realtime_denied, a.cpal_xruns);
    } else {
        println!("audio: cpal realtime-denied/xruns not reported on the cpal WASAPI path (counters unavailable there)");
    }
    if h.keyed > 0 {
        for (label, value) in overlay_rows(h) {
            println!("{label}: {value}");
        }
        println!("  (device = Windows-reported; speakers/headphones not included)");
        println!(
            "  device: Windows stream latency {} ms, period {:.2} ms, buffer {:.2} ms",
            a.windows_stream_latency_ms.map_or("n/a".to_string(), |v| format!("{v:.2}")),
            a.period_ms,
            f64::from(a.buffer_frames) / f64::from(a.sample_rate.max(1)) * 1000.0
        );
    } else if h.hits > 0 {
        // No key press stamps in this mode (autoplay/watch): the keyed parts have no data, but every hit
        // sound still has its mix and device parts.
        println!(
            "hit sounds (no key stamps): {} recorded; mix p50 {:.2} / p95 {:.2} / p99 {:.2} ms, device p50 {:.2} / p95 {:.2} / p99 {:.2} ms",
            h.hits,
            h.mix_all.p50_ms, h.mix_all.p95_ms, h.mix_all.p99_ms,
            h.device_all.p50_ms, h.device_all.p95_ms, h.device_all.p99_ms
        );
    }
    println!(
        "hit sounds: attempted {}, recorded {}, dropped {} (queue full {}, no voice {})",
        h.attempted_hitsounds, h.hits, h.dropped_hitsounds(), h.dropped_queue_full, h.dropped_no_voice
    );
}

#[cfg(test)]
mod tests {
    use super::*;
    use osu_audio::{AudioConfig, FakeDeviceConfig, HitStamps};
    use std::time::Duration;

    fn stats(path: osu_audio::OutputPath) -> AudioStats {
        AudioStats {
            device_name: "d".into(),
            output_path: path,
            fallback_reason: None,
            sample_rate: 48_000,
            channels: 2,
            period_frames: 480,
            period_ms: 10.0,
            buffer_frames: 960,
            output_delay_ms: 12.0,
            callback_count: 1,
            max_callback_gap_ms: 0.0,
            underruns: 0,
            underrun_source: "late callbacks",
            stream_error: None,
            reopen_count: 0,
            active_voices: 0,
            active_loops: 0,
            raw_mode: false,
            windows_stream_latency_ms: Some(7.5),
            callback_duration: osu_audio::CallbackDuration { n: 100, mean_ms: 0.05, p50: Percentile::Ms(0.04), p95: Percentile::Ms(0.09), p99: Percentile::Ms(0.12), max_ms: 0.5 },
            missing_source_reads: 7,
            cpal_realtime_denied: 2,
            cpal_xruns: 3,
        }
    }

    fn part(m: f64, p50: f64, p95: f64, p99: f64) -> PartStats {
        PartStats { n: 10, mean_ms: m, p50_ms: p50, p95_ms: p95, p99_ms: p99, max_ms: p99 + 1.0 }
    }

    #[test]
    fn lines_show_the_average_and_p99_of_every_part() {
        let h = HitLatency {
            hits: 12,
            keyed: 10,
            attempted_hitsounds: 15,
            dropped_queue_full: 2,
            dropped_no_voice: 1,
            input: part(0.4, 0.3, 0.9, 1.0),
            game: part(0.1, 0.1, 0.2, 0.3),
            mix: part(1.6, 1.5, 2.8, 3.0),
            device: part(15.2, 15.0, 16.5, 17.0),
            total: part(17.3, 16.9, 19.8, 20.5),
            ..Default::default()
        };
        let l = overlay_rows(&h);
        assert_eq!(l[0].1, "17.3 / 16.9 / 19.8 / 20.5 ms");
        assert_eq!(l[1].1, "10");
        assert_eq!(l[2].1, "0.4 / 0.1 ms");
        assert_eq!(l[3].1, "1.6 / 15.2 ms");
        assert_eq!(l[4].1, "15 / 3");
        assert!(l.iter().all(|(a, b)| a.is_ascii() && b.is_ascii()));
    }

    #[test]
    fn no_key_hits_says_so_but_attempts_still_show() {
        assert_eq!(overlay_rows(&HitLatency::default())[0].1, NO_DATA);
        // Autoplay-style rows (hits but no key stamps): the breakdown is "-", the counts still show.
        let h = HitLatency { hits: 40, attempted_hitsounds: 42, dropped_queue_full: 1, dropped_no_voice: 1, ..Default::default() };
        let l = overlay_rows(&h);
        assert_eq!(l[0].1, NO_DATA);
        assert_eq!(l[1].1, "42 / 2");
    }

    #[test]
    fn json_has_every_part_and_the_device_numbers() {
        let h = HitLatency {
            hits: 3, keyed: 2, attempted_hitsounds: 5, dropped_queue_full: 1, dropped_no_voice: 1,
            input: part(1.0, 0.8, 1.9, 2.0), total: part(9.0, 8.0, 11.0, 12.0), ..Default::default()
        };
        let buckets = HitLatencyBuckets { bucket_ns: osu_audio::LATENCY_BUCKET_NS, total: vec![0, 0, 2], ..Default::default() };
        let v = to_json(&h, &buckets, &stats(osu_audio::OutputPath::WasapiExclusive));
        assert_eq!(v["key_hits"], 2);
        assert_eq!(v["input_ms"]["avg_ms"], 1.0);
        assert_eq!(v["input_ms"]["p50_ms"], 0.8);
        assert_eq!(v["input_ms"]["p95_ms"], 1.9);
        assert_eq!(v["total_ms"]["p99_ms"], 12.0);
        assert_eq!(v["hit_sound_counts"]["attempted"], 5);
        assert_eq!(v["hit_sound_counts"]["dropped"], 2);
        assert!(v["hit_sound_counts"].get("recorded").is_none(), "recorded repeats the top-level hits count");
        assert_eq!(v["buckets"]["total"], json!([0, 0, 2]));
        assert_eq!(v["buckets"]["bucket_ns"], osu_audio::LATENCY_BUCKET_NS);
        // Callback/missing/cpal live once, under `audio` (see audio_json), not in this object.
        assert!(v.get("callback_duration_ms").is_none());
        assert!(v.get("missing_source_reads").is_none());
        assert!(v.get("cpal").is_none());
        let a = audio_json(&stats(osu_audio::OutputPath::WasapiExclusive), 0, None);
        assert_eq!(a["callback_duration_ms"]["p95_ms"], 0.09);
        assert_eq!(a["callback_duration_ms"]["max_ms"], 0.5);
        assert_eq!(a["missing_source_reads"], 7);
        assert_eq!(a["cpal_realtime_denied"], 2);
        assert_eq!(a["cpal_xruns"], 3);
        assert_eq!(a["cpal_counters_available"], true);
        // On the cpal WASAPI path the counters are unavailable and the diag says so.
        let cpal = audio_json(&stats(osu_audio::OutputPath::Cpal), 0, None);
        #[cfg(windows)]
        {
            assert_eq!(cpal["cpal_counters_available"], false);
            assert!(cpal["cpal_counters_note"].as_str().unwrap().contains("not available"));
        }
        #[cfg(not(windows))]
        assert_eq!(cpal["cpal_counters_available"], true);
        assert_eq!(v["device"]["stream_latency_ms"], 7.5);
        assert_eq!(v["device"]["buffer_ms"], 20.0);
        assert!(v["note"].as_str().unwrap().contains("NOT included"));
    }

    /// Headless: synthetic QPC stamps through the sound player's path into a fake device, read back as overlay lines.
    #[test]
    fn synthetic_stamps_reach_the_overlay_lines() {
        let (audio, mut dev) = osu_audio::AudioEngine::new_fake(
            AudioConfig::default(),
            FakeDeviceConfig { sample_rate: 48_000, channels: 2, buffer_frames: 480, output_delay: Duration::from_millis(10) },
        );
        let mut wav = Vec::new();
        let data = 480usize * 8;
        wav.extend_from_slice(b"RIFF");
        wav.extend_from_slice(&(36 + data as u32).to_le_bytes());
        wav.extend_from_slice(b"WAVEfmt ");
        wav.extend_from_slice(&16u32.to_le_bytes());
        wav.extend_from_slice(&3u16.to_le_bytes());
        wav.extend_from_slice(&2u16.to_le_bytes());
        wav.extend_from_slice(&48_000u32.to_le_bytes());
        wav.extend_from_slice(&(48_000u32 * 8).to_le_bytes());
        wav.extend_from_slice(&8u16.to_le_bytes());
        wav.extend_from_slice(&32u16.to_le_bytes());
        wav.extend_from_slice(b"data");
        wav.extend_from_slice(&(data as u32).to_le_bytes());
        wav.extend(std::iter::repeat_n(0u8, data));
        let id = audio.load_sample(wav).unwrap();
        dev.step();
        let ms = |v: f64| (v * osu_audio::qpc_freq() as f64 / 1000.0) as i64;
        for _ in 0..20 {
            let now = osu_audio::qpc_now();
            audio.play_sample_timed(id, 1.0, 0.0, HitStamps { input_qpc: now - ms(3.0), seen_qpc: now - ms(1.0) });
            dev.step();
            dev.step();
        }
        let l = overlay_rows(&audio.hit_latency());
        assert_eq!(l[1].1, "20");
        assert!(l[2].1.starts_with("2.0 / "), "{}", l[2].1);
        assert!(l[3].1.ends_with(" / 10.0 ms"), "{}", l[3].1);
    }
}
