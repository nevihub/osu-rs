//! Turns a playable beatmap and a time into the shapes on screen, the way lazer shows them. Appearance maths
//! is in `anim`; the Argon drawing of each piece is in `skin`; which objects are alive in `visible`.
//!
//! Layer order follows lazer's OsuPlayfield: spinners (proxied behind everything), follow points, judgement
//! rings, the hit objects (slider bodies, then circles and slider parts, later objects underneath), judgement
//! texts, approach circles.
//!
//! JUDGING: everything that depends on what the player did comes from the `Judging` trait: the result of a
//! circle or slider head (`result`), of ticks, repeats and the tail (`nested`), the follow circle (`follow`)
//! and the spinner (`spinner`). Watch mode answers with an all-perfect play.

use crate::anim::{self, Approach, Fate, FollowEvent};
use crate::hidden;
use crate::input::{Follow, HitErrorMark, Judging, SpinnerBonus};
use crate::legacy::{self, Legacy, PieceArgs, SpinnerArgs};
use crate::skin::{self, Assets, CirclePiece, Judgement, SpinnerPiece, SLIDER_BORDER_FRACTION};
use crate::visible::VisibleIndex;
use osu_core::{HitObject, HitObjectKind, NestedKind, PlayableBeatmap, Slider, Spinner};
use osu_render::{rgb8, Color, Scene, SliderId};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, OnceLock};

/// lazer: ArgonSkin.SetDefaultConfiguration combo colours (used when the map defines none).
const DEFAULT_COMBO: [[u8; 3]; 6] = [[241, 116, 0], [0, 241, 53], [0, 82, 241], [241, 0, 0], [232, 235, 0], [92, 0, 241]];

/// Auto spinner angular speed limit in revolutions per ms (480 rpm).
const MAX_SPIN_REV_PER_MS: f64 = 8.0 / 1000.0;

/// lazer: FollowPointConnection.SPACING and PREEMPT.
const FOLLOW_SPACING: i32 = 32;
const FOLLOW_PREEMPT: f64 = 800.0;
/// lazer: FollowPointConnection `duration` of the fade and the move.
const FOLLOW_FADE: f64 = 400.0;
/// lazer: OsuHitObject.PREEMPT_MIN.
const PREEMPT_MIN: f64 = 450.0;

/// Which shapes `Playfield::build_pieces` draws.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Pieces {
    /// Everything (`build_scene`).
    All,
    /// Only the follow points: they go under lazer's hit objects.
    FollowPoints,
    /// Only the judgements (rings, texts, missed slider parts): they go over lazer's hit objects.
    Judgements,
}

/// What the painter needs besides the map: the loaded pictures and the judge.
pub struct DrawCtx<'a> {
    pub assets: &'a Assets,
    pub judge: &'a dyn Judging,
    /// The legacy skin to draw with; `None` draws the Argon look.
    pub legacy: Option<&'a Legacy>,
}

/// Playback start for a map whose first object is `(start_time, time_preempt)`.
/// `storyboard_start` is `Storyboard.EarliestEventTime` (`osu_core::storyboard_start`).
/// lazer: DrawableOsuRuleset.GameplayStartTime and MasterGameplayClockContainer.findEarliestStartTime.
fn lead_in_for(first: Option<(f64, f64)>, audio_lead_in: f64, storyboard_start: Option<f64>) -> f64 {
    let Some((start, preempt)) = first else { return 0.0 };
    let mut time = osu_lazer::break_tracker::gameplay_start_time(Some((start, preempt))).min(0.0);
    time = osu_core::storyboard_start::with_storyboard(time, storyboard_start);
    if audio_lead_in > 0.0 {
        time = time.min(start - audio_lead_in);
    }
    time
}

/// [`lead_in_for`] of a map.
pub(crate) fn lead_in_of(map: &PlayableBeatmap) -> f64 {
    lead_in_for(map.objects.first().map(|o| (o.start_time, o.time_preempt)), map.metadata.audio_lead_in, map.metadata.storyboard_start)
}

struct StackedPath {
    points: Box<[[f32; 2]]>,
    cum: Box<[f64]>,
}

impl Item {
    fn stacked_path(&self, slider: &Slider) -> &StackedPath {
        self.path.get_or_init(|| {
            let points: Box<[_]> = slider.path.calculated_path().iter().map(|p| [self.pos[0] + p.x, self.pos[1] + p.y]).collect();
            // Keep the original rounding: lengths are measured after adding the stacked offset in f32.
            let mut cum = Vec::with_capacity(points.len());
            let mut acc = 0.0f64;
            for (i, p) in points.iter().enumerate() {
                if i > 0 {
                    let q = points[i - 1];
                    acc += f64::from(p[0] - q[0]).hypot(f64::from(p[1] - q[1]));
                }
                cum.push(acc);
            }
            StackedPath { points, cum: cum.into_boxed_slice() }
        })
    }
}

struct Item {
    /// Stacked position of the object.
    pos: [f32; 2],
    /// Stacked end position (the slider's end; `pos` otherwise).
    end_pos: [f32; 2],
    colour: Color,
    /// Number shown on the circle (1-based index in combo).
    number: u32,
    /// Only the fallback painter needs a second, stacked copy of the path. The lazer field
    /// has its own meshes. Legacy prewarming fills this before the first draw.
    path: OnceLock<StackedPath>,
    /// Largest `time_preempt` among the nested objects of a slider.
    nested_preempt: f64,
    /// Frame number this slider was last drawn in; the renderer keeps its mesh only while it is drawn.
    last_drawn: u64,
    /// The slider's mesh was last sent shifted by a shake, so the next frame sends the points again.
    shaken: bool,
}

/// lazer: `ShakeContainer.ShakeDuration` of a slider (30) and DrawableHitCircle's shake.
const SHAKE_DURATION: f64 = 30.0;

/// Ids for the renderer's slider meshes are handed out in ranges, one per `Playfield`, so a rebuilt map (an AR or CS
/// nudge) never finds the meshes of the map it replaced under the same ids.
static NEXT_SLIDER_ID: AtomicU64 = AtomicU64::new(1);
/// Distinct body meshes over the three-second fall. Bound the number across retries
/// and refresh rates, and keep the prewarmed normal path in slot zero.
const FAIL_MESH_STEPS: u64 = 180;

pub struct Playfield {
    pub map: Arc<PlayableBeatmap>,
    /// Last object end (the map does not change during a play), cached.
    end_ms: f64,
    /// The first of this map's slider mesh ids (see [`NEXT_SLIDER_ID`]).
    slider_id_base: u64,
    /// The map's hit windows, found once (every object has the same ones).
    hit_windows: Option<osu_core::HitWindows>,
    /// lazer: `ModWithVisibilityAdjustment.FirstObject`: the first object that is no spinner. With Hidden it keeps its
    /// approach circle (`IncreaseFirstObjectVisibility`, on by default in lazer).
    first_adjustable: Option<usize>,
    index: VisibleIndex,
    items: Vec<Item>,
    scratch: Vec<u32>,
    shifted: Vec<[f32; 2]>,
    frame: u64,
    /// Scratch for the hit error bar (kept to avoid allocating every frame).
    pub errors: Vec<HitErrorMark>,
    /// Opacity of the legacy kiai flash of this frame (`anim::kiai_flash`).
    kiai: f32,
    /// The background's fading brightness (lightening during breaks).
    pub break_dim: crate::break_dim::BreakDim,
    pub(crate) background: Option<crate::lazer_select::PlayBackground>,
    /// lazer: `Player`'s `BreakTracker` (`IsBreakTime`).
    breaks: osu_lazer::break_tracker::BreakTracker,
    /// The Flashlight mod, when this play has it and lazer's playfield is not the one drawing (see `crate::legacy_flashlight`).
    pub flashlight: Option<crate::legacy_flashlight::LegacyFlashlight>,
    /// The Traceable mod (TC) is on: circle pieces and tail pieces stay hidden, slider bodies show only their outline.
    pub traceable: bool,
    /// The Cinema mod (CN): `compose` draws only the map's picture.
    pub cinema: bool,
    /// Stable fail: the objects' alpha multiplier while the music runs down (1 normally; see `App`'s stable fail sweep).
    pub fail_alpha: f32,
    /// Start of the current pause, resume prompt or stable fail sweep. Cleared when play resumes.
    pub screen_opened: Option<std::time::Instant>,
    /// lazer: `OsuRulesetSetting.SnakingInSliders` / `SnakingOutSliders` / `HitAnimations`, as read when the
    /// playfield is built and refreshed when the settings change (the lazer painter reads them into its skin
    /// at build, `lazer_field::build`).
    snaking_in: bool,
    snaking_out: bool,
    hit_animations: bool,
    /// lazer: `OsuRulesetSetting.ShowCursorTrail` (the built-in skin's trail; a file skin's rides on `Legacy`).
    pub show_cursor_trail: bool,
    /// `settings::generation()` the flags above were read at.
    anim_gen: u64,
    /// The practice tools hosted for the stable look (slider dev, replay analysis, timeline
    /// marks): created only when a tool needs it, drawn by `frame::compose` when this painter
    /// draws. See `osu_lazer::stable_tools`.
    pub stable_tools: Option<osu_lazer::stable_tools::StableTools>,
    /// The holder generation the timeline marks were handed over from (once per analysis; `0` before any).
    pub stable_timeline_gen: u64,
    /// Scratch for the stable tools' live sliders.
    live_buf: Vec<osu_lazer::playfield::flashlight::LiveSlider>,
}

