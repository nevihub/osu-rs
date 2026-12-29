//! What the osu! ruleset's legacy skin pieces take from a file skin: the settings `OsuLegacySkinTransformer` and the pieces read, and
//! the textures they look up, resolved once per skin.
//!
//! lazer: osu.Game.Rulesets.Osu/Skinning/Legacy/OsuLegacySkinTransformer.cs, osu.Game/Skinning/LegacySkin.cs (`GetTexture`,
//! `GetConfig`), osu.Game/Skinning/LegacySkinExtensions.cs (`WithMaximumSize`, `GetAnimation`).
//!
//! `osu-lazer` does not read skin files: the host implements `LegacySkinSource` (the HUD's trait) over its skin chain and
//! [`LegacyFieldSkin::load`] asks it for what the playfield needs.

use crate::hud::legacy::text::{adopt_font_stores, FontSlots, LegacyFontStore};
use crate::hud::legacy::{LegacySkinSource, SkinImage};
use osu_judge::HitResult;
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
    /// `OsuSkinColour.StarBreakAdditive` (`LegacyCursorParticles`): the skin's, else (255, 182, 193).
    pub star_break_additive: Color4,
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
            spinner_no_blink: false,
            spinner_background: Color4::new(100.0 / 255.0, 100.0 / 255.0, 100.0 / 255.0, 1.0),
            score_prefix: "score".to_string(),
            score_overlap: 0.0,
            cursor_expand: true,
            star_break_additive: Color4::new(1.0, 182.0 / 255.0, 193.0 / 255.0, 1.0),
        }
    }
}

/// The settings lazer reads from one source alone, never the chain: `LegacySliderBall`, `LegacyCursor` and `LegacyCursorTrail` are given
/// the skin that supplied their picture (`new LegacySliderBall(this)`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LegacySourceConfig {
    /// `OsuSkinColour.SliderBall`: the source's, else white.
    pub slider_ball: Color4,
    /// `SkinConfiguration.LegacySetting.AllowSliderBallTint`: true only when the source says so.
    pub allow_slider_ball_tint: bool,
    /// `OsuSkinConfiguration.CursorRotate`: default true.
    pub cursor_rotate: bool,
    /// `OsuSkinConfiguration.CursorCentre`: default true.
    pub cursor_centre: bool,
    /// `OsuSkinConfiguration.CursorTrailRotate`: default true.
    pub cursor_trail_rotate: bool,
}

impl Default for LegacySourceConfig {
    /// A source that sets none of them.
    fn default() -> Self {
        LegacySourceConfig { slider_ball: Color4::WHITE, allow_slider_ball_tint: false, cursor_rotate: true, cursor_centre: true, cursor_trail_rotate: true }
    }
}

impl LegacySourceConfig {
    // lazer: DefaultLegacySkin.cs DefaultLegacySkin.SetDefaultConfiguration
    pub fn classic() -> Self {
        LegacySourceConfig { slider_ball: Color4::new(2.0 / 255.0, 170.0 / 255.0, 1.0, 1.0), allow_slider_ball_tint: true, ..Default::default() }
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

/// `ISkin.GetTexture` result as a texture; `None` when osu-render cannot take it. Takes the picture by value: its pixels move to the
/// registry, so a big picture is not copied once more while it loads.
pub fn texture_of(img: SkinImage, store: &str) -> Option<Texture> {
    Texture::from_rgba_leased_shared(&img.name, store, img.rgba, img.width, img.height, img.scale)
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
    SkinImage { name: img.name.clone(), width: cw, height: ch, scale: img.scale, rgba: std::sync::Arc::from(rgba.into_boxed_slice()) }
}

/// The pictures and settings of the osu! ruleset's legacy pieces of one file skin. Built once per skin; every play's playfield takes it.
#[derive(Clone)]
pub struct LegacyFieldSkin {
    /// The window draws a judgement's `ParticleExplosion` as one quad per particle (`judgement::Particles::build_quads`) in a leaf of its own;
    /// off, the tree is exactly the oracle's (the explosion is one `Sprite`).
    pub particle_quads: bool,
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
    /// `GetTexture("star2")` with `ScaleAdjust * STABLE_MAGIC_SCALE_FACTOR` (`LegacyCursorParticles.load`); a skin without it has no
    /// `LegacyCursorParticles`.
    pub particles: Option<Texture>,
    /// `OsuSkinComponents.CursorRipple`: `GetAnimation("cursor-ripple", false, false)` when a source has the plain `cursor-ripple`
    /// picture (frame length 1000/60: `applyConfigFrameRate` is false); none: the default ring.
    pub ripple: Option<Frames>,
    /// `LegacyCursorTrail.DisjointTrail`: the source of `cursor` has no `cursormiddle`.
    pub disjoint_trail: bool,
    /// `LegacyCursor.spin` and `centre`, from the source of `cursor`.
    pub rotate: bool,
    pub centre: bool,
    /// `LegacyCursorTrail.AllowPartRotation` and `centre`, from the source of `cursortrail`.
    pub trail_rotate: bool,
    pub trail_centre: bool,
}

/// `LegacySkin.STABLE_MAGIC_SCALE_FACTOR`
pub const STABLE_MAGIC_SCALE_FACTOR: f32 = 1.6;

/// `texture.ScaleAdjust *= factor` as a new `Texture` over the same picture.
pub fn with_scale_adjust(t: &Texture, factor: f32) -> Texture {
    t.with_scale_adjust(factor)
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
    /// `OsuSkinColour.SliderBall` and `AllowSliderBallTint` of the same source.
    pub colour: Color4,
    pub allow_tint: bool,
}

/// UiTreeCommand identifies a texture by the store that supplied it, including
/// the built-in classic skin when it fills a gap in an imported skin.
fn layer_store<'a>(src: &dyn LegacySkinSource, layer: usize, selected: &'a str) -> &'a str {
    if layer > 0 && src.is_default_layer(layer) {
        "skin:osu! \"classic\" (2013) (fallback)"
    } else {
        selected
    }
}

