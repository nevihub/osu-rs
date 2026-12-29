//! lazer's replay files (`.osr`, the legacy score format with lazer's `LegacyReplaySoloScoreInfo` appended): reading and writing
//! for osu!standard. Headless.
//!
//! lazer: osu.Game/Scoring/Legacy/LegacyScoreDecoder.cs (Parse, readLegacyReplay, readCompressedData),
//! LegacyScoreEncoder.cs (Encode, createReplayData, compress), LegacyReplaySoloScoreInfo.cs,
//! osu.Game/IO/Legacy/SerializationReader.cs and SerializationWriter.cs (strings, byte arrays, dates),
//! osu.Game.Rulesets.Osu/Replays/OsuReplayFrame.cs (FromLegacy, ToLegacy).
//!
//! The frames come out as [`osu_judge::ReplayFrame`] (map time, cursor, left and right buttons). A replay is
//! judged by `osu_judge::run_replay` / `ReplayStepper`, which is what lazer does with the same frames.
//! [`Osr::decode_header`] reads only the fields before the compressed replay data (no LZMA, no frames), for
//! listing many files; [`Osr::decode`] shares that read, so the two cannot drift.
//!
//! shortcut: the health graph is kept as the file's text and not decoded, `LegacyOnlineID` and the seed frame are read and
//! dropped, and a `.osr` of another ruleset is refused. Replays of maps older than file version 5 need the decoder's
//! `EARLY_VERSION_TIMING_OFFSET` shift of lazer: pass it to [`Osr::frames`].

#![forbid(unsafe_code)]

use lzma_rust2::{LzmaOptions, LzmaReader, LzmaWriter};
use osu_judge::ReplayFrame;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::io::{Read, Write};

/// `LegacyScoreEncoder.LATEST_VERSION`
pub const LATEST_VERSION: i32 = 30000019;
/// `LegacyScoreEncoder.FIRST_LAZER_VERSION`
pub const FIRST_LAZER_VERSION: i32 = 30000000;
/// 0001-01-01 to 1970-01-01 in .NET ticks (100 ns).
const UNIX_EPOCH_TICKS: i64 = 621_355_968_000_000_000;

#[derive(Debug, thiserror::Error)]
pub enum OsrError {
    #[error("the replay file ends early or is damaged: {0}")]
    Truncated(String),
    #[error("the replay is for ruleset {0}, only osu!standard (0) is supported")]
    Ruleset(u8),
    #[error("the replay data does not decompress: {0}")]
    Lzma(String),
    #[error("the replay's frames do not parse: {0}")]
    Frames(String),
}

type R<T> = Result<T, OsrError>;

/// lazer: APIMod
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ApiMod {
    pub acronym: String,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub settings: BTreeMap<String, serde_json::Value>,
}

impl ApiMod {
    /// `ACRONYM` or `ACRONYM:Property=value;Property=value`, the form `osu_core::Mods::from_codes` reads (lazer's `PascalCase`
    /// property names for the JSON's `snake_case`).
    pub fn to_code(&self) -> String {
        if self.settings.is_empty() {
            return self.acronym.clone();
        }
        let pascal = |s: &str| s.split('_').map(|w| w.chars().next().map(|c| c.to_ascii_uppercase().to_string() + &w[c_len(w)..]).unwrap_or_default()).collect::<String>();
        let value = |v: &serde_json::Value| match v {
            serde_json::Value::String(s) => s.clone(),
            other => other.to_string(),
        };
        let parts: Vec<String> = self.settings.iter().map(|(k, v)| format!("{}={}", pascal(k), value(v))).collect();
        format!("{}:{}", self.acronym, parts.join(";"))
    }
}

fn c_len(w: &str) -> usize {
    w.chars().next().map_or(0, char::len_utf8)
}

/// lazer: LegacyReplaySoloScoreInfo (the JSON appended to the file).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct SoloScoreInfo {
    #[serde(default = "minus_one")]
    pub online_id: i64,
    #[serde(default)]
    pub mods: Vec<ApiMod>,
    #[serde(default)]
    pub statistics: BTreeMap<String, i32>,
    #[serde(default)]
    pub maximum_statistics: BTreeMap<String, i32>,
    #[serde(default)]
    pub client_version: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rank: Option<String>,
    #[serde(default = "minus_one32")]
    pub user_id: i32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub total_score_without_mods: Option<i64>,
    #[serde(default)]
    pub pauses: Vec<i32>,
}

fn minus_one() -> i64 {
    -1
}
fn minus_one32() -> i32 {
    -1
}

impl Default for SoloScoreInfo {
    fn default() -> Self {
        Self {
            online_id: -1,
            mods: vec![],
            statistics: BTreeMap::new(),
            maximum_statistics: BTreeMap::new(),
            client_version: String::new(),
            rank: None,
            user_id: -1,
            total_score_without_mods: None,
            pauses: vec![],
        }
    }
}

/// A replay file.
#[derive(Clone, Debug, PartialEq)]
pub struct Osr {
    pub version: i32,
    pub beatmap_md5: String,
    pub username: String,
    pub n300: u16,
    pub n100: u16,
    pub n50: u16,
    pub geki: u16,
    pub katu: u16,
    pub miss: u16,
    pub total_score: i32,
    pub max_combo: u16,
    pub perfect: bool,
    /// `LegacyMods`
    pub legacy_mods: i32,
    /// The health graph as the file holds it (`time|health,` pairs).
    pub health_graph: String,
    /// `ScoreInfo.Date` as .NET ticks (100 ns since 0001-01-01 UTC).
    pub date_ticks: i64,
    pub legacy_online_id: i64,
    /// The frames with the delta times summed, stable's two leading frames and the seed frame dropped.
    pub frames: Vec<ReplayFrame>,
    /// Lazer's appended JSON; `None` for a stable replay.
    pub info: Option<SoloScoreInfo>,
}

