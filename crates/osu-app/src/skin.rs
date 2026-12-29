//! lazer's default skin, Argon, drawn with the renderer's shapes. Every function says which lazer class it
//! ports. There are no lazer screenshots on this machine, so each piece is ported from the source and
//! judged by eye: the proof label is STRONG, never PROVEN.
//!
//! Lengths are osu pixels at object scale 1 times `scale` (the object's `scale`), as in lazer where the
//! hit object container scales its children. Colours are straight RGBA.

use osu_render::{Align, Blend, Color, Renderer, Scene, SpriteId};
use std::path::PathBuf;

use crate::anim::{out_quint, Approach};

/// lazer: ArgonMainCirclePiece.BORDER_THICKNESS.
pub const BORDER_THICKNESS: f32 = 128.0 * (2.0 / 58.0);
/// lazer: ArgonMainCirclePiece.GRADIENT_THICKNESS.
pub const GRADIENT_THICKNESS: f32 = BORDER_THICKNESS * 2.5;
/// lazer: ArgonMainCirclePiece.OUTER_GRADIENT_SIZE (diameter).
pub const OUTER_GRADIENT_SIZE: f32 = 128.0 - BORDER_THICKNESS * 4.0;
/// lazer: ArgonMainCirclePiece.INNER_GRADIENT_SIZE (diameter).
pub const INNER_GRADIENT_SIZE: f32 = OUTER_GRADIENT_SIZE - GRADIENT_THICKNESS * 2.0;
/// lazer: ArgonMainCirclePiece.INNER_FILL_SIZE (diameter).
pub const INNER_FILL_SIZE: f32 = INNER_GRADIENT_SIZE - GRADIENT_THICKNESS * 2.0;
/// Fraction of the slider path radius that is border colour. lazer: ArgonSliderBody (`intended_thickness`
/// over `BORDER_PORTION`, times `BORDER_PORTION`), which works out to GRADIENT_THICKNESS / path radius.
pub const SLIDER_BORDER_FRACTION: f32 = GRADIENT_THICKNESS / (OUTER_GRADIENT_SIZE / 2.0);
/// lazer: ArgonSkin / OsuColour hit result colours (`ForHitResult`).
pub const WHITE: Color = [1.0; 4];
/// lazer: ArgonCursor, ArgonFollowPoint, spinner glow: the pink the Argon skin uses.
pub const ARGON_PINK_TOP: Color = [252.0 / 255.0, 97.0 / 255.0, 143.0 / 255.0, 1.0];
pub const ARGON_PINK_BOTTOM: Color = [187.0 / 255.0, 26.0 / 255.0, 65.0 / 255.0, 1.0];

/// osu-framework `Color4Extensions.Darken`: divide by `1 + amount`.
pub fn darken(c: Color, amount: f32) -> Color {
    let k = 1.0 / (1.0 + amount);
    [c[0] * k, c[1] * k, c[2] * k, c[3]]
}

pub fn with_alpha(c: Color, a: f32) -> Color {
    [c[0], c[1], c[2], c[3] * a]
}

/// Colour multiply, as lazer's `Colour` on a drawable (the hit circle dim).
pub fn tint(c: Color, k: f32) -> Color {
    [c[0] * k, c[1] * k, c[2] * k, c[3]]
}

pub fn lerp(a: f32, b: f32, t: f32) -> f32 {
    a + (b - a) * t
}

pub fn lerp_color(a: Color, b: Color, t: f32) -> Color {
    [lerp(a[0], b[0], t), lerp(a[1], b[1], t), lerp(a[2], b[2], t), lerp(a[3], b[3], t)]
}

/// A picture uploaded to the renderer and its size in pixels.
#[derive(Clone, Copy, Debug)]
pub struct Sprite {
    pub id: SpriteId,
    pub size: [f32; 2],
}

/// Pictures from lazer's resources, extracted by `tools/extract-lazer-assets` into `.assets/lazer`. Every
/// field is optional: without the files the pieces fall back to shapes drawn by the renderer.
#[derive(Default)]
pub struct Assets {
    /// `Textures/Gameplay/osu/approachcircle`: 256 x 256, ring 8 px thick (drawn at half size).
    pub approach: Option<Sprite>,
    /// `Textures/Gameplay/osu/repeat-edge-piece`: the arc beside a reverse arrow.
    pub repeat_edge: Option<Sprite>,
    /// `Textures/Gameplay/Fonts/argon-counter-*`: the segmented digits of the HUD counters.
    pub counter: Option<CounterFont>,
    /// lazer's Torus Bold, the font of the numbers on circles, the judgement marks and the HUD labels.
    pub torus_bold: Option<BitmapFont>,
    /// `Textures/Gameplay/osu/blinds-panel` (the Blinds mod's panels)
    pub blinds_panel: Option<Sprite>,
    /// Where the score roll and the health bar are in their animations.
    pub hud: crate::hud_anim::HudState,
    /// Which parts [`ensure`](Self::ensure) has read: the font (every play), the Argon pictures (plays without a
    /// legacy skin only).
    text_loaded: bool,
    field_loaded: bool,
    counter_loaded: bool,
    blinds_loaded: bool,
}

/// The glyphs of lazer's `argon-counter` bitmap font: digits, `.`, `%`, `x` and the wireframe cell (`#`).
pub struct CounterFont {
    glyphs: Vec<(char, Sprite)>,
}

impl CounterFont {
    pub fn glyph(&self, c: char) -> Option<Sprite> {
        self.glyphs.iter().find(|(k, _)| *k == c).map(|(_, s)| *s)
    }
}

/// Where the extracted lazer files live: `$OSU_RS_ASSETS`, else the folder [`prepare_assets`] fills from the player's
/// lazer install (`%LOCALAPPDATA%\osu-rs\lazer-resources\lazer`), else `.assets/lazer` next to the working
/// directory, the executable or the source tree (development).
pub fn asset_dir() -> Option<PathBuf> {
    if let Ok(p) = std::env::var("OSU_RS_ASSETS") {
        let p = PathBuf::from(p);
        if p.is_dir() {
            return Some(p);
        }
    }
    if let Some(c) = cache_lazer_dir() {
        return Some(c);
    }
    dev_dir("lazer")
}

