//! Pixel check of the `IntroCircles` and `IntroWelcome` sequences (`osu_lazer::main_menu::intro_circles`, `intro_welcome`) against lazer's own
//! frames: the oracle's `intro-circles` and `intro-welcome` targets at 1920x1080 over black (`ORACLE_ISOLATE=1`), compared by region with
//! `tools/ui-compare/ui_compare.py png` (region mean 2/255; never loosened here).
//!
//! Needs `reference/golden/ui/intro-px/{circles,welcome}` (the oracle's `ui-tree intro-circles|intro-welcome --pixels --window hidden` with `ORACLE_ISOLATE=1` and `ORACLE_ATLAS_LOG` makes them, no script yet;
//! `OSU_RS_INTRO_PX_DIR` names another folder holding the two), `.assets/lazer`, python and a GPU adapter; skips (and says so) without them.

use crate::common::{feed_atlas_order, python, root};
use osu_lazer::main_menu::intro_any::IntroKind;
use osu_lazer::main_menu::intro_slice::{IntroSlice, IntroSliceConfig, STEP_MS};
use std::path::PathBuf;
use std::process::Command;

fn golden_dir(base: &str, name: &str) -> PathBuf {
    match std::env::var_os("OSU_RS_INTRO_PX_DIR") {
        Some(d) if std::path::Path::new(&d).join(name).exists() => std::path::Path::new(&d).join(name),
        _ => root().join(base).join(name),
    }
}

fn check_pixels(base: &str, name: &str, kind: IntroKind, fixed_spectrum: bool, times: &[f64], regions: &[(&str, &str)]) {
    use osu_render::{RenderConfig, Renderer, Scene};
    use osu_ui::{EmitOptions, Emitter};
    let _one_at_a_time = crate::pixel_lock();
    let golden = golden_dir(base, name);
    let assets = root().join(".assets/lazer");
    let (Some(py), true) = (python(), golden.join(format!("{name}.json")).exists()) else {
        skipped!("python or {} is missing", golden.display());
        return;
    };
    if !assets.join("Fonts.Torus.Torus-Light.bin").exists() || feed_atlas_order(&golden).is_none() {
        return;
    }
    let Ok(mut renderer) = pollster::block_on(Renderer::new_offscreen(1920, 1080, RenderConfig { background: [0.0, 0.0, 0.0, 1.0], ..Default::default() })) else {
        skipped!("no usable GPU adapter");
        return;
    };
    let mut s = IntroSlice::new(IntroSliceConfig { width: 1920, height: 1080, snapshot_times: times.to_vec(), assets, ruleset_icons: vec!["RulesetOsu".to_string()], kind });
    if fixed_spectrum {
        s = s.with_fixed_spectrum();
    }
    let out = std::env::temp_dir().join(format!("osu-lazer-intro-px-{name}-{}", std::process::id()));
    std::fs::create_dir_all(&out).expect("temp dir");
    let (mut scene, mut emitter) = (Scene::new(), Emitter::new());
    let end = times.iter().cloned().fold(0.0, f64::max);
    let mut t = 0.0;
    while t <= end {
        s.step(t);
        if times.contains(&t) {
            s.settle(t);
            scene.clear();
            emitter.emit(&s.tree, &mut scene, EmitOptions { strict: true });
            renderer.render(&scene).expect("render");
            renderer.read_pixels().expect("pixels").save(out.join(format!("{name}.t{t}.png"))).expect("save");
        }
        t += STEP_MS;
    }
    s.write_document(&out.join(format!("{name}.json"))).expect("write the dump");
    for (i, t) in times.iter().enumerate() {
        let file = format!("{name}.t{t}.png");
        let mut cmd = Command::new(py);
        cmd.arg("-I")
            .arg(root().join("tools/ui-compare/ui_compare.py"))
            .arg("png")
            .arg(golden.join(&file))
            .arg(out.join(&file))
            .arg("--dump")
            .arg(golden.join(format!("{name}.json")))
            .args(["--snap", &i.to_string(), "--mean-tol", "2", "-v", "--skip-whole", "--auto-depth", "0"]);
        for (region, path) in regions {
            cmd.arg("--region").arg(format!("{region}={path}"));
        }
        let o = cmd.output().expect("python runs");
        let text = String::from_utf8_lossy(&o.stdout).to_string() + &String::from_utf8_lossy(&o.stderr);
        let failed: Vec<&str> = text.lines().filter(|l| l.trim_start().starts_with("FAIL")).collect();
        if !failed.is_empty() && std::env::var_os("OSU_LAZER_KEEP_DUMPS").is_some() {
            eprintln!("kept at {}", out.display());
        }
        assert!(failed.is_empty(), "t={t}:\n{}\n{text}", failed.join("\n"));
        assert!(o.status.success() && text.lines().any(|l| l.trim() == "RESULT: PASS"), "t={t}: ui_compare.py {}:\n{text}", o.status);
    }
    if std::env::var_os("OSU_LAZER_KEEP_DUMPS").is_none() {
        let _ = std::fs::remove_dir_all(out);
    }
}

#[cfg_attr(not(windows), ignore = "pixel compare against Direct3D11-captured golden PNGs: reference/golden/SCHEMA.md says golden PNGs are only comparable on the same GPU and driver (ui_compare.py png also needs python numpy/PIL)")]
#[test]
fn circles_pixels_match_the_oracle() {
    check_pixels("reference/golden/ui/intro-px", "circles", IntroKind::Circles, false, &[1000.0, 2000.0, 3352.0], &[("frame", "0,0,1920,1080")]);
}

#[cfg_attr(not(windows), ignore = "pixel compare against Direct3D11-captured golden PNGs: reference/golden/SCHEMA.md says golden PNGs are only comparable on the same GPU and driver (ui_compare.py png also needs python numpy/PIL)")]
#[test]
fn welcome_pixels_match_the_oracle() {
    check_pixels("reference/golden/ui/intro-px", "welcome", IntroKind::Welcome, false, &[500.0, 1500.0, 2000.0], &[("sequence", "@path:0"), ("frame", "0,0,1920,1080")]);
}

/// `reference/golden/intro-px-late/circles`: the oracle's frames across the end of the sequence (the logo's disc settling at 2700 to 3000 ms).
#[cfg_attr(not(windows), ignore = "pixel compare against Direct3D11-captured golden PNGs: reference/golden/SCHEMA.md says golden PNGs are only comparable on the same GPU and driver (ui_compare.py png also needs python numpy/PIL)")]
#[test]
fn circles_pixels_late_match_the_oracle() {
    check_pixels("reference/golden/intro-px-late", "circles", IntroKind::Circles, false, &[2700.0, 2800.0, 2900.0, 3000.0], &[("frame", "0,0,1920,1080")]);
}

/// `reference/golden/intro-vis/welcome-vis`: the oracle's `intro-welcome-vis` (a fixed spectrum on the visualiser behind the logo, bars in the
/// frame): the bars' quads, blending and colour as lazer draws them.
#[cfg_attr(not(windows), ignore = "pixel compare against Direct3D11-captured golden PNGs: reference/golden/SCHEMA.md says golden PNGs are only comparable on the same GPU and driver (ui_compare.py png also needs python numpy/PIL)")]
#[test]
fn welcome_visualiser_pixels_match_the_oracle() {
    check_pixels("reference/golden/intro-vis", "welcome-vis", IntroKind::Welcome, true, &[500.0, 1000.0, 1500.0, 2000.0], &[("sequence", "@path:0"), ("frame", "0,0,1920,1080")]);
}
