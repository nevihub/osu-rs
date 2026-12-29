//! Full-in-memory audio decoding via `symphonia` 0.6 (MP3, OGG Vorbis, WAV).
//!
//! MP3 encoder delay / gapless behavior in Symphonia 0.6:
//! - `AudioDecoderOptions::gapless` defaults to `true`
//!   (`symphonia-core-0.6.1/src/codecs/audio.rs:215-226`).
//! - `MpaReader::try_new` reads LAME/Lavf/Lavc Xing/Info tags and sets
//!   `track.delay = 528 + 1 + (trim >> 12)` (`symphonia-bundle-mp3-0.6.1/src/demuxer.rs:432-480, 851-859`).
//! - When `gapless` is `true`, `MpaDecoder::decode_inner` trims leading delay
//!   and trailing padding frames (`symphonia-bundle-mp3-0.6.1/src/decoder.rs:130-132`).
//!
//! Where BASS (what osu!lazer plays through) and symphonia differ, and what this module does about it
//! (PROVEN on 22 library songs, see `tests` below and the oracle's `decode-head`): BASS always drops the 529
//! frame decoder delay of an MP3, plus the encoder delay when a LAME/Lavf/Lavc
//! tag gives one. symphonia drops 529 + encoder delay only when the tag carries a LAME extension; a file with no
//! Xing/Info tag, or a tag without the extension, keeps the 529 frames. With `gapless` on, this module drops the
//! missing frames itself so that frame 0 is the same sample in both. Positions in [`decode_audio_range`] follow
//! the same coordinates (frame 0 = BASS position 0).

use std::fs::File;
use std::io::{self, Cursor, Read, Seek, SeekFrom};
use std::sync::Arc;

use symphonia::core::codecs::audio::well_known::CODEC_ID_MP3;
use symphonia::core::codecs::audio::AudioDecoderOptions;
use symphonia::core::errors::Error as SymphoniaError;
use symphonia::core::formats::probe::Hint;
use symphonia::core::formats::{FormatOptions, SeekMode, SeekTo, TrackType};
use symphonia::core::units::Time;
use symphonia::core::io::{MediaSource, MediaSourceStream, MediaSourceStreamOptions};
use symphonia::core::meta::MetadataOptions;

use crate::AudioError;

/// MP3 decoder delay in frames: the synthesis filterbank's 528 + 1 (LAME's `DECDELAY`). BASS always removes it.
const MP3_DECODER_DELAY: u32 = 529;

/// How far before a requested start a segment decode begins, to let the decoder settle (see `decode_audio_range`).
const SEEK_PREROLL_MS: f64 = 250.0;

/// Decoded interleaved stereo `f32` PCM audio held fully in memory.
#[allow(dead_code)] // the music path uses only `samples` and `sample_rate`; tests read the rest
pub(crate) struct DecodedAudio {
    /// Interleaved stereo samples (`[L0, R0, L1, R1, ...]`), length = `frames * 2`.
    pub samples: Vec<f32>,
    /// Native sample rate in Hz.
    pub sample_rate: u32,
    /// Original channel count of the source file.
    pub source_channels: u16,
    /// Number of stereo frames (`samples.len() / 2`).
    pub frames: usize,
    /// Duration in milliseconds (`frames * 1000.0 / sample_rate`).
    pub duration_ms: f64,
    /// Leading encoder delay reported by the demuxer (e.g. from LAME Xing/Info tag).
    pub encoder_delay_frames: Option<u32>,
}

/// A song's compressed bytes, for any number of decodes: in memory, or read from the song's file as they go.
#[derive(Clone, Debug)]
pub struct Bytes(Source);

#[derive(Clone, Debug)]
enum Source {
    Memory(Arc<Vec<u8>>),
    File(Arc<File>, u64),
}

impl From<Vec<u8>> for Bytes {
    fn from(bytes: Vec<u8>) -> Self {
        Self::new(bytes)
    }
}

impl Bytes {
    pub fn new(bytes: Vec<u8>) -> Self {
        Self(Source::Memory(Arc::new(bytes)))
    }

    /// Streams from `file`, opened read-only by the caller. Reads it through once, keeping nothing: a file that cannot be read fails
    /// here, and a later seek finds it in the system's cache, not on a slow disk.
    pub fn stream(file: File) -> io::Result<Self> {
        let len = io::copy(&mut io::BufReader::with_capacity(256 * 1024, &file), &mut io::sink())?;
        Ok(Self(Source::File(Arc::new(file), len)))
    }

