//! Native Classic captures from `tools/lazer-oracle/capture_classic_pixels.py`.
//! Lazer hides the replay controls, HUD and background. Compare the entire
//! 1920x1080 playfield, plus each slider and the cursor, with the standard
//! 2/255 mean and 8/255 edge-tolerant maximum. Regenerate after GPU or driver changes.
//!
//! Skips (and says so) when the goldens, `.assets/lazer`, `.assets/lazer-classic`, the reference maps, python or a GPU adapter are missing.

use crate::common::python_and_files;
use osu_lazer::argon::SkinKind;
use osu_lazer::playfield::capture::{assets, oracle_snaps, root, Capture, PlaySettings};
use osu_render::{RenderConfig, Renderer, Scene};
use osu_ui::{EmitOptions, Emitter};

fn check(map: &str, golden: &str, user_skin: Option<&str>) {
    let dir = root().join("reference/golden/ui").join(format!("legacy-native-{}", std::env::consts::OS));
    let dump = dir.join(format!("{golden}.json"));
    let mut needed = vec![
        dump.clone(),
        assets().join("Fonts.Torus.Torus-Regular.bin"),
        root().join(".assets/lazer-classic/hitcircle@2x.png"),
        root().join(format!("reference/maps/{map}.osu")),
        root().join(format!("reference/golden/{map}.NM.autoplay.json")),
    ];
    if let Some(n) = user_skin {
        needed.push(root().join(format!(".assets/test-skins/{n}/skin.ini")));
    }
    let Some(py) = python_and_files(&needed) else {
        return;
    };
    if !py.command().args(["-I", "-c", "import numpy, PIL.Image"]).output().is_ok_and(|r| r.status.success()) {
        skipped!("Classic pixel checks need Python with numpy and Pillow");
        return;
    }
    let cfg = RenderConfig { background: [0.0, 0.0, 0.0, 1.0], ..Default::default() };
    let _one_at_a_time = crate::pixel_lock();
    let Ok(mut renderer) = pollster::block_on(Renderer::new_offscreen(1920, 1080, cfg)) else {
        skipped!("no usable GPU adapter");
        return;
    };
    let dir = std::env::temp_dir().join(format!("osu-lazer-legacy-pixels-{}-{golden}", std::process::id()));
    std::fs::create_dir_all(&dir).expect("temp dir");
    osu_lazer::playfield::capture::set_user_skin_dir(user_skin.map(|n| root().join(format!(".assets/test-skins/{n}"))));
    let mut cfg = PlaySettings { particle_quads: true, ..Default::default() };
    if !cfg!(windows) {
        cfg.platform_offset = 0.0;
    }
    let mut cap = Capture::with_settings(map, 1920, 1080, SkinKind::Legacy, "", &cfg);
    osu_lazer::playfield::capture::set_user_skin_dir(None);
    let (mut scene, mut emitter) = (Scene::new(), Emitter::new());
    let keep = std::env::var_os("OSU_LAZER_KEEP").is_some();
    let mut json = String::new();
    for snap in oracle_snaps(&dump) {
        let lines = cap.advance_to(snap.gameplay);
        assert!((cap.playfield.time() - snap.gameplay).abs() < 0.001, "{golden} replay clock missed {} ms", snap.gameplay);
        if keep {
            let part = osu_lazer::playfield::capture::snapshot_json_skin("classic", map, 1920, 1080, &snap, "", &lines, json.is_empty());
            json.push_str(&part);
        }
        scene.clear();
        emitter.shaders = cap.shaders.clone();
        emitter.emit(&cap.tree, &mut scene, EmitOptions { strict: true });
        renderer.render(&scene).expect("render");
        renderer.read_pixels().expect("read pixels").save(dir.join(format!("{map}.t{}.png", snap.time))).expect("save png");
    }
    let script = root().join("crates/osu-lazer/check/playfield_pixels.py");
    if keep {
        json.push_str("]}");
        std::fs::write(dir.join("ours.json"), json).expect("save tree");
    }
    let mut cmd = py.command();
    cmd.arg("-I").arg(&script).arg(&dump).arg(&dir).arg(map);
    if keep {
        cmd.arg("-v");
    }
    let out = cmd.output().expect("python runs");
    let text = String::from_utf8_lossy(&out.stdout).to_string() + &String::from_utf8_lossy(&out.stderr);
    if out.status.success() {
        eprintln!("{golden}: {}", text.lines().last().unwrap_or(""));
        if keep {
            eprintln!("{text}\nkept in {}", dir.display());
        } else {
            let _ = std::fs::remove_dir_all(&dir);
        }
    } else {
        panic!("{golden}: pixel check against {} failed (ours kept in {}):\n{text}", dump.display(), dir.display());
    }
}

/// Linear sliders with the ball and follow circle, circles, approach circles and combo numbers.
#[test]
fn legacy_linear_pixels_match_lazer() {
    check("linear", "linear", None);
}

/// Repeat sliders: reverse arrows, the follow circle's pulses.
#[test]
fn legacy_repeat_pixels_match_lazer() {
    check("repeat_sliders", "repeat", None);
}

/// A catmull slider with a tick.
#[test]
fn legacy_ticks_pixels_match_lazer() {
    check("catmull", "ticks", None);
}

/// The old-style spinner (`LegacyOldStyleSpinner`).
#[test]
fn legacy_spinner_pixels_match_lazer() {
    check("spinner_heavy", "spinner", None);
}

/// Kiai flashes and cursor stars share the same capture with the star fountains off.
/// Includes the eight frames from 58816 to 59556 ms that cover both tracked sliders.
#[test]
fn legacy_kiai_stars_and_flash_match_lazer() {
    check("linear", "kiai", None);
}

/// A user skin without `sliderb*` and `sliderfollowcircle` (`check/make_test_skins.py`, oracle `--skin-folder`): `SkinManager` takes the
/// ball and the follow circle from the classic skin behind it, so the picture is the classic skin's own.
#[test]
fn legacy_missing_slider_pieces_fall_back_like_lazer() {
    check("linear", "nopieces", Some("no-slider-pieces"));
}

/// A user skin with `spinner-background` (old style spinner: `LegacyOldStyleSpinner`, whose metre blinks with `RNG.NextBool`). 16
/// snapshots over the spin (`legacy-user-skin-a/oldspin`, two identical oracle runs). The blink draws from the shared framework `RNG`, so the
/// stream index when the spinner starts has to be lazer's: the oracle's `ORACLE_RNG_LOG` run of this capture lists every draw (10 from the
/// smoke segments at load, the cursor's break particles, 4 from the skip overlay's triangles, 28800 from 192 judgement bursts), all ported
/// now; the spinner's first draw is number 29062 in both, and every later draw lands on the same pass time.
#[test]
fn legacy_old_style_spinner_matches_lazer() {
    check("spinner_heavy", "oldspin", Some("old-spinner"));
}
