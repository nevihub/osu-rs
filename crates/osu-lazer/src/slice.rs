//! The pause-menu slice (docs/LAZER-PORT.md step 3): lazer's `PauseOverlay` of a paused play, inside the part of lazer's game
//! hierarchy that matters to it, driven by the oracle's input script on a stepped clock. It produces the three things the checks
//! compare with the oracle's `pause-menu` capture (`reference/golden/ui/events/pause-events.json`): the tree dump of the overlay at the
//! snapshot times, the event trace, and the scene to draw (`PauseSlice::tree`).
//!
//! The environment (what the oracle's test host and `Player` provide around the overlay) is built to the same type names and order:
//!
//! ```text
//! root                                        (the window)
//! SizeableAlwaysInputContainer                (osu.Game ScalingContainer)
//! └ ScalingDrawSizePreservingFillContainer
//!   └ Container                               (DrawSizePreservingFillContainer.content: scale = max(w/1366, h/768))
//!     ├ GlobalActionContainer                 (KeyBindingContainer<GlobalAction>)
//!     │ └ Player                              (scale 0.7 -> 1, alpha 0 -> 1: Player.OnEntering)
//!     │   └ GameplayClockContainer            (FadeInFromZero 750 OutQuint)
//!     │     └ FailAnimationContainer
//!     │       ├ SizeableAlwaysInputContainer > ScalingDrawSizePreservingFillContainer > Container > DrawableOsuRuleset
//!     │       └ Container > Container > PauseOverlay
//!     └ MenuCursorContainer                   (after the content: the input queue reaches it first)
//! ```
//!
//! lazer: osu.Game/Screens/Play/Player.cs Player.OnEntering / Pause, osu.Game/Graphics/Containers/ScalingContainer.cs
//! lazer: osu-framework Graphics/Containers/DrawSizePreservingFillContainer.cs
//!
//! Scripted environment, from the golden and not computed: the overlay's `LoadComplete` happens at 252 ms (`OVERLAY_LOADED_AT`: the
//! oracle's async load of the overlay finishes then) and the HUD's `ArgonSongProgress` reports its own `overlay visible` at that moment.
//! The framework's shared `RNG` stream is the same as the oracle's (a .NET `Random(20261204)`), so the draws of everything else in the play
//! must be there too: the cursor smoke takes 10 numbers before anything (`SMOKE_DRAWS`) and the `SkipOverlay` button's `TrianglesV2` resets
//! 4 ms after the overlay's (`SKIP_LOADED_AT`) and keeps drawing as its triangle leaves; found with the oracle's `ORACLE_RNG_LOG`.
//! `shortcut:` the framework's `LoadState` / `IsAlive` bookkeeping is modelled for the overlay only (`update_loading`), from the rule
//! "a node completes loading when its parent is updated while present"; the nodes added after their parent had loaded start not alive.

use crate::actions::{global_action_bindings, GlobalAction};
use crate::cursor::add_menu_cursor;
use crate::overlay::{add_pause_overlay, GameplayMenuOverlay, MenuActions, PlayInfo};
use crate::report::{Pending, Reporter};
use crate::rng;
use osu_render::FontStore;
use osu_ui::*;
use serde_json::{json, Map, Value};
use std::cell::{Cell, RefCell};
use std::collections::HashSet;
use std::path::Path;
use std::rc::Rc;

/// When the overlay finishes loading in the oracle's run (`pause-events.json`: the first `overlay visible` entry).
pub const OVERLAY_LOADED_AT: f64 = 252.0;

/// The frame step of the capture (`step_ms`).
pub const STEP_MS: f64 = 4.0;

/// Numbers the player's load takes from the framework's `RNG` before the overlay's first triangles (`DefaultSmokeSegment..ctor`, 10 draws).
const SMOKE_DRAWS: usize = 10;

/// When the `SkipOverlay`'s button loads in the oracle's run: its `TrianglesV2` resets (4 draws) in the frame after the overlay's.
const SKIP_LOADED_AT: f64 = OVERLAY_LOADED_AT + STEP_MS;

