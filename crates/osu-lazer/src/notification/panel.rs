//! The notification panel: the side panel `NotificationOverlay` slides in from the right (Ctrl+N or the toolbar's button), with a section
//! for the notifications and one for the running tasks, a "clear all" button per section and the light on each unread notification.
//!
//! lazer: osu.Game/Overlays/NotificationOverlay.cs (`load`, `PopIn`, `PopOut`, `addPermanently`, `markAllRead`, `updateCounts`),
//! osu.Game/Overlays/Notifications/NotificationSection.cs, osu.Game/Overlays/NotificationOverlayToastTray.cs (`FlushAllToasts`,
//! `forwardNotification`), osu.Game/Overlays/Notifications/Notification.cs (`IsInToastTray`, `NotificationLight`)
//!
//! shortcut: the panel scrolls by the wheel in steps of `ScrollContainer.ScrollDistance` with no momentum, the scroll bar does not move
//! and cannot be dragged; upgrade to `scroll_drag::DragScroll` when a panel holds more than a screen of notifications in daily use.
//! The delay of 250 ms before posts are processed after the activation mode changes (`updateProcessingMode`), `Window.Flash` for
//! important notifications and the focus handling of `OsuFocusedOverlayContainer` (Escape and a click outside close the panel) belong to
//! the host.

use super::*;
use crate::hud::util::osu_text;
use crate::song_select::menu::osu_scroll_container;

/// lazer: `WaveContainer.SHADOW_OPACITY`, `APPEAR_DURATION`, `DISAPPEAR_DURATION` (the panel's `mainContent` edge effect)
const SHADOW_OPACITY: f32 = 0.2;
const APPEAR_DURATION: f64 = 800.0;
const DISAPPEAR_DURATION: f64 = 500.0;
/// framework: `ScrollContainer.ScrollDistance`
const SCROLL_DISTANCE: f32 = 80.0;

pub(super) struct Section {
    /// its `notifications` flow
    pub flow: NodeId,
    count: NodeId,
    /// accepts `ProgressNotification` (the "Running Tasks" section); the other takes everything
    progress_only: bool,
    last_count: Cell<usize>,
}

pub(super) struct Panel {
    /// the overlay itself: `X = WIDTH` while hidden
    pub root: NodeId,
    main: NodeId,
    scroll_content: NodeId,
    pub sections: Vec<Section>,
    visible: bool,
    scroll: f32,
    /// the sections whose "clear all" was clicked, handled in the next `update`
    clear_requests: Rc<RefCell<Vec<usize>>>,
}

impl NotificationOverlay {
    /// Builds the panel next to the toast tray in `parent` (anchored top right and as high as it, hidden at `x = WIDTH`) and gives the
    /// "clear all" buttons their handlers. A host that never calls this has toasts only.
    pub fn attach_panel(&mut self, tree: &mut Tree, input: &mut InputManager, parent: NodeId) {
        let p = PURPLE;
        // lazer: NotificationOverlay.load: `X = WIDTH; Width = WIDTH; RelativeSizeAxes = Axes.Y`
        let root = named(tree, parent, "NotificationOverlay");
        tree.set_anchor(root, Anchor::TOP_RIGHT);
        tree.set_origin(root, Anchor::TOP_RIGHT);
        tree.set_relative_size_axes(root, Axes::Y);
        tree.set_height(root, 1.0);
        tree.set_width(root, WIDTH);
        tree.set_position(root, v2(WIDTH, 0.0));
        let main = named(tree, root, "Container");
        tree.set_relative_size_axes(main, Axes::BOTH);
        tree.set_width(main, 1.0);
        tree.set_height(main, 1.0);
        tree.set_masking(main, true);
        tree.set_edge_effect(main, EdgeEffect { kind: EdgeEffectType::Shadow, radius: 10.0, roundness: 0.0, offset: v2(0.0, 0.0), colour: Color4::new(0.0, 0.0, 0.0, 0.0), hollow: true });
        // `PopOut` ran at load with no duration
        tree.set_alpha(main, 0.0);
        let bg = fill_box(tree, main);
        tree.set_colour(bg, col(p.background4()));
        let (scroll, scroll_content, bar) = osu_scroll_container(tree, main);
        // the bar is hidden while the content fits
        tree.set_alpha(bar, 0.0);
        tree.set_masking(scroll, true);
        let sections_flow = tree.add(scroll_content, Kind::FillFlow);
        tree.set_relative_size_axes(sections_flow, Axes::X);
        tree.set_width(sections_flow, 1.0);
        tree.set_auto_size_axes(sections_flow, Axes::Y);
        tree.set_direction(sections_flow, FillDirection::Vertical);
        let clear_requests: Rc<RefCell<Vec<usize>>> = Rc::default();
        let sections = vec![
            build_section(tree, input, sections_flow, "NOTIFICATIONS", false, 0, &clear_requests),
            build_section(tree, input, sections_flow, "RUNNING TASKS", true, 1, &clear_requests),
        ];
        self.panel = Some(Panel { root, main, scroll_content, sections, visible: false, scroll: 0.0, clear_requests });
    }

