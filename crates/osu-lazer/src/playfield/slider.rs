//! `DrawableSlider`: head, body, ticks, repeats, tail, ball and the Argon follow circle.
//!
//! lazer: osu.Game.Rulesets.Osu/Objects/Drawables/DrawableSlider.cs, DrawableSliderBall.cs, DrawableSliderHead.cs,
//! osu.Game.Rulesets.Osu/Skinning/SnakingSliderBody.cs, SliderBody.cs, Default/PlaySliderBody.cs, Default/DrawableSliderPath.cs,
//! FollowCircle.cs, Argon/ArgonSliderBody.cs, ArgonSliderBall.cs, ArgonFollowCircle.cs.
//!
//! Not ported (each stops with `todo!` where it would matter): the sliding sample, `SliderInputManager` (the
//! judge in osu-judge is the input manager: `Tracking` and the nested results come from it), the editor's `SuppressHitAnimations`.

use super::dho::{apply_dim, base_initial, result_name, run_update_state, StateHooks, Timing};
use super::follow_points::FollowPointPrep;
use super::nested::{Nested, NestedPool};
use super::PlayfieldAssets;
use crate::argon::colour::{darken, opacity};
use crate::argon::fx::{fade_colour, fade_in_from_zero, fade_out, scale_to};
use crate::argon::main_circle_piece::{GRADIENT_THICKNESS, OUTER_GRADIENT_SIZE};
use crate::argon::pieces::{add_circular_container, gradient_vertical, update_circulars, OBJECT_DIMENSIONS};
use crate::argon::samples::add_samples;
use crate::argon::skin::{ArgonSkin, SampleLengths, SkinKind};
use crate::argon::visibility::{HeadFade, ObjectVisibility};
use crate::argon::circle::CirclePieceKind;
use crate::argon::{ArmedState, CircleInit, DrawableHitCircle, HitResult};
use osu_core::{HitObject, HitObjectKind, NestedKind, PlayableBeatmap, Slider};
use osu_judge::HitResult as JResult;
use crate::legacy::slider::{body_accent, body_colours, LegacyBall, LegacyFollow};
use crate::legacy::LegacyFieldSkin;
use osu_ui::node::HitObjectInfo;
use osu_ui::transform::Member;
use osu_ui::{v2, Anchor, Axes, BlendingParameters, Color4, ColourInfo, Easing, Kind, NodeId, Op, Tree, Vec2};
use std::collections::HashSet;
use std::sync::Arc;

/// lazer: DrawableSliderBall.FOLLOW_AREA
pub const FOLLOW_AREA: f32 = 2.4;
/// lazer: Default/DrawableSliderPath.BORDER_PORTION
const BORDER_PORTION: f32 = 0.128;
/// lazer: Default/DrawableSliderPath.GRADIENT_PORTION
const GRADIENT_PORTION: f32 = 1.0 - BORDER_PORTION;
/// lazer: SliderBody.DefaultDrawableSliderPath.opacity_at_centre / opacity_at_edge
const OPACITY_AT_CENTRE: f32 = 0.3;
const OPACITY_AT_EDGE: f32 = 0.8;

/// lazer: SliderBody.DefaultDrawableSliderPath.ColourAt (the alpha of the body colour, for a position past the border portion: 0 at the
/// outer edge of the path, 1 on the centre line).
pub fn body_alpha_at(position: f32) -> f32 {
    OPACITY_AT_EDGE - (OPACITY_AT_EDGE - OPACITY_AT_CENTRE) * (position - BORDER_PORTION) / GRADIENT_PORTION
}

/// `ArgonSliderBody` with its `DrawableSliderPath`, and the snaking state of `SnakingSliderBody`.
struct Body {
    skin_node: NodeId,
    body: NodeId,
    path: NodeId,
    /// `Path.Vertices` before snaking (`CalculatedPath`)
    full: Arc<[Vec2]>,
    /// Prefix/suffix `[min_x, min_y, max_x, max_y]` bounds of `full` (including `path_radius`) for O(1) snaking bounds.
    prefix_bounds: Arc<[[f32; 4]]>,
    suffix_bounds: Arc<[[f32; 4]]>,
    path_radius: f32,
    /// Snaked curve view `(start_pt, lo, hi, end_pt)` into `full`.
    slice: (Vec2, usize, usize, Vec2),
    snaked_position: Vec2,
    path_offset: Vec2,
    size: Vec2,
    snaked_start: Option<f64>,
    snaked_end: Option<f64>,
    /// `path.position_at(snaked_start/end)`, computed in `set_range` when the range changes, so
    /// `update_after_children` does not redo the lookups while the range stands.
    cached_start_pos: osu_core::Vec2,
    cached_end_pos: osu_core::Vec2,
    snaking_in: bool,
    snaking_out: bool,
}

/// `FollowCircle` / `ArgonFollowCircle` and the `DrawableSliderBall`.
struct Ball {
    root: NodeId,
    follow: NodeId,
    follow_circle: NodeId,
    follow_fill: NodeId,
    ball_skin: NodeId,
    ball: NodeId,
    ball_fill: NodeId,
    icon: NodeId,
    tracking: bool,
    /// a file skin's `LegacySliderBall` and `LegacyFollowCircle`
    lball: Option<LegacyBall>,
    lfollow: Option<LegacyFollow>,
}

/// A slider's immutable geometry, computed once when the playfield is made (map load), so creating the drawable during play
/// only links shared data: the whole curve, its bounds and the snaking prefix/suffix bounds, in the exact form `load_body`
/// used to collect, copy and measure per slider at its creation.
pub struct SliderGeom {
    full: Arc<[Vec2]>,
    prefix_bounds: Arc<[[f32; 4]]>,
    suffix_bounds: Arc<[[f32; 4]]>,
    bounds: osu_ui::RectF,
}

impl SliderGeom {
    fn precompute(slider: &Slider, path_radius: f32, snaking_in: bool, snaking_out: bool) -> SliderGeom {
        let full: Arc<[Vec2]> = slider.path.calculated_path().iter().map(|p| v2(p.x, p.y)).collect();
        let len = full.len();
        let r = path_radius;
        let mut acc = [f32::INFINITY, f32::INFINITY, f32::NEG_INFINITY, f32::NEG_INFINITY];
        let mut prefix = Vec::new();
        if snaking_in && len > 16 {
            prefix.reserve(len);
            for vertex in full.iter() {
                acc = [acc[0].min(vertex.x - r), acc[1].min(vertex.y - r), acc[2].max(vertex.x + r), acc[3].max(vertex.y + r)];
                prefix.push(acc);
            }
        } else {
            for vertex in full.iter() {
                acc = [acc[0].min(vertex.x - r), acc[1].min(vertex.y - r), acc[2].max(vertex.x + r), acc[3].max(vertex.y + r)];
            }
        }
        let mut suffix: Vec<[f32; 4]> = Vec::new();
        if snaking_out && len > 16 {
            suffix.resize(len, [0.0; 4]);
            let mut acc = [f32::INFINITY, f32::INFINITY, f32::NEG_INFINITY, f32::NEG_INFINITY];
            for (i, vertex) in full.iter().enumerate().rev() {
                acc = [acc[0].min(vertex.x - r), acc[1].min(vertex.y - r), acc[2].max(vertex.x + r), acc[3].max(vertex.y + r)];
                suffix[i] = acc;
            }
        }
        let bounds = if len > 0 {
            let (x0, y0, x1, y1) = (acc[0].min(0.0), acc[1].min(0.0), acc[2].max(0.0), acc[3].max(0.0));
            osu_ui::RectF::new(x0, y0, x1 - x0, y1 - y0)
        } else {
            osu_ui::RectF::new(0.0, 0.0, 0.0, 0.0)
        };
        SliderGeom {
            full,
            prefix_bounds: Arc::from(prefix),
            suffix_bounds: Arc::from(suffix),
            bounds,
        }
    }
}

/// Everything about one slider that does not change between its creation and its death, prepared at map load: the shared
/// slider (its path clone is a refcount bump), its geometry and the sample length of each nested object.
pub struct SliderPrep {
    pub slider: Arc<Slider>,
    geom: SliderGeom,
    /// `samples_length` of each nested object of `slider.nested`, in the same order (its `Timing.sample_length`)
    nested_lengths: Arc<[f64]>,
}

impl SliderPrep {
    /// `legacy_or_triangles`: the body's path radius is `OBJECT_RADIUS * scale` (the legacy and Triangles bodies) rather than
    /// the Argon gradient radius (see `load_body`).
    pub fn precompute(slider: &Slider, scale: f32, legacy_or_triangles: bool, snaking_in: bool, snaking_out: bool, skin: &ArgonSkin) -> SliderPrep {
        let path_radius = if legacy_or_triangles { OBJECT_DIMENSIONS.x / 2.0 * scale } else { OUTER_GRADIENT_SIZE / 2.0 * scale };
        let nested_lengths: Arc<[f64]> = slider.nested.iter().enumerate().map(|(i, _)| crate::argon::samples::samples_length(skin, slider.nested_samples(i))).collect();
        SliderPrep {
            slider: Arc::new(slider.clone()),
            geom: SliderGeom::precompute(slider, path_radius, snaking_in, snaking_out),
            nested_lengths,
        }
    }
}

