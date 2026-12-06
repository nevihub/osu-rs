//! The pause-menu slice against the oracle (`docs/LAZER-PORT.md`, step 3): the layout / tree check, the event-trace check and the pixel
//! check of lazer's `PauseOverlay` over the `Player` hierarchy, at 1920x1080 and 1280x720, run with `tools/ui-compare/ui_compare.py`.
//!
//! * tree: every node of the overlay at 8 times, geometry 0.5 px (the compare script's defaults are tighter), colour / alpha, text, order.
//! * trace: 63 entries (samples with their random frequency and balance, hover / click / key events, key-binding actions, probes), exact.
//! * pixels (needs a GPU adapter): the overlay alone against `reference/golden/ui/events{,720}-iso` (oracle run with `ORACLE_ISOLATE=1`, so
//!   no game behind the overlay). Region mean 2/255 and edge-tolerant max per the compare script (docs/LAZER-PORT.md). Lazer packs its texture atlas
//!   in the order the whole game asked for textures; that order comes from `atlas.jsonl` next to the golden pixels (the oracle's `ORACLE_ATLAS_LOG`,
//!   see `feed_atlas_order`), and osu-render ports `TextureAtlas` placement and the Direct3D11 mip chain.
//!
//! The tests skip (and say so) when the goldens, `.assets/lazer`, python or the GPU are missing. A frame of the idle overlay must not
//! touch the heap (counting allocator, as in `circle_no_alloc.rs`).
include!(concat!(env!("CARGO_MANIFEST_DIR"), "/../../tools/test-support/skip.rs"));


use osu_lazer::slice::{PauseSlice, SliceConfig, STEP_MS};
use osu_render::{RenderConfig, Renderer, Scene};
use osu_ui::*;
use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::Cell;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicUsize, Ordering};

struct Counting;

static HEAP_CALLS: AtomicUsize = AtomicUsize::new(0);

thread_local! {
    static ARMED: Cell<bool> = const { Cell::new(false) };
}

fn note() {
    if ARMED.try_with(Cell::get).unwrap_or(false) {
        HEAP_CALLS.fetch_add(1, Ordering::Relaxed);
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

const TIMES: [f64; 8] = [0.0, 400.0, 800.0, 1000.0, 1400.0, 2000.0, 2600.0, 3600.0];

fn root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..")
}

/// A slice with the oracle's input script, or `None` (with the reason printed) when this checkout lacks what it needs.
fn slice(width: u32, height: u32) -> Option<PauseSlice> {
    let script = std::fs::read_to_string(root().join("tools/lazer-oracle/scripts/pause-events.json")).ok()?;
    slice_with(width, height, serde_json::from_str(&script).ok()?)
}

fn slice_with(width: u32, height: u32, script: serde_json::Value) -> Option<PauseSlice> {
    let assets = root().join(".assets/lazer");
    if !assets.join("Fonts.Torus.Torus-Regular.bin").exists() {
        skipped!(".assets/lazer has no fonts");
        return None;
    }
    Some(PauseSlice::new(SliceConfig { width, height, script, snapshot_times: TIMES.to_vec(), assets }))
}

/// lazer's texture atlases hold their pictures in the order the whole game asked for textures, which the slice cannot know: the oracle's
/// `ORACLE_ATLAS_LOG` (one line per `TextureAtlas.Add`, next to the golden pixels) gives it. Every picture the slice registers with a
/// name in that log takes lazer's place in the atlas (osu-render `set_ui_atlas_script`; pictures in a different place would be cut
/// differently by the mipmap levels, which shows as glyph-edge differences). The places the log gives are checked against osu-render's
/// port of `TextureAtlas.findPosition`. `None` (and a message) when the log is missing.
fn feed_atlas_order(golden_dir: &Path) -> Option<()> {
    let text = std::fs::read_to_string(golden_dir.join("atlas.jsonl")).ok().or_else(|| {
        skipped!("{} has no atlas.jsonl", golden_dir.display());
        None
    })?;
    let rows: Vec<serde_json::Value> = text.lines().map(|l| serde_json::from_str(l).expect("atlas log line")).collect();
    for (kind, store) in [("fonts", osu_render::UiStore::Fonts), ("textures", osu_render::UiStore::Textures)] {
        let rows: Vec<&serde_json::Value> = rows.iter().filter(|r| r["store"] == kind && !r["page"].is_null()).collect();
        let entries: Vec<osu_render::UiScriptEntry> = rows
            .iter()
            .map(|r| osu_render::UiScriptEntry { name: r["name"].as_str().expect("name").to_string(), width: r["w"].as_u64().expect("w") as u32, height: r["h"].as_u64().expect("h") as u32 })
            .collect();
        let placed = osu_render::set_ui_atlas_script(store, &entries);
        let mut pages = std::collections::HashMap::new();
        for (r, p) in rows.iter().zip(&placed) {
            let (page, x, y) = p.expect("a picture of lazer's atlas fits a page");
            assert_eq!((x as u64, y as u64), (r["x"].as_u64().expect("x"), r["y"].as_u64().expect("y")), "place of {} in lazer's {kind} atlas", r["name"]);
            // the page numbers differ, but the pictures that shared a page in lazer share one here
            assert_eq!(*pages.entry(r["page"].as_u64().expect("page")).or_insert(page), page, "page of {} in lazer's {kind} atlas", r["name"]);
        }
    }
    Some(())
}

fn python() -> Option<&'static str> {
    ["python", "python3"].into_iter().find(|p| Command::new(p).arg("--version").output().is_ok_and(|o| o.status.success()))
}

