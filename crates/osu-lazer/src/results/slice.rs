//! A headless run of the results screen on a stepped clock, in the oracle's dump shape, for the checks of `docs/LAZER-PORT.md`.
//!
//! The hierarchy above the screen is the one of the oracle's game: a scaling container (`ScalingContainer`, target 1366 x 768) holding
//! the screen. The compare prunes the oracle's dump to what this port has (`check/results_subset.py`).
//!
//! lazer: osu.Game/Screens/Ranking/SoloResultsScreen.cs; tools/lazer-oracle/UiTreeCommand.cs (the `results` target)
//!
//! shortcut: no event trace in the oracle's format (the oracle's `results` capture has no script); the events the screen gave the app
//! are in [`ResultsSlice::events`] and the samples in [`ResultsSlice::samples`]. Upgrade when a scripted oracle capture exists.

use super::data::{stats, BeatmapDisplay, LocalDateTime, ResultsScore, ScoreRank};
use super::events::{Outbox, ResultsEvent};
use super::screen::{ResultsScreen, ScreenConfig};
use super::textures::ResultsTextures;
use super::{Config, Env};
use crate::actions::global_action_bindings;
use crate::report::Pending;
use crate::rng;
use super::accuracy::Fixups;
use osu_judge::HitResult;
use osu_ui::*;
use serde_json::{json, Value};
use std::path::{Path, PathBuf};
use std::rc::Rc;

pub use crate::slice::STEP_MS;

/// osu.Game's `ScalingContainer` target size.
const TARGET_DRAW_SIZE: Vec2 = v2(1366.0, 768.0);

/// The oracle's made-up `ScoreInfo` of the `results` target (`UiTreeCommand.cs`), on a beatmap whose metadata the oracle leaves blank.
pub fn oracle_score() -> ResultsScore {
    ResultsScore {
        id: 1,
        username: "oracle".into(),
        total_score: 1_234_567,
        accuracy: 0.9654,
        max_combo: 321,
        rank: ScoreRank::A,
        mods: Vec::new(),
        statistics: stats(&[(HitResult::Great, 300), (HitResult::Ok, 12), (HitResult::Meh, 3), (HitResult::Miss, 2), (HitResult::LargeTickHit, 50), (HitResult::SliderTailHit, 20)]),
        maximum_statistics: stats(&[(HitResult::Great, 317), (HitResult::LargeTickHit, 50), (HitResult::SliderTailHit, 20)]),
        beatmap: BeatmapDisplay { difficulty_name: "GoldenMine's Hard".into(), stars: -1.0, online_id: 0, set_online_id: 1, ..BeatmapDisplay::default() },
        // FIXED_DATE: 4 December 2026 06:00
        date: Some(LocalDateTime { year: 2026, month: 12, day: 4, hour: 6, minute: 0 }),
        // the oracle's made-up play has no `PP`: the performance calculator's result arrives later and reads 0
        pp: None,
        pp_calculated: Some(0.0),
        // the oracle's made-up play: `performanceCalculator.CalculateAsync` returns an empty `PerformanceAttributes` (a total of 0 and no rows)
        breakdown: Some(super::data::PerformanceBreakdown::default()),
        breakdown_pending: false,
        circle_size: 5.0,
        position: None,
        hit_events: Vec::new(),
        is_bot: false,
    }
}

