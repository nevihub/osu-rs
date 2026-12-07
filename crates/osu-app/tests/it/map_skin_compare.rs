//! A map's own skin over the user's skin, against lazer's own `ui-tree player` dump of the same play with the map imported as a set.
//!
//! The map folder is `reference/test-sets/mapskin` (`linear.osu` and pictures: `hitcircle`, `hitcircleoverlay`, `approachcircle` of 128 px
//! and the combo font `default-0..9`). Golden: `reference/golden/mapskin/linear.{argon,classic}.json`, each made twice with
//! identical output (the oracle's `--set-folder` imports the folder as an `.osz` into the run's scratch realm; its `LegacyBeatmapSkin` then
//! serves the pictures through `BeatmapSkinProvidingContainer`):
//!
//! ```text
//! export DOTNET_ROOT=<repo>/.tools/dotnet
//! tools/lazer-oracle/bin/lazer-oracle.exe ui-tree player --map reference/test-sets/mapskin/linear.osu \
//!   --set-folder reference/test-sets/mapskin --only-present --skin argon --mods CL \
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
use std::process::Command;

fn missing(what: &str) -> bool {
    assert!(std::env::var_os("OSU_RS_ALLOW_SKIP").is_some(), "{what}; set OSU_RS_ALLOW_SKIP=1 to skip");
    eprintln!("SKIPPED: {what}");
    true
}

/// Which map folder, golden and our layers one comparison covers.
struct Case {
    dir: &'static str,
    /// The golden under `reference/golden/`.
    golden: String,
    /// The layers of ours that draw the map's pictures (`circle`, `overlay`, `approach`).
    layers: &'static [&'static str],
    /// The fewest map pictures the oracle shows per snapshot.
    at_least: usize,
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
    let case = Case { dir: "mapskin", golden: format!("mapskin/linear.{skin}.json"), layers: &["circle", "overlay", "approach"], at_least: 5 };
    compare_case(skin, &case)
}

