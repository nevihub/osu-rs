//! Loads the pictures the menu asks for (see `osu_menu::Want`): the file is read here, decoded and cut to the slot's
//! shape on two worker threads, and uploaded into the slot by the window thread.

use osu_library::Library;
use osu_menu::{Menu, Want};
use osu_render::Renderer;
use std::sync::mpsc::{channel, Receiver, Sender};
use std::sync::{Arc, Mutex};

struct Job {
    want: Want,
    bytes: Vec<u8>,
}

struct Done {
    want: Want,
    pixels: Option<Vec<u8>>,
}

pub struct MenuImages {
    jobs: Option<Sender<Job>>,
    done: Receiver<Done>,
    /// Requests sent and not answered yet.
    pub pending: usize,
    /// The thumbnail and background slots are reserved on the renderer (once per renderer).
    pub slots_reserved: bool,
}

/// The thumbnail and background slots of the menu, reserved on `r`.
pub const THUMB_SLOTS: usize = 40;
pub const THUMB_SIZE: [u32; 2] = [192, 144];
pub const BACKGROUND_SIZE: [u32; 2] = [1280, 720];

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
    pub fn new() -> Self {
        let (jtx, jrx) = channel::<Job>();
        let (dtx, drx) = channel::<Done>();
        let jrx = Arc::new(Mutex::new(jrx));
        for _ in 0..2 {
            let (jrx, dtx) = (Arc::clone(&jrx), dtx.clone());
            std::thread::spawn(move || {
                loop {
                    let job = match jrx.lock() {
                        Ok(g) => g.recv(),
                        Err(_) => return,
                    };
                    let Ok(job) = job else { return };
                    let [w, h] = [job.want.slot.size[0] as u32, job.want.slot.size[1] as u32];
                    let pixels = prepare(&job.bytes, w, h);
                    if dtx.send(Done { want: job.want, pixels }).is_err() {
                        return;
                    }
                }
            });
        }
        MenuImages { jobs: Some(jtx), done: drx, pending: 0, slots_reserved: false }
    }

    /// Sends the menu's new requests to the workers and uploads what they finished. Call once per frame.
    pub fn pump(&mut self, menu: &mut Menu, lib: &Library, r: &mut Renderer) {
        for want in menu.take_image_wants() {
            match lib.read_file(want.set, &want.file) {
                Ok(bytes) => {
                    if let Some(tx) = &self.jobs
                        && tx.send(Job { want, bytes }).is_ok()
                    {
                        self.pending += 1;
                    }
                }
                Err(_) => menu.image_failed(want.key, want.ticket),
            }
        }
        while let Ok(d) = self.done.try_recv() {
            self.pending = self.pending.saturating_sub(1);
            match d.pixels {
                Some(px) => {
                    if menu.accept_image(d.want.key, d.want.ticket) {
                        let [w, h] = [d.want.slot.size[0] as u32, d.want.slot.size[1] as u32];
                        r.update_image(d.want.slot.id, &px, w, h);
                    }
                }
                None => menu.image_failed(d.want.key, d.want.ticket),
            }
        }
    }
}

impl Default for MenuImages {
    fn default() -> Self {
        Self::new()
    }
}

impl Drop for MenuImages {
    fn drop(&mut self) {
        // Closing the job channel ends the workers.
        self.jobs.take();
    }
}
