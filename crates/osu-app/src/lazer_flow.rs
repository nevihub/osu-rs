//! lazer's player loader and results screen in the menu window: the host side of their feeds.
//!
//! Under Presentation=Lazer the route is song select -> player loader -> play -> results -> song select. The loader
//! (`osu_lazer::player_loader`) and the results screen (`osu_lazer::results`) are headless screens on `osu-ui`; this module is what
//! `lazer_menu` is for the main menu: a node tree around the screen (the scaling container, the global key bindings, the menu cursor),
//! the window's input turned into the framework's inputs, the frame order of each screen's module docs and the answers to its events.
//!
//! Everything slow is read once at start-up on a thread ([`Parts`]: the pictures of both screens and the Torus fonts); a screen's tree
//! takes its fonts from a pair that is read again on a thread right after it was taken, so the pick never waits for a font file.
//!
//! lazer: osu.Game/OsuGame.cs (ScalingContainer, GlobalActionContainer), osu.Game/Screens/Play/PlayerLoader.cs,
//! osu.Game/Screens/Ranking/SoloResultsScreen.cs

use crate::lazer_menu::ui_key;
use crate::scores::ScoreRecord;
use osu_lazer::actions::global_action_bindings;
use osu_lazer::hover::LastHoverPlayback;
use osu_lazer::main_menu::BeatSource;
use osu_lazer::player_loader::{BackgroundRequest, LoaderAssets, LoaderBeatmap, LoaderConfig, LoaderInput, LoaderSettings, PlayerLoaderEvent, PlayerLoaderScreen};
use osu_lazer::report::{Pending, SamplePlay};
use osu_lazer::results::accuracy::Fixups;
use osu_lazer::results::data::{adjust_rank, stats, BeatmapDisplay, HitEvent, LocalDateTime, PerformanceBreakdown, ResultsScore, ScoreRank};
use osu_pp::diff::perf::PerfScore;
use osu_lazer::results::events::{Outbox as ResultsOutbox, ResultsEvent};
use osu_lazer::results::screen::{ResultsScreen, ScreenConfig};
use osu_lazer::results::textures::ResultsTextures;
use osu_lazer::results::{Config as ResultsConfig, Env as ResultsEnv};
use osu_lazer::song_select::host::{container, scaling_content, set_scaling, HostSample};
use osu_judge::HitResult;
use osu_render::{FontStore, Scene};
use osu_ui::*;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::thread::JoinHandle;
use std::time::Instant;
use winit::keyboard::KeyCode;

// ---- what is read once -------------------------------------------------------------------------------------------------------

/// The Torus fonts of a loader and of a results tree (the results screen also draws Venera, `OsuFont.Numeric`).
pub struct FontPair {
    loader: FontStore,
    results: FontStore,
}

/// The pictures and fonts of both screens.
pub struct Parts {
    pub loader: LoaderAssets,
    pub results: ResultsTextures,
    pub cursor: Option<Texture>,
    fonts: FontPair,
}

fn read_fonts_pair(assets: &Path) -> Result<FontPair, String> {
    let loader = crate::lazer_select::read_fonts(assets)?;
    // Venera comes with the game's fonts
    let results = crate::lazer_select::read_fonts(assets)?;
    Ok(FontPair { loader, results })
}

/// Reads what both screens draw from `.assets/lazer` (about 100 ms; run it on a thread while the window opens).
pub fn read_parts(assets: &Path) -> Result<Parts, String> {
    let fonts = read_fonts_pair(assets)?;
    let loader = LoaderAssets::load(assets);
    let results = ResultsTextures::load(assets);
    let cursor = TextureStore::new(assets, "resources", 2.0).get("Cursor/menu-cursor");
    Ok(Parts { loader, results, cursor, fonts })
}

// ---- the tree around a screen ---------------------------------------------------------------------------------------------------

/// A node tree, its input and its drawing: what `lazer_menu::LazerMenu` has around the main menu.
struct Stage {
    tree: Tree,
    input: InputManager,
    emitter: Emitter,
    content: NodeId,
    stack: NodeId,
    cursor: crate::menu_cursor::Sprite,
    inputs: Vec<Input>,
    size: Vec2,
    started: Instant,
    /// A stepped clock (ms) in place of the wall clock: the offscreen pictures of `offscreen_screens.rs`.
    manual: Option<f64>,
}

impl Stage {
    fn new(fonts: FontStore, cursor: Option<Texture>, size: Vec2, global_actions: bool) -> Stage {
        let mut tree = Tree::new();
        tree.set_fonts(fonts);
        let input = InputManager::new();
        let root = tree.root();
        tree.set_size(root, size);
        let content = scaling_content(&mut tree, root);
        let parent = if global_actions {
            let global = container(&mut tree, content, "GlobalActionContainer");
            tree.set_key_bindings(global, Some(global_action_bindings()));
            tree.set_input(global, InputProps { handle_positional_input: true, handle_non_positional_input: true, ..InputProps::DEFAULT });
            global
        } else {
            content
        };
        let stack = container(&mut tree, parent, "OsuScreenStack");
        let cursor = crate::menu_cursor::Sprite::new(&mut tree, content, cursor);
        Stage { tree, input, emitter: Emitter::new(), content, stack, cursor, inputs: Vec::new(), size, started: Instant::now(), manual: None }
    }

    fn now(&self) -> f64 {
        self.manual.unwrap_or_else(|| self.started.elapsed().as_secs_f64() * 1000.0)
    }

    fn resize(&mut self, w: f32, h: f32) {
        let size = v2(w, h);
        if size == self.size {
            return;
        }
        self.size = size;
        let root = self.tree.root();
        self.tree.set_size(root, size);
        set_scaling(&mut self.tree, self.content, size);
    }

    fn mouse_move(&mut self, x: f32, y: f32) {
        self.cursor.moved(&mut self.tree, v2(x, y));
        self.inputs.push(Input::MouseMove(v2(x, y)));
    }

    /// The cursor left the window: hover clears and the cursor sprite hides (framework: `CursorInWindow` false).
    fn mouse_leave(&mut self) {
        self.cursor.pointer = None;
        self.inputs.push(Input::CursorLeft);
    }

    fn mouse_button(&mut self, b: MouseButton, down: bool) {
        self.cursor.button(&mut self.tree, down);
        self.inputs.push(Input::MouseButton(b, down));
    }

    fn scroll(&mut self, notches: f32) {
        self.scroll_delta(v2(0.0, notches), false);
    }

    /// A wheel movement on both axes (a touchpad's sideways swipe included).
    fn scroll_delta(&mut self, delta: Vec2, precise: bool) {
        self.inputs.push(Input::Scroll { delta, precise });
    }

    fn key(&mut self, key: Key, down: bool) {
        self.inputs.push(Input::Key(key, down));
    }

    /// The window's input of this frame goes to the framework's input manager; true when there was any.
    fn feed(&mut self, t: f64) -> bool {
        let inputs = std::mem::take(&mut self.inputs);
        let any = !inputs.is_empty();
        self.input.update(&mut self.tree, t, &inputs);
        any
    }

    /// The cursor sprite follows the pointer.
    fn place_cursor(&mut self) {
        let now = self.now();
        self.cursor.place(&mut self.tree, now, true);
    }

    fn tick_drawables(&mut self) {
        self.tree.set_clock_time(ClockId(0), self.now());
        osu_lazer::screen_fx::apply_layout(&mut self.tree, self.content);
        self.tree.update();
    }

    fn draw_content(&mut self, scene: &mut Scene) {
        scene.set_window_space(true);
        self.emitter.emit(&self.tree, scene, EmitOptions::default());
    }

    fn draw(&mut self, scene: &mut Scene) {
        self.draw_content(scene);
        // the cursor is drawn by the window, over every overlay and tooltip
        crate::menu_cursor::submit(self.cursor.quad(&self.tree));
    }
}

/// A grey level that moves to a target over a time (`FadeColour` of the background).
#[derive(Clone, Copy, Debug)]
struct Level {
    from: f32,
    to: f32,
    start: f64,
    duration: f64,
    easing: Easing,
}

impl Level {
    fn new(v: f32) -> Level {
        Level { from: v, to: v, start: 0.0, duration: 0.0, easing: Easing::None }
    }

    fn at(&self, now: f64) -> f32 {
        if self.duration <= 0.0 {
            return self.to;
        }
        let k = self.easing.apply(((now - self.start) / self.duration).clamp(0.0, 1.0)) as f32;
        self.from + (self.to - self.from) * k
    }

    fn go(&mut self, now: f64, to: f32, duration: f64, easing: Easing) {
        self.from = self.at(now);
        self.to = to;
        self.start = now;
        self.duration = duration;
        self.easing = easing;
    }
}

fn host_sample(p: &SamplePlay) -> HostSample {
    HostSample { name: p.name.clone(), frequency: p.frequency, volume: p.volume * p.global_volume, balance: p.balance }
}

// ---- the player loader ------------------------------------------------------------------------------------------------------

