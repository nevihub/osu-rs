//! lazer's osu!standard playfield with the Argon skin, on `osu-ui`: the layers of `OsuPlayfield`, the hit objects (circle, slider,
//! spinner), follow points, judgements and the cursor, driven by the results of `osu-judge`.
//!
//! lazer: osu.Game.Rulesets.Osu/UI/OsuPlayfield.cs, osu.Game/Rulesets/UI/HitObjectContainer.cs,
//! osu.Game/Rulesets/Objects/Drawables/DrawableHitObject.cs.
//!
//! Time is the gameplay clock's: the caller moves the clock to the time of a pass (`Playfield::frame`), hands over what the judge
//! said at that time, and the playfield applies the results, creates the objects whose lifetime has begun, runs the tree's
//! transforms and the objects' `Update` / `UpdateAfterChildren` work.

pub mod blinds;
pub mod border;
pub mod capture;
pub mod cursor;
pub mod cursor_ripples;
pub mod cursor_trail;
pub mod dho;
pub mod flashlight;
pub mod follow_points;
pub mod judgement;
pub mod nested;
pub mod particles;
pub mod slider;
pub mod slider_dev;
pub mod spinner;

use crate::hit_object_order::HitObjectOrder;
use crate::argon::circle::HitResult as CircleResult;
use crate::argon::visibility::{ObjectVisibility, VisibilityMods};
use crate::argon::{ArgonSkin, DrawableHitCircle, Stage};
use osu_core::{HitObject, HitObjectKind, NestedKind as CoreNested, PlayableBeatmap};
use osu_judge::{HitResult as JResult, Judge, Judgement};
use osu_render::FontStore;
use osu_ui::{ClockId, NodeId, Texture, TextureStore, Tree};
use cursor::Cursor;
use follow_points::FollowPointRenderer;
use judgement::{Judged, Judgements};
use slider::{DrawableSlider, MapPrep};
use spinner::DrawableSpinner;
use std::path::Path;
use std::sync::Arc;

/// One prior slider `Tracking` change to restore on a playfield rebuilt by a replay seek: the change
/// `DrawableSlider.Tracking` made at `time` (lazer: `FollowCircle`'s `tracking.BindValueChanged` at
/// `Math.Max(Time.Current, StartTime)`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TrackingRestore {
    /// The slider's index in the beatmap.
    pub index: usize,
    /// `DrawableSlider.Tracking.Value` after the change.
    pub tracking: bool,
    /// Map time of the change.
    pub time: f64,
}

/// A spinner update between two drawn frames. The body sees the tracker's
/// previous rotation, so a single update with a larger elapsed time will not do.
#[derive(Clone, Debug)]
pub struct SpinnerStep {
    /// The spinner's index in the beatmap.
    pub index: usize,
    /// Time and elapsed time of the judge pass, in map milliseconds.
    pub time: f64,
    /// The length of this pass.
    pub elapsed: f64,
    /// Position for the Default skin's round trip through screen coordinates.
    pub cursor: osu_core::Vec2,
    /// Rotation and progress just after this pass.
    pub view: osu_judge::SpinnerView,
    /// On a replay seek, restore the state just after this pass instead of advancing.
    pub restore: Option<Box<SpinnerRestore>>,
}

/// Persisted motion of a live spinner, without transient tick or bonus effects.
#[derive(Clone, Debug)]
pub struct SpinnerRestore {
    /// Damped tracker rotation in degrees.
    pub disc: f32,
    /// Rate samples immediately before the seek target.
    pub spm: crate::spm::SpmCalculator,
    /// The first pass the spinner turned.
    pub time_started: Option<f64>,
    /// The first pass at full progress.
    pub time_completed: Option<f64>,
}

/// The pictures the playfield needs beyond the hit circle's: FontAwesome glyphs (`SpriteIcon`s) and lazer's resource textures.
pub struct PlayfieldAssets {
    /// `FontAwesome.Solid.AngleRight` (the slider ball's icon)
    pub angle_right: Texture,
    /// `FontAwesome.Solid.AngleDoubleRight` (the reverse arrow)
    pub angle_double_right: Texture,
    /// `Gameplay/osu/repeat-edge-piece`
    pub repeat_edge_piece: Texture,
    /// `FontAwesome.Solid.ChevronRight` (the Argon follow point)
    pub chevron_right: Texture,
    /// `Cursor/cursortrail` (`ArgonCursorTrail` and `DefaultCursorTrail`)
    pub cursor_trail: Texture,
}

impl PlayfieldAssets {
    /// `framework_fonts`: `reference/upstream/osu-framework/osu.Framework/Resources/Fonts/FontAwesome5` (read only).
    pub fn load(textures: &mut TextureStore, framework_fonts: &Path) -> Result<PlayfieldAssets, String> {
        let bin = std::fs::read(framework_fonts.join("FontAwesome-Solid.fnt")).map_err(|e| format!("FontAwesome-Solid.fnt: {e}"))?;
        let mut pages = Vec::new();
        for p in 0..9 {
            match std::fs::read(framework_fonts.join(format!("FontAwesome-Solid_{p}.png"))) {
                Ok(b) => pages.push(b),
                Err(_) => break,
            }
        }
        let refs: Vec<&[u8]> = pages.iter().map(Vec::as_slice).collect();
        let mut store = FontStore::new(100.0);
        store.add_font("Fonts/FontAwesome5/FontAwesome-Solid", &bin, &refs).map_err(|e| e.to_string())?;
        let mut glyph = |name: &str, ch: char| -> Result<Texture, String> {
            let g = store.get("FontAwesome-Solid", ch).ok_or_else(|| format!("FontAwesome-Solid has no glyph {ch:?}"))?;
            let image = g.texture.ok_or_else(|| format!("glyph {ch:?} has no pixels"))?;
            // the glyph bitmap's size in pixels (`Texture.Width`): the store's scale is 1 / 100
            Ok(Texture::from_image(name, "fonts", image, (g.width * 100.0).round() as u32, (g.height * 100.0).round() as u32, 100.0))
        };
        Ok(PlayfieldAssets {
            angle_right: glyph("FontAwesome-Solid/angle-right", '\u{f105}')?,
            angle_double_right: glyph("FontAwesome-Solid/angle-double-right", '\u{f101}')?,
            chevron_right: glyph("FontAwesome-Solid/chevron-right", osu_ui::icons::fa::CHEVRON_RIGHT)?,
            repeat_edge_piece: textures.get("Gameplay/osu/repeat-edge-piece").ok_or("Gameplay/osu/repeat-edge-piece missing in .assets/lazer")?,
            cursor_trail: textures.get("Cursor/cursortrail").ok_or("Cursor/cursortrail missing in .assets/lazer")?,
        })
    }
}

enum Slot {
    /// Not created yet (before `StartTime - TimePreempt`).
    Pending,
    Circle(Box<DrawableHitCircle>),
    Slider(Box<DrawableSlider>),
    Spinner(Box<DrawableSpinner>),
    /// Created and gone (its lifetime ended and the tree removed it).
    Dead,
}

