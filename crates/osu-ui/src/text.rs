//! `SpriteText`'s layout: `FontUsage` (and lazer's `OsuFont` lookup), `TextBuilder` with its multiline and truncating forms, and the
//! per-node text state. The glyph metrics and kerning come from `osu_render::FontStore`, which reads lazer's BMFont files.
//!
//! framework: osu.Framework/Graphics/Sprites/FontUsage.cs, osu.Framework/Text/{TextBuilder, MultilineTextBuilder, TruncatingTextBuilder,
//! TextBuilderGlyph}.cs, osu.Framework/Graphics/Sprites/SpriteText.cs (the properties and `computeCharacters`).
//! lazer: osu.Game/Graphics/OsuFont.cs (`OsuFont.GetFont`, `GetWeightString`).

use crate::colour::Color4;
use crate::math::*;
use osu_render::{FontStore, TexturedGlyph};
use std::borrow::Cow;

/// framework: Graphics/Sprites/FontUsage.cs FontUsage
#[derive(Clone, PartialEq, Debug)]
pub struct FontUsage {
    pub family: Option<String>,
    pub weight: Option<String>,
    pub italics: bool,
    pub size: f32,
    pub fixed_width: bool,
    /// `FontName`: `{Family}`, `{Family}-Italic` or `{Family}-{Weight}Italic`.
    pub font_name: String,
    /// `FontNameNoFamily`: the part of `font_name` after the family.
    pub font_name_no_family: String,
}

impl FontUsage {
    pub const DEFAULT_TEXT_SIZE: f32 = 20.0;

    /// `new FontUsage(family, size, weight, italics, fixedWidth)`.
    pub fn new(family: Option<&str>, size: f32, weight: Option<&str>, italics: bool, fixed_width: bool) -> FontUsage {
        assert!(size >= 0.0, "Must be non-negative.");
        let mut font_name = family.unwrap_or("").to_string();
        let weight_set = weight.is_some_and(|w| !w.is_empty());
        if weight_set || italics {
            font_name.push('-');
        }
        if weight_set {
            font_name.push_str(weight.unwrap_or(""));
        }
        if italics {
            font_name.push_str("Italic");
        }
        let font_name_no_family = match family {
            Some(f) if !f.is_empty() => font_name[f.len()..].to_string(),
            _ => font_name.clone(),
        };
        FontUsage { family: family.map(str::to_string), weight: weight.map(str::to_string), italics, size, fixed_width, font_name, font_name_no_family }
    }

    /// `FontUsage.Default`: no family, size 20.
    pub fn default_usage() -> FontUsage {
        FontUsage::new(None, Self::DEFAULT_TEXT_SIZE, None, false, false)
    }

    /// `FontUsage.With(size: ...)`
    pub fn with_size(&self, size: f32) -> FontUsage {
        FontUsage::new(self.family.as_deref(), size, self.weight.as_deref(), self.italics, self.fixed_width)
    }

    /// `FontUsage.With(fixedWidth: ...)`
    pub fn with_fixed_width(&self, fixed_width: bool) -> FontUsage {
        FontUsage::new(self.family.as_deref(), self.size, self.weight.as_deref(), self.italics, fixed_width)
    }
}

impl FontUsage {
    /// `*self = other.clone()` that keeps the strings' buffers.
    pub(crate) fn assign_from(&mut self, other: &FontUsage) {
        self.family.clone_from(&other.family);
        self.weight.clone_from(&other.weight);
        self.italics = other.italics;
        self.size = other.size;
        self.fixed_width = other.fixed_width;
        self.font_name.clone_from(&other.font_name);
        self.font_name_no_family.clone_from(&other.font_name_no_family);
    }
}

impl Default for FontUsage {
    fn default() -> Self {
        FontUsage::default_usage()
    }
}

/// lazer: osu.Game/Graphics/OsuFont.cs Typeface
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Typeface {
    Venera,
    Torus,
    TorusAlternate,
    Inter,
}

