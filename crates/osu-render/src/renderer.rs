use crate::buffered::{BufferGpu, PARAM_STRIDE};
use crate::builder::{Batch, EffectKind, EffectRec, FrameBuilder, ImageRect, Region, ShapeInst, SliderDraw, FB_SET_BASE, IMAGE_BASE, PAGES_PER_SET, PASS_STRIDE, PICTURE_SET_BASE};
use crate::config::{BackendPreference, FrameStats, PresentPreference, RenderConfig, RenderError};
use crate::gpu_timer::GpuTimer;
use crate::layout::Layout;
use crate::scene::{Blend, Scene, SliderId, SpriteId};
use crate::ui::{Corners, MaskingInfo, UiQuad, UiTexture};
use crate::slider::{SliderInst, SliderMesh, SliderVertex};
use crate::text::TextAtlas;
use crate::ui_gpu::UiGpu;
use bytemuck::{Pod, Zeroable};
use std::sync::{Arc, Mutex};
use std::time::Instant;

/// A picture of `create_picture`: its texture and the UI shader's bind group showing it.
struct PictureGpu {
    texture: wgpu::Texture,
    _view: wgpu::TextureView,
    size: [u32; 2],
    group: wgpu::BindGroup,
}

pub(crate) const DEPTH_FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Depth24PlusStencil8;
/// The staging copy `write_image` keeps for the next picture, at most this many bytes.
const IMAGE_SCRATCH_KEEP: usize = 1 << 20;
/// Width and height of an image page unless a picture needs a bigger one.
const PAGE_SIZE: u32 = 4096; // 2048 saved ~2 MiB in the menu but moved pictures within pages (uv rounding, up to 1/255); kept at 4096 so pictures stay identical.

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct Globals {
    vp_off: [f32; 4],
    misc: [f32; 4],
}

/// A GPU buffer that grows (doubling) and never shrinks.
pub(crate) struct GrowBuf {
    pub(crate) buf: wgpu::Buffer,
    cap: u64,
    usage: wgpu::BufferUsages,
    label: &'static str,
}

impl GrowBuf {
    pub(crate) fn new(device: &wgpu::Device, label: &'static str, usage: wgpu::BufferUsages) -> Self {
        let cap = 4096;
        let buf = Self::make(device, label, usage, cap);
        Self { buf, cap, usage, label }
    }

    fn make(device: &wgpu::Device, label: &'static str, usage: wgpu::BufferUsages, cap: u64) -> wgpu::Buffer {
        device.create_buffer(&wgpu::BufferDescriptor {
            label: Some(label),
            size: cap,
            usage: usage | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        })
    }

    /// Make room for `bytes`. Returns true if the buffer was replaced (old contents are gone).
    pub(crate) fn reserve(&mut self, device: &wgpu::Device, bytes: u64) -> bool {
        self.reserve_with(device, bytes, false)
    }

    /// Like `reserve`; with `exact` the new size is `bytes` itself (rounded to 4) instead of the next doubling.
    fn reserve_with(&mut self, device: &wgpu::Device, bytes: u64, exact: bool) -> bool {
        if bytes <= self.cap {
            return false;
        }
        let mut cap = self.cap;
        if exact {
            cap = bytes.next_multiple_of(4);
        } else {
            while cap < bytes {
                cap *= 2;
            }
        }
        self.buf = Self::make(device, self.label, self.usage, cap);
        self.cap = cap;
        true
    }
}

/// One texture of pictures added with `Renderer::add_image`, packed in rows (shelves).
struct ImagePage {
    texture: wgpu::Texture,
    view: wgpu::TextureView,
    /// Width and height in texels.
    size: u32,
    /// Next free texel of the current row, top of the row, height of the tallest picture in it.
    x: u32,
    y: u32,
    row_h: u32,
    /// Pictures on this page not yet freed. At zero the page's texture is dropped.
    live: u32,
}

enum Target {
    Window { surface: wgpu::Surface<'static>, config: wgpu::SurfaceConfiguration, _window: Arc<winit::window::Window> },
    Offscreen { texture: wgpu::Texture, view: wgpu::TextureView },
}

/// GPU memory held by pictures, from [`Renderer::image_memory`].
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ImageMemory {
    /// Image page textures alive.
    pub pages: u32,
    /// Bytes of those textures.
    pub bytes: u64,
    /// Pictures not freed.
    pub images: u32,
}

/// Which pass of a frame `render_pass` draws.
#[derive(Clone, Copy)]
struct PassMode {
    first: bool,
    last: bool,
    /// the first pass clears the image, later ones draw over it
    clear: bool,
    /// the scene's own view rectangle and playfield rectangle apply (the `under` and `over` scenes cover the whole surface)
    use_view: bool,
    /// the frame is drawn into the frame texture (`frame_pic`) at its origin, not onto the surface at the view's corner
    offscreen: bool,
    /// the clear colour is the view state's backdrop (a pass of an empty scene that clears behind a rounded frame)
    backdrop_clear: bool,
}

/// The image of one frame, from [`Renderer::acquire`]. Hand it to [`Renderer::render_to`].
pub struct Frame {
    surface: Option<wgpu::SurfaceTexture>,
    /// `None`: nothing to draw this frame (window hidden or minimised).
    view: Option<wgpu::TextureView>,
    acquire_time: std::time::Duration,
}

impl Frame {
    /// False when the window cannot be drawn into right now (minimised, hidden): `render_to` then draws nothing.
    pub fn is_drawable(&self) -> bool {
        self.view.is_some()
    }

    /// How long `acquire` took (the swap chain's wait).
    pub fn acquire_time(&self) -> std::time::Duration {
        self.acquire_time
    }
}

pub struct Renderer {
    device: wgpu::Device,
    queue: wgpu::Queue,
    target: Target,
    format: wgpu::TextureFormat,
    width: u32,
    height: u32,
    /// The size `write_globals` last wrote (the surface, or `Scene::view`).
    globals_size: [f32; 2],
    depth_view: wgpu::TextureView,
    cfg: RenderConfig,
    present_mode: Option<wgpu::PresentMode>,
    adapter_name: String,
    /// The driver's name and version text (for the diagnostics log).
    adapter_driver: String,
    backend: wgpu::Backend,
    /// Present modes the surface supports (empty offscreen).
    supported_present: Vec<wgpu::PresentMode>,
    /// `Some` when the device has timestamp queries.
    gpu_timer: Option<GpuTimer>,
    gpu_timing: bool,
    /// A screenshot of the next drawn frame was asked for ([`Renderer::request_capture`]).
    capture_requested: bool,
    /// Whether the swap chain's images can be copied from (the surface was configured with `COPY_SRC`).
    capture_ok: bool,
    /// The copy of the last drawn frame, until [`Renderer::take_capture`].
    capture: Option<Capture>,
    globals_buf: wgpu::Buffer,
    /// Bind groups of the draw sets (the glyph atlas and up to `PAGES_PER_SET` image pages each); `None`: to be made
    /// before the next draw, because a page of the set came or went.
    sets: Vec<Option<wgpu::BindGroup>>,
    /// Stands in for the pages a set does not have.
    dummy_view: wgpu::TextureView,
    /// Largest page a picture may need (device limit, at most 4096).
    max_page: u32,
    bgl: wgpu::BindGroupLayout,
    sampler: wgpu::Sampler,
    /// `None`: the page was freed (its slot is reused by the next new page).
    image_pages: Vec<Option<ImagePage>>,
    image_scratch: Vec<u8>,
    shape_pipeline: wgpu::RenderPipeline,
    slider_depth_pipeline: wgpu::RenderPipeline,
    slider_color_pipeline: wgpu::RenderPipeline,
    shape_buf: GrowBuf,
    slider_inst_buf: GrowBuf,
    mesh_vb: GrowBuf,
    mesh_ib: GrowBuf,
    builder: FrameBuilder,
    /// The UI quads' pipelines, atlas and buffers; made the first time a frame draws one.
    ui_gpu: Option<UiGpu>,
    /// A window's UI pipelines are made on their own thread while the program starts (making them takes 140 - 170 ms, which
    /// the first frame that drew a UI quad then paid as a hitch); `prepare_ui` takes them.
    ui_pending: Option<std::thread::JoinHandle<UiGpu>>,
    /// The frame buffers and effect pipelines of buffered containers; made the first time a frame draws one.
    fbs: Option<BufferGpu>,
    /// The pictures of `create_picture`; a removed one leaves `None`.
    pictures: Vec<Option<PictureGpu>>,
    /// The picture a rounded frame is drawn into (index in `pictures`, size), see `prepare_rounded_frame`.
    frame_pic: Option<(u32, [u32; 2])>,
    /// The empty scene that clears behind a rounded frame and the quad that puts the frame on the surface: kept between frames.
    rounded_scratch: (Scene, Scene),
    /// The containers whose content is being drawn (the pass targets above the window), and whether the pass of each was begun.
    target_stack: Vec<(u32, bool)>,
    /// Per-frame buffer uploads: reused mapped chunks instead of a fresh staging buffer per `write_buffer`. The chunk
    /// size is 1 MiB: measured against 256 KiB and 64 KiB with the `bench` example (a frame uploads about 160 KiB), the
    /// bigger chunk was the same or faster (fast-half mean 89 - 102 us against 96 - 108 us).
    belt: wgpu::util::StagingBelt,
}

/// framework: BufferedContainerDrawNode.PopulateContents (`drawBlurredFrameBuffer`, `drawGrayscaleFrameBuffer`): each pass draws the
/// current buffer into the next effect buffer with blending off.
fn run_effects(encoder: &mut wgpu::CommandEncoder, fbs: &BufferGpu, effects: &[EffectRec], r: &Region, stats: &mut FrameStats) {
    let entry = &fbs.entries[&r.id];
    for k in 0..r.effect_count {
        let index = r.effect_first + k;
        let e = effects[index as usize];
        let src = if k == 0 { 0 } else { 1 + ((k - 1) % 2) as usize };
        let dst = 1 + (k % 2) as usize;
        let target = &entry.tex[dst].as_ref().expect("effect buffer").view;
        let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("osu-render effect"),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: target,
                depth_slice: None,
                resolve_target: None,
                ops: wgpu::Operations { load: wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT), store: wgpu::StoreOp::Store },
            })],
            depth_stencil_attachment: None,
            timestamp_writes: None,
            occlusion_query_set: None,
            multiview_mask: None,
        });
        pass.set_pipeline(match e.kind {
            EffectKind::Blur => &fbs.blur,
            EffectKind::Grayscale => &fbs.gray,
        });
        pass.set_bind_group(0, fbs.params_group(), &[index * PARAM_STRIDE as u32]);
        pass.set_bind_group(1, &entry.tex[src].as_ref().expect("source buffer").src_group, &[]);
        pass.draw(0..3, 0..1);
        stats.draw_calls += 1;
    }
}

/// Backends to try in order. `WGPU_BACKEND` (for example `vulkan`, `dx12`, `vulkan,dx12`) overrides: then only that
/// set is tried. Otherwise the preference's first choice (on Windows `Auto` is Vulkan, see the shortcut below; `Dx12`
/// gives DXGI's `FLIP_DISCARD` swap chain with a frame-latency waitable object and `ALLOW_TEARING` for `Immediate`),
/// then every backend when that gives no adapter.
fn backend_attempts(pref: BackendPreference) -> Vec<Attempt> {
    // `OSU_RENDER_BACKENDS=none` tries no backend at all: the way to prove the "no graphics" start-up message.
    // A backend list the user named is exactly what is tried: no software fallback behind it.
    if let Some(v) = std::env::var_os("OSU_RENDER_BACKENDS") {
        return vec![Attempt::hardware(parse_backends(&v.to_string_lossy()))];
    }
    if let Some(b) = wgpu::Backends::from_env() {
        return vec![Attempt::hardware(b)];
    }
    backend_attempts_for(pref)
}

/// One go at finding an adapter: the backends to look in, and whether it is the last resort of a software renderer.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Attempt {
    backends: wgpu::Backends,
    /// Only a software adapter (Windows' WARP) counts; the player's real GPUs all failed before this.
    software: bool,
}

impl Attempt {
    fn hardware(backends: wgpu::Backends) -> Self {
        Self { backends, software: false }
    }

    fn label(&self) -> &'static str {
        if self.software { " (software)" } else { "" }
    }

    /// Prints the warning that this run draws on the CPU (once a software adapter was really chosen).
    fn warn_if_software(&self, adapter: &wgpu::Adapter) {
        if self.software {
            let i = adapter.get_info();
            eprintln!(
                "warning: no usable GPU was found, so the game is drawing on the CPU with Windows' software renderer ({} on {:?}). It will be slow; install or update the graphics driver.",
                i.name, i.backend
            );
        }
    }
}

/// `none` (or an empty list) is no backend; anything else is wgpu's comma list (`vulkan,dx12`, `primary`, ...).
fn parse_backends(list: &str) -> wgpu::Backends {
    let t = list.trim();
    if t.is_empty() || t.eq_ignore_ascii_case("none") {
        wgpu::Backends::empty()
    } else {
        wgpu::Backends::from_comma_list(t)
    }
}

/// Which adapter the user asked for with `OSU_RENDER_ADAPTER`: `warp` (or `cpu`) is a software adapter (Microsoft's
/// WARP on DirectX 12), anything else is a case-insensitive part of the adapter's name.
fn adapter_matches(want: &str, name: &str, device_type: wgpu::DeviceType) -> bool {
    let w = want.trim().to_ascii_lowercase();
    if w == "warp" || w == "cpu" {
        return device_type == wgpu::DeviceType::Cpu || name.to_ascii_lowercase().contains("basic render");
    }
    name.to_ascii_lowercase().contains(&w)
}

/// Whether an adapter draws on the CPU: Windows' WARP ("Microsoft Basic Render Driver"), llvmpipe, lavapipe, SwiftShader.
fn is_software_adapter(name: &str, device_type: wgpu::DeviceType) -> bool {
    let n = name.to_ascii_lowercase();
    device_type == wgpu::DeviceType::Cpu || ["basic render", "llvmpipe", "lavapipe", "swiftshader"].iter().any(|k| n.contains(k))
}

