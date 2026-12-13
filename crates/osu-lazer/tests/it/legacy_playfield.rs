//! The legacy (file skin) playfield, lazer's "classic" skin, against lazer's own `Player` (oracle `ui-tree player --skin classic
//! --step-ms 4`, goldens in `reference/golden/ui/legacy-playfield`, made by `check/capture_legacy_playfield.sh`): our tree at each
//! snapshot's gameplay time, reduced to the hit object subtrees, must match the oracle's with `ui_compare.py tree` at its own
//! tolerances (geometry 0.5 px at 1920 px, colour and alpha 1/255, text, texture and paint order exact). The replay is lazer's
//! autoplay (`reference/golden/<map>.NM.autoplay.json`). No GPU needed.
//!
//! Skips (and says so) when the goldens, `.assets/lazer`, `.assets/lazer-classic`, the reference maps or python are missing.

use osu_lazer::argon::SkinKind;
use osu_lazer::playfield::capture::{assets, oracle_snaps, root, snapshot_json_skin, Capture};
use std::path::Path;
use crate::common::{out_dir, python_and_files, run};

/// `map`: the reference map (and its autoplay golden); `golden`: the oracle dump's name in `legacy-playfield`.
/// `only`: the hit object and layer types that are ported and checked so far (`None`: all of them).
fn check(map: &str, golden: &str, only: Option<&[&str]>) {
    check_in("legacy-playfield", map, golden, only);
}

/// `check` with the golden in `reference/golden/ui/<folder>`.
fn check_in(folder: &str, map: &str, golden: &str, only: Option<&[&str]>) {
    check_with_skin(folder, map, golden, only, None);
}

/// `check_in` with, for `Some(name)`, the user skin `.assets/test-skins/<name>` in front of the classic skin (the oracle's `--skin-folder`).
fn check_with_skin(folder: &str, map: &str, golden: &str, only: Option<&[&str]>, user_skin: Option<&str>) {
    check_replay(folder, map, golden, only, user_skin, None);
}

