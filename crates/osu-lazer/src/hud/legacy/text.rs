//! `LegacySpriteText`: text drawn with the number pictures of a legacy skin (`score-0`, `score-comma`, ...).
//!
//! lazer: osu.Game/Skinning/LegacySpriteText.cs LegacySpriteText + LegacyGlyphStore, osu.Game/Skinning/LegacySkinExtensions.cs
//! GetFontPrefix / GetFontOverlap
//!
//! The glyphs are textures of the skin, not a BMFont. `osu-render`'s `FontStore` reads BMFont binaries, so the pictures are packed into a
//! strip and described by a made-up `.bin` (one glyph each: no offsets, an advance of the texture's width, a baseline of 0), as
//! `hud::fonts` does for the Argon counters. Each picture keeps its own `ScaleAdjust`.

use super::skin::{LegacySkinSource, SkinImage};
use osu_render::{FontError, FontStore, UiStore};
use osu_ui::*;
use std::collections::HashMap;
use std::sync::Mutex;

/// `LegacySpriteText.PP_SUFFIX_CHAR`
pub const PP_SUFFIX_CHAR: char = '\u{ebd9}';

/// The characters a legacy font may be asked for (`LegacySpriteText` caches `FixedWidthExcludeCharacters` and the digits).
const GLYPHS: &str = "0123456789,.%x\u{ebd9}";

/// `LegacyGlyphStore.getLookupName`
// lazer: osu.Game/Skinning/LegacySpriteText.cs LegacyGlyphStore.getLookupName
pub fn lookup_name(c: char) -> String {
    match c {
        ',' => "comma".to_string(),
        '.' => "dot".to_string(),
        '%' => "percent".to_string(),
        PP_SUFFIX_CHAR => "pp".to_string(),
        c => c.to_string(),
    }
}

/// A glyph store added to a `Tree`, with the font's name and `Spacing = -GetFontOverlap(font)`.
#[derive(Clone, Debug)]
pub struct LegacyFontStore {
    pub store: u8,
    /// `GetFontPrefix(font)`: the family of the `FontUsage` and the font's name in the store.
    pub family: String,
    pub overlap: f32,
}

/// Where a skin's glyph stores go: a tree, or a list for [`adopt_font_stores`] (a skin read on a thread, away from its tree), which gives
/// each store its slot as its number.
pub trait FontSlots {
    fn put(&mut self, slot: u32, store: FontStore) -> u8;
}

impl FontSlots for Tree {
    fn put(&mut self, slot: u32, store: FontStore) -> u8 {
        self.set_font_store_slot(slot, store)
    }
}

impl FontSlots for Vec<(u32, FontStore)> {
    fn put(&mut self, slot: u32, store: FontStore) -> u8 {
        self.push((slot, store));
        slot as u8
    }
}

/// Moves a list of glyph stores into `tree` and gives `fonts` (every font read with the list) their numbers there.
pub(crate) fn adopt_font_stores<'a>(tree: &mut Tree, stores: Vec<(u32, FontStore)>, fonts: impl IntoIterator<Item = &'a mut LegacyFontStore>) {
    let ids: Vec<(u8, u8)> = stores.into_iter().map(|(slot, store)| (slot as u8, tree.set_font_store_slot(slot, store))).collect();
    for f in fonts {
        f.store = ids.iter().find(|(slot, _)| *slot == f.store).expect("a store of the list").1;
    }
}

/// The names the glyphs of each of the four fonts of a skin have in lazer's texture store (`score-0@2x`), by character: the namer of
/// `FontStore::name_last_font_textures` is a plain `fn`, so it reads them from here.
static NAMES: Mutex<[Option<HashMap<char, String>>; 4]> = Mutex::new([None, None, None, None]);

fn glyph_texture_name<const SLOT: usize>(c: char) -> String {
    NAMES.lock().ok().and_then(|g| g[SLOT].as_ref().and_then(|m| m.get(&c).cloned())).unwrap_or_else(|| format!("legacy-font-{SLOT}-{}", lookup_name(c)))
}

