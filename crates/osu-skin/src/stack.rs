//! The lookup chain: the user's skin, then an optional fallback skin (lazer's `DefaultClassicSkin`).
//!
//! lazer: SkinManager.AllSources yields `CurrentSkin`, then `DefaultClassicSkin` (when the current skin is a
//! `LegacySkin`), then the Triangles skin. In gameplay each source is wrapped by `OsuLegacySkinTransformer`
//! and `RulesetSkinProvidingContainer` asks the sources one after another, first answer wins.
//! This stack is the first two links; whatever neither answers is what lazer draws with its own non-skin
//! pieces (Triangles), which the drawing code owns.

use crate::ini::{Colour, SkinConfig};
use crate::skin::Skin;
use crate::sound::{HitSample, Sample};
use crate::texture::Texture;
use crate::SkinError;
use std::sync::Arc;

pub type Tex = Arc<Texture>;

/// A value together with the layer that supplied it (0 = user skin, 1 = fallback).
#[derive(Debug, Clone, PartialEq)]
pub struct Located<T> {
    pub layer: usize,
    pub value: T,
}

/// lazer: LegacySkinExtensions.GetAnimation / GetTextures arguments.
#[derive(Debug, Clone, Copy)]
pub struct AnimationSpec<'a> {
    /// Base name, e.g. `followpoint`.
    pub name: &'a str,
    /// Look for numbered frames `name<sep>0`, `name<sep>1`, ... before the plain `name`.
    pub animatable: bool,
    pub looping: bool,
    /// Use `AnimationFramerate` of the providing skin (else 60 fps).
    pub apply_config_frame_rate: bool,
    /// `-` for most names, empty for `sliderb`.
    pub separator: &'a str,
    pub frame_length_ms: Option<f64>,
    /// Display-size cap (see [`Texture::with_max_size`]).
    pub max_size: Option<(f32, f32)>,
}

impl<'a> AnimationSpec<'a> {
    /// lazer's `GetAnimation(name, animatable, looping)` defaults.
    pub fn new(name: &'a str, animatable: bool, looping: bool) -> Self {
        AnimationSpec {
            name,
            animatable,
            looping,
            apply_config_frame_rate: false,
            separator: "-",
            frame_length_ms: None,
            max_size: None,
        }
    }
}

/// The frames lazer would build for one element.
#[derive(Debug, Clone)]
pub struct Animation {
    /// The layer whose files supplied every frame (lazer takes all frames from the first skin that has the element).
    pub layer: usize,
    pub frames: Vec<Tex>,
    /// Milliseconds per frame; `None` for a single image (lazer returns a plain `Sprite`).
    pub frame_length_ms: Option<f64>,
    pub looping: bool,
}

/// lazer: LegacyFont.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Font {
    ScoreEntry,
    Score,
    Combo,
    HitCircle,
}

/// What `LegacySpriteText` needs for one font.
#[derive(Debug, Clone, PartialEq)]
pub struct FontSpec {
    pub prefix: String,
    /// Positive brings glyphs closer together (lazer `Spacing = -overlap`).
    pub overlap: f32,
}

/// lazer: LegacySpriteText.LegacyGlyphStore.getLookupName (character -> glyph file suffix).
pub fn glyph_lookup_name(c: char) -> String {
    match c {
        ',' => "comma".into(),
        '.' => "dot".into(),
        '%' => "percent".into(),
        '\u{ebd9}' => "pp".into(), // LegacySpriteText.PP_SUFFIX_CHAR
        other => other.to_string(),
    }
}

/// What the beatmap's own skin (layer 0 when present) may answer.
/// lazer: `BeatmapSkinProvidingContainer`: `AllowTextureLookup`, `AllowDrawableLookup` and `AllowConfigurationLookup` are `BeatmapSkins`,
/// `AllowColourLookup` is `BeatmapColours` (global, combo and custom colours).
#[derive(Debug, Clone, Copy)]
struct MapGate {
    skins: bool,
    colours: bool,
}

/// The beatmap's own skin (optional, first), the user skin and the optional fallback.
#[derive(Debug)]
pub struct SkinStack {
    layers: Vec<Skin>,
    map: Option<MapGate>,
}

impl SkinStack {
    pub fn new(user: Skin, fallback: Option<Skin>) -> Self {
        let mut layers = vec![user];
        layers.extend(fallback);
        SkinStack { layers, map: None }
    }