/// The adapter for `instance`: the one `OSU_RENDER_ADAPTER` names when set, otherwise wgpu's high-performance pick.
/// `surface` limits the choice to adapters that can present to it.
async fn select_adapter(instance: &wgpu::Instance, attempt: Attempt, surface: Option<&wgpu::Surface<'_>>) -> Result<wgpu::Adapter, String> {
    let backends = attempt.backends;
    if attempt.software {
        // The adapter Windows always has (WARP), by type or by its name, else wgpu's own "fallback adapter" pick.
        let found = instance
            .enumerate_adapters(backends)
            .await
            .into_iter()
            .find(|a| adapter_matches("warp", &a.get_info().name, a.get_info().device_type) && surface.is_none_or(|s| a.is_surface_supported(s)));
        if let Some(a) = found {
            return Ok(a);
        }
        return instance
            .request_adapter(&wgpu::RequestAdapterOptions {
                power_preference: wgpu::PowerPreference::HighPerformance,
                force_fallback_adapter: true,
                compatible_surface: surface,
                apply_limit_buckets: false,
            })
            .await
            .map_err(|e| format!("software renderer: {e}"));
    }
    if let Some(want) = std::env::var_os("OSU_RENDER_ADAPTER") {
        let want = want.to_string_lossy().into_owned();
        let all = instance.enumerate_adapters(backends).await;
        let names: Vec<String> = all.iter().map(|a| format!("{} ({:?})", a.get_info().name, a.get_info().backend)).collect();
        return all
            .into_iter()
            .find(|a| adapter_matches(&want, &a.get_info().name, a.get_info().device_type) && surface.is_none_or(|s| a.is_surface_supported(s)))
            .ok_or_else(|| format!("no adapter matches OSU_RENDER_ADAPTER={want:?} (found: {})", if names.is_empty() { "none".into() } else { names.join(", ") }));
    }
    instance
        .request_adapter(&wgpu::RequestAdapterOptions {
            power_preference: wgpu::PowerPreference::HighPerformance,
            force_fallback_adapter: false,
            compatible_surface: surface,
            apply_limit_buckets: false,
        })
        .await
        .map_err(|e| e.to_string())
        .and_then(|a| {
            // A hardware attempt never takes a CPU adapter (a software-only Vulkan driver, say): a working DX12 GPU or
            // the explicit software attempt at the end comes first, and the warning is printed there.
            let i = a.get_info();
            if is_software_adapter(&i.name, i.device_type) {
                Err(format!("only a software adapter ({}) was found; kept for the last attempt", i.name))
            } else {
                Ok(a)
            }
        })
}

/// What this renderer really needs from the device, and nothing more, so that older and weaker GPUs and drivers
/// (and WARP) pass `request_device`. Starts from wgpu's downlevel limits (guaranteed on almost every Direct3D 11 class
/// GPU and driver) and raises only what is used:
/// - texture size 2D: atlas pages are up to 4096 and a frame buffer is as large as the window, so the adapter's own
///   maximum up to 8192 (what `Limits::default()` asked for before);
/// - one read-only storage buffer in the fragment stage (the UI masks), within downlevel's four;
/// - 4 bind groups, 8 sampled textures per stage, one sampler, small dynamic uniforms: inside the downlevel numbers.
///
/// Everything is then clamped to what the adapter offers.
fn required_limits(adapter_limits: &wgpu::Limits) -> wgpu::Limits {
    let mut l = wgpu::Limits::downlevel_defaults();
    l.max_texture_dimension_2d = adapter_limits.max_texture_dimension_2d.min(8192);
    l.or_worse_values_from(adapter_limits)
}

fn backend_attempts_for(pref: BackendPreference) -> Vec<Attempt> {
    backend_attempts_with(pref, std::env::var("OSU_RENDER_ADAPTER").ok().as_deref())
}

/// [`backend_attempts_for`] with the `OSU_RENDER_ADAPTER` value given. A GPU the player named by name gets no software
/// fallback (a missing one is reported, not replaced); `warp` / `cpu` asks for the software adapter itself.
fn backend_attempts_with(pref: BackendPreference, adapter_env: Option<&str>) -> Vec<Attempt> {
    let mut attempts: Vec<Attempt> = hardware_attempts_for(pref).into_iter().map(Attempt::hardware).collect();
    // The last resort, only reached when every real adapter failed: Windows' own software renderer (WARP) keeps the
    // game running on a PC with no usable GPU or driver.
    let names_a_gpu = adapter_env.is_some_and(|w| !matches!(w.trim().to_ascii_lowercase().as_str(), "warp" | "cpu"));
    if cfg!(windows) && !names_a_gpu {
        attempts.push(Attempt { backends: wgpu::Backends::DX12, software: true });
    }
    attempts
}

fn hardware_attempts_for(pref: BackendPreference) -> Vec<wgpu::Backends> {
    match pref {
        // shortcut: Auto stays Vulkan-first. DX12 gets a flip-model swap chain (PresentMon: Composed: Flip, where Vulkan
        // borderless shows Composed: Copy with GPU GDI), but its present-to-display was only measured with the monitor
        // asleep (NA) and an earlier run found start-up equal, +30 MiB and mixed frame times. Switch once a PresentMon
        // run with the monitor on (tools/bench, `--backend dx12` vs `vulkan`) shows DX12 ahead.
        // Vulkan alone also starts faster: ~140 ms for its instance and adapter instead of ~420 ms for all backends.
        BackendPreference::Auto if cfg!(windows) => vec![wgpu::Backends::VULKAN, wgpu::Backends::all()],
        BackendPreference::Auto | BackendPreference::Any => vec![wgpu::Backends::all()],
        BackendPreference::Dx12 => vec![wgpu::Backends::DX12, wgpu::Backends::all()],
        BackendPreference::Vulkan => vec![wgpu::Backends::VULKAN, wgpu::Backends::all()],
    }
}

#[cfg(test)]
thread_local! {
    /// Tests: how many of the next `request_device` calls on this thread fail.
    static FAIL_DEVICES: std::cell::Cell<u32> = const { std::cell::Cell::new(0) };
}

/// Phase timer for start-up: prints `render-init: <phase> <ms>` lines when `OSU_RENDER_TRACE` is set.
struct Trace(Option<Instant>);

impl Trace {
    fn new() -> Self {
        Trace(std::env::var_os("OSU_RENDER_TRACE").map(|_| Instant::now()))
    }
    fn lap(&mut self, phase: &str) {
        if let Some(t) = self.0.as_mut() {
            println!("render-init: {phase} {:.1} ms", t.elapsed().as_secs_f64() * 1000.0);
            *t = Instant::now();
        }
    }
}

/// What `Renderer::prewarm` makes on a helper thread: the instance and an adapter (neither needs the window) and the
/// parsed bundled font.
struct Warm {
    backends: wgpu::Backends,
    instance: wgpu::Instance,
    adapter: Option<wgpu::Adapter>,
    /// The device and queue of `adapter`.
    device: Option<(wgpu::Device, wgpu::Queue)>,
    font: Option<fontdue::Font>,
}

static WARM: Mutex<Option<std::thread::JoinHandle<Warm>>> = Mutex::new(None);

fn take_warm() -> Option<Warm> {
    let h = WARM.lock().unwrap_or_else(|e| e.into_inner()).take()?;
    h.join().ok()
}

fn make_instance(backends: wgpu::Backends) -> wgpu::Instance {
    let mut desc = wgpu::InstanceDescriptor::new_without_display_handle();
    desc.backends = backends;
    // Defaults to DxgiFromHwnd + Dx12Compiler::Auto (dynamic DXC with built-in FXC fallback, no extra DLLs)
    // + Wait on the frame-latency waitable object, while honoring WGPU_DX12_* overrides when set.
    desc.backend_options = wgpu::BackendOptions::from_env_or_default();
    wgpu::Instance::new(desc)
}

fn pick_present_mode(pref: PresentPreference, supported: &[wgpu::PresentMode]) -> wgpu::PresentMode {
    use wgpu::PresentMode::*;
    let chain: &[wgpu::PresentMode] = match pref {
        PresentPreference::LowestLatency | PresentPreference::Immediate => &[Immediate, Mailbox, Fifo],
        PresentPreference::Mailbox => &[Mailbox, Fifo],
        PresentPreference::Vsync => &[Fifo],
    };
    chain.iter().copied().find(|m| supported.contains(m)).unwrap_or(Fifo)
}

fn depth_texture(device: &wgpu::Device, w: u32, h: u32) -> wgpu::TextureView {
    device
        .create_texture(&wgpu::TextureDescriptor {
            label: Some("osu-render depth"),
            size: wgpu::Extent3d { width: w, height: h, depth_or_array_layers: 1 },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: DEPTH_FORMAT,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
            view_formats: &[],
        })
        .create_view(&wgpu::TextureViewDescriptor::default())
}

fn offscreen_target(device: &wgpu::Device, format: wgpu::TextureFormat, w: u32, h: u32) -> Target {
    let texture = device.create_texture(&wgpu::TextureDescriptor {
        label: Some("osu-render offscreen"),
        size: wgpu::Extent3d { width: w, height: h, depth_or_array_layers: 1 },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format,
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
        view_formats: &[],
    });
    let view = texture.create_view(&wgpu::TextureViewDescriptor::default());
    Target::Offscreen { texture, view }
}

/// Where `w` x `h` texels would go in the page (rows from the top, left to right): the top-left texel, and the
/// shelf state after placing. Changes nothing.
fn shelf_find(p: &ImagePage, w: u32, h: u32) -> Option<(u32, u32, [u32; 3])> {
    let (mut x, mut y, mut row_h) = (p.x, p.y, p.row_h);
    let size = p.size;
    if w > size {
        return None;
    }
    if x + w > size {
        x = 0;
        y += row_h;
        row_h = 0;
    }
    if y + h > size {
        return None;
    }
    Some((x, y, [x + w, y, row_h.max(h)]))
}

/// Reserves the texels `shelf_find` named.
fn shelf_place(p: &mut ImagePage, w: u32, h: u32) -> Option<(u32, u32)> {
    let (x, y, [nx, ny, nh]) = shelf_find(p, w, h)?;
    p.x = nx;
    p.y = ny;
    p.row_h = nh;
    Some((x, y))
}

impl Renderer {
    /// Starts making the instance and the adapter on a helper thread, so that creating the window
    /// (and the rest of the process start) overlaps with the driver's work. `new_for_window` takes the result when
    /// the backend preference matches and the adapter can present to the window, and does everything itself
    /// otherwise. Call once, as early as possible; a second call does nothing.
    pub fn prewarm(pref: BackendPreference) {
        let mut slot = WARM.lock().unwrap_or_else(|e| e.into_inner());
        if slot.is_some() {
            return;
        }
        let Some(Attempt { backends, software: false }) = backend_attempts(pref).into_iter().next() else { return };
        *slot = std::thread::Builder::new()
            .name("gpu-prewarm".into())
            .spawn(move || {
                let mut trace = Trace::new();
                let instance = make_instance(backends);
                trace.lap("prewarm thread: instance");
                let adapter = pollster::block_on(select_adapter(&instance, Attempt::hardware(backends), None)).ok();
                trace.lap("prewarm thread: adapter");
                let device = adapter.as_ref().and_then(|a| pollster::block_on(Self::request_device(a)).ok());
                trace.lap("prewarm thread: device");
                // The bundled font is parsed when the first glyph is drawn (10 MB a run that never draws one keeps off).
                Warm { backends, instance, adapter, device, font: None }
            })
            .ok();
    }

    pub async fn new_for_window(window: Arc<winit::window::Window>, cfg: RenderConfig) -> Result<Self, RenderError> {
        let mut trace = Trace::new();
        let size = window.inner_size();
        let (w, h) = (size.width.max(1), size.height.max(1));
        let mut last_err = RenderError::NoAdapter("no backend tried".into());
        let mut tried: Vec<String> = Vec::new();
        let mut found = None;
        let mut warm = take_warm();
        trace.lap("prewarm wait");
        let font = warm.as_mut().and_then(|w| w.font.take());
        for attempt in backend_attempts(cfg.backend) {
            let backends = attempt.backends;
            let (instance, pre) = match warm.take() {
                Some(w) if w.backends == backends => (w.instance, w.adapter.zip(w.device)),
                _ => (make_instance(backends), None),
            };
            trace.lap("instance");
            let surface = match instance.create_surface(window.clone()) {
                Ok(s) => s,
                Err(e) => {
                    tried.push(format!("{backends:?}: window surface: {e}"));
                    last_err = RenderError::Surface(String::new());
                    continue;
                }
            };
            trace.lap("surface");
            if let Some((adapter, dq)) = pre
                && !attempt.software
                && adapter.is_surface_supported(&surface)
            {
                trace.lap("adapter and device (prewarmed)");
                found = Some((surface, adapter, dq));
                break;
            }
            match select_adapter(&instance, attempt, Some(&surface)).await {
                Ok(adapter) => {
                    trace.lap("adapter");
                    // An adapter whose device cannot be made ends only this attempt: the next backend still gets its go.
                    match Self::request_device(&adapter).await {
                        Ok(dq) => {
                            attempt.warn_if_software(&adapter);
                            found = Some((surface, adapter, dq));
                            break;
                        }
                        Err(e) => {
                            tried.push(format!("{backends:?}{}: {e}", attempt.label()));
                            last_err = RenderError::NoAdapter(String::new());
                        }
                    }
                }
                Err(e) => {
                    tried.push(format!("{backends:?}{}: {e}", attempt.label()));
                    last_err = RenderError::NoAdapter(String::new());
                }
            }
        }
        let Some((surface, adapter, (device, queue))) = found else { return Err(last_err.with_tried(&tried)) };
        let caps = surface.get_capabilities(&adapter);
        let format = caps
            .formats
            .iter()
            .copied()
            .find(|f| matches!(f, wgpu::TextureFormat::Bgra8Unorm | wgpu::TextureFormat::Rgba8Unorm))
            .or_else(|| caps.formats.first().copied())
            .ok_or_else(|| RenderError::Surface("surface supports no formats".into()))?;
        let present_mode = pick_present_mode(cfg.present, &caps.present_modes);
        let mut config = surface
            .get_default_config(&adapter, w, h)
            .ok_or_else(|| RenderError::Surface("surface not supported by adapter".into()))?;
        config.format = format;
        // Screenshots copy the presented image; without COPY_SRC they are refused instead.
        let capture_ok = caps.usages.contains(wgpu::TextureUsages::COPY_SRC);
        if capture_ok {
            config.usage |= wgpu::TextureUsages::COPY_SRC;
        }
        config.present_mode = present_mode;
        config.desired_maximum_frame_latency = cfg.frame_latency.max(1);
        trace.lap("caps");
        trace.lap("device");
        surface.configure(&device, &config);
        trace.lap("configure");
        let target = Target::Window { surface, config, _window: window };
        let mut r = Self::assemble(device, queue, target, format, w, h, cfg, Some(present_mode), adapter.get_info(), font);
        r.supported_present = caps.present_modes;
        r.capture_ok = capture_ok;
        trace.lap("assemble (shaders, pipelines, buffers)");
        Ok(r)
    }

