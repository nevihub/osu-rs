//! Silent hardware probe for all output paths and a 10-second clock drift/monotonicity check.
//!
//! Plays strictly SILENCE (no music loaded, volumes zeroed) so it is safe to run
//! on an occupied desktop.
//!
//! Usage:
//!   cargo run -p osu-audio --example probe_paths [--skip-clock] [--only <default|plain|exclusive|cpal>]

use std::env;
use std::thread;
use std::time::{Duration, Instant};

use osu_audio::{AudioConfig, AudioEngine, BackendPreference};

struct PathSpec {
    key: &'static str,
    label: &'static str,
    cfg: AudioConfig,
}

fn run_silent_probe(spec: &PathSpec, duration: Duration) {
    println!("=== {} ===", spec.label);
    let engine = match AudioEngine::new(spec.cfg.clone()) {
        Ok(e) => e,
        Err(err) => {
            println!("  OPEN FAILED: {err}");
            println!();
            return;
        }
    };

    // Ensure absolute silence.
    engine.set_volumes(0.0, 0.0, 0.0);
    engine.play();
    thread::sleep(duration);
    let stats = engine.stats();
    engine.pause();

    let buf_ms = f64::from(stats.buffer_frames) / f64::from(stats.sample_rate.max(1)) * 1000.0;
    println!("  device_name:         {}", stats.device_name);
    println!("  output_path:         {}", stats.output_path);
    println!("  fallback_reason:     {:?}", stats.fallback_reason);
    println!("  sample_rate:         {} Hz ({} ch)", stats.sample_rate, stats.channels);
    println!(
        "  period:              {} frames ({:.3} ms)",
        stats.period_frames, stats.period_ms
    );
    println!(
        "  buffer:              {} frames ({:.3} ms)",
        stats.buffer_frames, buf_ms
    );
    println!("  clock_delay_ms:      {:.3} ms", stats.output_delay_ms);
    println!("  raw_mode:            {}", stats.raw_mode);
    println!("  callbacks:           {}", stats.callback_count);
    println!("  max_callback_gap_ms: {:.3} ms", stats.max_callback_gap_ms);
    println!("  stream_error:        {:?}", stats.stream_error);
    println!();
}

fn run_ten_second_clock_check() -> Result<(), Box<dyn std::error::Error>> {
    println!("=== 10-second silent clock check (default low-latency shared path) ===");
    let engine = AudioEngine::new(AudioConfig::default())?;
    engine.set_volumes(0.0, 0.0, 0.0);

    // Let the stream start and settle its steady-state latency (~0.5 s) before timing.
    thread::sleep(Duration::from_millis(600));

    let clock = engine.clock();
    engine.seek(0.0);
    engine.play();
    let wall_start = Instant::now();

    let mut reads: u64 = 0;
    let mut backward_steps: u64 = 0;
    let mut largest_backward_ms: f64 = 0.0;
    let mut max_abs_drift_ms: f64 = 0.0;
    let mut prev = clock.now_ms();

    println!(
        "  {:>9} | {:>10} | {:>+9} | {:>9} | {:>9}",
        "wall_ms", "clock_ms", "drift_ms", "delay_ms", "callbacks"
    );
    println!("  {}", "-".repeat(58));

    for sec in 1..=10u64 {
        let target = Duration::from_secs(sec);
        while wall_start.elapsed() < target {
            let cur = clock.now_ms();
            let step = cur - prev;
            if step < 0.0 {
                backward_steps += 1;
                largest_backward_ms = largest_backward_ms.max(-step);
            }
            prev = cur;
            reads += 1;
            // Yield lightly between polls (~1000+ Hz without burning 100% CPU for 10s).
            if reads.is_multiple_of(64) {
                thread::sleep(Duration::from_micros(250));
            }
        }

        let wall_ms = wall_start.elapsed().as_secs_f64() * 1000.0;
        let clock_ms = clock.now_ms();
        let drift_ms = clock_ms - wall_ms;
        max_abs_drift_ms = max_abs_drift_ms.max(drift_ms.abs());
        let stats = engine.stats();
        println!(
            "  {:>9.2} | {:>10.2} | {:>+9.3} | {:>9.3} | {:>9}",
            wall_ms, clock_ms, drift_ms, stats.output_delay_ms, stats.callback_count
        );
    }

    let final_wall_ms = wall_start.elapsed().as_secs_f64() * 1000.0;
    let final_clock_ms = clock.now_ms();
    let final_drift_ms = final_clock_ms - final_wall_ms;
    let stats = engine.stats();
    engine.pause();

    println!();
    println!("  path:                {}", stats.output_path);
    println!("  period:              {} frames ({:.3} ms)", stats.period_frames, stats.period_ms);
    println!("  buffer:              {} frames", stats.buffer_frames);
    println!("  clock_delay_ms:      {:.3} ms", stats.output_delay_ms);
    println!("  total_reads:         {reads}");
    println!("  backward_steps:      {backward_steps} (largest_backward_ms={largest_backward_ms:.6})");
    println!("  final_drift_ms:      {final_drift_ms:+.3} ms");
    println!("  max_abs_drift_ms:    {max_abs_drift_ms:.3} ms");
    println!("  stream_error:        {:?}", stats.stream_error);
    Ok(())
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args: Vec<String> = env::args().skip(1).collect();
    let mut skip_clock = false;
    let mut only: Option<String> = None;

    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--skip-clock" => skip_clock = true,
            "--only" => {
                i += 1;
                only = Some(args.get(i).ok_or("--only requires a value")?.clone());
            }
            other => return Err(format!("unexpected argument: {other}").into()),
        }
        i += 1;
    }

    // Order: run 10 ms shared paths (cpal, plain IAudioClient) BEFORE IAudioClient3 so
    // Windows's shared audio engine is not still latched to the 2.67 ms low-latency period
    // when measuring plain shared mode.
    let specs = [
        PathSpec {
            key: "cpal",
            label: "cpal fallback",
            cfg: AudioConfig {
                backend: BackendPreference::Cpal,
                ..AudioConfig::default()
            },
        },
        PathSpec {
            key: "plain",
            label: "Plain WASAPI IAudioClient shared",
            cfg: AudioConfig {
                backend: BackendPreference::WasapiShared,
                ..AudioConfig::default()
            },
        },
        PathSpec {
            key: "default",
            label: "Default (WASAPI IAudioClient3 low-latency shared)",
            cfg: AudioConfig::default(),
        },
        PathSpec {
            key: "noraw",
            label: "IAudioClient3 low-latency shared, normal stream (no RAW option)",
            cfg: AudioConfig {
                raw_mode: false,
                ..AudioConfig::default()
            },
        },
        PathSpec {
            key: "exclusive",
            label: "WASAPI Exclusive (opt-in)",
            cfg: AudioConfig {
                exclusive: true,
                ..AudioConfig::default()
            },
        },
    ];

    for spec in &specs {
        if only.as_deref().is_some_and(|k| k != spec.key) {
            continue;
        }
        run_silent_probe(spec, Duration::from_secs(3));
        // Brief pause between streams so Windows releases exclusive/shared handles cleanly.
        thread::sleep(Duration::from_millis(250));
    }

    if !skip_clock && only.is_none() {
        run_ten_second_clock_check()?;
    }

    Ok(())
}
