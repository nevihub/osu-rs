//! The tree's extra glyph stores: texts that lay out with a store of their own (`TextState::store` 1..), split from `tree.rs`.
//!
//! framework: SpriteText.CreateTextBuilder (a subclass passing its own `ITexturedGlyphLookupStore`).

use crate::tree::Tree;
use osu_render::FontStore;

impl Tree {
    /// Adds a glyph store that single texts can lay out with (`set_text_store`); returns its number (1-based, 0 is the game's store).
    /// framework: SpriteText.CreateTextBuilder (a subclass passing its own `ITexturedGlyphLookupStore`).
    pub fn add_font_store(&mut self, fonts: FontStore) -> u8 {
        // Warm the likely pages in the background (see `FontStore::add_font_files`): a text of this store laid out
        // at its first frame then cuts glyphs from pages already decoded.
        fonts.warm_async();
        self.extra_fonts.push(fonts);
        self.extra_fonts.len() as u8
    }

    /// `add_font_store` for a store that a later load replaces: the first call with `slot` adds one, a later call puts `fonts` in the
    /// same place (dropping the store that was there), so a skin read again by the same tree does not add stores. Returns the number.
    pub fn set_font_store_slot(&mut self, slot: u32, fonts: FontStore) -> u8 {
        if let Some(&(_, id)) = self.font_store_slots.iter().find(|(s, _)| *s == slot) {
            fonts.warm_async();
            self.extra_fonts[id as usize - 1] = fonts;
            return id;
        }
        let id = self.add_font_store(fonts);
        self.font_store_slots.push((slot, id));
        id
    }

    /// Empties every store made by `set_font_store_slot` (their glyph pictures go with them); the numbers stay, for the next load.
    pub fn clear_font_store_slots(&mut self) {
        for &(_, id) in &self.font_store_slots {
            self.extra_fonts[id as usize - 1] = FontStore::new(100.0);
        }
    }

    /// The number of glyph stores added (`add_font_store`), not counting the game's.
    pub fn font_store_count(&self) -> usize {
        self.extra_fonts.len()
    }
}
