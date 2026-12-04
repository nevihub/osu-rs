//! What the menu draws with: the pictures the app gives it, and a small painter on top of a `Scene`.
//!
//! Text is stable's Aller (see [`crate::look`]) when the font files are found, else the renderer's bundled font. Pictures
//! are stable's default skin from `.assets/stable-skin` (see [`crate::look`]); a picture that is missing is skipped or
//! drawn as a plain shape by the caller.

use crate::look::{self, StableFonts};
use crate::text::Fonts;
use osu_render::{Align, Blend, Color, FontId, Scene, SpriteId};
use std::borrow::Cow;

/// A picture the app uploaded: its id and its size in pixels.
#[derive(Clone, Copy, Debug)]
pub struct Img {
    pub id: SpriteId,
    pub size: [f32; 2],
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Weight {
    Light,
    Regular,
    Semi,
    Bold,
}

/// Fonts and pictures the app may hand over with [`crate::Menu::set_ui`]. The menu now brings stable's own fonts and
/// pictures; what is given here only adds: a `star` and the mod `icons` replace the defaults when present.
pub struct Ui {
    pub light: osu_render::BmFont,
    pub regular: osu_render::BmFont,
    pub semi: osu_render::BmFont,
    pub bold: osu_render::BmFont,
    /// A solid white star, for the difficulty stars.
    pub star: Option<Img>,
    /// Mod icons from the skin by name: `easy`, `hardrock`, `hidden`, `halftime`, `doubletime`.
    pub icons: Vec<(String, Img)>,
}

impl Ui {
    pub fn font(&self, w: Weight) -> &osu_render::BmFont {
        match w {
            Weight::Light => &self.light,
            Weight::Regular => &self.regular,
            Weight::Semi => &self.semi,
            Weight::Bold => &self.bold,
        }
    }

    pub fn icon(&self, name: &str) -> Option<Img> {
        self.icons.iter().find(|(n, _)| n == name).map(|(_, i)| *i)
    }
}

pub(crate) fn alpha(c: Color, a: f32) -> Color {
    [c[0], c[1], c[2], c[3] * a]
}

pub(crate) fn mix(a: Color, b: Color, t: f32) -> Color {
    let t = t.clamp(0.0, 1.0);
    [a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t, a[2] + (b[2] - a[2]) * t, a[3] + (b[3] - a[3]) * t]
}

pub(crate) struct Painter<'s> {
    pub scene: &'s mut Scene,
    pub fonts: &'s mut Fonts,
    pub pics: &'s mut look::PicCache,
    pub sf: Option<StableFonts>,
    /// Window pixels per base pixel (height / 768).
    pub k: f32,
    /// A string to build text in without allocating each time: take it with `std::mem::take`, put it back.
    pub tmp: String,
}

const ELLIPSIS: &str = "...";

