//! The nested drawables of a slider: `DrawableSliderTail`, `DrawableSliderRepeat` (with the Argon reverse arrow) and
//! `DrawableSliderTick` (with the Argon score point).
//!
//! lazer: osu.Game.Rulesets.Osu/Objects/Drawables/DrawableSliderTail.cs, DrawableSliderRepeat.cs, DrawableSliderTick.cs,
//! osu.Game.Rulesets.Osu/Skinning/Argon/ArgonReverseArrow.cs, ArgonSliderScorePoint.cs; for the Triangles skin
//! osu.Game.Rulesets.Osu/Skinning/Default/DefaultReverseArrow.cs and the default `SliderScorePoint` of DrawableSliderTick.

use super::dho::{apply_dim, apply_repeat_fade_in, base_initial, result_name, run_update_state, StateHooks, Timing};
use super::PlayfieldAssets;
use crate::argon::visibility::{HeadFade, ObjectVisibility};
use crate::argon::colour::darken;
use crate::argon::fx::{fade_out, scale_to};
use crate::argon::main_circle_piece::OUTER_GRADIENT_SIZE;
use crate::argon::pieces::{add_circle, add_circular_container, update_circulars, OBJECT_DIMENSIONS};
use crate::argon::samples::{add_sound_chain, fill_samples, sample_holder};
use crate::argon::ArmedState;
use osu_core::{HitSample, NestedKind, Slider, SliderNested};
use osu_judge::HitResult as JResult;
use osu_ui::node::HitObjectInfo;
use osu_ui::snapshot::SubtreeSnapshot;
use crate::legacy::circle::{CircleKind, LegacyMainCirclePiece};
use crate::legacy::slider::value_at;
use crate::legacy::LegacyFieldSkin;
use osu_ui::{v2, Anchor, Axes, Color4, ColourInfo, Easing, Kind, NodeId, Op, Tree};

/// `DrawableSliderTick.ANIM_DURATION`
const TICK_ANIM_DURATION: f64 = 150.0;
/// `DrawableSliderTick.DEFAULT_TICK_SIZE`
const DEFAULT_TICK_SIZE: f32 = 16.0;
/// `ArgonSliderScorePoint.SIZE`
const SCORE_POINT_SIZE: f32 = 12.0;

/// One nested drawable of a slider.
pub struct Nested {
    pub kind: NestedKind,
    /// index into `Slider::nested`
    pub index: usize,
    pub root: NodeId,
    pub scale_container: NodeId,
    /// `CirclePiece` (a tail's or repeat's empty `SkinnableDrawable`)
    pub circle_piece: Option<NodeId>,
    /// `Arrow` (a repeat's `SkinnableDrawable` holding the `ArgonReverseArrow`)
    pub arrow: Option<NodeId>,
    arrow_main: Option<NodeId>,
    arrow_side: Option<NodeId>,
    arrow_icon: Option<NodeId>,
    arrow_root: Option<NodeId>,
    circulars: Vec<NodeId>,
    /// the Triangles skin's pieces
    triangles: bool,
    /// a file skin's `LegacyMainCirclePiece` (the tail's and the repeat's `CirclePiece`)
    legacy_piece: Option<LegacyMainCirclePiece>,
    /// a file skin's `LegacyReverseArrow`: the sprite it animates, and whether the skin is of version 1 or older (`shouldRotate`)
    legacy_arrow: Option<(NodeId, bool, bool)>,
    /// the accent colour the file skin's pieces take when they are loaded (`LoadComplete` of the piece and of the reverse arrow)
    legacy_accent: Option<Color4>,

    pub nested: SliderNested,
    span_duration: f64,
    /// the slider's `TimePreempt` (`ApplyRepeatFadeIn` delays by a third of it)
    slider_preempt: f64,
    hit_animations: bool,
    snaking_in: bool,
    /// Hidden and Traceable, and the numbers of the slider's head they fade by
    vis: ObjectVisibility,
    head_fade: HeadFade,
    combo_index: i32,
    index_in_combo: i32,
    pub state: ArmedState,
    pub result: Option<JResult>,
    /// `Result.TimeAbsolute`
    pub abs_time: Option<f64>,
    /// the rotation the reverse arrow has, and whether it has one yet (`hasRotation`)
    arrow_rotation: f32,
    has_rotation: bool,
    timing: Timing,
    animation_start: f64,
    /// `LoadComplete` has not run yet: the object was not alive when it was created (`Drawable.UpdateSubTree` loads an alive child)
    pending_load: bool,
    /// `LoadComplete` has run, now or in an earlier use of this pooled drawable
    loaded: bool,
    /// the `PausableSkinnableSound` chain, and the samples `DrawableHitObject.Update` adds to it on its first run
    sound: NodeId,
    /// where the samples hang (`snapshot` and `restore` leave them out: they come with the first update)
    holder: NodeId,
    samples: Vec<HitSample>,
    samples_loaded: bool,
    /// the values this drawable's tree was left with once it died (what the pool hands the next user)
    final_state: Option<SubtreeSnapshot>,
}

