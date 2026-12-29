//! The scores of the player's own lazer, listed beside the plays osu-rs saved.
//!
//! Read once per run on a thread of its own, from a temporary copy of `client.realm` (`osu_library::read_lazer_scores`: lazer's data is only
//! read). The scores are kept in memory only (`scores::import_lazer`); their replays stay in lazer's file store and are read from there
//! (`replays::register_lazer`).
//!
//! lazer: `ScoreInfo` (`Statistics`, `MaximumStatistics`, `Mods`, `Rank`, `Date`), `ScoreRank`.

use crate::scores::ScoreRecord;
use osu_library::LazerScore;
use serde_json::Value;
use std::collections::HashMap;

/// Starts reading lazer's scores in the background. Test builds read nothing.
pub fn start() {
    if crate::settings::built_for_tests() {
        return;
    }
    static ONCE: std::sync::Once = std::sync::Once::new();
    ONCE.call_once(|| {
        let _ = std::thread::Builder::new().name("lazer-scores".into()).spawn(|| {
            let Some(dir) = osu_library::find_lazer_data_dir() else { return };
            let t = std::time::Instant::now();
            match osu_library::read_lazer_scores(&dir) {
                Ok(scores) => {
                    let (records, replays) = convert_all(&scores);
                    crate::say!("lazer scores: {} osu!standard score(s), {} with a replay, read in {:.0} ms", records.len(), replays.len(), t.elapsed().as_secs_f64() * 1000.0);
                    crate::replays::register_lazer(replays);
                    crate::scores::import_lazer(records);
                }
                Err(e) => crate::diag_warn!("osu-app: lazer's scores cannot be read: {e}"),
            }
        });
    });
}

/// The osu!standard scores as records, and the replay files by (difficulty md5, date).
pub fn convert_all(scores: &[LazerScore]) -> (Vec<ScoreRecord>, HashMap<(String, i64), std::path::PathBuf>) {
    let mut records = Vec::new();
    let mut replays = HashMap::new();
    for s in scores.iter().filter(|s| s.ruleset == 0) {
        let Some(rec) = record_of(s) else { continue };
        if let Some(p) = &s.replay_path {
            replays.insert((rec.md5.clone(), rec.date_ms), p.clone());
        }
        records.push(rec);
    }
    (records, replays)
}

fn count(stats: &Value, key: &str) -> u32 {
    stats.get(key).and_then(Value::as_i64).unwrap_or(0).clamp(0, i64::from(u32::MAX)) as u32
}

/// lazer: `ScoreRank` as the database's number.
fn rank_name(n: i64) -> &'static str {
    match n {
        0 => "D",
        1 => "C",
        2 => "B",
        3 => "A",
        4 => "S",
        5 => "SH",
        6 => "X",
        7 => "XH",
        _ => "F",
    }
}

/// `ACRONYM:Property=value;...` for the settings of one mod of lazer's JSON (`snake_case` names, any value), in the form of
/// `ScoreRecord::mod_specs`. `None` for a mod with no settings.
fn spec_of(acronym: &str, settings: &Value) -> Option<String> {
    let object = settings.as_object().filter(|o| !o.is_empty())?;
    let pascal = |k: &str| k.split('_').map(|w| w.chars().next().map(|c| c.to_ascii_uppercase().to_string() + &w[c.len_utf8()..]).unwrap_or_default()).collect::<String>();
    let parts: Vec<String> = object
        .iter()
        .map(|(k, v)| match v {
            Value::String(s) => format!("{}={s}", pascal(k)),
            other => format!("{}={other}", pascal(k)),
        })
        .collect();
    Some(format!("{acronym}:{}", parts.join(";")))
}

