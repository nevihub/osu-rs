//! A headless run of the song select footer with its Options popover on a stepped clock, in the oracle's dump shape (the
//! `song-select-options` target of `tools/lazer-oracle`: the game's `PopoverContainer` around the footer of a `SoloSongSelect`, driven by an
//! input script). The dump root here is the container's `DismissOnMouseDownContainer`, where the popovers are; the test reduces the
//! oracle's dump to the same subtree.
//!
//! lazer: tools/lazer-oracle/UiTreeCommand.cs (`song-select-options`), osu.Game/Screens/Select/FooterButtonOptions.cs

use super::footer::{Footer, FooterEvent};
use super::footer_slice::parse_mods;
use super::host::{scaling_content, set_scaling};
use super::options_popover::{OptionsAction, OptionsBeatmap, OptionsCaps, OptionsController};
use super::screen::Env;
use super::theme::OverlayColourProvider;
use super::ui::*;
use crate::actions::global_action_bindings;
use crate::dialog_slice::script_input;
use crate::hover::LastHoverPlayback;
use crate::mod_select::footer::MapInfo;
use crate::rng;
use osu_ui::*;
use serde_json::{json, Value};
use std::path::{Path, PathBuf};

pub use crate::slice::STEP_MS;

pub struct SliceConfig {
    pub width: u32,
    pub height: u32,
    pub snapshot_times: Vec<f64>,
    pub assets: PathBuf,
    /// The oracle's input script (`{ "events": [...] }`), with `move` events that name a drawable class (`"to"`, `"nth"`).
    pub script: Value,
    pub map: MapInfo,
    pub beatmap: OptionsBeatmap,
    pub caps: OptionsCaps,
}

pub struct Snapshot {
    pub time: f64,
    pub lines: Vec<String>,
}

