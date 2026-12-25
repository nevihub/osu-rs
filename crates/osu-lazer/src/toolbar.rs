//! lazer's `Toolbar`: the bar at the top of the screen (settings and home on the left, the ruleset tabs in the middle, the overlay buttons,
//! the user button, the clock and the notification button on the right), its buttons with their hover, flash and tooltip, its show and hide,
//! and `ToolbarClock` with both display modes.
//!
//! lazer: osu.Game/Overlays/Toolbar/Toolbar.cs Toolbar, ToolbarBackground, HoverInterceptor
//! lazer: osu.Game/Overlays/Toolbar/ToolbarButton.cs ToolbarButton (hover, flash, tooltip), OpaqueBackground
//! lazer: osu.Game/Overlays/Toolbar/ToolbarOverlayToggleButton.cs, ToolbarSettingsButton.cs, ToolbarHomeButton.cs, ToolbarMusicButton.cs,
//!        ToolbarUserButton.cs, ToolbarNotificationButton.cs, ToolbarRulesetSelector.cs, ToolbarRulesetTabButton.cs
//! lazer: osu.Game/Overlays/Toolbar/ToolbarClock.cs, ClockDisplay.cs, DigitalClockDisplay.cs, AnalogClockDisplay.cs
//! lazer: osu.Game/Graphics/UserInterface/HotkeyDisplay.cs HotkeyDisplay (the tooltip's hotkey), osu.Game/Graphics/Containers/ConstrainedIconContainer.cs
//!
//! osu-rs has no online features: with `ToolbarOptions::grey_offline` the buttons that lead to them (news, wiki, rankings, beatmap
//! listing, chat, social, music) keep their artwork and explain unavailable actions on hover; the oracle compare runs without it. The
//! changelog, user and notification buttons are osu-rs's own in that mode (their clicks report events; the user button opens the local profile page); without it the changelog
//! button keeps lazer's text and does nothing, as the oracle runs it.
//!
//! shortcut: `HotkeyDisplay` shows fixed default key names (lazer reads the bindings from its realm), `ToolbarGlobalAction` hotkeys are not
//! handled here (the app's key routing does Ctrl+O and Alt+Home), the volume bar of the music button follows `set_volume` and the wheel is
//! not handled, the user button shows lazer's offline "Guest" with the guest avatar.

use crate::colour::{from_hex, opacity};
use crate::hover::{add_hover_sounds, HoverSampleSet, LastHoverPlayback};
use crate::hud::util::{col, composite, osu_text};
use crate::song_select::ui::{fill_box, font};
use osu_ui::icons::IconStore;
use osu_ui::*;
use std::cell::{Cell, RefCell};
use std::path::Path;
use std::rc::Rc;

/// lazer: Toolbar.HEIGHT
pub const HEIGHT: f32 = 40.0;
/// lazer: ToolbarButton.PADDING
pub const PADDING: f32 = 3.0;
/// lazer: Toolbar.transition_time
const TRANSITION_TIME: f64 = 500.0;

/// lazer: ToolbarClockDisplayMode
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum ClockDisplayMode {
    Analog,
    Digital,
    DigitalWithRuntime,
    Full,
}

impl ClockDisplayMode {
    /// lazer: ToolbarClock.cycleDisplayMode
    pub fn cycled(self) -> ClockDisplayMode {
        match self {
            ClockDisplayMode::Analog => ClockDisplayMode::Full,
            ClockDisplayMode::Digital => ClockDisplayMode::Analog,
            ClockDisplayMode::DigitalWithRuntime => ClockDisplayMode::Digital,
            ClockDisplayMode::Full => ClockDisplayMode::DigitalWithRuntime,
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            ClockDisplayMode::Analog => "Analog",
            ClockDisplayMode::Digital => "Digital",
            ClockDisplayMode::DigitalWithRuntime => "DigitalWithRuntime",
            ClockDisplayMode::Full => "Full",
        }
    }

    pub fn from_name(s: &str) -> Option<ClockDisplayMode> {
        [ClockDisplayMode::Analog, ClockDisplayMode::Digital, ClockDisplayMode::DigitalWithRuntime, ClockDisplayMode::Full].into_iter().find(|m| m.name() == s)
    }
}

/// The time of day the clock shows (`DateTimeOffset.Now`).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct TimeOfDay {
    pub hour: u32,
    pub minute: u32,
    pub second: u32,
}

/// What a click on the toolbar asks of the host.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum ToolbarEvent {
    /// `ToolbarSettingsButton`: `SettingsOverlay.ToggleVisibility`
    ToggleSettings,
    /// `ToolbarBeatmapListingButton`: `BeatmapListingOverlay.ToggleVisibility` (only while the host enabled it)
    ToggleBeatmapListing,
    /// `ToolbarNotificationButton`: `NotificationOverlay.ToggleVisibility`
    ToggleNotifications,
    /// osu-rs only (the grey-offline toolbar): the changelog button toggles the osu-rs releases panel. Lazer has no such event
    /// here because its changelog button is online; see the module note.
    ToggleChangelog,
    /// `ToolbarHomeButton`: `Toolbar.OnHome`
    Home,
    /// `ToolbarUserButton`: osu-rs opens the local profile page here (grey-offline toolbar only).
    // osu-rs: opens the local profile, lazer opens the login popover
    ToggleProfile,
    /// `ToolbarClock.OnClick`: the mode changed (the new one)
    ClockMode(ClockDisplayMode),
}

/// Additional badges in the desktop toolbar, in lazer's ruleset order. Gameplay remains osu! only.
pub const OTHER_RULESETS: [(&str, &str); 3] = [("RulesetTaiko", "osu!taiko"), ("RulesetCatch", "osu!catch"), ("RulesetMania", "osu!mania")];

pub struct ToolbarGlyphs {
    pub home: Option<Texture>,
    pub settings: Option<Texture>,
    pub news: Option<Texture>,
    pub changelog: Option<Texture>,
    pub wiki: Option<Texture>,
    pub ranking: Option<Texture>,
    pub beatmap: Option<Texture>,
    pub chat: Option<Texture>,
    pub global: Option<Texture>,
    pub music: Option<Texture>,
    pub notification: Option<Texture>,
    pub ruleset_osu: Option<Texture>,
    pub guest_avatar: Option<Texture>,
}

impl ToolbarGlyphs {
    /// From the extracted resources in `assets`; a glyph that cannot be read is `None` (the icon keeps its place and draws nothing).
    pub fn load(assets: &Path) -> ToolbarGlyphs {
        let Ok(mut s) = IconStore::load(assets) else {
            return ToolbarGlyphs { home: None, settings: None, news: None, changelog: None, wiki: None, ranking: None, beatmap: None, chat: None, global: None, music: None, notification: None, ruleset_osu: None, guest_avatar: None };
        };
        let avatar = TextureStore::new(assets, "resources/large", 2.0).get("Online/avatar-guest");
        ToolbarGlyphs {
            home: s.osu_icon("home"),
            settings: s.osu_icon("settings"),
            news: s.osu_icon("news"),
            changelog: s.osu_icon("changelog-b"),
            wiki: s.osu_icon("wiki"),
            ranking: s.osu_icon("ranking"),
            beatmap: s.osu_icon("beatmap"),
            chat: s.osu_icon("chat"),
            global: s.osu_icon("global"),
            music: s.osu_icon("music"),
            notification: s.osu_icon("notification"),
            ruleset_osu: s.osu_icon("RulesetOsu"),
            guest_avatar: avatar,
        }
    }
}

pub struct ToolbarOptions {
    pub glyphs: ToolbarGlyphs,
    pub playback: LastHoverPlayback,
    /// Keep unavailable online actions disabled and explain them on hover.
    pub grey_offline: bool,
    pub prefer_24_hour: bool,
    pub display_mode: ClockDisplayMode,
    /// The tooltip's hotkey text of each button (see the shortcut note above).
    pub show_hotkeys: bool,
    /// With `grey_offline`: the changelog and user buttons open osu-rs's own pages. Otherwise they are grey as well.
    pub own_pages: bool,
}

