//! `skin.ini`: lazer's `LegacySkinDecoder` + `LegacyDecoder` + `SkinConfiguration`, ported rule for rule.
//!
//! What matters (all STRONG, read in `osu.Game/Beatmaps/Formats/LegacyDecoder.cs` and `Skinning/LegacySkinDecoder.cs`):
//!
//! - The file is read like .NET's `StreamReader` with BOM detection: a UTF-8 byte-order mark is dropped,
//!   lines end at `\r`, `\n` or `\r\n`, bad UTF-8 bytes become U+FFFD.
//! - Lines before the first `[Section]` belong to `[General]`. A section header is a line (after the
//!   comment cut and trailing-space trim) that starts with `[` and ends with `]`. Section names are matched
//!   like `Enum.TryParse` (case-sensitive); an unknown name leaves the parser in `[General]`.
//! - A blank line or a line whose first non-blank characters are `//` is skipped. In every section except
//!   `[Metadata]` the text from the first `//` that is not at index 0 is cut off.
//! - `[Colours]` (and `[CatchTheBeat]`, with alpha): `Name: r,g,b[,a]`. A bad line is dropped. `Combo1`..`Combo8`
//!   append to the combo colour list in file order (a repeated key appends again); anything else is stored by key.
//! - Every other `key: value` line of every other section, including `[Fonts]`, `[Mania]` and a second `[General]`,
//!   goes into one flat dictionary, later lines replacing earlier ones. Keys are case-sensitive.
//!   Only `Name`, `Author` and `Version` of `[General]` are kept out of it.
//! - `Version: latest` = 2.7. A number sets that version. Anything else leaves it unchanged. A skin.ini without
//!   a `Version` line reads as version 1.0; a skin without any skin.ini reads as 2.7 (latest).

use std::collections::HashMap;

/// An 8-bit RGBA colour (lazer `Color4(byte, byte, byte, byte)`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Colour {
    pub r: u8,
    pub g: u8,
    pub b: u8,
    pub a: u8,
}

impl Colour {
    pub const fn new(r: u8, g: u8, b: u8, a: u8) -> Self {
        Colour { r, g, b, a }
    }
    pub const WHITE: Colour = Colour::new(255, 255, 255, 255);
    pub const BLACK: Colour = Colour::new(0, 0, 0, 255);
    /// `r/255` etc. as lazer's `Color4` holds it.
    pub fn to_f32(self) -> [f32; 4] {
        [self.r as f32 / 255.0, self.g as f32 / 255.0, self.b as f32 / 255.0, self.a as f32 / 255.0]
    }
}

/// lazer: SkinConfiguration.LATEST_VERSION
pub const LATEST_VERSION: f64 = 2.7;

/// lazer: SkinConfiguration.DEFAULT_COMBO_COLOURS
pub const DEFAULT_COMBO_COLOURS: [Colour; 4] = [
    Colour::new(255, 192, 0, 255),
    Colour::new(0, 202, 0, 255),
    Colour::new(18, 124, 255, 255),
    Colour::new(242, 24, 57, 255),
];

/// lazer: LegacyDecoder.MAX_COMBO_COLOUR_COUNT
const MAX_COMBO_COLOUR_COUNT: i64 = 8;

/// lazer: LegacyDecoder.Section
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Section {
    General,
    Editor,
    Metadata,
    Difficulty,
    Events,
    TimingPoints,
    Colours,
    HitObjects,
    Variables,
    Fonts,
    CatchTheBeat,
    Mania,
    /// A numeric name such as `[99]` that `Enum.TryParse` accepts but no section has.
    Undefined,
}

const SECTION_NAMES: [(&str, Section); 12] = [
    ("General", Section::General),
    ("Editor", Section::Editor),
    ("Metadata", Section::Metadata),
    ("Difficulty", Section::Difficulty),
    ("Events", Section::Events),
    ("TimingPoints", Section::TimingPoints),
    ("Colours", Section::Colours),
    ("HitObjects", Section::HitObjects),
    ("Variables", Section::Variables),
    ("Fonts", Section::Fonts),
    ("CatchTheBeat", Section::CatchTheBeat),
    ("Mania", Section::Mania),
];

