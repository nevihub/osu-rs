//! The UI texture atlas pages of one renderer: 1024 x 1024 textures with mipmaps, written the way lazer's renderer writes
//! osu-framework's `TextureAtlas` pages.
//!
//! Where a picture sits is decided when it is registered (`ui_place.rs`: the framework's `TextureAtlas.findPosition`); this
//! file writes its pixels there the first time a scene draws it:
//!
//! * framework: TextureAtlas.BackingAtlasTexture.SetData: the padding around the picture (`PAD` = 12 pixels each side) is
//!   uploaded before the picture. A corner, or a side, is only written when the pixel it copies is not black (the page starts
//!   as transparent black); it carries the nearest edge pixel's colour and alpha 0, or the edge pixel's alpha when the
//!   picture's wrap mode on that axis is not `None`. The white pixel the framework puts at (0, 0) of every page is written
//!   with its (opaque, `Repeat`) padding when the page is made.
//! * framework: Graphics/Veldrid/Textures/VeldridTexture.cs Upload: after any upload the whole mip chain is made from level 0
//!   by the GPU (`CommandList.GenerateMipmaps`); the sampler reads levels 0 to `IRenderer.MAX_MIPMAP_LEVELS` (3). The chain
//!   is made here by three small render passes (`mip.wgsl`) per page at a flush, over the union of the part of the page that
//!   changed since the last flush (a mip texel depends on its 2x2 cell only, so a changed region needs only the cells it
//!   touches, in every level), so no copy of the page's pixels
//!   stays in memory. The rule is the one Direct3D11 on the oracle's GPU follows: a plain
//!   average of the four straight RGBA texels, rounded to nearest; an exact tie goes down, except for the values 15, 31, ...,
//!   111 (below 127) of a tie `k + 0.5`, which go up (`avg4`; PROVEN on an RTX 2060 by `lazer-oracle atlas-mip-probe`, 87040
//!   texels of random data and every tie value 0..254, no exception).

use crate::builder::UiRect;
use crate::registry::UiImageData;
use crate::ui::Wrap;
use crate::upload::write_pixels;
use crate::ui_place::{keeps_alpha, PAD, STANDALONE};
use std::collections::HashMap;

pub(crate) use crate::ui_place::UI_PAGE;
/// Level 0 plus `IRenderer.MAX_MIPMAP_LEVELS`.
pub(crate) const MIP_LEVELS: u32 = 4;
// Pages one bind group shows are chosen by the renderer from the device's sampled-texture limit (at most 32, at
// least the 8 a weak device settles for); see `FrameBuilder::ui_pages_per_set`.
const PAGE_PX: usize = UI_PAGE as usize;
/// A texel of a picture's block can be read from the mip level 3 cell next to it: 8 + the 8 of the cell, past the 12 of padding.
const REACH: u32 = 16;
/// The smallest window of a page: 8 cells of the last mip level.
const MIN_WINDOW: u32 = 64;
/// Level-0 rectangles written since the last flush at which the atlas submits their mip passes anyway: one encoder
/// holding a whole prewarm's passes stalls on Intel DX12, slices of this many rectangles do not.
const DIRTY_FLUSH_EVERY: usize = 32;

pub(crate) struct UiPage {
    _mem: crate::gpu_mem::Tracked,
    /// The top left part of the 1024 x 1024 page the texture holds: width and height, powers of two, so a texel position divided
    /// by them is exact and the sampler reads what it reads from a full page. It holds every picture's block plus `REACH` texels
    /// around it, which is as far as a mip level reads; nothing else on the page is ever sampled. 0 until the first picture comes.
    /// (Cutting from the top and the left as well was tried: 40% less, but a frame had a pixel one level off, because the
    /// coordinate offset changes how the interpolation rounds.)
    pub size: [u32; 2],
    /// What the window has to cover: left, top, right, bottom in page texels.
    bounds: [u32; 4],
    pub texture: wgpu::Texture,
    pub view: wgpu::TextureView,
    /// The page number the registry's placement gave it.
    global: u32,
    /// One view per mip level (the target of the pass that makes it), and for levels 0 to 2 the group that shows the level as the
    /// source of the pass that makes the next one.
    mip_views: Vec<wgpu::TextureView>,
    mip_groups: Vec<wgpu::BindGroup>,
    /// Pictures on the page not yet removed.
    live: u32,
}

#[derive(Default)]
pub(crate) struct UiAtlas {
    pub pages: Vec<Option<UiPage>>,
    by_global: HashMap<u32, usize>,
    mip: Option<MipGen>,
    /// Level-0 rectangles written since the last flush, whose mips are not made yet: one pass per level per page,
    /// not three per picture (hundreds of tiny passes cost a prewarm most of its time on Intel DX12).
    dirty: Vec<(usize, Rect)>,
}

/// The pipeline that makes a mip level from the one above it, and the layout of its one source texture.
struct MipGen {
    pipeline: wgpu::RenderPipeline,
    bgl: wgpu::BindGroupLayout,
}

