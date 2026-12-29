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

use crate::packed_alpha::PackedAlpha;
use crate::ui::Wrap;
use crate::ui_place::UiStore;
use crate::ui::UiImage;
use std::collections::{BTreeMap, HashMap};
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
    WhiteAlpha(PackedAlpha),
    /// Alpha bytes alone: white under nonzero alpha, transparent black (0, 0, 0, 0) under zero alpha (lazer's Noto palette).
    AlphaTransparentBlack(PackedAlpha),
}

impl Pixels {
    /// Row `y` of a page `w` pixels wide as RGBA, from column `x` for as many pixels as `out` holds. `scratch` is reused between rows.
    fn row(&self, w: usize, y: usize, x: usize, out: &mut [u8], scratch: &mut Vec<u8>) {
        let (alpha, black) = match self {
            Pixels::Rgba(v) => return out.copy_from_slice(&v[(y * w + x) * 4..][..out.len()]),
            Pixels::WhiteAlpha(a) => (a, false),
            Pixels::AlphaTransparentBlack(a) => (a, true),
        };
        alpha.row(y, scratch);
        for (px, &a) in out.as_chunks_mut::<4>().0.iter_mut().zip(&scratch[x..]) {
            *px = if black && a == 0 { [0; 4] } else { [255, 255, 255, a] };
        }
    }

    fn blank() -> Pixels {
        Pixels::Rgba(Vec::new())
    }

    #[cfg(test)]
    fn stored_bytes(&self) -> usize {
        match self {
            Pixels::Rgba(v) => v.len(),
            Pixels::WhiteAlpha(a) | Pixels::AlphaTransparentBlack(a) => a.stored_bytes(),
        }
    }
}

/// Both grayscale+alpha and RGBA pages store alpha last. Only omit the colour
/// channels when every pixel can be reconstructed, even under zero alpha.
fn pack_alpha<const N: usize>(px: &[[u8; N]], w: usize) -> Option<Pixels> {
    let alpha = N - 1;
    let packed = || PackedAlpha::new(w, px.iter().map(|p| p[alpha]));
    if px.iter().all(|p| p[..alpha].iter().all(|&c| c == 255)) {
        Some(Pixels::WhiteAlpha(packed()))
    } else if px.iter().all(|p| {
        let expected = if p[alpha] == 0 { 0 } else { 255 };
        p[..alpha].iter().all(|&c| c == expected)
    }) {
        Some(Pixels::AlphaTransparentBlack(packed()))
    } else {
        None
    }
}

fn compress(rgba: Vec<u8>, w: usize) -> Pixels {
    pack_alpha(rgba.as_chunks::<4>().0, w).unwrap_or(Pixels::Rgba(rgba))
}

fn compress_page(img: image::DynamicImage) -> Pixels {
    let width = img.width() as usize;
    if let Some(gray) = img.as_luma_alpha8() {
        // Inter and Torus can go straight from two channels to packed alpha.
        return pack_alpha(gray.as_raw().as_chunks::<2>().0, width)
            .unwrap_or_else(|| Pixels::Rgba(img.into_rgba8().into_raw()));
    }
    compress(img.into_rgba8().into_raw(), width)
}

/// One BMFont page: its PNG bytes, decoded to RGBA the first time a glyph is cut from it. Pages with the same bytes are
/// one object for the whole process (every screen makes its own `FontStore` of the same fonts), so a page is decoded once
/// and is freed when the last store using it goes.
struct SharedPage {
    png: PageSource,
    image: Mutex<Option<Arc<PageImage>>>,
}

/// While a play runs: which fonts rest, and their pages for [`restore_font_pages`] to decode again.
type Resting = (fn(&str) -> bool, Vec<Weak<SharedPage>>);
static RESTING: Mutex<Option<Resting>> = Mutex::new(None);
/// The fonts of files that a store still uses.
static SOURCES: Mutex<BTreeMap<(std::path::PathBuf, String), Weak<FontSource>>> = Mutex::new(BTreeMap::new());

/// A play starts: the fonts of files that `rests` picks by prefix (`Fonts.Inter.Inter-Bold`) let their decoded pages go. Glyphs already
/// uploaded stay; one that is new or not uploaded yet decodes its page (7 to 9 ms), so a font the play draws with must keep its own.
pub fn rest_font_pages(rests: fn(&str) -> bool) {
    let mut resting = RESTING.lock().unwrap_or_else(|e| e.into_inner());
    let (now, list) = resting.get_or_insert_with(|| (rests, Vec::new()));
    *now = rests;
    for source in SOURCES.lock().unwrap_or_else(|e| e.into_inner()).values().filter_map(Weak::upgrade).filter(|s| s.rests(rests)) {
        for page in source.loaded.get().iter().flat_map(|l| l.pages()) {
            if page.image.lock().unwrap_or_else(|e| e.into_inner()).take().is_some() {
                list.push(Arc::downgrade(page));
            }
        }
    }
}

/// The play is over: the pages [`rest_font_pages`] let go are decoded again on a thread of their own.
pub fn restore_font_pages() {
    let pages = RESTING.lock().unwrap_or_else(|e| e.into_inner()).take().map(|r| r.1).unwrap_or_default();
    if !pages.is_empty() {
        // no thread could be made: a page is decoded when a glyph is next cut from it
        let _ = std::thread::Builder::new().name("font-warm".into()).spawn(move || pages.iter().filter_map(Weak::upgrade).for_each(|p| p.warm(true)));
    }
}

/// Where a page's PNG comes from: bytes the caller gave, or a file read when a glyph is first cut from the page (a font that is
/// never asked for a glyph, as Noto's pages are in a game with Latin titles, never costs its compressed pictures).
enum PageSource {
    Bytes(Box<[u8]>),
    File(std::path::PathBuf),
}

impl SharedPage {
    /// Decodes the page ahead of its first glyph; one of a font that `rests` waits for the end of a running play.
    fn warm(self: &Arc<Self>, rests: bool) {
        if rests && let Some((_, list)) = RESTING.lock().unwrap_or_else(|e| e.into_inner()).as_mut() {
            return list.push(Arc::downgrade(self));
        }
        self.image();
    }

