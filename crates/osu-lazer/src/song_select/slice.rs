//! A headless run of the song select carousel on a stepped clock, in the oracle's dump shape, for the checks of `docs/LAZER-PORT.md`.
//!
//! The hierarchy around the carousel is the one of lazer's `SoloSongSelect` (the paths above the carousel are not compared: the check prunes
//! the oracle's dump to the `BeatmapCarousel` subtree and this slice dumps the same subtree).
//!
//! lazer: osu.Game/Screens/Select/SongSelect.cs SongSelect.load (layout around the carousel)

use super::data::SetInfo;
use super::carousel::Action;
use super::panel::PanelEvents;
use super::theme::OverlayColourProvider;
use super::ui::{Circulars, Glyphs};
use super::screen::{Env, SongSelectScreen};
use crate::rng;
use osu_ui::*;
use serde_json::{json, Map, Value};
use std::cell::RefCell;
use std::path::{Path, PathBuf};
use std::rc::Rc;

pub use crate::slice::STEP_MS;

/// When the oracle's last beat flash starts (host ms) and its beat length (`linear.osu`'s first timing point): from the PulsatingBox's alpha in the dump.
const BEAT_AT: f64 = 803.0;
const BEAT_LENGTH: f64 = 394.736842105263;
/// Frames the slice runs before time 0 (calibrated on the oracle: its panels are laid out for a few frames before the first snapshot).
const PRE_ROLL_FRAMES: i64 = 0;

pub struct SliceConfig {
    pub width: u32,
    pub height: u32,
    pub snapshot_times: Vec<f64>,
    /// `.assets/lazer`
    pub assets: PathBuf,
    pub sets: Vec<SetInfo>,
    /// the selected difficulty at load (`(set index in `sets`, difficulty index)`)
    pub select: Option<(usize, usize)>,
    /// The oracle's input script (`tools/lazer-oracle/scripts/song-select-events.json`); `Value::Null` for none.
    pub script: Value,
}

pub struct Snapshot {
    pub time: f64,
    pub lines: Vec<String>,
}

pub struct SongSelectSlice {
    pub tree: Tree,
    pub input: InputManager,
    pub screen: SongSelectScreen,
    circulars: Circulars,
    pub snapshots: Vec<Snapshot>,
    snapshot_times: Vec<f64>,
    width: u32,
    height: u32,
    time: f64,
    last_time: Option<f64>,
    sink: Rc<RefCell<Vec<TraceEvent>>>,
    script: Vec<Value>,
    script_done: usize,
    /// The trace so far, in the oracle's JSON shape.
    pub trace: Vec<Value>,
    /// the carousel's key binding handler and scroll handler put what they took here
    actions: Rc<RefCell<Vec<Action>>>,
    scrolls: crate::scroll_drag::DragHandle,
    /// the actions a drawable took on their press: their release goes to it too
    handled_actions: RefCell<std::collections::HashSet<u32>>,
    /// per node: its `LoadComplete` has run (every ancestor was present in some frame)
    loaded: Vec<bool>,
    beat_done: bool,
    /// the modifier keys the script holds
    mods: crate::text_edit::KeyMods,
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
        let fonts = crate::main_menu::events::load_fonts(&cfg.assets);
        let mut tree = Tree::new();
        tree.set_fonts(fonts);
        let mut input = InputManager::new();
        input.trace_binding_containers = true;
        let sink: Rc<RefCell<Vec<TraceEvent>>> = Rc::default();
        {
            let sink = sink.clone();
            input.set_sink(move |t| sink.borrow_mut().push(t.clone()));
        }
        let root = tree.root();
        tree.set_size(root, screen);

        // the game's scaling container
        let content = super::host::scaling_content(&mut tree, root);

