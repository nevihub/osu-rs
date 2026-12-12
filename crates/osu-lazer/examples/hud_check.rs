//! Runs lazer's gameplay HUD (`osu_lazer::hud`) headless on the oracle's autoplay of a reference map and writes what the two checks of
//! `docs/LAZER-PORT.md` compare: a tree dump of the HUD, the break overlay and the skip overlay in the oracle's JSON shape (paths
//! re-rooted as `crates/osu-lazer/check/hud_subset.py` does for the oracle: `0` the HUD, `1` the break overlay, `2` the skip overlay)
//! and, with `--png`, offscreen PNGs drawn through `osu-render`.
//!
//! ```text
//! cargo run --release -p osu-lazer --example hud_check -- <out dir> <set> <height> [--png] [--bench <frames>] [--until <ms>]
//!   set: linear-argon | linear-triangles | linear-classic | spinner-argon      height: 1080 | 720
//! ```
//!
//! The snapshot times and gameplay times come from the oracle's own dump `reference/golden/ui/hud/<set>-<height>.json` (made by
//! `crates/osu-lazer/check/capture_hud.sh`). The values the HUD shows come from `osu-judge`: the oracle's autoplay frames
//! (`reference/golden/<map>.NM.autoplay.json`) are played through a `Judge` at the oracle's 4 ms host step (`ReplayPasses`); a host frame of the HUD sees the state after the last
//! pass of a host frame at or before its gameplay time. Scripted from the oracle, not computed: the clock offset of the oracle's `player` target
//! (gameplay time = host time - 256 ms), the place of the playfield skin layer, and the performance points (no calculator yet).
//!
//! Then, from the repository root:
//!
//! ```text
//! python -I crates/osu-lazer/check/hud_subset.py reference/golden/ui/hud/<set>-<height>.json <out>/golden/<set>-<height>.json
//! python -I tools/ui-compare/ui_compare.py tree <out>/golden/<set>-<height>.json <out>/<set>-<height>.json
//! ```

use osu_core::{load_playable, Mods};
use osu_judge::golden::parse_frames;
use osu_judge::ReplayFrame;
use osu_lazer::hud::fonts::CounterFonts;
use osu_lazer::hud::*;
use osu_render::{RenderConfig, Renderer, Scene};
use osu_ui::*;
use serde_json::Value;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Instant;

/// The oracle's `player` target: gameplay time = host time - this.
const CLOCK_OFFSET: f64 = 256.0;
const STEP_MS: f64 = 4.0;

fn root_dir() -> PathBuf {
    manifest_dir().join("../..")
}

/// One update pass of `osu-judge`'s replay, with what the HUD needs.
struct Pass {
    time: f64,
    /// The host frame's reference clock: the gameplay time the HUD shows in that frame.
    reference: f64,
    state: HudState,
    /// How many judgements had been applied by the end of this pass.
    judgements: usize,
}

struct Play {
    passes: Vec<Pass>,
    judgements: Vec<HudJudgement>,
    setup: HudSetup,
    health_setup: osu_judge::HealthSetup,
}

