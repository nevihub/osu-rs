//! How long the menu's music preview takes to start, three ways, on the real library.
//!
//! Old: after the selection rests 350 ms, read the song on the window thread, decode all of it, install, seek, play.
//! Segment: after it rests 150 ms, read, seek into the file and decode 30 s from the preview point (all of it before
//! playing), install, play.
//! New (what the menu does now): after it rests 150 ms, read (the preview point comes from the library when it knows
//! it), decode a head of `PREVIEW_HEAD_MS` from the preview point with `decode_music_preview` (the rest of the 30 s is
//! decoded behind it while it plays), install, play.
//! Each is timed from the moment the selection rested to the moment `play()` returns; the sound path adds the
//! device's output delay (printed). A muted engine (volume 0) is used, so nothing is heard.
//!
//! `cargo run --release -p osu-app --example preview_latency`

use osu_app::menu_screen::{preview_time, PREVIEW_HEAD_MS, PREVIEW_MS};
use osu_audio::{AudioConfig, AudioEngine, SpeedMode};
use osu_library::{DifficultyRef, Library, SetId};
use std::time::Instant;

fn ms(t: Instant) -> f64 {
    t.elapsed().as_secs_f64() * 1000.0
}

fn main() -> Result<(), String> {
    let index = osu_app::paths::library_index()?;
    let lib = Library::open(Some(&index), &std::env::temp_dir().join("osu-rs-no-songs")).map_err(|e| e.to_string())?;
    let engine = AudioEngine::new(AudioConfig { speed_mode: SpeedMode::PreservePitch, ..AudioConfig::default() }).map_err(|e| e.to_string())?;
    engine.set_volumes(0.0, 0.0, 0.0);
    let a = engine.stats();
    println!("sound device: output delay {:.2} ms, period {:.2} ms (added to both numbers below)", a.output_delay_ms, a.period_ms);
    let n = lib.sets().len();
    println!("library: {n} sets");
    println!(
        "{:>6} {:>9} {:>6} | {:>28} | {:>28} | {:>28}",
        "set", "audio KiB", "from s", "old: read+decode+play = total", "30 s: read+decode+play = total", "new: read+decode+play = total"
    );
    let (mut old_sum, mut seg_sum, mut new_sum, mut count) = (0.0, 0.0, 0.0, 0);
    let mut k = 0;
    while count < 12 && k < n {
        let set = (k * 997 + 13) % n;
        k += 1;
        let d = DifficultyRef { set: SetId(set), index: 0 };
        let Some((_, diff)) = lib.difficulty(d) else { continue };
        let audio_file = diff.audio_file.clone();
        let length_ms = diff.length_ms;
        // Cold-read effects hit the first of the two runs; read once to warm the file cache for both.
        let Ok(warm) = lib.read_file(d.set, &audio_file) else { continue };
        let kib = warm.len() / 1024;
        drop(warm);

        // Old.
        let t = Instant::now();
        let bytes = lib.read_file(d.set, &audio_file).map_err(|e| e.to_string())?;
        let start = lib.read_osu(d).ok().and_then(|b| preview_time(&b)).unwrap_or(length_ms * 0.4);
        let read_old = ms(t);
        let t2 = Instant::now();
        if engine.load_music(bytes).is_err() {
            continue;
        }
        engine.seek(start);
        engine.play();
        let dec_old = ms(t2);
        let total_old = 350.0 + read_old + dec_old;
        engine.pause();

        // 30 s segment.
        let t = Instant::now();
        let bytes = lib.read_file(d.set, &audio_file).map_err(|e| e.to_string())?;
        let start = lib.read_osu(d).ok().and_then(|b| preview_time(&b)).unwrap_or(length_ms * 0.4);
        let read_seg = ms(t);
        let t2 = Instant::now();
        let Ok(seg) = AudioEngine::decode_music_segment(bytes, true, start, 30_000.0, &|| false) else { continue };
        let from = seg.starts_at_ms();
        engine.install_music(seg).map_err(|e| e.to_string())?;
        engine.seek(0.0);
        engine.play();
        let dec_seg = ms(t2);
        let total_seg = 150.0 + read_seg + dec_seg;
        engine.pause();

        // New: a head, then the rest behind it.
        let t = Instant::now();
        let bytes = lib.read_file(d.set, &audio_file).map_err(|e| e.to_string())?;
        let start = diff.preview_time_ms.filter(|t| *t >= 0).map(|t| t as f64).or_else(|| lib.read_osu(d).ok().and_then(|b| preview_time(&b))).unwrap_or(length_ms * 0.4);
        let read_new = ms(t);
        let t2 = Instant::now();
        let Ok(seg) = AudioEngine::decode_music_preview(bytes, true, start, PREVIEW_HEAD_MS, PREVIEW_MS, &|| false) else { continue };
        engine.install_music(seg).map_err(|e| e.to_string())?;
        engine.seek(0.0);
        engine.play();
        let dec_new = ms(t2);
        let total_new = 150.0 + read_new + dec_new;
        engine.pause();

        println!(
            "{set:>6} {kib:>9} {:>6.1} | {:>6.1} + {:>6.1} = {:>8.1} ms | {:>6.1} + {:>6.1} = {:>8.1} ms | {:>6.1} + {:>6.1} = {:>8.1} ms",
            from / 1000.0,
            read_old,
            dec_old,
            total_old,
            read_seg,
            dec_seg,
            total_seg,
            read_new,
            dec_new,
            total_new
        );
        old_sum += total_old;
        seg_sum += total_seg;
        new_sum += total_new;
        count += 1;
    }
    println!(
        "mean over {count} songs: old {:.1} ms (350 ms rest + work), 30 s segment {:.1} ms and new {:.1} ms (150 ms rest + work)",
        old_sum / count as f64,
        seg_sum / count as f64,
        new_sum / count as f64
    );
    Ok(())
}