/// What a play prepares once per map: every slider's [`SliderPrep`], the objects in the order their drawables are due, the
/// follow points' lifetimes and birth order, and the map's sample names in the name cache. A playfield rebuilt in the same
/// play (a seek, a section loop, a restart) takes it over from the one before when [`MapPrep::fits`]: the orders come from
/// the map alone, whose identity `fits` pins by address, so a rebuilt playfield shares both orders.
pub struct MapPrep {
    /// Held, so its address stays its own: mods and difficulty overrides make a new map.
    map: Arc<PlayableBeatmap>,
    look: (SkinKind, bool, bool, bool),
    sample_lengths: Option<Arc<SampleLengths>>,
    sample_names: Option<Arc<HashSet<String>>>,
    /// One per object of the map, `None` for circles and spinners.
    pub sliders: Vec<Option<SliderPrep>>,
    /// The objects by (`start_time - time_preempt`, then index): the order a fresh playfield sorted for itself.
    pub(super) pending: Arc<Vec<usize>>,
    /// The follow points' lifetimes and birth order, from the objects alone (see [`FollowPointPrep`]).
    pub(super) follow_points: FollowPointPrep,
}

impl MapPrep {
    pub fn new(map: Arc<PlayableBeatmap>, skin: &ArgonSkin) -> MapPrep {
        let look = MapPrep::look(skin);
        let sliders = map.objects.iter().map(|o| match &o.kind {
            HitObjectKind::Slider(s) => Some(SliderPrep::precompute(s, o.scale, look.1, look.2, look.3, skin)),
            _ => None,
        }).collect();
        let mut pending: Vec<usize> = (0..map.objects.len()).collect();
        pending.sort_by(|&a, &b| (map.objects[a].start_time - map.objects[a].time_preempt).total_cmp(&(map.objects[b].start_time - map.objects[b].time_preempt)).then(a.cmp(&b)));
        let follow_points = FollowPointPrep::prepare(&map.objects);
        // the resolved sample names of every sample of the map, once here, so creating a drawable during
        // play only clones the cached `Arc` (see `argon::samples::cached_name`)
        crate::argon::samples::warm_sample_names(&map.objects);
        MapPrep { map, look, sample_lengths: skin.sample_lengths.clone(), sample_names: skin.sample_names.clone(), sliders, pending: Arc::new(pending), follow_points }
    }

    /// Everything of the skin [`SliderPrep::precompute`] reads besides the samples: the kind, whether the body has the legacy and
    /// Triangles radius, and the two snaking settings.
    fn look(skin: &ArgonSkin) -> (SkinKind, bool, bool, bool) {
        (skin.kind, (skin.legacy.is_some() && skin.is_legacy()) || skin.is_triangles(), skin.snaking_in, skin.snaking_out)
    }

    /// Whether [`MapPrep::new`] would make the same again: the very same map and sample tables, and an equal look.
    pub fn fits(&self, map: &Arc<PlayableBeatmap>, skin: &ArgonSkin) -> bool {
        fn same<T>(a: &Option<Arc<T>>, b: &Option<Arc<T>>) -> bool {
            a.as_ref().map(Arc::as_ptr) == b.as_ref().map(Arc::as_ptr)
        }
        Arc::ptr_eq(&self.map, map) && self.look == MapPrep::look(skin) && same(&self.sample_lengths, &skin.sample_lengths) && same(&self.sample_names, &skin.sample_names)
    }
}

pub struct DrawableSlider {
    pub root: NodeId,
    samples: NodeId,
    input_manager: NodeId,
    shake: NodeId,
    tick_container: NodeId,
    repeat_container: NodeId,
    tail_container: NodeId,
    head_container: NodeId,
    overlay: NodeId,
    body: Body,
    ball: Ball,
    /// the Triangles skin's pieces (`DefaultSliderBody`, `DefaultFollowCircle`, `DefaultSliderBall`)
    triangles: bool,
    /// a file skin's pieces (`LegacySliderBody`, `LegacyFollowCircle`, `LegacySliderBall`, `LegacyReverseArrow`, ...)
    legacy: Option<Arc<LegacyFieldSkin>>,
    pub head: DrawableHitCircle,
    pub tail: Nested,
    pub repeats: Vec<Nested>,
    pub ticks: Vec<Nested>,
    circulars: Vec<NodeId>,
    accent: Color4,

    slider: Arc<Slider>,
    start_time: f64,
    end_time: f64,
    time_preempt: f64,
    time_fade_in: f64,
    scale: f32,
    combo_index: i32,
    index_in_combo: i32,
    hit_animations: bool,
    /// Hidden and Traceable
    vis: ObjectVisibility,
    state: ArmedState,
    pub result: Option<JResult>,
    abs_time: Option<f64>,
    timing: Timing,
    /// the layout's relative anchor position was set for the current size
    anchors_valid: bool,
    /// how often the body's path was rebuilt (see `path_rebuilds`)
    rebuilds: u64,
    /// the time of the previous `set_tracking`
    last_tracking_time: f64,
    /// when the last fade of the Triangles ball's box ends
    box_fade_end: f64,
    /// The completion the ball position/rotation were computed for (they are pure functions of it,
    /// so an unchanged completion — the whole approach phase — reuses them).
    ball_completion: Option<f64>,
    ball_pos: Vec2,
    ball_rot: Option<f32>,
    /// the slider dev overlay (osu-rs practice tool; `None` while the setting is off)
    dev: Option<super::slider_dev::SliderDev>,
}

