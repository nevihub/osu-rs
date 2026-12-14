//! Text with lazer's fonts: the glyph metrics against the numbers in the font files, the glyph lookup rules of
//! `FontStore`, and glyph quads drawn offscreen (with masking). Needs lazer's extracted fonts in `.assets/lazer`
//! (see "Building" in README.md for what is not in git) and a GPU adapter; the tests fail without them.

use osu_render::{Blend, CompositeMasking, Corners, EdgeEffect, FontStore, Scene, SpriteTextPart, TexturedGlyph, UiQuad, UiTexture};
use crate::common::renderer_sized;
use std::path::PathBuf;

fn asset_dir() -> PathBuf {
    let d = crate::common::manifest_dir().join("../../.assets/lazer");
    assert!(d.join("Fonts.Torus.Torus-Regular.bin").exists(), "lazer fonts missing: expected {} (gitignored local setup)", d.display());
    d
}

fn torus() -> FontStore {
    let mut store = FontStore::new(100.0);
    for w in ["Regular", "Light", "SemiBold", "Bold"] {
        store.add_font_files(&asset_dir(), &format!("Fonts.Torus.Torus-{w}")).unwrap();
    }
    store
}

/// Numbers read out of the four `.bin` files by an independent script (Python `struct`, not this crate): the common block
/// and a weighted checksum over every character record (id, width, height, x offset, y offset, x advance) and every
/// non-zero kerning pair (first, second, amount), both in ascending order. Each file lists the pair (47, 47) twice with
/// different amounts; the later record wins (a dictionary store; LEAD: SharpFNT's rule is not in reference/upstream).
const EXPECTED: [(&str, u16, usize, u64, usize, u64); 4] = [
    ("Regular", 84, 329, 368769062558405179, 13987, 934804297880186372),
    ("Light", 84, 329, 2259913485551337290, 14034, 423723146850873291),
    ("SemiBold", 84, 329, 893641107477998787, 14256, 1745275508315226281),
    ("Bold", 84, 329, 36986697854332551, 14337, 865154346679557098),
];

fn int(v: f32) -> i128 {
    (v * 100.0).round() as i128
}

#[test]
fn glyph_metrics_and_kerning_equal_the_font_files() {
    let mut store = torus();
    for (weight, base, chars, cs, kerns, ks) in EXPECTED {
        let name = format!("Torus-{weight}");
        assert_eq!(store.common(&name).unwrap().0, base);
        let mut glyphs: Vec<TexturedGlyph> = Vec::new();
        let (mut sum, modulus) = (0i128, 1i128 << 61);
        for id in 0..=0xFFFFu32 {
            let Some(c) = char::from_u32(id) else { continue };
            if !store.has_glyph(&name, c) {
                continue;
            }
            let g = store.get(&name, c).unwrap();
            assert_eq!(g.baseline, base as f32 * (1.0f32 / 100.0), "baseline is common.base scaled");
            sum = (sum * 1000003 + id as i128 * 7 + int(g.width) * 11 + int(g.height) * 13 + int(g.x_offset) * 17 + int(g.y_offset) * 19 + int(g.x_advance) * 23) % modulus;
            glyphs.push(g);
        }
        assert_eq!(glyphs.len(), chars, "{name}: character count");
        assert_eq!(sum as u64, cs, "{name}: character records");
        let (mut ksum, mut pairs) = (0i128, 0usize);
        for a in &glyphs {
            for b in &glyphs {
                let amount = int(store.kerning(b, a.character));
                if amount != 0 {
                    pairs += 1;
                    ksum = (ksum * 1000003 + a.character as i128 * 7 + b.character as i128 * 11 + amount * 13) % modulus;
                }
            }
        }
        assert_eq!(pairs, kerns, "{name}: kerning pair count");
        assert_eq!(ksum as u64, ks, "{name}: kerning pairs");
    }
}

