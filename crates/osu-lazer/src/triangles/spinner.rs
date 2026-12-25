//! The Triangles skin's spinner: `DefaultSpinner` with its `DefaultSpinnerDisc`, `SpinnerBackgroundLayer`, `SpinnerFill`,
//! `SpinnerTicks`, `SpinnerCentreLayer`, bonus counter and spins-per-minute counter.
//!
//! lazer: osu.Game.Rulesets.Osu/Skinning/Default/DefaultSpinner.cs, DefaultSpinnerDisc.cs, SpinnerBackgroundLayer.cs, SpinnerFill.cs,
//! SpinnerTicks.cs, SpinnerCentreLayer.cs, CirclePiece.cs, GlowPiece.cs, RingPiece.cs.
//!
//! As in `crate::argon::spinner`, the `Update` methods of the pieces run in `DefaultSpinner::update`, before the frame's
//! `Tree::update`, with what they read of the `DrawableSpinner` handed over in a `SpinnerFrame`. `SpinnerRotationTracker` (the
//! `Rotation` of the frame before) is `playfield::spinner`'s.
//!
//! `FadeAccent` is a transform of `AccentColour`, whose setter also sets the glow of an `EdgeEffect` (`SpinnerFill`: the hollow glow of
//! radius 40, `SpinnerTicks`: each tick's glow of radius 20 at 0.8 of the colour). Here it is two transforms started together, one of the
//! piece's colour and one of the glow's colour (`FadeEdgeEffectColourTo`): the same values at every frame, as the glow starts from the colour
//! it was set to with the piece's.

use super::main_circle_piece::add_circle_piece;
use super::pieces::{add_glow_piece, reset_triangles_piece};
use super::TrianglesTextures;
use crate::argon::colour::{color4_bytes, darken, opacity};
use crate::argon::fx::{fade_colour, fade_to, scale_to};
use crate::argon::main_circle_piece::ArmedState;
use crate::argon::pieces::{add_circular_container, add_ring_piece, update_circulars};
use crate::argon::spinner::{damp, ArgonSpinner, SpinnerFrame, SpinnerTiming};
use crate::text::add_osu_sprite_text;
use osu_ui::{v2, Anchor, Axes, BlendingParameters, Color4, ColourInfo, Easing, EdgeEffect, EdgeEffectType, FontWeight, Kind, Member, NodeId, Op, OsuFont, Tree, Typeface, Vec2};

const INITIAL_SCALE: f32 = 1.3;
const IDLE_ALPHA: f32 = 0.2;
const TRACKING_ALPHA: f32 = 0.4;

/// `Interpolation.Lerp`
fn lerp(start: f64, end: f64, amount: f64) -> f64 {
    start + (end - start) * amount
}

/// lazer: the body of a `DrawableSpinner`, by skin.
pub enum SpinnerPiece {
    Argon(ArgonSpinner),
    Default(DefaultSpinner),
    Legacy(crate::legacy::spinner::LegacySpinner),
}

impl SpinnerPiece {
    /// The `DefaultSpinnerDisc` / `ArgonSpinnerDisc`.
    pub fn disc_piece(&self) -> NodeId {
        match self {
            SpinnerPiece::Argon(a) => a.disc_piece,
            SpinnerPiece::Default(d) => d.disc_piece,
            SpinnerPiece::Legacy(l) => l.root,
        }
    }

    /// `(Body.Drawable as IHasApproachCircle)?.ApproachCircle`: only the legacy spinners have one.
    pub fn approach_circle(&self) -> Option<NodeId> {
        match self {
            SpinnerPiece::Legacy(l) => l.approach_circle,
            _ => None,
        }
    }

    /// lazer: `DrawableHitObject.OnApply` of the spinner as the piece sees it (see `ArgonSpinner::apply`).
    pub fn apply(&mut self, tree: &mut Tree, timing: SpinnerTiming) {
        match self {
            SpinnerPiece::Argon(a) => a.apply(timing),
            SpinnerPiece::Default(d) => d.apply(tree, timing),
            SpinnerPiece::Legacy(l) => l.apply(tree, timing),
        }
    }

    pub fn set_spins_per_minute(&mut self, tree: &mut Tree, spm: f64) {
        match self {
            SpinnerPiece::Argon(a) => a.set_spins_per_minute(tree, spm),
            SpinnerPiece::Default(d) => d.set_spins_per_minute(tree, spm),
            SpinnerPiece::Legacy(l) => l.set_spins_per_minute(tree, spm),
        }
    }

