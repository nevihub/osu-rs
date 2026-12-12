//! Builds the Argon hit circles of `reference/maps/linear.osu` on `osu-ui`, runs them through the same gameplay times as the oracle's
//! `player` runs, and writes what the two checks of `docs/LAZER-PORT.md` compare: a tree dump in the oracle's JSON shape and offscreen
//! PNGs drawn through `osu-render`.
//!
//! Run (needs `.assets/lazer` and a GPU adapter), from the repository root:
//!
//! ```text
//! cargo run --release -p osu-lazer --example circle_check -- <out dir> <width> <height>      # 1920 1080 or 1280 720
//! ```
//!
//! It reads the snapshot times (`time` and `gameplay_time`) of the two golden sets `player-argon-<h>.json` and
//! `player-argon-hit-<h>.json` in `reference/golden/ui/circle` (made by `crates/osu-lazer/check/capture.ps1`), steps the circles
//! through the replay events (a circle appears at `StartTime - TimePreempt`; the autoplay hits it at `StartTime`) and writes
//! `<out dir>/<set>-<h>.json` and `<out dir>/<set>-<h>.t<time>.png` per snapshot. `--golden <dir>` points at another golden folder.
//! `--no-backdrop` leaves the frame black behind the circles (see the pixel check below). `--bench <frames>` ends with a timing run.
//!
//! Check 1, the tree (oracle dump pruned to the circle subtrees, against ours):
//!
//! ```text
//! python -I crates/osu-lazer/check/subset.py reference/golden/ui/circle/player-argon-1080.json <out>/golden-subset/player-argon-1080.json
//! python -I tools/ui-compare/ui_compare.py tree <out>/golden-subset/player-argon-1080.json <out>/player-argon-1080.json
//! ```
//!
//! (`subset.py` keeps the subtrees of the present `DrawableHitCircle` nodes; the compare matches nodes by hit object and relative path.)
//!
//! Check 2, the pixels. The oracle frame also holds the HUD, the cursor, judgements, follow points and the background, so the frame is
//! not compared whole. This example draws the circles over the oracle's own frame of a time with no circle (`<set>-<h>.t3000.png`,
//! tiled into four textures), and `crates/osu-lazer/check/circle_pixels.py` compares, per circle, the bounding box of the circle's
//! drawn quads (plus its glow) with every pixel covered by a quad of anything else the oracle draws there masked out:
//!
//! ```text
//! python -I crates/osu-lazer/check/circle_pixels.py reference/golden/ui/circle <out> player-argon-1080
//! ```
//!
//! What differs from lazer by construction: the approach circle is drawn inside its circle's subtree, lazer draws it (a proxy) above
//! all circles; `osu-ui` has no proxy drawables.

use osu_core::{load_playable, Mods};
use osu_lazer::argon::{ArgonSkin, HitCircleScene};
use osu_render::{FontStore, RenderConfig, Renderer, Scene};
use osu_ui::*;
use std::path::{Path, PathBuf};
use std::time::Instant;

/// The gameplay time of a snapshot is its `time` minus this when no golden says otherwise (the oracle's `player` runs).
const FALLBACK_LEAD: f64 = 256.0;

/// The oracle's frame step (`--step-ms 4`).
const STEP_MS: f64 = 4.0;

/// The circle-free frame is the map background undimmed (the time before the first object is a break); from the first object on
/// the background is the same picture at half the brightness (PROVEN by a fit over clean patches of the oracle frames: slope 0.500,
/// offset 0, residual 0.26/255 at t=6000; see `check/circle_pixels.py`).
const BACKDROP_DIM: f32 = 0.5;

struct Snap {
    time: f64,
    gameplay: f64,
}

struct Args {
    out: PathBuf,
    width: u32,
    height: u32,
    golden: PathBuf,
    backdrop: bool,
    bench: Option<u32>,
}

