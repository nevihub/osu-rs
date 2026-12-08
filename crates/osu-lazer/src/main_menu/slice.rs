//! A headless run of the main menu on a stepped clock, in the oracle's dump shape, for the checks of `docs/LAZER-PORT.md`.
//!
//! The hierarchy above the screen is the one of the oracle's `main-menu` targets (a game content container, the key binding container
//! of `GlobalActionContainer`, a `DependencyProvidingContainer` holding the screen stack and the logo's container). The compare prunes the
//! oracle's dump to what this port has (`check/mm_subset.py`).
//!
//! lazer: osu.Game/Screens/Menu/MainMenu.cs (the screen); tools/lazer-oracle/UiTreeCommand.cs (the targets)

use super::beat::BeatSource;
use super::button::ButtonSystemState;
use super::button_system::MenuConfig;
use super::events::{load_fonts, Assets, MainMenuEvent};
use super::logo::OsuLogo;
use super::screen::{MainMenuScreen, ScreenConfig};
use crate::actions::{global_action_bindings, GlobalAction};
use crate::report::Pending;
use crate::rng;
use osu_ui::*;
use serde_json::{json, Map, Value};
use std::cell::RefCell;
use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::rc::Rc;

pub use crate::slice::STEP_MS;

/// osu.Game's `ScalingContainer` target size.
const TARGET_DRAW_SIZE: Vec2 = v2(1366.0, 768.0);

/// What the oracle dumps.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Target {
    /// `main-menu`: the screen as it starts (logo alone)
    Menu,
    /// `main-menu-top`: `Buttons.State = TopLevel` at t=0
    MenuTop,
    /// `main-menu-play`: `Buttons.State = Play` at t=0
    MenuPlay,
    /// `main-menu-logo`: the logo itself
    Logo,
    /// `main-menu-logo-top`
    LogoTop,
    /// `main-menu-vis`: `main-menu` with a fixed spectrum (`0.1 + 0.8 * ((i * 37 % 256) / 255)`) as the music's frequency bins; each
    /// snapshot carries the visualiser's bar amplitudes (`visualiser`)
    MenuVis,
}

impl Target {
    pub fn parse(s: &str) -> Option<Target> {
        Some(match s {
            "main-menu-vis" => Target::MenuVis,
            "main-menu" => Target::Menu,
            "main-menu-top" => Target::MenuTop,
            "main-menu-play" => Target::MenuPlay,
            "main-menu-logo" => Target::Logo,
            "main-menu-logo-top" => Target::LogoTop,
            _ => return None,
        })
    }

    pub fn name(self) -> &'static str {
        match self {
            Target::Menu => "main-menu",
            Target::MenuTop => "main-menu-top",
            Target::MenuPlay => "main-menu-play",
            Target::Logo => "main-menu-logo",
            Target::LogoTop => "main-menu-logo-top",
            Target::MenuVis => "main-menu-vis",
        }
    }

    fn start_state(self) -> Option<ButtonSystemState> {
        match self {
            Target::MenuTop | Target::LogoTop => Some(ButtonSystemState::TopLevel),
            Target::MenuPlay => Some(ButtonSystemState::Play),
            _ => None,
        }
    }

    fn dumps_logo(self) -> bool {
        matches!(self, Target::Logo | Target::LogoTop)
    }
}

pub struct SliceConfig {
    pub width: u32,
    pub height: u32,
    pub target: Target,
    pub snapshot_times: Vec<f64>,
    /// `.assets/lazer`
    pub assets: PathBuf,
    /// The oracle's input script (`tools/lazer-oracle/scripts/main-menu-events.json`); `Value::Null` for none.
    pub script: Value,
    /// grey out the buttons this client cannot serve (`MenuConfig::grey_unavailable`); the oracle checks run with `false`
    pub grey_unavailable: bool,
}

pub struct Snapshot {
    pub time: f64,
    pub lines: Vec<String>,
    /// the logo visualiser's bar amplitudes at the snapshot (the oracle's `visualiser` of `main-menu-vis`)
    pub visualiser: Vec<f32>,
}

pub struct MainMenuSlice {
    pub tree: Tree,
    pub input: InputManager,
    pub screen: MainMenuScreen,
    pub logo: OsuLogo,
    /// `DependencyProvidingContainer`: where `nth_of_type` searches
    scene: NodeId,
    target: Target,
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
    /// every event the screen gave the app, with its time
    pub events: Vec<(f64, MainMenuEvent)>,
    handled_actions: RefCell<HashSet<u32>>,
    loaded: Vec<bool>,
    /// the logo had scheduled tasks when the frame began, so `UpdateSubTree` reached its children (`IsPresent => base.IsPresent || HasPendingTasks`)
    logo_forced: bool,
    started: bool,
    pending: Pending,
}

