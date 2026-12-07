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
    /// `OsuSkinColour.SliderBorder` (`LegacySliderBody.GetBorderColour`): the skin's, else white.
    pub slider_border: Color4,
    /// `OsuSkinColour.SliderTrackOverride`: the colour of the slider body in place of the combo colour.
    pub slider_track_override: Option<Color4>,
    /// `OsuSkinColour.SliderBall` (`LegacySliderBall`): the skin's, else white.
    pub slider_ball: Color4,
    /// `SkinConfiguration.LegacySetting.AllowSliderBallTint`
    pub allow_slider_ball_tint: bool,
    /// `OsuSkinConfiguration.SpinnerNoBlink` (`LegacyOldStyleSpinner`): the metre blinks unless this is true.
    pub spinner_no_blink: bool,
    /// `OsuSkinColour.SpinnerBackground` (`LegacyOldStyleSpinner`): the skin's, else (100, 100, 100).
    pub spinner_background: Color4,
    /// `GetFontPrefix(LegacyFont.Score)`: `ScorePrefix`, or `score`.
    pub score_prefix: String,
    /// `GetFontOverlap(LegacyFont.Score)`: `ScoreOverlap`, or 0.
    pub score_overlap: f32,
    /// `OsuSkinConfiguration.CursorExpand` (`OsuCursor.cursorExpand`): default true.
    pub cursor_expand: bool,
    /// `OsuSkinConfiguration.CursorRotate` (`LegacyCursor.spin`): default true.
    pub cursor_rotate: bool,
    /// `OsuSkinConfiguration.CursorCentre` (`LegacyCursor`, `LegacyCursorTrail`): default true.
    pub cursor_centre: bool,
    /// `OsuSkinConfiguration.CursorTrailRotate` (`LegacyCursorTrail.AllowPartRotation`): default true.
    pub cursor_trail_rotate: bool,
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
            slider_border: Color4::WHITE,
            slider_track_override: None,
            slider_ball: Color4::WHITE,
            // the classic skin's `skin.ini` (lazer's DefaultLegacySkin): `AllowSliderBallTint: true`
            allow_slider_ball_tint: true,
            spinner_no_blink: false,
            spinner_background: Color4::new(100.0 / 255.0, 100.0 / 255.0, 100.0 / 255.0, 1.0),
            score_prefix: "score".to_string(),
            score_overlap: 0.0,
            cursor_expand: true,
            cursor_rotate: true,
            cursor_centre: true,
            cursor_trail_rotate: true,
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
    if let Some(t) = Texture::from_rgba(&img.name, store, img.rgba.clone(), img.width, img.height, img.scale) {
        return Some(t);
    }
    // shortcut: osu-render takes UI pictures of at most 976 pixels on a side (the framework gives a bigger texture no atlas), and the
    // classic skin's spinner pieces (`spinner-glow@2x` is 1704 px) are bigger. Such a picture is halved (a 2 x 2 box average) until it
    // fits and registered so; the `Texture` keeps the real `Width`, `Height` and `ScaleAdjust`, so layout and the tree are lazer's and
    // only the picture is a lower resolution (still above its size on screen at 1080p). Upgrade when osu-render draws pictures without
    // an atlas (proposal for osu-render).
    const MAX: u32 = 976;
    let (mut w, mut h, mut rgba) = (img.width, img.height, img.rgba.clone());
    if w == 0 || h == 0 || rgba.len() != (w as usize) * (h as usize) * 4 {
        return None;
    }
    while w > MAX || h > MAX {
        let (nw, nh) = ((w / 2).max(1), (h / 2).max(1));
        let mut out = vec![0u8; (nw * nh * 4) as usize];
        for y in 0..nh {
            for x in 0..nw {
                for c in 0..4usize {
                    let mut sum = 0u32;
                    for (dy, dx) in [(0, 0), (0, 1), (1, 0), (1, 1)] {
                        let (sx, sy) = ((x * 2 + dx).min(w - 1), (y * 2 + dy).min(h - 1));
                        sum += u32::from(rgba[((sy * w + sx) * 4) as usize + c]);
                    }
                    out[((y * nw + x) * 4) as usize + c] = ((sum + 2) / 4) as u8;
                }
            }
        }
        (w, h, rgba) = (nw, nh, out);
    }
    let image = osu_render::register_ui_image_in(osu_render::UiStore::Textures, Some(&img.name), rgba, w, h, osu_render::Wrap::None, osu_render::Wrap::None)?;
    Some(Texture::from_image(&img.name, store, image, img.width, img.height, img.scale))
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
    /// `GetAnimation("sliderfollowcircle", true, true, true, maxSize: MAX_FOLLOW_CIRCLE_AREA_SIZE)` (`None`: the skin has no follow circle).
    pub follow_circle: Option<Frames>,
    /// `LegacySliderBall`'s pictures (`None`: neither `sliderb` nor `sliderb0`).
    pub slider_ball: Option<BallPics>,
    /// `reversearrow` (cropped to `OBJECT_DIMENSIONS * 2`) and whether its provider is lazer's classic skin (`textureIsDefaultSkin`).
    pub reverse_arrow: Option<(Texture, bool)>,
    /// `GetAnimation("sliderscorepoint", false, false, maxSize: OBJECT_DIMENSIONS)`
    pub slider_score_point: Option<Texture>,
    /// `GetAnimation("followpoint", true, true, true, startAtCurrentTime: false, maxSize: (OBJECT_RADIUS * 2, OBJECT_RADIUS))` (`None`: the
    /// skin chain has none, and `SkinnableDrawable` shows its default).
    pub follow_point: Option<Frames>,
    /// `OsuSkinComponents.SpinnerBody`: the pieces of the spinner, `None` when no source has `spinner-top` or `spinner-background`.
    pub spinner: Option<SpinnerPics>,
    /// `OsuSkinComponents.Cursor`, `CursorTrail` and `CursorParticles`.
    pub cursor: CursorPics,
}

