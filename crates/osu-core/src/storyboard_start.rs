//! The earliest time a storyboard has an element, which decides how early lazer starts a map.
//!
//! Nothing here draws or plays a storyboard. It reads the `[Events]` of the difficulty (and of the set's
//! `.osb`) exactly as far as `Storyboard.EarliestEventTime` needs, and skips what lazer's decoder skips.
//! Proof level: STRONG (read from the source; no oracle run yet).

use std::borrow::Cow;

/// Where the set's own storyboard file is named.
/// lazer: WorkingBeatmapCache.cs `BeatmapManagerWorkingBeatmap.getMainStoryboardFilename`
/// (`GetValidFilename` replaces the characters Windows forbids in a file name with `_`).
pub fn main_storyboard_file_name(artist: &str, title: &str, creator: &str, audio_file: &str) -> String {
    let mut base = if artist.is_empty() {
        // Path.GetFileNameWithoutExtension(metadata.AudioFile)
        let name = audio_file.rsplit(['/', '\\']).next().unwrap_or("");
        match name.rfind('.') {
            Some(i) => name[..i].to_string(),
            None => name.to_string(),
        }
    } else {
        format!("{artist} - {title}")
    };
    if !creator.is_empty() {
        base.push_str(&format!(" ({creator})"));
    }
    base.push_str(".osb");
    base.chars().map(|c| if c.is_control() || "\"*/:<>?\\|".contains(c) { '_' } else { c }).collect()
}

/// lazer: `MasterGameplayClockContainer.findEarliestStartTime`, the storyboard step: the smaller of
/// `time` and the storyboard's earliest event.
pub fn with_storyboard(time: f64, earliest_event: Option<f64>) -> f64 {
    earliest_event.map_or(time, |e| time.min(e))
}

/// lazer: `Storyboard.EarliestEventTime` of the storyboard `WorkingBeatmapCache.GetStoryboard` builds:
/// the difficulty's own events first, then the set's `.osb`, read by one decoder (so `[Variables]` and the
/// current sprite carry over from the first file to the second).
/// `None` when no element exists. Videos do not count.
pub fn earliest_event_time(osu: &[u8], osb: Option<&[u8]>) -> Option<f64> {
    let mut d = Decoder::default();
    d.decode(&text_of(osu));
    if let Some(osb) = osb {
        d.decode(&text_of(osb));
    }
    d.earliest()
}

/// lazer: `LineBufferedReader` (a `StreamReader` that detects the UTF-8/UTF-16 byte-order marks).
fn text_of(bytes: &[u8]) -> Cow<'_, str> {
    let utf16 = |rest: &[u8], f: fn([u8; 2]) -> u16| {
        let units: Vec<u16> = rest.as_chunks::<2>().0.iter().map(|c| f(*c)).collect();
        Cow::Owned(String::from_utf16_lossy(&units))
    };
    if let Some(rest) = bytes.strip_prefix(&[0xFF, 0xFE]) {
        utf16(rest, u16::from_le_bytes)
    } else if let Some(rest) = bytes.strip_prefix(&[0xFE, 0xFF]) {
        utf16(rest, u16::from_be_bytes)
    } else {
        let s = String::from_utf8_lossy(bytes);
        match s.strip_prefix('\u{feff}') {
            Some(rest) => Cow::Owned(rest.to_string()),
            None => s,
        }
    }
}

#[derive(Clone, Copy, PartialEq)]
enum Section {
    General,
    Metadata,
    Events,
    Variables,
    Other,
}

/// lazer: `StoryboardCommandGroup`, the parts `StartTime` reads: one list of commands.
#[derive(Default)]
struct Group {
    /// Offset added to every command time (a loop's start).
    offset: f64,
    /// Earliest command start; `f64::MAX` while empty (lazer: `StartTime` initial value).
    start: f64,
    /// `(start, end, start value, end value)` of the alpha commands, in time order.
    alpha: Vec<(f64, f64, f32, f32)>,
}

impl Group {
    fn new(offset: f64) -> Self {
        Self { offset, start: f64::MAX, alpha: Vec::new() }
    }

