//! A steady-state frame of the gameplay HUD (the clock moves, the values stay, the HUD updates and the tree is walked into a `Scene`)
//! must not touch the heap. Same method as `circle_no_alloc.rs`: a counting global allocator counts the calls on the thread that armed
//! it; the test warms the HUD up (fade-ins, the graph, the rolling counters settle), then requires zero calls over frames that hold no
//! event. Needs `.assets/lazer` (git-ignored); without it the tests skip.

use osu_lazer::hud::fonts::CounterFonts;
use osu_lazer::hud::*;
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

struct Rig {
    tree: Tree,
    hud: Hud,
    gpu: Scene,
    emitter: Emitter,
    clock: ClockId,
    time: f64,
}

impl Rig {
    /// `None` when this checkout has no `.assets/lazer`.
    fn new(skin: HudSkin) -> Option<Rig> {
        let assets = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../.assets/lazer");
        let mut fonts = FontStore::new(100.0);
        for w in ["Regular", "Light", "SemiBold", "Bold"] {
            if fonts.add_font_files(&assets, &format!("Fonts.Torus.Torus-{w}")).is_err() || fonts.add_font_files(&assets, &format!("Fonts.Torus_Alternate.Torus-Alternate-{w}")).is_err() {
                eprintln!("SKIPPED: .assets/lazer has no fonts");
                return None;
            }
        }
        for w in ["Light", "Bold", "Black"] {
            if fonts.add_font_files(&assets, &format!("Fonts.Venera.Venera-{w}")).is_err() {
                eprintln!("SKIPPED: .assets/lazer has no fonts");
                return None;
            }
        }
        let Ok(counter_fonts) = CounterFonts::load(&assets) else {
            eprintln!("SKIPPED: .assets/lazer has no counter textures");
            return None;
        };
        let textures = HudTextures::load(&assets);
        let mut tree = Tree::new();
        tree.set_fonts(fonts);
        let stores = counter_text::CounterStores { text: tree.add_font_store(counter_fonts.text), wireframes: tree.add_font_store(counter_fonts.wireframes) };
        let screen = v2(1920.0, 1080.0);
        let r = tree.root();
        tree.set_size(r, screen);
        let content = tree.add(r, Kind::Container);
        let scale = (screen.x / 1366.0).max(screen.y / 768.0);
        tree.set_scale(content, v2(scale, scale));
        tree.set_width(content, 1.0 / scale);
        tree.set_height(content, 1.0 / scale);
        let clock = tree.add_clock(0.0);
        let hud = Hud::new(&mut tree, content, overlay::HudConfig { skin, setup: HudSetup::default(), counter_stores: stores, textures, clock, playfield_skin_layer: (v2(0.0, 0.0), v2(1366.0, 768.0)) });
        Some(Rig { tree, hud, gpu: Scene::new(), emitter: Emitter::new(), clock, time: -4.0 })
    }

    fn frame(&mut self) {
        self.time += 4.0;
        self.tree.set_clock_time(self.clock, self.time);
        let state = HudState { total_score: 123_456, combo: 42, accuracy: 0.97, performance_points: Some(100.0), ..HudState::default() };
        self.hud.frame(&mut self.tree, &HudFrame { time: self.time, state, cursor: Vec2::ZERO, judgements: &[] });
        self.gpu.clear();
        self.emitter.emit(&self.tree, &mut self.gpu, EmitOptions::default());
    }
}

fn steady_state(skin: HudSkin) {
    let Some(mut rig) = Rig::new(skin) else { return };
    // fade-ins (300 to 1000 ms), the rolling counters (up to 1000 ms) and the graph (1052 ms) are done well before 3 s; the Triangles
    // particle nodes spawn and retire continuously and reach their buffers' capacity after about 5 s (750 frames still allocated 10 times)
    for _ in 0..3000 {
        rig.frame();
    }
    assert!(!rig.gpu.is_empty(), "the scene is empty");
    let ((), calls) = count(|| {
        for _ in 0..100 {
            rig.frame();
        }
    });
    assert_eq!(calls, 0, "a steady HUD frame touched the heap {calls} times over 100 frames");
}

#[test]
fn argon_hud_does_not_allocate_in_steady_state() {
    steady_state(HudSkin::Argon);
}

#[test]
fn triangles_hud_does_not_allocate_in_steady_state() {
    steady_state(HudSkin::Triangles);
}
