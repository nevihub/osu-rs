//! osu-framework fonts: BMFont binary files (`.bin`, with their `_N.png` pages), read the way the framework's
//! `GlyphStore` and `FontStore` read them, giving the glyph metrics `TextBuilder` needs and a texture per glyph for
//! [`Scene::ui_quad`](crate::Scene::ui_quad).
//!
//! framework: osu.Framework/IO/Stores/GlyphStore.cs (file names, glyph metrics, kerning, the glyph bitmap),
//! IO/Stores/FontStore.cs (`Get(fontName, character)`: the first font whose name ends with the requested name and has
//! the character), Text/TexturedCharacterGlyph.cs and Text/CharacterGlyph.cs (metrics scaled by `1 / ScaleAdjust`,
//! kerning from the glyph's own font).
//!
//! The older `bmfont.rs` draws the stable-era menu with whole page pictures; it does not carry the per-glyph page,
//! kerning of the framework's kind or the texture per glyph, so this is a separate reader.

use crate::registry::register_ui_image_in;
use crate::ui::Wrap;
use crate::ui_place::UiStore;
use crate::ui::UiImage;
use std::collections::HashMap;
use std::fmt;
use std::hash::{Hash, Hasher};
use std::sync::{Arc, Mutex, OnceLock, Weak};

#[derive(Debug)]
pub struct FontError(pub String);

impl fmt::Display for FontError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "font: {}", self.0)
    }
}

impl std::error::Error for FontError {}

/// A glyph of a [`FontStore`], with the metrics of `TexturedCharacterGlyph` (already scaled by `1 / ScaleAdjust`: a font
/// made at 100 pixels with the default scale adjust of 100 has metrics in units of one font size).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TexturedGlyph {
    pub character: char,
    /// Index of the font in the store the glyph came from (its kerning table).
    pub font: u16,
    pub x_offset: f32,
    pub y_offset: f32,
    pub x_advance: f32,
    /// `Baseline`: the font's `common.base`, scaled.
    pub baseline: f32,
    /// `Texture.Width * Scale`, `Texture.Height * Scale`.
    pub width: f32,
    pub height: f32,
    /// `None` for a glyph without pixels (a zero-sized bitmap).
    pub texture: Option<UiImage>,
}

impl TexturedGlyph {
    /// framework: Text/ITexturedCharacterGlyph.cs TexturedCharacterGlyphExtensions.IsWhiteSpace
    pub fn is_white_space(&self) -> bool {
        self.character.is_whitespace()
    }
}

#[derive(Clone, Copy, Debug)]
struct RawGlyph {
    x: u16,
    y: u16,
    w: u16,
    h: u16,
    x_offset: i16,
    y_offset: i16,
    x_advance: i16,
    page: u8,
}

struct PageImage {
    w: u32,
    h: u32,
    px: Pixels,
}

enum Pixels {
    Rgba(Vec<u8>),
    /// Every pixel is (255, 255, 255, a): the alpha bytes.
    WhiteAlpha(Vec<u8>),
}

impl PageImage {
    fn pixel(&self, i: usize) -> [u8; 4] {
        match &self.px {
            Pixels::Rgba(v) => [v[i * 4], v[i * 4 + 1], v[i * 4 + 2], v[i * 4 + 3]],
            Pixels::WhiteAlpha(a) => [255, 255, 255, a[i]],
        }
    }
}

/// One BMFont page: its PNG bytes, decoded to RGBA the first time a glyph is cut from it. Pages with the same bytes are
/// one object for the whole process (every screen makes its own `FontStore` of the same fonts), so a page is decoded once
/// and is freed when the last store using it goes.
struct SharedPage {
    png: Box<[u8]>,
    image: OnceLock<PageImage>,
}

