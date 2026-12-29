//! The playable beatmap: the objects lazer builds for osu!standard, with every value after mods.
//!
//! lazer: osu.Game.Rulesets.Osu/Objects/*.cs and the pipeline of
//! osu.Game/Beatmaps/WorkingBeatmap.cs `GetPlayableBeatmap`.

use rosu_map::section::metadata::Metadata as RosuMetadata;

use crate::difficulty::{
    calculate_scale_from_circle_size, difficulty_range_int, difficulty_range_of, Difficulty, HitWindows, CLEAR_RPM_RANGE,
    COMPLETE_RPM_RANGE, OBJECT_RADIUS, PREEMPT_MIN, PREEMPT_RANGE,
};
use crate::error::Error;
use crate::legacy::{self, BreakPeriod, LegacyBeatmap, LegacyKind};
use crate::mods::Mods;
use crate::path::SliderPath;
use crate::samples::{
    create_bonus_max_sample, create_hit_sample_info, create_sliding_samples, create_spinning_samples, create_tick_sample, HitSample,
    SampleName,
};
use crate::stacking::apply_stacking;
use crate::timing::ControlPoints;
use crate::vec2::Vec2;

/// Size of the osu! playfield. lazer: OsuPlayfield.BASE_SIZE.
pub const PLAYFIELD_SIZE: Vec2 = Vec2::new(512.0, 384.0);

/// Scoring distance with a speed-adjusted beat length of 1 second. lazer: OsuHitObject.BASE_SCORING_DISTANCE.
const BASE_SCORING_DISTANCE: f64 = 100.0;
/// Offset between stack levels, in scale-adjusted pixels. lazer: OsuHitObject.StackOffset.
const STACK_OFFSET_PER_LEVEL: f32 = -6.4;
/// Gap between spinner completion and the first bonus-awarding spin. lazer: Spinner.bonus_spins_gap.
const BONUS_SPINS_GAP: i32 = 2;
/// Slider tail leniency in lazer is applied by the drawable, not here; see SliderEventGenerator.TAIL_LENIENCY.
pub const TAIL_LENIENCY: f64 = -36.0;

/// Song and mapper information of the map.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Metadata {
    pub title: String,
    pub title_unicode: String,
    pub artist: String,
    pub artist_unicode: String,
    pub creator: String,
    /// Difficulty name (`Version:` in the file).
    pub version: String,
    pub source: String,
    pub tags: String,
    pub beatmap_id: i32,
    pub beatmap_set_id: i32,
    /// Audio file name, with `/` as separator.
    pub audio_file: String,
    /// Background image file name; empty when the map has none.
    pub background_file: String,
    /// Preview point in ms, or -1 when unset.
    pub preview_time: i32,
    pub audio_lead_in: f64,
    /// lazer: `Storyboard.EarliestEventTime` of the difficulty's own `[Events]`. `load_playable` reads it from the `.osu`
    /// alone; a play that also has the set's `.osb` overwrites it with `storyboard_start::earliest_event_time`.
    pub storyboard_start: Option<f64>,
}

/// What a nested slider object is.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum NestedKind {
    /// lazer: SliderHeadCircle.
    Head,
    /// lazer: SliderTick.
    Tick,
    /// lazer: SliderRepeat.
    Repeat,
    /// lazer: SliderTailCircle.
    Tail,
}

/// A head, tick, repeat or tail of a slider (lazer: `Slider.NestedHitObjects`).
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct SliderNested {
    pub kind: NestedKind,
    pub start_time: f64,
    /// Absolute playfield position, without stacking.
    pub position: Vec2,
    /// Head: 0. Tick: span of the tick. Repeat and tail: lazer's `RepeatIndex`.
    pub span_index: i32,
    pub span_start_time: f64,
    /// Progress along the path (0 to 1) the nested object sits at. Head 0, tail `span_count % 2`.
    pub path_progress: f64,
    pub time_preempt: f64,
    pub time_fade_in: f64,
}

/// lazer: Slider.
#[derive(Clone, Debug)]
pub struct Slider {
    pub path: SliderPath,
    /// Number of times the slider repeats (span count minus one).
    pub repeat_count: i32,
    /// lazer: SliderVelocityMultiplier, taken from the difficulty control point.
    pub slider_velocity_multiplier: f64,
    /// False when the map disables ticks for this slider (NaN beat length). Strict Tracking replaces the slider
    /// with a `StrictTrackingSlider`, whose default is true even when the inherited control point has NaN beat length.
    pub generate_ticks: bool,
    /// Extra tick spacing factor; maps older than version 8 use `1 / slider velocity`.
    pub tick_distance_multiplier: f64,
    /// Path distance travelled per ms. lazer: Slider.Velocity.
    pub velocity: f64,
    /// Distance between ticks; infinite when ticks are off. lazer: Slider.TickDistance.
    pub tick_distance: f64,
    /// Duration of one span in ms.
    pub span_duration: f64,
    pub start_time: f64,
    pub end_time: f64,
    /// Absolute end position without stacking. lazer: EndPosition.
    pub end_position: Vec2,
    /// Head, ticks, repeats and tail in lazer's order (sorted by start time).
    pub nested: Vec<SliderNested>,
    /// lazer: `NodeSamples`, one list per node (head, each repeat, tail), with the control points applied.
    pub node_samples: Vec<Vec<HitSample>>,
    /// lazer: `TailSamples`. The slider plays these itself when it ends, if its tail was hit.
    pub tail_samples: Vec<HitSample>,
    /// The sample every tick of the slider has (lazer: the slider's normal sample, renamed `slidertick`).
    pub tick_sample: Option<HitSample>,
    /// lazer: `CreateSlidingSamples()`: the loops that play while the slider is tracked.
    pub sliding_samples: Vec<HitSample>,
}

impl Slider {
    /// lazer: `SpanCount()`.
    pub fn span_count(&self) -> i32 {
        self.repeat_count + 1
    }

    /// The samples of `nested[index]` (lazer: the nested object's `Samples`): the head's are node 0, a
    /// repeat's are node `span_index + 1`, a tick has the slider's tick sample, and the tail has none
    /// (the slider plays [`Slider::tail_samples`] itself).
    pub fn nested_samples(&self, index: usize) -> &[HitSample] {
        let n = &self.nested[index];
        match n.kind {
            NestedKind::Head => &self.node_samples[0],
            NestedKind::Tick => self.tick_sample.as_slice(),
            NestedKind::Repeat => &self.node_samples[n.span_index as usize + 1],
            NestedKind::Tail => &[],
        }
    }

