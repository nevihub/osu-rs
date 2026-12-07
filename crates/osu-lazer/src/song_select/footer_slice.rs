//! A headless run of the song select's footer (`ScreenFooter` with the mods, random and options buttons) on a stepped clock, in the oracle's
//! dump shape (the `song-select-footer` target of `tools/lazer-oracle`: a `ScreenStackFooter` over a `SoloSongSelect`, the dump rooted at
//! the `ScreenFooter`, on `linear.osu`, with the mods of `--mods` selected).
//!
//! lazer: tools/lazer-oracle/UiTreeCommand.cs (`song-select-footer`), osu.Game/Screens/Footer/ScreenStackFooter.cs

use super::footer::Footer;
use super::host::{scaling_content, set_scaling};
use super::screen::Env;
use super::theme::OverlayColourProvider;
use super::ui::*;
use crate::actions::global_action_bindings;
use crate::hover::LastHoverPlayback;
use crate::mod_select::footer::MapInfo;
use crate::mod_select::model::{Mod, ModDef, SettingKind, SettingValue};
use crate::rng;
use osu_ui::*;
use serde_json::{json, Value};
use std::path::{Path, PathBuf};

pub use crate::slice::STEP_MS;

/// `linear.osu`'s difficulty as the oracle's `BeatmapInfo` has it (the footer's multiplier reads it).
pub const ORACLE_MAP: MapInfo = MapInfo { stars: 0.0, bpm: 0.0, cs: 4.0, ar: 8.0, od: 5.0, hp: 6.0 };

pub struct Snapshot {
    pub time: f64,
    pub lines: Vec<String>,
}

pub struct SliceConfig {
    pub width: u32,
    pub height: u32,
    pub snapshot_times: Vec<f64>,
    pub assets: PathBuf,
    /// The oracle's `--mods` text: `HD+DT`, `DT:SpeedChange=1.25+HD`, `DA:CircleSize=6;ApproachRate=9`.
    pub mods: String,
    pub map: MapInfo,
}

pub struct FooterSlice {
    pub tree: Tree,
    pub input: InputManager,
    pub footer: Footer,
    pub snapshots: Vec<Snapshot>,
    snapshot_times: Vec<f64>,
    width: u32,
    height: u32,
    started: bool,
    time: f64,
}

/// The mods of the oracle's `--mods` text.
pub fn parse_mods(text: &str) -> Vec<Mod> {
    let mut out = Vec::new();
    for part in text.split(['+', ',']).map(str::trim).filter(|p| !p.is_empty()) {
        let (acronym, settings) = part.split_once(':').unwrap_or((part, ""));
        let acronym = acronym.to_uppercase();
        if acronym == "NM" {
            continue;
        }
        let def = ModDef::find(&acronym).unwrap_or_else(|| panic!("no mod {acronym}"));
        let mut m = Mod::new(def);
        for assignment in settings.split(';').filter(|a| !a.is_empty()) {
            let (property, value) = assignment.split_once('=').expect("property=value");
            let setting = def.settings.iter().find(|s| s.property == property).unwrap_or_else(|| panic!("{acronym} has no setting {property}"));
            let v = match setting.kind {
                SettingKind::Int { .. } => SettingValue::Int(value.parse().expect("int")),
                SettingKind::Float { .. } => SettingValue::Float(value.parse().expect("float")),
                SettingKind::Double { .. } => SettingValue::Double(value.parse().expect("double")),
                SettingKind::Bool { .. } => SettingValue::Bool(value.parse().expect("bool")),
                SettingKind::Difficulty => SettingValue::Difficulty(Some(value.parse().expect("difficulty"))),
                other => panic!("the slice cannot set {other:?}"),
            };
            m.set_setting(property, v);
        }
        out.push(m);
    }
    out
}

impl FooterSlice {
    pub fn new(cfg: SliceConfig) -> FooterSlice {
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
        let env = Env { glyphs: Glyphs::load(&cfg.assets), circulars: Circulars::default(), hover_playback: LastHoverPlayback::default(), provider: OverlayColourProvider::BLUE, mod_icons: Default::default() };
        let mut footer = Footer::build(&mut tree, &mut input, global, &env, &cfg.assets);
        footer.set_initial_mods(&parse_mods(&cfg.mods), cfg.map);
        FooterSlice { tree, input, footer, snapshots: Vec::new(), snapshot_times: cfg.snapshot_times, width: cfg.width, height: cfg.height, started: false, time: 0.0 }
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
        self.tree.set_clock_time(ClockId(0), t);
        if !self.started {
            self.started = true;
            self.tree.update();
            // the screen is pushed at t = 0: `ScreenStackFooter.footerContentChanged` shows the footer
            self.footer.show(&mut self.tree);
        }
        self.input.update(&mut self.tree, t, &[]);
        self.tree.update();
        self.footer.update(&mut self.tree);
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
        osu_ui::dump::dump_node(&self.tree, self.footer.root, &state, &mut lines);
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
            "root": "ScreenFooter of the song select on osu-ui (osu-lazer footer slice)",
            "snapshots": snapshots,
        })
    }

    pub fn write_document(&self, out: &Path, target: &str) -> std::io::Result<()> {
        std::fs::write(out, serde_json::to_string(&self.document(target)).expect("serialise"))
    }
}
