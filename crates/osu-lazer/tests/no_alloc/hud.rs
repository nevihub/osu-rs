//! A steady-state frame of the gameplay HUD (the clock moves, the values stay, the HUD updates and the tree is walked into a `Scene`)
//! must not touch the heap. Same method as `circle.rs`: a counting global allocator counts the calls on the thread that armed
//! it; the test warms the HUD up (fade-ins, the graph, the rolling counters settle), then requires zero calls over frames that hold no
//! event. Needs `.assets/lazer` (git-ignored); without it the tests skip.
use osu_lazer::hud::fonts::CounterFonts;
use osu_lazer::hud::*;
use osu_render::{FontStore, Scene};
use osu_ui::*;

use crate::counting::{count, set_hook};

thread_local! {
    /// The osu stacks of the allocations seen while `HUD_ALLOC_TRACE` is set (what to fix when a test fails).
    static TRACES: std::cell::RefCell<Vec<String>> = const { std::cell::RefCell::new(Vec::new()) };
}

/// Keeps the osu frames of the stack of a heap call, once per distinct stack.
fn keep_stack(_n: usize) {
    let bt = std::backtrace::Backtrace::force_capture().to_string();
    let lines: Vec<&str> = bt.lines().filter(|l| l.contains("osu_ui::") || l.contains("osu_lazer::") || l.contains("osu_render::")).take(5).collect();
    let key = lines.iter().map(|l| l.trim().split_once(": ").map_or(*l, |x| x.1)).collect::<Vec<_>>().join(" <- ");
    drop(bt);
    let _ = TRACES.try_with(|t| {
        if let Ok(mut t) = t.try_borrow_mut()
            && !t.contains(&key)
        {
            t.push(key);
        }
    });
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
        Rig::with_setup(skin, HudSetup::default())
    }

    fn with_setup(skin: HudSkin, setup: HudSetup) -> Option<Rig> {
        let assets = crate::common::manifest_dir().join("../../.assets/lazer");
        let mut fonts = FontStore::new(100.0);
        for w in ["Regular", "Light", "SemiBold", "Bold"] {
            if fonts.add_font_files(&assets, &format!("Fonts.Torus.Torus-{w}")).is_err() || fonts.add_font_files(&assets, &format!("Fonts.Torus_Alternate.Torus-Alternate-{w}")).is_err() {
                skipped!(".assets/lazer has no fonts");
                return None;
            }
        }
        for w in ["Light", "Bold", "Black"] {
            if fonts.add_font_files(&assets, &format!("Fonts.Venera.Venera-{w}")).is_err() {
                skipped!(".assets/lazer has no fonts");
                return None;
            }
        }
        let Ok(counter_fonts) = CounterFonts::load(&assets) else {
            skipped!(".assets/lazer has no counter textures");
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
        // relative to the screen (without the axes the container was 0.7 px wide and the HUD stood outside the screen, masked away)
        tree.set_relative_size_axes(content, Axes::BOTH);
        tree.set_width(content, 1.0 / scale);
        tree.set_height(content, 1.0 / scale);
        let clock = tree.add_clock(0.0);
        let legacy = if skin == HudSkin::Legacy {
            let dir = crate::common::manifest_dir().join("../../.assets/lazer-classic");
            if !dir.exists() {
                skipped!(".assets/lazer-classic is missing");
                return None;
            }
            Some(legacy::LegacyHudSkin::load(&mut tree, &legacy::FolderSkin::new(dir), "classic").expect("the classic skin's pictures"))
        } else {
            None
        };
        let hud = Hud::new(&mut tree, content, overlay::HudConfig { skin, setup, counter_stores: stores, textures, clock, playfield_skin_layer: (v2(0.0, 0.0), v2(1366.0, 768.0)), legacy });
        Some(Rig { tree, hud, gpu: Scene::new(), emitter: Emitter::new(), clock, time: -4.0 })
    }

    fn frame(&mut self) {
        let state = HudState { total_score: 123_456, combo: 42, accuracy: 0.97, performance_points: Some(100.0), ..HudState::default() };
        self.frame_with(state);
    }

    fn frame_with(&mut self, state: HudState) {
        self.time += 4.0;
        self.tree.set_clock_time(self.clock, self.time);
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

/// Frames whose values change (score, combo, accuracy, health, performance points, the keys) must not touch the heap either once the
/// text buffers have grown to the longest string they hold.
fn changing_values(skin: HudSkin) {
    // a loaded replay shows the key counters (a hidden display keeps its transforms pending, as lazer's does)
    let Some(mut rig) = Rig::with_setup(skin, HudSetup { replay_loaded: true, ..HudSetup::default() }) else { return };
    let state_at = |i: u32| {
        let k = |n: u32| osu_lazer::hud::KeyState { count: (i / (2 * n)) as i32, down: (i / n) % 2 == 1 };
        HudState {
            total_score: i64::from(i) * 1237 % 1_000_000_000,
            classic_score: i64::from(i) * 1237 % 1_000_000_000 * 3,
            combo: (i % 1200) as i32,
            max_combo: (i % 1200) as i32,
            accuracy: 0.5 + f64::from(i % 500) / 1000.0,
            health: f64::from(i % 100) / 100.0,
            performance_points: Some(f64::from(i % 3000) / 3.0),
            miss_count: i / 400,
            keys: [k(13), k(29), k(7)],
        }
    };
    // long enough for the fade-ins, the rolling counters, the graph and the particles; the strings reach their longest at 1200 combo,
    // 99.9 % and 999999999 points
    for i in 0..4000 {
        rig.frame_with(state_at(i));
    }
    assert!(!rig.gpu.is_empty(), "the scene is empty");
    set_hook(std::env::var_os("HUD_ALLOC_TRACE").map(|_| keep_stack as fn(usize)));
    let ((), calls) = count(|| {
        for i in 4000..4600 {
            rig.frame_with(state_at(i));
        }
    });
    let traces = TRACES.with(|t| t.borrow().join("
"));
    assert_eq!(calls, 0, "frames with changing values touched the heap {calls} times over 600 frames
{traces}");
}

#[test]
fn argon_hud_does_not_allocate_when_values_change() {
    changing_values(HudSkin::Argon);
}

#[test]
fn triangles_hud_does_not_allocate_when_values_change() {
    changing_values(HudSkin::Triangles);
}

#[test]
fn legacy_hud_does_not_allocate_in_steady_state() {
    steady_state(HudSkin::Legacy);
}

#[test]
fn legacy_hud_does_not_allocate_when_values_change() {
    changing_values(HudSkin::Legacy);
}

/// A long gameplay leaderboard: rows that trade places, the scroll that follows them and the flow's eased height. The first overtakes
/// warm the rows' transforms up; the ones counted move as far.
#[test]
fn a_moving_gameplay_leaderboard_does_not_allocate() {
    let Some(mut rig) = Rig::new(HudSkin::Argon) else { return };
    let scores: Vec<_> = (1..=80).rev().map(|s| (100_000 + s * 1000, 0.9, 25)).collect();
    let (setup, textures) = (HudSetup::default(), HudTextures::load(&crate::common::manifest_dir().join("../../.assets/lazer")));
    rig.hud.gameplay_leaderboard.set_local_scores(&mut rig.tree, &setup, &textures, scores.into());
    let state = |frame: i64| HudState { total_score: 100_500 + frame / 250 * 3000, combo: 42, accuracy: 0.97, performance_points: Some(100.0), ..HudState::default() };
    for frame in 0..4000 {
        rig.frame_with(state(frame));
    }
    let y = |rig: &Rig| rig.tree.node(rig.hud.gameplay_leaderboard.flow).position.y;
    let mut moves = 0;
    let ((), calls) = count(|| {
        for frame in 4000..5000 {
            let before = y(&rig);
            rig.frame_with(state(frame));
            moves += usize::from(before != y(&rig));
        }
    });
    assert!(moves > 200, "the board moved in {moves} frames only");
    assert_eq!(calls, 0, "a moving leaderboard touched the heap {calls} times over 1000 frames");
}

/// The alpha of the first child (`KeyCounterDisplay.Content`) of the first node named `name`.
fn key_content_alpha(tree: &Tree, name: &str) -> Option<f32> {
    let mut stack = vec![tree.root()];
    while let Some(n) = stack.pop() {
        if tree.node(n).type_name == Some(name) {
            return tree.node(n).children.first().map(|c| tree.node(*c).alpha);
        }
        stack.extend(tree.node(n).children.iter().copied());
    }
    None
}

/// lazer: `OsuSetting.KeyOverlay` -> `KeyCounterDisplay.ConfigVisibility`: with it on the key counters show in a normal play, not only with a
/// replay loaded; with it off (lazer's default) a normal play hides them.
#[test]
fn the_key_overlay_setting_shows_the_key_counters_in_a_normal_play() {
    let shown = |key_overlay: bool, replay_loaded: bool| {
        let mut rig = Rig::with_setup(HudSkin::Argon, HudSetup { key_overlay, replay_loaded, ..HudSetup::default() })?;
        for _ in 0..100 {
            rig.frame();
        }
        Some(key_content_alpha(&rig.tree, "ArgonKeyCounterDisplay").expect("the key counter display is in the HUD"))
    };
    let (Some(off), Some(on), Some(replay)) = (shown(false, false), shown(true, false), shown(false, true)) else { return };
    assert_eq!(off, 0.0, "lazer's default hides the counters");
    assert_eq!(on, 1.0, "the key overlay shows them in a normal play");
    assert_eq!(replay, 1.0, "a replay shows them whatever the setting");
}