/// The extracted folder `name` (`lazer` or `lazer-classic`) of the cache, when an extraction finished there.
fn cache_dir_named(name: &str) -> Option<PathBuf> {
    let root = osu_skin::lazer_resources::default_resources_dir()?;
    (root.join("stamp.txt").is_file() && root.join(name).is_dir()).then(|| root.join(name))
}

fn cache_lazer_dir() -> Option<PathBuf> {
    cache_dir_named("lazer")
}

/// The extracted classic skin folder (`lazer-classic`), when an extraction finished.
pub fn cache_classic_dir() -> Option<PathBuf> {
    cache_dir_named("lazer-classic")
}

/// `.assets/<name>` as a development checkout has it: next to the working directory, the executable or the source tree.
pub fn dev_dir(name: &str) -> Option<PathBuf> {
    if osu_skin::lazer_resources::lazer_hidden() {
        return None;
    }
    let rel = format!(".assets/{name}");
    let mut cands: Vec<PathBuf> = vec![PathBuf::from(&rel)];
    if let Ok(exe) = std::env::current_exe() {
        for a in exe.ancestors().skip(1).take(6) {
            cands.push(a.join(&rel));
        }
    }
    cands.push(PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..").join(&rel));
    cands.into_iter().find(|p| p.is_dir())
}

/// Where [`prepare_assets`] found the files.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum AssetSource {
    /// `$OSU_RS_ASSETS`.
    Env(PathBuf),
    /// Extracted from the player's lazer into the cache this run (`extracted_now`) or an earlier one.
    Lazer { dir: PathBuf, extracted_now: bool },
    /// Left over from an earlier extraction while lazer itself cannot be found.
    OldCache(PathBuf),
    /// Downloaded from ppy's public NuGet packages on this or an earlier launch (no lazer on this PC).
    Nuget(PathBuf),
    /// The repository's `.assets/lazer`, for development.
    Dev(PathBuf),
}

/// Makes lazer's resources available before the first screen: extracts them from the player's lazer install into
/// `%LOCALAPPDATA%\osu-rs\lazer-resources` when that cache is missing or older than the install (the first launch
/// takes about a second, later ones a few stat calls). Falls back to an earlier extraction (also one downloaded from
/// NuGet, see [`osu_skin::nuget`]), then to `.assets/lazer` of a development checkout. The `Err` of a PC with none of
/// these is the cue for [`crate::firstrun`] to download the resources. lazer's folder is only read.
pub fn prepare_assets() -> Result<AssetSource, String> {
    use osu_skin::lazer_resources as lr;
    if let Ok(p) = std::env::var("OSU_RS_ASSETS")
        && PathBuf::from(&p).is_dir()
    {
        return Ok(AssetSource::Env(p.into()));
    }
    let root = lr::default_resources_dir();
    // scratch folders of an earlier start that crashed while extracting
    if let Some(parent) = root.as_ref().and_then(|r| r.parent()) {
        let n = lr::remove_stale_extracts(parent);
        if n > 0 {
            crate::errsay!("lazer resources: removed {n} leftover .extract-* folder(s) from {}", parent.display());
        }
    }
    let why = match (lr::find_lazer_install(), &root) {
        (Ok(install), Some(root)) => {
            let t = std::time::Instant::now();
            match lr::ensure_extracted(&install, root) {
                Ok(ex) => {
                    if let Some(rep) = &ex.report {
                        crate::errsay!(
                            "lazer resources: extracted {} files and {} classic skin files ({:.1} MB) from {} to {} in {:.0} ms",
                            rep.lazer_files,
                            rep.classic_files,
                            rep.bytes as f64 / 1e6,
                            install.dir.display(),
                            root.display(),
                            t.elapsed().as_secs_f64() * 1e3
                        );
                    }
                    return Ok(AssetSource::Lazer { dir: ex.lazer_dir, extracted_now: ex.report.is_some() });
                }
                Err(e) => format!("cannot extract lazer's resources from {}: {e}", install.dir.display()),
            }
        }
        (Ok(_), None) => "cannot extract lazer's resources: no local app-data folder is set".to_string(),
        (Err(e), _) => e.to_string(),
    };
    if let Some(c) = cache_lazer_dir() {
        if let Some(root) = lr::default_resources_dir()
            && osu_skin::nuget::cache_is_from_nuget(&root)
        {
            return Ok(AssetSource::Nuget(c));
        }
        crate::errsay!("lazer resources: {why}; using the earlier extraction in {}", c.display());
        return Ok(AssetSource::OldCache(c));
    }
    if let Some(d) = dev_dir("lazer") {
        return Ok(AssetSource::Dev(d));
    }
    Err(why)
}

fn load_sprite(r: &mut Renderer, dir: &std::path::Path, file: &str, keep_color: bool) -> Option<Sprite> {
    let img = image::open(dir.join(file)).ok()?.into_rgba8();
    let (w, h) = img.dimensions();
    let id = r.add_sprite(img.as_raw(), w, h, keep_color)?;
    Some(Sprite { id, size: [w as f32, h as f32] })
}

/// One glyph of a [`BitmapFont`]: its picture and the metrics of the BMFont file (in pixels at `base_size`).
#[derive(Clone, Copy)]
struct BitmapGlyph {
    sprite: Sprite,
    xoffset: f32,
    yoffset: f32,
    xadvance: f32,
}

/// A BMFont (binary, version 3) from lazer's resources: `<name>.bin` with the metrics and `<name>_0.png`
/// with the glyphs. Only the glyphs of `charset` are uploaded, each as its own picture. Kerning is not applied.
/// Text is laid out like osu-framework's: the line box is `size` tall and the glyph at `yoffset` below its top.
pub struct BitmapFont {
    glyphs: Vec<(char, BitmapGlyph)>,
    base_size: f32,
}