/// lazer: osu.Game/Graphics/OsuFont.cs FontWeight
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum FontWeight {
    Light,
    Regular,
    Medium,
    SemiBold,
    Bold,
    Black,
}

/// lazer: osu.Game/Graphics/OsuFont.cs OsuFont
pub struct OsuFont;

impl OsuFont {
    pub const DEFAULT_FONT_SIZE: f32 = 16.0;

    /// `OsuFont.GetFamilyString`
    pub fn family_string(t: Typeface) -> &'static str {
        match t {
            Typeface::Venera => "Venera",
            Typeface::Torus => "Torus",
            Typeface::TorusAlternate => "Torus-Alternate",
            Typeface::Inter => "Inter",
        }
    }

    /// `OsuFont.GetWeightString`: Torus has no Medium, it falls back to Regular.
    pub fn weight_string(family: &str, weight: FontWeight) -> &'static str {
        let weight = if (family == "Torus" || family == "Torus-Alternate") && weight == FontWeight::Medium { FontWeight::Regular } else { weight };
        match weight {
            FontWeight::Light => "Light",
            FontWeight::Regular => "Regular",
            FontWeight::Medium => "Medium",
            FontWeight::SemiBold => "SemiBold",
            FontWeight::Bold => "Bold",
            FontWeight::Black => "Black",
        }
    }

    /// `OsuFont.GetFont(typeface, size, weight, italics, fixedWidth)`
    pub fn get_font(typeface: Typeface, size: f32, weight: FontWeight, italics: bool, fixed_width: bool) -> FontUsage {
        let family = Self::family_string(typeface);
        // right now none of lazer's fonts support italics
        let _ = italics;
        FontUsage::new(Some(family), size, Some(Self::weight_string(family, weight)), false, fixed_width)
    }

    /// `OsuFont.Default`: Torus, Medium (= Regular), 16.
    pub fn default_font() -> FontUsage {
        Self::get_font(Typeface::Torus, Self::DEFAULT_FONT_SIZE, FontWeight::Medium, false, false)
    }

    /// `OsuFont.Torus`
    pub fn torus() -> FontUsage {
        Self::get_font(Typeface::Torus, Self::DEFAULT_FONT_SIZE, FontWeight::Regular, false, false)
    }

    /// `OsuFont.Numeric`: Venera Bold.
    pub fn numeric() -> FontUsage {
        Self::get_font(Typeface::Venera, Self::DEFAULT_FONT_SIZE, FontWeight::Bold, false, false)
    }
}

/// Where a `TextBuilder` gets glyphs and kerning. `FontStore` implements it.
pub trait GlyphLookup {
    /// framework: ITexturedGlyphLookupStore.Get(fontName, character)
    fn glyph(&mut self, font_name: &str, character: char) -> Option<TexturedGlyph>;
    /// framework: TexturedCharacterGlyph.GetKerning(lastGlyph)
    fn kerning(&self, glyph: &TexturedGlyph, last: char) -> f32;
}

impl GlyphLookup for FontStore {
    fn glyph(&mut self, font_name: &str, character: char) -> Option<TexturedGlyph> {
        self.get(font_name, character)
    }
    fn kerning(&self, glyph: &TexturedGlyph, last: char) -> f32 {
        FontStore::kerning(self, glyph, last)
    }
}

/// framework: Text/TextBuilderGlyph.cs TextBuilderGlyph
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TextBuilderGlyph {
    pub glyph: TexturedGlyph,
    text_size: f32,
    fixed_width: Option<f32>,
    use_font_size_as_height: bool,
    /// The rectangle for the character to be drawn in (local space).
    pub draw_rectangle: RectF,
    /// The top position of the line where this glyph will be placed on.
    pub line_position: f32,
    /// Whether this is the first character on a new line.
    pub on_new_line: bool,
}

