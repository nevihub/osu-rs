//! The song select's footer (lazer's `ScreenFooter` with `FooterButtonMods`, `FooterButtonRandom` and `FooterButtonOptions`, ported on
//! `osu-ui`) against the oracle's `ui-tree song-select-footer` target: the footer of a `SoloSongSelect` under the game's `ScreenStackFooter`,
//! `linear.osu`, the mods of `--mods` selected.
//!
//! * tree: every node of the footer at 1920x1080, compared with `tools/ui-compare/ui_compare.py tree` against
//!   `reference/golden/ui/song-select-footer/<case>.json` (cases: no mods, ranked mods, an unranked mod, a mod count that overflows the
//!   display, a rate mod with its speed, difficulty adjust with one and two changed settings, a multiplier below one, autoplay).
//!   The frames from 300 ms on must match node for node with no difference at all (the footer's slide in ends at 500 ms: it is compared
//!   moving at 300 ms).
//!
//! The tests skip (and say so) when the goldens, `.assets/lazer` or python are missing.

use osu_lazer::song_select::footer_slice::{FooterSlice, SliceConfig, ORACLE_MAP};
use std::path::Path;
use std::process::Command;
use crate::common::{root, python, feed_atlas_order};

const TIMES: [f64; 5] = [0.0, 300.0, 600.0, 1000.0, 3000.0];

fn compare(py: &str, golden: &Path, ours: &Path) -> String {
    let out = Command::new(py).arg("-I").arg(root().join("tools/ui-compare/ui_compare.py")).arg("tree").arg(golden).arg(ours).output().expect("python runs");
    let text = String::from_utf8_lossy(&out.stdout).to_string() + &String::from_utf8_lossy(&out.stderr);
    // exit 1 is "some nodes differ" (judged by the caller); a crash or a bad input is not
    assert!(out.status.code().is_some_and(|c| c <= 1) && !text.contains("Traceback"), "ui_compare.py failed ({}):\n{text}", out.status);
    text
}