impl MipGen {
    fn new(device: &wgpu::Device) -> Self {
        let bgl = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("osu-render ui mip source"),
            entries: &[wgpu::BindGroupLayoutEntry {
                binding: 0,
                visibility: wgpu::ShaderStages::FRAGMENT,
                ty: wgpu::BindingType::Texture { sample_type: wgpu::TextureSampleType::Float { filterable: false }, view_dimension: wgpu::TextureViewDimension::D2, multisampled: false },
                count: None,
            }],
        });
        let layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor { label: Some("osu-render ui mip layout"), bind_group_layouts: &[Some(&bgl)], immediate_size: 0 });
        let module = device.create_shader_module(wgpu::ShaderModuleDescriptor { label: Some("ui mip"), source: wgpu::ShaderSource::Wgsl(include_str!("mip.wgsl").into()) });
        let target = [Some(wgpu::ColorTargetState { format: wgpu::TextureFormat::Rgba8Unorm, blend: None, write_mask: wgpu::ColorWrites::ALL })];
        let pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("osu-render ui mip"),
            layout: Some(&layout),
            vertex: wgpu::VertexState { module: &module, entry_point: Some("vs_main"), compilation_options: Default::default(), buffers: &[] },
            primitive: wgpu::PrimitiveState::default(),
            depth_stencil: None,
            multisample: wgpu::MultisampleState::default(),
            fragment: Some(wgpu::FragmentState { module: &module, entry_point: Some("fs_main"), compilation_options: Default::default(), targets: &target }),
            multiview_mask: None,
            cache: None,
        });
        MipGen { pipeline, bgl }
    }
}

/// A rectangle in whole pixels: left, top, right, bottom (exclusive).
type Rect = [usize; 4];

/// The Direct3D11 mip rule (see the file header): the value of the average of four 8-bit texels.
#[inline]
fn avg4(a: u8, b: u8, c: u8, d: u8) -> u8 {
    let sum = a as u32 + b as u32 + c as u32 + d as u32;
    let k = sum >> 2;
    let up = match sum & 3 {
        0 | 1 => false,
        2 => k < 127 && k % 16 == 15,
        _ => true,
    };
    (k + up as u32) as u8
}

/// The texels of `dst` (a level of `dw` x `dh`) inside `rect` made from `src` (the level above, `2 * dw` wide). The CPU form of
/// `mip.wgsl`, kept for the tests that compare the two.
#[cfg(test)]
fn downsample(src: &[u8], dst: &mut [u8], dw: usize, rect: Rect) {
    let sw = dw * 2;
    for y in rect[1]..rect[3] {
        for x in rect[0]..rect[2] {
            let s = (2 * y * sw + 2 * x) * 4;
            let d = (y * dw + x) * 4;
            for c in 0..4 {
                dst[d + c] = avg4(src[s + c], src[s + 4 + c], src[s + sw * 4 + c], src[s + sw * 4 + 4 + c]);
            }
        }
    }
}

/// framework: BackingAtlasTexture.SetData on the level-0 copy of a page: the padding of the `w` x `h` picture at (`x`, `y`),
/// then the picture. Returns the rectangle written (the picture and its padding, clipped to the page).
///
/// `l0` holds the rows of the returned rectangle only, `stride` pixels wide, its top left texel at page position `origin`.
fn write_block(l0: &mut [u8], stride: usize, origin: (usize, usize), rgba: &[u8], (x, y, w, h): (usize, usize, usize, usize), wrap: (Wrap, Wrap)) -> Rect {
    let (alpha_s, alpha_t) = (keeps_alpha(wrap.0), keeps_alpha(wrap.1));
    let pad = PAD as usize;
    let src = |sx: usize, sy: usize| -> [u8; 4] { rgba[(sy * w + sx) * 4..(sy * w + sx) * 4 + 4].try_into().expect("4 bytes") };
    // `checkEdgeRGB`: the colour of the page's initial pixels
    let black = |p: [u8; 4]| p[0] == 0 && p[1] == 0 && p[2] == 0;
    let carry = |p: [u8; 4], keep_alpha: bool| [p[0], p[1], p[2], if keep_alpha { p[3] } else { 0 }];
    let clip = |x0: i64, y0: i64, x1: i64, y1: i64| -> Rect {
        let (cx0, cy0, cx1, cy1) = (x0.max(0), y0.max(0), x1.min(PAGE_PX as i64), y1.min(PAGE_PX as i64));
        if cx1 <= cx0 || cy1 <= cy0 { [0, 0, 0, 0] } else { [cx0 as usize, cy0 as usize, cx1 as usize, cy1 as usize] }
    };
    let put = |l0: &mut [u8], px: usize, py: usize, p: [u8; 4]| {
        let i = ((py - origin.1) * stride + (px - origin.0)) * 4;
        l0[i..i + 4].copy_from_slice(&p);
    };
    let (xi, yi, wi, hi, padi) = (x as i64, y as i64, w as i64, h as i64, pad as i64);

    // uploadCornerPadding
    let corners = [
        (clip(xi - padi, yi - padi, xi, yi), src(0, 0)),
        (clip(xi + wi, yi - padi, xi + wi + padi, yi), src(w - 1, 0)),
        (clip(xi - padi, yi + hi, xi, yi + hi + padi), src(0, h - 1)),
        (clip(xi + wi, yi + hi, xi + wi + padi, yi + hi + padi), src(w - 1, h - 1)),
    ];
    for (r, p) in corners {
        if r[2] > r[0] && r[3] > r[1] && !black(p) {
            for py in r[1]..r[3] {
                for px in r[0]..r[2] {
                    put(l0, px, py, carry(p, alpha_s && alpha_t));
                }
            }
        }
    }
    // uploadHorizontalPadding: left and right, a column of the picture repeated along each row
    for (r, col) in [(clip(xi - padi, yi, xi, yi + hi), 0usize), (clip(xi + wi, yi, xi + wi + padi, yi + hi), w - 1)] {
        if r[2] > r[0] && r[3] > r[1] && !(r[1]..r[3]).all(|py| black(src(col, py - y))) {
            for py in r[1]..r[3] {
                let p = carry(src(col, py - y), alpha_s);
                for px in r[0]..r[2] {
                    put(l0, px, py, p);
                }
            }
        }
    }
    // uploadVerticalPadding: top and bottom, a row of the picture repeated down each column
    for (r, row) in [(clip(xi, yi - padi, xi + wi, yi), 0usize), (clip(xi, yi + hi, xi + wi, yi + hi + padi), h - 1)] {
        if r[2] > r[0] && r[3] > r[1] && !(r[0]..r[2]).all(|px| black(src(px - x, row))) {
            for py in r[1]..r[3] {
                for px in r[0]..r[2] {
                    put(l0, px, py, carry(src(px - x, row), alpha_t));
                }
            }
        }
    }
    // the picture itself
    for row in 0..h {
        let d = ((y + row - origin.1) * stride + (x - origin.0)) * 4;
        l0[d..d + w * 4].copy_from_slice(&rgba[row * w * 4..(row + 1) * w * 4]);
    }
    clip(xi - padi, yi - padi, xi + wi + padi, yi + hi + padi)
}

