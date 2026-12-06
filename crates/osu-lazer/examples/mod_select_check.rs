//! Runs the mod select overlay and its footer (lazer's, ported on `osu-ui`) headless and writes a tree dump in the oracle's JSON shape.
//!
//! ```text
//! cargo run --release -p osu-lazer --example mod_select_check -- <out.json> <width> <height> [--times 0,300,3000] [--script <script.json>]
//! python -I tools/ui-compare/ui_compare.py tree <oracle mod-select.json> <out.json>
//! ```
//!
//! The oracle side: `lazer-oracle ui-tree mod-select --map reference/maps/linear.osu --times ... --size WxH -o <golden>`.

use osu_lazer::mod_select::slice::{ModSelectSlice, SliceConfig, ORACLE_MAP};
use std::path::PathBuf;

fn main() {
    let args: Vec<String> = std::env::args().collect();
    if args.len() < 4 {
        eprintln!("usage: mod_select_check <out.json> <width> <height> [--times a,b,c] [--script file]");
        std::process::exit(2);
    }
    let out = PathBuf::from(&args[1]);
    let width: u32 = args[2].parse().expect("width");
    let height: u32 = args[3].parse().expect("height");
    let flag = |name: &str| args.iter().position(|a| a == name).map(|i| args[i + 1].clone());
    let times: Vec<f64> = match flag("--times") {
        Some(s) => s.split(',').map(|t| t.parse().expect("time")).collect(),
        None => vec![0.0, 100.0, 300.0, 600.0, 1000.0, 3000.0],
    };
    let end = times.iter().cloned().fold(0.0, f64::max);
    let script: serde_json::Value = match flag("--script") {
        Some(f) => serde_json::from_str(&std::fs::read_to_string(f).expect("script file")).expect("script json"),
        None => serde_json::Value::Null,
    };
    let assets = PathBuf::from(".assets/lazer");
    let mut slice = ModSelectSlice::new(SliceConfig { width, height, snapshot_times: times, assets, script, map: ORACLE_MAP });
    slice.run(end);
    slice.write_document(&out, "mod-select").expect("write the dump");
    println!("{}: {} snapshots, selected {:?}", out.display(), slice.snapshots.len(), slice.selected_log);
}