/// What the app does after a frame of the loader.
#[derive(Debug, PartialEq)]
pub enum LoaderAction {
    /// `PreparePlayer`: load the play now; answer with [`LoaderRun::player_loaded`].
    Prepare,
    /// The loader pushed the play: gameplay starts now.
    Ready,
    /// Back (Esc, the exit button, a failed load): return to song select.
    Back,
    Sound(HostSample),
    /// `BeatmapOffsetControl.Current` (ms)
    Offset(f64),
    /// `BeatmapOffsetControl`: the "adjust the global offset" link was clicked (`settings?.ShowAtControl<AudioOffsetAdjustControl>()`).
    OpenGlobalOffset,
    /// `OsuSetting.DimLevel`
    Dim(f64),
    /// `OsuSetting.BlurLevel`
    Blur(f64),
    /// `OsuSetting.HitsoundVolume`
    HitsoundVolume(f64),
    /// `OsuSetting.MouseDisableButtons`
    DisableClicks(bool),
    /// `OsuSetting.BeatmapColours`
    BeatmapColours(bool),
    /// `OsuSetting.BeatmapSkins`
    BeatmapSkins(bool),
    /// `OsuSetting.BeatmapHitsounds`
    BeatmapHitsounds(bool),
    AdjustVolume { delta: f32, precise: bool },
    /// `PlayerLoader.volumeAdjustment` on the track (a fade, or the adjustment added or removed at 1)
    TrackVolume { value: f64, duration: f64, easing: osu_ui::Easing },
    /// `lowPassFilter` / `highPassFilter` on the track mixer
    TrackFilter(osu_lazer::track_audio::LoaderFilter),
}

pub struct LoaderRun {
    stage: Stage,
    screen: PlayerLoaderScreen,
    beat: BeatSource,
    host: LoaderInput,
    entered_at: f64,
    stars: Option<f64>,
    stars_sent: bool,
    stars_arrive_ms: f64,
    level: Level,
    ignore_user_settings: bool,
    user_dim: f32,
    /// `Background.BlurAmount` the screen asked for (`PlayerLoader.Update`: 15, or 0 while the visual settings are hovered).
    blur: f32,
}

/// When the difficulty cache's answer reaches the screen (lazer: a background task; the slice uses 600 ms).
const STARS_ARRIVE_MS: f64 = 600.0;

impl LoaderRun {
    /// Runs on a clock the caller steps (ms) instead of the wall clock.
    pub fn set_manual_clock(&mut self, ms: f64) {
        self.stage.manual = Some(ms);
    }

    pub fn set_stars(&mut self, stars: f64) {
        self.stars = Some(stars);
    }

    /// When the star rating reaches the screen after it is entered (the oracle's frozen-clock runs fit 540 ms, `player_loader::slice::STARS_ARRIVE_MS`).
    pub fn set_stars_arrive_ms(&mut self, ms: f64) {
        self.stars_arrive_ms = ms;
    }

    pub fn player_loaded(&mut self) {
        self.screen.player_loaded(&mut self.stage.tree);
    }

    /// `BeatmapOffsetControl.ReferenceScore`: the graph, the average hit error and the calibrate button of the last play.
    pub fn set_reference_score(&mut self, score: Option<osu_lazer::player_loader::settings::ReferenceScore>) {
        self.screen.set_reference_score(&mut self.stage.tree, &mut self.stage.input, score);
    }

    pub fn resize(&mut self, w: f32, h: f32) {
        self.stage.resize(w, h);
    }

    pub fn mouse_move(&mut self, x: f32, y: f32) {
        self.stage.mouse_move(x, y);
    }

    /// The cursor left the window: hover clears (framework: `CursorInWindow` false).
    pub fn mouse_leave(&mut self) {
        self.stage.mouse_leave();
    }

    pub fn mouse_button(&mut self, b: MouseButton, down: bool) {
        self.stage.mouse_button(b, down);
    }

    pub fn scroll(&mut self, notches: f32) {
        self.stage.scroll(notches);
    }

    /// A wheel movement on both axes (a touchpad's sideways swipe included).
    pub fn scroll_delta(&mut self, delta: Vec2, precise: bool) {
        self.stage.scroll_delta(delta, precise);
    }

    pub fn key(&mut self, key: Key, down: bool) {
        if down && key == Key::ESCAPE {
            // `GlobalAction.Back` leaves the loader (`ScreenStack` exits the current screen)
            let t = self.stage.now();
            self.screen.back(&mut self.stage.tree, t);
            return;
        }
        // lazer: BeatmapOffsetControl.OnPressed (IncreaseOffset / DecreaseOffset: 1 ms a press)
        if down && key == INCREASE_OFFSET {
            self.screen.adjust_offset(1.0);
            return;
        }
        if down && key == DECREASE_OFFSET {
            self.screen.adjust_offset(-1.0);
            return;
        }
        self.stage.key(key, down);
    }

    pub fn set_window_active(&mut self, active: bool) {
        self.host.window_active = active;
    }

    /// The user's dim changed from the loader's own slider.
    pub fn set_user_dim(&mut self, dim: f32) {
        self.user_dim = dim;
    }

    /// lazer: PlayerLoader.Update previews the user's blur while hovering VisualSettings or on a quick restart.
    pub fn blur(&self) -> f32 {
        osu_lazer::song_select::background::blur_target(self.blur, self.screen.groups.blur.get() as f32, self.ignore_user_settings)
    }

    /// The grey level of the picture behind the screen now (`ApplyToBackground`: the brightness, and the user's dim unless the screen
    /// ignores it).
    pub fn level(&self) -> f32 {
        let g = self.level.at(self.stage.now());
        if self.ignore_user_settings {
            g
        } else {
            g * (1.0 - self.user_dim).clamp(0.0, 1.0)
        }
    }

    /// One frame at the wall clock (the order of `player_loader::slice::PlayerLoaderSlice::frame`).
    pub fn frame(&mut self) -> Vec<LoaderAction> {
        let t = self.stage.now();
        self.stage.tree.set_clock_time(ClockId(0), t);
        osu_lazer::screen_fx::apply_layout(&mut self.stage.tree, self.stage.content);
        if self.stage.feed(t) {
            self.screen.note_activity(t);
        }
        let mut pending = Pending::default();
        self.screen.update(&mut self.stage.tree, &self.stage.input, &self.host, &self.beat, &mut pending, t);
        if let Some(stars) = self.stars
            && !self.stars_sent
            && t - self.entered_at >= self.stars_arrive_ms
        {
            self.stars_sent = true;
            self.screen.set_star_rating(&mut self.stage.tree, stars);
        }
        self.stage.place_cursor();
        self.stage.tree.update();
        if self.screen.update_after_children(&mut self.stage.tree, t) {
            self.stage.tree.update();
        }
        let mut out = Vec::new();
        for e in self.screen.take_events() {
            match e {
                PlayerLoaderEvent::PreparePlayer { .. } => out.push(LoaderAction::Prepare),
                PlayerLoaderEvent::Ready => out.push(LoaderAction::Ready),
                PlayerLoaderEvent::Back => out.push(LoaderAction::Back),
                PlayerLoaderEvent::Sound(p) => out.push(LoaderAction::Sound(host_sample(&p))),
                PlayerLoaderEvent::OffsetChanged(v) => out.push(LoaderAction::Offset(v)),
                PlayerLoaderEvent::OpenGlobalOffset => out.push(LoaderAction::OpenGlobalOffset),
                PlayerLoaderEvent::DimChanged(v) => out.push(LoaderAction::Dim(v)),
                PlayerLoaderEvent::BlurChanged(v) => out.push(LoaderAction::Blur(v)),
                PlayerLoaderEvent::HitsoundVolumeChanged(v) => out.push(LoaderAction::HitsoundVolume(v)),
                PlayerLoaderEvent::DisableClicksChanged(v) => out.push(LoaderAction::DisableClicks(v)),
                PlayerLoaderEvent::BeatmapColoursChanged(v) => out.push(LoaderAction::BeatmapColours(v)),
                PlayerLoaderEvent::BeatmapSkinsChanged(v) => out.push(LoaderAction::BeatmapSkins(v)),
                PlayerLoaderEvent::BeatmapHitsoundsChanged(v) => out.push(LoaderAction::BeatmapHitsounds(v)),
                PlayerLoaderEvent::AdjustVolume { delta, precise } => out.push(LoaderAction::AdjustVolume { delta, precise }),
                PlayerLoaderEvent::Background(BackgroundRequest::Settings { ignore_user_settings, blur }) => {
                    // lazer: PlayerLoader.Update `b.BlurAmount.Value`; the one picture moves to it on the renderer (`Background.BlurTo`)
                    self.ignore_user_settings = ignore_user_settings;
                    self.blur = blur;
                }
                PlayerLoaderEvent::Background(BackgroundRequest::Brightness { value, duration, easing }) => self.level.go(t, value, duration, easing),
                PlayerLoaderEvent::TrackVolume { value, duration, easing } => out.push(LoaderAction::TrackVolume { value, duration, easing }),
                PlayerLoaderEvent::Filters(request) => out.push(LoaderAction::TrackFilter(request)),
                // `TrackStop` (`OnSuspending`) needs no action here: the menu stops the preview track in
                // `loader_started`, before the filters come off (lazer's order), and the prepared play's
                // music — decoded beside the preview — installs at attach. The events of this same frame
                // (the volume back at 1, the filters removed) still reach `track_fx` below/above in order.
                // Storyboard and combo colour normalisation have no live setting in
                // osu-rs (they stay at what lazer's defaults do); `UserBlocked` needs no host answer. Upgrade with the settings.
                PlayerLoaderEvent::TrackStop
                | PlayerLoaderEvent::ShowStoryboardChanged(_)
                | PlayerLoaderEvent::ComboColourNormalisationChanged(_)
                | PlayerLoaderEvent::UserBlocked(_) => {}
            }
        }
        out
    }

