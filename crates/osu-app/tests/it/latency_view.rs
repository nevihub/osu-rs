use serde_json::json;
use osu_app::latency_view::*;
use osu_audio::{AudioStats, HitLatency, HitLatencyBuckets, PartStats, Percentile};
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
    let wav = osu_app::wav_bytes(2, 48_000, 32, &vec![0u8; 480 * 8]);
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