impl BitmapFont {
    /// The characters the HUD and the pieces ever print.
    pub const CHARSET: &'static str = " 0123456789:-+%.,/xabcdefghijklmnopqrstuvwyzABCDEFGHIJKLMNOPQRSTUVWXYZ";

    pub fn load(r: &mut Renderer, dir: &std::path::Path, name: &str, charset: &str) -> Option<Self> {
        let mut read = Self::read(dir, name, charset)?;
        while read.step(r)? {}
        Some(read.font)
    }

    pub(crate) fn read(dir: &std::path::Path, name: &str, charset: &str) -> Option<BitmapUpload> {
        let bin = std::fs::read(dir.join(format!("{name}.bin"))).ok()?;
        let page = image::open(dir.join(format!("{name}_0.png"))).ok()?.into_rgba8();
        if bin.len() < 4 || &bin[..3] != b"BMF" {
            return None;
        }
        let (mut base_size, mut chars) = (100.0f32, None);
        let mut p = 4;
        while p + 5 <= bin.len() {
            let kind = bin[p];
            let len = u32::from_le_bytes(bin[p + 1..p + 5].try_into().ok()?) as usize;
            let block = bin.get(p + 5..p + 5 + len)?;
            match kind {
                1 => base_size = f32::from(i16::from_le_bytes(block.get(..2)?.try_into().ok()?)).abs(),
                4 => chars = Some(block),
                _ => {}
            }
            p += 5 + len;
        }
        let mut source = Vec::new();
        for c in chars?.as_chunks::<20>().0.iter() {
            let id = u32::from_le_bytes(c[0..4].try_into().ok()?);
            let Some(ch) = char::from_u32(id).filter(|ch| charset.contains(*ch)) else { continue };
            let u = |i: usize| u32::from(u16::from_le_bytes([c[i], c[i + 1]]));
            let i = |i: usize| f32::from(i16::from_le_bytes([c[i], c[i + 1]]));
            let (x, y, w, h) = (u(4), u(6), u(8), u(10));
            let pixels = if w == 0 || h == 0 || x + w > page.width() || y + h > page.height() {
                // Space has an advance, with no visible pixels.
                image::RgbaImage::from_raw(1, 1, vec![255, 255, 255, 0])?
            } else {
                image::imageops::crop_imm(&page, x, y, w, h).to_image()
            };
            source.push((ch, pixels, [i(12), i(14), i(16)]));
        }
        Some(BitmapUpload { font: Self { glyphs: Vec::new(), base_size }, source: source.into_iter() })
    }

    fn glyph(&self, c: char) -> Option<&BitmapGlyph> {
        self.glyphs.iter().find(|(k, _)| *k == c).map(|(_, g)| g)
    }

    /// Width of `s` at font size `size` with `spacing` pixels between characters.
    pub fn width(&self, s: &str, size: f32, spacing: f32) -> f32 {
        let k = size / self.base_size;
        s.chars().filter_map(|c| self.glyph(c)).map(|g| g.xadvance * k + spacing).sum()
    }

    #[allow(clippy::too_many_arguments)]
    /// Draws `s` with its line box's left edge at `x` and top at `y`.
    pub fn draw(&self, scene: &mut Scene, x: f32, y: f32, size: f32, spacing: f32, color: Color, s: &str) {
        let k = size / self.base_size;
        let mut pen = x;
        for c in s.chars() {
            let Some(g) = self.glyph(c) else { continue };
            if g.sprite.size[0] > 1.0 {
                let (w, h) = (g.sprite.size[0] * k, g.sprite.size[1] * k);
                let center = [pen + g.xoffset * k + w / 2.0, y + g.yoffset * k + h / 2.0];
                scene.sprite(g.sprite.id, [0.0, 0.0, g.sprite.size[0], g.sprite.size[1]], center, [w, h], 0.0, color, Blend::Alpha);
            }
            pen += g.xadvance * k + spacing;
        }
    }
}

pub(crate) struct BitmapUpload {
    font: BitmapFont,
    source: std::vec::IntoIter<(char, image::RgbaImage, [f32; 3])>,
}

impl BitmapUpload {
    /// Uploads one glyph, or returns false when the upload is complete.
    pub(crate) fn step(&mut self, r: &mut Renderer) -> Option<bool> {
        let Some((ch, pixels, [xoffset, yoffset, xadvance])) = self.source.next() else { return Some(false) };
        let (w, h) = pixels.dimensions();
        let sprite = Sprite { id: r.add_sprite(pixels.as_raw(), w, h, false)?, size: [w as f32, h as f32] };
        self.font.glyphs.push((ch, BitmapGlyph { sprite, xoffset, yoffset, xadvance }));
        Some(true)
    }
}

/// Text at `pos` (the top of the line; x is the left, centre or right edge by `align`) in Torus Bold when it
/// is loaded, else in the bundled font.
#[allow(clippy::too_many_arguments)]
pub fn text(scene: &mut Scene, assets: &Assets, pos: [f32; 2], size: f32, spacing: f32, color: Color, align: Align, s: &str) {
    match assets.torus_bold.as_ref() {
        Some(f) => {
            let w = f.width(s, size, spacing);
            let x = match align {
                Align::Left => pos[0],
                Align::Center => pos[0] - w / 2.0,
                Align::Right => pos[0] - w,
            };
            f.draw(scene, x, pos[1], size, spacing, color, s);
        }
        None => scene.text(pos, size, color, align, s),
    }
}

/// Text centred on `center` both ways, like a drawable with `Anchor.Centre` and `Origin.Centre`.
pub fn text_centered(scene: &mut Scene, assets: &Assets, center: [f32; 2], size: f32, spacing: f32, color: Color, s: &str) {
    match assets.torus_bold.as_ref() {
        Some(f) => {
            let w = f.width(s, size, spacing);
            f.draw(scene, center[0] - w / 2.0, center[1] - size / 2.0, size, spacing, color, s);
        }
        None => scene.text_centered(center, size, color, s),
    }
}

