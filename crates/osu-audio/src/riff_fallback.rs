//! A small RIFF/WAVE decoder for the files symphonia 0.6 turns down but BASS (lazer's decoder) plays.
//!
//! Skins ship such files (found by scanning every `.wav` of the user's 892 distinct skin sounds; symphonia rejects
//! 8): GSM 6.10 (tag 0x31), Microsoft ADPCM (tag 2), PCM with a `fmt ` chunk symphonia calls malformed (26 bytes),
//! and files whose `data`/`LIST` chunk size is larger than the file (cut off). Windows' ACM codecs (which BASS uses
//! for tags it does not decode itself) handle GSM and MS ADPCM; this module does the same by hand.
//! It also takes plain PCM (8/16/24/32-bit, float, WAVE_FORMAT_EXTENSIBLE) so a damaged header of any of those
//! still plays; a cut-off data chunk plays up to the end of the file. The exact GSM / ADPCM sample values are
//! LEAD (written from the codec specs, no BASS answer to compare to); that these files play at all is STRONG.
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

/// Walks the chunks; a chunk that claims more than the file holds ends at the end of the file.
fn find_chunks(b: &[u8]) -> (Option<&[u8]>, Option<&[u8]>) {
    let (mut fmt, mut data) = (None, None);
    let mut at = 12usize;
    while at + 8 <= b.len() {
        let id = &b[at..at + 4];
        let size = u32le(b, at + 4) as usize;
        let start = at + 8;
        let end = start.saturating_add(size).min(b.len());
        if id == b"fmt " && fmt.is_none() {
            fmt = Some(&b[start..end]);
        } else if id == b"data" {
            data = Some(&b[start..end]);
            break;
        }
        at = start.saturating_add(size).saturating_add(size & 1);
    }
    (fmt, data)
}

pub(crate) fn decode_riff_wave(b: &[u8]) -> Result<DecodedAudio, AudioError> {
    if !is_riff_wave(b) {
        return Err(err("not a RIFF/WAVE file"));
    }
    let (fmt, data) = find_chunks(b);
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
    let frames = per_channel.iter().map(Vec::len).min().unwrap_or(0);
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
fn mult(a: i32, b: i32) -> i32 {
    (a * b) >> 15
}
fn mult_r(a: i32, b: i32) -> i32 {
    (a * b + 16384) >> 15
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
        for i in 0..13 {
            fr.xmc[j][i] = r.take(3);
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
                sri = sub(sri, mult(larp[i - 1], s.v[i - 1]));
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

    #[test]
    fn gsm_silence_frame_stays_quiet() {
        // All-zero parameters (xmaxc 0 -> exp -4): the output is tiny, not a burst.
        let b = wav(0x31, 1, 8000, 65, 0, &[2, 0, 0x40, 0x01], &[0u8; 65], 65);
        let d = decode_riff_wave(&b).unwrap();
        assert_eq!(d.frames, 320);
        assert!(d.samples.iter().all(|s| s.abs() < 0.05));
    }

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
}