/// The fields of a replay file before its compressed replay data: everything `LegacyScoreDecoder.Parse` reads
/// up to the score's date. Listing thousands of files needs no more than this (about 120 bytes plus the health
/// text), so it need not decompress (or even read) the frames.
#[derive(Clone, Debug, PartialEq)]
pub struct OsrHeader {
    pub version: i32,
    pub beatmap_md5: String,
    pub username: String,
    pub n300: u16,
    pub n100: u16,
    pub n50: u16,
    pub geki: u16,
    pub katu: u16,
    pub miss: u16,
    pub total_score: i32,
    pub max_combo: u16,
    pub perfect: bool,
    /// `LegacyMods`
    pub legacy_mods: i32,
    /// The health graph as the file holds it (`time|health,` pairs), kept as text and not decoded here.
    pub health_graph: String,
    /// `ScoreInfo.Date` as .NET ticks (100 ns since 0001-01-01 UTC).
    pub date_ticks: i64,
}

impl OsrHeader {
    /// `ScoreInfo.Date` in ms since 1970 UTC; the same date [`Osr::decode`] reports for the file.
    pub fn date_ms(&self) -> i64 {
        (self.date_ticks - UNIX_EPOCH_TICKS).div_euclid(10_000)
    }

    /// The mods as a `+`-joined code string from the legacy bits alone (a file older than `FIRST_LAZER_VERSION`
    /// also gains the Classic mod, as in [`Osr::mod_codes`]). For a lazer-written file the mods with their
    /// settings live in the compressed `LegacyReplaySoloScoreInfo`, which a header read does not have.
    pub fn mod_codes(&self) -> String {
        with_classic(self.version, legacy_mod_codes(self.legacy_mods).into_iter().map(str::to_string).collect()).join("+")
    }
}

impl From<OsrHeader> for Osr {
    /// The header as a replay with no frames and no score info: what listing a stable replay needs. A caller
    /// that needs the frames or the score info decodes the whole file instead.
    fn from(h: OsrHeader) -> Osr {
        Osr {
            version: h.version,
            beatmap_md5: h.beatmap_md5,
            username: h.username,
            n300: h.n300,
            n100: h.n100,
            n50: h.n50,
            geki: h.geki,
            katu: h.katu,
            miss: h.miss,
            total_score: h.total_score,
            max_combo: h.max_combo,
            perfect: h.perfect,
            legacy_mods: h.legacy_mods,
            health_graph: h.health_graph,
            date_ticks: h.date_ticks,
            legacy_online_id: -1,
            frames: Vec::new(),
            info: None,
        }
    }
}

/// Appends the Classic mod a pre-lazer file gains (lazer's `LegacyScoreDecoder.Parse`), unless already there.
fn with_classic(version: i32, mut codes: Vec<String>) -> Vec<String> {
    if version < FIRST_LAZER_VERSION && !codes.iter().any(|c| c == "CL" || c.starts_with("CL:")) {
        codes.push("CL".to_string());
    }
    codes
}

impl Osr {
    /// A replay with every number zero, for the caller to fill.
    pub fn new(beatmap_md5: &str, username: &str) -> Osr {
        Osr {
            version: LATEST_VERSION,
            beatmap_md5: beatmap_md5.to_string(),
            username: username.to_string(),
            n300: 0,
            n100: 0,
            n50: 0,
            geki: 0,
            katu: 0,
            miss: 0,
            total_score: 0,
            max_combo: 0,
            perfect: false,
            legacy_mods: 0,
            health_graph: String::new(),
            date_ticks: UNIX_EPOCH_TICKS,
            legacy_online_id: -1,
            frames: Vec::new(),
            info: None,
        }
    }

    /// `ScoreInfo.Date` in ms since 1970 UTC.
    pub fn date_ms(&self) -> i64 {
        (self.date_ticks - UNIX_EPOCH_TICKS).div_euclid(10_000)
    }

    pub fn set_date_ms(&mut self, ms: i64) {
        self.date_ticks = ms * 10_000 + UNIX_EPOCH_TICKS;
    }

    /// The mods as a `+`-joined code string for `osu_core::Mods::from_codes`: the JSON's mods (lazer's replays), else the legacy bits.
    /// A file older than `FIRST_LAZER_VERSION` also gains the Classic mod (lazer's `LegacyScoreDecoder.Parse` appends it
    /// to stable replays' mods).
    pub fn mod_codes(&self) -> String {
        let codes: Vec<String> = match &self.info {
            Some(i) if !i.mods.is_empty() || self.legacy_mods == 0 => i.mods.iter().map(ApiMod::to_code).collect(),
            _ => legacy_mod_codes(self.legacy_mods).into_iter().map(str::to_string).collect(),
        };
        with_classic(self.version, codes).join("+")
    }

    /// The frames shifted by `beatmap_offset_ms` (lazer: `LegacyBeatmapDecoder.EARLY_VERSION_TIMING_OFFSET` for maps older than version 5).
    pub fn frames(&self, beatmap_offset_ms: f64) -> Vec<ReplayFrame> {
        self.frames.iter().map(|f| ReplayFrame { time: f.time + beatmap_offset_ms, ..*f }).collect()
    }
}

