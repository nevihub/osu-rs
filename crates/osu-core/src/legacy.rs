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
use crate::timing::{ControlPointBuilder, ControlPoints};
use crate::vec2::Vec2;

/// lazer: LegacyBeatmapDecoder.EARLY_VERSION_TIMING_OFFSET.
const EARLY_VERSION_TIMING_OFFSET: i32 = 24;
/// lazer: LegacyBeatmapEncoder.FIRST_LAZER_VERSION.
const FIRST_LAZER_VERSION: i32 = 128;
/// lazer: Parsing.MAX_COORDINATE_VALUE.
const MAX_COORDINATE_VALUE: f64 = 131072.0;
/// lazer: Parsing.MAX_PARSE_VALUE.
const MAX_PARSE_VALUE: f64 = i32::MAX as f64;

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

/// Raw sections, as rosu-map reads them, plus the unparsed timing point and hit object lines.
pub(crate) struct RawBeatmap {
    pub format_version: i32,
    pub general: General,
    pub metadata: Metadata,
    pub difficulty: Difficulty,
    pub events: Events,
    pub colors: Colors,
    pub timing_lines: Vec<String>,
    pub object_lines: Vec<String>,
}

pub(crate) struct RawState {
    format_version: i32,
    general: GeneralState,
    metadata: MetadataState,
    difficulty: DifficultyState,
    events: EventsState,
    colors: ColorsState,
    timing_lines: Vec<String>,
    object_lines: Vec<String>,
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
            timing_lines: Vec::new(),
            object_lines: Vec::new(),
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
            timing_lines: s.timing_lines,
            object_lines: s.object_lines,
        }
    }
}

impl DecodeBeatmap for RawBeatmap {
    type Error = LineError;
    type State = RawState;

    fn parse_general(state: &mut RawState, line: &str) -> Result<(), LineError> {
        General::parse_general(&mut state.general, line).map_err(|e| LineError(e.to_string()))
    }

    fn parse_editor(_: &mut RawState, _: &str) -> Result<(), LineError> {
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
        Ok(())
    }

    fn parse_colors(state: &mut RawState, line: &str) -> Result<(), LineError> {
        Colors::parse_colors(&mut state.colors, line).map_err(|e| LineError(e.to_string()))
    }

