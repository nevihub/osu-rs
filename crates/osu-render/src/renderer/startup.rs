//! GPU start-up: backend and adapter choice, device limits, the pre-warm thread and both constructors.
use super::*;
use std::sync::Mutex;

#[cfg(test)]
mod tests;

/// Phase timer for start-up: prints `render-init: <phase> <ms>` lines when `OSU_RENDER_TRACE` is set.
pub(super) struct Trace(Option<Instant>);

impl Trace {
    pub(super) fn new() -> Self {
        Trace(std::env::var_os("OSU_RENDER_TRACE").map(|_| Instant::now()))
    }
    pub(super) fn lap(&mut self, phase: &str) {
        if let Some(t) = self.0.as_mut() {
            println!("render-init: {phase} {:.1} ms", t.elapsed().as_secs_f64() * 1000.0);
            *t = Instant::now();
        }
    }
}

pub(super) fn pick_present_mode(pref: PresentPreference, supported: &[wgpu::PresentMode]) -> wgpu::PresentMode {
    use wgpu::PresentMode::*;
    let chain: &[wgpu::PresentMode] = match pref {
        PresentPreference::LowestLatency | PresentPreference::Uncapped | PresentPreference::Immediate => &[Immediate, Mailbox, Fifo],
        PresentPreference::Mailbox => &[Mailbox, Fifo],
        PresentPreference::Vsync => &[Fifo],
    };
    chain.iter().copied().find(|m| supported.contains(m)).unwrap_or(Fifo)
}

/// The retry's present mode: Fifo when listed, else the first listed (an unsupported mode can crash the driver).
fn safe_present_mode(supported: &[wgpu::PresentMode]) -> wgpu::PresentMode {
    if supported.contains(&wgpu::PresentMode::Fifo) {
        wgpu::PresentMode::Fifo
    } else {
        supported.first().copied().unwrap_or(wgpu::PresentMode::Fifo)
    }
}

/// UI pipelines on a helper thread at start-up, never on Vulkan (Intel's driver died before the first frame, T480s)
/// and never on GL: its compiles hold wgpu's GL context lock, so the settings' first frame on a T14 waited forever
/// on an Intel GL compile. On those backends the frame thread makes each pipeline on first use.
pub(super) fn ui_pipeline_thread(backend: wgpu::Backend, window: bool) -> bool {
    window && backend != wgpu::Backend::Vulkan && backend != wgpu::Backend::Gl
}

/// Backends to try in order. `WGPU_BACKEND` (for example `vulkan`, `dx12`, `vulkan,dx12`) overrides: then only that
/// set is tried. Otherwise the preference's first choice (on Windows `Auto` tries DX12 first; `Dx12`
/// gives DXGI's `FLIP_DISCARD` swap chain with a frame-latency waitable object and `ALLOW_TEARING` for `Immediate`),
/// then every backend when that gives no adapter.
///
/// On a PC whose GPUs are all Intel's, Vulkan is never touched unless `OSU_RENDER_ALLOW_INTEL_VULKAN` says so: the
/// preference (even an explicit `--backend vulkan`) becomes DX12 first, exactly as `Auto` does there, and the
/// Vulkan driver that crashed the process before its first frame (`igvk64.dll`) is never loaded.
fn backend_attempts(pref: BackendPreference) -> Vec<Attempt> {
    // `OSU_RENDER_BACKENDS=none` tries no backend at all: the way to prove the "no graphics" start-up message.
    // A backend list the user named is exactly what is tried: no software fallback behind it.
    if let Some(v) = std::env::var_os("OSU_RENDER_BACKENDS") {
        return vec![Attempt::hardware(parse_backends(&v.to_string_lossy()))];
    }
    if let Some(b) = wgpu::Backends::from_env() {
        return vec![Attempt::hardware(b)];
    }
    let intel = cfg!(windows) && only_intel_gpus();
    let allow = allow_intel_vulkan();
    if intel && !allow && matches!(pref, BackendPreference::Vulkan | BackendPreference::Any) {
        static SAID: std::sync::Once = std::sync::Once::new();
        SAID.call_once(|| {
            eprintln!("gfx: Vulkan is not used on this Intel-only PC (its driver can crash the game before the first frame); starting with DX12 instead. Set OSU_RENDER_ALLOW_INTEL_VULKAN=1 to try Vulkan anyway.");
        });
    }
    attempts_for(pref, intel, allow)
}

