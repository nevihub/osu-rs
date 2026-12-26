//! Music held in chunks that a worker thread fills and trims while the sound thread plays.
//!
//! A [`MusicBuffer`] is a fixed table of slots, one per chunk of `1 << shift` stereo frames. A slot is an
//! `AtomicPtr` to a finished chunk: the worker publishes a chunk with one compare-and-swap, the sound thread reads a
//! slot with one atomic load. No lock, no allocation, and a chunk that is not there reads as silence. The frames are
//! the `f32` values a one-shot decode makes, so what is played does not depend on how the song was loaded.
//!
//! # Whole buffers and windowed buffers
//!
//! A buffer made by [`load_whole`] keeps every chunk until it is dropped, as a one-shot decode does.
//!
//! A buffer made by [`load_streaming`] is *windowed*: it keeps decoded chunks only around the playhead (the frame
//! the sound thread last reported, [`WindowCfg`]: some seconds behind it and some ahead), plus a few pinned places
//! (where the load started and the last jumps) so that a restart or a loop is instant. The file's compressed bytes
//! are in memory or read from the file ([`Bytes`]). One worker thread per buffer
//!
//! 1. decodes the track once from where the load starts, keeping only the chunks the window wants: to the end of
//!    the track, or — when the probe already proves the exact kept length ([`ProbeInfo::exact_frames`]) — only to
//!    the window's end, finishing the load with that length (`state.done`, [`MusicBuffer::is_complete`]); then
//! 2. follows the playhead: it frees chunks that left the window and decodes (seeking into the file) the chunks that
//!    entered it, or that a seek asked for ([`MusicBuffer::prepare_seek`]).
//!
//! Decoding from a seek lands on the same samples as decoding from the front (test
//! `a_head_decoded_by_seek_is_the_same_samples_as_the_full_decode` and the windowed tests below).
//!
//! # Why the sound thread never reads a freed chunk
//!
//! Only the worker frees chunks, and only like this: it swaps the slot to null (so nobody can load that pointer any
//! more), parks the box in a local `retired` list, and drops the list only when it sees `readers == 0`. The sound
//! thread holds a [`ReadGuard`] (`readers += 1`, a `SeqCst` fence) around every stretch of code that reads chunks and
//! never keeps a slice past it. Either the reader's increment came before the worker's load of `readers` (the worker
//! sees a reader and waits), or it came after, and then the reader's slot load comes after the swap and sees null
//! (the usual store/load pairing under `SeqCst`). A reader that finished has decremented with `Release` before the
//! worker's `Acquire` load, so its reads happened before the free. `frame` and `window4` of a windowed buffer return
//! silence when no guard is held, so a missing guard is a missed sample, never a read of freed memory (this assumes
//! the single sound thread of the engine is the only reader).

use std::ops::Range;
use std::ptr::null_mut;
use std::sync::atomic::{AtomicBool, AtomicPtr, AtomicU32, AtomicU64, AtomicUsize, Ordering, fence};
use std::sync::{Arc, Condvar, Mutex};
use std::time::{Duration, Instant};

use crate::AudioError;
use crate::decode::{Bytes, ProbeInfo, decode_into, probe_info};

/// Chunk size as a power of two: 65536 frames, 1.49 s at 44.1 kHz, 512 KiB of `f32`.
pub(crate) const CHUNK_SHIFT: u32 = 16;
/// Chunk size of a windowed play: 16384 frames, 0.37 s at 44.1 kHz, 128 KiB, so the window is cut finely.
pub(crate) const WINDOW_SHIFT: u32 = 14;
/// Slots in the table: 16384 chunks, 1.7 hours at a 16384 frame chunk and 44.1 kHz (7.4 hours at the biggest).
/// Frames past the table are dropped.
pub(crate) const MAX_CHUNKS: usize = 16384;

/// How much of the music a windowed buffer keeps decoded, around the playhead.
#[derive(Clone, Copy, Debug)]
pub(crate) struct WindowCfg {
    pub behind_ms: f64,
    pub ahead_ms: f64,
}

impl WindowCfg {
    /// 10 s behind the playhead (a short practice seek back stays instant) and 8 s ahead (the decode runs at about
    /// 300x real time, so even at 3x speed the reader is never near the edge, and the decoded window stays small).
    pub const PLAY: WindowCfg = WindowCfg { behind_ms: 10_000.0, ahead_ms: 8_000.0 };

    /// Everything stays: the buffer fills up as a whole decode does (tests).
    pub const fn unbounded() -> WindowCfg {
        WindowCfg { behind_ms: f64::INFINITY, ahead_ms: f64::INFINITY }
    }
}

/// Audio kept from a pinned place, in ms.
const PIN_MS: f64 = 3000.0;
/// How near the playhead (or the last seek target) a missing chunk is urgent, in ms.
const URGENT_MS: f64 = 1500.0;
/// A decode that is `SKIP_MS` of audio or less short of a chunk it should make goes on and discards what is between,
/// rather than seeking again.
const SKIP_MS: f64 = 3000.0;
/// Jumps that stay pinned besides the place the load began at.
const RECENT_PINS: usize = 2;
/// Places kept decoded outside the window: the load's start, the last jumps, the last seek target.
const PINNED: usize = RECENT_PINS + 2;
/// A seek waits at most this long for its target to be decoded (it takes 2 to 5 ms; this is for a starved worker).
/// Tests run many threads at once, so they wait longer than the game would.
#[cfg(not(test))]
const SEEK_WAIT: Duration = Duration::from_millis(500);
#[cfg(test)]
const SEEK_WAIT: Duration = Duration::from_secs(10);

/// Progress of a load that may still be running. Shared by the buffer and the worker.
pub(crate) struct StreamState {
    done: AtomicBool,
    /// The first decode failed (set by `finish` with an error). A later follow-loop error is recorded in
    /// `error` too, but does not stop the worker, so seekers must tell the two apart.
    load_failed: AtomicBool,
    /// Frames in the track (or stretch) once fully decoded; `usize::MAX` before (and after a failed decode).
    total_frames: AtomicUsize,
    error: Mutex<Option<String>>,
    /// Pinged after every published chunk, at the end, and by a seek.
    wake: Condvar,
    wake_lock: Mutex<()>,
}

impl StreamState {
    fn new() -> Self {
        Self {
            done: AtomicBool::new(false),
            load_failed: AtomicBool::new(false),
            total_frames: AtomicUsize::new(usize::MAX),
            error: Mutex::new(None),
            wake: Condvar::new(),
            wake_lock: Mutex::new(()),
        }
    }

    pub fn is_done(&self) -> bool {
        self.done.load(Ordering::Acquire)
    }

    /// Frames in the track, once it is fully decoded.
    pub fn total_frames(&self) -> Option<usize> {
        Some(self.total_frames.load(Ordering::Relaxed)).filter(|t| *t != usize::MAX)
    }

    pub fn error(&self) -> Option<String> {
        self.error.lock().unwrap_or_else(|e| e.into_inner()).clone()
    }

    fn load_failed(&self) -> bool {
        self.load_failed.load(Ordering::Acquire)
    }

    fn finish(&self, total: usize, error: Option<String>) {
        if error.is_some() {
            self.load_failed.store(true, Ordering::Release);
        }
        if error.is_none() {
            self.total_frames.store(total, Ordering::Relaxed);
        }
        *self.error.lock().unwrap_or_else(|e| e.into_inner()) = error;
        self.done.store(true, Ordering::Release);
        self.ping();
    }

    /// Replaces the finished total with the one a decode that ran to the end of the track measured. Only the
    /// worker calls this, when a probe-derived length (see `FirstRun::exact_total`) turns out wrong at the tail.
    fn correct_total(&self, total: usize) {
        if self.total_frames() != Some(total) {
            self.total_frames.store(total, Ordering::Relaxed);
        }
    }

    fn record_error(&self, err: String) {
        let mut slot = self.error.lock().unwrap_or_else(|x| x.into_inner());
        if slot.is_none() {
            *slot = Some(err);
        }
        drop(slot);
        self.ping();
    }

    fn ping(&self) {
        let _g = self.wake_lock.lock().unwrap_or_else(|e| e.into_inner());
        self.wake.notify_all();
    }

    /// Sleeps until pinged or `ms` have passed.
    fn nap(&self, ms: u64) {
        self.nap_if(ms, || true);
    }

    /// Check under the same lock as `ping` so a seek cannot wake us between checking and sleeping.
    fn nap_if(&self, ms: u64, needed: impl FnOnce() -> bool) {
        let g = self.wake_lock.lock().unwrap_or_else(|e| e.into_inner());
        if needed() {
            let _ = self.wake.wait_timeout(g, Duration::from_millis(ms));
        }
    }

    /// Blocks until `ready()` holds. Returns early with the load's error, or Ok when the load finished (a track
    /// shorter than the head has no more to give), or an error when `cancel` says stop.
    fn wait(&self, ready: &dyn Fn() -> bool, cancel: &dyn Fn() -> bool) -> Result<(), AudioError> {
        loop {
            if ready() {
                return Ok(());
            }
            if self.is_done() {
                return match self.error() {
                    Some(e) => Err(AudioError::Decode(e)),
                    None => Ok(()),
                };
            }
            if cancel() {
                return Err(AudioError::Decode("cancelled".into()));
            }
            self.nap(5);
        }
    }
}

/// A finished chunk. Boxed once more so that a slot holds a thin pointer. (A retired chunk stays in its `Box<Chunk>`
/// too: a reader that loaded the pointer reads the `Chunk` itself, so that allocation must live as long as the data.)
struct Chunk(Box<[f32]>);

/// Places that stay decoded besides the window (chunk numbers, `usize::MAX` for none).
struct Pins {
    /// Where the load began: a restart goes back there.
    home: usize,
    /// Targets of the last jumps out of the window, newest first.
    recent: [usize; RECENT_PINS],
}

/// What a windowed buffer keeps.
struct Window {
    behind: usize,
    ahead: usize,
    pin_len: usize,
    urgent_len: usize,
    skip: usize,
    /// Buffer frame the sound thread is at (the music position of the frame it renders next).
    playhead: AtomicUsize,
    /// Chunk of the last seek target (`usize::MAX`: none).
    last_hint: AtomicUsize,
    /// The chunk the first decode starts at: a chunk before it is only made once that decode is over.
    first_chunk: usize,
    pins: Mutex<Pins>,
    /// One past the last frame of the highest chunk published.
    high_water: AtomicUsize,
    /// Bumped by every `prepare_seek`: a chunk whose decode failed is only retried after the next seek.
    seek_gen: AtomicU64,
    /// Chunks a follow-loop decode failed on, with the `seek_gen` of the attempt: `(chunk, gen)`.
    failed: Mutex<Vec<(usize, u64)>>,
}

/// The chunks a windowed buffer wants right now.
#[derive(Clone, Copy)]
struct Desired {
    lo: usize,
    hi: usize,
    pins: [(usize, usize); PINNED],
}

impl Desired {
    fn contains(&self, i: usize) -> bool {
        (self.lo..=self.hi).contains(&i) || self.pins.iter().any(|&(a, b)| (a..b).contains(&i))
    }
}

fn chunks_of(ms: f64, rate: u32, shift: u32) -> usize {
    let frames = ms.max(0.0) * f64::from(rate) / 1000.0;
    (frames / (1usize << shift) as f64).ceil().min(1.0e9) as usize
}

/// Keeps the sound thread's reads of a windowed buffer safe from the worker's frees (see the module comment). Taken
/// around the code that reads chunks; nothing read may be kept past it.
pub(crate) struct ReadGuard<'a>(&'a MusicBuffer);

impl Drop for ReadGuard<'_> {
    #[inline]
    fn drop(&mut self) {
        self.0.readers.fetch_sub(1, Ordering::Release);
    }
}

/// What the worker does next with the decode it has running.
enum Flow {
    Go,
    Stop,
    Wait,
}

/// Interleaved stereo `f32` music shared between the control, worker and audio threads.
pub(crate) struct MusicBuffer {
    chunks: Box<[AtomicPtr<Chunk>]>,
    shift: u32,
    sample_rate: AtomicU32,
    /// BASS frame number of buffer frame 0 (non-zero for a stretch that starts inside the track).
    origin_frame: AtomicUsize,
    pub state: StreamState,
    /// Readers inside a [`ReadGuard`].
    readers: AtomicU32,
    window: Option<Window>,
    /// Missing source reads (see [`MusicBuffer::frame`]), counted into the counter bound at install (its own
    /// until then). The mutex is taken only on a miss, never on the present-chunk path.
    missing_reads: AtomicU64,
    /// The engine's counter, bound once at install: the audio thread reads it without a lock.
    missing_bound: std::sync::OnceLock<Arc<AtomicU64>>,
    /// A virtual track holds no chunks by design: its reads are silence on purpose, never missing frames.
    silent_by_design: AtomicBool,
    /// The worker is to let go of the song's file ([`Bytes::close_file`]).
    close_file: AtomicBool,
}

