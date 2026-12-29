//! Text from a BMFont (binary, version 3) with its glyph page as a picture. Made for the Torus fonts of lazer's
//! resources, which the app reads from its local asset folder at run time (their licence does not allow shipping them).
//!
//! The page is uploaded once at full size and again at 1/2, 1/4 and 1/8 size, so small text is drawn from a picture
//! that is close to its size instead of being shrunk 8 times by the sampler. Layout follows osu-framework's
//! `TextBuilder`: a glyph's top is `yoffset` below the top of the line box, the pen advances by `xadvance`, kerning
//! pairs apply.

use crate::packed_alpha::PackedAlpha;
use crate::scene::{Align, Blend, Color, Scene, SpriteId};
use crate::Renderer;
use std::collections::HashMap;

#[derive(Clone, Copy, Debug)]
struct BmGlyph {
    /// x, y, w, h in page pixels at full size.
    src: [f32; 4],
    xoff: f32,
    yoff: f32,
    xadv: f32,
}

/// Glyph metrics from a `.bin` file. Needs no window.
#[derive(Clone, Debug, Default)]
pub struct BmMetrics {
    glyphs: HashMap<char, BmGlyph>,
    kern: HashMap<(char, char), f32>,
    /// The size the font was made at (pixels); a draw size divided by it is the scale.
    size: f32,
    /// Distance from the top of a line to the baseline at `size`.
    base: f32,
    line: f32,
    cap_top: f32,
}

impl BmMetrics {
    pub fn parse(bin: &[u8]) -> Option<Self> {
        if bin.len() < 4 || &bin[..3] != b"BMF" {
            return None;
        }
        let mut m = BmMetrics { size: 100.0, ..Default::default() };
        let (mut chars, mut kerns): (Option<&[u8]>, Option<&[u8]>) = (None, None);
        let mut p = 4;
        while p + 5 <= bin.len() {
            let kind = bin[p];
            let len = u32::from_le_bytes(bin[p + 1..p + 5].try_into().ok()?) as usize;
            let block = bin.get(p + 5..p + 5 + len)?;
            let i16at = |b: &[u8], i: usize| -> Option<f32> { Some(f32::from(i16::from_le_bytes(b.get(i..i + 2)?.try_into().ok()?))) };
            match kind {
                1 => m.size = i16at(block, 0)?.abs(),
                2 => {
                    m.line = i16at(block, 0)?;
                    m.base = i16at(block, 2)?;
                }
                4 => chars = Some(block),
                5 => kerns = Some(block),
                _ => {}
            }
            p += 5 + len;
        }
        for c in chars?.as_chunks::<20>().0.iter() {
            let id = u32::from_le_bytes(c[0..4].try_into().ok()?);
            let Some(ch) = char::from_u32(id) else { continue };
            let u = |i: usize| f32::from(u16::from_le_bytes([c[i], c[i + 1]]));
            let s = |i: usize| f32::from(i16::from_le_bytes([c[i], c[i + 1]]));
            m.glyphs.insert(ch, BmGlyph { src: [u(4), u(6), u(8), u(10)], xoff: s(12), yoff: s(14), xadv: s(16) });
        }
        for k in kerns.unwrap_or(&[]).as_chunks::<10>().0.iter() {
            let a = char::from_u32(u32::from_le_bytes(k[0..4].try_into().ok()?));
            let b = char::from_u32(u32::from_le_bytes(k[4..8].try_into().ok()?));
            if let (Some(a), Some(b)) = (a, b) {
                m.kern.insert((a, b), f32::from(i16::from_le_bytes([k[8], k[9]])));
            }
        }
        m.cap_top = m.glyphs.get(&'H').map_or(m.base * 0.25, |g| g.yoff);
        Some(m)
    }

    pub fn has(&self, c: char) -> bool {
        self.glyphs.contains_key(&c)
    }

    /// Width of `s` at font size `size`. Characters the font lacks are skipped.
    pub fn width(&self, s: &str, size: f32) -> f32 {
        let k = size / self.size;
        let mut w = 0.0;
        let mut prev: Option<char> = None;
        for c in s.chars() {
            let Some(g) = self.glyphs.get(&c) else { continue };
            if let Some(p) = prev {
                w += self.kern.get(&(p, c)).copied().unwrap_or(0.0) * k;
            }
            w += g.xadv * k;
            prev = Some(c);
        }
        w
    }

    /// Distance from the top of the line box to the middle of a capital letter, at font size `size`.
    pub fn cap_mid(&self, size: f32) -> f32 {
        (self.cap_top + self.base) / 2.0 * size / self.size
    }

    /// Height of the line box at font size `size`.
    pub fn line_height(&self, size: f32) -> f32 {
        self.line * size / self.size
    }
}

#[cfg(test)]
#[path = "bmfont_tests.rs"]
mod tests;

