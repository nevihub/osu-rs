//! Small pieces the HUD classes share: node builders, `UprightAspectMaintainingContainer`, `SizePreservingSpriteText`, the value
//! behind a `RollingCounter`, number formats.
//!
//! lazer: osu.Game/Graphics/Containers/UprightAspectMaintainingContainer.cs, osu.Game/Graphics/Sprites/SizePreservingSpriteText.cs,
//! osu.Game/Graphics/UserInterface/RollingCounter.cs

use crate::colour::color4_bytes;
use crate::text::init_osu_sprite_text;
use osu_ui::*;
pub use super::textures::Icon;

/// A `Container` or `CompositeDrawable` subclass of lazer: a container node with the class name.
pub fn composite(tree: &mut Tree, parent: NodeId, type_name: &'static str) -> NodeId {
    let n = tree.add(parent, Kind::Container);
    tree.set_type_name(n, type_name);
    n
}

/// A plain `Box`.
pub fn box_node(tree: &mut Tree, parent: NodeId) -> NodeId {
    tree.add(parent, Kind::Box)
}

/// `new OsuSpriteText { Text = text, Font = font }`.
pub fn osu_text(tree: &mut Tree, parent: NodeId, text: &str, font: FontUsage) -> NodeId {
    let t = tree.add(parent, Kind::Text);
    init_osu_sprite_text(tree, t);
    tree.set_font(t, font);
    tree.set_text(t, text);
    t
}

/// A node with `RelativeSizeAxes = Both` (`Size` stays 1: the framework's default for the axes).
pub fn fill_parent(tree: &mut Tree, n: NodeId) {
    tree.set_relative_size_axes(n, Axes::BOTH);
}

/// `Color4Extensions.FromHex(@"99ddff")` etc.
pub fn hex(s: &str) -> Color4 {
    crate::colour::from_hex(s)
}

pub fn col(c: Color4) -> ColourInfo {
    ColourInfo::from_color4(c)
}

/// framework: `Circle` (a `CircularContainer` holding a relative `Box`). `CornerRadius = min(DrawSize) / 2` is written by
/// [`update_circulars`] for every node `circulars` lists. Size it after this returns.
pub fn circle(tree: &mut Tree, parent: NodeId, circulars: &mut Vec<NodeId>) -> NodeId {
    let c = tree.add(parent, Kind::Container);
    tree.set_type_name(c, "Circle");
    tree.set_masking(c, true);
    let b = tree.add(c, Kind::Box);
    tree.set_relative_size_axes(b, Axes::BOTH);
    circulars.push(c);
    c
}

/// framework: CircularContainer.Update
pub fn update_circulars(tree: &mut Tree, circulars: &[NodeId]) {
    for &c in circulars {
        let ds = tree.draw_size(c);
        tree.set_corner_radius(c, ds.x.min(ds.y) / 2.0);
    }
}

/// framework: `SpriteIcon` (a drawable with a glyph of an icon font; `size` is its `Size`). The glyph comes from the icon store the
/// host loaded (`HudTextures::icons`); without one the node has the icon's place and size and draws nothing.
pub fn sprite_icon(tree: &mut Tree, parent: NodeId, size: f32, icon: super::textures::Icon) -> NodeId {
    let n = osu_ui::icons::add_sprite_icon(tree, parent, super::textures::icon(icon));
    tree.set_size(n, v2(size, size));
    n
}

/// `OsuColour.ForHitResult`
pub fn colour_for_hit_result(result: osu_judge::HitResult) -> Color4 {
    use osu_judge::HitResult::*;
    match result {
        IgnoreMiss | SmallTickMiss => rgba(128, 128, 128, 255),
        Miss | LargeTickMiss | ComboBreak => hex("ed1121"),
        Meh => hex("ffcc22"),
        Ok => hex("88b300"),
        Good => hex("b3d944"),
        SmallTickHit | LargeTickHit | SliderTailHit | Great => hex("66ccff"),
        _ => hex("99eeff"),
    }
}

/// `Color4Extensions.Darken(color, amount)`: `rgb / (1 + amount)`
pub fn darken(c: Color4, amount: f32) -> Color4 {
    let d = amount + 1.0;
    Color4::new(c.r / d, c.g / d, c.b / d, c.a)
}

/// `OsuColour.Gray(float)`
pub fn gray(a: f32) -> Color4 {
    Color4::new(a, a, a, 1.0)
}

