//! A headless run of lazers `ManageCollectionsDialog` next to its `DialogOverlay` on a stepped clock, in the
//! oracle's dump shape (the `collections-dialog` target of `tools/lazer-oracle`, which shows the dialog at t=0
//! over three seeded collections with fixed IDs).
//!
//! lazer: osu.Game/Collections/ManageCollectionsDialog.cs; tools/lazer-oracle/CollectionsDialogTarget.cs

use crate::actions::global_action_bindings;
use crate::dialog::{add_dialog_overlay, delete_collection_content, DialogOverlay};
use crate::hover::LastHoverPlayback;
use crate::main_menu::events::load_fonts;
use crate::report::Pending;
use crate::results::accuracy::Fixups;
use crate::rng;
use crate::song_select::collections::{CollectionChange, ManageCollectionsDialog};
use crate::song_select::data::CollectionInfo;
use crate::song_select::host::{scaling_content, set_scaling};
use crate::song_select::screen::Env;
use crate::song_select::theme::OverlayColourProvider;
use crate::song_select::ui::{named, Circulars, Glyphs};
use crate::text_edit::{EditKey, KeyMods};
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

pub struct SliceConfig {
    pub width: u32,
    pub height: u32,
    pub snapshot_times: Vec<f64>,
    pub assets: PathBuf,
    /// `{"events": [...]}` or `Value::Null`.
    pub script: Value,
    /// The collections the dialog lists (the oracle's seeded ones).
    pub collections: Vec<CollectionInfo>,
}

pub struct CollectionsSlice {
    pub tree: Tree,
    pub input: InputManager,
    pub holder: NodeId,
    pub dialog: ManageCollectionsDialog,
    pub overlay: DialogOverlay,
    pub snapshots: Vec<Snapshot>,
    /// The collection changes the dialog reported, in order.
    pub changes: Vec<CollectionChange>,
    pub extra_inputs: Vec<Input>,
    sink: Rc<RefCell<Vec<TraceEvent>>>,
    fixups: Fixups,
    pending: Pending,
    snapshot_times: Vec<f64>,
    script: Vec<Value>,
    script_done: usize,
    width: u32,
    height: u32,
    started: bool,
    /// per node: its `LoadComplete` has run (every ancestor was present in some frame)
    loaded: Vec<bool>,
    /// per node id: (type, parent, child id) of the instance the loaded mark belongs to (the pool reuses ids,
    /// and a reused id must not inherit the mark)
    births: std::collections::HashMap<u32, (String, u32, u64)>,
    time: f64,
    last_time: Option<f64>,
    ctrl: bool,
    overlay_was_visible: bool,
    trash: Option<Texture>,
}

