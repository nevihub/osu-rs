//! `cargo run -p osu-stretch --release --example cost`
//! Time to make one 480-frame stereo block at 48 kHz, at several rates.
//! Optional argument: a 48 kHz stereo WAV to use as the music (default: two tones and noise,
//! which has no hits; real music exercises the transient handling too).
#[path = "stretch_wav.rs"]
#[allow(dead_code)]
mod wav;
use osu_stretch::Stretcher;
use std::time::Instant;

fn main() {
    let sr = 48_000usize;
    let mut input: Vec<f32> = (0..sr * 20 * 2)
        .map(|i| {
            let t = (i / 2) as f64 / sr as f64;
            (0.3 * (std::f64::consts::TAU * 220.0 * t).sin() + 0.2 * (std::f64::consts::TAU * 1370.0 * t).sin() + 0.1 * ((i * 2654435761usize) % 1000) as f64 / 1000.0) as f32
        })
        .collect();
    if let Some(path) = std::env::args().nth(1) {
        let w = wav::read_wav(&path);
        assert!(w.channels == 2 && w.rate == 48_000, "need 48 kHz stereo");
        input = w.samples;
    }
    let frames_in = input.len() / 2;
    for rate in [0.75, 1.0, 1.5, 2.0] {
        let mut st = Stretcher::new(sr as u32, 2);
        st.set_rate(rate);
        let blocks = ((frames_in as f64 / rate / 480.0) as usize).saturating_sub(40).min((10.0 * sr as f64 / 480.0 / rate) as usize);
        let mut out = vec![0.0f32; 960];
        let mut pos = 0usize;
        let mut times = Vec::with_capacity(blocks);
        for _ in 0..blocks {
            let t0 = Instant::now();
            st.process(
                &mut |buf| {
                    let n = (buf.len() / 2).min(frames_in - pos);
                    buf[..n * 2].copy_from_slice(&input[pos * 2..(pos + n) * 2]);
                    pos += n;
                    n
                },
                &mut out,
            );
            times.push(t0.elapsed().as_secs_f64() * 1e6);
        }
        times.sort_by(|a, b| a.partial_cmp(b).unwrap());
        let mean: f64 = times.iter().sum::<f64>() / times.len() as f64;
        println!(
            "rate {rate}: mean {mean:.1} us, median {:.1} us, p99 {:.1} us, max {:.1} us per 480-frame stereo block ({} blocks)",
            times[times.len() / 2],
            times[times.len() * 99 / 100],
            times[times.len() - 1],
            times.len()
        );
    }
    let st = Stretcher::new(sr as u32, 2);
    println!("latency_frames bound = {} ({:.1} ms)", st.latency_frames(), st.latency_frames() as f64 * 1000.0 / sr as f64);
}
