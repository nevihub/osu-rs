//! Reading a `.osu` file into lazer's "decoded beatmap": what `LegacyBeatmapDecoder` produces
//! before any ruleset conversion.
//!
//! rosu-map reads the sections it reproduces faithfully (`[General]`, `[Metadata]`,
//! `[Difficulty]`, `[Events]`, `[Colours]`). `[TimingPoints]` and `[HitObjects]` are ported here
//! from lazer instead, because rosu-map differs in details that change numbers: old-format time
//! offset, coordinate clamping and truncation, spinner end time, control point value clamping
//! and the order in which same-time control points win.
//!
//! lazer: osu.Game/Beatmaps/Formats/LegacyBeatmapDecoder.cs, LegacyDecoder.cs and
//! osu.Game/Rulesets/Objects/Legacy/ConvertHitObjectParser.cs.

use std::fmt;

use rosu_map::section::colors::{Colors, ColorsState};
use rosu_map::section::difficulty::{Difficulty, DifficultyState};
use rosu_map::section::events::{Events, EventsState};
use rosu_map::section::general::{General, GameMode, GeneralState};
use rosu_map::section::metadata::{Metadata, MetadataState};
use rosu_map::{DecodeBeatmap, DecodeState};

use crate::path::{PathControlPoint, PathType, SliderPath};
use crate::samples::{
    convert_sound_type, read_custom_sample_banks, Bank, HitSample, SampleBankInfo, SamplePoint,
};
use crate::timing::{ControlPointBuilder, ControlPoints, TimingLine};
use crate::vec2::Vec2;

/// lazer: LegacyBeatmapDecoder.EARLY_VERSION_TIMING_OFFSET.
const EARLY_VERSION_TIMING_OFFSET: i32 = 24;
/// lazer: LegacyBeatmapEncoder.FIRST_LAZER_VERSION.
const FIRST_LAZER_VERSION: i32 = 128;
/// lazer: Parsing.MAX_COORDINATE_VALUE.
const MAX_COORDINATE_VALUE: f64 = 131072.0;
/// lazer: Parsing.MAX_PARSE_VALUE.
const MAX_PARSE_VALUE: f64 = i32::MAX as f64;
/// lazer: LegacyBeatmapDecoder.CONTROL_POINT_LENIENCY.
const CONTROL_POINT_LENIENCY: f64 = 5.0;
/// lazer: ConvertSlider.base_scoring_distance.
const CONVERT_SLIDER_BASE_SCORING_DISTANCE: f64 = 100.0;

/// A line that could not be read. Like lazer, the decoder skips the line and carries on.
#[derive(Debug)]
pub(crate) struct LineError(pub String);

impl fmt::Display for LineError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for LineError {}

fn err<T>(msg: impl Into<String>) -> Result<T, LineError> {
    Err(LineError(msg.into()))
}

// Keep the decoded lines together until the mode and timing points are known. rosu-map
// reuses its input buffer, so only offsets into our own text survive between callbacks.
#[derive(Default)]
struct ObjectLines {
    text: String,
    ends: Vec<usize>,
}

/// Raw sections, as rosu-map reads them, plus the unparsed timing point and hit object lines.
pub(crate) struct RawBeatmap {
    pub format_version: i32,
    pub general: General,
    pub metadata: Metadata,
    pub difficulty: Difficulty,
    pub events: Events,
    pub colors: Colors,
    /// lazer: Beatmap.Bookmarks, from the `[Editor]` `Bookmarks` line.
    pub bookmarks: Vec<i32>,
    pub timing_lines: Vec<String>,
    /// The `[General]` `SampleSet` (as a `LegacySampleBank` number) and `SampleVolume` in force when each
    /// timing line was read; same length as `timing_lines`.
    pub timing_defaults: Vec<(i32, i32)>,
    object_lines: ObjectLines,
}

pub(crate) struct RawState {
    format_version: i32,
    general: GeneralState,
    metadata: MetadataState,
    difficulty: DifficultyState,
    events: EventsState,
    colors: ColorsState,
    bookmarks: Vec<i32>,
    timing_lines: Vec<String>,
    timing_defaults: Vec<(i32, i32)>,
    object_lines: ObjectLines,
    default_sample_set: i32,
    default_sample_volume: i32,
}

impl DecodeState for RawState {
    fn create(version: i32) -> Self {
        Self {
            format_version: version,
            general: GeneralState::create(version),
            metadata: MetadataState::create(version),
            difficulty: DifficultyState::create(version),
            events: EventsState::create(version),
            colors: ColorsState::create(version),
            bookmarks: Vec::new(),
            timing_lines: Vec::new(),
            timing_defaults: Vec::new(),
            object_lines: ObjectLines::default(),
            // lazer: LegacyBeatmapDecoder.defaultSampleBank (None) and defaultSampleVolume.
            default_sample_set: 0,
            default_sample_volume: 100,
        }
    }
}

impl From<RawState> for RawBeatmap {
    fn from(s: RawState) -> Self {
        RawBeatmap {
            format_version: s.format_version,
            general: s.general,
            metadata: s.metadata,
            difficulty: s.difficulty.into(),
            events: s.events,
            colors: s.colors,
            bookmarks: s.bookmarks,
            timing_lines: s.timing_lines,
            timing_defaults: s.timing_defaults,
            object_lines: s.object_lines,
        }
    }
}

impl DecodeBeatmap for RawBeatmap {
    type Error = LineError;
    type State = RawState;

    fn parse_general(state: &mut RawState, line: &str) -> Result<(), LineError> {
        // lazer: LegacyBeatmapDecoder.handleGeneral reads SampleSet and SampleVolume itself. rosu-map parses
        // them differently (case, flag lists), so they are read here from the line.
        let stripped = strip_comments(line).trim();
        let (key, value) = match stripped.split_once(':') {
            Some((k, v)) => (k.trim(), v.trim()),
            None => (stripped, ""),
        };
        match key {
            "SampleSet" => {
                if let Ok(n) = parse_sample_bank_enum(value) {
                    state.default_sample_set = n;
                }
            }
            "SampleVolume" => {
                if let Ok(n) = parse_i32(value) {
                    state.default_sample_volume = n;
                }
            }
            _ => {}
        }

        General::parse_general(&mut state.general, line).map_err(|e| LineError(e.to_string()))
    }

