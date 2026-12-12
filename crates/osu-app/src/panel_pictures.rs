//! The pictures behind song select's panels (`PanelSetBackground`'s `PanelBeatmapBackground`): read and decoded on a worker
//! thread, cut down to the centre band a panel can show, and kept in a capped cache of large textures (framework:
//! `LargeTextureStore`, whose textures leave memory when their last user drops them — our `Texture` leases do the same).
//!
//! lazer: osu.Game/Screens/Select/PanelSetBackground.cs `PanelBeatmapBackground.load` (`working.GetPanelBackground()`),
//! osu.Game/Beatmaps/BeatmapPanelBackgroundTextureLoaderStore.cs `limitTextureUploadSize` (the centre crop:
//! `minimum_display_ratio = 512 / 80`, the usable height is the width over that ratio, at most the height).
//!
//! shortcut: lazer keeps the file's full width; here the width is capped at `MAX_PANEL_WIDTH` before the crop, so a very wide
//! window on a huge picture shows a softer panel. Upgrade by raising the cap when such windows are common.
//! shortcut: a picture that fails to decode is not retried this session (lazers store would try again on the next panel);
//! upgrade when a set's files can change under a running game.

use osu_lazer::song_select::panel_background::BgKey;
use osu_lazer::song_select::view::CarouselView;
use osu_library::{Library, SetId};
use osu_ui::{Texture, Tree};
use std::collections::{HashSet, VecDeque};
use std::sync::mpsc::{channel, Receiver, Sender};
use std::sync::Arc;

/// The widest a panel picture is kept (see the module shortcut).
const MAX_PANEL_WIDTH: u32 = 1024;
/// How many decoded panel pictures the cache keeps (lazers store purges a texture at its last reference;
/// here the count is capped outright and the oldest goes first).
const MAX_CACHED: usize = 48;
/// How many decode jobs may be on the worker thread at once: scrolling must not hitch the frame thread,
/// and centre-out requests arrive in the order they should finish.
const MAX_IN_FLIGHT: usize = 4;

/// lazer: `BeatmapPanelBackgroundTextureLoaderStore.minimum_display_ratio` (`512 / 80`: the aspect of
/// `PanelSetBackground` at its maximum size, a very tall window).
const MINIMUM_DISPLAY_RATIO: f64 = 512.0 / 80.0;

// Requests waiting for a free decode slot, newest first. The queue is not capped by dropping: a panel asks
// for its picture once (`requested` latches in `PanelBackground`), so a dropped request would never be asked
// again while that panel stays on screen. The queue holds only keys (a set index and a file name); decodes
// still start only up to `MAX_IN_FLIGHT`, newest first, so a fast scroll's panels are served before the
// scrolled-away ones without losing any.

struct Job {
    generation: u64,
    key: BgKey,
    lib: Arc<Library>,
}

struct Done {
    generation: u64,
    key: BgKey,
    /// straight RGBA and its size; `None` when the file is missing or will not decode
    pixels: Option<(Vec<u8>, u32, u32)>,
}

/// The centre band a panel picture keeps: `(y, height)` of the crop inside a `width`×`height` picture.
/// lazer: `BeatmapPanelBackgroundTextureLoaderStore.limitTextureUploadSize`
/// (`usableHeight = min(Height, ceil(Width / minimum_display_ratio))`, cropped at `(Height - usableHeight) / 2`),
/// on the width-capped picture (the module shortcut).
pub fn panel_band(width: u32, height: u32) -> (u32, u32) {
    let usable = ((width as f64 / MINIMUM_DISPLAY_RATIO).ceil() as u32).min(height);
    ((height - usable) / 2, usable)
}