fn simulate(map_name: &str, root: &Path) -> Play {
    let map = std::fs::read(root.join(format!("reference/maps/{map_name}.osu"))).expect("reference map");
    let playable = Arc::new(load_playable(&map, &Mods::none()).expect("map"));
    let doc: Value = serde_json::from_slice(&std::fs::read(root.join(format!("reference/golden/{map_name}.NM.autoplay.json"))).expect("autoplay golden")).expect("json");
    let frames: Vec<ReplayFrame> = parse_frames(&doc).expect("frames").frames;

    let mut passes: Vec<Pass> = Vec::new();
    let mut keys = [KeyState::default(); 3];
    let mut prev = (false, false);
    // the oracle's `player` target runs its host at 4 ms (`ReplayPasses`: lazer's FrameStabilityContainer sub-steps), so a time-based
    // result (a slider tick, a miss) lands in the host frame that crosses its time, and the HUD's counters start rolling in that frame
    let mut judge = osu_judge::Judge::new(Arc::clone(&playable));
    judge.set_input_source(osu_judge::InputSource::Replay);
    let health_setup = judge.health_setup().clone();
    let first = &playable.objects[0];
    let mut out: Vec<osu_judge::Judgement> = Vec::new();
    for pass in osu_judge::ReplayPasses::new(&frames, first.start_time, first.time_preempt, STEP_MS) {
        let input = pass.input;
        judge.update(pass.time, osu_core::Vec2::new(input.x, input.y), input.left, input.right, &mut out);
        // KeyCounterActionTrigger: a press counts, a release ends it
        for (i, (now, was)) in [(input.left, prev.0), (input.right, prev.1)].into_iter().enumerate() {
            if now && !was {
                keys[i].count += 1;
            }
            keys[i].down = now;
        }
        prev = (input.left, input.right);
        let mut state = HudState::from_judge(&judge);
        state.keys = keys;
        let n = judge.score().counts.iter().sum::<u32>() as usize;
        passes.push(Pass { time: input.time, reference: pass.reference, state, judgements: n });
        if judge.all_judged() || pass.time > 600_000.0 {
            break;
        }
    }
    // judgements per pass: the counts include every result kind that `Judge` counts; `out` lists them in the same order
    let mut judgements = Vec::new();
    for (i, j) in out.iter().enumerate() {
        // applied at the first pass whose count covers it
        let at = passes.iter().find(|p| p.judgements > i).map(|p| p.time).unwrap_or(j.time);
        judgements.push(HudJudgement::from_judge(j, at, &playable.objects));
    }
    let objects: Vec<(f64, f64)> = playable.objects.iter().map(|o| (o.start_time, o.end_time)).collect();
    let setup = HudSetup {
        replay_loaded: true,
        key_overlay: false,
        first_hit_time: objects.first().map(|o| o.0).unwrap_or(0.0),
        last_hit_time: objects.last().map(|o| o.1).unwrap_or(0.0),
        objects,
        clock_start_time: 0.0,
        hud_mods: vec![osu_lazer::hud::mods::HudMod::from("AT")],
        username: "Autoplay".to_string(),
        breaks: playable.breaks.iter().map(|b| (b.start_time, b.end_time)).collect(),
        hit_windows: osu_core::HitWindows::for_overall_difficulty(f64::from(playable.difficulty.od)),
    };
    Play { passes, judgements, setup, health_setup }
}

fn container(tree: &mut Tree, parent: NodeId, type_name: &'static str) -> NodeId {
    let n = tree.add(parent, Kind::Container);
    tree.set_type_name(n, type_name);
    tree.set_relative_size_axes(n, Axes::BOTH);
    tree.set_width(n, 1.0);
    tree.set_height(n, 1.0);
    n
}

/// osu.Game's `ScalingContainer` + `DrawSizePreservingFillContainer` (target 1366x768): the node children go to.
fn scaling_content(tree: &mut Tree, parent: NodeId, screen: Vec2) -> NodeId {
    let sizeable = container(tree, parent, "SizeableAlwaysInputContainer");
    let scaling = container(tree, sizeable, "ScalingDrawSizePreservingFillContainer");
    let content = container(tree, scaling, "Container");
    let scale = (screen.x / 1366.0).max(screen.y / 768.0);
    tree.set_scale(content, v2(scale, scale));
    let inv = 1.0 / scale;
    tree.set_width(content, inv);
    tree.set_height(content, inv);
    content
}

/// The nodes of a dump that `--only-present` leaves in: a node that is not present is left out with everything under it.
fn present_lines(lines: Vec<String>, prefix: usize) -> Vec<Value> {
    let mut out = Vec::new();
    let mut skip: Option<String> = None;
    for line in lines {
        let mut v: Value = serde_json::from_str(&line).expect("dump line");
        let path = v["path"].as_str().expect("path").to_string();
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
        // re-root: the dumped node is `0`; the HUD stays `0`, the break overlay becomes `1...`
        let new_path = format!("{prefix}{}", &path[1..]);
        v["path"] = Value::String(new_path);
        out.push(v);
    }
    out
}

