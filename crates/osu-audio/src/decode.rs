//! Full-in-memory audio decoding via `symphonia` 0.6 (MP3, OGG Vorbis, WAV).
//!
//! MP3 encoder delay / gapless behavior in Symphonia 0.6:
//! - `AudioDecoderOptions::gapless` defaults to `true`
//!   (`symphonia-core-0.6.1/src/codecs/audio.rs:215-226`).
//! - `MpaReader::try_new` reads LAME/Lavf/Lavc Xing/Info tags and sets
//!   `track.delay = 528 + 1 + (trim >> 12)` (`symphonia-bundle-mp3-0.6.1/src/demuxer.rs:432-480, 851-859`).
//! - When `gapless` is `true`, `MpaDecoder::decode_inner` trims leading delay
//!   and trailing padding frames (`symphonia-bundle-mp3-0.6.1/src/decoder.rs:130-132`).

use std::io::Cursor;

use symphonia::core::codecs::audio::AudioDecoderOptions;
use symphonia::core::errors::Error as SymphoniaError;
use symphonia::core::formats::probe::Hint;
use symphonia::core::formats::{FormatOptions, TrackType};
use symphonia::core::io::{MediaSourceStream, MediaSourceStreamOptions};
use symphonia::core::meta::MetadataOptions;

use crate::AudioError;

/// Decoded interleaved stereo `f32` PCM audio held fully in memory.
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

/// Decodes MP3, OGG Vorbis, or WAV bytes fully into interleaved stereo `f32` PCM.
pub(crate) fn decode_audio_bytes(bytes: Vec<u8>, gapless: bool) -> Result<DecodedAudio, AudioError> {
    if bytes.is_empty() {
        return Err(AudioError::Decode("empty audio buffer".into()));
    }

    let mss = MediaSourceStream::new(Box::new(Cursor::new(bytes)), MediaSourceStreamOptions::default());

    let mut format = symphonia::default::get_probe()
        .probe(
            &Hint::new(),
            mss,
            FormatOptions::default(),
            MetadataOptions::default(),
        )
        .map_err(|e| AudioError::Decode(format!("failed to probe audio format: {e}")))?;

    let (track_id, audio_params, encoder_delay_frames) = {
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
        (track.id, params, track.delay)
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

    let mut stereo_samples: Vec<f32> = Vec::new();
    let mut scratch: Vec<f32> = Vec::new();

    loop {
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
                // Tolerate a lone corrupt frame at boundaries (common in older osu! MP3s).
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
        let ch = decoded.num_planes();
        if source_channels == 0 {
            source_channels = ch as u16;
        }

        scratch.clear();
        decoded.copy_to_vec_interleaved::<f32>(&mut scratch);

        match ch {
            0 => {}
            1 => {
                stereo_samples.reserve(frames * 2);
                for &s in &scratch {
                    stereo_samples.push(s);
                    stereo_samples.push(s);
                }
            }
            2 => {
                stereo_samples.extend_from_slice(&scratch);
            }
            n => {
                stereo_samples.reserve(frames * 2);
                for frame in scratch.chunks_exact(n) {
                    stereo_samples.push(frame[0]);
                    stereo_samples.push(frame[1]);
                }
            }
        }
    }

    if sample_rate == 0 {
        return Err(AudioError::Decode("could not determine sample rate".into()));
    }

    let frames = stereo_samples.len() / 2;
    let duration_ms = (frames as f64 / f64::from(sample_rate)) * 1000.0;

    Ok(DecodedAudio {
        samples: stereo_samples,
        sample_rate,
        source_channels: source_channels.max(1),
        frames,
        duration_ms,
        encoder_delay_frames,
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

/// Decodes a short sound (hit sound, skin sound). Like [`decode_audio_bytes`], but an
/// empty file and a WAV with a header and no audio load as silence, not as an error
/// (skins ship such placeholder files to mute a sound).
pub(crate) fn decode_sample_bytes(bytes: Vec<u8>, gapless: bool) -> Result<DecodedAudio, AudioError> {
    if bytes.is_empty() || wav_without_audio(&bytes) {
        return Ok(silent_audio(44_100));
    }
    decode_audio_bytes(bytes, gapless)
}
