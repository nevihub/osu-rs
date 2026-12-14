//! One frame drawn with a small skin made in the test: generated images and a generated `skin.ini`, with lazer's
//! classic skin (the fall-back folder) behind it. Offscreen; needs a GPU adapter.
include!(concat!(env!("CARGO_MANIFEST_DIR"), "/../../tools/test-support/skip.rs"));


use super::*;
use image::{Rgba, RgbaImage};
use osu_render::{RenderConfig, Renderer};
use osu_skin::{Skin, SkinIndex, SkinOptions};
use std::path::{Path, PathBuf};

fn png(dir: &Path, name: &str, w: u32, h: u32, rgba: [u8; 4]) {
    RgbaImage::from_pixel(w, h, Rgba(rgba)).save(dir.join(name)).unwrap();
}

/// A user skin folder: a white 64 px circle, a solid blue overlay (`overlay`: its size, 1 hides it) and solid white
/// 16 px digits. The skin asks for the overlay above or below the number as `above` says.
fn skin_dir(tag: &str, above: bool, overlay: u32) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("osu-rs-skin-test-{}-{tag}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let ini = format!(
        "[General]\nName: synthetic\nVersion: latest\nHitCircleOverlayAboveNumber: {}\n\n[Colours]\nCombo1: 200,40,40\n\n[Fonts]\nHitCirclePrefix: default\nHitCircleOverlap: 0\n",
        above as u8
    );
    std::fs::write(dir.join("skin.ini"), ini).unwrap();
    png(&dir, "hitcircle.png", 64, 64, [255, 255, 255, 255]);
    png(&dir, "hitcircleoverlay.png", overlay, overlay, [0, 0, 255, 255]);
    // The old judgement pieces, so the classic fall-back's particle pictures are not asked for.
    for n in ["hit0", "hit50", "hit100", "hit300"] {
        png(&dir, &format!("{n}.png"), 8, 8, [255, 255, 255, 255]);
    }
    // An old style spinner, so the classic fall-back's new style one (not drawn yet) is not asked for.
    for n in ["spinner-background", "spinner-circle", "spinner-metre", "spinner-approachcircle"] {
        png(&dir, &format!("{n}.png"), 8, 8, [255, 255, 255, 255]);
    }
    for d in 0..10 {
        png(&dir, &format!("default-{d}.png"), 16, 16, [255, 255, 255, 255]);
    }
    dir
}

/// Renders one circle with the number 8 at the middle of a 128 px window and reads back the picture.
fn frame(tag: &str, above: bool, overlay: u32) -> Option<(Legacy, image::RgbaImage)> {
    let Some(classic) = super::load::classic_dir() else {
        skipped!("no .assets/lazer-classic fall-back folder");
        return None;
    };
    let dir = skin_dir(tag, above, overlay);
    let user = Skin::from_folder(&dir, SkinOptions::default()).unwrap();
    let fallback = Skin::from_folder(&classic, SkinOptions { is_classic_default: true, ..SkinOptions::default() }).unwrap();
    let cfg = RenderConfig { background: [0.0, 0.0, 0.0, 1.0], ..Default::default() };
    let mut r = pollster::block_on(Renderer::new_offscreen(128, 128, cfg)).expect("no usable GPU adapter");
    let index = SkinIndex {
        lazer_version: String::new(),
        files_root: PathBuf::new(),
        selected_skin_id: None,
        selected_skin_found: false,
        settings: [("HitLighting", false), ("BeatmapSkins", false), ("BeatmapColours", false)]
            .into_iter()
            .map(|(k, v)| (k.to_string(), serde_json::Value::Bool(v)))
            .collect(),
        skins: Vec::new(),
    };
    let mut l = super::load::load_skins(&mut r, user, Some(fallback), &index).unwrap();
    l.combo_normalisation = 0.0;
    let accent = l.combo_colour(0, 0, &[]);
    let mut scene = Scene::new();
    scene.set_window_space(true);
    let p = PieceArgs { center: [64.0, 64.0], scale: 1.0, accent, dim: 1.0, alpha: 1.0, hidden: 1.0, fade: 1.0, since_hit: None, hit_animations: true, number: Some(8), kiai: 0.0 };
    let set = l.hit;
    l.circle(&mut scene, &set, &p);
    r.render(&scene).unwrap();
    let img = r.read_pixels().unwrap();
    let _ = std::fs::remove_dir_all(&dir);
    Some((l, img))
}

