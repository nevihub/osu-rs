//! Pixel check of the results screen after a play (`osu_lazer::results`, `ScreenConfig { has_player, allow_retry }`) against lazer's own frames:
//! the oracle's `ui-tree results --results-flair --pixels` at 1280x720 over black (`ORACLE_ISOLATE=1`), compared over the whole frame with
//! `tools/ui-compare/ui_compare.py png` (region mean 2/255, larger differences only within one pixel of an edge; never loosened here).
//!
//! Golden: `reference/golden/results-px/a` (`b` is a second run: every PNG and the atlas log agree byte for byte with `a`):
//!
//! ```text
//! export DOTNET_ROOT=<repo>/.tools/dotnet ORACLE_ISOLATE=1 ORACLE_ATLAS_LOG=<out folder>/atlas.jsonl
//! lazer-oracle ui-tree results --map reference/maps/linear.osu --size 1280x720 --step-ms 4 --results-flair --pixels --window hidden \
//!   --times 100,300,600,800,1000,1500,2000,2800,3000,3500,4500 -o reference/golden/results-px/a/results.json
//! ```
//!
//! The frames cover the screen's arrival, the accuracy circle's build and the roll of the counters, the rank badge and the finished panel.
//! Masked in both pictures: [`MASKS`]: the avatar (lazer fetches it from the network, ours is the guest avatar) and the letters D, C, B, A of
//! the rank badges (the glyphs of the Venera font at 25 scaled to 0.4375 differ in stroke weight by up to 18/255 on their edges; the badge's
//! own pixels, triangles included, are compared), and the big rank letter in the circle's middle (the same glyphs, with their glow).
//! Skips (and says so) without the golden, `.assets/lazer`, python or a GPU adapter.

use crate::common::{feed_atlas_order, python, root};
use osu_lazer::results::screen::ScreenConfig;
use osu_lazer::results::slice::{oracle_score, ResultsSlice, SliceConfig};
use osu_lazer::results::Config;
use std::process::Command;

const TIMES: [f64; 11] = [100.0, 300.0, 600.0, 800.0, 1000.0, 1500.0, 2000.0, 2800.0, 3000.0, 3500.0, 4500.0];

/// Rectangles (x0, y0, x1, y1) painted black in both pictures before they are compared.
const MASKS: [(u32, u32, u32, u32); 6] = [(596, 4, 684, 90), (598, 230, 682, 290), (735, 324, 750, 339), (506, 253, 521, 267), (530, 181, 545, 196), (566, 149, 581, 164)];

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

#[test]
fn results_with_flair_pixels_match_the_oracle() {
    use osu_render::{RenderConfig, Renderer, Scene};
    use osu_ui::{EmitOptions, Emitter};
    let _one_at_a_time = crate::pixel_lock();
    let golden = root().join("reference/golden/results-px/a");
    let assets = root().join(".assets/lazer");
    let (Some(py), true) = (python(), golden.join("results.json").exists()) else {
        skipped!("python or {} is missing", golden.display());
        return;
    };
    if !assets.join("Fonts.Torus.Torus-Regular.bin").exists() || feed_atlas_order(&golden).is_none() {
        return;
    }
    let Ok(mut renderer) = pollster::block_on(Renderer::new_offscreen(1280, 720, RenderConfig { background: [0.0, 0.0, 0.0, 1.0], ..Default::default() })) else {
        skipped!("no usable GPU adapter");
        return;
    };
    let mut s = ResultsSlice::new(SliceConfig {
        width: 1280,
        height: 720,
        snapshot_times: TIMES.to_vec(),
        assets,
        script: serde_json::Value::Null,
        score: oracle_score(),
        screen: ScreenConfig { has_player: true, allow_retry: true, ..ScreenConfig::default() },
        config: Config { prefer_unicode: false, prefer_24_hour: true },
    });
    let out = std::env::temp_dir().join(format!("osu-lazer-results-px-{}", std::process::id()));
    std::fs::create_dir_all(&out).expect("temp dir");
    let (mut scene, mut emitter) = (Scene::new(), Emitter::new());
    let mut t = 0.0;
    while t <= TIMES[TIMES.len() - 1] {
        s.step(t);
        if TIMES.contains(&t) {
            scene.clear();
            emitter.emit(&s.tree, &mut scene, EmitOptions { strict: true });
            renderer.render(&scene).expect("render");
            renderer.read_pixels().expect("pixels").save(out.join(format!("results.t{t}.png"))).expect("save");
        }
        t += 4.0;
    }
    let masked = out.join("golden");
    std::fs::create_dir_all(&masked).expect("temp dir");
    let mut problems = Vec::new();
    for (i, t) in TIMES.iter().enumerate() {
        let file = format!("results.t{t}.png");
        std::fs::copy(golden.join(&file), masked.join(&file)).expect("copy");
        mask(&masked.join(&file));
        mask(&out.join(&file));
        let o = Command::new(py)
            .arg("-I")
            .arg(root().join("tools/ui-compare/ui_compare.py"))
            .arg("png")
            .arg(masked.join(&file))
            .arg(out.join(&file))
            .arg("--dump")
            .arg(golden.join("results.json"))
            .args(["--snap", &i.to_string(), "--mean-tol", "2", "-v", "--skip-whole", "--auto-depth", "0", "--region", "frame=0,0,1280,720"])
            .output()
            .expect("python runs");
        let text = String::from_utf8_lossy(&o.stdout).to_string() + &String::from_utf8_lossy(&o.stderr);
        let failed: Vec<&str> = text.lines().filter(|l| l.trim_start().starts_with("FAIL")).collect();
        if !failed.is_empty() || !o.status.success() || !text.lines().any(|l| l.trim() == "RESULT: PASS") {
            problems.push(format!("t={t}:\n{}\n{text}", failed.join("\n")));
        }
    }
    if problems.is_empty() && std::env::var_os("OSU_LAZER_KEEP_DUMPS").is_none() {
        let _ = std::fs::remove_dir_all(&out);
    } else {
        eprintln!("kept at {}", out.display());
    }
    assert!(problems.is_empty(), "{}", problems.join("\n"));
}
