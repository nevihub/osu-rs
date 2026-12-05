//! Vectors, rectangles, quads, margins, axes and anchors, and the matrix maths of `DrawInfo`.
//!
//! Everything is `f32` where osu-framework uses `float`, in the same order of operations, so the
//! rounding matches (`Vector3` row arithmetic in `MatrixExtensions`, `DrawInfo.ApplyTransform`).

use std::ops::{Add, BitAnd, BitOr, Div, Mul, Neg, Sub};

/// framework: osu.Framework/Utils/Precision.cs Precision.FLOAT_EPSILON
pub const FLOAT_EPSILON: f32 = 1e-3;

/// framework: osu.Framework/Utils/Precision.cs Precision.AlmostEquals(float, float)
pub fn almost_equals(a: f32, b: f32) -> bool {
    (a - b).abs() <= FLOAT_EPSILON
}

/// framework: osu.Framework/Utils/Precision.cs Precision.AlmostEquals(double, double)
pub fn almost_equals_f64(a: f64, b: f64) -> bool {
    (a - b).abs() <= 1e-7
}

#[derive(Clone, Copy, PartialEq, Debug, Default)]
pub struct Vec2 {
    pub x: f32,
    pub y: f32,
}

pub const fn v2(x: f32, y: f32) -> Vec2 {
    Vec2 { x, y }
}

impl Vec2 {
    pub const ZERO: Vec2 = v2(0.0, 0.0);
    pub const ONE: Vec2 = v2(1.0, 1.0);

    pub const fn splat(v: f32) -> Vec2 {
        v2(v, v)
    }

    pub fn is_finite(self) -> bool {
        self.x.is_finite() && self.y.is_finite()
    }

    pub fn component_max(a: Vec2, b: Vec2) -> Vec2 {
        v2(a.x.max(b.x), a.y.max(b.y))
    }

    /// framework: Vector2Extensions.Distance
    pub fn distance(self, o: Vec2) -> f32 {
        let (dx, dy) = (self.x - o.x, self.y - o.y);
        (dx * dx + dy * dy).sqrt()
    }
}

impl Add for Vec2 {
    type Output = Vec2;
    fn add(self, o: Vec2) -> Vec2 {
        v2(self.x + o.x, self.y + o.y)
    }
}
impl Sub for Vec2 {
    type Output = Vec2;
    fn sub(self, o: Vec2) -> Vec2 {
        v2(self.x - o.x, self.y - o.y)
    }
}
impl Neg for Vec2 {
    type Output = Vec2;
    fn neg(self) -> Vec2 {
        v2(-self.x, -self.y)
    }
}
impl Mul<f32> for Vec2 {
    type Output = Vec2;
    fn mul(self, s: f32) -> Vec2 {
        v2(self.x * s, self.y * s)
    }
}
impl Mul<Vec2> for f32 {
    type Output = Vec2;
    fn mul(self, v: Vec2) -> Vec2 {
        v2(self * v.x, self * v.y)
    }
}
/// Component-wise, as `Vector2 * Vector2`.
impl Mul<Vec2> for Vec2 {
    type Output = Vec2;
    fn mul(self, o: Vec2) -> Vec2 {
        v2(self.x * o.x, self.y * o.y)
    }
}
/// Component-wise, as `Vector2.Divide`.
impl Div<Vec2> for Vec2 {
    type Output = Vec2;
    fn div(self, o: Vec2) -> Vec2 {
        v2(self.x / o.x, self.y / o.y)
    }
}
impl Div<f32> for Vec2 {
    type Output = Vec2;
    fn div(self, s: f32) -> Vec2 {
        v2(self.x / s, self.y / s)
    }
}

/// `[Flags] enum Axes`.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub struct Axes(pub u8);

impl Axes {
    pub const NONE: Axes = Axes(0);
    pub const X: Axes = Axes(1);
    pub const Y: Axes = Axes(2);
    pub const BOTH: Axes = Axes(3);