/// A score row of lazer as the record osu-rs lists. `None` for a score without a date or difficulty.
// shortcut: the title, difficulty name, offsets and hit errors of a record are empty (lazer's score row has none of them); the rows and
// the results panels read none of the first two. The mods are the acronyms with the speed as `rate` and the Difficulty Adjust values as overrides.
pub fn record_of(s: &LazerScore) -> Option<ScoreRecord> {
    let date_ms = s.date_ms?;
    if s.beatmap_md5.is_empty() {
        return None;
    }
    let stats: Value = serde_json::from_str(&s.statistics_json).unwrap_or(Value::Null);
    let max: Value = serde_json::from_str(&s.maximum_statistics_json).unwrap_or(Value::Null);
    let mods: Value = serde_json::from_str(&s.mods_json).unwrap_or(Value::Null);
    let (mut codes, mut rate, mut mod_specs) = (Vec::new(), 1.0, Vec::new());
    for m in mods.as_array().into_iter().flatten() {
        let Some(acronym) = m["acronym"].as_str() else { continue };
        let setting = |k: &str| m["settings"].get(k).and_then(Value::as_f64);
        match acronym {
            "DT" | "NC" => rate = setting("speed_change").unwrap_or(1.5),
            "HT" | "DC" => rate = setting("speed_change").unwrap_or(0.75),
            "DA" => {
                for (key, name) in [("circle_size", "CS"), ("approach_rate", "AR"), ("overall_difficulty", "OD"), ("drain_rate", "HP")] {
                    if let Some(v) = setting(key) {
                        codes.push(format!("{name}{v:.1}"));
                    }
                }
                continue;
            }
            _ => {}
        }
        codes.push(acronym.to_string());
        if let Some(spec) = spec_of(acronym, &m["settings"]) {
            mod_specs.push(spec);
        }
    }
    let basic = ["great", "ok", "meh", "miss", "good", "perfect"];
    let max_basic: u32 = basic.iter().map(|k| count(&max, k)).sum();
    let rank = rank_name(s.rank_int);
    // a Classic play's tails are `small_tick_hit` in lazer's statistics (`SliderTailCircle.LegacyTailJudgement`),
    // a plain play's are `slider_tail_hit`: both are this record's tail hits (the results screen puts them back
    // under the result the play's mods were judged with)
    let tail_hit = count(&stats, "slider_tail_hit") + count(&stats, "small_tick_hit");
    let max_tick = count(&max, "large_tick_hit");
    let max_tail = count(&max, "slider_tail_hit").saturating_add(count(&max, "small_tick_hit"));
    let tail_miss = max_tail.saturating_sub(tail_hit);
    Some(ScoreRecord {
        md5: s.beatmap_md5.to_ascii_lowercase(),
        set_id: None,
        title: String::new(),
        difficulty: String::new(),
        date_ms,
        score: s.total_score.max(0) as u64,
        accuracy: s.accuracy,
        max_combo: s.max_combo.max(0) as u32,
        great: count(&stats, "great"),
        ok: count(&stats, "ok"),
        meh: count(&stats, "meh"),
        miss: count(&stats, "miss"),
        tick_hit: count(&stats, "large_tick_hit"),
        tick_miss: count(&stats, "large_tick_miss"),
        tail_hit,
        tail_miss,
        max_basic,
        max_tick,
        max_tail,
        mods: codes,
        mod_specs,
        rate,
        offset_fixed_ms: 0.0,
        offset_beatmap_ms: 0.0,
        offset_extra_ms: 0.0,
        passed: rank != "F",
        rank: rank.to_string(),
        unstable_rate: None,
        hit_errors: Vec::new(),
        hit_results: Vec::new(),
        spinner: crate::scores::SpinnerCounts { small_hit: count(&stats, "small_bonus"), small_max: count(&max, "small_bonus"), large_hit: count(&stats, "large_bonus"), large_max: count(&max, "large_bonus") },
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn row(mods: &str) -> LazerScore {
        LazerScore {
            beatmap_md5: "ABCDEF".into(),
            ruleset: 0,
            total_score: 812_345,
            max_combo: 250,
            accuracy: 0.9712,
            date_ms: Some(1_796_364_000_000),
            username: "me".into(),
            mods_json: mods.into(),
            statistics_json: r#"{"great":200,"ok":4,"miss":1,"large_tick_hit":30,"slider_tail_hit":18}"#.into(),
            maximum_statistics_json: r#"{"great":205,"large_tick_hit":31,"slider_tail_hit":20}"#.into(),
            rank_int: 3,
            replay_path: None,
        }
    }

    #[test]
    fn a_lazer_score_becomes_a_record_with_its_mods_speed_and_counts() {
        let r = record_of(&row(r#"[{"acronym":"HD","settings":{}},{"acronym":"DT","settings":{"speed_change":1.3}},{"acronym":"DA","settings":{"approach_rate":9.5}}]"#)).unwrap();
        assert_eq!((r.md5.as_str(), r.score, r.max_combo, r.great, r.ok, r.meh, r.miss), ("abcdef", 812_345, 250, 200, 4, 0, 1));
        assert_eq!((r.tick_hit, r.tail_hit, r.tail_miss, r.max_basic), (30, 18, 2, 205));
        assert_eq!((r.max_tick, r.max_tail), (31, 20));
        assert_eq!(r.mods, ["HD", "DT", "AR9.5"]);
        assert_eq!(r.rate, 1.3);
        assert_eq!((r.rank.as_str(), r.passed), ("A", true));
        // a speed or Difficulty Adjust keeps no entry besides its own codes; the mods with settings keep them
        assert!(r.mod_specs.iter().all(|s| s.starts_with("DT:") || s.starts_with("DA:")));
    }

    #[test]
    fn a_lazer_scores_mod_settings_are_kept() {
        let r = record_of(&row(r#"[{"acronym":"HD","settings":{"only_fade_approach_circles":true}},{"acronym":"RD","settings":{"seed":5,"angle_sharpness":9.0}},{"acronym":"MR","settings":{"reflection":1}},{"acronym":"NF","settings":{}}]"#)).unwrap();
        assert_eq!(r.mods, ["HD", "RD", "MR", "NF"]);
        assert_eq!(r.mod_specs, ["HD:OnlyFadeApproachCircles=true", "RD:Seed=5;AngleSharpness=9.0", "MR:Reflection=1"]);
        let mut seen = crate::scores::spec_settings(&r.mod_specs, "RD").unwrap();
        seen.sort();
        assert_eq!(seen, [("AngleSharpness", "9.0"), ("Seed", "5")]);
    }

    /// A Classic play's slider tails are `small_tick_hit` in lazer's statistics (`LegacyTailJudgement`), not
    /// `slider_tail_hit`: they are the tail hits (and misses) of the record.
    #[test]
    fn a_classic_lazer_scores_tails_are_its_small_ticks() {
        let mut s = row(r#"[{"acronym":"CL","settings":{}}]"#);
        s.statistics_json = r#"{"great":200,"small_tick_hit":18}"#.into();
        s.maximum_statistics_json = r#"{"great":205,"small_tick_hit":20}"#.into();
        let r = record_of(&s).unwrap();
        assert_eq!((r.tail_hit, r.tail_miss), (18, 2));
        assert_eq!((r.max_basic, r.max_tick, r.max_tail), (205, 0, 20));
    }

    /// A failed/partial lazer score keeps the full map maximums beside the judged counts, as lazer's
    /// `ScoreProcessor.FailScore` saves them.
    #[test]
    fn a_partial_lazer_score_keeps_the_maps_full_tick_and_tail_maximums() {
        let mut s = row("[]");
        s.rank_int = -1;
        s.statistics_json = r#"{"great":10,"large_tick_hit":2,"large_tick_miss":1,"slider_tail_hit":1}"#.into();
        s.maximum_statistics_json = r#"{"great":40,"large_tick_hit":10,"slider_tail_hit":5}"#.into();
        let r = record_of(&s).unwrap();
        assert_eq!((r.tick_hit, r.tick_miss, r.max_tick), (2, 1, 10));
        assert_eq!((r.tail_hit, r.tail_miss, r.max_tail), (1, 4, 5));
        assert_eq!((r.max_basic, r.passed, r.rank.as_str()), (40, false, "F"));
    }

    #[test]
    fn a_fail_and_other_rulesets_are_handled() {
        let mut f = row("[]");
        f.rank_int = -1;
        assert!(!record_of(&f).unwrap().passed);
        let mut other = row("[]");
        other.ruleset = 1;
        let (records, _) = convert_all(&[f, other]);
        assert_eq!(records.len(), 1);
    }
}
