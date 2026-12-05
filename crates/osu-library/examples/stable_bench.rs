//! Times the stable Songs scan and the cached load. Read-only on the Songs folder.
//!
//! `cargo run --release -p osu-library --example stable_bench -- <Songs folder> <cache folder>`
//! The first run with an empty cache folder is the cold scan; a second run is the cached load plus an unchanged refresh.

use osu_library::{refresh_stable_cache, Library};
use std::path::PathBuf;
use std::time::Instant;

fn main() {
    let mut a = std::env::args().skip(1);
    let songs = PathBuf::from(a.next().expect("Songs folder"));
    let cache = PathBuf::from(a.next().expect("cache folder"));
    let t = Instant::now();
    let lib = Library::open_with_stable(None, &std::env::temp_dir().join("osu-rs-stable-bench-none"), Some(&cache), Some(&songs)).expect("open");
    println!("cached load: {:.1} ms, {} stable sets", t.elapsed().as_secs_f64() * 1e3, lib.stable_set_count());
    let t = Instant::now();
    let s = refresh_stable_cache(&songs, &cache).expect("refresh");
    println!("refresh: {:.1} ms, {s:?}", t.elapsed().as_secs_f64() * 1e3);
    let t = Instant::now();
    let lib = Library::open_with_stable(None, &std::env::temp_dir().join("osu-rs-stable-bench-none"), Some(&cache), Some(&songs)).expect("open");
    let diffs: usize = lib.sets().iter().map(|s| s.difficulties.len()).sum();
    println!("cached load after refresh: {:.1} ms, {} sets, {diffs} difficulties", t.elapsed().as_secs_f64() * 1e3, lib.sets().len());
}