/// The playfield: layers, objects and the per-frame work.
pub struct Playfield {
    pub stage: Stage,
    border: border::PlayfieldBorder,
    follow_points: FollowPointRenderer,
    skin: ArgonSkin,
    assets: PlayfieldAssets,
    clock: ClockId,
    map: Arc<PlayableBeatmap>,
    slots: Vec<Slot>,
    /// The indices of the objects not created yet, by the time their drawable is due (`start_time - time_preempt`, then index); the
    /// first `pending_next` are created. An object that is never due (the host left it out) is last.
    pending: Arc<Vec<usize>>,
    pending_next: usize,
    /// The indices of the objects with a drawable (created, not gone), ascending: the per-frame loops visit these and not every object
    /// of a map of thousands.
    live: Vec<usize>,
    order: HitObjectOrder,
    time: f64,
    last_time: f64,
    /// the tracking each slider saw in the pass before (`SliderInputManager` updates after the slider's own `Update`)
    seen_tracking: Vec<bool>,
    /// `Player.IsBreakTime`, set by the host each frame (`set_break_time`)
    break_time: bool,
    approach_order: ApproachOrder,
    /// lazer: the pools of the slider's tail, repeat and tick drawables
    nested_pool: nested::NestedPool,
    /// lazer: `DrawablePool<DrawableSpinner>`: finished spinners (detached, back to what a new one is) with the proxy of each; the next
    /// spinner created takes one
    spinner_pool: Vec<(Box<DrawableSpinner>, NodeId)>,
    /// spinners come from `spinner_pool` (default); off, each is built new and removed when it ends (what the tests compare with)
    pool_spinners: bool,
    /// spinners that came out of the pool, and spinners built new for it
    spinner_reuses: u64,
    spinner_builds: u64,
    /// the number of the current pass, and the pass each object was created in
    pass: u64,
    born: Vec<u64>,
    /// the last pass in which an object was created or removed
    structure_pass: u64,
    /// path rebuilds of sliders that are gone
    dead_rebuilds: u64,
    /// each object's `ProxyDrawable` in the approach circle or spinner layer (lazer: `OsuPlayfield.onDrawableHitObjectLoaded`)
    proxies: Vec<Option<NodeId>>,
    /// the judgements on screen (lazer: `OsuPlayfield.judgementLayer` and `judgementAboveHitObjectLayer`)
    judgements: Judgements,
    /// lazer: `Playfield.DisplayJudgements` (default true; Bubbles turns it off)
    pub display_judgements: bool,
    /// results raised in this pass whose judgement is added when the pass's hit objects are done (`OsuPlayfield.onNewResult` runs in
    /// their update, after the judgement layer's)
    queued: Vec<Judged>,
    cursor: Cursor,
    /// the cursor trail's own clock (ms), when the host has one (lazer's trail runs on a stopwatch, not the gameplay clock); else the gameplay clock
    trail_clock: Option<f64>,
    /// the renderer's slider mesh ids of this playfield's sliders are `mesh_id_base + index + 1` (see [`slider_mesh_id`])
    mesh_id_base: u64,
    /// lazer: `ModWithVisibilityAdjustment.FirstObject` (the first object that is not a spinner), when a visibility mod is on
    first_adjustable: Option<usize>,
    /// lazer: `FailAnimationContainer`'s drop of the hit objects, once the play has failed
    fail: Option<FailDrop>,
    /// `GameplayClockContainer`'s `IBeatSyncProvider`: the map's control points (the clock fields are set every frame)
    beat_source: crate::main_menu::beat::BeatSource,
    /// osu-rs practice tool: the slider dev overlay (off by default; nothing is built or drawn while off)
    slider_dev: bool,
    /// the map's prepared sliders and sample names (built at map load so creating a drawable during play only links them)
    prep: Arc<MapPrep>,
}

/// What `FailAnimationContainer.applyToPlayfield` keeps: the gameplay time of the fail and, per object, what it was given.
struct FailDrop {
    fail_time: f64,
    /// Per object index: the random rotation, the position and the scale it had when the drop was first applied.
    applied: Vec<Option<(f32, osu_ui::Vec2, osu_ui::Vec2)>>,
}

/// lazer: `FailAnimationContainer.duration`.
pub const FAIL_DURATION: f64 = 2500.0;

/// The renderer's mesh id (before the window layout is mixed in, see [`renderer_mesh_id`]) of the body of the slider `index`, for a
/// playfield made with `mesh_id_base`. Ids of different maps (or of a map built again with other difficulty settings) never meet as
/// long as the bases are `mesh_id_span` apart.
pub fn slider_mesh_id(mesh_id_base: u64, index: usize) -> u64 {
    mesh_id_base + index as u64 + 1
}

/// How many ids a playfield of `objects` objects uses from its base: the next base is at least this far on.
pub fn mesh_id_span(objects: usize) -> u64 {
    objects as u64 + 1
}

/// The id the renderer holds the mesh under for the window `layout`: `osu-ui`'s emit mixes the layout into the id (one mesh per
/// slider and layout, as the mesh is in window-independent playfield pixels but was made from the node's matrix).
pub fn renderer_mesh_id(raw: u64, layout: &osu_render::Layout) -> u64 {
    // must stay equal to `SceneSink::path` in osu-ui's emit (the test `slider_mesh_jobs_are_what_the_first_draw_makes` checks it)
    raw ^ (u64::from(layout.scale.to_bits()) << 32) ^ u64::from(layout.offset[0].to_bits()) ^ (u64::from(layout.offset[1].to_bits()) << 16)
}

/// One slider body to tessellate ahead of the play: the renderer's mesh id (before the layout, see [`renderer_mesh_id`]) and the
/// polyline in playfield pixels, which is what `osu-ui`'s emit hands the renderer at the first draw.
pub type MeshJob = (u64, Vec<[f32; 2]>);

/// The mesh jobs of the sliders of `objects`, in map order, for a playfield made with `mesh_id_base`. They are pure data, so worker
/// threads can tessellate them while the play loads (`osu_render::tessellate_slider`).
///
/// lazer: `DrawableSliderPath` draws the calculated path from the head's stacked position (`DrawableSlider` is placed at it).
pub fn slider_mesh_jobs(objects: &[HitObject], mesh_id_base: u64) -> Vec<MeshJob> {
    objects
        .iter()
        .enumerate()
        .filter_map(|(i, o)| {
            let HitObjectKind::Slider(s) = &o.kind else { return None };
            let at = o.stacked_position();
            let points: Vec<[f32; 2]> = s.path.calculated_path().iter().map(|p| [at.x + p.x, at.y + p.y]).collect();
            (!points.is_empty()).then(|| (slider_mesh_id(mesh_id_base, i), points))
        })
        .collect()
}

// lazer: OsuPlayfield.onDrawableHitObjectLoaded creates one proxy at first
// load. DrawablePool.Get/Return reuses each type in stack order. Keep that
// original draw order when a recycled object's tree nodes are rebuilt.
#[derive(Default)]
struct ApproachOrder {
    next: f32,
    circle: Vec<f32>,
    slider: Vec<f32>,
}

