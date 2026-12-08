//! `LegacySpinner` and its two skins, `LegacyNewStyleSpinner` (one fixed overlay, two spinning discs, no background) and
//! `LegacyOldStyleSpinner` (a disc over a background, with a blinking metre).
//!
//! lazer: osu.Game.Rulesets.Osu/Skinning/Legacy/LegacySpinner.cs, LegacyNewStyleSpinner.cs, LegacyOldStyleSpinner.cs,
//! OsuLegacySkinTransformer.cs (`OsuSkinComponents.SpinnerBody`).
//!
//! The pieces hang under the `SkinnableDrawable` of `DrawableSpinner.Body`. Like the Argon spinner, `update` is the pieces' `Update` of
//! one frame (it runs before `Tree::update`, in tree order, and reads what the spinner's pass before it left), `update_state_transforms`
//! is `UpdateStateTransforms` (`ApplyCustomUpdateState`, for the spinner and for its ticks), and `set_spins_per_minute` and
//! `on_completed_spins_changed` are the two bindings of `LoadComplete`.
//!
//! The new style is checked against the oracle (`reference/golden/ui/legacy-playfield/spinner.json`, lazer's classic skin). The classic
//! skin has no `spinner-background`, so the old style is STRONG (read in the source), not PROVEN: no skin of the test set makes it.

use super::skin::{LegacyFieldConfig, SpinnerPics};
use crate::argon::colour::color4_bytes;
use crate::argon::fx::{colour, fade_colour, fade_out, scale_to};
use crate::argon::main_circle_piece::ArmedState;
use crate::argon::spinner::{SpinnerFrame, SpinnerTiming};
use crate::hud::legacy::text::legacy_sprite_text;
use std::fmt::Write;
use osu_ui::{v2, Anchor, Axes, BlendingParameters, Color4, Easing, Kind, MarginPadding, NodeId, Op, Texture, Tree};

/// `LegacySpinner.SPRITE_SCALE`
pub const SPRITE_SCALE: f32 = 0.625;
/// `LegacySpinner.SPINNER_TOP_OFFSET`: stable's gamefield space is shifted 16 px downwards.
const SPINNER_TOP_OFFSET: f32 = 45.0 - 16.0;
/// `LegacySpinner.SPINNER_Y_CENTRE`
const SPINNER_Y_CENTRE: f32 = SPINNER_TOP_OFFSET + 219.0;
/// `LegacySpinner.spm_hide_offset`
const SPM_HIDE_OFFSET: f32 = 50.0;
/// `LegacyOldStyleSpinner.final_metre_height`
const FINAL_METRE_HEIGHT: f32 = 692.0 * SPRITE_SCALE;
/// `LegacyOldStyleSpinner.total_bars`
const TOTAL_BARS: i32 = 10;

struct NewStyle {
    scale_container: NodeId,
    glow: NodeId,
    disc_bottom: NodeId,
    disc_top: NodeId,
    spinning_middle: NodeId,
    /// `spinningMiddle.Texture != null`
    has_spinning_middle: bool,
    fixed_middle: NodeId,
}

struct OldStyle {
    disc: NodeId,
    metre: NodeId,
    metre_sprite: NodeId,
    /// `!SpinnerNoBlink`
    blink: bool,
}

enum Style {
    New(NewStyle),
    Old(OldStyle),
}

pub struct LegacySpinner {
    /// `LegacyNewStyleSpinner` / `LegacyOldStyleSpinner`
    pub root: NodeId,
    style: Style,
    bonus_counter: NodeId,
    spm_background: NodeId,
    spm_counter: NodeId,
    spin: NodeId,
    clear: NodeId,
    /// `ApproachCircle`
    approach_circle: Option<NodeId>,
    /// the `completed` bindable
    completed: bool,
    /// the number `spmCounter` shows (`None`: nothing yet), so a frame that changes nothing formats nothing
    spm_shown: Option<i64>,
    /// scratch for the counters' text
    text: String,
    timing: SpinnerTiming,
}

fn centre_of(tree: &mut Tree, n: NodeId) {
    tree.set_anchor(n, Anchor::CENTRE);
    tree.set_origin(n, Anchor::CENTRE);
}

fn sprite(tree: &mut Tree, parent: NodeId, texture: &Option<Texture>) -> NodeId {
    let s = tree.add(parent, Kind::Sprite);
    tree.set_texture(s, texture.clone());
    s
}

fn uniform(s: f32) -> osu_ui::Vec2 {
    v2(s, s)
}

