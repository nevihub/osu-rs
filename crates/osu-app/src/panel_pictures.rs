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
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;

/// The widest a panel picture is kept (see the module shortcut).
const MAX_PANEL_WIDTH: u32 = 1024;
/// How many decoded panel pictures the cache keeps (lazers store purges a texture at its last reference;
/// here the count is capped outright and the oldest goes first). 18 entries at ~0.7 MiB each bounds the
/// retained panel pixels to roughly 12 MiB instead of 48 entries' ~48 MiB.
const MAX_CACHED: usize = 18;
/// How many decode jobs may be on the worker thread at once: scrolling must not hitch the frame thread,
/// and centre-out requests arrive in the order they should finish.
const MAX_IN_FLIGHT: usize = 4;

/// lazer: `BeatmapPanelBackgroundTextureLoaderStore.minimum_display_ratio` (`512 / 80`: the aspect of
/// `PanelSetBackground` at its maximum size, a very tall window).
const MINIMUM_DISPLAY_RATIO: f64 = 512.0 / 80.0;

// Requests waiting for a free decode slot, newest first. The queue is not capped by dropping distinct keys:
// a live panel asks for its picture once (`requested` latches in `PanelBackground`, and stays latched while
// it awaits), so dropping its request would never be asked again while that panel stays on screen. Duplicate
// requests for a key already queued are coalesced instead (see `queue_batch`): one queued entry per key, so
// a flick that re-asks for the same sets cannot grow the backlog with copies. The queue holds only keys (a
// set index and a file name); decodes still start only up to `MAX_IN_FLIGHT`, newest first, so a fast
// scroll's panels are served before the scrolled-away ones without losing any.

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
    let (w, h) = (rgba.width(), rgba.height());
    // Move the pixel buffer out instead of cloning it: the decode's copy is the only one sent on.
    Some((rgba.into_raw(), w, h))
}

/// Spawns the decode worker; `None` when the thread could not be made (the caller keeps the requests queued
/// and retries on a later request, rather than wedging the queue on a channel nobody drains).
///
/// A job of a generation before `live` is not decoded: a play that starts under a scroll would hold up to
/// [`MAX_IN_FLIGHT`] finished pictures until song select is back.
fn spawn_worker(live: Arc<AtomicU64>) -> Option<(Sender<Job>, Receiver<Done>)> {
    let (tx, jobs) = channel::<Job>();
    let (done_tx, rx) = channel::<Done>();
    std::thread::Builder::new()
        .name("osu-rs panel pictures".into())
        .spawn(move || {
            while let Ok(job) = jobs.recv() {
                let wanted = || live.load(Ordering::Acquire) == job.generation;
                let pixels = wanted().then(|| job.lib.read_file(SetId(job.key.set as usize), &job.key.file).ok()).flatten().and_then(|b| decode_panel(&b)).filter(|_| wanted());
                if done_tx.send(Done { generation: job.generation, key: job.key, pixels }).is_err() {
                    return;
                }
            }
        })
        .ok()?;
    Some((tx, rx))
}

/// Reads panel pictures off the frame thread and hands finished textures to the carousel view.
pub struct PanelPictures {
    tx: Option<Sender<Job>>,
    rx: Option<Receiver<Done>>,
    /// the worker died since the last finished decode: it is restarted once, on the next request
    /// (a poison picture that kills it again must not loop restarts forever)
    restart_tried: bool,
    generation: u64,
    /// `generation`, as the worker sees it
    live: Arc<AtomicU64>,
    cache: std::collections::HashMap<BgKey, Texture>,
    /// the cache's keys, oldest first (eviction order)
    order: VecDeque<BgKey>,
    in_flight: HashSet<BgKey>,
    failed: HashSet<BgKey>,
    /// requests waiting for a free decode slot, centre-out as the panels handed them out
    pending: VecDeque<BgKey>,
    /// mirror of `pending`'s keys, so coalescing a duplicate request is O(1) instead of a scan of the
    /// whole backlog on every frame of a flick
    queued: HashSet<BgKey>,
    /// how many entries at the back of `pending` `take_cached` has not checked against the cache yet:
    /// entries are checked once, when fresh; an older entry can only become cached through a finished
    /// decode, and that decode is delivered straight to its panels as it lands (see `pump`)
    fresh_tail: usize,
}

impl PanelPictures {
    pub fn new() -> PanelPictures {
        let live = Arc::new(AtomicU64::new(0));
        let (tx, rx) = spawn_worker(Arc::clone(&live)).map(|(tx, rx)| (Some(tx), Some(rx))).unwrap_or((None, None));
        PanelPictures { tx, rx, restart_tried: false, generation: 0, live, cache: Default::default(), order: VecDeque::new(), in_flight: HashSet::new(), failed: HashSet::new(), pending: VecDeque::new(), queued: HashSet::new(), fresh_tail: 0 }
    }

