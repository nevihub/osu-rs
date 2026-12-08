//! `OsuTooltipContainer`: lazer's tooltips. A drawable with a tooltip (a `TooltipProvider` on its node: `IHasTooltip.TooltipText`,
//! `IHasCustomTooltip.TooltipContent`) shows it once the pointer has stayed inside a small circle for the appear delay; the tooltip fades
//! in next to the pointer, follows it, and fades out when the target is no longer hovered.
//!
//! The container's work is `update`, which a host calls once a frame after its input update; the tooltip nodes are the container's
//! children, so the host adds the container to the game's scaled content after everything the tooltips are shown over (lazer's
//! `OsuTooltipContainer` wraps the screens, so its tooltip is drawn over them).
//!
//! lazer: osu.Game/Graphics/Cursor/OsuTooltipContainer.cs OsuTooltipContainer, OsuTooltip (SetContent, PopIn, PopOut, Move)
//! framework: osu.Framework/Graphics/Cursor/TooltipContainer.cs Update, RefreshTooltip, ShallHideTooltip, computeMouseTooltipPosition
//!
//! shortcut: touch input (`computeTouchTooltipPosition`) is not modelled, osu-rs has only the mouse; the tooltip text is drawn like lazer's
//! `TextFlowContainer` with the `Caption1` font, the shadow-less sprite text the dump shows is not compared against the oracle (no
//! hovering oracle target yet), the numbers are unit-tested against the framework's formulas.

use crate::colour::{from_hex, opacity};
use crate::song_select::ui::{fill_box, named, style_caption1};
use osu_ui::tooltip::{mouse_tooltip_position, osu_appear_delay, NO_CURSOR_RADIUS};
use osu_ui::*;
use std::any::Any;
use std::rc::Rc;

/// lazer: OsuTooltipContainer.OsuTooltip.MAX_WIDTH
pub const MAX_WIDTH: f32 = 500.0;
const PADDING: f32 = 5.0;

/// lazer: OsuTooltipContainer.OsuTooltip
pub struct OsuTooltip {
    pub root: NodeId,
    background: NodeId,
    flow: TextFlow,
    last_content: Option<String>,
    instant_movement: bool,
    /// `VisibilityContainer.State.Value == Visible`
    visible: bool,
}

impl OsuTooltip {
    /// `new OsuTooltip()` under `parent`: hidden (alpha 0), as an `OsuTooltipContainer` creates it.
    pub fn build(tree: &mut Tree, parent: NodeId) -> OsuTooltip {
        let root = named(tree, parent, "OsuTooltip");
        // AutoSizeEasing = Easing.OutPow10
        tree.set_auto_size_easing(root, Easing::OutPow10);
        tree.set_corner_radius(root, 5.0);
        tree.set_masking(root, true);
        tree.set_edge_effect(root, EdgeEffect { kind: EdgeEffectType::Shadow, radius: 5.0, roundness: 0.0, offset: Vec2::ZERO, colour: opacity(Color4::BLACK, 0.15), hollow: false });
        tree.set_auto_size_axes(root, Axes::BOTH);
        let background = fill_box(tree, root);
        tree.set_alpha(background, 0.9);
        // `background.Colour = colour.Gray2`
        tree.set_colour(background, ColourInfo::from_color4(from_hex("222")));
        let flow = tree.add_text_flow(root, "TextFlowContainer");
        tree.set_margin(flow.outer, MarginPadding::all(PADDING));
        tree.set_text_flow_spacing(flow, 0.0, -0.1, 0.0, 0.0);
        tree.set_text_flow_auto_size_axes(flow, Axes::BOTH);
        tree.set_maximum_size(flow.inner, v2(MAX_WIDTH - 2.0 * PADDING, f32::INFINITY));
        // `Tooltip`: `Alpha = 0`
        tree.set_alpha(root, 0.0);
        OsuTooltip { root, background, flow, last_content: None, instant_movement: true, visible: false }
    }

    /// lazer: OsuTooltip.SetContent
    pub fn set_content(&mut self, tree: &mut Tree, content: &str) {
        if self.last_content.as_deref() == Some(content) {
            return;
        }
        tree.text_flow_clear(self.flow);
        // `OsuTooltip`'s `TextFlowContainer` makes plain `SpriteText`s (not an `OsuSpriteText`: no shadow), `Font = OsuFont.GetFont(size: 14)`
        tree.text_flow_add_text(self.flow, "SpriteText", content, &mut |tree, t| tree.set_font(t, style_caption1()));
        if tree.node(self.root).is_present() {
            tree.set_auto_size_duration(self.root, 250.0);
            // background.FlashColour(colour.Gray3, 1000, Easing.OutQuint)
            tree.apply_op(self.background, Op::FlashColour { colour: ColourInfo::from_color4(from_hex("333")), duration: 1000.0, easing: Easing::OutQuint });
        } else {
            tree.set_auto_size_duration(self.root, 0.0);
        }
        self.last_content = Some(content.to_string());
    }

