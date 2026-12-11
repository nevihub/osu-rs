//! The first-launch screen of a PC without osu!lazer: lazer's fonts, pictures and sounds are downloaded once from
//! ppy's public NuGet packages (see [`osu_skin::nuget`]) while this screen shows how far it is.
//!
//! It cannot use lazer's own fonts (they are what is missing), so it draws with the renderer's bundled font on a
//! black background with lazer's pink: a plain loading screen in lazer's colours. When the download fails (offline,
//! a damaged file, a full disk) the screen says what went wrong and what to do, and Enter or a click tries again.
//!
//! The work runs on a thread ([`Job`]); the window only reads its [`Phase`]. The window runs on the process's one
//! event loop ([`crate::event_loop`]) and gives it back, so the game can use it next.

use crate::args::Args;
use osu_render::{Align, Color, PresentPreference, RenderConfig, Renderer, Scene};
use osu_skin::nuget::{self, Downloader, Progress, Stage};
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use winit::application::ApplicationHandler;
use winit::dpi::PhysicalSize;
use winit::event::{ElementState, MouseButton, WindowEvent};
use winit::event_loop::{ActiveEventLoop, ControlFlow};
use winit::keyboard::{Key, NamedKey};
use winit::platform::run_on_demand::EventLoopExtRunOnDemand;
use winit::window::{Window, WindowId};

/// lazer's accent pink (`Colour4(255, 102, 170)`, the osu! logo colour).
// lazer: OsuColour.Pink
const PINK: Color = [1.0, 0.4, 0.667, 1.0];
const WHITE: Color = [1.0, 1.0, 1.0, 1.0];
const GREY: Color = [0.62, 0.62, 0.66, 1.0];
const RED: Color = [1.0, 0.36, 0.36, 1.0];
const TRACK: Color = [0.16, 0.16, 0.19, 1.0];

/// Where the job is.
#[derive(Clone, Debug, PartialEq)]
pub enum Phase {
    Working(Progress),
    /// What went wrong, and what to do about it.
    Failed { error: String, advice: &'static str },
    Done,
}

/// One try at getting the resources, on its own thread.
pub struct Job {
    phase: Arc<Mutex<Phase>>,
    thread: Option<std::thread::JoinHandle<()>>,
}

impl Job {
    /// Starts [`nuget::ensure_from_nuget`] for `root` on a thread.
    pub fn start(root: PathBuf, base: String, packages: Vec<nuget::Package>, dl: Arc<dyn Downloader + Send + Sync>) -> Job {
        let first = packages.first().map_or("", |p| p.id);
        let phase = Arc::new(Mutex::new(Phase::Working(Progress { stage: Stage::Downloading, package: first, index: 0, count: packages.len(), done: 0, total: None })));
        let shared = Arc::clone(&phase);
        let thread = std::thread::Builder::new().name("nuget-download".into()).spawn(move || {
            let set = |p: Phase| *shared.lock().unwrap_or_else(|e| e.into_inner()) = p;
            let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| nuget::ensure_from_nuget(&root, &base, &packages, dl.as_ref(), &mut |p| set(Phase::Working(*p)))));
            set(match r {
                Ok(Ok(_)) => Phase::Done,
                Ok(Err(e)) => Phase::Failed { error: e.to_string(), advice: e.advice() },
                Err(_) => Phase::Failed { error: "the download thread stopped unexpectedly".into(), advice: "Try again." },
            });
        });
        match thread {
            Ok(t) => Job { phase, thread: Some(t) },
            Err(e) => {
                *phase.lock().unwrap_or_else(|e| e.into_inner()) = Phase::Failed { error: format!("cannot start the download: {e}"), advice: "Close other programs and try again." };
                Job { phase, thread: None }
            }
        }
    }

    pub fn phase(&self) -> Phase {
        self.phase.lock().unwrap_or_else(|e| e.into_inner()).clone()
    }

    /// Waits for the thread (tests).
    pub fn wait(&mut self) {
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
    }
}

