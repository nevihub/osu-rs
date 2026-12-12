//! `osu_pp::stars` / `osu_pp::attributes` against lazer's `OsuDifficultyCalculator` (oracle command `stars`, files
//! `reference/golden/<map>.stars.json`): 42 mod sets per map, 16 maps. The mods are mapped the way the song select maps its
//! practice options (`LazerSelect::mods_changed`): EZ, HD, HR, FL as legacy bits, TC as a flag, any rate mod (DT, NC, HT, DC with
//! its speed) as a clock rate, difficulty adjust values as overrides.
//!
//! Run `cargo test -p osu-pp --test stars_golden -- --nocapture` for the per-attribute maximum differences.

use osu_pp::{attributes, Attributes, Mods};
use serde_json::Value;

/// Largest allowed difference, relative to max(1, |expected|).
const TOLERANCE: f64 = 1e-12;

fn mods_of(case: &Value) -> Mods {
    let mut m = Mods::NOMOD;
    let rate = case["clock_rate"].as_f64().unwrap();
    if (rate - 1.0).abs() > 1e-12 {
        m.clock_rate = Some(rate);
    }
    for md in case["mods"].as_array().unwrap() {
        let s = &md["settings"];
        let num = |k: &str| s.get(k).and_then(|v| v.as_str()).map(|v| v.parse::<f32>().unwrap());
        match md["acronym"].as_str().unwrap() {
            "EZ" => m.bits |= 2,
            "HD" => {
                m.bits |= 8;
                m.hd_only_fade_approach_circles = s.get("only_fade_approach_circles").and_then(|v| v.as_str()) == Some("True");
            }
            "HR" => m.bits |= 16,
            "FL" => m.bits |= 1024,
            "TC" => m.traceable = true,
            "DT" | "NC" | "HT" | "DC" => {}
            "DA" => {
                (m.cs, m.ar, m.od, m.hp) = (num("circle_size"), num("approach_rate"), num("overall_difficulty"), num("drain_rate"));
            }
            other => panic!("the test does not know mod {other}"),
        }
    }
    m
}

fn expected_of(case: &Value) -> [(&'static str, f64); 12] {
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

fn actual_of(a: &Attributes) -> [f64; 12] {
    [a.stars, a.max_combo as f64, a.aim, a.speed, a.flashlight.unwrap_or(0.0), a.reading, a.slider_factor, a.speed_note_count, a.aim_difficult_slider_count, a.aim_difficult_strain_count, a.speed_difficult_strain_count, a.reading_difficult_note_count]
}

#[test]
fn stars_match_lazer_for_every_golden_case() {
    // `OSU_PP_STARS_ROOT=<dir with maps/ and golden/>` points the test at other maps and oracle files (a wider check outside git)
    let root = std::env::var_os("OSU_PP_STARS_ROOT").map_or_else(|| manifest_dir().join("../../reference"), std::path::PathBuf::from);
    let mut files: Vec<_> = std::fs::read_dir(root.join("golden")).unwrap().filter_map(|e| e.ok()).map(|e| e.path()).filter(|p| p.to_string_lossy().ends_with(".stars.json")).collect();
    files.sort();
    assert!(!files.is_empty(), "no reference/golden/*.stars.json: run tools/lazer-oracle/make-golden.ps1 -Stage stars");

    let (mut cases, mut bad) = (0, Vec::new());
    // per attribute: (largest difference, where)
    let mut max_diff: Vec<(&str, f64, String)> = Vec::new();
    let mut max_star_diff = (0.0f64, String::new());
    for file in &files {
        let map_name = file.file_name().unwrap().to_string_lossy().trim_end_matches(".stars.json").to_string();
        let golden: Value = serde_json::from_slice(&std::fs::read(file).unwrap()).unwrap();
        let osu = std::fs::read(root.join("maps").join(format!("{map_name}.osu"))).unwrap();
        for case in golden["cases"].as_array().unwrap() {
            let name = case["name"].as_str().unwrap();
            let got = match attributes(&osu, &mods_of(case)) {
                Ok(a) => a,
                // rosu-pp refuses maps built to hang a calculator; lazer rates them. Only the wider run may meet one.
                Err(osu_pp::PpError::TooSuspicious) if std::env::var_os("OSU_PP_STARS_ROOT").is_some() => {
                    println!("skipped {map_name} (too suspicious)");
                    break;
                }
                Err(e) => panic!("{map_name} {name}: {e}"),
            };
            let got = actual_of(&got);
            for (i, (key, want)) in expected_of(case).into_iter().enumerate() {
                let diff = (got[i] - want).abs() / want.abs().max(1.0);
                let place = format!("{map_name} {name}");
                match max_diff.iter_mut().find(|(k, ..)| *k == key) {
                    Some(e) if diff > e.1 => (e.1, e.2) = (diff, place.clone()),
                    Some(_) => {}
                    None => max_diff.push((key, diff, place.clone())),
                }
                if key == "stars" && (got[i] - want).abs() > max_star_diff.0 {
                    max_star_diff = ((got[i] - want).abs(), format!("{place}: {} vs lazer {}", got[i], want));
                }
                if diff > TOLERANCE {
                    bad.push(format!("{place}: {key} {} vs lazer {want} (diff {diff:.3e})", got[i]));
                }
            }
            cases += 1;
        }
    }
    println!("{cases} cases in {} maps; largest relative difference per attribute:", files.len());
    for (k, d, place) in &max_diff {
        println!("  {k:28} {d:.3e}  ({place})");
    }
    println!("largest absolute star difference: {:.6e} at {}", max_star_diff.0, max_star_diff.1);
    assert!(bad.is_empty(), "{} of {} attribute values differ by more than {TOLERANCE:e}; first 25:\n{}", bad.len(), cases * 12, bad.iter().take(25).cloned().collect::<Vec<_>>().join("\n"));
}

fn manifest_dir() -> std::path::PathBuf {
    std::env::var_os("CARGO_MANIFEST_DIR").map_or_else(|| std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")), std::path::PathBuf::from)
}
