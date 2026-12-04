//! The app's own icon: a pink ring on a dark disc, drawn here (no osu! art). `examples/make_icon.rs` writes the .ico
//! the exe embeds (`build.rs`); the window takes the same picture from [`rgba`].

const DISC: [f32; 3] = [0.11, 0.07, 0.15];
const RING: [f32; 3] = [1.0, 0.40, 0.67];

/// Straight-alpha RGBA of the icon at `size` x `size` pixels (4 x 4 samples per pixel for smooth edges).
pub fn rgba(size: u32) -> Vec<u8> {
    const N: u32 = 4;
    let s = size as f32;
    let mut out = Vec::with_capacity((size * size * 4) as usize);
    for y in 0..size {
        for x in 0..size {
            let (mut a, mut c) = (0.0f32, [0.0f32; 3]);
            for sy in 0..N {
                for sx in 0..N {
                    let px = (x as f32 + (sx as f32 + 0.5) / N as f32) / s - 0.5;
                    let py = (y as f32 + (sy as f32 + 0.5) / N as f32) / s - 0.5;
                    let d = (px * px + py * py).sqrt();
                    let col = if d > 0.47 {
                        continue;
                    } else if (0.24..=0.36).contains(&d) {
                        RING
                    } else {
                        DISC
                    };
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

/// The window icon, or `None` when winit refuses it.
pub fn window_icon() -> Option<winit::window::Icon> {
    winit::window::Icon::from_rgba(rgba(64), 64, 64).ok()
}

/// An .ico file holding `sizes` as PNG pictures.
pub fn ico_bytes(sizes: &[u32]) -> Vec<u8> {
    let pngs: Vec<Vec<u8>> = sizes
        .iter()
        .map(|&n| {
            let mut buf = Vec::new();
            let enc = image::codecs::png::PngEncoder::new(&mut buf);
            image::ImageEncoder::write_image(enc, &rgba(n), n, n, image::ExtendedColorType::Rgba8).expect("png encode");
            buf
        })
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ring_is_pink_centre_is_dark_corner_is_clear() {
        let n = 64usize;
        let px = |x: usize, y: usize| {
            let v = rgba(n as u32);
            let i = (y * n + x) * 4;
            [v[i], v[i + 1], v[i + 2], v[i + 3]]
        };
        assert_eq!(px(0, 0)[3], 0);
        assert_eq!(px(32, 32)[3], 255);
        assert!(px(32, 32)[0] < 60);
        assert!(px(32 + 19, 32)[0] > 240);
    }

    #[test]
    fn ico_has_four_entries() {
        let b = ico_bytes(&[16, 32, 48, 256]);
        assert_eq!(&b[..6], &[0, 0, 1, 0, 4, 0]);
    }
}
