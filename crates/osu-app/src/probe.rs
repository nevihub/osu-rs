//! A measuring hook for input timing (used by `examples/input_latency.rs`; off in normal runs).
//!
//! When enabled, the game thread notes for each Z, X or mouse button event the time it was stamped at, and the time
//! it handed the event to the judge, both as `QueryPerformanceCounter` values.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Mutex;

/// Which path stamped the event.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Path {
    /// The raw input thread: stamped when Windows reported the event.
    Raw,
    /// winit: stamped when the event thread handled the event.
    Winit,
}

#[derive(Clone, Copy, Debug)]
pub struct Record {
    pub path: Path,
    pub button: crate::timed::Button,
    pub down: bool,
    /// The counter value the event was stamped at.
    pub stamp_qpc: i64,
    /// The counter value when the judge was given the event.
    pub seen_qpc: i64,
    /// The map time the judge was given.
    pub map_ms: f64,
}

static ENABLED: AtomicBool = AtomicBool::new(false);
static RECORDS: Mutex<Vec<Record>> = Mutex::new(Vec::new());

pub fn enable() {
    ENABLED.store(true, Ordering::Relaxed);
}

pub fn enabled() -> bool {
    ENABLED.load(Ordering::Relaxed)
}

pub fn record(r: Record) {
    if let Ok(mut v) = RECORDS.lock() {
        v.push(r);
    }
}

/// Everything recorded so far; empties the list.
pub fn take() -> Vec<Record> {
    RECORDS.lock().map(|mut v| std::mem::take(&mut *v)).unwrap_or_default()
}
