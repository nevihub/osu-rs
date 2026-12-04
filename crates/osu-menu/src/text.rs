//! Text measuring that matches what `osu-render` draws, and the cuts that keep text inside its box.
//!
//! The renderer draws every string with one bundled font (DejaVu Sans Bold) at `round(size)` pixels, each glyph
//! advancing by the font's advance width, with no kerning. This module measures the same way with the same font bytes.
//! A character the font has no glyph for would be drawn as an empty box (or nothing), so [`Fonts::clean`] swaps it for
//! `?` first.

use std::cell::OnceCell;
use std::collections::HashMap;

const FONT_BYTES: &[u8] = include_bytes!("../../osu-render/assets/DejaVuSans-Bold.ttf");

/// What replaces a character the font cannot draw.
pub const REPLACEMENT: char = '?';
const ELLIPSIS: char = '\u{2026}';

pub struct Fonts {
    /// Parsed on first use: a menu drawn with Aller never measures with this font.
    font: OnceCell<fontdue::Font>,
    advances: HashMap<(char, u16), f32>,
    drawable: HashMap<char, bool>,
}

impl Default for Fonts {
    fn default() -> Self {
        Self::new()
    }
}

impl Fonts {
    pub fn new() -> Self {
        Self { font: OnceCell::new(), advances: HashMap::new(), drawable: HashMap::new() }
    }

    fn font(font: &OnceCell<fontdue::Font>) -> &fontdue::Font {
        font.get_or_init(|| fontdue::Font::from_bytes(FONT_BYTES, fontdue::FontSettings::default()).expect("bundled font parses"))
    }

    /// The pixel size the renderer will use for a requested size.
    pub fn px(size: f32) -> u16 {
        size.round().clamp(1.0, 512.0) as u16
    }

    fn is_drawable(&mut self, ch: char) -> bool {
        if ch == ' ' {
            return true;
        }
        if ch.is_control() {
            return false;
        }
        let font = Self::font(&self.font);
        *self.drawable.entry(ch).or_insert_with(|| font.lookup_glyph_index(ch) != 0)
    }

    /// `s` with every character the font cannot draw (and control characters) replaced by `?`.
    pub fn clean(&mut self, s: &str) -> String {
        s.chars().map(|c| if self.is_drawable(c) { c } else { REPLACEMENT }).collect()
    }

    pub fn advance(&mut self, ch: char, px: u16) -> f32 {
        let font = Self::font(&self.font);
        *self.advances.entry((ch, px)).or_insert_with(|| font.metrics(ch, px as f32).advance_width)
    }

    /// Width in pixels of `s` drawn at `px`. `s` should be [`clean`](Self::clean) already.
    pub fn width(&mut self, s: &str, px: u16) -> f32 {
        s.chars().map(|c| self.advance(c, px)).sum()
    }

    /// `s` cleaned and cut with an ellipsis so that it is at most `max_w` pixels wide at `px`. When even the
    /// ellipsis does not fit the result is empty.
    pub fn fit(&mut self, s: &str, px: u16, max_w: f32) -> String {
        let s = self.clean(s);
        if self.width(&s, px) <= max_w {
            return s;
        }
        let ell = self.advance(ELLIPSIS, px);
        if ell > max_w {
            return String::new();
        }
        let mut w = ell;
        let mut end = 0;
        for (i, c) in s.char_indices() {
            let a = self.advance(c, px);
            if w + a > max_w {
                break;
            }
            w += a;
            end = i + c.len_utf8();
        }
        let mut out = s[..end].trim_end().to_string();
        out.push(ELLIPSIS);
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn clean_replaces_undrawable() {
        let mut f = Fonts::new();
        assert_eq!(f.clean("Hello wörld"), "Hello wörld");
        assert_eq!(f.clean("パリ x"), "?? x");
        assert_eq!(f.clean("a\tb"), "a?b");
    }

    #[test]
    fn fit_cuts_with_ellipsis_and_respects_width() {
        let mut f = Fonts::new();
        let long = "A very long song title that cannot possibly fit in this narrow space";
        let full = f.width(long, 16);
        for max in [30.0, 80.0, 150.0, full - 1.0] {
            let cut = f.fit(long, 16, max);
            assert!(f.width(&cut, 16) <= max, "{cut:?} too wide for {max}");
            assert!(cut.ends_with('\u{2026}'), "{cut:?}");
            assert!(cut.len() > 1 || max < 40.0);
        }
        assert_eq!(f.fit(long, 16, full), long);
        assert_eq!(f.fit("short", 16, 500.0), "short");
        assert_eq!(f.fit(long, 16, 3.0), "");
    }

    #[test]
    fn fit_keeps_char_boundaries() {
        let mut f = Fonts::new();
        let cut = f.fit("ééééééééééééé", 20, 60.0);
        assert!(cut.ends_with('\u{2026}') && f.width(&cut, 20) <= 60.0);
    }
}