/// How far the whole job is, 0 to 1, from the package sizes and the stage.
pub fn overall(p: &Progress, packages: &[nuget::Package]) -> f32 {
    let total: u64 = packages.iter().map(|k| k.approx_bytes).sum::<u64>().max(1);
    if p.index >= packages.len() {
        return 0.97;
    }
    let before: u64 = packages[..p.index].iter().map(|k| k.approx_bytes).sum();
    let frac = |done: u64, total: Option<u64>| total.filter(|t| *t > 0).map_or(0.0, |t| (done as f64 / t as f64).clamp(0.0, 1.0));
    // Downloading is most of the time; unpacking the dll (135 MB for the pictures) is the rest.
    let within = match p.stage {
        Stage::Downloading => 0.85 * frac(p.done, p.total),
        Stage::Verifying => 0.85,
        Stage::Unpacking | Stage::Extracting => 0.85 + 0.15 * frac(p.done, p.total),
    };
    (((before as f64 + packages[p.index].approx_bytes as f64 * within) / total as f64) * 0.97) as f32
}

fn mb(bytes: u64) -> String {
    format!("{:.1} MB", bytes as f64 / 1_000_000.0)
}

/// Download speed over the last few seconds, for the speed and time-left line under the bar. The window feeds it the bytes
/// downloaded so far (all packages) each frame; it keeps samples from the last [`Rate::WINDOW_S`] seconds.
#[derive(Default)]
pub struct Rate {
    samples: std::collections::VecDeque<(f32, u64)>,
}

impl Rate {
    const WINDOW_S: f32 = 5.0;

    pub fn record(&mut self, seconds: f32, bytes: u64) {
        // A retry starts the count again.
        if self.samples.back().is_some_and(|&(_, b)| bytes < b) {
            self.samples.clear();
        }
        self.samples.push_back((seconds, bytes));
        while self.samples.front().is_some_and(|&(t, _)| seconds - t > Self::WINDOW_S) {
            self.samples.pop_front();
        }
    }

    /// Bytes per second, once there is at least a second of samples with bytes arriving.
    pub fn bytes_per_s(&self) -> Option<f64> {
        let (&(t0, b0), &(t1, b1)) = (self.samples.front()?, self.samples.back()?);
        (t1 - t0 >= 1.0 && b1 > b0).then(|| (b1 - b0) as f64 / f64::from(t1 - t0))
    }
}

/// Bytes downloaded so far over all packages (finished packages count as their size).
pub fn downloaded(p: &Progress, packages: &[nuget::Package]) -> u64 {
    let before: u64 = packages.iter().take(p.index).map(|k| k.approx_bytes).sum();
    before + if p.stage == Stage::Downloading { p.done } else { packages.get(p.index).map_or(0, |k| k.approx_bytes) }
}

/// "2.4 MB/s, about 40 s left" while downloading at a known speed, else `None`.
pub fn speed_line(p: &Progress, packages: &[nuget::Package], bytes_per_s: Option<f64>) -> Option<String> {
    let speed = bytes_per_s.filter(|v| *v > 0.0)?;
    if p.stage != Stage::Downloading {
        return None;
    }
    let total: u64 = packages.iter().map(|k| k.approx_bytes).sum();
    let left_s = (total.saturating_sub(downloaded(p, packages)) as f64 / speed).ceil();
    let left = if left_s < 60.0 {
        format!("about {} s left", (left_s / 5.0).ceil().max(1.0) as u64 * 5)
    } else {
        let min = (left_s / 60.0).round() as u64;
        format!("about {min} {} left", if min == 1 { "minute" } else { "minutes" })
    };
    Some(format!("{:.1} MB/s, {left}", speed / 1_000_000.0))
}

/// The line under the bar.
pub fn status_line(p: &Progress, packages: &[nuget::Package]) -> String {
    let Some(pk) = packages.get(p.index) else { return "Preparing lazer's files...".to_string() };
    let what = format!("{} {}", pk.id, pk.version);
    match p.stage {
        Stage::Downloading => match p.total {
            Some(t) => format!("Downloading {what}: {} of {}", mb(p.done), mb(t)),
            None => format!("Downloading {what}: {}", mb(p.done)),
        },
        Stage::Verifying => format!("Checking {what} against its published SHA-256"),
        Stage::Unpacking => format!("Unpacking {what}"),
        Stage::Extracting => "Preparing lazer's files...".to_string(),
    }
}

/// How many characters fit on one line of `font_px` pixels in a window `window_w` pixels wide: the line is
/// kept to 86% of the window, at a conservative average glyph advance of 0.6 em. (A fixed character count ran
/// off the window on a smaller or scaled-up display, where the pixels per character grow but the count did not.)
fn wrap_width_chars(window_w: f32, font_px: f32) -> usize {
    let char_px = font_px * 0.6;
    if window_w <= 0.0 || char_px <= 0.0 {
        return 10;
    }
    (((window_w * 0.86) / char_px).floor() as usize).max(10)
}

