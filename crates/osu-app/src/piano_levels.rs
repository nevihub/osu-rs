//! The welcome intro's piano sample as an amplitude source for the logo visualiser.
//!
//! lazer: osu.Game/Screens/Menu/IntroWelcome.cs `IntroWelcome.LogoArriving` (`reverbChannel = pianoReverb.Play();
//! intro.LogoVisualisation.AddAmplitudeSource(reverbChannel)`): the visualiser adds the 256 frequency bins of that sample channel to the music's.
//! `BassAmplitudeProcessor` takes them with `ChannelGetData(..., DataFlags.FFT512)`: a Hann-windowed 512-point FFT of the newest frames.
//!
//! The audio engine keeps no readable copy of a sample (`osu-audio` is another worker's folder), so the file is decoded here once and the bins
//! are computed from it at the time since the sample started.
//!
//! shortcut: the scale of the bins is `osu-audio`'s `levels.rs` (`2 / sum(hann)`, a LEAD there: BASS does not document its FFT scale), and the
//! decode is symphonia's without osu-audio's gapless trimming, so the position can be off by the encoder delay (about 1 ms to 25 ms). The
//! position is the wall time since the intro started, not the mixer's voice position. Upgrade: `AudioEngine::sample_levels(id, since_ms, &mut
//! MusicLevels)` in osu-audio, reading the decoded sample it already holds and its `Tables::magnitudes`.

use std::io::Cursor;
use symphonia::core::codecs::audio::AudioDecoderOptions;
use symphonia::core::formats::probe::Hint;
use symphonia::core::formats::{FormatOptions, TrackType};
use symphonia::core::io::{MediaSourceStream, MediaSourceStreamOptions};
use symphonia::core::meta::MetadataOptions;

/// `ChannelAmplitudes.AMPLITUDES_SIZE`
pub const BINS: usize = 256;
/// `DataFlags.FFT512`
const FFT_SIZE: usize = 512;
/// A full-scale sine on a bin reads 1.0 (`osu-audio`'s `FFT_SCALE`).
const FFT_SCALE: f32 = 2.0 / (FFT_SIZE as f32 / 2.0);

/// A decoded sample, mixed to one channel.
pub struct PianoLevels {
    mono: Vec<f32>,
    rate: u32,
}

impl PianoLevels {
    /// Decodes an audio file (the `.mp3` or `.wav` of the sample); `None` when it cannot be read.
    pub fn decode(bytes: Vec<u8>) -> Option<PianoLevels> {
        let mss = MediaSourceStream::new(Box::new(Cursor::new(bytes)), MediaSourceStreamOptions::default());
        let mut format = symphonia::default::get_probe().probe(&Hint::new(), mss, FormatOptions::default(), MetadataOptions::default()).ok()?;
        let (track_id, params) = {
            let track = format.tracks().iter().find(|t| t.track_type() == Some(TrackType::Audio))?;
            (track.id, track.codec_params.as_ref()?.audio()?.clone())
        };
        let mut decoder = symphonia::default::get_codecs().make_audio_decoder(&params, &AudioDecoderOptions::default()).ok()?;
        let mut rate = params.sample_rate.unwrap_or(0);
        let mut mono = Vec::new();
        let mut scratch: Vec<f32> = Vec::new();
        while let Ok(Some(packet)) = format.next_packet() {
            if packet.track_id != track_id {
                continue;
            }
            let Ok(decoded) = decoder.decode(&packet) else { continue };
            let channels = decoded.num_planes().max(1);
            if rate == 0 {
                rate = decoded.spec().rate();
            }
            scratch.clear();
            decoded.copy_to_vec_interleaved::<f32>(&mut scratch);
            // `ChannelGetData` mixes the channels to one before the FFT
            mono.extend(scratch.chunks_exact(channels).map(|f| f.iter().sum::<f32>() / channels as f32));
        }
        (rate > 0 && !mono.is_empty()).then_some(PianoLevels { mono, rate })
    }

    /// The sample's length in ms.
    pub fn length_ms(&self) -> f64 {
        self.mono.len() as f64 * 1000.0 / f64::from(self.rate)
    }

