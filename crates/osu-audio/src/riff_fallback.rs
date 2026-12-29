//! A small RIFF/WAVE decoder for the files symphonia 0.6 turns down but BASS (lazer's decoder) plays.
//!
//! Skins ship such files (found by scanning every `.wav` of the user's 892 distinct skin sounds; symphonia rejects
//! 9, one of them empty): GSM 6.10 (tag 0x31), Microsoft ADPCM (tag 2), PCM with a `fmt ` chunk symphonia calls
//! malformed (26 bytes), and files whose `data`/`LIST` chunk size is larger than the file (cut off). Windows' ACM
//! codecs (which BASS uses for tags it does not decode itself) handle GSM and MS ADPCM; this module does the same by hand.
//! It also takes plain PCM (8/16/24/32-bit, float, WAVE_FORMAT_EXTENSIBLE) so a damaged header of any of those
//! still plays; a cut-off data chunk plays up to the end of the file.
//!
//! PROVEN against BASS (`bass_golden` tests, oracle `decode-sample`): GSM and MS ADPCM sample values are bit-exact,
//! frame counts match (a `fact` chunk caps a compressed file, see `decode_riff_wave`), and so do the cut-off,
//! odd-fmt, junk-chunk and header-only cases. The GSM test vectors are one real (very quiet) skin file and one loud
//! synthetic file made with libgsm via ffmpeg, so the whole decoder path is exercised.
//! Not handled: IMA ADPCM (tag 0x11), MP3-in-WAV (tag 0x55) and others; they stay an error.

use crate::decode::DecodedAudio;
use crate::AudioError;

fn err(msg: &str) -> AudioError {
    AudioError::Decode(format!("riff fallback: {msg}"))
}

struct Fmt {
    tag: u16,
    channels: usize,
    rate: u32,
    block_align: usize,
    bits: usize,
}

/// True for bytes that start a RIFF/WAVE file.
pub(crate) fn is_riff_wave(b: &[u8]) -> bool {
    b.len() >= 12 && &b[0..4] == b"RIFF" && &b[8..12] == b"WAVE"
}

fn u16le(b: &[u8], at: usize) -> u16 {
    u16::from_le_bytes([b[at], b[at + 1]])
}

fn u32le(b: &[u8], at: usize) -> u32 {
    u32::from_le_bytes([b[at], b[at + 1], b[at + 2], b[at + 3]])
}

/// A complete stereo or mono 16-bit sample with exactly the standard two chunks.
/// Decode straight into the interleaved buffer. Leave extensions, metadata,
/// partial frames, placeholders and inconsistent headers to the regular path.
pub(crate) fn plain_pcm16_sample(b: &[u8]) -> Option<DecodedAudio> {
    if b.len() <= 44 || !is_riff_wave(b) || &b[12..22] != b"fmt \x10\0\0\0\x01\0"
        || &b[34..40] != b"\x10\0data" || u32le(b, 4) as usize != b.len() - 8 || u32le(b, 40) as usize != b.len() - 44
    {
        return None;
    }
    let channels = u16le(b, 22);
    let rate = u32le(b, 24);
    if !matches!(channels, 1 | 2) || !(8_000..=192_000).contains(&rate) {
        return None;
    }
    let align = channels * 2;
    let data = &b[44..];
    if u16le(b, 32) != align || u32le(b, 28) != rate * u32::from(align) || !data.len().is_multiple_of(usize::from(align)) {
        return None;
    }
    let frames = data.len() / usize::from(align);
    let pcm = data.as_chunks::<2>().0.iter().map(|&v| f32::from(i16::from_le_bytes(v)) / 32_768.0);
    let samples = if channels == 1 { pcm.flat_map(|v| [v, v]).collect() } else { pcm.collect() };
    Some(DecodedAudio {
        samples, sample_rate: rate, source_channels: channels, frames,
        duration_ms: (frames as f64 / f64::from(rate)) * 1000.0, encoder_delay_frames: None,
    })
}

