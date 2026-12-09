//! Dragging the shared scroll container (`results::scroll::Scroll`, used by the settings panel, the mod select, the results screen and the
//! beatmap listing): the content follows the pointer, a release while moving flicks on, a drag is no click, a tap still is, and the
//! scrollbar can be dragged. The numbers behind them are `scroll_drag`'s unit tests (framework `ScrollContainer.OnDrag*`).

use osu_lazer::results::scroll::{Scroll, ScrollCmd};
use osu_ui::*;
use std::cell::Cell;
use std::rc::Rc;

struct Rig {
    tree: Tree,
    input: InputManager,
    scroll: Scroll,
    clicks: Rc<Cell<u32>>,
    t: f64,
    mouse: Vec2,
}

fn rig(parent_horizontal: Option<bool>) -> Rig {
    let mut tree = Tree::new();
    let root = tree.root();
    tree.set_size(root, v2(800.0, 600.0));
    let mut input = InputManager::new();
    let scroll = Scroll::new(&mut tree, &mut input, root, "OsuScrollContainer", false);
    tree.set_size(scroll.root, v2(400.0, 300.0));
    scroll.handle.set_parent(parent_horizontal);
    // 1500 tall content with a clickable row at the top
    let rows = tree.add(scroll.content, Kind::Container);
    tree.set_size(rows, v2(400.0, 1500.0));
    let row = tree.add(rows, Kind::Container);
    tree.set_size(row, v2(400.0, 100.0));
    tree.set_input(row, InputProps { handle_positional_input: true, ..InputProps::DEFAULT });
    let clicks = Rc::new(Cell::new(0));
    let c = clicks.clone();
    input.set_handler(
        row,
        Box::new(move |_, _, e| {
            if matches!(e.kind, EventKind::Click { .. }) {
                c.set(c.get() + 1);
                return true;
            }
            false
        }),
    );
    let mut r = Rig { tree, input, scroll, clicks, t: 0.0, mouse: v2(0.0, 0.0) };
    r.step(&[]);
    r.step(&[]);
    r
}

impl Rig {
    fn step(&mut self, inputs: &[Input]) {
        self.t += 4.0;
        self.tree.set_clock_time(ClockId(0), self.t);
        self.input.update(&mut self.tree, self.t, inputs);
        self.tree.update();
        self.scroll.update_after_children(&mut self.tree, 4.0);
        self.tree.update();
    }

    fn move_to(&mut self, x: f32, y: f32) {
        self.mouse = v2(x, y);
        self.step(&[Input::MouseMove(self.mouse)]);
    }

    fn press(&mut self) {
        self.step(&[Input::MouseButton(MouseButton::Left, true)]);
    }

    fn release(&mut self) {
        self.step(&[Input::MouseButton(MouseButton::Left, false)]);
    }

    fn idle(&mut self, ms: f64) {
        for _ in 0..(ms / 4.0) as usize {
            self.step(&[]);
        }
    }
}

#[test]
fn dragging_the_content_scrolls_it_and_a_drag_is_no_click() {
    let mut r = rig(None);
    r.move_to(100.0, 50.0);
    r.press();
    for y in [40.0, 20.0, 5.0] {
        r.move_to(100.0, y);
    }
    // the content went up with the pointer: the scroll position is the distance moved since the drag began (the first 10 px, up to the
    // click distance, are the press's: the drag starts on the move that passes it and takes that move's own delta, 40 -> 20, then 20 -> 5)
    assert!((r.scroll.current - 35.0).abs() < 1e-6, "{}", r.scroll.current);
    r.release();
    assert_eq!(r.clicks.get(), 0, "a drag past the click distance is no click");
    // the release was not at rest: the list flicks on
    let at_release = r.scroll.current;
    r.idle(200.0);
    assert!(r.scroll.current > at_release + 1.0, "{} after {at_release}", r.scroll.current);
}