    /// lazer: `StoryboardCommandGroup.AddCommand` (and `StoryboardLoopingCommand`'s loop offset).
    fn add(&mut self, start: f64, end: f64, alpha: Option<(f32, f32)>) {
        let end = if end < start { start } else { end };
        let (start, end) = (self.offset + start, self.offset + end);
        self.start = self.start.min(start);
        if let Some((a, b)) = alpha {
            // `SortedList`: ordered by start, then end; equal ones keep insertion order.
            let at = self.alpha.partition_point(|c| (c.0, c.1) <= (start, end));
            self.alpha.insert(at, (start, end, a, b));
        }
    }
}

/// lazer: `StoryboardSprite` (its command group and looping groups; `video` marks a `StoryboardVideo`).
struct Sprite {
    video: bool,
    commands: Group,
    loops: Vec<Group>,
}

/// lazer: `StoryboardSprite.StartTime` `visibleAtStartOrEnd`.
fn visible(c: &(f64, f64, f32, f32)) -> bool {
    c.2 > 0.0 || c.3 > 0.0
}

impl Sprite {
    /// lazer: `StoryboardSprite.StartTime` (and `EarliestTransformTime`).
    fn start_time(&self) -> f64 {
        let mut alpha: Vec<&(f64, f64, f32, f32)> = Vec::new();
        for g in std::iter::once(&self.commands).chain(&self.loops) {
            for c in &g.alpha {
                alpha.push(c);
                if visible(c) {
                    break;
                }
            }
        }
        if !alpha.is_empty() {
            let first = alpha.iter().copied().fold(None::<&(f64, f64, f32, f32)>, |m, c| match m {
                Some(m) if m.0 <= c.0 => Some(m),
                _ => Some(c),
            });
            let first_real = alpha.iter().copied().filter(|c| visible(c)).fold(None::<&(f64, f64, f32, f32)>, |m, c| match m {
                Some(m) if m.0 <= c.0 => Some(m),
                _ => Some(c),
            });
            if let (Some(first), Some(real)) = (first, first_real)
                && first.2 == 0.0
            {
                return real.0;
            }
        }
        self.loops.iter().fold(self.commands.start, |m, l| m.min(l.start))
    }
}

/// lazer: `LegacyStoryboardDecoder` `currentCommandsGroup`: which command list the indented lines add to. It outlives the sprite it
/// was made on, as in lazer: an indented line right after a new sprite line can still add to the old one.
#[derive(Clone, Copy)]
enum Current {
    None,
    Commands(usize),
    Loop(usize, usize),
    /// A trigger group: its commands never reach `StartTime`.
    Trigger,
}

/// lazer: `LegacyStoryboardDecoder` state (`storyboardSprite`, `currentCommandsGroup`, `variables`).
#[derive(Default)]
struct Decoder {
    sprites: Vec<Sprite>,
    /// Sample start times.
    samples: Vec<f64>,
    sprite: Option<usize>,
    current: Option<Current>,
    variables: Vec<(String, String)>,
}

const VIDEO_EXTENSIONS: [&str; 7] = [".mp4", ".mov", ".avi", ".flv", ".mpg", ".wmv", ".m4v"];
const EVENT_TYPES: [(&str, i32); 7] = [("Background", 0), ("Video", 1), ("Break", 2), ("Colour", 3), ("Sprite", 4), ("Sample", 5), ("Animation", 6)];
const LAYERS: [&str; 6] = ["Background", "Fail", "Pass", "Foreground", "Overlay", "Video"];
const ORIGINS: [&str; 10] = ["TopLeft", "Centre", "CentreLeft", "TopRight", "BottomCentre", "TopCentre", "Custom", "CentreRight", "BottomLeft", "BottomRight"];

/// .NET `Enum.Parse` / `TryParse` on a string: a name (case-sensitive) or any integer, surrounding blanks ignored.
fn enum_parse(s: &str, names: &[&str]) -> Option<i32> {
    let s = s.trim();
    if s.starts_with(|c: char| c.is_ascii_digit() || c == '-' || c == '+') {
        return s.parse::<i32>().ok();
    }
    names.iter().position(|n| *n == s).map(|i| i as i32)
}

/// lazer: `Parsing.ParseDouble` (invariant culture, limit `int.MaxValue`, no NaN).
fn parse_double(s: &str, limit: f64) -> Option<f64> {
    let v: f64 = s.trim().parse().ok()?;
    (!v.is_nan() && v >= -limit && v <= limit).then_some(v)
}

