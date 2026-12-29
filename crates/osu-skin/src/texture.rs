//! Decoded skin images.

use image::imageops::FilterType;
use std::io::Cursor;
use std::sync::Arc;

/// lazer: LegacySkin.STABLE_MAGIC_SCALE_FACTOR. Cursor, cursormiddle, cursortrail and star2 textures are
/// drawn at `1.6 x` (lazer multiplies their `ScaleAdjust` by it: `ScaleAdjust *= 1.6`, i.e. the display size
/// becomes `pixels / (scale * 1.6)`).
pub const STABLE_MAGIC_SCALE_FACTOR: f32 = 1.6;

/// lazer: MaxDimensionLimitedTextureLoaderStore.max_supported_texture_size
const MAX_TEXTURE_SIZE: u32 = 8192;

/// The most pixels a skin image may claim in its header before it is refused without decoding: 8192x8192, exactly
/// the largest texture lazer's resize can produce (256 MiB of RGBA). A header claiming more would be fully decoded
/// (the image crate's default allows a 512 MiB allocation) only to be shrunk to at most this, so refusing it bounds
/// the decode to what can sensibly be held. Per-axis oversize with few enough pixels in all (a 9000x10 banner) still
/// decodes and is resized below, as lazer does.
const MAX_DECODE_PIXELS: u64 = MAX_TEXTURE_SIZE as u64 * MAX_TEXTURE_SIZE as u64;

/// One decoded image of a skin.
///
/// Pixels are **straight (not pre-multiplied) alpha**, 8 bits per channel, RGBA, row by row from the top.
/// `scale` is lazer's `Texture.ScaleAdjust`: 2 when the file was an `@2x` file, else 1.
/// What lazer calls the texture's `Width`/`Height` is `width`/`height` here (pixels); the size it draws
/// with is [`Texture::display_width`] / [`Texture::display_height`] (pixels divided by `scale`).
#[derive(Debug, Clone, PartialEq)]
pub struct Texture {
    /// The component name that was asked for (for example `hitcircle`).
    pub name: String,
    /// The skin file that was used, as the skin lists it (for example `hitcircle@2x.png`).
    pub file: String,
    /// Which loaded skin supplied the file (unique per `Skin` in this process; 0 for pictures made elsewhere):
    /// two skins of one stack can list the same file name with different pixels.
    pub source: u32,
    pub width: u32,
    pub height: u32,
    /// 1.0 or 2.0 (`@2x` file). lazer: `Texture.ScaleAdjust`.
    pub scale: f32,
    /// `width * height * 4` bytes, straight alpha. Shared, so a picture the cache holds can be handed
    /// to a reader (the HUD, the playfield) without copying its pixels again.
    pub rgba: Arc<[u8]>,
}

impl Texture {
    /// lazer: `Texture.DisplayWidth`.
    pub fn display_width(&self) -> f32 {
        self.width as f32 / self.scale
    }
    /// lazer: `Texture.DisplayHeight`.
    pub fn display_height(&self) -> f32 {
        self.height as f32 / self.scale
    }
    /// A 1x1 image. Skins use these to hide an element on purpose; lazer does not treat them specially
    /// (they count as "found", so the classic skin is not consulted and the element draws as nothing).
    pub fn is_placeholder(&self) -> bool {
        self.width == 1 && self.height == 1
    }

    /// lazer: LegacySkinExtensions.WithMaximumSize. `max` is in display units (lazer's `OBJECT_DIMENSIONS` etc.).
    /// Returns the texture unchanged when it already fits, else a centred crop (same `scale`).
    pub fn with_max_size(&self, max: (f32, f32)) -> Texture {
        if self.display_width() <= max.0 && self.display_height() <= max.1 {
            return self.clone();
        }
        let (mx, my) = (max.0 * self.scale, max.1 * self.scale);
        // Importantly, check per-axis for the minimum dimension to avoid inflating weird aspect ratios.
        let new_w = (self.width as f32).min(mx);
        let new_h = (self.height as f32).min(my);
        let rx = self.width as f32 / 2.0 - new_w / 2.0;
        let ry = self.height as f32 / 2.0 - new_h / 2.0;
        // lazer: RectangleF -> RectangleI is the axis-aligned box: floor of the minimum, ceil of the maximum.
        let x0 = rx.floor() as i64;
        let y0 = ry.floor() as i64;
        let x1 = (rx + new_w).ceil() as i64;
        let y1 = (ry + new_h).ceil() as i64;
        let (x0, y0) = (x0.max(0) as u32, y0.max(0) as u32);
        let (x1, y1) = ((x1.max(0) as u32).min(self.width), (y1.max(0) as u32).min(self.height));
        let (w, h) = (x1.saturating_sub(x0), y1.saturating_sub(y0));
        let mut rgba = Vec::with_capacity((w * h * 4) as usize);
        // (a picture without its pixels, see `Skin::drop_pixels`, crops to one without them)
        for y in (y0..y0 + h).filter(|_| !self.rgba.is_empty()) {
            let s = ((y * self.width + x0) * 4) as usize;
            rgba.extend_from_slice(&self.rgba[s..s + (w * 4) as usize]);
        }
        Texture { name: self.name.clone(), file: self.file.clone(), source: self.source, width: w, height: h, scale: self.scale, rgba: Arc::from(rgba.into_boxed_slice()) }
    }
}