/// [`backend_attempts`] one by one. Looking for an Intel-only PC opens every GPU (300 ms on a desktop with an RTX 2060), and on
/// Windows `Auto` and `Dx12` start with DX12 whatever it finds: the rest of the list is made only when that fails.
fn attempts_in_turn(pref: BackendPreference) -> Box<dyn Iterator<Item = Attempt>> {
    let named = std::env::var_os("OSU_RENDER_BACKENDS").is_some() || wgpu::Backends::from_env().is_some();
    if cfg!(windows) && !named && matches!(pref, BackendPreference::Auto | BackendPreference::Dx12) {
        let rest = std::iter::once_with(move || backend_attempts(pref).into_iter().skip(1)).flatten();
        return Box::new(std::iter::once(Attempt::hardware(wgpu::Backends::DX12)).chain(rest));
    }
    Box::new(backend_attempts(pref).into_iter())
}

/// Whether `OSU_RENDER_ALLOW_INTEL_VULKAN` asks to use Intel's Vulkan driver anyway (`1`, `true` or `yes`).
fn allow_intel_vulkan() -> bool {
    std::env::var("OSU_RENDER_ALLOW_INTEL_VULKAN").is_ok_and(|v| matches!(v.trim().to_ascii_lowercase().as_str(), "1" | "true" | "yes"))
}

/// The preference on an Intel-only PC: DX12 (as `Auto` already went there), unless the environment allows Vulkan.
fn intel_pref(pref: BackendPreference, intel_only: bool, allow_intel_vulkan: bool) -> BackendPreference {
    if intel_only && !allow_intel_vulkan { BackendPreference::Dx12 } else { pref }
}

/// [`backend_attempts_for`] with the Intel-only rule given: on such a PC Vulkan is taken out of every hardware
/// attempt (an emptied attempt is dropped), so past DX12 comes the catch-all without Vulkan, never the driver
/// the crash guard cannot step around. Pure, so the rule is testable without the hardware.
fn attempts_for(pref: BackendPreference, intel_only: bool, allow_intel_vulkan: bool) -> Vec<Attempt> {
    let mut list = backend_attempts_for(intel_pref(pref, intel_only, allow_intel_vulkan));
    if intel_only && !allow_intel_vulkan {
        without_vulkan(&mut list);
    }
    list
}

/// Whether starting on `chosen` substituted the API the player asked for first (`wanted` is that first attempt's
/// backends; an empty or `all()` wanted never substitutes).
fn backend_substituted(wanted: wgpu::Backends, chosen: wgpu::Backend) -> bool {
    !wanted.is_empty() && !wanted.contains(wgpu::Backends::from(chosen))
}

/// What the swap-chain search does after a surface failure.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum SurfaceFailStep {
    /// Try the next backend attempt.
    NextBackend,
    /// Stop the search here: the caller retries the same window borderless (on the same graphics API).
    StopForBorderless,
}

/// After a surface (swap chain) failure: in exclusive fullscreen the same adapter would be refused again on the
/// next backend only by switching API (on Intel that silently landed on GL), so the search stops and the caller's
/// borderless retry runs on the API that was asked for. Outside exclusive fullscreen the next backend still gets
/// its go, and an adapter that cannot run at all (no surface ever made) does too.
/// Only a DX12 attempt stops: that is the swap chain exclusive fullscreen refuses, and the borderless retry runs on DX12.
/// A Vulkan attempt that fails (no runtime, no surface) goes on to DX12, which may still start exclusive.
fn surface_fail_step(exclusive: bool, backends: wgpu::Backends) -> SurfaceFailStep {
    if exclusive && backends.contains(wgpu::Backends::DX12) { SurfaceFailStep::StopForBorderless } else { SurfaceFailStep::NextBackend }
}

/// Takes Vulkan out of every hardware attempt (an emptied attempt is dropped).
fn without_vulkan(list: &mut Vec<Attempt>) {
    for a in list.iter_mut().filter(|a| !a.software) {
        a.backends.remove(wgpu::Backends::VULKAN);
    }
    list.retain(|a| !a.backends.is_empty());
}

