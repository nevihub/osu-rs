//! Rough benchmark of mixer callback cost (music resampling + hit-sound mixing)
//! using the device-free fake backend.
//!
//! Usage:
//!   cargo run -p osu-audio --example bench_mixer [-- --resample]

use std::time::{Duration, Instant};

use osu_audio::{AudioConfig, AudioEngine, FakeDeviceConfig, SpeedMode};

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
    out.extend_from_slice(b"fmt ");
    out.extend_from_slice(&16u32.to_le_bytes());
    out.extend_from_slice(&3u16.to_le_bytes());
    out.extend_from_slice(&channels.to_le_bytes());
    out.extend_from_slice(&sample_rate.to_le_bytes());
    out.extend_from_slice(&byte_rate.to_le_bytes());
    out.extend_from_slice(&block_align.to_le_bytes());
    out.extend_from_slice(&bits_per_sample.to_le_bytes());
    out.extend_from_slice(b"data");
    out.extend_from_slice(&data_size.to_le_bytes());
    for &(l, r) in frames {
        out.extend_from_slice(&l.to_le_bytes());
        out.extend_from_slice(&r.to_le_bytes());
    }
    out
}

fn main() {
    let device_rate = 48_000u32;
    let buffer_frames = 480u32; // 10 ms WASAPI period
    // `--resample` measures the old resampling mode for comparison.
    let speed_mode = if std::env::args().any(|a| a == "--resample") {
        SpeedMode::Resample
    } else {
        SpeedMode::PreservePitch
    };
    let (engine, mut dev) = AudioEngine::new_fake(
        AudioConfig {
            speed_mode,
            ..AudioConfig::default()
        },
        FakeDeviceConfig {
            sample_rate: device_rate,
            channels: 2,
            buffer_frames,
            output_delay: Duration::from_millis(10),
        },
    );

    // 2 seconds of 44.1 kHz stereo sine music (forces non-1:1 resampling + 1.5x rate).
    let music_frames: Vec<(f32, f32)> = (0..88_200)
        .map(|i| {
            let t = i as f32 * 440.0 * std::f32::consts::TAU / 44_100.0;
            (t.sin() * 0.5, t.cos() * 0.5)
        })
        .collect();
    engine
        .load_music(make_wav_f32_stereo(44_100, &music_frames))
        .unwrap();

    // 4 short hit sounds (100 ms each) mixed concurrently.
    let sfx_frames: Vec<(f32, f32)> = (0..4_800).map(|_| (0.2, 0.2)).collect();
    let sfx_id = engine
        .load_sample(make_wav_f32_stereo(device_rate, &sfx_frames))
        .unwrap();

    engine.set_rate(1.5);
    engine.play();

    let mut out = vec![0.0f32; buffer_frames as usize * 2];
    let iterations = 10_000u64;

    // Warm up
    for _ in 0..200 {
        dev.step_into(&mut out);
    }

    let mut max_ns = 0u128;
    let t0 = Instant::now();
    for i in 0..iterations {
        if i % 10 == 0 {
            engine.seek(0.0);
            engine.play_sample(sfx_id, 0.7);
            engine.play_sample(sfx_id, 0.5);
            engine.play_sample(sfx_id, 0.4);
            engine.play_sample(sfx_id, 0.3);
        }
        let c0 = Instant::now();
        dev.step_into(&mut out);
        let dt = c0.elapsed().as_nanos();
        if dt > max_ns {
            max_ns = dt;
        }
        std::hint::black_box(&out);
    }
    let total = t0.elapsed();
    let avg_us = total.as_secs_f64() * 1e6 / iterations as f64;
    let budget_us = f64::from(buffer_frames) / f64::from(device_rate) * 1e6;

    println!(
        "Mixer benchmark [{speed_mode:?}] ({iterations} callbacks, {buffer_frames} frames @ {device_rate} Hz stereo, 44.1k->48k @ 1.5x + 4 voices):"
    );
    println!("  avg callback time: {:.3} us ({:.4}% of {:.0} us budget)", avg_us, avg_us / budget_us * 100.0, budget_us);
    println!("  max callback time: {:.3} us", max_ns as f64 / 1000.0);
}