    /// The worker is gone (its result channel disconnected, or a job send was refused): drop the channels and
    /// release its in-flight keys back to the queue, so the panels behind them can be served by a restarted
    /// worker instead of the queue wedging at a full in-flight cap.
    fn note_worker_dead(&mut self) {
        self.tx = None;
        self.rx = None;
        let released: Vec<BgKey> = self.in_flight.drain().collect();
        for key in released.into_iter().rev() {
            if self.queued.insert(key.clone()) {
                self.pending.push_front(key);
            }
        }
    }

    /// A live worker, restarting it once when it died: `true` when jobs can be sent. The restart is tried once
    /// per death (until a decode finishes, proving the new worker alive); after that, requests stay queued.
    fn ensure_worker(&mut self) -> bool {
        if self.tx.is_some() {
            return true;
        }
        if self.restart_tried {
            return false;
        }
        self.restart_tried = true;
        match spawn_worker(Arc::clone(&self.live)) {
            Some((tx, rx)) => {
                self.tx = Some(tx);
                self.rx = Some(rx);
                true
            }
            None => false,
        }
    }

    /// Entering gameplay: drop cached panel textures and cancel queued/in-flight decodes so strip textures leave GPU
    /// memory for the play (panels re-request lazily when song select returns; the failed set is kept for this session).
    pub fn begin_play(&mut self) {
        self.next_generation();
        self.cache.clear();
        self.order.clear();
        self.in_flight.clear();
        self.pending.clear();
        self.queued.clear();
        self.fresh_tail = 0;
    }

