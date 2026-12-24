//! The accuracy circle of the expanded score panel: the gauge, the graded rings, the rank badges and the rank letter, with the
//! animation that fills them.
//!
//! lazer: osu.Game/Screens/Ranking/Expanded/Accuracy/AccuracyCircle.cs AccuracyCircle, GradedCircles.cs GradedCircles, RankBadge.cs RankBadge,
//! RankText.cs RankText; osu.Game/Online/Leaderboards/DrawableRank.cs DrawableRank; osu.Game/Graphics/Sprites/GlowingSpriteText.cs
//!
//! The animation is lazer's transforms, started in `load_complete` (`AccuracyCircle.LoadComplete`); the members that have no
//! `osu-ui` transform (`Progress` of a `CircularProgress`) are moved by a [`Timeline`] each frame. The sounds `withFlair` plays go out
//! through the [`Outbox`] as `ResultsEvent::Sound`.
//!
//! The tick sample's `VolumeTo` and `FrequencyTo` ramps are reported at their value when a tick plays, as a `SamplePlay` (PROVEN against the
//! oracle's trace, `results_sounds.rs`; a play already under way does not follow the ramp after it started).

use super::data::{accuracy_cutoff_from_rank, adjust_rank, ResultsScore, ScoreRank};
use super::events::Outbox;
use super::util::*;
use crate::colour::{darken, from_hex};
use crate::report::SamplePlay;
use crate::song_select::ui::Circulars;
use osu_ui::*;

pub const APPEAR_DURATION: f64 = 200.0;
pub const ACCURACY_TRANSFORM_DELAY: f64 = 450.0;
pub const ACCURACY_TRANSFORM_DURATION: f64 = 3000.0;
pub const TEXT_APPEAR_DELAY: f64 = ACCURACY_TRANSFORM_DURATION / 2.0;
pub const RANK_CIRCLE_TRANSFORM_DELAY: f64 = 150.0;
pub const RANK_CIRCLE_TRANSFORM_DURATION: f64 = 800.0;
pub const RANK_CIRCLE_RADIUS: f32 = 0.05;
const ACCURACY_CIRCLE_RADIUS: f32 = 0.2;
pub const VIRTUAL_SS_PERCENTAGE: f64 = 0.01;
pub const GRADE_SPACING_PERCENTAGE: f64 = 2.0 / 360.0;
pub const ACCURACY_TRANSFORM_EASING: Easing = Easing::OutPow10;

/// lazer: OsuColour.ForRank
pub fn rank_colour(rank: ScoreRank) -> Color4 {
    from_hex(match rank {
        ScoreRank::XH | ScoreRank::X => "de31ae",
        ScoreRank::SH | ScoreRank::S => "02b5c3",
        ScoreRank::A => "88da20",
        ScoreRank::B => "e3b130",
        ScoreRank::C => "ff8e5d",
        ScoreRank::D => "ff5a5a",
        ScoreRank::F => "3f3f3f",
    })
}

/// lazer: DrawableRank.GetRankLetterColour
pub fn rank_letter_colour(rank: ScoreRank) -> ColourInfo {
    let v = |a: &str, b: &str| ColourInfo::gradient_vertical(SrgbColour(from_hex(a)), SrgbColour(from_hex(b)));
    match rank {
        ScoreRank::XH | ScoreRank::SH => ColourInfo::gradient_vertical(SrgbColour(Color4::WHITE), SrgbColour(from_hex("afdff0"))),
        ScoreRank::X | ScoreRank::S => v("ffe7a8", "ffb800"),
        ScoreRank::A => col(from_hex("275227")),
        ScoreRank::B => col(from_hex("553a2b")),
        ScoreRank::C => col(from_hex("473625")),
        ScoreRank::D => col(from_hex("512525")),
        ScoreRank::F => col(from_hex("CC3333")),
    }
}

/// `Color4Extensions.Lighten`
fn lighten(c: Color4, amount: f32) -> Color4 {
    crate::colour::multiply(c, 1.0 + amount)
}

/// The per-frame fixups of the screen: `CircularContainer.Update` and `DrawSizePreservingFillContainer.Update` of every node registered.
#[derive(Clone, Default)]
pub struct Fixups {
    pub circulars: Circulars,
    frame: std::rc::Rc<std::cell::Cell<(Option<f64>, f64)>>,
    preservers: std::rc::Rc<std::cell::RefCell<Vec<SizePreserving>>>,
    constrained: std::rc::Rc<std::cell::RefCell<Vec<NodeId>>>,
    /// Results badges and markers use the last drawn radius while clipped.
    own: std::rc::Rc<std::cell::RefCell<Vec<NodeId>>>,
    /// what a drawable's `load` / `LoadComplete` does, once `UpdateSubTree` first reaches the gate node
    on_update: std::rc::Rc<std::cell::RefCell<Vec<(NodeId, OnUpdate)>>>,
    /// Children a parent made visible in ScheduleAfterChildren, ready for the next frame.
    resume: std::rc::Rc<std::cell::RefCell<Vec<NodeId>>>,
    /// (time, container): applied at the start of the pass that shows a badge (`pre_update`)
    shows: std::rc::Rc<std::cell::RefCell<Vec<(f64, SizePreserving)>>>,
}

type OnUpdate = Box<dyn FnOnce(&mut Tree)>;

impl std::ops::Deref for Fixups {
    type Target = Circulars;
    fn deref(&self) -> &Circulars {
        &self.circulars
    }
}