    pub fn len(&self) -> usize {
        match &self.0 {
            Source::Memory(b) => b.len(),
            Source::File(_, len) => *len as usize,
        }
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// Reads a streamed song into memory and lets its file go. Even on an error the file handle is released.
    pub(crate) fn close_file(&mut self) -> io::Result<()> {
        if let Source::File(..) = self.0 {
            let mut bytes = Vec::with_capacity(self.len());
            let res = self.reader().read_to_end(&mut bytes);
            *self = Self::new(if res.is_ok() { bytes } else { Vec::new() });
            res?;
        }
        Ok(())
    }

    /// Whether the song's file is open is whether this upgrades.
    #[cfg(test)]
    pub(crate) fn open_file(&self) -> std::sync::Weak<File> {
        match &self.0 {
            Source::File(file, _) => Arc::downgrade(file),
            Source::Memory(_) => std::sync::Weak::new(),
        }
    }

    fn reader(&self) -> Box<dyn MediaSource> {
        struct Shared(Arc<Vec<u8>>);
        impl AsRef<[u8]> for Shared {
            fn as_ref(&self) -> &[u8] {
                &self.0
            }
        }
        match &self.0 {
            Source::Memory(b) => Box::new(Cursor::new(Shared(Arc::clone(b)))),
            Source::File(file, len) => Box::new(FileReader { file: Arc::clone(file), len: *len, at: 0 }),
        }
    }
}

/// One decode's place in a shared file: every read names its own offset, so decodes do not move each other.
struct FileReader {
    file: Arc<File>,
    len: u64,
    at: u64,
}

impl Read for FileReader {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        let want = (self.len.saturating_sub(self.at)).min(buf.len() as u64) as usize;
        if want == 0 {
            return Ok(0);
        }
        let n = loop {
            #[cfg(windows)]
            let read = std::os::windows::fs::FileExt::seek_read(&*self.file, &mut buf[..want], self.at);
            #[cfg(unix)]
            let read = std::os::unix::fs::FileExt::read_at(&*self.file, &mut buf[..want], self.at);
            match read {
                Err(e) if e.kind() == io::ErrorKind::Interrupted => {}
                r => break r?,
            }
        };
        if n == 0 {
            // cut short by another program: not the end of the song, whose length must stay
            return Err(io::Error::other("the song's file got shorter while it was played"));
        }
        self.at += n as u64;
        Ok(n)
    }
}

impl Seek for FileReader {
    fn seek(&mut self, to: SeekFrom) -> io::Result<u64> {
        let at = match to {
            SeekFrom::Start(at) => Some(at),
            SeekFrom::Current(by) => self.at.checked_add_signed(by),
            SeekFrom::End(by) => self.len.checked_add_signed(by),
        };
        self.at = at.ok_or_else(|| io::Error::from(io::ErrorKind::InvalidInput))?;
        Ok(self.at)
    }
}

impl MediaSource for FileReader {
    fn is_seekable(&self) -> bool {
        true
    }

    fn byte_len(&self) -> Option<u64> {
        Some(self.len)
    }
}

/// What a decode learned about the track while it ran.
#[derive(Clone, Copy, Debug)]
#[allow(dead_code)] // `frames` is read by tests
pub(crate) struct DecodeMeta {
    pub sample_rate: u32,
    pub source_channels: u16,
    pub encoder_delay_frames: Option<u32>,
    /// Frames the container says the track has (before gapless trims), when it says.
    pub container_frames: Option<u64>,
    /// BASS frame number (frame 0 = BASS position 0) of the first kept frame.
    pub first_frame: usize,
    /// Kept frames handed to the sink.
    pub frames: usize,
}

/// What opening a file tells without decoding a packet.
#[derive(Clone, Copy, Debug)]
pub(crate) struct ProbeInfo {
    /// Sample rate in Hz; 0 when the container does not say.
    pub rate: u32,
    pub channels: u16,
    /// Encoder delay of an MP3 with a LAME tag.
    pub delay: Option<u32>,
    /// Frames the container says the track has, when it says.
    pub frames: Option<u64>,
    /// Kept frames of a gapless decode, when the container itself proves the count: an MP3 whose LAME tag gives
    /// symphonia the delay and padding to subtract from the Xing total (its `num_frames` is then already the
    /// trimmed count), or any other format whose `num_frames` is the sample count (WAV data, Vorbis granule). An
    /// MP3 without a LAME tag leaves the decoder delay and trailing padding unknown, so its count is not exact.
    pub exact_frames: Option<u64>,
}

