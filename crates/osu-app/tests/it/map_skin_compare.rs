//! A map's own skin over the user's skin, against lazer's own `ui-tree player` dump of the same play with the map imported as a set.
//!
//! The map folder is `crates/osu-app/tests/data/mapskin` (`linear.osu` and pictures: `hitcircle`, `hitcircleoverlay`, `approachcircle` of 128 px
//! and the combo font `default-0..9`). Golden: `reference/golden/mapskin/linear.{argon,classic}.json`, each made twice with
//! identical output (the oracle's `--set-folder` imports the folder as an `.osz` into the run's scratch realm; its `LegacyBeatmapSkin` then
//! serves the pictures through `BeatmapSkinProvidingContainer`):
//!
//! ```text
//! export DOTNET_ROOT=<repo>/.tools/dotnet
//! tools/lazer-oracle/bin/lazer-oracle.exe ui-tree player --map crates/osu-app/tests/data/mapskin/linear.osu \
//!   --set-folder crates/osu-app/tests/data/mapskin --only-present --skin argon --mods CL \
//!   --replay <ABSOLUTE path of>/reference/golden/linear.CL.mixed.frames.json --times 1000,6200,6352,11500 \
//!   -o reference/golden/mapskin/linear.argon.json      (and --skin classic)
//! ```
//!
//! With `--skin argon` lazer inserts its classic skin behind the map's pictures (the map has a combo font), so the HUD is the legacy one and
//! the circles are the map's pictures: ours is `osu-app --fixture --osu-set-dir`. Compared: every piece drawn with one of the map's 128 px
//! pictures (the oracle's texture has no name for a map's file, so its size picks them) against ours by quad, per snapshot; and the oracle's
//! node classes (legacy HUD pieces) for the Argon case. Needs a GPU adapter and `.assets/lazer-classic`; a test without them fails
//! (`OSU_RS_ALLOW_SKIP=1` skips).

use crate::common::root;
use serde_json::Value;
use std::path::PathBuf;
use std::process::Command;

fn missing(what: &str) -> bool {
    assert!(std::env::var_os("OSU_RS_ALLOW_SKIP").is_some(), "{what}; set OSU_RS_ALLOW_SKIP=1 to skip");
    eprintln!("SKIPPED: {what}");
    true
}

fn data() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/data/mapskin")
}

fn alpha_of(n: &Value) -> f64 {
    let dc = &n["draw_colour"];
    let c = if dc.is_object() { &dc["tl"] } else { dc };
    c.get(3).and_then(Value::as_f64).or_else(|| n["alpha"].as_f64()).unwrap_or(1.0)
}

/// The quads of the oracle's pieces drawn with the map's 128 px pictures in one snapshot (alive, present, not transparent).
fn oracle_quads(snap: &Value) -> Vec<[f64; 8]> {
    let mut stack: Vec<(i64, bool)> = Vec::new();
    let mut out = Vec::new();
    for n in snap["nodes"].as_array().unwrap() {
        let d = n["depth"].as_i64().unwrap_or(0);
        while stack.last().is_some_and(|(sd, _)| *sd >= d) {
            stack.pop();
        }
        stack.push((d, n["alive"].as_bool() == Some(false)));
        if n["present"].as_bool() != Some(true) || n.get("quad").is_none() || stack.iter().any(|(_, dead)| *dead) {
            continue;
        }
        let t = &n["texture"];
        if t["width"] == 128 && t["height"] == 128 && t["scale_adjust"] == 1 && alpha_of(n) > 0.0 {
            let q: Vec<f64> = n["quad"].as_array().unwrap().iter().map(|x| x.as_f64().unwrap()).collect();
            out.push(q.try_into().unwrap());
        }
    }
    out
}

