//! `osu_pp::standardised_from_legacy` against lazers stable-score conversion (`StandardisedScoreMigrationTools.UpdateFromLegacy`):
//! oracle command `legacy-score-convert`, golden `reference/golden/stable-import/legacy-score-convert.json` (333 cases:
//! 9 maps x 12 legacy mod sets x 3 play shapes, plus one all-zero play per map). Every case is replayed from its own input
//! fields (map, legacy mods, counts, max combo, legacy total) and both stored totals are compared exactly, with `accuracy`
//! compared with `==` on the round-trip-parsed `f64` (this crate's dev-dependency turns on serde_json's `float_roundtrip`).
//! No tolerances, no masks.

use osu_pp::{standardised_from_legacy, LegacyScoreInput};
use serde_json::Value;
use std::collections::HashMap;

/// `LegacyScoreConvertCommand.circlesMap(20)` (tools/lazer-oracle/LegacyScoreConvertCommand.cs:222-228), byte for byte.
fn synthetic_circles() -> Vec<u8> {
    let mut s = String::from("osu file format v14\n\n[General]\nMode: 0\n\n[Difficulty]\nHPDrainRate:5\nCircleSize:4\nOverallDifficulty:5\nApproachRate:5\nSliderMultiplier:1.4\nSliderTickRate:1\n\n[TimingPoints]\n0,500,4,1,0,100,1,0\n\n[HitObjects]\n");
    for i in 0..20 {
        s.push_str(&format!("256,192,{},1,0,0:0:0:0:\n", 1000 + i * 500));
    }
    s.into_bytes()
}

/// `LegacyScoreConvertCommand.spinnerMap()` (LegacyScoreConvertCommand.cs:230-231), byte for byte.
fn synthetic_spinner() -> Vec<u8> {
    "osu file format v14\n\n[General]\nMode: 0\n\n[Difficulty]\nHPDrainRate:5\nCircleSize:4\nOverallDifficulty:5\nApproachRate:5\nSliderMultiplier:1.4\nSliderTickRate:1\n\n[TimingPoints]\n0,500,4,1,0,100,1,0\n\n[HitObjects]\n256,192,1000,8,0,5000,0:0:0:0:\n".into()
}

/// `LegacyScoreConvertCommand.sliderMap()` (LegacyScoreConvertCommand.cs:233-234), byte for byte.
fn synthetic_slider() -> Vec<u8> {
    "osu file format v14\n\n[General]\nMode: 0\n\n[Difficulty]\nHPDrainRate:5\nCircleSize:4\nOverallDifficulty:5\nApproachRate:5\nSliderMultiplier:1.4\nSliderTickRate:1\n\n[TimingPoints]\n0,500,4,1,0,100,1,0\n\n[HitObjects]\n256,192,1000,2,0,B|306:192|356:192|406:192,3,800,0:0:0:0:\n".into()
}

fn manifest_dir() -> std::path::PathBuf {
    std::env::var_os("CARGO_MANIFEST_DIR").map_or_else(|| std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")), std::path::PathBuf::from)
}

#[test]
fn legacy_score_conversion_matches_the_lazer_oracle_golden() {
    let root = manifest_dir().join("../..");
    let golden: Value = serde_json::from_str(&std::fs::read_to_string(root.join("reference/golden/stable-import/legacy-score-convert.json")).unwrap()).unwrap();
    let cases = golden["cases"].as_array().unwrap();
    assert_eq!(cases.len(), 333, "the golden's case count");

    let mut maps: HashMap<String, Vec<u8>> = HashMap::new();

    let (mut matched, mut bad) = (0usize, Vec::new());
    for (i, case) in cases.iter().enumerate() {
        let label = format!(
            "case {i} {} {} {} mods={} legacy_mods={} n300={} n100={} n50={} miss={} max_combo={} legacy_total={}",
            case["map"],
            case["play"],
            case["legacy_mod_name"],
            case["mods"],
            case["legacy_mods"],
            case["n300"],
            case["n100"],
            case["n50"],
            case["miss"],
            case["max_combo"],
            case["legacy_total_score"]
        );
        let input = LegacyScoreInput {
            legacy_total_score: case["legacy_total_score"].as_i64().unwrap(),
            legacy_mods: case["legacy_mods"].as_u64().unwrap() as u32,
            n300: case["n300"].as_u64().unwrap() as u32,
            n100: case["n100"].as_u64().unwrap() as u32,
            n50: case["n50"].as_u64().unwrap() as u32,
            miss: case["miss"].as_u64().unwrap() as u32,
            max_combo: case["max_combo"].as_u64().unwrap() as u32,
        };
        let map_name = case["map"].as_str().unwrap();
        if !maps.contains_key(map_name) {
            let bytes = match map_name {
                "synthetic-circles" => synthetic_circles(),
                "synthetic-spinner" => synthetic_spinner(),
                "synthetic-slider" => synthetic_slider(),
                other => std::fs::read(root.join("reference/maps").join(other)).unwrap_or_else(|e| panic!("{other}: {e}")),
            };
            maps.insert(map_name.to_string(), bytes);
        }
        let got = standardised_from_legacy(&maps[map_name], &input);
        if let Some(error) = case.get("error") {
            match got {
                Err(_) => matched += 1,
                Ok(g) => bad.push(format!("{label}: lazer error {error}, ours {g:?}")),
            }
            continue;
        }
        match got {
            Err(e) => bad.push(format!("{label}: ours refused: {e}")),
            Ok(g) => {
                let want_without = case["total_score_without_mods"].as_i64().unwrap();
                let want_total = case["total_score"].as_i64().unwrap();
                let mut ok = true;
                if g.total_score_without_mods != want_without {
                    bad.push(format!("{label}: total_score_without_mods {} vs lazer {want_without}", g.total_score_without_mods));
                    ok = false;
                }
                if g.total_score != want_total {
                    bad.push(format!("{label}: total_score {} vs lazer {want_total}", g.total_score));
                    ok = false;
                }
                // Exact `f64` equality on the round-trip-parsed accuracy: no epsilon.
                let want_accuracy = case["accuracy"].as_f64().unwrap();
                if g.accuracy != want_accuracy {
                    bad.push(format!("{label}: accuracy {} vs lazer {want_accuracy}", g.accuracy));
                    ok = false;
                }
                if ok {
                    matched += 1;
                }
            }
        }
    }
    println!("legacy-score-convert: {matched}/{} cases matched exactly", cases.len());
    assert!(bad.is_empty(), "{} mismatches; first 25:\n{}", bad.len(), bad.iter().take(25).cloned().collect::<Vec<_>>().join("\n"));
}