/// The hit events of the oracle's `ui-tree results --hit-events` (`UiTreeCommand.syntheticHitEvents`): one event for every circle and
/// slider head and repeat of the map `osu` (in time order), event k with the offset `(k*37)%61 - 30`, a result by that offset, and the
/// hit `((k*13)%41 - 20, (k*29)%37 - 18)` away from the object's stacked end position.
pub fn synthetic_hit_events(osu: &[u8]) -> Vec<super::data::HitEvent> {
    use osu_core::{HitObjectKind, NestedKind as CoreNested};
    use osu_judge::NestedKind;
    use osu_judge::Judgement;
    let map = osu_core::load_playable(osu, &osu_core::Mods::none()).expect("the map loads");
    let mut js: Vec<(f64, Judgement)> = Vec::new();
    let mut push = |index: usize, nested: Option<NestedKind>, nested_index: Option<usize>, time: f64| {
        js.push((
            time,
            Judgement {
                index,
                nested,
                nested_index,
                time,
                end_time: time,
                time_offset: 0.0,
                result: HitResult::Great,
                max_result: HitResult::Great,
                total_score: 0,
                combo: 0,
                health_before: 1.0,
                health_change: 0.0,
                health: 1.0,
                gameplay_rate: 1.0,
                position: None,
                score: Default::default(),
            },
        ));
    };
    for (i, o) in map.objects.iter().enumerate() {
        match &o.kind {
            HitObjectKind::Circle => push(i, None, None, o.start_time),
            HitObjectKind::Slider(sl) => {
                for (ni, n) in sl.nested.iter().enumerate() {
                    if matches!(n.kind, CoreNested::Head | CoreNested::Repeat) {
                        push(i, Some(if n.kind == CoreNested::Head { NestedKind::Head } else { NestedKind::Repeat }), Some(ni), n.start_time);
                    }
                }
            }
            HitObjectKind::Spinner(_) => {}
        }
    }
    // the list is in time order (a stable sort, as `OrderBy`); the offsets follow the order of the list
    js.sort_by(|a, b| a.0.total_cmp(&b.0));
    let mut judgements: Vec<Judgement> = js.into_iter().map(|(_, j)| j).collect();
    for (k, j) in judgements.iter_mut().enumerate() {
        let k = k as i64;
        j.time_offset = ((k * 37) % 61 - 30) as f64;
        j.result = if j.time_offset.abs() < 25.0 {
            HitResult::Great
        } else if j.time_offset.abs() < 50.0 {
            HitResult::Ok
        } else {
            HitResult::Meh
        };
        let end = osu_judge::hit_events(&map, std::slice::from_ref(j))[0].object_end;
        j.position = Some(osu_core::Vec2::new(end.x + ((k * 13) % 41 - 20) as f32, end.y + ((k * 29) % 37 - 18) as f32));
    }
    osu_judge::hit_events(&map, &judgements).iter().map(super::data::HitEvent::from).collect()
}

pub struct SliceConfig {
    pub width: u32,
    pub height: u32,
    pub snapshot_times: Vec<f64>,
    /// `.assets/lazer`
    pub assets: PathBuf,
    /// An input script (`{"events": [{"t":..., "type": "move|click|key|scroll", ...}]}`); `Value::Null` for none.
    pub script: Value,
    pub score: ResultsScore,
    pub screen: ScreenConfig,
    pub config: Config,
}

pub struct Snapshot {
    pub time: f64,
    pub lines: Vec<String>,
}

pub struct ResultsSlice {
    pub tree: Tree,
    pub input: InputManager,
    pub screen: ResultsScreen,
    pub snapshots: Vec<Snapshot>,
    snapshot_times: Vec<f64>,
    width: u32,
    height: u32,
    time: f64,
    last_time: Option<f64>,
    script: Vec<Value>,
    script_done: usize,
    out: Outbox,
    pub textures: ResultsTextures,
    circulars: Fixups,
    hover: crate::hover::LastHoverPlayback,
    config: Config,
    pending: Pending,
    /// every event the screen gave the app, with its time
    pub events: Vec<(f64, ResultsEvent)>,
    /// the names of the samples it asked for, with their times
    pub samples: Vec<(f64, String)>,
    started: bool,
}

/// The fonts the screen draws: Torus (default), Torus Alternate, and Venera (`OsuFont.Numeric`, the rank letters).
pub fn load_results_fonts(assets: &Path) -> osu_render::FontStore {
    try_load_results_fonts(assets).expect("lazer fonts in .assets/lazer")
}

/// `load_results_fonts` for a caller that reports a missing font instead of stopping.
pub fn try_load_results_fonts(assets: &Path) -> Result<osu_render::FontStore, String> {
    // Venera comes with the game's fonts
    crate::main_menu::events::try_load_fonts(assets)
}