/// Opens `bytes` and reads the track's parameters; no packet is decoded.
pub(crate) fn probe_info(bytes: &Bytes) -> Result<ProbeInfo, AudioError> {
    let mss = MediaSourceStream::new(bytes.reader(), MediaSourceStreamOptions::default());
    let format = symphonia::default::get_probe()
        .probe(&Hint::new(), mss, FormatOptions::default(), MetadataOptions::default())
        .map_err(|e| AudioError::Decode(format!("failed to probe audio format: {e}")))?;
    let track = format
        .tracks()
        .iter()
        .find(|t| t.track_type() == Some(TrackType::Audio))
        .ok_or_else(|| AudioError::Decode("no audio track found".into()))?;
    let params = track
        .codec_params
        .as_ref()
        .and_then(|cp| cp.audio())
        .ok_or_else(|| AudioError::Decode("missing audio codec parameters".into()))?;
    // symphonia's MP3 demuxer subtracts the LAME delay+padding from the Xing frame total only when a LAME tag is
    // present (then `track.delay` is set); without one `num_frames` still counts the delay and padding frames.
    let exact_frames = if params.codec == CODEC_ID_MP3 && track.delay.is_none() { None } else { track.num_frames };
    Ok(ProbeInfo {
        rate: params.sample_rate.unwrap_or(0),
        channels: params.channels.as_ref().map_or(0, |c| c.count() as u16).max(1),
        delay: track.delay,
        frames: track.num_frames,
        exact_frames,
    })
}

/// Decodes MP3, OGG Vorbis, or WAV bytes fully into interleaved stereo `f32` PCM.
pub(crate) fn decode_audio_bytes(bytes: impl Into<Arc<Vec<u8>>>, gapless: bool) -> Result<DecodedAudio, AudioError> {
    decode_audio_range(bytes, gapless, None, None, &|| false).map(|(d, _)| d)
}

/// Decodes a stretch of the track: from `start_ms` (the container is seeked first, so the part before it is not
/// decoded; with the coarse seek it can start a little earlier or later) for `max_ms` (`None`: to the end).
/// Returns the audio and the millisecond the first returned frame is at. `cancel` is asked between packets and
/// ends the decode with an error when it says true.
pub(crate) fn decode_audio_range(
    bytes: impl Into<Arc<Vec<u8>>>,
    gapless: bool,
    start_ms: Option<f64>,
    max_ms: Option<f64>,
    cancel: &dyn Fn() -> bool,
) -> Result<(DecodedAudio, f64), AudioError> {
    let bytes = Bytes(Source::Memory(bytes.into()));
    if bytes.is_empty() {
        return Err(AudioError::Decode("empty audio buffer".into()));
    }
    let mut samples: Vec<f32> = Vec::new();
    let meta = decode_into(&bytes, gapless, start_ms, max_ms, cancel, &mut |_, frames| {
        samples.extend_from_slice(frames);
        true
    })?;
    let rate = f64::from(meta.sample_rate);
    let started_at_ms = if meta.first_frame > 0 { meta.first_frame as f64 * 1000.0 / rate } else { 0.0 };
    let frames = samples.len() / 2;
    Ok((
        DecodedAudio {
            samples,
            sample_rate: meta.sample_rate,
            source_channels: meta.source_channels.max(1),
            frames,
            duration_ms: (frames as f64 / rate) * 1000.0,
            encoder_delay_frames: meta.encoder_delay_frames,
        },
        started_at_ms,
    ))
}