impl Playfield {
    pub fn new(map: impl Into<Arc<PlayableBeatmap>>) -> Self {
        let map = map.into();
        let palette: Vec<Color> = if map.combo_colours.is_empty() {
            DEFAULT_COMBO.iter().map(|c| rgb8(c[0], c[1], c[2])).collect()
        } else {
            map.combo_colours.iter().map(|c| rgb8(c[0], c[1], c[2])).collect()
        };
        let items = map
            .objects
            .iter()
            .map(|o| {
                let sp = o.stacked_position();
                let ep = o.stacked_end_position();
                Item {
                    pos: [sp.x, sp.y],
                    end_pos: [ep.x, ep.y],
                    colour: palette[o.combo_index_with_offsets.rem_euclid(palette.len() as i32) as usize],
                    number: (o.index_in_combo + 1).max(1) as u32,
                    path: OnceLock::new(),
                    nested_preempt: match &o.kind {
                        HitObjectKind::Slider(s) => s.nested.iter().map(|n| n.time_preempt).fold(0.0, f64::max),
                        _ => 0.0,
                    },
                    last_drawn: u64::MAX,
                    shaken: false,
                }
            })
            .collect();
        let index = VisibleIndex::new(&map.objects);
        let slider_id_base = NEXT_SLIDER_ID.fetch_add((map.objects.len() as u64 + 1) * (1 + FAIL_MESH_STEPS), Ordering::Relaxed);
        let first_adjustable = map.objects.iter().position(|o| !matches!(o.kind, HitObjectKind::Spinner(_)));
        let end_ms = map.objects.iter().map(|o| o.end_time).fold(0.0, f64::max);
        let hit_windows = map.objects.iter().find_map(|o| o.hit_windows);
        let first = map.objects.first().map(|o| (o.start_time, o.time_preempt));
        let breaks = osu_lazer::break_tracker::BreakTracker::new(osu_lazer::break_tracker::gameplay_start_time(first), map.breaks.iter().map(|b| (b.start_time, b.end_time)));
        let s = crate::settings::current();
        Self { map, end_ms, slider_id_base, hit_windows, first_adjustable, index, items, scratch: Vec::new(), shifted: Vec::new(), frame: 0, errors: Vec::new(), kiai: 0.0, break_dim: Default::default(), background: None, breaks, flashlight: None, traceable: false, cinema: false, fail_alpha: 1.0, screen_opened: None, snaking_in: s.snaking_in, snaking_out: s.snaking_out, hit_animations: s.hit_animations, show_cursor_trail: s.cursor_trail, anim_gen: crate::settings::generation(), stable_tools: None, stable_timeline_gen: 0, live_buf: Vec::new() }
    }

    /// The first of this map's slider mesh ids: lazer's playfield (`osu_lazer::playfield::slider_mesh_id`) numbers its sliders from it too.
    pub fn slider_id_base(&self) -> u64 {
        self.slider_id_base
    }

    /// An object colour greyed for stable's fail run-down: while `fail_alpha` runs 1 to 0 over the slow-down
    /// the notes also lose colour, their saturation reaching 0.55 at the stop. Measured from both recorded
    /// fails (`docs/research/stable-fail-resume-timings.md`): a frozen slider body's excess chroma over the
    /// background falls to about 0.80 of its luminance excess at 40 % of the run-down in both events, which
    /// is this ramp; the objects' alpha fade (`fail_alpha`) runs beside it. Derived from `fail_alpha` so a
    /// restart, which resets that to 1, restores full colour with it.
    fn fail_colour(&self, c: Color) -> Color {
        let sat = 0.55 + 0.45 * self.fail_alpha.clamp(0.0, 1.0);
        if sat >= 0.999 {
            return c;
        }
        let lum = (c[0] + c[1] + c[2]) / 3.0;
        [lum + (c[0] - lum) * sat, lum + (c[1] - lum) * sat, lum + (c[2] - lum) * sat, c[3]]
    }

    /// The sliders of the map as jobs for [`crate::prewarm`]: each one's mesh id and path, in map order.
    pub fn slider_jobs(&self) -> Vec<crate::prewarm::Job> {
        self.map.objects.iter().enumerate().filter_map(|(i, o)| {
            let HitObjectKind::Slider(s) = &o.kind else { return None };
            let points = &self.items[i].stacked_path(s).points;
            (!points.is_empty()).then(|| (SliderId(self.slider_id_base + i as u64), points.to_vec()))
        }).collect()
    }

    /// Whether the approach circle of object `i` is hidden by the Hidden mod. lazer: `OsuModHidden.applyHiddenState`
    /// hides it for every circle and spinner except the first object (`IncreaseFirstObjectVisibility`), whose circle
    /// piece fades but whose approach circle stays.
    fn approach_hidden(&self, i: usize) -> bool {
        self.map.mods.hidden && self.first_adjustable != Some(i)
    }

    /// Whether Traceable hides the circle piece of object `i` (and the end pieces of its nested objects). lazer:
    /// `OsuModTraceable.applyTraceableState` hides the circle pieces from `StartTime - TimePreempt` on; the first object
    /// that is no spinner (`IncreaseFirstObjectVisibility`, with its nested objects) is left whole (`ApplyIncreasedVisibilityState` is empty).
    fn traceable_hides(&self, i: usize) -> bool {
        self.traceable && self.first_adjustable != Some(i)
    }


    /// Takes the combo colours from a legacy skin (and its settings) instead of the map's own list.
    /// lazer: DrawableHitObject.UpdateComboColour.
    pub fn recolour(&mut self, l: &Legacy) {
        for (it, o) in self.items.iter_mut().zip(&self.map.objects) {
            it.colour = l.combo_colour(o.combo_index, o.combo_index_with_offsets, &self.map.combo_colours);
        }
    }

    /// Start of playback. lazer: `DrawableOsuRuleset.GameplayStartTime` (`first start - max(2000, first preempt)`) fed
    /// through `MasterGameplayClockContainer.findEarliestStartTime` (never later than map time 0, and earlier when the
    /// map's `AudioLeadIn` asks for it).
    pub fn lead_in_ms(&self) -> f64 {
        lead_in_of(&self.map)
    }

    /// Time of the last thing that ends, in ms.
    pub fn end_ms(&self) -> f64 {
        self.end_ms
    }

    /// Start of the first object, in ms. lazer: CalculatePlayableBounds.
    pub fn first_hit_ms(&self) -> f64 {
        self.map.objects.first().map_or(0.0, |o| o.start_time)
    }

    /// lazer: `Player.IsBreakTime` at map time `t`: inside a break that has an effect (a break ends `BREAK_FADE_DURATION` = 325 ms before
    /// the map says), before the gameplay start (`first start - max(2000, first preempt)`), or once the score has completed.
    /// Feeds the background dim, the legacy cursor's stars and the Flashlight; call it with the frame's time before reading.
    /// lazer: BreakTracker.updateBreakTime
    /// Map-only queries have no judge. During a play use `break_for_score` with the actual completion state.
    pub fn is_break_time(&mut self, t: f64) -> bool {
        self.break_for_score(t, t >= self.end_ms)
    }

    // lazer: BreakTracker.cs BreakTracker.updateBreakTime
    pub(crate) fn break_for_score(&mut self, t: f64, completed: bool) -> bool {
        self.breaks.update(t, completed)
    }

    /// The input that completes the score still counts. The next input sees the completed score.
    /// Stable's key overlay counts every press, including in breaks.
    // lazer: Player.cs Player.onBreakTimeChanged and InputTrigger.cs InputTrigger.Activate
    pub fn keys_counting(&mut self, t: f64, completed_before_press: bool) -> bool {
        crate::settings::presentation() != crate::settings::Presentation::Lazer || !self.break_for_score(t, completed_before_press)
    }

    /// lazer: `DrawableOsuRuleset.GameplayStartTime` (`first start - max(2000, first preempt)`), the time before which it is break time.
    pub fn gameplay_start_ms(&self) -> f64 {
        self.breaks.gameplay_start_time()
    }

    /// Whether a slider or spinner of a kiai section is being tracked at `t`: the condition of the legacy cursor's
    /// kiai particles. Looks at the objects of the last `build_scene`.
    /// lazer: LegacyCursorParticles.Update (`EffectPointAt(now).KiaiMode`, an alive object with `Kiai` that is a
    /// tracked slider or a tracked spinner).
    pub fn kiai_tracking(&self, t: f64, ctx: &DrawCtx) -> bool {
        if !self.map.control_points.effect_point_at(t).kiai {
            return false;
        }
        self.scratch.iter().any(|&i| {
            let i = i as usize;
            let o = &self.map.objects[i];
            if !o.kiai || t < o.start_time || t >= o.end_time {
                return false;
            }
            match &o.kind {
                HitObjectKind::Slider(_) => match ctx.judge.follow_events(i) {
                    // DrawableSlider.Tracking follows presses and releases of the follow circle.
                    Some(events) => events.iter().take_while(|e| e.time() <= t).fold(false, |on, e| match e {
                        FollowEvent::Press(_) => true,
                        FollowEvent::Release(_) => false,
                        _ => on,
                    }),
                    None => true,
                },
                HitObjectKind::Spinner(_) => ctx.judge.spinner(i).is_none_or(|l| l.tracking > 0.5),
                HitObjectKind::Circle => false,
            }
        })
    }

    /// The sliders on the playfield at `t` (those of the last `build_scene`), later objects first, as the Flashlight sees them.
    /// lazer: `OsuModFlashlight.OsuFlashlight.OnSliderUpdate` (`DrawableSlider.Tracking`, which follows the follow circle's presses and releases).
    // shortcut: a slider counts as alive from `StartTime - TimePreempt` to its visible end (`VisibleIndex`), lazer's lifetime also holds the hit
    // animation; only tracked sliders dim and a slider is not tracked after its end, so the dim is the same.
    pub fn live_sliders(&self, t: f64, ctx: &DrawCtx, out: &mut Vec<osu_lazer::playfield::flashlight::LiveSlider>) {
        out.clear();
        for &i in self.scratch.iter().rev() {
            let i = i as usize;
            let o = &self.map.objects[i];
            if !matches!(o.kind, HitObjectKind::Slider(_)) {
                continue;
            }
            let tracking = t <= o.end_time
                && match ctx.judge.follow_events(i) {
                    Some(events) => events.iter().take_while(|e| e.time() <= t).fold(false, |on, e| match e {
                        FollowEvent::Press(_) => true,
                        FollowEvent::Release(_) => false,
                        _ => on,
                    }),
                    None => t >= o.start_time,
                };
            out.push(osu_lazer::playfield::flashlight::LiveSlider { index: i, start_time: o.start_time, tracking });
        }
    }

    fn stable_tools(&mut self) -> &mut osu_lazer::stable_tools::StableTools {
        let base = self.slider_id_base + self.map.objects.len() as u64 + 1024;
        self.stable_tools.get_or_insert_with(|| osu_lazer::stable_tools::StableTools::new(base))
    }

    /// A watched replay, for the stable look's analysis overlay (`DrawableOsuRuleset.load` with a
    /// `ReplayPlayer`, as `lazer_field`'s). Set once at the play's start.
    pub fn set_stable_replay(&mut self, frames: impl Into<Arc<[osu_judge::ReplayFrame]>>) {
        self.stable_tools().set_replay_frames(frames);
    }

    /// The watched replay's timeline marks for the stable look (handed over once per holder
    /// generation, when its analysis lands, as the lazer HUD's are).
    pub fn set_stable_timeline(&mut self, generation: u64, data: Option<osu_lazer::replay_timeline::ReplayTimelineData>) {
        self.stable_timeline_gen = generation;
        self.stable_tools().set_timeline(data);
    }

