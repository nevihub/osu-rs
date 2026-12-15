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
use osu_render::{CompositeMasking, Corners, RenderConfig, Renderer, Scene, UiQuad};
use osu_ui::*;
use std::path::PathBuf;
use std::time::Instant;

struct Args {
    out: PathBuf,
    width: u32,
    height: u32,
    map: String,
    oracle: Option<PathBuf>,
    bench: Option<u32>,
    /// gameplay time (ms) the timing run starts at (passes before it are run untimed)
    bench_from: f64,
    /// `--no-trail`: the cursor trail is not drawn (the frame without it, for before/after pixel numbers)
    no_trail: bool,
    /// `--skin triangles` (default argon)
    triangles: bool,
    /// `--mods HD+TC+FL` (the visibility mods and the flashlight)
    mods: String,
    /// `--prefix <name>`: the output files are `<name>.json` / `<name>.t<time>.png` (default: the map)
    prefix: Option<String>,
}

fn parse_args() -> Args {
    let mut positional = Vec::new();
    let mut map = "linear".to_string();
    let mut oracle = None;
    let mut bench = None;
    let mut bench_from = 0.0;
    let mut no_trail = false;
    let mut triangles = false;
    let mut mods = String::new();
    let mut prefix = None;
    let mut it = std::env::args().skip(1);
    while let Some(a) = it.next() {
        match a.as_str() {
            "--no-trail" => no_trail = true,
            "--skin" => triangles = it.next().expect("--skin argon|triangles") == "triangles",
            "--map" => map = it.next().expect("--map <name>"),
            "--mods" => mods = it.next().expect("--mods HD+TC+FL"),
            "--prefix" => prefix = Some(it.next().expect("--prefix <name>")),
            "--oracle" => oracle = Some(PathBuf::from(it.next().expect("--oracle <json>"))),
            "--bench-from" => bench_from = it.next().expect("--bench-from <ms>").parse().expect("ms"),
            "--bench" => bench = Some(it.next().expect("--bench <frames>").parse().expect("frames")),
            _ => positional.push(a),
        }
    }
    assert!(positional.len() == 3 && (oracle.is_some() || bench.is_some()), "usage: playfield_check <out dir> <width> <height> --map <name> [--oracle <dump.json>] [--bench <frames> [--bench-from <ms>]] (--oracle may be left out with --bench)");
    Args { out: PathBuf::from(&positional[0]), width: positional[1].parse().expect("width"), height: positional[2].parse().expect("height"), map, oracle, bench, bench_from, no_trail, triangles, mods, prefix }
}

fn main() {
    let args = parse_args();
    std::fs::create_dir_all(&args.out).expect("create the out dir");
    let snaps = args.oracle.as_deref().map(oracle_snaps).unwrap_or_default();
    let mut cap = Capture::with_mods(&args.map, args.width, args.height, if args.triangles { osu_lazer::argon::SkinKind::Triangles } else { osu_lazer::argon::SkinKind::Argon }, &args.mods);
    let name = args.prefix.clone().unwrap_or_else(|| args.map.clone());
    cap.playfield.set_trail_enabled(!args.no_trail);

    let cfg = RenderConfig { background: [0.0, 0.0, 0.0, 1.0], ..Default::default() };
    let mut renderer = pollster::block_on(Renderer::new_offscreen(args.width, args.height, cfg)).expect("no usable GPU adapter");
    let mut gpu_scene = Scene::new();
    let mut emitter = Emitter::new();

    let mut json = String::new();
    for (i, s) in snaps.iter().enumerate() {
        let lines = cap.advance_to(s.gameplay);
        let png = format!("{name}.t{}.png", s.time);
        gpu_scene.clear();
        emitter.shaders = cap.shaders.clone();
        emitter.emit(&cap.tree, &mut gpu_scene, EmitOptions { strict: true });

        renderer.render(&gpu_scene).expect("render");
        renderer.read_pixels().expect("read pixels").save(args.out.join(&png)).expect("save png");
        json.push_str(&snapshot_json(&args.map, args.width, args.height, s, &png, &lines, i == 0));
        println!("{} t={} gameplay={}: {} object nodes, {} scene commands, {} passes, {} trail parts", args.map, s.time, s.gameplay, lines.len(), gpu_scene.len(), cap.passes, cap.playfield.trail_parts_drawn(&cap.tree));
    }
    if !snaps.is_empty() {
        json.push_str("]}");
        let outp = args.out.join(format!("{name}.json"));
        std::fs::write(&outp, json).expect("write json");
        println!("wrote {}", outp.display());
    }

    if let Some(frames) = args.bench {
        bench(&mut cap, &mut renderer, &mut gpu_scene, &mut emitter, &args, frames);
    }
}