    pub fn draw(&mut self, scene: &mut Scene) {
        self.stage.draw(scene);
    }

    pub fn set_transition_time(&mut self, time: f64) {
        self.stage.manual = Some(time);
    }

    pub fn draw_outgoing(&mut self, scene: &mut Scene, size: [f32; 2]) {
        self.resize(size[0], size[1]);
        self.stage.tick_drawables();
        self.stage.draw_content(scene);
    }
}

// ---- the results screen -----------------------------------------------------------------------------------------------------------

/// What the app does after a frame of the results screen.
#[derive(Debug, PartialEq)]
pub enum ResultsAction {
    /// Retry: the same map again, through the loader.
    Retry,
    /// Back: song select.
    Back,
    /// Watch the replay of the score with this id (`ScoreInfo`'s `Date` in ms: see [`results_score`]).
    WatchReplay(u64),
    CollectionsChanged(osu_lazer::song_select::collections::CollectionChange),
    Sound(HostSample),
}

pub struct ResultsRun {
    /// The id of the selected score and the ids that have a replay file.
    selected: u64,
    totals: std::collections::HashMap<u64, [i64; 2]>,
    classic: bool,
    replays: std::collections::HashSet<u64>,
    stage: Stage,
    screen: ResultsScreen,
    out: ResultsOutbox,
    circulars: Fixups,
    textures: ResultsTextures,
    hover: LastHoverPlayback,
    config: ResultsConfig,
    started: bool,
    last: Option<f64>,
    level: Level,
    blur: f32,
}

impl ResultsRun {
    /// The practice picker belongs to the score overview. Hide it and release
    /// its click targets when statistics or the collection manager covers it.
    pub(crate) fn shows_score_overview(&mut self, id: u64) -> bool {
        self.selected == id && !self.screen.stats.is_visible() && self.screen.collection_manager().is_none()
    }

    pub fn set_collections(&mut self, md5: &str, list: &[osu_lazer::song_select::data::CollectionInfo]) {
        self.screen.set_collections(&mut self.stage.tree, md5, list);
    }

    pub(crate) fn ime_rect(&self) -> Option<(Vec2, Vec2)> {
        self.screen.collection_editor()?.ime_rect(&self.stage.tree)
    }

    pub(crate) fn ime(&mut self, event: &osu_ui::ImeEvent) {
        if let Some(editor) = self.screen.collection_editor() {
            editor.ime(&mut self.stage.tree, event);
        }
    }

    pub(crate) fn editor_input(&mut self, event: &winit::event::KeyEvent) -> bool {
        let Some(manager) = self.screen.collection_manager() else { return false };
        let down = event.state == winit::event::ElementState::Pressed;
        if let winit::keyboard::PhysicalKey::Code(code) = event.physical_key {
            if let Some(key) = ui_key(code) {
                if !(event.repeat && matches!(key, Key::ESCAPE | Key::ENTER)) {
                    manager.key(&mut self.stage.tree, &mut self.stage.input, key, down);
                }
            } else if down {
                use osu_lazer::text_edit::EditKey;
                let edit = match code {
                    KeyCode::Home => Some(EditKey::Home),
                    KeyCode::End => Some(EditKey::End),
                    KeyCode::Delete => Some(EditKey::Delete),
                    KeyCode::Insert => Some(EditKey::Insert),
                    _ => None,
                };
                if let Some(edit) = edit {
                    manager.edit_key(&mut self.stage.tree, edit);
                }
            }
        }
        if down && let Some(text) = &event.text {
            manager.type_text(&mut self.stage.tree, text);
        }
        true
    }

    pub(crate) fn track_primary_total(&mut self, totals: [i64; 2], classic: bool) {
        self.classic = classic;
        self.totals.insert(self.selected, totals);
    }

    /// `PerformanceBreakdownChart`'s calculation finished (`setPerformance`).
    pub(crate) fn set_performance(&mut self, breakdown: PerformanceBreakdown) {
        self.screen.set_performance(&mut self.stage.tree, breakdown);
    }

    /// The played score's modded star rating was calculated in the background (`ExpandedPanelMiddleContent`'s difficulty cache answer).
    pub(crate) fn set_stars(&mut self, stars: f64) {
        let now = self.stage.now();
        self.screen.set_stars(&mut self.stage.tree, stars, now);
    }

    pub(crate) fn set_classic_score(&mut self, classic: bool) {
        if self.classic != classic {
            self.classic = classic;
            let mode = usize::from(classic);
            let now = self.stage.now();
            self.screen.set_total_scores(&mut self.stage.tree, now, |id| self.totals.get(&id).map(|totals| totals[mode]));
        }
    }

    pub(crate) fn add_comparison(&mut self, mut score: ResultsScore, totals: [i64; 2]) {
        self.totals.insert(score.id, totals);
        score.total_score = totals[usize::from(self.classic)];
        let now = self.stage.now();
        let mut pending = Pending::default();
        let mut env = ResultsEnv { input: &mut self.stage.input, out: &self.out, rep: &mut pending, circulars: &self.circulars, textures: &self.textures, hover: self.hover.clone(), config: &self.config };
        self.screen.add_scores(&mut self.stage.tree, &mut env, vec![Rc::new(score)], now);
    }
    /// Runs on a clock the caller steps (ms) instead of the wall clock.
    pub fn set_manual_clock(&mut self, ms: f64) {
        self.stage.manual = Some(ms);
    }

    pub fn resize(&mut self, w: f32, h: f32) {
        self.stage.resize(w, h);
    }

    pub fn mouse_move(&mut self, x: f32, y: f32) {
        self.stage.mouse_move(x, y);
    }

    /// The cursor left the window: hover clears (framework: `CursorInWindow` false).
    pub fn mouse_leave(&mut self) {
        self.stage.mouse_leave();
    }

    pub fn mouse_button(&mut self, b: MouseButton, down: bool) {
        self.stage.mouse_button(b, down);
    }

    pub fn scroll(&mut self, notches: f32) {
        self.stage.scroll(notches);
    }

    /// A wheel movement on both axes (a touchpad's sideways swipe included).
    pub fn scroll_delta(&mut self, delta: Vec2, precise: bool) {
        self.stage.scroll_delta(delta, precise);
    }

    pub fn key(&mut self, key: Key, down: bool) {
        if let Some(editor) = self.screen.collection_manager() {
            editor.key(&mut self.stage.tree, &mut self.stage.input, key, down);
            return;
        }
        // lazer: ReplayDownloadButton.OnPressed (SaveReplay: F1 triggers the replay button)
        if down && key == Key::parse("F1") {
            self.screen.trigger_replay_button(&mut self.stage.tree);
            return;
        }
        self.stage.key(key, down);
    }

    /// Whether the screen has lazer's `HotkeyRetryOverlay` (a play's results that allow the retry).
    pub fn has_hotkey_retry(&self) -> bool {
        self.screen.has_hotkey_retry()
    }

    /// The hold's progress (`HoldToConfirmContainer.Progress`) for the overlay's black fill.
    pub fn set_hotkey_retry_progress(&mut self, progress: f64) {
        self.screen.set_hotkey_retry_progress(&mut self.stage.tree, progress);
    }

    /// The blur of the picture behind the screen (`ResultsScreen.BACKGROUND_BLUR`).
    pub fn blur(&self) -> f32 {
        self.blur
    }

    /// The grey level of the picture behind the screen (`ApplyToBackground` of the results screen: dimmed to a grey, blurred).
    pub fn level(&self) -> f32 {
        self.level.at(self.stage.now())
    }

    fn update_screen(&mut self, t: f64, pending: &mut Pending) {
        {
            let mut env = ResultsEnv { input: &mut self.stage.input, out: &self.out, rep: pending, circulars: &self.circulars, textures: &self.textures, hover: self.hover.clone(), config: &self.config };
            self.screen.update(&mut self.stage.tree, &mut env, t);
        }
        self.circulars.update(&mut self.stage.tree);
    }