/// The decode loop. Hands the kept stereo frames to `sink(first_frame, frames)` in order, `first_frame` being the BASS
/// frame number of `frames[0]` (frame 0 = BASS position 0; for a decode from a start position the first call has the
/// frame BASS lands on). The sink returns false to stop early. Frames that are dropped at the front (decoder delay,
/// the part between the seek landing and the wanted start) never reach the sink, so nothing is moved afterwards.
/// `start_ms`, `max_ms` and `cancel` are as in [`decode_audio_range`].
pub(crate) fn decode_into(
    bytes: &Bytes,
    gapless: bool,
    start_ms: Option<f64>,
    max_ms: Option<f64>,
    cancel: &dyn Fn() -> bool,
    sink: &mut dyn FnMut(usize, &[f32]) -> bool,
) -> Result<DecodeMeta, AudioError> {
    if bytes.is_empty() {
        return Err(AudioError::Decode("empty audio buffer".into()));
    }

    let mss = MediaSourceStream::new(bytes.reader(), MediaSourceStreamOptions::default());

    let mut format = symphonia::default::get_probe()
        .probe(
            &Hint::new(),
            mss,
            FormatOptions::default(),
            MetadataOptions::default(),
        )
        .map_err(|e| AudioError::Decode(format!("failed to probe audio format: {e}")))?;

    let (track_id, audio_params, encoder_delay_frames, container_frames) = {
        let track = format
            .tracks()
            .iter()
            .find(|t| t.track_type() == Some(TrackType::Audio))
            .ok_or_else(|| AudioError::Decode("no audio track found".into()))?;
        let params = track
            .codec_params
            .as_ref()
            .and_then(|cp| cp.audio())
            .ok_or_else(|| AudioError::Decode("missing audio codec parameters".into()))?
            .clone();
        (track.id, params, track.delay, track.num_frames)
    };

    // Frames symphonia leaves in front of what BASS plays (see the module comment). Only MP3, only with gapless on.
    let extra_trim = if gapless && audio_params.codec == CODEC_ID_MP3 {
        MP3_DECODER_DELAY.saturating_sub(encoder_delay_frames.unwrap_or(0)) as usize
    } else {
        0
    };

    let decoder_opts = AudioDecoderOptions::default().gapless(gapless);
    let mut decoder = symphonia::default::get_codecs()
        .make_audio_decoder(&audio_params, &decoder_opts)
        .map_err(|e| AudioError::Decode(format!("failed to create audio decoder: {e}")))?;

    let mut sample_rate = audio_params.sample_rate.unwrap_or(0);
    let mut source_channels: u16 = audio_params
        .channels
        .as_ref()
        .map(|c| c.count() as u16)
        .unwrap_or(0);

    let mut scratch: Vec<f32> = Vec::new();
    let mut stereo: Vec<f32> = Vec::new();

    // Output frames to drop at the front, and the frame number (BASS position) of the first one that is kept.
    // Worked out at the first packet that really decodes (see `start_known` below).
    let mut skip_frames = extra_trim;
    let wanted_start_ms = start_ms.filter(|s| *s > 0.0);
    if let Some(start) = wanted_start_ms
        && start > SEEK_PREROLL_MS
        && let Some(time) = Time::try_from_secs_f64((start - SEEK_PREROLL_MS) / 1000.0)
    {
        // Seek to a little before `start`: a decoder that begins in the middle of an MP3 has no bit reservoir and no
        // overlap from the frames before, so its first ~2 frames are wrong (measured: up to 800 frames after the
        // wanted position were off by more than 16/32768 when the seek landed 1.6 frames early). The preroll is
        // decoded and dropped. Accurate, not Coarse: the MP3 reader's coarse seek guesses a byte position from the
        // average bit rate and labels it with a guessed time, which for VBR files was off by -26496 .. +20736
        // frames on the Xing VBR songs tried; Accurate walks the frame headers, so the label is exact (a header
        // scan of the part before `start`, 5 ms). A container that cannot seek leaves the position alone: the
        // decode then starts at the beginning and the front is dropped.
        if format.seek(SeekMode::Accurate, SeekTo::Time { time, track_id: Some(track_id) }).is_ok() {
            decoder.reset();
        }
    }
    let mut max_frames: Option<usize> = None;
    let mut start_known = false;
    // Frames the decoder made since the first one that decoded (kept or not), and the kept ones handed over.
    let mut produced = 0usize;
    let mut kept = 0usize;
    // BASS frame number of the first kept frame.
    let mut first_frame = 0usize;
    let mut stopped = false;

    // Hands `data` (interleaved stereo) on: the part still inside the front skip is dropped.
    macro_rules! emit {
        ($data:expr) => {{
            let data: &[f32] = $data;
            let n = data.len() / 2;
            let drop_n = skip_frames.saturating_sub(produced).min(n);
            produced += n;
            if drop_n < n {
                if !sink(first_frame + kept, &data[drop_n * 2..]) {
                    stopped = true;
                }
                kept += n - drop_n;
            }
        }};
    }

    while !stopped {
        if cancel() {
            return Err(AudioError::Decode("cancelled".into()));
        }
        if max_frames.is_some_and(|m| produced >= m) {
            break;
        }
        let packet = match format.next_packet() {
            Ok(Some(pkt)) => pkt,
            Ok(None) => break,
            Err(SymphoniaError::IoError(err))
                if err.kind() == std::io::ErrorKind::UnexpectedEof =>
            {
                break;
            }
            Err(SymphoniaError::ResetRequired) => {
                decoder.reset();
                continue;
            }
            Err(e) => {
                return Err(AudioError::Decode(format!("demux error: {e}")));
            }
        };

        if packet.track_id != track_id {
            continue;
        }

        let decoded = match decoder.decode(&packet) {
            Ok(buf) => buf,
            Err(SymphoniaError::DecodeError(_)) => {
                // Tolerate a corrupt frame (common in older osu! MP3s). BASS keeps the timing: its stream length
                // and every later sample stay where they are (PROVEN with the oracle's decode-head on an MP3 with
                // three frames of random side info: same length, tail identical to the clean file). So the frame's
                // time is filled with silence instead of being dropped, which would play later audio early.
                // shortcut: BASS plays the frame's garbled bits where we play silence; upgrade if that is audible.
                if start_known {
                    let mut lost = packet.dur.get() as usize;
                    stereo.clear();
                    stereo.resize(lost.min(4096) * 2, 0.0);
                    while lost > 0 && !stopped {
                        let n = lost.min(4096);
                        emit!(&stereo[..n * 2]);
                        lost -= n;
                    }
                }
                continue;
            }
            Err(SymphoniaError::ResetRequired) => {
                decoder.reset();
                continue;
            }
            Err(e) => {
                return Err(AudioError::Decode(format!("decode error: {e}")));
            }
        };

        let frames = decoded.frames();
        if frames == 0 {
            continue;
        }

        let spec = decoded.spec();
        if sample_rate == 0 {
            sample_rate = spec.rate();
        }
        if !start_known {
            // Symphonia frame `ts` has 0 at its own first kept frame; BASS position is `ts - extra_trim`.
            // The first packet that decodes can come after the one the seek landed on (an MP3 frame needs the bit
            // reservoir of the ones before it), so its own `pts` is used, not the seek result.
            start_known = true;
            let rate = f64::from(sample_rate.max(1));
            let first_ts = packet.pts.get() + if gapless { packet.trim_start.get() as i64 } else { 0 };
            let first_bass = first_ts - extra_trim as i64;
            // BASS lands on round(seconds * rate) (ChannelSeconds2Bytes then ChannelSetPosition; PROVEN: 3 positions).
            let target = wanted_start_ms.map_or(0, |ms| (ms * rate / 1000.0).round() as i64);
            if gapless || wanted_start_ms.is_some() {
                skip_frames = (target.max(0) - first_bass).max(0) as usize;
                first_frame = (first_bass + skip_frames as i64).max(0) as usize;
            } else {
                // gapless off, from the start: everything the decoder makes, the way the file is.
                skip_frames = 0;
            }
            max_frames = max_ms.map(|m| (m / 1000.0 * rate) as usize + skip_frames);
        }
        let ch = decoded.num_planes();
        if source_channels == 0 {
            source_channels = ch as u16;
        }

        scratch.clear();
        decoded.copy_to_vec_interleaved::<f32>(&mut scratch);

        match ch {
            0 => {}
            2 => emit!(&scratch),
            1 => {
                stereo.clear();
                stereo.reserve(frames * 2);
                for &s in &scratch {
                    stereo.push(s);
                    stereo.push(s);
                }
                emit!(&stereo);
            }
            n => {
                stereo.clear();
                stereo.reserve(frames * 2);
                for frame in scratch.chunks_exact(n) {
                    stereo.push(frame[0]);
                    stereo.push(frame[1]);
                }
                emit!(&stereo);
            }
        }
    }

    if sample_rate == 0 {
        return Err(AudioError::Decode("could not determine sample rate".into()));
    }

    if let Some(start) = wanted_start_ms
        && kept == 0
    {
        return Err(AudioError::Decode(format!("start {start} ms is beyond the end of the track")));
    }

    Ok(DecodeMeta {
        sample_rate,
        source_channels: source_channels.max(1),
        encoder_delay_frames,
        container_frames,
        first_frame,
        frames: kept,
    })
}