/// Walks the chunks; a chunk that claims more than the file holds ends at the end of the file.
/// Returns the `fmt ` chunk, the `data` chunk and the `fact` sample count (frames per channel) if one comes first.
fn find_chunks(b: &[u8]) -> (Option<&[u8]>, Option<&[u8]>, Option<usize>) {
    let (mut fmt, mut data, mut fact) = (None, None, None);
    let mut at = 12usize;
    while at + 8 <= b.len() {
        let id = &b[at..at + 4];
        let size = u32le(b, at + 4) as usize;
        let start = at + 8;
        let end = start.saturating_add(size).min(b.len());
        if id == b"fmt " && fmt.is_none() {
            fmt = Some(&b[start..end]);
        } else if id == b"fact" && fact.is_none() && end - start >= 4 {
            fact = Some(u32le(b, start) as usize);
        } else if id == b"data" {
            data = Some(&b[start..end]);
            break;
        }
        at = start.saturating_add(size).saturating_add(size & 1);
    }
    (fmt, data, fact)
}

pub(crate) fn decode_riff_wave(b: &[u8]) -> Result<DecodedAudio, AudioError> {
    if !is_riff_wave(b) {
        return Err(err("not a RIFF/WAVE file"));
    }
    let (fmt, data, fact) = find_chunks(b);
    let fmt = fmt.filter(|f| f.len() >= 16).ok_or_else(|| err("no usable fmt chunk"))?;
    let data = data.ok_or_else(|| err("no data chunk"))?;
    let mut f = Fmt {
        tag: u16le(fmt, 0),
        channels: usize::from(u16le(fmt, 2)),
        rate: u32le(fmt, 4),
        block_align: usize::from(u16le(fmt, 12)),
        bits: usize::from(u16le(fmt, 14)),
    };
    if f.tag == 0xFFFE {
        // WAVE_FORMAT_EXTENSIBLE: the real tag is the first two bytes of the sub-format GUID.
        if fmt.len() < 26 {
            return Err(err("short extensible fmt chunk"));
        }
        f.tag = u16le(fmt, 24);
    }
    if f.channels == 0 || f.rate == 0 {
        return Err(err("zero channels or rate"));
    }
    let per_channel: Vec<Vec<f32>> = match f.tag {
        1 | 3 => decode_pcm(&f, data)?,
        2 => decode_ms_adpcm(&f, fmt, data)?,
        0x31 => decode_gsm_wav49(&f, data)?,
        t => return Err(err(&format!("unsupported format tag {t:#06x}"))),
    };
    let mut frames = per_channel.iter().map(Vec::len).min().unwrap_or(0);
    if let (2 | 0x31, Some(fact @ 1..)) = (f.tag, fact) {
        // BASS (ACM codecs, oracle) stops a compressed file at the `fact` chunk's sample count, which is shorter than
        // the whole blocks decode to (PROVEN on the 5 skin files that carry one, see `bass_golden`). A `fact` of 0 or one above
        // the decoded length changes nothing, and PCM ignores `fact` (PROVEN: `edge_adpcm_fact0`, `edge_adpcm_factbig`, `edge_pcm_fact_short`).
        frames = frames.min(fact);
    }
    let mut samples = Vec::with_capacity(frames * 2);
    for i in 0..frames {
        let l = per_channel[0][i];
        let r = if per_channel.len() > 1 { per_channel[1][i] } else { l };
        samples.push(l);
        samples.push(r);
    }
    Ok(DecodedAudio {
        samples,
        sample_rate: f.rate,
        source_channels: f.channels as u16,
        frames,
        duration_ms: frames as f64 * 1000.0 / f64::from(f.rate),
        encoder_delay_frames: None,
    })
}

fn decode_pcm(f: &Fmt, data: &[u8]) -> Result<Vec<Vec<f32>>, AudioError> {
    if !matches!((f.tag, f.bits), (1, 8 | 16 | 24 | 32) | (3, 32 | 64)) {
        return Err(err(&format!("unsupported PCM layout tag {} bits {}", f.tag, f.bits)));
    }
    let bytes = f.bits / 8;
    let frame_bytes = bytes * f.channels;
    let mut out = vec![Vec::with_capacity(data.len() / frame_bytes); f.channels];
    for frame in data.chunks_exact(frame_bytes) {
        for (c, s) in frame.chunks_exact(bytes).enumerate() {
            let v = match (f.tag, f.bits) {
                (1, 8) => (f32::from(s[0]) - 128.0) / 128.0,
                (1, 16) => f32::from(i16::from_le_bytes([s[0], s[1]])) / 32768.0,
                (1, 24) => (i32::from_le_bytes([0, s[0], s[1], s[2]]) >> 8) as f32 / 8_388_608.0,
                (1, _) => i32::from_le_bytes([s[0], s[1], s[2], s[3]]) as f32 / 2_147_483_648.0,
                (_, 32) => f32::from_le_bytes([s[0], s[1], s[2], s[3]]),
                _ => f64::from_le_bytes([s[0], s[1], s[2], s[3], s[4], s[5], s[6], s[7]]) as f32,
            };
            out[c].push(v);
        }
    }
    Ok(out)
}

