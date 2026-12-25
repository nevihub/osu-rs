//! `LegacySpriteText`: text drawn with the number pictures of a legacy skin (`score-0`, `score-comma`, ...).
//!
//! lazer: osu.Game/Skinning/LegacySpriteText.cs LegacySpriteText + LegacyGlyphStore, osu.Game/Skinning/LegacySkinExtensions.cs
//! GetFontPrefix / GetFontOverlap
//!
//! The skin supplies a separate picture per glyph. Keep each picture's `ScaleAdjust` and make its texture with the store.

use super::skin::LegacySkinSource;
use crate::legacy::skin::with_maximum_size;
use osu_render::{FontError, FontStore, TextureGlyph};
use osu_ui::*;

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

impl LegacyFontStore {
    /// `LegacyGlyphStore` of `prefix` over the skin chain, each glyph cropped to `max_size` (`MaxSizePerGlyph`). Slots 0–3 are score, combo, score entry and hit circle number.
    pub fn build(tree: &mut impl FontSlots, src: &dyn LegacySkinSource, prefix: &str, overlap: f32, slot: usize, max_size: Option<Vec2>) -> Result<LegacyFontStore, FontError> {
        // lazer: LegacySpriteText.cs LegacyGlyphStore.Get uses each picture's own scale, including fallback glyphs.
        let glyphs: Vec<_> = GLYPHS.chars().filter_map(|character| {
            let img = src.texture(&format!("{prefix}-{}", lookup_name(character)))?;
            // lazer: LegacySpriteText.cs LegacyGlyphStore.Get (`texture.WithMaximumSize(maxSize.Value)`)
            let img = match max_size { Some(m) => with_maximum_size(&img, m), None => img };
            Some(TextureGlyph {
                character, name: img.name, width: img.width, height: img.height, scale: img.scale, rgba: img.rgba,
            })
        }).collect();
        let mut store = FontStore::new(glyphs.first().map_or(1.0, |g| g.scale));
        store.add_texture_font(prefix, glyphs)?;
        // All made with the skin, so that the loader uploads them: a digit first drawn in a play cost its frame up to 0.4 ms. Their
        // atlas places then do not depend on which digits the score shows first.
        store.prewarm_chars(prefix, GLYPHS, &mut Vec::new());
        // Skin.Dispose releases the leased glyphs when a new skin replaces this slot.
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