impl LegacyFontStore {
    /// `LegacyGlyphStore` of `prefix` over the skin chain. `slot` (0 score, 1 combo, 2 score entry, 3 hit circle number) keeps the atlas names of the fonts apart.
    pub fn build(tree: &mut impl FontSlots, src: &dyn LegacySkinSource, prefix: &str, overlap: f32, slot: usize) -> Result<LegacyFontStore, FontError> {
        let mut found: Vec<(char, SkinImage)> = Vec::new();
        for c in GLYPHS.chars() {
            // `skin.GetTexture($"{fontName}-{lookup}")`
            if let Some(img) = src.texture(&format!("{prefix}-{}", lookup_name(c))) {
                found.push((c, img));
            }
        }
        // lazer: LegacySpriteText.cs LegacyGlyphStore.Get uses each texture's own scale, including fallback glyphs.
        let scale = found.first().map(|(_, i)| i.scale).unwrap_or(1.0);
        let scales: Vec<_> = found.iter().filter(|(_, img)| img.scale != scale).map(|(c, img)| (*c, img.scale)).collect();
        let height = found.iter().map(|(_, i)| i.height).max().unwrap_or(1).max(1);
        let width: u32 = found.iter().map(|(_, i)| i.width).sum::<u32>().max(1);
        let mut page = image::RgbaImage::new(width, height);
        let mut chars = Vec::new();
        let mut names = HashMap::new();
        let mut x = 0u32;
        for (c, img) in &found {
            for py in 0..img.height {
                for px in 0..img.width {
                    let i = ((py * img.width + px) * 4) as usize;
                    page.put_pixel(x + px, py, image::Rgba([img.rgba[i], img.rgba[i + 1], img.rgba[i + 2], img.rgba[i + 3]]));
                }
            }
            chars.extend_from_slice(&(*c as u32).to_le_bytes());
            for v in [x as u16, 0, img.width as u16, img.height as u16] {
                chars.extend_from_slice(&v.to_le_bytes());
            }
            // `new CharacterGlyph(character, 0, 0, texture.Width, 0, null)`: xoffset, yoffset, xadvance
            for v in [0i16, 0, img.width as i16] {
                chars.extend_from_slice(&v.to_le_bytes());
            }
            chars.push(0);
            chars.push(15);
            names.insert(*c, img.name.clone());
            x += img.width;
        }
        if found.is_empty() {
            // a store without glyphs: one empty glyph, so the font parses and every character is missing
            chars.extend_from_slice(&0xfffeu32.to_le_bytes());
            for v in [0u16, 0, 0, 0] {
                chars.extend_from_slice(&v.to_le_bytes());
            }
            for v in [0i16, 0, 0] {
                chars.extend_from_slice(&v.to_le_bytes());
            }
            chars.push(0);
            chars.push(15);
        }
        let mut common = Vec::new();
        // lineHeight, base (the glyphs' `Baseline` is 0), scaleW, scaleH, pages, bitField, 4 channels
        for v in [height as u16, 0u16, width as u16, height as u16, 1u16] {
            common.extend_from_slice(&v.to_le_bytes());
        }
        common.extend_from_slice(&[0, 0, 0, 0, 0]);
        let mut bin = b"BMF\x03".to_vec();
        bin.push(2);
        bin.extend_from_slice(&(common.len() as u32).to_le_bytes());
        bin.extend_from_slice(&common);
        bin.push(4);
        bin.extend_from_slice(&(chars.len() as u32).to_le_bytes());
        bin.extend_from_slice(&chars);
        let mut png = std::io::Cursor::new(Vec::new());
        page.write_to(&mut png, image::ImageFormat::Png).map_err(|e| FontError(e.to_string()))?;
        let mut store = FontStore::new(scale);
        store.add_font_with_scales(&format!("Fonts/{prefix}"), &bin, &[png.get_ref()], &scales)?;
        if let Ok(mut g) = NAMES.lock() {
            g[slot] = Some(names);
        }
        let namer: fn(char) -> String = match slot {
            0 => glyph_texture_name::<0>,
            1 => glyph_texture_name::<1>,
            3 => glyph_texture_name::<3>,
            _ => glyph_texture_name::<2>,
        };
        store.name_last_font_textures(UiStore::Textures, namer);
        // the skin's number glyphs go with the skin (`Skin.Dispose`); the next load of a skin takes this slot's place in the tree
        store.lease_last_font_textures();
        Ok(LegacyFontStore { store: tree.put(slot as u32, store), family: prefix.to_string(), overlap })
    }
}

/// `new LegacySpriteText(font) { FixedWidth = fixed_width }` in `parent`: no shadow, no full glyph height, the glyphs' own spacing less
/// the skin's overlap.
// lazer: osu.Game/Skinning/LegacySpriteText.cs LegacySpriteText (the constructor and `load`)
pub fn legacy_sprite_text(tree: &mut Tree, parent: NodeId, font: &LegacyFontStore, fixed_width: bool) -> NodeId {
    let t = tree.add(parent, Kind::Text);
    crate::text::init_osu_sprite_text(tree, t);
    tree.set_type_name(t, "LegacySpriteText");
    tree.set_shadow(t, false);
    tree.set_use_full_glyph_height(t, false);
    let fallback = tree.node(t).text.as_deref().map(|s| s.fallback_character).unwrap_or('?');
    // FixedWidthReferenceCharacter => '5'; FixedWidthExcludeCharacters => { ',', '.', '%', 'x', PP_SUFFIX_CHAR }
    tree.set_text_characters(t, Some(vec![',', '.', '%', 'x', PP_SUFFIX_CHAR]), fallback, '5');
    tree.set_font(t, FontUsage::new(Some(font.family.as_str()), 1.0, None, false, fixed_width));
    tree.set_spacing(t, v2(-font.overlap, 0.0));
    tree.set_text_store(t, font.store);
    t
}
