//! `PlayerLoader`: the screen between song select and the play. It shows the beatmap's metadata, lets the user change the visual, audio
//! and input settings of the play, loads the player and pushes it once it is ready and the user is not busy with the screen.
//!
//! lazer: osu.Game/Screens/Play/PlayerLoader.cs PlayerLoader (load, LoadComplete, OnEntering, OnResuming, OnSuspending, OnExiting,
//! LogoArriving, LogoSuspending, Update, ReadyForGameplay, contentIn, ContentOut, pushWhenLoaded, cancelLoad, prepareNewPlayer)
//!
//! The screen is headless: it changes the tree and tells the app what to do through [`PlayerLoaderEvent`]s. One frame, in this order
//! (`slice::PlayerLoaderSlice::step` is the reference):
//! 1. `screen.note_activity(t)` for the input of the frame, then the input (`InputManager::update`);
//! 2. `screen.update(tree, input, host, beat, reporter, t)`;
//! 3. `Tree::update`, then `screen.update_after_children(tree)` and one more `Tree::update` when it returns `true`;
//! 4. `screen.take_events()`: what the app acts on.
//!
//! The app's part of the loader: it answers [`PlayerLoaderEvent::PreparePlayer`] by loading the play (as `LoadComponentAsync` does) and
//! calls [`PlayerLoaderScreen::player_loaded`] when that is done; on [`PlayerLoaderEvent::Ready`] it starts the play.
//!
//! Not ported (the report lists them): the mute and low battery notifications, the score processing notice disclaimer (online), the
//! hold-to-exit button's hold logic (it is built, hidden while `allow_user_exit`), the high performance session, the leaderboard fetch,
//! the touch-device portrait mode, the timing graph of `BeatmapOffsetControl`.

use super::disclaimer::{disclaimer_texts, Disclaimer};
use super::events::*;
use super::metadata::MetadataDisplay;
use super::settings::{Groups, ReferenceScore};
use super::widgets::{Env, LoaderGlyphs, PURPLE};
use crate::hover::LastHoverPlayback;
use crate::hud::hold::HoldForMenuButton;
use crate::hud::textures::{install_icons, HudTextures};
use crate::main_menu::beat::BeatSource;
use crate::report::Reporter;
use crate::track_audio::{LoaderFilter, MAX_LOWPASS_CUTOFF};
use crate::sound::{add_skinnable_sound, SkinnableSound};
use crate::song_select::ui::*;
use osu_ui::*;
use std::path::Path;

/// `PlayerLoader.CONTENT_OUT_DURATION`
pub const CONTENT_OUT_DURATION: f64 = 300.0;
/// `PlayerLoader.BACKGROUND_BLUR`
const BACKGROUND_BLUR: f32 = 15.0;
/// `quick_restart_initial_delay`
const QUICK_RESTART_INITIAL_DELAY: f64 = 500.0;
/// `padding`
const PADDING: f32 = 25.0;
/// `new IdleTracker(1500)`
const IDLE_TIME: f64 = 1500.0;
/// `ScreenFooter.HEIGHT`
const FOOTER_HEIGHT: f32 = 50.0;

/// What the host tells the screen each frame (what `PlayerLoader` reads from the game around it).
#[derive(Clone, Copy, Debug)]
pub struct LoaderInput {
    /// `host.IsActive.Value`
    pub window_active: bool,
    /// `osuLogo?.IsHovered`
    pub logo_hovered: bool,
    /// the pointer drags the logo (`inputManager.DraggedDrawable is OsuLogo`)
    pub dragging_logo: bool,
    /// a focused overlay (settings, ...) or a child of one has the keyboard focus (`OsuFocusedOverlayContainer`)
    pub focused_overlay: bool,
}

impl Default for LoaderInput {
    fn default() -> LoaderInput {
        LoaderInput { window_active: true, logo_hovered: false, dragging_logo: false, focused_overlay: false }
    }
}

/// The pictures the loader draws, read from `.assets/lazer` once.
#[derive(Clone, Default)]
pub struct LoaderAssets {
    glyphs: Glyphs,
    textures: HudTextures,
    loader_glyphs: LoaderGlyphs,
}

impl LoaderAssets {
    pub fn load(assets: &Path) -> LoaderAssets {
        LoaderAssets { glyphs: Glyphs::load(assets), textures: HudTextures::load(assets), loader_glyphs: LoaderGlyphs::load(assets) }
    }
}

