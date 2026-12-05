//! A steady-state pass of the playfield (circles approaching, sliders running with their ball, ticks and follow circle, no object
//! created or removed, no judgement raised) must not touch the heap. Same method as `circle_no_alloc.rs`: a counting global allocator
//! counts every allocation, reallocation and free on the thread that armed it. The test plays `repeat_sliders.osu` with the autoplay on
//! the oracle's 4 ms clock; every pass is measured alone and a pass counts as steady when the judge raised nothing in it and the tree
//! has the same number of nodes, of alive nodes and of drawn nodes before and after, no object was created or removed and no slider body rebuilt its path (a node appearing
//! or going away builds transforms and may allocate; `SliderPath::path_to_progress` returns a new `Vec`, so a path rebuild allocates: PROPOSAL for
//! osu-core, an `_into` variant; the number of such passes is printed).

use osu_core::{load_playable, Mods};
use osu_judge::{golden, Judge, Judgement};
use osu_lazer::argon::ArgonSkin;
use osu_lazer::playfield::replay::PassDriver;
use osu_lazer::playfield::{Playfield, PlayfieldAssets};
use osu_render::{FontStore, Scene};
use osu_ui::*;
use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::Cell;
use std::path::PathBuf;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;

struct Counting;

static HEAP_CALLS: AtomicUsize = AtomicUsize::new(0);

thread_local! {
    static ARMED: Cell<bool> = const { Cell::new(false) };
}

/// `ALLOC_TRACE=1`: keep a backtrace of the first few heap calls of a pass, printed when the pass turns out to be steady
static TRACES: AtomicUsize = AtomicUsize::new(0);
static KEPT: std::sync::Mutex<Vec<String>> = std::sync::Mutex::new(Vec::new());

fn note() {
    if ARMED.try_with(Cell::get).unwrap_or(false) {
        HEAP_CALLS.fetch_add(1, Ordering::Relaxed);
        if TRACES.load(Ordering::Relaxed) > 0 && TRACES.fetch_sub(1, Ordering::Relaxed) > 0 {
            ARMED.with(|a| a.set(false));
            let bt = std::backtrace::Backtrace::force_capture().to_string();
            KEPT.lock().expect("kept").push(bt);
            ARMED.with(|a| a.set(true));
        }
    }
}

// SAFETY: forwards to the system allocator unchanged.
unsafe impl GlobalAlloc for Counting {
    unsafe fn alloc(&self, l: Layout) -> *mut u8 {
        note();
        unsafe { System.alloc(l) }
    }
    unsafe fn dealloc(&self, p: *mut u8, l: Layout) {
        note();
        unsafe { System.dealloc(p, l) }
    }
    unsafe fn realloc(&self, p: *mut u8, l: Layout, n: usize) -> *mut u8 {
        note();
        unsafe { System.realloc(p, l, n) }
    }
}

#[global_allocator]
static A: Counting = Counting;

fn count<R>(f: impl FnOnce() -> R) -> (R, usize) {
    HEAP_CALLS.store(0, Ordering::SeqCst);
    ARMED.with(|a| a.set(true));
    let r = f();
    ARMED.with(|a| a.set(false));
    (r, HEAP_CALLS.load(Ordering::SeqCst))
}

fn root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..")
}