struct ButtonSpec {
    type_name: &'static str,
    icon: Option<Texture>,
    title: &'static str,
    description: &'static str,
    hotkey: Option<&'static str>,
    tooltip_right: bool,
    width_factor: f32,
    /// `ToolbarOverlayToggleButton` (has the overlay-open background)
    toggle: bool,
    online: bool,
}

#[allow(dead_code)]
struct Button {
    root: NodeId,
    state_background: Option<NodeId>,
}

#[allow(dead_code)]
struct ClockParts {
    hover: NodeId,
    flash: NodeId,
    analog: NodeId,
    hands: [NodeId; 3],
    digital: NodeId,
    real_time: NodeId,
    running: NodeId,
    game_time: NodeId,
    last_second: Option<u32>,
    mode: ClockDisplayMode,
    use_24: bool,
    show_runtime: bool,
}

struct Shared {
    events: RefCell<Vec<ToolbarEvent>>,
    gradient_hover: Cell<bool>,
}

/// lazer: ToolbarNotificationButton.cs CountCircle
struct CountCircle {
    root: NodeId,
    circle: NodeId,
    text: NodeId,
    count: usize,
}

/// lazer: Toolbar (a `VisibilityContainer`)
pub struct Toolbar {
    pub root: NodeId,
    gradient: NodeId,
    selector: NodeId,
    ruleset_locked: bool,
    notification_content: NodeId,
    notification_background: Option<NodeId>,
    notification_open: bool,
    notification_count: Option<CountCircle>,
    shared: Rc<Shared>,
    buttons: Vec<Button>,
    settings_background: Option<NodeId>,
    /// osu-rs: the changelog button's overlay-open background (the grey-offline toolbar only shows it lit)
    changelog_background: Option<NodeId>,
    /// osu-rs: the user button's overlay-open background (lit while the local profile page shows)
    profile_background: Option<NodeId>,
    /// osu-rs: the beatmap listing button's enabled flag and its content (greyed while the downloads setting is off)
    listing: Option<Rc<Cell<bool>>>,
    icons: Vec<(NodeId, NodeId)>,
    clock: ClockParts,
    music_bar: Option<NodeId>,
    shown: bool,
    gradient_shown: bool,
    hidden_by_user: bool,
    opts_24: Rc<Cell<bool>>,
    /// every `Circle` and `CircularContainer` (`CornerRadius = min(DrawSize) / 2`, written each frame)
    circulars: Vec<NodeId>,
    volume: f32,
    /// `globalVolume.BindValueChanged(..., true)` runs in `LoadComplete` (the first update) and on every change
    volume_pending: bool,
}

fn pad(l: f32, t: f32, r: f32, b: f32) -> MarginPadding {
    MarginPadding { left: l, top: t, right: r, bottom: b }
}

fn gray_byte(v: f32) -> Color4 {
    Color4::new(v / 255.0, v / 255.0, v / 255.0, 1.0)
}

fn at(tree: &mut Tree, n: NodeId, a: Anchor) {
    tree.set_anchor(n, a);
    tree.set_origin(n, a);
}

/// `new Circle` with a colour: a masked container with one relative box.
fn circle(tree: &mut Tree, parent: NodeId, circulars: &mut Vec<NodeId>) -> NodeId {
    let c = tree.add(parent, Kind::Container);
    tree.set_type_name(c, "Circle");
    tree.set_masking(c, true);
    fill_box(tree, c);
    circulars.push(c);
    c
}

impl Toolbar {
    /// `new Toolbar` loaded under `parent` (lazer: Toolbar.load). The toolbar starts hidden above the screen; call [`show`](Self::show).
    pub fn new(tree: &mut Tree, input: &mut InputManager, parent: NodeId, opts: ToolbarOptions) -> Toolbar {
        Self::with_badges(tree, input, parent, opts, &[])
    }

