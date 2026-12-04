use std::fmt;

/// Which present mode to ask the surface for.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum PresentPreference {
    /// Lowest latency the surface supports: immediate, else mailbox, else vsync.
    #[default]
    LowestLatency,
    /// No sync, may tear. Falls back to mailbox, then vsync.
    Immediate,
    /// Newest frame wins, no tearing. Falls back to vsync.
    Mailbox,
    /// Wait for the display (always supported).
    Vsync,
}

#[derive(Clone, Debug)]
pub struct RenderConfig {
    pub present: PresentPreference,
    /// Clear colour (straight RGBA).
    pub background: [f32; 4],
    /// Frames the swap chain may queue (windowed only). 1 is lowest latency, 2 keeps CPU and GPU overlapped.
    pub frame_latency: u32,
}

impl Default for RenderConfig {
    fn default() -> Self {
        Self { present: PresentPreference::default(), background: [0.03, 0.03, 0.05, 1.0], frame_latency: 2 }
    }
}

#[derive(Clone, Copy, Debug, Default)]
pub struct FrameStats {
    /// CPU time spent inside `render` (build, upload, encode, submit, present call).
    pub cpu_time: std::time::Duration,
    pub draw_calls: u32,
    /// Shape instances plus slider instances drawn.
    pub instances: u32,
}

#[derive(Debug)]
pub enum RenderError {
    NoAdapter(String),
    Device(String),
    Surface(String),
    /// `slider_body_cached` named an id the renderer holds no mesh for.
    UnknownSlider(u64),
    /// The call needs an offscreen renderer.
    NotOffscreen,
    Readback(String),
}

impl fmt::Display for RenderError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            RenderError::NoAdapter(e) => write!(f, "no suitable GPU adapter: {e}"),
            RenderError::Device(e) => write!(f, "could not create GPU device: {e}"),
            RenderError::Surface(e) => write!(f, "surface error: {e}"),
            RenderError::UnknownSlider(id) => write!(f, "slider id {id} has no cached mesh; pass its points"),
            RenderError::NotOffscreen => write!(f, "operation needs an offscreen renderer"),
            RenderError::Readback(e) => write!(f, "pixel readback failed: {e}"),
        }
    }
}

impl std::error::Error for RenderError {}