    pub fn on_completed_spins_changed(&mut self, tree: &mut Tree, bonus_score: f64, max_bonus_score: f64) {
        match self {
            SpinnerPiece::Argon(a) => a.on_completed_spins_changed(tree, bonus_score, max_bonus_score),
            SpinnerPiece::Default(d) => d.on_completed_spins_changed(tree, bonus_score, max_bonus_score),
            SpinnerPiece::Legacy(l) => l.on_completed_spins_changed(tree, bonus_score, max_bonus_score),
        }
    }

    pub fn update(&mut self, tree: &mut Tree, f: &SpinnerFrame) {
        match self {
            SpinnerPiece::Argon(a) => a.update(tree, f),
            SpinnerPiece::Default(d) => d.update(tree, f),
            SpinnerPiece::Legacy(l) => l.update(tree, f),
        }
    }

    /// `time_completed`: `Result.TimeCompleted` (the Triangles disc re-colours from it)
    pub fn update_state_transforms(&mut self, tree: &mut Tree, state: ArmedState, time_offset: f64, time_completed: Option<f64>, hit_time: f64) {
        match self {
            SpinnerPiece::Argon(a) => a.update_state_transforms(tree, state, time_offset),
            SpinnerPiece::Default(d) => d.update_state_transforms(tree, state, time_offset, time_completed),
            SpinnerPiece::Legacy(l) => l.update_state_transforms(tree, state, hit_time),
        }
    }

    /// `ApplyCustomUpdateState` of a nested `DrawableSpinnerTick` (`bonus`: a `DrawableSpinnerBonusTick`): only the legacy pieces use it.
    pub fn tick_state_transforms(&mut self, tree: &mut Tree, bonus: bool, state: ArmedState, hit_time: f64) {
        if let SpinnerPiece::Legacy(l) = self {
            l.tick_state_transforms(tree, bonus, state, hit_time);
        }
    }

    pub fn update_circulars(&self, tree: &mut Tree) {
        match self {
            SpinnerPiece::Argon(a) => a.update_circulars(tree),
            SpinnerPiece::Default(d) => d.update_circulars(tree),
            SpinnerPiece::Legacy(_) => {}
        }
    }
}

/// lazer: DefaultSpinner and the pieces below it.
pub struct DefaultSpinner {
    /// `DefaultSpinner`
    pub root: NodeId,
    /// `DefaultSpinnerDisc`
    pub disc_piece: NodeId,
    main_container: NodeId,
    background: SpinnerFill,
    fill: SpinnerFill,
    ticks: NodeId,
    centre: NodeId,
    centre_glow: NodeId,
    centre_circle: NodeId,
    /// the `TrianglesPiece` of the centre circle (`CirclePiece.onHitObjectApplied` resets it from the start time)
    circle_triangles: NodeId,
    symbol: NodeId,
    bonus_counter: NodeId,
    spm_container: NodeId,
    spm_counter: NodeId,
    /// the disc's `complete` bindable
    complete: bool,
    whole_rotation_count: i32,
    circulars: Vec<NodeId>,
    timing: SpinnerTiming,
}

/// lazer: SpinnerFill (and `SpinnerBackgroundLayer`, which hides its disc).
struct SpinnerFill {
    root: NodeId,
    disc: NodeId,
}

fn centre_of(tree: &mut Tree, n: NodeId) {
    tree.set_anchor(n, Anchor::CENTRE);
    tree.set_origin(n, Anchor::CENTRE);
}

/// lazer: `new SpinnerFill()` (a `CircularContainer`: relative size, masking, centred, with its `Disc` box).
fn add_spinner_fill(tree: &mut Tree, parent: NodeId, circulars: &mut Vec<NodeId>) -> SpinnerFill {
    let root = add_circular_container(tree, parent, circulars);
    tree.set_type_name(root, "SpinnerFill");
    tree.set_relative_size_axes(root, Axes::BOTH);
    tree.set_masking(root, true);
    centre_of(tree, root);
    let disc = tree.add(root, Kind::Box);
    centre_of(tree, disc);
    tree.set_relative_size_axes(disc, Axes::BOTH);
    SpinnerFill { root, disc }
}