/// lazer: `Parsing.ParseFloat`.
fn parse_float(s: &str, limit: f32) -> Option<f32> {
    let v: f32 = s.trim().parse().ok()?;
    (!v.is_nan() && v >= -limit && v <= limit).then_some(v)
}

/// lazer: `Parsing.MAX_PARSE_VALUE`.
const MAX_PARSE: f64 = i32::MAX as f64;
/// lazer: `Parsing.MAX_COORDINATE_VALUE`.
const MAX_COORD: f32 = 131072.0;

/// lazer: `Parsing.ParseDouble` with its default limit.
fn double(s: &str) -> Option<f64> {
    parse_double(s, MAX_PARSE)
}

/// lazer: `Parsing.ParseFloat` with its default limit.
fn float(s: &str) -> Option<f32> {
    parse_float(s, MAX_PARSE as f32)
}

/// lazer: `Parsing.ParseInt` (the limit rejects `int.MinValue`).
fn int(s: &str) -> Option<i32> {
    s.trim().parse::<i32>().ok().filter(|v| *v >= -i32::MAX)
}

impl Decoder {
    /// lazer: `Storyboard.EarliestEventTime` (every layer's elements but `StoryboardVideo`).
    fn earliest(&self) -> Option<f64> {
        let samples = self.samples.iter().copied();
        let sprites = self.sprites.iter().filter(|s| !s.video).map(Sprite::start_time);
        samples.chain(sprites).reduce(f64::min)
    }

    /// lazer: `LegacyDecoder.ParseStreamInto` for one file.
    fn decode(&mut self, text: &str) {
        let mut section = Section::General;
        for raw in text.split(['\r', '\n']) {
            // Ignore object and timing data, but keep looking for later section headers.
            if section == Section::Other && !raw.starts_with('[') {
                continue;
            }
            let trimmed = raw.trim_start();
            if trimmed.is_empty() || trimmed.starts_with("//") {
                continue;
            }
            let mut line = raw;
            if section != Section::Metadata
                && let Some(i) = line.find("//")
                && i > 0
            {
                line = &line[..i];
            }
            let line = line.trim_end();
            if line.starts_with('[') && line.ends_with(']') && line.len() >= 2 {
                let name = &line[1..line.len() - 1];
                section = match name.trim() {
                    "General" => Section::General,
                    "Metadata" => Section::Metadata,
                    "Events" => Section::Events,
                    "Variables" => Section::Variables,
                    "Editor" | "Difficulty" | "TimingPoints" | "Colours" | "HitObjects" | "Fonts" | "CatchTheBeat" | "Mania" => Section::Other,
                    // a number is a section value too; anything else leaves `Enum.TryParse`'s default, `General`
                    n => match n.parse::<i32>() {
                        Ok(0) => Section::General,
                        Ok(_) => Section::Other,
                        Err(_) => Section::General,
                    },
                };
                continue;
            }
            match section {
                Section::Events => {
                    // A line that fails to parse is skipped (lazer logs it and goes on).
                    let _ = self.event(line);
                }
                Section::Variables => {
                    // SplitKeyVal(line, '=', shouldTrim: false)
                    let (k, v) = line.split_once('=').unwrap_or((line, ""));
                    match self.variables.iter_mut().find(|(key, _)| key == k) {
                        Some(slot) => slot.1 = v.to_string(),
                        None => self.variables.push((k.to_string(), v.to_string())),
                    }
                }
                _ => {}
            }
        }
    }

