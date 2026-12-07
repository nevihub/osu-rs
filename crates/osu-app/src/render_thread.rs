//! Optional render thread: runs GPU acquire, instance build/upload, pass encoding, submit and present on a
//! dedicated thread while the main thread updates the game and composes the next frame.
//!
//! Off by default (`RenderHost::Direct`): zero extra copies, locks, or allocations.
//! On (`RenderHost::Threaded`): double-buffered `Scene` handover (two `Scene`s swapped in place, zero per-frame
//! allocations in steady state, at most one frame in flight on the render thread beyond the one being built).

use osu_render::{Capture, FrameStats, RenderError, Renderer, Scene};
use std::sync::{Arc, Condvar, Mutex};
use std::thread::JoinHandle;

/// Result of one frame rendered on the render thread, returned to the main thread on the next handover.
pub struct FrameOutcome {
    pub stats: Result<FrameStats, RenderError>,
    pub presented_qpc: i64,
    pub pending_stamp: Option<i64>,
    pub capture: Option<Capture>,
    pub capture_unsupported: bool,
}

/// Owns the [`Renderer`] either directly on the main thread (default, off path) or on a dedicated render thread.
pub enum RenderHost {
    Direct(Box<Renderer>),
    Threaded(ThreadedRenderer),
}

impl RenderHost {
    /// Wraps `r` in a [`RenderHost`]. With `threaded == false`, no thread is spawned and all calls go straight to `r`.
    pub fn new(r: Renderer, threaded: bool) -> Self {
        if threaded {
            RenderHost::Threaded(ThreadedRenderer::new(r))
        } else {
            RenderHost::Direct(Box::new(r))
        }
    }

    pub fn is_threaded(&self) -> bool {
        matches!(self, RenderHost::Threaded(_))
    }

    /// The size the screens lay out for (the screen scaling's rectangle, else the window).
    pub fn size(&self) -> (u32, u32) {
        match self {
            RenderHost::Direct(r) => r.size(),
            RenderHost::Threaded(t) => t.size(),
        }
    }

    /// The window's (surface's) size in pixels.
    pub fn window_size(&self) -> (u32, u32) {
        match self {
            RenderHost::Direct(r) => r.surface_size(),
            RenderHost::Threaded(t) => t.surface_size(),
        }
    }

    pub fn playfield_to_screen(&self, p: [f32; 2]) -> [f32; 2] {
        match self {
            RenderHost::Direct(r) => r.playfield_to_screen(p),
            RenderHost::Threaded(t) => osu_render::current_layout(t.surface_size()).to_screen(p),
        }
    }

    pub fn screen_to_playfield(&self, p: [f32; 2]) -> [f32; 2] {
        match self {
            RenderHost::Direct(r) => r.screen_to_playfield(p),
            RenderHost::Threaded(t) => osu_render::current_layout(t.surface_size()).to_playfield(p),
        }
    }

    pub fn resize(&mut self, width: u32, height: u32) {
        match self {
            RenderHost::Direct(r) => r.resize(width, height),
            RenderHost::Threaded(t) => t.resize(width, height),
        }
    }

    pub fn set_gpu_timing(&mut self, on: bool) -> bool {
        self.with_renderer(|r| r.set_gpu_timing(on))
    }

    /// Runs `f` with exclusive access to the underlying [`Renderer`].
    ///
    /// On the direct path this is an inline call. On the threaded path it waits for any in-flight frame to finish,
    /// temporarily borrows the [`Renderer`] onto the calling thread, runs `f`, and hands it back. Never called on
    /// steady-state gameplay frames.
    pub fn with_renderer<R>(&mut self, f: impl FnOnce(&mut Renderer) -> R) -> R {
        match self {
            RenderHost::Direct(r) => f(r),
            RenderHost::Threaded(t) => t.with_renderer(f),
        }
    }
}

struct FrameJob {
    scene: Scene,
    pending_stamp: Option<i64>,
    capture: bool,
}