    /// lazer: OsuTooltip.PopIn (`VisibilityContainer.Show`)
    pub fn show(&mut self, tree: &mut Tree) {
        if self.visible {
            return;
        }
        self.visible = true;
        self.instant_movement |= !tree.node(self.root).is_present();
        tree.apply_op(self.root, Op::FadeIn { duration: 300.0, easing: Easing::OutQuint });
    }

    /// lazer: OsuTooltip.PopOut (`VisibilityContainer.Hide`): `this.Delay(150).FadeOut(300, Easing.OutQuint)`
    pub fn hide(&mut self, tree: &mut Tree) {
        if !self.visible {
            return;
        }
        self.visible = false;
        let s = tree.delay(self.root, 150.0);
        tree.seq_append_op(s, Op::FadeOut { duration: 300.0, easing: Easing::OutQuint });
    }

    /// lazer: OsuTooltip.Move
    pub fn move_to(&mut self, tree: &mut Tree, pos: Vec2, elapsed: f64) {
        if self.instant_movement {
            tree.set_position(self.root, pos);
            self.instant_movement = false;
        } else {
            // Interpolation.ValueAt(Time.Elapsed, Position, pos, 0, 120, Easing.OutQuint)
            let cur = tree.node(self.root).position;
            tree.set_position(self.root, interpolate_vec2(elapsed, cur, pos, 0.0, 120.0, Easing::OutQuint));
        }
    }
}

/// framework: Interpolation.ValueAt for `Vector2`
pub fn interpolate_vec2(time: f64, val1: Vec2, val2: Vec2, start: f64, end: f64, easing: Easing) -> Vec2 {
    let current = (time - start) as f32;
    let duration = (end - start) as f32;
    if duration == 0.0 || current == 0.0 {
        return val1;
    }
    let t = easing.apply((current / duration) as f64) as f32;
    v2(val1.x + t * (val2.x - val1.x), val1.y + t * (val2.y - val1.y))
}

/// The tooltip being shown: the default one or a custom one a target made.
enum Current {
    Default,
    Custom { kind: &'static str, tooltip: Box<dyn Tooltip> },
}

/// lazer: OsuTooltipContainer (and the framework's `TooltipContainer` it extends).
pub struct OsuTooltipContainer {
    pub root: NodeId,
    default: OsuTooltip,
    current: Current,
    tracker: TooltipTracker,
    displayed: Option<NodeId>,
    /// the node `computeMouseTooltipPosition` takes the bounding circle from (`CursorContainer.ActiveCursor`); without one the pointer
    /// and a radius of 14 are used
    cursor: Option<NodeId>,
    last_time: Option<f64>,
}

impl OsuTooltipContainer {
    /// `new OsuTooltipContainer(cursor)` under `parent`, as large as `parent`.
    pub fn new(tree: &mut Tree, parent: NodeId, cursor: Option<NodeId>) -> OsuTooltipContainer {
        let root = named(tree, parent, "OsuTooltipContainer");
        tree.set_relative_size_axes(root, Axes::BOTH);
        tree.set_width(root, 1.0);
        tree.set_height(root, 1.0);
        let default = OsuTooltip::build(tree, root);
        OsuTooltipContainer { root, default, current: Current::Default, tracker: TooltipTracker::new(), displayed: None, cursor, last_time: None }
    }

    /// The cursor node the position is taken from (see `new`).
    pub fn set_cursor(&mut self, cursor: Option<NodeId>) {
        self.cursor = cursor;
    }

    /// `CurrentTooltip`'s node.
    pub fn current_node(&self) -> NodeId {
        match &self.current {
            Current::Default => self.default.root,
            Current::Custom { tooltip, .. } => tooltip.node(),
        }
    }

    /// The target the tooltip is shown for (`currentlyDisplayed`).
    pub fn displayed(&self) -> Option<NodeId> {
        self.displayed
    }

    fn alpha(&self, tree: &Tree) -> f32 {
        tree.node(self.current_node()).alpha
    }

