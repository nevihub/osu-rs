//! The overlay of a watched replay (`ReplayPlayer`: Auto mod and `.osr` replays): the scrolling "Watching <user> play <map> on <date>"
//! message, the settings drawer at the right edge with its cog button, and the `PlaybackSettings` group (seek and step buttons,
//! play / pause, playback speed), on `osu-ui`.
//!
//! lazer: osu.Game/Screens/Play/HUD/ReplayOverlay.cs, HUD/ReplaySettingsOverlay.cs, ScrollingMessage.cs,
//! PlayerSettings/PlaybackSettings.cs, ReplayPlayer.cs (`load`, `SeekInDirection`, `StepFrame`),
//! osu.Game/Graphics/Containers/ExpandingContainer.cs, osu.Game/Screens/Edit/Timing/RepeatingButtonBehaviour.cs
//!
//! The overlay lives in a tree of its own, under lazer's `ScalingContainer` (the host builds it, as `lazer_play` does). Frame order:
//! the host feeds the pointer and keys to `InputManager::update`, calls [`ReplayOverlay::update`], runs `Tree::update`, then
//! [`ReplayOverlay::update_after_children`], and takes the buttons' answers with [`ReplayOverlay::take_events`]. The playback speed
//! is the [`ReplayOverlay::rate`] bindable (`PlaybackSettings.UserPlaybackRate`): the host writes the user's playback speed there
//! ([`Num::set_silent`], layered as Frequency on top of the mods) and reads user changes from the [`ReplayOverlayEvent::Rate`] events.
//!
//! Not ported (shortcut): `VisualSettings` and `AudioSettings` of the drawer (the loader's own groups exist in `player_loader::settings`
//! but need the loader's settings model), the settings drawer's scroll container (the drawer is clipped, not scrolled), the tooltips of
//! the seek buttons are set but only show where the host has a tooltip container.

use crate::hover::LastHoverPlayback;
use crate::player_loader::events::Outbox;
use crate::player_loader::settings::{CheckItem, SettingsGroup, SliderItem};
use crate::player_loader::widgets::{Env, Flag, IconButton, LoaderGlyphs, Num, PURPLE};
use crate::song_select::ui::*;
use crate::text::{add_osu_text_flow, osu_text_flow_add_text};
use osu_ui::*;
use std::cell::{Cell, RefCell};
use std::path::Path;
use std::rc::Rc;

/// `ReplayOverlay.fade_duration`
pub const FADE_DURATION: f64 = 200.0;
/// `ReplaySettingsOverlay.padding`
pub const PADDING: f32 = 10.0;
/// `ReplaySettingsOverlay.player_settings_width`
pub const PLAYER_SETTINGS_WIDTH: f32 = 270.0;
/// `ReplaySettingsOverlay.EXPANDED_WIDTH`
pub const EXPANDED_WIDTH: f32 = PLAYER_SETTINGS_WIDTH + PADDING * 2.0;
/// `ExpandingContainer.TRANSITION_DURATION`
pub const TRANSITION_DURATION: f64 = 500.0;
/// `ReplayPlayer.BASE_SEEK_AMOUNT` (ms)
pub const BASE_SEEK_AMOUNT: f64 = 1000.0;
/// `ReplayPlayer.load`: `ScrollingMessage { Y = 96 }`
pub const MESSAGE_Y: f32 = 96.0;
/// `ScrollingMessage.LoadComplete`: `FadeInFromZero(2000, OutQuint)`
pub const MESSAGE_FADE_DURATION: f64 = 2000.0;
/// `ScrollingMessage.Update`: pixels per millisecond
pub const MESSAGE_SPEED: f32 = 0.05;
/// `ScrollingMessage.resetMessagePosition`: the gap right of the container
pub const MESSAGE_RESET_GAP: f32 = 10.0;
/// `PlaybackSettings.UserPlaybackRate`: `MinValue`, `MaxValue`, `Precision`
pub const RATE_MIN: f64 = 0.05;
pub const RATE_MAX: f64 = 2.0;
pub const RATE_PRECISION: f64 = 0.01;
/// `RepeatingButtonBehaviour.initial_delay`, `minimum_delay` (ms)
pub const REPEAT_INITIAL_DELAY: f64 = 300.0;
pub const REPEAT_MINIMUM_DELAY: f64 = 80.0;

