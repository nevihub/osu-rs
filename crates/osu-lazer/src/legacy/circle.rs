//! `LegacyMainCirclePiece` (the hit circle body of a file skin: circle, overlay and number), `LegacyKiaiFlashingDrawable` and
//! `LegacyApproachCircle`.
//!
//! lazer: osu.Game.Rulesets.Osu/Skinning/Legacy/LegacyMainCirclePiece.cs, LegacyApproachCircle.cs, LegacySliderHeadHitCircle.cs,
//! osu.Game/Skinning/LegacyKiaiFlashingDrawable.cs, osu.Game/Skinning/LegacyColourCompatibility.cs.
//!
//! `LegacyKiaiFlashingDrawable` is a `BeatSyncedContainer`: the playfield feeds each piece a [`BeatSource`] (the map's control points on
//! the gameplay clock, `GameplayClockContainer`'s `IBeatSyncProvider`) and the piece flashes on a kiai beat (`update_beat`).

use super::skin::{CirclePics, LegacyFieldSkin};
use crate::argon::fx::{fade_out, fade_to, scale_to};
use crate::main_menu::beat::{BeatSource, BeatSynced};
use crate::argon::main_circle_piece::ArmedState;
use crate::argon::pieces::OBJECT_DIMENSIONS;
use osu_ui::{v2, Anchor, Axes, BlendingParameters, Color4, ColourInfo, Easing, Kind, NodeId, Op, Texture, Tree};

/// lazer: LegacyColourCompatibility.DisallowZeroAlpha
pub fn disallow_zero_alpha(c: Color4) -> Color4 {
    if c.a == 0.0 {
        Color4::new(c.r, c.g, c.b, 1.0)
    } else {
        c
    }
}

fn centre(tree: &mut Tree, n: NodeId) {
    tree.set_anchor(n, Anchor::CENTRE);
    tree.set_origin(n, Anchor::CENTRE);
}

/// C#'s `(byte)(float)` for a value in the byte range, and its wrap for one outside (the unchecked cast of a float through `int`).
fn byte_of(v: f32) -> i32 {
    ((v as i32) & 0xff).max(0)
}

/// lazer: `LegacyKiaiFlashingDrawable(() => new Sprite { Texture = ... })`: a container that autosizes around two copies of the
/// sprite, the second additive at alpha 0 (the kiai flash).
pub struct KiaiFlashingDrawable {
    pub root: NodeId,
    /// the sprite the object's colour is on
    pub sprite: NodeId,
    /// `FlashingDrawable`
    pub flashing: NodeId,
    /// the `BeatSyncedContainer` state
    beat: BeatSynced,
}

impl KiaiFlashingDrawable {
    pub fn add(tree: &mut Tree, parent: NodeId, texture: Option<&Texture>) -> KiaiFlashingDrawable {
        let root = tree.add(parent, Kind::Container);
        tree.set_type_name(root, "LegacyKiaiFlashingDrawable");
        // An auto-sized composite reads its size from its children whenever the size is asked for (`Width` / `Height`), also in a drawable
        // that is not alive yet (a slider's tail before its time); osu-ui computes it in the update of an alive subtree only, so the size
        // the update would find (the sprite's) is written first.
        if let Some(t) = texture {
            tree.set_size(root, v2(t.display_width(), t.display_height()));
        }
        tree.set_auto_size_axes(root, Axes::BOTH);
        centre(tree, root);
        let sprite_with = |tree: &mut Tree| {
            let s = tree.add(root, Kind::Sprite);
            tree.set_texture(s, texture.cloned());
            centre(tree, s);
            s
        };
        let sprite = sprite_with(tree);
        let flashing = sprite_with(tree);
        tree.set_alpha(flashing, 0.0);
        tree.set_blending(flashing, BlendingParameters::ADDITIVE);
        KiaiFlashingDrawable { root, sprite, flashing, beat: BeatSynced::new(0.0) }
    }

    /// lazer: `LegacyKiaiFlashingDrawable.flash_opacity`
    const FLASH_OPACITY: f32 = 0.3;

    /// lazer: `BeatSyncedContainer.Update` and `LegacyKiaiFlashingDrawable.OnNewBeat`; `time` is the gameplay clock's time. Called for a
    /// drawable that is in the update tree (a live hit object's piece).
    pub fn update_beat(&mut self, tree: &mut Tree, src: &BeatSource, time: f64) {
        let Some(beat) = self.beat.update(src, time, 1.0) else { return };
        if !beat.effect.kiai {
            return;
        }
        // `using (BeginDelayedSequence(-TimeSinceLastBeat))` around the container's `OnNewBeat`
        tree.begin_delayed_sequence(self.root, beat.sequence_delay, true);
        let s = fade_to(tree, self.flashing, Self::FLASH_OPACITY, 0.0, Easing::None);
        let s = tree.seq_then(s, 0.0);
        tree.seq_append_op(s, Op::FadeOut { duration: (beat.timing.beat_length - 80.0).max(80.0), easing: Easing::OutSine });
        tree.end_delayed_sequence(self.root, beat.sequence_delay, true);
    }

