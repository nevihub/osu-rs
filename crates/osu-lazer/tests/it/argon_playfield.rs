//! The Argon playfield against lazer's own `Player` (oracle `ui-tree player --skin argon --step-ms 4`, goldens in
//! `reference/golden/ui/argon-playfield`): our tree at each snapshot's gameplay time, reduced to the hit object subtrees, must match
//! the oracle's with `ui_compare.py tree` at its own tolerances (geometry 0.5 px at 1920 px, colour and alpha 1/255, text, texture and
//! paint order exact). The replay is lazer's autoplay (`reference/golden/<map>.NM.autoplay.json`). No GPU needed.
//!
//! Skips (and says so) when the goldens, `.assets/lazer`, the reference maps or python are missing.

use osu_lazer::playfield::capture::{assets, oracle_snaps, root, snapshot_json, Capture};
use std::path::Path;
use crate::common::{out_dir, python, run};

/// `map`: the reference map (and its autoplay golden); `golden`: the oracle dump's name in `argon-playfield`.
fn check(map: &str, golden: &str) {
    let dump = root().join(format!("reference/golden/ui/argon-playfield/{golden}.json"));
    let ok = dump.exists() && assets().join("Fonts.Torus.Torus-Regular.bin").exists() && root().join(format!("reference/maps/{map}.osu")).exists() && root().join(format!("reference/golden/{map}.NM.autoplay.json")).exists();
    let Some(py) = python().filter(|_| ok) else {
        skipped!("python, {} or the lazer assets are missing", dump.display());
        return;
    };
    let dir = out_dir("argon-playfield", golden);
    let subset = dir.join("golden-subset.json");
    run(py, &[&root().join("crates/osu-lazer/check/subset_objects.py"), &dump, &subset]).expect("subset of the golden");

    let snaps = oracle_snaps(&dump);
    let mut cap = Capture::new(map, 1920, 1080);
    let mut json = String::new();
    for (i, s) in snaps.iter().enumerate() {
        let lines = cap.advance_to(s.gameplay);
        json.push_str(&snapshot_json(map, 1920, 1080, s, "", &lines, i == 0));
    }
    json.push_str("]}");
    let ours = dir.join("ours.json");
    std::fs::write(&ours, json).expect("write ours");

    let result = run(py, &[&root().join("tools/ui-compare/ui_compare.py"), Path::new("tree"), &subset, &ours]);
    match result {
        Ok(text) => {
            eprintln!("{map}: {}", text.lines().last().unwrap_or(""));
            let _ = std::fs::remove_dir_all(dir);
        }
        Err(e) => panic!("{map}: tree check against {} failed (ours kept in {}):\n{e}", dump.display(), dir.display()),
    }
}

#[test]
fn linear_matches_lazer() {
    check("linear", "linear");
}

#[test]
fn repeat_sliders_match_lazer() {
    check("repeat_sliders", "repeat");
}

#[test]
fn spinner_matches_lazer() {
    check("spinner_heavy", "spinner");
}
