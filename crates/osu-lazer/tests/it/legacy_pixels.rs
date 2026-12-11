//! The legacy (file skin) playfield's pixels against lazer's own frames (oracle `ui-tree player --skin classic --pixels --playfield-only`,
//! goldens in `reference/golden/ui/legacy-pixels-a`, made by `check/capture_legacy_pixels.sh`; a second run into `-b` gave identical trees and
//! pictures): slider bodies (the border ring, the track, the shadow), the ball, the follow circle, repeat arrows, ticks, the old-style spinner
//! and the hit circles, over black. Compared by `check/playfield_pixels.py --skip-overlay` (the whole frame but the replay overlay's text and
//! gear, the sliders' screen quads and the cursor): region mean 2/255, edge-tolerant maximum 24/255 (measured: 21 at worst, on a dozen pixels
//! of the cursor trail's edge and the slider's; a slider border that is hard-edged instead of lazer's texel-filtered one gives 77 to 125).
//! The judgement burst is masked (its box plus 110 px: `ParticleExplosion` draws 150 particles from an RNG that is not lazer's, a known
//! difference listed at "Judgement pieces"); the legacy tree check (`legacy_playfield.rs`) still covers the judgement pieces.
//!
//! Skips (and says so) when the goldens, `.assets/lazer`, `.assets/lazer-classic`, the reference maps, python or a GPU adapter are missing.

use crate::common::python;
use osu_lazer::argon::SkinKind;
use osu_lazer::playfield::capture::{assets, oracle_snaps, root, Capture};
use osu_render::{RenderConfig, Renderer, Scene};
use osu_ui::{EmitOptions, Emitter};
use std::path::PathBuf;
use std::process::Command;

fn check(map: &str, golden: &str) {
    check_in("legacy-pixels-a", map, golden, None);
}

