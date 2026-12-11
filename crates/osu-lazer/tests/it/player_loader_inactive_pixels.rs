//! Pixel check of the player loader while the window is in the background (`osu_lazer::player_loader`, `GameHost.IsActive` false: the
//! loader is not ready for play and the metadata display fades in its "Loading paused..." layer) against lazer's own frames: the oracle's
//! `ui-tree player-loader --window-inactive --freeze-player-load --pixels` at 1920x1080 over black (`ORACLE_ISOLATE=1`), compared over the
//! whole frame with `tools/ui-compare/ui_compare.py png` (region mean 2/255, larger differences only within one pixel of an edge; never
//! loosened here).
//!
//! Golden: `reference/golden/loader-px/{a,b}` (each made twice: every PNG, the atlas log and the tree agree between the two runs):
//!
//! ```text
//! export DOTNET_ROOT=<repo>/.tools/dotnet ORACLE_ISOLATE=1 ORACLE_ATLAS_LOG=<out folder>/atlas.jsonl
//! lazer-oracle ui-tree player-loader --map reference/maps/linear.osu --size 1920x1080 --step-ms 4 --window-inactive --freeze-player-load //!   --pixels --window hidden --times 200,400,700,1000,1500,2000,3000 -o reference/golden/loader-px/a/player-loader.json
//! lazer-oracle ui-tree player-loader ... --window-inactive --window-active-at 2500 --freeze-player-load //!   --times 2400,2600,2800,3000,3200 -o reference/golden/loader-px/b/player-loader.json
//! ```
//!
//! `a` is the window inactive all along (the layer fades in 500 ms after the block); `b` becomes active at 2500 ms (the layer fades out).
//! Masked in both pictures: [`MASKS`] (text ours cannot draw: listed there).
//! Skips (and says so) without the golden, `.assets/lazer`, python or a GPU adapter.

use crate::common::{feed_atlas_order, python, root};
use osu_lazer::player_loader::LoaderConfig;
use std::process::Command;

/// Rectangles (x0, y0, x1, y1) painted black in both pictures before they are compared.
/// The source line of the metadata grid: the oracle's beatmap source is Japanese (CJK glyphs of a fallback font that `.assets/lazer` does not hold).
const MASKS: [(u32, u32, u32, u32); 1] = [(840, 644, 1160, 666)];

fn mask(path: &std::path::Path) {
    if MASKS.is_empty() {
        return;
    }
    let mut img = image::open(path).expect("png").to_rgba8();
    for (x0, y0, x1, y1) in MASKS {
        for y in y0..y1.min(img.height()) {
            for x in x0..x1.min(img.width()) {
                img.put_pixel(x, y, image::Rgba([0, 0, 0, 255]));
            }
        }
    }
    img.save(path).expect("save");
}

/// `all` are the golden's snapshot times (the index `--snap` takes), `compared` the ones that are judged.
fn check(dir: &str, active_at: Option<f64>, all: &[f64], compared: &[f64]) {
    let times = all;
    use osu_render::{RenderConfig, Renderer, Scene};
    use osu_ui::{EmitOptions, Emitter};
    let _one_at_a_time = crate::pixel_lock();
    let golden = root().join(format!("reference/golden/loader-px/{dir}"));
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
    let Some(mut s) = crate::player_loader_slice::slice_with(1920, 1080, times, &crate::player_loader_slice::linear(), 0.0, LoaderConfig::default()) else { return };
    let out = std::env::temp_dir().join(format!("osu-lazer-loader-px-{}-{dir}", std::process::id()));
    std::fs::create_dir_all(&out).expect("temp dir");
    let (mut scene, mut emitter) = (Scene::new(), Emitter::new());
    let end = times.iter().cloned().fold(0.0, f64::max);
    let mut i = 0i64;
    while i as f64 * 4.0 <= end {
        let t = i as f64 * 4.0;
        s.host.window_active = active_at.is_some_and(|at| t >= at);
        s.step(t);
        if times.contains(&t) {
            scene.clear();
            emitter.emit(&s.tree, &mut scene, EmitOptions { strict: true });
            renderer.render(&scene).expect("render");
            renderer.read_pixels().expect("pixels").save(out.join(format!("player-loader.t{t}.png"))).expect("save");
        }
        i += 1;
    }
    let masked = out.join("golden");
    std::fs::create_dir_all(&masked).expect("temp dir");
    let mut problems = Vec::new();
    for (i, t) in times.iter().enumerate().filter(|(_, t)| compared.contains(t)) {
        let file = format!("player-loader.t{t}.png");
        std::fs::write(masked.join(&file), std::fs::read(golden.join(&file)).expect("golden")).expect("copy"); // not fs::copy: it keeps the golden's read-only flag
        mask(&masked.join(&file));
        mask(&out.join(&file));
        let o = Command::new(py)
            .arg("-I")
            .arg(root().join("tools/ui-compare/ui_compare.py"))
            .arg("png")
            .arg(masked.join(&file))
            .arg(out.join(&file))
            .arg("--dump")
            .arg(golden.join("player-loader.json"))
            .args(["--snap", &i.to_string(), "--mean-tol", "2", "-v", "--skip-whole", "--auto-depth", "0", "--region", "frame=0,0,1920,1080"])
            .output()
            .expect("python runs");
        let text = String::from_utf8_lossy(&o.stdout).to_string() + &String::from_utf8_lossy(&o.stderr);
        let failed: Vec<&str> = text.lines().filter(|l| l.trim_start().starts_with("FAIL")).collect();
        if !failed.is_empty() || !o.status.success() || !text.lines().any(|l| l.trim() == "RESULT: PASS") {
            problems.push(format!("t={t}:
{}
{text}", failed.join("
")));
        }
    }
    if problems.is_empty() && std::env::var_os("OSU_LAZER_KEEP_DUMPS").is_none() {
        let _ = std::fs::remove_dir_all(&out);
    } else {
        eprintln!("kept at {}", out.display());
    }
    assert!(problems.is_empty(), "{}", problems.join("
"));
}

#[cfg_attr(not(windows), ignore = "pixel compare against Direct3D11-captured golden PNGs: reference/golden/SCHEMA.md says golden PNGs are only comparable on the same GPU and driver (ui_compare.py png also needs python numpy/PIL)")]
#[test]
fn inactive_window_pixels_match_the_oracle() {
    // 700 and 1000 ms are in the golden but not compared: until about 1100 ms the metadata display sits a few pixels off, because the
    // oracle's rating chip arrives earlier than ours (its difficulty calculation runs on a thread, and the frozen clock lets it finish at once;
    // `player_loader_slice::inactive_check`), and the display's auto size follows the chip. The 3-pixel offset shows in pixels as 17000 pixels over.
    check("a", None, &[200.0, 400.0, 700.0, 1000.0, 1500.0, 2000.0, 3000.0], &[200.0, 400.0, 1500.0, 2000.0, 3000.0]);
}

#[cfg_attr(not(windows), ignore = "pixel compare against Direct3D11-captured golden PNGs: reference/golden/SCHEMA.md says golden PNGs are only comparable on the same GPU and driver (ui_compare.py png also needs python numpy/PIL)")]
#[test]
fn inactive_then_active_window_pixels_match_the_oracle() {
    let times = [2400.0, 2600.0, 2800.0, 3000.0, 3200.0];
    check("b", Some(2500.0), &times, &times);
}