fn compare_case(skin: &str, case: &Case) -> Option<()> {
    let golden = root().join(format!("reference/golden/{}", case.golden));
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
    let dir = root().join("reference/test-sets").join(case.dir);
    let map = dir.join("linear.osu");
    let ours = Command::new(env!("CARGO_BIN_EXE_osu-app"))
        .current_dir(root())
        .args(["--mute", "--osu", map.to_str().unwrap(), "--osu-set-dir", dir.to_str().unwrap(), "--skin", skin, "--size", "1920x1080"])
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
            .filter(|o| o["layer"].as_str().is_some_and(|l| case.layers.contains(&l)) && o["colour"][3].as_f64().unwrap_or(0.0) > 0.0)
            .map(|o| o["quad"].as_array().unwrap().iter().map(|x| x.as_f64().unwrap()).collect::<Vec<_>>().try_into().unwrap())
            .collect();
        assert!(want.len() >= case.at_least, "{skin} at {t}: the oracle draws {} of the map's pictures", want.len());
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

/// lazer: `OsuLegacySkinTransformer.IsProvidingLegacyResources` is true for a map with `hitcircle.png` alone (no combo font), so the map's
/// skin container holds the classic skin behind it over Argon or Triangles: the HUD is the legacy one and the map's picture is the circle.
/// Folder `reference/test-sets/mapskin-partial` (generated `hitcircle.png`, 128 px), golden `reference/golden/mapskin-partial/linear.{argon,triangles}.json`.
/// PROVEN by the golden (two oracle runs identical).
#[test]
fn a_map_with_only_a_hitcircle_plays_classic_over_argon_and_triangles() {
    for skin in ["argon", "triangles"] {
        let case = Case { dir: "mapskin-partial", golden: format!("mapskin-partial/linear.{skin}.json"), layers: &["circle"], at_least: 3 };
        compare_case(skin, &case);
    }
}

/// The approach circles' colours of the oracle's snapshots (`DefaultApproachCircle`, present).
fn oracle_approach_colours(golden: &str) -> Vec<[f32; 3]> {
    let v: Value = serde_json::from_str(&std::fs::read_to_string(root().join("reference/golden/mapskin-partial").join(golden)).unwrap()).unwrap();
    let mut out: Vec<[f32; 3]> = Vec::new();
    for s in v["snapshots"].as_array().unwrap() {
        for n in s["nodes"].as_array().unwrap() {
            if n["type"] == "DefaultApproachCircle" && n["present"].as_bool() == Some(true) {
                let c: Vec<f32> = n["colour"].as_array().unwrap().iter().map(|x| x.as_f64().unwrap() as f32).collect();
                if !out.iter().any(|o| o.iter().zip(&c).all(|(a, b)| (a - b).abs() < 1e-5)) {
                    out.push([c[0], c[1], c[2]]);
                }
            }
        }
    }
    out
}

fn set_files(dir: &std::path::Path) -> (Vec<String>, impl Fn(&str) -> Option<Vec<u8>> + '_) {
    let names = std::fs::read_dir(dir).unwrap().map(|e| e.unwrap().file_name().to_string_lossy().into_owned()).collect();
    (names, move |n: &str| std::fs::read(dir.join(n)).ok())
}

fn argon_with(colours: Option<Vec<osu_ui::Color4>>, map: &[[u8; 3]], use_map: bool) -> osu_lazer::argon::ArgonSkin {
    let tex = osu_ui::Texture::from_rgba("t", "t", vec![255; 4], 1, 1, 1.0).expect("texture");
    let mut s = osu_lazer::argon::ArgonSkin::new(tex);
    if let Some(c) = colours {
        s.combo_colours = c;
    }
    s.use_map_colours = use_map;
    s.map_combo_colours = map.iter().map(|c| osu_lazer::argon::colour::color4_bytes(c[0], c[1], c[2], 255)).collect();
    s
}

fn accents(s: &osu_lazer::argon::ArgonSkin) -> Vec<[f32; 3]> {
    (0..8).map(|i| s.accent(i, i)).map(|c| [c.r, c.g, c.b]).collect()
}

fn all_in(oracle: &[[f32; 3]], ours: &[[f32; 3]]) -> bool {
    !oracle.is_empty() && oracle.iter().all(|o| ours.iter().any(|a| a.iter().zip(o).all(|(x, y)| (x - y).abs() < 1e-3)))
}

/// lazer: with `BeatmapSkins` off and `BeatmapColours` on, a built-in skin plays with its own pictures, but the map's skin and the classic skin
/// behind it (the map has `hitcircle.png`) answer the colours: the map's `[Colours]` first, lazer's classic combo colours when it has none.
/// Golden `reference/golden/mapskin-partial/{linear.argon-colours-only,nocolours.argon-colours-only,nocolours.argon-both-off}.json`: the
/// colours of the oracle's approach circles. PROVEN (two oracle runs identical).
#[test]
fn colours_only_over_argon_answer_from_the_map_then_classic() {
    if osu_app::legacy::classic_dir().is_none() && missing("lazer's classic skin (.assets/lazer-classic) is missing") {
        return;
    }
    let dir = root().join("reference/test-sets/mapskin-partial");
    let (names, read) = set_files(&dir);
    let map_colours = [[200u8, 30, 30], [30, 200, 30], [30, 30, 200], [200, 200, 30]];
    // the map with [Colours]: its colours answer by ComboIndexWithOffsets
    let osu = std::fs::read(dir.join("linear.osu")).unwrap();
    let m = osu_app::legacy::beatmap::for_play_with(Some("argon"), &osu, &names, &read, false, true).expect("colours-only map skin");
    assert!(m.pictures() == 0 && !m.classic && m.classic_colours, "no picture of the map is served, the user's skin stays built in");
    let with_map = argon_with(m.classic_combo_colours(), &map_colours, true);
    assert!(all_in(&oracle_approach_colours("linear.argon-colours-only.json"), &accents(&with_map)), "the map's own colours");
    // the map without [Colours]: the classic skin's combo colours, not Argon's
    let osu = std::fs::read(dir.join("nocolours.osu")).unwrap();
    let m = osu_app::legacy::beatmap::for_play_with(Some("argon"), &osu, &names, &read, false, true).expect("colours-only map skin");
    let classic = argon_with(m.classic_combo_colours(), &[], true);
    let want = oracle_approach_colours("nocolours.argon-colours-only.json");
    assert!(all_in(&want, &accents(&classic)), "lazer's classic combo colours: oracle {want:?}, ours {:?}", accents(&classic));
    assert!(!all_in(&want, &accents(&argon_with(None, &[], true))), "they are not Argon's");
    // both settings off: no map skin, Argon's own colours
    assert!(osu_app::legacy::beatmap::for_play_with(Some("argon"), &osu, &names, &read, false, false).is_none());
    let off = oracle_approach_colours("nocolours.argon-both-off.json");
    assert!(all_in(&off, &accents(&argon_with(None, &[], false))), "Argon's own colours: {off:?}");
}
