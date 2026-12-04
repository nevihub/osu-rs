//! Music held in chunks that a worker thread can still be filling while the sound thread plays.
//!
//! A [`MusicBuffer`] is a fixed table of slots, one per chunk of `1 << shift` stereo frames. A slot is a
//! `OnceLock<Box<[f32]>>`: the decoder publishes a finished chunk once, the sound thread reads a slot with one atomic
//! load. No lock, no allocation, and a chunk that is not there yet reads as silence. The frames are the `f32` values
//! a one-shot decode makes, so what is played does not depend on how the song was loaded.

use std::ops::Range;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicUsize, Ordering};
use std::sync::{Arc, Condvar, Mutex, OnceLock};
use std::time::Duration;

use crate::AudioError;
use crate::decode::{Bytes, ProbeInfo, decode_into, probe_info};

/// Chunk size as a power of two: 65536 frames, 1.49 s at 44.1 kHz, 512 KiB of `f32`.
pub(crate) const CHUNK_SHIFT: u32 = 16;
/// Slots in the table: 8192 chunks, about 3.7 hours at 44.1 kHz. Frames past the table are dropped.
pub(crate) const MAX_CHUNKS: usize = 8192;

/// Progress of a load that may still be running. Shared by the buffer and the worker.
pub(crate) struct StreamState {
    done: AtomicBool,
    /// Frames in the track (or stretch) once fully decoded; `usize::MAX` before (and after a failed decode).
    total_frames: AtomicUsize,
    error: Mutex<Option<String>>,
    /// Pinged after every published chunk and at the end.
    wake: Condvar,
    wake_lock: Mutex<()>,
}

