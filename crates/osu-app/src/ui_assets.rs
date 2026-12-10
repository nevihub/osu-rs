//! What the menu, pause, fail and results screens draw with: Torus fonts (read from the local asset folder), a solid
//! star made here, and pictures of the user's skin (with lazer's classic skin as the fall-back) for rank letters,
//! judgement icons and mod icons.
//!
//! The skin files are read once per process; each window uploads them again to its own renderer.

use osu_menu::Img;
use osu_render::{Align, BmFont, BmFontData, Color, Renderer, Scene};
use osu_skin::{SkinStack, Texture};
use std::cell::Cell;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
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
    "hit300g",
    "hit100k",
    // The results screen's panel, graph, labels, buttons and two mod icons the menu list lacks.
    "ranking-panel",
    "ranking-graph",
    "ranking-maxcombo",
    "ranking-accuracy",
    "pause-retry",
    "pause-replay",
    "selection-mod-nofail",
    "selection-mod-autoplay",
];

/// The characters of the skin's score font the results screen draws.
pub const SCORE_GLYPHS: &str = "0123456789,.%x";

/// Most frames of the skin's animated `menu-back` button that are looked for.
const BACK_FRAMES_MAX: usize = 120;

/// What the skin stack gave: pictures by name, the names the user's own skin supplies (not its fall-back), the score
/// font's glyphs and the `menu-back` frames.
struct SkinArt {
    pics: HashMap<&'static str, Arc<Texture>>,
    user: std::collections::HashSet<&'static str>,
    glyphs: HashMap<char, Arc<Texture>>,
    back: Vec<Arc<Texture>>,
}

/// Skin pictures only the song menu draws (it takes them through `osu_menu::set_skin_picture`).
const MENU_PICTURES: &[&str] = &[
    "star",
    "star2",
    "cursor",
    "cursormiddle",
    "selection-mod-easy",
    "selection-mod-nofail",
    "selection-mod-halftime",
    "selection-mod-hardrock",
    "selection-mod-suddendeath",
    "selection-mod-doubletime",
    "selection-mod-hidden",
    "selection-mod-flashlight",
    "selection-mod-relax",
    "selection-mod-relax2",
    "selection-mod-spunout",
    "selection-mod-autoplay",
    "selection-mod-scorev2",
];

/// The skin's pictures by name. A 1 x 1 picture is a skin hiding the element on purpose; for the screens that is the
/// same as no picture (the stable art or a drawn shape stands in), except `cursormiddle`, which skins hide so often
/// that the hiding is kept.
fn skin_art() -> &'static SkinArt {
    static CACHE: OnceLock<SkinArt> = OnceLock::new();
    CACHE.get_or_init(|| {
        let mut art = SkinArt { pics: HashMap::new(), user: Default::default(), glyphs: HashMap::new(), back: Vec::new() };
        // `OSU_RS_UI_SKIN` (test hook): a skin folder or name for these pictures instead of lazer's selected skin.
        let choice = std::env::var("OSU_RS_UI_SKIN").ok();
        let Ok(Some(p)) = crate::legacy::pick(choice.as_deref()) else { return art };
        let stack = SkinStack::new(p.user, p.fallback);
        for name in SKIN_PICTURES.iter().chain(MENU_PICTURES) {
            if art.pics.contains_key(name) {
                continue;
            }
            if let Ok(Some(t)) = stack.texture(name)
                && (!t.value.is_placeholder() || *name == "cursormiddle")
            {
                if t.layer == 0 {
                    art.user.insert(*name);
                }
                art.pics.insert(*name, t.value);
            }
        }
        // lazer: LegacyGlyphStore: the score font's glyph is `<ScorePrefix>-<char>`.
        let prefix = stack.font(osu_skin::Font::Score).prefix;
        for c in SCORE_GLYPHS.chars() {
            if let Ok(Some(g)) = stack.glyph(&prefix, c, None) {
                art.glyphs.insert(c, g.value);
            }
        }
        // `menu-back-0`, `menu-back-1`, ... until one is missing.
        for i in 0..BACK_FRAMES_MAX {
            match stack.texture(&format!("menu-back-{i}")) {
                Ok(Some(t)) => art.back.push(t.value),
                _ => break,
            }
        }
        art
    })
}

fn skin_pictures() -> &'static HashMap<&'static str, Arc<Texture>> {
    &skin_art().pics
}

/// Reads the skin's pictures on a helper thread, so that it overlaps with the window and GPU start-up (the first
/// caller of [`skin_pictures`] would otherwise do it on the window thread).
pub fn warm_up() {
    warm_up_with_backend(osu_render::RenderConfig::default().backend);
}

/// The song menu's warm-up: under Presentation=Lazer only the GPU instance and adapter are prewarmed. The stable art
/// (the skin's pictures, the four Torus bitmap fonts) is read when something asks for it, so a run that never draws it
/// holds none of it.
pub fn warm_up_menu(backend: osu_render::BackendPreference) {
    if crate::settings::presentation() == crate::settings::Presentation::Lazer {
        static ONCE: std::sync::Once = std::sync::Once::new();
        if !ONCE.is_completed() {
            ONCE.call_once(|| {});
            osu_render::Renderer::prewarm(backend);
        }
    } else {
        warm_up_with_backend(backend);
    }
}

