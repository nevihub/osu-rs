//! A headless run of the toolbar on a stepped clock, in the oracle's dump shape (the `toolbar` target of `tools/lazer-oracle`: lazer's Toolbar placed as
//! `OsuGame` places it, over the main menu, with the settings panel). Only the toolbar's own subtree is dumped; the offset and the dim of the screen
//! behind the settings panel are read from [`ScreenFx`].
//!
//! lazer: osu.Game/Overlays/Toolbar/Toolbar.cs; tools/lazer-oracle/UiToolbarLayout.cs, UiTreeCommand.cs (`toolbar`)

use crate::dialog_slice::script_input;
use crate::hover::LastHoverPlayback;
use crate::main_menu::events::load_fonts;
use crate::rng;
use crate::screen_fx::ScreenFx;
use crate::song_select::host::{scaling_content, set_scaling, ui_scale};
use crate::toolbar::{ClockDisplayMode, TimeOfDay, Toolbar, ToolbarEvent, ToolbarGlyphs, ToolbarOptions};
use osu_ui::*;
use serde_json::{json, Value};
use std::path::{Path, PathBuf};

pub use crate::slice::STEP_MS;

/// `SettingsPanel.WIDTH` (`PANEL_WIDTH` 400 + the sidebar's 170)
pub const SETTINGS_WIDTH: f32 = 570.0;

pub struct Snapshot {
    pub time: f64,
    pub lines: Vec<String>,
    /// `(screen offset in window pixels, screen grey level)`
    pub screen: (f32, f32),
}

pub struct SliceConfig {
    pub width: u32,
    pub height: u32,
    pub snapshot_times: Vec<f64>,
    pub assets: PathBuf,
    pub script: Value,
    /// The game clock when the run's t = 0 happens (the oracle's host clock, a multiple of 4000 ms).
    pub clock_at_zero: f64,
    pub grey_offline: bool,
    /// `OsuSetting.Prefer24HourTime`.
    pub prefer_24_hour: bool,
}

pub struct ToolbarSlice {
    pub tree: Tree,
    pub input: InputManager,
    pub toolbar: Toolbar,
    pub fx: ScreenFx,
    pub snapshots: Vec<Snapshot>,
    snapshot_times: Vec<f64>,
    script: Vec<Value>,
    script_done: usize,
    width: u32,
    height: u32,
    scale: f32,
    clock_at_zero: f64,
    settings_open: bool,
    last_t: f64,
    started: bool,
}

/// The oracle's pinned time of day: 2026-12-04 15:42:17 plus the whole seconds of the game clock.
pub fn pinned_time(game_ms: f64) -> TimeOfDay {
    let secs = 15 * 3600 + 42 * 60 + 17 + (game_ms / 1000.0) as u32;
    TimeOfDay { hour: secs / 3600 % 24, minute: secs / 60 % 60, second: secs % 60 }
}

impl ToolbarSlice {
    pub fn new(cfg: SliceConfig) -> ToolbarSlice {
        let size = v2(cfg.width as f32, cfg.height as f32);
        rng::reseed(rng::ORACLE_SEED);
        let mut tree = Tree::new();
        tree.set_fonts(load_fonts(&cfg.assets));
        let mut input = InputManager::new();
        let root = tree.root();
        tree.set_size(root, size);
        let content = scaling_content(&mut tree, root);
        set_scaling(&mut tree, content, size);
        let toolbar = Toolbar::new(
            &mut tree,
            &mut input,
            content,
            ToolbarOptions { glyphs: ToolbarGlyphs::load(&cfg.assets), playback: LastHoverPlayback::default(), grey_offline: cfg.grey_offline, prefer_24_hour: cfg.prefer_24_hour, display_mode: ClockDisplayMode::Full, show_hotkeys: true },
        );
        ToolbarSlice {
            tree,
            input,
            toolbar,
            fx: ScreenFx::default(),
            snapshots: Vec::new(),
            snapshot_times: cfg.snapshot_times,
            script: cfg.script["events"].as_array().cloned().unwrap_or_default(),
            script_done: 0,
            width: cfg.width,
            height: cfg.height,
            scale: ui_scale(size),
            clock_at_zero: cfg.clock_at_zero,
            settings_open: false,
            last_t: -3000.0,
            started: false,
        }
    }