impl DrawableSlider {
    /// lazer: `new DrawableSlider(slider)`, loaded and applied (`load`, `OnApply`, `LoadComplete`) at the current time of its clock.
    ///
    /// `recycled`: the drawable comes out of the pool of finished sliders (`DrawablePool<DrawableSlider>`). `ArgonSliderBall` is not a
    /// `DrawableHitObject` and `DrawableSliderBall` does not pass `ClearTransformsAfter` on, so the ball keeps what the last use left: it
    /// faded out at the old slider's end (alpha 0) and its icon sits at the end-of-slider scale, until the new slider's own
    /// `FadeInFromZero` at its start. PROVEN: oracle repeat_sliders.osu at 1700 ms has no `ArgonSliderBall` under the not yet started
    /// slider at 2282 (a reused drawable), while the not yet started sliders of the first use have it at alpha 1.
    #[allow(clippy::too_many_arguments)]
    pub fn add(tree: &mut Tree, parent: NodeId, obj: &HitObject, skin: &ArgonSkin, assets: &PlayfieldAssets, depth: f32, mesh_id: u64, recycled: bool, pool: &mut NestedPool, slider_dev: bool, prep: &SliderPrep) -> DrawableSlider {
        let HitObjectKind::Slider(_) = &obj.kind else { panic!("DrawableSlider is for sliders") };
        let slider: &Slider = &prep.slider;
        let centre = |tree: &mut Tree, n: NodeId| {
            tree.set_anchor(n, Anchor::CENTRE);
            tree.set_origin(n, Anchor::CENTRE);
        };
        let accent = skin.accent(obj.combo_index, obj.combo_index_with_offsets);
        let mut circulars = Vec::new();

        let root = tree.add_with_depth(parent, Kind::Container, depth);
        tree.set_type_name(root, "DrawableSlider");
        // lazer: DrawableHitObject.UpdateSubTreeMasking => false
        tree.set_skip_masking(root, true);
        tree.set_remove_completed_transforms(root, false);
        // DrawableHitObject.load: `Samples = new PausableSkinnableSound`; DrawableSlider.LoadSamples: the tail's samples
        let samples = add_samples(tree, root, &slider.tail_samples);
        // DrawableOsuHitObject.load
        tree.set_alpha(root, 0.0);

        // DrawableSlider.load
        let input_manager = tree.add(root, Kind::Container);
        tree.set_type_name(input_manager, "SliderInputManager");
        let shake = tree.add(root, Kind::Container);
        tree.set_type_name(shake, "ShakeContainer");
        // Body = SkinnableDrawable(SliderBody, confineMode: NoScaling) > ArgonSliderBody > DrawableSliderPath
        let body_skin = tree.add(shake, Kind::Container);
        tree.set_type_name(body_skin, "SkinnableDrawable");
        let body_node = tree.add(body_skin, Kind::Container);
        let triangles = skin.is_triangles();
        // a file skin's pieces (`OsuLegacySkinTransformer`); a skin without `hitcircle` provides none of them
        let legacy = skin.legacy.clone().filter(|_| skin.is_legacy());
        tree.set_type_name(body_node, if legacy.is_some() { "LegacySliderBody" } else if triangles { "DefaultSliderBody" } else { "ArgonSliderBody" });
        centre(tree, body_node);
        let path = tree.add(body_node, Kind::Path);
        tree.set_type_name(path, if legacy.is_some() { "LegacyDrawableSliderPath" } else if triangles { "DefaultDrawableSliderPath" } else { "DrawableSliderPath" });
        // `tailContainer.CreateProxy()`: lazer draws the tail here, under the ticks and repeats. The oracle dump leaves the proxy out
        // (it is not present), so this keeps the child index; linked to the tail container below.
        let tail_proxy = tree.add(shake, Kind::Container);
        let tick_container = tree.add(shake, Kind::Container);
        let repeat_container = tree.add(shake, Kind::Container);
        let tail_container = tree.add(shake, Kind::Container);
        tree.link_proxy(tail_proxy, tail_container);
        let head_container = tree.add(root, Kind::Container);
        let overlay = tree.add(root, Kind::Container);
        for c in [shake, tick_container, repeat_container, tail_container, head_container, overlay] {
            tree.set_relative_size_axes(c, Axes::BOTH);
        }

        // ball
        let ball_root = tree.add(root, Kind::Container);
        tree.set_type_name(ball_root, "DrawableSliderBall");
        tree.set_bypass_auto_size_axes(ball_root, Axes::BOTH);
        tree.set_always_present(ball_root, true);
        tree.set_alpha(ball_root, 0.0);
        tree.set_origin(ball_root, Anchor::CENTRE);
        tree.set_size(ball_root, OBJECT_DIMENSIONS);
        let follow_skin = tree.add(ball_root, Kind::Container);
        tree.set_type_name(follow_skin, "SkinnableDrawable");
        centre(tree, follow_skin);
        let animation_start = obj.start_time - obj.time_preempt;
        let (follow, follow_circle, follow_fill, lfollow) = if let Some(l) = legacy.as_ref() {
            // OsuLegacySkinTransformer: `SliderFollowCircle` is a `LegacyFollowCircle` around the skin's animation, or nothing
            match &l.follow_circle {
                Some(frames) => {
                    let lf = LegacyFollow::add(tree, follow_skin, frames, animation_start);
                    (lf.root, lf.root, lf.root, Some(lf))
                }
                None => {
                    let empty = tree.add(follow_skin, Kind::Container);
                    tree.set_type_name(empty, "EmptyDrawable");
                    centre(tree, empty);
                    (empty, empty, empty, None)
                }
            }
        } else {
        let follow = tree.add(follow_skin, Kind::Container);
        tree.set_type_name(follow, if triangles { "DefaultFollowCircle" } else { "ArgonFollowCircle" });
        centre(tree, follow);
        let follow_circle = add_circular_container(tree, follow, &mut circulars);
        // DefaultFollowCircle: border 5 orange; ArgonFollowCircle: border 4
        tree.set_border_thickness(follow_circle, if triangles { 5.0 } else { 4.0 });
        tree.set_blending(follow_circle, BlendingParameters::ADDITIVE);
        let follow_fill = tree.add(follow_circle, Kind::Box);
        tree.set_alpha(follow_fill, if triangles { 0.2 } else { 0.3 });
        if triangles {
            // DefaultFollowCircle: Color4.Orange (osuTK: 255, 165, 0)
            let orange = Color4::new(1.0, 165.0 / 255.0, 0.0, 1.0);
            tree.set_border_colour(follow_circle, ColourInfo::from_color4(orange));
            tree.set_colour(follow_fill, ColourInfo::from_color4(orange));
        }
        tree.set_relative_size_axes(follow_fill, Axes::BOTH);
        tree.set_relative_size_axes(follow_circle, Axes::BOTH);
        tree.set_relative_size_axes(follow, Axes::BOTH);
        (follow, follow_circle, follow_fill, None)
        };
        tree.set_relative_size_axes(follow_skin, Axes::BOTH);
        let ball_skin = tree.add(ball_root, Kind::Container);
        tree.set_type_name(ball_skin, "SkinnableDrawable");
        centre(tree, ball_skin);
        let mut lball = None;
        let (ball, ball_fill, icon) = if let Some(l) = legacy.as_ref() {
            // OsuLegacySkinTransformer: `SliderBall` is a `LegacySliderBall` when the skin has `sliderb` or `sliderb0`, else nothing
            match &l.slider_ball {
                Some(pics) => {
                    let b = LegacyBall::add(tree, ball_skin, pics, slider.velocity, animation_start);
                    let r = b.root;
                    lball = Some(b);
                    (r, r, r)
                }
                None => {
                    let empty = tree.add(ball_skin, Kind::Container);
                    tree.set_type_name(empty, "EmptyDrawable");
                    centre(tree, empty);
                    (empty, empty, empty)
                }
            }
        } else if triangles {
            // DefaultSliderBall (a CompositeDrawable) > CircularContainer (additive, border 10) > Box (additive, white, AlwaysPresent)
            let ball = tree.add(ball_skin, Kind::Container);
            tree.set_type_name(ball, "DefaultSliderBall");
            centre(tree, ball);
            tree.set_relative_size_axes(ball, Axes::BOTH);
            let circle = add_circular_container(tree, ball, &mut circulars);
            centre(tree, circle);
            tree.set_relative_size_axes(circle, Axes::BOTH);
            tree.set_blending(circle, BlendingParameters::ADDITIVE);
            tree.set_border_thickness(circle, 10.0);
            tree.set_border_colour(circle, ColourInfo::from_color4(Color4::WHITE));
            let fill = tree.add(circle, Kind::Box);
            tree.set_relative_size_axes(fill, Axes::BOTH);
            tree.set_blending(fill, BlendingParameters::ADDITIVE);
            tree.set_colour(fill, ColourInfo::from_color4(Color4::WHITE));
            tree.set_always_present(fill, true);
            tree.set_alpha(fill, 0.0);
            (ball, fill, circle)
        } else {
            let ball = add_circular_container(tree, ball_skin, &mut circulars);
            tree.set_type_name(ball, "ArgonSliderBall");
            centre(tree, ball);
            let ball_fill = tree.add(ball, Kind::Box);
            centre(tree, ball_fill);
            tree.set_relative_size_axes(ball_fill, Axes::BOTH);
            let icon = tree.add(ball, Kind::Sprite);
            tree.set_type_name(icon, "SpriteIcon");
            tree.set_sprite_icon(icon, true);
            tree.set_texture(icon, Some(assets.angle_right.clone()));
            tree.set_size(icon, v2(48.0, 48.0));
            tree.set_scale(icon, v2(0.6, 0.8));
            centre(tree, icon);
            tree.set_size(ball, v2(OUTER_GRADIENT_SIZE, OUTER_GRADIENT_SIZE));
            tree.set_border_thickness(ball, GRADIENT_THICKNESS);
            tree.set_border_colour(ball, ColourInfo::from_color4(Color4::WHITE));
            (ball, ball_fill, icon)
        };
        tree.set_relative_size_axes(ball_skin, Axes::BOTH);
        let sliding = add_samples(tree, root, &slider.sliding_samples);
        tree.set_type_name(sliding, "PausableSkinnableSound");

        // positions and scale of the object
        let stacked = obj.stacked_position();
        tree.set_position(root, v2(stacked.x, stacked.y));
        tree.set_scale(ball_root, v2(obj.scale, obj.scale));

        // the head, the nested objects, their lifetimes (AddNestedHitObject order: head, ticks and repeats and tail as in `nested`)
        let head_n = slider.nested.iter().position(|n| n.kind == NestedKind::Head).expect("a slider has a head");
        let head_init = CircleInit {
            kind: "SliderHeadCircle",
            type_name: "DrawableSliderHead",
            start_time: slider.nested[head_n].start_time,
            time_preempt: slider.nested[head_n].time_preempt,
            time_fade_in: slider.nested[head_n].time_fade_in,
            combo_index: obj.combo_index,
            combo_index_with_offsets: obj.combo_index_with_offsets,
            index_in_combo: obj.index_in_combo,
            windows: obj.hit_windows,
            position: None,
            scale: obj.scale,
            samples: slider.nested_samples(head_n),
            outer_fill: false,
        };
        let head = DrawableHitCircle::add_with(tree, head_container, &head_init, skin, 0.0);
        // the nested objects fade by the head's numbers; computed once here rather than searched per nested object
        let head_fade = HeadFade { start_time: slider.nested[head_n].start_time, time_preempt: slider.nested[head_n].time_preempt, time_fade_in: slider.nested[head_n].time_fade_in };
        let mut repeats = Vec::new();
        let mut ticks = Vec::new();
        let mut tail = None;
        for (i, n) in slider.nested.iter().enumerate() {
            let (container, d) = match n.kind {
                NestedKind::Head => continue,
                NestedKind::Tick => (tick_container, 0.0),
                NestedKind::Repeat => (repeat_container, 0.0),
                NestedKind::Tail => (tail_container, 0.0),
            };
            let length = prep.nested_lengths[i];
            let nd = Nested::add(tree, container, i, n, &prep.slider, length, obj.combo_index, obj.index_in_combo, obj.scale, obj.time_preempt, accent, skin.hit_animations, skin.snaking_in, assets, triangles, legacy.as_deref(), skin.vis, head_fade, d, pool);
            // `Position = HitObject.Position - DrawableSlider.HitObject.Position` (ticks)
            if n.kind == NestedKind::Tick {
                tree.set_position(nd.root, v2(n.position.x - obj.position.x, n.position.y - obj.position.y));
            }
            match n.kind {
                NestedKind::Tick => ticks.push(nd),
                NestedKind::Repeat => {
                    tree.set_position(nd.root, v2(n.position.x - obj.position.x, n.position.y - obj.position.y));
                    repeats.push(nd)
                }
                NestedKind::Tail => {
                    nd.update_circulars(tree);
                    tail = Some(nd)
                }
                NestedKind::Head => {}
            }
        }
        let tail = tail.expect("a slider has a tail");
        if legacy.is_some() {
            // LegacySliderHeadHitCircle and LegacyReverseArrow add proxies of their overlay layer / themselves to `OverlayElementContainer`
            // ("the overlay of the head is drawn over the other pieces"; the head's at `Depth = float.MinValue`)
            if let CirclePieceKind::Legacy(p) = &head.piece {
                let proxy = tree.add_with_depth(overlay, Kind::Container, f32::MIN);
                tree.link_proxy(proxy, p.overlay_layer);
            }
            for r in &repeats {
                if let Some(arrow) = r.reverse_arrow_node() {
                    let proxy = tree.add(overlay, Kind::Container);
                    tree.link_proxy(proxy, arrow);
                }
            }
        }

        let body = Body {
            skin_node: body_skin,
            body: body_node,
            path,
            full: Arc::from(Vec::<Vec2>::new()),
            prefix_bounds: Arc::from(Vec::<[f32; 4]>::new()),
            suffix_bounds: Arc::from(Vec::<[f32; 4]>::new()),
            path_radius: 0.0,
            slice: (Vec2::ZERO, 0, 0, Vec2::ZERO),
            snaked_position: Vec2::ZERO,
            path_offset: Vec2::ZERO,
            size: Vec2::ZERO,
            snaked_start: None,
            snaked_end: None,
            cached_start_pos: osu_core::Vec2::ZERO,
            cached_end_pos: osu_core::Vec2::ZERO,
            snaking_in: skin.snaking_in,
            snaking_out: skin.snaking_out,
        };
        let ball = Ball { root: ball_root, follow, follow_circle, follow_fill, ball_skin, ball, ball_fill, icon, tracking: false, lball, lfollow };

        let mut s = DrawableSlider {
            root,
            samples,
            input_manager,
            shake,
            tick_container,
            repeat_container,
            tail_container,
            head_container,
            overlay,
            body,
            ball,
            triangles,
            legacy: legacy.clone(),
            head,
            tail,
            repeats,
            ticks,
            circulars,
            accent,
            slider: Arc::clone(&prep.slider),
            start_time: obj.start_time,
            end_time: obj.end_time,
            time_preempt: obj.time_preempt,
            time_fade_in: obj.time_fade_in,
            scale: obj.scale,
            combo_index: obj.combo_index,
            index_in_combo: obj.index_in_combo,
            hit_animations: skin.hit_animations,
            vis: skin.vis,
            state: ArmedState::Idle,
            result: None,
            abs_time: None,
            timing: Timing { start_time: obj.start_time, time_preempt: obj.time_preempt, empty_windows: false, sample_length: 0.0 },
            anchors_valid: false,
            rebuilds: 0,
            last_tracking_time: f64::MIN,
            box_fade_end: f64::MIN,
            ball_completion: None,
            ball_pos: Vec2::ZERO,
            ball_rot: None,
            dev: None,
        };
        s.load_body(tree, mesh_id, &prep.geom);
        // AccentColour.BindValueChanged(.., true): the nested objects take the slider's colour (they already have it from the combo)
        s.apply_accent(tree);

        tree.set_lifetime(root, obj.start_time - obj.time_preempt, f64::MAX);
        tree.set_hit_object(root, Some(s.info()));
        // FollowCircle.load / LoadComplete: `tracking.BindValueChanged(.., true)` then `onHitObjectApplied` then the state callback
        s.follow_initial(tree);
        if recycled && legacy.is_some() {
            // LegacySliderBall is not a DrawableHitObject either: it keeps the `FadeOut` of the last use until the new slider's start
            tree.apply_op(s.ball.ball, Op::FadeTo { alpha: 0.0, duration: 0.0, easing: Easing::None });
        } else if recycled && triangles {
            // DefaultSliderBall is not a DrawableHitObject either: it keeps what the last use left, a fade out (and, after a hit, a scale of
            // 1.4) that the new slider's own start undoes. PROVEN: oracle repeat_sliders.osu at 3924 ms has no DefaultSliderBall under the
            // not yet started slider at 2282.
            // shortcut: the scale is 1.4 as after a hit; a recycled drawable of a missed slider would keep scale 1, when it matters
            // (the scale is not visible while the alpha is 0).
            tree.apply_op(s.ball.ball, Op::FadeTo { alpha: 0.0, duration: 0.0, easing: Easing::None });
            scale_to(tree, s.ball.ball, v2(1.4, 1.4), 0.0, Easing::None);
        } else if recycled {
            tree.set_alpha(s.ball.ball, 0.0);
            tree.set_scale(s.ball.icon, v2(0.6 * 0.9, 0.8 * 0.9));
        }
        s.update_state(tree, ArmedState::Idle, true);
        // PROVEN (oracle `player --skin argon`, repeat_sliders.osu at 101.9 ms, tail colour 0.98358): the tail's `applyDimToDrawableHitObject`
        // callback runs once more after the slider's own `UpdateInitialTransforms` applied the dim at `StartTime - TimePreempt`, at the
        // clock's current time, and replaces that application (a pass later than the slider's creation would not fit the numbers).
        // shortcut: which lazer call raises that second state update of the tail is not found; when it matters (a tail created in the
        // middle of its own state change) read DrawableSlider.OnApply / DrawableHitObject.Apply for it.
        s.tail.redim(tree);
        if slider_dev {
            s.set_dev(tree, true);
        }
        s
    }