/// osu.Game's `ScalingContainer` target size.
const TARGET_DRAW_SIZE: Vec2 = v2(1366.0, 768.0);

/// What to run.
pub struct SliceConfig {
    pub width: u32,
    pub height: u32,
    /// The oracle's input script (`tools/lazer-oracle/scripts/pause-events.json`).
    pub script: Value,
    /// The snapshot times (ms).
    pub snapshot_times: Vec<f64>,
    /// `.assets/lazer`: the Torus fonts.
    pub assets: std::path::PathBuf,
}

/// The tree dump of the overlay at one time.
pub struct Snapshot {
    pub time: f64,
    pub lines: Vec<String>,
}

/// The `Player` hierarchy around a `PauseOverlay`, run on the stepped clock.
pub struct PauseSlice {
    pub tree: Tree,
    input: InputManager,
    overlay: GameplayMenuOverlay,
    pending: Rc<RefCell<Pending>>,
    sink: Rc<RefCell<Vec<TraceEvent>>>,
    paused: Rc<Cell<bool>>,
    script: Vec<Value>,
    script_done: usize,
    /// The trace so far, in the oracle's JSON shape.
    pub trace: Vec<Value>,
    /// `(time, rng draw count)` at the end of every frame that drew numbers (a diagnostic for the oracle's RNG sequence).
    pub rng_log: Vec<(f64, u64)>,
    pub snapshots: Vec<Snapshot>,
    snapshot_times: Vec<f64>,
    overlay_loaded: bool,
    /// The player's content container, where the scripted `SkipOverlay` triangles go.
    fail: NodeId,
    skip_added: bool,
    loaded: Vec<bool>,
    late: HashSet<u32>,
    last_probes: (Option<i32>, Option<bool>),
    width: u32,
    height: u32,
    time: f64,
}

fn container(tree: &mut Tree, parent: NodeId, type_name: &'static str) -> NodeId {
    let n = tree.add(parent, Kind::Container);
    tree.set_type_name(n, type_name);
    tree.set_relative_size_axes(n, Axes::BOTH);
    tree.set_width(n, 1.0);
    tree.set_height(n, 1.0);
    n
}

/// `DrawSizePreservingFillContainer` (Maximum strategy, as osu.Game's `ScalingContainer` uses it): returns the node children go to.
fn scaling_content(tree: &mut Tree, parent: NodeId, screen: Vec2, always_input: bool) -> NodeId {
    let sizeable = container(tree, parent, "SizeableAlwaysInputContainer");
    if always_input {
        tree.set_input(sizeable, InputProps { receive_positional_everywhere: true, ..InputProps::DEFAULT });
    }
    let scaling = container(tree, sizeable, "ScalingDrawSizePreservingFillContainer");
    let content = container(tree, scaling, "Container");
    let ratio = v2(screen.x / TARGET_DRAW_SIZE.x, screen.y / TARGET_DRAW_SIZE.y);
    let scale = ratio.x.max(ratio.y);
    tree.set_scale(content, v2(scale, scale));
    let inv = if scale == 0.0 { 0.0 } else { 1.0 / scale };
    tree.set_width(content, inv);
    tree.set_height(content, inv);
    content
}

