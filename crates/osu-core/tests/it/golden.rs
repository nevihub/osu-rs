//! Compares the objects this crate builds with the answers of lazer's own code in `reference/golden`.
//!
//! Tolerances come from `reference/golden/SCHEMA.md`: integers, strings and booleans exactly, times within
//! 1e-6 ms, positions and sizes within 1e-3 osu! pixels. The test prints the largest difference seen per field.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use osu_core::golden::{md5_hex, objects_json};
use osu_core::{load_playable, Mods};
use serde_json::Value;

fn repo_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..").canonicalize().expect("repo root")
}

#[derive(Clone, Copy, Debug)]
enum Tol {
    Exact,
    /// Absolute tolerance.
    Abs(f64),
    /// Relative tolerance (for values with no natural unit).
    Rel(f64),
}

/// Tolerance for a number found under JSON key `key`. Unknown keys are an error so a new field cannot slip by.
fn tolerance(key: &str) -> Option<Tol> {
    Some(match key {
        // integers (written as JSON numbers)
        "schema" | "index" | "stack_height" | "combo_index" | "combo_index_with_offsets" | "index_in_combo" | "span_count"
        | "span_index" | "spins_required" | "maximum_bonus_spins" | "spins_required_for_bonus" | "format_version" => Tol::Exact,
        // times in ms
        "start_time" | "end_time" | "time" | "time_preempt" | "time_fade_in" | "span_duration" | "duration" | "great" | "ok"
        | "meh" | "miss" => Tol::Abs(1e-6),
        // positions and sizes in osu! pixels
        "x" | "y" | "stacked_x" | "stacked_y" | "scale" | "radius" | "end_x" | "end_y" | "stacked_end_x" | "stacked_end_y"
        | "distance" | "tick_distance" | "path" | "position_at" => Tol::Abs(1e-3),
        // difficulty settings
        "cs" | "ar" | "od" | "hp" => Tol::Abs(1e-6),
        "slider_multiplier" | "slider_tick_rate" | "velocity" => Tol::Rel(1e-9),
        _ => return None,
    })
}

#[derive(Default)]
struct Report {
    /// Largest difference per field path, with the first place it was seen.
    max_diff: BTreeMap<String, (f64, String)>,
    mismatches: Vec<String>,
    values: usize,
}

impl Report {
    fn fail(&mut self, msg: String) {
        self.mismatches.push(msg);
    }

    fn note(&mut self, field: &str, diff: f64, at: &str) {
        let e = self.max_diff.entry(field.to_owned()).or_insert((0.0, at.to_owned()));
        if diff > e.0 {
            *e = (diff, at.to_owned());
        }
    }
}

/// Field path without array indices: `objects.slider.nested.x`.
fn compare(rep: &mut Report, field: &str, at: &str, key: &str, tol: Option<Tol>, a: &Value, b: &Value) {
    match (a, b) {
        (Value::Object(x), Value::Object(y)) => {
            for (k, xv) in x {
                let sub_field = if field.is_empty() { k.clone() } else { format!("{field}.{k}") };
                let sub_at = format!("{at}.{k}");
                match y.get(k) {
                    None => rep.fail(format!("{sub_at}: missing in ours")),
                    Some(yv) => {
                        // Objects and arrays inherit the tolerance of the key above; leaf numbers use their own key.
                        let sub_tol = tolerance(k).or(tol);
                        if sub_tol.is_none() && (xv.is_number()) {
                            rep.fail(format!("{sub_at}: no tolerance defined for field {k:?}"));
                            continue;
                        }
                        compare(rep, &sub_field, &sub_at, k, sub_tol, xv, yv);
                    }
                }
            }
            for k in y.keys() {
                if !x.contains_key(k) {
                    rep.fail(format!("{at}.{k}: extra field in ours"));
                }
            }
        }
        (Value::Array(x), Value::Array(y)) => {
            if x.len() != y.len() {
                rep.fail(format!("{at}: array length lazer {} vs ours {}", x.len(), y.len()));
                return;
            }
            // position_at rows are [p, x, y]: p must be identical.
            for (i, (xv, yv)) in x.iter().zip(y).enumerate() {
                let sub_at = format!("{at}[{i}]");
                if (key == "position_at" || key == "path")
                    && let (Value::Array(xr), Value::Array(yr)) = (xv, yv)
                {
                    if xr.len() != yr.len() {
                        rep.fail(format!("{sub_at}: row length lazer {} vs ours {}", xr.len(), yr.len()));
                        continue;
                    }
                    for (j, (xn, yn)) in xr.iter().zip(yr).enumerate() {
                        let (sub_field, t) = if key == "position_at" && j == 0 {
                            (format!("{field}.p"), Tol::Exact)
                        } else {
                            (format!("{field}.xy"), Tol::Abs(1e-3))
                        };
                        compare_number(rep, &sub_field, &format!("{sub_at}[{j}]"), t, xn, yn);
                    }
                    continue;
                }
                compare(rep, field, &sub_at, key, tol, xv, yv);
            }
        }
        (Value::Number(_), Value::Number(_)) => compare_number(rep, field, at, tol.unwrap_or(Tol::Exact), a, b),
        (Value::Null, Value::Null) => {}
        _ => {
            if a != b {
                rep.fail(format!("{at}: lazer {a} vs ours {b}"));
            }
        }
    }
}

