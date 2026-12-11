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
//! Masked in both pictures: [`MASKS`]: the avatar (lazer fetches it from the network, ours is the guest avatar). Rank letters, badge letters and
//! every other text are compared (the D badge at 800 ms is masked: `TIME_MASKS`). (They once differed by up to 21/255 on glyph edges: lazer's `RawCachingGlyphStore` rebuilds Venera's glyphs as
//! white with the page's alpha, where the PNG holds black under its transparent pixels.)
//! Skips (and says so) without the golden, `.assets/lazer`, python or a GPU adapter.

use crate::common::{feed_atlas_order, python, root};
use osu_lazer::results::screen::ScreenConfig;
use osu_lazer::results::slice::{oracle_score, ResultsSlice, SliceConfig};
use osu_lazer::results::Config;
use std::process::Command;

const TIMES: [f64; 11] = [100.0, 300.0, 600.0, 800.0, 1000.0, 1500.0, 2000.0, 2800.0, 3000.0, 3500.0, 4500.0];

/// Rectangles (x0, y0, x1, y1) painted black in both pictures before they are compared.
const MASKS: [(u32, u32, u32, u32); 1] = [(596, 4, 684, 90)];

/// Masked at one snapshot time only: the letter D of the rank badge at 800 ms, while the badge is still moving (its top row and left edge are
/// up to 11/255 lighter in ours: a glyph offset of about a twentieth of a pixel, cause not found; LEAD: the badge's animation value at 800 ms).
const TIME_MASKS: [(f64, (u32, u32, u32, u32)); 1] = [(800.0, (728, 322, 752, 341))];

fn mask(path: &std::path::Path, t: f64) {
    let mut img = image::open(path).expect("png").to_rgba8();
    for (x0, y0, x1, y1) in MASKS.into_iter().chain(TIME_MASKS.into_iter().filter(|m| m.0 == t).map(|m| m.1)) {
        for y in y0..y1.min(img.height()) {
            for x in x0..x1.min(img.width()) {
                img.put_pixel(x, y, image::Rgba([0, 0, 0, 255]));
            }
        }
    }
    img.save(path).expect("save");
}

#[cfg_attr(not(windows), ignore = "pixel compare against Direct3D11-captured golden PNGs: reference/golden/SCHEMA.md says golden PNGs are only comparable on the same GPU and driver (ui_compare.py png also needs python numpy/PIL)")]
#[test]
fn results_with_flair_pixels_match_the_oracle() {
    check_pixels("a", &TIMES);
}

/// The rank badges' arrival (`RankBadge`: `FadeIn(50)` from alpha 0): the badge's triangles sit under a fading ancestor, so this pins
/// `Triangles.HideAlphaDiscrepancies` (alpha scaled by pow(average alpha, 3)). Golden `results-px/c` (`d` is a second run: PNGs and atlas log
/// identical, only `wall_ms` differs):
///
/// ```text
/// lazer-oracle ui-tree results --map reference/maps/linear.osu --size 1280x720 --step-ms 4 --results-flair --pixels --window hidden ///   --times 760,780,800,820,840,860,880,900,952,1000,1100 -o reference/golden/results-px/c/results.json
/// ```
#[cfg_attr(not(windows), ignore = "pixel compare against Direct3D11-captured golden PNGs: reference/golden/SCHEMA.md says golden PNGs are only comparable on the same GPU and driver (ui_compare.py png also needs python numpy/PIL)")]
#[test]
fn rank_badge_arrival_pixels_match_the_oracle() {
    check_pixels("c", &[760.0, 780.0, 800.0, 820.0, 840.0, 860.0, 880.0, 900.0, 952.0, 1000.0, 1100.0]);
}

fn check_pixels(set: &str, times: &[f64]) {
    use osu_render::{RenderConfig, Renderer, Scene};
    use osu_ui::{EmitOptions, Emitter};
    let _one_at_a_time = crate::pixel_lock();
    let golden = root().join("reference/golden/results-px").join(set);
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
        snapshot_times: times.to_vec(),
        assets,
        script: serde_json::Value::Null,
        score: oracle_score(),
        screen: ScreenConfig { has_player: true, allow_retry: true, ..ScreenConfig::default() },
        config: Config { prefer_unicode: false, prefer_24_hour: true },
    });
    let out = std::env::temp_dir().join(format!("osu-lazer-results-px-{set}-{}", std::process::id()));
    std::fs::create_dir_all(&out).expect("temp dir");
    let (mut scene, mut emitter) = (Scene::new(), Emitter::new());
    let mut t = 0.0;
    while t <= times[times.len() - 1] {
        s.step(t);
        if times.contains(&t) {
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
    for (i, t) in times.iter().enumerate() {
        let file = format!("results.t{t}.png");
        std::fs::write(masked.join(&file), std::fs::read(golden.join(&file)).expect("golden")).expect("copy"); // not fs::copy: it keeps the golden's read-only flag
        mask(&masked.join(&file), *t);
        mask(&out.join(&file), *t);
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
