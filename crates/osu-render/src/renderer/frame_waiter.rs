//! Keep a live input clock running through a blocking DXGI / Vulkan image wait.
//! Only get_current_texture leaves the window thread. The caller never returns to winit
//! with an outstanding image, so resize, reconfiguration and presentation stay serial.

use super::{Frame, RenderError, Renderer, Target};
use std::sync::{Arc, mpsc::{sync_channel, Receiver, RecvTimeoutError, SyncSender}};
use std::thread::{Builder, JoinHandle};
use std::time::Instant;

type Surface = Arc<wgpu::Surface<'static>>;

struct Worker {
    request: SyncSender<Surface>,
    ready: Receiver<wgpu::CurrentSurfaceTexture>,
    thread: JoinHandle<()>,
}

impl Worker {
    fn start() -> Result<Self, RenderError> {
        let (request, incoming) = sync_channel::<Surface>(1);
        let (send, ready) = sync_channel(1);
        let thread = Builder::new().name("gameplay image wait".into()).spawn(move || {
            while let Ok(surface) = incoming.recv() {
                if send.send(surface.get_current_texture()).is_err() {
                    break;
                }
            }
        }).map_err(|e| RenderError::Surface(format!("cannot start image wait: {e}")))?;
        Ok(Self { request, ready, thread })
    }
}

/// A single play's reusable waiter. No thread is started for offscreen or synchronous draws.
#[derive(Default)]
pub struct FrameWaiter(Option<Worker>);

impl Drop for FrameWaiter {
    fn drop(&mut self) {
        if let Some(worker) = self.0.take() {
            drop(worker.request);
            let _ = worker.thread.join();
        }
    }
}

fn receive<T>(ready: &Receiver<T>, mut deadline: Option<Instant>, mut tick: impl FnMut() -> Option<Instant>) -> Result<T, RenderError> {
    while let Some(at) = deadline {
        match ready.recv_timeout(at.saturating_duration_since(Instant::now())) {
            Ok(image) => return Ok(image),
            Err(RecvTimeoutError::Timeout) => deadline = tick(),
            Err(RecvTimeoutError::Disconnected) => break,
        }
    }
    ready.recv().map_err(|_| RenderError::Surface("image wait stopped before delivering a frame".into()))
}

impl FrameWaiter {
    /// Like [`Renderer::acquire`], with a gameplay update at each deadline until the
    /// image arrives. The callback may read the renderer's layout but must not change
    /// renderer, window or surface. Returning None stops updates and still takes the image.
    pub fn acquire<T>(&mut self, state: &mut T, renderer: fn(&T) -> &Renderer, deadline: Instant,
                      mut tick: impl FnMut(&mut T) -> Option<Instant>) -> Result<Frame, RenderError> {
        let start = Instant::now();
        let r = renderer(state);
        if !matches!(r.backend(), wgpu::Backend::Dx12 | wgpu::Backend::Vulkan) {
            return r.acquire();
        }
        if let Some(frame) = r.prepare_acquire(start)? {
            return Ok(frame);
        }
        let Target::Window { surface, .. } = &r.target else { unreachable!("offscreen frame already acquired") };
        let worker = match self.0.as_ref() {
            Some(worker) => worker,
            None => self.0.insert(Worker::start()?),
        };
        worker.request.send(Arc::clone(surface)).map_err(|_| RenderError::Surface("image wait stopped".into()))?;
        let texture = receive(&worker.ready, Some(deadline), || tick(state))?;
        renderer(state).complete_acquire(start, Some(texture))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_blocking_image_keeps_the_update_clock_running_without_dropping_the_image() {
        let (send, ready) = sync_channel(1);
        let mut calls = 0;
        let image = receive(&ready, Some(Instant::now()), || {
            calls += 1;
            if calls == 4 {
                send.send(42).unwrap();
                return None;
            }
            Some(Instant::now())
        }).unwrap();
        assert_eq!((calls, image), (4, 42));
        send.send(43).unwrap();
        assert_eq!(receive(&ready, Some(Instant::now()), || panic!("already ready")).unwrap(), 43);
        drop(send);
        assert!(receive(&ready, Some(Instant::now()), || panic!("disconnected")).is_err());
    }
}
