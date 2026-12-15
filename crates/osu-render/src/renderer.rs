use crate::buffered::{BufferGpu, PARAM_STRIDE};
use crate::builder::{Batch, EffectKind, EffectRec, FrameBuilder, ImageRect, Region, ShapeInst, SliderDraw, FB_SET_BASE, IMAGE_BASE, PAGES_PER_SET, PASS_STRIDE, PICTURE_SET_BASE};
use crate::config::{BackendPreference, FrameStats, PassKind, PresentPreference, RenderConfig, RenderError};
use crate::fill;
use crate::gpu_mem::{texture_bytes, Kind, Tracked};
use crate::gpu_timer::GpuTimer;
use crate::layout::Layout;
use crate::scene::{Blend, Scene, SliderId, SpriteId};
use crate::ui::{Corners, MaskingInfo, UiQuad, UiTexture};
use crate::slider::{SliderInst, SliderMesh, SliderVertex};
use crate::text::{TextAtlas, make_texture};
use crate::ui_gpu::UiGpu;
use bytemuck::{Pod, Zeroable};
use std::sync::Arc;
use std::time::{Duration, Instant};

mod rounded;
mod startup;
use startup::{Trace, pick_present_mode, ui_pipeline_thread};

// Uncapped Windows Vulkan and macOS Metal Immediate use latency 2 (3 images) for CPU/GPU overlap.
fn frame_latency(backend: wgpu::Backend, mode: wgpu::PresentMode, pref: PresentPreference) -> u32 {
    let overlap = (cfg!(target_os = "macos") && backend == wgpu::Backend::Metal)
        || (cfg!(windows) && backend == wgpu::Backend::Vulkan && pref == PresentPreference::Uncapped);
    if overlap && mode == wgpu::PresentMode::Immediate { 2 } else { 1 }
}

/// `surface.configure` with its validation error caught: wgpu's default handler panics on one (`Surface::configure:
/// Invalid surface` on DX12 when `ResizeBuffers` or the swap chain creation is refused, for example while the display
/// switches into exclusive fullscreen), which ends the program with 0xC0000409. An `Err` leaves the surface
/// unconfigured, and the next `acquire` configures it again.
pub(crate) fn configure_checked(device: &wgpu::Device, surface: &wgpu::Surface<'_>, config: &wgpu::SurfaceConfiguration) -> Result<(), String> {
    catch_validation(device, || surface.configure(device, config))
}

/// Runs `f` inside a validation error scope and returns the error it raised, as text.
pub(crate) fn catch_validation(device: &wgpu::Device, f: impl FnOnce()) -> Result<(), String> {
    let scope = device.push_error_scope(wgpu::ErrorFilter::Validation);
    f();
    match pollster::block_on(scope.pop()) {
        Some(e) => Err(e.to_string()),
        None => Ok(()),
    }
}

/// How long acquires in a row may fail after a successful configure before the error is returned,
/// in wall time: a display mode switch (or an alt-tab) may lose the surface for a few seconds, and
/// at this app's frame rates a frame count would give up in milliseconds.
pub(crate) const ACQUIRE_FAIL_LIMIT: Duration = Duration::from_secs(3);
/// How long configures in a row may fail before the error is returned, in wall time (a few seconds).
pub(crate) const CONFIGURE_FAIL_LIMIT: Duration = Duration::from_secs(5);

#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Verdict {
    /// Draw nothing this frame and try again.
    Skip,
    /// Give up: return the render error.
    Fail,
}

/// What a failed acquire or configure leads to: a lost device or failures for `limit` of wall time in a row
/// are errors, else the frame is skipped. The time is measured from the streak's first failure, so how many
/// frames it spans does not matter (at 1000 fps the old frame counts were a few milliseconds).
/// The lost-device report comes through a callback, not an error scope: `acquire` reads this flag. Registered before
/// the first surface configure, so a device removed during start-up is seen too.
pub(crate) fn watch_device_lost(device: &wgpu::Device) -> Arc<std::sync::atomic::AtomicBool> {
    let lost = Arc::new(std::sync::atomic::AtomicBool::new(false));
    let flag = Arc::clone(&lost);
    device.set_device_lost_callback(move |reason, msg| {
        eprintln!("gfx: GPU device lost ({reason:?}): {msg}");
        flag.store(true, std::sync::atomic::Ordering::Relaxed);
    });
    lost
}

pub(crate) fn failure_verdict(device_lost: bool, streak_started: Instant, now: Instant, limit: Duration) -> Verdict {
    if device_lost || now.saturating_duration_since(streak_started) >= limit { Verdict::Fail } else { Verdict::Skip }
}

/// A picture of `create_picture`: its texture and the UI shader's bind group showing it.
struct PictureGpu {
    _mem: Tracked,
    texture: wgpu::Texture,
    _view: wgpu::TextureView,
    size: [u32; 2],
    group: wgpu::BindGroup,
}

pub(crate) const DEPTH_FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Depth24PlusStencil8;
/// The staging copy `write_image` keeps for the next picture, at most this many bytes.
const IMAGE_SCRATCH_KEEP: usize = 1 << 20;
/// Width and height of an image page unless a picture needs a bigger one.
/// A 4096 page starts as a texture of this size and grows with its pictures (power-of-two sizes only, so texel positions divide exactly).
const PAGE_START: u32 = 256;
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
    mem: Tracked,
}

impl GrowBuf {
    pub(crate) fn new(device: &wgpu::Device, label: &'static str, usage: wgpu::BufferUsages) -> Self {
        let cap = 4096;
        let buf = Self::make(device, label, usage, cap);
        Self { buf, cap, usage, label, mem: Tracked::new(Kind::Buffers, cap) }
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
        self.mem.set(cap);
        true
    }
}