impl Painter<'_> {
    fn font(&self, w: Weight) -> Option<FontId> {
        let f = self.sf?;
        Some(match w {
            Weight::Light => f.light,
            Weight::Regular => f.regular,
            Weight::Semi | Weight::Bold => f.bold,
        })
    }

    /// The picture called `name` (see [`look::pic`]), without taking a lock once it has been looked up.
    pub fn lookup(&mut self, name: &str) -> Option<look::Pic> {
        self.pics.get(name)
    }

    /// Width in window pixels of `s` at base size `ppem`.
    pub fn width(&mut self, s: &str, ppem: u16, w: Weight) -> f32 {
        match self.font(w) {
            Some(f) => osu_render::text_width(f, ppem, s) * self.k,
            None => {
                let s = self.fonts.clean(s);
                self.fonts.width(&s, Fonts::px(ppem as f32 * self.k))
            }
        }
    }

    /// `s` with every character no font can draw (and control characters) replaced by `?`; borrowed when nothing
    /// needed replacing.
    pub fn clean<'a>(&mut self, s: &'a str) -> Cow<'a, str> {
        match self.font(Weight::Regular) {
            Some(f) => {
                let ok = |c: char| c == ' ' || (!c.is_control() && osu_render::font_has(f, c));
                if s.chars().all(ok) {
                    Cow::Borrowed(s)
                } else {
                    Cow::Owned(s.chars().map(|c| if ok(c) { c } else { '?' }).collect())
                }
            }
            None => {
                let c = self.fonts.clean(s);
                if c == s { Cow::Borrowed(s) } else { Cow::Owned(c) }
            }
        }
    }

    /// `s` cut with an ellipsis so it fits `max_w` window pixels. One pass over the characters: the cut is the longest
    /// prefix whose width plus the ellipsis fits, found by adding advances up (in the order, and so with the rounding,
    /// of `width` on each prefix).
    pub fn fit<'a>(&mut self, s: &'a str, ppem: u16, w: Weight, max_w: f32) -> Cow<'a, str> {
        let s = self.clean(s);
        let font = self.font(w);
        let (k, px) = (self.k, Fonts::px(ppem as f32 * self.k));
        // Window width of a run of base advances (stable font: scaled once at the end) or of pixel advances.
        let scale = if font.is_some() { k } else { 1.0 };
        let mut total = 0.0f32;
        for c in s.chars() {
            total += self.advance(font, ppem, px, c);
        }
        if total * scale <= max_w {
            return s;
        }
        let mut ell = 0.0f32;
        for c in ELLIPSIS.chars() {
            ell += self.advance(font, ppem, px, c);
        }
        let ell = ell * scale;
        if ell > max_w {
            return Cow::Borrowed("");
        }
        let (mut end, mut sum) = (0, 0.0f32);
        for (i, c) in s.char_indices() {
            sum += self.advance(font, ppem, px, c);
            if sum * scale + ell > max_w {
                break;
            }
            end = i + c.len_utf8();
        }
        let mut out = s[..end].trim_end().to_string();
        out.push_str(ELLIPSIS);
        Cow::Owned(out)
    }

    /// Advance of one character: base pixels in the stable font, window pixels in the bundled one.
    fn advance(&mut self, font: Option<FontId>, ppem: u16, px: u16, c: char) -> f32 {
        match font {
            Some(f) => osu_render::char_advance(f, ppem, c),
            None => self.fonts.advance(c, px),
        }
    }

    /// Text at base size `ppem`, `x` the left, centre or right end (by `align`) and `baseline` the window y of the
    /// baseline.
    #[allow(clippy::too_many_arguments)]
    pub fn st(&mut self, x: f32, baseline: f32, ppem: u16, color: Color, align: Align, w: Weight, s: &str, max_w: f32) {
        if color[3] <= 0.0 {
            return;
        }
        let s = self.fit(s, ppem, w, max_w);
        if s.is_empty() {
            return;
        }
        match self.font(w) {
            Some(f) => self.scene.stable_text(f, ppem, self.k, [x, baseline], color, align, &s),
            None => {
                let px = Fonts::px(ppem as f32 * self.k);
                self.scene.text([x, baseline - px as f32 * 0.8], px as f32, color, align, &s);
            }
        }
    }

    pub fn rect(&mut self, x: f32, y: f32, w: f32, h: f32, c: Color) {
        if w > 0.0 && h > 0.0 && c[3] > 0.0 {
            self.scene.rect([x, y], [w, h], c);
        }
    }

    pub fn pill(&mut self, x: f32, y: f32, w: f32, h: f32, corner: f32, fill: Color) {
        if fill[3] > 0.0 {
            self.scene.pill([x + w / 2.0, y + h / 2.0], [w, h], 0.0, corner, fill, 0.0, [0.0; 4], 0.0, 0.0, Blend::Alpha);
        }
    }

    /// Picture `name` with its top left at `(x, y)`, drawn `scale` times its base size times `k`. Returns its drawn size,
    /// or `None` when there is no such picture.
    pub fn pic(&mut self, name: &str, x: f32, y: f32, scale: f32, color: Color) -> Option<[f32; 2]> {
        let p = self.lookup(name)?;
        let size = [p.size[0] * scale * self.k, p.size[1] * scale * self.k];
        self.scene.lazy_image(p.img, [x + size[0] / 2.0, y + size[1] / 2.0], size, color);
        Some(size)
    }

    /// Picture `name` stretched over the rectangle.
    pub fn pic_rect(&mut self, name: &str, x: f32, y: f32, w: f32, h: f32, color: Color) -> bool {
        match self.lookup(name) {
            Some(p) => {
                self.scene.lazy_image(p.img, [x + w / 2.0, y + h / 2.0], [w, h], color);
                true
            }
            None => false,
        }
    }

    /// Picture `name` centred on `(cx, cy)`, drawn at `scale` times its base size times `k`.
    pub fn pic_centered(&mut self, name: &str, cx: f32, cy: f32, scale: f32, color: Color) -> bool {
        match self.lookup(name) {
            Some(p) => {
                let size = [p.size[0] * scale * self.k, p.size[1] * scale * self.k];
                self.scene.lazy_image(p.img, [cx, cy], size, color);
                true
            }
            None => false,
        }
    }

    /// A slot picture covering the rectangle (cropped to its shape, centred).
    pub fn cover(&mut self, img: Img, x: f32, y: f32, w: f32, h: f32, color: Color) {
        let ia = img.size[0] / img.size[1];
        let ra = w / h;
        let src = if ia > ra {
            let sw = img.size[1] * ra;
            [(img.size[0] - sw) / 2.0, 0.0, sw, img.size[1]]
        } else {
            let sh = img.size[0] / ra;
            [0.0, (img.size[1] - sh) / 2.0, img.size[0], sh]
        };
        self.scene.sprite(img.id, src, [x + w / 2.0, y + h / 2.0], [w, h], 0.0, color, Blend::Alpha);
    }
}
