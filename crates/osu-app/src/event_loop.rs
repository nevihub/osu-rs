//! The process's one winit event loop. winit allows a single `EventLoop` per process, so the first-launch screen
//! ([`crate::firstrun`]) and the game that follows it take turns with the same one: whoever is done gives it back.

use std::cell::RefCell;
use winit::event_loop::EventLoop;

thread_local! {
    static SPARE: RefCell<Option<EventLoop<()>>> = const { RefCell::new(None) };
}

/// The event loop: the one an earlier screen gave back, else a new one. Call on the main thread only.
pub fn take() -> Result<EventLoop<()>, String> {
    if let Some(el) = SPARE.with(|s| s.borrow_mut().take()) {
        return Ok(el);
    }
    EventLoop::new().map_err(|e| e.to_string())
}

/// Hands the event loop back for the next screen.
pub fn give_back(el: EventLoop<()>) {
    SPARE.with(|s| *s.borrow_mut() = Some(el));
}