    /// One frame of the stable tools' playfield tree (slider dev and the analysis overlay), fed
    /// with this painter's live sliders and the `Replay*` settings. Nothing is built while every
    /// tool is off and no replay is hosted.
    pub fn stable_tools_frame(&mut self, scene: &mut Scene, t: f64, ctx: &DrawCtx) {
        let dev = crate::settings::slider_dev();
        if !dev && self.stable_tools.is_none() {
            return;
        }
        let mut visible = Vec::new();
        if dev {
            let mut live = std::mem::take(&mut self.live_buf);
            self.live_sliders(t, ctx, &mut live);
            visible = live.iter().map(|s| (s.index, s.tracking)).collect();
            self.live_buf = live;
        }
        let markers = osu_lazer::stable_tools::AnalysisMarkers {
            click_markers: crate::settings::replay_click_markers(),
            frame_markers: crate::settings::replay_frame_markers(),
            cursor_path: crate::settings::replay_cursor_path(),
            display_length: crate::settings::replay_display_length() as f64,
        };
        let map = Arc::clone(&self.map);
        let tools = self.stable_tools();
        tools.update_playfield(&map, &visible, t, dev, markers);
        tools.draw_playfield(scene);
    }

    /// The stable progress bar's timeline marks for this frame: lays them out over the bar of
    /// `crate::hud::song_progress` and draws them (after the HUD).
    pub fn stable_timeline_frame(&mut self, scene: &mut Scene, window: [f32; 2]) {
        let (first, last) = (self.first_hit_ms(), self.end_ms());
        if let Some(tools) = self.stable_tools.as_mut() {
            tools.update_timeline(window, crate::hud::progress_bar_rect(window), first, last);
            tools.draw_timeline(scene);
        }
    }

    /// Hit windows of the map (every object has the same ones), for the hit error bar.
    pub fn hit_windows(&self) -> Option<osu_core::HitWindows> {
        self.hit_windows
    }

    /// Stacked position of the object, for the auto cursor.
    pub fn object_pos(&self, i: usize) -> [f32; 2] {
        self.items[i].pos
    }

    /// Slider ball position at `t` (stacked).
    pub fn ball_pos(&self, i: usize, s: &Slider, t: f64) -> [f32; 2] {
        let p = s.position_at_time(t);
        let base = self.items[i].pos;
        [base[0] + p.x, base[1] + p.y]
    }

    /// Adds the shapes visible at `t` to `scene`.
    pub fn build_scene(&mut self, scene: &mut Scene, t: f64, ctx: &DrawCtx) {
        self.build_pieces(scene, t, ctx, Pieces::All);
    }

    /// Adds some of the shapes visible at `t`: with lazer's playfield drawing the hit objects (`lazer_field`), this painter keeps
    /// the follow points (before it) and the judgements (after it).
    pub fn build_pieces(&mut self, scene: &mut Scene, t: f64, ctx: &DrawCtx, pieces: Pieces) {
        // The snaking and hit-animation settings, refreshed when they change (one settings copy per change).
        let generation = crate::settings::generation();
        if generation != self.anim_gen {
            self.anim_gen = generation;
            let s = crate::settings::current();
            self.snaking_in = s.snaking_in;
            self.snaking_out = s.snaking_out;
            self.hit_animations = s.hit_animations;
            self.show_cursor_trail = s.cursor_trail;
        }
        if pieces == Pieces::FollowPoints {
            self.draw_follow_points(scene, t, ctx);
            crate::drawlog::clear();
            return;
        }
        let all = pieces == Pieces::All;
        self.frame += 1;
        if all && self.fail_alpha <= 0.0 {
            self.scratch.clear();
            crate::drawlog::clear();
            return;
        }
        self.kiai = if ctx.legacy.is_some() { anim::kiai_flash(t, &self.map.control_points) } else { 0.0 };
        let mut vis = std::mem::take(&mut self.scratch);
        self.index.at(t, &mut vis);

        if all {
            for &i in vis.iter().rev() {
                if let HitObjectKind::Spinner(_) = &self.map.objects[i as usize].kind {
                    self.draw_spinner(scene, i as usize, t, ctx);
                }
            }
            self.draw_follow_points(scene, t, ctx);
        }
        for &i in vis.iter().rev() {
            self.draw_rings(scene, i as usize, t, ctx);
        }
        if all {
            for &i in vis.iter().rev() {
                if let HitObjectKind::Slider(_) = &self.map.objects[i as usize].kind {
                    self.draw_slider_body(scene, i as usize, t, ctx);
                }
            }
            for &i in vis.iter().rev() {
                let i = i as usize;
                match &self.map.objects[i].kind {
                    HitObjectKind::Circle => self.draw_circle(scene, i, t, ctx),
                    HitObjectKind::Slider(_) if ctx.legacy.is_some() => self.draw_slider_parts_legacy(scene, i, t, ctx),
                    HitObjectKind::Slider(_) => self.draw_slider_parts(scene, i, t, ctx),
                    HitObjectKind::Spinner(_) => {}
                }
            }
        }
        for &i in vis.iter().rev() {
            self.draw_judgement_text(scene, i as usize, t, ctx);
            self.draw_part_misses(scene, i as usize, t, ctx);
        }
        if all {
            for &i in vis.iter().rev() {
                self.draw_approach(scene, i as usize, t, ctx);
            }
        }
        crate::drawlog::clear();
        self.scratch = vis;
    }

    /// The Hidden factor of a circle (1 without the mod). lazer: OsuModHidden.
    fn hidden_circle(&self, o: &HitObject, t: f64) -> f32 {
        if self.map.mods.hidden { hidden::circle_alpha(t, o.start_time, o.time_preempt, o.time_fade_in) } else { 1.0 }
    }

    /// The look of a circle or slider head: with the Classic mod's `FadeHitCircleEarly` one that is not hit fades out before its Meh window ends.
    /// lazer: OsuModClassic.ApplyToDrawableHitObject (not with Hidden's fading: `usingHiddenFading`).
    fn circle_look(&self, o: &HitObject, t: f64, fate: Fate, fade_in: f64) -> Option<anim::CircleLook> {
        match (self.map.mods.classic, o.hit_windows) {
            (Some(c), Some(w)) if c.fade_hit_circle_early && !self.map.mods.hidden => {
                anim::classic_circle_look(t, o.start_time, fate, o.time_preempt, fade_in, w.ok, w.meh)
            }
            _ => anim::circle_look_fate(t, o.start_time, fate, o.time_preempt, fade_in),
        }
    }

    /// In 25 and 28 the head falls faster than the detached reverse arrow. The fitted
    /// displacements are in 1080p screen pixels, at 2.25 pixels per playfield unit.
    // shortcut: one trajectory per part, until more maps show how stable varies their velocity.
    fn fail_drop(&self, head: bool) -> f32 {
        let p = 1.0 - self.fail_alpha;
        let (speed, acceleration) = if head { (600.0, 500.0) } else { (140.0, 450.0) };
        p * (speed + acceleration * p) / 2.25
    }

    /// The x offset of object `i`'s shake at `t` while one plays; `None` otherwise. lazer: DrawableHitCircle.CheckForResult (`Shake()` on a
    /// click the Classic note lock refused), DrawableSliderHead.Shake (the head and the slider's other parts, 30 ms shake).
    fn shake_dx(&self, i: usize, t: f64, ctx: &DrawCtx) -> Option<f32> {
        let at = ctx.judge.shake_start(i)?;
        let e = t - at;
        (e > 0.0 && e < SHAKE_DURATION * 4.0).then(|| anim::shake_offset(e, SHAKE_DURATION))
    }

    /// The fade-in of a slider's head: with Hidden the head's own value (`0.4 * preempt`), else the slider's.
    fn head_fade_in(&self, o: &HitObject, s: &Slider) -> f64 {
        match s.nested.first() {
            Some(h) if self.map.mods.hidden => h.time_fade_in,
            _ => o.time_fade_in,
        }
    }

    /// The Hidden factor of a slider's head, tail and repeat circles: they all follow the head's fade.
    fn hidden_head(&self, o: &HitObject, s: &Slider, t: f64) -> f32 {
        if !self.map.mods.hidden {
            return 1.0;
        }
        match s.nested.first() {
            Some(h) => hidden::circle_alpha(t, h.start_time, h.time_preempt, h.time_fade_in),
            None => hidden::circle_alpha(t, o.start_time, o.time_preempt, o.time_fade_in),
        }
    }

    /// What became of a circle or slider head at map time `t`. A result that comes later than `t` is not known yet.
    fn head_fate(&self, i: usize, t: f64, ctx: &DrawCtx) -> Fate {
        match ctx.judge.result(i) {
            Some(r) if r.skipped => Fate::Hit(self.map.objects[i].start_time),
            Some(r) if r.time_ms <= t => {
                if r.kind == Judgement::Miss {
                    Fate::Miss(r.time_ms)
                } else {
                    Fate::Hit(r.time_ms)
                }
            }
            _ => Fate::Pending,
        }
    }

    /// How far the slider body is eaten away: the slider's completion once its head is hit, 0 before (and for ever if
    /// the head is missed: the body then stays whole until it fades).
    /// lazer: DrawableSlider.UpdateAfterChildren `SliderBody.UpdateProgress(HeadCircle.IsHit ? completionProgress : 0)`.
    fn body_completion(&self, i: usize, s: &Slider, t: f64, ctx: &DrawCtx) -> f64 {
        if matches!(self.head_fate(i, t, ctx), Fate::Hit(_)) { s.completion_at_time(t) } else { 0.0 }
    }

    /// What became of slider part `k` (tick, repeat or tail) at map time `t`.
    fn nested_fate(&self, i: usize, k: usize, planned: f64, t: f64, ctx: &DrawCtx) -> Fate {
        match ctx.judge.nested(i, k, planned) {
            Some(m) if m.time_ms <= t => {
                if m.hit {
                    Fate::Hit(m.time_ms)
                } else {
                    Fate::Miss(m.time_ms)
                }
            }
            _ => Fate::Pending,
        }
    }

    fn draw_circle(&self, scene: &mut Scene, i: usize, t: f64, ctx: &DrawCtx) {
        let o = &self.map.objects[i];
        let it = &self.items[i];
        let fate = self.head_fate(i, t, ctx);
        // lazer: OsuModTraceable.applyTraceableState (DrawableHitCircle): `CirclePiece.Hide()`; the approach circle stays (`draw_approach`).
        if self.traceable_hides(i) {
            return;
        }
        let Some(look) = self.circle_look(o, t, fate, o.time_fade_in) else { return };
        // lazer: DrawableHitCircle.UpdateHitStateTransforms: with hit animations off the whole drawable fades out over 60 ms (Out).
        let look = anim::CircleLook { alpha: look.alpha * self.hidden_circle(o, t) * self.fail_alpha * anim::hit_root_fade(look.since_hit, self.hit_animations), ..look };
        let center = [it.pos[0] + self.shake_dx(i, t, ctx).unwrap_or(0.0), it.pos[1] + self.fail_drop(true)];
        crate::drawlog::object("HitCircle", o.start_time);
        if let Some(l) = ctx.legacy {
            let p = PieceArgs {
                center,
                scale: o.scale,
                accent: self.fail_colour(it.colour),
                dim: look.dim,
                alpha: look.alpha,
                hidden: self.hidden_circle(o, t),
                fade: 1.0,
                since_hit: look.since_hit,
                hit_animations: self.hit_animations,
                number: Some(it.number),
                kiai: self.kiai,
            };
            l.circle(scene, &l.hit, &p);
            return;
        }
        let piece = CirclePiece {
            center,
            scale: o.scale,
            accent: self.fail_colour(it.colour),
            dim: look.dim,
            alpha: look.alpha,
            number: it.number,
            since_hit: look.since_hit,
            outer_fill: true,
        };
        skin::hit_circle(scene, ctx.assets, &piece);
    }