#[test]
fn a_tap_is_still_a_click() {
    let mut r = rig(None);
    r.move_to(100.0, 50.0);
    r.press();
    r.move_to(103.0, 52.0);
    r.release();
    assert_eq!(r.clicks.get(), 1);
    assert_eq!(r.scroll.current, 0.0);
}

#[test]
fn a_drag_mostly_sideways_in_a_horizontal_parent_is_the_parents() {
    let mut r = rig(Some(true));
    r.move_to(100.0, 50.0);
    r.press();
    // 30 px right and 12 px up: mostly horizontal, the vertical list in a horizontal parent refuses
    r.move_to(130.0, 38.0);
    r.move_to(160.0, 26.0);
    assert_eq!(r.scroll.current, 0.0);
    r.release();
}

#[test]
fn the_scrollbar_can_be_dragged() {
    let mut r = rig(None);
    r.idle(400.0);
    // the bar is visible (1500 of content in 300) and sits at the right edge, 3 px in
    let bar = r.tree.screen_space_draw_quad(r.scroll.scrollbar);
    let x = (bar.tl.x + bar.br.x) / 2.0;
    let y = bar.tl.y + 5.0;
    r.move_to(x, y);
    r.press();
    // the press itself puts the content where the bar is: no change
    assert_eq!(r.scroll.current, 0.0);
    // the drag starts on the move past the click distance, and measures from where the pointer is then (`dragOffset`)
    r.move_to(x, y + 20.0);
    assert_eq!(r.scroll.current, 0.0);
    r.move_to(x, y + 50.0);
    // the bar goes 30 px down: ScrollbarMovementExtent = 300 - bar height, the content by extent / movement
    let bar_h = r.tree.draw_size(r.scroll.scrollbar).y as f64;
    let expected = 1200.0 * (30.0 / (300.0 - bar_h));
    assert!((r.scroll.current - expected).abs() < 1.0, "{} vs {expected}", r.scroll.current);
    r.release();
    assert_eq!(r.clicks.get(), 0);
}

/// framework: `ScrollbarContainer.OnDragStart` measures `dragOffset` in the parent's space
/// (`e.MousePosition` is in the target's parent space, `Position` is in the parent's space too), so grabbing the
/// thumb halfway down the track and dragging must move the thumb by exactly the pointer's movement, with no slip
/// at the grab or while it travels.
#[test]
fn dragging_the_scrollbar_from_the_middle_does_not_slip() {
    let mut r = rig(None);
    r.idle(400.0);
    // put the content (and the thumb) in the middle: a scrollbar position of 120 px of the 240 px of movement
    r.scroll.handle.push(ScrollCmd::Scrollbar { value: 120.0 });
    r.idle(400.0);
    assert!((r.scroll.current - 600.0).abs() < 1.0, "{}", r.scroll.current);
    let bar = r.tree.screen_space_draw_quad(r.scroll.scrollbar);
    let x = (bar.tl.x + bar.br.x) / 2.0;
    let y = bar.tl.y + 10.0;
    r.move_to(x, y);
    r.press();
    assert!((r.scroll.current - 600.0).abs() < 1.0, "the press does not move it: {}", r.scroll.current);
    // past the click distance the drag starts; it must not slip there either
    r.move_to(x, y + 20.0);
    assert!((r.scroll.current - 600.0).abs() < 1.0, "no slip when the drag starts: {}", r.scroll.current);
    for dy in [35.0, 50.0, 65.0, 80.0] {
        r.move_to(x, y + dy);
    }
    // 60 px of pointer movement past the drag start: the thumb follows by the same 60 px
    let bar_h = r.tree.draw_size(r.scroll.scrollbar).y as f64;
    let expected = 600.0 + 1200.0 * (60.0 / (300.0 - bar_h));
    assert!((r.scroll.current - expected).abs() < 1.0, "{} vs {expected}", r.scroll.current);
    r.release();
    assert_eq!(r.clicks.get(), 0);
}