fn container(tree: &mut Tree, parent: NodeId, type_name: &'static str) -> NodeId {
    let n = tree.add(parent, Kind::Container);
    tree.set_type_name(n, type_name);
    tree.set_relative_size_axes(n, Axes::BOTH);
    tree.set_width(n, 1.0);
    tree.set_height(n, 1.0);
    n
}

impl ResultsSlice {
    pub fn new(cfg: SliceConfig) -> ResultsSlice {
        let screen_size = v2(cfg.width as f32, cfg.height as f32);
        rng::reseed(rng::ORACLE_SEED);
        let mut tree = Tree::new();
        tree.set_fonts(load_results_fonts(&cfg.assets));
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
        let global = container(&mut tree, content, "GlobalActionContainer");
        tree.set_key_bindings(global, Some(global_action_bindings()));
        tree.set_input(global, InputProps { handle_positional_input: true, handle_non_positional_input: true, ..InputProps::DEFAULT });
        let stack = container(&mut tree, global, "OsuScreenStack");

        let textures = ResultsTextures::load(&cfg.assets);
        let out = Outbox::default();
        let circulars = Fixups::default();
        let hover = crate::hover::LastHoverPlayback::default();
        let mut pending = Pending::default();
        let score = Rc::new(cfg.score);
        let screen = {
            let mut env = Env { input: &mut input, out: &out, rep: &mut pending, circulars: &circulars, textures: &textures, hover: hover.clone(), config: &cfg.config };
            ResultsScreen::new(&mut tree, &mut env, stack, score, cfg.screen, 0.0)
        };
        ResultsSlice {
            tree,
            input,
            screen,
            snapshots: Vec::new(),
            snapshot_times: cfg.snapshot_times,
            width: cfg.width,
            height: cfg.height,
            time: 0.0,
            last_time: None,
            script: cfg.script["events"].as_array().cloned().unwrap_or_default(),
            script_done: 0,
            out,
            textures,
            circulars,
            hover,
            config: cfg.config,
            pending,
            events: Vec::new(),
            samples: Vec::new(),
            started: false,
        }
    }

    pub fn time(&self) -> f64 {
        self.time
    }

    /// `ResultsScreen.addScores` (the other scores of the beatmap's leaderboard, as contracted panels).
    pub fn add_scores(&mut self, scores: Vec<ResultsScore>) {
        let mut env = Env { input: &mut self.input, out: &self.out, rep: &mut self.pending, circulars: &self.circulars, textures: &self.textures, hover: self.hover.clone(), config: &self.config };
        self.screen.add_scores(&mut self.tree, &mut env, scores.into_iter().map(Rc::new).collect(), self.time);
    }

