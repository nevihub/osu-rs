//! The framework's `TooltipContainer` logic without the visible tooltip: which hovered drawable gets a tooltip and when (the cursor has
//! to stay inside a small circle for the appear delay), and where the tooltip goes. A drawable is a target when its node has a
//! `TooltipProvider` (`IHasTooltip.TooltipText`, `IHasCustomTooltip.TooltipContent`) and takes positional input.
//!
//! framework: osu.Framework/Graphics/Cursor/TooltipContainer.cs (findTooltipTarget, handlePotentialTarget, computeMouseTooltipPosition)
//! framework: osu.Framework/Graphics/Cursor/CursorEffectContainer.cs (FindTargets: the hovered drawables, front-most first)
//! lazer: osu.Game/Graphics/Cursor/OsuTooltipContainer.cs (AppearDelay)

use crate::input::InputManager;
use crate::math::{v2, Vec2};
use crate::node::NodeId;
use crate::tree::Tree;
use std::any::Any;
use std::rc::Rc;

/// `TooltipContainer.AppearDelay`
pub const APPEAR_DELAY: f64 = 220.0;
/// `TooltipContainer.AppearRadius`
pub const APPEAR_RADIUS: f32 = 20.0;
/// The bounding radius `computeMouseTooltipPosition` uses without a cursor container.
pub const NO_CURSOR_RADIUS: f32 = 14.0;

/// What a tooltip target shows: a text (`IHasTooltip`) or an object for a custom tooltip (`IHasCustomTooltip.TooltipContent`).
#[derive(Clone)]
pub enum TooltipContent {
    Text(String),
    /// `kind` names the tooltip class (`GetCustomTooltip().GetType()`); `data` is the content, compared by identity: the owner returns
    /// the same `Rc` until the content changes. `create` is `GetCustomTooltip`: it builds the tooltip under the given node.
    Custom { kind: &'static str, data: Rc<dyn Any>, create: CreateTooltip },
}

/// `IHasCustomTooltip.GetCustomTooltip`: builds the tooltip (its nodes go under the given parent, hidden).
pub type CreateTooltip = Rc<dyn Fn(&mut Tree, NodeId) -> Box<dyn Tooltip>>;

/// framework: ITooltip. The tooltip container shows, moves and hides it.
pub trait Tooltip {
    /// The tooltip's root node.
    fn node(&self) -> NodeId;
    /// `ITooltip<T>.SetContent`: called when the target changes and again every frame while it is shown.
    fn set_content(&mut self, tree: &mut Tree, content: &Rc<dyn Any>);
    /// `VisibilityContainer.Show`
    fn show(&mut self, tree: &mut Tree);
    /// `VisibilityContainer.Hide`
    fn hide(&mut self, tree: &mut Tree);
    /// `ITooltip.Move`; `elapsed` is the frame's `Time.Elapsed`.
    fn move_to(&mut self, tree: &mut Tree, pos: Vec2, elapsed: f64);
}

impl PartialEq for TooltipContent {
    fn eq(&self, o: &TooltipContent) -> bool {
        match (self, o) {
            (TooltipContent::Text(a), TooltipContent::Text(b)) => a == b,
            (TooltipContent::Custom { kind: ka, data: da, .. }, TooltipContent::Custom { kind: kb, data: db, .. }) => ka == kb && Rc::ptr_eq(da, db),
            _ => false,
        }
    }
}

impl std::fmt::Debug for TooltipContent {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            TooltipContent::Text(t) => write!(f, "Text({t:?})"),
            TooltipContent::Custom { kind, .. } => write!(f, "Custom({kind})"),
        }
    }
}

impl TooltipContent {
    /// `hasValidTooltip`: a text tooltip needs a non-empty text.
    pub fn is_valid(&self) -> bool {
        match self {
            TooltipContent::Text(t) => !t.is_empty(),
            TooltipContent::Custom { .. } => true,
        }
    }
}

/// The content of a node's tooltip, read every frame (`TooltipText` is a property: it can change while shown). `None` is a null
/// `TooltipContent`.
#[derive(Clone)]
pub struct TooltipProvider(pub Rc<dyn Fn() -> Option<TooltipContent>>);