impl Fixups {
    pub fn elapsed(&self) -> f64 {
        self.frame.get().1
    }

    pub fn add_preserver(&self, p: SizePreserving) {
        self.preservers.borrow_mut().push(p);
    }

    /// This subtree has already been laid out this frame. Repeated passes update its parent only.
    pub fn resume_next_frame(&self, tree: &mut Tree, node: NodeId) {
        tree.defer_child_updates(node, true);
        self.resume.borrow_mut().push(node);
    }

    /// A `DrawSizePreservingFillContainer` to scale at `at`, before the tree's pass that makes its content present.
    pub fn schedule_show(&self, at: f64, p: SizePreserving) {
        self.shows.borrow_mut().push((at, p));
    }

    /// Before the tree's pass of a frame at `now`: lazer updates a node that gets visible top down in that pass, so its size-preserving
    /// container has scaled the content before the triangles (`Reset` at `LoadComplete`) read their size (PROVEN by the oracle's pixels).
    pub fn pre_update(&self, tree: &mut Tree, now: f64) {
        self.frame.set((Some(now), now - self.frame.get().0.unwrap_or(now)));
        // framework: CircularContainer.cs CircularContainer.GenerateDrawNodeSubtree.
        // Its radius reflects the last drawn frame, not the layout of a clipped subtree.
        for &c in self.own.borrow().iter() {
            let mut parent = Some(c);
            while let Some(n) = parent {
                if !tree.node(n).loaded() || !tree.node(n).is_present() || tree.is_masked_away(n) {
                    break;
                }
                parent = tree.node(n).parent;
            }
            if parent.is_none() {
                let ds = tree.draw_size(c);
                tree.set_corner_radius(c, ds.x.min(ds.y) / 2.0);
            }
        }
        for c in self.resume.borrow_mut().drain(..) {
            tree.defer_child_updates(c, false);
        }
        let mut all = self.shows.borrow_mut();
        let mut i = 0;
        while i < all.len() {
            if all[i].0 <= now {
                let (_, p) = all.remove(i);
                p.apply(tree);
            } else {
                i += 1;
            }
        }
    }

    /// Badges in a score panel use the last draw pass. Other circles such as the
    /// dialog ring use Circulars::add and only need an ordinary layout update.
    pub(super) fn add_on_draw(&self, n: NodeId) {
        self.own.borrow_mut().push(n);
    }

    /// Runs `f` the first frame `gate` is updated (a node that is not present is not loaded, so what its `load` sets waits).
    pub fn on_first_update(&self, gate: NodeId, f: impl FnOnce(&mut Tree) + 'static) {
        self.on_update.borrow_mut().push((gate, Box::new(f)));
    }

    /// A `ConstrainedIconContainer` to fit its icon every frame.
    pub fn add_constrained(&self, n: NodeId) {
        self.constrained.borrow_mut().push(n);
    }

    /// Drops every registration under `root` (call before the content under it expires: freed node ids are reused,
    /// and a stale registration would then drive the new node that reuses the id).
    pub fn forget_subtree(&self, tree: &Tree, root: NodeId) {
        let mut gone = Vec::new();
        let mut stack = vec![root];
        while let Some(n) = stack.pop() {
            gone.push(n);
            stack.extend(tree.node(n).children.iter().copied());
        }
        self.circulars.forget_subtree(tree, root);
        self.preservers.borrow_mut().retain(|p| !gone.contains(&p.root) && !gone.contains(&p.content));
        self.shows.borrow_mut().retain(|(_, p)| !gone.contains(&p.root) && !gone.contains(&p.content));
        self.constrained.borrow_mut().retain(|c| !gone.contains(c));
        self.own.borrow_mut().retain(|c| !gone.contains(c));
        self.resume.borrow_mut().retain(|c| !gone.contains(c));
        self.on_update.borrow_mut().retain(|(g, _)| !gone.contains(g));
    }

    /// The containers' updates, parents first (a preserver's scale, then the circles' corner radii).
    pub fn update(&self, tree: &mut Tree) {
        let ready: Vec<(NodeId, OnUpdate)> = {
            let mut all = self.on_update.borrow_mut();
            let (ready, waiting) = std::mem::take(&mut *all).into_iter().partition(|(g, _)| super::util::is_updated(tree, *g));
            *all = waiting;
            ready
        };
        for (_, f) in ready {
            f(tree);
        }
        for p in self.preservers.borrow().iter() {
            p.update(tree);
        }
        for &c in self.constrained.borrow().iter() {
            if super::util::is_updated(tree, c) {
                super::widgets::constrain_icon(tree, c);
            }
        }
        self.circulars.update(tree);
    }
}

/// `DrawSizePreservingFillContainer` (strategy Minimum) around a `Container`: `Update` scales the content to the parent's child size.
#[derive(Clone, Copy)]
pub struct SizePreserving {
    pub root: NodeId,
    pub content: NodeId,
    target: Vec2,
}

impl SizePreserving {
    pub fn new(tree: &mut Tree, parent: NodeId, target: Vec2) -> SizePreserving {
        let root = class(tree, parent, "DrawSizePreservingFillContainer");
        tree.set_relative_size_axes(root, Axes::BOTH);
        let content = tree.add(root, Kind::Container);
        tree.set_relative_size_axes(content, Axes::BOTH);
        SizePreserving { root, content, target }
    }