    pub fn with_badges(tree: &mut Tree, input: &mut InputManager, parent: NodeId, opts: ToolbarOptions, badges: &[(&'static str, Texture)]) -> Toolbar {
        let shared = Rc::new(Shared { events: RefCell::new(Vec::new()), gradient_hover: Cell::new(false) });
        let root = composite(tree, parent, "Toolbar");
        tree.set_relative_size_axes(root, Axes::X);
        tree.set_width(root, 1.0);
        tree.set_height(root, HEIGHT);
        // ToolbarBackground
        let bg = composite(tree, root, "ToolbarBackground");
        tree.set_relative_size_axes(bg, Axes::BOTH);
        let b = fill_box(tree, bg);
        tree.set_colour(b, col(gray_byte(0.1 * 255.0)));
        let gradient = tree.add(bg, Kind::Box);
        tree.set_relative_size_axes(gradient, Axes::X);
        tree.set_width(gradient, 1.0);
        tree.set_anchor(gradient, Anchor::BOTTOM_LEFT);
        tree.set_alpha(gradient, 0.0);
        tree.set_height(gradient, 80.0);
        let (top, bottom) = (SrgbColour(opacity(Color4::BLACK, 0.7)), SrgbColour(opacity(Color4::BLACK, 0.0)));
        tree.set_colour(gradient, ColourInfo::gradient_vertical(top, bottom));
        // the grid: left buttons, ruleset selector, right buttons
        let grid = tree.add(root, Kind::Grid);
        tree.set_relative_size_axes(grid, Axes::BOTH);
        tree.set_grid_dimensions(grid, &[], &[Dimension::AUTO_SIZE, Dimension::DISTRIBUTED, Dimension::AUTO_SIZE]);
        let left = tree.add_grid_cell(grid, 0, 0, Kind::Container);
        let middle = tree.add_grid_cell(grid, 0, 1, Kind::Container);
        let right = tree.add_grid_cell(grid, 0, 2, Kind::Container);
        let g = ToolbarGlyphs { ..opts.glyphs };
        let mut me = Toolbar {
            root,
            gradient,
            selector: root,
            ruleset_locked: false,
            notification_content: root,
            notification_background: None,
            notification_open: false,
            notification_count: None,
            shared: shared.clone(),
            buttons: Vec::new(),
            settings_background: None,
            changelog_background: None,
            profile_background: None,
            listing: None,
            icons: Vec::new(),
            clock: ClockParts {
                hover: root,
                flash: root,
                analog: root,
                hands: [root; 3],
                digital: root,
                real_time: root,
                running: root,
                game_time: root,
                last_second: None,
                mode: opts.display_mode,
                use_24: opts.prefer_24_hour,
                show_runtime: false,
            },
            music_bar: None,
            shown: false,
            gradient_shown: false,
            hidden_by_user: false,
            opts_24: Rc::new(Cell::new(opts.prefer_24_hour)),
            circulars: Vec::new(),
            volume: 1.0,
            volume_pending: true,
        };
        let grey = opts.grey_offline;
        let own_pages = grey && opts.own_pages;
        let playback = opts.playback.clone();
        // left buttons: `Depth = float.MinValue`
        tree.set_type_name(left, "Container");
        tree.set_relative_size_axes(left, Axes::Y);
        tree.set_height(left, 1.0);
        tree.set_auto_size_axes(left, Axes::X);
        tree.change_child_depth(left, f32::MIN);
        // GridContainer: `cells[r, c].Depth = Content[r][c].Depth`
        let left_cell = tree.node(left).parent.expect("grid cell");
        tree.change_child_depth(left_cell, f32::MIN);
        let lb = fill_box(tree, left);
        tree.set_colour(lb, col(gray_byte(0.1 * 255.0)));
        let left_flow = tree.add(left, Kind::FillFlow);
        tree.set_relative_size_axes(left_flow, Axes::Y);
        tree.set_height(left_flow, 1.0);
        tree.set_auto_size_axes(left_flow, Axes::X);
        tree.set_direction(left_flow, FillDirection::Horizontal);
        let spec = |type_name, icon: Option<Texture>, title, description, hotkey, tooltip_right, width_factor, toggle, online| ButtonSpec { type_name, icon, title, description, hotkey, tooltip_right, width_factor, toggle, online };
        let hk = opts.show_hotkeys;
        let h = |s: &'static str| hk.then_some(s);
        me.add_button(tree, input, left_flow, spec("ToolbarSettingsButton", g.settings.clone(), "settings", "change the way osu! behaves", h("CTRL-O"), false, 1.4, true, false), &playback, grey, true);
        me.add_button(tree, input, left_flow, spec("ToolbarHomeButton", g.home.clone(), "home", "return to the main menu", h("ALT-HOME"), false, 1.4, false, false), &playback, grey, true);
        // ruleset selector
        tree.set_relative_size_axes(middle, Axes::BOTH);
        tree.set_type_name(middle, "Container");
        let scroll = composite(tree, middle, "OsuScrollContainer");
        tree.set_relative_size_axes(scroll, Axes::BOTH);
        let scroll_content = tree.add(scroll, Kind::Container);
        tree.set_auto_size_axes(scroll_content, Axes::X);
        tree.set_relative_size_axes(scroll_content, Axes::Y);
        tree.set_height(scroll_content, 1.0);
        let selector = composite(tree, scroll_content, "ToolbarRulesetSelector");
        me.selector = selector;
        tree.set_relative_size_axes(selector, Axes::Y);
        tree.set_height(selector, 1.0);
        tree.set_auto_size_axes(selector, Axes::X);
        // OpaqueBackground (Depth = 1, Masking)
        let opaque = composite(tree, selector, "OpaqueBackground");
        tree.set_relative_size_axes(opaque, Axes::BOTH);
        tree.set_masking(opaque, true);
        let ob = fill_box(tree, opaque);
        tree.set_colour(ob, col(gray_byte(30.0)));
        let tri = tree.add(opaque, Kind::Triangles);
        tree.set_type_name(tri, "Triangles");
        tree.set_relative_size_axes(tri, Axes::BOTH);
        tree.set_triangles_legacy(tri, 1.0, 1.0, true, Axes::NONE, true, Box::new(crate::rng::next_single));
        {
            let lg = tree.triangles_mut(tri).legacy.as_mut().expect("legacy");
            lg.colour_light = gray_byte(40.0);
            lg.colour_dark = gray_byte(20.0);
        }
        tree.change_child_depth(opaque, 1.0);
        let tabs = tree.add(selector, Kind::FillFlow);
        tree.set_type_name(tabs, "TabFillFlowContainer");
        tree.set_relative_size_axes(tabs, Axes::Y);
        tree.set_height(tabs, 1.0);
        tree.set_auto_size_axes(tabs, Axes::X);
        tree.set_direction(tabs, FillDirection::Horizontal);
        let tab = composite(tree, tabs, "ToolbarRulesetTabButton");
        tree.set_auto_size_axes(tab, Axes::X);
        tree.set_relative_size_axes(tab, Axes::Y);
        tree.set_height(tab, 1.0);
        me.add_button_in(tree, input, tab, spec("RulesetButton", g.ruleset_osu.clone(), "osu!", "play some osu!", None, false, 1.0, false, false), &playback, false, false, Some(ruleset_padding()), false);
        // lazer: ToolbarRulesetSelector. These tabs explain their availability on hover.
        for &(name, ref glyph) in badges {
            let tab = composite(tree, tabs, "ToolbarRulesetTabButton");
            tree.set_auto_size_axes(tab, Axes::X);
            tree.set_relative_size_axes(tab, Axes::Y);
            tree.set_height(tab, 1.0);
            let badge = spec("InactiveRulesetButton", Some(glyph.clone()), name, "Unavailable in osu-rs", None, false, 1.0, false, true);
            me.add_button_in(tree, input, tab, badge, &playback, true, false, Some(ruleset_padding()), false);
        }
        let line = tree.add(selector, Kind::Container);
        tree.set_size(line, v2(HEIGHT, 3.0));
        tree.set_anchor(line, Anchor::BOTTOM_LEFT);
        tree.set_origin(line, Anchor::BOTTOM_LEFT);
        tree.set_y(line, -1.0);
        let dot = circle(tree, line, &mut me.circulars);
        at(tree, dot, Anchor::CENTRE);
        tree.set_size(dot, v2(18.0, 3.0));
        let fade = tree.add(middle, Kind::Box);
        tree.set_colour(fade, ColourInfo::gradient_horizontal(SrgbColour(opacity(gray_byte(0.1 * 255.0), 0.0)), SrgbColour(gray_byte(0.1 * 255.0))));
        tree.set_width(fade, 50.0);
        tree.set_relative_size_axes(fade, Axes::Y);
        tree.set_height(fade, 1.0);
        at(tree, fade, Anchor::TOP_RIGHT);
        // right buttons
        tree.set_type_name(right, "Container");
        tree.set_relative_size_axes(right, Axes::Y);
        tree.set_height(right, 1.0);
        tree.set_auto_size_axes(right, Axes::X);
        at(tree, right, Anchor::TOP_RIGHT);
        let rb = fill_box(tree, right);
        tree.set_colour(rb, col(gray_byte(0.1 * 255.0)));
        let right_flow = tree.add(right, Kind::FillFlow);
        at(tree, right_flow, Anchor::TOP_RIGHT);
        tree.set_direction(right_flow, FillDirection::Horizontal);
        tree.set_relative_size_axes(right_flow, Axes::Y);
        tree.set_height(right_flow, 1.0);
        tree.set_auto_size_axes(right_flow, Axes::X);
        me.add_button(tree, input, right_flow, spec("ToolbarNewsButton", g.news.clone(), "news", "get up-to-date on community happenings", None, true, 1.0, true, true), &playback, grey, false);
        // osu-rs: in the grey-offline (app) toolbar this button is ours — osu-rs's own releases, undimmed and clickable (the last
        // argument is `offline_works`, passed `own_pages` so the oracle path keeps lazer's text and silence)
        let changelog_desc = if own_pages { "track recent osu-rs updates" } else { "track recent dev updates in the osu! ecosystem" };
        me.add_button(tree, input, right_flow, spec("ToolbarChangelogButton", g.changelog.clone(), "changelog", changelog_desc, None, true, 1.0, true, true), &playback, grey, own_pages);
        me.add_button(tree, input, right_flow, spec("ToolbarWikiButton", g.wiki.clone(), "wiki", "knowledge base", None, true, 1.0, true, true), &playback, grey, false);
        me.add_button(tree, input, right_flow, spec("ToolbarRankingsButton", g.ranking.clone(), "rankings", "find out who's the best right now", None, true, 1.0, true, true), &playback, grey, false);
        me.add_button(tree, input, right_flow, spec("ToolbarBeatmapListingButton", g.beatmap.clone(), "beatmap listing", "browse for new beatmaps", h("CTRL-B"), true, 1.0, true, true), &playback, grey, false);
        me.add_button(tree, input, right_flow, spec("ToolbarChatButton", g.chat.clone(), "chat", "join the real-time discussion", h("F8"), true, 1.0, true, true), &playback, grey, false);
        me.add_button(tree, input, right_flow, spec("ToolbarSocialButton", g.global.clone(), "home", "view your friends and spectate other players", h("F9"), true, 1.0, true, true), &playback, grey, false);
        let music = me.add_button(tree, input, right_flow, spec("ToolbarMusicButton", g.music.clone(), "now playing", "manage the currently playing track", h("F6"), true, 1.0, true, true), &playback, grey, false);
        me.add_music_volume(tree, music);
        me.add_user_button(tree, input, right_flow, &g, &playback, (grey, own_pages));
        me.add_clock(tree, input, right_flow, &playback);
        let mut notif = spec("ToolbarNotificationButton", g.notification.clone(), "notifications", "waiting for 'ya", h("CTRL-N"), true, 1.0, true, true);
        notif.online = true;
        // osu-rs has a notification panel of its own, so this button works offline
        me.add_button(tree, input, right_flow, notif, &playback, grey, true);
        // HoverInterceptor: front-most, sees the hover without handling it
        let interceptor = composite(tree, root, "HoverInterceptor");
        tree.set_relative_size_axes(interceptor, Axes::BOTH);
        tree.set_input(interceptor, InputProps { handle_positional_input: true, ..InputProps::DEFAULT });
        {
            let s = shared.clone();
            input.set_handler(
                interceptor,
                Box::new(move |_t, _c, ev| {
                    match &ev.kind {
                        EventKind::Hover => s.gradient_hover.set(true),
                        EventKind::HoverLost => s.gradient_hover.set(false),
                        _ => {}
                    }
                    false
                }),
            );
        }
        // PopOut state: hidden above the screen until `show`
        tree.set_alpha(root, 0.0);
        me.apply_mode(tree);
        me
    }

    #[allow(clippy::too_many_arguments)]
    fn add_button(&mut self, tree: &mut Tree, input: &mut InputManager, parent: NodeId, spec: ButtonSpec, playback: &LastHoverPlayback, grey: bool, offline_works: bool) -> NodeId {
        self.add_button_in(tree, input, parent, spec, playback, grey, offline_works, None, true)
    }

    /// lazer: ToolbarButton() plus the setters of its subclasses. Returns the `ButtonContent` node.
    #[allow(clippy::too_many_arguments)]
    fn add_button_in(&mut self, tree: &mut Tree, input: &mut InputManager, parent: NodeId, spec: ButtonSpec, playback: &LastHoverPlayback, grey: bool, offline_works: bool, content_padding: Option<MarginPadding>, click_sounds: bool) -> NodeId {
        let root = composite(tree, parent, spec.type_name);
        tree.set_auto_size_axes(root, Axes::X);
        tree.set_relative_size_axes(root, Axes::Y);
        tree.set_height(root, 1.0);
        let enabled = Rc::new(Cell::new(!(grey && spec.online) || offline_works));
        add_hover_sounds(tree, input, root, HoverSampleSet::Default, click_sounds, playback.clone(), enabled.clone());
        let content = tree.add(root, Kind::Container);
        // lazer: OsuClickableContainer.load: `content.RelativeSizeAxes = Both & ~AutoSizeAxes; content.AutoSizeAxes = AutoSizeAxes`
        tree.set_relative_size_axes(content, Axes::Y);
        tree.set_height(content, 1.0);
        tree.set_auto_size_axes(content, Axes::X);
        let button_content = tree.add(content, Kind::Container);
        tree.set_width(button_content, HEIGHT * spec.width_factor);
        tree.set_relative_size_axes(button_content, Axes::Y);
        tree.set_height(button_content, 1.0);
        tree.set_padding(button_content, content_padding.unwrap_or(MarginPadding::all(PADDING)));
        if spec.type_name == "ToolbarMusicButton" {
            tree.set_auto_size_axes(button_content, Axes::X);
        }
        let background = tree.add(button_content, Kind::Container);
        tree.set_relative_size_axes(background, Axes::BOTH);
        tree.set_masking(background, true);
        tree.set_corner_radius(background, 6.0);
        tree.set_corner_exponent(background, 3.0);
        let hover_bg = fill_box(tree, background);
        tree.set_colour(hover_bg, col(opacity(gray_byte(80.0), 180.0 / 255.0)));
        tree.set_blending(hover_bg, BlendingParameters::ADDITIVE);
        tree.set_alpha(hover_bg, 0.0);
        let flash = fill_box(tree, background);
        tree.set_alpha(flash, 0.0);
        tree.set_colour(flash, col(opacity(Color4::WHITE, 100.0 / 255.0)));
        tree.set_blending(flash, BlendingParameters::ADDITIVE);
        let flow = tree.add(button_content, Kind::FillFlow);
        tree.set_direction(flow, FillDirection::Horizontal);
        at(tree, flow, Anchor::TOP_CENTRE);
        tree.set_padding(flow, pad(HEIGHT / 2.0, 0.0, HEIGHT / 2.0, 0.0));
        tree.set_relative_size_axes(flow, Axes::Y);
        tree.set_height(flow, 1.0);
        tree.set_auto_size_axes(flow, Axes::X);
        if spec.type_name == "ToolbarMusicButton" {
            tree.set_padding(flow, pad(HEIGHT / 4.0, 0.0, HEIGHT / 4.0, 0.0));
        }
        let icon_container = composite(tree, flow, "ConstrainedIconContainer");
        tree.set_anchor(icon_container, Anchor::CENTRE_LEFT);
        tree.set_origin(icon_container, Anchor::CENTRE_LEFT);
        tree.set_size(icon_container, v2(20.0, 20.0));
        tree.set_alpha(icon_container, 0.0);
        if spec.icon.is_some() || true {
            let icon = osu_ui::icons::add_sprite_icon(tree, icon_container, spec.icon.clone());
            tree.set_alpha(icon_container, 1.0);
            self.icons.push((icon_container, icon));
            // ToolbarRulesetTabButton: `IconContainer.Colour = active ? #00FFAA : GrayF`; osu! is the selected ruleset
            if spec.type_name == "RulesetButton" {
                tree.set_colour(icon_container, col(from_hex("00ffaa")));
            }
        }
        // the overlay-open background (`ToolbarOverlayToggleButton.load`): `Depth = float.MaxValue`, so the last child of BackgroundContent
        let mut state_background = None;
        if spec.toggle {
            let sb = fill_box(tree, background);
            tree.set_colour(sb, col(opacity(from_hex("ff0542"), 180.0 / 255.0)));
            tree.set_blending(sb, BlendingParameters::ADDITIVE);
            tree.set_alpha(sb, 0.0);
            tree.change_child_depth(sb, f32::MAX);
            state_background = Some(sb);
            if spec.type_name == "ToolbarSettingsButton" {
                self.settings_background = Some(sb);
            }
            if spec.type_name == "ToolbarChangelogButton" {
                self.changelog_background = Some(sb);
            }
            if spec.type_name == "ToolbarUserButton" {
                self.profile_background = Some(sb);
            }
        }
        // the tooltip
        let tip = tree.add(content, Kind::FillFlow);
        tree.set_direction(tip, FillDirection::Vertical);
        tree.set_relative_size_axes(tip, Axes::BOTH);
        let anchor = if spec.tooltip_right { Anchor::TOP_RIGHT } else { Anchor::TOP_LEFT };
        tree.set_anchor(tip, if spec.tooltip_right { Anchor::BOTTOM_RIGHT } else { Anchor::BOTTOM_LEFT });
        tree.set_origin(tip, anchor);
        tree.set_position(tip, v2(if spec.tooltip_right { -5.0 } else { 5.0 }, 5.0));
        tree.set_alpha(tip, 0.0);
        let t1 = osu_text(tree, tip, spec.title, font(Typeface::Torus, 22.0, FontWeight::Bold));
        at(tree, t1, anchor);
        let sub = tree.add(tip, Kind::FillFlow);
        tree.set_auto_size_axes(sub, Axes::BOTH);
        at(tree, sub, anchor);
        tree.set_direction(sub, FillDirection::Horizontal);
        let description = if !enabled.get() && spec.type_name != "ToolbarBeatmapListingButton" { "Unavailable in osu-rs" } else { spec.description };
        osu_text(tree, sub, description, osu_ui::OsuFont::default_font());
        if let Some(h) = spec.hotkey {
            hotkey_display(tree, sub, h);
        }
        // input
        tree.set_input(root, InputProps { handle_positional_input: true, ..InputProps::DEFAULT });
        let shared = self.shared.clone();
        let (is_settings, is_home, is_listing, is_notif, is_changelog, is_user) =
            (spec.type_name == "ToolbarSettingsButton", spec.type_name == "ToolbarHomeButton", spec.type_name == "ToolbarBeatmapListingButton", spec.type_name == "ToolbarNotificationButton", spec.type_name == "ToolbarChangelogButton", spec.type_name == "ToolbarUserButton");
        // like the changelog click, the user click is reported only on the grey-offline toolbar (`offline_works = grey`)
        let user_live = is_user && offline_works;
        // the changelog click is reported only on the grey-offline toolbar, which passes `offline_works = grey` for it
        let changelog_live = is_changelog && offline_works;
        if is_listing {
            self.listing = Some(enabled.clone());
        }
        let en = enabled.clone();
        input.set_handler(
            root,
            Box::new(move |tree, _ctx, ev| match &ev.kind {
                EventKind::Hover => {
                    tree.apply_op(hover_bg, Op::FadeIn { duration: 300.0, easing: Easing::OutQuint });
                    tree.apply_op(tip, Op::FadeIn { duration: 200.0, easing: Easing::OutQuint });
                    true
                }
                EventKind::HoverLost => {
                    tree.apply_op(hover_bg, Op::FadeOut { duration: 200.0, easing: Easing::Out });
                    tree.apply_op(tip, Op::FadeOut { duration: 100.0, easing: Easing::Out });
                    false
                }
                EventKind::MouseDown { .. } => false,
                EventKind::Click { .. } => {
                    // OnClick: flashBackground.FadeIn(50).Then().FadeOutFromOne(800, OutQuint); tooltipContainer.FadeOut(100)
                    let s = tree.apply_op(flash, Op::FadeIn { duration: 50.0, easing: Easing::None });
                    tree.seq_then(s, 0.0);
                    tree.seq_append_op(s, Op::FadeOutFromOne { duration: 800.0, easing: Easing::OutQuint });
                    tree.apply_op(tip, Op::FadeOut { duration: 100.0, easing: Easing::None });
                    if is_listing && !en.get() {
                        // osu-rs: greyed, but the click still reports so the app can say why
                        shared.events.borrow_mut().push(ToolbarEvent::ToggleBeatmapListing);
                    }
                    if en.get() {
                        if is_settings {
                            shared.events.borrow_mut().push(ToolbarEvent::ToggleSettings);
                        } else if is_listing {
                            shared.events.borrow_mut().push(ToolbarEvent::ToggleBeatmapListing);
                        } else if is_notif {
                            shared.events.borrow_mut().push(ToolbarEvent::ToggleNotifications);
                        } else if changelog_live {
                            shared.events.borrow_mut().push(ToolbarEvent::ToggleChangelog);
                        } else if user_live {
                            shared.events.borrow_mut().push(ToolbarEvent::ToggleProfile);
                        } else if is_home {
                            shared.events.borrow_mut().push(ToolbarEvent::Home);
                        }
                    }
                    true
                }
                _ => false,
            }),
        );
        if is_notif {
            self.notification_content = content;
            self.notification_background = state_background;
        }
        self.buttons.push(Button { root, state_background });
        button_content
    }

    /// lazer: ToolbarMusicButton.load (the volume bar)
    fn add_music_volume(&mut self, tree: &mut Tree, button_content: NodeId) {
        let flow = tree.node(button_content).children.last().copied().expect("flow");
        let bar = composite(tree, flow, "CircularContainer");
        self.circulars.push(bar);
        tree.set_anchor(bar, Anchor::CENTRE_LEFT);
        tree.set_origin(bar, Anchor::CENTRE_LEFT);
        tree.set_width(bar, 3.0);
        tree.set_height(bar, 20.0);
        tree.set_margin(bar, pad(7.5, 0.0, 2.5, 0.0));
        tree.set_masking(bar, true);
        tree.set_corner_radius(bar, 1.5);
        let back = fill_box(tree, bar);
        tree.set_colour(back, col(opacity(Color4::WHITE, 0.25)));
        let level = tree.add(bar, Kind::Box);
        tree.set_relative_size_axes(level, Axes::BOTH);
        tree.set_width(level, 1.0);
        tree.set_height(level, 0.0);
        at(tree, level, Anchor::BOTTOM_LEFT);
        self.music_bar = Some(level);
    }

    /// `AudioManager.Volume` changed: `volumeBar.ResizeHeightTo(volume, 200, OutQuint)`
    pub fn set_volume(&mut self, volume: f32) {
        self.volume = volume;
        self.volume_pending = true;
    }

    /// lazer: ToolbarUserButton.load (offline: lazer's GuestUser with the guest avatar)
    fn add_user_button(&mut self, tree: &mut Tree, input: &mut InputManager, parent: NodeId, g: &ToolbarGlyphs, playback: &LastHoverPlayback, (grey, own_pages): (bool, bool)) {
        let spec = ButtonSpec { type_name: "ToolbarUserButton", icon: None, title: "", description: "", hotkey: None, tooltip_right: false, width_factor: 1.0, toggle: true, online: true };
        let content = self.add_button(tree, input, parent, spec, playback, grey, own_pages);
        tree.set_auto_size_axes(content, Axes::X);
        let flow = *tree.node(content).children.last().expect("flow");
        // the icon container the button made stays hidden (no overlay icon)
        if let Some((c, _)) = self.icons.pop() {
            tree.set_alpha(c, 0.0);
        }
        let name = osu_text(tree, flow, "Guest", osu_ui::OsuFont::default_font());
        at(tree, name, Anchor::CENTRE_LEFT);
        tree.set_margin(name, pad(0.0, 0.0, 5.0, 0.0));
        let avatar_box = tree.add(flow, Kind::Container);
        tree.set_masking(avatar_box, true);
        tree.set_corner_radius(avatar_box, 4.0);
        tree.set_size(avatar_box, v2(32.0, 32.0));
        at(tree, avatar_box, Anchor::CENTRE_LEFT);
        tree.set_edge_effect(avatar_box, EdgeEffect { kind: EdgeEffectType::Shadow, radius: 4.0, roundness: 0.0, offset: Vec2::ZERO, colour: opacity(Color4::BLACK, 0.1), hollow: false });
        let updateable = composite(tree, avatar_box, "UpdateableAvatar");
        tree.set_relative_size_axes(updateable, Axes::BOTH);
        let wrapper = composite(tree, updateable, "DelayedLoadWrapper");
        tree.set_relative_size_axes(wrapper, Axes::BOTH);
        let sprite = tree.add(wrapper, Kind::Sprite);
        tree.set_type_name(sprite, "DrawableAvatar");
        tree.set_relative_size_axes(sprite, Axes::BOTH);
        tree.set_texture(sprite, g.guest_avatar.clone());
        tree.set_fill_mode(sprite, FillMode::Fit);
        at(tree, sprite, Anchor::CENTRE);
    }

    /// lazer: ToolbarClock
    fn add_clock(&mut self, tree: &mut Tree, input: &mut InputManager, parent: NodeId, playback: &LastHoverPlayback) {
        let root = composite(tree, parent, "ToolbarClock");
        tree.set_relative_size_axes(root, Axes::Y);
        tree.set_height(root, 1.0);
        tree.set_auto_size_axes(root, Axes::X);
        add_hover_sounds(tree, input, root, HoverSampleSet::Default, true, playback.clone(), Rc::new(Cell::new(true)));
        let content = tree.add(root, Kind::Container);
        // lazer: OsuClickableContainer.load (`content.RelativeSizeAxes = Both & ~AutoSizeAxes`)
        tree.set_relative_size_axes(content, Axes::Y);
        tree.set_height(content, 1.0);
        tree.set_auto_size_axes(content, Axes::X);
        let outer = tree.add(content, Kind::Container);
        tree.set_relative_size_axes(outer, Axes::Y);
        tree.set_height(outer, 1.0);
        tree.set_auto_size_axes(outer, Axes::X);
        tree.set_padding(outer, MarginPadding::all(PADDING));
        let masked = tree.add(outer, Kind::Container);
        tree.set_relative_size_axes(masked, Axes::BOTH);
        tree.set_masking(masked, true);
        tree.set_corner_radius(masked, 6.0);
        tree.set_corner_exponent(masked, 3.0);
        let hover = fill_box(tree, masked);
        tree.set_colour(hover, col(opacity(gray_byte(80.0), 180.0 / 255.0)));
        tree.set_blending(hover, BlendingParameters::ADDITIVE);
        tree.set_alpha(hover, 0.0);
        let flash = fill_box(tree, masked);
        tree.set_alpha(flash, 0.0);
        tree.set_colour(flash, col(opacity(Color4::WHITE, 100.0 / 255.0)));
        tree.set_blending(flash, BlendingParameters::ADDITIVE);
        let flow = tree.add(outer, Kind::FillFlow);
        tree.set_relative_size_axes(flow, Axes::Y);
        tree.set_height(flow, 1.0);
        tree.set_auto_size_axes(flow, Axes::X);
        tree.set_direction(flow, FillDirection::Horizontal);
        tree.set_spacing(flow, v2(5.0, 5.0));
        tree.set_padding(flow, MarginPadding::all(10.0));
        // AnalogClockDisplay
        let pink = from_hex("ff99cc");
        let analog = composite(tree, flow, "AnalogClockDisplay");
        at(tree, analog, Anchor::CENTRE_LEFT);
        tree.set_size(analog, v2(22.0, 22.0));
        let ring = composite(tree, analog, "CircularContainer");
        self.circulars.push(ring);
        tree.set_relative_size_axes(ring, Axes::BOTH);
        tree.set_masking(ring, true);
        tree.set_border_thickness(ring, 2.0);
        tree.set_border_colour(ring, col(Color4::WHITE));
        let rb = fill_box(tree, ring);
        tree.set_always_present(rb, true);
        tree.set_alpha(rb, 0.0);
        const THICK: f32 = 2.4;
        let mut large = |tree: &mut Tree, length: f32| {
            let h = composite(tree, analog, "LargeHand");
            tree.set_anchor(h, Anchor::CENTRE);
            tree.set_origin(h, Anchor::CUSTOM);
            tree.set_origin_position(h, v2(THICK / 2.0, THICK / 2.0));
            tree.set_height(h, THICK);
            tree.set_relative_size_axes(h, Axes::X);
            tree.set_width(h, length);
            let c = circle(tree, h, &mut self.circulars);
            tree.set_relative_size_axes(c, Axes::BOTH);
            tree.set_border_thickness(c, 0.7);
            tree.set_border_colour(c, col(from_hex("222222")));
            tree.set_colour(c, col(Color4::WHITE));
            h
        };
        let hour = large(tree, 0.34);
        let minute = large(tree, 0.48);
        let second = composite(tree, analog, "SecondHand");
        tree.set_relative_size_axes(second, Axes::X);
        tree.set_width(second, 0.66);
        tree.set_height(second, THICK * 0.7);
        tree.set_anchor(second, Anchor::CENTRE);
        tree.set_origin(second, Anchor::CUSTOM);
        tree.set_origin_position(second, v2(THICK * 0.7 * 2.0, THICK * 0.7 / 2.0));
        let sc = circle(tree, second, &mut self.circulars);
        tree.set_colour(sc, col(pink));
        tree.set_relative_size_axes(sc, Axes::BOTH);
        let centre = composite(tree, analog, "CentreCircle");
        at(tree, centre, Anchor::CENTRE);
        let c1 = circle(tree, centre, &mut self.circulars);
        at(tree, c1, Anchor::CENTRE);
        tree.set_size(c1, v2(THICK, THICK));
        tree.set_colour(c1, col(Color4::WHITE));
        let c2 = circle(tree, centre, &mut self.circulars);
        at(tree, c2, Anchor::CENTRE);
        tree.set_size(c2, v2(THICK * 0.7, THICK * 0.7));
        tree.set_colour(c2, col(pink));
        // DigitalClockDisplay
        let digital = composite(tree, flow, "DigitalClockDisplay");
        at(tree, digital, Anchor::CENTRE_LEFT);
        tree.set_auto_size_axes(digital, Axes::BOTH);
        let real_time = osu_text(tree, digital, "", osu_ui::OsuFont::default_font().with_fixed_width(true));
        tree.set_spacing(real_time, v2(-1.5, 0.0));
        let running = tree.add(digital, Kind::FillFlow);
        tree.set_y(running, 14.0);
        tree.set_colour(running, col(pink));
        tree.set_auto_size_axes(running, Axes::BOTH);
        tree.set_direction(running, FillDirection::Horizontal);
        tree.set_spacing(running, v2(2.0, 0.0));
        osu_text(tree, running, "running", font(Typeface::Torus, 10.0, FontWeight::SemiBold));
        let game_time = osu_text(tree, running, "", font(Typeface::Torus, 10.0, FontWeight::SemiBold).with_fixed_width(true));
        tree.set_spacing(game_time, v2(-0.5, 0.0));
        tree.set_input(root, InputProps { handle_positional_input: true, ..InputProps::DEFAULT });
        let shared = self.shared.clone();
        let mode = Rc::new(Cell::new(self.clock.mode));
        let mode_in = mode.clone();
        input.set_handler(
            root,
            Box::new(move |tree, _c, ev| match &ev.kind {
                EventKind::Hover => {
                    tree.apply_op(hover, Op::FadeIn { duration: 200.0, easing: Easing::None });
                    false
                }
                EventKind::HoverLost => {
                    tree.apply_op(hover, Op::FadeOut { duration: 200.0, easing: Easing::None });
                    false
                }
                EventKind::Click { .. } => {
                    tree.apply_op(flash, Op::FadeOutFromOne { duration: 800.0, easing: Easing::OutQuint });
                    let next = mode_in.get().cycled();
                    mode_in.set(next);
                    shared.events.borrow_mut().push(ToolbarEvent::ClockMode(next));
                    false
                }
                _ => false,
            }),
        );
        self.clock = ClockParts { hover, flash, analog, hands: [hour, minute, second], digital, real_time, running, game_time, last_second: None, mode: self.clock.mode, use_24: self.clock.use_24, show_runtime: false };
    }

    /// lazer: ToolbarClock.LoadComplete (`clockDisplayMode.BindValueChanged`)
    fn apply_mode(&mut self, tree: &mut Tree) {
        let m = self.clock.mode;
        let show_analog = matches!(m, ClockDisplayMode::Analog | ClockDisplayMode::Full);
        let show_digital = m != ClockDisplayMode::Analog;
        let show_runtime = matches!(m, ClockDisplayMode::DigitalWithRuntime | ClockDisplayMode::Full);
        tree.apply_op(self.clock.digital, Op::FadeTo { alpha: if show_digital { 1.0 } else { 0.0 }, duration: 0.0, easing: Easing::None });
        self.clock.show_runtime = show_runtime;
        tree.apply_op(self.clock.running, Op::FadeTo { alpha: if show_runtime { 1.0 } else { 0.0 }, duration: 0.0, easing: Easing::None });
        tree.apply_op(self.clock.analog, Op::FadeTo { alpha: if show_analog { 1.0 } else { 0.0 }, duration: 0.0, easing: Easing::None });
    }

    pub fn clock_mode(&self) -> ClockDisplayMode {
        self.clock.mode
    }

    /// `ToolbarClockDisplayMode` changed (the setting, or a click)
    pub fn set_clock_mode(&mut self, tree: &mut Tree, mode: ClockDisplayMode) {
        if self.clock.mode != mode {
            self.clock.mode = mode;
            self.apply_mode(tree);
        }
    }

    /// `Prefer24HourTime` changed: `DigitalClockDisplay.Use24HourDisplay` (the text is rewritten at once)
    pub fn set_prefer_24_hour(&mut self, tree: &mut Tree, v: bool, now: TimeOfDay) {
        if self.clock.use_24 != v {
            self.clock.use_24 = v;
            self.opts_24.set(v);
            self.update_clock_text(tree, now, None);
        }
    }

    /// lazer: Toolbar.PopIn (blocked while the user hid it or the screen disables overlays: the caller decides with `allowed`)
    pub fn show(&mut self, tree: &mut Tree) {
        if self.hidden_by_user || self.shown {
            return;
        }
        self.shown = true;
        tree.apply_op(self.root, Op::MoveToY { y: 0.0, duration: crate::fast_mode::duration(TRANSITION_TIME), easing: Easing::OutQuint });
        tree.apply_op(self.root, Op::FadeIn { duration: crate::fast_mode::duration(TRANSITION_TIME / 4.0), easing: Easing::OutQuint });
    }

    /// lazer: Toolbar.PopOut
    pub fn hide(&mut self, tree: &mut Tree) {
        if !self.shown {
            return;
        }
        self.shown = false;
        let h = tree.draw_size(self.root).y;
        tree.apply_op(self.root, Op::MoveToY { y: -h, duration: crate::fast_mode::duration(TRANSITION_TIME), easing: Easing::OutQuint });
        tree.apply_op(self.root, Op::FadeOut { duration: crate::fast_mode::duration(TRANSITION_TIME), easing: Easing::InQuint });
    }

    pub fn is_shown(&self) -> bool {
        self.shown
    }

    /// `OsuGame.toolbarOffset`: `Toolbar.Position.Y + Toolbar.DrawHeight`
    pub fn offset(&self, tree: &Tree) -> f32 {
        tree.node(self.root).position.y + tree.draw_size(self.root).y
    }

    /// Whether `screen` (a point in window pixels) is over the toolbar's bar.
    pub fn contains(&self, tree: &Tree, screen: Vec2) -> bool {
        tree.node(self.root).is_present() && tree.screen_space_draw_quad(self.root).contains(screen)
    }

    /// `ToolbarOverlayToggleButton.stateChanged` of the settings button: the overlay's `State`.
    pub fn set_settings_open(&self, tree: &mut Tree, open: bool) {
        if let Some(b) = self.settings_background {
            if open {
                tree.apply_op(b, Op::FadeIn { duration: 200.0, easing: Easing::OutQuint });
            } else {
                tree.apply_op(b, Op::FadeOut { duration: 200.0, easing: Easing::OutQuint });
            }
        }
    }

    /// `ToolbarOverlayToggleButton.stateChanged` of the user button (osu-rs's local profile page, shown by the host).
    pub fn set_profile_open(&self, tree: &mut Tree, open: bool) {
        if let Some(b) = self.profile_background {
            tree.apply_op(b, if open { Op::FadeIn { duration: 200.0, easing: Easing::OutQuint } } else { Op::FadeOut { duration: 200.0, easing: Easing::OutQuint } });
        }
    }

    /// `ToolbarOverlayToggleButton.stateChanged` of the changelog button (osu-rs's releases panel, shown by the host).
    pub fn set_changelog_open(&self, tree: &mut Tree, open: bool) {
        if let Some(b) = self.changelog_background {
            if open {
                tree.apply_op(b, Op::FadeIn { duration: 200.0, easing: Easing::OutQuint });
            } else {
                tree.apply_op(b, Op::FadeOut { duration: 200.0, easing: Easing::OutQuint });
            }
        }
    }

    // lazer: ToolbarRulesetSelector.cs ToolbarRulesetSelector.currentDisabledChanged
    pub fn set_ruleset_locked(&mut self, tree: &mut Tree, locked: bool) {
        if self.ruleset_locked == locked {
            return;
        }
        self.ruleset_locked = locked;
        tree.set_input(self.selector, InputProps { propagate_input: !locked, ..InputProps::DEFAULT });
        let colour = if locked { gray_byte(128.0) } else { Color4::WHITE };
        tree.apply_op(self.selector, Op::FadeColour { colour: col(colour), duration: 300.0, easing: Easing::None });
    }

    // lazer: ToolbarOverlayToggleButton.cs ToolbarOverlayToggleButton.stateChanged
    pub fn set_notifications_open(&mut self, tree: &mut Tree, open: bool) {
        if self.notification_open != open {
            self.notification_open = open;
            if let Some(bg) = self.notification_background {
                tree.apply_op(bg, Op::FadeTo { alpha: if open { 1.0 } else { 0.0 }, duration: 200.0, easing: Easing::OutQuint });
            }
        }
    }

    // lazer: ToolbarNotificationButton.cs ToolbarNotificationButton.load and CountCircle.Count
    pub fn set_unread_count(&mut self, tree: &mut Tree, count: usize) {
        if self.notification_count.as_ref().map_or(0, |c| c.count) == count {
            return;
        }
        let badge = self.notification_count.get_or_insert_with(|| {
            let root = composite(tree, self.notification_content, "CountCircle");
            tree.set_relative_position_axes(root, Axes::BOTH);
            tree.set_position(root, v2(0.7, 0.25));
            tree.set_origin(root, Anchor::CENTRE);
            tree.set_height(root, 16.0);
            tree.set_auto_size_axes(root, Axes::X);
            tree.set_alpha(root, 0.0);
            let circle = circle(tree, root, &mut self.circulars);
            tree.set_relative_size_axes(circle, Axes::BOTH);
            tree.set_colour(circle, col(from_hex("ff0000")));
            let text = osu_text(tree, root, "", font(Typeface::Torus, 14.0, FontWeight::Bold));
            at(tree, text, Anchor::CENTRE);
            tree.set_y(text, -1.0);
            tree.set_padding(text, MarginPadding::all(5.0));
            tree.set_use_full_glyph_height(text, true);
            CountCircle { root, circle, text, count: 0 }
        });
        if count == 0 {
            tree.apply_op(badge.root, Op::FadeOut { duration: 200.0, easing: Easing::OutQuint });
        } else {
            if count > badge.count {
                tree.apply_op(badge.circle, Op::FlashColour { colour: col(Color4::WHITE), duration: 600.0, easing: Easing::OutQuint });
                let seq = tree.apply_op(badge.root, Op::ScaleTo { scale: v2(1.1, 1.1), duration: 0.0, easing: Easing::None });
                tree.seq_append_op(seq, Op::ScaleTo { scale: v2(1.0, 1.0), duration: 600.0, easing: Easing::OutElastic });
            }
            tree.set_text_fmt(badge.text, format_args!("{}", crate::hud::util::Thousands(count as i64)));
            tree.apply_op(badge.root, Op::FadeIn { duration: 200.0, easing: Easing::OutQuint });
        }
        badge.count = count;
    }

    /// osu-rs: only enable the beatmap listing action while downloads are available.
    pub fn set_listing_enabled(&self, _tree: &mut Tree, enabled: bool) {
        if let Some(cell) = &self.listing {
            cell.set(enabled);
        }
    }

    /// What clicks asked for since the last call.
    pub fn take_events(&self) -> Vec<ToolbarEvent> {
        std::mem::take(&mut *self.shared.events.borrow_mut())
    }

    /// Once a frame, after the input update and before `Tree::update`. `now` is the time of day, `game_ms` the game clock
    /// (`Clock.CurrentTime`, the "running" text).
    pub fn update(&mut self, tree: &mut Tree, now: TimeOfDay, game_ms: f64) {
        if self.volume_pending {
            self.volume_pending = false;
            if let Some(b) = self.music_bar {
                tree.apply_op(b, Op::ResizeHeightTo { height: self.volume, duration: 200.0, easing: Easing::OutQuint });
            }
        }
        // lazer/framework: CircularContainer.Update
        for &c in &self.circulars {
            let ds = tree.draw_size(c);
            tree.set_corner_radius(c, ds.x.min(ds.y) / 2.0);
        }
        // ConstrainedIconContainer.Update
        for &(container, icon) in &self.icons {
            let cs = tree.draw_size(container);
            let is = tree.draw_size(icon) ;
            let isz = tree.node(icon).size;
            let _ = is;
            if isz.x > 0.0 {
                let fit = (cs.x / isz.x).min(cs.y / isz.y);
                tree.set_scale(icon, v2(fit, fit));
                at(tree, icon, Anchor::CENTRE);
            }
        }
        // ToolbarBackground.updateState
        let hover = self.shared.gradient_hover.get();
        if hover != self.gradient_shown {
            self.gradient_shown = hover;
            if hover {
                tree.apply_op(self.gradient, Op::FadeIn { duration: 2500.0, easing: Easing::OutQuint });
            } else {
                tree.apply_op(self.gradient, Op::FadeOut { duration: 200.0, easing: Easing::OutQuint });
            }
        }
        // ClockDisplay.Update: once a second
        if self.clock.last_second != Some(now.second) {
            self.clock.last_second = Some(now.second);
            self.update_clock_text(tree, now, Some(game_ms));
            self.update_analog(tree, now);
        }
    }

    /// lazer: DigitalClockDisplay.UpdateDisplay
    fn update_clock_text(&mut self, tree: &mut Tree, now: TimeOfDay, game_ms: Option<f64>) {
        let s = if self.clock.use_24 {
            format!("{:02}:{:02}:{:02}", now.hour, now.minute, now.second)
        } else {
            let h12 = if now.hour.is_multiple_of(12) { 12 } else { now.hour % 12 };
            format!("{}:{:02}:{:02} {}", h12, now.minute, now.second, if now.hour < 12 { "AM" } else { "PM" })
        };
        tree.set_text(self.clock.real_time, &s);
        if let Some(ms) = game_ms {
            // `new TimeSpan(TicksPerSecond * (int)(Clock.CurrentTime / 1000)):c`
            let total = (ms / 1000.0) as i64;
            let (d, h, m, sec) = (total / 86400, total / 3600 % 24, total / 60 % 60, total % 60);
            let text = if d > 0 { format!("{d}.{h:02}:{m:02}:{sec:02}") } else { format!("{h:02}:{m:02}:{sec:02}") };
            tree.set_text(self.clock.game_time, &text);
        }
    }

    /// lazer: AnalogClockDisplay.UpdateDisplay / updateRotation
    fn update_analog(&mut self, tree: &mut Tree, now: TimeOfDay) {
        let second_fractional = now.second as f32 / 60.0;
        let minute_fractional = (now.minute as f32 + second_fractional) / 60.0;
        let hour_fractional = ((minute_fractional + now.hour as f32) % 12.0) / 12.0;
        for (hand, fraction) in [(self.clock.hands[0], hour_fractional), (self.clock.hands[1], minute_fractional), (self.clock.hands[2], second_fractional)] {
            let rotation = fraction * 360.0 - 90.0;
            let current = tree.node(hand).rotation;
            if (current - rotation).abs() > 180.0 {
                // a hand completing a rotation: animate, then move back one full rotation
                let mut anim = rotation;
                while anim < current {
                    anim += 180.0;
                }
                let s = tree.apply_op(hand, Op::RotateTo { rotation: anim, duration: 320.0, easing: Easing::OutElastic });
                tree.seq_then(s, 0.0);
                tree.seq_append_op(s, Op::RotateTo { rotation, duration: 0.0, easing: Easing::None });
            } else {
                tree.apply_op(hand, Op::RotateTo { rotation, duration: 320.0, easing: Easing::OutElastic });
            }
        }
    }
}

/// `ToolbarRulesetTabButton.RulesetButton`: `ButtonContent.Padding = new MarginPadding(PADDING) { Bottom = 5 }`
fn ruleset_padding() -> MarginPadding {
    pad(PADDING, PADDING, PADDING, 5.0)
}

/// lazer: HotkeyDisplay (one `HotkeyBox`)
fn hotkey_display(tree: &mut Tree, parent: NodeId, keys: &str) {
    let d = composite(tree, parent, "HotkeyDisplay");
    tree.set_auto_size_axes(d, Axes::BOTH);
    at(tree, d, Anchor::BOTTOM_LEFT);
    tree.set_margin(d, pad(3.0, 0.0, 0.0, 0.0));
    let flow = tree.add(d, Kind::FillFlow);
    tree.set_auto_size_axes(flow, Axes::BOTH);
    tree.set_direction(flow, FillDirection::Horizontal);
    tree.set_spacing(flow, v2(5.0, 5.0));
    let hb = composite(tree, flow, "HotkeyBox");
    tree.set_auto_size_axes(hb, Axes::BOTH);
    tree.set_masking(hb, true);
    tree.set_corner_radius(hb, 3.0);
    let bg = fill_box(tree, hb);
    tree.set_colour(bg, col(opacity(Color4::BLACK, 0.7)));
    let t = osu_text(tree, hb, keys, font(Typeface::Torus, 12.0, FontWeight::Bold));
    tree.set_margin(t, pad(5.0, 0.0, 5.0, 1.0));
    tree.set_colour(t, col(from_hex("aaaaaa")));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn toolbar_locks_the_whole_selector_and_fades_the_actual_unread_count() {
        let mut tree = Tree::new();
        let root = tree.root();
        tree.set_size(root, v2(1280.0, 720.0));
        let mut input = InputManager::new();
        let mut bar = Toolbar::new(&mut tree, &mut input, root, ToolbarOptions {
            glyphs: ToolbarGlyphs::load(Path::new("missing-toolbar-test-assets")),
            playback: LastHoverPlayback::default(),
            grey_offline: true,
            prefer_24_hour: false,
            display_mode: ClockDisplayMode::Full,
            show_hotkeys: true,
            own_pages: true,
        });
        tree.update();
        bar.show(&mut tree);
        bar.set_ruleset_locked(&mut tree, true);
        bar.set_unread_count(&mut tree, 1);
        tree.update();
        tree.set_clock_time(ClockId(0), 650.0);
        tree.update();
        assert!(!tree.node(bar.selector).input.propagate_input);
        assert_eq!(tree.node(bar.selector).colour, col(gray_byte(128.0)));
        let badge = bar.notification_count.as_ref().unwrap();
        let (node, text) = (badge.root, badge.text);
        assert_eq!(tree.node(node).alpha, 1.0);
        assert_eq!(tree.node(text).text.as_ref().unwrap().text, "1");
        bar.set_unread_count(&mut tree, 1234);
        assert_eq!(tree.node(text).text.as_ref().unwrap().text, "1,234");
        bar.set_unread_count(&mut tree, 0);
        bar.set_ruleset_locked(&mut tree, false);
        bar.set_notifications_open(&mut tree, true);
        tree.update();
        tree.set_clock_time(ClockId(0), 1000.0);
        tree.update();
        assert!(tree.node(bar.selector).input.propagate_input);
        assert_eq!(tree.node(bar.selector).colour, col(Color4::WHITE));
        assert_eq!(tree.node(node).alpha, 0.0);
        assert_eq!(tree.node(bar.notification_background.unwrap()).alpha, 1.0);
    }
}
