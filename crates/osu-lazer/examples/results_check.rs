//! Runs the results screen (`osu_lazer::results`) headless on the oracle's made-up score and writes a tree dump in the oracle's JSON shape.
//!
//! ```text
//! cargo run --release -p osu-lazer --example results_check -- <out.json> <width> <height> [--times 0,100,500,2000] [--script <script.json>] [--perf <frames>]
//! python -I crates/osu-lazer/check/results_subset.py <oracle dump.json> <out golden subset.json>
//! python -I tools/ui-compare/ui_compare.py tree <golden subset.json> <out.json>
//! ```
//!
//! `--script` takes `{"events": [{"t": 3000, "type": "key", "key": "Enter"}, ...]}` (move, click, key, scroll). `--player` shows the
//! screen as after a play (flair, retry button). `--events` gives the score made-up hit events. `--perf <frames>` runs that many more frames after the last time and prints the mean cost
//! of one frame.

use osu_lazer::results::screen::ScreenConfig;
use osu_lazer::results::slice::{oracle_score, ResultsSlice, SliceConfig};
use osu_lazer::results::Config;
use std::path::PathBuf;

fn main() {
    let args: Vec<String> = std::env::args().collect();
    if args.len() < 4 {
        eprintln!("usage: results_check <out.json> <width> <height> [--times 0,100,500,2000] [--script file] [--player] [--events] [--perf frames]");
        std::process::exit(2);
    }
    let out = PathBuf::from(&args[1]);
    let width: u32 = args[2].parse().expect("width");
    let height: u32 = args[3].parse().expect("height");
    let flag = |name: &str| args.iter().position(|a| a == name).map(|i| args[i + 1].clone());
    let times: Vec<f64> = match flag("--times") {
        Some(s) => s.split(',').map(|t| t.parse().expect("time")).collect(),
        None => vec![0.0, 100.0, 500.0, 2000.0],
    };
    let end = times.iter().cloned().fold(0.0, f64::max);
    let script: serde_json::Value = match flag("--script") {
        Some(f) => serde_json::from_str(&std::fs::read_to_string(f).expect("script file")).expect("script json"),
        None => serde_json::Value::Null,
    };
    let player = args.iter().any(|a| a == "--player");
    let mut score = oracle_score();
    if let Some(map) = flag("--hit-events") {
        // the oracle's `ui-tree results --hit-events` over the map `map`
        score.hit_events = osu_lazer::results::slice::synthetic_hit_events(&std::fs::read(map).expect("map file"));
    }
    if args.iter().any(|a| a == "--events") {
        // 200 made-up hit events (a deterministic spread of offsets) so the statistics panel has a timing distribution
        for i in 0..200u32 {
            let offset = ((i * 37) % 61) as f64 - 30.0;
            let result = if offset.abs() < 25.0 { osu_judge::HitResult::Great } else { osu_judge::HitResult::Ok };
            score.hit_events.push(osu_lazer::results::data::HitEvent { time_offset: offset, result, timed: true, windows: true, gameplay_rate: 1.0, position: None, object_end: osu_core::Vec2::ZERO, last_object_end: None });
        }
    }
    let screen = ScreenConfig { has_player: player, allow_retry: player, ..ScreenConfig::default() };
    let cfg = SliceConfig {
        width,
        height,
        snapshot_times: times,
        assets: PathBuf::from(".assets/lazer"),
        script,
        score,
        screen,
        // the oracle's host prints "Played on" in 24-hour time
        config: Config { prefer_unicode: false, prefer_24_hour: true },
    };
    let mut slice = ResultsSlice::new(cfg);
    slice.run(end);
    slice.write_document(&out).expect("write the dump");
    println!("{}: {} snapshots, {} events, {} samples", out.display(), slice.snapshots.len(), slice.events.len(), slice.samples.len());
    if let Some(frames) = flag("--perf") {
        let frames: usize = frames.parse().expect("frames");
        let start = std::time::Instant::now();
        let mut t = end;
        for _ in 0..frames {
            t += osu_lazer::slice::STEP_MS;
            slice.step(t);
        }
        let per = start.elapsed().as_secs_f64() * 1000.0 / frames as f64;
        println!("perf: {frames} frames after t={end}: {per:.4} ms per frame ({} nodes)", slice.tree.node_count());
    }
}