    /// lazer: `LegacyStoryboardDecoder.handleEvents`. `None` stands for the exception lazer throws.
    fn event(&mut self, line: &str) -> Option<()> {
        let mut line = Cow::Borrowed(line);
        if line.contains('$') {
            for (k, v) in &self.variables {
                if !k.is_empty() {
                    line = Cow::Owned(line.replace(k.as_str(), v));
                }
            }
        }
        let depth = line.chars().take_while(|c| *c == ' ' || *c == '_').count();
        let split: Vec<&str> = line[depth..].split(',').collect();
        let at = |i: usize| split.get(i).copied();

        if depth == 0 {
            self.sprite = None;
            let kind = enum_parse(at(0)?, &EVENT_TYPES.map(|e| e.0))?;
            match kind {
                1 => {
                    let _offset = int(at(1)?)?;
                    let path = clean_filename(at(2)?);
                    let ext = path.rfind('.').map(|i| path[i..].to_ascii_lowercase()).unwrap_or_default();
                    if VIDEO_EXTENSIONS.contains(&ext.as_str()) {
                        self.push_sprite(true);
                    }
                }
                4 | 6 => {
                    enum_parse(at(1)?, &LAYERS)?;
                    enum_parse(at(2)?, &ORIGINS)?;
                    let _path = clean_filename(at(3)?);
                    parse_float(at(4)?, MAX_COORD)?;
                    parse_float(at(5)?, MAX_COORD)?;
                    if kind == 6 {
                        int(at(6)?)?;
                        double(at(7)?)?;
                        if let Some(t) = at(8) {
                            enum_parse(t, &["LoopForever", "LoopOnce"])?;
                        }
                    }
                    self.push_sprite(false);
                }
                5 => {
                    let time = double(at(1)?)?;
                    enum_parse(at(2)?, &LAYERS)?;
                    let _path = clean_filename(at(3)?);
                    if let Some(v) = at(4) {
                        float(v)?;
                    }
                    self.samples.push(time);
                }
                _ => {}
            }
            return Some(());
        }

        if depth < 2 {
            self.current = Some(self.sprite.map_or(Current::None, Current::Commands));
        }
        match at(0)? {
            "T" => {
                at(1)?;
                if let Some(s) = at(2) {
                    double(s)?;
                }
                if let Some(s) = at(3) {
                    double(s)?;
                }
                if let Some(s) = at(4) {
                    int(s)?;
                }
                self.current = Some(if self.sprite.is_some() { Current::Trigger } else { Current::None });
            }
            "L" => {
                let start = double(at(1)?)?;
                int(at(2)?)?;
                self.current = Some(match self.sprite {
                    Some(s) => {
                        self.sprites[s].loops.push(Group::new(start));
                        Current::Loop(s, self.sprites[s].loops.len() - 1)
                    }
                    None => Current::None,
                });
            }
            kind => {
                let start_text = at(2)?;
                let end_text = match at(3)? {
                    "" => start_text,
                    t => t,
                };
                int(at(1)?)?;
                let start = double(start_text)?;
                let end = double(end_text)?;
                let mut alpha = None;
                match kind {
                    "F" | "S" | "R" | "MX" | "MY" => {
                        let a = float(at(4)?)?;
                        let b = match at(5) {
                            Some(t) => float(t)?,
                            None => a,
                        };
                        alpha = (kind == "F").then_some((a, b));
                    }
                    "V" | "M" => {
                        float(at(4)?)?;
                        float(at(5)?)?;
                        if let Some(t) = at(6) {
                            float(t)?;
                        }
                        if let Some(t) = at(7) {
                            float(t)?;
                        }
                    }
                    "C" => {
                        for i in 4..=6 {
                            float(at(i)?)?;
                        }
                        for i in 7..=9 {
                            if let Some(t) = at(i) {
                                float(t)?;
                            }
                        }
                    }
                    "P" => {
                        at(4)?;
                    }
                    _ => return None,
                }
                // `P` with a letter lazer does not know adds nothing.
                if kind == "P" && !matches!(at(4)?, "A" | "H" | "V") {
                    return Some(());
                }
                match self.current {
                    Some(Current::Commands(s)) => self.sprites[s].commands.add(start, end, alpha),
                    Some(Current::Loop(s, l)) => self.sprites[s].loops[l].add(start, end, alpha),
                    _ => {}
                }
            }
        }
        Some(())
    }

    /// lazer: `LegacyStoryboardDecoder.handleEvents` (`storyboardSprite = new ...`, added to its layer).
    fn push_sprite(&mut self, video: bool) {
        self.sprites.push(Sprite { video, commands: Group::new(0.0), loops: Vec::new() });
        self.sprite = Some(self.sprites.len() - 1);
    }
}

/// lazer: `LegacyDecoder.CleanFilename` (without the path separator step, which cannot change an extension).
fn clean_filename(path: &str) -> String {
    path.replace("\\\\", "\\").trim_matches('"').to_string()
}