impl Drop for MusicBuffer {
    fn drop(&mut self) {
        for slot in self.chunks.iter_mut() {
            let p = *slot.get_mut();
            if !p.is_null() {
                // SAFETY: made by `Box::into_raw` in `publish`, and no one else can reach it: we are the last owner.
                drop(unsafe { Box::from_raw(p) });
            }
        }
    }
}

impl MusicBuffer {
    /// A buffer that keeps every chunk.
    pub fn new(shift: u32, slots: usize, sample_rate: u32) -> Arc<Self> {
        Self::build(shift, slots, sample_rate, None)
    }

    /// A windowed buffer. `home_chunk` is where the load starts (kept decoded for restarts), `playhead` the frame the
    /// music is at until the sound thread reports.
    fn new_windowed(shift: u32, slots: usize, rate: u32, cfg: WindowCfg, home_chunk: usize, playhead: usize) -> Arc<Self> {
        let window = Window {
            behind: chunks_of(cfg.behind_ms, rate, shift),
            ahead: chunks_of(cfg.ahead_ms, rate, shift),
            pin_len: chunks_of(PIN_MS, rate, shift).max(1),
            urgent_len: chunks_of(URGENT_MS, rate, shift).max(1),
            skip: chunks_of(SKIP_MS, rate, shift),
            playhead: AtomicUsize::new(playhead),
            last_hint: AtomicUsize::new(usize::MAX),
            first_chunk: home_chunk,
            pins: Mutex::new(Pins { home: home_chunk, recent: [usize::MAX; RECENT_PINS] }),
            high_water: AtomicUsize::new(0),
            seek_gen: AtomicU64::new(0),
            failed: Mutex::new(Vec::new()),
        };
        Self::build(shift, slots, rate, Some(window))
    }

    fn build(shift: u32, slots: usize, sample_rate: u32, window: Option<Window>) -> Arc<Self> {
        let mut chunks = Vec::with_capacity(slots);
        chunks.resize_with(slots, || AtomicPtr::new(null_mut()));
        Arc::new(Self {
            chunks: chunks.into_boxed_slice(),
            shift,
            sample_rate: AtomicU32::new(sample_rate),
            origin_frame: AtomicUsize::new(0),
            state: StreamState::new(),
            readers: AtomicU32::new(0),
            window,
            missing_reads: AtomicU64::new(0),
            missing_bound: std::sync::OnceLock::new(),
            silent_by_design: AtomicBool::new(false),
            close_file: AtomicBool::new(false),
        })
    }

    pub fn close_file(&self) {
        self.close_file.store(true, Ordering::Release);
        self.state.ping();
    }

    #[inline]
    pub fn sample_rate(&self) -> u32 {
        self.sample_rate.load(Ordering::Relaxed)
    }

    /// First frame past the end of the track: `usize::MAX` while the length is not known.
    #[inline]
    pub fn end_frame(&self) -> usize {
        self.state.total_frames.load(Ordering::Relaxed)
    }

    pub fn origin_frame(&self) -> usize {
        self.origin_frame.load(Ordering::Acquire)
    }

    #[inline]
    pub(crate) fn chunk_frames(&self) -> usize {
        1usize << self.shift
    }

    /// Enters a read section: chunks read inside it stay valid until the guard is dropped.
    #[inline]
    pub fn read_guard(&self) -> ReadGuard<'_> {
        self.readers.fetch_add(1, Ordering::SeqCst);
        fence(Ordering::SeqCst);
        ReadGuard(self)
    }

    /// The finished chunk `i` as a slice, for block readers that resolve a chunk once per run instead of per
    /// frame. Same guard rules as [`chunk`](Self::chunk): on a windowed buffer only inside a [`ReadGuard`], and
    /// the slice must not be kept past it.
    #[inline]
    pub(crate) fn chunk_slice(&self, i: usize) -> Option<&[f32]> {
        self.chunk(i)
    }

    /// The finished chunk `i`, if it is there. On a windowed buffer only inside a [`ReadGuard`].
    #[inline]
    fn chunk(&self, i: usize) -> Option<&[f32]> {
        let p = self.chunks.get(i)?.load(Ordering::Acquire);
        if p.is_null() || (self.window.is_some() && self.readers.load(Ordering::Relaxed) == 0) {
            return None;
        }
        // SAFETY: `p` was made by `Box::into_raw` and a chunk of a whole buffer is freed only with the buffer. A
        // windowed buffer frees a chunk only after taking it out of its slot and seeing no reader (module comment),
        // and this reader is inside a guard (checked above), so the box outlives every use of the slice by the caller.
        Some(unsafe { &(&*p).0[..] })
    }

    pub fn has_chunk(&self, i: usize) -> bool {
        self.chunks.get(i).is_some_and(|c| !c.load(Ordering::Acquire).is_null())
    }

    /// One frame (silence outside the track, in a chunk not there yet, or past the table). A missing chunk
    /// counts one missing source read (the resampler's taps read separately, up to four per output frame);
    /// frames past a present chunk or past the known track end are end padding and do not count.
    #[inline]
    pub fn frame(&self, idx: isize) -> (f32, f32) {
        if idx < 0 {
            return (0.0, 0.0);
        }
        let idx = idx as usize;
        let within = idx & (self.chunk_frames() - 1);
        match self.chunk(idx >> self.shift) {
            Some(c) if within * 2 + 1 < c.len() => (c[within * 2], c[within * 2 + 1]),
            Some(_) => (0.0, 0.0),
            None => {
                self.note_missing(idx);
                (0.0, 0.0)
            }
        }
    }

    /// Four frames `first..first + 4` as eight interleaved values, when they sit in one finished chunk.
    /// Kept for the tests that compare the block reader against per-frame reads; playback resolves the
    /// chunk slice once per run through [`chunk_slice`](Self::chunk_slice) instead.
    ///
    /// `None` also where the four frames cross a chunk boundary while every frame exists, so a `window4` miss is
    /// not counted here: every sound-thread caller falls back to [`MusicBuffer::frame`], which counts the frames
    /// that really are missing (and only those).
    #[cfg(test)]
    #[inline]
    pub fn window4(&self, first: usize) -> Option<&[f32]> {
        let within = first & (self.chunk_frames() - 1);
        self.chunk(first >> self.shift)?.get(within * 2..within * 2 + 8)
    }

    /// Source reads asked for so far whose chunk was not there (see [`MusicBuffer::frame`]). Installed
    /// buffers count into the engine's counter, so this reads the bound counter either way.
    #[cfg(test)]
    pub fn missing_reads(&self) -> u64 {
        self.missing_bound.get().map_or(&self.missing_reads, |c| &**c).load(Ordering::Relaxed)
    }

    /// Binds this buffer's missing-read counting to the engine's counter (done at install, before the sound
    /// thread can read the buffer). A buffer that is never installed counts into its own counter.
    pub fn bind_missing_counter(&self, counter: Arc<AtomicU64>) {
        let _ = self.missing_bound.set(counter);
    }

    #[inline]
    fn note_missing(&self, idx: usize) {
        if self.silent_by_design.load(Ordering::Relaxed) {
            return;
        }
        // End padding is not missing: a tap past the known track end (the resampler reads a few frames past
        // the last one, e.g. at a chunk boundary right after the final frame) is silence by design.
        if self.state.total_frames().is_some_and(|t| idx >= t) {
            return;
        }
        self.missing_bound.get().map_or(&self.missing_reads, |c| &**c).fetch_add(1, Ordering::Relaxed);
    }

    /// Frames in the track: exact once done; before that, what the decode has reached.
    pub fn frames_so_far(&self) -> usize {
        if let Some(t) = self.state.total_frames() {
            return t;
        }
        if let Some(w) = &self.window {
            return w.high_water.load(Ordering::Relaxed);
        }
        let mut n = 0;
        while self.has_chunk(n) {
            n += 1;
        }
        n * self.chunk_frames()
    }

    fn publish(&self, i: usize, data: Box<[f32]>) {
        let Some(slot) = self.chunks.get(i) else { return };
        let p = Box::into_raw(Box::new(Chunk(data)));
        match slot.compare_exchange(null_mut(), p, Ordering::AcqRel, Ordering::Acquire) {
            Ok(_) => {
                if let Some(w) = &self.window {
                    w.high_water.fetch_max((i + 1) << self.shift, Ordering::Relaxed);
                }
                self.state.ping();
            }
            // Already there (a decode that ran over a kept chunk): the same samples, so the new box is not needed.
            // SAFETY: made just above and never shared.
            Err(_) => drop(unsafe { Box::from_raw(p) }),
        }
    }

    /// Blocks until every chunk of `range` is there (or the load is over). See [`StreamState::wait`].
    fn wait_chunks(&self, range: Range<usize>, cancel: &dyn Fn() -> bool) -> Result<(), AudioError> {
        self.state.wait(&|| range.clone().all(|i| self.has_chunk(i)), cancel)
    }

    /// Whether the track in the buffer is fully decoded (for a windowed buffer: its length is known and the first
    /// decode is over; chunks outside the window are made when they are needed).
    pub fn is_complete(&self) -> bool {
        self.state.is_done() && self.state.error().is_none()
    }

    // ---- the window ----

    /// The sound thread reports where the music is (buffer frame of the next frame it renders).
    #[inline]
    pub fn set_playhead_ms(&self, raw_ms: f64) {
        if let Some(w) = &self.window {
            let frame = (raw_ms.max(0.0) * f64::from(self.sample_rate()) / 1000.0) as usize;
            w.playhead.store(frame, Ordering::Relaxed);
        }
    }

    fn playhead_chunk(&self, w: &Window) -> usize {
        w.playhead.load(Ordering::Relaxed) >> self.shift
    }

    fn desired(&self, w: &Window) -> Desired {
        let pc = self.playhead_chunk(w);
        let pins = w.pins.lock().unwrap_or_else(|e| e.into_inner());
        let mut out = [(0, 0); PINNED];
        let hint = w.last_hint.load(Ordering::Relaxed);
        for (slot, c) in out.iter_mut().zip(std::iter::once(pins.home).chain(pins.recent).chain(std::iter::once(hint))) {
            if c != usize::MAX {
                // the chunk before a place too: the interpolation reads a frame back
                *slot = (c.saturating_sub(1), c.saturating_add(w.pin_len));
            }
        }
        Desired { lo: pc.saturating_sub(w.behind), hi: pc.saturating_add(w.ahead), pins: out }
    }

    /// Chunks that can hold audio: up to the end of the track once its length is known.
    fn chunk_limit(&self) -> usize {
        let slots = self.chunks.len();
        match self.state.total_frames() {
            Some(t) => t.div_ceil(self.chunk_frames()).min(slots),
            None => slots,
        }
    }

    /// The chunk to make next and whether it is urgent (at the playhead or the last seek target): the playhead's
    /// first, then the lowest missing one of what the window and the pins want.
    fn next_missing(&self) -> Option<(usize, bool)> {
        let w = self.window.as_ref()?;
        let limit = self.chunk_limit();
        // A chunk that failed to decode at the current seek generation stays missing (it plays as
        // silence) until the next seek, instead of being retried in a loop.
        let generation = w.seek_gen.load(Ordering::Relaxed);
        let failed: Vec<usize> = {
            let f = w.failed.lock().unwrap_or_else(|e| e.into_inner());
            f.iter().filter(|&&(_, g)| g == generation).map(|&(c, _)| c).collect()
        };
        let missing = |i: usize| i < limit && !failed.contains(&i) && !self.has_chunk(i);
        let pc = self.playhead_chunk(w);
        let hint = w.last_hint.load(Ordering::Relaxed);
        for base in [pc, hint] {
            if base == usize::MAX {
                continue;
            }
            for i in base.saturating_sub(1)..base.saturating_add(w.urgent_len) {
                if missing(i) {
                    return Some((i, true));
                }
            }
        }
        let d = self.desired(w);
        for i in d.lo..=d.hi.min(limit.saturating_sub(1)) {
            if missing(i) {
                return Some((i, false));
            }
        }
        for &(a, b) in &d.pins {
            if let Some(i) = (a..b).find(|&i| missing(i)) {
                return Some((i, false));
            }
        }
        None
    }

    /// A rewind can ask for the very chunk the last decode started on, long after it
    /// was played and evicted. Only a repeat within the same seek calls for a delay.
    fn retrying(&self, chunk: usize, generation: u64) -> bool {
        self.window.as_ref().is_some_and(|w| w.seek_gen.load(Ordering::Relaxed) == generation)
            && self.next_missing().is_some_and(|(again, _)| again == chunk)
    }

    /// Whether `chunk` failed to decode at the current seek generation (see `next_missing`).
    fn failed_now(&self, chunk: usize) -> bool {
        let Some(w) = &self.window else { return false };
        let generation = w.seek_gen.load(Ordering::Relaxed);
        w.failed.lock().unwrap_or_else(|e| e.into_inner()).iter().any(|&(c, g)| c == chunk && g == generation)
    }

    /// Records that the decode starting at generation `generation` could not make `chunk`.
    fn mark_failed(&self, chunk: usize, generation: u64) {
        if let Some(w) = &self.window {
            let mut f = w.failed.lock().unwrap_or_else(|e| e.into_inner());
            f.retain(|&(c, _)| c != chunk);
            f.push((chunk, generation));
        }
    }

    /// Drops failure marks for chunks that are there now (a retry succeeded).
    fn clear_failed_present(&self) {
        if let Some(w) = &self.window {
            w.failed.lock().unwrap_or_else(|e| e.into_inner()).retain(|&(c, _)| !self.has_chunk(c));
        }
    }

    /// Drops failure marks at and past `from` (the track turned out to end there).
    fn clear_failed_from(&self, from: usize) {
        if let Some(w) = &self.window {
            w.failed.lock().unwrap_or_else(|e| e.into_inner()).retain(|&(c, _)| c < from);
        }
    }

    /// Whether every chunk of `need` that is missing failed at the current seek generation: a seek there
    /// has done its retry and need not wait any longer.
    fn need_all_failed(&self, need: &Range<usize>) -> bool {
        let mut any = false;
        for i in need.clone() {
            if !self.has_chunk(i) {
                any = true;
                if !self.failed_now(i) {
                    return false;
                }
            }
        }
        any
    }

    /// Takes the chunks the window no longer wants out of their slots and frees those nobody can still be reading.
    #[allow(clippy::vec_box)] // the boxes are the point: a reader may be reading through the pointer
    fn service(&self, retired: &mut Vec<Box<Chunk>>) {
        let Some(w) = &self.window else { return };
        let d = self.desired(w);
        let top = ((w.high_water.load(Ordering::Relaxed) >> self.shift) + 1).min(self.chunks.len());
        for (i, slot) in self.chunks[..top].iter().enumerate() {
            if !d.contains(i) && !slot.load(Ordering::Relaxed).is_null() {
                let p = slot.swap(null_mut(), Ordering::SeqCst);
                if !p.is_null() {
                    // SAFETY: made by `Box::into_raw`; the swap made this thread its only owner. Readers that loaded
                    // the pointer before the swap are covered by `retired` (freed only when `readers == 0`).
                    retired.push(unsafe { Box::from_raw(p) });
                }
            }
        }
        if !retired.is_empty() {
            fence(Ordering::SeqCst);
            if self.readers.load(Ordering::SeqCst) == 0 {
                retired.clear();
            }
        }
    }

    /// What a running decode that is about to make chunk `nxt` should do.
    #[allow(clippy::vec_box)] // see `service`
    fn flow(&self, nxt: usize, retired: &mut Vec<Box<Chunk>>) -> Flow {
        self.service(retired);
        let Some(w) = &self.window else { return Flow::Go };
        if nxt >= self.chunk_limit() {
            return Flow::Go;
        }
        let wanted = self.desired(w).contains(nxt);
        match self.next_missing() {
            None if wanted => Flow::Go,
            None => Flow::Wait,
            Some((m, _)) if m >= nxt && m - nxt <= w.skip => Flow::Go,
            Some((_, true)) => Flow::Stop,
            Some(_) if wanted => Flow::Go,
            Some(_) => Flow::Stop,
        }
    }

    /// Called by the control thread before it sends a seek to `raw_ms` (music position, ms). Remembers the target so
    /// that the worker makes it first and keeps it, and waits a little (at most [`SEEK_WAIT`]) until the audio
    /// around it is decoded, which is at once when the target is inside the window.
    pub fn prepare_seek(&self, raw_ms: f64) {
        let Some(w) = &self.window else { return };
        let rate = self.sample_rate();
        if rate == 0 || !raw_ms.is_finite() || raw_ms < 0.0 {
            return;
        }
        let frame = (raw_ms * f64::from(rate) / 1000.0) as usize;
        if frame >= self.end_frame() {
            return;
        }
        let c = frame >> self.shift;
        let pc = self.playhead_chunk(w);
        if c + w.behind < pc || c > pc.saturating_add(w.ahead) {
            let mut pins = w.pins.lock().unwrap_or_else(|e| e.into_inner());
            if pins.home != c && !pins.recent.contains(&c) {
                pins.recent.rotate_right(1);
                pins.recent[0] = c;
            }
        }
        // A new seek: chunks that failed to decode become worth one more attempt.
        w.seek_gen.fetch_add(1, Ordering::Relaxed);
        w.last_hint.store(c, Ordering::Relaxed);
        // The interpolation reads a frame before and two after the position; the stretcher a little more.
        let need = (frame.saturating_sub(2) >> self.shift)..(c + 2).min(self.chunk_limit()).max(c + 1);
        if need.clone().all(|i| self.has_chunk(i)) {
            return;
        }
        // Before the first decode is over, a chunk before its start cannot come: the caller's gate waits for it.
        if !self.state.is_done() && c < w.first_chunk {
            return;
        }
        self.state.ping();
        let deadline = Instant::now() + SEEK_WAIT;
        // Stop waiting when the load itself failed, or when every missing chunk around the target has
        // just failed again (it will play as silence until a later seek).
        while !need.clone().all(|i| self.has_chunk(i)) && Instant::now() < deadline && !self.state.load_failed() && !self.need_all_failed(&need) {
            self.state.nap(1);
        }
    }

    /// The worker has nothing left to make for the playhead (tests).
    #[cfg(test)]
    pub(crate) fn settled(&self) -> bool {
        self.state.is_done() && self.next_missing().is_none()
    }

    /// Chunks held right now (tests, diagnostics).
    #[cfg(test)]
    pub(crate) fn resident_chunks(&self) -> usize {
        self.chunks.iter().filter(|c| !c.load(Ordering::Acquire).is_null()).count()
    }
}

