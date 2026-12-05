//! How the audio latency breakdown of `osu_audio::HitLatency` is shown: the three lines of the stats overlay
//! (Ctrl+F11) and the `audio_latency` object of the diagnostics run file. The measuring is in `osu-audio`
//! (`latency` module: method, clocks and limits); this file only formats.
//!
//! What it says, and what it does not: input, game and mix are measured on this PC with one clock (QPC). The device
//! part is what Windows reports for the output (the audio queued in the buffer plus `GetStreamLatency`). It stops
//! at the end of the Windows audio path: the speaker or headphone part (a Bluetooth radio, the driver of the
//! speaker, sound travelling through air) and the time from the key switch to Windows seeing the press are not in
//! it.

use osu_audio::{AudioStats, HitLatency, PartStats};
use serde_json::{json, Value};

/// The line shown when no key press has caused a hit sound yet.
pub const NO_DATA: &str = "audio latency: no key hits yet";

/// The three overlay lines: averages, p99, and the note about what the device part is.
pub fn overlay_lines(h: &HitLatency) -> [String; 3] {
    if h.keyed == 0 {
        return [NO_DATA.into(), String::new(), String::new()];
    }
    let parts = |f: fn(&PartStats) -> f64| format!("input {:.1}, game {:.1}, mix {:.1}, device {:.1}", f(&h.input), f(&h.game), f(&h.mix), f(&h.device));
    [
        // `~` and not the approx sign: the overlay's plain font is ASCII.
        format!("audio latency ~ {:.1} ms ({})", h.total.mean_ms, parts(|p| p.mean_ms)),
        format!("  p99 {:.1} ms ({}) over {} hits", h.total.p99_ms, parts(|p| p.p99_ms), h.keyed),
        "  device = Windows-reported; speakers/headphones not included".into(),
    ]
}

fn part_json(p: &PartStats) -> Value {
    json!({ "n": p.n, "avg_ms": r3(p.mean_ms), "p99_ms": r3(p.p99_ms), "max_ms": r3(p.max_ms) })
}

fn r3(v: f64) -> f64 {
    if v.is_finite() { (v * 1000.0).round() / 1000.0 } else { 0.0 }
}

/// The run file object: every part (mean, p99, max), the device's own numbers and the note on what is not included.
pub fn to_json(h: &HitLatency, a: &AudioStats) -> Value {
    json!({
        "note": "input = raw-input stamp to the game seeing it; game = seen to queued in the mixer; mix = queued to the callback that starts the voice (the voice starts at the block's first frame); device = Windows-reported output delay (audio queued in the buffer + GetStreamLatency) for that frame. All QPC. Speaker/headphone latency and the key switch to Windows time are NOT included. Cumulative over the run so far.",
        "hits": h.hits,
        "key_hits": h.keyed,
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
            stream_error: None,
            reopen_count: 0,
            active_voices: 0,
            active_loops: 0,
            raw_mode: false,
            windows_stream_latency_ms: Some(7.5),
        }
    }

    fn part(m: f64, p: f64) -> PartStats {
        PartStats { n: 10, mean_ms: m, p99_ms: p, max_ms: p + 1.0 }
    }

    #[test]
    fn lines_show_the_average_and_p99_of_every_part() {
        let h = HitLatency {
            hits: 12,
            keyed: 10,
            input: part(0.4, 1.0),
            game: part(0.1, 0.3),
            mix: part(1.6, 3.0),
            device: part(15.2, 17.0),
            total: part(17.3, 20.5),
            ..Default::default()
        };
        let l = overlay_lines(&h);
        assert_eq!(l[0], "audio latency ~ 17.3 ms (input 0.4, game 0.1, mix 1.6, device 15.2)");
        assert_eq!(l[1], "  p99 20.5 ms (input 1.0, game 0.3, mix 3.0, device 17.0) over 10 hits");
        assert!(l[2].contains("Windows-reported") && l[2].contains("not included"));
        assert!(l.iter().all(|s| s.is_ascii()));
    }

    #[test]
    fn no_key_hits_says_so() {
        assert_eq!(overlay_lines(&HitLatency::default())[0], NO_DATA);
    }

    #[test]
    fn json_has_every_part_and_the_device_numbers() {
        let h = HitLatency { hits: 3, keyed: 2, input: part(1.0, 2.0), total: part(9.0, 12.0), ..Default::default() };
        let v = to_json(&h, &stats(osu_audio::OutputPath::WasapiExclusive));
        assert_eq!(v["key_hits"], 2);
        assert_eq!(v["input_ms"]["avg_ms"], 1.0);
        assert_eq!(v["total_ms"]["p99_ms"], 12.0);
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
        let l = overlay_lines(&audio.hit_latency());
        assert!(l[0].starts_with("audio latency ~ "), "{}", l[0]);
        assert!(l[0].contains("input 2.0,"), "{}", l[0]);
        assert!(l[0].contains("device 10.0)"), "{}", l[0]);
        assert!(l[1].ends_with("over 20 hits"), "{}", l[1]);
    }
}