/// Whether every hardware GPU DXGI lists is Intel's. Intel's Vulkan driver (igvk64.dll) crashed the very first start
/// on a T480s (UHD 620, 2026-12-08: the process died before its first frame, and only the next start fell back to DX12
/// through `gpu_guard`), so the fallback list omits Vulkan on Intel-only PCs by default. Asked once per
/// process; DXGI's list needs no Vulkan driver loaded.
fn only_intel_gpus() -> bool {
    static ONCE: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ONCE.get_or_init(|| {
        const INTEL: u32 = 0x8086;
        let instance = make_instance(wgpu::Backends::DX12);
        let infos: Vec<wgpu::AdapterInfo> = pollster::block_on(instance.enumerate_adapters(wgpu::Backends::DX12))
            .iter()
            .map(|a| a.get_info())
            .filter(|i| matches!(i.device_type, wgpu::DeviceType::IntegratedGpu | wgpu::DeviceType::DiscreteGpu))
            .collect();
        let intel = !infos.is_empty() && infos.iter().all(|i| i.vendor == INTEL);
        if intel {
            eprintln!("gfx: only Intel graphics found ({}); starting with DX12", infos[0].name);
        }
        intel
    })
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
        return is_cpu_adapter(name, device_type);
    }
    name.to_ascii_lowercase().contains(&w)
}

/// An adapter of type CPU, or Windows' WARP by its name ("Microsoft Basic Render Driver").
fn is_cpu_adapter(name: &str, device_type: wgpu::DeviceType) -> bool {
    device_type == wgpu::DeviceType::Cpu || name.to_ascii_lowercase().contains("basic render")
}

/// Whether an adapter draws on the CPU: Windows' WARP ("Microsoft Basic Render Driver"), llvmpipe, lavapipe, SwiftShader.
fn is_software_adapter(name: &str, device_type: wgpu::DeviceType) -> bool {
    let n = name.to_ascii_lowercase();
    is_cpu_adapter(name, device_type) || ["llvmpipe", "lavapipe", "swiftshader"].iter().any(|k| n.contains(k))
}

fn adapter_options<'a, 'w>(surface: Option<&'a wgpu::Surface<'w>>, fallback: bool) -> wgpu::RequestAdapterOptions<'a, 'w> {
    wgpu::RequestAdapterOptions {
        power_preference: wgpu::PowerPreference::HighPerformance,
        force_fallback_adapter: fallback,
        compatible_surface: surface,
        apply_limit_buckets: false,
    }
}

/// The adapter for `instance`: the one `OSU_RENDER_ADAPTER` names when set, otherwise wgpu's high-performance pick.
/// `surface` limits the choice to adapters that can present to it.
async fn select_adapter(instance: &wgpu::Instance, attempt: Attempt, surface: Option<&wgpu::Surface<'_>>) -> Result<wgpu::Adapter, String> {
    let a = pick_adapter(instance, attempt, surface).await?;
    // The UI vertex stage reads the mask buffer. Vulkan, DX12 and Metal always allow that; a GL adapter without it ends
    // this attempt so the next backend gets its go, instead of failing later at bind group creation.
    if !a.get_downlevel_capabilities().flags.contains(wgpu::DownlevelFlags::VERTEX_STORAGE) {
        return Err(format!("{} ({:?}): no storage buffers in the vertex stage", a.get_info().name, a.get_info().backend));
    }
    Ok(a)
}

