//! Loads the pictures the menu asks for (see `osu_menu::Want`): the file is read, decoded and cut to the slot's
//! shape on two worker threads (the window thread never touches the disk for these), and uploaded into the slot by the window thread.

use osu_library::Library;
use osu_menu::{ImageKind, Menu, Want};
use osu_render::Renderer;
use std::collections::VecDeque;
use std::sync::mpsc::{channel, Receiver};
use std::sync::{Arc, Condvar, Mutex};

struct Done {
    want: Want,
    pixels: Option<Vec<u8>>,
}

/// Requests nobody has started on. The workers take the newest first (the picture the player is looking at now);
/// a new request for a slot, or a new background request, removes the older one it makes pointless.
#[derive(Default)]
struct Queue {
    wants: VecDeque<Want>,
    closed: bool,
}

pub struct MenuImages {
    queue: Arc<(Mutex<Queue>, Condvar)>,
    done: Receiver<Done>,
    /// Requests sent and not answered yet.
    pub pending: usize,
    /// Requests dropped before a worker began on them, because a later request took their slot.
    pub dropped_stale: usize,
    /// The thumbnail and background slots are reserved on the renderer (once per renderer).
    pub slots_reserved: bool,
}

/// The thumbnail and background slots of the menu, reserved on `r`.
pub const THUMB_SLOTS: usize = 40;
pub const THUMB_SIZE: [u32; 2] = [192, 144];
pub const BACKGROUND_SIZE: [u32; 2] = [1280, 720];
/// Upload budget of one frame, see [`MenuImages::pump`].
const UPLOAD_BYTES_PER_FRAME: usize = 4 << 20;

/// Reserves the slots and gives them to the menu.
pub fn reserve_slots(r: &mut Renderer, menu: &mut Menu) {
    let img = |r: &mut Renderer, [w, h]: [u32; 2]| r.reserve_image(w, h).map(|id| osu_menu::Img { id, size: [w as f32, h as f32] });
    let thumbs: Vec<_> = (0..THUMB_SLOTS).filter_map(|_| img(r, THUMB_SIZE)).collect();
    let bgs: Vec<_> = (0..2).filter_map(|_| img(r, BACKGROUND_SIZE)).collect();
    menu.set_thumb_slots(thumbs);
    menu.set_background_slots(bgs);
}

pub fn prepare(bytes: &[u8], w: u32, h: u32) -> Option<Vec<u8>> {
    let img = image::load_from_memory(bytes).ok()?;
    Some(img.resize_to_fill(w, h, image::imageops::FilterType::Triangle).to_rgba8().into_raw())
}

impl MenuImages {
    /// Starts the two worker threads; they read the files from `lib` themselves, so the window thread never waits on
    /// the disk.
    pub fn new(lib: Arc<Library>) -> Self {
        let queue: Arc<(Mutex<Queue>, Condvar)> = Arc::default();
        let (dtx, drx) = channel::<Done>();
        for _ in 0..2 {
            let (queue, dtx, lib) = (Arc::clone(&queue), dtx.clone(), Arc::clone(&lib));
            std::thread::spawn(move || {
                loop {
                    let want = {
                        let (lock, cv) = &*queue;
                        let Ok(mut q) = lock.lock() else { return };
                        loop {
                            if let Some(w) = q.wants.pop_back() {
                                break w;
                            }
                            if q.closed {
                                return;
                            }
                            q = match cv.wait(q) {
                                Ok(q) => q,
                                Err(_) => return,
                            };
                        }
                    };
                    let [w, h] = [want.slot.size[0] as u32, want.slot.size[1] as u32];
                    let pixels = lib.read_file(want.set, &want.file).ok().and_then(|bytes| prepare(&bytes, w, h));
                    if dtx.send(Done { want, pixels }).is_err() {
                        return;
                    }
                }
            });
        }
        MenuImages { queue, done: drx, pending: 0, dropped_stale: 0, slots_reserved: false }
    }

    /// Queues the menu's new requests for the workers and uploads what they finished. Call once per frame.
    pub fn pump(&mut self, menu: &mut Menu, r: &mut Renderer) {
        let wants = menu.take_image_wants();
        if !wants.is_empty() {
            let (lock, cv) = &*self.queue;
            if let Ok(mut q) = lock.lock() {
                for want in wants {
                    let before = q.wants.len();
                    q.wants.retain(|old| old.slot.id != want.slot.id && !(old.key.kind == ImageKind::Background && want.key.kind == ImageKind::Background));
                    let dropped = before - q.wants.len();
                    self.dropped_stale += dropped;
                    self.pending = self.pending.saturating_sub(dropped);
                    q.wants.push_back(want);
                    self.pending += 1;
                }
                cv.notify_all();
            }
        }
        // At most this many bytes go to the GPU in one frame (a 1280x720 background is 3.7 MB; thumbnails 0.1 MB); the
        // rest wait in the channel for the next frame. The first one always goes, whatever its size.
        let mut budget = UPLOAD_BYTES_PER_FRAME;
        while budget > 0 && let Ok(d) = self.done.try_recv() {
            self.pending = self.pending.saturating_sub(1);
            match d.pixels {
                Some(px) => {
                    if menu.accept_image(d.want.key, d.want.ticket) {
                        let [w, h] = [d.want.slot.size[0] as u32, d.want.slot.size[1] as u32];
                        r.update_image(d.want.slot.id, &px, w, h);
                        budget = budget.saturating_sub(px.len());
                    }
                }
                None => menu.image_failed(d.want.key, d.want.ticket),
            }
        }
    }

    /// Like [`pump`](Self::pump), for a [`crate::render_thread::RenderHost`]: only touches the render thread when a
    /// finished image is ready to upload.
    pub fn pump_host(&mut self, menu: &mut Menu, host: &mut crate::render_thread::RenderHost) {
        let wants = menu.take_image_wants();
        if !wants.is_empty() {
            let (lock, cv) = &*self.queue;
            if let Ok(mut q) = lock.lock() {
                for want in wants {
                    let before = q.wants.len();
                    q.wants.retain(|old| old.slot.id != want.slot.id && !(old.key.kind == ImageKind::Background && want.key.kind == ImageKind::Background));
                    let dropped = before - q.wants.len();
                    self.dropped_stale += dropped;
                    self.pending = self.pending.saturating_sub(dropped);
                    q.wants.push_back(want);
                    self.pending += 1;
                }
                cv.notify_all();
            }
        }
        let mut budget = UPLOAD_BYTES_PER_FRAME;
        while budget > 0 && let Ok(d) = self.done.try_recv() {
            self.pending = self.pending.saturating_sub(1);
            match d.pixels {
                Some(px) => {
                    if menu.accept_image(d.want.key, d.want.ticket) {
                        let [w, h] = [d.want.slot.size[0] as u32, d.want.slot.size[1] as u32];
                        host.with_renderer(|r| r.update_image(d.want.slot.id, &px, w, h));
                        budget = budget.saturating_sub(px.len());
                    }
                }
                None => menu.image_failed(d.want.key, d.want.ticket),
            }
        }
    }
}

impl Drop for MenuImages {
    fn drop(&mut self) {
        // Closing the queue ends the workers.
        let (lock, cv) = &*self.queue;
        if let Ok(mut q) = lock.lock() {
            q.closed = true;
            q.wants.clear();
        }
        cv.notify_all();
    }
}
