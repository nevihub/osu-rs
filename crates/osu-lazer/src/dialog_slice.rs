//! A headless run of the `DialogOverlay` with a `ConfirmExitDialog` on a stepped clock, in the oracle's dump shape (the `dialog` target of
//! `tools/lazer-oracle`, which pushes the dialog at t = 0 in a game with only the overlay).
//!
//! lazer: osu.Game/Overlays/DialogOverlay.cs, osu.Game/Screens/Menu/ConfirmExitDialog.cs; tools/lazer-oracle/UiTreeCommand.cs (`dialog`)

use crate::actions::global_action_bindings;
use crate::dialog::{add_dialog_overlay, confirm_exit_content, DialogOverlay};
use crate::hover::LastHoverPlayback;
use crate::main_menu::events::load_fonts;
use crate::report::Pending;
use crate::results::accuracy::Fixups;
use crate::rng;
use crate::song_select::host::{scaling_content, set_scaling};
use osu_ui::*;
use serde_json::{json, Value};
use std::cell::RefCell;
use std::path::{Path, PathBuf};
use std::rc::Rc;

pub use crate::slice::STEP_MS;

pub struct Snapshot {
    pub time: f64,
    pub lines: Vec<String>,
}

/// What the dialog's buttons did.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Answer {
    Confirmed,
    Cancelled,
}

pub struct DialogSlice {
    pub tree: Tree,
    pub input: InputManager,
    pub overlay: DialogOverlay,
    pub snapshots: Vec<Snapshot>,
    pub answers: Rc<RefCell<Vec<(f64, Answer)>>>,
    /// The samples the overlay and the dialog asked for, with their times.
    pub samples: Vec<(f64, String)>,
    pub pending: Pending,
    /// Inputs the next `step` feeds the input manager besides the script's.
    pub extra_inputs: Vec<Input>,
    sink: Rc<RefCell<Vec<TraceEvent>>>,
    fixups: Fixups,
    snapshot_times: Vec<f64>,
    script: Vec<Value>,
    script_done: usize,
    width: u32,
    height: u32,
    started: bool,
    time: f64,
    push_at: Option<f64>,
    clock: Rc<std::cell::Cell<f64>>,
}

pub struct SliceConfig {
    pub width: u32,
    pub height: u32,
    pub snapshot_times: Vec<f64>,
    pub assets: PathBuf,
    /// `{"events": [{"t":..., "type": "move|click|key|key_down|key_up", ...}]}` or `Value::Null`.
    pub script: Value,
    /// When the dialog is pushed (the oracle pushes it at its first frame: 0); `None`: the caller pushes it.
    pub push_at: Option<f64>,
}

impl DialogSlice {
    pub fn new(cfg: SliceConfig) -> DialogSlice {
        let size = v2(cfg.width as f32, cfg.height as f32);
        rng::reseed(rng::ORACLE_SEED);
        let mut tree = Tree::new();
        tree.set_fonts(load_fonts(&cfg.assets));
        let mut input = InputManager::new();
        let sink: Rc<RefCell<Vec<TraceEvent>>> = Rc::default();
        {
            let sink = sink.clone();
            input.set_sink(move |t| sink.borrow_mut().push(t.clone()));
        }
        let root = tree.root();
        tree.set_size(root, size);
        let content = scaling_content(&mut tree, root);
        set_scaling(&mut tree, content, size);
        // the game's key bindings reach the overlay (lazer: `GlobalActionContainer` around the whole game)
        let global = tree.add(content, Kind::Container);
        tree.set_type_name(global, "GlobalActionContainer");
        tree.set_relative_size_axes(global, Axes::BOTH);
        tree.set_width(global, 1.0);
        tree.set_height(global, 1.0);
        tree.set_key_bindings(global, Some(global_action_bindings()));
        tree.set_input(global, InputProps { handle_positional_input: true, handle_non_positional_input: true, ..InputProps::DEFAULT });
        let overlay = add_dialog_overlay(&mut tree, &mut input, global);
        DialogSlice {
            tree,
            input,
            overlay,
            snapshots: Vec::new(),
            answers: Rc::default(),
            samples: Vec::new(),
            pending: Pending::default(),
            extra_inputs: Vec::new(),
            sink,
            fixups: Fixups::default(),
            snapshot_times: cfg.snapshot_times,
            script: cfg.script["events"].as_array().cloned().unwrap_or_default(),
            script_done: 0,
            width: cfg.width,
            height: cfg.height,
            started: false,
            time: 0.0,
            push_at: cfg.push_at,
            clock: Rc::default(),
        }
    }

    /// `dialogOverlay.Push(new ConfirmExitDialog(...))`
    pub fn push_confirm_exit(&mut self, icon: Option<Texture>) {
        let answers = self.answers.clone();
        let answers2 = self.answers.clone();
        let (t1, t2) = (self.clock.clone(), self.clock.clone());
        let content = confirm_exit_content(
            icon,
            Box::new(move |_, _| answers.borrow_mut().push((t1.get(), Answer::Confirmed))),
            Some(Box::new(move |_, _| answers2.borrow_mut().push((t2.get(), Answer::Cancelled)))),
        );
        let dialog = self.overlay.create_dialog(&mut self.tree, &mut self.input, content, LastHoverPlayback::default(), &self.fixups);
        self.overlay.push(&dialog);
    }

