//! What the legacy HUD takes from a file skin, and the loader that turns it into textures and glyph stores.
//!
//! lazer: osu.Game/Skinning/LegacySkin.cs (`GetTexture`, `GetConfig`), osu.Game/Skinning/LegacySkinExtensions.cs
//! (`GetFontPrefix`, `GetFontOverlap`, `GetAnimation`), osu.Game/Skinning/LegacySpriteText.cs (`LegacyGlyphStore`).
//!
//! `osu-lazer` does not read skin files (that is `osu-skin`'s job): a host implements [`LegacySkinSource`] over its skin chain
//! (the user's skin, then lazer's built-in classic skin as the fallback) and [`LegacyHudSkin::load`] asks it for what the HUD needs.
//! [`FolderSkin`] is a plain folder of `name.png` / `name@2x.png` files (lazer's classic skin as `.assets/lazer-classic` has it), for
//! the headless checks.

use super::text::{adopt_font_stores, FontSlots, LegacyFontStore};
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
    /// `TextureAnimation.DefaultFrameLength`: with the config rate `1000f / AnimationFramerate`, else `1000f / frame
    /// count` (lazer: `LegacySkinExtensions.getFrameLength`); one frame is a `Sprite` with the 1000 / 60 default.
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

    /// Version of the individual skin before applying fallback settings.
    fn version_in(&self, _layer: usize) -> Option<f32> {
        self.field_config().version
    }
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

    /// The settings the pieces read from the one source that supplies their picture.
    fn source_config(&self, layer: usize) -> crate::legacy::LegacySourceConfig;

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
    pub fn load(tree: &mut impl FontSlots, src: &dyn LegacySkinSource, label: &str) -> Result<LegacyHudSkin, FontError> {
        let cfg = src.config();
        let score_font = LegacyFontStore::build(tree, src, &cfg.score_prefix, cfg.score_overlap, 0, None)?;
        let combo_font = LegacyFontStore::build(tree, src, &cfg.combo_prefix, cfg.combo_overlap, 1, None)?;
        let score_entry_font = LegacyFontStore::build(tree, src, "scoreentry", 1.0, 2, None)?;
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

    /// Puts the glyph stores this was read with (see [`FontSlots`]) into `tree`.
    pub fn adopt_fonts(&mut self, tree: &mut Tree, stores: Vec<(u32, osu_render::FontStore)>) {
        adopt_font_stores(tree, stores, [&mut self.score_font, &mut self.combo_font, &mut self.score_entry_font]);
    }
}

// ---- a skin in a folder ---------------------------------------------------------------------------------------------------

/// A folder's `skin.ini`, reduced to the keys the HUD and playfield read (`osu-skin`'s `LegacySkinDecoder` semantics: comment
/// stripping outside `[Metadata]`, `[Colours]` combo colours in file order, version template 1.0 / `latest` = 2.7).
// lazer: osu.Game/Skinning/LegacySkin.cs (ParseConfigurationStream), osu.Game/Beatmaps/Formats/LegacySkinDecoder.cs
#[derive(Default)]
struct FolderIni {
    version: Option<f64>,
    combos: Vec<[u8; 3]>,
    colours: std::collections::HashMap<String, [u8; 4]>,
    values: std::collections::HashMap<String, String>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum IniSection {
    General,
    Colours,
    Catch,
    Metadata,
    Other,
}

fn ini_byte(s: &str) -> Option<u8> {
    u8::try_from(s.trim().parse::<i64>().ok()?).ok()
}

fn ini_bool_value(v: &str) -> Option<bool> {
    let t = v.trim();
    if t.eq_ignore_ascii_case("true") {
        return Some(true);
    }
    if t.eq_ignore_ascii_case("false") {
        return Some(false);
    }
    t.parse::<i64>().ok().map(|i| i != 0)
}

impl FolderIni {
    fn get_str(&self, k: &str) -> Option<&str> {
        self.values.get(k).map(String::as_str)
    }
    fn get_bool(&self, k: &str) -> Option<bool> {
        self.values.get(k).and_then(|v| ini_bool_value(v))
    }
    fn get_f32(&self, k: &str) -> Option<f32> {
        self.values.get(k).and_then(|v| v.trim().parse().ok())
    }
    fn get_i32(&self, k: &str) -> Option<i32> {
        self.values.get(k).and_then(|v| v.trim().parse().ok())
    }
    fn colour(&self, k: &str) -> Option<Color4> {
        self.colours.get(k).map(|c| Color4::new(c[0] as f32 / 255.0, c[1] as f32 / 255.0, c[2] as f32 / 255.0, c[3] as f32 / 255.0))
    }
    fn handle_colour(&mut self, line: &str, allow_alpha: bool) {
        let (key, value) = match line.split_once(':') {
            Some((k, v)) => (k.trim(), v.trim()),
            None => (line.trim(), ""),
        };
        let parts: Vec<&str> = value.split(',').collect();
        if parts.len() != 3 && parts.len() != 4 {
            return;
        }
        let alpha = if allow_alpha && parts.len() == 4 {
            match ini_byte(parts[3]) {
                Some(a) => a,
                None => return,
            }
        } else {
            255
        };
        let (Some(r), Some(g), Some(b)) = (ini_byte(parts[0]), ini_byte(parts[1]), ini_byte(parts[2])) else { return };
        let is_combo = key.strip_prefix("Combo").and_then(|rest| rest.parse::<i64>().ok()).is_some_and(|i| (1..=8).contains(&i));
        if is_combo {
            self.combos.push([r, g, b]);
        } else {
            self.colours.insert(key.to_string(), [r, g, b, alpha]);
        }
    }

