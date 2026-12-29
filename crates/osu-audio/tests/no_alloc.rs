//! Proves the sound callback and the game-thread triggers never touch the heap.
//!
//! A counting global allocator counts every allocation, reallocation and free made
//! on the thread that armed it. The test arms it around the mixer callback (music at
//! 1.5x with the stretcher, 16 voices, 2 loops) and around each game-thread call.

use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::Cell;
use std::time::Duration;

use osu_audio::{AudioConfig, AudioEngine, FakeDeviceConfig, SpeedMode};

struct Counting;

thread_local! {
    static ARMED: Cell<bool> = const { Cell::new(false) };
    // Per thread like ARMED, so tests running in parallel cannot add to or reset each other's count.
    static HEAP_CALLS: Cell<usize> = const { Cell::new(0) };
}

fn note() {
    if ARMED.try_with(Cell::get).unwrap_or(false) {
        let _ = HEAP_CALLS.try_with(|c| c.set(c.get() + 1));
    }
}

// SAFETY: forwards to the system allocator unchanged.
unsafe impl GlobalAlloc for Counting {
    unsafe fn alloc(&self, l: Layout) -> *mut u8 {
        note();
        // SAFETY: the caller upholds `GlobalAlloc::alloc`'s contract; forward the request unchanged.
        unsafe { System.alloc(l) }
    }
    unsafe fn dealloc(&self, p: *mut u8, l: Layout) {
        note();
        // SAFETY: the caller passes a live allocation from this allocator for `l`; forward the free unchanged.
        unsafe { System.dealloc(p, l) }
    }
    unsafe fn realloc(&self, p: *mut u8, l: Layout, n: usize) -> *mut u8 {
        note();
        // SAFETY: the caller upholds `GlobalAlloc::realloc`'s contract; forward the resize unchanged.
        unsafe { System.realloc(p, l, n) }
    }
}

#[global_allocator]
static A: Counting = Counting;

/// Runs `f` with counting armed on this thread and returns how many heap calls it made.
fn count<R>(f: impl FnOnce() -> R) -> (R, usize) {
    HEAP_CALLS.with(|c| c.set(0));
    ARMED.with(|a| a.set(true));
    let r = f();
    ARMED.with(|a| a.set(false));
    (r, HEAP_CALLS.with(Cell::get))
}

fn wav(rate: u32, frames: usize, f: impl Fn(usize) -> f32) -> Vec<u8> {
    let data = frames * 8;
    let mut o = Vec::new();
    o.extend_from_slice(b"RIFF");
    o.extend_from_slice(&(36 + data as u32).to_le_bytes());
    o.extend_from_slice(b"WAVEfmt ");
    o.extend_from_slice(&16u32.to_le_bytes());
    o.extend_from_slice(&3u16.to_le_bytes());
    o.extend_from_slice(&2u16.to_le_bytes());
    o.extend_from_slice(&rate.to_le_bytes());
    o.extend_from_slice(&(rate * 8).to_le_bytes());
    o.extend_from_slice(&8u16.to_le_bytes());
    o.extend_from_slice(&32u16.to_le_bytes());
    o.extend_from_slice(b"data");
    o.extend_from_slice(&(data as u32).to_le_bytes());
    for i in 0..frames {
        let v = f(i);
        o.extend_from_slice(&v.to_le_bytes());
        o.extend_from_slice(&v.to_le_bytes());
    }
    o
}

