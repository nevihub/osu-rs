//! Runs the player loader (`osu_lazer::player_loader`) headless and writes a tree dump in the oracle's JSON shape.
//!
//! ```text
//! cargo run --release -p osu-lazer --example player_loader_check -- <out.json> <width> <height> [--times 0,100,500,1000,2000] [--map reference/maps/linear.osu] [--load-ms 0]
//! python -I tools/ui-compare/ui_compare.py tree <golden player-loader.json> <out.json>
//! ```
//!
//! `--quick` builds the loader for a quick restart, `--skip` for the optional skip-waiting practice path; `--events` lists the events.
//! `--perf <frames>` runs that many more frames after the last time and prints the mean cost of one frame.

use osu_lazer::player_loader::slice::{PlayerLoaderSlice, SliceConfig};
use osu_lazer::player_loader::LoaderConfig;
use std::path::PathBuf;

fn main() {
    let args: Vec<String> = std::env::args().collect();
    if args.len() < 4 {
        eprintln!("usage: player_loader_check <out.json> <width> <height> [--times 0,100,500,1000,2000] [--map file.osu] [--load-ms ms] [--perf frames] [--events] [--quick] [--skip]");
        std::process::exit(2);
    }
    let out = PathBuf::from(&args[1]);
    let width: u32 = args[2].parse().expect("width");
    let height: u32 = args[3].parse().expect("height");
    let flag = |name: &str| args.iter().position(|a| a == name).map(|i| args[i + 1].clone());
    let times: Vec<f64> = match flag("--times") {
        Some(s) => s.split(',').map(|t| t.parse().expect("time")).collect(),
        None => vec![0.0, 100.0, 500.0, 1000.0, 2000.0],
    };
    let end = times.iter().cloned().fold(0.0, f64::max);
    let map = PathBuf::from(flag("--map").unwrap_or_else(|| "reference/maps/linear.osu".into()));
    let player_load_ms: f64 = flag("--load-ms").map(|s| s.parse().expect("ms")).unwrap_or(0.0);
    let cfg = SliceConfig { width, height, snapshot_times: times, assets: PathBuf::from(".assets/lazer"), map, player_load_ms, config: LoaderConfig { quick_restart: args.iter().any(|a| a == "--quick"), skip_waiting: args.iter().any(|a| a == "--skip"), ..LoaderConfig::default() } };
    // what the app pays once at start-up (fonts, pictures) and what a screen build costs after that
    let startup = std::time::Instant::now();
    let fonts = osu_lazer::main_menu::events::load_fonts(&cfg.assets);
    let fonts_ms = startup.elapsed().as_secs_f64() * 1000.0;
    let pictures = osu_lazer::player_loader::LoaderAssets::load(&cfg.assets);
    println!("start-up: fonts {fonts_ms:.2} ms, pictures {:.2} ms", startup.elapsed().as_secs_f64() * 1000.0 - fonts_ms);
    {
        let mut tree = osu_ui::Tree::new();
        tree.set_fonts(fonts);
        let mut input = osu_ui::InputManager::new();
        let root = tree.root();
        tree.set_size(root, osu_ui::v2(width as f32, height as f32));
        let beatmap = osu_lazer::player_loader::slice::read_beatmap(&cfg.map);
        let t = std::time::Instant::now();
        let mut screen = osu_lazer::player_loader::PlayerLoaderScreen::build_with(&mut tree, &mut input, root, &pictures, &beatmap, &osu_lazer::player_loader::LoaderSettings::default(), cfg.config, None, width as f32);
        screen.enter(&mut tree, 0.0);
        println!("screen build with the pictures loaded: {:.2} ms", t.elapsed().as_secs_f64() * 1000.0);
    }
    let built = std::time::Instant::now();
    let mut slice = PlayerLoaderSlice::new(cfg);
    let build_ms = built.elapsed().as_secs_f64() * 1000.0;
    let first = std::time::Instant::now();
    slice.run(end);
    println!("build (fonts, tree, screen): {build_ms:.2} ms; {} frames to t={end}: {:.2} ms", (end / osu_lazer::slice::STEP_MS) as usize + 1, first.elapsed().as_secs_f64() * 1000.0);
    slice.write_document(&out).expect("write the dump");
    println!("{}: {} snapshots, {} events", out.display(), slice.snapshots.len(), slice.events.len());
    if args.iter().any(|a| a == "--events") {
        for (t, e) in &slice.events {
            println!("  t={t:8.1}  {e:?}");
        }
    }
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
