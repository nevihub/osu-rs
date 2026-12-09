//! lazer: osu.Game.Rulesets.Osu/Skinning/Argon/ArgonMainCirclePiece.cs ArgonMainCirclePiece (the Argon hit circle's body).

use super::colour::{darken, opacity};
use super::fx::{fade_colour, fade_out, fade_to, resize_to};
use super::pieces::{add_circle, add_circular_container, add_ring_piece, gradient_vertical, FlashPiece, KiaiFlash, OBJECT_DIMENSIONS, OBJECT_RADIUS};
use osu_ui::transform::{Member, Value};
use osu_ui::{v2, Anchor, Color4, ColourInfo, Easing, FontWeight, Kind, NodeId, OsuFont, Tree, Typeface};

/// `DrawableHitObject.State`
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum ArmedState {
    Idle,
    Hit,
    Miss,
}

impl ArmedState {
    pub fn name(self) -> &'static str {
        match self {
            ArmedState::Idle => "Idle",
            ArmedState::Hit => "Hit",
            ArmedState::Miss => "Miss",
        }
    }
}

pub const BORDER_THICKNESS: f32 = (OBJECT_RADIUS * 2.0) * (2.0 / 58.0);
pub const GRADIENT_THICKNESS: f32 = BORDER_THICKNESS * 2.5;
pub const OUTER_GRADIENT_SIZE: f32 = (OBJECT_RADIUS * 2.0) - BORDER_THICKNESS * 4.0;
pub const INNER_GRADIENT_SIZE: f32 = OUTER_GRADIENT_SIZE - GRADIENT_THICKNESS * 2.0;
pub const INNER_FILL_SIZE: f32 = INNER_GRADIENT_SIZE - GRADIENT_THICKNESS * 2.0;

pub struct ArgonMainCirclePiece {
    pub root: NodeId,
    outer_fill: NodeId,
    outer_gradient: NodeId,
    inner_gradient: NodeId,
    inner_fill: NodeId,
    border: NodeId,
    number: NodeId,
    pub flash: FlashPiece,
    pub kiai_container: NodeId,
    pub kiai_flash: KiaiFlash,
    /// `drawableObject.AccentColour` as last given to `set_accent_colour`.
    accent: Color4,
    /// `OsuSetting.HitLighting`
    hit_lighting: bool,
}

impl ArgonMainCirclePiece {
    /// lazer: ArgonMainCirclePiece(bool withOuterFill). `circulars` collects the CircularContainers (their `Update`).
    pub fn add(tree: &mut Tree, parent: NodeId, with_outer_fill: bool, hit_lighting: bool, circulars: &mut Vec<NodeId>) -> ArgonMainCirclePiece {
        let root = tree.add(parent, Kind::Container);
        tree.set_type_name(root, "ArgonMainCirclePiece");
        tree.set_anchor(root, Anchor::CENTRE);
        tree.set_origin(root, Anchor::CENTRE);

        let centred = |tree: &mut Tree, n: NodeId| {
            tree.set_anchor(n, Anchor::CENTRE);
            tree.set_origin(n, Anchor::CENTRE);
        };

        // outerFill: renders dark fill
        let outer_fill = add_circle(tree, root, circulars);
        centred(tree, outer_fill);
        // Slightly inset to prevent bleeding outside the ring
        tree.set_size(outer_fill, OBJECT_DIMENSIONS - v2(1.0, 1.0));
        tree.set_alpha(outer_fill, if with_outer_fill { 1.0 } else { 0.0 });
        // outerGradient: renders the outer bright gradient
        let outer_gradient = add_circle(tree, root, circulars);
        tree.set_size(outer_gradient, v2(OUTER_GRADIENT_SIZE, OUTER_GRADIENT_SIZE));
        centred(tree, outer_gradient);
        // innerGradient: renders the inner bright gradient
        let inner_gradient = add_circle(tree, root, circulars);
        tree.set_size(inner_gradient, v2(INNER_GRADIENT_SIZE, INNER_GRADIENT_SIZE));
        centred(tree, inner_gradient);
        // innerFill: renders the inner dark fill
        let inner_fill = add_circle(tree, root, circulars);
        tree.set_size(inner_fill, v2(INNER_FILL_SIZE, INNER_FILL_SIZE));
        centred(tree, inner_fill);

        let kiai_container = add_circular_container(tree, root, circulars);
        centred(tree, kiai_container);
        let kiai_flash = KiaiFlash::add(tree, kiai_container);
        tree.set_size(kiai_container, OBJECT_DIMENSIONS);

        let number = tree.add(root, Kind::Text);
        tree.set_type_name(number, "OsuSpriteText");
        tree.set_font(number, OsuFont::get_font(Typeface::Torus, 52.0, FontWeight::Bold, false, false));
        tree.set_shadow(number, true);
        centred(tree, number);
        tree.set_y(number, -2.0);
        tree.set_text(number, "1");

        let flash = FlashPiece::add(tree, root, circulars);
        let border = add_ring_piece(tree, root, BORDER_THICKNESS, circulars);

        tree.set_size(root, OBJECT_DIMENSIONS);

        ArgonMainCirclePiece {
            root,
            outer_fill,
            outer_gradient,
            inner_gradient,
            inner_fill,
            border,
            number,
            flash,
            kiai_container,
            kiai_flash,
            accent: Color4::new(0.5, 0.5, 0.5, 1.0), // Bindable<Color4>(Color4.Gray)
            hit_lighting,
        }
    }

