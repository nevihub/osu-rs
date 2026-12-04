//! Glyph atlas: glyphs are rasterised on first use with `fontdue` into one RGBA texture (white, coverage
//! in alpha). Skin sprites can later be packed into the same texture and drawn by the same pipeline.
//!
//! Font: DejaVu Sans Bold (Bitstream Vera licence, see assets/DejaVuSans-Bold.LICENSE.txt).

use crate::slider::IdMap;

const FONT_BYTES: &[u8] = include_bytes!("../assets/DejaVuSans-Bold.ttf");
pub(crate) const ATLAS_SIZE: u32 = 2048;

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
    font: fontdue::Font,
    cache: IdMap<Glyph>,
    pub texture: wgpu::Texture,
    pub view: wgpu::TextureView,
    cur_x: u32,
    cur_y: u32,
    row_h: u32,
    /// Set when the atlas ran out of room; the renderer resets it at the start of the next frame.
    pub full: bool,
    scratch: Vec<u8>,
}

impl TextAtlas {
    pub fn new(device: &wgpu::Device) -> Self {
        let font = fontdue::Font::from_bytes(FONT_BYTES, fontdue::FontSettings::default())
            .expect("bundled font parses");
        let texture = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("osu-render atlas"),
            size: wgpu::Extent3d { width: ATLAS_SIZE, height: ATLAS_SIZE, depth_or_array_layers: 1 },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba8Unorm,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
        });
        let view = texture.create_view(&wgpu::TextureViewDescriptor::default());
        Self {
            font,
            cache: IdMap::default(),
            texture,
            view,
            cur_x: 2, // top-left 2x2 stays white and opaque: a solid texel for untextured sprites
            cur_y: 0,
            row_h: 0,
            full: false,
            scratch: Vec::new(),
        }
    }

    /// Forget all glyphs; the texture is overwritten as glyphs are packed again.
    pub fn reset(&mut self) {
        self.cache.clear();
        self.cur_x = 2;
        self.cur_y = 0;
        self.row_h = 0;
        self.full = false;
    }

    pub fn ascent(&self, px: u16) -> f32 {
        self.font.horizontal_line_metrics(px as f32).map(|m| m.ascent).unwrap_or(px as f32 * 0.8)
    }

    pub fn glyph(&mut self, queue: &wgpu::Queue, ch: char, px: u16) -> Glyph {
        let key = ((ch as u64) << 16) | px as u64;
        if let Some(g) = self.cache.get(&key) {
            return *g;
        }
        let (m, coverage) = self.font.rasterize(ch, px as f32);
        let (w, h) = (m.width as u32, m.height as u32);
        let mut g = Glyph {
            uv: [0.0; 4],
            size: [w as f32, h as f32],
            offset: [m.xmin as f32, m.ymin as f32],
            advance: m.advance_width,
        };
        if w > 0 && h > 0 {
            if self.cur_x + w + 1 > ATLAS_SIZE {
                self.cur_x = 0;
                self.cur_y += self.row_h + 1;
                self.row_h = 0;
            }
            if self.cur_y + h + 1 > ATLAS_SIZE {
                self.full = true;
                g.size = [0.0, 0.0];
                return g;
            }
            self.scratch.clear();
            for c in &coverage {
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
            let s = ATLAS_SIZE as f32;
            g.uv = [
                self.cur_x as f32 / s,
                self.cur_y as f32 / s,
                (self.cur_x + w) as f32 / s,
                (self.cur_y + h) as f32 / s,
            ];
            self.cur_x += w + 1;
            self.row_h = self.row_h.max(h);
        }
        self.cache.insert(key, g);
        g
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