    /// `dialogOverlay.Push(new BeatmapClearScoresDialog(...))` over the fixed oracle beatmap (Artist / Title / Author / Hard).
    pub fn push_clear_scores(&mut self, icon: Option<Texture>) {
        let answers = self.answers.clone();
        let t = self.clock.clone();
        let title = crate::dialog::beatmap_display_title("Artist", "Title", "Author", "Hard");
        let content = crate::dialog::beatmap_clear_scores_content(icon, &title, Box::new(move |_, _| answers.borrow_mut().push((t.get(), Answer::Confirmed))));
        let dialog = self.overlay.create_dialog(&mut self.tree, &mut self.input, content, LastHoverPlayback::default(), &self.fixups);
        self.overlay.push(&dialog);
    }

    /// `dialogOverlay.Push(new LocalScoreDeleteDialog(...))`
    pub fn push_local_score_delete(&mut self) {
        let answers = self.answers.clone();
        let t = self.clock.clone();
        let content = crate::dialog::local_score_delete_content(None, "Guest", "98.50%", "S", Box::new(move |_, _| answers.borrow_mut().push((t.get(), Answer::Confirmed))));
        let dialog = self.overlay.create_dialog(&mut self.tree, &mut self.input, content, LastHoverPlayback::default(), &self.fixups);
        self.overlay.push(&dialog);
    }

    pub fn time(&self) -> f64 {
        self.time
    }

    /// Runs frames `0, step, 2 * step ... end` (inclusive).
    pub fn run(&mut self, end: f64, icon: Option<Texture>) {
        let mut i = 0i64;
        loop {
            let t = i as f64 * STEP_MS;
            if t > end {
                break;
            }
            self.step(t, icon.clone());
            i += 1;
        }
    }

    /// One frame of the stepped clock at `t`.
    pub fn step(&mut self, t: f64, icon: Option<Texture>) {
        self.time = t;
        self.clock.set(t);
        self.tree.set_clock_time(ClockId(0), t);
        if !self.started {
            self.started = true;
            // the oracle's frames before time 0: the game and the overlay have loaded
            self.tree.update();
            self.overlay.load_complete();
        }
        if self.push_at.is_some_and(|p| p <= t) {
            self.push_at = None;
            self.push_confirm_exit(icon);
        }
        let mut inputs: Vec<Input> = std::mem::take(&mut self.extra_inputs);
        while t > 0.0 && self.script_done < self.script.len() && self.script[self.script_done]["t"].as_f64().unwrap_or(f64::MAX) <= t {
            let e = self.script[self.script_done].clone();
            self.script_done += 1;
            script_input(&e, &mut inputs);
        }
        self.input.update(&mut self.tree, t, &inputs);
        self.overlay.update(&mut self.tree, &mut self.input, &mut self.pending);
        self.tree.update();
        self.fixups.update(&mut self.tree);
        self.tree.update();
        for e in self.pending.0.drain(..) {
            if e.kind == "sample" {
                self.samples.push((t, e.event));
            }
        }
        for e in self.sink.borrow_mut().drain(..) {
            if e.kind == "sample" {
                self.samples.push((t, e.event));
            }
        }
        if self.snapshot_times.contains(&t) {
            self.tree.read_all();
            let lines = self.dump();
            self.snapshots.push(Snapshot { time: t, lines });
        }
    }

    pub fn dump(&self) -> Vec<String> {
        let state = |id: NodeId| (self.tree.node(id).load_state.name(), self.tree.node(id).is_alive);
        let mut lines = Vec::new();
        osu_ui::dump::dump_node(&self.tree, self.overlay.node(), &state, &mut lines);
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
            "root": "DialogOverlay on osu-ui (osu-lazer dialog slice)",
            "snapshots": snapshots,
        })
    }

    pub fn write_document(&self, out: &Path, target: &str) -> std::io::Result<()> {
        std::fs::write(out, serde_json::to_string(&self.document(target)).expect("serialise"))
    }
}

/// An input event of an oracle script as the framework's input.
pub fn script_input(e: &Value, inputs: &mut Vec<Input>) {
    match e["type"].as_str().unwrap_or("") {
        "move" => inputs.push(Input::MouseMove(v2(e["x"].as_f64().unwrap_or(0.0) as f32, e["y"].as_f64().unwrap_or(0.0) as f32))),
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
        "click" | "mouse_down" | "mouse_up" => {
            let name = e["button"].as_str().unwrap_or("left");
            let mut chars = name.chars();
            let capitalised: String = chars.next().map(|c| c.to_ascii_uppercase().to_string() + chars.as_str()).unwrap_or_default();
            let b = MouseButton::parse(&capitalised);
            if e["type"].as_str() != Some("mouse_up") {
                inputs.push(Input::MouseButton(b, true));
            }
            if e["type"].as_str() != Some("mouse_down") {
                inputs.push(Input::MouseButton(b, false));
            }
        }
        "scroll" => inputs.push(Input::Scroll {
            delta: v2(e["dx"].as_f64().unwrap_or(0.0) as f32, e["dy"].as_f64().unwrap_or(0.0) as f32),
            precise: e["precise"].as_bool().unwrap_or(false),
        }),
        other => panic!("unknown script event type {other}"),
    }
}
