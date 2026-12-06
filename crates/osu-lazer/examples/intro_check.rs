//! Runs lazer's intro sequence (`osu_lazer::main_menu::intro`) headless and writes a tree dump in the oracle's JSON shape.
//!
//! ```text
//! cargo run --release -p osu-lazer --example intro_check -- <out.json> <width> <height> [--times 0,250,450] [--icons RulesetOsu,RulesetTaiko]
//! python -I tools/ui-compare/ui_compare.py tree <oracle intro.json> <out.json>
//! ```

use osu_lazer::main_menu::intro_slice::{IntroSlice, IntroSliceConfig};
use std::path::PathBuf;

fn main() {
    let args: Vec<String> = std::env::args().collect();
    if args.len() < 4 {
        eprintln!("usage: intro_check <out.json> <width> <height> [--times 0,250] [--icons RulesetOsu]");
        std::process::exit(2);
    }
    let out = PathBuf::from(&args[1]);
    let width: u32 = args[2].parse().expect("width");
    let height: u32 = args[3].parse().expect("height");
    let flag = |name: &str| args.iter().position(|a| a == name).map(|i| args[i + 1].clone());
    let times: Vec<f64> = match flag("--times") {
        Some(s) => s.split(',').map(|t| t.parse().expect("time")).collect(),
        None => vec![0.0, 250.0, 450.0, 750.0, 950.0, 1100.0, 1300.0, 1500.0, 1700.0, 1900.0, 2100.0, 2500.0, 2900.0, 3050.0, 3500.0],
    };
    let end = times.iter().cloned().fold(0.0, f64::max);
    let icons: Vec<String> = flag("--icons").map(|s| s.split(',').map(str::to_string).collect()).unwrap_or_else(|| vec!["RulesetOsu".to_string()]);
    let cfg = IntroSliceConfig { width, height, snapshot_times: times, assets: PathBuf::from(".assets/lazer"), ruleset_icons: icons };
    let mut slice = IntroSlice::new(cfg);
    slice.run(end);
    slice.write_document(&out).expect("write the dump");
    println!("{}: {} snapshots, {:?} events", out.display(), slice.snapshots.len(), slice.events);
}
