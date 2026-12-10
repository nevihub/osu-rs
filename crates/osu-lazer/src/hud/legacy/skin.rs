//! What the legacy HUD takes from a file skin, and the loader that turns it into textures and glyph stores.
//!
//! lazer: osu.Game/Skinning/LegacySkin.cs (`GetTexture`, `GetConfig`), osu.Game/Skinning/LegacySkinExtensions.cs
//! (`GetFontPrefix`, `GetFontOverlap`, `GetAnimation`), osu.Game/Skinning/LegacySpriteText.cs (`LegacyGlyphStore`).
//!
//! `osu-lazer` does not read skin files (that is `osu-skin`'s job): a host implements [`LegacySkinSource`] over its skin chain
//! (the user's skin, then lazer's built-in classic skin as the fallback) and [`LegacyHudSkin::load`] asks it for what the HUD needs.
//! [`FolderSkin`] is a plain folder of `name.png` / `name@2x.png` files (lazer's classic skin as `.assets/lazer-classic` has it), for
//! the headless checks.

use super::text::LegacyFontStore;
use osu_render::FontError;
use osu_ui::{Color4, RectF, Texture, Tree};
use std::path::{Path, PathBuf};

/// `LegacySkin.STABLE_MAGIC_SCALE_FACTOR`
pub const STABLE_MAGIC_SCALE_FACTOR: f32 = 1.6;

/// One decoded skin image (straight alpha), as `ISkin.GetTexture` hands it out.
#[derive(Clone, Debug)]
pub struct SkinImage {
    /// The file the image came from without its extension, as the oracle's `texture.name` shows it (`scorebar-bg@2x`).
    pub name: String,
    pub width: u32,
    pub height: u32,
    /// `Texture.ScaleAdjust`: 2 for an `@2x` file, else 1.
    pub scale: f32,
    /// Shared with the host's decoded cache: registering the picture copies nothing.
    pub rgba: std::sync::Arc<[u8]>,
}

/// The numbers of an animation: its frames and the time each is shown.
#[derive(Clone, Debug)]
pub struct SkinAnimation {
    pub frames: Vec<SkinImage>,
    /// `TextureAnimation.DefaultFrameLength` (`1000 / AnimationFramerate`; lazer's default is 1000 / 60 when the skin has no rate).
    pub frame_length_ms: f64,
}

/// The lookups of `LegacySkin.GetConfig` the HUD makes, already resolved over the chain.
#[derive(Clone, Debug, PartialEq)]
pub struct LegacyHudConfig {
    /// `GetFontPrefix(LegacyFont.Score)`: `ScorePrefix`, or `score`.
    pub score_prefix: String,
    /// `GetFontOverlap(LegacyFont.Score)`: `ScoreOverlap`, or 0.
    pub score_overlap: f32,
    pub combo_prefix: String,
    pub combo_overlap: f32,
    /// `Colours: InputOverlayText`, black without it.
    pub input_overlay_text: Color4,
}

impl Default for LegacyHudConfig {
    fn default() -> Self {
        LegacyHudConfig { score_prefix: "score".to_string(), score_overlap: 0.0, combo_prefix: "score".to_string(), combo_overlap: 0.0, input_overlay_text: Color4::BLACK }
    }
}