const MS_COEF: [(i32, i32); 7] = [(256, 0), (512, -256), (0, 0), (192, 64), (240, 0), (460, -208), (392, -232)];
const MS_ADAPT: [i32; 16] = [230, 230, 230, 230, 307, 409, 512, 614, 768, 614, 512, 409, 307, 230, 230, 230];

fn decode_ms_adpcm(f: &Fmt, fmt: &[u8], data: &[u8]) -> Result<Vec<Vec<f32>>, AudioError> {
    let ch = f.channels;
    if f.bits != 4 || ch > 2 || f.block_align < 7 * ch {
        return Err(err("unsupported MS ADPCM layout"));
    }
    // The fmt extra holds samples-per-block and the coefficient pairs; use them when present, else the standard 7.
    let mut coefs = MS_COEF.to_vec();
    if fmt.len() >= 22 {
        let n = usize::from(u16le(fmt, 20));
        if n >= 1 && fmt.len() >= 22 + 4 * n {
            coefs = (0..n)
                .map(|i| (i32::from(u16le(fmt, 22 + 4 * i) as i16), i32::from(u16le(fmt, 24 + 4 * i) as i16)))
                .collect();
        }
    }
    let mut out = vec![Vec::new(); ch];
    for block in data.chunks(f.block_align) {
        if block.len() < 7 * ch {
            break;
        }
        let mut pred = [0usize; 2];
        let mut delta = [0i32; 2];
        let mut s1 = [0i32; 2];
        let mut s2 = [0i32; 2];
        for c in 0..ch {
            pred[c] = usize::from(block[c]).min(coefs.len() - 1);
            delta[c] = i32::from(u16le(block, ch + 2 * c) as i16);
            s1[c] = i32::from(u16le(block, 3 * ch + 2 * c) as i16);
            s2[c] = i32::from(u16le(block, 5 * ch + 2 * c) as i16);
        }
        for c in 0..ch {
            out[c].push(s2[c] as f32 / 32768.0);
        }
        for c in 0..ch {
            out[c].push(s1[c] as f32 / 32768.0);
        }
        let mut c = 0usize;
        for &byte in &block[7 * ch..] {
            for nib in [byte >> 4, byte & 15] {
                let (c1, c2) = coefs[pred[c]];
                let signed = i32::from(nib) - if nib >= 8 { 16 } else { 0 };
                let p = ((s1[c] * c1 + s2[c] * c2) >> 8) + signed * delta[c];
                let p = p.clamp(-32768, 32767);
                s2[c] = s1[c];
                s1[c] = p;
                delta[c] = ((MS_ADAPT[usize::from(nib)] * delta[c]) >> 8).max(16);
                out[c].push(p as f32 / 32768.0);
                c = (c + 1) % ch;
            }
        }
    }
    Ok(out)
}

// ---- GSM 6.10 (ETSI 06.10, as libgsm implements it), WAV49 packing: 65 bytes = 2 frames of 160 samples. ----

fn add(a: i32, b: i32) -> i32 {
    (a + b).clamp(-32768, 32767)
}
fn sub(a: i32, b: i32) -> i32 {
    (a - b).clamp(-32768, 32767)
}
/// Rounded 16x16 multiply (the spec's `mult_r`); -32768 * -32768 saturates like libgsm's.
fn mult_r(a: i32, b: i32) -> i32 {
    ((a * b + 16384) >> 15).min(32767)
}

struct BitReader<'a> {
    b: &'a [u8],
    at: usize,
}

impl BitReader<'_> {
    /// `n` bits, least significant bit of each byte first.
    fn take(&mut self, n: usize) -> i32 {
        let mut v = 0;
        for i in 0..n {
            let bit = (self.b[self.at >> 3] >> (self.at & 7)) & 1;
            v |= i32::from(bit) << i;
            self.at += 1;
        }
        v
    }
}

#[derive(Default)]
struct GsmState {
    /// Reconstructed short-term residual: 120 history samples then the current 40.
    drp: Vec<i32>,
    nrp: i32,
    v: [i32; 9],
    larpp_prev: [i32; 8],
    msr: i32,
}