/// What the overlay asks the host to do.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum ReplayOverlayEvent {
    /// `ReplayPlayer.SeekInDirection(amount)`: `amount` x [`BASE_SEEK_AMOUNT`] ms from now.
    Seek(f32),
    /// `ReplayPlayer.StepFrame(direction)`
    Step(i32),
    /// The play / pause button: `gameplayClock.Stop()` while it runs, else `Start()`.
    TogglePause,
    /// `UserPlaybackRate` was set by the slider (the host applies it to the clock).
    Rate(f64),
    /// One of `ReplayAnalysisSettings`' bindables changed (the host persists them; the analysis overlay reads its own copies).
    AnalysisChanged,
}

/// `ReplayPlayer.SeekInDirection`: the clamped target.
pub fn seek_target(current: f64, amount: f32, last_object_time: f64) -> f64 {
    // lazer: ReplayPlayer.SeekInDirection `Math.Clamp(CurrentTime + amount * BASE_SEEK_AMOUNT, 0, GetLastObjectTime())`
    (current + amount as f64 * BASE_SEEK_AMOUNT).clamp(0.0, last_object_time.max(0.0))
}

/// `ScrollingMessage.Update` for one frame: the new X of the message, given its X, width, the container's width and the frame time (ms).
pub fn scrolling_message_x(x: f32, content_width: f32, container_width: f32, elapsed_ms: f64) -> f32 {
    // lazer: ScrollingMessage.Update / resetMessagePosition
    if x + content_width > 0.0 {
        x - elapsed_ms as f32 * MESSAGE_SPEED
    } else {
        container_width + MESSAGE_RESET_GAP
    }
}

/// `PlayedOnText` without the prefix: `d MMMM yyyy h:mm tt` (or `HH:mm` with `Prefer24HourTime`).
pub fn played_on_text(year: i32, month: u32, day: u32, hour: u32, minute: u32, prefer_24h: bool) -> String {
    // lazer: PlayedOnText.updateDisplay
    const MONTHS: [&str; 12] = ["January", "February", "March", "April", "May", "June", "July", "August", "September", "October", "November", "December"];
    let month = MONTHS[(month.clamp(1, 12) - 1) as usize];
    if prefer_24h {
        format!("{day} {month} {year} {hour:02}:{minute:02}")
    } else {
        let h12 = match hour % 12 {
            0 => 12,
            h => h,
        };
        format!("{day} {month} {year} {h12}:{minute:02} {}", if hour < 12 { "AM" } else { "PM" })
    }
}

/// `RepeatingButtonBehaviour`: the press repeats the click with a delay that shrinks by 10% each time down to 80 ms.
#[derive(Clone, Debug, Default)]
pub struct RepeatState {
    next_at: Option<f64>,
    delay: f64,
}

impl RepeatState {
    /// One frame. `held` and `hovered` as of now; returns how many clicks the behaviour made (usually 0 or 1).
    pub fn update(&mut self, now: f64, held: bool, hovered: bool) -> u32 {
        if !held {
            self.next_at = None;
            return 0;
        }
        let mut clicks = 0;
        // OnMouseDown: `beginRepeat` runs `adjustNext` at once
        if self.next_at.is_none() {
            self.delay = REPEAT_INITIAL_DELAY;
            self.next_at = Some(now);
        }
        // a frame can cover several delays: each one that elapsed ran `adjustNext`
        while let Some(at) = self.next_at.filter(|&at| at <= now) {
            if hovered {
                clicks += 1;
                self.delay = REPEAT_MINIMUM_DELAY.max(self.delay * 0.9f32 as f64);
            } else {
                self.delay = REPEAT_INITIAL_DELAY;
            }
            self.next_at = Some(at + self.delay);
        }
        clicks
    }
}

/// The glyphs of the overlay (FontAwesome). A glyph that cannot be loaded is `None`: the icon draws nothing.
#[derive(Clone, Default)]
pub struct ReplayGlyphs {
    pub loader: LoaderGlyphs,
    pub cog: Option<Texture>,
    pub fast_backward: Option<Texture>,
    pub backward: Option<Texture>,
    pub step_backward: Option<Texture>,
    pub step_forward: Option<Texture>,
    pub forward: Option<Texture>,
    pub fast_forward: Option<Texture>,
    /// `FontAwesome.Regular.PauseCircle`, `PlayCircle`
    pub pause_circle: Option<Texture>,
    pub play_circle: Option<Texture>,
}

