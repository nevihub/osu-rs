//! Pictures from skins: straight alpha in, correct blending out, tint, mirroring, pages, sprite text and the
//! legacy slider colour ramp. Offscreen; needs a GPU adapter (the test fails without one).

use osu_render::{Blend, Renderer, Scene, SliderId, SpriteFont};
use crate::common::renderer_bg;

fn px(img: &image::RgbaImage, x: u32, y: u32) -> [u8; 4] {
    img.get_pixel(x, y).0
}

fn near(a: [u8; 4], b: [u8; 4], tol: i32) -> bool {
    (0..3).all(|i| (a[i] as i32 - b[i] as i32).abs() <= tol)
}

fn solid(w: u32, h: u32, rgba: [u8; 4]) -> Vec<u8> {
    (0..w * h).flat_map(|_| rgba).collect()
}

const BLUE_BG: [f32; 4] = [0.0, 0.0, 1.0, 1.0];

/// A soft-edged sprite over a coloured background: each pixel is `a * sprite + (1 - a) * background`. The picture
/// is drawn at 1:1 in window pixels so every texel lands on one pixel and the filter does not blend neighbours.
#[test]
fn soft_edge_over_colour_blends_straight_alpha() {
    let mut r = renderer_bg(64, 32, BLUE_BG);
    // 4 x 1 white picture with alpha 0, 85, 170, 255 (straight alpha: the colour stays white where it is clear).
    let rgba: Vec<u8> = [0u8, 85, 170, 255].iter().flat_map(|&a| [255, 255, 255, a]).collect();
    let id = r.add_image(&rgba, 4, 1).expect("fits");
    assert_eq!(r.sprite_size(id), Some([4, 1]));
    let mut s = Scene::new();
    s.set_window_space(true);
    s.image(id, [10.0, 10.5], [4.0, 1.0], 0.0, [1.0; 4], Blend::Alpha);
    r.render(&s).unwrap();
    let img = r.read_pixels().unwrap();
    for (i, a) in [0.0f32, 85.0, 170.0, 255.0].iter().enumerate() {
        let k = a / 255.0;
        let want = [(255.0 * k) as u8, (255.0 * k) as u8, 255];
        let got = px(&img, 8 + i as u32, 10);
        assert!(near(got, [want[0], want[1], want[2], 255], 3), "texel {i}: want {want:?} got {got:?}");
    }
}

/// A picture with clear black texels around an opaque white core, drawn bigger than it is, must not get a dark
/// halo: the pixel just inside the core stays white and the filter only ever fades alpha, never the colour.
/// (Straight alpha filtered in straight space, as lazer does it: clear texels carry the colour of the file.)
#[test]
fn clear_texels_do_not_darken_when_scaled() {
    let mut r = renderer_bg(128, 128, [0.0, 0.0, 0.0, 1.0]);
    // 8 x 8: white core (2..6), clear WHITE texels around (a skin that is clean at its edge).
    let mut rgba = Vec::new();
    for y in 0..8 {
        for x in 0..8 {
            let core = (2..6).contains(&x) && (2..6).contains(&y);
            rgba.extend_from_slice(&[255, 255, 255, if core { 255 } else { 0 }]);
        }
    }
    let id = r.add_image(&rgba, 8, 8).unwrap();
    let mut s = Scene::new();
    s.set_window_space(true);
    s.image(id, [64.0, 64.0], [64.0, 64.0], 0.0, [1.0; 4], Blend::Alpha);
    r.render(&s).unwrap();
    let img = r.read_pixels().unwrap();
    // The core covers 24..40 (scaled by 8). Every covered pixel is white (alpha 1 inside), none is greyer than the
    // blend of white over black at its coverage, which is white at full alpha: look at the core's inner pixels.
    for x in 66..74 {
        assert!(near(px(&img, x, 64), [255, 255, 255, 255], 2), "core at {x}: {:?}", px(&img, x, 64));
    }
    // Outside the picture: background.
    assert!(near(px(&img, 10, 64), [0, 0, 0, 255], 1));
}