fn parse_args() -> Args {
    let root = manifest_dir().join("../..");
    let mut positional = Vec::new();
    let mut golden = root.join("reference/golden/ui/circle");
    let mut backdrop = true;
    let mut bench = None;
    let mut it = std::env::args().skip(1);
    while let Some(a) = it.next() {
        match a.as_str() {
            "--golden" => golden = PathBuf::from(it.next().expect("--golden <dir>")),
            "--no-backdrop" => backdrop = false,
            "--bench" => bench = Some(it.next().expect("--bench <frames>").parse().expect("frames")),
            _ => positional.push(a),
        }
    }
    assert!(positional.len() == 3, "usage: circle_check <out dir> <width> <height> [--golden <dir>] [--no-backdrop] [--bench <frames>]");
    Args { out: PathBuf::from(&positional[0]), width: positional[1].parse().expect("width"), height: positional[2].parse().expect("height"), golden, backdrop, bench }
}

fn assets() -> PathBuf {
    manifest_dir().join("../../.assets/lazer")
}

fn fonts() -> FontStore {
    let dir = assets();
    let mut store = FontStore::new(100.0);
    for w in ["Regular", "Light", "SemiBold", "Bold"] {
        store.add_font_files(&dir, &format!("Fonts.Torus.Torus-{w}")).expect("lazer fonts in .assets/lazer");
    }
    store
}

/// `(time, gameplay_time)` of every snapshot of a golden dump; the fallback when the file is missing.
fn golden_snaps(golden: &Path, set: &str, h: u32, fallback: &[f64]) -> Vec<Snap> {
    let path = golden.join(format!("{set}-{h}.json"));
    if let Ok(text) = std::fs::read_to_string(&path) {
        let v: serde_json::Value = serde_json::from_str(&text).expect("golden json");
        return v["snapshots"]
            .as_array()
            .expect("snapshots")
            .iter()
            .map(|s| {
                let time = s["time"].as_f64().expect("time");
                Snap { time, gameplay: s["gameplay_time"].as_f64().unwrap_or(time - FALLBACK_LEAD) }
            })
            .collect();
    }
    fallback.iter().map(|&t| Snap { time: t, gameplay: t - FALLBACK_LEAD }).collect()
}

/// The oracle's own frame of a time with no hit circle, as four textures under the circles (a texture holds at most 1000 x 1000).
fn add_backdrop(tree: &mut Tree, png: &Path, w: u32, h: u32) -> bool {
    let Ok(img) = image::open(png) else { return false };
    let img = img.to_rgba8();
    if img.dimensions() != (w, h) {
        return false;
    }
    let (tw, th) = (w.div_ceil(2), h.div_ceil(2));
    for ty in 0..2 {
        for tx in 0..2 {
            let (x0, y0) = (tx * tw, ty * th);
            let (cw, ch) = (tw.min(w - x0), th.min(h - y0));
            let mut rgba = Vec::with_capacity((cw * ch * 4) as usize);
            for y in 0..ch {
                for x in 0..cw {
                    let p = img.get_pixel(x0 + x, y0 + y).0;
                    let d = |v: u8| (v as f32 * BACKDROP_DIM).round() as u8;
                    rgba.extend_from_slice(&[d(p[0]), d(p[1]), d(p[2]), 255]);
                }
            }
            let tex = Texture::from_rgba("backdrop", "circle_check", rgba, cw, ch, 1.0).expect("backdrop tile");
            let s = tree.add(tree.root(), Kind::Sprite);
            tree.set_type_name(s, "Backdrop");
            tree.set_texture(s, Some(tex));
            tree.set_position(s, v2(x0 as f32, y0 as f32));
        }
    }
    true
}