impl PauseSlice {
    pub fn new(cfg: SliceConfig) -> PauseSlice {
        let screen = v2(cfg.width as f32, cfg.height as f32);
        rng::reseed(rng::ORACLE_SEED);
        // the player's load draws ten numbers before anything of the slice (the cursor smoke's `DefaultSmokeSegment` constructors; seen with the oracle's
        // `ORACLE_RNG_LOG`), and lazer's other drawables of the play are not ported
        for _ in 0..SMOKE_DRAWS {
            rng::next_single();
        }

        let mut fonts = FontStore::new(100.0);
        for w in ["Regular", "Light", "SemiBold", "Bold"] {
            fonts.add_font_files(&cfg.assets, &format!("Fonts.Torus.Torus-{w}")).expect("lazer fonts in .assets/lazer");
            fonts.add_font_files(&cfg.assets, &format!("Fonts.Torus_Alternate.Torus-Alternate-{w}")).expect("lazer fonts in .assets/lazer");
        }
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

        // the game's scaling container, the key bindings, the play
        let content = scaling_content(&mut tree, root, screen, true);
        let global = container(&mut tree, content, "GlobalActionContainer");
        tree.set_key_bindings(global, Some(global_action_bindings()));
        tree.set_input(global, InputProps { handle_positional_input: true, handle_non_positional_input: true, ..InputProps::DEFAULT });

        let player = container(&mut tree, global, "Player");
        tree.set_anchor(player, Anchor::CENTRE);
        tree.set_origin(player, Anchor::CENTRE);
        let gcc = container(&mut tree, player, "GameplayClockContainer");
        let fail = container(&mut tree, gcc, "FailAnimationContainer");

        // Player.OnEntering: `this.ScaleTo(0.7f).ScaleTo(1, 750, OutQuint)`, `Delay(250).FadeIn(250)`; the clock container fades in
        tree.set_alpha(player, 0.0);
        let s = tree.apply_op(player, Op::ScaleTo { scale: v2(0.7, 0.7), duration: 0.0, easing: Easing::None });
        tree.seq_append_op(s, Op::ScaleTo { scale: v2(1.0, 1.0), duration: 750.0, easing: Easing::OutQuint });
        let s = tree.delay(player, 250.0);
        tree.seq_append_op(s, Op::FadeIn { duration: 250.0, easing: Easing::None });
        tree.apply_op(gcc, Op::FadeInFromZero { duration: 750.0, easing: Easing::OutQuint });

        // the ruleset: it takes the hover while the play runs (`DrawableOsuRuleset` is the first drawable under the cursor)
        let paused = Rc::new(Cell::new(true));
        let gameplay_content = scaling_content(&mut tree, fail, screen, true);
        let ruleset = container(&mut tree, gameplay_content, "DrawableOsuRuleset");
        tree.set_input(ruleset, InputProps { handle_positional_input: true, ..InputProps::DEFAULT });
        {
            let paused = paused.clone();
            input.set_handler(ruleset, Box::new(move |_, _, ev| matches!(ev.kind, EventKind::Hover) && !paused.get()));
        }

        // the overlay
        let oc1 = container(&mut tree, fail, "Container");
        let oc2 = container(&mut tree, oc1, "Container");
        let pending: Rc<RefCell<Pending>> = Rc::default();
        let resume = {
            let paused = paused.clone();
            Box::new(move |_: &mut Tree, _: &mut dyn Reporter| paused.set(false)) as crate::overlay::MenuAction
        };
        let overlay = add_pause_overlay(
            &mut tree,
            &mut input,
            oc2,
            MenuActions { on_resume: Some(resume), on_retry: Some(Box::new(|_, _| {})), on_quit: Some(Box::new(|_, _| {})), footer_icon: None },
            Rc::default(),
            || PlayInfo { progress: Some(0), accuracy: Some(1.0) },
        );
        // Player.Pause(): the overlay is shown before it has loaded
        overlay.show(&mut tree, &mut *pending.borrow_mut());

        // GlobalCursorDisplay: the cursor after the content
        add_menu_cursor(&mut tree, &mut input, content);

        // the transforms above started at time 0
        tree.set_clock_time(ClockId(0), 0.0);
        tree.update();

        let mut late = HashSet::new();
        for (path, id) in paths(&tree, overlay.node()) {
            let parts: Vec<&str> = path.split('.').collect();
            // the sample under the SkinnableSound, the buttons, the children of the info text flow (added to loaded parents)
            let is_late = path == "0.0.0.0.0"
                || path == "0.0.0.0.0.0.0.0"
                || (parts.len() == 5 && path.starts_with("0.2.1.0."))
                || (parts.len() == 6 && path.starts_with("0.2.2.0.0."));
            if is_late {
                late.insert(id.0);
            }
        }

        PauseSlice {
            tree,
            input,
            overlay,
            pending,
            sink,
            paused,
            script: cfg.script["events"].as_array().cloned().unwrap_or_default(),
            script_done: 0,
            trace: Vec::new(),
            rng_log: vec![(0.0, rng::draw_count())],
            snapshots: Vec::new(),
            snapshot_times: cfg.snapshot_times,
            overlay_loaded: false,
            fail,
            skip_added: false,
            loaded: Vec::new(),
            late,
            last_probes: (None, None),
            width: cfg.width,
            height: cfg.height,
            time: 0.0,
        }
    }