    /// Render without a window; the image can be read back with [`Renderer::read_pixels`].
    pub async fn new_offscreen(width: u32, height: u32, cfg: RenderConfig) -> Result<Self, RenderError> {
        let attempts = backend_attempts(cfg.backend);
        Self::new_offscreen_in(width, height, cfg, attempts).await
    }

    /// `new_offscreen` on one backend list given as text (`none`, `dx12`, `vulkan,dx12`; same words as `WGPU_BACKEND`),
    /// whatever the environment says. `none` always fails with the "tried" report: how tests prove the start-up message.
    pub async fn new_offscreen_on(width: u32, height: u32, cfg: RenderConfig, backend_list: &str) -> Result<Self, RenderError> {
        Self::new_offscreen_in(width, height, cfg, vec![Attempt::hardware(parse_backends(backend_list))]).await
    }

    /// `new_offscreen` with the backends to try given (tests pass an empty set to prove the failure report).
    async fn new_offscreen_in(width: u32, height: u32, cfg: RenderConfig, attempts: Vec<Attempt>) -> Result<Self, RenderError> {
        let mut tried: Vec<String> = Vec::new();
        let mut found = None;
        for attempt in attempts {
            let backends = attempt.backends;
            let instance = make_instance(backends);
            match select_adapter(&instance, attempt, None).await {
                Ok(adapter) => match Self::request_device(&adapter).await {
                    Ok(dq) => {
                        attempt.warn_if_software(&adapter);
                        found = Some((adapter, dq));
                        break;
                    }
                    Err(e) => tried.push(format!("{backends:?}{}: {e}", attempt.label())),
                },
                Err(e) => tried.push(format!("{backends:?}{}: {e}", attempt.label())),
            }
        }
        let Some((adapter, (device, queue))) = found else { return Err(RenderError::NoAdapter(String::new()).with_tried(&tried)) };
        let (w, h) = (width.max(1), height.max(1));
        let format = wgpu::TextureFormat::Rgba8Unorm;
        let target = offscreen_target(&device, format, w, h);
        Ok(Self::assemble(device, queue, target, format, w, h, cfg, None, adapter.get_info(), None))
    }

    async fn request_device(adapter: &wgpu::Adapter) -> Result<(wgpu::Device, wgpu::Queue), RenderError> {
        #[cfg(test)]
        if FAIL_DEVICES.with(|n| n.get() > 0) {
            FAIL_DEVICES.with(|n| n.set(n.get() - 1));
            return Err(RenderError::Device(format!("{} ({:?}): injected failure", adapter.get_info().name, adapter.get_info().backend)));
        }
        adapter
            .request_device(&wgpu::DeviceDescriptor {
                label: Some("osu-render"),
                required_features: adapter.features() & wgpu::Features::TIMESTAMP_QUERY,
                required_limits: required_limits(&adapter.limits()),
                // The default `Performance` hint makes the NVIDIA driver commit ~500 MB of host-visible heap blocks
                // up front (private bytes 808 MB in play); `MemoryUsage` keeps them small (536 MB) for the same scene.
                memory_hints: wgpu::MemoryHints::MemoryUsage,
                ..Default::default()
            })
            .await
            .map_err(|e| {
                let i = adapter.get_info();
                RenderError::Device(format!("{} ({:?}): {e}", i.name, i.backend))
            })
    }