impl ReplayGlyphs {
    pub fn load(assets: &Path) -> ReplayGlyphs {
        let loader = LoaderGlyphs::load(assets);
        let Ok(mut s) = icons::IconStore::load(assets) else { return ReplayGlyphs { loader, ..ReplayGlyphs::default() } };
        ReplayGlyphs {
            loader,
            cog: s.solid('\u{f013}'),
            fast_backward: s.solid('\u{f049}'),
            backward: s.solid('\u{f04a}'),
            step_backward: s.solid('\u{f048}'),
            step_forward: s.solid('\u{f051}'),
            forward: s.solid('\u{f04e}'),
            fast_forward: s.solid('\u{f050}'),
            pause_circle: s.font_awesome("FontAwesome-Regular", '\u{f28b}'),
            play_circle: s.font_awesome("FontAwesome-Regular", '\u{f144}'),
        }
    }
}

type Events = Rc<RefCell<Vec<ReplayOverlayEvent>>>;

/// The analysis bindables' values as one comparable key (`ReplayOverlay::update` reports a change once).
#[derive(Clone, Copy, PartialEq)]
struct AnalysisKey {
    click: bool,
    frame: bool,
    path: bool,
    hide: bool,
    length_bits: u64,
}

/// What the message says (`ReplayPlayer.load`).
#[derive(Clone, Debug, PartialEq)]
pub struct ReplayMessage {
    pub username: String,
    pub title: String,
    /// `PlayedOnText` (see [`played_on_text`])
    pub date: String,
}

/// lazer: ScrollingMessage
struct ScrollingMessage {
    root: NodeId,
    content: NodeId,
    x: f32,
    last_now: Option<f64>,
    loaded: bool,
}

impl ScrollingMessage {
    fn new(tree: &mut Tree, parent: NodeId, message: &ReplayMessage) -> ScrollingMessage {
        let root = named(tree, parent, "ScrollingMessage");
        tree.set_relative_size_axes(root, Axes::X);
        tree.set_width(root, 1.0);
        tree.set_auto_size_axes(root, Axes::Y);
        tree.set_y(root, MESSAGE_Y);
        tree.set_anchor(root, Anchor::TOP_CENTRE);
        tree.set_origin(root, Anchor::TOP_CENTRE);
        // `OsuTextFlowContainer(cp => cp.Font = OsuFont.Style.Body) { AutoSizeAxes = Both }`
        let flow = add_osu_text_flow(tree, root);
        tree.set_text_flow_auto_size_axes(flow, Axes::BOTH);
        let body = style_body();
        let semi = Some(FontWeight::SemiBold);
        osu_text_flow_add_text(tree, flow, "Watching ", &body, None);
        osu_text_flow_add_text(tree, flow, &message.username, &body, semi);
        osu_text_flow_add_text(tree, flow, " play ", &body, None);
        osu_text_flow_add_text(tree, flow, &message.title, &body, semi);
        if !message.date.is_empty() {
            osu_text_flow_add_text(tree, flow, " on ", &body, None);
            osu_text_flow_add_text(tree, flow, &message.date, &body, semi);
        }
        ScrollingMessage { root, content: flow.outer, x: 0.0, last_now: None, loaded: false }
    }

    fn container_width(&self, tree: &Tree) -> f32 {
        tree.draw_size(self.root).x
    }

    fn reset(&mut self, tree: &mut Tree) {
        self.x = self.container_width(tree) + MESSAGE_RESET_GAP;
        tree.set_x(self.content, self.x);
    }

    /// `LoadComplete` (once) and `Update`.
    fn update(&mut self, tree: &mut Tree, now: f64) {
        if !self.loaded {
            self.loaded = true;
            tree.apply_op(self.content, Op::FadeInFromZero { duration: MESSAGE_FADE_DURATION, easing: Easing::OutQuint });
            self.reset(tree);
            self.last_now = Some(now);
            return;
        }
        let elapsed = now - self.last_now.replace(now).unwrap_or(now);
        let width = tree.draw_size(self.content).x;
        let container = self.container_width(tree);
        self.x = scrolling_message_x(self.x, width, container, elapsed);
        tree.set_x(self.content, self.x);
    }
}

/// lazer: PlaybackSettings (a `PlayerSettingsGroup`).
pub struct PlaybackSettings {
    pub group: SettingsGroup,
    /// `UserPlaybackRate`
    pub rate: Rc<Num>,
    sliders: Vec<crate::player_loader::settings::SliderItem>,
    seek: Vec<(IconButton, SeekAction, RepeatState)>,
    pause_play: IconButton,
    multiplier: NodeId,
    shown_rate: Cell<Option<u64>>,
    paused: Option<bool>,
    glyphs: ReplayGlyphs,
}