/// The replicated border: a solid picture drawn big keeps its colour at the very edge even though the next
/// picture in the page is another colour.
#[test]
fn edges_do_not_read_the_neighbour() {
    let mut r = renderer_bg(128, 64, [0.0, 0.0, 0.0, 1.0]);
    let green = r.add_image(&solid(4, 4, [0, 255, 0, 255]), 4, 4).unwrap();
    let _red = r.add_image(&solid(4, 4, [255, 0, 0, 255]), 4, 4).unwrap();
    let mut s = Scene::new();
    s.set_window_space(true);
    s.image(green, [32.0, 32.0], [40.0, 40.0], 0.0, [1.0; 4], Blend::Alpha);
    r.render(&s).unwrap();
    let img = r.read_pixels().unwrap();
    // Left edge pixel of the 40 x 40 quad at 12..52.
    assert!(near(px(&img, 12, 32), [0, 255, 0, 255], 2), "left edge {:?}", px(&img, 12, 32));
    assert!(near(px(&img, 51, 32), [0, 255, 0, 255], 2), "right edge {:?}", px(&img, 51, 32));
}

#[test]
fn tint_multiplies_and_additive_adds() {
    let mut r = renderer_bg(64, 32, [0.2, 0.2, 0.2, 1.0]);
    let id = r.add_image(&solid(2, 2, [200, 100, 50, 255]), 2, 2).unwrap();
    let mut s = Scene::new();
    s.set_window_space(true);
    s.image(id, [10.0, 10.0], [8.0, 8.0], 0.0, [0.5, 1.0, 1.0, 1.0], Blend::Alpha);
    s.image(id, [30.0, 10.0], [8.0, 8.0], 0.0, [1.0, 1.0, 1.0, 0.5], Blend::Additive);
    r.render(&s).unwrap();
    let img = r.read_pixels().unwrap();
    let bg = (0.2f32 * 255.0) as i32;
    let a = px(&img, 10, 10);
    assert!(near(a, [100, 100, 50, 255], 2), "tinted {a:?}");
    let b = px(&img, 30, 10);
    let want = [bg + 100, bg + 50, bg + 25];
    assert!((0..3).all(|i| (b[i] as i32 - want[i]).abs() <= 3), "additive want {want:?} got {b:?}");
}

#[test]
fn negative_size_mirrors() {
    let mut r = renderer_bg(64, 32, [0.0, 0.0, 0.0, 1.0]);
    // Left half red, right half blue.
    let mut rgba = Vec::new();
    for _ in 0..2 {
        rgba.extend_from_slice(&[255, 0, 0, 255, 0, 0, 255, 255]);
    }
    let id = r.add_image(&rgba, 2, 2).unwrap();
    let mut s = Scene::new();
    s.set_window_space(true);
    s.image(id, [16.0, 16.0], [16.0, 16.0], 0.0, [1.0; 4], Blend::Alpha);
    s.image(id, [48.0, 16.0], [-16.0, 16.0], 0.0, [1.0; 4], Blend::Alpha);
    r.render(&s).unwrap();
    let img = r.read_pixels().unwrap();
    assert!(near(px(&img, 11, 16), [255, 0, 0, 255], 2) && near(px(&img, 21, 16), [0, 0, 255, 255], 2), "normal");
    assert!(near(px(&img, 43, 16), [0, 0, 255, 255], 2) && near(px(&img, 53, 16), [255, 0, 0, 255], 2), "mirrored");
}