    #[allow(clippy::too_many_arguments)]
    fn assemble(
        device: wgpu::Device,
        queue: wgpu::Queue,
        target: Target,
        format: wgpu::TextureFormat,
        w: u32,
        h: u32,
        cfg: RenderConfig,
        present_mode: Option<wgpu::PresentMode>,
        info: wgpu::AdapterInfo,
        font: Option<fontdue::Font>,
    ) -> Self {
        let mut trace = Trace::new();
        let atlas = TextAtlas::new(&device, font);
        atlas.init_solid(&queue);
        trace.lap("  atlas");
        let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            ..Default::default()
        });
        let globals_buf = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("osu-render globals"),
            size: std::mem::size_of::<Globals>() as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let vis = wgpu::ShaderStages::VERTEX | wgpu::ShaderStages::FRAGMENT;
        let bgl = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("osu-render bgl"),
            entries: &[
                wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: vis,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 1,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: true },
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 2,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                    count: None,
                },
            ]
            .into_iter()
            .chain((0..PAGES_PER_SET).map(|k| wgpu::BindGroupLayoutEntry {
                binding: 3 + k,
                visibility: wgpu::ShaderStages::FRAGMENT,
                ty: wgpu::BindingType::Texture {
                    sample_type: wgpu::TextureSampleType::Float { filterable: true },
                    view_dimension: wgpu::TextureViewDimension::D2,
                    multisampled: false,
                },
                count: None,
            }))
            .collect::<Vec<_>>(),
        });
        let dummy_view = device
            .create_texture(&wgpu::TextureDescriptor {
                label: Some("osu-render empty page"),
                size: wgpu::Extent3d { width: 1, height: 1, depth_or_array_layers: 1 },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: wgpu::TextureFormat::Rgba8Unorm,
                usage: wgpu::TextureUsages::TEXTURE_BINDING,
                view_formats: &[],
            })
            .create_view(&wgpu::TextureViewDescriptor::default());
        let pl = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("osu-render layout"),
            bind_group_layouts: &[Some(&bgl)],
            immediate_size: 0,
        });
        trace.lap("  layouts");
        let shapes_mod = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("shapes"),
            source: wgpu::ShaderSource::Wgsl(include_str!("shapes.wgsl").into()),
        });
        let slider_mod = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("slider"),
            source: wgpu::ShaderSource::Wgsl(include_str!("slider.wgsl").into()),
        });

        trace.lap("  shader modules");
        let shape_attrs = wgpu::vertex_attr_array![0 => Float32x2, 1 => Float32x2, 2 => Float32x4, 3 => Float32x4, 4 => Float32x4, 5 => Float32x4, 6 => Float32x4];
        let shape_layout = wgpu::VertexBufferLayout {
            array_stride: std::mem::size_of::<ShapeInst>() as u64,
            step_mode: wgpu::VertexStepMode::Instance,
            attributes: &shape_attrs,
        };
        // Sliders output straight alpha; the shape shader outputs premultiplied alpha (which also lets one
        // pipeline draw additive shapes, with output alpha 0).
        let color_target = [Some(wgpu::ColorTargetState {
            format,
            blend: Some(wgpu::BlendState::ALPHA_BLENDING),
            write_mask: wgpu::ColorWrites::ALL,
        })];
        let shape_target = [Some(wgpu::ColorTargetState {
            format,
            blend: Some(wgpu::BlendState::PREMULTIPLIED_ALPHA_BLENDING),
            write_mask: wgpu::ColorWrites::ALL,
        })];
        // The colour pass of a slider also uses the stencil buffer as a "shaded once" mark: it only passes
        // where the stencil differs from this slider's reference value and then writes that value, so two
        // fragments with (nearly) equal depth cannot both blend into the same pixel.
        let once = wgpu::StencilFaceState {
            compare: wgpu::CompareFunction::NotEqual,
            fail_op: wgpu::StencilOperation::Keep,
            depth_fail_op: wgpu::StencilOperation::Keep,
            pass_op: wgpu::StencilOperation::Replace,
        };
        let depth_state = |write: bool, cmp: wgpu::CompareFunction, mark: bool| wgpu::DepthStencilState {
            format: DEPTH_FORMAT,
            depth_write_enabled: Some(write),
            depth_compare: Some(cmp),
            stencil: if mark {
                wgpu::StencilState { front: once, back: once, read_mask: 0xff, write_mask: 0xff }
            } else {
                wgpu::StencilState::default()
            },
            bias: wgpu::DepthBiasState::default(),
        };
        let strip = wgpu::PrimitiveState {
            topology: wgpu::PrimitiveTopology::TriangleStrip,
            ..Default::default()
        };
        let shape_pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("shapes"),
            layout: Some(&pl),
            vertex: wgpu::VertexState {
                module: &shapes_mod,
                entry_point: Some("vs_main"),
                compilation_options: Default::default(),
                buffers: &[Some(shape_layout)],
            },
            primitive: strip,
            depth_stencil: Some(depth_state(false, wgpu::CompareFunction::Always, false)),
            multisample: wgpu::MultisampleState::default(),
            fragment: Some(wgpu::FragmentState {
                module: &shapes_mod,
                entry_point: Some("fs_main"),
                compilation_options: Default::default(),
                targets: &shape_target,
            }),
            multiview_mask: None,
            cache: None,
        });

        trace.lap("  shape pipeline");
        let vert_attrs = wgpu::vertex_attr_array![0 => Float32x2, 1 => Float32x2, 2 => Float32x2, 3 => Float32];
        let inst_attrs = wgpu::vertex_attr_array![4 => Float32x4, 5 => Float32x2, 6 => Float32x2, 7 => Float32x2, 8 => Float32x4, 9 => Float32x4, 10 => Float32x4, 11 => Float32x4];
        let slider_buffers = [
            Some(wgpu::VertexBufferLayout {
                array_stride: std::mem::size_of::<SliderVertex>() as u64,
                step_mode: wgpu::VertexStepMode::Vertex,
                attributes: &vert_attrs,
            }),
            Some(wgpu::VertexBufferLayout {
                array_stride: std::mem::size_of::<SliderInst>() as u64,
                step_mode: wgpu::VertexStepMode::Instance,
                attributes: &inst_attrs,
            }),
        ];
        let slider_pipeline = |label: &'static str, entry: &'static str, write: bool, cmp, mark: bool, targets: &[Option<wgpu::ColorTargetState>]| {
            device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some(label),
                layout: Some(&pl),
                vertex: wgpu::VertexState {
                    module: &slider_mod,
                    entry_point: Some("vs_main"),
                    compilation_options: Default::default(),
                    buffers: &slider_buffers,
                },
                primitive: wgpu::PrimitiveState::default(),
                depth_stencil: Some(depth_state(write, cmp, mark)),
                multisample: wgpu::MultisampleState::default(),
                fragment: Some(wgpu::FragmentState {
                    module: &slider_mod,
                    entry_point: Some(entry),
                    compilation_options: Default::default(),
                    targets,
                }),
                multiview_mask: None,
                cache: None,
            })
        };
        // Same attachments as the colour pass, but no colour is written.
        let no_color_write =
            [Some(wgpu::ColorTargetState { format, blend: None, write_mask: wgpu::ColorWrites::empty() })];
        let slider_depth_pipeline =
            slider_pipeline("slider depth", "fs_depth", true, wgpu::CompareFunction::Less, false, &no_color_write);
        let slider_color_pipeline =
            slider_pipeline("slider color", "fs_color", false, wgpu::CompareFunction::LessEqual, true, &color_target);

        trace.lap("  slider pipelines");
        let ui_pending = matches!(target, Target::Window { .. }).then(|| {
            let (d, f, b) = (device.clone(), format, bgl.clone());
            std::thread::Builder::new().name("ui-pipelines".into()).spawn(move || UiGpu::new(&d, f, &b)).expect("spawn the UI pipeline thread")
        });
        let layout = Layout::for_window(w as f32, h as f32);
        let mut r = Self {
            depth_view: depth_texture(&device, w, h),
            shape_buf: GrowBuf::new(&device, "shape instances", wgpu::BufferUsages::VERTEX),
            slider_inst_buf: GrowBuf::new(&device, "slider instances", wgpu::BufferUsages::VERTEX),
            mesh_vb: GrowBuf::new(&device, "slider mesh vertices", wgpu::BufferUsages::VERTEX),
            mesh_ib: GrowBuf::new(&device, "slider mesh indices", wgpu::BufferUsages::INDEX),
            builder: FrameBuilder::new(layout, atlas),
            ui_gpu: None,
            ui_pending,
            fbs: None,
            pictures: Vec::new(),
            frame_pic: None,
            rounded_scratch: (Scene::new(), Scene::new()),
            target_stack: Vec::new(),
            belt: wgpu::util::StagingBelt::new(device.clone(), 1 << 20),
            device,
            queue,
            target,
            format,
            width: w,
            height: h,
            globals_size: [w as f32, h as f32],
            cfg,
            present_mode,
            adapter_driver: format!("{} {}", info.driver, info.driver_info).trim().to_string(),
            adapter_name: info.name,
            backend: info.backend,
            supported_present: Vec::new(),
            gpu_timer: None,
            gpu_timing: false,
            capture_requested: false,
            capture_ok: true,
            capture: None,
            globals_buf,
            sets: Vec::new(),
            dummy_view,
            max_page: 0,
            bgl,
            sampler,
            image_pages: Vec::new(),
            image_scratch: Vec::new(),
            shape_pipeline,
            slider_depth_pipeline,
            slider_color_pipeline,
        };
        r.builder.mesh_budget = (r.cfg.mesh_budget_mib as usize) << 20;
        r.max_page = r.device.limits().max_texture_dimension_2d.min(4096);
        r.write_globals();
        let timing = r.cfg.gpu_timing;
        r.set_gpu_timing(timing);
        trace.lap("  buffers, gpu timer");
        r
    }

    fn write_globals(&mut self) {
        let l = self.builder.layout;
        let g = Globals {
            vp_off: [self.globals_size[0], self.globals_size[1], l.offset[0], l.offset[1]],
            misc: [l.scale, 0.0, 0.0, 0.0],
        };
        self.queue.write_buffer(&self.globals_buf, 0, bytemuck::bytes_of(&g));
    }

    /// `write_globals` through the frame's encoder, so that a frame of several passes sees each pass's values in order.
    fn write_globals_in(&mut self, encoder: &mut wgpu::CommandEncoder) {
        let l = self.builder.layout;
        let g = Globals {
            vp_off: [self.globals_size[0], self.globals_size[1], l.offset[0], l.offset[1]],
            misc: [l.scale, 0.0, 0.0, 0.0],
        };
        let bytes = bytemuck::bytes_of(&g);
        if let Some(size) = wgpu::BufferSize::new(bytes.len() as u64) {
            self.belt.write_buffer(encoder, &self.globals_buf, 0, size).copy_from_slice(bytes);
        }
    }

    pub fn resize(&mut self, width: u32, height: u32) {
        let (w, h) = (width.max(1), height.max(1));
        if (w, h) == (self.width, self.height) {
            return;
        }
        self.width = w;
        self.height = h;
        match &mut self.target {
            Target::Window { surface, config, .. } => {
                config.width = w;
                config.height = h;
                surface.configure(&self.device, config);
            }
            Target::Offscreen { .. } => {
                self.target = offscreen_target(&self.device, self.format, w, h);
            }
        }
        self.depth_view = depth_texture(&self.device, w, h);
        self.builder.layout = Layout::for_window(w as f32, h as f32);
        self.globals_size = [w as f32, h as f32];
        self.write_globals();
    }

    /// The size the screens lay out for: the frame's rectangle when screen scaling sets one (`set_view_state`), else the surface.
    pub fn size(&self) -> (u32, u32) {
        crate::layout::view_size((self.width, self.height))
    }

    /// The surface's size in pixels.
    pub fn surface_size(&self) -> (u32, u32) {
        (self.width, self.height)
    }

    /// Present mode actually in use (`None` for offscreen renderers).
    pub fn present_mode(&self) -> Option<wgpu::PresentMode> {
        self.present_mode
    }

    /// Changes the present mode (VSync on or off) while running: reconfigures the surface. Returns the mode now in
    /// use, which is the first supported one of the preference's fallback chain. `None` for an offscreen renderer.
    pub fn set_present_mode(&mut self, pref: PresentPreference) -> Option<wgpu::PresentMode> {
        let Target::Window { surface, config, .. } = &mut self.target else { return None };
        let mode = pick_present_mode(pref, &self.supported_present);
        self.cfg.present = pref;
        if config.present_mode != mode {
            config.present_mode = mode;
            surface.configure(&self.device, config);
        }
        self.present_mode = Some(mode);
        Some(mode)
    }

    /// Turns GPU timing on or off ([`FrameStats::gpu_time`]). Returns whether it is on, which it cannot be when the
    /// adapter has no `TIMESTAMP_QUERY`. Off, a frame does no timing work at all.
    pub fn set_gpu_timing(&mut self, on: bool) -> bool {
        if on && self.gpu_timer.is_none() && self.device.features().contains(wgpu::Features::TIMESTAMP_QUERY) {
            self.gpu_timer = Some(GpuTimer::new(&self.device, &self.queue));
        }
        if !on {
            self.gpu_timer = None;
        }
        self.gpu_timing = on && self.gpu_timer.is_some();
        self.gpu_timing
    }

    /// Whether the adapter can time the GPU.
    pub fn gpu_timing_supported(&self) -> bool {
        self.device.features().contains(wgpu::Features::TIMESTAMP_QUERY)
    }

    pub fn adapter_name(&self) -> &str {
        &self.adapter_name
    }

    /// The graphics driver's name and version text (may be empty).
    pub fn adapter_driver(&self) -> &str {
        &self.adapter_driver
    }

    /// The swap chain's pixel format (the format of the offscreen target for an offscreen renderer).
    pub fn surface_format(&self) -> wgpu::TextureFormat {
        self.format
    }

    /// The graphics API in use (`Dx12`, `Vulkan`, ...).
    pub fn backend(&self) -> wgpu::Backend {
        self.backend
    }

    /// Upload a picture (RGBA8) for `Scene::sprite`. With `keep_color` false only its alpha is used, as a
    /// tint mask. Returns `None` if it does not fit in the sprite area of the atlas (about 2048 x 1024).
    pub fn add_sprite(&mut self, rgba: &[u8], width: u32, height: u32, keep_color: bool) -> Option<SpriteId> {
        let index = self.builder.atlas.add_sprite(&self.queue, rgba, width, height, keep_color)?;
        Some(SpriteId { index })
    }

    /// Size in pixels of an uploaded picture.
    pub fn sprite_size(&self, sprite: SpriteId) -> Option<[u32; 2]> {
        self.builder.sprite_size(sprite.index)
    }

    /// Upload a picture (straight-alpha RGBA8, as a skin file decodes) to an image page and return its id for
    /// `Scene::sprite`. The picture keeps its colours. A replicated border pixel is stored around it, so linear
    /// filtering at its edge never reads a neighbour. Returns `None` for an empty picture, a wrong buffer size or
    /// a picture larger than a page (4096 x 4096, less where the GPU allows less).
    pub fn add_image(&mut self, rgba: &[u8], width: u32, height: u32) -> Option<SpriteId> {
        if width == 0 || height == 0 || rgba.len() != (width as usize) * (height as usize) * 4 {
            return None;
        }
        let id = self.place_image(width, height)?;
        self.write_image(id, rgba);
        Some(id)
    }

    /// Makes the UI pipelines on first use and packs the registered UI pictures the scene draws that the atlas lacks.
    /// Uploads registered UI pictures into the atlas ahead of the first frame that draws them, avoiding
    /// cold-start mipmap and upload spikes during gameplay.
    pub fn prewarm_ui_images(&mut self, images: &[crate::UiImage]) {
        if images.is_empty() {
            return;
        }
        if self.ui_gpu.is_none()
            && let Some(h) = self.ui_pending.take()
            && let Ok(g) = h.join()
        {
            self.ui_gpu = Some(g);
        }
        let ui = self.ui_gpu.get_or_insert_with(|| UiGpu::new(&self.device, self.format, &self.bgl));
        for &img in images {
            let h = img.0;
            if self.builder.ui_rects.get(h as usize).is_none_or(Option::is_none) {
                ui.upload_image(&self.device, &self.queue, &mut self.builder.ui_rects, h);
            }
        }
    }

    fn prepare_ui(&mut self, scene: &Scene) {
        if self.ui_gpu.is_none()
            && let Some(h) = self.ui_pending.take()
            && let Ok(g) = h.join()
        {
            self.ui_gpu = Some(g);
        }
        let ui = self.ui_gpu.get_or_insert_with(|| UiGpu::new(&self.device, self.format, &self.bgl));
        for &h in &scene.ui.used {
            if self.builder.ui_rects.get(h as usize).is_none_or(Option::is_none) {
                ui.upload_image(&self.device, &self.queue, &mut self.builder.ui_rects, h);
            }
        }
    }

    /// Makes the frame buffers the frame's buffered containers need (and drops the ones nobody drew for a while).
    fn prepare_buffered(&mut self) {
        let fbs = self.fbs.get_or_insert_with(|| BufferGpu::new(&self.device, self.format));
        let ui = self.ui_gpu.as_ref().expect("a buffered container draws UI quads");
        for r in &self.builder.regions {
            let device = &self.device;
            fbs.ensure(device, r.id, r.size, r.needs, self.builder.frame, &|v| ui.view_group(device, v));
        }
        fbs.evict(self.builder.frame);
    }

    /// Makes a picture of `width` x `height` pixels that is not in the UI atlas (a beatmap's background, the size of the file),
    /// holding `rgba` (straight RGBA, `width * height * 4` bytes), for [`UiTexture::Picture`](crate::UiTexture::Picture). `None`
    /// for a wrong buffer size or a size the device cannot make a texture of.
    ///
    /// framework: `LargeTextureStore` (a texture of its own, no atlas, no mipmaps).
    pub fn create_picture(&mut self, rgba: &[u8], width: u32, height: u32) -> Option<crate::PictureId> {
        let max = self.device.limits().max_texture_dimension_2d;
        if width == 0 || height == 0 || width > max || height > max || rgba.len() != (width as usize) * (height as usize) * 4 {
            return None;
        }
        let ui = self.ui_gpu.get_or_insert_with(|| UiGpu::new(&self.device, self.format, &self.bgl));
        let texture = self.device.create_texture(&wgpu::TextureDescriptor {
            label: Some("osu-render picture"),
            size: wgpu::Extent3d { width, height, depth_or_array_layers: 1 },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba8Unorm,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
        });
        let view = texture.create_view(&wgpu::TextureViewDescriptor::default());
        let group = ui.view_group(&self.device, &view);
        let pic = PictureGpu { texture, size: [width, height], group, _view: view };
        let index = match self.pictures.iter().position(Option::is_none) {
            Some(i) => {
                self.pictures[i] = Some(pic);
                i
            }
            None => {
                self.pictures.push(Some(pic));
                self.pictures.len() - 1
            }
        };
        if self.builder.picture_versions.len() <= index {
            self.builder.picture_versions.resize(index + 1, 0);
        }
        // a new version, so that a cached container that drew the picture of a removed id draws this one
        self.builder.picture_versions[index] = self.builder.picture_versions[index].wrapping_add(1);
        let id = crate::PictureId(index as u32);
        self.write_picture(id, rgba);
        Some(id)
    }

    /// Replaces the pixels of a picture with ones of the same size. Returns false for an id that is gone or another size.
    pub fn update_picture(&mut self, id: crate::PictureId, rgba: &[u8], width: u32, height: u32) -> bool {
        match self.pictures.get(id.0 as usize).and_then(Option::as_ref) {
            Some(p) if p.size == [width, height] && rgba.len() == (width as usize) * (height as usize) * 4 => {}
            _ => return false,
        }
        self.builder.picture_versions[id.0 as usize] = self.builder.picture_versions[id.0 as usize].wrapping_add(1);
        self.write_picture(id, rgba);
        true
    }

    fn write_picture(&mut self, id: crate::PictureId, rgba: &[u8]) {
        let Some(p) = self.pictures.get(id.0 as usize).and_then(Option::as_ref) else { return };
        self.queue.write_texture(
            wgpu::TexelCopyTextureInfo { texture: &p.texture, mip_level: 0, origin: wgpu::Origin3d::ZERO, aspect: wgpu::TextureAspect::All },
            rgba,
            wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(p.size[0] * 4), rows_per_image: Some(p.size[1]) },
            wgpu::Extent3d { width: p.size[0], height: p.size[1], depth_or_array_layers: 1 },
        );
    }

    /// Frees a picture; drawing its id draws nothing. Returns false for an id that is not a live picture.
    pub fn remove_picture(&mut self, id: crate::PictureId) -> bool {
        self.pictures.get_mut(id.0 as usize).is_some_and(|p| p.take().is_some())
    }

    /// The size of a picture in pixels.
    pub fn picture_size(&self, id: crate::PictureId) -> Option<[u32; 2]> {
        self.pictures.get(id.0 as usize).and_then(Option::as_ref).map(|p| p.size)
    }

    /// Frees the atlas copy of a UI picture (see [`register_ui_image`](crate::register_ui_image)). A scene that draws it
    /// again while its pixels are still registered packs it again. Returns false for a picture the atlas does not hold.
    pub fn remove_ui_image(&mut self, img: crate::UiImage) -> bool {
        match &mut self.ui_gpu {
            Some(ui) => ui.remove_image(&mut self.builder.ui_rects, img.0),
            None => false,
        }
    }

    /// Where a UI picture sits in the atlas, in pixels: (page, x, y, width, height). `None` until a frame has drawn it.
    pub fn ui_image_place(&self, img: crate::UiImage) -> Option<(u32, u32, u32, u32, u32)> {
        let r = self.builder.ui_rects.get(img.0 as usize)?.as_ref()?;
        let s = crate::ui_atlas::UI_PAGE as f32;
        Some((r.page, (r.rect[0] * s).round() as u32, (r.rect[1] * s).round() as u32, r.size[0], r.size[1]))
    }

    fn upload_lazy(&mut self, h: u32) {
        let slot = h as usize;
        if self.builder.lazy.len() <= slot {
            self.builder.lazy.resize(slot + 1, u32::MAX);
        }
        if let Some(d) = crate::registry::image_data(h)
            && let Some(id) = self.add_image(&d.rgba, d.w, d.h)
        {
            self.builder.lazy[slot] = id.index;
        }
    }

    /// Keeps room for a `width` x `height` picture on an image page, left transparent, to be filled (and filled
    /// again) with [`Renderer::update_image`]. Room is never given back: a caller that shows many pictures over time
    /// reserves a fixed number of slots and reuses them.
    pub fn reserve_image(&mut self, width: u32, height: u32) -> Option<SpriteId> {
        if width == 0 || height == 0 {
            return None;
        }
        let id = self.place_image(width, height)?;
        let blank = vec![0u8; width as usize * height as usize * 4];
        self.write_image(id, &blank);
        Some(id)
    }

    /// Replaces the picture of an image slot (from `add_image` or `reserve_image`) with one of the same size.
    /// Returns false for a slot that is not an image, or a different size.
    pub fn update_image(&mut self, sprite: SpriteId, rgba: &[u8], width: u32, height: u32) -> bool {
        match self.builder.sprite_size(sprite.index) {
            Some([w, h]) if sprite.index >= IMAGE_BASE && (w, h) == (width, height) && rgba.len() == (w as usize) * (h as usize) * 4 => {
                self.write_image(sprite, rgba);
                true
            }
            _ => false,
        }
    }

    /// Frees a picture from `add_image` or `reserve_image`. Its id stops working (`sprite_size` gives `None`, drawing
    /// it draws nothing). The room on its page is reclaimed once every picture on that page is freed: the page's
    /// GPU texture is then dropped and the page slot reused by the next page. Returns false for an id that is not a
    /// live image. Free a skin's pictures together (all of them) to get the memory back.
    pub fn remove_image(&mut self, sprite: SpriteId) -> bool {
        if sprite.index < IMAGE_BASE {
            return false;
        }
        let Some(r) = self.builder.images.get_mut((sprite.index - IMAGE_BASE) as usize) else { return false };
        if r.w == 0 {
            return false;
        }
        let page = (r.page - 1) as usize;
        r.w = 0;
        r.h = 0;
        if let Some(p) = self.image_pages.get_mut(page).and_then(Option::as_mut) {
            p.live -= 1;
            if p.live == 0 {
                self.image_pages[page] = None;
                self.invalidate_set(page);
            }
        }
        true
    }

    /// Frees the GPU copy of a registered picture (see [`register_image`](crate::register_image)). It is uploaded
    /// again if a scene draws it again while its pixels are still registered.
    pub fn remove_lazy_image(&mut self, img: crate::LazyImage) {
        let Some(v) = self.builder.lazy.get_mut(img.0 as usize) else { return };
        let index = std::mem::replace(v, u32::MAX);
        if index != u32::MAX {
            self.remove_image(SpriteId { index });
        }
    }

    /// How much GPU memory the pictures use.
    pub fn image_memory(&self) -> ImageMemory {
        let pages = self.image_pages.iter().flatten().count() as u32;
        ImageMemory {
            pages,
            bytes: self.image_pages.iter().flatten().map(|p| p.size as u64 * p.size as u64 * 4).sum(),
            images: self.builder.images.iter().filter(|r| r.w != 0).count() as u32,
        }
    }

    /// Finds room for the picture with its border and records where it is.
    fn place_image(&mut self, width: u32, height: u32) -> Option<SpriteId> {
        let (pw, ph) = (width + 2, height + 2);
        if pw > self.max_page || ph > self.max_page {
            return None;
        }
        let slot = self.image_pages.iter().position(|p| p.as_ref().is_some_and(|p| shelf_find(p, pw, ph).is_some()));
        let index = match slot {
            Some(i) => i,
            None => {
                // Pages are `PAGE_SIZE` square; a picture too big for that gets a page of its own size (to the next
                // 256), which later pictures may share.
                let size = if pw.max(ph) <= PAGE_SIZE { PAGE_SIZE.min(self.max_page) } else { (pw.max(ph).div_ceil(256) * 256).min(self.max_page) };
                self.new_image_page(size)
            }
        };
        let page = self.image_pages[index].as_mut()?;
        let page_size = page.size as f32;
        let (x, y) = shelf_place(page, pw, ph)?;
        page.live += 1;
        self.builder.images.push(ImageRect { page: index as u32 + 1, page_size, x: x + 1, y: y + 1, w: width, h: height });
        Some(SpriteId { index: IMAGE_BASE + self.builder.images.len() as u32 - 1 })
    }

    /// Writes a picture (with its replicated border pixel) into the place `place_image` gave `id`.
    fn write_image(&mut self, id: SpriteId, rgba: &[u8]) {
        let r = self.builder.images[(id.index - IMAGE_BASE) as usize];
        let (x, y) = (r.x - 1, r.y - 1);
        let (w, h) = (r.w as usize, r.h as usize);
        let (pw, ph) = (r.w + 2, r.h + 2);
        let buf = &mut self.image_scratch;
        buf.clear();
        buf.reserve(pw as usize * ph as usize * 4);
        for row in 0..ph as usize {
            let sy = row.saturating_sub(1).min(h - 1);
            let line = &rgba[sy * w * 4..(sy + 1) * w * 4];
            buf.extend_from_slice(&line[..4]);
            buf.extend_from_slice(line);
            buf.extend_from_slice(&line[(w - 1) * 4..]);
        }
        self.queue.write_texture(
            wgpu::TexelCopyTextureInfo {
                texture: &self.image_pages[(r.page - 1) as usize].as_ref().expect("live image page").texture,
                mip_level: 0,
                origin: wgpu::Origin3d { x, y, z: 0 },
                aspect: wgpu::TextureAspect::All,
            },
            buf,
            wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(pw * 4), rows_per_image: Some(ph) },
            wgpu::Extent3d { width: pw, height: ph, depth_or_array_layers: 1 },
        );
        // A big picture (a 2840 x 1333 menu background is 15 MB) must not leave its staging copy behind for the whole run.
        if self.image_scratch.capacity() > IMAGE_SCRATCH_KEEP {
            self.image_scratch = Vec::new();
        }
    }

    /// Creates an image page (in a freed slot when there is one) and returns its index.
    fn new_image_page(&mut self, size: u32) -> usize {
        let texture = self.device.create_texture(&wgpu::TextureDescriptor {
            label: Some("osu-render image page"),
            size: wgpu::Extent3d { width: size, height: size, depth_or_array_layers: 1 },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba8Unorm,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
        });
        let view = texture.create_view(&wgpu::TextureViewDescriptor::default());
        let page = Some(ImagePage { texture, view, size, x: 0, y: 0, row_h: 0, live: 0 });
        match self.image_pages.iter().position(Option::is_none) {
            Some(i) => {
                self.image_pages[i] = page;
                self.invalidate_set(i);
                i
            }
            None => {
                self.image_pages.push(page);
                let i = self.image_pages.len() - 1;
                // The set covering this slot may already be built with `dummy_view` in it.
                self.invalidate_set(i);
                i
            }
        }
    }

    /// Page `page` came or went: the bind group of its set must be made again.
    fn invalidate_set(&mut self, page: usize) {
        if let Some(g) = self.sets.get_mut(page / PAGES_PER_SET as usize) {
            *g = None;
        }
    }

    /// Makes the bind groups that are missing: set `k` shows the glyph atlas and pages `7k..7k + 7`.
    fn ensure_sets(&mut self) {
        if std::mem::take(&mut self.builder.atlas.replaced) {
            // the glyph atlas grew: the sets show its new texture
            self.sets.iter_mut().for_each(|s| *s = None);
        }
        let want = self.image_pages.len().div_ceil(PAGES_PER_SET as usize).max(1);
        if self.sets.len() < want {
            self.sets.resize_with(want, || None);
        }
        for k in 0..want {
            if self.sets[k].is_some() {
                continue;
            }
            let mut entries = vec![
                wgpu::BindGroupEntry { binding: 0, resource: self.globals_buf.as_entire_binding() },
                wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::TextureView(&self.builder.atlas.view) },
                wgpu::BindGroupEntry { binding: 2, resource: wgpu::BindingResource::Sampler(&self.sampler) },
            ];
            for j in 0..PAGES_PER_SET as usize {
                let view = self.image_pages.get(k * PAGES_PER_SET as usize + j).and_then(Option::as_ref).map_or(&self.dummy_view, |p| &p.view);
                entries.push(wgpu::BindGroupEntry { binding: 3 + j as u32, resource: wgpu::BindingResource::TextureView(view) });
            }
            let group = self.device.create_bind_group(&wgpu::BindGroupDescriptor { label: Some("osu-render bind group"), layout: &self.bgl, entries: &entries });
            self.sets[k] = Some(group);
        }
    }

    pub fn playfield_to_screen(&self, p: [f32; 2]) -> [f32; 2] {
        self.layout().to_screen(p)
    }

    pub fn screen_to_playfield(&self, p: [f32; 2]) -> [f32; 2] {
        self.layout().to_playfield(p)
    }

    /// The playfield mapping of the next frame (the screen scaling's rectangles included).
    pub fn layout(&self) -> Layout {
        crate::layout::current_layout((self.width, self.height))
    }

    /// Number of slider meshes tessellated since the renderer was made (a seek or loop that only draws sliders
    /// seen before leaves it unchanged).
    pub fn meshes_built(&self) -> u64 {
        self.builder.arena.built
    }

    /// Tessellates the slider bodies and uploads them now, so the frames that draw them neither tessellate nor upload
    /// (a mesh is otherwise built, and uploaded, the first frame its slider is drawn: 1.6 - 2.9 ms spikes). Ids
    /// whose mesh is already held are skipped. Returns how many meshes were built. Call it when a map is loaded.
    ///
    /// The meshes count against `RenderConfig::mesh_budget_mib` (see [`Renderer::set_mesh_budget_mib`]): when a map
    /// needs more than the budget, the meshes drawn longest ago are dropped on the next frame, and a slider drawn by
    /// id alone then fails with `RenderError::UnknownSlider`. This tessellates on the calling thread; to keep that
    /// off the main thread use [`tessellate_slider`](crate::tessellate_slider) on a worker and
    /// [`Renderer::add_slider_meshes`].
    pub fn prewarm_sliders<'a, I>(&mut self, sliders: I) -> usize
    where
        I: IntoIterator<Item = (SliderId, &'a [[f32; 2]])>,
    {
        let frame = self.builder.frame;
        let mut n = 0;
        for (id, pts) in sliders {
            if !pts.is_empty() && !self.builder.arena.entries.contains_key(&id.0) {
                self.builder.arena.insert(id.0, pts, frame);
                n += 1;
            }
        }
        self.upload_meshes_now();
        n
    }

    /// Adds meshes made with [`tessellate_slider`](crate::tessellate_slider) (for example on worker threads). Ids
    /// already held are skipped. Returns how many were added. The GPU copy is written by the next frame, before it
    /// draws anything, so a mesh added before a frame is ready in that frame; nothing is written here. Call
    /// [`Renderer::reserve_slider_meshes`] first so the buffers do not grow (and get rewritten) while meshes arrive.
    /// See [`Renderer::prewarm_sliders`] for the budget.
    pub fn add_slider_meshes<I>(&mut self, meshes: I) -> usize
    where
        I: IntoIterator<Item = (SliderId, SliderMesh)>,
    {
        let frame = self.builder.frame;
        let mut n = 0;
        for (id, m) in meshes {
            if !m.0.pts.is_empty() && !self.builder.arena.entries.contains_key(&id.0) {
                self.builder.arena.insert_built(id.0, m.0, frame);
                n += 1;
            }
        }
        n
    }

    /// Makes the slider mesh buffers (GPU) and their CPU copies big enough for `vertex_bytes` and `index_bytes` in
    /// all, once, so adding meshes later neither reallocates nor re-uploads. A bound is enough: unused room costs memory only.
    pub fn reserve_slider_meshes(&mut self, vertex_bytes: u64, index_bytes: u64) {
        let a = &mut self.builder.arena;
        a.verts.reserve((vertex_bytes as usize / std::mem::size_of::<SliderVertex>()).saturating_sub(a.verts.len()));
        a.indices.reserve((index_bytes as usize / 4).saturating_sub(a.indices.len()));
        if self.mesh_vb.reserve_with(&self.device, vertex_bytes, true) {
            a.uploaded_verts = 0;
        }
        if self.mesh_ib.reserve_with(&self.device, index_bytes, true) {
            a.uploaded_indices = 0;
        }
    }

    /// Drops every slider mesh (CPU and GPU copies are reused, not freed). Call when a different map is loaded: the
    /// meshes of the map before it are never drawn again and would otherwise stay until the budget evicts them in the
    /// middle of a play. Not for a restart or seek of the same map, which wants its meshes kept.
    pub fn clear_slider_meshes(&mut self) {
        self.builder.arena.clear();
    }

    /// Slider meshes held, and the bytes they take on the CPU side.
    pub fn slider_meshes_held(&self) -> (usize, usize) {
        (self.builder.arena.entries.len(), self.builder.arena.bytes)
    }

    /// Changes the slider mesh budget (MiB of CPU copies kept; see `RenderConfig::mesh_budget_mib`).
    pub fn set_mesh_budget_mib(&mut self, mib: u32) {
        self.cfg.mesh_budget_mib = mib;
        self.builder.mesh_budget = (mib as usize) << 20;
    }

    /// Sets the colour the frame is cleared to (straight RGBA). Clearing is free; draw a full-screen quad only when it
    /// has a picture or a blend.
    pub fn set_clear_color(&mut self, color: [f32; 4]) {
        self.cfg.background = color;
    }

    /// Writes mesh data the GPU has not seen with `Queue::write_buffer` (outside a frame).
    fn upload_meshes_now(&mut self) {
        let a = &mut self.builder.arena;
        let vbytes = (a.verts.len() * std::mem::size_of::<SliderVertex>()) as u64;
        if self.mesh_vb.reserve(&self.device, vbytes) {
            a.uploaded_verts = 0;
        }
        let ibytes = (a.indices.len() * 4) as u64;
        if self.mesh_ib.reserve(&self.device, ibytes) {
            a.uploaded_indices = 0;
        }
        if a.uploaded_verts < a.verts.len() {
            let off = (a.uploaded_verts * std::mem::size_of::<SliderVertex>()) as u64;
            self.queue.write_buffer(&self.mesh_vb.buf, off, bytemuck::cast_slice(&a.verts[a.uploaded_verts..]));
            a.uploaded_verts = a.verts.len();
        }
        if a.uploaded_indices < a.indices.len() {
            let off = (a.uploaded_indices * 4) as u64;
            self.queue.write_buffer(&self.mesh_ib.buf, off, bytemuck::cast_slice(&a.indices[a.uploaded_indices..]));
            a.uploaded_indices = a.indices.len();
        }
    }

    /// Block until the GPU has finished all submitted work (for benchmarks and readback).
    pub fn wait_idle(&self) {
        let _ = self.device.poll(wgpu::PollType::wait_indefinitely());
    }

    /// Copies what changed to the GPU; returns the number of bytes written.
    fn upload(&mut self, encoder: &mut wgpu::CommandEncoder) -> u64 {
        let mut written = 0u64;
        let belt = &mut self.belt;
        // Copies go through a staging belt (reused mapped buffers) into the frame's command encoder; every size
        // here is a multiple of 4 (`COPY_BUFFER_ALIGNMENT`).
        let mut put = |target: &wgpu::Buffer, offset: u64, data: &[u8]| {
            written += data.len() as u64;
            if let Some(size) = wgpu::BufferSize::new(data.len() as u64) {
                belt.write_buffer(encoder, target, offset, size).copy_from_slice(data);
            }
        };
        let a = &mut self.builder.arena;
        let vbytes = (a.verts.len() * std::mem::size_of::<SliderVertex>()) as u64;
        if self.mesh_vb.reserve(&self.device, vbytes) {
            a.uploaded_verts = 0;
        }
        let ibytes = (a.indices.len() * 4) as u64;
        if self.mesh_ib.reserve(&self.device, ibytes) {
            a.uploaded_indices = 0;
        }
        if a.uploaded_verts < a.verts.len() {
            let off = (a.uploaded_verts * std::mem::size_of::<SliderVertex>()) as u64;
            put(&self.mesh_vb.buf, off, bytemuck::cast_slice(&a.verts[a.uploaded_verts..]));
            a.uploaded_verts = a.verts.len();
        }
        if a.uploaded_indices < a.indices.len() {
            let off = (a.uploaded_indices * 4) as u64;
            put(&self.mesh_ib.buf, off, bytemuck::cast_slice(&a.indices[a.uploaded_indices..]));
            a.uploaded_indices = a.indices.len();
        }
        let shapes: &[u8] = bytemuck::cast_slice(&self.builder.shapes);
        if !shapes.is_empty() {
            self.shape_buf.reserve(&self.device, shapes.len() as u64);
            put(&self.shape_buf.buf, 0, shapes);
        }
        let sliders: &[u8] = bytemuck::cast_slice(&self.builder.sliders);
        if !sliders.is_empty() {
            self.slider_inst_buf.reserve(&self.device, sliders.len() as u64);
            put(&self.slider_inst_buf.buf, 0, sliders);
        }
        if let Some(ui) = &mut self.ui_gpu {
            let quads: &[u8] = bytemuck::cast_slice(&self.builder.ui);
            if !quads.is_empty() {
                ui.inst_buf.reserve(&self.device, quads.len() as u64);
                put(&ui.inst_buf.buf, 0, quads);
                let masks: &[u8] = bytemuck::cast_slice(&self.builder.masks);
                let mask_replaced = ui.mask_buf.reserve(&self.device, masks.len() as u64);
                if mask_replaced {
                    ui.masks_replaced();
                    ui.last_masks_sig = (0, 0, 0);
                }
                let sig = hash_bytes_128(masks);
                if ui.last_masks_sig != sig {
                    put(&ui.mask_buf.buf, 0, masks);
                    ui.last_masks_sig = sig;
                }
                // the pass slots (the window and every buffered container's frame buffer); skip upload when unchanged
                let pass_replaced = ui.pass_buf.reserve(&self.device, self.builder.passes.len() as u64 * PASS_STRIDE);
                if pass_replaced {
                    ui.pass_replaced();
                    ui.last_passes.clear();
                }
                if ui.last_passes != self.builder.passes {
                    for (k, p) in self.builder.passes.iter().enumerate() {
                        put(&ui.pass_buf.buf, k as u64 * PASS_STRIDE, bytemuck::bytes_of(p));
                    }
                    ui.last_passes.clear();
                    ui.last_passes.extend_from_slice(&self.builder.passes);
                }
            }
        }
        if let Some(fbs) = &mut self.fbs
            && !self.builder.effects.is_empty()
        {
            if fbs.params.reserve(&self.device, self.builder.effects.len() as u64 * PARAM_STRIDE) {
                fbs.params_replaced();
            }
            for (k, e) in self.builder.effects.iter().enumerate() {
                put(&fbs.params.buf, k as u64 * PARAM_STRIDE, bytemuck::bytes_of(&e.params));
            }
        }
        written
    }

    /// Gets the image the next frame is drawn into. For a window this is where the swap chain waits (frame latency,
    /// vsync), so call it BEFORE reading input and the clock: the time the wait takes is then spent before the
    /// frame's data is sampled, and the frame is presented as soon as it is drawn.
    ///
    /// `acquire` then [`render_to`](Self::render_to) is what [`render`](Self::render) does in one call. Always pass an
    /// acquired [`Frame`] to `render_to`: wgpu discards a dropped one, but on this PC every later `acquire` then
    /// blocked about 1 s and returned a frame that cannot be drawn.
    pub fn acquire(&self) -> Result<Frame, RenderError> {
        let t0 = Instant::now();
        match &self.target {
            Target::Offscreen { view, .. } => Ok(Frame { surface: None, view: Some(view.clone()), acquire_time: t0.elapsed() }),
            Target::Window { surface, config, .. } => {
                use wgpu::CurrentSurfaceTexture as C;
                let tex = match surface.get_current_texture() {
                    C::Success(t) | C::Suboptimal(t) => t,
                    C::Outdated | C::Lost => {
                        surface.configure(&self.device, config);
                        match surface.get_current_texture() {
                            C::Success(t) | C::Suboptimal(t) => t,
                            _ => return Ok(Frame { surface: None, view: None, acquire_time: t0.elapsed() }),
                        }
                    }
                    // Occluded, minimised or timed out: nothing to draw this frame.
                    C::Timeout | C::Occluded => return Ok(Frame { surface: None, view: None, acquire_time: t0.elapsed() }),
                    C::Validation => return Err(RenderError::Surface("surface validation error".into())),
                };
                let view = tex.texture.create_view(&wgpu::TextureViewDescriptor::default());
                Ok(Frame { surface: Some(tex), view: Some(view), acquire_time: t0.elapsed() })
            }
        }
    }

    /// Draw one frame: [`acquire`](Self::acquire) then [`render_to`](Self::render_to). `FrameStats::cpu_time` includes
    /// the wait inside `acquire`.
    pub fn render(&mut self, scene: &Scene) -> Result<FrameStats, RenderError> {
        let t0 = Instant::now();
        let frame = self.acquire()?;
        let mut stats = self.render_to(frame, scene)?;
        stats.cpu_time = t0.elapsed();
        Ok(stats)
    }

    /// Draws `scene` into `frame` (from [`acquire`](Self::acquire)) and presents it. `FrameStats::cpu_time` counts
    /// only this call; the wait is in `FrameStats::acquire_time`.
    ///
    /// A scene with an `under` or `over` scene is drawn in up to three passes over the same image, one submit each: `under` over the
    /// whole surface (clearing it), the scene itself in its view rectangle, `over` over the whole surface (see `Scene::under`).
    pub fn render_to(&mut self, frame: Frame, scene: &Scene) -> Result<FrameStats, RenderError> {
        let vs = crate::layout::view_state();
        let (own_view, radius) = if scene.view.is_some() { (scene.view, scene.corner_radius) } else { (vs.view, vs.corner_radius) };
        let round = radius > 0.0 && own_view.is_some();
        if !round && scene.under.is_none() && scene.over.is_none() {
            return self.render_pass(frame, scene, PassMode { first: true, last: true, clear: true, use_view: true, offscreen: false, backdrop_clear: false }, &vs);
        }
        let Frame { surface, view, acquire_time } = frame;
        let t0 = Instant::now();
        let Some(view) = view else {
            return Ok(FrameStats { cpu_time: t0.elapsed(), acquire_time, ..Default::default() });
        };
        // A rounded frame (lazer's `ScalingContainer` masking, `CornerRadius` 10) is drawn into a texture of its own and put on the surface
        // as a quad under the framework's masking, which is what rounds and smooths its corners.
        let (mut blank, mut composite) = std::mem::take(&mut self.rounded_scratch);
        blank.clear();
        composite.clear();
        let frame_view = match own_view {
            Some(v) if round => self.prepare_rounded_frame(&mut composite, v, radius),
            _ => None,
        };
        let rounded = frame_view.is_some();
        // (scene, the scene's view applies, drawn into the frame texture, clears with the backdrop)
        let mut passes: [Option<(&Scene, bool, bool, bool)>; 4] = [None; 4];
        let mut n = 0;
        macro_rules! add {
            ($p:expr) => {{
                passes[n] = Some($p);
                n += 1;
            }};
        }
        match scene.under.as_deref() {
            Some(u) => add!((u, false, false, false)),
            None if rounded => add!((&blank, false, false, true)),
            None => {}
        }
        if rounded {
            add!((scene, true, true, false));
            add!((&composite, false, false, false));
        } else {
            add!((scene, true, false, false));
        }
        if let Some(o) = scene.over.as_deref() {
            add!((o, false, false, false));
        }
        // one encoder and one submit for all of them: the copies and passes run in the order they were recorded
        let mut encoder = self.device.create_command_encoder(&wgpu::CommandEncoderDescriptor { label: None });
        let mut total = FrameStats { acquire_time, ..Default::default() };
        let mut cleared = false;
        let mut result = Ok(());
        for (k, pass) in passes.iter().take(n).enumerate() {
            let Some((sc, use_view, offscreen, backdrop_clear)) = *pass else { unreachable!("the first n passes are set") };
            let target = match (&frame_view, offscreen) {
                (Some(fv), true) => fv,
                _ => &view,
            };
            let clear = offscreen || !cleared;
            if !offscreen {
                cleared = true;
            }
            let mode = PassMode { first: k == 0, last: k + 1 == n, clear, use_view, offscreen, backdrop_clear };
            match self.record_pass(&mut encoder, target, sc, mode, &vs, acquire_time) {
                Ok(st) => {
                    total.draw_calls += st.draw_calls;
                    total.instances += st.instances;
                    total.bytes_uploaded += st.bytes_uploaded;
                    total.pipeline_switches += st.pipeline_switches;
                    total.fb_reused += st.fb_reused;
                    total.fb_redraws += st.fb_redraws;
                    total.phases.build += st.phases.build;
                    total.phases.upload += st.phases.upload;
                    total.phases.encode += st.phases.encode;
                    if k == 0 {
                        total.gpu_time = st.gpu_time;
                    }
                }
                Err(e) => {
                    result = Err(e);
                    break;
                }
            }
        }
        self.rounded_scratch = (blank, composite);
        result?;
        self.submit_frame(encoder, surface, false, &mut total);
        total.cpu_time = t0.elapsed();
        Ok(total)
    }

    /// Makes the frame texture (a picture of the surface's size and format that can be drawn into) and fills `composite` with the masked quad
    /// that puts the frame on the surface. Returns the texture's view.
    // lazer: osu.Game/Graphics/Containers/ScalingContainer.cs (the sizable container's `Masking` and `CornerRadius`), osu.Framework sh_Masking.h
    fn prepare_rounded_frame(&mut self, composite: &mut Scene, view: [f32; 4], radius: f32) -> Option<wgpu::TextureView> {
        let (w, h) = (self.width, self.height);
        // the frame's float rectangle (x, y, vw, vh) and the whole pixels that hold it (x0, y0, aw, ah)
        let x = view[0].clamp(0.0, w as f32 - 1.0);
        let y = view[1].clamp(0.0, h as f32 - 1.0);
        let (vw, vh) = (view[2].clamp(1.0, w as f32 - x), view[3].clamp(1.0, h as f32 - y));
        let (x0, y0) = (x.floor(), y.floor());
        let (aw, ah) = (((x + vw).ceil() - x0).min(w as f32 - x0), ((y + vh).ceil() - y0).min(h as f32 - y0));
        let stale = self.frame_pic.as_ref().is_none_or(|(_, size)| *size != [w, h]);
        if stale {
            if let Some((id, _)) = self.frame_pic.take() {
                self.pictures[id as usize] = None;
            }
            let ui = self.ui_gpu.get_or_insert_with(|| UiGpu::new(&self.device, self.format, &self.bgl));
            let texture = self.device.create_texture(&wgpu::TextureDescriptor {
                label: Some("osu-render rounded frame"),
                size: wgpu::Extent3d { width: w, height: h, depth_or_array_layers: 1 },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: self.format,
                usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::RENDER_ATTACHMENT,
                view_formats: &[],
            });
            let tv = texture.create_view(&wgpu::TextureViewDescriptor::default());
            let group = ui.view_group(&self.device, &tv);
            let pic = PictureGpu { texture, size: [w, h], group, _view: tv };
            let index = match self.pictures.iter().position(Option::is_none) {
                Some(i) => {
                    self.pictures[i] = Some(pic);
                    i
                }
                None => {
                    self.pictures.push(Some(pic));
                    self.pictures.len() - 1
                }
            };
            if self.builder.picture_versions.len() <= index {
                self.builder.picture_versions.resize(index + 1, 0);
            }
            self.frame_pic = Some((index as u32, [w, h]));
        }
        let (id, _) = self.frame_pic?;
        let tv = self.pictures[id as usize].as_ref()?._view.clone();
        let info = MaskingInfo {
            screen_space_aabb: [x0 as i32, y0 as i32, aw as i32, ah as i32],
            masking_rect: [0.0, 0.0, vw, vh],
            to_masking_space: [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [-x, -y, 1.0]],
            corner_radius: radius,
            corner_exponent: 2.0,
            blend_range: 1.0,
            alpha_exponent: 1.0,
            ..Default::default()
        };
        composite.push_masking(&info);
        let quad = Corners { tl: [x0, y0], tr: [x0 + aw, y0], bl: [x0, y0 + ah], br: [x0 + aw, y0 + ah] };
        let mut q = UiQuad::new(UiTexture::Picture(crate::PictureId(id)), quad, Corners::splat([1.0, 1.0, 1.0, 1.0]));
        q.texture_rect = Some([0.0, 0.0, aw / w as f32, ah / h as f32]);
        q.blend = Blend::Alpha;
        composite.ui_quad(&q);
        composite.pop_masking();
        Some(tv)
    }

    /// One pass in its own encoder and submit: the direct path of a frame with no rounded corners, `under` or `over`.
    fn render_pass(&mut self, frame: Frame, scene: &Scene, mode: PassMode, vs: &crate::layout::ViewState) -> Result<FrameStats, RenderError> {
        let t0 = Instant::now();
        let Frame { surface: surface_tex, view, acquire_time } = frame;
        let Some(view) = view else {
            return Ok(FrameStats { cpu_time: t0.elapsed(), acquire_time, ..Default::default() });
        };
        let mut encoder = self.device.create_command_encoder(&wgpu::CommandEncoderDescriptor { label: None });
        let mut stats = self.record_pass(&mut encoder, &view, scene, mode, vs, acquire_time)?;
        self.submit_frame(encoder, surface_tex, true, &mut stats);
        stats.cpu_time = t0.elapsed();
        Ok(stats)
    }

    /// Builds `scene` and records its pass into `encoder`, drawing into `view`.
    fn record_pass(
        &mut self,
        encoder: &mut wgpu::CommandEncoder,
        view: &wgpu::TextureView,
        scene: &Scene,
        mode: PassMode,
        vs: &crate::layout::ViewState,
        acquire_time: std::time::Duration,
    ) -> Result<FrameStats, RenderError> {
        let t_build = Instant::now();
        for &h in &scene.lazy_used {
            if self.builder.lazy.get(h as usize).is_none_or(|v| *v == u32::MAX) {
                self.upload_lazy(h);
            }
        }
        if scene.ui.quads > 0 {
            self.prepare_ui(scene);
        }
        // the view rectangle (`Scene::view`) is clamped to the surface; the frame is laid out as a window of its size. Its corner is not
        // rounded to a whole pixel (lazer draws the sizable container's float rectangle): the viewport takes the fraction, the scissor the
        // whole pixels that cover it.
        let vrect = if mode.use_view { scene.view.or(vs.view) } else { None }.map(|v| {
            let x = v[0].clamp(0.0, self.width as f32 - 1.0);
            let y = v[1].clamp(0.0, self.height as f32 - 1.0);
            [x, y, v[2].clamp(1.0, self.width as f32 - x), v[3].clamp(1.0, self.height as f32 - y)]
        });
        // drawn into a texture of its own, the frame sits at its fraction of the texture's first pixel
        let vrect = if mode.offscreen { vrect.map(|v| [v[0].fract(), v[1].fract(), v[2], v[3]]) } else { vrect };
        let (vw, vh) = vrect.map_or((self.width as f32, self.height as f32), |v| (v[2], v[3]));
        self.builder.window = [vw, vh];
        self.builder.view_origin = vrect.map_or([0.0; 2], |v| [v[0], v[1]]);
        let layout = match (if mode.use_view { scene.play_rect.or(vs.play) } else { None }, vrect) {
            (Some(r), _) => Layout::for_rect(r),
            _ => Layout::for_window(vw, vh),
        };
        if layout != self.builder.layout || self.globals_size != [vw, vh] {
            self.builder.layout = layout;
            self.globals_size = [vw, vh];
            // through the encoder: a frame of several passes (sizes) keeps each pass's values in order
            self.write_globals_in(encoder);
        }
        self.builder.build(scene, &self.queue)?;
        let has_regions = !self.builder.regions.is_empty();
        if has_regions {
            self.prepare_buffered();
        }

        self.ensure_sets();
        let t_upload = Instant::now();
        let uploaded = self.upload(encoder);
        // After the upload: it may have replaced the mask buffer.
        if scene.ui.quads > 0
            && let Some(ui) = &mut self.ui_gpu
        {
            ui.ensure_bind_groups(&self.device, 0);
        }
        if let Some(fbs) = &mut self.fbs {
            fbs.ensure_params_group(&self.device);
        }
        let mut stats = FrameStats { bytes_uploaded: uploaded, acquire_time, ..Default::default() };
        let t_encode = Instant::now();
        stats.phases.build = t_upload - t_build;
        stats.phases.upload = t_encode - t_upload;
        if mode.first
            && let Some(t) = &mut self.gpu_timer
        {
            stats.gpu_time = t.collect(&self.device);
        }
        // the frame's passes are several when containers are buffered: no timing then
        let timestamp_writes = if has_regions || !(mode.first && mode.last) { None } else { self.gpu_timer.as_mut().and_then(|t| t.begin_frame()) };
        {
            let bg = if vrect.is_some() || mode.backdrop_clear { scene.backdrop.or(vs.backdrop).unwrap_or(self.cfg.background) } else { self.cfg.background };
            let n = self.builder.batches.len();
            let mut i = 0usize;
            let mut main_begun = !mode.clear;
            let mut timestamp_writes = timestamp_writes;
            self.target_stack.clear();
            loop {
                {
                    // The target of this segment: the window, or the frame buffer of the innermost open container.
                    let top = self.target_stack.last().copied();
                    let region = top.map(|(r, _)| self.builder.regions[r as usize]);
                    let (target_view, color_load, begun, depth_att) = match region {
                        None => (
                            view,
                            wgpu::Color { r: bg[0] as f64, g: bg[1] as f64, b: bg[2] as f64, a: bg[3] as f64 },
                            main_begun,
                            Some(wgpu::RenderPassDepthStencilAttachment {
                                view: &self.depth_view,
                                depth_ops: Some(wgpu::Operations { load: wgpu::LoadOp::Clear(1.0), store: wgpu::StoreOp::Discard }),
                                stencil_ops: Some(wgpu::Operations { load: wgpu::LoadOp::Clear(0), store: wgpu::StoreOp::Discard }),
                            }),
                        ),
                        Some(r) => {
                            let c = scene.buffered[r.scene_index as usize].background;
                            let fbs = self.fbs.as_ref().expect("a container is being drawn");
                            let v = &fbs.entries[&r.id].tex[0].as_ref().expect("main buffer").view;
                            (v, wgpu::Color { r: c[0] as f64, g: c[1] as f64, b: c[2] as f64, a: c[3] as f64 }, top.is_some_and(|t| t.1), None)
                        }
                    };
                    let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                        label: Some(if region.is_some() { "osu-render frame buffer" } else { "osu-render frame" }),
                        color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                            view: target_view,
                            depth_slice: None,
                            resolve_target: None,
                            ops: wgpu::Operations { load: if begun { wgpu::LoadOp::Load } else { wgpu::LoadOp::Clear(color_load) }, store: wgpu::StoreOp::Store },
                        })],
                        depth_stencil_attachment: depth_att,
                        timestamp_writes: timestamp_writes.take(),
                        occlusion_query_set: None,
                        multiview_mask: None,
                    });
                    match self.target_stack.last_mut() {
                        Some(t) => t.1 = true,
                        None => {
                            main_begun = true;
                            if let Some(v) = vrect {
                                pass.set_viewport(v[0], v[1], v[2], v[3], 0.0, 1.0);
                                let (sx, sy) = (v[0].floor(), v[1].floor());
                                let sw = ((v[0] + v[2]).ceil() - sx).min(self.width as f32 - sx);
                                let sh = ((v[1] + v[3]).ceil() - sy).min(self.height as f32 - sy);
                                pass.set_scissor_rect(sx as u32, sy as u32, sw as u32, sh as u32);
                            }
                        }
                    }
                    pass.set_bind_group(0, self.sets[0].as_ref().expect("set 0 made"), &[]);
                    let flat = region.is_some();
                    let slot = region.map_or(0, |r| r.slot);
                    let mut cur_set = 0u32;
                    // 0: nothing bound, 1: shape instances bound, 2: slider buffers bound, 3 to 5: UI quads (mixture, additive, none)
                    let mut bound = 0u32;
                    // The set of UI atlas pages bound to group 1 while UI batches run.
                    let mut ui_set = 0u32;
                    while i < n {
                        match self.builder.batches[i] {
                            Batch::Region { region: k, begin } => {
                                if begin {
                                    // a cached container whose content did not change is blitted again without being redrawn
                                    let r = self.builder.regions[k as usize];
                                    let entry = &self.fbs.as_ref().expect("frame buffers").entries[&r.id];
                                    if r.cached && entry.drawn == Some(r.version) {
                                        stats.fb_reused += 1;
                                        i = r.end_batch + 1;
                                        continue;
                                    }
                                }
                                break;
                            }
                    Batch::Shapes { first, count, set } => {
                        if set != cur_set {
                            pass.set_bind_group(0, self.sets[set as usize].as_ref().expect("set made"), &[]);
                            cur_set = set;
                        }
                        if bound != 1 {
                            stats.pipeline_switches += 1;
                            pass.set_pipeline(&self.shape_pipeline);
                            pass.set_vertex_buffer(0, self.shape_buf.buf.slice(..));
                            bound = 1;
                        }
                        pass.draw(0..4, first..first + count);
                        stats.draw_calls += 1;
                        stats.instances += count;
                    }
                    Batch::Ui { first, count, set, blend_mode } => {
                        // a picture that was removed since the frame was built draws nothing
                        if set >= PICTURE_SET_BASE && self.pictures.get((set - PICTURE_SET_BASE) as usize).and_then(Option::as_ref).is_none() {
                            i += 1;
                            continue;
                        }
                        let ui = self.ui_gpu.as_ref().expect("a UI batch needs the UI pipelines");
                        let want = 3 + blend_mode as u32;
                        let was_ui = (3..=5).contains(&bound);
                        if bound != want {
                            stats.pipeline_switches += 1;
                            pass.set_pipeline(if flat { &ui.pipelines_flat[blend_mode as usize] } else { &ui.pipelines[blend_mode as usize] });
                            bound = want;
                        }
                        let group = if set >= PICTURE_SET_BASE {
                            // a picture of its own
                            match self.pictures.get((set - PICTURE_SET_BASE) as usize).and_then(Option::as_ref) {
                                Some(p) => &p.group,
                                None => unreachable!("checked before the pipeline was set"),
                            }
                        } else if set >= FB_SET_BASE {
                            // a container's frame buffer: `region * 3 + which`
                            let code = set - FB_SET_BASE;
                            let id = self.builder.regions[(code / 3) as usize].id;
                            &self.fbs.as_ref().expect("frame buffers").entries[&id].tex[(code % 3) as usize].as_ref().expect("buffer made").ui_group
                        } else {
                            ui.set(set)
                        };
                        if !was_ui {
                            pass.set_vertex_buffer(0, ui.inst_buf.buf.slice(..));
                            pass.set_bind_group(2, ui.masks(), &[]);
                            pass.set_bind_group(3, ui.pass(), &[slot * PASS_STRIDE as u32]);
                            pass.set_bind_group(1, group, &[]);
                            ui_set = set;
                        } else if ui_set != set {
                            pass.set_bind_group(1, group, &[]);
                            ui_set = set;
                        }
                        pass.draw(0..6, first..first + count);
                        stats.draw_calls += 1;
                        stats.instances += count;
                    }
                    Batch::Sliders { first, count } => {
                        if bound != 2 {
                            pass.set_vertex_buffer(0, self.mesh_vb.buf.slice(..));
                            pass.set_vertex_buffer(1, self.slider_inst_buf.buf.slice(..));
                            pass.set_index_buffer(self.mesh_ib.buf.slice(..), wgpu::IndexFormat::Uint32);
                            bound = 2;
                        }
                        let group = &self.builder.slider_draws[first as usize..(first + count) as usize];
                        let draw = |pass: &mut wgpu::RenderPass<'_>, stats: &mut FrameStats, d: &SliderDraw| {
                            for &(first, count) in &d.ranges {
                                if count > 0 {
                                    pass.draw_indexed(first..first + count, d.base_vertex, d.inst..d.inst + 1);
                                    stats.draw_calls += 1;
                                }
                            }
                        };
                        stats.pipeline_switches += 2;
                        pass.set_pipeline(&self.slider_depth_pipeline);
                        for d in group {
                            draw(&mut pass, &mut stats, d);
                        }
                        pass.set_pipeline(&self.slider_color_pipeline);
                        for d in group {
                            // shortcut: the 8-bit stencil gives 255 distinct marks, so slider body 256 reuses body 1's mark and
                            // where the two overlap the later one is not shaded (only with >255 slider bodies in one frame;
                            // the stencil cannot be cleared inside the pass; upgrade: split the pass or a second stencil bit scheme).
                            pass.set_stencil_reference(d.inst % 255 + 1);
                            draw(&mut pass, &mut stats, d);
                        }
                        stats.instances += count;
                    }
                        }
                        i += 1;
                    }
                }
                // the pass ended: a container's content starts or ends here (or the frame is drawn)
                if i >= n {
                    break;
                }
                let Batch::Region { region: k, begin } = self.builder.batches[i] else { unreachable!("a pass only stops at a container") };
                let r = self.builder.regions[k as usize];
                if begin {
                    stats.fb_redraws += 1;
                    self.target_stack.push((k, false));
                } else {
                    self.target_stack.pop();
                    let fbs = self.fbs.as_mut().expect("frame buffers");
                    run_effects(encoder, fbs, &self.builder.effects, &r, &mut stats);
                    fbs.entries.get_mut(&r.id).expect("entry").drawn = Some(r.version);
                }
                i += 1;
            }
            debug_assert!(self.target_stack.is_empty(), "a container was left open");
        }
        stats.phases.encode = t_encode.elapsed();
        Ok(stats)
    }

    /// Ends a frame whose passes are recorded in `encoder`: the screenshot copy, the GPU timer, the one submit and the present.
    /// `timer`: the frame is one pass, which the GPU timer measured.
    fn submit_frame(&mut self, mut encoder: wgpu::CommandEncoder, surface_tex: Option<wgpu::SurfaceTexture>, timer: bool, stats: &mut FrameStats) {
        let mut capture = None;
        if std::mem::take(&mut self.capture_requested) {
            let tex = match (&surface_tex, &self.target) {
                (Some(t), _) if self.capture_ok => Some(&t.texture),
                (None, Target::Offscreen { texture, .. }) => Some(texture),
                _ => None,
            };
            if let Some(tex) = tex {
                capture = Some(Capture::encode(&self.device, &mut encoder, tex, (self.width, self.height), self.format));
            }
        }
        if timer && let Some(t) = &mut self.gpu_timer {
            t.resolve(&mut encoder);
        }
        self.belt.finish_and_recall_on_submit(&encoder);
        let t_submit = Instant::now();
        self.queue.submit([encoder.finish()]);
        stats.phases.submit = t_submit.elapsed();
        if let Some(mut c) = capture {
            c.start_map();
            self.capture = Some(c);
        }
        if timer && let Some(t) = &mut self.gpu_timer {
            t.end_frame();
        }
        if let Some(t) = surface_tex {
            let t_present = Instant::now();
            self.queue.present(t);
            stats.phases.present = t_present.elapsed();
        }
    }

    /// Asks for a copy of the next frame that is drawn (a screenshot). The copy runs on the GPU inside that frame;
    /// [`take_capture`](Self::take_capture) then gives the pending copy, and [`Capture::finish`] (call it on another
    /// thread) turns it into an image without holding up drawing. False when this surface cannot be copied from.
    pub fn request_capture(&mut self) -> bool {
        self.capture_requested = self.capture_ok || matches!(self.target, Target::Offscreen { .. });
        self.capture_requested
    }

    /// The copy of a frame asked for with [`request_capture`](Self::request_capture), once that frame was drawn.
    pub fn take_capture(&mut self) -> Option<Capture> {
        self.capture.take()
    }

    /// Read the last rendered frame back as RGBA. Offscreen renderers only.
    pub fn read_pixels(&mut self) -> Result<image::RgbaImage, RenderError> {
        let Target::Offscreen { texture, .. } = &self.target else {
            return Err(RenderError::NotOffscreen);
        };
        let (w, h) = (self.width, self.height);
        let row = w * 4;
        let padded = row.div_ceil(wgpu::COPY_BYTES_PER_ROW_ALIGNMENT) * wgpu::COPY_BYTES_PER_ROW_ALIGNMENT;
        let buf = self.device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("readback"),
            size: (padded * h) as u64,
            usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
            mapped_at_creation: false,
        });
        let mut encoder = self.device.create_command_encoder(&wgpu::CommandEncoderDescriptor { label: None });
        encoder.copy_texture_to_buffer(
            wgpu::TexelCopyTextureInfo {
                texture,
                mip_level: 0,
                origin: wgpu::Origin3d::ZERO,
                aspect: wgpu::TextureAspect::All,
            },
            wgpu::TexelCopyBufferInfo {
                buffer: &buf,
                layout: wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(padded), rows_per_image: Some(h) },
            },
            wgpu::Extent3d { width: w, height: h, depth_or_array_layers: 1 },
        );
        self.queue.submit([encoder.finish()]);
        let (tx, rx) = std::sync::mpsc::channel();
        buf.slice(..).map_async(wgpu::MapMode::Read, move |r| {
            let _ = tx.send(r);
        });
        self.device
            .poll(wgpu::PollType::wait_indefinitely())
            .map_err(|e| RenderError::Readback(e.to_string()))?;
        rx.recv()
            .map_err(|e| RenderError::Readback(e.to_string()))?
            .map_err(|e| RenderError::Readback(e.to_string()))?;
        let data = buf
            .slice(..)
            .get_mapped_range()
            .map_err(|e| RenderError::Readback(e.to_string()))?;
        let mut pixels = Vec::with_capacity((row * h) as usize);
        for y in 0..h as usize {
            let s = y * padded as usize;
            pixels.extend_from_slice(&data[s..s + row as usize]);
        }
        drop(data);
        buf.unmap();
        image::RgbaImage::from_raw(w, h, pixels).ok_or_else(|| RenderError::Readback("bad image size".into()))
    }
}

