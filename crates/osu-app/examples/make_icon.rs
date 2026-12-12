//! Writes `crates/osu-app/assets/icon.ico` (16, 32, 48 and 256 px) and `assets/icon64.png` (the window icon, lossless).
//! The app's own icon: a pink cog with three spinner arcs and a white centre on a dark disc, drawn here (no osu! art).
//! Sizes under 24 px leave out the arcs, which would blur into the disc. `cargo run -p osu-app --example make_icon`;
//! `cargo test -p osu-app --example make_icon` checks the committed PNG still matches the drawing.

use std::f32::consts::{PI, TAU};

const DISC: [f32; 3] = [0.11, 0.07, 0.15];
const PINK: [f32; 3] = [1.0, 0.40, 0.67];
const WHITE: [f32; 3] = [1.0, 1.0, 1.0];

/// The drawing, in units where the icon spans -100..100 on each axis: the colour at (x, y), or `None` outside it.
fn colour_at(x: f32, y: f32, arcs: bool) -> Option<[f32; 3]> {
    const TEETH: f32 = 14.0;
    const OUTER: f32 = 96.0; // tooth tips
    const ROOT: f32 = 84.0; // between the teeth
    const HOLE: f32 = 70.0; // the dark disc inside the cog
    let r = (x * x + y * y).sqrt();
    let a = y.atan2(x);
    // Distance from the nearest tooth centre, as a fraction of one tooth step (0 at the centre, 0.5 halfway between).
    let step = TAU / TEETH;
    let f = ((a + PI / 2.0).rem_euclid(step) / step - 0.5).abs();
    let edge = if f >= 0.31 {
        ROOT
    } else if f <= 0.20 {
        OUTER
    } else {
        OUTER + (ROOT - OUTER) * (f - 0.20) / 0.11
    };
    if r > edge {
        return None;
    }
    if r > HOLE {
        return Some(PINK);
    }
    let dot = if arcs { 14.0 } else { 26.0 };
    if r <= dot {
        return Some(WHITE);
    }
    if arcs {
        // Three arcs of radius 52 and width 12 with round ends, each from the top (-90 degrees) to -30 degrees, turned by
        // 0, 120 and 240 degrees.
        for k in 0..3 {
            let turn = k as f32 * TAU / 3.0;
            let (s, c) = (-turn).sin_cos();
            let (rx, ry) = (x * c - y * s, x * s + y * c);
            let ang = ry.atan2(rx);
            let (a0, a1) = (-PI / 2.0, -PI / 6.0);
            let on_band = (r - 52.0).abs() <= 6.0 && ang >= a0 && ang <= a1;
            let cap = |t: f32| ((rx - 52.0 * t.cos()).powi(2) + (ry - 52.0 * t.sin()).powi(2)).sqrt() <= 6.0;
            if on_band || cap(a0) || cap(a1) {
                return Some(WHITE);
            }
        }
    }
    Some(DISC)
}

/// Straight-alpha RGBA of the icon at `size` x `size` pixels (4 x 4 samples per pixel for smooth edges).
pub fn rgba(size: u32) -> Vec<u8> {
    const N: u32 = 4;
    let s = size as f32;
    let arcs = size >= 24;
    let mut out = Vec::with_capacity((size * size * 4) as usize);
    for y in 0..size {
        for x in 0..size {
            let (mut a, mut c) = (0.0f32, [0.0f32; 3]);
            for sy in 0..N {
                for sx in 0..N {
                    let px = ((x as f32 + (sx as f32 + 0.5) / N as f32) / s - 0.5) * 200.0;
                    let py = ((y as f32 + (sy as f32 + 0.5) / N as f32) / s - 0.5) * 200.0;
                    let Some(col) = colour_at(px, py, arcs) else { continue };
                    a += 1.0;
                    for i in 0..3 {
                        c[i] += col[i];
                    }
                }
            }
            let n = (N * N) as f32;
            let k = if a > 0.0 { 255.0 / a } else { 0.0 };
            out.extend_from_slice(&[(c[0] * k) as u8, (c[1] * k) as u8, (c[2] * k) as u8, (a / n * 255.0).round() as u8]);
        }
    }
    out
}

/// An .ico file holding `sizes` as PNG pictures.
pub fn ico_bytes(sizes: &[u32]) -> Vec<u8> {
    let pngs: Vec<Vec<u8>> = sizes
        .iter()
        .map(|&n| png_bytes(n))
        .collect();
    let mut out = vec![0, 0, 1, 0];
    out.extend_from_slice(&(sizes.len() as u16).to_le_bytes());
    let mut offset = 6 + 16 * sizes.len() as u32;
    for (&n, png) in sizes.iter().zip(&pngs) {
        let b = if n >= 256 { 0 } else { n as u8 };
        out.extend_from_slice(&[b, b, 0, 0, 1, 0, 32, 0]);
        out.extend_from_slice(&(png.len() as u32).to_le_bytes());
        out.extend_from_slice(&offset.to_le_bytes());
        offset += png.len() as u32;
    }
    for p in &pngs {
        out.extend_from_slice(p);
    }
    out
}

fn png_bytes(size: u32) -> Vec<u8> {
    let mut buf = Vec::new();
    let enc = image::codecs::png::PngEncoder::new(&mut buf);
    image::ImageEncoder::write_image(enc, &rgba(size), size, size, image::ExtendedColorType::Rgba8).expect("png encode");
    buf
}

fn main() {
    let dir = manifest_dir().join("assets");
    std::fs::create_dir_all(&dir).expect("assets dir");
    std::fs::write(dir.join("icon.ico"), ico_bytes(&[16, 32, 48, 256])).expect("write icon.ico");
    std::fs::write(dir.join("icon64.png"), png_bytes(64)).expect("write icon64.png");
    // Ignored if stdout is closed: `println!` would panic here (see `console::out_line` in the library).
    use std::io::Write as _;
    let _ = writeln!(std::io::stdout(), "wrote {}", dir.display());
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cog_is_pink_centre_is_white_corner_is_clear() {
        let n = 200usize;
        let v = rgba(n as u32);
        let px = |x: usize, y: usize| {
            let i = (y * n + x) * 4;
            [v[i], v[i + 1], v[i + 2], v[i + 3]]
        };
        assert_eq!(px(0, 0)[3], 0, "corner");
        assert_eq!(px(100, 100), [255, 255, 255, 255], "centre dot");
        let rim = px(100, 100 - 77); // the pink band inside the teeth
        assert!(rim[0] > 240 && rim[1] < 120, "pink band {rim:?}");
        let disc = px(100 + 30, 100 + 30);
        assert!(disc[0] < 60 && disc[3] == 255, "dark disc {disc:?}");
    }

    #[test]
    fn committed_window_png_is_the_drawing() {
        let png = std::fs::read(manifest_dir().join("assets/icon64.png")).unwrap();
        let img = image::load_from_memory(&png).unwrap().to_rgba8();
        assert_eq!((img.width(), img.height()), (64, 64));
        assert!(img.into_raw() == rgba(64), "assets/icon64.png is stale: run the make_icon example");
    }

    #[test]
    fn ico_has_four_entries() {
        let b = ico_bytes(&[16, 32, 48, 256]);
        assert_eq!(&b[..6], &[0, 0, 1, 0, 4, 0]);
    }
}

fn manifest_dir() -> std::path::PathBuf {
    std::env::var_os("CARGO_MANIFEST_DIR").map_or_else(|| std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")), std::path::PathBuf::from)
}