fn compare_number(rep: &mut Report, field: &str, at: &str, tol: Tol, a: &Value, b: &Value) {
    rep.values += 1;
    let (Some(x), Some(y)) = (a.as_f64(), b.as_f64()) else {
        rep.fail(format!("{at}: not a number: lazer {a} vs ours {b}"));
        return;
    };
    let diff = (x - y).abs();
    let (limit, shown) = match tol {
        Tol::Exact => (0.0, diff),
        Tol::Abs(t) => (t, diff),
        Tol::Rel(t) => (t * x.abs().max(y.abs()), if x == y { 0.0 } else { diff / x.abs().max(y.abs()) }),
    };
    rep.note(field, shown, at);
    if diff > limit {
        rep.fail(format!("{at}: lazer {x} vs ours {y} (diff {diff:e}, allowed {limit:e})"));
    }
}

/// The mods of a file name tag: `RD_Seed=1_AngleSharpness=5+EZ` stands for `RD:Seed=1;AngleSharpness=5+EZ` (a file name cannot hold `:` or `;`).
pub fn mods_of_tag(tag: &str) -> String {
    tag.split('+')
        .map(|piece| match piece.split_once('_') {
            Some((acronym, settings)) => format!("{acronym}:{}", settings.replace('_', ";")),
            None => piece.to_owned(),
        })
        .collect::<Vec<_>>()
        .join("+")
}

/// `<map>.<mods>.objects.json` -> (map name, mods).
fn split_name(file: &str) -> (String, String) {
    let stem = file.strip_suffix(".objects.json").expect("objects file");
    let (map, mods) = stem.rsplit_once('.').expect("<map>.<mods>");
    (map.to_owned(), mods.to_owned())
}

#[test]
fn objects_match_lazer_golden_files() {
    let root = repo_root();
    let golden_dir = root.join("reference/golden");
    let mut files: Vec<PathBuf> = std::fs::read_dir(&golden_dir)
        .unwrap_or_else(|e| panic!("cannot read {}: {e}", golden_dir.display()))
        .filter_map(|e| e.ok().map(|e| e.path()))
        .filter(|p| p.file_name().and_then(|n| n.to_str()).is_some_and(|n| n.ends_with(".objects.json")))
        .collect();
    files.sort();

    assert!(
        !files.is_empty(),
        "no *.objects.json files in {}: run tools/lazer-oracle/make-golden.ps1 first; this test must not pass by finding nothing",
        golden_dir.display()
    );

    let mut total = Report::default();
    let mut failed_files = Vec::new();

    for path in &files {
        let name = path.file_name().unwrap().to_str().unwrap().to_owned();
        let (map, mods_code) = split_name(&name);
        let map_path = root.join("reference/maps").join(format!("{map}.osu"));
        let bytes = std::fs::read(&map_path).unwrap_or_else(|e| panic!("{name}: cannot read {}: {e}", map_path.display()));
        let golden: Value = serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap_or_else(|e| panic!("{name}: bad JSON: {e}"));

        let mods = Mods::from_codes(&mods_of_tag(&mods_code)).unwrap_or_else(|e| panic!("{name}: {e}"));
        let beatmap = load_playable(&bytes, &mods).unwrap_or_else(|e| panic!("{name}: {e}"));
        let ours = objects_json(&beatmap, &md5_hex(&bytes));

        let mut rep = Report::default();
        // The golden file must be about this very map file.
        if golden["map_md5"] != ours["map_md5"] {
            rep.fail(format!("map_md5: golden {} vs file {} (golden is stale or the map changed)", golden["map_md5"], ours["map_md5"]));
        }
        compare(&mut rep, "", &name, "", None, &golden, &ours);

        if !rep.mismatches.is_empty() {
            failed_files.push(name.clone());
            eprintln!("FAIL {name}: {} mismatches; first ones:", rep.mismatches.len());
            for m in rep.mismatches.iter().take(8) {
                eprintln!("    {m}");
            }
        }

        total.values += rep.values;
        for (field, (d, at)) in rep.max_diff {
            let e = total.max_diff.entry(field).or_insert((0.0, at.clone()));
            if d > e.0 {
                *e = (d, at);
            }
        }
    }

    eprintln!("compared {} golden files, {} numbers", files.len(), total.values);
    eprintln!("largest difference per field (absolute; relative for velocity and slider settings):");
    for (field, (d, at)) in &total.max_diff {
        eprintln!("    {field:<40} {d:.3e}   first at {at}");
    }

    assert!(
        failed_files.is_empty(),
        "{} of {} golden files do not match: {:?}",
        failed_files.len(),
        files.len(),
        failed_files
    );
}
