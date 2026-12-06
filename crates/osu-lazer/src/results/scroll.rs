//! `OsuScrollContainer` and its `OsuScrollbar`: the scroll position, the animation toward the target, the scrollbar's size and fade.
//!
//! lazer: osu.Game/Graphics/Containers/OsuScrollContainer.cs OsuScrollContainer, OsuScrollContainer.OsuScrollbar
//! framework: osu.Framework/Graphics/Containers/ScrollContainer.cs ScrollContainer (`UpdateAfterChildren`, `updatePosition`, `scrollTo`,
//! `OnScroll`, `updateSize`)
//!
//! shortcut: dragging the content or the scrollbar with the mouse is not ported (the wheel and `ScrollTo` are); upgrade with the drag
//! events (`OnDragStart`, `OnDrag`, `OnDragEnd`) when a screen needs them.

use super::util::*;
use osu_ui::*;
use std::cell::RefCell;
use std::rc::Rc;

pub const SCROLL_BAR_WIDTH: f32 = 10.0;
/// `Precision.DOUBLE_EPSILON`
const DOUBLE_EPSILON: f64 = 1e-7;
const DISTANCE_DECAY_CLAMPING: f64 = 0.012;
const CLAMP_EXTENSION: f64 = 500.0;
const SCROLL_DISTANCE: f32 = 80.0;
const DISTANCE_DECAY_SCROLL: f64 = 0.01;
const DISTANCE_DECAY_JUMP: f64 = 0.01;

/// What an input handler asks of the scroll container; the container acts on it in its next `update_after_children`.
#[derive(Clone, Copy, Debug)]
pub enum ScrollCmd {
    /// `OnScroll`: the framework's `scrollByOffset(ScrollDistance * -delta, true, decay)`
    Wheel { delta: f32, precise: bool },
}

pub struct Scroll {
    pub root: NodeId,
    /// `ScrollContent`
    pub content: NodeId,
    pub scrollbar: NodeId,
    pub bar_box: NodeId,
    pub horizontal: bool,
    pub current: f64,
    pub target: f64,
    distance_decay: f64,
    scrollbar_visible: bool,
    scrollbar_valid: bool,
    last_available: f32,
    last_displayable: f32,
    inbox: Rc<RefCell<Vec<ScrollCmd>>>,
    /// `ScrollContainer.Scrollbar.Colour` = `OsuColour.Gray8`
    pub bar_colour: Color4,
}

impl Scroll {
    /// What a wheel handler on a vertical container pushes to (`OnScroll`): the host's handler sends `ScrollCmd::Wheel`.
    pub fn wheel_inbox(&self) -> Rc<RefCell<Vec<ScrollCmd>>> {
        self.inbox.clone()
    }

    /// `new OsuScrollContainer(direction)` of the class `type_name` (`Scroll` and `VerticalScrollContainer` in the results screen),
    /// loaded.
    pub fn new(tree: &mut Tree, input: &mut InputManager, parent: NodeId, type_name: &'static str, horizontal: bool) -> Scroll {
        let root = class(tree, parent, type_name);
        Scroll::on(tree, input, root, horizontal)
    }

