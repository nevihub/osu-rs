//! Export docs/brand/logo.svg as a 256 px transparent logo.png, then run
//! `cargo run -p osu-app --example make_icon` to refresh the window, executable and installer icons.

const SIZES: &[u32] = &[16, 32, 48, 256];

fn rgba(size: u32) -> Vec<u8> {
    let mut logo = image::load_from_memory(include_bytes!("../../../docs/brand/logo.png")).expect("project logo").into_rgba8();
    assert_eq!(logo.dimensions(), (256, 256));
    // The exposed edge of the cog is white. Extend it under transparent pixels to avoid dark fringes when filtering.
    for pixel in logo.pixels_mut() {
        if pixel[3] == 0 {
            *pixel = image::Rgba([255, 255, 255, 0]);
        }
    }
    image::imageops::thumbnail(&logo, size, size).into_raw()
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
    std::fs::write(dir.join("icon.ico"), ico_bytes(SIZES)).expect("write icon.ico");
    std::fs::write(dir.join("icon64.png"), png_bytes(64)).expect("write icon64.png");
    // Ignored if stdout is closed: `println!` would panic here (see `console::out_line` in the library).
    use std::io::Write as _;
    let _ = writeln!(std::io::stdout(), "wrote {}", dir.display());
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn committed_icons_match_project_logo() {
        let dir = manifest_dir().join("assets");
        let window = image::open(dir.join("icon64.png")).unwrap().into_rgba8();
        assert_eq!(window.dimensions(), (64, 64));
        assert!(window.into_raw() == rgba(64), "stale window icon");
        let ico = std::fs::read(dir.join("icon.ico")).unwrap();
        assert_eq!(&ico[..6], &[0, 0, 1, 0, 4, 0]);
        for (entry, &size) in ico[6..].chunks_exact(16).zip(SIZES) {
            let offset = u32::from_le_bytes(entry[12..16].try_into().unwrap()) as usize;
            let len = u32::from_le_bytes(entry[8..12].try_into().unwrap()) as usize;
            let frame = image::load_from_memory(&ico[offset..offset + len]).unwrap().into_rgba8();
            assert_eq!(frame.dimensions(), (size, size));
            assert!(frame.into_raw() == rgba(size), "stale {size}px icon");
        }
    }
}

fn manifest_dir() -> std::path::PathBuf {
    std::env::var_os("CARGO_MANIFEST_DIR").map_or_else(|| std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")), std::path::PathBuf::from)
}
