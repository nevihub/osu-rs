//! The spinner's glows against lazer's own frames (oracle `ui-tree player --pixels --playfield-only` on `spinner_heavy.osu` at 43900 to
//! 45556 ms, goldens in `reference/golden/ui/spinner-glow-argon-a` and `spinner-glow-triangles-a`, two fresh oracle runs gave identical
//! trees and pictures): the Argon spinner's `ArgonSpinnerProgressArc` glow (`SpinnerGlow` shader) and the Triangles spinner's
//! `SpinnerFill`, `SpinnerTicks` and `SpinnerCentreLayer` glows (`EdgeEffect`s that change with the disc's colour).
//!
//! What is judged is the disc and everything that glows around it (a box of 800 x 430 px at the middle of the 1920 x 1080 frame). The
//! text above and below it ("MAX", the spins per minute) is left out: our glyph edges differ from lazer's by up to 90/255 on a few
//! pixels (the font atlas packing, a known difference that is not the glow's), and so is the replay overlay in the corner. Limits sit
//! just above what was measured (mean 0.019/255, 240 pixels over 8/255 of the 344000 without allowing a shift, largest 19/255 at worst); a glow that is missing or the wrong size
//! is off by tens of 255ths over thousands of pixels.
//!
//! Skips (and says so) when the goldens, `.assets/lazer`, the reference maps or a GPU adapter are missing.

use osu_lazer::argon::SkinKind;
use osu_lazer::playfield::capture::{assets, oracle_snaps, root, Capture};
use osu_render::{RenderConfig, Renderer, Scene};
use osu_ui::{EmitOptions, Emitter};

const BOX: (u32, u32, u32, u32) = (560, 330, 1360, 760);

fn check(folder: &str, skin: SkinKind) {
    let dump = root().join(format!("reference/golden/ui/{folder}/spinner_heavy.json"));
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
    // lazer: FramedBeatmapClock applies the base audio offset only on Windows.
    let mut settings = osu_lazer::playfield::capture::PlaySettings::default();
    if !cfg!(windows) {
        settings.platform_offset = 0.0;
    }
    let mut cap = Capture::with_settings("spinner_heavy", 1920, 1080, skin, "", &settings);
    let (mut scene, mut emitter) = (Scene::new(), Emitter::new());
    let mut checked = 0;
    let mut failures = Vec::new();
    for s in oracle_snaps(&dump) {
        cap.advance_to(s.gameplay);
        scene.clear();
        emitter.shaders = cap.shaders.clone();
        emitter.emit(&cap.tree, &mut scene, EmitOptions { strict: true });
        renderer.render(&scene).expect("render");
        let ours = renderer.read_pixels().expect("read pixels");
        let theirs = image::open(dump.with_file_name(format!("spinner_heavy.t{}.png", s.time))).expect("golden png").to_rgba8();
        assert_eq!(ours.dimensions(), theirs.dimensions());
        let (mut sum, mut over, mut largest) = (0u64, 0u32, 0u8);
        for y in BOX.1..BOX.3 {
            for x in BOX.0..BOX.2 {
                let (a, b) = (ours.get_pixel(x, y), theirs.get_pixel(x, y));
                let d = (0..3).map(|c| a[c].abs_diff(b[c])).max().unwrap_or(0);
                sum += (0..3).map(|c| u64::from(a[c].abs_diff(b[c]))).sum::<u64>();
                over += u32::from(d > 8);
                largest = largest.max(d);
            }
        }
        let mean = sum as f64 / (f64::from((BOX.2 - BOX.0) * (BOX.3 - BOX.1)) * 3.0);
        eprintln!("{folder} t={} gameplay {}: mean {mean:.4}/255, {over} pixels over 8, largest {largest}", s.time, s.gameplay);
        if mean >= 0.05 || over > 300 || largest > 20 {
            failures.push(format!("{folder} t={}: mean {mean:.4}/255, {over} pixels over 8, largest {largest}/255", s.time));
            if let Some(dir) = std::env::var_os("OSU_RS_COMPARE_OUT") {
                std::fs::create_dir_all(&dir).expect("create diagnostic folder");
                ours.save(std::path::Path::new(&dir).join(format!("{folder}.t{}.png", s.time))).expect("save diagnostic");
            }
        }
        checked += 1;
    }
    assert!(checked >= 8, "the snapshots of the golden: {checked}");
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

#[cfg_attr(not(windows), ignore = "pixel compare against Direct3D-captured golden PNGs: reference/golden/SCHEMA.md says golden PNGs are only comparable on the same GPU and driver")]
#[test]
fn argon_spinner_glow_matches_lazer() {
    check("spinner-glow-argon-a", SkinKind::Argon);
}

#[cfg_attr(not(windows), ignore = "pixel compare against Direct3D-captured golden PNGs: reference/golden/SCHEMA.md says golden PNGs are only comparable on the same GPU and driver")]
#[test]
fn triangles_spinner_glow_matches_lazer() {
    check("spinner-glow-triangles-a", SkinKind::Triangles);
}
