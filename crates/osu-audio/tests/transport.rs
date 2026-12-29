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

/// 60 s of audio with a known sample clock. Callback arrival jitter changes when we
/// observe the device, not the number of samples it has played. With 200 ppm skew
/// the device itself runs slower, by 12 ms over the minute.
fn clock_error(frames: u32, delay_ms: u64, rate: f64, mut timing: impl FnMut(u64, f64) -> (f64, f64)) -> (f64, f64) {
    let (audio, mut dev) = AudioEngine::new_fake(
        AudioConfig::default(),
        FakeDeviceConfig { sample_rate: 48_000, channels: 2, buffer_frames: frames, output_delay: Duration::from_millis(delay_ms) },
    );
    audio.install_music(AudioEngine::decode_virtual_music(120_000.0, 0.0, None)).unwrap();
    audio.try_set_rate(rate).unwrap();
    audio.try_seek_with_playback(0.0, Some(true)).unwrap();
    let clock = audio.clock();
    let mut buf = vec![0.0; frames as usize * 2];
    let (mut peak, mut settled) = (0.0_f64, 0.0_f64);
    for i in 0..60 * 48_000 / u64::from(frames) {
        let played = (i * u64::from(frames)) as f64 / 48.0;
        let (now, expected) = timing(i, played);
        dev.set_time_ns((now * 1e6).round() as u64);
        dev.pull_into(&mut buf);
        let error = (clock.now_ms() - expected * rate).abs();
        peak = peak.max(error);
        if played >= 1500.0 {
            settled = settled.max(error);
        }
    }
    (peak, settled)
}

#[test]
fn clock_corrections_settle_after_one_late_callback() {
    let (_, settled) = clock_error(480, 12, 1.0, |i, t| {
        let now = if i == 20 { t + 3.0 } else { t };
        (now, now)
    });
    assert!(settled < 0.01, "one late callback still moves the clock by {settled:.4} ms");
}

#[test]
fn clock_stays_with_the_samples_through_a_minute_of_callback_jitter() {
    for (frames, delay, rate) in [(256, 5, 1.0), (480, 12, 0.75), (144, 6, 1.5), (128, 180, 1.5)] {
        let mut seed = 175372_u64;
        let (peak, _) = clock_error(frames, delay, rate, |i, t| {
            seed = seed.wrapping_mul(0x5851f42d4c957f2d).wrapping_add(1);
            let now = t + if i == 0 { 0.0 } else { (seed >> 32) as f64 / 4294967296.0 - 0.5 };
            (now, now)
        });
        eprintln!("{frames} frames at {rate}x, peak error {peak:.4} ms");
        assert!(peak < rate, "half a millisecond of jitter moved the clock by {peak:.4} ms");
    }
}

#[test]
fn clock_tracks_the_devices_actual_sample_rate() {
    let (peak, _) = clock_error(256, 5, 1.0, |_, played| (played * 1.0002, played));
    assert!(peak < 0.1, "200 ppm of drift moved the clock by {peak:.4} ms");
}

#[test]
fn a_speed_change_waits_for_the_buffered_music() {
    // The last case slows down with more frames in flight than the clock's history holds.
    for (delay_ms, block_ms, from, to) in [
        (0_u64, 10, 1.0, 2.0), (15, 10, 1.0, 2.0), (30, 10, 1.0, 2.0), (180, 5, 2.0, 0.5),
    ] {
        let frames = (block_ms * 48) as u32;
        let (audio, mut dev) = AudioEngine::new_fake(
            AudioConfig::default(),
            FakeDeviceConfig { sample_rate: 48_000, channels: 2, buffer_frames: frames, output_delay: Duration::from_millis(delay_ms) },
        );
        audio.install_music(AudioEngine::decode_virtual_music(10_000.0, 0.0, None)).unwrap();
        let clock = audio.clock();
        let mut buf = vec![0.0; frames as usize * 2];
        audio.try_set_rate(from).unwrap();
        audio.play();
        for ms in 0_u64..=500 {
            dev.set_time_ns(ms * 1_000_000);
            if ms == 100 { audio.try_set_rate(to).unwrap(); }
            if ms % block_ms == 0 { dev.pull_into(&mut buf); }
            let expected = ms as f64 * from + ms.saturating_sub(100 + delay_ms) as f64 * (to - from);
            // One output frame at 2x allows for sample rounding at the rate boundary.
            assert!((clock.now_ms() - expected).abs() <= 2.0 / 48.0, "{ms} ms, delay {delay_ms}: {} instead of {expected}", clock.now_ms());
        }
    }
}

