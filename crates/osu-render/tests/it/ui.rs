//! The UI path against the framework's formulas. Each test draws offscreen and compares pixels with a CPU reference that
//! is a plain Rust transcription of osu-framework's `sh_Masking.h` (`getRoundedColor` and its helpers) and of the C# that
//! feeds it (`CompositeDrawableDrawNode.ApplyState`, `drawEdgeEffect`). Needs a GPU adapter; without one the tests fail.

use osu_render::{
    Blend, CompositeMasking, Corners, EdgeEffect, EdgeEffectKind, MaskingInfo, Renderer, Scene, UiQuad, UiTexture, Wrap,
};
use crate::common::renderer_sized;

const W: u32 = 192;
const H: u32 = 160;

fn draw(r: &mut Renderer, s: &Scene) -> image::RgbaImage {
    r.render(s).unwrap();
    r.read_pixels().unwrap()
}

fn quad_rect(x: f32, y: f32, w: f32, h: f32) -> Corners<[f32; 2]> {
    Corners { tl: [x, y], tr: [x + w, y], bl: [x, y + h], br: [x + w, y + h] }
}

/// `DrawInfo.Matrix` and its inverse for a pure translation (osuTK row-vector convention).
fn translation(tx: f32, ty: f32) -> ([[f32; 3]; 3], [[f32; 3]; 3]) {
    ([[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [tx, ty, 1.0]], [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [-tx, -ty, 1.0]])
}

fn aabb(q: &Corners<[f32; 2]>) -> [i32; 4] {
    let xs = [q.tl[0], q.tr[0], q.bl[0], q.br[0]];
    let ys = [q.tl[1], q.tr[1], q.bl[1], q.br[1]];
    let (x0, x1) = (xs.iter().cloned().fold(f32::INFINITY, f32::min).floor(), xs.iter().cloned().fold(f32::NEG_INFINITY, f32::max).ceil());
    let (y0, y1) = (ys.iter().cloned().fold(f32::INFINITY, f32::min).floor(), ys.iter().cloned().fold(f32::NEG_INFINITY, f32::max).ceil());
    [x0 as i32, y0 as i32, (x1 - x0) as i32, (y1 - y0) as i32]
}

// ------------------------------------------------------------------------------------------------------------------
// The CPU reference: sh_Masking.h getRoundedColor.

#[derive(Clone, Copy)]
struct Mask {
    rect: [f32; 4], // l t r b
    corner_radius: f32,
    corner_exponent: f32,
    border_thickness: f32, // / blend range
    border: [[f32; 4]; 4], // TL BL TR BR
    blend_range: f32,
    alpha_exponent: f32,
    edge_offset: [f32; 2],
    discard_inner: bool,
    inner_corner_radius: f32,
    is_masking: bool,
}

fn dist_rounded(m: &Mask, mp: [f32; 2], offset: [f32; 2], radius: f32) -> f32 {
    let p = [mp[0] + offset[0], mp[1] + offset[1]];
    let tl = [m.rect[0] - p[0], m.rect[1] - p[1]];
    let br = [p[0] - m.rect[2], p[1] - m.rect[3]];
    let mut d = [(br[0] + radius).max(tl[0] + radius), (br[1] + radius).max(tl[1] + radius)];
    let max_dist = d[0].max(d[1]);
    if max_dist <= 0.0 {
        return max_dist;
    }
    d = [d[0].max(0.0), d[1].max(0.0)];
    (d[0].powf(m.corner_exponent) + d[1].powf(m.corner_exponent)).powf(1.0 / m.corner_exponent)
}

fn dist_drawing_rect(tex_rect: [f32; 4], br: [f32; 2], tc: [f32; 2]) -> f32 {
    let f = |a: f32, b: f32| if b > 0.0 { a / b } else { 0.0 };
    let tl = [f(tex_rect[0] - tc[0], br[0]), f(tex_rect[1] - tc[1], br[1])];
    let b = [f(tc[0] - tex_rect[2], br[0]), f(tc[1] - tex_rect[3], br[1])];
    (tl[0].max(b[0])).max(tl[1].max(b[1]))
}

fn blend_c(src: [f32; 4], dst: [f32; 4]) -> [f32; 4] {
    let fa = src[3] + dst[3] * (1.0 - src[3]);
    if fa == 0.0 {
        return [0.0; 4];
    }
    let c = |i: usize| (src[i] * src[3] + dst[i] * dst[3] * (1.0 - src[3])) / fa;
    [c(0), c(1), c(2), fa]
}

fn border_colour(m: &Mask, mp: [f32; 2]) -> [f32; 4] {
    let rel = [mp[0] / (m.rect[2] - m.rect[0]), mp[1] / (m.rect[3] - m.rect[1])];
    let mix = |a: [f32; 4], b: [f32; 4], t: f32| [0, 1, 2, 3].map(|i| a[i] * (1.0 - t) + b[i] * t);
    let top = mix(m.border[0], m.border[2], rel[0]);
    let bottom = mix(m.border[1], m.border[3], rel[0]);
    mix(top, bottom, rel[1])
}

fn rounded_color(m: &Mask, mp: [f32; 2], colour: [f32; 4], tex_rect: [f32; 4], blend_range: [f32; 2], texel: [f32; 4], tc: [f32; 2]) -> [f32; 4] {
    let ct = [colour[0] * texel[0], colour[1] * texel[1], colour[2] * texel[2], colour[3] * texel[3]];
    if !m.is_masking && blend_range == [0.0, 0.0] {
        return ct;
    }
    let mut dist = dist_rounded(m, mp, [0.0; 2], m.corner_radius);
    let mut alpha_factor = 1.0f32;
    if m.discard_inner {
        let inner = if m.edge_offset == [0.0; 2] && m.inner_corner_radius == m.corner_radius { dist } else { dist_rounded(m, mp, m.edge_offset, m.inner_corner_radius) };
        let ibf = (m.inner_corner_radius - m.blend_range - inner) / blend_range[0];
        if ibf > 1.0 {
            return [0.0; 4];
        }
        alpha_factor = (1.0 - ibf).min(1.0).powf(1.0 / m.alpha_exponent);
    }
    dist /= m.blend_range;
    let radius_correction = if m.corner_radius <= 0.0 { m.blend_range } else { (m.blend_range - m.corner_radius).max(0.0) };
    let fade_start = (m.corner_radius + radius_correction) / m.blend_range;
    alpha_factor *= (fade_start - dist).min(1.0);
    if blend_range[0] > 0.0 || blend_range[1] > 0.0 {
        alpha_factor *= (1.0 - dist_drawing_rect(tex_rect, blend_range, tc)).clamp(0.0, 1.0);
    }
    if alpha_factor <= 0.0 {
        return [0.0; 4];
    }
    alpha_factor = alpha_factor.powf(m.alpha_exponent);
    let border_start = 1.0 + fade_start - m.border_thickness;
    let weight = (border_start - dist).min(1.0);
    if weight == 1.0 {
        return [ct[0], ct[1], ct[2], ct[3] * alpha_factor];
    }
    let bc = border_colour(m, mp);
    if weight <= 0.0 {
        return [bc[0], bc[1], bc[2], bc[3] * alpha_factor];
    }
    let content = [ct[0], ct[1], ct[2], ct[3] * alpha_factor];
    blend_c([bc[0], bc[1], bc[2], bc[3] * (1.0 - weight)], content)
}

/// Mixture blending over a black background, as 8-bit channels.
fn over_black(c: [f32; 4]) -> [u8; 3] {
    [0, 1, 2].map(|i| ((c[i] * c[3]).clamp(0.0, 1.0) * 255.0).round() as u8)
}

fn additive_over(bg: [u8; 3], c: [f32; 4]) -> [u8; 3] {
    [0, 1, 2].map(|i| (bg[i] as f32 / 255.0 + c[i] * c[3]).clamp(0.0, 1.0)).map(|v| (v * 255.0).round() as u8)
}

fn max_diff(a: [u8; 3], b: [u8; 3]) -> i32 {
    (0..3).map(|i| (a[i] as i32 - b[i] as i32).abs()).max().unwrap()
}

fn rgb(img: &image::RgbaImage, x: u32, y: u32) -> [u8; 3] {
    let p = img.get_pixel(x, y).0;
    [p[0], p[1], p[2]]
}

/// The mask of `CompositeDrawableDrawNode.ApplyState` for a composite at `(tx, ty)` with a `w` x `h` draw rectangle.
#[allow(clippy::too_many_arguments)]
fn composite_mask(w: f32, h: f32, corner_radius: f32, exponent: f32, border: f32, border_colour: [f32; 4], smoothness: f32, scale: f32) -> (Mask, MaskingInfo) {
    // Matrix scale 1/scale (a drawable drawn `scale` times bigger has MatrixInverse scale 1/scale).
    let blend_range = smoothness * (1.0 / scale);
    let effective = corner_radius * 0.8 * exponent / 2.0 + 0.2 * corner_radius;
    let mask = Mask {
        rect: [0.0, 0.0, w, h],
        corner_radius: effective,
        corner_exponent: exponent,
        border_thickness: border / blend_range,
        border: [border_colour; 4],
        blend_range,
        alpha_exponent: 1.0,
        edge_offset: [0.0; 2],
        discard_inner: false,
        inner_corner_radius: 0.0,
        is_masking: true,
    };
    (mask, MaskingInfo::default())
}

#[allow(clippy::too_many_arguments)]
fn composite(x: f32, y: f32, w: f32, h: f32, corner_radius: f32, exponent: f32, border: f32, border_colour: [f32; 4]) -> CompositeMasking {
    let (m, inv) = translation(x, y);
    let q = quad_rect(x, y, w, h);
    CompositeMasking {
        draw_rectangle: [0.0, 0.0, w, h],
        matrix: m,
        matrix_inverse: inv,
        screen_space_aabb: aabb(&q),
        corner_radius,
        corner_exponent: exponent,
        border_thickness: border,
        border_colour: Corners::splat(border_colour),
        masking_smoothness: 1.0,
        edge_effect: EdgeEffect::default(),
        draw_colour: Corners::splat([1.0; 4]),
    }
}

fn white_quad(q: Corners<[f32; 2]>, colour: [f32; 4]) -> UiQuad {
    UiQuad::new(UiTexture::White, q, Corners::splat(colour))
}

// ------------------------------------------------------------------------------------------------------------------

#[test]
fn plain_quad_is_the_vertex_colour_and_nothing_else() {
    let mut r = renderer_sized(W, H);
    let mut s = Scene::new();
    s.ui_quad(&white_quad(quad_rect(20.0, 30.0, 60.0, 40.0), [64.0 / 255.0, 128.0 / 255.0, 1.0, 1.0]));
    let img = draw(&mut r, &s);
    assert_eq!(rgb(&img, 40, 50), [64, 128, 255]);
    assert_eq!(rgb(&img, 19, 50), [0, 0, 0]);
    assert_eq!(rgb(&img, 80, 50), [0, 0, 0]);
    assert_eq!(rgb(&img, 40, 70), [0, 0, 0]);
    assert_eq!(rgb(&img, 79, 69), [64, 128, 255]);
}

/// framework: the quad's two triangles (BL BR TL, TR TL BR) and colours interpolated as stored (sRGB values, no
/// conversion), so a four-colour quad is not bilinear: it is affine per triangle.
#[test]
fn four_corner_colours_interpolate_per_triangle_in_stored_values() {
    let mut r = renderer_sized(W, H);
    let mut s = Scene::new();
    let (x, y, w, h) = (16.0, 16.0, 128.0, 96.0);
    let c = Corners { tl: [1.0, 0.0, 0.0, 1.0], tr: [0.0, 1.0, 0.0, 1.0], bl: [0.0, 0.0, 1.0, 1.0], br: [1.0, 1.0, 1.0, 1.0] };
    s.ui_quad(&UiQuad::new(UiTexture::White, quad_rect(x, y, w, h), c));
    let img = draw(&mut r, &s);
    let expected = |px: f32, py: f32| -> [u8; 3] {
        let (u, v) = ((px - x) / w, (py - y) / h);
        let (bl, br, tl, tr) = (c.bl, c.br, c.tl, c.tr);
        // Barycentric weights in the triangle that holds the point: BL BR TL when u <= v, else TR TL BR.
        let col: [f32; 3] = if u <= v {
            // BL(0,1) BR(1,1) TL(0,0): point = wBL*BL + wBR*BR + wTL*TL.
            let w_br = u;
            let w_bl = v - u;
            let w_tl = 1.0 - v;
            [0, 1, 2].map(|i| bl[i] * w_bl + br[i] * w_br + tl[i] * w_tl)
        } else {
            // TR(1,0) TL(0,0) BR(1,1)
            let w_br = v;
            let w_tl = 1.0 - u;
            let w_tr = u - v;
            [0, 1, 2].map(|i| tr[i] * w_tr + tl[i] * w_tl + br[i] * w_br)
        };
        col.map(|v| (v * 255.0).round() as u8)
    };
    let mut worst = 0;
    for py in (18..110).step_by(7) {
        for px in (18..142).step_by(9) {
            let e = expected(px as f32 + 0.5, py as f32 + 0.5);
            worst = worst.max(max_diff(e, rgb(&img, px, py)));
        }
    }
    assert!(worst <= 2, "worst difference {worst}");
    // The diagonal split shows: the same distance from BR on either side of the TL-BR diagonal is not the same colour
    // as a bilinear blend would give (the centre of a bilinear quad here is the average of the four corners).
    let centre = rgb(&img, 80, 64);
    let avg = [0.5f32, 0.5, 0.5].map(|v| (v * 255.0).round() as u8);
    assert!(max_diff(centre, avg) > 20, "centre {centre:?} should not be the bilinear average {avg:?}");
}

#[test]
fn rounded_masking_matches_the_shader_formula() {
    for (radius, exponent) in [(16.0f32, 2.0f32), (24.0, 2.5), (10.0, 4.0), (0.0, 2.0)] {
        let mut r = renderer_sized(W, H);
        let mut s = Scene::new();
        let (x, y, w, h) = (24.0, 20.0, 120.0, 80.0);
        let c = composite(x, y, w, h, radius, exponent, 0.0, [0.0; 4]);
        s.composite_masking_begin(&c);
        s.ui_quad(&white_quad(quad_rect(x - 10.0, y - 10.0, w + 20.0, h + 20.0), [1.0, 0.5, 0.25, 1.0]));
        s.composite_masking_end();
        let img = draw(&mut r, &s);
        let (m, _) = composite_mask(w, h, radius, exponent, 0.0, [0.0; 4], 1.0, 1.0);
        let mut worst = 0;
        let mut partial = 0;
        for py in 8..120u32 {
            for px in 8..160u32 {
                let mp = [px as f32 + 0.5 - x, py as f32 + 0.5 - y];
                let got = rounded_color(&m, mp, [1.0, 0.5, 0.25, 1.0], [0.0, 0.0, 1.0, 1.0], [0.0, 0.0], [1.0; 4], [0.0; 2]);
                // The scissor is the AABB of the composite.
                let inside = (px as f32) >= x && (px as f32) < x + w && (py as f32) >= y && (py as f32) < y + h;
                let e = if inside { over_black(got) } else { [0, 0, 0] };
                let a = rgb(&img, px, py);
                worst = worst.max(max_diff(e, a));
                if inside && got[3] > 0.05 && got[3] < 0.95 {
                    partial += 1;
                }
            }
        }
        assert!(worst <= 2, "radius {radius} exponent {exponent}: worst difference {worst}");
        if radius > 0.0 {
            assert!(partial > 10, "radius {radius}: expected partially covered corner pixels, got {partial}");
        }
    }
}

/// A few small quads without a mask join the masked quads drawn around them in one draw call, and look the same as in a draw of their own.
#[test]
fn small_unmasked_quads_join_the_masked_run_with_the_same_pixels() {
    let mut r = renderer_sized(W, H);
    let tilted = Corners { tl: [100.3, 20.6], tr: [130.8, 30.1], bl: [90.8, 51.1], br: [121.3, 60.6] };
    let fractional = quad_rect(10.4, 15.7, 40.3, 30.2);
    let colours = Corners { tl: [1.0, 0.2, 0.1, 0.35], tr: [0.1, 0.9, 0.3, 0.8], bl: [0.3, 0.1, 1.0, 0.6], br: [0.9, 0.9, 0.2, 0.15] };
    let small = |s: &mut Scene, q| s.ui_quad(&UiQuad::new(UiTexture::White, q, colours));
    // the masked quad covers neither of the small ones
    let masked = |s: &mut Scene| {
        s.composite_masking_begin(&composite(20.0, 90.0, 80.0, 50.0, 12.0, 2.5, 0.0, [0.0; 4]));
        s.ui_quad(&white_quad(quad_rect(20.0, 90.0, 80.0, 50.0), [0.2, 0.7, 0.4, 0.9]));
        s.composite_masking_end();
    };
    let mut alone = Scene::new();
    small(&mut alone, fractional);
    small(&mut alone, tilted);
    let alone = draw(&mut r, &alone);
    // the first small quad opens the run, the second joins it
    let mut joined = Scene::new();
    small(&mut joined, fractional);
    masked(&mut joined);
    small(&mut joined, tilted);
    let stats = r.render(&joined).unwrap();
    let joined = r.read_pixels().unwrap();
    assert_eq!(stats.draw_calls, 1);
    let mut drawn = 0;
    for (x, y) in (0..80).flat_map(|y| (0..W).map(move |x| (x, y))) {
        assert_eq!(rgb(&alone, x, y), rgb(&joined, x, y), "pixel {x}, {y}");
        drawn += u32::from(rgb(&alone, x, y) != [0; 3]);
    }
    assert!(drawn > 2000, "only {drawn} pixels were drawn");
    assert_ne!(rgb(&joined, 60, 115), [0; 3], "the masked quad is drawn");
}

#[test]
fn border_is_drawn_inside_the_edge_with_its_colour() {
    let mut r = renderer_sized(W, H);
    let mut s = Scene::new();
    let (x, y, w, h) = (24.0, 20.0, 120.0, 80.0);
    let border_colour = [0.0, 1.0, 0.0, 1.0];
    let c = composite(x, y, w, h, 14.0, 2.0, 4.0, border_colour);
    s.composite_masking_begin(&c);
    s.ui_quad(&white_quad(quad_rect(x, y, w, h), [1.0, 0.0, 0.0, 1.0]));
    s.composite_masking_end();
    let img = draw(&mut r, &s);
    let (m, _) = composite_mask(w, h, 14.0, 2.0, 4.0, border_colour, 1.0, 1.0);
    let mut worst = 0;
    for py in 20..100u32 {
        for px in 24..144u32 {
            let mp = [px as f32 + 0.5 - x, py as f32 + 0.5 - y];
            let got = rounded_color(&m, mp, [1.0, 0.0, 0.0, 1.0], [0.0, 0.0, 1.0, 1.0], [0.0, 0.0], [1.0; 4], [0.0; 2]);
            worst = worst.max(max_diff(over_black(got), rgb(&img, px, py)));
        }
    }
    assert!(worst <= 2, "worst difference {worst}");
    assert_eq!(rgb(&img, 24 + 60, 20 + 1), [0, 255, 0], "the border is green");
    assert_eq!(rgb(&img, 24 + 60, 20 + 40), [255, 0, 0], "the fill is red");
}

/// Four border colours blend over the masking rectangle (`getBorderColour`).
#[test]
fn border_colour_has_a_colour_per_corner() {
    let mut r = renderer_sized(W, H);
    let mut s = Scene::new();
    let (x, y, w, h) = (16.0, 16.0, 128.0, 96.0);
    let mut c = composite(x, y, w, h, 0.0, 2.0, 12.0, [0.0; 4]);
    c.border_colour = Corners { tl: [1.0, 0.0, 0.0, 1.0], tr: [0.0, 1.0, 0.0, 1.0], bl: [0.0, 0.0, 1.0, 1.0], br: [1.0, 1.0, 0.0, 1.0] };
    s.composite_masking_begin(&c);
    s.ui_quad(&white_quad(quad_rect(x, y, w, h), [0.0, 0.0, 0.0, 1.0]));
    s.composite_masking_end();
    let img = draw(&mut r, &s);
    let (mut m, _) = composite_mask(w, h, 0.0, 2.0, 12.0, [0.0; 4], 1.0, 1.0);
    m.border = [c.border_colour.tl, c.border_colour.bl, c.border_colour.tr, c.border_colour.br];
    let mut worst = 0;
    for py in 16..112u32 {
        for px in 16..144u32 {
            let mp = [px as f32 + 0.5 - x, py as f32 + 0.5 - y];
            let got = rounded_color(&m, mp, [0.0, 0.0, 0.0, 1.0], [0.0, 0.0, 1.0, 1.0], [0.0, 0.0], [1.0; 4], [0.0; 2]);
            worst = worst.max(max_diff(over_black(got), rgb(&img, px, py)));
        }
    }
    assert!(worst <= 2, "worst difference {worst}");
    let tl = rgb(&img, 18, 18);
    let br = rgb(&img, 140, 108);
    assert!(tl[0] > 200 && tl[2] < 60, "top left red-ish {tl:?}");
    assert!(br[0] > 200 && br[1] > 200, "bottom right yellow-ish {br:?}");
}

/// Only the innermost mask's rounded rectangle applies; the enclosing ones clip as their bounding boxes (the scissor).
#[test]
fn nested_masks_intersect_as_scissors_and_the_inner_shape_wins() {
    let mut r = renderer_sized(W, H);
    let mut s = Scene::new();
    // Outer: a 70 x 70 box at (10, 10) with a huge corner radius (a circle): only its AABB may act on children.
    let outer = composite(10.0, 10.0, 70.0, 70.0, 35.0, 2.0, 0.0, [0.0; 4]);
    // Inner: a square-cornered 100 x 100 box at (30, 30).
    let inner = composite(30.0, 30.0, 100.0, 100.0, 0.0, 2.0, 0.0, [0.0; 4]);
    s.composite_masking_begin(&outer);
    s.composite_masking_begin(&inner);
    s.ui_quad(&white_quad(quad_rect(0.0, 0.0, 190.0, 150.0), [1.0, 1.0, 1.0, 1.0]));
    s.composite_masking_end();
    s.composite_masking_end();
    // After both are popped, a quad is unmasked again.
    s.ui_quad(&white_quad(quad_rect(150.0, 130.0, 10.0, 10.0), [0.0, 0.0, 1.0, 1.0]));
    let img = draw(&mut r, &s);
    // Inside inner and inside outer's AABB: white, even where outer's circle would have cut (the corner (31, 31) is outside the circle).
    assert_eq!(rgb(&img, 32, 32), [255, 255, 255]);
    assert_eq!(rgb(&img, 79, 79), [255, 255, 255]);
    // Inside inner but outside outer's AABB: nothing.
    assert_eq!(rgb(&img, 85, 50), [0, 0, 0]);
    assert_eq!(rgb(&img, 50, 85), [0, 0, 0]);
    // Outside inner (inside outer's AABB): nothing.
    assert_eq!(rgb(&img, 20, 20), [0, 0, 0]);
    // Unmasked after the pops.
    assert_eq!(rgb(&img, 155, 135), [0, 0, 255]);
}

/// A rotated mask: `ToMaskingSpace` carries the rotation, so the rounded rectangle is rotated.
#[test]
fn a_rotated_mask_follows_its_matrix() {
    let mut r = renderer_sized(W, H);
    let mut s = Scene::new();
    let (w, h) = (90.0f32, 50.0f32);
    let (tx, ty) = (96.0f32, 70.0f32);
    let ang = 30.0f32.to_radians();
    let (sn, cs) = ang.sin_cos();
    // Local -> screen: rotate about the local origin then translate (row vector convention: p' = p * M).
    let matrix = [[cs, sn, 0.0], [-sn, cs, 0.0], [tx, ty, 1.0]];
    let inverse = [[cs, -sn, 0.0], [sn, cs, 0.0], [-(tx * cs + ty * sn), -(-tx * sn + ty * cs), 1.0]];
    let tf = |m: &[[f32; 3]; 3], p: [f32; 2]| [m[0][0] * p[0] + m[1][0] * p[1] + m[2][0], m[0][1] * p[0] + m[1][1] * p[1] + m[2][1]];
    let corners = Corners { tl: tf(&matrix, [-w / 2.0, -h / 2.0]), tr: tf(&matrix, [w / 2.0, -h / 2.0]), bl: tf(&matrix, [-w / 2.0, h / 2.0]), br: tf(&matrix, [w / 2.0, h / 2.0]) };
    let mut c = composite(0.0, 0.0, w, h, 12.0, 2.0, 0.0, [0.0; 4]);
    c.draw_rectangle = [-w / 2.0, -h / 2.0, w, h];
    c.matrix = matrix;
    c.matrix_inverse = inverse;
    c.screen_space_aabb = aabb(&corners);
    s.composite_masking_begin(&c);
    s.ui_quad(&white_quad(quad_rect(0.0, 0.0, 192.0, 160.0), [1.0, 1.0, 1.0, 1.0]));
    s.composite_masking_end();
    let img = draw(&mut r, &s);
    let mask = Mask {
        rect: [-w / 2.0, -h / 2.0, w / 2.0, h / 2.0],
        corner_radius: 12.0 * 0.8 * 2.0 / 2.0 + 0.2 * 12.0,
        corner_exponent: 2.0,
        border_thickness: 0.0,
        border: [[0.0; 4]; 4],
        blend_range: 1.0,
        alpha_exponent: 1.0,
        edge_offset: [0.0; 2],
        discard_inner: false,
        inner_corner_radius: 0.0,
        is_masking: true,
    };
    let bb = c.screen_space_aabb;
    let mut worst = 0;
    let mut partial = 0;
    for py in 0..H {
        for px in 0..W {
            let sp = [px as f32 + 0.5, py as f32 + 0.5];
            let inside_scissor = (px as i32) >= bb[0] && (px as i32) < bb[0] + bb[2] && (py as i32) >= bb[1] && (py as i32) < bb[1] + bb[3];
            let mp = tf(&inverse, sp);
            let got = rounded_color(&mask, mp, [1.0; 4], [0.0, 0.0, 1.0, 1.0], [0.0; 2], [1.0; 4], [0.0; 2]);
            let e = if inside_scissor { over_black(got) } else { [0, 0, 0] };
            worst = worst.max(max_diff(e, rgb(&img, px, py)));
            if inside_scissor && got[3] > 0.1 && got[3] < 0.9 {
                partial += 1;
            }
        }
    }
    assert!(worst <= 3, "worst difference {worst}");
    assert!(partial > 100, "the rotated edge has partial pixels ({partial})");
}

fn edge_masks(c: &CompositeMasking, e: &EdgeEffect) -> (Mask, [f32; 4]) {
    // framework: CompositeDrawableDrawNode.drawEdgeEffect, for a composite with scale 1 (blend range 1).
    let eff_r = c.corner_radius * 0.8 * c.corner_exponent / 2.0 + 0.2 * c.corner_radius;
    let dr = c.draw_rectangle;
    let rect = [dr[0] - e.radius + e.offset[0], dr[1] - e.radius + e.offset[1], dr[0] + dr[2] + e.radius + e.offset[0], dr[1] + dr[3] + e.radius + e.offset[1]];
    let m = Mask {
        rect,
        corner_radius: eff_r + e.radius + e.roundness,
        corner_exponent: c.corner_exponent,
        border_thickness: 0.0,
        border: [[0.0; 4]; 4],
        blend_range: e.radius,
        alpha_exponent: 2.0,
        edge_offset: e.offset,
        discard_inner: e.hollow,
        inner_corner_radius: eff_r + e.radius,
        is_masking: true,
    };
    (m, rect)
}

fn edge_effect_case(kind: EdgeEffectKind, hollow: bool, offset: [f32; 2], roundness: f32) {
    let mut r = renderer_sized(W, H);
    let mut s = Scene::new();
    let (x, y, w, h) = (60.0f32, 50.0f32, 70.0f32, 40.0f32);
    let mut c = composite(x, y, w, h, 10.0, 2.0, 0.0, [0.0; 4]);
    let e = EdgeEffect { kind, colour: [0.2, 0.6, 1.0, 0.8], offset, roundness, radius: 18.0, hollow };
    c.edge_effect = e;
    s.composite_masking_begin(&c);
    s.composite_masking_end();
    let img = draw(&mut r, &s);
    let (m, rect) = edge_masks(&c, &e);
    // The effect's quad (window space) and scissor.
    let q = quad_rect(x + rect[0], y + rect[1], rect[2] - rect[0], rect[3] - rect[1]);
    let bb = aabb(&q);
    let mut worst = 0;
    let mut lit = 0;
    for py in 0..H {
        for px in 0..W {
            let inside = (px as i32) >= bb[0] && (px as i32) < bb[0] + bb[2] && (py as i32) >= bb[1] && (py as i32) < bb[1] + bb[3];
            let mp = [px as f32 + 0.5 - x, py as f32 + 0.5 - y];
            let got = rounded_color(&m, mp, e.colour, [0.0, 0.0, 1.0, 1.0], [1.0, 1.0], [1.0; 4], [0.5, 0.5]);
            let exp = if !inside {
                [0, 0, 0]
            } else if kind == EdgeEffectKind::Glow {
                additive_over([0, 0, 0], got)
            } else {
                over_black(got)
            };
            let a = rgb(&img, px, py);
            worst = worst.max(max_diff(exp, a));
            if a != [0, 0, 0] {
                lit += 1;
            }
        }
    }
    assert!(worst <= 3, "{kind:?} hollow {hollow}: worst difference {worst}");
    assert!(lit > 500, "{kind:?}: the effect should light pixels ({lit})");
    if hollow {
        // The inside of the composite is not covered.
        let cx = (x + w / 2.0 - offset[0].max(0.0)) as u32;
        let cy = (y + h / 2.0) as u32;
        assert_eq!(rgb(&img, cx, cy), [0, 0, 0], "hollow: the middle is empty");
    }
}

#[test]
fn glow_edge_effect_matches_the_formula() {
    edge_effect_case(EdgeEffectKind::Glow, false, [0.0, 0.0], 0.0);
}

#[test]
fn shadow_edge_effect_with_offset_and_roundness_matches_the_formula() {
    edge_effect_case(EdgeEffectKind::Shadow, false, [4.0, 6.0], 5.0);
}

#[test]
fn hollow_glow_matches_the_formula() {
    edge_effect_case(EdgeEffectKind::Glow, true, [0.0, 0.0], 0.0);
}

#[test]
fn additive_and_mixture_blend_as_the_framework() {
    let mut r = renderer_sized(W, H);
    let mut s = Scene::new();
    s.ui_quad(&white_quad(quad_rect(0.0, 0.0, 100.0, 100.0), [0.2, 0.4, 0.6, 1.0]));
    let mut q = white_quad(quad_rect(0.0, 0.0, 50.0, 50.0), [0.5, 0.5, 0.5, 0.5]);
    q.blend = Blend::Additive;
    s.ui_quad(&q);
    let q = white_quad(quad_rect(50.0, 0.0, 50.0, 50.0), [1.0, 0.0, 0.0, 0.5]);
    s.ui_quad(&q);
    let img = draw(&mut r, &s);
    // additive: dst + src * a
    assert!(max_diff(rgb(&img, 10, 10), [(0.2f32 + 0.25) * 255.0, (0.4f32 + 0.25) * 255.0, (0.6f32 + 0.25) * 255.0].map(|v| v.round() as u8)) <= 1);
    // mixture: src * a + dst * (1 - a)
    assert!(max_diff(rgb(&img, 60, 10), [0.6f32, 0.2, 0.3].map(|v| (v * 255.0).round() as u8)) <= 1);
}

/// Old shapes and UI quads share one frame and keep their order.
#[test]
fn ui_quads_keep_their_place_among_the_old_shapes() {
    let mut r = renderer_sized(W, H);
    let mut s = Scene::new();
    s.set_window_space(true);
    s.rect([0.0, 0.0], [100.0, 100.0], [1.0, 0.0, 0.0, 1.0]);
    s.ui_quad(&white_quad(quad_rect(20.0, 20.0, 100.0, 40.0), [0.0, 1.0, 0.0, 1.0]));
    s.rect([40.0, 30.0], [40.0, 20.0], [0.0, 0.0, 1.0, 1.0]);
    s.ui_quad(&white_quad(quad_rect(60.0, 40.0, 10.0, 10.0), [1.0, 1.0, 1.0, 1.0]));
    let img = draw(&mut r, &s);
    assert_eq!(rgb(&img, 10, 10), [255, 0, 0]);
    assert_eq!(rgb(&img, 30, 25), [0, 255, 0]);
    assert_eq!(rgb(&img, 45, 35), [0, 0, 255]);
    assert_eq!(rgb(&img, 65, 45), [255, 255, 255]);
    assert_eq!(rgb(&img, 110, 25), [0, 255, 0]);
}

/// A sheared (non-rectangular) quad: the parallelogram is filled exactly, nothing outside.
#[test]
fn a_sheared_quad_is_a_parallelogram() {
    let mut r = renderer_sized(W, H);
    let mut s = Scene::new();
    let q = Corners { tl: [40.0, 20.0], tr: [120.0, 20.0], bl: [20.0, 80.0], br: [100.0, 80.0] };
    s.ui_quad(&white_quad(q, [1.0, 1.0, 0.0, 1.0]));
    let img = draw(&mut r, &s);
    assert_eq!(rgb(&img, 70, 50), [255, 255, 0]);
    // On the row y = 50.5 the left edge is at x = 30 and the right at 110.
    assert_eq!(rgb(&img, 32, 50), [255, 255, 0]);
    assert_eq!(rgb(&img, 28, 50), [0, 0, 0]);
    assert_eq!(rgb(&img, 108, 50), [255, 255, 0]);
    assert_eq!(rgb(&img, 112, 50), [0, 0, 0]);
}

fn checker(w: u32, h: u32) -> Vec<u8> {
    let mut v = Vec::new();
    for y in 0..h {
        for x in 0..w {
            let c = if (x + y) % 2 == 0 { 255 } else { 0 };
            v.extend_from_slice(&[c, c, c, 255]);
        }
    }
    v
}

/// A bright combo tint is multiplied by the graphic before clamping.
/// Packing it as an ordinary normalised colour turns both bright channels grey.
#[test]
fn bright_combo_tints_survive_vertex_packing() {
    let mut renderer = renderer_sized(W, H);
    let image = osu_render::register_ui_image([128, 128, 128, 255].repeat(16), 4, 4).unwrap();
    let mut scene = Scene::new();
    scene.ui_quad(&UiQuad::new(UiTexture::Image(image), quad_rect(8.0, 8.0, 48.0, 48.0),
        Corners::splat([0.5, 1.25, 1.5, 1.0])));
    let output = draw(&mut renderer, &scene);
    for (channel, expected) in output.get_pixel(29, 29).0.into_iter().zip([64, 160, 192]) {
        assert!(channel.abs_diff(expected) <= 1, "got {channel}, expected {expected}");
    }
}

/// Texels at 1:1 are the texels (level 0), and a picture drawn much smaller shows the mipmap average, not aliasing.
#[test]
fn textures_are_sampled_with_mipmaps() {
    let mut r = renderer_sized(W, H);
    let img = osu_render::register_ui_image(checker(64, 64), 64, 64).unwrap();
    let mut s = Scene::new();
    // 1:1 at integer position.
    s.ui_quad(&UiQuad::new(UiTexture::Image(img), quad_rect(8.0, 8.0, 64.0, 64.0), Corners::splat([1.0, 1.0, 1.0, 1.0])));
    // 8:1 minified, placed so that every pixel centre falls on a texel centre of level 0: without mipmaps each pixel would be pure black or white.
    s.ui_quad(&UiQuad::new(UiTexture::Image(img), quad_rect(100.0625, 8.0625, 8.0, 8.0), Corners::splat([1.0, 1.0, 1.0, 1.0])));
    let out = draw(&mut r, &s);
    for (px, py) in [(10u32, 10u32), (11, 10), (20, 33), (21, 33), (60, 60)] {
        let expect = if ((px - 8) + (py - 8)) % 2 == 0 { 255 } else { 0 };
        assert_eq!(rgb(&out, px, py), [expect; 3], "texel at {px},{py}");
    }
    let m = rgb(&out, 103, 11);
    assert!(m.iter().all(|c| (*c as i32 - 128).abs() <= 4), "8:1 minified checker should be mid grey, got {m:?}");
    // The picture's place in the atlas is the framework's: at least `PADDING` (24) from the page's left and top edge.
    let place = r.ui_image_place(img).unwrap();
    assert!(place.1 >= 24 && place.2 >= 24, "{place:?}");
    assert_eq!((place.3, place.4), (64, 64));
}

/// A picture over 976 pixels on a side has a texture of its own at full size (no atlas, no halving): drawn at 1:1, its texels are the
/// texels, and it takes no atlas place.
#[test]
fn a_picture_too_big_for_the_atlas_is_drawn_at_full_size() {
    let mut r = renderer_sized(W, H);
    let (w, h) = (1100u32, 1100u32);
    let mut px = Vec::with_capacity((w * h * 4) as usize);
    for _y in 0..h {
        for x in 0..w {
            let c = if x % 2 == 0 { 255 } else { 0 };
            px.extend_from_slice(&[c, c, c, 255]);
        }
    }
    let img = osu_render::register_ui_image(px, w, h).expect("a big picture registers");
    let mut s = Scene::new();
    let mut q = UiQuad::new(UiTexture::Image(img), quad_rect(8.0, 8.0, 64.0, 64.0), Corners::splat([1.0, 1.0, 1.0, 1.0]));
    q.texture_rect = Some([0.0, 0.0, 64.0 / w as f32, 64.0 / h as f32]);
    s.ui_quad(&q);
    let out = draw(&mut r, &s);
    for x in 8..16u32 {
        assert_eq!(rgb(&out, x, 30), [if (x - 8) % 2 == 0 { 255 } else { 0 }; 3], "texel column {x}");
    }
    assert_eq!(r.ui_image_place(img).map(|p| (p.3, p.4)), Some((w, h)));
    // a little minified (1.4:1, in a picture that is not square) it still reads level 0
    let mut s = Scene::new();
    let mut q = UiQuad::new(UiTexture::Image(img), quad_rect(8.0, 8.0, 96.0, 96.0), Corners::splat([1.0, 1.0, 1.0, 1.0]));
    q.texture_rect = Some([0.0, 0.0, 134.0 / w as f32, 134.0 / h as f32]);
    s.ui_quad(&q);
    let out = draw(&mut r, &s);
    let vals: Vec<u8> = (20..30).map(|x| rgb(&out, x, 30)[0]).collect();
    assert!(vals.iter().max().unwrap() - vals.iter().min().unwrap() > 60, "{vals:?}");
}

/// The inflated quad reads the atlas padding (transparent, as the framework's atlas pads) one pixel outside the picture: a
/// sprite placed half a pixel off the pixel grid gets half coverage on its edge pixel, and the pixel beyond the inflation none.
#[test]
fn inflated_textured_quad_has_a_soft_edge_from_the_padding() {
    let mut r = renderer_sized(W, H);
    let tex = osu_render::register_ui_image(vec![255u8; 16 * 16 * 4], 16, 16).unwrap();
    let mut s = Scene::new();
    // The picture's true rectangle is x 40.5..56.5, y 40.5..56.5; the quad is inflated by one pixel on each side, as
    // Sprite.EdgeSmoothness does.
    let mut q = UiQuad::new(UiTexture::Image(tex), quad_rect(39.5, 39.5, 18.0, 18.0), Corners::splat([1.0; 4]));
    q.inflation_percentage = [1.0 / 16.0, 1.0 / 16.0];
    s.ui_quad(&q);
    let img = draw(&mut r, &s);
    assert_eq!(rgb(&img, 48, 48), [255, 255, 255]);
    let edge = rgb(&img, 40, 48)[0];
    assert!(edge > 120 && edge < 136, "edge pixel half covered, got {edge}");
    assert_eq!(rgb(&img, 39, 48), [0, 0, 0]);
    assert_eq!(rgb(&img, 41, 48), [255, 255, 255]);
}

/// framework: sh_TextureWrapping.h: `Repeat` tiles the coordinates, `ClampToBorder` is transparent outside the rectangle.
#[test]
fn wrap_modes_repeat_and_clamp_to_border() {
    let mut r = renderer_sized(W, H);
    // Left half red, right half blue, 16 x 16.
    let mut px = Vec::new();
    for _y in 0..16 {
        for x in 0..16 {
            px.extend_from_slice(if x < 8 { &[255u8, 0, 0, 255] } else { &[0u8, 0, 255, 255] });
        }
    }
    let tex = osu_render::register_ui_image(px, 16, 16).unwrap();
    let mut s = Scene::new();
    // Two tiles of the picture across a 64-wide quad (texture coordinates 0..2).
    let mut q = UiQuad::new(UiTexture::Image(tex), quad_rect(10.0, 10.0, 64.0, 32.0), Corners::splat([1.0; 4]));
    q.texture_coords = Some([0.0, 0.0, 2.0, 1.0]);
    q.wrap = [Wrap::Repeat, Wrap::None];
    s.ui_quad(&q);
    // Clamp to border: coordinates 0..2 show the picture once, then nothing.
    let mut q = UiQuad::new(UiTexture::Image(tex), quad_rect(10.0, 60.0, 64.0, 32.0), Corners::splat([1.0; 4]));
    q.texture_coords = Some([0.0, 0.0, 2.0, 1.0]);
    q.wrap = [Wrap::ClampToBorder, Wrap::None];
    s.ui_quad(&q);
    let img = draw(&mut r, &s);
    // Repeat: x 10..42 first tile (red then blue), 42..74 second tile.
    assert_eq!(rgb(&img, 14, 20), [255, 0, 0]);
    assert_eq!(rgb(&img, 34, 20), [0, 0, 255]);
    assert_eq!(rgb(&img, 46, 20), [255, 0, 0]);
    assert_eq!(rgb(&img, 66, 20), [0, 0, 255]);
    // Border: first tile shows, second does not.
    assert_eq!(rgb(&img, 14, 70), [255, 0, 0]);
    assert_eq!(rgb(&img, 34, 70), [0, 0, 255]);
    assert_eq!(rgb(&img, 46, 70), [0, 0, 0]);
    assert_eq!(rgb(&img, 66, 70), [0, 0, 0]);
}

/// The masking rectangle clips textured quads too (every shape drawn inside a mask).
#[test]
fn a_mask_clips_a_textured_quad() {
    let mut r = renderer_sized(W, H);
    let tex = osu_render::register_ui_image(vec![255u8; 32 * 32 * 4], 32, 32).unwrap();
    let mut s = Scene::new();
    let c = composite(20.0, 20.0, 40.0, 40.0, 20.0, 2.0, 0.0, [0.0; 4]);
    s.composite_masking_begin(&c);
    s.ui_quad(&UiQuad::new(UiTexture::Image(tex), quad_rect(10.0, 10.0, 70.0, 70.0), Corners::splat([1.0, 0.0, 1.0, 1.0])));
    s.composite_masking_end();
    let img = draw(&mut r, &s);
    assert_eq!(rgb(&img, 40, 40), [255, 0, 255]);
    // The corner of the box is cut away by the circle.
    assert_eq!(rgb(&img, 21, 21), [0, 0, 0]);
    assert_eq!(rgb(&img, 15, 40), [0, 0, 0]);
}

/// Enough masks and edge effects that the mask table and instance buffers grow.
#[test]
fn many_masks_grow_the_buffers() {
    let mut r = renderer_sized(W, H);
    let mut s = Scene::new();
    for k in 0..300u32 {
        let (x, y) = ((k % 20) as f32 * 9.0 + 2.0, (k / 20) as f32 * 9.0 + 2.0);
        let mut c = composite(x, y, 7.0, 7.0, 2.0, 2.0, 0.0, [0.0; 4]);
        c.edge_effect = EdgeEffect { kind: EdgeEffectKind::Shadow, colour: [0.0, 0.0, 0.0, 0.5], radius: 1.0, ..Default::default() };
        s.composite_masking_begin(&c);
        s.ui_quad(&white_quad(quad_rect(x, y, 7.0, 7.0), [1.0, 1.0, 1.0, 1.0]));
        s.composite_masking_end();
    }
    let img = draw(&mut r, &s);
    assert_eq!(rgb(&img, 5, 5), [255, 255, 255]);
    assert_eq!(rgb(&img, 2 + 19 * 9 + 3, 2 + 14 * 9 + 3), [255, 255, 255]);
}