/// Cuts decoded frames into chunks and publishes each full one the buffer wants.
pub(crate) struct ChunkWriter<'a> {
    buf: &'a MusicBuffer,
    /// BASS frame number of buffer frame 0, once known.
    origin: Option<usize>,
    acc: Vec<f32>,
    acc_chunk: usize,
    /// Buffer frame the next one is.
    next: usize,
    started: bool,
}

impl<'a> ChunkWriter<'a> {
    /// `origin`: the frame number buffer frame 0 is (`Some(0)` for a whole track; `None` for a stretch that starts
    /// wherever the decode lands, which the first write then tells).
    pub fn new(buf: &'a MusicBuffer, origin: Option<usize>) -> Self {
        Self { buf, origin, acc: Vec::new(), acc_chunk: 0, next: 0, started: false }
    }

    /// Chunk the next frame goes into.
    fn next_chunk(&self) -> usize {
        self.next >> self.buf.shift
    }

    /// Takes interleaved `data`, the first frame of it being track frame `first_frame`. A decode that begins inside
    /// a chunk cannot complete it: the frames up to the next chunk boundary are dropped (a whole-track decode
    /// provides them).
    pub fn write(&mut self, first_frame: usize, mut data: &[f32]) {
        let origin = *self.origin.get_or_insert_with(|| {
            self.buf.origin_frame.store(first_frame, Ordering::Release);
            first_frame
        });
        let idx = first_frame.saturating_sub(origin);
        let cf = self.buf.chunk_frames();
        if !self.started {
            self.started = true;
            self.next = idx;
            let within = idx & (cf - 1);
            if within != 0 {
                let skip = (cf - within).min(data.len() / 2);
                data = &data[skip * 2..];
                self.next += skip;
            }
        }
        while !data.is_empty() {
            if self.acc.is_empty() {
                self.acc_chunk = self.next >> self.buf.shift;
                self.acc.reserve_exact(cf * 2);
            }
            let take = (cf * 2 - self.acc.len()).min(data.len());
            self.acc.extend_from_slice(&data[..take]);
            data = &data[take..];
            self.next += take / 2;
            if self.acc.len() == cf * 2 {
                self.emit();
            }
        }
    }

    /// A full or final chunk: published if the buffer wants it, else the memory is kept for the next one.
    fn emit(&mut self) {
        if self.wanted(self.acc_chunk) {
            let full = std::mem::take(&mut self.acc);
            self.buf.publish(self.acc_chunk, full.into_boxed_slice());
        } else {
            self.acc.clear();
        }
    }

    fn wanted(&self, i: usize) -> bool {
        self.buf.window.as_ref().is_none_or(|w| self.buf.desired(w).contains(i))
    }

    /// The decode is over. With `at_end` the partly filled last chunk is final and is published; without, it is
    /// dropped. Returns the frames in the buffer (relative to the origin).
    pub fn finish(&mut self, at_end: bool) -> usize {
        if at_end && !self.acc.is_empty() {
            self.emit();
        }
        self.acc = Vec::new();
        self.next
    }
}

/// How a load goes about it.
#[derive(Clone, Copy)]
pub(crate) struct Plan {
    pub gapless: bool,
    /// Where the stretch begins (`None`: the track from its first frame).
    pub start_ms: Option<f64>,
    /// Stop after this much audio (`None`: to the end of the track).
    pub max_ms: Option<f64>,
    pub shift: u32,
    /// What a streaming load keeps decoded (`None`: everything).
    pub window: Option<WindowCfg>,
}

/// A loaded (or loading) track.
pub(crate) struct Loaded {
    pub buffer: Arc<MusicBuffer>,
    pub info: ProbeInfo,
}

/// Decodes everything on this thread into a new buffer that keeps every chunk. `cancel` is asked between packets.
pub(crate) fn load_whole(bytes: &Bytes, plan: Plan, cancel: &dyn Fn() -> bool) -> Result<Loaded, AudioError> {
    // The sample rate is known from the first decoded frame; until then no chunk is read, so 0 is safe.
    let buf = MusicBuffer::new(plan.shift, MAX_CHUNKS, 0);
    let mut w = ChunkWriter::new(&buf, if plan.start_ms.is_some_and(|s| s > 0.0) { None } else { Some(0) });
    let meta = decode_into(bytes, plan.gapless, plan.start_ms, plan.max_ms, cancel, &mut |first, frames| {
        w.write(first, frames);
        true
    })?;
    buf.sample_rate.store(meta.sample_rate, Ordering::Relaxed);
    let total = w.finish(true);
    drop(w);
    buf.state.finish(total, None);
    let info = ProbeInfo {
        rate: meta.sample_rate,
        channels: meta.source_channels,
        delay: meta.encoder_delay_frames,
        frames: meta.container_frames,
        exact_frames: None,
    };
    Ok(Loaded { buffer: buf, info })
}

/// A virtual track (lazer: WorkingBeatmap.cs WorkingBeatmap.GetVirtualTrack): silence of `length_ms` from
/// `start_ms` on, bounded by `max_ms` when given. No chunk is ever made: a missing chunk reads as silence,
/// and the finished state already knows the exact length, so the clock runs over the whole stretch while
/// nothing is held in memory.
pub(crate) fn load_virtual(length_ms: f64, start_ms: f64, max_ms: Option<f64>, shift: u32) -> Loaded {
    const RATE: u32 = 44_100;
    let length_ms = if length_ms.is_finite() && length_ms > 0.0 { length_ms } else { 0.0 };
    let start_ms = if start_ms.is_finite() && start_ms > 0.0 { start_ms } else { 0.0 };
    let mut stretch_ms = (length_ms - start_ms).max(0.0);
    if let Some(max) = max_ms {
        stretch_ms = stretch_ms.min(if max.is_finite() && max > 0.0 { max } else { 0.0 });
    }
    let frames = (stretch_ms * f64::from(RATE) / 1000.0).round() as usize;
    // Past the chunk table a real track is dropped too (see `MAX_CHUNKS`).
    let frames = frames.min(MAX_CHUNKS.checked_shl(shift).unwrap_or(usize::MAX));
    let buf = MusicBuffer::new(shift, MAX_CHUNKS, RATE);
    // No chunk is ever made for a virtual track: its silence is by design, so its reads never count as missing.
    buf.silent_by_design.store(true, Ordering::Release);
    let start_frame = (start_ms * f64::from(RATE) / 1000.0).round() as usize;
    buf.origin_frame.store(start_frame, Ordering::Release);
    buf.state.finish(frames, None);
    let info = ProbeInfo { rate: RATE, channels: 2, delay: None, frames: Some(frames as u64), exact_frames: Some(frames as u64) };
    Loaded { buffer: buf, info }
}