        let glyphs = Glyphs::load(&cfg.assets);
        let env = Env { glyphs, circulars: Circulars::default(), hover_playback: Default::default(), provider: OverlayColourProvider::BLUE, mod_icons: super::footer_mods::ModIconEnv::load(&cfg.assets) };
        // GlobalActionContainer: the key bindings of the screen's actions
        let global = container(&mut tree, content, "GlobalActionContainer");
        tree.set_key_bindings(global, Some(crate::actions::song_select_bindings()));
        tree.set_input(global, InputProps { handle_positional_input: true, handle_non_positional_input: true, ..InputProps::DEFAULT });
        let mut screen = SongSelectScreen::build(&mut tree, &mut input, global, &env, cfg.sets);
        // BeatmapCarousel: `IKeyBindingHandler<GlobalAction>` (OnPressed) and the scroll container's `OnScroll`
        let (actions, scrolls) = super::host::install_handlers(&mut tree, &mut input, &screen);
        if let Some((s, d)) = cfg.select {
            screen.model.set_current_beatmap(Some((s as u32, d as u16)));
        }
        let circulars = env.circulars.clone();
        let _ = PanelEvents::default;
        SongSelectSlice {
            tree,
            input,
            screen,
            circulars,
            snapshots: Vec::new(),
            sink,
            script: cfg.script["events"].as_array().cloned().unwrap_or_default(),
            script_done: 0,
            trace: Vec::new(),
            actions,
            scrolls,
            handled_actions: RefCell::default(),
            mods: Default::default(),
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
    /// One frame of what the app runs for the carousel at time `t`: the layout, the view's panels, the circulars, the screen's logic and
    /// the tree's transforms (without the script, the trace and the loading pass `step` adds for the oracle's checks, and without drawing).
    pub fn step_app(&mut self, t: f64, dt: f64) {
        self.time = t;
        self.tree.set_clock_time(ClockId(0), t);
        self.screen.update_layout(&mut self.tree);
        self.screen.view.update(&mut self.tree, &mut self.input, &mut self.screen.model, dt, t);
        self.circulars.update(&mut self.tree);
        self.screen.details.process(&mut self.tree, &mut self.input, None);
        self.screen.process_panels(&mut self.tree, &mut self.input);
        let _ = self.screen.update(&mut self.tree, dt, false);
        self.tree.update();
        self.screen.filter.after_layout(&mut self.tree);
    }

    pub fn step(&mut self, t: f64) {
        self.time = t;
        let dt = self.last_time.map(|l| t - l).unwrap_or(0.0);
        self.last_time = Some(t);
        self.tree.set_clock_time(ClockId(0), t);
        // the script's inputs for this frame
        let mut inputs: Vec<Input> = Vec::new();
        let mut own: Vec<Value> = Vec::new();
        // the oracle's first frame (time 0) runs before its script starts: an input of script time 0 happens one step later
        while t > 0.0 && self.script_done < self.script.len() && self.script[self.script_done]["t"].as_f64().unwrap_or(f64::MAX) <= t {
            let e = self.script[self.script_done].clone();
            self.script_done += 1;
            self.script_input(&e, t, &mut inputs, &mut own);
        }
        // what the handlers took last frame reaches the model now (the carousel acts on a press in its next update)
        // the press was handled one frame ago: its sound is written at that time
        let mut sound_t = t;
        for a in std::mem::take(&mut *self.actions.borrow_mut()) {
            self.screen.model.on_action(a);
            sound_t = t - dt;
        }
        self.input.update(&mut self.tree, t, &inputs);
        // the scroll container acts on what its handlers took (`OnScroll`, `OnDrag`, ...) as the events come in, before this frame's update
        self.screen.model.scroll.is_dragging = self.scrolls.is_dragging();
        for c in self.scrolls.take() {
            self.screen.model.scroll.apply(c);
        }
        self.screen.update_layout(&mut self.tree);
        self.screen.view.update(&mut self.tree, &mut self.input, &mut self.screen.model, dt, t);
        self.circulars.update(&mut self.tree);
        // the scripted environment: the music's beat (the oracle's clock and track state decide when it fires)
        // shortcut: one beat at a time read from the oracle's PulsatingBox alpha (0.545 at 1000 ms, 0.4 at 2000 ms); the app feeds the real beat sync
        if !self.beat_done && t >= BEAT_AT {
            self.beat_done = true;
            self.screen.view.on_new_beat(&mut self.tree, 0, BEAT_LENGTH, 4);
        }
        for m in self.screen.view.take_clicks() {
            if let Some(i) = self.screen.model.item_of(m) {
                self.screen.model.activate(i);
                self.screen.view.activated(&mut self.tree, m);
            }
        }
        self.screen.details.process(&mut self.tree, &mut self.input, None);
        self.screen.process_panels(&mut self.tree, &mut self.input);
        let screen_events = self.screen.update(&mut self.tree, dt, false);
        self.tree.update();
        self.screen.filter.after_layout(&mut self.tree);
        self.update_loading();
        // the trace of this frame
        let batch = std::mem::take(&mut *self.sink.borrow_mut());
        let mut entries = own;
        entries.extend(self.convert(batch));
        // the samples the text boxes played outside an input handler (the keys' `OsuTextBox` feedback, the menus' open and close)
        for p in self.screen.filter.take_pending() {
            if p.kind == "sample" {
                let mut e = serde_json::Map::new();
                e.insert("t".into(), json!(t));
                e.insert("kind".into(), json!("sample"));
                e.insert("name".into(), json!(p.event));
                for (k, v) in &p.details {
                    e.insert(k.clone(), serde_json::from_str(v).unwrap_or(Value::Null));
                }
                entries.push(Value::Object(e));
            }
        }
        // the carousel's sounds (`SongSelect/...` samples on the audio manager's store)
        for e in &screen_events {
            if let super::screen::ScreenEvent::Sound(sound) = e {
                let (name, frequency) = match sound {
                    super::carousel::Sound::Traversal | super::carousel::Sound::ChangeDifficulty => ("SongSelect/select-difficulty", 1.0),
                    super::carousel::Sound::ChangeSet => ("SongSelect/select-expand", 1.0),
                    super::carousel::Sound::ToggleGroup => ("SongSelect/select-group", 1.0),
                    super::carousel::Sound::RandomSpin(f) => ("SongSelect/random-spin", *f),
                    super::carousel::Sound::RandomSelect => ("SongSelect/select-random", 1.0),
                    super::carousel::Sound::GenericError => ("UI/generic-error", 1.0),
                };
                entries.push(json!({ "t": sound_t, "kind": "sample", "name": name, "store": "resources", "volume": 1, "balance": 0, "frequency": num(frequency), "looping": false, "global_volume": 1 }));
            }
        }
        self.trace.extend(entries);
        if self.snapshot_times.contains(&t) {
            let lines = self.dump();
            self.snapshots.push(Snapshot { time: t, lines });
        }
    }


    /// Marks the nodes whose parents were all present this frame as loaded (`Drawable.UpdateSubTree` reaches them and runs `LoadComplete`).
    fn update_loading(&mut self) {
        let mut stack = vec![self.screen.root];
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
        osu_ui::dump::dump_node(&self.tree, self.screen.root, &state, &mut lines);
        lines
    }

    // ---- script ----

    fn script_input(&mut self, e: &Value, t: f64, inputs: &mut Vec<Input>, own: &mut Vec<Value>) {
        let script_t = e["t"].as_f64().unwrap_or(t);
        match e["type"].as_str().unwrap_or("") {
            "move" => {
                let (x, y) = if let Some(to) = e["to"].as_str() {
                    let nth = e["nth"].as_u64().unwrap_or(0) as usize;
                    let node = self.nth_of_type(to, nth).unwrap_or_else(|| panic!("no {to} number {nth}"));
                    let q = self.tree.screen_space_draw_quad(node);
                    let c = (q.tl + q.tr + q.br + q.bl) * 0.25;
                    let off = e["offset"].as_array().map_or((0.0, 0.0), |o| (o[0].as_f64().unwrap_or(0.0) as f32, o[1].as_f64().unwrap_or(0.0) as f32));
                    (c.x + off.0, c.y + off.1)
                } else {
                    (e["x"].as_f64().unwrap_or(0.0) as f32, e["y"].as_f64().unwrap_or(0.0) as f32)
                };
                inputs.push(Input::MouseMove(v2(x, y)));
                own.push(json!({ "t": t, "kind": "input", "input": "move", "x": num(x as f64), "y": num(y as f64), "script_t": num(script_t) }));
            }
            "scroll" => {
                let dx = e["dx"].as_f64().unwrap_or(0.0);
                let dy = e["dy"].as_f64().unwrap_or(0.0);
                inputs.push(Input::Scroll { delta: v2(dx as f32, dy as f32), precise: false });
                own.push(json!({ "t": t, "kind": "input", "input": "scroll", "dx": num(dx), "dy": num(dy), "script_t": num(script_t) }));
            }
            "text" => {
                let text = e["text"].as_str().expect("text");
                self.screen.type_text(&mut self.tree, text);
                own.push(json!({ "t": t, "kind": "input", "input": "text", "text": text, "script_t": num(script_t) }));
            }
            // an open dropdown menu has the focus (its search text box): the keys of its menu and of the text box
            "key" if self.screen.filter.dropdown_open() && matches!(e["key"].as_str(), Some("Up" | "Down" | "PageUp" | "PageDown" | "Home" | "End" | "Enter" | "Escape" | "BackSpace")) => {
                let name = e["key"].as_str().expect("key name");
                use crate::dropdown_core::NavKey;
                match name {
                    "BackSpace" => self.screen.backspace(&mut self.tree),
                    _ => {
                        let nav = match name {
                            "Up" => NavKey::Up,
                            "Down" => NavKey::Down,
                            "PageUp" => NavKey::PageUp,
                            "PageDown" => NavKey::PageDown,
                            "Home" => NavKey::Home,
                            "End" => NavKey::End,
                            "Enter" => NavKey::Enter,
                            _ => NavKey::Escape,
                        };
                        self.screen.filter.dropdown_key(&self.tree, nav);
                    }
                }
                own.push(json!({ "t": t, "kind": "input", "input": "key", "key": name, "script_t": num(script_t) }));
            }
            "key" => {
                let name = e["key"].as_str().expect("key name");
                // the focused search box takes a `PlatformAction` key before the carousel does
                let mut taken = crate::text_edit::EditKey::parse(name).is_some_and(|k| self.screen.filter.edit_key(&mut self.tree, k));
                // `GlobalAction.Back` with text in the box clears it (`FocusedTextBox.OnPressed`)
                if name == "Escape" && !taken && !self.screen.filter.search_text().is_empty() {
                    taken = self.screen.key(&mut self.tree, super::screen::ScreenKey::Escape);
                }
                if !taken {
                    match name {
                        // no `Key` for these in osu-ui: Home and End are the carousel's `ScrollContainer` (`MoveBackwardLine`/`MoveForwardLine`), a
                        // plain Delete is nobody's
                        "Home" => taken = self.screen.model.on_action(crate::song_select::carousel::Action::ListStart),
                        "End" => taken = self.screen.model.on_action(crate::song_select::carousel::Action::ListEnd),
                        "Delete" | "Insert" => {}
                        _ => {
                            let key = Key::parse(name);
                            inputs.push(Input::Key(key, true));
                            inputs.push(Input::Key(key, false));
                        }
                    }
                }
                let _ = taken;
                own.push(json!({ "t": t, "kind": "input", "input": "key", "key": name, "script_t": num(script_t) }));
            }
            // a modifier held (the text boxes match their `PlatformAction`s with the keys down)
            "key_down" | "key_up" => {
                let name = e["key"].as_str().expect("key name");
                let down = e["type"] == "key_down";
                let key = Key::parse(name);
                match name {
                    "ShiftLeft" | "ShiftRight" => self.mods.shift = down,
                    "ControlLeft" | "ControlRight" => self.mods.ctrl = down,
                    _ => {}
                }
                self.screen.filter.set_mods(self.mods);
                inputs.push(Input::Key(key, down));
                own.push(json!({ "t": t, "kind": "input", "input": if down { "key_down" } else { "key_up" }, "key": name, "script_t": num(script_t) }));
            }
            "click" => {
                let name = e["button"].as_str().unwrap_or("left");
                let mut chars = name.chars();
                let capitalised: String = chars.next().map(|c| c.to_ascii_uppercase().to_string() + chars.as_str()).unwrap_or_default();
                let b = MouseButton::parse(&capitalised);
                inputs.push(Input::MouseButton(b, true));
                inputs.push(Input::MouseButton(b, false));
                own.push(json!({ "t": t, "kind": "input", "input": "click", "button": b.name(), "script_t": num(script_t) }));
            }
            "mouse_down" | "mouse_up" => {
                let name = e["button"].as_str().unwrap_or("left");
                let mut chars = name.chars();
                let capitalised: String = chars.next().map(|c| c.to_ascii_uppercase().to_string() + chars.as_str()).unwrap_or_default();
                let b = MouseButton::parse(&capitalised);
                let down = e["type"] == "mouse_down";
                inputs.push(Input::MouseButton(b, down));
                own.push(json!({ "t": t, "kind": "input", "input": e["type"], "button": b.name(), "script_t": num(script_t) }));
            }
            // the oracle's wall-time wait for an async load: our filter runs at once, nothing to wait for
            "sleep" => {}
            other => panic!("unknown script event type {other}"),
        }
    }

    /// The `nth` present drawable of the class `type_name` under the screen, in tree order.
    fn nth_of_type(&self, type_name: &str, nth: usize) -> Option<NodeId> {
        let mut found = Vec::new();
        let mut stack = vec![self.screen.root];
        while let Some(n) = stack.pop() {
            let node = self.tree.node(n);
            if node.type_name == Some(type_name) && node.is_present() {
                found.push(n);
            }
            stack.extend(node.children.iter().rev().copied());
        }
        found.get(nth).copied()
    }

    // ---- the trace ----

    /// The oracle's `drawable(...)` object for a node.
    fn drawable(&self, node: NodeId) -> Value {
        let n = self.tree.node(node);
        let mut m = Map::new();
        m.insert("type".into(), json!(n.type_name.unwrap_or(n.kind.type_name())));
        if !n.name.is_empty() {
            m.insert("name".into(), json!(n.name));
        }
        if let Some(p) = self.path_of(node) {
            m.insert("path".into(), json!(p));
        }
        let mut anc = Vec::new();
        let mut cur = n.parent;
        while let Some(p) = cur {
            if anc.len() == 3 {
                break;
            }
            let pn = self.tree.node(p);
            anc.push(json!(pn.type_name.unwrap_or(pn.kind.type_name())));
            cur = pn.parent;
        }
        m.insert("ancestors".into(), Value::Array(anc));
        Value::Object(m)
    }

    /// `UiTrace.PathOf`: the path from the dumped root (the screen), when the node is in its tree.
    fn path_of(&self, node: NodeId) -> Option<String> {
        let root = self.screen.root;
        let mut parts = Vec::new();
        let mut cur = node;
        while cur != root {
            let parent = self.tree.node(cur).parent?;
            let idx = self.tree.node(parent).children.iter().position(|c| *c == cur)?;
            parts.push(idx);
            cur = parent;
        }
        parts.reverse();
        Some(format!("0{}", parts.iter().map(|p| format!(".{p}")).collect::<String>()))
    }

    /// The framework events and reports of one frame as the oracle's trace entries (`UiTrace`): in the order the events started, only
    /// the events that were handled or reached a drawable of the dumped tree, and actions in place of key binding events.
    fn convert(&self, mut batch: Vec<TraceEvent>) -> Vec<Value> {
        batch.sort_by_key(|e| (e.seq, e.sub));
        let mut out = Vec::new();
        let mut i = 0;
        while i < batch.len() {
            let e = &batch[i];
            i += 1;
            let t = e.time;
            let detail = |k: &str| e.details.iter().find(|(n, _)| n == k).map(|(_, v)| serde_json::from_str::<Value>(v).unwrap_or(Value::Null));
            match e.kind.as_str() {
                "event" => {
                    let (name, always) = match e.event.as_str() {
                        "Hover" => ("hover", true),
                        "HoverLost" => ("hover_lost", true),
                        "MouseDown" => ("mouse_down", false),
                        "MouseUp" => ("mouse_up", true),
                        "Click" => ("click", false),
                        "DoubleClick" => ("double_click", false),
                        "DragStart" => ("drag_start", false),
                        "DragEnd" => ("drag_end", true),
                        "Scroll" => ("scroll", false),
                        "KeyDown" => ("key_down", false),
                        "KeyUp" => ("key_up", true),
                        "Focus" => ("focus", true),
                        "FocusLost" => ("focus_lost", true),
                        "KeyBindingPress" => {
                            // one `action pressed` entry per press, taken by the drawable that handled it
                            let id = detail("action").and_then(|v| v.as_u64()).unwrap_or(0) as u32;
                            let repeat = detail("repeat").and_then(|v| v.as_bool()).unwrap_or(false);
                            let more = batch[i..].iter().take_while(|n| n.event == "KeyBindingPress").any(|n| n.details.iter().any(|(k, v)| k == "action" && v == &id.to_string()));
                            if e.handled {
                                self.handled_actions.borrow_mut().insert(id);
                            }
                            if e.handled || !more {
                                let handled_by = if e.handled { e.node.map(|n| self.drawable(n)).unwrap_or(Value::Null) } else { Value::Null };
                                out.push(json!({ "t": t, "kind": "action", "container": "GlobalAction", "action": crate::actions::song_select_action_name(id), "phase": "pressed", "repeat": repeat, "handled_by": handled_by }));
                            }
                            continue;
                        }
                        "KeyBindingRelease" => {
                            let id = detail("action").and_then(|v| v.as_u64()).unwrap_or(0) as u32;
                            // only a drawable that took the press gets the release
                            if !self.handled_actions.borrow_mut().remove(&id) {
                                continue;
                            }
                            let first = i < 2 || batch[i - 2].event != "KeyBindingRelease" || batch[i - 2].details != e.details;
                            if first {
                                out.push(json!({ "t": t, "kind": "action", "container": "GlobalAction", "action": crate::actions::song_select_action_name(id), "phase": "released" }));
                            }
                            continue;
                        }
                        _ => continue,
                    };
                    let node = match e.node {
                        Some(n) => n,
                        None => continue,
                    };
                    let in_tree = self.path_of(node).is_some();
                    if !e.handled && !(always && in_tree) {
                        continue;
                    }
                    let mut m = Map::new();
                    m.insert("t".into(), json!(t));
                    m.insert("kind".into(), json!("event"));
                    m.insert("event".into(), json!(name));
                    m.insert("drawable".into(), self.drawable(node));
                    for k in ["pos", "button", "key", "repeat", "delta", "precise"] {
                        if k == "repeat" && name != "key_down" {
                            continue;
                        }
                        if let Some(v) = detail(k) {
                            m.insert(k.into(), v);
                        }
                    }
                    m.insert("handled".into(), json!(e.handled));
                    out.push(Value::Object(m));
                }
                "sample" => {
                    let mut m = Map::new();
                    m.insert("t".into(), json!(t));
                    m.insert("kind".into(), json!("sample"));
                    m.insert("name".into(), json!(e.event));
                    for (k, v) in &e.details {
                        m.insert(k.clone(), serde_json::from_str(v).unwrap_or(Value::Null));
                    }
                    out.push(Value::Object(m));
                }
                "overlay" => {
                    let reported = detail("node").and_then(|v| v.as_u64()).map(|n| NodeId(n as u32));
                    let drawable = match detail("literal") {
                        Some(Value::String(s)) => serde_json::from_str(&s).unwrap_or(Value::Null),
                        Some(v) => v,
                        None => reported.or(e.node).map(|n| self.drawable(n)).unwrap_or(Value::Null),
                    };
                    out.push(json!({ "t": t, "kind": "overlay", "state": e.event, "drawable": drawable }));
                }
                _ => {}
            }
        }
        out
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
            "script": self.script,
            "trace": self.trace,
        })
    }

    pub fn write_document(&self, out: &Path) -> std::io::Result<()> {
        let stem = out.file_stem().and_then(|s| s.to_str()).unwrap_or("song-select");
        std::fs::write(out, serde_json::to_string(&self.document(stem)).expect("serialise"))
    }
}

/// A JSON number the way the oracle's writer prints it: whole values as integers.
fn num(v: f64) -> Value {
    if v.fract() == 0.0 && v.abs() < 1e15 {
        json!(v as i64)
    } else {
        json!(v)
    }
}
