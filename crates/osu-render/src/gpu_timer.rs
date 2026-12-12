//! GPU time of each render pass of a frame, from timestamp queries read back a frame or two later.
//!
//! A ring of `SLOTS` slots, each with a query set of `2 * MAX_PASSES` entries, a buffer the queries resolve into and a buffer that
//! can be mapped. A frame takes a free slot, writes each pass's start and end into it, resolves and copies the result
//! and maps the copy after submit. The renderer never waits: it polls the device without blocking, picks up the
//! slots whose map has completed, and reports the newest result. If every slot is still in flight the frame is
//! simply not timed.

use std::sync::Arc;
use std::sync::atomic::{AtomicU8, Ordering};
use std::time::Duration;

use crate::config::{PassKind, PASS_KINDS};

const SLOTS: usize = 3;
/// Passes timed in one frame; later passes of the frame are not timed.
const MAX_PASSES: usize = 12;

struct Slot {
    queries: wgpu::QuerySet,
    resolve: wgpu::Buffer,
    readback: wgpu::Buffer,
    /// 0 map pending, 1 mapped, 2 map failed.
    ready: Arc<AtomicU8>,
    /// Submitted; the readback map was requested and has not been collected yet.
    mapping: bool,
    /// The kind of each timed pass, in order, and how many there are.
    kinds: [PassKind; MAX_PASSES],
    n: usize,
}

pub(crate) struct GpuTimer {
    slots: Vec<Slot>,
    /// Nanoseconds per timestamp tick.
    period: f32,
    current: Option<usize>,
}

impl GpuTimer {
    pub fn new(device: &wgpu::Device, queue: &wgpu::Queue) -> Self {
        let slots = (0..SLOTS)
            .map(|_| Slot {
                queries: device.create_query_set(&wgpu::QuerySetDescriptor {
                    label: Some("osu-render timestamps"),
                    ty: wgpu::QueryType::Timestamp,
                    count: (2 * MAX_PASSES) as u32,
                }),
                resolve: device.create_buffer(&wgpu::BufferDescriptor {
                    label: Some("osu-render timestamp resolve"),
                    size: (16 * MAX_PASSES) as u64,
                    usage: wgpu::BufferUsages::QUERY_RESOLVE | wgpu::BufferUsages::COPY_SRC,
                    mapped_at_creation: false,
                }),
                readback: device.create_buffer(&wgpu::BufferDescriptor {
                    label: Some("osu-render timestamp readback"),
                    size: (16 * MAX_PASSES) as u64,
                    usage: wgpu::BufferUsages::MAP_READ | wgpu::BufferUsages::COPY_DST,
                    mapped_at_creation: false,
                }),
                ready: Arc::new(AtomicU8::new(0)),
                mapping: false,
                kinds: [PassKind::Scene; MAX_PASSES],
                n: 0,
            })
            .collect();
        Self { slots, period: queue.get_timestamp_period(), current: None }
    }

    /// The newest result that has arrived since the last call, or `None` (a frame is never reported twice). Picks up finished
    /// readbacks first (does not block).
    pub fn collect(&mut self, device: &wgpu::Device) -> Option<(Duration, [u64; PASS_KINDS])> {
        let _ = device.poll(wgpu::PollType::Poll);
        let mut fresh = None;
        for s in self.slots.iter_mut().filter(|s| s.mapping) {
            let done = s.ready.swap(0, Ordering::Acquire);
            if done == 0 {
                continue;
            }
            s.mapping = false;
            if done != 1 {
                continue;
            }
            let slice = s.readback.slice(..(16 * s.n) as u64);
            if let Ok(data) = slice.get_mapped_range() {
                let mut per = [0u64; PASS_KINDS];
                // A pair with its end before its start is not a measurement: on Metal the resolved end sample
                // sometimes lags a frame or two behind the start (raw pairs from the M4 showed ends repeating an
                // earlier frame's end while starts were fresh), which used to be reported as a 0 ns frame.
                // Such a result is dropped whole, so the caller keeps showing no GPU time until a sound one lands.
                let mut sound = true;
                for k in 0..s.n {
                    let t0 = u64::from_le_bytes(data[16 * k..16 * k + 8].try_into().unwrap());
                    let t1 = u64::from_le_bytes(data[16 * k + 8..16 * k + 16].try_into().unwrap());
                    if t1 >= t0 {
                        per[s.kinds[k] as usize] += ((t1 - t0) as f64 * self.period as f64) as u64;
                    } else {
                        sound = false;
                    }
                }
                drop(data);
                let total: u64 = per.iter().sum();
                if sound && total > 0 {
                    fresh = Some((Duration::from_nanos(total), per));
                }
                s.readback.unmap();
            }
        }
        fresh
    }

    /// Takes a slot for the frame about to be recorded; the frame is not timed when all are busy. A frame that failed before
    /// its submit leaves its slot not mapping, so it is free again.
    pub fn begin_frame(&mut self) {
        self.current = self.slots.iter().position(|s| !s.mapping);
        if let Some(i) = self.current {
            self.slots[i].n = 0;
        }
    }

    /// The timestamp writes for the next render pass of this frame; `None` when the frame is not timed or has `MAX_PASSES`.
    pub fn pass_writes(&mut self, kind: PassKind) -> Option<wgpu::RenderPassTimestampWrites<'_>> {
        let s = &mut self.slots[self.current?];
        if s.n >= MAX_PASSES {
            return None;
        }
        let k = s.n as u32;
        s.kinds[s.n] = kind;
        s.n += 1;
        Some(wgpu::RenderPassTimestampWrites {
            query_set: &s.queries,
            beginning_of_pass_write_index: Some(2 * k),
            end_of_pass_write_index: Some(2 * k + 1),
        })
    }

    /// Resolves this frame's queries and copies them to the readback buffer (call after the passes ended).
    pub fn resolve(&mut self, encoder: &mut wgpu::CommandEncoder) {
        if let Some(i) = self.current {
            let s = &self.slots[i];
            if s.n > 0 {
                encoder.resolve_query_set(&s.queries, 0..(2 * s.n) as u32, &s.resolve, 0);
                encoder.copy_buffer_to_buffer(&s.resolve, 0, &s.readback, 0, (16 * s.n) as u64);
            }
        }
    }

    /// Requests the readback (call after the encoder was submitted).
    pub fn end_frame(&mut self) {
        if let Some(i) = self.current.take() {
            let s = &mut self.slots[i];
            if s.n == 0 {
                return;
            }
            s.mapping = true;
            let ready = s.ready.clone();
            s.readback.slice(..(16 * s.n) as u64).map_async(wgpu::MapMode::Read, move |r| {
                ready.store(if r.is_ok() { 1 } else { 2 }, Ordering::Release);
            });
        }
    }
}
