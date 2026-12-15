//! Glyph atlas: glyphs are rasterised on first use with `fontdue` into one RGBA texture (white, coverage
//! in alpha). Skin sprites can later be packed into the same texture and drawn by the same pipeline.
//!
//! Font: DejaVu Sans Bold (Bitstream Vera licence, see assets/DejaVuSans-Bold.LICENSE.txt).

use crate::slider::IdMap;

static FONT_BYTES: &[u8] = include_bytes!("../assets/DejaVuSans-Bold.ttf");
/// Atlas width in texels.
pub(crate) const ATLAS_WIDTH: u32 = 2048;
/// Atlas height cap in texels: the texture is at most 2048 x 1024 (8 MiB) instead of 2048 x 2048 (16 MiB).
/// The glyph area is reset (evicted) when it fills, so the halved height costs re-rasterisation, not correctness.
pub(crate) const ATLAS_HEIGHT: u32 = 1024;
/// The top rows of the atlas hold uploaded sprites for good; glyphs are packed below and the glyph area is
/// reset when it fills up. Sprites get the top half of the capped height, glyphs the bottom half.
const SPRITE_ROWS: u32 = ATLAS_HEIGHT / 2;

#[derive(Clone, Copy)]
struct SpriteRect {
    x: u32,
    y: u32,
    w: u32,
    h: u32,
}

#[derive(Clone, Copy, Default)]
pub(crate) struct Glyph {
    /// u0, v0, u1, v1
    pub uv: [f32; 4],
    /// Width and height in pixels; 0 for blank glyphs.
    pub size: [f32; 2],
    /// xmin and ymin from fontdue (ymin is the bottom edge above the baseline, y up).
    pub offset: [f32; 2],
    pub advance: f32,
}

pub(crate) struct TextAtlas {
    /// The bundled font, parsed (about 40 ms, 10 MB) when the first glyph is wanted.
    font: Option<fontdue::Font>,
    device: wgpu::Device,
    /// The texture is 2048 wide and only as tall (a power of two) as the sprites need, capped at 1024 rows (8 MiB);
    /// the first glyph makes it the full 2048 x 1024, because the glyphs start at row `SPRITE_ROWS`. Until a sprite
    /// or glyph needs it, `texture` is a 2 x 2 white one, which is all the solid texel of untextured shapes reads.
    /// Set when `view` was replaced by the grown texture's: the bind groups that hold the old one are made again.
    pub replaced: bool,
    cache: IdMap<Glyph>,
    mem: crate::gpu_mem::Tracked,
    pub texture: wgpu::Texture,
    pub view: wgpu::TextureView,
    cur_x: u32,
    cur_y: u32,
    row_h: u32,
    /// Set when the atlas ran out of room; the renderer resets it at the start of the next frame.
    pub full: bool,
    scratch: Vec<u8>,
    sprites: Vec<SpriteRect>,
    sp_x: u32,
    sp_y: u32,
    sp_row_h: u32,
}

/// An RGBA8 texture that can be sampled, written to and copied from: the atlases and the image pages.
pub(crate) fn make_texture(device: &wgpu::Device, label: &str, width: u32, height: u32) -> wgpu::Texture {
        device.create_texture(&wgpu::TextureDescriptor {
            label: Some(label),
            size: wgpu::Extent3d { width, height, depth_or_array_layers: 1 },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba8Unorm,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST | wgpu::TextureUsages::COPY_SRC,
            view_formats: &[],
        })
    }

/// Parses the bundled font (about 30 ms): can run on any thread.
pub fn parse_font() -> Option<fontdue::Font> {
    // TextAtlas only calls `rasterize(char, px)`, never `rasterize_indexed`, so GSUB substitution glyphs are unused.
    let settings = fontdue::FontSettings { load_substitutions: false, ..fontdue::FontSettings::default() };
    fontdue::Font::from_bytes(FONT_BYTES, settings).ok()
}

impl TextAtlas {
    /// `font`: the bundled font when already parsed (`parse_font`, on another thread), else parsed here.
    pub fn new(device: &wgpu::Device, font: Option<fontdue::Font>) -> Self {
        let texture = make_texture(device, "osu-render atlas", 2, 2);
        let view = texture.create_view(&wgpu::TextureViewDescriptor::default());
        Self {
            font,
            device: device.clone(),
            replaced: false,
            cache: IdMap::default(),
            mem: crate::gpu_mem::Tracked::new(crate::gpu_mem::Kind::GlyphAtlas, 8),
            texture,
            view,
            cur_x: 0,
            cur_y: SPRITE_ROWS,
            row_h: 0,
            full: false,
            scratch: Vec::new(),
            sprites: Vec::new(),
            sp_x: 2, // top-left 2x2 stays white and opaque: a solid texel for untextured shapes
            sp_y: 0,
            sp_row_h: 2,
        }
    }

