//! Play states that autoplay never shows: Ok, Meh and Miss judgement pieces, missed and late-hit circles, a dropped slider's ball and
//! follow circle, and the follow points between them, against lazer's own `Player` playing a perturbed replay (oracle
//! `ui-tree player --replay repeat_sliders.NM.mixed.frames.json --skin argon --step-ms 4`, golden `reference/golden/ui/play-states/mixed.json`,
//! made by `crates/osu-lazer/check/capture_play_states.sh`). Same compare as `argon_playfield.rs`: `ui_compare.py tree` at its own
//! tolerances (geometry 0.5 px at 1920 px, colour and alpha 1/255, text, texture and paint order exact).
//!
//! Skips (and says so) when the golden, `.assets/lazer`, the reference map or python are missing.

use osu_lazer::playfield::capture::{assets, oracle_snaps, root, snapshot_json, Capture};
use osu_lazer::argon::SkinKind;
use std::path::Path;
use crate::common::{out_dir, python, run};

/// Our tree at each snapshot of the golden, reduced to the hit object, follow point and judgement subtrees, against the golden's.
fn check(types: Option<&str>) {
    let map = "repeat_sliders";
    let dump = root().join("reference/golden/ui/play-states/mixed.json");
    let frames = root().join(format!("reference/golden/{map}.NM.mixed.frames.json"));
    let ok = dump.exists() && frames.exists() && assets().join("Fonts.Torus.Torus-Regular.bin").exists() && root().join(format!("reference/maps/{map}.osu")).exists();
    let Some(py) = python().filter(|_| ok) else {
        skipped!("python, {} or the lazer assets are missing", dump.display());
        return;
    };
    let dir = out_dir("play-states", types.unwrap_or("all"));
    let subset = dir.join("golden-subset.json");
    let mut cmd = py.command();
    cmd.arg("-I").arg(root().join("crates/osu-lazer/check/subset_objects.py")).arg(&dump).arg(&subset);
    if let Some(t) = types {
        cmd.env("OSU_LAZER_PF_ONLY", t);
    }
    let out = cmd.output().expect("python runs");
    assert!(out.status.success(), "subset of the golden: {}", String::from_utf8_lossy(&out.stderr));
    let frames_doc: serde_json::Value = serde_json::from_slice(&std::fs::read(&frames).expect("frames golden")).expect("frames json");
    let frames = osu_judge::golden::parse_frames(&frames_doc).expect("mixed frames").frames;
    let map_bytes = std::fs::read(root().join(format!("reference/maps/{map}.osu"))).expect("reference map");
    let snaps = oracle_snaps(&dump);
    let mut cap = Capture::from_parts(map, &map_bytes, frames, 1920, 1080, SkinKind::Argon, "");
    if let Some(t) = types {
        cap.only = Some(t.split(',').map(str::to_string).collect());
    }
    let mut json = String::new();
    // Include the Ok-hit slider head at 15116 ms. The input at 15115.333...
    // updates it, but only the preceding host draw at 15112 sets the saved radius.
    for s in &snaps {
        let lines = cap.advance_to(s.gameplay);
        json.push_str(&snapshot_json(map, 1920, 1080, s, "", &lines, json.is_empty()));
    }
    json.push_str("]}");
    let ours = dir.join("ours.json");
    std::fs::write(&ours, json).expect("write ours");

    match run(py, &[&root().join("tools/ui-compare/ui_compare.py"), Path::new("tree"), &subset, &ours]) {
        Ok(text) => {
            eprintln!("play-states {}: {}", types.unwrap_or("all"), text.lines().last().unwrap_or(""));
            let _ = std::fs::remove_dir_all(dir);
        }
        Err(e) => panic!("tree check against {} failed (ours kept in {}):\n{e}", dump.display(), dir.display()),
    }
}

#[test]
fn judgement_pieces_ok_meh_miss_match_lazer() {
    check(Some("JudgementContainer"));
}

#[test]
fn follow_points_match_lazer_in_a_missed_play() {
    check(Some("FollowPointRenderer"));
}

#[test]
fn missed_and_late_hit_objects_with_ball_and_follow_circle_match_lazer() {
    check(Some("DrawableHitCircle,DrawableSlider"));
}

#[test]
fn the_whole_mixed_play_matches_lazer() {
    check(None);
}