fn compare(skin: &str) -> Option<()> {
    let golden = root().join(format!("reference/golden/mapskin/linear.{skin}.json"));
    let frames = root().join("reference/golden/linear.CL.mixed.frames.json");
    for f in [&golden, &frames] {
        if !f.exists() && missing(&format!("{} is missing", f.display())) {
            return None;
        }
    }
    let oracle: Value = serde_json::from_str(&std::fs::read_to_string(&golden).unwrap()).unwrap();
    let snaps: Vec<&Value> = oracle["snapshots"].as_array().unwrap().iter().filter(|s| s["time"].as_f64() != Some(1000.0)).collect();
    let times: Vec<String> = snaps.iter().map(|s| format!("{:.4}", s["gameplay_time"].as_f64().unwrap())).collect();
    let out = tempfile::tempdir().unwrap();
    let map = data().join("linear.osu");
    let ours = Command::new(env!("CARGO_BIN_EXE_osu-app"))
        .current_dir(root())
        .args(["--mute", "--osu", map.to_str().unwrap(), "--osu-set-dir", data().to_str().unwrap(), "--skin", skin, "--size", "1920x1080"])
        .args(["--fixture", out.path().to_str().unwrap(), "--fixture-name", "ours", "--mods", "CL", "--replay", frames.to_str().unwrap(), "--times", &times.join(",")])
        .output()
        .expect("run osu-app");
    if !ours.status.success() {
        let text = format!("{}{}", String::from_utf8_lossy(&ours.stdout), String::from_utf8_lossy(&ours.stderr));
        if missing(&format!("osu-app --fixture failed (no GPU adapter, or no .assets/lazer-classic?):\n{}", text.lines().last().unwrap_or(""))) {
            return None;
        }
    }
    let mine: Value = serde_json::from_str(&std::fs::read_to_string(out.path().join("ours.json")).unwrap()).unwrap();
    let mine = mine["snapshots"].as_array().unwrap();
    for (snap, t) in snaps.iter().zip(&times) {
        let want = oracle_quads(snap);
        let ours = mine.iter().find(|m| format!("{:.4}", m["gameplay_time"].as_f64().unwrap()) == *t).expect("our snapshot at the oracle's time");
        let mut rest: Vec<[f64; 8]> = ours["objects"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|o| matches!(o["layer"].as_str(), Some("circle" | "overlay" | "approach")) && o["colour"][3].as_f64().unwrap_or(0.0) > 0.0)
            .map(|o| o["quad"].as_array().unwrap().iter().map(|x| x.as_f64().unwrap()).collect::<Vec<_>>().try_into().unwrap())
            .collect();
        assert!(want.len() >= 5, "{skin} at {t}: the oracle draws {} of the map's pictures", want.len());
        for q in &want {
            let at = rest.iter().position(|r| r.iter().zip(q).all(|(a, b)| (a - b).abs() < 0.1));
            match at {
                Some(i) => {
                    rest.remove(i);
                }
                None => panic!("{skin} at {t}: lazer draws a map picture at {q:?} that we do not"),
            }
        }
        assert!(rest.is_empty(), "{skin} at {t}: we draw {} map pictures lazer does not: {rest:?}", rest.len());
    }
    // the node classes of the oracle's HUD
    let classes = |class: &str| snaps.iter().any(|s| s["nodes"].as_array().unwrap().iter().any(|n| n["type"] == class));
    assert!(classes("LegacyScoreCounter"), "{skin}: lazer's HUD is the legacy one (classic behind the map's pictures)");
    Some(())
}

/// lazer: `BeatmapSkinProvidingContainer` with the Argon skin selected and a map that has a combo font: the classic skin is inserted behind
/// the map's pictures, so the play is classic with the map's pictures over it. PROVEN by the golden.
#[test]
fn a_map_skin_over_argon_draws_as_lazer_does() {
    compare("argon");
}

/// The map's pictures before a file skin (lazer's classic skin as the user's).
#[test]
fn a_map_skin_over_a_file_skin_draws_as_lazer_does() {
    compare("classic");
}
