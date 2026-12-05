//! Runs the `DialogOverlay` with a `ConfirmExitDialog` (lazer's, ported on `osu-ui`) headless and writes a tree dump in the oracle's JSON shape.
//!
//! ```text
//! cargo run --release -p osu-lazer --example dialog_check -- <out.json> <width> <height> [--times 0,300,800] [--script <script.json>]
//! python -I tools/ui-compare/ui_compare.py tree <oracle dialog.json> <out.json>
//! ```
//!
//! The oracle side: `lazer-oracle ui-tree dialog --times ... --size WxH -o <golden>` (the `dialog` target pushes the dialog at t = 0).

use osu_lazer::dialog_slice::{DialogSlice, SliceConfig};
use osu_ui::icons::IconStore;
use std::path::PathBuf;

fn main() {
    let args: Vec<String> = std::env::args().collect();
    if args.len() < 4 {
        eprintln!("usage: dialog_check <out.json> <width> <height> [--times a,b,c] [--script file]");
        std::process::exit(2);
    }
    let out = PathBuf::from(&args[1]);
    let width: u32 = args[2].parse().expect("width");
    let height: u32 = args[3].parse().expect("height");
    let flag = |name: &str| args.iter().position(|a| a == name).map(|i| args[i + 1].clone());
    let times: Vec<f64> = match flag("--times") {
        Some(s) => s.split(',').map(|t| t.parse().expect("time")).collect(),
        None => vec![0.0, 300.0, 800.0, 1600.0, 3000.0],
    };
    let end = times.iter().cloned().fold(0.0, f64::max);
    let script: serde_json::Value = match flag("--script") {
        Some(f) => serde_json::from_str(&std::fs::read_to_string(f).expect("script file")).expect("script json"),
        None => serde_json::Value::Null,
    };
    let assets = PathBuf::from(".assets/lazer");
    let icon = IconStore::load(&assets).expect("icon fonts").solid('\u{f071}');
    let mut slice = DialogSlice::new(SliceConfig { width, height, snapshot_times: times, assets, script, push_at: Some(0.0) });
    slice.run(end, icon);
    slice.write_document(&out, "dialog").expect("write the dump");
    println!("{}: {} snapshots, answers {:?}, samples {:?}", out.display(), slice.snapshots.len(), slice.answers.borrow(), slice.samples);
}