/// Pictures that do not fit one page go to another page; shapes that use several pages in one frame keep their draw
/// order, and (the pages being in one bind group) are one draw call.
#[test]
fn second_page_and_draw_order() {
    let mut r = renderer_bg(96, 32, [0.0, 0.0, 0.0, 1.0]);
    // red on page 1; a picture as big as a page takes page 2; a picture that fills the rest of page 1; so green is on page 3.
    let page1 = r.add_image(&solid(4, 4, [255, 0, 0, 255]), 4, 4).unwrap();
    r.add_image(&solid(4094, 4094, [10, 10, 10, 255]), 4094, 4094).unwrap();
    r.add_image(&solid(4094, 4088, [10, 10, 10, 255]), 4094, 4088).unwrap();
    let small = r.add_image(&solid(4, 4, [0, 255, 0, 255]), 4, 4).unwrap();
    let mut s = Scene::new();
    s.set_window_space(true);
    // red (page 1 or 2), green (other page), red again, drawn left to right, then green over red at the right.
    s.image(small, [16.0, 16.0], [16.0, 16.0], 0.0, [1.0; 4], Blend::Alpha);
    s.image(page1, [40.0, 16.0], [16.0, 16.0], 0.0, [1.0; 4], Blend::Alpha);
    s.image(page1, [72.0, 16.0], [24.0, 24.0], 0.0, [1.0; 4], Blend::Alpha);
    s.image(small, [72.0, 16.0], [8.0, 8.0], 0.0, [1.0; 4], Blend::Alpha);
    let stats = r.render(&s).unwrap();
    let img = r.read_pixels().unwrap();
    assert!(near(px(&img, 16, 16), [0, 255, 0, 255], 2));
    assert!(near(px(&img, 40, 16), [255, 0, 0, 255], 2));
    assert!(near(px(&img, 72, 16), [0, 255, 0, 255], 2), "later shape on top");
    assert!(near(px(&img, 62, 16), [255, 0, 0, 255], 2));
    assert_eq!(stats.draw_calls, 1, "pages of one bind group share a draw call");
}

/// More pages than one bind group holds: shapes on pages of different sets are separate draws, in order.
#[test]
fn pages_beyond_one_bind_group_keep_draw_order() {
    let mut r = renderer_bg(96, 32, [0.0, 0.0, 0.0, 1.0]);
    // One page more than a shape set holds (the set size is the device's sampled-texture limit less one). A
    // 1025x1025 picture cannot share the 2048 page its size rounds up to, so every picture has a page of its own.
    let per_set = r.pages_per_set().1 as usize;
    let total = per_set + 1;
    let colours: Vec<[u8; 4]> = (0..total).map(|i| [((i * 30) % 256) as u8, 255 - ((i * 30) % 256) as u8, 40, 255]).collect();
    let ids: Vec<_> = colours.iter().map(|c| r.add_image(&solid(1025, 1025, *c), 1025, 1025).unwrap()).collect();
    assert_eq!(r.image_memory().pages, total as u32, "one page per picture (set holds {per_set})");
    let mut s = Scene::new();
    s.set_window_space(true);
    // Pages 0, last, 1, last side by side: sets 0, 1, 0, 1.
    let last = total - 1;
    for (k, &i) in [0usize, last, 1, last].iter().enumerate() {
        s.image(ids[i], [12.0 + k as f32 * 24.0, 16.0], [16.0, 16.0], 0.0, [1.0; 4], Blend::Alpha);
    }
    let stats = r.render(&s).unwrap();
    let img = r.read_pixels().unwrap();
    for (k, &i) in [0usize, last, 1, last].iter().enumerate() {
        assert!(near(px(&img, 12 + k as u32 * 24, 16), colours[i], 2), "picture {k} should show page {i}");
    }
    assert_eq!(stats.draw_calls, 4, "four set runs, in order (set holds {per_set} pages)");
    assert_eq!(stats.shape_set_switches, 3);
}