    /// `Update` (strategy `Minimum`).
    pub fn update(&self, tree: &mut Tree) {
        if !tree.node(self.root).loaded() || !super::util::is_updated(tree, self.root) {
            return;
        }
        self.apply(tree);
    }

    /// `Update`'s work, whether or not the container is being updated: the host calls it for a container that is about to be shown, whose
    /// first update in lazer's tree pass (before its children's `LoadComplete`, e.g. the badge's triangles sizing themselves) comes first.
    pub fn apply(&self, tree: &mut Tree) {
        let Some(parent) = tree.node(self.root).parent else { return };
        let ps = tree.child_size(parent);
        let ratio = v2(ps.x / self.target.x, ps.y / self.target.y);
        let s = ratio.x.min(ratio.y);
        tree.set_scale(self.content, v2(s, s));
        tree.set_size(self.content, v2(if s == 0.0 { 0.0 } else { 1.0 / s }, if s == 0.0 { 0.0 } else { 1.0 / s }));
    }
}

/// `new DrawableRank(rank)`
pub struct DrawableRank {
    pub root: NodeId,
    pub preserving: SizePreserving,
    pub circle: NodeId,
}

impl DrawableRank {
    pub fn new(tree: &mut Tree, parent: NodeId, rank: ScoreRank, circulars: &Fixups) -> DrawableRank {
        let badge = Self::build(tree, parent, rank);
        circulars.add_preserver(badge.preserving);
        circulars.add_on_draw(badge.circle);
        badge
    }

    /// lazer: UpdateableRank.cs CreateDrawable. The carousel's 2:1 badge has a fixed size, so
    /// its draw-size and rounding are known before the first update of the triangles.
    pub(crate) fn fixed(tree: &mut Tree, parent: NodeId, rank: ScoreRank) -> DrawableRank {
        let badge = Self::build(tree, parent, rank);
        centre(tree, badge.root);
        badge.preserving.apply(tree);
        let size = tree.draw_size(badge.circle);
        tree.set_corner_radius(badge.circle, size.x.min(size.y) / 2.0);
        badge
    }

    fn build(tree: &mut Tree, parent: NodeId, rank: ScoreRank) -> DrawableRank {
        let root = class(tree, parent, "DrawableRank");
        tree.set_relative_size_axes(root, Axes::BOTH);
        tree.set_fill_mode(root, FillMode::Fit);
        tree.set_fill_aspect_ratio(root, 2.0);
        let rank_colour = rank_colour(rank);
        let preserving = SizePreserving::new(tree, root, v2(64.0, 32.0));
        let circle = class(tree, preserving.content, "CircularContainer");
        tree.set_masking(circle, true);
        tree.set_relative_size_axes(circle, Axes::BOTH);
        let b = fill_box(tree, circle);
        tree.set_colour(b, col(rank_colour));
        let tri = tree.add(circle, Kind::Triangles);
        tree.set_relative_size_axes(tri, Axes::BOTH);
        tree.set_type_name(tri, "Triangles");
        // `ClampAxes` is the class default, Both
        tree.set_triangles_legacy(tri, 1.0, 1.0, true, Axes::BOTH, true, Box::new(crate::rng::next_single));
        {
            let st = tree.triangles_mut(tri);
            st.velocity = 0.25;
            let lg = st.legacy.as_mut().expect("legacy");
            lg.colour_dark = darken(rank_colour, 0.1);
            lg.colour_light = lighten(rank_colour, 0.1);
        }
        let t = text(tree, circle, rank.letter(), OsuFont::numeric().with_size(25.0));
        centre(tree, t);
        tree.set_spacing(t, v2(-3.0, 0.0));
        tree.set_padding(t, MarginPadding { top: 5.0, ..MarginPadding::ZERO });
        tree.set_colour(t, rank_letter_colour(rank));
        tree.set_shadow_colour(t, Color4::new(0.0, 0.0, 0.0, 0.3));
        tree.set_shadow_offset(t, v2(0.0, 0.08));
        tree.set_shadow(t, true);
        DrawableRank { root, preserving, circle }
    }
}

/// `RankBadge`: a `DrawableRank` placed around the circle.
pub struct RankBadge {
    pub root: NodeId,
    rank_container: NodeId,
    overlay: NodeId,
    pub rank_display: DrawableRank,
    pub accuracy: f64,
    display_position: f64,
    pub rank: ScoreRank,
}

impl RankBadge {
    pub fn new(tree: &mut Tree, parent: NodeId, accuracy: f64, position: f64, rank: ScoreRank, circulars: &Fixups) -> RankBadge {
        let root = class(tree, parent, "RankBadge");
        tree.set_relative_size_axes(root, Axes::BOTH);
        tree.set_alpha(root, 0.0);
        let rank_container = tree.add(root, Kind::Container);
        tree.set_origin(rank_container, Anchor::CENTRE);
        tree.set_size(rank_container, v2(28.0, 14.0));
        let rank_display = DrawableRank::new(tree, rank_container, rank, circulars);
        let overlay = class(tree, rank_container, "CircularContainer");
        circulars.add_on_draw(overlay);
        tree.set_relative_size_axes(overlay, Axes::BOTH);
        tree.set_blending(overlay, BlendingParameters::ADDITIVE);
        tree.set_masking(overlay, true);
        tree.set_edge_effect(
            overlay,
            EdgeEffect { kind: EdgeEffectType::Glow, radius: 10.0, colour: with_alpha(rank_colour(rank), 0.2), ..EdgeEffect::default() },
        );
        let b = fill_box(tree, overlay);
        tree.set_alpha(b, 0.0);
        tree.set_always_present(b, true);
        RankBadge { root, rank_container, overlay, rank_display, accuracy, display_position: position, rank }
    }