    /// One frame at the wall clock (the order of `results::slice::ResultsSlice::step`).
    pub fn frame(&mut self) -> Vec<ResultsAction> {
        let t = self.stage.now();
        let dt = self.last.map_or(0.0, |l| t - l);
        self.last = Some(t);
        self.stage.tree.set_clock_time(ClockId(0), t);
        osu_lazer::screen_fx::apply_layout(&mut self.stage.tree, self.stage.content);
        let mut pending = Pending::default();
        if !self.started {
            self.started = true;
            self.stage.tree.update();
            self.update_screen(t, &mut pending);
        }
        if let Some(manager) = self.screen.collection_manager()
            && (!crate::hub::physical_left_down() || !crate::hub::window_focused() || crate::updater::panel_visible())
        {
            manager.abort_hold(t);
        }
        self.stage.feed(t);
        self.circulars.pre_update(&mut self.stage.tree, t);
        self.stage.tree.update();
        self.update_screen(t, &mut pending);
        self.stage.place_cursor();
        self.stage.tree.update();
        self.screen.update_after_children(&mut self.stage.tree, dt);
        self.stage.tree.update();
        let mut out = Vec::new();
        for e in self.out.take() {
            match e {
                ResultsEvent::CollectionsChanged(change) => out.push(ResultsAction::CollectionsChanged(change)),
                ResultsEvent::Retry => out.push(ResultsAction::Retry),
                ResultsEvent::Back => out.push(ResultsAction::Back),
                ResultsEvent::WatchReplay => out.push(ResultsAction::WatchReplay(self.selected)),
                ResultsEvent::ScoreSelected { id } => {
                    self.selected = id;
                    self.screen.set_replay_available(&mut self.stage.tree, self.replays.contains(&id));
                }
                ResultsEvent::Sound(p) => out.push(ResultsAction::Sound(host_sample(&p))),
                ResultsEvent::Applause(rank) => {
                    out.push(ResultsAction::Sound(HostSample { name: format!("Results/applause-{}", rank.name().to_ascii_lowercase()), frequency: 1.0, volume: 1.0, balance: 0.0 }));
                }
                ResultsEvent::Background { blur, dim_gray, duration, easing } => {
                    self.blur = blur;
                    self.level.go(t, dim_gray, duration, easing);
                }
                ResultsEvent::StatisticsToggled { .. } => {}
            }
        }
        out
    }

    pub fn draw(&mut self, scene: &mut Scene) {
        self.stage.draw(scene);
    }
}

// ---- the owner of both -------------------------------------------------------------------------------------------------------------

const RESULTS_EXIT_MS: f64 = 100.0;

fn fade_results(tree: &mut Tree, root: NodeId, now: f64) {
    tree.set_clock_time(ClockId(0), now);
    tree.apply_op(root, Op::FadeOut { duration: RESULTS_EXIT_MS, easing: Easing::None });
}

#[cfg(test)]
#[test]
fn results_exit_runs_for_100_ms() {
    let mut tree = Tree::new();
    let root = tree.root();
    let results = tree.add(root, Kind::Container);
    fade_results(&mut tree, results, 20.0);
    for (time, alpha) in [(20.0, 1.0), (70.0, 0.5), (120.0, 0.0)] {
        tree.set_clock_time(ClockId(0), time);
        tree.update();
        assert_eq!(tree.node(results).alpha, alpha);
    }
}

/// The properties a finished play gives the results screen.
// lazer: Player.CreateResults `{ AllowRetry = true, IsLocalPlay = true }`; ReplayPlayer.CreateResults
// `{ AllowWatchingReplay = !isAutoplayPlayback, AllowRetry = isAutoplayPlayback }` (isAutoplayPlayback: the Autoplay mod)
pub fn results_config(replay_player: bool, autoplay: bool) -> ScreenConfig {
    if replay_player {
        ScreenConfig { allow_retry: autoplay, allow_watching_replay: !autoplay, is_local_play: false, has_player: true, replay_player: true }
    } else {
        ScreenConfig { allow_retry: true, allow_watching_replay: true, is_local_play: true, has_player: true, replay_player: false }
    }
}

/// The pictures, the fonts and the screens that are up.
pub struct Flow {
    assets: Option<PathBuf>,
    startup: Option<JoinHandle<Result<Parts, String>>>,
    parts: Option<Parts>,
    fonts: Option<FontPair>,
    refill: Option<JoinHandle<Result<FontPair, String>>>,
    failed: Option<String>,
    pub loader: Option<LoaderRun>,
    pub results: Option<ResultsRun>,
    exiting_loader: Option<(LoaderRun, f64)>,
    exiting_results: Option<(ResultsRun, f64)>,
}

impl Flow {
    /// Starts reading the pictures and fonts on a thread (`assets` is `.assets/lazer`).
    pub fn new(assets: Option<PathBuf>) -> Flow {
        let startup = assets.clone().and_then(|dir| std::thread::Builder::new().name("lazer-flow-parts".into()).spawn(move || read_parts(&dir)).ok());
        Flow { assets, startup, parts: None, fonts: None, refill: None, failed: None, loader: None, results: None, exiting_loader: None, exiting_results: None }
    }

    /// Whether a screen is up.
    pub fn active(&self) -> bool {
        self.loader.is_some() || self.results.is_some()
    }

    fn ready(&mut self) -> Result<(), String> {
        if self.parts.is_some() {
            return Ok(());
        }
        if let Some(e) = &self.failed {
            return Err(e.clone());
        }
        let parts = match self.startup.take() {
            Some(h) => h.join().map_err(|_| "the thread that reads the loader's pictures stopped".to_string()).and_then(|r| r),
            None => match &self.assets {
                Some(dir) => read_parts(dir),
                None => Err("no .assets/lazer folder".to_string()),
            },
        };
        match parts {
            Ok(mut p) => {
                // the fonts of the first screen came with the parts
                let pair = FontPair { loader: std::mem::replace(&mut p.fonts.loader, FontStore::new(100.0)), results: std::mem::replace(&mut p.fonts.results, FontStore::new(100.0)) };
                self.fonts = Some(pair);
                self.parts = Some(p);
                Ok(())
            }
            Err(e) => {
                self.failed = Some(e.clone());
                Err(e)
            }
        }
    }

    /// A pair of fonts for a new tree; the next pair is read on a thread.
    fn take_fonts(&mut self) -> Result<FontPair, String> {
        let pair = match self.fonts.take() {
            Some(p) => p,
            None => match self.refill.take() {
                Some(h) => h.join().map_err(|_| "the font thread stopped".to_string())??,
                None => read_fonts_pair(self.assets.as_deref().ok_or("no .assets/lazer folder")?)?,
            },
        };
        if let Some(dir) = self.assets.clone() {
            self.refill = std::thread::Builder::new().name("lazer-flow-fonts".into()).spawn(move || read_fonts_pair(&dir)).ok();
        }
        Ok(pair)
    }

    /// Builds the loader for the beatmap (`new PlayerLoader`, entered now).
    pub fn begin_loader(&mut self, size: [f32; 2], beatmap: &LoaderBeatmap, settings: &LoaderSettings, config: LoaderConfig, cover: Option<Texture>, user_dim: f32) -> Result<(), String> {
        self.ready()?;
        let fonts = self.take_fonts()?;
        let parts = self.parts.as_ref().expect("parts are ready");
        let size = v2(size[0], size[1]);
        let mut stage = Stage::new(fonts.loader, parts.cursor.clone(), size, false);
        let stack = stage.stack;
        let mut screen = PlayerLoaderScreen::build_with(&mut stage.tree, &mut stage.input, stack, &parts.loader, beatmap, settings, config, cover, size.x);
        let now = stage.now();
        screen.enter(&mut stage.tree, now);
        self.loader = Some(LoaderRun {
            stage,
            screen,
            beat: BeatSource::default(),
            host: LoaderInput::default(),
            entered_at: now,
            stars: None,
            stars_sent: false,
            stars_arrive_ms: if config.fast { 0.0 } else { STARS_ARRIVE_MS },
            level: Level::new(1.0),
            ignore_user_settings: true,
            user_dim,
            blur: osu_lazer::song_select::background::LOADER_BLUR,
        });
        Ok(())
    }

    /// Builds the results screen for a play (`new SoloResultsScreen(score)`), with the other local scores of the map as contracted panels.
    ///
    /// `replay_player`: the play was a `ReplayPlayer` (a watched replay or Auto); `autoplay`: it had the Auto mod.
    pub fn begin_results(&mut self, size: [f32; 2], score: ResultsScore, others: Vec<ResultsScore>, replays: std::collections::HashSet<u64>, replay_player: bool, autoplay: bool) -> Result<(), String> {
        let screen_config = results_config(replay_player, autoplay);
        self.begin_results_with(size, score, others, replays, screen_config)
    }

    /// `begin_results` with the screen's own properties (the offscreen pictures show a bare `SoloResultsScreen(info)`, as the oracle does).
    pub fn begin_results_with(&mut self, size: [f32; 2], score: ResultsScore, others: Vec<ResultsScore>, replays: std::collections::HashSet<u64>, screen_config: ScreenConfig) -> Result<(), String> {
        self.ready()?;
        let fonts = self.take_fonts()?;
        let parts = self.parts.as_ref().expect("parts are ready");
        let size = v2(size[0], size[1]);
        let mut stage = Stage::new(fonts.results, parts.cursor.clone(), size, true);
        let out = ResultsOutbox::default();
        let circulars = Fixups::default();
        let hover = LastHoverPlayback::default();
        let config = ResultsConfig { prefer_unicode: crate::settings::show_unicode(), prefer_24_hour: crate::settings::prefer_24_hour() };
        let textures = parts.results.clone();
        let mut pending = Pending::default();
        let now = stage.now();
        let stack = stage.stack;
        let (selected, available) = (score.id, replays.contains(&score.id));
        let screen = {
            let mut env = ResultsEnv { input: &mut stage.input, out: &out, rep: &mut pending, circulars: &circulars, textures: &textures, hover: hover.clone(), config: &config };
            let mut s = ResultsScreen::new(&mut stage.tree, &mut env, stack, Rc::new(score), screen_config, now);
            if !others.is_empty() {
                s.add_scores(&mut stage.tree, &mut env, others.into_iter().map(Rc::new).collect(), now);
            }
            s
        };
        screen.set_replay_available(&mut stage.tree, available);
        self.results = Some(ResultsRun { selected, totals: Default::default(), classic: false, replays, stage, screen, out, circulars, textures, hover, config, started: false, last: None, level: Level::new(1.0), blur: osu_lazer::song_select::background::RESULTS_BLUR });
        Ok(())
    }

