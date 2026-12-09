//! A headless run of the player loader on a stepped clock, in the oracle's dump shape, for the checks of `docs/LAZER-PORT.md`.
//!
//! The hierarchy above the screen is the one of the oracle's `player-loader` target: the screen stack under the game's scaling
//! container. The dump starts at the loader. The oracle's player is a `TestReplayPlayer` that loads in the background; here the slice
//! plays the app: it answers `PreparePlayer` with a load that takes `PLAYER_LOAD_MS` and calls `player_loaded`.
//!
//! lazer: osu.Game/Screens/Play/PlayerLoader.cs (the screen); tools/lazer-oracle/UiTreeCommand.cs (the target)

use super::events::{LoaderBeatmap, LoaderConfig, LoaderSettings, PlayerLoaderEvent};
use super::screen::{LoaderInput, PlayerLoaderScreen};
use crate::main_menu::beat::BeatSource;
use crate::main_menu::events::load_fonts;
use crate::report::Pending;
use osu_ui::*;
use serde_json::{json, Value};
use std::path::{Path, PathBuf};

pub use crate::slice::STEP_MS;

/// When the difficulty cache answers (the oracle's answer comes from a background task between the metadata display's load, about
/// 504 ms, and 700 ms: LEAD, only the display of the rating depends on it). 540 ms is fitted: `versionFlow`'s 300 ms auto size follows the
/// rating display as it grows, and the t=1000 snapshot of the oracle matches (every node within 0.5 px) with this value; 600 is 1.06 px off.
pub const STARS_ARRIVE_MS: f64 = 540.0;

/// osu.Game's `ScalingContainer` target size.
const TARGET_DRAW_SIZE: Vec2 = v2(1366.0, 768.0);

/// The oracle runs frames before its clock starts (the loader is pushed, loads and settles): they run at time 0.
pub const PREROLL_FRAMES: usize = 3;

pub struct SliceConfig {
    pub width: u32,
    pub height: u32,
    pub snapshot_times: Vec<f64>,
    /// `.assets/lazer`
    pub assets: PathBuf,
    /// the beatmap (`.osu`): its metadata is shown
    pub map: PathBuf,
    /// how long the app's load of the play takes (ms of the stepped clock); the oracle's loads while the clock is frozen
    pub player_load_ms: f64,
    pub config: LoaderConfig,
}

pub struct Snapshot {
    pub time: f64,
    pub lines: Vec<String>,
}

pub struct PlayerLoaderSlice {
    pub tree: Tree,
    pub input: InputManager,
    pub screen: PlayerLoaderScreen,
    pub snapshots: Vec<Snapshot>,
    snapshot_times: Vec<f64>,
    width: u32,
    height: u32,
    time: f64,
    started: bool,
    beat: BeatSource,
    player_load_ms: f64,
    load_started: Option<f64>,
    stars_pending: Option<f64>,
    /// every event the screen gave the app, with its time
    pub events: Vec<(f64, PlayerLoaderEvent)>,
    pub host: LoaderInput,
    /// the input of the next frame (a test's script feeds it before each `step`)
    pub pending_inputs: Vec<Input>,
}

fn container(tree: &mut Tree, parent: NodeId, type_name: &'static str) -> NodeId {
    let n = tree.add(parent, Kind::Container);
    tree.set_type_name(n, type_name);
    tree.set_relative_size_axes(n, Axes::BOTH);
    tree.set_width(n, 1.0);
    tree.set_height(n, 1.0);
    n
}

/// The metadata the screen shows, from the `[Metadata]` section of a `.osu` file (the user's "prefer unicode" is off: the romanised
/// title and artist). `stars` is zero: the oracle's difficulty cache gives none.
pub fn read_beatmap(path: &Path) -> LoaderBeatmap {
    let text = std::fs::read_to_string(path).expect("map file");
    let get = |key: &str| -> String {
        text.lines().find_map(|l| l.strip_prefix(key).and_then(|r| r.strip_prefix(':'))).map(|s| s.trim().to_string()).unwrap_or_default()
    };
    LoaderBeatmap {
        title: get("Title"),
        artist: get("Artist"),
        difficulty_name: get("Version"),
        source: get("Source"),
        mapper: get("Creator"),
        stars: 0.0,
        epilepsy_warning: text.lines().any(|l| l.trim() == "EpilepsyWarning: 1"),
        status: Default::default(),
        mods: vec![crate::hud::mods::HudMod::from("AT")],
    }
}