fn load_counter_font(r: &mut Renderer, dir: &std::path::Path) -> Option<CounterFont> {
    let mut names: Vec<(char, String)> = vec![('.', "dot".into()), ('%', "percentage".into()), ('x', "x".into()), ('#', "wireframes".into())];
    names.extend(('0'..='9').map(|d| (d, d.to_string())));
    let mut glyphs = Vec::with_capacity(names.len());
    for (c, n) in names {
        glyphs.push((c, load_sprite(r, dir, &format!("Textures.Gameplay.Fonts.argon-counter-{n}.png"), false)?));
    }
    Some(CounterFont { glyphs })
}

impl Assets {
    pub fn load(r: &mut Renderer) -> Self {
        let mut a = Self::default();
        a.ensure(r, true, true, true);
        a
    }

    pub(crate) fn text_loaded(&self) -> bool {
        self.text_loaded
    }

    pub(crate) fn set_text(&mut self, upload: Option<BitmapUpload>) {
        self.torus_bold = upload.map(|upload| upload.font);
        self.text_loaded = true;
    }

    /// Loads the fallback pieces that this play draws. The practice overlays
    /// also use Torus Bold when lazer draws the HUD and playfield.
    pub fn ensure(&mut self, r: &mut Renderer, field: bool, counter: bool, blinds: bool) {
        let Some(dir) = asset_dir() else { return };
        if !self.text_loaded {
            self.torus_bold = BitmapFont::load(r, &dir, "Fonts.Torus.Torus-Bold", BitmapFont::CHARSET);
            self.text_loaded = true;
        }
        if blinds && !self.blinds_loaded {
            self.blinds_panel = load_sprite(r, &dir, "Textures.Gameplay.osu.blinds-panel.png", false);
            self.blinds_loaded = true;
        }
        if field && !self.field_loaded {
            self.approach = load_sprite(r, &dir, "Textures.Gameplay.osu.approachcircle.png", false);
            self.repeat_edge = load_sprite(r, &dir, "Textures.Gameplay.osu.repeat-edge-piece.png", false);
            self.field_loaded = true;
        }
        if counter && !self.counter_loaded {
            self.counter = load_counter_font(r, &dir);
            self.counter_loaded = true;
        }
    }
}

// ---------------------------------------------------------------------------------------------------
// Hit circle
// ---------------------------------------------------------------------------------------------------

/// Everything the Argon circle piece needs for one frame.
pub struct CirclePiece {
    pub center: [f32; 2],
    /// Object scale (`HitObject.scale`).
    pub scale: f32,
    pub accent: Color,
    /// Colour multiplier of the whole piece (lazer's dim).
    pub dim: f32,
    /// Alpha of the whole piece.
    pub alpha: f32,
    pub number: u32,
    /// Milliseconds since the hit, once hit.
    pub since_hit: Option<f64>,
    /// Slider heads have no dark outer fill. lazer: `ArgonMainCirclePiece(withOuterFill)`.
    pub outer_fill: bool,
}

fn disc2(scene: &mut Scene, c: [f32; 2], r: f32, top: Color, bottom: Color) {
    if r > 0.0 && (top[3] > 0.0 || bottom[3] > 0.0) {
        scene.disc(c, r, top, bottom, Blend::Alpha);
    }
}

/// lazer: ArgonMainCirclePiece. Layers back to front: outer fill, outer gradient, inner gradient, inner
/// fill, number, flash (additive glow), white border ring. After the hit (`updateStateTransforms`, Hit):
/// number fades in 75 ms; fills and inner gradient fade in 150 ms (OutQuint); the border shrinks over 400 ms
/// (OutElasticHalf) and its colour goes from white to the accent at 0.5 / 0 opacity over 800 ms; the outer
/// gradient shrinks with a 12.5 ms delay, turns white in 80 ms and fades in 150 ms; the flash fades in over
/// 150 ms (OutQuint) as a glow of 1.2 radii (hit lighting on); the whole piece fades in 800 ms (OutQuad),
/// which `alpha` already holds.
///
/// Not drawn: the kiai flash (a beat-synced additive overlay).
pub fn hit_circle(scene: &mut Scene, assets: &Assets, p: &CirclePiece) {
    let k = p.scale;
    let c = p.center;
    let a = p.alpha;
    let d = p.dim;
    let accent = p.accent;
    let dark = darken(accent, 4.0);
    let e = p.since_hit;

    let fill_alpha = match e {
        Some(e) => 1.0 - out_quint((e / 150.0).min(1.0)) as f32,
        None => 1.0,
    };
    let layer = |col: Color, extra: f32| -> Color { with_alpha(tint(col, d), a * extra) };

    // Outer fill: size circle - 1, dark.
    if p.outer_fill {
        let col = layer(dark, fill_alpha);
        disc2(scene, c, (128.0 - 1.0) / 2.0 * k, col, col);
    }
    // Outer gradient.
    {
        let (mut r, mut top, mut bottom, mut extra) = (OUTER_GRADIENT_SIZE / 2.0, accent, darken(accent, 0.1), 1.0);
        if let Some(e) = e {
            let shrink = ((e - 12.5) / 400.0).clamp(0.0, 1.0);
            r = lerp(OUTER_GRADIENT_SIZE, OUTER_GRADIENT_SIZE * 0.8, out_elastic_half(shrink)) / 2.0;
            let white = ((e - 12.5) / 80.0).clamp(0.0, 1.0) as f32;
            top = lerp_color(top, WHITE, white);
            bottom = lerp_color(bottom, WHITE, white);
            extra = 1.0 - ((e - 92.5) / 150.0).clamp(0.0, 1.0) as f32;
        }
        disc2(scene, c, r * k, layer(top, extra), layer(bottom, extra));
    }
    // Inner gradient.
    disc2(scene, c, INNER_GRADIENT_SIZE / 2.0 * k, layer(darken(accent, 0.5), fill_alpha), layer(darken(accent, 0.6), fill_alpha));
    // Inner fill.
    {
        let col = layer(dark, fill_alpha);
        disc2(scene, c, INNER_FILL_SIZE / 2.0 * k, col, col);
    }
    // Number.
    if p.number > 0 {
        let na = match e {
            Some(e) => (1.0 - e / 75.0).clamp(0.0, 1.0) as f32,
            None => 1.0,
        };
        if na > 0.0 {
            let col = layer(WHITE, na);
            let mut number = crate::textbuf::TextBuf::<12>::new();
            let _ = std::fmt::Write::write_fmt(&mut number, format_args!("{}", p.number));
            text_centered(scene, assets, [c[0], c[1] - 2.0 * k], 52.0 * k, 0.0, col, number.as_str());
        }
    }
    // Flash: a glow of the accent colour around a 64 px circle.
    if let Some(e) = e {
        let fa = out_quint((e / 150.0).min(1.0)) as f32;
        let col = with_alpha(accent, fa * a);
        scene.glow(c, 32.0 * k, 64.0 * 1.2 * k, col, Blend::Additive);
    }
    // Border ring.
    {
        let (mut diameter, mut top, mut bottom) = (128.0, WHITE, WHITE);
        if let Some(e) = e {
            let shrink = out_elastic_half((e / 400.0).min(1.0));
            diameter = lerp(128.0, 128.0 * 0.8 + BORDER_THICKNESS, shrink);
            let t = (e / 800.0).min(1.0) as f32;
            top = lerp_color(WHITE, with_alpha(accent, 0.5), t);
            bottom = lerp_color(WHITE, with_alpha(accent, 0.0), t);
        }
        let top = with_alpha(tint(top, d), a);
        let bottom = with_alpha(tint(bottom, d), a);
        scene.ring(c, diameter / 2.0 * k, BORDER_THICKNESS * k, top, bottom, 0.0, Blend::Alpha);
    }
}