/// Decodes PNG or JPEG bytes to straight-alpha RGBA8. `None` when the bytes are not a readable image
/// (lazer: TextureLoaderStore.Get swallows the failure and reports no texture).
///
/// lazer: MaxDimensionLimitedTextureLoaderStore: an image wider or taller than 8192 is resized so that each
/// side is at most 8192 (each axis clamped on its own, aspect ratio not kept). An image claiming more than
/// 8192x8192 pixels in all is refused from its header instead (see `MAX_DECODE_PIXELS`): lazer would decode it
/// whole before resizing, which no skin image sensibly needs.
/// shortcut: lazer resizes with ImageSharp's default bicubic; this uses Catmull-Rom (the same kernel), the pixels
/// of such huge images may differ in the last digit; upgrade when a skin with a >8192 px image matters.
pub(crate) fn decode(bytes: impl AsRef<[u8]>) -> Option<(u32, u32, Arc<[u8]>)> {
    use image::ImageDecoder;

    let mut reader = image::ImageReader::new(Cursor::new(bytes.as_ref())).with_guessed_format().ok()?;
    let mut limits = image::Limits::default();
    limits.max_alloc = Some(512 * 1024 * 1024);
    reader.limits(limits.clone());
    let mut decoder = reader.into_decoder().ok()?;
    let (w, h) = decoder.dimensions();
    if w == 0 || h == 0 || u64::from(w) * u64::from(h) > MAX_DECODE_PIXELS {
        return None;
    }
    // Keep ImageReader::decode's allocation limit, including the output buffer.
    limits.reserve(decoder.total_bytes()).ok()?;
    decoder.set_limits(limits).ok()?;
    if decoder.color_type() == image::ColorType::Rgba8 && w <= MAX_TEXTURE_SIZE && h <= MAX_TEXTURE_SIZE {
        // A regular RGBA skin picture needs neither conversion nor resizing. Decode
        // into the shared slice so a large banner never needs two full pixel buffers.
        let mut rgba: Arc<[u8]> = std::iter::repeat_n(0, decoder.total_bytes() as usize).collect();
        decoder.read_image(Arc::get_mut(&mut rgba)?).ok()?;
        return Some((w, h, rgba));
    }
    let img = image::DynamicImage::from_decoder(decoder).ok()?;
    drop(bytes);
    let mut rgba = img.into_rgba8();
    let (w, h) = rgba.dimensions();
    if w == 0 || h == 0 {
        return None;
    }
    if w > MAX_TEXTURE_SIZE || h > MAX_TEXTURE_SIZE {
        rgba = image::imageops::resize(&rgba, w.min(MAX_TEXTURE_SIZE), h.min(MAX_TEXTURE_SIZE), FilterType::CatmullRom);
    }
    let (w, h) = rgba.dimensions();
    Some((w, h, rgba.into_raw().into()))
}

#[cfg(test)]
mod tests {
    use super::decode;
    use std::io::Cursor;
    use std::time::Instant;

    fn crc32(bytes: &[u8]) -> u32 {
        let mut crc = 0xFFFF_FFFFu32;
        for &b in bytes {
            crc ^= u32::from(b);
            for _ in 0..8 {
                crc = if crc & 1 != 0 { (crc >> 1) ^ 0xEDB8_8320 } else { crc >> 1 };
            }
        }
        !crc
    }

    /// A PNG signature and IHDR claiming `w`x`h`, and nothing after it.
    fn png_header_only(w: u32, h: u32) -> Vec<u8> {
        let mut v = vec![137, 80, 78, 71, 13, 10, 26, 10];
        let mut chunk = vec![0, 0, 0, 13];
        chunk.extend(b"IHDR");
        chunk.extend(w.to_be_bytes());
        chunk.extend(h.to_be_bytes());
        chunk.extend([8, 6, 0, 0, 0]);
        chunk.extend(crc32(&chunk[4..]).to_be_bytes());
        v.extend(chunk);
        v
    }

