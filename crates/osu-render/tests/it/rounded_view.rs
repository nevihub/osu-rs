//! A scaled frame with rounded corners (lazer's `ScalingContainer`: the sizable container masks with `CornerRadius` 10 once its rectangle is not
//! the whole screen). The frame is drawn into a texture and put on the surface under the framework's masking, so corners and edges are smoothed
//! as the shader smooths any masked drawable.
//!
//! The corner coverage is compared with lazer's own frames, `reference/golden/ui-scaling-corners/<Mode>.t6500.png`:
//!
//! ```text
//! lazer-oracle ui-tree player --only-present --pixels --map reference/maps/linear.osu --skin argon --times 6500 --size 1280x720 \
//!   --scaling <Everything|ExcludeOverlays> --scaling-rect 0.2,0.15,0.6,0.7 -o reference/golden/ui-scaling-corners/<Mode>.json
//! ```
//!
//! a 1280x720 window whose frame fills x 256, y 108, 768 x 504 (whole pixels, so the viewport and the oracle's rectangle agree). Near the top
//! right corner its backdrop and its frame are flat, so the coverage of a pixel is read as how far it is from the backdrop colour towards the
//! frame colour. The radius on the screen is 10 for `Everything` (the root container) and 10 x 0.9375 for `ExcludeOverlays` (that container
//! lies in the root's `DrawSizePreservingFillContainer`, 1024 x 768 at 1280 x 720): the fit of the corner arc to the oracle's pixels.

use osu_render::{gpu_memory, rgb8, tessellate_slider, Scene, SliderId};
use crate::common::renderer_sized;

const VIEW: [f32; 4] = [256.0, 108.0, 768.0, 504.0];
const BACK: [f32; 3] = [24.0, 18.0, 16.0];
const FRONT: [f32; 3] = [12.0, 45.0, 59.0];

fn px(img: &image::RgbaImage, x: u32, y: u32) -> [f32; 3] {
    let p = img.get_pixel(x, y).0;
    [f32::from(p[0]), f32::from(p[1]), f32::from(p[2])]
}

/// How far `p` is from `back` towards `front`, on the channel where they differ most.
fn coverage(p: [f32; 3], back: [f32; 3], front: [f32; 3]) -> f32 {
    let k = (0..3).max_by(|&a, &b| (front[a] - back[a]).abs().total_cmp(&(front[b] - back[b]).abs())).unwrap();
    (p[k] - back[k]) / (front[k] - back[k])
}

fn render(radius: f32) -> image::RgbaImage {
    render_in(VIEW, radius)
}

fn render_in(view: [f32; 4], radius: f32) -> image::RgbaImage {
    let mut r = renderer_sized(1280, 720);
    let mut under = Scene::new();
    under.set_window_space(true);
    under.rect([0.0, 0.0], [1280.0, 720.0], [BACK[0] / 255.0, BACK[1] / 255.0, BACK[2] / 255.0, 1.0]);
    let mut s = Scene::new();
    s.view = Some(view);
    s.corner_radius = radius;
    s.set_window_space(true);
    // the content overhangs the frame, as lazer's does (a child past the masked container): only the mask shades the edge
    s.rect([-8.0, -8.0], [view[2] + 16.0, view[3] + 16.0], [FRONT[0] / 255.0, FRONT[1] / 255.0, FRONT[2] / 255.0, 1.0]);
    s.under = Some(Box::new(under));
    r.render(&s).unwrap();
    r.read_pixels().unwrap()
}

/// No radius: the frame is a plain rectangle (the control).
#[test]
fn without_a_radius_the_corners_are_square() {
    let img = render(0.0);
    assert_eq!(px(&img, 256, 108), FRONT);
    assert_eq!(px(&img, 1023, 611), FRONT);
    assert_eq!(px(&img, 255, 108), BACK);
}