async fn pick_adapter(instance: &wgpu::Instance, attempt: Attempt, surface: Option<&wgpu::Surface<'_>>) -> Result<wgpu::Adapter, String> {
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
            .request_adapter(&adapter_options(surface, true))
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
        .request_adapter(&adapter_options(surface, false))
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
/// - one read-only storage buffer in the vertex and fragment stages (the UI masks), within downlevel's four;
/// - 4 bind groups, one sampler, small dynamic uniforms: inside the downlevel numbers;
/// - sampled textures per stage: as many as the adapter allows, at most 64, so the two bind-group systems (the
///   shape pages in group 0 and the UI pages in group 1, counted together by the limit) can show many atlas pages
///   per set (`Renderer::assemble` splits the budget between them; a device allowing only the downlevel 16 gets
///   exactly the old 8-and-7 sets);
/// - bindings alive at once: wgpu's DX12 backend keeps a table of this many descriptors resident, 30.5 MB on an RTX 2060 for the
///   default of a million. Here it is 4 MB there: room for 2000 groups of 64 pages, where a frame needs a few.
///
/// Everything is then clamped to what the adapter offers.
fn required_limits(adapter_limits: &wgpu::Limits) -> wgpu::Limits {
    let mut l = wgpu::Limits::downlevel_defaults();
    l.max_texture_dimension_2d = adapter_limits.max_texture_dimension_2d.min(8192);
    l.max_sampled_textures_per_shader_stage = adapter_limits.max_sampled_textures_per_shader_stage.min(64);
    l.max_non_sampler_bindings = 1 << 17;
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
        // DX12 gets a flip-model swap chain and runs the background UI pipeline warmer. Windows may
        // still compose fullscreen frames (see docs/LAZER-FIRST-RELEASE.md). The 16-run Windows
        // PresentMon measurements (2026-12-13) recorded 8.81 ms P99 present-to-display and
        // 194.4 MiB working set on DX12.
        BackendPreference::Auto if cfg!(windows) => vec![wgpu::Backends::DX12, wgpu::Backends::all()],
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


/// What `Renderer::prewarm` makes on a helper thread: the instance, an adapter (neither needs the window) and its device.
struct Warm {
    backends: wgpu::Backends,
    instance: wgpu::Instance,
    adapter: Option<wgpu::Adapter>,
    /// The device and queue of `adapter`.
    device: Option<(wgpu::Device, wgpu::Queue)>,
    /// The device's pipelines, under way (see [`Pipelines`]).
    pipelines: Option<Pipelines>,
}

static WARM: Mutex<Option<std::thread::JoinHandle<Warm>>> = Mutex::new(None);

fn take_warm() -> Option<Warm> {
    let h = WARM.lock().unwrap_or_else(|e| e.into_inner()).take()?;
    h.join().ok()
}

/// Puts a built instance, adapter and device back where `take_warm` finds them, for a second `new_for_window` on the same window.
fn keep_for_retry(w: Warm) {
    let mut slot = WARM.lock().unwrap_or_else(|e| e.into_inner());
    if slot.is_none() {
        *slot = std::thread::Builder::new().name("gpu-retry".into()).spawn(move || w).ok();
    }
}

/// No wgpu default validation (its indirect-draw pipelines compile at every `request_device`), only `WGPU_*` env flags.
fn instance_flags() -> wgpu::InstanceFlags {
    // Naming every pass and command list for a GPU debugger costs time each frame; `WGPU_DISCARD_HAL_LABELS=0` brings the names back.
    wgpu::InstanceFlags::DISCARD_HAL_LABELS.with_env()
}

fn make_instance(backends: wgpu::Backends) -> wgpu::Instance {
    let mut desc = wgpu::InstanceDescriptor::new_without_display_handle();
    desc.backends = backends;
    desc.flags = instance_flags();
    // Defaults to DxgiFromHwnd + Dx12Compiler::Auto (dynamic DXC with built-in FXC fallback, no extra DLLs)
    // + Wait on the frame-latency waitable object, while honoring WGPU_DX12_* overrides when set.
    desc.backend_options = wgpu::BackendOptions::from_env_or_default();
    wgpu::Instance::new(desc)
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
        let Some(Attempt { backends, software: false }) = attempts_in_turn(pref).next() else { return };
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
                // The format every desktop swap chain lists first; a window with another one makes its own set.
                let pipelines = device.as_ref().zip(adapter.as_ref()).and_then(|((d, _), a)| {
                    let info = a.get_info();
                    ui_pipeline_thread(info.backend, true).then(|| Pipelines::start(d, wgpu::TextureFormat::Bgra8Unorm, true, info.device_type))
                });
                trace.lap("prewarm thread: pipelines started");
                Warm { backends, instance, adapter, device, pipelines }
            })
            .ok();
    }

    /// Joins a still-running prewarm thread: exiting mid driver init races the drivers' destructors (T480s, 2026-12-11).
    pub fn prewarm_wait() {
        if let Some(p) = take_warm().and_then(|w| w.pipelines) {
            p.finish();
        }
    }

    pub async fn new_for_window(window: Arc<winit::window::Window>, cfg: RenderConfig) -> Result<Self, RenderError> {
        let mut trace = Trace::new();
        let size = window.inner_size();
        let (w, h) = (size.width.max(1), size.height.max(1));
        let mut last_err = RenderError::NoAdapter("no backend tried".into());
        let mut tried: Vec<String> = Vec::new();
        // The first attempt whose swap chain was refused, kept for the caller's next try on the same window
        // (it falls back to borderless) instead of being made again; set only when every attempt fails.
        let mut retry_warm: Option<Warm> = None;
        let mut warm = take_warm();
        trace.lap("prewarm wait");
        // Backends whose swap chain was refused, kept out of later attempts (wgpu would pick the same adapter again).
        let mut refused = wgpu::Backends::empty();
        let mut attempts = attempts_in_turn(cfg.backend).peekable();
        // The first hardware attempt's backends: starting on anything else is an API substitution, logged below.
        let wanted = attempts.peek().filter(|a| !a.software).map(|a| a.backends).unwrap_or_default();
        // Exclusive fullscreen: a refused swap chain stops the search (see `surface_fail_step`), so the caller can
        // retry this window borderless on the same API instead of the search silently switching API (GL on Intel).
        let exclusive = matches!(window.fullscreen(), Some(winit::window::Fullscreen::Exclusive(_)));
        for attempt in attempts {
            let attempt = if attempt.software { attempt } else { Attempt { backends: attempt.backends.difference(refused), ..attempt } };
            if attempt.backends.is_empty() {
                continue;
            }
            let backends = attempt.backends;
            let (instance, pre, mut pipelines) = match warm.take() {
                Some(w) if w.backends == backends => (w.instance, w.adapter.zip(w.device), w.pipelines),
                _ => (make_instance(backends), None, None),
            };
            trace.lap("instance");
            let surface = match instance.create_surface(window.clone()) {
                Ok(s) => s,
                Err(e) => {
                    tried.push(format!("{backends:?}: window surface: {e}"));
                    last_err = RenderError::Surface(String::new());
                    // No adapter yet (this API may not even load): the next API may still start exclusive.
                    continue;
                }
            };
            trace.lap("surface");
            let prewarmed = if let Some((adapter, dq)) = pre
                && !attempt.software
                && adapter.is_surface_supported(&surface)
            {
                trace.lap("adapter and device (prewarmed)");
                Some((adapter, dq))
            } else {
                pipelines = None; // of the device not taken
                None
            };
            // An adapter whose device cannot be made ends only this attempt: the next backend still gets its go.
            let (adapter, (device, queue)) = match prewarmed {
                Some(pair) => pair,
                None => match Self::adapter_and_device(&instance, attempt, Some(&surface), Some(&mut trace)).await {
                    Ok(pair) => pair,
                    Err(e) => {
                        tried.push(e);
                        last_err = RenderError::NoAdapter(String::new());
                        continue;
                    }
                },
            };
            let caps = surface.get_capabilities(&adapter);
            let format = caps
                .formats
                .iter()
                .copied()
                .find(|f| matches!(f, wgpu::TextureFormat::Bgra8Unorm | wgpu::TextureFormat::Rgba8Unorm))
                .or_else(|| caps.formats.first().copied());
            let Some((mut format, mut config)) = format.and_then(|f| Some((f, surface.get_default_config(&adapter, w, h)?))) else {
                tried.push(format!("{backends:?}: window surface: {}", if caps.formats.is_empty() { "surface supports no formats" } else { "surface not supported by adapter" }));
                last_err = RenderError::Surface(String::new());
                let api = wgpu::Backends::from(adapter.get_info().backend);
                if retry_warm.is_none() {
                    retry_warm = Some(Warm { backends, instance, adapter: Some(adapter), device: Some((device, queue)), pipelines: None });
                }
                drop(surface);
                if surface_fail_step(exclusive, api) == SurfaceFailStep::StopForBorderless {
                    break;
                }
                continue;
            };
            let mut present_mode = pick_present_mode(cfg.present, &caps.present_modes);
            #[cfg(windows)]
            { present_mode = dxgi_exclusive::compatible_mode(adapter.get_info().backend, present_mode); }
            config.format = format;
            let mut capture_ok = caps.usages.contains(wgpu::TextureUsages::COPY_SRC);
            if capture_ok {
                config.usage |= wgpu::TextureUsages::COPY_SRC;
            }
            config.present_mode = present_mode;
            config.desired_maximum_frame_latency = wanted_frame_latency(adapter.get_info().backend, present_mode, cfg.present);
            trace.lap("caps");
            trace.lap("device");
            let device_lost = super::watch_device_lost(&device);
            #[cfg(not(target_arch = "wasm32"))]
            device.on_uncaptured_error(std::sync::Arc::new(|error| {
                if matches!(&error, wgpu::Error::Validation { description, .. } if description.contains("In Surface::get_current_texture_view")) {
                    eprintln!("gfx: {error}");
                } else {
                    panic!("{error}");
                }
            }));
            if let Err(first) = super::configure_checked(&device, &surface, &config) {
                // Once more with the safest config, after a wait for an exclusive fullscreen mode switch to settle.
                std::thread::sleep(std::time::Duration::from_millis(100));
                let size = window.inner_size();
                config.width = size.width.max(1);
                config.height = size.height.max(1);
                format = caps.formats.first().copied().unwrap_or(format);
                config.format = format;
                present_mode = safe_present_mode(&caps.present_modes);
                config.present_mode = present_mode;
                config.usage = wgpu::TextureUsages::RENDER_ATTACHMENT;
                capture_ok = false;
                config.desired_maximum_frame_latency = 2;
                if let Err(second) = super::configure_checked(&device, &surface, &config) {
                    // The swap chain is what failed (exclusive fullscreen: "Invalid surface"), not the GPU.
                    tried.push(format!(
                        "{backends:?}: window surface: the swap chain cannot be configured at {}x{}: {first}; again at {}x{}: {second}",
                        w, h, config.width, config.height
                    ));
                    last_err = RenderError::Surface(String::new());
                    refused |= wgpu::Backends::from(adapter.get_info().backend);
                    drop(surface);
                    let api = wgpu::Backends::from(adapter.get_info().backend);
                    if retry_warm.is_none() && !device_lost.load(std::sync::atomic::Ordering::Relaxed) {
                        retry_warm = Some(Warm { backends, instance, adapter: Some(adapter), device: Some((device, queue)), pipelines: None });
                    }
                    if surface_fail_step(exclusive, api) == SurfaceFailStep::StopForBorderless {
                        break;
                    }
                    continue;
                }
            }
            if device_lost.load(std::sync::atomic::Ordering::Relaxed) {
                tried.push(format!("{backends:?}: window surface: the GPU device was lost while the swap chain was set up"));
                last_err = RenderError::Surface(String::new());
                drop(surface);
                if surface_fail_step(exclusive, wgpu::Backends::from(adapter.get_info().backend)) == SurfaceFailStep::StopForBorderless {
                    break;
                }
                continue;
            }
            let (w, h) = (config.width, config.height);
            trace.lap("configure");
            let target = Target::Window {
                surface: Arc::new(surface), config, _window: window.clone(),
                #[cfg(windows)]
                exclusive: dxgi_exclusive::enabled(adapter.get_info().backend).then(|| std::sync::atomic::AtomicBool::new(false)),
            };
            let mut r = Self::assemble(device, queue, target, format, w, h, cfg, Some(present_mode), adapter.get_info(), Some(device_lost), pipelines);
            r.supported_present = caps.present_modes;
            r.capture_ok = capture_ok;
            if !capture_ok {
                eprintln!("gfx: screenshots cannot be taken on this surface (its usages are {:?}); F12 will say so", caps.usages);
            }
            if backend_substituted(wanted, r.backend()) {
                eprintln!("gfx: substitution: asked for {wanted:?} first, but starting on {:?} ({})", r.backend(), r.adapter_name());
            }
            trace.lap("assemble (shaders, pipelines, buffers)");
            return Ok(r);
        }
        if let Some(warm) = retry_warm.take() {
            keep_for_retry(warm);
        }
        Err(last_err.with_tried(&tried))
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
            let instance = make_instance(attempt.backends);
            match Self::adapter_and_device(&instance, attempt, None, None).await {
                Ok(found_here) => {
                    found = Some(found_here);
                    break;
                }
                Err(e) => tried.push(e),
            }
        }
        let Some((adapter, (device, queue))) = found else { return Err(RenderError::NoAdapter(String::new()).with_tried(&tried)) };
        let (w, h) = (width.max(1), height.max(1));
        let format = wgpu::TextureFormat::Rgba8Unorm;
        let target = offscreen_target(&device, format, w, h);
        Ok(Self::assemble(device, queue, target, format, w, h, cfg, None, adapter.get_info(), None, None))
    }

    /// One attempt's adapter and device; the error is the `tried` line for this attempt. `trace` gets the `adapter` lap.
    async fn adapter_and_device(
        instance: &wgpu::Instance,
        attempt: Attempt,
        surface: Option<&wgpu::Surface<'_>>,
        trace: Option<&mut Trace>,
    ) -> Result<(wgpu::Adapter, (wgpu::Device, wgpu::Queue)), String> {
        let line = |e: &dyn std::fmt::Display| format!("{:?}{}: {e}", attempt.backends, attempt.label());
        let adapter = select_adapter(instance, attempt, surface).await.map_err(|e| line(&e))?;
        if let Some(t) = trace {
            t.lap("adapter");
        }
        let dq = Self::request_device(&adapter).await.map_err(|e| line(&e))?;
        attempt.warn_if_software(&adapter);
        Ok((adapter, dq))
    }

    async fn request_device(adapter: &wgpu::Adapter) -> Result<(wgpu::Device, wgpu::Queue), RenderError> {
        #[cfg(test)]
        if FAIL_DEVICES.with(|n| n.get() > 0) {
            FAIL_DEVICES.with(|n| n.set(n.get() - 1));
            return Err(RenderError::Device(format!("{} ({:?}): injected failure", adapter.get_info().name, adapter.get_info().backend)));
        }
        if std::env::var_os("OSU_RENDER_TRACE").is_some() {
            let (l, f) = (adapter.limits(), adapter.features());
            println!(
                "render-init: adapter limits sampled_textures/stage {}, samplers {}, binding_array_elements {}, max_bind_groups {}; features binding_array={}",
                l.max_sampled_textures_per_shader_stage,
                l.max_samplers_per_shader_stage,
                l.max_binding_array_elements_per_shader_stage,
                l.max_bind_groups,
                f.contains(wgpu::Features::TEXTURE_BINDING_ARRAY)
            );
        }
        adapter
            .request_device(&wgpu::DeviceDescriptor {
                label: Some("osu-render"),
                required_features: adapter.features() & if adapter.get_info().backend == wgpu::Backend::Dx12 {
                    wgpu::Features::TIMESTAMP_QUERY | wgpu::Features::MAPPABLE_PRIMARY_BUFFERS // see `FrameBlock`
                } else {
                    wgpu::Features::TIMESTAMP_QUERY
                },
                required_limits: required_limits(&adapter.limits()),
                // The default `Performance` hint makes the NVIDIA driver commit ~500 MB of host-visible heap blocks
                // up front (private bytes 808 MB in play); `MemoryUsage` keeps them small (536 MB) for the same scene.
                // `MemoryUsage` still grows its sub-allocation blocks 8, 16, 32, 64 MB (gpu-allocator reuses a block
                // only while it holds something, so scattered live pictures pin whole blocks); fixed 4 MB blocks keep
                // the pinned waste to a block at a time and give bigger textures a block of their own.
                memory_hints: wgpu::MemoryHints::Manual { suballocated_device_memory_block_size: 4 * 1024 * 1024..4 * 1024 * 1024 },
                ..Default::default()
            })
            .await
            .map_err(|e| {
                let i = adapter.get_info();
                RenderError::Device(format!("{} ({:?}): {e}", i.name, i.backend))
            })
    }
}