/// What the first decode of the worker starts from.
struct FirstRun {
    gapless: bool,
    /// Where it seeks to (`None`: the front of the file).
    start_ms: Option<f64>,
    /// Buffer frame 0 is wherever it lands (a stretch).
    origin_unknown: bool,
    max_ms: Option<f64>,
    /// Stop the first decode once this buffer chunk is passed (`None`: decode to the end or `max_ms`). Only set
    /// with `exact_total`, never past the head the caller waits for.
    stop_chunk: Option<usize>,
    /// Kept frames of the whole track in gapless coordinates, when the probe proves the count
    /// ([`ProbeInfo::exact_frames`]); the length a stopped first decode finishes the load with.
    exact_total: Option<usize>,
}

/// The buffer-relative length of a load when the probe proved the track length (`exact_total`, in track frames):
/// the stretch from the origin, bounded by `max_ms` the way `decode_into` bounds it. Only used when the first
/// decode stopped at the window end, before the track's end was reached.
fn exact_buffer_total(buf: &MusicBuffer, exact_total: usize, max_ms: Option<f64>) -> usize {
    let mut total = exact_total.saturating_sub(buf.origin_frame());
    if let Some(m) = max_ms {
        total = total.min((m / 1000.0 * f64::from(buf.sample_rate())) as usize);
    }
    total
}

/// The worker of a windowed buffer: one decode from the load's start (to the end of the track, or only to the
/// window's end when the probe proved the length, which then ends the load with that length), then it follows the
/// playhead until nobody else holds the buffer.
fn window_worker(buf: Arc<MusicBuffer>, mut bytes: Bytes, first: FirstRun) {
    let nobody_else = || Arc::strong_count(&buf) <= 1;

    let mut w = ChunkWriter::new(&buf, if first.origin_unknown { None } else { Some(0) });
    let mut stopped_early = false;
    let res = decode_into(&bytes, first.gapless, first.start_ms, first.max_ms, &nobody_else, &mut |at, frames| {
        w.write(at, frames);
        // Stop once the kept window (and the head the caller waits for) is decoded: the rest of the track is the
        // follow loop's, made on demand. The partly filled chunk past the stop is dropped by `finish(false)`.
        if first.stop_chunk.is_some_and(|s| w.next_chunk() > s) {
            stopped_early = true;
            return false;
        }
        true
    });
    match res {
        Ok(_) if stopped_early => {
            w.finish(false);
            let total = exact_buffer_total(&buf, first.exact_total.expect("a stop only with a proven length"), first.max_ms);
            buf.state.finish(total, None);
        }
        Ok(_) => {
            let total = w.finish(true);
            buf.state.finish(total, None);
        }
        Err(e) => {
            let quiet = nobody_else();
            w.finish(false);
            buf.state.finish(0, if quiet { None } else { Some(e.to_string()) });
            return;
        }
    }
    drop(w);

    let rate = f64::from(buf.sample_rate().max(1));
    let cf = buf.chunk_frames();
    #[allow(clippy::vec_box)] // see `MusicBuffer::service`
    let mut retired: Vec<Box<Chunk>> = Vec::new();
    loop {
        if nobody_else() {
            return;
        }
        if buf.close_file.swap(false, Ordering::Acquire)
            && let Err(e) = bytes.close_file()
            && !nobody_else()
        {
            buf.state.record_error(e.to_string());
        }
        buf.service(&mut retired);
        let Some((m, _)) = buf.next_missing() else {
            buf.state.nap(10);
            continue;
        };
        let track_frame = buf.origin_frame() + m * cf;
        let start_ms = (track_frame > 0).then(|| track_frame as f64 * 1000.0 / rate);
        // Seek generation this attempt belongs to: a failure is marked with it, so only a later seek
        // (which bumps the generation) makes the chunk worth retrying.
        let gen_at_start = buf.window.as_ref().map_or(0, |w| w.seek_gen.load(Ordering::Relaxed));
        let mut w = ChunkWriter::new(&buf, Some(buf.origin_frame()));
        let mut stopped = false;
        let mut last_checked = usize::MAX;
        let res = decode_into(&bytes, first.gapless, start_ms, None, &nobody_else, &mut |at, frames| {
            w.write(at, frames);
            loop {
                let nxt = w.next_chunk();
                if nobody_else() || buf.close_file.load(Ordering::Acquire) {
                    stopped = true;
                    return false;
                }
                if nxt == last_checked {
                    return true;
                }
                match buf.flow(nxt, &mut retired) {
                    Flow::Go => {
                        last_checked = nxt;
                        return true;
                    }
                    Flow::Stop => {
                        stopped = true;
                        return false;
                    }
                    Flow::Wait => buf.state.nap(5),
                }
            }
        });
        match res {
            Ok(_) => {
                let reached = w.finish(!stopped);
                // A decode that ran to the end of the track measured the length: if the load finished on a
                // probe-derived length, this corrects it at the tail (whole tracks only: a stretch's decode past
                // its bound says nothing about the stretch).
                if !stopped && first.max_ms.is_none() && !first.origin_unknown {
                    buf.state.correct_total(reached);
                }
                buf.clear_failed_present();
            }
            Err(e) => {
                // A chunk past the end of the track: the finished length overestimated it (a probe count).
                // The tail past the real end is silence; that is not a decode failure worth poisoning the load.
                // The worker lives on: a later seek back into real audio must still be filled.
                if e.to_string().contains("beyond the end") {
                    drop(w);
                    // Correct the length now, or the phantom chunk is retried for ever: nothing measured
                    // it, because the final real chunk was already there (or was made with `stopped`) and
                    // no decode ran on to measure the end. The chunk before the phantom is present and
                    // full, so the track ends exactly at the phantom chunk's first frame.
                    if first.max_ms.is_none() && !first.origin_unknown && (m == 0 || buf.has_chunk(m - 1)) {
                        buf.state.correct_total(m * cf);
                    }
                    buf.clear_failed_from(m);
                    buf.state.nap(50);
                    continue;
                }
                // A damaged region: record the error once (the load's error path, `music_progress`), play
                // the chunk as silence (it stays missing), and live on: the next seek into it retries.
                let failed_chunk = w.next_chunk().max(m);
                drop(w);
                if !nobody_else() {
                    buf.state.record_error(e.to_string());
                }
                buf.mark_failed(failed_chunk, gen_at_start);
                continue;
            }
        }
        drop(w);
        // A decoder that keeps failing on the same chunk must not spin.
        buf.state.nap_if(20, || buf.retrying(m, gen_at_start));
    }
}

