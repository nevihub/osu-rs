//! The data a frame's draws read (instances, masks, pass and effect parameters), uploaded as one block.
//!
//! Every pass that is preceded by buffer copies costs a DX12 command list for the copies, and every list a `Reset`, a `Close` and its
//! share of `ExecuteCommandLists` (wgpu makes one more for each pass's barriers). So nothing is copied between the passes of a frame, and on
//! DX12 nothing is copied at all: the draws read the mapped (write-combined) memory the block was written to.
use super::*;
use crate::builder::{EffectRec, FrameBuilder, PASS_STRIDE, PassParams};

/// The smallest block. A play frame needs 10 to 60 KB; a bigger frame takes the next power of two.
const MIN_BLOCK: u64 = 128 << 10;

enum Store {
    /// Mapped chunks, one a frame, that the GPU reads directly. The belt maps a chunk again when its frame is done.
    Mapped(wgpu::util::StagingBelt),
    /// A GPU-only buffer, written by one copy at the start of the frame.
    Copied(GrowBuf),
}

/// Where each kind of data starts in the block. The masks are at 0, where their bind group shows them.
#[derive(Clone, Copy, Default)]
pub(super) struct Offsets {
    pub shapes: u64,
    pub sliders: u64,
    pub quads: u64,
    pub runs: u64,
    pub passes: u64,
    pub effects: u64,
}

pub(super) struct FrameBlock {
    store: Store,
    /// The buffer of the frame being drawn.
    pub buf: Option<wgpu::Buffer>,
    pub at: Offsets,
}

impl FrameBlock {
    pub fn new(device: &wgpu::Device, backend: wgpu::Backend) -> Self {
        let usage = wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::STORAGE;
        let store = if backend == wgpu::Backend::Dx12 && device.features().contains(wgpu::Features::MAPPABLE_PRIMARY_BUFFERS) {
            Store::Mapped(wgpu::util::StagingBelt::new_with_buffer_usages(device.clone(), MIN_BLOCK, usage))
        } else {
            Store::Copied(GrowBuf::new(device, "frame block", usage))
        };
        Self { store, buf: None, at: Offsets::default() }
    }

    /// Writes what `b` built. Returns the bytes written. A frame without UI quads has no masks and no pass parameters.
    pub fn write(&mut self, device: &wgpu::Device, belt: &mut wgpu::util::StagingBelt, encoder: &mut wgpu::CommandEncoder, b: &FrameBuilder) -> u64 {
        let ui = !b.ui.is_empty() || !b.sprite_runs.is_empty();
        let masks: &[u8] = if ui { bytemuck::cast_slice(&b.masks) } else { &[] };
        let lists: [&[u8]; 5] = [masks, bytemuck::cast_slice(&b.shapes), bytemuck::cast_slice(&b.sliders), bytemuck::cast_slice(&b.ui), bytemuck::cast_slice(&b.sprite_runs)];
        let passes: &[PassParams] = if ui { &b.passes } else { &[] };
        let mut end = 0u64;
        let mut starts = [0u64; 5];
        for (start, list) in starts.iter_mut().zip(lists) {
            *start = end;
            end += list.len() as u64; // every record is a multiple of 4 bytes, the alignment a vertex buffer's offset needs
        }
        // the slots of parameters bound with a dynamic offset (`PARAM_STRIDE` is a multiple of `PASS_STRIDE`)
        let pass_at = end.next_multiple_of(PASS_STRIDE);
        let effect_at = pass_at + passes.len() as u64 * PASS_STRIDE;
        let total = effect_at + b.effects.len() as u64 * PARAM_STRIDE;
        self.at = Offsets { shapes: starts[1], sliders: starts[2], quads: starts[3], runs: starts[4], passes: pass_at, effects: effect_at };
        let Some(size) = wgpu::BufferSize::new(total) else { return 0 };
        let mut view = match &mut self.store {
            Store::Mapped(chunks) => {
                // a whole chunk, so that every block starts at 0
                let size = wgpu::BufferSize::new(total.next_power_of_two().max(MIN_BLOCK)).expect("not zero");
                let slice = chunks.allocate(size, wgpu::BufferSize::new(PASS_STRIDE).expect("not zero"));
                debug_assert_eq!(slice.offset(), 0);
                self.buf = Some(slice.buffer().clone());
                slice.get_mapped_range_mut().expect("the belt's chunk is mapped")
            }
            Store::Copied(buf) => {
                buf.reserve(device, total);
                self.buf = Some(buf.buf.clone());
                belt.write_buffer(encoder, &buf.buf, 0, size)
            }
        };
        let mut written = 0;
        let mut put = |at: u64, data: &[u8]| {
            written += data.len() as u64;
            view.slice(at as usize..at as usize + data.len()).copy_from_slice(data);
        };
        for (start, list) in starts.into_iter().zip(lists).filter(|(_, l)| !l.is_empty()) {
            put(start, list);
        }
        for (k, p) in passes.iter().enumerate() {
            put(pass_at + k as u64 * PASS_STRIDE, bytemuck::bytes_of(p));
        }
        for (k, EffectRec { params, .. }) in b.effects.iter().enumerate() {
            put(effect_at + k as u64 * PARAM_STRIDE, bytemuck::bytes_of(params));
        }
        written
    }

    /// Call when the frame is recorded, before `encoder` is submitted.
    pub fn finish(&mut self, encoder: &wgpu::CommandEncoder) {
        if let Store::Mapped(chunks) = &mut self.store {
            chunks.finish_and_recall_on_submit(encoder);
        }
    }

    pub fn buffer(&self) -> &wgpu::Buffer {
        self.buf.as_ref().expect("a frame that draws wrote its block")
    }
}

#[repr(C)]
#[derive(Clone, Copy, PartialEq, Pod, Zeroable)]
pub(super) struct Globals {
    pub vp_off: [f32; 4],
    pub misc: [f32; 4],
}

/// Dynamic-offset stride of the `Globals` slots.
const GLOBALS_STRIDE: u64 = 256;
/// More than the scenes of a frame (at most four), so a slot this frame uses is never written again in it.
const GLOBALS_SLOTS: usize = 8;

/// The `Globals` of the last few layouts: a frame draws with one or two that hardly ever change, so they are written once.
pub(super) struct GlobalsSlots {
    buf: wgpu::Buffer,
    slots: [(Globals, u64); GLOBALS_SLOTS],
}

impl GlobalsSlots {
    pub fn new(device: &wgpu::Device) -> Self {
        let buf = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("osu-render globals"),
            size: GLOBALS_STRIDE * GLOBALS_SLOTS as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        Self { buf, slots: [(Globals::zeroed(), 0); GLOBALS_SLOTS] }
    }

    /// The dynamic offset of `g`, written before the frame's submit when no slot holds it.
    pub fn offset(&mut self, queue: &wgpu::Queue, g: Globals, frame: u64) -> u32 {
        let k = self.slots.iter().position(|(have, _)| *have == g).unwrap_or_else(|| {
            let k = (0..GLOBALS_SLOTS).min_by_key(|k| self.slots[*k].1).expect("slots");
            queue.write_buffer(&self.buf, k as u64 * GLOBALS_STRIDE, bytemuck::bytes_of(&g));
            self.slots[k].0 = g;
            k
        });
        self.slots[k].1 = frame;
        (k as u64 * GLOBALS_STRIDE) as u32
    }

    pub fn binding(&self) -> wgpu::BindingResource<'_> {
        wgpu::BindingResource::Buffer(wgpu::BufferBinding { buffer: &self.buf, offset: 0, size: wgpu::BufferSize::new(std::mem::size_of::<Globals>() as u64) })
    }
}
