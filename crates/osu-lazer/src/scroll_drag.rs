//! Dragging a scroll container with the mouse, once for every list: the content (`OnDragStart`, `OnDrag`, `OnDragEnd` with the release
//! velocity carrying on), the scrollbar, and the song list's right-mouse absolute scrolling.
//!
//! framework: osu.Framework/Graphics/Containers/ScrollContainer.cs ScrollContainer (`OnMouseDown`, `OnDragStart`, `OnDrag`, `OnDragEnd`,
//! `DragBlocksClick`, `scrollByOffset`, `scrollTo`, `onScrollbarMovement`), ScrollContainer.ScrollbarContainer
//! lazer: osu.Game/Graphics/Containers/OsuScrollContainer.cs `ScrollToAbsolutePosition`;
//! osu.Game/Graphics/Carousel/Carousel.ScrollContainer.cs Carousel.ScrollContainer (`AbsoluteScrolling`, `OnMouseDown`, `OnMouseUp`,
//! `OnMouseMove`, `ToScrollbarPosition`, `FromScrollbarPosition`)
//!
//! Two parts. [`DragHandle`] is what an input handler calls: it decides what the framework's `On...` methods decide at the moment of the
//! event (accepting a drag, the click a drag blocks) and queues a [`ScrollCmd`]. [`apply`] is what the container does with the queue in
//! its next frame, on anything that implements [`DragScroll`] (`results::scroll::Scroll`, the song list's `ScrollModel`).
//!
//! shortcut: lazer's "no `IHasContextMenu` drawable under the pointer" test for the right-mouse absolute scroll looks at the classes
//! named by `allow_absolute_scroll` (the song list's panels) in the positional queue, not at the hover state; upgrade when something
//! else with a context menu shares the list's area.

use osu_ui::input::CLICK_DRAG_DISTANCE;
use osu_ui::*;
use std::cell::{Cell, RefCell};
use std::rc::Rc;

/// `ScrollContainer.DistanceDecayDrag`
pub const DISTANCE_DECAY_DRAG: f64 = 0.0035;
/// `ScrollContainer.DistanceDecayJump`
pub const DISTANCE_DECAY_JUMP: f64 = 0.01;
/// `ScrollContainer.DistanceDecayScroll`
pub const DISTANCE_DECAY_SCROLL: f64 = 0.01;
/// `OsuScrollContainer.DistanceDecayOnAbsoluteScroll`
pub const DISTANCE_DECAY_ABSOLUTE: f64 = 0.02;
/// `ScrollContainer.ClampExtension`
pub const CLAMP_EXTENSION: f64 = 500.0;
/// `ScrollContainer.ScrollDistance`
pub const SCROLL_DISTANCE: f32 = 80.0;

/// What an input handler asks of the scroll container; the container acts on it in its next `update_after_children`.
#[derive(Clone, Copy, Debug)]
pub enum ScrollCmd {
    /// `OnScroll`: the framework's `scrollByOffset(ScrollDistance * -delta, true, decay)`
    Wheel { delta: f32, precise: bool },
    /// `OnMouseDown` (left): "continue from where we currently are scrolled to"
    MouseDown,
    /// `OnDragStart` was accepted at `time` (`Time.Current`)
    DragStart { time: f64 },
    /// `OnDrag`: `e.Delta[ScrollDim]` and the child-space delta, both along the scroll axis
    Drag { time: f64, delta: f32, child_delta: f32 },
    /// `OnDragEnd`
    DragEnd { time: f64 },
    /// `ScrollbarContainer.Dragged(value)`: the bar's wanted position
    Scrollbar { value: f32 },
    /// `ScrollToAbsolutePosition`: the pointer's position along the scroll axis, in the container's space
    Absolute { local: f32 },
}

