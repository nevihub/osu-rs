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
    pub rgba: Vec<u8>,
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

    /// `ISkinSource.GetTexture(name)`: the first source that has it.
    fn texture(&self, name: &str) -> Option<SkinImage> {
        (0..self.layers()).find_map(|l| self.texture_in(l, name))
    }

    /// `ISkinSource.FindProvider(s => s.GetTexture(name) != null)`
    fn find_provider(&self, name: &str) -> Option<usize> {
        (0..self.layers()).find(|&l| self.texture_in(l, name).is_some())
    }
}

/// A picture of the HUD: one texture, or tiles of one that is too big for a texture atlas page.
// shortcut: osu-render registers UI pictures of at most 976 pixels on a side (framework: a bigger texture has no atlas and its own
// GPU texture), so `scorebar-bg@2x` (1390 px) and `scorebar-colour@2x` (1290 px), which most skins have, are cut into tiles side by side
// and drawn as a `Sprite` composite; a seam differs from lazer by the bilinear taps across it. Upgrade when osu-render draws pictures
// without an atlas (proposal for osu-render).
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
    pub fn from_image(img: &SkinImage, store: &str) -> Option<Pic> {
        const MAX_TILE: u32 = 960;
        let mut tiles = Vec::new();
        if img.width <= MAX_TILE && img.height <= MAX_TILE {
            tiles.push((Texture::from_rgba(&img.name, store, img.rgba.clone(), img.width, img.height, img.scale)?, img.width, RectF::new(0.0, 0.0, 1.0, 1.0)));
        } else if img.height <= MAX_TILE {
            // each tile carries one texel of its neighbours on the sides they touch (a gutter the sprite's texture rectangle leaves out), so
            // the bilinear taps at a seam read the same texels as the whole picture
            let max_interior = MAX_TILE - 2;
            let count = img.width.div_ceil(max_interior);
            let tile_w = img.width.div_ceil(count);
            let mut x = 0;
            while x < img.width {
                let w = tile_w.min(img.width - x);
                let left = u32::from(x > 0);
                let right = u32::from(x + w < img.width);
                let tw = left + w + right;
                let mut px = Vec::with_capacity((tw * img.height * 4) as usize);
                for row in 0..img.height {
                    let from = ((row * img.width + x - left) * 4) as usize;
                    px.extend_from_slice(&img.rgba[from..from + (tw * 4) as usize]);
                }
                let name = format!("{}#{}", img.name, tiles.len());
                let rect = RectF::new(-(left as f32) / w as f32, 0.0, tw as f32 / w as f32, 1.0);
                // a picture too big for the atlas has its own GPU texture in lazer, which clamps at the edges
                let image = osu_render::register_ui_image_in(osu_render::UiStore::Textures, Some(&name), px, tw, img.height, osu_render::Wrap::ClampToEdge, osu_render::Wrap::ClampToEdge)?;
                tiles.push((Texture::from_image(&name, store, image, tw, img.height, img.scale), w, rect));
                x += w;
            }
        } else {
            return None;
        }
        Some(Pic { width: img.width, height: img.height, scale: img.scale, name: img.name.clone(), tiles })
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
        let pic = |name: &str, layer: usize| src.texture_in(layer, name).and_then(|i| Pic::from_image(&i, store));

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
                    health.fill_frames = anim.frames.iter().filter_map(|i| Pic::from_image(i, store)).collect();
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
        let chain = |name: &str| src.texture(name).and_then(|i| Pic::from_image(&i, store));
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
            return Some(SkinImage { name: stem, width, height, scale, rgba: img.into_raw() });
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