    /// This folder's `skin.ini` answers over `c` (the chain's fallback below it): only the keys the file sets.
    // lazer: LegacySkin.GetConfig (per-lookup: the first source that answers wins, `SkinManager.lookupWithFallback`)
    fn apply_hud(&self, c: &mut LegacyHudConfig) {
        if let Some(s) = self.get_str("ScorePrefix") {
            c.score_prefix = s.to_string();
        }
        if let Some(v) = self.get_f32("ScoreOverlap") {
            c.score_overlap = v;
        }
        if let Some(s) = self.get_str("ComboPrefix") {
            c.combo_prefix = s.to_string();
        }
        if let Some(v) = self.get_f32("ComboOverlap") {
            c.combo_overlap = v;
        }
        if let Some(v) = self.colour("InputOverlayText") {
            c.input_overlay_text = v;
        }
    }

    /// This folder's `skin.ini` answers over `c`: only the keys the file sets.
    fn apply_field(&self, c: &mut crate::legacy::LegacyFieldConfig) {
        if let Some(v) = self.version {
            c.version = Some(v as f32);
        }
        if let Some(s) = self.get_str("HitCirclePrefix") {
            c.hit_circle_prefix = s.to_string();
        }
        if let Some(v) = self.get_f32("HitCircleOverlap") {
            c.hit_circle_overlap = v;
        }
        if let Some(v) = self.get_bool("HitCircleOverlayAboveNumber").or_else(|| self.get_bool("HitCircleOverlayAboveNumer")) {
            c.overlay_above_number = v;
        }
        if !self.combos.is_empty() {
            c.combo_colours = self.combos.iter().map(|[r, g, b]| Color4::new(*r as f32 / 255.0, *g as f32 / 255.0, *b as f32 / 255.0, 1.0)).collect();
        }
        if let Some(v) = self.colour("SliderBorder") {
            c.slider_border = v;
        }
        if let Some(v) = self.colour("SliderTrackOverride") {
            c.slider_track_override = Some(v);
        }
        if let Some(v) = self.get_bool("SpinnerNoBlink") {
            c.spinner_no_blink = v;
        }
        if let Some(v) = self.colour("SpinnerBackground") {
            c.spinner_background = v;
        }
        if let Some(s) = self.get_str("ScorePrefix") {
            c.score_prefix = s.to_string();
        }
        if let Some(v) = self.get_f32("ScoreOverlap") {
            c.score_overlap = v;
        }
        if let Some(v) = self.get_bool("CursorExpand") {
            c.cursor_expand = v;
        }
        if let Some(v) = self.colour("StarBreakAdditive") {
            c.star_break_additive = v;
        }
    }
}

fn parse_folder_ini(bytes: &[u8]) -> FolderIni {
    let bytes = bytes.strip_prefix(&[0xEF, 0xBB, 0xBF]).unwrap_or(bytes);
    let text = String::from_utf8_lossy(bytes).into_owned();
    let mut ini = FolderIni { version: Some(1.0), ..Default::default() };
    let mut section = IniSection::General;
    for raw in text.split(['\n', '\r']) {
        // lazer LegacyDecoder.ShouldSkipLine
        let trimmed_start = raw.trim_start();
        if trimmed_start.is_empty() || trimmed_start.starts_with("//") {
            continue;
        }
        let stripped = if section != IniSection::Metadata {
            match raw.find("//") {
                Some(i) if i > 0 => &raw[..i],
                _ => raw,
            }
        } else {
            raw
        };
        let line = stripped.trim_end();
        if line.starts_with('[') && line.ends_with(']') && line.len() >= 2 {
            section = match &line[1..line.len() - 1] {
                "General" => IniSection::General,
                "Colours" => IniSection::Colours,
                "CatchTheBeat" => IniSection::Catch,
                "Metadata" => IniSection::Metadata,
                "Editor" | "Difficulty" | "Events" | "TimingPoints" | "HitObjects" | "Variables" | "Fonts" | "Mania" => IniSection::Other,
                _ => IniSection::General,
            };
            continue;
        }
        match section {
            IniSection::Colours => ini.handle_colour(line, false),
            IniSection::Catch => ini.handle_colour(line, true),
            _ => {
                let (key, value) = match line.split_once(':') {
                    Some((k, v)) => (k.trim(), v.trim()),
                    None => (line.trim(), ""),
                };
                if section == IniSection::General {
                    match key {
                        "Name" | "Author" => continue,
                        "Version" => {
                            if value == "latest" {
                                ini.version = Some(2.7);
                            } else if !value.is_empty() && value.bytes().all(|b| b.is_ascii_digit() || b == b'.') && value.matches('.').count() <= 1 && value.bytes().any(|b| b.is_ascii_digit()) {
                                ini.version = value.parse().ok();
                            }
                            continue;
                        }
                        _ => {}
                    }
                }
                if !key.is_empty() {
                    ini.values.insert(key.to_string(), value.to_string());
                }
            }
        }
    }
    ini
}

/// A folder of skin images: `name@2x.png` (scale 2) before `name.png` (scale 1), as lazer's `LegacySkin` looks them up. The folder's
/// `skin.ini`, when it has one, answers the HUD and playfield settings (`GetConfig` per key over lazer's classic defaults).
pub struct FolderSkin {
    dir: PathBuf,
    ini: Option<FolderIni>,
}

impl FolderSkin {
    pub fn new(dir: impl AsRef<Path>) -> FolderSkin {
        let dir = dir.as_ref().to_path_buf();
        let ini = std::fs::read(dir.join("skin.ini")).ok().map(|b| parse_folder_ini(&b));
        FolderSkin { dir, ini }
    }