struct Shared {
    /// A finished frame waiting for the render thread to pick up.
    pending: Option<FrameJob>,
    /// The spare `Scene` returned by the render thread once it finished rendering.
    /// `None` only while the render thread is actively executing a frame.
    spare: Option<Scene>,
    /// Coalesced resize request applied by the render thread before the next `acquire()`.
    pending_resize: Option<(u32, u32)>,
    /// Outcome of the most recently completed frame on the render thread.
    outcome: Option<FrameOutcome>,
    /// Main thread wants exclusive `&mut Renderer` via [`ThreadedRenderer::with_renderer`].
    pause_requested: bool,
    /// Holds `Renderer` while main thread is inside `with_renderer`.
    borrowed_renderer: Option<Renderer>,
    /// Shutdown signal sent on `Drop`.
    shutdown: bool,
}

/// Dedicated render thread with a double-buffered `Scene` handover.
pub struct ThreadedRenderer {
    shared: Arc<(Mutex<Shared>, Condvar, Condvar)>,
    handle: Option<JoinHandle<()>>,
    /// Cached window size so `size()`, `playfield_to_screen` and `screen_to_playfield` never lock.
    size: (u32, u32),
}

impl ThreadedRenderer {
    pub fn new(r: Renderer) -> Self {
        let size = r.surface_size();
        let shared = Arc::new((
            Mutex::new(Shared {
                pending: None,
                spare: Some(Scene::new()),
                pending_resize: None,
                outcome: None,
                pause_requested: false,
                borrowed_renderer: None,
                shutdown: false,
            }),
            Condvar::new(),
            Condvar::new(),
        ));
        let worker_shared = Arc::clone(&shared);
        let handle = std::thread::Builder::new()
            .name("osu-rs render".into())
            .spawn(move || worker_loop(r, worker_shared))
            .expect("spawn render thread");
        Self { shared, handle: Some(handle), size }
    }

    pub fn size(&self) -> (u32, u32) {
        osu_render::view_size(self.size)
    }

    pub fn surface_size(&self) -> (u32, u32) {
        self.size
    }

    /// Queues a coalesced resize for the render thread and updates the cached size immediately.
    pub fn resize(&mut self, width: u32, height: u32) {
        let (w, h) = (width.max(1), height.max(1));
        self.size = (w, h);
        let (lock, cvar_worker, _) = &*self.shared;
        let mut s = lock.lock().unwrap_or_else(|e| e.into_inner());
        s.pending_resize = Some((w, h));
        cvar_worker.notify_one();
    }

    /// Hands the finished `scene` to the render thread and swaps it with the spare `Scene` buffer.
    ///
    /// Waits only if the render thread is still rendering the previous frame (guaranteeing at most one frame in
    /// flight). Returns the [`FrameOutcome`] of the previously completed frame, if any. Zero heap allocations.
    pub fn submit(&mut self, scene: &mut Scene, pending_stamp: Option<i64>, capture: bool) -> Option<FrameOutcome> {
        let (lock, cvar_worker, cvar_main) = &*self.shared;
        let mut s = lock.lock().unwrap_or_else(|e| e.into_inner());
        while s.spare.is_none() && !s.shutdown {
            s = cvar_main.wait(s).unwrap_or_else(|e| e.into_inner());
        }
        let Some(spare) = s.spare.take() else {
            return s.outcome.take();
        };
        let finished = std::mem::replace(scene, spare);
        s.pending = Some(FrameJob { scene: finished, pending_stamp, capture });
        let outcome = s.outcome.take();
        cvar_worker.notify_one();
        outcome
    }