/// A font ready to draw: its metrics and the page pictures.
#[derive(Clone)]
pub struct BmFont {
    pub metrics: BmMetrics,
    /// (scale, picture) from full size down.
    levels: Vec<(f32, SpriteId)>,
}

/// A font's metrics and page pictures, decoded but not uploaded. Needs no `Renderer`, so it can be made on any thread
/// while the window and the renderer are still being created; `BmFont::upload` then costs only the copies to the GPU.
pub struct BmFontData {
    metrics: BmMetrics,
    /// (scale, width, height, alpha of the white pixels) from full size down.
    levels: Vec<(f32, u32, u32, PackedAlpha)>,
}

impl BmFontData {
    /// Parses `bin` and decodes `page_png` (grey with alpha: only the alpha is used, as white), then makes the three
    /// smaller pictures (Lanczos, one thread each).
    pub fn decode(bin: &[u8], page_png: &[u8]) -> Option<Self> {
        let metrics = BmMetrics::parse(bin)?;
        let page = image::load_from_memory(page_png).ok()?.into_rgba8();
        let (w, h) = page.dimensions();
        let make = |scale: f32| -> (f32, u32, u32, PackedAlpha) {
            let (lw, lh) = (((w as f32 * scale).round() as u32).max(1), ((h as f32 * scale).round() as u32).max(1));
            let small = (scale != 1.0).then(|| image::imageops::resize(&page, lw, lh, image::imageops::FilterType::Lanczos3));
            let img = small.as_ref().unwrap_or(&page);
            (scale, lw, lh, PackedAlpha::new(lw as usize, img.pixels().map(|px| px.0[3])))
        };
        let levels = std::thread::scope(|s| {
            let small: Vec<_> = [0.5f32, 0.25, 0.125].into_iter().map(|sc| s.spawn(move || make(sc))).collect();
            let mut v = vec![make(1.0)];
            for t in small {
                v.push(t.join().ok()?);
            }
            Some(v)
        })?;
        Some(BmFontData { metrics, levels })
    }
}

impl BmFont {
    /// Parses `bin`, decodes `page_png` and uploads it: `BmFontData::decode` then `upload`.
    pub fn load(r: &mut Renderer, bin: &[u8], page_png: &[u8]) -> Option<Self> {
        Self::upload(r, &BmFontData::decode(bin, page_png)?)
    }

    /// Uploads decoded pictures. Can be called again for each window's renderer.
    pub fn upload(r: &mut Renderer, data: &BmFontData) -> Option<Self> {
        let mut levels = Vec::new();
        for (scale, w, h, alpha) in &data.levels {
            levels.push((*scale, r.add_image(&alpha.white(), *w, *h)?));
        }
        Some(BmFont { metrics: data.metrics.clone(), levels })
    }

    pub fn has(&self, c: char) -> bool {
        self.metrics.has(c)
    }

    pub fn width(&self, s: &str, size: f32) -> f32 {
        self.metrics.width(s, size)
    }

    /// Draws `s` at font size `size` with the top of its line box at `pos[1]`; `pos[0]` is the left, centre or right edge
    /// by `align`.
    pub fn draw(&self, scene: &mut Scene, pos: [f32; 2], size: f32, color: Color, align: Align, s: &str) {
        let m = &self.metrics;
        let k = size / m.size;
        let total = m.width(s, size);
        let mut pen = match align {
            Align::Left => pos[0],
            Align::Center => pos[0] - total / 2.0,
            Align::Right => pos[0] - total,
        };
        // The smallest picture that is still at least as big as the drawn size.
        let (lscale, sprite) = self.levels.iter().rev().find(|(sc, _)| *sc >= k).copied().unwrap_or(self.levels[0]);
        let mut prev: Option<char> = None;
        for c in s.chars() {
            let Some(g) = m.glyphs.get(&c) else { continue };
            if let Some(p) = prev {
                pen += m.kern.get(&(p, c)).copied().unwrap_or(0.0) * k;
            }
            if g.src[2] > 0.0 && g.src[3] > 0.0 {
                let (gw, gh) = (g.src[2] * k, g.src[3] * k);
                let center = [pen + g.xoff * k + gw / 2.0, pos[1] + g.yoff * k + gh / 2.0];
                let src = [g.src[0] * lscale, g.src[1] * lscale, g.src[2] * lscale, g.src[3] * lscale];
                scene.sprite(sprite, src, center, [gw, gh], 0.0, color, Blend::Alpha);
            }
            pen += g.xadv * k;
            prev = Some(c);
        }
    }

    /// Like `draw`, but `pos[1]` is the middle of the capital letters instead of the top of the line box.
    pub fn draw_mid(&self, scene: &mut Scene, pos: [f32; 2], size: f32, color: Color, align: Align, s: &str) {
        self.draw(scene, [pos[0], pos[1] - self.metrics.cap_mid(size)], size, color, align, s);
    }
}
