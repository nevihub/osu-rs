//! A steady-state frame of the hit circles (the clock moves, the circles' transforms run, the pieces update, the tree is walked into a
//! `Scene`) must not touch the heap. Same method as `crates/osu-ui/tests/no_alloc.rs`: a counting global allocator counts every
//! allocation, reallocation and free on the thread that armed it; the test warms the scene up, then requires zero calls over frames
//! that hold no event (an event, a circle appearing or being hit, builds transforms and may allocate).
include!(concat!(env!("CARGO_MANIFEST_DIR"), "/../../tools/test-support/skip.rs"));


use osu_core::{load_playable, Mods};
use osu_lazer::argon::{ArgonSkin, HitCircleScene};
use osu_render::{FontStore, Scene};
use osu_ui::*;
use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::Cell;
use std::path::PathBuf;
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

struct Rig {
    tree: Tree,
    scene: HitCircleScene,
    gpu: Scene,
    emitter: Emitter,
    time: f64,
}

impl Rig {
    /// `None` when this checkout has no `.assets/lazer`.
    fn new() -> Option<Rig> {
        let assets = root().join(".assets/lazer");
        let mut fonts = FontStore::new(100.0);
        for w in ["Regular", "Light", "SemiBold", "Bold"] {
            if fonts.add_font_files(&assets, &format!("Fonts.Torus.Torus-{w}")).is_err() {
                skipped!(".assets/lazer has no fonts");
                return None;
            }
        }
        let mut textures = TextureStore::new(&assets, "resources", 2.0);
        let Some(approach) = textures.get("Gameplay/osu/approachcircle") else {
            skipped!(".assets/lazer has no approach circle");
            return None;
        };
        let map = std::fs::read(root().join("reference/maps/linear.osu")).expect("reference/maps/linear.osu");
        let playable = load_playable(&map, &Mods::none()).expect("linear.osu");
        let mut tree = Tree::new();
        tree.set_fonts(fonts);
        let r = tree.root();
        tree.set_size(r, v2(1920.0, 1080.0));
        let scene = HitCircleScene::new(&mut tree, r, ClockId(0), &playable.objects, ArgonSkin::new(approach));
        Some(Rig { tree, scene, gpu: Scene::new(), emitter: Emitter::new(), time: 4800.0 })
    }

    /// One frame of 4 ms; the autoplay hits a circle at the first frame at or after its start time.
    fn frame(&mut self) {
        self.time += 4.0;
        self.scene.set_clock(&mut self.tree, self.time);
        for i in 0..self.scene.objects().len() {
            let start = self.scene.objects()[i].start_time;
            if start <= self.time && start > self.time - 4.0 {
                self.scene.hit(&mut self.tree, i);
            }
        }
        self.scene.create_due(&mut self.tree);
        self.scene.update(&mut self.tree);
        self.gpu.clear();
        self.emitter.emit(&self.tree, &mut self.gpu, EmitOptions::default());
    }

    fn run_to(&mut self, t: f64) {
        while self.time < t {
            self.frame();
        }
    }
}

#[test]
fn approaching_circles_do_not_allocate_in_steady_state() {
    let Some(mut rig) = Rig::new() else { return };
    // circles 6410, 6608 and 6706 appear at 5810, 6008 and 6106 (AR 8: 600 ms) and wait for their start times
    rig.run_to(6120.0);
    for start in [6410.0, 6608.0, 6706.0] {
        let i = rig.scene.index_of(start).expect("circle in the map");
        assert!(rig.scene.circle(i).is_some(), "circle {start} should be alive at 6120 ms");
    }
    // the emitter batches same-texture quads into few commands, so only require that it drew something
    assert!(!rig.gpu.is_empty(), "the scene is empty");
    let ((), calls) = count(|| {
        for _ in 0..70 {
            rig.frame();
        }
    });
    assert!(rig.time < 6410.0, "the window ran into the first hit (to {})", rig.time);
    assert_eq!(calls, 0, "an approach frame touched the heap {calls} times over 70 frames");
}

#[test]
fn hit_animations_do_not_allocate_in_steady_state() {
    let Some(mut rig) = Rig::new() else { return };
    // circle 6410 is hit at 6412 and animates for 800 ms; 6608 is hit at 6608 (between the two hits there is no event)
    rig.run_to(6440.0);
    let ((), calls) = count(|| {
        for _ in 0..40 {
            rig.frame();
        }
    });
    assert!(rig.time < 6604.0, "the window ran into the next hit (to {})", rig.time);
    assert_eq!(calls, 0, "a hit-animation frame touched the heap {calls} times over 40 frames");
}
