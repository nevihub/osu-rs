//! osu!standard's legacy pieces: what `OsuLegacySkinTransformer` and the `Legacy*` pieces look up, in their order,
//! with their gates. Each function is the lookup logic of one lazer piece, minus the drawing.
//! The rules are tabulated in [`crate::rules`].
//!
//! Two lookup styles occur in lazer and both are kept:
//! - *per layer* (`ISkin` calls such as `this.GetAnimation(..)`, `GetTexture` on a transformer): one skin answers
//!   alone, the next skin is tried only when the piece as a whole is missing;
//! - *chain* (`ISkinSource` calls such as `skin.GetTexture(..)` inside a piece): every image is looked up in
//!   the user skin, then the fallback, independently.

use crate::stack::{Animation, AnimationSpec, Font, FontSpec, Located, SkinStack, Tex};
use crate::SkinError;
use crate::ini::Colour;
use std::sync::Arc;

/// lazer: OsuHitObject.OBJECT_RADIUS
pub const OBJECT_RADIUS: f32 = 64.0;
/// lazer: OsuHitObject.OBJECT_DIMENSIONS
pub const OBJECT_DIMENSIONS: (f32, f32) = (128.0, 128.0);
/// lazer: OsuLegacySkinTransformer.MAX_FOLLOW_CIRCLE_AREA_SIZE
pub const MAX_FOLLOW_CIRCLE_AREA_SIZE: (f32, f32) = (384.0, 384.0);
/// lazer: OsuLegacySkinTransformer.LEGACY_CIRCLE_RADIUS (hit circle images have 5 px of padding each side).
pub const LEGACY_CIRCLE_RADIUS: f32 = 59.0;
/// lazer: LegacySpinner.SPRITE_SCALE
pub const SPINNER_SPRITE_SCALE: f32 = 0.625;

fn cap(t: Tex, max: (f32, f32)) -> Tex {
    if t.display_width() <= max.0 && t.display_height() <= max.1 {
        t
    } else {
        Arc::new(t.with_max_size(max))
    }
}

fn cap_located(l: Located<Tex>, max: (f32, f32)) -> Located<Tex> {
    Located { layer: l.layer, value: cap(l.value, max) }
}

/// Which circle piece.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CircleKind {
    HitCircle,
    SliderHead,
    SliderTail,
}

/// lazer: LegacyMainCirclePiece.
#[derive(Debug, Clone)]
pub struct CirclePieces {
    /// The first layer that has `hitcircle`; only that layer's transformer provides the piece.
    pub gate_layer: usize,
    /// `hitcircle`, or `sliderstartcircle` / `sliderendcircle` when the gate layer has that image.
    pub circle_name: String,
    /// Capped to 256x256 display units. `None` cannot happen for `hitcircle`, but a prefixed name was only
    /// checked in the gate layer.
    pub circle: Option<Located<Tex>>,
    /// `<circle_name>overlay`, chain lookup, capped to 256x256. A prefixed circle with no prefixed overlay
    /// has NO overlay (it does not fall back to `hitcircleoverlay`).
    pub overlay: Option<Located<Tex>>,
    /// `HitCircleOverlayAboveNumber` (or its misspelt twin), default true.
    pub overlay_above_number: bool,
    /// Slider tail circles carry no number.
    pub has_number: bool,
}

impl SkinStack {
    /// lazer: OsuLegacySkinTransformer.hasHitCircle (per layer `GetTexture("hitcircle") != null`);
    /// the first layer that has it provides HitCircle, SliderHead, SliderTail, SliderBody and ReverseArrow.
    pub fn hit_circle_gate(&self) -> Result<Option<usize>, SkinError> {
        Ok(self.first_layer(|_, s| Ok(s.texture("hitcircle")?.map(|_| ())))?.map(|l| l.layer))
    }