fn out_dir(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("osu-lazer-pause-slice-{}-{name}", std::process::id()));
    std::fs::create_dir_all(&dir).expect("temp dir");
    dir
}

/// `ui_compare.py <mode> <golden> <ours> <extra...>`; the script's output when it fails.
fn compare(py: &str, mode: &str, golden: &Path, ours: &Path, extra: &[&str]) -> Result<String, String> {
    let out = Command::new(py)
        .arg("-I")
        .arg(root().join("tools/ui-compare/ui_compare.py"))
        .arg(mode)
        .arg(golden)
        .arg(ours)
        .args(extra)
        .output()
        .expect("python runs");
    let text = String::from_utf8_lossy(&out.stdout).to_string() + &String::from_utf8_lossy(&out.stderr);
    if out.status.success() { Ok(text) } else { Err(text) }
}

/// Tree and trace of one viewport. `golden` is the oracle's `pause-events.json` of that size.
fn check_tree_and_trace(width: u32, height: u32, golden: &str) {
    let golden = root().join(golden);
    let (Some(py), true) = (python(), golden.exists()) else {
        skipped!("python or {} is missing", golden.display());
        return;
    };
    let Some(mut slice) = slice(width, height) else { return };
    slice.run(*TIMES.last().expect("times"));
    let out = out_dir(&format!("{width}"));
    let ours = out.join("pause-events.json");
    slice.write_document(&ours).expect("write the document");
    assert_eq!(slice.snapshots.len(), TIMES.len());
    // the compare script's own tolerances: geometry 1e-3 px, colour and alpha 1e-3
    if let Err(e) = compare(py, "tree", &golden, &ours, &[]) {
        panic!("tree check at {width}x{height}:\n{e}");
    }
    if let Err(e) = compare(py, "trace", &golden, &ours, &[]) {
        panic!("trace check at {width}x{height}:\n{e}");
    }
    let _ = std::fs::remove_dir_all(out);
}

#[test]
fn pause_slice_tree_and_trace_match_oracle_1080() {
    check_tree_and_trace(1920, 1080, "reference/golden/ui/events/pause-events.json");
}

#[test]
fn pause_slice_tree_and_trace_match_oracle_720() {
    check_tree_and_trace(1280, 720, "reference/golden/ui/events720/pause-events.json");
}

/// The atlas order is process-wide state of osu-render: the two pixel checks must not interleave.
static PIXEL_CHECKS: std::sync::Mutex<()> = std::sync::Mutex::new(());