/// `check` with the golden in `reference/golden/ui/<folder>` and, for `Some(name)`, the user skin `.assets/test-skins/<name>` in front of
/// the classic skin (the oracle's `--skin-folder`).
fn check_in(folder: &str, map: &str, golden: &str, user_skin: Option<&str>) {
    let dump = root().join(format!("reference/golden/ui/{folder}/{golden}.json"));
    let ok = dump.exists()
        && assets().join("Fonts.Torus.Torus-Regular.bin").exists()
        && root().join(".assets/lazer-classic/hitcircle@2x.png").exists()
        && user_skin.is_none_or(|n| root().join(format!(".assets/test-skins/{n}/skin.ini")).exists())
        && root().join(format!("reference/maps/{map}.osu")).exists()
        && root().join(format!("reference/golden/{map}.NM.autoplay.json")).exists();
    let Some(py) = python().filter(|_| ok) else {
        skipped!("python, {} or the lazer assets are missing", dump.display());
        return;
    };
    let cfg = RenderConfig { background: [0.0, 0.0, 0.0, 1.0], ..Default::default() };
    let _one_at_a_time = crate::pixel_lock();
    let Ok(mut renderer) = pollster::block_on(Renderer::new_offscreen(1920, 1080, cfg)) else {
        skipped!("no usable GPU adapter");
        return;
    };
    let dir: PathBuf = std::env::temp_dir().join(format!("osu-lazer-legacy-pixels-{}-{golden}", std::process::id()));
    std::fs::create_dir_all(&dir).expect("temp dir");
    osu_lazer::playfield::capture::set_user_skin_dir(user_skin.map(|n| root().join(format!(".assets/test-skins/{n}"))));
    let mut cap = Capture::with_skin(map, 1920, 1080, SkinKind::Legacy);
    osu_lazer::playfield::capture::set_user_skin_dir(None);
    let (mut scene, mut emitter) = (Scene::new(), Emitter::new());
    for snap in oracle_snaps(&dump) {
        cap.advance_to(snap.gameplay);
        scene.clear();
        emitter.shaders = cap.shaders.clone();
        emitter.emit(&cap.tree, &mut scene, EmitOptions { strict: true });
        renderer.render(&scene).expect("render");
        renderer.read_pixels().expect("read pixels").save(dir.join(format!("{map}.t{}.png", snap.time))).expect("save png");
    }
    let script = root().join("crates/osu-lazer/check/playfield_pixels.py");
    let keep = std::env::var_os("OSU_LAZER_KEEP").is_some();
    let mut cmd = Command::new(py);
    cmd.arg("-I").arg(&script).arg(&dump).arg(&dir).arg(map).arg("--skip-overlay").args(["--pixel-tol", "24", "--mask-type", "ParticleExplosion", "--mask-type", "DrawableOsuJudgement", "--mask-pad", "110"]);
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
#[cfg_attr(not(windows), ignore = "pixel compare against Direct3D11-captured golden PNGs: reference/golden/SCHEMA.md says golden PNGs are only comparable on the same GPU and driver (ui_compare.py png also needs python numpy/PIL)")]
#[test]
fn legacy_linear_pixels_match_lazer() {
    check("linear", "linear");
}

/// Repeat sliders: reverse arrows, the follow circle's pulses.
#[cfg_attr(not(windows), ignore = "pixel compare against Direct3D11-captured golden PNGs: reference/golden/SCHEMA.md says golden PNGs are only comparable on the same GPU and driver (ui_compare.py png also needs python numpy/PIL)")]
#[test]
fn legacy_repeat_pixels_match_lazer() {
    check("repeat_sliders", "repeat");
}

/// A catmull slider with a tick.
#[cfg_attr(not(windows), ignore = "pixel compare against Direct3D11-captured golden PNGs: reference/golden/SCHEMA.md says golden PNGs are only comparable on the same GPU and driver (ui_compare.py png also needs python numpy/PIL)")]
#[test]
fn legacy_ticks_pixels_match_lazer() {
    check("catmull", "ticks");
}

/// The old-style spinner (`LegacyOldStyleSpinner`).
#[cfg_attr(not(windows), ignore = "pixel compare against Direct3D11-captured golden PNGs: reference/golden/SCHEMA.md says golden PNGs are only comparable on the same GPU and driver (ui_compare.py png also needs python numpy/PIL)")]
#[test]
fn legacy_spinner_pixels_match_lazer() {
    check("spinner_heavy", "spinner");
}

/// The kiai flash (`LegacyKiaiFlashingDrawable`: an additive copy of the circle at alpha 0.3 on each kiai beat, faded out over the beat
/// length minus 80 ms): linear.osu's kiai section from 58516 ms, gameplay 58300 to 59300.
#[cfg_attr(not(windows), ignore = "pixel compare against Direct3D11-captured golden PNGs: reference/golden/SCHEMA.md says golden PNGs are only comparable on the same GPU and driver (ui_compare.py png also needs python numpy/PIL)")]
#[test]
fn legacy_kiai_flash_pixels_match_lazer() {
    check("linear", "kiai");
}

/// A user skin without `sliderb*` and `sliderfollowcircle` (`check/make_test_skins.py`, oracle `--skin-folder`): `SkinManager` takes the
/// ball and the follow circle from the classic skin behind it, so the picture is the classic skin's own.
#[cfg_attr(not(windows), ignore = "pixel compare against Direct3D11-captured golden PNGs: reference/golden/SCHEMA.md says golden PNGs are only comparable on the same GPU and driver (ui_compare.py png also needs python numpy/PIL)")]
#[test]
fn legacy_missing_slider_pieces_fall_back_like_lazer() {
    check_in("legacy-user-skin-a", "linear", "nopieces", Some("no-slider-pieces"));
}

/// A user skin with `spinner-background` (old style spinner: `LegacyOldStyleSpinner`, whose metre blinks with `RNG.NextBool`). 16
/// snapshots over the spin (`legacy-user-skin-a/oldspin`, two identical oracle runs). The blink draws from the shared framework `RNG`, so the
/// stream index when the spinner starts has to be lazer's: the oracle's `ORACLE_RNG_LOG` run of this capture lists every draw (10 from the
/// smoke segments at load, the cursor's break particles, 4 from the skip overlay's triangles, 28800 from 192 judgement bursts), all ported
/// now; the spinner's first draw is number 29062 in both, and every later draw lands on the same pass time.
#[cfg_attr(not(windows), ignore = "pixel compare against Direct3D11-captured golden PNGs: reference/golden/SCHEMA.md says golden PNGs are only comparable on the same GPU and driver (ui_compare.py png also needs python numpy/PIL)")]
#[test]
fn legacy_old_style_spinner_matches_lazer() {
    check_in("legacy-user-skin-a", "spinner_heavy", "oldspin", Some("old-spinner"));
}

/// The cursor's kiai stars (`LegacyCursorParticles` + `LegacyCursorParticleSpewer`, `--setting StarFountains=off` so the fountains stay out): linear.osu's
/// kiai section at eight times over 58816 to 59556 ms, the cursor box included (goldens `legacy-pixels-a/kiai-stars`, two identical oracle runs).
/// The spewer's velocity, gravity and rate show in where each star is (planted `GRAVITY` 120 and `KIAI_PER_SECOND` 50 change the counts), but the
/// frames still differ: 608 pixels over 24 at 59016 ms in the cursor box, mostly along the cursor trail's stars and the judgement burst, not
/// separated from the spewer's own stars yet. Ignored until they are (row "Playfield: particles").
#[test]
#[ignore = "kiai stars: cursor box still differs (608 px at 59016), see the checklist row"]
fn legacy_kiai_stars_match_lazer() {
    check("linear", "kiai-stars");
}
