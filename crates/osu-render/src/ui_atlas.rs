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
//!   is made here on the CPU for the part of the page that changed (a mip texel depends on its 2x2 cell only, so a changed
//!   region needs only the cells it touches, in every level), with the rule Direct3D11 on the oracle's GPU follows: a plain
//!   average of the four straight RGBA texels, rounded to nearest; an exact tie goes down, except for the values 15, 31, ...,
//!   111 (below 127) of a tie `k + 0.5`, which go up (`avg4`; PROVEN on an RTX 2060 by `lazer-oracle atlas-mip-probe`, 87040
//!   texels of random data and every tie value 0..254, no exception).

use crate::builder::UiRect;
use crate::registry::UiImageData;
use crate::ui::Wrap;
use crate::ui_place::{keeps_alpha, PAD, STANDALONE};
use std::collections::HashMap;

pub(crate) use crate::ui_place::UI_PAGE;
/// Level 0 plus `IRenderer.MAX_MIPMAP_LEVELS`.
pub(crate) const MIP_LEVELS: u32 = 4;
/// Pages one bind group shows.
pub(crate) const PAGES_PER_SET: u32 = 8;

const PAGE_PX: usize = UI_PAGE as usize;
/// A texel of a picture's block can be read from the mip level 3 cell next to it: 8 + the 8 of the cell, past the 12 of padding.
const REACH: u32 = 16;
/// The smallest window of a page: 8 cells of the last mip level.
const MIN_WINDOW: u32 = 64;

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
    /// Levels 0 to 2 as they are on the GPU (level 3 is written without a copy kept): the pixels the next level is made from.
    levels: [Vec<u8>; 3],
    /// Width and height of level 0 of `levels` (what the page needs, powers of two like the GPU window; level k is `>> k`).
    cpu: [usize; 2],
    /// Pictures on the page not yet removed.
    live: u32,
}

#[derive(Default)]
pub(crate) struct UiAtlas {
    pub pages: Vec<Option<UiPage>>,
    by_global: HashMap<u32, usize>,
    scratch: Vec<u8>,
    level3: Vec<u8>,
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

/// The texels of `dst` (a level of `dw` x `dh`) inside `rect` made from `src` (the level above, `2 * dw` wide).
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
fn write_block(l0: &mut [u8], stride: usize, rgba: &[u8], (x, y, w, h): (usize, usize, usize, usize), wrap: (Wrap, Wrap)) -> Rect {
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
        let i = (py * stride + px) * 4;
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
        let d = ((y + row) * stride + x) * 4;
        l0[d..d + w * 4].copy_from_slice(&rgba[row * w * 4..(row + 1) * w * 4]);
    }
    clip(xi - padi, yi - padi, xi + wi + padi, yi + hi + padi)
}

fn make_page_texture(device: &wgpu::Device, size: [u32; 2]) -> (wgpu::Texture, wgpu::TextureView) {
    let texture = device.create_texture(&wgpu::TextureDescriptor {
        label: Some("osu-render ui page"),
        size: wgpu::Extent3d { width: size[0], height: size[1], depth_or_array_layers: 1 },
        mip_level_count: MIP_LEVELS,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: wgpu::TextureFormat::Rgba8Unorm,
        usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
        view_formats: &[],
    });
    let view = texture.create_view(&wgpu::TextureViewDescriptor::default());
    (texture, view)
}

impl UiPage {
    /// Makes the CPU levels cover texels up to `need` (x, y): the next powers of two, as the GPU window; rows are laid out again.
    fn reshape_cpu(&mut self, need: [usize; 2]) {
        let [w, h] = need.map(|v| v.min(PAGE_PX).next_power_of_two().clamp(MIN_WINDOW as usize, PAGE_PX));
        let [ow, oh] = self.cpu;
        if w <= ow && h <= oh {
            return;
        }
        let (nw, nh) = (w.max(ow), h.max(oh));
        for (k, lv) in self.levels.iter_mut().enumerate() {
            let (sw, sh, dw, dh) = (ow >> k, oh >> k, nw >> k, nh >> k);
            let mut n = vec![0u8; dw * dh * 4];
            for y in 0..sh {
                n[y * dw * 4..(y * dw + sw) * 4].copy_from_slice(&lv[y * sw * 4..(y * sw + sw) * 4]);
            }
            *lv = n;
        }
        self.cpu = [nw, nh];
    }
}

impl UiAtlas {
    /// The size in texels of the page texture a picture is on; the whole page for a picture with a texture of its own.
    pub fn window(&self, slot: u32) -> [u32; 2] {
        match self.pages.get(slot as usize).and_then(Option::as_ref) {
            Some(p) if p.global != STANDALONE => p.size,
            _ => [UI_PAGE; 2],
        }
    }