impl std::fmt::Debug for TooltipProvider {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("TooltipProvider")
    }
}

impl TooltipProvider {
    pub fn new(f: impl Fn() -> Option<TooltipContent> + 'static) -> TooltipProvider {
        TooltipProvider(Rc::new(f))
    }

    /// A fixed `TooltipText`.
    pub fn text(text: &str) -> TooltipProvider {
        let text = text.to_string();
        TooltipProvider::new(move || Some(TooltipContent::Text(text.clone())))
    }
}

impl Tree {
    /// Sets (or clears) the tooltip of a node. The node must take positional input to be found.
    pub fn set_tooltip(&mut self, id: NodeId, tooltip: Option<TooltipProvider>) {
        // `HandleInputCache`: an `IHasTooltip` / `IHasCustomTooltip` drawable handles positional input
        if tooltip.is_some() {
            let mut input = self.node(id).input;
            input.handle_positional_input = true;
            self.set_input(id, input);
        }
        self.n(id).tooltip = tooltip;
    }

    /// `drawable.TooltipText = text`
    pub fn set_tooltip_text(&mut self, id: NodeId, text: &str) {
        self.set_tooltip(id, Some(TooltipProvider::text(text)));
    }

    /// `getTargetContent` when the content is valid (`hasValidTooltip`).
    pub fn valid_tooltip_content(&self, id: NodeId) -> Option<TooltipContent> {
        self.node(id).tooltip.as_ref().and_then(|p| (p.0)()).filter(TooltipContent::is_valid)
    }
}

/// The part of `TooltipContainer.Update` that picks the target.
#[derive(Default)]
pub struct TooltipTracker {
    recent: Vec<(f64, Vec2)>,
    last_recorded: f64,
    last_candidate: Option<NodeId>,
}

impl TooltipTracker {
    pub fn new() -> TooltipTracker {
        TooltipTracker::default()
    }

    /// framework: TooltipContainer.findTooltipTarget. `container` is the node mouse positions are taken in; `appear_delay` is the
    /// container's `AppearDelay` now (lazer lowers it while the tooltip is partly visible: `osu_appear_delay`); `tooltip_alpha` is
    /// `CurrentTooltip.Alpha`.
    pub fn find_target(&mut self, tree: &Tree, input: &InputManager, container: NodeId, now: f64, appear_delay: f64, tooltip_alpha: f32) -> Option<NodeId> {
        // While we are dragging a tooltipped drawable we should show a tooltip for it.
        if let Some(d) = input.dragged()
            && tree.node(d).tooltip.is_some()
        {
            return tree.valid_tooltip_content(d).map(|_| d);
        }
        let candidate = input.hovered().iter().copied().find(|&d| tree.valid_tooltip_content(d).is_some());
        // check this first - if we find no target candidate we still want to clear the recorded positions and update the last candidate.
        if candidate != self.last_candidate {
            self.recent.clear();
            self.last_candidate = candidate;
        }
        let candidate = candidate?;
        self.handle_potential_target(tree, input, container, now, appear_delay, tooltip_alpha).then_some(candidate)
    }

    /// framework: TooltipContainer.handlePotentialTarget
    fn handle_potential_target(&mut self, tree: &Tree, input: &InputManager, container: NodeId, now: f64, appear_delay: f64, tooltip_alpha: f32) -> bool {
        // Always keep 10 positions at equally-sized time intervals that add up to AppearDelay.
        let interval = appear_delay / 10.0;
        if now - self.last_recorded >= interval {
            self.last_recorded = now;
            self.recent.push((now, tree.to_local_space(container, input.state.mouse_position)));
        }
        // check that we have recorded enough positions to make a judgement about whether or not the cursor has been standing still for
        // the required amount of time.
        if appear_delay > 0.0 && (self.recent.is_empty() || self.last_recorded - self.recent[0].0 < appear_delay - interval) {
            return false;
        }
        for i in (0..self.recent.len()).rev() {
            if now - self.recent[i].0 > appear_delay {
                self.recent.remove(i);
            }
        }
        // For determining whether to show a tooltip we first select only those positions which happened within a shorter, alpha-adjusted
        // appear delay.
        let modified = (1.0 - tooltip_alpha) as f64 * appear_delay;
        // We then check whether all relevant positions fall within a radius of AppearRadius within the first relevant position.
        let mut first: Option<Vec2> = None;
        let radius_sq = APPEAR_RADIUS * APPEAR_RADIUS;
        for &(t, p) in &self.recent {
            if now - t > modified {
                continue;
            }
            let f = *first.get_or_insert(p);
            let (dx, dy) = (p.x - f.x, p.y - f.y);
            if dx * dx + dy * dy > radius_sq {
                return false;
            }
        }
        true
    }
}