    /// lazer: Slider.Duration.
    pub fn duration(&self) -> f64 {
        self.end_time - self.start_time
    }

    /// lazer: SliderPath.PositionAt. Position along the path relative to the slider's start, for a path
    /// `progress` of 0 to 1. Does not allocate.
    pub fn position_at(&self, progress: f64) -> Vec2 {
        self.path.position_at(progress)
    }

    /// lazer: `ProgressAt`. Maps the completion of the whole slider (0 to 1 over its duration, repeats
    /// included) to the progress along the path (0 to 1), going back and forth over repeats.
    pub fn progress_at(&self, progress: f64) -> f64 {
        let mut p = progress * self.span_count() as f64 % 1.0;
        if self.span_at(progress) % 2 == 1 {
            p = 1.0 - p;
        }
        p
    }

    /// lazer: `SpanAt`. Which span (0 for the first run) a completion `progress` of 0 to 1 falls in.
    pub fn span_at(&self, progress: f64) -> i32 {
        (progress * self.span_count() as f64) as i32
    }

    /// lazer: `CurvePositionAt`. Path position (relative to the slider's start) at a completion `progress`.
    pub fn curve_position_at(&self, progress: f64) -> Vec2 {
        self.path.position_at(self.progress_at(progress))
    }

    /// Completion of the slider at `time` in ms: 0 at the start, 1 at the end, clamped.
    pub fn completion_at_time(&self, time: f64) -> f64 {
        ((time - self.start_time) / self.duration()).clamp(0.0, 1.0)
    }

    /// Path progress (0 to 1) at `time` in ms. lazer's drawable slider: `ProgressAt(clamp((t - start) / duration))`.
    pub fn progress_at_time(&self, time: f64) -> f64 {
        self.progress_at(self.completion_at_time(time))
    }

    /// Path position relative to the slider's start at `time` in ms. Does not allocate.
    pub fn position_at_time(&self, time: f64) -> Vec2 {
        self.path.position_at(self.progress_at_time(time))
    }
}

/// A spinner tick (lazer: SpinnerTick and SpinnerBonusTick).
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct SpinnerTick {
    pub start_time: f64,
    /// True for bonus ticks, which give bonus score only.
    pub bonus: bool,
}

/// lazer: Spinner.
#[derive(Clone, Debug)]
pub struct Spinner {
    pub duration: f64,
    pub spins_required: i32,
    pub maximum_bonus_spins: i32,
    pub ticks: Vec<SpinnerTick>,
    /// lazer: `CreateSpinningSamples()`: the loop that plays while the spinner is spun.
    pub spinning_samples: Vec<HitSample>,
    /// The sample of every bonus tick (lazer: `CreateHitSampleInfo("spinnerbonus")`).
    pub bonus_sample: HitSample,
    /// The sound of a spin completed after the last bonus tick (lazer: `SpinnerBonusMaxSampleInfo`).
    pub bonus_max_sample: HitSample,
}

impl Spinner {
    /// lazer: SpinsRequiredForBonus.
    pub fn spins_required_for_bonus(&self) -> i32 {
        self.spins_required + BONUS_SPINS_GAP
    }

    /// The samples of `ticks[index]`: a bonus tick has the bonus sample, a plain tick none.
    pub fn tick_samples(&self, index: usize) -> &[HitSample] {
        if self.ticks[index].bonus { std::slice::from_ref(&self.bonus_sample) } else { &[] }
    }
}

/// What a hit object is.
#[derive(Clone, Debug)]
pub enum HitObjectKind {
    Circle,
    Slider(Slider),
    Spinner(Spinner),
}

/// lazer: OsuHitObject (a hit circle, slider or spinner). Times are ms in map time (before any rate change).
#[derive(Clone, Debug)]
pub struct HitObject {
    pub start_time: f64,
    /// lazer: GetEndTime(). Equals `start_time` for circles.
    pub end_time: f64,
    /// Position without stacking. For spinners the playfield centre.
    pub position: Vec2,
    pub stack_height: i32,
    pub scale: f32,
    /// Time before `start_time` the object appears. lazer: TimePreempt.
    pub time_preempt: f64,
    /// Time the fade-in takes. lazer: TimeFadeIn.
    pub time_fade_in: f64,
    pub new_combo: bool,
    pub combo_offset: i32,
    pub combo_index: i32,
    pub combo_index_with_offsets: i32,
    pub index_in_combo: i32,
    pub last_in_combo: bool,
    /// Hit windows judging the object (a slider: its head circle). `None` for spinners.
    pub hit_windows: Option<HitWindows>,
    /// Whether the object lies in a kiai section.
    pub kiai: bool,
    /// lazer: `Samples`, with the control points applied. A circle plays them when hit; a spinner when it ends
    /// hit; a slider never plays them itself (its sliding, tick and tail sounds come from them).
    pub samples: Vec<HitSample>,
    pub kind: HitObjectKind,
}

impl HitObject {
    /// lazer: Radius.
    pub fn radius(&self) -> f64 {
        (OBJECT_RADIUS * self.scale) as f64
    }

    /// lazer: StackOffset. Spinners never stack.
    pub fn stack_offset(&self) -> Vec2 {
        match self.kind {
            HitObjectKind::Spinner(_) => Vec2::ZERO,
            _ => Vec2::splat(self.stack_height as f32 * self.scale * STACK_OFFSET_PER_LEVEL),
        }
    }

    /// lazer: StackedPosition.
    pub fn stacked_position(&self) -> Vec2 {
        self.position + self.stack_offset()
    }

    /// lazer: EndPosition (the slider's end; the position itself otherwise).
    pub fn end_position(&self) -> Vec2 {
        match &self.kind {
            HitObjectKind::Slider(s) => s.end_position,
            _ => self.position,
        }
    }

    /// lazer: StackedEndPosition.
    pub fn stacked_end_position(&self) -> Vec2 {
        self.end_position() + self.stack_offset()
    }

    pub fn is_spinner(&self) -> bool {
        matches!(self.kind, HitObjectKind::Spinner(_))
    }

    pub fn as_slider(&self) -> Option<&Slider> {
        match &self.kind {
            HitObjectKind::Slider(s) => Some(s),
            _ => None,
        }
    }
}