impl CollectionsSlice {
    pub fn new(cfg: SliceConfig) -> CollectionsSlice {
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
        // the game's key bindings reach the dialog overlay (lazer's GlobalActionContainer around the game)
        let global = tree.add(content, Kind::Container);
        tree.set_type_name(global, "GlobalActionContainer");
        tree.set_relative_size_axes(global, Axes::BOTH);
        tree.set_width(global, 1.0);
        tree.set_height(global, 1.0);
        tree.set_key_bindings(global, Some(global_action_bindings()));
        tree.set_input(global, InputProps { handle_positional_input: true, handle_non_positional_input: true, ..InputProps::DEFAULT });

        // the oracle target's holder: a DependencyProvidingContainer with the music controller, the manage
        // dialog and the dialog overlay, in that order
        let holder = named(&mut tree, global, "DependencyProvidingContainer");
        tree.set_relative_size_axes(holder, Axes::BOTH);
        let music = named(&mut tree, holder, "MusicController");
        let _filter = named(&mut tree, music, "AudioFilter");
        let _track = named(&mut tree, music, "DrawableTrack");

        let glyphs = Glyphs::load(&cfg.assets);
        let trash = glyphs.trash.clone();
        let env = Env { glyphs, circulars: Circulars::default(), hover_playback: LastHoverPlayback::default(), provider: OverlayColourProvider::BLUE, mod_icons: crate::song_select::footer_mods::ModIconEnv::load(&cfg.assets) };
        let dialog = ManageCollectionsDialog::build(&mut tree, &mut input, holder, &env, &cfg.collections);
        let overlay = add_dialog_overlay(&mut tree, &mut input, holder);

        CollectionsSlice {
            tree,
            input,
            holder,
            dialog,
            overlay,
            snapshots: Vec::new(),
            changes: Vec::new(),
            extra_inputs: Vec::new(),
            sink,
            fixups: Fixups::default(),
            pending: Pending::default(),
            snapshot_times: cfg.snapshot_times,
            script: cfg.script["events"].as_array().cloned().unwrap_or_default(),
            script_done: 0,
            width: cfg.width,
            height: cfg.height,
            started: false,
            loaded: Vec::new(),
            births: std::collections::HashMap::new(),
            time: 0.0,
            last_time: None,
            ctrl: false,
            overlay_was_visible: false,
            trash,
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

    fn push_delete_dialog(&mut self, coll: &CollectionInfo) {
        let confirmed = self.dialog.confirmed_handle();
        let id = coll.id.clone();
        let content = delete_collection_content(
            self.trash.clone(),
            &coll.name,
            coll.md5s.len(),
            Box::new(move |_, _| confirmed.borrow_mut().push(id.clone())),
        );
        let dialog = self.overlay.create_dialog(&mut self.tree, &mut self.input, content, LastHoverPlayback::default(), &self.fixups);
        self.overlay.push(&dialog);
        self.dialog.lose_focus(&mut self.tree, &mut self.input);
    }

    /// One frame of the stepped clock at `t`.
    pub fn step(&mut self, t: f64) {
        self.time = t;
        let dt = self.last_time.map(|l| t - l).unwrap_or(0.0);
        self.last_time = Some(t);
        self.tree.set_clock_time(ClockId(0), t);
        if !self.started {
            self.started = true;
            // the oracle's frames before time 0: the game and the dialog have loaded; it shows the dialog at t=0
            self.tree.update();
            self.dialog.show(&mut self.tree);
            self.overlay.load_complete();
        }
        let mut inputs: Vec<Input> = std::mem::take(&mut self.extra_inputs);
        while t > 0.0 && self.script_done < self.script.len() && self.script[self.script_done]["t"].as_f64().unwrap_or(f64::MAX) <= t {
            let e = self.script[self.script_done].clone();
            self.script_done += 1;
            self.script_event(&e, &mut inputs);
        }
        self.input.update(&mut self.tree, t, &inputs);
        self.dialog.update(&mut self.tree, &mut self.input, dt, t);
        for coll in self.dialog.take_delete_requests() {
            self.push_delete_dialog(&coll);
        }
        self.changes.extend(self.dialog.take_changes());
        let _ = self.dialog.take_pending();
        self.overlay.update(&mut self.tree, &mut self.input, &mut self.pending);
        if self.overlay_was_visible && !self.overlay.is_visible() {
            self.dialog.retake_focus(&mut self.tree);
        }
        self.overlay_was_visible = self.overlay.is_visible();
        self.tree.update();
        self.dialog.after_layout(&mut self.tree);
        self.fixups.update(&mut self.tree);
        self.tree.update();
        self.update_loading();
        for _ in self.sink.borrow_mut().drain(..) {}
        for _ in self.pending.0.drain(..) {}
        if self.snapshot_times.contains(&t) {
            self.tree.read_all();
            let lines = self.dump();
            self.snapshots.push(Snapshot { time: t, lines });
        }
    }

    fn script_event(&mut self, e: &Value, inputs: &mut Vec<Input>) {
        match e["type"].as_str().unwrap_or("") {
            "text" => {
                if !self.overlay.is_visible() {
                    self.dialog.type_text(&mut self.tree, e["text"].as_str().expect("text"));
                }
            }
            "key" | "key_down" | "key_up" => {
                let name = e["key"].as_str().expect("key name");
                let kind = e["type"].as_str().unwrap_or("key");
                if name == "ControlLeft" || name == "ControlRight" {
                    self.ctrl = kind != "key_up";
                    return;
                }
                if kind == "key_up" {
                    return;
                }
                // key_down of a plain key behaves as a key press for the boxes here
                if self.overlay.is_visible() {
                    let key = Key::parse(name);
                    inputs.push(Input::Key(key, true));
                    inputs.push(Input::Key(key, false));
                    return;
                }
                match name {
                    "Enter" => {
                        self.dialog.enter(&mut self.tree, &mut self.input);
                    }
                    "Escape" => {
                        self.dialog.escape(&mut self.tree, &mut self.input);
                    }
                    _ => {
                        if let Some(edit) = EditKey::parse(name) {
                            let mods = KeyMods { ctrl: self.ctrl, ..KeyMods::default() };
                            self.dialog.edit_key(&mut self.tree, edit, mods);
                        }
                    }
                }
            }
            "move" | "click" | "mouse_down" | "mouse_up" => {
                crate::dialog_slice::script_input(e, inputs);
            }
            "sleep" => {}
            other => panic!("unknown script event type {other}"),
        }
    }

    /// Marks the nodes whose parents were all present this frame as loaded (`Drawable.UpdateSubTree` reaches
    /// them and runs `LoadComplete`), as in the song select slice.
    fn update_loading(&mut self) {
        // births: a node id reused by a new drawable (different type, parent or child id) starts unloaded again
        let mut all = vec![self.holder];
        while let Some(n) = all.pop() {
            let node = self.tree.node(n);
            let fp = (
                node.type_name.unwrap_or_else(|| node.kind.type_name()).to_string(),
                node.parent.map(|p| p.0).unwrap_or(u32::MAX),
                node.child_id,
            );
            if self.births.get(&n.0) != Some(&fp) {
                self.births.insert(n.0, fp);
                if self.loaded.len() <= n.0 as usize {
                    self.loaded.resize(n.0 as usize + 1, false);
                }
                self.loaded[n.0 as usize] = false;
            }
            all.extend(node.children.iter().copied());
        }
        let mut stack = vec![self.holder];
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

    pub fn dump(&self) -> Vec<String> {
        let state = |id: NodeId| (if self.loaded.get(id.0 as usize).copied().unwrap_or(false) { "Loaded" } else { "Ready" }, self.tree.node(id).is_alive);
        let mut lines = Vec::new();
        osu_ui::dump::dump_node(&self.tree, self.holder, &state, &mut lines);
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
            "root": "DependencyProvidingContainer (MusicController, ManageCollectionsDialog, DialogOverlay) on osu-ui (osu-lazer collections slice)",
            "snapshots": snapshots,
        })
    }

    pub fn write_document(&self, out: &Path, target: &str) -> std::io::Result<()> {
        std::fs::write(out, serde_json::to_string(&self.document(target)).expect("serialise"))
    }
}