fn golden_snapshots(path: &Path) -> (Value, Vec<(f64, f64)>, (Vec2, Vec2)) {
    let text = std::fs::read_to_string(path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
    let v: Value = serde_json::from_str(&text).expect("golden json");
    let snaps = v["snapshots"].as_array().expect("snapshots");
    let times: Vec<(f64, f64)> = snaps.iter().map(|s| (s["time"].as_f64().unwrap(), s["gameplay_time"].as_f64().unwrap())).collect();
    // the playfield skin layer: the `SkinnableContainer` that is a child of the HUDOverlay (path suffix .6)
    let mut layer = (Vec2::ZERO, Vec2::ZERO);
    'outer: for s in snaps {
        let mut hud_root: Option<String> = None;
        for n in s["nodes"].as_array().unwrap() {
            if n["type"] == "HUDOverlay" {
                hud_root = Some(n["path"].as_str().unwrap().to_string());
            }
            if let Some(h) = &hud_root
                && n["type"] == "SkinnableContainer"
                && n["path"].as_str().unwrap() == format!("{h}.6")
            {
                let p = &n["position"];
                let sz = &n["size"];
                layer = (v2(p[0].as_f64().unwrap() as f32, p[1].as_f64().unwrap() as f32), v2(sz[0].as_f64().unwrap() as f32, sz[1].as_f64().unwrap() as f32));
                break 'outer;
            }
        }
    }
    (v, times, layer)
}

/// The oracle's `ArgonPerformancePointsCounter` text at each snapshot (the number it shows), as the feed's `performance_points`.
// shortcut: the check has no pp calculator, so frames up to a snapshot get the value the oracle showed at it; a counter that is
// mid-roll at a snapshot because of a change within the last 250 ms differs there. Upgrade when osu-core has the calculator.
fn golden_pp(golden: &Value, skin: HudSkin) -> Vec<f64> {
    let mut out = Vec::new();
    if skin == HudSkin::Legacy {
        // the legacy layout has no performance counter
        return vec![0.0; golden["snapshots"].as_array().expect("snapshots").len()];
    }
    // the number's text node: Argon's counter is the seventh component (`.6`) with the digits in the wireframe/text layers, the
    // Triangles counter has them in its flow
    let suffix = if skin == HudSkin::Argon { ".4.0.6.0.1.1" } else { ".4.0.6.0.0.0" };
    for s in golden["snapshots"].as_array().expect("snapshots") {
        let nodes = s["nodes"].as_array().expect("nodes");
        let hud = nodes.iter().find(|n| n["type"] == "HUDOverlay").map(|n| n["path"].as_str().unwrap().to_string()).expect("HUDOverlay");
        let want = format!("{hud}{suffix}");
        let v = nodes.iter().find(|n| n["path"].as_str() == Some(want.as_str())).and_then(|n| n["text"].as_str()).and_then(|t| t.parse::<f64>().ok());
        out.push(v.unwrap_or(0.0));
    }
    out
}