/// lazer: the `DrawablePool`s of the slider's tails, repeats and ticks (`OsuPlayfield.RegisterPool`). A drawable returned by a finished
/// slider keeps `LoadState.Loaded`; `Get` pops the most recently returned one (a stack), a new one is `Ready` until it is first alive.
/// PROVEN: oracle linear.osu, no mods: the second repeat (8976 ms) and the tail (9075 ms) of the slider at 8384 ms say `Loaded` while not
/// alive; in spinner_heavy.osu the first slider's tail is `Ready` until alive.
#[derive(Default)]
pub struct NestedPool {
    /// per kind (tail, repeat, tick): whether each free drawable was loaded, the last one being on top
    free: [Vec<(bool, Option<SubtreeSnapshot>)>; 3],
}

impl NestedPool {
    fn slot(kind: NestedKind) -> usize {
        match kind {
            NestedKind::Tail => 0,
            NestedKind::Repeat => 1,
            NestedKind::Tick => 2,
            NestedKind::Head => unreachable!("the head is a DrawableHitCircle"),
        }
    }

    /// `DrawablePool.Get`: whether the drawable popped was loaded and the values it was left with (None: the pool is empty, a new one is made).
    pub fn get(&mut self, kind: NestedKind) -> Option<(bool, Option<SubtreeSnapshot>)> {
        self.free[Self::slot(kind)].pop()
    }

    /// `DrawablePool.Return` of every nested drawable of a finished slider, in the order of its nested objects.
    pub fn put_slider(&mut self, tail: &mut Nested, repeats: &mut [Nested], ticks: &mut [Nested]) {
        for n in std::iter::once(tail).chain(repeats).chain(ticks) {
            self.free[Self::slot(n.kind)].push((n.loaded, n.final_state.take()));
        }
    }
}