pub fn rgba(r: u8, g: u8, b: u8, a: u8) -> Color4 {
    color4_bytes(r, g, b, a)
}

/// `Colour4.Opacity(a)`
pub fn with_alpha(c: Color4, a: f32) -> Color4 {
    Color4::new(c.r, c.g, c.b, a)
}

/// `ScaleMode` of `UprightAspectMaintainingContainer`.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum ScaleMode {
    NoScaling,
    Vertical,
    Horizontal,
}

/// The `UprightAspectMaintainingContainer`s of a HUD: each reverts its parent's rotation, shear and (some of) its scale.
/// lazer runs `keepUprightAndUnstretched` in `Update` when the parent's draw info changed; here every container recomputes each frame
/// from the parent's cached draw info (the work is a 2x2 inverse each).
#[derive(Default)]
pub struct Uprights {
    list: Vec<(NodeId, ScaleMode, f32, Option<Matrix3>)>,
}

impl Uprights {
    /// `new UprightAspectMaintainingContainer { Scaling = scaling, ScalingFactor = factor }` (auto size and anchors are the caller's).
    pub fn add(&mut self, tree: &mut Tree, parent: NodeId, scaling: ScaleMode, factor: f32) -> NodeId {
        let n = composite(tree, parent, "UprightAspectMaintainingContainer");
        self.list.push((n, scaling, factor, None));
        n
    }

    /// Recomputes every container (after the frame's transforms and layout); returns whether anything changed.
    pub fn update(&mut self, tree: &mut Tree) -> bool {
        let mut changed = false;
        for &mut (n, scaling, factor, ref mut last) in &mut self.list {
            let Some(parent) = tree.node(n).parent else { continue };
            let di = tree.draw_info(parent);
            if *last == Some(di.matrix) {
                continue;
            }
            *last = Some(di.matrix);
            changed |= keep_upright_and_unstretched(tree, n, &di, scaling, factor);
        }
        changed
    }
}

/// lazer: UprightAspectMaintainingContainer.keepUprightAndUnstretched
fn keep_upright_and_unstretched(tree: &mut Tree, n: NodeId, parent: &DrawInfo, scaling: ScaleMode, factor: f32) -> bool {
    // the translation row does not enter the 2x2 part of the inverse
    let r = parent.inverse.r;
    let angle = r[0][1].atan2(r[0][0]);
    let rotation = angle.to_degrees();
    // reversedParent *= Matrix3.CreateRotationZ(-angle): only M21 / M22 / M11 are read afterwards
    let (s, c) = (-angle).sin_cos();
    // osuTK CreateRotationZ(angle): M11 = cos, M12 = sin, M21 = -sin, M22 = cos; row-vector convention: (A * R).M11 = A.M11*R.M11 + A.M12*R.M21 ...
    let (r11, r12, r21, r22) = (c, s, -s, c);
    let m11 = r[0][0] * r11 + r[0][1] * r21;
    let m21 = r[1][0] * r11 + r[1][1] * r21;
    let m22 = r[1][0] * r12 + r[1][1] * r22;
    let alpha = m21 / m22;
    let shear = v2(-alpha, 0.0);
    let (sx, sy) = (m11, m22);
    let ps = parent.matrix.extract_scale();
    let mut used = 1.0f32;
    match scaling {
        ScaleMode::Horizontal => used = ps[0],
        ScaleMode::Vertical => used = ps[1],
        ScaleMode::NoScaling => {}
    }
    if scaling != ScaleMode::NoScaling {
        if factor < 1.0 {
            used = 1.0 + (used - 1.0) * factor;
        }
        if factor > 1.0 {
            used = if used < 1.0 { used * (1.0 / factor) } else { used * factor };
        }
    }
    let scale = v2(sx * used, sy * used);
    let node = tree.node(n);
    let changed = node.rotation != rotation || node.shear != shear || node.scale != scale;
    if changed {
        tree.set_rotation(n, rotation);
        tree.set_shear(n, shear);
        tree.set_scale(n, scale);
    }
    changed
}

/// `SizePreservingSpriteText`: a composite sized by the largest its centred `OsuSpriteText` has been.
pub struct SizePreservingText {
    pub node: NodeId,
    pub text: NodeId,
    max: Vec2,
}

