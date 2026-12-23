//! lazer's notifications: `SimpleNotification`, `ProgressNotification` (and the completion notification it posts) in the toast tray at the
//! top right of the screen.
//!
//! lazer: osu.Game/Overlays/Notifications/Notification.cs, SimpleNotification.cs, ProgressNotification.cs, ProgressCompletionNotification.cs
//! lazer: osu.Game/Overlays/NotificationOverlay.cs (`Post`, `WIDTH`), NotificationOverlayToastTray.cs (`Post`, the 2.5 and 12 s of a toast)
//! lazer: osu.Game/Updater/UpdateManager.cs (`UpdateDownloadProgressNotification`, `UpdateReadyNotification`)
//!
//! A notification is a box with an icon on the left, the text, and a close button; it slides in from the right with a white flash, and
//! a progress notification has a bar along its bottom edge and a spinner in its icon. The host calls [`NotificationOverlay::update`]
//! once a frame, with the time it set on the tree's clock, and drains [`NotificationOverlay::take_events`].
//!
//! A toast that was not clicked moves into the notification panel (`panel.rs`, after `attach_panel`), where it waits unread; with no panel
//! attached it is gone. A notification with `sticky` stays where it is until it is clicked or closed (the "update ready" one), a progress notification
//! slides away after its 2.5 s like any toast and goes on in the background, and the rest slide away after 12 s (important) or 2.5 s.
//! The close button and right-click fling a toast away. Dragging by hand, the close button's `HoverClickSounds` and the sound
//! debounce's real clock are left out. A toast that slides away leaves the flow when it starts to, as
//! lazer's does (`forwardNotification`: it moves into the tray).
//!
//! PROVEN against the oracle target `notification-panel` (`tests/it/notification_panel.rs`): the open panel with two simple notifications and an
//! active progress notification, from the slide-in to 3 s, including the `LoadingSpinner`'s beat-synced rotation, constant icon spin and triangles node.
//!
//! PROVEN against the oracle target `notification` (`crates/osu-lazer/tests/it/notification_toast.rs`): the tree of the tray with a
//! `SimpleNotification` over its slide-in, its 12 s and its slide-out, including the shadow under the toasts.

use crate::argon::spinner::damp_continuously;
use crate::colour::{from_hex, multiply, opacity};
use crate::main_menu::beat::{BeatSource, BeatSynced};
use crate::song_select::theme::OverlayColourProvider;
use crate::song_select::ui::{col, fill_box, font, gradient_v, named};
use crate::text::{add_osu_text_flow, osu_text_flow_add_text};
use osu_ui::icons::{add_sprite_icon, IconStore};
use osu_ui::tree::blur_kernel_size;
use osu_ui::*;
use std::cell::{Cell, RefCell};
use std::path::Path;
use std::rc::Rc;

mod panel;

/// lazer: `NotificationOverlay.WIDTH` (the tray's width, with its padding of 20)
pub const WIDTH: f32 = 320.0;
const TRAY_PADDING: f32 = 20.0;
/// lazer: `Notification.CORNER_RADIUS`
const CORNER_RADIUS: f32 = 6.0;
/// lazer: `NotificationOverlay.TRANSITION_LENGTH`
const TRANSITION_LENGTH: f64 = 600.0;
/// lazer: `NotificationOverlayToastTray.Post`: an important toast stays 12 s, any other 2.5 s
const IMPORTANT_MS: f64 = 12000.0;
const UNIMPORTANT_MS: f64 = 2500.0;
/// lazer: `OsuGameBase.SAMPLE_DEBOUNCE_TIME`
const SAMPLE_DEBOUNCE_MS: f64 = 500.0;
/// lazer: `NotificationOverlayToastTray`'s `BlurEffect.Sigma`
const SHADOW_SIGMA: f32 = 20.0;
const SPIN_DURATION: f64 = 3150.0;
const LOADING_SPINNER_SIZE: f32 = 22.0;
/// lazer: `OverlayColourScheme.Purple`, the notification overlay's `OverlayColourProvider`
const PURPLE: OverlayColourProvider = OverlayColourProvider::PURPLE;

pub type NotificationId = u32;

/// lazer: `ProgressNotificationState`
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ProgressState {
    Queued,
    Active,
    Completed,
    Cancelled,
}

/// What a notification asks of the host.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NotificationEvent {
    /// The notification was clicked with the left button (`Notification.Activated`).
    Activated(NotificationId),
    /// The close button of a progress notification that is queued or active (`ProgressNotification.CancelRequested`): its state is now
    /// cancelled; the host stops the work and closes it.
    CancelRequested(NotificationId),
    /// `Notification.Closed`
    Closed(NotificationId),
}

/// The glyphs notifications draw.
#[derive(Clone, Default)]
pub struct NotificationGlyphs {
    pub info_circle: Option<Texture>,
    pub volume_mute: Option<Texture>,
    pub check: Option<Texture>,
    pub check_circle: Option<Texture>,
    pub times: Option<Texture>,
    pub ban: Option<Texture>,
    pub download: Option<Texture>,
    pub circle_notch: Option<Texture>,
}