impl SharedPage {
    fn image(&self) -> &PageImage {
        self.image.get_or_init(|| {
            let img = image::load_from_memory(&self.png).expect("font page PNG (its header was checked when the font was added)").to_rgba8();
            let (w, h) = img.dimensions();
            // font pages are white with an alpha channel: keep the alpha alone (a quarter of the bytes) when every pixel is white
            let rgba = img.into_raw();
            let px = if rgba.chunks_exact(4).all(|p| p[..3] == [255, 255, 255]) { Pixels::WhiteAlpha(rgba.chunks_exact(4).map(|p| p[3]).collect()) } else { Pixels::Rgba(rgba) };
            PageImage { w, h, px }
        })
    }
}

/// The live pages by a hash of their PNG bytes (equal bytes are compared too).
fn shared_page(png: &[u8]) -> Arc<SharedPage> {
    static PAGES: OnceLock<Mutex<HashMap<u64, Vec<Weak<SharedPage>>>>> = OnceLock::new();
    let mut h = std::collections::hash_map::DefaultHasher::new();
    png.hash(&mut h);
    let key = h.finish();
    let mut g = PAGES.get_or_init(Default::default).lock().unwrap_or_else(|e| e.into_inner());
    let bucket = g.entry(key).or_default();
    bucket.retain(|w| w.strong_count() > 0);
    if let Some(p) = bucket.iter().filter_map(Weak::upgrade).find(|p| *p.png == *png) {
        return p;
    }
    let p = Arc::new(SharedPage { png: png.into(), image: OnceLock::new() });
    bucket.push(Arc::downgrade(&p));
    p
}

/// Where a font's glyph bitmaps are registered and under which names.
type TextureNaming = (UiStore, fn(char) -> String);

struct Font {
    /// `GlyphStore.FontName`: the last path segment of the asset name, for example `Torus-Regular`.
    name: String,
    line_height: u16,
    base: u16,
    chars: HashMap<char, RawGlyph>,
    kerning: HashMap<(char, char), i16>,
    pages: Vec<Arc<SharedPage>>,
    glyphs: HashMap<char, TexturedGlyph>,
    /// See `FontStore::name_last_font_textures`.
    texture_name: Option<TextureNaming>,
}

fn u16_at(b: &[u8], i: usize) -> Option<u16> {
    Some(u16::from_le_bytes(b.get(i..i + 2)?.try_into().ok()?))
}
fn i16_at(b: &[u8], i: usize) -> Option<i16> {
    Some(i16::from_le_bytes(b.get(i..i + 2)?.try_into().ok()?))
}
fn u32_at(b: &[u8], i: usize) -> Option<u32> {
    Some(u32::from_le_bytes(b.get(i..i + 4)?.try_into().ok()?))
}

/// What a `.bin` holds that the framework reads: common block (line height, base, page count), characters, kerning pairs.
struct Parsed {
    line_height: u16,
    base: u16,
    page_count: u16,
    chars: HashMap<char, RawGlyph>,
    kerning: HashMap<(char, char), i16>,
}