/// Counts what one emit walk hands to the sink, by kind (the renderer's commands of the frame).
#[derive(Default)]
struct Counts {
    quads: u32,
    quads_by_texture: std::collections::BTreeMap<String, u32>,
    additive: u32,
    invisible: u32,
    masks: u32,
    masks_rounded: u32,
    edge_effects: u32,
    texts: u32,
    glyphs: u32,
    paths: u32,
    path_points: u32,
    progress: u32,
}

impl Sink for Counts {
    fn quad(&mut self, q: &UiQuad) {
        self.quads += 1;
        *self.quads_by_texture.entry(format!("{:?}", q.texture)).or_default() += 1;
        if q.colour.tl[3] <= 0.0 && q.colour.tr[3] <= 0.0 && q.colour.bl[3] <= 0.0 && q.colour.br[3] <= 0.0 {
            self.invisible += 1;
        }
        if q.blend == osu_render::Blend::Additive {
            self.additive += 1;
        }
    }
    fn begin_masking(&mut self, c: &CompositeMasking) {
        self.masks += 1;
        if c.corner_radius > 0.0 {
            self.masks_rounded += 1;
        }
        if !matches!(c.edge_effect.kind, osu_render::EdgeEffectKind::None) {
            self.edge_effects += 1;
        }
    }
    fn end_masking(&mut self) {}
    fn text(&mut self, parts: &[osu_render::SpriteTextPart], _: Corners<[f32; 4]>, _: Option<(Corners<[f32; 4]>, [f32; 2])>, _: osu_render::Blend) {
        self.texts += 1;
        self.glyphs += parts.len() as u32;
    }
    fn path(&mut self, p: &osu_ui::emit::PathDraw) {
        self.paths += 1;
        self.path_points += p.full.len() as u32;
    }
    fn progress(&mut self, _: &osu_ui::emit::ProgressDraw) {
        self.progress += 1;
    }
}

fn pct(v: &mut [f64], p: f64) -> f64 {
    v.sort_by(|a, b| a.total_cmp(b));
    v[((v.len() as f64 * p) as usize).min(v.len() - 1)]
}