/// A frame copied into a mappable buffer. Created by the renderer; [`finish`](Self::finish) waits for the GPU on the
/// calling thread and builds the image.
pub struct Capture {
    device: wgpu::Device,
    buffer: wgpu::Buffer,
    width: u32,
    height: u32,
    padded_row: u32,
    /// The frame's bytes are B, G, R, A.
    bgra: bool,
    rx: Option<std::sync::mpsc::Receiver<Result<(), wgpu::BufferAsyncError>>>,
}

impl Capture {
    fn encode(device: &wgpu::Device, encoder: &mut wgpu::CommandEncoder, tex: &wgpu::Texture, size: (u32, u32), format: wgpu::TextureFormat) -> Self {
        let (width, height) = size;
        let padded_row = (width * 4).div_ceil(wgpu::COPY_BYTES_PER_ROW_ALIGNMENT) * wgpu::COPY_BYTES_PER_ROW_ALIGNMENT;
        let buffer = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("capture"),
            size: u64::from(padded_row) * u64::from(height),
            usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
            mapped_at_creation: false,
        });
        encoder.copy_texture_to_buffer(
            wgpu::TexelCopyTextureInfo { texture: tex, mip_level: 0, origin: wgpu::Origin3d::ZERO, aspect: wgpu::TextureAspect::All },
            wgpu::TexelCopyBufferInfo {
                buffer: &buffer,
                layout: wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(padded_row), rows_per_image: Some(height) },
            },
            wgpu::Extent3d { width, height, depth_or_array_layers: 1 },
        );
        let bgra = matches!(format, wgpu::TextureFormat::Bgra8Unorm | wgpu::TextureFormat::Bgra8UnormSrgb);
        Capture { device: device.clone(), buffer, width, height, padded_row, bgra, rx: None }
    }

    /// Called after the copy was submitted.
    fn start_map(&mut self) {
        let (tx, rx) = std::sync::mpsc::channel();
        self.buffer.slice(..).map_async(wgpu::MapMode::Read, move |r| {
            let _ = tx.send(r);
        });
        self.rx = Some(rx);
    }

    /// Image size in pixels.
    pub fn size(&self) -> (u32, u32) {
        (self.width, self.height)
    }

    /// Waits for the copy (polling the device, so the drawing thread is not blocked) and returns the picture.
    pub fn finish(self) -> Result<image::RgbaImage, RenderError> {
        let rx = self.rx.as_ref().ok_or_else(|| RenderError::Readback("capture was not submitted".into()))?;
        let started = Instant::now();
        loop {
            let _ = self.device.poll(wgpu::PollType::Poll);
            match rx.recv_timeout(std::time::Duration::from_millis(2)) {
                Ok(r) => break r.map_err(|e| RenderError::Readback(e.to_string()))?,
                Err(std::sync::mpsc::RecvTimeoutError::Timeout) if started.elapsed() < std::time::Duration::from_secs(10) => {}
                Err(e) => return Err(RenderError::Readback(e.to_string())),
            }
        }
        let data = self.buffer.slice(..).get_mapped_range().map_err(|e| RenderError::Readback(e.to_string()))?;
        let row = self.width as usize * 4;
        let mut pixels = Vec::with_capacity(row * self.height as usize);
        for y in 0..self.height as usize {
            let s = y * self.padded_row as usize;
            pixels.extend_from_slice(&data[s..s + row]);
        }
        drop(data);
        self.buffer.unmap();
        if self.bgra {
            for px in pixels.chunks_exact_mut(4) {
                px.swap(0, 2);
            }
        }
        // The screenshot is opaque whatever the frame's alpha was.
        for px in pixels.chunks_exact_mut(4) {
            px[3] = 255;
        }
        image::RgbaImage::from_raw(self.width, self.height, pixels).ok_or_else(|| RenderError::Readback("bad image size".into()))
    }
}

