//! A steady-state pass of the playfield (circles approaching, sliders running with their ball, ticks and follow circle, no object
//! created or removed, no judgement raised) must not touch the heap. Same method as `circle.rs`: a counting global allocator
//! counts every allocation, reallocation and free on the thread that armed it. The test plays `repeat_sliders.osu` with the autoplay on
//! the oracle's 4 ms clock; every pass is measured alone and a pass counts as steady when the judge raised nothing in it and the tree
//! has the same number of nodes, of alive nodes and of drawn nodes before and after, and no object was created or removed (a node appearing
//! or going away builds transforms and may allocate). A slider body rebuilding its path (`path_to_progress_into` on a reused buffer) does
//! not exclude a pass; the number of such passes is printed.
use osu_core::{load_playable, Mods};
use osu_judge::{golden, Judge, Judgement, ReplayPasses};
use osu_lazer::argon::ArgonSkin;
use osu_lazer::playfield::{Playfield, PlayfieldAssets};
use osu_render::{FontStore, Scene};
use osu_ui::*;
use std::sync::Arc;

use crate::counting::{count, set_hook};
use std::sync::atomic::{AtomicUsize, Ordering};
use crate::common::{root};

/// `ALLOC_TRACE=1`: keep a backtrace of the first few heap calls of a pass, printed when the pass turns out to be steady
static TRACES: AtomicUsize = AtomicUsize::new(0);
static KEPT: std::sync::Mutex<Vec<String>> = std::sync::Mutex::new(Vec::new());

fn keep_backtrace(_n: usize) {
    if TRACES.load(Ordering::Relaxed) > 0 && TRACES.fetch_sub(1, Ordering::Relaxed) > 0 {
        let bt = std::backtrace::Backtrace::force_capture().to_string();
        KEPT.lock().expect("kept").push(bt);
    }
}

#[test]
fn steady_state_passes_do_not_allocate() {
    steady_state(false);
}

/// The same with lazer's classic file skin (`SkinKind::Legacy`: hit circles, numbers, approach circles and judgements are its pieces).
#[test]
fn steady_state_passes_do_not_allocate_with_a_file_skin() {
    steady_state(true);
}

// The spinner passes: the spins-per-minute reading changes on (nearly) every frame of a spinner, and the bonus counter on every
// completed spin, so these passes measure the counters' text and transform work in steady state. `ALLOC_TRACE=1` prints a backtrace of
// the first heap-touching steady pass (from `ALLOC_TRACE_FROM` ms, default 3000).

fn steady_state(file_skin: bool) {
    steady_state_of(file_skin, "repeat_sliders", 12000.0, 3000.0);
}

/// Spinner frames with the Argon skin. The warm-up runs past the first two spinners (43497 to 45438 and 76492 to 80374 ms): their first
/// frames load each digit's glyph and grow the counters' text buffers and transform lists to the longest readings (the second spinner is
/// the first whose bonus counter reaches MAX), which is first use, not steady state. The measured spinner is the third (136659 to
/// 139659 ms).
#[test]
fn spinner_steady_state_passes_do_not_allocate() {
    steady_state_of(false, "spinner_heavy", 141000.0, 82000.0);
}

/// The same with lazer's classic file skin (the legacy spinner pieces).
#[test]
fn spinner_steady_state_passes_do_not_allocate_with_a_file_skin() {
    steady_state_of(true, "spinner_heavy", 141000.0, 82000.0);
}

/// Speed budgets (`tools/check/speed-budget.sh`, ignored in normal runs): the milliseconds the three stages of every pass of the
/// run above take together. The run is the same one, so its zero-allocation checks hold here too.
#[test]
#[ignore = "speed budget: run by tools/check/speed-budget.sh"]
fn budget_playfield_argon() {
    let ms = steady_state_of(false, "repeat_sliders", 12000.0, 3000.0);
    // a skipped run prints no BUDGET line, so speed-budget.sh reports the measure as missing instead of passing at 0 ms
    if ms > 0.0 {
        println!("BUDGET playfield_argon_ms {ms:.2}");
    }
}