    fn image(&self) -> Arc<PageImage> {
        let decode = || {
            let read;
            let png: &[u8] = match &self.png {
                PageSource::Bytes(b) => b,
                PageSource::File(path) => match std::fs::read(path) {
                    Ok(bytes) => {
                        read = bytes;
                        &read
                    }
                    // a page that went missing after the font was added: its glyphs draw as nothing rather than stopping the game
                    Err(e) => {
                        eprintln!("font page {}: {e}; its glyphs are left blank", path.display());
                        return PageImage { w: 0, h: 0, px: Pixels::blank() };
                    }
                },
            };
            let img = match image::load_from_memory(png) {
                Ok(img) => img,
                Err(e) => {
                    eprintln!("font page PNG: {e}; its glyphs are left blank");
                    return PageImage { w: 0, h: 0, px: Pixels::blank() };
                }
            };
            let (w, h) = (img.width(), img.height());
            let px = compress_page(img);
            PageImage { w, h, px }
        };
        Arc::clone(self.image.lock().unwrap_or_else(|e| e.into_inner()).get_or_insert_with(|| Arc::new(decode())))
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
    if let Some(p) = bucket.iter().filter_map(Weak::upgrade).find(|p| matches!(&p.png, PageSource::Bytes(b) if **b == *png)) {
        return p;
    }
    let p = Arc::new(SharedPage { png: PageSource::Bytes(png.into()), image: Mutex::default() });
    bucket.push(Arc::downgrade(&p));
    p
}

/// The page of a file: one object for the whole process per path (every screen's store of the same font shares it).
fn shared_file_page(path: std::path::PathBuf) -> Arc<SharedPage> {
    static PAGES: OnceLock<Mutex<HashMap<std::path::PathBuf, Weak<SharedPage>>>> = OnceLock::new();
    let mut g = PAGES.get_or_init(Default::default).lock().unwrap_or_else(|e| e.into_inner());
    if let Some(p) = g.get(&path).and_then(Weak::upgrade) {
        return p;
    }
    g.retain(|_, w| w.strong_count() > 0);
    let p = Arc::new(SharedPage { png: PageSource::File(path.clone()), image: Mutex::default() });
    g.insert(path, Arc::downgrade(&p));
    p
}

/// Where a font's glyph bitmaps are registered and under which names.
type TextureNaming = (UiStore, fn(char) -> String);

#[derive(Clone)]
struct Font {
    /// `GlyphStore.FontName`: the last path segment of the asset name, for example `Torus-Regular`.
    name: String,
    /// The metrics, characters, kerning and pages; for a font added from files, read when first asked for or warmed
    /// (`FontStore::warm`), and shared by every store of the same font.
    source: Arc<FontSource>,
    /// See `FontStore::name_last_font_textures`.
    texture_name: Option<TextureNaming>,
    /// Texture glyphs whose pixel density differs from the store default.
    scales: Box<[(char, f32)]>,
}

impl Font {
    // lazer: LegacySpriteText.cs LegacyGlyphStore.Get uses 1 / texture.ScaleAdjust for this character.
    fn glyph_scale(&self, character: char, default: f32) -> f32 {
        self.scales.iter().find(|(c, _)| *c == character).map_or(default, |(_, adjust)| 1.0 / adjust)
    }

    /// Whether warming this font decodes every page (the FontAwesome icon fonts).
    fn warm_all_pages(&self) -> bool {
        self.name.starts_with("FontAwesome")
    }

    fn warm(&self) {
        self.source.warm_pages(self.warm_all_pages());
    }

    fn warm_async(&self) {
        self.source.warm_async(self.warm_all_pages());
    }
}

/// A skin picture used as a whole glyph, with the name and scale of the file that supplied it.
pub struct TextureGlyph {
    pub character: char,
    pub name: String,
    pub width: u32,
    pub height: u32,
    pub scale: f32,
    pub rgba: Arc<[u8]>,
}

enum GlyphBitmaps {
    Pages(Vec<Arc<SharedPage>>),
    // Moved into the UI registry on first use so atlas order follows the drawables.
    Pictures(Mutex<HashMap<char, TextureGlyph>>),
}

impl Default for GlyphBitmaps {
    fn default() -> Self {
        GlyphBitmaps::Pages(Vec::new())
    }
}

/// What a font's `.bin` and pages give. `chars` is a sorted table (a binary search over a vector holds a Noto font's
/// twenty thousand characters in about half of what a hash map would).
#[derive(Default)]
struct Loaded {
    line_height: u16,
    base: u16,
    chars: Vec<(char, RawGlyph)>,
    kerning: Kerning,
    bitmaps: GlyphBitmaps,
}

impl Loaded {
    /// The East Asian fonts of files (Noto CJK and Hangul, 31 pages and more): a glyph is cut from its page at once.
    fn big(&self) -> bool {
        self.pages().len() > 8 && matches!(self.pages()[0].png, PageSource::File(_))
    }

    fn pages(&self) -> &[Arc<SharedPage>] {
        match &self.bitmaps {
            GlyphBitmaps::Pages(pages) => pages,
            GlyphBitmaps::Pictures(_) => &[],
        }
    }

    fn glyph(&self, c: char) -> Option<&RawGlyph> {
        self.chars.binary_search_by_key(&c, |e| e.0).ok().map(|i| &self.chars[i].1)
    }
}

/// The kerning pairs, grouped by their first character: an Inter font has 73,000, which take 4 bytes each this way.
#[derive(Default)]
struct Kerning {
    /// Each first character and where its run in `pairs` ends (it starts where the one before ends).
    firsts: Box<[(u16, u32)]>,
    /// The second characters and their amounts, ascending in each run.
    pairs: Box<[(u16, i16)]>,
}

impl Kerning {
    /// `pairs` as the file lists them; a pair listed twice keeps its last entry, as a map's insert does.
    fn new(mut pairs: Vec<(u16, u16, i16)>) -> Kerning {
        pairs.reverse();
        pairs.sort_by_key(|e| (e.0, e.1));
        pairs.dedup_by_key(|e| (e.0, e.1));
        let mut firsts: Vec<(u16, u32)> = Vec::new();
        for (i, e) in pairs.iter().enumerate() {
            match firsts.last_mut() {
                Some(run) if run.0 == e.0 => run.1 = i as u32 + 1,
                _ => firsts.push((e.0, i as u32 + 1)),
            }
        }
        Kerning { firsts: firsts.into(), pairs: pairs.iter().map(|e| (e.1, e.2)).collect() }
    }

