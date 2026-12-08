//! Readers for the replay and judge golden files of `reference/golden/SCHEMA.md` ("autoplay" and "frames and judge").

use serde_json::Value;

use crate::health::{FailInfo, HealthSetup};
use crate::replay::ReplayFrame;
use crate::result::{HitResult, Judgement, NestedKind, ScoreSetup};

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
    /// lazer's `ScoreProcessor.TotalScore` at the end.
    pub total_score: i64,
    /// lazer's classic display score at the end.
    pub classic_score: i64,
    pub judgements: Vec<Judgement>,
    /// `Time.Current` of every pass of lazer's playfield, when the file records them (optional `passes` array).
    pub passes: Option<Vec<f64>>,
    /// What lazer's score and health processors held (optional: files made before the oracle recorded them have none).
    pub score_health: Option<ScoreHealthFile>,
}

/// What lazer's processors held right after one judgement (the `pass`, `total_score`, `combo`, `health_before`,
/// `health_change` and `health` fields of a `judge` file's judgement).
#[derive(Clone, Copy, Debug)]
pub struct JudgeRecord {
    /// Index into `passes` of the pass that raised the judgement.
    pub pass: usize,
    pub total_score: i64,
    /// lazer: `GetDisplayScore(ScoringMode.Classic)` at the same moment.
    pub classic_score: i64,
    pub combo: u32,
    pub health_before: f64,
    pub health_change: f64,
    pub health: f64,
}

/// The score and health parts of a `judge` file.
#[derive(Clone, Debug)]
pub struct ScoreHealthFile {
    /// One per judgement, same order as `JudgeFile::judgements`.
    pub records: Vec<JudgeRecord>,
    /// Health after each pass (parallel to `passes`).
    pub pass_health: Vec<f64>,
    pub score_setup: ScoreSetup,
    pub health_setup: HealthSetup,
    /// The first moment lazer's health reached the fail condition, `None` if it never did.
    pub would_fail: Option<FailInfo>,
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

            // the score and health values, when the file has them
            let rec = |name: &str| j.get(name);

            let time = j.get("time").and_then(Value::as_f64).ok_or_else(|| bad("no time"))?;
            Ok(Judgement {
                index: j.get("index").and_then(Value::as_u64).ok_or_else(|| bad("no index"))? as usize,
                nested,
                nested_index: None,
                time,
                end_time: time,
                time_offset: j.get("time_offset").and_then(Value::as_f64).ok_or_else(|| bad("no time_offset"))?,
                result: HitResult::from_name(result_name).ok_or_else(|| bad(&format!("unknown result {result_name:?}")))?,
                max_result: HitResult::from_name(max_name).ok_or_else(|| bad(&format!("unknown max_result {max_name:?}")))?,
                total_score: rec("total_score").and_then(Value::as_i64).unwrap_or(0),
                combo: rec("combo").and_then(Value::as_u64).unwrap_or(0) as u32,
                health_before: rec("health_before").and_then(Value::as_f64).unwrap_or(0.0),
                health_change: rec("health_change").and_then(Value::as_f64).unwrap_or(0.0),
                health: rec("health").and_then(Value::as_f64).unwrap_or(0.0),
                gameplay_rate: 1.0,
                position: None,
                score: crate::result::JudgementScore::default(),
            })
        })
        .collect::<Result<Vec<_>, String>>()?;

    let score_health = parse_score_health(doc)?;

    Ok(JudgeFile {
        map_md5: doc.get("map_md5").and_then(Value::as_str).unwrap_or_default().to_string(),
        mods: mods_string(doc)?,
        profile: doc.get("profile").and_then(Value::as_str).unwrap_or("auto").to_string(),
        combo: fin.get("combo").and_then(Value::as_u64).ok_or("final without combo")? as u32,
        max_combo: fin.get("max_combo").and_then(Value::as_u64).ok_or("final without max_combo")? as u32,
        accuracy: fin.get("accuracy").and_then(Value::as_f64).ok_or("final without accuracy")?,
        total_score: fin.get("total_score").and_then(Value::as_i64).ok_or("final without total_score")?,
        classic_score: fin.get("classic_score").and_then(Value::as_i64).ok_or("final without classic_score")?,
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
        score_health,
    })
}

fn num(v: &Value, key: &str) -> Result<f64, String> {
    v.get(key).and_then(Value::as_f64).ok_or_else(|| format!("no number `{key}`"))
}