#[test]
#[ignore = "speed budget: run by tools/check/speed-budget.sh"]
fn budget_playfield_file_skin() {
    let ms = steady_state_of(true, "repeat_sliders", 12000.0, 3000.0);
    if ms > 0.0 {
        println!("BUDGET playfield_file_skin_ms {ms:.2}");
    }
}

/// Returns the total time of the three stages over every pass, in ms (0 when the test skipped). Passes before `warmup` ms are not counted
/// as steady (the first passes fill the scratch buffers, load glyphs on first use and grow the text buffers).
fn steady_state_of(file_skin: bool, map_name: &str, until: f64, warmup: f64) -> f64 {
    let assets = root().join(".assets/lazer");
    let mut fonts = FontStore::new(100.0);
    for w in ["Regular", "Light", "SemiBold", "Bold"] {
        if fonts.add_font_files(&assets, &format!("Fonts.Torus.Torus-{w}")).is_err() {
            skipped!(".assets/lazer has no fonts");
            return 0.0;
        }
    }
    let mut textures = TextureStore::new(&assets, "resources", 2.0);
    let Some(approach) = textures.get("Gameplay/osu/approachcircle") else {
        skipped!(".assets/lazer has no approach circle");
        return 0.0;
    };
    let fa = root().join("reference/upstream/osu-framework/osu.Framework/Resources/Fonts/FontAwesome5");
    let Ok(pf_assets) = PlayfieldAssets::load(&mut textures, &fa) else {
        skipped!("no FontAwesome or repeat-edge-piece");
        return 0.0;
    };
    let map = std::fs::read(root().join(format!("reference/maps/{map_name}.osu"))).expect("reference map");
    let playable = Arc::new(load_playable(&map, &Mods::none()).expect("map"));
    let doc: serde_json::Value = serde_json::from_slice(&std::fs::read(root().join(format!("reference/golden/{map_name}.NM.autoplay.json"))).expect("autoplay golden")).expect("json");
    let frames = golden::parse_frames(&doc).expect("frames").frames;
    let mut judge = Judge::new(Arc::clone(&playable));
    let first = &playable.objects[0];
    let mut driver = ReplayPasses::new(&frames, first.start_time, first.time_preempt, 4.0);

    let mut tree = Tree::new();
    tree.set_fonts(fonts);
    let r = tree.root();
    tree.set_size(r, v2(1920.0, 1080.0));
    let skin = if file_skin {
        let folder = root().join(".assets/lazer-classic");
        if !folder.join("hitcircle@2x.png").exists() {
            skipped!(".assets/lazer-classic is missing");
            return 0.0;
        }
        let src = osu_lazer::hud::legacy::FolderSkin::new(folder);
        let legacy = osu_lazer::legacy::LegacyFieldSkin::load(&mut tree, &src, "skin:osu! \"classic\" (2013)").expect("the classic skin's pictures");
        ArgonSkin::legacy(approach, Arc::new(legacy))
    } else {
        ArgonSkin::new(approach)
    };
    let mut playfield = Playfield::new(&mut tree, r, ClockId(0), Arc::clone(&playable), skin, pf_assets, 0);
    let mut gpu = Scene::new();
    let mut emitter = Emitter::new();
    let mut out: Vec<Judgement> = Vec::new();

    let (mut steady, mut busy, mut dirty) = (0usize, 0usize, 0usize);
    let mut worst = 0usize;
    let mut traced = false;
    let mut rebuild_passes = 0usize;
    let mut by_stage = [0usize; 3];
    let mut stage_time = [0f64; 3];
    loop {
        let pass = driver.next().expect("endless");
        if pass.time > until {
            break;
        }
        let nodes = tree.node_count();
        let rebuilds = playfield.path_rebuilds();
        let alive = alive_nodes(&tree);
        let from = out.len();
        // the judge is osu-judge's (headless rules, own tests); the playfield's work is what must stay off the heap
        judge.update(pass.time, osu_core::Vec2::new(pass.input.x, pass.input.y), pass.input.left, pass.input.right, &mut out);
        playfield.set_clock(&mut tree, pass.time);
        let trace_from = std::env::var("ALLOC_TRACE_FROM").ok().and_then(|v| v.parse::<f64>().ok()).unwrap_or(3000.0);
        if pass.time > trace_from && std::env::var_os("ALLOC_TRACE").is_some() {
            KEPT.lock().expect("kept").clear();
            TRACES.store(6, Ordering::Relaxed);
            set_hook(Some(keep_backtrace));
        }
        let t0 = std::time::Instant::now();
        let ((), c_begin) = count(|| playfield.begin_frame(&mut tree, &judge, &out[from..]));
        let t1 = std::time::Instant::now();
        let ((), c_finish) = count(|| playfield.finish_frame(&mut tree));
        gpu.clear();
        let t2 = std::time::Instant::now();
        let (_, c_emit) = count(|| emitter.emit(&tree, &mut gpu, EmitOptions::default()));
        let t3 = std::time::Instant::now();
        stage_time[0] += (t1 - t0).as_secs_f64();
        stage_time[1] += (t2 - t1).as_secs_f64();
        stage_time[2] += (t3 - t2).as_secs_f64();
        let calls = c_begin + c_finish + c_emit;
        let quiet = out.len() == from && tree.node_count() == nodes && !playfield.structure_changed() && alive_nodes(&tree) == alive;
        // the first passes fill the scratch buffers of the tree, the emitter and the scene
        if playfield.path_rebuilds() != rebuilds {
            rebuild_passes += 1;
        }
        if pass.time < warmup || !quiet {
            busy += 1;
            continue;
        }
        steady += 1;
        if calls > 0 {
            dirty += 1;
            if std::env::var_os("ALLOC_TRACE").is_some() {
                eprintln!("dirty steady pass {} ({} calls)", pass.time, calls);
            }
            if !traced && pass.time > trace_from && std::env::var_os("ALLOC_TRACE").is_some() {
                traced = true;
                for bt in KEPT.lock().expect("kept").iter() {
                    eprintln!("steady pass at {} touched the heap:
{bt}", pass.time);
                }
            }
            worst = worst.max(calls);
            by_stage[0] += usize::from(c_begin > 0);
            by_stage[1] += usize::from(c_finish > 0);
            by_stage[2] += usize::from(c_emit > 0);
        }
    }
    eprintln!("{steady} steady passes, {busy} busy, {rebuild_passes} passes with a slider path rebuild; {dirty} steady passes touched the heap (worst {worst} calls); passes by stage (begin_frame, finish_frame, emit): {by_stage:?}");
    eprintln!("STAGE_MS begin_frame {:.1} finish_frame {:.1} emit {:.1} total {:.1}", stage_time[0] * 1e3, stage_time[1] * 1e3, stage_time[2] * 1e3, stage_time.iter().sum::<f64>() * 1e3);
    assert!(steady > 500, "too few steady passes ({steady}) to prove anything");
    assert_eq!(dirty, 0, "{dirty} of {steady} steady passes touched the heap (worst {worst} calls)");
    stage_time.iter().sum::<f64>() * 1e3
}

/// The nodes whose lifetime has begun and not ended, and the ones that are drawn (a nested object coming alive or appearing builds
/// transforms and its masking records).
fn alive_nodes(tree: &Tree) -> (usize, usize) {
    let alive = (0..tree.slot_count() as u32).filter(|&i| tree.node(NodeId(i)).is_alive).count();
    let present = (0..tree.slot_count() as u32).filter(|&i| tree.node(NodeId(i)).is_present()).count();
    (alive, present)
}
