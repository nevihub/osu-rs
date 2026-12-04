//! `cargo run -p osu-stretch --release --example make_test_wav -- <out.wav>`
//! Makes 8 s of stereo test sound: a 220 Hz tone, a 660 Hz tone from 4 s on, and a click every 0.5 s.
#[path = "stretch_wav.rs"]
#[allow(dead_code)]
mod wav;

fn main() {
    let out = std::env::args().nth(1).expect("usage: make_test_wav <out.wav>");
    let sr = 48_000usize;
    let mut s = Vec::new();
    for i in 0..sr * 8 {
        let t = i as f64 / sr as f64;
        let mut v = 0.3 * (2.0 * std::f64::consts::PI * 220.0 * t).sin();
        if t >= 4.0 {
            v += 0.3 * (2.0 * std::f64::consts::PI * 660.0 * t).sin();
        }
        let ph = (t % 0.5) * sr as f64;
        if ph < 96.0 {
            v += 0.6 * (1.0 - ph / 96.0) * (2.0 * std::f64::consts::PI * 3000.0 * ph / sr as f64).sin();
        }
        s.push(v as f32);
        s.push(v as f32);
    }
    wav::write_wav(&out, &wav::Wav { rate: sr as u32, channels: 2, samples: s });
}
