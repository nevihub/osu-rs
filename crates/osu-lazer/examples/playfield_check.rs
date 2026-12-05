//! Plays a reference map with the autoplay on the oracle's 4 ms step clock through lazer's osu!standard playfield with the Argon skin
//! (`osu_lazer::playfield`) and dumps what the checks of `docs/LAZER-PORT.md` compare: a tree dump in the oracle's JSON shape, offscreen
//! PNGs and a sample trace (the Argon hit sounds the objects would play).
//!
//! Run (needs `.assets/lazer` and a GPU adapter), from the repository root:
//!
//! ```text
//! cargo run --release -p osu-lazer --example playfield_check -- <out dir> <width> <height> --map linear --oracle <oracle dump.json>
//! ```
//!
//! `--oracle` is an oracle `ui-tree player --skin argon --step-ms 4` dump of the same map: its snapshots give the gameplay times
//! (`gameplay_time`) to stop at. The replay is `reference/golden/<map>.NM.autoplay.json` (lazer's own autoplay frames; the replay generator
//! of osu-app would move to osu-core, see the report). Writes `<out dir>/<map>.json` (snapshots, nodes of the hit object subtrees) and
//! `<out dir>/<map>.t<time>.png`; `--bench <frames>` ends with a timing run on the dense stretch of the map.
//!
//! Compare:
//!
//! ```text
//! python -I crates/osu-lazer/check/subset_objects.py <oracle dump.json> <out dir>/golden-subset/<map>.json
//! python -I tools/ui-compare/ui_compare.py tree <out dir>/golden-subset/<map>.json <out dir>/<map>.json
//! ```

use osu_lazer::playfield::capture::{oracle_snaps, snapshot_json, Capture};
use osu_render::{RenderConfig, Renderer, Scene};
use osu_ui::*;
use std::path::PathBuf;
use std::time::Instant;

struct Args {
    out: PathBuf,
    width: u32,
    height: u32,
    map: String,
    oracle: PathBuf,
    bench: Option<u32>,
    /// gameplay time (ms) the timing run starts at (passes before it are run untimed)
    bench_from: f64,
}

fn parse_args() -> Args {
    let mut positional = Vec::new();
    let mut map = "linear".to_string();
    let mut oracle = None;
    let mut bench = None;
    let mut bench_from = 0.0;
    let mut it = std::env::args().skip(1);
    while let Some(a) = it.next() {
        match a.as_str() {
            "--map" => map = it.next().expect("--map <name>"),
            "--oracle" => oracle = Some(PathBuf::from(it.next().expect("--oracle <json>"))),
            "--bench-from" => bench_from = it.next().expect("--bench-from <ms>").parse().expect("ms"),
            "--bench" => bench = Some(it.next().expect("--bench <frames>").parse().expect("frames")),
            _ => positional.push(a),
        }
    }
    assert!(positional.len() == 3, "usage: playfield_check <out dir> <width> <height> --map <name> --oracle <dump.json> [--bench <frames> [--bench-from <ms>]]");
    Args { out: PathBuf::from(&positional[0]), width: positional[1].parse().expect("width"), height: positional[2].parse().expect("height"), map, oracle: oracle.expect("--oracle <dump.json>"), bench, bench_from }
}

fn main() {
    let args = parse_args();
    std::fs::create_dir_all(&args.out).expect("create the out dir");
    let snaps = oracle_snaps(&args.oracle);
    let mut cap = Capture::new(&args.map, args.width, args.height);

    let cfg = RenderConfig { background: [0.0, 0.0, 0.0, 1.0], ..Default::default() };
    let mut renderer = pollster::block_on(Renderer::new_offscreen(args.width, args.height, cfg)).expect("no usable GPU adapter");
    let mut gpu_scene = Scene::new();
    let mut emitter = Emitter::new();

    let mut json = String::new();
    for (i, s) in snaps.iter().enumerate() {
        let lines = cap.advance_to(s.gameplay);
        let png = format!("{}.t{}.png", args.map, s.time);
        gpu_scene.clear();
        emitter.emit(&cap.tree, &mut gpu_scene, EmitOptions { strict: true });
        renderer.render(&gpu_scene).expect("render");
        renderer.read_pixels().expect("read pixels").save(args.out.join(&png)).expect("save png");
        json.push_str(&snapshot_json(&args.map, args.width, args.height, s, &png, &lines, i == 0));
        println!("{} t={} gameplay={}: {} object nodes, {} scene commands, {} passes", args.map, s.time, s.gameplay, lines.len(), gpu_scene.len(), cap.passes);
    }
    json.push_str("]}");
    let outp = args.out.join(format!("{}.json", args.map));
    std::fs::write(&outp, json).expect("write json");
    println!("wrote {}", outp.display());

    if let Some(frames) = args.bench {
        let (mut upd, mut ren, mut max_upd, mut max_ren) = (0.0f64, 0.0f64, 0.0f64, 0.0f64);
        // untimed passes up to the start of the dense stretch
        loop {
            let t = cap.pass();
            cap.playfield.finish_frame(&mut cap.tree);
            if t >= args.bench_from {
                break;
            }
        }
        for n in 0..frames + 20 {
            let t0 = Instant::now();
            cap.pass();
            cap.playfield.finish_frame(&mut cap.tree);
            gpu_scene.clear();
            emitter.emit(&cap.tree, &mut gpu_scene, EmitOptions::default());
            let u = t0.elapsed().as_secs_f64() * 1e6;
            let t1 = Instant::now();
            renderer.render(&gpu_scene).expect("render");
            let r = t1.elapsed().as_secs_f64() * 1e6;
            if n >= 20 {
                upd += u;
                ren += r;
                max_upd = max_upd.max(u);
                max_ren = max_ren.max(r);
            }
        }
        println!(
            "bench {}x{}: {frames} frames: update+emit mean {:.1} us (max {:.1}), render() mean {:.1} us (max {:.1}), {} scene commands in the last frame",
            args.width,
            args.height,
            upd / frames as f64,
            max_upd,
            ren / frames as f64,
            max_ren,
            gpu_scene.len()
        );
    }
}