/// lazer: SpinnerFill.AccentColour's `EdgeEffect` (the `Disc.Colour` is a transform, see the module docs)
fn fill_glow(colour: Color4) -> EdgeEffect {
    EdgeEffect { kind: EdgeEffectType::Glow, radius: 40.0, roundness: 0.0, offset: Vec2::ZERO, colour, hollow: true }
}

/// lazer: SpinnerTicks.AccentColour's `EdgeEffect` of each tick
fn tick_glow(colour: Color4) -> EdgeEffect {
    EdgeEffect { kind: EdgeEffectType::Glow, radius: 20.0, roundness: 0.0, offset: Vec2::ZERO, colour, hollow: false }
}

impl DefaultSpinner {
    /// `new DefaultSpinner()` loaded (`load`) under `parent` (the `SkinnableDrawable` of the body). `start_time`: the spinner's.
    pub fn add(tree: &mut Tree, parent: NodeId, timing: SpinnerTiming, textures: &TrianglesTextures) -> DefaultSpinner {
        let mut circulars = Vec::new();
        let normal = color4_bytes(0x44, 0xAA, 0xDD, 255);

        let root = tree.add(parent, Kind::Container);
        tree.set_type_name(root, "DefaultSpinner");
        tree.set_relative_size_axes(root, Axes::BOTH);
        centre_of(tree, root);

        // ---- DefaultSpinnerDisc ----
        let disc_piece = tree.add(root, Kind::Container);
        tree.set_type_name(disc_piece, "DefaultSpinnerDisc");
        tree.set_relative_size_axes(disc_piece, Axes::BOTH);
        centre_of(tree, disc_piece);
        tree.set_scale(disc_piece, v2(INITIAL_SCALE, INITIAL_SCALE));

        let main_container = tree.add(disc_piece, Kind::Container);
        tree.set_relative_size_axes(main_container, Axes::BOTH);
        centre_of(tree, main_container);

        // SpinnerBackgroundLayer: `Disc.Alpha = 0`
        let background = add_spinner_fill(tree, main_container, &mut circulars);
        tree.set_type_name(background.root, "SpinnerBackgroundLayer");
        tree.set_alpha(background.disc, 0.0);

        let fill = add_spinner_fill(tree, main_container, &mut circulars);
        tree.set_alpha(fill.root, IDLE_ALPHA);
        tree.set_colour(fill.disc, ColourInfo::from_color4(normal));
        tree.set_edge_effect(fill.root, fill_glow(normal));

        // SpinnerTicks
        let ticks = tree.add(main_container, Kind::Container);
        tree.set_type_name(ticks, "SpinnerTicks");
        centre_of(tree, ticks);
        tree.set_relative_size_axes(ticks, Axes::BOTH);
        const COUNT: f32 = 8.0;
        let mut i = 0.0f32;
        while i < COUNT {
            let c = tree.add(ticks, Kind::Container);
            tree.set_alpha(c, 0.4);
            tree.set_blending(c, BlendingParameters::ADDITIVE);
            tree.set_relative_position_axes(c, Axes::BOTH);
            tree.set_masking(c, true);
            tree.set_corner_radius(c, 5.0);
            tree.set_size(c, v2(60.0, 10.0));
            tree.set_origin(c, Anchor::CENTRE);
            let angle = i / COUNT * 2.0 * std::f32::consts::PI;
            tree.set_position(c, v2(0.5 + angle.sin() / 2.0 * 0.83, 0.5 + angle.cos() / 2.0 * 0.83));
            tree.set_rotation(c, -i / COUNT * 360.0 + 90.0);
            tree.set_edge_effect(c, tick_glow(opacity(normal, 0.8)));
            let b = tree.add(c, Kind::Box);
            tree.set_relative_size_axes(b, Axes::BOTH);
            // (the Box exists before its parent has a size in lazer: RelativeSizeAxes keeps its Size of 1)
            tree.set_size(b, Vec2::ONE);
            i += 1.0;
        }
        tree.set_colour(ticks, ColourInfo::from_color4(normal));

        // SpinnerCentreLayer
        let centre = tree.add(disc_piece, Kind::Container);
        tree.set_type_name(centre, "SpinnerCentreLayer");
        centre_of(tree, centre);
        let centre_glow = add_glow_piece(tree, centre, &textures.ring_glow);
        let (centre_circle, circle_triangles, _kiai) = add_circle_piece(tree, centre, textures);
        let _ring = add_ring_piece(tree, centre, 9.0, &mut circulars);
        let symbol = osu_ui::icons::add_sprite_icon(tree, centre, Some(textures.asterisk.clone()));
        tree.set_size(symbol, v2(48.0, 48.0));
        centre_of(tree, symbol);
        // CirclePiece.onHitObjectApplied (`triangles.Reset((int)obj.HitObject.StartTime)`) runs in `apply`, once per hit object

        // ---- DefaultSpinner.load ----
        let bonus_counter = add_osu_sprite_text(tree, root);
        tree.set_alpha(bonus_counter, 0.0);
        centre_of(tree, bonus_counter);
        tree.set_font(bonus_counter, OsuFont::get_font(Typeface::Venera, 24.0, FontWeight::Bold, false, false));
        tree.set_y(bonus_counter, -120.0);

        let spm_container = tree.add(root, Kind::Container);
        tree.set_alpha(spm_container, 0.0);
        centre_of(tree, spm_container);
        tree.set_y(spm_container, 120.0);
        let spm_counter = add_osu_sprite_text(tree, spm_container);
        tree.set_anchor(spm_counter, Anchor::TOP_CENTRE);
        tree.set_origin(spm_counter, Anchor::TOP_CENTRE);
        tree.set_text(spm_counter, "0");
        tree.set_font(spm_counter, OsuFont::get_font(Typeface::Venera, 24.0, FontWeight::Bold, false, false));
        let spm_label = add_osu_sprite_text(tree, spm_container);
        tree.set_anchor(spm_label, Anchor::TOP_CENTRE);
        tree.set_origin(spm_label, Anchor::TOP_CENTRE);
        tree.set_text(spm_label, "SPINS PER MINUTE");
        tree.set_font(spm_label, OsuFont::get_font(Typeface::Venera, 12.0, FontWeight::Bold, false, false));
        tree.set_y(spm_label, 30.0);

        DefaultSpinner {
            root,
            disc_piece,
            main_container,
            background,
            fill,
            ticks,
            centre,
            centre_glow,
            centre_circle,
            circle_triangles,
            symbol,
            bonus_counter,
            spm_container,
            spm_counter,
            complete: false,
            whole_rotation_count: 0,
            circulars,
            timing,
        }
    }