    fn get(&self, last: char, c: char) -> Option<i16> {
        let (last, c) = (u16::try_from(last as u32).ok()?, u16::try_from(c as u32).ok()?);
        let i = self.firsts.binary_search_by_key(&last, |e| e.0).ok()?;
        let start = if i == 0 { 0 } else { self.firsts[i - 1].1 };
        let run = &self.pairs[start as usize..self.firsts[i].1 as usize];
        run.binary_search_by_key(&c, |e| e.0).ok().map(|i| run[i].1)
    }
}

/// A font's data, now or when first needed.
struct FontSource {
    files: Option<(std::path::PathBuf, String)>,
    loaded: OnceLock<Loaded>,
    /// framework: `TextureStore.Get` caches a texture by name for the store's lifetime (the game's, so the process's): a glyph drawn
    /// again is the same texture whichever `FontStore` of the catalogue draws it. For a font of files the map outlives the source
    /// (see `of_files`), so a catalogue dropped and read again finds its glyphs.
    glyph_images: Arc<Mutex<HashMap<char, Option<UiImage>>>>,
    /// Set by `FontStore::lease_last_font_textures`: the glyph pictures belong to the font and are freed with it (a skin's number
    /// glyphs: lazer disposes a skin's texture store with the skin). They are kept here, so the font's drop releases them.
    leased: std::sync::atomic::AtomicBool,
    leases: Mutex<Vec<crate::UiImageLease>>,
    /// A background warm of this font's pages is running (or done): `warm_async` spawns at most one per source.
    warming: std::sync::atomic::AtomicBool,
}

impl FontSource {
    /// An icon font (its pages come as bytes) never rests.
    fn rests(&self, which: fn(&str) -> bool) -> bool {
        self.files.as_ref().is_some_and(|(_, prefix)| which(prefix))
    }

    fn get(&self) -> &Loaded {
        self.loaded.get_or_init(|| {
            let (dir, prefix) = self.files.as_ref().expect("a font with no files is loaded when it is added");
            // the `.bin` was checked when the font was added; if it is gone or broken now, the font has no characters (lookups fall
            // through to the next font, as for any character a font lacks) rather than stopping the game mid-frame
            let parsed = match std::fs::read(dir.join(format!("{prefix}.bin"))).map_err(|e| FontError(e.to_string())).and_then(|b| parse_bin(&b)) {
                Ok(p) => p,
                Err(e) => {
                    eprintln!("font {prefix}.bin: {e}; the font is left empty");
                    return Loaded::default();
                }
            };
            let pages = (0..parsed.page_count as u32).map(|p| shared_file_page(dir.join(page_file_name(prefix, p, parsed.page_count)))).collect();
            Loaded { line_height: parsed.line_height, base: parsed.base, chars: parsed.chars, kerning: parsed.kerning, bitmaps: GlyphBitmaps::Pages(pages) }
        })
    }

    /// Decodes the pages a first text is likely to cut glyphs from, so no frame pays a page decode (a 1024px PNG
    /// is 2-5 ms): every page when `all_pages` (the FontAwesome icon fonts, whose glyphs sit on any of their few
    /// pages), otherwise page 0 and every page holding a glyph below U+3000 (the Latin, Greek, Cyrillic, Hebrew,
    /// Arabic, Devanagari, Thai and symbol ranges a menu can ask for; a page with only CJK, Hangul syllables, single jamo
    /// (U+1100) or radicals (U+2E80) is left to its first glyph). The `.bin` parse (`get`) is warmed with it. Idempotent.
    fn warm_pages(&self, all_pages: bool) {
        let loaded = self.get();
        // A skin's pictures are decoded already.
        let GlyphBitmaps::Pages(pages) = &loaded.bitmaps else { return };
        if pages.is_empty() {
            return;
        }
        let mut warm = vec![false; pages.len()];
        warm[0] = true;
        if all_pages {
            warm.iter_mut().for_each(|w| *w = true);
        } else {
            for &(ch, raw) in &loaded.chars {
                if matches!(ch as u32, 0..0x1100 | 0x1200..0x2E80)
                    && let Some(w) = warm.get_mut(raw.page as usize)
                {
                    *w = true;
                }
            }
        }
        // Three pages at a time over all fonts: each decode holds a few megabytes until the page is packed, and a store adds
        // a dozen fonts at once. A glyph a frame needs meanwhile decodes its page itself, without waiting here.
        static SLOTS: [Mutex<()>; 3] = [const { Mutex::new(()) }; 3];
        static NEXT: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
        for (page, w) in pages.iter().zip(warm) {
            if w {
                let _slot = SLOTS[NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed) % SLOTS.len()].lock().unwrap_or_else(|e| e.into_inner());
                let rests = RESTING.lock().unwrap_or_else(|e| e.into_inner()).as_ref().is_some_and(|r| self.rests(r.0));
                page.warm(rests);
            }
        }
    }

    /// `warm_pages` on a helper thread per source, at most once per source however many stores add the font.
    fn warm_async(self: &Arc<FontSource>, all_pages: bool) {
        if self.warming.swap(true, std::sync::atomic::Ordering::Relaxed) {
            return;
        }
        let source = Arc::clone(self);
        if std::thread::Builder::new().name("font-warm".into()).spawn(move || source.warm_pages(all_pages)).is_err() {
            // no thread could be made: warming stays marked (the pages decode on first use as before)
            self.warming.store(false, std::sync::atomic::Ordering::Relaxed);
        }
    }

    /// The font added from files, shared with every other store that added the same files.
    fn of_files(dir: &std::path::Path, prefix: &str) -> Arc<FontSource> {
        type Key = (std::path::PathBuf, String);
        let mut g = SOURCES.lock().unwrap_or_else(|e| e.into_inner());
        let key = (dir.to_path_buf(), prefix.to_string());
        if let Some(s) = g.get(&key).and_then(Weak::upgrade) {
            return s;
        }
        g.retain(|_, w| w.strong_count() > 0);
        type Glyphs = Arc<Mutex<HashMap<char, Option<UiImage>>>>;
        static GLYPHS: OnceLock<Mutex<HashMap<Key, Glyphs>>> = OnceLock::new();
        let glyph_images = Arc::clone(GLYPHS.get_or_init(Default::default).lock().unwrap_or_else(|e| e.into_inner()).entry(key.clone()).or_default());
        let s = Arc::new(FontSource { files: Some(key.clone()), loaded: OnceLock::new(), glyph_images, leased: Default::default(), leases: Default::default(), warming: Default::default() });
        g.insert(key, Arc::downgrade(&s));
        s
    }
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
    chars: Vec<(char, RawGlyph)>,
    kerning: Kerning,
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
    let mut chars = Vec::with_capacity(chars_block.len() / 20);
    for c in chars_block.as_chunks::<20>().0.iter() {
        let id = u32_at(c, 0).ok_or_else(|| bad("char"))?;
        // A character beyond the BMP (or a lone surrogate) cannot be asked for by a C# `char`.
        let Some(ch) = char::from_u32(id).filter(|c| (*c as u32) <= 0xFFFF) else { continue };
        chars.push((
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
        ));
    }
    // a character listed twice keeps its last entry, as a map's insert does
    chars.reverse();
    chars.sort_by_key(|e| e.0);
    chars.dedup_by_key(|e| e.0);
    let mut kerning = Vec::with_capacity(kern_block.len() / 10);
    for k in kern_block.as_chunks::<10>().0.iter() {
        // Like the characters: a pair beyond the BMP cannot be asked for.
        let bmp = |i| u32_at(k, i).and_then(|c| u16::try_from(c).ok());
        if let (Some(a), Some(b), Some(amount)) = (bmp(0), bmp(4), i16_at(k, 8)) {
            kerning.push((a, b, amount));
        }
    }
    chars.shrink_to_fit();
    Ok(Parsed { line_height, base, page_count, chars, kerning: Kerning::new(kerning) })
}

