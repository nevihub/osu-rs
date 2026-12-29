//! `DrawableSpinner` with its nested ticks, rotation tracker and spins-per-minute calculator, around the Argon spinner pieces.
//!
//! lazer: osu.Game.Rulesets.Osu/Objects/Drawables/DrawableSpinner.cs, DrawableSpinnerTick.cs, DrawableSpinnerBonusTick.cs,
//! osu.Game.Rulesets.Osu/Skinning/Default/SpinnerRotationTracker.cs, SpinnerSpmCalculator.cs,
//! osu.Game/Screens/Ranking/AspectContainer.cs, osu.Game/Rulesets/Objects/Drawables/DrawableHitObject.cs (`UpdateState`).
//!
//! The rotation itself (the mouse angle, `SpinnerSpinHistory`, the ticks' results) is `osu-judge`'s: it runs lazer's
//! `DrawableSpinner.Update`, `SpinnerRotationTracker.Update` and `DrawableSpinner.UpdateAfterChildren` logic once per pass and
//! hands out a `SpinnerView`. This drawable draws it: `update` is the `Update` phase of a frame (before `Tree::update`), and
//! `update_after_children` is `UpdateAfterChildren` (after it, with the judgements the judge raised in the pass).
//!
//! What the pieces see of the rotation: lazer's `AspectContainer` holds the body before the `SpinnerRotationTracker`, so in a frame
//! the body's `Update` reads the history of the frame before (`Progress`, `TotalRotation`) and the tracker's `Rotation` of the frame
//! before, while `Tracking` is already the one `DrawableSpinner.Update` set in this frame. `prev_view` keeps the view of the pass
//! before.
//!
//! Pooling (lazer: `DrawablePool<DrawableSpinner>` in `OsuPlayfield`): `build` makes the skeleton and the skin's pieces once per pool slot,
//! `apply` is `OnApply` (timing, samples, ticks, position, life, the first state), `free` is `OnFree` (the nested ticks and samples go,
//! `Tree::restore_subtree` puts every node back to what the build made). The skin pieces' own fields are reset by their `apply`.
//! shortcut: the ticks and the samples are built again for each hit object (lazer pools `DrawableSpinnerTick` too); upgrade when
//! a spinner's allocation per use matters.
//!
//! Not ported: the spinning and bonus samples are not played (no audio here; the nodes exist), `Result.TimeStarted` and
//! `TimeCompleted` are the pass times, the rewind branches of `SpinnerSpinHistory` (the judge never rewinds).

use super::dho::{base_initial, clear_all, result_name, run_update_state, StateHooks, Timing};
use crate::argon::fx::fade_out;
use crate::argon::pieces::update_circulars;
use crate::argon::samples::{add_samples, add_sound_chain, clear_samples, fill_samples, samples_length};
use crate::argon::spinner::{damp, ArgonSpinner, SpinnerFrame, SpinnerTiming};
use crate::triangles::spinner::{DefaultSpinner, SpinnerPiece};
use crate::argon::{ArgonSkin, ArmedState};
use crate::legacy::spinner::LegacySpinner;
use osu_core::{HitObject, HitObjectKind, Spinner};
use osu_judge::{HitResult as JResult, Judgement, SpinnerView};
use osu_ui::node::HitObjectInfo;
use osu_ui::snapshot::SubtreeSnapshot;
use osu_ui::{v2, Anchor, Axes, Easing, Kind, NodeId, Tree};
use crate::spm::SpmCalculator;

/// `DrawableSpinner.score_per_tick` (`OsuScoreProcessor.GetBaseScoreForResult(LargeBonus)`)
const SCORE_PER_TICK: i32 = 50;

/// `DrawableSpinnerTick` / `DrawableSpinnerBonusTick`.
struct SpinnerTick {
    root: NodeId,
    bonus: bool,
    start_time: f64,
    combo_index: i32,
    index_in_combo: i32,
    timing: Timing,
    state: ArmedState,
    result: Option<JResult>,
    /// `Result.TimeAbsolute`
    abs_time: Option<f64>,
}