#[test]
fn a_few_glyphs_by_value() {
    let mut store = torus();
    let s = 1.0f32 / 100.0;
    // Torus-Regular: 'A' x 0 y 574 w 45 h 56 xoffset 3 yoffset 28 xadvance 50; ' ' w 1 h 1 xadvance 23.
    let a = store.get("Torus-Regular", 'A').unwrap();
    assert_eq!((a.width, a.height, a.x_offset, a.y_offset, a.x_advance, a.baseline), (45.0 * s, 56.0 * s, 3.0 * s, 28.0 * s, 50.0 * s, 84.0 * s));
    let sp = store.get("Torus-Regular", ' ').unwrap();
    assert_eq!((sp.width, sp.height, sp.x_advance), (1.0 * s, 1.0 * s, 23.0 * s));
    assert!(sp.is_white_space() && !a.is_white_space());
    // Kerning: A-T -5, A-V -4, T-o -7, V-A -4, f-f -2 (Regular).
    let t = store.get("Torus-Regular", 'T').unwrap();
    assert_eq!(store.kerning(&t, 'A'), -5.0 * s);
    let v = store.get("Torus-Regular", 'V').unwrap();
    assert_eq!(store.kerning(&v, 'A'), -4.0 * s);
    let o = store.get("Torus-Regular", 'o').unwrap();
    assert_eq!(store.kerning(&o, 'T'), -7.0 * s);
    assert_eq!(store.kerning(&a, 'V'), -4.0 * s);
    let f = store.get("Torus-Regular", 'f').unwrap();
    assert_eq!(store.kerning(&f, 'f'), -2.0 * s);
    assert_eq!(store.kerning(&a, 'm'), 0.0);
    // Torus-Bold 'A': w 51 h 57 xoffset 1 yoffset 27 xadvance 53.
    let b = store.get("Torus-Bold", 'A').unwrap();
    assert_eq!((b.width, b.height, b.x_offset, b.y_offset, b.x_advance), (51.0 * s, 57.0 * s, 1.0 * s, 27.0 * s, 53.0 * s));
}

/// framework: FontStore.Get(fontName, character): the first font whose name ends with the name and has the character.
#[test]
fn lookup_follows_the_font_stores_rules() {
    let mut store = torus();
    assert_eq!(store.get("Torus-Regular", 'A').unwrap().font, 0);
    assert_eq!(store.get("Torus-Bold", 'A').unwrap().font, 3);
    assert_eq!(store.get("Bold", 'A').unwrap().font, 2, "a name matches as a suffix, so \"Bold\" finds Torus-SemiBold first");
    assert_eq!(store.get("", 'A').unwrap().font, 0, "the empty name matches the first font with the character");
    assert!(store.get("Venera", 'A').is_none());
    assert!(store.get("Torus-Regular", '\u{ffff}').is_none());
    let names: Vec<&str> = store.font_names().collect();
    assert_eq!(names, ["Torus-Regular", "Torus-Light", "Torus-SemiBold", "Torus-Bold"]);
}

fn white() -> Corners<[f32; 4]> {
    Corners::splat([1.0; 4])
}

fn quad_rect(x: f32, y: f32, w: f32, h: f32) -> Corners<[f32; 2]> {
    Corners { tl: [x, y], tr: [x + w, y], bl: [x, y + h], br: [x + w, y + h] }
}

/// A glyph drawn at the size the font was made at, on whole pixels, shows the page's own pixels.
#[test]
fn a_glyph_at_native_size_shows_the_page_pixels() {
    let mut store = torus();
    let a = store.get("Torus-Regular", 'A').unwrap();
    let mut r = renderer_sized(128, 128);
    let mut s = Scene::new();
    // x 20, y 20, 45 x 56 pixels, with the one pixel of inflation SpriteText adds.
    let (x, y, w, h) = (20.0f32, 20.0f32, 45.0f32, 56.0f32);
    let mut q = UiQuad::new(UiTexture::Image(a.texture.unwrap()), quad_rect(x - 1.0, y - 1.0, w + 2.0, h + 2.0), white());
    q.inflation_percentage = [1.0 / w, 1.0 / h];
    s.ui_quad(&q);
    r.render(&s).unwrap();
    let img = r.read_pixels().unwrap();
    let page = image::open(asset_dir().join("Fonts.Torus.Torus-Regular_0.png")).unwrap().to_rgba8();
    let mut worst = 0i32;
    let mut lit = 0;
    for dy in 0..56u32 {
        for dx in 0..45u32 {
            let p = page.get_pixel(dx, 574 + dy).0;
            let alpha = p[3] as f32 / 255.0;
            let expect = [p[0], p[1], p[2]].map(|c| (c as f32 * alpha).round() as i32);
            let got = img.get_pixel(20 + dx, 20 + dy).0;
            for k in 0..3 {
                worst = worst.max((expect[k] - got[k] as i32).abs());
            }
            if got[0] > 128 {
                lit += 1;
            }
        }
    }
    assert!(worst <= 2, "worst pixel difference {worst}");
    assert!(lit > 200, "the letter has ink ({lit})");
    // Nothing leaks past the glyph's rectangle (the padding is transparent).
    assert_eq!(img.get_pixel(19, 40).0[..3], [0, 0, 0]);
    assert_eq!(img.get_pixel(66, 40).0[..3], [0, 0, 0]);
}

