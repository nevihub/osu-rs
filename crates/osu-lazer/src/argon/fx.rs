//! Short spellings of the framework's `TransformableExtensions` that the ported classes use (`drawable.FadeOut(150, Easing.OutQuint)`).

use osu_ui::transform::SeqId;
use osu_ui::{Color4, ColourInfo, Easing, NodeId, Op, Tree, Vec2};

pub fn fade_to(tree: &mut Tree, n: NodeId, alpha: f32, duration: f64, easing: Easing) -> SeqId {
    tree.apply_op(n, Op::FadeTo { alpha, duration, easing })
}

pub fn fade_out(tree: &mut Tree, n: NodeId, duration: f64, easing: Easing) -> SeqId {
    tree.apply_op(n, Op::FadeOut { duration, easing })
}

pub fn fade_in_from_zero(tree: &mut Tree, n: NodeId, duration: f64, easing: Easing) -> SeqId {
    tree.apply_op(n, Op::FadeInFromZero { duration, easing })
}

pub fn fade_colour(tree: &mut Tree, n: NodeId, colour: ColourInfo, duration: f64, easing: Easing) -> SeqId {
    tree.apply_op(n, Op::FadeColour { colour, duration, easing })
}

pub fn resize_to(tree: &mut Tree, n: NodeId, size: Vec2, duration: f64, easing: Easing) -> SeqId {
    tree.apply_op(n, Op::ResizeTo { size, duration, easing })
}

pub fn scale_to(tree: &mut Tree, n: NodeId, scale: Vec2, duration: f64, easing: Easing) -> SeqId {
    tree.apply_op(n, Op::ScaleTo { scale, duration, easing })
}

/// `new Color4(r, g, b, a)` as a single `ColourInfo`.
pub fn colour(c: Color4) -> ColourInfo {
    ColourInfo::from_color4(c)
}