/// lazer: OsuTooltipContainer.AppearDelay: `(1 - CurrentTooltip.Alpha) * base.AppearDelay`
pub fn osu_appear_delay(tooltip_alpha: f32) -> f64 {
    (1.0 - tooltip_alpha) as f64 * APPEAR_DELAY
}

/// framework: TooltipContainer.computeMouseTooltipPosition. `cursor_centre` and `bounding_radius` describe the cursor in the container's
/// space (`NO_CURSOR_RADIUS` and the mouse position without a cursor container); `size` is the container's `DrawSize`, `tooltip` the
/// tooltip's.
pub fn mouse_tooltip_position(cursor_centre: Vec2, bounding_radius: f32, size: Vec2, tooltip: Vec2) -> Vec2 {
    // Vector2.Normalized of (1, 1): the scale is 1 / Length
    let scale = 1.0 / (1.0f32 * 1.0 + 1.0 * 1.0).sqrt();
    let south_east = v2(scale, scale);
    let mut pos = v2(cursor_centre.x + south_east.x * bounding_radius, cursor_centre.y + south_east.y * bounding_radius);
    // Clamp position to tooltip container
    pos.x = pos.x.min(size.x - tooltip.x - 5.0);
    let dx = (pos.x - cursor_centre.x).max(0.0);
    let dy = (bounding_radius * bounding_radius - dx * dx).sqrt();
    if pos.y > size.y - tooltip.y - 5.0 {
        pos.y = cursor_centre.y - dy - tooltip.y;
    } else {
        pos.y = cursor_centre.y + dy;
    }
    pos
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn position_below_right_of_the_cursor() {
        // plenty of room: the top-left corner is at the cursor circle's south-east point
        let p = mouse_tooltip_position(v2(100.0, 100.0), 14.0, v2(1366.0, 768.0), v2(50.0, 20.0));
        let d = 14.0 / 2f32.sqrt();
        assert!((p.x - (100.0 + d)).abs() < 1e-4 && (p.y - (100.0 + d)).abs() < 1e-4, "{p:?}");
    }

    #[test]
    fn position_clamped_at_the_right_and_bottom() {
        // at the right edge the tooltip is pushed left by its width, then moves along the circle: dX = 0 puts it a full radius below
        let p = mouse_tooltip_position(v2(1360.0, 100.0), 14.0, v2(1366.0, 768.0), v2(100.0, 20.0));
        assert_eq!(p.x, 1366.0 - 100.0 - 5.0);
        assert!((p.y - 114.0).abs() < 1e-4 || p.y > 100.0, "{p:?}");
        // at the bottom edge it goes above the cursor
        let p = mouse_tooltip_position(v2(100.0, 760.0), 14.0, v2(1366.0, 768.0), v2(50.0, 20.0));
        let dy = (14.0f32 * 14.0 - (p.x - 100.0).max(0.0).powi(2)).sqrt();
        assert!((p.y - (760.0 - dy - 20.0)).abs() < 1e-4, "{p:?}");
    }

    #[test]
    fn osu_delay_shrinks_while_visible() {
        assert_eq!(osu_appear_delay(0.0), 220.0);
        assert_eq!(osu_appear_delay(1.0), 0.0);
        assert!((osu_appear_delay(0.5) - 110.0).abs() < 1e-9);
    }
}
