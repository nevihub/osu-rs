//! The legacy (file skin) pieces of a slider: the body's colours, `LegacySliderBall`, `LegacyFollowCircle` and `LegacyReverseArrow`.
//!
//! lazer: osu.Game.Rulesets.Osu/Skinning/Legacy/LegacySliderBody.cs, LegacySliderBall.cs, LegacyFollowCircle.cs, LegacyReverseArrow.cs,
//! LegacySliderHeadHitCircle.cs (in `circle.rs`), osu.Game/Utils/LegacyUtils.cs.
//!
//! The shadow ring is `PathState::shadow` (`set_path_shadow`), drawn by the renderer's slider shader (unit test `lazer_slider_shadow_ring`).
//!
//! The body, ball, follow circle, arrows and ticks are checked against lazer's pixels: `tests/it/legacy_pixels.rs` (goldens
//! `reference/golden/ui/legacy-pixels-a`, `check/capture_legacy_pixels.sh`). The body's colour ramp is sampled from the 1D path texture
//! lazer builds (`legacy_texel_colour` in osu-render's `slider.wgsl`), which softens the border's edges.
//!
//! A skin without `sliderfollowcircle` or `sliderb`: the pieces come from the first source of the chain that has them (`LegacyFieldSkin::load`
//! asks each layer), the classic skin behind the user's, as lazer's `SkinManager` does; test `legacy_missing_slider_pieces_fall_back_like_lazer`.
//! A chain in which no source has them leaves the piece out (an empty `SkinnableDrawable`); the classic skin always has them.

use super::animation::TextureAnimation;
use super::skin::{BallPics, Frames};
use osu_ui::{v2, Anchor, Axes, BlendingParameters, Color4, ColourInfo, Easing, Kind, NodeId, Tree};

/// `OsuLegacySkinTransformer.LEGACY_CIRCLE_RADIUS` over `OsuHitObject.OBJECT_RADIUS`: `1 - 59 / 64`
pub const SHADOW_PORTION: f32 = 1.0 - (64.0 - 5.0) / 64.0;
/// `LegacyDrawableSliderPath.ColourAt`'s `border_portion`
pub const BORDER_PORTION: f32 = 0.1875;
/// `LegacySkinExtensions.SIXTY_FRAME_TIME`
pub const SIXTY_FRAME_TIME: f64 = 1000.0 / 60.0;

fn centre(tree: &mut Tree, n: NodeId) {
    tree.set_anchor(n, Anchor::CENTRE);
    tree.set_origin(n, Anchor::CENTRE);
}

/// `Interpolation.ValueAt(double time, float val1, float val2, double startTime, double endTime, Easing)`
pub fn value_at(time: f64, v1: f32, v2: f32, start: f64, end: f64, easing: Easing) -> f32 {
    if v1 == v2 {
        return v1;
    }
    let current = time - start;
    let duration = end - start;
    if current == 0.0 {
        return v1;
    }
    if duration == 0.0 {
        return v2;
    }
    let t = easing.apply(current / duration);
    (f64::from(v1) + t * (f64::from(v2) - f64::from(v1))) as f32
}

/// lazer: LegacySliderBody.LegacyDrawableSliderPath.lighten ("a way more friendly to dark or strong colours")
fn lighten(c: Color4, amount: f32) -> Color4 {
    let amount = amount * 0.5;
    let f = |v: f32| (v * (1.0 + 0.5 * amount) + 1.0 * amount).min(1.0);
    Color4::new(f(c.r), f(c.g), f(c.b), c.a)
}

/// lazer: LegacySliderBody.GetBodyAccentColour: the skin's `SliderTrackOverride` or the object's accent colour, at alpha 0.7 ("legacy
/// skins use a constant value for slider track alpha, regardless of the source colour").
pub fn body_accent(track_override: Option<Color4>, accent: Color4) -> Color4 {
    let c = track_override.unwrap_or(accent);
    Color4::new(c.r, c.g, c.b, 0.7)
}