/// A skin chain: `layers()` sources in lookup order (the user's skin first).
pub trait LegacySkinSource {
    fn layers(&self) -> usize;
    /// `GetTexture(name)` of one source (`name@2x` before `name`, as lazer's `LegacySkin` does).
    fn texture_in(&self, layer: usize, name: &str) -> Option<SkinImage>;
    /// `GetAnimation(name, animatable: true, looping: true, startAtCurrentTime: false, applyConfigFrameRate: true)` of one source: the
    /// numbered frames `name-0`, `name-1`, ... when the source has `name-0`; `None` when it has not (a plain image is `texture_in`).
    fn animation_in(&self, layer: usize, name: &str) -> Option<SkinAnimation>;
    fn config(&self) -> LegacyHudConfig;
    /// `GetTextures(name, animatable: true, animationSeparator: sep)` of one source: the numbered frames `name{sep}0`, `name{sep}1`, ...
    /// when the source has `name{sep}0`; `None` when it has not. `sep` is `-` for most names and empty for `sliderb`.
    fn frames_in(&self, layer: usize, name: &str, sep: &str) -> Option<SkinAnimation> {
        if sep == "-" {
            self.animation_in(layer, name)
        } else {
            None
        }
    }
    /// Whether the source is lazer's built-in classic skin (`DefaultLegacySkin`), not a skin the user installed.
    fn is_default_layer(&self, _layer: usize) -> bool {
        false
    }
    /// The settings of the osu! ruleset's playfield pieces over the chain (see `crate::legacy`); the classic skin's by default.
    fn field_config(&self) -> crate::legacy::LegacyFieldConfig {
        crate::legacy::LegacyFieldConfig::default()
    }

    /// Whether one source has the picture, without taking its pixels: a host whose pictures are shared
    /// (the app's skin stack) answers from its cache instead of copying the image out.
    fn exists_in(&self, layer: usize, name: &str) -> bool {
        self.texture_in(layer, name).is_some()
    }

    /// Whether one source has the numbered frames `name{sep}0`, without taking their pixels
    /// ([`frames_in`](Self::frames_in) would build every frame to answer).
    fn animated_in(&self, layer: usize, name: &str, sep: &str) -> bool {
        self.frames_in(layer, name, sep).is_some()
    }

    /// `ISkinSource.GetTexture(name)`: the first source that has it.
    fn texture(&self, name: &str) -> Option<SkinImage> {
        (0..self.layers()).find_map(|l| self.texture_in(l, name))
    }

    /// Whether any source has the picture, without taking its pixels.
    fn exists(&self, name: &str) -> bool {
        (0..self.layers()).any(|l| self.exists_in(l, name))
    }

    /// `ISkinSource.FindProvider(s => s.GetTexture(name) != null)`, answered without taking pixels.
    fn find_provider(&self, name: &str) -> Option<usize> {
        (0..self.layers()).find(|&l| self.exists_in(l, name))
    }
}

/// A picture of the HUD: one texture, or tiles of one that is too big for a texture atlas page.
// A picture bigger than an atlas page has a texture of its own in osu-render, as in the framework, so there is always one tile.
#[derive(Clone, Debug)]
pub struct Pic {
    /// `Texture.Width` / `Height` in the texture's own pixels, and its `ScaleAdjust`.
    pub width: u32,
    pub height: u32,
    pub scale: f32,
    pub name: String,
    /// Left to right: each tile, the width of its part of the picture in pixels and the texture rectangle (`Sprite.TextureRectangle`: where the whole tile texture lies, relative to the part) that shows that part. One tile is the whole picture.
    pub tiles: Vec<(Texture, u32, RectF)>,
}

impl Pic {
    pub fn display_width(&self) -> f32 {
        self.width as f32 / self.scale
    }

    pub fn display_height(&self) -> f32 {
        self.height as f32 / self.scale
    }

    /// The texture of a one-tile picture.
    pub fn single(&self) -> Option<&Texture> {
        if self.tiles.len() == 1 { Some(&self.tiles[0].0) } else { None }
    }

    /// `ISkin.GetTexture` result as a picture; `None` when osu-render cannot take it at all.
    pub fn from_image(img: SkinImage, store: &str) -> Option<Pic> {
        // the pixels move to the registry shared: a big picture (a skin's `scorebar-bg`) is not copied
        // once more while it loads, and the same decode serves the playfield's reader too
        let tex = Texture::from_rgba_leased_shared(&img.name, store, img.rgba, img.width, img.height, img.scale)?;
        Some(Pic { width: img.width, height: img.height, scale: img.scale, name: img.name, tiles: vec![(tex, img.width, RectF::new(0.0, 0.0, 1.0, 1.0))] })
    }
}