    /// Approach circles go on top of everything, as lazer proxies them.
    fn draw_approach(&self, scene: &mut Scene, i: usize, t: f64, ctx: &DrawCtx) {
        let o = &self.map.objects[i];
        // lazer: OsuModHidden hides the approach circles (not the first object's).
        if matches!(o.kind, HitObjectKind::Spinner(_)) || self.approach_hidden(i) {
            return;
        }
        let it = &self.items[i];
        let fate = self.head_fate(i, t, ctx);
        if let Some(look) = anim::circle_look_fate(t, o.start_time, fate, o.time_preempt, o.time_fade_in)
            && let Some(ap) = look.approach
        {
            crate::drawlog::object(if matches!(o.kind, HitObjectKind::Slider(_)) { "SliderHeadCircle" } else { "HitCircle" }, o.start_time);
            // lazer: DrawableHitCircle places both pieces inside ShakeContainer.
            let center = [it.pos[0] + self.shake_dx(i, t, ctx).unwrap_or(0.0), it.pos[1] + self.fail_drop(true)];
            let colour = self.fail_colour(it.colour);
            let approach = Approach { scale: ap.scale, alpha: ap.alpha * self.fail_alpha };
            if let Some(l) = ctx.legacy {
                l.approach_circle(scene, center, o.scale, colour, approach);
            } else {
                skin::approach_circle(scene, ctx.assets, center, o.scale, colour, approach);
            }
        }
    }

    fn draw_slider_body(&mut self, scene: &mut Scene, i: usize, t: f64, ctx: &DrawCtx) {
        let o = &self.map.objects[i];
        let HitObjectKind::Slider(s) = &o.kind else { return };
        // lazer: DrawableSlider.UpdateHitStateTransforms: `Body.FadeOut(40)` only when the head was hit.
        let head_hit = matches!(self.head_fate(i, t, ctx), Fate::Hit(_));
        let alpha = anim::slider_body_alpha(t, o.start_time, o.end_time, o.time_preempt, o.time_fade_in, head_hit, self.snaking_out)
            * anim::slider_out_alpha(t, o.end_time)
            * if self.map.mods.hidden { hidden::slider_body_alpha(t, o.start_time, o.end_time, o.time_preempt, o.time_fade_in) } else { 1.0 }
            * self.fail_alpha;
        if alpha <= 0.0 {
            return;
        }
        let completion = self.body_completion(i, s, t, ctx);
        let (a, b) = anim::snake_range(t, o.start_time, o.time_preempt, s.span_count(), s.span_at(completion), s.progress_at(completion), (self.snaking_in, self.snaking_out));
        // lazer: OsuModTraceable.applySliderState: `AccentColour = accent.Opacity(0)` (no body), `BorderColour = accent` (the combo colour).
        let traceable = self.traceable_hides(i);
        let shake = self.shake_dx(i, t, ctx);
        let fail_col = self.fail_colour(self.items[i].colour);
        let it = &mut self.items[i];
        // A shaking slider sends its path moved by the shake each frame; the frame after, the real path again.
        // Scene::slider_body caches the path on first use of an ID, even when new points
        // are supplied. Give each sampled pose a deterministic ID and path across retries.
        let slot = ((1.0 - self.fail_alpha) * FAIL_MESH_STEPS as f32).round() as u64;
        let id = SliderId(self.slider_id_base + i as u64 + slot * (self.map.objects.len() as u64 + 1));
        let p = slot as f32 / FAIL_MESH_STEPS as f32;
        let moving = shake.is_some() || slot > 0;
        let cached = it.last_drawn.wrapping_add(1) == self.frame && !moving && !it.shaken;
        it.shaken = moving;
        let stacked = it.stacked_path(s);
        let path: &[[f32; 2]] = if moving {
            self.shifted.clear();
            let dx = shake.unwrap_or_default();
            if p > 0.0 {
                // 25: the two slider bodies tip in opposite directions and fall more
                // slowly than their heads. Rotate the mesh around its chord midpoint.
                // shortcut: estimate the spin and body drop from Wave Island's two sliders.
                let end = s.path.position_at(1.0);
                let mid = [it.pos[0] + end.x * 0.5, it.pos[1] + end.y * 0.5];
                let (sin, cos) = (p * if end.y < 0.0 { -1.4 } else { 1.4 }).sin_cos();
                self.shifted.extend(stacked.points.iter().map(|q| {
                    let (x, y) = (q[0] - mid[0], q[1] - mid[1]);
                    [mid[0] + x * cos - y * sin, mid[1] + x * sin + y * cos + 55.0 * p * p]
                }));
            } else {
                self.shifted.extend(stacked.points.iter().map(|p| [p[0] + dx, p[1]]));
            }
            &self.shifted
        } else {
            &stacked.points
        };
        if let Some(l) = ctx.legacy {
            let points: &[[f32; 2]] = if cached { &[] } else { path };
            if crate::drawlog::on() {
                crate::drawlog::body(crate::drawlog::Body {
                    object: ("Slider", o.start_time),
                    radius: 64.0 * o.scale,
                    alpha,
                    range: (a as f32, b as f32),
                    vertices: visible_vertices(&stacked.points, &stacked.cum, a, b),
                });
            }
            l.slider_body(scene, id, points, o.scale, fail_col, anim::dim_at(t, o.start_time), alpha, (a as f32, b as f32), traceable);
            it.last_drawn = self.frame;
            return;
        }
        let (mut border, mut body) = skin::slider_colors(fail_col, anim::dim_at(t, o.start_time));
        if traceable {
            let dim = anim::dim_at(t, o.start_time);
            border = [fail_col[0] * dim, fail_col[1] * dim, fail_col[2] * dim, 1.0];
            body[3] = 0.0;
        }
        let radius = skin::slider_radius(o.scale);
        if cached {
            scene.slider_body_cached(id, radius, border, body, SLIDER_BORDER_FRACTION, alpha, a as f32, b as f32);
        } else {
            scene.slider_body(id, path, radius, border, body, SLIDER_BORDER_FRACTION, alpha, a as f32, b as f32);
        }
        it.last_drawn = self.frame;
    }

    fn draw_spinner(&self, scene: &mut Scene, i: usize, t: f64, ctx: &DrawCtx) {
        let o = &self.map.objects[i];
        let HitObjectKind::Spinner(sp) = &o.kind else { return };
        let alpha = anim::spinner_alpha(t, o.start_time, o.end_time, o.time_preempt)
            * if self.map.mods.hidden { hidden::spinner_alpha(t, o.end_time, o.time_preempt) } else { 1.0 }
            * self.fail_alpha;
        if alpha <= 0.0 {
            return;
        }
        let (disc, centre) = anim::spinner_scales(t, o.start_time, o.end_time, o.time_preempt);
        let look = ctx.judge.spinner(i);
        let (rotation, progress, tracking, spm, bonus) = match look {
            Some(l) => (f64::from(l.rotation), f64::from(l.progress), f64::from(l.tracking), l.spm, l.bonus),
            None => {
                let (rotation, progress) = spinner_state(o, sp, t);
                let (spm, bonus) = auto_spinner_readout(o, sp, t);
                // lazer: ArgonSpinnerDisc tracking interpolation (Interpolation.Damp, base 0.985 per ms), always
                // on for the auto spinner once it has started.
                (rotation, progress, if t < o.start_time { 0.0 } else { 1.0 - 0.985f64.powf(t - o.start_time) }, spm, bonus)
            }
        };
        crate::drawlog::object("Spinner", o.start_time);
        if let Some(l) = ctx.legacy {
            let a = SpinnerArgs {
                t,
                start: o.start_time,
                end: o.end_time,
                fade_in: o.time_fade_in,
                rotation: rotation as f32,
                progress: progress as f32,
                seed: i as u32,
                index: i,
                hide_approach: self.map.mods.hidden,
                spm,
                bonus,
                completed_at: look.and_then(|l| l.completed_at),
                spin_fade: look.and_then(|l| l.spin_fade),
                flash: look.and_then(|l| l.flash),
                result_at: look.and_then(|l| l.result_at),
                judged: look.is_some(),
            };
            l.spinner(scene, &a);
            return;
        }
        let piece = SpinnerPiece {
            center: self.items[i].pos,
            disc_scale: disc,
            centre_scale: centre,
            rotation: rotation as f32,
            ambient: (std::f64::consts::PI * anim::progress(t, o.end_time, 320.0)) as f32,
            progress: progress as f32,
            tracking: tracking as f32,
            alpha,
        };
        skin::spinner(scene, &piece);
    }