impl SpinnerTick {
    fn add(tree: &mut Tree, parent: NodeId, spinner: &Spinner, k: usize, obj: &HitObject, skin: &ArgonSkin) -> SpinnerTick {
        let t = spinner.ticks[k];
        let root = tree.add(parent, Kind::Container);
        tree.set_type_name(root, if t.bonus { "DrawableSpinnerBonusTick" } else { "DrawableSpinnerTick" });
        // lazer: DrawableHitObject.UpdateSubTreeMasking => false
        tree.set_skip_masking(root, true);
        tree.set_remove_completed_transforms(root, false);
        tree.set_remove_when_not_alive(root, false);
        // DrawableHitObject.IsPresent: `base.IsPresent || (State == Idle && Clock.CurrentTime >= LifetimeStart)`.
        // PROVEN (oracle spinner_heavy.osu at 44156 ms): the ticks that have not started are present with alpha 0 (their LifetimeStart is
        // not the `double.MaxValue` the spinner sets for its own bookkeeping as far as this check goes).
        // shortcut: written as AlwaysPresent while the tick is Idle (see `commit`), when osu-ui has the conditional presence.
        // DrawableHitObject.load: `Samples`; DrawableOsuHitObject.load: `Alpha = 0`; DrawableSpinnerTick: `Anchor = Origin = Centre`
        add_samples(tree, root, spinner.tick_samples(k));
        tree.set_alpha(root, 0.0);
        tree.set_anchor(root, Anchor::CENTRE);
        tree.set_origin(root, Anchor::CENTRE);

        let mut tick = SpinnerTick {
            root,
            bonus: t.bonus,
            start_time: t.start_time,
            combo_index: obj.combo_index,
            index_in_combo: obj.index_in_combo,
            timing: Timing { start_time: t.start_time, time_preempt: obj.time_preempt, empty_windows: false, sample_length: samples_length(skin, spinner.tick_samples(k)) },
            state: ArmedState::Idle,
            result: None,
            abs_time: None,
        };
        // OnApply: `LifetimeStart = double.MaxValue` (`DrawableSpinner` starts the next tick's life)
        tree.set_lifetime(root, f64::MAX, f64::MAX);
        tree.set_hit_object(root, Some(tick.info()));
        let hit_time = tick.hit_state_update_time();
        let timing = tick.timing;
        run_update_state(tree, root, &timing, hit_time, ArmedState::Idle, &mut tick);
        tick
    }

    fn info(&self) -> HitObjectInfo {
        HitObjectInfo {
            kind: if self.bonus { "SpinnerBonusTick" } else { "SpinnerTick" },
            start_time: self.start_time,
            combo_index: self.combo_index,
            index_in_combo: self.index_in_combo,
            state: self.state.name(),
            result: result_name(self.result),
        }
    }

    fn hit_state_update_time(&self) -> f64 {
        self.abs_time.unwrap_or(self.start_time)
    }

    /// lazer: DrawableHitObject.ApplyResult (`DrawableSpinnerTick.TriggerResult`)
    fn apply_result(&mut self, tree: &mut Tree, result: JResult, abs_time: f64) {
        assert!(self.result.is_none(), "Cannot apply result on a hitobject that already has a result.");
        self.result = Some(result);
        self.abs_time = Some(abs_time);
        let state = if result.is_hit() { ArmedState::Hit } else { ArmedState::Miss };
        let (timing, hit_time, root) = (self.timing, self.hit_state_update_time(), self.root);
        run_update_state(tree, root, &timing, hit_time, state, self);
    }
}

impl StateHooks for SpinnerTick {
    fn clear(&mut self, tree: &mut Tree) {
        let root = self.root;
        clear_all(tree, root);
    }
    fn initial(&mut self, tree: &mut Tree) {
        base_initial(tree, self.root);
    }
    fn start(&mut self, _tree: &mut Tree) {}
    fn hit(&mut self, _tree: &mut Tree, _state: ArmedState) {}
    fn commit(&mut self, tree: &mut Tree, state: ArmedState) {
        self.state = state;
        tree.set_always_present(self.root, state == ArmedState::Idle);
        tree.set_hit_object(self.root, Some(self.info()));
    }
    fn custom(&mut self, _tree: &mut Tree, _hit_time: f64, _state: ArmedState) {}
}

/// One `DrawableSpinner`.
pub struct DrawableSpinner {
    pub root: NodeId,
    samples: NodeId,
    spm_node: NodeId,
    ticks_container: NodeId,
    aspect: NodeId,
    /// `Body`: the `SkinnableDrawable` holding the `ArgonSpinner`
    pub body: NodeId,
    /// `RotationTracker`
    pub tracker: NodeId,
    spinning_sample: NodeId,
    max_bonus_sample: NodeId,
    /// the skin's spinner (`ArgonSpinner` or `DefaultSpinner`)
    pub piece: SpinnerPiece,
    ticks: Vec<SpinnerTick>,
    circulars: Vec<NodeId>,