    /// Puts the beatmap's own skin in front of the user's (lazer: `BeatmapSkinProvidingContainer` over `RulesetSkinProvidingContainer`,
    /// `LegacyBeatmapSkin`). `skins` is `OsuSetting.BeatmapSkins` (pictures and settings), `colours` is `OsuSetting.BeatmapColours`.
    /// With both off the map's skin is not added at all. The map's version setting is never used (`LegacyBeatmapSkin.GetConfig`) and its
    /// combo colours are left to the caller (they come with `ComboIndexWithOffsets`).
    pub fn with_beatmap(mut self, map: Skin, skins: bool, colours: bool) -> Self {
        if (skins || colours) && self.map.is_none() {
            self.layers.insert(0, map);
            self.map = Some(MapGate { skins, colours });
        }
        self
    }

    /// 1 when the beatmap's skin is layer 0, else 0: the user skin's layer.
    pub fn user_layer(&self) -> usize {
        usize::from(self.map.is_some())
    }

    /// Whether layer `i` is the beatmap's own skin.
    pub fn is_map_layer(&self, i: usize) -> bool {
        self.map.is_some() && i == 0
    }

    /// Whether layer `i` may answer pictures, animations and drawables (false for the beatmap's skin with `BeatmapSkins` off).
    pub fn serves_textures(&self, i: usize) -> bool {
        !self.is_map_layer(i) || self.map.is_some_and(|m| m.skins)
    }

    fn serves_colours(&self, i: usize) -> bool {
        !self.is_map_layer(i) || self.map.is_some_and(|m| m.colours)
    }

    /// Drops every layer's decoded pictures (see `Skin::clear_cache`).
    pub fn clear_cache(&self) {
        for s in &self.layers {
            s.clear_cache();
        }
    }

    /// Drops the pixels of every layer's decoded pictures (see `Skin::drop_pixels`).
    pub fn drop_pixels(&self) {
        self.layers.iter().for_each(Skin::drop_pixels);
    }

    /// Drops one decoded picture from every layer (see `Skin::evict_texture`).
    pub fn evict_texture(&self, t: &Tex) {
        for s in &self.layers {
            s.evict_texture(t);
        }
    }

    /// What every layer's decode cache holds: entries, and decoded pixel bytes.
    pub fn cache_stats(&self) -> (usize, usize) {
        self.layers.iter().map(|s| s.cache_stats()).fold((0, 0), |(n, b), (n1, b1)| (n + n1, b + b1))
    }

    pub fn layers(&self) -> &[Skin] {
        &self.layers
    }
    pub fn layer(&self, i: usize) -> &Skin {
        &self.layers[i]
    }
    pub fn user(&self) -> &Skin {
        &self.layers[self.user_layer()]
    }
    pub fn fallback(&self) -> Option<&Skin> {
        self.layers.get(self.user_layer() + 1)
    }

    // ---- textures ----------------------------------------------------------------------------------------

    /// Chain lookup of one image (what `ISkinSource.GetTexture` does): the first layer that has it.
    pub fn texture(&self, name: &str) -> Result<Option<Located<Tex>>, SkinError> {
        for (layer, s) in self.layers.iter().enumerate().filter(|(l, _)| self.serves_textures(*l)) {
            if let Some(value) = s.texture(name)? {
                return Ok(Some(Located { layer, value }));
            }
        }
        Ok(None)
    }

    /// lazer: `ISkinSource.FindProvider(s => s.GetTexture(name) != null)`: the first layer that has the image.
    pub fn find_provider(&self, name: &str) -> Result<Option<usize>, SkinError> {
        Ok(self.texture(name)?.map(|l| l.layer))
    }

    /// lazer: GetAnimation on a single skin (an `ISkin` such as a transformer or `LegacySkin` itself): frames and
    /// the single image come from that one skin only; there is no fallback to another layer.
    pub fn animation_in_layer(&self, layer: usize, spec: &AnimationSpec) -> Result<Option<Animation>, SkinError> {
        if !self.serves_textures(layer) {
            return Ok(None);
        }
        let skin = &self.layers[layer];
        let cap = |t: Tex| -> Tex {
            match spec.max_size {
                Some(m) => {
                    if t.display_width() <= m.0 && t.display_height() <= m.1 {
                        t
                    } else {
                        Arc::new(t.with_max_size(m))
                    }
                }
                None => t,
            }
        };
        let mut frames: Vec<Tex> = Vec::new();
        if spec.animatable {
            let mut i = 0;
            while let Some(t) = skin.texture(&format!("{}{}{}", spec.name, spec.separator, i))? {
                frames.push(cap(t));
                i += 1;
            }
        }
        if frames.is_empty()
            && let Some(t) = skin.texture(spec.name)?
        {
            frames.push(cap(t));
        }
        Ok(match frames.len() {
            0 => None,
            1 => Some(Animation { layer, frames, frame_length_ms: None, looping: spec.looping }),
            n => {
                let len = spec.frame_length_ms.unwrap_or_else(|| frame_length(skin.config(), spec.apply_config_frame_rate, n));
                Some(Animation { layer, frames, frame_length_ms: Some(len), looping: spec.looping })
            }
        })
    }

