//! What the menu draws with: the fonts and pictures the app gives it, and a small painter on top of a `Scene`.
//!
//! Without a [`Ui`] the menu still draws: text falls back to the renderer's bundled font and the pictures are left out.

use crate::text::Fonts;
use osu_render::{Align, BmFont, Blend, Color, Scene, SpriteId};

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

/// Fonts (Torus, from lazer's resources) and pictures for the menu.
pub struct Ui {
    pub light: BmFont,
    pub regular: BmFont,
    pub semi: BmFont,
    pub bold: BmFont,
    /// A solid white star, for the difficulty stars.
    pub star: Option<Img>,
    /// Mod icons from the skin by name: `easy`, `hardrock`, `hidden`, `halftime`, `doubletime`.
    pub icons: Vec<(String, Img)>,
}

impl Ui {
    pub fn font(&self, w: Weight) -> &BmFont {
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
    pub ui: Option<&'s Ui>,
}

const ELLIPSIS: &str = "...";

impl Painter<'_> {
    /// Width of `s` at `size`.
    pub fn width(&mut self, s: &str, size: f32, w: Weight) -> f32 {
        match self.ui {
            Some(ui) => ui.font(w).width(&self.clean(s), size),
            None => {
                let px = Fonts::px(size);
                let s = self.fonts.clean(s);
                self.fonts.width(&s, px)
            }
        }
    }

    /// `s` with every character the font cannot draw replaced by `?`.
    pub fn clean(&mut self, s: &str) -> String {
        match self.ui {
            Some(ui) => {
                let f = ui.font(Weight::Regular);
                s.chars().map(|c| if c == ' ' || f.has(c) { c } else { '?' }).collect()
            }
            None => self.fonts.clean(s),
        }
    }

    /// `s` cut with an ellipsis so it fits `max_w`.
    pub fn fit(&mut self, s: &str, size: f32, w: Weight, max_w: f32) -> String {
        let s = self.clean(s);
        if self.width(&s, size, w) <= max_w {
            return s;
        }
        let ell = self.width(ELLIPSIS, size, w);
        if ell > max_w {
            return String::new();
        }
        let mut end = 0;
        for (i, c) in s.char_indices() {
            let upto = &s[..i + c.len_utf8()];
            if self.width(upto, size, w) + ell > max_w {
                break;
            }
            end = i + c.len_utf8();
        }
        let mut out = s[..end].trim_end().to_string();
        out.push_str(ELLIPSIS);
        out
    }

    /// Text with the middle of its capital letters at window y `cy`; `x` is the left, centre or right edge by `align`.
    #[allow(clippy::too_many_arguments)]
    pub fn text(&mut self, x: f32, cy: f32, size: f32, color: Color, align: Align, w: Weight, s: &str, max_w: f32) {
        if color[3] <= 0.0 || size < 1.0 {
            return;
        }
        let s = self.fit(s, size, w, max_w);
        if s.is_empty() {
            return;
        }
        match self.ui {
            Some(ui) => ui.font(w).draw_mid(self.scene, [x, cy], size, color, align, &s),
            None => {
                let px = Fonts::px(size);
                self.scene.text([x, cy - px as f32 * 0.57], px as f32, color, align, &s);
            }
        }
    }

    pub fn rect(&mut self, x: f32, y: f32, w: f32, h: f32, c: Color) {
        if w > 0.0 && h > 0.0 && c[3] > 0.0 {
            self.scene.rect([x, y], [w, h], c);
        }
    }

    /// A vertical gradient through `stops` (position 0..1, colour), drawn as thin strips.
    pub fn vgrad(&mut self, x: f32, y: f32, w: f32, h: f32, stops: &[(f32, Color)]) {
        let n = ((h / 5.0).ceil() as usize).clamp(1, 24);
        for i in 0..n {
            let t = (i as f32 + 0.5) / n as f32;
            let c = grad_at(stops, t);
            let y0 = y + h * i as f32 / n as f32;
            let y1 = y + h * (i + 1) as f32 / n as f32;
            // Strips overlap a little so no seam shows, unless they are see-through (then they would double up).
            let over = if c[3] >= 0.999 { 0.6 } else { 0.0 };
            self.rect(x, y0, w, (y1 - y0 + over).min(y + h - y0), c);
        }
    }

    pub fn pill(&mut self, x: f32, y: f32, w: f32, h: f32, corner: f32, fill: Color) {
        if fill[3] > 0.0 {
            self.scene.pill([x + w / 2.0, y + h / 2.0], [w, h], 0.0, corner, fill, 0.0, [0.0; 4], 0.0, 0.0, Blend::Alpha);
        }
    }

    /// A picture covering the rectangle (cropped to its shape, centred).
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

pub(crate) fn grad_at(stops: &[(f32, Color)], t: f32) -> Color {
    if stops.is_empty() {
        return [0.0; 4];
    }
    if t <= stops[0].0 {
        return stops[0].1;
    }
    for w in stops.windows(2) {
        if t <= w[1].0 {
            let k = (t - w[0].0) / (w[1].0 - w[0].0).max(1e-6);
            return mix(w[0].1, w[1].1, k);
        }
    }
    stops[stops.len() - 1].1
}