/// Which part of a wheel delta this container scrolls by, if it takes the event at all.
/// lazer: osu.Framework/Graphics/Containers/ScrollContainer.cs ScrollContainer.OnScroll
/// A horizontal container takes `X` when it is not zero and `Y` otherwise (a plain wheel
/// over the mod columns scrolls them sideways); a vertical one takes `Y`. Inside a parent
/// scroll container of the other direction, a mostly-horizontal delta is the parent's: a
/// vertical child hands it back, a horizontal child still takes it (forwards, `Y` included).
pub fn wheel_delta(horizontal: bool, parent_horizontal: Option<bool>, delta: Vec2) -> Option<f32> {
    if parent_horizontal.is_some_and(|p| p != horizontal) && !horizontal && delta.x.abs() > delta.y.abs() {
        return None;
    }
    Some(if horizontal && delta.x != 0.0 { delta.x } else { delta.y })
}

/// The sliding averages of `OnDrag` (`averageDragTime`, `averageDragDelta`, `lastDragTime`).
#[derive(Clone, Copy, Debug, Default)]
pub struct DragTracker {
    last_drag_time: f64,
    average_drag_time: f64,
    average_drag_delta: f64,
}

/// What `apply` needs of a scroll container.
pub trait DragScroll {
    fn tracker(&mut self) -> &mut DragTracker;
    fn current(&self) -> f64;
    fn target(&self) -> f64;
    fn set_target(&mut self, target: f64);
    /// `ScrollableExtent`
    fn extent(&self) -> f64;
    /// `scrollTo(value, animated, distanceDecay)`: the target is clamped with `ClampExtension`
    fn scroll_to(&mut self, value: f64, animated: bool, decay: f64);
    /// `FromScrollbarPosition(position)`
    fn scroll_from_scrollbar(&self, position: f32) -> f32;
    /// `Scrollbar.DrawSize[ScrollDim]`
    fn scrollbar_size(&self) -> f32;
    /// `Clamp(position, extension)`
    fn clamp(&self, position: f64, extension: f64) -> f64 {
        position.min(self.extent() + extension).max(-extension)
    }
}

/// `DragBlocksClick` of the container
fn set_blocks_click(tree: &mut Tree, node: NodeId, blocks: bool) {
    let mut props = tree.node(node).input;
    props.drag_blocks_click = blocks;
    tree.set_input(node, props);
}

/// `scrollByOffset(value, animated, distanceDecay)`
fn scroll_by_offset<S: DragScroll>(s: &mut S, value: f64, animated: bool, decay: f64) {
    let t = s.target();
    s.scroll_to(t + value, animated, decay);
}