/// A picture file as a panel texture wants it: decoded, width-capped, centre-banded, straight RGBA — all on the worker thread.
fn decode_panel(bytes: &[u8]) -> Option<(Vec<u8>, u32, u32)> {
    let mut img = image::load_from_memory(bytes).ok()?;
    if img.width() > MAX_PANEL_WIDTH {
        let h = ((img.height() as f64 * MAX_PANEL_WIDTH as f64 / img.width() as f64).round() as u32).max(1);
        img = img.resize_exact(MAX_PANEL_WIDTH, h, image::imageops::FilterType::Triangle);
    }
    let (y, band) = panel_band(img.width(), img.height());
    let img = img.crop_imm(0, y, img.width(), band);
    let rgba = img.to_rgba8();
    Some((rgba.as_raw().clone(), rgba.width(), rgba.height()))
}

/// Reads panel pictures off the frame thread and hands finished textures to the carousel view.
pub struct PanelPictures {
    tx: Option<Sender<Job>>,
    rx: Receiver<Done>,
    generation: u64,
    cache: std::collections::HashMap<BgKey, Texture>,
    /// the cache's keys, oldest first (eviction order)
    order: VecDeque<BgKey>,
    in_flight: HashSet<BgKey>,
    failed: HashSet<BgKey>,
    /// requests waiting for a free decode slot, centre-out as the panels handed them out
    pending: VecDeque<BgKey>,
}

impl PanelPictures {
    pub fn new() -> PanelPictures {
        let (tx, jobs) = channel::<Job>();
        let (done_tx, rx) = channel::<Done>();
        std::thread::Builder::new()
            .name("osu-rs panel pictures".into())
            .spawn(move || {
                while let Ok(job) = jobs.recv() {
                    let pixels = job.lib.read_file(SetId(job.key.set as usize), &job.key.file).ok().and_then(|b| decode_panel(&b));
                    if done_tx.send(Done { generation: job.generation, key: job.key, pixels }).is_err() {
                        return;
                    }
                }
            })
            .ok();
        PanelPictures { tx: Some(tx), rx, generation: 0, cache: Default::default(), order: VecDeque::new(), in_flight: HashSet::new(), failed: HashSet::new(), pending: VecDeque::new() }
    }

    /// The library's sets were replaced: cached pictures (keyed by set index) and queued jobs no longer mean the same thing.
    pub fn clear(&mut self) {
        self.generation += 1;
        self.cache.clear();
        self.order.clear();
        self.in_flight.clear();
        self.failed.clear();
        self.pending.clear();
    }

    /// How many pictures are cached (for the tests).
    pub fn cached(&self) -> usize {
        self.cache.len()
    }

    fn touch(&mut self, key: &BgKey) {
        if let Some(i) = self.order.iter().position(|k| k == key) {
            let k = self.order.remove(i).unwrap();
            self.order.push_back(k);
        }
    }

    fn insert(&mut self, key: BgKey, texture: Texture) {
        if self.cache.insert(key.clone(), texture).is_none() {
            self.order.push_back(key);
        } else {
            self.touch(&key);
        }
        while self.cache.len() > MAX_CACHED {
            match self.order.pop_front() {
                Some(old) => {
                    self.cache.remove(&old);
                }
                None => break,
            }
        }
    }

    /// Queues one frame's requests: newest at the back (a frame's batch goes in reversed), so the panels on
    /// screen are served before those that scrolled away. Nothing is dropped (see the queue's comment).
    fn queue_batch(&mut self, batch: Vec<BgKey>) {
        self.pending.extend(batch.into_iter().rev());
    }