/// framework: GlyphStore.GetFilenameForPage: `{asset}_{page}.png`, the page number padded to the digits of the last page.
fn page_file_name(asset: &str, page: u32, pages: u16) -> String {
    let width = (pages.saturating_sub(1)).to_string().len();
    format!("{asset}_{page:0width$}.png")
}

/// The fonts of a framework `FontStore`, in the order they were added.
#[derive(Clone)]
pub struct FontStore {
    /// `1 / ScaleAdjust`, as the framework computes it (`float`).
    scale: f32,
    fonts: Option<Arc<Vec<Font>>>,
    glyphs: Vec<HashMap<char, TexturedGlyph>>,
}

/// A reusable catalogue that stays alive while a screen owns a store. Glyph caches belong to the individual stores.
pub struct WeakFontStore {
    scale: f32,
    fonts: Weak<Vec<Font>>,
}

impl WeakFontStore {
    pub fn upgrade(&self) -> Option<FontStore> {
        let fonts = self.fonts.upgrade()?;
        let glyphs = vec![HashMap::new(); fonts.len()];
        Some(FontStore { scale: self.scale, fonts: Some(fonts), glyphs })
    }
}

impl FontStore {
    /// `scale_adjust` is the store's `ScaleAdjust`: the raw pixel height of the fonts, 100 for the framework's default
    /// and for lazer's.
    pub fn new(scale_adjust: f32) -> Self {
        FontStore { scale: 1.0 / scale_adjust, fonts: None, glyphs: Vec::new() }
    }

    pub fn downgrade(&self) -> WeakFontStore {
        WeakFontStore { scale: self.scale, fonts: self.fonts.as_ref().map_or_else(Weak::new, Arc::downgrade) }
    }

    fn fonts(&self) -> &[Font] {
        self.fonts.as_deref().map_or(&[], Vec::as_slice)
    }

    fn push_font(&mut self, font: Font) {
        Arc::make_mut(self.fonts.get_or_insert_with(Arc::default)).push(font);
        self.glyphs.push(HashMap::new());
    }

    /// Adds a font: the `.bin` bytes and the PNG bytes of its pages in page order. `asset_name` is the asset path the
    /// framework would be given (`Fonts/Torus/Torus-Regular`); the font's name is its last segment.
    pub fn add_font(&mut self, asset_name: &str, bin: &[u8], page_pngs: &[&[u8]]) -> Result<(), FontError> {
        self.add_font_with_scales(asset_name, bin, page_pngs, &[])
    }

    /// As `add_font`, with per-character scale adjustments for mixed-resolution texture fonts.
    pub fn add_font_with_scales(&mut self, asset_name: &str, bin: &[u8], page_pngs: &[&[u8]], scales: &[(char, f32)]) -> Result<(), FontError> {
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
        let loaded = OnceLock::new();
        let _ = loaded.set(Loaded { line_height: parsed.line_height, base: parsed.base, chars: parsed.chars, kerning: parsed.kerning, bitmaps: GlyphBitmaps::Pages(pages) });
        let font = Font {
            name: asset_name.rsplit('/').next().unwrap_or(asset_name).to_string(),
            scales: scales.into(),
            source: Arc::new(FontSource { files: None, loaded, glyph_images: Arc::default(), leased: Default::default(), leases: Default::default(), warming: Default::default() }),
            texture_name: None,
        };
        font.warm_async();
        self.push_font(font);
        Ok(())
    }

    /// Adds a skin's number pictures without encoding a font page and cutting the pictures back out on the play thread.
    /// Each glyph's texture is leased to the font on first lookup, preserving atlas placement and mipmap alignment.
    // lazer: LegacySpriteText.cs LegacyGlyphStore.Get
    pub fn add_texture_font(&mut self, name: &str, glyphs: Vec<TextureGlyph>) -> Result<(), FontError> {
        let mut chars = Vec::with_capacity(glyphs.len());
        let mut scales = Vec::new();
        let mut line_height = 1;
        let mut pictures = HashMap::with_capacity(glyphs.len());
        for glyph in glyphs {
            let c = glyph.character;
            if glyph.width == 0 || glyph.width > i16::MAX as u32 || glyph.height == 0 || glyph.height > u16::MAX as u32
                || glyph.rgba.len() as u64 != u64::from(glyph.width) * u64::from(glyph.height) * 4
                || !glyph.scale.is_finite() || glyph.scale <= 0.0
            {
                return Err(FontError(format!("{name}: invalid texture glyph {}", glyph.name)));
            }
            let (w, h) = (glyph.width as u16, glyph.height as u16);
            line_height = line_height.max(h);
            chars.push((c, RawGlyph { x: 0, y: 0, w, h, x_offset: 0, y_offset: 0, x_advance: w as i16, page: 0 }));
            if 1.0 / glyph.scale != self.scale {
                scales.push((c, glyph.scale));
            }
            if pictures.insert(c, glyph).is_some() {
                return Err(FontError(format!("{name}: repeated texture glyph {c}")));
            }
        }
        chars.sort_unstable_by_key(|e| e.0);
        let loaded = OnceLock::from(Loaded { line_height, base: 0, chars, kerning: Kerning::default(), bitmaps: GlyphBitmaps::Pictures(Mutex::new(pictures)) });
        self.push_font(Font {
            name: name.to_string(),
            scales: scales.into(),
            source: Arc::new(FontSource { files: None, loaded, glyph_images: Arc::default(), leased: true.into(), leases: Default::default(), warming: true.into() /* no pages to decode */ }),
            texture_name: None,
        });
        Ok(())
    }

