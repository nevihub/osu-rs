//! The Hidden and Traceable mods on the Argon playfield against lazer's own `Player` (oracle `ui-tree player --mods HD|TC`, goldens in
//! `reference/golden/ui/mods-hd` and `mods-tc`): our tree at each snapshot's gameplay time, reduced to the hit object subtrees, must match
//! the oracle's (every node, its alpha, colour, scale and paint order). Skips (and says so) when the goldens, `.assets/lazer`, the reference
//! maps or python are missing.

use osu_lazer::playfield::capture::{assets, oracle_snaps, root, snapshot_json, Capture};
use std::path::{Path, PathBuf};
use std::process::Command;

fn python() -> Option<&'static str> {
    ["python", "python3"].into_iter().find(|p| Command::new(p).arg("--version").output().is_ok_and(|o| o.status.success()))
}

fn out_dir(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("osu-lazer-argon-playfield-{}-{name}", std::process::id()));
    std::fs::create_dir_all(&dir).expect("temp dir");
    dir
}

fn run(py: &str, args: &[&Path]) -> Result<String, String> {
    let out = Command::new(py).arg("-I").args(args).output().expect("python runs");
    let text = String::from_utf8_lossy(&out.stdout).to_string() + &String::from_utf8_lossy(&out.stderr);
    if out.status.success() { Ok(text) } else { Err(text) }
}


/// `mods`: the mod codes; `golden`: the oracle dump's folder under `reference/golden/ui`.
fn check(map: &str, golden: &str, mods: &str) {
    let dump = root().join(format!("reference/golden/ui/{golden}/{map}.json"));
    let ok = dump.exists() && assets().join("Fonts.Torus.Torus-Regular.bin").exists() && root().join(format!("reference/maps/{map}.osu")).exists() && root().join(format!("reference/golden/{map}.NM.autoplay.json")).exists();
    let Some(py) = python().filter(|_| ok) else {
        eprintln!("SKIPPED: python, {} or the lazer assets are missing", dump.display());
        return;
    };
    let dir = out_dir(golden);
    let subset = dir.join("golden-subset.json");
    run(py, &[&root().join("crates/osu-lazer/check/subset_objects.py"), &dump, &subset]).expect("subset of the golden");

    let snaps = oracle_snaps(&dump);
    let mut cap = Capture::with_mods(map, 1920, 1080, osu_lazer::argon::SkinKind::Argon, mods);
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
            eprintln!("{map} {mods}: {}", text.lines().last().unwrap_or(""));
            let _ = std::fs::remove_dir_all(dir);
        }
        Err(e) => panic!("{map} {mods}: tree check against {} failed (ours kept in {}):
{e}", dump.display(), dir.display()),
    }
}

/// The Flashlight over a break (oracle `ui-tree player --mods FL --pixels --playfield-only` on `spinner_heavy.osu`, whose break runs 81632 to
/// 96968 ms; golden `reference/golden/ui/mods-fl-break`, two fresh runs gave identical files). `Player.IsBreakTime` makes the light 2.5 times as
/// big, and leaving the break shrinks it again `BREAK_FADE_DURATION` after the break period ended (`ModFlashlight.Flashlight`).
///
/// lazer draws its `BreakOverlay` (arrows, progress text) under the light, which the playfield does not port, so a frame inside the break
/// cannot be compared as a picture; there the light's size is checked against the numbers (`GetSize`: 125 * 2.5 = 312.5 after the 800 ms
/// grow animation). After the break, 97456 ms (488 ms into the shrink) and later, the frames hold only the playfield: the mean absolute
/// difference over the frame is 0.57/255 against 1.7 to 1.9/255 for a light that ignores the break (measured; the same 0.58 as a settled
/// light), so the limit below sits between the two.
#[test]
fn flashlight_in_a_break_matches_lazer() {
    use osu_render::{RenderConfig, Renderer, Scene};
    use osu_ui::{EmitOptions, Emitter};
    let dump = root().join("reference/golden/ui/mods-fl-break/spinner_heavy.json");
    let ready = dump.exists() && assets().join("Fonts.Torus.Torus-Regular.bin").exists() && root().join("reference/maps/spinner_heavy.osu").exists() && root().join("reference/golden/spinner_heavy.NM.autoplay.json").exists();
    if !ready {
        eprintln!("SKIPPED: {} or the lazer assets are missing", dump.display());
        return;
    }
    let cfg = RenderConfig { background: [0.0, 0.0, 0.0, 1.0], ..Default::default() };
    let Ok(mut renderer) = pollster::block_on(Renderer::new_offscreen(1920, 1080, cfg)) else {
        eprintln!("SKIPPED: no usable GPU adapter");
        return;
    };
    let mut cap = Capture::with_mods("spinner_heavy", 1920, 1080, osu_lazer::argon::SkinKind::Argon, "FL");
    let (mut scene, mut emitter) = (Scene::new(), Emitter::new());
    let mut checked = 0;
    for s in oracle_snaps(&dump) {
        cap.advance_to(s.gameplay);
        let size = cap.flashlight.as_ref().expect("the light").size();
        // lazer: the light grows when the break starts and is full size 800 ms later; it shrinks from `end - 325 + 325`
        let expected_full = (82_432.0..96_968.0).contains(&s.gameplay);
        if expected_full {
            assert_eq!(size, 312.5, "gameplay {}: in the break", s.gameplay);
        }
        if s.gameplay < 81_632.0 || s.gameplay > 97_768.0 {
            assert!(size <= 125.0 + 1e-3, "gameplay {}: out of the break, {size}", s.gameplay);
        }
        if s.gameplay < 97_100.0 {
            continue;
        }
        scene.clear();
        emitter.shaders = cap.shaders.clone();
        emitter.emit(&cap.tree, &mut scene, EmitOptions { strict: true });
        renderer.render(&scene).expect("render");
        let ours = renderer.read_pixels().expect("read pixels");
        let theirs = image::open(dump.with_file_name(format!("spinner_heavy.t{}.png", s.time))).expect("golden png").to_rgba8();
        assert_eq!(ours.dimensions(), theirs.dimensions());
        let sum: u64 = ours.pixels().zip(theirs.pixels()).map(|(a, b)| (0..3).map(|c| u64::from(a[c].abs_diff(b[c]))).sum::<u64>()).sum();
        let mean = sum as f64 / (ours.width() as f64 * ours.height() as f64 * 3.0);
        eprintln!("spinner_heavy FL gameplay {}: mean difference {mean:.3}/255 (light {size})", s.gameplay);
        assert!(mean < 1.0, "gameplay {}: the picture differs from lazer's by {mean:.3}/255", s.gameplay);
        checked += 1;
    }
    assert_eq!(checked, 3, "the snapshots after the break");
}

#[test]
fn hidden_matches_lazer() {
    check("linear", "mods-hd", "HD");
}

#[test]
fn traceable_matches_lazer() {
    check("linear", "mods-tc", "TC");
}
