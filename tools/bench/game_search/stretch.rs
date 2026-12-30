use osu_stretch::Stretcher;
use std::{hint::black_box, time::Instant};

fn main() {
    let mode = std::env::args().nth(1).unwrap();
    let mut total = 0.0;
    for (rate, channels) in [(1.5, 2), (0.75, 1), (1.25, 2)] {
        if mode != "check" && (mode == "train") != (rate == 1.5) {
            continue;
        }
        let mut engine = Stretcher::new(48000, channels);
        engine.set_rate(rate);
        let mut seed = 177u32;
        let input: Vec<_> = (0..192000 * channels)
            .map(|i| {
                seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
                if i % 7919 == 0 {
                    0.9
                } else {
                    (seed as i32 as f32) * 1e-10
                }
            })
            .collect();
        let mut pos = 0;
        let mut out = vec![0.0; 96000 * channels];
        let start = Instant::now();
        let consumed = engine.process(
            &mut |buf| {
                buf.copy_from_slice(&input[pos..pos + buf.len()]);
                pos += buf.len();
                buf.len() / channels
            },
            &mut out,
        );
        total += start.elapsed().as_secs_f64();
        if mode == "check" {
            assert!(consumed > 0 && out.iter().any(|&v| v != 0.0));
            println!(
                "{consumed} {:?}",
                out.iter().map(|x| x.to_bits()).collect::<Vec<_>>()
            );
        }
        black_box(out);
    }
    if mode != "check" {
        println!("{}", total * 1000.0);
    }
}