    /// lazer: DrawableSlider.cs DrawableSlider.load (the order of the parts), UpdateAfterChildren, UpdateHitStateTransforms
    fn draw_slider_parts(&self, scene: &mut Scene, i: usize, t: f64, ctx: &DrawCtx) {
        let o = &self.map.objects[i];
        let HitObjectKind::Slider(s) = &o.kind else { return };
        let it = &self.items[i];
        let out = anim::slider_out_alpha(t, o.end_time) * self.fail_alpha;
        if out <= 0.0 {
            return;
        }
        let scale = o.scale;
        let stack = o.stack_offset();
        let dx = self.shake_dx(i, t, ctx).unwrap_or(0.0);
        let dim = anim::dim_at(t, o.start_time);
        let completion = self.body_completion(i, s, t, ctx);
        let (snake_a, snake_b) = anim::snake_range(t, o.start_time, o.time_preempt, s.span_count(), s.span_at(completion), s.progress_at(completion), (self.snaking_in, self.snaking_out));

        // Ticks, then repeats, then the head, as in DrawableSlider's container order. Only nested objects
        // that can be on screen are visited: `nested` is sorted by start time.
        let upto = s.nested.partition_point(|n| n.start_time <= t);
        let last_tick = s.nested[..upto]
            .iter()
            .rev()
            .find(|n| matches!(n.kind, NestedKind::Tick | NestedKind::Repeat))
            .map(|n| n.start_time);
        let lo = s.nested.partition_point(|n| n.start_time < t - 300.0);
        let hi = s.nested.partition_point(|n| n.start_time <= t + it.nested_preempt);
        for (off, n) in s.nested[lo..hi.max(lo)].iter().enumerate() {
            let appear = (n.start_time - n.time_preempt).max(o.start_time - o.time_preempt);
            let fate = self.nested_fate(i, lo + off, n.start_time, t, ctx);
            match n.kind {
                NestedKind::Tick => {
                    if let Some((alpha, k)) = anim::tick_look_fate(t, appear, n.start_time, fate) {
                        let p = [n.position.x + stack.x + dx, n.position.y + stack.y + self.fail_drop(false)];
                        let hd = if self.map.mods.hidden { hidden::tick_alpha(t, n.start_time, n.time_preempt) } else { 1.0 };
                        skin::slider_tick(scene, p, scale, k, self.fail_colour(it.colour), alpha * out * hd);
                    }
                }
                NestedKind::Repeat => {
                    self.draw_repeat(scene, ctx, i, s, n.span_index, fate, appear, t, (snake_a, snake_b), dim, out);
                }
                NestedKind::Head | NestedKind::Tail => {}
            }
        }

        // Head circle: no dark outer fill under a slider head.
        let head_fate = self.head_fate(i, t, ctx);
        if let Some(look) = self.circle_look(o, t, head_fate, self.head_fade_in(o, s)).filter(|_| !self.traceable_hides(i)) {
            let piece = CirclePiece {
                center: [it.pos[0] + dx, it.pos[1] + self.fail_drop(true)],
                scale,
                accent: self.fail_colour(it.colour),
                dim: look.dim,
                // lazer: DrawableSliderHead : DrawableHitCircle, whose hit state fades the whole drawable over 60 ms (Out) with hit animations off.
                alpha: look.alpha * out * self.hidden_head(o, s, t) * anim::hit_root_fade(look.since_hit, self.hit_animations),
                number: it.number,
                since_hit: look.since_hit,
                outer_fill: false,
            };
            skin::hit_circle(scene, ctx.assets, &piece);
        }

        // Ball and follow circle.
        let mut ball = self.ball_pos(i, s, t);
        ball[1] += self.fail_drop(false);
        let follow = match ctx.judge.follow(i, t) {
            Follow::Ideal => anim::follow_look(t, o.start_time, o.end_time, last_tick),
            Follow::Anim { scale, alpha } => Some((scale, alpha)).filter(|f| f.1 > 0.002),
        };
        if let Some((fs, fa)) = follow {
            skin::follow_circle(scene, ball, scale, fs, self.fail_colour(it.colour), fa * out);
        }
        let ba = anim::ball_alpha(t, o.start_time, o.end_time) * out;
        if ba > 0.0 {
            let icon = anim::out_elastic_half(anim::progress(t, o.start_time, 200.0)) as f32;
            skin::slider_ball(scene, ball, scale, self.fail_colour(it.colour), self.ball_angle(i, s, t, o), icon, ba);
        }
    }

    /// The parts of a slider drawn with a legacy skin, back to front as lazer's DrawableSlider orders them: the tail
    /// circle (proxied beneath the ticks), the ticks, the repeats' end circles, the head circle, then the overlay
    /// layer (reverse arrows, then the head's overlay and number), the follow circle and the ball.
    /// lazer: DrawableSlider.cs DrawableSlider.load (the order of the parts), UpdateAfterChildren, UpdateHitStateTransforms
    fn draw_slider_parts_legacy(&self, scene: &mut Scene, i: usize, t: f64, ctx: &DrawCtx) {
        let Some(l) = ctx.legacy else { return };
        let o = &self.map.objects[i];
        let HitObjectKind::Slider(s) = &o.kind else { return };
        let it = &self.items[i];
        let out = anim::slider_out_alpha(t, o.end_time) * self.fail_alpha;
        if out <= 0.0 {
            return;
        }
        let scale = o.scale;
        let stack = o.stack_offset();
        let dim = anim::dim_at(t, o.start_time);
        let completion = self.body_completion(i, s, t, ctx);
        let snake = anim::snake_range(t, o.start_time, o.time_preempt, s.span_count(), s.span_at(completion), s.progress_at(completion), (self.snaking_in, self.snaking_out));
        let upto = s.nested.partition_point(|n| n.start_time <= t);
        let lo = s.nested.partition_point(|n| n.start_time < t - 300.0);
        let hi = s.nested.partition_point(|n| n.start_time <= t + it.nested_preempt).max(lo);
        let dx = self.shake_dx(i, t, ctx).unwrap_or(0.0);
        let pos_of = |n: &osu_core::SliderNested| [n.position.x + stack.x + dx, n.position.y + stack.y + self.fail_drop(false)];

        for (off, n) in s.nested[lo..hi].iter().enumerate() {
            if n.kind == NestedKind::Tail {
                self.end_piece(scene, ctx, i, lo + off, t, n.start_time, n.time_preempt, n.span_index, false, pos_of(n), dim, out);
            }
        }
        for (off, n) in s.nested[lo..hi].iter().enumerate() {
            if n.kind != NestedKind::Tick {
                continue;
            }
            let appear = (n.start_time - n.time_preempt).max(o.start_time - o.time_preempt);
            let fate = self.nested_fate(i, lo + off, n.start_time, t, ctx);
            if let Some((alpha, k)) = anim::tick_look_fate(t, appear, n.start_time, fate) {
                let hd = if self.map.mods.hidden { hidden::tick_alpha(t, n.start_time, n.time_preempt) } else { 1.0 };
                crate::drawlog::object("SliderTick", n.start_time);
                l.score_point(scene, pos_of(n), scale, k, alpha * out * hd);
            }
        }
        for (off, n) in s.nested[lo..hi].iter().enumerate() {
            if n.kind == NestedKind::Repeat {
                self.end_piece(scene, ctx, i, lo + off, t, n.start_time, n.time_preempt, n.span_index, true, pos_of(n), dim, out);
            }
        }

        // The head circle; the overlay layer of it goes in front of the arrows.
        let head_fate = self.head_fate(i, t, ctx);
        // lazer: Traceable hides the head's `CirclePiece` (the circle, overlay and number), not the approach circle nor the arrows.
        let head = self.circle_look(o, t, head_fate, self.head_fade_in(o, s)).filter(|_| !self.traceable_hides(i)).map(|look| PieceArgs {
            center: [it.pos[0] + dx, it.pos[1] + self.fail_drop(true)],
            scale,
            accent: self.fail_colour(it.colour),
            dim: look.dim,
            alpha: look.alpha * self.hidden_head(o, s, t) * self.fail_alpha,
            hidden: self.hidden_head(o, s, t),
            fade: out,
            since_hit: look.since_hit,
            hit_animations: self.hit_animations,
            number: Some(it.number),
            kiai: self.kiai,
        });
        crate::drawlog::object("SliderHeadCircle", o.start_time);
        if let Some(p) = &head {
            l.circle_back(scene, &l.head, p);
        }
        for (off, n) in s.nested[lo..hi].iter().enumerate() {
            if n.kind == NestedKind::Repeat {
                let appear = (n.start_time - n.time_preempt).max(o.start_time - o.time_preempt);
                let fate = self.nested_fate(i, lo + off, n.start_time, t, ctx);
                self.draw_repeat(scene, ctx, i, s, n.span_index, fate, appear, t, snake, dim, out);
            }
        }
        crate::drawlog::object("SliderHeadCircle", o.start_time);
        if let Some(p) = &head {
            l.circle_front(scene, &l.head, p);
        }

        // Follow circle and ball. lazer: DrawableSliderBall holds both; the ball shows from the slider's start.
        if t >= o.start_time {
            let mut ball = self.ball_pos(i, s, t);
            ball[1] += self.fail_drop(false);
            let follow = match ctx.judge.follow_events(i) {
                Some(ev) => legacy::follow_state(ev.iter().copied(), t, o.end_time),
                None => {
                    // Everybody tracks perfectly: pressed at the start, every tick and repeat hit on time, ended at the end.
                    let ticks = s.nested[..upto].iter().filter(|n| matches!(n.kind, NestedKind::Tick | NestedKind::Repeat)).map(|n| FollowEvent::Tick(n.start_time));
                    let events = std::iter::once(FollowEvent::Press(o.start_time)).chain(ticks).chain(std::iter::once(FollowEvent::End(o.end_time)));
                    legacy::follow_state(events, t, o.end_time)
                }
            };
            // lazer: the ball and follow circle animations (SkinnableTextureAnimation) play from the slider's
            // `AnimationStartTime` = `StartTime - TimePreempt` (IAnimationTimeReference), not from its start time.
            crate::drawlog::object("Slider", o.start_time);
            l.ball(scene, ball, scale, self.ball_angle(i, s, t, o), t - (o.start_time - o.time_preempt), s.velocity, self.fail_colour(it.colour), follow, out, t < o.end_time);
        }
    }