#[derive(Clone, Copy)]
enum SeekAction {
    Seek(f32),
    Step(i32),
}

impl PlaybackSettings {
    fn new(tree: &mut Tree, input: &mut InputManager, env: &Env, glyphs: &ReplayGlyphs, parent: NodeId) -> PlaybackSettings {
        // PlayerSettingsOverlayStrings.PlaybackTitle
        let group = SettingsGroup::new(tree, input, env, parent, "PlaybackSettings", "Playback");
        let rate = Num::new(1.0, 1.0, RATE_MIN, RATE_MAX, RATE_PRECISION, false);
        // the outer `FillFlowContainer` (Vertical, Spacing (0, padding = 10))
        let outer = tree.add(group.content, Kind::FillFlow);
        tree.set_relative_size_axes(outer, Axes::X);
        tree.set_width(outer, 1.0);
        tree.set_auto_size_axes(outer, Axes::Y);
        tree.set_direction(outer, FillDirection::Vertical);
        tree.set_spacing(outer, v2(0.0, 10.0));
        let row = tree.add(outer, Kind::FillFlow);
        tree.set_relative_size_axes(row, Axes::X);
        tree.set_width(row, 1.0);
        tree.set_auto_size_axes(row, Axes::Y);
        tree.set_direction(row, FillDirection::Horizontal);
        tree.set_spacing(row, v2(5.0, 0.0));
        let b = BASE_SEEK_AMOUNT / 1000.0;
        let mut seek = Vec::new();
        let mut add = |tree: &mut Tree, input: &mut InputManager, glyph: &Option<Texture>, action: SeekAction, tip: String| {
            let btn = IconButton::new_repeating(tree, input, env, row, glyph.clone());
            tree.set_anchor(btn.root, Anchor::CENTRE);
            tree.set_origin(btn.root, Anchor::CENTRE);
            tree.set_tooltip(btn.root, Some(osu_ui::tooltip::TooltipProvider::text(&tip)));
            seek.push((btn, action, RepeatState::default()));
        };
        // PlayerSettingsOverlayStrings.SeekBackwardSeconds(10 * BASE_SEEK_AMOUNT / 1000) etc.
        add(tree, input, &glyphs.fast_backward, SeekAction::Seek(-10.0), format!("Seek backward {} seconds", fmt_seconds(10.0 * b)));
        add(tree, input, &glyphs.backward, SeekAction::Seek(-1.0), format!("Seek backward {} seconds", fmt_seconds(b)));
        add(tree, input, &glyphs.step_backward, SeekAction::Step(-1), "Step backward one frame".to_string());
        // the play / pause button: `Scale = 1.4`, `IconScale = 1.4`, a plain click
        let pause_play = IconButton::new(tree, input, env, row, glyphs.pause_circle.clone());
        tree.set_anchor(pause_play.root, Anchor::CENTRE);
        tree.set_origin(pause_play.root, Anchor::CENTRE);
        tree.set_scale(pause_play.root, v2(1.4, 1.4));
        tree.set_scale(pause_play.icon, v2(1.4, 1.4));
        tree.set_tooltip(pause_play.root, Some(osu_ui::tooltip::TooltipProvider::text("Pause track")));
        add(tree, input, &glyphs.step_forward, SeekAction::Step(1), "Step forward one frame".to_string());
        add(tree, input, &glyphs.forward, SeekAction::Seek(1.0), format!("Seek forward {} seconds", fmt_seconds(b)));
        add(tree, input, &glyphs.fast_forward, SeekAction::Seek(10.0), format!("Seek forward {} seconds", fmt_seconds(10.0 * b)));
        // `new Container { RelativeSizeAxes = X, AutoSizeAxes = Y }` with the rate slider and the multiplier text
        let slider_box = tree.add(outer, Kind::Container);
        tree.set_relative_size_axes(slider_box, Axes::X);
        tree.set_width(slider_box, 1.0);
        tree.set_auto_size_axes(slider_box, Axes::Y);
        let slider = crate::player_loader::settings::SliderItem::new(tree, input, env, slider_box, "PlayerSliderBar", "SliderBar", "Playback speed", rate.clone(), 0.0);
        let multiplier = text(tree, slider_box, "1.00x", font(Typeface::Torus, 16.0, FontWeight::Bold));
        tree.set_anchor(multiplier, Anchor::TOP_RIGHT);
        tree.set_origin(multiplier, Anchor::TOP_RIGHT);
        tree.set_margin(multiplier, MarginPadding { right: 20.0, ..MarginPadding::default() });
        PlaybackSettings { group, rate, sliders: vec![slider], seek, pause_play, multiplier, shown_rate: Cell::new(None), paused: None, glyphs: glyphs.clone() }
    }
}