    /// `Appear`
    pub fn appear(&self, tree: &mut Tree) {
        tree.apply_op(self.root, Op::FadeIn { duration: 50.0, easing: Easing::None });
        let s = tree.apply_op(self.overlay, Op::FadeIn { duration: 0.0, easing: Easing::None });
        tree.seq_append_op(s, Op::FadeOut { duration: 500.0, easing: Easing::In });
    }

    /// `Update`: starts at -90 degrees (top) and moves counter-clockwise by the accuracy
    pub fn update(&self, tree: &mut Tree) {
        if !tree.node(self.root).loaded() || !super::util::is_updated(tree, self.root) {
            return;
        }
        let t = -std::f32::consts::PI / 2.0 - (1.0 - self.display_position as f32) * std::f32::consts::PI * 2.0;
        let ds = tree.draw_size(self.root);
        let p = ds / 2.0 + v2(t.cos(), t.sin()) * ds / 2.0;
        tree.set_position(self.rank_container, p);
    }
}

/// `RankText`: the rank letter in the middle of the circle.
pub struct RankText {
    pub root: NodeId,
    rank: ScoreRank,
    glowing: NodeId,
    super_flash: NodeId,
    flash: NodeId,
}

fn glow_buffered(sigma: f32, glow_colour: Option<Color4>) -> Buffered {
    let mut b = Buffered { blur_sigma: v2(sigma, sigma), cached: true, ..Buffered::default() };
    if let Some(c) = glow_colour {
        // GlowingDrawable: DrawOriginal, glow quad, the background is the glow colour at alpha 0
        b.glow = true;
        b.draw_original = true;
        b.effect_colour = col(c);
        b.background_colour = with_alpha(c, 0.0);
        b.effect_blending = BlendingParameters::ADDITIVE;
    }
    b
}

impl RankText {
    pub fn new(tree: &mut Tree, parent: NodeId, rank: ScoreRank) -> RankText {
        let root = class(tree, parent, "RankText");
        centre(tree, root);
        tree.set_alpha(root, 0.0);
        tree.set_auto_size_axes(root, Axes::BOTH);

        let glowing = class(tree, root, "GlowingSpriteText");
        tree.set_buffered(glowing, Some(glow_buffered(3.0, Some(rank_colour(rank)))));
        tree.set_auto_size_axes(glowing, Axes::BOTH);
        centre(tree, glowing);
        let t = text(tree, glowing, rank.letter(), OsuFont::numeric().with_size(76.0).with_fixed_width(true));
        centre(tree, t);
        tree.set_shadow(t, false);
        tree.set_spacing(t, v2(-15.0, 0.0));
        tree.set_use_full_glyph_height(t, false);

        let super_flash = class(tree, root, "BufferedContainer");
        tree.set_buffered(super_flash, Some(glow_buffered(85.0, None)));
        centre(tree, super_flash);
        tree.set_size(super_flash, v2(600.0, 600.0));
        tree.set_blending(super_flash, BlendingParameters::ADDITIVE);
        tree.set_alpha(super_flash, 0.0);
        let b = box_child(tree, super_flash);
        tree.set_colour(b, col(Color4::WHITE));
        tree.set_size(b, v2(150.0, 150.0));
        centre(tree, b);

        let flash = class(tree, root, "BufferedContainer");
        tree.set_buffered(flash, Some(glow_buffered(35.0, None)));
        centre(tree, flash);
        tree.set_bypass_auto_size_axes(flash, Axes::BOTH);
        tree.set_size(flash, v2(200.0, 200.0));
        tree.set_blending(flash, BlendingParameters::ADDITIVE);
        tree.set_alpha(flash, 0.0);
        tree.set_scale(flash, v2(1.8, 1.8));
        let ft = text(tree, flash, rank.letter(), OsuFont::numeric().with_size(76.0));
        centre(tree, ft);
        tree.set_spacing(ft, v2(-15.0, 0.0));
        tree.set_use_full_glyph_height(ft, false);
        tree.set_shadow(ft, false);
        RankText { root, rank, glowing, super_flash, flash }
    }

    pub fn appear(&self, tree: &mut Tree) {
        let rank = self.rank;
        tree.apply_op(self.root, Op::FadeIn { duration: 0.0, easing: Easing::None });
        if rank < ScoreRank::A {
            let s = tree.apply_op(self.root, Op::MoveToOffset { offset: v2(0.0, -20.0), duration: 0.0, easing: Easing::None });
            tree.seq_append_op(s, Op::MoveToOffset { offset: v2(0.0, 20.0), duration: 200.0, easing: Easing::OutBounce });
            if rank <= ScoreRank::D {
                let s = tree.delay(self.root, 700.0);
                let s = tree.seq_append_op(s, Op::RotateTo { rotation: 5.0, duration: 150.0, easing: Easing::In });
                tree.seq_append_op(s, Op::MoveToOffset { offset: v2(0.0, 3.0), duration: 150.0, easing: Easing::In });
            }
            tree.apply_op(self.root, Op::FadeInFromZero { duration: 200.0, easing: Easing::OutQuint });
            return;
        }
        tree.set_colour(self.flash, col(rank_colour(rank)));
        if rank >= ScoreRank::S {
            let s = tree.apply_op(self.glowing, Op::ScaleTo { scale: v2(1.05, 1.05), duration: 0.0, easing: Easing::None });
            tree.seq_append_op(s, Op::ScaleTo { scale: v2(1.0, 1.0), duration: 3000.0, easing: Easing::OutQuint });
        }
        if rank >= ScoreRank::X {
            tree.apply_op(self.flash, Op::FadeOutFromOne { duration: 3000.0, easing: Easing::None });
            tree.apply_op(self.super_flash, Op::FadeOutFromOne { duration: 800.0, easing: Easing::OutQuint });
        } else {
            tree.apply_op(self.flash, Op::FadeOutFromOne { duration: 1200.0, easing: Easing::OutQuint });
        }
    }
}