    start_time: f64,
    end_time: f64,
    time_fade_in: f64,
    duration: f64,
    spins_required_for_bonus: i32,
    maximum_bonus_spins: i32,
    combo_index: i32,
    index_in_combo: i32,
    timing: Timing,
    spinner_timing: SpinnerTiming,

    state: ArmedState,
    result: Option<JResult>,
    /// `Result.TimeAbsolute`
    abs_time: Option<f64>,
    /// `Result.TimeStarted`, `Result.TimeCompleted`
    time_started: Option<f64>,
    time_completed: Option<f64>,
    spm: SpmCalculator,
    /// `completedFullSpins`
    completed_spins: i32,
    /// the view of the pass before (see the module docs)
    prev_view: SpinnerView,
    // Previous playfield and local cursor angles, plus the signed rotation used for drawing.
    visual_spin: Option<(f32, f32, f32)>,
    /// `ApplyCustomUpdateState` is subscribed by the disc's `LoadComplete`, after the first `UpdateState`
    custom_enabled: bool,
    /// Hidden
    vis: crate::argon::visibility::ObjectVisibility,
    /// A pooled spinner: the properties of its built nodes (before any object was applied), written back by `free`
    snapshot: Option<SubtreeSnapshot>,
    pooled: bool,
}

/// `DrawableSpinner.Progress` before anything is spun (`spins_required == 0` counts as complete).
fn initial_view(sp: &Spinner) -> SpinnerView {
    SpinnerView {
        total_rotation: 0.0,
        progress: if sp.spins_required == 0 { 1.0 } else { 0.0 },
        progress_unclamped: if sp.spins_required == 0 { 1.0 } else { 0.0 },
        completed_spins: 0,
        bonus_score: 0,
        max_bonus_score: SCORE_PER_TICK * sp.maximum_bonus_spins,
        spinning: false,
        rotation: 0.0,
    }
}

fn spinner_of(obj: &HitObject) -> &Spinner {
    match &obj.kind {
        HitObjectKind::Spinner(s) => s,
        _ => panic!("DrawableSpinner is for spinners"),
    }
}

impl DrawableSpinner {
    /// lazer: `new DrawableSpinner(spinner)`, loaded and applied (`load`, `OnApply`, `LoadComplete`) at the current time of its clock,
    /// under `parent`. It is not pooled: `Playfield` without spinner pooling uses it, and the tests compare the pooled path with it.
    pub fn add(tree: &mut Tree, parent: NodeId, obj: &HitObject, skin: &ArgonSkin, depth: f32) -> DrawableSpinner {
        let root = tree.add_with_depth(parent, Kind::Container, depth);
        let mut s = DrawableSpinner::build(tree, root, obj, skin);
        s.apply(tree, obj, skin);
        s
    }

    /// A pool slot: a loaded-on-attach, detached `DrawableSpinner` that has not been applied (lazer: `DrawablePool<DrawableSpinner>.CreateNewDrawable`).
    /// `obj`: the hit object it is made for first (only its skin pieces' construction reads it; `apply` writes the rest).
    pub fn new_pooled(tree: &mut Tree, obj: &HitObject, skin: &ArgonSkin, depth: f32) -> DrawableSpinner {
        let root = tree.new_detached_with_depth(Kind::Container, depth);
        // a pooled drawable stays a child of nothing: the playfield returns it, the tree must not remove it
        tree.set_remove_when_not_alive(root, false);
        let mut s = DrawableSpinner::build(tree, root, obj, skin);
        s.snapshot = Some(tree.snapshot_subtree(root));
        s.pooled = true;
        s
    }

    /// lazer: `DrawableHitObject.Apply(hitObject)` of a spinner taken from the pool, and the attach to the hit object container: the root goes
    /// under `container` at `depth` (`HitObjectContainer.Compare`).
    pub fn begin_use(&mut self, tree: &mut Tree, container: NodeId, obj: &HitObject, skin: &ArgonSkin, depth: f32) {
        self.apply(tree, obj, skin);
        tree.attach(container, self.root);
        tree.change_child_depth(self.root, depth);
    }

