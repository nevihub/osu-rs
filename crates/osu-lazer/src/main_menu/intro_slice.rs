//! A headless run of lazer's intro sequence on a stepped clock, in the oracle's dump shape (`ui-tree intro`).
//!
//! The oracle hosts `TrianglesIntroSequence` directly in the game (`UiTreeCommand`, target `intro`): inside the `ScalingContainer`, on a
//! clock that reads the milliseconds since the dump started, with the framework's `RNG` re-seeded at time 0; the sequence is the dump root.
//! The ruleset flow has one icon (the oracle knows the osu! ruleset only).
//!
//! lazer: osu.Game/Screens/Menu/IntroTriangles.cs; tools/lazer-oracle/UiTreeCommand.cs (the `intro` target)

use super::events::{load_fonts, Assets};
use super::intro::IntroEvent;
use super::intro_any::{Intro, IntroKind};
use super::beat::BeatSource;
use super::logo::OsuLogo;
use crate::report::Pending;
use crate::rng;
use osu_ui::*;
use serde_json::{json, Value};
use std::path::{Path, PathBuf};

pub use crate::slice::STEP_MS;

/// osu.Game's `ScalingContainer` target size.
const TARGET_DRAW_SIZE: Vec2 = v2(1366.0, 768.0);

pub struct IntroSliceConfig {
    pub width: u32,
    pub height: u32,
    pub snapshot_times: Vec<f64>,
    /// `.assets/lazer`
    pub assets: PathBuf,
    /// the `OsuIcon` names of the ruleset flow (`["RulesetOsu"]` as the oracle has it)
    pub ruleset_icons: Vec<String>,
    /// Which intro: the oracle targets `intro-circles`, `intro-welcome` and `intro` (triangles)
    pub kind: IntroKind,
}

pub struct IntroSnapshot {
    pub time: f64,
    pub lines: Vec<String>,
    /// The welcome visualiser's bar amplitudes (empty for the other intros)
    pub visualiser: Vec<f32>,
}

pub struct IntroSlice {
    pub tree: Tree,
    pub intro: Intro,
    /// `IntroCircles`: the logo that plays its intro (the dump root)
    logo: Option<OsuLogo>,
    pub snapshots: Vec<IntroSnapshot>,
    pub events: Vec<(f64, IntroEvent)>,
    snapshot_times: Vec<f64>,
    /// The oracle's `intro-welcome-vis` source: a fixed spectrum on the welcome visualiser, as the piano's channel feeds it
    fixed_bins: Option<Vec<f32>>,
    width: u32,
    height: u32,
    loaded: Vec<bool>,
}

fn container(tree: &mut Tree, parent: NodeId, type_name: &'static str) -> NodeId {
    let n = tree.add(parent, Kind::Container);
    tree.set_type_name(n, type_name);
    tree.set_relative_size_axes(n, Axes::BOTH);
    tree.set_width(n, 1.0);
    tree.set_height(n, 1.0);
    n
}

impl IntroSlice {
    pub fn new(cfg: IntroSliceConfig) -> IntroSlice {
        let screen_size = v2(cfg.width as f32, cfg.height as f32);
        let mut tree = Tree::new();
        tree.set_fonts(load_fonts(&cfg.assets));
        let root = tree.root();
        tree.set_size(root, screen_size);
        let sizeable = container(&mut tree, root, "SizeableAlwaysInputContainer");
        let scaling = container(&mut tree, sizeable, "ScalingDrawSizePreservingFillContainer");
        crate::ui_scale::apply(&mut tree, scaling);
        let content = container(&mut tree, scaling, "Container");
        let ratio = v2(screen_size.x / TARGET_DRAW_SIZE.x, screen_size.y / TARGET_DRAW_SIZE.y);
        let scale = ratio.x.max(ratio.y);
        tree.set_scale(content, v2(scale, scale));
        let inv = if scale == 0.0 { 0.0 } else { 1.0 / scale };
        tree.set_width(content, inv);
        tree.set_height(content, inv);
        let mut assets = Assets::load(&cfg.assets);
        let icons: Vec<&str> = cfg.ruleset_icons.iter().map(String::as_str).collect();
        let mut input = InputManager::new();
        let (intro, logo) = if cfg.kind == IntroKind::Circles {
            // the oracle hosts the logo as the main menu target does: in the game's logo container, under the host that gives it its dependencies
            let global = container(&mut tree, content, "GlobalActionContainer");
            let game = container(&mut tree, global, "Container");
            let scene = container(&mut tree, game, "DependencyProvidingContainer");
            let logo_container = container(&mut tree, scene, "Container");
            let out = super::events::Outbox::default();
            let logo = OsuLogo::new(&mut tree, &mut input, logo_container, &mut assets, &out);
            (Intro::build(cfg.kind, &mut tree, content, Some(&logo), &mut assets, &icons), Some(logo))
        } else {
            // the sequences are the dump root, added to the game
            (Intro::build(cfg.kind, &mut tree, content, None, &mut assets, &icons), None)
        };
        // `onStart`: `SeedFrameworkRng` at t=0, then the transforms of `LoadComplete`
        rng::reseed(rng::ORACLE_SEED);
        intro.start(&mut tree);
        IntroSlice { tree, intro, logo, snapshots: Vec::new(), events: Vec::new(), snapshot_times: cfg.snapshot_times, fixed_bins: None, width: cfg.width, height: cfg.height, loaded: Vec::new() }
    }