/// The cursor's pictures. The textures carry `ScaleAdjust * LegacySkin.STABLE_MAGIC_SCALE_FACTOR` already (`NonPlayfieldSprite.Texture`,
/// `LegacyCursorTrail.load`).
#[derive(Clone)]
pub struct CursorPics {
    /// `cursor`, and `cursormiddle` of the same source: a skin without `cursor` has no `LegacyCursor`.
    pub cursor: Option<Texture>,
    pub middle: Option<Texture>,
    /// `cursortrail`: a skin without it has no `LegacyCursorTrail`.
    pub trail: Option<Texture>,
    /// `GetTexture("star2") != null`: the skin has `LegacyCursorParticles`.
    pub particles: bool,
    /// `LegacyCursorTrail.DisjointTrail`: the source of `cursor` has no `cursormiddle`.
    pub disjoint_trail: bool,
}

/// `LegacySkin.STABLE_MAGIC_SCALE_FACTOR`
pub const STABLE_MAGIC_SCALE_FACTOR: f32 = 1.6;

/// `texture.ScaleAdjust *= factor` as a new `Texture` over the same picture.
pub fn with_scale_adjust(t: &Texture, factor: f32) -> Texture {
    Texture::from_image(t.name(), t.store(), t.image(), t.width(), t.height(), t.scale_adjust() * factor)
}

/// The pictures of `LegacyNewStyleSpinner` / `LegacyOldStyleSpinner` and what picks between them, read from the skin chain
/// (`source.GetTexture` of the spinner's `ISkinSource`).
#[derive(Clone)]
pub struct SpinnerPics {
    /// `OsuLegacySkinTransformer`: `spinner-background` makes the old style, `spinner-top` without it the new one.
    pub old_style: bool,
    pub glow: Option<Texture>,
    pub bottom: Option<Texture>,
    pub top: Option<Texture>,
    pub middle2: Option<Texture>,
    pub middle: Option<Texture>,
    pub background: Option<Texture>,
    pub circle: Option<Texture>,
    pub metre: Option<Texture>,
    pub approach_circle: Option<Texture>,
    /// `spinner-rpm`, `spinner-spin`, `spinner-clear`
    pub rpm: Option<Texture>,
    pub spin: Option<Texture>,
    pub clear: Option<Texture>,
    /// New style: whether the source that provides `spinner-top` is not lazer's classic skin (`!(transformer.Skin is DefaultLegacySkin)`),
    /// which adds the approach circle.
    pub approach_circle_drawn: bool,
    /// `LegacyFont.Score`
    pub score_font: LegacyFontStore,
}

/// The frames of an animation (one frame is a plain `Sprite`, more are a `SkinnableTextureAnimation`) and the time each is shown.
#[derive(Clone)]
pub struct Frames {
    pub frames: Vec<Texture>,
    pub frame_length_ms: f64,
}

