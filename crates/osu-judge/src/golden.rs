//! Readers for the replay and judge golden files of `reference/golden/SCHEMA.md` ("autoplay" and "frames and judge").

use serde_json::Value;

use crate::replay::ReplayFrame;
use crate::result::{HitResult, Judgement, NestedKind};

/// A `frames` or `autoplay` file.
#[derive(Clone, Debug)]
pub struct FramesFile {
    pub map_md5: String,
    /// Mod codes joined with `+` (`NM` when there are none).
    pub mods: String,
    /// `auto` for an autoplay file.
    pub profile: String,
    pub frames: Vec<ReplayFrame>,
}

/// A `judge` file: what lazer's real player decided.
#[derive(Clone, Debug)]
pub struct JudgeFile {
    pub map_md5: String,
    pub mods: String,
    pub profile: String,
    pub combo: u32,
    pub max_combo: u32,
    pub accuracy: f64,
    pub judgements: Vec<Judgement>,
    /// `Time.Current` of every pass of lazer's playfield, when the file records them (optional `passes` array).
    pub passes: Option<Vec<f64>>,
}

fn mods_string(v: &Value) -> Result<String, String> {
    let arr = v.get("mods").and_then(Value::as_array).ok_or("no `mods` array")?;
    let codes: Vec<&str> = arr.iter().filter_map(Value::as_str).collect();

    Ok(if codes.is_empty() { "NM".to_string() } else { codes.join("+") })
}

/// Parses a `frames` or `autoplay` document.
pub fn parse_frames(doc: &Value) -> Result<FramesFile, String> {
    let frames = doc
        .get("frames")
        .and_then(Value::as_array)
        .ok_or("no `frames` array")?
        .iter()
        .map(|f| {
            Ok(ReplayFrame {
                time: f.get("time").and_then(Value::as_f64).ok_or("frame without time")?,
                x: f.get("x").and_then(Value::as_f64).ok_or("frame without x")? as f32,
                y: f.get("y").and_then(Value::as_f64).ok_or("frame without y")? as f32,
                left: f.get("left").and_then(Value::as_bool).ok_or("frame without left")?,
                right: f.get("right").and_then(Value::as_bool).ok_or("frame without right")?,
            })
        })
        .collect::<Result<Vec<_>, String>>()?;

    Ok(FramesFile {
        map_md5: doc.get("map_md5").and_then(Value::as_str).unwrap_or_default().to_string(),
        mods: mods_string(doc)?,
        profile: doc.get("profile").and_then(Value::as_str).unwrap_or("auto").to_string(),
        frames,
    })
}

/// Parses a `judge` document.
pub fn parse_judge(doc: &Value) -> Result<JudgeFile, String> {
    let fin = doc.get("final").ok_or("no `final`")?;

    let judgements = doc
        .get("judgements")
        .and_then(Value::as_array)
        .ok_or("no `judgements` array")?
        .iter()
        .enumerate()
        .map(|(n, j)| {
            let bad = |what: &str| format!("judgement {n}: {what}");
            let nested = match j.get("nested") {
                Some(Value::Null) | None => None,
                Some(Value::String(s)) => Some(NestedKind::from_name(s).ok_or_else(|| bad(&format!("unknown nested kind {s:?}")))?),
                Some(_) => return Err(bad("nested is not a string")),
            };
            let result_name = j.get("result").and_then(Value::as_str).ok_or_else(|| bad("no result"))?;
            let max_name = j.get("max_result").and_then(Value::as_str).ok_or_else(|| bad("no max_result"))?;

            Ok(Judgement {
                index: j.get("index").and_then(Value::as_u64).ok_or_else(|| bad("no index"))? as usize,
                nested,
                time: j.get("time").and_then(Value::as_f64).ok_or_else(|| bad("no time"))?,
                time_offset: j.get("time_offset").and_then(Value::as_f64).ok_or_else(|| bad("no time_offset"))?,
                result: HitResult::from_name(result_name).ok_or_else(|| bad(&format!("unknown result {result_name:?}")))?,
                max_result: HitResult::from_name(max_name).ok_or_else(|| bad(&format!("unknown max_result {max_name:?}")))?,
            })
        })
        .collect::<Result<Vec<_>, String>>()?;

    Ok(JudgeFile {
        map_md5: doc.get("map_md5").and_then(Value::as_str).unwrap_or_default().to_string(),
        mods: mods_string(doc)?,
        profile: doc.get("profile").and_then(Value::as_str).unwrap_or("auto").to_string(),
        combo: fin.get("combo").and_then(Value::as_u64).ok_or("final without combo")? as u32,
        max_combo: fin.get("max_combo").and_then(Value::as_u64).ok_or("final without max_combo")? as u32,
        accuracy: fin.get("accuracy").and_then(Value::as_f64).ok_or("final without accuracy")?,
        judgements,
        passes: match doc.get("passes") {
            None | Some(Value::Null) => None,
            Some(v) => Some(
                v.as_array()
                    .ok_or("`passes` is not an array")?
                    .iter()
                    .map(|t| t.as_f64().ok_or("a pass time is not a number"))
                    .collect::<Result<Vec<_>, _>>()?,
            ),
        },
    })
}