impl LegacySpinner {
    /// `new LegacyNewStyleSpinner()` / `new LegacyOldStyleSpinner()` loaded (`LegacySpinner.load`, then the style's `load`) under `parent`.
    // lazer: LegacySpinner.cs LegacySpinner.load, LegacyNewStyleSpinner.cs load, LegacyOldStyleSpinner.cs load
    pub fn add(tree: &mut Tree, parent: NodeId, timing: SpinnerTiming, pics: &SpinnerPics, config: &LegacyFieldConfig) -> LegacySpinner {
        let root = tree.add(parent, Kind::Container);
        tree.set_type_name(root, if pics.old_style { "LegacyOldStyleSpinner" } else { "LegacyNewStyleSpinner" });
        centre_of(tree, root);
        // osu!stable positions spinner components in window-space: a 640x480 area taking up the entire screen
        tree.set_size(root, v2(640.0, 480.0));
        tree.set_position(root, v2(0.0, -8.0));

        // the overlay: `Depth = float.MinValue`, in front of the style's pieces
        let overlay = tree.add_with_depth(root, Kind::Container, f32::MIN);
        tree.set_relative_size_axes(overlay, Axes::BOTH);
        let font = &pics.score_font;
        let bonus_counter = legacy_sprite_text(tree, overlay, font, false);
        tree.set_alpha(bonus_counter, 0.0);
        tree.set_anchor(bonus_counter, Anchor::TOP_CENTRE);
        tree.set_origin(bonus_counter, Anchor::CENTRE);
        tree.set_scale(bonus_counter, uniform(SPRITE_SCALE));
        tree.set_y(bonus_counter, SPINNER_TOP_OFFSET + 299.0);

        let spm_background = sprite(tree, overlay, &pics.rpm);
        tree.set_anchor(spm_background, Anchor::TOP_CENTRE);
        tree.set_origin(spm_background, Anchor::TOP_LEFT);
        tree.set_scale(spm_background, uniform(SPRITE_SCALE));
        tree.set_position(spm_background, v2(-87.0, 445.0 + SPM_HIDE_OFFSET));

        let spm_counter = legacy_sprite_text(tree, overlay, font, false);
        tree.set_anchor(spm_counter, Anchor::TOP_CENTRE);
        tree.set_origin(spm_counter, Anchor::TOP_RIGHT);
        tree.set_scale(spm_counter, uniform(SPRITE_SCALE * 0.9f32));
        tree.set_position(spm_counter, v2(80.0, 448.0 + SPM_HIDE_OFFSET));

        let spin = sprite(tree, overlay, &pics.spin);
        tree.set_alpha(spin, 0.0);
        tree.set_anchor(spin, Anchor::TOP_CENTRE);
        tree.set_origin(spin, Anchor::CENTRE);
        tree.set_scale(spin, uniform(SPRITE_SCALE));
        tree.set_y(spin, SPINNER_TOP_OFFSET + 335.0);

        let clear = sprite(tree, overlay, &pics.clear);
        tree.set_alpha(clear, 0.0);
        tree.set_anchor(clear, Anchor::TOP_CENTRE);
        tree.set_origin(clear, Anchor::CENTRE);
        tree.set_scale(clear, uniform(SPRITE_SCALE));
        tree.set_y(clear, SPINNER_TOP_OFFSET + 115.0);

        let approach = |tree: &mut Tree| {
            let a = sprite(tree, root, &pics.approach_circle);
            tree.set_anchor(a, Anchor::TOP_CENTRE);
            tree.set_origin(a, Anchor::CENTRE);
            tree.set_scale(a, uniform(SPRITE_SCALE * 1.86f32));
            tree.set_y(a, SPINNER_Y_CENTRE);
            a
        };

        let (style, approach_circle) = if pics.old_style {
            let background = sprite(tree, root, &pics.background);
            tree.set_anchor(background, Anchor::TOP_CENTRE);
            tree.set_origin(background, Anchor::CENTRE);
            tree.set_colour(background, colour(config.spinner_background));
            tree.set_scale(background, uniform(SPRITE_SCALE));
            tree.set_y(background, SPINNER_Y_CENTRE);

            let disc = sprite(tree, root, &pics.circle);
            tree.set_anchor(disc, Anchor::TOP_CENTRE);
            tree.set_origin(disc, Anchor::CENTRE);
            tree.set_scale(disc, uniform(SPRITE_SCALE));
            tree.set_y(disc, SPINNER_Y_CENTRE);

            let metre = tree.add(root, Kind::Container);
            tree.set_auto_size_axes(metre, Axes::BOTH);
            // this anchor makes no sense, but that's what stable uses.
            tree.set_anchor(metre, Anchor::TOP_LEFT);
            tree.set_origin(metre, Anchor::TOP_LEFT);
            tree.set_margin(metre, MarginPadding { top: SPINNER_TOP_OFFSET, ..MarginPadding::ZERO });
            tree.set_masking(metre, true);
            let metre_sprite = sprite(tree, metre, &pics.metre);
            tree.set_anchor(metre_sprite, Anchor::TOP_LEFT);
            tree.set_origin(metre_sprite, Anchor::TOP_LEFT);
            tree.set_scale(metre_sprite, uniform(SPRITE_SCALE));

            let a = approach(tree);
            (Style::Old(OldStyle { disc, metre, metre_sprite, blink: !config.spinner_no_blink }), Some(a))
        } else {
            let scale_container = tree.add(root, Kind::Container);
            tree.set_scale(scale_container, uniform(SPRITE_SCALE));
            tree.set_anchor(scale_container, Anchor::TOP_CENTRE);
            tree.set_origin(scale_container, Anchor::CENTRE);
            tree.set_relative_size_axes(scale_container, Axes::BOTH);
            tree.set_y(scale_container, SPINNER_Y_CENTRE);

            let glow = sprite(tree, scale_container, &pics.glow);
            centre_of(tree, glow);
            tree.set_blending(glow, BlendingParameters::ADDITIVE);
            tree.set_colour(glow, colour(color4_bytes(3, 151, 255, 255)));
            let disc_bottom = sprite(tree, scale_container, &pics.bottom);
            centre_of(tree, disc_bottom);
            let disc_top = sprite(tree, scale_container, &pics.top);
            centre_of(tree, disc_top);
            let spinning_middle = sprite(tree, scale_container, &pics.middle2);
            centre_of(tree, spinning_middle);
            let fixed_middle = sprite(tree, scale_container, &pics.middle);
            centre_of(tree, fixed_middle);

            // `topProvider is ISkinTransformer transformer && !(transformer.Skin is DefaultLegacySkin)`
            let a = if pics.approach_circle_drawn { Some(approach(tree)) } else { None };
            let new = NewStyle { scale_container, glow, disc_bottom, disc_top, spinning_middle, has_spinning_middle: pics.middle2.is_some(), fixed_middle };
            (Style::New(new), a)
        };

        let mut s = LegacySpinner { root, style, bonus_counter, spm_background, spm_counter, spin, clear, approach_circle, completed: false, spm_shown: None, text: String::with_capacity(24), timing };
        s.on_completed_changed(tree, false, 0.0, 0.0);
        s
    }