/// Cheap two-lane 64-bit hash over `u64` words (zero-copy, zero-alloc) used to skip `mask_buf`
/// GPU uploads when the mask records are identical to the previous frame.
#[inline]
fn hash_bytes_128(bytes: &[u8]) -> (usize, u64, u64) {
    const K1: u64 = 0x517cc1b727220a95;
    const K2: u64 = 0x9e3779b97f4a7c15;
    let mut h1 = bytes.len() as u64 ^ 0xcbf29ce484222325;
    let mut h2 = (bytes.len() as u64).wrapping_mul(K2) ^ 0x84222325cbf29ce4;
    let mut chunks = bytes.chunks_exact(16);
    for c in chunks.by_ref() {
        let a = u64::from_le_bytes(c[0..8].try_into().expect("8 bytes"));
        let b = u64::from_le_bytes(c[8..16].try_into().expect("8 bytes"));
        h1 = (h1.rotate_left(5) ^ a).wrapping_mul(K1);
        h2 = (h2.rotate_left(7) ^ b).wrapping_mul(K2);
    }
    let rem = chunks.remainder();
    if rem.len() >= 8 {
        let a = u64::from_le_bytes(rem[0..8].try_into().expect("8 bytes"));
        h1 = (h1.rotate_left(5) ^ a).wrapping_mul(K1);
    }
    for &byte in &rem[rem.len() & !7..] {
        h2 = (h2.rotate_left(5) ^ byte as u64).wrapping_mul(K2);
    }
    (bytes.len(), h1 ^ h2.rotate_right(17), h2 ^ h1.rotate_right(29))
}