    /// lazer: OsuLegacySkinTransformer.GetDrawableComponent (HitCircle, SliderHeadHitCircle, SliderTailHitCircle) +
    /// LegacyMainCirclePiece.load. `None`: no layer has `hitcircle`, so no legacy circle (lazer draws its Triangles circle).
    pub fn circle(&self, kind: CircleKind) -> Result<Option<CirclePieces>, SkinError> {
        let Some(gate) = self.hit_circle_gate()? else { return Ok(None) };
        let prefix = match kind {
            CircleKind::HitCircle => None,
            CircleKind::SliderHead => Some("sliderstartcircle"),
            CircleKind::SliderTail => Some("sliderendcircle"),
        };
        // Prefix lookups run against the layer that provides `hitcircle` only (LegacyMainCirclePiece line 78-82).
        let circle_name = match prefix {
            Some(p) if self.layer(gate).texture(p)?.is_some() => p,
            _ => "hitcircle",
        };
        let max = (OBJECT_DIMENSIONS.0 * 2.0, OBJECT_DIMENSIONS.1 * 2.0);
        let circle = self.texture(circle_name)?.map(|l| cap_located(l, max));
        let overlay = self.texture(&format!("{circle_name}overlay"))?.map(|l| cap_located(l, max));
        let overlay_above_number = self.config(|c| c.hit_circle_overlay_above_number()).map(|l| l.value).unwrap_or(true);
        Ok(Some(CirclePieces {
            gate_layer: gate,
            circle_name: circle_name.to_string(),
            circle,
            overlay,
            overlay_above_number,
            has_number: kind != CircleKind::SliderTail,
        }))
    }

    /// lazer: OsuLegacySkinTransformer, `OsuSkinComponents.HitCircleText`.
    ///
    /// The number is skinned when some layer has its own `<its HitCirclePrefix>-0` (that layer provides the text),
    /// but the glyphs are then looked up through the chain with the prefix of the first layer that sets one.
    /// `None`: lazer draws the number in its own font.
    pub fn hit_circle_number(&self) -> Result<Option<NumberFont>, SkinError> {
        for layer in 0..self.layers().len() {
            if self.has_font_in_layer(layer, Font::HitCircle)? {
                let spec = self.font(Font::HitCircle);
                return Ok(Some(NumberFont {
                    provider_layer: layer,
                    spec,
                    scale: 0.8,
                    max_glyph_size: (OBJECT_DIMENSIONS.0 * 2.0 / 0.8, OBJECT_DIMENSIONS.1 * 2.0 / 0.8),
                }));
            }
        }
        Ok(None)
    }

    /// lazer: OsuLegacySkinTransformer, `OsuSkinComponents.ApproachCircle`: the first layer with `approachcircle`;
    /// the image is capped to 256x256 (LegacyApproachCircle). Tint: combo colour with zero alpha lifted to 1/255.
    pub fn approach_circle(&self) -> Result<Option<Located<Tex>>, SkinError> {
        Ok(self.texture("approachcircle")?.map(|l| cap_located(l, (256.0, 256.0))))
    }

    /// lazer: OsuLegacySkinTransformer, `OsuSkinComponents.ReverseArrow` + LegacyReverseArrow.load.
    pub fn reverse_arrow(&self) -> Result<Option<ReverseArrow>, SkinError> {
        if self.hit_circle_gate()?.is_none() {
            return Ok(None);
        }
        let texture = self.texture("reversearrow")?.map(|l| cap_located(l, (256.0, 256.0)));
        let is_classic = texture.as_ref().is_some_and(|t| self.layer(t.layer).options().is_classic_default);
        Ok(Some(ReverseArrow { texture, tint_black_on_light_combo: is_classic, rotates: self.version() <= 1.0 }))
    }