fn box_child(tree: &mut Tree, parent: NodeId) -> NodeId {
    tree.add(parent, Kind::Box)
}

/// `GradedCircles`
pub struct GradedCircles {
    pub root: NodeId,
    circles: Vec<(NodeId, f64, f64)>,
}

impl GradedCircles {
    pub fn new(tree: &mut Tree, parent: NodeId, c: f64, b: f64, a: f64, s: f64, x: f64) -> GradedCircles {
        let root = class(tree, parent, "GradedCircles");
        tree.set_relative_size_axes(root, Axes::BOTH);
        let list = tree.add(root, Kind::Container);
        tree.set_relative_size_axes(list, Axes::BOTH);
        let defs: [(f64, f64, ScoreRank); 6] = [
            (0.0, c, ScoreRank::D),
            (c, b, ScoreRank::C),
            (b, a, ScoreRank::B),
            (a, s, ScoreRank::A),
            (s, x - VIRTUAL_SS_PERCENTAGE, ScoreRank::S),
            (x - VIRTUAL_SS_PERCENTAGE, 1.0, ScoreRank::X),
        ];
        let mut circles = Vec::new();
        for (start, end, rank) in defs {
            let n = tree.add(list, Kind::CircularProgress);
            tree.set_type_name(n, "GradedCircle");
            let start_progress = start + GRADE_SPACING_PERCENTAGE * 0.5;
            let end_progress = end - GRADE_SPACING_PERCENTAGE * 0.5;
            centre(tree, n);
            tree.set_relative_size_axes(n, Axes::BOTH);
            tree.set_inner_radius(n, RANK_CIRCLE_RADIUS);
            tree.set_rotation(n, (start_progress as f32) * 360.0);
            tree.set_colour(n, col(rank_colour(rank)));
            circles.push((n, start_progress, end_progress));
        }
        GradedCircles { root, circles }
    }

    /// `Progress = value`
    pub fn set_progress(&self, tree: &mut Tree, value: f64) {
        for &(n, start, end) in &self.circles {
            tree.set_progress(n, value.clamp(start, end) - start);
        }
    }
}

/// lazer: AccuracyCircle.inverseEasing
fn inverse_easing(easing: Easing, target_value: f64) -> f64 {
    let mut test = 0.0;
    let mut result = 0.0;
    let mut count = 2.0;
    while (result - target_value).abs() > 0.005 {
        let dir = (target_value - result).signum();
        test += dir * 1.0 / count;
        result = easing.apply(test);
        count += 1.0;
    }
    test
}

/// A sound `AccuracyCircle` plays at a time (flair only).
#[derive(Clone, Debug)]
enum Cue {
    Swoosh,
    BadgeDink { index: usize, max: bool },
    RankImpact,
    Applause,
    StartTicking(f64),
}

pub struct AccuracyCircle {
    pub root: NodeId,
    accuracy_circle: NodeId,
    graded: GradedCircles,
    #[allow(dead_code)]
    badges_container: NodeId,
    pub badges: Vec<RankBadge>,
    rank_text: RankText,
    failed_s_rank_text: Option<RankText>,
    score_rank: ScoreRank,
    accuracy: f64,
    with_flair: bool,
    is_failed_s_due_to_misses: bool,
    accuracy_x: f64,
    accuracy_s: f64,
    accuracy_a: f64,
    accuracy_b: f64,
    accuracy_c: f64,
    #[allow(dead_code)]
    accuracy_d: f64,
    graded_progress: Timeline,
    accuracy_progress: Timeline,
    /// the cues: (time, what), run in order
    cues: Vec<(f64, Cue)>,
    fixups: Fixups,
    is_ticking: bool,
    tick_rate: Timeline,
    last_tick_playback_time: f64,
    /// the frame the tick sample's `FrequencyTo` and `VolumeTo` ramps started, and the frequency they reach above 1 (`targetAccuracy`)
    tick_ramp: Option<(f64, f64)>,
    /// the time of the frame before this one: the sample's own transforms ran then (see `update`)
    previous_frame: f64,
    mods: Vec<String>,
    loaded: bool,
}