fn section_from_value(v: i64) -> Section {
    usize::try_from(v).ok().and_then(|i| SECTION_NAMES.get(i)).map(|s| s.1).unwrap_or(Section::Undefined)
}

fn section_value(s: Section) -> i64 {
    SECTION_NAMES.iter().position(|x| x.1 == s).map(|i| i as i64).unwrap_or(-1)
}

/// lazer: LegacyDecoder.ParseStreamInto, `Enum.TryParse(line[1..^1], out section)`.
/// A failed parse leaves `section` at the enum default, which is `General`.
fn parse_section(name: &str) -> Section {
    let t = name.trim_matches(is_net_white);
    if t.is_empty() {
        return Section::General;
    }
    let first = t.chars().next().unwrap();
    if first.is_ascii_digit() || first == '-' || first == '+' {
        return match parse_net_int(t) {
            Some(v) => section_from_value(v as i64),
            None => Section::General,
        };
    }
    let mut value: i64 = 0;
    for tok in t.split(',') {
        let tok = tok.trim_matches(is_net_white);
        if let Some((_, s)) = SECTION_NAMES.iter().find(|(n, _)| *n == tok) {
            value |= section_value(*s);
        } else if let Some(v) = parse_net_int(tok) {
            value |= v as i64;
        } else {
            return Section::General;
        }
    }
    section_from_value(value)
}

/// The parsed `skin.ini` (lazer: `SkinConfiguration`).
#[derive(Debug, Clone)]
pub struct SkinConfig {
    /// `[General] Name` (lazer: `SkinInfo.Name`); `None` when the file has none.
    pub name: Option<String>,
    /// `[General] Author`.
    pub author: Option<String>,
    /// lazer `LegacyVersion` (a `decimal?`; `f64` here, exact for every real skin.ini value).
    pub legacy_version: Option<f64>,
    pub is_latest_version: bool,
    /// `Combo1`..`Combo8` in file order (lazer `CustomComboColours`).
    pub custom_combo_colours: Vec<Colour>,
    /// Every other `[Colours]` entry by key (lazer `CustomColours`).
    pub custom_colours: HashMap<String, Colour>,
    /// lazer `ConfigDictionary`: every other `key: value` line of the file.
    pub values: HashMap<String, String>,
    /// lazer `AllowDefaultComboColoursFallback` (true for user skins, false for a beatmap skin).
    pub allow_default_combo_colours: bool,
}

impl SkinConfig {
    /// A skin without any skin.ini. lazer: Skin constructor, no-configuration branch.
    pub fn latest() -> Self {
        SkinConfig {
            name: None,
            author: None,
            legacy_version: Some(LATEST_VERSION),
            is_latest_version: true,
            custom_combo_colours: Vec::new(),
            custom_colours: HashMap::new(),
            values: HashMap::new(),
            allow_default_combo_colours: true,
        }
    }

    /// The object the decoder starts from. lazer: LegacySkinDecoder.CreateTemplateObject (version 1.0, not "latest").
    pub fn template() -> Self {
        SkinConfig { legacy_version: Some(1.0), is_latest_version: false, ..Self::latest() }
    }

    /// Parses skin.ini bytes onto a template object. lazer: `LegacySkinDecoder` via `Skin.ParseConfigurationStream`.
    pub fn parse(bytes: &[u8]) -> Self {
        let mut c = Self::template();
        c.parse_into(bytes);
        c
    }

    /// Parses skin.ini bytes onto this object (lazer: `DecodeInto`); used after `SetDefaultConfiguration`-style presets.
    pub fn parse_into(&mut self, bytes: &[u8]) {
        let text = decode_text(bytes);
        let mut section = Section::General;
        for raw in split_lines(&text) {
            // lazer: LegacyDecoder.ShouldSkipLine
            if raw.trim_matches(is_net_white).is_empty() || raw.trim_start_matches(is_net_white).starts_with("//") {
                continue;
            }
            // Comments are not stripped from metadata lines.
            let line = if section != Section::Metadata { strip_comments(raw) } else { raw };
            let line = line.trim_end_matches(is_net_white);
            if line.starts_with('[') && line.ends_with(']') && line.len() >= 2 {
                section = parse_section(&line[1..line.len() - 1]);
                continue;
            }
            self.parse_line(section, line);
        }
    }