impl Nested {
    /// `DrawableSliderTail`/`Repeat`/`Tick` created, applied and loaded under `parent` (a container of the slider), at the current time of
    /// the clock. `depth` orders it among its siblings.
    #[allow(clippy::too_many_arguments)]
    pub fn add(
        tree: &mut Tree,
        parent: NodeId,
        index: usize,
        n: &SliderNested,
        slider: &Slider,
        samples: &[HitSample],
        sample_length: f64,
        combo_index: i32,
        index_in_combo: i32,
        scale: f32,
        slider_preempt: f64,
        accent: Color4,
        hit_animations: bool,
        snaking_in: bool,
        assets: &PlayfieldAssets,
        triangles: bool,
        legacy: Option<&LegacyFieldSkin>,
        vis: ObjectVisibility,
        depth: f32,
        pool: &mut NestedPool,
    ) -> Nested {
        let type_name = match n.kind {
            NestedKind::Tail => "DrawableSliderTail",
            NestedKind::Repeat => "DrawableSliderRepeat",
            NestedKind::Tick => "DrawableSliderTick",
            NestedKind::Head => panic!("the slider head is a DrawableHitCircle"),
        };
        let centre = |tree: &mut Tree, id: NodeId| {
            tree.set_anchor(id, Anchor::CENTRE);
            tree.set_origin(id, Anchor::CENTRE);
        };
        let root = tree.add_with_depth(parent, Kind::Container, depth);
        tree.set_type_name(root, type_name);
        // lazer: DrawableHitObject.UpdateSubTreeMasking => false
        tree.set_skip_masking(root, true);
        tree.set_remove_completed_transforms(root, false);
        // lazer: PoolableDrawableWithLifetime.RemoveWhenNotAlive. A nested drawable stays attached
        // (with its last frame's properties) until the whole slider returns to the pool.
        tree.set_remove_when_not_alive(root, false);
        // DrawableHitObject.Update loads the samples the first time it runs (`samplesLoaded`), see `load_complete`
        let sound = add_sound_chain(tree, root);
        let holder = sample_holder(tree, sound);
        // DrawableOsuHitObject.load
        tree.set_alpha(root, 0.0);
        tree.set_origin(root, Anchor::CENTRE);
        tree.set_size(root, OBJECT_DIMENSIONS);

        let mut circulars = Vec::new();
        let mut me = Nested {
            kind: n.kind,
            index,
            root,
            scale_container: root,
            circle_piece: None,
            arrow: None,
            arrow_main: None,
            arrow_side: None,
            arrow_icon: None,
            arrow_root: None,
            circulars: Vec::new(),
            triangles,
            legacy_piece: None,
            legacy_arrow: None,
            legacy_accent: None,
            nested: *n,
            span_duration: slider.span_duration,
            slider_preempt,
            hit_animations,
            snaking_in,
            vis,
            head_fade: slider.nested.iter().find(|h| h.kind == NestedKind::Head).map_or(HeadFade { start_time: n.start_time, time_preempt: n.time_preempt, time_fade_in: n.time_fade_in }, |h| HeadFade { start_time: h.start_time, time_preempt: h.time_preempt, time_fade_in: h.time_fade_in }),
            combo_index,
            index_in_combo,
            state: ArmedState::Idle,
            result: None,
            abs_time: None,
            arrow_rotation: 0.0,
            has_rotation: false,
            timing: Timing { start_time: n.start_time, time_preempt: n.time_preempt, empty_windows: false, sample_length },
            animation_start: n.start_time - n.time_preempt,
            pending_load: false,
            loaded: false,
            sound,
            holder,
            samples: samples.to_vec(),
            samples_loaded: false,
            final_state: None,
        };

        match n.kind {
            NestedKind::Tail | NestedKind::Repeat => {
                let sc = tree.add(root, Kind::Container);
                centre(tree, sc);
                // `CirclePiece = new SkinnableDrawable(SliderTailHitCircle, _ => Empty())`: nothing in the Argon skin
                let cp = tree.add(sc, Kind::Container);
                tree.set_type_name(cp, "SkinnableDrawable");
                centre(tree, cp);
                if let Some(l) = legacy {
                    // OsuLegacySkinTransformer: `SliderTailHitCircle` is `new LegacyMainCirclePiece("sliderendcircle", false)`
                    let piece = LegacyMainCirclePiece::add(tree, cp, l, CircleKind::SliderTail, hit_animations);
                    me.legacy_accent = Some(accent);
                    me.legacy_piece = Some(piece);
                } else {
                    let empty = tree.add(cp, Kind::Container);
                    tree.set_type_name(empty, "EmptyDrawable");
                    centre(tree, empty);
                }
                tree.set_relative_size_axes(cp, Axes::BOTH);
                me.circle_piece = Some(cp);
                if n.kind == NestedKind::Repeat {
                    let arrow = tree.add(sc, Kind::Container);
                    tree.set_type_name(arrow, "SkinnableDrawable");
                    centre(tree, arrow);
                    if let Some(l) = legacy {
                        // LegacyReverseArrow.load: an auto-sized container around one `Sprite` with the skin's `reversearrow`
                        let ar = tree.add(arrow, Kind::Container);
                        tree.set_type_name(ar, "LegacyReverseArrow");
                        centre(tree, ar);
                        let sprite = tree.add(ar, Kind::Sprite);
                        centre(tree, sprite);
                        let (texture, is_default) = match &l.reverse_arrow {
                            Some((t, d)) => (Some(t.clone()), *d),
                            None => (None, false),
                        };
                        // the size the auto size finds (see `KiaiFlashingDrawable::add`)
                        if let Some(t) = &texture {
                            tree.set_size(ar, v2(t.display_width(), t.display_height()));
                        }
                        tree.set_auto_size_axes(ar, Axes::BOTH);
                        tree.set_texture(sprite, texture);
                        tree.set_relative_size_axes(arrow, Axes::BOTH);
                        me.arrow = Some(arrow);
                        me.arrow_root = Some(ar);
                        me.legacy_arrow = Some((sprite, l.config.version.is_some_and(|v| v <= 1.0), is_default));
                    } else if triangles {
                        // DefaultReverseArrow: Size = OBJECT_DIMENSIONS, one SpriteIcon (ChevronRight, additive, relative size 0.35)
                        let ar = tree.add(arrow, Kind::Container);
                        tree.set_type_name(ar, "DefaultReverseArrow");
                        centre(tree, ar);
                        tree.set_size(ar, OBJECT_DIMENSIONS);
                        let icon = tree.add(ar, Kind::Sprite);
                        tree.set_type_name(icon, "SpriteIcon");
                        tree.set_sprite_icon(icon, true);
                        tree.set_texture(icon, Some(assets.chevron_right.clone()));
                        tree.set_relative_size_axes(icon, Axes::BOTH);
                        tree.set_size(icon, v2(0.35, 0.35));
                        tree.set_blending(icon, osu_ui::BlendingParameters::ADDITIVE);
                        centre(tree, icon);
                        tree.set_relative_size_axes(arrow, Axes::BOTH);
                        me.arrow = Some(arrow);
                        me.arrow_root = Some(ar);
                        me.arrow_icon = Some(icon);
                    } else {
                    // ArgonReverseArrow
                    let ar = tree.add(arrow, Kind::Container);
                    tree.set_type_name(ar, "ArgonReverseArrow");
                    centre(tree, ar);
                    let main = tree.add(ar, Kind::Container);
                    centre(tree, main);
                    let c = add_circle(tree, main, &mut circulars);
                    tree.set_size(c, v2(40.0, 20.0));
                    centre(tree, c);
                    tree.set_colour(c, ColourInfo::from_color4(Color4::WHITE));
                    let icon = tree.add(main, Kind::Sprite);
                    tree.set_type_name(icon, "SpriteIcon");
                    tree.set_sprite_icon(icon, true);
                    tree.set_texture(icon, Some(assets.angle_double_right.clone()));
                    tree.set_size(icon, v2(16.0, 16.0));
                    centre(tree, icon);
                    tree.set_colour(icon, ColourInfo::from_color4(darken(accent, 4.0)));
                    tree.set_relative_size_axes(main, Axes::BOTH);
                    let side = tree.add(ar, Kind::Sprite);
                    centre(tree, side);
                    tree.set_texture(side, Some(assets.repeat_edge_piece.clone()));
                    tree.set_size(side, v2(OUTER_GRADIENT_SIZE, OUTER_GRADIENT_SIZE));
                    tree.set_size(ar, OBJECT_DIMENSIONS);
                    tree.set_relative_size_axes(arrow, Axes::BOTH);
                    me.arrow = Some(arrow);
                    me.arrow_root = Some(ar);
                    me.arrow_main = Some(main);
                    me.arrow_side = Some(side);
                    me.arrow_icon = Some(icon);
                    }
                }
                tree.set_relative_size_axes(cp, Axes::BOTH);
                tree.set_relative_size_axes(sc, Axes::BOTH);
                me.scale_container = sc;
            }
            NestedKind::Tick => {
                // scaleContainer = new SkinnableDrawable(SliderScorePoint): the Argon score point
                let sc = tree.add(root, Kind::Container);
                tree.set_type_name(sc, "SkinnableDrawable");
                centre(tree, sc);
                if let Some(l) = legacy {
                    // OsuLegacySkinTransformer: `SliderScorePoint` is `GetAnimation("sliderscorepoint", false, false, maxSize: OBJECT_DIMENSIONS)`: a `Sprite`
                    let sprite = tree.add(sc, Kind::Sprite);
                    centre(tree, sprite);
                    tree.set_texture(sprite, l.slider_score_point.clone());
                    // a `SkinnableDrawable` is relative-sized to its parent
                    tree.set_relative_size_axes(sc, Axes::BOTH);
                } else {
                let p = add_circular_container(tree, sc, &mut circulars);
                tree.set_origin(p, Anchor::CENTRE);
                let b = tree.add(p, Kind::Box);
                tree.set_relative_size_axes(b, Axes::BOTH);
                if triangles {
                    // the default `SliderScorePoint`: CircularContainer (size 16, border 4 white) > Box (accent, alpha 0.3)
                    tree.set_size(p, v2(DEFAULT_TICK_SIZE, DEFAULT_TICK_SIZE));
                    tree.set_border_thickness(p, DEFAULT_TICK_SIZE / 4.0);
                    tree.set_border_colour(p, ColourInfo::from_color4(Color4::WHITE));
                    tree.set_colour(b, ColourInfo::from_color4(accent));
                    tree.set_alpha(b, 0.3);
                } else {
                    tree.set_type_name(p, "ArgonSliderScorePoint");
                    tree.set_size(p, v2(SCORE_POINT_SIZE, SCORE_POINT_SIZE));
                    tree.set_border_thickness(p, 3.0);
                    tree.set_border_colour(p, ColourInfo::from_color4(accent));
                    tree.set_always_present(b, true);
                    tree.set_alpha(b, 0.0);
                }
                }
                me.scale_container = sc;
            }
            NestedKind::Head => unreachable!(),
        }
        me.circulars = circulars;

        // DrawablePool.Get: a drawable an earlier slider used keeps `Loaded` and the values its last use left (what no transform of this
        // use has reached yet); the colours follow the accent colour
        if let Some((true, left)) = pool.get(n.kind) {
            tree.mark_ever_alive(root);
            me.loaded = true;
            if let Some(left) = left {
                tree.restore_subtree_onto(&left, root, Some(holder), false);
            }
        }

        // ScaleBindable -> scaleContainer.Scale
        tree.set_scale(me.scale_container, v2(scale, scale));

        // OnApply: positions
        match n.kind {
            NestedKind::Tail => {
                let p = slider.position_at(if n.span_index % 2 == 0 { 1.0 } else { 0.0 });
                tree.set_position(root, v2(p.x, p.y));
            }
            NestedKind::Tick | NestedKind::Repeat => {}
            NestedKind::Head => unreachable!(),
        }

        // DrawableHitObject.OnApply: LifetimeStart
        tree.set_lifetime(root, n.start_time - n.time_preempt, f64::MAX);
        tree.set_hit_object(root, Some(me.info()));
        me.update_state(tree, ArmedState::Idle, true);
        // A child that is not alive is not loaded yet: its `LoadComplete` (`updateStateFromResult`) runs in the first update that finds it
        // alive, see `load_complete`.
        // DrawablePool.Get: a drawable an earlier slider used is loaded already, and its OnApply ran the state update just above
        if !me.loaded {
            me.pending_load = n.start_time - n.time_preempt > tree.time_of(root);
            me.loaded = !me.pending_load;
        } else {
            me.pending_load = false;
        }
        if me.loaded {
            me.apply_legacy_accent(tree);
        }
        me
    }

