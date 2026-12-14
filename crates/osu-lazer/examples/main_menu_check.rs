//! Runs the main menu (`osu_lazer::main_menu`) headless and writes a tree dump and trace in the oracle's JSON shape.
//!
//! ```text
//! cargo run --release -p osu-lazer --example main_menu_check -- <out.json> <width> <height> [--target main-menu-top] [--times 0,1000,3000] [--script <script.json>]
//! python -I crates/osu-lazer/check/mm_subset.py <oracle dump.json> <out golden subset.json>
//! python -I tools/ui-compare/ui_compare.py tree <golden subset.json> <out.json>
//! ```
//!
//! Targets: `main-menu`, `main-menu-top`, `main-menu-play`, `main-menu-logo`, `main-menu-logo-top` (the oracle's `ui-tree` targets). With
//! `--script tools/lazer-oracle/scripts/main-menu-events.json` the trace is written too (`ui_compare.py trace`).
//! `--grey` greys out the buttons this client cannot serve (the oracle has none greyed). `--perf <frames>` runs that many more frames after the last time and prints the mean cost of one frame.

use osu_lazer::main_menu::slice::{MainMenuSlice, SliceConfig, Target};
use std::path::PathBuf;

fn main() {
    let args: Vec<String> = std::env::args().collect();
    if args.len() < 4 {
        eprintln!("usage: main_menu_check <out.json> <width> <height> [--target main-menu] [--times 0,1000,3000] [--script file] [--perf frames] [--grey]");
        std::process::exit(2);
    }
    let out = PathBuf::from(&args[1]);
    let width: u32 = args[2].parse().expect("width");
    let height: u32 = args[3].parse().expect("height");
    let flag = |name: &str| args.iter().position(|a| a == name).map(|i| args[i + 1].clone());
    let target = Target::parse(&flag("--target").unwrap_or_else(|| "main-menu".into())).expect("target");
    let times: Vec<f64> = match flag("--times") {
        Some(s) => s.split(',').map(|t| t.parse().expect("time")).collect(),
        None => vec![0.0, 1000.0, 3000.0],
    };
    let end = times.iter().cloned().fold(0.0, f64::max);
    let script: serde_json::Value = match flag("--script") {
        Some(f) => serde_json::from_str(&std::fs::read_to_string(f).expect("script file")).expect("script json"),
        None => serde_json::Value::Null,
    };
    let cfg = SliceConfig { width, height, target, snapshot_times: times, assets: PathBuf::from(".assets/lazer"), script, grey_unavailable: args.iter().any(|a| a == "--grey"), menu_tips: !args.iter().any(|a| a == "--tips-off") };
    let mut slice = MainMenuSlice::new(cfg);
    slice.run(end);
    slice.write_document(&out).expect("write the dump");
    println!("{}: {} snapshots, {} trace entries", out.display(), slice.snapshots.len(), slice.trace.len());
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
