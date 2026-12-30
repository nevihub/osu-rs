use osu_pp::{Judged, LivePp, Mods};
use std::{fs, hint::black_box, path::PathBuf, time::Instant};

fn main() {
    let mode = std::env::args().nth(1).unwrap();
    let data = PathBuf::from(std::env::args_os().nth(2).unwrap());
    let mut total = 0.0;
    for name in [
        "long_hard",
        "bezier_heavy",
        "multi_bpm",
        "repeat_sliders",
        "stacks",
    ] {
        if mode != "check" && (mode == "train") != (name == "long_hard") {
            continue;
        }
        let bytes = fs::read(data.join(format!("maps/{name}.osu"))).unwrap();
        let mut live = LivePp::new(&bytes, &Mods::NOMOD).unwrap();
        let n = live.objects();
        assert!(n > 0);
        let mut results = Vec::with_capacity(n);
        let mut j = Judged::default();
        let start = Instant::now();
        for _ in 0..n {
            j.n300 += 1;
            j.max_combo += 1;
            results.push(live.next(j).unwrap().to_bits());
        }
        total += start.elapsed().as_secs_f64();
        if mode == "check" {
            println!("{name} {results:?}");
        }
        black_box(results);
    }
    if mode != "check" {
        println!("{}", total * 1000.0);
    }
}
