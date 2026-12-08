//! A headless run of the mod select overlay and its footer on a stepped clock, in the oracle's dump shape (the `mod-select` target of
//! `tools/lazer-oracle`: a `UserModSelectOverlay` shown at t = 0 over a `ScreenFooter`, on `linear.osu`).
//!
//! lazer: tools/lazer-oracle/UiTreeCommand.cs (`mod-select`), osu.Game/Screens/Footer/ScreenFooter.cs

use super::footer::{MapInfo, ModFooter};
use super::model::Mod;
use super::overlay::{ModSelect, ModSelectEnv, ModSelectEvent};
use super::parts::*;
use crate::actions::global_action_bindings;
use crate::dialog_slice::script_input;
use crate::hover::LastHoverPlayback;
use crate::report::Pending;
use crate::rng;
use crate::song_select::footer::{back_button, FooterEvent};
use crate::song_select::host::{scaling_content, set_scaling};
use crate::song_select::screen::Env as SongEnv;
use crate::song_select::theme::OverlayColourProvider;
use crate::song_select::ui::*;
use crate::text_edit::EditKey;
use osu_ui::*;
use serde_json::{json, Value};
use std::cell::RefCell;
use std::path::{Path, PathBuf};
use std::rc::Rc;

pub use crate::slice::STEP_MS;

/// `linear.osu`'s difficulty as the oracle's `BeatmapInfo` has it: no star rating and no BPM (the oracle's `BeatmapInfo` carries none).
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
    /// `{"events": [{"t":..., "type": "move|click|key|key_down|key_up", ...}]}` or `Value::Null`.
    pub script: Value,
    pub map: MapInfo,
}

/// The star rating of the map for the selected mods (`describe` text).
pub type StarsFor = Box<dyn Fn(&str) -> Option<f64>>;

pub struct ModSelectSlice {
    pub tree: Tree,
    pub input: InputManager,
    pub overlay: ModSelect,
    pub footer: ModFooter,
    pub map: MapInfo,
    /// The star rating of the map for the selected mods (the app's difficulty cache answers; a test gives a table), keyed by `describe(mods)`.
    /// The answer reaches the footer `star_delay` ms after a change of a mod's setting (`BeatmapDifficultyCache` waits 100 ms after a
    /// `ModSettingChangeTracker` event; a change of the list of mods is rated in the next frame).
    /// lazer: the mod select under an `OsuTooltipContainer` (the oracle's `ORACLE_MOD_TOOLTIPS=1`); `enable_tooltips` adds it
    pub tooltips: Option<crate::tooltip::OsuTooltipContainer>,
    pub stars_for: Option<StarsFor>,
    pub star_delay: f64,
    star_mods: String,
    star_due: Option<(f64, f64)>,
    pub snapshots: Vec<Snapshot>,
    /// `(time, selected mods as the oracle's trace writes them)` at every change
    pub selected_log: Vec<(f64, String)>,
    pub pending: Pending,
    sink: Rc<RefCell<Vec<TraceEvent>>>,
    snapshot_times: Vec<f64>,
    script: Vec<Value>,
    script_done: usize,
    width: u32,
    height: u32,
    started: bool,
    time: f64,
    last_time: Option<f64>,
    host: NodeId,
    footer_version: u64,
    shell: ShellNodes,
    show_state: u8,
    circulars: Circulars,
    closed: bool,
    hidden: bool,
}

impl ModSelectSlice {
    /// lazer's own overlay (the Fun column, every mod pickable): what the oracle compares run against.
    pub fn new(cfg: SliceConfig) -> ModSelectSlice {
        Self::build(cfg, true)
    }

    /// The overlay as osu-rs ships it, with no Fun column (user decision 2026-12-07).
    pub fn new_shipped(cfg: SliceConfig) -> ModSelectSlice {
        Self::build(cfg, false)
    }