impl TextBuilderGlyph {
    fn new(glyph: TexturedGlyph, text_size: f32, fixed_width: Option<f32>, use_font_size_as_height: bool) -> TextBuilderGlyph {
        TextBuilderGlyph { glyph, text_size, fixed_width, use_font_size_as_height, draw_rectangle: RectF::default(), line_position: 0.0, on_new_line: false }
    }

    pub fn x_offset(&self) -> f32 {
        let offset = match self.fixed_width {
            Some(fw) => (fw - self.glyph.width) / 2.0,
            None => self.glyph.x_offset,
        };
        offset * self.text_size
    }
    pub fn x_advance(&self) -> f32 {
        self.fixed_width.unwrap_or(self.glyph.x_advance) * self.text_size
    }
    pub fn width(&self) -> f32 {
        self.glyph.width * self.text_size
    }
    pub fn character(&self) -> char {
        self.glyph.character
    }
    pub fn y_offset(&self) -> f32 {
        if self.use_font_size_as_height { self.glyph.y_offset * self.text_size } else { 0.0 }
    }
    pub fn baseline(&self) -> f32 {
        if self.use_font_size_as_height { self.glyph.baseline * self.text_size } else { (self.glyph.baseline - self.glyph.y_offset) * self.text_size }
    }
    pub fn height(&self) -> f32 {
        // Space characters typically have heights that exceed the height of all other characters in the font. Thus, the height is
        // forced to 0 such that only non-whitespace character heights are considered.
        if self.glyph.is_white_space() { 0.0 } else { self.glyph.height * self.text_size }
    }
    pub fn is_white_space(&self) -> bool {
        self.glyph.is_white_space()
    }
    /// framework: TextBuilderGlyph.GetKerning
    pub fn get_kerning(&self, store: &impl GlyphLookup, last: &TextBuilderGlyph) -> f32 {
        if self.fixed_width.is_some() { 0.0 } else { store.kerning(&self.glyph, last.glyph.character) }
    }
}

/// The form of a `TextBuilder` (`TextBuilder`, `MultilineTextBuilder`, `TruncatingTextBuilder`).
#[derive(Clone, Debug, PartialEq)]
pub enum BuilderMode {
    Single,
    Multiline,
    /// Truncating, with the ellipsis string.
    Truncating(String),
}

/// What a `TextBuilder` is made with (the arguments of `SpriteText.CreateTextBuilder`).
#[derive(Clone, Debug)]
pub struct TextBuilderOptions {
    pub font: FontUsage,
    pub max_width: f32,
    pub use_font_size_as_height: bool,
    pub start_offset: Vec2,
    pub spacing: Vec2,
    pub never_fixed_width: Vec<char>,
    pub fallback_character: char,
    pub fixed_width_reference_character: char,
    pub mode: BuilderMode,
}

impl TextBuilderOptions {
    /// `*self = TextBuilderOptions { max_width: f32::MAX, start_offset: ZERO, mode: Single, fixed_width_reference_character: 'm', ..other.clone() }`
    /// (the options of the ellipsis' sub-builder) that keeps the buffers. `self.mode` is `Single` and stays so.
    pub(crate) fn assign_ellipsis_of(&mut self, other: &TextBuilderOptions) {
        self.font.assign_from(&other.font);
        self.max_width = f32::MAX;
        self.use_font_size_as_height = other.use_font_size_as_height;
        self.start_offset = Vec2::ZERO;
        self.spacing = other.spacing;
        self.never_fixed_width.clone_from(&other.never_fixed_width);
        self.fallback_character = other.fallback_character;
        self.fixed_width_reference_character = 'm';
        debug_assert!(matches!(self.mode, BuilderMode::Single));
    }
}