    /// lazer: `spmCounter.Text = Math.Truncate(spm.NewValue).ToString(@"#0")`
    /// `DrawableHitObject.OnApply`: the timing, the disc's state and `CirclePiece.onHitObjectApplied` (`triangles.Reset((int)StartTime)`).
    pub fn apply(&mut self, tree: &mut Tree, timing: SpinnerTiming) {
        self.timing = timing;
        self.complete = false;
        self.whole_rotation_count = 0;
        reset_triangles_piece(tree, self.circle_triangles, timing.start_time);
    }

    pub fn set_spins_per_minute(&self, tree: &mut Tree, spm: f64) {
        let t = spm.trunc();
        // .NET formats a negative zero as "-0" (through the tree's scratch buffer: this runs on nearly every spinner frame)
        if t == 0.0 && t.is_sign_negative() {
            tree.set_text(self.spm_counter, "-0");
        } else {
            tree.set_text_fmt(self.spm_counter, format_args!("{}", t as i64));
        }
    }

    /// lazer: DefaultSpinner.LoadComplete's `completedSpins.BindValueChanged`.
    pub fn on_completed_spins_changed(&self, tree: &mut Tree, bonus_score: f64, max_bonus_score: f64) {
        if bonus_score <= 0.0 {
            return;
        }
        let b = self.bonus_counter;
        if bonus_score == max_bonus_score {
            tree.set_text(b, "MAX");
            let s = scale_to(tree, b, v2(1.5, 1.5), 0.0, Easing::None);
            let s = tree.seq_then(s, 0.0);
            tree.seq_append_op(s, Op::ScaleTo { scale: v2(2.8, 2.8), duration: 1000.0, easing: Easing::OutQuint });
            // colours.YellowLight
            tree.apply_op(b, Op::FlashColour { colour: ColourInfo::from_color4(color4_bytes(0xFF, 0xDD, 0x55, 255)), duration: 400.0, easing: Easing::None });
            tree.apply_op(b, Op::FadeOutFromOne { duration: 500.0, easing: Easing::None });
        } else {
            tree.set_text_fmt(b, format_args!("{bonus_score}"));
            tree.apply_op(b, Op::FadeOutFromOne { duration: 1500.0, easing: Easing::None });
            let s = scale_to(tree, b, v2(1.5, 1.5), 0.0, Easing::None);
            let s = tree.seq_then(s, 0.0);
            tree.seq_append_op(s, Op::ScaleTo { scale: v2(1.0, 1.0), duration: 1000.0, easing: Easing::OutQuint });
        }
    }