fn pairs(v: &Value, key: &str) -> Result<Vec<(f64, f64)>, String> {
    v.get(key)
        .and_then(Value::as_array)
        .ok_or_else(|| format!("no array `{key}`"))?
        .iter()
        .map(|p| {
            let a = p.as_array().filter(|a| a.len() == 2).ok_or_else(|| format!("`{key}` holds something that is not a pair"))?;
            Ok((a[0].as_f64().ok_or("not a number")?, a[1].as_f64().ok_or("not a number")?))
        })
        .collect()
}

/// The score and health fields of a `judge` document; `None` when the file has none of them (an older file).
fn parse_score_health(doc: &Value) -> Result<Option<ScoreHealthFile>, String> {
    let Some(pass_health) = doc.get("pass_health") else { return Ok(None) };

    let pass_health = pass_health
        .as_array()
        .ok_or("`pass_health` is not an array")?
        .iter()
        .map(|t| t.as_f64().ok_or("a pass health is not a number"))
        .collect::<Result<Vec<_>, _>>()?;

    let records = doc
        .get("judgements")
        .and_then(Value::as_array)
        .ok_or("no `judgements` array")?
        .iter()
        .enumerate()
        .map(|(n, j)| {
            let bad = |what: &str| format!("judgement {n}: {what}");
            Ok(JudgeRecord {
                pass: j.get("pass").and_then(Value::as_u64).ok_or_else(|| bad("no pass"))? as usize,
                total_score: j.get("total_score").and_then(Value::as_i64).ok_or_else(|| bad("no total_score"))?,
                classic_score: j.get("classic_score").and_then(Value::as_i64).ok_or_else(|| bad("no classic_score"))?,
                combo: j.get("combo").and_then(Value::as_u64).ok_or_else(|| bad("no combo"))? as u32,
                health_before: num(j, "health_before").map_err(|e| bad(&e))?,
                health_change: num(j, "health_change").map_err(|e| bad(&e))?,
                health: num(j, "health").map_err(|e| bad(&e))?,
            })
        })
        .collect::<Result<Vec<_>, String>>()?;

    let s = doc.get("score_setup").ok_or("no `score_setup`")?;
    let score_setup = ScoreSetup {
        multiplier: num(s, "multiplier")?,
        maximum_base_score: num(s, "maximum_base_score")?,
        maximum_accuracy_judgement_count: s.get("maximum_accuracy_judgement_count").and_then(Value::as_i64).ok_or("no maximum_accuracy_judgement_count")? as i32,
        maximum_combo_portion: num(s, "maximum_combo_portion")?,
        maximum_total_score: s.get("maximum_total_score").and_then(Value::as_i64).ok_or("no maximum_total_score")?,
        maximum_combo: s.get("maximum_combo").and_then(Value::as_u64).ok_or("no maximum_combo")? as u32,
        max_basic_judgements: s.get("max_basic_judgements").and_then(Value::as_u64).ok_or("no max_basic_judgements")? as u32,
        // the file has no such field: the max results of its judgements (all of them for a play that was judged to the end)
        maximum_statistics: doc.get("judgements").and_then(Value::as_array).into_iter().flatten().filter_map(|j| j.get("max_result")?.as_str().and_then(HitResult::from_name)).fold([0; HitResult::COUNT], |mut a, r| {
            a[r.index()] += 1;
            a
        }),
    };

    let h = doc.get("health_setup").ok_or("no `health_setup`")?;
    let health_setup = HealthSetup {
        drain_start_time: num(h, "drain_start_time")?,
        drain_lenience: num(h, "drain_lenience")?,
        hp: num(h, "hp")?,
        target_minimum_health: num(h, "target_minimum_health")?,
        drain_rate: num(h, "drain_rate")?,
        gameplay_end_time: num(h, "gameplay_end_time")?,
        increase_count: h.get("increase_count").and_then(Value::as_u64).ok_or("no increase_count")? as usize,
        increase_sum: num(h, "increase_sum")?,
        first_increase_time: num(h, "first_increase_time")?,
        last_increase_time: num(h, "last_increase_time")?,
        breaks: pairs(h, "breaks")?,
        no_drain_periods: pairs(h, "no_drain_periods")?,
        hp_multiplier_normal: match h.get("hp_multiplier_normal") {
            None | Some(Value::Null) => None,
            Some(v) => Some(v.as_f64().ok_or("hp_multiplier_normal is not a number")?),
        },
    };

    let would_fail = match doc.get("would_fail") {
        None | Some(Value::Null) => None,
        Some(f) => Some(FailInfo {
            judgement: f.get("judgement").and_then(Value::as_u64).ok_or("would_fail without judgement")? as usize,
            time: num(f, "time")?,
        }),
    };

    Ok(Some(ScoreHealthFile { records, pass_health, score_setup, health_setup, would_fail }))
}