/// The lines of the circle subtrees of the tree, as the oracle writes them with `--only-present` (a node that is not present
/// is left out with everything under it).
fn circle_lines(tree: &Tree) -> Vec<String> {
    let mut all = Vec::new();
    osu_ui::dump::dump(tree, tree.root(), &mut all);
    let mut out = Vec::new();
    let mut circle: Option<String> = None;
    let mut skip: Option<String> = None;
    for line in all {
        let v: serde_json::Value = serde_json::from_str(&line).expect("dump line");
        let path = v["path"].as_str().expect("path").to_string();
        if v.get("hit_object").is_some() && v["type"] == "DrawableHitCircle" {
            circle = Some(path.clone());
            skip = None;
        } else if circle.as_ref().is_some_and(|c| !path.starts_with(&format!("{c}."))) {
            circle = None;
        }
        if circle.is_none() {
            continue;
        }
        if let Some(s) = &skip {
            if path.starts_with(s.as_str()) {
                continue;
            }
            skip = None;
        }
        if v["present"] != true {
            skip = Some(format!("{path}."));
            continue;
        }
        out.push(line);
    }
    out
}

/// Runs the replay events up to gameplay time `target`: circles appear at `StartTime - TimePreempt` and are hit at `StartTime`.
struct Replay {
    events: Vec<f64>,
    now: f64,
}

impl Replay {
    fn new(scene: &HitCircleScene) -> Replay {
        let mut events: Vec<f64> = Vec::new();
        for o in scene.objects() {
            events.push(o.start_time - o.time_preempt);
            events.push(o.start_time);
        }
        events.sort_by(f64::total_cmp);
        events.dedup();
        Replay { events, now: f64::MIN }
    }

    /// Runs the frames up to `target` and the update thread's part of the frame at `target` (`begin_frame`); the caller dumps the
    /// tree, then calls `finish_frame` and draws. The frame before it is `STEP_MS` earlier, as in the oracle's run, so a dump sees the
    /// corner radii the previous frame's draw left.
    fn advance(&mut self, tree: &mut Tree, scene: &mut HitCircleScene, target: f64) {
        let due: Vec<f64> = self.events.iter().copied().filter(|&e| e > self.now && e <= target).collect();
        for e in due {
            scene.set_clock(tree, e);
            // the replay frame's input comes before the frame's update
            for i in 0..scene.objects().len() {
                if scene.objects()[i].start_time == e {
                    scene.hit(tree, i);
                }
            }
            scene.create_due(tree);
            scene.update(tree);
            self.now = e;
        }
        if target - STEP_MS > self.now {
            scene.set_clock(tree, target - STEP_MS);
            scene.create_due(tree);
            scene.update(tree);
        }
        scene.set_clock(tree, target);
        scene.create_due(tree);
        scene.begin_frame(tree);
        self.now = target;
    }
}

fn run_set(args: &Args, set: &str, fallback_times: &[f64], renderer: &mut Renderer, textures: &mut TextureStore) {
    let snaps = golden_snaps(&args.golden, set, args.height, fallback_times);
    let map = std::fs::read(manifest_dir().join("../../reference/maps/linear.osu")).expect("reference/maps/linear.osu");
    let playable = load_playable(&map, &Mods::none()).expect("linear.osu");

    let mut tree = Tree::new();
    tree.set_fonts(fonts());
    let root = tree.root();
    tree.set_size(root, v2(args.width as f32, args.height as f32));
    if args.backdrop {
        let png = args.golden.join(format!("player-argon-{}.t3000.png", args.height));
        if !add_backdrop(&mut tree, &png, args.width, args.height) {
            eprintln!("note: no backdrop frame {}; drawing over black", png.display());
        }
    }
    let skin = ArgonSkin::new(textures.get("Gameplay/osu/approachcircle").expect("approach circle texture in .assets/lazer"));
    let mut scene = HitCircleScene::new(&mut tree, root, ClockId(0), &playable.objects, skin);
    let mut replay = Replay::new(&scene);

    let mut gpu_scene = Scene::new();
    let mut emitter = Emitter::new();
    let mut json = String::new();
    json.push_str(&format!(
        "{{\"schema\":1,\"target\":\"player\",\"size\":[{},{}],\"skin\":\"argon\",\"root\":\"osu-lazer circle_check ({set})\",\"snapshots\":[",
        args.width, args.height
    ));
    for (i, s) in snaps.iter().enumerate() {
        replay.advance(&mut tree, &mut scene, s.gameplay);
        let lines = circle_lines(&tree);
        scene.finish_frame(&mut tree);
        let png = format!("{set}-{}.t{}.png", args.height, s.time);

        gpu_scene.clear();
        emitter.emit(&tree, &mut gpu_scene, EmitOptions { strict: true });
        renderer.render(&gpu_scene).expect("render");
        renderer.read_pixels().expect("read pixels").save(args.out.join(&png)).expect("save png");

        if i > 0 {
            json.push(',');
        }
        json.push_str(&format!("{{\"time\":{},\"gameplay_time\":{},\"png\":\"{png}\",\"node_count\":{},\"nodes\":[", s.time, s.gameplay, lines.len()));
        json.push_str(&lines.join(","));
        json.push_str("]}");
        println!("{set} t={} gameplay={}: {} circle nodes, {} scene commands", s.time, s.gameplay, lines.len(), gpu_scene.len());
    }
    json.push_str("]}");
    let out = args.out.join(format!("{set}-{}.json", args.height));
    std::fs::write(&out, json).expect("write json");
    println!("wrote {}", out.display());

    if let Some(frames) = args.bench {
        bench(args, &mut tree, &mut scene, &mut replay, renderer, frames);
    }
}

