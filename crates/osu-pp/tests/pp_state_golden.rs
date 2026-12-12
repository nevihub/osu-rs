//! `osu_pp::LivePp` against lazer's pp counter (oracle command `pp-state`, files `reference/golden/<map>.pp-state.json`): the difficulty
//! attributes after the first N objects (`DifficultyCalculator.CalculateTimed`, with the legacy score attributes) and `OsuPerformanceCalculator`
//! on made-up scores of those N objects, Classic ones with a `LegacyTotalScore` among them (`OsuLegacyScoreMissCalculator`).
//!
//! Run `cargo test -p osu-pp --test pp_state_golden -- --nocapture` for the largest differences.

use osu_pp::{Judged, LivePp, Mods};
use serde_json::Value;
use std::collections::BTreeMap;

/// Largest allowed difference, relative to max(1, |expected|).
const TOLERANCE: f64 = 1e-9;

fn mods_of(case: &Value) -> Mods {
    let mut m = Mods::NOMOD;
    for acronym in case["mods"].as_array().unwrap() {
        match acronym.as_str().unwrap() {
            "EZ" => m.bits |= 2,
            "HD" => m.bits |= 8,
            "HR" => m.bits |= 16,
            "FL" => m.bits |= 1024,
            "TC" => m.traceable = true,
            "DT" => m.clock_rate = Some(1.5),
            "HT" => m.clock_rate = Some(0.75),
            "NF" => m.bits |= 1,
            "SO" => m.bits |= 4096,
            "CL" => m.classic = true,
            other => panic!("the test does not know mod {other}"),
        }
    }
    m
}

fn judged_of(case: &Value) -> Judged {
    Judged {
        max_combo: case["max_combo"].as_u64().unwrap() as u32,
        n300: case["great"].as_u64().unwrap() as u32,
        n100: case["ok"].as_u64().unwrap() as u32,
        n50: case["meh"].as_u64().unwrap() as u32,
        misses: case["miss"].as_u64().unwrap() as u32,
        slider_end_hits: case["slider_tail_hit"].as_u64().unwrap() as u32,
        large_tick_hits: 0,
        large_tick_misses: case["large_tick_miss"].as_u64().unwrap() as u32,
        accuracy: Some(case["accuracy"].as_f64().unwrap()),
        legacy_total_score: case["legacy_total_score"].as_i64(),
    }
}

/// A number, or null (`None`), or the text of NaN and infinities the oracle writes for what JSON cannot hold.
fn number(v: &Value) -> Option<f64> {
    match v {
        Value::Null => None,
        Value::String(s) => Some(match s.as_str() {
            "NaN" => f64::NAN,
            "Infinity" => f64::INFINITY,
            "-Infinity" => f64::NEG_INFINITY,
            other => panic!("unexpected number text {other}"),
        }),
        v => Some(v.as_f64().unwrap()),
    }
}

#[derive(Default)]
struct Tally {
    values: usize,
    bit_exact: usize,
    worst: f64,
    bad: Vec<String>,
    /// per attribute: values that are not bit-identical and the largest relative difference among them
    inexact: BTreeMap<String, (usize, f64)>,
}

impl Tally {
    fn check(&mut self, what: &str, got: Option<f64>, want: &Value) {
        let want = number(want);
        self.values += 1;
        let (g, w) = match (got, want) {
            (None, None) => {
                self.bit_exact += 1;
                return;
            }
            (Some(g), Some(w)) => (g, w),
            _ => {
                self.bad.push(format!("{what}: {got:?} vs lazer {want:?}"));
                return;
            }
        };
        if g.to_bits() == w.to_bits() || (g.is_nan() && w.is_nan()) {
            self.bit_exact += 1;
            return;
        }
        let diff = (g - w).abs() / w.abs().max(1.0);
        let e = self.inexact.entry(what.rsplit(": ").next().unwrap().to_string()).or_default();
        e.0 += 1;
        e.1 = e.1.max(diff);
        self.worst = self.worst.max(if diff.is_nan() { f64::INFINITY } else { diff });
        if diff.is_nan() || diff > TOLERANCE {
            self.bad.push(format!("{what}: {g} vs lazer {w} (diff {diff:.3e})"));
        }
    }
}

