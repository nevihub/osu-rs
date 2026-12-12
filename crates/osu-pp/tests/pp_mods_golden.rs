//! Star rating and performance for every mod of lazer's osu! ruleset against lazer's own calculators (oracle command `pp-mods`, files
//! `reference/golden/pp-mods/<map>.pp-mods.json`): about 160 mod sets per map (every mod alone, Relax, Autopilot, Touch Device, Magnetised,
//! Deflate, Blinds, Traceable, the map mods and the rate mods in combinations), each with the difficulty attributes and three scores
//! (perfect, a few misses, a messy play) with the perfect play beside each.
//!
//! The mods come from the file's mod list through `Mods::apply_code`, the way the app turns a mod's code into the calculator's input.
//!
//! Run `cargo test -p osu-pp --test pp_mods_golden -- --nocapture` for the largest differences.

use osu_pp::diff::perf::{PerfAttributes, PerfScore};
use osu_pp::{attributes, performance_breakdown, Attributes, Mods};
use serde_json::Value;

/// Largest allowed difference of a difficulty attribute, relative to max(1, |expected|) (the bound `stars_golden` holds).
const STARS_TOLERANCE: f64 = 1e-12;
/// Largest allowed difference of a performance value (the bound `perf_golden` holds).
const PERF_TOLERANCE: f64 = 1e-9;

fn mods_of(case: &Value) -> Mods {
    let mut m = Mods::NOMOD;
    for md in case["mods"].as_array().unwrap() {
        let settings: Vec<(&str, &str)> = md["settings"].as_object().unwrap().iter().map(|(k, v)| (k.as_str(), v.as_str().unwrap())).collect();
        let acronym = md["acronym"].as_str().unwrap();
        m.apply_code(acronym, &settings).unwrap_or_else(|e| panic!("{acronym}: {e}"));
    }
    // a rate mod's rate is what lazer's `CalculateRateWithMods` gave
    let rate = case["clock_rate"].as_f64().unwrap();
    assert!((m.clock_rate.unwrap_or(1.0) - rate).abs() < 1e-12, "{}: the mods give rate {:?}, lazer {rate}", case["name"], m.clock_rate);
    m
}