    /// A slider's tail circle or a repeat's end circle (lazer: `LegacyMainCirclePiece("sliderendcircle", false)`).
    /// Before its result it fades in once the body has snaked there (`ApplyRepeatFadeIn`); a hit explodes it like
    /// a circle (a repeat's drawable also fades out over `min(300, span)`), a miss fades it out.
    /// lazer: DrawableSliderTail.cs DrawableSliderTail and DrawableSliderRepeat.cs DrawableSliderRepeat: UpdateInitialTransforms, UpdateHitStateTransforms
    #[allow(clippy::too_many_arguments)]
    fn end_piece(
        &self,
        scene: &mut Scene,
        ctx: &DrawCtx,
        i: usize,
        k: usize,
        t: f64,
        start_time: f64,
        time_preempt: f64,
        span_index: i32,
        is_repeat: bool,
        center: [f32; 2],
        dim: f32,
        out: f32,
    ) {
        let Some(l) = ctx.legacy else { return };
        // lazer: Traceable hides a tail (`applyCirclePieceState(sliderTail)`) and a repeat's `CirclePiece` (the arrow is drawn apart).
        if self.traceable_hides(i) {
            return;
        }
        let o = &self.map.objects[i];
        let HitObjectKind::Slider(s) = &o.kind else { return };
        let appear = (start_time - time_preempt).max(o.start_time - o.time_preempt);
        if t < appear {
            return;
        }
        // lazer: ApplyRepeatFadeIn: the first end waits for the snaking body (only when snaking in is on), later ones fade over `min(span, TimeFadeIn)`,
        // and SliderEndCircle.ApplyDefaultsToSelf gives those `TimeFadeIn = 0`: they show at once.
        let fade_time = if span_index > 0 { 0.0 } else { o.time_fade_in };
        let delay = if span_index > 0 || !self.snaking_in { 0.0 } else { o.time_preempt / 3.0 };
        let hidden = self.hidden_head(o, s, t);
        let alpha = anim::progress(t, appear + delay, fade_time) as f32 * hidden;
        let (mut since_hit, mut fade) = (None, 1.0f32);
        let fate = self.nested_fate(i, k, start_time, t, ctx);
        // lazer: DrawableSlider.DimmablePieces lists the tail piece itself (a DHO: DrawableOsuHitObject.applyDimToDrawableHitObject),
        // while the repeats are dimmed as a container with the slider's own ramp. PROVEN on linear.osu, repeat_sliders.osu and
        // spinner_heavy.osu (docs/lazer-port-gameplay-diff.md): the tail's ramp starts `P - 400` ms after the tail's own lifetime
        // start (`start - TimePreempt`), P being the slider's preempt, and it is white once it has its result.
        // lazer: a tail that gets its result before its own time (the slider tail leniency: `TryJudgeNestedObject` accepts it 36 ms early, so an
        // autoplay tail is judged at about `start - 31`) runs `ApplyCustomUpdateState` -> `applyDim` at that moment: dim from the result until its own
        // time, white after. A tail judged at its own time or later is never re-dimmed (PROVEN: oracle `ui-tree player --mods CL --replay
        // linear.CL.mixed.frames.json`: tails judged at offset -30.7 and -31.4 are dim in their last 31 ms, tails judged at offset 0, missed or hit,
        // are white).
        let dim = if is_repeat {
            dim
        } else {
            match fate {
                Fate::Hit(h) | Fate::Miss(h) if t < start_time && h < start_time => 195.0 / 255.0,
                Fate::Pending => anim::dim_at(t, start_time - time_preempt + o.time_preempt),
                _ => 1.0,
            }
        };
        match fate {
            Fate::Pending => {}
            Fate::Hit(h) => {
                since_hit = Some(t - h);
                if is_repeat {
                    fade = 1.0 - anim::out_quad(anim::progress(t, h, s.span_duration.min(300.0))) as f32;
                }
            }
            Fate::Miss(m) => {
                let dur = if is_repeat { s.span_duration.min(300.0) } else { anim::MISS_FADE };
                fade = 1.0 - anim::progress(t, m, dur) as f32;
            }
        }
        // lazer: DrawableSliderTail fades its whole drawable over 60 ms (Out) on a hit with hit animations off; a repeat has no such fade (its own hit fade is `fade` above).
        let p = PieceArgs { center, scale: o.scale, accent: self.fail_colour(self.items[i].colour), dim, alpha, hidden, fade: fade * out, since_hit, hit_animations: self.hit_animations || is_repeat, number: None, kiai: self.kiai };
        crate::drawlog::object(if is_repeat { "SliderRepeat" } else { "SliderTailCircle" }, start_time);
        l.circle(scene, &l.tail, &p);
    }

    /// Direction the ball moves in (radians).
    /// lazer: DrawableSliderBall.UpdateProgress: the direction from the curve 0.1 distance units ahead back to 0.1 behind the completion
    /// (`CurvePositionAt` of the whole slider, so it folds at repeats), `Rotation = -90 - atan2(diff.X, diff.Y)`; a diff shorter than 0.01 leaves
    /// the previous rotation, here the one a little earlier on the slider.
    fn ball_angle(&self, _i: usize, s: &Slider, t: f64, _o: &HitObject) -> f32 {
        let check = 0.1 / s.path.distance();
        let mut p = s.completion_at_time(t);
        for _ in 0..200 {
            let a = s.curve_position_at(p.min(1.0 - check));
            let b = s.curve_position_at((p + check).min(1.0));
            let (dx, dy) = (a.x - b.x, a.y - b.y);
            if dx.hypot(dy) >= 0.01 {
                return (-90.0 - f64::from(dx).atan2(f64::from(dy)).to_degrees()).to_radians() as f32;
            }
            if p <= 0.0 {
                break;
            }
            p = (p - 2.0 * check).max(0.0);
        }
        0.0
    }

    /// lazer: DrawableSliderRepeat.cs DrawableSliderRepeat.UpdateHitStateTransforms, UpdateSnakingPosition
    #[allow(clippy::too_many_arguments)]
    fn draw_repeat(
        &self,
        scene: &mut Scene,
        ctx: &DrawCtx,
        i: usize,
        s: &Slider,
        repeat_index: i32,
        fate: Fate,
        appear: f64,
        t: f64,
        snake: (f64, f64),
        dim: f32,
        out: f32,
    ) {
        let o = &self.map.objects[i];
        let it = &self.items[i];
        if t < appear {
            return;
        }
        let at_end = repeat_index % 2 == 0;
        let waiting = anim::arrow_alpha(t, appear, repeat_index, o.time_preempt, s.span_duration, self.snaking_in);
        let (alpha, pulse, whole) = match fate {
            Fate::Pending => (waiting, anim::arrow_pulse(t, appear), 1.0),
            Fate::Hit(h) => match anim::arrow_hit(t, h, s.span_duration) {
                Some((a, k)) => (a, 1.0, k),
                None => return,
            },
            // lazer: DrawableSliderRepeat `ArmedState.Miss`: `FadeOut(min(300, SpanDuration))`, linear.
            Fate::Miss(m) => {
                let dur = s.span_duration.min(300.0);
                if t >= m + dur {
                    return;
                }
                (waiting * (1.0 - anim::progress(t, m, dur)) as f32, 1.0, 1.0)
            }
        };
        // lazer: DrawableSliderRepeat.UpdateSnakingPosition. The arrow sits on the snaked end of the body
        // until it is hit, then stays where it was (the whole path by then).
        let (a, b) = if fate == Fate::Pending { snake } else { (0.0, 1.0) };
        let frac = if at_end { b } else { a };
        let p = s.path.position_at(frac);
        let pos = [it.pos[0] + p.x, it.pos[1] + p.y];
        let angle = self.arrow_angle(it, s, at_end, (a, b), pos);
        let pos = [pos[0] + self.shake_dx(i, t, ctx).unwrap_or(0.0), pos[1] + self.fail_drop(false)];
        if let Some(l) = ctx.legacy {
            let hit = if let Fate::Hit(h) = fate { Some(h) } else { None };
            if crate::drawlog::on()
                && let Some(n) = s.nested.iter().find(|n| n.kind == NestedKind::Repeat && n.span_index == repeat_index)
            {
                crate::drawlog::object("SliderRepeat", n.start_time);
            }
            l.reverse_arrow(scene, pos, o.scale, angle, t, appear, hit, s.span_duration, self.fail_colour(it.colour), dim, alpha * out);
            return;
        }
        skin::reverse_arrow(scene, ctx.assets, pos, o.scale, angle, pulse, whole, self.fail_colour(it.colour), dim, alpha * out);
    }

    /// lazer: DrawableSliderRepeat.UpdateSnakingPosition, aim rotation. The curve is the visible part of
    /// the path (`range` as path fractions): its vertices are the interpolated ends and every path vertex in
    /// between. From the arrow's own end, the first vertex that is not (almost) at the arrow's position is the
    /// one it points at. The smoothing lazer applies to the rotation over a few frames is left out.
    fn arrow_angle(&self, it: &Item, s: &Slider, at_end: bool, range: (f64, f64), pos: [f32; 2]) -> f32 {
        let stacked = it.stacked_path(s);
        let total = stacked.cum.last().copied().unwrap_or(0.0);
        let d0 = range.0.clamp(0.0, 1.0) * total;
        let d1 = range.1.clamp(0.0, 1.0) * total;
        let far = |v: [f32; 2]| (v[0] - pos[0]).abs() > 1e-3 || (v[1] - pos[1]).abs() > 1e-3;
        let first = stacked.cum.partition_point(|&c| c < d0);
        let past = stacked.cum.partition_point(|&c| c <= d1);
        let mut aim: Option<[f32; 2]> = None;
        if at_end {
            for k in (first..past).rev() {
                if far(stacked.points[k]) {
                    aim = Some(stacked.points[k]);
                    break;
                }
            }
            if aim.is_none() {
                let q = s.path.position_at(range.0);
                aim = Some([it.pos[0] + q.x, it.pos[1] + q.y]);
            }
        } else {
            for &point in stacked.points.iter().take(past).skip(first) {
                if far(point) {
                    aim = Some(point);
                    break;
                }
            }
            if aim.is_none() {
                let q = s.path.position_at(range.1);
                aim = Some([it.pos[0] + q.x, it.pos[1] + q.y]);
            }
        }
        match aim {
            Some(q) => (q[1] - pos[1]).atan2(q[0] - pos[0]),
            None => 0.0,
        }
    }

    /// Where the judgement of an object is drawn. lazer: DrawableOsuJudgement.Apply puts it on the judged
    /// object: a circle, a slider head, a spinner.
    fn judgement_pos(&self, i: usize) -> [f32; 2] {
        self.items[i].pos
    }

    fn draw_rings(&self, scene: &mut Scene, i: usize, t: f64, ctx: &DrawCtx) {
        let Some(r) = ctx.judge.result(i) else { return };
        if ctx.legacy.is_some() || r.time_ms > t || r.skipped {
            return;
        }
        skin::judgement_rings(scene, self.judgement_pos(i), self.map.objects[i].scale, r.kind, t - r.time_ms, i as u32);
    }

    /// lazer: DrawableOsuJudgement.cs DrawableOsuJudgement.Apply, ApplyHitAnimations
    fn draw_judgement_text(&self, scene: &mut Scene, i: usize, t: f64, ctx: &DrawCtx) {
        let o = &self.map.objects[i];
        // lazer: the Classic mod's `NoSliderHeadAccuracy` (`ClassicSliderBehaviour`): the slider's own result shows on its tail; a head that was
        // missed is a `LargeTickMiss` (the small mark), a head that was hit shows nothing.
        let classic_slider = matches!(o.kind, HitObjectKind::Slider(_)) && self.map.mods.classic.is_some_and(|c| c.no_slider_head_accuracy);
        if classic_slider {
            self.draw_classic_slider_judgement(scene, i, t, ctx);
            return;
        }
        if let Some(l) = ctx.legacy {
            // The popup shows what the judge counted: a slider's judgement is its head's (lazer's default slider behaviour), shown where
            // the head was hit; stable's end-of-slider popup would show a result that is not the one scored.
            let (kind, time, pos) = match ctx.judge.result(i) {
                Some(r) if r.time_ms <= t && !r.skipped => (r.kind, r.time_ms, self.judgement_pos(i)),
                _ => return,
            };
            // lazer: DrawableOsuJudgement.ApplyHitAnimations: the lighting is behind the judgement and only a hit lights.
            crate::drawlog::about(o.start_time);
            if kind != Judgement::Miss {
                l.lighting(scene, pos, o.scale, self.fail_colour(self.items[i].colour), t - time);
            }
            if let Some(set) = l.judgement_set(kind) {
                l.judgement(scene, set, pos, o.scale, kind == Judgement::Miss, false, t - time, i as u32);
            }
            return;
        }
        let Some(r) = ctx.judge.result(i) else { return };
        if r.time_ms > t || r.skipped {
            return;
        }
        if let Some(j) = skin::judgement_text(self.judgement_pos(i), o.scale, r.kind, t - r.time_ms) {
            // lazer: ArgonJudgementPiece text: Torus Bold 20, 5 px between characters, additive.
            skin::text_centered(scene, ctx.assets, j.pos, 20.0 * j.scale, 5.0 * j.scale, j.color, r.kind.text());
        }
    }