/// An osu!standard map as lazer plays it with a given set of mods.
#[derive(Clone, Debug)]
pub struct PlayableBeatmap {
    pub metadata: Metadata,
    /// The `.osu` format version of the file.
    pub format_version: i32,
    /// Difficulty after mods.
    pub difficulty: Difficulty,
    /// Difficulty as written in the file (after lazer's range limits, before mods).
    pub original_difficulty: Difficulty,
    pub stack_leniency: f32,
    /// Timing, slider velocity and kiai points.
    pub control_points: ControlPoints,
    pub breaks: Vec<BreakPeriod>,
    /// Combo colours from the map as RGB; empty when the map defines none.
    pub combo_colours: Vec<[u8; 3]>,
    /// Editor bookmarks in ms, in file order (duplicates and out-of-order values kept, as lazer
    /// decodes them). Seek targets for practice navigation; unaffected by mods or rate.
    /// lazer: Beatmap.Bookmarks.
    pub bookmarks: Vec<i32>,
    pub mods: Mods,
    pub objects: Vec<HitObject>,
}

/// Reads an `.osu` file and builds the playable objects for `mods`, as lazer does.
pub fn load_playable(osu_file: &[u8], mods: &Mods) -> Result<PlayableBeatmap, Error> {
    mods.check()?;
    check_has_content(osu_file)?;
    let raw: legacy::RawBeatmap = rosu_map::from_bytes(osu_file)?;
    let legacy = legacy::decode(raw).map_err(Error::Unsupported)?;
    let mut map = build(legacy, mods);
    map.metadata.storyboard_start = crate::storyboard_start::earliest_event_time(osu_file, None);
    Ok(map)
}

/// lazer: `Decoder.GetDecoder<Beatmap>` (reference/upstream/osu/osu.Game/Beatmaps/Formats/Decoder.cs):
/// a file with no non-blank line is rejected (`Unknown file format (no content)`). Any other first line
/// falls back to the legacy decoder (`LegacyBeatmapDecoder.Register`'s `SetFallbackDecoder`), which skips
/// what it does not know, as `rosu-map` does. A UTF-16 BOM is decoded the way the reader's encoding
/// detection does (rosu-map `reader/encoding.rs`).
fn check_has_content(osu_file: &[u8]) -> Result<(), Error> {
    let invalid = |msg: String| Error::Read(std::io::Error::new(std::io::ErrorKind::InvalidData, msg));
    let text: std::borrow::Cow<'_, str> = if osu_file.starts_with(&[0xFF, 0xFE]) {
        let units: Vec<u16> = osu_file[2..].as_chunks::<2>().0.iter().map(|c| u16::from_le_bytes(*c)).collect();
        std::borrow::Cow::Owned(String::from_utf16_lossy(&units))
    } else if osu_file.starts_with(&[0xFE, 0xFF]) {
        let units: Vec<u16> = osu_file[2..].as_chunks::<2>().0.iter().map(|c| u16::from_be_bytes(*c)).collect();
        std::borrow::Cow::Owned(String::from_utf16_lossy(&units))
    } else {
        // rosu-map decodes UTF-8 lossily (invalid bytes become U+FFFD, the map still parses)
        String::from_utf8_lossy(osu_file)
    };
    if text.chars().any(|c| !c.is_whitespace() && c != '\u{feff}') {
        Ok(())
    } else {
        Err(invalid("Unknown file format (no content)".into()))
    }
}

fn convert_metadata(m: &RosuMetadata, general: &rosu_map::section::general::General, background_file: String, preview_time: i32) -> Metadata {
    Metadata {
        title: m.title.clone(),
        title_unicode: m.title_unicode.clone(),
        artist: m.artist.clone(),
        artist_unicode: m.artist_unicode.clone(),
        creator: m.creator.clone(),
        version: m.version.clone(),
        source: m.source.clone(),
        tags: m.tags.clone(),
        beatmap_id: m.beatmap_id,
        beatmap_set_id: m.beatmap_set_id,
        audio_file: general.audio_file.clone(),
        background_file,
        preview_time,
        audio_lead_in: general.audio_lead_in,
        storyboard_start: None,
    }
}

/// lazer: LegacyRulesetExtensions.GetPrecisionAdjustedBeatLength for the osu! ruleset.
fn precision_adjusted_beat_length(slider_velocity_multiplier: f64, beat_length: f64) -> f64 {
    let slider_velocity_as_beat_length = -100.0 / slider_velocity_multiplier;
    let bpm_multiplier = if slider_velocity_as_beat_length < 0.0 {
        (-slider_velocity_as_beat_length as f32).clamp(10.0, 1000.0) as f64 / 100.0
    } else {
        1.0
    };
    beat_length * bpm_multiplier
}