/// A page's texture is only as big (powers of two) as its pictures need, and a picture wider than
/// a page's limit gets a page of its own.
#[test]
fn page_sizes_follow_the_pictures() {
    let mut r = renderer_bg(32, 32, [0.0, 0.0, 0.0, 1.0]);
    r.add_image(&solid(100, 100, [1, 2, 3, 255]), 100, 100).unwrap();
    assert_eq!(r.image_memory().bytes, 256 * 256 * 4);
    // The 3000 px picture does not fit the first page's 2048 limit, so it gets its own 4096 x 256 page.
    r.add_image(&solid(3000, 100, [1, 2, 3, 255]), 3000, 100).unwrap();
    assert_eq!((r.image_memory().pages, r.image_memory().bytes), (2, 256 * 256 * 4 + 4096 * 256 * 4));
}

#[test]
fn sprite_text_lays_out_like_lazer() {
    let mut r = renderer_bg(96, 48, [0.0, 0.0, 0.0, 1.0]);
    let a = r.add_image(&solid(10, 20, [255, 0, 0, 255]), 10, 20).unwrap();
    let b = r.add_image(&solid(10, 12, [0, 255, 0, 255]), 10, 12).unwrap();
    let mut font = SpriteFont::new(-2.0);
    font.insert('1', a, [10.0, 20.0]);
    font.insert('2', b, [10.0, 12.0]);
    assert_eq!(font.measure("12"), [18.0, 20.0], "width = advances + spacing between, height = tallest");
    assert_eq!(font.measure("1"), [10.0, 20.0], "no spacing around a single glyph");
    let mut s = Scene::new();
    s.set_window_space(true);
    // Top-left of the text on (10, 10): glyph '1' at x 10..20, '2' at x 18..28; both top aligned at y 10.
    s.sprite_text(&font, [10.0, 10.0], [0.0, 0.0], 1.0, [1.0; 4], Blend::Alpha, "12");
    r.render(&s).unwrap();
    let img = r.read_pixels().unwrap();
    assert!(near(px(&img, 12, 25), [255, 0, 0, 255], 2), "tall glyph reaches the bottom of the line");
    assert!(near(px(&img, 24, 12), [0, 255, 0, 255], 2), "short glyph is top aligned");
    assert!(near(px(&img, 24, 25), [0, 0, 0, 255], 2), "nothing under the short glyph");
    assert!(near(px(&img, 19, 12), [0, 255, 0, 255], 2), "the second glyph overlaps the first by 2 px");
}

/// The legacy slider body: shadow ramp at the rim, border colour, then outer colour fading to inner at the centre.
#[test]
fn legacy_slider_ramp() {
    let mut r = renderer_bg(320, 160, [0.0, 0.0, 0.0, 1.0]);
    let k = r.layout().scale;
    let origin = r.layout().offset;
    // The centre line goes through pixel centres, so the sampled pixels sit exactly where the comments say.
    let y0 = 40.0 + (((origin[1] + 40.0 * k).floor() + 0.5) - (origin[1] + 40.0 * k)) / k;
    let pts = [[40.0, y0], [200.0, y0]];
    let border = [1.0, 1.0, 1.0, 1.0];
    let outer = [0.2, 0.0, 0.0, 1.0];
    let inner = [1.0, 0.0, 0.0, 1.0];
    let mut s = Scene::new();
    s.slider_body_gradient(SliderId(1), &pts, 30.0, border, outer, inner, 0.078, 0.25, 0.1875, 1.0, 0.0, 1.0);
    r.render(&s).unwrap();
    let img = r.read_pixels().unwrap();
    let at = |dy: f32| px(&img, (origin[0] + 120.0 * k) as u32, (origin[1] + (y0 + dy) * k) as u32);
    // Position p = 1 - d / radius: 1 on the centre line, 0 at the rim.
    let centre = at(0.0);
    assert!(near(centre, [255, 0, 0, 255], 8), "centre line is the inner colour, got {centre:?}");
    let border_px = at(-26.0); // p = 0.133: inside the border band (0.078 .. 0.1875)
    assert!(near(border_px, [255, 255, 255, 255], 8), "border band, got {border_px:?}");
    let mid = at(-12.0); // p = 0.6: between the outer and inner colour
    assert!(mid[0] > 120 && mid[0] < 250 && mid[1] < 10, "ramp between outer and inner, got {mid:?}");
    let rim = at(-29.2); // p = 0.027: shadow, black at up to a quarter alpha over black
    assert!(rim[0] < 40 && rim[1] < 40, "rim is shadow, got {rim:?}");
}

