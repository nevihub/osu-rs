//! The Argon spinner: `ArgonSpinner` with its disc, ticks, ring arcs, progress arcs, bonus counter and spins-per-minute counter.
//!
//! lazer: osu.Game.Rulesets.Osu/Skinning/Argon/ArgonSpinner.cs, ArgonSpinnerDisc.cs, ArgonSpinnerTicks.cs, ArgonSpinnerRingArc.cs,
//! ArgonSpinnerProgressArc.cs, osu.Game.Rulesets.Osu/Skinning/Default/RingPiece.cs.
//!
//! The `Update` methods of the pieces run in `ArgonSpinner::update`, before the frame's `Tree::update` (no piece reads a value another
//! piece's transform changes in the same frame, see `playfield::spinner`). What the spinner knows of its drawable is handed over in a
//! `SpinnerFrame`: the values the pieces read from `DrawableSpinner` at that point of the frame.

use super::colour::color4_bytes;
use super::fx::{fade_to, scale_to};
use super::main_circle_piece::ArmedState;
use super::pieces::{add_circular_container, add_ring_piece, update_circulars};
use crate::text::add_osu_sprite_text;
use osu_ui::{v2, Anchor, Axes, Color4, ColourInfo, Easing, EdgeEffect, EdgeEffectType, FontWeight, Kind, MarginPadding, Member, NodeId, Op, OsuFont, Texture, Tree, Typeface, Vec2};

const INITIAL_SCALE: f32 = 1.0;
const IDLE_ALPHA: f32 = 0.2;
const TRACKING_ALPHA: f32 = 0.4;
const IDLE_CENTRE_SIZE: f32 = 80.0;
const TRACKING_CENTRE_SIZE: f32 = 40.0;

/// `Interpolation.Lerp`
fn lerp(start: f64, end: f64, amount: f64) -> f64 {
    start + (end - start) * amount
}

/// `Interpolation.Damp`
pub fn damp(start: f64, end: f64, base: f64, exponent: f64) -> f64 {
    assert!((0.0..=1.0).contains(&base), "base has to lie in [0,1], but is {base}.");
    lerp(start, end, 1.0 - base.powf(exponent))
}

/// `Interpolation.DampContinuously`
pub fn damp_continuously(current: f64, target: f64, half_time: f64, elapsed: f64) -> f64 {
    damp(current, target, 0.5, elapsed / half_time)
}

/// What the pieces read from `DrawableSpinner` during their `Update` of one frame.
#[derive(Clone, Copy, Debug)]
pub struct SpinnerFrame {
    /// `Time.Current`
    pub time: f64,
    /// `Time.Elapsed` (`Clock.ElapsedFrameTime`)
    pub elapsed: f64,
    /// `DrawableSpinner.Progress`
    pub progress: f32,
    /// `OsuSpinnerJudgementResult.TotalRotation`
    pub total_rotation: f32,
    /// `RotationTracker.Tracking`
    pub tracking: bool,
    /// `RotationTracker.Rotation`
    pub tracker_rotation: f32,
    /// `Result.TimeStarted`
    pub time_started: Option<f64>,
    /// `Result.TimeCompleted`
    pub time_completed: Option<f64>,
    /// `DrawableHitObject.HitStateUpdateTime`
    pub hit_state_update_time: f64,
    /// Whether the pieces' `Drawable.IsPresent` holds in this frame's `UpdateSubTree`: `FadeInFromZero` starts at `StartTime - TimeFadeIn` with
    /// alpha 0, and a drawable that is not present is not updated (so the old-style metre's blink draws no random number before that).
    pub present: bool,
}

/// What `updateStateTransforms` of the disc reads of the spinner.
#[derive(Clone, Copy, Debug)]
pub struct SpinnerTiming {
    /// `HitObject.StartTime`
    pub start_time: f64,
    /// `HitObject.TimePreempt`
    pub time_preempt: f64,
    /// `Spinner.Duration`
    pub duration: f64,
    /// `HitObject.TimeFadeIn`
    pub time_fade_in: f64,
}

