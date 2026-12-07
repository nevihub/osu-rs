//! Time of the live pp: `cargo run --profile fasttest -p osu-pp --example live_pp_bench -- <map.osu>...` (no sound, no window).
//! Prints the time to make the calculator and the time of every `next` call (one per object, a perfect play), as the HUD thread runs them.

use osu_pp::{Judged, LivePp, Mods};
use std::time::Instant;

fn main() {
    for path in std::env::args().skip(1) {
        let bytes = std::fs::read(&path).unwrap();
        for (name, mods) in [("NM", Mods::NOMOD), ("HD+DT+FL", Mods { bits: 8 | 1024, clock_rate: Some(1.5), ..Mods::NOMOD })] {
            let t = Instant::now();
            let mut live = LivePp::new(&bytes, &mods).unwrap();
            let make = t.elapsed();
            let n = live.objects();
            let mut j = Judged::default();
            let mut times = Vec::with_capacity(n);
            let mut last = 0.0;
            let start = Instant::now();
            for _ in 0..n {
                j.n300 += 1;
                j.max_combo += 1;
                let t = Instant::now();
                last = live.next(j).unwrap();
                times.push(t.elapsed().as_secs_f64() * 1e6);
            }
            let total = start.elapsed();
            times.sort_by(|a, b| a.total_cmp(b));
            println!(
                "{path} {name}: {n} objects, make {:.1} ms, all next calls {:.1} ms = {:.1} us per object (median {:.1} us, p99 {:.1} us, max {:.1} us), last pp {last:.2}",
                make.as_secs_f64() * 1e3,
                total.as_secs_f64() * 1e3,
                total.as_secs_f64() * 1e6 / n as f64,
                times[n / 2],
                times[(n * 99 / 100).min(n - 1)],
                times[n - 1],
            );
        }
    }
}