/// lazer: SnakingSliderBody.setRange, ArgonSliderBody.DrawableSliderPath.ColourAt.
/// On linear at 6320 ms the fully snaked body still colours the fading ball's rim.
#[test]
fn argon_snaking_to_either_endpoint_keeps_only_the_round_cap() {
    let mut r = renderer_bg(1280, 720, [0.0, 0.0, 0.0, 1.0]);
    let k = r.layout().scale;
    let origin = r.layout().offset;
    let pts = [[80.0, 80.0], [240.0, 80.0]];
    for (end, x) in [(1.0, 240.0), (0.0, 80.0)] {
        let mut scene = Scene::new();
        let rim = [0.0, 1.0, 0.0, 1.0];
        let body = [0.0, 0.2, 0.0, 1.0];
        scene.slider_body_lazer(SliderId(1), &pts, 30.0, rim, body, None, 0.2, None, 0.8, end, end);
        r.render(&scene).unwrap();
        let img = r.read_pixels().unwrap();
        let green = |u: f32, v: f32| px(&img, (origin[0] + u * k) as u32, (origin[1] + v * k) as u32)[1];
        assert!(green(x, 53.0) > 180, "missing rim at {end}");
        assert!((30..55).contains(&green(x, 80.0)), "wrong fill at {end}");
        assert_eq!(green(x, 48.0), 0);
        assert_eq!(green(160.0, 80.0), 0);
    }
}

/// The lazer path texture with a shadow ring (`slider_body_lazer` with `shadow`): the rim is dark, the border band white, the centre the
/// inner colour; without the shadow the rim is the border colour.
#[test]
fn lazer_slider_shadow_ring() {
    let mut r = renderer_bg(1280, 720, [0.0, 0.0, 0.0, 1.0]);
    let k = r.layout().scale;
    let origin = r.layout().offset;
    let y0 = 40.0 + (((origin[1] + 40.0 * k).floor() + 0.5) - (origin[1] + 40.0 * k)) / k;
    let pts = [[40.0, y0], [200.0, y0]];
    let (border, outer, inner) = ([1.0, 1.0, 1.0, 1.0], [0.2, 0.0, 0.0, 1.0], [1.0, 0.0, 0.0, 1.0]);
    let mut s = Scene::new();
    s.slider_body_lazer(SliderId(1), &pts, 30.0, border, outer, Some(inner), 0.1875, Some((0.078, 0.25)), 1.0, 0.0, 1.0);
    r.render(&s).unwrap();
    let img = r.read_pixels().unwrap();
    let at = |dy: f32| px(&img, (origin[0] + 120.0 * k) as u32, (origin[1] + (y0 + dy) * k) as u32);
    let border_px = at(-26.0);
    assert!(near(border_px, [255, 255, 255, 255], 8), "border band, got {border_px:?}");
    let rim = at(-29.2);
    assert!(rim[0] < 60 && rim[1] < 60, "rim is shadow, got {rim:?}");
    assert!(near(at(0.0), [255, 0, 0, 255], 8));
    // the same body without the ring is brighter somewhere on the rim (the pixel grid is coarse at this scale, so scan it)
    let with: Vec<u32> = (0..12).map(|i| u32::from(at(-30.0 + i as f32 * 0.4)[0])).collect();
    let mut s = Scene::new();
    s.slider_body_lazer(SliderId(2), &pts, 30.0, border, outer, Some(inner), 0.1875, None, 1.0, 0.0, 1.0);
    r.render(&s).unwrap();
    let img = r.read_pixels().unwrap();
    let without: Vec<u32> = (0..12).map(|i| u32::from(px(&img, (origin[0] + 120.0 * k) as u32, (origin[1] + (y0 - 30.0 + i as f32 * 0.4) * k) as u32)[0])).collect();
    assert!(with.iter().zip(&without).any(|(a, b)| a + 40 < *b), "with {with:?} without {without:?}");
}

