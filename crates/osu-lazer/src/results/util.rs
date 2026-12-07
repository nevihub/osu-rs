//! Node builders and small value helpers the results screen shares.

use crate::hud::util::{box_node, composite, osu_text};
use osu_ui::*;

pub use crate::hud::util::{col, hex};

/// `new Container { RelativeSizeAxes = Both }` of a class.
pub fn fill(tree: &mut Tree, parent: NodeId, type_name: &'static str) -> NodeId {
    let n = composite(tree, parent, type_name);
    tree.set_relative_size_axes(n, Axes::BOTH);
    n
}

/// `new Box { RelativeSizeAxes = Both }` (a box is created with a size of 1, which the relative axes keep as a fraction).
pub fn fill_box(tree: &mut Tree, parent: NodeId) -> NodeId {
    let b = box_node(tree, parent);
    tree.set_relative_size_axes(b, Axes::BOTH);
    tree.set_size(b, v2(1.0, 1.0));
    b
}

pub fn container(tree: &mut Tree, parent: NodeId) -> NodeId {
    tree.add(parent, Kind::Container)
}

pub fn class(tree: &mut Tree, parent: NodeId, type_name: &'static str) -> NodeId {
    composite(tree, parent, type_name)
}

/// `Anchor = a, Origin = a`
pub fn anchor_origin(tree: &mut Tree, n: NodeId, a: Anchor) {
    tree.set_anchor(n, a);
    tree.set_origin(n, a);
}

pub fn centre(tree: &mut Tree, n: NodeId) {
    anchor_origin(tree, n, Anchor::CENTRE);
}

pub fn rel_both(tree: &mut Tree, n: NodeId) {
    tree.set_relative_size_axes(n, Axes::BOTH);
}

/// `new FillFlowContainer { Direction = d, AutoSizeAxes = auto }`
pub fn flow(tree: &mut Tree, parent: NodeId, direction: FillDirection, auto: Axes) -> NodeId {
    let f = tree.add(parent, Kind::FillFlow);
    tree.set_direction(f, direction);
    tree.set_auto_size_axes(f, auto);
    f
}

/// `new OsuSpriteText { Text, Font }`
pub fn text(tree: &mut Tree, parent: NodeId, s: &str, font: FontUsage) -> NodeId {
    osu_text(tree, parent, s, font)
}

/// `OsuFont.Torus.With(size, weight)`
pub fn torus(size: f32, weight: FontWeight) -> FontUsage {
    OsuFont::get_font(Typeface::Torus, size, weight, false, false)
}

/// `OsuFont.GetFont(size: size, weight: weight)` (the default family is Torus)
pub fn default_font(size: f32, weight: FontWeight) -> FontUsage {
    OsuFont::get_font(Typeface::Torus, size, weight, false, false)
}

/// `TruncatingSpriteText`: an `OsuSpriteText` that truncates at `MaxWidth` with an ellipsis.
pub fn truncating_text(tree: &mut Tree, parent: NodeId, s: &str, font: FontUsage, max_width: f32) -> NodeId {
    let t = osu_text(tree, parent, s, font);
    tree.set_type_name(t, "TruncatingSpriteText");
    tree.set_truncate(t, true);
    tree.set_max_width(t, max_width);
    t
}

/// `OsuColour.Gray(v)`: `new Color4(v, v, v, 1)`
pub fn gray(v: f32) -> Color4 {
    Color4::new(v, v, v, 1.0)
}

/// `OsuColour.Gray(byte)`
pub fn gray_byte(v: u8) -> Color4 {
    let f = v as f32 / 255.0;
    Color4::new(f, f, f, 1.0)
}

pub fn with_alpha(c: Color4, a: f32) -> Color4 {
    Color4::new(c.r, c.g, c.b, a)
}

/// A `DrawableSample` (the oracle dumps the sample drawables a component owns).
pub fn drawable_sample(tree: &mut Tree, parent: NodeId, name: &str) -> NodeId {
    let n = composite(tree, parent, "DrawableSample");
    tree.set_name(n, name);
    n
}