/// lazer: `LegacyBeatmapDecoder.EARLY_VERSION_TIMING_OFFSET` for a beatmap of `format_version` (baked into the hit objects of maps older than 5,
/// so the replay file's times are 24 ms earlier than the objects'): add it to the decoded frames, subtract it before writing.
pub fn early_version_offset(format_version: i32) -> f64 {
    if format_version < 5 { 24.0 } else { 0.0 }
}

/// lazer: `OsuRuleset.ConvertFromLegacyMods` as acronyms, mapped to what this game plays.
///
/// The legacy mods this game does not play are dropped (with a log line) instead of failing the replay:
/// Touch Device (`TD`), Autoplay (`AT`, unless Cinema's bit is set) and ScoreV2 (`SV2`) have no mod here.
/// Easy and Hard Rock together are refused by `osu_core::Mods`, so only Hard Rock survives: lazer yields
/// Easy before Hard Rock, and the later mod is the one kept. Everything else follows lazer's conversion:
/// Nightcore replaces Double Time, Perfect replaces Sudden Death and Cinema replaces Autoplay.
pub fn legacy_mod_codes(bits: i32) -> Vec<&'static str> {
    const TABLE: &[(i32, &str)] = &[
        (1 << 0, "NF"),
        (1 << 1, "EZ"),
        (1 << 3, "HD"),
        (1 << 4, "HR"),
        (1 << 5, "SD"),
        (1 << 6, "DT"),
        (1 << 7, "RX"),
        (1 << 8, "HT"),
        (1 << 10, "FL"),
        (1 << 22, "CN"),
        (1 << 12, "SO"),
        (1 << 13, "AP"),
        (1 << 23, "TP"),
    ];
    let has = |b: i32| bits & b != 0;
    // lazer: LegacyMods TouchDevice (bit 2), Autoplay (bit 11, without Cinema) and ScoreV2 (bit 29) - not ported here
    if has(1 << 2) {
        eprintln!("replay: dropping Touch Device (TD), which this game does not play");
    }
    if has(1 << 11) && !has(1 << 22) {
        eprintln!("replay: dropping Autoplay (AT), which this game does not play (the recorded frames play the replay)");
    }
    if has(1 << 29) {
        eprintln!("replay: dropping ScoreV2 (SV2), which this game does not play");
    }
    if has(1 << 1) && has(1 << 4) {
        eprintln!("replay: dropping Easy (EZ) because Hard Rock (HR) is also set and this game cannot combine them");
    }
    let mut v = Vec::new();
    for &(bit, name) in TABLE {
        if !has(bit) {
            continue;
        }
        match name {
            // Nightcore replaces Double Time, Perfect replaces Sudden Death
            "DT" => v.push(if has(1 << 9) { "NC" } else { "DT" }),
            "SD" => v.push(if has(1 << 14) { "PF" } else { "SD" }),
            // EZ+HR together: keep HR (see above)
            "EZ" if has(1 << 4) => {}
            other => v.push(other),
        }
    }
    v
}

/// lazer: `OsuRuleset.ConvertToLegacyMods` for the acronyms of `codes` (a code may carry `:settings`).
pub fn legacy_mod_bits<S: AsRef<str>>(codes: &[S]) -> i32 {
    let mut bits = 0;
    for c in codes {
        bits |= match c.as_ref().split(':').next().unwrap_or("") {
            "NF" => 1,
            "EZ" => 1 << 1,
            "TD" => 1 << 2,
            "HD" => 1 << 3,
            "HR" => 1 << 4,
            "SD" => 1 << 5,
            "DT" => 1 << 6,
            "RX" => 1 << 7,
            "HT" => 1 << 8,
            "NC" => (1 << 6) | (1 << 9),
            "FL" => 1 << 10,
            "AT" => 1 << 11,
            "SO" => 1 << 12,
            "AP" => 1 << 13,
            "PF" => (1 << 5) | (1 << 14),
            "CN" => (1 << 11) | (1 << 22),
            "TP" => 1 << 23,
            "SV2" => 1 << 29,
            _ => 0,
        };
    }
    bits
}

// ---------------------------------------------------------------------------------------------------------------------------------
// reading

struct Cursor<'a> {
    b: &'a [u8],
    at: usize,
}

impl<'a> Cursor<'a> {
    fn take(&mut self, n: usize) -> R<&'a [u8]> {
        let end = self.at.checked_add(n).filter(|&e| e <= self.b.len()).ok_or_else(|| OsrError::Truncated(format!("{n} bytes wanted at {}", self.at)))?;
        let s = &self.b[self.at..end];
        self.at = end;
        Ok(s)
    }
    fn u8(&mut self) -> R<u8> {
        Ok(self.take(1)?[0])
    }
    fn u16(&mut self) -> R<u16> {
        Ok(u16::from_le_bytes(self.take(2)?.try_into().expect("two bytes")))
    }
    fn i32(&mut self) -> R<i32> {
        Ok(i32::from_le_bytes(self.take(4)?.try_into().expect("four bytes")))
    }
    fn i64(&mut self) -> R<i64> {
        Ok(i64::from_le_bytes(self.take(8)?.try_into().expect("eight bytes")))
    }
    /// lazer: SerializationReader.ReadString: a 0 byte is null, else a .NET `BinaryWriter` string (7-bit length, UTF-8).
    fn string(&mut self) -> R<String> {
        if self.u8()? == 0 {
            return Ok(String::new());
        }
        let (mut len, mut shift) = (0usize, 0);
        loop {
            let b = self.u8()?;
            len |= usize::from(b & 0x7F) << shift;
            if b & 0x80 == 0 {
                break;
            }
            shift += 7;
            if shift > 28 {
                return Err(OsrError::Truncated("string length".into()));
            }
        }
        Ok(String::from_utf8_lossy(self.take(len)?).into_owned())
    }
    /// lazer: SerializationReader.ReadByteArray (a negative length is null).
    fn byte_array(&mut self) -> R<&'a [u8]> {
        let n = self.i32()?;
        if n <= 0 {
            return Ok(&[]);
        }
        self.take(n as usize)
    }
}