    /// Turns the slider dev overlay (osu-rs practice tool) on or off for this slider.
    pub fn set_dev(&mut self, tree: &mut Tree, on: bool) {
        if on && self.dev.is_none() {
            let head_pos = self.slider.nested.iter().find(|n| n.kind == NestedKind::Head).expect("a slider has a head").position;
            let dev = super::slider_dev::SliderDev::add(tree, self.root, &self.slider, head_pos, f64::from(self.scale) * f64::from(crate::argon::pieces::OBJECT_RADIUS));
            if self.anchors_valid {
                let ds = self.body.size;
                let rel = v2(if ds.x == 0.0 { 0.0 } else { self.body.path_offset.x / ds.x }, if ds.y == 0.0 { 0.0 } else { self.body.path_offset.y / ds.y });
                for &n in dev.anchored() {
                    tree.set_relative_anchor_position(n, rel);
                }
            }
            self.dev = Some(dev);
        } else if !on && let Some(dev) = self.dev.take() {
            dev.remove(tree);
        }
    }

    /// The dev overlay's root node, if it is on (tests).
    pub fn dev_root(&self) -> Option<NodeId> {
        self.dev.as_ref().map(|d| d.root())
    }

    /// lazer: SnakingSliderBody.Refresh (the load part) with PlaySliderBody / ArgonSliderBody.LoadComplete.
    fn load_body(&mut self, tree: &mut Tree, mesh_id: u64, geom: &SliderGeom) {
        let b = &mut self.body;
        if let Some(l) = &self.legacy {
            // PlaySliderBody.load: `PathRadius = OBJECT_RADIUS * scale`; LegacySliderBody: the colours of `ColourAt` from the skin and the object
            tree.set_path_radius(b.path, OBJECT_DIMENSIONS.x / 2.0 * self.scale);
            Self::set_legacy_colours(tree, b.path, l, self.accent);
        } else if self.triangles {
            // PlaySliderBody.load: `PathRadius = OBJECT_RADIUS * scale`, `BorderColour = White`, the body takes the object's accent colour;
            // DefaultDrawableSliderPath.ColourAt: the border (BorderSize 1) up to BORDER_PORTION, inside it an alpha from 0.8 at the edge
            // to 0.3 at the centre (linear in the position): the renderer's gradient body (`set_path_gradient`, `body_alpha_at`).
            // shortcut: the 1D texture's anti-aliasing ramp (`aa_portion` 0.02 of the radius) and its texel steps are the renderer's own
            // one pixel of edge coverage, when pixels differ at the edge of a body.
            tree.set_path_radius(b.path, OBJECT_DIMENSIONS.x / 2.0 * self.scale);
            Self::set_triangles_colours(tree, b.path, self.accent);
        } else {
        // ArgonSliderBody.LoadComplete: `PathRadius = path_radius * scale`
        let path_radius = OUTER_GRADIENT_SIZE / 2.0;
        tree.set_path_radius(b.path, path_radius * self.scale);
        // border size: `intended_thickness / BORDER_PORTION`
        let intended_thickness = GRADIENT_THICKNESS / path_radius;
        let border_size = intended_thickness / BORDER_PORTION;
        let border_portion = border_size * BORDER_PORTION;
        let body_colour = darken(opacity(self.accent, 0.98), 4.0);
        tree.set_path_colours(b.path, self.accent, body_colour, border_portion);
        }

        // the whole curve and its bounds, prepared at map load (`SliderPrep`); creation only links them
        b.path_radius = tree.path(b.path).expect("path").path_radius;
        b.prefix_bounds = Arc::clone(&geom.prefix_bounds);
        b.suffix_bounds = Arc::clone(&geom.suffix_bounds);
        let bounds = geom.bounds;
        b.full = Arc::clone(&geom.full);
        tree.set_path_render(b.path, b.full.clone(), mesh_id);
        b.size = v2(bounds.w, bounds.h);
        tree.set_size(b.path, b.size);
        tree.set_size(b.body, b.size);
        tree.set_relative_size_axes(b.skin_node, Axes::BOTH);
        b.snaked_position = v2(-bounds.x, -bounds.y);
        b.path_offset = b.full[0] - v2(bounds.x, bounds.y);
        b.snaked_start = None;
        b.snaked_end = None;
        self.set_range(tree, 0.0, 0.0);
    }