    fn parse_editor(state: &mut RawState, line: &str) -> Result<(), LineError> {
        // lazer: LegacyBeatmapDecoder.handleEditor. Only `Bookmarks` is kept; the other editor
        // keys (VelocityPresets, DistanceSpacing, BeatDivisor, GridSize, TimelineZoom) are editor
        // settings this client does not use. rosu-map's own editor parse is not used because its
        // token parse rejects the whitespace `int.TryParse` (NumberStyles.Integer) allows.
        let stripped = strip_comments(line);
        let (key, value) = match stripped.split_once(':') {
            Some((k, v)) => (k.trim(), v.trim()),
            None => (stripped.trim(), ""),
        };
        if key == "Bookmarks" {
            // int.TryParse(v, NumberStyles.Integer): leading/trailing white and a leading sign are
            // allowed; anything else (empty, decimals, overflow) is dropped, never an error.
            // Assignment, not append: a second Bookmarks line replaces the first. No offset is
            // applied, unlike PreviewTime/breaks/timing points.
            state.bookmarks = value
                .split(',')
                .filter_map(|v| v.trim().parse::<i32>().ok())
                .collect();
        }
        Ok(())
    }

    fn parse_metadata(state: &mut RawState, line: &str) -> Result<(), LineError> {
        Metadata::parse_metadata(&mut state.metadata, line).map_err(|e| LineError(e.to_string()))
    }

    fn parse_difficulty(state: &mut RawState, line: &str) -> Result<(), LineError> {
        Difficulty::parse_difficulty(&mut state.difficulty, line).map_err(|e| LineError(e.to_string()))
    }

    fn parse_events(state: &mut RawState, line: &str) -> Result<(), LineError> {
        Events::parse_events(&mut state.events, line).map_err(|e| LineError(e.to_string()))
    }

    fn parse_timing_points(state: &mut RawState, line: &str) -> Result<(), LineError> {
        state.timing_lines.push(line.to_owned());
        state.timing_defaults.push((state.default_sample_set, state.default_sample_volume));
        Ok(())
    }

    fn parse_colors(state: &mut RawState, line: &str) -> Result<(), LineError> {
        Colors::parse_colors(&mut state.colors, line).map_err(|e| LineError(e.to_string()))
    }

    fn parse_hit_objects(state: &mut RawState, line: &str) -> Result<(), LineError> {
        state.object_lines.text.push_str(line);
        state.object_lines.ends.push(state.object_lines.text.len());
        Ok(())
    }

    fn parse_variables(_: &mut RawState, _: &str) -> Result<(), LineError> {
        Ok(())
    }

    fn parse_catch_the_beat(_: &mut RawState, _: &str) -> Result<(), LineError> {
        Ok(())
    }

    fn parse_mania(_: &mut RawState, _: &str) -> Result<(), LineError> {
        Ok(())
    }
}

/// lazer: `Enum.Parse<LegacySampleBank>(text)`: a number, or names (case-sensitive) joined with commas
/// whose values are combined with OR. Anything else throws, which skips the `[General]` line.
fn parse_sample_bank_enum(text: &str) -> Result<i32, LineError> {
    let text = text.trim();
    if text.is_empty() {
        return err("empty enum value");
    }
    if text.starts_with(|c: char| c.is_ascii_digit() || c == '-' || c == '+') {
        return text.parse::<i32>().map_err(|_| LineError(format!("bad enum number {text:?}")));
    }
    let mut value = 0;
    for token in text.split(',') {
        value |= match token.trim() {
            "None" => 0,
            "Normal" => 1,
            "Soft" => 2,
            "Drum" => 3,
            other => return err(format!("not a LegacySampleBank: {other:?}")),
        };
    }
    Ok(value)
}

/// lazer: LegacyDecoder.StripComments followed by TrimEnd.
fn strip_comments(line: &str) -> &str {
    match line.find("//") {
        Some(i) if i > 0 => &line[..i],
        _ => line,
    }
    .trim_end()
}

fn parse_f64_limit(s: &str, limit: f64, allow_nan: bool) -> Result<f64, LineError> {
    let v: f64 = s.trim().parse().map_err(|_| LineError(format!("not a number: {s:?}")))?;
    if v < -limit {
        return err("Value is too low");
    }
    if v > limit {
        return err("Value is too high");
    }
    if !allow_nan && v.is_nan() {
        return err("Not a number");
    }
    Ok(v)
}

fn parse_f32_limit(s: &str, limit: f32) -> Result<f32, LineError> {
    let v: f32 = s.trim().parse().map_err(|_| LineError(format!("not a number: {s:?}")))?;
    if v < -limit {
        return err("Value is too low");
    }
    if v > limit {
        return err("Value is too high");
    }
    if v.is_nan() {
        return err("Not a number");
    }
    Ok(v)
}

pub(crate) fn parse_i32(s: &str) -> Result<i32, LineError> {
    let v: i32 = s.trim().parse().map_err(|_| LineError(format!("not an integer: {s:?}")))?;
    if (v as f64) < -MAX_PARSE_VALUE || (v as f64) > MAX_PARSE_VALUE {
        return err("Value out of range");
    }
    Ok(v)
}

fn parse_f64(s: &str) -> Result<f64, LineError> {
    parse_f64_limit(s, MAX_PARSE_VALUE, false)
}

/// A break in play, with the old-format offset applied.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct BreakPeriod {
    pub start_time: f64,
    pub end_time: f64,
}

/// lazer: ConvertSlider / ConvertHitCircle / ConvertSpinner before conversion to the osu! ruleset.
pub(crate) enum LegacyKind {
    Circle,
    Slider { path: SliderPath, repeat_count: i32 },
    Spinner { duration: f64 },
}

pub(crate) struct LegacyObject {
    pub start_time: f64,
    pub position: Vec2,
    pub new_combo: bool,
    pub combo_offset: i32,
    pub kind: LegacyKind,
    /// lazer: HitObject.Samples. Straight from the line when parsed; with the control point applied after `decode`.
    pub samples: Vec<HitSample>,
    /// lazer: ConvertSlider.NodeSamples (empty for circles and spinners).
    pub node_samples: Vec<Vec<HitSample>>,
    /// lazer: ConvertSlider.Distance, the length of the path as the decoder's slider holds it (0 for other kinds).
    pub convert_distance: f64,
}

/// What lazer's `LegacyBeatmapDecoder` leaves behind for an osu! map.
pub(crate) struct LegacyBeatmap {
    pub format_version: i32,
    pub general: General,
    pub metadata: Metadata,
    /// Difficulty with lazer's range restrictions applied.
    pub difficulty: Difficulty,
    pub background_file: String,
    pub breaks: Vec<BreakPeriod>,
    pub combo_colours: Vec<[u8; 3]>,
    pub preview_time: i32,
    /// lazer: Beatmap.Bookmarks. File order and duplicates kept, as decoded; no offset applied.
    pub bookmarks: Vec<i32>,
    pub control_points: ControlPoints,
    pub objects: Vec<LegacyObject>,
}

