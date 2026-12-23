//! Pixel uploads in pieces of one size.

use std::sync::atomic::{AtomicUsize, Ordering::Relaxed};

/// The most pixel bytes in one piece (a longer row goes alone). DX12 pads each row to 256 bytes, so its buffer can be a little bigger.
const BAND_BYTES: usize = 1 << 20;
/// The pixel bytes that may wait for a submit (see [`write_pixels`]).
const PENDING_BYTES: usize = 2 << 20;
static PENDING: AtomicUsize = AtomicUsize::new(0);

/// Writes `data` (`w` x `h` RGBA8 texels, rows without gaps) to `texture` at `at`, a band of rows at a time.
///
/// `Queue::write_texture` makes a staging buffer sized for the picture it is given, and the NVIDIA DX12 driver keeps the
/// memory of a freed one for the next buffer of that size: whole pictures left about 60 MB of upload buffers in RAM, one
/// for every size a session had met. Bands fit the allocator's shared blocks, so later uploads reuse the first ones' memory.
///
/// wgpu holds each buffer until the next submit, and the driver never gives back what it grew to (measured with plain D3D12). So
/// the writes go to the GPU every 2 MB, without waiting for it: a skin load reuses a few buffers instead of piling up 20 MB.
#[allow(clippy::too_many_arguments)]
pub(crate) fn write_pixels(device: &wgpu::Device, queue: &wgpu::Queue, texture: &wgpu::Texture, mip_level: u32, at: [u32; 2], data: &[u8], w: u32, h: u32) {
    let row = w as usize * 4;
    let rows = (BAND_BYTES / row.max(1)).max(1);
    for (i, band) in data[..row * h as usize].chunks(row * rows).enumerate() {
        let n = (band.len() / row) as u32;
        queue.write_texture(
            wgpu::TexelCopyTextureInfo { texture, mip_level, origin: wgpu::Origin3d { x: at[0], y: at[1] + (i * rows) as u32, z: 0 }, aspect: wgpu::TextureAspect::All },
            band,
            wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(w * 4), rows_per_image: Some(n) },
            wgpu::Extent3d { width: w, height: n, depth_or_array_layers: 1 },
        );
        if PENDING.fetch_add(band.len(), Relaxed) + band.len() >= PENDING_BYTES {
            PENDING.store(0, Relaxed);
            queue.submit(std::iter::empty());
            let _ = device.poll(wgpu::PollType::Poll);
        }
    }
}