    /// The same on a container that already exists (a grid cell's content).
    pub fn on(tree: &mut Tree, input: &mut InputManager, root: NodeId, horizontal: bool) -> Scroll {
        // ScrollContainer: Masking = true
        tree.set_masking(root, true);
        let scroll_axis = if horizontal { Axes::X } else { Axes::Y };
        let content = tree.add(root, Kind::Container);
        let both_minus = if horizontal { Axes::Y } else { Axes::X };
        tree.set_relative_size_axes(content, both_minus);
        tree.set_auto_size_axes(content, scroll_axis);

        // OsuScrollbar(direction)
        let bar = class(tree, root, "OsuScrollbar");
        tree.set_relative_size_axes(bar, if horizontal { Axes::X } else { Axes::Y });
        tree.set_blending(bar, BlendingParameters::ADDITIVE);
        tree.set_corner_radius(bar, 5.0);
        tree.set_size(bar, v2(SCROLL_BAR_WIDTH, SCROLL_BAR_WIDTH));
        const MARGIN: f32 = 3.0;
        tree.set_margin(bar, if horizontal { MarginPadding { top: MARGIN, bottom: MARGIN, ..MarginPadding::ZERO } } else { MarginPadding { left: MARGIN, right: MARGIN, ..MarginPadding::ZERO } });
        tree.set_masking(bar, true);
        let bar_box = fill_box(tree, bar);
        // ScrollContainer: Scrollbar.Hide(); ScrollbarAnchor = Vertical ? TopRight : BottomLeft
        tree.set_alpha(bar, 0.0);
        let anchor = if horizontal { Anchor::BOTTOM_LEFT } else { Anchor::TOP_RIGHT };
        tree.set_anchor(bar, anchor);
        tree.set_origin(bar, anchor);
        // `load`: Colour = defaultColour = colours.Gray8
        let gray8 = gray_byte(0x88);
        tree.set_colour(bar, col(gray8));

        let inbox: Rc<RefCell<Vec<ScrollCmd>>> = Rc::default();
        if horizontal {
            // ScrollContainer.OnScroll: the container takes every scroll event over it while it has children
            let sink = inbox.clone();
            tree.set_input(root, InputProps { handle_positional_input: true, ..InputProps::DEFAULT });
            input.set_handler(
                root,
                Box::new(move |tree, _ctx, e| match e.kind {
                    EventKind::Scroll { delta, precise } => {
                        let alive = tree.node(e.target).children.first().is_some_and(|c| !tree.node(*c).alive.is_empty());
                        if !alive {
                            return false;
                        }
                        let d = if delta.x != 0.0 { delta.x } else { delta.y };
                        sink.borrow_mut().push(ScrollCmd::Wheel { delta: d, precise });
                        true
                    }
                    _ => false,
                }),
            );
        }
        Scroll {
            root,
            content,
            scrollbar: bar,
            bar_box,
            horizontal,
            current: 0.0,
            target: 0.0,
            distance_decay: 0.0,
            scrollbar_visible: true,
            scrollbar_valid: false,
            last_available: -1.0,
            last_displayable: -1.0,
            inbox,
            bar_colour: gray8,
        }
    }

    fn dim(&self, v: Vec2) -> f32 {
        if self.horizontal {
            v.x
        } else {
            v.y
        }
    }

    /// `ScrollContainer.AvailableContent`
    pub fn available_content(&self, tree: &Tree) -> f32 {
        self.dim(tree.draw_size(self.content))
    }

    /// `ScrollContainer.DisplayableContent` (`ChildSize[ScrollDim]`)
    pub fn displayable_content(&self, tree: &Tree) -> f32 {
        self.dim(tree.child_size(self.root))
    }

    /// `ScrollContainer.ScrollableExtent`
    pub fn scrollable_extent(&self, tree: &Tree) -> f64 {
        ((self.available_content(tree) - self.displayable_content(tree)) as f64).max(0.0)
    }

    fn clamp(&self, tree: &Tree, position: f64, extension: f64) -> f64 {
        position.min(self.scrollable_extent(tree) + extension).max(-extension)
    }

    /// `ScrollContainer.IsScrolledToStart(lenience)`
    pub fn is_scrolled_to_start(&self, lenience: f64) -> bool {
        // Precision.AlmostBigger(0, Target, lenience)
        0.0 > self.target || almost_eq(0.0, self.target, lenience)
    }

    /// `ScrollContainer.IsScrolledToEnd(lenience)`
    pub fn is_scrolled_to_end(&self, tree: &Tree, lenience: f64) -> bool {
        let extent = self.scrollable_extent(tree);
        self.target > extent || almost_eq(self.target, extent, lenience)
    }

    /// `ScrollContainer.ScrollbarVisible`
    pub fn set_scrollbar_visible(&mut self, v: bool) {
        self.scrollbar_visible = v;
        self.scrollbar_valid = false;
    }

    /// `ScrollContainer.ScrollTo(value, animated)`
    pub fn scroll_to(&mut self, tree: &Tree, value: f64, animated: bool) {
        self.scroll_to_decay(tree, value, animated, DISTANCE_DECAY_JUMP);
    }

    fn scroll_to_decay(&mut self, tree: &Tree, value: f64, animated: bool, decay: f64) {
        self.target = self.clamp(tree, value, CLAMP_EXTENSION);
        if animated {
            self.distance_decay = decay;
        } else {
            self.current = self.target;
        }
    }