/// `new PoolableSkinnableSample(new SampleInfo(name))`: `PoolableSkinnableSample > AudioContainer > Container > DrawableSample`
/// (the two inner containers fill their parent; lazer: osu.Game/Skinning/PoolableSkinnableSample.cs).
pub fn poolable_sample(tree: &mut Tree, parent: NodeId, name: &str) -> NodeId {
    let p = composite(tree, parent, "PoolableSkinnableSample");
    let audio = composite(tree, p, "AudioContainer");
    tree.set_relative_size_axes(audio, Axes::BOTH);
    let inner = composite(tree, audio, "Container");
    tree.set_relative_size_axes(inner, Axes::BOTH);
    drawable_sample(tree, inner, name);
    p
}

/// `long.ToString("N0")` / `ToString("#,0")` (invariant culture)
pub fn thousands(v: i64) -> String {
    crate::hud::util::thousands(v)
}

/// `Interpolation.Lerp(a, b, t)` for doubles
pub fn lerp(a: f64, b: f64, t: f64) -> f64 {
    a + (b - a) * t
}

/// `Precision.AlmostEquals(a, b, acceptableDifference)` for doubles
pub fn almost_eq(a: f64, b: f64, acceptable: f64) -> bool {
    (a - b).abs() <= acceptable
}

/// A `double` member that lazer moves with `TransformTo(member, value, duration, easing)` (`Progress`, a counter's `DisplayedCount`):
/// transforms apply in start order, each takes its start value from what the member holds when it first applies, and the later one
/// wins while it runs. `BeginDelayedSequence(d)` is `start = now + d` at the call.
#[derive(Clone, Debug)]
pub struct Timeline {
    value: f64,
    segs: Vec<Seg>,
}

#[derive(Clone, Copy, Debug)]
struct Seg {
    start: f64,
    end: f64,
    from: Option<f64>,
    to: f64,
    easing: Easing,
}

impl Timeline {
    pub fn new(initial: f64) -> Timeline {
        Timeline { value: initial, segs: Vec::new() }
    }

    pub fn value(&self) -> f64 {
        self.value
    }

    /// `TransformTo(member, to, duration, easing)` with the transform starting at `start`. A transform of the same member that starts at or
    /// after `start` is dropped (`Transformable.AddTransform`).
    pub fn add(&mut self, start: f64, duration: f64, to: f64, easing: Easing) {
        self.segs.retain(|s| s.start < start);
        self.segs.push(Seg { start, end: start + duration, from: None, to, easing });
    }

    /// Applies the transforms at `now` and returns the value.
    pub fn update(&mut self, now: f64) -> f64 {
        let mut i = 0;
        while i < self.segs.len() {
            let s = self.segs[i];
            if now < s.start {
                break;
            }
            if s.from.is_none() {
                // lazer: TargetGroupingTransformTracker.UpdateTransforms: the first time a transform applies, the earlier transforms of the
                // member that are still running are applied up to its start time and removed (PROVEN: the accuracy ring of a play that
                // fails S by misses, whose 70 ms `ProgressTo` ends the 3 s one; oracle `results-px`)
                for j in 0..i {
                    let u = self.segs[j];
                    let from = u.from.unwrap_or(self.value);
                    let t = ((s.start - u.start) / (u.end - u.start)).clamp(0.0, 1.0);
                    self.value = from + u.easing.apply(t) * (u.to - from);
                }
                self.segs.drain(..i);
                i = 0;
            }
            let s = self.segs[i];
            let from = s.from.unwrap_or(self.value);
            self.segs[i].from = Some(from);
            if now >= s.end {
                self.value = s.to;
                self.segs.remove(i);
            } else {
                let t = (now - s.start) / (s.end - s.start);
                self.value = from + s.easing.apply(t) * (s.to - from);
                i += 1;
            }
        }
        self.value
    }

    /// `FinishTransforms`: the member takes the end of every transform (in start order).
    pub fn finish(&mut self) {
        for s in self.segs.drain(..) {
            self.value = s.to;
        }
    }

    pub fn is_idle(&self) -> bool {
        self.segs.is_empty()
    }
}

/// Does `UpdateSubTree` reach the node: it and all its ancestors are present (an `Update` below a hidden node does not run).
pub fn is_updated(tree: &Tree, node: NodeId) -> bool {
    let mut cur = Some(node);
    while let Some(n) = cur {
        if !tree.node(n).is_present() {
            return false;
        }
        cur = tree.node(n).parent;
    }
    true
}
