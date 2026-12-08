//! The search box's query syntax (`FilterQueryParser.ApplyQueries` -> `criteria.rs`) against lazer's own answer:
//! `reference/golden/filter-query/filter-query.json`, made by the oracle's `filter-query` command from
//! `tools/lazer-oracle/scripts/filter-queries.txt` (222 queries: every key and operator, quotes, difficulty brackets, numbers, invalid
//! values, absolute and relative dates; two fresh runs were byte-identical).
//!
//! Compared per query: the remaining search text, the search terms with their match mode, the number, every range (min, max, both
//! inclusive flags, invert; `f32` ranges are compared as the exact widened float), the status set, the five text filters and the user tags.
//! The relative `lastplayed` dates are compared as an age in whole seconds (the clock moves between the runs), within one second.
//! Month and year "ago" values depend on the calendar date: they are not in the table (`query_tests.rs` covers them with a fixed clock).
//!
//! lazer: osu.Game/Screens/Select/FilterQueryParser.cs `ApplyQueries`, FilterCriteria.cs `SearchText`.

use osu_lazer::song_select::criteria::{FilterCriteria, MatchMode, OptionalRange, OptionalTextFilter};
use serde_json::Value;
use std::path::PathBuf;

fn mode_name(m: MatchMode) -> &'static str {
    match m {
        MatchMode::Substring => "Substring",
        MatchMode::IsolatedPhrase => "IsolatedPhrase",
        MatchMode::FullPhrase => "FullPhrase",
    }
}

fn text(f: &OptionalTextFilter) -> Value {
    serde_json::json!({ "term": f.search_term(), "mode": mode_name(f.match_mode()), "exclude": f.exclude_term })
}

/// The oracle's range object for `r`: `None` when the range has no bound (the oracle leaves those out).
fn range<T: Copy + PartialOrd>(r: &OptionalRange<T>, num: impl Fn(T) -> f64, age_now: Option<i64>) -> Option<Value> {
    if !r.has_filter() {
        return None;
    }
    let mut o = serde_json::Map::new();
    for (key, v) in [("min", r.min), ("max", r.max)] {
        match v {
            None => {
                o.insert(key.into(), Value::Null);
            }
            Some(v) => {
                let n = num(v);
                let sentinel = n == -62_135_596_800_000.0 || n == 253_402_300_799_999.0;
                match age_now {
                    Some(now) if !sentinel => {
                        o.insert(format!("{key}_age_s"), ((now as f64 - n) / 1000.0).round().into());
                    }
                    _ => {
                        o.insert(key.into(), n.into());
                    }
                }
            }
        }
    }
    o.insert("lower_inclusive".into(), r.is_lower_inclusive.into());
    o.insert("upper_inclusive".into(), r.is_upper_inclusive.into());
    o.insert("invert".into(), r.invert_range.into());
    Some(Value::Object(o))
}

/// `criteria` in the oracle's JSON shape (`FilterQueryCommand.cs`).
fn describe(query: &str, now_ms: i64) -> Value {
    let mut c = FilterCriteria::new();
    c.apply_queries(query);
    let mut ranges = serde_json::Map::new();
    let mut add = |name: &str, v: Option<Value>| {
        if let Some(v) = v {
            ranges.insert(name.into(), v);
        }
    };
    add("star_difficulty", range(&c.star_difficulty, |v| v, None));
    add("approach_rate", range(&c.approach_rate, f64::from, None));
    add("drain_rate", range(&c.drain_rate, f64::from, None));
    add("circle_size", range(&c.circle_size, f64::from, None));
    add("overall_difficulty", range(&c.overall_difficulty, f64::from, None));
    add("length", range(&c.length, |v| v, None));
    add("bpm", range(&c.bpm, |v| v, None));
    add("beat_divisor", range(&c.beat_divisor, f64::from, None));
    add("last_played", range(&c.last_played, |v| v as f64, Some(now_ms)));
    add("date_ranked", range(&c.date_ranked, |v| v as f64, None));
    add("date_submitted", range(&c.date_submitted, |v| v as f64, None));
    serde_json::json!({
        "query": query,
        "search_text": c.search_text(),
        "search_terms": c.search_terms.iter().map(text).collect::<Vec<_>>(),
        "search_number": c.search_number,
        "ranges": ranges,
        "online_status": c.online_status.values.iter().map(|s| *s as i32).collect::<Vec<_>>(),
        "creator": text(&c.creator),
        "artist": text(&c.artist),
        "title": text(&c.title),
        "difficulty_name": text(&c.difficulty_name),
        "source": text(&c.source),
        "user_tags": c.user_tags.iter().map(text).collect::<Vec<_>>(),
    })
}

/// Whether two JSON values agree: equal, except that numbers called `*_age_s` may differ by one.
fn same(a: &Value, b: &Value, key: &str) -> bool {
    match (a, b) {
        (Value::Object(x), Value::Object(y)) => x.len() == y.len() && x.iter().all(|(k, v)| y.get(k).is_some_and(|w| same(v, w, k))),
        (Value::Array(x), Value::Array(y)) => x.len() == y.len() && x.iter().zip(y).all(|(v, w)| same(v, w, key)),
        (Value::Number(x), Value::Number(y)) if key.ends_with("_age_s") => (x.as_f64().unwrap() - y.as_f64().unwrap()).abs() <= 1.0,
        (Value::Number(x), Value::Number(y)) => x.as_f64() == y.as_f64(),
        _ => a == b,
    }
}

/// Every query of the oracle's table: `(golden entry, ours)` that differ.
pub fn mismatches(golden: &Value) -> Vec<(Value, Value)> {
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_millis() as i64;
    golden["queries"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|g| {
            let ours = describe(g["query"].as_str().unwrap(), now);
            (!same(g, &ours, "")).then(|| (g.clone(), ours))
        })
        .collect()
}

#[test]
fn every_query_makes_the_criteria_lazer_makes() {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..");
    let golden_path = root.join("reference/golden/filter-query/filter-query.json");
    if !golden_path.exists() {
        skipped!("no filter-query golden");
        return;
    }
    let golden: Value = serde_json::from_str(&std::fs::read_to_string(&golden_path).unwrap()).unwrap();
    let queries = golden["queries"].as_array().unwrap();
    // the table is the script's lines
    let script = std::fs::read_to_string(root.join("tools/lazer-oracle/scripts/filter-queries.txt")).unwrap();
    let lines: Vec<&str> = script.lines().collect();
    assert_eq!(queries.len(), lines.len(), "the golden was made from another table: re-run the oracle");
    assert!(queries.iter().zip(&lines).all(|(g, l)| g["query"] == *l));
    assert!(queries.len() >= 200);

    let bad = mismatches(&golden);
    let report: Vec<String> = bad.iter().take(6).map(|(g, o)| format!("{}\n  lazer {g}\n  ours  {o}", g["query"])).collect();
    assert!(bad.is_empty(), "{} of {} queries differ:\n{}", bad.len(), queries.len(), report.join("\n"));
}