impl PlayerLoaderSlice {
    pub fn new(cfg: SliceConfig) -> PlayerLoaderSlice {
        let screen_size = v2(cfg.width as f32, cfg.height as f32);
        let mut tree = Tree::new();
        tree.set_fonts(load_fonts(&cfg.assets));
        let mut input = InputManager::new();
        let root = tree.root();
        tree.set_size(root, screen_size);

        // the game's scaling container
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
        let stack = container(&mut tree, content, "OsuScreenStack");

        let beatmap = read_beatmap(&cfg.map);
        let mut screen = PlayerLoaderScreen::build(&mut tree, &mut input, stack, &cfg.assets, &beatmap, &LoaderSettings::default(), cfg.config, None, cfg.width as f32);
        screen.enter(&mut tree, 0.0);

        PlayerLoaderSlice {
            tree,
            input,
            screen,
            snapshots: Vec::new(),
            snapshot_times: cfg.snapshot_times,
            width: cfg.width,
            height: cfg.height,
            time: 0.0,
            started: false,
            beat: BeatSource::default(),
            player_load_ms: cfg.player_load_ms,
            load_started: None,
            stars_pending: Some(beatmap.stars),
            events: Vec::new(),
            host: LoaderInput::default(),
            pending_inputs: Vec::new(),
        }
    }

    pub fn time(&self) -> f64 {
        self.time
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

    /// One frame of the stepped clock at `t`.
    pub fn step(&mut self, t: f64) {
        self.time = t;
        if !self.started {
            self.started = true;
            for _ in 0..PREROLL_FRAMES {
                self.frame(0.0);
            }
        }
        self.frame(t);
        if self.snapshot_times.contains(&t) {
            // the dump reads every node's `Size`: the auto sizes of the nodes the update did not reach are computed by that
            self.tree.read_all();
            let lines = self.dump();
            self.snapshots.push(Snapshot { time: t, lines });
        }
    }

    fn frame(&mut self, t: f64) {
        self.tree.set_clock_time(ClockId(0), t);
        let inputs = std::mem::take(&mut self.pending_inputs);
        self.input.update(&mut self.tree, t, &inputs);
        let mut pending = Pending::default();
        self.screen.update(&mut self.tree, &self.input, &self.host, &self.beat, &mut pending, t);
        if let Some(stars) = self.stars_pending
            && t >= STARS_ARRIVE_MS
        {
            self.stars_pending = None;
            self.screen.set_star_rating(&mut self.tree, stars);
        }
        for e in self.screen.take_events() {
            if let PlayerLoaderEvent::PreparePlayer { .. } = e {
                self.load_started = Some(t);
            }
            self.events.push((t, e));
        }
        if let Some(s) = self.load_started
            && t - s >= self.player_load_ms
        {
            self.load_started = None;
            self.screen.player_loaded(&mut self.tree);
        }
        self.tree.update();
        if self.screen.update_after_children(&mut self.tree, t) {
            self.tree.update();
        }
    }

    /// The path of `node` from the tree's root (`UiTrace.PathOf`).
    fn path_of(&self, node: NodeId) -> Vec<usize> {
        let mut parts = Vec::new();
        let mut cur = node;
        while let Some(parent) = self.tree.node(cur).parent {
            parts.push(self.tree.node(parent).children.iter().position(|c| *c == cur).expect("child of its parent"));
            cur = parent;
        }
        parts.reverse();
        parts
    }

    /// The dumped tree as the oracle's dump lines: the screen and what is under it, with the paths counted from the screen. The tree's
    /// own cached geometry is what is dumped (`dump_cached`: a node the update never reached keeps what it was last given, as the
    /// framework's does), so the dump is taken of the whole tree and cut.
    pub fn dump(&self) -> Vec<String> {
        let mut all = Vec::new();
        osu_ui::dump::dump_cached(&self.tree, self.tree.root(), &mut all);
        let to_screen = self.path_of(self.screen.node());
        let prefix: String = std::iter::once("0".to_string()).chain(to_screen.iter().map(|i| i.to_string())).collect::<Vec<_>>().join(".");
        let depth = to_screen.len() as u64;
        let mut lines = Vec::new();
        for l in all {
            let mut v: Value = serde_json::from_str(&l).expect("dump line");
            let path = v["path"].as_str().expect("path").to_string();
            let Some(rest) = path.strip_prefix(&prefix) else { continue };
            if !(rest.is_empty() || rest.starts_with('.')) {
                continue;
            }
            v["path"] = json!(format!("0{rest}"));
            v["depth"] = json!(v["depth"].as_u64().expect("depth") - depth);
            lines.push(serde_json::to_string(&v).expect("line"));
        }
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
            "target": "player-loader",
            "size": [self.width, self.height],
            "step_ms": STEP_MS,
            "skin": "argon",
            "root": "PlayerLoader on osu-ui (osu-lazer player loader slice)",
            "renderer": "osu-render/wgpu",
            "snapshots": snapshots,
        })
    }

    pub fn write_document(&self, out: &Path) -> std::io::Result<()> {
        let stem = out.file_stem().and_then(|s| s.to_str()).unwrap_or("player-loader");
        std::fs::write(out, serde_json::to_string(&self.document(stem)).expect("serialise"))
    }
}