impl SizePreservingText {
    pub fn add(tree: &mut Tree, parent: NodeId) -> SizePreservingText {
        let node = composite(tree, parent, "SizePreservingSpriteText");
        let text = tree.add(node, Kind::Text);
        init_osu_sprite_text(tree, text);
        tree.set_origin(text, Anchor::CENTRE);
        tree.set_anchor(text, Anchor::CENTRE);
        SizePreservingText { node, text, max: Vec2::ZERO }
    }

    pub fn set_text(&self, tree: &mut Tree, s: &str) {
        tree.set_text(self.text, s);
    }

    pub fn set_text_fmt(&self, tree: &mut Tree, args: std::fmt::Arguments<'_>) {
        tree.set_text_fmt(self.text, args);
    }

    /// `Update`: `Width = max(max, text.Width)`, same for the height (reads the text's size, so the layout of text comes first).
    /// Returns whether the node's size changed.
    pub fn update(&mut self, tree: &mut Tree) -> bool {
        tree.flush_text();
        let size = tree.node(self.text).size;
        let next = v2(self.max.x.max(size.x), self.max.y.max(size.y));
        if next == self.max {
            return false;
        }
        self.max = next;
        tree.set_size(self.node, self.max);
        true
    }
}

/// The part of `RollingCounter<T>` that is not drawing: `DisplayedCount` follows `Current` with
/// `TransformTo(nameof(DisplayedCount), newValue, duration, easing)`. A new target starts from what is displayed at that moment.
#[derive(Clone, Debug)]
pub struct Rolling {
    pub integer: bool,
    from: f64,
    to: f64,
    start: f64,
    end: f64,
    easing: Easing,
    /// `Current.Value` as last seen.
    pub current: f64,
    shown: f64,
}

impl Rolling {
    pub fn new(initial: f64, integer: bool) -> Rolling {
        Rolling { integer, from: initial, to: initial, start: 0.0, end: 0.0, easing: Easing::None, current: initial, shown: initial }
    }

    /// `Interpolation.ValueAt(time, from, to, start, end, easing)` for `double` / `long` / `int` (rounded to the nearest, ties to even
    /// as `Math.Round`).
    fn value_at(&self, time: f64) -> f64 {
        let v = if self.from == self.to {
            self.from
        } else {
            let current = time - self.start;
            let duration = self.end - self.start;
            // lazer: Transformable.UpdateTransforms applies a transform only from its start time on, so a counter whose roll is delayed
            // (the results panel's `BeginDelayedSequence`) keeps showing what it showed until then
            if time < self.start || current == 0.0 {
                self.from
            } else if duration == 0.0 || time >= self.end {
                self.to
            } else {
                self.from + self.easing.apply(current / duration) * (self.to - self.from)
            }
        };
        if self.integer { round_half_even(v) } else { v }
    }

    /// `Current.Value = value` seen at `now` by a counter whose clock read `start` when the processor changed it: `TransformCount(DisplayedCount, new)`.
    /// The transform starts at `start` and reads its start value (what is displayed) at `now`, its first application.
    pub fn set_current(&mut self, start: f64, now: f64, value: f64, duration: f64, easing: Easing) {
        if value == self.current {
            return;
        }
        self.current = value;
        let shown = self.value_at(now);
        self.from = shown;
        self.to = value;
        self.start = start;
        self.end = start + duration;
        self.easing = easing;
    }

    /// `DisplayedCount` at `now`.
    pub fn displayed(&mut self, now: f64) -> f64 {
        self.shown = self.value_at(now);
        self.shown
    }

    /// `FinishTransforms` + `DisplayedCount = Current`
    pub fn finish(&mut self) {
        self.from = self.current;
        self.to = self.current;
        self.shown = self.current;
    }
}

/// `Math.Round(double)`: ties to even.
pub fn round_half_even(v: f64) -> f64 {
    let r = v.round();
    if (v - v.trunc()).abs() == 0.5 && r % 2.0 != 0.0 { r - v.signum() } else { r }
}

/// `long.ToString("#,0")` (invariant culture).
pub fn thousands(v: i64) -> String {
    Thousands(v).to_string()
}

/// `long.ToString("#,0")`, formatted without an allocation of its own (`format_args!("{}", Thousands(n))`).
pub struct Thousands(pub i64);