struct RingArc {
    fill: NodeId,
}

struct ProgressArc {
    background: NodeId,
    fill: NodeId,
}

/// lazer: ArgonSpinner and the pieces below it.
pub struct ArgonSpinner {
    /// `ArgonSpinner`
    pub root: NodeId,
    /// `ArgonSpinnerDisc`
    pub disc_piece: NodeId,
    disc: NodeId,
    fill: NodeId,
    ticks_container: NodeId,
    ticks: NodeId,
    centre: NodeId,
    ring_arcs: [RingArc; 2],
    progress_arcs: [ProgressArc; 2],
    bonus_counter: NodeId,
    spm_container: NodeId,
    spm_counter: NodeId,
    whole_rotation_count: i32,
    tracking_element_interpolation: f32,
    circulars: Vec<NodeId>,
    timing: SpinnerTiming,
}

impl ArgonSpinner {
    /// `new ArgonSpinner()` loaded (`load`) under `parent` (the `SkinnableDrawable` of the body). `glow` is `textures.Get("Gameplay/osu/spinner-glow")`
    /// of the progress arcs' `ProgressFill` (`None`: the arcs have no glow, which lazer's own resources never lack).
    pub fn add(tree: &mut Tree, parent: NodeId, timing: SpinnerTiming, glow: Option<&Texture>) -> ArgonSpinner {
        let centre_of = |tree: &mut Tree, n: NodeId| {
            tree.set_anchor(n, Anchor::CENTRE);
            tree.set_origin(n, Anchor::CENTRE);
        };
        let mut circulars = Vec::new();

        let root = tree.add(parent, Kind::Container);
        tree.set_type_name(root, "ArgonSpinner");
        tree.set_relative_size_axes(root, Axes::BOTH);
        centre_of(tree, root);

        // ---- ArgonSpinnerDisc.load ----
        let disc_piece = tree.add(root, Kind::Container);
        tree.set_type_name(disc_piece, "ArgonSpinnerDisc");
        tree.set_relative_size_axes(disc_piece, Axes::BOTH);
        centre_of(tree, disc_piece);
        tree.set_scale(disc_piece, v2(INITIAL_SCALE, INITIAL_SCALE));

        let disc = add_circular_container(tree, disc_piece, &mut circulars);
        // `disc = new CircularContainer` does not set `Masking`
        tree.set_masking(disc, false);
        centre_of(tree, disc);
        tree.set_relative_size_axes(disc, Axes::BOTH);

        let padded = tree.add(disc, Kind::Container);
        tree.set_relative_size_axes(padded, Axes::BOTH);
        tree.set_padding(padded, MarginPadding::all(8.0));
        let fill = add_circular_container(tree, padded, &mut circulars);
        tree.set_name(fill, "Fill");
        centre_of(tree, fill);
        tree.set_relative_size_axes(fill, Axes::BOTH);
        tree.set_masking(fill, true);
        tree.set_edge_effect(
            fill,
            EdgeEffect { kind: EdgeEffectType::Shadow, radius: 40.0, roundness: 0.0, offset: Vec2::ZERO, colour: color4_bytes(0xFC, 0x61, 0x8F, 255), hollow: false },
        );
        let fill_box = tree.add(fill, Kind::Box);
        tree.set_relative_size_axes(fill_box, Axes::BOTH);
        tree.set_size(fill_box, Vec2::ONE);
        tree.set_alpha(fill_box, 0.0);
        tree.set_always_present(fill_box, true);

        let ticks_container = tree.add(padded, Kind::Container);
        centre_of(tree, ticks_container);
        tree.set_relative_size_axes(ticks_container, Axes::BOTH);
        let ticks = add_ticks(tree, ticks_container, &mut circulars);

        let ring = tree.add(disc, Kind::Container);
        tree.set_name(ring, "Ring");
        tree.set_masking(ring, true);
        tree.set_relative_size_axes(ring, Axes::BOTH);
        tree.set_padding(ring, MarginPadding::all(8.0));
        let top_arc = add_ring_arc(tree, ring, "Top Arc", Vec2::ONE);
        let bottom_arc = add_ring_arc(tree, ring, "Bottom Arc", v2(1.0, -1.0));

        let sides = tree.add(disc, Kind::Container);
        tree.set_name(sides, "Sides");
        tree.set_relative_size_axes(sides, Axes::BOTH);
        let left_bar = add_progress_arc(tree, sides, "Left Bar", Vec2::ONE, glow);
        let right_bar = add_progress_arc(tree, sides, "Right Bar", v2(-1.0, 1.0), glow);

        let centre = tree.add(disc_piece, Kind::Container);
        centre_of(tree, centre);
        tree.set_size(centre, v2(IDLE_CENTRE_SIZE, IDLE_CENTRE_SIZE));
        let ring_a = add_ring_piece(tree, centre, 10.0, &mut circulars);
        tree.set_relative_size_axes(ring_a, Axes::BOTH);
        tree.set_size(ring_a, v2(0.8, 0.8));
        let ring_b = add_ring_piece(tree, centre, 3.0, &mut circulars);
        tree.set_relative_size_axes(ring_b, Axes::BOTH);
        tree.set_size(ring_b, v2(1.0, 1.0));

        // ---- ArgonSpinner.load ----
        let bonus_counter = add_osu_sprite_text(tree, root);
        tree.set_alpha(bonus_counter, 0.0);
        centre_of(tree, bonus_counter);
        tree.set_font(bonus_counter, OsuFont::get_font(Typeface::Torus, 28.0, FontWeight::Bold, false, false));
        tree.set_y(bonus_counter, -100.0);

        let spm_container = tree.add(root, Kind::Container);
        tree.set_alpha(spm_container, 0.0);
        centre_of(tree, spm_container);
        tree.set_y(spm_container, 60.0);
        let spm_counter = add_osu_sprite_text(tree, spm_container);
        tree.set_anchor(spm_counter, Anchor::TOP_CENTRE);
        tree.set_origin(spm_counter, Anchor::TOP_CENTRE);
        tree.set_text(spm_counter, "0");
        tree.set_font(spm_counter, OsuFont::get_font(Typeface::Torus, 28.0, FontWeight::SemiBold, false, false));
        let spm_label = add_osu_sprite_text(tree, spm_container);
        tree.set_anchor(spm_label, Anchor::TOP_CENTRE);
        tree.set_origin(spm_label, Anchor::TOP_CENTRE);
        tree.set_text(spm_label, "SPINS PER MINUTE");
        tree.set_font(spm_label, OsuFont::get_font(Typeface::Torus, 16.0, FontWeight::SemiBold, false, false));
        tree.set_y(spm_label, 30.0);

        ArgonSpinner {
            root,
            disc_piece,
            disc,
            fill,
            ticks_container,
            ticks,
            centre,
            ring_arcs: [top_arc, bottom_arc],
            progress_arcs: [left_bar, right_bar],
            bonus_counter,
            spm_container,
            spm_counter,
            whole_rotation_count: 0,
            tracking_element_interpolation: 0.0,
            circulars,
            timing,
        }
    }