    /// First layer (in order) whose own answer to `gate` is `Some`. Used for the per-skin `GetDrawableComponent` gates.
    pub(crate) fn first_layer<T>(
        &self,
        mut f: impl FnMut(usize, &Skin) -> Result<Option<T>, SkinError>,
    ) -> Result<Option<Located<T>>, SkinError> {
        for (layer, s) in self.layers.iter().enumerate().filter(|(l, _)| self.serves_textures(*l)) {
            if let Some(value) = f(layer, s)? {
                return Ok(Some(Located { layer, value }));
            }
        }
        Ok(None)
    }

    // ---- configuration chain -------------------------------------------------------------------------------

    /// lazer: the first skin source whose `GetConfig` answers (`ISkinSource.GetConfig`).
    pub fn config<T>(&self, f: impl Fn(&SkinConfig) -> Option<T>) -> Option<Located<T>> {
        self.layers.iter().enumerate().filter(|(l, _)| self.serves_textures(*l)).find_map(|(layer, s)| f(s.config()).map(|value| Located { layer, value }))
    }

    /// lazer `LegacySetting.Version` through the chain: the user skin always answers.
    pub fn version(&self) -> f64 {
        self.layers[self.user_layer()].config().version()
    }

    pub fn cursor_expand(&self) -> bool {
        self.config(|c| c.cursor_expand()).map(|l| l.value).unwrap_or(true)
    }
    pub fn cursor_rotate(&self) -> bool {
        self.config(|c| c.cursor_rotate()).map(|l| l.value).unwrap_or(true)
    }
    pub fn cursor_centre(&self) -> bool {
        self.config(|c| c.cursor_centre()).map(|l| l.value).unwrap_or(true)
    }
    pub fn spinner_frequency_modulate(&self) -> bool {
        self.config(|c| c.spinner_frequency_modulate()).map(|l| l.value).unwrap_or(true)
    }

    // ---- colours ---------------------------------------------------------------------------------------------

    /// lazer: SkinCustomColourLookup through the chain: the first layer with that `[Colours]` key.
    pub fn custom_colour(&self, key: &str) -> Option<Located<Colour>> {
        self.layers.iter().enumerate().filter(|(l, _)| self.serves_colours(*l)).find_map(|(layer, s)| s.config().colour(key).map(|value| Located { layer, value }))
    }
    /// `SliderBorder`, white when no skin sets it. lazer: LegacySliderBody.GetBorderColour.
    pub fn slider_border(&self) -> Colour {
        self.custom_colour("SliderBorder").map(|l| l.value).unwrap_or(Colour::WHITE)
    }
    /// `SliderTrackOverride`; `None` means "use the combo colour". The track is drawn at alpha 0.7 either way.
    pub fn slider_track_override(&self) -> Option<Colour> {
        self.custom_colour("SliderTrackOverride").map(|l| l.value)
    }
    /// `SpinnerBackground`, 100,100,100 when no skin sets it. lazer: LegacyOldStyleSpinner (line 44).
    pub fn spinner_background(&self) -> Colour {
        self.custom_colour("SpinnerBackground").map(|l| l.value).unwrap_or(Colour::new(100, 100, 100, 255))
    }
    /// `StarBreakAdditive`, 255,182,193 when no skin sets it. lazer: LegacyCursorParticles (line 46).
    pub fn star_break_additive(&self) -> Colour {
        self.custom_colour("StarBreakAdditive").map(|l| l.value).unwrap_or(Colour::new(255, 182, 193, 255))
    }
    /// lazer: `SkinComboColourLookup` -> `GetComboColour`: the user skin always answers
    /// (its own colours, or lazer's four defaults), so the fallback never supplies combo colours.
    pub fn combo_colour(&self, index: usize) -> Colour {
        self.layers[self.user_layer()..]
            .iter()
            .find_map(|s| s.config().combo_colour(index))
            .expect("the user skin always has combo colours (its own or the defaults)")
    }
    /// The whole list the user skin cycles through.
    pub fn combo_colours(&self) -> &[Colour] {
        self.layers[self.user_layer()].config().combo_colours().expect("the user skin always has combo colours")
    }

    // ---- fonts ------------------------------------------------------------------------------------------------

