//! Opt-in, bounded correlation of raw gameplay presses with their individual sample starts.
//! Allocate once on the game thread. The audio callback never allocates, waits or takes a lock.

use crate::{AudioEngine, HitStamps};
use std::sync::atomic::{AtomicI64, AtomicU64, Ordering::SeqCst};

const CAPACITY: usize = 8192;
const WRITING: u64 = u64::MAX;

/// The same timestamps used by the latency histograms, for one started voice.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct MixedHit {
    pub stamps: HitStamps,
    pub queued_qpc: i64,
    pub rendered_qpc: i64,
    /// The audio backend's reported delay. This is not a measurement at the speaker.
    pub device_ns: u64,
}

/// A snapshot may omit overwritten or in-progress records. Never match a partial row.
#[derive(Default)]
pub struct HitTrace {
    pub hits: Vec<MixedHit>,
    pub unavailable: u64,
}

#[derive(Default)]
struct Slot {
    sequence: AtomicU64,
    input: AtomicI64,
    seen: AtomicI64,
    queued: AtomicI64,
    rendered: AtomicI64,
    device_ns: AtomicU64,
}

pub(crate) struct HitLog {
    next: AtomicU64,
    slots: Box<[Slot]>,
}

impl HitLog {
    pub fn new() -> Self {
        Self { next: AtomicU64::new(1), slots: (0..CAPACITY).map(|_| Slot::default()).collect() }
    }

    pub fn cursor(&self) -> u64 {
        self.next.load(SeqCst)
    }

    pub fn record(&self, hit: MixedHit) {
        if hit.stamps.input_qpc <= 0 || hit.stamps.seen_qpc <= 0 {
            return;
        }
        let seq = self.next.fetch_add(1, SeqCst);
        let slot = &self.slots[seq as usize % CAPACITY];
        // During device recovery a callback could overlap a later generation. Never wait
        // on another writer or overwrite a newer sample. Snapshots count missing ids.
        let old = slot.sequence.load(SeqCst);
        if old >= seq || slot.sequence.compare_exchange(old, WRITING, SeqCst, SeqCst).is_err() {
            return;
        }
        slot.input.store(hit.stamps.input_qpc, SeqCst);
        slot.seen.store(hit.stamps.seen_qpc, SeqCst);
        slot.queued.store(hit.queued_qpc, SeqCst);
        slot.rendered.store(hit.rendered_qpc, SeqCst);
        slot.device_ns.store(hit.device_ns, SeqCst);
        slot.sequence.store(seq, SeqCst);
    }

    pub fn snapshot(&self, from: u64) -> HitTrace {
        let end = self.cursor();
        let mut hits = Vec::new();
        for seq in from.max(1).max(end.saturating_sub(CAPACITY as u64))..end {
            let slot = &self.slots[seq as usize % CAPACITY];
            if slot.sequence.load(SeqCst) != seq {
                continue;
            }
            let hit = MixedHit {
                stamps: HitStamps { input_qpc: slot.input.load(SeqCst), seen_qpc: slot.seen.load(SeqCst) },
                queued_qpc: slot.queued.load(SeqCst),
                rendered_qpc: slot.rendered.load(SeqCst),
                device_ns: slot.device_ns.load(SeqCst),
            };
            if slot.sequence.load(SeqCst) == seq {
                hits.push(hit);
            }
        }
        HitTrace { unavailable: end.saturating_sub(from.max(1)) - hits.len() as u64, hits }
    }
}

impl AudioEngine {
    /// Enable tracing for this engine and return the starting sequence of the new play.
    pub fn start_hit_trace(&self) -> u64 {
        self.shared.stats.hits.trace.get_or_init(HitLog::new).cursor()
    }

    /// For diagnostics export only. Use a sequence from [`Self::start_hit_trace`].
    pub fn hit_trace_since(&self, from: u64) -> HitTrace {
        self.shared.stats.hits.trace.get().map(|t| t.snapshot(from)).unwrap_or_default()
    }
}

#[test]
fn trace_overflow_reports_missing_voices_and_keeps_layers_separate() {
    let log = HitLog::new();
    let first = log.cursor();
    for queued in 0..CAPACITY as i64 + 2 {
        log.record(MixedHit {
            stamps: HitStamps { input_qpc: 10, seen_qpc: 20 },
            queued_qpc: queued, rendered_qpc: queued + 1, device_ns: 3,
        });
    }
    let trace = log.snapshot(first);
    assert_eq!(trace.unavailable, 2);
    assert_eq!(trace.hits.len(), CAPACITY);
    assert_eq!(trace.hits[0].queued_qpc, 2);
    assert!(trace.hits.iter().all(|h| h.rendered_qpc == h.queued_qpc + 1));
    assert!(log.snapshot(log.cursor()).hits.is_empty());
}