/// [`wrap`] at `width`, also breaking words longer than `width` (a download URL is one long word) into
/// `width`-sized pieces, so no line runs past the width it was wrapped for.
fn wrap_to(s: &str, width: usize) -> Vec<String> {
    let width = width.max(1);
    let mut expanded = String::new();
    for word in s.split_whitespace() {
        let mut rest = word;
        while rest.chars().count() > width {
            let cut: usize = rest.char_indices().nth(width).map_or(rest.len(), |(i, _)| i);
            if !expanded.is_empty() {
                expanded.push(' ');
            }
            expanded.push_str(&rest[..cut]);
            rest = &rest[cut..];
        }
        if !expanded.is_empty() {
            expanded.push(' ');
        }
        expanded.push_str(rest);
    }
    wrap(&expanded, width)
}

/// Breaks `s` into lines of at most `width` characters at spaces.
fn wrap(s: &str, width: usize) -> Vec<String> {
    let mut lines = Vec::new();
    let mut line = String::new();
    for word in s.split_whitespace() {
        if !line.is_empty() && line.chars().count() + 1 + word.chars().count() > width {
            lines.push(std::mem::take(&mut line));
        }
        if !line.is_empty() {
            line.push(' ');
        }
        line.push_str(word);
    }
    if !line.is_empty() {
        lines.push(line);
    }
    lines
}

/// The screen for `phase`, `seconds` after it opened, in a window of `size` pixels.
pub fn scene(phase: &Phase, packages: &[nuget::Package], size: (f32, f32), seconds: f32, bytes_per_s: Option<f64>) -> Scene {
    let mut sc = Scene::new();
    // Window pixels, not the playfield's space.
    sc.set_window_space(true);
    let (w, h) = size;
    let u = (h / 720.0).max(0.4);
    let cx = w / 2.0;
    sc.text([cx, h * 0.17], 64.0 * u, WHITE, Align::Center, "osu-rs");
    let (bar_w, bar_h, bar_y) = (w * 0.5, 10.0 * u, h * 0.52);
    match phase {
        Phase::Failed { error, advice } => {
            sc.text([cx, h * 0.33], 28.0 * u, RED, Align::Center, "lazer's resources could not be downloaded");
            let mut y = h * 0.43;
            // Wrapped to this window's width at this font size, not a fixed character count.
            let cols = wrap_width_chars(w, 17.0 * u);
            for l in wrap_to(error, cols) {
                sc.text([cx, y], 17.0 * u, WHITE, Align::Center, &l);
                y += 24.0 * u;
            }
            y += 10.0 * u;
            for l in wrap_to(advice, cols) {
                sc.text([cx, y], 17.0 * u, GREY, Align::Center, &l);
                y += 24.0 * u;
            }
            sc.text([cx, h * 0.80], 22.0 * u, PINK, Align::Center, "Press Enter or click to try again");
            sc.text([cx, h * 0.86], 16.0 * u, GREY, Align::Center, "Esc quits. Nothing was installed or changed.");
        }
        Phase::Working(_) | Phase::Done => {
            sc.text([cx, h * 0.33], 28.0 * u, WHITE, Align::Center, "Getting lazer's fonts, pictures and sounds");
            sc.text([cx, h * 0.40], 17.0 * u, GREY, Align::Center, "This happens once: about 120 MB from nuget.org, ppy's public package. osu!lazer itself is not needed.");
            sc.rect([cx - bar_w / 2.0, bar_y], [bar_w, bar_h], TRACK);
            let (frac, line) = match phase {
                Phase::Working(p) => (overall(p, packages), status_line(p, packages)),
                _ => (1.0, "Done".to_string()),
            };
            // No length known yet: a pink piece sweeps along the bar instead of a fill.
            let unknown = matches!(phase, Phase::Working(p) if p.stage == Stage::Downloading && p.total.is_none() && p.done == 0);
            if unknown {
                let seg = bar_w * 0.2;
                let x = (seconds * 0.8).fract() * (bar_w + seg) - seg;
                let (x0, x1) = (x.max(0.0), (x + seg).min(bar_w));
                if x1 > x0 {
                    sc.rect([cx - bar_w / 2.0 + x0, bar_y], [x1 - x0, bar_h], PINK);
                }
            } else {
                sc.rect([cx - bar_w / 2.0, bar_y], [bar_w * frac.clamp(0.0, 1.0), bar_h], PINK);
            }
            sc.text([cx, bar_y + 26.0 * u], 17.0 * u, WHITE, Align::Center, &line);
            if let Phase::Working(p) = phase
                && let Some(speed) = speed_line(p, packages, bytes_per_s)
            {
                sc.text([cx, bar_y + 52.0 * u], 15.0 * u, GREY, Align::Center, &speed);
            }
            sc.text([cx, h * 0.86], 15.0 * u, GREY, Align::Center, "Verified against the published SHA-256 before use. Nothing of ppy's is stored outside this PC's osu-rs folder.");
        }
    }
    sc
}