impl AccuracyCircle {
    pub fn new(tree: &mut Tree, parent: NodeId, score: &ResultsScore, with_flair: bool, circulars: &Fixups) -> AccuracyCircle {
        let accuracy_x = accuracy_cutoff_from_rank(ScoreRank::X);
        let accuracy_s = accuracy_cutoff_from_rank(ScoreRank::S);
        let accuracy_a = accuracy_cutoff_from_rank(ScoreRank::A);
        let accuracy_b = accuracy_cutoff_from_rank(ScoreRank::B);
        let accuracy_c = accuracy_cutoff_from_rank(ScoreRank::C);
        let accuracy_d = accuracy_cutoff_from_rank(ScoreRank::D);
        let is_failed_s_due_to_misses = score.accuracy >= accuracy_s && score.rank == ScoreRank::A;

        let root = class(tree, parent, "AccuracyCircle");
        // AccuracyCircle.LoadComplete scales to zero before the child pass. Without
        // flair, ExpandedPanelMiddleContent finishes that transform only after the pass.
        if !with_flair {
            tree.defer_child_updates(root, true);
        }
        centre(tree, root);
        tree.set_relative_size_axes(root, Axes::BOTH);
        tree.set_fill_mode(root, FillMode::Fit);

        let bg = tree.add(root, Kind::CircularProgress);
        tree.set_name(bg, "Background circle");
        centre(tree, bg);
        tree.set_relative_size_axes(bg, Axes::BOTH);
        tree.set_colour(bg, col(gray_byte(47)));
        tree.set_alpha(bg, 0.5);
        tree.set_inner_radius(bg, ACCURACY_CIRCLE_RADIUS + 0.01);
        tree.set_progress(bg, 1.0);

        let accuracy_circle = tree.add(root, Kind::CircularProgress);
        tree.set_name(accuracy_circle, "Accuracy circle");
        centre(tree, accuracy_circle);
        tree.set_relative_size_axes(accuracy_circle, Axes::BOTH);
        tree.set_colour(accuracy_circle, ColourInfo::gradient_vertical(SrgbColour(from_hex("#7CF6FF")), SrgbColour(from_hex("#BAFFA9"))));
        tree.set_inner_radius(accuracy_circle, ACCURACY_CIRCLE_RADIUS);

        let inner = tree.add(root, Kind::Container);
        centre(tree, inner);
        tree.set_relative_size_axes(inner, Axes::BOTH);
        tree.set_size(inner, v2(0.8, 0.8));
        tree.set_padding(inner, MarginPadding::all(2.5));
        let graded = GradedCircles::new(tree, inner, accuracy_c, accuracy_b, accuracy_a, accuracy_s, accuracy_x);
        tree.set_relative_size_axes(graded.root, Axes::BOTH);

        let badges_container = tree.add(root, Kind::Container);
        tree.set_name(badges_container, "Rank badges");
        tree.set_relative_size_axes(badges_container, Axes::BOTH);
        tree.set_padding(badges_container, MarginPadding { top: -15.0, bottom: -15.0, left: -20.0, right: -20.0 });
        let get_rank = |r: ScoreRank| adjust_rank(&score.mods, r);
        let badge_defs = [
            (accuracy_d, lerp(accuracy_d, accuracy_c, 0.5), get_rank(ScoreRank::D)),
            (accuracy_c, lerp(accuracy_c, accuracy_b, 0.5), get_rank(ScoreRank::C)),
            (accuracy_b, lerp(accuracy_b, accuracy_a, 0.5), get_rank(ScoreRank::B)),
            // The S and A badges are moved down slightly to prevent collision with the SS badge.
            (accuracy_a, lerp(accuracy_a, accuracy_s, 0.25), get_rank(ScoreRank::A)),
            (accuracy_s, lerp(accuracy_s, accuracy_x - VIRTUAL_SS_PERCENTAGE, 0.25), get_rank(ScoreRank::S)),
            (accuracy_x, accuracy_x, get_rank(ScoreRank::X)),
        ];
        let badges: Vec<RankBadge> = badge_defs.iter().map(|&(a, p, r)| RankBadge::new(tree, badges_container, a, p, r, circulars)).collect();

        let rank_text = RankText::new(tree, root, score.rank);
        let failed_s_rank_text = if is_failed_s_due_to_misses { Some(RankText::new(tree, root, ScoreRank::S)) } else { None };
        if with_flair {
            for name in [impact_sample_name(score.rank), "Results/score-tick", "Results/badge-dink", "Results/badge-dink-max", "Results/swoosh-up"] {
                poolable_sample(tree, root, name);
            }
        }
        AccuracyCircle {
            root,
            accuracy_circle,
            graded,
            badges_container,
            badges,
            rank_text,
            failed_s_rank_text,
            score_rank: score.rank,
            accuracy: score.accuracy,
            with_flair,
            is_failed_s_due_to_misses,
            accuracy_x,
            accuracy_s,
            accuracy_a,
            accuracy_b,
            accuracy_c,
            accuracy_d,
            graded_progress: Timeline::new(0.0),
            accuracy_progress: Timeline::new(0.0),
            cues: Vec::new(),
            fixups: circulars.clone(),
            is_ticking: false,
            tick_rate: Timeline::new(0.0),
            last_tick_playback_time: 0.0,
            tick_ramp: None,
            previous_frame: f64::NEG_INFINITY,
            mods: score.mods.clone(),
            loaded: false,
        }
    }

