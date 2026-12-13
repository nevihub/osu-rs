//! The Hidden and Traceable mods on the Argon playfield against lazer's own `Player` (oracle `ui-tree player --mods HD|TC`, goldens in
//! `reference/golden/ui/mods-hd` and `mods-tc`): our tree at each snapshot's gameplay time, reduced to the hit object subtrees, must match
//! the oracle's (every node, its alpha, colour, scale and paint order). Skips (and says so) when the goldens, `.assets/lazer`, the reference
//! maps or python are missing.

use osu_lazer::playfield::capture::{assets, oracle_snaps, root, snapshot_json, Capture};
use std::path::Path;
use crate::common::{out_dir, python, run};

/// `mods`: the mod codes; `golden`: the oracle dump's folder under `reference/golden/ui`.
fn check(map: &str, golden: &str, mods: &str) {
    check_with(map, golden, mods, None);
}

/// `check` with the replay of a golden frames file (`reference/golden/<name>`) instead of the autoplay.
fn check_with(map: &str, golden: &str, mods: &str, replay: Option<&str>) {
    let dump = root().join(format!("reference/golden/ui/{golden}/{map}.json"));
    let ok = dump.exists() && assets().join("Fonts.Torus.Torus-Regular.bin").exists() && root().join(format!("reference/maps/{map}.osu")).exists() && root().join(format!("reference/golden/{map}.NM.autoplay.json")).exists();
    let Some(py) = python().filter(|_| ok) else {
        skipped!("python, {} or the lazer assets are missing", dump.display());
        return;
    };
    let dir = out_dir("mods-playfield", golden);
    let subset = dir.join("golden-subset.json");
    run(py, &[&root().join("crates/osu-lazer/check/subset_objects.py"), &dump, &subset]).expect("subset of the golden");

    let snaps = oracle_snaps(&dump);
    let mut cap = match replay {
        None => Capture::with_mods(map, 1920, 1080, osu_lazer::argon::SkinKind::Argon, mods),
        Some(name) => {
            let doc: serde_json::Value = serde_json::from_slice(&std::fs::read(root().join("reference/golden").join(name)).expect("frames golden")).expect("frames json");
            let frames = osu_judge::golden::parse_frames(&doc).expect("frames").frames;
            let bytes = std::fs::read(root().join(format!("reference/maps/{map}.osu"))).expect("reference map");
            Capture::from_parts(map, &bytes, frames, 1920, 1080, osu_lazer::argon::SkinKind::Argon, mods)
        }
    };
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
        skipped!("{} or the lazer assets are missing", dump.display());
        return;
    }
    let cfg = RenderConfig { background: [0.0, 0.0, 0.0, 1.0], ..Default::default() };
    let _one_at_a_time = crate::pixel_lock();
    let Ok(mut renderer) = pollster::block_on(Renderer::new_offscreen(1920, 1080, cfg)) else {
        skipped!("no usable GPU adapter");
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

/// The Classic mod (default settings) on a perturbed replay: FadeHitCircleEarly's fade of missed circles and the slider head judged as a tick
/// (oracle `ui-tree player --mods CL --replay linear.CL.mixed.frames.json`, golden `reference/golden/ui/mods-cl`).
#[test]
fn classic_matches_lazer() {
    if !root().join("reference/golden/linear.CL.mixed.frames.json").exists() {
        skipped!("the Classic frames golden is missing");
        return;
    }
    check_with("linear", "mods-cl", "CL", Some("linear.CL.mixed.frames.json"));
}

/// The pass in which Classic's slider result (a Great on the slider tail) is shown, 6588 to 6612 ms (oracle `--times 6588,...,6612`, golden
/// `reference/golden/ui/mods-cl-slider`). The replay clicks circle 6410 too early: the hit policy answers `ClickAction.Shake` and the
/// circle's `ShakeContainer` moves (`DrawableExtensions.Shake`), which the compare caught as a 10 px difference of the whole circle.
#[test]
fn classic_slider_result_matches_lazer() {
    check_with("linear", "mods-cl-slider", "CL", Some("linear.CL.mixed.frames.json"));
}

#[test]
fn traceable_matches_lazer() {
    check("linear", "mods-tc", "TC");
}

/// `Player.IsBreakTime`, the `BreakTracker`'s period and the Flashlight's size, position and dim across `spinner_heavy.osu`'s break
/// (81632 to 96968 ms) against lazer's own `Player` (`ui-tree player --mods FL`, the `"player"` member of each snapshot, goldens in
/// `reference/golden/ui/break-fl`): the tracker leaves the break `BREAK_FADE_DURATION` (325 ms) before the map says, and the light
/// grows at the break's start and shrinks 325 ms after the tracker left it.
#[test]
fn flashlight_break_state_matches_lazer_probe() {
    let map = "spinner_heavy";
    let dump = root().join("reference/golden/ui/break-fl/spinner_heavy.json");
    let ok = dump.exists() && assets().join("Fonts.Torus.Torus-Regular.bin").exists() && root().join(format!("reference/maps/{map}.osu")).exists() && root().join(format!("reference/golden/{map}.NM.autoplay.json")).exists();
    if !ok {
        skipped!("{} or the lazer assets are missing", dump.display());
        return;
    }
    let doc: serde_json::Value = serde_json::from_slice(&std::fs::read(&dump).expect("golden")).expect("golden json");
    let snaps = oracle_snaps(&dump);
    let mut cap = Capture::with_mods(map, 1920, 1080, osu_lazer::argon::SkinKind::Argon, "FL");
    let mut errors = Vec::new();
    let mut in_break_seen = 0;
    for (snap, golden) in snaps.iter().zip(doc["snapshots"].as_array().expect("snapshots")) {
        cap.advance_to(snap.gameplay);
        let want = &golden["player"];
        let at = snap.gameplay;
        let flag = want["is_break_time"].as_bool().expect("is_break_time");
        in_break_seen += usize::from(flag);
        if cap.breaks.is_break_time() != flag {
            errors.push(format!("{at}: IsBreakTime {} but lazer's is {flag}", cap.breaks.is_break_time()));
        }
        let period = want["break_period"].as_array().map(|p| (p[0].as_f64().expect("start"), p[1].as_f64().expect("end")));
        if cap.breaks.current() != period {
            errors.push(format!("{at}: period {:?} but lazer's is {period:?}", cap.breaks.current()));
        }
        let light = cap.flashlight.as_ref().expect("flashlight");
        let size = want["flashlight"]["size"][1].as_f64().expect("size");
        if (f64::from(light.size()) - size).abs() > 0.01 {
            errors.push(format!("{at}: light size {} but lazer's is {size}", light.size()));
        }
        let dim = want["flashlight"]["dim"].as_f64().expect("dim");
        if (f64::from(light.dim()) - dim).abs() > 1e-5 {
            errors.push(format!("{at}: light dim {} but lazer's is {dim}", light.dim()));
        }
        // lazer keeps the position in the flashlight's own space (the screen is 768 units high there), ours is in window pixels
        let ui = 1080.0 / 768.0;
        let pos = [want["flashlight"]["position"][0].as_f64().expect("x") * ui, want["flashlight"]["position"][1].as_f64().expect("y") * ui];
        if (f64::from(light.position()[0]) - pos[0]).abs() > 0.5 || (f64::from(light.position()[1]) - pos[1]).abs() > 0.5 {
            errors.push(format!("{at}: light at {:?} but lazer's is {pos:?}", light.position()));
        }
    }
    assert!(in_break_seen >= 5 && in_break_seen < snaps.len(), "the golden must have snapshots in and out of the break");
    assert!(errors.is_empty(), "the flashlight in the break differs from lazer:\n{}", errors.join("\n"));
}

/// The pixels of the break and its end with the Flashlight: the light shrinks from 312.5 to 101.5 osu! pixels from 325 ms after the tracker left
/// the break (gameplay 96968) while the next objects come in (oracle `ui-tree player --mods FL --pixels --playfield-only`, goldens in
/// `reference/golden/ui/break-fl-pixels`; the HUD and the break overlay are hidden there). Compared by `check/playfield_pixels.py --skip-overlay`
/// (the whole frame but the replay overlay's text and gear, the sliders and the cursor): region mean 2/255, edge-tolerant maximum 8/255, never
/// loosened.
///
/// Not in the golden, on purpose: gameplay 81600 to 82056 (the cursor's release animation differs by up to 25/255 on 27 px; not the break) and
/// 97600 and 97800 (slider body edge pixels, up to 14/255 on 18 px; the light's position and size there agree with lazer's to 1e-3).
///
/// Needs python and a GPU adapter; without them it fails (OSU_RS_ALLOW_SKIP=1 skips).
#[cfg_attr(not(windows), ignore = "pixel compare against Direct3D11-captured golden PNGs: reference/golden/SCHEMA.md says golden PNGs are only comparable on the same GPU and driver (ui_compare.py png also needs python numpy/PIL)")]
#[test]
fn flashlight_pixels_across_a_break_match_lazer() {
    use osu_render::{RenderConfig, Renderer, Scene};
    use osu_ui::{EmitOptions, Emitter};
    let map = "spinner_heavy";
    let dump = root().join("reference/golden/ui/break-fl-pixels/spinner_heavy.json");
    let ok = dump.exists() && assets().join("Fonts.Torus.Torus-Regular.bin").exists() && root().join(format!("reference/maps/{map}.osu")).exists() && root().join(format!("reference/golden/{map}.NM.autoplay.json")).exists();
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
    let dir = out_dir("mods-playfield", "break-fl-pixels");
    let mut cap = Capture::with_mods(map, 1920, 1080, osu_lazer::argon::SkinKind::Argon, "FL");
    let mut scene = Scene::new();
    let mut emitter = Emitter::new();
    for snap in oracle_snaps(&dump) {
        cap.advance_to(snap.gameplay);
        scene.clear();
        emitter.shaders = cap.shaders.clone();
        emitter.emit(&cap.tree, &mut scene, EmitOptions { strict: true });
        renderer.render(&scene).expect("render");
        renderer.read_pixels().expect("read pixels").save(dir.join(format!("{map}.t{}.png", snap.time))).expect("save png");
    }
    let result = run(py, &[&root().join("crates/osu-lazer/check/playfield_pixels.py"), &dump, &dir, Path::new(map), Path::new("--skip-overlay")]);
    match result {
        Ok(text) => {
            eprintln!("{}", text.lines().last().unwrap_or(""));
            let _ = std::fs::remove_dir_all(dir);
        }
        Err(e) => panic!("pixel check against {} failed (ours kept in {}):\n{e}", dump.display(), dir.display()),
    }
}

/// No mods, autoplay, around the slider's end and the circle after it (oracle `ui-tree player --map linear.osu --times 7992,8800,...,9400`,
/// golden `reference/golden/ui/nm-slider`).
#[test]
fn no_mod_slider_matches_lazer() {
    check("linear", "nm-slider", "");
}

/// Target Practice (`TP:Seed=1234;Metronome=false`): circles grow from half size, grey, undim a beat before their time, and have no approach
/// circle (`OsuModTargetPractice.ApplyNormalVisibilityState`); the first circle gets the increased-visibility state, which does nothing
/// (oracle `ui-tree player --mods "TP:Seed=1234;Metronome=false"`, golden `reference/golden/ui/mods-tp`, with the oracle's own autoplay).
#[test]
fn target_practice_matches_lazer() {
    let replay = "linear.TP_Seed=1234_Metronome=false.autoplay.json";
    if !root().join("reference/golden").join(replay).exists() {
        skipped!("the Target Practice autoplay golden is missing");
        return;
    }
    check_with("linear", "mods-tp", "TP:Seed=1234;Metronome=false", Some(replay));
}

/// Blinds against lazer's own `DrawableOsuBlinds` (oracle `ui-tree player --map linear.osu --mods BL`, golden `reference/golden/ui/mods-bl`):
/// at each of the seven snapshots the four `ModBlindsPanel` quads (the edges of the panels) must equal ours. The health that closes the
/// panels is fed pass by pass from the autoplay judge golden `linear.NM.auto.judge.json` (`pass_health`; Blinds changes no judgement and
/// the autoplay is the same), so nothing is inferred. The map has no break.
#[test]
fn blinds_panels_match_lazer() {
    compare_blinds("linear", "mods-bl", 7, false);
}

/// The break opens early, stays open during the break and closes late with a bounce.
#[test]
fn blinds_open_and_reclose_during_a_real_break() {
    compare_blinds("spinner_heavy", "break-bl", 27, true);
}

fn compare_blinds(name: &str, folder: &str, count: usize, has_break: bool) {
    let dump = root().join(format!("reference/golden/ui/{folder}/{name}.json"));
    let judge = root().join(format!("reference/golden/{name}.NM.auto.judge.json"));
    let map = root().join(format!("reference/maps/{name}.osu"));
    if !dump.exists() || (!has_break && !judge.exists()) || !map.exists() {
        skipped!("the Blinds dump, the autoplay judge golden or the map for {name} is missing");
        return;
    }
    let read = |p: &Path| -> serde_json::Value { serde_json::from_slice(&std::fs::read(p).unwrap()).unwrap() };
    let dump = read(&dump);
    let bytes = std::fs::read(map).unwrap();
    let hash = osu_core::golden::md5_hex(&bytes);
    assert_eq!(dump["map_md5"], hash);
    let map = osu_core::load_playable(&bytes, &osu_core::Mods::none()).unwrap();
    assert_eq!(!map.breaks.is_empty(), has_break);
    let first = map.objects.first().map(|o| (o.start_time, o.time_preempt));
    let mut b = osu_lazer::playfield::blinds::Blinds::new(first, map.breaks.iter().map(|b| (b.start_time, b.end_time)));
    let judge = (!has_break).then(|| read(&judge));
    let mut calls = judge.as_ref().map(|j| {
        assert_eq!(j["map_md5"], hash);
        let passes = j["passes"].as_array().unwrap();
        let healths = j["pass_health"].as_array().unwrap();
        assert_eq!(passes.len(), healths.len());
        passes.iter().zip(healths).map(|(p, h)| (p.as_f64().unwrap(), h.as_f64().unwrap())).peekable()
    });
    let snapshots = dump["snapshots"].as_array().unwrap();
    assert_eq!(snapshots.len(), count);
    if has_break {
        let br = map.breaks[0];
        let times: Vec<_> = snapshots.iter().map(|s| s["gameplay_time"].as_f64().unwrap()).collect();
        assert!(times[0] < br.start_time - 500.0);
        assert!(times.iter().any(|&t| t > br.start_time + 500.0 && t < br.end_time));
        assert!(times[count - 1] > br.end_time + 2750.0);
    }
    let mut worst = 0.0f32;
    let mut health = 1.0;
    for snap in snapshots {
        let t = snap["gameplay_time"].as_f64().unwrap();
        if let Some(calls) = &mut calls {
            while let Some((at, h)) = calls.next_if(|(at, _)| *at <= t) {
                b.observe_health(at, h);
            }
        } else {
            // The player drains at its own update times, including fractional replay passes between 4 ms ticks.
            // Replaying a separate judge run here changes the input to the drawable.
            for pair in snap["player"]["blinds_health"].as_array().unwrap() {
                let at = pair[0].as_f64().unwrap();
                health = pair[1].as_f64().unwrap();
                assert!(at <= t);
                b.observe_health(at, health);
            }
            assert!((snap["player"]["health"].as_f64().unwrap() - health).abs() < 1e-8);
        }
        let l = b.layout(t, (384.0, 1536.0), 1920.0);
        let panels: Vec<&serde_json::Value> = snap["nodes"].as_array().unwrap().iter().filter(|n| n["type"] == "ModBlindsPanel").collect();
        assert_eq!(panels.len(), 4);
        let q = |i: usize, k: usize| panels[i]["quad"][k].as_f64().unwrap() as f32;
        // panels 0 and 2 are the dim background panels (fixed at the widened playfield's edges), 1 and 3 the moving ones; the left pair
        // is measured at its right edge (quad x of corner 1), the right pair at its left edge (corner 0)
        for (ours, theirs, what) in [(l.bg_left_x, q(0, 2), "left background panel"), (l.panel_left_x, q(1, 2), "left moving panel"), (l.bg_right_x, q(2, 0), "right background panel"), (l.panel_right_x, q(3, 0), "right moving panel")] {
            let d = (ours - theirs).abs();
            worst = worst.max(d);
            assert!(d < 0.5, "t={t}: {what}: ours {ours}, lazer {theirs}");
        }
    }
    eprintln!("blinds: {name} worst panel edge difference {worst} px over {count} snapshots");
}