impl ApproachOrder {
    fn add(&mut self, tree: &mut Tree, parent: NodeId, original: NodeId, slider: bool) -> NodeId {
        let pool = if slider { &mut self.slider } else { &mut self.circle };
        let depth = pool.pop().unwrap_or_else(|| {
            self.next -= 1.0;
            self.next
        });
        let proxy = tree.add_with_depth(parent, osu_ui::Kind::Container, depth);
        tree.link_proxy(proxy, original);
        proxy
    }
}

impl Playfield {
    /// `mesh_id_base`: the first of the renderer mesh ids of this playfield's slider bodies (`slider_mesh_id`); give each map its own
    /// range so a map's meshes are never taken for another's.
    pub fn new(tree: &mut Tree, parent: NodeId, clock: ClockId, map: Arc<PlayableBeatmap>, skin: ArgonSkin, assets: PlayfieldAssets, mesh_id_base: u64) -> Playfield {
        Playfield::with_prep(tree, parent, clock, map, skin, assets, mesh_id_base, None)
    }

    /// `prep`: the [`Playfield::prep`] of the playfield this one replaces, used when it fits this map and skin.
    #[allow(clippy::too_many_arguments)]
    pub fn with_prep(tree: &mut Tree, parent: NodeId, clock: ClockId, map: Arc<PlayableBeatmap>, mut skin: ArgonSkin, assets: PlayfieldAssets, mesh_id_base: u64, prep: Option<Arc<MapPrep>>) -> Playfield {
        // the map's own `[Colours]` (`LegacyBeatmapSkin.Configuration.ComboColours`), as `Color4(byte, byte, byte, 255)`
        skin.map_combo_colours = map.combo_colours.iter().map(|c| crate::argon::colour::color4_bytes(c[0], c[1], c[2], 255)).collect();
        // The playfield's texts (combo numbers, judgements, spinner counters) lay out on their first alive pass during
        // play, and the first glyph lookup of a font reads and decodes its pages then: measured as a multi-ms
        // `tree.update` spike on the gameplay thread at the first hit object. Warm the glyphs those fonts need here,
        // at load (a font the store does not have is skipped by the lookup itself).
        if let Some(fonts) = tree.fonts_mut() {
            for name in ["Torus-Bold", "Torus-SemiBold", "Venera-Bold", "Venera-Black"] {
                for ch in '0'..='9' {
                    let _ = fonts.get(name, ch);
                }
                for ch in 'a'..='z' {
                    let _ = fonts.get(name, ch);
                }
                for ch in 'A'..='Z' {
                    let _ = fonts.get(name, ch);
                }
            }
        }
        let objects = &map.objects;
        // Each slider's immutable data, prepared now so creating its drawable during play only links it.
        let prep = prep.filter(|p| p.fits(&map, &skin)).unwrap_or_else(|| Arc::new(MapPrep::new(Arc::clone(&map), &skin)));
        let stage = Stage::new(tree, parent);
        let follow_points = FollowPointRenderer::with_prep(tree, stage.follow_points, assets.chevron_right.clone(),
            // a file skin without a follow point shows `SkinnableDrawable`'s default (the same piece as the Triangles skin's)
            skin.is_triangles() || skin.legacy.as_deref().is_some_and(|l| l.follow_point.is_none()),
            skin.legacy.as_deref().and_then(|l| l.follow_point.clone()),
            &prep.follow_points,
        );
        let slots = (0..objects.len()).map(|_| Slot::Pending).collect();
        let pending = Arc::clone(&prep.pending);
        // OsuPlayfield: the cursor container is added after the layers (`Playfield.Cursor`), in front of them
        let cursor = Cursor::add(tree, stage.playfield, skin.is_triangles(), assets.cursor_trail.clone(), skin.legacy.as_deref());
        let len = objects.len();
        let border = border::PlayfieldBorder::add(tree, stage.border_container, map.difficulty.cs);
        // lazer: `BeatSyncedContainer`'s source in gameplay is the `GameplayClockContainer` (its clock runs, its control points are the map's)
        let beat_source = {
            use crate::main_menu::beat::{BeatSource, EffectPoint, TimingPoint};
            let cp = &map.control_points;
            BeatSource {
                clock_running: true,
                timing_points: Some(cp.timing_points().iter().enumerate().map(|(i, t)| TimingPoint { id: i as u32 + 1, time: t.time, beat_length: t.beat_length, numerator: t.time_signature, omit_first_bar_line: t.omit_first_bar_line }).collect()),
                effect_points: Some(cp.effect_points().iter().map(|e| EffectPoint { time: e.time, kiai: e.kiai }).collect()),
                ..BeatSource::default()
            }
        };
        let stage_container = stage.hit_object_container;
        Playfield { stage, border, follow_points, skin, assets, clock, map, slots, pending, pending_next: 0, live: Vec::new(), order: HitObjectOrder::new(stage_container), time: f64::MIN, last_time: f64::MIN, seen_tracking: vec![false; len], break_time: false, approach_order: ApproachOrder::default(), nested_pool: Default::default(), spinner_pool: Vec::new(), pool_spinners: true, spinner_reuses: 0, spinner_builds: 0, pass: 0, born: vec![u64::MAX; len], structure_pass: 0, dead_rebuilds: 0, proxies: vec![None; len], judgements: Judgements::default(), display_judgements: true, queued: Vec::new(), cursor, trail_clock: None, mesh_id_base, first_adjustable: None, fail: None, beat_source, slider_dev: false, prep }
    }

    /// What this playfield prepared for its map, for the one that replaces it ([`Playfield::with_prep`]).
    pub fn prep(&self) -> &Arc<MapPrep> {
        &self.prep
    }

    /// Disposes detached pooled subtrees owned by this playfield. Call before removing the playfield's host node if `tree` stays alive.
    pub fn dispose_pools(&mut self, tree: &mut Tree) {
        self.judgements.dispose_pools(tree);
        for (s, proxy) in self.spinner_pool.drain(..) {
            tree.dispose(proxy);
            tree.dispose(s.root);
        }
    }

    /// Leaves out any object whose index has `excluded[i] == true` (e.g. skipped or already judged before a seek)
    /// without cloning the beatmap. Call before the first `create_due`.
    pub fn exclude(&mut self, excluded: &[bool]) {
        if excluded.is_empty() {
            return;
        }
        self.follow_points.exclude(excluded);
        Arc::make_mut(&mut self.pending).retain(|&i| !excluded.get(i).copied().unwrap_or(false));
        self.pending_next = 0;
    }

    /// Rescales the playfield in place after a window resize without discarding any live drawables or hit animations.
    pub fn resize(&mut self, tree: &mut Tree) {
        self.stage.resize(tree);
    }

    /// lazer: Player.cs rulesetSkinProvider.BeatmapColours. Newly spawned objects
    /// use the updated palette without rebuilding the judge or changing the song clock.
    pub fn set_map_colours(&mut self, enabled: bool, normalisation: f32) {
        self.skin.use_map_colours = enabled;
        self.skin.combo_colour_normalisation = normalisation;
    }