    /// lazer: LegacySliderBody (`GetBorderColour`, `GetBodyAccentColour`) and LegacyDrawableSliderPath.ColourAt, see `crate::legacy::slider`.
    fn set_legacy_colours(tree: &mut Tree, path: NodeId, l: &LegacyFieldSkin, accent: Color4) {
        let (border, outer, inner, portion) = body_colours(l.config.slider_border, body_accent(l.config.slider_track_override, accent));
        tree.set_path_gradient(path, border, outer, inner, portion);
        // lazer: LegacyDrawableSliderPath.ColourAt: black from 0 to 0.25 alpha over `shadow_portion`
        tree.set_path_shadow(path, Some((crate::legacy::slider::SHADOW_PORTION, 0.25)));
    }

    /// lazer: SliderBody.DefaultDrawableSliderPath.ColourAt over the path's radius: the white border up to `BORDER_PORTION`, then the accent
    /// colour with an alpha that runs from `OPACITY_AT_EDGE` there to `OPACITY_AT_CENTRE` on the centre line (the renderer interpolates
    /// straight between the two ends, which is `body_alpha_at` between them).
    fn set_triangles_colours(tree: &mut Tree, path: NodeId, accent: Color4) {
        tree.set_path_gradient(path, Color4::WHITE, opacity(accent, body_alpha_at(BORDER_PORTION)), opacity(accent, body_alpha_at(1.0)), BORDER_PORTION);
    }

    /// lazer: SnakingSliderBody.setRange
    fn set_range(&mut self, tree: &mut Tree, mut p0: f64, mut p1: f64) {
        if p0 > p1 {
            std::mem::swap(&mut p0, &mut p1);
        }
        let b = &mut self.body;
        if b.snaked_start == Some(p0) && b.snaked_end == Some(p1) {
            return;
        }
        b.snaked_start = Some(p0);
        b.snaked_end = Some(p1);
        self.rebuilds += 1;
        b.cached_start_pos = self.slider.path.position_at(p0);
        b.cached_end_pos = self.slider.path.position_at(p1);
        let (s, range, e) = self.slider.path.progress_slice(p0, p1);
        let (start, end) = (v2(s.x, s.y), v2(e.x, e.y));
        let r = b.path_radius;
        let (mut x0, mut y0, mut x1, mut y1) = (0.0f32, 0.0f32, 0.0f32, 0.0f32);
        for v in [start, end] {
            (x0, y0, x1, y1) = (x0.min(v.x - r), y0.min(v.y - r), x1.max(v.x + r), y1.max(v.y + r));
        }
        if range.start < range.end {
            if range.start == 0 && !b.prefix_bounds.is_empty() {
                let pb = b.prefix_bounds[range.end - 1];
                (x0, y0, x1, y1) = (x0.min(pb[0]), y0.min(pb[1]), x1.max(pb[2]), y1.max(pb[3]));
            } else if range.end == b.full.len() && !b.suffix_bounds.is_empty() {
                let sb = b.suffix_bounds[range.start];
                (x0, y0, x1, y1) = (x0.min(sb[0]), y0.min(sb[1]), x1.max(sb[2]), y1.max(sb[3]));
            } else {
                for v in &b.full[range.clone()] {
                    (x0, y0, x1, y1) = (x0.min(v.x - r), y0.min(v.y - r), x1.max(v.x + r), y1.max(v.y + r));
                }
            }
        }
        let tl = osu_ui::RectF::new(x0, y0, x1 - x0, y1 - y0);
        b.slice = (start, range.start, range.end, end);
        tree.set_path_slice(b.path, start, range, end, tl);
        tree.set_path_range(b.path, p0 as f32, p1 as f32);
        // Path.Position = snakedPosition - Path.PositionInBoundingBox(Vector2.Zero)
        let pos = b.snaked_position - (v2(0.0, 0.0) - v2(tl.x, tl.y));
        tree.set_position(b.path, pos);
    }

    /// lazer: SnakingSliderBody.UpdateProgress
    fn update_body_progress(&mut self, tree: &mut Tree, completion_progress: f64, now: f64) {
        let s = &self.slider;
        let span = s.span_at(completion_progress);
        let span_progress = s.progress_at(completion_progress);
        let mut start = 0.0;
        let mut end = if self.body.snaking_in { ((now - (self.start_time - self.time_preempt)) / (self.time_preempt / 3.0)).clamp(0.0, 1.0) } else { 1.0 };
        if span >= s.span_count() - 1 {
            if span.min(s.span_count() - 1) % 2 == 1 {
                start = 0.0;
                end = if self.body.snaking_out { span_progress } else { 1.0 };
            } else if self.body.snaking_out {
                start = span_progress;
            } else {
                start = 0.0;
            }
        }
        self.set_range(tree, start, end);
    }

    fn apply_accent(&mut self, tree: &mut Tree) {
        let accent = self.accent;
        if let Some(l) = &self.legacy {
            // LegacySliderBody takes the accent colour (`AccentColour = GetBodyAccentColour`); LegacySliderBall tints with it when the skin allows
            Self::set_legacy_colours(tree, self.body.path, l, accent);
            if let (Some(b), true) = (&self.ball.lball, l.slider_ball.as_ref().is_some_and(|p| p.allow_tint)) {
                b.tint(tree, accent);
            }
            return;
        }
        if self.triangles {
            // the Triangles pieces do not take the accent colour (the body does: `AccentColour = GetBodyAccentColour`)
            Self::set_triangles_colours(tree, self.body.path, accent);
            return;
        }
        // ArgonSliderBall: fill gradient
        tree.set_colour(self.ball.ball_fill, gradient_vertical(accent, darken(accent, 0.5)));
        // ArgonFollowCircle
        tree.set_border_colour(self.ball.follow_circle, gradient_vertical(accent, darken(accent, 0.5)));
        tree.set_colour(self.ball.follow_fill, gradient_vertical(accent, darken(accent, 0.5)));
    }

    fn info(&self) -> HitObjectInfo {
        HitObjectInfo { kind: "Slider", start_time: self.start_time, combo_index: self.combo_index, index_in_combo: self.index_in_combo, state: self.state.name(), result: result_name(self.result) }
    }

    pub fn start_time(&self) -> f64 {
        self.start_time
    }