    pub fn has(self, flag: Axes) -> bool {
        self.0 & flag.0 == flag.0 && flag.0 != 0
    }
    pub fn name(self) -> &'static str {
        match self.0 & 3 {
            0 => "None",
            1 => "X",
            2 => "Y",
            _ => "Both",
        }
    }
    pub fn parse(s: &str) -> Axes {
        match s {
            "None" | "none" => Axes::NONE,
            "X" | "x" => Axes::X,
            "Y" | "y" => Axes::Y,
            "Both" | "both" => Axes::BOTH,
            other => panic!("unknown Axes {other:?}"),
        }
    }
}
impl BitOr for Axes {
    type Output = Axes;
    fn bitor(self, o: Axes) -> Axes {
        Axes(self.0 | o.0)
    }
}
impl BitAnd for Axes {
    type Output = Axes;
    fn bitand(self, o: Axes) -> Axes {
        Axes(self.0 & o.0)
    }
}

/// `[Flags] enum Anchor` (also used for origins).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Anchor(pub u8);

impl Anchor {
    pub const Y0: u8 = 1;
    pub const Y1: u8 = 1 << 1;
    pub const Y2: u8 = 1 << 2;
    pub const X0: u8 = 1 << 3;
    pub const X1: u8 = 1 << 4;
    pub const X2: u8 = 1 << 5;
    pub const TOP_LEFT: Anchor = Anchor(Self::Y0 | Self::X0);
    pub const TOP_CENTRE: Anchor = Anchor(Self::Y0 | Self::X1);
    pub const TOP_RIGHT: Anchor = Anchor(Self::Y0 | Self::X2);
    pub const CENTRE_LEFT: Anchor = Anchor(Self::Y1 | Self::X0);
    pub const CENTRE: Anchor = Anchor(Self::Y1 | Self::X1);
    pub const CENTRE_RIGHT: Anchor = Anchor(Self::Y1 | Self::X2);
    pub const BOTTOM_LEFT: Anchor = Anchor(Self::Y2 | Self::X0);
    pub const BOTTOM_CENTRE: Anchor = Anchor(Self::Y2 | Self::X1);
    pub const BOTTOM_RIGHT: Anchor = Anchor(Self::Y2 | Self::X2);
    pub const CUSTOM: Anchor = Anchor(1 << 6);

    pub fn has(self, bit: u8) -> bool {
        self.0 & bit == bit
    }

    const NAMES: [(&'static str, Anchor); 10] = [
        ("TopLeft", Anchor::TOP_LEFT),
        ("TopCentre", Anchor::TOP_CENTRE),
        ("TopRight", Anchor::TOP_RIGHT),
        ("CentreLeft", Anchor::CENTRE_LEFT),
        ("Centre", Anchor::CENTRE),
        ("CentreRight", Anchor::CENTRE_RIGHT),
        ("BottomLeft", Anchor::BOTTOM_LEFT),
        ("BottomCentre", Anchor::BOTTOM_CENTRE),
        ("BottomRight", Anchor::BOTTOM_RIGHT),
        ("Custom", Anchor::CUSTOM),
    ];

    pub fn name(self) -> &'static str {
        Self::NAMES.iter().find(|(_, a)| *a == self).map(|(n, _)| *n).unwrap_or("?")
    }

    pub fn parse(s: &str) -> Anchor {
        Self::NAMES.iter().find(|(n, _)| *n == s).map(|(_, a)| *a).unwrap_or_else(|| panic!("unknown Anchor {s:?}"))
    }
}

/// `enum FillMode`.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum FillMode {
    #[default]
    Stretch,
    Fill,
    Fit,
}

impl FillMode {
    pub fn name(self) -> &'static str {
        match self {
            FillMode::Stretch => "Stretch",
            FillMode::Fill => "Fill",
            FillMode::Fit => "Fit",
        }
    }
    pub fn parse(s: &str) -> FillMode {
        match s {
            "Stretch" => FillMode::Stretch,
            "Fill" => FillMode::Fill,
            "Fit" => FillMode::Fit,
            other => panic!("unknown FillMode {other:?}"),
        }
    }
}

/// framework: osu.Framework/Graphics/MarginPadding.cs MarginPadding
#[derive(Clone, Copy, PartialEq, Debug, Default)]
pub struct MarginPadding {
    pub top: f32,
    pub left: f32,
    pub bottom: f32,
    pub right: f32,
}

