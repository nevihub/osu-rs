//! Counts the bytes of every GPU texture and buffer this crate makes, by kind, as they are made and dropped (our own
//! count from the sizes we ask for; the driver may round up). A relaxed atomic add per resource, nothing per frame.

use std::sync::atomic::{AtomicU64, Ordering::Relaxed};

#[derive(Clone, Copy)]
pub(crate) enum Kind {
    /// Pages of the UI atlas (`UiPage`, with mip levels) and the standalone pictures the UI atlas holds.
    UiPages,
    /// Pages of `Renderer::add_image` (the sprite path).
    ImagePages,
    /// The glyph and sprite atlas of `text.rs`.
    GlyphAtlas,
    /// `Renderer::create_picture` textures (beatmap backgrounds, the rounded frame texture).
    Pictures,
    /// Frame buffers of buffered containers (main buffer and the two effect buffers).
    FrameBuffers,
    /// The depth and stencil attachment.
    Depth,
    /// The offscreen colour target (windowed renderers: the surface's images belong to the driver and are not counted).
    Target,
    /// Instance, mesh, mask and parameter buffers.
    Buffers,
}
const KINDS: usize = 8;

static BYTES: [AtomicU64; KINDS] = [const { AtomicU64::new(0) }; KINDS];

/// Bytes of a 2D texture with `mips` levels of `bpp` bytes per texel.
pub(crate) fn texture_bytes(w: u32, h: u32, bpp: u32, mips: u32) -> u64 {
    (0..mips).map(|l| u64::from((w >> l).max(1)) * u64::from((h >> l).max(1)) * u64::from(bpp)).sum()
}

/// A share of the count that is given back when it drops. Keep it in the struct that owns the resource.
pub(crate) struct Tracked {
    kind: Kind,
    bytes: u64,
}

impl Tracked {
    pub(crate) fn new(kind: Kind, bytes: u64) -> Self {
        BYTES[kind as usize].fetch_add(bytes, Relaxed);
        Self { kind, bytes }
    }
    /// The resource was replaced by one of `bytes`.
    pub(crate) fn set(&mut self, bytes: u64) {
        let slot = &BYTES[self.kind as usize];
        slot.fetch_add(bytes, Relaxed);
        slot.fetch_sub(self.bytes, Relaxed);
        self.bytes = bytes;
    }
}

impl Drop for Tracked {
    fn drop(&mut self) {
        BYTES[self.kind as usize].fetch_sub(self.bytes, Relaxed);
    }
}

/// Bytes of GPU memory this crate holds right now, by kind (see [`gpu_memory`]).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct GpuMemory {
    pub ui_pages: u64,
    pub image_pages: u64,
    pub glyph_atlas: u64,
    pub pictures: u64,
    pub frame_buffers: u64,
    pub depth: u64,
    pub target: u64,
    pub buffers: u64,
}

impl GpuMemory {
    pub fn total(&self) -> u64 {
        self.ui_pages + self.image_pages + self.glyph_atlas + self.pictures + self.frame_buffers + self.depth + self.target + self.buffers
    }
}

/// What every renderer of this process holds now. Does not count the swap chain's images, the staging belt's 1 MiB chunks
/// or what the driver adds for alignment.
pub fn gpu_memory() -> GpuMemory {
    let g = |k: Kind| BYTES[k as usize].load(Relaxed);
    GpuMemory {
        ui_pages: g(Kind::UiPages),
        image_pages: g(Kind::ImagePages),
        glyph_atlas: g(Kind::GlyphAtlas),
        pictures: g(Kind::Pictures),
        frame_buffers: g(Kind::FrameBuffers),
        depth: g(Kind::Depth),
        target: g(Kind::Target),
        buffers: g(Kind::Buffers),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mip_chain_bytes() {
        assert_eq!(texture_bytes(1024, 1024, 4, 1), 4 << 20);
        assert_eq!(texture_bytes(4, 4, 4, 4), (16 + 4 + 1 + 1) * 4);
    }
}