    /// `DrawableSlider.Tracking`
    pub fn tracking(&self) -> bool {
        self.ball.tracking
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

    // ---- FollowCircle ----

    /// FollowCircle.load (`tracking.BindValueChanged(.., true)`) and LoadComplete (`onHitObjectApplied`).
    fn follow_initial(&mut self, tree: &mut Tree) {
        let now = tree.time_of(self.ball.root);
        self.ball_tracking_changed(tree, false, true, now);
        self.on_tracking_changed(tree, false, now);
        // onHitObjectApplied: `this.ScaleTo(1f).FadeOut(); FinishTransforms(true)`
        scale_to(tree, self.ball.follow, v2(1.0, 1.0), 0.0, Easing::None);
        fade_out(tree, self.ball.follow, 0.0, Easing::None);
        tree.finish_transforms(self.ball.follow, None);
    }

    /// lazer: DefaultSliderBall.trackingChanged (the Triangles ball's box brightens while tracking).
    fn ball_tracking_changed(&mut self, tree: &mut Tree, tracking: bool, initial: bool, now: f64) {
        if self.triangles {
            // PROVEN (oracle `--skin triangles`): the first call (the box is loaded long before the slider is alive) is done by then
            let duration = if initial { 0.0 } else { 200.0 };
            let alpha = if tracking { 0.3 } else { 0.05 };
            if initial {
                let seq = tree.begin_absolute_sequence(self.ball.ball_fill, now, false);
                tree.apply_op(self.ball.ball_fill, Op::FadeTo { alpha, duration, easing: Easing::OutQuint });
                tree.end_absolute_sequence(seq);
            } else {
                // (a press that hits the head is seen in the frame before the slider's start time: the fade starts at the start time, as
                // the follow circle's does)
                // PROVEN (oracle `--skin triangles`, spinner_heavy.osu at 5100 ms: the head is hit early, `Tracking` flips true at 5032, false
                // at 5084; the box is at 0.173, the value of a fade down that starts from the alpha of the frame before, 5080): a fade down
                // that cuts a fade up starts from the box's alpha as of the frame before.
                // shortcut: a fade up that cuts a fade down (repeat_sliders.osu at 408 ms) matches the value at the frame's time instead (the
                // plain transform); which lazer rule gives both is not found, when it matters read `Transformable.AddTransform`.
                if !tracking && now < self.box_fade_end {
                    let from = tree.node(self.ball.ball_fill).alpha;
                    tree.clear_transforms_after(self.ball.ball_fill, f64::MIN, false, Some(Member::Alpha));
                    tree.set_alpha(self.ball.ball_fill, from);
                }
                self.box_fade_end = now + duration;
                let seq = tree.begin_absolute_sequence(self.ball.ball_fill, now, false);
                tree.apply_op(self.ball.ball_fill, Op::FadeTo { alpha, duration, easing: Easing::OutQuint });
                tree.end_absolute_sequence(seq);
            }
        }
    }

    /// The `tracking.BindValueChanged` callback of `FollowCircle`.
    fn on_tracking_changed(&mut self, tree: &mut Tree, tracking: bool, now: f64) {
        if self.is_judged() {
            return;
        }
        let seq = tree.begin_absolute_sequence(self.ball.follow, now.max(self.start_time), true);
        let f = self.ball.follow;
        if self.legacy.is_some() {
            // lazer: LegacyFollowCircle.OnSliderPress / OnSliderRelease (nothing)
            if tracking {
                let remaining = (self.hit_state_update_time() - now).max(0.0);
                // Note that the scale adjust here is 2 instead of DrawableSliderBall.FOLLOW_AREA to match legacy behaviour.
                let s = scale_to(tree, f, v2(1.0, 1.0), 0.0, Easing::None);
                tree.seq_append_op(s, Op::ScaleTo { scale: v2(2.0, 2.0), duration: remaining.min(180.0), easing: Easing::Out });
                tree.seq_append_op(s, Op::FadeTo { alpha: 0.0, duration: 0.0, easing: Easing::None });
                tree.seq_append_op(s, Op::FadeTo { alpha: 1.0, duration: remaining.min(60.0), easing: Easing::None });
            }
            tree.end_absolute_sequence(seq);
            return;
        }
        if tracking {
            // OnSliderPress
            const DURATION: f64 = 300.0;
            if tree.node(f).alpha.abs() <= 1e-3 {
                scale_to(tree, f, v2(1.0, 1.0), 0.0, Easing::None);
            }
            let s = scale_to(tree, f, v2(FOLLOW_AREA, FOLLOW_AREA), DURATION, Easing::OutQuint);
            tree.seq_append_op(s, Op::FadeIn { duration: DURATION, easing: Easing::OutQuint });
        } else {
            // OnSliderRelease
            const DURATION: f64 = 150.0;
            let s = scale_to(tree, f, v2(FOLLOW_AREA * 1.2, FOLLOW_AREA * 1.2), DURATION, Easing::OutQuint);
            tree.seq_append_op(s, Op::FadeTo { alpha: 0.0, duration: DURATION, easing: Easing::OutQuint });
        }
        tree.end_absolute_sequence(seq);
    }

    /// `LoadComplete` of the nested objects that came alive in this pass (see `Nested::load_complete`); before the tree's update.
    /// The `BeatSyncedContainer` update of the circle pieces: the head's (every skin's) and, for a file skin, the tail's and repeats'.
    pub fn update_beat(&mut self, tree: &mut Tree, src: &crate::main_menu::beat::BeatSource, time: f64) {
        self.head.piece.update_beat(tree, src, time);
        self.tail.update_beat(tree, src, time);
        for r in &mut self.repeats {
            r.update_beat(tree, src, time);
        }
    }

    pub fn load_complete_nested(&mut self, tree: &mut Tree) {
        // the file skin's pieces that work in the tree's update: LegacySliderBall.UpdateAfterChildren (undoes the rotation its parent had
        // at the end of the frame before: the slider's own `UpdateAfterChildren` turns it after the tree's update) and the animations
        if self.legacy.is_some() {
            let now = tree.time_of(self.root);
            if let Some(l) = &mut self.ball.lball {
                let applied = tree.node(self.ball.ball_skin).rotation;
                l.undo_rotation(tree, applied);
                l.anim.update(tree, now);
            }
            if let Some(a) = self.ball.lfollow.as_mut().and_then(|f| f.anim.as_mut()) {
                a.update(tree, now);
            }
        }
        let returning = tree.time_of(self.root) >= tree.node(self.root).lifetime_end;
        for n in std::iter::once(&mut self.tail).chain(&mut self.repeats).chain(&mut self.ticks) {
            if returning {
                n.prepare_return(tree);
            } else {
                n.load_complete(tree);
            }
        }
        if !returning && self.legacy.is_some() {
            let now = tree.time_of(self.root);
            for r in &mut self.repeats {
                r.update_legacy_arrow_early(tree, now);
            }
        }
    }

    /// lazer: DrawableSlider.Update: `Tracking.Value = SliderInputManager.Tracking`.
    /// Returns whether the tracking changed (the follow circle's transforms were rebuilt).
    pub fn set_tracking(&mut self, tree: &mut Tree, tracking: bool, now: f64) -> bool {
        // lazer: SliderInputManager.updateTracking: `Tracking = (!allJudged || Time.Current <= HitObject.EndTime) && ...`; the judge stops
        // updating a finished slider, so its last value is read as false after the end.
        // (the manager's value is the one of the frame before)
        let tracking = tracking && self.last_tracking_time <= self.end_time;
        self.last_tracking_time = now;
        if self.ball.tracking != tracking {
            self.ball.tracking = tracking;
            self.ball_tracking_changed(tree, tracking, false, now);
            self.on_tracking_changed(tree, tracking, now);
            return true;
        }
        false
    }

    /// Replays one prior `Tracking` change on a rebuilt drawable at its original map time: the
    /// follow circle's transforms start where straight playback started them (lazer: `FollowCircle`
    /// binding to `DrawableSlider.Tracking` with `BeginAbsoluteSequence(Math.Max(Time.Current, StartTime))`),
    /// so at the seek target they have the progress straight playback reached. The transforms are brought
    /// to `time` before the callback reads the current alpha/scale (a press checks alpha; a Triangles
    /// release reads the fade's alpha); the tree's later update evaluates them at the target.
    pub fn restore_tracking(&mut self, tree: &mut Tree, tracking: bool, time: f64) -> bool {
        // lazer: osu.Game.Rulesets.Osu/Skinning/FollowCircle.cs load (tracking.BindValueChanged with
        // BeginAbsoluteSequence(Math.Max(Time.Current, StartTime)))
        let now = tree.time_of(self.ball.follow);
        if time <= now {
            tree.apply_transforms_at(self.ball.follow, time, false);
            if self.triangles {
                tree.apply_transforms_at(self.ball.ball_fill, time, false);
            }
        }
        self.set_tracking(tree, tracking, time)
    }

    /// lazer: FollowCircle.updateStateTransforms, for the state change of `d` (a nested object, or the slider).
    fn follow_on_nested_state(&mut self, tree: &mut Tree, kind: NestedKind, hit_time: f64, state: ArmedState) {
        let f = self.ball.follow;
        if self.legacy.is_some() {
            return self.legacy_follow_on_nested_state(tree, kind, hit_time, state);
        }
        match state {
            ArmedState::Hit => match kind {
                NestedKind::Tail => {
                    // Use DrawableObject instead of local object because slider tail's HitStateUpdateTime is ~36ms before the actual
                    // slider end (aka slider tail leniency)
                    let t = self.hit_state_update_time();
                    let seq = tree.begin_absolute_sequence(f, t, true);
                    const DURATION: f64 = 300.0;
                    let s = scale_to(tree, f, v2(1.0, 1.0), DURATION, Easing::OutQuint);
                    tree.seq_append_op(s, Op::FadeOut { duration: DURATION / 2.0, easing: Easing::OutQuint });
                    tree.end_absolute_sequence(seq);
                }
                NestedKind::Tick | NestedKind::Repeat => {
                    let seq = tree.begin_absolute_sequence(f, hit_time, true);
                    // OnSliderTick
                    if tree.node(f).scale.x >= FOLLOW_AREA * 0.98 {
                        let s = scale_to(tree, f, v2(FOLLOW_AREA * 1.08, FOLLOW_AREA * 1.08), 40.0, Easing::OutQuint);
                        let s = tree.seq_then(s, 0.0);
                        tree.seq_append_op(s, Op::ScaleTo { scale: v2(FOLLOW_AREA, FOLLOW_AREA), duration: 200.0, easing: Easing::OutQuint });
                    }
                    tree.end_absolute_sequence(seq);
                }
                NestedKind::Head => {}
            },
            // OnSliderBreak: the Argon follow circle does nothing
            ArmedState::Miss | ArmedState::Idle => {}
        }
    }

    /// lazer: FollowCircle.updateStateTransforms with LegacyFollowCircle.OnSliderEnd / OnSliderTick / OnSliderBreak.
    fn legacy_follow_on_nested_state(&mut self, tree: &mut Tree, kind: NestedKind, hit_time: f64, state: ArmedState) {
        let f = self.ball.follow;
        match (state, kind) {
            (ArmedState::Hit, NestedKind::Tail) => {
                // Use DrawableObject instead of local object because slider tail's HitStateUpdateTime is ~36ms before the actual slider end
                let t = self.hit_state_update_time();
                let seq = tree.begin_absolute_sequence(f, t, true);
                // OnSliderEnd
                let s = scale_to(tree, f, v2(1.6, 1.6), 200.0, Easing::Out);
                tree.seq_append_op(s, Op::FadeOut { duration: 200.0, easing: Easing::In });
                tree.end_absolute_sequence(seq);
            }
            (ArmedState::Hit, NestedKind::Tick | NestedKind::Repeat) => {
                let seq = tree.begin_absolute_sequence(f, hit_time, true);
                // OnSliderTick
                if tree.node(f).scale.x >= 2.0 {
                    let s = scale_to(tree, f, v2(2.2, 2.2), 0.0, Easing::None);
                    tree.seq_append_op(s, Op::ScaleTo { scale: v2(2.0, 2.0), duration: 200.0, easing: Easing::None });
                }
                tree.end_absolute_sequence(seq);
            }
            (ArmedState::Miss, NestedKind::Tail | NestedKind::Tick | NestedKind::Repeat) => {
                // ok to use the nested object's HitStateUpdateTime: on stable the break animation plays right when the tail is missed
                let seq = tree.begin_absolute_sequence(f, hit_time, true);
                // OnSliderBreak
                let s = scale_to(tree, f, v2(4.0, 4.0), 100.0, Easing::None);
                tree.seq_append_op(s, Op::FadeTo { alpha: 0.0, duration: 100.0, easing: Easing::None });
                tree.end_absolute_sequence(seq);
            }
            _ => {}
        }
    }

    // ---- results ----

    /// lazer: ApplyResult of the nested object at `index` of `Slider::nested`.
    pub fn apply_nested_result(&mut self, tree: &mut Tree, index: usize, result: JResult, abs_time: f64) {
        let kind = self.slider.nested[index].kind;
        match kind {
            NestedKind::Head => {
                let r = match result {
                    JResult::Great => HitResult::Great,
                    JResult::Ok => HitResult::Ok,
                    JResult::Meh => HitResult::Meh,
                    JResult::Miss => HitResult::Miss,
                    // the Classic mod's NoSliderHeadAccuracy: the head is judged like a slider tick
                    JResult::LargeTickHit => HitResult::LargeTickHit,
                    JResult::LargeTickMiss => HitResult::LargeTickMiss,
                    other => panic!("a slider head with the result {}", other.name()),
                };
                self.head.apply_result(tree, r, abs_time);
                // the head's state change is also forwarded to the slider (`ApplyCustomUpdateState`): the follow circle ignores heads
            }
            NestedKind::Tail => {
                self.tail.apply_result(tree, result, abs_time);
                let (t, s) = (self.tail.hit_state_update_time(), self.tail.state);
                self.follow_on_nested_state(tree, NestedKind::Tail, t, s);
            }
            NestedKind::Repeat => {
                let i = self.repeats.iter().position(|r| r.index == index).expect("repeat");
                self.repeats[i].apply_result(tree, result, abs_time);
                let (t, s) = (self.repeats[i].hit_state_update_time(), self.repeats[i].state);
                self.follow_on_nested_state(tree, NestedKind::Repeat, t, s);
            }
            NestedKind::Tick => {
                let i = self.ticks.iter().position(|r| r.index == index).expect("tick");
                self.ticks[i].apply_result(tree, result, abs_time);
                let (t, s) = (self.ticks[i].hit_state_update_time(), self.ticks[i].state);
                self.follow_on_nested_state(tree, NestedKind::Tick, t, s);
            }
        }
    }

    /// lazer: ApplyResult of the slider itself.
    pub fn apply_result(&mut self, tree: &mut Tree, result: JResult, abs_time: f64) {
        assert!(self.result.is_none(), "Cannot apply result on a hitobject that already has a result.");
        self.result = Some(result);
        self.abs_time = Some(abs_time);
        let s = if result.is_hit() { ArmedState::Hit } else { ArmedState::Miss };
        self.update_state(tree, s, false);
    }

    fn update_state(&mut self, tree: &mut Tree, new_state: ArmedState, force: bool) {
        if self.state == new_state && !force {
            return;
        }
        let t = self.timing;
        let hit_time = self.hit_state_update_time();
        let root = self.root;
        run_update_state(tree, root, &t, hit_time, new_state, self);
    }

    // ---- per frame ----

    /// lazer: DrawableSlider.UpdateAfterChildren (and the parts of `Update` that move pieces). `elapsed` is
    /// `Clock.ElapsedFrameTime`.
    pub fn update_after_children(&mut self, tree: &mut Tree, now: f64, elapsed: f64) {
        // lazer: ArgonMainCirclePiece.cs FlashPiece.Update runs on each update
        // pass, including a replay input between draws.
        self.head.update_flash(tree);
        let completion = ((now - self.start_time) / self.slider.duration()).clamp(0.0, 1.0);
        // ArgonSliderBall.Update runs with its children, before this slider's UpdateAfterChildren turns the ball: the fill undoes the
        // rotation of the previous frame (PROVEN: oracle linear.osu at 7992 ms, ball fill 178.28 against a parent rotation of -173.98)
        if !self.triangles && self.legacy.is_none() {
            let applied = tree.node(self.ball.ball_skin).rotation;
            tree.set_rotation(self.ball.ball_fill, -applied);
        }
        // Ball.UpdateProgress (position and rotation are pure functions of the completion)
        if self.ball_completion != Some(completion) {
            self.ball_completion = Some(completion);
            let pos = self.slider.curve_position_at(completion);
            self.ball_pos = v2(pos.x, pos.y);
            let distance = self.slider.path.distance();
            let check = 0.1 / distance;
            let a = self.slider.curve_position_at((1.0 - check).min(completion));
            let b = self.slider.curve_position_at(1f64.min(completion + check));
            let diff = osu_core::Vec2::new(a.x - b.x, a.y - b.y);
            // diff.LengthFast < 0.01
            self.ball_rot = if (diff.x * diff.x + diff.y * diff.y).sqrt() >= 0.01 {
                Some(-90.0 + (-(diff.x as f64).atan2(diff.y as f64) * 180.0 / std::f64::consts::PI) as f32)
            } else {
                None
            };
        }
        tree.set_position(self.ball.root, self.ball_pos);
        if let Some(dev) = &self.dev {
            let radius = super::slider_dev::follow_radius(f64::from(self.scale) * f64::from(crate::argon::pieces::OBJECT_RADIUS), self.ball.tracking) as f32;
            dev.update(tree, self.ball_pos, radius);
        }
        if let Some(rot) = self.ball_rot {
            tree.set_rotation(self.ball.ball_skin, rot);
        }

        // SliderBody?.UpdateProgress(HeadCircle.IsHit ? completionProgress : 0)
        let p = if self.head.result().is_hit() { completion } else { 0.0 };
        self.update_body_progress(tree, p, now);

        let start_pos = self.body.cached_start_pos;
        let end_pos = self.body.cached_end_pos;
        let (c_start, lo, hi, c_end) = self.body.slice;
        let curve = (c_start, &self.body.full[lo..hi], c_end);
        for r in self.repeats.iter_mut() {
            r.update_snaking_position(tree, start_pos, end_pos, curve, now, elapsed);
        }

        // Size = SliderBody?.Size; OriginPosition = SliderBody?.PathOffset
        tree.set_size(self.root, self.body.size);
        tree.set_origin_position(self.root, self.body.path_offset);
        if !self.anchors_valid {
            let ds = self.body.size;
            let rel = v2(if ds.x == 0.0 { 0.0 } else { self.body.path_offset.x / ds.x }, if ds.y == 0.0 { 0.0 } else { self.body.path_offset.y / ds.y });
            tree.set_relative_anchor_position(self.head.root, rel);
            tree.set_relative_anchor_position(self.tail.root, rel);
            for r in &self.repeats {
                tree.set_relative_anchor_position(r.root, rel);
            }
            for t in &self.ticks {
                tree.set_relative_anchor_position(t.root, rel);
            }
            if let Some(dev) = &self.dev {
                for &n in dev.anchored() {
                    tree.set_relative_anchor_position(n, rel);
                }
            }
            tree.set_relative_anchor_position(self.ball.root, rel);
            self.anchors_valid = true;
        }
    }

    /// Number of times this slider's body path was rebuilt.
    pub fn path_rebuilds(&self) -> u64 {
        self.rebuilds
    }

    /// framework: CircularContainer.Update for every circular piece of the slider and its nested objects.
    pub fn update_circulars(&mut self, tree: &mut Tree) {
        update_circulars(tree, &self.circulars);
        self.head.update_circulars(tree);
        self.tail.update_circulars(tree);
        for r in &self.repeats {
            r.update_circulars(tree);
        }
        for t in &self.ticks {
            t.update_circulars(tree);
        }
        if let Some(dev) = &self.dev {
            dev.update_circulars(tree);
        }
    }

    /// lazer: DrawableSlider.Shake (`shakeContainer.Shake()`, `ShakeDuration = 30`). A slider head's `Shake` adds the head circle's own.
    pub fn shake(&mut self, tree: &mut Tree) {
        super::dho::shake(tree, self.shake, 30.0);
    }

    pub fn overlay(&self) -> NodeId {
        self.overlay
    }

    pub fn samples_node(&self) -> NodeId {
        self.samples
    }

    pub fn input_manager(&self) -> NodeId {
        self.input_manager
    }

    pub fn containers(&self) -> [NodeId; 5] {
        [self.shake, self.tick_container, self.repeat_container, self.tail_container, self.head_container]
    }

    pub fn accent(&self) -> Color4 {
        self.accent
    }

    pub fn time_fade_in(&self) -> f64 {
        self.time_fade_in
    }

    pub fn hit_animations(&self) -> bool {
        self.hit_animations
    }

}

impl StateHooks for DrawableSlider {
    fn clear(&mut self, tree: &mut Tree) {
        // clearExistingStateTransforms: the slider ball stops the propagation at itself (DrawableSliderBall.ApplyTransformsAt /
        // ClearTransformsAfter): every other child propagates as the default does.
        // A nested `DrawableHitObject` ignores the calls of its parent (`DrawableHitObject.ClearTransformsAfter` is empty).
        fn visit(tree: &mut Tree, n: NodeId, ball: NodeId, apply: bool) {
            if matches!(tree.node(n).type_name, Some("DrawableSliderHead" | "DrawableSliderTail" | "DrawableSliderRepeat" | "DrawableSliderTick")) {
                return;
            }
            if apply {
                tree.apply_transforms_at(n, f64::MIN, false);
            } else {
                tree.clear_transforms_after(n, f64::MIN, false, None);
            }
            if n == ball {
                return;
            }
            let count = tree.node(n).children.len();
            for i in 0..count {
                let c = tree.node(n).children[i];
                visit(tree, c, ball, apply);
            }
        }
        let (root, ball) = (self.root, self.ball.root);
        visit(tree, root, ball, true);
        visit(tree, root, ball, false);
    }