impl LegacyFieldSkin {
    /// Puts the glyph stores this was read with (see [`FontSlots`]) into `tree`.
    pub fn adopt_fonts(&mut self, tree: &mut Tree, stores: Vec<(u32, osu_render::FontStore)>) {
        adopt_font_stores(tree, stores, self.number_font.iter_mut().chain(self.spinner.as_mut().map(|s| &mut s.score_font)));
    }

    /// Reads everything the playfield pieces need from `src`; the hit circle number glyphs go into `tree` as a font store.
    pub fn load(tree: &mut impl FontSlots, src: &dyn LegacySkinSource, label: &str) -> Result<LegacyFieldSkin, FontError> {
        let config = src.field_config();
        let store = label;
        // `OsuHitObject.OBJECT_DIMENSIONS * 2`
        let max_object = v2(OBJECT_RADIUS * 4.0, OBJECT_RADIUS * 4.0);
        let picture = |layer, name: &str, max: Option<Vec2>| {
            let img = src.texture_in(layer, name)?;
            let img = match max { Some(m) => with_maximum_size(&img, m), None => img };
            texture_of(img, layer_store(src, layer, store))
        };
        let tex = |name: &str, max| (0..src.layers()).find_map(|l| picture(l, name, max));

        // lazer: LegacyMainCirclePiece.load: the prefix is used when the provider of `hitcircle` has it
        let provider = src.find_provider("hitcircle");
        let pics = |prefix: &str| -> CirclePics {
            let has_prefix = |p: &str| match provider {
                Some(l) => src.exists_in(l, p),
                None => src.exists(p),
            };
            let name = if prefix != "hitcircle" && has_prefix(prefix) { prefix } else { "hitcircle" };
            CirclePics { circle: tex(name, Some(max_object)), overlay: tex(&format!("{name}overlay"), Some(max_object)) }
        };
        let hit_circle = pics("hitcircle");
        let slider_start = pics("sliderstartcircle");
        let slider_end = pics("sliderendcircle");
        // lazer: OsuLegacySkinTransformer.cs OsuLegacySkinTransformer.GetDrawableComponent (HitCircleText: `MaxSizePerGlyph`)
        let max_glyph = v2(OBJECT_RADIUS * 4.0 / 0.8, OBJECT_RADIUS * 4.0 / 0.8);
        let number_font = if src.exists(&format!("{}-0", config.hit_circle_prefix)) {
            Some(LegacyFontStore::build(tree, src, &config.hit_circle_prefix, config.hit_circle_overlap, 3, Some(max_glyph))?)
        } else {
            None
        };

        // lazer: OsuLegacySkinTransformer.cs getSliderPointTexture. Each skin checks its own version.
        let point = |name: &str| (0..src.layers()).find_map(|layer| {
            if src.version_in(layer)? >= 2.0 { return None; }
            picture(layer, name, None).map(|t| (layer, t))
        });
        let tick = point("sliderpoint30");
        let tail = point("sliderpoint10");
        let mut judgements = Vec::new();
        for (result, name, particle) in [("Miss", "hit0", None), ("LargeTickMiss", "slidertickmiss", None), ("IgnoreMiss", "sliderendmiss", None), ("Meh", "hit50", Some("particle50")), ("Ok", "hit100", Some("particle100")), ("Great", "hit300", Some("particle300"))] {
            // `GetAnimation(name, animatable: true, looping: false)`: the first source that has the frames or the plain picture
            // A slider point allows its own miss animation but blocks misses from later skins.
            let stop = match result {
                "LargeTickMiss" => tick.as_ref(),
                "IgnoreMiss" => tail.as_ref(),
                _ => None,
            };
            let end = stop.map_or(src.layers(), |(layer, _)| layer + 1);
            if let Some((layer, animation)) = animation_with_layer(src, name, store, end) {
                // lazer: LegacySkin.cs LegacySkin.GetDrawableComponent asks the skin supplying the judgement
                // for its particle. Borrowing classic's particle would add a second, additive judgement.
                let particle = particle.and_then(|p| picture(layer, p, None));
                // `applyConfigFrameRate` is false for `getJudgementAnimation`: `SIXTY_FRAME_TIME`, whatever the skin's `AnimationFramerate`
                judgements.push((result, JudgementPics { frames: animation.frames, frame_length_ms: 1000.0 / 60.0, particle }));
            }
        }
        // `OsuLegacySkinTransformer.MAX_FOLLOW_CIRCLE_AREA_SIZE` and `OBJECT_DIMENSIONS`
        let max_follow = v2(OBJECT_RADIUS * 6.0, OBJECT_RADIUS * 6.0);
        let object_dims = v2(OBJECT_RADIUS * 2.0, OBJECT_RADIUS * 2.0);
        // lazer: OsuSkinComponents.SliderFollowCircle: the first source whose `GetAnimation("sliderfollowcircle", ...)` has anything
        let follow_circle = (0..src.layers())
            .find(|&l| src.animated_in(l, "sliderfollowcircle", "-") || src.exists_in(l, "sliderfollowcircle"))
            .and_then(|l| layer_frames(src, l, "sliderfollowcircle", "-", max_follow, store));
        // lazer: OsuSkinComponents.FollowPoint
        let follow_point = (0..src.layers())
            .find(|&l| src.animated_in(l, "followpoint", "-") || src.exists_in(l, "followpoint"))
            .and_then(|l| layer_frames(src, l, "followpoint", "-", v2(OBJECT_RADIUS * 2.0, OBJECT_RADIUS), store));
        // lazer: OsuSkinComponents.SliderBall: the first source with `sliderb` or `sliderb0`; the pieces read that source only
        let slider_ball = (0..src.layers()).find(|&l| src.exists_in(l, "sliderb") || src.exists_in(l, "sliderb0")).map(|l| {
            // lazer: LegacySliderBall.cs LegacySliderBall.load / LoadComplete (`skin.GetConfig`)
            let c = src.source_config(l);
            BallPics {
                nd: picture(l, "sliderb-nd", Some(max_follow)),
                frames: layer_frames(src, l, "sliderb", "", max_follow, store).map_or_else(Vec::new, |f| f.frames),
                spec: picture(l, "sliderb-spec", Some(max_follow)),
                colour: c.slider_ball,
                allow_tint: c.allow_slider_ball_tint,
            }
        });
        // lazer: LegacyReverseArrow.load
        let reverse_arrow = src.find_provider("reversearrow").and_then(|l| {
            let t = picture(l, "reversearrow", Some(max_object))?;
            Some((t, src.is_default_layer(l)))
        });
        // lazer: OsuLegacySkinTransformer, OsuSkinComponents.SpinnerBody: the first source that answers with a spinner decides the style;
        // the pieces are then looked up on the chain
        let spinner_style = (0..src.layers()).find_map(|l| {
            if src.exists_in(l, "spinner-background") {
                Some(true)
            } else if src.exists_in(l, "spinner-top") {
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
                score_font: LegacyFontStore::build(tree, src, &config.score_prefix, config.score_overlap, 0, None)?,
            }),
            None => None,
        };
        // lazer: OsuLegacySkinTransformer, OsuSkinComponents.Cursor / CursorTrail: the first source with the picture answers, and the
        // pieces then read that source alone; NonPlayfieldSprite and LegacyCursorTrail.load scale the textures' `ScaleAdjust`
        let magic = |t: Texture| with_scale_adjust(&t, STABLE_MAGIC_SCALE_FACTOR);
        let cursor_layer = src.find_provider("cursor");
        // lazer: LegacyCursor.cs LegacyCursor.load, LegacyCursorTrail.cs LegacyCursorTrail.load (`skin.GetConfig`)
        let cursor_config = cursor_layer.map_or_else(LegacySourceConfig::default, |l| src.source_config(l));
        let trail_config = src.find_provider("cursortrail").map_or_else(LegacySourceConfig::default, |l| src.source_config(l));
        let cursor = CursorPics {
            rotate: cursor_config.cursor_rotate,
            centre: cursor_config.cursor_centre,
            trail_rotate: trail_config.cursor_trail_rotate,
            trail_centre: trail_config.cursor_centre,
            cursor: cursor_layer.and_then(|l| picture(l, "cursor", None)).map(magic),
            middle: cursor_layer.and_then(|l| picture(l, "cursormiddle", None)).map(magic),
            trail: tex("cursortrail", None).map(magic),
            particles: tex("star2", None).map(magic),
            // lazer: OsuLegacySkinTransformer CursorRipple: `GetTexture("cursor-ripple") != null` gates `GetAnimation(.., false, false)`
            ripple: if src.texture("cursor-ripple").is_some() {
                animation_frames(src, "cursor-ripple", store).map(|(frames, _)| Frames { frames, frame_length_ms: 1000.0 / 60.0 })
            } else {
                None
            },
            disjoint_trail: cursor_layer.is_none_or(|l| !src.exists_in(l, "cursormiddle")),
        };
        Ok(LegacyFieldSkin {
            particle_quads: false,
            cursor,
            spinner,
            follow_circle,
            follow_point,
            slider_ball,
            reverse_arrow,
            slider_score_point: tex("sliderscorepoint", Some(object_dims)),
            has_hit_circle: src.exists("hitcircle"),
            approach_circle: tex("approachcircle", Some(max_object)),
            number_font,
            lighting: tex("lighting", None),
            judgements,
            slider_point_30: tick.map(|(_, t)| t),
            slider_point_10: tail.map(|(_, t)| t),
            hit_circle,
            slider_start,
            slider_end,
            config,
            store: label.to_string(),
        })
    }