    // lazer: LegacySkinDecoder.ParseLine (+ LegacyDecoder.ParseLine). A line that "throws" in lazer is dropped.
    fn parse_line(&mut self, section: Section, line: &str) {
        if section != Section::Colours {
            let (key, value) = split_key_val(line);
            match section {
                Section::General => match key {
                    "Name" => {
                        self.name = Some(value.to_string());
                        return;
                    }
                    "Author" => {
                        self.author = Some(value.to_string());
                        return;
                    }
                    "Version" => {
                        if value == "latest" {
                            self.legacy_version = Some(LATEST_VERSION);
                            self.is_latest_version = true;
                        } else if let Some(v) = parse_decimal_point_only(value) {
                            self.legacy_version = Some(v);
                            self.is_latest_version = false;
                        }
                        return;
                    }
                    _ => {}
                },
                // osu!catch's section only has colour settings, lazer handles the whole section.
                Section::CatchTheBeat => {
                    self.handle_colours(line, true);
                    return;
                }
                _ => {}
            }
            if !key.is_empty() {
                self.values.insert(key.to_string(), value.to_string());
            }
        }
        if section == Section::Colours {
            self.handle_colours(line, false);
        }
    }

    // lazer: LegacyDecoder.HandleColours / convertSettingStringToColor4
    fn handle_colours(&mut self, line: &str, allow_alpha: bool) {
        let (key, value) = split_key_val(line);
        let split: Vec<&str> = value.split(',').collect();
        if split.len() != 3 && split.len() != 4 {
            return;
        }
        let alpha = if allow_alpha && split.len() == 4 {
            match parse_net_byte(split[3]) {
                Some(a) => a,
                None => return,
            }
        } else {
            255
        };
        let (Some(r), Some(g), Some(b)) = (parse_net_byte(split[0]), parse_net_byte(split[1]), parse_net_byte(split[2])) else {
            return;
        };
        let colour = Colour::new(r, g, b, alpha);
        let is_combo = key.starts_with("Combo")
            && parse_net_int(&key[5..]).is_some_and(|i| (1..=MAX_COMBO_COLOUR_COUNT).contains(&(i as i64)));
        if is_combo {
            self.custom_combo_colours.push(colour);
        } else {
            self.custom_colours.insert(key.to_string(), colour);
        }
    }

    // ---- lazer: SkinConfiguration.ComboColours --------------------------------------------------------------

    /// The combo colours: the skin's own when it lists any, else lazer's four defaults, else `None`
    /// (beatmap skins only). lazer: `SkinConfiguration.ComboColours`.
    pub fn combo_colours(&self) -> Option<&[Colour]> {
        if !self.custom_combo_colours.is_empty() {
            Some(&self.custom_combo_colours)
        } else if self.allow_default_combo_colours {
            Some(&DEFAULT_COMBO_COLOURS)
        } else {
            None
        }
    }

    /// lazer: LegacySkin.GetComboColour (`ComboColours[colourIndex % Count]`).
    pub fn combo_colour(&self, index: usize) -> Option<Colour> {
        let list = self.combo_colours()?;
        list.get(index % list.len()).copied()
    }

    // ---- lazer: LegacySkin.genericLookup ----------------------------------------------------------------------

    /// lazer `GetConfig<_, string>`: the raw text.
    pub fn get_string(&self, key: &str) -> Option<&str> {
        self.values.get(key).map(String::as_str)
    }

    /// lazer `GetConfig<_, bool>`: `true`/`false` (any case), else an integer where non-zero is true
    /// ("1", "2", "-1" are all true). Text that is neither gives `None`.
    pub fn get_bool(&self, key: &str) -> Option<bool> {
        let v = self.values.get(key)?;
        let t = v.trim_matches(is_net_white);
        if t.eq_ignore_ascii_case("true") {
            return Some(true);
        }
        if t.eq_ignore_ascii_case("false") {
            return Some(false);
        }
        parse_net_int(v).map(|i| i != 0)
    }