/// Like [`warm_up`], prewarming the GPU instance and adapter for the chosen `backend`.
pub fn warm_up_with_backend(backend: osu_render::BackendPreference) {
    static ONCE: std::sync::Once = std::sync::Once::new();
    if ONCE.is_completed() {
        return;
    }
    ONCE.call_once(|| {});
    std::thread::Builder::new().name("skin-pictures".into()).spawn(|| {
        skin_pictures();
    }).ok();
    osu_render::Renderer::prewarm(backend);
    // The four Torus fonts decode (PNG and the smaller pictures) one thread each, ready when the renderer is.
    for name in FONT_NAMES {
        std::thread::Builder::new().name("torus-decode".into()).spawn(move || {
            font_data(name);
        }).ok();
    }
}

const FONT_NAMES: [&str; 4] = ["Torus-Light", "Torus-Regular", "Torus-SemiBold", "Torus-Bold"];

/// A Torus font's decoded pictures, made once per process (a caller waits when another thread is making them).
pub(crate) fn font_data(name: &'static str) -> Option<&'static BmFontData> {
    static CACHE: [OnceLock<Option<BmFontData>>; 4] = [OnceLock::new(), OnceLock::new(), OnceLock::new(), OnceLock::new()];
    let i = FONT_NAMES.iter().position(|n| *n == name)?;
    CACHE[i]
        .get_or_init(|| {
            let dir = crate::skin::asset_dir()?;
            let bin = std::fs::read(dir.join(format!("Fonts.Torus.{name}.bin"))).ok()?;
            let png = std::fs::read(dir.join(format!("Fonts.Torus.{name}_0.png"))).ok()?;
            BmFontData::decode(&bin, &png)
        })
        .as_ref()
}

/// Gives the song menu the user's skin pictures (`star`, `star2`, `cursor`, `cursormiddle`, the mod icons); what the
/// skin lacks stays the stable art. Once per process; the pictures are registered with the renderer lazily.
pub fn install_menu_pictures() {
    static ONCE: std::sync::Once = std::sync::Once::new();
    ONCE.call_once(|| {
        let pics = skin_pictures();
        for name in MENU_PICTURES {
            if let Some(t) = pics.get(name) {
                osu_menu::set_skin_picture(name, t.rgba.to_vec(), t.width, t.height, t.scale);
            }
        }
    });
}

/// The Aller weights osu! stable draws its pause and results text with, from the user's own stable install
/// (`.assets/fonts`, found the way osu-menu's `look.rs` finds it). `None` without the files: the Torus fonts then draw.
#[derive(Clone, Copy)]
pub struct Aller {
    light: osu_render::FontId,
    regular: osu_render::FontId,
    bold: osu_render::FontId,
}

pub(crate) fn font_dir() -> Option<PathBuf> {
    let mut starts: Vec<PathBuf> = Vec::new();
    if let Some(v) = std::env::var_os("OSU_RS_ASSETS") {
        // Either the `.assets` folder itself or the folder above it.
        let v = PathBuf::from(v);
        starts.push(v.join("fonts"));
        starts.push(v.join(".assets").join("fonts"));
    }
    let mut roots: Vec<PathBuf> = Vec::new();
    if let Ok(d) = std::env::current_dir() {
        roots.push(d);
    }
    if let Ok(e) = std::env::current_exe()
        && let Some(p) = e.parent()
    {
        roots.push(p.to_path_buf());
    }
    roots.push(PathBuf::from(env!("CARGO_MANIFEST_DIR")));
    for r in roots {
        let mut d: Option<&Path> = Some(&r);
        while let Some(dir) = d {
            starts.push(dir.join(".assets").join("fonts"));
            d = dir.parent();
        }
    }
    starts.into_iter().find(|p| p.join("Aller-Regular.ttf").is_file())
}

impl Aller {
    /// The font of weight `w` (Semi draws as Bold, as on the pause screen).
    pub(crate) fn font(&self, w: W) -> osu_render::FontId {
        match w {
            W::Light => self.light,
            W::Regular => self.regular,
            W::Semi | W::Bold => self.bold,
        }
    }
}

/// Registers the Aller fonts with the renderer, once per process (the registry is global).
pub fn aller() -> Option<Aller> {
    static A: OnceLock<Option<Aller>> = OnceLock::new();
    *A.get_or_init(|| {
        let a = (|| {
            let dir = font_dir()?;
            let load = |name: &str| osu_render::register_font(&std::fs::read(dir.join(name)).ok()?, true);
            let (light, regular, bold) = (load("Aller-Light.ttf")?, load("Aller-Regular.ttf")?, load("Aller-Bold.ttf")?);
            // Characters Aller lacks (Japanese and so on) come from Exo 2 where it has them.
            if let Ok(b) = std::fs::read(dir.join("Exo2-Regular.ttf"))
                && let Some(exo) = osu_render::register_font(&b, false)
            {
                for f in [light, regular, bold] {
                    osu_render::set_font_fallback(f, exo);
                }
            }
            Some(Aller { light, regular, bold })
        })();
        if a.is_none() {
            crate::diag_warn!("ui: Aller fonts not found in .assets/fonts; pause and results use the Torus fonts");
        }
        a
    })
}

#[derive(Clone)]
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

/// One window's uploaded fonts and pictures. Cloned for the menu's own stable screens (the clone shares the
/// uploaded fonts and pictures; it is not a second upload).
#[derive(Clone)]
pub struct UiAssets {
    pub fonts: Option<UiFonts>,
    pub star: Option<Img>,
    /// Skin pictures by name; `size` is the size to draw at (pixels over the picture's `@2x` scale).
    pub tex: HashMap<&'static str, Img>,
    /// The user's own skin supplies `ranking-panel`, so the results screen is laid out round that picture the way
    /// stable does.
    pub skin_results: bool,
    /// The score font's glyphs, for the skin's results screen.
    pub glyphs: HashMap<char, Img>,
    /// Frames of the skin's animated `menu-back` button (empty without the skin's results art).
    pub back_frames: Vec<Img>,
    /// Window pixels per stable base pixel while a screen that draws in stable's font is being built; 0 otherwise.
    unit: Cell<f32>,
}

fn load_font(r: &mut Renderer, name: &'static str) -> Option<BmFont> {
    BmFont::upload(r, font_data(name)?)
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
        let fonts = (|| {
            Some(UiFonts {
                light: load_font(r, "Torus-Light")?,
                regular: load_font(r, "Torus-Regular")?,
                semi: load_font(r, "Torus-SemiBold")?,
                bold: load_font(r, "Torus-Bold")?,
            })
        })();
        if fonts.is_none() {
            crate::diag_warn!("ui: the Torus fonts are not in .assets/lazer; text uses the bundled font");
        }
        let star = r.add_image(&star_pixels(), 64, 64).map(|id| Img { id, size: [64.0, 64.0] });
        let mut tex = HashMap::new();
        for (name, t) in skin_pictures().iter().filter(|(n, _)| SKIN_PICTURES.contains(n)) {
            if let Some(id) = r.add_image(&t.rgba, t.width, t.height) {
                tex.insert(*name, Img { id, size: [t.display_width(), t.display_height()] });
            }
        }
        let art = skin_art();
        let skin_results = art.user.contains("ranking-panel") && tex.contains_key("ranking-panel");
        let mut glyphs = HashMap::new();
        let mut back_frames = Vec::new();
        if skin_results {
            for (c, t) in &art.glyphs {
                if let Some(id) = r.add_image(&t.rgba, t.width, t.height) {
                    glyphs.insert(*c, Img { id, size: [t.display_width(), t.display_height()] });
                }
            }
            for t in &art.back {
                if let Some(id) = r.add_image(&t.rgba, t.width, t.height) {
                    back_frames.push(Img { id, size: [t.display_width(), t.display_height()] });
                }
            }
        }
        UiAssets { fonts, star, tex, skin_results, glyphs, back_frames, unit: Cell::new(0.0) }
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

    /// Starts (`Some(window px per base px)`) or ends (`None`) drawing in stable's Aller. Stable lays out in 1366 x 768
    /// base pixels, so on the 1920 x 1080 design the unit is `view scale x 1080 / 768`. Without the fonts nothing changes.
    pub fn stable_look(&self, unit: Option<f32>) {
        // Aller is registered the first time a screen asks for stable's look (pause, fail, results), not at start-up.
        self.unit.set(match unit {
            Some(u) if aller().is_some() => u,
            _ => 0.0,
        });
    }

    /// The Aller font for weight `w` while [`stable_look`](Self::stable_look) is on.
    fn aller_font(&self, w: W) -> Option<(osu_render::FontId, f32)> {
        let unit = self.unit.get();
        if unit <= 0.0 {
            return None;
        }
        let a = aller()?;
        Some((
            match w {
                W::Light => a.light,
                W::Regular => a.regular,
                W::Semi | W::Bold => a.bold,
            },
            unit,
        ))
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
        if let Some((font, unit)) = self.aller_font(w) {
            // Stable draws at a whole base size, scaled; the middle of the capitals (Aller: 0.73 em) is put at `cy`.
            let base = (size / unit).round().max(1.0);
            scene.stable_text(font, base as u16, unit, [x, cy + 0.365 * base * unit], color, align, s);
            return;
        }
        match self.font(w) {
            Some(f) => {
                let clean: String = s.chars().map(|c| if c == ' ' || f.has(c) { c } else { '?' }).collect();
                f.draw_mid(scene, [x, cy], size, color, align, &clean);
            }
            None => scene.text([x, cy - size * 0.57], size, color, align, s),
        }
    }

    pub fn width(&self, size: f32, w: W, s: &str) -> f32 {
        if let Some((font, unit)) = self.aller_font(w) {
            let base = (size / unit).round().max(1.0);
            return osu_render::text_width(font, base as u16, s) * unit;
        }
        match self.font(w) {
            Some(f) => f.width(s, size),
            None => s.chars().count() as f32 * size * 0.62,
        }
    }
}