/// Starts the worker of a windowed buffer and returns when the head (`head_ms` of audio from the start, rounded up to
/// whole chunks) is ready. The worker decodes the track once from the start (or `max_ms`), keeping what the window
/// wants — to the end of the track, or only to the window's end (never before the head) when the probe proves the
/// exact length — ends the load as complete (the length is then exact), and goes on following the playhead. It stops
/// by itself when nobody else holds the buffer.
///
/// - `start_ms == None`: the decode starts at the first frame.
/// - A start deeper in a track (`stretch == false`): the decode seeks to the chunk that holds it; the chunks before
///   come when the window or a seek wants them.
/// - `stretch == true`: the buffer holds only the stretch from the start (buffer frame 0 is where the decode lands).
///
/// A file whose rate cannot be read before decoding is loaded whole on this thread.
pub(crate) fn load_streaming(
    bytes: &Bytes,
    plan: Plan,
    stretch: bool,
    head_ms: f64,
    cancel: &dyn Fn() -> bool,
) -> Result<Loaded, AudioError> {
    let info = probe_info(bytes)?;
    if info.rate == 0 {
        return load_whole(bytes, plan, cancel);
    }
    let rate = f64::from(info.rate);
    let cf = 1usize << plan.shift;
    // Table sized from the container's frame count (an upper bound on the frames this buffer can hold, plus
    // slack for the gapless trims the count may still include) instead of always the maximum: a 3-minute track
    // needs a few hundred slots, not 16384. Unknown counts keep the maximum table.
    let slots = match plan.max_ms {
        Some(m) => (((m / 1000.0 * rate) as usize) >> plan.shift).saturating_add(3).min(MAX_CHUNKS),
        None => match info.frames {
            Some(f) => ((f as usize).div_ceil(cf).saturating_add(16)).clamp(64, MAX_CHUNKS),
            None => MAX_CHUNKS,
        },
    };
    let wanted = plan.start_ms.filter(|s| *s > 0.0);
    let start_frame = match (wanted, stretch) {
        (Some(ms), false) => (ms * rate / 1000.0).round() as usize,
        _ => 0,
    };
    let first_chunk = start_frame >> plan.shift;
    // Without gapless trimming a decode that seeks counts its frames from the container's own timeline (which
    // includes the encoder delay), not from where a decode from the front puts them: such a load decodes from the
    // front and keeps everything, so no later decode has to seek.
    let seekable = plan.gapless;
    let cfg = if seekable { plan.window.unwrap_or(WindowCfg::unbounded()) } else { WindowCfg::unbounded() };
    let buf = MusicBuffer::new_windowed(plan.shift, slots, info.rate, cfg, first_chunk, start_frame);

    let first_start = match (stretch, first_chunk) {
        (true, _) => wanted,
        (false, 0) => None,
        (false, _) if !seekable => None,
        (false, c) => Some((c * cf) as f64 * 1000.0 / rate),
    };
    // When the probe proves the kept length (gapless coordinates only) and the window is finite, the first decode
    // stops at the end of what the window keeps — plus the head this call waits for, never less — and finishes the
    // load with the proven length; the follow loop makes the rest on demand. Without a proven length (an untagged
    // MP3, a container that says nothing) the first decode runs to the end and learns it, as before.
    let exact_total = if plan.gapless { info.exact_frames.map(|f| f as usize) } else { None };
    let end_frame = start_frame + (head_ms.max(0.0) / 1000.0 * rate).ceil() as usize;
    // A bounded stretch (a preview) keeps its full first decode: only that measures a file that ends before
    // its header says, and no later run corrects a stretch's length.
    let stop_chunk = (exact_total.is_some() && cfg.ahead_ms.is_finite() && plan.max_ms.is_none()).then(|| {
        let window_hi = first_chunk.saturating_add(chunks_of(cfg.ahead_ms, info.rate, plan.shift));
        window_hi.max(end_frame >> plan.shift)
    });
    let run = FirstRun {
        gapless: plan.gapless,
        start_ms: first_start,
        origin_unknown: stretch && wanted.is_some(),
        max_ms: plan.max_ms,
        stop_chunk,
        exact_total,
    };
    let (wbuf, wbytes) = (Arc::clone(&buf), bytes.clone());
    std::thread::Builder::new()
        .name("osu-audio-decode".into())
        .spawn(move || window_worker(wbuf, wbytes, run))
        .map_err(|e| AudioError::Decode(format!("cannot start the decode thread: {e}")))?;

    buf.wait_chunks(first_chunk..(end_frame >> plan.shift) + 1, cancel)?;
    Ok(Loaded { buffer: buf, info })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::decode::decode_audio_bytes;
    use std::time::Instant;

    const SHIFT: u32 = 10; // 1024-frame chunks: many boundaries in a short test file

    /// MP3 and OGG fixtures: three LAME/Xing/no-tag MP3s, and lazer's own test sample in both formats.
    fn files() -> Vec<(String, Vec<u8>)> {
        let mut v = Vec::new();
        for n in ["gap_info_cbr.mp3", "gap_xing_vbr.mp3", "gap_no_tag.mp3"] {
            v.push((n.to_string(), std::fs::read(format!("{}/tests/data/{n}", crate::manifest_dir().display())).unwrap()));
        }
        for n in ["test-sample.mp3", "test-sample.ogg"] {
            let p = crate::manifest_dir().join("../../reference/upstream/osu/osu.Game.Tests/Resources/Samples").join(n);
            v.push((n.to_string(), std::fs::read(&p).unwrap_or_else(|e| panic!("{}: {e}", p.display()))));
        }
        v
    }

    fn wait_done(buf: &MusicBuffer) {
        let t = Instant::now();
        while !buf.state.is_done() {
            assert!(t.elapsed() < Duration::from_secs(20), "the worker did not finish");
            std::thread::sleep(Duration::from_millis(1));
        }
        assert_eq!(buf.state.error(), None);
        // An unbounded window fills up behind the first decode too.
        let last = buf.state.total_frames().unwrap_or(0).div_ceil(buf.chunk_frames());
        while !(0..last).all(|i| buf.has_chunk(i)) {
            assert!(t.elapsed() < Duration::from_secs(20), "the worker did not make every chunk");
            std::thread::sleep(Duration::from_millis(1));
        }
    }

    /// Every frame of a finished buffer, as bits.
    fn bits(buf: &MusicBuffer) -> Vec<u32> {
        let _g = buf.read_guard();
        let n = buf.state.total_frames().expect("finished");
        (0..n as isize)
            .flat_map(|i| {
                let (l, r) = buf.frame(i);
                [l.to_bits(), r.to_bits()]
            })
            .collect()
    }

    fn full_bits(bytes: &[u8], gapless: bool) -> Vec<u32> {
        decode_audio_bytes(bytes.to_vec(), gapless).unwrap().samples.iter().map(|s| s.to_bits()).collect()
    }

    fn plan(gapless: bool, start_ms: Option<f64>) -> Plan {
        Plan { gapless, start_ms, max_ms: None, shift: SHIFT, window: None }
    }

    #[test]
    fn whole_load_in_chunks_equals_the_full_decode_bit_for_bit() {
        for (name, bytes) in files() {
            for gapless in [true, false] {
                let l = load_whole(&Bytes::new(bytes.clone()), plan(gapless, None), &|| false).unwrap();
                assert_eq!(bits(&l.buffer), full_bits(&bytes, gapless), "{name} gapless={gapless}");
            }
        }
    }

    #[test]
    fn streamed_load_equals_the_full_decode_bit_for_bit() {
        // Starts: the beginning (one worker), and deeper in (head by seek here, worker from the front in parallel).
        for (name, bytes) in files() {
            let full = full_bits(&bytes, true);
            let frames = full.len() / 2;
            for start_frame in [0usize, 700, 3_000, frames / 2, frames - 100] {
                let start_ms = start_frame as f64 * 1000.0 / 44_100.0;
                for _ in 0..3 {
                    let l = load_streaming(&Bytes::new(bytes.clone()), plan(true, Some(start_ms)), false, 100.0, &|| false).unwrap();
                    wait_done(&l.buffer);
                    assert_eq!(bits(&l.buffer), full, "{name} streamed from {start_ms:.1} ms");
                }
            }
        }
    }

    #[test]
    fn a_head_decoded_by_seek_is_the_same_samples_as_the_full_decode() {
        // What the head thread of a streamed load makes, checked on every frame to the end of the file.
        for (name, bytes) in files() {
            let full = full_bits(&bytes, true);
            let b = Bytes::new(bytes.clone());
            let rate = crate::decode::probe_info(&b).unwrap().rate;
            let frames = full.len() / 2;
            for start_frame in [11_025usize, 30_870, frames / 2] {
                let start_ms = start_frame as f64 * 1000.0 / f64::from(rate);
                let mut got: Vec<u32> = Vec::new();
                let mut first = None;
                decode_into(&b, true, Some(start_ms), None, &|| false, &mut |f, s| {
                    first.get_or_insert(f);
                    got.extend(s.iter().map(|x| x.to_bits()));
                    true
                })
                .unwrap();
                let first = first.unwrap();
                assert_eq!(first, start_frame, "{name}: lands on the wanted frame");
                assert_eq!(got, full[first * 2..], "{name}: from {start_frame}");
            }
        }
    }

    /// A song streamed from its file plays the same samples as from memory (the load, seeks past the window, after a delete and after
    /// `close_file`); no other program is kept from deleting the file, and `close_file` frees its folder.
    #[test]
    fn a_song_streamed_from_its_file_is_the_song_in_memory() {
        let dir = tempfile::tempdir().unwrap();
        for (n, (name, bytes)) in files().into_iter().enumerate() {
            let folder = dir.path().join(format!("set {n}"));
            std::fs::create_dir(&folder).unwrap();
            let path = folder.join("song");
            std::fs::write(&path, &bytes).unwrap();
            let (a, b) = (Bytes::new(bytes), Bytes::stream(std::fs::File::open(&path).unwrap()).unwrap());
            assert_eq!(a.len(), b.len());
            for start in [None, Some(300.0), Some(1100.0)] {
                let decode = |b: &Bytes| {
                    let mut out = Vec::new();
                    let r = decode_into(b, true, start, None, &|| false, &mut |at, s| {
                        out.extend(s.iter().map(|s| (at, s.to_bits())));
                        true
                    });
                    (out, r.map(|m| (m.first_frame, m.frames)).map_err(|e| e.to_string()))
                };
                assert_eq!(decode(&a), decode(&b), "{name} from {start:?}");
            }
            let rate = probe_info(&a).unwrap().rate;
            let load = |b: &Bytes| load_streaming(b, window_plan(true, None, rate), false, 50.0, &|| false).unwrap().buffer;
            let (x, y) = (load(&a), load(&b));
            let file = b.open_file();
            drop((a, b));
            let same = |ms: f64| {
                let at = (ms * f64::from(rate) / 1000.0) as isize;
                for buf in [&x, &y] {
                    buf.set_playhead_ms(ms);
                    buf.prepare_seek(ms);
                }
                if (at as usize) < y.end_frame() {
                    assert!(y.has_chunk(at as usize >> SHIFT), "{name} at {ms} ms is not decoded");
                }
                let (_gx, _gy) = (x.read_guard(), y.read_guard());
                for i in at..at + 512 {
                    assert_eq!(x.frame(i), y.frame(i), "{name} at {ms} ms, frame {i}");
                }
            };
            for ms in [0.0, 900.0, 200.0] {
                same(ms);
            }
            if n % 2 == 0 {
                std::fs::remove_file(&path).unwrap();
                same(950.0);
            }
            assert!(file.upgrade().is_some(), "{name} is streamed");
            y.close_file();
            let deadline = Instant::now() + Duration::from_secs(10);
            while file.upgrade().is_some() {
                assert!(Instant::now() < deadline, "{name}: the song's file is still open");
                std::thread::sleep(Duration::from_millis(2));
            }
            std::fs::rename(&folder, dir.path().join(format!("moved {n}"))).unwrap();
            for ms in [100.0, 1000.0, 0.0] {
                same(ms);
            }
        }
    }

    /// A decode that has made what the window wants waits with the file open: `close_file` reaches it there too.
    #[test]
    fn a_waiting_decode_lets_go_of_the_songs_file() {
        let file = tempfile::NamedTempFile::new().unwrap();
        std::fs::write(file.path(), wav_claiming(20 * 44_100, 20 * 44_100)).unwrap();
        let song = Bytes::stream(std::fs::File::open(file.path()).unwrap()).unwrap();
        let plan = Plan { gapless: true, start_ms: None, max_ms: None, shift: WINDOW_SHIFT, window: Some(WindowCfg::PLAY) };
        let buf = load_streaming(&song, plan, false, 50.0, &|| false).unwrap().buffer;
        let open = song.open_file();
        drop(song);
        buf.set_playhead_ms(5000.0);
        let deadline = Instant::now() + Duration::from_secs(10);
        while !buf.settled() {
            assert!(Instant::now() < deadline, "the window never filled");
            std::thread::sleep(Duration::from_millis(1));
        }
        buf.close_file();
        while open.upgrade().is_some() {
            assert!(Instant::now() < deadline, "the song's file is still open");
            std::thread::sleep(Duration::from_millis(1));
        }
        buf.prepare_seek(18_000.0);
        assert!(buf.has_chunk((18 * 44_100) >> WINDOW_SHIFT), "it goes on from memory");
    }

    /// A file cut short while it plays is an error, never an early end of the song.
    #[test]
    fn a_file_that_gets_shorter_does_not_shorten_the_song() {
        let (_, bytes) = files().into_iter().max_by_key(|f| f.1.len()).unwrap();
        let file = tempfile::NamedTempFile::new().unwrap();
        std::fs::write(file.path(), &bytes).unwrap();
        let song = Bytes::stream(std::fs::File::open(file.path()).unwrap()).unwrap();
        std::fs::OpenOptions::new().write(true).open(file.path()).unwrap().set_len(bytes.len() as u64 / 2).unwrap();
        let r = decode_into(&song, true, None, None, &|| false, &mut |_, _| true);
        assert!(r.unwrap_err().to_string().contains("got shorter"));
        let mut copy = song.clone();
        assert!(copy.close_file().is_err());
        assert!(copy.open_file().upgrade().is_none(), "close_file releases the handle even on error");
    }

    /// Even if a streamed song is truncated before menu handoff, the worker closes the file handle and reports the error.
    #[test]
    fn worker_close_file_releases_handle_and_reports_error_after_truncation() {
        let file = tempfile::NamedTempFile::new().unwrap();
        let wav = wav_claiming(20 * 44_100, 20 * 44_100);
        std::fs::write(file.path(), &wav).unwrap();
        let song = Bytes::stream(std::fs::File::open(file.path()).unwrap()).unwrap();
        let plan = Plan { gapless: true, start_ms: None, max_ms: None, shift: WINDOW_SHIFT, window: Some(WindowCfg::PLAY) };
        let buf = load_streaming(&song, plan, false, 50.0, &|| false).unwrap().buffer;
        let open = song.open_file();
        drop(song);
        buf.set_playhead_ms(5000.0);
        let deadline = Instant::now() + Duration::from_secs(10);
        while !buf.settled() {
            assert!(Instant::now() < deadline, "the window never filled");
            std::thread::sleep(Duration::from_millis(1));
        }
        std::fs::OpenOptions::new().write(true).open(file.path()).unwrap().set_len(wav.len() as u64 / 2).unwrap();
        buf.close_file();
        while open.upgrade().is_some() {
            assert!(Instant::now() < deadline, "the song's file is still open after truncation");
            std::thread::sleep(Duration::from_millis(1));
        }
        // close_file drops the handle before the worker publishes its error.
        // The weak reference alone does not synchronise with record_error.
        while buf.state.error().is_none() {
            assert!(Instant::now() < deadline, "the worker never reported the truncation");
            std::thread::sleep(Duration::from_millis(1));
        }
        assert!(buf.state.error().as_deref().is_some_and(|e| e.contains("got shorter")));
    }

    #[test]
    fn probe_exact_frames_match_the_gapless_decode_where_claimed() {
        // The window stop trusts this count: wherever the probe claims an exact length, a full gapless decode must
        // keep exactly that many frames. (An MP3 without a LAME tag claims nothing: its count misses the decoder
        // delay and the trailing padding.)
        for (name, bytes) in files() {
            let b = Bytes::new(bytes.clone());
            let p = probe_info(&b).unwrap();
            if let Some(exact) = p.exact_frames {
                let full = decode_audio_bytes(bytes, true).unwrap();
                assert_eq!(exact as usize, full.frames, "{name}: the probe's exact count is the gapless decode's");
            }
        }
    }

    #[test]
    fn a_stretch_holds_the_same_frames_as_the_full_decode_from_where_it_starts() {
        for (name, bytes) in files() {
            let full = full_bits(&bytes, true);
            let l = load_streaming(&Bytes::new(bytes), plan(true, Some(500.0)), true, 50.0, &|| false).unwrap();
            wait_done(&l.buffer);
            let origin = l.buffer.origin_frame();
            assert_eq!(origin, (500.0f64 * 44.1).round() as usize, "{name}");
            assert_eq!(bits(&l.buffer), full[origin * 2..], "{name}");
        }
    }

    /// Measurement helper: `OSU_STREAM_LIST` is a text file with one audio file path per line (real songs). Each is
    /// loaded in full and streamed from 0, from 30 s and from 2 minutes (full-size chunks); all must match bit for bit.
    /// `cargo test -p osu-audio --release real_songs -- --ignored --nocapture`
    #[test]
    #[ignore = "needs OSU_STREAM_LIST"]
    fn real_songs_stream_bit_for_bit() {
        let list = std::fs::read_to_string(std::env::var("OSU_STREAM_LIST").expect("OSU_STREAM_LIST")).unwrap();
        for path in list.lines().filter(|l| !l.trim().is_empty()) {
            let bytes = std::fs::read(path).unwrap();
            let full = full_bits(&bytes, true);
            let full_plan = |start: Option<f64>| Plan { gapless: true, start_ms: start, max_ms: None, shift: CHUNK_SHIFT, window: None };
            for start in [None, Some(30_000.0), Some(120_000.0)] {
                let t = Instant::now();
                let l = load_streaming(&Bytes::new(bytes.clone()), full_plan(start), false, 4000.0, &|| false).unwrap();
                let head = t.elapsed();
                wait_done(&l.buffer);
                assert_eq!(bits(&l.buffer), full, "{path} streamed from {start:?}");
                println!("{path}: from {start:?}: head {head:?}, whole {:?}, {} frames equal", t.elapsed(), full.len() / 2);
            }
        }
    }

    #[test]
    fn the_head_is_ready_before_the_rest_and_a_missing_part_is_silent() {
        let (_, bytes) = files().remove(3);
        let l = load_streaming(&Bytes::new(bytes), plan(true, None), false, 100.0, &|| false).unwrap();
        assert!(l.buffer.has_chunk(0));
        // Whatever the worker has not reached reads as silence, never as an error.
        assert_eq!(l.buffer.frame(i64::MAX as isize), (0.0, 0.0));
        assert_eq!(l.buffer.frame(-5), (0.0, 0.0));
        wait_done(&l.buffer);
        assert!(l.buffer.is_complete());
    }

    #[test]
    fn the_worker_stops_when_nobody_holds_the_buffer() {
        // A long WAV, so the worker is still busy when the buffer is dropped.
        let frames = 44_100 * 600;
        let mut o = Vec::new();
        o.extend_from_slice(b"RIFF");
        o.extend_from_slice(&(36 + frames as u32 * 4).to_le_bytes());
        o.extend_from_slice(b"WAVEfmt ");
        o.extend_from_slice(&16u32.to_le_bytes());
        o.extend_from_slice(&1u16.to_le_bytes());
        o.extend_from_slice(&2u16.to_le_bytes());
        o.extend_from_slice(&44_100u32.to_le_bytes());
        o.extend_from_slice(&(44_100u32 * 4).to_le_bytes());
        o.extend_from_slice(&4u16.to_le_bytes());
        o.extend_from_slice(&16u16.to_le_bytes());
        o.extend_from_slice(b"data");
        o.extend_from_slice(&(frames as u32 * 4).to_le_bytes());
        o.resize(44 + frames * 4, 7);
        let l = load_streaming(&Bytes::new(o), plan(true, None), false, 100.0, &|| false).unwrap();
        let weak = Arc::downgrade(&l.buffer);
        drop(l);
        let t = Instant::now();
        while weak.upgrade().is_some() {
            assert!(t.elapsed() < Duration::from_secs(10), "the worker kept the dropped buffer alive");
            std::thread::sleep(Duration::from_millis(1));
        }
    }

    // ---- windowed buffers ----

    /// A window of 8 chunks behind and 12 ahead (chunks are 1024 frames), small enough that the test files do not fit.
    fn small_window(shift: u32, rate: u32) -> WindowCfg {
        let ms = |chunks: f64| chunks * f64::from(1u32 << shift) * 1000.0 / f64::from(rate);
        WindowCfg { behind_ms: ms(8.0), ahead_ms: ms(12.0) }
    }

    fn window_plan(gapless: bool, start_ms: Option<f64>, rate: u32) -> Plan {
        Plan { gapless, start_ms, max_ms: None, shift: SHIFT, window: Some(small_window(SHIFT, rate)) }
    }

    #[test]
    fn rewinding_to_an_evicted_chunk_is_not_a_failed_decode_retry() {
        let pc = 60;
        let buf = MusicBuffer::new_windowed(WINDOW_SHIFT, 128, 44100, WindowCfg::PLAY, 0, pc << WINDOW_SHIFT);
        let window = buf.window.as_ref().unwrap();
        let first = pc - window.behind;
        let generation = window.seek_gen.load(Ordering::Relaxed);
        let silence = vec![0.0; buf.chunk_frames() * 2].into_boxed_slice();
        for i in first + 1..=pc + window.urgent_len {
            buf.publish(i, silence.clone());
        }
        assert_eq!(buf.next_missing(), Some((first, false)));
        assert!(buf.retrying(first, generation), "a stalled decode must still back off");

        // The worker fills the window. Playback moves on and evicts its first chunk.
        buf.publish(first, silence);
        window.playhead.store((pc + 1) << WINDOW_SHIFT, Ordering::Relaxed);
        buf.service(&mut Vec::new());
        assert!(!buf.has_chunk(first));
        // Seek into the next chunk. The decoder needs the evicted one again for interpolation.
        let ms = (first as f64 + 1.5) * buf.chunk_frames() as f64 * 1000.0 / 44100.0;
        buf.prepare_seek(ms);
        assert_eq!(buf.next_missing(), Some((first, true)));
        assert!(!buf.retrying(first, generation), "a new seek must run immediately");
    }

    /// What the control and sound threads do for a seek to track frame `frame`: the control thread's `prepare_seek`,
    /// then the sound thread reports the new position.
    fn seek_to(buf: &MusicBuffer, frame: usize) {
        let ms = frame as f64 * 1000.0 / f64::from(buf.sample_rate());
        buf.prepare_seek(ms);
        buf.set_playhead_ms(ms);
    }

    /// Waits until the worker has nothing left to make for the playhead.
    fn settle(buf: &MusicBuffer) {
        let t = Instant::now();
        while buf.next_missing().is_some() {
            assert!(t.elapsed() < Duration::from_secs(10), "the worker did not settle");
            std::thread::sleep(Duration::from_millis(1));
        }
    }

    /// Frames `from..to` of the buffer against the full decode, bit for bit (inside a read guard).
    fn assert_frames_equal(buf: &MusicBuffer, full: &[u32], from: usize, to: usize, what: &str) {
        let _g = buf.read_guard();
        let to = to.min(full.len() / 2);
        for i in from..to {
            let (l, r) = buf.frame(i as isize);
            assert_eq!((l.to_bits(), r.to_bits()), (full[i * 2], full[i * 2 + 1]), "{what}: frame {i}");
        }
    }

    /// The bound on chunks a windowed buffer holds once settled: window, pins, and one for rounding.
    fn resident_bound(buf: &MusicBuffer) -> usize {
        let w = buf.window.as_ref().unwrap();
        w.behind + w.ahead + 1 + PINNED * (w.pin_len + 1)
    }

    #[test]
    fn windowed_reads_equal_the_full_decode_after_seeks_forward_back_and_far() {
        for (name, bytes) in files() {
            for gapless in [true, false] {
                let full = full_bits(&bytes, gapless);
                let frames = full.len() / 2;
                let b = Bytes::new(bytes.clone());
                let rate = probe_info(&b).unwrap().rate;
                for load_start in [0usize, frames / 2] {
                    let start_ms = (load_start > 0).then(|| load_start as f64 * 1000.0 / f64::from(rate));
                    let l = load_streaming(&b, window_plan(gapless, start_ms, rate), false, 50.0, &|| false).unwrap();
                    let buf = &l.buffer;
                    // The first decode ends the load; chunks outside the window are not kept.
                    let t = Instant::now();
                    while !buf.state.is_done() {
                        assert!(t.elapsed() < Duration::from_secs(20));
                        std::thread::sleep(Duration::from_millis(1));
                    }
                    assert_eq!(buf.state.total_frames(), Some(frames), "{name}: exact length");
                    // forward, back, far, to the end, to the front, a repeat, one chunk boundary, near the end
                    let mut targets = vec![load_start, frames / 3, 5, frames - 20, frames / 2 + 7, 0, frames / 2 + 7, 3 * 1024, 3 * 1024 - 1, frames / 5];
                    let mut x = 0x9e37_79b9_u64;
                    for _ in 0..12 {
                        x ^= x << 13;
                        x ^= x >> 7;
                        x ^= x << 17;
                        targets.push((x % frames as u64) as usize);
                    }
                    for (n, &t) in targets.iter().enumerate() {
                        let what = format!("{name} gapless={gapless} load_start={load_start} seek #{n} to {t}");
                        seek_to(buf, t);
                        // Right after the seek the audio around the target is there (the seek waited for it)...
                        assert_frames_equal(buf, &full, t.saturating_sub(2), t + 1024, &what);
                        // ...and the worker brings in the rest of the window.
                        settle(buf);
                        let w = buf.window.as_ref().unwrap();
                        let lo = t.saturating_sub(w.behind << SHIFT);
                        assert_frames_equal(buf, &full, lo, t + (w.ahead << SHIFT), &what);
                        // Settled, the buffer holds no more than the window and its pins.
                        // (Without gapless the load decodes from the front and keeps everything.)
                        let t0 = Instant::now();
                        while gapless && buf.resident_chunks() > resident_bound(buf) {
                            assert!(t0.elapsed() < Duration::from_secs(5), "{what}: {} chunks held, bound {}", buf.resident_chunks(), resident_bound(buf));
                            std::thread::sleep(Duration::from_millis(2));
                        }
                    }
                }
            }
        }
    }

    /// After a first decode that stopped at the window's end (the files whose probe proves the length), the load is
    /// already complete with the exact length, and seeking anywhere — far jump,
    /// near the end, back to the front — still arrives bit for bit. Files without a proven length take the old
    /// full first decode and must behave the same.
    #[test]
    fn seek_after_a_shorter_first_decode_matches_the_full_decode() {
        for (name, bytes) in files() {
            let full = full_bits(&bytes, true);
            let frames = full.len() / 2;
            let b = Bytes::new(bytes);
            let probed = probe_info(&b).unwrap();
            let rate = probed.rate;
            let l = load_streaming(&b, window_plan(true, None, rate), false, 50.0, &|| false).unwrap();
            let buf = &l.buffer;
            let t = Instant::now();
            while !buf.state.is_done() {
                assert!(t.elapsed() < Duration::from_secs(20), "{name}");
                std::thread::sleep(Duration::from_millis(1));
            }
            assert_eq!(buf.state.total_frames(), Some(frames), "{name}: the load ends with the exact length");
            // Whether the far end is still undecoded here is not asserted: in these one-second files the pins
            // reach the end, so the follow loop may have made it already (it had on Windows, not on Linux).
            for target in [frames - 100, frames / 2, 0, frames / 3 + 7, frames - 20] {
                seek_to(buf, target);
                settle(buf);
                let w = buf.window.as_ref().unwrap();
                assert_frames_equal(buf, &full, target.saturating_sub(w.behind << SHIFT), target + (w.ahead << SHIFT), &format!("{name} seek to {target} after the shorter first decode"));
            }
        }
    }

    #[test]
    fn a_windowed_stretch_equals_the_full_decode_from_where_it_starts_after_seeks() {
        for (name, bytes) in files() {
            let full = full_bits(&bytes, true);
            let b = Bytes::new(bytes.clone());
            let rate = probe_info(&b).unwrap().rate;
            let l = load_streaming(&b, window_plan(true, Some(500.0), rate), true, 50.0, &|| false).unwrap();
            let buf = &l.buffer;
            let t = Instant::now();
            while !buf.state.is_done() {
                assert!(t.elapsed() < Duration::from_secs(20));
                std::thread::sleep(Duration::from_millis(1));
            }
            let origin = buf.origin_frame();
            assert_eq!(origin, (500.0f64 * 44.1).round() as usize, "{name}");
            let len = buf.state.total_frames().unwrap();
            assert_eq!(len, full.len() / 2 - origin, "{name}: length of the stretch");
            let stretch = &full[origin * 2..];
            for t in [0, len / 2, 10, len - 5, len / 3, 0] {
                seek_to(buf, t);
                settle(buf);
                let w = buf.window.as_ref().unwrap();
                assert_frames_equal(buf, stretch, t.saturating_sub(w.behind << SHIFT), t + (w.ahead << SHIFT), &format!("{name} stretch seek to {t}"));
            }
        }
    }

    #[test]
    fn a_restart_target_stays_decoded_outside_the_window() {
        // The place the load began at and the last jumps are pinned: going back to them needs no decode.
        let (name, bytes) = files().remove(4);
        let full = full_bits(&bytes, true);
        let frames = full.len() / 2;
        let b = Bytes::new(bytes);
        let rate = probe_info(&b).unwrap().rate;
        let l = load_streaming(&b, window_plan(true, None, rate), false, 50.0, &|| false).unwrap();
        let buf = &l.buffer;
        settle(buf);
        let far = frames - 100;
        let w = buf.window.as_ref().unwrap();
        assert!(far > (w.behind + w.ahead + 8) << SHIFT, "{name}: the far end is outside the window of the front");
        seek_to(buf, far);
        settle(buf);
        let t0 = Instant::now();
        while buf.resident_chunks() > resident_bound(buf) {
            assert!(t0.elapsed() < Duration::from_secs(5));
            std::thread::sleep(Duration::from_millis(2));
        }
        // Chunk 0 (home) and the first chunks around the jump stayed although the playhead is far away.
        assert!(buf.has_chunk(0), "the start of the load stays");
        assert!(buf.has_chunk(far >> SHIFT));
        // Going back to the start is instant: no wait, and the audio is there before the worker is asked again.
        buf.set_playhead_ms(0.0);
        let _g = buf.read_guard();
        let (l0, r0) = buf.frame(100);
        assert_eq!((l0.to_bits(), r0.to_bits()), (full[200], full[201]));
    }

    #[test]
    fn a_reader_inside_a_guard_never_sees_a_chunk_freed_under_it() {
        // One thread reads like the sound thread (guard per block, every frame it gets compared with the full decode);
        // the other moves the playhead all over the file so the worker frees and makes chunks all the time.
        let (name, bytes) = files().remove(3);
        let full = std::sync::Arc::new(full_bits(&bytes, true));
        let frames = full.len() / 2;
        let b = Bytes::new(bytes);
        let rate = probe_info(&b).unwrap().rate;
        let l = load_streaming(&b, window_plan(true, None, rate), false, 50.0, &|| false).unwrap();
        let buf = Arc::clone(&l.buffer);
        let stop = Arc::new(AtomicBool::new(false));
        let reader = {
            let (buf, full, stop) = (Arc::clone(&buf), Arc::clone(&full), Arc::clone(&stop));
            std::thread::spawn(move || {
                let (mut present, mut x) = (0u64, 12345usize);
                while !stop.load(Ordering::Relaxed) {
                    x = x.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
                    let at = (x >> 20) % frames.saturating_sub(300);
                    let _g = buf.read_guard();
                    for i in at..at + 256 {
                        let (l, r) = buf.frame(i as isize);
                        let silent = (l, r) == (0.0, 0.0);
                        if !silent {
                            present += 1;
                            assert_eq!((l.to_bits(), r.to_bits()), (full[i * 2], full[i * 2 + 1]), "frame {i} read garbage");
                        }
                        if let Some(s) = buf.window4(i) {
                            assert_eq!(s[0].to_bits(), full[i * 2], "window4 at {i}");
                        }
                    }
                }
                present
            })
        };
        let mut x = 99u64;
        let t0 = Instant::now();
        while t0.elapsed() < Duration::from_millis(1500) {
            x ^= x << 13;
            x ^= x >> 7;
            x ^= x << 17;
            buf.set_playhead_ms((x % frames as u64) as f64 * 1000.0 / f64::from(rate));
            std::thread::sleep(Duration::from_millis(3));
        }
        stop.store(true, Ordering::Relaxed);
        let present = reader.join().unwrap();
        assert!(present > 1000, "{name}: the reader found real audio ({present} frames)");
    }

    #[test]
    fn a_read_without_a_guard_is_silence_not_a_crash() {
        let (_, bytes) = files().remove(0);
        let b = Bytes::new(bytes);
        let rate = probe_info(&b).unwrap().rate;
        let l = load_streaming(&b, window_plan(true, None, rate), false, 50.0, &|| false).unwrap();
        assert!(l.buffer.has_chunk(0));
        assert_eq!(l.buffer.frame(10), (0.0, 0.0));
        assert!(l.buffer.window4(10).is_none());
        let _g = l.buffer.read_guard();
        assert!(l.buffer.window4(10).is_some());
    }

    #[test]
    fn frames_in_a_missing_chunk_count_and_boundary_frames_do_not() {
        // One chunk of 4 frames (shift 2), 2 slots; only chunk 0 is published, with 3 frames in it.
        let buf = MusicBuffer::new(2, 2, 48_000);
        let mut w = ChunkWriter::new(&buf, Some(0));
        w.write(0, &[1.0, 1.0, 2.0, 2.0, 3.0, 3.0]);
        w.finish(true);
        drop(w);
        let _g = buf.read_guard();
        assert_eq!(buf.frame(0), (1.0, 1.0));
        // Past the decoded end of a chunk that is there: track-end padding, not a miss.
        assert_eq!(buf.frame(3), (0.0, 0.0));
        assert_eq!(buf.missing_reads(), 0);
        // A window4 crossing into the missing chunk: the frames that exist still read through `frame`.
        assert!(buf.window4(2).is_none());
        assert_eq!(buf.frame(2), (3.0, 3.0));
        assert_eq!(buf.missing_reads(), 0);
        // Chunk 1 was never made and the track length is not known yet: each read counts once.
        assert_eq!(buf.frame(4), (0.0, 0.0));
        assert_eq!(buf.frame(5), (0.0, 0.0));
        assert_eq!(buf.missing_reads(), 2);
        // Before the track is not a miss either.
        assert_eq!(buf.frame(-1), (0.0, 0.0));
        assert_eq!(buf.missing_reads(), 2);
        // Once the track end is known (3 frames), reads past it are end padding even in a missing chunk:
        // the resampler's taps past the final frame must not count during clean playback.
        buf.state.finish(3, None);
        assert_eq!(buf.frame(4), (0.0, 0.0));
        assert_eq!(buf.frame(100), (0.0, 0.0));
        assert_eq!(buf.missing_reads(), 2);
    }

    #[test]
    fn a_virtual_track_never_counts_missing_reads() {
        let l = load_virtual(1_000.0, 0.0, None, CHUNK_SHIFT);
        let _g = l.buffer.read_guard();
        for i in 0..100 {
            assert_eq!(l.buffer.frame(i), (0.0, 0.0));
        }
        assert_eq!(l.buffer.missing_reads(), 0);
    }

    /// Real songs: how long a seek waits for audio outside the window, and the window against the full decode, bit for
    /// bit, after every seek. `OSU_STREAM_LIST` is a text file with one audio file path per line.
    /// `cargo test -p osu-audio --profile fasttest real_songs_window -- --ignored --nocapture`
    #[test]
    #[ignore = "needs OSU_STREAM_LIST"]
    fn real_songs_window_bit_for_bit_and_seek_gap() {
        let list = std::fs::read_to_string(std::env::var("OSU_STREAM_LIST").expect("OSU_STREAM_LIST")).unwrap();
        for path in list.lines().filter(|l| !l.trim().is_empty()) {
            let raw = std::fs::read(path).unwrap();
            let full = full_bits(&raw, true);
            let bytes = Bytes::new(raw);
            let rate = probe_info(&bytes).unwrap().rate;
            let plan = Plan { gapless: true, start_ms: None, max_ms: None, shift: WINDOW_SHIFT, window: Some(WindowCfg::PLAY) };
            let l = load_streaming(&bytes, plan, false, 4000.0, &|| false).unwrap();
            let buf = &l.buffer;
            wait_done_only(buf);
            settle(buf);
            let frames = buf.state.total_frames().unwrap();
            assert_eq!(frames, full.len() / 2, "{path}: length");
            let secs = frames as f64 / f64::from(rate);
            let w = buf.window.as_ref().unwrap();
            let mut pos = 0.0f64;
            let mut go = |label: &str, to_s: f64| {
                let t = Instant::now();
                let frame = (to_s * f64::from(rate)) as usize;
                seek_to(buf, frame);
                let ms = t.elapsed().as_secs_f64() * 1000.0;
                // right after the seek: the chunk of the target is there and equal (the next ones follow within milliseconds)
                assert_frames_equal(buf, &full, frame.saturating_sub(2), frame + (1 << WINDOW_SHIFT), label);
                settle(buf);
                assert_frames_equal(buf, &full, frame.saturating_sub(w.behind << WINDOW_SHIFT), frame + (w.ahead << WINDOW_SHIFT), label);
                println!("{path}: {label}: {pos:.0} s -> {to_s:.0} s of {secs:.0} s: the seek waited {ms:.1} ms, {} chunks held", buf.resident_chunks());
                pos = to_s;
            };
            go("far jump", secs * 0.8);
            go("far jump back", secs * 0.1);
            go("jump to the start (pinned)", 0.0);
            go("arrow seek +5 s", 5.0);
            go("arrow seek +5 s", 10.0);
            go("arrow seek -5 s", 5.0);
            go("jump to the middle", secs * 0.5);
            go("back to the first far jump", secs * 0.8);
            go("to the end", secs - 0.05);
        }
    }

    /// Measurement helper for an outside sampler of the process's private bytes (the first path of `OSU_STREAM_LIST`):
    /// phases of 3 s: nothing loaded, the whole decode, nothing, the windowed load settled, a far seek settled.
    #[test]
    #[ignore = "needs OSU_STREAM_LIST and an outside sampler"]
    fn memory_probe_phases() {
        let list = std::fs::read_to_string(std::env::var("OSU_STREAM_LIST").expect("OSU_STREAM_LIST")).unwrap();
        let path = list.lines().next().unwrap();
        let raw = std::fs::read(path).unwrap();
        let nap = || std::thread::sleep(Duration::from_secs(3));
        println!("phase 0: bytes read, nothing decoded");
        nap();
        let whole = load_whole(&Bytes::new(raw.clone()), Plan { gapless: true, start_ms: None, max_ms: None, shift: CHUNK_SHIFT, window: None }, &|| false).unwrap();
        println!("phase 1: whole decode held ({} frames)", whole.buffer.state.total_frames().unwrap());
        nap();
        drop(whole);
        println!("phase 2: whole decode dropped");
        nap();
        let bytes = Bytes::new(raw);
        let plan = Plan { gapless: true, start_ms: None, max_ms: None, shift: WINDOW_SHIFT, window: Some(WindowCfg::PLAY) };
        let l = load_streaming(&bytes, plan, false, 4000.0, &|| false).unwrap();
        wait_done_only(&l.buffer);
        settle(&l.buffer);
        println!("phase 3: windowed load settled ({} chunks)", l.buffer.resident_chunks());
        nap();
        let frame = l.buffer.state.total_frames().unwrap() / 2;
        seek_to(&l.buffer, frame);
        settle(&l.buffer);
        println!("phase 4: after a far seek ({} chunks)", l.buffer.resident_chunks());
        nap();
    }

    /// Measurement for the windowed first decode: on a long track, how long the load's head takes and how long until
    /// the worker's first decode is over (`state.done`), with how much it holds. `OSU_MEASURE_TRACK` is one audio file.
    /// `cargo nextest run --profile fasttest -p osu-audio measure_first_decode -- --ignored --nocapture`
    #[test]
    #[ignore = "measurement: needs OSU_MEASURE_TRACK"]
    fn measure_first_decode_window_stop() {
        let path = std::env::var("OSU_MEASURE_TRACK").expect("OSU_MEASURE_TRACK");
        let raw = std::fs::read(&path).unwrap();
        let bytes = Bytes::new(raw.clone());
        let rate = probe_info(&bytes).unwrap().rate;
        let plan = Plan { gapless: true, start_ms: None, max_ms: None, shift: WINDOW_SHIFT, window: Some(WindowCfg::PLAY) };
        let t = Instant::now();
        let l = load_streaming(&bytes, plan, false, 1_000.0, &|| false).unwrap();
        let head = t.elapsed();
        while !l.buffer.state.is_done() {
            assert!(t.elapsed() < Duration::from_secs(60));
            std::thread::sleep(Duration::from_millis(1));
        }
        let done = t.elapsed();
        let buf = &l.buffer;
        let total = buf.state.total_frames().unwrap();
        println!("MEASURE {path}: rate={rate} head={head:?} first_decode_done={done:?} total_frames={total} ({:.1} s) resident_chunks={} chunk_frames={}", total as f64 / f64::from(rate), buf.resident_chunks(), buf.chunk_frames());
        // A far seek after the shorter first decode: the target must arrive, bit for bit.
        let full = full_bits(&raw, true);
        assert_eq!(total, full.len() / 2);
        let far = total * 3 / 4;
        seek_to(buf, far);
        settle(buf);
        assert_frames_equal(buf, &full, far.saturating_sub(2), far + buf.chunk_frames(), "measure far seek");
        println!("MEASURE {path}: far seek to {far} settled, resident_chunks={}", buf.resident_chunks());
    }

    /// A stereo float WAV whose header claims `claimed` frames while the file holds `real` frames.
    /// Frame `i` is `((i % 997) + 1) / 1000` on both channels (never silence, so a wrong frame shows).
    fn wav_claiming(real: usize, claimed: usize) -> Vec<u8> {
        let mut o = Vec::new();
        o.extend_from_slice(b"RIFF");
        o.extend_from_slice(&(36 + (claimed as u32) * 8).to_le_bytes());
        o.extend_from_slice(b"WAVEfmt ");
        o.extend_from_slice(&16u32.to_le_bytes());
        o.extend_from_slice(&3u16.to_le_bytes()); // IEEE float
        o.extend_from_slice(&2u16.to_le_bytes());
        o.extend_from_slice(&44_100u32.to_le_bytes());
        o.extend_from_slice(&(44_100u32 * 8).to_le_bytes());
        o.extend_from_slice(&8u16.to_le_bytes());
        o.extend_from_slice(&32u16.to_le_bytes());
        o.extend_from_slice(b"data");
        o.extend_from_slice(&((claimed as u32) * 8).to_le_bytes());
        for v in wav_frame_values(real) {
            o.extend_from_slice(&v.to_le_bytes());
            o.extend_from_slice(&v.to_le_bytes());
        }
        o
    }

    fn wav_frame_values(frames: usize) -> Vec<f32> {
        (0..frames).map(|i| ((i % 997) + 1) as f32 / 1000.0).collect()
    }

    /// The probe proves 15 chunks but the file ends exactly at the start of chunk 14 (14 * 1024 frames).
    /// The first decode stops at the window end (after the last real chunk) with the claimed length; the
    /// follow loop must then correct the length when it asks for the phantom chunk 14, and rest — not
    /// retry the non-existent chunk every 50 ms with the seek bar still showing the claimed length.
    #[test]
    fn a_probe_overestimate_ending_on_a_chunk_boundary_corrects_the_length_and_the_worker_rests() {
        let (real, claimed) = (14 * 1024usize, 15 * 1024usize);
        let l = load_streaming(&Bytes::new(wav_claiming(real, claimed)), window_plan(true, None, 44_100), false, 50.0, &|| false).unwrap();
        let buf = &l.buffer;
        let t = Instant::now();
        while !buf.state.is_done() {
            assert!(t.elapsed() < Duration::from_secs(10), "the load did not finish");
            std::thread::sleep(Duration::from_millis(1));
        }
        // The length is corrected and nothing is missing any more (the worker rests).
        let t = Instant::now();
        while buf.state.total_frames() != Some(real) || !buf.settled() {
            assert!(
                t.elapsed() < Duration::from_secs(5),
                "total {:?} (claimed {claimed}) after {:?}: the phantom chunk is retried for ever",
                buf.state.total_frames(),
                t.elapsed()
            );
            std::thread::sleep(Duration::from_millis(2));
        }
        assert_eq!(buf.state.error(), None);
        let want = wav_frame_values(real);
        {
            let _g = buf.read_guard();
            assert_eq!(buf.frame((real - 1) as isize), (want[real - 1], want[real - 1]));
            assert_eq!(buf.frame(real as isize), (0.0, 0.0), "past the corrected end is silence");
        }
        // A seek to the end is instant now (the phantom chunk is no longer wanted).
        seek_to(buf, real - 100);
        let _g = buf.read_guard();
        assert_eq!(buf.frame((real - 100) as isize), (want[real - 100], want[real - 100]));
    }

    /// Shorter than one chunk, and zero-length/header-only files, through load, seek and loop restart:
    /// each ends in a clear result (a total, or an error at load), never a panic or a spinning worker.
    #[test]
    fn a_track_shorter_than_a_chunk_and_empty_files_never_panic_or_spin() {
        // 100 frames: less than one 1024-frame chunk.
        let l = load_streaming(&Bytes::new(wav_claiming(100, 100)), window_plan(true, None, 44_100), false, 50.0, &|| false).unwrap();
        let buf = &l.buffer;
        let t = Instant::now();
        while !(buf.state.is_done() && buf.settled()) {
            assert!(t.elapsed() < Duration::from_secs(10), "short track did not settle");
            std::thread::sleep(Duration::from_millis(1));
        }
        assert_eq!(buf.state.total_frames(), Some(100));
        let want = wav_frame_values(100);
        seek_to(buf, 50);
        seek_to(buf, 0); // loop restart
        {
            let _g = buf.read_guard();
            assert_eq!(buf.frame(0), (want[0], want[0]));
            assert_eq!(buf.frame(99), (want[99], want[99]));
        }
        seek_to(buf, 500); // past the end: ignored, silence
        {
            let _g = buf.read_guard();
            assert_eq!(buf.frame(500), (0.0, 0.0));
        }
        assert!(buf.settled());

        // Zero frames present and claimed, and zero present but claimed: a finished empty track.
        for claimed in [0usize, 250] {
            let l = load_streaming(&Bytes::new(wav_claiming(0, claimed)), window_plan(true, None, 44_100), false, 50.0, &|| false).unwrap();
            let buf = &l.buffer;
            let t = Instant::now();
            while !(buf.state.is_done() && buf.settled()) {
                assert!(t.elapsed() < Duration::from_secs(10), "empty track (claimed {claimed}) did not settle");
                std::thread::sleep(Duration::from_millis(1));
            }
            assert_eq!(buf.state.total_frames(), Some(0), "claimed {claimed}");
            assert_eq!(buf.state.error(), None, "claimed {claimed}");
            seek_to(buf, 0);
            let _g = buf.read_guard();
            assert_eq!(buf.frame(0), (0.0, 0.0));
        }

        // No audio at all: a clear error at load, not a silent hang.
        for (label, bytes) in [("empty", Vec::new()), ("riff only", b"RIFF\x04\x00\x00\x00WAVE".to_vec()), ("garbage", vec![0x13u8; 500])] {
            let r = load_streaming(&Bytes::new(bytes), window_plan(true, None, 44_100), false, 50.0, &|| false);
            assert!(matches!(r, Err(AudioError::Decode(_))), "{label}: loaded without an error");
        }
    }

    fn ogg_crc_table() -> [u32; 256] {
        let mut t = [0u32; 256];
        for (i, e) in t.iter_mut().enumerate() {
            let mut r = (i as u32) << 24;
            for _ in 0..8 {
                r = if r & 0x8000_0000 != 0 { (r << 1) ^ 0x04c1_1db7 } else { r << 1 };
            }
            *e = r;
        }
        t
    }

    fn ogg_crc(tab: &[u32; 256], data: &[u8]) -> u32 {
        let mut r = 0u32;
        for &b in data {
            r = (r << 8) ^ tab[(((r >> 24) as u8) ^ b) as usize];
        }
        r
    }

    /// An OGG Vorbis file (from lazer's test sample) whose middle is six repeats of its last audio page
    /// (275164 healthy frames), followed by `giant_pages` pages of one unterminated packet: every segment
    /// is 255, so no packet ever ends and the OGG demuxer fails with "packet buffer would exceed max
    /// size" when a decode reaches the middle. The probe (start/end pages) and decodes that stop before
    /// the middle succeed. With `giant_pages == 0` the same file is healthy and decodes fully.
    fn ogg_with_an_unterminated_middle(giant_pages: usize) -> Vec<u8> {
        let (_, ogg) = files().into_iter().find(|(n, _)| n.ends_with(".ogg")).unwrap();
        let tab = ogg_crc_table();
        let mut poss = Vec::new();
        let mut i = 0;
        while i + 4 <= ogg.len() {
            if &ogg[i..i + 4] == b"OggS" {
                poss.push(i);
            }
            i += 1;
        }
        assert_eq!(poss.len(), 5, "the fixture layout changed: {poss:?}");
        let granule = |at: usize| i64::from_le_bytes(ogg[at + 6..at + 14].try_into().unwrap());
        let serial = u32::from_le_bytes(ogg[14..18].try_into().unwrap());
        let span = granule(poss[4]) - granule(poss[3]);
        let mut out = ogg[..poss[3]].to_vec(); // header pages + first audio page
        let mut seq = 3u32;
        let mut end = granule(poss[2]);
        for _ in 0..6 {
            end += span;
            let mut page = ogg[poss[4]..].to_vec();
            page[5] = 0; // not the last page any more
            page[6..14].copy_from_slice(&end.to_le_bytes());
            page[18..22].copy_from_slice(&seq.to_le_bytes());
            page[22..26].fill(0);
            let c = ogg_crc(&tab, &page);
            page[22..26].copy_from_slice(&c.to_le_bytes());
            out.extend_from_slice(&page);
            seq += 1;
        }
        for j in 0..giant_pages {
            end += 2048;
            let mut page = Vec::with_capacity(27 + 255 + 255 * 255);
            page.extend_from_slice(b"OggS");
            page.push(0);
            page.push((if j == 0 { 0 } else { 1 }) | if j + 1 == giant_pages { 4 } else { 0 });
            page.extend_from_slice(&end.to_le_bytes());
            page.extend_from_slice(&serial.to_le_bytes());
            page.extend_from_slice(&seq.to_le_bytes());
            page.extend_from_slice(&0u32.to_le_bytes());
            page.push(255);
            page.resize(page.len() + 255, 255); // segment table: no packet ever terminates
            page.resize(27 + 255 + 255 * 255, 0);
            let c = ogg_crc(&tab, &page);
            page[22..26].copy_from_slice(&c.to_le_bytes());
            out.extend_from_slice(&page);
            seq += 1;
        }
        out
    }

    /// A decode error in the follow loop must not kill the worker: the damaged region is silence, the error
    /// is recorded once, and a later seek to healthy audio that is not decoded yet is filled again.
    #[test]
    fn a_decode_error_in_the_middle_plays_silence_retries_on_seek_and_the_worker_lives_on() {
        let healthy = full_bits(&ogg_with_an_unterminated_middle(0), true);
        assert_eq!(healthy.len() / 2, 275_164, "the healthy file decodes fully");
        let bad = ogg_with_an_unterminated_middle(300);
        let l = load_streaming(&Bytes::new(bad), window_plan(true, None, 44_100), false, 50.0, &|| false).unwrap();
        let buf = &l.buffer;
        // The pinned window behind the head is decoded; the worker then waits inside its decode.
        let t = Instant::now();
        while !buf.has_chunk(129) {
            assert!(t.elapsed() < Duration::from_secs(20), "the head chunks were not made");
            std::thread::sleep(Duration::from_millis(2));
        }
        assert!(buf.state.is_done() && buf.state.error().is_none(), "the load itself is fine: {:?}", buf.state.error());
        // Seek to healthy audio past the pinned window: the waiting decode runs on through the healthy
        // middle and into the damaged region, where the demuxer fails.
        seek_to(buf, 200 * 1024);
        let t = Instant::now();
        while buf.state.error().is_none() {
            assert!(t.elapsed() < Duration::from_secs(20), "the damaged middle was never reported");
            std::thread::sleep(Duration::from_millis(2));
        }
        let first_error = buf.state.error().unwrap();
        assert!(first_error.contains("packet buffer"), "{first_error}");
        // The damaged region (chunk 268 is where the healthy audio ends) reads as silence.
        {
            let _g = buf.read_guard();
            assert_eq!(buf.frame((268 * 1024 + 100) as isize), (0.0, 0.0));
            assert_eq!(buf.frame((300 * 1024) as isize), (0.0, 0.0));
        }
        // The worker is alive: a seek to healthy audio that has not been decoded yet is filled.
        seek_to(buf, 150 * 1024);
        let t = Instant::now();
        while !buf.has_chunk(150) {
            assert!(t.elapsed() < Duration::from_secs(10), "chunk 150 never arrived: the worker died with the middle");
            std::thread::sleep(Duration::from_millis(2));
        }
        assert_frames_equal(buf, &healthy, 150 * 1024, 151 * 1024, "healthy audio after the damaged middle");
        // A seek into the damaged region retries (and fails again without overwriting the reported error),
        // and seeking back to healthy audio still works afterwards.
        let t = Instant::now();
        seek_to(buf, 300 * 1024);
        assert!(t.elapsed() < Duration::from_secs(9), "seeking into the damaged region waited {:?}", t.elapsed());
        assert_eq!(buf.state.error().as_deref(), Some(first_error.as_str()), "the error is surfaced once");
        seek_to(buf, 160 * 1024);
        assert_frames_equal(buf, &healthy, 160 * 1024, 161 * 1024, "healthy audio after the retry");
    }

    fn wait_done_only(buf: &MusicBuffer) {
        let t = Instant::now();
        while !buf.state.is_done() {
            assert!(t.elapsed() < Duration::from_secs(20));
            std::thread::sleep(Duration::from_millis(1));
        }
    }
}