    /// `AccuracyCircle.LoadComplete`
    pub fn load_complete(&mut self, tree: &mut Tree, now: f64) {
        self.loaded = true;
        if !self.with_flair {
            self.fixups.resume.borrow_mut().push(self.root);
        }
        let s = tree.apply_op(self.root, Op::ScaleTo { scale: v2(0.0, 0.0), duration: 0.0, easing: Easing::None });
        let s = tree.seq_then(s, 0.0);
        tree.seq_append_op(s, Op::ScaleTo { scale: v2(1.0, 1.0), duration: APPEAR_DURATION, easing: Easing::OutQuint });

        if self.with_flair {
            const SWOOSH_PRE_DELAY: f64 = 443.0;
            self.cues.push((now + SWOOSH_PRE_DELAY, Cue::Swoosh));
        }

        // using (BeginDelayedSequence(RANK_CIRCLE_TRANSFORM_DELAY)) gradedCircles.TransformTo(Progress, 1.0, ...)
        self.graded_progress.add(now + RANK_CIRCLE_TRANSFORM_DELAY, RANK_CIRCLE_TRANSFORM_DURATION, 1.0, ACCURACY_TRANSFORM_EASING);

        // using (BeginDelayedSequence(ACCURACY_TRANSFORM_DELAY))
        let base = now + ACCURACY_TRANSFORM_DELAY;
        let mut target_accuracy = self.accuracy;
        let notch_percentages = [self.accuracy_s, self.accuracy_a, self.accuracy_b, self.accuracy_c];
        // Ensure the gauge overshoots or undershoots a bit so it doesn't land in the gaps of the inner graded circle.
        for p in notch_percentages {
            if almost_eq(p, target_accuracy, GRADE_SPACING_PERCENTAGE / 2.0) {
                let tipping_direction = if target_accuracy - p >= 0.0 { 1.0 } else { -1.0 };
                target_accuracy = p + tipping_direction * (GRADE_SPACING_PERCENTAGE / 2.0);
                break;
            }
        }
        // The final gap between 99.999...% (S) and 100% (SS) is exaggerated by `virtual_ss_percentage`.
        if self.score_rank == ScoreRank::X || self.score_rank == ScoreRank::XH {
            target_accuracy = 1.0;
        } else {
            target_accuracy = (self.accuracy_x - VIRTUAL_SS_PERCENTAGE - GRADE_SPACING_PERCENTAGE / 2.0).min(target_accuracy);
        }
        // The accuracy circle gauge visually fills up a bit too much.
        const VISUAL_ALIGNMENT_OFFSET: f64 = 0.001;
        if (VISUAL_ALIGNMENT_OFFSET..1.0).contains(&target_accuracy) {
            target_accuracy -= VISUAL_ALIGNMENT_OFFSET;
        }
        self.accuracy_progress.add(base, ACCURACY_TRANSFORM_DURATION, target_accuracy, ACCURACY_TRANSFORM_EASING);

        if self.with_flair {
            self.cues.push((base, Cue::StartTicking(target_accuracy)));
            // `TransformBindableTo(tickPlaybackRate, 18)` has no duration, so it has applied when the 300 ms-rate ramp (OutSine) reads its
            // start value (PROVEN: the oracle's second tick comes 24 ms after the first, not 4)
            self.tick_rate = Timeline::new(18.0);
        }

        let mut badge_num = 0usize;
        if self.score_rank != ScoreRank::F {
            let count = self.badges.len();
            for bi in 0..count {
                let (rank, accuracy) = (self.badges[bi].rank, self.badges[bi].accuracy);
                if rank > self.score_rank {
                    continue;
                }
                let delay = inverse_easing(ACCURACY_TRANSFORM_EASING, (self.accuracy_x - VIRTUAL_SS_PERCENTAGE).min(accuracy) / target_accuracy) * ACCURACY_TRANSFORM_DURATION;
                // using (BeginDelayedSequence(delay)) badge.Appear(), inside the circle's `BeginDelayedSequence(ACCURACY_TRANSFORM_DELAY)`
                // (PROVEN: the oracle's badges fade in 450 ms after the first badge's own delay)
                let at = base + delay;
                let b = &self.badges[bi];
                tree.begin_delayed_sequence(b.root, ACCURACY_TRANSFORM_DELAY + delay, true);
                b.appear(tree);
                tree.end_delayed_sequence(b.root, ACCURACY_TRANSFORM_DELAY + delay, true);
                self.fixups.schedule_show(at, b.rank_display.preserving);
                if self.with_flair {
                    self.cues.push((at, Cue::BadgeDink { index: badge_num, max: badge_num >= count - 1 }));
                    badge_num += 1;
                }
            }
        }

        // using (BeginDelayedSequence(TEXT_APPEAR_DELAY)) rankText.Appear()
        tree.begin_delayed_sequence(self.rank_text.root, TEXT_APPEAR_DELAY + ACCURACY_TRANSFORM_DELAY, true);
        self.rank_text.appear(tree);
        tree.end_delayed_sequence(self.rank_text.root, TEXT_APPEAR_DELAY + ACCURACY_TRANSFORM_DELAY, true);
        if self.with_flair {
            self.cues.push((base + TEXT_APPEAR_DELAY, Cue::RankImpact));
            const APPLAUSE_PRE_DELAY: f64 = 545.0;
            self.cues.push((base + TEXT_APPEAR_DELAY + APPLAUSE_PRE_DELAY, Cue::Applause));
        }

        if self.is_failed_s_due_to_misses {
            const ADJUST_DURATION: f64 = 200.0;
            let failed = self.failed_s_rank_text.as_ref().expect("failed S text");
            let d1 = ACCURACY_TRANSFORM_DELAY + TEXT_APPEAR_DELAY - ADJUST_DURATION;
            tree.begin_delayed_sequence(failed.root, d1, true);
            tree.apply_op(failed.root, Op::FadeIn { duration: ADJUST_DURATION, easing: Easing::None });
            tree.begin_delayed_sequence(failed.root, ADJUST_DURATION, true);
            let s = tree.apply_op(failed.root, Op::FadeColour { colour: col(Color4::new(1.0, 0.0, 0.0, 1.0)), duration: 800.0, easing: Easing::Out });
            let s = tree.seq_append_op(s, Op::RotateTo { rotation: 10.0, duration: 1000.0, easing: Easing::Out });
            let s = tree.seq_append_op(s, Op::MoveToY { y: 100.0, duration: 1000.0, easing: Easing::In });
            tree.seq_append_op(s, Op::FadeOut { duration: 800.0, easing: Easing::Out });
            tree.end_delayed_sequence(failed.root, ADJUST_DURATION, true);
            tree.end_delayed_sequence(failed.root, d1, true);
            let start = base + TEXT_APPEAR_DELAY - ADJUST_DURATION + ADJUST_DURATION;
            self.accuracy_progress.add(start, 70.0, self.accuracy_s - GRADE_SPACING_PERCENTAGE / 2.0 - VISUAL_ALIGNMENT_OFFSET, Easing::OutQuint);
            // badges.Single(b => b.Rank == getRank(ScoreRank.S)).FadeOut(70, OutQuint)
            let s_rank = adjust_rank(&self.mods, ScoreRank::S);
            if let Some(b) = self.badges.iter().find(|b| b.rank == s_rank) {
                tree.begin_delayed_sequence(b.root, start - now, true);
                tree.apply_op(b.root, Op::FadeOut { duration: 70.0, easing: Easing::OutQuint });
                tree.end_delayed_sequence(b.root, start - now, true);
            }
        }
        self.cues.sort_by(|a, b| a.0.total_cmp(&b.0));
    }