    fn build(cfg: SliceConfig, with_fun: bool) -> ModSelectSlice {
        let size = v2(cfg.width as f32, cfg.height as f32);
        rng::reseed(rng::ORACLE_SEED);
        let mut tree = Tree::new();
        tree.set_fonts(crate::results::slice::load_results_fonts(&cfg.assets));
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
        let global = tree.add(content, Kind::Container);
        tree.set_type_name(global, "GlobalActionContainer");
        tree.set_relative_size_axes(global, Axes::BOTH);
        tree.set_width(global, 1.0);
        tree.set_height(global, 1.0);
        tree.set_key_bindings(global, Some(global_action_bindings()));
        tree.set_input(global, InputProps { handle_positional_input: true, handle_non_positional_input: true, ..InputProps::DEFAULT });
        // the oracle's `host` container: the overlay, then the footer
        let host = tree.add(global, Kind::Container);
        tree.set_relative_size_axes(host, Axes::BOTH);
        tree.set_width(host, 1.0);
        tree.set_height(host, 1.0);
        let circulars = Circulars::default();
        let playback = LastHoverPlayback::default();
        let env = ModSelectEnv::load(&cfg.assets, playback.clone(), circulars.clone());
        let overlay = if with_fun { ModSelect::new_with_fun(&mut tree, &mut input, host, env.clone()) } else { ModSelect::new(&mut tree, &mut input, host, env.clone()) };
        // the slice is compared with lazer's own overlay, which has the Fun column and lets every mod be picked
        let shell = build_screen_footer(&mut tree, &mut input, host, &env, &cfg.assets, circulars.clone(), playback);
        let footer = ModFooter::new(&mut tree, &mut input, shell.slot, &env, &cfg.map);
        ModSelectSlice {
            tree,
            input,
            overlay,
            footer,
            map: cfg.map,
            tooltips: None,
            stars_for: None,
            star_delay: 0.0,
            star_mods: String::new(),
            star_due: None,
            snapshots: Vec::new(),
            selected_log: Vec::new(),
            pending: Pending::default(),
            sink,
            snapshot_times: cfg.snapshot_times,
            script: cfg.script["events"].as_array().cloned().unwrap_or_default(),
            script_done: 0,
            width: cfg.width,
            height: cfg.height,
            started: false,
            time: 0.0,
            last_time: None,
            host,
            footer_version: 0,
            shell,
            show_state: 0,
            circulars,
            closed: false,
            hidden: false,
        }
    }

    /// An `OsuTooltipContainer` without a cursor over the overlay and footer (the last child of the host), so hovering shows tooltips.
    pub fn enable_tooltips(&mut self) {
        self.tooltips = Some(crate::tooltip::OsuTooltipContainer::new(&mut self.tree, self.host, None));
    }

    /// lazer: `ShowPresets = true` (the oracle's `ORACLE_MOD_PRESETS=1`): the "Personal Presets" column, listing `presets` (every one of them editable, as the
    /// rows of lazer's database are for lazer itself).
    pub fn enable_presets(&mut self, presets: Vec<super::presets::ModPreset>) {
        self.overlay.enable_presets(&mut self.tree, &mut self.input);
        self.overlay.set_presets(&mut self.tree, &mut self.input, presets);
    }

    pub fn time(&self) -> f64 {
        self.time
    }

    /// Whether the header's close button (or Escape) was used.
    pub fn closed(&self) -> bool {
        self.closed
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
        self.step_with(t, &[]);
    }

    /// Typed text (`TextInputSource.TriggerTextInput`): reaches the focused text box at once.
    pub fn type_text(&mut self, s: &str) {
        self.overlay.text_input(&mut self.tree, s, &mut self.pending);
    }