fn check_replay(folder: &str, map: &str, golden: &str, only: Option<&[&str]>, user_skin: Option<&str>, mixed: Option<&str>) {
    let dump = root().join(format!("reference/golden/ui/{folder}/{golden}.json"));
    let replay = root().join(format!("reference/golden/{map}.{}.json", mixed.map_or("NM.autoplay".into(), |codes| format!("{codes}.mixed.frames"))));
    // Each prerequisite named on its own: the user skin (`anim-judgements`, made by `check/make_test_skins.py`
    // and not in git) is the one a checkout without generated test skins lacks, and it must read as that file.
    let mut needed = vec![
        dump.clone(),
        assets().join("Fonts.Torus.Torus-Regular.bin"),
        root().join(".assets/lazer-classic/hitcircle@2x.png"),
        root().join(format!("reference/maps/{map}.osu")),
        replay.clone(),
    ];
    if let Some(n) = user_skin {
        needed.push(root().join(format!(".assets/test-skins/{n}/skin.ini")));
    }
    let Some(py) = python_and_files(&needed) else {
        return;
    };
    let dir = out_dir("legacy-playfield", golden);
    let subset = dir.join("golden-subset.json");
    let mut subset_cmd = py.command();
    subset_cmd.arg("-I").arg(root().join("crates/osu-lazer/check/subset_objects.py")).arg(&dump).arg(&subset);
    if let Some(only) = only {
        subset_cmd.env("OSU_LAZER_PF_ONLY", only.join(","));
    }
    let made = subset_cmd.output().expect("python runs");
    assert!(made.status.success(), "subset of the golden: {}", String::from_utf8_lossy(&made.stderr));

    let snaps = oracle_snaps(&dump);
    osu_lazer::playfield::capture::set_user_skin_dir(user_skin.map(|n| root().join(format!(".assets/test-skins/{n}"))));
    let mut cap = if let Some(codes) = mixed {
        let doc = serde_json::from_slice(&std::fs::read(replay).unwrap()).unwrap();
        let frames = osu_judge::golden::parse_frames(&doc).unwrap().frames;
        let bytes = std::fs::read(root().join(format!("reference/maps/{map}.osu"))).unwrap();
        Capture::from_parts(map, &bytes, frames, 1920, 1080, SkinKind::Legacy, codes)
    } else {
        Capture::with_skin(map, 1920, 1080, SkinKind::Legacy)
    };
    osu_lazer::playfield::capture::set_user_skin_dir(None);
    cap.only = only.map(|o| o.iter().map(|t| t.to_string()).collect());
    let mut json = String::new();
    for (i, s) in snaps.iter().enumerate() {
        let lines = cap.advance_to(s.gameplay);
        json.push_str(&snapshot_json_skin("classic", map, 1920, 1080, s, "", &lines, i == 0));
    }
    json.push_str("]}");
    let ours = dir.join("ours.json");
    std::fs::write(&ours, json).expect("write ours");

    let result = run(py, &[&root().join("tools/ui-compare/ui_compare.py"), Path::new("tree"), &subset, &ours]);
    match result {
        Ok(text) => {
            eprintln!("{map}: {}", text.lines().last().unwrap_or(""));
            // OSU_LAZER_KEEP=1 keeps both dumps and prints the whole comparison
            if std::env::var_os("OSU_LAZER_KEEP").is_some() {
                eprintln!("{text}
kept in {}", dir.display());
            } else {
                let _ = std::fs::remove_dir_all(dir);
            }
        }
        Err(e) => panic!("{map}: tree check against {} failed (ours kept in {}):\n{e}", dump.display(), dir.display()),
    }
}

/// Hit circles, approach circles, combo numbers, judgements, sliders, spinners, follow points and the cursor are ported. The other
/// hit object and layer types (smoke, spinner proxies) stay out of the compare until they are.
const COVERED: Option<&[&str]> = Some(&["DrawableHitCircle", "JudgementContainer", "DrawableSlider", "DrawableSpinner", "FollowPointRenderer", "OsuCursorContainer"]);

#[test]
fn linear_matches_lazer() {
    check("linear", "linear", COVERED);
}

#[test]
fn classic_mod_mixed_play_matches_lazer() {
    check_replay("mods-cl-classic", "linear", "linear", None, None, Some("CL"));
}

#[test]
fn repeat_sliders_match_lazer() {
    check("repeat_sliders", "repeat", COVERED);
}

#[test]
fn spinner_matches_lazer() {
    check("spinner_heavy", "spinner", COVERED);
}

/// The old-style meter blinks by moving its mask and texture in opposite
/// directions. Compare the mask itself even when a judgement overlaps it.
#[test]
fn blinking_spinner_meter_matches_lazer() {
    check_with_skin("legacy-user-skin-a", "spinner_heavy", "oldspin", None, Some("old-spinner"));
}

#[test]
fn missing_slider_pieces_match_lazer() {
    check_with_skin("legacy-user-skin-a", "linear", "nopieces", None, Some("no-slider-pieces"));
}

#[test]
fn slider_ticks_match_lazer() {
    check("catmull", "ticks", COVERED);
}

/// The kiai flash (`LegacyKiaiFlashingDrawable.OnNewBeat`: its `FlashingDrawable`'s alpha 0.3 on a kiai beat, then a fade over the beat length
/// minus 80 ms), read off the tree of the pixel capture `legacy-pixels-a/kiai` (linear.osu, kiai from 58516 ms; the star fountains are off
/// there). The pixels cannot tell: the flash is a 0.3 additive copy of a circle that is fading anyway.
#[test]
fn kiai_flash_matches_lazer() {
    // the cursor container is left out: its `LegacyCursorParticleSpewer` has a star texture in lazer once the clock is in kiai, ours none yet
    check_in("legacy-pixels-a", "linear", "kiai", Some(&["DrawableHitCircle", "JudgementContainer", "DrawableSlider", "DrawableSpinner", "FollowPointRenderer"]));
}

/// A user skin with `hit300-0` ... `hit300-5` and `AnimationFramerate: 5` (`check/make_test_skins.py`, `check/capture_legacy_user_skin_anim.sh`, two
/// identical oracle runs): `getJudgementAnimation` is `GetAnimation("hit300", true, false)`, so the judgement is a non-looping
/// `SkinnableTextureAnimation` of 1000 / 60 ms frames (the skin's rate is not read), on the judgement's clock from its `PlayAnimation`, in the main
/// piece and in the temporary old piece of a `LegacyJudgementPieceNew`; the pieces skip their transforms for it, except the old one's
/// (`forceTransforms`). Linear.osu's circle at 6410 over 310 ms. The particles are in the compare: our `RNG` draws the same stream here.
#[test]
fn animated_judgement_matches_lazer() {
    check_with_skin("legacy-user-skin-anim", "linear", "judgement", Some(&["JudgementContainer"]), Some("anim-judgements"));
}

/// The classic skin's `LegacyCursor` alone (the `OsuCursorContainer` subtree of `legacy-playfield/linear`, 8 snapshots over autoplay of linear.osu):
/// the `ExpandTarget` turns `Spin(10000, Clockwise)` (36 degrees a second: 201.6 at 5600 ms gameplay, 236.16 at 6560) and expands to 1.3 on a
/// key press (`Expand`: 100 ms `Easing.Out`), with the trail and the particle spewer under it. Planted `LEGACY_REVOLUTION_DURATION` 9000 fails it
/// (geometry 30 px); planted `LEGACY_PRESSED_SCALE` 1.35 fails it at the press frames.
#[test]
fn legacy_cursor_rotation_and_expansion_match_lazer() {
    check("linear", "linear", Some(&["OsuCursorContainer"]));
}