#[cfg(test)]
mod tests {
    use super::*;
    use wgpu::PresentMode::*;

    #[test]
    fn present_preference_falls_back_through_supported_modes() {
        let all = [Fifo, Mailbox, Immediate];
        assert_eq!(pick_present_mode(PresentPreference::Vsync, &all), Fifo);
        assert_eq!(pick_present_mode(PresentPreference::Immediate, &all), Immediate);
        assert_eq!(pick_present_mode(PresentPreference::Immediate, &[Fifo, Mailbox]), Mailbox);
        assert_eq!(pick_present_mode(PresentPreference::Mailbox, &[Fifo, Immediate]), Fifo);
        assert_eq!(pick_present_mode(PresentPreference::LowestLatency, &[]), Fifo);
    }

    fn hw(b: wgpu::Backends) -> Attempt {
        Attempt::hardware(b)
    }

    #[test]
    fn backend_preference_falls_back_through_backends() {
        let sw = Attempt { backends: wgpu::Backends::DX12, software: true };
        if cfg!(windows) {
            assert_eq!(backend_attempts_for(BackendPreference::Auto), vec![hw(wgpu::Backends::VULKAN), hw(wgpu::Backends::all()), sw]);
            assert_eq!(backend_attempts_for(BackendPreference::Dx12), vec![hw(wgpu::Backends::DX12), hw(wgpu::Backends::all()), sw]);
            assert_eq!(backend_attempts_for(BackendPreference::Vulkan), vec![hw(wgpu::Backends::VULKAN), hw(wgpu::Backends::all()), sw]);
            assert_eq!(backend_attempts_for(BackendPreference::Any), vec![hw(wgpu::Backends::all()), sw]);
        } else {
            assert_eq!(backend_attempts_for(BackendPreference::Auto), vec![hw(wgpu::Backends::all())]);
            assert_eq!(backend_attempts_for(BackendPreference::Dx12), vec![hw(wgpu::Backends::DX12), hw(wgpu::Backends::all())]);
            assert_eq!(backend_attempts_for(BackendPreference::Vulkan), vec![hw(wgpu::Backends::VULKAN), hw(wgpu::Backends::all())]);
            assert_eq!(backend_attempts_for(BackendPreference::Any), vec![hw(wgpu::Backends::all())]);
        }
    }