    /// The `BeatSyncedContainer` update of a tail's or repeat's file skin piece.
    pub fn update_beat(&mut self, tree: &mut Tree, src: &crate::main_menu::beat::BeatSource, time: f64) {
        if let Some(p) = &mut self.legacy_piece {
            p.update_beat(tree, src, time);
        }
    }

    /// lazer: the `accentColour.BindValueChanged(.., true)` of `LegacyMainCirclePiece.LoadComplete` and `LegacyReverseArrow.LoadComplete`.
    fn apply_legacy_accent(&mut self, tree: &mut Tree) {
        let Some(accent) = self.legacy_accent.take() else { return };
        if let Some(p) = &mut self.legacy_piece {
            p.set_accent_colour(tree, accent);
        }
        if let Some((sprite, _, is_default)) = self.legacy_arrow {
            // `arrow.Colour = textureIsDefaultSkin && c.R + c.G + c.B > 600 / 255f ? Color4.Black : Color4.White`
            let dark = is_default && accent.r + accent.g + accent.b > 600.0 / 255.0;
            tree.set_colour(sprite, ColourInfo::from_color4(if dark { Color4::BLACK } else { Color4::WHITE }));
        }
    }

    /// lazer: LegacyReverseArrow.Update precedes auto size even while a hit arrow expands.
    pub fn update_legacy_arrow_early(&mut self, tree: &mut Tree, now: f64) {
        let n = tree.node(self.root);
        if self.legacy_arrow.is_some() && n.is_present() && now >= n.lifetime_start && now < n.lifetime_end {
            self.update_legacy_arrow(tree, now);
        }
    }