impl MarginPadding {
    pub const ZERO: MarginPadding = MarginPadding { top: 0.0, left: 0.0, bottom: 0.0, right: 0.0 };

    pub const fn all(v: f32) -> MarginPadding {
        MarginPadding { top: v, left: v, bottom: v, right: v }
    }
    pub fn total_horizontal(&self) -> f32 {
        self.left + self.right
    }
    pub fn total_vertical(&self) -> f32 {
        self.top + self.bottom
    }
    pub fn total(&self) -> Vec2 {
        v2(self.total_horizontal(), self.total_vertical())
    }
    pub fn is_finite(&self) -> bool {
        self.top.is_finite() && self.left.is_finite() && self.bottom.is_finite() && self.right.is_finite()
    }
}

impl Neg for MarginPadding {
    type Output = MarginPadding;
    fn neg(self) -> MarginPadding {
        MarginPadding { left: -self.left, top: -self.top, right: -self.right, bottom: -self.bottom }
    }
}

/// framework: osu.Framework/Graphics/Primitives/RectangleF.cs RectangleF
#[derive(Clone, Copy, PartialEq, Debug, Default)]
pub struct RectF {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

impl RectF {
    pub const fn new(x: f32, y: f32, w: f32, h: f32) -> RectF {
        RectF { x, y, w, h }
    }
    pub fn right(&self) -> f32 {
        self.x + self.w
    }
    pub fn bottom(&self) -> f32 {
        self.y + self.h
    }
    pub fn top_left(&self) -> Vec2 {
        v2(self.x, self.y)
    }
    pub fn bottom_right(&self) -> Vec2 {
        v2(self.right(), self.bottom())
    }
    pub fn size(&self) -> Vec2 {
        v2(self.w, self.h)
    }
    /// `RectangleF.Contains(float, float)`
    pub fn contains(&self, p: Vec2) -> bool {
        self.x <= p.x && p.x < self.x + self.w && self.y <= p.y && p.y < self.y + self.h
    }
    pub fn inflate_mp(&self, a: MarginPadding) -> RectF {
        RectF::new(self.x - a.left, self.y - a.top, self.w + a.total_horizontal(), self.h + a.total_vertical())
    }
    pub fn inflate(&self, amount: Vec2) -> RectF {
        self.inflate_mp(MarginPadding { left: amount.x, right: amount.x, top: amount.y, bottom: amount.y })
    }
    pub fn shrink(&self, amount: f32) -> RectF {
        let a = Vec2::splat(amount);
        self.inflate_mp(-MarginPadding { left: a.x, right: a.x, top: a.y, bottom: a.y })
    }
    /// `RectangleF.Intersect(a, b)`
    pub fn intersect(a: RectF, b: RectF) -> RectF {
        let x = a.x.max(b.x);
        let n2 = (a.x + a.w).min(b.x + b.w);
        let y = a.y.max(b.y);
        let n4 = (a.y + a.h).min(b.y + b.h);
        if n2 >= x && n4 >= y { RectF::new(x, y, n2 - x, n4 - y) } else { RectF::default() }
    }
    /// `RectangleF.DistanceExponentiated`
    pub fn distance_exponentiated(&self, p: Vec2, exponent: f32) -> f32 {
        let dx = 0.0f32.max((p.x - self.right()).max(self.x - p.x));
        let dy = 0.0f32.max((p.y - self.bottom()).max(self.y - p.y));
        dx.powf(exponent) + dy.powf(exponent)
    }
}

/// Row-major 3x3 matrix as osuTK `Matrix3` (`Row0..Row2`, row vectors).
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Matrix3 {
    pub r: [[f32; 3]; 3],
}

impl Matrix3 {
    pub const IDENTITY: Matrix3 = Matrix3 { r: [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]] };

    /// framework: osu.Framework/Extensions/MatrixExtensions/MatrixExtensions.cs Vector2Extensions.Transform
    pub fn transform(&self, p: Vec2) -> Vec2 {
        v2(self.r[0][0] * p.x + self.r[1][0] * p.y + self.r[2][0], self.r[0][1] * p.x + self.r[1][1] * p.y + self.r[2][1])
    }