    fn load_file(&self, name: &str) -> Option<SkinImage> {
        // lazer: LegacySkin.GetTexture resolves the component name in the skin's file store, whose names use '/' separators; a
        // skin.ini font prefix may carry either separator (e.g. `ScorePrefix: num\berlin`, `HitCirclePrefix: fonts/default`).
        let name = name.replace('\\', "/");
        let name = name.trim_start_matches('/');
        for (suffix, scale) in [("@2x", 2.0), ("", 1.0)] {
            let stem = format!("{name}{suffix}");
            let Ok(bytes) = std::fs::read(self.dir.join(format!("{stem}.png"))) else { continue };
            let img = image::load_from_memory(&bytes).ok()?.into_rgba8();
            let (width, height) = img.dimensions();
            return Some(SkinImage { name: stem, width, height, scale, rgba: std::sync::Arc::from(img.into_raw().into_boxed_slice()) });
        }
        None
    }

    fn hud_config(&self) -> LegacyHudConfig {
        let mut c = LegacyHudConfig::default();
        if let Some(ini) = &self.ini {
            ini.apply_hud(&mut c);
        }
        c
    }

    /// `classic`: the folder is lazer's classic skin, whose settings are made in code.
    fn source_config(&self, classic: bool) -> crate::legacy::LegacySourceConfig {
        use crate::legacy::LegacySourceConfig;
        let base = if classic { LegacySourceConfig::classic() } else { LegacySourceConfig::default() };
        let Some(ini) = &self.ini else { return base };
        LegacySourceConfig {
            slider_ball: ini.colour("SliderBall").unwrap_or(base.slider_ball),
            allow_slider_ball_tint: ini.get_bool("AllowSliderBallTint").unwrap_or(base.allow_slider_ball_tint),
            cursor_rotate: ini.get_bool("CursorRotate").unwrap_or(base.cursor_rotate),
            cursor_centre: ini.get_bool("CursorCentre").unwrap_or(base.cursor_centre),
            cursor_trail_rotate: ini.get_bool("CursorTrailRotate").unwrap_or(base.cursor_trail_rotate),
        }
    }