    /// `mainContent`, for the tests that compare its tree.
    pub fn panel_main(&self) -> Option<NodeId> {
        self.panel.as_ref().map(|p| p.main)
    }

    /// The panel's root, for the host to place (the tray's rig puts it where the oracle's overlay is).
    pub fn panel_root(&self) -> Option<NodeId> {
        self.panel.as_ref().map(|p| p.root)
    }

    pub fn is_visible(&self) -> bool {
        self.panel.as_ref().is_some_and(|p| p.visible)
    }

    /// `OverlayContainer.ToggleVisibility` (Ctrl+N, the toolbar's button)
    pub fn toggle(&mut self, tree: &mut Tree, time: f64) {
        if self.is_visible() {
            self.hide(tree, time);
        } else {
            self.show(tree, time);
        }
    }

    /// `NotificationOverlay.PopIn`: the panel slides in, and the toasts go into it at once.
    pub fn show(&mut self, tree: &mut Tree, time: f64) {
        let Some(panel) = self.panel.as_mut() else { return };
        if panel.visible {
            return;
        }
        panel.visible = true;
        tree.apply_op(panel.root, Op::MoveToX { x: 0.0, duration: TRANSITION_LENGTH, easing: Easing::OutQuint });
        tree.apply_op(panel.main, Op::FadeTo { alpha: 1.0, duration: TRANSITION_LENGTH / 2.0, easing: Easing::OutQuint });
        tree.apply_op(panel.main, Op::FadeEdgeEffectTo { alpha: SHADOW_OPACITY, duration: APPEAR_DURATION, easing: Easing::Out });
        // `toastTray.FlushAllToasts(true)`
        let toasts: Vec<Rc<Item>> = self.items.iter().filter(|i| i.place.get() == Place::Toast && !i.closed.get()).cloned().collect();
        for i in toasts {
            self.forward(tree, &i, time);
        }
    }

    /// `NotificationOverlay.PopOut`: everything is read, the panel slides out.
    pub fn hide(&mut self, tree: &mut Tree, _time: f64) {
        let Some(panel) = self.panel.as_mut() else { return };
        if !panel.visible {
            return;
        }
        panel.visible = false;
        tree.apply_op(panel.root, Op::MoveToX { x: WIDTH, duration: TRANSITION_LENGTH, easing: Easing::OutQuint });
        tree.apply_op(panel.main, Op::FadeTo { alpha: 0.0, duration: TRANSITION_LENGTH / 2.0, easing: Easing::OutQuint });
        tree.apply_op(panel.main, Op::FadeEdgeEffectTo { alpha: 0.0, duration: DISAPPEAR_DURATION, easing: Easing::In });
        // `markAllRead`: `Notification.Read = true`; a `SimpleNotification` fades its light out
        for i in &self.items {
            if i.closed.get() || i.read.replace(true) {
                continue;
            }
            if i.kind == NotifKind::Simple {
                tree.apply_op(i.light, Op::FadeTo { alpha: 0.0, duration: 100.0, easing: Easing::None });
            }
        }
    }

    /// `NotificationOverlay.UnreadCount`
    pub fn unread_count(&self) -> usize {
        self.items.iter().filter(|i| !i.closed.get() && !i.read.get()).count()
    }