/// lazer: LegacyBeatmapDecoder.ParseStreamInto, after the section lines were collected.
pub(crate) fn decode(raw: RawBeatmap) -> Result<LegacyBeatmap, String> {
    if raw.general.mode != GameMode::Osu {
        return Err(format!("beatmap is for game mode {:?}; only osu!standard is supported", raw.general.mode));
    }

    let version = raw.format_version;
    let offset: f64 = if version < 5 { EARLY_VERSION_TIMING_OFFSET as f64 } else { 0.0 };

    // [TimingPoints]
    let mut cp = ControlPointBuilder::default();
    for (line, &(default_set, default_volume)) in raw.timing_lines.iter().zip(&raw.timing_defaults) {
        let line = strip_comments(line);
        // A line that fails is skipped, as in lazer.
        let _ = parse_timing_line(&mut cp, line, offset, default_set, default_volume);
    }
    let control_points = cp.finish().deep_clone();

    // [Events]
    let breaks: Vec<BreakPeriod> = raw
        .events
        .breaks
        .iter()
        .map(|b| {
            let start = b.start_time + offset;
            let end = start.max(b.end_time + offset);
            BreakPeriod { start_time: start, end_time: end }
        })
        .collect();

    // [General]
    let preview_time = if raw.general.preview_time == -1 {
        -1
    } else {
        raw.general.preview_time + (offset as i32)
    };

    // [Difficulty]: lazer: applyDifficultyRestrictions.
    let mut d = raw.difficulty.clone();
    d.hp_drain_rate = d.hp_drain_rate.clamp(0.0, 10.0);
    d.circle_size = d.circle_size.clamp(0.0, 10.0);
    d.overall_difficulty = d.overall_difficulty.clamp(0.0, 10.0);
    d.approach_rate = d.approach_rate.clamp(0.0, 10.0);
    d.slider_multiplier = d.slider_multiplier.clamp(0.4, 3.6);
    d.slider_tick_rate = d.slider_tick_rate.clamp(0.5, 8.0);

    // [HitObjects]
    let mut parser = ObjectParser::new(version, offset);
    let mut objects = Vec::with_capacity(raw.object_lines.ends.len());
    let mut start = 0;
    for end in raw.object_lines.ends {
        let line = strip_comments(&raw.object_lines.text[start..end]);
        start = end;
        if let Ok(Some(o)) = parser.parse(line) {
            objects.push(o);
        }
    }

    // Objects may be out of order only in hand-edited files. Stable sort keeps parse order for ties.
    objects.sort_by(|a, b| a.start_time.total_cmp(&b.start_time));

    // lazer: applySamples.
    for o in objects.iter_mut() {
        apply_samples(o, &control_points, d.slider_multiplier);
    }

    // lazer: postProcessBreaks. The first object after each break starts a new combo.
    let mut current_break = 0usize;
    let mut force_new_combo = false;
    for h in objects.iter_mut() {
        while current_break < breaks.len() && breaks[current_break].end_time < h.start_time {
            force_new_combo = true;
            current_break += 1;
        }
        h.new_combo |= force_new_combo;
        force_new_combo = false;
    }

    let combo_colours = raw
        .colors
        .custom_combo_colors
        .iter()
        .take(8)
        .map(|c| [c.red(), c.green(), c.blue()])
        .collect();

    Ok(LegacyBeatmap {
        format_version: version,
        general: raw.general,
        metadata: raw.metadata,
        difficulty: d,
        background_file: raw.events.background_file,
        breaks,
        combo_colours,
        preview_time,
        bookmarks: raw.bookmarks,
        control_points,
        objects,
    })
}

/// lazer: LegacyBeatmapDecoder.handleTimingPoint.
fn parse_timing_line(cp: &mut ControlPointBuilder, line: &str, offset: f64, default_set: i32, default_volume: i32) -> Result<(), LineError> {
    let mut fields = line.split(',');
    let (Some(time), Some(beat_length)) = (fields.next(), fields.next()) else {
        return err("timing point needs a time and a beat length");
    };
    let time = parse_f64(time.trim())? + offset;

    // beatLength is allowed to be NaN to disable slider tick generation.
    let beat_length = parse_f64_limit(beat_length.trim(), MAX_PARSE_VALUE, true)?;

    let mut time_signature = 4;
    if let Some(signature) = fields.next() {
        let first = signature.chars().next().ok_or_else(|| LineError("empty time signature".into()))?;
        if first != '0' {
            time_signature = parse_i32(signature)?;
            if time_signature <= 0 {
                return err("time signature must be positive");
            }
        }
    }

    let sample_set = fields.next().map(parse_i32).transpose()?.unwrap_or(default_set);
    let custom_sample_bank = fields.next().map(parse_i32).transpose()?.unwrap_or(0);
    let sample_volume = fields.next().map(parse_i32).transpose()?.unwrap_or(default_volume);

    let mut timing_change = true;
    if let Some(change) = fields.next() {
        let first = change.chars().next().ok_or_else(|| LineError("empty timing change flag".into()))?;
        timing_change = first == '1';
    }

    let flags = fields.next().map(parse_i32).transpose()?.unwrap_or(0);
    let kiai = flags & 1 != 0;
    let omit_first_bar_line = flags & 8 != 0;

    // lazer: LegacySampleControlPoint. The volume bindable holds 0 to 100; `time` is filled in by the builder.
    let sample = SamplePoint {
        time,
        bank: Bank::from_sample_set(sample_set),
        volume: sample_volume.clamp(0, 100),
        custom_bank: custom_sample_bank,
    };

    cp.add_line(TimingLine { time, beat_length, time_signature, timing_change, kiai, omit_first_bar_line, sample })
        .map_err(LineError)
}

/// lazer: LegacyBeatmapDecoder.applySamples. Fills in what the object's own sample string left open from the
/// sample control point at the object (and at each slider node), looked up a little late
/// (`CONTROL_POINT_LENIENCY`).
fn apply_samples(o: &mut LegacyObject, cp: &ControlPoints, slider_multiplier: f64) {
    let start = o.start_time;

    match &o.kind {
        LegacyKind::Slider { repeat_count, .. } => {
            let point = cp.sample_point_at(start + CONTROL_POINT_LENIENCY + 1.0);
            for sample in &mut o.samples {
                *sample = sample.applied(&point);
            }

            // lazer: ConvertSlider.Velocity and .Duration, as they stand when the decoder applies samples.
            let timing = cp.timing_point_at(start);
            let multiplier = cp.difficulty_point_at(start).slider_velocity;
            let velocity = CONVERT_SLIDER_BASE_SCORING_DISTANCE * slider_multiplier * multiplier / timing.beat_length;
            let span_count = (*repeat_count + 1) as f64;
            let duration = span_count * o.convert_distance / velocity;

            for (i, node) in o.node_samples.iter_mut().enumerate() {
                let time = start + i as f64 * duration / span_count + CONTROL_POINT_LENIENCY;
                let point = cp.sample_point_at(time);
                for sample in node {
                    *sample = sample.applied(&point);
                }
            }
        }
        kind => {
            let end_time = match kind {
                LegacyKind::Spinner { duration } => start + duration,
                _ => start,
            };
            let point = cp.sample_point_at(end_time + CONTROL_POINT_LENIENCY);
            for sample in &mut o.samples {
                *sample = sample.applied(&point);
            }
        }
    }
}

