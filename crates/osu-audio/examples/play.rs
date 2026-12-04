//! Plays an audio file for 10 seconds on the real output device, printing
//! `AudioStats`, a 1-second table of clock time vs. wall time, and tight-loop
//! `Clock::now_ms()` step statistics.
//!
//! Usage:
//!   cargo run -p osu-audio --example play -- <audio file> [--rate 1.5] [--keep-pitch | --resample] [--buffer-frames N]
//!
//! `--keep-pitch` (the default) stretches time and keeps the pitch; `--resample` changes
//! pitch with speed.

use std::env;
use std::fs;
use std::path::PathBuf;
use std::thread;
use std::time::{Duration, Instant};

use osu_audio::{AudioConfig, AudioEngine, BackendPreference, SpeedMode};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args: Vec<String> = env::args().skip(1).collect();
    if args.is_empty() {
        eprintln!(
            "Usage: play <audio file> [--rate 1.5] [--keep-pitch | --resample] [--buffer-frames N] [--exclusive | --plain-shared | --cpal]"
        );
        std::process::exit(2);
    }

    let mut file_path: Option<PathBuf> = None;
    let mut rate: f64 = 1.0;
    let mut buffer_frames: Option<u32> = None;
    let mut speed_mode = SpeedMode::PreservePitch;
    let mut exclusive = false;
    let mut backend = BackendPreference::Auto;

    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--rate" => {
                i += 1;
                rate = args
                    .get(i)
                    .ok_or("--rate requires a value")?
                    .parse::<f64>()?;
            }
            "--keep-pitch" => speed_mode = SpeedMode::PreservePitch,
            "--resample" => speed_mode = SpeedMode::Resample,
            "--exclusive" => exclusive = true,
            "--plain-shared" => backend = BackendPreference::WasapiShared,
            "--cpal" => backend = BackendPreference::Cpal,
            "--buffer-frames" => {
                i += 1;
                buffer_frames = Some(
                    args.get(i)
                        .ok_or("--buffer-frames requires a value")?
                        .parse::<u32>()?,
                );
            }
            other if !other.starts_with("--") && file_path.is_none() => {
                file_path = Some(PathBuf::from(other));
            }
            other => {
                return Err(format!("unexpected argument: {other}").into());
            }
        }
        i += 1;
    }

    let path = file_path.ok_or("missing audio file path")?;
    let bytes = fs::read(&path)?;

    let cfg = AudioConfig {
        buffer_frames,
        speed_mode,
        exclusive,
        backend,
        ..AudioConfig::default()
    };
    let engine = AudioEngine::new(cfg)?;
    let info = engine.load_music(bytes)?;
    engine.set_rate(rate);

    println!(
        "Loaded {}: {} Hz, {} ch, {} frames ({:.2} ms), encoder_delay={:?}",
        path.display(),
        info.sample_rate,
        info.channels,
        info.frames,
        info.duration_ms,
        info.encoder_delay_frames,
    );

    let clock = engine.clock();
    engine.seek(0.0);
    engine.play();
    let wall_start = Instant::now();

    println!("speed mode: {speed_mode:?}, rate {rate}");
    println!();
    println!(
        "{:>9} | {:>10} | {:>11} | {:>9} | {:>9}",
        "wall_ms", "clock_ms", "wall*rate", "diff_ms", "callbacks"
    );
    println!("{}", "-".repeat(60));

    let mut tight_reads: u64 = 0;
    let mut tight_sum_ms: f64 = 0.0;
    let mut tight_max_step_ms: f64 = 0.0;
    let mut tight_min_step_ms: f64 = f64::INFINITY;
    let mut backward_steps: u64 = 0;

    for sec in 0..=10u64 {
        let target = Duration::from_secs(sec);
        if sec == 5 {
            // Run a 1-second tight loop across ~100 real audio callbacks (4s -> 5s)
            // to measure consecutive `now_ms()` steps and verify strict monotonicity.
            let mut prev = clock.now_ms();
            while wall_start.elapsed() < target {
                let cur = clock.now_ms();
                let step = cur - prev;
                if step < 0.0 {
                    backward_steps += 1;
                }
                if step > tight_max_step_ms {
                    tight_max_step_ms = step;
                }
                if step < tight_min_step_ms {
                    tight_min_step_ms = step;
                }
                tight_sum_ms += step;
                tight_reads += 1;
                prev = cur;
            }
        } else if let Some(rem) = target.checked_sub(wall_start.elapsed()) {
            thread::sleep(rem);
        }

        let wall_ms = wall_start.elapsed().as_secs_f64() * 1000.0;
        let clock_ms = clock.now_ms();
        let expected_ms = wall_ms * rate;
        let diff_ms = clock_ms - expected_ms;
        let stats = engine.stats();
        println!(
            "{:>9.2} | {:>10.2} | {:>11.2} | {:>+9.3} | {:>9}",
            wall_ms, clock_ms, expected_ms, diff_ms, stats.callback_count
        );
    }

    let stats = engine.stats();
    engine.pause();

    let avg_step_ms = if tight_reads > 0 {
        tight_sum_ms / tight_reads as f64
    } else {
        0.0
    };

    println!();
    println!("AudioStats:");
    println!("  device_name:         {}", stats.device_name);
    println!("  output_path:         {}", stats.output_path);
    println!("  fallback_reason:     {:?}", stats.fallback_reason);
    println!("  sample_rate:         {} Hz", stats.sample_rate);
    println!("  channels:            {}", stats.channels);
    println!(
        "  period_frames:       {} frames ({:.3} ms)",
        stats.period_frames, stats.period_ms
    );
    println!(
        "  buffer_frames:       {} frames ({:.3} ms)",
        stats.buffer_frames,
        f64::from(stats.buffer_frames) / f64::from(stats.sample_rate) * 1000.0
    );
    println!("  output_delay_ms:     {:.3} ms", stats.output_delay_ms);
    println!("  callback_count:      {}", stats.callback_count);
    println!("  max_callback_gap_ms: {:.3} ms", stats.max_callback_gap_ms);
    println!("  stream_error:        {:?}", stats.stream_error);
    println!();
    println!("Tight-loop Clock::now_ms() (1s across live callbacks):");
    println!("  reads:               {}", tight_reads);
    println!("  min_step_ms:         {:.6} ms (backward_steps={})", tight_min_step_ms, backward_steps);
    println!("  avg_step_ms:         {:.6} ms ({:.3} ns/read)", avg_step_ms, avg_step_ms * 1_000_000.0 / rate.max(1e-9));
    println!("  max_step_ms:         {:.6} ms", tight_max_step_ms);

    Ok(())
}