    pub fn overlay(&self) -> &GameplayMenuOverlay {
        &self.overlay
    }

    pub fn size(&self) -> (u32, u32) {
        (self.width, self.height)
    }

    pub fn time(&self) -> f64 {
        self.time
    }

    /// Runs frames `0, step, 2 * step ... end` (inclusive).
    pub fn run(&mut self, end: f64) {
        let mut i = 0u64;
        loop {
            let t = i as f64 * STEP_MS;
            if t > end {
                break;
            }
            self.step(t);
            i += 1;
        }
    }

    /// One frame of the stepped clock at `t`: the script's input, the input manager, the scripted environment, the tree's update, then
    /// the probes (`UiGameTrace`'s per-frame order).
    pub fn step(&mut self, t: f64) {
        self.time = t;
        self.tree.set_clock_time(ClockId(0), t);

        // the script's inputs for this frame
        let mut inputs: Vec<Input> = Vec::new();
        let mut own: Vec<Value> = Vec::new();
        while self.script_done < self.script.len() && self.script[self.script_done]["t"].as_f64().unwrap_or(f64::MAX) <= t {
            let e = self.script[self.script_done].clone();
            self.script_done += 1;
            self.script_input(&e, t, &mut inputs, &mut own);
        }
        self.input.update(&mut self.tree, t, &inputs);

        // the scripted environment
        if !self.overlay_loaded && t >= OVERLAY_LOADED_AT {
            self.overlay_loaded = true;
            self.input.report(&self.tree, None, "overlay", "visible", &[("literal", json!({ "type": "ArgonSongProgress", "ancestors": ["DefaultSkinComponentsContainer", "HUDComponentsContainer", "HUDOverlay"] }).to_string())]);
            let mut p = Pending::default();
            self.overlay.load_complete(&mut self.tree, &mut p);
            self.pending.borrow_mut().0.extend(p.0);
        }
        if !self.skip_added && t >= SKIP_LOADED_AT {
            self.skip_added = true;
            self.add_skip_triangles();
        }
        self.flush_pending();

        self.tree.update();
        self.update_loading();

        // the trace of this frame
        let batch = std::mem::take(&mut *self.sink.borrow_mut());
        let mut entries = own;
        entries.extend(self.convert(batch));
        entries.extend(self.probes(t));
        self.trace.extend(entries);
        let draws = rng::draw_count();
        if self.rng_log.last().map(|l| l.1) != Some(draws) {
            self.rng_log.push((t, draws));
        }

        if self.snapshot_times.contains(&t) {
            let lines = self.dump();
            self.snapshots.push(Snapshot { time: t, lines });
        }
    }

    /// The `SkipOverlay`'s button: a 60 x 60 `TrianglesV2` under a faded container that is always present, so its triangles move and respawn
    /// (and draw numbers) while nothing shows. Only the numbers it takes from the shared `RNG` matter to the slice.
    ///
    /// lazer: osu.Game/Screens/Play/SkipOverlay.cs SkipOverlay.ButtonContainer.Button (the `TrianglesV2`)
    fn add_skip_triangles(&mut self) {
        let tree = &mut self.tree;
        let fade = tree.add(self.fail, Kind::Container);
        tree.set_type_name(fade, "FadeContainer");
        tree.set_size(fade, v2(60.0, 60.0));
        tree.set_alpha(fade, 0.0);
        tree.set_always_present(fade, true);
        let tri = tree.add(fade, Kind::Triangles);
        tree.set_relative_size_axes(tri, Axes::BOTH);
        tree.set_width(tri, 1.0);
        tree.set_height(tri, 1.0);
        tree.set_triangles_rng(tri, Box::new(rng::next_single));
    }