/// lazer: osu.Game.Rulesets.Osu/UI/ReplayAnalysisSettings.cs ReplayAnalysisSettings (a `PlayerSettingsGroup`):
/// the four check boxes and the display-length slider, in declaration order, bound to `OsuRulesetSetting.Replay*`.
pub struct ReplayAnalysisSettings {
    pub group: SettingsGroup,
    /// The `Replay*` bindables (`ShowClickMarkers`, `ShowAimMarkers`, `ShowCursorPath`, `HideSkinCursor`, `DisplayLength`).
    pub bind: crate::replay_analysis::AnalysisBindables,
    checks: Vec<CheckItem>,
    slider: SliderItem,
}

impl ReplayAnalysisSettings {
    fn new(tree: &mut Tree, input: &mut InputManager, env: &Env, parent: NodeId) -> ReplayAnalysisSettings {
        let bind = crate::replay_analysis::AnalysisBindables::new();
        // PlayerSettingsOverlayStrings.AnalysisSettingsTitle
        let group = SettingsGroup::new(tree, input, env, parent, "ReplayAnalysisSettings", "Analysis Settings");
        let checks = vec![
            // PlayerSettingsOverlayStrings.ShowClickMarkers / ShowFrameMarkers / ShowCursorPath / HideGameplayCursor
            CheckItem::new(tree, input, env, group.content, "Show click markers", bind.click_markers.clone()),
            CheckItem::new(tree, input, env, group.content, "Show frame markers", bind.frame_markers.clone()),
            CheckItem::new(tree, input, env, group.content, "Show cursor path", bind.cursor_path.clone()),
            CheckItem::new(tree, input, env, group.content, "Hide gameplay cursor", bind.hide_cursor.clone()),
        ];
        // PlayerSettingsOverlayStrings.DisplayLength (200..2000, default 800, precision 200: the bindable's own range)
        let slider = SliderItem::new(tree, input, env, group.content, "PlayerSliderBar", "SliderBar", "Display length", bind.display_length.clone(), 0.0);
        ReplayAnalysisSettings { group, bind, checks, slider }
    }
}

fn fmt_seconds(s: f64) -> String {
    // `{0}` of a double: shortest round-trip form
    format!("{s}")
}

/// lazer: ReplaySettingsOverlay (an `ExpandingContainer` of width 0 that opens to [`EXPANDED_WIDTH`]).
pub struct ReplaySettingsOverlay {
    pub root: NodeId,
    button: IconButton,
    pub playback: PlaybackSettings,
    /// `ReplayAnalysisSettings` (added by `DrawableOsuRuleset.load` when the play is a replay).
    pub analysis: ReplayAnalysisSettings,
    expanded: bool,
    last_mouse: Option<Vec2>,
    loaded: bool,
}