fn difficulty_values(case: &Value) -> [(&'static str, f64); 12] {
    let f = |k: &str| case[k].as_f64().unwrap_or(0.0);
    [
        ("stars", f("star_rating")),
        ("max_combo", f("max_combo")),
        ("aim", f("aim")),
        ("speed", f("speed")),
        ("flashlight", f("flashlight")),
        ("reading", f("reading")),
        ("slider_factor", f("slider_factor")),
        ("speed_note_count", f("speed_note_count")),
        ("aim_difficult_slider_count", f("aim_difficult_slider_count")),
        ("aim_difficult_strain_count", f("aim_difficult_strain_count")),
        ("speed_difficult_strain_count", f("speed_difficult_strain_count")),
        ("reading_difficult_note_count", f("reading_difficult_note_count")),
    ]
}

fn actual_difficulty(a: &Attributes) -> [f64; 12] {
    [a.stars, a.max_combo as f64, a.aim, a.speed, a.flashlight.unwrap_or(0.0), a.reading, a.slider_factor, a.speed_note_count, a.aim_difficult_slider_count, a.aim_difficult_strain_count, a.speed_difficult_strain_count, a.reading_difficult_note_count]
}

fn perf_values(p: &PerfAttributes) -> [(&'static str, f64); 11] {
    [
        ("aim", p.aim),
        ("speed", p.speed),
        ("accuracy", p.accuracy),
        ("flashlight", p.flashlight),
        ("reading", p.reading),
        ("effective_miss_count", p.effective_miss_count),
        ("combo_based_estimated_miss_count", p.combo_based_estimated_miss_count),
        ("aim_estimated_slider_breaks", p.aim_estimated_slider_breaks),
        ("speed_estimated_slider_breaks", p.speed_estimated_slider_breaks),
        ("speed_deviation", p.speed_deviation.unwrap_or(-1.0)),
        ("total", p.total),
    ]
}

fn perf_expected(v: &Value) -> [f64; 11] {
    let f = |k: &str| v[k].as_f64().unwrap_or(-1.0);
    [f("aim"), f("speed"), f("accuracy"), f("flashlight"), f("reading"), f("effective_miss_count"), f("combo_based_estimated_miss_count"), f("aim_estimated_slider_breaks"), f("speed_estimated_slider_breaks"), f("speed_deviation"), f("total")]
}

#[test]
fn stars_and_pp_match_lazer_for_every_mod() {
    let root = manifest_dir().join("../../reference");
    let dir = root.join("golden/pp-mods");
    let mut files: Vec<_> = std::fs::read_dir(&dir).unwrap_or_else(|e| panic!("{}: {e}: run `make-golden.ps1 -Stage pp-mods`", dir.display())).filter_map(|e| e.ok()).map(|e| e.path()).filter(|p| p.to_string_lossy().ends_with(".pp-mods.json")).collect();
    files.sort();
    assert!(!files.is_empty(), "no reference/golden/pp-mods/*.pp-mods.json: run the oracle command `pp-mods`");

    let (mut cases, mut scores, mut bad) = (0, 0, Vec::new());
    let (mut worst_stars, mut worst_perf) = (0.0f64, 0.0f64);
    for file in &files {
        let map_name = file.file_name().unwrap().to_string_lossy().trim_end_matches(".pp-mods.json").to_string();
        let golden: Value = serde_json::from_slice(&std::fs::read(file).unwrap()).unwrap();
        let osu = std::fs::read(root.join("maps").join(format!("{map_name}.osu"))).unwrap();
        for case in golden["cases"].as_array().unwrap() {
            let name = case["name"].as_str().unwrap();
            let place = format!("{map_name} {name}");
            let mods = mods_of(case);

            let got = actual_difficulty(&attributes(&osu, &mods).unwrap_or_else(|e| panic!("{place}: {e}")));
            for (i, (key, want)) in difficulty_values(case).into_iter().enumerate() {
                let diff = (got[i] - want).abs() / want.abs().max(1.0);
                worst_stars = worst_stars.max(diff);
                if diff > STARS_TOLERANCE {
                    bad.push(format!("{place}: {key} {} vs lazer {want} (diff {diff:.3e})", got[i]));
                }
            }

            for sc in case["scores"].as_array().unwrap() {
                let shape = sc["shape"].as_str().unwrap();
                let i = |k: &str| sc[k].as_i64().unwrap() as i32;
                let score = PerfScore {
                    accuracy: sc["accuracy"].as_f64().unwrap(),
                    max_combo: i("max_combo"),
                    great: i("great"),
                    ok: i("ok"),
                    meh: i("meh"),
                    miss: i("miss"),
                    slider_tail_hit: i("slider_tail_hit"),
                    large_tick_miss: i("large_tick_miss"),
                    ..mods.perf_score()
                };
                let b = performance_breakdown(&osu, &mods, &score).unwrap_or_else(|e| panic!("{place} {shape}: {e:?}"));
                // `perfect` is the perfect play of the mods: lazer's attribute of the case (`BeatmapDifficultyCache`), the same for every shape
                for (which, p, want) in [("performance", &b.performance, &sc["performance"]), ("perfect", &b.perfect, &case["perfect"])] {
                    for ((key, g), w) in perf_values(p).into_iter().zip(perf_expected(want)) {
                        let diff = (g - w).abs() / w.abs().max(1.0);
                        worst_perf = worst_perf.max(diff);
                        if diff > PERF_TOLERANCE {
                            bad.push(format!("{place} {shape} {which}: {key} {g} vs lazer {w} (diff {diff:.3e})"));
                        }
                    }
                }
                scores += 1;
            }
            cases += 1;
        }
    }
    println!("{cases} mod sets and {scores} scores in {} maps; largest relative difference: difficulty {worst_stars:.3e}, performance {worst_perf:.3e}", files.len());
    if !bad.is_empty() {
        // which mod sets fail: a line is `<map> <mod set>[ <shape> <which>]: <value>`
        let mut sets: Vec<&str> = bad.iter().filter_map(|l| l.split_once(' ')).map(|(_, rest)| rest.split(": ").next().unwrap_or(rest)).map(|r| r.split(" perfect").next().unwrap_or(r).split(" few_misses").next().unwrap_or(r).split(" messy").next().unwrap_or(r)).collect();
        sets.sort_unstable();
        sets.dedup();
        println!("failing mod sets: {}", sets.join(" | "));    }
    assert!(bad.is_empty(), "{} values differ from lazer; first 40:\n{}", bad.len(), bad.iter().take(40).cloned().collect::<Vec<_>>().join("\n"));
}

fn manifest_dir() -> std::path::PathBuf {
    std::env::var_os("CARGO_MANIFEST_DIR").map_or_else(|| std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")), std::path::PathBuf::from)
}