struct ObjectParser {
    version: i32,
    offset: f64,
    first_object: bool,
    last_was_spinner: bool,
    path: PathBuffers,
}

impl ObjectParser {
    fn new(version: i32, offset: f64) -> Self {
        Self { version, offset, first_object: true, last_was_spinner: false, path: PathBuffers::default() }
    }

    /// lazer: ConvertHitObjectParser.Parse. `Ok(None)` for hold notes, which the osu! ruleset ignores.
    fn parse(&mut self, text: &str) -> Result<Option<LegacyObject>, LineError> {
        // lazer: `text.Split(',')`, indexed unchecked. Only fields 0..=10 are ever read, so they are pulled
        // into stack locals instead of a heap Vec (audit finding 9): `fN.is_some()` is exactly
        // `split.len() > N`, a trailing comma gives a present empty field (as `Split` does), and fields
        // past 10 are never looked at, so trailing extras stay ignored. Extracting slices cannot fail, so
        // pulling fields 5..=10 up front does not change which line errors first.
        let mut fields = text.split(',');
        let Some(f0) = fields.next() else { return err("hit object line has too few fields") };
        let Some(f1) = fields.next() else { return err("hit object line has too few fields") };
        let Some(f2) = fields.next() else { return err("hit object line has too few fields") };
        let Some(f3) = fields.next() else { return err("hit object line has too few fields") };
        let Some(f4) = fields.next() else { return err("hit object line has too few fields") };
        let f5 = fields.next();
        let f6 = fields.next();
        let f7 = fields.next();
        let f8 = fields.next();
        let f9 = fields.next();
        let f10 = fields.next();

        // compare: osu-stable HitObjectManager_LoadSave.cs L837-L838
        let x = parse_f32_limit(f0, MAX_COORDINATE_VALUE as f32)?.clamp(0.0, 512.0);
        let y = parse_f32_limit(f1, MAX_COORDINATE_VALUE as f32)?.clamp(0.0, 512.0);
        let pos = if self.version >= FIRST_LAZER_VERSION {
            Vec2::new(x, y)
        } else {
            Vec2::new(x as i32 as f32, y as i32 as f32)
        };

        let start_time = parse_f64(f2)? + self.offset;
        let mut kind_bits = parse_i32(f3)?;
        let combo_offset = (kind_bits & 0b111_0000) >> 4;
        kind_bits &= !0b111_0000;
        let combo = kind_bits & 4 != 0;
        kind_bits &= !4;
        // The sound type must parse, like in lazer.
        let sound_type = parse_i32(f4)?;

        let result = if kind_bits & 1 != 0 {
            let new_combo = self.first_object || self.last_was_spinner || combo;
            self.last_was_spinner = false;

            // lazer creates the circle first; a sample string that fails afterwards still leaves it as "last object".
            let mut info = SampleBankInfo::default();
            if let Some(sample) = f5 {
                read_custom_sample_banks(sample, &mut info, false)?;
            }

            LegacyObject {
                start_time,
                position: pos,
                new_combo,
                combo_offset: if combo { combo_offset } else { 0 },
                kind: LegacyKind::Circle,
                samples: convert_sound_type(sound_type, &info),
                node_samples: Vec::new(),
                convert_distance: 0.0,
            }
        } else if kind_bits & 2 != 0 {
            // `split.len() < 7`: the fields are pulled in order, so field 6 present means field 5 is too.
            let (Some(path_str), Some(repeat_str)) = (f5, f6) else {
                return err("slider line has too few fields");
            };

            let mut length: Option<f64> = None;
            let mut repeat_count = parse_i32(repeat_str)?;
            if repeat_count > 9000 {
                return err("Repeat count is way too high");
            }

            // osu-stable treated the first span of the slider as a repeat, but no repeats are happening.
            repeat_count = (repeat_count - 1).max(0);

            if let Some(length_str) = f7 {
                let l = parse_f64_limit(length_str, MAX_COORDINATE_VALUE, false)?.max(0.0);
                if l != 0.0 {
                    length = Some(l);
                }
            }

            // lazer: the slider's own sample banks, then the per-node ones. Each node starts from a copy of the slider's.
            let mut info = SampleBankInfo::default();
            if let Some(banks) = f10 {
                read_custom_sample_banks(banks, &mut info, true)?;
            }

            // One node for each repeat, plus the start and end nodes.
            let nodes = repeat_count as usize + 2;
            // An empty list inherits the slider defaults. An empty entry inside a list
            // still consumes a node. Ignore any entries beyond the last node.
            let mut banks = f9.filter(|s| !s.is_empty()).into_iter().flat_map(|s| s.split('|'));
            let mut sounds = f8.filter(|s| !s.is_empty()).into_iter().flat_map(|s| s.split('|'));
            let mut node_samples = Vec::with_capacity(nodes);
            for _ in 0..nodes {
                // int.TryParse: a bad number is sound type 0.
                let sound = sounds.next().map_or(sound_type, |s| s.trim().parse::<i32>().unwrap_or(0));
                if let Some(sets) = banks.next() {
                    let mut node = info.clone();
                    read_custom_sample_banks(sets, &mut node, false)?;
                    node_samples.push(convert_sound_type(sound, &node));
                } else {
                    node_samples.push(convert_sound_type(sound, &info));
                }
            }

            let control_points = convert_path_string(path_str, pos, self.version, &mut self.path)?;

            // Build the path the way lazer's ConvertSlider holds it (no catmull optimisation) to read its
            // distance; the final slider path uses the optimised one. Only a Catmull slider needs both
            // paths, so only it clones the control points; every other slider moves them into the final
            // path and reads the check distance from it (`optimise_catmull` only changes Catmull segments,
            // see path.rs `calculate_sub_path`).
            let has_catmull = control_points.iter().any(|c| c.path_type == Some(PathType::Catmull));
            let (path, check_distance) = if has_catmull {
                let check_distance = SliderPath::new(control_points.clone(), length, false).distance();
                (SliderPath::new(control_points, length, true), check_distance)
            } else {
                let path = SliderPath::new(control_points, length, true);
                let check_distance = path.distance();
                (path, check_distance)
            };

            // lazer: createSlider. Zero-length sliders cannot have repeats.
            if (check_distance - 0.0).abs() <= 1e-7 {
                repeat_count = 0;
                // lazer: nodeSamples = [nodeSamples[0], nodeSamples[^1]]
                let last = node_samples.pop().expect("a slider has at least two nodes");
                node_samples.truncate(1);
                node_samples.push(last);
            }

            let new_combo = self.first_object || self.last_was_spinner || combo;
            self.last_was_spinner = false;
            LegacyObject {
                start_time,
                position: pos,
                new_combo,
                combo_offset: if combo { combo_offset } else { 0 },
                kind: LegacyKind::Slider { path, repeat_count },
                samples: convert_sound_type(sound_type, &info),
                node_samples,
                convert_distance: check_distance,
            }
        } else if kind_bits & 8 != 0 {
            let Some(end_str) = f5 else {
                return err("spinner line has too few fields");
            };
            let end = parse_f64(end_str)?;
            let duration = (end + self.offset - start_time).max(0.0);
            self.last_was_spinner = true;

            let mut info = SampleBankInfo::default();
            if let Some(sample) = f6 {
                read_custom_sample_banks(sample, &mut info, false)?;
            }

            // Spinners cannot have combo offset.
            LegacyObject {
                start_time,
                position: Vec2::new(512.0 / 2.0, 384.0 / 2.0),
                new_combo: combo,
                combo_offset: 0,
                kind: LegacyKind::Spinner { duration },
                samples: convert_sound_type(sound_type, &info),
                node_samples: Vec::new(),
                convert_distance: 0.0,
            }
        } else if kind_bits & 128 != 0 {
            // Hold notes come from BMS converts and have no meaning in osu!standard.
            self.first_object = false;
            self.last_was_spinner = false;
            return Ok(None);
        } else {
            return err(format!("Unknown hit object type: {}", f3));
        };

        self.first_object = false;
        Ok(Some(result))
    }
}