impl StreamState {
    fn new() -> Self {
        Self {
            done: AtomicBool::new(false),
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

    fn finish(&self, total: usize, error: Option<String>) {
        if error.is_none() {
            self.total_frames.store(total, Ordering::Relaxed);
        }
        *self.error.lock().unwrap_or_else(|e| e.into_inner()) = error;
        self.done.store(true, Ordering::Release);
        self.ping();
    }

    fn ping(&self) {
        let _g = self.wake_lock.lock().unwrap_or_else(|e| e.into_inner());
        self.wake.notify_all();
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
            let g = self.wake_lock.lock().unwrap_or_else(|e| e.into_inner());
            let _ = self.wake.wait_timeout(g, Duration::from_millis(5));
        }
    }
}

/// Interleaved stereo `f32` music shared between the control, worker and audio threads.
pub(crate) struct MusicBuffer {
    chunks: Box<[OnceLock<Box<[f32]>>]>,
    shift: u32,
    sample_rate: AtomicU32,
    /// BASS frame number of buffer frame 0 (non-zero for a stretch that starts inside the track).
    origin_frame: AtomicUsize,
    pub state: StreamState,
}

impl MusicBuffer {
    pub fn new(shift: u32, slots: usize, sample_rate: u32) -> Arc<Self> {
        let mut chunks = Vec::with_capacity(slots);
        chunks.resize_with(slots, OnceLock::new);
        Arc::new(Self {
            chunks: chunks.into_boxed_slice(),
            shift,
            sample_rate: AtomicU32::new(sample_rate),
            origin_frame: AtomicUsize::new(0),
            state: StreamState::new(),
        })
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
    fn chunk_frames(&self) -> usize {
        1usize << self.shift
    }

    /// The finished chunk `i`, if it is there.
    #[inline]
    fn chunk(&self, i: usize) -> Option<&[f32]> {
        self.chunks.get(i)?.get().map(|c| &c[..])
    }

    pub fn has_chunk(&self, i: usize) -> bool {
        self.chunks.get(i).is_some_and(|c| c.get().is_some())
    }

    /// One frame (silence outside the track, in a chunk not there yet, or past the table).
    #[inline]
    pub fn frame(&self, idx: isize) -> (f32, f32) {
        if idx < 0 {
            return (0.0, 0.0);
        }
        let idx = idx as usize;
        let within = idx & (self.chunk_frames() - 1);
        match self.chunk(idx >> self.shift) {
            Some(c) if within * 2 + 1 < c.len() => (c[within * 2], c[within * 2 + 1]),
            _ => (0.0, 0.0),
        }
    }

    /// Four frames `first..first + 4` as eight interleaved values, when they sit in one finished chunk.
    #[inline]
    pub fn window4(&self, first: usize) -> Option<&[f32]> {
        let within = first & (self.chunk_frames() - 1);
        self.chunk(first >> self.shift)?.get(within * 2..within * 2 + 8)
    }

    /// Frames in the track: exact once done; before that, the frames of the chunks in a row from the first one.
    pub fn frames_so_far(&self) -> usize {
        if let Some(t) = self.state.total_frames() {
            return t;
        }
        let mut n = 0;
        while self.has_chunk(n) {
            n += 1;
        }
        n * self.chunk_frames()
    }

    fn publish(&self, i: usize, data: Box<[f32]>) {
        if let Some(slot) = self.chunks.get(i) {
            let _ = slot.set(data);
            self.state.ping();
        }
    }

    /// Blocks until every chunk of `range` is there (or the load is over). See [`StreamState::wait`].
    fn wait_chunks(&self, range: Range<usize>, cancel: &dyn Fn() -> bool) -> Result<(), AudioError> {
        self.state.wait(&|| range.clone().all(|i| self.has_chunk(i)), cancel)
    }

    /// Whether the track in the buffer is fully decoded.
    pub fn is_complete(&self) -> bool {
        self.state.is_done() && self.state.error().is_none()
    }
}

/// Cuts decoded frames into chunks and publishes each full one.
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
            if self.acc.capacity() == 0 {
                self.acc = Vec::with_capacity(cf * 2);
                self.acc_chunk = self.next >> self.buf.shift;
            }
            let take = (cf * 2 - self.acc.len()).min(data.len());
            self.acc.extend_from_slice(&data[..take]);
            data = &data[take..];
            self.next += take / 2;
            if self.acc.len() == cf * 2 {
                let full = std::mem::take(&mut self.acc);
                self.buf.publish(self.acc_chunk, full.into_boxed_slice());
            }
        }
    }

    /// The decode is over. With `at_end` the partly filled last chunk is final and is published; without, it is
    /// dropped. Returns the frames in the buffer (relative to the origin).
    pub fn finish(&mut self, at_end: bool) -> usize {
        if at_end && !self.acc.is_empty() {
            let last = std::mem::take(&mut self.acc);
            self.buf.publish(self.acc_chunk, last.into_boxed_slice());
        } else {
            self.acc = Vec::new();
        }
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
}

/// A loaded (or loading) track.
pub(crate) struct Loaded {
    pub buffer: Arc<MusicBuffer>,
    pub info: ProbeInfo,
}

/// Decodes everything on this thread into a new buffer. `cancel` is asked between packets.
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
    };
    Ok(Loaded { buffer: buf, info })
}