/// Resamples interleaved stereo `f32` PCM offline to `target_rate` using linear
/// interpolation (used once at load time for short hit-sound samples).
pub(crate) fn resample_stereo_offline(
    samples: &[f32],
    src_rate: u32,
    dst_rate: u32,
) -> Vec<f32> {
    let src_frames = samples.len() / 2;
    if src_frames == 0 || src_rate == dst_rate {
        return samples.to_vec();
    }

    let ratio = f64::from(src_rate) / f64::from(dst_rate);
    let dst_frames = ((src_frames as f64) / ratio).round().max(1.0) as usize;
    let mut out = Vec::with_capacity(dst_frames * 2);

    for i in 0..dst_frames {
        let pos = i as f64 * ratio;
        let idx = pos.floor() as usize;
        let frac = (pos - idx as f64) as f32;
        if idx + 1 < src_frames {
            let l0 = samples[idx * 2];
            let r0 = samples[idx * 2 + 1];
            let l1 = samples[(idx + 1) * 2];
            let r1 = samples[(idx + 1) * 2 + 1];
            out.push(l0 + (l1 - l0) * frac);
            out.push(r0 + (r1 - r0) * frac);
        } else if idx < src_frames {
            out.push(samples[idx * 2]);
            out.push(samples[idx * 2 + 1]);
        } else {
            out.push(0.0);
            out.push(0.0);
        }
    }

    out
}