    /// For the font added last: its glyph bitmaps are pictures of `store` called `namer(character)` instead of `{font}/{character}` in the
    /// font atlas. For stores that build a font out of whole textures (lazer's `argon-counter`: `Gameplay/Fonts/argon-counter-<name>` of the
    /// texture store), so a recorded atlas script finds them under the names lazer used.
    pub fn name_last_font_textures(&mut self, store: UiStore, namer: fn(char) -> String) {
        if let Some(fonts) = &mut self.fonts
            && let Some(f) = Arc::make_mut(fonts).last_mut()
        {
            f.texture_name = Some((store, namer));
        }
    }

    /// For the font added last (see `name_last_font_textures`): its glyph pictures are freed when the font goes, not kept for the
    /// session. For a skin's number glyphs (lazer disposes a skin's texture store with the skin).
    pub fn lease_last_font_textures(&mut self) {
        if let Some(f) = self.fonts.as_deref().and_then(|f| f.last()) {
            f.source.leased.store(true, std::sync::atomic::Ordering::Relaxed);
        }
    }

    /// Adds a font from files named `{prefix}.bin` and `{prefix}_{page}.png` in `dir` (the layout of lazer's resources
    /// extracted into one folder, with `Fonts.Torus.Torus-Regular` as the prefix); the font's name is the part of
    /// `prefix` after the last `.` or `/`.
    pub fn add_font_files(&mut self, dir: &std::path::Path, prefix: &str) -> Result<(), FontError> {
        // The `.bin` is read in full when a character is first asked (or by the warm thread below), and the stores of
        // every screen share one reading of it; the warm decodes only the likely pages, so a font nobody asks (Noto's
        // CJK pages, in a game with Latin titles) still costs nothing beyond them
        let bin = dir.join(format!("{prefix}.bin"));
        // a missing or empty `.bin`, or no first page beside it, is an error here, as it was when fonts were read at once
        let meta = std::fs::metadata(&bin).map_err(|e| FontError(format!("{prefix}.bin: {e}")))?;
        if meta.len() == 0 {
            return Err(FontError(format!("{prefix}.bin is empty")));
        }
        if ![1u16, 11, 101].iter().any(|&n| dir.join(page_file_name(prefix, 0, n)).exists()) {
            return Err(FontError(format!("{prefix}: no page 0 beside the .bin")));
        }
        let font = Font {
            name: prefix.replace('.', "/").rsplit('/').next().unwrap_or(prefix).to_string(),
            scales: Box::default(),
            source: FontSource::of_files(dir, prefix),
            texture_name: None,
        };
        // Warm the likely pages on a helper thread: a first text in a later frame then cuts its glyphs from pages
        // already decoded, instead of paying a PNG decode mid-frame. A font nobody asks for still costs only its
        // page 0 (and any sub-U+3000 pages) of memory, kept while a store of this font lives.
        font.warm_async();
        self.push_font(font);
        Ok(())
    }

    /// Names of the fonts, in order.
    pub fn font_names(&self) -> impl Iterator<Item = &str> {
        self.fonts().iter().map(|f| f.name.as_str())
    }

    /// `GlyphStore.HasGlyph` of the font called exactly `name`.
    pub fn has_glyph(&self, name: &str, character: char) -> bool {
        self.fonts().iter().any(|f| f.name == name && f.source.get().glyph(character).is_some())
    }

    /// The font's `Common.Base` (the baseline) and `LineHeight`, in font pixels (unscaled).
    pub fn common(&self, name: &str) -> Option<(u16, u16)> {
        self.fonts().iter().find(|f| f.name == name).map(|f| {
            let l = f.source.get();
            (l.base, l.line_height)
        })
    }

    /// framework: FontStore.Get(fontName, character). The first font whose name ends with `font_name` and has the
    /// character gives it; `None` when no font does. The glyph's bitmap is registered as a UI picture the first time.
    pub fn get(&mut self, font_name: &str, character: char) -> Option<TexturedGlyph> {
        let fonts = self.fonts.as_deref()?;
        for (index, (font, glyphs)) in fonts.iter().zip(&mut self.glyphs).enumerate() {
            if !font.name.ends_with(font_name) {
                continue;
            }
            // `glyphs` holds only characters this font has, so a hit needs no lookup in the font's tables
            if let Some(g) = glyphs.get(&character) {
                return Some(*g);
            }
            let loaded = font.source.get();
            let Some(&raw) = loaded.glyph(character) else { continue };
            let scale = font.glyph_scale(character, self.scale);
            let glyph = TexturedGlyph {
                character,
                font: index as u16,
                x_offset: raw.x_offset as f32 * scale,
                y_offset: raw.y_offset as f32 * scale,
                x_advance: raw.x_advance as f32 * scale,
                baseline: loaded.base as f32 * scale,
                width: raw.w as f32 * scale,
                height: raw.h as f32 * scale,
                texture: {
                    let mut cache = font.source.glyph_images.lock().unwrap_or_else(|e| e.into_inner());
                    *cache.entry(character).or_insert_with(|| {
                        let leased = font.source.leased.load(std::sync::atomic::Ordering::Relaxed);
                        let (image, lease) = load_character(font.texture_name, loaded, &font.name, character, &raw, leased);
                        if let Some(lease) = lease {
                            font.source.leases.lock().unwrap_or_else(|e| e.into_inner()).push(lease);
                        }
                        image
                    })
                },
            };
            glyphs.insert(character, glyph);
            return Some(glyph);
        }
        None
    }

    /// Decodes the pages a first text is likely to cut glyphs from, for every font of the store, on this thread
    /// (see `FontSource::warm_pages`). Pages already decoded cost a lookup, so calling this before a screen's
    /// first frame after its texts are built moves the decodes off that frame.
    pub fn warm(&self) {
        for font in self.fonts() {
            font.warm();
        }
    }

    /// `warm` on a helper thread per font source, at most once per source.
    pub fn warm_async(&self) {
        for font in self.fonts() {
            font.warm_async();
        }
    }

    /// Decodes the page `get(font_name, character)` would cut this character from (the first font whose name ends
    /// with `font_name` and has the character), without registering the glyph. No page is decoded for a character
    /// no matching font has.
    pub fn warm_glyph_page(&self, font_name: &str, character: char) {
        for font in self.fonts() {
            if !font.name.ends_with(font_name) {
                continue;
            }
            let loaded = font.source.get();
            if let Some(raw) = loaded.glyph(character) {
                if let GlyphBitmaps::Pages(pages) = &loaded.bitmaps && let Some(page) = pages.get(raw.page as usize) {
                    page.image();
                }
                return;
            }
        }
    }

