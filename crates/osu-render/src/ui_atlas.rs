//! The UI texture atlas: 1024 x 1024 pages with mipmaps, packed like osu-framework's `TextureAtlas`.
//!
//! framework: osu.Framework/Graphics/Textures/TextureAtlas.cs (PADDING, page size), TextureAtlas.BackingAtlasTexture.cs
//! (the padding pixels), Graphics/Rendering/IRenderer.cs (MAX_MIPMAP_LEVELS = 3).
//!
//! Each picture sits in a block with `PAD` (12) pixels of padding on every side: the padding carries the colour of the
//! nearest edge pixel with alpha 0 (`transferBorderPixel` with the default wrap mode), so the one-pixel inflation the
//! framework draws for edge smoothing and the mipmap levels fade into transparency. Blocks start on multiples of 8, so
//! the three mipmap levels (2x2 box filters of the level above, as the GPU makes them) never mix two pictures.

use crate::builder::UiRect;

pub(crate) const UI_PAGE: u32 = 1024;
/// framework: TextureAtlas.PADDING / 2.
pub(crate) const PAD: u32 = 12;
/// Level 0 plus `IRenderer.MAX_MIPMAP_LEVELS`.
pub(crate) const MIP_LEVELS: u32 = 4;
/// Pages one bind group shows.
pub(crate) const PAGES_PER_SET: u32 = 8;
/// The biggest picture a page holds.
pub(crate) const MAX_IMAGE: u32 = UI_PAGE - 2 * PAD;

pub(crate) struct UiPage {
    pub texture: wgpu::Texture,
    pub view: wgpu::TextureView,
    x: u32,
    y: u32,
    row_h: u32,
    /// Pictures on the page not yet removed.
    live: u32,
}

#[derive(Default)]
pub(crate) struct UiAtlas {
    pub pages: Vec<Option<UiPage>>,
    scratch: Vec<u8>,
    level: Vec<u8>,
}

fn round8(v: u32) -> u32 {
    v.div_ceil(8) * 8
}

/// Shelf placement of a `bw` x `bh` block in a page; the new shelf state on success.
fn shelf(p: &UiPage, bw: u32, bh: u32) -> Option<(u32, u32, [u32; 3])> {
    let (mut x, mut y, mut row_h) = (p.x, p.y, p.row_h);
    if bw > UI_PAGE {
        return None;
    }
    if x + bw > UI_PAGE {
        x = 0;
        y += row_h;
        row_h = 0;
    }
    if y + bh > UI_PAGE {
        return None;
    }
    Some((x, y, [x + bw, y, row_h.max(bh)]))
}

impl UiAtlas {
    /// Page slots are used up to this many, so a bind group set count stays small.
    pub fn page_count(&self) -> usize {
        self.pages.len()
    }

