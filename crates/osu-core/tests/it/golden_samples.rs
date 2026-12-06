//! Compares the hit sounds this crate resolves with the answers of lazer's own objects in
//! `reference/golden/*.samples.json` (format: SCHEMA.md, "samples").
//!
//! Every field of every sample is compared: strings, booleans and integers exactly, lookup names in
//! order. Times (which only line the file up with the `objects` file) within 1e-6 ms. The oracle's
//! `plays` words describe lazer's drawables, which this crate does not have; they are checked against
//! the list in SCHEMA.md and then left out of the comparison.

use std::path::{Path, PathBuf};

use osu_core::golden::{md5_hex, samples_json};
use osu_core::{load_playable, Mods};
use serde_json::Value;

fn repo_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..").canonicalize().expect("repo root")
}

/// The words SCHEMA.md lists for "plays".
const PLAYS: &[&str] = &[
    "on_hit_at_click",
    "never_direct",
    "on_tick_hit",
    "on_repeat_hit",
    "at_slider_end_if_tail_hit",
    "loop_while_tracking",
    "on_spinner_hit_at_end",
    "loop_while_spinning",
    "on_spin_completed",
    "on_extra_spin_after_bonus_ticks",
];

/// Removes every `plays` key from `v`, noting words that are not in [`PLAYS`] as problems.
fn strip_plays(v: &mut Value, at: &str, problems: &mut Vec<String>) {
    match v {
        Value::Object(m) => {
            if let Some(p) = m.remove("plays") {
                match p.as_str() {
                    Some(w) if PLAYS.contains(&w) => {}
                    _ => problems.push(format!("{at}: unknown plays word {p}")),
                }
            }
            for (k, x) in m.iter_mut() {
                strip_plays(x, &format!("{at}.{k}"), problems);
            }
        }
        Value::Array(a) => {
            for (i, x) in a.iter_mut().enumerate() {
                strip_plays(x, &format!("{at}[{i}]"), problems);
            }
        }
        _ => {}
    }
}

#[derive(Default)]
struct Diff {
    first: Vec<String>,
    count: usize,
    compared: usize,
}

impl Diff {
    fn fail(&mut self, msg: String) {
        self.count += 1;
        if self.first.len() < 6 {
            self.first.push(msg);
        }
    }
}

fn compare(d: &mut Diff, at: &str, key: &str, lazer: &Value, ours: &Value) {
    match (lazer, ours) {
        (Value::Object(a), Value::Object(b)) => {
            for (k, av) in a {
                match b.get(k) {
                    Some(bv) => compare(d, &format!("{at}.{k}"), k, av, bv),
                    None => d.fail(format!("{at}.{k}: missing in ours")),
                }
            }
            for k in b.keys().filter(|k| !a.contains_key(*k)) {
                d.fail(format!("{at}.{k}: extra field in ours"));
            }
        }
        (Value::Array(a), Value::Array(b)) => {
            if a.len() != b.len() {
                d.fail(format!("{at}: lazer has {} entries, ours {}", a.len(), b.len()));
                return;
            }
            for (i, (av, bv)) in a.iter().zip(b).enumerate() {
                compare(d, &format!("{at}[{i}]"), key, av, bv);
            }
        }
        (Value::Number(a), Value::Number(b)) if matches!(key, "start_time" | "end_time" | "time") => {
            d.compared += 1;
            let (x, y) = (a.as_f64().unwrap(), b.as_f64().unwrap());
            if (x - y).abs() > 1e-6 {
                d.fail(format!("{at}: lazer {x} vs ours {y}"));
            }
        }
        _ => {
            d.compared += 1;
            if lazer != ours {
                d.fail(format!("{at}: lazer {lazer} vs ours {ours}"));
            }
        }
    }
}

#[test]
fn samples_match_lazer_golden_files() {
    let root = repo_root();
    let dir = root.join("reference/golden");
    let mut files: Vec<PathBuf> = std::fs::read_dir(&dir)
        .unwrap_or_else(|e| panic!("cannot read {}: {e}", dir.display()))
        .filter_map(|e| e.ok().map(|e| e.path()))
        .filter(|p| p.file_name().and_then(|n| n.to_str()).is_some_and(|n| n.ends_with(".samples.json")))
        .collect();
    files.sort();

    assert!(
        !files.is_empty(),
        "no *.samples.json files in {}: run tools/lazer-oracle/make-golden.ps1 -Stage samples first; this test must not pass by finding nothing",
        dir.display()
    );

    let (mut matched, mut values) = (0, 0);
    let mut failed = Vec::new();

    for path in &files {
        let name = path.file_name().unwrap().to_str().unwrap().to_owned();
        let stem = name.strip_suffix(".samples.json").unwrap();
        let (map, mods_code) = stem.rsplit_once('.').expect("<map>.<mods>");
        let bytes = std::fs::read(root.join("reference/maps").join(format!("{map}.osu")))
            .unwrap_or_else(|e| panic!("{name}: cannot read the map: {e}"));

        let mut golden: Value = serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap_or_else(|e| panic!("{name}: bad JSON: {e}"));
        let mut problems = Vec::new();
        strip_plays(&mut golden, &name, &mut problems);

        let mods = Mods::from_codes(mods_code).unwrap_or_else(|e| panic!("{name}: {e}"));
        let beatmap = load_playable(&bytes, &mods).unwrap_or_else(|e| panic!("{name}: {e}"));
        let ours = samples_json(&beatmap, &md5_hex(&bytes));

        let mut d = Diff::default();
        for p in problems {
            d.fail(p);
        }
        compare(&mut d, &name, "", &golden, &ours);
        values += d.compared;

        if d.count == 0 {
            matched += 1;
        } else {
            eprintln!("FAIL {name}: {} differences; first:", d.count);
            for m in &d.first {
                eprintln!("    {m}");
            }
            failed.push(name);
        }
    }

    eprintln!("samples: {matched} of {} golden files match ({values} values compared)", files.len());
    assert!(failed.is_empty(), "{} of {} samples files do not match: {failed:?}", failed.len(), files.len());
}
