//! A headless run of the song select carousel on a stepped clock, in the oracle's dump shape, for the checks of `docs/LAZER-PORT.md`.
//!
//! The hierarchy around the carousel is the one of lazer's `SoloSongSelect` (the paths above the carousel are not compared: the check prunes
//! the oracle's dump to the `BeatmapCarousel` subtree and this slice dumps the same subtree).
//!
//! lazer: osu.Game/Screens/Select/SongSelect.cs SongSelect.load (layout around the carousel)

use super::carousel::Carousel;
use super::criteria::FilterCriteria;
use super::data::SetInfo;
use super::panel::PanelEvents;
use super::theme::OverlayColourProvider;
use super::ui::{Circulars, Glyphs};
use super::view::CarouselView;
use crate::hover::LastHoverPlayback;
use crate::rng;
use osu_render::FontStore;
use osu_ui::*;
use serde_json::{json, Value};
use std::path::{Path, PathBuf};

pub use crate::slice::STEP_MS;

/// osu.Game's `ScalingContainer` target size.
const TARGET_DRAW_SIZE: Vec2 = v2(1366.0, 768.0);

/// lazer: SongSelect.HEIGHT_FROM_SCREEN_TOP is 141 minus the carousel's own 5 of top bleed, as the oracle's dump shows (padding 136)
const CAROUSEL_PADDING_TOP: f32 = 136.0;
const CAROUSEL_PADDING_BOTTOM: f32 = 5.0;
/// When the oracle's last beat flash starts (host ms) and its beat length (`linear.osu`'s first timing point): from the PulsatingBox's alpha in the dump.
const BEAT_AT: f64 = 803.0;
const BEAT_LENGTH: f64 = 394.736842105263;
/// Frames the slice runs before time 0 (calibrated on the oracle: its panels are laid out for a few frames before the first snapshot).
const PRE_ROLL_FRAMES: i64 = 0;
/// lazer: ScreenFooter.HEIGHT
const FOOTER_HEIGHT: f32 = 50.0;

pub struct SliceConfig {
    pub width: u32,
    pub height: u32,
    pub snapshot_times: Vec<f64>,
    /// `.assets/lazer`
    pub assets: PathBuf,
    pub sets: Vec<SetInfo>,
    /// the selected difficulty at load (`(set index in `sets`, difficulty index)`)
    pub select: Option<(usize, usize)>,
}

pub struct Snapshot {
    pub time: f64,
    pub lines: Vec<String>,
}

pub struct SongSelectSlice {
    pub tree: Tree,
    pub input: InputManager,
    pub model: Carousel,
    pub view: CarouselView,
    circulars: Circulars,
    pub snapshots: Vec<Snapshot>,
    snapshot_times: Vec<f64>,
    width: u32,
    height: u32,
    time: f64,
    last_time: Option<f64>,
    /// per node: its `LoadComplete` has run (every ancestor was present in some frame)
    loaded: Vec<bool>,
    beat_done: bool,
}

fn container(tree: &mut Tree, parent: NodeId, type_name: &'static str) -> NodeId {
    let n = tree.add(parent, Kind::Container);
    tree.set_type_name(n, type_name);
    tree.set_relative_size_axes(n, Axes::BOTH);
    tree.set_width(n, 1.0);
    tree.set_height(n, 1.0);
    n
}

impl SongSelectSlice {
    pub fn new(cfg: SliceConfig) -> SongSelectSlice {
        let screen = v2(cfg.width as f32, cfg.height as f32);
        rng::reseed(rng::ORACLE_SEED);
        let mut fonts = FontStore::new(100.0);
        for w in ["Regular", "Light", "SemiBold", "Bold"] {
            fonts.add_font_files(&cfg.assets, &format!("Fonts.Torus.Torus-{w}")).expect("lazer fonts in .assets/lazer");
            fonts.add_font_files(&cfg.assets, &format!("Fonts.Torus_Alternate.Torus-Alternate-{w}")).expect("lazer fonts in .assets/lazer");
        }
        let mut tree = Tree::new();
        tree.set_fonts(fonts);
        let mut input = InputManager::new();
        let root = tree.root();
        tree.set_size(root, screen);

        // the game's scaling container
        let sizeable = container(&mut tree, root, "SizeableAlwaysInputContainer");
        let scaling = container(&mut tree, sizeable, "ScalingDrawSizePreservingFillContainer");
        let content = container(&mut tree, scaling, "Container");
        let ratio = v2(screen.x / TARGET_DRAW_SIZE.x, screen.y / TARGET_DRAW_SIZE.y);
        let scale = ratio.x.max(ratio.y);
        tree.set_scale(content, v2(scale, scale));
        let inv = if scale == 0.0 { 0.0 } else { 1.0 / scale };
        tree.set_width(content, inv);
        tree.set_height(content, inv);

        // SongSelect: mainContent (bottom padding for the footer) > context menu > ... > the grid's right column > padded container > carousel
        let ss = container(&mut tree, content, "SoloSongSelect");
        tree.set_anchor(ss, Anchor::CENTRE);
        tree.set_origin(ss, Anchor::CENTRE);
        let main = container(&mut tree, ss, "Container");
        tree.set_anchor(main, Anchor::CENTRE);
        tree.set_origin(main, Anchor::CENTRE);
        tree.set_padding(main, MarginPadding { bottom: FOOTER_HEIGHT, ..MarginPadding::default() });
        let ocm = container(&mut tree, main, "OsuContextMenuContainer");
        let c1 = container(&mut tree, ocm, "Container");
        let popover = container(&mut tree, c1, "PopoverContainer");
        let c2 = container(&mut tree, popover, "Container");
        let grid = container(&mut tree, c2, "GridContainer");
        let cell = tree.add(grid, Kind::Container);
        tree.set_type_name(cell, "CellContainer");
        // the grid's right column: Relative 0.5 of the (scaled) width
        tree.set_relative_size_axes(cell, Axes::BOTH);
        tree.set_width(cell, 0.5);
        tree.set_height(cell, 1.0);
        tree.set_anchor(cell, Anchor::TOP_RIGHT);
        tree.set_origin(cell, Anchor::TOP_RIGHT);
        let c3 = container(&mut tree, cell, "Container");
        let padded = container(&mut tree, c3, "Container");
        tree.set_padding(padded, MarginPadding { top: CAROUSEL_PADDING_TOP, bottom: CAROUSEL_PADDING_BOTTOM, ..MarginPadding::default() });

        let glyphs = Glyphs::load(&cfg.assets);
        let circulars = Circulars::default();
        let hover_playback: LastHoverPlayback = Default::default();
        let provider = OverlayColourProvider::BLUE;
        let view = CarouselView::new(&mut tree, &mut input, padded, &glyphs, &circulars, &hover_playback, provider);

        let mut model = Carousel::new(cfg.sets);
        model.bleed_top = CAROUSEL_PADDING_TOP;
        model.bleed_bottom = FOOTER_HEIGHT + CAROUSEL_PADDING_BOTTOM;
        model.filter(FilterCriteria::new());
        if let Some((s, d)) = cfg.select {
            model.set_current_beatmap(Some((s as u32, d as u16)));
        }
        let _ = PanelEvents::default;
        SongSelectSlice {
            tree,
            input,
            model,
            view,
            circulars,
            snapshots: Vec::new(),
            snapshot_times: cfg.snapshot_times,
            width: cfg.width,
            height: cfg.height,
            time: 0.0,
            last_time: None,
            loaded: Vec::new(),
            beat_done: false,
        }
    }