    /// Makes the page's texture cover the block just written (`rect`, in page texels) and what it reaches, writing it to the GPU;
    /// true when the texture was made again (the bind group set must be made again).
    fn fit(&mut self, device: &wgpu::Device, queue: &wgpu::Queue, slot: usize, rect: Rect) -> bool {
        let page = self.pages[slot].as_mut().expect("page");
        let reach = REACH as usize;
        page.bounds = [0, 0, page.bounds[2].max((rect[2] + reach).min(PAGE_PX) as u32), page.bounds[3].max((rect[3] + reach).min(PAGE_PX) as u32)];
        let [w, h] = [page.bounds[2], page.bounds[3]].map(|v| v.next_power_of_two().clamp(MIN_WINDOW, UI_PAGE));
        if page.size[0] >= w && page.size[1] >= h {
            self.commit(queue, slot, rect);
            return false;
        }
        (page.texture, page.view) = make_page_texture(device, [w, h]);
        page._mem.set(crate::gpu_mem::texture_bytes(w, h, 4, MIP_LEVELS));
        page.size = [w, h];
        self.commit(queue, slot, [0, 0, w as usize, h as usize]);
        true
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
        let (texture, view) = make_page_texture(device, [MIN_WINDOW; 2]);
        let m = MIN_WINDOW as usize;
        let levels = [vec![0u8; m * m * 4], vec![0u8; m * m], vec![0u8; m * m / 4]];
        let page = Some(UiPage { _mem: crate::gpu_mem::Tracked::new(crate::gpu_mem::Kind::UiPages, crate::gpu_mem::texture_bytes(MIN_WINDOW, MIN_WINDOW, 4, MIP_LEVELS)), size: [0; 2], bounds: [0, 0, 0, 0], texture, view, global, levels, cpu: [m, m], live: 0 });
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
        // framework: TextureAtlas.Reset writes a white pixel with Repeat padding at (0, 0)
        // (only the page's copy: a window that reaches (0, 0) is written whole from the copy)
        write_block(&mut self.pages[slot].as_mut().expect("just made").levels[0], m, &[255; 4], (0, 0, 1, 1), (Wrap::Repeat, Wrap::Repeat));
        (slot, true)
    }

    /// Writes the changed rectangle of level 0 to the GPU and makes the three levels below it for the cells it touches.
    fn commit(&mut self, queue: &wgpu::Queue, slot: usize, rect: Rect) {
        let page = self.pages[slot].as_mut().expect("page");
        let write = |queue: &wgpu::Queue, level: u32, r: Rect, row_stride: usize, data: &[u8], scratch: &mut Vec<u8>| {
            let (w, h) = (r[2] - r[0], r[3] - r[1]);
            scratch.clear();
            for y in r[1]..r[3] {
                scratch.extend_from_slice(&data[(y * row_stride + r[0]) * 4..(y * row_stride + r[2]) * 4]);
            }
            queue.write_texture(
                wgpu::TexelCopyTextureInfo {
                    texture: &page.texture,
                    mip_level: level,
                    origin: wgpu::Origin3d { x: r[0] as u32, y: r[1] as u32, z: 0 },
                    aspect: wgpu::TextureAspect::All,
                },
                scratch,
                wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(w as u32 * 4), rows_per_image: Some(h as u32) },
                wgpu::Extent3d { width: w as u32, height: h as u32, depth_or_array_layers: 1 },
            );
        };
        let [cw, ch] = page.cpu;
        write(queue, 0, rect, cw, &page.levels[0], &mut self.scratch);
        let mut r = rect;
        for level in 1..MIP_LEVELS as usize {
            // the cells of this level that the changed texels of the level above fall in
            r = [r[0] / 2, r[1] / 2, r[2].div_ceil(2), r[3].div_ceil(2)];
            let dw = cw >> level;
            if level < 3 {
                let (above, here) = page.levels.split_at_mut(level);
                downsample(&above[level - 1], &mut here[0], dw, r);
                write(queue, level as u32, r, dw, &page.levels[level], &mut self.scratch);
            } else {
                // level 3 is written without a copy kept; its scratch is reused from upload to upload
                self.level3.resize(dw * (ch >> 3) * 4, 0);
                downsample(&page.levels[2], &mut self.level3, dw, r);
                write(queue, 3, r, dw, &self.level3, &mut self.scratch);
            }
        }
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
        page.reshape_cpu([x + w + PAD as usize + REACH as usize, y + h + PAD as usize + REACH as usize]);
        let stride = page.cpu[0];
        let rect = write_block(&mut page.levels[0], stride, &data.rgba, (x, y, w, h), (data.wrap_s, data.wrap_t));
        let remade = self.fit(device, queue, slot, rect);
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
        let upload = |level: u32, lw: u32, lh: u32, px: &[u8]| {
            queue.write_texture(
                wgpu::TexelCopyTextureInfo { texture: &texture, mip_level: level, origin: wgpu::Origin3d::ZERO, aspect: wgpu::TextureAspect::All },
                px,
                wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(lw * 4), rows_per_image: Some(lh) },
                wgpu::Extent3d { width: lw, height: lh, depth_or_array_layers: 1 },
            );
        };
        upload(0, w, h, &data.rgba);
        let (mut lw, mut lh) = (w as usize, h as usize);
        let mut above = data.rgba.clone();
        for level in 1..MIP_LEVELS {
            let (nw, nh) = ((lw / 2).max(1), (lh / 2).max(1));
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
            (lw, lh, above) = (nw, nh, out);
        }
        let page = Some(UiPage { _mem: crate::gpu_mem::Tracked::new(crate::gpu_mem::Kind::UiPages, crate::gpu_mem::texture_bytes(w, h, 4, MIP_LEVELS)), size: [w, h], bounds: [0; 4], texture, view, global: STANDALONE, levels: [Vec::new(), Vec::new(), Vec::new()], cpu: [0; 2], live: 1 });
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
        let r = write_block(&mut page, PAGE_PX, &rgba, (30, 40, 4, 2), (Wrap::None, Wrap::None));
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
        write_block(&mut page, PAGE_PX, &rgba, (30, 40, 4, 2), (Wrap::Repeat, Wrap::Repeat));
        assert_eq!(page[(40 * PAGE_PX + 25) * 4 + 3], 255);
    }
}
