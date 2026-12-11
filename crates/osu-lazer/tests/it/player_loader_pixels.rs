//! Pixel check of the player loader's offset control with a reference score (`osu_lazer::player_loader`) against lazer's own frames: the
//! oracle's `player-loader --reference-score` target at 1920x1080 over black (`ORACLE_ISOLATE=1`), compared by named region with
//! `tools/ui-compare/ui_compare.py png`: region mean 2/255, larger differences only within one pixel of an edge (docs/LAZER-PORT.md; never
//! loosened here).
//!
//! Needs `reference/golden/ui/player-loader/{ref-iso,ref-offset-iso}` (`crates/osu-lazer/check/capture_player_loader_reference.sh` makes them,
//! with the oracle's atlas log), `.assets/lazer`, python and a GPU adapter; skips (and says so) without them.
//!
//! The frame at 1000 ms is compared: the graph, its label, the average hit error, the offset slider and the link text of the reference part.
//! The calibrate button is not compared: its triangles draw from lazer's shared random stream.

use crate::common::{feed_atlas_order, python, root};
use std::process::Command;

fn check_pixels(golden_dir: &str, step: Option<(f64, f64)>, regions: &[(&str, &str)]) {
    use osu_render::{RenderConfig, Renderer, Scene};
    use osu_ui::{EmitOptions, Emitter};
    let _one_at_a_time = crate::pixel_lock();
    let golden = root().join(format!("reference/golden/ui/player-loader/{golden_dir}"));
    let (Some(py), true) = (python(), golden.join("player-loader.json").exists()) else {
        skipped!("python or {} is missing", golden.display());
        return;
    };
    if !root().join(".assets/lazer/Fonts.Torus.Torus-Regular.bin").exists() || feed_atlas_order(&golden).is_none() {
        return;
    }
    let Ok(mut renderer) = pollster::block_on(Renderer::new_offscreen(1920, 1080, RenderConfig { background: [0.0, 0.0, 0.0, 1.0], ..Default::default() })) else {
        skipped!("no usable GPU adapter");
        return;
    };
    // the frames of the oracle's capture: the same score and the same offset step as the tree golden
    let mut ours = None;
    let drawn = crate::player_loader_slice::reference_slice_with(205, step, &mut |s| {
        if s.time() == 1000.0 {
            let (mut scene, mut emitter) = (Scene::new(), Emitter::new());
            emitter.emit(&s.tree, &mut scene, EmitOptions { strict: true });
            renderer.render(&scene).expect("render");
            let out = std::env::temp_dir().join(format!("osu-lazer-player-loader-px-{}-{golden_dir}.png", std::process::id()));
            renderer.read_pixels().expect("pixels").save(&out).expect("save");
            ours = Some(out);
        }
    });
    if drawn.is_none() {
        return;
    }
    let ours = ours.expect("the frame at 1000 ms was drawn");
    let mut cmd = Command::new(py);
    cmd.arg("-I")
        .arg(root().join("tools/ui-compare/ui_compare.py"))
        .arg("png")
        .arg(golden.join("player-loader.t1000.png"))
        .arg(&ours)
        .arg("--dump")
        .arg(golden.join("player-loader.json"))
        .args(["--snap", "3", "--mean-tol", "2", "-v", "--skip-whole", "--auto-depth", "0"]);
    for (region, path) in regions {
        let spec = if path.starts_with("@rect:") { path.trim_start_matches("@rect:").to_string() } else { format!("@path:{path}") };
        cmd.arg("--region").arg(format!("{region}={spec}"));
    }
    let o = cmd.output().expect("python runs");
    let text = String::from_utf8_lossy(&o.stdout).to_string() + &String::from_utf8_lossy(&o.stderr);
    let failed: Vec<&str> = text.lines().filter(|l| l.trim_start().starts_with("FAIL")).collect();
    if failed.is_empty() {
        let _ = std::fs::remove_file(&ours);
    } else {
        eprintln!("kept at {}", ours.display());
    }
    assert!(failed.is_empty(), "{golden_dir}:\n{}\n{text}", failed.join("\n"));
    assert!(o.status.success() && text.lines().any(|l| l.trim() == "RESULT: PASS"), "{golden_dir}: ui_compare.py {}:\n{text}", o.status);
    for (region, _) in regions {
        let prefix = format!("ok   {region} ");
        assert!(text.lines().any(|l| l.trim_start().starts_with(&prefix)), "region {region} was not compared:\n{text}");
    }
}

/// The offset control's reference part: `BeatmapOffsetControl` at `0.3.0.0.0.0.1.1.1.2`, its flow at `.0`: the slider `.0.0` (revert button
/// `.0.0`, bar and label `.0.1`), the reference container `.0.1` (label `.0`, graph `.1`, average hit error `.2`, button `.3`, link text `.4`).
const CONTROL: &str = "0.3.0.0.0.0.1.1.1.2.0";

fn regions() -> Vec<(&'static str, String)> {
    vec![
        // the slider right of its revert button (the 20 by 20 pixels at its left): the oracle's buttons keep the quads of the frame-0 layout
        // (`player_loader_slice::known_steady`), a round button there against a rounded square here
        ("offset_slider", "@rect:1558,610,1900,665".to_string()),
        ("previous_play_label", format!("{CONTROL}.1.0")),
        ("timing_graph", format!("{CONTROL}.1.1")),
        ("average_hit_error", format!("{CONTROL}.1.2")),
        ("link_text", format!("{CONTROL}.1.4")),
    ]
}

fn run(golden: &str, step: Option<(f64, f64)>) {
    let owned = regions();
    let refs: Vec<(&str, &str)> = owned.iter().map(|(a, b)| (*a, b.as_str())).collect();
    check_pixels(golden, step, &refs);
}

#[cfg_attr(not(windows), ignore = "pixel compare against Direct3D11-captured golden PNGs: reference/golden/SCHEMA.md says golden PNGs are only comparable on the same GPU and driver (ui_compare.py png also needs python numpy/PIL)")]
#[test]
fn reference_score_pixels_match_the_oracle() {
    run("ref-iso", None);
}

#[cfg_attr(not(windows), ignore = "pixel compare against Direct3D11-captured golden PNGs: reference/golden/SCHEMA.md says golden PNGs are only comparable on the same GPU and driver (ui_compare.py png also needs python numpy/PIL)")]
#[test]
fn reference_score_pixels_after_an_offset_step_match_the_oracle() {
    run("ref-offset-iso", Some((3.0, 900.0)));
}