fn near(a: [u8; 4], b: [u8; 3], tol: i32) -> bool {
    (0..3).all(|i| (a[i] as i32 - b[i] as i32).abs() <= tol)
}

/// The circle picture takes the combo colour; the overlay (blue, no combo tint) and the number (white) are tinted
/// by the dim only, and `HitCircleOverlayAboveNumber` decides which is on top at the centre.
#[test]
fn circle_tint_and_overlay_order() {
    // Overlay 32 px: covers the middle, leaves a ring of the circle picture around it (circle 64 px).
    let Some((l, above)) = frame("above", true, 32) else { return };
    // Ring pixel: only the circle picture, so exactly the combo colour (200,40,40).
    assert!(near(above.get_pixel(64 - 24, 64).0, [200, 40, 40], 2), "ring pixel {:?}", above.get_pixel(40, 64));
    assert!(l.hit.overlay_above_number);
    // Overlay above the number: the blue overlay hides the white digit at the centre.
    assert!(near(above.get_pixel(64, 64).0, [0, 0, 255], 2), "centre with overlay above: {:?}", above.get_pixel(64, 64));

    let Some((l, below)) = frame("below", false, 32) else { return };
    assert!(!l.hit.overlay_above_number);
    // Number above the overlay: the white digit shows at the centre; the blue overlay shows beside it.
    assert!(near(below.get_pixel(64, 64).0, [255, 255, 255], 2), "centre with overlay below: {:?}", below.get_pixel(64, 64));
    assert!(near(below.get_pixel(64 + 10, 64 + 10).0, [0, 0, 255], 2), "overlay beside the digit: {:?}", below.get_pixel(74, 74));
}

/// A 1x1 overlay picture hides the overlay: the circle (combo colour) shows where the overlay was.
#[test]
fn one_by_one_image_hides_its_element() {
    let Some((l, img)) = frame("hidden", true, 1) else { return };
    assert!(l.hit.overlay.is_none_or(|o| o.id.is_none()), "the 1x1 overlay must have no picture");
    // Beside the digit (12.8 px square at the middle) the circle shows in the combo colour, not blue.
    assert!(near(img.get_pixel(64 + 14, 64).0, [200, 40, 40], 2), "{:?}", img.get_pixel(78, 64));
}

/// Without the classic fall-back folder a skin that lacks an element stops with a message that names the element
/// and the command that creates the folder.
#[test]
fn missing_element_without_classic_names_it_and_the_command() {
    let dir = skin_dir("nofallback", true, 32);
    let user = Skin::from_folder(&dir, SkinOptions::default()).unwrap();
    let cfg = RenderConfig { background: [0.0, 0.0, 0.0, 1.0], ..Default::default() };
    let mut r = pollster::block_on(Renderer::new_offscreen(16, 16, cfg)).expect("no usable GPU adapter");
    let index = SkinIndex {
        lazer_version: String::new(),
        files_root: PathBuf::new(),
        selected_skin_id: None,
        selected_skin_found: false,
        settings: Default::default(),
        skins: Vec::new(),
    };
    let e = match super::load::load_skins(&mut r, user, None, &index) {
        Ok(_) => panic!("a skin with only a circle must not load without the fall-back"),
        Err(e) => e,
    };
    let _ = std::fs::remove_dir_all(&dir);
    assert!(e.contains("approachcircle") && e.contains("lazer-resources"), "{e}");
}