fn check_case(case: &str, mods: &str) {
    let golden = root().join("reference/golden/ui/song-select-footer").join(format!("{case}.json"));
    let assets = root().join(".assets/lazer");
    let (Some(py), true) = (python(), golden.exists()) else {
        skipped!("python or {} is missing", golden.display());
        return;
    };
    if !assets.join("Fonts.Torus.Torus-Regular.bin").exists() {
        skipped!(".assets/lazer has no fonts");
        return;
    }
    let mut s = FooterSlice::new(SliceConfig { width: 1920, height: 1080, snapshot_times: TIMES.to_vec(), assets, mods: mods.to_string(), map: ORACLE_MAP });
    s.run(3000.0);
    let out = std::env::temp_dir().join(format!("osu-lazer-song-select-footer-{}-{case}.json", std::process::id()));
    s.write_document(&out, "song-select-footer").expect("write the dump");
    let text = compare(py, &golden, &out);
    if std::env::var_os("OSU_LAZER_KEEP_DUMPS").is_some() {
        eprintln!("{case}: dump kept at {}", out.display());
    } else {
        std::fs::remove_file(&out).ok();
    }
    let mut checked = 0;
    for line in text.lines() {
        let Some(rest) = line.strip_prefix("tree t=") else { continue };
        let time: f64 = rest.split_whitespace().next().expect("time").parse().expect("time number");
        if time < 300.0 {
            continue;
        }
        assert!(!line.contains("FAIL"), "{case} t={time}:
{text}");
        checked += 1;
    }
    assert_eq!(checked, 4, "{case}: the frames from 300 ms on:\n{text}");
}

/// PROVEN: the buttons come in as lazer does (`ScreenFooter.SetButtons`: `AppearFromBottom(index * 30)` of each button's content, starting the
/// frame after the footer shows): the alpha and the Y of each button's content, and of the footer itself, match the oracle at every frame of
/// the first 300 ms. The golden is the oracle's own: `ui-tree song-select-footer --map reference/maps/linear.osu --size 1920x1080 --times
/// 0,16,32,48,64,80,96,128,160,200,240,280,300` (`nm-appear.json`). (The whole tree is not compared before 300 ms: lazer's async-loaded
/// pieces of the Random button are `Ready` there.)
#[test]
fn buttons_appear_from_the_bottom_one_after_another() {
    let golden = root().join("reference/golden/ui/song-select-footer/nm-appear.json");
    let assets = root().join(".assets/lazer");
    if !golden.exists() || !assets.join("Fonts.Torus.Torus-Regular.bin").exists() {
        skipped!("{} or .assets/lazer is missing", golden.display());
        return;
    }
    let times = [0.0, 16.0, 32.0, 48.0, 64.0, 80.0, 96.0, 128.0, 160.0, 200.0, 240.0, 280.0, 300.0];
    let mut s = FooterSlice::new(SliceConfig { width: 1920, height: 1080, snapshot_times: times.to_vec(), assets, mods: String::new(), map: ORACLE_MAP });
    s.run(300.0);
    let g: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(&golden).expect("golden")).expect("golden json");
    assert_eq!(s.snapshots.len(), times.len());
    // `(type, alpha, y)` of the footer, of each button and of the button's first container child (its `Content`)
    let rows = |nodes: &[serde_json::Value]| -> Vec<(String, f64, f64)> {
        let mut out = Vec::new();
        for (i, n) in nodes.iter().enumerate() {
            let t = n["type"].as_str().unwrap_or("");
            let path = n["path"].as_str().unwrap_or("");
            if i == 0 || t.starts_with("FooterButton") {
                out.push((t.to_string(), n["alpha"].as_f64().unwrap(), n["position"][1].as_f64().unwrap()));
                if i != 0 {
                    let c = nodes.iter().find(|m| m["path"].as_str() == Some(&format!("{path}.1"))).expect("content");
                    out.push((format!("{t} content"), c["alpha"].as_f64().unwrap(), c["position"][1].as_f64().unwrap()));
                }
            }
        }
        out
    };
    for (k, snap) in s.snapshots.iter().enumerate() {
        let ours: Vec<serde_json::Value> = snap.lines.iter().map(|l| serde_json::from_str(l).expect("dump line")).collect();
        let theirs = g["snapshots"][k]["nodes"].as_array().expect("nodes");
        let (a, b) = (rows(&ours), rows(theirs));
        assert_eq!(a.len(), 7, "the footer, three buttons and their contents");
        for (x, y) in a.iter().zip(&b) {
            assert_eq!(x.0, y.0);
            assert!((x.1 - y.1).abs() < 0.002 && (x.2 - y.2).abs() < 0.02, "t={}: {} alpha {} y {} vs the oracle's alpha {} y {}", snap.time, x.0, x.1, x.2, y.1, y.2);
        }
    }
}

/// The width of the `Left footer buttons` flow (a bypassed button does not count in it).
fn flow_width(s: &FooterSlice) -> f64 {
    let nodes: Vec<serde_json::Value> = s.dump().iter().map(|l| serde_json::from_str(l).expect("dump line")).collect();
    nodes.iter().find(|n| n["name"] == "Left footer buttons").expect("flow")["size"][0].as_f64().unwrap()
}

/// `(alpha, x, y)` of the content of the footer button of type `ty` (the dump's first child of the button, `.1`) and the button's own x.
fn button_state(s: &FooterSlice, ty: &str) -> (f64, f64, f64, f64) {
    let nodes: Vec<serde_json::Value> = s.dump().iter().map(|l| serde_json::from_str(l).expect("dump line")).collect();
    let b = nodes.iter().find(|n| n["type"] == ty).expect("button");
    let path = format!("{}.1", b["path"].as_str().unwrap());
    let c = nodes.iter().find(|n| n["path"].as_str() == Some(path.as_str())).expect("content");
    (c["alpha"].as_f64().unwrap(), c["position"][0].as_f64().unwrap(), c["position"][1].as_f64().unwrap(), b["position"][0].as_f64().unwrap())
}

