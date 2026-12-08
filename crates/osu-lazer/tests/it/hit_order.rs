//! The paint order of hit objects that share a start time, against lazer's own `Player` (oracle `ui-tree player --skin argon --step-ms 4`
//! on `reference/golden/ui/hit-order/ties.osu`, made by `check/capture_hit_order.sh`, two identical runs): three circles on one start time,
//! a stacked pair, and a slider with two circles on one start time. lazer: `HitObjectContainer.Compare` puts earlier objects last and,
//! on a tie, the object added later in front of the earlier one in the list's order (`CompareReverseChildID`), which `HitObjectOrder` copies.
//!
//! Same compare as `argon_playfield.rs`: the hit object subtrees (paths, order, geometry 0.5 px, colour and alpha 1/255, texture exact).
//! Skips (and says so) when the golden, `.assets/lazer` or python are missing.

use osu_lazer::argon::SkinKind;
use osu_lazer::playfield::capture::{assets, oracle_snaps, root, snapshot_json, Capture};
use std::path::{Path, PathBuf};
use std::process::Command;
use crate::common::python;

fn out_dir() -> PathBuf {
    let dir = std::env::temp_dir().join(format!("osu-lazer-hit-order-{}", std::process::id()));
    std::fs::create_dir_all(&dir).expect("temp dir");
    dir
}

fn run(py: &str, args: &[&Path]) -> Result<String, String> {
    let out = Command::new(py).arg("-I").args(args).output().expect("python runs");
    let text = String::from_utf8_lossy(&out.stdout).to_string() + &String::from_utf8_lossy(&out.stderr);
    if out.status.success() { Ok(text) } else { Err(text) }
}

#[test]
fn objects_on_one_start_time_are_painted_in_lazers_order() {
    let folder = root().join("reference/golden/ui/hit-order");
    let (dump, map, frames) = (folder.join("ties.json"), folder.join("ties.osu"), folder.join("ties.NM.autoplay.json"));
    let ok = dump.exists() && map.exists() && frames.exists() && assets().join("Fonts.Torus.Torus-Regular.bin").exists();
    let Some(py) = python().filter(|_| ok) else {
        skipped!("python, {} or the lazer assets are missing", dump.display());
        return;
    };
    let dir = out_dir();
    let subset = dir.join("golden-subset.json");
    run(py, &[&root().join("crates/osu-lazer/check/subset_objects.py"), &dump, &subset]).expect("subset of the golden");

    let frames_doc: serde_json::Value = serde_json::from_slice(&std::fs::read(&frames).unwrap()).unwrap();
    let frames = osu_judge::golden::parse_frames(&frames_doc).expect("autoplay frames").frames;
    let mut cap = Capture::from_parts("ties", &std::fs::read(&map).unwrap(), frames, 1920, 1080, SkinKind::Argon, "");
    let mut json = String::new();
    for (i, s) in oracle_snaps(&dump).iter().enumerate() {
        let lines = cap.advance_to(s.gameplay);
        json.push_str(&snapshot_json("ties", 1920, 1080, s, "", &lines, i == 0));
    }
    json.push_str("]}");
    let ours = dir.join("ours.json");
    std::fs::write(&ours, json).expect("write ours");

    match run(py, &[&root().join("tools/ui-compare/ui_compare.py"), Path::new("tree"), &subset, &ours]) {
        Ok(text) => {
            eprintln!("ties: {}", text.lines().last().unwrap_or(""));
            let _ = std::fs::remove_dir_all(dir);
        }
        Err(e) => panic!("ties: tree check against {} failed (ours kept in {}):\n{e}", dump.display(), dir.display()),
    }
}