    /// One frame at `t` with `extra` input events (as the window would deliver them) added after the script's.
    pub fn step_with(&mut self, t: f64, extra: &[Input]) {
        let dt = self.last_time.map(|l| t - l).unwrap_or(0.0);
        self.last_time = Some(t);
        self.time = t;
        self.tree.set_clock_time(ClockId(0), t);
        if !self.started {
            self.started = true;
            self.tree.update();
        }
        // the oracle's `Show()` runs at its fourth frame (12 ms) with a start of 12.3, the columns scroll in at 16, the footer shows at 28 + 1.5
        if self.show_state == 0 && t >= 12.0 {
            self.show_state = 1;
            self.overlay.show(&mut self.tree, 0.3);
            self.footer.show(&mut self.tree, 0.3);
        }
        if self.show_state == 1 && t >= 20.0 {
            self.show_state = 2;
            // `ScheduleAfterChildren`: runs once this frame's layout is done
            self.tree.update();
            self.overlay.scroll_in(&self.tree);
        }
        if self.show_state == 2 && t >= 28.0 {
            self.show_state = 3;
            let s = self.tree.delay(self.shell.root, 1.5);
            self.tree.seq_append_op(s, Op::MoveToY { y: 0.0, duration: 400.0, easing: Easing::OutQuint });
            self.tree.seq_append_op(s, Op::FadeTo { alpha: 1.0, duration: 0.0, easing: Easing::None });
            let l = self.tree.delay(self.shell.left, 1.5);
            self.tree.seq_append_op(l, Op::FadeTo { alpha: 1.0, duration: 100.0, easing: Easing::OutQuint });
        }
        self.overlay.before_input(&mut self.tree, t);
        let mut inputs: Vec<Input> = Vec::new();
        while t > 0.0 && self.script_done < self.script.len() && self.script[self.script_done]["t"].as_f64().unwrap_or(f64::MAX) <= t {
            let e = self.script[self.script_done].clone();
            self.script_done += 1;
            match e["type"].as_str().unwrap_or("") {
                // `TextInputSource.TriggerTextInput`: reaches the focused text box at once
                "text" => {
                    if !self.hidden {
                        let s = e["text"].as_str().expect("text").to_string();
                        self.overlay.text_input(&mut self.tree, &s, &mut self.pending);
                    }
                }
                kind => {
                    let name = e["key"].as_str().unwrap_or("");
                    // Home, End, Delete and Insert have no entry in osu-ui's `Key` table: only text editing and the dropdown use them
                    let only_edit = matches!(name, "Home" | "End" | "Delete" | "Insert");
                    if (kind == "key" || kind == "key_down") && !self.hidden {
                        if only_edit {
                            self.overlay.edit_key_down(&mut self.tree, EditKey::parse(name).expect("edit key"), &mut self.pending);
                        } else {
                            self.overlay.key_down(&mut self.tree, Key::parse(name), &mut self.pending);
                        }
                    }
                    if (kind == "key" || kind == "key_up") && !only_edit {
                        self.overlay.key_up(Key::parse(name));
                    }
                    if !only_edit {
                        script_input(&e, &mut inputs);
                    }
                }
            }
        }
        inputs.extend_from_slice(extra);
        self.input.update(&mut self.tree, t, &inputs);
        self.overlay.update(&mut self.tree, &mut self.input, dt, t);
        for e in self.overlay.take_events() {
            match e {
                ModSelectEvent::Changed => {
                    let s = describe(&self.overlay.selected());
                    self.selected_log.push((t, s));
                }
                ModSelectEvent::Close => {
                    // the footer's back button: `hideOverlay()` -> `Hide()`, and the footer goes with it (`hideFooterOnPopOut`)
                    if !self.hidden {
                        self.hidden = true;
                        self.closed = true;
                        self.overlay.hide(&mut self.tree, t);
                        self.footer.hide(&mut self.tree);
                        let s = self.tree.delay(self.shell.root, 0.0);
                        self.tree.seq_append_op(s, Op::MoveToY { y: 75.0, duration: 500.0, easing: Easing::OutQuint });
                        self.tree.seq_then(s, 0.0);
                        self.tree.seq_append_op(s, Op::FadeTo { alpha: 0.0, duration: 0.0, easing: Easing::None });
                        self.tree.apply_op(self.shell.left, Op::FadeTo { alpha: 0.0, duration: 500.0, easing: Easing::OutQuint });
                    }
                }
                // the overlay shows the new list itself; a host would save it
                ModSelectEvent::PresetsChanged(_) => {}
            }
        }
        let version = self.overlay.selection.borrow().version;
        let mods = self.overlay.selected();
        if self.footer_version != version || t == 0.0 {
            self.footer_version = version;
            if let Some(f) = &self.stars_for {
                let key = describe(&mods);
                let acronyms: String = key.split(',').map(|m| m.split('(').next().unwrap_or("")).collect::<Vec<_>>().join(",");
                let delay = if acronyms == self.star_mods { self.star_delay } else { 0.0 };
                self.star_mods = acronyms;
                if let Some(stars) = f(&key) {
                    self.star_due = Some((t + delay, stars));
                }
            }
            self.footer.set_state(&mut self.tree, &self.map, &mods, t);
        }
        if let Some((due, stars)) = self.star_due
            && t >= due
        {
            self.star_due = None;
            self.map.stars = stars;
            self.footer.set_stars(&mut self.tree, stars, t);
        }
        self.footer.update(&mut self.tree, t);
        if let Some(tooltips) = &mut self.tooltips {
            tooltips.update(&mut self.tree, &self.input, t);
        }
        if self.footer.take_deselect() {
            self.overlay.deselect_all();
        }
        self.tree.update();
        // `UpdateAfterChildren` of the search box: the caret and the placeholder, once the characters are laid out
        self.overlay.after_layout(&mut self.tree);
        self.circulars.update(&mut self.tree);
        self.tree.update();
        self.sink.borrow_mut().clear();
        if self.snapshot_times.contains(&t) {
            self.tree.read_all();
            let lines = self.dump();
            self.snapshots.push(Snapshot { time: t, lines });
        }
    }