    fn initial(&mut self, tree: &mut Tree) {
        // DrawableHitObject / DrawableOsuHitObject: FadeInFromZero, then DimmablePieces { TailCircle, repeatContainer, Body }
        base_initial(tree, self.root);
        // the tail is a DHO: `applyDim` now, and again after each of its state updates (see `Nested::custom`)
        apply_dim(tree, self.tail.root, self.time_preempt);
        apply_dim(tree, self.repeat_container, self.time_preempt);
        apply_dim(tree, self.body.skin_node, self.time_preempt);
        // Body.FadeInFromZero(HitObject.TimeFadeIn)
        fade_in_from_zero(tree, self.body.skin_node, self.time_fade_in, Easing::None);
    }

    fn start(&mut self, tree: &mut Tree) {
        // Ball.FadeIn(); Ball.ScaleTo(HitObject.Scale)
        tree.apply_op(self.ball.root, Op::FadeIn { duration: 0.0, easing: Easing::None });
        scale_to(tree, self.ball.root, v2(self.scale, self.scale), 0.0, Easing::None);
        // ArgonSliderBall.updateStateTransforms (StateUpdateTime part), registered on the slider as `ApplyCustomUpdateState`
        self.ball_state_start(tree);
    }

    fn hit(&mut self, tree: &mut Tree, state: ArmedState) {
        const FADE_OUT_TIME: f64 = 240.0;
        if state == ArmedState::Hit && self.head.result().is_hit() && self.body.snaking_out {
            // short fade to allow for any body colour to smoothly disappear.
            fade_out(tree, self.body.skin_node, 40.0, Easing::None);
        }
        fade_out(tree, self.root, FADE_OUT_TIME, Easing::None);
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
        self.custom_ball(tree, hit_time, state);
        // the mods' `ApplyCustomUpdateState`
        self.vis.apply_slider(tree, self.root, self.body.skin_node, self.start_time, self.time_preempt, self.time_fade_in, self.end_time);
        if self.vis.traceable_body() {
            self.traceable_body(tree);
        }
    }
}

impl DrawableSlider {
    /// lazer: OsuModTraceable.applySliderState: `AccentColour = accent.Opacity(0)`, `BorderColour = accent`: only the outline shows.
    fn traceable_body(&mut self, tree: &mut Tree) {
        let accent = self.accent;
        if self.legacy.is_some() {
            // LegacyDrawableSliderPath.ColourAt with `AccentColour = accent.Opacity(0)` and `BorderColour = accent`
            tree.set_path_gradient(self.body.path, accent, opacity(accent, 0.0), opacity(accent, 0.0), crate::legacy::slider::BORDER_PORTION);
        } else if self.triangles {
            // DefaultDrawableSliderPath.ColourAt: the body's alpha is `... * AccentColour.A`
            tree.set_path_gradient(self.body.path, accent, opacity(accent, 0.0), opacity(accent, 0.0), BORDER_PORTION);
        } else {
            // ArgonSliderBody: the body is `AccentColour.Darken(4)`
            let border_portion = (GRADIENT_THICKNESS / (OUTER_GRADIENT_SIZE / 2.0) / BORDER_PORTION) * BORDER_PORTION;
            tree.set_path_colours(self.body.path, accent, opacity(darken(accent, 4.0), 0.0), border_portion);
        }
    }