/// The example's `main`, also called in-process by `tests/it/hud_pixels.rs` (which includes this file as a module). `args` are the
/// command line arguments after the program name.
pub fn run(args: impl IntoIterator<Item = String>) {
    let mut args = args.into_iter();
    let out_dir = PathBuf::from(args.next().expect("<out dir>"));
    let set = args.next().expect("<set>");
    let height: u32 = args.next().expect("<height>").parse().expect("height");
    let width = height * 16 / 9;
    let mut png = false;
    let mut bench: Option<u32> = None;
    // stop after the snapshots up to this time (`--bench` then measures the frames that follow that one, e.g. inside the break)
    let mut until = f64::INFINITY;
    // the oracle's HUD takes its first frame at gameplay time -4 ms (PROVEN by the health bar alpha at t=1000, see `check/`)
    let mut load_at = -4.0f64;
    let mut lead = 0.0f64;
    let mut dump_passes = false;
    let mut atlas_log: Option<PathBuf> = None;
    // a golden with other snapshot times (a series of the oracle), for fitting a timing
    let mut golden_path: Option<PathBuf> = None;
    // the mods the HUD display is built with (default the autoplay's, as `simulate` makes it)
    let mut hud_mods: Option<Vec<&'static str>> = None;
    while let Some(a) = args.next() {
        match a.as_str() {
            "--png" => png = true,
            "--load-at" => load_at = args.next().expect("ms").parse().expect("ms"),
            "--dump-passes" => dump_passes = true,
            // the oracle's atlas log (ORACLE_ATLAS_LOG): pictures take lazer's place in the atlas, for pixel compares
            "--atlas-log" => atlas_log = Some(PathBuf::from(args.next().expect("file"))),
            "--lead" => lead = args.next().expect("ms").parse().expect("ms"),
            "--golden" => golden_path = Some(PathBuf::from(args.next().expect("file"))),
            "--mods" => {
                let list = args.next().expect("mod acronyms, comma separated");
                hud_mods = Some(list.split(',').filter(|s| !s.is_empty()).map(|s| &*Box::leak(s.to_string().into_boxed_str())).collect());
            }
            "--until" => until = args.next().expect("ms").parse().expect("ms"),
            "--bench" => bench = Some(args.next().expect("frames").parse().expect("frames")),
            other => panic!("unknown option {other}"),
        }
    }
    let root = root_dir();
    let (map_name, skin) = match set.as_str() {
        "linear-argon" => ("linear", HudSkin::Argon),
        "linear-triangles" => ("linear", HudSkin::Triangles),
        // lazer's DefaultLegacySkin ("classic"): the pictures are the skin's files in `.assets/lazer-classic`
        "linear-classic" => ("linear", HudSkin::Legacy),
        "spinner-argon" => ("spinner_heavy", HudSkin::Argon),
        other => panic!("unknown set {other}"),
    };
    std::fs::create_dir_all(&out_dir).expect("out dir");
    // shortcut: the framework `RNG` stream the oracle's skip overlay draws from starts after ten draws that are not ours: the cursor's
    // `DefaultSmokeSegment`s (PROVEN, `ORACLE_RNG_LOG` of `ui-tree player --hud-only --trace`: draws 0 to 9 are `SmokeSegment..ctor`, the
    // skip button's `TrianglesV2` takes 10 to 13); upgrade when the cursor smoke is ported and draws for itself.
    osu_lazer::rng::reseed(osu_lazer::rng::ORACLE_SEED);
    for _ in 0..10 {
        osu_lazer::rng::next_single();
    }
    let (golden, times, layer) = golden_snapshots(&golden_path.unwrap_or_else(|| root.join(format!("reference/golden/ui/hud/{set}-{height}.json"))));
    let mut play = simulate(map_name, &root);
    if let Some(mods) = hud_mods {
        play.setup.hud_mods = mods.into_iter().map(osu_lazer::hud::mods::HudMod::from).collect();
    }
    if dump_passes {
        let v: Vec<Value> = play.passes.iter().map(|p| serde_json::json!([p.time, p.state.total_score, p.state.accuracy, p.state.combo])).collect();
        std::fs::write(out_dir.join(format!("{set}-passes.json")), serde_json::to_vec(&v).unwrap()).expect("write passes");
    }

    if let Some(log) = &atlas_log {
        let n = osu_lazer::atlas_log::feed_atlas_order(log).expect("atlas log readable");
        println!("atlas script: {n} pictures");
    }
    let assets = root.join(".assets/lazer");
    let fonts = osu_lazer::results::slice::load_results_fonts(&assets);
    let textures = osu_lazer::hud::HudTextures::load(&assets);
    let mut tree = Tree::new();
    tree.set_fonts(fonts);
    let counter_fonts = CounterFonts::load(&assets).expect("argon counter textures in .assets/lazer");
    let stores = counter_text_stores(&mut tree, counter_fonts);
    let screen = v2(width as f32, height as f32);
    let r = tree.root();
    tree.set_size(r, screen);
    let content = scaling_content(&mut tree, r, screen);
    let clock = tree.add_clock(-CLOCK_OFFSET);
    let legacy = (skin == HudSkin::Legacy).then(|| {
        let folder = osu_lazer::hud::legacy::FolderSkin::new(root.join(".assets/lazer-classic"));
        osu_lazer::hud::legacy::LegacyHudSkin::load(&mut tree, &folder, "skin:osu! \"classic\" (2013)").expect("the classic skin's pictures")
    });
    // the HUD loads at `load_at` on this clock (lazer: `HUDOverlay.LoadComplete` there; the delayed mod-display contraction is
    // scheduled from it), not at the clock's initial value an offset earlier
    tree.set_clock_time(clock, load_at);
    let mut hud = Hud::new(&mut tree, content, overlay::HudConfig { skin, setup: play.setup.clone(), counter_stores: stores, textures, clock, playfield_skin_layer: layer, legacy });

    let mut renderer = if png || bench.is_some() {
        let cfg = RenderConfig { background: [0.0, 0.0, 0.0, 1.0], ..Default::default() };
        Some(pollster::block_on(Renderer::new_offscreen(width, height, cfg)).expect("no usable GPU adapter"))
    } else {
        None
    };
    let mut gpu_scene = Scene::new();
    let mut emitter = Emitter::new();
    let mut snapshots: Vec<Value> = Vec::new();
    let mut pass_i = 0usize;
    let mut judged = 0usize;
    let mut host_t = load_at + CLOCK_OFFSET;
    let mut buf: Vec<HudJudgement> = Vec::new();
    let pps = golden_pp(&golden, skin);
    for (snap_i, &(time, gameplay)) in times.iter().enumerate().take_while(|(_, (t, _))| *t <= until) {
        while host_t <= time + 1e-9 {
            let g = if host_t == time { gameplay } else { host_t - CLOCK_OFFSET };
            // the HUD's drawables run on the host's clock (hud.Clock = the game clock, 4 ms steps), which is the gameplay time plus the
            // offset once the gameplay clock has settled; in the first second the gameplay clock's hand-over makes them differ (the skip
            // button's 300 ms fade-in is a host-time transform), so the transforms' clock takes the host time
            tree.set_clock_time(clock, host_t - CLOCK_OFFSET);
            while pass_i + 1 < play.passes.len() && play.passes[pass_i + 1].reference <= g + lead + 1e-6 {
                pass_i += 1;
            }
            let state = if play.passes[pass_i].reference <= g + lead + 1e-6 { play.passes[pass_i].state } else { HudState::default() };
            let upto = if play.passes[pass_i].reference <= g + lead + 1e-6 { play.passes[pass_i].judgements } else { 0 };
            buf.clear();
            buf.extend_from_slice(&play.judgements[judged.min(upto)..upto.max(judged.min(upto))]);
            judged = upto.max(judged);
            // the health processor drains at every frame, the judge at its passes
            let mut state = state.with_drain(&play.health_setup, play.passes[pass_i].time, g);
            // scripted from the oracle: no performance calculator yet (see HudState::performance_points)
            // the oracle's counter shows these at the snapshots; the target is set a rolling duration (500 ms of the Triangles counter, and
            // some) before each, so the counter has settled by then
            let settle = if skin == HudSkin::Triangles { 520.0 } else { f64::INFINITY };
            state.performance_points = Some(if g + settle > gameplay { pps[snap_i] } else { snap_i.checked_sub(1).map_or(pps[0], |p| pps[p]) });
            // `HUDOverlay.LoadComplete`'s 300 ms fade of the four targets runs from the HUD's load (`load_at` on the tree's clock)
            hud.update_entry_fade(&mut tree, host_t - CLOCK_OFFSET - load_at);
            hud.frame(&mut tree, &HudFrame { time: g, state, cursor: Vec2::ZERO, judgements: &buf });
            host_t += STEP_MS;
        }
        let mut lines = Vec::new();
        osu_ui::dump::dump_node(&tree, hud.root, &|id| ("Loaded", tree.node(id).is_alive), &mut lines);
        let mut nodes = present_lines(lines, 0);
        let mut lines = Vec::new();
        osu_ui::dump::dump_node(&tree, hud.break_overlay.root, &|id| ("Loaded", tree.node(id).is_alive), &mut lines);
        nodes.extend(present_lines(lines, 1));
        if let Some(skip) = &hud.skip {
            let mut lines = Vec::new();
            osu_ui::dump::dump_node(&tree, skip.root, &|id| ("Loaded", tree.node(id).is_alive), &mut lines);
            nodes.extend(present_lines(lines, 2));
        }
        println!("{set} t={time}: {} nodes", nodes.len());
        if png && let Some(r) = renderer.as_mut() {
            gpu_scene.clear();
            hud.set_shaders(&tree, &mut emitter.shaders);
            emitter.emit(&tree, &mut gpu_scene, EmitOptions { strict: false });
            r.render(&gpu_scene).expect("render");
            r.read_pixels().expect("read pixels").save(out_dir.join(format!("{set}-{height}.t{time}.png"))).expect("save png");
        }
        snapshots.push(serde_json::json!({ "time": time, "gameplay_time": gameplay, "node_count": nodes.len(), "nodes": nodes }));
    }
    let doc = serde_json::json!({ "schema": 1, "target": "player", "size": [width, height], "root": format!("osu-lazer hud_check ({set})"), "snapshots": snapshots });
    let path = out_dir.join(format!("{set}-{height}.json"));
    std::fs::write(&path, serde_json::to_vec(&doc).unwrap()).expect("write json");
    println!("wrote {}", path.display());
    if let (Some(frames), Some(r)) = (bench, renderer.as_mut()) {
        // frames of 4 ms of gameplay after the last snapshot with the last pass's values: update + emit and render measured apart
        let state = play.passes[pass_i].state;
        let (mut upd, mut max_upd, mut ren) = (0.0f64, 0.0f64, 0.0f64);
        let mut g = host_t - CLOCK_OFFSET;
        for i in 0..(20 + frames) {
            g += STEP_MS;
            tree.set_clock_time(clock, g);
            let t0 = Instant::now();
            hud.frame(&mut tree, &HudFrame { time: g, state, cursor: Vec2::ZERO, judgements: &[] });
            gpu_scene.clear();
            hud.set_shaders(&tree, &mut emitter.shaders);
            emitter.emit(&tree, &mut gpu_scene, EmitOptions::default());
            let u = t0.elapsed().as_secs_f64() * 1e6;
            let t1 = Instant::now();
            r.render(&gpu_scene).expect("render");
            let rr = t1.elapsed().as_secs_f64() * 1e6;
            if i >= 20 {
                upd += u;
                max_upd = max_upd.max(u);
                ren += rr;
            }
        }
        println!("bench {width}x{height} {set}: {frames} frames: update+emit mean {:.1} us (max {:.1}), render() mean {:.1} us, {} scene commands", upd / f64::from(frames), max_upd, ren / f64::from(frames), gpu_scene.len());
    }
}

fn counter_text_stores(tree: &mut Tree, f: CounterFonts) -> osu_lazer::hud::counter_text::CounterStores {
    osu_lazer::hud::counter_text::CounterStores { text: tree.add_font_store(f.text), wireframes: tree.add_font_store(f.wireframes) }
}

#[allow(dead_code)]
fn main() {
    run(std::env::args().skip(1));
}

fn manifest_dir() -> std::path::PathBuf {
    std::env::var_os("CARGO_MANIFEST_DIR").map_or_else(|| std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")), std::path::PathBuf::from)
}