    /// lazer: OsuSkinComponents.FollowPoint: `GetAnimation("followpoint", animatable, looping, applyConfigFrameRate,
    /// startAtCurrentTime: false, maxSize: (128, 64))`, per layer.
    pub fn follow_point(&self) -> Result<Option<Animation>, SkinError> {
        let spec = AnimationSpec {
            apply_config_frame_rate: true,
            max_size: Some((OBJECT_RADIUS * 2.0, OBJECT_RADIUS)),
            ..AnimationSpec::new("followpoint", true, true)
        };
        Ok(self.first_layer(|l, _| self.animation_in_layer(l, &spec))?.map(|l| l.value))
    }

    /// lazer: OsuSkinComponents.SliderScorePoint: `GetAnimation("sliderscorepoint", false, false, maxSize: 128x128)`, per layer.
    pub fn slider_score_point(&self) -> Result<Option<Animation>, SkinError> {
        let spec = AnimationSpec { max_size: Some(OBJECT_DIMENSIONS), ..AnimationSpec::new("sliderscorepoint", false, false) };
        Ok(self.first_layer(|l, _| self.animation_in_layer(l, &spec))?.map(|l| l.value))
    }

    /// lazer: OsuSkinComponents.SliderFollowCircle: `GetAnimation("sliderfollowcircle", true, true, true, maxSize: 384x384)`,
    /// per layer. The content is drawn at half its display scale (LegacyFollowCircle: "follow circles are 2x the hitcircle resolution").
    pub fn slider_follow_circle(&self) -> Result<Option<Animation>, SkinError> {
        let spec = AnimationSpec {
            apply_config_frame_rate: true,
            max_size: Some(MAX_FOLLOW_CIRCLE_AREA_SIZE),
            ..AnimationSpec::new("sliderfollowcircle", true, true)
        };
        Ok(self.first_layer(|l, _| self.animation_in_layer(l, &spec))?.map(|l| l.value))
    }

    /// lazer: OsuSkinComponents.SliderBall + LegacySliderBall. The first layer with `sliderb` or `sliderb0`
    /// provides it, and every part is then read from that layer alone.
    pub fn slider_ball(&self) -> Result<Option<SliderBall>, SkinError> {
        let Some(gate) = self.first_layer(|_, s| {
            Ok(if s.texture("sliderb")?.is_some() || s.texture("sliderb0")?.is_some() { Some(()) } else { None })
        })? else {
            return Ok(None);
        };
        let layer = gate.layer;
        let skin = self.layer(layer);
        let spec = AnimationSpec {
            separator: "",
            max_size: Some(MAX_FOLLOW_CIRCLE_AREA_SIZE),
            ..AnimationSpec::new("sliderb", true, true)
        };
        let frames = self.animation_in_layer(layer, &spec)?.map(|a| a.frames).unwrap_or_default();
        let nd = skin.texture("sliderb-nd")?.map(|t| cap(t, MAX_FOLLOW_CIRCLE_AREA_SIZE));
        let spec_layer = skin.texture("sliderb-spec")?.map(|t| cap(t, MAX_FOLLOW_CIRCLE_AREA_SIZE));
        let colour = skin.config().slider_ball().unwrap_or(Colour::WHITE);
        let allow_tint = skin.config().allow_slider_ball_tint() == Some(true);
        Ok(Some(SliderBall { layer, frames, nd, spec: spec_layer, colour, allow_tint }))
    }

    /// lazer: OsuSkinComponents.Cursor + LegacyCursor.
    pub fn cursor(&self) -> Result<Option<Cursor>, SkinError> {
        let Some(gate) = self.first_layer(|_, s| s.texture("cursor"))? else { return Ok(None) };
        let skin = self.layer(gate.layer);
        Ok(Some(Cursor {
            layer: gate.layer,
            cursor: gate.value,
            middle: skin.texture("cursormiddle")?,
            centre: skin.config().cursor_centre().unwrap_or(true),
            rotate: skin.config().cursor_rotate().unwrap_or(true),
            expand: self.cursor_expand(),
        }))
    }