impl ReplaySettingsOverlay {
    fn new(tree: &mut Tree, input: &mut InputManager, env: &Env, glyphs: &ReplayGlyphs, parent: NodeId) -> ReplaySettingsOverlay {
        let root = named(tree, parent, "ReplaySettingsOverlay");
        tree.set_relative_size_axes(root, Axes::Y);
        tree.set_height(root, 1.0);
        tree.set_width(root, 0.0);
        tree.set_anchor(root, Anchor::TOP_RIGHT);
        tree.set_origin(root, Anchor::TOP_RIGHT);
        // `new Box { Colour = GradientHorizontal(Black.Opacity(0), Black.Opacity(0.8f)), Depth = float.MaxValue }`: drawn first
        let bg = fill_box(tree, root);
        tree.set_colour(bg, ColourInfo::gradient_horizontal(SrgbColour(Color4::new(0.0, 0.0, 0.0, 0.0)), SrgbColour(Color4::new(0.0, 0.0, 0.0, 0.8))));
        // the scroll container (clipped here), its `FillFlow` (`Origin = Anchor = CentreLeft`) and the `content` flow with the groups
        let scroll = named(tree, root, "OsuScrollContainer");
        tree.set_relative_size_axes(scroll, Axes::BOTH);
        tree.set_size(scroll, v2(1.0, 1.0));
        tree.set_masking(scroll, true);
        let fill_flow = tree.add(scroll, Kind::FillFlow);
        tree.set_anchor(fill_flow, Anchor::CENTRE_LEFT);
        tree.set_origin(fill_flow, Anchor::CENTRE_LEFT);
        tree.set_relative_size_axes(fill_flow, Axes::X);
        tree.set_width(fill_flow, 1.0);
        tree.set_auto_size_axes(fill_flow, Axes::Y);
        tree.set_direction(fill_flow, FillDirection::Vertical);
        let content = tree.add(fill_flow, Kind::FillFlow);
        tree.set_auto_size_axes(content, Axes::BOTH);
        tree.set_direction(content, FillDirection::Vertical);
        tree.set_spacing(content, v2(0.0, 20.0));
        tree.set_margin(content, MarginPadding::all(PADDING));
        let playback = PlaybackSettings::new(tree, input, env, glyphs, content);
        let analysis = ReplayAnalysisSettings::new(tree, input, env, content);
        // the cog: `Origin = TopRight, Anchor = TopLeft, Margin = 5`
        let button = IconButton::new(tree, input, env, root, glyphs.cog.clone());
        tree.set_anchor(button.root, Anchor::TOP_LEFT);
        tree.set_origin(button.root, Anchor::TOP_RIGHT);
        tree.set_margin(button.root, MarginPadding::all(5.0));
        ReplaySettingsOverlay { root, button, playback, analysis, expanded: false, last_mouse: None, loaded: false }
    }

    /// The cog button's node.
    pub fn cog_button(&self) -> NodeId {
        self.button.root
    }

    /// `Expanded.Value`
    pub fn expanded(&self) -> bool {
        self.expanded
    }

    fn set_expanded(&mut self, tree: &mut Tree, v: bool) {
        if self.expanded == v && self.loaded {
            return;
        }
        self.expanded = v;
        // ExpandingContainer.LoadComplete: `ResizeWidthTo(expanded ? expandedWidth : contractedWidth, 500, OutQuint)`
        tree.apply_op(self.root, Op::ResizeWidthTo { width: if v { EXPANDED_WIDTH } else { 0.0 }, duration: TRANSITION_DURATION, easing: Easing::OutQuint });
    }

    /// `ReplaySettingsOverlay.checkExpanded`
    fn check_expanded(&mut self, tree: &mut Tree, mouse_x: f32, dragging: bool) {
        let left = tree.screen_space_draw_quad(self.button.root).aabb_float().top_left().x;
        let draw_width = tree.draw_size(self.root).x;
        let right = tree.to_screen_space(self.root, v2(draw_width + EXPANDED_WIDTH, 0.0)).x;
        // "Stay expanded if the user is dragging a slider."
        let expanded = (mouse_x >= left && mouse_x <= right) || dragging;
        self.set_expanded(tree, expanded);
    }

    /// `Update` (and `OnMouseMove`): the button's place under the HUD's top right elements, the expansion by the pointer.
    fn update(&mut self, tree: &mut Tree, input: &InputManager, now: f64, hud_top_right_bottom: Option<f32>) {
        if !self.loaded {
            self.loaded = true;
            // LoadComplete: the bindable's first value (false) sets the contracted width
            self.set_expanded(tree, false);
            self.expanded = false;
        }
        let mouse = input.state.mouse_position;
        if self.button.clicked.replace(false) {
            // `Action = () => Expanded.Toggle()`
            let v = !self.expanded;
            self.set_expanded(tree, v);
        }
        if let Some(y) = hud_top_right_bottom {
            // `button.Y = ToLocalSpace(hudOverlay.TopRightElements.ScreenSpaceDrawQuad.BottomRight).Y`
            let local = tree.to_local_space(self.root, v2(0.0, y)).y;
            tree.set_y(self.button.root, local);
        }
        let dragging = input.dragged().is_some();
        let moved = self.last_mouse.replace(mouse).is_some_and(|l| l != mouse);
        let left = tree.screen_space_draw_quad(self.button.root).aabb_float().top_left().x;
        // OnMouseMove (ReceivePositionalInputAt: `x > button.TopLeft.X`), and each frame once expanded
        if (moved && mouse.x > left) || self.expanded {
            self.check_expanded(tree, mouse.x, dragging);
        }
        let dragged_inside = input.dragged().is_some_and(|d| tree.is_rooted_at(d, self.playback.group.root));
        let pb = &mut self.playback;
        pb.group.load_complete(tree, now, mouse, dragged_inside);
        pb.group.update(tree, now, mouse, dragged_inside);
        for s in &pb.sliders {
            s.update(tree, now);
        }
        let dragged_analysis = input.dragged().is_some_and(|d| tree.is_rooted_at(d, self.analysis.group.root));
        self.analysis.group.load_complete(tree, now, mouse, dragged_analysis);
        self.analysis.group.update(tree, now, mouse, dragged_analysis);
        for c in &self.analysis.checks {
            c.update(tree, now);
        }
        self.analysis.slider.update(tree, now);
    }
}

