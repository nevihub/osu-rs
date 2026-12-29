//! The glyph stores of `ArgonCounterSpriteText`: its characters are the textures `Gameplay/Fonts/argon-counter-<name>` drawn at
//! `0.125` of their size, not a BMFont. `osu-render`'s `FontStore` reads BMFont binaries, so the textures are packed into a strip and
//! described by a made-up `.bin` (one glyph each: no offsets, an advance of the texture's width, a baseline of its height); a store
//! with `ScaleAdjust` 8 then gives the metrics of `TexturedCharacterGlyph(glyph, texture, 0.125f)`.
//!
//! lazer: osu.Game/Screens/Play/HUD/ArgonCounterTextComponent.cs ArgonCounterTextComponent.ArgonCounterSpriteText.GlyphStore
//!
//! The texture files are lazer's resources (`.assets/lazer/Textures.Gameplay.Fonts.argon-counter-<name>.png`, kept out of git).

use osu_render::{FontError, FontStore};
use std::path::Path;

/// `new TexturedCharacterGlyph(..., 0.125f)`: the store's `ScaleAdjust` is the reciprocal.
const GLYPH_SCALE_ADJUST: f32 = 8.0;

/// `FontUsage(@"argon-counter", 1)`: the family doubles as the font name.
pub const FONT_NAME: &str = "argon-counter";

/// The textures a counter text part draws, as the part's `getLookup` maps characters to texture names.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum CounterLookup {
    /// `textLookup`: `.` is `dot`, `%` is `percentage`, anything else its own name (`0`..`9`, `x`).
    Text,
    /// `wireframesLookup`: `.` is `dot`, anything else is `wireframes`.
    Wireframes,
}

fn lookup_name(kind: CounterLookup, c: char) -> String {
    match (kind, c) {
        (_, '.') => "dot".to_string(),
        (CounterLookup::Text, '%') => "percentage".to_string(),
        (CounterLookup::Text, c) => c.to_string(),
        (CounterLookup::Wireframes, _) => "wireframes".to_string(),
    }
}

/// The store for one kind of counter text. `chars` are the characters the HUD can ask for.
pub fn counter_font_store(assets: &Path, kind: CounterLookup) -> Result<FontStore, FontError> {
    let chars: &[char] = match kind {
        CounterLookup::Text => &['0', '1', '2', '3', '4', '5', '6', '7', '8', '9', '.', '%', 'x'],
        CounterLookup::Wireframes => &['#', '.'],
    };
    let mut images = Vec::new();
    for &c in chars {
        let name = lookup_name(kind, c);
        let path = assets.join(format!("Textures.Gameplay.Fonts.argon-counter-{name}.png"));
        let img = image::open(&path).map_err(|e| FontError(format!("{}: {e}", path.display())))?.into_rgba8();
        images.push((c, img));
    }
    let height = images.iter().map(|(_, i)| i.height()).max().unwrap_or(1);
    let width: u32 = images.iter().map(|(_, i)| i.width()).sum();
    let mut page = image::RgbaImage::new(width, height);
    let mut chars_block = Vec::new();
    let mut x = 0u32;
    for (c, img) in &images {
        for (px, py, p) in img.enumerate_pixels() {
            page.put_pixel(x + px, py, *p);
        }
        chars_block.extend_from_slice(&(*c as u32).to_le_bytes());
        for v in [x as u16, 0, img.width() as u16, img.height() as u16] {
            chars_block.extend_from_slice(&v.to_le_bytes());
        }
        // xoffset, yoffset, xadvance: `new CharacterGlyph(c, 0, 0, texture.Width, texture.Height, null)`
        for v in [0i16, 0, img.width() as i16] {
            chars_block.extend_from_slice(&v.to_le_bytes());
        }
        chars_block.push(0); // page
        chars_block.push(15); // channel
        x += img.width();
    }
    let mut common = Vec::new();
    // lineHeight, base (`Baseline` = the texture's height), scaleW, scaleH, pages, bitField, 4 channels
    for v in [height as u16, height as u16, width as u16, height as u16, 1u16] {
        common.extend_from_slice(&v.to_le_bytes());
    }
    common.extend_from_slice(&[0, 0, 0, 0, 0]);
    let mut bin = b"BMF\x03".to_vec();
    bin.push(2);
    bin.extend_from_slice(&(common.len() as u32).to_le_bytes());
    bin.extend_from_slice(&common);
    bin.push(4);
    bin.extend_from_slice(&(chars_block.len() as u32).to_le_bytes());
    bin.extend_from_slice(&chars_block);
    let mut png = std::io::Cursor::new(Vec::new());
    page.write_to(&mut png, image::ImageFormat::Png).map_err(|e| FontError(e.to_string()))?;
    let mut store = FontStore::new(GLYPH_SCALE_ADJUST);
    store.add_font(&format!("Fonts/{FONT_NAME}"), &bin, &[png.get_ref()])?;
    // lazer's glyphs are the textures `Gameplay/Fonts/argon-counter-<name>` of the texture store (its atlas, not the font atlas)
    let namer: fn(char) -> String = match kind {
        CounterLookup::Text => |c| format!("Gameplay/Fonts/argon-counter-{}", lookup_name(CounterLookup::Text, c)),
        CounterLookup::Wireframes => |c| format!("Gameplay/Fonts/argon-counter-{}", lookup_name(CounterLookup::Wireframes, c)),
    };
    store.name_last_font_textures(osu_render::UiStore::Textures, namer);
    Ok(store)
}

/// Both stores.
pub struct CounterFonts {
    pub text: FontStore,
    pub wireframes: FontStore,
}

impl CounterFonts {
    pub fn load(assets: &Path) -> Result<CounterFonts, FontError> {
        Ok(CounterFonts { text: counter_font_store(assets, CounterLookup::Text)?, wireframes: counter_font_store(assets, CounterLookup::Wireframes)? })
    }
}
