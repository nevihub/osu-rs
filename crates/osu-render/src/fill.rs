//! Screen area of the quads a frame draws (the diagnostics' overdraw numbers), computed only when fill stats are on.

use crate::builder::{ShapeInst, UiInst};

/// `OSU_RENDER_FILL`, read once: 0 unset, 1 print big quads (and measure every frame), 2 also print quads over 2 % of the target.
pub(crate) fn log_level() -> u8 {
    static LEVEL: std::sync::OnceLock<u8> = std::sync::OnceLock::new();
    *LEVEL.get_or_init(|| match std::env::var_os("OSU_RENDER_FILL") {
        None => 0,
        Some(v) if v == "2" => 2,
        Some(_) => 1,
    })
}

/// The pixels a UI quad covers: the shoelace area of its four corners, each clamped into the `w` x `h` target.
pub(crate) fn ui_px(q: &UiInst, w: f32, h: f32) -> f32 {
    let c = |x: f32, y: f32| (x.clamp(0.0, w), y.clamp(0.0, h));
    let p = [c(q.pa[0], q.pa[1]), c(q.pa[2], q.pa[3]), c(q.pb[0], q.pb[1]), c(q.pb[2], q.pb[3])];
    let mut a = 0.0;
    for i in 0..4 {
        let (x0, y0) = p[i];
        let (x1, y1) = p[(i + 1) % 4];
        a += x0 * y1 - x1 * y0;
    }
    a.abs() * 0.5
}

/// The pixels a shape's rectangle covers (its box, `half` in space units times the pixels per unit), at most the target's.
pub(crate) fn shape_px(s: &ShapeInst, w: f32, h: f32) -> f32 {
    let k = s.rot[2];
    (4.0 * s.half[0].abs() * s.half[1].abs() * k * k).min(w * h)
}

#[cfg(test)]
mod tests {
    use super::*;
    use bytemuck::Zeroable;

    #[test]
    fn quad_area() {
        let mut q = UiInst::zeroed();
        q.pa = [10.0, 30.0, 40.0, 30.0];
        q.pb = [40.0, 10.0, 10.0, 10.0];
        assert_eq!(ui_px(&q, 100.0, 100.0), 30.0 * 20.0);
        assert_eq!(ui_px(&q, 20.0, 100.0), 10.0 * 20.0);
    }

    #[test]
    fn shape_area() {
        let mut s = ShapeInst::zeroed();
        s.half = [5.0, 10.0];
        s.rot = [1.0, 0.0, 2.0, 0.0];
        assert_eq!(shape_px(&s, 1000.0, 1000.0), 10.0 * 20.0 * 4.0);
    }
}
