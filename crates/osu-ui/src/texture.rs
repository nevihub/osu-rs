//! Textures of sprites: a picture registered with `osu-render` plus the numbers a `Sprite` needs (size, scale adjust) and the
//! names the oracle reports (`texture.name`, `texture.store`), and a small loader of lazer's extracted resources.
//!
//! framework: osu.Framework/Graphics/Textures/Texture.cs (Width, Height, ScaleAdjust, DisplayWidth/DisplayHeight, GetTextureRect),
//! TextureStore.cs (ScaleAdjust of the store, `Get(name)`), osu.Game/OsuGameBase.cs (the `Textures` namespace of the resource store).
//!
//! lazer keeps its textures in `osu.Game.Resources.dll`; the repo keeps what it needs as PNG files in `.assets/lazer`, one file per
//! resource with the path's `/` written as `.` (`Textures.Cursor.menu-cursor.png` is lazer's `Textures/Cursor/menu-cursor`).

use osu_render::{register_ui_image_in, UiImage, UiStore, Wrap};
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Arc;

#[derive(Debug)]
struct TextureData {
    image: UiImage,
    width: u32,
    height: u32,
    scale_adjust: f32,
    name: String,
    store: String,
}

/// A framework `Texture`: cheap to clone.
#[derive(Clone, Debug)]
pub struct Texture(Arc<TextureData>);

impl PartialEq for Texture {
    fn eq(&self, o: &Texture) -> bool {
        Arc::ptr_eq(&self.0, &o.0)
    }
}

impl Texture {
    /// A texture from straight RGBA pixels (a picture over 976 pixels on a side has a texture of its own, as in the framework).
    /// `scale_adjust` is the store's `ScaleAdjust` (`DisplayWidth = Width / ScaleAdjust`). `None` when `rgba` has the wrong length.
    pub fn from_rgba(name: &str, store: &str, rgba: Vec<u8>, width: u32, height: u32, scale_adjust: f32) -> Option<Texture> {
        // named, so a recorded atlas script (`set_ui_atlas_script`) can give it lazer's place in the atlas
        let image = register_ui_image_in(UiStore::Textures, Some(name), rgba, width, height, Wrap::None, Wrap::None)?;
        Some(Texture(Arc::new(TextureData { image, width, height, scale_adjust, name: name.to_string(), store: store.to_string() })))
    }

    /// A texture over a picture that is registered already (a font glyph's bitmap), `width` x `height` pixels big.
    pub fn from_image(name: &str, store: &str, image: UiImage, width: u32, height: u32, scale_adjust: f32) -> Texture {
        Texture(Arc::new(TextureData { image, width, height, scale_adjust, name: name.to_string(), store: store.to_string() }))
    }

    pub fn image(&self) -> UiImage {
        self.0.image
    }
    pub fn width(&self) -> u32 {
        self.0.width
    }
    pub fn height(&self) -> u32 {
        self.0.height
    }
    pub fn scale_adjust(&self) -> f32 {
        self.0.scale_adjust
    }
    /// `Texture.DisplayWidth`
    pub fn display_width(&self) -> f32 {
        self.0.width as f32 / self.0.scale_adjust
    }
    /// `Texture.DisplayHeight`
    pub fn display_height(&self) -> f32 {
        self.0.height as f32 / self.0.scale_adjust
    }
    /// The name the oracle's `texture.name` gives (the lookup name in its store).
    pub fn name(&self) -> &str {
        &self.0.name
    }
    /// The oracle's `texture.store`.
    pub fn store(&self) -> &str {
        &self.0.store
    }
}

/// A folder of lazer's extracted `Textures/` resources, loaded on first use.
pub struct TextureStore {
    dir: PathBuf,
    label: String,
    scale_adjust: f32,
    cache: HashMap<String, Option<Texture>>,
}

impl TextureStore {
    /// `dir` holds files like `Textures.Cursor.menu-cursor.png`. `label` is what the oracle calls the store (lazer's own resources:
    /// `"textures"`); `scale_adjust` is the store's `ScaleAdjust` (the framework's `TextureStore` default is 2).
    pub fn new(dir: impl Into<PathBuf>, label: &str, scale_adjust: f32) -> TextureStore {
        TextureStore { dir: dir.into(), label: label.to_string(), scale_adjust, cache: HashMap::new() }
    }

    /// framework: TextureStore.Get(name): `name` is the resource path under `Textures/` (`Cursor/menu-cursor`, no extension).
    /// `None` when the file is missing, is not a picture or is larger than 1000 pixels on a side.
    pub fn get(&mut self, name: &str) -> Option<Texture> {
        if let Some(t) = self.cache.get(name) {
            return t.clone();
        }
        let t = self.load(name);
        self.cache.insert(name.to_string(), t.clone());
        t
    }

    fn load(&self, name: &str) -> Option<Texture> {
        let file = format!("Textures.{}.png", name.replace('/', "."));
        let bytes = std::fs::read(self.dir.join(file)).ok()?;
        let img = image::load_from_memory(&bytes).ok()?.to_rgba8();
        let (w, h) = img.dimensions();
        Texture::from_rgba(name, &self.label, img.into_raw(), w, h, self.scale_adjust)
    }
}