    /// lazer: `DrawableHitObject.OnFree` and the return to the pool (`DrawablePool.Return`): the nested objects and samples go, every
    /// node is back to what it was when the spinner was built, the root leaves the tree. The caller detaches the root first.
    pub fn free(&mut self, tree: &mut Tree) {
        assert!(self.pooled, "only a pooled spinner is freed");
        // OnFree: `ClearNestedHitObjects`, `Samples.ClearSamples`
        for t in self.ticks.drain(..) {
            tree.remove(t.root);
        }
        clear_samples(tree, self.samples);
        clear_samples(tree, self.spinning_sample);
        clear_samples(tree, self.max_bonus_sample);
        // ClearTransformsAfter / the properties the object changed
        tree.restore_subtree(self.snapshot.as_ref().expect("a pooled spinner has its snapshot"));
        tree.set_hit_object(self.root, None);
    }

    /// `DrawableSpinner.load` (the `ArgonSpinner` and the rest of the skeleton), built into `root`. The hit object's own parts (samples, ticks,
    /// timing, position, life) come with `apply`.
    fn build(tree: &mut Tree, root: NodeId, obj: &HitObject, skin: &ArgonSkin) -> DrawableSpinner {
        let sp = spinner_of(obj);
        tree.set_type_name(root, "DrawableSpinner");
        // lazer: DrawableHitObject.UpdateSubTreeMasking => false
        tree.set_skip_masking(root, true);
        tree.set_remove_completed_transforms(root, false);
        // DrawableHitObject.load: `Samples`
        let samples = add_sound_chain(tree, root);
        // DrawableOsuHitObject.load
        tree.set_alpha(root, 0.0);

        // DrawableSpinner.load
        tree.set_origin(root, Anchor::CENTRE);
        tree.set_relative_size_axes(root, Axes::BOTH);

        let spm_node = tree.add(root, Kind::Container);
        tree.set_type_name(spm_node, "SpinnerSpmCalculator");
        let ticks_container = tree.add(root, Kind::Container);
        tree.set_relative_size_axes(ticks_container, Axes::BOTH);
        let aspect = tree.add(root, Kind::Container);
        tree.set_type_name(aspect, "AspectContainer");
        tree.set_anchor(aspect, Anchor::CENTRE);
        tree.set_origin(aspect, Anchor::CENTRE);
        tree.set_relative_size_axes(aspect, Axes::Y);
        let body = tree.add(aspect, Kind::Container);
        tree.set_type_name(body, "SkinnableDrawable");
        let spinner_timing = SpinnerTiming { start_time: obj.start_time, time_preempt: obj.time_preempt, duration: sp.duration, time_fade_in: obj.time_fade_in };
        let piece = match (&skin.triangles, &skin.legacy) {
            (Some(textures), _) => SpinnerPiece::Default(DefaultSpinner::add(tree, body, spinner_timing, textures)),
            (None, Some(l)) => match &l.spinner {
                Some(pics) => SpinnerPiece::Legacy(LegacySpinner::add(tree, body, spinner_timing, pics, &l.config)),
                // lazer: SkinManager.AllSources: user skin, DefaultClassicSkin (the next layer of the file chain, already looked through),
                // then TrianglesSkin, which has no spinner of its own, so `SkinnableDrawable` shows `DefaultSpinner`
                None => SpinnerPiece::Default(DefaultSpinner::add(
                    tree,
                    body,
                    spinner_timing,
                    skin.default_pieces.as_ref().expect("a file skin without a spinner needs the Triangles pictures (ArgonSkin::with_default_pieces)"),
                )),
            },
            (None, None) => SpinnerPiece::Argon(ArgonSpinner::add(tree, body, spinner_timing, skin.spinner_glow.as_ref())),
        };
        tree.set_relative_size_axes(body, Axes::BOTH);
        // SpinnerRotationTracker: a CircularContainer, `RelativeSizeAxes = Axes.Both`
        let tracker = tree.add(aspect, Kind::Container);
        tree.set_type_name(tracker, "SpinnerRotationTracker");
        tree.set_relative_size_axes(tracker, Axes::BOTH);
        let spinning_sample = add_sound_chain(tree, root);
        let max_bonus_sample = add_sound_chain(tree, root);

        let circulars = vec![tracker];

        DrawableSpinner {
            root,
            samples,
            spm_node,
            ticks_container,
            aspect,
            body,
            tracker,
            spinning_sample,
            max_bonus_sample,
            piece,
            ticks: Vec::new(),
            circulars,
            start_time: obj.start_time,
            end_time: obj.end_time,
            time_fade_in: obj.time_fade_in,
            duration: sp.duration,
            spins_required_for_bonus: sp.spins_required_for_bonus(),
            maximum_bonus_spins: sp.maximum_bonus_spins,
            combo_index: obj.combo_index,
            index_in_combo: obj.index_in_combo,
            timing: Timing { start_time: obj.start_time, time_preempt: obj.time_preempt, empty_windows: false, sample_length: 0.0 },
            spinner_timing,
            state: ArmedState::Idle,
            result: None,
            abs_time: None,
            time_started: None,
            time_completed: None,
            spm: SpmCalculator::new(),
            completed_spins: 0,
            prev_view: initial_view(sp),
            visual_spin: None,
            custom_enabled: false,
            vis: skin.vis,
            snapshot: None,
            pooled: false,
        }
    }