/// The rectangle [`write_block`] writes for a picture: it and its padding, clipped to the page.
pub(crate) fn block_rect((x, y, w, h): (usize, usize, usize, usize)) -> Rect {
    let pad = PAD as usize;
    [x.saturating_sub(pad), y.saturating_sub(pad), (x + w + pad).min(PAGE_PX), (y + h + pad).min(PAGE_PX)]
}

fn make_page_texture(device: &wgpu::Device, size: [u32; 2]) -> (wgpu::Texture, wgpu::TextureView) {
    let texture = device.create_texture(&wgpu::TextureDescriptor {
        label: Some("osu-render ui page"),
        size: wgpu::Extent3d { width: size[0], height: size[1], depth_or_array_layers: 1 },
        mip_level_count: MIP_LEVELS,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: wgpu::TextureFormat::Rgba8Unorm,
        // the passes that make the mip levels draw into them and read the level above; a bigger window copies the old one
        usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST | wgpu::TextureUsages::COPY_SRC | wgpu::TextureUsages::RENDER_ATTACHMENT,
        view_formats: &[],
    });
    let view = texture.create_view(&wgpu::TextureViewDescriptor::default());
    (texture, view)
}

impl UiAtlas {
    /// The size in texels of the page texture a picture is on; the whole page for a picture with a texture of its own.
    pub fn window(&self, slot: u32) -> [u32; 2] {
        match self.pages.get(slot as usize).and_then(Option::as_ref) {
            Some(p) if p.global != STANDALONE => p.size,
            _ => [UI_PAGE; 2],
        }
    }