    /// Waits for any in-flight frame to finish, borrows the [`Renderer`] onto the calling thread, runs `f`, and
    /// hands the [`Renderer`] back to the render thread.
    pub fn with_renderer<R>(&mut self, f: impl FnOnce(&mut Renderer) -> R) -> R {
        let (lock, cvar_worker, cvar_main) = &*self.shared;
        let mut ren = {
            let mut s = lock.lock().unwrap_or_else(|e| e.into_inner());
            // Let any queued or in-flight frame finish before mutating GPU resources (skins, meshes, clear color).
            while (s.pending.is_some() || s.spare.is_none()) && !s.shutdown {
                s = cvar_main.wait(s).unwrap_or_else(|e| e.into_inner());
            }
            s.pause_requested = true;
            cvar_worker.notify_one();
            while s.borrowed_renderer.is_none() && !s.shutdown {
                s = cvar_main.wait(s).unwrap_or_else(|e| e.into_inner());
            }
            s.borrowed_renderer.take().expect("render thread handed back renderer")
        };

        // Guard ensures the worker does not hang if `f` panics.
        struct PanicGuard<'a> {
            shared: &'a (Mutex<Shared>, Condvar, Condvar),
            armed: bool,
        }
        impl Drop for PanicGuard<'_> {
            fn drop(&mut self) {
                if self.armed {
                    let (lock, cvar_worker, _) = self.shared;
                    let mut s = lock.lock().unwrap_or_else(|e| e.into_inner());
                    s.shutdown = true;
                    s.pause_requested = false;
                    cvar_worker.notify_one();
                }
            }
        }
        let mut guard = PanicGuard { shared: &self.shared, armed: true };
        let result = f(&mut ren);
        guard.armed = false;

        self.size = ren.surface_size();
        {
            let mut s = lock.lock().unwrap_or_else(|e| e.into_inner());
            s.borrowed_renderer = Some(ren);
            s.pause_requested = false;
            cvar_worker.notify_one();
        }
        result
    }
}

impl Drop for ThreadedRenderer {
    fn drop(&mut self) {
        let (lock, cvar_worker, _) = &*self.shared;
        {
            let mut s = lock.lock().unwrap_or_else(|e| e.into_inner());
            s.shutdown = true;
            // Drop any unstarted pending job so shutdown does not wait for an extra frame.
            s.pending = None;
            cvar_worker.notify_one();
        }
        if let Some(h) = self.handle.take() {
            let _ = h.join();
        }
        // Flush any screenshot capture left in the final outcome.
        let cap = lock.lock().unwrap_or_else(|e| e.into_inner()).outcome.take().and_then(|o| o.capture);
        if let Some(cap) = cap {
            crate::screenshot::spawn_save(cap);
        }
    }
}

fn worker_loop(r: Renderer, shared: Arc<(Mutex<Shared>, Condvar, Condvar)>) {
    let _ = crate::qos::join_games_class();
    let (lock, cvar_worker, cvar_main) = &*shared;
    let mut ren = Some(r);
    loop {
        let (job, resize) = {
            let mut s = lock.lock().unwrap_or_else(|e| e.into_inner());
            loop {
                if s.shutdown {
                    return;
                }
                if s.pause_requested {
                    if let Some((w, h)) = s.pending_resize.take()
                        && let Some(r) = ren.as_mut()
                    {
                        r.resize(w, h);
                    }
                    s.borrowed_renderer = ren.take();
                    cvar_main.notify_one();
                    while s.pause_requested && !s.shutdown {
                        s = cvar_worker.wait(s).unwrap_or_else(|e| e.into_inner());
                    }
                    if s.shutdown {
                        return;
                    }
                    ren = s.borrowed_renderer.take();
                    continue;
                }
                if let Some(job) = s.pending.take() {
                    let resize = s.pending_resize.take();
                    break (job, resize);
                }
                if let Some((w, h)) = s.pending_resize.take() {
                    if let Some(r) = ren.as_mut() {
                        r.resize(w, h);
                    }
                    continue;
                }
                s = cvar_worker.wait(s).unwrap_or_else(|e| e.into_inner());
            }
        };

        let r = ren.as_mut().expect("renderer owned by render thread");
        if let Some((w, h)) = resize {
            r.resize(w, h);
        }
        let outcome = execute_frame(r, &job);

        {
            let mut s = lock.lock().unwrap_or_else(|e| e.into_inner());
            s.spare = Some(job.scene);
            if let Some(prev) = s.outcome.take() {
                if let Some(cap) = prev.capture {
                    crate::screenshot::spawn_save(cap);
                }
                let merged = if prev.stats.is_err() && outcome.stats.is_ok() {
                    FrameOutcome { stats: prev.stats, ..outcome }
                } else {
                    outcome
                };
                s.outcome = Some(merged);
            } else {
                s.outcome = Some(outcome);
            }
            cvar_main.notify_one();
        }
    }
}