    /// Whether the skin answers a missed tick or slider end with nothing at all: its slider point hides the default judgement.
    // lazer: OsuLegacySkinTransformer.cs OsuLegacySkinTransformer.GetDrawableComponent (`base.GetDrawableComponent(lookup) ?? Drawable.Empty()`)
    pub fn hides_miss(&self, result: HitResult) -> bool {
        match result {
            HitResult::LargeTickMiss => self.slider_point_30.is_some() && self.judgement("LargeTickMiss").is_none(),
            HitResult::IgnoreMiss => self.slider_point_10.is_some() && self.judgement("IgnoreMiss").is_none(),
            _ => false,
        }
    }

    /// The pictures of the judgement for a result name (`Miss`, `Meh`, `Ok`, `Great`, `LargeTickMiss`, `IgnoreMiss`).
    pub fn judgement(&self, result: &str) -> Option<&JudgementPics> {
        self.judgements.iter().find(|(n, _)| *n == result).map(|(_, p)| p)
    }
}

/// lazer: LegacySkinExtensions.GetTextures(animatable: true, animationSeparator: `sep`, maxSize) on one source (an `ISkin`, not the chain):
/// its numbered frames `name{sep}0`, ..., else the plain picture; each frame cropped to `max`. The source's frame length is
/// `AnimationFramerate` or 1000 / frame count (a single frame keeps 1000 / 60).
pub fn layer_frames(src: &dyn LegacySkinSource, layer: usize, name: &str, sep: &str, max: Vec2, store: &str) -> Option<Frames> {
    let store = layer_store(src, layer, store);
    if let Some(anim) = src.frames_in(layer, name, sep) {
        let frames: Vec<Texture> = anim.frames.iter().filter_map(|i| texture_of(with_maximum_size(i, max), store)).collect();
        if !frames.is_empty() {
            return Some(Frames { frames, frame_length_ms: anim.frame_length_ms });
        }
    }
    let img = src.texture_in(layer, name)?;
    Some(Frames { frames: vec![texture_of(with_maximum_size(&img, max), store)?], frame_length_ms: 1000.0 / 60.0 })
}