/// A real replay decompresses to a few MB; anything past this is refused.
const MAX_DECOMPRESSED: u64 = 256 << 20;
/// LZMA dictionary memory the decoder may use, in KiB (256 MiB; stable and lazer write dictionaries of 2 MiB or less).
const LZMA_MEM_LIMIT_KB: u32 = 256 * 1024;
/// More frames than this is refused (a real replay has well under a million).
const MAX_FRAMES: usize = 10_000_000;

/// lazer: LegacyScoreDecoder.readCompressedData: 5 property bytes, 8 bytes of uncompressed size, the LZMA stream.
fn decompress(data: &[u8]) -> R<Vec<u8>> {
    decompress_with(data, MAX_DECOMPRESSED)
}

fn decompress_with(data: &[u8], max: u64) -> R<Vec<u8>> {
    if data.len() < 13 {
        return Err(OsrError::Lzma("input .lzma is too short".into()));
    }
    let out_size = u64::from_le_bytes(data[5..13].try_into().expect("eight bytes"));
    // an unknown size is all ones; a declared size over the limit is refused before decoding
    if out_size != u64::MAX && out_size > max {
        return Err(OsrError::Lzma(format!("a replay of {out_size} bytes is refused")));
    }
    let reader = LzmaReader::new_mem_limit(data, LZMA_MEM_LIMIT_KB, None).map_err(|e| OsrError::Lzma(e.to_string()))?;
    // the header size is not trusted for the allocation, and the stream may not run past the limit
    let mut out = Vec::with_capacity(out_size.min(16 << 20) as usize);
    reader.take(max + 1).read_to_end(&mut out).map_err(|e| OsrError::Lzma(e.to_string()))?;
    if out.len() as u64 > max {
        return Err(OsrError::Lzma(format!("the replay decompresses to more than {max} bytes")));
    }
    Ok(out)
}

/// lazer: LegacyScoreDecoder.readLegacyReplay, up to the conversion to `OsuReplayFrame`s.
fn parse_frames(text: &str) -> R<Vec<ReplayFrame>> {
    // (time, x, y, button state)
    let mut legacy: Vec<(f64, f32, f32, i32)> = Vec::new();
    let mut last_time = 0i64;
    for part in text.split(',') {
        let split: Vec<&str> = part.split('|').collect();
        if split.len() < 4 || split[0] == "-12345" {
            continue;
        }
        // lazer: LegacyScoreDecoder.readLegacyReplay: `int diff` (int.TryParse, else (int)Math.Round(ParseFloat)) added to a `long`
        // lastTime, so a delta never leaves the i32 range and the sum cannot overflow within MAX_FRAMES frames.
        // ParseFloat is a float (f32) and Math.Round rounds half to even, so the delta is parsed as f32 and rounded that way.
        // lazer: Parsing.ParseFloat(input, parseLimit): throws when the value is below -limit or above limit
        // (exactly at the limit is accepted) and when it is NaN. Infinity is above any finite limit.
        let parse_float = |s: &str, limit: f32| -> R<f32> {
            let v: f32 = s.parse().map_err(|e| OsrError::Frames(format!("{part:?}: {e}")))?;
            if v < -limit {
                return Err(OsrError::Frames(format!("{part:?}: value too low")));
            }
            if v > limit {
                return Err(OsrError::Frames(format!("{part:?}: value too high")));
            }
            if v.is_nan() {
                return Err(OsrError::Frames(format!("{part:?}: not a number")));
            }
            Ok(v)
        };
        let diff = match split[0].parse::<i32>() {
            Ok(d) => i64::from(d),
            Err(_) => {
                // lazer: Parsing.ParseFloat with its default limit (float)int.MaxValue
                let v = parse_float(split[0], i32::MAX as f32)?;
                i64::from(f64::from(v).round_ties_even() as i32)
            }
        };
        // lazer: LegacyScoreDecoder.readLegacyReplay: mouseX and mouseY with Parsing.MAX_COORDINATE_VALUE (131072)
        let (x, y) = (parse_float(split[1], 131_072.0)?, parse_float(split[2], 131_072.0)?);
        let state = split[3].parse::<i32>().map_err(|e| OsrError::Frames(format!("{part:?}: {e}")))?;
        if legacy.len() >= MAX_FRAMES {
            return Err(OsrError::Frames(format!("more than {MAX_FRAMES} frames")));
        }
        last_time = last_time.saturating_add(diff);
        legacy.push((last_time as f64, x, y, state));
    }

    // stable's two fixes (ReplayWatcher.cs L62-71)
    if legacy.len() >= 2 && legacy[1].0 < legacy[0].0 {
        legacy[1].0 = legacy[0].0;
        legacy[0].0 = 0.0;
    }
    if legacy.len() >= 3 && legacy[0].0 > legacy[2].0 {
        let t = legacy[2].0;
        legacy[0].0 = t;
        legacy[1].0 = t;
    }
    // stable's two frames at (256, -500)
    if legacy.len() >= 2 && legacy[1].1 == 256.0 && legacy[1].2 == -500.0 {
        legacy.remove(1);
    }
    if !legacy.is_empty() && legacy[0].1 == 256.0 && legacy[0].2 == -500.0 {
        legacy.remove(0);
    }

    let mut out: Vec<ReplayFrame> = Vec::with_capacity(legacy.len());
    for (time, x, y, state) in legacy {
        // never allow backwards time traversal
        if out.last().is_some_and(|f| time < f.time) {
            continue;
        }
        // ReplayButtonState: Left1 = 1, Right1 = 2, Left2 = 4, Right2 = 8, Smoke = 16
        out.push(ReplayFrame { time, x, y, left: state & (1 | 4) != 0, right: state & (2 | 8) != 0 });
    }
    Ok(out)
}