    /// Makes the atlas texture (2048 wide) at least `rows` tall, in powers of two up to the `ATLAS_HEIGHT` cap,
    /// copying what it holds. The rows a glyph or sprite is placed on do not change, and the uv of a sprite are
    /// divided by the current height (a power of two: exact), so what is drawn is the same as from the full
    /// 2048 x 1024 texture. Glyph uv are made after the texture is full height (`insert` asks for all rows first),
    /// so none is cached at a smaller one.
    fn grow(&mut self, queue: &wgpu::Queue, rows: u32) {
        let want = rows.next_power_of_two().clamp(64, ATLAS_HEIGHT);
        // the 2 x 2 white texture is narrower than the atlas until the first sprite or glyph grows it
        let grown = self.texture.width() == ATLAS_WIDTH;
        if grown && want <= self.texture.height() {
            return;
        }
        let texture = make_texture(&self.device, "osu-render atlas", ATLAS_WIDTH, want);
        if grown {
            let mut encoder = self.device.create_command_encoder(&wgpu::CommandEncoderDescriptor { label: None });
            encoder.copy_texture_to_texture(
                self.texture.as_image_copy(),
                texture.as_image_copy(),
                self.texture.size(),
            );
            queue.submit([encoder.finish()]);
        }
        self.texture = texture;
        // as in `fit_image_page`: let the copy finish so the old atlas block is freed before more is allocated
        if grown {
            let _ = self.device.poll(wgpu::PollType::wait_indefinitely());
        }
        self.mem.set(crate::gpu_mem::texture_bytes(ATLAS_WIDTH, want, 4, 1));
        self.view = self.texture.create_view(&wgpu::TextureViewDescriptor::default());
        if !grown {
            self.init_solid(queue);
        }
        self.replaced = true;
    }

    /// The texture has all its rows (the capped height, so no uv of a frame is ever computed for a shorter one).
    pub fn is_full_height(&self) -> bool {
        self.texture.height() == ATLAS_HEIGHT
    }

    /// Makes the texture full height now: `Builder::build` calls it before any uv of a frame that draws text is made, so a sprite
    /// drawn before the text in the same scene has its uv divided by the height it is drawn with.
    pub fn ensure_full_height(&mut self, queue: &wgpu::Queue) {
        self.grow(queue, ATLAS_HEIGHT);
    }

    fn font(&mut self) -> &fontdue::Font {
        self.font.get_or_insert_with(|| parse_font().expect("bundled font parses"))
    }

    /// Forget all glyphs; the texture is overwritten as glyphs are packed again.
    pub fn reset(&mut self) {
        self.cache.clear();
        self.cur_x = 0;
        self.cur_y = SPRITE_ROWS;
        self.row_h = 0;
        self.full = false;
    }

    pub fn ascent(&mut self, px: u16) -> f32 {
        self.font().horizontal_line_metrics(px as f32).map(|m| m.ascent).unwrap_or(px as f32 * 0.8)
    }

    pub fn glyph(&mut self, queue: &wgpu::Queue, ch: char, px: u16) -> Glyph {
        let key = ((ch as u64) << 16) | px as u64;
        if let Some(g) = self.cache.get(&key) {
            return *g;
        }
        let (m, coverage) = self.font().rasterize(ch, px as f32);
        self.insert(queue, key, m, &coverage)
    }

    /// A glyph of a registered font by glyph index, rasterised at `ppem` pixels.
    pub fn glyph_indexed(&mut self, queue: &wgpu::Queue, font: u16, fd: &crate::registry::FontData, gi: u16, ppem: u16) -> Glyph {
        let key = (1u64 << 63) | ((font as u64) << 40) | ((gi as u64) << 16) | ppem as u64;
        if let Some(g) = self.cache.get(&key) {
            return *g;
        }
        let (m, coverage) = fd.font.rasterize_indexed(gi, ppem as f32);
        self.insert(queue, key, m, &coverage)
    }