    /// lazer: `KiaiGlowColour` and `Colour` of the accent colour handler in `LegacyMainCirclePiece.LoadComplete`.
    pub fn set_accent_colour(&self, tree: &mut Tree, colour: Color4) {
        // `300 - (int)(R * 255) - ...`: the `int` casts do not wrap (a combo colour component above 1 gives a negative sum), the
        // `(byte)` casts below do
        let add = 25.max(300 - (colour.r * 255.0) as i32 - (colour.g * 255.0) as i32 - (colour.b * 255.0) as i32);
        let tint = |c: f32| (((byte_of(c * 255.0) + add).min(255)) as f32) / 255.0;
        let kiai = Color4::new(tint(colour.r), tint(colour.g), tint(colour.b), 1.0);
        tree.set_colour(self.root, ColourInfo::from_color4(disallow_zero_alpha(colour)));
        tree.set_colour(self.flashing, ColourInfo::from_color4(disallow_zero_alpha(kiai)));
    }
}

/// Which pictures a `LegacyMainCirclePiece` takes: `new LegacyMainCirclePiece()` (hit circle, `hitcircle`), the slider head's
/// `LegacySliderHeadHitCircle` (`sliderstartcircle`, with a number) or the tail's `LegacyMainCirclePiece("sliderendcircle", false)`.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum CircleKind {
    HitCircle,
    SliderHead,
    SliderTail,
}

impl CircleKind {
    pub fn type_name(self) -> &'static str {
        match self {
            CircleKind::SliderHead => "LegacySliderHeadHitCircle",
            _ => "LegacyMainCirclePiece",
        }
    }

    fn has_number(self) -> bool {
        self != CircleKind::SliderTail
    }

    fn pics(self, skin: &LegacyFieldSkin) -> &CirclePics {
        match self {
            CircleKind::HitCircle => &skin.hit_circle,
            CircleKind::SliderHead => &skin.slider_start,
            CircleKind::SliderTail => &skin.slider_end,
        }
    }
}

/// lazer: LegacyMainCirclePiece (and LegacySliderHeadHitCircle, whose only addition is proxying the overlay layer into the slider).
pub struct LegacyMainCirclePiece {
    pub root: NodeId,
    pub circle: KiaiFlashingDrawable,
    /// `OverlayLayer`
    pub overlay_layer: NodeId,
    overlay_sprite: Option<NodeId>,
    /// the `SkinnableSpriteText` that holds the number, and its text
    number: Option<NodeId>,
    number_text: Option<NodeId>,
    /// `SkinConfiguration.LegacySetting.Version`
    version: Option<f32>,
    hit_animations: bool,
}