    /// lazer: `DrawableHitObject.OnApply` of the spinner as the piece sees it: the hit object's timing, and the piece's own state back to
    /// what a new one has (the nodes themselves go back through `Tree::restore_subtree`).
    pub fn apply(&mut self, timing: SpinnerTiming) {
        self.timing = timing;
        self.whole_rotation_count = 0;
        self.tracking_element_interpolation = 0.0;
    }

    /// lazer: `spmCounter.Text = Math.Truncate(spm.NewValue).ToString(@"#0")`. Called on nearly every frame of a spinner, so the text goes
    /// through the tree's scratch buffer (`set_text_fmt`): formatting into a fresh `String` here allocated on every frame.
    pub fn set_spins_per_minute(&self, tree: &mut Tree, spm: f64) {
        let t = spm.trunc();
        // .NET formats a negative zero as "-0"
        if t == 0.0 && t.is_sign_negative() {
            tree.set_text(self.spm_counter, "-0");
        } else {
            tree.set_text_fmt(self.spm_counter, format_args!("{}", t as i64));
        }
    }

    /// lazer: ArgonSpinner.LoadComplete's `completedSpins.BindValueChanged` (`bonus_score`: `CurrentBonusScore`, `max_bonus_score`:
    /// `MaximumBonusScore`, both as `double`).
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
            tree.apply_op(b, Op::FlashColour { colour: ColourInfo::from_color4(color4_bytes(0xFC, 0x61, 0x8F, 255)), duration: 400.0, easing: Easing::None });
            tree.apply_op(b, Op::FadeOutFromOne { duration: 500.0, easing: Easing::None });
        } else {
            tree.set_text_fmt(b, format_args!("{bonus_score}"));
            let s = scale_to(tree, b, v2(1.5, 1.5), 0.0, Easing::None);
            let s = tree.seq_then(s, 0.0);
            tree.seq_append_op(s, Op::ScaleTo { scale: v2(1.0, 1.0), duration: 1000.0, easing: Easing::OutQuint });
            tree.apply_op(b, Op::FadeOutFromOne { duration: 1500.0, easing: Easing::None });
        }
    }

    /// The `Update` of `ArgonSpinner` and every piece below it, in tree order.
    pub fn update(&mut self, tree: &mut Tree, f: &SpinnerFrame) {
        // ArgonSpinner.updateSpmAlpha
        let alpha = match f.time_started {
            Some(start) => ((f.time - start) / self.timing.time_fade_in).clamp(0.0, 1.0) as f32,
            None => 0.0,
        };
        tree.set_alpha(self.spm_container, alpha);

        self.update_disc(tree, f);
        for arc in &self.ring_arcs {
            update_ring_arc(tree, arc, f);
        }
        for arc in &self.progress_arcs {
            update_progress_arc(tree, arc, f);
        }
    }

    /// lazer: ArgonSpinnerDisc.Update
    fn update_disc(&mut self, tree: &mut Tree, f: &SpinnerFrame) {
        let complete = f.time_completed.is_some_and(|t| f.time >= t);
        if complete {
            // checkNewRotationCount
            let rotations = (f.total_rotation / 360.0) as i32;
            if self.whole_rotation_count != rotations {
                self.whole_rotation_count = rotations;
                tree.finish_transforms(self.fill, Some(Member::Alpha));
                let s = fade_to(tree, self.fill, TRACKING_ALPHA + 0.2, 60.0, Easing::OutExpo);
                let s = tree.seq_then(s, 0.0);
                tree.seq_append_op(s, Op::FadeTo { alpha: TRACKING_ALPHA, duration: 250.0, easing: Easing::OutQuint });
            }
        } else {
            self.tracking_element_interpolation = damp(self.tracking_element_interpolation as f64, if f.tracking { 1.0 } else { 0.0 }, 0.985, f.elapsed.abs()) as f32;
            tree.set_alpha(self.fill, self.tracking_element_interpolation * (TRACKING_ALPHA - IDLE_ALPHA) + IDLE_ALPHA);
            let size = self.tracking_element_interpolation * (TRACKING_CENTRE_SIZE - IDLE_CENTRE_SIZE) + IDLE_CENTRE_SIZE;
            tree.set_size(self.centre, v2(size, size));
        }

        const INITIAL_FILL_SCALE: f32 = 0.1;
        let target_scale = INITIAL_FILL_SCALE + (0.98f32 - INITIAL_FILL_SCALE) * f.progress;
        let current = tree.node(self.fill).scale.x as f64;
        let s = lerp(current, target_scale as f64, (f.elapsed.abs() / 100.0).clamp(0.0, 1.0)) as f32;
        tree.set_scale(self.fill, v2(s, s));
        tree.set_rotation(self.ticks, f.tracker_rotation);
    }

    /// lazer: ArgonSpinnerDisc.updateStateTransforms (`ApplyCustomUpdateState`). `time_offset`: `Result.TimeOffset`.
    pub fn update_state_transforms(&mut self, tree: &mut Tree, state: ArmedState, time_offset: f64) {
        let t = self.timing;
        let preempt = t.time_preempt;
        let seq = tree.begin_absolute_sequence(self.disc_piece, t.start_time - preempt, true);
        scale_to(tree, self.disc_piece, v2(INITIAL_SCALE, INITIAL_SCALE), 0.0, Easing::None);
        tree.apply_op(self.ticks_container, Op::RotateTo { rotation: 0.0, duration: 0.0, easing: Easing::None });
        scale_to(tree, self.centre, v2(0.0, 0.0), 0.0, Easing::None);
        scale_to(tree, self.disc, v2(0.0, 0.0), 0.0, Easing::None);

        tree.begin_delayed_sequence(self.disc_piece, preempt / 2.0, true);
        {
            // constant ambient rotation to give the spinner "spinning" character.
            tree.apply_op(self.ticks_container, Op::RotateTo { rotation: (25.0 * t.duration / 2000.0) as f32, duration: preempt + t.duration, easing: Easing::None });
        }
        tree.end_delayed_sequence(self.disc_piece, preempt / 2.0, true);

        tree.begin_delayed_sequence(self.disc_piece, preempt / 2.0, true);
        {
            scale_to(tree, self.centre, v2(0.3, 0.3), preempt / 4.0, Easing::OutQuint);
            scale_to(tree, self.disc, v2(0.2, 0.2), preempt / 4.0, Easing::OutQuint);

            tree.begin_delayed_sequence(self.disc_piece, preempt / 2.0, true);
            scale_to(tree, self.centre, v2(0.8, 0.8), preempt / 2.0, Easing::OutQuint);
            scale_to(tree, self.disc, v2(1.0, 1.0), preempt / 2.0, Easing::OutQuint);
            tree.end_delayed_sequence(self.disc_piece, preempt / 2.0, true);
        }
        tree.end_delayed_sequence(self.disc_piece, preempt / 2.0, true);

        let delay = preempt + t.duration + time_offset;
        tree.begin_delayed_sequence(self.disc_piece, delay, true);
        match state {
            ArmedState::Hit => {
                scale_to(tree, self.disc, v2(INITIAL_SCALE * 1.2, INITIAL_SCALE * 1.2), 320.0, Easing::Out);
                let rotation = tree.node(self.ticks_container).rotation;
                tree.apply_op(self.ticks_container, Op::RotateTo { rotation: rotation + 180.0, duration: 320.0, easing: Easing::None });
            }
            ArmedState::Miss => {
                scale_to(tree, self.disc, v2(INITIAL_SCALE * 0.8, INITIAL_SCALE * 0.8), 320.0, Easing::In);
            }
            ArmedState::Idle => {}
        }
        tree.end_delayed_sequence(self.disc_piece, delay, true);
        tree.end_absolute_sequence(seq);
    }

    /// framework: CircularContainer.GenerateDrawNodeSubtree for every circular piece.
    pub fn update_circulars(&self, tree: &mut Tree) {
        update_circulars(tree, &self.circulars);
    }
}