/// lazer: LegacySkinExtensions.GetTextures(animatable: true): the first source with `name-0` or `name`; its numbered frames, else the
/// plain picture. The source's frame length is `AnimationFramerate` or 1000 / frame count (a single frame keeps 1000 / 60).
pub fn animation_frames(src: &dyn LegacySkinSource, name: &str, store: &str) -> Option<(Vec<Texture>, f64)> {
    animation_with_layer(src, name, store, src.layers()).map(|(_, anim)| (anim.frames, anim.frame_length_ms))
}

fn animation_with_layer(src: &dyn LegacySkinSource, name: &str, store: &str, end: usize) -> Option<(usize, Frames)> {
    let layer = (0..end).find(|&l| src.exists_in(l, &format!("{name}-0")) || src.exists_in(l, name))?;
    let store = layer_store(src, layer, store);
    if let Some(anim) = src.animation_in(layer, name) {
        let frame_length_ms = anim.frame_length_ms;
        let frames: Vec<Texture> = anim.frames.into_iter().filter_map(|i| texture_of(i, store)).collect();
        if !frames.is_empty() {
            return Some((layer, Frames { frames, frame_length_ms }));
        }
    }
    let img = src.texture_in(layer, name)?;
    Some((layer, Frames { frames: vec![texture_of(img, store)?], frame_length_ms: 1000.0 / 60.0 }))
}