/// framework: SharpFNT `BitmapFont.FromStream(s, FormatHint.Binary)` (binary format version 3: blocks 1 info, 2 common,
/// 3 pages, 4 chars of 20 bytes, 5 kerning pairs of 10 bytes).
fn parse_bin(bin: &[u8]) -> Result<Parsed, FontError> {
    let bad = |what: &str| FontError(format!("bad BMFont binary: {what}"));
    if bin.len() < 4 || &bin[..3] != b"BMF" {
        return Err(bad("no BMF header"));
    }
    if bin[3] != 3 {
        return Err(bad("only version 3 is read"));
    }
    let (mut line_height, mut base, mut page_count) = (None, None, None);
    let (mut chars_block, mut kern_block): (&[u8], &[u8]) = (&[], &[]);
    let mut p = 4;
    while p + 5 <= bin.len() {
        let kind = bin[p];
        let mut len = u32_at(bin, p + 1).ok_or_else(|| bad("block size"))? as usize;
        if kind == 1 {
            // framework: SharpFNT reads the info block's fields in turn (14 fixed bytes, then the zero-terminated name) and carries on
            // from where the last field ended, not from the declared size; four of lazer's Noto files declare it one byte too long.
            let rest = bin.get(p + 5 + 14..).ok_or_else(|| bad("info block"))?;
            let nul = rest.iter().position(|&b| b == 0).ok_or_else(|| bad("info block name"))?;
            len = 14 + nul + 1;
        }
        let block = bin.get(p + 5..p + 5 + len).ok_or_else(|| bad("block runs past the end"))?;
        match kind {
            2 => {
                line_height = u16_at(block, 0);
                base = u16_at(block, 2);
                page_count = u16_at(block, 8);
            }
            4 => chars_block = block,
            5 => kern_block = block,
            _ => {}
        }
        p += 5 + len;
    }
    let (Some(line_height), Some(base), Some(page_count)) = (line_height, base, page_count) else { return Err(bad("no common block")) };
    let mut chars = HashMap::new();
    for c in chars_block.chunks_exact(20) {
        let id = u32_at(c, 0).ok_or_else(|| bad("char"))?;
        // A character beyond the BMP (or a lone surrogate) cannot be asked for by a C# `char`.
        let Some(ch) = char::from_u32(id).filter(|c| (*c as u32) <= 0xFFFF) else { continue };
        chars.insert(
            ch,
            RawGlyph {
                x: u16_at(c, 4).ok_or_else(|| bad("char"))?,
                y: u16_at(c, 6).ok_or_else(|| bad("char"))?,
                w: u16_at(c, 8).ok_or_else(|| bad("char"))?,
                h: u16_at(c, 10).ok_or_else(|| bad("char"))?,
                x_offset: i16_at(c, 12).ok_or_else(|| bad("char"))?,
                y_offset: i16_at(c, 14).ok_or_else(|| bad("char"))?,
                x_advance: i16_at(c, 16).ok_or_else(|| bad("char"))?,
                page: c[18],
            },
        );
    }
    let mut kerning = HashMap::new();
    for k in kern_block.chunks_exact(10) {
        let a = u32_at(k, 0).and_then(char::from_u32);
        let b = u32_at(k, 4).and_then(char::from_u32);
        if let (Some(a), Some(b), Some(amount)) = (a, b, i16_at(k, 8)) {
            kerning.insert((a, b), amount);
        }
    }
    Ok(Parsed { line_height, base, page_count, chars, kerning })
}

/// framework: GlyphStore.GetFilenameForPage: `{asset}_{page}.png`, the page number padded to the digits of the last page.
fn page_file_name(asset: &str, page: u32, pages: u16) -> String {
    let width = (pages.saturating_sub(1)).to_string().len();
    format!("{asset}_{page:0width$}.png")
}

/// The fonts of a framework `FontStore`, in the order they were added.
pub struct FontStore {
    /// `1 / ScaleAdjust`, as the framework computes it (`float`).
    scale: f32,
    fonts: Vec<Font>,
}

impl FontStore {
    /// `scale_adjust` is the store's `ScaleAdjust`: the raw pixel height of the fonts, 100 for the framework's default
    /// and for lazer's.
    pub fn new(scale_adjust: f32) -> Self {
        FontStore { scale: 1.0 / scale_adjust, fonts: Vec::new() }
    }

    /// Adds a font: the `.bin` bytes and the PNG bytes of its pages in page order. `asset_name` is the asset path the
    /// framework would be given (`Fonts/Torus/Torus-Regular`); the font's name is its last segment.
    pub fn add_font(&mut self, asset_name: &str, bin: &[u8], page_pngs: &[&[u8]]) -> Result<(), FontError> {
        let parsed = parse_bin(bin)?;
        if page_pngs.len() < parsed.page_count as usize {
            return Err(FontError(format!("{asset_name}: {} pages needed, {} given", parsed.page_count, page_pngs.len())));
        }
        let mut pages = Vec::new();
        for (i, png) in page_pngs.iter().take(parsed.page_count as usize).enumerate() {
            // the PNG is decoded when a glyph is first cut from the page; its header is read now so a bad file still fails here
            image::ImageReader::new(std::io::Cursor::new(png)).with_guessed_format().and_then(|r| r.into_dimensions().map_err(std::io::Error::other))
                .map_err(|e| FontError(format!("{asset_name}: page {i}: {e}")))?;
            pages.push(shared_page(png));
        }
        self.fonts.push(Font {
            name: asset_name.rsplit('/').next().unwrap_or(asset_name).to_string(),
            line_height: parsed.line_height,
            base: parsed.base,
            chars: parsed.chars,
            kerning: parsed.kerning,
            pages,
            glyphs: HashMap::new(),
            texture_name: None,
        });
        Ok(())
    }

