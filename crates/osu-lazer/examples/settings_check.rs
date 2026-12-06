//! Runs the settings panel (lazer's `SettingsPanel` with osu-rs's sections, ported on `osu-ui`) headless and writes a tree dump in the oracle's
//! JSON shape.
//!
//! ```text
//! cargo run --release -p osu-lazer --example settings_check -- <out.json> <width> <height> [--times 1500,3000] [--script <script.json>]
//! python -I tools/ui-compare/ui_compare.py tree <oracle settings.json> <out.json>
//! ```
//!
//! The oracle side: `lazer-oracle ui-tree settings --only-present --times ... --size WxH -o <golden>`.

use osu_lazer::settings::slice::{oracle_model, SettingsSlice, SliceConfig};
use std::path::PathBuf;

fn main() {
    let args: Vec<String> = std::env::args().collect();
    if args.len() < 4 {
        eprintln!("usage: settings_check <out.json> <width> <height> [--times a,b,c] [--script file]");
        std::process::exit(2);
    }
    let out = PathBuf::from(&args[1]);
    let width: u32 = args[2].parse().expect("width");
    let height: u32 = args[3].parse().expect("height");
    let flag = |name: &str| args.iter().position(|a| a == name).map(|i| args[i + 1].clone());
    let times: Vec<f64> = match flag("--times") {
        Some(s) => s.split(',').map(|t| t.parse().expect("time")).collect(),
        None => vec![1500.0, 3000.0],
    };
    let end = times.iter().cloned().fold(0.0, f64::max);
    let script: serde_json::Value = match flag("--script") {
        Some(f) => serde_json::from_str(&std::fs::read_to_string(f).expect("script file")).expect("script json"),
        None => serde_json::Value::Null,
    };
    let assets = PathBuf::from(".assets/lazer");
    let mut slice = SettingsSlice::new(SliceConfig { width, height, snapshot_times: times, assets, script }, oracle_model());
    slice.run(end);
    slice.write_document(&out, "settings").expect("write the dump");
    println!("{}: {} snapshots", out.display(), slice.snapshots.len());
}