    /// Runs the settle frames before t = 0 (the toolbar slides in with the pointer at (0, 0), as the oracle's does), then frames `0 ... end`.
    pub fn run(&mut self, end: f64) {
        let mut t = -3000.0;
        while t < 0.0 {
            self.step(t);
            t += STEP_MS;
        }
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

    /// The oracle's `move` with `"to"`: the centre of the nth present drawable of that class.
    fn find_centre(&self, class: &str, nth: usize) -> Vec2 {
        let mut found = Vec::new();
        let mut stack = vec![self.tree.root()];
        while let Some(n) = stack.pop() {
            let node = self.tree.node(n);
            if node.type_name == Some(class) && node.is_present() {
                found.push(n);
            }
            stack.extend(node.children.iter().rev().copied());
        }
        let n = *found.get(nth).unwrap_or_else(|| panic!("no present {class} number {nth}"));
        let q = self.tree.screen_space_draw_quad(n);
        v2((q.tl.x + q.br.x) / 2.0, (q.tl.y + q.br.y) / 2.0)
    }

    pub fn step(&mut self, t: f64) {
        self.tree.set_clock_time(ClockId(0), t);
        let mut inputs: Vec<Input> = Vec::new();
        if !self.started {
            self.started = true;
            self.tree.update();
            self.toolbar.show(&mut self.tree);
            // the oracle's mouse is at (0, 0)
            inputs.push(Input::MouseMove(v2(0.0, 0.0)));
        }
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
        for e in self.toolbar.take_events() {
            if e == ToolbarEvent::ToggleSettings {
                self.settings_open = !self.settings_open;
                self.toolbar.set_settings_open(&mut self.tree, self.settings_open);
                self.fx.set_open(t, self.settings_open);
            }
        }
        let game = self.clock_at_zero + t;
        self.toolbar.update(&mut self.tree, pinned_time(game), game);
        self.tree.update();
        let screen = self.fx.update(t, (t - self.last_t).max(0.0), SETTINGS_WIDTH);
        self.last_t = t;
        if self.snapshot_times.contains(&t) {
            self.tree.read_all();
            let lines = self.dump();
            self.snapshots.push(Snapshot { time: t, lines, screen: (screen.0 * self.scale, screen.1) });
        }
    }

    pub fn dump(&self) -> Vec<String> {
        let state = |id: NodeId| (self.tree.node(id).load_state.name(), self.tree.node(id).is_alive);
        let mut lines = Vec::new();
        osu_ui::dump::dump_node(&self.tree, self.toolbar.root, &state, &mut lines);
        // the oracle's `--only-present`
        let mut out = Vec::with_capacity(lines.len());
        let mut dropped: Option<String> = None;
        for l in lines {
            let v: Value = serde_json::from_str(&l).expect("dump line");
            let path = v["path"].as_str().unwrap_or("").to_string();
            if let Some(d) = &dropped {
                if path.starts_with(&format!("{d}.")) {
                    continue;
                }
                dropped = None;
            }
            if v["present"] == false {
                dropped = Some(path);
                continue;
            }
            out.push(l);
        }
        out
    }

    pub fn document(&self, target: &str) -> Value {
        let snapshots: Vec<Value> = self
            .snapshots
            .iter()
            .map(|s| {
                let nodes: Vec<Value> = s.lines.iter().map(|l| serde_json::from_str(l).expect("dump line")).collect();
                json!({ "time": s.time, "host_time": s.time, "node_count": nodes.len(), "nodes": nodes, "screen_offset_px": s.screen.0, "screen_grey": s.screen.1 })
            })
            .collect();
        json!({ "schema": 1, "lazer_version": "2026.1203.0", "target": target, "size": [self.width, self.height], "step_ms": STEP_MS, "skin": "argon", "root": "Toolbar on osu-ui (osu-lazer toolbar slice)", "snapshots": snapshots })
    }

    pub fn write_document(&self, out: &Path, target: &str) -> std::io::Result<()> {
        std::fs::write(out, serde_json::to_string(&self.document(target)).expect("serialise"))
    }
}
