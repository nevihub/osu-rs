//! `cargo run -p osu-library --release --example find -- <words>`
use osu_library::Library;
use std::path::PathBuf;
use std::time::Instant;

fn main() {
    let words: Vec<String> = std::env::args().skip(1).collect();
    let index = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../reference/library/index.json");
    let songs = std::env::var_os("APPDATA")
        .map(|a| PathBuf::from(a).join("osu-rs").join("songs"))
        .unwrap_or_else(|| PathBuf::from("songs"));
    let t = Instant::now();
    let lib = Library::open(Some(&index), &songs).expect("open library");
    let load = t.elapsed();
    let query = words.join(" ");
    let t = Instant::now();
    let hits = lib.search(&query);
    let search = t.elapsed();
    for r in hits.iter().take(30) {
        let (set, d) = lib.difficulty(*r).unwrap();
        let stars = d.star_rating.map(|s| format!("{s:.2}*")).unwrap_or_else(|| "-".into());
        let len = if d.length_ms > 0.0 {
            let s = (d.length_ms / 1000.0) as u32;
            format!("{}:{:02}", s / 60, s % 60)
        } else {
            "?".into()
        };
        println!("{} - {} [{}] {} {}", set.artist, set.title, d.name, stars, len);
    }
    if hits.len() > 30 {
        println!("... {} more", hits.len() - 30);
    }
    println!(
        "{} sets, {} matches for {:?}; load {:.1} ms, search {:.3} ms",
        lib.sets().len(),
        hits.len(),
        query,
        load.as_secs_f64() * 1e3,
        search.as_secs_f64() * 1e3
    );
}