/// lazer: ArgonSpinnerTicks.load
fn add_ticks(tree: &mut Tree, parent: NodeId, circulars: &mut Vec<NodeId>) -> NodeId {
    let root = tree.add(parent, Kind::Container);
    tree.set_type_name(root, "ArgonSpinnerTicks");
    tree.set_origin(root, Anchor::CENTRE);
    tree.set_anchor(root, Anchor::CENTRE);
    tree.set_relative_size_axes(root, Axes::BOTH);
    const COUNT: f32 = 25.0;
    let mut i = 0.0f32;
    while i < COUNT {
        let c = add_circular_container(tree, root, circulars);
        tree.set_relative_position_axes(c, Axes::BOTH);
        tree.set_masking(c, true);
        tree.set_corner_radius(c, 5.0);
        tree.set_border_colour(c, ColourInfo::from_color4(Color4::WHITE));
        tree.set_border_thickness(c, 2.0);
        tree.set_size(c, v2(30.0, 5.0));
        tree.set_origin(c, Anchor::CENTRE);
        let angle = i / COUNT * 2.0 * std::f32::consts::PI;
        tree.set_position(c, v2(0.5 + angle.sin() / 2.0 * 0.75, 0.5 + angle.cos() / 2.0 * 0.75));
        tree.set_rotation(c, -i / COUNT * 360.0 - 120.0);
        tree.set_edge_effect(c, EdgeEffect { kind: EdgeEffectType::Shadow, radius: 30.0, roundness: 0.0, offset: Vec2::ZERO, colour: Color4::new(1.0, 1.0, 1.0, 0.2), hollow: false });
        let b = tree.add(c, Kind::Box);
        tree.set_relative_size_axes(b, Axes::BOTH);
        // (the Box exists before its parent has a size in lazer: RelativeSizeAxes keeps its Size of 1)
        tree.set_size(b, Vec2::ONE);
        tree.set_alpha(b, 0.0);
        tree.set_always_present(b, true);
        i += 1.0;
    }
    root
}

