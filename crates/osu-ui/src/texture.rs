//! Textures of sprites: a picture registered with `osu-render` plus the numbers a `Sprite` needs (size, scale adjust) and the
//! names the oracle reports (`texture.name`, `texture.store`), and a small loader of lazer's extracted resources.
//!
//! framework: osu.Framework/Graphics/Textures/Texture.cs (Width, Height, ScaleAdjust, DisplayWidth/DisplayHeight, GetTextureRect),
//! TextureStore.cs (ScaleAdjust of the store, `Get(name)`), osu.Game/OsuGameBase.cs (the `Textures` namespace of the resource store).
//!
//! lazer keeps its textures in `osu.Game.Resources.dll`; the repo keeps what it needs as PNG files in `.assets/lazer`, one file per
//! resource with the path's `/` written as `.` (`Textures.Cursor.menu-cursor.png` is lazer's `Textures/Cursor/menu-cursor`).

use osu_render::{read_ui_file, register_ui_image_file, register_ui_image_in, register_ui_image_large, register_ui_image_leased_shared, ui_image_pixels, ui_image_stands_alone, UiImage, UiImageLease, UiStore, Wrap};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, OnceLock};

#[derive(Debug)]
struct TextureData {
    image: UiImage,
    width: u32,
    height: u32,
    scale_adjust: f32,
    name: String,
    store: String,
    /// Set for a picture that goes away: the last texture over it to drop queues it for release (see [`UiImageLease`]).
    lease: Option<Arc<UiImageLease>>,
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
        Some(Texture(Arc::new(TextureData { image, width, height, scale_adjust, name: name.to_string(), store: store.to_string(), lease: None })))
    }

    /// A texture over a picture that is registered already (a font glyph's bitmap), `width` x `height` pixels big.
    pub fn from_image(name: &str, store: &str, image: UiImage, width: u32, height: u32, scale_adjust: f32) -> Texture {
        Texture(Arc::new(TextureData { image, width, height, scale_adjust, name: name.to_string(), store: store.to_string(), lease: None }))
    }

    /// [`from_rgba`](Self::from_rgba) over pixels already shared (a skin cache's decoded picture): the registry
    /// keeps the same allocation, so registering a picture for another reader copies nothing.
    pub fn from_rgba_leased_shared(name: &str, store: &str, rgba: Arc<[u8]>, width: u32, height: u32, scale_adjust: f32) -> Option<Texture> {
        let lease = register_ui_image_leased_shared(UiStore::Textures, Some(name), rgba, width, height, Wrap::None, Wrap::None)?;
        Some(Self::with_lease(name, store, width, height, scale_adjust, lease))
    }

    /// A texture with a GPU texture of its own, outside the atlas, freed after its last clone drops (framework: `LargeTextureStore`:
    /// a beatmap cover).
    pub fn from_rgba_large(name: &str, store: &str, rgba: Vec<u8>, width: u32, height: u32, scale_adjust: f32) -> Option<Texture> {
        let lease = register_ui_image_large(rgba, width, height)?;
        Some(Self::with_lease(name, store, width, height, scale_adjust, lease))
    }

    fn with_lease(name: &str, store: &str, width: u32, height: u32, scale_adjust: f32, lease: UiImageLease) -> Texture {
        let lease = Arc::new(lease);
        Texture(Arc::new(TextureData { image: lease.image(), width, height, scale_adjust, name: name.to_string(), store: store.to_string(), lease: Some(lease) }))
    }

    /// The same picture with `ScaleAdjust` times `factor` (a new `Texture` over the same pixels; it shares the owner of the picture).
    pub fn with_scale_adjust(&self, factor: f32) -> Texture {
        let d = &self.0;
        Texture(Arc::new(TextureData { image: d.image, width: d.width, height: d.height, scale_adjust: d.scale_adjust * factor, name: d.name.clone(), store: d.store.clone(), lease: d.lease.clone() }))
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

    /// The pixels are shared with the copy another store registered, while that one still waits for its upload: each screen makes
    /// its own store, and six of them load the same mod icons. Every copy gets its own place in the atlas, so how it is smoothed
    /// does not change. A picture too big for the atlas (the 1024 pixel logo) has no such place: one copy serves every store.
    fn load(&self, name: &str) -> Option<Texture> {
        type Latest = HashMap<Arc<Path>, (UiImage, u32, u32)>;
        static LATEST: OnceLock<Mutex<Latest>> = OnceLock::new();
        let path: Arc<Path> = self.dir.join(format!("Textures.{}.png", name.replace('/', "."))).into();
        let latest = LATEST.get_or_init(Default::default);
        let other = latest.lock().unwrap_or_else(|e| e.into_inner()).get(&path).copied();
        if let Some((image, w, h)) = other.filter(|o| ui_image_stands_alone(o.0)) {
            return Some(Texture::from_image(name, &self.label, image, w, h, self.scale_adjust));
        }
        let (rgba, w, h) = other.and_then(|o| ui_image_pixels(o.0)).or_else(|| read_ui_file(&path))?;
        let image = register_ui_image_file(name, Arc::clone(&path), rgba, w, h)?;
        latest.lock().unwrap_or_else(|e| e.into_inner()).insert(path, (image, w, h));
        Some(Texture::from_image(name, &self.label, image, w, h, self.scale_adjust))
    }
}