/// STRONG (`ScreenFooter.RegisterActiveOverlayContainer` / `clearActiveOverlayContainer`, `ScreenFooterButton.DisappearToBottom` /
/// `AppearFromBottom`): while an overlay is open the buttons after Mods fade out and slide down 100 over 240 ms (InOutCubic, no stagger) and
/// leave the flow; the Mods button stays; the overlay's footer content waits 60 ms. On close they come back (OutCubic, 240 ms) and take their
/// room again when the overlay's content is gone. No oracle golden: lazer's harness does not open the overlay from a click.
#[test]
fn buttons_after_mods_slide_down_while_the_overlay_is_open() {
    let assets = root().join(".assets/lazer");
    if !assets.join("Fonts.Torus.Torus-Regular.bin").exists() {
        skipped!(".assets/lazer has no fonts");
        return;
    }
    let mut s = FooterSlice::new(SliceConfig { width: 1920, height: 1080, snapshot_times: vec![], assets, mods: String::new(), map: ORACLE_MAP });
    s.run(1000.0);
    assert_eq!(button_state(&s, "FooterButtonRandom"), (1.0, 0.0, 0.0, 123.0));
    let delay = s.footer.register_active_overlay(&mut s.tree);
    assert_eq!(delay, 60.0, "the overlay's footer content waits while buttons slide away");
    let ease_io = |p: f64| if p < 0.5 { 4.0 * p * p * p } else { 1.0 + 4.0 * (p - 1.0).powi(3) };
    let ease_out = |p: f64| (p - 1.0).powi(3) + 1.0;
    // the transforms start at the clock's time of the call (1000)
    for t in (1004..=1300).step_by(4) {
        s.step(t as f64);
        if t == 1120 {
            let e = ease_io(120.0 / 240.0);
            let (a, _, y, _) = button_state(&s, "FooterButtonOptions");
            assert!((a - (1.0 - e)).abs() < 0.01 && (y - 100.0 * e).abs() < 0.5, "halfway down: alpha {a} y {y}");
        }
    }
    for ty in ["FooterButtonRandom", "FooterButtonOptions"] {
        let (a, _, y, _) = button_state(&s, ty);
        assert_eq!((a, y), (0.0, 100.0), "{ty} is gone");
    }
    assert_eq!(button_state(&s, "FooterButtonMods"), (1.0, 0.0, 0.0, 0.0), "the Mods button stays");
    // `BypassAutoSizeAxes = Axes.X`: the flow is only as wide as the Mods button, so the overlay's content sits next to it
    assert_eq!(flow_width(&s), 116.0);
    // closing at 1300, the content of the overlay ends at 1500
    s.footer.clear_active_overlay(&mut s.tree, 1500.0);
    for t in (1304..=1420).step_by(4) {
        s.step(t as f64);
    }
    let (a, _, y, x) = button_state(&s, "FooterButtonRandom");
    // 1420 is 120 ms into the 240 ms of OutCubic (started with the clock at 1300)
    let e = ease_out(120.0 / 240.0);
    assert!((a - e).abs() < 0.01 && (y - 100.0 * (1.0 - e)).abs() < 1.0, "coming back: alpha {a} y {y} expected {e}");
    let _ = x;
    assert_eq!(flow_width(&s), 116.0, "still bypassed until the overlay content is gone");
    for t in (1424..=1496).step_by(4) {
        s.step(t as f64);
    }
    assert_eq!(flow_width(&s), 116.0, "the content of the overlay is still leaving");
    for t in (1500..=1544).step_by(4) {
        s.step(t as f64);
    }
    assert_eq!(button_state(&s, "FooterButtonRandom"), (1.0, 0.0, 0.0, 123.0), "back in place and in the flow");
    assert_eq!(button_state(&s, "FooterButtonOptions"), (1.0, 0.0, 0.0, 246.0));
    assert_eq!(flow_width(&s), 362.0, "the buttons count in the flow again");
}

#[test]
fn no_mods() {
    check_case("nm", "");
}

#[test]
fn ranked_mods() {
    check_case("hddt", "HD+DT");
}

#[test]
fn unranked_mod_shows_the_badge_and_widens_the_button() {
    check_case("unranked", "HR+RX");
}

#[test]
fn many_mods_overflow_into_a_count() {
    check_case("overflow", "NF+HD+HR+FL+DT+SD");
}

#[test]
fn rate_mod_with_its_speed() {
    check_case("speed", "DT:SpeedChange=1.25+HD");
}

#[test]
fn difficulty_adjust_with_two_settings() {
    check_case("da", "DA:CircleSize=6;ApproachRate=9");
}

#[test]
fn difficulty_adjust_with_one_setting() {
    check_case("da1", "DA:CircleSize=6");
}

#[test]
fn multiplier_below_one() {
    check_case("lowmult", "EZ+NF");
}

