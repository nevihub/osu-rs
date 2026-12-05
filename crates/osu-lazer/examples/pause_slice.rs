//! Runs the pause-menu slice (lazer's `PauseOverlay` on `osu-ui`) through the oracle's `pause-events.json` script on a 4 ms clock and
//! writes what the three checks of `docs/LAZER-PORT.md` compare: the tree dump and the event trace (`<out>/pause-events.json`, the
//! oracle's `ui-tree` shape) and an offscreen picture per snapshot through `osu-render` (`<out>/pause-events.t<time>.png`).
//!
//! ```text
//! cargo run --release -p osu-lazer --example pause_slice -- <out dir> <width> <height> [--bench <frames>]
//! python -I tools/ui-compare/ui_compare.py tree  reference/golden/ui/events/pause-events.json <out>/pause-events.json
//! python -I tools/ui-compare/ui_compare.py trace reference/golden/ui/events/pause-events.json <out>/pause-events.json --kinds ...
//! ```
//!
//! (`<width> <height>`: 1920 1080 or 1280 720; the golden of the second size is `reference/golden/ui/events720`.) Needs `.assets/lazer`
//! and a GPU adapter. `--bench` ends with a timing run of the update and emit of one frame and of the render.

use osu_lazer::slice::{PauseSlice, SliceConfig, STEP_MS};
use osu_render::{RenderConfig, Renderer, Scene};
use osu_ui::*;
use std::path::PathBuf;
use std::time::Instant;

const TIMES: [f64; 8] = [0.0, 400.0, 800.0, 1000.0, 1400.0, 2000.0, 2600.0, 3600.0];

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let out = PathBuf::from(args.first().expect("out dir"));
    let width: u32 = args.get(1).and_then(|s| s.parse().ok()).unwrap_or(1920);
    let height: u32 = args.get(2).and_then(|s| s.parse().ok()).unwrap_or(1080);
    let bench: Option<usize> = args.iter().position(|a| a == "--bench").and_then(|i| args.get(i + 1)).and_then(|s| s.parse().ok());
    // `--times a,b,c` replaces the snapshot times (the golden's are the default)
    let times: Vec<f64> = match args.iter().position(|a| a == "--times").and_then(|i| args.get(i + 1)) {
        Some(list) => list.split(',').map(|t| t.parse().expect("time")).collect(),
        None => TIMES.to_vec(),
    };
    std::fs::create_dir_all(&out).expect("out dir");

    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..");
    let script: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(root.join("tools/lazer-oracle/scripts/pause-events.json")).expect("script")).expect("script json");
    let mut slice = PauseSlice::new(SliceConfig { width, height, script, snapshot_times: times.clone(), assets: root.join(".assets/lazer") });

    let cfg = RenderConfig { background: [0.0, 0.0, 0.0, 1.0], ..Default::default() };
    let mut renderer = pollster::block_on(Renderer::new_offscreen(width, height, cfg)).expect("no usable GPU adapter");
    let mut scene = Scene::new();
    let end = times.iter().cloned().fold(0.0, f64::max);
    let mut t = 0.0;
    while t <= end {
        slice.step(t);
        if times.contains(&t) {
            scene.clear();
            Emitter::new().emit(&slice.tree, &mut scene, EmitOptions { strict: true });
            renderer.render(&scene).expect("render");
            let img = renderer.read_pixels().expect("read pixels");
            img.save(out.join(format!("pause-events.t{t}.png"))).expect("save png");
        }
        t += STEP_MS;
    }
    slice.write_document(&out.join("pause-events.json")).expect("write document");
    println!("{} trace entries, {} snapshots, written to {}", slice.trace.len(), slice.snapshots.len(), out.display());
    println!("rng draws (time, count): {:?}", slice.rng_log);

    if let Some(frames) = bench {
        // update + emit and render of one steady frame: replay the last 1 s of the script's quiet end (overlay hidden, nothing moving)
        let mut emit = Emitter::new();
        let mut update = Vec::with_capacity(frames);
        let mut draw = Vec::with_capacity(frames);
        for i in 0..frames {
            let t0 = Instant::now();
            slice.step(end + (i as f64 + 1.0) * STEP_MS);
            scene.clear();
            emit.emit(&slice.tree, &mut scene, EmitOptions { strict: true });
            update.push(t0.elapsed().as_secs_f64() * 1e6);
            let t1 = Instant::now();
            renderer.render(&scene).expect("render");
            draw.push(t1.elapsed().as_secs_f64() * 1e6);
        }
        let med = |v: &mut Vec<f64>| {
            v.sort_by(|a, b| a.partial_cmp(b).expect("finite"));
            v[v.len() / 2]
        };
        println!("overlay hidden, per frame (median of {frames}): step+update+emit {:.1} us, render (cpu side) {:.1} us, {} scene commands", med(&mut update), med(&mut draw), scene.len());

        // the overlay shown and idle (no input: nothing hovered): the tree's update and the emit alone, as a game loop runs them
        let idle_script = serde_json::json!({ "events": [] });
        let mut idle = PauseSlice::new(SliceConfig { width, height, script: idle_script, snapshot_times: Vec::new(), assets: root.join(".assets/lazer") });
        idle.run(1100.0);
        let mut update = Vec::with_capacity(frames);
        let mut draw = Vec::with_capacity(frames);
        let mut t = 1100.0;
        for _ in 0..frames {
            t += STEP_MS;
            let t0 = Instant::now();
            idle.tree.set_clock_time(ClockId(0), t);
            idle.tree.update();
            scene.clear();
            emit.emit(&idle.tree, &mut scene, EmitOptions { strict: true });
            update.push(t0.elapsed().as_secs_f64() * 1e6);
            let t1 = Instant::now();
            renderer.render(&scene).expect("render");
            draw.push(t1.elapsed().as_secs_f64() * 1e6);
        }
        println!("overlay shown, idle, per frame (median of {frames}): update+emit {:.1} us, render (cpu side) {:.1} us, {} scene commands", med(&mut update), med(&mut draw), scene.len());
    }
}