    /// A slider's judgements with the Classic mod's `NoSliderHeadAccuracy`: the slider's own result on its tail, and the mark of a missed head.
    /// lazer: DrawableSlider.DisplayResult / DrawableOsuJudgement.Apply (a slider's judgement sits on its tail circle).
    fn draw_classic_slider_judgement(&self, scene: &mut Scene, i: usize, t: f64, ctx: &DrawCtx) {
        let o = &self.map.objects[i];
        let HitObjectKind::Slider(s) = &o.kind else { return };
        let stack = o.stack_offset();
        if let Some(r) = ctx.judge.slider_result(i).filter(|r| r.time_ms <= t && !r.skipped) {
            let tail = s.nested.last().expect("a slider has a tail");
            let pos = [tail.position.x + stack.x, tail.position.y + stack.y];
            if let Some(l) = ctx.legacy {
                crate::drawlog::about(o.start_time);
                if r.kind != Judgement::Miss {
                    l.lighting(scene, pos, o.scale, self.fail_colour(self.items[i].colour), t - r.time_ms);
                }
                if let Some(set) = l.judgement_set(r.kind) {
                    l.judgement(scene, set, pos, o.scale, r.kind == Judgement::Miss, false, t - r.time_ms, i as u32);
                }
            } else if let Some(j) = skin::judgement_text(pos, o.scale, r.kind, t - r.time_ms) {
                skin::text_centered(scene, ctx.assets, j.pos, 20.0 * j.scale, 5.0 * j.scale, j.color, r.kind.text());
            }
        }
        // A missed head is a LargeTickMiss, drawn like a missed tick.
        if let Some(r) = ctx.judge.result(i).filter(|r| r.kind == Judgement::Miss && r.time_ms <= t && !r.skipped) {
            let pos = self.judgement_pos(i);
            if let Some(l) = ctx.legacy {
                if let Some(set) = l.tick_miss.as_ref() {
                    crate::drawlog::about(o.start_time);
                    l.judgement(scene, set, pos, o.scale, false, true, t - r.time_ms, (i * 31) as u32);
                }
            } else {
                skin::slider_part_miss(scene, pos, o.scale, false, t - r.time_ms);
            }
        }
    }

    /// The small marks of missed ticks, repeats and tails. lazer: OsuArgonSkinTransformer maps `LargeTickMiss`
    /// and `IgnoreMiss` to ArgonJudgementPieceSliderTickMiss; hits of those parts show nothing, and the
    /// slider itself shows no result (DrawableSlider.DisplayResult is `ClassicSliderBehaviour`, off).
    /// lazer: OsuPlayfield.cs OsuPlayfield.onNewResult (the judgements of nested slider objects)
    fn draw_part_misses(&self, scene: &mut Scene, i: usize, t: f64, ctx: &DrawCtx) {
        let o = &self.map.objects[i];
        let HitObjectKind::Slider(s) = &o.kind else { return };
        let lo = s.nested.partition_point(|n| n.start_time < t - 700.0);
        let hi = s.nested.partition_point(|n| n.start_time <= t + 50.0);
        let stack = o.stack_offset();
        let classic_tail = self.map.mods.classic.is_some_and(|c| c.no_slider_head_accuracy);
        for (off, n) in s.nested[lo..hi.max(lo)].iter().enumerate() {
            if n.kind == NestedKind::Head {
                continue;
            }
            // lazer: OsuPlayfield's JudgementPooler holds no SmallTickHit/SmallTickMiss: with the Classic mod's `ClassicSliderBehaviour` the tail is
            // judged by `LegacyTailJudgement` (SmallTick*), `judgementPooler.Get` answers null and no mark is shown (PROVEN: oracle `mods-cl-skin`).
            if n.kind == NestedKind::Tail && classic_tail {
                continue;
            }
            let Some(m) = ctx.judge.nested(i, lo + off, n.start_time) else { continue };
            if m.hit || m.time_ms > t {
                continue;
            }
            let pos = [n.position.x + stack.x, n.position.y + stack.y];
            if let Some(l) = ctx.legacy {
                let set = if n.kind == NestedKind::Tail { l.end_miss.as_ref() } else { l.tick_miss.as_ref() };
                if let Some(set) = set {
                    crate::drawlog::about(n.start_time);
                    l.judgement(scene, set, pos, o.scale, false, true, t - m.time_ms, (i * 31 + lo + off) as u32);
                }
                continue;
            }
            skin::slider_part_miss(scene, pos, o.scale, n.kind == NestedKind::Tail, t - m.time_ms);
        }
    }

    /// lazer: FollowPointRenderer and FollowPointConnection. One connection from each object to the next
    /// (by start time) unless the next starts a new combo or either is a spinner; points every 32 px that
    /// slide in over 400 ms and fade out again as the next object nears.
    fn draw_follow_points(&self, scene: &mut Scene, t: f64, ctx: &DrawCtx) {
        let objs = &self.map.objects;
        if objs.len() < 2 {
            return;
        }
        // A connection lives from at most 800 ms before the start object ends until 400 ms after the next
        // object starts. `start_time` is sorted, so both ends are searched.
        let lo = objs.partition_point(|o| o.start_time + FOLLOW_FADE < t).saturating_sub(1);
        let hi = objs.partition_point(|o| o.start_time <= t + FOLLOW_PREEMPT);
        for i in lo..hi.min(objs.len() - 1) {
            let (a, b) = (&objs[i], &objs[i + 1]);
            if b.new_combo || a.is_spinner() || b.is_spinner() {
                continue;
            }
            let sp = self.items[i].end_pos;
            let ep = self.items[i + 1].pos;
            let (dx, dy) = (ep[0] - sp[0], ep[1] - sp[1]);
            let distance = dx.hypot(dy) as i32;
            if distance <= 0 {
                continue;
            }
            let rotation = dy.atan2(dx);
            let start_time = a.end_time;
            let duration = b.start_time - start_time;
            let preempt = FOLLOW_PREEMPT * (a.time_preempt / PREEMPT_MIN).min(1.0);
            let mut d = (FOLLOW_SPACING as f32 * 1.5) as i32;
            while d < distance - FOLLOW_SPACING {
                let fraction = d as f32 / distance as f32;
                let fade_out = start_time + f64::from(fraction) * duration;
                let fade_in = fade_out - preempt;
                d += FOLLOW_SPACING;
                if t < fade_in || t >= fade_out + FOLLOW_FADE {
                    continue;
                }
                let k_in = anim::progress(t, fade_in, FOLLOW_FADE);
                let k_out = anim::progress(t, fade_out, FOLLOW_FADE);
                let alpha = (k_in.min(1.0 - k_out)) as f32 * self.fail_alpha;
                let m = anim::out_quad(k_in) as f32;
                let from = fraction - 0.1;
                let f = from + (fraction - from) * m;
                let pos = [sp[0] + f * dx, sp[1] + f * dy + self.fail_drop(true)];
                let sc = b.scale * (1.5 + (1.0 - 1.5) * m);
                crate::drawlog::clear();
                match ctx.legacy {
                    // lazer: the animation runs on its own clock, from when the point appears.
                    Some(l) => l.follow_point(scene, pos, rotation, sc, alpha, t - fade_in),
                    None => skin::follow_point(scene, pos, rotation, sc, alpha),
                }
            }
        }
    }
}

/// The part of a slider path that shows when path fractions `a` to `b` are visible: the interpolated ends and every
/// vertex in between (for the fixture's record of what was drawn).
fn visible_vertices(points: &[[f32; 2]], cum: &[f64], a: f64, b: f64) -> Vec<[f32; 2]> {
    let total = cum.last().copied().unwrap_or(0.0);
    if points.is_empty() || total <= 0.0 {
        return points.to_vec();
    }
    let at = |d: f64| -> [f32; 2] {
        let k = cum.partition_point(|&c| c < d).clamp(1, points.len() - 1);
        let (c0, c1) = (cum[k - 1], cum[k]);
        let f = if c1 > c0 { ((d - c0) / (c1 - c0)).clamp(0.0, 1.0) as f32 } else { 0.0 };
        [points[k - 1][0] + (points[k][0] - points[k - 1][0]) * f, points[k - 1][1] + (points[k][1] - points[k - 1][1]) * f]
    };
    let (d0, d1) = (a.clamp(0.0, 1.0) * total, b.clamp(0.0, 1.0) * total);
    let mut v = vec![at(d0)];
    v.extend(points.iter().zip(cum).filter(|(_, c)| **c > d0 && **c < d1).map(|(p, _)| *p));
    v.push(at(d1));
    v
}

/// Auto spinner state at `t`: `(rotation in radians, progress 0..1)`.
/// `// shortcut:` stand-in for the player's spinning (and for lazer's SpinnerRotationTracker): it spins
/// fast enough to finish at 70 % of the duration, at most 480 rpm.
pub fn spinner_state(o: &HitObject, sp: &Spinner, t: f64) -> (f64, f64) {
    let dur = (o.end_time - o.start_time).max(1.0);
    let rate = (sp.spins_required.max(1) as f64 / (0.7 * dur)).min(MAX_SPIN_REV_PER_MS);
    let revs = (t.clamp(o.start_time, o.end_time) - o.start_time) * rate;
    let progress = if sp.spins_required == 0 { 1.0 } else { (revs / sp.spins_required as f64).min(1.0) };
    (revs * std::f64::consts::TAU, progress)
}

