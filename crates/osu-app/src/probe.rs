//! Which input path stamped an event: the raw input thread, or winit.

/// Which path stamped the event.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Path {
    /// The raw input thread: stamped when Windows reported the event.
    Raw,
    /// winit: stamped when the event thread handled the event.
    Winit,
}