/// lazer: `LegacyScoreDecoder.Parse` up to `ScoreInfo.Date`: the ruleset byte is refused unless it is
/// osu!standard, the MD5 hash string after the username is skipped (lazer's `MD5Hash`), and the health
/// graph text is kept as the file holds it (lazer's `readHealthGraph` is the parsing this crate does not do).
fn parse_header(c: &mut Cursor) -> R<OsrHeader> {
    let ruleset = c.u8()?;
    if ruleset != 0 {
        return Err(OsrError::Ruleset(ruleset));
    }
    let version = c.i32()?;
    let beatmap_md5 = c.string()?;
    let username = c.string()?;
    let _hash = c.string()?;
    let (n300, n100, n50, geki, katu, miss) = (c.u16()?, c.u16()?, c.u16()?, c.u16()?, c.u16()?, c.u16()?);
    let total_score = c.i32()?;
    let max_combo = c.u16()?;
    let perfect = c.u8()? != 0;
    let legacy_mods = c.i32()?;
    let health_graph = c.string()?;
    let date_ticks = c.i64()?;
    Ok(OsrHeader { version, beatmap_md5, username, n300, n100, n50, geki, katu, miss, total_score, max_combo, perfect, legacy_mods, health_graph, date_ticks })
}

impl Osr {
    /// The header only: every field of [`OsrHeader`], read from the start of the file and stopping before the
    /// compressed replay data (no LZMA, no frames). It refuses exactly what [`Osr::decode`] refuses for header
    /// reasons - another ruleset ([`OsrError::Ruleset`]) and a truncated header ([`OsrError::Truncated`]) -
    /// so a file whose compressed data is damaged still lists, and fails only when it is decoded in full.
    /// The bytes may be a prefix of the file: a prefix that ends inside the header is a truncated header here,
    /// and the caller falls back to the whole file.
    pub fn decode_header(bytes: &[u8]) -> R<OsrHeader> {
        let mut c = Cursor { b: bytes, at: 0 };
        parse_header(&mut c)
    }

    /// lazer: LegacyScoreDecoder.Parse (without the beatmap lookup: the caller finds the map by `beatmap_md5`).
    pub fn decode(bytes: &[u8]) -> R<Osr> {
        let mut c = Cursor { b: bytes, at: 0 };
        let header = parse_header(&mut c)?;
        let OsrHeader { version, beatmap_md5, username, n300, n100, n50, geki, katu, miss, total_score, max_combo, perfect, legacy_mods, health_graph, date_ticks } = header;
        let compressed_replay = c.byte_array()?;
        let legacy_online_id = if version >= 20140721 {
            c.i64()?
        } else if version >= 20121008 {
            i64::from(c.i32()?)
        } else {
            0
        };
        let compressed_info = if version >= 30000001 { c.byte_array()? } else { &[] };

        let frames = if compressed_replay.is_empty() { Vec::new() } else { parse_frames(&String::from_utf8_lossy(&decompress(compressed_replay)?))? };
        let info = if compressed_info.is_empty() {
            None
        } else {
            let json = decompress(compressed_info)?;
            Some(serde_json::from_slice::<SoloScoreInfo>(&json).map_err(|e| OsrError::Frames(format!("the score info json: {e}")))?)
        };

        Ok(Osr { version, beatmap_md5, username, n300, n100, n50, geki, katu, miss, total_score, max_combo, perfect, legacy_mods, health_graph, date_ticks, legacy_online_id, frames, info })
    }
}

// ---------------------------------------------------------------------------------------------------------------------------------
// writing

fn put_string(out: &mut Vec<u8>, s: &str) {
    out.push(0x0B);
    let mut len = s.len();
    loop {
        let b = (len & 0x7F) as u8;
        len >>= 7;
        if len == 0 {
            out.push(b);
            break;
        }
        out.push(b | 0x80);
    }
    out.extend_from_slice(s.as_bytes());
}

fn put_byte_array(out: &mut Vec<u8>, data: &[u8]) {
    out.extend_from_slice(&(data.len() as i32).to_le_bytes());
    out.extend_from_slice(data);
}