    /// `FinishTransforms(true)` of the progress values (the tree's transforms are finished by the caller).
    pub fn finish(&mut self, tree: &mut Tree) {
        self.graded_progress.finish();
        self.accuracy_progress.finish();
        self.cues.clear();
        self.is_ticking = false;
        self.apply_values(tree);
    }

    fn apply_values(&self, tree: &mut Tree) {
        self.graded.set_progress(tree, self.graded_progress.value());
        tree.set_progress(self.accuracy_circle, self.accuracy_progress.value());
    }

    /// `Update`: the values of this frame, the cues that are due, the tick sample.
    pub fn update(&mut self, tree: &mut Tree, out: &Outbox, rep: &mut dyn crate::report::Reporter, now: f64) {
        if !self.loaded {
            return;
        }
        self.graded_progress.update(now);
        self.accuracy_progress.update(now);
        self.apply_values(tree);
        for b in &self.badges {
            b.update(tree);
        }
        while let Some((t, _)) = self.cues.first() {
            if *t > now {
                break;
            }
            let (_, cue) = self.cues.remove(0);
            match cue {
                Cue::Swoosh => {
                    let mut p = SamplePlay::new("Results/swoosh-up");
                    // `const double swoosh_volume = 0.4f`
                    p.volume = f64::from(0.4f32);
                    out.play_sample(rep, p);
                }
                Cue::StartTicking(target) => {
                    // `scoreTickSound.FrequencyTo(1 + targetAccuracy, 3000, OutSine)` and `VolumeTo(0.6f).Then().VolumeTo(1.0f, 3000, OutSine)`
                    // start in the frame the scheduled callback runs
                    self.tick_ramp = Some((now, target));
                    self.tick_rate.add(now, ACCURACY_TRANSFORM_DURATION, 300.0, Easing::OutSine);
                    self.is_ticking = true;
                }
                Cue::BadgeDink { index, max } => {
                    let mut p = SamplePlay::new(if max { "Results/badge-dink-max" } else { "Results/badge-dink" });
                    p.frequency = 1.0 + index as f64 * 0.05;
                    out.play_sample(rep, p);
                }
                Cue::RankImpact => {
                    self.is_ticking = false;
                    out.play_sample(rep, SamplePlay::new(impact_sample_name(self.score_rank)));
                }
                Cue::Applause => out.applause(self.score_rank),
            }
        }
        self.tick_rate.update(now);
        if self.is_ticking && now - self.last_tick_playback_time >= self.tick_rate.value() {
            let mut p = SamplePlay::new("Results/score-tick");
            // The sample is a child that applies its transforms after this `Update` ran, so a play reads what they gave in the frame before
            // (PROVEN: the oracle's ticks in `reference/golden/results-sounds`: 0.6 and 1 at the first, then ramps that began one frame
            // after the tick that started them).
            let (start, target) = self.tick_ramp.unwrap_or((now, 0.0));
            let x = Easing::OutSine.apply(((self.previous_frame - start) / ACCURACY_TRANSFORM_DURATION).clamp(0.0, 1.0));
            p.volume = f64::from(0.6f32) + (f64::from(1.0f32) - f64::from(0.6f32)) * x;
            p.frequency = 1.0 + target * x;
            out.play_sample(rep, p);
            self.last_tick_playback_time = now;
        }
        self.previous_frame = now;
    }
}

fn impact_sample_name(rank: ScoreRank) -> &'static str {
    match rank {
        ScoreRank::D | ScoreRank::F => "Results/rank-impact-fail-d",
        ScoreRank::C | ScoreRank::B => "Results/rank-impact-fail",
        ScoreRank::A | ScoreRank::S | ScoreRank::SH => "Results/rank-impact-pass",
        ScoreRank::X | ScoreRank::XH => "Results/rank-impact-pass-ss",
    }
}