    /// `warm_glyph_page` for every character of `chars`.
    pub fn warm_glyph_pages(&self, font_name: &str, chars: &str) {
        for character in chars.chars() {
            self.warm_glyph_page(font_name, character);
        }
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
        let Some(font) = self.fonts().get(glyph.font as usize) else { return 0.0 };
        let Some(amount) = font.source.get().kerning.get(last, glyph.character) else { return 0.0 };
        amount as f32 * font.glyph_scale(glyph.character, self.scale)
    }
}

/// A glyph's rectangle of its decoded page, for the registry to cut when a renderer uploads it. Most glyphs a game registers are
/// never drawn (every icon a screen may show). It holds the page, not its pixels, so the page can rest ([`rest_font_pages`]).
pub(crate) struct GlyphCut {
    page: Arc<SharedPage>,
    x: u16,
    y: u16,
    /// Only the page's alpha counts.
    white: bool,
}

impl GlyphCut {
    /// framework: GlyphStore.LoadCharacter: the character's rectangle of its page; pixels past the page's edge are transparent white.
    pub(crate) fn pixels(&self, w: u32, h: u32) -> Arc<[u8]> {
        let (page, x0, y0) = (self.page.image(), self.x as usize, self.y as usize);
        let (w, h) = (w as usize, h as usize);
        let readable_h = (h as i64).min(page.h as i64 - y0 as i64);
        let readable_w = (w as i64).min(page.w as i64 - x0 as i64);
        // outside the page: white, fully transparent
        let mut rgba = [255, 255, 255, 0].repeat(w * h);
        let (readable_w, readable_h) = (readable_w.max(0) as usize, readable_h.max(0) as usize);
        let mut scratch = Vec::new();
        if readable_w > 0 {
            for (y, line) in rgba.chunks_exact_mut(w * 4).take(readable_h).enumerate() {
                let line = &mut line[..readable_w * 4];
                page.px.row(page.w as usize, y0 + y, x0, line, &mut scratch);
                // lazer: framework RawCachingGlyphStore.createCachedPageInfo / createTextureUpload (the glyph store `Game.AddFont` makes for every
                // font of the game's `FontStore`): a page is cached as its alpha bytes alone and each glyph pixel is rebuilt as
                // `Rgba32(255, 255, 255, alpha)`, whatever colours the PNG holds. Venera's and Noto's pages hold black under their transparent
                // pixels, which the atlas' mip chain would otherwise average into the glyph edges (PROVEN: with this the rank and badge letters of
                // the results screen match the oracle to 1/255, without it they differ by up to 21/255). A font with its own texture naming
                // (the counter fonts of the Argon HUD, `GlyphStore` subclasses reading a texture store) keeps the page's colours.
                if self.white {
                    for px in line.as_chunks_mut::<4>().0 {
                        px[..3].copy_from_slice(&[255, 255, 255]);
                    }
                }
            }
        }
        rgba.into()
    }
}