const RING_ARC_FILL: f32 = 0.31;
const RING_ARC_FILL_COMPLETE: f32 = 0.50;
const RING_ARC_RADIUS: f32 = 0.02;

/// lazer: ArgonSpinnerRingArc.load
fn add_ring_arc(tree: &mut Tree, parent: NodeId, name: &str, scale: Vec2) -> RingArc {
    let root = tree.add(parent, Kind::Container);
    tree.set_type_name(root, "ArgonSpinnerRingArc");
    tree.set_anchor(root, Anchor::CENTRE);
    tree.set_origin(root, Anchor::CENTRE);
    tree.set_name(root, name);
    tree.set_scale(root, scale);
    tree.set_relative_size_axes(root, Axes::BOTH);
    let fill = tree.add(root, Kind::CircularProgress);
    tree.set_anchor(fill, Anchor::CENTRE);
    tree.set_origin(fill, Anchor::CENTRE);
    tree.set_relative_size_axes(fill, Axes::BOTH);
    tree.set_progress(fill, RING_ARC_FILL as f64);
    tree.set_rotation(fill, -RING_ARC_FILL * 180.0);
    tree.set_inner_radius(fill, RING_ARC_RADIUS);
    tree.set_rounded_caps(fill, true);
    RingArc { fill }
}