    fn flush_pending(&mut self) {
        let entries = std::mem::take(&mut self.pending.borrow_mut().0);
        for e in entries {
            let node = e.details.iter().find(|(k, _)| k == "node").and_then(|(_, v)| v.parse::<u32>().ok()).map(NodeId);
            let details: Vec<(&str, String)> = e.details.iter().filter(|(k, _)| k != "node").map(|(k, v)| (k.as_str(), v.clone())).collect();
            self.input.report(&self.tree, node, &e.kind, &e.event, &details);
        }
    }

    // ---- script ----

    fn script_input(&mut self, e: &Value, t: f64, inputs: &mut Vec<Input>, own: &mut Vec<Value>) {
        let script_t = e["t"].as_f64().unwrap_or(t);
        match e["type"].as_str().unwrap_or("") {
            "move" => {
                let (x, y) = if let Some(to) = e["to"].as_str() {
                    assert_eq!(to, "DialogButton", "only DialogButton targets are modelled");
                    let nth = e["nth"].as_u64().unwrap_or(0) as usize;
                    let node = self.overlay.buttons().button(nth).node();
                    let q = self.tree.screen_space_draw_quad(node);
                    let c = (q.tl + q.tr + q.br + q.bl) * 0.25;
                    (c.x, c.y)
                } else {
                    (e["x"].as_f64().unwrap_or(0.0) as f32, e["y"].as_f64().unwrap_or(0.0) as f32)
                };
                inputs.push(Input::MouseMove(v2(x, y)));
                own.push(json!({ "t": t, "kind": "input", "input": "move", "x": x as f64, "y": y as f64, "script_t": script_t }));
            }
            "key" => {
                let name = e["key"].as_str().expect("key name");
                let key = Key::parse(name);
                inputs.push(Input::Key(key, true));
                inputs.push(Input::Key(key, false));
                own.push(json!({ "t": t, "kind": "input", "input": "key", "key": name, "script_t": script_t }));
            }
            "click" => {
                let name = e["button"].as_str().unwrap_or("left");
                let mut chars = name.chars();
                let capitalised: String = chars.next().map(|c| c.to_ascii_uppercase().to_string() + chars.as_str()).unwrap_or_default();
                let b = MouseButton::parse(&capitalised);
                inputs.push(Input::MouseButton(b, true));
                inputs.push(Input::MouseButton(b, false));
                own.push(json!({ "t": t, "kind": "input", "input": "click", "button": b.name(), "script_t": script_t }));
            }
            other => panic!("unknown script event type {other}"),
        }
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

    /// `UiTrace.PathOf`: the path from the dumped root (the overlay), when the node is in its tree.
    fn path_of(&self, node: NodeId) -> Option<String> {
        let root = self.overlay.node();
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
                            let action = GlobalAction::from_id(detail("action").and_then(|v| v.as_u64()).unwrap_or(0) as u32);
                            let repeat = detail("repeat").and_then(|v| v.as_bool()).unwrap_or(false);
                            let more = batch[i..].iter().take_while(|n| n.event == "KeyBindingPress").any(|n| n.details.iter().any(|(k, v)| k == "action" && v == &action.id().to_string()));
                            if e.handled || !more {
                                let handled_by = if e.handled { e.node.map(|n| self.drawable(n)).unwrap_or(Value::Null) } else { Value::Null };
                                out.push(json!({ "t": t, "kind": "action", "container": "GlobalAction", "action": action.name(), "phase": "pressed", "repeat": repeat, "handled_by": handled_by }));
                            }
                            continue;
                        }
                        "KeyBindingRelease" => {
                            let action = GlobalAction::from_id(detail("action").and_then(|v| v.as_u64()).unwrap_or(0) as u32);
                            let first = i < 2 || batch[i - 2].event != "KeyBindingRelease" || batch[i - 2].details != e.details;
                            if first {
                                out.push(json!({ "t": t, "kind": "action", "container": "GlobalAction", "action": action.name(), "phase": "released" }));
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
                    // the reporter names the overlay in `node` (the handler that reports it may be another drawable)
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

    /// The probes of `UiGameTrace`: `selected_button` and `gameplay_paused`, written when first read and when they change.
    fn probes(&mut self, t: f64) -> Vec<Value> {
        let mut out = Vec::new();
        let selected = self.overlay.buttons().selected_index();
        if self.last_probes.0 != Some(selected) {
            self.last_probes.0 = Some(selected);
            out.push(json!({ "t": t, "kind": "probe", "name": "selected_button", "drawable": self.drawable(self.overlay.node()), "value": selected }));
        }
        let paused = self.paused.get();
        if self.last_probes.1 != Some(paused) {
            self.last_probes.1 = Some(paused);
            out.push(json!({ "t": t, "kind": "probe", "name": "gameplay_paused", "value": paused as i32 }));
        }
        out
    }

    // ---- loading ----

    fn is_loaded(&self, id: NodeId) -> bool {
        self.loaded.get(id.0 as usize).copied().unwrap_or(false)
    }

    fn set_loaded(&mut self, id: NodeId) {
        let i = id.0 as usize;
        if self.loaded.len() <= i {
            self.loaded.resize(i + 1, false);
        }
        self.loaded[i] = true;
    }

    /// A node completes loading in the update of its parent while the parent is present (`CompositeDrawable.UpdateSubTree`), and
    /// becomes alive then; the overlay itself completes loading at `OVERLAY_LOADED_AT`.
    fn update_loading(&mut self) {
        if !self.overlay_loaded {
            return;
        }
        let root = self.overlay.node();
        self.set_loaded(root);
        let mut stack = vec![root];
        while let Some(n) = stack.pop() {
            let present = self.tree.node(n).is_present();
            let children = self.tree.node(n).children.clone();
            for c in children {
                if present && self.is_loaded(n) {
                    self.set_loaded(c);
                }
                stack.push(c);
            }
        }
    }

    /// The overlay's tree as the oracle's dump lines.
    pub fn dump(&self) -> Vec<String> {
        let state = |id: NodeId| {
            let loaded = self.is_loaded(id);
            (if loaded { "Loaded" } else { "Ready" }, loaded || !self.late.contains(&id.0))
        };
        let mut lines = Vec::new();
        osu_ui::dump::dump_node(&self.tree, self.overlay.node(), &state, &mut lines);
        lines
    }

    /// The output document in the oracle's `ui-tree` shape (`reference/golden/SCHEMA.md`); `png_stem` names the snapshot pictures
    /// (`{png_stem}.t{time}.png`).
    pub fn document(&self, png_stem: &str, script_name: &str) -> Value {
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
            "target": "pause-menu",
            "size": [self.width, self.height],
            "step_ms": STEP_MS,
            "map_md5": "b69150e0875bcee5b20034483b3dd7fd",
            "skin": "argon",
            "root": "PauseOverlay on osu-ui (osu-lazer slice)",
            "renderer": "osu-render/wgpu",
            "trace_version": 1,
            "input_script": script_name,
            "snapshots": snapshots,
            "script": self.script,
            "trace": self.trace,
        })
    }

    /// Writes the document to `out` (JSON).
    pub fn write_document(&self, out: &Path) -> std::io::Result<()> {
        let stem = out.file_stem().and_then(|s| s.to_str()).unwrap_or("slice");
        let script = "pause-events.json";
        std::fs::write(out, serde_json::to_string(&self.document(stem, script)).expect("serialise"))
    }
}

/// `(path, node)` of every node under `root`, pre-order, as the dump numbers them.
pub fn paths(tree: &Tree, root: NodeId) -> Vec<(String, NodeId)> {
    fn walk(tree: &Tree, id: NodeId, path: String, out: &mut Vec<(String, NodeId)>) {
        out.push((path.clone(), id));
        for (i, c) in tree.node(id).children.iter().enumerate() {
            walk(tree, *c, format!("{path}.{i}"), out);
        }
    }
    let mut out = Vec::new();
    walk(tree, root, "0".to_string(), &mut out);
    out
}