    /// lazer: `DrawableHitObject.OnApply` of the spinner as the piece sees it: the new spinner's timing, nothing completed.
    pub fn apply(&mut self, tree: &mut Tree, timing: SpinnerTiming) {
        self.timing = timing;
        self.completed = false;
        self.spm_shown = None;
        self.on_completed_changed(tree, false, 0.0, 0.0);
    }

    /// lazer: `spinsPerMinute.BindValueChanged(spm => spmCounter.Text = Math.Truncate(spm.NewValue).ToString(@"#0"), true)`
    pub fn set_spins_per_minute(&mut self, tree: &mut Tree, spm: f64) {
        let t = spm.trunc();
        // .NET formats a negative zero as "-0" (kept apart from 0 by `i64::MIN`)
        let shown = if t == 0.0 && t.is_sign_negative() { i64::MIN } else { t as i64 };
        if self.spm_shown == Some(shown) {
            return;
        }
        self.spm_shown = Some(shown);
        self.text.clear();
        if shown == i64::MIN {
            self.text.push_str("-0");
        } else {
            let _ = write!(self.text, "{shown}");
        }
        tree.set_text(self.spm_counter, &self.text);
    }

    /// lazer: LegacySpinner.LoadComplete's `completedSpins.BindValueChanged`.
    pub fn on_completed_spins_changed(&mut self, tree: &mut Tree, bonus_score: f64, max_bonus_score: f64) {
        if bonus_score <= 0.0 {
            return;
        }
        let b = self.bonus_counter;
        self.text.clear();
        let _ = write!(self.text, "{}", bonus_score as i64);
        tree.set_text(b, &self.text);
        if bonus_score == max_bonus_score {
            let s = scale_to(tree, b, uniform(1.4), 0.0, Easing::None);
            let s = tree.seq_then(s, 0.0);
            tree.seq_append_op(s, Op::ScaleTo { scale: uniform(1.8), duration: 1000.0, easing: Easing::Out });
            tree.apply_op(b, Op::FadeOutFromOne { duration: 500.0, easing: Easing::Out });
        } else {
            tree.apply_op(b, Op::FadeOutFromOne { duration: 800.0, easing: Easing::Out });
            let s = scale_to(tree, b, uniform(SPRITE_SCALE * 2.0f32), 0.0, Easing::None);
            let s = tree.seq_then(s, 0.0);
            tree.seq_append_op(s, Op::ScaleTo { scale: uniform(SPRITE_SCALE * 1.28f32), duration: 800.0, easing: Easing::Out });
        }
    }