/// lazer: ArgonSpinnerRingArc.Update
fn update_ring_arc(tree: &mut Tree, a: &RingArc, f: &SpinnerFrame) {
    let elapsed = f.elapsed.abs() as f32 as f64;
    let c = *tree.node(a.fill).circular.as_deref().expect("a CircularProgress");
    let progress = damp_continuously(c.progress, if f.progress >= 1.0 { RING_ARC_FILL_COMPLETE } else { RING_ARC_FILL } as f64, 40.0, elapsed) as f32;
    tree.set_progress(a.fill, progress as f64);
    let radius = damp_continuously(c.inner_radius as f64, if f.progress >= 1.0 { RING_ARC_RADIUS * 2.2 } else { RING_ARC_RADIUS } as f64, 40.0, elapsed) as f32;
    tree.set_inner_radius(a.fill, radius);
    tree.set_rotation(a.fill, (-(progress as f64) * 180.0) as f32);
}

const PROGRESS_ARC_FILL: f32 = 0.15;
const PROGRESS_ARC_RADIUS: f32 = 0.12;

/// lazer: ArgonSpinnerProgressArc.load
fn add_progress_arc(tree: &mut Tree, parent: NodeId, name: &str, scale: Vec2, glow: Option<&Texture>) -> ProgressArc {
    let root = tree.add(parent, Kind::Container);
    tree.set_type_name(root, "ArgonSpinnerProgressArc");
    tree.set_anchor(root, Anchor::CENTRE);
    tree.set_origin(root, Anchor::CENTRE);
    tree.set_name(root, name);
    tree.set_scale(root, scale);
    tree.set_relative_size_axes(root, Axes::BOTH);

    let background = tree.add(root, Kind::CircularProgress);
    tree.set_anchor(background, Anchor::CENTRE);
    tree.set_origin(background, Anchor::CENTRE);
    tree.set_colour(background, ColourInfo::from_color4(Color4::new(1.0, 1.0, 1.0, 0.25)));
    tree.set_relative_size_axes(background, Axes::BOTH);
    tree.set_progress(background, PROGRESS_ARC_FILL as f64);
    tree.set_rotation(background, 90.0 - PROGRESS_ARC_FILL * 180.0);
    tree.set_inner_radius(background, PROGRESS_ARC_RADIUS);
    tree.set_rounded_caps(background, true);

    // ProgressFill: a CircularProgress that also draws a glow of `GlowColour` (171, 255, 255, 180) around its arc: `Gameplay/osu/spinner-glow`
    // through the `SpinnerGlow` shader (osu-render's `UiShader::SpinnerGlow`), additive, over the quad inflated by `Blur.KernelSize(50)`
    let fill = tree.add(root, Kind::CircularProgress);
    tree.set_type_name(fill, "ProgressFill");
    tree.set_anchor(fill, Anchor::CENTRE);
    tree.set_origin(fill, Anchor::CENTRE);
    tree.set_relative_size_axes(fill, Axes::BOTH);
    tree.set_inner_radius(fill, PROGRESS_ARC_RADIUS);
    tree.set_rounded_caps(fill, true);
    if let Some(glow) = glow {
        // lazer: `glowSize = Blur.KernelSize(50)` (half of the maximum blur sigma in the design, which is 100)
        tree.set_progress_glow(fill, glow.clone(), Color4::new(171.0 / 255.0, 1.0, 1.0, 180.0 / 255.0), osu_ui::tree::blur_kernel_size(50.0) as f32);
    }
    ProgressArc { background, fill }
}

/// lazer: ArgonSpinnerProgressArc.Update
fn update_progress_arc(tree: &mut Tree, a: &ProgressArc, f: &SpinnerFrame) {
    tree.set_alpha(a.background, if f.progress >= 1.0 { 0.0 } else { 1.0 });
    let elapsed = f.elapsed.abs() as f32 as f64;
    let alpha = tree.node(a.fill).alpha as f64;
    let target_alpha = if f.progress > 0.0 && f.progress < 1.0 { 1.0 } else { 0.0 };
    tree.set_alpha(a.fill, damp_continuously(alpha, target_alpha, 40.0, elapsed) as f32);
    let progress = tree.node(a.fill).circular.as_deref().expect("a CircularProgress").progress;
    let target = if f.progress >= 1.0 { 0.0f32 } else { PROGRESS_ARC_FILL * f.progress };
    let progress = damp_continuously(progress, target as f64, 40.0, elapsed) as f32 as f64;
    tree.set_progress(a.fill, progress);
    tree.set_rotation(a.fill, (90.0 - progress * 180.0) as f32);
}