    /// The `BeatSyncedContainer` update of the piece's `KiaiFlash`.
    pub fn update_beat(&mut self, tree: &mut Tree, src: &crate::main_menu::beat::BeatSource, time: f64) {
        self.kiai_flash.update_beat(tree, src, time);
    }

    /// lazer: `indexInCurrentCombo.BindValueChanged(index => number.Text = (index.NewValue + 1).ToString(), true)`
    pub fn set_index_in_combo(&self, tree: &mut Tree, index: i32) {
        tree.set_text(self.number, &(index + 1).to_string());
    }

    /// lazer: the `accentColour.BindValueChanged` of LoadComplete (the colours). The scheduled part (apply and clear the transforms, then
    /// `updateStateTransforms`) is `rebuild_state_transforms`: the caller runs it where the framework's scheduler would.
    pub fn set_accent_colour(&mut self, tree: &mut Tree, colour: Color4) {
        self.accent = colour;
        // A colour transform is applied.
        // Without removing transforms first, when it is rewound it may apply an old colour.
        tree.clear_transforms(self.outer_gradient, Some(Member::Colour));
        tree.set_colour(self.outer_gradient, gradient_vertical(colour, darken(colour, 0.1)));
        tree.set_colour(self.kiai_container, ColourInfo::from_color4(colour));
        let dark = ColourInfo::from_color4(darken(colour, 4.0));
        tree.set_colour(self.outer_fill, dark);
        tree.set_colour(self.inner_fill, dark);
        tree.set_colour(self.inner_gradient, gradient_vertical(darken(colour, 0.5), darken(colour, 0.6)));
        tree.set_colour(self.flash.node, ColourInfo::from_color4(colour));
    }

    /// The scheduled action of the accent colour binding:
    /// `ApplyTransformsAt(double.MinValue, true); ClearTransformsAfter(double.MinValue, true); updateStateTransforms(...)`.
    pub fn rebuild_state_transforms(&mut self, tree: &mut Tree, hit_state_update_time: f64, state: ArmedState) {
        tree.apply_transforms_at(self.root, f64::MIN, true);
        tree.clear_transforms_after(self.root, f64::MIN, true, None);
        self.update_state_transforms(tree, hit_state_update_time, state);
    }