    /// lazer: `DrawableHitObject.OnApply` of the spinner (`DrawableSpinner.OnApply`, the nested ticks, `PositionBindable`) and the first
    /// `UpdateState` with `LoadComplete` of the skin pieces, at the current time of the clock.
    fn apply(&mut self, tree: &mut Tree, obj: &HitObject, skin: &ArgonSkin) {
        let sp = spinner_of(obj);
        // the object's values
        self.start_time = obj.start_time;
        self.end_time = obj.end_time;
        self.time_fade_in = obj.time_fade_in;
        self.duration = sp.duration;
        self.spins_required_for_bonus = sp.spins_required_for_bonus();
        self.maximum_bonus_spins = sp.maximum_bonus_spins;
        self.combo_index = obj.combo_index;
        self.index_in_combo = obj.index_in_combo;
        self.timing = Timing { start_time: obj.start_time, time_preempt: obj.time_preempt, empty_windows: false, sample_length: 0.0 };
        self.spinner_timing = SpinnerTiming { start_time: obj.start_time, time_preempt: obj.time_preempt, duration: sp.duration, time_fade_in: obj.time_fade_in };
        self.vis = skin.vis;
        // a spinner that is new has nothing judged, nothing spun
        self.state = ArmedState::Idle;
        self.result = None;
        self.abs_time = None;
        self.time_started = None;
        self.time_completed = None;
        self.spm.reset();
        self.completed_spins = 0;
        self.prev_view = initial_view(sp);
        self.visual_spin = None;
        self.custom_enabled = false;
        self.piece.apply(tree, self.spinner_timing);

        // DrawableHitObject.OnApply: `Samples.Samples = HitObject.Samples`; DrawableSpinner.OnApply: the spinning and the max bonus samples
        fill_samples(tree, self.samples, &obj.samples);
        fill_samples(tree, self.spinning_sample, &sp.spinning_samples);
        fill_samples(tree, self.max_bonus_sample, std::slice::from_ref(&sp.bonus_max_sample));
        // PositionBindable.BindValueChanged(pos => Position = pos.NewValue)
        let p = obj.stacked_position();
        tree.set_position(self.root, v2(p.x, p.y));

        // nested hit objects (`CreateNestedHitObject`, `AddNestedHitObject`: `ticks.Add(tick)`)
        for k in 0..sp.ticks.len() {
            let tick = SpinnerTick::add(tree, self.ticks_container, sp, k, obj, skin);
            self.ticks.push(tick);
        }

        let root = self.root;
        tree.set_lifetime(root, obj.start_time - obj.time_preempt, f64::MAX);
        tree.set_hit_object(root, Some(self.info()));
        self.update_state(tree, ArmedState::Idle, true);
        // ArgonSpinnerDisc.LoadComplete: `ApplyCustomUpdateState += updateStateTransforms; updateStateTransforms(.., State.Value)`
        self.custom_enabled = true;
        let hit_time = self.hit_state_update_time();
        self.piece.update_state_transforms(tree, ArmedState::Idle, 0.0, None, hit_time);
        // ArgonSpinner.LoadComplete: `spinsPerMinute.BindValueChanged(.., true)`
        self.piece.set_spins_per_minute(tree, 0.0);
    }

