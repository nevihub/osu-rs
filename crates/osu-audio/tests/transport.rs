use osu_audio::{AudioConfig, AudioEngine, FakeDeviceConfig};
use std::time::Duration;

#[test]
fn clock_is_monotonic_while_playing_even_with_callback_jitter() {
    let (engine, mut dev) = AudioEngine::new_fake(
        AudioConfig::default(),
        FakeDeviceConfig {
            sample_rate: 48_000,
            channels: 2,
            buffer_frames: 480, // 10 ms
            output_delay: Duration::from_millis(12),
        },
    );
    let clock = engine.clock();

    engine.play();
    assert!(engine.is_playing());

    let mut prev = clock.now_ms();
    // Simulate 200 callbacks (~2 s) with alternating +/- 1.5 ms arrival jitter
    // and high-frequency reads (10 reads per callback = 1000 Hz).
    let mut buf = vec![0.0f32; 480 * 2];
    for cb in 0..200u64 {
        let jitter_us: i64 = match cb % 4 {
            0 => 0,
            1 => 1500,
            2 => -1200,
            _ => 800,
        };
        let target_ns = (cb as i64 * 10_000 + jitter_us).max(0) as u64 * 1_000;
        if target_ns > dev.time_ns() {
            let start = dev.time_ns();
            let span = target_ns - start;
            for sub in 1..=10u64 {
                dev.set_time_ns(start + span * sub / 10);
                let t = clock.now_ms();
                assert!(
                    t >= prev,
                    "clock went backwards at cb {cb} sub {sub}: {prev} -> {t}"
                );
                prev = t;
            }
        }
        dev.pull_into(&mut buf);
        let t = clock.now_ms();
        assert!(
            t >= prev,
            "clock went backwards across callback {cb}: {prev} -> {t}"
        );
        prev = t;
    }
    assert!(prev > 1900.0 && prev < 2100.0, "unexpected final time {prev}");
}

#[test]
fn seek_lands_exactly_paused_and_playing() {
    let (engine, mut dev) =
        AudioEngine::new_fake(AudioConfig::default(), FakeDeviceConfig::default());
    let clock = engine.clock();

    // Seek while paused.
    engine.seek(12_345.678);
    assert!((clock.now_ms() - 12_345.678).abs() < 1e-9);
    dev.step();
    assert!((clock.now_ms() - 12_345.678).abs() < 1e-9);

    // Seek backward while playing.
    engine.play();
    for _ in 0..10 {
        dev.step();
    }
    assert!(clock.now_ms() > 12_400.0);

    engine.seek(5_000.0);
    assert!((clock.now_ms() - 5_000.0).abs() < 1e-9);
    // Pull callback at same instant, then verify exact landing.
    let mut buf = vec![0.0f32; 480 * 2];
    dev.pull_into(&mut buf);
    assert!((clock.now_ms() - 5_000.0).abs() < 1e-9);
}
