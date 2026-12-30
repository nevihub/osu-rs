use osu_lazer::playfield::capture::Capture;
use std::{hint::black_box, time::Instant};

fn main() {
    let mode = std::env::args().nth(1).unwrap();
    let mut total = 0.0;
    for name in ["long_hard", "stacks", "repeat_sliders"] {
        if mode != "check" && (mode == "train") != (name == "long_hard") {
            continue;
        }
        let mut cap = Capture::new(name, 1920, 1080);
        let first = cap.playfield.objects().first().unwrap().start_time;
        cap.advance_to(first);
        for step in 1..=8 {
            let start = Instant::now();
            let lines = cap.advance_to(first + 1000.0 * f64::from(step));
            total += start.elapsed().as_secs_f64();
            if mode == "check" {
                println!("{name} {step} {lines:?} {:?}", cap.out);
            }
            black_box(lines);
        }
    }
    if mode != "check" {
        println!("{}", total * 1000.0);
    }
}
