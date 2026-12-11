//! A headless run of the settings panel on a stepped clock, in the oracle's dump shape (the `settings` target of `tools/lazer-oracle`,
//! which shows lazer's `SettingsPanel` with the same sections at t = 0, settled).
//!
//! lazer: osu.Game/Overlays/SettingsPanel.cs; tools/lazer-oracle/UiSettingsPanel.cs, UiTreeCommand.cs (`settings`)

use super::form::SettingsGlyphs;
use super::model::{KeyChoice, SettingsModel};
use super::panel::{PanelOptions, SettingsPanel};
use crate::dialog_slice::script_input;
use crate::hover::LastHoverPlayback;
use crate::main_menu::events::load_fonts;
use crate::rng;
use crate::song_select::host::{scaling_content, set_scaling};
use osu_ui::*;
use serde_json::Value;
use std::path::{Path, PathBuf};
use std::rc::Rc;

pub use crate::slice::STEP_MS;

pub use crate::slice_rig::Snapshot;

pub struct SliceConfig {
    pub width: u32,
    pub height: u32,
    pub snapshot_times: Vec<f64>,
    pub assets: PathBuf,
    /// `{"events": [{"t":..., "type": "move|click|key|key_down|key_up|section", ...}]}` or `Value::Null`
    pub script: Value,
}

/// The values the oracle's panel shows: `Audio.VolumeTrack` 0.8, `DimLevel` 0.5, `AudioOffset` 12, the frame limiter Unlimited.
/// The oracle host runs `OsuGameBase` without `OsuGame`'s 0.6 volume overrides, so its master and effect sliders stand at 1.0
/// (the model's own defaults are the game's 0.6; the app fills its settings' values over them).
pub fn oracle_model() -> Rc<SettingsModel> {
    let keys = (KeyChoice { scan: 0x2c, label: "Z".into() }, KeyChoice { scan: 0x2d, label: "X".into() });
    let m = Rc::new(SettingsModel::new(&["VSync", "2x refresh rate", "4x refresh rate", "8x refresh rate", "Basically unlimited"], &["Argon", "Argon Pro", "Triangles", "Classic", "Retro"], keys));
    m.frame_limit.set_default_index(1);
    m.frame_limit.set_silent(4);
    m.master.set_silent(1.0);
    m.master.set_default_value(1.0);
    m.effects.set_silent(1.0);
    m.effects.set_default_value(1.0);
    m.music.set_silent(0.8);
    m.dim.set_silent(0.5);
    m.offset.set_silent(12.0);
    m.raw_input.set_silent(true);
    m
}

pub struct SettingsSlice {
    pub tree: Tree,
    pub input: InputManager,
    pub panel: SettingsPanel,
    pub snapshots: Vec<Snapshot>,
    snapshot_times: Vec<f64>,
    script: Vec<Value>,
    script_done: usize,
    width: u32,
    height: u32,
    started: bool,
    last_t: f64,
}

impl SettingsSlice {
    pub fn new(cfg: SliceConfig, model: Rc<SettingsModel>) -> SettingsSlice {
        SettingsSlice::with_app_extras(cfg, model, false)
    }

    /// As [`SettingsSlice::new`], with osu-rs's own items (`app_extras`) too, as the app shows them.
    pub fn with_app_extras(cfg: SliceConfig, model: Rc<SettingsModel>, app_extras: bool) -> SettingsSlice {
        let size = v2(cfg.width as f32, cfg.height as f32);
        rng::reseed(rng::ORACLE_SEED);
        let mut tree = Tree::new();
        tree.set_fonts(load_fonts(&cfg.assets));
        let mut input = InputManager::new();
        let root = tree.root();
        tree.set_size(root, size);
        let content = scaling_content(&mut tree, root);
        set_scaling(&mut tree, content, size);
        let panel = SettingsPanel::new(
            &mut tree,
            &mut input,
            content,
            model,
            PanelOptions {
                glyphs: SettingsGlyphs::load(&cfg.assets),
                version: "1.0.0".into(),
                app_extras,
                playback: LastHoverPlayback::default(),
                shown: true,
            },
        );
        SettingsSlice {
            tree,
            input,
            panel,
            snapshots: Vec::new(),
            snapshot_times: cfg.snapshot_times,
            script: cfg.script["events"].as_array().cloned().unwrap_or_default(),
            script_done: 0,
            width: cfg.width,
            height: cfg.height,
            started: false,
            last_t: 0.0,
        }
    }

    /// Runs frames `0, step, 2 * step ... end` (inclusive).
    pub fn run(&mut self, end: f64) {
        crate::slice_rig::run_steps(end, |t| self.step(t));
    }

    pub fn step(&mut self, t: f64) {
        self.tree.set_clock_time(ClockId(0), t);
        if !self.started {
            self.started = true;
            self.tree.update();
            // the pointer is outside the panel, as the oracle's (no mouse) is
            self.input.update(&mut self.tree, t, &[Input::MouseMove(v2(-100.0, -100.0))]);
        }
        let mut inputs: Vec<Input> = Vec::new();
        for e in crate::slice_rig::drain_script(&self.script, &mut self.script_done, t, false) {
            if e["type"] == "section" {
                // the panel's own `ScrollTo(section)` (the sidebar button's action), without the animation
                let i = e["index"].as_u64().unwrap_or(0) as usize;
                self.tree.update();
                self.panel.update(&mut self.tree);
                self.tree.update();
                self.panel.scroll_to_section_now(&mut self.tree, i);
            } else {
                script_input(&e, &mut inputs);
            }
        }
        self.input.update(&mut self.tree, t, &inputs);
        self.panel.update(&mut self.tree);
        self.tree.update();
        self.panel.update_after_children(&mut self.tree, t - self.last_t);
        self.last_t = t;
        self.tree.update();
        if self.snapshot_times.contains(&t) {
            self.tree.read_all();
            let lines = self.dump();
            self.snapshots.push(Snapshot { time: t, lines });
        }
    }

    pub fn dump(&self) -> Vec<String> {
        let state = |id: NodeId| (self.tree.node(id).load_state.name(), self.tree.node(id).is_alive);
        let mut lines = Vec::new();
        osu_ui::dump::dump_node(&self.tree, self.panel.root, &state, &mut lines);
        // the oracle's `--only-present`: a node that is not present, and everything under it, is left out (the paths keep the original indices)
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
        crate::slice_rig::document(target, self.width, self.height, "SettingsPanel on osu-ui (osu-lazer settings slice)", crate::slice_rig::snapshots_json(&self.snapshots, None))
    }

    pub fn write_document(&self, out: &Path, target: &str) -> std::io::Result<()> {
        crate::slice_rig::write_document(out, self.document(target))
    }
}