/// What the health display draws, all from the one source that has `scorebar-bg`.
///
/// lazer: LegacyHealthDisplay.load
#[derive(Clone, Debug)]
pub struct HealthPics {
    pub bg: Option<Pic>,
    /// `scorebar-marker` (the new style) is present in the source of the bg.
    pub new_style: bool,
    /// The fill: `scorebar-colour-0...` frames, or the single `scorebar-colour`.
    pub fill_frames: Vec<Pic>,
    pub fill_frame_length_ms: f64,
    pub fill_animated: bool,
    /// The new style's `scorebar-marker`.
    pub marker: Option<Pic>,
    /// The old style's `scorebar-ki`, `scorebar-kidanger`, `scorebar-kidanger2`.
    pub ki: Option<Pic>,
    pub ki_danger: Option<Pic>,
    pub ki_danger2: Option<Pic>,
}

/// The glyph stores, textures and settings of the legacy HUD of one skin. Built once per skin; every play's HUD takes it.
#[derive(Clone)]
pub struct LegacyHudSkin {
    pub score_font: LegacyFontStore,
    pub combo_font: LegacyFontStore,
    pub score_entry_font: LegacyFontStore,
    pub health: HealthPics,
    /// `inputoverlay-background`, `inputoverlay-key`.
    pub key_background: Option<Pic>,
    pub key: Option<Pic>,
    pub key_text_colour: Color4,
}

impl LegacyHudSkin {
    /// Reads everything the HUD needs from `src` and adds its glyph stores to `tree`.
    pub fn load(tree: &mut Tree, src: &dyn LegacySkinSource, label: &str) -> Result<LegacyHudSkin, FontError> {
        let cfg = src.config();
        let score_font = LegacyFontStore::build(tree, src, &cfg.score_prefix, cfg.score_overlap, 0)?;
        let combo_font = LegacyFontStore::build(tree, src, &cfg.combo_prefix, cfg.combo_overlap, 1)?;
        let score_entry_font = LegacyFontStore::build(tree, src, "scoreentry", 1.0, 2)?;
        let store = label;
        let pic = |name: &str, layer: usize| src.texture_in(layer, name).and_then(|i| Pic::from_image(i, store));

        // lazer: LegacyHealthDisplay.load: `var skin = source.FindProvider(s => getTexture(s, "bg") != null)`, every later lookup on it
        let mut health = HealthPics { bg: None, new_style: false, fill_frames: Vec::new(), fill_frame_length_ms: 1000.0 / 60.0, fill_animated: false, marker: None, ki: None, ki_danger: None, ki_danger2: None };
        if let Some(layer) = src.find_provider("scorebar-bg") {
            health.bg = pic("scorebar-bg", layer);
            health.marker = pic("scorebar-marker", layer);
            health.new_style = health.marker.is_some();
            // LegacyFill: `firstFrame = getTexture(skin, "colour-0")`: a numbered first frame makes an animation, else the plain image
            match src.animation_in(layer, "scorebar-colour") {
                Some(anim) if !anim.frames.is_empty() => {
                    health.fill_animated = true;
                    health.fill_frame_length_ms = anim.frame_length_ms;
                    health.fill_frames = anim.frames.into_iter().filter_map(|i| Pic::from_image(i, store)).collect();
                }
                _ => health.fill_frames.extend(pic("scorebar-colour", layer)),
            }
            if !health.new_style {
                health.ki = pic("scorebar-ki", layer);
                health.ki_danger = pic("scorebar-kidanger", layer);
                health.ki_danger2 = pic("scorebar-kidanger2", layer);
            }
        }
        // LegacyKeyCounterDisplay.LoadComplete / LegacyKeyCounter.load: `source.GetTexture`, through the whole chain
        let chain = |name: &str| src.texture(name).and_then(|i| Pic::from_image(i, store));
        Ok(LegacyHudSkin { score_font, combo_font, score_entry_font, health, key_background: chain("inputoverlay-background"), key: chain("inputoverlay-key"), key_text_colour: cfg.input_overlay_text })
    }
}