    /// `NotificationOverlay.ToastCount` (`NotificationOverlayToastTray.UnreadCount`: the unread ones in the tray, also those sliding out)
    pub fn toast_count(&self) -> usize {
        self.items.iter().filter(|i| i.place.get() != Place::Panel && !i.closed.get() && !i.read.get()).count()
    }

    /// The wheel over the panel: `ScrollContainer.OnScroll`, a step of 80 per notch, clamped to the content.
    pub fn scroll(&mut self, tree: &mut Tree, notches: f32) {
        let Some(panel) = self.panel.as_mut() else { return };
        let content_h = tree.draw_rectangle(panel.scroll_content).h;
        let view_h = tree.draw_rectangle(panel.main).h;
        let max = (content_h - view_h).max(0.0);
        panel.scroll = (panel.scroll + SCROLL_DISTANCE * -notches).clamp(0.0, max);
        tree.set_position(panel.scroll_content, v2(0.0, -panel.scroll));
    }

    /// How far the panel's content is scrolled (pixels from the top).
    pub fn scroll_offset(&self) -> f32 {
        self.panel.as_ref().map_or(0.0, |p| p.scroll)
    }

    /// Whether `screen` is over the shown panel.
    pub fn panel_contains(&self, tree: &Tree, screen: Vec2) -> bool {
        self.panel.as_ref().is_some_and(|p| p.visible && tree.contains(p.main, screen))
    }

    /// The flow of the section that takes a notification of this kind (`addPermanently`: the first section that accepts its type, else the first).
    pub(super) fn section_flow(&self, kind: NotifKind) -> Option<NodeId> {
        let p = self.panel.as_ref()?;
        let s = p.sections.iter().find(|s| s.progress_only && kind == NotifKind::Progress).unwrap_or(&p.sections[0]);
        Some(s.flow)
    }

    /// `NotificationOverlayToastTray.forwardNotification`: out of the flow into the tray, 400 to the right and out over `TRANSITION_LENGTH`.
    pub(super) fn forward(&self, tree: &mut Tree, i: &Item, time: f64) {
        i.place.set(Place::Forwarding);
        i.deadline.set(None);
        tree.reparent(i.root, self.root);
        tree.apply_op(i.root, Op::MoveToOffset { offset: v2(400.0, 0.0), duration: TRANSITION_LENGTH, easing: Easing::OutQuint });
        tree.apply_op(i.root, Op::FadeOut { duration: TRANSITION_LENGTH, easing: Easing::OutQuint });
        let at = time + TRANSITION_LENGTH;
        // with no panel there is nowhere to go: the notification is gone
        if self.panel.is_some() {
            i.arrive_at.set(Some(at));
        } else {
            i.remove_at.set(Some(at));
        }
    }

    /// The end of the slide: `ForwardNotificationToPermanentStore` (`addPermanently`) and `FadeIn(300, OutQuint)`.
    pub(super) fn arrive_in_panel(&self, tree: &mut Tree, time: f64) {
        for i in &self.items {
            if i.place.get() != Place::Forwarding || i.closed.get() || !i.arrive_at.get().is_some_and(|t| time >= t) {
                continue;
            }
            let Some(flow) = self.section_flow(i.kind) else { continue };
            i.arrive_at.set(None);
            i.place.set(Place::Panel);
            tree.reparent(i.root, flow);
            // `DisplayOnTop`: a progress notification goes below the others
            let depth = if i.kind == NotifKind::Progress { self.running_depth } else { -self.running_depth };
            tree.set_layout_position(i.root, depth as f32);
            tree.apply_op(i.root, Op::FadeIn { duration: 300.0, easing: Easing::OutQuint });
            // `IsInToastTray = false`: `dragContainer.ResetPosition(); if (!Read) Light.FadeIn(100)`
            if !i.read.get() {
                tree.apply_op(i.light, Op::FadeIn { duration: 100.0, easing: Easing::None });
            }
        }
    }