impl NotificationGlyphs {
    /// FontAwesome 5 Solid from the extracted resources in `assets`; with no fonts there every glyph is missing (icons draw nothing).
    pub fn load(assets: &Path) -> NotificationGlyphs {
        let Ok(mut s) = IconStore::load(assets) else { return NotificationGlyphs::default() };
        NotificationGlyphs {
            volume_mute: s.solid('\u{f6a9}'),
            info_circle: s.solid('\u{f05a}'),
            check: s.solid('\u{f00c}'),
            check_circle: s.solid('\u{f058}'),
            times: s.solid('\u{f00d}'),
            ban: s.solid('\u{f05e}'),
            download: s.solid('\u{f019}'),
            circle_notch: s.solid('\u{f1ce}'),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum NotifKind {
    Simple,
    Progress,
}

/// A notification to post.
#[derive(Clone)]
pub struct NotificationSpec {
    kind: NotifKind,
    pub text: String,
    /// `SimpleNotification.Icon` (16 px), or a progress notification's own glyph in its icon (34 px, dark gray)
    pub icon: Option<Texture>,
    /// `SimpleNotification.IconColour` (`IconContent.Colour`)
    pub icon_colour: Option<ColourInfo>,
    /// `Notification.IsImportant`: shows 12 s instead of 2.5
    pub important: bool,
    /// The left click closes it after `Activated` (`Activated` returned true).
    pub close_on_activate: bool,
    /// Stays until clicked or closed (see the module's shortcut).
    pub sticky: bool,
    /// `ProgressNotification.State` and `Progress` set before the notification is posted
    pub state: ProgressState,
    pub progress: f32,
    /// `PopInSampleName`
    pub pop_in_sample: &'static str,
}

impl NotificationSpec {
    // lazer: PlayerLoader.cs MutedNotification.load
    pub fn muted(glyphs: &NotificationGlyphs) -> Self {
        let mut spec = Self::simple("Your game volume is too low to hear anything! Click here to restore it.", glyphs.volume_mute.clone());
        spec.icon_colour = Some(col(from_hex("ba0011")));
        spec
    }

    /// `new SimpleNotification { Text, Icon }`: important, closes when clicked, `UI/notification-default`.
    pub fn simple(text: &str, icon: Option<Texture>) -> NotificationSpec {
        NotificationSpec { kind: NotifKind::Simple, text: text.to_string(), icon, icon_colour: None, important: true, close_on_activate: true, sticky: false, state: ProgressState::Queued, progress: 0.0, pop_in_sample: "UI/notification-default" }
    }

    /// `new ProgressNotification { Text }`: not important, a click does not close it. `icon` is a glyph drawn in the icon behind the spinner
    /// (`UpdateDownloadProgressNotification`'s download arrow).
    pub fn progress(text: &str, icon: Option<Texture>) -> NotificationSpec {
        NotificationSpec { kind: NotifKind::Progress, text: text.to_string(), icon, icon_colour: None, important: false, close_on_activate: false, sticky: false, state: ProgressState::Queued, progress: 0.0, pop_in_sample: "UI/notification-default" }
    }

    /// `new ProgressCompletionNotification { Text }`: the check mark in a green gradient, `UI/notification-done`.
    pub fn completion(text: &str, glyphs: &NotificationGlyphs) -> NotificationSpec {
        let mut s = NotificationSpec::simple(text, glyphs.check.clone());
        s.icon_colour = Some(gradient_v(from_hex("668800"), from_hex("b3d944")));
        s.pop_in_sample = "UI/notification-done";
        s
    }
}

struct Progress {
    state: Cell<ProgressState>,
    icon_content: NodeId,
    spinner: NodeId,
    /// the spinner's `MainContents`, which scales with it
    spin: NodeId,
    bar: NodeId,
    bar_fill: NodeId,
    ban: Option<Texture>,
    light: NodeId,
    light_layer: NodeId,
    /// `LoadComplete`: `Scheduler.AddOnce(updateState)` (and the progress): the first `update` after the post applies the state
    pending: Cell<bool>,
    initial_progress: f32,
    /// the spinner icon (`CircleNotch`), whose origin `LoadingSpinner.UpdateAfterChildren` recentres each frame
    spin_icon: NodeId,
    /// `LoadingSpinnerBeatSyncer` (`AllowMistimedEventFiring = false`, added in `LoadComplete`)
    beat: RefCell<BeatSynced>,
    /// `LoadingSpinner.targetRotation`: +90 per beat, reset by `PopIn` when the spinner was invisible
    target_rotation: Cell<f32>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Place {
    Toast,
    /// sliding out of the toast tray (no click or hover applies any more)
    Forwarding,
    Panel,
}

struct Item {
    id: NotificationId,
    root: NodeId,
    drag: NodeId,
    fling_velocity: Cell<Option<Vec2>>,
    main: NodeId,
    background: NodeId,
    close_button: NodeId,
    hovered: Cell<bool>,
    closed: Cell<bool>,
    /// when the root leaves the tree
    remove_at: Cell<Option<f64>>,
    /// when the toast slides away
    deadline: Cell<Option<f64>>,
    /// where the notification is: the toast tray, sliding out of it, or the panel
    place: Cell<Place>,
    /// when a toast that slides away reaches the panel
    arrive_at: Cell<Option<f64>>,
    /// `Notification.Read`
    read: Cell<bool>,
    /// `Notification.Light`, and the layer inside it that pulsates
    light: NodeId,
    /// `SimpleNotification` (its `Read` fades the light) or `ProgressNotification` (displayed below the others)
    kind: NotifKind,
    close_on_activate: bool,
    progress: Option<Progress>,
}

type Events = Rc<RefCell<Vec<NotificationEvent>>>;

/// The toast tray and the notifications in it.
pub struct NotificationOverlay {
    /// The tray: anchored top right in its parent, 320 wide.
    pub root: NodeId,
    flow: NodeId,
    /// `toastContentBackground`: the blurred dark gradient under the toasts (`BlurEffect`, `Sigma` 20)
    shadow: NodeId,
    shadow_height: f32,
    shadow_alpha: f32,
    last_update: Option<f64>,
    items: Vec<Rc<Item>>,
    events: Events,
    glyphs: NotificationGlyphs,
    next_id: NotificationId,
    running_depth: i32,
    samples: Vec<&'static str>,
    last_sample: Option<f64>,
    /// the side panel, once the host attached it (`attach_panel`)
    panel: Option<panel::Panel>,
}

fn rel(tree: &mut Tree, n: NodeId, axes: Axes) -> NodeId {
    tree.set_relative_size_axes(n, axes);
    if axes.has(Axes::X) {
        tree.set_width(n, 1.0);
    }
    if axes.has(Axes::Y) {
        tree.set_height(n, 1.0);
    }
    n
}

fn gray(v: f32) -> Color4 {
    Color4::new(v, v, v, 1.0)
}

/// lazer: Notification.cs Notification.Close. Only a manual dismissal in the tray flings.
fn close_item(tree: &mut Tree, events: &Events, item: &Item, time: f64) {
    if item.closed.replace(true) {
        return;
    }
    events.borrow_mut().push(NotificationEvent::Closed(item.id));
    let (duration, easing) = if item.fling_velocity.get().is_some() { (600.0, Easing::In) } else { (100.0, Easing::None) };
    tree.apply_op(item.root, Op::FadeOut { duration, easing });
    item.remove_at.set(Some(time + duration));
}

// lazer: Notification.cs DragContainer.UpdateAfterChildren and DragContainer.BoundingBox
fn update_fling(tree: &mut Tree, item: &Item, mut velocity: Vec2, elapsed: f32) {
    let mut position = tree.node(item.drag).position;
    tree.set_rotation(item.drag, (position.x * 0.1).min(0.0));
    velocity.y += elapsed * 0.005;
    position = position + velocity * elapsed;
    item.fling_velocity.set(Some(velocity));
    tree.set_position(item.drag, position);

    // Keep the tray's shrinking slot independent of the rotating box. The first child's
    // bounds include the top padding, and each scale acts on both Y and height.
    let mut bounds = tree.bounding_box(item.main);
    for scale in [(1.0 + position.x / 300.0).clamp(0.0, 1.0), (1.0 - position.y / 200.0).clamp(0.0, 1.0)] {
        bounds.y *= scale;
        bounds.h *= scale;
    }
    tree.set_height(item.root, bounds.y + bounds.h);
}

/// `ProgressNotification.updateState`
fn apply_state(tree: &mut Tree, p: &Progress, state: ProgressState) {
    let (yellow_dark, blue) = (from_hex("eeaa00"), from_hex("66ccff"));
    let fade = |c: Color4| Op::FadeColour { colour: gradient_v(c, multiply(c, 1.5)), duration: 200.0, easing: Easing::None };
    match state {
        ProgressState::Queued => {
            set_light(tree, p, yellow_dark, false);
            tree.apply_op(p.icon_content, fade(yellow_dark));
            tree.apply_op(p.bar, Op::FadeColour { colour: col(gray(0.5)), duration: 100.0, easing: Easing::None });
            show_spinner(tree, p, true);
        }
        ProgressState::Active => {
            set_light(tree, p, blue, true);
            tree.apply_op(p.icon_content, fade(blue));
            tree.apply_op(p.bar, Op::FadeColour { colour: col(blue), duration: 100.0, easing: Easing::None });
            show_spinner(tree, p, true);
        }
        ProgressState::Cancelled => {
            set_light(tree, p, from_hex("ed1121"), false);
            tree.apply_op(p.icon_content, fade(Color4::new(0.5, 0.5, 0.5, 1.0)));
            tree.apply_op(p.bar, Op::FadeColour { colour: col(gray(0.5)), duration: 100.0, easing: Easing::None });
            show_spinner(tree, p, false);
            // the `Ban` icon fades in over the icon
            let icon = add_sprite_icon(tree, p.icon_content, p.ban.clone());
            tree.set_anchor(icon, Anchor::CENTRE);
            tree.set_origin(icon, Anchor::CENTRE);
            tree.set_size(icon, v2(LOADING_SPINNER_SIZE, LOADING_SPINNER_SIZE));
            tree.apply_op(icon, Op::FadeInFromZero { duration: 200.0, easing: Easing::OutQuint });
        }
        ProgressState::Completed => show_spinner(tree, p, false),
    }
}

/// `NotificationLight.Colour` and `NotificationLight.Pulsate`
fn set_light(tree: &mut Tree, p: &Progress, colour: Color4, pulsate: bool) {
    set_light_colour(tree, p.light, p.light_layer, colour);
    set_pulsate(tree, p.light_layer, pulsate);
}

fn set_light_colour(tree: &mut Tree, light: NodeId, layer: NodeId, colour: Color4) {
    tree.set_colour(light, col(colour));
    tree.set_edge_effect(layer, EdgeEffect { kind: EdgeEffectType::Glow, radius: 14.0, roundness: 0.0, offset: v2(0.0, 0.0), colour: opacity(colour, 0.18), hollow: false });
}

/// `NotificationLight.Pulsate`: `pulsateLayer.ClearTransforms(); Alpha = 1;` and while on a loop of fading to 0.4 and back every 2 s, 0.5 s apart.
fn set_pulsate(tree: &mut Tree, layer: NodeId, on: bool) {
    tree.clear_transforms(layer, None);
    tree.set_alpha(layer, 1.0);
    if on {
        let s = tree.apply_op(layer, Op::FadeTo { alpha: 0.4, duration: 1000.0, easing: Easing::In });
        let s = tree.seq_then(s, 0.0);
        let s = tree.seq_append_op(s, Op::FadeTo { alpha: 1.0, duration: 1000.0, easing: Easing::Out });
        tree.seq_loop(s, 500.0);
    }
}

/// `LoadingSpinner.PopIn` / `PopOut`
fn show_spinner(tree: &mut Tree, p: &Progress, visible: bool) {
    if visible {
        // `PopIn`: an invisible spinner restarts its beat rotation from zero
        if tree.node(p.spinner).alpha < 0.5 {
            p.target_rotation.set(0.0);
            tree.apply_op(p.spin, Op::RotateTo { rotation: 0.0, duration: 0.0, easing: Easing::None });
        }
        tree.apply_op(p.spin, Op::ScaleTo { scale: v2(1.0, 1.0), duration: 500.0, easing: Easing::OutQuint });
        // a very slight delay to avoid flicker: `FadeTo(0.01f, 50).Then().FadeIn(500, OutQuint)`
        let s = tree.apply_op(p.spinner, Op::FadeTo { alpha: 0.01, duration: 50.0, easing: Easing::None });
        let s = tree.seq_then(s, 0.0);
        tree.seq_append_op(s, Op::FadeIn { duration: 500.0, easing: Easing::OutQuint });
    } else {
        tree.apply_op(p.spin, Op::ScaleTo { scale: v2(0.6, 0.6), duration: 500.0, easing: Easing::OutQuint });
        tree.apply_op(p.spinner, Op::FadeOut { duration: 250.0, easing: Easing::OutQuint });
    }
}

impl NotificationOverlay {
    /// The tray in `parent` (a scaling content): top right, `WIDTH` wide with a padding of 20. `y` is set by the host (below the toolbar).
    pub fn new(tree: &mut Tree, parent: NodeId, glyphs: NotificationGlyphs) -> NotificationOverlay {
        let root = named(tree, parent, "NotificationOverlayToastTray");
        tree.set_anchor(root, Anchor::TOP_RIGHT);
        tree.set_origin(root, Anchor::TOP_RIGHT);
        tree.set_width(root, WIDTH);
        tree.set_auto_size_axes(root, Axes::Y);
        tree.set_padding(root, MarginPadding::all(TRAY_PADDING));
        // lazer: NotificationOverlayToastTray.load: `toastContentBackground`, a Box with `WithEffect(new BlurEffect { PadExtent = true, Sigma = 20 })`
        // whose effect drawable is scaled (1.5, 1), moved (70, -50) and as high as the toasts plus 120
        let shadow = named(tree, root, "BufferedContainer");
        tree.set_anchor(shadow, Anchor::TOP_RIGHT);
        tree.set_origin(shadow, Anchor::TOP_RIGHT);
        tree.set_relative_size_axes(shadow, Axes::X);
        tree.set_width(shadow, 1.0);
        tree.set_height(shadow, 0.0);
        tree.set_scale(shadow, v2(1.5, 1.0));
        tree.set_position(shadow, v2(70.0, -50.0));
        tree.set_padding(shadow, MarginPadding::all(blur_kernel_size(SHADOW_SIGMA) as f32));
        tree.set_buffered(shadow, Some(Buffered { blur_sigma: v2(SHADOW_SIGMA, SHADOW_SIGMA), ..Buffered::default() }));
        let shadow_box = fill_box(tree, shadow);
        let bg6 = PURPLE.background6();
        tree.set_colour(shadow_box, gradient_v(opacity(bg6, 0.7), opacity(bg6, 0.5)));
        let flow = tree.add(root, Kind::FillFlow);
        tree.set_relative_size_axes(flow, Axes::X);
        tree.set_width(flow, 1.0);
        tree.set_auto_size_axes(flow, Axes::Y);
        tree.set_direction(flow, FillDirection::Vertical);
        tree.set_layout_duration(flow, 150.0);
        tree.set_layout_easing(flow, Easing::OutQuart);
        NotificationOverlay { root, flow, shadow, shadow_height: 0.0, shadow_alpha: 1.0, last_update: None, items: Vec::new(), events: Rc::default(), glyphs, next_id: 1, running_depth: 0, samples: Vec::new(), last_sample: None, panel: None }
    }

    pub fn glyphs(&self) -> &NotificationGlyphs {
        &self.glyphs
    }

    /// `NotificationOverlay.Post`: the notification slides in. Returns its id.
    pub fn post(&mut self, tree: &mut Tree, input: &mut InputManager, spec: NotificationSpec, time: f64) -> NotificationId {
        let id = self.next_id;
        self.next_id += 1;
        self.running_depth += 1;
        // `DisplayOnTop`: a progress notification goes below the others, everything else on top
        let depth = if spec.kind == NotifKind::Progress { self.running_depth } else { -self.running_depth };
        // `Post`: with the panel shown the notification goes into it (`addPermanently`), else into the toast tray
        let target = if self.is_visible() { self.section_flow(spec.kind) } else { None };
        let item = match target {
            Some(flow) => self.build(tree, input, id, &spec, depth as f32, flow, false),
            None => self.build(tree, input, id, &spec, depth as f32, self.flow, true),
        };
        if !spec.sticky && target.is_none() {
            let ms = if spec.important { IMPORTANT_MS } else { UNIMPORTANT_MS };
            item.deadline.set(Some(time + ms));
        }
        // `playDebouncedSample`
        if self.last_sample.is_none_or(|l| time - l > SAMPLE_DEBOUNCE_MS) {
            self.samples.push(spec.pop_in_sample);
            self.last_sample = Some(time);
        }
        self.items.push(item);
        id
    }

    #[allow(clippy::too_many_arguments)]
    fn build(&self, tree: &mut Tree, input: &mut InputManager, id: NotificationId, spec: &NotificationSpec, depth: f32, dest: NodeId, in_toast: bool) -> Rc<Item> {
        let p = PURPLE;
        let root = tree.add(dest, Kind::Container);
        // `FlowingChildren` orders by layout position (`FlowContainer.Insert`): the newest simple notification first
        tree.set_layout_position(root, depth);
        tree.set_type_name(root, if spec.kind == NotifKind::Progress { "ProgressNotification" } else { "SimpleNotification" });
        tree.set_relative_size_axes(root, Axes::X);
        tree.set_width(root, 1.0);
        tree.set_auto_size_axes(root, Axes::Y);
        // `LoadComplete`: `FadeInFromZero(200)`
        tree.apply_op(root, Op::FadeInFromZero { duration: 200.0, easing: Easing::None });
        // `Light`: hidden in a toast (it shows only in the panel); it keeps the child index of the drag container
        let light = named(tree, root, "NotificationLight");
        tree.set_alpha(light, 0.0);
        tree.set_anchor(light, Anchor::CENTRE_LEFT);
        tree.set_origin(light, Anchor::CENTRE_RIGHT);
        tree.set_margin(light, MarginPadding { right: 5.0, ..MarginPadding::default() });
        tree.set_size(light, v2(6.0, 15.0));
        let light_layer = named(tree, light, "CircularContainer");
        tree.set_anchor(light_layer, Anchor::CENTRE_LEFT);
        tree.set_origin(light_layer, Anchor::CENTRE_LEFT);
        tree.set_masking(light_layer, true);
        tree.set_relative_size_axes(light_layer, Axes::BOTH);
        tree.set_width(light_layer, 1.0);
        tree.set_height(light_layer, 1.0);
        tree.set_corner_radius(light_layer, 3.0);
        tree.set_corner_exponent(light_layer, 2.0);
        let _ = fill_box(tree, light_layer);
        if spec.kind == NotifKind::Simple {
            // `SimpleNotification.load`: `Light.Colour = colours.Green`
            set_light_colour(tree, light, light_layer, from_hex("88b300"));
        }
        // `IsInToastTray = false`: `if (!Read) Light.FadeIn(100)`
        // (lazer's transform on a drawable that is not loaded yet has run its course by the first frame: the light is on)
        if !in_toast {
            tree.set_alpha(light, 1.0);
        }
        // DragContainer: `Padding = Vertical 3`; its `BoundingBox` is its first child's, so the 3 below the box is no part of the notification's height
        let drag = tree.add(root, Kind::Container);
        tree.set_type_name(drag, "DragContainer");
        tree.set_bounds_of_first_child(drag, true);
        tree.set_relative_size_axes(drag, Axes::X);
        tree.set_width(drag, 1.0);
        tree.set_auto_size_axes(drag, Axes::Y);
        tree.set_padding(drag, MarginPadding { top: 3.0, bottom: 3.0, left: 0.0, right: 0.0 });
        let main = tree.add(drag, Kind::Container);
        tree.set_type_name(main, "Container");
        tree.set_relative_size_axes(main, Axes::X);
        tree.set_width(main, 1.0);
        tree.set_auto_size_axes(main, Axes::Y);
        // `AutoSizeDuration = 400, AutoSizeEasing = OutQuint`: the box grows to its height when posted
        tree.set_auto_size_duration(main, 400.0);
        tree.set_auto_size_easing(main, Easing::OutQuint);
        tree.set_corner_radius(main, CORNER_RADIUS);
        tree.set_masking(main, true);
        // `Notification.load`: the background, behind everything (`Depth = float.MaxValue`)
        let background = tree.add_with_depth(main, Kind::Box, f32::MAX);
        rel(tree, background, Axes::BOTH);
        tree.set_colour(background, col(p.background3()));
        // the grid: [icon (40) | content | close (28)], one row at least 60 high
        let grid = tree.add(main, Kind::Grid);
        tree.set_relative_size_axes(grid, Axes::X);
        tree.set_width(grid, 1.0);
        tree.set_auto_size_axes(grid, Axes::Y);
        tree.set_grid_dimensions(grid, &[Dimension::new(GridSizeMode::AutoSize, 0.0, 60.0, f32::MAX)], &[Dimension::AUTO_SIZE, Dimension::DISTRIBUTED, Dimension::AUTO_SIZE]);
        let icon_content = tree.add_grid_cell(grid, 0, 0, Kind::Container);
        tree.set_width(icon_content, 40.0);
        tree.set_relative_size_axes(icon_content, Axes::Y);
        tree.set_height(icon_content, 1.0);
        if let Some(c) = &spec.icon_colour {
            tree.set_colour(icon_content, *c);
        }
        let content = tree.add_grid_cell(grid, 0, 1, Kind::Container);
        tree.set_relative_size_axes(content, Axes::X);
        tree.set_width(content, 1.0);
        tree.set_auto_size_axes(content, Axes::Y);
        tree.set_padding(content, MarginPadding::all(10.0));
        let close_button = tree.add_grid_cell(grid, 0, 2, Kind::Container);
        tree.set_type_name(close_button, "CloseButton");
        tree.set_relative_size_axes(close_button, Axes::Y);
        tree.set_height(close_button, 1.0);
        tree.set_width(close_button, 28.0);
        tree.set_anchor(close_button, Anchor::TOP_RIGHT);
        tree.set_origin(close_button, Anchor::TOP_RIGHT);

        // the text: `OsuTextFlowContainer` with `Font.With(size: 14, weight: Medium)` in a vertical flow with a spacing of 15
        let cflow = tree.add(content, Kind::FillFlow);
        tree.set_masking(cflow, true);
        tree.set_relative_size_axes(cflow, Axes::X);
        tree.set_width(cflow, 1.0);
        tree.set_auto_size_axes(cflow, Axes::Y);
        tree.set_direction(cflow, FillDirection::Vertical);
        tree.set_spacing(cflow, v2(15.0, 15.0));
        let tf = add_osu_text_flow(tree, cflow);
        tree.set_relative_size_axes(tf.outer, Axes::X);
        tree.set_width(tf.outer, 1.0);
        tree.set_text_flow_auto_size_axes(tf, Axes::Y);
        // `TextFlow.Text = text`: `AddText`, where each newline starts a new paragraph (half a line of space)
        let text_font = font(Typeface::Torus, 14.0, FontWeight::Medium);
        for (i, line) in spec.text.split('\n').enumerate() {
            if i > 0 {
                tree.text_flow_new_line(tf, true);
            }
            osu_text_flow_add_text(tree, tf, line, &text_font, Some(FontWeight::Medium));
        }

        // `initialFlash`, before what the subclasses add to `MainContent`
        let flash = fill_box(tree, main);
        tree.set_colour(flash, col(Color4::new(1.0, 1.0, 1.0, 0.8)));
        tree.set_blending(flash, BlendingParameters::ADDITIVE);
        tree.apply_op(flash, Op::FadeOutFromOne { duration: 2000.0, easing: Easing::OutQuart });
        // the icon
        let mut progress = None;
        match spec.kind {
            NotifKind::Simple => {
                // `SimpleNotification`: a Background5 box, the icon (16) in the centre
                let b = fill_box(tree, icon_content);
                tree.set_colour(b, col(p.background5()));
                let icon = add_sprite_icon(tree, icon_content, spec.icon.clone());
                tree.set_anchor(icon, Anchor::CENTRE);
                tree.set_origin(icon, Anchor::CENTRE);
                tree.set_size(icon, v2(16.0, 16.0));
            }
            NotifKind::Progress => {
                // `IconContent.Margin = Bottom 5`, the Background5 box and the spinner; the update's download arrow (34, Gray 0.2) between
                tree.set_margin(icon_content, MarginPadding { bottom: 5.0, ..MarginPadding::all(0.0) });
                let b = tree.add_with_depth(icon_content, Kind::Box, f32::MAX);
                rel(tree, b, Axes::BOTH);
                tree.set_colour(b, col(p.background5()));
                if let Some(g) = &spec.icon {
                    let icon = add_sprite_icon(tree, icon_content, Some(g.clone()));
                    tree.set_anchor(icon, Anchor::CENTRE);
                    tree.set_origin(icon, Anchor::CENTRE);
                    tree.set_size(icon, v2(34.0, 34.0));
                    tree.set_colour(icon, col(gray(0.2)));
                }
                // `LoadingSpinner` (22, `StartHidden`): the spinning `CircleNotch`, the masked triangles and the beat syncer
                let spinner = named(tree, icon_content, "LoadingSpinner");
                tree.set_anchor(spinner, Anchor::CENTRE);
                tree.set_origin(spinner, Anchor::CENTRE);
                tree.set_size(spinner, v2(LOADING_SPINNER_SIZE, LOADING_SPINNER_SIZE));
                tree.set_alpha(spinner, 0.0);
                crate::results::buttons::spinner_parts(tree, spinner, true);
                let spin = tree.node(spinner).children[0];
                // `trianglesMasking.CornerRadius = MainContents.DrawWidth / 2`
                let masking = tree.node(spinner).children[1];
                tree.set_corner_radius(masking, LOADING_SPINNER_SIZE / 2.0);
                let stub = tree.node(spin).children[0];
                tree.remove(stub);
                let icon = add_sprite_icon(tree, spin, self.glyphs.circle_notch.clone());
                tree.set_relative_size_axes(icon, Axes::BOTH);
                tree.set_size(icon, v2(1.0, 1.0));
                tree.set_anchor(icon, Anchor::CENTRE);
                // `Origin = Anchor.Custom` (the origin position is set every frame in `update`, as `UpdateAfterChildren` does);
                // the constant spin starts in `LoadComplete`, the first `update` after the post (the pending branch below)
                tree.set_origin(icon, Anchor::CUSTOM);
                // the bar along the bottom: `Height = 5`, gray until active; its fill is a box of relative width = progress
                let bar = named(tree, main, "ProgressBar");
                tree.set_anchor(bar, Anchor::BOTTOM_LEFT);
                tree.set_origin(bar, Anchor::BOTTOM_LEFT);
                tree.set_relative_size_axes(bar, Axes::X);
                tree.set_width(bar, 1.0);
                tree.set_height(bar, 5.0);
                tree.set_colour(bar, col(gray(0.5)));
                let bar_fill = fill_box(tree, bar);
                tree.set_size(bar_fill, v2(0.0, 1.0));
                let mut beat = BeatSynced::new(0.0);
                beat.allow_mistimed_event_firing = false;
                let pr = Progress { state: Cell::new(ProgressState::Queued), icon_content, spinner, spin, bar, bar_fill, ban: self.glyphs.ban.clone(), light, light_layer, pending: Cell::new(true), initial_progress: spec.progress, spin_icon: icon, beat: RefCell::new(beat), target_rotation: Cell::new(0.0) };
                pr.state.set(spec.state);
                progress = Some(pr);
            }
        }

        // the close button: a black box that shows on hover and the icon (12)
        // `OsuClickableContainer`: `[HoverClickSounds, content]`; the sounds are not played (see the module's shortcut), the node keeps the tree's shape
        let sounds = named(tree, close_button, "HoverClickSounds");
        rel(tree, sounds, Axes::BOTH);
        let cb_content = named(tree, close_button, "Container");
        rel(tree, cb_content, Axes::BOTH);
        let cb_box = fill_box(tree, cb_content);
        tree.set_colour(cb_box, col(Color4::new(0.0, 0.0, 0.0, 0.15)));
        tree.set_alpha(cb_box, 0.0);
        // `CloseButtonIcon`: a check mark, a cross for a `ProgressNotification`
        let cb_glyph = if spec.kind == NotifKind::Progress { self.glyphs.times.clone() } else { self.glyphs.check.clone() };
        let cb_icon = add_sprite_icon(tree, cb_content, cb_glyph);
        tree.set_anchor(cb_icon, Anchor::CENTRE);
        tree.set_origin(cb_icon, Anchor::CENTRE);
        tree.set_size(cb_icon, v2(12.0, 12.0));
        tree.set_colour(cb_icon, col(p.foreground1()));

        // `Notification.LoadComplete`: MainContent slides in from the right, a white additive flash fades out
        tree.apply_op(main, Op::MoveToX { x: WIDTH - 2.0 * TRAY_PADDING, duration: 0.0, easing: Easing::None });
        tree.apply_op(main, Op::MoveToX { x: 0.0, duration: 500.0, easing: Easing::OutQuint });
        let item = Item {
            id,
            root,
            drag,
            fling_velocity: Cell::new(None),
            main,
            background,
            close_button,
            hovered: Cell::new(false),
            closed: Cell::new(false),
            remove_at: Cell::new(None),
            deadline: Cell::new(None),
            place: Cell::new(if in_toast { Place::Toast } else { Place::Panel }),
            arrive_at: Cell::new(None),
            read: Cell::new(false),
            light,
            kind: spec.kind,
            close_on_activate: spec.close_on_activate,
            progress,
        };
        let item = Rc::new(item);
        // the root's handlers: hover, the click and the press of another button
        tree.set_input(root, InputProps { handle_positional_input: true, ..InputProps::DEFAULT });
        let (it, events) = (item.clone(), self.events.clone());
        input.set_handler(
            root,
            Box::new(move |tree, _ctx, ev| {
                if it.closed.get() || it.place.get() == Place::Forwarding {
                    return false;
                }
                match &ev.kind {
                    // `OnHover`: the background goes to Background2
                    EventKind::Hover => {
                        it.hovered.set(true);
                        tree.apply_op(it.background, Op::FadeColour { colour: col(PURPLE.background2()), duration: 200.0, easing: Easing::OutQuint });
                        true
                    }
                    EventKind::HoverLost => {
                        it.hovered.set(false);
                        tree.apply_op(it.background, Op::FadeColour { colour: col(PURPLE.background3()), duration: 200.0, easing: Easing::OutQuint });
                        false
                    }
                    // `OnMouseDown`: a press of any button but the left closes it
                    EventKind::MouseDown { button, .. } if *button != MouseButton::Left => {
                        close_or_cancel(tree, &events, &it, ev.time);
                        true
                    }
                    EventKind::MouseDown { .. } => true,
                    // `OnClick`
                    EventKind::Click { button: MouseButton::Left, .. } => {
                        events.borrow_mut().push(NotificationEvent::Activated(it.id));
                        if it.close_on_activate {
                            close_item(tree, &events, &it, ev.time);
                        }
                        true
                    }
                    _ => false,
                }
            }),
        );
        // the close button: hover, and a click closes (`Close(true)`)
        tree.set_input(close_button, InputProps { handle_positional_input: true, ..InputProps::DEFAULT });
        let (it, events) = (item.clone(), self.events.clone());
        let foreground = col(p.foreground1());
        input.set_handler(
            close_button,
            Box::new(move |tree, _ctx, ev| match &ev.kind {
                EventKind::Hover => {
                    tree.apply_op(cb_box, Op::FadeIn { duration: 200.0, easing: Easing::OutQuint });
                    tree.apply_op(cb_icon, Op::FadeColour { colour: col(PURPLE.content1()), duration: 200.0, easing: Easing::OutQuint });
                    true
                }
                EventKind::HoverLost => {
                    tree.apply_op(cb_box, Op::FadeOut { duration: 200.0, easing: Easing::OutQuint });
                    tree.apply_op(cb_icon, Op::FadeColour { colour: foreground, duration: 200.0, easing: Easing::OutQuint });
                    false
                }
                EventKind::MouseDown { .. } => true,
                EventKind::Click { .. } => {
                    if !it.closed.get() && it.place.get() != Place::Forwarding {
                        close_or_cancel(tree, &events, &it, ev.time);
                    }
                    true
                }
                _ => false,
            }),
        );
        item
    }

    /// `ProgressNotification.Progress`: the bar's fill resizes to `p` (0 to 1) over 100 ms, OutQuad.
    pub fn set_progress(&mut self, tree: &mut Tree, id: NotificationId, p: f32) {
        if let Some(pr) = self.item(id).and_then(|i| i.progress.as_ref()) {
            tree.apply_op(pr.bar_fill, Op::ResizeTo { size: v2(p.clamp(0.0, 1.0), 1.0), duration: 100.0, easing: Easing::OutQuad });
        }
    }

    /// `ProgressNotification.State`
    pub fn set_state(&mut self, tree: &mut Tree, id: NotificationId, state: ProgressState) {
        if let Some(pr) = self.item(id).and_then(|i| i.progress.as_ref())
            && pr.state.replace(state) != state
            && !pr.pending.get()
        {
            apply_state(tree, pr, state);
        }
    }

    /// `ProgressNotification.State`
    pub fn state(&self, id: NotificationId) -> Option<ProgressState> {
        self.item(id).and_then(|i| i.progress.as_ref()).map(|p| p.state.get())
    }

    /// `Notification.Close(false)` from the host (`FailDownload`, the completion's own close, a stale notification).
    pub fn close(&mut self, tree: &mut Tree, id: NotificationId, time: f64) {
        if let Some(i) = self.item(id) {
            close_item(tree, &self.events, i, time);
        }
    }

    fn item(&self, id: NotificationId) -> Option<&Rc<Item>> {
        self.items.iter().find(|i| i.id == id)
    }

    /// Whether the notification is still showing (posted, not closed).
    pub fn is_open(&self, id: NotificationId) -> bool {
        self.item(id).is_some_and(|i| !i.closed.get())
    }

    /// The toasts that slide away on their own, and the closed ones leaving the tree. Call once a frame after setting the clock to `time`.
    pub fn update(&mut self, tree: &mut Tree, input: &mut InputManager, time: f64) {
        for i in &self.items {
            if let Some(velocity) = i.fling_velocity.get() {
                let elapsed = self.last_update.map_or(0.0, |last| (time - last).max(0.0)) as f32;
                update_fling(tree, i, velocity, elapsed);
            }
            // `scheduleDismissal`: a hovered toast waits another round
            if let Some(d) = i.deadline.get()
                && time >= d
                && !i.closed.get()
                && i.place.get() == Place::Toast
            {
                if i.hovered.get() {
                    i.deadline.set(Some(time + 500.0));
                } else {
                    // `forwardNotification`: out of the flow into the tray, 400 to the right and out over `TRANSITION_LENGTH`
                    self.forward(tree, i, time);
                }
            }
        }
        self.arrive_in_panel(tree, time);
        for i in &self.items {
            if let Some(p) = &i.progress {
                // the pending (load) frame: `LoadComplete` starts the icon's constant spin and adds the beat syncer, which only
                // updates from the next frame (`LoadingSpinner.LoadComplete`: `spinner.Spin(3150, Clockwise)`, `AddInternal(beatSyncer)`)
                let just_loaded = p.pending.replace(false);
                if just_loaded {
                    apply_state(tree, p, p.state.get());
                    if p.initial_progress > 0.0 {
                        tree.apply_op(p.bar_fill, Op::ResizeTo { size: v2(p.initial_progress.clamp(0.0, 1.0), 1.0), duration: 100.0, easing: Easing::OutQuad });
                    }
                    let s = tree.apply_op(p.spin_icon, Op::RotateTo { rotation: 0.0, duration: 0.0, easing: Easing::None });
                    tree.seq_loop_ops(s, 0.0, None, &[Op::RotateTo { rotation: 360.0, duration: SPIN_DURATION, easing: Easing::None }]);
                }
                // `LoadingSpinner.UpdateAfterChildren`: the icon's custom origin (the font-awesome glyph is not centred)
                let ds = tree.draw_size(p.spin_icon);
                tree.set_origin_position(p.spin_icon, ds * 0.496_333_33_f32);
                // `LoadingSpinnerBeatSyncer.Update` -> `onBeat`: with no beat sync source above the overlay the beats come off the
                // overlay's own clock at the default 1000 ms point, as `BeatSyncedContainer` finds them
                let fired = if just_loaded {
                    None
                } else {
                    let mut beat = p.beat.borrow_mut();
                    let fired = beat.update(&BeatSource::default(), time, 1.0);
                    if let Some(nb) = &fired {
                        // the beat length doubles until the rotation is smooth, and the next beat fires a third of it early
                        let mut beat_length = nb.timing.beat_length;
                        while beat_length < 600.0 {
                            beat_length *= 2.0;
                        }
                        beat.early_activation = beat_length / 3.0;
                    }
                    fired
                };
                if let Some(nb) = fired {
                    let mut beat_length = nb.timing.beat_length;
                    let mut per_step = 1;
                    while beat_length < 600.0 {
                        beat_length *= 2.0;
                        per_step *= 2;
                    }
                    if nb.beat_index % per_step == 0 {
                        p.target_rotation.set(p.target_rotation.get() + 90.0);
                        tree.apply_op(p.spin, Op::RotateTo { rotation: p.target_rotation.get(), duration: beat_length, easing: Easing::InOutQuart });
                    }
                }
            }
        }
        self.update_shadow(tree, time);
        self.update_panel(tree, time);
        let gone: Vec<Rc<Item>> = self.items.iter().filter(|i| i.remove_at.get().is_some_and(|t| time >= t)).cloned().collect();
        for i in gone {
            input.clear_handler(i.root);
            input.clear_handler(i.close_button);
            tree.remove(i.root);
            self.items.retain(|x| x.id != i.id);
        }
    }

    /// `NotificationOverlayToastTray.Update`: the shadow follows the toasts in the flow, damped with a half time of 10 ms.
    fn update_shadow(&mut self, tree: &mut Tree, time: f64) {
        let elapsed = self.last_update.map_or(0.0, |l| (time - l).max(0.0));
        self.last_update = Some(time);
        let mut count = 0;
        let mut max_alpha = 0.0f32;
        for i in self.items.iter().filter(|i| i.place.get() == Place::Toast) {
            count += 1;
            max_alpha = max_alpha.max(tree.node(i.root).alpha);
        }
        let (height, alpha) = if count > 0 {
            let h = tree.draw_rectangle(self.flow).h;
            (h + 120.0, (h / 41.0).clamp(0.0, 1.0) * max_alpha)
        } else {
            (0.0, 0.0)
        };
        // lazer: Interpolation.DampContinuously on the float properties
        self.shadow_height = damp_continuously(f64::from(self.shadow_height), f64::from(height), 10.0, elapsed) as f32;
        self.shadow_alpha = damp_continuously(f64::from(self.shadow_alpha), f64::from(alpha), 10.0, elapsed) as f32;
        tree.set_height(self.shadow, self.shadow_height);
        tree.set_alpha(self.shadow, self.shadow_alpha);
    }

    pub fn take_events(&mut self) -> Vec<NotificationEvent> {
        std::mem::take(&mut *self.events.borrow_mut())
    }

    /// The sample names to play (`UI/notification-default` and the like), once each.
    pub fn take_samples(&mut self) -> Vec<&'static str> {
        std::mem::take(&mut self.samples)
    }

    /// Whether anything is on show (the host skips the tray when not): a toast, or the shadow that is still fading (`IsPresent`: its height is above zero).
    pub fn is_empty(&self) -> bool {
        self.items.iter().all(|i| i.place.get() == Place::Panel) && self.shadow_height < 0.05
    }

    // lazer: NotificationOverlayToastTray.cs NotificationOverlayToastTray.ReceivePositionalInputAt
    /// The flow intercepts hover until its slot shrinks past the pointer, even during a fling.
    pub fn tray_contains(&self, tree: &Tree, screen: Vec2) -> bool {
        self.items.iter().any(|i| i.place.get() == Place::Toast) && tree.contains(self.flow, screen)
    }

    /// Whether `screen` is over a notification that takes the press (`ReceivePositionalInputAt` of the tray: its toasts only).
    pub fn contains(&self, tree: &Tree, screen: Vec2) -> bool {
        self.items.iter().any(|i| !i.closed.get() && i.place.get() == Place::Toast && tree.contains(i.main, screen))
    }

    /// The notification's box (`MainContent`) and its close button, for hit tests.
    pub fn nodes(&self, id: NotificationId) -> Option<(NodeId, NodeId)> {
        self.item(id).map(|i| (i.main, i.close_button))
    }

    /// The progress bar's fill node (a box whose relative width is the progress).
    pub fn bar_fill(&self, id: NotificationId) -> Option<NodeId> {
        self.item(id).and_then(|i| i.progress.as_ref()).map(|p| p.bar_fill)
    }

    /// The text of the open notifications, top to bottom (for the tests).
    pub fn texts(&self, tree: &Tree) -> Vec<String> {
        let mut out = Vec::new();
        let mut kids = tree.node(self.flow).children.clone();
        kids.sort_by(|a, b| tree.node(*a).layout_position.total_cmp(&tree.node(*b).layout_position));
        for c in kids {
            if let Some(i) = self.items.iter().find(|i| i.root == c)
                && !i.closed.get()
            {
                let mut stack = vec![c];
                let mut words = Vec::new();
                while let Some(n) = stack.pop() {
                    let nd = tree.node(n);
                    if let Some(t) = &nd.text {
                        words.push(t.text.clone());
                    }
                    stack.extend(nd.children.iter().rev().copied());
                }
                out.push(words.join(" "));
            }
        }
        out
    }
}

/// The close button and a right click: a progress notification that is still going asks to be cancelled and shows its cancelled
/// state; anything else closes (`ProgressNotification.Close`, `Notification.Close`).
fn close_or_cancel(tree: &mut Tree, events: &Events, item: &Item, time: f64) {
    if let Some(p) = &item.progress
        && matches!(p.state.get(), ProgressState::Queued | ProgressState::Active)
    {
        events.borrow_mut().push(NotificationEvent::CancelRequested(item.id));
        p.state.set(ProgressState::Cancelled);
        apply_state(tree, p, ProgressState::Cancelled);
        return;
    }
    // lazer: Notification.cs DragContainer.FlingLeft. A stationary toast starts at a random leftward speed.
    if item.place.get() == Place::Toast && !item.closed.get() {
        item.fling_velocity.set(Some(v2(-0.3 - 0.5 * crate::rng::next_single(), 0.0)));
        tree.clear_transforms(item.drag, None);
        tree.set_auto_size_axes(item.root, Axes::NONE);
    }
    close_item(tree, events, item, time);
}