    /// One frame: queue the view's requests (centre-out), start decodes up to the in-flight cap, and deliver every finished
    /// picture (a cached one at once) to its panel.
    pub fn pump(&mut self, tree: &mut Tree, view: &mut CarouselView, lib: &Arc<Library>) {
        // Newest requests are served first (the back of the queue; a frame's batch goes in reversed so its centre is
        // served first): after a fast scroll the panels on screen must not wait behind those that scrolled away.
        self.queue_batch(view.take_panel_picture_requests());
        // finished decodes first: they free the in-flight slots the queue is waiting for
        while let Ok(done) = self.rx.try_recv() {
            if done.generation != self.generation {
                continue;
            }
            self.in_flight.remove(&done.key);
            match done.pixels {
                Some((rgba, w, h)) => {
                    // lazer: BeatmapPanelBackgroundTextureLoaderStore.limitTextureUploadSize returns a TextureUpload made
                    // in code from the cropped image, so the sprite's texture has no store name and scale_adjust 1
                    // (reference/golden/ui/panel-bg/: PanelBeatmapBackground texture {"name":"","width":512,"height":80,"scale_adjust":1}).
                    let texture = Texture::from_rgba_large("", "", rgba, w, h, 1.0);
                    match texture {
                        Some(t) => {
                            self.insert(done.key.clone(), t.clone());
                            view.set_panel_picture(tree, &done.key, t);
                        }
                        None => {
                            self.failed.insert(done.key);
                        }
                    }
                }
                None => {
                    self.failed.insert(done.key);
                }
            }
        }
        while self.in_flight.len() < MAX_IN_FLIGHT {
            let Some(key) = self.pending.pop_back() else { break };
            if self.failed.contains(&key) || self.in_flight.contains(&key) {
                continue;
            }
            if let Some(t) = self.cache.get(&key).cloned() {
                self.touch(&key);
                view.set_panel_picture(tree, &key, t);
                continue;
            }
            self.in_flight.insert(key.clone());
            if let Some(tx) = &self.tx {
                let _ = tx.send(Job { generation: self.generation, key, lib: Arc::clone(lib) });
            } else {
                self.in_flight.remove(&key);
                break;
            }
        }
    }
}

impl Default for PanelPictures {
    fn default() -> Self {
        Self::new()
    }
}

impl Drop for PanelPictures {
    fn drop(&mut self) {
        self.tx.take();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn panel_band_matches_the_lazer_crop() {
        // 1024 wide: ceil(1024 / 6.4) = 160 tall, centred in 768
        assert_eq!(panel_band(1024, 768), (304, 160));
        // a picture shorter than the band keeps its whole height
        assert_eq!(panel_band(1024, 100), (0, 100));
        // odd heights centre by integer division, as lazer's `(size.Height - usableHeight) / 2`
        assert_eq!(panel_band(640, 481), ((481 - 100) / 2, 100));
    }

    #[test]
    fn decode_caps_width_and_crops_the_band() {
        // a 2000x1000 PNG, made here: capped to 1024 wide, band ceil(1024/6.4)=160 of the 512-tall capped picture
        let img = image::DynamicImage::new_rgb8(2000, 1000);
        let mut bytes = Vec::new();
        img.write_to(&mut std::io::Cursor::new(&mut bytes), image::ImageFormat::Png).unwrap();
        let (rgba, w, h) = decode_panel(&bytes).unwrap();
        assert_eq!((w, h), (1024, 160));
        assert_eq!(rgba.len(), 1024 * 160 * 4);
        // a small picture is only band-cropped: 100x50 -> ceil(100/6.4)=16 tall
        let small = image::DynamicImage::new_rgb8(100, 50);
        let mut bytes = Vec::new();
        small.write_to(&mut std::io::Cursor::new(&mut bytes), image::ImageFormat::Png).unwrap();
        let (_, w, h) = decode_panel(&bytes).unwrap();
        assert_eq!((w, h), (100, 16));
        // not a picture at all
        assert!(decode_panel(b"this is not an image").is_none());
    }

    /// A fast scroll hands out more requests than the worker can start at once: every one is served eventually
    /// (newest first), because a panel never re-asks for the picture it already asked for — a dropped request
    /// would leave its panel without a picture for the rest of its stay on screen.
    #[test]
    fn queued_picture_requests_are_never_dropped() {
        let mut pp = PanelPictures::new();
        for s in 0..200u32 {
            pp.queue_batch(vec![BgKey { set: s, file: "bg.jpg".into() }]);
        }
        let mut served = Vec::new();
        while let Some(k) = pp.pending.pop_back() {
            served.push(k.set);
        }
        assert_eq!(served.len(), 200, "every queued request is served");
        assert_eq!(served[0], 199, "the newest request is served first");
        assert_eq!(served[199], 0, "the oldest request is served last, not dropped");
    }
}
