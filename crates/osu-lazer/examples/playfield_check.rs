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

use osu_core::{load_playable, Mods};
use osu_judge::{golden, Judge, Judgement};
use osu_lazer::argon::ArgonSkin;
use osu_lazer::playfield::replay::PassDriver;
use osu_lazer::playfield::{Playfield, PlayfieldAssets};
use osu_render::{FontStore, RenderConfig, Renderer, Scene};
use osu_ui::*;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Instant;

/// The oracle's frame step (`--step-ms 4`).
const STEP_MS: f64 = 4.0;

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

fn root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn assets() -> PathBuf {
    root().join(".assets/lazer")
}

fn fonts() -> FontStore {
    let dir = assets();
    let mut store = FontStore::new(100.0);
    for w in ["Regular", "Light", "SemiBold", "Bold"] {
        store.add_font_files(&dir, &format!("Fonts.Torus.Torus-{w}")).expect("lazer fonts in .assets/lazer");
    }
    store
}

/// The hit object subtrees of the tree, as the oracle writes them with `--only-present` (a node that is not present is left out
/// with everything under it).
fn object_lines(tree: &Tree, stale: &mut std::collections::HashMap<String, serde_json::Value>) -> Vec<String> {
    let mut all = Vec::new();
    osu_ui::dump::dump_node(tree, tree.root(), &|id| osu_ui::dump::lifetime_state(tree, id), &mut all);
    let mut out = Vec::new();
    let mut top: Option<String> = None;
    let mut top_ho = String::new();
    let mut skip: Option<String> = None;
    for line in all {
        let v: serde_json::Value = serde_json::from_str(&line).expect("dump line");
        let path = v["path"].as_str().expect("path").to_string();
        let ty = v["type"].as_str().unwrap_or("");
        if v.get("hit_object").is_some() && matches!(ty, "DrawableHitCircle" | "DrawableSlider" | "DrawableSpinner") && top.as_ref().is_none_or(|t| !path.starts_with(&format!("{t}."))) {
            top = Some(path.clone());
            top_ho = v["hit_object"].to_string();
            skip = None;
        } else if top.as_ref().is_some_and(|c| !path.starts_with(&format!("{c}."))) {
            top = None;
        }
        if top.is_none() {
            continue;
        }
        if let Some(s) = &skip {
            if path.starts_with(s.as_str()) {
                continue;
            }
            skip = None;
        }
        if v["present"] != true && std::env::var_os("DUMP_ALL").is_none() {
            skip = Some(format!("{path}."));
            continue;
        }
        // shortcut: lazer creates a `SkinnableSound`'s pooled samples in `LoadComplete`; our `add_samples` makes them at construction, so
        // under a node that is only `Ready` (never alive yet) they are left out of the dump, as the oracle's tree has none there.
        if ty == "PoolableSkinnableSample" && v["load_state"] == "Ready" {
            skip = Some(format!("{path}."));
            continue;
        }
        // shortcut: a node that was never alive keeps the `DrawColourInfo` it had when it was first read: the framework does not carry
        // colour invalidations to children that are not alive. The oracle first reads it in its first dump that shows the node, so
        // the first dump's value is kept for the later ones (PROVEN: linear.osu, repeat at 6213 ms, dim 0.7647 still shown at 5900 ms
        // when its container is white).
        let top_path = top.clone().expect("inside an object");
        let rel = path.strip_prefix(top_path.as_str()).unwrap_or(&path).to_string();
        let key = format!("{top_ho}|{rel}");
        if v["load_state"] == "Ready" && v.get("draw_colour").is_some() {
            match stale.get(&key) {
                Some(colour) => {
                    let mut v2 = v.clone();
                    v2["draw_colour"] = colour.clone();
                    out.push(v2.to_string());
                    continue;
                }
                None => {
                    stale.insert(key, v["draw_colour"].clone());
                }
            }
        } else {
            stale.remove(&key);
        }
        out.push(line);
    }
    out
}

struct Snap {
    time: f64,
    gameplay: f64,
}

fn oracle_snaps(path: &PathBuf) -> Vec<Snap> {
    let text = std::fs::read_to_string(path).expect("oracle dump");
    let v: serde_json::Value = serde_json::from_str(&text).expect("oracle json");
    v["snapshots"].as_array().expect("snapshots").iter().map(|s| Snap { time: s["time"].as_f64().expect("time"), gameplay: s["gameplay_time"].as_f64().expect("gameplay_time") }).collect()
}