/// lazer: ReplayOverlay
pub struct ReplayOverlay {
    pub root: NodeId,
    content: NodeId,
    message: ScrollingMessage,
    pub settings: ReplaySettingsOverlay,
    /// `OsuSetting.ReplaySettingsOverlay` (default true)
    pub config_visible: Rc<Flag>,
    shown: Cell<Option<bool>>,
    events: Events,
    circulars: Circulars,
    last_rate: Cell<f64>,
    last_analysis: Cell<Option<AnalysisKey>>,
}

impl ReplayOverlay {
    /// `ReplayOverlay.load` and `ReplayPlayer.load` (the playback group and the message).
    pub fn new(tree: &mut Tree, input: &mut InputManager, parent: NodeId, glyphs: &ReplayGlyphs, message: &ReplayMessage, settings_overlay_visible: bool) -> ReplayOverlay {
        let circulars = Circulars::default();
        let env = Env { circulars: circulars.clone(), glyphs: glyphs.loader.clone(), playback: LastHoverPlayback::default(), out: Outbox::default(), provider: PURPLE };
        let root = named(tree, parent, "ReplayOverlay");
        tree.set_relative_size_axes(root, Axes::BOTH);
        tree.set_size(root, v2(1.0, 1.0));
        // `Alpha = 0`, faded by the `ReplaySettingsOverlay` setting
        let content = tree.add(root, Kind::Container);
        tree.set_relative_size_axes(content, Axes::BOTH);
        tree.set_size(content, v2(1.0, 1.0));
        tree.set_alpha(content, 0.0);
        let message_container = tree.add(content, Kind::Container);
        tree.set_relative_size_axes(message_container, Axes::BOTH);
        tree.set_size(message_container, v2(1.0, 1.0));
        let message = ScrollingMessage::new(tree, message_container, message);
        let settings = ReplaySettingsOverlay::new(tree, input, &env, glyphs, content);
        ReplayOverlay {
            root,
            content,
            message,
            settings,
            config_visible: Flag::new(settings_overlay_visible, true),
            shown: Cell::new(None),
            events: Rc::default(),
            circulars,
            last_rate: Cell::new(1.0),
            last_analysis: Cell::new(None),
        }
    }

    /// The analysis bindables' values (`ReplayAnalysisSettings`), for the host to persist after [`ReplayOverlayEvent::AnalysisChanged`].
    pub fn analysis_values(&self) -> (bool, bool, bool, bool, f64) {
        let an = &self.settings.analysis.bind;
        (an.click_markers.get(), an.frame_markers.get(), an.cursor_path.get(), an.hide_cursor.get(), an.display_length.get())
    }

    /// Writes the analysis bindables without an event (the host's saved `Replay*` settings, as `config.BindWith` loads them).
    pub fn sync_analysis(&self, click_markers: bool, frame_markers: bool, cursor_path: bool, hide_cursor: bool, display_length: f64) {
        let an = &self.settings.analysis.bind;
        an.click_markers.set_silent(click_markers);
        an.frame_markers.set_silent(frame_markers);
        an.cursor_path.set_silent(cursor_path);
        an.hide_cursor.set_silent(hide_cursor);
        an.display_length.set_silent(display_length);
        self.last_analysis.set(Some(self.analysis_values_key()));
    }

    fn analysis_values_key(&self) -> AnalysisKey {
        let (a, b, c, d, len) = self.analysis_values();
        AnalysisKey { click: a, frame: b, path: c, hide: d, length_bits: len.to_bits() }
    }

    /// `GlobalAction.ToggleReplaySettings` (Ctrl+H).
    pub fn toggle_settings(&self) {
        self.config_visible.set(!self.config_visible.get());
    }