    /// lazer `GetConfig<_, int>` (`int.Parse`: optional sign and digits).
    pub fn get_i32(&self, key: &str) -> Option<i32> {
        parse_net_int(self.values.get(key)?)
    }

    /// lazer `GetConfig<_, float>` (`float.Parse` with `NumberStyles.Float | AllowThousands`, invariant culture).
    pub fn get_f32(&self, key: &str) -> Option<f32> {
        parse_net_float(self.values.get(key)?)
    }

    /// `[Colours]` entry by key (lazer `CustomColours`; keys are case-sensitive).
    pub fn colour(&self, key: &str) -> Option<Colour> {
        self.custom_colours.get(key).copied()
    }

    // ---- named values lazer reads (None when the key is absent or does not parse) -------------------------

    /// lazer `LegacySetting.Version` as the skin itself answers it.
    pub fn version(&self) -> f64 {
        self.legacy_version.unwrap_or(LATEST_VERSION)
    }
    /// `CursorCentre` (lazer default when absent: true). lazer: OsuSkinConfiguration.CursorCentre.
    pub fn cursor_centre(&self) -> Option<bool> {
        self.get_bool("CursorCentre")
    }
    /// `CursorExpand` (lazer default true). Read by OsuCursor.
    pub fn cursor_expand(&self) -> Option<bool> {
        self.get_bool("CursorExpand")
    }
    /// `CursorRotate` (lazer default true).
    pub fn cursor_rotate(&self) -> Option<bool> {
        self.get_bool("CursorRotate")
    }
    /// `CursorTrailRotate` (lazer default true).
    pub fn cursor_trail_rotate(&self) -> Option<bool> {
        self.get_bool("CursorTrailRotate")
    }
    /// `HitCircleOverlayAboveNumber`, else the misspelt `HitCircleOverlayAboveNumer`. lazer default true.
    /// lazer: OsuLegacySkinTransformer.GetConfig (line 317).
    pub fn hit_circle_overlay_above_number(&self) -> Option<bool> {
        self.get_bool("HitCircleOverlayAboveNumber").or_else(|| self.get_bool("HitCircleOverlayAboveNumer"))
    }
    /// `SpinnerFrequencyModulate` (lazer default true).
    pub fn spinner_frequency_modulate(&self) -> Option<bool> {
        self.get_bool("SpinnerFrequencyModulate")
    }
    /// `SpinnerNoBlink`; lazer blinks unless this is exactly true.
    pub fn spinner_no_blink(&self) -> Option<bool> {
        self.get_bool("SpinnerNoBlink")
    }
    /// `AllowSliderBallTint`; lazer tints the ball with the combo colour only when this is exactly true.
    pub fn allow_slider_ball_tint(&self) -> Option<bool> {
        self.get_bool("AllowSliderBallTint")
    }
    /// `LayeredHitSounds`; only `Some(false)` changes anything in lazer.
    pub fn layered_hit_sounds(&self) -> Option<bool> {
        self.get_bool("LayeredHitSounds")
    }
    /// `AnimationFramerate`.
    pub fn animation_framerate(&self) -> Option<i32> {
        self.get_i32("AnimationFramerate")
    }
    pub fn hit_circle_prefix(&self) -> Option<&str> {
        self.get_string("HitCirclePrefix")
    }
    pub fn hit_circle_overlap(&self) -> Option<f32> {
        self.get_f32("HitCircleOverlap")
    }
    pub fn score_prefix(&self) -> Option<&str> {
        self.get_string("ScorePrefix")
    }
    pub fn score_overlap(&self) -> Option<f32> {
        self.get_f32("ScoreOverlap")
    }
    pub fn combo_prefix(&self) -> Option<&str> {
        self.get_string("ComboPrefix")
    }
    pub fn combo_overlap(&self) -> Option<f32> {
        self.get_f32("ComboOverlap")
    }
    /// `[Colours] SliderBorder`. lazer: OsuSkinColour.SliderBorder (absent = white).
    pub fn slider_border(&self) -> Option<Colour> {
        self.colour("SliderBorder")
    }
    /// `[Colours] SliderTrackOverride` (absent = the combo colour).
    pub fn slider_track_override(&self) -> Option<Colour> {
        self.colour("SliderTrackOverride")
    }
    /// `[Colours] SliderBall` (absent = white).
    pub fn slider_ball(&self) -> Option<Colour> {
        self.colour("SliderBall")
    }
    /// `[Colours] SpinnerBackground` (absent = 100,100,100).
    pub fn spinner_background(&self) -> Option<Colour> {
        self.colour("SpinnerBackground")
    }
    /// `[Colours] StarBreakAdditive` (absent = 255,182,193).
    pub fn star_break_additive(&self) -> Option<Colour> {
        self.colour("StarBreakAdditive")
    }
    /// `[Colours] InputOverlayText` (absent = black). lazer: LegacySkin.legacySettingLookup.
    pub fn input_overlay_text(&self) -> Colour {
        self.colour("InputOverlayText").unwrap_or(Colour::BLACK)
    }
}