/// framework: Text/TextBuilder.cs TextBuilder (+ MultilineTextBuilder, TruncatingTextBuilder through `mode`)
pub struct TextBuilder<'a, S: GlyphLookup> {
    store: &'a mut S,
    o: Cow<'a, TextBuilderOptions>,
    /// The options of the ellipsis' sub-builder (`TruncatingTextBuilder`), when the owner has them ready; otherwise they are made
    /// from `o` when the width is exceeded.
    ellipsis_options: Option<&'a TextBuilderOptions>,
    /// A glyph buffer the ellipsis' sub-builder uses (kept by the owner so that truncating text does not allocate once it is warm).
    pub scratch: Vec<TextBuilderGlyph>,
    pub bounds: Vec2,
    pub characters: Vec<TextBuilderGlyph>,
    current_pos: Vec2,
    current_line_height: f32,
    current_line_base: Option<f32>,
    current_new_line: bool,
    constant_width: Option<f32>,
    /// `TruncatingTextBuilder`
    pub is_truncated: bool,
    adding_ellipsis: bool,
}

impl<'a, S: GlyphLookup> TextBuilder<'a, S> {
    pub fn new(store: &'a mut S, o: Cow<'a, TextBuilderOptions>) -> TextBuilder<'a, S> {
        let current_pos = o.start_offset;
        TextBuilder {
            store,
            o,
            ellipsis_options: None,
            scratch: Vec::new(),
            bounds: Vec2::ZERO,
            characters: Vec::new(),
            current_pos,
            current_line_height: 0.0,
            current_line_base: None,
            current_new_line: true,
            constant_width: None,
            is_truncated: false,
            adding_ellipsis: false,
        }
    }

    /// The options of the ellipsis' sub-builder: `max_width` max, no start offset, `Single`, `m` as the fixed width reference.
    pub fn with_ellipsis_options(mut self, o: &'a TextBuilderOptions) -> Self {
        self.ellipsis_options = Some(o);
        self
    }

    /// `TextBuilder.LineBaseHeight` (panics, as the framework throws, after more than one line).
    pub fn line_base_height(&self) -> f32 {
        self.try_line_base_height().expect("Cannot return a LineBaseHeight from a text builder with multiple lines.")
    }

    /// `LineBaseHeight`, or `None` where the framework throws (the text has more than one line).
    pub fn try_line_base_height(&self) -> Option<f32> {
        if self.current_pos.y > self.o.start_offset.y { None } else { Some(self.current_line_base.unwrap_or(0.0)) }
    }

    /// `TextBuilder.Reset`
    pub fn reset(&mut self) {
        self.bounds = Vec2::ZERO;
        self.characters.clear();
        self.current_pos = self.o.start_offset;
        self.current_line_base = None;
        self.current_line_height = 0.0;
        self.current_new_line = true;
        self.is_truncated = false;
    }

    fn can_add_characters(&self) -> bool {
        match self.o.mode {
            BuilderMode::Truncating(_) => !self.is_truncated || self.adding_ellipsis,
            _ => true,
        }
    }

    /// `TextBuilder.HasAvailableSpace` (the truncating builder also accepts anything while it adds its ellipsis)
    fn has_available_space(&self, length: f32) -> bool {
        self.base_has_available_space(length) || (matches!(self.o.mode, BuilderMode::Truncating(_)) && self.adding_ellipsis)
    }

    fn base_has_available_space(&self, length: f32) -> bool {
        self.current_pos.x + length <= self.o.max_width
    }

    /// `TextBuilder.AddText`
    pub fn add_text(&mut self, text: &str) {
        for c in text.chars() {
            // a C# `char` is a UTF-16 unit: a character beyond the BMP is two of them (surrogates), which no font has, so each
            // takes the fallback character's glyph
            let units = if (c as u32) > 0xFFFF { 2 } else { 1 };
            let c = if units == 2 { '\u{FFFF}' } else { c };
            for _ in 0..units {
                if !self.add_character(c) {
                    return;
                }
            }
        }
    }

    /// `TextBuilder.AddCharacter`
    pub fn add_character(&mut self, character: char) -> bool {
        if !self.can_add_characters() {
            return false;
        }
        let Some(mut glyph) = self.try_create_glyph(character) else { return true };

        // For each character that is added:
        // 1. Add the kerning to the current position if required.
        // 2. Draw the character at the current position offset by the glyph (the offset is only used at draw time).
        // 3. If this character has a different baseline from the previous, adjust either the previous characters or this one.
        // 4. Advance the current position by the glyph's XAdvance.
        let mut kerning = 0.0f32;
        // Spacing + kerning are only applied if the current line is not empty
        if !self.current_new_line {
            if let Some(last) = self.characters.last() {
                kerning = glyph.get_kerning(&*self.store, last);
            }
            kerning += self.o.spacing.x;
        }

        // Check if there is enough space for the character and let the form decide whether to continue adding it if not
        if !self.has_available_space(kerning + glyph.x_advance()) {
            self.on_width_exceeded();
            if !self.can_add_characters() {
                return false;
            }
        }

        // The kerning is only added after it is guaranteed that the character will be added
        self.current_pos.x += kerning;

        glyph.draw_rectangle = RectF::new(self.current_pos.x + glyph.x_offset(), self.current_pos.y + glyph.y_offset(), glyph.width(), glyph.height());
        glyph.line_position = self.current_pos.y;
        glyph.on_new_line = self.current_new_line;

        if !glyph.is_white_space() {
            let base = glyph.baseline();
            if self.current_line_base.is_some_and(|b| base > b) {
                let b = self.current_line_base.unwrap_or(0.0);
                for i in (0..self.characters.len()).rev() {
                    let mut previous = self.characters[i];
                    previous.draw_rectangle = offset_y(previous.draw_rectangle, base - b);
                    self.characters[i] = previous;
                    self.current_line_height = self.current_line_height.max(previous.draw_rectangle.bottom() - previous.line_position);
                    if previous.on_new_line {
                        break;
                    }
                }
            } else if self.current_line_base.is_some_and(|b| base < b) {
                let b = self.current_line_base.unwrap_or(0.0);
                glyph.draw_rectangle = offset_y(glyph.draw_rectangle, b - base);
                self.current_line_height = self.current_line_height.max(glyph.draw_rectangle.bottom() - glyph.line_position);
            }
            self.current_line_height = self.current_line_height.max(if self.o.use_font_size_as_height { self.o.font.size } else { glyph.height() });
            self.current_line_base = Some(match self.current_line_base {
                None => base,
                Some(b) => b.max(base),
            });
        }

        self.characters.push(glyph);
        self.current_pos.x += glyph.x_advance();
        self.current_new_line = false;
        self.bounds = Vec2::component_max(self.bounds, self.current_pos + v2(0.0, self.current_line_height));
        true
    }

    /// `TextBuilder.AddNewLine`
    pub fn add_new_line(&mut self) {
        if self.current_new_line {
            self.current_line_height = self.o.font.size;
        }
        // Reset + vertically offset the current position
        self.current_pos.x = self.o.start_offset.x;
        self.current_pos.y += self.current_line_height + self.o.spacing.y;
        self.current_line_base = None;
        self.current_line_height = 0.0;
        self.current_new_line = true;
    }

    /// `TextBuilder.RemoveLastCharacter`
    pub fn remove_last_character(&mut self) {
        let Some(removed) = self.characters.pop() else { return };
        let previous = self.characters.last().copied();

        let last_line_base = self.current_line_base;
        self.current_line_base = None;
        self.current_line_height = if self.o.use_font_size_as_height { self.o.font.size } else { 0.0 };

        // This is O(n^2) for removing all characters within a line, but is generally not used in such a case
        for i in (0..self.characters.len()).rev() {
            let c = self.characters[i];
            if !c.is_white_space() {
                self.current_line_base = Some(match self.current_line_base {
                    None => c.baseline(),
                    Some(b) => b.max(c.baseline()),
                });
                self.current_line_height = self.current_line_height.max(c.draw_rectangle.bottom() - c.line_position);
            }
            if c.on_new_line {
                break;
            }
        }

        match (removed.on_new_line, previous) {
            (true, Some(p)) => {
                // Move up to the previous line
                self.current_pos.y = p.line_position;
                // The draw rectangle keeps the position: the post-kerned position is the left minus the XOffset, the
                // post-XAdvanced position adds the XAdvance back in.
                self.current_pos.x = p.draw_rectangle.x - p.x_offset() + p.x_advance();
            }
            _ => {
                // Move back within the current line, reversing the operations in AddCharacter()
                self.current_pos.x -= removed.x_advance();
                if let Some(p) = previous {
                    self.current_pos.x -= removed.get_kerning(&*self.store, &p) + self.o.spacing.x;
                }
                // Adjust the alignment of the previous characters if the baseline position lowered after removing the character.
                if let (Some(now), Some(was)) = (self.current_line_base, last_line_base)
                    && now < was
                {
                    for i in (0..self.characters.len()).rev() {
                        let mut c = self.characters[i];
                        c.draw_rectangle = offset_y(c.draw_rectangle, now - was);
                        self.characters[i] = c;
                        if c.on_new_line {
                            break;
                        }
                    }
                }
            }
        }

        self.bounds = Vec2::ZERO;
        for c in &self.characters {
            let right = c.draw_rectangle.x - c.x_offset() + c.x_advance();
            let bottom = if self.o.use_font_size_as_height { c.line_position + self.o.font.size } else { c.draw_rectangle.bottom() };
            // the bounds are calculated through the character draw rectangles
            self.bounds = Vec2::component_max(self.bounds, v2(right, bottom));
        }

        // The new line is removed when the first character on the line is removed, thus the current position is never on a new
        // line after a character is removed except when there are no characters remaining in the builder
        if self.characters.is_empty() {
            self.current_new_line = true;
        }
    }

    /// `OnWidthExceeded` of the multiline and truncating forms.
    fn on_width_exceeded(&mut self) {
        // a borrowed option set outlives `self`, so the ellipsis string need not be copied
        let mode: Cow<'a, BuilderMode> = match &self.o {
            Cow::Borrowed(o) => Cow::Borrowed(&o.mode),
            Cow::Owned(o) => Cow::Owned(o.mode.clone()),
        };
        match &*mode {
            BuilderMode::Single => {}
            BuilderMode::Multiline => self.add_new_line(),
            BuilderMode::Truncating(ellipsis) => {
                if self.adding_ellipsis {
                    return;
                }
                self.adding_ellipsis = true;
                if !ellipsis.is_empty() {
                    // Compute the ellipsis to find out the size required
                    let made;
                    let opts: Cow<'_, TextBuilderOptions> = match self.ellipsis_options {
                        Some(o) => Cow::Borrowed(o),
                        None => {
                            made = TextBuilderOptions { max_width: f32::MAX, start_offset: Vec2::ZERO, mode: BuilderMode::Single, fixed_width_reference_character: 'm', ..(*self.o).clone() };
                            Cow::Borrowed(&made)
                        }
                    };
                    let mut sub = TextBuilder::new(&mut *self.store, opts);
                    sub.characters = std::mem::take(&mut self.scratch);
                    sub.characters.clear();
                    sub.add_text(ellipsis);
                    let ellipsis_width = sub.bounds.x;
                    let first = sub.characters.first().copied();
                    self.scratch = std::mem::take(&mut sub.characters);
                    drop(sub);
                    if let Some(first) = first {
                        loop {
                            self.remove_last_character();
                            let Some(last) = self.characters.last().copied() else { break };
                            if last.is_white_space() {
                                continue;
                            }
                            if self.base_has_available_space(first.get_kerning(&*self.store, &last) + self.o.spacing.x + ellipsis_width) {
                                break;
                            }
                        }
                    }
                    self.add_text(ellipsis);
                }
                self.adding_ellipsis = false;
                self.is_truncated = true;
            }
        }
    }

    fn constant_width(&mut self) -> f32 {
        if let Some(w) = self.constant_width {
            return w;
        }
        let w = self.textured_glyph(self.o.fixed_width_reference_character).map(|g| g.width).unwrap_or(0.0);
        self.constant_width = Some(w);
        w
    }

    fn try_create_glyph(&mut self, character: char) -> Option<TextBuilderGlyph> {
        let g = self.textured_glyph(character)?;
        let fixed = self.o.font.fixed_width && !self.o.never_fixed_width.contains(&character);
        Some(if fixed {
            TextBuilderGlyph::new(g, self.o.font.size, Some(self.constant_width()), self.o.use_font_size_as_height)
        } else {
            TextBuilderGlyph::new(g, self.o.font.size, None, self.o.use_font_size_as_height)
        })
    }

    fn textured_glyph(&mut self, character: char) -> Option<TexturedGlyph> {
        let font = &self.o.font;
        let try_get = |store: &mut S, c: char| {
            store.glyph(&font.font_name, c).or_else(|| store.glyph(&font.font_name_no_family, c)).or_else(|| store.glyph("", c))
        };
        let fallback = self.o.fallback_character;
        let store = &mut *self.store;
        try_get(store, character).or_else(|| try_get(store, fallback))
    }
}