    /// Whether the root has left the tree's life (`Drawable.RemoveWhenNotAlive` of a pooled drawable, which the tree does not remove).
    pub fn is_dead(&self, tree: &Tree, time: f64) -> bool {
        let n = tree.node(self.root);
        !n.is_alive && time > n.lifetime_start
    }

    fn info(&self) -> HitObjectInfo {
        HitObjectInfo { kind: "Spinner", start_time: self.start_time, combo_index: self.combo_index, index_in_combo: self.index_in_combo, state: self.state.name(), result: result_name(self.result) }
    }

    pub fn start_time(&self) -> f64 {
        self.start_time
    }

    pub fn state(&self) -> ArmedState {
        self.state
    }

    /// lazer: DrawableHitObject.HitStateUpdateTime
    pub fn hit_state_update_time(&self) -> f64 {
        self.abs_time.unwrap_or(self.end_time)
    }

    pub fn is_judged(&self) -> bool {
        self.result.is_some()
    }

    fn update_state(&mut self, tree: &mut Tree, new_state: ArmedState, force: bool) {
        if self.state == new_state && !force {
            return;
        }
        let (t, hit_time, root) = (self.timing, self.hit_state_update_time(), self.root);
        run_update_state(tree, root, &t, hit_time, new_state, self);
    }

    /// lazer: ApplyResult of the spinner itself (`Result.TimeOffset` is `abs_time - end_time`).
    pub fn apply_result(&mut self, tree: &mut Tree, result: JResult, abs_time: f64) {
        assert!(self.result.is_none(), "Cannot apply result on a hitobject that already has a result.");
        self.result = Some(result);
        self.abs_time = Some(abs_time);
        let s = if result.is_hit() { ArmedState::Hit } else { ArmedState::Miss };
        self.update_state(tree, s, false);
    }

    /// lazer: ApplyResult of tick `k` (`DrawableSpinnerTick.TriggerResult`).
    pub fn apply_tick_result(&mut self, tree: &mut Tree, k: usize, result: JResult, abs_time: f64) {
        self.ticks[k].apply_result(tree, result, abs_time);
        // the tick's `ApplyCustomUpdateState` reaches the spinner's subscribers (`DrawableHitObject.onApplyCustomUpdateState`)
        if self.custom_enabled {
            let (bonus, state) = (self.ticks[k].bonus, self.ticks[k].state);
            let hit_time = self.ticks[k].hit_state_update_time();
            self.piece.tick_state_transforms(tree, bonus, state, hit_time);
        }
    }

    /// The `StartTime` of tick `k` of the spinner (for the absolute time of its result).
    pub fn tick_start_time(&self, k: usize) -> f64 {
        self.ticks[k].start_time
    }

    /// The next update reads the previous progress and tracker rotation. Restoring
    /// the bonus counter directly avoids replaying the old bonus flashes and sounds.
    pub(super) fn restore_motion(&mut self, tree: &mut Tree, view: &SpinnerView, state: &super::SpinnerRestore) {
        tree.set_rotation(self.tracker, state.disc);
        self.prev_view = *view;
        self.time_started = state.time_started;
        self.time_completed = state.time_completed;
        self.completed_spins = view.completed_spins;
        self.spm.clone_from(&state.spm);
        self.piece.set_spins_per_minute(tree, self.spm.result());
    }

    // lazer: Playfield.GamefieldToScreenSpace and SpinnerRotationTracker.OnMouseMove / Update.
    // The screen round trip changes the last bits of the angle. They accumulate enough to
    // move the rotating DefaultSpinner icon across a pixel edge. Never feed them into scoring.
    pub(super) fn project_rotation(&mut self, tree: &Tree, field: NodeId, judge: &osu_judge::Judge, index: usize, cursor: osu_core::Vec2, view: &mut SpinnerView) {
        if !matches!(self.piece, SpinnerPiece::Default(_)) || judge.map().mods.assist.spun_out {
            return;
        }
        let screen = tree.to_screen_space(field, v2(cursor.x, cursor.y));
        let local = tree.to_local_space(self.aspect, screen) - tree.draw_size(self.tracker) * 0.5;
        let offset = cursor - judge.map().objects[index].position;
        let angle = |x: f32, y: f32| -(x.atan2(y) * 180.0) / std::f32::consts::PI;
        let raw = angle(offset.x, offset.y);
        let projected = angle(local.x, local.y);
        if let Some((last_raw, last_projected, rotation)) = self.visual_spin {
            let step = |mut delta: f32| {
                if !view.spinning { return 0.0; }
                if delta > 180.0 { delta -= 360.0; }
                if delta < -180.0 { delta += 360.0; }
                (f64::from(delta) * judge.rate().abs()) as f32
            };
            // A seek or several judge passes between draws can omit whole turns. In that
            // case resume at the judge's rotation instead of reconstructing missed input.
            if self.prev_view.rotation + step(raw - last_raw) == view.rotation {
                view.rotation = rotation + step(projected - last_projected);
            }
        }
        self.visual_spin = Some((raw, projected, view.rotation));
    }

