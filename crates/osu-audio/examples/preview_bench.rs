//! How long a song preview takes from the call to `play()`, old way against new way. No sound device (a fake one;
//! the real device adds its output delay to both).
//!
//! `cargo run --release -p osu-audio --example preview_bench -- <list.txt> [runs]`
//! `list.txt` has one audio file path per line. The preview point is 40 % into the song.
//! Old: `decode_music_segment` of 30 s from the preview point, `install_music`, `seek(0)`, `play()`.
//! New: `decode_music_preview` (head 2 s, the rest of the 30 s on a worker), `install_music`, `seek(0)`, `play()`.

use osu_audio::{AudioConfig, AudioEngine, FakeDeviceConfig};
use std::time::Instant;

fn median(v: &mut [f64]) -> f64 {
    v.sort_by(|a, b| a.total_cmp(b));
    v[v.len() / 2]
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let list = std::fs::read_to_string(&args[0]).expect("list file");
    let runs: usize = args.get(1).and_then(|a| a.parse().ok()).unwrap_or(7);
    let (engine, mut dev) = AudioEngine::new_fake(AudioConfig::default(), FakeDeviceConfig::default());
    let (mut all_old, mut all_new) = (Vec::new(), Vec::new());
    for path in list.lines().filter(|l| !l.trim().is_empty()) {
        let bytes = std::fs::read(path).expect("audio file");
        let length_ms = engine.load_music(bytes.clone()).expect("decode").duration_ms;
        let start = length_ms * 0.4;
        let (mut old, mut new) = (Vec::new(), Vec::new());
        for _ in 0..runs {
            let b = bytes.clone();
            let t = Instant::now();
            let seg = AudioEngine::decode_music_segment(b, true, start, 30_000.0, &|| false).expect("segment");
            engine.install_music(seg).expect("install");
            engine.seek(0.0);
            engine.play();
            old.push(t.elapsed().as_secs_f64() * 1000.0);
            engine.pause();
            dev.step();

            let b = bytes.clone();
            let t = Instant::now();
            let seg = AudioEngine::decode_music_preview(b, true, start, 2_000.0, 30_000.0, &|| false).expect("preview");
            engine.install_music(seg).expect("install");
            engine.seek(0.0);
            engine.play();
            new.push(t.elapsed().as_secs_f64() * 1000.0);
            engine.pause();
            dev.step();
        }
        let (o, n) = (median(&mut old), median(&mut new));
        println!("{}: {:.0} KiB, preview at {:.1} s: old {o:.1} ms, new {n:.1} ms", &path[path.len().saturating_sub(12)..], bytes.len() as f64 / 1024.0, start / 1000.0);
        all_old.push(o);
        all_new.push(n);
    }
    println!("mean of the medians: old {:.1} ms, new {:.1} ms", all_old.iter().sum::<f64>() / all_old.len() as f64, all_new.iter().sum::<f64>() / all_new.len() as f64);
}