#[test]
fn live_pp_matches_lazer_for_every_golden_case() {
    let root = manifest_dir().join("../../reference");
    let mut files: Vec<_> = std::fs::read_dir(root.join("golden")).unwrap().filter_map(|e| e.ok()).map(|e| e.path()).filter(|p| p.to_string_lossy().ends_with(".pp-state.json")).collect();
    files.sort();
    assert!(!files.is_empty(), "no reference/golden/*.pp-state.json: run the oracle command `pp-state`");

    let (mut attributes, mut performance) = (Tally::default(), Tally::default());
    let mut cases = 0;
    let mut legacy_cases = 0;
    for file in &files {
        let map_name = file.file_name().unwrap().to_string_lossy().trim_end_matches(".pp-state.json").to_string();
        let golden: Value = serde_json::from_slice(&std::fs::read(file).unwrap()).unwrap();
        let osu = std::fs::read(root.join("maps").join(format!("{map_name}.osu"))).unwrap();

        // cases of one mod set, then by objects
        let mut sets: BTreeMap<String, (Mods, BTreeMap<u64, Vec<&Value>>)> = BTreeMap::new();
        for case in golden["cases"].as_array().unwrap() {
            let name = case["name"].as_str().unwrap();
            let set = name.split('.').next().unwrap().to_string();
            let entry = sets.entry(set).or_insert_with(|| (mods_of(case), BTreeMap::new()));
            entry.1.entry(case["objects"].as_u64().unwrap()).or_default().push(case);
        }

        for (set, (mods, by_objects)) in &sets {
            let mut live = LivePp::new(&osu, mods).unwrap_or_else(|e| panic!("{map_name} {set}: {e:?}"));
            let last = *by_objects.keys().last().unwrap();
            assert_eq!(live.objects() as u64, last, "{map_name} {set}: the cases end at the last object");
            // walk the play object by object, the way the HUD does; the pp is read where the golden has cases
            for n in 1..=last {
                let wanted = by_objects.get(&n);
                let first = wanted.map(|c| judged_of(c[0])).unwrap_or_default();
                live.next(first).unwrap();
                let Some(wanted) = wanted else { continue };

                let a = *live.attributes().unwrap();
                let d = &wanted[0]["difficulty"];
                let at = format!("{map_name} {set} after {n} objects");
                for (key, got) in [
                    ("star_rating", Some(a.star_rating)),
                    ("max_combo", Some(f64::from(a.max_combo))),
                    ("hit_circle_count", Some(f64::from(a.hit_circle_count))),
                    ("slider_count", Some(f64::from(a.slider_count))),
                    ("spinner_count", Some(f64::from(a.spinner_count))),
                    ("aim_difficulty", Some(a.aim_difficulty)),
                    ("aim_difficult_slider_count", Some(a.aim_difficult_slider_count)),
                    ("speed_difficulty", Some(a.speed_difficulty)),
                    ("speed_note_count", Some(a.speed_note_count)),
                    ("flashlight_difficulty", a.flashlight_difficulty),
                    ("reading_difficulty", Some(a.reading_difficulty)),
                    ("slider_factor", Some(a.slider_factor)),
                    ("aim_top_weighted_slider_factor", Some(a.aim_top_weighted_slider_factor)),
                    ("speed_top_weighted_slider_factor", Some(a.speed_top_weighted_slider_factor)),
                    ("aim_difficult_strain_count", Some(a.aim_difficult_strain_count)),
                    ("speed_difficult_strain_count", Some(a.speed_difficult_strain_count)),
                    ("reading_difficult_note_count", Some(a.reading_difficult_note_count)),
                    ("nested_score_per_object", Some(a.nested_score_per_object)),
                    ("legacy_score_base_multiplier", Some(a.legacy_score_base_multiplier)),
                    ("maximum_legacy_combo_score", Some(a.maximum_legacy_combo_score)),
                ] {
                    attributes.check(&format!("{at}: {key}"), got, &d[key]);
                }

                for case in wanted {
                    let name = case["name"].as_str().unwrap();
                    let p = live.current_performance(judged_of(case)).unwrap();
                    let want = &case["performance"];
                    for (key, got) in [
                        ("aim", Some(p.aim)),
                        ("speed", Some(p.speed)),
                        ("accuracy", Some(p.accuracy)),
                        ("flashlight", Some(p.flashlight)),
                        ("reading", Some(p.reading)),
                        ("effective_miss_count", Some(p.effective_miss_count)),
                        ("combo_based_estimated_miss_count", Some(p.combo_based_estimated_miss_count)),
                        ("score_based_estimated_miss_count", p.score_based_estimated_miss_count),
                        ("aim_estimated_slider_breaks", Some(p.aim_estimated_slider_breaks)),
                        ("speed_estimated_slider_breaks", Some(p.speed_estimated_slider_breaks)),
                        ("speed_deviation", p.speed_deviation),
                        ("total", Some(p.total)),
                    ] {
                        performance.check(&format!("{map_name} {name}: {key}"), got, &want[key]);
                    }
                    assert_eq!(live.current(judged_of(case)), Some(p.total));
                    if case["legacy_total_score"].as_i64().is_some() {
                        legacy_cases += 1;
                    }
                    cases += 1;
                }
            }
            assert!(live.next(Judged::default()).is_none(), "{map_name} {set}: one more object than the map has");
        }
    }

    println!(
        "{cases} cases ({legacy_cases} with a legacy total score) in {} maps; difficulty attributes: {} values, {} bit-identical, largest relative difference {:.3e}; pp: {} values, {} bit-identical, largest relative difference {:.3e}",
        files.len(),
        attributes.values,
        attributes.bit_exact,
        attributes.worst,
        performance.values,
        performance.bit_exact,
        performance.worst
    );
    for (name, t) in [("difficulty attributes", &attributes), ("pp", &performance)] {
        for (key, (n, worst)) in &t.inexact {
            println!("  {name}: {key}: {n} values not bit-identical, largest relative difference {worst:.3e}");
        }
    }
    let bad: Vec<_> = attributes.bad.iter().chain(&performance.bad).cloned().collect();
    assert!(bad.is_empty(), "{} values differ by more than {TOLERANCE:e}; first 25:\n{}", bad.len(), bad.iter().take(25).cloned().collect::<Vec<_>>().join("\n"));
}

fn manifest_dir() -> std::path::PathBuf {
    std::env::var_os("CARGO_MANIFEST_DIR").map_or_else(|| std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")), std::path::PathBuf::from)
}
