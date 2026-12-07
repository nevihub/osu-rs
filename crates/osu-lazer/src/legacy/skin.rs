//! What the osu! ruleset's legacy skin pieces take from a file skin: the settings `OsuLegacySkinTransformer` and the pieces read, and
//! the textures they look up, resolved once per skin.
//!
//! lazer: osu.Game.Rulesets.Osu/Skinning/Legacy/OsuLegacySkinTransformer.cs, osu.Game/Skinning/LegacySkin.cs (`GetTexture`,
//! `GetConfig`), osu.Game/Skinning/LegacySkinExtensions.cs (`WithMaximumSize`, `GetAnimation`).
//!
//! `osu-lazer` does not read skin files: the host implements `LegacySkinSource` (the HUD's trait) over its skin chain and
//! [`LegacyFieldSkin::load`] asks it for what the playfield needs.

use crate::hud::legacy::text::LegacyFontStore;
use crate::hud::legacy::{LegacySkinSource, SkinImage};
use osu_render::FontError;
use osu_ui::{v2, Color4, Texture, Tree, Vec2};

/// `OsuHitObject.OBJECT_RADIUS`
const OBJECT_RADIUS: f32 = 64.0;

/// The settings of the playfield pieces, already resolved over the skin chain (`LegacySkin.GetConfig`).
#[derive(Clone, Debug, PartialEq)]
pub struct LegacyFieldConfig {
    /// `SkinConfiguration.LegacySetting.Version` (`LegacyVersion`); `None` when the skin has none.
    pub version: Option<f32>,
    /// `GetFontPrefix(LegacyFont.HitCircle)`: `HitCirclePrefix`, or `default`.
    pub hit_circle_prefix: String,
    /// `GetFontOverlap(LegacyFont.HitCircle)`: `HitCircleOverlap`, or -2.
    pub hit_circle_overlap: f32,
    /// `OsuSkinConfiguration.HitCircleOverlayAboveNumber` (default true).
    pub overlay_above_number: bool,
    /// `SkinConfiguration.ComboColours`: the skin's own, else lazer's default four.
    pub combo_colours: Vec<Color4>,
}

impl Default for LegacyFieldConfig {
    /// lazer's `DefaultLegacySkin` (the classic skin): no `skin.ini`, `LegacyVersion` 2.7.
    fn default() -> Self {
        LegacyFieldConfig {
            version: Some(2.7),
            hit_circle_prefix: "default".to_string(),
            hit_circle_overlap: -2.0,
            overlay_above_number: true,
            combo_colours: crate::argon::colour::triangles_combo_colours().to_vec(),
        }
    }
}

/// One circle piece's pictures: the circle and its overlay (`{name}` and `{name}overlay`).
#[derive(Clone)]
pub struct CirclePics {
    pub circle: Option<Texture>,
    pub overlay: Option<Texture>,
}

/// The judgement textures of one `HitResult`: `GetAnimation(name, animatable: true, looping: false)`, and the particle picture.
#[derive(Clone)]
pub struct JudgementPics {
    /// One texture, or the numbered frames `name-0`, `name-1`, ...
    pub frames: Vec<Texture>,
    pub frame_length_ms: f64,
    pub particle: Option<Texture>,
}

/// `ISkin.GetTexture` result as a texture; `None` when osu-render cannot take it.
pub fn texture_of(img: &SkinImage, store: &str) -> Option<Texture> {
    Texture::from_rgba(&img.name, store, img.rgba.clone(), img.width, img.height, img.scale)
}

/// lazer: LegacySkinExtensions.WithMaximumSize: a texture whose display size exceeds `max` is cropped around its centre, per axis
/// (the crop is made on the pixels; `ScaleAdjust` stays).
pub fn with_maximum_size(img: &SkinImage, max: Vec2) -> SkinImage {
    let (dw, dh) = (img.width as f32 / img.scale, img.height as f32 / img.scale);
    if dw <= max.x && dh <= max.y {
        return img.clone();
    }
    let (mx, my) = (max.x * img.scale, max.y * img.scale);
    let (nw, nh) = ((img.width as f32).min(mx), (img.height as f32).min(my));
    // `texture.Crop(new RectangleF(w / 2 - nw / 2, h / 2 - nh / 2, nw, nh))`: the rectangle's integer part
    let x0 = (img.width as f32 / 2.0 - nw / 2.0) as u32;
    let y0 = (img.height as f32 / 2.0 - nh / 2.0) as u32;
    let (cw, ch) = ((nw as u32).max(1).min(img.width - x0), (nh as u32).max(1).min(img.height - y0));
    let mut rgba = Vec::with_capacity((cw * ch * 4) as usize);
    for row in 0..ch {
        let from = (((y0 + row) * img.width + x0) * 4) as usize;
        rgba.extend_from_slice(&img.rgba[from..from + (cw * 4) as usize]);
    }
    SkinImage { name: img.name.clone(), width: cw, height: ch, scale: img.scale, rgba }
}