    /// lazer: ArgonMainCirclePiece.updateStateTransforms (`ApplyCustomUpdateState`).
    pub fn update_state_transforms(&mut self, tree: &mut Tree, hit_state_update_time: f64, state: ArmedState) {
        let seq = tree.begin_absolute_sequence(self.root, hit_state_update_time, true);
        if state == ArmedState::Hit {
            // Fade out time is at a maximum of 800. Must match `DrawableHitCircle`'s arbitrary lifetime spec.
            const FADE_OUT_TIME: f64 = 800.0;
            const FLASH_IN_DURATION: f64 = 150.0;
            const RESIZE_DURATION: f64 = 400.0;
            const SHRINK_SIZE: f32 = 0.8;

            // Animating with the number present is distracting.
            // The number disappearing is hidden by the bright flash.
            fade_out(tree, self.number, FLASH_IN_DURATION / 2.0, Easing::None);

            // The fill layers add too much noise during the explosion animation.
            // They will be hidden by the additive effects anyway.
            fade_out(tree, self.outer_fill, FLASH_IN_DURATION, Easing::OutQuint);
            fade_out(tree, self.inner_fill, FLASH_IN_DURATION, Easing::OutQuint);

            // The inner-most gradient should actually be resizing, but is only visible for
            // a few milliseconds before it's hidden by the flash, so it's pointless overhead to bother with it.
            fade_out(tree, self.inner_gradient, FLASH_IN_DURATION, Easing::OutQuint);

            // The border is always white, but after hit it gets coloured by the skin/beatmap's colouring.
            // A gradient is applied to make the border less prominent over the course of the animation.
            // Without this, the border dominates the visual presence of the explosion animation in a bad way.
            tree.transform_to(
                self.border,
                Member::BorderColour,
                Value::Colour(gradient_vertical(opacity(self.accent, 0.5), opacity(self.accent, 0.0))),
                FADE_OUT_TIME,
                Easing::None,
            );

            // The outer ring shrinks immediately, but accounts for its thickness so it doesn't overlap the inner
            // gradient layers.
            let size = OBJECT_DIMENSIONS;
            resize_to(tree, self.border, size * SHRINK_SIZE + v2(BORDER_THICKNESS, BORDER_THICKNESS), RESIZE_DURATION, Easing::OutElasticHalf);

            // Kiai flash should track the overall size but also be cleaned up quite fast, so we don't get additional
            // flashes after the hit animation is already in a mostly-completed state.
            resize_to(tree, self.kiai_container, size * SHRINK_SIZE, RESIZE_DURATION, Easing::OutElasticHalf);
            fade_out(tree, self.kiai_container, FLASH_IN_DURATION, Easing::OutQuint);

            // The outer gradient is resize with a slight delay from the border.
            // This is to give it a bomb-like effect, with the border "triggering" its animation when getting close.
            let delay = FLASH_IN_DURATION / 12.0;
            tree.begin_delayed_sequence(self.root, delay, true);
            let s = OUTER_GRADIENT_SIZE * SHRINK_SIZE;
            resize_to(tree, self.outer_gradient, v2(s, s), RESIZE_DURATION, Easing::OutElasticHalf);
            let q = fade_colour(tree, self.outer_gradient, ColourInfo::from_color4(Color4::WHITE), 80.0, Easing::None);
            let q = tree.seq_then(q, 0.0);
            tree.seq_append_op(q, osu_ui::Op::FadeOut { duration: FLASH_IN_DURATION, easing: Easing::None });
            tree.end_delayed_sequence(self.root, delay, true);

            if self.hit_lighting {
                self.flash.hit_lighting = true;
                fade_to(tree, self.flash.node, 1.0, FLASH_IN_DURATION, Easing::OutQuint);

                fade_out(tree, self.root, FADE_OUT_TIME, Easing::OutQuad);
            } else {
                self.flash.hit_lighting = false;
                let q = fade_to(tree, self.flash.node, 1.0, FLASH_IN_DURATION, Easing::OutQuint);
                let q = tree.seq_then(q, 0.0);
                tree.seq_append_op(q, osu_ui::Op::FadeOut { duration: FLASH_IN_DURATION, easing: Easing::OutQuint });

                // `fade_out_time * 0.8f`: a double times a float
                fade_out(tree, self.root, FADE_OUT_TIME * (0.8f32 as f64), Easing::OutQuad);
            }
        }
        tree.end_absolute_sequence(seq);
    }
}