/// A ramp WAV at 44.1 kHz where each sample encodes its music time in ms:
/// frame `i` is `i / 4e6`, and the mixer's 0.8 track volume recovers the position.
fn ramp_wav(seconds: u32) -> Vec<u8> {
    let sample_rate = 44_100u32;
    let frames = sample_rate * seconds;
    let data_size = frames * 8;
    let mut wav = Vec::with_capacity(44 + data_size as usize);
    wav.extend_from_slice(b"RIFF");
    wav.extend_from_slice(&(36 + data_size).to_le_bytes());
    wav.extend_from_slice(b"WAVEfmt ");
    wav.extend_from_slice(&16u32.to_le_bytes());
    wav.extend_from_slice(&3u16.to_le_bytes()); // IEEE float
    wav.extend_from_slice(&2u16.to_le_bytes());
    wav.extend_from_slice(&sample_rate.to_le_bytes());
    wav.extend_from_slice(&(sample_rate * 8).to_le_bytes());
    wav.extend_from_slice(&8u16.to_le_bytes());
    wav.extend_from_slice(&32u16.to_le_bytes());
    wav.extend_from_slice(b"data");
    wav.extend_from_slice(&data_size.to_le_bytes());
    for i in 0..frames {
        let v = (i as f32 / 4.0e6).to_le_bytes();
        wav.extend_from_slice(&v);
        wav.extend_from_slice(&v);
    }
    wav
}

fn ramp_ms(sample: f32) -> f64 {
    // lazer's global_track_volume_adjust, applied to all music by the mixer.
    const TRACK_GAIN: f32 = 0.8;
    f64::from(sample / TRACK_GAIN) * 4.0e6 / 44.1
}

#[test]
fn preserve_pitch_stretches_rates_outside_one_stretchers_range_like_the_clock() {
    // Default (PreservePitch) used to keep only one WSOLA stretcher, which accepts
    // 0.25..=3.0: rates outside that range played at the clamped rate while the
    // clock advanced at the requested one (0.05x against 0.25x audio).
    for (rate, run_ms) in [(0.05_f64, 3000_u32), (3.5, 1500), (osu_audio::MIN_RATE, 10000)] {
        let (engine, mut dev) = AudioEngine::new_fake(
            AudioConfig::default(),
            FakeDeviceConfig {
                sample_rate: 48_000,
                channels: 2,
                buffer_frames: 480,
                output_delay: Duration::from_millis(20),
            },
        );
        let clock = engine.clock();
        engine.load_music(ramp_wav(10)).unwrap();
        engine.try_set_rate(rate).unwrap();
        engine.try_seek_with_playback(0.0, Some(true)).unwrap();
        let mut out_l = Vec::new();
        for _ in 0..run_ms / 10 {
            let buf = dev.step();
            out_l.extend(buf.as_chunks::<2>().0.iter().map(|f| f[0]));
        }
        let expected = f64::from(run_ms) * rate;
        let now = clock.now_ms();
        assert!((now - expected).abs() < 1e-6, "rate {rate}: clock {now} instead of {expected}");
        // The frame heard at run_ms was written 20 ms earlier; the 10 ms callback
        // blocks are contiguous from t = 0, so it is frame (run_ms - 20) ms.
        let heard = ramp_ms(out_l[((run_ms - 20) * 48) as usize]);
        assert!((heard - expected).abs() < 2.5, "rate {rate}: music heard at {heard} instead of {expected}");
        assert!((now - heard).abs() < 2.5, "rate {rate}: clock {now} against heard music {heard}");
    }
}