    /// Selects the panel of the score `id` (`ScorePanelList.SelectedScore`, a click on its panel).
    pub fn select_score(&mut self, id: u64) {
        let mut env = Env { input: &mut self.input, out: &self.out, rep: &mut self.pending, circulars: &self.circulars, textures: &self.textures, hover: self.hover.clone(), config: &self.config };
        self.screen.select_score(&mut self.tree, &mut env, id, self.time);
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

    /// The screen's per-frame work: `Update` of the components, the commands of the handlers, then the scroll containers after the children.
    fn frame_update(&mut self, t: f64) {
        {
            let mut env = Env { input: &mut self.input, out: &self.out, rep: &mut self.pending, circulars: &self.circulars, textures: &self.textures, hover: self.hover.clone(), config: &self.config };
            self.screen.update(&mut self.tree, &mut env, t);
        }
        self.circulars.update(&mut self.tree);
    }

    /// One frame of the stepped clock at `t`.
    pub fn step(&mut self, t: f64) {
        self.time = t;
        let dt = self.last_time.map(|l| t - l).unwrap_or(0.0);
        self.last_time = Some(t);
        self.tree.set_clock_time(ClockId(0), t);
        let first_frame = !self.started;
        if first_frame {
            self.started = true;
            // the oracle's frames before time 0 (clock frozen): the screen has loaded and entered before the first dumped frame
            self.tree.update();
            self.frame_update(t);
        }
        // the script's inputs for this frame
        let mut inputs: Vec<Input> = Vec::new();
        // the oracle's first frame (time 0) runs before its script starts: an input of script time 0 happens one step later
        while t > 0.0 && self.script_done < self.script.len() && self.script[self.script_done]["t"].as_f64().unwrap_or(f64::MAX) <= t {
            let e = self.script[self.script_done].clone();
            self.script_done += 1;
            self.script_input(&e, &mut inputs);
        }
        self.input.update(&mut self.tree, t, &inputs);
        self.circulars.pre_update(&mut self.tree, t);
        // `UpdateSubTree`: a node completes loading, then its transforms and its `Update` run in the same frame
        self.tree.update();
        self.frame_update(t);
        self.tree.update();
        self.screen.update_after_children(&mut self.tree, dt);
        self.tree.update();
        for e in self.out.take() {
            if let ResultsEvent::Sound(p) = &e {
                self.samples.push((t, p.name.clone()));
            }
            self.events.push((t, e));
        }
        self.pending.0.clear();
        if self.snapshot_times.contains(&t) {
            // the dump reads every node's `Size`: the auto sizes of the nodes the update did not reach are computed by that
            self.tree.read_all();
            let lines = self.dump();
            self.snapshots.push(Snapshot { time: t, lines });
        }
    }

    /// The dumped tree as the oracle's dump lines.
    pub fn dump(&self) -> Vec<String> {
        let state = |id: NodeId| (self.tree.node(id).load_state.name(), self.tree.node(id).is_alive);
        let mut lines = Vec::new();
        osu_ui::dump::dump_node_cached(&self.tree, self.screen.node(), &state, &mut lines);
        lines
    }

    fn script_input(&mut self, e: &Value, inputs: &mut Vec<Input>) {
        match e["type"].as_str().unwrap_or("") {
            "move" => {
                let (x, y) = (e["x"].as_f64().unwrap_or(0.0) as f32, e["y"].as_f64().unwrap_or(0.0) as f32);
                inputs.push(Input::MouseMove(v2(x, y)));
            }
            "scroll" => {
                let dx = e["dx"].as_f64().unwrap_or(0.0);
                let dy = e["dy"].as_f64().unwrap_or(0.0);
                inputs.push(Input::Scroll { delta: v2(dx as f32, dy as f32), precise: false });
            }
            "key" | "key_down" | "key_up" => {
                let kind = e["type"].as_str().unwrap_or("key");
                let key = Key::parse(e["key"].as_str().expect("key name"));
                if kind != "key_up" {
                    inputs.push(Input::Key(key, true));
                }
                if kind != "key_down" {
                    inputs.push(Input::Key(key, false));
                }
            }
            "click" => {
                let name = e["button"].as_str().unwrap_or("left");
                let mut chars = name.chars();
                let capitalised: String = chars.next().map(|c| c.to_ascii_uppercase().to_string() + chars.as_str()).unwrap_or_default();
                let b = MouseButton::parse(&capitalised);
                inputs.push(Input::MouseButton(b, true));
                inputs.push(Input::MouseButton(b, false));
            }
            other => panic!("unknown script event type {other}"),
        }
    }

    pub fn document(&self, target: &str) -> Value {
        let snapshots: Vec<Value> = self
            .snapshots
            .iter()
            .map(|s| {
                let nodes: Vec<Value> = s.lines.iter().map(|l| serde_json::from_str(l).expect("dump line")).collect();
                json!({ "time": s.time, "host_time": s.time, "node_count": nodes.len(), "nodes": nodes })
            })
            .collect();
        json!({
            "schema": 1,
            "lazer_version": "2026.1203.0",
            "target": target,
            "size": [self.width, self.height],
            "step_ms": STEP_MS,
            "skin": "argon",
            "root": "SoloResultsScreen on osu-ui (osu-lazer results slice)",
            "snapshots": snapshots,
        })
    }

    pub fn write_document(&self, out: &Path) -> std::io::Result<()> {
        std::fs::write(out, serde_json::to_string(&self.document("results")).expect("serialise"))
    }
}