    /// Turns Hidden and Traceable on or off for the objects made from now on (call it before the first `create_due`).
    ///
    /// lazer: `OsuModHidden` / `OsuModTraceable` (`ApplyToDrawableHitObject`), `ModWithVisibilityAdjustment.ApplyToBeatmap` (the first
    /// object that is not a spinner gets the increased visibility state when `OsuSetting.IncreaseFirstObjectVisibility` is on).
    pub fn set_visibility(&mut self, mods: VisibilityMods) {
        self.skin.vis = ObjectVisibility { mods, increased: false, classic_early_fade: false, beat_length: 0.0 };
        self.first_adjustable = if mods.active() {
            self.map.objects.iter().position(|o| !matches!(o.kind, HitObjectKind::Spinner(_)))
        } else if mods.target_practice {
            // `ModWithVisibilityAdjustment.IsFirstAdjustableObject` is true for every object: the first one
            (!self.map.objects.is_empty()).then_some(0)
        } else {
            None
        };
    }

    /// `OsuRulesetSetting.PlayfieldBorderStyle` (checked every frame; the same style does nothing).
    pub fn set_border_style(&mut self, tree: &mut Tree, style: border::PlayfieldBorderStyle) {
        self.border.set_style(tree, style);
    }

    /// The cursor's node (`OsuCursorContainer`), for a host that draws it over other layers (see [`flashlight::add_node`]).
    pub fn cursor_node(&self) -> NodeId {
        self.cursor.root
    }

    /// The `OsuPlayfield` node: the playfield-coordinate parent lazer's `PlayfieldAdjustmentContainer` children sit in (the replay analysis overlay).
    pub fn playfield_node(&self) -> NodeId {
        self.stage.playfield
    }

    /// lazer: OsuResumeOverlay.cs OsuResumeOverlay.PopIn / PopOut: the gameplay cursor node's alpha.
    pub fn set_cursor_visible(&self, tree: &mut Tree, visible: bool) {
        tree.set_alpha(self.cursor.cursor, if visible { 1.0 } else { 0.0 });
    }

    /// lazer: DrawableOsuRuleset.cs `cursorHideEnabled.BindValueChanged(enabled => Playfield.Cursor.FadeTo(enabled ? 0 : 1), true)`:
    /// the whole `OsuCursorContainer` (cursor, trail and ripples) fades; framework's `FadeTo` there takes no duration, so its
    /// default 0 applies: the switch is instant, which the alpha set below is.
    pub fn set_cursor_faded(&self, tree: &mut Tree, faded: bool) {
        tree.set_alpha(self.cursor.root, if faded { 0.0 } else { 1.0 });
    }

    /// The gameplay cursor's scale, `OsuCursor.CalculateCursorScale`: see [`Playfield::cursor_scale_for`].
    pub fn set_cursor_size(&mut self, tree: &mut Tree, user: f32, auto: bool, circle_size: f32) {
        self.cursor.set_scale(tree, Self::cursor_scale_for(user, auto, circle_size), user);
    }

    /// lazer: OsuCursor.CalculateCursorScale: `GameplayCursorSize * ModScaleAdjust` (1), times `GetScaleForCircleSize(CS)` when
    /// `AutoCursorSize` is on and a beatmap is there. `GetScaleForCircleSize` is `1.8 * CalculateScaleFromCircleSize(cs)` (no fudge).
    pub fn cursor_scale_for(user: f32, auto: bool, circle_size: f32) -> f32 {
        let scale = user * 1.0;
        if auto { scale * (1.8 * osu_core::calculate_scale_from_circle_size(circle_size, false)) } else { scale }
    }

    /// A press Alternate or Single Tap blocked: the cursor flashes red and fades back to white over a second.
    // lazer: InputBlockingMod.checkCorrectAction `ruleset.Cursor.FlashColour(Colour4.Red, flash_duration (1000), Easing.OutQuint)`
    pub fn flash_cursor(&mut self, tree: &mut Tree) {
        use osu_ui::{ColourInfo, Easing, Op};
        tree.apply_op(self.cursor.root, Op::FlashColour { colour: ColourInfo::from_color4(osu_ui::Color4::new(1.0, 0.0, 0.0, 1.0)), duration: 1000.0, easing: Easing::OutQuint });
    }

    /// The sliders that are on the playfield (created, not gone), later objects first: what `OsuFlashlight.OnSliderUpdate` sees. Fills `out`.
    pub fn live_sliders(&self, out: &mut Vec<flashlight::LiveSlider>) {
        out.clear();
        for &i in self.live.iter().rev() {
            if let Slot::Slider(s) = &self.slots[i] {
                out.push(flashlight::LiveSlider { index: i, start_time: self.map.objects[i].start_time, tracking: s.tracking() });
            }
        }
    }

    /// The window pixels of one osu! pixel of the playfield (`OsuPlayfieldAdjustmentContainer`: 80 % of the window, 4:3, fit).
    pub fn pixels_per_osu_pixel(window: [f32; 2]) -> f32 {
        0.8 * (window[0] / 512.0).min(window[1] / 384.0)
    }

    /// The window position of a point of the playfield (osu! pixels). The playfield sits 8 scaled pixels below the centre (`ScalingContainer`).
    pub fn to_window(window: [f32; 2], x: f32, y: f32) -> [f32; 2] {
        let s = Self::pixels_per_osu_pixel(window);
        [window[0] / 2.0 + (x - 256.0) * s, window[1] / 2.0 + (y - 192.0) * s + 8.0 * s]
    }

    /// `Player.IsBreakTime` at this frame's time: the legacy cursor's break particles spew while it is true.
    pub fn set_break_time(&mut self, in_break: bool) {
        self.break_time = in_break;
        // the break tracker's bindable changes before the frame's input arrives: the spewer's `Active` reset (a new activation clears its
        // cursor position) comes before the first move event, which then sets the position
        self.cursor.set_break_active(in_break);
    }

    /// The replay's input of the pass (the cursor's position and keys), at the clock's time: the input phase of the frame.
    pub fn set_input(&mut self, tree: &mut Tree, x: f32, y: f32, left: bool, right: bool) {
        self.cursor.set_input(tree, x, y, left, right);
    }

    /// Deliver the ordered mouse positions that arrived before this pass.
    pub fn cursor_moves(&mut self, tree: &mut Tree, moves: &[[f32; 2]]) {
        // lazer: CursorTrail.cs CursorTrail.OnMouseMove also runs on skins without particles.
        for &[x, y] in moves {
            self.cursor.move_to(tree, x, y);
        }
    }

    /// The time (ms) of the cursor trail's own clock for this frame. lazer's `CursorTrail` fades its parts with a stopwatch (`new
    /// FramedClock()`), so the trail keeps fading while the gameplay clock is paused or runs at another rate. Without a call the trail
    /// takes the gameplay clock.
    pub fn set_trail_clock(&mut self, ms: f64) {
        self.trail_clock = Some(ms);
    }