#[test]
fn autoplay() {
    check_case("auto", "AT+SD");
}

// ---- pixels ----

/// The footer alone over black against `reference/golden/ui/song-select-footer-iso/<case>` (the oracle run with `ORACLE_ISOLATE=1`), by region:
/// the whole frame, the buttons, the back button and the mods button's bar and badge. Mean 2/255 per region, larger differences only at edges
/// (`ui_compare.py png`, docs/LAZER-PORT.md). The slide in (until 500 ms) is not compared.
fn check_pixels(case: &str, mods: &str, regions: &[(&str, &str)]) {
    use osu_render::{RenderConfig, Renderer, Scene};
    use osu_ui::{EmitOptions, Emitter};
    let _one_at_a_time = crate::pixel_lock();
    let golden = root().join("reference/golden/ui/song-select-footer-iso").join(case);
    let assets = root().join(".assets/lazer");
    let (Some(py), true) = (python(), golden.join("footer.json").exists()) else {
        skipped!("python or {} is missing", golden.display());
        return;
    };
    if !assets.join("Fonts.Torus.Torus-Regular.bin").exists() || feed_atlas_order(&golden).is_none() {
        return;
    }
    let Ok(mut renderer) = pollster::block_on(Renderer::new_offscreen(1920, 1080, RenderConfig { background: [0.0, 0.0, 0.0, 1.0], ..Default::default() })) else {
        skipped!("no usable GPU adapter");
        return;
    };
    let mut s = FooterSlice::new(SliceConfig { width: 1920, height: 1080, snapshot_times: TIMES.to_vec(), assets, mods: mods.to_string(), map: ORACLE_MAP });
    let out = std::env::temp_dir().join(format!("osu-lazer-song-select-footer-px-{}-{case}", std::process::id()));
    std::fs::create_dir_all(&out).expect("temp dir");
    let (mut scene, mut emitter) = (Scene::new(), Emitter::new());
    let mut t = 0.0;
    while t <= 3000.0 {
        s.step(t);
        if TIMES.contains(&t) {
            scene.clear();
            emitter.emit(&s.tree, &mut scene, EmitOptions { strict: true });
            renderer.render(&scene).expect("render");
            renderer.read_pixels().expect("pixels").save(out.join(format!("footer.t{t}.png"))).expect("save");
        }
        t += osu_lazer::song_select::footer_slice::STEP_MS;
    }
    s.write_document(&out.join("footer.json"), "song-select-footer").expect("write the dump");
    for (i, t) in TIMES.iter().enumerate().filter(|(_, t)| **t >= 600.0) {
        let name = format!("footer.t{t}.png");
        let snap = i.to_string();
        let mut cmd = Command::new(py);
        cmd.arg("-I")
            .arg(root().join("tools/ui-compare/ui_compare.py"))
            .arg("png")
            .arg(golden.join(&name))
            .arg(out.join(&name))
            .arg("--dump")
            .arg(golden.join("footer.json"))
            .args(["--snap", &snap, "--mean-tol", "2", "-v"]);
        for (region, path) in regions {
            cmd.arg("--region").arg(format!("{region}=@path:{path}"));
        }
        let o = cmd.output().expect("python runs");
        let text = String::from_utf8_lossy(&o.stdout).to_string() + &String::from_utf8_lossy(&o.stderr);
        let failed: Vec<&str> = text.lines().filter(|l| l.trim_start().starts_with("FAIL")).collect();
        assert!(failed.is_empty(), "{case} t={t}:\n{}\n{text}", failed.join("\n"));
        // exit status 0, a PASS result and an `ok` line for the whole frame and for every requested region
        assert!(o.status.success() && text.lines().any(|l| l.trim() == "RESULT: PASS"), "{case} t={t}: ui_compare.py {}:\n{text}", o.status);
        for name in std::iter::once("<whole frame>").chain(regions.iter().map(|(r, _)| *r)) {
            let prefix = format!("ok   {name} ");
            assert!(text.lines().any(|l| l.trim_start().starts_with(&prefix)), "{case} t={t}: region {name} was not compared:\n{text}");
        }
    }
    let _ = std::fs::remove_dir_all(out);
}