    /// lazer: OsuSkinComponents.CursorTrail + LegacyCursorTrail.
    pub fn cursor_trail(&self) -> Result<Option<CursorTrail>, SkinError> {
        let Some(gate) = self.first_layer(|_, s| s.texture("cursortrail"))? else { return Ok(None) };
        let skin = self.layer(gate.layer);
        // Stable decides on the layer that supplies `cursor`, found through the whole chain.
        let disjoint = match self.find_provider("cursor")? {
            Some(l) => self.layer(l).texture("cursormiddle")?.is_none(),
            None => true,
        };
        Ok(Some(CursorTrail {
            layer: gate.layer,
            texture: gate.value,
            rotate: skin.config().cursor_trail_rotate().unwrap_or(true),
            centre: skin.config().cursor_centre().unwrap_or(true),
            disjoint,
        }))
    }

    /// lazer: OsuSkinComponents.SpinnerBody. Per layer: `spinner-top` without `spinner-background` is the new style,
    /// `spinner-background` is the old style; the pieces are then looked up through the chain.
    pub fn spinner(&self) -> Result<Option<Spinner>, SkinError> {
        let Some(gate) = self.first_layer(|_, s| {
            let has_background = s.texture("spinner-background")?.is_some();
            if s.texture("spinner-top")?.is_some() && !has_background {
                Ok(Some(SpinnerStyle::NewStyle))
            } else if has_background {
                Ok(Some(SpinnerStyle::OldStyle))
            } else {
                Ok(None)
            }
        })? else {
            return Ok(None);
        };
        let style = gate.value;
        let names: &[&str] = match style {
            SpinnerStyle::NewStyle => {
                &["spinner-glow", "spinner-bottom", "spinner-top", "spinner-middle2", "spinner-middle", "spinner-approachcircle"]
            }
            SpinnerStyle::OldStyle => &["spinner-background", "spinner-circle", "spinner-metre", "spinner-approachcircle"],
        };
        let mut parts = Vec::new();
        for n in names.iter().chain(["spinner-rpm", "spinner-spin", "spinner-clear"].iter()) {
            parts.push((n.to_string(), self.texture(n)?));
        }
        // The new style draws its approach circle only when the layer supplying `spinner-top` is not the classic skin.
        let approach_circle = match style {
            SpinnerStyle::OldStyle => true,
            SpinnerStyle::NewStyle => match self.find_provider("spinner-top")? {
                Some(l) => !self.layer(l).options().is_classic_default,
                None => false,
            },
        };
        let no_blink = self.config(|c| c.spinner_no_blink()).map(|l| l.value) == Some(true);
        Ok(Some(Spinner {
            gate_layer: gate.layer,
            style,
            parts,
            approach_circle,
            background_colour: self.spinner_background(),
            blink: !no_blink,
            frequency_modulate: self.spinner_frequency_modulate(),
        }))
    }

    /// lazer: LegacySkin.GetDrawableComponent(SkinComponentLookup<HitResult>) and
    /// OsuLegacySkinTransformer lines 132-163. Per layer, first answer wins.
    pub fn judgement(&self, kind: JudgementKind) -> Result<Option<Located<Judgement>>, SkinError> {
        for layer in 0..self.layers().len() {
            let skin = self.layer(layer);
            // getSliderPointTexture: only skins older than 2.0 have them (stable used sliderpoint30/10).
            let slider_point = |hit: JudgementKind| -> Result<Option<Tex>, SkinError> {
                if skin.config().version() < 2.0 {
                    skin.texture(if hit == JudgementKind::LargeTickHit { "sliderpoint30" } else { "sliderpoint10" })
                } else {
                    Ok(None)
                }
            };
            match kind {
                JudgementKind::LargeTickHit | JudgementKind::SliderTailHit => {
                    if let Some(t) = slider_point(kind)? {
                        return Ok(Some(Located { layer, value: Judgement::SliderPoint(t) }));
                    }
                    // base: LegacySkin has no animation for these results -> this layer does not answer.
                    continue;
                }
                JudgementKind::LargeTickMiss | JudgementKind::SliderEndMiss => {
                    let hit = if kind == JudgementKind::LargeTickMiss { JudgementKind::LargeTickHit } else { JudgementKind::SliderTailHit };
                    if slider_point(hit)?.is_some() {
                        // "don't look up the miss texture from any further skins": base ?? Drawable.Empty()
                        return Ok(Some(Located {
                            layer,
                            value: match self.judgement_animation(layer, kind)? {
                                Some(j) => j,
                                None => Judgement::Nothing,
                            },
                        }));
                    }
                }
                _ => {}
            }
            if let Some(j) = self.judgement_animation(layer, kind)? {
                return Ok(Some(Located { layer, value: j }));
            }
        }
        Ok(None)
    }