fn check_pixels(width: u32, height: u32, golden_dir: &str) {
    let _one_at_a_time = PIXEL_CHECKS.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    let golden = root().join(golden_dir);
    let (Some(py), true) = (python(), golden.join("pause-events.json").exists()) else {
        skipped!("python or {} is missing", golden.display());
        return;
    };
    if feed_atlas_order(&golden).is_none() {
        return;
    }
    let Some(mut slice) = slice(width, height) else { return };
    let cfg = RenderConfig { background: [0.0, 0.0, 0.0, 1.0], ..Default::default() };
    let Ok(mut renderer) = pollster::block_on(Renderer::new_offscreen(width, height, cfg)) else {
        skipped!("no usable GPU adapter");
        return;
    };
    let out = out_dir(&format!("px{width}"));
    let mut scene = Scene::new();
    let mut emitter = Emitter::new();
    let mut t = 0.0;
    while t <= *TIMES.last().expect("times") {
        slice.step(t);
        if TIMES.contains(&t) {
            scene.clear();
            emitter.emit(&slice.tree, &mut scene, EmitOptions { strict: true });
            renderer.render(&scene).expect("render");
            renderer.read_pixels().expect("pixels").save(out.join(format!("pause-events.t{t}.png"))).expect("save");
        }
        t += STEP_MS;
    }
    for (i, t) in TIMES.iter().enumerate() {
        let name = format!("pause-events.t{t}.png");
        let snap = i.to_string();
        // lazer's info text has no size at t=0 (its box is empty in the oracle's own dump): nothing to compare there, and only there
        let allow: &[&str] = if *t == 0.0 { &["--allow-empty", "info"] } else { &[] };
        let r = compare(
            py,
            "png",
            &golden.join(&name),
            &out.join(&name),
            &[
                "--dump", golden.join("pause-events.json").to_str().expect("utf8"), "--snap", &snap,
                "--region", "header=@path:0.2.0.0",
                "--region", "continue=@path:0.2.1.0.0",
                "--region", "retry=@path:0.2.1.0.1",
                "--region", "quit=@path:0.2.1.0.2",
                "--region", "info=@path:0.2.2.0.0",
                // docs/LAZER-PORT.md tolerances: region mean 2/255, larger differences only at edges (the script's defaults).
                "--mean-tol", "2",
            ]
            .iter()
            .chain(allow)
            .copied()
            .collect::<Vec<&str>>(),
        );
        if let Err(e) = r {
            panic!("pixel check at {width}x{height}, t={t}:\n{e}");
        }
    }
    let _ = std::fs::remove_dir_all(out);
}

#[test]
fn pause_slice_pixels_match_oracle_1080() {
    check_pixels(1920, 1080, "reference/golden/ui/events-iso");
}

#[test]
fn pause_slice_pixels_match_oracle_720() {
    check_pixels(1280, 720, "reference/golden/ui/events720-iso");
}

#[test]
fn idle_overlay_does_not_allocate() {
    // no input at all: the overlay is shown and nothing is hovered (a hovered button animates its text spacing for seconds, and each step
    // of that lays the text out again, which allocates); the triangles move and respawn, the clock runs
    let Some(mut slice) = slice_with(1920, 1080, serde_json::json!({ "events": [] })) else { return };
    slice.run(1100.0);
    let mut scene = Scene::new();
    let mut emitter = Emitter::new();
    fn frame(slice: &mut PauseSlice, scene: &mut Scene, emitter: &mut Emitter, t: f64) {
        slice.tree.set_clock_time(ClockId(0), t);
        slice.tree.update();
        scene.clear();
        emitter.emit(&slice.tree, scene, EmitOptions::default());
    }
    // warm up: buffers reach their size
    let mut t = 1100.0;
    for _ in 0..25 {
        t += STEP_MS;
        frame(&mut slice, &mut scene, &mut emitter, t);
    }
    assert!(!scene.is_empty(), "the overlay drew nothing");
    // DEBUG split
    for which in 0..2 {
        HEAP_CALLS.store(0, Ordering::SeqCst);
        ARMED.with(|a| a.set(true));
        for _ in 0..10 {
            t += STEP_MS;
            if which == 0 {
                slice.tree.set_clock_time(ClockId(0), t);
                slice.tree.update();
            } else {
                scene.clear();
                emitter.emit(&slice.tree, &mut scene, EmitOptions::default());
            }
        }
        ARMED.with(|a| a.set(false));
        eprintln!("DEBUG {} calls {}", if which == 0 { "update" } else { "emit" }, HEAP_CALLS.load(Ordering::SeqCst));
    }
    HEAP_CALLS.store(0, Ordering::SeqCst);
    ARMED.with(|a| a.set(true));
    for _ in 0..70 {
        t += STEP_MS;
        frame(&mut slice, &mut scene, &mut emitter, t);
    }
    ARMED.with(|a| a.set(false));
    let calls = HEAP_CALLS.load(Ordering::SeqCst);
    assert_eq!(calls, 0, "an idle frame of the overlay touched the heap {calls} times over 70 frames");
}