// ---------------------------------------------------------------------------------------------------------------
// text handling

/// .NET `char.IsWhiteSpace` (close enough: Unicode White_Space).
fn is_net_white(c: char) -> bool {
    c.is_whitespace()
}

/// lazer: LineBufferedReader = `StreamReader(stream, Encoding.UTF8, detectEncodingFromByteOrderMarks: true)`.
pub(crate) fn decode_text(b: &[u8]) -> String {
    let utf16 = |bytes: &[u8], le: bool| -> String {
        let units = bytes.chunks_exact(2).map(|p| if le { u16::from_le_bytes([p[0], p[1]]) } else { u16::from_be_bytes([p[0], p[1]]) });
        char::decode_utf16(units).map(|r| r.unwrap_or('\u{FFFD}')).collect()
    };
    let utf32 = |bytes: &[u8], le: bool| -> String {
        bytes
            .chunks_exact(4)
            .map(|p| {
                let v = if le { u32::from_le_bytes([p[0], p[1], p[2], p[3]]) } else { u32::from_be_bytes([p[0], p[1], p[2], p[3]]) };
                char::from_u32(v).unwrap_or('\u{FFFD}')
            })
            .collect()
    };
    if b.starts_with(&[0xEF, 0xBB, 0xBF]) {
        String::from_utf8_lossy(&b[3..]).into_owned()
    } else if b.starts_with(&[0xFF, 0xFE, 0, 0]) {
        utf32(&b[4..], true)
    } else if b.starts_with(&[0xFF, 0xFE]) {
        utf16(&b[2..], true)
    } else if b.starts_with(&[0xFE, 0xFF]) {
        utf16(&b[2..], false)
    } else if b.starts_with(&[0, 0, 0xFE, 0xFF]) {
        utf32(&b[4..], false)
    } else {
        String::from_utf8_lossy(b).into_owned()
    }
}

/// .NET `StreamReader.ReadLine`: a line ends at `\r`, `\n` or `\r\n`; the last line needs no terminator.
pub(crate) fn split_lines(text: &str) -> Vec<&str> {
    let mut out = Vec::new();
    let bytes = text.as_bytes();
    let mut start = 0;
    let mut i = 0;
    while i < bytes.len() {
        match bytes[i] {
            b'\n' => {
                out.push(&text[start..i]);
                i += 1;
                start = i;
            }
            b'\r' => {
                out.push(&text[start..i]);
                i += 1;
                if i < bytes.len() && bytes[i] == b'\n' {
                    i += 1;
                }
                start = i;
            }
            _ => i += 1,
        }
    }
    if start < bytes.len() {
        out.push(&text[start..]);
    }
    out
}

/// lazer: LegacyDecoder.StripComments (`index > 0` only).
fn strip_comments(line: &str) -> &str {
    match line.find("//") {
        Some(i) if i > 0 => &line[..i],
        _ => line,
    }
}