const BUTTONS: [(&str, &str); 4] = [("mods", "0.1.0.0.0.1.2"), ("random", "0.1.0.0.1.1.0"), ("options", "0.1.0.0.2.1.0"), ("back", "0.3")];

#[cfg_attr(not(windows), ignore = "pixel compare against Direct3D11-captured golden PNGs: reference/golden/SCHEMA.md says golden PNGs are only comparable on the same GPU and driver (ui_compare.py png also needs python numpy/PIL)")]
#[test]
fn pixels_no_mods() {
    check_pixels("nm", "", &BUTTONS);
}

#[cfg_attr(not(windows), ignore = "pixel compare against Direct3D11-captured golden PNGs: reference/golden/SCHEMA.md says golden PNGs are only comparable on the same GPU and driver (ui_compare.py png also needs python numpy/PIL)")]
#[test]
fn pixels_ranked_mods() {
    let mut regions = BUTTONS.to_vec();
    regions.push(("bar", "0.1.0.0.0.1.1"));
    check_pixels("hddt", "HD+DT", &regions);
}

#[cfg_attr(not(windows), ignore = "pixel compare against Direct3D11-captured golden PNGs: reference/golden/SCHEMA.md says golden PNGs are only comparable on the same GPU and driver (ui_compare.py png also needs python numpy/PIL)")]
#[test]
fn pixels_unranked_mod() {
    let mut regions = BUTTONS.to_vec();
    regions.extend([("bar", "0.1.0.0.0.1.1"), ("badge", "0.1.0.0.0.1.0")]);
    check_pixels("unranked", "HR+RX", &regions);
}

#[cfg_attr(not(windows), ignore = "pixel compare against Direct3D11-captured golden PNGs: reference/golden/SCHEMA.md says golden PNGs are only comparable on the same GPU and driver (ui_compare.py png also needs python numpy/PIL)")]
#[test]
fn pixels_overflow_count() {
    let mut regions = BUTTONS.to_vec();
    regions.push(("bar", "0.1.0.0.0.1.1"));
    check_pixels("overflow", "NF+HD+HR+FL+DT+SD", &regions);
}

#[cfg_attr(not(windows), ignore = "pixel compare against Direct3D11-captured golden PNGs: reference/golden/SCHEMA.md says golden PNGs are only comparable on the same GPU and driver (ui_compare.py png also needs python numpy/PIL)")]
#[test]
fn pixels_rate_mod_with_its_speed() {
    let mut regions = BUTTONS.to_vec();
    regions.extend([("bar", "0.1.0.0.0.1.1"), ("badge", "0.1.0.0.0.1.0")]);
    check_pixels("speed", "DT:SpeedChange=1.25+HD", &regions);
}

#[cfg_attr(not(windows), ignore = "pixel compare against Direct3D11-captured golden PNGs: reference/golden/SCHEMA.md says golden PNGs are only comparable on the same GPU and driver (ui_compare.py png also needs python numpy/PIL)")]
#[test]
fn pixels_difficulty_adjust_with_one_setting() {
    let mut regions = BUTTONS.to_vec();
    regions.extend([("bar", "0.1.0.0.0.1.1"), ("badge", "0.1.0.0.0.1.0")]);
    check_pixels("da1", "DA:CircleSize=6", &regions);
}

/// The single `colour` of the node at `path` in the footer's dump.
fn colour_at(s: &FooterSlice, path: &str) -> Vec<f64> {
    let nodes: Vec<serde_json::Value> = s.dump().iter().map(|l| serde_json::from_str(l).expect("dump line")).collect();
    let n = nodes.iter().find(|n| n["path"].as_str() == Some(path)).unwrap_or_else(|| panic!("no node {path}"));
    n["colour"].as_array().unwrap_or_else(|| panic!("no single colour at {path}: {}", n["colour"])).iter().map(|v| v.as_f64().unwrap()).collect()
}

