//! GPU time of the frame's render pass, from timestamp queries read back a frame or two later.
//!
//! A ring of `SLOTS` slots, each with a two-entry query set, a buffer the queries resolve into and a buffer that
//! can be mapped. A frame takes a free slot, writes the pass start and end into it, resolves and copies the result
//! and maps the copy after submit. The renderer never waits: it polls the device without blocking, picks up the
//! slots whose map has completed, and reports the newest result. If every slot is still in flight the frame is
//! simply not timed.

use std::sync::Arc;
use std::sync::atomic::{AtomicU8, Ordering};
use std::time::Duration;

const SLOTS: usize = 3;

#[derive(Clone, Copy, PartialEq, Eq)]
enum State {
    Free,
    /// Encoded this frame, not yet submitted.
    Recording,
    /// Submitted; the readback map was requested.
    Mapping,
}

struct Slot {
    queries: wgpu::QuerySet,
    resolve: wgpu::Buffer,
    readback: wgpu::Buffer,
    /// 0 map pending, 1 mapped, 2 map failed.
    ready: Arc<AtomicU8>,
    state: State,
}

pub(crate) struct GpuTimer {
    slots: Vec<Slot>,
    /// Nanoseconds per timestamp tick.
    period: f32,
    latest: Option<Duration>,
    current: Option<usize>,
}

impl GpuTimer {
    pub fn new(device: &wgpu::Device, queue: &wgpu::Queue) -> Self {
        let slots = (0..SLOTS)
            .map(|_| Slot {
                queries: device.create_query_set(&wgpu::QuerySetDescriptor {
                    label: Some("osu-render timestamps"),
                    ty: wgpu::QueryType::Timestamp,
                    count: 2,
                }),
                resolve: device.create_buffer(&wgpu::BufferDescriptor {
                    label: Some("osu-render timestamp resolve"),
                    size: 16,
                    usage: wgpu::BufferUsages::QUERY_RESOLVE | wgpu::BufferUsages::COPY_SRC,
                    mapped_at_creation: false,
                }),
                readback: device.create_buffer(&wgpu::BufferDescriptor {
                    label: Some("osu-render timestamp readback"),
                    size: 16,
                    usage: wgpu::BufferUsages::MAP_READ | wgpu::BufferUsages::COPY_DST,
                    mapped_at_creation: false,
                }),
                ready: Arc::new(AtomicU8::new(0)),
                state: State::Free,
            })
            .collect();
        Self { slots, period: queue.get_timestamp_period(), latest: None, current: None }
    }

    /// Newest result that has arrived. Picks up finished readbacks first (does not block).
    pub fn collect(&mut self, device: &wgpu::Device) -> Option<Duration> {
        let _ = device.poll(wgpu::PollType::Poll);
        for s in &mut self.slots {
            if s.state != State::Mapping {
                continue;
            }
            let done = s.ready.swap(0, Ordering::Acquire);
            if done == 0 {
                continue;
            }
            let ok = done == 1 && match s.readback.slice(..).get_mapped_range() {
                Ok(data) => {
                    let t0 = u64::from_le_bytes(data[0..8].try_into().unwrap());
                    let t1 = u64::from_le_bytes(data[8..16].try_into().unwrap());
                    drop(data);
                    if t1 >= t0 {
                        let ns = (t1 - t0) as f64 * self.period as f64;
                        self.latest = Some(Duration::from_nanos(ns as u64));
                    }
                    true
                }
                Err(_) => false,
            };
            if ok {
                s.readback.unmap();
            }
            s.state = State::Free;
        }
        self.latest
    }

    /// The timestamp writes for this frame's render pass; `None` when all slots are busy.
    pub fn begin_frame(&mut self) -> Option<wgpu::RenderPassTimestampWrites<'_>> {
        let i = self.slots.iter().position(|s| s.state == State::Free)?;
        self.slots[i].state = State::Recording;
        self.current = Some(i);
        Some(wgpu::RenderPassTimestampWrites {
            query_set: &self.slots[i].queries,
            beginning_of_pass_write_index: Some(0),
            end_of_pass_write_index: Some(1),
        })
    }

    /// Resolves this frame's queries and copies them to the readback buffer (call after the pass ended).
    pub fn resolve(&mut self, encoder: &mut wgpu::CommandEncoder) {
        if let Some(i) = self.current {
            let s = &self.slots[i];
            encoder.resolve_query_set(&s.queries, 0..2, &s.resolve, 0);
            encoder.copy_buffer_to_buffer(&s.resolve, 0, &s.readback, 0, 16);
        }
    }

    /// Requests the readback (call after the encoder was submitted).
    pub fn end_frame(&mut self) {
        if let Some(i) = self.current.take() {
            let s = &mut self.slots[i];
            s.state = State::Mapping;
            let ready = s.ready.clone();
            s.readback.slice(..).map_async(wgpu::MapMode::Read, move |r| {
                ready.store(if r.is_ok() { 1 } else { 2 }, Ordering::Release);
            });
        }
    }
}