impl std::fmt::Display for Thousands {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        if self.0 < 0 {
            f.write_str("-")?;
        }
        let mut n = self.0.unsigned_abs();
        // up to 7 groups of 3 digits
        let mut groups = [0u16; 7];
        let mut count = 0;
        loop {
            groups[count] = (n % 1000) as u16;
            count += 1;
            n /= 1000;
            if n == 0 {
                break;
            }
        }
        write!(f, "{}", groups[count - 1])?;
        for g in groups[..count - 1].iter().rev() {
            write!(f, ",{g:03}")?;
        }
        Ok(())
    }
}

/// lazer: osu-framework Interpolation.Damp / DampContinuously (`Lerp(start, final, 1 - Math.Pow(0.5, elapsed / halfTime))`)
pub fn damp_continuously(current: f64, target: f64, half_time: f64, elapsed: f64) -> f64 {
    let amount = 1.0 - 0.5f64.powf(elapsed / half_time);
    current + (target - current) * amount
}

/// `Transformable.TransformTo(member, value, duration, easing)` on a plain field, applied once per frame (a later call replaces the
/// earlier from its own start).
///
/// `start` reads the start value at creation. `start_deferred` is lazer's `TransformBindableTo` on a bindable
/// (framework `TargetGroupingTransformTracker`): the new transform is queued behind the running one, and its start value
/// is read at its first application - after the running transform has applied this frame's value - not at creation. When
/// the running transform is about to end, that read gives its end value where the creation-time read gives a value a
/// fraction short of it (measured: the Argon health bar's initial fill, ahead by that fraction at every later step).
#[derive(Clone, Copy, Debug)]
pub struct ScalarTween {
    from: f64,
    to: f64,
    start: f64,
    end: f64,
    easing: Easing,
    active: bool,
    /// A queued `start_deferred` transform (start, end, to, easing) waiting for its first application.
    deferred: Option<(f64, f64, f64, Easing)>,
}

impl Default for ScalarTween {
    fn default() -> Self {
        ScalarTween { from: 0.0, to: 0.0, start: 0.0, end: 0.0, easing: Easing::None, active: false, deferred: None }
    }
}

impl ScalarTween {
    /// `TransformTo(field, to, duration, easing)` at `now` starting from `current`.
    pub fn start(&mut self, now: f64, current: f64, to: f64, duration: f64, easing: Easing) {
        *self = ScalarTween { from: current, to, start: now, end: now + duration, easing, active: true, deferred: None };
    }

    /// `TransformBindableTo(bindable, to, duration, easing)` at `now`: queued behind a running transform, its start value
    /// read at its first application (see the type doc). `current` is the field's value now, used only when nothing is
    /// running (the field cannot move before the first application then).
    pub fn start_deferred(&mut self, now: f64, current: f64, to: f64, duration: f64, easing: Easing) {
        if self.active {
            self.deferred = Some((now, now + duration, to, easing));
        } else {
            self.start(now, current, to, duration, easing);
        }
    }

    fn value_at(&self, now: f64) -> f64 {
        if now >= self.end {
            return self.to;
        }
        let t = if self.end > self.start { (now - self.start) / (self.end - self.start) } else { 1.0 };
        self.from + self.easing.apply(t) * (self.to - self.from)
    }

    /// The field's value this frame; `None` once the transform is over (the field keeps the end value). A queued
    /// deferred transform is promoted at this call: its start value is this frame's value of the transform it replaces,
    /// applied in the same frame (the tracker's order).
    pub fn value(&mut self, now: f64) -> Option<f64> {
        if !self.active {
            return None;
        }
        if let Some((start, end, to, easing)) = self.deferred.take() {
            let from = self.value_at(now);
            *self = ScalarTween { from, to, start, end, easing, active: true, deferred: None };
            return Some(self.value_at(now));
        }
        if now >= self.end {
            self.active = false;
            return Some(self.to);
        }
        Some(self.value_at(now))
    }

    /// `FinishTransforms`: the end value, when a transform is running (a queued deferred transform plays out too, so
    /// its end value is the latest one).
    pub fn finish(&mut self) -> Option<f64> {
        if let Some((_, _, to, _)) = self.deferred.take() {
            self.active = false;
            Some(to)
        } else if self.active {
            self.active = false;
            Some(self.to)
        } else {
            None
        }
    }
}

/// A colour field moved by `TransformTo(...).Then().TransformTo(...)`: segments run one after another; `set` replaces what is queued.
#[derive(Clone, Debug)]
pub struct ColourAnim {
    pub value: Color4,
    segs: Vec<(f64, f64, Color4, Easing)>,
    from: Option<Color4>,
}