    /// The `Update` phase of a frame, before `Tree::update`: `DrawableSpinner.Update`, `AspectContainer.Update`, the body's pieces
    /// and `SpinnerRotationTracker.Update`, in tree order. `view`: what the judge computed in this pass.
    pub fn update(&mut self, tree: &mut Tree, now: f64, elapsed: f64, view: &SpinnerView) {
        // DrawableSpinner.Update: the first tick that is not judged gets its life started
        // (Ticks can theoretically be judged at any point in the spinner's duration. A tick must be alive to correctly play back
        // samples, but for performance reasons, we only want to keep the next tick alive.)
        if let Some(next) = self.ticks.iter().find(|t| t.result.is_none()) {
            let n = tree.node(next.root);
            if n.lifetime_start == f64::MAX {
                let end = n.lifetime_end;
                tree.set_lifetime(next.root, self.start_time, end);
            }
        }

        // AspectContainer.Update: `Width = DrawHeight`
        let height = tree.draw_size(self.aspect).y;
        tree.set_width(self.aspect, height);

        // the body: it sees the history and the tracker rotation of the frame before, and the `Tracking` of this frame
        let prev = self.prev_view;
        let tracker_rotation = tree.node(self.tracker).rotation;
        let frame = SpinnerFrame {
            time: now,
            elapsed,
            progress: prev.progress,
            total_rotation: prev.total_rotation,
            tracking: view.spinning,
            tracker_rotation,
            time_started: self.time_started,
            time_completed: self.time_completed,
            hit_state_update_time: self.hit_state_update_time(),
            present: now > self.start_time - self.time_fade_in,
        };
        self.piece.update(tree, &frame);

        // SpinnerRotationTracker.Update: `Rotation = (float)Interpolation.Damp(Rotation, currentRotation, 0.99, Math.Abs(Time.Elapsed))`
        let rotation = damp(tracker_rotation as f64, view.rotation as f64, 0.99, elapsed.abs()) as f32;
        tree.set_rotation(self.tracker, rotation);
    }

    /// `DrawableHitObject.UpdateAfterChildren` (`CheckForResult`) and `DrawableSpinner.UpdateAfterChildren`, after `Tree::update`.
    /// `judgements`: what the judge raised in this pass; the ones of this spinner are applied here.
    pub fn update_after_children(&mut self, tree: &mut Tree, index: usize, now: f64, view: &SpinnerView, judgements: &[Judgement]) {
        // CheckForResult: `if (Time.Current < HitObject.StartTime) return; if (Progress >= 1) Result.TimeCompleted ??= Time.Current;`
        if self.result.is_none() && now >= self.start_time && view.progress >= 1.0 && self.time_completed.is_none() {
            self.time_completed = Some(now);
        }
        // the results of the ticks and of the spinner (`ApplyResult`), in the judge's order
        for j in judgements.iter().filter(|j| j.index == index) {
            match (j.nested, j.nested_index) {
                (None, _) => self.apply_result(tree, j.result, self.end_time + j.time_offset),
                (Some(_), Some(k)) => {
                    let abs = self.tick_start_time(k) + j.time_offset;
                    self.apply_tick_result(tree, k, j.result, abs);
                }
                (Some(_), None) => panic!("a nested judgement without its index"),
            }
        }

        // DrawableSpinner.UpdateAfterChildren
        if self.time_started.is_none() && view.spinning {
            self.time_started = Some(now);
        }
        // don't update after end time to avoid the rate display dropping during fade out.
        if now <= self.end_time
            && let Some(spm) = self.spm.set_rotation(now, view.total_rotation)
        {
            self.piece.set_spins_per_minute(tree, spm);
        }
        self.update_bonus_score(tree, view);
        self.prev_view = *view;
    }

