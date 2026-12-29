//! The one counting global allocator of this test binary, shared by every no-alloc check in it. It counts every allocation, reallocation
//! and free made by the thread that armed it (`count`); other threads, and the test harness, are not counted, so tests run in parallel.
//! A test that wants to know where a call came from sets a hook (`set_hook`) that runs on the armed thread at every counted call.
use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::Cell;

pub struct Counting;

thread_local! {
    static ARMED: Cell<bool> = const { Cell::new(false) };
    static CALLS: Cell<usize> = const { Cell::new(0) };
    static HOOK: Cell<Option<fn(usize)>> = const { Cell::new(None) };
}

fn note() {
    if ARMED.try_with(Cell::get).unwrap_or(false) {
        let n = CALLS
            .try_with(|c| {
                let n = c.get();
                c.set(n + 1);
                n
            })
            .unwrap_or(0);
        if let Ok(Some(hook)) = HOOK.try_with(Cell::get) {
            // the hook allocates (a backtrace, a string): pause the counter while it runs
            let _ = ARMED.try_with(|a| a.set(false));
            hook(n);
            let _ = ARMED.try_with(|a| a.set(true));
        }
    }
}

// SAFETY: forwards to the system allocator unchanged.
unsafe impl GlobalAlloc for Counting {
    unsafe fn alloc(&self, l: Layout) -> *mut u8 {
        note();
        // SAFETY: the caller upholds `GlobalAlloc::alloc`'s contract; forward the request unchanged.
        unsafe { System.alloc(l) }
    }
    unsafe fn dealloc(&self, p: *mut u8, l: Layout) {
        note();
        // SAFETY: the caller passes a live allocation from this allocator for `l`; forward the free unchanged.
        unsafe { System.dealloc(p, l) }
    }
    unsafe fn realloc(&self, p: *mut u8, l: Layout, n: usize) -> *mut u8 {
        note();
        // SAFETY: the caller upholds `GlobalAlloc::realloc`'s contract; forward the resize unchanged.
        unsafe { System.realloc(p, l, n) }
    }
}

#[global_allocator]
static A: Counting = Counting;

/// Runs `f` with the counter armed on this thread and returns its result with the number of heap calls it made.
pub fn count<R>(f: impl FnOnce() -> R) -> (R, usize) {
    CALLS.with(|c| c.set(0));
    ARMED.with(|a| a.set(true));
    let r = f();
    ARMED.with(|a| a.set(false));
    (r, CALLS.with(Cell::get))
}

/// Calls `hook(n)` on this thread at every counted heap call (`n` is the call's index in the current `count`), with the counter paused.
pub fn set_hook(hook: Option<fn(usize)>) {
    HOOK.with(|h| h.set(hook));
}