impl LegacyMainCirclePiece {
    /// lazer: `LegacyMainCirclePiece.load`.
    pub fn add(tree: &mut Tree, parent: NodeId, skin: &LegacyFieldSkin, kind: CircleKind, hit_animations: bool) -> LegacyMainCirclePiece {
        let pics = kind.pics(skin);
        let root = tree.add(parent, Kind::Container);
        tree.set_type_name(root, kind.type_name());
        tree.set_size(root, OBJECT_DIMENSIONS);
        // the piece sits in a `SkinnableDrawable` the drawable made (anchor and origin of the piece are the container's defaults, set
        // by `SkinnableDrawable.Reload` to the centre for a drawable that confines to its size)
        centre(tree, root);

        let circle = KiaiFlashingDrawable::add(tree, root, pics.circle.as_ref());

        let overlay_layer = tree.add(root, Kind::Container);
        centre(tree, overlay_layer);
        let mut number = None;
        let mut number_text = None;
        if kind.has_number() {
            // `SkinnableSpriteText(HitCircleText, ..., confineMode: NoScaling)`: a `LegacySpriteText(LegacyFont.HitCircle)` scaled by 0.8
            let skinnable = tree.add(overlay_layer, Kind::Container);
            tree.set_type_name(skinnable, "SkinnableSpriteText");
            centre(tree, skinnable);
            tree.set_relative_size_axes(skinnable, Axes::BOTH);
            let text = match &skin.number_font {
                Some(font) => {
                    let t = crate::hud::legacy::text::legacy_sprite_text(tree, skinnable, font, false);
                    // stable applies a blanket 0.8x scale to hitcircle fonts
                    tree.set_scale(t, v2(0.8, 0.8));
                    t
                }
                None => {
                    // `new OsuSpriteText { Font = OsuFont.Numeric.With(size: 40), UseFullGlyphHeight = false }`
                    let t = tree.add(skinnable, Kind::Text);
                    crate::text::init_osu_sprite_text(tree, t);
                    tree.set_font(t, osu_ui::OsuFont::get_font(osu_ui::Typeface::Venera, 40.0, osu_ui::FontWeight::Bold, false, false));
                    tree.set_use_full_glyph_height(t, false);
                    t
                }
            };
            centre(tree, text);
            number = Some(skinnable);
            number_text = Some(text);
        }
        let overlay_sprite = pics.overlay.as_ref().map(|_| {
            // the overlay is a `Sprite` without a texture when the skin has none (nothing is drawn)
            let depth = if skin.config.overlay_above_number { f32::MIN } else { 0.0 };
            let s = tree.add_with_depth(overlay_layer, Kind::Sprite, depth);
            tree.set_texture(s, pics.overlay.clone());
            centre(tree, s);
            s
        });
        // lazer: LegacyMainCirclePiece.load creates the flash proxy after
        // OverlayLayer. It inherits the circle's tint but draws above the rim.
        tree.create_proxy(root, circle.flashing);
        LegacyMainCirclePiece { root, circle, overlay_layer, overlay_sprite, number, number_text, version: skin.config.version, hit_animations }
    }

    /// The `BeatSyncedContainer` update of the piece's `LegacyKiaiFlashingDrawable`.
    pub fn update_beat(&mut self, tree: &mut Tree, src: &BeatSource, time: f64) {
        self.circle.update_beat(tree, src, time);
    }

    /// lazer: `indexInCurrentCombo.BindValueChanged(index => hitCircleText.Text = (index.NewValue + 1).ToString(), true)`
    pub fn set_index_in_combo(&self, tree: &mut Tree, index: i32) {
        if let Some(t) = self.number_text {
            tree.set_text(t, &(index + 1).to_string());
        }
    }

    /// lazer: the `accentColour.BindValueChanged` of `LoadComplete`.
    pub fn set_accent_colour(&mut self, tree: &mut Tree, colour: Color4) {
        self.circle.set_accent_colour(tree, colour);
    }

    /// lazer: LegacyMainCirclePiece.updateStateTransforms (`ApplyCustomUpdateState`): only a hit does anything.
    pub fn update_state_transforms(&mut self, tree: &mut Tree, hit_state_update_time: f64, state: ArmedState) {
        const LEGACY_FADE_DURATION: f64 = 240.0;
        if state != ArmedState::Hit {
            return;
        }
        let seq = tree.begin_absolute_sequence(self.root, hit_state_update_time, true);
        fade_out(tree, self.circle.root, LEGACY_FADE_DURATION, Easing::None);
        scale_to(tree, self.circle.root, v2(1.4, 1.4), LEGACY_FADE_DURATION, Easing::Out);
        if let Some(o) = self.overlay_sprite {
            fade_out(tree, o, LEGACY_FADE_DURATION, Easing::None);
            scale_to(tree, o, v2(1.4, 1.4), LEGACY_FADE_DURATION, Easing::Out);
        }
        if let Some(n) = self.number {
            if self.version.is_some_and(|v| v > 1.0) {
                // legacy skins of version 2.0 and newer only apply very short fade out to the number piece. With hit animations off the
                // fade is bypassed here (the number fades slightly slower than the other components)
                if self.hit_animations {
                    fade_out(tree, n, LEGACY_FADE_DURATION / 4.0, Easing::None);
                }
            } else {
                // old skins scale and fade it normally along other pieces
                fade_out(tree, n, LEGACY_FADE_DURATION, Easing::None);
                scale_to(tree, n, v2(1.4, 1.4), LEGACY_FADE_DURATION, Easing::Out);
            }
        }
        tree.end_absolute_sequence(seq);
    }
}

/// lazer: LegacyApproachCircle: a `Sprite` with the `approachcircle` texture, in the object's accent colour.
pub fn add_approach_circle(tree: &mut Tree, parent: NodeId, skin: &LegacyFieldSkin) -> NodeId {
    let s = tree.add(parent, Kind::Sprite);
    tree.set_type_name(s, "LegacyApproachCircle");
    tree.set_texture(s, skin.approach_circle.clone());
    s
}
