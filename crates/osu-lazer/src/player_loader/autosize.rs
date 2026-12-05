//! `CompositeDrawable.AutoSizeDuration` of a vertical flow that is padded and spaced: the height follows the content's through a
//! transform (`AutoSizeResizeTo`), starting at the first update from zero.
//!
//! lazer: osu-framework CompositeDrawable.updateChildrenSizeDependencies, CompositeDrawable.AutoSizeResizeTo
//! (PlayerLoader.disclaimers: `AutoSizeDuration = 250` (a `FillFlowContainer` in `PlayerLoader.load`))
//!
//! shortcut: osu-ui has no `AutoSizeDuration`. This is done on one flow whose height it owns (auto size off): the content height is the
//! children's heights plus the spacing and the padding. Upgrade with osu-ui's support (see the report).

use osu_ui::*;

pub struct AutoSizeTween {
    node: NodeId,
    duration: f64,
    easing: Easing,
    padding: f32,
    spacing: f32,
    from: f32,
    target: f32,
    start: f64,
    pub current: f32,
}

impl AutoSizeTween {
    /// `padding` is the flow's padding top plus bottom, `spacing` its vertical spacing.
    pub fn new(tree: &mut Tree, node: NodeId, duration: f64, easing: Easing, padding: f32, spacing: f32) -> AutoSizeTween {
        tree.set_auto_size_axes(node, Axes::NONE);
        tree.set_height(node, 0.0);
        AutoSizeTween { node, duration, easing, padding, spacing, from: 0.0, target: 0.0, start: 0.0, current: 0.0 }
    }

    pub fn update(&mut self, tree: &mut Tree, now: f64) {
        let kids = tree.node(self.node).children.clone();
        let mut natural = self.padding;
        for (i, c) in kids.iter().enumerate() {
            natural += tree.draw_size(*c).y;
            if i > 0 {
                natural += self.spacing;
            }
        }
        if natural != self.target {
            self.from = self.current;
            self.target = natural;
            self.start = now;
        }
        let f = if self.duration <= 0.0 { 1.0 } else { ((now - self.start) / self.duration).clamp(0.0, 1.0) };
        let v = self.from + (self.target - self.from) * self.easing.apply(f) as f32;
        if v != self.current {
            self.current = v;
            tree.set_height(self.node, v);
        }
    }
}