    pub fn take_loader(&mut self) -> Option<(LoaderRun, f64)> {
        self.loader.take().map(|run| {
            let now = run.stage.now();
            (run, now)
        })
    }

    pub fn retire_loader(&mut self) {
        // lazer: PlayerLoader.cs PlayerLoader.OnExiting
        if let Some(mut run) = self.loader.take() {
            let now = run.stage.now();
            // Back has already called OnExiting. A failed load has not.
            run.stage.tree.set_clock_time(ClockId(0), now);
            run.screen.exit(&mut run.stage.tree, now);
            // Back's exit events arrived with its frame; a failed load's are still in the outbox (the
            // filters reopening over CONTENT_OUT_DURATION, the volume adjustment coming off). The retiring
            // screen is only drawn now, never framed again, so give them to the track fx here or the
            // preview would stay muffled under the loader's low-pass.
            for e in run.screen.take_events() {
                match e {
                    PlayerLoaderEvent::Filters(request) => crate::track_fx::loader_filter(request),
                    PlayerLoaderEvent::TrackVolume { value, duration, easing } => crate::track_fx::loader_volume(value, duration, easing),
                    _ => {}
                }
            }
            // Fast mode: the loader is gone at once, no exit fade is drawn out.
            let end = now + if crate::settings::fast_mode() { 0.0 } else { 2.0 * osu_lazer::player_loader::screen::CONTENT_OUT_DURATION };
            self.exiting_loader = Some((run, end));
        }
    }

    /// `skipExitTransition`: the results screen is gone at once, with no exit fade.
    pub fn drop_results(&mut self) {
        self.results = None;
    }

    pub fn retire_results(&mut self) {
        // Fast mode: gone at once, no exit fade (as `drop_results` does for a quick restart).
        if crate::settings::fast_mode() {
            self.results = None;
            return;
        }
        // lazer: ResultsScreen.cs ResultsScreen.OnExiting
        if let Some(mut run) = self.results.take() {
            let now = run.stage.now();
            fade_results(&mut run.stage.tree, run.screen.root, now);
            self.exiting_results = Some((run, now + RESULTS_EXIT_MS));
        }
    }

    pub fn draw_outgoing(&mut self, scene: &mut Scene, size: [f32; 2]) {
        // lazer: ScreenStack.cs ScreenStack.exitFrom / UpdateChildrenLife
        if let Some((run, end)) = self.exiting_loader.as_mut() {
            if run.stage.now() < *end {
                run.draw_outgoing(scene, size);
            } else {
                self.exiting_loader = None;
            }
        }
        if let Some((run, end)) = self.exiting_results.as_mut() {
            if run.stage.now() < *end {
                run.stage.resize(size[0], size[1]);
                run.stage.tick_drawables();
                run.stage.draw_content(scene);
            } else {
                self.exiting_results = None;
            }
        }
    }
}

// ---- the data of a finished play ---------------------------------------------------------------------------------------------------

/// What a finished play gives the results screen.
#[derive(Clone, Debug)]
pub struct ResultsHandoff {
    pub misses: crate::miss_picker::MissPicker,
    pub record: ScoreRecord,
    /// The exact map snapshot played, or the file read when opening a saved score.
    pub map_bytes: Option<std::sync::Arc<[u8]>>,
    /// `(object time ms, hit error ms)` of every hit with a timing error, in the order judged.
    pub hits: Vec<(f64, f64)>,
    /// lazer: `ScoreInfo.HitEvents` of the play, from the judge. Empty when not known.
    pub events: Vec<osu_judge::HitEvent>,
    /// The map's overall difficulty after mods (the hit windows that sort the hits).
    pub od: f64,
    pub auto: bool,
}

pub(crate) fn rank_of(name: &str) -> ScoreRank {
    match name {
        "XH" => ScoreRank::XH,
        "X" | "SS" => ScoreRank::X,
        "SH" => ScoreRank::SH,
        "S" => ScoreRank::S,
        "A" => ScoreRank::A,
        "B" => ScoreRank::B,
        "C" => ScoreRank::C,
        "D" => ScoreRank::D,
        _ => ScoreRank::F,
    }
}

/// Whether a mod code is a difficulty override (`AR9.0`, `AR-5.0` with extended limits): a Difficulty Adjust prefix and
/// then a number, signed or not.
fn is_override_code(m: &str) -> bool {
    let Some(rest) = ["CS", "AR", "OD", "HP"].iter().find_map(|&p| m.strip_prefix(p)) else {
        return false;
    };
    let mut chars = rest.chars();
    match chars.next() {
        Some(c) if c.is_ascii_digit() => true,
        Some('-' | '+') => chars.next().is_some_and(|c| c.is_ascii_digit()),
        _ => false,
    }
}

/// The mod acronyms a saved play shows: its mod codes without the difficulty overrides (`AR9.0`), and Auto.
pub(crate) fn acronyms(mods: &[String], auto: bool) -> Vec<String> {
    let mut v: Vec<String> = Vec::new();
    if auto {
        v.push("AT".into());
    }
    for m in mods {
        if !is_override_code(m) {
            v.push(m.clone());
        }
    }
    v
}

/// lazer's `HitEvent`s of the hits of a saved play: the result is the judge's own when the line kept it (`results`, `HitResult::index` per
/// hit, same order), else the hit window the error falls in (`OsuHitWindows.ResultFor`, for a play saved before the results were kept).
// shortcut: a rebuilt event has no cursor position and its object ends are unknown (no heatmap points); a replay file gives them all
// (`replays::hit_events_of`), this is the fallback for a score without one.
pub fn hit_events(hits: &[(f64, f64)], results: &[u8], od: f64, rate: f64) -> Vec<HitEvent> {
    let w = osu_core::HitWindows::for_overall_difficulty(od);
    let known = results.len() == hits.len();
    hits.iter()
        .enumerate()
        .map(|(i, &(_, e))| {
            let a = e.abs();
            let result = if known {
                HitResult::ALL.get(usize::from(results[i])).copied().unwrap_or(HitResult::Miss)
            } else if a <= w.great {
                HitResult::Great
            } else if a <= w.ok {
                HitResult::Ok
            } else if a <= w.meh {
                HitResult::Meh
            } else {
                HitResult::Miss
            };
            HitEvent { time_offset: e, result, timed: true, windows: true, gameplay_rate: rate, position: None, object_end: osu_core::Vec2::ZERO, last_object_end: None }
        })
        .collect()
}

// lazer: PlayedOnText.cs PlayedOnText uses DateTimeOffset.ToLocalTime for the score date.
pub fn local_date(date_ms: i64) -> Option<LocalDateTime> {
    let t = crate::local_time::at(date_ms.div_euclid(1000))?;
    Some(LocalDateTime { year: t.year, month: t.month, day: t.day, hour: t.hour, minute: t.minute })
}

/// The mods and the score the pp calculators take, from a saved play.
// The mods' settings come from the record's `mod_specs` (Hidden's "only fade approach circles", Classic, Magnetised, Deflate, the seeds of
// Random and Target Practice, Mirror's axes). shortcut: a record with no spec for a mod (a line saved before the specs, an import without
// settings) gets lazer's defaults, and Mirror, Random and Target Practice without their settings rate the plain map.
pub(crate) fn pp_inputs(rec: &ScoreRecord) -> (osu_pp::Mods, PerfScore) {
    let mut mods = osu_pp::Mods::NOMOD;
    for code in &rec.mods {
        // a difficulty override is written `AR9.3`, `CS4`, `OD8`, `HP5`
        if let (Some(name), Ok(v)) = (code.get(..2), code.get(2..).unwrap_or("").parse::<f32>()) {
            let slot = match name {
                "AR" => Some(&mut mods.ar),
                "CS" => Some(&mut mods.cs),
                "OD" => Some(&mut mods.od),
                "HP" => Some(&mut mods.hp),
                _ => None,
            };
            if let Some(slot) = slot {
                *slot = Some(v);
                continue;
            }
        }
        // every code of lazer's osu! ruleset is known to the calculator; Mirror, Random and Target Practice need the settings of the record
        let settings = crate::scores::spec_settings(&rec.mod_specs, code).unwrap_or_default();
        if !matches!(code.as_str(), "MR" | "RD" | "TP") || !settings.is_empty() {
            let _ = mods.apply_code(code, &settings);
        }
    }
    if (rec.rate - 1.0).abs() > 1e-9 {
        mods.clock_rate = Some(rec.rate);
        // a speed with no DT, NC, HT or DC in the codes (`--rate`) is no mod: lazer's score multiplier does not see it
        mods.plain_rate = !rec.mods.iter().any(|c| matches!(c.as_str(), "DT" | "NC" | "HT" | "DC"));
    }
    let score = PerfScore {
        accuracy: rec.accuracy,
        max_combo: rec.max_combo as i32,
        great: rec.great as i32,
        ok: rec.ok as i32,
        meh: rec.meh as i32,
        miss: rec.miss as i32,
        slider_tail_hit: rec.tail_hit as i32,
        large_tick_miss: rec.tick_miss as i32,
        ..mods.perf_score()
    };
    (mods, score)
}