    /// Turns the cursor trail's drawing off or on (measurements; it is on).
    pub fn set_trail_enabled(&mut self, on: bool) {
        self.cursor.set_trail_enabled(on);
    }

    /// `OsuRulesetSetting.ShowCursorTrail` (see `Cursor::set_show_trail`).
    pub fn set_show_cursor_trail(&mut self, tree: &mut Tree, show: bool) {
        self.cursor.set_show_trail(tree, show);
    }

    /// `OsuRulesetSetting.ShowCursorRipples` (see `Cursor::set_show_ripples`).
    pub fn set_show_cursor_ripples(&mut self, show: bool) {
        self.cursor.set_show_ripples(show);
    }

    /// How many cursor trail parts the last frame draws (tests, `playfield_check`).
    pub fn trail_parts_drawn(&self, tree: &Tree) -> usize {
        self.cursor.trail_drawn(tree)
    }

    pub fn objects(&self) -> &[HitObject] {
        &self.map.objects
    }

    /// Whether the last pass or the one before created or removed a hit object or changed a slider's tracking. Such a pass builds transforms, and in the pass after it
    /// the `CircularContainer`s get their corner radius and so their first masking record (a `Box`), so both may allocate.
    pub fn structure_changed(&self) -> bool {
        self.structure_pass + 1 >= self.pass
    }

    /// How many times the sliders' body paths were rebuilt so far. A rebuild calls `SliderPath::path_to_progress_into` on a reused buffer
    /// and does not allocate in steady state; the count shows how often it ran.
    pub fn path_rebuilds(&self) -> u64 {
        self.slots.iter().map(|s| if let Slot::Slider(s) = s { s.path_rebuilds() } else { 0 }).sum::<u64>() + self.dead_rebuilds
    }

    pub fn time(&self) -> f64 {
        self.time
    }

    /// Spinners come from a pool of finished ones (lazer's `DrawablePool<DrawableSpinner>`, the default) or are built new each time.
    /// Set it before the first spinner is created.
    pub fn set_spinner_pooling(&mut self, on: bool) {
        assert!(self.spinner_pool.is_empty() && self.pending_next == 0, "spinner pooling is chosen before the first object is created");
        self.pool_spinners = on;
    }

    /// osu-rs practice tool: turns the slider dev overlay on the live sliders (and the ones made from now on).
    pub fn set_slider_dev(&mut self, tree: &mut Tree, on: bool) {
        if self.slider_dev == on {
            return;
        }
        self.slider_dev = on;
        for &i in &self.live {
            if let Slot::Slider(s) = &mut self.slots[i] {
                s.set_dev(tree, on);
            }
        }
    }

    pub fn slider_dev(&self) -> bool {
        self.slider_dev
    }

    /// How many spinners came out of the pool, and how many were built new for it.
    pub fn spinner_pool_stats(&self) -> (u64, u64) {
        (self.spinner_reuses, self.spinner_builds)
    }

    /// Moves the gameplay clock to `time` (ms) and creates the objects whose lifetime has begun
    /// (`HitObjectContainer` adding an entry that became alive).
    pub fn set_clock(&mut self, tree: &mut Tree, time: f64) {
        self.last_time = self.time;
        self.time = time;
        self.pass += 1;
        tree.set_clock_time(self.clock, time);
        self.cursor.begin_input(time);
    }

    pub fn create_due(&mut self, tree: &mut Tree) {
        let time = self.time;
        let container = self.stage.hit_object_container;
        while let Some(&i) = self.pending.get(self.pending_next) {
            let o = &self.map.objects[i];
            // the rest are due later
            if time < o.start_time - o.time_preempt {
                break;
            }
            self.pending_next += 1;
            let slot = &mut self.slots[i];
            self.skin.vis.increased = self.skin.vis.mods.increase_first_object_visibility && self.first_adjustable == Some(i);
            if self.skin.vis.mods.target_practice {
                // lazer: OsuModTargetPractice.ApplyNormalVisibilityState: `controlPointInfo.TimingPointAt(startTime).BeatLength`
                self.skin.vis.beat_length = self.map.control_points.timing_point_at(o.start_time).beat_length;
            }
            // lazer: OsuModClassic.usingHiddenFading is Hidden without `OnlyFadeApproachCircles`
            let using_hidden_fading = self.skin.vis.mods.hidden && !self.skin.vis.mods.only_fade_approach_circles;
            self.skin.vis.classic_early_fade = self.map.mods.classic.is_some_and(|c| c.fade_hit_circle_early) && !using_hidden_fading;
            {
                {
                    // lazer: osu.Game/Rulesets/UI/HitObjectContainer.cs HitObjectContainer.Compare: `self.order.added` below sorts the
                    // container's children by start time, then by reverse child id; the depth the drawable is made with is replaced there
                    let depth = 0.0;
                    self.born[i] = self.pass;
                    self.structure_pass = self.pass;
                    *slot = match &o.kind {
                        HitObjectKind::Circle => {
                            let c = DrawableHitCircle::add(tree, container, o, &self.skin, depth);
                            // lazer: OsuPlayfield.onDrawableHitObjectLoaded: `approachCircles.Add(hitCircle.ProxiedLayer.CreateProxy())`
                            self.proxies[i] = Some(self.approach_order.add(tree, self.stage.approach_proxies, c.approach_circle, false));
                            Slot::Circle(Box::new(c))
                        }
                        HitObjectKind::Slider(_) => {
                            // DrawablePool<DrawableSlider>.Get: a finished slider's drawable is reused when there is one
                            let recycled = !self.approach_order.slider.is_empty();
                            let prep = self.prep.sliders[i].as_ref().expect("a slider has its prep");
                            let s = DrawableSlider::add(tree, container, o, &self.skin, &self.assets, depth, slider_mesh_id(self.mesh_id_base, i), recycled, &mut self.nested_pool, self.slider_dev, prep);
                            // the slider head's approach circle (`DrawableSliderHead` is a `DrawableHitCircle`)
                            self.proxies[i] = Some(self.approach_order.add(tree, self.stage.approach_proxies, s.head.approach_circle, true));
                            Slot::Slider(Box::new(s))
                        }
                        HitObjectKind::Spinner(_) if self.pool_spinners => {
                            // DrawablePool<DrawableSpinner>.Get: a finished spinner when there is one, else a new one; `Apply(hitObject)`
                            let (mut s, proxy) = match self.spinner_pool.pop() {
                                Some(pooled) => {
                                    self.spinner_reuses += 1;
                                    pooled
                                }
                                None => {
                                    self.spinner_builds += 1;
                                    let s = DrawableSpinner::new_pooled(tree, o, &self.skin, depth);
                                    let proxy = tree.new_detached(osu_ui::Kind::Container);
                                    tree.link_proxy(proxy, s.root);
                                    (Box::new(s), proxy)
                                }
                            };
                            s.begin_use(tree, container, o, &self.skin, depth);
                            // lazer: `spinnerProxies.Add(drawable.CreateProxy())`
                            tree.attach(self.stage.spinner_proxies, proxy);
                            self.proxies[i] = Some(proxy);
                            Slot::Spinner(s)
                        }
                        HitObjectKind::Spinner(_) => {
                            let s = DrawableSpinner::add(tree, container, o, &self.skin, depth);
                            // lazer: `spinnerProxies.Add(drawable.CreateProxy())`
                            self.proxies[i] = Some(tree.create_proxy(self.stage.spinner_proxies, s.root));
                            Slot::Spinner(Box::new(s))
                        }
                    };
                    let root = match &*slot {
                        Slot::Circle(c) => c.root,
                        Slot::Slider(s) => s.root,
                        Slot::Spinner(s) => s.root,
                        _ => unreachable!("an object was just created"),
                    };
                    self.order.added(tree, root, o.start_time);
                    let at = self.live.partition_point(|&x| x < i);
                    self.live.insert(at, i);
                }
            }
        }
    }