impl ColourAnim {
    pub fn new(value: Color4) -> ColourAnim {
        ColourAnim { value, segs: Vec::new(), from: None }
    }

    /// Replaces the queue by `TransformTo(to, duration, easing)` at `now` (duration 0: the value jumps at `now`).
    pub fn set(&mut self, now: f64, to: Color4, duration: f64, easing: Easing) {
        self.segs.clear();
        self.from = None;
        self.segs.push((now, now + duration, to, easing));
    }

    /// `.Then().TransformTo(...)`: starts when the last queued segment ends.
    pub fn then(&mut self, to: Color4, duration: f64, easing: Easing) {
        let start = self.segs.last().map_or(0.0, |s| s.1);
        self.segs.push((start, start + duration, to, easing));
    }

    /// Moves the value to this frame's time.
    pub fn update(&mut self, now: f64) {
        while let Some(&(start, end, to, easing)) = self.segs.first() {
            if now < start {
                break;
            }
            let from = *self.from.get_or_insert(self.value);
            if now >= end {
                self.value = to;
                self.segs.remove(0);
                self.from = None;
                continue;
            }
            let k = easing.apply((now - start) / (end - start)) as f32;
            self.value = Color4::new(from.r + (to.r - from.r) * k, from.g + (to.g - from.g) * k, from.b + (to.b - from.b) * k, from.a + (to.a - from.a) * k);
            break;
        }
    }
}

/// A field that lazer moves with transforms but `osu-ui` has no member for (`EdgeEffect.Colour` alpha): the transforms run on the
/// alpha of a node in a tree of its own, which gives them the framework's sequence and overlap rules.
pub struct TransformedValue {
    tree: Tree,
    node: NodeId,
    clock: ClockId,
}

impl TransformedValue {
    pub fn new(initial: f32) -> TransformedValue {
        let mut tree = Tree::new();
        let clock = tree.add_clock(0.0);
        let root = tree.root();
        let node = tree.add(root, Kind::Container);
        tree.set_clock(node, Some(clock));
        tree.set_alpha(node, initial);
        TransformedValue { tree, node, clock }
    }

    /// The clock time of this frame (before `transform`s are added, so they start now).
    pub fn set_time(&mut self, now: f64) {
        self.tree.set_clock_time(self.clock, now);
    }

    /// The value at the frame's time (after the transforms of the frame have been added).
    pub fn update(&mut self) -> f32 {
        self.tree.update();
        self.tree.node(self.node).alpha
    }

    pub fn value(&self) -> f32 {
        self.tree.node(self.node).alpha
    }

    /// `TransformTo(value, duration, easing)` followed by `.Delay(hold).TransformTo(then.0, then.1, then.2)`.
    pub fn fade_then(&mut self, to: f32, duration: f64, easing: Easing, hold: f64, then: (f32, f64, Easing)) {
        let s = self.tree.apply_op(self.node, Op::FadeTo { alpha: to, duration, easing });
        let s = self.tree.seq_delay(s, hold);
        self.tree.seq_append_op(s, Op::FadeTo { alpha: then.0, duration: then.1, easing: then.2 });
    }
}

/// `double.FormatAccuracy()`: `accuracy.FloorToDecimalDigits(4).ToString("0.00%")` of a fraction.
// lazer: osu.Game/Utils/FormatUtils.cs FormatAccuracy, FloorToDecimalDigits (floor, so 89.9999 % never shows as 90.00 %; PROVEN by the
// results panel's accuracy counter, whose oracle text reads 3.31 % where rounding says 3.32 %)
pub fn format_accuracy(fraction: f64) -> String {
    Accuracy(fraction).to_string()
}

/// `(sign, whole, hundredths)` of `fraction.FormatAccuracy()`.
pub fn accuracy_parts(fraction: f64) -> (&'static str, i64, i64) {
    // `Math.Floor(value * 10^4) / 10^4`, then "0.00%": the hundredths of a percent are the floored integer
    let scaled = (fraction * 10_000.0).floor();
    let sign = if scaled < 0.0 { "-" } else { "" };
    let n = scaled.abs();
    (sign, (n / 100.0).floor() as i64, (n % 100.0) as i64)
}

/// `double.FormatAccuracy()` without an allocation of its own.
pub struct Accuracy(pub f64);

impl std::fmt::Display for Accuracy {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let (sign, whole, frac) = accuracy_parts(self.0);
        write!(f, "{sign}{whole}.{frac:02}%")
    }
}