    pub fn time(&self) -> f64 {
        self.time
    }

    /// Runs frames `0, step, 2 * step ... end` (inclusive).
    pub fn run(&mut self, end: f64) {
        // the oracle builds the screen while its clock is still frozen: a few frames run before time 0
        let mut i = -PRE_ROLL_FRAMES;
        loop {
            let t = i as f64 * STEP_MS;
            if t > end {
                break;
            }
            self.step(t);
            i += 1;
        }
    }

    /// One frame of the stepped clock at `t`.
    pub fn step(&mut self, t: f64) {
        self.time = t;
        let dt = self.last_time.map(|l| t - l).unwrap_or(0.0);
        self.last_time = Some(t);
        self.tree.set_clock_time(ClockId(0), t);
        self.input.update(&mut self.tree, t, &[]);
        self.view.update(&mut self.tree, &mut self.input, &mut self.model, dt, t);
        self.circulars.update(&mut self.tree);
        // the scripted environment: the music's beat (the oracle's clock and track state decide when it fires)
        // shortcut: one beat at a time read from the oracle's PulsatingBox alpha (0.545 at 1000 ms, 0.4 at 2000 ms); the app feeds the real beat sync
        if !self.beat_done && t >= BEAT_AT {
            self.beat_done = true;
            self.view.on_new_beat(&mut self.tree, 0, BEAT_LENGTH, 4);
        }
        for m in self.view.take_clicks() {
            if let Some(i) = self.model.item_of(m) {
                self.model.activate(i);
                self.view.activated(&mut self.tree, m);
            }
        }
        self.tree.update();
        self.update_loading();
        if self.snapshot_times.contains(&t) {
            let lines = self.dump();
            self.snapshots.push(Snapshot { time: t, lines });
        }
    }


    /// Marks the nodes whose parents were all present this frame as loaded (`Drawable.UpdateSubTree` reaches them and runs `LoadComplete`).
    fn update_loading(&mut self) {
        let mut stack = vec![self.view.root];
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

    /// The carousel's tree as the oracle's dump lines.
    ///
    /// A node whose parent was never present stays `Ready` (`Drawable.UpdateSubTree` never reaches it).
    pub fn dump(&self) -> Vec<String> {
        let state = |id: NodeId| (if self.loaded.get(id.0 as usize).copied().unwrap_or(false) { "Loaded" } else { "Ready" }, self.tree.node(id).is_alive);
        let mut lines = Vec::new();
        osu_ui::dump::dump_node(&self.tree, self.view.root, &state, &mut lines);
        lines
    }

    pub fn document(&self, png_stem: &str) -> Value {
        let snapshots: Vec<Value> = self
            .snapshots
            .iter()
            .map(|s| {
                let nodes: Vec<Value> = s.lines.iter().map(|l| serde_json::from_str(l).expect("dump line")).collect();
                json!({ "time": s.time, "host_time": s.time, "png": format!("{png_stem}.t{}.png", s.time), "node_count": nodes.len(), "nodes": nodes })
            })
            .collect();
        json!({
            "schema": 1,
            "lazer_version": "2026.1203.0",
            "target": "song-select",
            "size": [self.width, self.height],
            "step_ms": STEP_MS,
            "skin": "argon",
            "root": "BeatmapCarousel on osu-ui (osu-lazer song select slice)",
            "renderer": "osu-render/wgpu",
            "trace_version": 1,
            "snapshots": snapshots,
            "script": [],
            "trace": [],
        })
    }

    pub fn write_document(&self, out: &Path) -> std::io::Result<()> {
        let stem = out.file_stem().and_then(|s| s.to_str()).unwrap_or("song-select");
        std::fs::write(out, serde_json::to_string(&self.document(stem)).expect("serialise"))
    }
}
