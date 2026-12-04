//! Two-component `f32` vector with the arithmetic of osuTK's `Vector2`.
//!
//! lazer: osuTK.Vector2. The order of float operations is kept, including that
//! dividing by a scalar divides each component (checked against the golden files).

use std::ops::{Add, AddAssign, Div, Mul, Neg, Sub, SubAssign};

/// A point or offset in osu! pixels (playfield 512 x 384).
#[derive(Clone, Copy, PartialEq, Debug, Default)]
pub struct Vec2 {
    pub x: f32,
    pub y: f32,
}

impl Vec2 {
    pub const ZERO: Vec2 = Vec2 { x: 0.0, y: 0.0 };

    pub const fn new(x: f32, y: f32) -> Self {
        Self { x, y }
    }

    /// Both components set to `v` (osuTK `new Vector2(float)`).
    pub const fn splat(v: f32) -> Self {
        Self { x: v, y: v }
    }

    /// osuTK `LengthSquared`.
    pub fn length_squared(self) -> f32 {
        self.x * self.x + self.y * self.y
    }

    /// osuTK `Length`.
    pub fn length(self) -> f32 {
        self.length_squared().sqrt()
    }

    /// osuTK `Normalized()`: multiplies by `1 / Length`.
    pub fn normalized(self) -> Vec2 {
        let scale = 1.0f32 / self.length();
        Vec2::new(self.x * scale, self.y * scale)
    }

    /// osuTK `Vector2.Dot`.
    pub fn dot(a: Vec2, b: Vec2) -> f32 {
        a.x * b.x + a.y * b.y
    }

    /// osu-framework `Vector2Extensions.Distance`.
    pub fn distance(a: Vec2, b: Vec2) -> f32 {
        ((b.x - a.x) * (b.x - a.x) + (b.y - a.y) * (b.y - a.y)).sqrt()
    }
}

impl Add for Vec2 {
    type Output = Vec2;
    fn add(self, o: Vec2) -> Vec2 {
        Vec2::new(self.x + o.x, self.y + o.y)
    }
}

impl AddAssign for Vec2 {
    fn add_assign(&mut self, o: Vec2) {
        *self = *self + o;
    }
}

impl Sub for Vec2 {
    type Output = Vec2;
    fn sub(self, o: Vec2) -> Vec2 {
        Vec2::new(self.x - o.x, self.y - o.y)
    }
}

impl SubAssign for Vec2 {
    fn sub_assign(&mut self, o: Vec2) {
        *self = *self - o;
    }
}

impl Neg for Vec2 {
    type Output = Vec2;
    fn neg(self) -> Vec2 {
        Vec2::new(-self.x, -self.y)
    }
}

impl Mul<f32> for Vec2 {
    type Output = Vec2;
    fn mul(self, s: f32) -> Vec2 {
        Vec2::new(self.x * s, self.y * s)
    }
}

impl Mul<Vec2> for f32 {
    type Output = Vec2;
    fn mul(self, v: Vec2) -> Vec2 {
        Vec2::new(v.x * self, v.y * self)
    }
}

impl Div<f32> for Vec2 {
    type Output = Vec2;
    /// osuTK: each component is divided by the scalar (the golden files show no reciprocal here).
    fn div(self, s: f32) -> Vec2 {
        Vec2::new(self.x / s, self.y / s)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn div_divides_each_component() {
        let v = Vec2::new(1.0, 2.0) / 3.0;
        assert_eq!(v.x, 1.0f32 / 3.0);
    }

    #[test]
    fn length_and_normalize() {
        assert_eq!(Vec2::new(3.0, 4.0).length(), 5.0);
        let n = Vec2::new(0.0, 2.0).normalized();
        assert_eq!(n, Vec2::new(0.0, 1.0));
    }
}