/// lazer: LegacyDrawableSliderPath.ColourAt over the radius, as the three colours of `osu-ui`'s path: the border colour up to
/// `BORDER_PORTION`, then a straight ramp from the outer colour (`AccentColour.Darken(0.1f)`) to the inner one (`lighten(AccentColour, 0.5f)`).
pub fn body_colours(border: Color4, body_accent: Color4) -> (Color4, Color4, Color4, f32) {
    let outer = crate::argon::colour::darken(body_accent, 0.1);
    let inner = lighten(body_accent, 0.5);
    (border, outer, inner, BORDER_PORTION)
}

/// `LegacySliderBall` and its three layers.
pub struct LegacyBall {
    pub root: NodeId,
    pub nd: NodeId,
    pub spec: NodeId,
    pub anim: TextureAnimation,
}

impl LegacyBall {
    /// lazer: LegacySliderBall.load and `onHitObjectApplied` (`velocity` is `Slider.Velocity`; `animation_start` the slider's
    /// `AnimationStartTime`).
    pub fn add(tree: &mut Tree, parent: NodeId, pics: &BallPics, ball_colour: Color4, velocity: f64, animation_start: f64) -> LegacyBall {
        let root = tree.add(parent, Kind::Container);
        tree.set_type_name(root, "LegacySliderBall");
        tree.set_auto_size_axes(root, Axes::BOTH);
        centre(tree, root);
        let nd = tree.add(root, Kind::Sprite);
        centre(tree, nd);
        tree.set_texture(nd, pics.nd.clone());
        // `new Color4(5, 5, 5, 255)`
        tree.set_colour(nd, ColourInfo::from_color4(Color4::new(5.0 / 255.0, 5.0 / 255.0, 5.0 / 255.0, 1.0)));
        let frame_delay = (0.15 / velocity * SIXTY_FRAME_TIME).max(SIXTY_FRAME_TIME);
        let anim = TextureAnimation::add(tree, root, &pics.frames, frame_delay, animation_start);
        centre(tree, anim.root);
        tree.set_colour(anim.root, ColourInfo::from_color4(ball_colour));
        let spec = tree.add(root, Kind::Sprite);
        centre(tree, spec);
        tree.set_texture(spec, pics.spec.clone());
        tree.set_blending(spec, BlendingParameters::ADDITIVE);
        LegacyBall { root, nd, spec, anim }
    }

    /// lazer: LegacySliderBall.UpdateAfterChildren: "undo rotation on layers which should not be rotated". `applied` is the parent's rotation.
    pub fn undo_rotation(&self, tree: &mut Tree, applied: f32) {
        tree.set_rotation(self.nd, -applied);
        tree.set_rotation(self.spec, -applied);
    }

    /// The `accentColour.BindValueChanged(a => ballAnimation.Colour = a.NewValue, true)` of `AllowSliderBallTint`.
    pub fn tint(&self, tree: &mut Tree, colour: Color4) {
        tree.set_colour(self.anim.root, ColourInfo::from_color4(colour));
    }
}

/// `LegacyFollowCircle`: the content (a `Sprite`, or an animation) at half scale.
pub struct LegacyFollow {
    pub root: NodeId,
    pub anim: Option<TextureAnimation>,
}

impl LegacyFollow {
    /// lazer: LegacyFollowCircle's constructor around `GetAnimation("sliderfollowcircle", ...)` (a `Sprite` for one frame).
    pub fn add(tree: &mut Tree, parent: NodeId, pics: &Frames, animation_start: f64) -> LegacyFollow {
        let root = tree.add(parent, Kind::Container);
        tree.set_type_name(root, "LegacyFollowCircle");
        centre(tree, root);
        tree.set_relative_size_axes(root, Axes::BOTH);
        let mut anim = None;
        let content = if pics.frames.len() == 1 {
            let s = tree.add(root, Kind::Sprite);
            tree.set_texture(s, Some(pics.frames[0].clone()));
            s
        } else {
            let a = TextureAnimation::add(tree, root, &pics.frames, pics.frame_length_ms, animation_start);
            let n = a.root;
            anim = Some(a);
            n
        };
        // `animationContent.Scale *= 0.5f`: follow circles are 2x the hitcircle resolution in legacy skins
        tree.set_scale(content, v2(0.5, 0.5));
        centre(tree, content);
        LegacyFollow { root, anim }
    }
}