/// framework: GlyphStore.LoadCharacter: registers the character's picture.
fn load_character(texture_name: Option<TextureNaming>, font: &Loaded, font_name: &str, character: char, c: &RawGlyph, leased: bool) -> (Option<UiImage>, Option<crate::UiImageLease>) {
    if c.w == 0 || c.h == 0 {
        return (None, None);
    }
    let pages = match &font.bitmaps {
        GlyphBitmaps::Pages(pages) => pages,
        GlyphBitmaps::Pictures(pictures) => {
            let glyph = pictures.lock().unwrap_or_else(|e| e.into_inner()).remove(&character).expect("uncached skin glyph");
            let lease = crate::registry::register_ui_image_leased_shared(
                UiStore::Textures, Some(&glyph.name), glyph.rgba, glyph.width, glyph.height, Wrap::None, Wrap::None,
            );
            return (lease.as_ref().map(crate::UiImageLease::image), lease);
        }
    };
    let Some(page) = pages.get(c.page as usize) else { return (None, None) };
    // Decoded here, not by the upload (unless the page rested in between).
    page.image();
    let glyph = GlyphCut { page: Arc::clone(page), x: c.x, y: c.y, white: texture_name.is_none() };
    // framework: FontStore.Get(fontName, character): the texture is `Get("{store.FontName}/{character}")`, in the font store's atlas
    let (store, name) = match texture_name {
        Some((store, namer)) => (store, namer(character)),
        None => (UiStore::Fonts, format!("{font_name}/{character}")),
    };
    let image = crate::registry::register_ui_glyph(store, &name, glyph, c.w.into(), c.h.into(), font.big());
    (image, image.filter(|_| leased).map(crate::UiImageLease))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn texture_glyphs_keep_their_pixels_and_register_in_first_use_order() {
        use crate::registry::{capture_ui_registrations, ui_image_data};

        let pixels: Arc<[u8]> = Arc::from([17, 31, 48, 0, 201, 4, 253, 177]);
        let picture = |character, scale| TextureGlyph {
            character, name: format!("digits-{character}"), width: 2, height: 1, scale, rgba: pixels.clone(),
        };
        let mut store = FontStore::new(1.0);
        let (_, made) = capture_ui_registrations(|| {
            store.add_texture_font("digits", vec![picture('1', 1.0), picture('7', 2.0)]).unwrap();
            assert!(store.get("digits", '8').is_none());
        });
        assert!(made.is_empty());
        let mut second = store.downgrade().upgrade().unwrap();
        let ((a, b), made) = capture_ui_registrations(|| {
            let a = store.get("digits", '7').unwrap();
            let b = second.get("digits", '1').unwrap();
            assert_eq!(Some(a), second.get("digits", '7'));
            assert_eq!(Some(b), store.get("digits", '1'));
            (a, b)
        });
        assert_eq!(made, [a.texture.unwrap(), b.texture.unwrap()]);
        assert_eq!((a.width, a.height, a.x_advance, a.baseline), (1.0, 0.5, 1.0, 0.0));
        assert_eq!((b.width, b.height, b.x_advance), (2.0, 1.0, 2.0));
        for img in made {
            assert!(Arc::ptr_eq(&ui_image_data(img.0).unwrap().rgba, &pixels));
        }
    }

    #[test]
    fn invalid_texture_glyphs_leave_the_catalogue_unchanged() {
        let picture = |width| TextureGlyph {
            character: '2', name: "score-2".into(), width, height: 1, scale: 1.0, rgba: Arc::from([255u8; 4]),
        };
        let mut store = FontStore::new(1.0);
        assert!(store.add_texture_font("score", vec![picture(2)]).is_err());
        assert!(store.add_texture_font("score", vec![picture(1), picture(1)]).is_err());
        assert_eq!(store.font_names().count(), 0);
        store.add_texture_font("score", vec![]).unwrap();
        assert!(store.get("score", '2').is_none());
    }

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

    fn pixels(img: UiImage) -> Vec<u8> {
        crate::registry::ui_image_data(img.0).unwrap().rgba.to_vec()
    }

    /// White under the page's alpha, transparent white past its edge, the page's own colours for a font with its own texture names; an
    /// upload leaves no copy, and the pixels outlive the font.
    #[test]
    fn a_glyph_is_cut_at_its_upload_with_the_pixels_of_its_page() {
        let bin = [&b"BMF\x03\x02\x0f\0\0\0\x10\0\x0c\0\x03\0\x02\0\x01\0\0\0\0\0\0\x04\x14\0\0\0a\0\0\0"[..], &[1, 0, 1, 0, 3, 0, 2, 0, 0, 0, 0, 0, 3, 0, 0, 15]].concat();
        let mut png = std::io::Cursor::new(Vec::new());
        image::RgbaImage::from_fn(3, 2, |x, y| image::Rgba([x as u8, y as u8, 9, (10 * y + x) as u8])).write_to(&mut png, image::ImageFormat::Png).unwrap();
        let mut store = FontStore::new(100.0);
        store.add_font("Fonts/Cut-White", &bin, &[png.get_ref()]).unwrap();
        store.add_font("Fonts/Cut-Coloured", &bin, &[png.get_ref()]).unwrap();
        store.name_last_font_textures(UiStore::Textures, |c| format!("cut-{c}"));
        let made = ["Cut-White", "Cut-Coloured"].map(|f| store.get(f, 'a').unwrap().texture.unwrap());
        drop(store);
        pollster::block_on(crate::Renderer::new_offscreen(8, 8, crate::RenderConfig::default())).expect("offscreen renderer").prewarm_ui_images(&made);
        for (img, ink) in made.into_iter().zip([[[255, 255, 255, 11], [255, 255, 255, 12]], [[1, 1, 9, 11], [2, 1, 9, 12]]]) {
            assert!(crate::registry::ui_image_entry(img.0).unwrap().rgba.is_empty());
            assert_eq!(pixels(img), [ink.as_flattened(), &[255, 255, 255, 0].repeat(4)].concat());
        }
    }

    /// During a play the pages of the fonts that rest are gone and stay gone, whatever glyphs were cut from them; the others keep theirs. A
    /// glyph not uploaded yet draws the same as before, and a new one still draws; afterwards the pages come back.
    #[test]
    fn a_play_rests_the_chosen_fonts_pages_and_they_come_back() {
        let dir = std::env::temp_dir().join(format!("osu-render-rest-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let write = |prefix: &str, chars: &[char]| {
            let mut bin = b"BMF\x03\x02".to_vec();
            bin.extend(15u32.to_le_bytes());
            bin.extend([16, 0, 12, 0, 4, 0, 4, 0, chars.len() as u8, 0, 0, 0, 0, 0, 0]);
            bin.push(4);
            bin.extend((20 * chars.len() as u32).to_le_bytes());
            for (page, c) in chars.iter().enumerate() {
                bin.extend((*c as u32).to_le_bytes());
                bin.extend([0, 0, 0, 0, 4, 0, 4, 0, 0, 0, 0, 0, 4, 0, page as u8, 15]);
                let name = page_file_name(prefix, page as u32, chars.len() as u16);
                image::RgbaImage::from_pixel(4, 4, image::Rgba([255, 255, 255, 10 + page as u8])).save(dir.join(name)).unwrap();
            }
            std::fs::write(dir.join(format!("{prefix}.bin")), &bin).unwrap();
            bin
        };
        // page 1 has a single jamo and page 2 a symbol; the rest are ideographs
        let big: Vec<char> = "\u{4e00}\u{1100}\u{2605}\u{4e03}\u{4e04}\u{4e05}\u{4e06}\u{4e07}\u{4e08}".chars().collect();
        let bin = write("Fonts.Test.Rest-Big", &big);
        let png = std::fs::read(dir.join(page_file_name("Fonts.Test.Rest-Big", 1, 9))).unwrap();
        write("Fonts.Test.Rest-Small", &['a']);
        write("Fonts.Test.Kept-Small", &['a']);
        let mut store = FontStore::new(100.0);
        store.add_font_files(&dir, "Fonts.Test.Rest-Big").unwrap();
        store.add_font_files(&dir, "Fonts.Test.Rest-Small").unwrap();
        store.add_font_files(&dir, "Fonts.Test.Kept-Small").unwrap();
        let decoded = |store: &FontStore| -> Vec<Vec<bool>> {
            store.fonts().iter().map(|f| f.source.get().pages().iter().map(|p| p.image.lock().unwrap().is_some()).collect()).collect()
        };
        store.warm();
        let warmed = vec![vec![true, false, true, false, false, false, false, false, false], vec![true], vec![true]];
        assert_eq!(decoded(&store), warmed, "page 0 and the symbols; jamo and ideographs wait for a glyph");
        let cut = store.get("Rest-Big", big[0]).unwrap().texture.unwrap();
        let entry = |img: UiImage| crate::registry::ui_image_entry(img.0).unwrap();
        assert!(entry(cut).glyph.is_none() && entry(cut).rgba.len() == 64, "a big font's glyph is cut at once");
        let waiting = store.get("Rest-Small", 'a').unwrap().texture.unwrap();
        let before = pixels(waiting);
        let memory = Arc::downgrade(&store.fonts()[1].source.get().pages()[0].image());
        rest_font_pages(|font| font.starts_with("Fonts.Test.Rest"));
        assert!(memory.upgrade().is_none(), "a waiting glyph does not hold its decoded page");
        store.add_font("Fonts/Rest-Icons", &bin, &[&png[..]; 9]).unwrap();
        store.warm();
        let resting = [vec![false; 9], vec![false], vec![true], vec![true; 9]];
        assert_eq!(decoded(&store), resting, "the chosen fonts rest, an icon font never");
        assert_eq!(pixels(waiting), before, "it is cut from the page read again");
        rest_font_pages(|font| font.starts_with("Fonts.Test.Rest"));
        let mut other = store.downgrade().upgrade().unwrap();
        assert_eq!(other.get("Rest-Big", big[0]).unwrap().texture, Some(cut));
        let small = other.get("Kept-Small", 'a').unwrap().texture.unwrap();
        for _ in 0..2 {
            assert!(entry(small).glyph.is_some() && entry(small).rgba.is_empty(), "a small font's glyph keeps no pixels, before and after a use");
            assert_eq!(pixels(small), [255, 255, 255, 10].repeat(16));
        }
        assert_eq!(pixels(cut), [255, 255, 255, 10].repeat(16));
        assert_eq!(decoded(&store), resting, "a glyph registered before needs no page");
        assert!(store.get("Rest-Big", big[3]).is_some_and(|g| g.texture.is_some()), "a new glyph decodes its page");
        restore_font_pages();
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
        while !(decoded(&store)[0][0] && decoded(&store)[0][2] && decoded(&store)[1][0]) {
            assert!(std::time::Instant::now() < deadline, "the pages never came back");
            std::thread::yield_now();
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    fn reconstructed(px: &Pixels, w: usize, h: usize) -> Vec<u8> {
        let mut out = vec![7; w * h * 4];
        let mut scratch = Vec::new();
        for (y, line) in out.chunks_exact_mut(w * 4).enumerate() {
            // two calls a row, so a start past column 0 is covered too
            let (left, right) = line.split_at_mut(w / 2 * 4);
            px.row(w, y, 0, left, &mut scratch);
            px.row(w, y, w / 2, right, &mut scratch);
        }
        out
    }

    /// A shortened form is chosen only when every pixel proves it, and reconstructs the page exactly; anything else keeps its colours.
    #[test]
    fn gray_alpha_pages_keep_the_same_ink_and_transparent_pixels_as_rgba() {
        for (kind, row) in [
            ("white", [255, 0, 255, 17, 255, 255]),
            ("black", [0, 0, 255, 128, 255, 255]),
            ("mixed", [0, 0, 255, 0, 255, 255]),
            ("ink", [31, 0, 102, 200, 255, 255]),
        ] {
            let img = image::DynamicImage::ImageLumaA8(image::GrayAlphaImage::from_raw(3, 2, row.repeat(2)).unwrap());
            let expected = img.to_rgba8().into_raw();
            let px = compress_page(img);
            assert_eq!(reconstructed(&px, 3, 2), expected, "{kind}");
            assert_eq!(matches!(px, Pixels::WhiteAlpha(_)), kind == "white");
            assert_eq!(matches!(px, Pixels::AlphaTransparentBlack(_)), kind == "black");
        }
    }

    #[test]
    fn alpha_only_storage_reconstructs_every_pixel_it_is_chosen_for() {
        let white = vec![255, 255, 255, 0, 255, 255, 255, 128, 255, 255, 255, 255];
        let px = compress(white.clone(), 3);
        assert!(matches!(px, Pixels::WhiteAlpha(_)), "all-white page keeps the white form");
        assert_eq!(reconstructed(&px, 3, 1), white);
        let noto = vec![0, 0, 0, 0, 255, 255, 255, 17, 0, 0, 0, 0, 255, 255, 255, 255];
        let px = compress(noto.clone(), 4);
        assert!(matches!(px, Pixels::AlphaTransparentBlack(_)), "transparent-black page takes the alpha form");
        assert_eq!(reconstructed(&px, 4, 1), noto);
        let coloured = vec![0, 0, 0, 0, 200, 100, 50, 255];
        let px = compress(coloured.clone(), 2);
        assert!(matches!(px, Pixels::Rgba(_)), "coloured ink keeps RGBA");
        assert_eq!(reconstructed(&px, 2, 1), coloured);
        let mixed = vec![255, 255, 255, 0, 0, 0, 0, 0];
        let px = compress(mixed.clone(), 2);
        assert!(matches!(px, Pixels::Rgba(_)), "mixed transparent colours keep RGBA");
        assert_eq!(reconstructed(&px, 2, 1), mixed);
        assert!(matches!(compress(Vec::new(), 1), Pixels::WhiteAlpha(_)));
    }

    /// Every installed Noto page reconstructs byte-for-byte from its alpha bytes; prints the saving vs the old RGBA storage.
    #[test]
    fn every_installed_noto_page_reconstructs_from_its_alpha_bytes() {
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../.assets/lazer");
        if !dir.exists() {
            eprintln!("skipped: no lazer assets at {}", dir.display());
            return;
        }
        let mut names: Vec<_> = std::fs::read_dir(&dir).expect("assets readable").filter_map(|e| e.ok().map(|e| e.file_name().to_string_lossy().into_owned())).filter(|n| n.starts_with("Fonts.Noto.") && n.ends_with(".png")).collect();
        names.sort();
        assert!(!names.is_empty(), "installed Noto pages missing from {}", dir.display());
        let (mut white, mut alpha_black, mut rgba_pages) = (0usize, 0usize, 0usize);
        let (mut pixels, mut stored, mut before) = (0usize, 0usize, 0usize);
        for name in &names {
            let img = image::open(dir.join(name)).unwrap_or_else(|e| panic!("{name}: {e}")).into_rgba8();
            let (w, h) = img.dimensions();
            let decoded = img.into_raw();
            let px = compress(decoded.clone(), w as usize);
            let n = (w * h) as usize;
            match &px {
                Pixels::WhiteAlpha(_) => { white += 1; before += n; }
                Pixels::AlphaTransparentBlack(_) => { alpha_black += 1; before += n * 4; }
                Pixels::Rgba(_) => { rgba_pages += 1; before += n * 4; }
            }
            assert_eq!(reconstructed(&px, w as usize, h as usize), decoded, "{name}: reconstruction differs from the decoded RGBA");
            pixels += n;
            stored += px.stored_bytes();
        }
        eprintln!(
            "noto pages: {} (white {white}, alpha+transparent-black {alpha_black}, rgba {rgba_pages}); pixels {pixels}; stored {stored} bytes, before {before} bytes ({} MiB saved if every page is decoded)",
            names.len(),
            (before - stored) as f64 / 1048576.0
        );
        assert!(stored * 3 < pixels, "packed pages take under a third of their alpha bytes");
        assert_eq!(rgba_pages, 0, "every installed Noto page was expected to take an alpha-only form");
    }
}