/// lazer: ConvertHitObjectParser.convertPathType.
fn convert_path_type(input: &str) -> PathType {
    match input.chars().next() {
        Some('B') => match input[1..].trim().parse::<i32>() {
            Ok(degree) if input.len() > 1 && degree > 0 => PathType::BSpline(degree),
            _ => PathType::Bezier,
        },
        Some('L') => PathType::Linear,
        Some('P') => PathType::PerfectCurve,
        // 'C' and anything else.
        _ => PathType::Catmull,
    }
}

// Reuse the temporary coordinates and segment boundaries across sliders, including
// when the preceding line failed partway through. Only the final path owns its points.
#[derive(Default)]
struct PathBuffers {
    points: Vec<Vec2>,
    segments: Vec<(PathType, usize)>,
}

/// lazer: ConvertHitObjectParser.convertPathString.
fn convert_path_string(point_string: &str, offset: Vec2, version: i32, buffers: &mut PathBuffers) -> Result<Vec<PathControlPoint>, LineError> {
    let PathBuffers { points, segments } = buffers;
    points.clear();
    segments.clear();

    for s in point_string.split('|') {
        let first = s.chars().next().ok_or_else(|| LineError("empty path point".into()))?;

        if first.is_alphabetic() {
            // The start of a new segment.
            segments.push((convert_path_type(s), points.len()));

            // The first segment is prepended by an extra zero point.
            if points.is_empty() {
                points.push(Vec2::ZERO);
            }
        } else {
            points.push(read_point(s, offset, version)?);
        }
    }

    let mut control_points: Vec<PathControlPoint> = Vec::with_capacity(points.len());

    for i in 0..segments.len() {
        let (ty, start) = segments[i];
        if i < segments.len() - 1 {
            let end = segments[i + 1].1;
            // `end` always points at a real point: the next segment's first point (or the one added for it).
            let end_point = points.get(end).copied();
            // lazer: convertPoints indexes vertices[0] of an empty segment and throws; the
            // decoder then skips the whole line.
            if start >= end {
                return Err(LineError("path segment without points".into()));
            }
            convert_points(ty, &points[start..end], end_point, version, &mut control_points);
        } else {
            if start >= points.len() {
                return Err(LineError("path segment without points".into()));
            }
            convert_points(ty, &points[start..], None, version, &mut control_points);
        }
    }

    Ok(control_points)
}

fn read_point(value: &str, start_pos: Vec2, version: i32) -> Result<Vec2, LineError> {
    let mut it = value.split(':');
    let xs = it.next().ok_or_else(|| LineError("bad path point".into()))?;
    let ys = it.next().ok_or_else(|| LineError("bad path point".into()))?;
    let fx = parse_f32_limit(xs, MAX_COORDINATE_VALUE as f32)?;
    let fy = parse_f32_limit(ys, MAX_COORDINATE_VALUE as f32)?;
    let pos = if version >= FIRST_LAZER_VERSION {
        Vec2::new(fx, fy)
    } else {
        Vec2::new(fx as i32 as f32, fy as i32 as f32)
    };
    Ok(pos - start_pos)
}

/// lazer: ConvertHitObjectParser.convertPoints. Appends one or more implicit segments to `out`.
fn convert_points(mut ty: PathType, points: &[Vec2], end_point: Option<Vec2>, version: i32, out: &mut Vec<PathControlPoint>) {
    // Edge-case rules (to match stable).
    if ty == PathType::PerfectCurve {
        let end_point_length = usize::from(end_point.is_some());

        if version < FIRST_LAZER_VERSION {
            if points.len() + end_point_length != 3 {
                ty = PathType::Bezier;
            } else if is_linear(points[0], points[1], end_point.unwrap_or_else(|| points[2])) {
                // osu-stable special-cased colinear perfect curves to a linear path.
                ty = PathType::Linear;
            }
        } else if points.len() + end_point_length > 3 {
            // Lazer supports perfect curves with less than 3 points and colinear points.
            ty = PathType::Bezier;
        }
    }

    out.push(PathControlPoint::new(points[0], Some(ty)));
    for i in 1..points.len() {
        // A repeated point starts an implicit segment at the previous point, except at the
        // very end or within a legacy Catmull segment. The first point is already typed.
        let legacy_catmull = ty == PathType::Catmull && i > 1 && version < FIRST_LAZER_VERSION;
        if points[i] == points[i - 1] && i + 1 < points.len() && !legacy_catmull {
            out.last_mut().unwrap().path_type = Some(ty);
        } else {
            out.push(PathControlPoint::new(points[i], None));
        }
    }
}