    /// lazer: LegacySkinExtensions.GetFontPrefix + GetFontOverlap on the skin source (chain config).
    pub fn font(&self, font: Font) -> FontSpec {
        let s = |f: fn(&SkinConfig) -> Option<&str>, default: &str| -> String {
            self.layers.iter().enumerate().filter(|(i, _)| self.serves_textures(*i)).find_map(|(_, l)| f(l.config())).unwrap_or(default).to_string()
        };
        let o = |f: fn(&SkinConfig) -> Option<f32>, default: f32| -> f32 {
            self.layers.iter().enumerate().filter(|(i, _)| self.serves_textures(*i)).find_map(|(_, l)| f(l.config())).unwrap_or(default)
        };
        match font {
            Font::ScoreEntry => FontSpec { prefix: "scoreentry".into(), overlap: 1.0 },
            Font::Score => FontSpec { prefix: s(SkinConfig::score_prefix, "score"), overlap: o(SkinConfig::score_overlap, 0.0) },
            Font::Combo => FontSpec { prefix: s(SkinConfig::combo_prefix, "score"), overlap: o(SkinConfig::combo_overlap, 0.0) },
            Font::HitCircle => {
                FontSpec { prefix: s(SkinConfig::hit_circle_prefix, "default"), overlap: o(SkinConfig::hit_circle_overlap, -2.0) }
            }
        }
    }

    /// The prefix a single layer uses for a font (its own `skin.ini` only). lazer: `ISkin.GetFontPrefix` on a transformer.
    pub fn font_prefix_in_layer(&self, layer: usize, font: Font) -> String {
        let c = self.layers[layer].config();
        match font {
            Font::ScoreEntry => "scoreentry".into(),
            Font::Score => c.score_prefix().unwrap_or("score").into(),
            Font::Combo => c.combo_prefix().unwrap_or("score").into(),
            Font::HitCircle => c.hit_circle_prefix().unwrap_or("default").into(),
        }
    }

    /// lazer: `ISkin.HasFont` on one layer (its own prefix, its own `<prefix>-0` image).
    pub fn has_font_in_layer(&self, layer: usize, font: Font) -> Result<bool, SkinError> {
        if !self.serves_textures(layer) {
            return Ok(false);
        }
        let prefix = self.font_prefix_in_layer(layer, font);
        Ok(self.layers[layer].texture(&format!("{prefix}-0"))?.is_some())
    }

    /// lazer: `ISkinSource.HasFont`: `<prefix>-0` found anywhere in the chain.
    pub fn has_font(&self, font: Font) -> Result<bool, SkinError> {
        let prefix = self.font(font).prefix;
        Ok(self.texture(&format!("{prefix}-0"))?.is_some())
    }

    /// lazer: LegacyGlyphStore.Get: the image `<prefix>-<name>` (chain lookup), optionally capped to a display size.
    pub fn glyph(&self, prefix: &str, c: char, max_size: Option<(f32, f32)>) -> Result<Option<Located<Tex>>, SkinError> {
        let name = format!("{}-{}", prefix, glyph_lookup_name(c));
        Ok(self.texture(&name)?.map(|l| match max_size {
            Some(m) if l.value.display_width() > m.0 || l.value.display_height() > m.1 => {
                Located { layer: l.layer, value: Arc::new(l.value.with_max_size(m)) }
            }
            _ => l,
        }))
    }

    // ---- samples ----------------------------------------------------------------------------------------------

    /// lazer: the sample sources in order; the first layer that answers wins.
    pub fn sample(&self, lookup_names: &[&str]) -> Result<Option<Located<Sample>>, SkinError> {
        // the beatmap's own samples are asked by the sound plan (`BeatmapHitsounds`), not here
        self.layers[self.user_layer()..].iter().enumerate().find_map(|(i, s)| s.sample(lookup_names).transpose().map(|r| r.map(|value| Located { layer: i + self.user_layer(), value }))).transpose()
    }

    /// lazer: hit samples through each layer's `LegacySkinTransformer.GetSample`.
    pub fn hit_sample(&self, hit: &HitSample) -> Result<Option<Located<Sample>>, SkinError> {
        self.layers[self.user_layer()..].iter().enumerate().find_map(|(i, s)| s.hit_sample_with_layering(hit).transpose().map(|r| r.map(|value| Located { layer: i + self.user_layer(), value }))).transpose()
    }
}

/// lazer: LegacySkinExtensions.getFrameLength.
pub(crate) fn frame_length(config: &SkinConfig, apply_config_frame_rate: bool, texture_count: usize) -> f64 {
    if apply_config_frame_rate {
        if let Some(rate) = config.animation_framerate().filter(|r| *r > 0) {
            return (1000.0f32 / rate as f32) as f64;
        }
        return (1000.0f32 / texture_count as f32) as f64;
    }
    1000.0 / 60.0
}
