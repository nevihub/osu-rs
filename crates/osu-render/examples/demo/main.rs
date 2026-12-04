//! `cargo run -p osu-render --example demo` opens a window with an animated scene.
//! `... --example demo -- --png out.png [--time 2.5] [--size 1280x720]` renders one frame offscreen.
//! Other options: `--present immediate|mailbox|vsync|lowest`, `--exit-after <seconds>`, `--latency <frames>` (swap chain
//! frame latency; with `--exit-after` the frame time statistics are printed on exit), `--split` (acquire the frame
//! before building the scene, as the app should: `Renderer::acquire` then `render_to`).

mod scene;

use osu_render::{PresentPreference, RenderConfig, Renderer, Scene};
use scene::{demo_scene, DemoPaths};
use std::sync::Arc;
use std::time::Instant;
use winit::application::ApplicationHandler;
use winit::dpi::PhysicalSize;
use winit::event::WindowEvent;
use winit::event_loop::{ActiveEventLoop, ControlFlow, EventLoop};
use winit::window::{Window, WindowId};

struct Args {
    png: Option<String>,
    time: f32,
    size: (u32, u32),
    present: PresentPreference,
    exit_after: Option<f32>,
    latency: u32,
    split: bool,
}

fn parse_args() -> Args {
    let mut a = Args { png: None, time: 1.3, size: (1280, 960), present: PresentPreference::LowestLatency, exit_after: None, latency: RenderConfig::default().frame_latency, split: false };
    let mut it = std::env::args().skip(1);
    while let Some(arg) = it.next() {
        match arg.as_str() {
            "--png" => a.png = it.next(),
            "--time" => a.time = it.next().and_then(|s| s.parse().ok()).expect("--time <seconds>"),
            "--size" => {
                let s = it.next().expect("--size WxH");
                let (w, h) = s.split_once('x').expect("--size WxH");
                a.size = (w.parse().expect("width"), h.parse().expect("height"));
            }
            "--present" => {
                a.present = match it.next().expect("--present <mode>").as_str() {
                    "immediate" => PresentPreference::Immediate,
                    "mailbox" => PresentPreference::Mailbox,
                    "vsync" => PresentPreference::Vsync,
                    _ => PresentPreference::LowestLatency,
                }
            }
            "--latency" => a.latency = it.next().and_then(|s| s.parse().ok()).expect("--latency <frames>"),
            "--split" => a.split = true,
            "--exit-after" => a.exit_after = it.next().and_then(|s| s.parse().ok()),
            other => panic!("unknown argument {other}"),
        }
    }
    a
}

fn main() {
    let args = parse_args();
    if let Some(path) = &args.png {
        let mut r = pollster::block_on(Renderer::new_offscreen(args.size.0, args.size.1, RenderConfig::default()))
            .expect("offscreen renderer");
        let mut scene = Scene::new();
        let paths = DemoPaths::new();
        let hud = vec![format!("adapter: {}", r.adapter_name()), "offscreen frame".to_string()];
        demo_scene(&mut scene, &paths, args.time, false, [330.0, 250.0], &hud);
        let stats = r.render(&scene).expect("render");
        let img = r.read_pixels().expect("read pixels");
        img.save(path).expect("save png");
        println!("{path}: {} draw calls, {} instances, cpu {:?}", stats.draw_calls, stats.instances, stats.cpu_time);
        return;
    }
    let event_loop = EventLoop::new().expect("event loop");
    event_loop.set_control_flow(ControlFlow::Poll);
    let mut app = App {
        args,
        window: None,
        renderer: None,
        scene: Scene::new(),
        paths: DemoPaths::new(),
        start: Instant::now(),
        last_frame: Instant::now(),
        mouse: [256.0, 192.0],
        ema_cpu_ms: 0.0,
        ema_frame_ms: 0.0,
        cached: false,
        last_stats: Default::default(),
        frame_ms: Vec::new(),
        cpu_ms: Vec::new(),
    };
    event_loop.run_app(&mut app).expect("run");
}

struct App {
    args: Args,
    window: Option<Arc<Window>>,
    renderer: Option<Renderer>,
    scene: Scene,
    paths: DemoPaths,
    start: Instant,
    last_frame: Instant,
    mouse: [f32; 2],
    ema_cpu_ms: f32,
    ema_frame_ms: f32,
    cached: bool,
    last_stats: osu_render::FrameStats,
    frame_ms: Vec<f32>,
    cpu_ms: Vec<f32>,
}