    /// Replays prior slider tracking transitions on the drawables that exist, in the order given
    /// (see [`TrackingRestore`]). Used when a replay seek rebuilds the field: the follow circle's
    /// press/release transforms start at their historical times, so at the seek target it is at
    /// the stage straight playback reached there.
    pub fn restore_tracking(&mut self, tree: &mut Tree, changes: &[TrackingRestore]) {
        for r in changes {
            let mut changed = false;
            let mut tracking = None;
            if let Some(Slot::Slider(s)) = self.slots.get_mut(r.index) {
                changed = s.restore_tracking(tree, r.tracking, r.time);
                tracking = Some(s.tracking());
            }
            if let Some(t) = tracking {
                self.seen_tracking[r.index] = t;
            }
            if changed {
                self.structure_pass = self.pass;
            }
        }
    }

    /// Applies one judgement the judge raised in the pass at the current time.
    pub fn apply_judgement(&mut self, tree: &mut Tree, j: &Judgement) {
        self.apply_judgement_inner(tree, j);
        // lazer: `obj.ApplyCustomUpdateState += dropOffScreen(..)`: a state change clears the transforms, the drop is applied again
        if self.fail.is_some() {
            self.apply_fail(tree, true);
        }
    }

    /// lazer: `FailAnimationContainer.Start`'s part on the playfield: every object that is alive drops, and the hit object container
    /// fades out over half the duration (both on the gameplay clock, which slows down with the track). `fail_time` is the gameplay time.
    pub fn start_fail(&mut self, tree: &mut Tree, fail_time: f64) {
        assert!(self.fail.is_none(), "the fail animation starts once");
        self.fail = Some(FailDrop { fail_time, applied: vec![None; self.map.objects.len()] });
        tree.apply_op(self.stage.hit_object_container, osu_ui::Op::FadeOut { duration: FAIL_DURATION / 2.0, easing: osu_ui::Easing::None });
        self.apply_fail(tree, false);
    }

    /// Whether the fail animation of the objects runs.
    pub fn is_failing(&self) -> bool {
        self.fail.is_some()
    }

    /// lazer: FailAnimationContainer.applyToPlayfield and `dropOffScreen`. `again`: re-apply to objects that already have it (after a
    /// state change cleared their transforms).
    fn apply_fail(&mut self, tree: &mut Tree, again: bool) {
        let Some(fail) = self.fail.as_mut() else { return };
        for &i in &self.live {
            let root = match &self.slots[i] {
                Slot::Circle(c) => c.root,
                Slot::Slider(s) => s.root,
                Slot::Spinner(s) => s.root,
                _ => continue,
            };
            let (rotation, position, scale) = match fail.applied[i] {
                Some(a) if again => a,
                Some(_) => continue,
                None => {
                    let n = tree.node(root);
                    let a = (-90.0 + crate::rng::next_single() * 180.0, n.position, n.scale);
                    fail.applied[i] = Some(a);
                    a
                }
            };
            let seq = tree.begin_absolute_sequence(root, fail.fail_time, true);
            tree.apply_op(root, osu_ui::Op::RotateTo { rotation, duration: FAIL_DURATION, easing: osu_ui::Easing::None });
            tree.apply_op(root, osu_ui::Op::ScaleTo { scale: scale * 0.5, duration: FAIL_DURATION, easing: osu_ui::Easing::None });
            tree.apply_op(root, osu_ui::Op::MoveTo { position: position + osu_ui::v2(0.0, 400.0), duration: FAIL_DURATION, easing: osu_ui::Easing::None });
            tree.end_absolute_sequence(seq);
        }
    }

    fn apply_judgement_inner(&mut self, tree: &mut Tree, j: &Judgement) {
        let o = &self.map.objects[j.index];
        match j.nested {
            None => {
                let abs = o.end_time + j.time_offset;
                match &mut self.slots[j.index] {
                    Slot::Circle(c) => c.apply_result(tree, circle_result(j.result), abs),
                    Slot::Slider(s) => s.apply_result(tree, j.result, abs),
                    // a spinner's results are applied after the tree's update (`UpdateAfterChildren`): see `begin_frame`
                    Slot::Spinner(_) => panic!("a spinner's judgement goes through begin_frame"),
                    Slot::Dead => {}
                    Slot::Pending => panic!("a judgement for object {} that has no drawable yet", j.index),
                }
            }
            Some(_) => {
                let k = j.nested_index.expect("a nested judgement has its index");
                let HitObjectKind::Slider(sl) = &o.kind else { return };
                let abs = sl.nested[k].start_time + j.time_offset;
                match &mut self.slots[j.index] {
                    Slot::Slider(s) => s.apply_nested_result(tree, k, j.result, abs),
                    Slot::Dead => {}
                    _ => panic!("a nested judgement for object {} without a slider drawable", j.index),
                }
            }
        }
    }

    /// lazer: OsuPlayfield.onNewResult: the judgement of a displayed result.
    fn show_judgement(&mut self, j: &Judgement) {
        // `!judgedObject.DisplayResult || !DisplayJudgements.Value`
        if !self.display_judgements {
            return;
        }
        let o = &self.map.objects[j.index];
        // judgementPooler.Get returns null for a result without a pool
        if !judgement::is_pooled(j.result) {
            return;
        }
        let (position, time) = match (&o.kind, j.nested_index) {
            // DrawableSlider.DisplayResult is `ClassicSliderBehaviour`; DrawableOsuJudgement.Apply puts a slider's judgement on its tail circle
            (HitObjectKind::Slider(sl), None) if self.map.mods.classic.is_some_and(|c| c.no_slider_head_accuracy) => {
                let tail = sl.nested.last().expect("a slider has a tail");
                (tail.position + o.stack_offset(), o.end_time + j.time_offset)
            }
            (HitObjectKind::Slider(_), None) => return,
            // DrawableSpinnerTick.DisplayResult is false
            (HitObjectKind::Spinner(_), Some(_)) => return,
            (HitObjectKind::Slider(sl), Some(k)) => (sl.nested[k].position + o.stack_offset(), sl.nested[k].start_time + j.time_offset),
            (_, _) => (o.stacked_position(), o.end_time + j.time_offset),
        };
        let accent = self.skin.accent(o.combo_index, o.combo_index_with_offsets);
        let judged = Judged { index: j.index, result: j.result, time, position, scale: o.scale, accent, triangles: self.skin.is_triangles(), legacy: self.skin.legacy.clone(), hit_lighting: self.skin.hit_lighting };
        self.queued.push(judged);
    }

