//! Runs the default output path on the real device for 5 s with everything muted
//! (master volume 0), exercising music at 1.25x, one-shot sounds and two loops, and
//! prints the stats, the clock against the wall clock, and any stream error.
//!
//!   cargo run --release -p osu-audio --example silent_run

use std::time::{Duration, Instant};

use osu_audio::{AudioConfig, AudioEngine};

fn wav(rate: u32, frames: usize, f: impl Fn(usize) -> f32) -> Vec<u8> {
    let data = frames * 8;
    let mut o = Vec::new();
    o.extend_from_slice(b"RIFF");
    o.extend_from_slice(&(36 + data as u32).to_le_bytes());
    o.extend_from_slice(b"WAVEfmt ");
    o.extend_from_slice(&16u32.to_le_bytes());
    for v in [3u16, 2] {
        o.extend_from_slice(&v.to_le_bytes());
    }
    o.extend_from_slice(&rate.to_le_bytes());
    o.extend_from_slice(&(rate * 8).to_le_bytes());
    o.extend_from_slice(&8u16.to_le_bytes());
    o.extend_from_slice(&32u16.to_le_bytes());
    o.extend_from_slice(b"data");
    o.extend_from_slice(&(data as u32).to_le_bytes());
    for i in 0..frames {
        let v = f(i);
        o.extend_from_slice(&v.to_le_bytes());
        o.extend_from_slice(&v.to_le_bytes());
    }
    o
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let engine = AudioEngine::new(AudioConfig::default())?;
    engine.set_volumes(0.0, 0.0, 0.0); // everything muted: this run only plays silence
    let tone = |i: usize| (i as f32 * 0.1).sin() * 0.3;
    engine.load_music(wav(44_100, 44_100 * 10, tone))?;
    let hit = engine.load_sample(wav(44_100, 4_410, tone))?;
    let slide = engine.load_sample(wav(22_050, 11_025, tone))?;
    engine.set_rate(1.25);
    engine.seek(0.0);
    engine.play();
    let clock = engine.clock();
    let loops = [
        engine.start_loop(slide, 1.0, -0.5, 1.0).ok_or("no loop slot")?,
        engine.start_loop(slide, 1.0, 0.5, 1.5).ok_or("no loop slot")?,
    ];
    let t0 = Instant::now();
    let mut next_print = 0u64;
    let mut max_dev = 0.0f64;
    while t0.elapsed() < Duration::from_secs(5) {
        let wall = t0.elapsed().as_secs_f64() * 1000.0;
        engine.play_sample_with(hit, 1.0, 0.3);
        for (j, h) in loops.iter().enumerate() {
            engine.set_loop_ratio(*h, 1.0 + (wall / 5000.0) as f32 + j as f32 * 0.2);
        }
        if let Some(r) = engine.recover() {
            println!("recover attempted: {r:?}");
        }
        let c = clock.now_ms();
        if wall > 500.0 {
            max_dev = max_dev.max((c - 1.25 * wall).abs());
        }
        if wall as u64 >= next_print {
            println!("t={wall:7.1} ms  clock={c:8.1} ms  (1.25 x wall = {:8.1})", 1.25 * wall);
            next_print += 1000;
        }
        std::thread::sleep(Duration::from_millis(7));
    }
    for h in loops {
        engine.stop_loop(h);
    }
    std::thread::sleep(Duration::from_millis(50));
    let st = engine.stats();
    println!("stats: {st:#?}");
    println!("max |clock - 1.25 * wall| after 0.5 s: {max_dev:.2} ms (includes the wall clock's own phase)");
    println!("stream_error: {:?}", engine.stream_error());
    assert!(engine.stream_error().is_none(), "stream error on the real device");
    assert!(st.callback_count > 100, "too few callbacks: {}", st.callback_count);
    Ok(())
}