fn out_elastic_half(x: f64) -> f32 {
    crate::anim::out_elastic_half(x) as f32
}

/// lazer: DefaultApproachCircle: the `approachcircle` texture (256 px, drawn at half size, ring 4 px thick)
/// at `128 / 118` of its size, tinted by the accent colour (not dimmed) and drawn at `Approach.scale` times
/// the object scale. Without the texture, a ring of the same radius and thickness.
pub fn approach_circle(scene: &mut Scene, assets: &Assets, center: [f32; 2], scale: f32, accent: Color, ap: Approach) {
    let s = ap.scale * scale;
    let col = with_alpha(accent, ap.alpha);
    let outer = 128.0 / 2.0 * (128.0 / 118.0);
    match assets.approach {
        Some(sp) => {
            let size = outer * 2.0 * s;
            scene.sprite(sp.id, [0.0, 0.0, sp.size[0], sp.size[1]], center, [size, size], 0.0, col, Blend::Alpha);
        }
        None => {
            scene.ring(center, outer * s, 4.3 * s, col, col, 0.0, Blend::Alpha);
        }
    }
}

// ---------------------------------------------------------------------------------------------------
// Slider
// ---------------------------------------------------------------------------------------------------

/// Border and body colour of the slider path. lazer: ArgonSliderBody (border = accent, body =
/// `accent.Darken(4)` at `BodyAlpha` 0.98) and the dim of `DrawableSlider.DimmablePieces`.
pub fn slider_colors(accent: Color, dim: f32) -> (Color, Color) {
    (tint(accent, dim), with_alpha(tint(darken(accent, 4.0), dim), 0.98))
}

/// Path radius of the Argon slider body. lazer: ArgonSliderBody `path_radius * scale`.
pub fn slider_radius(scale: f32) -> f32 {
    OUTER_GRADIENT_SIZE / 2.0 * scale
}

/// lazer: ArgonSliderScorePoint: a 12 px ring, 3 px thick, in the accent colour. `k` animates its size.
pub fn slider_tick(scene: &mut Scene, center: [f32; 2], scale: f32, k: f32, accent: Color, alpha: f32) {
    let s = scale * k;
    let col = with_alpha(accent, alpha);
    scene.ring(center, 6.0 * s, 3.0 * s, col, col, 0.0, Blend::Alpha);
}

/// lazer: ArgonSliderBall: a circle of OUTER_GRADIENT_SIZE with a vertical gradient from the accent colour to
/// `Darken(0.5)`, a white border of GRADIENT_THICKNESS, and an AngleRight icon (48 px at 0.6 x 0.8) that
/// points along the motion. `icon_scale` is the icon's pop-in (OutElasticHalf over 200 ms).
pub fn slider_ball(scene: &mut Scene, center: [f32; 2], scale: f32, accent: Color, angle: f32, icon_scale: f32, alpha: f32) {
    let r = OUTER_GRADIENT_SIZE / 2.0 * scale;
    disc2(scene, center, r, with_alpha(accent, alpha), with_alpha(darken(accent, 0.5), alpha));
    scene.ring(center, r, GRADIENT_THICKNESS * scale, with_alpha(WHITE, alpha), with_alpha(WHITE, alpha), 0.0, Blend::Alpha);
    if icon_scale > 0.0 {
        // FontAwesome angle-right inside a 28.8 x 38.4 box: a stroked chevron about 19 px tall.
        let s = scale * icon_scale;
        scene.chevron(center, angle, 19.0 * s, 4.2 * s, with_alpha(WHITE, alpha), Blend::Alpha);
    }
}