    fn parse_hit_objects(state: &mut RawState, line: &str) -> Result<(), LineError> {
        state.object_lines.push(line.to_owned());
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

fn parse_i32(s: &str) -> Result<i32, LineError> {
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
    for line in &raw.timing_lines {
        let line = strip_comments(line);
        // A line that fails is skipped, as in lazer.
        let _ = parse_timing_line(&mut cp, line, offset);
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
    let mut parser = ObjectParser { version, offset, first_object: true, last_was_spinner: false };
    let mut objects = Vec::with_capacity(raw.object_lines.len());
    for line in &raw.object_lines {
        let line = strip_comments(line);
        if let Ok(Some(o)) = parser.parse(line) {
            objects.push(o);
        }
    }

    // Objects may be out of order only in hand-edited files. Stable sort keeps parse order for ties.
    objects.sort_by(|a, b| a.start_time.total_cmp(&b.start_time));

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
        control_points,
        objects,
    })
}

/// lazer: LegacyBeatmapDecoder.handleTimingPoint.
fn parse_timing_line(cp: &mut ControlPointBuilder, line: &str, offset: f64) -> Result<(), LineError> {
    let split: Vec<&str> = line.split(',').collect();
    if split.len() < 2 {
        return err("timing point needs a time and a beat length");
    }

    let time = parse_f64(split[0].trim())? + offset;

    // beatLength is allowed to be NaN to disable slider tick generation.
    let beat_length = parse_f64_limit(split[1].trim(), MAX_PARSE_VALUE, true)?;

    let mut time_signature = 4;
    if split.len() >= 3 {
        let first = split[2].chars().next().ok_or_else(|| LineError("empty time signature".into()))?;
        if first != '0' {
            time_signature = parse_i32(split[2])?;
            if time_signature <= 0 {
                return err("time signature must be positive");
            }
        }
    }

    // Sample set, custom bank and volume do not matter here, but a bad number fails the line in lazer.
    if split.len() >= 4 {
        parse_i32(split[3])?;
    }
    if split.len() >= 5 {
        parse_i32(split[4])?;
    }
    if split.len() >= 6 {
        parse_i32(split[5])?;
    }

    let mut timing_change = true;
    if split.len() >= 7 {
        let first = split[6].chars().next().ok_or_else(|| LineError("empty timing change flag".into()))?;
        timing_change = first == '1';
    }

    let mut kiai = false;
    let mut omit_first_bar_line = false;
    if split.len() >= 8 {
        let flags = parse_i32(split[7])?;
        kiai = flags & 1 != 0;
        omit_first_bar_line = flags & 8 != 0;
    }

    cp.add_line(time, beat_length, time_signature, timing_change, kiai, omit_first_bar_line)
        .map_err(LineError)
}

struct ObjectParser {
    version: i32,
    offset: f64,
    first_object: bool,
    last_was_spinner: bool,
}

impl ObjectParser {
    /// lazer: ConvertHitObjectParser.Parse. `Ok(None)` for hold notes, which the osu! ruleset ignores.
    fn parse(&mut self, text: &str) -> Result<Option<LegacyObject>, LineError> {
        let split: Vec<&str> = text.split(',').collect();
        if split.len() < 5 {
            return err("hit object line has too few fields");
        }

        // compare: osu-stable HitObjectManager_LoadSave.cs L837-L838
        let x = parse_f32_limit(split[0], MAX_COORDINATE_VALUE as f32)?.clamp(0.0, 512.0);
        let y = parse_f32_limit(split[1], MAX_COORDINATE_VALUE as f32)?.clamp(0.0, 512.0);
        let pos = if self.version >= FIRST_LAZER_VERSION {
            Vec2::new(x, y)
        } else {
            Vec2::new(x as i32 as f32, y as i32 as f32)
        };

        let start_time = parse_f64(split[2])? + self.offset;
        let mut kind_bits = parse_i32(split[3])?;
        let combo_offset = (kind_bits & 0b111_0000) >> 4;
        kind_bits &= !0b111_0000;
        let combo = kind_bits & 4 != 0;
        kind_bits &= !4;
        // The sound type must parse, like in lazer.
        parse_i32(split[4])?;

        let result = if kind_bits & 1 != 0 {
            let new_combo = self.first_object || self.last_was_spinner || combo;
            self.last_was_spinner = false;
            LegacyObject {
                start_time,
                position: pos,
                new_combo,
                combo_offset: if combo { combo_offset } else { 0 },
                kind: LegacyKind::Circle,
            }
        } else if kind_bits & 2 != 0 {
            if split.len() < 7 {
                return err("slider line has too few fields");
            }

            let mut length: Option<f64> = None;
            let mut repeat_count = parse_i32(split[6])?;
            if repeat_count > 9000 {
                return err("Repeat count is way too high");
            }

            // osu-stable treated the first span of the slider as a repeat, but no repeats are happening.
            repeat_count = (repeat_count - 1).max(0);

            if split.len() > 7 {
                let l = parse_f64_limit(split[7], MAX_COORDINATE_VALUE, false)?.max(0.0);
                if l != 0.0 {
                    length = Some(l);
                }
            }

            let control_points = convert_path_string(split[5], pos, self.version)?;

            // Build the path the way lazer's ConvertSlider holds it (no catmull optimisation) to read its
            // distance; the final slider path uses the optimised one.
            let has_catmull = control_points.iter().any(|c| c.path_type == Some(PathType::Catmull));
            let path = SliderPath::new(control_points.clone(), length, true);
            let check_distance = if has_catmull {
                SliderPath::new(control_points, length, false).distance()
            } else {
                path.distance()
            };

            // lazer: createSlider. Zero-length sliders cannot have repeats.
            if (check_distance - 0.0).abs() <= 1e-7 {
                repeat_count = 0;
            }

            let new_combo = self.first_object || self.last_was_spinner || combo;
            self.last_was_spinner = false;
            LegacyObject {
                start_time,
                position: pos,
                new_combo,
                combo_offset: if combo { combo_offset } else { 0 },
                kind: LegacyKind::Slider { path, repeat_count },
            }
        } else if kind_bits & 8 != 0 {
            if split.len() < 6 {
                return err("spinner line has too few fields");
            }
            let end = parse_f64(split[5])?;
            let duration = (end + self.offset - start_time).max(0.0);
            self.last_was_spinner = true;
            // Spinners cannot have combo offset.
            LegacyObject {
                start_time,
                position: Vec2::new(512.0 / 2.0, 384.0 / 2.0),
                new_combo: combo,
                combo_offset: 0,
                kind: LegacyKind::Spinner { duration },
            }
        } else if kind_bits & 128 != 0 {
            // Hold notes come from BMS converts and have no meaning in osu!standard.
            self.first_object = false;
            self.last_was_spinner = false;
            return Ok(None);
        } else {
            return err(format!("Unknown hit object type: {}", split[3]));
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

/// lazer: ConvertHitObjectParser.convertPathString.
fn convert_path_string(point_string: &str, offset: Vec2, version: i32) -> Result<Vec<PathControlPoint>, LineError> {
    let mut points: Vec<Vec2> = Vec::new();
    let mut segments: Vec<(PathType, usize)> = Vec::new();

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
            convert_points(ty, &points[start..end], end_point, version, &mut control_points);
        } else {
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
    let mut vertices: Vec<PathControlPoint> = points.iter().map(|&p| PathControlPoint::new(p, None)).collect();

    // Edge-case rules (to match stable).
    if ty == PathType::PerfectCurve {
        let end_point_length = usize::from(end_point.is_some());

        if version < FIRST_LAZER_VERSION {
            if vertices.len() + end_point_length != 3 {
                ty = PathType::Bezier;
            } else if is_linear(points[0], points[1], end_point.unwrap_or(points[2])) {
                // osu-stable special-cased colinear perfect curves to a linear path.
                ty = PathType::Linear;
            }
        } else if vertices.len() + end_point_length > 3 {
            // Lazer supports perfect curves with less than 3 points and colinear points.
            ty = PathType::Bezier;
        }
    }

    // The first control point must have a definite type.
    vertices[0].path_type = Some(ty);

    // A path can have multiple implicit segments of the same type if there are two sequential control
    // points with the same position; the final control point in each segment gets a non-null type.
    let mut start_index = 0usize;
    let mut end_index = 0usize;

    loop {
        end_index += 1;
        if end_index >= vertices.len() {
            break;
        }

        // Keep incrementing while an implicit segment doesn't need to be started.
        if vertices[end_index].position != vertices[end_index - 1].position {
            continue;
        }

        // Legacy CATMULL sliders don't support multiple segments, so adjacent CATMULL segments are one.
        if ty == PathType::Catmull && end_index > 1 && version < FIRST_LAZER_VERSION {
            continue;
        }

        // The last control point of each segment is not allowed to start a new implicit segment.
        if end_index == vertices.len() - 1 {
            continue;
        }

        // Force a type on the last point, and emit the current control point set as a segment.
        vertices[end_index - 1].path_type = Some(ty);
        out.extend_from_slice(&vertices[start_index..end_index]);

        // Skip the current control point: it's the same as the one that was just emitted.
        start_index = end_index + 1;
    }

    if start_index < end_index {
        out.extend_from_slice(&vertices[start_index..end_index]);
    }
}

/// lazer: ConvertHitObjectParser.convertPoints.isLinear.
fn is_linear(p0: Vec2, p1: Vec2, p2: Vec2) -> bool {
    crate::approx::almost_equals_f32(0.0, (p1.y - p0.y) * (p2.x - p0.x) - (p1.x - p0.x) * (p2.y - p0.y))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn v(x: f32, y: f32) -> Vec2 {
        Vec2::new(x, y)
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
        ObjectParser { version, offset, first_object: true, last_was_spinner: false }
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
}