/// PROVEN against the oracle (if its golden exists): the coverage of the 14 x 14 pixels at the top right corner is lazer's within 0.1 (one 8-bit
/// step of the 27 to 43 levels between backdrop and frame is 0.04), for both container modes.
#[test]
fn corner_coverage_matches_lazer() {
    for (mode, radius) in [("Everything", 10.0f32), ("ExcludeOverlays", 10.0 * 0.9375)] {
        let golden = crate::common::manifest_dir().join(format!("../../reference/golden/ui-scaling-corners/{mode}.t6500.png"));
        if !golden.exists() {
            eprintln!("SKIPPED: {} is missing (see this file's header)", golden.display());
            assert!(std::env::var_os("OSU_RS_ALLOW_SKIP").is_some_and(|v| v == "1"), "the golden is missing; set OSU_RS_ALLOW_SKIP=1 to skip");
            return;
        }
        let lazer = image::open(golden).unwrap().to_rgba8();
        let ours = render(radius);
        // the oracle's backdrop and frame next to its top right corner (flat there)
        let (back, front) = (px(&lazer, 1030, 100), px(&lazer, 1005, 125));
        assert!((back[2] - BACK[2]).abs() <= 1.0 && (front[2] - FRONT[2]).abs() <= 1.0, "{mode}: the oracle's colours near the corner: {back:?} {front:?}");
        let mut worst = (0.0f32, String::new());
        let mut partial = 0;
        let x1 = (VIEW[0] + VIEW[2]) as u32;
        // the frame's last column and first row are half covered, as the shader's blend range makes them
        for dy in 0..14 {
            for dx in 0..14 {
                let (x, y) = (x1 - 14 + dx, VIEW[1] as u32 + dy);
                let theirs = coverage(px(&lazer, x, y), back, front);
                let mine = coverage(px(&ours, x, y), BACK, FRONT);
                partial += u32::from(mine > 0.05 && mine < 0.95);
                let d = (theirs - mine).abs();
                if d > worst.0 {
                    worst = (d, format!("top right ({x}, {y}): lazer {theirs:.3}, ours {mine:.3}"));
                }
            }
        }
        assert!(partial >= 6, "{mode}: the corner is smoothed: {partial} partly covered pixels");
        assert!(worst.0 <= 0.1, "{mode}: corner coverage differs from lazer by {:.3} at {}", worst.0, worst.1);
        // the straight edges: one pixel of half coverage, then the frame (the shader's blend range of 1 puts the pixel centre half a pixel inside)
        for (x, y) in [(400, 108), (400, 611), (256, 300), (1023, 300)] {
            let c = coverage(px(&ours, x, y), BACK, FRONT);
            assert!((c - 0.5).abs() < 0.05, "edge pixel ({x}, {y}) has coverage {c}");
        }
        assert_eq!(px(&ours, 400, 109), FRONT);
        assert_eq!(px(&ours, 1022, 300), FRONT);
        assert_eq!(px(&ours, 400, 107), BACK);
    }
}

/// PROVEN against the oracle (if its golden exists): a frame whose top is at y = 71.28 (lazer's `ScalingContainer` at position 0.33 x 0.3 of
/// 720; the corner is not rounded to a whole pixel) shades its edge rows as lazer does: the first row is 0.22 covered and the one above none (the bottom edge lies over the busy backdrop and is not compared), the
/// shader's coverage is the pixel centre's distance inside the edge). Two oracle runs gave identical frames.
///
/// ```text
/// lazer-oracle ui-tree player --only-present --pixels --map reference/maps/linear.osu --skin argon --times 6500 --size 1280x720 \
///   --scaling <Everything|ExcludeOverlays> --scaling-rect 0.2,0.1,0.6,0.7 -o reference/golden/ui-scaling-frac/<Mode>.json
/// ```
#[test]
fn fractional_frame_edges_match_lazer() {
    let golden = crate::common::manifest_dir().join("../../reference/golden/ui-scaling-frac/Everything.t6500.png");
    if !golden.exists() {
        eprintln!("SKIPPED: {} is missing (see this test's doc)", golden.display());
        assert!(std::env::var_os("OSU_RS_ALLOW_SKIP").is_some_and(|v| v == "1"), "the golden is missing; set OSU_RS_ALLOW_SKIP=1 to skip");
        return;
    }
    let lazer = image::open(golden).unwrap().to_rgba8();
    let ours = render_in([256.0, 71.28, 768.0, 504.0], 10.0);
    let mut worst = (0.0f32, String::new());
    let mut n = 0;
    // away from the corners; the oracle's frame is not flat, so each column is read against its own backdrop and frame pixels
    for x in (300..980).step_by(20) {
        for (y, back_row, front_row) in [(70, 68, 74), (71, 68, 74), (72, 68, 74)] {
            let (back, front) = (px(&lazer, x, back_row), px(&lazer, x, front_row));
            if (0..3).map(|k| (front[k] - back[k]).abs()).fold(0.0, f32::max) < 20.0 {
                continue;
            }
            n += 1;
            let theirs = coverage(px(&lazer, x, y), back, front);
            let mine = coverage(px(&ours, x, y), BACK, FRONT);
            let d = (theirs - mine).abs();
            if d > worst.0 {
                worst = (d, format!("({x}, {y}): lazer {theirs:.3}, ours {mine:.3}"));
            }
        }
    }
    assert!(n >= 20, "only {n} edge samples had contrast");
    assert!(worst.0 <= 0.08, "edge coverage differs from lazer by {:.3} at {}", worst.0, worst.1);
    let c = coverage(px(&ours, 600, 71), BACK, FRONT);
    assert!((c - 0.22).abs() < 0.05, "first row coverage {c}");
}

