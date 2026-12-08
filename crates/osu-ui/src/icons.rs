//! Icon glyphs for `SpriteIcon`: osu-framework's FontAwesome 5 fonts and lazer's `OsuIcon` textures.
//!
//! framework: osu.Framework/Graphics/Sprites/SpriteIcon.cs (`updateTexture`: `store.Get(fontName, icon).Texture`),
//! osu.Framework/Graphics/Sprites/FontAwesome.cs (the code points), osu.Framework/Resources/Fonts/FontAwesome5 (BMFont `.fnt` with
//! pages). lazer: osu.Game/Graphics/OsuIcon.cs (`OsuIconStore`: a glyph is the texture `Icons/<description>`).
//!
//! The files come from `.assets/lazer` (`extract-lazer-assets` on `osu.Framework.dll` with `--filter FontAwesome5`, and on
//! `osu.Game.Resources.dll` with `--filter Textures.Icons.`), kept out of git: `osu.Framework.Resources.Fonts.FontAwesome5.FontAwesome-Solid.fnt`
//! and `..._<page>.png`, `Textures.Icons.<name>.png`.

use crate::texture::{Texture, TextureStore};
use crate::tree::Tree;
use crate::math::v2;
use crate::node::{Kind, NodeId};
use osu_render::FontStore;
use std::collections::HashMap;
use std::path::Path;

/// framework: `FontAwesome.Solid.*` and `.Regular.*` code points that lazer's gameplay UI uses.
pub mod fa {
    pub const CHEVRON_LEFT: char = '\u{f053}';
    pub const CHEVRON_RIGHT: char = '\u{f054}';
    pub const TIMES: char = '\u{f00d}';
    pub const QUESTION: char = '\u{f128}';
    pub const CIRCLE: char = '\u{f111}';
    pub const COG: char = '\u{f013}';
    pub const ANGLE_RIGHT: char = '\u{f105}';
    pub const ANGLE_DOUBLE_RIGHT: char = '\u{f101}';
    pub const STAR: char = '\u{f005}';
}

/// Process-wide FontAwesome sources, shared while any store is alive and freed with the last one (a weak cache, like
/// the main font catalogue). Each caller keeps its own lazy glyph registration.
pub fn font_awesome_store(assets: &Path) -> Result<FontStore, String> {
    use std::path::PathBuf;
    use std::sync::Mutex;
    static CACHE: Mutex<Option<(PathBuf, osu_render::WeakFontStore)>> = Mutex::new(None);
    let mut cache = CACHE.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(fonts) = cache.as_ref().filter(|(path, _)| path == assets).and_then(|(_, weak)| weak.upgrade()) {
        return Ok(fonts);
    }
    let mut fonts = FontStore::new(100.0);
    for family in ["FontAwesome-Solid", "FontAwesome-Regular", "FontAwesome-Brands"] {
        let stem = format!("osu.Framework.Resources.Fonts.FontAwesome5.{family}");
        let fnt = std::fs::read(assets.join(format!("{stem}.fnt"))).map_err(|e| format!("{stem}.fnt: {e}"))?;
        let mut pages = Vec::new();
        for p in 0.. {
            match std::fs::read(assets.join(format!("{stem}_{p}.png"))) {
                Ok(b) => pages.push(b),
                Err(_) => break,
            }
        }
        let refs: Vec<&[u8]> = pages.iter().map(Vec::as_slice).collect();
        fonts.add_font(&format!("Fonts/FontAwesome5/{family}"), &fnt, &refs).map_err(|e| e.to_string())?;
    }
    *cache = Some((assets.to_path_buf(), fonts.downgrade()));
    Ok(fonts)
}

/// framework's `FontStore` for the FontAwesome fonts plus lazer's `OsuIconStore`, as `SpriteIcon` reads them.
pub struct IconStore {
    fonts: FontStore,
    osu_icons: TextureStore,
    cache: HashMap<(String, char), Option<Texture>>,
    osu_cache: HashMap<String, Option<Texture>>,
}

impl IconStore {
    /// Reads `FontAwesome-Solid`, `-Regular` and `-Brands` from the extracted resources in `assets`. A missing font is an error.
    pub fn load(assets: &Path) -> Result<IconStore, String> {
        let fonts = font_awesome_store(assets)?;
        // lazer: `Fonts.AddStore(new OsuIcon.OsuIconStore(Textures))`, textures from the resource store (scale adjust 2)
        Ok(IconStore { fonts, osu_icons: TextureStore::new(assets, "resources", 2.0), cache: HashMap::new(), osu_cache: HashMap::new() })
    }

    /// `FontStore.Get(fontName, character).Texture` for a FontAwesome font (`"FontAwesome-Solid"`, `"FontAwesome-Regular"`,
    /// `"FontAwesome-Brands"`): the glyph's bitmap, `Texture.Width` x `Height` pixels.
    pub fn font_awesome(&mut self, font: &str, ch: char) -> Option<Texture> {
        if let Some(t) = self.cache.get(&(font.to_string(), ch)) {
            return t.clone();
        }
        let t = self.fonts.get(font, ch).and_then(|g| {
            let image = g.texture?;
            // the glyph bitmap's size in pixels (`Texture.Width`): the store's scale is 1 / 100
            Some(Texture::from_image(&format!("{font}/{ch}"), "fonts", image, (g.width * 100.0).round() as u32, (g.height * 100.0).round() as u32, 100.0))
        });
        self.cache.insert((font.to_string(), ch), t.clone());
        t
    }

    /// `FontAwesome.Solid.*`
    pub fn solid(&mut self, ch: char) -> Option<Texture> {
        self.font_awesome("FontAwesome-Solid", ch)
    }

    /// An `OsuIcon` glyph by its description (`"hare"`, `"Mods/mod-autoplay"`): the texture `Icons/<description>`.
    pub fn osu_icon(&mut self, description: &str) -> Option<Texture> {
        if let Some(t) = self.osu_cache.get(description) {
            return t.clone();
        }
        let t = self.osu_icons.get(&format!("Icons/{description}"));
        self.osu_cache.insert(description.to_string(), t.clone());
        t
    }
}

/// A `SpriteIcon` node: a sprite whose texture is fitted into its draw rectangle (`SpriteIcon.Size`, if zero, is the glyph's size).
pub fn add_sprite_icon(tree: &mut Tree, parent: NodeId, glyph: Option<Texture>) -> NodeId {
    let n = tree.add(parent, Kind::Sprite);
    init_sprite_icon(tree, n, glyph);
    n
}

/// The constructor of `SpriteIcon` on a sprite node that already exists (a grid cell's content, say).
pub fn init_sprite_icon(tree: &mut Tree, n: NodeId, glyph: Option<Texture>) {
    tree.set_type_name(n, "SpriteIcon");
    tree.set_sprite_icon(n, true);
    if let Some(g) = &glyph {
        // `if (Size == Vector2.Zero) Size = new Vector2(glyph.Width, glyph.Height)`: the glyph's pixel size, not `DisplayWidth`
        tree.set_size(n, v2(g.width() as f32, g.height() as f32));
    }
    tree.set_texture(n, glyph);
}

impl Tree {
    /// `SpriteIcon.Shadow = shadow` (its colour and offset keep their defaults, `ShadowColour` and `ShadowOffset`).
    pub fn set_sprite_icon_shadow(&mut self, id: NodeId, shadow: bool) {
        let sp = self.sprite_mut(id);
        if sp.icon_shadow == shadow {
            return;
        }
        sp.icon_shadow = shadow;
        self.inv_geo(id);
    }
}