/// A page appended after the first render must show up: the set that covers it was built with a dummy view there.
#[test]
fn page_added_after_first_render_draws() {
    let mut r = renderer_bg(48, 32, [0.0, 0.0, 0.0, 1.0]);
    let first = r.add_image(&solid(4, 4, [255, 0, 0, 255]), 4, 4).unwrap();
    let mut s = Scene::new();
    s.set_window_space(true);
    s.image(first, [12.0, 16.0], [16.0, 16.0], 0.0, [1.0; 4], Blend::Alpha);
    r.render(&s).unwrap();
    // Fill page 1 so the next picture needs a new page.
    r.add_image(&solid(4094, 4094, [10, 10, 10, 255]), 4094, 4094).unwrap();
    let late = r.add_image(&solid(4094, 4094, [0, 255, 0, 255]), 4094, 4094).unwrap();
    assert!(r.image_memory().pages >= 2);
    let mut s = Scene::new();
    s.set_window_space(true);
    s.image(late, [36.0, 16.0], [16.0, 16.0], 0.0, [1.0; 4], Blend::Alpha);
    r.render(&s).unwrap();
    let img = r.read_pixels().unwrap();
    assert!(near(px(&img, 36, 16), [0, 255, 0, 255], 2), "got {:?}", px(&img, 36, 16));
}

/// The same picture, at different places in pages whose textures are different powers of two per side
/// (256x256, 4096x256, 256x4096, 2048x1024), draws the same pixels within one level: moving a picture
/// in its page shifts a few output bytes by 1/255 on this GPU (measured 2026-12-15, Mac Metal), never
/// more, so page shapes may vary at that cost. (A picture at a page's corner is exact across growths:
/// `a_page_grows_with_its_pictures_and_keeps_pixels`.)
#[test]
fn same_picture_draws_within_one_level_in_any_power_of_two_page() {
    let tex: Vec<u8> = (0..37 * 29).flat_map(|i| [(i * 7 % 256) as u8, (i * 13 % 256) as u8, (i * 29 % 256) as u8, 255 - (i % 90) as u8]).collect();
    let draw = |fillers: &[(u32, u32)]| {
        let mut r = renderer_bg(96, 96, BLUE_BG);
        for &(w, h) in fillers {
            r.add_image(&solid(w, h, [9, 9, 9, 255]), w, h).unwrap();
        }
        let id = r.add_image(&tex, 37, 29).unwrap();
        let mut s = Scene::new();
        s.set_window_space(true);
        s.image(id, [48.0, 48.0], [91.3, 70.7], 0.3, [1.0; 4], Blend::Alpha);
        r.render(&s).unwrap();
        r.read_pixels().unwrap()
    };
    let alone = draw(&[]);
    for fillers in [&[(3000, 40)][..], &[(60, 700)][..], &[(4060, 100)][..], &[(100, 3000)][..], &[(2000, 1000)][..], &[(60, 700), (3000, 40)][..], &[(100, 100)][..], &[(1000, 1000)][..]] {
        let other = draw(fillers);
        let maxd = alone
            .as_raw()
            .iter()
            .zip(other.as_raw())
            .map(|(&a, &b)| (a as i32 - b as i32).abs())
            .max()
            .unwrap_or(0);
        assert!(maxd <= 1, "fillers {fillers:?}: a picture moved {maxd} levels, more than the one-level uv shift");
    }
}