/// `LegacySliderBall`'s textures, all from one source (`this` of the `OsuLegacySkinTransformer`, not the chain).
#[derive(Clone)]
pub struct BallPics {
    /// `sliderb-nd`
    pub nd: Option<Texture>,
    /// `GetTextures("sliderb", animatable: true, animationSeparator: "")`: `sliderb0`, `sliderb1`, ... or the plain `sliderb`
    pub frames: Vec<Texture>,
    /// `sliderb-spec`
    pub spec: Option<Texture>,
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
        // `OsuLegacySkinTransformer.MAX_FOLLOW_CIRCLE_AREA_SIZE` and `OBJECT_DIMENSIONS`
        let max_follow = v2(OBJECT_RADIUS * 6.0, OBJECT_RADIUS * 6.0);
        let object_dims = v2(OBJECT_RADIUS * 2.0, OBJECT_RADIUS * 2.0);
        let crop = |img: &SkinImage, max: Vec2| texture_of(&with_maximum_size(img, max), store);
        // lazer: OsuSkinComponents.SliderFollowCircle: the first source whose `GetAnimation("sliderfollowcircle", ...)` has anything
        let follow_circle = (0..src.layers())
            .find(|&l| src.frames_in(l, "sliderfollowcircle", "-").is_some() || src.texture_in(l, "sliderfollowcircle").is_some())
            .and_then(|l| layer_frames(src, l, "sliderfollowcircle", "-", max_follow, store));
        // lazer: OsuSkinComponents.FollowPoint
        let follow_point = (0..src.layers())
            .find(|&l| src.frames_in(l, "followpoint", "-").is_some() || src.texture_in(l, "followpoint").is_some())
            .and_then(|l| layer_frames(src, l, "followpoint", "-", v2(OBJECT_RADIUS * 2.0, OBJECT_RADIUS), store));
        // lazer: OsuSkinComponents.SliderBall: the first source with `sliderb` or `sliderb0`; the pieces read that source only
        let slider_ball = (0..src.layers()).find(|&l| src.texture_in(l, "sliderb").is_some() || src.texture_in(l, "sliderb0").is_some()).map(|l| BallPics {
            nd: src.texture_in(l, "sliderb-nd").and_then(|i| crop(&i, max_follow)),
            frames: layer_frames(src, l, "sliderb", "", max_follow, store).map_or_else(Vec::new, |f| f.frames),
            spec: src.texture_in(l, "sliderb-spec").and_then(|i| crop(&i, max_follow)),
        });
        // lazer: LegacyReverseArrow.load
        let reverse_arrow = src.find_provider("reversearrow").and_then(|l| {
            let t = src.texture_in(l, "reversearrow").and_then(|i| crop(&i, max_object))?;
            Some((t, src.is_default_layer(l)))
        });
        // lazer: OsuLegacySkinTransformer, OsuSkinComponents.SpinnerBody: the first source that answers with a spinner decides the style;
        // the pieces are then looked up on the chain
        let spinner_style = (0..src.layers()).find_map(|l| {
            if src.texture_in(l, "spinner-background").is_some() {
                Some(true)
            } else if src.texture_in(l, "spinner-top").is_some() {
                Some(false)
            } else {
                None
            }
        });
        let spinner = match spinner_style {
            Some(old_style) => Some(SpinnerPics {
                old_style,
                glow: tex("spinner-glow", None),
                bottom: tex("spinner-bottom", None),
                top: tex("spinner-top", None),
                middle2: tex("spinner-middle2", None),
                middle: tex("spinner-middle", None),
                background: tex("spinner-background", None),
                circle: tex("spinner-circle", None),
                metre: tex("spinner-metre", None),
                approach_circle: tex("spinner-approachcircle", None),
                rpm: tex("spinner-rpm", None),
                spin: tex("spinner-spin", None),
                clear: tex("spinner-clear", None),
                approach_circle_drawn: src.find_provider("spinner-top").is_some_and(|l| !src.is_default_layer(l)),
                score_font: LegacyFontStore::build(tree, src, &config.score_prefix, config.score_overlap, 0)?,
            }),
            None => None,
        };
        // lazer: OsuLegacySkinTransformer, OsuSkinComponents.Cursor / CursorTrail: the first source with the picture answers, and the
        // pieces then read that source alone; NonPlayfieldSprite and LegacyCursorTrail.load scale the textures' `ScaleAdjust`
        let magic = |img: &SkinImage| texture_of(img, store).map(|t| with_scale_adjust(&t, STABLE_MAGIC_SCALE_FACTOR));
        let cursor_layer = src.find_provider("cursor");
        let cursor = CursorPics {
            cursor: cursor_layer.and_then(|l| src.texture_in(l, "cursor")).and_then(|i| magic(&i)),
            middle: cursor_layer.and_then(|l| src.texture_in(l, "cursormiddle")).and_then(|i| magic(&i)),
            trail: src.find_provider("cursortrail").and_then(|l| src.texture_in(l, "cursortrail")).and_then(|i| magic(&i)),
            particles: src.texture("star2").is_some(),
            disjoint_trail: cursor_layer.is_none_or(|l| src.texture_in(l, "cursormiddle").is_none()),
        };
        Ok(LegacyFieldSkin {
            cursor,
            spinner,
            follow_circle,
            follow_point,
            slider_ball,
            reverse_arrow,
            slider_score_point: src.texture("sliderscorepoint").and_then(|i| crop(&i, object_dims)),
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

/// lazer: LegacySkinExtensions.GetTextures(animatable: true, animationSeparator: `sep`, maxSize) on one source (an `ISkin`, not the chain):
/// its numbered frames `name{sep}0`, ..., else the plain picture; each frame cropped to `max`. The frame length is the source's
/// `AnimationFramerate` (1000 / 60 without one).
pub fn layer_frames(src: &dyn LegacySkinSource, layer: usize, name: &str, sep: &str, max: Vec2, store: &str) -> Option<Frames> {
    if let Some(anim) = src.frames_in(layer, name, sep) {
        let frames: Vec<Texture> = anim.frames.iter().filter_map(|i| texture_of(&with_maximum_size(i, max), store)).collect();
        if !frames.is_empty() {
            return Some(Frames { frames, frame_length_ms: anim.frame_length_ms });
        }
    }
    let img = src.texture_in(layer, name)?;
    Some(Frames { frames: vec![texture_of(&with_maximum_size(&img, max), store)?], frame_length_ms: 1000.0 / 60.0 })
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