/// The folder and the server a download uses: `%LOCALAPPDATA%\osu-rs\lazer-resources` and nuget.org, unless
/// `OSU_RS_NUGET_URL` names another server (a mirror, or a dead address to see the offline screen).
pub fn target() -> Option<(PathBuf, String)> {
    let root = osu_skin::lazer_resources::default_resources_dir()?;
    let base = std::env::var("OSU_RS_NUGET_URL").ok().filter(|s| !s.is_empty()).unwrap_or_else(|| nuget::NUGET_BASE.to_string());
    Some((root, base))
}

/// Shows the first-launch screen and downloads the resources. `Ok(true)`: they are in the cache now. `Ok(false)`:
/// the player closed the window first. `reason` is why they are needed (printed to the console).
pub fn run(reason: &str, args: &Args) -> Result<bool, String> {
    let (root, base) = target().ok_or_else(|| format!("{reason}\nno local app-data folder is set, so there is nowhere to keep lazer's resources."))?;
    crate::errsay!("first launch: {reason}");
    crate::errsay!("first launch: downloading lazer's resources from {base} into {}", root.display());
    let packages = nuget::PACKAGES.to_vec();
    let dl: Arc<dyn Downloader + Send + Sync> = Arc::new(crate::net::Http::new());
    let mut app = Screen {
        window: None,
        renderer: None,
        job: Job::start(root.clone(), base.clone(), packages.clone(), Arc::clone(&dl)),
        root,
        base,
        packages,
        dl,
        backend: args.backend,
        opened: Instant::now(),
        rate: Rate::default(),
        frames: 0,
        shot: std::env::var_os("OSU_RS_FIRSTRUN_SHOT").map(PathBuf::from),
        shot_state: ShotState::Waiting,
        outcome: None,
        error: None,
    };
    let mut el = crate::event_loop::take()?;
    el.set_control_flow(ControlFlow::Wait);
    let ran = el.run_app_on_demand(&mut app).map_err(|e| e.to_string());
    crate::event_loop::give_back(el);
    ran?;
    if let Some(e) = app.error.take() {
        return Err(e);
    }
    Ok(app.outcome == Some(true))
}

#[derive(PartialEq)]
enum ShotState {
    Waiting,
    Requested,
    Taken,
}

struct Screen {
    window: Option<Arc<Window>>,
    renderer: Option<Renderer>,
    job: Job,
    root: PathBuf,
    base: String,
    packages: Vec<nuget::Package>,
    dl: Arc<dyn Downloader + Send + Sync>,
    backend: osu_render::BackendPreference,
    opened: Instant,
    rate: Rate,
    frames: u64,
    /// `OSU_RS_FIRSTRUN_SHOT`: save one frame of this screen as a PNG (a progress frame, or the error screen).
    shot: Option<PathBuf>,
    shot_state: ShotState,
    outcome: Option<bool>,
    error: Option<String>,
}

impl Screen {
    fn retry(&mut self) {
        self.job = Job::start(self.root.clone(), self.base.clone(), self.packages.clone(), Arc::clone(&self.dl));
    }