/// One texture of pictures added with `Renderer::add_image`, packed in rows (shelves).
struct ImagePage {
    _mem: Tracked,
    texture: wgpu::Texture,
    view: wgpu::TextureView,
    /// Width and height in texels of the page as pictures are placed on it (the shelf packing's square).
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
    Offscreen { texture: wgpu::Texture, view: wgpu::TextureView, _mem: Tracked },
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
    /// the first pass clears the image, later ones draw over it
    clear: bool,
    /// the scene's own view rectangle and playfield rectangle apply (the `under` and `over` scenes cover the whole surface)
    use_view: bool,
    /// the frame is drawn into the frame texture (`frame_pic`) at its origin, not onto the surface at the view's corner
    offscreen: bool,
    /// the clear colour is the view state's backdrop (a pass of an empty scene that clears behind a rounded frame)
    backdrop_clear: bool,
    /// what the GPU timer calls this pass
    kind: PassKind,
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
    /// Surface-sized depth attachment, made by the first slider pass or prewarm: a menu holds none.
    depth_view: Option<(wgpu::TextureView, Tracked, [u32; 2])>,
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
    /// [`Renderer::set_fill_sampling`]: measure every nth pass (0: never).
    fill_every: u32,
    fill_tick: u32,
    /// This pass measures its fill (decided at the start of `record_pass`).
    fill_stats: bool,
    /// A screenshot of the next drawn frame was asked for ([`Renderer::request_capture`]).
    capture_requested: bool,
    /// Whether the swap chain's images can be copied from (the surface was configured with `COPY_SRC`).
    capture_ok: bool,
    /// A failed surface configure was printed already (one line per streak).
    configure_warned: std::sync::atomic::AtomicBool,
    /// The surface holds a valid swap chain (false after a failed configure, until one succeeds).
    surface_ok: std::sync::atomic::AtomicBool,
    /// Set by the device-lost callback.
    device_lost: Arc<std::sync::atomic::AtomicBool>,
    /// When the current run of failed acquires or configures started (`None` when the last one worked).
    bad_since: std::sync::Mutex<Option<Instant>>,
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
    /// New image pages are made at their full size instead of growing from `PAGE_START` (each growth copies
    /// the page and waits for the GPU: tens of ms). Off except while a caller paces uploads over frames.
    image_pages_full: bool,
    image_scratch: Vec<u8>,
    shape_pipeline: wgpu::RenderPipeline,
    /// The shapes pipeline for a pass with no depth attachment (a frame with no sliders).
    shape_pipeline_flat: wgpu::RenderPipeline,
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
    ui_pending: Option<std::sync::mpsc::Receiver<UiGpu>>,
    /// The frame buffers and effect pipelines of buffered containers; made the first time a frame draws one.
    fbs: Option<BufferGpu>,
    /// The pictures of `create_picture`; a removed one leaves `None`.
    pictures: Vec<Option<PictureGpu>>,
    /// The picture a rounded frame is drawn into (index in `pictures`, size), see `prepare_rounded_frame`.
    frame_pic: Option<(u32, [u32; 2])>,
    /// Depth attachment matching `frame_pic`'s size, for a rounded scene pass that draws sliders offscreen.
    frame_depth: Option<(wgpu::TextureView, Tracked, [u32; 2])>,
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
fn run_effects(encoder: &mut wgpu::CommandEncoder, fbs: &BufferGpu, effects: &[EffectRec], r: &Region, stats: &mut FrameStats, mut timer: Option<&mut GpuTimer>, fill: bool) {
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
            timestamp_writes: timer.as_mut().and_then(|t| t.pass_writes(PassKind::Effect)),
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
        if fill {
            stats.pass_px += u64::from(entry.size[0]) * u64::from(entry.size[1]);
        }
    }
}

/// Adds one drawn quad of `px` pixels to the fill numbers; a quad over half of its `target_px` is a big one (and is printed
/// when `OSU_RENDER_FILL` is set).
fn note_fill(stats: &mut FrameStats, px: f32, target_px: f32, what: &str, set: u32, alpha: f32) {
    stats.fill_px += px as u64;
    // OSU_RENDER_FILL=2 also lists every quad over 2 % of the target
    if px >= target_px * 0.02 && px < target_px * 0.5 && fill::log_level() == 2 {
        println!("fill: medium {what} set {set} {:.1}% alpha {alpha:.2}", 100.0 * px / target_px);
    }
    if px >= target_px * 0.5 {
        stats.big_quads += 1;
        stats.big_quad_px += px as u64;
        if fill::log_level() > 0 {
            println!("fill: big {what} set {set} {:.0}% of the target, alpha {alpha:.2}", 100.0 * px / target_px);
        }
    }
}

fn depth_texture(device: &wgpu::Device, w: u32, h: u32) -> (wgpu::TextureView, Tracked) {
    let view = device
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
        .create_view(&wgpu::TextureViewDescriptor::default());
    // Depth24PlusStencil8: 4 bytes a texel on most drivers
    (view, Tracked::new(Kind::Depth, texture_bytes(w, h, 4, 1)))
}