    /// lazer: LegacySpinner.onCompletedChanged (`time`: `Time.Current`, `hit_time`: `DrawableSpinner.HitStateUpdateTime`)
    fn on_completed_changed(&mut self, tree: &mut Tree, completed: bool, time: f64, hit_time: f64) {
        let clear = self.clear;
        if completed {
            let start = time.min(hit_time - 400.0);
            let seq = tree.begin_absolute_sequence(self.root, start, true);
            tree.apply_op(clear, Op::FadeInFromZero { duration: 400.0, easing: Easing::Out });
            let s = scale_to(tree, clear, uniform(SPRITE_SCALE * 2.0f32), 0.0, Easing::None);
            let s = tree.seq_then(s, 0.0);
            let s = tree.seq_append_op(s, Op::ScaleTo { scale: uniform(SPRITE_SCALE * 0.8f32), duration: 240.0, easing: Easing::Out });
            let s = tree.seq_then(s, 0.0);
            tree.seq_append_op(s, Op::ScaleTo { scale: uniform(SPRITE_SCALE), duration: 160.0, easing: Easing::None });
            tree.end_absolute_sequence(seq);

            const FADE_OUT_DURATION: f64 = 50.0;
            let seq = tree.begin_absolute_sequence(self.root, hit_time - FADE_OUT_DURATION, true);
            fade_out(tree, clear, FADE_OUT_DURATION, Easing::None);
            tree.end_absolute_sequence(seq);
        } else {
            tree.clear_transforms(clear, None);
            tree.set_alpha(clear, 0.0);
        }
    }

    /// The pieces' `Update` of one frame: `LegacySpinner.Update` (`completed`), then the style's.
    // lazer: LegacySpinner.cs Update, LegacyNewStyleSpinner.cs Update, LegacyOldStyleSpinner.cs Update
    pub fn update(&mut self, tree: &mut Tree, f: &SpinnerFrame) {
        // `completed.Value = Time.Current >= DrawableSpinner.Result.TimeCompleted` (false while it is null)
        let completed = f.time_completed.is_some_and(|t| f.time >= t);
        if completed != self.completed {
            self.completed = completed;
            self.on_completed_changed(tree, completed, f.time, f.hit_state_update_time);
        }
        match &self.style {
            Style::New(n) => {
                let turn_ratio = if n.has_spinning_middle { 0.5f32 } else { 1.0f32 };
                let top = f.tracker_rotation * turn_ratio;
                tree.set_rotation(n.disc_top, top);
                tree.set_rotation(n.spinning_middle, f.tracker_rotation);
                tree.set_rotation(n.disc_bottom, top / 3.0);
                tree.set_alpha(n.glow, f.progress);
                let eased = Easing::Out.apply(f64::from(f.progress)) as f32;
                tree.set_scale(n.scale_container, uniform(SPRITE_SCALE * (0.8f32 + eased * 0.2f32)));
            }
            Style::Old(o) => {
                tree.set_rotation(o.disc, f.tracker_rotation);
                // careful: need to call this exactly once for all calculations in a frame as the function has a random factor in it
                let height = metre_height(f.progress, o.blink);
                // hack to make the metre blink up from below than down from above: move down the container to be able to apply masking
                // for the metre, and then move the sprite back up the same amount to keep its position absolute.
                let y = FINAL_METRE_HEIGHT - height;
                tree.set_y(o.metre, y);
                tree.set_y(o.metre_sprite, -y);
            }
        }
    }