    /// lazer: LegacySkin.getJudgementAnimation + getParticleTexture + the New/Old piece choice (single layer).
    fn judgement_animation(&self, layer: usize, kind: JudgementKind) -> Result<Option<Judgement>, SkinError> {
        let (name, particle) = match kind {
            JudgementKind::Miss => ("hit0", None),
            JudgementKind::LargeTickMiss => ("slidertickmiss", None),
            JudgementKind::SliderEndMiss => ("sliderendmiss", None),
            JudgementKind::Meh => ("hit50", Some("particle50")),
            JudgementKind::Ok => ("hit100", Some("particle100")),
            JudgementKind::Great => ("hit300", Some("particle300")),
            JudgementKind::LargeTickHit | JudgementKind::SliderTailHit => return Ok(None),
        };
        let spec = AnimationSpec::new(name, true, false);
        let Some(animation) = self.animation_in_layer(layer, &spec)? else { return Ok(None) };
        let particle = match particle {
            Some(p) => self.layer(layer).texture(p)?,
            None => None,
        };
        Ok(Some(Judgement::Animation { animation, particle }))
    }

    /// lazer: GlobalSkinnableContainers.MainHUDComponents: the first layer that "provides legacy resources"
    /// (`<ComboPrefix>-0` or `hitcircle` of its own) supplies the legacy HUD.
    pub fn hud_layer(&self) -> Result<Option<usize>, SkinError> {
        for layer in 0..self.layers().len() {
            if self.has_font_in_layer(layer, Font::Combo)? || self.layer(layer).texture("hitcircle")?.is_some() {
                return Ok(Some(layer));
            }
        }
        Ok(None)
    }

    /// lazer: LegacyHealthDisplay.load. The layer that has `scorebar-bg` decides everything else.
    pub fn health_bar(&self) -> Result<Option<HealthBar>, SkinError> {
        let Some(bg) = self.first_layer(|_, s| s.texture("scorebar-bg"))? else { return Ok(None) };
        let layer = bg.layer;
        let skin = self.layer(layer);
        let new_style = skin.texture("scorebar-marker")?.is_some();
        let fill_spec = AnimationSpec { apply_config_frame_rate: true, ..AnimationSpec::new("scorebar-colour", true, true) };
        let fill = if skin.texture("scorebar-colour-0")?.is_some() {
            self.animation_in_layer(layer, &fill_spec)?
        } else {
            skin.texture("scorebar-colour")?.map(|t| Animation { layer, frames: vec![t], frame_length_ms: None, looping: true })
        };
        Ok(Some(HealthBar {
            layer,
            new_style,
            bg: bg.value,
            fill,
            marker: skin.texture("scorebar-marker")?,
            ki: skin.texture("scorebar-ki")?,
            ki_danger: skin.texture("scorebar-kidanger")?,
            ki_danger2: skin.texture("scorebar-kidanger2")?,
        }))
    }

    /// lazer: LegacyJudgementPieceOld/New use the skin's `LegacySetting.Version` to choose miss motion; and
    /// LegacyMainCirclePiece fades the number out only for skins newer than 1.0.
    pub fn hit_number_fades_with_circle(&self) -> bool {
        self.version() <= 1.0
    }