/// lazer: LegacyScoreEncoder.compress: properties, dictionary size, the 8 byte size, the stream (lazer: a 2 MiB dictionary).
fn compress(data: &[u8]) -> R<Vec<u8>> {
    let mut opts = LzmaOptions::with_preset(6);
    opts.dict_size = 1 << 21;
    let mut out = Vec::new();
    let mut w = LzmaWriter::new_use_header(&mut out, &opts, Some(data.len() as u64)).map_err(|e| OsrError::Lzma(e.to_string()))?;
    w.write_all(data).map_err(|e| OsrError::Lzma(e.to_string()))?;
    w.finish().map_err(|e| OsrError::Lzma(e.to_string()))?;
    Ok(out)
}

impl Osr {
    /// lazer: LegacyScoreEncoder.Encode. The frames are written as lazer writes them: integral times as deltas, the buttons as
    /// `Left1` / `Right1`, then `-12345|0|0|0`.
    pub fn encode(&self) -> R<Vec<u8>> {
        let mut out = Vec::new();
        out.push(0);
        out.extend_from_slice(&self.version.to_le_bytes());
        put_string(&mut out, &self.beatmap_md5);
        put_string(&mut out, &self.username);
        // the decoder skips this field; lazer writes an MD5 of "lazer-<user>-<date>", this is a stable stand-in
        put_string(&mut out, &format!("{:032x}", fingerprint(format!("lazer-{}-{}", self.username, self.date_ticks).as_bytes())));
        for v in [self.n300, self.n100, self.n50, self.geki, self.katu, self.miss] {
            out.extend_from_slice(&v.to_le_bytes());
        }
        out.extend_from_slice(&self.total_score.to_le_bytes());
        out.extend_from_slice(&self.max_combo.to_le_bytes());
        out.push(u8::from(self.perfect));
        out.extend_from_slice(&self.legacy_mods.to_le_bytes());
        put_string(&mut out, &self.health_graph);
        out.extend_from_slice(&self.date_ticks.to_le_bytes());

        let mut text = String::with_capacity(self.frames.len() * 16 + 16);
        let mut last = 0i64;
        for f in &self.frames {
            // lazer: LegacyScoreEncoder.replayStringContent: (int)Math.Round(time) - half to even
            let t = f.time.round_ties_even() as i64;
            let state = i32::from(f.left) | (i32::from(f.right) << 1);
            text.push_str(&format!("{}|{}|{}|{},", t - last, f.x, f.y, state));
            last = t;
        }
        text.push_str("-12345|0|0|0");
        put_byte_array(&mut out, &compress(text.as_bytes())?);
        out.extend_from_slice(&self.legacy_online_id.to_le_bytes());
        let info = serde_json::to_vec(&self.info.clone().unwrap_or_default()).map_err(|e| OsrError::Frames(e.to_string()))?;
        put_byte_array(&mut out, &compress(&info)?);
        Ok(out)
    }
}