/// WorkingBeatmap.GetPlayableBeatmap, for the osu! ruleset.
fn build(legacy: LegacyBeatmap, mods: &Mods) -> PlayableBeatmap {
    let original = Difficulty {
        cs: legacy.difficulty.circle_size,
        ar: legacy.difficulty.approach_rate,
        od: legacy.difficulty.overall_difficulty,
        hp: legacy.difficulty.hp_drain_rate,
        slider_multiplier: legacy.difficulty.slider_multiplier,
        slider_tick_rate: legacy.difficulty.slider_tick_rate,
    };

    // Apply difficulty mods.
    let mut difficulty = original;
    mods.apply_to_difficulty(&mut difficulty);

    let cp = &legacy.control_points;
    let version = legacy.format_version;
    let stack_leniency = legacy.general.stack_leniency;

    // lazer: OsuBeatmapConverter.ConvertHitObject.
    let mut objects: Vec<HitObject> = Vec::with_capacity(legacy.objects.len());
    for o in legacy.objects {
        let samples = o.samples;
        let kind = match o.kind {
            LegacyKind::Circle => HitObjectKind::Circle,
            LegacyKind::Slider { path, repeat_count } => {
                // lazer: Slider.PopulateNodeSamples: at least one list per node.
                let mut node_samples = o.node_samples;
                while node_samples.len() < repeat_count as usize + 2 {
                    node_samples.push(samples.iter().map(|s| s.with_name(s.name)).collect());
                }

                // lazer: LegacyBeatmapDecoder.applyDefaults
                let dp = cp.difficulty_point_at(o.start_time);
                HitObjectKind::Slider(Slider {
                    path,
                    repeat_count,
                    slider_velocity_multiplier: dp.slider_velocity,
                    generate_ticks: dp.generate_ticks,
                    // prior to v8, speed multipliers don't adjust for how many ticks are generated over the same distance.
                    tick_distance_multiplier: if version < 8 { 1.0 / dp.slider_velocity } else { 1.0 },
                    velocity: 0.0,
                    tick_distance: 0.0,
                    span_duration: 0.0,
                    start_time: o.start_time,
                    end_time: o.start_time,
                    end_position: o.position,
                    nested: Vec::new(),
                    tail_samples: node_samples[repeat_count as usize + 1].clone(),
                    node_samples,
                    tick_sample: create_tick_sample(&samples),
                    sliding_samples: create_sliding_samples(&samples),
                })
            }
            LegacyKind::Spinner { duration } => HitObjectKind::Spinner(Spinner {
                duration,
                spins_required: 1,
                maximum_bonus_spins: 1,
                ticks: Vec::new(),
                spinning_samples: create_spinning_samples(&samples),
                bonus_sample: create_hit_sample_info(&samples, SampleName::SpinnerBonus),
                bonus_max_sample: create_bonus_max_sample(&samples),
            }),
        };

        let end_time = match &kind {
            HitObjectKind::Spinner(s) => o.start_time + s.duration,
            _ => o.start_time,
        };

        objects.push(HitObject {
            start_time: o.start_time,
            end_time,
            position: o.position,
            stack_height: 0,
            scale: 1.0,
            time_preempt: 600.0,
            time_fade_in: 400.0,
            new_combo: o.new_combo,
            combo_offset: o.combo_offset,
            combo_index: 0,
            combo_index_with_offsets: 0,
            index_in_combo: 0,
            last_in_combo: false,
            hit_windows: None,
            kiai: false,
            samples,
            kind,
        });
    }

    // lazer: OsuModStrictTracking.ApplyToBeatmap. StrictTrackingSlider copies the slider's fields but not
    // GenerateTicks: the new slider keeps Slider.GenerateTicks's default true, even when the inherited
    // difficulty control point disabled ticks with a NaN beat length.
    if mods.assist.strict_tracking {
        for obj in objects.iter_mut() {
            if let HitObjectKind::Slider(s) = &mut obj.kind {
                s.generate_ticks = true;
            }
        }
    }

    // lazer: OsuBeatmapProcessor.PreProcess
    pre_process(&mut objects);

    // lazer: HitObject.ApplyDefaults
    for obj in objects.iter_mut() {
        apply_defaults(obj, cp, &difficulty);
    }

    // lazer: OsuModHardRock.ApplyToHitObject
    if mods.hard_rock {
        for obj in objects.iter_mut() {
            crate::generate::reflect_vertically(obj);
        }
    }

    // lazer: OsuModMirror.ApplyToHitObject
    if let Some(mirror) = &mods.mirror {
        for obj in objects.iter_mut() {
            crate::generate::apply_mirror(obj, mirror.reflection);
        }
    }

    // lazer: OsuBeatmapProcessor.PostProcess
    apply_stacking(&mut objects, version, stack_leniency);

    // lazer: OsuModHidden.ApplyToBeatmap
    if mods.hidden {
        for obj in objects.iter_mut() {
            apply_hidden_fade_in(obj);
        }
    }

    // lazer: OsuModRandom.ApplyToBeatmap
    if let Some(random) = &mods.random {
        crate::generate::apply_random(&mut objects, &legacy.control_points, random);
    }

    // lazer: OsuModTargetPractice.ApplyToBeatmap
    if let Some(tp) = &mods.target_practice {
        crate::generate::apply_target_practice(&mut objects, &legacy.control_points, &legacy.breaks, &difficulty, tp);
    }

    PlayableBeatmap {
        metadata: convert_metadata(&legacy.metadata, &legacy.general, legacy.background_file, legacy.preview_time),
        format_version: version,
        difficulty,
        original_difficulty: original,
        stack_leniency,
        control_points: legacy.control_points,
        breaks: legacy.breaks,
        combo_colours: legacy.combo_colours,
        bookmarks: legacy.bookmarks,
        mods: *mods,
        objects,
    }
}

/// lazer: OsuBeatmapProcessor.PreProcess + BeatmapProcessor.PreProcess + OsuHitObject.UpdateComboInformation.
fn pre_process(objects: &mut [HitObject]) {
    // For sanity, both the first hit object and the first one after a spinner start a new combo.
    let mut last_is_spinner: Option<bool> = None;
    for obj in objects.iter_mut() {
        if !obj.is_spinner() && last_is_spinner.is_none_or(|s| s) {
            obj.new_combo = true;
        }
        last_is_spinner = Some(obj.is_spinner());
    }

    for i in 0..objects.len() {
        let (index, index_with_offsets, in_combo, last_is_spinner) = if i == 0 {
            (0, 0, 0, None)
        } else {
            let l = &objects[i - 1];
            (l.combo_index, l.combo_index_with_offsets, l.index_in_combo + 1, Some(l.is_spinner()))
        };

        let (mut index, mut index_with_offsets, mut in_combo) = (index, index_with_offsets, in_combo);

        // For the purpose of combo colours, spinners never start a new combo even if they are flagged as doing so.
        if !objects[i].is_spinner() && (objects[i].new_combo || last_is_spinner.is_none_or(|s| s)) {
            in_combo = 0;
            index += 1;
            index_with_offsets += objects[i].combo_offset + 1;

            if i > 0 {
                objects[i - 1].last_in_combo = true;
            }
        }

        let o = &mut objects[i];
        o.combo_index = index;
        o.combo_index_with_offsets = index_with_offsets;
        o.index_in_combo = in_combo;
    }
}