/// The map's circle size after the mods of `rec` (`playableBeatmap.Difficulty.CircleSize`, the accuracy heatmap's object radius), without the
/// calculation of `performance_breakdown`. `None` when the map cannot be loaded.
pub fn circle_size(rec: &ScoreRecord, osu: &[u8]) -> Option<f32> {
    osu_pp::circle_size(osu, &pp_inputs(rec).0).ok()
}

/// The star rating the expanded panel shows for the score: the beatmap's stored rating with no mods, else the rating for the score's mods
/// (`beatmapDifficultyCache.GetDifficultyAsync(beatmap, ruleset, score.Mods) ?? starDifficulty`, which is the stored rating when the
/// calculation is impossible).
// lazer: osu.Game/Screens/Ranking/Expanded/ExpandedPanelMiddleContent.cs ExpandedPanelMiddleContent.load
// Callers run this off the frame thread (the results comparisons worker, and the played score's own stars thread in
// `menu_screen::results_comparisons::spawn_played_stars`): a map the cache would hold already is still rated again.
pub fn stars_with_mods(rec: &ScoreRecord, osu: Option<&[u8]>, stored: f64) -> f64 {
    if rec.mods.is_empty() && (rec.rate - 1.0).abs() < 1e-9 {
        return stored;
    }
    osu.and_then(|bytes| osu_pp::stars(bytes, &pp_inputs(rec).0).ok()).filter(|s| s.is_finite() && *s >= 0.0).unwrap_or(stored)
}

/// lazer: `PerformanceBreakdownChart.computePerformance` for a saved play of the map `osu` (the bytes of its `.osu`): the pp of the play and of
/// a perfect play with its mods, and the map's circle size after the mods (the accuracy heatmap's radius). `None` when the map cannot be
/// calculated.
pub fn performance_breakdown(rec: &ScoreRecord, osu: &[u8]) -> Option<(PerformanceBreakdown, f32)> {
    let (mods, score) = pp_inputs(rec);
    let b = osu_pp::performance_breakdown(osu, &mods, &score).ok()?;
    let attributes = |p: &osu_pp::diff::perf::PerfAttributes| [p.aim, p.speed, p.accuracy, p.flashlight, p.reading];
    let rows = osu_lazer::results::perf_chart::ATTRIBUTE_NAMES.iter().zip(attributes(&b.performance).into_iter().zip(attributes(&b.perfect))).map(|(n, (v, p))| (n.to_string(), v, p)).collect();
    Some((PerformanceBreakdown { total: b.performance.total, perfect_total: b.perfect.total, attributes: rows }, b.circle_size))
}

/// lazer's `ScoreInfo` of a saved play of the map shown with `beatmap`.
pub fn results_score(rec: &ScoreRecord, hit_events: Vec<HitEvent>, beatmap: &BeatmapDisplay, is_bot: bool, auto: bool) -> ResultsScore {
    results_score_in_mode(rec, hit_events, beatmap, is_bot, auto, crate::settings::classic_score())
}

pub(crate) fn results_totals(record: &ScoreRecord) -> [i64; 2] {
    [record.display_score(false) as i64, record.display_score(true) as i64]
}

/// Whether the play's slider tails were judged `SmallTickHit`: the Classic mod with `NoSliderHeadAccuracy` on
/// (lazer's default for the mod) sets `ClassicSliderBehaviour`, and `SliderTailCircle.LegacyTailJudgement`'s
/// maximum result is `SmallTickHit` there instead of `SliderTailHit`. A record with no Classic spec (an older
/// line, an imported score whose settings omit the default) reads as on.
fn classic_slider_tails(rec: &ScoreRecord) -> bool {
    if !rec.mods.iter().any(|m| m == "CL") {
        return false;
    }
    match crate::scores::spec_settings(&rec.mod_specs, "CL") {
        Some(settings) => settings.iter().find(|(k, _)| *k == "NoSliderHeadAccuracy").is_none_or(|(_, v)| *v != "false"),
        None => true,
    }
}

pub(crate) fn results_score_in_mode(rec: &ScoreRecord, hit_events: Vec<HitEvent>, beatmap: &BeatmapDisplay, is_bot: bool, auto: bool, classic_score: bool) -> ResultsScore {
    let n = |v: u32| v as i32;
    let judged = n(rec.great) + n(rec.ok) + n(rec.meh) + n(rec.miss);
    let mut mods = acronyms(&rec.mods, auto);
    let configured_mods = crate::lazer_mods::mods_of_record(rec);
    for m in &configured_mods {
        if !mods.iter().any(|code| code == m.def.acronym) {
            mods.push(m.def.acronym.to_owned());
        }
    }
    let rank = adjust_rank(&mods, rank_of(&rec.rank));
    // under Classic the tails are SmallTickHit (see `classic_slider_tails`): the "slider end" row reads them there
    let tail_result = if classic_slider_tails(rec) { HitResult::SmallTickHit } else { HitResult::SliderTailHit };
    ResultsScore {
        id: rec.date_ms.max(0) as u64,
        username: "osu-rs".into(),
        // lazer: ScoreManager.GetBindableTotalScore: the score in the display mode of the settings
        // shortcut: read once when the screen is built, lazer's bindable also follows a change made while the results show
        total_score: rec.display_score(classic_score) as i64,
        accuracy: rec.accuracy,
        max_combo: n(rec.max_combo),
        rank,
        mods,
        configured_mods,
        statistics: stats(&[
            (HitResult::Great, n(rec.great)),
            (HitResult::Ok, n(rec.ok)),
            (HitResult::Meh, n(rec.meh)),
            (HitResult::Miss, n(rec.miss)),
            (HitResult::LargeTickHit, n(rec.tick_hit)),
            (tail_result, n(rec.tail_hit)),
            (HitResult::SmallBonus, n(rec.spinner.small_hit)),
            (HitResult::LargeBonus, n(rec.spinner.large_hit)),
        ]),
        // lazer: `MaximumStatistics`; the spinner rows show when the play has them (a line saved before they were kept has none).
        // The basic maximum is the map's (`Summary::max_basic`, the score setup's), so a play that
        // sought past objects does not read as a perfect combo; older records without it fall back
        // to the judged count.
        maximum_statistics: stats(&[
            (HitResult::Great, if rec.max_basic > 0 { n(rec.max_basic) } else { judged }),
            (HitResult::LargeTickHit, n(rec.tick_hit) + n(rec.tick_miss)),
            (tail_result, n(rec.tail_hit) + n(rec.tail_miss)),
            (HitResult::SmallBonus, n(rec.spinner.small_max)),
            (HitResult::LargeBonus, n(rec.spinner.large_max)),
        ]),
        beatmap: beatmap.clone(),
        date: local_date(rec.date_ms),
        pp: None,
        pp_calculated: None,
        breakdown: None,
        breakdown_pending: false,
        circle_size: 5.0,
        position: None,
        hit_events,
        is_bot,
    }
}

/// The framework key of `+` (`GlobalAction.IncreaseOffset`'s `InputKey.Plus` in lazer). osu-ui's `Key` has no
/// name for the Equal/Minus keys yet (proposal: add them to `KEY_NAMES` there), so the loader's two keys are
/// these sentinels, matched in [`LoaderRun::key`] before the framework's input sees them.
pub const INCREASE_OFFSET: Key = Key(1000);
/// The framework key of `-` (`GlobalAction.DecreaseOffset`'s `InputKey.Minus` in lazer); see [`INCREASE_OFFSET`].
pub const DECREASE_OFFSET: Key = Key(1001);