    /// lazer: DrawableHitObject.clearExistingStateTransforms on reuse rewinds the
    /// fades and scale transforms. Properties written by Update (arrow scale,
    /// rotation) survive. Do the rewind before the slider releases its subtree.
    pub fn prepare_return(&mut self, tree: &mut Tree) {
        if self.loaded {
            tree.apply_transforms_at(self.root, f64::MIN, true);
            self.final_state = Some(tree.snapshot_subtree_skipping(self.root, Some(self.holder)));
        }
    }

    /// lazer: DrawableHitObject.LoadComplete (`updateStateFromResult`), run by `Drawable.UpdateSubTree` when the object is first alive.
    /// PROVEN (oracle spinner_heavy.osu, the tail at 5913.8 ms keeps the dim of the tail's `applyDimToDrawableHitObject` at 5756 ms: it
    /// ran when the tail came alive, not when the slider was created). Called before the tree's update of the pass.
    pub fn load_complete(&mut self, tree: &mut Tree) {
        let now = tree.time_of(self.root);
        if !self.pending_load && self.samples_loaded {
            return;
        }
        let n = tree.node(self.root);
        let alive = now >= n.lifetime_start && now < n.lifetime_end;
        // lazer: DrawableHitObject.Update: `if (!samplesLoaded) { samplesLoaded = true; LoadSamples(); }`, in the first update that
        // reaches the object, loaded before or not (PROVEN: oracle linear.osu, the repeat at 8976 ms holds no sample until it is alive)
        if alive && !self.samples_loaded {
            self.samples_loaded = true;
            fill_samples(tree, self.sound, &self.samples);
        }
        if self.pending_load && alive {
            self.pending_load = false;
            self.apply_legacy_accent(tree);
            self.loaded = true;
            let state = match self.result {
                None => ArmedState::Idle,
                Some(r) if r.is_hit() => ArmedState::Hit,
                Some(_) => ArmedState::Miss,
            };
            self.update_state(tree, state, true);
        }
    }

    fn info(&self) -> HitObjectInfo {
        HitObjectInfo {
            kind: match self.kind {
                NestedKind::Tail => "SliderTailCircle",
                NestedKind::Repeat => "SliderRepeat",
                NestedKind::Tick => "SliderTick",
                NestedKind::Head => "SliderHeadCircle",
            },
            start_time: self.nested.start_time,
            combo_index: self.combo_index,
            index_in_combo: self.index_in_combo,
            state: self.state.name(),
            result: result_name(self.result),
        }
    }

    /// lazer: DrawableHitObject.HitStateUpdateTime
    pub fn hit_state_update_time(&self) -> f64 {
        self.abs_time.unwrap_or(self.nested.start_time)
    }

    pub fn is_hit(&self) -> bool {
        self.result.is_some_and(|r| r.is_hit())
    }

    /// lazer: DrawableHitObject.ApplyResult followed by `updateStateFromResult`.
    pub fn apply_result(&mut self, tree: &mut Tree, result: JResult, abs_time: f64) {
        assert!(self.result.is_none(), "Cannot apply result on a hitobject that already has a result.");
        // lazer: DrawableHitObject.UpdateAfterChildren judges after the children's `Update`: the reverse arrow of the pass that judges
        // its repeat still animates as before the hit (PROVEN: linear.osu, repeat at 6213 ms, `main` scale frozen one pass later).
        if self.kind == NestedKind::Repeat {
            let now = tree.time_of(self.root);
            self.update_arrow(tree, now);
        }
        self.result = Some(result);
        self.abs_time = Some(abs_time);
        let s = if result.is_hit() { ArmedState::Hit } else { ArmedState::Miss };
        self.update_state(tree, s, false);
    }