    pub fn dump(&self) -> Vec<String> {
        let state = |id: NodeId| (self.tree.node(id).load_state.name(), self.tree.node(id).is_alive);
        let mut lines = Vec::new();
        osu_ui::dump::dump_node(&self.tree, self.host, &state, &mut lines);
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
            "root": "UserModSelectOverlay on osu-ui (osu-lazer mod select slice)",
            "snapshots": snapshots,
        })
    }

    pub fn write_document(&self, out: &Path, target: &str) -> std::io::Result<()> {
        std::fs::write(out, serde_json::to_string(&self.document(target)).expect("serialise"))
    }
}

/// How the oracle's trace writes the selected mods: `DT(Speed change=1.25x),HD` (acronym, then the settings that differ from the default).
pub fn describe(mods: &[Mod]) -> String {
    mods.iter()
        .map(|m| {
            let s = m.setting_description();
            if s.is_empty() {
                m.def.acronym.to_string()
            } else {
                format!("{}({})", m.def.acronym, s.iter().map(|(k, v)| format!("{k}={v}")).collect::<Vec<_>>().join(";"))
            }
        })
        .collect::<Vec<_>>()
        .join(",")
}

/// `ScreenFooter` as `ScreenFooter.load` builds it, with the overlay's footer content slot. Returns the footer and the slot.
pub struct ShellNodes {
    pub root: NodeId,
    pub slot: NodeId,
    pub left: NodeId,
}