/// The container's side of one queued command.
pub fn apply<S: DragScroll>(s: &mut S, cmd: ScrollCmd) {
    match cmd {
        ScrollCmd::Wheel { delta, precise } => {
            let v = s.target() + (SCROLL_DISTANCE * -delta) as f64;
            s.scroll_to(v, true, if precise { 0.05 } else { DISTANCE_DECAY_SCROLL });
        }
        ScrollCmd::MouseDown => {
            let c = s.current();
            s.set_target(c);
        }
        ScrollCmd::DragStart { time } => {
            let t = s.tracker();
            t.last_drag_time = time;
            t.average_drag_delta = 0.0;
            t.average_drag_time = 0.0;
        }
        ScrollCmd::Drag { time, delta, child_delta } => {
            let t = s.tracker();
            let time_delta = time - t.last_drag_time;
            let decay = 0.95f64.powf(time_delta);
            t.average_drag_time = t.average_drag_time * decay + time_delta;
            t.average_drag_delta = t.average_drag_delta * decay - delta as f64;
            t.last_drag_time = time;

            let mut scroll_offset = -(child_delta as f64);
            let target = s.target();
            let clamped_scroll_offset = s.clamp(target + scroll_offset, 0.0) - s.clamp(target, 0.0);
            // dragging past the extent of the scrollable area: half the offset, "such that the user can feel it"
            scroll_offset = clamped_scroll_offset + (scroll_offset - clamped_scroll_offset) / 2.0;
            scroll_by_offset(s, scroll_offset, false, f64::INFINITY);
        }
        ScrollCmd::DragEnd { time } => {
            let t = *s.tracker();
            if t.average_drag_time <= 0.0 {
                return;
            }
            let mut velocity = t.average_drag_delta / t.average_drag_time;
            // detect whether we halted at the end of the drag and in fact should not perform a flick
            const VELOCITY_CUTOFF: f64 = 0.1;
            if (0.95f64.powf(time - t.last_drag_time) * velocity).abs() < VELOCITY_CUTOFF {
                velocity = 0.0;
            }
            // differentiate f(t) = distance * (1 - exp(-t)) w.r.t. t to obtain velocity, then solve for distance given velocity
            let distance = velocity / (1.0 - (-DISTANCE_DECAY_DRAG).exp());
            // `scrollByOffset((float)distance, true, DistanceDecayDrag)`
            scroll_by_offset(s, distance as f32 as f64, true, DISTANCE_DECAY_DRAG);
        }
        ScrollCmd::Scrollbar { value } => {
            // onScrollbarMovement: OnUserScroll(Clamp(FromScrollbarPosition(value)), false)
            let v = s.clamp(s.scroll_from_scrollbar(value) as f64, 0.0);
            s.scroll_to(v, false, DISTANCE_DECAY_JUMP);
        }
        ScrollCmd::Absolute { local } => {
            let from_scrollbar_position = s.scroll_from_scrollbar(local);
            let scrollbar_centre_offset = s.scroll_from_scrollbar(s.scrollbar_size()) * 0.5;
            let v = s.clamp((from_scrollbar_position - scrollbar_centre_offset) as f64, 0.0);
            s.scroll_to(v, true, DISTANCE_DECAY_ABSOLUTE);
        }
    }
}

#[derive(Default)]
struct Flags {
    /// `ScrollContainer.IsDragging` (the content is being dragged)
    dragging: Cell<bool>,
    /// `Carousel.ScrollContainer.AbsoluteScrolling`
    absolute: Cell<bool>,
    /// `parentScrollContainer.ScrollDirection`: `Some(true)` for a horizontal parent, `None` without one
    parent_horizontal: Cell<Option<bool>>,
    /// the container has the right-mouse absolute scroll (the song list)
    allow_absolute: Cell<bool>,
    /// the classes that implement `IHasContextMenu`: a right press over one of them is no absolute scroll
    context_menu_types: RefCell<Vec<&'static str>>,
}

/// The input side of a scroll container: clones go to the handlers that the container's nodes use.
#[derive(Clone)]
pub struct DragHandle {
    inbox: Rc<RefCell<Vec<ScrollCmd>>>,
    flags: Rc<Flags>,
    content: NodeId,
    horizontal: bool,
}

impl DragHandle {
    pub fn new(content: NodeId, horizontal: bool) -> DragHandle {
        DragHandle { inbox: Rc::default(), flags: Rc::default(), content, horizontal }
    }

    pub fn inbox(&self) -> Rc<RefCell<Vec<ScrollCmd>>> {
        self.inbox.clone()
    }

    /// The queued commands, oldest first.
    pub fn take(&self) -> Vec<ScrollCmd> {
        std::mem::take(&mut *self.inbox.borrow_mut())
    }

    pub fn push(&self, cmd: ScrollCmd) {
        self.inbox.borrow_mut().push(cmd);
    }

    /// `ScrollContainer.IsDragging` (`Carousel.ScrollContainer` adds `AbsoluteScrolling`)
    pub fn is_dragging(&self) -> bool {
        self.flags.dragging.get() || self.flags.absolute.get()
    }

    /// `FindClosestParent<IScrollContainer>().ScrollDirection`: the container sits in another scroll container.
    pub fn set_parent(&self, parent_horizontal: Option<bool>) {
        self.flags.parent_horizontal.set(parent_horizontal);
    }