fn container(tree: &mut Tree, parent: NodeId, type_name: &'static str) -> NodeId {
    let n = tree.add(parent, Kind::Container);
    tree.set_type_name(n, type_name);
    tree.set_relative_size_axes(n, Axes::BOTH);
    tree.set_width(n, 1.0);
    tree.set_height(n, 1.0);
    n
}

impl MainMenuSlice {
    pub fn new(cfg: SliceConfig) -> MainMenuSlice {
        let screen_size = v2(cfg.width as f32, cfg.height as f32);
        rng::reseed(rng::ORACLE_SEED);
        let mut tree = Tree::new();
        tree.set_fonts(load_fonts(&cfg.assets));
        let mut input = InputManager::new();
        input.trace_binding_containers = true;
        let sink: Rc<RefCell<Vec<TraceEvent>>> = Rc::default();
        {
            let sink = sink.clone();
            input.set_sink(move |t| sink.borrow_mut().push(t.clone()));
        }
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
        let game = container(&mut tree, global, "Container");
        let scene = container(&mut tree, game, "DependencyProvidingContainer");
        let stack = container(&mut tree, scene, "OsuScreenStack");
        let logo_container = container(&mut tree, scene, "Container");

        let mut assets = Assets::load(&cfg.assets);
        let out = super::events::Outbox::default();
        let logo = OsuLogo::new(&mut tree, &mut input, logo_container, &mut assets, &out);
        let config = ScreenConfig { menu: MenuConfig { grey_unavailable: cfg.grey_unavailable }, has_dialog_overlay: false, hold_activation_delay: 200.0, idle_timeout: None };
        let screen = MainMenuScreen::build(&mut tree, &mut input, stack, logo.clone(), &mut assets, &out, config);
        // the screen's `load` and `OnEntering` run before the first frame (the oracle's clock is frozen at 0)
        screen.enter(&mut tree, 0.0);

        MainMenuSlice {
            tree,
            input,
            screen,
            logo,
            scene,
            target: cfg.target,
            snapshots: Vec::new(),
            sink,
            script: cfg.script["events"].as_array().cloned().unwrap_or_default(),
            script_done: 0,
            trace: Vec::new(),
            events: Vec::new(),
            handled_actions: RefCell::default(),
            snapshot_times: cfg.snapshot_times,
            width: cfg.width,
            height: cfg.height,
            time: 0.0,
            last_time: None,
            loaded: Vec::new(),
            logo_forced: false,
            started: false,
            pending: Pending::default(),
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

    fn dump_root(&self) -> NodeId {
        if self.target.dumps_logo() {
            self.logo.node()
        } else {
            self.screen.node()
        }
    }

    /// One frame of the stepped clock at `t`.
    pub fn step(&mut self, t: f64) {
        self.time = t;
        let dt = self.last_time.map(|l| t - l).unwrap_or(0.0);
        self.last_time = Some(t);
        self.tree.set_clock_time(ClockId(0), t);
        let mut entries: Vec<Value> = Vec::new();
        let first_frame = !self.started;
        let mut src = BeatSource::default();
        if self.target == Target::MenuVis {
            // the oracle's `FixedAmplitudes`
            src.frequency_amplitudes = (0..256).map(|i| 0.1_f32 + 0.8_f32 * (((i * 37) % 256) as f32 / 255.0_f32)).collect();
        }
        if !self.started {
            self.started = true;
            // the oracle's frames before time 0 (clock frozen): the logo is present while `LogoArriving` is scheduled on it, and runs it
            self.logo_forced = self.logo.has_pending();
            let mut pre = Pending::default();
            self.screen.preroll(&mut self.tree, &src, &mut pre, t);
            self.tree.update();
            // the oracle's trace starts with the state the button system is in
            self.input.report(&self.tree, Some(self.screen.buttons().node()), "state", "button_system", &[("value", "\"Initial\"".to_string())]);
            if let Some(s) = self.target.start_state() {
                // `onStart`: `Buttons.State = ...` at t=0
                let mut p = Pending::default();
                self.screen.buttons().set_state(&mut self.tree, &mut p, s);
                self.pending.0.extend(p.0);
            }
        }
        if !first_frame {
            self.logo_forced = self.logo.has_pending();
        }
        // the script's inputs for this frame
        let mut inputs: Vec<Input> = Vec::new();
        // the oracle's first frame (time 0) runs before its script starts: an input of script time 0 happens one step later
        while t > 0.0 && self.script_done < self.script.len() && self.script[self.script_done]["t"].as_f64().unwrap_or(f64::MAX) <= t {
            let e = self.script[self.script_done].clone();
            self.script_done += 1;
            self.script_input(&e, t, &mut inputs, &mut entries);
        }
        self.screen.begin_frame(t);
        if first_frame {
            // the pointer starts at the origin: the hover that causes happened before the oracle's trace began
            let kept = self.sink.borrow().len();
            inputs.push(Input::MouseMove(v2(0.0, 0.0)));
            self.input.update(&mut self.tree, t, &inputs);
            self.sink.borrow_mut().truncate(kept);
        } else {
            self.input.update(&mut self.tree, t, &inputs);
        }
        let mouse = Some(self.input.state.mouse_position);
        let mut p = std::mem::take(&mut self.pending);
        self.screen.update(&mut self.tree, &src, &mut p, mouse, t, dt);
        // the progress of the hold overlay, then what the screen reported outside any handler
        for v in self.screen.hold().take_values() {
            self.input.report(&self.tree, Some(self.screen.hold().node()), "probe", "hold_progress", &[("value", v.to_string())]);
        }
        let buttons_node = self.screen.buttons().node();
        for e in p.0.drain(..) {
            let details: Vec<(&str, String)> = e.details.iter().map(|(k, v)| (k.as_str(), v.clone())).collect();
            let node = if e.kind == "state" { Some(buttons_node) } else { None };
            self.input.report(&self.tree, node, &e.kind, &e.event, &details);
        }
        for e in self.screen.take_events() {
            if matches!(e, MainMenuEvent::ExitStarted) {
                self.input.report(&self.tree, None, "screen", "exit", &[("screen", "\"MainMenu\"".to_string()), ("to", "\"none\"".to_string())]);
            }
            self.events.push((t, e));
        }
        if self.screen.take_exit_from_button() {
            // lazer's click handler runs `this.Exit()` and so `State = Exit` inside the input pass; the hover update that follows it in the
            // same frame sees the button system no longer taking positional input
            self.input.update(&mut self.tree, t, &[]);
        }
        self.tree.update();
        if self.screen.update_after_children(&mut self.tree, t) {
            // lazer updates the logo's container after the screen stack: the logo's new position is laid out in the same frame
            self.tree.update();
        }
        self.screen.finish_frame(&mut self.tree);
        self.update_loading();
        // the trace of this frame
        let batch = std::mem::take(&mut *self.sink.borrow_mut());
        entries.extend(self.convert(batch));
        self.trace.extend(entries);
        if self.snapshot_times.contains(&t) {
            // the dump reads every node's `Size`: the auto sizes of the nodes the update did not reach are computed by that
            self.tree.read_all();
            let lines = self.dump();
            self.snapshots.push(Snapshot { time: t, lines, visualiser: self.logo.bars() });
        }
    }

    /// Marks the nodes whose parents were all present this frame as loaded (`Drawable.UpdateSubTree` reaches them and runs `LoadComplete`).
    fn update_loading(&mut self) {
        let mut stack = vec![self.screen.node(), self.logo.node()];
        while let Some(n) = stack.pop() {
            let i = n.0 as usize;
            if self.loaded.len() <= i {
                self.loaded.resize(i + 1, false);
            }
            self.loaded[i] = true;
            let node = self.tree.node(n);
            if node.is_present() || (n == self.logo.node() && self.logo_forced) {
                stack.extend(node.children.iter().copied());
            }
        }
    }

    /// The dumped tree as the oracle's dump lines.
    ///
    /// A node whose parent was never present stays `Ready` (`Drawable.UpdateSubTree` never reaches it).
    pub fn dump(&self) -> Vec<String> {
        let state = |id: NodeId| (if self.loaded.get(id.0 as usize).copied().unwrap_or(false) { "Loaded" } else { "Ready" }, self.tree.node(id).is_alive);
        let mut lines = Vec::new();
        osu_ui::dump::dump_node(&self.tree, self.dump_root(), &state, &mut lines);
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
                    (c.x, c.y)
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
            "key" | "key_down" | "key_up" => {
                let kind = e["type"].as_str().unwrap_or("key");
                let name = e["key"].as_str().expect("key name");
                let key = Key::parse(name);
                if kind != "key_up" {
                    inputs.push(Input::Key(key, true));
                }
                if kind != "key_down" {
                    inputs.push(Input::Key(key, false));
                }
                own.push(json!({ "t": t, "kind": "input", "input": kind, "key": name, "script_t": num(script_t) }));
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
            other => panic!("unknown script event type {other}"),
        }
    }

    /// The `nth` present drawable of the class `type_name` under the scene, in tree order.
    fn nth_of_type(&self, type_name: &str, nth: usize) -> Option<NodeId> {
        let mut found = Vec::new();
        let mut stack = vec![self.scene];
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
        let root = self.screen.node();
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
        // the oracle records an `action pressed` once the handlers of the press ran (so after the samples and state changes they made), and
        // an `action released` after the probes of the frame
        let mut pending_press: Option<Value> = None;
        let mut pending_release: Option<Value> = None;
        let mut i = 0;
        while i < batch.len() {
            let e = &batch[i];
            i += 1;
            if e.kind == "event" {
                out.extend(pending_press.take());
            }
            if e.kind != "probe" && e.event != "KeyBindingRelease" {
                out.extend(pending_release.take());
            }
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
                                pending_press = Some(json!({ "t": t, "kind": "action", "container": "GlobalAction", "action": action_name(id), "phase": "pressed", "repeat": repeat, "handled_by": handled_by }));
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
                                pending_release = Some(json!({ "t": t, "kind": "action", "container": "GlobalAction", "action": action_name(id), "phase": "released" }));
                            }
                            continue;
                        }
                        _ => continue,
                    };
                    let node = match e.node {
                        Some(n) => n,
                        None => continue,
                    };
                    let in_tree = self.in_dump_tree(node);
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
                    // the oracle keeps overlay changes of the drawables of the dumped tree only (the banner is not under the logo)
                    if self.target.dumps_logo() {
                        continue;
                    }
                    let drawable = match detail("literal") {
                        Some(Value::String(s)) => serde_json::from_str(&s).unwrap_or(Value::Null),
                        Some(v) => v,
                        None => e.node.map(|n| self.drawable(n)).unwrap_or(Value::Null),
                    };
                    out.push(json!({ "t": t, "kind": "overlay", "state": e.event, "drawable": drawable }));
                }
                "state" => {
                    let node = self.screen.buttons().node();
                    out.push(json!({ "t": t, "kind": "state", "name": e.event, "drawable": self.drawable(node), "value": detail("value").unwrap_or(Value::Null) }));
                }
                "probe" => {
                    let node = e.node.unwrap_or_else(|| self.screen.hold().node());
                    out.push(json!({ "t": t, "kind": "probe", "name": e.event, "value": detail("value").unwrap_or(Value::Null), "drawable": self.drawable(node) }));
                }
                "screen" => {
                    out.push(json!({ "t": t, "kind": "screen", "change": e.event, "screen": detail("screen").unwrap_or(Value::Null), "to": detail("to").unwrap_or(Value::Null) }));
                }
                _ => {}
            }
        }
        out.extend(pending_press.take());
        out.extend(pending_release.take());
        out
    }

    /// Is the node under the dumped root (the screen, or the logo for the logo targets)? The oracle keeps the events a drawable did not take
    /// (`UiTrace.eventPostfix`) only for the drawables of the dumped tree.
    fn in_dump_tree(&self, node: NodeId) -> bool {
        let root = self.dump_root();
        let mut cur = Some(node);
        while let Some(n) = cur {
            if n == root {
                return true;
            }
            cur = self.tree.node(n).parent;
        }
        false
    }

    pub fn document(&self, png_stem: &str) -> Value {
        let snapshots: Vec<Value> = self
            .snapshots
            .iter()
            .map(|s| {
                let nodes: Vec<Value> = s.lines.iter().map(|l| serde_json::from_str(l).expect("dump line")).collect();
                let mut snap = json!({ "time": s.time, "host_time": s.time, "png": format!("{png_stem}.t{}.png", s.time), "node_count": nodes.len(), "nodes": nodes });
                if self.target == Target::MenuVis {
                    snap["visualiser"] = json!(s.visualiser);
                }
                snap
            })
            .collect();
        json!({
            "schema": 1,
            "lazer_version": "2026.1203.0",
            "target": self.target.name(),
            "size": [self.width, self.height],
            "step_ms": STEP_MS,
            "skin": "argon",
            "root": "MainMenu on osu-ui (osu-lazer main menu slice)",
            "renderer": "osu-render/wgpu",
            "trace_version": 1,
            "snapshots": snapshots,
            "script": self.script,
            "trace": self.trace,
        })
    }

    pub fn write_document(&self, out: &Path) -> std::io::Result<()> {
        let stem = out.file_stem().and_then(|s| s.to_str()).unwrap_or("main-menu");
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

fn action_name(id: u32) -> &'static str {
    GlobalAction::from_id(id).name()
}