    /// framework: TooltipContainer.Update. Call after the frame's input update and before `Tree::update`.
    pub fn update(&mut self, tree: &mut Tree, input: &InputManager, now: f64) {
        let elapsed = self.last_time.map_or(0.0, |t| now - t);
        self.last_time = Some(now);
        let alpha = self.alpha(tree);
        let target = self.tracker.find_target(tree, input, self.root, now, osu_appear_delay(alpha), alpha);
        if let Some(t) = target
            && Some(t) != self.displayed
        {
            self.displayed = Some(t);
            // `getTooltip(target)` / `proposedTooltip.GetType() == CurrentTooltip.GetType()`
            let content = tree.valid_tooltip_content(t);
            match &content {
                Some(TooltipContent::Custom { kind, create, .. }) => {
                    if !matches!(&self.current, Current::Custom { kind: k, .. } if k == kind) {
                        self.swap_out(tree);
                        let tooltip = create(tree, self.root);
                        self.current = Current::Custom { kind, tooltip };
                    }
                }
                _ => {
                    if !matches!(self.current, Current::Default) {
                        self.swap_out(tree);
                        // AddInternal(defaultTooltip)
                        tree.set_lifetime(self.default.root, f64::MIN, f64::MAX);
                        self.current = Current::Default;
                    }
                }
            }
            if let Some(c) = content {
                self.set_content(tree, &c);
                // `if (hasValidTooltip(target)) CurrentTooltip.Show()`
                self.show(tree);
            }
        }
        self.refresh(tree, input, elapsed);
        if let Some(t) = self.displayed
            && self.shall_hide(tree, input, t)
        {
            // hideTooltip
            self.hide(tree);
            self.displayed = None;
        }
    }

    /// `RemoveInternal(CurrentTooltip, false)`: the default tooltip keeps its transforms but is not updated while away; a custom one is gone.
    fn swap_out(&mut self, tree: &mut Tree) {
        match std::mem::replace(&mut self.current, Current::Default) {
            Current::Default => tree.set_lifetime(self.default.root, f64::MAX, f64::MAX),
            Current::Custom { tooltip, .. } => tree.remove(tooltip.node()),
        }
    }

    fn set_content(&mut self, tree: &mut Tree, c: &TooltipContent) {
        match (&mut self.current, c) {
            (Current::Default, TooltipContent::Text(t)) => self.default.set_content(tree, t),
            (Current::Custom { tooltip, .. }, TooltipContent::Custom { data, .. }) => tooltip.set_content(tree, data),
            _ => {}
        }
    }

    fn show(&mut self, tree: &mut Tree) {
        match &mut self.current {
            Current::Default => self.default.show(tree),
            Current::Custom { tooltip, .. } => tooltip.show(tree),
        }
    }

    fn hide(&mut self, tree: &mut Tree) {
        match &mut self.current {
            Current::Default => self.default.hide(tree),
            Current::Custom { tooltip, .. } => tooltip.hide(tree),
        }
    }

    /// framework: TooltipContainer.RefreshTooltip
    fn refresh(&mut self, tree: &mut Tree, input: &InputManager, elapsed: f64) {
        let content = self.displayed.and_then(|t| tree.valid_tooltip_content(t));
        let valid = content.is_some();
        if let Some(c) = &content {
            self.set_content(tree, c);
        }
        let node = self.current_node();
        if valid || tree.node(node).is_present() {
            let pos = self.tooltip_position(tree, input, node);
            match &mut self.current {
                Current::Default => self.default.move_to(tree, pos, elapsed),
                Current::Custom { tooltip, .. } => tooltip.move_to(tree, pos, elapsed),
            }
        }
    }

    /// framework: TooltipContainer.ShallHideTooltip
    fn shall_hide(&self, tree: &Tree, input: &InputManager, target: NodeId) -> bool {
        if !tree.is_rooted(target) || tree.valid_tooltip_content(target).is_none() {
            return true;
        }
        let n = tree.node(target);
        !n.input.is_hovered && input.dragged() != Some(target)
    }

    /// framework: TooltipContainer.computeMouseTooltipPosition
    fn tooltip_position(&self, tree: &Tree, input: &InputManager, tooltip: NodeId) -> Vec2 {
        let size = tree.draw_size(self.root);
        let (centre, radius) = match self.cursor.filter(|&c| tree.draw_size(c).x > 0.0 && tree.node(c).alpha > 0.0) {
            Some(c) => {
                // the cursor's quad in this container's space: its centre and the larger distance of a corner to it
                let q = tree.screen_space_draw_quad(c);
                let [tl, tr, bl, br] = [q.tl, q.tr, q.bl, q.br].map(|p| tree.to_local_space(self.root, p));
                let centre = v2((tl.x + tr.x + bl.x + br.x) / 4.0, (tl.y + tr.y + bl.y + br.y) / 4.0);
                (centre, tl.distance(centre).max(tr.distance(centre)))
            }
            None => (tree.to_local_space(self.root, input.state.mouse_position), NO_CURSOR_RADIUS),
        };
        mouse_tooltip_position(centre, radius, size, tree.draw_size(tooltip))
    }
}

/// `Rc<dyn Any>` of a value, for `TooltipContent::Custom`.
pub fn content_rc<T: Any>(v: T) -> Rc<dyn Any> {
    Rc::new(v)
}