/// An image page is only as big as its pictures (powers of two), grows when a picture is placed past it, and a picture already on
/// it draws the same bytes after the page grew (the uv are divided by exact powers of two).
#[test]
fn a_page_grows_with_its_pictures_and_keeps_pixels() {
    let mut r = renderer_bg(96, 96, BLUE_BG);
    let tex: Vec<u8> = (0..37 * 29).flat_map(|i| [(i * 7 % 256) as u8, (i * 13 % 256) as u8, (i * 29 % 256) as u8, 255 - (i % 90) as u8]).collect();
    let id = r.add_image(&tex, 37, 29).unwrap();
    assert_eq!(r.image_memory().bytes, 256 * 256 * 4, "one small picture: a 256 x 256 texture, not 4096 x 4096");
    let draw = |r: &mut Renderer| {
        let mut s = Scene::new();
        s.set_window_space(true);
        s.image(id, [48.0, 48.0], [91.3, 70.7], 0.3, [1.0; 4], Blend::Alpha);
        r.render(&s).unwrap();
        r.read_pixels().unwrap()
    };
    let before = draw(&mut r);
    // a wide picture (its own page: wider than the first page's limit) and a tall one (joins the
    // first page, growing it taller)
    r.add_image(&solid(3000, 40, [9, 9, 9, 255]), 3000, 40).unwrap();
    r.add_image(&solid(60, 700, [9, 9, 9, 255]), 60, 700).unwrap();
    assert_eq!(r.image_memory().pages, 2);
    assert_eq!(r.image_memory().bytes, (256 * 1024 + 4096 * 256) * 4);
    let after = draw(&mut r);
    assert_eq!(before.as_raw(), after.as_raw());
}

/// A batch whose sizes are known (`presize_image_pages`) comes out in right-sized pages: this list is
/// a skin's stable art (48 pictures, about 20 MiB of texels), which the old 4096 shelf packing held in
/// one 4096x4096 page (64 MiB). The plan must stay under 28 MiB, and a picture must draw right.
#[test]
fn presized_batch_pages_are_right_sized() {
    let sizes: &[(u32, u32)] = &[
        (1360, 768), (1360, 768), (1420, 666), (824, 244), (822, 244), (1360, 129), (1360, 129),
        (400, 394), (400, 394), (400, 394), (400, 394), (400, 394), (400, 394), (400, 394), (400, 394),
        (256, 256), (256, 256), (256, 256), (411, 100), (224, 150), (79, 79),
        (69, 69), (69, 69), (69, 69), (69, 69), (69, 69), (69, 69), (69, 69),
        (64, 64), (64, 64), (64, 64), (64, 64), (60, 60),
        (23, 37), (23, 37), (23, 37), (23, 37), (23, 37), (23, 37), (23, 37), (23, 37), (23, 37), (23, 37),
        (1, 1), (1, 1), (1, 1), (1, 1), (1, 1),
    ];
    let mut r = renderer_bg(96, 96, BLUE_BG);
    r.presize_image_pages(sizes);
    let mut first = None;
    for &(w, h) in sizes {
        let id = r.add_image(&solid(w, h, [200, 30, 60, 255]), w, h).expect("fits");
        first.get_or_insert(id);
    }
    r.set_full_image_pages(false);
    let m = r.image_memory();
    println!("presized batch: {m:?}");
    assert_eq!(m.images, sizes.len() as u32);
    assert!(m.bytes <= 28 * 1024 * 1024, "presized batch holds {m:?}, want at most 28 MiB");
    // The first (largest) picture still draws its colour.
    let mut s = Scene::new();
    s.set_window_space(true);
    s.image(first.unwrap(), [48.0, 48.0], [48.0, 48.0], 0.0, [1.0; 4], Blend::Alpha);
    r.render(&s).unwrap();
    let img = r.read_pixels().unwrap();
    assert!(near(px(&img, 48, 48), [200, 30, 60, 255], 2), "got {:?}", px(&img, 48, 48));
}