    /// `UserPlaybackRate`, written by the host without an event.
    pub fn set_rate(&self, rate: f64) {
        self.last_rate.set(rate);
        self.settings.playback.rate.set_silent(rate);
    }

    /// `GameplayClockContainer.IsPaused`: the play / pause button's icon and tooltip.
    pub fn set_paused(&mut self, tree: &mut Tree, paused: bool) {
        let pb = &mut self.settings.playback;
        if pb.paused == Some(paused) {
            return;
        }
        pb.paused = Some(paused);
        let (glyph, tip) = if paused { (pb.glyphs.play_circle.clone(), "Play track") } else { (pb.glyphs.pause_circle.clone(), "Pause track") };
        tree.set_texture(pb.pause_play.icon, glyph);
        tree.set_tooltip(pb.pause_play.root, Some(osu_ui::tooltip::TooltipProvider::text(tip)));
    }

    /// `ReplayOverlay.updateVisibility`
    fn update_visibility(&self, tree: &mut Tree) {
        let v = self.config_visible.get();
        if self.shown.replace(Some(v)) == Some(v) {
            return;
        }
        let op = if v { Op::FadeIn { duration: FADE_DURATION, easing: Easing::OutQuint } } else { Op::FadeOut { duration: FADE_DURATION, easing: Easing::OutQuint } };
        tree.apply_op(self.content, op);
    }

    /// The drawer is visible (the settings overlay is on and not faded out).
    pub fn is_visible(&self, tree: &Tree) -> bool {
        tree.node(self.content).alpha > 0.0
    }

    /// `Update`. `hud_top_right_bottom` is the screen-space bottom of the HUD's `TopRightElements`.
    pub fn update(&mut self, tree: &mut Tree, input: &InputManager, now: f64, hud_top_right_bottom: Option<f32>) {
        self.update_visibility(tree);
        self.message.update(tree, now);
        self.settings.update(tree, input, now, hud_top_right_bottom);
        // the buttons' answers
        let ev = self.events.clone();
        let pb = &mut self.settings.playback;
        for (btn, action, repeat) in &mut pb.seek {
            for _ in 0..repeat.update(now, btn.held.get(), btn.hovered.get()) {
                ev.borrow_mut().push(match *action {
                    SeekAction::Seek(a) => ReplayOverlayEvent::Seek(a),
                    SeekAction::Step(d) => ReplayOverlayEvent::Step(d),
                });
            }
        }
        if pb.pause_play.clicked.replace(false) {
            ev.borrow_mut().push(ReplayOverlayEvent::TogglePause);
        }
        // the slider moved the rate: report it once
        let rate = pb.rate.get();
        if rate != self.last_rate.get() {
            self.last_rate.set(rate);
            ev.borrow_mut().push(ReplayOverlayEvent::Rate(rate));
        }
        // an analysis bindable moved: report it once (the host persists the five values)
        let key = self.analysis_values_key();
        let prev = self.last_analysis.replace(Some(key));
        if prev.is_some() && prev != Some(key) {
            ev.borrow_mut().push(ReplayOverlayEvent::AnalysisChanged);
        }
    }

    /// `UpdateAfterChildren`: the sliders' nubs, the multiplier text (`{0:0.00}x`), the circular containers.
    pub fn update_after_children(&mut self, tree: &mut Tree) {
        let pb = &mut self.settings.playback;
        for s in &pb.sliders {
            s.update_after_children(tree);
        }
        self.settings.analysis.slider.update_after_children(tree);
        let v = pb.rate.get();
        if pb.shown_rate.replace(Some(v.to_bits())) != Some(v.to_bits()) {
            tree.set_text(pb.multiplier, &format!("{v:.2}x"));
        }
        self.circulars.update(tree);
    }

    pub fn take_events(&self) -> Vec<ReplayOverlayEvent> {
        std::mem::take(&mut *self.events.borrow_mut())
    }

    /// Where the pointer is over the drawer or its button (the host keeps the pointer and the clicks from the play there).
    pub fn contains(&self, tree: &Tree, screen: Vec2) -> bool {
        let left = tree.screen_space_draw_quad(self.settings.button.root).aabb_float().top_left().x;
        self.is_visible(tree) && screen.x > left
    }

    /// The node `updateVisibility` fades.
    pub fn content(&self) -> NodeId {
        self.content
    }
}
