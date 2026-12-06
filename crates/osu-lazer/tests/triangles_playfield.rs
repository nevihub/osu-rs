//! The Triangles playfield against lazer's own `Player` (oracle `ui-tree player --skin triangles --step-ms 4`, goldens in
//! `reference/golden/ui/triangles-playfield`): our tree at each snapshot's gameplay time, reduced to the hit object subtrees, must match
//! the oracle's with `ui_compare.py tree` at its own tolerances (geometry 0.5 px at 1920 px, colour and alpha 1/255, text, texture and
//! paint order exact). The replay is lazer's autoplay (`reference/golden/<map>.NM.autoplay.json`). No GPU needed.
//!
//! Skips (and says so) when the goldens, `.assets/lazer`, the reference maps or python are missing.

use osu_lazer::argon::SkinKind;
use osu_lazer::playfield::capture::{assets, oracle_snaps, root, snapshot_json_skin, Capture};
use std::path::{Path, PathBuf};
use std::process::Command;

fn python() -> Option<&'static str> {
    ["python", "python3"].into_iter().find(|p| Command::new(p).arg("--version").output().is_ok_and(|o| o.status.success()))
}

fn out_dir(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("osu-lazer-triangles-playfield-{}-{name}", std::process::id()));
    std::fs::create_dir_all(&dir).expect("temp dir");
    dir
}

fn run(py: &str, args: &[&Path]) -> Result<String, String> {
    let out = Command::new(py).arg("-I").args(args).output().expect("python runs");
    let text = String::from_utf8_lossy(&out.stdout).to_string() + &String::from_utf8_lossy(&out.stderr);
    if out.status.success() { Ok(text) } else { Err(text) }
}

/// `map`: the reference map (and its autoplay golden); `golden`: the oracle dump's name in `triangles-playfield`.
fn check(map: &str, golden: &str) {
    check_in(map, "triangles-playfield", golden, true, false);
}

/// `check` for the dump `reference/golden/ui/<folder>/<golden>.json`; `tree`: the tree compare; `particles`: the particles of every
/// `TrianglesPiece` (`check/triangle_particles.py`: the oracle writes `triangle_particles` for each by reflection) to 1e-4.
fn check_in(map: &str, folder: &str, golden: &str, tree: bool, particles: bool) {
    let dump = root().join(format!("reference/golden/ui/{folder}/{golden}.json"));
    let ok = dump.exists() && assets().join("Fonts.Torus.Torus-Regular.bin").exists() && root().join(format!("reference/maps/{map}.osu")).exists() && root().join(format!("reference/golden/{map}.NM.autoplay.json")).exists();
    let Some(py) = python().filter(|_| ok) else {
        eprintln!("SKIPPED: python, {} or the lazer assets are missing", dump.display());
        return;
    };
    let dir = out_dir(golden);
    let subset = dir.join("golden-subset.json");
    run(py, &[&root().join("crates/osu-lazer/check/subset_objects.py"), &dump, &subset]).expect("subset of the golden");

    let snaps = oracle_snaps(&dump);
    let mut cap = Capture::with_skin(map, 1920, 1080, SkinKind::Triangles);
    let mut json = String::new();
    for (i, s) in snaps.iter().enumerate() {
        let lines = cap.advance_to(s.gameplay);
        json.push_str(&snapshot_json_skin("triangles", map, 1920, 1080, s, "", &lines, i == 0));
    }
    json.push_str("]}");
    let ours = dir.join("ours.json");
    std::fs::write(&ours, json).expect("write ours");

    if particles {
        match run(py, &[&root().join("crates/osu-lazer/check/triangle_particles.py"), &subset, &ours]) {
            Ok(text) => eprintln!("{map}: {}", text.lines().last().unwrap_or("")),
            Err(e) => panic!("{map}: particle check against {} failed (ours kept in {}):\n{e}", dump.display(), dir.display()),
        }
    }

    if !tree {
        let _ = std::fs::remove_dir_all(dir);
        return;
    }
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

/// The particles of the hit circles' and the spinner's `TrianglesPiece`s (scale, shade and place of each) match, which takes the
/// pooled drawables of lazer: a drawable that went back to its pool keeps its particles (`TrianglesPools`). The dump has the
/// particles in `reference/golden/ui/triangles-particles` (`ui-tree player --only-present --skin triangles`).
///
/// Not the tree compare: after the spinner is hit (t=45800) the oracle's `DrawableSpinnerTick`s keep `draw_colour` alpha 1 while their
/// parent fades (STRONG: `DrawableSpinnerTick.OnApply` sets `LifetimeStart = double.MaxValue`, so they are never alive and the fade's
/// invalidation does not reach their cached `DrawColourInfo`); they are not drawn, ours computes the real colour.
#[test]
fn triangle_particles_match_lazer() {
    check_in("spinner_heavy", "triangles-particles", "a", false, true);
}
