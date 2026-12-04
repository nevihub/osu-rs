//! What the menu, pause, fail and results screens draw with: Torus fonts (read from the local asset folder), a solid
//! star made here, and pictures of the user's skin (with lazer's classic skin as the fall-back) for rank letters,
//! judgement icons and mod icons.
//!
//! The skin files are read once per process; each window uploads them again to its own renderer.

use osu_menu::Img;
use osu_render::{Align, BmFont, Color, Renderer, Scene};
use osu_skin::{SkinStack, Texture};
use std::collections::HashMap;
use std::sync::{Arc, OnceLock};

/// Skin pictures the screens use.
const SKIN_PICTURES: &[&str] = &[
    "selection-mod-easy",
    "selection-mod-hardrock",
    "selection-mod-hidden",
    "selection-mod-halftime",
    "selection-mod-doubletime",
    "ranking-X",
    "ranking-XH",
    "ranking-S",
    "ranking-SH",
    "ranking-A",
    "ranking-B",
    "ranking-C",
    "ranking-D",
    "ranking-title",
    "ranking-perfect",
    "hit300",
    "hit100",
    "hit50",
    "hit0",
];

fn skin_pictures() -> &'static HashMap<&'static str, Arc<Texture>> {
    static CACHE: OnceLock<HashMap<&'static str, Arc<Texture>>> = OnceLock::new();
    CACHE.get_or_init(|| {
        let mut out = HashMap::new();
        let Ok(Some(p)) = crate::legacy::pick(None) else { return out };
        let stack = SkinStack::new(p.user, p.fallback);
        for name in SKIN_PICTURES {
            if let Ok(Some(t)) = stack.texture(name)
                && !t.value.is_placeholder()
            {
                out.insert(*name, t.value);
            }
        }
        out
    })
}

pub struct UiFonts {
    pub light: BmFont,
    pub regular: BmFont,
    pub semi: BmFont,
    pub bold: BmFont,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum W {
    Light,
    Regular,
    Semi,
    Bold,
}

/// One window's uploaded fonts and pictures.
pub struct UiAssets {
    pub fonts: Option<UiFonts>,
    pub star: Option<Img>,
    /// Skin pictures by name; `size` is the size to draw at (pixels over the picture's `@2x` scale).
    pub tex: HashMap<&'static str, Img>,
}

fn load_font(r: &mut Renderer, dir: &std::path::Path, name: &str) -> Option<BmFont> {
    let bin = std::fs::read(dir.join(format!("Fonts.Torus.{name}.bin"))).ok()?;
    let png = std::fs::read(dir.join(format!("Fonts.Torus.{name}_0.png"))).ok()?;
    BmFont::load(r, &bin, &png)
}

/// A solid white five-pointed star, 64 x 64, with soft edges.
fn star_pixels() -> Vec<u8> {
    const N: usize = 64;
    let pts: Vec<[f32; 2]> = (0..10)
        .map(|i| {
            let a = -std::f32::consts::FRAC_PI_2 + i as f32 * std::f32::consts::PI / 5.0;
            let r = if i % 2 == 0 { 31.0 } else { 12.5 };
            [32.0 + r * a.cos(), 33.5 + r * a.sin()]
        })
        .collect();
    let inside = |x: f32, y: f32| {
        let mut c = false;
        let mut j = pts.len() - 1;
        for i in 0..pts.len() {
            let (a, b) = (pts[i], pts[j]);
            if (a[1] > y) != (b[1] > y) && x < (b[0] - a[0]) * (y - a[1]) / (b[1] - a[1]) + a[0] {
                c = !c;
            }
            j = i;
        }
        c
    };
    let mut out = vec![255u8; N * N * 4];
    for y in 0..N {
        for x in 0..N {
            let mut hit = 0;
            for sy in 0..4 {
                for sx in 0..4 {
                    if inside(x as f32 + (sx as f32 + 0.5) / 4.0, y as f32 + (sy as f32 + 0.5) / 4.0) {
                        hit += 1;
                    }
                }
            }
            out[(y * N + x) * 4 + 3] = (hit * 255 / 16) as u8;
        }
    }
    out
}

impl UiAssets {
    pub fn load(r: &mut Renderer) -> UiAssets {
        let fonts = crate::skin::asset_dir().and_then(|dir| {
            Some(UiFonts {
                light: load_font(r, &dir, "Torus-Light")?,
                regular: load_font(r, &dir, "Torus-Regular")?,
                semi: load_font(r, &dir, "Torus-SemiBold")?,
                bold: load_font(r, &dir, "Torus-Bold")?,
            })
        });
        if fonts.is_none() {
            eprintln!("ui: the Torus fonts are not in .assets/lazer; text uses the bundled font");
        }
        let star = r.add_image(&star_pixels(), 64, 64).map(|id| Img { id, size: [64.0, 64.0] });
        let mut tex = HashMap::new();
        for (name, t) in skin_pictures() {
            if let Some(id) = r.add_image(&t.rgba, t.width, t.height) {
                tex.insert(*name, Img { id, size: [t.display_width(), t.display_height()] });
            }
        }
        UiAssets { fonts, star, tex }
    }

    /// The menu's fonts and pictures. `None` without the fonts.
    pub fn menu_ui(&self) -> Option<osu_menu::Ui> {
        let f = self.fonts.as_ref()?;
        let icons = [("easy", "selection-mod-easy"), ("hardrock", "selection-mod-hardrock"), ("hidden", "selection-mod-hidden"), ("halftime", "selection-mod-halftime"), ("doubletime", "selection-mod-doubletime")]
            .iter()
            .filter_map(|(n, f)| self.tex.get(f).map(|i| (n.to_string(), *i)))
            .collect();
        Some(osu_menu::Ui { light: f.light.clone(), regular: f.regular.clone(), semi: f.semi.clone(), bold: f.bold.clone(), star: self.star, icons })
    }

    fn font(&self, w: W) -> Option<&BmFont> {
        let f = self.fonts.as_ref()?;
        Some(match w {
            W::Light => &f.light,
            W::Regular => &f.regular,
            W::Semi => &f.semi,
            W::Bold => &f.bold,
        })
    }

    /// Text with the middle of its capitals at window y `cy`.
    #[allow(clippy::too_many_arguments)]
    pub fn text(&self, scene: &mut Scene, x: f32, cy: f32, size: f32, color: Color, align: Align, w: W, s: &str) {
        match self.font(w) {
            Some(f) => {
                let clean: String = s.chars().map(|c| if c == ' ' || f.has(c) { c } else { '?' }).collect();
                f.draw_mid(scene, [x, cy], size, color, align, &clean);
            }
            None => scene.text([x, cy - size * 0.57], size, color, align, s),
        }
    }

    pub fn width(&self, size: f32, w: W, s: &str) -> f32 {
        match self.font(w) {
            Some(f) => f.width(s, size),
            None => s.chars().count() as f32 * size * 0.62,
        }
    }
}