    fn field_config(&self) -> crate::legacy::LegacyFieldConfig {
        let mut c = crate::legacy::LegacyFieldConfig::default();
        if let Some(ini) = &self.ini {
            ini.apply_field(&mut c);
        }
        c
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
        let mut frames = Vec::new();
        while let Some(f) = self.load_file(&format!("{name}{sep}{}", frames.len())) {
            frames.push(f);
        }
        if frames.is_empty() {
            return None;
        }
        // lazer: LegacySkinExtensions.getFrameLength(applyConfigFrameRate: true): the providing source's
        // positive `AnimationFramerate`, else `1000f / frame count`; one frame is a `Sprite` (the 60 fps default).
        let frame_length_ms = if frames.len() == 1 {
            1000.0 / 60.0
        } else if let Some(rate) = self.ini.as_ref().and_then(|ini| ini.get_i32("AnimationFramerate")).filter(|rate| *rate > 0) {
            f64::from(1000.0f32 / rate as f32)
        } else {
            f64::from(1000.0f32 / frames.len() as f32)
        };
        Some(SkinAnimation { frames, frame_length_ms })
    }

    fn is_default_layer(&self, _layer: usize) -> bool {
        true
    }

    fn config(&self) -> LegacyHudConfig {
        self.hud_config()
    }

    fn field_config(&self) -> crate::legacy::LegacyFieldConfig {
        self.field_config()
    }

    fn source_config(&self, _layer: usize) -> crate::legacy::LegacySourceConfig {
        self.source_config(true)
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
    fn version_in(&self, layer: usize) -> Option<f32> {
        self.folders[layer].field_config().version
    }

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

    fn source_config(&self, layer: usize) -> crate::legacy::LegacySourceConfig {
        self.folders[layer].source_config(self.is_default_layer(layer))
    }

    /// lazer: `ISkinSource.GetConfig` over the chain (`SkinManager.lookupWithFallback`): the last folder's answers first, then each
    /// more specific folder's over them, per key.
    fn config(&self) -> LegacyHudConfig {
        let mut c = LegacyHudConfig::default();
        for folder in self.folders.iter().rev() {
            if let Some(ini) = &folder.ini {
                ini.apply_hud(&mut c);
            }
        }
        c
    }

    fn field_config(&self) -> crate::legacy::LegacyFieldConfig {
        let mut c = crate::legacy::LegacyFieldConfig::default();
        for folder in self.folders.iter().rev() {
            if let Some(ini) = &folder.ini {
                ini.apply_field(&mut c);
            }
        }
        c
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn animation_folder(label: &str, ini: Option<&str>, frames: &[&str]) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("osu-rs-folder-animation-{}-{label}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("temp skin folder");
        if let Some(ini) = ini {
            std::fs::write(dir.join("skin.ini"), ini).expect("skin.ini");
        }
        for frame in frames {
            image::RgbaImage::from_pixel(4, 4, image::Rgba([255; 4])).save(dir.join(format!("{frame}.png"))).expect("frame");
        }
        dir
    }

    #[test]
    fn folder_animations_use_the_layer_rate_or_the_frame_count_like_lazer() {
        let names = ["followpoint-0", "followpoint-1", "followpoint-2"];
        let mut dirs = Vec::new();
        let mut check = |label: &str, ini: Option<&str>, frames: &[&str], expected: f64| {
            let dir = animation_folder(label, ini, frames);
            let skin = FolderSkin::new(&dir);
            let animation = skin.animation_in(0, "followpoint").expect("numbered frames");
            assert_eq!(animation.frames.len(), frames.len(), "{label}");
            assert_eq!(animation.frame_length_ms, expected, "{label}");
            assert_eq!(skin.frames_in(0, "followpoint", "-").expect("frames").frame_length_ms, expected, "{label}");
            dirs.push(dir);
        };
        // `LegacySkinExtensions.getFrameLength(applyConfigFrameRate: true)`: no rate -> `1000f / frame count`.
        check("count", Some("[General]\n"), &names, f64::from(1000.0f32 / 3.0));
        // A positive `AnimationFramerate` wins, as `1000f / rate` (float division widened to double).
        check("rate", Some("[General]\nAnimationFramerate: 20\n"), &names, 50.0);
        check("rate60", Some("[General]\nAnimationFramerate: 60\n"), &names, f64::from(1000.0f32 / 60.0f32));
        // Zero and negative fall back to the frame count.
        check("zero", Some("[General]\nAnimationFramerate: 0\n"), &names, f64::from(1000.0f32 / 3.0));
        check("negative", Some("[General]\nAnimationFramerate: -5\n"), &names, f64::from(1000.0f32 / 3.0));
        // One frame is a `Sprite`; the length is the 60 fps placeholder.
        check("single", Some("[General]\nAnimationFramerate: 20\n"), &names[..1], 1000.0 / 60.0);
        for dir in dirs {
            let _ = std::fs::remove_dir_all(dir);
        }
    }
}