fn ensure_depth(slot: &mut Option<(wgpu::TextureView, Tracked, [u32; 2])>, device: &wgpu::Device, size: [u32; 2]) {
    if slot.as_ref().is_none_or(|(_, _, s)| *s != size) {
        let (view, mem) = depth_texture(device, size[0], size[1]);
        *slot = Some((view, mem, size));
    }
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
    Target::Offscreen { texture, view, _mem: Tracked::new(Kind::Target, texture_bytes(w, h, 4, 1)) }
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
        device_lost: Option<Arc<std::sync::atomic::AtomicBool>>,
    ) -> Self {
        let mut trace = Trace::new();
        let device_lost = device_lost.unwrap_or_else(|| watch_device_lost(&device));
        let atlas = TextAtlas::new(&device, None);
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
                buffers: &[Some(shape_layout.clone())],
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

        // Same shapes pipeline without a depth attachment, for frames with no sliders (no depth clear then).
        let shape_pipeline_flat = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("shapes flat"),
            layout: Some(&pl),
            vertex: wgpu::VertexState {
                module: &shapes_mod,
                entry_point: Some("vs_main"),
                compilation_options: Default::default(),
                buffers: &[Some(shape_layout.clone())],
            },
            primitive: strip,
            depth_stencil: None,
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
        let ui_pending = ui_pipeline_thread(info.backend, matches!(target, Target::Window { .. })).then(|| {
            let (d, f, b) = (device.clone(), format, bgl.clone());
            let (tx, rx) = std::sync::mpsc::channel();
            // hands the UI state over as soon as it is made (it holds no pipeline yet), then makes the pipelines the first
            // frames did not ask for
            std::thread::Builder::new()
                .name("ui-pipelines".into())
                .spawn(move || {
                    let ui = UiGpu::new(&d, f, &b);
                    let pipes = ui.pipes.clone();
                    if tx.send(ui).is_ok() {
                        pipes.warm();
                    }
                })
                .expect("spawn the UI pipeline thread");
            rx
        });
        let layout = Layout::for_window(w as f32, h as f32);
        let mut r = Self {
            depth_view: None,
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
            frame_depth: None,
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
            fill_every: u32::from(fill::log_level() > 0),
            fill_tick: 0,
            fill_stats: false,
            capture_requested: false,
            capture_ok: true,
            configure_warned: std::sync::atomic::AtomicBool::new(false),
            surface_ok: std::sync::atomic::AtomicBool::new(true),
            device_lost,
            bad_since: std::sync::Mutex::new(None),
            capture: None,
            globals_buf,
            sets: Vec::new(),
            dummy_view,
            max_page: 0,
            bgl,
            sampler,
            image_pages: Vec::new(),
            image_pages_full: false,
            image_scratch: Vec::new(),
            shape_pipeline,
            shape_pipeline_flat,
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
                let ok = configure_checked(&self.device, surface, config);
                *self.surface_ok.get_mut() = ok.is_ok();
                if let Err(e) = ok {
                    // Not fatal: the next frame's acquire configures again.
                    eprintln!("gfx: surface resize to {w}x{h} failed ({e}); trying again on the next frame");
                }
            }
            Target::Offscreen { .. } => {
                self.target = offscreen_target(&self.device, self.format, w, h);
            }
        }
        self.depth_view = None; // the next slider pass makes the new size's
        self.frame_depth = None;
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

    /// Requested queue depth on the configured surface, including any fallback at startup.
    pub fn desired_frame_latency(&self) -> Option<u32> {
        let Target::Window { config, .. } = &self.target else { return None };
        Some(config.desired_maximum_frame_latency)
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
        let depth = frame_latency(self.backend, mode, pref);
        let depth_changed = depth != frame_latency(self.backend, config.present_mode, self.cfg.present);
        self.cfg.present = pref;
        if config.present_mode != mode || depth_changed {
            config.desired_maximum_frame_latency = depth;
            config.present_mode = mode;
            let ok = configure_checked(&self.device, surface, config);
            *self.surface_ok.get_mut() = ok.is_ok();
            if let Err(e) = ok {
                eprintln!("gfx: surface reconfigure for present mode {mode:?} failed ({e}); trying again on the next frame");
            }
        }
        self.present_mode = Some(mode);
        Some(mode)
    }

    /// Turns the fill numbers of [`FrameStats`] on or off (`fill_px`, `pass_px`, `big_quads`): they walk every instance
    /// drawn, so they are off unless asked for (or the `OSU_RENDER_FILL` environment variable is set, which also prints each big
    /// quad). On: every frame.
    pub fn set_fill_stats(&mut self, on: bool) {
        self.fill_every = u32::from(on);
    }

    /// Fill numbers on every `n`th pass only (0: off). A frame that is not measured reports `FrameStats::target_px == 0`, which the
    /// diagnostics skip, so their averages stay averages over the measured frames.
    pub fn set_fill_sampling(&mut self, n: u32) {
        self.fill_every = n;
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

    // A picture can be the very first UI resource. Reuse the worker's bind groups and
    // pipelines even in that case, instead of starting a second synchronous compilation.
    fn ensure_ui(&mut self) {
        self.ui_gpu.get_or_insert_with(|| {
            self.ui_pending.take().and_then(|rx| rx.recv().ok())
                .unwrap_or_else(|| UiGpu::new(&self.device, self.format, &self.bgl))
        });
    }

    /// Makes the UI pipelines on first use and packs the registered UI pictures the scene draws that the atlas lacks,
    /// ahead of the first frame that draws them, avoiding cold-start mipmap and upload spikes during gameplay.
    pub fn prewarm_ui_images(&mut self, images: &[crate::UiImage]) {
        // Buffered containers' pipelines compile on first use: make them at this prewarm (menu/play attach), not on a gameplay frame.
        self.fbs.get_or_insert_with(|| BufferGpu::new(&self.device, self.format));
        if images.is_empty() {
            return;
        }
        self.ensure_ui();
        let ui = self.ui_gpu.as_mut().unwrap();
        let missing: Vec<crate::UiImage> = images.iter().copied().filter(|img| self.builder.ui_rects.get(img.0 as usize).is_none_or(Option::is_none)).collect();
        if !missing.is_empty() {
            ui.presize_images(&self.device, &missing); // the known batch grows each page straight to its final window
            for &img in &missing {
                if self.builder.ui_rects.get(img.0 as usize).is_none_or(Option::is_none) {
                    ui.upload_image(&self.device, &self.queue, &mut self.builder.ui_rects, img.0);
                }
            }
        }
        ui.atlas.flush(&self.device, &self.queue);
    }

    /// Uploads every UI picture registered by a synchronous asset load before returning.
    pub fn prewarm_new_ui_images<T>(&mut self, load: impl FnOnce(&mut Self) -> T) -> T {
        let (result, images) = crate::registry::capture_ui_registrations(|| load(self));
        self.prewarm_ui_images(&images);
        result
    }

    /// Frees the pictures whose last owner dropped (see [`UiImageLease`](crate::UiImageLease)): their atlas share or own texture,
    /// then their pixels. Once per frame, before the frame's pictures are uploaded; one atomic load when nothing was dropped.
    pub fn release_dropped_ui_images(&mut self) {
        for h in crate::registry::take_released() {
            if let Some(ui) = &mut self.ui_gpu {
                ui.remove_image(&mut self.builder.ui_rects, h);
            }
            crate::registry::unregister_ui_image(crate::UiImage(h));
        }
    }

    /// The device and queue, for the tests that look at a texture the renderer's parts made.
    #[cfg(test)]
    pub(crate) fn gpu_for_tests(&self) -> (&wgpu::Device, &wgpu::Queue) {
        (&self.device, &self.queue)
    }

    /// (atlas pages made, pictures with a texture of their own made) of the UI atlas now.
    pub fn ui_atlas_counts(&self) -> (usize, usize) {
        self.ui_gpu.as_ref().map_or((0, 0), |ui| ui.atlas.counts())
    }

    fn prepare_ui(&mut self, scene: &Scene) {
        self.ensure_ui();
        let ui = self.ui_gpu.as_mut().unwrap();
        for &h in &scene.ui.used {
            if self.builder.ui_rects.get(h as usize).is_none_or(Option::is_none) {
                ui.upload_image(&self.device, &self.queue, &mut self.builder.ui_rects, h);
            }
        }
        ui.atlas.flush(&self.device, &self.queue);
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
        let index = self.insert_picture(texture, [width, height]);
        let id = crate::PictureId(index as u32);
        self.write_picture(id, rgba);
        Some(id)
    }

    fn insert_picture(&mut self, texture: wgpu::Texture, size: [u32; 2]) -> usize {
        self.ensure_ui();
        let view = texture.create_view(&wgpu::TextureViewDescriptor::default());
        let group = self.ui_gpu.as_ref().unwrap().view_group(&self.device, &view);
        let mem = Tracked::new(Kind::Pictures, texture_bytes(size[0], size[1], 4, 1));
        let pic = PictureGpu { _mem: mem, texture, size, group, _view: view };
        let index = self.pictures.iter().position(Option::is_none).unwrap_or(self.pictures.len());
        if index == self.pictures.len() {
            self.pictures.push(None);
            self.builder.picture_versions.push(0);
        }
        self.pictures[index] = Some(pic);
        // A container cached with a previous occupant of this slot must redraw.
        let version = &mut self.builder.picture_versions[index];
        *version = version.wrapping_add(1);
        index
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
            bytes: self.image_pages.iter().flatten().map(|p| p.texture.width() as u64 * p.texture.height() as u64 * 4).sum(),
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
                // 256), which later pictures may share. With full pages on, a picture that fits a 2048 page gets
                // one of those (made whole, never grown), so an allocation stall is 16 MiB, not the 64 MiB page.
                let size = if pw.max(ph) <= PAGE_SIZE {
                    if self.image_pages_full && pw.max(ph) <= 2048 && self.max_page >= 2048 { 2048 } else { PAGE_SIZE.min(self.max_page) }
                } else {
                    (pw.max(ph).div_ceil(256) * 256).min(self.max_page)
                };
                self.new_image_page(size)
            }
        };
        let page = self.image_pages[index].as_mut()?;
        let (x, y) = shelf_place(page, pw, ph)?;
        page.live += 1;
        self.fit_image_page(index, x + pw, y + ph);
        let page = self.image_pages[index].as_ref()?;
        self.builder.images.push(ImageRect { page: index as u32 + 1, page_w: page.texture.width() as f32, page_h: page.texture.height() as f32, x: x + 1, y: y + 1, w: width, h: height });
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

    /// Makes new image pages at their full size instead of growing from `PAGE_START` (each growth copies the
    /// page and waits for the GPU): `PAGE_SIZE` pages whole, and pictures fitting 2048 on a fixed 2048 page
    /// (see `place_image`). A caller pacing uploads over frames (a play's results art) turns this on for the
    /// duration, so a page is allocated once, whole, at its first picture.
    pub fn set_full_image_pages(&mut self, full: bool) {
        self.image_pages_full = full;
    }

    /// Creates an image page (in a freed slot when there is one) and returns its index.
    fn new_image_page(&mut self, size: u32) -> usize {
        // a 4096 page starts small and grows with its pictures (`fit_image_page`), unless full pages are on
        let (w, h) = if size == PAGE_SIZE && !self.image_pages_full { (PAGE_START, PAGE_START) } else { (size, size) };
        let (texture, view) = self.make_page_texture(w, h);
        let page = Some(ImagePage { _mem: Tracked::new(Kind::ImagePages, texture_bytes(w, h, 4, 1)), texture, view, size, x: 0, y: 0, row_h: 0, live: 0 });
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

    fn make_page_texture(&self, w: u32, h: u32) -> (wgpu::Texture, wgpu::TextureView) {
        let texture = make_texture(&self.device, "osu-render image page", w, h);
        let view = texture.create_view(&wgpu::TextureViewDescriptor::default());
        (texture, view)
    }

    /// Makes the texture of page `index` big enough for texels up to `(need_x, need_y)`: the next powers of two, copying what the
    /// page holds. The uv of every picture on the page is divided by the new size (exact: powers of two).
    fn fit_image_page(&mut self, index: usize, need_x: u32, need_y: u32) {
        let Some(p) = self.image_pages[index].as_ref() else { return };
        if p.size != PAGE_SIZE || (need_x <= p.texture.width() && need_y <= p.texture.height()) {
            return;
        }
        // Powers of two only: a texel position divided by a power of two is exact, so every picture samples as before. (Sizes
        // that are a multiple of 256, e.g. 2560 for pictures needing 2346 x 2484, shift bilinear weights by 1/256 in
        // `a_page_grows_with_its_pictures_and_keeps_pixels`.) One jump to the size needed, never a chain through every step.
        let fit = |cur: u32, need: u32| cur.max(need.next_power_of_two()).min(PAGE_SIZE);
        let (w, h) = (fit(p.texture.width(), need_x), fit(p.texture.height(), need_y));
        let (texture, view) = self.make_page_texture(w, h);
        if fill::log_level() > 0 {
            println!("fill: image page {index} grows to {w}x{h} (need {need_x}x{need_y})");
        }
        let old = self.image_pages[index].as_mut().expect("page");
        let mut encoder = self.device.create_command_encoder(&wgpu::CommandEncoderDescriptor { label: None });
        encoder.copy_texture_to_texture(
            old.texture.as_image_copy(),
            texture.as_image_copy(),
            old.texture.size(),
        );
        self.queue.submit([encoder.finish()]);
        // dropped, not destroyed: a pass of this frame may have recorded a bind group with it (`Scene::under` before the main scene),
        // and wgpu frees it once that work is done
        old.texture = texture;
        // The copy above is the old texture's last use: wait for it, so wgpu drops the old texture (and its
        // allocator block) before the next picture is placed, instead of the two living side by side while the
        // GPU works through the queue. Measured (interleaved, `speed_budget.py --only memory`): ~14 MB of peak.
        let _ = self.device.poll(wgpu::PollType::wait_indefinitely());
        old.view = view;
        old._mem.set(texture_bytes(w, h, 4, 1));
        for r in self.builder.images.iter_mut().filter(|r| r.page as usize == index + 1) {
            r.page_w = w as f32;
            r.page_h = h as f32;
        }
        self.invalidate_set(index);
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
        if n > 0 { ensure_depth(&mut self.depth_view, &self.device, [self.width, self.height]); self.ensure_frame_depth(); } // made at prepare time, not mid-play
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
        if n > 0 { ensure_depth(&mut self.depth_view, &self.device, [self.width, self.height]); self.ensure_frame_depth(); }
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

    /// Rebuilds atlas bind groups invalidated by uploads, then submits and waits for pending GPU work.
    /// Without it the first frame of a play that draws after the pictures were made stalls in
    /// `Queue::submit` for tens of ms (45 ms on an Intel Iris Xe), the clock gap and frame spike of a play's first frames.
    pub fn settle(&mut self) {
        self.ensure_sets();
        if let Some(ui) = &mut self.ui_gpu {
            ui.ensure_bind_groups(&self.device, 0);
        }
        let i = self.queue.submit(std::iter::empty());
        let _ = self.device.poll(wgpu::PollType::Wait { submission_index: Some(i), timeout: None });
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
            let (quads, runs): (&[u8], &[u8]) = (bytemuck::cast_slice(&self.builder.ui), bytemuck::cast_slice(&self.builder.sprite_runs));
            if !quads.is_empty() { ui.inst_buf.reserve(&self.device, quads.len() as u64); put(&ui.inst_buf.buf, 0, quads); }
            if !runs.is_empty() { ui.sprite_run_buf.reserve(&self.device, runs.len() as u64); put(&ui.sprite_run_buf.buf, 0, runs); }
            if !quads.is_empty() || !runs.is_empty() {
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

    /// The start of the current run of surface failures, starting it at `now` when this failure is its first.
    fn bad_streak_started(&self, now: Instant) -> Instant {
        let mut since = self.bad_since.lock().unwrap_or_else(|p| p.into_inner());
        *since.get_or_insert(now)
    }

    /// A surface worked again: the failure run is over.
    fn clear_bad_streak(&self) {
        *self.bad_since.lock().unwrap_or_else(|p| p.into_inner()) = None;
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
                use std::sync::atomic::Ordering::Relaxed;
                use wgpu::CurrentSurfaceTexture as C;
                let skip = || Ok(Frame { surface: None, view: None, acquire_time: t0.elapsed() });
                let lost = || self.device_lost.load(Relaxed);
                // A lost device cannot be repaired by configuring: say so, as before.
                if lost() {
                    return Err(RenderError::Surface("the GPU device was lost".into()));
                }
                // After a failed configure wgpu holds no swap chain, and asking it for a texture then reports to its
                // panicking default handler: configure first, and never ask while the surface is unconfigured.
                if !self.surface_ok.load(Relaxed) {
                    match configure_checked(&self.device, surface, config) {
                        Ok(()) => self.surface_ok.store(true, Relaxed),
                        Err(e) => {
                            let now = Instant::now();
                            let started = self.bad_streak_started(now);
                            if !self.configure_warned.swap(true, Relaxed) {
                                eprintln!("gfx: surface configure failed ({e}); frames are skipped until it works");
                            }
                            return match failure_verdict(lost(), started, now, CONFIGURE_FAIL_LIMIT) {
                                Verdict::Skip => skip(),
                                Verdict::Fail => Err(RenderError::Surface(format!("surface configure keeps failing: {e}"))),
                            };
                        }
                    }
                }
                // Native acquisition reports validation through the device's uncaptured error handler.
                #[cfg(not(target_arch = "wasm32"))]
                let get = || surface.get_current_texture();
                #[cfg(target_arch = "wasm32")]
                let get = || {
                    let scope = self.device.push_error_scope(wgpu::ErrorFilter::Validation);
                    let t = surface.get_current_texture();
                    // Dropping the guard pops immediately and discards the validation error.
                    // get_current_texture already reports it as Validation.
                    drop(scope);
                    t
                };
                let mut tex = get();
                if matches!(tex, C::Outdated | C::Lost | C::Validation) {
                    // The swap chain no longer fits (resize, mode switch): configure again and try once more.
                    self.surface_ok.store(false, Relaxed);
                    if configure_checked(&self.device, surface, config).is_ok() {
                        self.surface_ok.store(true, Relaxed);
                        tex = get();
                    }
                }
                let tex = match tex {
                    C::Success(t) | C::Suboptimal(t) => {
                        self.clear_bad_streak();
                        self.configure_warned.store(false, Relaxed);
                        t
                    }
                    // Occluded, minimised or timed out: nothing to draw this frame.
                    C::Timeout | C::Occluded => return skip(),
                    C::Outdated | C::Lost | C::Validation => {
                        self.surface_ok.store(false, Relaxed);
                        let now = Instant::now();
                        let started = self.bad_streak_started(now);
                        return match failure_verdict(lost(), started, now, ACQUIRE_FAIL_LIMIT) {
                            Verdict::Skip => skip(),
                            Verdict::Fail => Err(RenderError::Surface("surface validation error".into())),
                        };
                    }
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
            self.release_rounded_frame(); // scaling is off: the frame targets are obsolete
            return self.render_pass(frame, scene, PassMode { first: true, clear: true, use_view: true, offscreen: false, backdrop_clear: false, kind: PassKind::Scene }, &vs);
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
        if !rounded { self.release_rounded_frame(); }
        // (scene, the scene's view applies, drawn into the frame texture, clears with the backdrop)
        type PassSpec<'a> = (&'a Scene, bool, bool, bool, PassKind);
        let mut passes: [Option<PassSpec>; 4] = [None; 4];
        let mut n = 0;
        macro_rules! add {
            ($p:expr) => {{
                passes[n] = Some($p);
                n += 1;
            }};
        }
        match scene.under.as_deref() {
            Some(u) => add!((u, false, false, false, PassKind::Under)),
            None if rounded => add!((&blank, false, false, true, PassKind::Compose)),
            None => {}
        }
        if rounded {
            add!((scene, true, true, false, PassKind::Scene));
            add!((&composite, false, false, false, PassKind::Compose));
        } else {
            add!((scene, true, false, false, PassKind::Scene));
        }
        if let Some(o) = scene.over.as_deref() {
            add!((o, false, false, false, PassKind::Over));
        }
        // one encoder and one submit for all of them: the copies and passes run in the order they were recorded
        let mut encoder = self.device.create_command_encoder(&wgpu::CommandEncoderDescriptor { label: None });
        let mut total = FrameStats { acquire_time, ..Default::default() };
        let mut cleared = false;
        let mut result = Ok(());
        for (k, pass) in passes.iter().take(n).enumerate() {
            let Some((sc, use_view, offscreen, backdrop_clear, kind)) = *pass else { unreachable!("the first n passes are set") };
            let target = match (&frame_view, offscreen) {
                (Some(fv), true) => fv,
                _ => &view,
            };
            let clear = offscreen || !cleared;
            if !offscreen {
                cleared = true;
            }
            let mode = PassMode { first: k == 0, clear, use_view, offscreen, backdrop_clear, kind };
            match self.record_pass(&mut encoder, target, sc, mode, &vs, acquire_time) {
                Ok(st) => {
                    total.draw_calls += st.draw_calls;
                    total.instances += st.instances;
                    total.bytes_uploaded += st.bytes_uploaded;
                    total.pipeline_switches += st.pipeline_switches;
                    total.fb_reused += st.fb_reused;
                    total.fb_redraws += st.fb_redraws;
                    total.fill_px += st.fill_px;
                    total.target_px = total.target_px.max(st.target_px);
                    total.pass_px += st.pass_px;
                    total.big_quads += st.big_quads;
                    total.big_quad_px += st.big_quad_px;
                    total.phases.build += st.phases.build;
                    total.phases.upload += st.phases.upload;
                    total.phases.encode += st.phases.encode;
                    if k == 0 {
                        total.gpu_time = st.gpu_time;
                        total.gpu_pass_ns = st.gpu_pass_ns;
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
        self.submit_frame(encoder, surface, &mut total);
        total.cpu_time = t0.elapsed();
        Ok(total)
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
        self.submit_frame(encoder, surface_tex, &mut stats);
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
        self.fill_stats = self.fill_every != 0 && {
            self.fill_tick = self.fill_tick.wrapping_add(1);
            self.fill_tick.is_multiple_of(self.fill_every)
        };
        for &h in &scene.lazy_used {
            if self.builder.lazy.get(h as usize).is_none_or(|v| *v == u32::MAX) {
                self.upload_lazy(h);
            }
        }
        self.release_dropped_ui_images();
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
        let bg = if vrect.is_some() || mode.backdrop_clear { scene.backdrop.or(vs.backdrop).unwrap_or(self.cfg.background) } else { self.cfg.background };
        self.builder.opaque_main_target = bg[3] >= 1.0;
        self.builder.build(scene, &self.queue)?;
        // Only slider bodies read or write depth (the depth pre-pass and the stencil "shaded once" mark).
        // A pass without a Sliders batch — menus, breaks, spinners, every buffered container frame — pays a
        // full-size depth+stencil clear for a buffer nothing reads, so it gets no depth attachment at all
        // and the flat (depth-less) shape/UI pipelines. Pixels are unchanged: nothing drawn then tests depth.
        let has_sliders = self.builder.batches.iter().any(|b| matches!(b, Batch::Sliders { .. }));
        // this pass's depth attachment, made at the first slider pass of this size (a menu keeps none)
        if has_sliders { if mode.offscreen { self.ensure_frame_depth() } else { ensure_depth(&mut self.depth_view, &self.device, [self.width, self.height]) } }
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
        if self.fill_stats {
            stats.target_px = u64::from(self.width) * u64::from(self.height);
        }
        let t_encode = Instant::now();
        stats.phases.build = t_upload - t_build;
        stats.phases.upload = t_encode - t_upload;
        if mode.first
            && let Some(t) = &mut self.gpu_timer
        {
            if let Some((total, per)) = t.collect(&self.device) {
                stats.gpu_time = Some(total);
                stats.gpu_pass_ns = per;
            }
            t.begin_frame();
        }
        {
            let n = self.builder.batches.len();
            let mut i = 0usize;
            let mut main_begun = !mode.clear;
            self.target_stack.clear();
            loop {
                {
                    // The target of this segment: the window, or the frame buffer of the innermost open container.
                    let top = self.target_stack.last().copied();
                    let region = top.map(|(r, _)| self.builder.regions[r as usize]);
                    // depth matches the colour target (surface, or frame texture offscreen); absent without sliders or in a buffered region
                    let main_depth_view: Option<&wgpu::TextureView> = if has_sliders && region.is_none() { Some(if mode.offscreen { &self.frame_depth.as_ref().expect("rounded frame depth ensured for a slider pass").0 } else { &self.depth_view.as_ref().expect("surface depth ensured for a slider pass").0 }) } else { None };
                    let depth_att = main_depth_view.map(|view| wgpu::RenderPassDepthStencilAttachment {
                        view,
                        depth_ops: Some(wgpu::Operations { load: wgpu::LoadOp::Clear(1.0), store: wgpu::StoreOp::Discard }),
                        stencil_ops: Some(wgpu::Operations { load: wgpu::LoadOp::Clear(0), store: wgpu::StoreOp::Discard }),
                    });
                    let (target_view, color_load, begun, depth_att) = match region {
                        None => (
                            view,
                            wgpu::Color { r: bg[0] as f64, g: bg[1] as f64, b: bg[2] as f64, a: bg[3] as f64 },
                            main_begun,
                            depth_att,
                        ),
                        Some(r) => {
                            let c = scene.buffered[r.scene_index as usize].background;
                            let fbs = self.fbs.as_ref().expect("a container is being drawn");
                            let v = &fbs.entries[&r.id].tex[0].as_ref().expect("main buffer").view;
                            (v, wgpu::Color { r: c[0] as f64, g: c[1] as f64, b: c[2] as f64, a: c[3] as f64 }, top.is_some_and(|t| t.1), None)
                        }
                    };
                    // the pixels of the pass's target, and the fill numbers of its quads
                    let (tw, th) = match top {
                        Some((r, _)) => {
                            let sz = self.fbs.as_ref().expect("frame buffers").entries[&self.builder.regions[r as usize].id].size;
                            (sz[0] as f32, sz[1] as f32)
                        }
                        None => (self.width as f32, self.height as f32),
                    };
                    if self.fill_stats && !begun {
                        stats.pass_px += (tw * th) as u64;
                    }
                    let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                        label: Some(if region.is_some() { "osu-render frame buffer" } else { "osu-render frame" }),
                        color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                            view: target_view,
                            depth_slice: None,
                            resolve_target: None,
                            ops: wgpu::Operations { load: if begun { wgpu::LoadOp::Load } else { wgpu::LoadOp::Clear(color_load) }, store: wgpu::StoreOp::Store },
                        })],
                        depth_stencil_attachment: depth_att,
                        timestamp_writes: self.gpu_timer.as_mut().and_then(|t| t.pass_writes(if region.is_some() { PassKind::Container } else { mode.kind })),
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
                                // The target is the frame texture when drawn offscreen: its size is the limit,
                                // or a float rounding of the view's edge puts the scissor one row past it.
                                let [tw, th] = match (mode.offscreen, &self.frame_pic) {
                                    (true, Some((_, size))) => *size,
                                    _ => [self.width, self.height],
                                };
                                let sw = ((v[0] + v[2]).ceil() - sx).min(tw as f32 - sx);
                                let sh = ((v[1] + v[3]).ceil() - sy).min(th as f32 - sy);
                                pass.set_scissor_rect(sx as u32, sy as u32, sw as u32, sh as u32);
                            }
                        }
                    }
                    pass.set_bind_group(0, self.sets[0].as_ref().expect("set 0 made"), &[]);
                    // Flat = no depth attachment in this segment: a buffered container's, or the main pass
                    // of a frame with no sliders (see `has_sliders`).
                    let flat = region.is_some() || !has_sliders;
                    let slot = region.map_or(0, |r| r.slot);
                    let mut cur_set = 0u32;
                    // 0: nothing bound, 1: shape instances bound, 2: slider buffers bound, 3 to 8: UI quads (mixture, additive, none; then the same with the special-case shader)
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
                            // Shapes only draw in the main pass (never inside a buffered container), so the
                            // flat pipeline is the one for a main pass with no depth attachment.
                            pass.set_pipeline(if has_sliders { &self.shape_pipeline } else { &self.shape_pipeline_flat });
                            pass.set_vertex_buffer(0, self.shape_buf.buf.slice(..));
                            bound = 1;
                        }
                        pass.draw(0..4, first..first + count);
                        stats.draw_calls += 1;
                        stats.instances += count;
                        if self.fill_stats {
                            for s in &self.builder.shapes[first as usize..(first + count) as usize] {
                                let px = fill::shape_px(s, tw, th);
                                note_fill(&mut stats, px, tw * th, "shape", set, s.color[3]);
                            }
                        }
                    }
                    Batch::Ui { first, count, set, blend_mode } => {
                        // a picture that was removed since the frame was built draws nothing
                        if set >= PICTURE_SET_BASE && self.pictures.get((set - PICTURE_SET_BASE) as usize).and_then(Option::as_ref).is_none() {
                            i += 1;
                            continue;
                        }
                        let ui = self.ui_gpu.as_ref().expect("a UI batch needs the UI pipelines");
                        let want = 3 + blend_mode as u32;
                        let was_ui = (3..=14).contains(&bound);
                        if bound != want {
                            stats.pipeline_switches += 1;
                            pass.set_pipeline(ui.pipes.get(flat, blend_mode as usize));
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
                        if self.fill_stats {
                            for q in &self.builder.ui[first as usize..(first + count) as usize] {
                                let px = fill::ui_px(q, tw, th);
                                let what = if set >= PICTURE_SET_BASE { "ui picture" } else if set >= FB_SET_BASE { "ui frame buffer" } else { "ui" };
                                note_fill(&mut stats, px, tw * th, what, set, (q.colours[0][1] >> 16) as f32 / 65535.0);
                                if px >= tw * th * 0.5 && fill::log_level() > 0 {
                                    println!("fill:   quad ids {:#x} rgb {:?} pa {:?} pb {:?} coord {:?}", q.ids, [q.colours[0][0] & 0xffff, q.colours[0][0] >> 16, q.colours[0][1] & 0xffff], q.pa, q.pb, q.coord);
                                }
                            }
                        }
                    }
                    Batch::SpriteRun { first, count, set } => {
                        let ui = self.ui_gpu.as_ref().expect("a SpriteRun batch needs the UI pipelines");
                        if bound != 15 {
                            stats.pipeline_switches += 1;
                            pass.set_pipeline(ui.pipes.get(flat, 12));
                            pass.set_vertex_buffer(0, ui.sprite_run_buf.buf.slice(..));
                            if !(3..=14).contains(&bound) {
                                pass.set_bind_group(2, ui.masks(), &[]);
                                pass.set_bind_group(3, ui.pass(), &[slot * PASS_STRIDE as u32]);
                                ui_set = u32::MAX;
                            }
                            bound = 15;
                        }
                        if ui_set != set { pass.set_bind_group(1, ui.set(set), &[]); ui_set = set; }
                        pass.draw(0..6, first..first + count);
                        stats.draw_calls += 1;
                        stats.instances += count;
                        if self.fill_stats {
                            for sp in &self.builder.sprite_runs[first as usize..(first + count) as usize] {
                                let h = &self.builder.masks[sp.hdr_idx as usize];
                                let [m00, m01, m10, m11] = h.rows[0];
                                let area = ((m00 * m11 - m01 * m10).abs() * (h.rows[2][0] * sp.scale[0]).abs() * (h.rows[2][1] * sp.scale[1]).abs()).min(tw * th);
                                note_fill(&mut stats, area, tw * th, "ui sprite run", set, h.scissor[3] * sp.fade);
                            }
                        }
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
                    run_effects(encoder, fbs, &self.builder.effects, &r, &mut stats, self.gpu_timer.as_mut(), self.fill_stats);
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
    fn submit_frame(&mut self, mut encoder: wgpu::CommandEncoder, surface_tex: Option<wgpu::SurfaceTexture>, stats: &mut FrameStats) {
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
        if let Some(t) = &mut self.gpu_timer {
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
        if let Some(t) = &mut self.gpu_timer {
            t.end_frame();
        }
        if let Some(t) = surface_tex {
            let t_present = Instant::now();
            self.queue.present(t);
            stats.phases.present = t_present.elapsed();
            stats.presented = true;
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
            for px in pixels.as_chunks_mut::<4>().0.iter_mut() {
                px.swap(0, 2);
            }
        }
        // The screenshot is opaque whatever the frame's alpha was.
        for px in pixels.as_chunks_mut::<4>().0.iter_mut() {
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
    let (chunks, rem) = bytes.as_chunks::<16>();
    for c in chunks {
        let a = u64::from_le_bytes(c[0..8].try_into().expect("8 bytes"));
        let b = u64::from_le_bytes(c[8..16].try_into().expect("8 bytes"));
        h1 = (h1.rotate_left(5) ^ a).wrapping_mul(K1);
        h2 = (h2.rotate_left(7) ^ b).wrapping_mul(K2);
    }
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
mod timer_tests {
    use super::*;

    #[test]
    fn prewarming_a_load_uploads_its_new_pictures_before_any_frame() {
        let mut r = pollster::block_on(Renderer::new_offscreen(8, 8, RenderConfig::default())).expect("offscreen renderer");
        let register = || crate::register_ui_image(vec![255; 16], 2, 2).unwrap();
        let unrelated = register();
        let loaded = r.prewarm_new_ui_images(|_| [register(), register()]);
        for image in loaded {
            assert!(r.builder.ui_rects[image.0 as usize].is_some());
        }
        assert!(r.builder.ui_rects[unrelated.0 as usize].is_none());
    }

    #[test]
    fn a_dropped_lease_frees_its_picture_at_the_next_frame() {
        use crate::{Corners, UiQuad, UiTexture};
        let mut r = pollster::block_on(Renderer::new_offscreen(8, 8, RenderConfig::default())).expect("offscreen renderer");
        let quad = Corners { tl: [0.0, 0.0], tr: [8.0, 0.0], bl: [0.0, 8.0], br: [8.0, 8.0] };
        let draw = |r: &mut Renderer, image| {
            let mut scene = Scene::new();
            scene.ui_quad(&UiQuad::new(UiTexture::Image(image), quad, Corners::splat([1.0; 4])));
            r.render(&scene).unwrap();
        };
        let large = crate::register_ui_image_large(vec![255; 40 * 10 * 4], 40, 10).unwrap();
        let small = crate::register_ui_image_leased(crate::UiStore::Textures, None, vec![255; 4 * 4 * 4], 4, 4, crate::Wrap::None, crate::Wrap::None).unwrap();
        draw(&mut r, large.image());
        draw(&mut r, small.image());
        assert_eq!(r.ui_atlas_counts(), (1, 1));
        let (before, _) = crate::ui_registry_stats();
        drop(large);
        drop(small);
        assert_eq!(r.ui_atlas_counts(), (1, 1), "nothing is freed until a frame runs");
        r.render(&Scene::new()).unwrap();
        assert_eq!(r.ui_atlas_counts(), (0, 0));
        assert!(crate::ui_registry_stats().0 + 2 <= before);
    }

    #[test]
    fn first_frame_after_attach_reuses_the_settled_bind_groups() {
        use crate::{Corners, UiQuad, UiTexture};

        let mut r = match pollster::block_on(Renderer::new_offscreen(8, 8, RenderConfig::default())) {
            Ok(renderer) => renderer,
            Err(e @ RenderError::NoAdapter(_)) => {
                eprintln!("Skipping first-frame bind group test: {e}");
                return;
            }
            Err(e) => panic!("offscreen renderer: {e}"),
        };
        let mut scene = Scene::new();
        let quad = Corners { tl: [0.0, 0.0], tr: [8.0, 0.0], bl: [0.0, 8.0], br: [8.0, 8.0] };
        let colour = Corners::splat([1.0; 4]);
        scene.ui_quad(&UiQuad::new(UiTexture::White, quad, colour));
        r.render(&scene).unwrap();
        let menu_group = r.ui_gpu.as_ref().unwrap().set(0).clone();

        // The menu used the dummy page. Attach uploads the atlas page that replaces it.
        let image = r.prewarm_new_ui_images(|_| crate::register_ui_image(vec![255; 16 * 16 * 4], 16, 16).unwrap());
        r.settle();
        let ui = r.ui_gpu.as_ref().unwrap();
        let pages = ui.set(0).clone();
        let pass = ui.pass().clone();
        let masks = ui.masks().clone();
        let globals = r.sets[0].clone();
        assert_ne!(menu_group, pages);

        let mut play = Scene::new();
        play.ui_quad(&UiQuad::new(UiTexture::Image(image), quad, colour));
        assert_eq!(r.render(&play).unwrap().draw_calls, 1);
        let ui = r.ui_gpu.as_ref().unwrap();
        assert_eq!(ui.set(0), &pages);
        assert_eq!(ui.pass(), &pass);
        assert_eq!(ui.masks(), &masks);
        assert_eq!(r.sets[0], globals);
    }

    /// One completed readback followed by polls with nothing new gives one sample, not one per poll.
    #[test]
    fn a_gpu_result_is_handed_out_once() {
        let mut r = pollster::block_on(Renderer::new_offscreen(64, 64, RenderConfig::default())).expect("no usable GPU adapter");
        if !r.set_gpu_timing(true) {
            eprintln!("adapter {} has no TIMESTAMP_QUERY: nothing to check", r.adapter_name());
            return;
        }
        // Metal needs real fragment work and resolves each sample in the following submission.
        let mut scene = Scene::new();
        for i in 0..30 {
            scene.disc([((i % 8) * 8) as f32, ((i / 8) * 8) as f32], 6.0, [1.0, 0.5, 0.2, 0.8], [0.2, 0.5, 1.0, 0.8], Blend::Alpha);
        }
        let device = r.device.clone();
        let mut first = None;
        for frame in 0..30 {
            r.render(&scene).unwrap();
            r.wait_idle();
            first = r.gpu_timer.as_mut().unwrap().collect(&device);
            if frame == 0 && cfg!(target_os = "macos") {
                assert!(first.is_none(), "never resolve Metal's end sample in the pass's own submission");
            }
            if first.is_some() {
                break;
            }
        }
        assert!(first.is_some(), "the finished readback is picked up");
        let timer = r.gpu_timer.as_mut().expect("timer");
        for _ in 0..5 {
            assert!(timer.collect(&device).is_none(), "the same frame is not reported again");
        }
    }
}

#[cfg(test)]
mod configure_tests {
    use super::*;

    #[test]
    fn failures_skip_until_the_time_limit_and_a_lost_device_never_skips() {
        // The limits are wall time, not frames: at 1000 fps a streak started 299 ms ago has already
        // produced ~299 failing frames, far past the old frame-count limits (3 and 300), and must
        // still be skipped while a mode switch or an alt-tab recovers.
        let t0 = Instant::now();
        let ms = Duration::from_millis;
        assert_eq!(failure_verdict(false, t0, t0, ACQUIRE_FAIL_LIMIT), Verdict::Skip);
        assert_eq!(failure_verdict(false, t0, t0 + ms(299), ACQUIRE_FAIL_LIMIT), Verdict::Skip);
        assert_eq!(failure_verdict(false, t0, t0 + ACQUIRE_FAIL_LIMIT - ms(1), ACQUIRE_FAIL_LIMIT), Verdict::Skip);
        assert_eq!(failure_verdict(false, t0, t0 + ACQUIRE_FAIL_LIMIT, ACQUIRE_FAIL_LIMIT), Verdict::Fail);
        assert_eq!(failure_verdict(true, t0, t0, ACQUIRE_FAIL_LIMIT), Verdict::Fail, "a lost device never skips");
        assert_eq!(failure_verdict(false, t0, t0 + CONFIGURE_FAIL_LIMIT - ms(1), CONFIGURE_FAIL_LIMIT), Verdict::Skip);
        assert_eq!(failure_verdict(false, t0, t0 + CONFIGURE_FAIL_LIMIT, CONFIGURE_FAIL_LIMIT), Verdict::Fail);
        assert_eq!(failure_verdict(true, t0, t0, CONFIGURE_FAIL_LIMIT), Verdict::Fail);
    }

    #[test]
    fn a_validation_error_is_caught_not_fatal() {
        let r = pollster::block_on(Renderer::new_offscreen(8, 8, RenderConfig::default())).expect("offscreen renderer");
        let bad = wgpu::BufferDescriptor { label: None, size: 4, usage: wgpu::BufferUsages::MAP_READ | wgpu::BufferUsages::MAP_WRITE, mapped_at_creation: false };
        let err = catch_validation(&r.device, || {
            let _ = r.device.create_buffer(&bad);
        });
        assert!(err.is_err(), "MAP_READ with MAP_WRITE is invalid and must be reported");
        assert!(catch_validation(&r.device, || {}).is_ok());
    }
}