/// lazer: ArgonFollowCircle: a ring of 4 px (scaling with the circle) and a fill at 0.3 opacity, both
/// additive, coloured by a vertical gradient from the accent colour to `Darken(0.5)`. `size` is the ratio to
/// the hit circle (up to FOLLOW_AREA).
pub fn follow_circle(scene: &mut Scene, center: [f32; 2], scale: f32, size: f32, accent: Color, alpha: f32) {
    let r = 64.0 * scale * size;
    scene.ring(
        center,
        r,
        4.0 * scale * size,
        with_alpha(accent, alpha),
        with_alpha(darken(accent, 0.5), alpha),
        0.3,
        Blend::Additive,
    );
}

/// lazer: ArgonReverseArrow. A white 40 x 20 pill with a dark double chevron (AngleDoubleRight, 16 px), and
/// the `repeat-edge-piece` arc that shifts back by up to 12 px with the pulse. `angle` is the direction of the
/// arrow, `pulse` its scale (1..1.3), `whole` the scale after the hit (1..1.5). `dim` is the slider's dim.
#[allow(clippy::too_many_arguments)]
pub fn reverse_arrow(
    scene: &mut Scene,
    assets: &Assets,
    center: [f32; 2],
    scale: f32,
    angle: f32,
    pulse: f32,
    whole: f32,
    accent: Color,
    dim: f32,
    alpha: f32,
) {
    let s = scale * whole;
    let (cs, sn) = (angle.cos(), angle.sin());
    let along = |d: f32| [center[0] + cs * d * s, center[1] + sn * d * s];
    // The edge arc: shifts by -12 px at the top of the pulse (the pulse eases like the move).
    let shift = -12.0 * ((pulse - 1.0) / 0.3).clamp(0.0, 1.0);
    if let Some(sp) = assets.repeat_edge {
        let size = OUTER_GRADIENT_SIZE * s;
        scene.sprite(sp.id, [0.0, 0.0, sp.size[0], sp.size[1]], along(shift), [size, size], angle, with_alpha(tint(WHITE, dim), alpha), Blend::Alpha);
    }
    let ps = s * pulse;
    let white = with_alpha(tint(WHITE, dim), alpha);
    scene.pill(center, [40.0 * ps, 20.0 * ps], angle, 10.0 * ps, white, 0.0, white, 0.0, 0.0, Blend::Alpha);
    // AngleDoubleRight: two chevrons, each about 5 px wide and 9 px tall at 16 px.
    let icon = with_alpha(tint(darken(accent, 4.0), dim), alpha);
    for dx in [-2.6f32, 2.6] {
        let c = [center[0] + cs * dx * ps, center[1] + sn * dx * ps];
        scene.chevron(c, angle, 9.0 * ps, 2.3 * ps, icon, Blend::Alpha);
    }
}

// ---------------------------------------------------------------------------------------------------
// Follow points
// ---------------------------------------------------------------------------------------------------

/// lazer: ArgonFollowPoint: two ChevronRight icons (8 px, the first dark grey, the second white, 4 px apart)
/// under a vertical gradient from `FC618F` to `BB1A41`, additive. `scale` is the point's scale, `angle` its
/// direction.
pub fn follow_point(scene: &mut Scene, center: [f32; 2], angle: f32, scale: f32, alpha: f32) {
    let mid = lerp_color(ARGON_PINK_TOP, ARGON_PINK_BOTTOM, 0.5);
    let (cs, sn) = (angle.cos(), angle.sin());
    // Whole drawable is 12 wide; the icons are centred 2 px either side of its centre.
    for (dx, grey) in [(-2.0f32, 0.2f32), (2.0, 1.0)] {
        let c = [center[0] + cs * dx * scale, center[1] + sn * dx * scale];
        let col = [mid[0] * grey, mid[1] * grey, mid[2] * grey, alpha];
        scene.chevron(c, angle, 6.0 * scale, 2.2 * scale, col, Blend::Additive);
    }
}

// ---------------------------------------------------------------------------------------------------
// Spinner
// ---------------------------------------------------------------------------------------------------

/// What the Argon spinner needs for one frame.
pub struct SpinnerPiece {
    pub center: [f32; 2],
    /// Disc scale (0..1.2) and centre scale (0..0.8), from `anim::spinner_scales`.
    pub disc_scale: f32,
    pub centre_scale: f32,
    /// Spinner rotation in radians (the player's, as `RotationTracker.Rotation`).
    pub rotation: f32,
    /// Ambient rotation of the ticks in radians (`ticksContainer`), plus 180 degrees once hit.
    pub ambient: f32,
    /// 0..1 progress towards the required spins.
    pub progress: f32,
    /// 0 idle .. 1 tracking.
    pub tracking: f32,
    pub alpha: f32,
}

const SPINNER_FULL: f32 = 384.0 / 2.0;
const SPINNER_PAD: f32 = 8.0;