impl ApplicationHandler for App {
    fn resumed(&mut self, el: &ActiveEventLoop) {
        if self.window.is_some() {
            return;
        }
        let window = Arc::new(
            el.create_window(Window::default_attributes().with_title("osu-render demo").with_inner_size(PhysicalSize::new(1280, 960)))
                .expect("window"),
        );
        let cfg = RenderConfig { present: self.args.present, frame_latency: self.args.latency, ..Default::default() };
        let t = Instant::now();
        let r = pollster::block_on(Renderer::new_for_window(window.clone(), cfg)).expect("renderer");
        println!("adapter: {} ({:?}), present mode: {:?}, renderer creation {:?}, pid {}", r.adapter_name(), r.backend(), r.present_mode(), t.elapsed(), std::process::id());
        self.renderer = Some(r);
        self.window = Some(window);
        self.start = Instant::now();
    }

    fn window_event(&mut self, el: &ActiveEventLoop, _id: WindowId, event: WindowEvent) {
        let Some(r) = self.renderer.as_mut() else { return };
        match event {
            WindowEvent::CloseRequested => el.exit(),
            WindowEvent::Resized(s) => r.resize(s.width, s.height),
            WindowEvent::CursorMoved { position, .. } => {
                self.mouse = r.screen_to_playfield([position.x as f32, position.y as f32]);
            }
            WindowEvent::RedrawRequested => {
                // Split: the swap chain's wait happens here, before the clock is read and the scene built.
                let frame = if self.args.split { r.acquire().ok() } else { None };
                let now = Instant::now();
                let dt = now.duration_since(self.last_frame).as_secs_f32() * 1000.0;
                self.last_frame = now;
                if self.start.elapsed().as_secs_f32() > 1.0 {
                    self.frame_ms.push(dt);
                    self.cpu_ms.push(self.last_stats.cpu_time.as_secs_f32() * 1000.0);
                }
                self.ema_frame_ms += (dt - self.ema_frame_ms) * 0.05;
                self.ema_cpu_ms += (self.last_stats.cpu_time.as_secs_f32() * 1000.0 - self.ema_cpu_ms) * 0.05;
                let hud = vec![
                    format!("frame {:.2} ms ({:.0} fps)", self.ema_frame_ms, 1000.0 / self.ema_frame_ms.max(0.001)),
                    format!("cpu render() {:.3} ms", self.ema_cpu_ms),
                    format!("{} draw calls, {} instances", self.last_stats.draw_calls, self.last_stats.instances),
                    format!("present {:?}", r.present_mode()),
                ];
                let t = self.start.elapsed().as_secs_f32();
                if let Some(limit) = self.args.exit_after
                    && t > limit
                {
                    print_stats(&mut self.frame_ms, "frame interval", self.args.latency);
                    print_stats(&mut self.cpu_ms, "render() cpu", self.args.latency);
                    el.exit();
                    return;
                }
                demo_scene(&mut self.scene, &self.paths, t, self.cached, self.mouse, &hud);
                self.cached = true; // after the first frame sliders are drawn by id only
                let drawn = match frame {
                    Some(f) => r.render_to(f, &self.scene),
                    None => r.render(&self.scene),
                };
                match drawn {
                    Ok(stats) => self.last_stats = stats,
                    Err(e) => {
                        eprintln!("render error: {e}");
                        el.exit();
                    }
                }
            }
            _ => {}
        }
    }

    fn about_to_wait(&mut self, _el: &ActiveEventLoop) {
        if let Some(w) = &self.window {
            w.request_redraw();
        }
    }
}

fn print_stats(v: &mut [f32], what: &str, latency: u32) {
    if v.is_empty() {
        return;
    }
    let mean = v.iter().sum::<f32>() / v.len() as f32;
    let (n2, n20) = (v.iter().filter(|&&d| d > mean * 2.0).count(), v.iter().filter(|&&d| d > 20.0).count());
    v.sort_by(|a, b| a.partial_cmp(b).unwrap());
    let q = |f: f32| v[((v.len() - 1) as f32 * f) as usize];
    println!(
        "latency {latency} {what}: {} frames, mean {mean:.3} ms, p50 {:.3}, p99 {:.3}, p99.9 {:.3}, max {:.3} ms; over 2x mean {n2}, over 20 ms {n20}",
        v.len(), q(0.5), q(0.99), q(0.999), v[v.len() - 1]
    );
}