/// lazer: OsuHitObject.ApplyDefaultsToSelf and the overrides of Slider, Spinner and the nested objects.
pub(crate) fn apply_defaults(obj: &mut HitObject, cp: &ControlPoints, d: &Difficulty) {
    // OsuHitObject / HitObject base.
    obj.kiai = cp.effect_point_at(obj.start_time + 1.0).kiai;
    obj.hit_windows = match obj.kind {
        HitObjectKind::Spinner(_) => None,
        _ => Some(HitWindows::for_overall_difficulty(d.od as f64)),
    };
    obj.time_preempt = difficulty_range_int(d.ar as f64, PREEMPT_RANGE) as f64;

    // Preempt time can go below 450ms (AR > 10 through mods). Extending the upper linear function keeps
    // circles fully faded in.
    obj.time_fade_in = 400.0 * f64::min(1.0, obj.time_preempt / PREEMPT_MIN);
    obj.scale = calculate_scale_from_circle_size(d.cs, true);

    let (start_time, position, base_preempt, base_fade_in) = (obj.start_time, obj.position, obj.time_preempt, obj.time_fade_in);

    match &mut obj.kind {
        HitObjectKind::Circle => {}

        HitObjectKind::Slider(s) => {
            let timing = cp.timing_point_at(start_time);

            s.velocity = BASE_SCORING_DISTANCE * d.slider_multiplier
                / precision_adjusted_beat_length(s.slider_velocity_multiplier, timing.beat_length);
            // WARNING: intentionally not `BASE_SCORING_DISTANCE * SliderMultiplier`, to keep stable's float error.
            let scoring_distance = s.velocity * timing.beat_length;

            s.tick_distance = if s.generate_ticks {
                scoring_distance / d.slider_tick_rate * s.tick_distance_multiplier
            } else {
                f64::INFINITY
            };

            s.start_time = start_time;
            s.end_time = start_time + s.span_count() as f64 * s.path.distance() / s.velocity;
            s.span_duration = (s.end_time - s.start_time) / s.span_count() as f64;
            obj.end_time = s.end_time;

            s.end_position = position + s.curve_position_at(1.0);
            s.nested = create_slider_nested(s, position, base_preempt, base_fade_in);
        }

        HitObjectKind::Spinner(s) => {
            // The average RPS required over the length of the spinner to clear the spinner.
            let min_rps = difficulty_range_of(d.od as f64, CLEAR_RPM_RANGE) / 60.0;
            // The RPS required over the length of the spinner to receive full score.
            let max_rps = difficulty_range_of(d.od as f64, COMPLETE_RPM_RANGE) / 60.0;

            let seconds_duration = s.duration / 1000.0;

            // Allow a 0.1ms floating point precision error in the calculation of the duration.
            const DURATION_ERROR: f64 = 0.0001;

            s.spins_required = (min_rps * seconds_duration + DURATION_ERROR) as i32;
            s.maximum_bonus_spins =
                0.max((max_rps * seconds_duration + DURATION_ERROR) as i32 - s.spins_required - BONUS_SPINS_GAP);

            let total_spins = s.maximum_bonus_spins + s.spins_required + BONUS_SPINS_GAP;
            let required_for_bonus = s.spins_required + BONUS_SPINS_GAP;
            s.ticks = (0..total_spins)
                .map(|i| SpinnerTick {
                    start_time: start_time + ((i + 1) as f32 / total_spins as f32) as f64 * s.duration,
                    bonus: i >= required_for_bonus,
                })
                .collect();
            obj.end_time = start_time + s.duration;
        }
    }
}

/// lazer: SliderEventType.
#[derive(Clone, Copy, PartialEq, Debug)]
enum SliderEventType {
    Tick,
    Head,
    Tail,
    Repeat,
}

/// lazer: SliderEventDescriptor (the legacy last tick is omitted: the osu! ruleset ignores it).
struct SliderEvent {
    kind: SliderEventType,
    time: f64,
    span_index: i32,
    span_start_time: f64,
    path_progress: f64,
}

/// lazer: SliderEventGenerator.Generate.
fn generate_slider_events(start_time: f64, span_duration: f64, velocity: f64, tick_distance: f64, total_distance: f64, span_count: i32) -> Vec<SliderEvent> {
    // A very lenient maximum length of a slider for ticks to be generated.
    const MAX_LENGTH: f64 = 100000.0;

    let length = f64::min(MAX_LENGTH, total_distance);
    let tick_distance = tick_distance.clamp(0.0, length);

    let min_distance_from_end = velocity * 10.0;

    let mut events = Vec::with_capacity(span_count as usize + 1);
    events.push(SliderEvent {
        kind: SliderEventType::Head,
        time: start_time,
        span_index: 0,
        span_start_time: start_time,
        path_progress: 0.0,
    });

    for span in 0..span_count {
        let span_start_time = start_time + span as f64 * span_duration;
        let reversed = span % 2 == 1;

        if tick_distance != 0.0 {
            let first_tick = events.len();
            let mut d = tick_distance;
            while d <= length {
                if d >= length - min_distance_from_end {
                    break;
                }

                // Always generate ticks from the start of the path rather than the span so ticks in repeat spans
                // are positioned identically to those in non-repeat spans.
                let path_progress = d / length;
                let time_progress = if reversed { 1.0 - path_progress } else { path_progress };

                events.push(SliderEvent {
                    kind: SliderEventType::Tick,
                    time: span_start_time + time_progress * span_duration,
                    span_index: span,
                    span_start_time,
                    path_progress,
                });

                d += tick_distance;
            }

            if reversed {
                // For repeat spans, ticks are returned in reverse-StartTime order.
                events[first_tick..].reverse();
            }
        }

        if span < span_count - 1 {
            events.push(SliderEvent {
                kind: SliderEventType::Repeat,
                time: span_start_time + span_duration,
                span_index: span,
                span_start_time: start_time + span as f64 * span_duration,
                path_progress: ((span + 1) % 2) as f64,
            });
        }
    }

    let total_duration = span_count as f64 * span_duration;

    events.push(SliderEvent {
        kind: SliderEventType::Tail,
        time: start_time + total_duration,
        span_index: span_count - 1,
        span_start_time: start_time + (span_count - 1) as f64 * span_duration,
        path_progress: (span_count % 2) as f64,
    });

    events
}