struct GsmFrame {
    larc: [i32; 8],
    nc: [i32; 4],
    bc: [i32; 4],
    mc: [i32; 4],
    xmaxc: [i32; 4],
    xmc: [[i32; 13]; 4],
}

fn read_frame(r: &mut BitReader) -> GsmFrame {
    let mut fr = GsmFrame { larc: [0; 8], nc: [0; 4], bc: [0; 4], mc: [0; 4], xmaxc: [0; 4], xmc: [[0; 13]; 4] };
    for (i, bits) in [6, 6, 5, 5, 4, 4, 3, 3].into_iter().enumerate() {
        fr.larc[i] = r.take(bits);
    }
    for j in 0..4 {
        fr.nc[j] = r.take(7);
        fr.bc[j] = r.take(2);
        fr.mc[j] = r.take(2);
        fr.xmaxc[j] = r.take(6);
        for slot in &mut fr.xmc[j] {
            *slot = r.take(3);
        }
    }
    fr
}

fn gsm_decode_frame(s: &mut GsmState, fr: &GsmFrame, out: &mut Vec<f32>) {
    const FAC: [i32; 8] = [18431, 20479, 22527, 24575, 26623, 28671, 30719, 32767];
    const QLB: [i32; 4] = [3277, 11469, 21299, 32767];
    const MIC: [i32; 8] = [-32, -32, -16, -16, -8, -8, -4, -4];
    const INVA: [i32; 8] = [13107, 13107, 13107, 13107, 19223, 17476, 31454, 29708];
    const B: [i32; 8] = [0, 0, 2048, -2560, 94, -1792, -341, -1144];
    if s.drp.is_empty() {
        s.drp = vec![0; 160];
        s.nrp = 40;
    }

    // Decoded log-area ratios.
    let mut larpp = [0i32; 8];
    for i in 0..8 {
        let mut t = (fr.larc[i] + MIC[i]) << 10;
        t = sub(t, B[i] << 1);
        t = mult_r(INVA[i], t);
        larpp[i] = add(t, t);
    }

    // RPE and long-term synthesis for the four sub-frames.
    let mut wt = [0i32; 160];
    for j in 0..4 {
        let xmaxc = fr.xmaxc[j];
        let mut exp = 0;
        if xmaxc > 15 {
            exp = (xmaxc >> 3) - 1;
        }
        let mut mant = xmaxc - (exp << 3);
        if mant == 0 {
            exp = -4;
            mant = 7;
        } else {
            while mant <= 7 {
                mant = (mant << 1) | 1;
                exp -= 1;
            }
            mant -= 8;
        }
        let t1 = FAC[mant as usize];
        let t2 = 6 - exp;
        let t3 = if t2 >= 1 { 1 << (t2 - 1) } else { 0 };
        let mut erp = [0i32; 40];
        for i in 0..13 {
            let mut t = (fr.xmc[j][i] << 1) - 7;
            t <<= 12;
            t = mult_r(t1, t);
            t = add(t, t3);
            erp[fr.mc[j] as usize + 3 * i] = t >> t2;
        }
        let mut nr = fr.nc[j];
        if !(40..=120).contains(&nr) {
            nr = s.nrp;
        }
        s.nrp = nr;
        let brp = QLB[fr.bc[j] as usize];
        for (k, e) in erp.into_iter().enumerate() {
            let past = s.drp[120 + k - nr as usize];
            s.drp[120 + k] = add(e, mult_r(brp, past));
        }
        wt[j * 40..j * 40 + 40].copy_from_slice(&s.drp[120..160]);
        s.drp.copy_within(40..160, 0);
    }

    // Short-term synthesis with interpolated reflection coefficients.
    let mut sr = [0i32; 160];
    let prev = s.larpp_prev;
    let segments = [(0usize, 13usize), (13, 27), (27, 40), (40, 160)];
    for (seg, &(from, to)) in segments.iter().enumerate() {
        let mut larp = [0i32; 8];
        for i in 0..8 {
            let (p, c) = (prev[i], larpp[i]);
            let l = match seg {
                0 => add(add(p >> 2, c >> 2), p >> 1),
                1 => add(p >> 1, c >> 1),
                2 => add(add(p >> 2, c >> 2), c >> 1),
                _ => c,
            };
            let t = l.abs();
            let t = if t < 11059 {
                t << 1
            } else if t < 20070 {
                t + 11059
            } else {
                add(t >> 2, 26112)
            };
            larp[i] = if l < 0 { -t } else { t };
        }
        for k in from..to {
            let mut sri = wt[k];
            for i in (1..=8).rev() {
                sri = sub(sri, mult_r(larp[i - 1], s.v[i - 1]));
                s.v[i] = add(s.v[i - 1], mult_r(larp[i - 1], sri));
            }
            sr[k] = sri;
            s.v[0] = sri;
        }
    }
    s.larpp_prev = larpp;

    // De-emphasis and truncation to 13 bits.
    for v in sr {
        s.msr = add(v, mult_r(s.msr, 28180));
        let o = add(s.msr, s.msr) & !7;
        out.push(o as f32 / 32768.0);
    }
}