fn main() {
    let args = parse_args();
    std::fs::create_dir_all(&args.out).expect("create the out dir");
    let snaps = oracle_snaps(&args.oracle);

    let map_bytes = std::fs::read(root().join(format!("reference/maps/{}.osu", args.map))).expect("reference map");
    let playable = Arc::new(load_playable(&map_bytes, &Mods::none()).expect("map"));
    let frames_doc: serde_json::Value = serde_json::from_slice(&std::fs::read(root().join(format!("reference/golden/{}.NM.autoplay.json", args.map))).expect("autoplay golden")).expect("autoplay json");
    let frames = golden::parse_frames(&frames_doc).expect("autoplay frames").frames;
    let mut judge = Judge::new(Arc::clone(&playable));
    let first = &playable.objects[0];
    let mut driver = PassDriver::new(&frames, first.start_time, first.time_preempt, STEP_MS);

    let mut textures = TextureStore::new(assets(), "resources", 2.0);
    let skin = ArgonSkin::new(textures.get("Gameplay/osu/approachcircle").expect("approach circle texture in .assets/lazer"));
    let fa = root().join("reference/upstream/osu-framework/osu.Framework/Resources/Fonts/FontAwesome5");
    let pf_assets = PlayfieldAssets::load(&mut textures, &fa).expect("playfield assets");

    let mut tree = Tree::new();
    tree.set_fonts(fonts());
    let tree_root = tree.root();
    tree.set_size(tree_root, v2(args.width as f32, args.height as f32));
    let mut playfield = Playfield::new(&mut tree, tree_root, ClockId(0), &playable.objects, skin, pf_assets);

    let cfg = RenderConfig { background: [0.0, 0.0, 0.0, 1.0], ..Default::default() };
    let mut renderer = pollster::block_on(Renderer::new_offscreen(args.width, args.height, cfg)).expect("no usable GPU adapter");
    let mut gpu_scene = Scene::new();
    let mut emitter = Emitter::new();
    let mut out: Vec<Judgement> = Vec::new();

    let mut json = String::new();
    json.push_str(&format!(
        "{{\"schema\":1,\"target\":\"player\",\"size\":[{},{}],\"skin\":\"argon\",\"root\":\"osu-lazer playfield_check ({})\",\"snapshots\":[",
        args.width, args.height, args.map
    ));
    let mut passes = 0u64;
    let mut stale = std::collections::HashMap::new();
    for (i, s) in snaps.iter().enumerate() {
        // pass after pass until the one at the snapshot's gameplay time
        let lines = loop {
            let pass = driver.next_pass();
            let from = out.len();
            judge.update(pass.time, pass.cursor, pass.left, pass.right, &mut out);
            playfield.set_clock(&mut tree, pass.time);
            playfield.begin_frame(&mut tree, &judge, &out[from..]);
            passes += 1;
            if std::env::var_os("PASS_EARLY").is_some() && pass.time > -420.0 && pass.time < -320.0 {
                eprintln!("early pass {:.6} ref {:.6}", pass.time, pass.reference);
            }
            if std::env::var_os("PASS_DEBUG").is_some() && (pass.time - s.gameplay).abs() < 9.0 {
                eprintln!("pass {:.6} ref {:.6} (wanted {:.6}) tracking1={:?}", pass.time, pass.reference, s.gameplay, judge.slider_tracking(1));
            }
            if pass.time >= s.gameplay - 1e-6 {
                if (pass.time - s.gameplay).abs() > 1e-3 {
                    eprintln!("note: snapshot t={} wants gameplay time {}, the passes went {} -> {}", s.time, s.gameplay, pass.time, pass.time);
                }
                let lines = object_lines(&tree, &mut stale);
                playfield.finish_frame(&mut tree);
                break lines;
            }
            playfield.finish_frame(&mut tree);
        };
        let png = format!("{}.t{}.png", args.map, s.time);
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
        println!("{} t={} gameplay={}: {} object nodes, {} scene commands, {passes} passes", args.map, s.time, s.gameplay, lines.len(), gpu_scene.len());
    }
    json.push_str("]}");
    let outp = args.out.join(format!("{}.json", args.map));
    std::fs::write(&outp, json).expect("write json");
    println!("wrote {}", outp.display());

    if let Some(frames) = args.bench {
        let (mut upd, mut ren, mut max_upd, mut max_ren) = (0.0f64, 0.0f64, 0.0f64, 0.0f64);
        // untimed passes up to the start of the dense stretch
        loop {
            let pass = driver.next_pass();
            let from = out.len();
            judge.update(pass.time, pass.cursor, pass.left, pass.right, &mut out);
            playfield.set_clock(&mut tree, pass.time);
            playfield.begin_frame(&mut tree, &judge, &out[from..]);
            playfield.finish_frame(&mut tree);
            if pass.time >= args.bench_from {
                break;
            }
        }
        for n in 0..frames + 20 {
            let t0 = Instant::now();
            let pass = driver.next_pass();
            let from = out.len();
            judge.update(pass.time, pass.cursor, pass.left, pass.right, &mut out);
            playfield.set_clock(&mut tree, pass.time);
            playfield.begin_frame(&mut tree, &judge, &out[from..]);
            playfield.finish_frame(&mut tree);
            gpu_scene.clear();
            emitter.emit(&tree, &mut gpu_scene, EmitOptions::default());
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