/// Timing run on the dense stretch: the stages of one frame (judge, playfield pass, tree update, emit, render) with mean, p99 and
/// max, and the commands one frame hands to the renderer.
fn bench(cap: &mut Capture, renderer: &mut Renderer, gpu_scene: &mut Scene, emitter: &mut Emitter, args: &Args, frames: u32) {
    // untimed passes up to the start of the dense stretch
    loop {
        let t = cap.pass();
        cap.playfield.finish_frame(&mut cap.tree);
        if t >= args.bench_from {
            break;
        }
    }
    let names = ["judge", "pass (clock, input, begin_frame)", "finish_frame (tree update)", "emit", "render()"];
    let mut stage: [Vec<f64>; 5] = Default::default();
    let mut total = Vec::new();
    let mut counts = Counts::default();
    let mut cmd_sum = 0usize;
    let mut fit: Vec<(f64, f64)> = Vec::new();
    // frames that created nodes: (nodes added, pass + finish_frame us)
    let mut growth: Vec<(usize, f64)> = Vec::new();
    for n in 0..frames + 20 {
        let nodes_before = cap.tree.node_count();
        let t0 = Instant::now();
        let pass = cap.driver.next().expect("ReplayPasses is endless");
        let from = cap.out.len();
        cap.judge.update(pass.time, osu_core::Vec2::new(pass.input.x, pass.input.y), pass.input.left, pass.input.right, &mut cap.out);
        let t1 = Instant::now();
        cap.playfield.set_clock(&mut cap.tree, pass.time);
        cap.playfield.set_input(&mut cap.tree, pass.input.x, pass.input.y, pass.input.left, pass.input.right);
        cap.advance_trail_clock(pass.reference);
        cap.playfield.begin_frame(&mut cap.tree, &cap.judge, &cap.out[from..]);
        cap.passes += 1;
        let t2 = Instant::now();
        cap.playfield.finish_frame(&mut cap.tree);
        let t3 = Instant::now();
        gpu_scene.clear();
        emitter.emit(&cap.tree, gpu_scene, EmitOptions::default());
        let t4 = Instant::now();
        renderer.render(gpu_scene).expect("render");
        let t5 = Instant::now();
        if n >= 20 {
            let us = |a: Instant, b: Instant| b.duration_since(a).as_secs_f64() * 1e6;
            let v = [us(t0, t1), us(t1, t2), us(t2, t3), us(t3, t4), us(t4, t5)];
            for (s, x) in stage.iter_mut().zip(v) {
                s.push(x);
            }
            total.push(us(t0, t4));
            let grown = cap.tree.node_count().saturating_sub(nodes_before);
            if grown > 0 {
                growth.push((grown, us(t0, t3)));
            }
            cmd_sum += gpu_scene.len();
            fit.push((gpu_scene.len() as f64, us(t4, t5)));
            if n % 16 == 0 {
                let mut c = Counts::default();
                emitter.emit_cached_to(&cap.tree, &mut c);
                if c.quads + c.paths > counts.quads + counts.paths {
                    counts = c;
                }
            }
        }
    }
    println!("bench {}x{}: {frames} frames from {} ms (mean / p99 / max, us)", args.width, args.height, args.bench_from);
    for (name, s) in names.iter().zip(stage.iter_mut()) {
        let mean = s.iter().sum::<f64>() / s.len() as f64;
        let max = s.iter().cloned().fold(0.0, f64::max);
        println!("  {name:<34} {mean:8.1} {:8.1} {max:8.1}", pct(s, 0.99));
    }
    let mean = total.iter().sum::<f64>() / total.len() as f64;
    println!("  {:<34} {mean:8.1} {:8.1}", "update+emit (no render)", pct(&mut total, 0.99));
    {
        let n = growth.len().max(1) as f64;
        let nodes: usize = growth.iter().map(|g| g.0).sum();
        let mean = growth.iter().map(|g| g.1).sum::<f64>() / n;
        let max = growth.iter().map(|g| g.1).fold(0.0, f64::max);
        println!("  frames that made nodes: {} of {frames} ({:.1} nodes each): update (no emit) mean {mean:.1} us, max {max:.1} us", growth.len(), nodes as f64 / n);
    }
    println!("  scene commands per frame: mean {}", cmd_sum / frames as usize);
    {
        // render() time against the commands of the frame (frames over 2 ms are the odd stall and left out), least squares
        let pts: Vec<&(f64, f64)> = fit.iter().filter(|p| p.1 < 2000.0).collect();
        let n = pts.len() as f64;
        let (sx, sy) = pts.iter().fold((0.0, 0.0), |a, p| (a.0 + p.0, a.1 + p.1));
        let (sxx, sxy) = pts.iter().fold((0.0, 0.0), |a, p| (a.0 + p.0 * p.0, a.1 + p.0 * p.1));
        let slope = (n * sxy - sx * sy) / (n * sxx - sx * sx);
        println!("  render() fit: {:.1} us fixed + {:.3} us per command (n {})", (sy - slope * sx) / n, slope, pts.len());
    }
    println!(
        "  busiest sampled frame: {} quads ({} additive, {} fully transparent), {} masks ({} rounded, {} edge effects), {} texts / {} glyphs, {} paths / {} points, {} arcs",
        counts.quads, counts.additive, counts.invisible, counts.masks, counts.masks_rounded, counts.edge_effects, counts.texts, counts.glyphs, counts.paths, counts.path_points, counts.progress
    );
    for (k, v) in &counts.quads_by_texture {
        println!("    quads {k}: {v}");
    }
}