#[test]
fn a_rate_change_after_seek_or_resume_applies_from_its_issue_time_without_a_jump() {
    let device = FakeDeviceConfig {
        sample_rate: 48_000,
        channels: 2,
        buffer_frames: 480,
        output_delay: Duration::from_millis(20),
    };
    // Seek while playing, then change rate in the same callback interval.
    let (engine, mut dev) = AudioEngine::new_fake(AudioConfig::default(), device.clone());
    engine.install_music(AudioEngine::decode_virtual_music(120_000.0, 0.0, None)).unwrap();
    let clock = engine.clock();
    dev.set_time_ns(0);
    engine.try_seek_with_playback(1_000.0, Some(true)).unwrap();
    for _ in 0..100 {
        dev.step();
    }
    assert!((clock.now_ms() - 2_000.0).abs() < 1e-6);
    dev.set_time_ns(1_005_000_000);
    engine.try_seek_with_playback(5_000.0, Some(true)).unwrap();
    assert!((clock.now_ms() - 5_000.0).abs() < 1e-6);
    dev.set_time_ns(1_007_000_000);
    engine.try_set_rate(1.5).unwrap();
    assert!((clock.now_ms() - 5_002.0).abs() < 1e-6);
    dev.set_time_ns(1_009_000_000);
    assert!((clock.now_ms() - 5_005.0).abs() < 1e-6);
    dev.set_time_ns(1_010_000_000);
    let before = clock.now_ms();
    assert!((before - 5_006.5).abs() < 1e-6);
    let _ = dev.pull_frames(480);
    assert!((clock.now_ms() - before).abs() < 1e-6, "callback moved the clock: {before} -> {}", clock.now_ms());

    // Resume from pause, then change rate before the next callback.
    let (engine, mut dev) = AudioEngine::new_fake(AudioConfig::default(), device);
    engine.install_music(AudioEngine::decode_virtual_music(120_000.0, 0.0, None)).unwrap();
    let clock = engine.clock();
    dev.set_time_ns(0);
    engine.try_seek_with_playback(1_000.0, Some(true)).unwrap();
    for _ in 0..100 {
        dev.step();
    }
    engine.try_pause().unwrap();
    dev.set_time_ns(1_010_000_000);
    let _ = dev.pull_frames(480);
    assert!((clock.now_ms() - 2_000.0).abs() < 1e-6);
    dev.set_time_ns(1_020_000_000);
    engine.try_play().unwrap();
    dev.set_time_ns(1_022_000_000);
    engine.try_set_rate(1.5).unwrap();
    dev.set_time_ns(1_027_000_000);
    assert!((clock.now_ms() - 2_009.5).abs() < 1e-6);
    dev.set_time_ns(1_030_000_000);
    let before = clock.now_ms();
    assert!((before - 2_014.0).abs() < 1e-6);
    let _ = dev.pull_frames(480);
    assert!((clock.now_ms() - before).abs() < 1e-6, "callback moved the clock: {before} -> {}", clock.now_ms());
}

#[test]
fn successive_speed_changes_follow_the_music_already_queued() {
    let (audio, mut dev) = AudioEngine::new_fake(
        AudioConfig::default(),
        FakeDeviceConfig { sample_rate: 48_000, channels: 2, buffer_frames: 480, output_delay: Duration::from_millis(120) },
    );
    audio.install_music(AudioEngine::decode_virtual_music(10_000.0, 0.0, None)).unwrap();
    let clock = audio.clock();
    audio.play();
    for ms in 0_u64..=450 {
        dev.set_time_ns(ms * 1_000_000);
        // Commands between callbacks. The device starts writing the new rates
        // at 100, 140 and 180 ms, but they reach the listener 120 ms later.
        match ms {
            92 => audio.try_set_rate(2.0).unwrap(),
            132 => audio.try_set_rate(0.5).unwrap(),
            172 => audio.try_set_rate(1.0).unwrap(),
            _ => {}
        }
        if ms % 10 == 0 { dev.pull_into(&mut [0.0; 960]); }
        let expected = ms as f64 + ms.saturating_sub(220) as f64
            - 1.5 * ms.saturating_sub(260) as f64 + 0.5 * ms.saturating_sub(300) as f64;
        let actual = clock.now_ms();
        assert!((actual - expected).abs() <= 2.0 / 48.0, "at {ms} ms, saw {actual} instead of {expected}");
    }
}