/// Starts a worker that decodes into a new buffer and returns when the head (`head_ms` of audio from the start,
/// rounded up to whole chunks) is ready. The worker goes on to the end of the track (or `max_ms`) and ends with the buffer
/// complete. It stops by itself when nobody else holds the buffer any more.
///
/// - `start_ms == None` or in the first chunk: one worker decodes from the first frame; the call waits for it.
/// - A start deeper in a track (`stretch == false`): this thread decodes the head by seeking, while the worker
///   decodes the track from its first frame in parallel and skips what the head already filled.
/// - `stretch == true`: the buffer holds only the stretch from the start (buffer frame 0 is where the decode
///   lands); one worker decodes it.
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
    let slots = plan.max_ms.map_or(MAX_CHUNKS, |m| ((m / 1000.0 * f64::from(info.rate)) as usize >> plan.shift) + 3).min(MAX_CHUNKS);
    let buf = MusicBuffer::new(plan.shift, slots, info.rate);
    let cf = 1usize << plan.shift;
    let wanted = plan.start_ms.filter(|s| *s > 0.0);
    let wstart = if stretch { wanted } else { None };

    let (wbuf, wbytes) = (Arc::clone(&buf), bytes.clone());
    let (gapless, wmax) = (plan.gapless, plan.max_ms);
    std::thread::Builder::new()
        .name("osu-audio-decode".into())
        .spawn(move || {
            let buf = wbuf;
            let mut w = ChunkWriter::new(&buf, if wstart.is_some() { None } else { Some(0) });
            let nobody_else = || Arc::strong_count(&buf) <= 1;
            let res = decode_into(&wbytes, gapless, wstart, wmax, &nobody_else, &mut |first, frames| {
                w.write(first, frames);
                true
            });
            match res {
                Ok(_) => {
                    let total = w.finish(true);
                    buf.state.finish(total, None);
                }
                Err(e) => {
                    let quiet = nobody_else();
                    w.finish(false);
                    buf.state.finish(0, if quiet { None } else { Some(e.to_string()) });
                }
            }
        })
        .map_err(|e| AudioError::Decode(format!("cannot start the decode thread: {e}")))?;

    let start_frame = match (wanted, stretch) {
        (Some(ms), false) => (ms * f64::from(info.rate) / 1000.0).round() as usize,
        _ => 0,
    };
    let first_chunk = start_frame >> plan.shift;
    let end_frame = start_frame + (head_ms.max(0.0) / 1000.0 * f64::from(info.rate)).ceil() as usize;
    let range = first_chunk..(end_frame >> plan.shift) + 1;

    if first_chunk > 0 {
        // The head by seek, on this thread, starting at the boundary of the chunk that holds the start.
        let chunk_start_ms = (first_chunk * cf) as f64 * 1000.0 / f64::from(info.rate);
        let mut w = ChunkWriter::new(&buf, Some(0));
        let mut stopped = false;
        let res = decode_into(bytes, plan.gapless, Some(chunk_start_ms), None, cancel, &mut |first, frames| {
            w.write(first, frames);
            if range.clone().all(|i| buf.has_chunk(i)) {
                stopped = true;
                return false;
            }
            true
        });
        match res {
            // A decode that reached the end of the track inside the head: its last chunk is final.
            Ok(_) => {
                w.finish(!stopped);
            }
            // A container that cannot seek, or a cancel: the worker still serves the head.
            Err(e) => {
                if cancel() {
                    return Err(e);
                }
            }
        }
    }
    buf.wait_chunks(range, cancel)?;
    Ok(Loaded { buffer: buf, info })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::decode::decode_audio_bytes;
    use std::path::PathBuf;
    use std::time::Instant;

    const SHIFT: u32 = 10; // 1024-frame chunks: many boundaries in a short test file

    /// MP3 and OGG fixtures: three LAME/Xing/no-tag MP3s, and lazer's own test sample in both formats.
    fn files() -> Vec<(String, Vec<u8>)> {
        let mut v = Vec::new();
        for n in ["gap_info_cbr.mp3", "gap_xing_vbr.mp3", "gap_no_tag.mp3"] {
            v.push((n.to_string(), std::fs::read(format!("{}/tests/data/{n}", env!("CARGO_MANIFEST_DIR"))).unwrap()));
        }
        for n in ["test-sample.mp3", "test-sample.ogg"] {
            let p = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../reference/upstream/osu/osu.Game.Tests/Resources/Samples").join(n);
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
    }

    /// Every frame of a finished buffer, as bits.
    fn bits(buf: &MusicBuffer) -> Vec<u32> {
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
        Plan { gapless, start_ms, max_ms: None, shift: SHIFT }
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
            let full_plan = |start: Option<f64>| Plan { gapless: true, start_ms: start, max_ms: None, shift: CHUNK_SHIFT };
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
}
