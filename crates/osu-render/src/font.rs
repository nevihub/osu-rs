//! Number text made of pictures: a font whose glyphs are sprites, laid out as osu-framework's `TextBuilder` lays out
//! lazer's `LegacySpriteText`: glyphs side by side, each as wide as its picture, `spacing` added between two glyphs
//! (never before the first or after the last), every glyph's top on the top of the line, the line as tall as its tallest
//! glyph. With `fixed_width` every glyph except the excluded ones is as wide as the reference glyph and centred in
//! that width.

use crate::scene::{Blend, Color, Scene, SpriteId};

/// One glyph: its picture and the size it is drawn at, in the units of the scene (picture pixels divided by the
/// picture's `@2x` scale, as lazer's `Texture.DisplayWidth`).
#[derive(Clone, Copy, Debug)]
pub struct GlyphSprite {
    pub sprite: SpriteId,
    pub size: [f32; 2],
}

/// A set of glyph pictures with the spacing between glyphs.
#[derive(Clone, Debug, Default)]
pub struct SpriteFont {
    glyphs: Vec<(char, GlyphSprite)>,
    /// Added between two glyphs. lazer: `LegacySpriteText.Spacing = -overlap`.
    pub spacing: f32,
    /// Glyphs that are never fixed width and the glyph all others take the width of.
    fixed: Option<(char, Vec<char>)>,
}

impl SpriteFont {
    pub fn new(spacing: f32) -> Self {
        Self { glyphs: Vec::new(), spacing, fixed: None }
    }

    /// Makes the font fixed width: every glyph not in `excluded` is as wide as `reference` (lazer: `'5'` and
    /// `, . % x`).
    pub fn fixed_width(mut self, reference: char, excluded: &[char]) -> Self {
        self.fixed = Some((reference, excluded.to_vec()));
        self
    }

    pub fn insert(&mut self, ch: char, sprite: SpriteId, size: [f32; 2]) {
        self.glyphs.retain(|(c, _)| *c != ch);
        self.glyphs.push((ch, GlyphSprite { sprite, size }));
    }

    pub fn glyph(&self, ch: char) -> Option<GlyphSprite> {
        self.glyphs.iter().find(|(c, _)| *c == ch).map(|(_, g)| *g)
    }

    fn advance(&self, ch: char, g: GlyphSprite) -> f32 {
        match &self.fixed {
            Some((reference, excluded)) if !excluded.contains(&ch) => self.glyph(*reference).map_or(g.size[0], |r| r.size[0]),
            _ => g.size[0],
        }
    }

    /// Width and height of `s` at scale 1. Characters without a glyph are skipped, as lazer skips them.
    pub fn measure(&self, s: &str) -> [f32; 2] {
        let (mut w, mut h, mut n) = (0.0f32, 0.0f32, 0u32);
        for ch in s.chars() {
            let Some(g) = self.glyph(ch) else { continue };
            w += self.advance(ch, g);
            h = h.max(g.size[1]);
            n += 1;
        }
        if n > 1 {
            w += self.spacing * (n - 1) as f32;
        }
        [w, h]
    }
}

impl Scene {
    /// Draws `s` in `font`. The text box (see [`SpriteFont::measure`], times `scale`) is placed so that its point
    /// `anchor` (`[0, 0]` top left, `[1, 1]` bottom right) lies on `pos`. Everything is tinted by `color`.
    #[allow(clippy::too_many_arguments)]
    pub fn sprite_text(&mut self, font: &SpriteFont, pos: [f32; 2], anchor: [f32; 2], scale: f32, color: Color, blend: Blend, s: &str) {
        let [w, h] = font.measure(s);
        let left = pos[0] - w * scale * anchor[0];
        let top = pos[1] - h * scale * anchor[1];
        let mut pen = 0.0f32;
        let mut first = true;
        for ch in s.chars() {
            let Some(g) = font.glyph(ch) else { continue };
            if !first {
                pen += font.spacing;
            }
            first = false;
            let adv = font.advance(ch, g);
            let x = pen + (adv - g.size[0]) / 2.0;
            let center = [left + (x + g.size[0] / 2.0) * scale, top + g.size[1] / 2.0 * scale];
            let src = [0.0, 0.0, 1.0e6, 1.0e6];
            self.sprite(g.sprite, src, center, [g.size[0] * scale, g.size[1] * scale], 0.0, color, blend);
            pen += adv;
        }
    }
}
