//! Times `Library::open_lazer_data` on this PC's lazer database (copy, read, build).
//!
//! `cargo run -p osu-library --release --example realm_bench -- [runs]`
//! The data folder is `find_lazer_data_dir()`; it is only read (through a temporary copy).

use osu_library::{find_lazer_data_dir, Library};
use std::time::Instant;

fn main() {
    let runs: usize = std::env::args().skip(1).find_map(|a| a.parse().ok()).unwrap_or(7);
    let data = find_lazer_data_dir().expect("no lazer data folder found");
    let songs = std::env::temp_dir().join("osu-rs-no-songs");
    let mut times = Vec::new();
    for i in 0..runs {
        let t = Instant::now();
        let lib = Library::open_lazer_data(&data, &songs, None, None).expect("open");
        let ms = t.elapsed().as_secs_f64() * 1000.0;
        let diffs: usize = lib.sets().iter().map(|s| s.difficulties.len()).sum();
        println!("run {i}: {ms:.1} ms ({:?}), {} sets, {diffs} difficulties, {} collections", lib.index_source(), lib.sets().len(), lib.collections().len());
        times.push(ms);
    }
    times.sort_by(|a, b| a.total_cmp(b));
    println!("median {:.1} ms, min {:.1} ms over {runs} runs", times[runs / 2], times[0]);
}