/// lazer: Slider.CreateNestedHitObjects, then HitObject.ApplyDefaults on every nested object.
/// `base_preempt` and `base_fade_in` are the values `OsuHitObject.ApplyDefaultsToSelf` computed from AR.
fn create_slider_nested(s: &Slider, position: Vec2, base_preempt: f64, base_fade_in: f64) -> Vec<SliderNested> {
    let events = generate_slider_events(s.start_time, s.span_duration, s.velocity, s.tick_distance, s.path.distance(), s.span_count());

    let mut nested: Vec<SliderNested> = Vec::with_capacity(events.len());

    for e in &events {
        match e.kind {
            SliderEventType::Tick => {
                // lazer: SliderTick.ApplyDefaultsToSelf
                let offset = if e.span_index > 0 {
                    // Adding 200 to include the offset stable used.
                    200.0
                } else {
                    base_preempt * 0.66f32 as f64
                };
                nested.push(SliderNested {
                    kind: NestedKind::Tick,
                    start_time: e.time,
                    position: position + s.path.position_at(e.path_progress),
                    span_index: e.span_index,
                    span_start_time: e.span_start_time,
                    path_progress: e.path_progress,
                    time_preempt: (e.time - e.span_start_time) / 2.0 + offset,
                    time_fade_in: base_fade_in,
                });
            }
            SliderEventType::Head => nested.push(SliderNested {
                kind: NestedKind::Head,
                start_time: e.time,
                position,
                span_index: e.span_index,
                span_start_time: e.span_start_time,
                path_progress: 0.0,
                time_preempt: base_preempt,
                time_fade_in: base_fade_in,
            }),
            SliderEventType::Tail => {
                let (preempt, fade) = end_circle_defaults(s, e.span_index, e.time, base_preempt, base_fade_in);
                nested.push(SliderNested {
                    kind: NestedKind::Tail,
                    start_time: e.time,
                    position: s.end_position,
                    span_index: e.span_index,
                    span_start_time: e.span_start_time,
                    path_progress: e.path_progress,
                    time_preempt: preempt,
                    time_fade_in: fade,
                });
            }
            SliderEventType::Repeat => {
                let start_time = s.start_time + (e.span_index + 1) as f64 * s.span_duration;
                let (preempt, fade) = end_circle_defaults(s, e.span_index, start_time, base_preempt, base_fade_in);
                nested.push(SliderNested {
                    kind: NestedKind::Repeat,
                    start_time,
                    position: position + s.path.position_at(e.path_progress),
                    span_index: e.span_index,
                    span_start_time: e.span_start_time,
                    path_progress: e.path_progress,
                    time_preempt: preempt,
                    time_fade_in: fade,
                });
            }
        }
    }

    // lazer: nestedHitObjects.Sort(by StartTime). Stable here; ties only occur for degenerate sliders.
    nested.sort_by(|a, b| a.start_time.total_cmp(&b.start_time));
    nested
}

/// lazer: SliderEndCircle.ApplyDefaultsToSelf. Returns (time_preempt, time_fade_in).
fn end_circle_defaults(s: &Slider, repeat_index: i32, start_time: f64, base_preempt: f64, base_fade_in: f64) -> (f64, f64) {
    if repeat_index > 0 {
        // Repeat points after the first span should appear behind the still-visible one, and the next end
        // circle appears exactly after the previous circle (on the same end) is hit.
        (s.span_duration * 2.0, 0.0)
    } else {
        // The first end circle should fade in with the slider.
        (base_preempt + (start_time - s.start_time), base_fade_in)
    }
}