/// lazer: ArgonSpinner and ArgonSpinnerDisc (+ ArgonSpinnerTicks, ArgonSpinnerRingArc,
/// ArgonSpinnerProgressArc). The disc is as tall as the playfield (384) and everything but the centre scales
/// with it. Back to front: the pink fill (a shadow glow whose size follows progress), 25 ticks, two white ring
/// arcs, the left and right progress bars (grey track plus white fill with a glow), the centre rings.
/// Not drawn: the bonus counter and the spins-per-minute text.
pub fn spinner(scene: &mut Scene, p: &SpinnerPiece) {
    let sd = p.disc_scale;
    let a = p.alpha;
    let c = p.center;
    let complete = p.progress >= 1.0;
    if sd > 0.0 {
        // Fill: Argon pink shadow, alpha 0.2 idle .. 0.4 tracking, scale 0.1 + 0.88 * progress.
        let fill_scale = 0.1 + (0.98 - 0.1) * p.progress;
        let fill_alpha = (0.2 + (0.4 - 0.2) * p.tracking) * a;
        let r = (SPINNER_FULL - SPINNER_PAD) * fill_scale * sd;
        scene.glow(c, r, 40.0 * fill_scale * sd, with_alpha(ARGON_PINK_TOP, fill_alpha), Blend::Alpha);

        // Ticks: 25 pills on a ring of 0.75 of the padded radius, turning with the spinner.
        let ring_r = (SPINNER_FULL - SPINNER_PAD) * 0.75;
        let phi = p.rotation + p.ambient;
        for i in 0..25 {
            let f = i as f32 / 25.0 * std::f32::consts::TAU;
            let (px, py) = (f.sin() * ring_r, f.cos() * ring_r);
            let (cs, sn) = (phi.cos(), phi.sin());
            let pos = [c[0] + (px * cs - py * sn) * sd, c[1] + (px * sn + py * cs) * sd];
            let rot = -(i as f32 / 25.0) * std::f32::consts::TAU - 120f32.to_radians() + phi;
            scene.pill(pos, [30.0 * sd, 5.0 * sd], rot, 2.5 * sd, [0.0; 4], 2.0 * sd, with_alpha(WHITE, a), 30.0 * sd, 0.2, Blend::Alpha);
        }

        // Ring arcs, top and bottom: 0.31 of a circle each (0.5 when complete), 0.02 of the radius thick.
        let ring = SPINNER_FULL - SPINNER_PAD;
        let (frac, thick) = if complete { (0.5, 0.02 * 2.2) } else { (0.31, 0.02) };
        let half = frac * std::f32::consts::PI;
        for dir in [-std::f32::consts::FRAC_PI_2, std::f32::consts::FRAC_PI_2] {
            scene.arc(c, ring * sd, thick * ring * sd, dir, half, with_alpha(WHITE, a), 0.0, Blend::Alpha);
        }

        // Progress bars: a 0.15 circle track (hidden when complete) and the filled part with a glow.
        let side = SPINNER_FULL;
        let thick = 0.12 * side * sd;
        for dir in [0.0f32, std::f32::consts::PI] {
            if !complete {
                scene.arc(c, side * sd, thick, dir, 0.15 * std::f32::consts::PI, [1.0, 1.0, 1.0, 0.25 * a], 0.0, Blend::Alpha);
            }
            if p.progress > 0.0 && !complete {
                let h = 0.15 * p.progress * std::f32::consts::PI;
                scene.arc(c, side * sd, thick, dir, h, [171.0 / 255.0, 1.0, 1.0, 180.0 / 255.0 * a], 14.0 * sd, Blend::Additive);
                scene.arc(c, side * sd, thick, dir, h, with_alpha(WHITE, a), 0.0, Blend::Alpha);
            }
        }
    }

    // Centre: two ring pieces, 10 and 3 px thick, shrinking from 80 to 40 px as it tracks.
    let cs = p.centre_scale;
    if cs > 0.0 {
        let size = lerp(80.0, 40.0, p.tracking) * cs;
        scene.ring(c, size * 0.8 / 2.0, 10.0 * cs, with_alpha(WHITE, a), with_alpha(WHITE, a), 0.0, Blend::Alpha);
        scene.ring(c, size / 2.0, 3.0 * cs, with_alpha(WHITE, a), with_alpha(WHITE, a), 0.0, Blend::Alpha);
    }
}

// ---------------------------------------------------------------------------------------------------
// Cursor and trail
// ---------------------------------------------------------------------------------------------------

/// lazer: ArgonCursor (28 px): a pink-bordered disc (6 px gradient border, 0.4 fill), a 2 px white inner
/// ring, and a white centre dot at 0.2 scale with an additive glow.
pub fn cursor(scene: &mut Scene, pos: [f32; 2]) {
    const SIZE: f32 = 28.0;
    let r = SIZE / 2.0;
    let fill = with_alpha(darken(ARGON_PINK_TOP, 0.6), 0.4);
    scene.disc(pos, r, fill, fill, Blend::Alpha);
    scene.ring(pos, r, 6.0, ARGON_PINK_TOP, ARGON_PINK_BOTTOM, 0.0, Blend::Alpha);
    scene.ring(pos, r, 2.0, [1.0, 1.0, 1.0, 0.8], [1.0, 1.0, 1.0, 0.8], 0.0, Blend::Alpha);
    let dot = r * 0.2;
    scene.glow(pos, dot, 20.0 * 0.2, [171.0 / 255.0, 1.0, 1.0, 100.0 / 255.0], Blend::Additive);
    scene.disc(pos, dot, WHITE, WHITE, Blend::Alpha);
}

/// lazer: ArgonCursorTrail: additive, alpha 0.8, a 10 px soft dot drawn at 0.4 scale along the path
/// (so a line about 2 px wide), fading with `(1 - age / 300 ms) ^ 4`. `a` and `b` are consecutive samples
/// and `age` the age of the newer one in ms.
pub fn cursor_trail_segment(scene: &mut Scene, a: [f32; 2], b: [f32; 2], age_ms: f64) {
    let fade = (1.0 - age_ms / 300.0).clamp(0.0, 1.0).powi(4) as f32;
    if fade <= 0.001 {
        return;
    }
    let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
    let len = dx.hypot(dy);
    if len < 0.01 {
        return;
    }
    let mid = [(a[0] + b[0]) / 2.0, (a[1] + b[1]) / 2.0];
    // The soft dot peaks at 0.64 alpha at its centre.
    let col = [1.0, 1.0, 1.0, 0.8 * 0.64 * fade];
    scene.pill(mid, [len + 2.0, 2.0], dy.atan2(dx), 1.0, col, 0.0, col, 0.0, 0.0, Blend::Additive);
}

// ---------------------------------------------------------------------------------------------------
// Judgement
// ---------------------------------------------------------------------------------------------------

/// A hit result mark.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Judgement {
    Miss,
    Meh,
    Ok,
    Great,
}