pub fn build_screen_footer(tree: &mut Tree, input: &mut InputManager, parent: NodeId, env: &ModSelectEnv, assets: &Path, circulars: Circulars, playback: LastHoverPlayback) -> ShellNodes {
    let p: OverlayColourProvider = super::overlay::GREEN;
    let song_env = SongEnv { glyphs: Glyphs::load(assets), circulars, hover_playback: playback, provider: crate::song_select::theme::OverlayColourProvider::BLUE, mod_icons: Default::default() };
    let _ = env;
    let root = named(tree, parent, "ScreenFooter");
    // lazer: ScreenFooter.UpdateSubTreeMasking => false
    tree.set_skip_masking(root, true);
    tree.set_relative_size_axes(root, Axes::X);
    tree.set_width(root, 1.0);
    tree.set_height(root, 50.0);
    tree.set_anchor(root, Anchor::BOTTOM_LEFT);
    tree.set_origin(root, Anchor::BOTTOM_LEFT);
    let bg = fill_box(tree, root);
    tree.set_colour(bg, ColourInfo::from_color4(p.background5()));
    // the grid: `Padding = new MarginPadding { Left = back button + 2 * edge margin ..., Right = 12 }`
    let grid = tree.add(root, Kind::Grid);
    tree.set_relative_size_axes(grid, Axes::BOTH);
    tree.set_width(grid, 1.0);
    tree.set_height(grid, 1.0);
    tree.set_padding(grid, pad(0.0, 12.0, 0.0, 312.0));
    tree.set_grid_dimensions(grid, &[], &[Dimension::AUTO_SIZE, Dimension::DISTRIBUTED]);
    let left = tree.add_grid_cell(grid, 0, 0, Kind::FillFlow);
    tree.set_name(left, "Left footer buttons");
    tree.set_anchor(left, Anchor::BOTTOM_LEFT);
    tree.set_origin(left, Anchor::BOTTOM_LEFT);
    tree.set_position(left, v2(0.0, 10.0));
    tree.set_direction(left, FillDirection::Horizontal);
    tree.set_auto_size_axes(left, Axes::BOTH);
    tree.set_spacing(left, v2(7.0, 0.0));
    let slot = tree.add_grid_cell(grid, 0, 1, Kind::Container);
    tree.set_name(slot, "Overlay-provided content");
    tree.set_relative_size_axes(slot, Axes::BOTH);
    tree.set_width(slot, 1.0);
    tree.set_height(slot, 1.0);
    tree.set_y(slot, -12.0);
    let right = tree.add(root, Kind::FillFlow);
    tree.set_name(right, "Right footer buttons");
    tree.set_anchor(right, Anchor::BOTTOM_RIGHT);
    tree.set_origin(right, Anchor::BOTTOM_RIGHT);
    tree.set_position(right, v2(0.0, -12.0));
    tree.set_direction(right, FillDirection::Horizontal);
    tree.set_auto_size_axes(right, Axes::BOTH);
    tree.set_padding(right, pad(0.0, 12.0, 0.0, 0.0));
    let events: Rc<RefCell<Vec<FooterEvent>>> = Rc::default();
    let _back = back_button(tree, input, root, &song_env, events);
    let hidden_left = tree.add(root, Kind::FillFlow);
    tree.set_name(hidden_left, "Hidden left footer buttons");
    tree.set_anchor(hidden_left, Anchor::BOTTOM_LEFT);
    tree.set_origin(hidden_left, Anchor::BOTTOM_LEFT);
    tree.set_position(hidden_left, v2(0.0, 10.0));
    tree.set_auto_size_axes(hidden_left, Axes::BOTH);
    let hidden_right = tree.add(root, Kind::FillFlow);
    tree.set_name(hidden_right, "Hidden right footer buttons");
    tree.set_anchor(hidden_right, Anchor::BOTTOM_RIGHT);
    tree.set_origin(hidden_right, Anchor::BOTTOM_RIGHT);
    tree.set_auto_size_axes(hidden_right, Axes::BOTH);
    let logo = named(tree, root, "LogoTrackingContainer");
    tree.set_relative_size_axes(logo, Axes::BOTH);
    tree.set_width(logo, 1.0);
    tree.set_height(logo, 1.0);
    let facade = named(tree, logo, "InternalFacade");
    tree.set_anchor(facade, Anchor::BOTTOM_RIGHT);
    tree.set_origin(facade, Anchor::CENTRE);
    tree.set_position(facade, v2(-76.0, -36.0));
    // `StartHidden`: `PopOut` moved the footer down by a button's height and faded it out
    tree.set_y(root, 75.0);
    tree.set_alpha(root, 0.0);
    tree.set_alpha(left, 0.0);
    ShellNodes { root, slot, left }
}