    /// For the font added last: its glyph bitmaps are pictures of `store` called `namer(character)` instead of `{font}/{character}` in the
    /// font atlas. For stores that build a font out of whole textures (lazer's `argon-counter`: `Gameplay/Fonts/argon-counter-<name>` of the
    /// texture store), so a recorded atlas script finds them under the names lazer used.
    pub fn name_last_font_textures(&mut self, store: UiStore, namer: fn(char) -> String) {
        if let Some(f) = self.fonts.last_mut() {
            f.texture_name = Some((store, namer));
        }
    }

    /// Adds a font from files named `{prefix}.bin` and `{prefix}_{page}.png` in `dir` (the layout of lazer's resources
    /// extracted into one folder, with `Fonts.Torus.Torus-Regular` as the prefix); the font's name is the part of
    /// `prefix` after the last `.` or `/`.
    pub fn add_font_files(&mut self, dir: &std::path::Path, prefix: &str) -> Result<(), FontError> {
        let read = |name: String| std::fs::read(dir.join(&name)).map_err(|e| FontError(format!("{name}: {e}")));
        let bin = read(format!("{prefix}.bin"))?;
        let parsed = parse_bin(&bin)?;
        let mut pngs = Vec::new();
        for p in 0..parsed.page_count as u32 {
            pngs.push(read(page_file_name(prefix, p, parsed.page_count))?);
        }
        let refs: Vec<&[u8]> = pngs.iter().map(Vec::as_slice).collect();
        let asset = prefix.replace('.', "/");
        self.add_font(&asset, &bin, &refs)
    }

    /// Names of the fonts, in order.
    pub fn font_names(&self) -> impl Iterator<Item = &str> {
        self.fonts.iter().map(|f| f.name.as_str())
    }

    /// `GlyphStore.HasGlyph` of the font called exactly `name`.
    pub fn has_glyph(&self, name: &str, character: char) -> bool {
        self.fonts.iter().any(|f| f.name == name && f.chars.contains_key(&character))
    }

    /// The font's `Common.Base` (the baseline) and `LineHeight`, in font pixels (unscaled).
    pub fn common(&self, name: &str) -> Option<(u16, u16)> {
        self.fonts.iter().find(|f| f.name == name).map(|f| (f.base, f.line_height))
    }

    /// framework: FontStore.Get(fontName, character). The first font whose name ends with `font_name` and has the
    /// character gives it; `None` when no font does. The glyph's bitmap is registered as a UI picture the first time.
    pub fn get(&mut self, font_name: &str, character: char) -> Option<TexturedGlyph> {
        let scale = self.scale;
        for (index, font) in self.fonts.iter_mut().enumerate() {
            if !font.name.ends_with(font_name) || !font.chars.contains_key(&character) {
                continue;
            }
            if let Some(g) = font.glyphs.get(&character) {
                return Some(*g);
            }
            let raw = font.chars[&character];
            let glyph = TexturedGlyph {
                character,
                font: index as u16,
                x_offset: raw.x_offset as f32 * scale,
                y_offset: raw.y_offset as f32 * scale,
                x_advance: raw.x_advance as f32 * scale,
                baseline: font.base as f32 * scale,
                width: raw.w as f32 * scale,
                height: raw.h as f32 * scale,
                texture: load_character(font, character, &raw),
            };
            font.glyphs.insert(character, glyph);
            return Some(glyph);
        }
        None
    }