    /// lazer: LegacySliderBall.onHitObjectApplied: ball frame time for a slider of the given velocity
    /// (osu!pixels per ms): `max(0.15 / velocity * 1000/60, 1000/60)` ms.
    pub fn slider_ball_frame_delay_ms(velocity: f64) -> f64 {
        let sixty = 1000.0 / 60.0;
        (0.15 / velocity * sixty).max(sixty)
    }
}

/// lazer: LegacySpriteText parameters for the hit circle number.
#[derive(Debug, Clone)]
pub struct NumberFont {
    pub provider_layer: usize,
    pub spec: FontSpec,
    /// A blanket 0.8x ("stable applies a blanket 0.8x scale to hitcircle fonts").
    pub scale: f32,
    /// `MaxSizePerGlyph`: 128*2/0.8 = 320 display units each way.
    pub max_glyph_size: (f32, f32),
}

#[derive(Debug, Clone)]
pub struct ReverseArrow {
    /// `reversearrow` looked up through the chain, capped to 256x256.
    pub texture: Option<Located<Tex>>,
    /// True when the image comes from the classic skin: black arrow on light combo colours
    /// (`R+G+B > 600/255` as 0..1 floats), else white.
    pub tint_black_on_light_combo: bool,
    /// Skin version <= 1: the arrow also rotates +-5.625 degrees while pulsing.
    pub rotates: bool,
}

#[derive(Debug, Clone)]
pub struct SliderBall {
    pub layer: usize,
    /// `sliderb0`, `sliderb1`, ... (or the single `sliderb`), capped to 384x384.
    pub frames: Vec<Tex>,
    /// `sliderb-nd`, drawn behind the ball, tinted (5,5,5).
    pub nd: Option<Tex>,
    /// `sliderb-spec`, drawn additively on top.
    pub spec: Option<Tex>,
    /// `[Colours] SliderBall` of this layer only, white when absent.
    pub colour: Colour,
    /// `AllowSliderBallTint` is exactly true in this layer: the combo colour replaces `colour`.
    pub allow_tint: bool,
}

#[derive(Debug, Clone)]
pub struct Cursor {
    pub layer: usize,
    pub cursor: Tex,
    /// `cursormiddle` of the same layer only.
    pub middle: Option<Tex>,
    /// `CursorCentre`: images centred (true) or anchored at their top left corner.
    pub centre: bool,
    /// `CursorRotate`: the cursor image turns once per 10 s.
    pub rotate: bool,
    /// `CursorExpand` through the chain (OsuCursor): grows on press.
    pub expand: bool,
}