/// Shares PCM as `Arc<[f32]>` with spare capacity dropped; load-time only, never on the callback thread.
pub(crate) fn freeze_samples(samples: Vec<f32>) -> Arc<[f32]> {
    // Arc copies only the live samples into its own allocation.
    Arc::from(samples)
}

/// A sample with no sound in it: what an empty or header-only skin file becomes.
pub(crate) fn silent_audio(sample_rate: u32) -> DecodedAudio {
    DecodedAudio {
        samples: Vec::new(),
        sample_rate,
        source_channels: 1,
        frames: 0,
        duration_ms: 0.0,
        encoder_delay_frames: None,
    }
}

/// True for a RIFF/WAVE file that carries no audio data: shorter than a bare
/// header, no `data` chunk, or a `data` chunk of 0 bytes.
fn wav_without_audio(bytes: &[u8]) -> bool {
    if bytes.len() < 12 || &bytes[0..4] != b"RIFF" || &bytes[8..12] != b"WAVE" {
        return false;
    }
    let mut at = 12usize;
    while at + 8 <= bytes.len() {
        let size = u32::from_le_bytes([bytes[at + 4], bytes[at + 5], bytes[at + 6], bytes[at + 7]])
            as usize;
        if &bytes[at..at + 4] == b"data" {
            // A size of 0, or a size that lies about a file that ends at the header.
            return size == 0 || at + 8 >= bytes.len();
        }
        at = at.saturating_add(8).saturating_add(size).saturating_add(size & 1);
    }
    true
}

/// Some skins (e.g. Cinia) mute samples with two complete Ogg pages containing
/// just the Vorbis identification, comment and setup packets. Never swallow a
/// partial page or a fourth packet, even when the decoder rejects the stream.
fn vorbis_headers_only(bytes: &[u8]) -> bool {
    if !bytes.starts_with(b"OggS\0\x02") || bytes.get(26..35) != Some(b"\x01\x1e\x01vorbis") {
        return false;
    }
    // The first page has one 30-byte identification packet.
    let Some(page) = bytes.get(58..) else { return false };
    if page.len() < 27 || !page.starts_with(b"OggS\0\0") || page[14..18] != bytes[14..18] {
        return false;
    }
    let end = 27 + usize::from(page[26]);
    let Some(laces) = page.get(27..end) else { return false };
    let mut data = &page[end..];
    let mut segments = laces.iter().copied();
    for tag in [b"\x03vorbis", b"\x05vorbis"] {
        let mut len = 0;
        loop {
            let Some(n) = segments.next() else { return false };
            len += usize::from(n);
            if n < 255 { break; }
        }
        if len > data.len() || !data[..len].starts_with(tag) {
            return false;
        }
        data = &data[len..];
    }
    data.is_empty() && segments.next().is_none()
}

