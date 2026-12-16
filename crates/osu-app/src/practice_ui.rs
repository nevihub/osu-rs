//! Window-space controls shared by the additional practice screens.
use osu_render::{Align, Blend, Color, Corners, FontStore, Scene, UiQuad, UiTexture};
use std::cell::OnceCell;
use std::cell::RefCell;

pub const INK: Color = [0.115, 0.096, 0.15, 1.];
pub const PANEL: Color = [0.17, 0.145, 0.215, 1.];
pub const ROW: Color = [0.225, 0.19, 0.285, 1.];
pub const MUTED: Color = [0.765, 0.728, 0.85, 1.];
pub const LILAC: Color = [0.77, 0.685, 1., 1.];
pub const PINK: Color = [1., 0.4, 0.667, 1.];
pub const WHITE: Color = [1.; 4];
// lazer: OsuFont.cs OsuFont.Style (title, heading 2, body).
pub const TITLE: &str = "Torus-Alternate-Regular";
pub const HEAD: &str = "Torus-SemiBold";
pub const BODY: &str = "Torus-Regular";

thread_local! {
    static FONTS:OnceCell<Option<RefCell<FontStore>>>=const {OnceCell::new()};
}
fn load() -> Option<RefCell<FontStore>> {
    let dir = crate::skin::asset_dir()?;
    let mut fonts = FontStore::new(100.);
    fonts.add_font_files(&dir, "Fonts.Torus.Torus-Regular").ok()?;
    let _ = fonts.add_font_files(&dir, "Fonts.Torus.Torus-SemiBold");
    let _ = fonts.add_font_files(&dir, "Fonts.Torus_Alternate.Torus-Alternate-Regular");
    Some(RefCell::new(fonts))
}

pub struct Panel<'a> {
    pub scene: &'a mut Scene,
    pub origin: [f32; 2],
    pub scale: f32,
}
impl Panel<'_> {
    pub fn point(&self, x: f32, y: f32) -> [f32; 2] {
        [self.origin[0] + x * self.scale, self.origin[1] + y * self.scale]
    }
    pub fn rounded(&mut self, [x, y, w, h]: [f32; 4], radius: f32, color: Color) {
        if w <= 0. || h <= 0. {
            return;
        }
        self.scene.pill(
            self.point(x + w / 2., y + h / 2.),
            [w * self.scale, h * self.scale],
            0.,
            radius * self.scale,
            color,
            0.,
            color,
            0.,
            0.,
            Blend::Alpha,
        );
    }
    /// The anchor is at the vertical centre. Fit arbitrary device names in their column.
    pub fn label(&mut self, [x, y, width]: [f32; 3], align: Align, face: &str, size: f32, color: Color, text: &str) {
        let [x, y] = self.point(x, y);
        let size = size * self.scale;
        let width = width * self.scale;
        FONTS.with(|cache| {
            if let Some(store) = cache.get_or_init(load) {
                let mut f = store.borrow_mut();
                let mut prev = None;
                let mut advance = 0.;
                let mut supported = true;
                for ch in text.chars() {
                    let Some(g) = f.get(face, ch).or_else(|| f.get(BODY, ch)) else {
                        supported = false;
                        break;
                    };
                    if let Some(p) = prev {
                        advance += f.kerning(&g, p);
                    }
                    advance += g.x_advance;
                    prev = Some(ch);
                }
                if supported {
                    let size = size.min(width / advance.max(0.01));
                    let mut pen = x - advance
                        * size
                        * match align {
                            Align::Left => 0.,
                            Align::Center => 0.5,
                            Align::Right => 1.,
                        };
                    let mut prev = None;
                    for ch in text.chars() {
                        let Some(g) = f.get(face, ch).or_else(|| f.get(BODY, ch)) else { continue };
                        if let Some(p) = prev {
                            pen += f.kerning(&g, p) * size;
                        }
                        if let Some(img) = g.texture {
                            let x0 = pen + g.x_offset * size;
                            let y0 = y + (g.y_offset - 0.5) * size;
                            let x1 = x0 + g.width * size;
                            let y1 = y0 + g.height * size;
                            self.scene.ui_quad(&UiQuad::new(
                                UiTexture::Image(img),
                                Corners { tl: [x0, y0], tr: [x1, y0], bl: [x0, y1], br: [x1, y1] },
                                Corners::splat(color),
                            ));
                        }
                        pen += g.x_advance * size;
                        prev = Some(ch);
                    }
                    return;
                }
            }
            let size = (size * 0.84).min(width / (text.chars().count().max(1) as f32 * 0.76));
            self.scene.text([x, y - size * 0.5], size, color, align, text);
        });
    }
}
