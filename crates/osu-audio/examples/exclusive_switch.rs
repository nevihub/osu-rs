//! Times switching the output between shared and exclusive mode (`AudioEngine::set_exclusive`), 3 round trips.
//! Opens the real default device; other programs lose sound for the moments it is exclusive.
use osu_audio::{AudioConfig, AudioEngine};
use std::time::Instant;

fn main() {
    let e = AudioEngine::new(AudioConfig::default()).expect("open shared");
    for i in 0..3 {
        let t = Instant::now();
        let r = e.set_exclusive(true);
        let on = t.elapsed().as_secs_f64() * 1000.0;
        let path = e.stats().output_path;
        let t = Instant::now();
        e.set_exclusive(false).expect("back to shared");
        let off = t.elapsed().as_secs_f64() * 1000.0;
        println!("round {i}: to exclusive {on:.1} ms ({r:?}, {path}), back to shared {off:.1} ms ({})", e.stats().output_path);
    }
}