pub struct OptionsSlice {
    pub tree: Tree,
    pub input: InputManager,
    pub footer: Footer,
    pub options: OptionsController,
    pub snapshots: Vec<Snapshot>,
    /// `(time, sample name)` of the popover's samples
    pub samples: Vec<(f64, &'static str)>,
    /// `(time, item)` of the clicked items
    pub clicked: Vec<(f64, OptionsAction)>,
    snapshot_times: Vec<f64>,
    script: Vec<Value>,
    script_done: usize,
    width: u32,
    height: u32,
    started: bool,
}

impl OptionsSlice {
    pub fn new(cfg: SliceConfig) -> OptionsSlice {
        let size = v2(cfg.width as f32, cfg.height as f32);
        rng::reseed(rng::ORACLE_SEED);
        let mut tree = Tree::new();
        tree.set_fonts(crate::results::slice::load_results_fonts(&cfg.assets));
        let mut input = InputManager::new();
        let root = tree.root();
        tree.set_size(root, size);
        let content = scaling_content(&mut tree, root);
        set_scaling(&mut tree, content, size);
        let global = tree.add(content, Kind::Container);
        tree.set_type_name(global, "GlobalActionContainer");
        tree.set_relative_size_axes(global, Axes::BOTH);
        tree.set_width(global, 1.0);
        tree.set_height(global, 1.0);
        tree.set_key_bindings(global, Some(global_action_bindings()));
        tree.set_input(global, InputProps { handle_positional_input: true, handle_non_positional_input: true, ..InputProps::DEFAULT });
        let glyphs = Glyphs::load(&cfg.assets);
        let playback = LastHoverPlayback::default();
        let env = Env { glyphs: glyphs.clone(), circulars: Circulars::default(), hover_playback: playback.clone(), provider: OverlayColourProvider::BLUE, mod_icons: Default::default() };
        let mut options = OptionsController::new(&mut tree, &mut input, global, glyphs, playback);
        options.caps = cfg.caps;
        let mut footer = Footer::build(&mut tree, &mut input, options.popovers.content(), &env, &cfg.assets);
        footer.set_initial_mods(&parse_mods(""), cfg.map);
        options.set_beatmap(&mut tree, Some(cfg.beatmap));
        OptionsSlice {
            tree,
            input,
            footer,
            options,
            snapshots: Vec::new(),
            samples: Vec::new(),
            clicked: Vec::new(),
            snapshot_times: cfg.snapshot_times,
            script: cfg.script["events"].as_array().cloned().unwrap_or_default(),
            script_done: 0,
            width: cfg.width,
            height: cfg.height,
            started: false,
        }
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

    /// The oracle's `move` with `"to"`: the centre of the nth present drawable of that class (the tree's order).
    fn find_centre(&self, class: &str, nth: usize) -> Vec2 {
        let mut found = Vec::new();
        let mut stack = vec![self.tree.root()];
        while let Some(n) = stack.pop() {
            let node = self.tree.node(n);
            if node.type_name == Some(match class {
                "OptionButton" => "OptionButton",
                "FooterButtonOptions" => "FooterButtonOptions",
                other => panic!("the slice does not know the class {other}"),
            }) && node.is_present()
            {
                found.push(n);
            }
            stack.extend(node.children.iter().rev().copied());
        }
        let n = *found.get(nth).unwrap_or_else(|| panic!("no present {class} number {nth}"));
        let q = self.tree.screen_space_draw_quad(n);
        v2((q.tl.x + q.br.x) / 2.0, (q.tl.y + q.br.y) / 2.0)
    }

    /// One frame of the stepped clock at `t`.
    pub fn step(&mut self, t: f64) {
        self.tree.set_clock_time(ClockId(0), t);
        if !self.started {
            self.started = true;
            self.tree.update();
            // the screen is pushed at t = 0: `ScreenStackFooter.footerContentChanged` shows the footer
            self.footer.show(&mut self.tree);
        }
        let mut inputs: Vec<Input> = Vec::new();
        while t > 0.0 && self.script_done < self.script.len() && self.script[self.script_done]["t"].as_f64().unwrap_or(f64::MAX) <= t {
            let mut e = self.script[self.script_done].clone();
            self.script_done += 1;
            if let Some(class) = e["to"].as_str() {
                let c = self.find_centre(class, e["nth"].as_u64().unwrap_or(0) as usize);
                e["x"] = json!(c.x);
                e["y"] = json!(c.y);
            }
            script_input(&e, &mut inputs);
        }
        self.input.update(&mut self.tree, t, &inputs);
        let mut samples = Vec::new();
        self.options.process(&mut self.tree, t, &mut samples);
        let events = self.footer.take_events();
        if events.contains(&FooterEvent::Options) {
            self.options.toggle(&mut self.tree, &mut self.input, &self.footer, &mut samples);
        }
        self.samples.extend(samples.into_iter().map(|s| (t, s)));
        self.tree.update();
        self.footer.update(&mut self.tree);
        self.tree.update();
        let clicked = self.options.after_update(&mut self.tree, &mut self.input, &mut self.footer);
        self.clicked.extend(clicked.into_iter().map(|a| (t, a)));
        if self.snapshot_times.contains(&t) {
            self.tree.read_all();
            let lines = self.dump();
            self.snapshots.push(Snapshot { time: t, lines });
        }
    }

    pub fn dump(&self) -> Vec<String> {
        let state = |id: NodeId| (self.tree.node(id).load_state.name(), self.tree.node(id).is_alive);
        let mut lines = Vec::new();
        osu_ui::dump::dump_node(&self.tree, self.options.popovers.dismiss_node(), &state, &mut lines);
        lines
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
            "root": "the DismissOnMouseDownContainer of the PopoverContainer around the song select footer (osu-lazer options slice)",
            "snapshots": snapshots,
        })
    }

    pub fn write_document(&self, out: &Path, target: &str) -> std::io::Result<()> {
        std::fs::write(out, serde_json::to_string(&self.document(target)).expect("serialise"))
    }
}
