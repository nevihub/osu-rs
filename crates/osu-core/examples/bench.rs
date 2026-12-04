//! Rough speed numbers: load plus build of one map, and `Slider::position_at`.
//!
//! `cargo run --release -p osu-core --example bench -- reference/maps/long_hard.osu`

use std::hint::black_box;
use std::time::Instant;

use osu_core::{load_playable, Mods};

fn main() {
    let path = std::env::args().nth(1).unwrap_or_else(|| "reference/maps/long_hard.osu".into());
    let bytes = std::fs::read(&path).unwrap_or_else(|e| panic!("cannot read {path}: {e}"));
    let mods = Mods::none();

    // Load and build, best and median of many runs.
    let runs = 200;
    let mut times: Vec<f64> = (0..runs)
        .map(|_| {
            let t = Instant::now();
            let map = load_playable(black_box(&bytes), &mods).expect("load");
            black_box(&map);
            t.elapsed().as_secs_f64() * 1e3
        })
        .collect();
    times.sort_by(|a, b| a.total_cmp(b));
    let map = load_playable(&bytes, &mods).expect("load");
    let sliders: Vec<_> = map.objects.iter().filter_map(|o| o.as_slider()).collect();
    println!(
        "{path}: {} bytes, {} objects, {} sliders; load+build over {runs} runs: min {:.3} ms, median {:.3} ms",
        bytes.len(),
        map.objects.len(),
        sliders.len(),
        times[0],
        times[runs / 2]
    );

    // position_at over every slider at 1000 progress values.
    let steps = 1000;
    let reps = 200;
    let mut sink = 0.0f32;
    let t = Instant::now();
    for _ in 0..reps {
        for s in &sliders {
            for k in 0..steps {
                let v = s.path.position_at(black_box(k as f64 / steps as f64));
                sink += v.x + v.y;
            }
        }
    }
    let calls = (reps * sliders.len() * steps) as f64;
    println!("position_at: {:.1} ns per call over {calls:.0} calls (checksum {sink})", t.elapsed().as_secs_f64() * 1e9 / calls);
}