/// The rpm panel number and bonus counter event of the stand-in auto spinner (`spinner_state`), for painters with no
/// judge. It spins at a constant rate, so lazer's rate reading (`SpinnerSpmCalculator`) is that rate from the first
/// sample on, and each completed spin is one change of `completedFullSpins`.
/// `// shortcut:` as `spinner_state`: the real play (`PlayMode`) feeds the actual calculator and the judge's counts.
pub fn auto_spinner_readout(o: &HitObject, sp: &Spinner, t: f64) -> (f64, Option<SpinnerBonus>) {
    let dur = (o.end_time - o.start_time).max(1.0);
    let rate = (sp.spins_required.max(1) as f64 / (0.7 * dur)).min(MAX_SPIN_REV_PER_MS);
    let spm = if t > o.start_time { rate * 60_000.0 } else { 0.0 };
    if sp.ticks.is_empty() {
        return (spm, None);
    }
    let completed = ((t.clamp(o.start_time, o.end_time) - o.start_time) * rate) as i32;
    // lazer: DrawableSpinner.CurrentBonusScore and MaximumBonusScore.
    let per_tick = osu_judge::HitResult::LargeBonus.base_score() as i32;
    let score = per_tick * (completed - sp.spins_required_for_bonus()).clamp(0, sp.maximum_bonus_spins.max(0));
    let bonus = (score > 0).then(|| SpinnerBonus {
        time_ms: o.start_time + f64::from(completed) / rate,
        score,
        max: score == per_tick * sp.maximum_bonus_spins,
    });
    (spm, bonus)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::input::WatchMode;
    use osu_core::{load_playable, Mods};

    fn map(codes: &str) -> PlayableBeatmap {
        let p = crate::manifest_dir().join("../../reference/maps/catmull.osu");
        load_playable(&std::fs::read(p).expect("test map"), &Mods::from_codes(codes).unwrap()).unwrap()
    }

    #[test]
    fn stable_fail_arrow_falls_away_from_the_faster_head() {
        let mut pf = Playfield::new(map("NM"));
        assert_eq!(pf.fail_drop(false), 0.0);
        pf.fail_alpha = 0.5;
        let arrow = pf.fail_drop(false);
        assert!(pf.fail_drop(true) > arrow);
        // Halfway between empty health and dim, the arrow has dropped about 180 px at 1080p.
        assert!((arrow * 2.25 - 180.0).abs() < 10.0);
        pf.fail_alpha = 0.1;
        assert!(pf.fail_drop(false) > 2.0 * arrow);
        pf.fail_alpha = 1.0;
        assert_eq!(pf.fail_drop(true), 0.0);
    }

    #[test]
    fn fail_grey_runs_over_the_run_down() {
        // Saturation 1 at the fail, 0.55 at the stop (the measured ramp), full colour again after a restart
        // resets `fail_alpha` to 1.
        let mut pf = Playfield::new(map("NM"));
        let red: Color = [1.0, 0.0, 0.0, 1.0];
        assert_eq!(pf.fail_colour(red), red);
        pf.fail_alpha = 0.5;
        let mid = pf.fail_colour(red);
        assert!((mid[0] - (1.0 / 3.0 + (2.0 / 3.0) * 0.775)).abs() < 1e-6, "{mid:?}");
        assert!((mid[1] - (1.0 / 3.0 - (1.0 / 3.0) * 0.775)).abs() < 1e-6, "{mid:?}");
        assert_eq!(mid[3], 1.0, "alpha is the run-down's own fade, not the grey's");
        pf.fail_alpha = 0.0;
        let end = pf.fail_colour(red);
        assert!((end[0] - (1.0 / 3.0 + (2.0 / 3.0) * 0.55)).abs() < 1e-6, "{end:?}");
        pf.fail_alpha = 1.0;
        assert_eq!(pf.fail_colour(red), red);
    }

    #[test]
    fn lead_in_follows_lazer_start_rules() {
        // lazer: GameplayStartTime = start - max(2000, preempt); clock start = min(0, that).
        assert_eq!(lead_in_for(None, 0.0, None), 0.0);
        assert_eq!(lead_in_for(Some((10_000.0, 1200.0)), 0.0, None), 0.0);
        assert_eq!(lead_in_for(Some((1000.0, 1200.0)), 0.0, None), -1000.0);
        // A slow approach rate reaches past 2 s.
        assert_eq!(lead_in_for(Some((2500.0, 3000.0)), 0.0, None), -500.0);
        assert_eq!(lead_in_for(Some((1000.0, 3000.0)), 0.0, None), -2000.0);
        // AudioLeadIn only counts when it reaches earlier.
        assert_eq!(lead_in_for(Some((10_000.0, 1200.0)), 12_000.0, None), -2000.0);
        assert_eq!(lead_in_for(Some((10_000.0, 1200.0)), 5000.0, None), 0.0);
        assert_eq!(lead_in_for(Some((1000.0, 1200.0)), -5.0, None), -1000.0);
    }

    #[test]
    fn is_break_time_follows_the_break_tracker() {
        // catmull.osu (format v3: +24 ms) has breaks 74531 to 83800 and 126104 to 134270: the period ends 325 ms before the break does.
        let mut pf = Playfield::new(map("NM"));
        let (b_start, b_end) = (pf.map.breaks[0].start_time, pf.map.breaks[0].end_time);
        assert_eq!((b_start, b_end), (74_531.0, 83_800.0));
        let first = pf.map.objects[0].start_time;
        let preempt = pf.map.objects[0].time_preempt;
        let start = first - preempt.max(2000.0);
        assert!(pf.is_break_time(start - 1.0), "before the gameplay start");
        assert!(!pf.is_break_time(start), "from the gameplay start");
        assert!(!pf.is_break_time(b_start - 1.0));
        assert!(pf.is_break_time(b_start), "BreakPeriod start counts");
        assert!(pf.is_break_time(b_end - 325.0), "and its end, 325 ms early");
        assert!(!pf.is_break_time(b_end - 324.0), "out of the break `BREAK_FADE_DURATION` before it ends");
        assert!(pf.is_break_time(pf.end_ms()), "after the last object");
    }

    #[test]
    fn hidden_keeps_the_first_objects_approach_circle_only() {
        let hidden = Playfield::new(map("HD"));
        assert_eq!(hidden.first_adjustable, Some(0));
        assert!(!hidden.approach_hidden(0), "lazer: IncreaseFirstObjectVisibility keeps the first object's approach circle");
        assert!(hidden.approach_hidden(1) && hidden.approach_hidden(5));
        let plain = Playfield::new(map("NM"));
        assert!((0..6).all(|i| !plain.approach_hidden(i)));
        // Drawn: just after the first object appears, Hidden draws its approach circle.
        let m = map("HD");
        let t = m.objects[0].start_time - 100.0;
        let judge = WatchMode::new(&m);
        let assets = Assets::default();
        let ctx = DrawCtx { assets: &assets, judge: &judge, legacy: None };
        let (mut with, mut without) = (Scene::new(), Scene::new());
        let mut a = Playfield::new(m.clone());
        a.build_scene(&mut with, t, &ctx);
        let mut b = Playfield::new(m);
        b.first_adjustable = None;
        b.build_scene(&mut without, t, &ctx);
        assert!(with.len() > without.len(), "the approach circle of the first object is drawn: {} vs {} shapes", with.len(), without.len());
    }

    #[test]
    fn traceable_hides_circle_pieces_but_not_the_first_objects_or_the_approach_circles() {
        let m = map("NM");
        assert_eq!(Playfield::new(m.clone()).first_adjustable, Some(0));
        let judge = WatchMode::new(&m);
        let assets = Assets::default();
        let ctx = DrawCtx { assets: &assets, judge: &judge, legacy: None };
        let mut on = Playfield::new(m.clone());
        on.traceable = true;
        assert!(!on.traceable_hides(0), "IncreaseFirstObjectVisibility: ApplyIncreasedVisibilityState does nothing for Traceable");
        assert!(on.traceable_hides(1) && on.traceable_hides(5));
        assert!(!Playfield::new(m.clone()).traceable_hides(1));
        // a circle of the third object, in view: the traceable play draws its approach circle and nothing else of it
        let (i, o) = m.objects.iter().enumerate().skip(1).find(|(_, o)| matches!(o.kind, HitObjectKind::Circle)).expect("a circle");
        let t = o.start_time - o.time_preempt / 2.0;
        let count = |traceable: bool| {
            let mut pf = Playfield::new(m.clone());
            pf.traceable = traceable;
            let mut scene = Scene::new();
            pf.draw_circle(&mut scene, i, t, &ctx);
            let circle = scene.len();
            pf.draw_approach(&mut scene, i, t, &ctx);
            (circle, scene.len() - circle)
        };
        let (plain, traced) = (count(false), count(true));
        assert!(plain.0 > 0 && plain.1 > 0);
        assert_eq!(traced, (0, plain.1), "the circle piece is hidden, the approach circle stays");
    }

    #[test]
    fn live_sliders_list_the_tracked_slider_later_objects_first() {
        let m = map("NM");
        let judge = WatchMode::new(&m);
        let assets = Assets::default();
        let ctx = DrawCtx { assets: &assets, judge: &judge, legacy: None };
        let (i, o) = m.objects.iter().enumerate().find(|(_, o)| matches!(o.kind, HitObjectKind::Slider(_))).expect("a slider");
        let mut pf = Playfield::new(m.clone());
        let mut out = Vec::new();
        let mut scene = Scene::new();
        let before = o.start_time - 10.0;
        pf.build_scene(&mut scene, before, &ctx);
        pf.live_sliders(before, &ctx, &mut out);
        assert!(out.iter().any(|l| l.index == i && !l.tracking), "alive before its start, not tracked");
        let during = (o.start_time + o.end_time) / 2.0;
        pf.build_scene(&mut scene, during, &ctx);
        pf.live_sliders(during, &ctx, &mut out);
        assert!(out.iter().any(|l| l.index == i && l.tracking && l.start_time == o.start_time));
        assert!(out.windows(2).all(|w| w[0].index > w[1].index), "later objects first");
        let after = o.end_time + 1.0;
        pf.build_scene(&mut scene, after, &ctx);
        pf.live_sliders(after, &ctx, &mut out);
        assert!(out.iter().all(|l| l.index != i || !l.tracking), "not tracked after its end");
    }

    #[test]
    fn stacked_paths_are_lazy_and_legacy_prewarm_reuses_them() {
        let pf = Playfield::new(map("NM"));
        assert!(pf.items.iter().all(|it| it.path.get().is_none()));
        let jobs = pf.slider_jobs();
        assert!(!jobs.is_empty());
        for (id, points) in &jobs {
            let i = (id.0 - pf.slider_id_base) as usize;
            let o = &pf.map.objects[i];
            let HitObjectKind::Slider(s) = &o.kind else { panic!("job for a non-slider") };
            let pos = o.stacked_position();
            let expected: Vec<_> = s.path.calculated_path().iter().map(|p| [pos.x + p.x, pos.y + p.y]).collect();
            assert_eq!(points, &expected);
            let path = pf.items[i].path.get().unwrap();
            assert!(std::ptr::eq(path, pf.items[i].stacked_path(s)));
            assert_eq!(points.len(), path.cum.len());
        }
    }

    #[test]
    fn each_playfield_has_its_own_slider_mesh_ids() {
        let m = map("NM");
        let (a, b) = (Playfield::new(m.clone()), Playfield::new(m.clone()));
        let n = m.objects.len() as u64;
        assert!(a.slider_id_base + n <= b.slider_id_base || b.slider_id_base + n <= a.slider_id_base, "the id ranges do not overlap");
    }
}