/// Decodes a short sound (hit sound, skin sound). Like [`decode_audio_bytes`], but an
/// empty file and header-only WAV or Vorbis placeholders load as silence
/// (skins ship such placeholder files to mute a sound).
pub(crate) fn decode_sample_bytes(bytes: impl Into<Arc<Vec<u8>>>, gapless: bool) -> Result<DecodedAudio, AudioError> {
    let bytes = bytes.into();
    if bytes.is_empty() || wav_without_audio(&bytes) || vorbis_headers_only(&bytes) {
        return Ok(silent_audio(44_100));
    }
    if let Some(audio) = crate::riff_fallback::plain_pcm16_sample(&bytes) {
        return Ok(audio);
    }
    // symphonia turns down some WAVs that BASS plays (GSM, MS ADPCM, odd fmt chunk, cut-off data): decode those by hand.
    // Both the decoder and the fallback can borrow the same encoded file as the sound plan.
    match decode_audio_bytes(Arc::clone(&bytes), gapless) {
        Ok(d) => Ok(d),
        Err(e) if crate::riff_fallback::is_riff_wave(&bytes) => crate::riff_fallback::decode_riff_wave(&bytes).or(Err(e)),
        Err(e) => Err(e),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn header_only_vorbis_mutes_a_skin_sample_only_at_the_page_boundary() {
        let ogg = std::fs::read(crate::manifest_dir().join(
            "../../reference/upstream/osu/osu.Game.Tests/Resources/Samples/test-sample.ogg",
        )).unwrap();
        let end = ogg.windows(4).enumerate().filter(|(_, w)| *w == b"OggS").nth(2).unwrap().0;
        assert!(vorbis_headers_only(&ogg[..end]));
        assert_eq!(decode_sample_bytes(ogg[..end].to_vec(), true).unwrap().frames, 0);
        assert!(!vorbis_headers_only(&ogg[..end - 1]));
        assert!(!vorbis_headers_only(&ogg[..end + 1]));
        assert!(!vorbis_headers_only(&ogg));
    }

    #[test]
    fn sample_bytes_fall_back_to_riff_when_symphonia_rejects_the_file() {
        // GSM and MS ADPCM WAVs symphonia turns down: sharing the bytes with the symphonia decode must
        // still reach the RIFF fallback, bit-for-bit the direct fallback decode (these fixtures match
        // BASS in `riff_fallback::tests::bass_golden`).
        for name in ["riff/gsm_loud.wav", "riff/adpcm_mono.wav"] {
            let bytes = data(name);
            let ours = decode_sample_bytes(bytes.clone(), false).unwrap_or_else(|e| panic!("{name}: {e}"));
            let direct = crate::riff_fallback::decode_riff_wave(&bytes).unwrap();
            assert_eq!(ours.frames, direct.frames, "{name}");
            assert_eq!(ours.sample_rate, direct.sample_rate, "{name}");
            assert_eq!(
                ours.samples.iter().map(|s| s.to_bits()).collect::<Vec<_>>(),
                direct.samples.iter().map(|s| s.to_bits()).collect::<Vec<_>>(),
                "{name}: fallback samples changed"
            );
        }
    }

    #[test]
    fn sample_bytes_reject_garbage() {
        assert!(matches!(decode_sample_bytes(vec![0x13; 500], true), Err(AudioError::Decode(_))));
    }

    // Fixtures in `tests/data`: a 1 s tone with an onset at 20 ms, encoded by ffmpeg/LAME three ways, and what BASS
    // (osu-framework's TrackBass chain) decodes from each, made by the oracle:
    //   ffmpeg -f lavfi -i "aevalsrc=...:s=44100:d=1.0" -c:a libmp3lame -b:a 128k -write_xing 1 gap_info_cbr.mp3
    //   ffmpeg ...                                       -c:a libmp3lame -q:a 4                  gap_xing_vbr.mp3
    //   ffmpeg ...                                       -c:a libmp3lame -b:a 128k -write_xing 0 gap_no_tag.mp3
    //   lazer-oracle decode-head <mp3> --frames 4000 -o <name>.bass_head.json
    //   lazer-oracle decode-head <mp3> --frames 3000 --seek-ms 700 -o <name>.bass_seek700.json
    // The `.bass_*.json` files are 16-bit samples from BASS 2.4.18.3 (the oracle's `decode-head`).

    const NAMES: [&str; 3] = ["gap_info_cbr", "gap_xing_vbr", "gap_no_tag"];
    /// What the 16-bit quantisation and the decoders' rounding allow (observed: at most 13 on real songs).
    const TOLERANCE_LSB: f32 = 24.0;

    fn data(name: &str) -> Vec<u8> {
        std::fs::read(format!("{}/tests/data/{name}", crate::manifest_dir().display())).unwrap_or_else(|e| panic!("{name}: {e}"))
    }

    /// `(length_frames, samples)` of an oracle `decode-head` file.
    fn bass(name: &str) -> (usize, Vec<i16>) {
        let text = String::from_utf8(data(name)).unwrap();
        let number_after = |key: &str| -> usize {
            let at = text.find(key).unwrap_or_else(|| panic!("{key} missing in {name}")) + key.len();
            text[at..].split([',', '}']).next().unwrap().trim().parse().unwrap()
        };
        let from = text.find("\"samples\":[").expect("samples") + "\"samples\":[".len();
        let to = from + text[from..].find(']').expect("end of samples");
        let samples = text[from..to].split(',').map(|v| v.trim().parse::<i16>().unwrap()).collect();
        (number_after("\"length_frames\":"), samples)
    }

    /// Largest difference, in 16-bit steps, between our float frames and BASS's samples over `bass.len()` values.
    fn max_diff(ours: &[f32], bass: &[i16]) -> f32 {
        assert!(ours.len() >= bass.len(), "we decoded {} values, BASS golden has {}", ours.len(), bass.len());
        ours.iter().zip(bass).map(|(o, b)| (o * 32768.0).clamp(-32768.0, 32767.0).round() - f32::from(*b)).fold(0.0, |m, d: f32| m.max(d.abs()))
    }

    #[test]
    fn gapless_head_and_length_match_bass() {
        for name in NAMES {
            let (bass_frames, golden) = bass(&format!("{name}.bass_head.json"));
            let ours = decode_audio_bytes(data(&format!("{name}.mp3")), true).unwrap();
            assert_eq!(ours.frames, bass_frames, "{name}: frame count");
            let diff = max_diff(&ours.samples, &golden);
            assert!(diff <= TOLERANCE_LSB, "{name}: first {} frames differ by up to {diff} steps from BASS", golden.len() / 2);
        }
    }

    #[test]
    fn corrupt_frames_keep_their_time() {
        // BASS keeps the length and the timing of everything after a corrupt MP3 frame; so must we.
        let clean = data("gap_no_tag.mp3");
        let mut bad = clean.clone();
        let mut x = 12345u32;
        let mut hit = 0;
        let mut i = 6000;
        while hit < 3 && i + 40 < bad.len() {
            if bad[i] == 0xFF && bad[i + 1] & 0xFE == 0xFA {
                for k in 4..36 {
                    x = x.wrapping_mul(1664525).wrapping_add(1013904223);
                    bad[i + k] = (x >> 24) as u8;
                }
                hit += 1;
                i += 2000;
            } else {
                i += 1;
            }
        }
        assert_eq!(hit, 3);
        let a = decode_audio_bytes(clean, true).unwrap();
        let b = decode_audio_bytes(bad, true).unwrap();
        assert_eq!(b.frames, a.frames, "a corrupt frame must not shorten the track");
    }

    #[test]
    fn gapless_off_keeps_the_frames_bass_drops() {
        // The LAME tag says 576 encoder delay (+529 decoder delay = 1105); the untagged file keeps only the 529
        // decoder delay frames that BASS drops all the same.
        for (name, expected) in [("gap_info_cbr", 1105), ("gap_xing_vbr", 1105), ("gap_no_tag", 529)] {
            let on = decode_audio_bytes(data(&format!("{name}.mp3")), true).unwrap();
            let off = decode_audio_bytes(data(&format!("{name}.mp3")), false).unwrap();
            // Same audio, `expected` frames later (the end padding differs too, so only the front is compared).
            assert!(off.frames >= on.frames + expected, "{name}");
            assert_eq!(&off.samples[expected * 2..expected * 2 + 8000], &on.samples[..8000], "{name}");
        }
    }

    #[test]
    fn segment_starts_on_the_sample_bass_seeks_to() {
        // 700 ms is past SEEK_PREROLL_MS, so the container really is seeked (to 450 ms) and 250 ms are dropped.
        for name in NAMES {
            let (_, golden) = bass(&format!("{name}.bass_seek700.json"));
            let (seg, at) = decode_audio_range(data(&format!("{name}.mp3")), true, Some(700.0), Some(100.0), &|| false).unwrap();
            let bass_frame = (700.0_f64 * 44.1).round() as usize; // BASS: seek_frame 30870 for 700 ms
            assert_eq!((at * 44.1).round() as usize, bass_frame, "{name}: starts_at_ms {at}");
            let diff = max_diff(&seg.samples, &golden);
            assert!(diff <= TOLERANCE_LSB, "{name}: first {} frames after the seek differ by up to {diff} steps from BASS", golden.len() / 2);

            // And it is the same sample as a full decode has there.
            let full = decode_audio_bytes(data(&format!("{name}.mp3")), true).unwrap();
            let at_frame = bass_frame * 2;
            assert_eq!(&seg.samples[..6000], &full.samples[at_frame..at_frame + 6000], "{name}: segment equals the full decode");
        }
    }

    #[test]
    fn segment_from_near_the_start_is_trimmed_the_same_way() {
        // Below the preroll no seek happens: the front is trimmed to the wanted frame.
        let full = decode_audio_bytes(data("gap_no_tag.mp3"), true).unwrap();
        let (seg, at) = decode_audio_range(data("gap_no_tag.mp3"), true, Some(100.0), Some(50.0), &|| false).unwrap();
        assert_eq!((at * 44.1).round() as usize, 4410);
        assert_eq!(&seg.samples[..4000], &full.samples[4410 * 2..4410 * 2 + 4000]);
    }

    #[test]
    fn start_beyond_the_end_is_an_error() {
        let r = decode_audio_range(data("gap_info_cbr.mp3"), true, Some(5000.0), Some(100.0), &|| false);
        assert!(matches!(r, Err(AudioError::Decode(m)) if m.contains("beyond the end")));
    }

}
