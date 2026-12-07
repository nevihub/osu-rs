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

/// Which graphics API to ask for first. The environment variable `WGPU_BACKEND` (`vulkan`, `dx12`, `gl`, a comma list)
/// overrides this. When the first choice gives no adapter every backend is tried.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum BackendPreference {
    /// DX12 on Windows, else every backend.
    #[default]
    Auto,
    Dx12,
    Vulkan,
    /// Every backend wgpu has, its own order.
    Any,
}

#[derive(Clone, Debug)]
pub struct RenderConfig {
    pub backend: BackendPreference,
    pub present: PresentPreference,
    /// Clear colour (straight RGBA).
    pub background: [f32; 4],
    /// Frames the swap chain may queue (windowed only). 1 (default) is lowest latency, 2 lets CPU and GPU overlap one more frame.
    pub frame_latency: u32,
    /// Slider meshes stay cached until their CPU copy passes this many MiB; then the least recently used are dropped
    /// (down to half), except those drawn in the previous frame. A dropped slider drawn by id alone fails with
    /// `RenderError::UnknownSlider`; pass its points again.
    pub mesh_budget_mib: u32,
    /// Start with GPU timing on (see [`Renderer::set_gpu_timing`](crate::Renderer::set_gpu_timing)).
    pub gpu_timing: bool,
}

impl Default for RenderConfig {
    fn default() -> Self {
        Self { backend: BackendPreference::default(), present: PresentPreference::default(), background: [0.03, 0.03, 0.05, 1.0], frame_latency: 1, mesh_budget_mib: 64, gpu_timing: false }
    }
}

#[derive(Clone, Copy, Debug, Default)]
pub struct FrameStats {
    /// CPU time spent inside `render` (acquire wait, build, upload, encode, submit, present call); inside `render_to`
    /// everything but the acquire wait.
    pub cpu_time: std::time::Duration,
    /// Time `Renderer::acquire` took (the swap chain's wait), as handed on by `render_to`; `render` reports it too, and
    /// its `cpu_time` includes it.
    pub acquire_time: std::time::Duration,
    pub draw_calls: u32,
    /// Shape instances plus slider instances drawn.
    pub instances: u32,
    /// `set_pipeline` calls recorded this frame.
    pub pipeline_switches: u32,
    /// Bytes copied to GPU buffers this frame (instances, new slider meshes).
    pub bytes_uploaded: u64,
    /// GPU time of the frame's render pass, from timestamp queries. It is the newest result that has arrived, so it
    /// belongs to a frame one or two before this one. `None` when timing is off ([`Renderer::set_gpu_timing`]),
    /// the adapter has no timestamp queries, or no result has arrived yet.
    ///
    /// [`Renderer::set_gpu_timing`]: crate::Renderer::set_gpu_timing
    pub gpu_time: Option<std::time::Duration>,
    /// Buffered containers whose frame buffers were redrawn this frame.
    pub fb_redraws: u32,
    /// Buffered containers drawn from the buffers of an earlier frame (their content had not changed).
    pub fb_reused: u32,
    /// Where `render_to` spent its CPU time.
    pub phases: FramePhases,
}

/// CPU time of the parts of `Renderer::render_to`, in order.
#[derive(Clone, Copy, Debug, Default)]
pub struct FramePhases {
    /// Turning the scene into instance lists and batches (`FrameBuilder::build`), plus registering new pictures.
    pub build: std::time::Duration,
    /// Copying the instance lists to the staging belt (`Renderer::upload`).
    pub upload: std::time::Duration,
    /// Recording the render passes into the command encoder.
    pub encode: std::time::Duration,
    /// `Queue::submit`, including `finish`.
    pub submit: std::time::Duration,
    /// `Queue::present`.
    pub present: std::time::Duration,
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

impl RenderError {
    /// Adds what was tried (one entry per backend attempt) to an adapter or surface error, so the message says which
    /// backends failed and why. Other errors are returned as they are.
    pub fn with_tried(self, tried: &[String]) -> Self {
        let list = if tried.is_empty() { "no backend tried".to_string() } else { tried.join("; ") };
        match self {
            RenderError::NoAdapter(_) => RenderError::NoAdapter(list),
            RenderError::Surface(_) => RenderError::Surface(list),
            other => other,
        }
    }
}

impl std::error::Error for RenderError {}