    /// The oracle's `intro-welcome-vis` target: the welcome visualiser's piano source is a fixed spectrum, bin `i` is
    /// `0.1 + 0.8 * ((i * 37) % 256) / 255` (`FixedAmplitudes` in `tools/lazer-oracle/UiTreeCommand.cs`, float maths).
    pub fn with_fixed_spectrum(mut self) -> IntroSlice {
        self.fixed_bins = Some((0..256).map(|i| 0.1_f32 + 0.8_f32 * (((i * 37) % 256) as f32 / 255.0_f32)).collect());
        self
    }

    /// Runs frames `0, step, 2 * step ... end` (inclusive).
    pub fn run(&mut self, end: f64) {
        let mut i = 0i64;
        loop {
            let t = i as f64 * STEP_MS;
            if t > end {
                break;
            }
            self.step(t);
            i += 1;
        }
    }

    /// One more frame at the same time `t`, no snapshot: what the oracle's picture shows. The oracle dumps the tree at the end of a frame and the
    /// picture is drawn by the next one, which runs at the same clock time, so a `CircularContainer` radius (one layout behind its size inside a
    /// frame) has caught up in the picture and not in the dump. PROVEN: with this frame, circles pixels match the oracle during the 2700 to 3000 ms
    /// growth; without it their outline is a rounded square.
    pub fn settle(&mut self, t: f64) {
        self.step_inner(t);
    }

    /// One frame of the stepped clock at `t` (also the sequence's clock).
    pub fn step(&mut self, t: f64) {
        self.step_inner(t);
        if self.snapshot_times.contains(&t) {
            self.tree.read_all();
            let lines = self.dump();
            let visualiser = match &self.intro {
                Intro::Welcome(w) if self.fixed_bins.is_some() => w.bars(),
                _ => Vec::new(),
            };
            self.snapshots.push(IntroSnapshot { time: t, lines, visualiser });
        }
    }

    fn step_inner(&mut self, t: f64) {
        self.tree.set_clock_time(ClockId(0), t);
        self.intro.set_time(&mut self.tree, t);
        if let Some(bins) = &self.fixed_bins {
            self.intro.set_sample_bins(bins);
        }
        self.intro.before_update(&mut self.tree, &BeatSource::default(), &mut Pending::default(), t);
        self.tree.update();
        self.intro.update_visualiser(&self.tree, &BeatSource::default(), t);
        let mut events = Vec::new();
        if self.intro.after_update(&mut self.tree, &mut events) {
            self.tree.update();
        }
        self.events.extend(events.into_iter().map(|e| (t, e)));
        self.update_loading();
    }

    /// Marks the nodes whose parents were all present this frame as loaded (`Drawable.UpdateSubTree` reaches them and runs `LoadComplete`).
    fn update_loading(&mut self) {
        let mut stack = vec![self.root()];
        while let Some(n) = stack.pop() {
            let i = n.0 as usize;
            if self.loaded.len() <= i {
                self.loaded.resize(i + 1, false);
            }
            self.loaded[i] = true;
            let node = self.tree.node(n);
            if node.is_present() {
                stack.extend(node.children.iter().copied());
            }
        }
    }

    /// The dump root: the sequence, or the logo for `IntroCircles`.
    fn root(&self) -> NodeId {
        match (&self.logo, self.intro.node()) {
            (Some(l), _) => l.node(),
            (None, Some(n)) => n,
            (None, None) => unreachable!("an intro has a sequence or a logo"),
        }
    }

    pub fn dump(&self) -> Vec<String> {
        let state = |id: NodeId| (if self.loaded.get(id.0 as usize).copied().unwrap_or(false) { "Loaded" } else { "Ready" }, self.tree.node(id).is_alive);
        let mut lines = Vec::new();
        osu_ui::dump::dump_node(&self.tree, self.root(), &state, &mut lines);
        lines
    }

    pub fn document(&self) -> Value {
        let snapshots: Vec<Value> = self
            .snapshots
            .iter()
            .map(|s| {
                let nodes: Vec<Value> = s.lines.iter().map(|l| serde_json::from_str(l).expect("dump line")).collect();
                let mut v = json!({ "time": s.time, "host_time": s.time, "node_count": nodes.len(), "nodes": nodes });
                if !s.visualiser.is_empty() {
                    v["visualiser"] = json!(s.visualiser);
                }
                v
            })
            .collect();
        json!({
            "schema": 1,
            "lazer_version": "2026.1203.0",
            "target": match self.intro.kind() {
                IntroKind::Circles => "intro-circles",
                IntroKind::Welcome if self.fixed_bins.is_some() => "intro-welcome-vis",
                IntroKind::Welcome => "intro-welcome",
                IntroKind::Triangles => "intro",
            },
            "size": [self.width, self.height],
            "step_ms": STEP_MS,
            "skin": "argon",
            "root": "an intro on osu-ui (osu-lazer intro slice)",
            "renderer": "osu-render/wgpu",
            "snapshots": snapshots,
        })
    }

    pub fn write_document(&self, out: &Path) -> std::io::Result<()> {
        std::fs::write(out, serde_json::to_string(&self.document()).expect("serialise"))
    }
}