    #[test]
    fn the_software_renderer_is_only_ever_the_last_attempt() {
        for pref in [BackendPreference::Auto, BackendPreference::Dx12, BackendPreference::Vulkan, BackendPreference::Any] {
            let list = backend_attempts_for(pref);
            let (last, rest) = list.split_last().expect("at least one attempt");
            assert!(rest.iter().all(|a| !a.software), "{pref:?}: a real adapter is always tried first");
            assert_eq!(last.software, cfg!(windows), "{pref:?}");
        }
        // a backend list the user named gets no software fallback behind it
        assert!(!hw(wgpu::Backends::empty()).software);
    }

    #[test]
    fn no_backend_fails_with_the_list_of_what_was_tried() {
        assert_eq!(parse_backends("none"), wgpu::Backends::empty());
        assert_eq!(parse_backends(" "), wgpu::Backends::empty());
        let e = match pollster::block_on(Renderer::new_offscreen_in(8, 8, RenderConfig::default(), vec![hw(wgpu::Backends::empty()), hw(wgpu::Backends::empty())])) {
            Ok(_) => panic!("an empty backend set must not give a renderer"),
            Err(e) => e,
        };
        let text = e.to_string();
        assert!(matches!(e, RenderError::NoAdapter(_)), "{text}");
        assert_eq!(text.matches("Backends(").count(), 2, "one entry per attempt: {text}");
    }

    /// Every hardware attempt failing (nothing to find in an empty backend set) ends in Windows' software renderer.
    #[cfg(windows)]
    #[test]
    fn when_every_real_adapter_fails_windows_software_renderer_draws() {
        let attempts = vec![hw(wgpu::Backends::empty()), Attempt { backends: wgpu::Backends::DX12, software: true }];
        let r = pollster::block_on(Renderer::new_offscreen_in(8, 8, RenderConfig::default(), attempts)).expect("WARP renders");
        let name = r.adapter_name().to_ascii_lowercase();
        assert!(name.contains("basic render") || name.contains("warp"), "adapter was {name}");
    }

    #[test]
    fn software_adapters_are_told_from_real_ones() {
        use wgpu::DeviceType::*;
        assert!(is_software_adapter("Microsoft Basic Render Driver", Other));
        assert!(is_software_adapter("llvmpipe (LLVM 17.0.6, 256 bits)", Cpu));
        assert!(is_software_adapter("Anything", Cpu));
        assert!(is_software_adapter("SwiftShader Device (Subzero)", Other));
        assert!(!is_software_adapter("NVIDIA GeForce RTX 4070", DiscreteGpu));
        assert!(!is_software_adapter("Intel(R) UHD Graphics", IntegratedGpu));
    }

    #[test]
    fn a_named_gpu_gets_no_software_fallback() {
        let has_sw = |env: Option<&str>| backend_attempts_with(BackendPreference::Auto, env).iter().any(|a| a.software);
        assert_eq!(has_sw(None), cfg!(windows));
        assert!(!has_sw(Some("RTX 9999")), "a GPU that is not there is reported, not replaced by WARP");
        assert_eq!(has_sw(Some("warp")), cfg!(windows));
        assert_eq!(has_sw(Some(" CPU ")), cfg!(windows));
    }

    #[test]
    fn a_device_that_cannot_be_made_ends_one_attempt_not_the_search() {
        // the first adapter's device fails, the second attempt gets its go
        FAIL_DEVICES.with(|n| n.set(1));
        let attempts = vec![hw(wgpu::Backends::all()), hw(wgpu::Backends::all())];
        let r = pollster::block_on(Renderer::new_offscreen_in(8, 8, RenderConfig::default(), attempts));
        assert!(r.is_ok(), "the second attempt renders");
        assert_eq!(FAIL_DEVICES.with(|n| n.get()), 0);
        // every attempt's failure is kept in the final message
        FAIL_DEVICES.with(|n| n.set(2));
        let attempts = vec![hw(wgpu::Backends::all()), hw(wgpu::Backends::all())];
        let e = match pollster::block_on(Renderer::new_offscreen_in(8, 8, RenderConfig::default(), attempts)) {
            Ok(_) => panic!("both devices failed"),
            Err(e) => e.to_string(),
        };
        assert_eq!(e.matches("injected failure").count(), 2, "{e}");
        FAIL_DEVICES.with(|n| n.set(0));
    }

    /// With a real adapter present, the whole Auto list picks the same adapter the hardware-only list does, never WARP.
    #[cfg(windows)]
    #[test]
    fn a_real_adapter_is_preferred_to_the_software_one() {
        let list = backend_attempts_for(BackendPreference::Auto);
        let hardware_only: Vec<Attempt> = list.iter().copied().filter(|a| !a.software).collect();
        let Ok(real) = pollster::block_on(Renderer::new_offscreen_in(8, 8, RenderConfig::default(), hardware_only)) else {
            return; // this PC has no real adapter: nothing to prefer
        };
        let all = pollster::block_on(Renderer::new_offscreen_in(8, 8, RenderConfig::default(), list)).expect("renders");
        assert_eq!(all.adapter_name(), real.adapter_name());
    }

    #[test]
    fn required_limits_stay_within_the_adapter_and_cover_the_renderer() {
        let mut weak = wgpu::Limits::downlevel_defaults();
        weak.max_texture_dimension_2d = 4096;
        let l = required_limits(&weak);
        assert_eq!(l.max_texture_dimension_2d, 4096);
        let strong = required_limits(&wgpu::Limits::default());
        assert_eq!(strong.max_texture_dimension_2d, 8192);
        assert!(strong.max_storage_buffers_per_shader_stage >= 1);
        assert!(strong.max_bind_groups >= 4 && strong.max_sampled_textures_per_shader_stage >= 16);
        assert!(strong.check_limits(&wgpu::Limits::default()) || strong.max_texture_dimension_2d <= 8192);
    }

    #[test]
    fn adapter_choice_by_name_or_warp() {
        let (basic, gpu) = (("Microsoft Basic Render Driver", wgpu::DeviceType::Cpu), ("NVIDIA GeForce", wgpu::DeviceType::DiscreteGpu));
        assert!(adapter_matches("warp", basic.0, basic.1));
        assert!(adapter_matches("basic render", basic.0, basic.1));
        assert!(!adapter_matches("warp", gpu.0, gpu.1));
        assert!(adapter_matches("geforce", gpu.0, gpu.1));
    }
}