    fn custom_ball(&mut self, tree: &mut Tree, hit_time: f64, state: ArmedState) {
        if self.legacy.is_some() {
            // LegacySliderBall.updateStateTransforms, the `HitStateUpdateTime` block: `this.FadeOut()`
            let seq = tree.begin_absolute_sequence(self.ball.ball, hit_time, true);
            fade_out(tree, self.ball.ball, 0.0, Easing::None);
            tree.end_absolute_sequence(seq);
            return;
        }
        if self.triangles {
            // DefaultSliderBall.updateStateTransforms, the `HitStateUpdateTime` block
            const FADE_DURATION: f64 = 450.0;
            let seq = tree.begin_absolute_sequence(self.ball.ball, hit_time, true);
            // intentionally pile on an extra FadeOut to make it happen much faster
            fade_out(tree, self.ball.ball, FADE_DURATION / 4.0, Easing::Out);
            if state == ArmedState::Hit {
                scale_to(tree, self.ball.ball, v2(1.4, 1.4), FADE_DURATION, Easing::Out);
            }
            tree.end_absolute_sequence(seq);
            return;
        }
        // ArgonSliderBall.updateStateTransforms, HitStateUpdateTime part
        let seq = tree.begin_absolute_sequence(self.ball.ball, hit_time, true);
        const DURATION: f64 = 200.0;
        const ICON_SCALE: f32 = 0.9;
        let default_icon = v2(0.6, 0.8);
        // intentionally pile on an extra FadeOut to make it happen much faster
        let s = fade_out(tree, self.ball.ball, DURATION / 4.0, Easing::OutQuint);
        let _ = s;
        scale_to(tree, self.ball.icon, v2(default_icon.x * ICON_SCALE, default_icon.y * ICON_SCALE), DURATION, Easing::OutQuint);
        tree.end_absolute_sequence(seq);
        let _ = (Member::Alpha, fade_colour as fn(&mut Tree, NodeId, ColourInfo, f64, Easing) -> osu_ui::SeqId);
    }
}

impl DrawableSlider {
    /// ArgonSliderBall.updateStateTransforms, the `StateUpdateTime` block.
    fn ball_state_start(&mut self, tree: &mut Tree) {
        if self.legacy.is_some() {
            // LegacySliderBall.updateStateTransforms, the `StateUpdateTime` block: `this.FadeIn()`
            tree.apply_op(self.ball.ball, Op::FadeIn { duration: 0.0, easing: Easing::None });
            return;
        }
        if self.triangles {
            // DefaultSliderBall.updateStateTransforms, the `StateUpdateTime` block: `this.FadeIn().ScaleTo(1f)`
            tree.apply_op(self.ball.ball, Op::FadeIn { duration: 0.0, easing: Easing::None });
            scale_to(tree, self.ball.ball, v2(1.0, 1.0), 0.0, Easing::None);
            return;
        }
        const DURATION: f64 = 200.0;
        let default_icon = v2(0.6, 0.8);
        fade_in_from_zero(tree, self.ball.ball, DURATION, Easing::OutQuint);
        let s = scale_to(tree, self.ball.icon, v2(0.0, 0.0), 0.0, Easing::None);
        let s = tree.seq_then(s, 0.0);
        tree.seq_append_op(s, Op::ScaleTo { scale: default_icon, duration: DURATION, easing: Easing::OutElasticHalf });
    }
}