#[test]
fn steady_state_passes_do_not_allocate() {
    let assets = root().join(".assets/lazer");
    let mut fonts = FontStore::new(100.0);
    for w in ["Regular", "Light", "SemiBold", "Bold"] {
        if fonts.add_font_files(&assets, &format!("Fonts.Torus.Torus-{w}")).is_err() {
            eprintln!("SKIPPED: .assets/lazer has no fonts");
            return;
        }
    }
    let mut textures = TextureStore::new(&assets, "resources", 2.0);
    let Some(approach) = textures.get("Gameplay/osu/approachcircle") else {
        eprintln!("SKIPPED: .assets/lazer has no approach circle");
        return;
    };
    let fa = root().join("reference/upstream/osu-framework/osu.Framework/Resources/Fonts/FontAwesome5");
    let Ok(pf_assets) = PlayfieldAssets::load(&mut textures, &fa) else {
        eprintln!("SKIPPED: no FontAwesome or repeat-edge-piece");
        return;
    };
    let map = std::fs::read(root().join("reference/maps/repeat_sliders.osu")).expect("reference map");
    let playable = Arc::new(load_playable(&map, &Mods::none()).expect("map"));
    let doc: serde_json::Value = serde_json::from_slice(&std::fs::read(root().join("reference/golden/repeat_sliders.NM.autoplay.json")).expect("autoplay golden")).expect("json");
    let frames = golden::parse_frames(&doc).expect("frames").frames;
    let mut judge = Judge::new(Arc::clone(&playable));
    let first = &playable.objects[0];
    let mut driver = PassDriver::new(&frames, first.start_time, first.time_preempt, 4.0);

    let mut tree = Tree::new();
    tree.set_fonts(fonts);
    let r = tree.root();
    tree.set_size(r, v2(1920.0, 1080.0));
    let mut playfield = Playfield::new(&mut tree, r, ClockId(0), &playable.objects, ArgonSkin::new(approach), pf_assets);
    let mut gpu = Scene::new();
    let mut emitter = Emitter::new();
    let mut out: Vec<Judgement> = Vec::new();

    let (mut steady, mut busy, mut dirty) = (0usize, 0usize, 0usize);
    let mut worst = 0usize;
    let mut traced = false;
    let mut rebuild_passes = 0usize;
    let mut by_stage = [0usize; 3];
    loop {
        let pass = driver.next_pass();
        if pass.time > 12000.0 {
            break;
        }
        let nodes = tree.node_count();
        let rebuilds = playfield.path_rebuilds();
        let alive = alive_nodes(&tree);
        let from = out.len();
        // the judge is osu-judge's (headless rules, own tests); the playfield's work is what must stay off the heap
        judge.update(pass.time, pass.cursor, pass.left, pass.right, &mut out);
        playfield.set_clock(&mut tree, pass.time);
        if pass.time > 3000.0 && std::env::var_os("ALLOC_TRACE").is_some() {
            KEPT.lock().expect("kept").clear();
            TRACES.store(6, Ordering::Relaxed);
        }
        let ((), c_begin) = count(|| playfield.begin_frame(&mut tree, &judge, &out[from..]));
        let ((), c_finish) = count(|| playfield.finish_frame(&mut tree));
        gpu.clear();
        let (_, c_emit) = count(|| emitter.emit(&tree, &mut gpu, EmitOptions::default()));
        let calls = c_begin + c_finish + c_emit;
        let quiet = out.len() == from && tree.node_count() == nodes && !playfield.structure_changed() && playfield.path_rebuilds() == rebuilds && alive_nodes(&tree) == alive;
        // the first passes fill the scratch buffers of the tree, the emitter and the scene
        if playfield.path_rebuilds() != rebuilds {
            rebuild_passes += 1;
        }
        if pass.time < 3000.0 || !quiet {
            busy += 1;
            continue;
        }
        steady += 1;
        if calls > 0 {
            dirty += 1;
            if std::env::var_os("ALLOC_TRACE").is_some() {
                eprintln!("dirty steady pass {} ({} calls)", pass.time, calls);
            }
            if !traced && std::env::var_os("ALLOC_TRACE").is_some() {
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
    eprintln!("{steady} steady passes, {busy} busy ({rebuild_passes} of them with a slider path rebuild); {dirty} steady passes touched the heap (worst {worst} calls); passes by stage (begin_frame, finish_frame, emit): {by_stage:?}");
    assert!(steady > 500, "too few steady passes ({steady}) to prove anything");
    assert_eq!(dirty, 0, "{dirty} of {steady} steady passes touched the heap (worst {worst} calls)");
}

/// The nodes whose lifetime has begun and not ended, and the ones that are drawn (a nested object coming alive or appearing builds
/// transforms and its masking records).
fn alive_nodes(tree: &Tree) -> (usize, usize) {
    let alive = (0..tree.slot_count() as u32).filter(|&i| tree.node(NodeId(i)).is_alive).count();
    let present = (0..tree.slot_count() as u32).filter(|&i| tree.node(NodeId(i)).is_present()).count();
    (alive, present)
}