// ---- a skin in a folder ---------------------------------------------------------------------------------------------------

/// A folder of skin images: `name@2x.png` (scale 2) before `name.png` (scale 1), as lazer's `LegacySkin` looks them up. No `skin.ini`:
/// the settings are the defaults.
pub struct FolderSkin {
    dir: PathBuf,
    config: LegacyHudConfig,
}

impl FolderSkin {
    pub fn new(dir: impl AsRef<Path>) -> FolderSkin {
        FolderSkin { dir: dir.as_ref().to_path_buf(), config: LegacyHudConfig::default() }
    }

    fn load_file(&self, name: &str) -> Option<SkinImage> {
        for (suffix, scale) in [("@2x", 2.0), ("", 1.0)] {
            let stem = format!("{name}{suffix}");
            let Ok(bytes) = std::fs::read(self.dir.join(format!("{stem}.png"))) else { continue };
            let img = image::load_from_memory(&bytes).ok()?.to_rgba8();
            let (width, height) = img.dimensions();
            return Some(SkinImage { name: stem, width, height, scale, rgba: std::sync::Arc::from(img.into_raw().into_boxed_slice()) });
        }
        None
    }
}

impl LegacySkinSource for FolderSkin {
    fn layers(&self) -> usize {
        1
    }

    fn texture_in(&self, _layer: usize, name: &str) -> Option<SkinImage> {
        self.load_file(name)
    }

    fn animation_in(&self, layer: usize, name: &str) -> Option<SkinAnimation> {
        self.frames_in(layer, name, "-")
    }

    fn frames_in(&self, _layer: usize, name: &str, sep: &str) -> Option<SkinAnimation> {
        self.load_file(&format!("{name}{sep}0"))?;
        let mut frames = Vec::new();
        while let Some(f) = self.load_file(&format!("{name}{sep}{}", frames.len())) {
            frames.push(f);
        }
        Some(SkinAnimation { frames, frame_length_ms: 1000.0 / 60.0 })
    }

    fn is_default_layer(&self, _layer: usize) -> bool {
        true
    }

    fn config(&self) -> LegacyHudConfig {
        self.config.clone()
    }
}


/// Folders of skin images as a skin chain, the most specific first and lazer's classic skin last (what `SkinManager` builds for a user skin:
/// the user's skin, then `DefaultClassicSkin`). Each folder is one source: a piece is taken from the first source that has its picture.
pub struct FolderSkinStack {
    folders: Vec<FolderSkin>,
}

impl FolderSkinStack {
    /// `dirs`: the folders in lookup order; the last is taken for the classic skin.
    pub fn new(dirs: &[PathBuf]) -> FolderSkinStack {
        FolderSkinStack { folders: dirs.iter().map(FolderSkin::new).collect() }
    }
}

impl LegacySkinSource for FolderSkinStack {
    fn layers(&self) -> usize {
        self.folders.len()
    }

    fn texture_in(&self, layer: usize, name: &str) -> Option<SkinImage> {
        self.folders[layer].load_file(name)
    }

    fn animation_in(&self, layer: usize, name: &str) -> Option<SkinAnimation> {
        self.folders[layer].animation_in(0, name)
    }

    fn frames_in(&self, layer: usize, name: &str, sep: &str) -> Option<SkinAnimation> {
        self.folders[layer].frames_in(0, name, sep)
    }

    fn is_default_layer(&self, layer: usize) -> bool {
        layer + 1 == self.folders.len()
    }

    fn config(&self) -> LegacyHudConfig {
        self.folders[0].config()
    }
}