/// lazer: LegacyDecoder.SplitKeyVal (`:` once, both sides trimmed).
fn split_key_val(line: &str) -> (&str, &str) {
    match line.split_once(':') {
        Some((k, v)) => (k.trim_matches(is_net_white), v.trim_matches(is_net_white)),
        None => (line.trim_matches(is_net_white), ""),
    }
}

// ---------------------------------------------------------------------------------------------------------------
// number parsing the way the .NET calls lazer uses behave

fn split_sign(s: &str) -> (bool, &str) {
    match s.as_bytes().first() {
        Some(b'-') => (true, &s[1..]),
        Some(b'+') => (false, &s[1..]),
        _ => (false, s),
    }
}

/// `int.Parse(s)` / `int.TryParse(s)`: white space, optional sign, digits.
pub(crate) fn parse_net_int(s: &str) -> Option<i32> {
    let t = s.trim_matches(is_net_white);
    let (neg, digits) = split_sign(t);
    if digits.is_empty() || !digits.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let v: i64 = digits.parse::<i64>().ok()?;
    i32::try_from(if neg { -v } else { v }).ok()
}

/// `byte.Parse(s)`: as `int.Parse`, range 0..=255.
fn parse_net_byte(s: &str) -> Option<u8> {
    let t = s.trim_matches(is_net_white);
    let (neg, digits) = split_sign(t);
    if digits.is_empty() || !digits.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let v: i64 = digits.parse::<i64>().ok()?;
    u8::try_from(if neg { -v } else { v }).ok()
}

/// `decimal.TryParse(s, NumberStyles.AllowDecimalPoint, Invariant)`: digits with at most one `.`.
fn parse_decimal_point_only(s: &str) -> Option<f64> {
    let mut dots = 0;
    let mut digits = 0;
    for c in s.chars() {
        match c {
            '0'..='9' => digits += 1,
            '.' => dots += 1,
            _ => return None,
        }
    }
    if digits == 0 || dots > 1 {
        return None;
    }
    s.parse::<f64>().ok()
}

/// `float.Parse(s, NumberStyles.Float | NumberStyles.AllowThousands, InvariantCulture)`.
pub(crate) fn parse_net_float(s: &str) -> Option<f32> {
    let t = s.trim_matches(|c: char| is_net_white(c) || c == '\0');
    let (neg, body) = split_sign(t);
    let lower = body.to_ascii_lowercase();
    if lower == "nan" {
        return Some(f32::NAN);
    }
    if lower == "infinity" || body == "\u{221E}" {
        return Some(if neg { f32::NEG_INFINITY } else { f32::INFINITY });
    }
    let mut clean = String::new();
    if neg {
        clean.push('-');
    }
    let mut chars = body.chars().peekable();
    let mut int_digits = 0;
    while let Some(&c) = chars.peek() {
        if c.is_ascii_digit() {
            clean.push(c);
            int_digits += 1;
        } else if c == ',' && int_digits > 0 {
            // thousands separator: ignored
        } else {
            break;
        }
        chars.next();
    }
    let mut frac_digits = 0;
    if chars.peek() == Some(&'.') {
        chars.next();
        clean.push('.');
        while let Some(&c) = chars.peek() {
            if c.is_ascii_digit() {
                clean.push(c);
                frac_digits += 1;
                chars.next();
            } else {
                break;
            }
        }
    }
    if int_digits + frac_digits == 0 {
        return None;
    }
    if matches!(chars.peek(), Some('e') | Some('E')) {
        chars.next();
        clean.push('e');
        if let Some(&c) = chars.peek()
            && (c == '+' || c == '-')
        {
            clean.push(c);
            chars.next();
        }
        let mut exp_digits = 0;
        while let Some(&c) = chars.peek() {
            if c.is_ascii_digit() {
                clean.push(c);
                exp_digits += 1;
                chars.next();
            } else {
                break;
            }
        }
        if exp_digits == 0 {
            return None;
        }
    }
    if chars.next().is_some() {
        return None;
    }
    if clean.ends_with('.') {
        clean.push('0');
    }
    if clean.starts_with('.') || clean.starts_with("-.") {
        clean = clean.replacen('.', "0.", 1);
    }
    clean.parse::<f32>().ok()
}