    fn new_page(&mut self, device: &wgpu::Device) -> usize {
        let texture = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("osu-render ui page"),
            size: wgpu::Extent3d { width: UI_PAGE, height: UI_PAGE, depth_or_array_layers: 1 },
            mip_level_count: MIP_LEVELS,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba8Unorm,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
        });
        let view = texture.create_view(&wgpu::TextureViewDescriptor::default());
        let page = Some(UiPage { texture, view, x: 0, y: 0, row_h: 0, live: 0 });
        match self.pages.iter().position(Option::is_none) {
            Some(i) => {
                self.pages[i] = page;
                i
            }
            None => {
                self.pages.push(page);
                self.pages.len() - 1
            }
        }
    }

    /// Packs a `w` x `h` picture (with its padding), writes it with its mipmap levels, and returns where it is plus the
    /// index of the page when that page is new (its bind group set must be made again).
    pub fn add(&mut self, device: &wgpu::Device, queue: &wgpu::Queue, rgba: &[u8], w: u32, h: u32) -> Option<(UiRect, Option<usize>)> {
        if w == 0 || h == 0 || w > MAX_IMAGE || h > MAX_IMAGE || rgba.len() != w as usize * h as usize * 4 {
            return None;
        }
        let (bw, bh) = (round8(w + 2 * PAD), round8(h + 2 * PAD));
        let found = self.pages.iter().position(|p| p.as_ref().is_some_and(|p| shelf(p, bw, bh).is_some()));
        let (index, fresh) = match found {
            Some(i) => (i, None),
            None => {
                let i = self.new_page(device);
                (i, Some(i))
            }
        };
        let page = self.pages[index].as_mut()?;
        let (bx, by, [nx, ny, nh]) = shelf(page, bw, bh)?;
        page.x = nx;
        page.y = ny;
        page.row_h = nh;
        page.live += 1;

        // Level 0: the block with padding.
        let buf = &mut self.scratch;
        buf.clear();
        buf.resize(bw as usize * bh as usize * 4, 0);
        for by_ in 0..bh as usize {
            // The nearest row of the picture.
            let sy = by_.saturating_sub(PAD as usize).min(h as usize - 1);
            let inside_y = by_ >= PAD as usize && by_ < (PAD + h) as usize;
            for bx_ in 0..bw as usize {
                let sx = bx_.saturating_sub(PAD as usize).min(w as usize - 1);
                let inside = inside_y && bx_ >= PAD as usize && bx_ < (PAD + w) as usize;
                let s = (sy * w as usize + sx) * 4;
                let d = (by_ * bw as usize + bx_) * 4;
                buf[d..d + 3].copy_from_slice(&rgba[s..s + 3]);
                buf[d + 3] = if inside { rgba[s + 3] } else { 0 };
            }
        }
        let write = |queue: &wgpu::Queue, level: u32, x: u32, y: u32, w: u32, h: u32, data: &[u8]| {
            queue.write_texture(
                wgpu::TexelCopyTextureInfo {
                    texture: &page.texture,
                    mip_level: level,
                    origin: wgpu::Origin3d { x, y, z: 0 },
                    aspect: wgpu::TextureAspect::All,
                },
                data,
                wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(w * 4), rows_per_image: Some(h) },
                wgpu::Extent3d { width: w, height: h, depth_or_array_layers: 1 },
            );
        };
        write(queue, 0, bx, by, bw, bh, &self.scratch);
        // Levels 1..3: 2x2 box filters.
        let (mut lw, mut lh) = (bw, bh);
        for level in 1..MIP_LEVELS {
            let (nw, nh) = (lw / 2, lh / 2);
            let src: &[u8] = if level == 1 { &self.scratch } else { &self.level };
            let mut out = vec![0u8; nw as usize * nh as usize * 4];
            for y in 0..nh as usize {
                for x in 0..nw as usize {
                    for c in 0..4 {
                        let at = |dx: usize, dy: usize| src[((2 * y + dy) * lw as usize + 2 * x + dx) * 4 + c] as u32;
                        out[(y * nw as usize + x) * 4 + c] = ((at(0, 0) + at(1, 0) + at(0, 1) + at(1, 1) + 2) / 4) as u8;
                    }
                }
            }
            write(queue, level, bx >> level, by >> level, nw, nh, &out);
            self.level = out;
            lw = nw;
            lh = nh;
        }
        let s = UI_PAGE as f32;
        let (x, y) = ((bx + PAD) as f32, (by + PAD) as f32);
        Some((UiRect { page: index as u32, rect: [x / s, y / s, (x + w as f32) / s, (y + h as f32) / s], size: [w, h] }, fresh))
    }

    /// Frees a picture's room count; the page's texture is dropped when its last picture goes. Returns the page index
    /// when the page was dropped (its bind group set must be made again).
    pub fn remove(&mut self, page: u32) -> Option<usize> {
        let p = self.pages.get_mut(page as usize)?.as_mut()?;
        p.live = p.live.saturating_sub(1);
        if p.live == 0 {
            self.pages[page as usize] = None;
            return Some(page as usize);
        }
        None
    }
}