#[test]
fn callback_and_game_thread_triggers_never_allocate() {
    // The counter itself works: a plain allocation is seen.
    let (_, seen) = count(|| std::hint::black_box(Vec::<u8>::with_capacity(64)));
    assert!(seen >= 1, "counter did not see an allocation: {seen}");

    let (engine, mut dev) = AudioEngine::new_fake(
        AudioConfig::default(),
        FakeDeviceConfig {
            sample_rate: 48_000,
            channels: 2,
            buffer_frames: 128,
            output_delay: Duration::from_millis(5),
        },
    );
    let tone = |hz: f32| move |i: usize| (i as f32 * hz * std::f32::consts::TAU / 44_100.0).sin() * 0.2;
    engine.load_music(wav(44_100, 44_100 * 30, tone(220.0))).unwrap();
    let hit = engine.load_sample(wav(44_100, 4_410, tone(1000.0))).unwrap();
    let slide = engine.load_sample(wav(44_100, 4_410, tone(300.0))).unwrap();
    engine.set_rate(1.5);
    engine.play();
    let mut out = vec![0.0f32; 128 * 2];
    // Warm up outside the count (first callbacks apply the load commands).
    for _ in 0..200 {
        dev.step_into(&mut out);
    }
    // The levels' tables are built on the first read (outside the count, like any first use).
    let mut levels = osu_audio::MusicLevels::default();
    engine.music_levels(&mut levels);
    assert!(levels.active && levels.maximum() > 0.0, "the music plays, so it has levels");
    // the watched sample's voice is tapped on the sound thread, and read once per frame on the game thread
    engine.watch_sample(Some(hit));
    let mut sample_levels = osu_audio::MusicLevels::default();
    engine.sample_levels(&mut sample_levels);

    let (mut cb_calls, mut game_calls) = (0usize, 0usize);
    let mut loops = Vec::with_capacity(4);
    for i in 0..3_000u32 {
        let (_, g) = count(|| {
            engine.set_mix_volumes(0.8, 0.6, 0.4, (i % 100) as f32 / 100.0);
            for k in 0..6 {
                engine.play_sample_timed(hit, 0.7, (k as f32 - 3.0) / 3.0, osu_audio::HitStamps { input_qpc: 5, seen_qpc: 6 });
            }
            // pitched one-shots: voices that resample (the callback side is counted below)
            for k in 0..3 {
                engine.play_sample_pitched(hit, 0.6, 0.0, 0.8 + ((i + k) % 9) as f32 * 0.05);
            }
            // the meter, as the UI reads it once per frame
            engine.music_levels(&mut levels);
            std::hint::black_box(&levels);
            engine.sample_levels(&mut sample_levels);
            std::hint::black_box(&sample_levels);
            if i % 100 == 0 {
                // Start two loops, retune them every callback, stop and start again.
                for h in loops.drain(..) {
                    engine.stop_loop(h);
                }
                loops.push(engine.start_loop(slide, 0.8, -0.3, 1.0).unwrap());
                loops.push(engine.start_hit_loop(slide, 0.6, 0.3, 1.2).unwrap());
            }
            for (j, h) in loops.iter().enumerate() {
                engine.set_loop_ratio(*h, 1.0 + (i % 100) as f32 / 100.0 + j as f32 * 0.1);
                engine.set_loop_volume(*h, 0.5);
                engine.set_loop_balance(*h, 0.1);
            }
            engine.set_volumes(1.0, 0.9, 0.8);
            let _ = engine.clock().now_ms();
        });
        game_calls += g;
        let (_, c) = count(|| dev.step_into(&mut out));
        cb_calls += c;
    }
    // Transport commands (seek, speed change) ride the same rings.
    let (_, t) = count(|| {
        engine.seek(5_000.0);
        engine.set_rate(1.25);
    });
    let (_, c) = count(|| {
        for _ in 0..50 {
            dev.step_into(&mut out);
        }
    });
    println!("heap calls: callback {cb_calls} (+{c} after seek/set_rate), game-thread triggers, pitched plays, level reads and loop calls {game_calls}, seek+set_rate {t}");
    assert_eq!(cb_calls, 0, "the sound callback touched the heap");
    assert_eq!(c, 0, "the sound callback touched the heap after seek/set_rate");
    assert_eq!(game_calls, 0, "play_sample_with / loop calls touched the heap");
    assert_eq!(t, 0, "seek / set_rate touched the heap");
}