    /// The clicks of "clear all" and the counts in the headers; called by `update`.
    pub(super) fn update_panel(&mut self, tree: &mut Tree, time: f64) {
        let Some(panel) = self.panel.as_ref() else { return };
        let requests = std::mem::take(&mut *panel.clear_requests.borrow_mut());
        for s in requests {
            // `clearAll`: `c.Close(true)` unless it is a progress notification that is still going
            let flow = panel.sections[s].flow;
            let targets: Vec<Rc<Item>> = self
                .items
                .iter()
                .filter(|i| i.place.get() == Place::Panel && !i.closed.get() && tree.node(i.root).parent == Some(flow))
                .filter(|i| i.progress.as_ref().is_none_or(|p| !matches!(p.state.get(), ProgressState::Queued | ProgressState::Active)))
                .cloned()
                .collect();
            for i in targets {
                close_item(tree, &self.events, &i, time);
            }
        }
        // `Update`: the count is the children that are fully visible (`Alpha > 0.99`)
        for s in &panel.sections {
            let n = tree.node(s.flow).children.iter().filter(|c| tree.node(**c).alpha > 0.99).count();
            if s.last_count.replace(n) != n {
                tree.set_text(s.count, &n.to_string());
            }
        }
    }
}

fn build_section(tree: &mut Tree, input: &mut InputManager, parent: NodeId, title: &str, progress_only: bool, index: usize, requests: &Rc<RefCell<Vec<usize>>>) -> Section {
    let root = tree.add(parent, Kind::FillFlow);
    tree.set_type_name(root, "NotificationSection");
    tree.set_relative_size_axes(root, Axes::X);
    tree.set_width(root, 1.0);
    tree.set_auto_size_axes(root, Axes::Y);
    tree.set_direction(root, FillDirection::Vertical);
    tree.set_padding(root, MarginPadding { top: 10.0, bottom: 5.0, right: 20.0, left: 20.0 });
    let header = tree.add(root, Kind::Container);
    tree.set_relative_size_axes(header, Axes::X);
    tree.set_width(header, 1.0);
    tree.set_auto_size_axes(header, Axes::Y);
    // `ClearAllButton` (an `OsuClickableContainer`): `HoverClickSounds` and the content with the text
    let clear = named(tree, header, "ClearAllButton");
    tree.set_anchor(clear, Anchor::TOP_RIGHT);
    tree.set_origin(clear, Anchor::TOP_RIGHT);
    tree.set_auto_size_axes(clear, Axes::BOTH);
    let sounds = named(tree, clear, "HoverClickSounds");
    tree.set_relative_size_axes(sounds, Axes::BOTH);
    let clear_content = named(tree, clear, "Container");
    tree.set_auto_size_axes(clear_content, Axes::BOTH);
    let _ = osu_text(tree, clear_content, "CLEAR ALL", font(Typeface::Torus, 16.0, FontWeight::Regular));
    tree.set_input(clear, InputProps { handle_positional_input: true, ..InputProps::DEFAULT });
    let requests = requests.clone();
    input.set_handler(
        clear,
        Box::new(move |_tree, _ctx, ev| match &ev.kind {
            EventKind::MouseDown { .. } => true,
            EventKind::Click { button: MouseButton::Left, .. } => {
                requests.borrow_mut().push(index);
                true
            }
            _ => false,
        }),
    );
    let title_flow = tree.add(header, Kind::FillFlow);
    tree.set_margin(title_flow, MarginPadding { bottom: 5.0, ..MarginPadding::default() });
    tree.set_spacing(title_flow, v2(5.0, 0.0));
    tree.set_auto_size_axes(title_flow, Axes::BOTH);
    let bold = font(Typeface::Torus, 16.0, FontWeight::Bold);
    let _ = osu_text(tree, title_flow, title, bold.clone());
    let count = osu_text(tree, title_flow, "3", bold);
    tree.set_colour(count, col(from_hex("ffcc22")));
    let flow = tree.add(root, Kind::FillFlow);
    tree.set_type_name(flow, "AlwaysUpdateFillFlowContainer");
    tree.set_relative_size_axes(flow, Axes::X);
    tree.set_width(flow, 1.0);
    tree.set_auto_size_axes(flow, Axes::Y);
    tree.set_direction(flow, FillDirection::Vertical);
    tree.set_layout_duration(flow, 150.0);
    tree.set_layout_easing(flow, Easing::OutQuart);
    Section { flow, count, progress_only, last_count: Cell::new(usize::MAX) }
}