    fn is_slider_head(&self, j: &Judgement) -> bool {
        match (&self.map.objects[j.index].kind, j.nested_index) {
            (HitObjectKind::Slider(sl), Some(k)) => sl.nested[k].kind == CoreNested::Head,
            _ => false,
        }
    }

    /// Adds the judgements of the results queued in this pass.
    fn flush_judgements(&mut self, tree: &mut Tree) {
        for judged in self.queued.drain(..) {
            self.judgements.show(tree, self.stage.judgement_layer, self.stage.judgement_above, self.pass, &judged);
        }
    }

    /// One pass at the clock's time. The caller has called `set_clock`; `judgements` are what `judge.update` raised in this pass.
    /// Runs the part of the frame that is the update thread's: after this, `finish_frame`, then emit.
    pub fn begin_frame(&mut self, tree: &mut Tree, judge: &Judge, judgements: &[Judgement]) {
        self.begin_frame_with_restore(tree, judge, judgements, &[]);
    }

    /// [`Playfield::begin_frame`] that also restores prior slider tracking transitions on the freshly
    /// created drawables before the pass's tracking update (a rebuilt replay field).
    pub fn begin_frame_with_restore(&mut self, tree: &mut Tree, judge: &Judge, judgements: &[Judgement], tracking_restore: &[TrackingRestore]) {
        self.begin_frame_with_steps(tree, judge, judgements, tracking_restore, &[]);
    }

    /// Include spinner rotations and slider tracking changes from intermediate
    /// passes. Results still go through the normal judgement path exactly once.
    pub fn begin_frame_with_steps(
        &mut self, tree: &mut Tree, judge: &Judge, judgements: &[Judgement],
        tracking_restore: &[TrackingRestore], spinner_steps: &[SpinnerStep],
    ) {
        // lazer: FailAnimationContainer.Update runs before the playfield's: it drops the objects that came alive in the pass before
        self.apply_fail(tree, false);
        let time = self.time;
        let elapsed = if self.last_time == f64::MIN { 0.0 } else { time - self.last_time };
        // lazer: DrawableHitCircle.CheckForResult (input phase): a click the hit policy answered with `ClickAction.Shake` shakes the
        // circle, a slider head shakes itself (`DrawableSliderHead.Shake`: `base.Shake()`) and its slider
        for &(i, is_head) in judge.shakes() {
            match &mut self.slots[i] {
                Slot::Circle(c) if !is_head => c.shake(tree),
                Slot::Slider(s) if is_head => {
                    s.head.shake(tree);
                    s.shake(tree);
                }
                _ => {}
            }
        }
        // lazer: the judgement layer's update, which loads the judgements added in the pass before, comes before the hit objects'
        // A press that hits a circle or a slider head is a result of the input phase, before the frame's update: its judgement is loaded in
        // this very update. Every other result comes from a hit object's `Update`, after the layer's.
        for j in judgements {
            if j.result.is_hit() && (matches!(self.map.objects[j.index].kind, HitObjectKind::Circle) && j.nested.is_none() || self.is_slider_head(j)) {
                self.show_judgement(j);
            }
        }
        self.flush_judgements(tree);
        self.judgements.start_pending(tree);
        self.judgements.update_animations(tree);
        self.create_due(tree);
        if !tracking_restore.is_empty() {
            self.restore_tracking(tree, tracking_restore);
        }
        // lazer: PooledDrawableWithLifetimeContainer.CheckChildrenLife of the `FollowPointRenderer`, at the start of its update
        self.follow_points.update(tree, &self.map.objects, time);
        // lazer: SliderInputManager.PostProcessHeadJudgement: a head that is hit in the input phase of a pass updates the tracking at
        // once, so the slider's `Update` of this very pass already sees it (a position-driven change only reaches it a pass later).
        for j in judgements {
            let Some(k) = j.nested_index else { continue };
            if let HitObjectKind::Slider(sl) = &self.map.objects[j.index].kind
                && sl.nested[k].kind == CoreNested::Head
                && j.result.is_hit()
                // A batch can also contain a later release. When the head pass
                // was replayed above, preserve its tracking until the next pass.
                && !tracking_restore.iter().any(|r| r.index == j.index)
                && let Some(t) = judge.slider_tracking(j.index)
            {
                self.seen_tracking[j.index] = t;
            }
        }
        // DrawableSlider.Update: `Tracking.Value = SliderInputManager.Tracking` (what the manager held after the previous frame)
        for &i in &self.live {
            if let Slot::Slider(s) = &mut self.slots[i] {
                let tracking = self.seen_tracking[i];
                if s.set_tracking(tree, tracking, time) {
                    self.structure_pass = self.pass;
                }
            }
        }
        for j in judgements {
            // lazer: DrawableSpinner results come from `CheckForResult` in `UpdateAfterChildren`, after the tree's update
            if matches!(self.slots[j.index], Slot::Spinner(_)) {
                continue;
            }
            self.apply_judgement(tree, j);
            let input_phase = j.result.is_hit() && (matches!(self.map.objects[j.index].kind, HitObjectKind::Circle) && j.nested.is_none() || self.is_slider_head(j));
            if !input_phase {
                self.show_judgement(j);
            }
        }
        for &i in &self.live {
            match &mut self.slots[i] {
                Slot::Slider(s) => s.load_complete_nested(tree),
                Slot::Spinner(s) => {
                    if let Some(mut view) = judge.spinner_view(i) {
                        // lazer: FrameStabilityContainer.cs FrameStabilityContainer.UpdateSubTree
                        // Each pass advances the damped disc and SPM sampler. Only
                        // the final pass receives the accumulated judgements.
                        let field = self.stage.hit_object_container;
                        let mut dt = elapsed;
                        for step in spinner_steps.iter().filter(|step| step.index == i && step.time <= time) {
                            dt = time - step.time;
                            if let Some(state) = &step.restore {
                                s.restore_motion(tree, &step.view, state);
                                continue;
                            }
                            let mut projected = step.view;
                            s.project_rotation(tree, field, judge, i, step.cursor, &mut projected);
                            s.update(tree, step.time, step.elapsed, &projected);
                            s.update_after_children(tree, i, step.time, &step.view, &[]);
                        }
                        s.project_rotation(tree, field, judge, i, judge.cursor(), &mut view);
                        s.update(tree, time, dt, &view);
                    }
                }
                _ => {}
            }
        }
        // lazer: `BeatSyncedContainer.Update` of the hit objects' kiai pieces: a file skin's `LegacyKiaiFlashingDrawable`,
        // the Argon/Triangles `KiaiFlash` (a live hit object's pieces; a slider's tail and repeats have no default piece)
        self.beat_source.clock_time = time;
        for &i in &self.live {
            match &mut self.slots[i] {
                Slot::Circle(c) => c.piece.update_beat(tree, &self.beat_source, time),
                Slot::Slider(s) => s.update_beat(tree, &self.beat_source, time),
                _ => {}
            }
        }
        // lazer: LegacyCursorParticles.Update: the kiai spewer is active while the clock is in a kiai section and a live object of a kiai
        // section is tracked (`isTracking`: a slider's `Tracking`, a spinner's `RotationTracker.Tracking`); the break spewer follows
        // `Player.IsBreakTime`
        if self.cursor.has_particles() {
            let kiai_now = self.map.control_points.effect_point_at(time).kiai;
            let kiai_tracked = kiai_now
                && self.live.iter().any(|&i| {
                    self.map.objects[i].kiai
                        && match &self.slots[i] {
                            Slot::Slider(s) => s.tracking(),
                            Slot::Spinner(_) => judge.spinner_view(i).is_some_and(|v| v.spinning),
                            _ => false,
                        }
                });
            self.cursor.set_particle_state(self.break_time, kiai_tracked);
        }
        // OsuCursorContainer.Update and CursorTrail.Update run in the tree's update
        self.cursor.pre_update(tree, self.trail_clock.unwrap_or(time), time);
        tree.update();
        self.judgements.prune(tree, time);
        self.flush_judgements(tree);
        for &i in &self.live {
            let slot = &mut self.slots[i];
            match slot {
                Slot::Circle(c) => {
                    if tree.node(c.root).type_name != Some("DrawableHitCircle") {
                        if let Some(p) = self.proxies[i].take() {
                            self.approach_order.circle.push(tree.node(p).depth);
                            tree.remove(p);
                        }
                        c.piece.release(&self.skin);
                        *slot = Slot::Dead;
                        self.structure_pass = self.pass;
                        continue;
                    }
                    c.update_flash(tree);
                    c.piece.checkpoint(tree);
                }
                Slot::Slider(s) => {
                    if tree.node(s.root).type_name != Some("DrawableSlider") {
                        if let Some(p) = self.proxies[i].take() {
                            self.approach_order.slider.push(tree.node(p).depth);
                            tree.remove(p);
                        }
                        self.dead_rebuilds += s.path_rebuilds();
                        s.head.piece.release(&self.skin);
                        self.nested_pool.put_slider(&mut s.tail, &mut s.repeats, &mut s.ticks);
                        *slot = Slot::Dead;
                        self.structure_pass = self.pass;
                        continue;
                    }
                    s.update_after_children(tree, time, elapsed);
                    // the head's lifetime can end before the slider's
                    if tree.node(s.head.root).type_name == Some("DrawableSliderHead") {
                        s.head.piece.checkpoint(tree);
                    } else {
                        s.head.piece.release(&self.skin);
                    }
                }
                Slot::Spinner(s) => {
                    if self.pool_spinners {
                        // a pooled spinner is not removed by the tree: its lifetime ended, so it goes back to the pool
                        if s.is_dead(tree, time) {
                            let proxy = self.proxies[i].take().expect("a pooled spinner has its proxy");
                            let Slot::Spinner(mut s) = std::mem::replace(slot, Slot::Dead) else { unreachable!("matched a spinner") };
                            tree.detach(proxy);
                            tree.detach(s.root);
                            s.free(tree);
                            self.spinner_pool.push((s, proxy));
                            self.structure_pass = self.pass;
                            continue;
                        }
                    } else if tree.node(s.root).type_name != Some("DrawableSpinner") {
                        if let Some(p) = self.proxies[i].take() {
                            tree.remove(p);
                        }
                        *slot = Slot::Dead;
                        self.structure_pass = self.pass;
                        continue;
                    }
                    if let Some(view) = judge.spinner_view(i) {
                        s.update_after_children(tree, i, time, &view, judgements);
                    }
                }
                _ => {}
            }
        }
        // the objects that went in this pass
        if self.structure_pass == self.pass {
            let slots = &self.slots;
            self.live.retain(|&i| !matches!(slots[i], Slot::Dead));
        }
        // lazer: a spinner's results come from `CheckForResult` in `UpdateAfterChildren`, after the tree's update
        for j in judgements {
            if self.map.objects[j.index].is_spinner() {
                self.show_judgement(j);
            }
        }
        self.flush_judgements(tree);
        // only the objects with a drawable keep what the judge says about their tracking: an object that has none yet is not tracked
        // (it is made `time_preempt` before it starts), and a gone one no longer reads it
        for &i in &self.live {
            if let Some(t) = judge.slider_tracking(i) {
                self.seen_tracking[i] = t;
            }
        }
    }