impl Judgement {
    /// lazer: HitResult.GetDescription, upper-cased by TextJudgementPiece.
    pub fn text(self) -> &'static str {
        match self {
            Judgement::Miss => "MISS",
            Judgement::Meh => "MEH",
            Judgement::Ok => "OK",
            Judgement::Great => "GREAT",
        }
    }

    /// lazer: OsuColour.ForHitResult.
    pub fn color(self) -> Color {
        match self {
            Judgement::Miss => [237.0 / 255.0, 17.0 / 255.0, 33.0 / 255.0, 1.0],
            Judgement::Meh => [1.0, 204.0 / 255.0, 34.0 / 255.0, 1.0],
            Judgement::Ok => [179.0 / 255.0, 217.0 / 255.0, 68.0 / 255.0, 1.0],
            Judgement::Great => [102.0 / 255.0, 204.0 / 255.0, 1.0, 1.0],
        }
    }
}

/// Deterministic 0..1 value from two integers (lazer rolls `RNG.NextSingle`; the picture must not change
/// between runs).
fn hash01(a: u32, b: u32) -> f32 {
    let mut x = a.wrapping_mul(0x9E37_79B9) ^ b.wrapping_mul(0x85EB_CA6B).rotate_left(13);
    x ^= x >> 15;
    x = x.wrapping_mul(0x2C1B_3C6D);
    x ^= x >> 12;
    (x & 0xFFFF) as f32 / 65535.0
}

/// The ring burst of a judgement. lazer: ArgonJudgementPiece.RingExplosion: small and large rings (4 px
/// thick) that fly out from 0.3 of their distance over 600 ms (OutQuint) while the burst fades in 1000 ms
/// (OutQuint), additive in the result colour. `e` is milliseconds since the result, `seed` varies the ring
/// directions (lazer rolls `RNG.NextSingle`; the picture must not change between runs), `scale` is the
/// object's scale. Misses have no rings.
/// lazer: ArgonJudgementPiece.cs ArgonJudgementPiece.RingExplosion.PlayAnimation
pub fn judgement_rings(scene: &mut Scene, pos: [f32; 2], scale: f32, kind: Judgement, e: f64, seed: u32) {
    if !(0.0..1000.0).contains(&e) {
        return;
    }
    let (small, large, travel) = match kind {
        Judgement::Miss => return,
        Judgement::Meh => (3, 0, 52.0 * 0.3),
        Judgement::Ok => (4, 0, 52.0 * 0.6),
        Judgement::Great => (4, 4, 52.0),
    };
    let col = kind.color();
    let ring_fade = 1.0 - out_quint((e / 1000.0).clamp(0.0, 1.0)) as f32;
    let burst = out_quint((e / 600.0).clamp(0.0, 1.0)) as f32;
    for i in 0..(small + large) {
        let size = if i < small { 9.0 } else { 14.0 };
        let dir = (hash01(seed, i as u32) * 360.0).to_radians();
        let dist = lerp(travel / 2.0, travel, hash01(seed ^ 0x55AA, i as u32));
        let d = lerp(0.3, 1.0, burst) * dist;
        let c = [pos[0] + dir.cos() * d * scale, pos[1] + dir.sin() * d * scale];
        scene.ring(c, size / 2.0 * scale, 4.0 * scale, with_alpha(col, ring_fade), with_alpha(col, ring_fade), 0.0, Blend::Additive);
    }
}

/// What a judgement text looks like at one moment: where, how big (times 20 px text), turned by how much
/// (radians), and in which colour.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct JudgementText {
    pub pos: [f32; 2],
    pub scale: f32,
    pub rotation: f32,
    pub color: Color,
}

/// lazer: ArgonJudgementPiece.PlayAnimation. Hits: the whole piece fades in 800 ms, the text fades in over
/// 300 ms (OutQuint) while growing from 1 to 1.2 over 1800 ms (OutQuint). Misses: fade 800 ms, scale 1.6 to 1
/// in 100 ms (In), fall 100 px over 800 ms (InQuint) and turn 40 degrees (InQuint). `None` once gone.
pub fn judgement_text(pos: [f32; 2], scale: f32, kind: Judgement, e: f64) -> Option<JudgementText> {
    if !(0.0..800.0).contains(&e) {
        return None;
    }
    let col = kind.color();
    let fade = 1.0 - (e / 800.0) as f32;
    if kind == Judgement::Miss {
        let t = (e / 800.0) as f32;
        let s = lerp(1.6, 1.0, ((e / 100.0).clamp(0.0, 1.0) as f32).powi(2));
        return Some(JudgementText {
            pos: [pos[0], pos[1] + 100.0 * t.powi(5) * scale],
            scale: s * scale,
            rotation: 40f32.to_radians() * t.powi(5),
            color: with_alpha(col, fade),
        });
    }
    let in_a = out_quint((e / 300.0).clamp(0.0, 1.0)) as f32;
    let grow = lerp(1.0, 1.2, out_quint((e / 1800.0).clamp(0.0, 1.0)) as f32);
    Some(JudgementText { pos, scale: grow * scale, rotation: 0.0, color: with_alpha(col, fade * in_a) })
}

/// lazer: ArgonJudgementPieceSliderTickMiss (shown for a missed tick, repeat or tail instead of a text): a
/// 12 px additive disc, red for a missed tick or repeat and grey for a missed tail (OsuColour.ForHitResult),
/// scaled 1.4 to 1 in 150 ms (Out) while it fades out linearly over 600 ms. `scale` is the slider's scale and
/// `e` milliseconds since the miss.
pub fn slider_part_miss(scene: &mut Scene, pos: [f32; 2], scale: f32, tail: bool, e: f64) {
    if !(0.0..600.0).contains(&e) {
        return;
    }
    let col = if tail { [0.5, 0.5, 0.5, 1.0] } else { Judgement::Miss.color() };
    let s = lerp(1.4, 1.0, crate::anim::out_quad((e / 150.0).min(1.0)) as f32);
    let a = 1.0 - (e / 600.0) as f32;
    scene.disc(pos, 6.0 * scale * s, with_alpha(col, a), with_alpha(col, a), Blend::Additive);
}