fn fingerprint(data: &[u8]) -> u128 {
    let mut h: u128 = 0x6c62_272e_07bb_0142_62b8_2175_6295_c58d;
    for &b in data {
        h = (h ^ u128::from(b)).wrapping_mul(0x0000_0000_0100_0000_0000_0000_0000_013b);
    }
    h
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_huge_declared_size_is_refused_without_allocating() {
        let mut d = vec![0x5D, 0, 0, 0x10, 0];
        d.extend_from_slice(&(1u64 << 40).to_le_bytes());
        d.extend_from_slice(&[0; 8]);
        assert!(matches!(decompress(&d), Err(OsrError::Lzma(_))));
    }

    #[test]
    fn a_stream_longer_than_its_limit_is_refused() {
        let mut enc = Vec::new();
        {
            let opts = lzma_rust2::LzmaOptions::default();
            let mut w = lzma_rust2::LzmaWriter::new_use_header(&mut enc, &opts, Some(100_000)).unwrap();
            w.write_all(&vec![b'x'; 100_000]).unwrap();
            w.finish().unwrap();
        }
        assert_eq!(decompress_with(&enc, 100_000).unwrap().len(), 100_000);
        assert!(matches!(decompress_with(&enc, 50_000), Err(OsrError::Lzma(_))));
    }

    #[test]
    fn frame_deltas_follow_lazers_int_then_float_parse() {
        // 2147483648 does not fit an int: lazer falls back to Math.Round(float) cast to int
        let f = parse_frames("10|1|2|0,2147483648|1|2|0,5.4|1|2|0").unwrap();
        assert_eq!(f.len(), 3);
        assert!(parse_frames("NaN|1|2|0").is_err());
        // a run of maximal deltas cannot overflow the i64 clock
        let many = vec!["2147483647|1|2|0"; 1000].join(",");
        assert_eq!(parse_frames(&many).unwrap().len(), 1000);
    }

    fn frames() -> Vec<ReplayFrame> {
        (0..50).map(|i| ReplayFrame { time: 1000.0 + f64::from(i) * 8.0, x: 100.0 + i as f32 * 2.5, y: 200.0 - i as f32, left: i % 7 < 3, right: i % 11 == 0 }).collect()
    }

    #[test]
    fn a_replay_survives_a_round_trip() {
        let mut o = Osr::new("0123456789abcdef0123456789abcdef", "tester");
        o.frames = frames();
        o.n300 = 40;
        o.total_score = 777_777;
        o.max_combo = 55;
        o.legacy_mods = legacy_mod_bits(&["HD", "DT"]);
        o.set_date_ms(1_765_000_000_123);
        o.info = Some(SoloScoreInfo {
            mods: vec![ApiMod { acronym: "DT".into(), settings: [("speed_change".to_string(), serde_json::json!(1.3))].into() }],
            statistics: [("great".to_string(), 40)].into(),
            rank: Some("A".into()),
            ..SoloScoreInfo::default()
        });
        let bytes = o.encode().expect("encodes");
        let back = Osr::decode(&bytes).expect("decodes");
        assert_eq!(back.frames, o.frames);
        assert_eq!(back.beatmap_md5, o.beatmap_md5);
        assert_eq!((back.n300, back.total_score, back.max_combo, back.legacy_mods), (40, 777_777, 55, 72));
        assert_eq!(back.date_ms(), 1_765_000_000_123);
        assert_eq!(back.info, o.info);
        assert_eq!(back.mod_codes(), "DT:SpeedChange=1.3");
    }

    fn header_len(bytes: &[u8]) -> usize {
        let mut c = Cursor { b: bytes, at: 0 };
        parse_header(&mut c).unwrap();
        c.at
    }

    #[test]
    fn the_header_matches_the_full_decode() {
        for version in [20140721, LATEST_VERSION] {
            let mut o = Osr::new("0123456789abcdef0123456789abcdef", "tester");
            o.version = version;
            o.frames = frames();
            o.n300 = 40;
            o.n100 = 5;
            o.n50 = 3;
            o.geki = 2;
            o.katu = 1;
            o.miss = 4;
            o.total_score = 777_777;
            o.max_combo = 55;
            o.perfect = o.miss == 0;
            o.legacy_mods = legacy_mod_bits(&["HD", "DT"]);
            o.health_graph = "0|100,100|50,".into();
            o.set_date_ms(1_765_000_000_123);
            if version >= FIRST_LAZER_VERSION {
                o.info = Some(SoloScoreInfo { mods: vec![ApiMod { acronym: "DT".into(), settings: BTreeMap::new() }], ..SoloScoreInfo::default() });
            }
            let bytes = o.encode().unwrap();
            let full = Osr::decode(&bytes).unwrap();
            let h = Osr::decode_header(&bytes).unwrap();
            assert_eq!(
                h,
                OsrHeader {
                    version: full.version,
                    beatmap_md5: full.beatmap_md5.clone(),
                    username: full.username.clone(),
                    n300: full.n300,
                    n100: full.n100,
                    n50: full.n50,
                    geki: full.geki,
                    katu: full.katu,
                    miss: full.miss,
                    total_score: full.total_score,
                    max_combo: full.max_combo,
                    perfect: full.perfect,
                    legacy_mods: full.legacy_mods,
                    health_graph: full.health_graph.clone(),
                    date_ticks: full.date_ticks,
                },
                "version {version}"
            );
            assert_eq!(h.date_ms(), full.date_ms());
            if version < FIRST_LAZER_VERSION {
                assert_eq!(h.mod_codes(), full.mod_codes(), "a stable file's mods are the legacy bits");
                assert_eq!(h.mod_codes(), "HD+DT+CL");
            }
            // the header as a replay carries no frames and no score info
            let as_replay = Osr::from(h);
            assert!(as_replay.frames.is_empty() && as_replay.info.is_none());
            assert_eq!(as_replay.beatmap_md5, full.beatmap_md5);
        }
    }

    #[test]
    fn every_truncation_inside_the_header_is_refused_without_panicking() {
        let mut o = Osr::new("0123456789abcdef0123456789abcdef", "tester");
        o.version = 20140721;
        o.frames = frames();
        o.health_graph = "0|100,100|50,".into();
        let bytes = o.encode().unwrap();
        let len = header_len(&bytes);
        for n in 0..len {
            assert!(matches!(Osr::decode_header(&bytes[..n]), Err(OsrError::Truncated(_))), "prefix of {n} bytes");
        }
        for n in len..=bytes.len() {
            assert!(Osr::decode_header(&bytes[..n]).is_ok(), "prefix of {n} bytes");
        }
        // stopping exactly at the header is a listed file whose full decode refuses it
        assert!(Osr::decode(&bytes[..len]).is_err());
    }

    #[test]
    fn the_header_refuses_another_ruleset_as_the_full_decode_does() {
        let mut bytes = Osr::new("0123456789abcdef0123456789abcdef", "tester").encode().unwrap();
        bytes[0] = 3;
        assert!(matches!(Osr::decode_header(&bytes), Err(OsrError::Ruleset(3))));
        assert!(matches!(Osr::decode(&bytes), Err(OsrError::Ruleset(3))));
    }

    #[test]
    fn stables_leading_frames_are_dropped() {
        let f = parse_frames("0|256|-500|0,16|256|-500|0,100|10|20|1,16|11|21|0,-12345|0|0|7").unwrap();
        assert_eq!(f.len(), 2);
        assert_eq!((f[0].time, f[0].x, f[0].left), (116.0, 10.0, true));
        assert_eq!(f[1].time, 132.0);
    }

    #[test]
    fn legacy_mods_map_both_ways() {
        assert_eq!(legacy_mod_codes(legacy_mod_bits(&["HD", "NC", "PF"])), vec!["HD", "PF", "NC"]);
        assert_eq!(legacy_mod_codes(0), Vec::<&str>::new());
    }

    #[test]
    fn stable_replays_gain_the_classic_mod() {
        // lazer: LegacyScoreDecoder.Parse appends ModClassic when version < FIRST_LAZER_VERSION (30000000)
        let mut stable = Osr::new("0123456789abcdef0123456789abcdef", "tester");
        stable.version = 20140721;
        stable.legacy_mods = legacy_mod_bits(&["HD"]);
        assert_eq!(stable.mod_codes(), "HD+CL");
        stable.legacy_mods = 0;
        assert_eq!(stable.mod_codes(), "CL");
        // a lazer file (version >= 30000000) does not gain it
        stable.version = LATEST_VERSION;
        stable.legacy_mods = legacy_mod_bits(&["HD"]);
        assert_eq!(stable.mod_codes(), "HD");
    }

    #[test]
    fn unsupported_legacy_mods_are_dropped_so_the_replay_still_opens() {
        // TD (TouchDevice), AT (Autoplay) and SV2 (ScoreV2) have no osu-rs mod: lazer's ConvertFromLegacyMods
        // yields them, but here they must not reach Mods::from_codes, which would refuse the whole replay.
        let bits = legacy_mod_bits(&["TD", "AT", "SV2", "HD"]);
        let codes = legacy_mod_codes(bits);
        assert_eq!(codes, vec!["HD"], "dropped codes leaked: {codes:?}");
        assert!(osu_core::Mods::from_codes(&codes.join("+")).is_ok());

        // EZ+HR together: Mods refuses the combination, so exactly one of them survives.
        let codes = legacy_mod_codes(legacy_mod_bits(&["EZ", "HR", "HD"]));
        assert!(codes.contains(&"HD"));
        assert!(!(codes.contains(&"EZ") && codes.contains(&"HR")), "EZ+HR both emitted: {codes:?}");
        assert!(osu_core::Mods::from_codes(&codes.join("+")).is_ok(), "EZ/HR codes refused: {codes:?}");

        // everything supported still maps
        let codes = legacy_mod_codes(legacy_mod_bits(&["NF", "EZ", "HD", "DT", "FL", "SO", "RX"]));
        assert!(osu_core::Mods::from_codes(&codes.join("+")).is_ok(), "supported codes refused: {codes:?}");
    }

    #[test]
    fn fractional_frame_deltas_round_half_to_even_as_floats() {
        // lazer: LegacyScoreDecoder.readLegacyReplay: diff = (int)Math.Round(Parsing.ParseFloat(...)) - float (f32) first, ties to even.
        // 0.5 -> 0 and 2.5 -> 2 (half away from zero would give 1 and 3, cumulative 4)
        let f = parse_frames("0.5|1|2|0,2.5|1|2|0").unwrap();
        assert_eq!(f.iter().map(|x| x.time).collect::<Vec<_>>(), vec![0.0, 2.0]);
        // 3.5 -> 4 either way, and 5.4 -> 5
        let f = parse_frames("3.5|1|2|0,5.4|1|2|0").unwrap();
        assert_eq!(f.iter().map(|x| x.time).collect::<Vec<_>>(), vec![4.0, 9.0]);
    }

    #[test]
    fn replay_coordinates_follow_parsing_parse_float() {
        // lazer: Parsing.ParseFloat throws above the limit and on NaN; exactly at the limit is accepted
        let f = parse_frames("0|131072|-131072|0").unwrap();
        assert_eq!((f[0].x, f[0].y), (131072.0, -131072.0));
        assert!(parse_frames("0|131073|0|0").is_err(), "above MAX_COORDINATE_VALUE must throw");
        assert!(parse_frames("0|0|-131073|0").is_err());
        assert!(parse_frames("0|NaN|0|0").is_err());
        assert!(parse_frames("0|0|Infinity|0").is_err());
    }

    #[test]
    fn a_replays_speed_mods_read_back_through_mods_from_codes() {
        for (acronym, speed) in [("DT", 1.3), ("NC", 1.3), ("HT", 0.8), ("DC", 0.8)] {
            let mut o = Osr::new("0123456789abcdef0123456789abcdef", "tester");
            o.info = Some(SoloScoreInfo {
                mods: vec![ApiMod { acronym: acronym.into(), settings: [("speed_change".to_string(), serde_json::json!(speed))].into() }],
                ..SoloScoreInfo::default()
            });
            assert_eq!(o.mod_codes(), format!("{acronym}:SpeedChange={speed}"));
            assert_eq!(osu_core::Mods::from_codes(&o.mod_codes()).unwrap().rate, speed, "{acronym}");
        }
        // NC and DC without a setting are lazer's defaults 1.5 and 0.75
        for (acronym, rate) in [("NC", 1.5), ("DC", 0.75)] {
            let mut o = Osr::new("0123456789abcdef0123456789abcdef", "tester");
            o.info = Some(SoloScoreInfo { mods: vec![ApiMod { acronym: acronym.into(), settings: BTreeMap::new() }], ..SoloScoreInfo::default() });
            assert_eq!(osu_core::Mods::from_codes(&o.mod_codes()).unwrap().rate, rate, "{acronym}");
        }
    }

    #[test]
    fn encoding_rounds_frame_times_half_to_even() {
        // lazer: LegacyScoreEncoder.replayStringContent: time = (int)Math.Round(frame.Time) - ties to even.
        let mut o = Osr::new("0123456789abcdef0123456789abcdef", "tester");
        o.frames = [0.5, 2.5, 3.5].iter().map(|&t| ReplayFrame { time: t, x: 1.0, y: 2.0, left: false, right: false }).collect();
        let back = Osr::decode(&o.encode().unwrap()).unwrap();
        assert_eq!(back.frames.iter().map(|f| f.time).collect::<Vec<_>>(), vec![0.0, 2.0, 4.0]);
    }
}