    fn draw(&mut self, el: &ActiveEventLoop) {
        let phase = self.job.phase();
        if phase == Phase::Done {
            self.outcome = Some(true);
            el.exit();
            return;
        }
        let Some(r) = self.renderer.as_mut() else { return };
        // The renderer's own size is the space the scene is drawn in.
        let (width, height) = r.size();
        if width == 0 || height == 0 {
            return;
        }
        let seconds = self.opened.elapsed().as_secs_f32();
        if let Phase::Working(p) = &phase {
            self.rate.record(seconds, downloaded(p, &self.packages));
        }
        let scene = scene(&phase, &self.packages, (width as f32, height as f32), seconds, self.rate.bytes_per_s());
        // A picture for the report: once the bar has moved (or the error shows), after a few frames.
        if let (Some(_), ShotState::Waiting) = (&self.shot, &self.shot_state) {
            let ready = match &phase {
                Phase::Working(p) => self.frames > 20 && overall(p, &self.packages) > 0.05,
                _ => self.frames > 20,
            };
            if ready && r.request_capture() {
                self.shot_state = ShotState::Requested;
            }
        }
        match r.render(&scene) {
            Ok(s) => crate::gpu_guard::frame_drawn(&s, r),
            Err(e) => crate::errsay!("first launch: cannot draw: {e}"),
        }
        self.frames += 1;
        if self.shot_state == ShotState::Requested
            && let Some(cap) = r.take_capture()
        {
            self.shot_state = ShotState::Taken;
            if let Some(path) = self.shot.clone() {
                let _ = std::thread::Builder::new().name("firstrun-shot".into()).spawn(move || match cap.finish().map_err(|e| e.to_string()).and_then(|img| img.save(&path).map_err(|e| e.to_string())) {
                    Ok(()) => crate::errsay!("first launch: screenshot saved to {}", path.display()),
                    Err(e) => crate::errsay!("first launch: screenshot failed: {e}"),
                });
            }
        }
    }
}

impl ApplicationHandler for Screen {
    fn resumed(&mut self, el: &ActiveEventLoop) {
        if self.window.is_some() {
            return;
        }
        let attrs = Window::default_attributes().with_title("osu-rs").with_window_icon(crate::icon::window_icon()).with_inner_size(PhysicalSize::new(1280, 720)).with_visible(false);
        let window = match el.create_window(attrs) {
            Ok(w) => Arc::new(w),
            Err(e) => {
                self.error = Some(format!("cannot create the window for the first-launch screen: {e}"));
                el.exit();
                return;
            }
        };
        let cfg = RenderConfig { backend: self.backend, present: PresentPreference::Vsync, background: [0.0, 0.0, 0.0, 1.0], ..Default::default() };
        match pollster::block_on(Renderer::new_for_window(window.clone(), cfg)) {
            Ok(r) => self.renderer = Some(r),
            Err(e) => {
                self.error = Some(crate::console::gpu_failure_text(&e));
                el.exit();
                return;
            }
        }
        // Shown once the first frame is on it (a new window is white until something is presented).
        if let Some(r) = self.renderer.as_mut() {
            // The marker goes only once a frame really presented.
            if let Ok(s) = r.render(&Scene::new()) {
                crate::gpu_guard::startup_frame(s.presented, r.adapter_name(), r.adapter_driver());
            }
        }
        window.set_visible(true);
        self.window = Some(window);
        el.set_control_flow(ControlFlow::WaitUntil(Instant::now() + Duration::from_millis(16)));
    }

    fn window_event(&mut self, el: &ActiveEventLoop, _id: WindowId, event: WindowEvent) {
        let failed = matches!(self.job.phase(), Phase::Failed { .. });
        match event {
            WindowEvent::CloseRequested => {
                self.outcome = Some(false);
                el.exit();
            }
            WindowEvent::Resized(s) => {
                if let Some(r) = self.renderer.as_mut()
                    && s.width > 0
                    && s.height > 0
                {
                    r.resize(s.width, s.height);
                }
            }
            WindowEvent::RedrawRequested => self.draw(el),
            WindowEvent::KeyboardInput { event, .. } if event.state == ElementState::Pressed => match event.logical_key {
                Key::Named(NamedKey::Escape) => {
                    self.outcome = Some(false);
                    el.exit();
                }
                Key::Named(NamedKey::Enter) if failed => self.retry(),
                _ => {}
            },
            WindowEvent::MouseInput { state: ElementState::Pressed, button: MouseButton::Left, .. } if failed => self.retry(),
            _ => {}
        }
    }

    fn about_to_wait(&mut self, el: &ActiveEventLoop) {
        if self.job.phase() == Phase::Done {
            self.outcome = Some(true);
            el.exit();
            return;
        }
        if let Some(w) = &self.window {
            w.request_redraw();
        }
        el.set_control_flow(ControlFlow::WaitUntil(Instant::now() + Duration::from_millis(16)));
    }
}

/// Says in words what is missing, for a run that has no window to show it in.
pub fn describe_missing(reason: &str) -> String {
    format!("{reason}\nlazer's fonts, pictures and sounds are needed. Start osu-rs once with a window (with an internet connection) to download them from nuget.org, or install osu!lazer.")
}


#[cfg(test)]
mod tests;