    /// The library's sets were replaced: cached pictures (keyed by set index) and queued jobs no longer mean the same thing.
    pub fn clear(&mut self) {
        self.next_generation();
        self.restart_tried = false;
        self.cache.clear();
        self.order.clear();
        self.in_flight.clear();
        self.failed.clear();
        self.pending.clear();
        self.queued.clear();
        self.fresh_tail = 0;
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

    /// What is asked for so far is not wanted any more: finished pictures go now, the worker skips the rest.
    fn next_generation(&mut self) {
        self.generation += 1;
        self.live.store(self.generation, Ordering::Release);
        while self.rx.as_ref().is_some_and(|rx| rx.try_recv().is_ok()) { self.restart_tried = false }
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

    /// A stale completion may fill a spare slot, but never evicts a live panel's picture.
    /// Pooled panels clear their request latch and can ask again on reuse.
    fn retain_completed(&mut self, key: BgKey, texture: Texture, taken: bool) {
        if taken {
            self.insert(key, texture);
        } else if self.cache.len() < MAX_CACHED && !self.cache.contains_key(&key) {
            self.order.push_front(key.clone());
            self.cache.insert(key, texture);
        }
    }

    /// Queues one frame's requests: newest at the back (a frame's batch goes in reversed), so the panels on
    /// screen are served before those that scrolled away. No distinct request is dropped (see the queue's
    /// comment); duplicates are coalesced, which is safe because a finished decode is delivered by key to
    /// every live panel awaiting it, not to the entry that started it:
    /// - a key already queued keeps one entry, refreshed to the back (the newest asker is the live one);
    /// - a key already in flight needs no entry (its decode delivers to this panel too, as it lands);
    /// - a failed key needs none either (it is not retried this session, as before: the entry would only
    ///   have been dropped again at dequeue time).
    fn queue_batch(&mut self, batch: Vec<BgKey>) {
        for key in batch.into_iter().rev() {
            if self.failed.contains(&key) || self.in_flight.contains(&key) {
                continue;
            }
            if self.queued.contains(&key) {
                let tail_start = self.pending.len() - self.fresh_tail.min(self.pending.len());
                match self.pending.iter().position(|k| k == &key) {
                    Some(i) => {
                        self.pending.remove(i);
                        if i >= tail_start {
                            self.fresh_tail = self.fresh_tail.saturating_sub(1);
                        }
                        self.pending.push_back(key);
                        self.fresh_tail += 1;
                        continue;
                    }
                    None => {
                        // the mirror and the queue disagree (only direct field access in tests does
                        // that): resync by treating the key as new
                        self.queued.remove(&key);
                    }
                }
            }
            self.queued.insert(key.clone());
            self.pending.push_back(key);
            self.fresh_tail += 1;
        }
    }

    /// Takes the cached pictures out of the queue for delivery: a request whose picture is already decoded is
    /// answered at once, decode slots or no (lazer's texture store resolves it from cache), and requests for
    /// failed or in-flight keys are dropped (the in-flight decode delivers when it lands). The rest stay queued,
    /// newest first as they were.
    ///
    /// Only the fresh tail is checked: older entries were already checked against the cache when they were
    /// fresh and missed, and the only way into the cache meanwhile is a finished decode, which `pump`
    /// delivers directly to every awaiting panel in the frame it lands — so no older entry is waiting on a
    /// cache hit here. (A panel that asks again for an older key refreshes that key to the back in
    /// `queue_batch`, making it fresh again.) Scanning the whole backlog instead cost a full queue rebuild
    /// every frame of a flick, however far the scroll had run ahead of the worker.
    fn take_cached(&mut self) -> Vec<(BgKey, Texture)> {
        let mut deliveries = Vec::new();
        let mut misses = Vec::new();
        let scan = self.fresh_tail.min(self.pending.len());
        self.fresh_tail = 0;
        for _ in 0..scan {
            let Some(key) = self.pending.pop_back() else { break };
            if self.failed.contains(&key) || self.in_flight.contains(&key) {
                self.queued.remove(&key);
                continue;
            }
            match self.cache.get(&key).cloned() {
                Some(t) => {
                    self.queued.remove(&key);
                    self.touch(&key);
                    deliveries.push((key, t));
                }
                None => misses.push(key),
            }
        }
        // misses were popped newest-first; put them back on top of the older backlog in their old order
        for key in misses.into_iter().rev() {
            self.pending.push_back(key);
        }
        deliveries
    }

    /// One frame: queue the view's requests (centre-out), start decodes up to the in-flight cap, and deliver every finished
    /// picture (a cached one at once) to its panel.
    pub fn pump(&mut self, tree: &mut Tree, view: &mut CarouselView, lib: &Arc<Library>) {
        // Newest requests are served first (the back of the queue; a frame's batch goes in reversed so its centre is
        // served first): after a fast scroll the panels on screen must not wait behind those that scrolled away.
        self.queue_batch(view.take_panel_picture_requests());
        // finished decodes first: they free the in-flight slots the queue is waiting for
        let mut drained = Vec::new();
        let mut worker_dead = false;
        if let Some(rx) = &self.rx {
            loop {
                match rx.try_recv() {
                    Ok(done) => drained.push(done),
                    Err(std::sync::mpsc::TryRecvError::Empty) => break,
                    Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                        worker_dead = true;
                        break;
                    }
                }
            }
        }
        if worker_dead {
            self.note_worker_dead();
        }
        for done in drained {
            // a finished decode proves the worker alive: a later death may restart it again
            self.restart_tried = false;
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
                            // deliver first: whether a live panel took it decides how long the texture
                            // is retained for (see `retain_completed`)
                            let taken = view.set_panel_picture(tree, &done.key, t.clone());
                            self.retain_completed(done.key.clone(), t, taken);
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
        // a cached picture answers its request at once, however busy the worker is
        for (key, t) in self.take_cached() {
            view.set_panel_picture(tree, &key, t);
        }
        while self.in_flight.len() < MAX_IN_FLIGHT {
            let Some(key) = self.pending.pop_back() else { break };
            self.queued.remove(&key);
            if self.failed.contains(&key) || self.in_flight.contains(&key) {
                continue;
            }
            if let Some(t) = self.cache.get(&key).cloned() {
                // already decoded (e.g. a key `note_worker_dead` released to the front of the queue
                // whose completion was drained in the same frame): answer from cache, do not decode again
                self.touch(&key);
                view.set_panel_picture(tree, &key, t);
                continue;
            }
            if !self.ensure_worker() {
                // no worker (dead, and its one restart spent or refused): the request stays queued for a later frame
                self.queued.insert(key.clone());
                self.pending.push_back(key);
                break;
            }
            self.in_flight.insert(key.clone());
            let sent = self.tx.as_ref().is_some_and(|tx| tx.send(Job { generation: self.generation, key: key.clone(), lib: Arc::clone(lib) }).is_ok());
            if !sent {
                // the worker died between the check and the send: release the key and the channels
                // (`note_worker_dead` requeues every in-flight key, this one included)
                self.note_worker_dead();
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

    /// A play that starts while pictures decode holds none of them, and song select's next requests are decoded as before.
    #[test]
    fn a_play_drops_finished_and_running_decodes() {
        let tmp = tempfile::tempdir().unwrap();
        let mut png = Vec::new();
        image::DynamicImage::new_rgb8(64, 64).write_to(&mut std::io::Cursor::new(&mut png), image::ImageFormat::Png).unwrap();
        let songs = tmp.path().join("Songs");
        std::fs::create_dir_all(songs.join("set")).unwrap();
        std::fs::write(songs.join("set/bg.png"), png).unwrap();
        std::fs::write(songs.join("set/a.osu"), include_bytes!("../../../reference/maps/stacks.osu")).unwrap();
        let cache = tmp.path().join("cache");
        osu_library::refresh_stable_cache(&songs, &cache).unwrap();
        let lib = Arc::new(Library::open_with_stable(None, &tmp.path().join("own"), Some(&cache), Some(&songs)).unwrap());
        let mut pp = PanelPictures::new();
        let send = |pp: &PanelPictures| pp.tx.as_ref().unwrap().send(Job { generation: pp.generation, key: BgKey { set: 0, file: "bg.png".into() }, lib: Arc::clone(&lib) }).unwrap();
        let next = |pp: &PanelPictures| pp.rx.as_ref().unwrap().recv_timeout(std::time::Duration::from_secs(20)).unwrap();
        for _ in 0..MAX_IN_FLIGHT { send(&pp) }
        assert!(next(&pp).pixels.is_some());
        pp.begin_play();
        // whatever the worker had not finished by then ends without pixels (one send can already be under way)
        send(&pp);
        let held = std::iter::from_fn(|| Some(next(&pp)).filter(|d| d.generation != pp.generation)).filter(|d| d.pixels.is_some()).count();
        assert!(held <= 1, "{held} old pictures still waiting");
        send(&pp);
        assert!(next(&pp).pixels.is_some(), "the next generation is decoded");
    }

    /// A request for an already-cached picture is answered at once, even with every decode slot busy
    /// (a panel reused for a set whose picture finished decoding while it was pooled asks again and must not wait).
    #[test]
    fn a_cached_picture_answers_at_once_even_when_the_worker_is_busy() {
        let mut pp = PanelPictures::new();
        let cached_key = BgKey { set: 7, file: "bg.jpg".into() };
        let tex = Texture::from_rgba_large("bg.jpg", "test", vec![255, 0, 0, 255], 1, 1, 1.0).unwrap();
        pp.insert(cached_key.clone(), tex);
        // every decode slot busy with other sets
        for s in 0..MAX_IN_FLIGHT as u32 {
            pp.in_flight.insert(BgKey { set: 100 + s, file: "bg.jpg".into() });
        }
        pp.queue_batch(vec![BgKey { set: 9, file: "bg.jpg".into() }, cached_key.clone()]);
        let deliveries = pp.take_cached();
        assert_eq!(deliveries.len(), 1, "the cached picture is delivered without a free decode slot");
        assert_eq!(deliveries[0].0, cached_key);
        assert_eq!(pp.pending.len(), 1, "the uncached request stays queued for a slot");
        assert_eq!(pp.pending.front().unwrap().set, 9);
    }

    /// A dead worker (its result channel disconnected, or its job channel refusing sends) must not wedge the
    /// queue: its in-flight keys are released back to the queue, and the worker is restarted once per death.
    #[test]
    fn a_dead_worker_releases_its_keys_and_restarts_once() {
        let mut pp = PanelPictures::new();
        let (ka, kb, kc) = (
            BgKey { set: 1, file: "bg.jpg".into() },
            BgKey { set: 2, file: "bg.jpg".into() },
            BgKey { set: 3, file: "bg.jpg".into() },
        );
        pp.in_flight.insert(ka.clone());
        pp.in_flight.insert(kb.clone());
        pp.queue_batch(vec![kc.clone()]);
        pp.note_worker_dead();
        assert!(pp.in_flight.is_empty(), "the dead worker's keys are released, not wedged in flight");
        assert!(pp.pending.contains(&ka) && pp.pending.contains(&kb) && pp.pending.contains(&kc), "released keys are queued again: {:?}", pp.pending);
        assert!(pp.tx.is_none() && pp.rx.is_none(), "the dead channels are dropped");

        assert!(pp.ensure_worker(), "the next request restarts the worker once");
        assert!(pp.tx.is_some() && pp.rx.is_some());
        pp.note_worker_dead();
        assert!(!pp.ensure_worker(), "a second death with no result in between is not restarted again");
        assert!(pp.tx.is_none(), "no worker, no wedged sends: requests stay queued");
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

    /// Slow decode + flick, modelled directly: every decode slot is busy with a slow decode while a flick
    /// runs 200 requests over 20 sets through the pool. The backlog holds one entry per distinct key (not
    /// one per request), the last-asked set is newest, a re-ask for a set already queued refreshes it to
    /// the back instead of copying it, and a key whose slow decode is already in flight needs no entry at
    /// all (its completion is delivered by key to every awaiting panel). A re-asked key whose picture has
    /// since been cached is then answered from cache at once, as before.
    #[test]
    fn a_flick_behind_a_slow_worker_coalesces_to_one_entry_per_key() {
        let mut pp = PanelPictures::new();
        let key = |set: u32| BgKey { set, file: "bg.jpg".into() };
        for s in 0..MAX_IN_FLIGHT as u32 {
            pp.in_flight.insert(key(900 + s));
        }
        for s in 0..200u32 {
            pp.queue_batch(vec![key(s % 20)]);
        }
        assert_eq!(pp.pending.len(), 20, "200 flick requests over 20 sets queue 20 entries, not 200");
        assert_eq!(pp.queued.len(), 20, "the dedup mirror matches the queue");
        assert_eq!(pp.pending.back().map(|k| k.set), Some(19), "the last-asked set is served first");

        pp.queue_batch(vec![key(0)]);
        assert_eq!(pp.pending.len(), 20, "a re-ask adds no copy");
        assert_eq!(pp.pending.back().map(|k| k.set), Some(0), "a re-ask refreshes its key to the back");
        assert_eq!(pp.pending.iter().filter(|k| **k == key(0)).count(), 1, "exactly one entry per key");

        pp.queue_batch(vec![key(900)]);
        assert!(!pp.pending.contains(&key(900)), "an in-flight key queues nothing: its decode delivers by key");

        let tex = Texture::from_rgba_large("bg.jpg", "test", vec![255, 0, 0, 255], 1, 1, 1.0).unwrap();
        pp.insert(key(0), tex);
        let deliveries = pp.take_cached();
        assert_eq!(deliveries.len(), 1, "the re-asked cached picture is delivered");
        assert_eq!(deliveries[0].0, key(0));
        assert!(!pp.pending.contains(&key(0)), "the delivered request leaves the queue");
        assert_eq!(pp.pending.len(), 19, "every other distinct flick request is still queued");
    }

    /// Slow decode + flick, retention side: completions landing for panels that scrolled away mid-decode
    /// are delivered to nobody. With the cache full of delivered pictures such a completion is dropped —
    /// it evicts nothing, retains no bytes, and is not marked failed (a future panel for the set re-asks,
    /// through the pool latch reset, and decodes then). With spare capacity it is kept, evict-first, for
    /// that re-ask; a delivered completion still inserts through the normal LRU.
    #[test]
    fn an_undelivered_completion_never_evicts_a_delivered_picture() {
        let tex = || Texture::from_rgba_large("bg.jpg", "test", vec![255, 0, 0, 255], 1, 1, 1.0).unwrap();
        let key = |set: u32| BgKey { set, file: "bg.jpg".into() };

        let mut pp = PanelPictures::new();
        for s in 0..MAX_CACHED as u32 {
            pp.retain_completed(key(s), tex(), true);
        }
        assert_eq!(pp.cached(), MAX_CACHED);
        pp.retain_completed(key(999), tex(), false);
        assert_eq!(pp.cached(), MAX_CACHED, "a stale completion adds nothing to a full cache");
        assert!(pp.cache.contains_key(&key(0)), "the oldest delivered picture survives a stale completion");
        assert!(!pp.cache.contains_key(&key(999)), "the stale texture's bytes are not retained");
        assert!(!pp.failed.contains(&key(999)), "dropping retention is not a failed decode: a re-ask may retry");

        pp.retain_completed(key(1000), tex(), true);
        assert!(pp.cache.contains_key(&key(1000)), "a delivered completion is retained");
        assert!(!pp.cache.contains_key(&key(0)), "...evicting the oldest delivered picture, as before");

        let mut pp2 = PanelPictures::new();
        pp2.retain_completed(key(0), tex(), true);
        pp2.retain_completed(key(5), tex(), false);
        assert!(pp2.cache.contains_key(&key(5)), "with spare capacity an undelivered picture is kept for a re-ask");
        // Fill exactly to the cap with delivered pictures (the undelivered one still in, evict-first);
        // the next delivered completion (key 146 below) then evicts it ahead of the oldest delivered.
        for s in 100..(100 + MAX_CACHED as u32 - 2) {
            pp2.retain_completed(key(s), tex(), true);
        }
        assert_eq!(pp2.cached(), MAX_CACHED);
        pp2.retain_completed(key(146), tex(), true);
        assert!(!pp2.cache.contains_key(&key(5)), "the undelivered picture is evicted first");
        assert!(pp2.cache.contains_key(&key(0)), "the delivered picture outlives it");
    }
}