/// The pictures and settings of the osu! ruleset's legacy pieces of one file skin. Built once per skin; every play's playfield takes it.
#[derive(Clone)]
pub struct LegacyFieldSkin {
    pub config: LegacyFieldConfig,
    /// The texture store name the textures carry (`skin:<name>`).
    pub store: String,
    /// `hitcircle` / `hitcircleoverlay`, `sliderstartcircle`, `sliderendcircle` with their overlays: each looked up on the skin that
    /// provides `hitcircle`, falling back to `hitcircle` itself (`LegacyMainCirclePiece.load`).
    pub hit_circle: CirclePics,
    pub slider_start: CirclePics,
    pub slider_end: CirclePics,
    /// `approachcircle` cropped to `OBJECT_DIMENSIONS * 2` (`LegacyApproachCircle.load`).
    pub approach_circle: Option<Texture>,
    /// `GetTexture("hitcircle") != null`
    pub has_hit_circle: bool,
    /// The hit circle numbers (`LegacyFont.HitCircle`); `None` when the skin has no `{prefix}-0`.
    pub number_font: Option<LegacyFontStore>,
    /// `lighting` (`SkinnableLighting`)
    pub lighting: Option<Texture>,
    /// The judgements by `HitResult` name (`Miss`, `Meh`, `Ok`, `Great`, `LargeTickMiss`, `IgnoreMiss`).
    pub judgements: Vec<(&'static str, JudgementPics)>,
    /// `sliderpoint30` (`LargeTickHit`) and `sliderpoint10` (`SliderTailHit`) of a skin older than version 2 (`getSliderPointTexture`).
    pub slider_point_30: Option<Texture>,
    pub slider_point_10: Option<Texture>,
}

impl LegacyFieldSkin {
    /// Reads everything the playfield pieces need from `src`; the hit circle number glyphs go into `tree` as a font store.
    pub fn load(tree: &mut Tree, src: &dyn LegacySkinSource, label: &str) -> Result<LegacyFieldSkin, FontError> {
        let config = src.field_config();
        let store = label;
        // `OsuHitObject.OBJECT_DIMENSIONS * 2`
        let max_object = v2(OBJECT_RADIUS * 4.0, OBJECT_RADIUS * 4.0);
        let tex = |name: &str, max: Option<Vec2>| src.texture(name).and_then(|i| texture_of(&max.map_or(i.clone(), |m| with_maximum_size(&i, m)), store));

        // lazer: LegacyMainCirclePiece.load: the prefix is used when the provider of `hitcircle` has it
        let provider = src.find_provider("hitcircle");
        let pics = |prefix: &str| -> CirclePics {
            let has_prefix = |p: &str| match provider {
                Some(l) => src.texture_in(l, p).is_some(),
                None => src.texture(p).is_some(),
            };
            let name = if prefix != "hitcircle" && has_prefix(prefix) { prefix } else { "hitcircle" };
            CirclePics { circle: tex(name, Some(max_object)), overlay: tex(&format!("{name}overlay"), Some(max_object)) }
        };
        let hit_circle = pics("hitcircle");
        let slider_start = pics("sliderstartcircle");
        let slider_end = pics("sliderendcircle");
        let number_font = if src.texture(&format!("{}-0", config.hit_circle_prefix)).is_some() {
            Some(LegacyFontStore::build(tree, src, &config.hit_circle_prefix, config.hit_circle_overlap, 3)?)
        } else {
            None
        };

        let mut judgements = Vec::new();
        for (result, name, particle) in [("Miss", "hit0", None), ("LargeTickMiss", "slidertickmiss", None), ("IgnoreMiss", "sliderendmiss", None), ("Meh", "hit50", Some("particle50")), ("Ok", "hit100", Some("particle100")), ("Great", "hit300", Some("particle300"))] {
            // `GetAnimation(name, animatable: true, looping: false)`: the first source that has the frames or the plain picture
            let frames = animation_frames(src, name, store);
            if let Some((frames, frame_length_ms)) = frames {
                judgements.push((result, JudgementPics { frames, frame_length_ms, particle: particle.and_then(|p| tex(p, None)) }));
            }
        }
        Ok(LegacyFieldSkin {
            has_hit_circle: src.texture("hitcircle").is_some(),
            approach_circle: tex("approachcircle", Some(max_object)),
            number_font,
            lighting: tex("lighting", None),
            judgements,
            slider_point_30: tex("sliderpoint30", None),
            slider_point_10: tex("sliderpoint10", None),
            hit_circle,
            slider_start,
            slider_end,
            config,
            store: label.to_string(),
        })
    }

    /// The pictures of the judgement for a result name (`Miss`, `Meh`, `Ok`, `Great`, `LargeTickMiss`, `IgnoreMiss`).
    pub fn judgement(&self, result: &str) -> Option<&JudgementPics> {
        self.judgements.iter().find(|(n, _)| *n == result).map(|(_, p)| p)
    }
}

/// lazer: LegacySkinExtensions.GetTextures(animatable: true): the first source with `name-0` or `name`; its numbered frames, else the
/// plain picture. The frame length is the source's `AnimationFramerate` (1000 / 60 without one).
pub fn animation_frames(src: &dyn LegacySkinSource, name: &str, store: &str) -> Option<(Vec<Texture>, f64)> {
    let layer = (0..src.layers()).find(|&l| src.texture_in(l, &format!("{name}-0")).is_some() || src.texture_in(l, name).is_some())?;
    if let Some(anim) = src.animation_in(layer, name) {
        let frames: Vec<Texture> = anim.frames.iter().filter_map(|i| texture_of(i, store)).collect();
        if !frames.is_empty() {
            return Some((frames, anim.frame_length_ms));
        }
    }
    let img = src.texture_in(layer, name)?;
    Some((vec![texture_of(&img, store)?], 1000.0 / 60.0))
}