    /// osuTK `Matrix3.ExtractScale`: the lengths of the three row vectors.
    pub fn extract_scale(&self) -> [f32; 3] {
        let len = |r: &[f32; 3]| (r[0] * r[0] + r[1] * r[1] + r[2] * r[2]).sqrt();
        [len(&self.r[0]), len(&self.r[1]), len(&self.r[2])]
    }

    /// osuTK `Matrix3.Mult`: products summed in double, rounded once per element.
    pub fn mul(&self, o: &Matrix3) -> Matrix3 {
        let mut r = [[0.0f32; 3]; 3];
        for (i, row) in r.iter_mut().enumerate() {
            for (j, cell) in row.iter_mut().enumerate() {
                *cell = ((self.r[i][0] as f64 * o.r[0][j] as f64) + (self.r[i][1] as f64 * o.r[1][j] as f64) + (self.r[i][2] as f64 * o.r[2][j] as f64)) as f32;
            }
        }
        Matrix3 { r }
    }

    // framework: MatrixExtensions.TranslateFromLeft
    fn translate_from_left(&mut self, v: Vec2) {
        for k in 0..3 {
            self.r[2][k] += self.r[0][k] * v.x + self.r[1][k] * v.y;
        }
    }
    // framework: MatrixExtensions.TranslateFromRight
    fn translate_from_right(&mut self, v: Vec2) {
        for row in self.r.iter_mut() {
            row[0] += row[2] * v.x;
            row[1] += row[2] * v.y;
        }
    }
    // framework: MatrixExtensions.RotateFromLeft
    fn rotate_from_left(&mut self, radians: f32) {
        let cos = radians.cos();
        let sin = radians.sin();
        let mut row0 = [0.0f32; 3];
        let mut row1 = [0.0f32; 3];
        for k in 0..3 {
            row0[k] = self.r[0][k] * cos + self.r[1][k] * sin;
            row1[k] = self.r[1][k] * cos - self.r[0][k] * sin;
        }
        self.r[0] = row0;
        self.r[1] = row1;
    }
    // framework: MatrixExtensions.RotateFromRight
    fn rotate_from_right(&mut self, radians: f32) {
        let cos = radians.cos();
        let sin = radians.sin();
        for row in self.r.iter_mut() {
            let m11 = row[0] * cos - row[1] * sin;
            row[1] = row[1] * cos + row[0] * sin;
            row[0] = m11;
        }
    }
    // framework: MatrixExtensions.ScaleFromLeft
    fn scale_from_left(&mut self, v: Vec2) {
        for k in 0..3 {
            self.r[0][k] *= v.x;
            self.r[1][k] *= v.y;
        }
    }
    // framework: MatrixExtensions.ScaleFromRight
    fn scale_from_right(&mut self, v: Vec2) {
        for row in self.r.iter_mut() {
            row[0] *= v.x;
            row[1] *= v.y;
        }
    }
    // framework: MatrixExtensions.ShearFromLeft
    fn shear_from_left(&mut self, v: Vec2) {
        let mut row0 = [0.0f32; 3];
        for (k, out) in row0.iter_mut().enumerate() {
            *out = self.r[0][k] + self.r[1][k] * v.y + self.r[0][k] * v.x * v.y;
        }
        for k in 0..3 {
            self.r[1][k] += self.r[0][k] * v.x;
        }
        self.r[0] = row0;
    }
    // framework: MatrixExtensions.ShearFromRight
    fn shear_from_right(&mut self, v: Vec2) {
        let xy = v.x * v.y;
        for row in self.r.iter_mut() {
            let m11 = row[0] + row[1] * v.x;
            row[1] += row[0] * v.y + row[1] * xy;
            row[0] = m11;
        }
    }
}

/// framework: osu.Framework/Graphics/Primitives/Quad.cs Quad (corner order: TL, TR, BL, BR)
#[derive(Clone, Copy, PartialEq, Debug, Default)]
pub struct Quad {
    pub tl: Vec2,
    pub tr: Vec2,
    pub bl: Vec2,
    pub br: Vec2,
}