    /// Makes the page's texture cover the block about to be written (`rect`, in page texels) and what it reaches; true when the
    /// texture was made again (the bind group set must be made again). A bigger window starts as a copy of the old one, all levels.
    fn fit(&mut self, device: &wgpu::Device, queue: &wgpu::Queue, slot: usize, rect: Rect) -> bool {
        let (old_size, w, h) = {
            let page = self.pages[slot].as_mut().expect("page");
            let reach = REACH as usize;
            page.bounds = [0, 0, page.bounds[2].max((rect[2] + reach).min(PAGE_PX) as u32), page.bounds[3].max((rect[3] + reach).min(PAGE_PX) as u32)];
            let [w, h] = [page.bounds[2], page.bounds[3]].map(|v| v.next_power_of_two().clamp(MIN_WINDOW, UI_PAGE));
            if page.size[0] >= w && page.size[1] >= h {
                return false;
            }
            (page.size, w, h)
        };
        if old_size != [0; 2] {
            // The waiting mip passes target the old texture: encode and submit them before it is replaced, and the
            // copy below then runs before the next picture's level 0 write (`write_texture` goes ahead of every
            // command buffer of the next submission).
            self.flush(device, queue);
        }
        let mip = self.mip.get_or_insert_with(|| MipGen::new(device));
        let (texture, view) = make_page_texture(device, [w, h]);
        let page = self.pages[slot].as_mut().expect("page");
        let old = std::mem::replace(&mut page.texture, texture);
        let _ = std::mem::replace(&mut page.size, [w, h]);
        page.view = view;
        page._mem.set(crate::gpu_mem::texture_bytes(w, h, 4, MIP_LEVELS));
        page.mip_views = (0..MIP_LEVELS)
            .map(|level| page.texture.create_view(&wgpu::TextureViewDescriptor { base_mip_level: level, mip_level_count: Some(1), ..Default::default() }))
            .collect();
        page.mip_groups = (0..MIP_LEVELS as usize - 1)
            .map(|level| {
                device.create_bind_group(&wgpu::BindGroupDescriptor {
                    label: Some("osu-render ui mip source"),
                    layout: &mip.bgl,
                    entries: &[wgpu::BindGroupEntry { binding: 0, resource: wgpu::BindingResource::TextureView(&page.mip_views[level]) }],
                })
            })
            .collect();
        if old_size != [0; 2] {
            let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor { label: Some("osu-render ui page grows") });
            for level in 0..MIP_LEVELS {
                let extent = wgpu::Extent3d { width: (old_size[0] >> level).max(1), height: (old_size[1] >> level).max(1), depth_or_array_layers: 1 };
                fn at(texture: &wgpu::Texture, mip_level: u32) -> wgpu::TexelCopyTextureInfo<'_> {
                    wgpu::TexelCopyTextureInfo { texture, mip_level, origin: wgpu::Origin3d::ZERO, aspect: wgpu::TextureAspect::All }
                }
                encoder.copy_texture_to_texture(at(&old, level), at(&page.texture, level), extent);
            }
            queue.submit([encoder.finish()]);
            drop(old);
            // as in `fit_image_page`: let the copy finish so the old page block is freed before more is allocated
            let _ = device.poll(wgpu::PollType::wait_indefinitely());
        } else {
            // framework: TextureAtlas.Reset writes a white pixel with Repeat padding at (0, 0)
            let white = block_rect((0, 0, 1, 1));
            let mut block = vec![0u8; (white[2] - white[0]) * (white[3] - white[1]) * 4];
            write_block(&mut block, white[2] - white[0], (0, 0), &[255; 4], (0, 0, 1, 1), (Wrap::Repeat, Wrap::Repeat));
            self.write_region(device, queue, slot, white, &block);
        }
        true
    }

    /// Raises each page's bounds to the batch's final window before upload (bounds only grow by max, in any order), so [`UiAtlas::fit`] grows once.
    pub fn presize_batch(&mut self, device: &wgpu::Device, rects: &[(u32, [usize; 4])]) {
        for &(global, rect) in rects {
            let (slot, _) = self.page_slot(device, global);
            let page = self.pages[slot].as_mut().expect("page");
            page.bounds[2] = page.bounds[2].max((rect[2] + REACH as usize).min(PAGE_PX) as u32);
            page.bounds[3] = page.bounds[3].max((rect[3] + REACH as usize).min(PAGE_PX) as u32);
        }
    }

    /// Writes `block` (the rows of `rect`) to level 0 of a page and marks it dirty for the next [`UiAtlas::flush`].
    fn write_region(&mut self, device: &wgpu::Device, queue: &wgpu::Queue, slot: usize, rect: Rect, block: &[u8]) {
        let page = self.pages[slot].as_ref().expect("page");
        let (w, h) = (rect[2] - rect[0], rect[3] - rect[1]);
        write_pixels(device, queue, &page.texture, 0, [rect[0] as u32, rect[1] as u32], block, w as u32, h as u32);
        self.dirty.push((slot, rect));
        if self.dirty.len() >= DIRTY_FLUSH_EVERY {
            self.flush(device, queue);
        }
    }

    /// Makes the mips of every rectangle written since the last call and submits them, before any frame draws them:
    /// one pass per level per page over the bounding rectangle of its writes (a mip texel depends on its 2x2 cell
    /// only, so remaking cells outside the writes changes nothing).
    pub fn flush(&mut self, device: &wgpu::Device, queue: &wgpu::Queue) {
        if self.dirty.is_empty() {
            return;
        }
        let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor { label: Some("osu-render ui mips") });
        self.encode_mips(device, &mut encoder);
        queue.submit([encoder.finish()]);
    }

    /// Consume pending updates in an encoder that will be submitted before sampling the page.
    pub fn encode_mips(&mut self, device: &wgpu::Device, encoder: &mut wgpu::CommandEncoder) {
        if self.dirty.is_empty() {
            return;
        }
        let mut dirty = std::mem::take(&mut self.dirty);
        dirty.sort_unstable_by_key(|&(slot, _)| slot);
        let mip = self.mip.get_or_insert_with(|| MipGen::new(device));
        for group in dirty.chunk_by(|a, b| a.0 == b.0) {
            let Some(page) = self.pages[group[0].0].as_ref() else { continue };
            let mut r = group.iter().fold(group[0].1, |u, &(_, r)| [u[0].min(r[0]), u[1].min(r[1]), u[2].max(r[2]), u[3].max(r[3])]);
            for level in 1..MIP_LEVELS as usize {
                r = [r[0] / 2, r[1] / 2, r[2].div_ceil(2), r[3].div_ceil(2)];
                let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                    label: Some("osu-render ui mip"),
                    color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                        view: &page.mip_views[level],
                        depth_slice: None,
                        resolve_target: None,
                        ops: wgpu::Operations { load: wgpu::LoadOp::Load, store: wgpu::StoreOp::Store },
                    })],
                    depth_stencil_attachment: None,
                    timestamp_writes: None,
                    occlusion_query_set: None,
                    multiview_mask: None,
                });
                pass.set_pipeline(&mip.pipeline);
                pass.set_bind_group(0, &page.mip_groups[level - 1], &[]);
                pass.set_scissor_rect(r[0] as u32, r[1] as u32, (r[2] - r[0]) as u32, (r[3] - r[1]) as u32);
                pass.draw(0..3, 0..1);
            }
        }
    }

    /// (atlas pages made, own textures made) now.
    pub fn counts(&self) -> (usize, usize) {
        let live = self.pages.iter().flatten();
        let own = live.clone().filter(|p| p.global == STANDALONE).count();
        (live.count() - own, own)
    }

    /// Page slots are used up to this many, so a bind group set count stays small.
    pub fn page_count(&self) -> usize {
        self.pages.len()
    }

    /// The slot of the page the registry numbered `global`, made (with its white pixel) when this renderer has none yet.
    fn page_slot(&mut self, device: &wgpu::Device, global: u32) -> (usize, bool) {
        if let Some(&slot) = self.by_global.get(&global) {
            return (slot, false);
        }
        // no window yet: the first picture makes the texture its size (`fit`)
        let (texture, view) = make_page_texture(device, [MIN_WINDOW; 2]);
        let page = Some(UiPage { _mem: crate::gpu_mem::Tracked::new(crate::gpu_mem::Kind::UiPages, crate::gpu_mem::texture_bytes(MIN_WINDOW, MIN_WINDOW, 4, MIP_LEVELS)), size: [0; 2], bounds: [0, 0, 0, 0], texture, view, global, mip_views: Vec::new(), mip_groups: Vec::new(), live: 0 });
        let slot = match self.pages.iter().position(Option::is_none) {
            Some(i) => {
                self.pages[i] = page;
                i
            }
            None => {
                self.pages.push(page);
                self.pages.len() - 1
            }
        };
        self.by_global.insert(global, slot);
        (slot, true)
    }

    /// Writes a registered picture (with its padding and mipmap levels) at the place its registration gave it, and returns
    /// where it is plus the index of the page slot when that page is new to this renderer (its bind group set must be made
    /// again).
    pub fn add(&mut self, device: &wgpu::Device, queue: &wgpu::Queue, data: &UiImageData) -> Option<(UiRect, Option<usize>)> {
        if data.place.page == STANDALONE {
            return self.add_standalone(device, queue, data);
        }
        let (w, h) = (data.w as usize, data.h as usize);
        let (slot, fresh) = self.page_slot(device, data.place.page);
        let (x, y) = (data.place.x as usize, data.place.y as usize);
        let page = self.pages[slot].as_mut()?;
        page.live += 1;
        let rect = block_rect((x, y, w, h));
        let remade = self.fit(device, queue, slot, rect);
        let mut block = vec![0u8; (rect[2] - rect[0]) * (rect[3] - rect[1]) * 4];
        write_block(&mut block, rect[2] - rect[0], (rect[0], rect[1]), &data.rgba, (x, y, w, h), (data.wrap_s, data.wrap_t));
        self.write_region(device, queue, slot, rect, &block);
        let s = UI_PAGE as f32;
        let (fx, fy) = (x as f32, y as f32);
        let page_px = self.window(slot as u32);
        Some((UiRect { page: slot as u32, rect: [fx / s, fy / s, (fx + w as f32) / s, (fy + h as f32) / s], size: [data.w, data.h], page_px }, (fresh || remade).then_some(slot)))
    }

    /// A picture no atlas page holds: a texture of its own at full size (framework: `TextureStore.Get` creates one with
    /// `renderer.CreateTexture` when `TextureAtlas.Add` gives none), with no padding and the mip chain the GPU makes from level 0.
    /// shortcut: the levels are the 2x2 average of the level above, with the edge texel repeated at an odd size; Direct3D11's
    /// `GenerateMips` on a size that is not a power of two is not probed, so a level may differ by a texel's weight; probe with
    /// `lazer-oracle atlas-mip-probe` on a 1704 x 1704 picture when pixels of one are compared.
    fn add_standalone(&mut self, device: &wgpu::Device, queue: &wgpu::Queue, data: &UiImageData) -> Option<(UiRect, Option<usize>)> {
        let (w, h) = (data.w, data.h);
        if w.max(h) > device.limits().max_texture_dimension_2d {
            return None;
        }
        if crate::fill::log_level() > 0 {
            println!("fill: standalone picture {w}x{h}, max alpha {} max rgb {}", data.rgba.as_chunks::<4>().0.iter().map(|p| p[3]).max().unwrap_or(0), data.rgba.as_chunks::<4>().0.iter().map(|p| p[0].max(p[1]).max(p[2])).max().unwrap_or(0));
        }
        let texture = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("osu-render ui standalone picture"),
            size: wgpu::Extent3d { width: w, height: h, depth_or_array_layers: 1 },
            mip_level_count: MIP_LEVELS,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba8Unorm,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
        });
        let view = texture.create_view(&wgpu::TextureViewDescriptor::default());
        let upload = |level: u32, lw: u32, lh: u32, px: &[u8]| write_pixels(device, queue, &texture, level, [0; 2], px, lw, lh);
        upload(0, w, h, &data.rgba);
        // level 1 reads the registry's pixels in place: a copy of a big picture would double the peak memory of its upload
        let (mut lw, mut lh, mut kept) = (w as usize, h as usize, Vec::new());
        for level in 1..MIP_LEVELS {
            let ((nw, nh), above): (_, &[u8]) = (((lw / 2).max(1), (lh / 2).max(1)), if level == 1 { &data.rgba } else { &kept });
            let mut out = vec![0u8; nw * nh * 4];
            for y in 0..nh {
                for x in 0..nw {
                    let at = |sx: usize, sy: usize| ((sy.min(lh - 1)) * lw + sx.min(lw - 1)) * 4;
                    let (a, b, c, d) = (at(2 * x, 2 * y), at(2 * x + 1, 2 * y), at(2 * x, 2 * y + 1), at(2 * x + 1, 2 * y + 1));
                    for k in 0..4 {
                        out[(y * nw + x) * 4 + k] = avg4(above[a + k], above[b + k], above[c + k], above[d + k]);
                    }
                }
            }
            upload(level, nw as u32, nh as u32, &out);
            (lw, lh, kept) = (nw, nh, out);
        }
        let page = Some(UiPage { _mem: crate::gpu_mem::Tracked::new(crate::gpu_mem::Kind::UiPages, crate::gpu_mem::texture_bytes(w, h, 4, MIP_LEVELS)), size: [w, h], bounds: [0; 4], texture, view, global: STANDALONE, mip_views: Vec::new(), mip_groups: Vec::new(), live: 1 });
        let slot = match self.pages.iter().position(Option::is_none) {
            Some(i) => {
                self.pages[i] = page;
                i
            }
            None => {
                self.pages.push(page);
                self.pages.len() - 1
            }
        };
        Some((UiRect { page: slot as u32, rect: [0.0, 0.0, 1.0, 1.0], size: [w, h], page_px: [UI_PAGE; 2] }, Some(slot)))
    }

    /// Frees a picture's room count; the page's texture is dropped when its last picture goes. Returns the page index
    /// when the page was dropped (its bind group set must be made again).
    pub fn remove(&mut self, page: u32) -> Option<usize> {
        let p = self.pages.get_mut(page as usize)?.as_mut()?;
        p.live = p.live.saturating_sub(1);
        if p.live == 0 {
            self.by_global.remove(&p.global);
            self.pages[page as usize] = None;
            // Not-yet-flushed writes to the dropped page have no texture left to make levels on.
            self.dirty.retain(|&(slot, _)| slot != page as usize);
            return Some(page as usize);
        }
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mip_rule_rounds_to_nearest_and_ties_down_except_the_gpus_values() {
        assert_eq!(avg4(10, 10, 10, 10), 10);
        // sum 41: 10.25 -> 10; sum 43: 10.75 -> 11
        assert_eq!(avg4(10, 10, 10, 11), 10);
        assert_eq!(avg4(10, 11, 11, 11), 11);
        // ties: 100.5 -> 100, 95.5 -> 96 (k = 95), 127.5 -> 127, 143.5 -> 143 (k = 143 is above 127)
        assert_eq!(avg4(100, 100, 100, 102), 100);
        assert_eq!(avg4(95, 95, 95, 97), 96);
        assert_eq!(avg4(127, 127, 127, 129), 127);
        assert_eq!(avg4(143, 143, 143, 145), 143);
        assert_eq!(avg4(255, 255, 255, 255), 255);
    }

    #[test]
    fn padding_follows_the_framework() {
        // a 4 x 2 picture with a bright left edge and a black right edge, wrap None, at (30, 40)
        let mut rgba = vec![0u8; 4 * 2 * 4];
        for y in 0..2 {
            rgba[(y * 4) * 4..(y * 4) * 4 + 4].copy_from_slice(&[200, 100, 50, 255]);
            for x in 1..3 {
                rgba[(y * 4 + x) * 4..(y * 4 + x) * 4 + 4].copy_from_slice(&[10, 20, 30, 255]);
            }
        }
        let mut page = vec![0u8; PAGE_PX * PAGE_PX * 4];
        let r = write_block(&mut page, PAGE_PX, (0, 0), &rgba, (30, 40, 4, 2), (Wrap::None, Wrap::None));
        assert_eq!(r, [18, 28, 46, 54]);
        let px = |x: usize, y: usize| -> [u8; 4] { page[(y * PAGE_PX + x) * 4..(y * PAGE_PX + x) * 4 + 4].try_into().unwrap() };
        // left padding: the left edge colour, alpha 0
        assert_eq!(px(25, 40), [200, 100, 50, 0]);
        // right padding: the right edge is black, so nothing is written
        assert_eq!(px(36, 40), [0, 0, 0, 0]);
        // top padding: the colour of the top row (columns 30.., the left one bright)
        assert_eq!(px(30, 35), [200, 100, 50, 0]);
        assert_eq!(px(31, 35), [10, 20, 30, 0]);
        // top left corner: the corner pixel
        assert_eq!(px(20, 30), [200, 100, 50, 0]);
        // the picture
        assert_eq!(px(31, 41), [10, 20, 30, 255]);
        // with Repeat the padding keeps alpha
        let mut page = vec![0u8; PAGE_PX * PAGE_PX * 4];
        write_block(&mut page, PAGE_PX, (0, 0), &rgba, (30, 40, 4, 2), (Wrap::Repeat, Wrap::Repeat));
        assert_eq!(page[(40 * PAGE_PX + 25) * 4 + 3], 255);
    }

    /// The page window of every level read back from the GPU: the four levels, tightly packed.
    fn read_levels(device: &wgpu::Device, queue: &wgpu::Queue, page: &UiPage) -> Vec<Vec<u8>> {
        let mut out = Vec::new();
        for level in 0..MIP_LEVELS {
            let (w, h) = ((page.size[0] >> level) as usize, (page.size[1] >> level) as usize);
            let row = (w * 4).next_multiple_of(256);
            let buffer = device.create_buffer(&wgpu::BufferDescriptor { label: None, size: (row * h) as u64, usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ, mapped_at_creation: false });
            let mut encoder = device.create_command_encoder(&Default::default());
            encoder.copy_texture_to_buffer(
                wgpu::TexelCopyTextureInfo { texture: &page.texture, mip_level: level, origin: wgpu::Origin3d::ZERO, aspect: wgpu::TextureAspect::All },
                wgpu::TexelCopyBufferInfo { buffer: &buffer, layout: wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(row as u32), rows_per_image: Some(h as u32) } },
                wgpu::Extent3d { width: w as u32, height: h as u32, depth_or_array_layers: 1 },
            );
            queue.submit([encoder.finish()]);
            buffer.slice(..).map_async(wgpu::MapMode::Read, |r| r.expect("map"));
            device.poll(wgpu::PollType::wait_indefinitely()).expect("poll");
            let data = buffer.slice(..).get_mapped_range().expect("range");
            let mut px = Vec::with_capacity(w * h * 4);
            for y in 0..h {
                px.extend_from_slice(&data[y * row..y * row + w * 4]);
            }
            out.push(px);
        }
        out
    }

    /// The GPU's mip chain (three small passes over what changed, the page grown by copies) is the CPU's of the full page, texel for
    /// texel, after pictures of every kind went in one after another: different sizes, wrap modes, edge colours, and enough of them to
    /// make the window grow several times.
    #[test]
    fn the_gpus_mip_levels_are_the_cpus_levels_of_the_whole_page() {
        let Ok(r) = pollster::block_on(crate::Renderer::new_offscreen(16, 16, crate::RenderConfig::default())) else {
            eprintln!("skipped: no GPU adapter");
            return;
        };
        let (device, queue) = r.gpu_for_tests();
        let mut atlas = UiAtlas::default();
        // the page as the old CPU path kept it
        let mut cpu = vec![0u8; PAGE_PX * PAGE_PX * 4];
        write_block(&mut cpu, PAGE_PX, (0, 0), &[255; 4], (0, 0, 1, 1), (Wrap::Repeat, Wrap::Repeat));
        let mut seed = 0x2545_f491_4f6c_dd1du64;
        let mut next = || {
            seed ^= seed << 13;
            seed ^= seed >> 7;
            seed ^= seed << 17;
            seed
        };
        let (mut x, mut y, mut row_h) = (25usize, 24usize, 0usize);
        for n in 0..60 {
            let (w, h) = (1 + (next() % 70) as usize, 1 + (next() % 50) as usize);
            if x + w + 24 > PAGE_PX {
                (x, y, row_h) = (24, y + row_h + 24, 0);
            }
            let rgba: Vec<u8> = (0..w * h * 4)
                .map(|i| match i % 4 {
                    3 => if n % 3 == 0 { 255 } else { (next() % 256) as u8 },
                    _ if n % 5 == 0 => 0,
                    _ => (next() % 256) as u8,
                })
                .collect();
            let wrap = [Wrap::None, Wrap::Repeat, Wrap::ClampToEdge][n % 3];
            let data = UiImageData { rgba: rgba.into(), w: w as u32, h: h as u32, wrap_s: wrap, wrap_t: [Wrap::None, Wrap::Repeat][n % 2], place: crate::ui_place::Placement { page: 7, x: x as u32, y: y as u32 }, file: None, glyph: None };
            atlas.add(device, queue, &data).expect("added");
            let rect = block_rect((x, y, w, h));
            let mut block = vec![0u8; (rect[2] - rect[0]) * (rect[3] - rect[1]) * 4];
            write_block(&mut block, rect[2] - rect[0], (rect[0], rect[1]), &data.rgba, (x, y, w, h), (data.wrap_s, data.wrap_t));
            for ry in rect[1]..rect[3] {
                let from = ((ry - rect[1]) * (rect[2] - rect[0])) * 4;
                cpu[(ry * PAGE_PX + rect[0]) * 4..(ry * PAGE_PX + rect[2]) * 4].copy_from_slice(&block[from..from + (rect[2] - rect[0]) * 4]);
            }
            x += w + 24;
            row_h = row_h.max(h);
        }
        atlas.flush(device, queue);
        let page = atlas.pages.iter().flatten().next().expect("one page");
        assert!(page.size[0] > MIN_WINDOW, "the window grew: {:?}", page.size);
        let gpu = read_levels(device, queue, page);
        // the whole window's chain from level 0, made the old way
        let [ww, wh] = [page.size[0] as usize, page.size[1] as usize];
        let mut level0 = vec![0u8; ww * wh * 4];
        for yy in 0..wh {
            level0[yy * ww * 4..(yy + 1) * ww * 4].copy_from_slice(&cpu[yy * PAGE_PX * 4..yy * PAGE_PX * 4 + ww * 4]);
        }
        let mut above = level0;
        for (level, got) in gpu.iter().enumerate() {
            if level > 0 {
                let (dw, dh) = (ww >> level, wh >> level);
                let mut here = vec![0u8; dw * dh * 4];
                downsample(&above, &mut here, dw, [0, 0, dw, dh]);
                above = here;
            }
            let bad = got.iter().zip(&above).position(|(a, b)| a != b);
            assert!(bad.is_none(), "level {level} differs at byte {:?} of {} (gpu {:?}, cpu {:?})", bad, got.len(), bad.map(|i| got[i]), bad.map(|i| above[i]));
        }
    }

    /// Presizing reaches the final window at once (fresh page and held page alike), with the sequential uploads' texels.
    #[test]
    fn presizing_a_batch_reaches_the_final_window_at_once_with_the_same_texels() {
        let Ok(r) = pollster::block_on(crate::Renderer::new_offscreen(16, 16, crate::RenderConfig::default())) else {
            eprintln!("skipped: no GPU adapter");
            return;
        };
        let (device, queue) = r.gpu_for_tests();
        // pictures whose bounds force several window sizes when uploaded one by one
        let places: [(usize, usize, usize, usize); 6] = [(25, 24, 20, 20), (100, 24, 150, 80), (300, 24, 200, 300), (25, 400, 400, 200), (500, 400, 120, 120), (25, 700, 600, 120)];
        let mut seed = 0x2545_f491_4f6c_dd1du64;
        let mut datas = Vec::new();
        for &(x, y, w, h) in &places {
            let rgba: Vec<u8> = (0..w * h * 4)
                .map(|i| {
                    if i % 4 == 3 {
                        255
                    } else {
                        seed ^= seed << 13;
                        seed ^= seed >> 7;
                        seed ^= seed << 17;
                        (seed % 256) as u8
                    }
                })
                .collect();
            datas.push(UiImageData { rgba: rgba.into(), w: w as u32, h: h as u32, wrap_s: Wrap::None, wrap_t: Wrap::None, place: crate::ui_place::Placement { page: 7, x: x as u32, y: y as u32 }, file: None, glyph: None });
        }
        let size_of = |a: &UiAtlas| a.pages.iter().flatten().next().expect("one page").size;
        let levels_of = |a: &mut UiAtlas| {
            a.flush(device, queue);
            read_levels(device, queue, a.pages.iter().flatten().next().expect("one page"))
        };
        let rects: Vec<(u32, [usize; 4])> = datas.iter().map(|d| (7, block_rect((d.place.x as usize, d.place.y as usize, d.w as usize, d.h as usize)))).collect();

        // sequential control: several distinct window sizes on the way to the final one
        let mut seq = UiAtlas::default();
        let mut sizes = Vec::new();
        for d in &datas {
            seq.add(device, queue, d).expect("added");
            sizes.push(size_of(&seq));
        }
        let final_size = *sizes.last().expect("one size");
        let distinct: std::collections::HashSet<_> = sizes.iter().collect();
        assert!(distinct.len() > 1, "the control grows several times: {sizes:?}");
        let seq_levels = levels_of(&mut seq);

        // A separate frame for each new glyph, including frames that grow the page.
        let mut inline = UiAtlas::default();
        for d in &datas {
            inline.add(device, queue, d).expect("added");
            let mut frame = device.create_command_encoder(&wgpu::CommandEncoderDescriptor::default());
            inline.encode_mips(device, &mut frame);
            assert!(inline.dirty.is_empty());
            queue.submit([frame.finish()]);
        }
        assert_eq!(levels_of(&mut inline), seq_levels, "per-frame mip updates changed texels");

        // presized from empty: the final window from the first upload on
        let mut pre = UiAtlas::default();
        pre.presize_batch(device, &rects);
        let mut pre_sizes = Vec::new();
        for d in &datas {
            pre.add(device, queue, d).expect("added");
            pre_sizes.push(size_of(&pre));
        }
        assert!(pre_sizes.iter().all(|s| *s == final_size), "presized from empty: {pre_sizes:?}");
        assert_eq!(levels_of(&mut pre), seq_levels, "presized texels differ from the sequential ones");

        // presized on a page already holding the first picture: one growth, to the final window
        let mut grown = UiAtlas::default();
        grown.add(device, queue, &datas[0]).expect("added");
        assert_ne!(size_of(&grown), final_size, "the first picture alone is small");
        grown.presize_batch(device, &rects[1..]);
        for d in &datas[1..] {
            grown.add(device, queue, d).expect("added");
            assert_eq!(size_of(&grown), final_size, "one growth to the final window");
        }
        assert_eq!(levels_of(&mut grown), seq_levels, "grown texels differ from the sequential ones");
    }
}