    /// lazer: DrawableSpinner.updateBonusScore (the `completedFullSpins` binding of `ArgonSpinner`; the ticks' results are the judge's).
    fn update_bonus_score(&mut self, tree: &mut Tree, view: &SpinnerView) {
        if self.ticks.is_empty() {
            return;
        }
        if view.completed_spins < self.completed_spins {
            // rewinding, silently handle
            self.completed_spins = view.completed_spins;
            return;
        }
        let max_bonus = SCORE_PER_TICK * self.maximum_bonus_spins;
        while self.completed_spins != view.completed_spins {
            self.completed_spins += 1;
            // CurrentBonusScore: `score_per_tick * Math.Clamp(completedFullSpins.Value - SpinsRequiredForBonus, 0, MaximumBonusSpins)`
            let bonus = SCORE_PER_TICK * (self.completed_spins - self.spins_required_for_bonus).clamp(0, self.maximum_bonus_spins.max(0));
            self.piece.on_completed_spins_changed(tree, bonus as f64, max_bonus as f64);
        }
    }

    /// framework: CircularContainer.GenerateDrawNodeSubtree for every circular piece.
    pub fn update_circulars(&mut self, tree: &mut Tree) {
        update_circulars(tree, &self.circulars);
        self.piece.update_circulars(tree);
    }

    pub fn samples_node(&self) -> NodeId {
        self.samples
    }

    pub fn spm_node(&self) -> NodeId {
        self.spm_node
    }

    pub fn timing(&self) -> SpinnerTiming {
        self.spinner_timing
    }

    pub fn time_fade_in(&self) -> f64 {
        self.time_fade_in
    }

    pub fn duration(&self) -> f64 {
        self.duration
    }

    pub fn tick_container(&self) -> NodeId {
        self.ticks_container
    }
}

impl StateHooks for DrawableSpinner {
    fn clear(&mut self, tree: &mut Tree) {
        // clearExistingStateTransforms: every child propagates as the default does; a nested `DrawableHitObject` ignores the calls of
        // its parent (`DrawableHitObject.ClearTransformsAfter` / `ApplyTransformsAt` are empty).
        fn visit(tree: &mut Tree, n: NodeId, apply: bool) {
            if matches!(tree.node(n).type_name, Some("DrawableSpinnerTick" | "DrawableSpinnerBonusTick")) {
                return;
            }
            if apply {
                tree.apply_transforms_at(n, f64::MIN, false);
            } else {
                tree.clear_transforms_after(n, f64::MIN, false, None);
            }
            let kids = tree.node(n).children.clone();
            for c in kids {
                visit(tree, c, apply);
            }
        }
        let root = self.root;
        visit(tree, root, true);
        visit(tree, root, false);
    }

    fn initial(&mut self, tree: &mut Tree) {
        // DrawableHitObject / DrawableOsuHitObject: `this.FadeInFromZero()`; `DimmablePieces` is empty for a spinner
        base_initial(tree, self.root);
    }

    fn start(&mut self, _tree: &mut Tree) {}

    fn hit(&mut self, tree: &mut Tree, _state: ArmedState) {
        // DrawableSpinner.UpdateHitStateTransforms: `this.FadeOut(fade_out_duration).OnComplete(.. spinningSample.Stop()); Expire();`
        const FADE_OUT_DURATION: f64 = 240.0;
        fade_out(tree, self.root, FADE_OUT_DURATION, Easing::None);
        tree.expire(self.root, false);
    }

    fn commit(&mut self, tree: &mut Tree, state: ArmedState) {
        self.state = state;
        // `DrawableHitObject.IsPresent` (see `DrawableHitCircle::update_state`)
        if self.vis.mods.active() {
            tree.set_always_present(self.root, state == ArmedState::Idle);
        }
        tree.set_hit_object(self.root, Some(self.info()));
    }

    fn custom(&mut self, tree: &mut Tree, hit_time: f64, state: ArmedState) {
        if self.custom_enabled {
            let offset = self.abs_time.map_or(0.0, |t| t - self.end_time);
            self.piece.update_state_transforms(tree, state, offset, self.time_completed, hit_time);
        }
        // the mods' `ApplyCustomUpdateState` (subscribed when the drawable is added: before the first `UpdateState`)
        self.vis.apply_spinner(tree, self.root, self.piece.approach_circle(), self.start_time, self.end_time, self.timing.time_preempt);
    }
}