impl Quad {
    pub fn from_rect(r: RectF) -> Quad {
        Quad { tl: v2(r.x, r.y), tr: v2(r.right(), r.y), bl: v2(r.x, r.bottom()), br: v2(r.right(), r.bottom()) }
    }
    /// `Quad * Matrix3`
    pub fn mul(&self, m: &Matrix3) -> Quad {
        Quad { tl: m.transform(self.tl), tr: m.transform(self.tr), bl: m.transform(self.bl), br: m.transform(self.br) }
    }
    pub fn width(&self) -> f32 {
        distance(self.tl, self.tr)
    }
    pub fn height(&self) -> f32 {
        distance(self.tl, self.bl)
    }
    pub fn aabb_float(&self) -> RectF {
        let x_min = self.tl.x.min(self.tr.x.min(self.bl.x.min(self.br.x)));
        let y_min = self.tl.y.min(self.tr.y.min(self.bl.y.min(self.br.y)));
        let x_max = self.tl.x.max(self.tr.x.max(self.bl.x.max(self.br.x)));
        let y_max = self.tl.y.max(self.tr.y.max(self.bl.y.max(self.br.y)));
        RectF::new(x_min, y_min, x_max - x_min, y_max - y_min)
    }
    /// Quad.Contains: the same sign of the perpendicular dot products along the four sides.
    pub fn contains(&self, pos: Vec2) -> bool {
        if self.width() == 0.0 && self.height() == 0.0 {
            return pos == self.tl;
        }
        let perp = |a: Vec2, b: Vec2| a.x * b.y - a.y * b.x;
        let p1 = perp(self.bl - self.tl, pos - self.tl);
        if p1.is_nan() {
            return false;
        }
        let p2 = perp(self.br - self.bl, pos - self.bl);
        if p2.is_nan() || p1 * p2 < 0.0 {
            return false;
        }
        let p3 = perp(self.tr - self.br, pos - self.br);
        if p3.is_nan() || p1 * p3 < 0.0 || p2 * p3 < 0.0 {
            return false;
        }
        let p4 = perp(self.tl - self.tr, pos - self.tr);
        !(p4.is_nan() || p1 * p4 < 0.0 || p2 * p4 < 0.0 || p3 * p4 < 0.0)
    }
}

fn distance(a: Vec2, b: Vec2) -> f32 {
    ((b.x - a.x) * (b.x - a.x) + (b.y - a.y) * (b.y - a.y)).sqrt()
}

/// framework: osu.Framework/Graphics/DrawInfo.cs DrawInfo
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct DrawInfo {
    pub matrix: Matrix3,
    pub inverse: Matrix3,
}

impl DrawInfo {
    pub const IDENTITY: DrawInfo = DrawInfo { matrix: Matrix3::IDENTITY, inverse: Matrix3::IDENTITY };

    /// framework: osu.Framework/Graphics/DrawInfo.cs DrawInfo.ApplyTransform
    pub fn apply_transform(&mut self, translation: Vec2, mut scale: Vec2, rotation: f32, shear: Vec2, origin: Vec2) {
        if translation != Vec2::ZERO {
            self.matrix.translate_from_left(translation);
            self.inverse.translate_from_right(-translation);
        }
        if rotation != 0.0 {
            // float.DegreesToRadians
            let radians = (rotation * std::f32::consts::PI) / 180.0;
            self.matrix.rotate_from_left(radians);
            self.inverse.rotate_from_right(-radians);
        }
        if shear != Vec2::ZERO {
            self.matrix.shear_from_left(-shear);
            self.inverse.shear_from_right(shear);
        }
        if scale != Vec2::ONE {
            // Zero scale leads to unexpected input and autosize calculations, so it is clamped to a sane value.
            if scale.x.abs() < FLOAT_EPSILON {
                scale.x = (if scale.x == 0.0 { 1.0 } else { scale.x }).signum() * FLOAT_EPSILON;
            }
            if scale.y.abs() < FLOAT_EPSILON {
                scale.y = (if scale.y == 0.0 { 1.0 } else { scale.y }).signum() * FLOAT_EPSILON;
            }
            self.matrix.scale_from_left(scale);
            self.inverse.scale_from_right(Vec2::ONE / scale);
        }
        if origin != Vec2::ZERO {
            self.matrix.translate_from_left(-origin);
            self.inverse.translate_from_right(origin);
        }
    }
}