/// Lays a run out as TextBuilder does for one line (no fixed width, `useFontSizeAsHeight`) and draws it through
/// `ui_sprite_text` inside a rounded mask with a shadow edge effect.
#[test]
fn a_text_run_inside_a_mask_with_edge_effect() {
    let mut store = torus();
    let mut r = renderer_sized(256, 96);
    let mut s = Scene::new();
    let size = 32.0f32;
    let origin = [30.0f32, 20.0f32];
    let mut parts = Vec::new();
    let mut pen = 0.0f32;
    let mut last: Option<char> = None;
    for ch in "Test AV 123".chars() {
        let g = store.get("Torus-Regular", ch).unwrap();
        let mut kerning = 0.0;
        if let Some(l) = last {
            kerning = store.kerning(&g, l) * size;
        }
        pen += kerning;
        let (gx, gy) = (origin[0] + pen + g.x_offset * size, origin[1] + g.y_offset * size);
        let (gw, gh) = (g.width * size, g.height * size);
        pen += g.x_advance * size;
        last = Some(ch);
        if let Some(texture) = g.texture {
            // One pixel of inflation.
            parts.push(SpriteTextPart { quad: quad_rect(gx - 1.0, gy - 1.0, gw + 2.0, gh + 2.0), inflation_percentage: [1.0 / gw, 1.0 / gh], texture });
        }
    }
    let mask = CompositeMasking {
        draw_rectangle: [0.0, 0.0, 200.0, 56.0],
        matrix: [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [20.0, 10.0, 1.0]],
        matrix_inverse: [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [-20.0, -10.0, 1.0]],
        screen_space_aabb: [20, 10, 200, 56],
        corner_radius: 12.0,
        corner_exponent: 2.0,
        border_thickness: 0.0,
        border_colour: Corners::splat([0.0; 4]),
        masking_smoothness: 1.0,
        edge_effect: EdgeEffect { kind: osu_render::EdgeEffectKind::Shadow, colour: [0.0, 0.0, 0.0, 0.5], offset: [0.0, 2.0], roundness: 0.0, radius: 8.0, hollow: false },
        draw_colour: Corners::splat([1.0; 4]),
    };
    // A bright background so the shadow shows.
    s.ui_quad(&UiQuad::new(UiTexture::White, quad_rect(0.0, 0.0, 256.0, 96.0), Corners::splat([0.8, 0.8, 0.8, 1.0])));
    s.composite_masking_begin(&mask);
    s.ui_quad(&UiQuad::new(UiTexture::White, quad_rect(0.0, 0.0, 256.0, 96.0), Corners::splat([0.1, 0.2, 0.4, 1.0])));
    s.ui_sprite_text(&parts, Corners::splat([1.0, 1.0, 1.0, 1.0]), Some((Corners::splat([0.0, 0.0, 0.0, 0.5]), [0.0, 1.5])), Blend::Alpha);
    s.composite_masking_end();
    r.render(&s).unwrap();
    let img = r.read_pixels().unwrap();
    let px = |x: u32, y: u32| img.get_pixel(x, y).0;
    // Inside the mask: the dark blue fill, with white glyph ink somewhere.
    let mut ink = 0;
    for y in 20..60 {
        for x in 30..200 {
            if px(x, y)[0] > 200 && px(x, y)[2] > 200 {
                ink += 1;
            }
        }
    }
    assert!(ink > 150, "white glyph pixels ({ink})");
    // The mask's corner is rounded: the AABB corner pixel shows the background (a little shadowed), not the fill.
    assert!(px(20, 10)[0] > 150 && px(20, 10)[0] <= 204, "corner {:?}", px(20, 10));
    // Just outside the mask the shadow darkens the background (an offset of 2 puts more below).
    let below = px(100, 69);
    assert!(below[0] < 204 && below[0] > 100, "shadow below the box: {below:?}");
    // The fill itself.
    assert!(px(205, 40)[2] > 90 && px(205, 40)[0] < 40, "fill {:?}", px(205, 40));
}

/// A font whose files are missing or broken is refused when it is added, as before fonts were read lazily, so the game never
/// meets it mid-frame (review of the lazy loading, 2026-12-07).
#[test]
fn broken_font_files_are_refused_when_added() {
    let dir = std::env::temp_dir().join(format!("osu-rs-font-refuse-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let mut store = FontStore::new(1.0);
    assert!(store.add_font_files(&dir, "Fonts.Gone.Gone-Regular").is_err(), "no .bin");
    std::fs::write(dir.join("Fonts.Empty.Empty-Regular.bin"), []).unwrap();
    assert!(store.add_font_files(&dir, "Fonts.Empty.Empty-Regular").is_err(), "empty .bin");
    std::fs::write(dir.join("Fonts.NoPage.NoPage-Regular.bin"), [1u8, 2, 3]).unwrap();
    assert!(store.add_font_files(&dir, "Fonts.NoPage.NoPage-Regular").is_err(), "no page 0");
    let _ = std::fs::remove_dir_all(&dir);
}
