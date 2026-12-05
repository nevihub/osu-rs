//! Headless timing of the play-start path (no window): map load, offsets, hit sound plan + load, music head.
//! Each map is "started" twice, as the second play of a session finds the skin's sounds loaded already.
//!
//! `cargo run --release -p osu-app --example load_path [stride] [count]`

use osu_app::args;
use osu_app::loader;
use osu_app::offsets::{LazerOffsets, OffsetStore};
use osu_app::session::SampleCache;
use osu_audio::{AudioConfig, AudioEngine, SpeedMode};
use osu_app::sounds::{make_plan, AudioSettings, SoundPlayer};
use osu_library::{DifficultyRef, SetId};
use std::rc::Rc;
use std::sync::Arc;
use std::time::Instant;

fn ms(t: Instant) -> f64 {
    t.elapsed().as_secs_f64() * 1000.0
}

fn main() -> Result<(), String> {
    let a: Vec<String> = std::env::args().skip(1).collect();
    let stride: usize = a.first().and_then(|s| s.parse().ok()).unwrap_or(997);
    let count: usize = a.get(1).and_then(|s| s.parse().ok()).unwrap_or(3);
    let args = args::parse(std::iter::empty())?;
    let lib = Rc::new(loader::open_library(&args)?);
    let engine = AudioEngine::new(AudioConfig { speed_mode: SpeedMode::PreservePitch, ..AudioConfig::default() }).map_err(|e| e.to_string())?;
    engine.set_volumes(0.0, 0.0, 0.0);
    let settings = AudioSettings::load();
    let mut cache = SampleCache::default();
    let n = lib.sets().len();
    let (mut k, mut done) = (0, 0);
    println!("{:>5} {:>8} {:>8} {:>8} {:>8} {:>8} {:>8} {:>8}  title", "play", "load", "clone", "offsets", "plan", "snd_load", "music", "total");
    while done < count && k < n {
        let set = (k * stride + 5) % n;
        k += 1;
        let r = DifficultyRef { set: SetId(set), index: 0 };
        let t = Instant::now();
        let Ok(loaded) = loader::load_difficulty(Rc::clone(&lib), r, &args, true) else { continue };
        let load = ms(t);
        done += 1;
        for play in 1..=2 {
            let total = Instant::now();
            let t = Instant::now();
            let map = Arc::new(loaded.map.clone());
            let clone = ms(t);
            let t = Instant::now();
            let (lz, _) = LazerOffsets::load();
            let store = OffsetStore::open(OffsetStore::default_path());
            let md5 = osu_core::golden::md5_hex(&loaded.osu_bytes);
            let _ = osu_app::offsets::beatmap_offset(&md5, &lz, &store);
            let offsets = ms(t);
            let tp = Instant::now();
            let _ = osu_app::legacy::pick(None)?;
            let pick_ms = ms(tp);
            let t = Instant::now();
            let plan = Arc::new(make_plan(&map, None, &settings, loaded.set_files.as_deref())?);
            let plan_ms = ms(t);
            let t = Instant::now();
            let (_p, _rep, _reused) = SoundPlayer::load_cached(&engine, Arc::clone(&plan), &mut cache, None)?;
            let snd = ms(t);
            let t = Instant::now();
            let from = (map.objects.first().map_or(0.0, |o| o.start_time) - 2000.0).max(0.0);
            engine.load_music_streaming(loaded.audio.clone().unwrap(), from).map_err(|e| e.to_string())?;
            let music = ms(t);
            println!("      pick {pick_ms:.1}");
            println!("{play:>5} {load:>8.1} {clone:>8.2} {offsets:>8.2} {plan_ms:>8.1} {snd:>8.1} {music:>8.1} {:>8.1}  {}", ms(total), loaded.title);
        }
    }
    Ok(())
}