    /// The 256 frequency bins at `since_ms` after the sample started: the FFT of the newest 512 frames up to that position (frames before the
    /// start are zero). `None` once the sample has ended (a stopped channel reads as `ChannelAmplitudes.Empty`) or before it started.
    pub fn bins_at(&self, since_ms: f64, out: &mut [f32; BINS]) -> bool {
        if since_ms < 0.0 || since_ms >= self.length_ms() {
            return false;
        }
        let end = ((since_ms * f64::from(self.rate) / 1000.0) as usize + 1).min(self.mono.len());
        let mut frames = [0.0f32; FFT_SIZE];
        let have = end.min(FFT_SIZE);
        frames[FFT_SIZE - have..].copy_from_slice(&self.mono[end - have..end]);
        magnitudes(&frames, out);
        true
    }
}

/// Hann window, radix-2 FFT, the first `BINS` magnitudes times `FFT_SCALE` (`osu-audio::levels::Tables::magnitudes`).
fn magnitudes(samples: &[f32; FFT_SIZE], out: &mut [f32; BINS]) {
    let mut re = [0.0f32; FFT_SIZE];
    let mut im = [0.0f32; FFT_SIZE];
    for (n, sample) in samples.iter().enumerate() {
        let w = (0.5 - 0.5 * (std::f64::consts::TAU * n as f64 / FFT_SIZE as f64).cos()) as f32;
        re[n.reverse_bits() >> (usize::BITS - FFT_SIZE.trailing_zeros())] = sample * w;
    }
    let mut half = 1;
    while half < FFT_SIZE {
        let step = FFT_SIZE / (half * 2);
        let mut start = 0;
        while start < FFT_SIZE {
            for j in 0..half {
                let a = -std::f64::consts::TAU * (j * step) as f64 / FFT_SIZE as f64;
                let (wr, wi) = (a.cos() as f32, a.sin() as f32);
                let (p, q) = (start + j, start + j + half);
                let tr = re[q] * wr - im[q] * wi;
                let ti = re[q] * wi + im[q] * wr;
                re[q] = re[p] - tr;
                im[q] = im[p] - ti;
                re[p] += tr;
                im[p] += ti;
            }
            start += half * 2;
        }
        half *= 2;
    }
    for (k, o) in out.iter_mut().enumerate() {
        *o = (re[k] * re[k] + im[k] * im[k]).sqrt() * FFT_SCALE;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_sine_on_a_bin_reads_one_and_silence_reads_zero() {
        let hz_bin = 20usize;
        let mut frames = [0.0f32; FFT_SIZE];
        for (n, f) in frames.iter_mut().enumerate() {
            *f = (std::f32::consts::TAU * hz_bin as f32 * n as f32 / FFT_SIZE as f32).sin();
        }
        let mut out = [0.0f32; BINS];
        magnitudes(&frames, &mut out);
        assert!((out[hz_bin] - 1.0).abs() < 0.02, "bin {hz_bin} reads {}", out[hz_bin]);
        assert!(out[hz_bin + 8] < 0.01);
        magnitudes(&[0.0; FFT_SIZE], &mut out);
        assert!(out.iter().all(|v| *v == 0.0));
    }

    #[test]
    fn the_real_piano_sample_has_bins_while_it_plays_and_none_after() {
        let file = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../.assets/lazer/Samples.Intro.Welcome.welcome_piano.mp3");
        let Ok(bytes) = std::fs::read(&file) else {
            eprintln!("skipped: no {}", file.display());
            return;
        };
        let p = PianoLevels::decode(bytes).expect("the piano sample decodes");
        assert!(p.length_ms() > 500.0, "length {}", p.length_ms());
        let mut out = [0.0f32; BINS];
        let loud = (0..(p.length_ms() as usize / 20)).filter(|i| p.bins_at(*i as f64 * 20.0, &mut out) && out.iter().any(|v| *v > 0.01)).count();
        assert!(loud > 5, "only {loud} windows have bins");
        assert!(!p.bins_at(p.length_ms() + 1.0, &mut out));
    }
}