#[test]
fn many_music_replacements_never_deallocate_on_sound_thread() {
    let (engine, mut dev) = AudioEngine::new_fake(
        AudioConfig::default(),
        FakeDeviceConfig {
            sample_rate: 48_000,
            channels: 2,
            buffer_frames: 128,
            output_delay: Duration::from_millis(5),
        },
    );
    let tone = |i: usize| (i as f32 * 440.0 * std::f32::consts::TAU / 44_100.0).sin() * 0.2;
    let music_wav = wav(44_100, 4_410, tone);

    // Push more than GARBAGE_QUEUE_CAPACITY (128) replacements without stepping the device.
    let mut rejected = 0usize;
    for _ in 0..160 {
        if engine.load_music(music_wav.clone()).is_err() {
            rejected += 1;
        }
    }

    let mut out = vec![0.0f32; 128 * 2];
    let (_, cb_heap_calls) = count(|| dev.step_into(&mut out));
    assert_eq!(
        cb_heap_calls, 0,
        "sound callback allocated/freed {cb_heap_calls} times when draining music replacements (rejected={rejected})"
    );
    assert!(rejected > 0, "expected control side to bound replacements past garbage capacity");

    // Once the callback drained them, the control thread drains garbage and can load again.
    engine
        .load_music(music_wav)
        .expect("load_music should succeed again after callback drained previous replacements");
}

#[test]
fn speed_mode_switch_clearing_samples_and_streamed_music_never_touch_the_heap_on_the_sound_thread() {
    let (engine, mut dev) = AudioEngine::new_fake(
        AudioConfig::default(),
        FakeDeviceConfig {
            sample_rate: 48_000,
            channels: 2,
            buffer_frames: 128,
            output_delay: Duration::from_millis(5),
        },
    );
    let tone = |hz: f32| move |i: usize| (i as f32 * hz * std::f32::consts::TAU / 44_100.0).sin() * 0.2;
    let skin = engine.load_sample(wav(44_100, 4_410, tone(1000.0))).unwrap();
    let from = engine.sample_count();
    let mut maps = Vec::new();
    for k in 0..40 {
        maps.push(engine.load_sample(wav(44_100, 2_000, tone(200.0 + k as f32))).unwrap());
    }
    engine.load_music(wav(44_100, 44_100 * 30, tone(220.0))).unwrap();
    engine.play();
    let mut out = vec![0.0f32; 128 * 2];
    for _ in 0..100 {
        dev.step_into(&mut out);
    }
    let mut sound_thread_calls = 0usize;
    let mut run = |dev: &mut osu_audio::FakeAudioDevice, n: usize| {
        let (_, c) = count(|| {
            for _ in 0..n {
                dev.step_into(&mut out);
            }
        });
        sound_thread_calls += c;
    };

    // Speed mode switches (the new stretcher is built on this thread; the callback only swaps it).
    for mode in [SpeedMode::Resample, SpeedMode::PreservePitch, SpeedMode::Resample, SpeedMode::PreservePitch] {
        engine.set_speed_mode(mode).unwrap();
        run(&mut dev, 30);
        engine.play_sample_with(skin, 0.5, 0.0);
        run(&mut dev, 5);
    }

    // Clearing the map's samples (40 buffers go back through one garbage item), twice, then loading again.
    engine.play_sample_with(maps[3], 0.5, 0.0);
    engine.clear_samples_from(from).unwrap();
    run(&mut dev, 30);
    engine.clear_samples_from(from).unwrap();
    run(&mut dev, 5);
    let again = engine.load_sample(wav(44_100, 2_000, tone(300.0))).unwrap();
    engine.play_sample_with(again, 0.5, 0.0);
    run(&mut dev, 30);

    // Music that a worker is still filling: chunks appear while the callback reads them.
    let music = wav(44_100, 44_100 * 60, tone(330.0));
    engine.load_music_streaming(music, 0.0).unwrap();
    engine.play();
    run(&mut dev, 2_000);
    engine.seek(40_000.0);
    run(&mut dev, 500);
    println!("heap calls on the sound thread across mode switches, sample clears and streamed music: {sound_thread_calls}");
    assert_eq!(sound_thread_calls, 0, "the sound callback touched the heap");
}
