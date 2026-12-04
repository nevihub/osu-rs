//! `cargo run -p osu-stretch --release --example stretch_wav -- <in.wav> <rate> <out.wav>`
//! Reads a PCM16/PCM24/float32 WAV, changes its speed by `rate` keeping the pitch, writes PCM16.

use osu_stretch::Stretcher;
use std::{env, fs};

pub struct Wav {
    pub rate: u32,
    pub channels: usize,
    pub samples: Vec<f32>, // interleaved
}

pub fn read_wav(path: &str) -> Wav {
    let d = fs::read(path).unwrap_or_else(|e| panic!("cannot read {path}: {e}"));
    assert!(&d[0..4] == b"RIFF" && &d[8..12] == b"WAVE", "not a WAV file");
    let (mut fmt, mut data) = (None, None);
    let mut p = 12;
    while p + 8 <= d.len() {
        let id = &d[p..p + 4];
        let n = u32::from_le_bytes(d[p + 4..p + 8].try_into().unwrap()) as usize;
        let body = &d[p + 8..(p + 8 + n).min(d.len())];
        if id == b"fmt " {
            fmt = Some(body);
        } else if id == b"data" {
            data = Some(body);
        }
        p += 8 + n + (n & 1);
    }
    let f = fmt.expect("no fmt chunk");
    let data = data.expect("no data chunk");
    let mut tag = u16::from_le_bytes([f[0], f[1]]);
    let channels = u16::from_le_bytes([f[2], f[3]]) as usize;
    let rate = u32::from_le_bytes(f[4..8].try_into().unwrap());
    let bits = u16::from_le_bytes([f[14], f[15]]);
    if tag == 0xFFFE {
        tag = u16::from_le_bytes([f[24], f[25]]);
    }
    let samples: Vec<f32> = match (tag, bits) {
        (1, 16) => data.chunks_exact(2).map(|b| i16::from_le_bytes([b[0], b[1]]) as f32 / 32768.0).collect(),
        (1, 24) => data
            .chunks_exact(3)
            .map(|b| (i32::from_le_bytes([0, b[0], b[1], b[2]]) >> 8) as f32 / 8388608.0)
            .collect(),
        (3, 32) => data.chunks_exact(4).map(|b| f32::from_le_bytes(b.try_into().unwrap())).collect(),
        _ => panic!("unsupported WAV format tag {tag} bits {bits}"),
    };
    Wav { rate, channels, samples }
}

pub fn write_wav(path: &str, w: &Wav) {
    let data_len = (w.samples.len() * 2) as u32;
    let mut o = Vec::with_capacity(44 + data_len as usize);
    o.extend(b"RIFF");
    o.extend((36 + data_len).to_le_bytes());
    o.extend(b"WAVEfmt ");
    o.extend(16u32.to_le_bytes());
    o.extend(1u16.to_le_bytes());
    o.extend((w.channels as u16).to_le_bytes());
    o.extend(w.rate.to_le_bytes());
    o.extend((w.rate * w.channels as u32 * 2).to_le_bytes());
    o.extend((w.channels as u16 * 2).to_le_bytes());
    o.extend(16u16.to_le_bytes());
    o.extend(b"data");
    o.extend(data_len.to_le_bytes());
    for &s in &w.samples {
        o.extend(((s.clamp(-1.0, 1.0) * 32767.0).round() as i16).to_le_bytes());
    }
    fs::write(path, o).unwrap_or_else(|e| panic!("cannot write {path}: {e}"));
}

fn main() {
    let a: Vec<String> = env::args().collect();
    if a.len() < 4 {
        eprintln!("usage: stretch_wav <in.wav> <rate 0.25..3.0> <out.wav> [--no-transients]");
        std::process::exit(2);
    }
    let rate: f64 = a[2].parse().expect("rate must be a number");
    let w = read_wav(&a[1]);
    let ch = w.channels;
    let mut st = Stretcher::new(w.rate, ch);
    st.set_rate(rate);
    st.set_transients(!a.iter().any(|x| x == "--no-transients"));
    let total_in = w.samples.len() / ch;
    // Run until the music position heard reaches the end of the input.
    let mut out: Vec<f32> = Vec::with_capacity((total_in as f64 / rate) as usize * ch + 4096);
    let mut pos = 0usize;
    let mut block = vec![0.0f32; 480 * ch];
    while st.source_position() < total_in as f64 {
        st.process(
            &mut |buf| {
                let n = (buf.len() / ch).min(total_in - pos);
                buf[..n * ch].copy_from_slice(&w.samples[pos * ch..(pos + n) * ch]);
                pos += n;
                n
            },
            &mut block,
        );
        out.extend_from_slice(&block);
    }
    let out_frames = out.len() / ch;
    let expect = total_in as f64 / rate;
    let peak = |x: &[f32]| x.iter().fold(0.0f32, |m, v| m.max(v.abs()));
    let rms = |x: &[f32]| (x.iter().map(|v| f64::from(*v).powi(2)).sum::<f64>() / x.len() as f64).sqrt();
    let (pi, po) = (peak(&w.samples), peak(&out));
    let db = |v: f64| 20.0 * v.max(1e-12).log10();
    println!(
        "rate {rate}: {total_in} frames in, {out_frames} out (expected {expect:.0}, {:+.3} %); peak in {pi:.4} out {po:.4} ({:+.2} dB); rms in {:.2} dBFS out {:.2} dBFS",
        100.0 * (out_frames as f64 / expect - 1.0),
        db(f64::from(po) / f64::from(pi)),
        db(rms(&w.samples)),
        db(rms(&out)),
    );
    write_wav(&a[3], &Wav { rate: w.rate, channels: ch, samples: out });
}