    #[test]
    fn a_header_only_png_claiming_60000x60000_is_refused_fast() {
        let bytes = png_header_only(60_000, 60_000);
        let t = Instant::now();
        assert_eq!(decode(&bytes), None);
        assert!(t.elapsed() < std::time::Duration::from_secs(5), "took {:?}", t.elapsed());
    }

    #[test]
    fn a_wide_but_small_image_still_decodes_and_is_clamped_per_axis() {
        let img = image::DynamicImage::ImageRgba8(image::ImageBuffer::from_pixel(9_000, 4, image::Rgba([9, 8, 7, 255])));
        let mut bytes = Vec::new();
        img.write_to(&mut Cursor::new(&mut bytes), image::ImageFormat::Png).unwrap();
        let (w, h, rgba) = decode(&bytes).expect("a 9000x4 image decodes and is clamped to 8192 wide");
        assert_eq!((w, h), (8192, 4));
        assert_eq!(rgba.len(), 8192 * 4 * 4);
    }

    #[test]
    fn a_small_image_decodes_at_its_size() {
        let img = image::DynamicImage::ImageRgba8(image::ImageBuffer::from_pixel(3, 2, image::Rgba([1, 2, 3, 255])));
        let mut bytes = Vec::new();
        img.write_to(&mut Cursor::new(&mut bytes), image::ImageFormat::Png).unwrap();
        assert_eq!(decode(&bytes).map(|(w, h, rgba)| (w, h, rgba.len())), Some((3, 2, 3 * 2 * 4)));
    }

    #[test]
    fn an_incomplete_rgba_image_never_returns_a_partially_filled_texture() {
        let pic = image::RgbaImage::from_fn(23, 11, |x, y| image::Rgba([x as u8, 2, y as u8, 255]));
        let mut bytes = Cursor::new(Vec::new());
        pic.write_to(&mut bytes, image::ImageFormat::Png).unwrap();
        let mut bytes = bytes.into_inner();
        let idat = bytes.windows(4).position(|v| v == b"IDAT").unwrap();
        bytes.truncate(idat + 6);
        assert!(decode(bytes).is_none());
    }

    #[test]
    fn grayscale_alpha_high_depth_and_jpeg_keep_the_decoder_conversion() {
        let pic = image::DynamicImage::ImageRgba8(image::RgbaImage::from_fn(13, 7, |x, y| {
            image::Rgba([x as u8 * 15, 31, y as u8 * 24, (x + y) as u8 * 9])
        }));
        for (img, format) in [
            (image::DynamicImage::ImageLumaA8(pic.to_luma_alpha8()), image::ImageFormat::Png),
            (image::DynamicImage::ImageRgba16(pic.to_rgba16()), image::ImageFormat::Png),
            (image::DynamicImage::ImageRgb8(pic.to_rgb8()), image::ImageFormat::Jpeg),
        ] {
            let mut bytes = Cursor::new(Vec::new());
            img.write_to(&mut bytes, format).unwrap();
            let expected = image::load_from_memory(bytes.get_ref()).unwrap().into_rgba8();
            let (w, h, pixels) = decode(bytes.into_inner()).unwrap();
            assert_eq!((w, h), expected.dimensions());
            assert_eq!(&*pixels, expected.as_raw());
        }
    }

    #[test]
    fn decoding_keeps_the_exact_pixels_of_rgba_and_rgb_pictures() {
        // RGBA8 (the usual skin PNG): the shared decode buffer is returned pixel for pixel, straight alpha.
        let rgba_px: Vec<u8> = vec![255, 0, 0, 0, 0, 255, 0, 128, 0, 0, 255, 255, 9, 8, 7, 6];
        let img = image::DynamicImage::ImageRgba8(image::RgbaImage::from_raw(2, 2, rgba_px.clone()).unwrap());
        let mut bytes = Vec::new();
        img.write_to(&mut Cursor::new(&mut bytes), image::ImageFormat::Png).unwrap();
        assert_eq!(decode(&bytes), Some((2, 2, rgba_px.into())));
        // RGB8: the same conversion `to_rgba8` made, alpha filled with 255.
        let img = image::DynamicImage::ImageRgb8(image::RgbImage::from_raw(2, 2, vec![10, 20, 30, 40, 50, 60, 70, 80, 90, 100, 110, 120]).unwrap());
        let mut bytes = Vec::new();
        img.write_to(&mut Cursor::new(&mut bytes), image::ImageFormat::Png).unwrap();
        assert_eq!(decode(&bytes), Some((2, 2, vec![10, 20, 30, 255, 40, 50, 60, 255, 70, 80, 90, 255, 100, 110, 120, 255].into())));
    }
}