/// lazer: OsuModHidden.ApplyToBeatmap (applyFadeInAdjustment).
fn apply_hidden_fade_in(obj: &mut HitObject) {
    const FADE_IN_DURATION_MULTIPLIER: f64 = 0.4;

    // Sliders retain their default TimeFadeIn to match Stable.
    if !matches!(obj.kind, HitObjectKind::Slider(_)) {
        obj.time_fade_in = obj.time_preempt * FADE_IN_DURATION_MULTIPLIER;
    }

    if let HitObjectKind::Slider(s) = &mut obj.kind {
        for n in s.nested.iter_mut() {
            n.time_fade_in = n.time_preempt * FADE_IN_DURATION_MULTIPLIER;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const MAP: &str = "osu file format v14

[General]
AudioFilename: a.mp3
StackLeniency: 0.7

[Metadata]
Title:T
Artist:A
Creator:C
Version:V

[Difficulty]
HPDrainRate:5
CircleSize:4
OverallDifficulty:8
ApproachRate:9
SliderMultiplier:1.4
SliderTickRate:1

[TimingPoints]
0,500,4,1,0,100,1,0

[HitObjects]
100,100,1000,5,0
200,100,1500,2,0,L|300:100,2,100
256,192,3000,12,0,4000
100,100,4500,1,0
";

    fn load(mods: &Mods) -> PlayableBeatmap {
        load_playable(MAP.as_bytes(), mods).unwrap()
    }

    /// lazer: `Decoder.GetDecoder<Beatmap>` rejects a file with no content; any other file goes to the
    /// legacy fallback decoder, so a missing or odd header still loads (an empty map when nothing parses).
    #[test]
    fn an_empty_file_is_rejected_and_a_headerless_one_falls_back() {
        for bytes in [&b""[..], b"\n\n", b"\xEF\xBB\xBF \n"] {
            let e = load_playable(bytes, &Mods::none()).expect_err("no content");
            assert!(e.to_string().contains("no content"), "{bytes:?}: {e}");
        }
        assert_eq!(load_playable(b"not a beatmap at all\n", &Mods::none()).unwrap().objects.len(), 0);
        let commented = format!("// exported by a tool\n{MAP}");
        assert_eq!(load_playable(commented.as_bytes(), &Mods::none()).unwrap().objects.len(), 4);
        // Blank lines and a UTF-8 BOM before the magic are fine (lazer's peek skips empty lines).
        let mut bom = vec![0xEF, 0xBB, 0xBF];
        bom.extend_from_slice(b"\n\n");
        bom.extend_from_slice(MAP.as_bytes());
        assert_eq!(load_playable(&bom, &Mods::none()).unwrap().objects.len(), 4);
        // A UTF-16LE file (BOM + 16-bit units) parses as the reader's encoding detection does.
        let mut utf16: Vec<u8> = vec![0xFF, 0xFE];
        for u in MAP.encode_utf16() {
            utf16.extend_from_slice(&u.to_le_bytes());
        }
        assert_eq!(load_playable(&utf16, &Mods::none()).unwrap().objects.len(), 4);
    }

    #[test]
    fn builds_circle_slider_spinner() {
        let b = load(&Mods::none());
        assert_eq!(b.objects.len(), 4);
        let c = &b.objects[0];
        assert_eq!(c.time_preempt, 600.0); // AR 9
        assert_eq!(c.time_fade_in, 400.0);
        assert!(c.new_combo);
        assert_eq!(c.combo_index, 1);
        assert_eq!(c.index_in_combo, 0);
        assert!(c.hit_windows.is_some());

        let s = b.objects[1].as_slider().unwrap();
        // velocity = 100 * 1.4 / 500 = 0.28 px/ms; 2 spans of 100 px -> 200/0.28 ms
        assert!((s.velocity - 0.28).abs() < 1e-12);
        assert_eq!(s.span_count(), 2);
        assert!((b.objects[1].end_time - (1500.0 + 200.0 / 0.28)).abs() < 1e-9);
        // Head, 1 repeat, tail, ticks: tick distance = 0.28 * 500 / 1 = 140 > 100 so none.
        let kinds: Vec<_> = s.nested.iter().map(|n| n.kind).collect();
        assert_eq!(kinds, vec![NestedKind::Head, NestedKind::Repeat, NestedKind::Tail]);
        assert_eq!(s.end_position, Vec2::new(200.0, 100.0)); // even span count ends where it started

        let sp = &b.objects[2];
        assert!(sp.hit_windows.is_none());
        assert!(sp.is_spinner());
        assert_eq!(sp.end_time, 4000.0);
        // The circle after a spinner starts a new combo.
        assert!(b.objects[3].new_combo);
        assert_eq!(b.objects[3].combo_index, 2);
    }

    #[test]
    fn hard_rock_flips_y_and_paths() {
        let b = load(&Mods::from_codes("HR").unwrap());
        assert_eq!(b.objects[0].position, Vec2::new(100.0, 284.0));
        let s = b.objects[1].as_slider().unwrap();
        assert_eq!(b.objects[1].position, Vec2::new(200.0, 284.0));
        // The path was a horizontal line: reflecting leaves it horizontal, and nested positions follow.
        assert_eq!(s.nested[1].position, Vec2::new(300.0, 284.0));
        // AR 9 * 1.4 = 12.6 -> 10: preempt 450.
        assert_eq!(b.objects[0].time_preempt, 450.0);
        assert_eq!(b.difficulty.ar, 10.0);
    }

    #[test]
    fn hidden_changes_fade_in_but_not_sliders() {
        let b = load(&Mods::from_codes("HD").unwrap());
        assert_eq!(b.objects[0].time_fade_in, 600.0 * 0.4);
        assert_eq!(b.objects[1].time_fade_in, 400.0);
        let s = b.objects[1].as_slider().unwrap();
        assert_eq!(s.nested[0].time_fade_in, s.nested[0].time_preempt * 0.4);
    }

    #[test]
    fn rate_mods_do_not_change_objects() {
        let a = load(&Mods::none());
        let b = load(&Mods::from_codes("DT").unwrap());
        assert_eq!(a.objects.len(), b.objects.len());
        for (x, y) in a.objects.iter().zip(&b.objects) {
            assert_eq!(x.start_time, y.start_time);
            assert_eq!(x.end_time, y.end_time);
            assert_eq!(x.time_preempt, y.time_preempt);
        }
    }

    #[test]
    fn slider_progress_handles_repeats() {
        let b = load(&Mods::none());
        let s = b.objects[1].as_slider().unwrap();
        assert_eq!(s.span_at(0.0), 0);
        assert_eq!(s.span_at(0.49), 0);
        assert_eq!(s.span_at(0.5), 1);
        assert_eq!(s.progress_at(0.25), 0.5);
        assert_eq!(s.progress_at(0.75), 0.5); // coming back
        assert_eq!(s.progress_at(0.5), 1.0);
        assert_eq!(s.position_at_time(1500.0), Vec2::new(0.0, 0.0));
        let mid = 1500.0 + b.objects[1].end_time - 1500.0;
        assert_eq!(s.position_at_time(mid), Vec2::ZERO);
    }

    #[test]
    fn spinner_spin_counts() {
        // OD 8: clear RPM = 150 + 75 * 0.6 = 195 -> 3.25 rps over 1 s -> 3 spins.
        // complete RPM = 380 + 50 * 0.6 = 410 -> 6.83 rps -> 6 spins; bonus = 6 - 3 - 2 = 1.
        let b = load(&Mods::none());
        match &b.objects[2].kind {
            HitObjectKind::Spinner(s) => {
                assert_eq!(s.spins_required, 3);
                assert_eq!(s.maximum_bonus_spins, 1);
                assert_eq!(s.spins_required_for_bonus(), 5);
                assert_eq!(s.ticks.len(), 6);
                assert!(!s.ticks[4].bonus && s.ticks[5].bonus);
                assert_eq!(s.ticks[5].start_time, 3000.0 + (6.0f32 / 6.0f32) as f64 * 1000.0);
            }
            _ => panic!(),
        }
    }

    #[test]
    fn tick_generation_matches_hand_derivation() {
        // Slider of 300 px, velocity 0.28 px/ms with 500 ms beats -> tick distance 140: ticks at 140 and 280;
        // 280 >= 300 - 0.28*10 = 297.2 is false so both stay.
        let map = MAP.replace("L|300:100,2,100", "L|500:100,1,300");
        let b = load_playable(map.as_bytes(), &Mods::none()).unwrap();
        let s = b.objects[1].as_slider().unwrap();
        let ticks: Vec<_> = s.nested.iter().filter(|n| n.kind == NestedKind::Tick).collect();
        assert_eq!(ticks.len(), 2);
        assert_eq!(s.tick_distance, 0.28 * 500.0);
        assert!((ticks[0].path_progress - 140.0 / 300.0).abs() < 1e-12);
        // 140 px along a straight 300 px path that starts at x = 200.
        assert!((ticks[0].position.x - 340.0).abs() < 1e-3 && (ticks[0].position.y - 100.0).abs() < 1e-3);
    }

    const NAN_TICK_SLIDER_MAP: &str = "osu file format v14

[General]
AudioFilename: a.mp3
StackLeniency: 0.7

[Metadata]
Title:T
Artist:A
Creator:C
Version:V

[Difficulty]
HPDrainRate:5
CircleSize:4
OverallDifficulty:8
ApproachRate:9
SliderMultiplier:1.4
SliderTickRate:1

[TimingPoints]
0,500,4,1,0,100,1,0
1000,NaN,4,1,0,100,0,0

[HitObjects]
100,100,1000,2,0,L|380:100,1,280
";

    fn nan_tick_slider(mods: &str) -> PlayableBeatmap {
        load_playable(NAN_TICK_SLIDER_MAP.as_bytes(), &Mods::from_codes(mods).unwrap()).unwrap()
    }

    #[test]
    fn no_mod_keeps_ticks_disabled_on_nan_inherited_control_point() {
        // lazer: LegacyBeatmapDecoder.handleTimingPoint sets GenerateTicks = !double.IsNaN(beatLength) on
        // the difficulty control point; OsuBeatmapConverter copies it to the slider.
        let b = nan_tick_slider("NM");
        let s = b.objects[0].as_slider().unwrap();
        assert!(!s.generate_ticks);
        assert!(s.tick_distance.is_infinite());
        assert_eq!(s.start_time, 1000.0);
        assert!((s.end_time - 2000.0).abs() < 1e-9);
        let kinds: Vec<_> = s.nested.iter().map(|n| n.kind).collect();
        assert_eq!(kinds, vec![NestedKind::Head, NestedKind::Tail]);
    }

    #[test]
    fn strict_tracking_resets_generate_ticks_to_default_true() {
        // lazer: OsuModStrictTracking.StrictTrackingSlider copies the slider's fields but not GenerateTicks,
        // so it stays at Slider.GenerateTicks's default true. On this 280 px line at 0.28 px/ms (500 ms beat,
        // 1.4 multiplier, tick rate 1), tick distance is 140 px and the tick is at 1000 + 500 = 1500 ms.
        let b = nan_tick_slider("ST");
        let s = b.objects[0].as_slider().unwrap();
        assert!(s.generate_ticks);
        assert!((s.tick_distance - 140.0).abs() < 1e-9);
        assert!((s.end_time - 2000.0).abs() < 1e-9);
        let kinds: Vec<_> = s.nested.iter().map(|n| n.kind).collect();
        assert_eq!(kinds, vec![NestedKind::Head, NestedKind::Tick, NestedKind::Tail]);
        let tick = &s.nested[1];
        assert!((tick.start_time - 1500.0).abs() < 1e-9);
        assert!((tick.path_progress - 0.5).abs() < 1e-12);
        assert!((tick.position.x - 240.0).abs() < 1e-3 && (tick.position.y - 100.0).abs() < 1e-3);
    }

    fn bookmarks_of(editor: &str) -> Vec<i32> {
        let map = format!(
            "osu file format v14\n\n[General]\nAudioFilename: a.mp3\n\n[Editor]\n{editor}\n\n[Metadata]\nTitle:T\nArtist:A\nCreator:C\nVersion:V\n\n[Difficulty]\nHPDrainRate:5\nCircleSize:4\nOverallDifficulty:8\nApproachRate:9\nSliderMultiplier:1.4\nSliderTickRate:1\n\n[TimingPoints]\n0,500,4,1,0,100,1,0\n\n[HitObjects]\n100,100,1000,5,0\n"
        );
        load_playable(map.as_bytes(), &Mods::none()).unwrap().bookmarks
    }

    #[test]
    fn bookmarks_follow_lazer_handle_editor() {
        // lazer: LegacyBeatmapDecoder.handleEditor: int.TryParse(NumberStyles.Integer) per comma token,
        // failures dropped; key matched exactly after trimming.
        assert_eq!(bookmarks_of("Bookmarks: 105,6420"), [105, 6420]);
        assert_eq!(bookmarks_of("Bookmarks: 1, 2 ,3"), [1, 2, 3]);
        assert_eq!(bookmarks_of("  Bookmarks  :  +5,-3"), [5, -3]);
        assert_eq!(bookmarks_of("Bookmarks: 7 // note"), [7]);
        // Malformed tokens (empty, decimal, overflow, junk, sign split from digits) are dropped.
        assert_eq!(bookmarks_of("Bookmarks: 1,abc,2.5,,9999999999999999999,+ 9,4"), [1, 4]);
        // A later colon stays in the value (SplitKeyVal splits with count 2): token "1:2" fails.
        assert_eq!(bookmarks_of("Bookmarks: 1:2,3"), [3]);
        // Case-sensitive key; a line without a colon has an empty value; other editor keys ignored.
        assert_eq!(bookmarks_of("bookmarks: 5"), Vec::<i32>::new());
        assert_eq!(bookmarks_of("Bookmarks"), Vec::<i32>::new());
        assert_eq!(bookmarks_of("Bookmarks:"), Vec::<i32>::new());
        assert_eq!(bookmarks_of("BeatDivisor: 4"), Vec::<i32>::new());
        // Order and duplicates are kept as written (lazer neither sorts nor dedups).
        assert_eq!(bookmarks_of("Bookmarks: 300,100,300,-50"), [300, 100, 300, -50]);
        // A second Bookmarks line replaces the first (assignment in handleEditor).
        assert_eq!(bookmarks_of("Bookmarks: 1,2\nBookmarks: 9"), [9]);
    }

    #[test]
    fn bookmarks_are_empty_without_an_editor_bookmarks_line() {
        // MAP has no [Editor] section.
        assert_eq!(load_playable(MAP.as_bytes(), &Mods::none()).unwrap().bookmarks, Vec::<i32>::new());
        // A Bookmarks line outside [Editor] is not read as one.
        let in_general = MAP.replace("AudioFilename: a.mp3", "AudioFilename: a.mp3\nBookmarks: 5");
        assert_eq!(load_playable(in_general.as_bytes(), &Mods::none()).unwrap().bookmarks, Vec::<i32>::new());
    }

    #[test]
    fn bookmarks_get_no_early_format_offset() {
        // lazer applies getOffsetTime to PreviewTime but not to Bookmarks in handleEditor.
        let map = MAP
            .replace("osu file format v14", "osu file format v3")
            .replace("AudioFilename: a.mp3", "AudioFilename: a.mp3\nPreviewTime: 1000")
            .replace("[Metadata]", "[Editor]\nBookmarks: 1000,2000\n\n[Metadata]");
        let b = load_playable(map.as_bytes(), &Mods::none()).unwrap();
        assert_eq!(b.bookmarks, [1000, 2000]);
        assert_eq!(b.metadata.preview_time, 1024); // +24 early-version offset, for contrast
    }

    #[test]
    fn reference_maps_keep_their_bookmarks() {
        let dir = crate::manifest_dir().join("../../reference/maps");
        let linear = std::fs::read(dir.join("linear.osu")).unwrap();
        assert_eq!(
            load_playable(&linear, &Mods::none()).unwrap().bookmarks,
            [105, 6420, 19052, 31683, 44315, 50631, 58526, 71157, 83789, 90094, 97999]
        );
        let old = std::fs::read(dir.join("old_v5.osu")).unwrap();
        assert_eq!(
            load_playable(&old, &Mods::none()).unwrap().bookmarks,
            [25154, 36447, 61331, 111269, 150181, 197209]
        );
    }
}