    /// The `Update` of `DefaultSpinner` and every piece below it, in tree order.
    pub fn update(&mut self, tree: &mut Tree, f: &SpinnerFrame) {
        // DefaultSpinner.updateSpmAlpha
        let alpha = match f.time_started {
            Some(start) => ((f.time - start) / self.timing.time_fade_in).clamp(0.0, 1.0) as f32,
            None => 0.0,
        };
        tree.set_alpha(self.spm_container, alpha);

        self.update_disc(tree, f);

        // SpinnerCentreLayer.Update
        let rotation = tree.node(self.symbol).rotation as f64;
        let r = lerp(rotation, f.tracker_rotation as f64 / 2.0, (f.elapsed.abs() / 40.0).clamp(0.0, 1.0)) as f32;
        tree.set_rotation(self.symbol, r);
    }

    /// lazer: DefaultSpinnerDisc.Update
    fn update_disc(&mut self, tree: &mut Tree, f: &SpinnerFrame) {
        let complete = f.time_completed.is_some_and(|t| f.time >= t);
        if complete != self.complete {
            // `complete.BindValueChanged(complete => updateDiscColour(complete.NewValue, 200))`
            self.complete = complete;
            self.update_disc_colour(tree, complete, 200.0);
        }
        if complete {
            // checkNewRotationCount
            let rotations = (f.total_rotation / 360.0) as i32;
            if self.whole_rotation_count != rotations {
                self.whole_rotation_count = rotations;
                tree.finish_transforms(self.fill.root, Some(Member::Alpha));
                let s = fade_to(tree, self.fill.root, TRACKING_ALPHA + 0.2, 60.0, Easing::OutExpo);
                let s = tree.seq_then(s, 0.0);
                tree.seq_append_op(s, Op::FadeTo { alpha: TRACKING_ALPHA, duration: 250.0, easing: Easing::OutQuint });
            }
        } else {
            let alpha = tree.node(self.fill.root).alpha as f64;
            let a = damp(alpha, if f.tracking { TRACKING_ALPHA } else { IDLE_ALPHA } as f64, 0.98, f.elapsed.abs()) as f32;
            tree.set_alpha(self.fill.root, a);
        }

        const INITIAL_FILL_SCALE: f32 = 0.2;
        let target_scale = INITIAL_FILL_SCALE + (1.0 - INITIAL_FILL_SCALE) * f.progress;
        let current = tree.node(self.fill.root).scale.x as f64;
        let s = lerp(current, target_scale as f64, (f.elapsed.abs() / 100.0).clamp(0.0, 1.0)) as f32;
        tree.set_scale(self.fill.root, v2(s, s));
        tree.set_rotation(self.main_container, f.tracker_rotation);
    }

    /// lazer: DefaultSpinnerDisc.updateDiscColour
    fn update_disc_colour(&mut self, tree: &mut Tree, complete: bool, duration: f64) {
        let colour = if complete { color4_bytes(0xFF, 0xDD, 0x55, 255) } else { color4_bytes(0x44, 0xAA, 0xDD, 255) };
        let dark = darken(colour, 1.0);
        // ticks.FadeAccent(colour.Darken(1))
        fade_colour(tree, self.ticks, ColourInfo::from_color4(dark), duration, Easing::None);
        let kids = tree.node(self.ticks).children.clone();
        for c in kids {
            tree.apply_op(c, Op::TweenEdgeEffectTo { effect: tick_glow(opacity(dark, 0.8)), duration, easing: Easing::None });
        }
        // fill.FadeAccent(colour.Darken(1))
        fade_colour(tree, self.fill.disc, ColourInfo::from_color4(dark), duration, Easing::None);
        tree.apply_op(self.fill.root, Op::TweenEdgeEffectTo { effect: fill_glow(dark), duration, easing: Easing::None });
        // background.FadeAccent(colour)
        fade_colour(tree, self.background.disc, ColourInfo::from_color4(colour), duration, Easing::None);
        tree.apply_op(self.background.root, Op::TweenEdgeEffectTo { effect: fill_glow(colour), duration, easing: Easing::None });
        // centre.FadeAccent(colour): `circle.Colour = glow.Colour = colour`
        fade_colour(tree, self.centre_circle, ColourInfo::from_color4(colour), duration, Easing::None);
        fade_colour(tree, self.centre_glow, ColourInfo::from_color4(colour), duration, Easing::None);
    }