    /// Turns on the right-mouse absolute scroll of `Carousel.ScrollContainer`.
    pub fn allow_absolute_scroll(&self, context_menu_types: &[&'static str]) {
        self.flags.allow_absolute.set(true);
        *self.flags.context_menu_types.borrow_mut() = context_menu_types.to_vec();
    }

    /// `ScrollContainer.OnScroll` for this container: queues the wheel and returns true when
    /// this container takes it (see [`wheel_delta`]); the caller still decides the alive check.
    pub fn wheel(&self, delta: Vec2, precise: bool) -> bool {
        match wheel_delta(self.horizontal, self.flags.parent_horizontal.get(), delta) {
            Some(delta) => {
                self.push(ScrollCmd::Wheel { delta, precise });
                true
            }
            None => false,
        }
    }

    fn dim(&self, v: Vec2) -> f32 {
        if self.horizontal {
            v.x
        } else {
            v.y
        }
    }

    /// The events of the scroll container's own node (the wheel is the caller's: containers differ in what they take). Returns what
    /// the framework's `On...` method returns.
    pub fn handle(&self, tree: &mut Tree, e: &UiEvent) -> bool {
        let f = &self.flags;
        match e.kind {
            EventKind::MouseDown { button: MouseButton::Left, .. } => {
                if !self.is_dragging() {
                    self.push(ScrollCmd::MouseDown);
                }
                false
            }
            EventKind::MouseDown { button: MouseButton::Right, .. } if f.allow_absolute.get() => {
                // to avoid conflicts with context menus, no absolute scroll over something that has one
                let mut queue = Vec::new();
                tree.positional_input_queue(e.mouse_position, &mut queue);
                let types = f.context_menu_types.borrow();
                if queue.iter().any(|n| tree.node(*n).type_name.is_some_and(|t| types.contains(&t))) {
                    return false;
                }
                // beginAbsoluteScrolling
                let local = self.dim(tree.to_local_space(e.target, e.mouse_position));
                self.push(ScrollCmd::Absolute { local });
                f.absolute.set(true);
                false
            }
            EventKind::MouseUp { button: MouseButton::Right, .. } if f.allow_absolute.get() => {
                f.absolute.set(false);
                false
            }
            EventKind::MouseMove { .. } if f.absolute.get() => {
                let local = self.dim(tree.to_local_space(e.target, e.mouse_position));
                self.push(ScrollCmd::Absolute { local });
                true
            }
            EventKind::DragStart { button: MouseButton::Left, down_position } => {
                if self.is_dragging() || tree.node(self.content).alive.is_empty() {
                    return false;
                }
                // a drag mostly along the parent's axis is the parent's
                if f.parent_horizontal.get().is_some_and(|p| p != self.horizontal) {
                    let down = down_position.unwrap_or(e.mouse_position);
                    // DragStartEvent.Delta: the local position minus the local mouse-down position
                    let delta = tree.to_local_space(e.target, e.mouse_position) - tree.to_local_space(e.target, down);
                    let mostly_horizontal = delta.x.abs() > delta.y.abs();
                    if mostly_horizontal != self.horizontal {
                        return false;
                    }
                }
                f.dragging.set(true);
                // `DragBlocksClick => dragBlocksClick`: false until the drag has gone past the click distance
                set_blocks_click(tree, e.target, false);
                self.push(ScrollCmd::DragStart { time: e.time });
                true
            }
            EventKind::Drag { button: MouseButton::Left, down_position, last } if f.dragging.get() => {
                let pos = tree.to_local_space(e.target, e.mouse_position);
                let last = tree.to_local_space(e.target, last);
                let down = tree.to_local_space(e.target, down_position.unwrap_or(e.mouse_position));
                // dragBlocksClick |= Math.Abs(e.MouseDownPosition[ScrollDim] - e.MousePosition[ScrollDim]) > ClickDragDistance
                if (self.dim(down) - self.dim(pos)).abs() > CLICK_DRAG_DISTANCE {
                    set_blocks_click(tree, e.target, true);
                }
                self.push(ScrollCmd::Drag { time: e.time, delta: self.dim(pos - last), child_delta: self.dim(pos) - self.dim(last) });
                true
            }
            EventKind::DragEnd { button: MouseButton::Left, .. } if f.dragging.get() => {
                f.dragging.set(false);
                set_blocks_click(tree, e.target, false);
                self.push(ScrollCmd::DragEnd { time: e.time });
                false
            }
            _ => false,
        }
    }

    /// The events of the scrollbar's node (`ScrollbarContainer`): a press, a drag and a click on it never reach the content.
    /// `position` reads the bar's position along the scroll axis; `drag_offset` is the bar's own `dragOffset`.
    ///
    /// framework: osu.Framework/Graphics/Containers/ScrollContainer.cs ScrollbarContainer (`OnDragStart`, `OnMouseDown`, `OnDrag`).
    /// Its `e.MousePosition` is the mouse in the target's *parent* space (`UIEvent.MousePosition`: `Target.Parent.ToLocalSpace`),
    /// and `Position` is in that same parent space, so `dragOffset` and the dragged value are parent-space numbers. Reading the
    /// mouse in the bar's own space instead makes the thumb slip whenever it is not at the start of the track.
    pub fn handle_scrollbar(&self, tree: &mut Tree, e: &UiEvent, drag_offset: &Cell<f32>) -> bool {
        let bar = e.target;
        let position = self.dim(tree.node(bar).position);
        // `UIEvent.MousePosition` (`Target.Parent.ToLocalSpace`); the bar's own space would subtract its position a second time.
        let mouse_parent = |tree: &Tree| match tree.node(bar).parent {
            Some(parent) => tree.to_local_space(parent, e.mouse_position),
            None => e.mouse_position,
        };
        match e.kind {
            // OnClick => true
            EventKind::Click { .. } => true,
            EventKind::DragStart { button: MouseButton::Left, .. } => {
                let local = self.dim(mouse_parent(tree));
                drag_offset.set(local - position);
                true
            }
            EventKind::MouseDown { button: MouseButton::Left, .. } => {
                drag_offset.set(position);
                self.push(ScrollCmd::Scrollbar { value: position });
                true
            }
            EventKind::Drag { button: MouseButton::Left, .. } => {
                let local = self.dim(mouse_parent(tree));
                self.push(ScrollCmd::Scrollbar { value: local - drag_offset.get() });
                false
            }
            _ => false,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A container of 1000 content in a 400 view.
    struct Fake {
        tracker: DragTracker,
        current: f64,
        target: f64,
        decay: f64,
    }

    impl DragScroll for Fake {
        fn tracker(&mut self) -> &mut DragTracker {
            &mut self.tracker
        }
        fn current(&self) -> f64 {
            self.current
        }
        fn target(&self) -> f64 {
            self.target
        }
        fn set_target(&mut self, t: f64) {
            self.target = t;
        }
        fn extent(&self) -> f64 {
            600.0
        }
        fn scroll_to(&mut self, value: f64, animated: bool, decay: f64) {
            self.target = self.clamp(value, CLAMP_EXTENSION);
            if animated {
                self.decay = decay;
            } else {
                self.current = self.target;
            }
        }
        fn scroll_from_scrollbar(&self, p: f32) -> f32 {
            // a bar of 40 in 400: 360 of movement
            (600.0 * (p as f64 / 360.0)) as f32
        }
        fn scrollbar_size(&self) -> f32 {
            40.0
        }
    }

    fn fake() -> Fake {
        Fake { tracker: DragTracker::default(), current: 100.0, target: 100.0, decay: f64::INFINITY }
    }

    #[test]
    fn dragging_down_moves_the_content_with_the_pointer() {
        let mut s = fake();
        apply(&mut s, ScrollCmd::MouseDown);
        apply(&mut s, ScrollCmd::DragStart { time: 0.0 });
        // the pointer moves 30 px down: the content follows, so the scroll position goes up the list
        apply(&mut s, ScrollCmd::Drag { time: 16.0, delta: 30.0, child_delta: 30.0 });
        assert_eq!(s.target, 70.0);
        assert_eq!(s.current, 70.0, "a drag is not animated");
    }

    #[test]
    fn dragging_past_the_end_moves_half_as_far() {
        let mut s = fake();
        s.current = 0.0;
        s.target = 0.0;
        apply(&mut s, ScrollCmd::DragStart { time: 0.0 });
        apply(&mut s, ScrollCmd::Drag { time: 16.0, delta: 40.0, child_delta: 40.0 });
        assert_eq!(s.target, -20.0);
    }

    #[test]
    fn a_release_while_moving_flicks_on_with_the_drag_decay() {
        let mut s = fake();
        apply(&mut s, ScrollCmd::DragStart { time: 0.0 });
        for i in 1..=10 {
            apply(&mut s, ScrollCmd::Drag { time: i as f64 * 16.0, delta: -20.0, child_delta: -20.0 });
        }
        let before = s.target;
        apply(&mut s, ScrollCmd::DragEnd { time: 160.0 });
        assert!(s.target > before, "the list keeps going up in scroll position, the way the pointer moved it");
        assert_eq!(s.decay, DISTANCE_DECAY_DRAG);
        // the average velocity is 20/16 px per ms, the distance is velocity / (1 - exp(-decay))
        let v = 20.0 / 16.0;
        let expected = (v / (1.0 - (-DISTANCE_DECAY_DRAG).exp())) as f32 as f64;
        assert!((s.target - before - expected).abs() < 1e-3 * expected.max(1.0) || s.target == 600.0 + CLAMP_EXTENSION, "{} vs {expected}", s.target - before);
    }

    #[test]
    fn a_release_after_a_pause_does_not_flick() {
        let mut s = fake();
        apply(&mut s, ScrollCmd::DragStart { time: 0.0 });
        apply(&mut s, ScrollCmd::Drag { time: 16.0, delta: -20.0, child_delta: -20.0 });
        let before = s.target;
        // 400 ms of holding still: 0.95^384 is nothing
        apply(&mut s, ScrollCmd::DragEnd { time: 400.0 });
        assert_eq!(s.target, before);
    }

    #[test]
    fn the_scrollbar_sets_the_position_without_animation() {
        let mut s = fake();
        apply(&mut s, ScrollCmd::Scrollbar { value: 180.0 });
        assert_eq!(s.target, 300.0);
        assert_eq!(s.current, 300.0);
    }

    #[test]
    fn wheel_delta_picks_the_axis_the_framework_picks() {
        // a horizontal container: X when it has one, the wheel's Y otherwise (the mod columns)
        assert_eq!(wheel_delta(true, None, v2(-2.0, 3.0)), Some(-2.0));
        assert_eq!(wheel_delta(true, None, v2(0.0, -1.0)), Some(-1.0));
        // a vertical container: Y only, a sideways swipe alone moves nothing
        assert_eq!(wheel_delta(false, None, v2(-2.0, 3.0)), Some(3.0));
        assert_eq!(wheel_delta(false, None, v2(-2.0, 0.0)), Some(0.0));
        // in a horizontal parent, a mostly-sideways delta is the parent's, not this vertical child's
        assert_eq!(wheel_delta(false, Some(true), v2(-2.0, 0.5)), None);
        assert_eq!(wheel_delta(false, Some(true), v2(-0.5, 2.0)), Some(2.0));
        // in a vertical parent, a horizontal child still takes every delta (framework: no give-back)
        assert_eq!(wheel_delta(true, Some(false), v2(-2.0, 0.5)), Some(-2.0));
        assert_eq!(wheel_delta(true, Some(false), v2(0.0, 2.0)), Some(2.0));
    }

    #[test]
    fn absolute_scrolling_puts_the_bar_centre_under_the_pointer() {
        let mut s = fake();
        apply(&mut s, ScrollCmd::Absolute { local: 200.0 });
        // from 200 px = 333.3, minus half of the bar's 40 px = 33.3
        assert!((s.target - 300.0).abs() < 1e-3, "{}", s.target);
        assert_eq!(s.decay, DISTANCE_DECAY_ABSOLUTE);
    }
}