    pub fn update_state(&mut self, tree: &mut Tree, new_state: ArmedState, force: bool) {
        if self.state == new_state && !force {
            return;
        }
        let t = self.timing;
        let hit_time = self.hit_state_update_time();
        run_update_state(tree, self.root, &t, hit_time, new_state, self);
    }

    pub fn update_circulars(&self, tree: &mut Tree) {
        update_circulars(tree, &self.circulars);
    }

    /// lazer: DrawableSliderRepeat.UpdateSnakingPosition and ArgonReverseArrow.Update. `curve` is `CurrentCurve`; `elapsed` the
    /// frame time of the clock (`Clock.ElapsedFrameTime`).
    pub fn update_snaking_position(&mut self, tree: &mut Tree, start: osu_core::Vec2, end: osu_core::Vec2, curve: &[osu_ui::Vec2], now: f64, elapsed: f64) {
        assert!(self.kind == NestedKind::Repeat);
        if self.is_hit() {
            if self.legacy_arrow.is_none() && now < tree.node(self.root).lifetime_end {
                self.update_arrow(tree, now);
            }
            return;
        }
        let is_repeat_at_end = self.nested.span_index % 2 == 0;
        let pos = if is_repeat_at_end { end } else { start };
        let pos = v2(pos.x, pos.y);
        tree.set_position(self.root, pos);
        if curve.len() >= 2 {
            let search_start: isize = if is_repeat_at_end { curve.len() as isize - 1 } else { 0 };
            let direction: isize = if is_repeat_at_end { -1 } else { 1 };
            let mut aim = osu_ui::Vec2::ZERO;
            let mut i = search_start;
            while i >= 0 && (i as usize) < curve.len() {
                let c = curve[i as usize];
                // Precision.AlmostEquals(Vector2, Vector2): both components within 1e-3
                if (c.x - pos.x).abs() <= 1e-3 && (c.y - pos.y).abs() <= 1e-3 {
                    i += direction;
                    continue;
                }
                aim = c;
                break;
            }
            let mut aim_rotation = (aim.y - pos.y).atan2(aim.x - pos.x).to_degrees();
            // `Arrow.Rotation`: the property itself, which a pooled drawable keeps from its last use (PROVEN: oracle linear.osu, no mods,
            // the repeat at 8976 ms says -277.0 before it is alive, the angle of its first frame wrapped around the old one)
            let current = if self.arrow_exists(tree) { tree.node(self.arrow.expect("repeat arrow")).rotation } else { self.arrow_rotation };
            while (aim_rotation - current).abs() > 180.0 {
                aim_rotation += if aim_rotation < current { 360.0 } else { -360.0 };
            }
            if !self.has_rotation {
                self.arrow_rotation = aim_rotation;
                self.has_rotation = true;
            } else {
                // Interpolation.ValueAt(Math.Clamp(ElapsedFrameTime, 0, 100), Rotation, aimRotation, 0, 50, Easing.OutQuint)
                let e = elapsed.clamp(0.0, 100.0);
                let t = Easing::OutQuint.apply(((e - 0.0) / 50.0).clamp(-1e300, 1e300));
                let r = current;
                self.arrow_rotation = (r as f64 + (aim_rotation as f64 - r as f64) * t) as f32;
            }
            if self.arrow_exists(tree) {
                tree.set_rotation(self.arrow.expect("repeat arrow"), self.arrow_rotation);
            }
        }
        // ArgonReverseArrow.Update only runs while the repeat is alive and present: before that the arrow keeps what the last use left
        if tree.node(self.root).is_alive {
            self.update_arrow(tree, now);
        }
    }

    /// Whether the reverse arrow's nodes are still in the tree. The tree frees a node whose lifetime has ended, and its id is then
    /// handed to the next node added, so a freed arrow must not be written to again.
    fn arrow_exists(&self, tree: &Tree) -> bool {
        self.arrow_root.is_some_and(|ar| matches!(tree.node(ar).type_name, Some("ArgonReverseArrow" | "DefaultReverseArrow" | "LegacyReverseArrow")))
    }

    /// The `LegacyReverseArrow` node of a repeat made for a file skin (what its proxy in the slider's overlay container shows).
    pub fn reverse_arrow_node(&self) -> Option<NodeId> {
        self.legacy_arrow.and(self.arrow_root)
    }

    /// lazer: LegacyReverseArrow.Update
    fn update_legacy_arrow(&mut self, tree: &mut Tree, now: f64) {
        let Some((arrow, should_rotate, _)) = self.legacy_arrow else { return };
        if !self.arrow_exists(tree) {
            return;
        }
        if now >= self.hit_state_update_time() && self.state == ArmedState::Hit {
            let anim_duration = 300f64.min(self.span_duration);
            let t = self.hit_state_update_time();
            let s = value_at(now, 1.0, 1.4, t, t + anim_duration, Easing::Out);
            tree.set_scale(arrow, v2(s, s));
        } else {
            const DURATION: f64 = 300.0;
            const ROTATION: f32 = 5.625;
            let loop_current_time = (now - self.animation_start) % DURATION;
            // Reference: osu-stable HitCircleSliderEnd.cs#L79-L96
            if should_rotate {
                tree.set_rotation(arrow, value_at(loop_current_time, ROTATION, -ROTATION, 0.0, DURATION, Easing::None));
                let s = value_at(loop_current_time, 1.3, 1.0, 0.0, DURATION, Easing::None);
                tree.set_scale(arrow, v2(s, s));
            } else {
                let s = value_at(loop_current_time, 1.3, 1.0, 0.0, DURATION, Easing::Out);
                tree.set_scale(arrow, v2(s, s));
            }
        }
    }