    /// Pre-loads the glyphs for every character in `chars` from `font_name`, registering their UI images
    /// and appending their handles to `out`. Calling this ahead of gameplay avoids cold-start glyph
    /// extraction and atlas upload spikes on the first frames where counters or judgements appear.
    pub fn prewarm_chars(&mut self, font_name: &str, chars: &str, out: &mut Vec<UiImage>) {
        for ch in chars.chars() {
            if let Some(g) = self.get(font_name, ch)
                && let Some(img) = g.texture
            {
                out.push(img);
            }
        }
    }

    /// framework: TexturedCharacterGlyph.GetKerning(lastGlyph): the kerning between `last` and `glyph` from the font `glyph`
    /// came from, scaled.
    pub fn kerning(&self, glyph: &TexturedGlyph, last: char) -> f32 {
        let amount = self.fonts.get(glyph.font as usize).and_then(|f| f.kerning.get(&(last, glyph.character))).copied().unwrap_or(0);
        amount as f32 * self.scale
    }
}

/// framework: GlyphStore.LoadCharacter: the character's rectangle of its page; pixels past the page's edge are transparent white.
fn load_character(font: &Font, character: char, c: &RawGlyph) -> Option<UiImage> {
    if c.w == 0 || c.h == 0 {
        return None;
    }
    let page = font.pages.get(c.page as usize)?.image();
    let (w, h) = (c.w as usize, c.h as usize);
    let readable_h = (h as i64).min(page.h as i64 - c.y as i64);
    let readable_w = (w as i64).min(page.w as i64 - c.x as i64);
    let mut rgba = vec![0u8; w * h * 4];
    for y in 0..h {
        for x in 0..w {
            let d = (y * w + x) * 4;
            if (x as i64) < readable_w && (y as i64) < readable_h {
                let s = (c.y as usize + y) * page.w as usize + c.x as usize + x;
                let mut px = page.pixel(s);
                // lazer: framework RawCachingGlyphStore.createCachedPageInfo / createTextureUpload (the glyph store `Game.AddFont` makes for every
                // font of the game's `FontStore`): a page is cached as its alpha bytes alone and each glyph pixel is rebuilt as
                // `Rgba32(255, 255, 255, alpha)`, whatever colours the PNG holds. Venera's and Noto's pages hold black under their transparent
                // pixels, which the atlas' mip chain would otherwise average into the glyph edges (PROVEN: with this the rank and badge letters of
                // the results screen match the oracle to 1/255, without it they differ by up to 21/255). A font with its own texture naming
                // (the counter fonts of the Argon HUD, `GlyphStore` subclasses reading a texture store) keeps the page's colours.
                if font.texture_name.is_none() {
                    px[..3].copy_from_slice(&[255, 255, 255]);
                }
                rgba[d..d + 4].copy_from_slice(&px);
            } else {
                rgba[d..d + 4].copy_from_slice(&[255, 255, 255, 0]);
            }
        }
    }
    // framework: FontStore.Get(fontName, character): the texture is `Get("{store.FontName}/{character}")`, in the font store's atlas
    match font.texture_name {
        Some((store, namer)) => register_ui_image_in(store, Some(&namer(character)), rgba, w as u32, h as u32, Wrap::None, Wrap::None),
        None => register_ui_image_in(UiStore::Fonts, Some(&format!("{}/{}", font.name, character)), rgba, w as u32, h as u32, Wrap::None, Wrap::None),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A `.bin` whose info block declares one byte more than it holds (four of lazer's Noto fonts): the blocks after it are still found, as
    /// SharpFNT's reader (fields in turn) finds them.
    #[test]
    fn an_info_block_declared_one_byte_long_is_read_as_its_fields() {
        let mut bin = b"BMF\x03".to_vec();
        let name = b"Noto\0";
        bin.push(1);
        bin.extend((14 + name.len() as u32 + 1).to_le_bytes());
        bin.extend([0u8; 14]);
        bin.extend(name);
        bin.push(2);
        bin.extend(15u32.to_le_bytes());
        bin.extend([16, 0, 12, 0, 0, 0, 0, 0, 1, 0, 0, 0, 0, 0, 0]);
        let parsed = parse_bin(&bin).expect("parses");
        assert_eq!((parsed.line_height, parsed.base, parsed.page_count), (16, 12, 1));
    }
}