/// The window key of the results screen's and loader's keyboard (the mapping of the main menu).
pub fn key_of(code: KeyCode) -> Option<Key> {
    match code {
        KeyCode::Equal | KeyCode::NumpadAdd => Some(INCREASE_OFFSET),
        KeyCode::Minus | KeyCode::NumpadSubtract => Some(DECREASE_OFFSET),
        other => ui_key(other),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// `Player.CreateResults` and `ReplayPlayer.CreateResults` (`AllowWatchingReplay = !isAutoplayPlayback, AllowRetry = isAutoplayPlayback`).
    #[test]
    fn a_watched_replay_has_no_retry_button_but_keeps_the_hotkey() {
        let played = results_config(false, false);
        assert!(played.allow_retry && played.allow_watching_replay && played.is_local_play);
        let watched = results_config(true, false);
        assert!(!watched.allow_retry && watched.allow_watching_replay && watched.replay_player && watched.has_player);
        let auto = results_config(true, true);
        assert!(auto.allow_retry && !auto.allow_watching_replay);
    }

    /// A score with no mods keeps the stored rating; one with mods is rated for them (DT is harder than the nomod rating).
    #[test]
    fn expanded_panel_stars_follow_the_scores_mods() {
        const OSU: &[u8] = include_bytes!("../../../reference/maps/long_hard.osu");
        let mut rec = crate::scores::tests::sample("map", 900_000, 1, true);
        rec.mods.clear();
        rec.rate = 1.0;
        let nomod = osu_pp::stars(OSU, &osu_pp::Mods::NOMOD).unwrap();
        assert_eq!(stars_with_mods(&rec, Some(OSU), 123.0), 123.0, "no mods: the stored rating");
        rec.mods = vec!["DT".into()];
        rec.rate = 1.5;
        let dt = stars_with_mods(&rec, Some(OSU), nomod);
        assert!(dt > nomod * 1.2, "DT {dt} vs nomod {nomod}");
        assert_eq!(stars_with_mods(&rec, None, 4.5), 4.5, "an unreadable map falls back to the stored rating");
    }

    #[test]
    fn changing_results_score_scale_updates_existing_and_late_panels() {
        let beatmap = BeatmapDisplay::default();
        let score = crate::scores::tests::sample("map", 900_000, 1, true);
        let mut flow = Flow::new(crate::skin::asset_dir());
        let primary = results_score_in_mode(&score, Vec::new(), &beatmap, false, false, false);
        flow.begin_results([1280.0, 720.0], primary, Vec::new(), Default::default(), false, false).unwrap();
        let run = flow.results.as_mut().unwrap();
        run.track_primary_total(results_totals(&score), false);
        let second = crate::scores::tests::sample("map", 800_000, 2, true);
        run.add_comparison(results_score_in_mode(&second, Vec::new(), &beatmap, false, false, false), results_totals(&second));

        run.set_classic_score(true);
        let third = crate::scores::tests::sample("map", 700_000, 3, true);
        run.add_comparison(results_score_in_mode(&third, Vec::new(), &beatmap, false, false, false), results_totals(&third));
        for (panel, record) in run.screen.list.panels.iter().zip([score, second, third]) {
            assert_eq!(panel.score.total_score, record.display_score(true) as i64);
        }
        assert_eq!(run.screen.list.panels.len(), 3);
        assert_eq!(run.screen.list.selected(), Some(1));
    }

    #[test]
    fn a_hit_is_sorted_by_its_window() {
        // OD 8: great 80 - 6 * 8 = 32 -> floor(31.x) - 0.5 style windows; the three anchors are what matters
        let ev = hit_events(&[(1000.0, 5.0), (2000.0, -45.0), (3000.0, 80.0), (4000.0, 150.0)], &[], 8.0, 1.0);
        let r: Vec<HitResult> = ev.iter().map(|e| e.result).collect();
        assert_eq!(r[0], HitResult::Great);
        assert_eq!(r[1], HitResult::Ok);
        assert_eq!(r[2], HitResult::Meh);
        assert_eq!(r[3], HitResult::Miss);
        assert!(ev.iter().all(|e| e.timed && e.gameplay_rate == 1.0));
    }

    #[test]
    fn a_saved_result_beats_the_window() {
        // the judge called a 5 ms hit an Ok (a slider head that was hit late in its own judging): the line's result is the event's
        let ev = hit_events(&[(1000.0, 5.0), (2000.0, -45.0)], &[HitResult::Ok.index() as u8, HitResult::Great.index() as u8], 8.0, 1.0);
        assert_eq!((ev[0].result, ev[1].result), (HitResult::Ok, HitResult::Great));
        // a list of another length is not trusted
        let ev = hit_events(&[(1000.0, 5.0)], &[1, 2], 8.0, 1.0);
        assert_eq!(ev[0].result, HitResult::Great);
    }

    /// A Random, Mirror or Target Practice play is rated on the map it was played on: the seed and the axis are in the record.
    #[test]
    fn a_record_rates_its_own_random_seed_mirror_axis_and_hidden_setting() {
        let osu = std::fs::read(crate::manifest_dir().join("../../reference/maps/catmull.osu")).unwrap();
        let rec = |mods: &[&str], specs: &[&str]| ScoreRecord {
            md5: "m".into(),
            set_id: None,
            title: "t".into(),
            difficulty: "d".into(),
            date_ms: 1,
            score: 0,
            accuracy: 0.97,
            max_combo: 200,
            great: 300,
            ok: 10,
            meh: 2,
            miss: 1,
            tick_hit: 0,
            tick_miss: 0,
            tail_hit: 0,
            tail_miss: 0,
            max_basic: 0,
            mods: mods.iter().map(|s| s.to_string()).collect(),
            mod_specs: specs.iter().map(|s| s.to_string()).collect(),
            rate: 1.0,
            offset_fixed_ms: 0.0,
            offset_beatmap_ms: 0.0,
            offset_extra_ms: 0.0,
            passed: true,
            rank: "A".into(),
            unstable_rate: None,
            hit_errors: Vec::new(),
            hit_results: Vec::new(),
            spinner: Default::default(),
        };
        let total = |r: &ScoreRecord| performance_breakdown(r, &osu).unwrap().0.perfect_total;
        let plain = total(&rec(&[], &[]));
        let (a, b) = (total(&rec(&["RD"], &["RD:Seed=1"])), total(&rec(&["RD"], &["RD:Seed=2"])));
        assert!(a != b && a != plain, "two seeds rate two maps: {a} {b} {plain}");
        assert_eq!(a, total(&rec(&["RD"], &["RD:Seed=1;AngleSharpness=7"])));
        let (h, v) = (total(&rec(&["MR"], &["MR:Reflection=Horizontal"])), total(&rec(&["MR"], &["MR:Reflection=Vertical"])));
        assert!(h != plain || v != plain, "a mirrored map is not the plain one");
        let (t1, t2) = (total(&rec(&["TP"], &["TP:Seed=1"])), total(&rec(&["TP"], &["TP:Seed=2"])));
        assert!(t1 != plain && t1 != t2);
        // Hidden's setting changes the rating
        let hd = total(&rec(&["HD"], &[]));
        let hd_only = total(&rec(&["HD"], &["HD:OnlyFadeApproachCircles=true"]));
        assert!(hd != hd_only && hd != plain);
        // without the settings the three map mods rate the plain map (a record from before the settings)
        assert_eq!(total(&rec(&["RD"], &[])), plain);
    }

    #[test]
    fn overrides_are_not_mods_and_auto_leads() {
        let m = acronyms(&["HD".into(), "AR9.0".into(), "DT".into()], true);
        assert_eq!(m, vec!["AT", "HD", "DT"]);
        // extended values, above 10 and below 0, are overrides too, never acronyms of their own
        let m = acronyms(&["HD".into(), "AR10.5".into(), "AR-5.0".into(), "CS10.5".into(), "DT".into()], true);
        assert_eq!(m, vec!["AT", "HD", "DT"]);
    }

    #[test]
    fn the_score_carries_the_play() {
        let rec = ScoreRecord {
            md5: "m".into(),
            set_id: None,
            title: "t".into(),
            difficulty: "d".into(),
            date_ms: 1_700_000_000_000,
            score: 654_321,
            accuracy: 0.97,
            max_combo: 400,
            great: 300,
            ok: 10,
            meh: 2,
            miss: 1,
            tick_hit: 40,
            tick_miss: 2,
            tail_hit: 20,
            tail_miss: 1,
            max_basic: 0,
            mods: vec!["HD".into()],
            mod_specs: Vec::new(),
            rate: 1.0,
            offset_fixed_ms: 0.0,
            offset_beatmap_ms: 0.0,
            offset_extra_ms: 0.0,
            passed: true,
            rank: "SH".into(),
            unstable_rate: None,
            hit_errors: Vec::new(),
            hit_results: Vec::new(),
            spinner: Default::default(),
        };
        let mut rec = rec;
        rec.spinner = crate::scores::SpinnerCounts { small_hit: 20, small_max: 24, large_hit: 3, large_max: 5 };
        let s = results_score(&rec, Vec::new(), &BeatmapDisplay::default(), false, false);
        assert_eq!((s.statistic(HitResult::SmallBonus), s.maximum_statistic(HitResult::SmallBonus)), (20, 24));
        assert_eq!((s.statistic(HitResult::LargeBonus), s.maximum_statistic(HitResult::LargeBonus)), (3, 5));
        assert_eq!(s.statistics_for_display().iter().filter(|d| matches!(d.result, HitResult::SmallBonus | HitResult::LargeBonus)).count(), 2);
        assert_eq!((s.total_score, s.max_combo, s.rank), (654_321, 400, ScoreRank::SH));
        assert_eq!(s.statistic(HitResult::Great), 300);
        assert_eq!(s.maximum_statistic(HitResult::Great), 313);
        assert_eq!(s.maximum_statistic(HitResult::LargeTickHit), 42);
        // great/ok/meh/miss + large ticks + slider tails (21) all increase combo
        assert_eq!(s.maximum_achievable_combo(), 313 + 42 + 21);
        assert!(s.date.is_some());
    }

    /// With the map's basic maximum recorded, the maximum statistics (and so the perfect-combo
    /// comparison) come from the map, not from what this play happened to judge.
    #[test]
    fn the_maximum_statistics_come_from_the_map_when_recorded() {
        let mut rec = crate::scores::tests::sample("map", 900_000, 1, true);
        rec.great = 10;
        rec.ok = 0;
        rec.meh = 0;
        rec.miss = 0;
        rec.max_combo = 10;
        rec.max_basic = 88;
        let s = results_score(&rec, Vec::new(), &BeatmapDisplay::default(), false, false);
        assert_eq!(s.maximum_statistic(HitResult::Great), 88);
        assert!(s.maximum_achievable_combo() > s.max_combo, "a partial play is not a perfect combo");
    }

    /// Under Classic (`NoSliderHeadAccuracy`, lazer: `OsuModClassic.ApplyToHitObject` sets `ClassicSliderBehaviour`)
    /// a slider tail is judged `SmallTickHit` (`SliderTailCircle.LegacyTailJudgement`), so the results row for the
    /// tails is the SmallTickHit one, with the tails as its maximum.
    #[test]
    fn a_classic_plays_slider_tails_show_as_small_tick_hits() {
        let mut rec = crate::scores::tests::sample("map", 900_000, 1, true);
        rec.mods = vec!["CL".into()];
        rec.mod_specs = vec!["CL:NoSliderHeadAccuracy=true;ClassicNoteLock=false;AlwaysPlayTailSample=false;FadeHitCircleEarly=false;ClassicHealth=false".into()];
        let s = results_score_in_mode(&rec, Vec::new(), &BeatmapDisplay::default(), false, false, false);
        let rows: Vec<_> = s.statistics_for_display().iter().map(|d| (d.result, d.count, d.max_count)).collect();
        assert!(rows.contains(&(HitResult::SmallTickHit, 20, Some(21))), "slider end row from the tails: {rows:?}");
        assert!(!rows.iter().any(|(r, _, _)| *r == HitResult::SliderTailHit), "no SliderTailHit row under Classic: {rows:?}");
    }

    /// F1 is `GlobalAction.SaveReplay` (lazer: `ReplayDownloadButton.OnPressed` triggers the button): on the results
    /// screen it watches the replay, through `ResultsRun::key` as the window sends it.
    #[test]
    fn f1_on_the_results_screen_watches_the_replay() {
        let score = crate::scores::tests::sample("map", 900_000, 1, true);
        let mut flow = Flow::new(crate::skin::asset_dir());
        let primary = results_score(&score, Vec::new(), &BeatmapDisplay::default(), false, false);
        let id = primary.id;
        flow.begin_results([1280.0, 720.0], primary, Vec::new(), std::collections::HashSet::from([id]), false, false).unwrap();
        let run = flow.results.as_mut().unwrap();
        run.key(Key::parse("F1"), true);
        let mut actions = run.frame();
        actions.extend(run.frame());
        assert!(actions.contains(&ResultsAction::WatchReplay(id)), "F1 watched the replay: {actions:?}");
    }

    /// `+` and `-` on the loader are `GlobalAction.IncreaseOffset` / `DecreaseOffset` (lazer:
    /// `BeatmapOffsetControl.OnPressed` moves the offset by 1 ms), through `key_of` and `LoaderRun::key`.
    #[test]
    fn plus_and_minus_on_the_loader_move_the_beatmap_offset() {
        let mut flow = Flow::new(crate::skin::asset_dir());
        let beatmap = LoaderBeatmap::default();
        flow.begin_loader([1280.0, 720.0], &beatmap, &LoaderSettings::default(), LoaderConfig::default(), None, 0.0).unwrap();
        let run = flow.loader.as_mut().unwrap();
        let plus = key_of(KeyCode::Equal).expect("the + key reaches the loader");
        run.key(plus, true);
        let actions = run.frame();
        assert!(actions.contains(&LoaderAction::Offset(1.0)), "+ moved the offset by 1 ms: {actions:?}");
        let minus = key_of(KeyCode::Minus).expect("the - key reaches the loader");
        run.key(minus, true);
        let actions = run.frame();
        assert!(actions.contains(&LoaderAction::Offset(0.0)), "- moved the offset back: {actions:?}");
    }

    #[test]
    fn loader_previews_user_blur_while_hovered_and_reports_slider_changes() {
        let mut flow = Flow::new(crate::skin::asset_dir());
        let settings = LoaderSettings { blur: 0.5, ..Default::default() };
        flow.begin_loader([1280.0, 720.0], &LoaderBeatmap::default(), &settings, LoaderConfig::default(), None, 0.0).unwrap();
        let run = flow.loader.as_mut().unwrap();
        for t in (0..=2000).step_by(50) {
            run.set_manual_clock(f64::from(t));
            run.frame();
        }
        assert_eq!(run.blur(), 15.0);
        let q = run.stage.tree.screen_space_draw_quad(run.screen.groups.visual.root);
        run.mouse_move((q.tl.x + q.br.x) * 0.5, (q.tl.y + q.br.y) * 0.5);
        run.frame();
        assert_eq!(run.blur(), 12.5);
        run.screen.groups.blur.set(0.75);
        assert!(run.frame().contains(&LoaderAction::Blur(0.75)));
        assert_eq!(run.blur(), 18.75);
        run.mouse_move(1.0, 1.0);
        run.frame();
        assert_eq!(run.blur(), 15.0);
    }

    /// The loader's "Beatmap hitsounds" checkbox (`OsuSetting.BeatmapHitsounds`, lazer: `AudioSettings`):
    /// toggling it reaches the app as a `LoaderAction`, where it used to be dropped.
    #[test]
    fn toggling_beatmap_hitsounds_on_the_loader_reaches_the_app() {
        fn find(tree: &Tree, id: NodeId, needle: &str) -> Option<NodeId> {
            let n = tree.node(id);
            if n.name.contains(needle) || n.text.as_ref().is_some_and(|t| t.text.contains(needle)) {
                return Some(id);
            }
            tree.node(id).children.iter().find_map(|&c| find(tree, c, needle))
        }

        let mut flow = Flow::new(crate::skin::asset_dir());
        flow.begin_loader([1280.0, 720.0], &LoaderBeatmap::default(), &LoaderSettings::default(), LoaderConfig::default(), None, 0.0).unwrap();
        let run = flow.loader.as_mut().unwrap();
        // step past the entrance fade/scale so the settings rows are present and laid out (a clock jump in one
        // frame leaves the groups' auto-size rects behind their contents)
        for t in (0..=2000).step_by(50) {
            run.set_manual_clock(f64::from(t));
            run.frame();
        }
        // the text flow splits the label into word nodes, so the word itself is the landmark
        let node = find(&run.stage.tree, run.stage.tree.root(), "hitsounds").expect("the hitsounds checkbox label is in the loader tree");
        let quad = run.stage.tree.screen_space_draw_quad(node);
        let (x, y) = ((quad.tl.x + quad.br.x) / 2.0, (quad.tl.y + quad.br.y) / 2.0);
        run.mouse_move(x, y);
        let mut actions = run.frame();
        run.mouse_button(MouseButton::Left, true);
        actions.extend(run.frame());
        run.mouse_button(MouseButton::Left, false);
        actions.extend(run.frame());
        assert!(actions.contains(&LoaderAction::BeatmapHitsounds(false)), "the hitsounds toggle reached the app: {actions:?}");
    }

    /// The cursor leaving the window reaches the loader's framework input: hover clears
    /// (framework: `CursorInWindow` false), and the menu cursor sprite hides with no pointer position.
    #[test]
    fn the_cursor_leaving_the_loader_clears_hover() {
        let mut flow = Flow::new(crate::skin::asset_dir());
        flow.begin_loader([1280.0, 720.0], &LoaderBeatmap::default(), &LoaderSettings::default(), LoaderConfig::default(), None, 0.0).unwrap();
        let run = flow.loader.as_mut().unwrap();
        run.mouse_move(640.0, 360.0);
        run.frame();
        assert!(run.stage.input.state.cursor_in_window, "the cursor is in the window after a move");
        assert!(run.stage.cursor.pointer.is_some());
        run.mouse_leave();
        run.frame();
        assert!(!run.stage.input.state.cursor_in_window, "the cursor left the window");
        assert!(run.stage.input.hovered().is_empty(), "nothing stays hovered after the cursor left");
        assert!(run.stage.cursor.pointer.is_none(), "no pointer position remains for the cursor sprite");
    }

    #[test]
    fn the_level_moves_to_its_target() {
        let mut l = Level::new(1.0);
        l.go(100.0, 0.8, 200.0, Easing::None);
        assert_eq!(l.at(100.0), 1.0);
        assert!((l.at(200.0) - 0.9).abs() < 1e-6);
        assert!((l.at(400.0) - 0.8).abs() < 1e-6);
    }
}