fn decode_gsm_wav49(f: &Fmt, data: &[u8]) -> Result<Vec<Vec<f32>>, AudioError> {
    if f.channels != 1 {
        return Err(err("GSM 6.10 with more than one channel"));
    }
    let block = f.block_align.max(65);
    let mut state = GsmState::default();
    let mut out = Vec::new();
    for b in data.chunks_exact(block) {
        let mut r = BitReader { b, at: 0 };
        for _ in 0..2 {
            let fr = read_frame(&mut r);
            gsm_decode_frame(&mut state, &fr, &mut out);
        }
    }
    Ok(vec![out])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[allow(clippy::too_many_arguments)]
    fn wav(tag: u16, ch: u16, rate: u32, block_align: u16, bits: u16, fmt_extra: &[u8], data: &[u8], claimed: u32) -> Vec<u8> {
        let mut v = b"RIFF\0\0\0\0WAVE".to_vec();
        v.extend(b"fmt ");
        v.extend((16 + fmt_extra.len() as u32).to_le_bytes());
        v.extend(tag.to_le_bytes());
        v.extend(ch.to_le_bytes());
        v.extend(rate.to_le_bytes());
        v.extend((rate * u32::from(block_align)).to_le_bytes());
        v.extend(block_align.to_le_bytes());
        v.extend(bits.to_le_bytes());
        v.extend(fmt_extra);
        v.extend(b"data");
        v.extend(claimed.to_le_bytes());
        v.extend(data);
        v
    }

    fn standard_pcm16(channels: u16, rate: u32, data: &[u8]) -> Vec<u8> {
        let mut sample = wav(1, channels, rate, 2 * channels, 16, &[], data, data.len() as u32);
        sample[4..8].copy_from_slice(&(36 + data.len() as u32).to_le_bytes());
        sample
    }

    #[test]
    fn plain_pcm16_matches_the_general_decoder_for_every_signed_sample_value() {
        use crate::decode::{decode_audio_bytes, decode_sample_bytes};
        let data: Vec<_> = (i16::MIN..=i16::MAX).flat_map(i16::to_le_bytes).collect();
        for (channels, rate) in [(1, 44_100), (2, 48_000)] {
            for len in [2 * usize::from(channels), 10_004, data.len()] {
                let wav = standard_pcm16(channels, rate, &data[..len]);
                let direct = plain_pcm16_sample(&wav).unwrap();
                for gapless in [false, true] {
                    let expected = decode_audio_bytes(wav.clone(), gapless).unwrap();
                    let loaded = decode_sample_bytes(wav.clone(), gapless).unwrap();
                    for d in [&direct, &loaded] {
                        assert_eq!((d.frames, d.sample_rate, d.source_channels), (expected.frames, expected.sample_rate, expected.source_channels));
                        assert_eq!(d.duration_ms.to_bits(), expected.duration_ms.to_bits());
                        assert_eq!(d.encoder_delay_frames, expected.encoder_delay_frames);
                        assert!(d.samples.iter().map(|v| v.to_bits()).eq(expected.samples.iter().map(|v| v.to_bits())));
                    }
                }
            }
        }
    }

    #[test]
    fn non_standard_wavs_stay_on_the_general_path() {
        let valid = standard_pcm16(2, 44_100, &[0; 8]);
        for i in 0..valid.len() {
            assert!(plain_pcm16_sample(&valid[..i]).is_none());
        }
        for at in [0, 4, 8, 12, 16, 20, 22, 24, 28, 32, 34, 36, 40] {
            let mut changed = valid.clone();
            changed[at] ^= 1;
            assert!(plain_pcm16_sample(&changed).is_none(), "header field at {at}");
        }
        assert!(plain_pcm16_sample(&standard_pcm16(2, 48_000, &[0; 6])).is_none());
        assert!(plain_pcm16_sample(&standard_pcm16(1, 48_000, &[])).is_none());
        assert!(plain_pcm16_sample(&standard_pcm16(1, 0, &[0; 8])).is_none());
    }

    #[test]
    fn gsm_wav49_decodes_to_audio_of_the_right_length() {
        // A GSM block of 65 bytes with a pseudo-random but valid payload: 2 x 160 samples, finite and in range.
        let mut x = 7u32;
        let payload: Vec<u8> = (0..130)
            .map(|_| {
                x = x.wrapping_mul(1664525).wrapping_add(1013904223);
                (x >> 24) as u8
            })
            .collect();
        let b = wav(0x31, 1, 8000, 65, 0, &[2, 0, 0x40, 0x01], &payload, 130);
        let d = decode_riff_wave(&b).unwrap();
        assert_eq!(d.frames, 640);
        assert_eq!(d.sample_rate, 8000);
        assert!(d.samples.iter().all(|s| s.is_finite() && s.abs() <= 1.0));
        assert!(d.samples.iter().any(|s| *s != 0.0));
    }

    // An all-zero GSM block is not silence (BASS and libgsm give a peak of 5472 for it): it is one of the fixtures of
    // `bass_golden` (`edge_gsm_zero_params`), which holds the exact values.

    #[test]
    fn ms_adpcm_block_starts_with_its_two_header_samples() {
        // One mono block of 7 header bytes + 2 data bytes: predictor 0, delta 16, s1 = 1000, s2 = 500.
        let mut blk = vec![0u8];
        blk.extend(16i16.to_le_bytes());
        blk.extend(1000i16.to_le_bytes());
        blk.extend(500i16.to_le_bytes());
        blk.extend([0x00, 0x00]);
        let b = wav(2, 1, 22050, blk.len() as u16, 4, &[], &blk, blk.len() as u32);
        let d = decode_riff_wave(&b).unwrap();
        assert_eq!(d.frames, 6);
        assert!((d.samples[0] * 32768.0 - 500.0).abs() < 0.5);
        assert!((d.samples[2] * 32768.0 - 1000.0).abs() < 0.5);
    }

    #[test]
    fn cut_off_data_chunk_plays_what_is_there() {
        // The data chunk says 1000 bytes, the file has 8: four 16-bit mono samples, like BASS reading to the end.
        let data: Vec<u8> = [0i16, 16384, -16384, 8192].iter().flat_map(|s| s.to_le_bytes()).collect();
        let b = wav(1, 1, 44100, 2, 16, &[], &data, 1000);
        let d = decode_riff_wave(&b).unwrap();
        assert_eq!(d.frames, 4);
        assert!((d.samples[2] - 0.5).abs() < 1e-6);
    }

    #[test]
    fn pcm_with_an_oddly_sized_fmt_chunk_is_read() {
        // 26-byte fmt chunk (16 + 10 bytes of extra), which symphonia calls malformed.
        let data: Vec<u8> = [1000i16, -1000].iter().flat_map(|s| s.to_le_bytes()).collect();
        let b = wav(1, 1, 44100, 2, 16, &[0u8; 10], &data, 4);
        let d = decode_riff_wave(&b).unwrap();
        assert_eq!(d.frames, 2);
    }

    #[test]
    fn unknown_tags_stay_errors() {
        let b = wav(0x11, 1, 22050, 256, 4, &[], &[0u8; 256], 256);
        assert!(decode_riff_wave(&b).is_err());
    }

    /// What BASS (lazer's decoder) holds for WAV files our decoder has to read itself. The oracle command
    ///   lazer-oracle decode-sample <files>... -o <folder>
    /// writes `<name>.sample.json` per input: `Bass.SampleLoad` with the flags of `SampleBassFactory.loadSample`,
    /// the integer data read back with `SampleGetData` (see `tools/lazer-oracle/DecodeSampleCommand.cs`).
    ///
    /// Two sets: `tests/data/riff` (synthetic files made with ffmpeg and a script, committed with their oracle output:
    /// loud GSM, MS ADPCM mono and stereo, and edge cases of damaged headers), and the 9 skin sounds symphonia rejects
    /// (third-party files, out of git: `reference/library/skinwav/<lazer hash>.wav`, oracle output in `reference/golden`).
    mod bass_golden {
        use crate::decode::decode_sample_bytes;
        use std::path::{Path, PathBuf};

        fn root() -> PathBuf {
            crate::manifest_dir().join("../..")
        }

        /// What we and BASS may differ by, in 16-bit steps. Every file matches exactly (0) except 24-bit PCM (1): BASS
        /// stores samples as 16-bit integers, we keep the exact value and round it to the 16-bit grid for this check.
        const TOLERANCE_LSB: f32 = 1.0;

        /// Compares our decode of `bytes` with the oracle file; returns a table row.
        fn compare(label: &str, bytes: Vec<u8>, golden: &Path) -> String {
            let text = std::fs::read_to_string(golden).unwrap_or_else(|e| panic!("{}: {e}. Run the oracle's decode-sample.", golden.display()));
            let g: serde_json::Value = serde_json::from_str(&text).unwrap();
            assert_eq!(g["input_bytes"].as_u64().unwrap(), bytes.len() as u64, "{label}: the input is not the one the oracle read");
            let bass: Vec<i16> = g["samples"].as_array().unwrap().iter().map(|v| v.as_i64().unwrap() as i16).collect();
            let loaded = g["loaded"].as_bool().unwrap();
            let channels = g["channels"].as_u64().unwrap() as usize;
            let frames = g["frames"].as_u64().unwrap() as usize;
            let rate = g["sample_rate"].as_u64().unwrap() as u32;
            let ours = decode_sample_bytes(bytes, false);
            if !loaded {
                // BASS returns no sample handle: lazer plays nothing. Silence (0 frames) or an error is the same here.
                let ours_frames = ours.as_ref().map_or_else(|e| format!("error ({e})"), |d| format!("{} frames", d.frames));
                if let Ok(d) = &ours {
                    assert_eq!(d.frames, 0, "{label}: BASS does not load it ({}), we play {} frames", g["error"], d.frames);
                }
                return format!("{label:<34} BASS not loaded ({}); ours {ours_frames}", g["error"].as_str().unwrap());
            }
            let ours = ours.unwrap_or_else(|e| panic!("{label}: BASS loads it, we fail: {e}"));
            assert_eq!(ours.sample_rate, rate, "{label}: rate");
            assert_eq!(usize::from(ours.source_channels), channels, "{label}: channels");
            assert_eq!(ours.frames, frames, "{label}: frame count (ours {}, BASS {frames})", ours.frames);
            let mut worst = 0.0f32;
            for f in 0..frames {
                for c in 0..channels {
                    let o = (ours.samples[f * 2 + c] * 32768.0).round();
                    worst = worst.max((o - f32::from(bass[f * channels + c])).abs());
                }
            }
            assert!(worst <= TOLERANCE_LSB, "{label}: differs from BASS by up to {worst} steps");
            format!("{label:<34} {frames:>7} frames @{rate} x{channels}  ours = BASS frames, max diff {worst}")
        }

        fn names_in(dir: &Path, ext: &str) -> Vec<String> {
            let mut v: Vec<String> = std::fs::read_dir(dir)
                .unwrap_or_else(|e| panic!("{}: {e}", dir.display()))
                .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
                .filter(|n| n.ends_with(ext))
                .collect();
            v.sort();
            v
        }

        #[test]
        fn synthetic_wavs_match_bass() {
            let dir = crate::manifest_dir().join("tests/data/riff");
            let names = names_in(&dir, ".wav");
            assert!(names.len() >= 27, "the committed fixtures are missing from {}", dir.display());
            for name in names {
                let stem = name.trim_end_matches(".wav");
                let row = compare(stem, std::fs::read(dir.join(&name)).unwrap(), &dir.join(format!("{stem}.sample.json")));
                eprintln!("{row}");
            }
        }

        #[test]
        fn skin_wavs_symphonia_rejects_match_bass() {
            let inputs = root().join("reference/library/skinwav");
            let golden = root().join("reference/golden");
            let names = names_in(&inputs, ".wav");
            assert_eq!(
                names.len(),
                9,
                "expected the 9 skin wavs in {} (copy them out of the lazer file store by hash, see the module doc)",
                inputs.display()
            );
            for name in names {
                let stem = name.trim_end_matches(".wav");
                let row = compare(&stem[..8], std::fs::read(inputs.join(&name)).unwrap(), &golden.join(format!("{stem}.sample.json")));
                eprintln!("{row}");
            }
        }
    }
}
