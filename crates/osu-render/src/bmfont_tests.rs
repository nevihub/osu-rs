use super::*;

/// A minimal binary BMFont (version 3): info, common and chars blocks.
fn tiny_bin() -> Vec<u8> {
    let mut b = b"BMF\x03".to_vec();
    let mut block = |kind: u8, data: &[u8]| {
        b.push(kind);
        b.extend_from_slice(&(data.len() as u32).to_le_bytes());
        b.extend_from_slice(data);
    };
    block(1, &[(-20i16).to_le_bytes(), [0; 2]].concat());
    block(2, &[20i16.to_le_bytes(), 16i16.to_le_bytes()].concat());
    // One 20-byte char record: id 65, x 1, y 2, w 8, h 9, xoffset 0, yoffset 1, xadvance 10, page 0, channel 0.
    let mut c = Vec::new();
    c.extend_from_slice(&65u32.to_le_bytes());
    for v in [1u16, 2, 8, 9, 0, 1, 10] {
        c.extend_from_slice(&v.to_le_bytes());
    }
    c.resize(20, 0);
    block(4, &c);
    b
}

fn page_png(w: u32, h: u32) -> Vec<u8> {
    let img = image::GrayAlphaImage::from_fn(w, h, |x, y| image::LumaA([(x * 7) as u8, ((x * 31 + y * 17) % 256) as u8]));
    let mut out = std::io::Cursor::new(Vec::new());
    img.write_to(&mut out, image::ImageFormat::Png).unwrap();
    out.into_inner()
}

/// The pictures `decode` makes are the ones the old single-thread `load` made: the page and three Lanczos
/// reductions, every colour channel but alpha set to 255.
#[test]
fn decode_makes_the_same_levels_as_the_old_load() {
    let png = page_png(37, 21);
    let data = BmFontData::decode(&tiny_bin(), &png).expect("decodes");
    let page = image::load_from_memory(&png).unwrap().to_rgba8();
    let (w, h) = page.dimensions();
    assert_eq!(data.levels.iter().map(|l| l.0).collect::<Vec<_>>(), [1.0, 0.5, 0.25, 0.125]);
    for (scale, lw, lh, px) in &data.levels {
        let (ew, eh) = (((w as f32 * scale).round() as u32).max(1), ((h as f32 * scale).round() as u32).max(1));
        assert_eq!((*lw, *lh), (ew, eh));
        let mut expect = if *scale == 1.0 { page.clone() } else { image::imageops::resize(&page, ew, eh, image::imageops::FilterType::Lanczos3) };
        for p in expect.pixels_mut() {
            p.0[..3].fill(255);
        }
        assert_eq!(px.white().as_slice(), expect.as_raw().as_slice(), "level {scale}");
    }
    assert!(data.metrics.has('A'));
}

#[test]
fn decode_rejects_bad_input() {
    assert!(BmFontData::decode(b"nope", &page_png(4, 4)).is_none());
    assert!(BmFontData::decode(&tiny_bin(), b"not a png").is_none());
}