/// `CurrentPlayer?.LoadState`
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum PlayerState {
    None,
    Loading,
    Ready,
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Task {
    /// `Schedule(prepareNewPlayer)` at the end of the content's scale-in
    PrepareNewPlayer,
    /// the delegate of `pushWhenLoaded`'s `AddDelayed(..., 500)`
    PushPlayer,
}

/// The loader in the tree.
pub struct PlayerLoaderScreen {
    pub root: NodeId,
    content: NodeId,
    pub metadata: MetadataDisplay,
    disclaimers: NodeId,
    disclaimer_items: Vec<Disclaimer>,
    side: NodeId,
    pub groups: Groups,
    hold_container: NodeId,
    sample_restart: SkinnableSound,
    /// the two audio filters; `ContentOut`'s completion and `OnSuspending` both remove them, whichever comes first (lazer sets the field to null)
    filters: std::rc::Rc<std::cell::RefCell<Vec<NodeId>>>,
    env: Env,
    pub out: Outbox,
    textures: HudTextures,
    config: LoaderConfig,
    circulars: Circulars,
    hold_circulars: Vec<NodeId>,
    // the state of `PlayerLoader`
    scheduled: Vec<(f64, Task)>,
    /// the `ScheduledDelegate(pushWhenLoaded, PlayerPushDelay, 0)`: runs every update from its time on
    push_check_at: Option<f64>,
    /// `scheduledPushPlayer`: when the delayed push fires
    scheduled_push: Option<f64>,
    /// `pushSequence.Schedule(...)`: runs in the next update
    push_next_frame: bool,
    player: PlayerState,
    consumed: bool,
    quick_restart: bool,
    restart_count: u32,
    last_activity: f64,
    entered: bool,
    is_current: bool,
    late_built: bool,
    /// the settings pane's scroll container and the time of its last update
    pane_scroll: crate::results::scroll::Scroll,
    pane_scroll_time: Option<f64>,
    brightness_reduction: bool,
    last_background: Option<(bool, f32)>,
    last_user_blocked: bool,
    pane_active: bool,
    beatmap: LoaderBeatmap,
    black_layer: Option<NodeId>,
}

impl PlayerLoaderScreen {
    /// `new PlayerLoader(createPlayer)` loaded into `parent` (the screen stack's place). `assets` is `.assets/lazer`. `cover` is the
    /// beatmap's background texture.
    #[allow(clippy::too_many_arguments)]
    pub fn build(tree: &mut Tree, input: &mut InputManager, parent: NodeId, assets: &Path, beatmap: &LoaderBeatmap, settings: &LoaderSettings, config: LoaderConfig, cover: Option<Texture>, screen_width: f32) -> PlayerLoaderScreen {
        PlayerLoaderScreen::build_with(tree, input, parent, &LoaderAssets::load(assets), beatmap, settings, config, cover, screen_width)
    }

    /// `build` with the pictures already loaded (`LoaderAssets::load` once at start-up: reading them takes most of the time of a build).
    #[allow(clippy::too_many_arguments)]
    pub fn build_with(tree: &mut Tree, input: &mut InputManager, parent: NodeId, assets: &LoaderAssets, beatmap: &LoaderBeatmap, settings: &LoaderSettings, config: LoaderConfig, cover: Option<Texture>, _screen_width: f32) -> PlayerLoaderScreen {
        let out = Outbox::default();
        let circulars = Circulars::default();
        let glyphs = assets.glyphs.clone();
        let textures = assets.textures.clone();
        install_icons(&textures.icons);
        let env = Env { circulars: circulars.clone(), glyphs: assets.loader_glyphs.clone(), playback: LastHoverPlayback::default(), out: out.clone(), provider: PURPLE };

        let root = tree.add(parent, Kind::Container);
        tree.set_type_name(root, "PlayerLoader");
        tree.set_relative_size_axes(root, Axes::BOTH);
        tree.set_size(root, v2(1.0, 1.0));
        tree.set_anchor(root, Anchor::CENTRE);
        tree.set_origin(root, Anchor::CENTRE);
        // `HandlePositionalInput => true`: "Here because IsHovered will not update unless we do so."
        tree.set_input(root, InputProps { handle_positional_input: true, ..InputProps::DEFAULT });

        // `new ScrollAdjustsVolume()`
        let scroll_adjusts = tree.add(root, Kind::Container);
        tree.set_type_name(scroll_adjusts, "ScrollAdjustsVolume");
        tree.set_relative_size_axes(scroll_adjusts, Axes::BOTH);
        tree.set_size(scroll_adjusts, v2(1.0, 1.0));
        tree.set_input(scroll_adjusts, InputProps { handle_positional_input: true, ..InputProps::DEFAULT });
        let o = out.clone();
        input.set_handler(
            scroll_adjusts,
            Box::new(move |_tree, _ctx, ev| match &ev.kind {
                EventKind::Scroll { delta, precise } => {
                    if delta.y == 0.0 {
                        return false;
                    }
                    o.push(PlayerLoaderEvent::AdjustVolume { delta: delta.y, precise: *precise });
                    true
                }
                _ => false,
            }),
        );

        // `content = new LogoTrackingContainer { Anchor = Origin = Centre, RelativeSizeAxes = Both }`
        let content = tree.add(root, Kind::Container);
        tree.set_type_name(content, "LogoTrackingContainer");
        tree.set_relative_size_axes(content, Axes::BOTH);
        tree.set_size(content, v2(1.0, 1.0));
        tree.set_anchor(content, Anchor::CENTRE);
        tree.set_origin(content, Anchor::CENTRE);
        let metadata = MetadataDisplay::new(tree, &env, content, beatmap, &glyphs, &textures, cover);

        // `disclaimers`
        let disclaimers = tree.add(root, Kind::FillFlow);
        tree.set_anchor(disclaimers, Anchor::TOP_LEFT);
        tree.set_origin(disclaimers, Anchor::TOP_LEFT);
        tree.set_width(disclaimers, super::settings::CONTAINER_WIDTH + PADDING * 2.0);
        tree.set_direction(disclaimers, FillDirection::Vertical);
        tree.set_padding(disclaimers, MarginPadding::all(PADDING));
        tree.set_spacing(disclaimers, v2(20.0, 20.0));
        tree.set_auto_size_axes(disclaimers, Axes::Y);
        tree.set_auto_size_duration(disclaimers, 250.0);
        tree.set_auto_size_easing(disclaimers, Easing::OutQuint);

        // `sideContent`
        let side = tree.add(root, Kind::Grid);
        tree.set_anchor(side, Anchor::TOP_RIGHT);
        tree.set_origin(side, Anchor::TOP_RIGHT);
        tree.set_relative_size_axes(side, Axes::Y);
        tree.set_height(side, 1.0);
        tree.set_width(side, super::settings::CONTAINER_WIDTH + PADDING * 2.0);
        tree.set_padding(side, MarginPadding { bottom: FOOTER_HEIGHT, ..MarginPadding::default() });
        tree.set_grid_dimensions(side, &[Dimension::DISTRIBUTED, Dimension::AUTO_SIZE], &[Dimension::DISTRIBUTED]);
        // row 0: the scroll container with the settings
        let scroll = tree.add_grid_cell(side, 0, 0, Kind::Container);
        tree.set_type_name(scroll, "OsuScrollContainer");
        tree.set_relative_size_axes(scroll, Axes::BOTH);
        tree.set_size(scroll, v2(1.0, 1.0));
        // the `OsuScrollContainer` of the settings: the content and the scrollbar that fades in when the content is taller than the pane
        let pane_scroll = crate::results::scroll::Scroll::on(tree, input, scroll, false);
        let scroll_content = pane_scroll.content;
        // lazer: ScrollContainer.OnScroll (the vertical container takes the wheel while its content has alive children; the settings
        // inside that take the wheel themselves, such as an open dropdown, are deeper in the tree and get the event first)
        {
            let h = pane_scroll.handle.clone();
            input.set_handler(
                scroll,
                Box::new(move |tree, _ctx, e| match e.kind {
                    EventKind::Scroll { delta, precise } => {
                        if tree.node(scroll_content).alive.is_empty() {
                            return false;
                        }
                        h.wheel(delta, precise)
                    }
                    _ => h.handle(tree, e),
                }),
            );
        }
        tree.set_width(scroll_content, 1.0);
        tree.set_masking(scroll, true);
        tree.set_corner_radius(scroll, 0.0);
        let settings_flow = tree.add(scroll_content, Kind::FillFlow);
        tree.set_auto_size_axes(settings_flow, Axes::BOTH);
        tree.set_direction(settings_flow, FillDirection::Vertical);
        tree.set_spacing(settings_flow, v2(0.0, 20.0));
        tree.set_padding(settings_flow, MarginPadding { left: PADDING, right: PADDING, top: PADDING, bottom: PADDING });
        let groups = Groups::new(tree, input, &env, settings_flow, settings, &config, &out);
        // row 1: the hold-to-exit button (`Alpha = holdForMenuExitButton ? 1 : 0`)
        let hold_container = tree.add_grid_cell(side, 1, 0, Kind::Container);
        tree.set_anchor(hold_container, Anchor::TOP_RIGHT);
        tree.set_origin(hold_container, Anchor::TOP_RIGHT);
        tree.set_alpha(hold_container, if config.allow_user_exit { 0.0 } else { 1.0 });
        tree.set_auto_size_axes(hold_container, Axes::BOTH);
        let mut hold_circulars = Vec::new();
        let hold = HoldForMenuButton::add(tree, hold_container, &mut hold_circulars);
        tree.set_margin(hold.root, MarginPadding { top: 20.0, left: PADDING, right: PADDING, bottom: PADDING });
        tree.set_alpha(hold.root, 1.0);

        let idle = tree.add(root, Kind::Container);
        tree.set_type_name(idle, "IdleTracker");
        tree.set_relative_size_axes(idle, Axes::BOTH);
        tree.set_size(idle, v2(1.0, 1.0));
        let sample_restart = add_skinnable_sound(tree, root, "Gameplay/restart");

        // the disclaimers (`load`)
        let mut disclaimer_items = Vec::new();
        for (title, body) in disclaimer_texts(beatmap) {
            disclaimer_items.push(Disclaimer::new(tree, input, &env, disclaimers, title, body));
        }

        PlayerLoaderScreen {
            root,
            content,
            metadata,
            disclaimers,
            disclaimer_items,
            side,
            groups,
            hold_container,
            sample_restart,
            filters: Default::default(),
            env,
            out,
            textures,
            config,
            circulars,
            hold_circulars,
            scheduled: Vec::new(),
            push_check_at: None,
            scheduled_push: None,
            push_next_frame: false,
            player: PlayerState::None,
            consumed: false,
            quick_restart: config.quick_restart,
            restart_count: 0,
            last_activity: 0.0,
            entered: false,
            is_current: true,
            late_built: false,
            pane_scroll,
            pane_scroll_time: None,
            brightness_reduction: false,
            last_background: None,
            last_user_blocked: false,
            pane_active: true,
            beatmap: beatmap.clone(),
            black_layer: None,
        }
    }

    /// `PlayerPushDelay`: `1800 + disclaimers.Count * 500`
    pub fn player_push_delay(&self) -> f64 {
        1800.0 + self.disclaimer_items.len() as f64 * 500.0
    }

    /// The least time between `enter` and the play (gameplay's first frame) when everything is ready: the push check waits for
    /// `PlayerPushDelay`, then the push waits 500 ms, then one frame. The report quotes it.
    pub fn minimum_time(&self) -> f64 {
        if self.config.skip_waiting || self.config.fast || self.config.quick_restart {
            0.0
        } else if self.config.resuming {
            650.0 + 500.0
        } else {
            self.player_push_delay() + 500.0
        }
    }

    /// A loader duration under fast mode: 0 when `config.fast`, `ms` unchanged otherwise.
    fn dur(&self, ms: f64) -> f64 {
        if self.config.fast { 0.0 } else { ms }
    }

    pub fn take_events(&self) -> Vec<PlayerLoaderEvent> {
        self.out.take()
    }

    pub fn node(&self) -> NodeId {
        self.root
    }

    /// The player returned to this loader through PrepareLoaderForRestart.
    pub fn resuming(&self) -> bool {
        self.restart_count > 0
    }

    pub fn quick_restart(&self) -> bool {
        self.quick_restart
    }

    /// Input of any kind (mouse move, key, scroll): `IdleTracker.updateLastInteractionTime`.
    pub fn note_activity(&mut self, time: f64) {
        self.last_activity = time;
    }

    fn is_idle(&self, now: f64) -> bool {
        now - self.last_activity > IDLE_TIME
    }

    // ---- screen handling ----

    /// `OnEntering`
    pub fn enter(&mut self, tree: &mut Tree, now: f64) {
        self.entered = true;
        self.last_activity = now;
        self.out.push(PlayerLoaderEvent::TrackVolume { value: 1.0, duration: 0.0, easing: Easing::None });
        if self.config.skip_waiting {
            // the optional practice path: no animations, no waiting. The player is asked for at once and pushed when it is there.
            self.out.push(PlayerLoaderEvent::PreparePlayer { quick_restart: true });
            self.player = PlayerState::Loading;
            tree.set_alpha(self.root, 0.0);
            return;
        }
        // Start side content off-screen.
        let dw = super::settings::CONTAINER_WIDTH + PADDING * 2.0;
        tree.apply_op(self.disclaimers, Op::MoveToX { x: -dw, duration: 0.0, easing: Easing::None });
        tree.apply_op(self.side, Op::MoveToX { x: dw, duration: 0.0, easing: Easing::None });
        tree.apply_op(self.content, Op::ScaleTo { scale: v2(0.7, 0.7), duration: 0.0, easing: Easing::None });
        if self.config.resuming || self.quick_restart {
            // lazer: PlayerLoader.cs PlayerLoader.OnResuming. The host rebuilt the loader while
            // lazer kept it suspended, with its content hidden and the debounce already running.
            tree.set_alpha(self.metadata.root, 1.0);
            tree.set_alpha(self.content, 0.0);
            self.resume(tree, now, self.quick_restart);
            return;
        }
        // MetadataInfo.Delay(metadata_delay).FadeIn(500, OutQuint)
        let s = tree.delay(self.metadata.root, self.dur(500.0));
        tree.seq_append_op(s, Op::FadeIn { duration: self.dur(500.0), easing: Easing::OutQuint });
        self.content_in(tree, now, self.dur(500.0 + 250.0));
        // after an initial delay, start the debounced load check (fast mode: at once, no minimum display time)
        self.push_check_at = Some(now + self.dur(self.player_push_delay()));
        // The host handles showMuteWarningIfNeeded on entry. This offline screen has no battery warning.
    }

    /// `contentIn`
    fn content_in(&mut self, tree: &mut Tree, now: f64, delay_before_side_displays: f64) {
        self.metadata.set_loading(tree, true);
        if self.quick_restart {
            // A quick restart starts by triggering a fade to black
            let black = tree.add_with_depth(self.root, Kind::Box, f32::MAX);
            tree.set_colour(black, ColourInfo::from_color4(Color4::BLACK));
            tree.set_relative_size_axes(black, Axes::BOTH);
            tree.set_size(black, v2(1.0, 1.0));
            let s = tree.delay(black, self.dur(50.0));
            tree.seq_append_op(s, Op::FadeOut { duration: self.dur(5000.0), easing: Easing::OutQuint });
            self.black_layer = Some(black);
            self.prepare_new_player();
            let s = tree.delay(self.content, self.dur(QUICK_RESTART_INITIAL_DELAY));
            let s = tree.seq_append_op(s, Op::ScaleTo { scale: v2(1.0, 1.0), duration: 0.0, easing: Easing::None });
            tree.seq_append_op(s, Op::FadeInFromZero { duration: self.dur(500.0), easing: Easing::OutQuint });
        } else {
            tree.apply_op(self.content, Op::FadeInFromZero { duration: self.dur(500.0), easing: Easing::OutQuint });
            let s = tree.apply_op(self.content, Op::ScaleTo { scale: v2(0.7, 0.7), duration: 0.0, easing: Easing::None });
            let s = tree.seq_append_op(s, Op::ScaleTo { scale: v2(1.0, 1.0), duration: self.dur(650.0), easing: Easing::OutQuint });
            let _ = s;
            // `.Then().Schedule(prepareNewPlayer)` (fast mode: now, after the instant scale-in)
            self.scheduled.push((now + self.dur(650.0), Task::PrepareNewPlayer));
            // using (BeginDelayedSequence(delayBeforeSideDisplays))
            for n in [self.side, self.disclaimers] {
                let s = tree.delay(n, delay_before_side_displays);
                let s = tree.seq_append_op(s, Op::FadeInFromZero { duration: self.dur(500.0), easing: Easing::Out });
                tree.seq_append_op(s, Op::MoveToX { x: 0.0, duration: self.dur(500.0), easing: Easing::OutQuint });
            }
        }
        // AddRangeInternal(lowPassFilter, highPassFilter): two `AudioFilter` components
        for _ in 0..2 {
            let f = tree.add(self.root, Kind::Container);
            tree.set_type_name(f, "AudioFilter");
            self.filters.borrow_mut().push(f);
        }
        // lazer: PlayerLoader.contentIn: lowPassFilter.CutoffTo(1000, 650, Easing.OutQuint)
        self.out.push(PlayerLoaderEvent::Filters(LoaderFilter::LowPass { cutoff: 1000, duration: self.dur(650.0), easing: Easing::OutQuint }));
        // highPassFilter.CutoffTo(300).Then().CutoffTo(0, 1250)
        self.out.push(PlayerLoaderEvent::Filters(LoaderFilter::HighPass { cutoff: 300, duration: 0.0, easing: Easing::None }));
        self.out.push(PlayerLoaderEvent::Filters(LoaderFilter::ThenHighPass { cutoff: 0, duration: self.dur(1250.0), easing: Easing::None }));
        // ApplyToBackground(b => b.FadeColour(Color4.White, 800, Easing.OutQuint))
        self.out.push(PlayerLoaderEvent::Background(BackgroundRequest::Brightness { value: 1.0, duration: self.dur(800.0), easing: Easing::OutQuint }));
    }

    /// `ContentOut`
    fn content_out(&mut self, tree: &mut Tree) {
        tree.apply_op(self.content, Op::ScaleTo { scale: v2(0.7, 0.7), duration: self.dur(CONTENT_OUT_DURATION * 2.0), easing: Easing::OutQuint });
        let s = tree.apply_op(self.content, Op::FadeOut { duration: self.dur(CONTENT_OUT_DURATION), easing: Easing::OutQuint });
        // OnComplete: the filters are removed (`RemoveAndDisposeImmediately`)
        let filters = self.filters.clone();
        let out = self.out.clone();
        tree.seq_on_complete(s, move |tree, _| {
            for f in filters.borrow_mut().drain(..) {
                tree.remove(f);
            }
            out.push(PlayerLoaderEvent::Filters(LoaderFilter::Remove));
        });
        let dw = super::settings::CONTAINER_WIDTH + PADDING * 2.0;
        tree.apply_op(self.disclaimers, Op::FadeOut { duration: self.dur(CONTENT_OUT_DURATION), easing: Easing::Out });
        tree.apply_op(self.disclaimers, Op::MoveToX { x: -dw, duration: self.dur(CONTENT_OUT_DURATION * 2.0), easing: Easing::OutQuint });
        tree.apply_op(self.side, Op::FadeOut { duration: self.dur(CONTENT_OUT_DURATION), easing: Easing::OutQuint });
        tree.apply_op(self.side, Op::MoveToX { x: dw, duration: self.dur(CONTENT_OUT_DURATION * 2.0), easing: Easing::OutQuint });
        // lowPassFilter?.CutoffTo(AudioFilter.MAX_LOWPASS_CUTOFF, CONTENT_OUT_DURATION); highPassFilter?.CutoffTo(0, CONTENT_OUT_DURATION)
        self.out.push(PlayerLoaderEvent::Filters(LoaderFilter::LowPass { cutoff: MAX_LOWPASS_CUTOFF, duration: self.dur(CONTENT_OUT_DURATION), easing: Easing::None }));
        self.out.push(PlayerLoaderEvent::Filters(LoaderFilter::HighPass { cutoff: 0, duration: self.dur(CONTENT_OUT_DURATION), easing: Easing::None }));
    }

    /// `OnExiting`: the screen leaves (Back, or a play that failed to load).
    pub fn exit(&mut self, tree: &mut Tree, now: f64) {
        if !self.is_current {
            return;
        }
        self.cancel_load();
        self.content_out(tree);
        if let Some(b) = self.black_layer.take() {
            tree.apply_op(b, Op::FadeOut { duration: self.dur(100.0), easing: Easing::OutQuint });
        }
        // lazer: PlayerLoader.cs PlayerLoader.OnExiting
        tree.set_always_present(self.root, true);
        // `this.Delay(CONTENT_OUT_DURATION).FadeOut()`
        let s = tree.delay(self.root, self.dur(CONTENT_OUT_DURATION));
        tree.seq_append_op(s, Op::FadeOut { duration: 0.0, easing: Easing::None });
        self.set_brightness_reduction(false);
        // `Beatmap.Value.Track.RemoveAdjustment(AdjustableProperty.Volume, volumeAdjustment)`
        self.out.push(PlayerLoaderEvent::TrackVolume { value: 1.0, duration: 0.0, easing: Easing::None });
        self.is_current = false;
        self.scheduled.clear();
        self.push_check_at = None;
        self.push_next_frame = false;
        let _ = now;
        self.out.push(PlayerLoaderEvent::Back);
    }

    /// The user asks to leave (the Back action): lazer's `ScreenStack` exits the loader.
    pub fn back(&mut self, tree: &mut Tree, now: f64) {
        if self.is_current {
            // lazer: OsuScreen.cs OsuScreen.OnExiting: the loader is still `ValidForResume` while it waits (a failed load clears it
            // first and goes through `exit` alone, with no sound)
            self.out.push(PlayerLoaderEvent::Sound(crate::report::screen_back()));
            self.exit(tree, now);
        }
    }

    /// `OnSuspending`: the play is pushed on top.
    fn suspend(&mut self, tree: &mut Tree) {
        if let Some(b) = self.black_layer.take() {
            tree.apply_op(b, Op::FadeOut { duration: self.dur(500.0), easing: Easing::OutQuint });
            tree.expire(b, false);
        }
        self.set_brightness_reduction(false);
        // we're moving to player, so a period of silence is upcoming
        self.out.push(PlayerLoaderEvent::TrackStop);
        self.out.push(PlayerLoaderEvent::TrackVolume { value: 1.0, duration: 0.0, easing: Easing::None });
        for f in self.filters.borrow_mut().drain(..) {
            tree.remove(f);
        }
        // lowPassFilter?.RemoveAndDisposeImmediately(); highPassFilter?.RemoveAndDisposeImmediately()
        self.out.push(PlayerLoaderEvent::Filters(LoaderFilter::Remove));
    }

    /// `OnResuming`: the play asked for a retry (`PrepareLoaderForRestart`). `quick` is a quick restart (`QuickRestart`).
    pub fn resume(&mut self, tree: &mut Tree, now: f64, quick: bool) {
        self.quick_restart = quick;
        self.is_current = true;
        // prepare for a retry
        self.player = PlayerState::None;
        self.consumed = false;
        // a pending push belongs to the previous entry
        self.push_next_frame = false;
        self.cancel_load();
        self.push_check_at.get_or_insert(now);
        self.restart_count += 1;
        let mut p = crate::report::Pending::default();
        self.out.play(&mut p, "Gameplay/restart", 1.0);
        let _ = p;
        self.content_in(tree, now, 0.0);
        tree.apply_op(self.root, Op::FadeIn { duration: 0.0, easing: Easing::None });
        // the check delegate keeps running (`this will continue to execute even after resuming back on restart`)
        self.push_check_at = Some(now);
    }

    // The host owns the shared logo and tracks metadata.facade (lazer_flow::LoaderRun).

    // ---- loading the player ----

    /// `prepareNewPlayer`
    fn prepare_new_player(&mut self) {
        if !self.is_current {
            return;
        }
        self.player = PlayerState::Loading;
        self.out.push(PlayerLoaderEvent::PreparePlayer { quick_restart: self.quick_restart });
    }

    /// `LoadComponentAsync(CurrentPlayer, _ => { MetadataInfo.Loading = false; OnPlayerLoaded(); })`: the app's play is loaded.
    pub fn player_loaded(&mut self, tree: &mut Tree) {
        if self.player == PlayerState::Loading {
            self.player = PlayerState::Ready;
            self.metadata.set_loading(tree, false);
        }
    }

    /// The difficulty cache has the beatmap's star rating (lazer computes it in the background; the display shows nothing until then).
    pub fn set_star_rating(&mut self, tree: &mut Tree, stars: f64) {
        self.metadata.set_star_rating(tree, stars);
    }

    fn cancel_load(&mut self) {
        self.scheduled_push = None;
        self.scheduled.retain(|(_, t)| *t != Task::PushPlayer);
    }

    /// `WindowShouldBeActiveForGameplayStart`: fast mode bypasses the hover/idle/drag/overlay waits below, never this
    /// (unless the host opted out with `require_active_window: false`, e.g. a scripted run).
    fn window_allows_push(&self, host: &LoaderInput) -> bool {
        !self.config.require_active_window || host.window_active
    }

    /// `ReadyForGameplay`
    fn ready_for_gameplay(&self, input: &InputManager, host: &LoaderInput, now: f64) -> bool {
        self.window_allows_push(host)
            // not ready if the user is hovering one of the panes (logo is excluded), unless they are idle.
            && (input.hovered().contains(&self.root) || host.logo_hovered || self.is_idle(now))
            // not ready if the user is dragging a slider or otherwise.
            && (input.dragged().is_none() || host.dragging_logo)
            // not ready if a focused overlay is visible, like settings.
            && !host.focused_overlay
    }

    /// `pushWhenLoaded`
    fn push_when_loaded(&mut self, tree: &Tree, input: &InputManager, host: &LoaderInput, now: f64) {
        if !self.is_current {
            return;
        }
        let ready_for_push = !self.consumed
            // don't push unless the player is completely loaded
            && self.player == PlayerState::Ready
            // don't push unless the player is ready to start gameplay (fast mode: as soon as it is loaded,
            // but the active-window requirement still applies there)
            && self.window_allows_push(host)
            && (self.config.fast || self.ready_for_gameplay(input, host, now));
        if !ready_for_push {
            // as the pushDebounce below has a delay, we need to keep checking and cancel a future debounce if we become unready
            self.cancel_load();
            return;
        }
        // if a push has already been scheduled, no further action is required.
        if self.scheduled_push.is_some() {
            return;
        }
        // When a quick restart is activated, the metadata content will display some time later if it's taking too long.
        // Fast mode: no wait at all, the play is pushed the frame it is ready.
        let delay = if self.config.fast || self.quick_restart && tree.node(self.content).alpha == 0.0 { 0.0 } else { 500.0 };
        self.scheduled_push = Some(now + delay);
        self.scheduled.push((now + delay, Task::PushPlayer));
    }

    // ---- background ----

    fn set_brightness_reduction(&mut self, value: bool) {
        if value == self.brightness_reduction {
            return;
        }
        self.brightness_reduction = value;
        self.out.push(PlayerLoaderEvent::Background(BackgroundRequest::Brightness { value: if value { 0.8 } else { 1.0 }, duration: 200.0, easing: Easing::None }));
    }

    fn apply_background(&mut self, ignore: bool, blur: f32) {
        if self.last_background != Some((ignore, blur)) {
            self.last_background = Some((ignore, blur));
            self.out.push(PlayerLoaderEvent::Background(BackgroundRequest::Settings { ignore_user_settings: ignore, blur }));
        }
    }

    // ---- the frame ----

    /// The pane's children update while the pane is on the screen: `CompositeDrawable.UpdateSubTree` skips the children of a composite that
    /// `IsMaskedAway` (the result of the frame before) says is off the screen. osu-ui does the same to the tree; this says whether the parts
    /// of the pane that osu-ui does not hold (their `Update` methods, run by `update_pane`) run this frame as well.
    fn update_pane_active(&mut self, tree: &Tree) {
        // lazer: osu.Framework CompositeDrawable.RequiresChildrenUpdate / Drawable.IsMaskedAway
        self.pane_active = tree.updates_children(self.side);    }

    /// `Update` of the screen and of what lives in it. `beat` is the beat source of the syncers (the menu music, or the idle clock).
    pub fn update(&mut self, tree: &mut Tree, input: &InputManager, host: &LoaderInput, beat: &BeatSource, rep: &mut dyn Reporter, now: f64) {
        self.update_pane_active(tree);
        // `pushSequence.Schedule(...)`: a transform of the screen (`this.Delay(0)`) that the frame after the push was scheduled applies
        if self.push_next_frame {
            if !self.is_current {
                self.push_next_frame = false;
            } else if self.window_allows_push(host) {
                self.push_next_frame = false;
                self.is_current = false;
                self.suspend(tree);
                self.out.push(PlayerLoaderEvent::Ready);
            }
            // else: the window went inactive after `push_player` consumed the player and ran `content_out`.
            // That cannot be un-done cleanly, so hold the pending push and emit `Ready` on the first frame
            // the window is active again.
        }
        // Hiding the loader skips the pointer wait. Fast mode still needs focus before starting play.
        if self.config.skip_waiting && self.is_current && !self.consumed && self.player == PlayerState::Ready
            && (!self.config.fast || self.window_allows_push(host))
        {
            self.consumed = true;
            self.is_current = false;
            self.content_out(tree);
            self.suspend(tree);
            self.out.push(PlayerLoaderEvent::Ready);
        }
        // the scheduler: `Scheduler.Update`
        let mut due: Vec<Task> = Vec::new();
        self.scheduled.retain(|(at, t)| {
            if *at <= now {
                due.push(*t);
                false
            } else {
                true
            }
        });
        for t in due {
            match t {
                Task::PrepareNewPlayer => self.prepare_new_player(),
                Task::PushPlayer => self.push_player(tree, host),
            }
        }

        // PlayerLoader.Update
        if self.is_current {
            let ready = self.ready_for_gameplay(input, host, now);
            let blocked = !ready && self.player == PlayerState::Ready;
            self.metadata.set_user_blocked(tree, blocked);
            if blocked != self.last_user_blocked {
                self.last_user_blocked = blocked;
                self.out.push(PlayerLoaderEvent::UserBlocked(blocked));
            }
            // We need to perform this check here rather than in OnHover as any number of children of VisualSettings may also be handling
            // the hover events.
            if input.hovered().contains(&self.groups.visual.root) || self.quick_restart {
                self.apply_background(false, 0.0);
                self.set_brightness_reduction(false);
            } else {
                self.apply_background(true, BACKGROUND_BLUR);
                self.set_brightness_reduction(true);
            }
            // the debounced load check
            if let Some(at) = self.push_check_at
                && now >= at
            {
                self.push_when_loaded(tree, input, host, now);
            }
        }

        // the children
        if !self.metadata.is_loaded() && tree.node(self.metadata.root).is_present() {
            self.metadata.load_complete(tree, &self.env, &self.textures);
        }
        self.metadata.update(tree, beat, now, rep);
        for d in &self.disclaimer_items {
            d.update(tree);
        }
        if self.pane_active {
            self.update_pane(tree, input, now);
        }
        self.circulars.update(tree);
        if self.pane_active && tree.node(self.hold_container).alpha > 0.0 {
            crate::hud::util::update_circulars(tree, &self.hold_circulars);
        }
    }

    fn update_pane(&mut self, tree: &mut Tree, input: &InputManager, now: f64) {
        let pane_now = now;
        let mouse = input.state.mouse_position;
        let dragged = input.dragged();
        let g = &mut self.groups;
        for grp in [&mut g.visual, &mut g.audio, &mut g.input] {
            let inside = dragged.map(|d| tree.is_rooted_at(d, grp.root)).unwrap_or(false);
            grp.load_complete(tree, pane_now, mouse, inside);
            grp.update(tree, pane_now, mouse, inside);
        }
        for s in &g.sliders {
            s.update(tree, pane_now);
        }
        for c in &g.checks {
            c.update(tree, pane_now);
        }
        g.offset.update(tree, pane_now);
    }

    /// `UpdateAfterChildren` of the screen's parts. Returns whether the tree needs another update.
    pub fn update_after_children(&mut self, tree: &mut Tree, now: f64) -> bool {
        let first = !self.late_built;
        if first {
            self.late_built = true;
            self.groups.late_build(tree);
        }
        if self.pane_active {
            for s in &self.groups.sliders {
                s.update_after_children(tree);
            }
            self.groups.offset.item.update_after_children(tree);
        }
        let elapsed = self.pane_scroll_time.map_or(0.0, |t| now - t);
        self.pane_scroll_time = Some(now);
        self.pane_scroll.update_after_children(tree, elapsed);
        self.metadata.update_after_children(tree);
        self.circulars.update(tree);
        !first
    }

    /// The delayed push fired (`scheduledPushPlayer`'s action): the point of no return.
    fn push_player(&mut self, tree: &mut Tree, host: &LoaderInput) {
        self.scheduled_push = None;
        if !self.is_current || self.consumed || self.player != PlayerState::Ready {
            return;
        }
        if !self.window_allows_push(host) {
            // The window went inactive after the push was scheduled. Stop before consuming the player, so the next
            // `push_when_loaded` on refocus schedules it again at once (the scheduler runs before that check in a
            // frame, so it cannot catch this on its own).
            return;
        }
        // consumePlayer()
        self.consumed = true;
        self.content_out(tree);
        // `this.TransformBindableTo(volumeAdjustment, 0, CONTENT_OUT_DURATION, Easing.OutCubic)`
        self.out.push(PlayerLoaderEvent::TrackVolume { value: 0.0, duration: self.dur(CONTENT_OUT_DURATION), easing: Easing::OutCubic });
        // `pushSequence.Schedule(push)`: the next update
        self.push_next_frame = true;
    }

    // ---- what the app tells the screen ----

    /// `BeatmapOffsetControl.OnPressed(IncreaseOffset / DecreaseOffset)`: 1 ms
    pub fn adjust_offset(&self, delta: f64) -> bool {
        self.groups.offset.adjust(delta)
    }

    /// `ReferenceScore` of the offset control: the last play of this beatmap
    pub fn set_reference_score(&mut self, tree: &mut Tree, input: &mut InputManager, score: Option<ReferenceScore>) {
        self.groups.offset.set_reference_score(tree, input, &self.env, score);
        self.groups.offset.wire_calibrate(input);
    }

    pub fn hold_container(&self) -> NodeId {
        self.hold_container
    }

    pub fn sample_restart(&self) -> SkinnableSound {
        self.sample_restart
    }

    pub fn beatmap(&self) -> &LoaderBeatmap {
        &self.beatmap
    }
}

#[cfg(test)]
mod transition_tests {
    use super::*;

    #[test]
    fn loader_exit_moves_and_fades_children_in_parallel() {
        let mut tree = Tree::new();
        let mut input = InputManager::new();
        let root = tree.root();
        tree.set_size(root, v2(1366.0, 768.0));
        let mut loader = PlayerLoaderScreen::build(
            &mut tree, &mut input, root, Path::new(""), &LoaderBeatmap::default(),
            &LoaderSettings::default(), LoaderConfig::default(), None, 1366.0,
        );
        let side_x = tree.node(loader.side).position.x;
        let side_width = super::super::settings::CONTAINER_WIDTH + PADDING * 2.0;
        loader.exit(&mut tree, 0.0);
        tree.set_clock_time(ClockId(0), 150.0);
        tree.update();
        assert_eq!(tree.node(loader.root).alpha, 1.0);
        assert_eq!(tree.node(loader.content).alpha, 0.03125);
        assert!((tree.node(loader.content).scale.x - 0.7711914).abs() < 1e-6);
        assert!(tree.node(loader.side).position.x > side_x);
        assert!((tree.node(loader.side).position.x - (side_x + (side_width - side_x) * 0.7626953)).abs() < 1e-4);
        assert!(tree.node(loader.disclaimers).position.x < 0.0);
        tree.set_clock_time(ClockId(0), 300.0);
        tree.update();
        assert_eq!(tree.node(loader.root).alpha, 0.0);
    }

    /// Drives a loader entered at 0: returns the time its `Ready` event arrives (the play is pushed), with the
    /// play marked loaded the moment the loader asks for it. `None` if no push happens by `until`.
    fn push_time(config: LoaderConfig, until: f64) -> Option<f64> {
        // Four updates per timestamp let the immediate path prepare, schedule, push and emit Ready.
        drive_loader(config, (0..=until as usize).step_by(50).flat_map(|t| [(t as f64, true); 4]))
    }

    #[test]
    fn retry_resumes_the_loader_without_repeating_its_initial_delay() {
        let quick = LoaderConfig { resuming: true, quick_restart: true, ..LoaderConfig::default() };
        let normal = LoaderConfig { resuming: true, ..LoaderConfig::default() };
        assert!(push_time(quick, 1000.0).is_some_and(|t| t < QUICK_RESTART_INITIAL_DELAY));
        assert_eq!(push_time(normal, 2000.0), Some(1150.0));
    }

    #[test]
    fn fast_mode_pushes_the_play_as_soon_as_it_is_loaded() {
        // off: the loader holds for its push delay and the 500 ms push wait, as lazer does
        let normal = push_time(LoaderConfig::default(), 10_000.0).expect("the normal loader pushes eventually");
        assert!(normal >= 1800.0, "normal loader pushed at {normal} ms, before its minimum display time");
        // on: asked for at once and pushed in the first frames, with no minimum display time
        let fast = push_time(LoaderConfig { fast: true, ..LoaderConfig::default() }, 10_000.0).expect("the fast loader pushes");
        assert_eq!(fast, 0.0, "fast loader held the play until {fast} ms");
    }

    #[test]
    fn fast_mode_has_no_minimum_display_time() {
        let build = |config: LoaderConfig| {
            let mut tree = Tree::new();
            let mut input = InputManager::new();
            let root = tree.root();
            PlayerLoaderScreen::build(&mut tree, &mut input, root, Path::new(""), &LoaderBeatmap::default(), &LoaderSettings::default(), config, None, 1366.0)
        };
        assert!(build(LoaderConfig::default()).minimum_time() > 0.0);
        assert_eq!(build(LoaderConfig { fast: true, ..LoaderConfig::default() }).minimum_time(), 0.0);
    }

    /// One frame per 16 ms tick (so a window flip can land between the frames of the push chain: prepare, schedule,
    /// push, ready), with `active(frame)` for the window on that frame. Returns the time of the `Ready` event.
    fn ready_time_frames(config: LoaderConfig, active: impl Fn(usize) -> bool, max_frames: usize) -> Option<f64> {
        drive_loader(config, (0..max_frames).map(|frame| (frame as f64 * 16.0, active(frame))))
    }

    fn drive_loader(config: LoaderConfig, frames: impl Iterator<Item = (f64, bool)>) -> Option<f64> {
        let mut tree = Tree::new();
        let mut input = InputManager::new();
        let root = tree.root();
        tree.set_size(root, v2(1366.0, 768.0));
        let mut loader = PlayerLoaderScreen::build(&mut tree, &mut input, root, Path::new(""), &LoaderBeatmap::default(), &LoaderSettings::default(), config, None, 1366.0);
        let beat = BeatSource::default();
        let mut rep = crate::report::Pending::default();
        let mut host = LoaderInput::default();
        loader.enter(&mut tree, 0.0);
        tree.update();
        // The player has their pointer in the central play area. An absent pointer
        // blocks ReadyForGameplay until the 1.5 second idle timeout.
        input.update(&mut tree, 0.0, &[Input::MouseMove(v2(683.0, 384.0))]);
        for (t, active) in frames {
            host.window_active = active;
            tree.set_clock_time(ClockId(0), t);
            loader.update(&mut tree, &input, &host, &beat, &mut rep, t);
            tree.update();
            let events = loader.take_events();
            if events.iter().any(|e| matches!(e, PlayerLoaderEvent::PreparePlayer { .. })) {
                loader.player_loaded(&mut tree);
            }
            if events.iter().any(|e| matches!(e, PlayerLoaderEvent::Ready)) {
                return Some(t);
            }
        }
        None
    }

    #[test]
    fn fast_mode_waits_for_the_window_and_pushes_at_once_on_refocus() {
        // inactive until frame 20 (320 ms): no push in between, and no 500 ms debounce after the refocus either
        let ready = ready_time_frames(LoaderConfig { fast: true, ..LoaderConfig::default() }, |f| f >= 20, 200).expect("the fast loader pushes once the window is active");
        assert!((320.0..=368.0).contains(&ready), "fast loader pushed at {ready} ms, not promptly on refocus at 320 ms");
    }

    #[test]
    fn fast_mode_hidden_loader_still_waits_for_focus() {
        let cfg = LoaderConfig { fast: true, skip_waiting: true, ..LoaderConfig::default() };
        assert_eq!(ready_time_frames(cfg, |f| f >= 20, 30), Some(320.0));
    }

    #[test]
    fn fast_mode_scripted_opt_out_pushes_with_an_inactive_window() {
        // `require_active_window: false` (a scripted run): the window state does not hold the play
        let cfg = LoaderConfig { fast: true, require_active_window: false, ..LoaderConfig::default() };
        let ready = ready_time_frames(cfg, |_| false, 200).expect("the scripted fast loader pushes");
        assert_eq!(ready, 48.0, "scripted fast loader held the play until {ready} ms");
    }

    #[test]
    fn fast_mode_window_loss_after_the_push_is_scheduled_does_not_start_the_play() {
        // active for the prepare frame (0) and the scheduling frame (1), inactive from the frame the scheduled push
        // fires (2) until frame 12 (192 ms): the play must not start in between, and must start promptly on refocus
        let ready = ready_time_frames(LoaderConfig { fast: true, ..LoaderConfig::default() }, |f| !(2..12).contains(&f), 200).expect("the fast loader pushes on refocus");
        assert!((192.0..=240.0).contains(&ready), "fast loader pushed at {ready} ms");
    }

    #[test]
    fn fast_mode_window_loss_before_ready_is_emitted_holds_the_push_until_refocus() {
        // active through the frame the push fires (2), inactive on the frame `Ready` would be emitted (3) until
        // frame 13 (208 ms): the pending push is held, then emitted on the refocus
        let ready = ready_time_frames(LoaderConfig { fast: true, ..LoaderConfig::default() }, |f| !(3..13).contains(&f), 200).expect("the fast loader pushes on refocus");
        assert!((208.0..=256.0).contains(&ready), "fast loader pushed at {ready} ms");
    }

    #[test]
    fn normal_mode_still_waits_for_the_window_and_the_debounce_after_it() {
        // inactive until frame 200 (3200 ms): the 500 ms push debounce runs from the refocus, as in lazer
        let ready = ready_time_frames(LoaderConfig::default(), |f| f >= 200, 400).expect("the normal loader pushes eventually");
        assert!((3700.0..=3800.0).contains(&ready), "normal loader pushed at {ready} ms");
    }
}