    fn insert(&mut self, queue: &wgpu::Queue, key: u64, m: fontdue::Metrics, coverage: &[u8]) -> Glyph {
        self.grow(queue, ATLAS_HEIGHT);
        let (w, h) = (m.width as u32, m.height as u32);
        let mut g = Glyph {
            uv: [0.0; 4],
            size: [w as f32, h as f32],
            offset: [m.xmin as f32, m.ymin as f32],
            advance: m.advance_width,
        };
        if w > 0 && h > 0 {
            if self.cur_x + w + 1 > ATLAS_WIDTH {
                self.cur_x = 0;
                self.cur_y += self.row_h + 1;
                self.row_h = 0;
            }
            if self.cur_y + h + 1 > ATLAS_HEIGHT {
                self.full = true;
                g.size = [0.0, 0.0];
                return g;
            }
            self.scratch.clear();
            for c in coverage {
                self.scratch.extend_from_slice(&[255, 255, 255, *c]);
            }
            queue.write_texture(
                wgpu::TexelCopyTextureInfo {
                    texture: &self.texture,
                    mip_level: 0,
                    origin: wgpu::Origin3d { x: self.cur_x, y: self.cur_y, z: 0 },
                    aspect: wgpu::TextureAspect::All,
                },
                &self.scratch,
                wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(w * 4), rows_per_image: Some(h) },
                wgpu::Extent3d { width: w, height: h, depth_or_array_layers: 1 },
            );
            // u divides by the width, v by the (capped) height: the texture is full height here (`grow` above).
            let (sw, sh) = (ATLAS_WIDTH as f32, ATLAS_HEIGHT as f32);
            g.uv = [
                self.cur_x as f32 / sw,
                self.cur_y as f32 / sh,
                (self.cur_x + w) as f32 / sw,
                (self.cur_y + h) as f32 / sh,
            ];
            self.cur_x += w + 1;
            self.row_h = self.row_h.max(h);
        }
        self.cache.insert(key, g);
        g
    }

    /// Pack a picture (RGBA8, `w * h * 4` bytes) into the sprite area. With `keep_color` false the colour
    /// channels are set to white so the picture is a tint mask: only its alpha shows. Returns its index, or
    /// `None` if it does not fit.
    pub fn add_sprite(&mut self, queue: &wgpu::Queue, rgba: &[u8], w: u32, h: u32, keep_color: bool) -> Option<u32> {
        if w == 0 || h == 0 || rgba.len() != (w * h * 4) as usize || w > ATLAS_WIDTH {
            return None;
        }
        if self.sp_x + w + 1 > ATLAS_WIDTH {
            self.sp_x = 0;
            self.sp_y += self.sp_row_h + 1;
            self.sp_row_h = 0;
        }
        if self.sp_y + h + 1 > SPRITE_ROWS {
            return None;
        }
        // the rows up to the gap row under the picture (a bilinear sample at its edge reads it)
        self.grow(queue, self.sp_y + h + 1);
        let data: std::borrow::Cow<[u8]> = if keep_color {
            rgba.into()
        } else {
            rgba.as_chunks::<4>().0.iter().flat_map(|p| [255, 255, 255, p[3]]).collect::<Vec<u8>>().into()
        };
        queue.write_texture(
            wgpu::TexelCopyTextureInfo {
                texture: &self.texture,
                mip_level: 0,
                origin: wgpu::Origin3d { x: self.sp_x, y: self.sp_y, z: 0 },
                aspect: wgpu::TextureAspect::All,
            },
            &data,
            wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(w * 4), rows_per_image: Some(h) },
            wgpu::Extent3d { width: w, height: h, depth_or_array_layers: 1 },
        );
        self.sprites.push(SpriteRect { x: self.sp_x, y: self.sp_y, w, h });
        self.sp_x += w + 1;
        self.sp_row_h = self.sp_row_h.max(h);
        Some(self.sprites.len() as u32 - 1)
    }

    /// Atlas uv rectangle `[u0, v0, u1, v1]` of part `src = [x, y, w, h]` (picture pixels) of a sprite.
    pub fn sprite_uv(&self, index: u32, src: [f32; 4]) -> Option<[f32; 4]> {
        let r = self.sprites.get(index as usize)?;
        let (sw, sh) = (ATLAS_WIDTH as f32, self.texture.height() as f32);
        let (x, y) = (r.x as f32 + src[0].clamp(0.0, r.w as f32), r.y as f32 + src[1].clamp(0.0, r.h as f32));
        let (x1, y1) = ((x + src[2]).min((r.x + r.w) as f32), (y + src[3]).min((r.y + r.h) as f32));
        Some([x / sw, y / sh, x1 / sw, y1 / sh])
    }

    /// Size in pixels of a sprite.
    pub fn sprite_size(&self, index: u32) -> Option<[u32; 2]> {
        self.sprites.get(index as usize).map(|r| [r.w, r.h])
    }

    /// Upload the solid white texel block. Call once after creation.
    pub fn init_solid(&self, queue: &wgpu::Queue) {
        queue.write_texture(
            wgpu::TexelCopyTextureInfo {
                texture: &self.texture,
                mip_level: 0,
                origin: wgpu::Origin3d::ZERO,
                aspect: wgpu::TextureAspect::All,
            },
            &[255u8; 16],
            wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(8), rows_per_image: Some(2) },
            wgpu::Extent3d { width: 2, height: 2, depth_or_array_layers: 1 },
        );
    }
}