#[derive(Debug, Clone)]
pub struct CursorTrail {
    pub layer: usize,
    pub texture: Tex,
    pub rotate: bool,
    pub centre: bool,
    /// True when the layer supplying `cursor` has no `cursormiddle`: the trail is a series of separate stamps
    /// (fade 150 ms, blending normal, every 1000/60 ms); false: a smooth additive trail (fade 500 ms).
    pub disjoint: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SpinnerStyle {
    NewStyle,
    OldStyle,
}

#[derive(Debug, Clone)]
pub struct Spinner {
    pub gate_layer: usize,
    pub style: SpinnerStyle,
    /// Image name and chain lookup result; the style's own pieces then `spinner-rpm`, `spinner-spin`, `spinner-clear`.
    pub parts: Vec<(String, Option<Located<Tex>>)>,
    /// Whether the approach circle is drawn (always for the old style).
    pub approach_circle: bool,
    pub background_colour: Colour,
    /// Old style: the metre blinks unless `SpinnerNoBlink` is true.
    pub blink: bool,
    pub frequency_modulate: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum JudgementKind {
    Miss,
    Meh,
    Ok,
    Great,
    LargeTickMiss,
    SliderEndMiss,
    LargeTickHit,
    SliderTailHit,
}

#[derive(Debug, Clone)]
pub enum Judgement {
    /// `hit0`/`hit50`/... frames (60 fps unless the skin says otherwise: it never does for judgements) and the
    /// skin's own particle image. Particle present = lazer's "new" piece, else the "old" piece.
    Animation { animation: Animation, particle: Option<Tex> },
    /// `sliderpoint30` / `sliderpoint10` of an old (< 2.0) skin.
    SliderPoint(Tex),
    /// Deliberately nothing (lazer stops looking so the classic skin's miss image is not shown).
    Nothing,
}

#[derive(Debug, Clone)]
pub struct HealthBar {
    pub layer: usize,
    /// `scorebar-marker` present in the layer that has `scorebar-bg`.
    pub new_style: bool,
    pub bg: Tex,
    /// `scorebar-colour` (animated when `scorebar-colour-0` exists).
    pub fill: Option<Animation>,
    pub marker: Option<Tex>,
    pub ki: Option<Tex>,
    pub ki_danger: Option<Tex>,
    pub ki_danger2: Option<Tex>,
}

/// Names of the files in lazer's built-in classic skin (osu.Game.Resources 2026.1126.0, `Skins/Legacy`,
/// the `@2x` and extension dropped) that osu!standard looks for. Names only, read from the package's resource list;
/// the files are not in this repository. An element missing from the user's skin and absent here is not drawn.
pub const CLASSIC_DEFAULT_IMAGES: &[&str] = &[
    "approachcircle", "cursor", "cursormiddle", "cursortrail", "cursor-smoke", "followpoint", "hit0", "hit50", "hit100", "hit300",
    "hitcircle", "hitcircleoverlay", "lighting", "particle50", "particle100", "particle300", "reversearrow",
    "scorebar-bg", "scorebar-colour", "scorebar-marker", "sliderb-nd", "sliderb-spec", "sliderb0", "sliderb1", "sliderb2",
    "sliderb3", "sliderb4", "sliderb5", "sliderb6", "sliderb7", "sliderb8", "sliderb9", "sliderendmiss", "sliderfollowcircle",
    "sliderscorepoint", "slidertickmiss", "spinner-approachcircle", "spinner-bottom", "spinner-circle", "spinner-clear",
    "spinner-glow", "spinner-middle", "spinner-middle2", "spinner-rpm", "spinner-spin", "spinner-top", "star2",
    "default-0", "default-1", "default-2", "default-3", "default-4", "default-5", "default-6", "default-7", "default-8",
    "default-9", "score-0", "score-1", "score-2", "score-3", "score-4", "score-5", "score-6", "score-7", "score-8", "score-9",
    "score-comma", "score-dot", "score-percent", "score-x",
];

/// Sample names (without extension) in the classic skin, for the three banks.
pub const CLASSIC_DEFAULT_SAMPLES: &[&str] = &[
    "normal-hitnormal", "normal-hitwhistle", "normal-hitfinish", "normal-hitclap", "normal-sliderslide", "normal-slidertick",
    "normal-sliderwhistle", "soft-hitnormal", "soft-hitwhistle", "soft-hitfinish", "soft-hitclap", "soft-sliderslide",
    "soft-slidertick", "soft-sliderwhistle", "drum-hitnormal", "drum-hitwhistle", "drum-hitfinish", "drum-hitclap",
    "drum-sliderslide", "drum-slidertick", "drum-sliderwhistle", "spinnerspin", "spinnerbonus",
];

/// Whether lazer's classic skin has an image of that component name.
pub fn classic_has_image(name: &str) -> bool {
    CLASSIC_DEFAULT_IMAGES.iter().any(|n| n.eq_ignore_ascii_case(name))
}

/// Whether lazer's classic skin has a sample of that name.
pub fn classic_has_sample(name: &str) -> bool {
    CLASSIC_DEFAULT_SAMPLES.iter().any(|n| n.eq_ignore_ascii_case(name))
}