    /// lazer: `UpdateStateTransforms(DrawableHitObject, ArmedState)` for the spinner itself (`ApplyCustomUpdateState`).
    /// `hit_time`: `DrawableSpinner.HitStateUpdateTime`.
    // lazer: LegacySpinner.cs UpdateStateTransforms, LegacyNewStyleSpinner.cs UpdateStateTransforms, LegacyOldStyleSpinner.cs UpdateStateTransforms
    pub fn update_state_transforms(&mut self, tree: &mut Tree, state: ArmedState, hit_time: f64) {
        let t = self.timing;
        let root = self.root;

        let seq = tree.begin_absolute_sequence(root, t.start_time - t.time_fade_in, true);
        tree.apply_op(self.spm_background, Op::MoveToOffset { offset: v2(0.0, -SPM_HIDE_OFFSET), duration: t.time_fade_in, easing: Easing::Out });
        tree.apply_op(self.spm_counter, Op::MoveToOffset { offset: v2(0.0, -SPM_HIDE_OFFSET), duration: t.time_fade_in, easing: Easing::Out });
        tree.end_absolute_sequence(seq);

        let seq = tree.begin_absolute_sequence(root, t.start_time - t.time_fade_in / 2.0, true);
        tree.apply_op(self.spin, Op::FadeInFromZero { duration: t.time_fade_in / 2.0, easing: Easing::None });
        tree.end_absolute_sequence(seq);

        let seq = tree.begin_absolute_sequence(root, t.start_time, true);
        if let Some(a) = self.approach_circle {
            scale_to(tree, a, uniform(SPRITE_SCALE * 0.1f32), t.duration, Easing::None);
        }
        tree.end_absolute_sequence(seq);

        let spin_fade_out_length = t.duration.min(400.0);
        let seq = tree.begin_absolute_sequence(root, hit_time - spin_fade_out_length, true);
        tree.apply_op(self.spin, Op::FadeOutFromOne { duration: spin_fade_out_length, easing: Easing::None });
        tree.end_absolute_sequence(seq);

        // the style's own
        let seq = tree.begin_absolute_sequence(root, t.start_time - t.time_preempt, true);
        fade_out(tree, root, 0.0, Easing::None);
        tree.end_absolute_sequence(seq);

        let seq = tree.begin_absolute_sequence(root, t.start_time - t.time_fade_in, true);
        tree.apply_op(root, Op::FadeInFromZero { duration: t.time_fade_in, easing: Easing::None });
        tree.end_absolute_sequence(seq);

        if let Style::New(n) = &self.style {
            let seq = tree.begin_absolute_sequence(root, t.start_time - t.time_preempt, true);
            fade_colour(tree, n.fixed_middle, colour(Color4::WHITE), 0.0, Easing::None);
            tree.begin_delayed_sequence(root, t.time_preempt, true);
            fade_colour(tree, n.fixed_middle, colour(Color4::new(1.0, 0.0, 0.0, 1.0)), t.duration, Easing::None);
            tree.end_delayed_sequence(root, t.time_preempt, true);
            tree.end_absolute_sequence(seq);

            if state == ArmedState::Hit {
                let seq = tree.begin_absolute_sequence(root, hit_time, true);
                fade_out(tree, n.glow, 300.0, Easing::None);
                tree.end_absolute_sequence(seq);
            }
        }
    }

    /// lazer: `UpdateStateTransforms` for a `DrawableSpinnerTick` (`bonus`: a `DrawableSpinnerBonusTick`); `hit_time` is the tick's
    /// `HitStateUpdateTime`.
    pub fn tick_state_transforms(&mut self, tree: &mut Tree, bonus: bool, state: ArmedState, hit_time: f64) {
        if state != ArmedState::Hit {
            return;
        }
        let seq = tree.begin_absolute_sequence(self.root, hit_time, true);
        fade_out(tree, self.spin, 300.0, Easing::None);
        tree.end_absolute_sequence(seq);
        if bonus && let Style::New(n) = &self.style {
            tree.apply_op(n.glow, Op::FlashColour { colour: colour(Color4::WHITE), duration: 200.0, easing: Easing::None });
        }
    }
}

/// lazer: LegacyOldStyleSpinner.getMetreHeight
// `RNG.NextBool(chance)` is `RNG.NextDouble() < chance` on the shared generator (`crate::rng`), which the oracle seeds, so lazer's blink is
// reproducible. shortcut: the generator's index when the spinner starts is not lazer's (its other drawables draw first; test
// `legacy_pixels::legacy_old_style_spinner_matches_lazer`, ignored: everything but the blink matches the oracle's pictures); upgrade when
// the draws between the player's load and the spinner (cursor, judgement particles, triangles) are all ported.
fn metre_height(progress: f32, blink: bool) -> f32 {
    let mut progress = progress * 100.0;
    // the spinner should still blink at 100% progress.
    if blink {
        progress = progress.min(99.0);
    }
    let mut bar_count = progress as i32 / 10;
    if blink && crate::rng::next_double() < f64::from(((progress as i32) % 10) as f32 / 10.0f32) {
        bar_count += 1;
    }
    bar_count as f32 / TOTAL_BARS as f32 * FINAL_METRE_HEIGHT
}