    /// `UpdateAfterChildren` of the container: the scroll commands of the frame's input, the animation toward `Target`, the scrollbar.
    pub fn update_after_children(&mut self, tree: &mut Tree, elapsed: f64) {
        let cmds: Vec<ScrollCmd> = self.inbox.borrow_mut().drain(..).collect();
        for c in cmds {
            match c {
                ScrollCmd::Wheel { delta, precise } => {
                    let v = self.target + (SCROLL_DISTANCE * -delta) as f64;
                    self.scroll_to_decay(tree, v, true, if precise { 0.05 } else { DISTANCE_DECAY_SCROLL });
                }
            }
        }
        let available = self.available_content(tree);
        let displayable = self.displayable_content(tree);
        // updateSize
        if self.last_available != available || self.last_displayable != displayable {
            self.last_available = available;
            self.last_displayable = displayable;
            self.scrollbar_valid = false;
        }
        self.update_position(tree, elapsed);

        if !self.scrollbar_valid {
            let size = if self.horizontal { tree.draw_size(self.root).x } else { tree.draw_size(self.root).y };
            if size > 0.0 {
                let min = (SCROLL_BAR_WIDTH * 3.0 / size).min(1.0);
                let v = (if available > 0.0 { displayable / available } else { 0.0 }).clamp(min, 1.0);
                let s = if self.horizontal { v2(v, SCROLL_BAR_WIDTH) } else { v2(SCROLL_BAR_WIDTH, v) };
                tree.apply_op(self.scrollbar, Op::ResizeTo { size: s, duration: 200.0, easing: Easing::OutQuint });
            }
            let visible = self.scrollbar_visible && available > displayable + 1.0;
            tree.apply_op(self.scrollbar, Op::FadeTo { alpha: if visible { 1.0 } else { 0.0 }, duration: 200.0, easing: Easing::None });
            self.scrollbar_valid = true;
        }
        let pos = self.to_scrollbar_position(tree, self.current) as f32;
        if self.horizontal {
            tree.set_x(self.scrollbar, pos);
        } else {
            tree.set_y(self.scrollbar, pos);
        }
        // ApplyCurrentToContent
        let extent = self.scrollable_extent(tree);
        let ra = tree.relative_anchor_position(self.content);
        if self.horizontal {
            tree.set_x(self.content, (-self.current + extent * ra.x as f64) as f32);
        } else {
            tree.set_y(self.content, (-self.current + extent * ra.y as f64) as f32);
        }
    }

    fn update_position(&mut self, tree: &Tree, elapsed: f64) {
        let mut local_decay = self.distance_decay;
        let extent = self.scrollable_extent(tree);
        // (not dragging) a position out of bounds is pulled back
        if self.current != self.clamp(tree, self.current, 0.0) && self.target != self.clamp(tree, self.target, -0.01) {
            self.target = self.clamp(tree, self.target, CLAMP_EXTENSION);
            if (self.current < self.target && self.target < 0.0) || (self.current > self.target && self.target > extent) {
                local_decay = DISTANCE_DECAY_CLAMPING * 2.0;
            }
            self.target = lerp(self.clamp(tree, self.target, 0.0), self.target, (-DISTANCE_DECAY_CLAMPING * elapsed).exp());
            let clamped = self.clamp(tree, self.target, 0.0);
            if almost_eq(clamped, self.target, DOUBLE_EPSILON) {
                self.target = clamped;
            }
        }
        self.current = lerp(self.target, self.current, (-local_decay * elapsed).exp());
        if almost_eq(self.current, self.target, DOUBLE_EPSILON) {
            self.current = self.target;
        }
    }

    fn to_scrollbar_position(&self, tree: &Tree, scroll_position: f64) -> f64 {
        let extent = self.scrollable_extent(tree);
        if almost_eq(0.0, extent, DOUBLE_EPSILON) {
            return 0.0;
        }
        let bar = self.dim(tree.draw_size(self.scrollbar)) as f64;
        let movement = (self.displayable_content(tree) as f64 - bar).max(0.0);
        movement * (scroll_position / extent)
    }

    /// `OffsetScrollPosition`
    pub fn offset_scroll_position(&mut self, offset: f64) {
        self.target += offset;
        self.current += offset;
    }
}