    /// The draw thread's part: every `CircularContainer` takes its corner radius from its size, then `Tree::refresh`.
    pub fn finish_frame(&mut self, tree: &mut Tree) {
        for &i in &self.live {
            let slot = &mut self.slots[i];
            // PROVEN (oracle repeat_sliders.osu at 408.1 ms: the slider created in the pass at 407.0 has radius 0 on its ArgonSliderBall
            // although its alpha is already 1): an object added in this pass is not visited by the draw tree generation of this pass.
            if self.born[i] == self.pass {
                continue;
            }
            match slot {
                Slot::Circle(c) => c.update_circulars(tree),
                Slot::Slider(s) => s.update_circulars(tree),
                Slot::Spinner(s) => s.update_circulars(tree),
                _ => {}
            }
        }
        // SpriteText.Size computes the characters when it is read (the draw and anything that reads a size afterwards): a text that changed in
        // `UpdateAfterChildren` is laid out here
        self.judgements.update_circulars(tree, self.pass);
        self.follow_points.update_circulars(tree, self.time);
        self.cursor.update_circulars(tree);
        tree.flush_text();
        tree.refresh();
        // the trail's draw node (it reads the node's final matrix and colour)
        self.cursor.build_trail(tree);
        self.judgements.build_quads(tree);
    }
}

fn circle_result(r: JResult) -> CircleResult {
    match r {
        JResult::Great => CircleResult::Great,
        JResult::Ok => CircleResult::Ok,
        JResult::Meh => CircleResult::Meh,
        JResult::Miss => CircleResult::Miss,
        other => panic!("a hit circle with the result {}", other.name()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mesh_id_ranges_of_consecutive_bases_do_not_meet() {
        let (n, m) = (40usize, 25usize);
        let a = 1;
        let b = a + mesh_id_span(n);
        let first: Vec<u64> = (0..n).map(|i| slider_mesh_id(a, i)).collect();
        let second: Vec<u64> = (0..m).map(|i| slider_mesh_id(b, i)).collect();
        assert!(first.iter().all(|x| !second.contains(x)));
        // the window's layout moves an id (and mixing it in twice gives the id back)
        let l = osu_render::Layout::for_window(1920.0, 1080.0);
        assert_ne!(renderer_mesh_id(7, &l), 7);
        assert_eq!(renderer_mesh_id(renderer_mesh_id(7, &l), &l), 7);
    }
}