/// The frame texture's depth attachment is made only for slider work: a rounded frame without sliders allocates
/// none, preparing a slider mesh makes the surface-sized and frame-sized attachments, and a frame without scaling
/// releases the frame's.
#[test]
fn rounded_depth_is_made_only_for_an_offscreen_slider_pass() {
    const V2: [f32; 4] = [64.0, 48.0, 512.0, 384.0];
    let base = gpu_memory().depth;
    let mut r = renderer_sized(640, 480);
    assert_eq!(gpu_memory().depth, base, "constructing a renderer allocates no depth");
    let mut plain = Scene::new();
    plain.view = Some(V2);
    plain.corner_radius = 10.0;
    plain.set_window_space(true);
    r.render(&plain).unwrap();
    assert_eq!(gpu_memory().depth, base, "a rounded frame without sliders allocates no frame depth");
    let path: Vec<[f32; 2]> = (0..40).map(|i| [40.0 + i as f32 * 10.0, 100.0 + (i as f32 * 0.3).sin() * 40.0]).collect();
    r.add_slider_meshes([(SliderId(0), tessellate_slider(&path))]);
    assert_eq!(gpu_memory().depth, base + 640 * 480 * 4 + 512 * 384 * 4, "preparing meshes makes both attachments");
    let mut sliders = Scene::new();
    sliders.view = Some(V2);
    sliders.corner_radius = 10.0;
    sliders.set_window_space(true);
    sliders.slider_body_cached(SliderId(0), 25.0, rgb8(255, 255, 255), rgb8(40, 80, 200), 0.15, 1.0, 0.0, 1.0);
    r.render(&sliders).unwrap();
    assert_eq!(gpu_memory().depth, base + 640 * 480 * 4 + 512 * 384 * 4, "the offscreen slider pass reuses them");
    assert!(r.read_pixels().is_ok());
    r.render(&Scene::new()).unwrap();
    assert_eq!(gpu_memory().depth, base + 640 * 480 * 4, "an unrounded frame releases the frame depth");
    drop(r);
    assert_eq!(gpu_memory().depth, base, "dropping the renderer releases the rest");
}

/// The frame texture holds only the view's whole pixels, so the scissor of the pass drawn into it must stay inside
/// it for any fractional rectangle (a float rounding of the bottom edge once asked for one row more than the
/// texture has, which wgpu refuses: Everything scaling, height 30 %, position 50 % at 720p).
#[test]
fn fractional_views_never_scissor_past_the_frame_texture() {
    let mut r = renderer_sized(1280, 720);
    for i in 0..60u32 {
        let f = i as f32;
        let h = 216.0 + f * 0.000_015;
        let view = [100.0 + f * 0.37, (720.0 - h) * 0.5 + f * 0.013, 500.0 + f * 0.11, h];
        let mut s = Scene::new();
        s.view = Some(view);
        s.corner_radius = 10.0;
        s.set_window_space(true);
        s.rect([0.0, 0.0], [view[2], view[3]], [0.2, 0.4, 0.6, 1.0]);
        r.render(&s).unwrap();
    }
}