    /// lazer: DefaultSpinnerDisc.updateStateTransforms (`ApplyCustomUpdateState`). `time_offset`: `Result.TimeOffset`;
    /// `time_completed`: `Result.TimeCompleted`.
    pub fn update_state_transforms(&mut self, tree: &mut Tree, state: ArmedState, time_offset: f64, time_completed: Option<f64>) {
        let t = self.timing;
        let preempt = t.time_preempt;
        let disc = self.disc_piece;
        let seq = tree.begin_absolute_sequence(disc, t.start_time - preempt, true);
        scale_to(tree, disc, v2(INITIAL_SCALE, INITIAL_SCALE), 0.0, Easing::None);
        tree.apply_op(disc, Op::RotateTo { rotation: 0.0, duration: 0.0, easing: Easing::None });
        self.update_disc_colour(tree, false, 0.0);

        tree.begin_delayed_sequence(disc, preempt / 2.0, true);
        {
            // constant ambient rotation to give the spinner "spinning" character.
            tree.apply_op(disc, Op::RotateTo { rotation: (25.0 * t.duration / 2000.0) as f32, duration: preempt + t.duration, easing: Easing::None });
        }
        tree.end_delayed_sequence(disc, preempt / 2.0, true);

        let delay = preempt + t.duration + time_offset;
        tree.begin_delayed_sequence(disc, delay, true);
        match state {
            ArmedState::Hit => {
                scale_to(tree, disc, v2(INITIAL_SCALE * 1.2, INITIAL_SCALE * 1.2), 320.0, Easing::Out);
                let rotation = tree.node(self.main_container).rotation;
                tree.apply_op(disc, Op::RotateTo { rotation: rotation + 180.0, duration: 320.0, easing: Easing::None });
            }
            ArmedState::Miss => {
                scale_to(tree, disc, v2(INITIAL_SCALE * 0.8, INITIAL_SCALE * 0.8), 320.0, Easing::In);
            }
            ArmedState::Idle => {}
        }
        tree.end_delayed_sequence(disc, delay, true);
        tree.end_absolute_sequence(seq);

        let seq = tree.begin_absolute_sequence(disc, t.start_time - preempt, true);
        scale_to(tree, self.centre, v2(0.0, 0.0), 0.0, Easing::None);
        scale_to(tree, self.main_container, v2(0.0, 0.0), 0.0, Easing::None);
        tree.begin_delayed_sequence(disc, preempt / 2.0, true);
        {
            scale_to(tree, self.centre, v2(0.3, 0.3), preempt / 4.0, Easing::OutQuint);
            scale_to(tree, self.main_container, v2(0.2, 0.2), preempt / 4.0, Easing::OutQuint);

            tree.begin_delayed_sequence(disc, preempt / 2.0, true);
            scale_to(tree, self.centre, v2(0.5, 0.5), preempt / 2.0, Easing::OutQuint);
            scale_to(tree, self.main_container, v2(1.0, 1.0), preempt / 2.0, Easing::OutQuint);
            tree.end_delayed_sequence(disc, preempt / 2.0, true);
        }
        tree.end_delayed_sequence(disc, preempt / 2.0, true);
        tree.end_absolute_sequence(seq);

        if let Some(completion) = time_completed {
            let seq = tree.begin_absolute_sequence(disc, completion, true);
            self.update_disc_colour(tree, true, 200.0);
            tree.end_absolute_sequence(seq);
        }
    }

    /// framework: CircularContainer.GenerateDrawNodeSubtree for every circular piece.
    pub fn update_circulars(&self, tree: &mut Tree) {
        update_circulars(tree, &self.circulars);
    }
}