fn offset_y(r: RectF, dy: f32) -> RectF {
    RectF::new(r.x, r.y + dy, r.w, r.h)
}

/// What `SpriteText` characters default to excluding from fixed width.
pub(crate) const DEFAULT_NEVER_FIXED_WIDTH: [char; 6] = ['.', ',', ':', ' ', '\u{00A0}', '\u{202F}'];

/// The properties of a `SpriteText` and what it computed from them.
#[derive(Clone, Debug)]
pub struct TextState {
    pub text: String,
    pub font: FontUsage,
    pub allow_multiline: bool,
    pub shadow: bool,
    pub shadow_colour: Color4,
    pub shadow_offset: Vec2,
    pub use_full_glyph_height: bool,
    pub truncate: bool,
    pub ellipsis_string: String,
    pub max_width: f32,
    pub explicit_width: Option<f32>,
    pub explicit_height: Option<f32>,
    pub spacing: Vec2,
    pub padding: MarginPadding,
    /// `FixedWidthExcludeCharacters` (None: the default list).
    pub fixed_width_exclude: Option<Vec<char>>,
    pub fallback_character: char,
    pub fixed_width_reference_character: char,
    /// Which glyph store lays the text out: 0 the game's, n the n-th of `Tree::add_font_store`.
    pub store: u8,
    /// `IsTruncated`, as of the last layout.
    pub is_truncated: bool,
    /// `LineBaseHeight` of the last layout; `None` where the framework throws (more than one line).
    pub line_base_height: Option<f32>,
    /// The laid out characters in local space (`SpriteText.characters`).
    pub characters: Vec<TextBuilderGlyph>,
    /// The glyph quads in screen space (reused between frames).
    pub(crate) parts: Vec<osu_render::SpriteTextPart>,
    /// The layout is stale: the next `Tree::update` (or `refresh`) lays the text out again.
    pub(crate) dirty: bool,
}

impl Default for TextState {
    fn default() -> Self {
        TextState {
            text: String::new(),
            font: FontUsage::default_usage(),
            allow_multiline: true,
            shadow: false,
            shadow_colour: Color4::new(0.0, 0.0, 0.0, 0.2),
            shadow_offset: v2(0.0, 0.06),
            use_full_glyph_height: true,
            truncate: false,
            ellipsis_string: "…".to_string(),
            max_width: f32::INFINITY,
            explicit_width: None,
            explicit_height: None,
            spacing: Vec2::ZERO,
            padding: MarginPadding::ZERO,
            fixed_width_exclude: None,
            fallback_character: '•',
            fixed_width_reference_character: 'm',
            store: 0,
            is_truncated: false,
            line_base_height: Some(0.0),
            characters: Vec::new(),
            parts: Vec::new(),
            dirty: false,
        }
    }
}