/// STRONG (`ScreenFooterButton.UpdateDisplay`, `ScreenFooter.updateColourScheme`): while the mod select overlay is open the Mods button's
/// background takes its accent (Lime1, b2ff66) and the footer takes the overlay's hue (Green, 125); on close the hue becomes Aquamarine's
/// (160), as lazer does. No oracle golden: lazer's harness does not open the overlay.
#[test]
fn mods_button_and_footer_follow_the_overlay_state() {
    use osu_lazer::song_select::theme::from_hsl;
    let assets = root().join(".assets/lazer");
    if !assets.join("Fonts.Torus.Torus-Regular.bin").exists() {
        skipped!(".assets/lazer has no fonts");
        return;
    }
    let mut s = FooterSlice::new(SliceConfig { width: 1920, height: 1080, snapshot_times: vec![], assets, mods: String::new(), map: ORACLE_MAP });
    s.run(1000.0);
    let nodes: Vec<serde_json::Value> = s.dump().iter().map(|l| serde_json::from_str(l).expect("dump line")).collect();
    let b = nodes.iter().find(|n| n["type"] == "FooterButtonMods").expect("button")["path"].as_str().unwrap().to_string();
    let bg = format!("{b}.1.2.0");
    let footer_bg = format!("{}.0", nodes[0]["path"].as_str().unwrap());
    let near = |a: Vec<f64>, c: osu_ui::Color4| {
        let e = [c.r as f64, c.g as f64, c.b as f64];
        assert!((0..3).all(|i| (a[i] - e[i]).abs() < 0.005), "{a:?} vs {e:?}");
    };
    near(colour_at(&s, &bg), from_hsl(200.0 / 360.0, 0.1, 0.25, 1.0));
    near(colour_at(&s, &footer_bg), from_hsl(200.0 / 360.0, 0.1, 0.15, 1.0));
    s.footer.register_active_overlay(&mut s.tree);
    s.run(1300.0);
    near(colour_at(&s, &bg), osu_ui::Color4::new(0xb2 as f32 / 255.0, 1.0, 0x66 as f32 / 255.0, 1.0));
    near(colour_at(&s, &footer_bg), from_hsl(125.0 / 360.0, 0.1, 0.15, 1.0));
    s.footer.clear_active_overlay(&mut s.tree, 1500.0);
    s.run(1700.0);
    near(colour_at(&s, &bg), from_hsl(160.0 / 360.0, 0.1, 0.25, 1.0));
    near(colour_at(&s, &footer_bg), from_hsl(160.0 / 360.0, 0.1, 0.15, 1.0));
}

/// The alphas of the "Random" and "Rewind" texts of the random button and the number of "Rewind" texts in the footer.
fn random_texts(s: &FooterSlice) -> (f64, f64, usize) {
    let nodes: Vec<serde_json::Value> = s.dump().iter().map(|l| serde_json::from_str(l).expect("dump line")).collect();
    let alpha = |word: &str| nodes.iter().find(|n| n["text"].as_str() == Some(word)).map_or(-1.0, |n| n["alpha"].as_f64().unwrap());
    let rewinds = nodes.iter().filter(|n| n["text"].as_str() == Some("Rewind")).count();
    (alpha("Random"), alpha("Rewind"), rewinds)
}

/// STRONG (`FooterButtonRandom.updateText` and its `Action` with `rewindSearch`): Shift swaps "Random" for "Rewind" and back; a rewind
/// click adds a falling copy of the text that is gone after its 500 ms.
#[test]
fn shift_shows_rewind_and_a_rewind_click_drops_a_copy() {
    let assets = root().join(".assets/lazer");
    if !assets.join("Fonts.Torus.Torus-Regular.bin").exists() {
        skipped!(".assets/lazer has no fonts");
        return;
    }
    let mut s = FooterSlice::new(SliceConfig { width: 1920, height: 1080, snapshot_times: vec![], assets, mods: String::new(), map: ORACLE_MAP });
    s.footer.show(&mut s.tree);
    for t in (4..=700).step_by(4) {
        s.step(t as f64);
    }
    assert_eq!(random_texts(&s), (1.0, 0.0, 1));
    s.footer.flash_random_text(&mut s.tree, true);
    s.step(704.0);
    assert_eq!(random_texts(&s), (0.0, 1.0, 1));
    s.footer.rewind_action(&mut s.tree);
    s.step(708.0);
    assert_eq!(random_texts(&s).2, 2, "the falling copy");
    for t in (712..=1300).step_by(4) {
        s.step(t as f64);
    }
    assert_eq!(random_texts(&s).2, 1, "the copy expired");
    s.footer.flash_random_text(&mut s.tree, false);
    s.step(1304.0);
    assert_eq!(random_texts(&s), (1.0, 0.0, 1));
}
