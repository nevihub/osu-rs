//! `osu_pp::performance_breakdown` against lazer's `OsuPerformanceCalculator` (oracle command `perf`, files
//! `reference/golden/<map>.perf.json`): 17 mod sets times 5 score shapes per map, each with the perfect play beside it.
//!
//! Run `cargo test -p osu-pp --test perf_golden -- --nocapture` for the per-attribute maximum differences.

use osu_pp::diff::perf::{PerfAttributes, PerfScore};
use osu_pp::{performance_breakdown, Mods};
use serde_json::Value;

/// Largest allowed difference, relative to max(1, |expected|).
const TOLERANCE: f64 = 1e-9;

fn setup_of(case: &Value) -> (Mods, PerfScore) {
    let mut m = Mods::NOMOD;
    let mut s = PerfScore {
        accuracy: case["accuracy"].as_f64().unwrap(),
        max_combo: case["max_combo"].as_i64().unwrap() as i32,
        great: case["great"].as_i64().unwrap() as i32,
        ok: case["ok"].as_i64().unwrap() as i32,
        meh: case["meh"].as_i64().unwrap() as i32,
        miss: case["miss"].as_i64().unwrap() as i32,
        slider_tail_hit: case["slider_tail_hit"].as_i64().unwrap() as i32,
        large_tick_miss: case["large_tick_miss"].as_i64().unwrap() as i32,
        ..PerfScore::default()
    };
    for md in case["mods"].as_array().unwrap() {
        match md["acronym"].as_str().unwrap() {
            "EZ" => m.bits |= 2,
            "HD" => m.bits |= 8,
            "HR" => m.bits |= 16,
            "FL" => m.bits |= 1024,
            "TC" => {
                m.traceable = true;
                s.traceable = true;
            }
            "DT" => m.clock_rate = Some(1.5),
            "HT" => m.clock_rate = Some(0.75),
            "NF" => s.no_fail = true,
            "SO" => s.spun_out = true,
            "RX" => s.relax = true, // only the performance side: the difficulty side of Relax is not ported (see diff/mod.rs), so the oracle has no RX case
            "AP" => s.autopilot = true,
            // Classic's "no slider head accuracy" is on by default
            "CL" => s.classic_slider_accuracy = true,
            other => panic!("the test does not know mod {other}"),
        }
    }
    (m, s)
}

fn values(p: &PerfAttributes) -> [(&'static str, f64); 11] {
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

fn expected(v: &Value) -> [f64; 11] {
    let f = |k: &str| v[k].as_f64().unwrap_or(-1.0);
    [f("aim"), f("speed"), f("accuracy"), f("flashlight"), f("reading"), f("effective_miss_count"), f("combo_based_estimated_miss_count"), f("aim_estimated_slider_breaks"), f("speed_estimated_slider_breaks"), f("speed_deviation"), f("total")]
}

#[test]
fn performance_matches_lazer_for_every_golden_case() {
    let root = manifest_dir().join("../../reference");
    let mut files: Vec<_> = std::fs::read_dir(root.join("golden")).unwrap().filter_map(|e| e.ok()).map(|e| e.path()).filter(|p| p.to_string_lossy().ends_with(".perf.json")).collect();
    files.sort();
    assert!(!files.is_empty(), "no reference/golden/*.perf.json: run the oracle command `perf`");

    let (mut cases, mut bad) = (0, Vec::new());
    let mut worst = 0.0f64;
    for file in &files {
        let map_name = file.file_name().unwrap().to_string_lossy().trim_end_matches(".perf.json").to_string();
        let golden: Value = serde_json::from_slice(&std::fs::read(file).unwrap()).unwrap();
        let osu = std::fs::read(root.join("maps").join(format!("{map_name}.osu"))).unwrap();
        for case in golden["cases"].as_array().unwrap() {
            let name = case["name"].as_str().unwrap();
            let (mods, score) = setup_of(case);
            let got = performance_breakdown(&osu, &mods, &score).unwrap_or_else(|e| panic!("{map_name} {name}: {e:?}"));
            for (which, p, want) in [("performance", &got.performance, &case["performance"]), ("perfect", &got.perfect, &case["perfect"])] {
                for ((key, g), w) in values(p).into_iter().zip(expected(want)) {
                    let diff = (g - w).abs() / w.abs().max(1.0);
                    worst = worst.max(diff);
                    if diff > TOLERANCE {
                        bad.push(format!("{map_name} {name} {which}: {key} {g} vs lazer {w} (diff {diff:.3e})"));
                    }
                }
            }
            cases += 1;
        }
    }
    println!("{cases} cases in {} maps; largest relative difference {worst:.3e}", files.len());
    assert!(bad.is_empty(), "{} values differ by more than {TOLERANCE:e}; first 25:\n{}", bad.len(), bad.iter().take(25).cloned().collect::<Vec<_>>().join("\n"));
}

fn manifest_dir() -> std::path::PathBuf {
    std::env::var_os("CARGO_MANIFEST_DIR").map_or_else(|| std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")), std::path::PathBuf::from)
}