/// Rough per-frame cost: frames of 4 ms of gameplay from where the sets ended, update + emit and render measured apart.
fn bench(args: &Args, tree: &mut Tree, scene: &mut HitCircleScene, replay: &mut Replay, renderer: &mut Renderer, frames: u32) {
    let mut gpu_scene = Scene::new();
    let mut emitter = Emitter::new();
    let (mut upd, mut ren) = (0.0f64, 0.0f64);
    let mut t = replay.now;
    // warm up
    for _ in 0..20 {
        t += 4.0;
        replay.advance(tree, scene, t);
        scene.finish_frame(tree);
        gpu_scene.clear();
        emitter.emit(tree, &mut gpu_scene, EmitOptions::default());
    }
    let (mut max_upd, mut max_ren) = (0.0f64, 0.0f64);
    for _ in 0..frames {
        t += 4.0;
        let t0 = Instant::now();
        replay.advance(tree, scene, t);
        scene.finish_frame(tree);
        gpu_scene.clear();
        emitter.emit(tree, &mut gpu_scene, EmitOptions::default());
        let u =t0.elapsed().as_secs_f64() * 1e6;
        let t1 = Instant::now();
        renderer.render(&gpu_scene).expect("render");
        let r = t1.elapsed().as_secs_f64() * 1e6;
        upd += u;
        ren += r;
        max_upd = max_upd.max(u);
        max_ren = max_ren.max(r);
    }
    println!(
        "bench {}x{}: {frames} frames of 4 ms from t={}: update+emit mean {:.1} us (max {:.1}), render() mean {:.1} us (max {:.1}), {} scene commands in the last frame",
        args.width,
        args.height,
        replay.now - frames as f64 * 4.0,
        upd / frames as f64,
        max_upd,
        ren / frames as f64,
        max_ren,
        gpu_scene.len()
    );
}

fn main() {
    let args = parse_args();
    std::fs::create_dir_all(&args.out).expect("create the out dir");
    let mut textures = TextureStore::new(assets(), "resources", 2.0);
    let cfg = RenderConfig { background: [0.0, 0.0, 0.0, 1.0], ..Default::default() };
    let mut renderer = pollster::block_on(Renderer::new_offscreen(args.width, args.height, cfg)).expect("no usable GPU adapter");
    run_set(&args, "player-argon", &[3000.0, 6000.0, 10000.0], &mut renderer, &mut textures);
    run_set(&args, "player-argon-hit", &[6500.0, 6700.0, 6900.0, 7300.0], &mut renderer, &mut textures);
}

fn manifest_dir() -> std::path::PathBuf {
    std::env::var_os("CARGO_MANIFEST_DIR").map_or_else(|| std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")), std::path::PathBuf::from)
}