    /// lazer: ArgonReverseArrow.Update
    fn update_arrow(&mut self, tree: &mut Tree, now: f64) {
        if self.legacy_arrow.is_some() {
            return self.update_legacy_arrow(tree, now);
        }
        if self.triangles {
            return self.update_default_arrow(tree, now);
        }
        let (Some(root), Some(main), Some(side)) = (self.arrow_root, self.arrow_main, self.arrow_side) else { return };
        if !self.arrow_exists(tree) {
            return;
        }
        if now >= self.hit_state_update_time() && self.state == ArmedState::Hit {
            let anim = 300f64.min(self.span_duration);
            let t = Easing::Out.apply(((now - self.hit_state_update_time()) / anim).clamp(0.0, 1.0));
            let s = (1.0 + (1.5 - 1.0) * t) as f32;
            tree.set_scale(root, v2(s, s));
            return;
        }
        tree.set_scale(root, v2(1.0, 1.0));
        const MOVE_DISTANCE: f64 = -12.0;
        const SCALE_AMOUNT: f64 = 1.3;
        const MOVE_OUT: f64 = 35.0;
        const MOVE_IN: f64 = 250.0;
        const TOTAL: f64 = 300.0;
        let t = (now - self.animation_start) % TOTAL;
        let lerp = |a: f64, b: f64, t0: f64, t1: f64| -> f64 {
            let p = Easing::Out.apply(((t - t0) / (t1 - t0)).clamp(0.0, 1.0));
            a + (b - a) * p
        };
        let (s, x) = if t < MOVE_OUT {
            (lerp(1.0, SCALE_AMOUNT, 0.0, MOVE_OUT), lerp(0.0, MOVE_DISTANCE, 0.0, MOVE_OUT))
        } else {
            (lerp(SCALE_AMOUNT, 1.0, MOVE_OUT, MOVE_OUT + MOVE_IN), lerp(MOVE_DISTANCE, 0.0, MOVE_OUT, MOVE_OUT + MOVE_IN))
        };
        tree.set_scale(main, v2(s as f32, s as f32));
        tree.set_x(side, x as f32);
    }

    /// lazer: DefaultReverseArrow.Update
    fn update_default_arrow(&mut self, tree: &mut Tree, now: f64) {
        let Some(root) = self.arrow_root else { return };
        if !self.arrow_exists(tree) {
            return;
        }
        if now >= self.hit_state_update_time() && self.state == ArmedState::Hit {
            let anim = 300f64.min(self.span_duration);
            let t = Easing::Out.apply(((now - self.hit_state_update_time()) / anim).clamp(0.0, 1.0));
            let s = (1.0 + (1.5 - 1.0) * t) as f32;
            tree.set_scale(root, v2(s, s));
            return;
        }
        const SCALE_AMOUNT: f64 = 1.3;
        const MOVE_OUT: f64 = 35.0;
        const MOVE_IN: f64 = 250.0;
        const TOTAL: f64 = 300.0;
        let t = (now - self.animation_start) % TOTAL;
        let lerp = |a: f64, b: f64, t0: f64, t1: f64| -> f64 {
            let p = Easing::Out.apply(((t - t0) / (t1 - t0)).clamp(0.0, 1.0));
            a + (b - a) * p
        };
        let s = if t < MOVE_OUT { lerp(1.0, SCALE_AMOUNT, 0.0, MOVE_OUT) } else { lerp(SCALE_AMOUNT, 1.0, MOVE_OUT, MOVE_OUT + MOVE_IN) };
        tree.set_scale(root, v2(s as f32, s as f32));
    }

    /// `DrawableSlider.applyDimToDrawableHitObject` for this (tail) object, at the clock's current time.
    pub fn redim(&self, tree: &mut Tree) {
        apply_dim(tree, self.root, self.slider_preempt);
    }

    pub fn icon(&self) -> Option<NodeId> {
        self.arrow_icon
    }
}

impl StateHooks for Nested {
    fn clear(&mut self, tree: &mut Tree) {
        super::dho::clear_all(tree, self.root);
    }