fn execute_frame(r: &mut Renderer, job: &FrameJob) -> FrameOutcome {
    let frame = match r.acquire() {
        Ok(f) => f,
        Err(e) => {
            return FrameOutcome {
                stats: Err(e),
                presented_qpc: crate::rawinput::qpc_now(),
                pending_stamp: job.pending_stamp,
                capture: None,
                capture_unsupported: false,
            };
        }
    };
    if !frame.is_drawable() {
        return FrameOutcome {
            stats: Ok(FrameStats { acquire_time: frame.acquire_time(), ..Default::default() }),
            presented_qpc: crate::rawinput::qpc_now(),
            pending_stamp: job.pending_stamp,
            capture: None,
            capture_unsupported: false,
        };
    }
    let capture_unsupported = job.capture && !r.request_capture();
    let stats = r.render_to(frame, &job.scene);
    let capture = r.take_capture();
    let presented_qpc = crate::rawinput::qpc_now();
    FrameOutcome { stats, presented_qpc, pending_stamp: job.pending_stamp, capture, capture_unsupported }
}

#[cfg(test)]
mod tests {
    use super::*;
    use osu_render::RenderConfig;

    #[test]
    fn threaded_renderer_submits_resizes_captures_and_shuts_down() {
        let Ok(r) = pollster::block_on(Renderer::new_offscreen(64, 64, RenderConfig::default())) else {
            return;
        };
        let mut host = RenderHost::new(r, true);
        assert!(host.is_threaded());
        assert_eq!(host.size(), (64, 64));

        let mut scene = Scene::new();
        scene.set_window_space(true);
        scene.rect([0.0, 0.0], [32.0, 32.0], [1.0, 0.0, 0.0, 1.0]);

        if let RenderHost::Threaded(t) = &mut host {
            // First submit returns immediately (no prior outcome yet).
            assert!(t.submit(&mut scene, Some(42), false).is_none());
            // Resize coalesces and updates cached size immediately.
            t.resize(96, 48);
            assert_eq!(t.size(), (96, 48));
            // Second submit returns the first frame's outcome and requests a capture on frame 2.
            scene.clear();
            scene.set_window_space(true);
            scene.rect([0.0, 0.0], [96.0, 48.0], [0.0, 1.0, 0.0, 1.0]);
            let out1 = t.submit(&mut scene, Some(99), true).expect("first frame outcome");
            assert!(out1.stats.is_ok());
            assert_eq!(out1.pending_stamp, Some(42));
            assert!(out1.capture.is_none());

            // Third submit collects frame 2's capture.
            scene.clear();
            let out2 = t.submit(&mut scene, None, false).expect("second frame outcome");
            assert!(out2.stats.is_ok());
            assert_eq!(out2.pending_stamp, Some(99));
            let cap = out2.capture.expect("capture produced on render thread");
            assert_eq!(cap.size(), (96, 48));
            let img = cap.finish().expect("capture finish");
            assert_eq!(img.dimensions(), (96, 48));
        }

        // with_renderer drains the in-flight frame and sees the resized dimensions.
        let actual_size = host.with_renderer(|r| r.size());
        assert_eq!(actual_size, (96, 48));
        drop(host);
    }
}
