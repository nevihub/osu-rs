//! `ArgonKeyCounterDisplay` and `ArgonKeyCounter`: the three key counters (B1, B2, B3) of the osu! ruleset.
//!
//! lazer: osu.Game/Screens/Play/ArgonKeyCounterDisplay.cs, osu.Game/Screens/Play/ArgonKeyCounter.cs,
//! osu.Game/Screens/Play/HUD/{KeyCounterDisplay, KeyCounter, InputTrigger, KeyCounterActionTrigger, InputCountController}.cs
//!
//! The presses come from the feed (`KeyState`): a count that went up and a key that went down or up since the previous frame are the
//! `InputTrigger`'s `Activate` / `Deactivate` of this frame.

use super::counter_text::blue0;
use super::feed::KeyState;
use super::util::*;
use osu_ui::*;

// lazer: ArgonKeyCounter constants
pub const LINE_HEIGHT: f32 = 6.0;
pub const LABEL_FONT_SIZE: f32 = 15.0;
const COUNT_FONT_SIZE: f32 = 21.0;
pub const WIDTH: f32 = 52.5;
pub const HEIGHT: f32 = 45.0;
const INDICATOR_PRESS_OFFSET: f32 = 4.0;

/// The names of the osu! ruleset's triggers: `KeyCounterActionTrigger<OsuAction>` is named `B{action + 1}`.
const TRIGGER_NAMES: [&str; 3] = ["B1", "B2", "B3"];

pub struct KeyCounter {
    pub node: NodeId,
    pub indicator: NodeId,
    pub key_name: NodeId,
    pub count_text: NodeId,
    shown_count: i32,
    active: bool,
    started: bool,
}

pub struct KeyCounterDisplay {
    pub root: NodeId,
    /// `KeyCounterDisplay.Content`
    pub content: NodeId,
    pub flow: NodeId,
    pub counters: Vec<KeyCounter>,
}

impl KeyCounterDisplay {
    /// `new ArgonKeyCounterDisplay()` loaded with the triggers of `InputCountController`; `visible` is `AlwaysVisible || ConfigVisibility` (replay or key overlay).
    pub fn add(tree: &mut Tree, parent: NodeId, uprights: &mut Uprights, circulars: &mut Vec<NodeId>, visible: bool) -> KeyCounterDisplay {
        let root = composite(tree, parent, "ArgonKeyCounterDisplay");
        tree.set_auto_size_axes(root, Axes::BOTH);
        let content = composite(tree, root, "Container");
        tree.set_alpha(content, 0.0);
        tree.set_auto_size_axes(content, Axes::BOTH);
        let flow = tree.add(content, Kind::FillFlow);
        tree.set_direction(flow, FillDirection::Horizontal);
        tree.set_auto_size_axes(flow, Axes::BOTH);
        tree.set_spacing(flow, v2(2.0, 2.0));

        let mut counters = Vec::new();
        for name in TRIGGER_NAMES {
            counters.push(add_counter(tree, flow, uprights, circulars, name));
        }
        // KeyCounterDisplay.UpdateVisibility: `Content.FadeTo(visible ? 1 : 0, 100)`, `Content.AlwaysPresent = visible`
        tree.apply_op(content, Op::FadeTo { alpha: if visible { 1.0 } else { 0.0 }, duration: 100.0, easing: Easing::None });
        tree.set_always_present(content, visible);
        KeyCounterDisplay { root, content, flow, counters }
    }

    /// One frame of `InputTrigger` events and the counters' text.
    pub fn update(&mut self, tree: &mut Tree, keys: &[KeyState; 3]) {
        for (c, k) in self.counters.iter_mut().zip(keys) {
            if !c.started {
                // LoadComplete: `CountPresses.BindValueChanged(..., true)` and `if (Trigger.IsActive) Activate()`
                c.started = true;
                c.shown_count = k.count;
                tree.set_text_fmt(c.count_text, format_args!("{}", Thousands(i64::from(k.count))));
                if k.down {
                    c.activate(tree);
                }
                continue;
            }
            if k.count != c.shown_count {
                c.shown_count = k.count;
                tree.set_text_fmt(c.count_text, format_args!("{}", Thousands(i64::from(k.count))));
            }
            if k.down && !c.active {
                c.activate(tree);
            } else if !k.down && c.active {
                c.deactivate(tree);
            }
        }
    }
}

impl KeyCounter {
    // lazer: ArgonKeyCounter.Activate
    fn activate(&mut self, tree: &mut Tree) {
        self.active = true;
        tree.apply_op(self.key_name, Op::FadeColour { colour: col(Color4::WHITE), duration: 10.0, easing: Easing::OutQuint });
        let s = tree.apply_op(self.indicator, Op::FadeIn { duration: 10.0, easing: Easing::OutQuint });
        let s = tree.seq_append_op(s, Op::MoveToY { y: 0.0, duration: 0.0, easing: Easing::None });
        let s = tree.seq_then(s, 0.0);
        tree.seq_append_op(s, Op::MoveToY { y: INDICATOR_PRESS_OFFSET, duration: 60.0, easing: Easing::OutQuint });
    }

    // lazer: ArgonKeyCounter.Deactivate
    fn deactivate(&mut self, tree: &mut Tree) {
        self.active = false;
        tree.apply_op(self.key_name, Op::FadeColour { colour: col(blue0()), duration: 200.0, easing: Easing::OutQuart });
        let s = tree.apply_op(self.indicator, Op::MoveToY { y: 0.0, duration: 250.0, easing: Easing::OutQuart });
        tree.seq_append_op(s, Op::FadeTo { alpha: 0.5, duration: 250.0, easing: Easing::OutQuart });
    }
}

// lazer: ArgonKeyCounter.load
fn add_counter(tree: &mut Tree, parent: NodeId, uprights: &mut Uprights, circulars: &mut Vec<NodeId>, name: &str) -> KeyCounter {
    let node = composite(tree, parent, "ArgonKeyCounter");
    let indicator = circle(tree, node, circulars);
    tree.set_relative_size_axes(indicator, Axes::X);
    tree.set_height(indicator, LINE_HEIGHT);
    tree.set_alpha(indicator, 0.5);

    let holder = composite(tree, node, "Container");
    let upright = uprights.add(tree, holder, ScaleMode::Vertical, 1.0);
    let key_name = osu_text(tree, upright, name, OsuFont::get_font(Typeface::Torus, LABEL_FONT_SIZE, FontWeight::Bold, false, false));
    tree.set_colour(key_name, col(blue0()));
    let count_text = osu_text(tree, upright, "", OsuFont::get_font(Typeface::Torus, COUNT_FONT_SIZE, FontWeight::Bold, false, false));
    tree.set_anchor(count_text, Anchor::BOTTOM_LEFT);
    tree.set_origin(count_text, Anchor::BOTTOM_LEFT);
    tree.set_anchor(upright, Anchor::CENTRE);
    tree.set_origin(upright, Anchor::CENTRE);
    fill_parent(tree, upright);
    fill_parent(tree, holder);
    tree.set_padding(holder, MarginPadding { top: LINE_HEIGHT + INDICATOR_PRESS_OFFSET, ..MarginPadding::ZERO });
    tree.set_width(node, WIDTH);
    tree.set_height(node, HEIGHT);
    KeyCounter { node, indicator, key_name, count_text, shown_count: 0, active: false, started: false }
}