    fn initial(&mut self, tree: &mut Tree) {
        match self.kind {
            NestedKind::Tail => {
                base_initial(tree, self.root);
                apply_repeat_fade_in(tree, self.circle_piece.unwrap(), self.nested.time_fade_in, self.snaking_in, self.nested.span_index, self.span_duration, self.slider_preempt);
            }
            NestedKind::Repeat => {
                base_initial(tree, self.root);
                apply_repeat_fade_in(tree, self.circle_piece.unwrap(), self.nested.time_fade_in, self.snaking_in, self.nested.span_index, self.span_duration, self.slider_preempt);
                apply_repeat_fade_in(tree, self.arrow.unwrap(), 150.0, self.snaking_in, self.nested.span_index, self.span_duration, self.slider_preempt);
            }
            NestedKind::Tick => {
                // this.FadeOut().FadeIn(ANIM_DURATION); this.ScaleTo(0.5f).ScaleTo(1f, ANIM_DURATION * 4, Easing.OutElasticHalf)
                let s = fade_out(tree, self.root, 0.0, Easing::None);
                tree.seq_append_op(s, Op::FadeIn { duration: TICK_ANIM_DURATION, easing: Easing::None });
                let s = scale_to(tree, self.root, v2(0.5, 0.5), 0.0, Easing::None);
                tree.seq_append_op(s, Op::ScaleTo { scale: v2(1.0, 1.0), duration: TICK_ANIM_DURATION * 4.0, easing: Easing::OutElasticHalf });
            }
            NestedKind::Head => unreachable!(),
        }
    }

    fn start(&mut self, _tree: &mut Tree) {}

    fn hit(&mut self, tree: &mut Tree, state: ArmedState) {
        let preempt = self.nested.time_preempt;
        match self.kind {
            NestedKind::Tail => match state {
                ArmedState::Idle => {
                    let s = tree.delay(self.root, preempt);
                    tree.seq_append_op(s, Op::FadeOut { duration: 500.0, easing: Easing::None });
                }
                ArmedState::Miss => {
                    fade_out(tree, self.root, 100.0, Easing::None);
                }
                ArmedState::Hit => {
                    if !self.hit_animations {
                        fade_out(tree, self.root, 60.0, Easing::Out);
                    } else {
                        // todo: temporary / arbitrary
                        let s = tree.delay(self.root, 800.0);
                        tree.seq_append_op(s, Op::FadeOut { duration: 0.0, easing: Easing::None });
                    }
                }
            },
            NestedKind::Repeat => {
                let anim = 300f64.min(self.span_duration);
                match state {
                    ArmedState::Idle => {
                        let s = tree.delay(self.root, preempt);
                        tree.seq_append_op(s, Op::FadeOut { duration: 0.0, easing: Easing::None });
                    }
                    ArmedState::Miss => {
                        fade_out(tree, self.root, anim, Easing::None);
                    }
                    ArmedState::Hit => {
                        fade_out(tree, self.root, anim, Easing::Out);
                    }
                }
            }
            NestedKind::Tick => match state {
                ArmedState::Idle => {
                    let s = tree.delay(self.root, preempt);
                    tree.seq_append_op(s, Op::FadeOut { duration: 0.0, easing: Easing::None });
                }
                ArmedState::Miss => {
                    fade_out(tree, self.root, TICK_ANIM_DURATION, Easing::OutQuint);
                }
                ArmedState::Hit => {
                    fade_out(tree, self.root, TICK_ANIM_DURATION, Easing::OutQuint);
                    // this.ScaleTo(Scale * 1.5f, ANIM_DURATION, Easing.Out): `Scale` is the node's own scale (1)
                    let k = tree.node(self.root).scale.x * 1.5;
                    scale_to(tree, self.root, v2(k, k), TICK_ANIM_DURATION, Easing::Out);
                }
            },
            NestedKind::Head => unreachable!(),
        }
    }

    fn commit(&mut self, tree: &mut Tree, state: ArmedState) {
        self.state = state;
        // DrawableHitObject.IsPresent: an Idle object counts as present once its lifetime has begun (it has: it is created then)
        // shortcut: written as AlwaysPresent (a zero-alpha quad is emitted), when osu-ui has the conditional presence.
        tree.set_always_present(self.root, state == ArmedState::Idle);
        tree.set_hit_object(self.root, Some(self.info()));
    }

    fn custom(&mut self, tree: &mut Tree, hit_time: f64, state: ArmedState) {
        // LegacyMainCirclePiece.updateStateTransforms (`ApplyCustomUpdateState`, subscribed before the mods')
        if let Some(p) = &mut self.legacy_piece {
            p.update_state_transforms(tree, hit_time, state);
        }
        // DrawableSlider.DimmablePieces holds the tail (a DHO): `applyDimToDrawableHitObject` runs after each of its state updates
        if self.kind == NestedKind::Tail {
            apply_dim(tree, self.root, self.slider_preempt);
        }
        // the mods' `ApplyCustomUpdateState`
        let (start, preempt) = (self.nested.start_time, self.nested.time_preempt);
        match self.kind {
            NestedKind::Tail => self.vis.apply_tail(tree, self.root, self.head_fade, start, preempt),
            NestedKind::Repeat => self.vis.apply_repeat(tree, self.root, self.circle_piece.unwrap(), self.head_fade, start, preempt, hit_time),
            NestedKind::Tick => self.vis.apply_tick(tree, self.root, start, preempt),
            NestedKind::Head => unreachable!(),
        }
    }
}