/// lazer: ConvertHitObjectParser.convertPoints.isLinear.
fn is_linear(p0: Vec2, p1: Vec2, p2: Vec2) -> bool {
    crate::approx::almost_equals_f32(0.0, (p1.y - p0.y) * (p2.x - p0.x) - (p1.x - p0.x) * (p2.y - p0.y))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn convert_path_string(path: &str, offset: Vec2, version: i32) -> Result<Vec<PathControlPoint>, LineError> {
        super::convert_path_string(path, offset, version, &mut PathBuffers::default())
    }

    fn v(x: f32, y: f32) -> Vec2 {
        Vec2::new(x, y)
    }

    #[test]
    fn path_string_without_curve_letter_is_zero_length_slider() {
        // lazer: convertPathString makes no segment, so there are no control points; SliderPath then has an empty
        // calculated path and PositionAt is zero (a zero-length slider that still plays). The app needs one vertex to draw.
        let cps = convert_path_string("100:100|200:200", v(0.0, 0.0), 14).unwrap();
        assert!(cps.is_empty());
        let p = crate::path::SliderPath::new(cps, Some(100.0), true);
        assert_eq!(p.calculated_path(), &[Vec2::ZERO]);
        assert_eq!(p.position_at(1.0), Vec2::ZERO);
    }

    #[test]
    fn path_string_with_empty_segment_is_a_line_error() {
        // lazer: convertPoints does vertices[0] on an empty segment and throws; the decoder skips the line.
        assert!(convert_path_string("L|100:100|B", v(0.0, 0.0), 14).is_err());
        assert!(convert_path_string("B|L", v(0.0, 0.0), 14).is_err());
        // lazer does not throw here: `B` is a one-point segment (just the origin).
        let cps = convert_path_string("B|L|100:100", v(0.0, 0.0), 14).unwrap();
        assert_eq!(cps.len(), 2);
    }

    #[test]
    fn path_string_with_implicit_segment_split() {
        // lazer doc: X|1:1|2:2|2:2|3:3 -> (0,0)X (1,1) (2,2)X (3,3) (type of the repeated point is the segment type)
        let cps = convert_path_string("B|1:1|2:2|2:2|3:3", v(0.0, 0.0), 14).unwrap();
        assert_eq!(cps.len(), 4);
        assert_eq!(cps[0], PathControlPoint::new(v(0.0, 0.0), Some(PathType::Bezier)));
        assert_eq!(cps[1], PathControlPoint::new(v(1.0, 1.0), None));
        assert_eq!(cps[2], PathControlPoint::new(v(2.0, 2.0), Some(PathType::Bezier)));
        assert_eq!(cps[3], PathControlPoint::new(v(3.0, 3.0), None));
    }

    #[test]
    fn path_string_with_explicit_segments() {
        // .osu files repeat the junction point: segment 1 = L (0,0) (10,0); segment 2 = B (10,0) (20,5) (30,0).
        let cps = convert_path_string("L|10:0|B|10:0|20:5|30:0", v(0.0, 0.0), 14).unwrap();
        assert_eq!(cps.len(), 5);
        assert_eq!(cps[0], PathControlPoint::new(v(0.0, 0.0), Some(PathType::Linear)));
        assert_eq!(cps[1], PathControlPoint::new(v(10.0, 0.0), None));
        // The first point of the second segment carries its type; its position repeats the junction.
        assert_eq!(cps[2], PathControlPoint::new(v(10.0, 0.0), Some(PathType::Bezier)));
        assert_eq!(cps[4].position, v(30.0, 0.0));
    }

    #[test]
    fn perfect_curve_segment_keeps_its_type_from_v128() {
        // Two points only: version 128 and later keep the perfect curve (lazer supports short ones).
        let cps = convert_path_string("L|10:0|20:0|P|30:10|40:0", v(0.0, 0.0), 128).unwrap();
        assert_eq!(cps.len(), 5);
        assert_eq!(cps[0].path_type, Some(PathType::Linear));
        assert_eq!(cps[3].path_type, Some(PathType::PerfectCurve));
        // Before v128 the same segment (2 points) is not a valid arc and becomes a bezier.
        let cps = convert_path_string("L|10:0|20:0|P|30:10|40:0", v(0.0, 0.0), 14).unwrap();
        assert_eq!(cps[3].path_type, Some(PathType::Bezier));
    }

    #[test]
    fn old_perfect_curve_uses_the_next_segments_first_point() {
        // lazer: ConvertHitObjectParser.convertPoints uses endPoint when the third point is shared.
        for (path, expected) in [
            ("P|10:0|L|20:0|30:10", PathType::Linear),
            ("P|10:0|L|20:5|30:10", PathType::PerfectCurve),
        ] {
            let cps = convert_path_string(path, Vec2::ZERO, 14).unwrap();
            assert_eq!(cps.len(), 4);
            assert_eq!(cps[0].path_type, Some(expected));
            assert_eq!(cps[2].path_type, Some(PathType::Linear));
        }
    }

    #[test]
    fn perfect_curve_rules_for_old_versions() {
        // 4 points on a perfect curve segment become a bezier before v128.
        let cps = convert_path_string("P|1:1|2:3|3:1", v(0.0, 0.0), 14).unwrap();
        assert_eq!(cps[0].path_type, Some(PathType::Bezier));
        // Collinear perfect curve becomes linear before v128.
        let cps = convert_path_string("P|10:10|20:20", v(0.0, 0.0), 14).unwrap();
        assert_eq!(cps[0].path_type, Some(PathType::Linear));
        // A proper arc stays.
        let cps = convert_path_string("P|10:10|20:0", v(0.0, 0.0), 14).unwrap();
        assert_eq!(cps[0].path_type, Some(PathType::PerfectCurve));
    }

    #[test]
    fn old_versions_truncate_path_points() {
        let cps = convert_path_string("L|10.9:20.9", v(0.0, 0.0), 14).unwrap();
        assert_eq!(cps[1].position, v(10.0, 20.0));
        let cps = convert_path_string("L|10.9:20.9", v(0.0, 0.0), 128).unwrap();
        assert_eq!(cps[1].position, v(10.9, 20.9));
    }

    #[test]
    fn b_spline_type_parses_its_degree() {
        assert_eq!(convert_path_type("B3"), PathType::BSpline(3));
        assert_eq!(convert_path_type("B"), PathType::Bezier);
        assert_eq!(convert_path_type("B0"), PathType::Bezier);
        assert_eq!(convert_path_type("C"), PathType::Catmull);
        assert_eq!(convert_path_type("X"), PathType::Catmull);
    }

    fn parser(version: i32, offset: f64) -> ObjectParser {
        ObjectParser::new(version, offset)
    }

    #[test]
    fn decoded_object_lines_preserve_multibyte_names_and_tie_order() {
        let raw: RawBeatmap = rosu_map::from_str(concat!(
            "osu file format v14\r\n[HitObjects]\r\n",
            "40,50,1000,1,0,0:0:0:80:太鼓.wav\r\n",
            "malformed\r\n",
            "10,20,1000,1,0\r\n",
        )).unwrap();
        let map = decode(raw).unwrap();
        assert_eq!(map.objects.len(), 2);
        assert_eq!(map.objects[0].samples[0].filename.as_deref(), Some("太鼓.wav"));
        assert_eq!(map.objects[1].position, v(10.0, 20.0));
    }

    #[test]
    fn circle_line() {
        let mut p = parser(14, 0.0);
        let o = p.parse("256.5,500,1000,5,0").unwrap().unwrap();
        assert_eq!(o.position, v(256.0, 500.0)); // v14 is before v128: truncated
        assert!(o.new_combo);
        assert_eq!(o.start_time, 1000.0);
        // Next circle without the flag does not start a combo.
        let o2 = p.parse("256,100,1100,1,0").unwrap().unwrap();
        assert!(!o2.new_combo);
    }

    #[test]
    fn coordinates_are_clamped_and_old_ones_truncated() {
        let mut p = parser(14, 0.0);
        let o = p.parse("600.7,-3,1000,1,0").unwrap().unwrap();
        assert_eq!(o.position, v(512.0, 0.0));
        let o = p.parse("100.9,200.9,1000,1,0").unwrap().unwrap();
        assert_eq!(o.position, v(100.0, 200.0));
        let mut p = parser(128, 0.0);
        let o = p.parse("100.9,200.9,1000,1,0").unwrap().unwrap();
        assert_eq!(o.position, v(100.9, 200.9));
    }

    #[test]
    fn old_format_offset_applies_to_start_and_spinner_end() {
        let mut p = parser(4, 24.0);
        let o = p.parse("256,192,1000,8,0,3000").unwrap().unwrap();
        assert_eq!(o.start_time, 1024.0);
        match o.kind {
            LegacyKind::Spinner { duration } => assert_eq!(duration, 2000.0),
            _ => panic!("expected spinner"),
        }
    }

    #[test]
    fn combo_offset_and_after_spinner() {
        let mut p = parser(14, 0.0);
        // type 1 | 4 (new combo) | 2<<4 (offset 2)
        let o = p.parse("0,0,1000,37,0").unwrap().unwrap();
        assert_eq!(o.combo_offset, 2);
        // Combo offset without the new-combo flag is dropped.
        let o = p.parse("0,0,1100,33,0").unwrap().unwrap();
        assert_eq!(o.combo_offset, 0);
        assert!(!o.new_combo);
        p.parse("0,0,1200,8,0,1500").unwrap().unwrap();
        // Circle after a spinner starts a new combo.
        let o = p.parse("0,0,2000,1,0").unwrap().unwrap();
        assert!(o.new_combo);
    }

    #[test]
    fn zero_length_slider_loses_repeats() {
        let mut p = parser(14, 0.0);
        // Two identical points: path length 0.
        let o = p.parse("100,100,1000,2,0,L|100:100,5,100").unwrap().unwrap();
        match o.kind {
            LegacyKind::Slider { repeat_count, .. } => assert_eq!(repeat_count, 0),
            _ => panic!(),
        }
        let o = p.parse("100,100,2000,2,0,L|200:100,5,100").unwrap().unwrap();
        match o.kind {
            LegacyKind::Slider { repeat_count, path } => {
                assert_eq!(repeat_count, 4);
                assert_eq!(path.distance(), 100.0);
            }
            _ => panic!(),
        }
    }

    #[test]
    fn repeat_count_over_9000_is_rejected() {
        let mut p = parser(14, 0.0);
        assert!(p.parse("100,100,1000,2,0,L|200:100,9001,100").is_err());
        // A failed line does not clear the first-object flag.
        let o = p.parse("0,0,1000,1,0").unwrap().unwrap();
        assert!(o.new_combo);
    }

    #[test]
    fn missing_fields_are_line_errors_and_keep_parser_state() {
        let mut p = parser(14, 0.0);
        // Fewer than the five fields lazer indexes unchecked (split[0..=4]).
        assert!(p.parse("").is_err());
        assert!(p.parse("100,100,1000,1").is_err());
        // Present-but-empty required fields fail to parse, as before.
        assert!(p.parse("100,,1000,1,0").is_err());
        // A slider also needs the repeat count (field 6), a spinner the end time (field 5).
        assert!(p.parse("100,100,1000,2,0,L|200:100").is_err());
        assert!(p.parse("256,192,1000,8,0").is_err());
        // None of the failures above clears the first-object flag.
        let o = p.parse("0,0,1000,1,0").unwrap().unwrap();
        assert!(o.new_combo);
    }

    #[test]
    fn trailing_commas_and_extra_fields_keep_exact_old_meaning() {
        let mut p = parser(14, 0.0);
        // A trailing comma is a present empty sample string (Split semantics): banks stay open.
        let o = p.parse("256,192,1000,1,0,").unwrap().unwrap();
        assert_eq!(o.samples.len(), 1);
        assert!(!o.samples[0].bank_specified);
        // Fields past the ones a kind reads are ignored, as with the old collected split.
        let o = p.parse("256,192,1100,1,2,2:3:5:60:,ignored,also-ignored").unwrap().unwrap();
        assert_eq!(o.samples.len(), 2);
        assert_eq!(o.samples[0].volume, 60);
        let o = p.parse("100,100,1200,2,0,L|200:100,5,100,,,,ignored").unwrap().unwrap();
        match o.kind {
            LegacyKind::Slider { repeat_count, .. } => assert_eq!(repeat_count, 4),
            _ => panic!("expected slider"),
        }
        // Spinner with a trailing comma: the empty sample string is a no-op.
        let mut p = parser(14, 0.0);
        let o = p.parse("256,192,1000,8,0,3000,").unwrap().unwrap();
        match o.kind {
            LegacyKind::Spinner { duration } => assert_eq!(duration, 2000.0),
            _ => panic!("expected spinner"),
        }
    }

    #[test]
    fn unknown_type_error_keeps_the_raw_type_field() {
        let mut p = parser(14, 0.0);
        // 16 is only the combo-offset bit: masked away, no kind flag remains.
        let e = match p.parse("0,0,1000,16,0") {
            Ok(_) => panic!("expected unknown type error"),
            Err(e) => e,
        };
        assert_eq!(e.to_string(), "Unknown hit object type: 16");
    }

    #[test]
    fn circle_sample_string_sets_banks_volume_and_custom_bank() {
        let mut p = parser(14, 0.0);
        // Sound type 2 (whistle only): the normal sample is layered. Banks soft/drum, custom bank 5, volume 60.
        let o = p.parse("0,0,1000,1,2,2:3:5:60:").unwrap().unwrap();
        assert_eq!(o.samples.len(), 2);
        let (normal, whistle) = (&o.samples[0], &o.samples[1]);
        assert_eq!((normal.bank, normal.volume, normal.layered, normal.suffix), (Bank::Soft, 60, true, Some(5)));
        assert!(normal.bank_specified && normal.editor_auto_bank);
        assert_eq!((whistle.bank, whistle.volume, whistle.suffix, whistle.editor_auto_bank), (Bank::Drum, 60, Some(5), false));
    }

    #[test]
    fn no_sample_string_leaves_everything_open() {
        let mut p = parser(14, 0.0);
        let o = p.parse("0,0,1000,1,0").unwrap().unwrap();
        assert_eq!(o.samples.len(), 1);
        let s = &o.samples[0];
        assert_eq!((s.bank, s.volume, s.bank_specified, s.layered, s.custom_bank()), (Bank::Normal, 0, false, false, Some(0)));
    }

    #[test]
    fn file_name_replaces_the_normal_sample() {
        let mut p = parser(14, 0.0);
        let o = p.parse("0,0,1000,1,4,0:0:0:30:clap.wav").unwrap().unwrap();
        assert_eq!(o.samples.len(), 2);
        assert_eq!(o.samples[0].filename.as_deref(), Some("clap.wav"));
        assert_eq!(o.samples[0].volume, 30);
        assert_eq!(o.samples[1].name.as_str(), "hitfinish");
    }

    #[test]
    fn a_sample_string_with_one_part_drops_the_line_but_not_the_first_object_flag() {
        let mut p = parser(14, 0.0);
        assert!(p.parse("0,0,1000,1,0,3").is_err());
        assert!(p.parse("0,0,1100,1,0").unwrap().unwrap().new_combo);
        // Negative volumes become 0.
        let o = p.parse("0,0,1200,1,0,1:1:0:-5:").unwrap().unwrap();
        assert_eq!(o.samples[0].volume, 0);
    }

    #[test]
    fn slider_nodes_get_their_own_sounds_and_banks() {
        let mut p = parser(14, 0.0);
        // 3 spans -> 4 nodes; two sounds and two bank pairs listed, the rest inherit the slider's.
        let o = p.parse("100,100,1000,2,0,L|200:100,3,100,2|4,1:2|3:3,2:0:0:0:").unwrap().unwrap();
        assert_eq!(o.node_samples.len(), 4);
        let names = |i: usize| o.node_samples[i].iter().map(|s| s.name.as_str()).collect::<Vec<_>>();
        assert_eq!(names(0), ["hitnormal", "hitwhistle"]);
        assert_eq!(names(1), ["hitnormal", "hitfinish"]);
        assert_eq!(names(2), ["hitnormal"]);
        assert_eq!(names(3), ["hitnormal"]);
        // Node 0: normal bank 1 (normal), additions bank 2 (soft). Node 1: drum / drum.
        assert_eq!((o.node_samples[0][0].bank, o.node_samples[0][1].bank), (Bank::Normal, Bank::Soft));
        assert_eq!((o.node_samples[1][0].bank, o.node_samples[1][1].bank), (Bank::Drum, Bank::Drum));
        // Nodes without a list entry use the slider's banks from the last field: soft, additions inherit it.
        assert_eq!(o.node_samples[2][0].bank, Bank::Soft);
        assert!(o.node_samples[2][0].bank_specified);
        // The slider's own samples come from the last field too.
        assert_eq!(o.samples[0].bank, Bank::Soft);
    }

    #[test]
    fn zero_length_slider_keeps_only_first_and_last_node_samples() {
        let mut p = parser(14, 0.0);
        let o = p.parse("100,100,1000,2,0,L|100:100,5,100,2|0|0|0|0|4").unwrap().unwrap();
        assert_eq!(o.node_samples.len(), 2);
        assert_eq!(o.node_samples[0].len(), 2);
        assert_eq!(o.node_samples[1][1].name.as_str(), "hitfinish");
    }

    #[test]
    fn bad_edge_sound_number_is_sound_type_zero() {
        let mut p = parser(14, 0.0);
        let o = p.parse("100,100,1000,2,2,L|200:100,2,100,x|8").unwrap().unwrap();
        assert_eq!(o.node_samples[0].len(), 1);
        assert_eq!(o.node_samples[1][1].name.as_str(), "hitclap");
    }

    #[test]
    fn a_bad_path_cannot_leave_points_in_the_next_slider() {
        let mut p = parser(14, 0.0);
        assert!(p.parse("100,100,1000,2,0,B|150:110|L|10:,1,100").is_err());
        let o = p.parse("100,100,2000,2,0,L|200:100,1,100").unwrap().unwrap();
        let LegacyKind::Slider { path, .. } = o.kind else { panic!() };
        assert_eq!(path.control_points().len(), 2);
        assert_eq!(path.position_at(1.0), v(100.0, 0.0));
    }

    #[test]
    fn slider_node_bank_segments_past_last_node_are_not_parsed() {
        let mut p = parser(14, 0.0);
        // 2 spans -> 3 nodes. The fourth bank segment is malformed (one part) but is never reached.
        let o = p.parse("100,100,1000,2,0,L|200:100,2,100,0,1:2|3:3|2:2|3").unwrap().unwrap();
        assert_eq!(o.node_samples.len(), 3);
        // The same malformed segment inside the node range drops the line.
        assert!(p.parse("100,100,2000,2,0,L|200:100,2,100,0,1:2|3|2:2").is_err());
    }

    #[test]
    fn zero_length_slider_still_rejects_malformed_middle_node_banks() {
        let mut p = parser(14, 0.0);
        // Zero-length path, 5 spans -> 6 nodes; node 2's bank segment has one part. The line is
        // dropped even though that node's samples would be discarded for a zero-length slider.
        assert!(p.parse("100,100,1000,2,0,L|100:100,5,100,2,1:2|3:3|3|2:2").is_err());
    }

    #[test]
    fn empty_node_lists_inherit_the_slider_sound_and_banks() {
        let mut p = parser(14, 0.0);
        // Present-but-empty edge-sound and sample-set lists: every node keeps the slider's sound
        // type (whistle here), rather than node 0 falling back to sound type 0.
        let o = p.parse("100,100,1000,2,2,L|200:100,2,100,,").unwrap().unwrap();
        assert_eq!(o.node_samples.len(), 3);
        for node in &o.node_samples {
            let names: Vec<_> = node.iter().map(|s| s.name.as_str()).collect();
            assert_eq!(names, ["hitnormal", "hitwhistle"]);
        }
    }

    #[test]
    fn general_sample_set_follows_enum_parse() {
        assert_eq!(parse_sample_bank_enum("Soft").unwrap(), 2);
        assert_eq!(parse_sample_bank_enum("3").unwrap(), 3);
        assert_eq!(parse_sample_bank_enum("7").unwrap(), 7);
        assert_eq!(parse_sample_bank_enum("Normal, Soft").unwrap(), 3);
        // Names are case-sensitive in lazer's Enum.Parse; the line is then skipped.
        assert!(parse_sample_bank_enum("soft").is_err());
        assert!(parse_sample_bank_enum("").is_err());
    }
}
