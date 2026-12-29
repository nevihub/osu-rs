    use super::*;
    use std::time::Duration;

    /// Builds a valid uncompressed stereo 32-bit float PCM WAV file in memory.
    fn make_wav_f32_stereo(sample_rate: u32, frames: &[(f32, f32)]) -> Vec<u8> {
        let channels: u16 = 2;
        let bits_per_sample: u16 = 32;
        let byte_rate = sample_rate * u32::from(channels) * u32::from(bits_per_sample / 8);
        let block_align = channels * (bits_per_sample / 8);
        let data_size = (frames.len() * usize::from(block_align)) as u32;
        let riff_size = 36 + data_size;

        let mut out = Vec::with_capacity(44 + data_size as usize);
        out.extend_from_slice(b"RIFF");
        out.extend_from_slice(&riff_size.to_le_bytes());
        out.extend_from_slice(b"WAVE");

        // fmt chunk (IEEE float = format tag 3)
        out.extend_from_slice(b"fmt ");
        out.extend_from_slice(&16u32.to_le_bytes());
        out.extend_from_slice(&3u16.to_le_bytes());
        out.extend_from_slice(&channels.to_le_bytes());
        out.extend_from_slice(&sample_rate.to_le_bytes());
        out.extend_from_slice(&byte_rate.to_le_bytes());
        out.extend_from_slice(&block_align.to_le_bytes());
        out.extend_from_slice(&bits_per_sample.to_le_bytes());

        // data chunk
        out.extend_from_slice(b"data");
        out.extend_from_slice(&data_size.to_le_bytes());
        for &(l, r) in frames {
            out.extend_from_slice(&l.to_le_bytes());
            out.extend_from_slice(&r.to_le_bytes());
        }
        out
    }

    #[test]
    fn a_late_silent_thread_skips_instead_of_catching_up() {
        let b = u64::from(SILENT_BUFFER);
        assert_eq!(silent_pull_plan(100, 0), (0, 0), "less than a period: nothing yet");
        assert_eq!(silent_pull_plan(b * 2, 0), (b * 2, b * 2), "a small backlog goes out in one pull");
        let (frames, pulled) = silent_pull_plan(12_000, 0); // 250 ms late
        assert!(frames <= SILENT_MAX_PULL, "{frames}");
        assert_eq!(pulled, 12_000, "the backlog is dropped, not owed");
        assert_eq!(silent_pull_plan(12_000, pulled), (0, 12_000));
    }

    #[test]
    fn a_silent_clock_does_not_jump_when_the_thread_is_late_across_a_seek() {
        let hold = Arc::new(AtomicBool::new(false));
        let engine = AudioEngine::new_silent_with(AudioConfig::default(), Arc::clone(&hold), |name, job| std::thread::Builder::new().name(name).spawn(job).map(|_| ())).expect("starts");
        engine.load_music(sine_wav(44_100, 440.0, 5)).expect("music loads");
        engine.play();
        std::thread::sleep(Duration::from_millis(100));
        hold.store(true, Ordering::Release);
        engine.seek(2000.0);
        let t0 = Instant::now();
        std::thread::sleep(Duration::from_millis(300)); // the thread is late by 300 ms across the seek
        hold.store(false, Ordering::Release);
        std::thread::sleep(Duration::from_millis(250));
        let wall = t0.elapsed().as_secs_f64() * 1000.0;
        let pos = engine.clock().now_ms();
        let expected = 2000.0 + wall;
        assert!((pos - expected).abs() < 90.0, "clock {pos:.0} ms, real time says about {expected:.0} ms");
    }

    #[test]
    fn a_silent_engine_that_cannot_start_its_thread_is_an_error() {
        let r = AudioEngine::new_silent_with(AudioConfig::default(), Arc::new(AtomicBool::new(false)), |_, _| Err(std::io::Error::other("no threads")));
        assert!(matches!(r, Err(AudioError::Device(m)) if m.contains("no threads")));
    }

    #[test]
    fn only_the_two_exclusive_refusals_fall_back_to_shared() {
        // (is it the ExclusiveMode variant, its text)
        let engine_for = |exclusive_variant: bool, text: &'static str| {
            AudioEngine::new_with(AudioConfig { exclusive: true, ..AudioConfig::default() }, move |cfg, sh| {
                if cfg.exclusive {
                    return Err(if exclusive_variant { AudioError::ExclusiveMode(text.into()) } else { AudioError::Device(text.into()) });
                }
                let (_d, info, tx, rx) = AudioEngine::fake_stream(cfg, sh, &Arc::new(AtomicU64::new(0)), &FakeDeviceConfig::default());
                Ok((OutputBackend::Fake, info, tx, rx))
            })
        };
        for text in [
            "device is already in exclusive use by another application (AUDCLNT_E_DEVICE_IN_USE) [0x8889000A]",
            "exclusive mode is disabled for this device in Windows Sound settings (AUDCLNT_E_EXCLUSIVE_MODE_NOT_ALLOWED) [0x88890004]",
        ] {
            assert!(engine_for(true, text).is_ok(), "{text}");
        }
        for (variant, text) in [
            (false, "IAudioClient::Start: audio device was disconnected or invalidated (AUDCLNT_E_DEVICE_INVALIDATED) [0x88890004]"),
            (true, "GetMixFormat: interface not supported on this Windows version/driver (E_NOINTERFACE) [0x80004002]"),
            (true, "no supported exclusive-mode format/period succeeded (24 bit @ 3ms: buffer size not aligned)"),
            (true, "invalid mix format: x"),
            (false, "exclusive in use AUDCLNT_E_DEVICE_IN_USE but as a plain device error"),
        ] {
            assert!(engine_for(variant, text).is_err(), "{text} must keep failing the open");
        }
    }

    #[test]
    fn a_silent_engine_runs_its_clock_in_real_time() {
        let engine = AudioEngine::new_silent(AudioConfig::default()).expect("starts");
        assert!(engine.is_silent());
        assert_eq!(engine.stats().device_name, "No sound");
        engine.load_music(sine_wav(44_100, 440.0, 3)).expect("music loads");
        engine.play();
        let clock = engine.clock();
        std::thread::sleep(Duration::from_millis(100));
        let instant = Instant::now();
        let at_input = clock.now_ms_at(instant);
        let a = clock.now_ms();
        std::thread::sleep(Duration::from_millis(400));
        let b = clock.now_ms();
        assert!(a > 0.0, "the clock started: {a}");
        assert!((380.0..=700.0).contains(&(b - a)), "400 ms of wall time moved the clock by {} ms", b - a);
        // There is no physical sample clock to chase. A later, uneven wake must
        // still put that same input at the same point on the playback line.
        assert!((clock.now_ms_at(instant) - at_input).abs() < 0.001, "silent callbacks changed the input timestamp");
        assert!(engine.stats().callback_count > 10, "the mixer is pulled");
        // the device-only calls are harmless
        assert_eq!(engine.set_exclusive(true).ok(), Some(false));
        assert!(engine.reopen().is_ok());
        assert!(engine.recover().is_none());
    }

    #[test]
    fn set_output_device_records_the_request_on_a_fake_engine() {
        let (engine, _dev) = AudioEngine::new_fake(AudioConfig::default(), FakeDeviceConfig::default());
        assert_eq!(engine.output_device(), None, "Default at start");
        assert!(!engine.set_output_device(Some("dev-b".into())).unwrap(), "a fake engine is not reopened");
        assert_eq!(engine.output_device().as_deref(), Some("dev-b"));
        assert!(!engine.set_output_device(Some("dev-b".into())).unwrap(), "the same request again is a no-op");
        engine.set_output_device(None).unwrap();
        assert_eq!(engine.output_device(), None, "back to Default");
    }

    #[test]
    fn set_exclusive_records_the_mode_on_a_fake_engine() {
        let (engine, _dev) = AudioEngine::new_fake(AudioConfig::default(), FakeDeviceConfig::default());
        assert!(!engine.exclusive());
        assert!(!engine.set_exclusive(true).unwrap(), "a fake engine is not reopened");
        assert!(engine.exclusive());
        assert!(!engine.set_exclusive(true).unwrap());
        engine.set_exclusive(false).unwrap();
        assert!(!engine.exclusive());
    }

    #[test]
    fn small_callback_jitter_does_not_amplify_over_a_song() {
        // 10 ms of audio per callback, with deterministic arrival jitter up to 1.5 ms.
        // Real playback and the No sound pump both steer from the audible sample position.
        for (rate, latency_ms) in [(1.0, 0), (1.0, 12), (1.5, 25)] {
            let (engine, mut dev) = AudioEngine::new_fake(
                AudioConfig::default(),
                FakeDeviceConfig {
                    sample_rate: 48_000,
                    channels: 2,
                    buffer_frames: 480,
                    output_delay: Duration::from_millis(latency_ms),
                },
            );
            let clock = engine.clock();
            engine.set_rate(rate);
            engine.play();
            let mut buf = [0.0f32; 960];
            let mut seed = 145_u32;
            let mut worst = 0.0_f64;
            for cb in 0..15_000_u64 {
                seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
                let jitter = if cb == 0 { 0 } else { i64::from(seed % 3001) - 1500 };
                let us = (cb as i64 * 10_000 + jitter) as u64;
                dev.set_time_ns(us * 1000);
                dev.pull_into(&mut buf);
                let drift = clock.now_ms() / rate - us as f64 / 1000.0;
                worst = worst.max(drift.abs());
            }
            assert!(worst <= 2.0, "{rate}x, {latency_ms} ms latency: {worst:.3} ms clock error");
        }
    }

    #[test]
    fn negative_lead_in_reaches_zero_at_exact_real_time() {
        let sample_rate = 48_000u32;
        let output_delay = Duration::from_millis(20);
        let (engine, mut dev) = AudioEngine::new_fake(
            AudioConfig::default(),
            FakeDeviceConfig {
                sample_rate,
                channels: 2,
                buffer_frames: 480, // 10 ms
                output_delay,
            },
        );
        // Load a 1-second music buffer filled with 0.5 so we can also detect when sample 0 starts.
        let music_frames = vec![(0.5f32, 0.5f32); sample_rate as usize];
        let wav = make_wav_f32_stereo(sample_rate, &music_frames);
        let info = engine.load_music(wav).expect("valid wav");
        assert_eq!(info.frames, sample_rate as usize);

        let clock = engine.clock();
        engine.seek(-2_000.0);
        assert!((clock.now_ms() - (-2_000.0)).abs() < 1e-9);
        engine.play();

        // Advance 200 callbacks = 2000 ms real time.
        // Because output_delay is 20 ms, sample 0 should be written at callback 198 (t = 1980 ms)
        // so that it reaches the speakers at t = 2000 ms!
        let mut first_nonzero_cb = None;
        for cb in 0..200u32 {
            let buf = dev.step();
            if first_nonzero_cb.is_none() && buf.iter().any(|&s| s.abs() > 1e-4) {
                first_nonzero_cb = Some(cb);
            }
        }

        assert_eq!(
            first_nonzero_cb,
            Some(198),
            "sample 0 must enter the 20 ms pipeline at t=1980 ms to be heard at t=2000 ms"
        );
        assert!(
            clock.now_ms().abs() < 1e-6,
            "clock must reach 0.0 ms at exactly 2000 ms real time, got {}",
            clock.now_ms()
        );
    }

    /// lazer's fail animation on the music: the clock runs `1 - t / 2.5 s` as fast and stops, the sound loses its high end and half its
    /// level, and a hit sound played after it is not touched (the filters sit on the track mixer only).
    #[test]
    fn fail_effect_slows_the_clock_to_a_stop_and_leaves_hit_sounds_alone() {
        let sample_rate = 48_000u32;
        let (engine, mut dev) = AudioEngine::new_fake(
            AudioConfig::default(),
            FakeDeviceConfig { sample_rate, channels: 2, buffer_frames: 480, output_delay: Duration::from_millis(10) },
        );
        // 20 s of a 2 kHz sine at 0.5
        let music: Vec<(f32, f32)> = (0..sample_rate * 20)
            .map(|n| {
                let v = 0.5 * (2.0 * std::f32::consts::PI * 2000.0 * (n % sample_rate) as f32 / sample_rate as f32).sin();
                (v, v)
            })
            .collect();
        engine.load_music(make_wav_f32_stereo(sample_rate, &music)).unwrap();
        let hit = engine.load_sample(make_wav_f32_stereo(sample_rate, &vec![(0.5f32, 0.5f32); 4800])).unwrap();
        let clock = engine.clock();
        engine.seek(1_000.0);
        engine.play();
        let rms = |b: &[f32]| (b.iter().map(|s| s * s).sum::<f32>() / b.len() as f32).sqrt();
        // half a second of normal play
        let mut level_before = 0.0;
        for _ in 0..50 {
            level_before = rms(&dev.step());
        }
        assert!((level_before - MUSIC_RMS).abs() < 0.01, "plain music rms {level_before}");
        let at_start = clock.now_ms();
        engine.start_fail_effect();
        // 2.6 s: the animation runs 2.5 s
        let mut mid_level = 0.0;
        for cb in 0..260 {
            let b = dev.step();
            if cb == 10 {
                mid_level = rms(&b);
            }
        }
        // 100 ms in the low-pass is at 22049 - 21749 * (1 - 0.96^3) = 20 kHz-ish: the 2 kHz sine only loses the half volume (0.5)
        assert!((mid_level - MUSIC_RMS * 0.5).abs() < 0.03, "level 100 ms into the fail {mid_level}");
        let stopped_at = clock.now_ms();
        // the music advanced the integral of the frequency ramp (1250 ms) plus the 10 ms the output delay keeps ahead
        let advance = stopped_at - at_start;
        assert!((advance - 1260.0).abs() < 10.0, "the clock advanced {advance} ms");
        let mut tail = 0.0f32;
        for _ in 0..30 {
            tail = tail.max(dev.step().iter().fold(0.0f32, |m, s| m.max(s.abs())));
        }
        assert!(tail < 0.005, "the music is silent at the end, peak {tail}");
        assert!((clock.now_ms() - stopped_at).abs() < 1e-6, "the clock is stopped");
        // a hit sound comes through in full
        engine.play_sample(hit, 1.0);
        let b = dev.step();
        let peak = b.iter().fold(0.0f32, |m, s| m.max(s.abs()));
        assert!(peak > 0.2, "hit sound peak {peak}");
    }

    #[test]
    fn track_filters_and_volume_touch_the_music_and_leave_hit_sounds_alone() {
        let sample_rate = 48_000u32;
        let (engine, mut dev) = AudioEngine::new_fake(
            AudioConfig::default(),
            FakeDeviceConfig { sample_rate, channels: 2, buffer_frames: 480, output_delay: Duration::from_millis(10) },
        );
        // 10 s of a 5 kHz sine at 0.5: rms 0.3535 (times the global track volume adjustment)
        let music: Vec<(f32, f32)> = (0..sample_rate * 10)
            .map(|n| {
                let v = 0.5 * (2.0 * std::f32::consts::PI * 5000.0 * (n % sample_rate) as f32 / sample_rate as f32).sin();
                (v, v)
            })
            .collect();
        engine.load_music(make_wav_f32_stereo(sample_rate, &music)).unwrap();
        let hit = engine.load_sample(make_wav_f32_stereo(sample_rate, &vec![(0.5f32, 0.5f32); 4800])).unwrap();
        engine.play();
        let rms = |b: &[f32]| (b.iter().map(|s| s * s).sum::<f32>() / b.len() as f32).sqrt();
        let run = |dev: &mut FakeAudioDevice, n: usize| {
            let mut last = 0.0;
            for _ in 0..n {
                last = rms(&dev.step());
            }
            last
        };
        assert!((run(&mut dev, 30) - MUSIC_RMS).abs() < 0.01);
        // lazer: a duck's low-pass at 300 Hz takes the 5 kHz sine away
        engine.set_track_filters(300, 1);
        assert!(run(&mut dev, 30) < 0.01);
        // a high-pass at 300 Hz lets it through and a low-pass at 22049 is off again
        engine.set_track_filters(22049, 300);
        assert!((run(&mut dev, 30) - MUSIC_RMS).abs() < 0.02);
        engine.set_track_filters(22049, 1);
        assert!((run(&mut dev, 30) - MUSIC_RMS).abs() < 0.01);
        // the volume adjustment multiplies the music volume
        engine.set_track_volume(0.25);
        assert!((run(&mut dev, 30) - MUSIC_RMS * 0.25).abs() < 0.01);
        // hit sounds come through in full whatever the track does
        engine.set_track_filters(300, 1);
        engine.play_sample(hit, 1.0);
        let b = dev.step();
        let peak = b.iter().fold(0.0f32, |m, s| m.max(s.abs()));
        assert!(peak > 0.45, "hit sound peak {peak}");
        // lazer: the mute button is a volume adjustment of 0 on the whole audio manager
        engine.set_muted(true);
        engine.set_track_filters(22049, 1);
        engine.play_sample(hit, 1.0);
        dev.step();
        let b = dev.step();
        assert!(b.iter().all(|s| s.abs() < 1e-6), "muted: peak {}", b.iter().fold(0.0f32, |m, s| m.max(s.abs())));
        engine.set_muted(false);
        assert!(run(&mut dev, 5) > 0.05);
    }

    #[test]
    fn rates_1_5_and_0_75_advance_at_exact_speed() {
        let (engine, mut dev) =
            AudioEngine::new_fake(AudioConfig::default(), FakeDeviceConfig::default());
        let clock = engine.clock();

        // 1.5x for 1000 ms real time -> 1500 ms music time.
        engine.set_rate(1.5);
        engine.seek(0.0);
        engine.play();
        for _ in 0..100 {
            dev.step();
        }
        assert!(
            (clock.now_ms() - 1_500.0).abs() < 1e-6,
            "expected 1500.0 ms at 1.5x, got {}",
            clock.now_ms()
        );

        // Switch to 0.75x for 1000 ms real time -> +750 ms -> 2250 ms.
        engine.set_rate(0.75);
        for _ in 0..100 {
            dev.step();
        }
        assert!(
            (clock.now_ms() - 2_250.0).abs() < 1e-6,
            "expected 2250.0 ms after 1s at 0.75x, got {}",
            clock.now_ms()
        );
    }

    #[test]
    fn ten_simulated_minutes_zero_drift() {
        let sample_rate = 48_000u32;
        let buffer_frames = 480u32; // 10 ms per callback
        let output_delay = Duration::from_millis(15);
        let (engine, mut dev) = AudioEngine::new_fake(
            AudioConfig::default(),
            FakeDeviceConfig {
                sample_rate,
                channels: 2,
                buffer_frames,
                output_delay,
            },
        );
        let clock = engine.clock();

        engine.seek(0.0);
        engine.play();

        let callbacks = 60_000u64; // 60,000 * 10 ms = 600,000 ms = 10 minutes
        let mut buf = vec![0.0f32; buffer_frames as usize * 2];
        for _ in 0..callbacks {
            dev.step_into(&mut buf);
        }

        let expected_samples_ms =
            (callbacks * u64::from(buffer_frames)) as f64 / f64::from(sample_rate) * 1000.0;
        let actual_ms = clock.now_ms();
        assert!(
            (actual_ms - expected_samples_ms).abs() < 1e-6,
            "drift after 10 minutes: expected {expected_samples_ms} ms, got {actual_ms} ms"
        );
        assert_eq!(engine.stats().callback_count, callbacks);
    }

    #[test]
    fn late_callbacks_count_as_underruns() {
        let (engine, mut dev) = AudioEngine::new_fake(
            AudioConfig::default(),
            FakeDeviceConfig { sample_rate: 48_000, channels: 2, buffer_frames: 480, output_delay: Duration::from_millis(10) },
        );
        for _ in 0..10 {
            dev.step();
        }
        assert_eq!(engine.stats().underruns, 0);
        dev.advance_time(Duration::from_millis(40)); // a callback 50 ms after the last one (10 ms buffers)
        dev.step();
        for _ in 0..5 {
            dev.step();
        }
        let s = engine.stats();
        assert_eq!(s.underruns, 1);
        assert_eq!(s.underrun_source, "late callbacks");
    }

    #[test]
    fn first_music_callback_is_stamped_once_per_install() {
        let (engine, mut dev) = AudioEngine::new_fake(
            AudioConfig::default(),
            FakeDeviceConfig { sample_rate: 48_000, channels: 2, buffer_frames: 480, output_delay: Duration::from_millis(10) },
        );
        let mut wav = Vec::new();
        let data = 48_000usize * 4 * 2;
        wav.extend_from_slice(b"RIFF");
        wav.extend_from_slice(&((36 + data) as u32).to_le_bytes());
        wav.extend_from_slice(b"WAVEfmt ");
        wav.extend_from_slice(&16u32.to_le_bytes());
        wav.extend_from_slice(&1u16.to_le_bytes());
        wav.extend_from_slice(&2u16.to_le_bytes());
        wav.extend_from_slice(&48_000u32.to_le_bytes());
        wav.extend_from_slice(&(48_000u32 * 4).to_le_bytes());
        wav.extend_from_slice(&4u16.to_le_bytes());
        wav.extend_from_slice(&16u16.to_le_bytes());
        wav.extend_from_slice(b"data");
        wav.extend_from_slice(&(data as u32).to_le_bytes());
        wav.resize(wav.len() + data, 0);
        engine.load_music(wav).unwrap();
        dev.step(); // paused: nothing rendered
        assert_eq!(engine.first_music_ns(), None);
        engine.play();
        dev.advance_time(Duration::from_millis(5));
        let t = dev.time_ns();
        dev.step();
        assert_eq!(engine.first_music_ns(), Some(t));
        dev.step();
        assert_eq!(engine.first_music_ns(), Some(t));
    }

    #[test]
    fn a_prepared_ui_sound_survives_a_device_change_during_decode() {
        let (engine, _old) = AudioEngine::new_fake(Default::default(), fake_cfg(10));
        let decode = engine.ui_sample_decoder();
        let key = std::path::Path::new("results/applause");
        let job = std::thread::spawn(move || decode(make_wav_f32_stereo(48_000, &[(0.25, 0.25); 4800])).unwrap());
        let mut dev = engine.reopen_fake(FakeDeviceConfig { sample_rate: 24_000, buffer_frames: 240, ..fake_cfg(10) }).unwrap();
        let id = engine.register_ui_sample(key, job.join().unwrap()).unwrap();
        assert_eq!(engine.load_ui_sample_bytes(key, Vec::new()).unwrap(), id);
        engine.set_volumes(1.0, 1.0, 1.0);
        engine.play_sample(id, 0.8);
        for _ in 0..10 {
            assert!((dev.step()[100] - 0.2).abs() < 0.005);
        }
        assert!(dev.step().iter().all(|v| *v == 0.0));
    }

    #[test]
    fn stopping_applause_leaves_other_sounds_and_later_plays_alone() {
        let (engine, mut device) = AudioEngine::new_fake(Default::default(), FakeDeviceConfig {
            sample_rate: 48_000, channels: 2, buffer_frames: 64, output_delay: Duration::ZERO,
        });
        engine.set_volumes(1.0, 1.0, 1.0);
        let wav = make_wav_f32_stereo(48_000, &[(0.25, 0.25); 512]);
        let id = engine.load_ui_sample_bytes(std::path::Path::new("applause"), wav.clone()).unwrap();
        let other = engine.load_sample(wav).unwrap();
        engine.play_sample(id, 0.8);
        assert!((device.step()[0] - 0.2).abs() < 0.001);
        assert!(engine.stop_sample(id));
        engine.play_sample(other, 0.4);
        assert!((device.step()[0] - 0.1).abs() < 0.001);
        engine.play_sample(id, 0.8);
        assert!(engine.stop_sample(id));
        engine.play_sample(id, 0.6);
        assert!((device.step()[0] - 0.25).abs() < 0.001);
        assert!(engine.stop_sample(other) && (device.step()[0] - 0.15).abs() < 0.001);
    }

    #[test]
    fn samples_mix_at_requested_volume() {
        let sample_rate = 48_000u32;
        let (engine, mut dev) = AudioEngine::new_fake(
            AudioConfig::default(),
            FakeDeviceConfig {
                sample_rate,
                channels: 2,
                buffer_frames: 64,
                output_delay: Duration::ZERO,
            },
        );

        let hit_a = make_wav_f32_stereo(sample_rate, &[(0.8, 0.4); 32]);
        let hit_b = make_wav_f32_stereo(sample_rate, &[(0.5, -0.2); 32]);
        let id_a = engine.load_sample(hit_a).expect("load hit_a");
        let id_b = engine.load_sample(hit_b).expect("load hit_b");

        engine.set_volumes(0.5, 1.0, 0.8); // effective sfx bus gain = 0.4
        engine.play_sample(id_a, 0.5); // total gain = 0.2 -> (0.16, 0.08)
        engine.play_sample(id_b, 0.25); // total gain = 0.1 -> (0.05, -0.02)

        let buf = dev.step();
        let expected_l = 0.8 * 0.2 + 0.5 * 0.1; // 0.21
        let expected_r = 0.4 * 0.2 + (-0.2) * 0.1; // 0.06

        for i in 0..32 {
            assert!(
                (buf[i * 2] - expected_l).abs() < 1e-5,
                "frame {i} L: expected {expected_l}, got {}",
                buf[i * 2]
            );
            assert!(
                (buf[i * 2 + 1] - expected_r).abs() < 1e-5,
                "frame {i} R: expected {expected_r}, got {}",
                buf[i * 2 + 1]
            );
        }
        // Remaining 32 frames must be silent once the samples finish.
        for i in 32..64 {
            assert_eq!(buf[i * 2], 0.0);
            assert_eq!(buf[i * 2 + 1], 0.0);
        }
    }

    #[test]
    fn pause_holds_clock_and_resumes_smoothly() {
        let (engine, mut dev) =
            AudioEngine::new_fake(AudioConfig::default(), FakeDeviceConfig::default());
        let clock = engine.clock();

        engine.seek(1_000.0);
        engine.play();
        for _ in 0..50 {
            dev.step();
        }
        assert!((clock.now_ms() - 1_500.0).abs() < 1e-6);

        engine.pause();
        assert!(!engine.is_playing());
        let paused_at = clock.now_ms();
        assert!((paused_at - 1_500.0).abs() < 1e-6);

        // Advance 2 seconds while paused: clock must not move.
        for _ in 0..200 {
            dev.step();
            assert!((clock.now_ms() - paused_at).abs() < 1e-9);
        }

        // Resume for 0.5 seconds: advances smoothly from 1500 to 2000.
        engine.play();
        assert!(engine.is_playing());
        for _ in 0..50 {
            dev.step();
        }
        assert!(
            (clock.now_ms() - 2_000.0).abs() < 1e-6,
            "expected 2000.0 ms after resume, got {}",
            clock.now_ms()
        );
    }

    #[test]
    fn clock_keeps_advancing_after_music_ends() {
        let sample_rate = 48_000u32;
        let (engine, mut dev) = AudioEngine::new_fake(
            AudioConfig::default(),
            FakeDeviceConfig {
                sample_rate,
                channels: 2,
                buffer_frames: 480,
                output_delay: Duration::ZERO,
            },
        );
        let wav = make_wav_f32_stereo(sample_rate, &[(0.25, 0.25); 4800]); // 100 ms
        let info = engine.load_music(wav).unwrap();
        assert!((info.duration_ms - 100.0).abs() < 1e-6);

        let clock = engine.clock();
        engine.play();
        // Run 500 ms (400 ms past end of music).
        let mut last_buf = Vec::new();
        for _ in 0..50 {
            last_buf = dev.step();
        }
        assert!((clock.now_ms() - 500.0).abs() < 1e-6);
        assert!(last_buf.iter().all(|&s| s == 0.0), "audio past end must be silent");
    }

    #[test]
    fn music_offset_shifts_clock_and_seek() {
        let (engine, mut dev) = AudioEngine::new_fake(
            AudioConfig {
                music_offset_ms: 25.0,
                ..AudioConfig::default()
            },
            FakeDeviceConfig {
                sample_rate: 48_000,
                channels: 2,
                buffer_frames: 480,
                output_delay: Duration::ZERO,
            },
        );
        let wav = make_wav_f32_stereo(48_000, &[(0.5, 0.5); 48_000]);
        engine.load_music(wav).unwrap();

        let clock = engine.clock();
        engine.seek(0.0);
        engine.play();

        // With +25 ms offset, raw music starts at -25 ms when map clock is 0 ms:
        // callbacks 0 (0..10 ms) and 1 (10..20 ms) are silent; callback 2 (20..30 ms) starts audio at frame 240.
        let b0 = dev.step();
        let b1 = dev.step();
        let b2 = dev.step();
        assert!(b0.iter().all(|&s| s == 0.0));
        assert!(b1.iter().all(|&s| s == 0.0));
        assert!(b2.iter().any(|&s| s > 0.1));
        assert!((clock.now_ms() - 30.0).abs() < 1e-6);
    }

    // ---- PreservePitch (WSOLA stretcher) tests --------------------------------
    //
    // Measured with the fake device (see the report in the commit notes): against
    // `rate * real time` the clock stays within 1.2 ms for 128..441-frame buffers at
    // rates 0.75..3.0, within 3.6 ms for a 2048-frame buffer; against the ramp music
    // really coming out it stays within 0.7 ms at 1.5 (2.8 ms at 3.0). The wobble is
    // the splice search (+/- 4 ms) seen through the clock's smoothing. Bounds below
    // leave about 2x room over what was measured.

    /// Tolerated |clock - rate * real time| at 480-frame buffers (measured max 1.2 ms).
    const CLOCK_BOUND_MS: f64 = 2.5;
    /// Tolerated |clock - music really heard| at rates up to 2.0 (measured max 1.3 ms).
    const HEARD_BOUND_MS: f64 = 2.5;

    fn fake_cfg(delay_ms: u64) -> FakeDeviceConfig {
        FakeDeviceConfig {
            sample_rate: 48_000,
            channels: 2,
            buffer_frames: 480, // 10 ms
            output_delay: Duration::from_millis(delay_ms),
        }
    }

    fn sine_wav(music_rate: u32, hz: f64, seconds: u32) -> Vec<u8> {
        let frames: Vec<(f32, f32)> = (0..music_rate * seconds)
            .map(|i| {
                let v = (std::f64::consts::TAU * hz * f64::from(i) / f64::from(music_rate)).sin()
                    as f32
                    * 0.5;
                (v, v)
            })
            .collect();
        make_wav_f32_stereo(music_rate, &frames)
    }

    /// Several non-harmonic tones plus a click train, so splices cannot all line up.
    fn rich_wav(music_rate: u32, seconds: u32) -> Vec<u8> {
        let frames: Vec<(f32, f32)> = (0..music_rate * seconds)
            .map(|i| {
                let t = f64::from(i) / f64::from(music_rate);
                let tau = std::f64::consts::TAU;
                let mut v = 0.2 * (tau * 220.0 * t).sin()
                    + 0.15 * (tau * 331.7 * t).sin()
                    + 0.1 * (tau * 1234.5 * t).sin();
                if i % (music_rate / 4) < 40 {
                    v += 0.3;
                }
                (v as f32, (v * 0.8) as f32)
            })
            .collect();
        make_wav_f32_stereo(music_rate, &frames)
    }

    /// Ramp music: sample value = music frame / 4e6 (44.1 kHz), so any output
    /// frame tells the music position it came from.
    fn ramp_wav(seconds: u32) -> Vec<u8> {
        let frames: Vec<(f32, f32)> = (0..44_100 * seconds)
            .map(|i| {
                let v = i as f32 / 4.0e6;
                (v, v)
            })
            .collect();
        make_wav_f32_stereo(44_100, &frames)
    }

    /// The rms of the 0.5 sine the tests play, as heard through lazer's global track volume adjustment.
    const MUSIC_RMS: f32 = 0.3535 * crate::mixer::GLOBAL_TRACK_VOLUME_ADJUST;

    /// The music position a ramp sample stands for (the ramp is scaled by lazer's global track volume adjustment).
    fn ramp_ms(v: f32) -> f64 {
        f64::from(v / crate::mixer::GLOBAL_TRACK_VOLUME_ADJUST) * 4.0e6 / 44.1
    }

    #[test]
    fn a_segment_is_decoded_from_its_own_start_and_plays_from_there() {
        let bytes = ramp_wav(20);
        let seg = AudioEngine::decode_music_segment(bytes.clone(), true, 10_000.0, 2_000.0, &|| false).expect("segment");
        assert!((seg.duration_ms() - 2_000.0).abs() < 200.0, "about 2 s decoded, got {}", seg.duration_ms());
        assert!((seg.starts_at_ms() - 10_000.0).abs() < 250.0, "starts near 10 s, got {}", seg.starts_at_ms());
        // The audio really is from there: the ramp's value at the first frame says which millisecond it is.
        let first = seg.buffer.frame(0).0;
        // (the buffer is the decoded file, before any volume)
        let first_ms = ramp_ms(first * crate::mixer::GLOBAL_TRACK_VOLUME_ADJUST);
        assert!((first_ms - seg.starts_at_ms()).abs() < 1.0, "first frame is at {first_ms} ms, said {}", seg.starts_at_ms());
        // A stop request ends the decode.
        assert!(AudioEngine::decode_music_segment(bytes.clone(), true, 0.0, 2_000.0, &|| true).is_err());
        // The whole track still loads as before.
        let (engine, _dev) = AudioEngine::new_fake(AudioConfig::default(), fake_cfg(0));
        let info = engine.load_music(bytes).expect("loads");
        assert!((info.duration_ms - 20_000.0).abs() < 1.0);
    }

    /// The player loader's play is decoded while the menu preview keeps playing on the same engine
    /// (lazer: `PlayerLoader.prepareNewPlayer` loads the player beside the filtered preview track):
    /// decoding alone must not touch what is playing; installing later takes over, paused at 0.
    #[test]
    fn a_streamed_decode_installs_later_without_disturbing_the_engine() {
        let (engine, _dev) = AudioEngine::new_fake(AudioConfig::default(), fake_cfg(0));
        engine.load_music(sine_wav(44_100, 440.0, 30)).expect("preview loads");
        engine.play();
        let music = AudioEngine::decode_music_streaming(sine_wav(44_100, 880.0, 20), true, 5_000.0).expect("streamed decode");
        assert!(music.duration_ms() > 0.0, "a length is decoded, got {}", music.duration_ms());
        // Decoding alone changed nothing: the preview is still the music on the engine, still playing.
        assert!(engine.is_playing(), "the preview keeps playing");
        let progress = engine.music_progress().expect("the preview is still installed");
        assert!((progress.duration_ms - 30_000.0).abs() < 1.0, "still the 30 s preview, got {}", progress.duration_ms);
        // Installing (the loader suspends) takes over, paused at the segment's start.
        engine.install_music(music).expect("installs");
        assert!(!engine.is_playing(), "installed paused, as load_music_streaming leaves it");
        let deadline = std::time::Instant::now() + Duration::from_secs(5);
        loop {
            let p = engine.music_progress().expect("the new track is installed");
            if p.complete {
                assert!((p.duration_ms - 20_000.0).abs() < 1.0, "the whole 20 s track, got {}", p.duration_ms);
                break;
            }
            assert!(std::time::Instant::now() < deadline, "the streamed decode finishes");
            std::thread::sleep(Duration::from_millis(20));
        }
    }

    /// Frequency of a signal from its rising zero crossings (left channel of interleaved stereo).
    fn measure_hz(buf: &[f32], sample_rate: u32) -> f64 {
        let l: Vec<f32> = buf.as_chunks::<2>().0.iter().map(|f| f[0]).collect();
        let mut crossings = Vec::new();
        for i in 1..l.len() {
            if l[i - 1] < 0.0 && l[i] >= 0.0 {
                crossings.push(i as f64 - 1.0 + f64::from(-l[i - 1] / (l[i] - l[i - 1])));
            }
        }
        let n = crossings.len();
        assert!(n > 10, "too few crossings: {n}");
        (n - 1) as f64 * f64::from(sample_rate) / (crossings[n - 1] - crossings[0])
    }

    fn pitch_case_at(music_rate: u32, rate: f64, mode: SpeedMode, expect_hz: f64) {
        let (engine, mut dev) = AudioEngine::new_fake(
            AudioConfig {
                speed_mode: mode,
                ..AudioConfig::default()
            },
            fake_cfg(15),
        );
        engine.load_music(sine_wav(music_rate, 1000.0, 20)).unwrap();
        let clock = engine.clock();
        engine.set_rate(rate);
        engine.seek(0.0);
        engine.play();
        let mut heard = Vec::new();
        for cb in 0..1000 {
            let b = dev.step();
            if cb >= 100 {
                heard.extend_from_slice(&b);
            }
        }
        let hz = measure_hz(&heard, 48_000);
        assert!(
            (hz / expect_hz - 1.0).abs() < 0.01,
            "{mode:?} music {music_rate} Hz rate {rate}: sine came out at {hz} Hz instead of {expect_hz} Hz"
        );
        let want = 10_000.0 * rate; // 10 s of real time
        assert!(
            (clock.now_ms() - want).abs() < CLOCK_BOUND_MS,
            "{mode:?} music {music_rate} Hz rate {rate}: clock {} vs {want}",
            clock.now_ms()
        );
    }

    fn pitch_case(rate: f64, mode: SpeedMode, expect_hz: f64) {
        pitch_case_at(44_100, rate, mode, expect_hz);
    }

    #[test]
    fn preserve_pitch_keeps_sine_frequency_at_0_75() {
        pitch_case(0.75, SpeedMode::PreservePitch, 1000.0);
    }

    #[test]
    fn preserve_pitch_keeps_sine_frequency_at_1_5() {
        pitch_case(1.5, SpeedMode::PreservePitch, 1000.0);
    }

    #[test]
    fn resample_mode_still_shifts_pitch() {
        pitch_case(1.5, SpeedMode::Resample, 1500.0);
    }

    #[test]
    fn resampler_unit_rate_direct_bypass_plays_the_music_frames_at_unit_time() {
        let (engine, mut dev) = AudioEngine::new_fake(
            AudioConfig {
                speed_mode: SpeedMode::Resample,
                ..AudioConfig::default()
            },
            fake_cfg(0),
        );
        let frames: Vec<(f32, f32)> = (0..48_000)
            .map(|i| {
                let v = i as f32 / 1.0e6;
                (v, -v)
            })
            .collect();
        engine.load_music(make_wav_f32_stereo(48_000, &frames)).unwrap();
        let clock = engine.clock();
        engine.seek(0.0);
        engine.play();
        let out = dev.step();
        let gain = crate::mixer::GLOBAL_TRACK_VOLUME_ADJUST;
        for (i, f) in out.as_chunks::<2>().0.iter().enumerate() {
            let want = i as f32 / 1.0e6 * gain;
            assert!((f[0] - want).abs() < 1e-7, "frame {i}: left {} vs {want}", f[0]);
            assert!((f[1] + want).abs() < 1e-7, "frame {i}: right {} vs {}", f[1], -want);
        }
        assert!(
            (clock.now_ms() - 10.0).abs() < 1e-6,
            "clock after one 10 ms callback: {}",
            clock.now_ms()
        );
    }

    #[test]
    fn pitch_shifted_mode_gives_the_pitch_at_any_speed_and_the_chosen_clock() {
        // lazer's Nightcore: pitch 1.5 at speeds 1.2 and 1.8, Daycore: pitch 0.75 at 0.6
        pitch_case(1.2, SpeedMode::pitch_shifted(1.5), 1500.0);
        pitch_case(1.8, SpeedMode::pitch_shifted(1.5), 1500.0);
        pitch_case(0.6, SpeedMode::pitch_shifted(0.75), 750.0);
    }

    #[test]
    fn pitch_shifted_half_at_total_rate_one_plays_half_pitch_at_unit_time() {
        // DT tempo 2.0 and replay user frequency 0.5 cancel to total rate 1.0, pitch 0.5.
        pitch_case(1.0, SpeedMode::pitch_shifted(0.5), 500.0);
    }

    #[test]
    fn pitch_shifted_half_at_unit_rate_equal_rates_does_not_take_the_direct_bypass() {
        // Music and device at the same rate: the unit-rate direct bypass must stay off for pitch 0.5.
        pitch_case_at(48_000, 1.0, SpeedMode::pitch_shifted(0.5), 500.0);
    }

    #[test]
    fn pitch_shifted_half_live_transitions_to_and_from_unit_rate() {
        let (engine, mut dev) = AudioEngine::new_fake(
            AudioConfig {
                speed_mode: SpeedMode::pitch_shifted(0.5),
                ..AudioConfig::default()
            },
            fake_cfg(15),
        );
        engine.load_music(sine_wav(44_100, 1000.0, 40)).unwrap();
        engine.set_rate(1.0);
        engine.seek(0.0);
        engine.play();
        fn segment(engine: &AudioEngine, dev: &mut FakeAudioDevice, what: &str, rate: f64, expect_hz: f64) {
            for _ in 0..150 {
                dev.step();
            }
            let clock = engine.clock();
            let before = clock.now_ms();
            let mut heard = Vec::new();
            for _ in 0..150 {
                heard.extend_from_slice(&dev.step());
            }
            let after = clock.now_ms();
            let hz = measure_hz(&heard, 48_000);
            assert!(
                (hz / expect_hz - 1.0).abs() < 0.01,
                "{what}: sine at {hz} Hz instead of {expect_hz} Hz"
            );
            let want = 150.0 * 10.0 * rate;
            assert!(
                (after - before - want).abs() < 3.0,
                "{what}: clock moved {} ms in 1.5 s at rate {rate}, expected {want} ms",
                after - before
            );
        }
        segment(&engine, &mut dev, "at total rate 1.0", 1.0, 500.0);
        engine.set_speed_mode(SpeedMode::PreservePitch).unwrap();
        engine.set_rate(2.0);
        assert_eq!(engine.speed_mode(), SpeedMode::PreservePitch);
        segment(&engine, &mut dev, "live switch to 2.0 and PreservePitch", 2.0, 1000.0);
        engine.set_rate(1.0);
        engine.set_speed_mode(SpeedMode::pitch_shifted(0.5)).unwrap();
        assert_eq!(engine.speed_mode(), SpeedMode::pitch_shifted(0.5));
        segment(&engine, &mut dev, "live switch back to 1.0 and pitch 0.5", 1.0, 500.0);
        engine.set_rate(2.0);
        segment(&engine, &mut dev, "live rate 2.0 at pitch 0.5", 2.0, 500.0);
        engine.set_rate(1.0);
        segment(&engine, &mut dev, "live rate back to 1.0 at pitch 0.5", 1.0, 500.0);
        engine.set_rate(0.5);
        segment(&engine, &mut dev, "live rate 0.5 at pitch 0.5", 0.5, 500.0);
        engine.set_rate(1.0);
        segment(&engine, &mut dev, "live rate back to 1.0 from 0.5 at pitch 0.5", 1.0, 500.0);
    }

    #[test]
    fn replay_rates_below_and_above_the_practice_range_advance_the_clock() {
        for (rate, callbacks, want) in [(0.05, 100u32, 50.0), (3.5, 200u32, 7000.0)] {
            let (engine, mut dev) = AudioEngine::new_fake(
                AudioConfig {
                    speed_mode: SpeedMode::Resample,
                    ..AudioConfig::default()
                },
                FakeDeviceConfig::default(),
            );
            let clock = engine.clock();
            engine.try_set_rate(rate).unwrap();
            engine.seek(0.0);
            engine.play();
            for _ in 0..callbacks {
                dev.step();
            }
            assert!(
                (clock.now_ms() - want).abs() < 1e-6,
                "rate {rate}: clock {} instead of {want}",
                clock.now_ms()
            );
        }
    }

    #[test]
    fn replay_pitch_shifted_plays_slow_pitch_and_high_total_rate() {
        assert_eq!(SpeedMode::pitch_shifted(0.05), SpeedMode::PitchShifted(50));
        // DT 1.5x with user 0.05x: total 0.075x, pitch 0.05x. (An 8 kHz tone keeps the stretched
        // result at 400 Hz, inside the WSOLA splice search's periodic range.)
        let (engine, mut dev) = AudioEngine::new_fake(
            AudioConfig {
                speed_mode: SpeedMode::pitch_shifted(0.05),
                ..AudioConfig::default()
            },
            fake_cfg(15),
        );
        engine.load_music(sine_wav(44_100, 8000.0, 20)).unwrap();
        engine.try_set_rate(0.075).unwrap();
        engine.seek(0.0);
        engine.play();
        let mut heard = Vec::new();
        for cb in 0..1000 {
            let b = dev.step();
            if cb >= 100 {
                heard.extend_from_slice(&b);
            }
        }
        let hz = measure_hz(&heard, 48_000);
        assert!(
            (hz / 400.0 - 1.0).abs() < 0.01,
            "0.075x at pitch 0.05: 8 kHz sine came out at {hz} Hz instead of 400 Hz"
        );
        let want = 10_000.0 * 0.075;
        assert!(
            (engine.clock().now_ms() - want).abs() < CLOCK_BOUND_MS,
            "0.075x: clock {} vs {want}",
            engine.clock().now_ms()
        );

        // DT 1.75x with user 2x: total 3.5x, pitch 2x -> 1000 Hz comes out at 2000 Hz.
        let (engine, mut dev) = AudioEngine::new_fake(
            AudioConfig {
                speed_mode: SpeedMode::pitch_shifted(2.0),
                ..AudioConfig::default()
            },
            fake_cfg(15),
        );
        engine.load_music(sine_wav(44_100, 1000.0, 20)).unwrap();
        engine.try_set_rate(3.5).unwrap();
        engine.seek(0.0);
        engine.play();
        let mut heard = Vec::new();
        for cb in 0..500 {
            let b = dev.step();
            if cb >= 100 {
                heard.extend_from_slice(&b);
            }
        }
        let hz = measure_hz(&heard, 48_000);
        assert!(
            (hz / 2000.0 - 1.0).abs() < 0.01,
            "3.5x at pitch 2.0: sine came out at {hz} Hz instead of 2000 Hz"
        );
        let want = 5_000.0 * 3.5;
        assert!(
            (engine.clock().now_ms() - want).abs() < CLOCK_BOUND_MS,
            "3.5x: clock {} vs {want}",
            engine.clock().now_ms()
        );
    }

    #[test]
    fn preserve_pitch_is_the_default() {
        assert_eq!(AudioConfig::default().speed_mode, SpeedMode::PreservePitch);
    }

    #[test]
    fn ten_simulated_minutes_at_rate_1_5_track_rate_times_real_time() {
        // 11.025 kHz music (also exercises 11.025 -> 48 kHz conversion), 15.2 minutes long.
        let (engine, mut dev) = AudioEngine::new_fake(AudioConfig::default(), fake_cfg(15));
        engine.load_music(rich_wav(11_025, 912)).unwrap();
        let clock = engine.clock();
        engine.set_rate(1.5);
        engine.seek(0.0);
        engine.play();
        let mut buf = vec![0.0f32; 960];
        let (mut max_err, mut prev) = (0.0f64, f64::NEG_INFINITY);
        for cb in 0..60_000u64 {
            let t0 = dev.time_ns();
            dev.pull_into(&mut buf);
            for sub in 1..=5u64 {
                let t = t0 + 2_000_000 * sub;
                dev.set_time_ns(t);
                let now = clock.now_ms();
                assert!(now >= prev, "clock went backwards at cb {cb}: {prev} -> {now}");
                prev = now;
                if cb >= 20 {
                    max_err = max_err.max((now - 1.5 * (t as f64 / 1e6)).abs());
                }
            }
        }
        eprintln!("10 min @1.5: max |clock - rate*t| = {max_err:.3} ms");
        assert!(
            max_err < CLOCK_BOUND_MS,
            "clock strayed {max_err} ms from rate * real time"
        );
        assert!((clock.now_ms() - 900_000.0).abs() < CLOCK_BOUND_MS);
    }

    #[test]
    fn resumed_callbacks_follow_the_running_clock_after_an_output_stall() {
        for rate in [1.0, 0.75, 1.5] {
            let (engine, mut dev) = AudioEngine::new_fake(AudioConfig::default(), fake_cfg(10));
            engine.load_music(ramp_wav(5)).unwrap();
            engine.set_rate(rate);
            engine.seek(0.0);
            engine.play();
            for _ in 0..40 {
                dev.step();
            }
            dev.advance_time(Duration::from_millis(500));
            let clock = engine.clock();
            // A clean seek to the already published time is the reference, including
            // the pitch-preserving stretcher's normal startup waveform.
            let (reference, mut fresh) = AudioEngine::new_fake(AudioConfig::default(), fake_cfg(10));
            reference.load_music(ramp_wav(5)).unwrap();
            reference.set_rate(rate);
            reference.seek(clock.now_ms());
            reference.play();
            for cb in 0..50 {
                let before = clock.now_ms();
                let block = dev.step();
                let expected = fresh.step();
                assert!(clock.now_ms() >= before);
                assert_eq!(block, expected, "rate {rate}, resumed block {cb}");
                if cb >= 30 {
                    let heard = ramp_ms(block[0]);
                    assert!((heard - clock.now_ms()).abs() < HEARD_BOUND_MS, "rate {rate}: heard {heard}, clock {}", clock.now_ms());
                }
            }
        }
    }

    #[test]
    fn clock_matches_the_music_really_heard_for_any_buffer_size() {
        for bf in [128u32, 441, 1056] {
            for rate in [0.75, 1.5, 2.0] {
                let delay_ms = 20u64;
                let (engine, mut dev) = AudioEngine::new_fake(
                    AudioConfig::default(),
                    FakeDeviceConfig {
                        buffer_frames: bf,
                        ..fake_cfg(delay_ms)
                    },
                );
                engine.load_music(ramp_wav(60)).unwrap();
                let clock = engine.clock();
                engine.set_rate(rate);
                engine.seek(0.0);
                engine.play();
                let mut out_l: Vec<f32> = Vec::new();
                let mut buf = vec![0.0f32; bf as usize * 2];
                let step_ns = u64::from(bf) * 1_000_000_000 / 48_000;
                let mut max = 0.0f64;
                for cb in 0..400u64 {
                    let t0 = dev.time_ns();
                    dev.pull_into(&mut buf);
                    out_l.extend(buf.as_chunks::<2>().0.iter().map(|f| f[0]));
                    for sub in 1..=5u64 {
                        let t = t0 + step_ns * sub / 5;
                        dev.set_time_ns(t);
                        // The output frame at the speakers at `t` was written `delay` earlier;
                        // its ramp value is the music position being heard.
                        let heard_ns = t as i64 - (delay_ms * 1_000_000) as i64;
                        if cb < 30 || heard_ns < 0 {
                            continue;
                        }
                        let o = (heard_ns as f64 * 48_000.0 / 1e9).floor() as usize;
                        max = max.max((clock.now_ms() - ramp_ms(out_l[o])).abs());
                    }
                }
                eprintln!("HEARD buffer {bf} rate {rate}: max |clock - heard| = {max:.3} ms");
                assert!(
                    max < HEARD_BOUND_MS,
                    "buffer {bf} rate {rate}: clock {max} ms away from the heard music"
                );
            }
        }
    }

    #[test]
    fn rate_changes_while_playing_never_move_the_clock_backwards_or_click() {
        let (engine, mut dev) = AudioEngine::new_fake(AudioConfig::default(), fake_cfg(15));
        engine.load_music(sine_wav(44_100, 440.0, 60)).unwrap();
        let clock = engine.clock();
        engine.seek(1_000.0);
        engine.play();

        let rates = [1.0, 1.5, 0.75, 2.0, 1.0, 3.0, 0.5, 1.0, 1.25, 0.25, 1.0];
        let mut buf = vec![0.0f32; 960];
        let mut prev = clock.now_ms();
        let mut prev_sample = 0.0f32;
        let mut max_jump = 0.0f32;
        let mut max_clock_jump = 0.0f64;
        for (i, &rate) in rates.iter().enumerate() {
            let before = clock.now_ms();
            engine.set_rate(rate);
            let after = clock.now_ms();
            // set_rate takes no time in the fake device: the clock must not jump.
            assert!((after - before).abs() < 1e-6, "set_rate({rate}) jumped the clock");
            for cb in 0..60u64 {
                let t0 = dev.time_ns();
                dev.pull_into(&mut buf);
                if i > 0 || cb > 5 {
                    for f in buf.as_chunks::<2>().0.iter() {
                        max_jump = max_jump.max((f[0] - prev_sample).abs());
                        prev_sample = f[0];
                    }
                } else {
                    prev_sample = buf[buf.len() - 2];
                }
                for sub in 1..=10u64 {
                    dev.set_time_ns(t0 + 1_000_000 * sub);
                    let now = clock.now_ms();
                    assert!(now >= prev, "clock went backwards at rate {rate}: {prev} -> {now}");
                    max_clock_jump = max_clock_jump.max(now - prev);
                    prev = now;
                }
            }
        }
        // A 440 Hz sine at amplitude 0.5 moves at most 0.029 per frame; a click would be far larger.
        assert!(max_jump < 0.1, "audible discontinuity: {max_jump}");
        // Fastest legal step in 1 ms of real time: 3.0 ms (plus PLL steering slack).
        assert!(max_clock_jump < 3.0 * 1.2, "clock jumped {max_clock_jump} ms in 1 ms");
    }

    #[test]
    fn preserve_pitch_seek_lands_exactly_and_plays_from_there() {
        let (engine, mut dev) = AudioEngine::new_fake(AudioConfig::default(), fake_cfg(0));
        engine.load_music(ramp_wav(60)).unwrap();
        let clock = engine.clock();
        engine.set_rate(1.5);
        engine.seek(0.0);
        engine.play();
        for _ in 0..100 {
            dev.step();
        }
        assert!(clock.now_ms() > 1_000.0);

        engine.seek(20_000.5);
        assert!((clock.now_ms() - 20_000.5).abs() < 1e-9);
        let first = dev.step();
        // No stale audio from before the seek: the first frame is the music at the seek position.
        assert!(
            (ramp_ms(first[0]) - 20_000.5).abs() < 0.1,
            "first frame after seek is from {} ms",
            ramp_ms(first[0])
        );
        assert!((clock.now_ms() - (20_000.5 + 15.0)).abs() < 2.5, "{}", clock.now_ms());

        engine.seek(100.0);
        assert!((clock.now_ms() - 100.0).abs() < 1e-9);
        dev.step();
        let heard = dev.step();
        assert!(ramp_ms(heard[0]) > 100.0 && ramp_ms(heard[0]) < 140.0);
    }

    #[test]
    fn preserve_pitch_rate_1_equals_resample_mode_sample_for_sample() {
        let run = |mode: SpeedMode| -> Vec<f32> {
            let (engine, mut dev) = AudioEngine::new_fake(
                AudioConfig {
                    speed_mode: mode,
                    ..AudioConfig::default()
                },
                fake_cfg(12),
            );
            engine.load_music(rich_wav(44_100, 10)).unwrap();
            engine.seek(500.0);
            engine.play();
            let mut all = Vec::new();
            for cb in 0..400 {
                if cb == 150 {
                    engine.seek(3_000.25);
                }
                all.extend_from_slice(&dev.step());
            }
            all
        };
        let a = run(SpeedMode::Resample);
        let b = run(SpeedMode::PreservePitch);
        assert_eq!(a.len(), b.len());
        assert!(a.iter().any(|&s| s.abs() > 0.1), "test music must be audible");
        let first_diff = a.iter().zip(&b).position(|(x, y)| x.to_bits() != y.to_bits());
        assert_eq!(first_diff, None, "outputs differ at sample {first_diff:?}");
    }

    #[test]
    fn preserve_pitch_negative_lead_in_and_past_the_end() {
        let (engine, mut dev) = AudioEngine::new_fake(AudioConfig::default(), fake_cfg(20));
        let frames = vec![(0.5f32, 0.5f32); 48_000]; // 1 s of constant 0.5
        engine.load_music(make_wav_f32_stereo(48_000, &frames)).unwrap();
        let clock = engine.clock();
        engine.set_rate(1.5);
        engine.seek(-1_000.0);
        engine.play();
        // Music time 0 is heard after 1000/1.5 = 666.7 ms; it leaves the callback 20 ms earlier.
        let mut first_nonzero = None;
        let mut last = Vec::new();
        for cb in 0..200u32 {
            last = dev.step();
            if first_nonzero.is_none() && last.iter().any(|&s| s.abs() > 1e-4) {
                first_nonzero = Some(cb);
            }
        }
        let cb = first_nonzero.expect("music never started");
        assert!((63..=65).contains(&cb), "music started in callback {cb}");
        // 2000 ms real time = 3000 ms of music; the music (1000 ms) ended long ago.
        assert!((clock.now_ms() - (-1_000.0 + 3_000.0)).abs() < CLOCK_BOUND_MS);
        assert!(last.iter().all(|&s| s == 0.0), "audio past the end must be silent");
    }

    // ---- Beats against the clock (click test) ---------------------------------

    /// Silence with a 5-sample click centred exactly on every 250 ms (44.1 kHz).
    fn click_wav(seconds: u32, period: usize) -> Vec<u8> {
        let mut frames = vec![(0.0f32, 0.0f32); 44_100 * seconds as usize];
        let mut k = 1;
        while k * period + 3 < frames.len() {
            for j in 0..5 {
                frames[k * period - 2 + j] = (0.8, 0.8);
            }
            k += 1;
        }
        make_wav_f32_stereo(44_100, &frames)
    }

    /// Per-run click statistics: signed errors (ms, clock at the click minus its true
    /// map time), clicks with no output peak, and extra peaks beyond one per click.
    struct ClickStats {
        errors: Vec<f64>,
        dropped: usize,
        doubled: usize,
    }

    impl ClickStats {
        fn mean(&self) -> f64 {
            self.errors.iter().sum::<f64>() / self.errors.len() as f64
        }
        fn spread(&self) -> f64 {
            let m = self.mean();
            (self.errors.iter().map(|e| (e - m).powi(2)).sum::<f64>() / self.errors.len() as f64)
                .sqrt()
        }
        fn worst(&self) -> f64 {
            self.errors.iter().fold(0.0f64, |a, &e| a.max(e.abs()))
        }
    }

    fn click_run(
        rate: f64,
        buffer_frames: u32,
        delay_ms: u64,
        music_secs: f64,
        period: usize,
    ) -> ClickStats {
        let pms = period as f64 / 44.1;
        let (engine, mut dev) = AudioEngine::new_fake(
            AudioConfig::default(),
            FakeDeviceConfig {
                buffer_frames,
                ..fake_cfg(delay_ms)
            },
        );
        engine.load_music(click_wav(25, period)).unwrap();
        let clock = engine.clock();
        engine.set_rate(rate);
        engine.seek(0.0);
        engine.play();

        let step_ns = u64::from(buffer_frames) * 1_000_000_000 / 48_000;
        let callbacks = (music_secs / rate * 1e9 / step_ns as f64) as u64;
        let mut buf = vec![0.0f32; buffer_frames as usize * 2];
        let mut out_l: Vec<f32> = Vec::new();
        // (time ns, clock ms) readings, 4 per callback.
        let mut table: Vec<(f64, f64)> = Vec::new();
        for _ in 0..callbacks {
            let t0 = dev.time_ns();
            dev.pull_into(&mut buf);
            out_l.extend(buf.as_chunks::<2>().0.iter().map(|f| f[0]));
            for sub in 1..=4u64 {
                let t = t0 + step_ns * sub / 4;
                dev.set_time_ns(t);
                table.push((t as f64, clock.now_ms()));
            }
        }
        let clock_at = |t_ns: f64| -> Option<f64> {
            let i = table.partition_point(|&(t, _)| t <= t_ns);
            if i == 0 || i >= table.len() {
                return None;
            }
            let (ta, ca) = table[i - 1];
            let (tb, cb) = table[i];
            Some(ca + (cb - ca) * (t_ns - ta) / (tb - ta))
        };

        // 1 ms boxcar energy, then local maxima over +/- 10 ms.
        let n = out_l.len();
        let mut pre = vec![0.0f64; n + 1];
        for i in 0..n {
            pre[i + 1] = pre[i] + f64::from(out_l[i]).powi(2);
        }
        let w = 48usize;
        let sm = |i: usize| pre[(i + w).min(n)] - pre[i];
        // Each click group: (energy centroid in output frames over +/- 15 ms, extra
        // echoes >= 20 % of the main peak's energy and >= 2 ms from it).
        let mut peaks: Vec<(f64, usize)> = Vec::new();
        let mut i = 0;
        while i + 480 < n {
            let e = sm(i);
            if e > 0.05 {
                let lo = i.saturating_sub(480);
                let hi = (i + 480).min(n - w);
                if (lo..=hi).all(|j| sm(j) <= e) {
                    let (from, to) = (i.saturating_sub(1920), (i + 1920).min(n));
                    let (mut num, mut den) = (0.0, 0.0);
                    for (j, &x) in out_l.iter().enumerate().take(to).skip(from) {
                        let v = f64::from(x).powi(2);
                        num += v * (j as f64 + 0.5);
                        den += v;
                    }
                    let mut echoes = 0;
                    for j in from..to.saturating_sub(w) {
                        let a = j.saturating_sub(96);
                        let b = (j + 96).min(n - w);
                        if sm(j) >= 0.2 * e && (a..=b).all(|q| sm(q) <= sm(j)) && j.abs_diff(i) >= 96
                        {
                            echoes += 1;
                        }
                    }
                    peaks.push((num / den, echoes));
                    i += 480;
                    continue;
                }
            }
            i += 1;
        }

        // Match peaks to true clicks (every 250 ms of map time) by the clock reading.
        let mut stats = ClickStats {
            errors: Vec::new(),
            dropped: 0,
            doubled: 0,
        };
        let mut per_click: std::collections::BTreeMap<i64, Vec<f64>> = Default::default();
        let mut extra_echoes: std::collections::BTreeMap<i64, usize> = Default::default();
        for &(pos, echoes) in &peaks {
            let t_ns = pos / 48_000.0 * 1e9 + delay_ms as f64 * 1e6;
            let Some(map_ms) = clock_at(t_ns) else { continue };
            let k = (map_ms / pms).round() as i64;
                        per_click.entry(k).or_default().push(map_ms - pms * k as f64);
            *extra_echoes.entry(k).or_default() += echoes;
        }
        // Clicks fully inside the measured window (skip the first second and the tail).
        let first = (1500.0 / pms) as i64 + 1;
        let last = ((music_secs * 1000.0 - 1000.0) / pms) as i64;
        for k in first..=last {
            match per_click.get(&k) {
                None => stats.dropped += 1,
                Some(v) => {
                    if v.len() > 1 || extra_echoes[&k] > 0 {
                        stats.doubled += 1;
                    }
                    stats.errors.push(v[0]);
                }
            }
        }
        stats
    }

    /// Beats against the clock. Music is silence with 5-sample clicks; every output
    /// click group's energy centre is turned into map time through the clock reading at
    /// the moment it reaches the speakers (output delay included) and compared with the
    /// click's true map time. The clock follows the stretcher's `straight_position`,
    /// where sharp hits are passed through exactly. Measured over 5 setups (buffers
    /// 128..1056, click periods 226-250 ms, 265 clicks per rate): mean range / spread /
    /// worst (ms), clicks lost / doubled:
    ///   0.5: -0.04..-0.03 / 0.00 / 0.04    0 / 0
    ///   0.75: -0.01 / 0.00 / 0.02          0 / 0
    ///   1.0: +0.01 / 0.00 / 0.01           0 / 0
    ///   1.25: +0.03..+0.04 / 0.01 / 0.05   0 / 0
    ///   1.5: +0.05 / 0.01 / 0.07           0 / 0
    ///   2.0: +0.10..+0.11 / 0.02 / 0.13    0 / 0
    /// Any lost or doubled click, or a click more than 0.5 ms off, fails the test.
    #[test]
    fn beats_line_up_with_the_clock() {
        let setups = [
            (480u32, 11_025usize),
            (480, 10_465),
            (441, 10_000),
            (1056, 9_871),
            (128, 10_465),
        ];
        for rate in [0.5, 0.75, 1.0, 1.25, 1.5, 2.0] {
            let (mut means, mut spread, mut worst) = (Vec::new(), 0.0f64, 0.0f64);
            let (mut dropped, mut doubled, mut total) = (0, 0, 0);
            for (bf, period) in setups {
                let st = click_run(rate, bf, 20, 15.0, period);
                means.push(st.mean());
                spread = spread.max(st.spread());
                worst = worst.max(st.worst());
                dropped += st.dropped;
                doubled += st.doubled;
                total += st.errors.len() + st.dropped;
            }
            let lo = means.iter().copied().fold(f64::INFINITY, f64::min);
            let hi = means.iter().copied().fold(f64::NEG_INFINITY, f64::max);
            eprintln!(
                "BEATS rate {rate}: mean {lo:+.2}..{hi:+.2} ms, spread {spread:.2}, worst {worst:.2},                  dropped {dropped}, doubled {doubled} of {total} clicks"
            );
            assert_eq!(dropped, 0, "rate {rate}: clicks lost");
            assert_eq!(doubled, 0, "rate {rate}: clicks doubled");
            assert!(worst < 0.5, "rate {rate}: worst click {worst} ms off");
            assert!(lo > -0.5 && hi < 0.5, "rate {rate}: mean error {lo}..{hi} ms");
            if rate == 1.0 {
                assert!(worst < 0.05, "rate 1.0 must be exact, got {worst} ms");
            }
        }
    }

    #[test]
    fn config_defaults_and_exclusive_validation() {
        let def = AudioConfig::default();
        assert!(!def.exclusive, "exclusive mode must be off by default");
        assert_eq!(def.backend, BackendPreference::Auto);

        // Requesting exclusive + a non-Auto backend must fail loudly rather than falling back.
        let bad = AudioEngine::new(AudioConfig {
            exclusive: true,
            backend: BackendPreference::Cpal,
            ..AudioConfig::default()
        });
        assert!(matches!(bad, Err(AudioError::ExclusiveMode(_))));
    }

    #[test]
    fn stats_report_output_path_period_and_stream_error_slot() {
        let (engine, mut dev) = AudioEngine::new_fake(
            AudioConfig::default(),
            FakeDeviceConfig {
                sample_rate: 48_000,
                channels: 2,
                buffer_frames: 128,
                output_delay: Duration::from_micros(2667),
            },
        );
        dev.step();
        let st = engine.stats();
        assert_eq!(st.output_path, OutputPath::Fake);
        assert_eq!(st.fallback_reason, None);
        assert_eq!(st.period_frames, 128);
        assert!((st.period_ms - (128.0 / 48.0)).abs() < 1e-6);
        assert_eq!(st.buffer_frames, 128);
        assert!(engine.stream_error().is_none());
        assert!(st.stream_error.is_none());

        // Verify StreamErrorSlot latches the first fatal error cleanly.
        let slot = StreamErrorSlot::new();
        assert!(slot.get().is_none());
        slot.set(StreamError::DeviceLost);
        slot.set(StreamError::DefaultDeviceChanged);
        assert_eq!(slot.get(), Some(StreamError::DeviceLost));
    }

    #[test]
    fn reopen_callback_between_commands_never_jumps_clock_backwards() {
        let (engine, mut dev) = AudioEngine::new_fake(AudioConfig::default(), fake_cfg(10));
        engine.load_music(ramp_wav(30)).unwrap();
        engine.seek(5_000.0);
        engine.play();
        for _ in 0..50 {
            dev.step();
        }
        let clock = engine.clock();
        let before = clock.now_ms();
        assert!(before > 5_400.0);

        dev.fail(StreamError::DeviceLost);
        let mut dev2 = engine.reopen_fake(fake_cfg(10)).unwrap();
        // Even if a callback wakes up after only the first command from `install`,
        // the clock must never jump backwards or return 0.
        let (mut one_tx, one_rx) = RingBuffer::new(16);
        let (g_tx, _g_rx) = RingBuffer::new(16);
        let first_cmd = dev2.mixer_mut().pop_one_cmd().expect("install pushed at least one cmd");
        one_tx.push(first_cmd).unwrap();
        let mut probe_mixer = engine.shared.mixer(one_rx, g_tx, 48_000, 2, &engine.cfg, false);
        let mut buf = vec![0.0f32; 480 * 2];
        probe_mixer.render(&mut buf, Duration::from_millis(10));
        let mid = clock.now_ms();
        assert!(
            mid >= before,
            "callback after first install command jumped clock backwards: {before} -> {mid}"
        );
    }

    #[test]
    fn reopen_keeps_clock_advancing_during_slow_open_and_early_callbacks() {
        let (engine, mut dev) = AudioEngine::new_fake(AudioConfig::default(), fake_cfg(10));
        engine.load_music(ramp_wav(60)).unwrap();
        engine.set_rate(1.5);
        engine.seek(5_000.0);
        engine.play();
        for _ in 0..50 {
            dev.step();
        }
        let clock = engine.clock();
        let before = clock.now_ms();
        assert!((before - 5_750.0).abs() < 3.0, "setup: {before}");

        dev.fail(StreamError::DeviceLost);
        let mut prev = before;
        let mut during_samples = Vec::new();
        // Simulate a 200 ms `open_stream` during which the new device already fires callbacks
        // before `install` pushes `Cmd::Restore`.
        let mut dev2 = engine
            .reopen_fake_with(fake_cfg(10), |new_dev| {
                for _ in 0..20 {
                    // Each step advances 10 ms and fires an early callback at epoch 0.
                    new_dev.step();
                    let t = clock.now_ms();
                    assert!(
                        t >= prev,
                        "clock went backwards during slow reopen: {prev} -> {t}"
                    );
                    prev = t;
                    during_samples.push(t);
                }
            })
            .unwrap();

        // Clock must have advanced by ~200 ms * 1.5 = 300 ms during the slow open (not frozen!).
        let after = clock.now_ms();
        assert!(after >= prev, "clock jumped backwards right after install: {prev} -> {after}");
        let expected = before + 200.0 * 1.5;
        assert!(
            (after - expected).abs() < 3.0,
            "clock froze or drifted during 200 ms slow reopen: expected ~{expected}, got {after}"
        );
        // Subsequent callbacks after install must stay monotonic and advance cleanly.
        for _ in 0..20 {
            dev2.step();
            let t = clock.now_ms();
            assert!(t >= prev, "clock went backwards after reopen: {prev} -> {t}");
            prev = t;
        }
        assert!((prev - (expected + 200.0 * 1.5)).abs() < 3.0);
    }

    #[test]
    fn full_command_queue_does_not_desync_control_state_from_mixer() {
        let (engine, mut dev) = AudioEngine::new_fake(AudioConfig::default(), fake_cfg(0));
        let wav = make_wav_f32_stereo(48_000, &[(0.5, 0.5); 48_000]);
        engine.load_music(wav.clone()).unwrap();
        engine.seek(1_000.0);
        engine.play();
        for _ in 0..10 {
            dev.step();
        }
        let clock = engine.clock();
        let pos_before = clock.now_ms();
        assert!((pos_before - 1_100.0).abs() < 1.0);
        assert!(engine.is_playing());
        assert_eq!(engine.dropped_commands(), 0);

        // Fill the 1024-slot command queue without stepping the device.
        for _ in 0..CMD_QUEUE_CAPACITY {
            engine.try_set_rate(1.0).unwrap();
        }

        // Now every transport / load call sees a full queue and must NOT mutate control state.
        let load_res = engine.load_music(wav);
        assert!(matches!(load_res, Err(AudioError::CommandQueueFull)));
        assert!(
            engine.is_playing(),
            "failed load_music must not flip is_playing() to false"
        );
        assert!(
            (clock.now_ms() - pos_before).abs() < 1e-6,
            "failed load_music must not reset clock: expected {pos_before}, got {}",
            clock.now_ms()
        );

        assert!(matches!(engine.try_pause(), Err(AudioError::CommandQueueFull)));
        engine.pause();
        assert!(engine.is_playing(), "pause on full queue must not flip is_playing()");

        assert!(matches!(engine.try_seek(99_000.0), Err(AudioError::CommandQueueFull)));
        engine.seek(99_000.0);
        assert!(
            (clock.now_ms() - pos_before).abs() < 1e-6,
            "seek on full queue must not move clock: got {}",
            clock.now_ms()
        );

        assert!(matches!(engine.try_set_rate(2.0), Err(AudioError::CommandQueueFull)));
        engine.set_rate(2.0);
        dev.advance_time(Duration::from_millis(100));
        // Rate must still be 1.0 (+100 ms), NOT 2.0 (+200 ms).
        assert!(
            (clock.now_ms() - (pos_before + 100.0)).abs() < 1.0,
            "set_rate on full queue mutated rate: got {}",
            clock.now_ms()
        );
        assert!(engine.dropped_commands() >= 7);

        // Drain the queue and verify mixer & control epochs are still in sync.
        dev.step();
        let ctrl_epoch = engine.shared.clock.ctrl_slot.read().epoch;
        let audio_epoch = engine.shared.clock.audio_slot.read().epoch;
        assert_eq!(
            ctrl_epoch, audio_epoch,
            "control and audio epochs diverged after full queue: {ctrl_epoch} vs {audio_epoch}"
        );

        // Also check `play` / `try_play` when paused and the queue is full.
        engine.pause();
        dev.step();
        assert!(!engine.is_playing());
        for _ in 0..CMD_QUEUE_CAPACITY {
            engine.try_set_rate(1.0).unwrap();
        }
        assert!(matches!(engine.try_play(), Err(AudioError::CommandQueueFull)));
        engine.play();
        assert!(!engine.is_playing(), "play on full queue must not flip is_playing()");
    }

    fn fake_open_with_devices(
        cfg: &AudioConfig,
        sh: &Shared,
        present: &[(&str, &str)],
        fail_id: Option<&str>,
    ) -> Result<(FakeAudioDevice, Streams), AudioError> {
        let (_time, time_ns) = TimeSource::fake();
        let dev_cfg = fake_cfg(0);
        if let Some(id) = cfg.device_id.as_deref() {
            if fail_id == Some(id) {
                return Err(AudioError::Device(format!("device failed to open: {id}")));
            }
            if let Some((_, name)) = present.iter().find(|(dev_id, _)| *dev_id == id) {
                let (dev, mut info, cmd_tx, garbage_rx) =
                    AudioEngine::fake_stream(cfg, sh, &time_ns, &dev_cfg);
                info.device_name = (*name).to_string();
                return Ok((dev, (OutputBackend::Fake, info, cmd_tx, garbage_rx)));
            }
        }
        let (dev, mut info, cmd_tx, garbage_rx) =
            AudioEngine::fake_stream(cfg, sh, &time_ns, &dev_cfg);
        info.device_name = "Default".to_string();
        Ok((dev, (OutputBackend::Fake, info, cmd_tx, garbage_rx)))
    }

    #[test]
    fn saved_device_present_opens_it_and_plays_audio() {
        let dev_slot = Arc::new(Mutex::new(None));
        let dev_slot2 = Arc::clone(&dev_slot);
        let engine = AudioEngine::new_with(
            AudioConfig { device_id: Some("dev-a".into()), ..AudioConfig::default() },
            |cfg, sh| {
                let (dev, streams) = fake_open_with_devices(cfg, sh, &[("dev-a", "Headset A")], None)?;
                *dev_slot2.lock().unwrap() = Some(dev);
                Ok(streams)
            },
        )
        .expect("saved device opens");
        assert_eq!(engine.stats().device_name, "Headset A");
        let mut dev = dev_slot.lock().unwrap().take().unwrap();
        engine.load_music(sine_wav(48_000, 440.0, 1)).unwrap();
        engine.play();
        let frames = dev.step();
        assert!(frames.iter().any(|&s| s.abs() > 1e-4));
    }

    #[test]
    fn saved_device_missing_opens_default() {
        let engine = AudioEngine::new_with(
            AudioConfig { device_id: Some("missing-id".into()), ..AudioConfig::default() },
            |cfg, sh| fake_open_with_devices(cfg, sh, &[("dev-a", "Headset A")], None).map(|(_, s)| s),
        )
        .expect("missing device falls back to default");
        assert_eq!(engine.stats().device_name, "Default");
    }

    #[test]
    fn saved_device_fails_to_open_falls_back_to_default_with_audio() {
        let dev_slot = Arc::new(Mutex::new(None));
        let dev_slot2 = Arc::clone(&dev_slot);
        let seen_ids = Arc::new(Mutex::new(Vec::new()));
        let seen_ids2 = Arc::clone(&seen_ids);
        let engine = AudioEngine::new_with(
            AudioConfig { device_id: Some("broken-id".into()), ..AudioConfig::default() },
            |cfg, sh| {
                seen_ids2.lock().unwrap().push(cfg.device_id.clone());
                let (dev, streams) = fake_open_with_devices(
                    cfg,
                    sh,
                    &[("broken-id", "Broken Headset")],
                    Some("broken-id"),
                )?;
                *dev_slot2.lock().unwrap() = Some(dev);
                Ok(streams)
            },
        )
        .expect("failing saved device falls back to default");
        assert_eq!(*seen_ids.lock().unwrap(), vec![Some("broken-id".into()), None]);
        assert_eq!(engine.stats().device_name, "Default");
        let mut dev = dev_slot.lock().unwrap().take().unwrap();
        engine.load_music(sine_wav(48_000, 440.0, 1)).unwrap();
        engine.play();
        let frames = dev.step();
        assert!(frames.iter().any(|&s| s.abs() > 1e-4));
    }

    #[test]
    fn no_saved_device_uses_identical_default_config() {
        let def = AudioConfig::default();
        assert!(def.device_id.is_none());
        let seen = Arc::new(Mutex::new(Vec::new()));
        let seen2 = Arc::clone(&seen);
        let engine = AudioEngine::new_with(def, |cfg, sh| {
            seen2.lock().unwrap().push((cfg.device_id.clone(), cfg.exclusive, cfg.raw_mode, cfg.backend));
            fake_open_with_devices(cfg, sh, &[("dev-a", "Headset A")], None).map(|(_, s)| s)
        })
        .expect("default opens");
        assert_eq!(
            *seen.lock().unwrap(),
            vec![(None, false, true, BackendPreference::Auto)]
        );
        assert_eq!(engine.stats().device_name, "Default");
    }

    // === speed-change measurements (practice speed keys, 200 changes) ===

    /// Deterministic PRNG (xorshift32) so the measurement is repeatable.
    struct XorShift(u32);
    impl XorShift {
        fn next(&mut self) -> u32 {
            let mut x = self.0;
            x ^= x << 13;
            x ^= x >> 17;
            x ^= x << 5;
            self.0 = x;
            x
        }
        fn below(&mut self, n: u32) -> u32 {
            self.next() % n
        }
    }

    struct Seg {
        rate: f64,
        callbacks: u32,
        pause_first: bool,
    }

    /// 200 seeded rate changes (0.50..=2.00 in 0.05 steps): some paused (rate
    /// change while paused, then resume), some back-to-back (0 or 1 callbacks
    /// between commands), the rest playing 5..=29 callbacks (50..290 ms).
    fn speed_plan(seed: u32) -> Vec<Seg> {
        let mut rng = XorShift(seed);
        let mut segs = Vec::with_capacity(200);
        for i in 0..200 {
            let rate = 0.50 + 0.05 * f64::from(rng.below(31));
            if i % 17 == 8 {
                segs.push(Seg { rate, callbacks: 10, pause_first: true });
            } else if i % 17 == 15 {
                segs.push(Seg { rate, callbacks: rng.below(2), pause_first: false });
            } else {
                segs.push(Seg { rate, callbacks: 5 + rng.below(25), pause_first: false });
            }
        }
        segs
    }

    // Measurement record: some fields are printed only (in the MEASURE line).
    #[allow(dead_code)]
    struct Measure {
        worst_click: f32,
        worst_click_at: String,
        clicks_over: usize,
        worst_overall: f32,
        longest_silence: usize,
        silence_gaps_10ms: usize,
        final_drift: f64,
        worst_settled_drift: f64,
        worst_heard_drift: f64,
        resume_step_max: f32,
        pitch_err_max: f64,
    }

    /// Measurement state for one 200-change run on the fake device.
    /// Ground truth: cumulative music ms = integral of rate over real time of
    /// playing callbacks. That integral is the audible trajectory: a segment's
    /// written stream starts latency ahead, so what is at the speakers at fake
    /// time t is the integral at t.
    struct Meter {
        cum: f64,
        truth: Vec<(u64, f64)>,
        probes: Vec<(u64, f64)>,
        prev: (f32, f32),
        started: bool,
        worst_overall: f32,
        cur_click: f32,
        silence: usize,
        gaps: usize,
        longest: usize,
        heard_l: Vec<f32>,
        sine: Vec<f32>,
    }

    impl Meter {
        fn new() -> Self {
            Self {
                cum: 1000.0,
                truth: Vec::new(),
                probes: Vec::new(),
                prev: (0.0, 0.0),
                started: false,
                worst_overall: 0.0,
                cur_click: 0.0,
                silence: 0,
                gaps: 0,
                longest: 0,
                heard_l: Vec::new(),
                sine: Vec::new(),
            }
        }

        fn reset_counters(&mut self) {
            self.worst_overall = 0.0;
            self.silence = 0;
            self.gaps = 0;
            self.longest = 0;
            self.sine.clear();
        }

        fn scan(&mut self, buf: &[f32], count_click: bool, is_sine: bool, count_silence: bool) {
            for f in buf.as_chunks::<2>().0.iter() {
                if self.started {
                    let st = (f[0] - self.prev.0).abs().max((f[1] - self.prev.1).abs());
                    self.worst_overall = self.worst_overall.max(st);
                    if count_click {
                        self.cur_click = self.cur_click.max(st);
                    }
                    if count_silence {
                        if f[0].abs() < 1e-6 && f[1].abs() < 1e-6 {
                            self.silence += 1;
                            if self.silence == 480 {
                                self.gaps += 1;
                            }
                            self.longest = self.longest.max(self.silence);
                        } else {
                            self.silence = 0;
                        }
                    }
                }
                self.started = true;
                self.prev = (f[0], f[1]);
                if is_sine {
                    self.sine.push(f[0]);
                }
            }
        }

        /// `n` playing callbacks at `rate`; the first two count toward the click
        /// window when `click_window`.
        #[allow(clippy::too_many_arguments)] // test meter: one call site shape per segment kind
        fn play(&mut self, dev: &mut FakeAudioDevice, buf: &mut [f32], clock: &Clock, n: u32, rate: f64, click_window: bool, is_ramp: bool, is_sine: bool) {
            for cb in 0..n {
                dev.step_into(buf);
                self.cum += rate * 10.0;
                let t = dev.time_ns();
                self.truth.push((t, self.cum));
                self.probes.push((t, clock.now_ms()));
                if is_ramp {
                    self.heard_l.extend(buf.as_chunks::<2>().0.iter().map(|f| f[0]));
                }
                self.scan(buf, click_window && cb < 2, is_sine, true);
            }
        }

        /// Callbacks while paused: time passes, no music, not counted.
        fn paused(&mut self, dev: &mut FakeAudioDevice, buf: &mut [f32], n: u32) {
            for _ in 0..n {
                dev.step_into(buf);
                for f in buf.as_chunks::<2>().0.iter() {
                    self.started = true;
                    self.prev = (f[0], f[1]);
                }
            }
        }

        fn truth_at(&self, t_ns: u64) -> f64 {
            if self.truth.is_empty() {
                return 1000.0;
            }
            if t_ns <= self.truth[0].0 {
                return self.truth[0].1;
            }
            for w in self.truth.windows(2) {
                if t_ns <= w[1].0 {
                    let (t0, c0) = w[0];
                    let (t1, c1) = w[1];
                    if t1 == t0 {
                        return c1;
                    }
                    return c0 + (c1 - c0) * (t_ns - t0) as f64 / (t1 - t0) as f64;
                }
            }
            self.truth.last().unwrap().1
        }

        /// clock - audible ground truth at the last probe. The truth integral is
        /// the audible trajectory itself (the restart math already writes the
        /// stream latency ahead), so no delay shift applies.
        fn last_drift(&self) -> f64 {
            let (t, clk) = *self.probes.last().unwrap();
            clk - self.truth_at(t)
        }
    }

    /// Runs one 200-change plan and measures clicks, gaps, drift and pitch.
    /// Asserts nothing (measurement); regression tests assert on these numbers.
    fn measure_speed_run(name: &str, mode: SpeedMode, music: Vec<u8>, is_ramp: bool, is_sine: bool, delay_ms: u64) -> Measure {
        let plan = speed_plan(0x5eed_1234);
        let (engine, mut dev) = AudioEngine::new_fake(
            AudioConfig { speed_mode: mode, ..AudioConfig::default() },
            fake_cfg(delay_ms),
        );
        engine.load_music(music).unwrap();
        let clock = engine.clock();
        engine.seek(1000.0);
        engine.play();
        let mut buf = vec![0.0f32; 960];
        let mut m = Meter::new();
        // Warm-up 300 ms at 1.0, not measured.
        m.play(&mut dev, &mut buf, &clock, 30, 1.0, false, is_ramp, is_sine);
        m.reset_counters();

        let mut clicks: Vec<(usize, f32)> = Vec::new();
        let mut resume_step_max = 0.0f32;
        let mut pitch_err_max = 0.0f64;
        let mut worst_settled = 0.0f64;
        let mut worst_heard_drift = 0.0f64;

        for (i, seg) in plan.iter().enumerate() {
            if seg.pause_first {
                engine.pause();
                m.paused(&mut dev, &mut buf, 3);
                engine.set_rate(seg.rate);
                m.paused(&mut dev, &mut buf, 2);
                let before = m.prev;
                engine.play();
                // First music frame after the silence: the resume step.
                dev.step_into(&mut buf);
                m.cum += seg.rate * 10.0;
                let t = dev.time_ns();
                m.truth.push((t, m.cum));
                m.probes.push((t, clock.now_ms()));
                if is_ramp {
                    m.heard_l.extend(buf.as_chunks::<2>().0.iter().map(|f| f[0]));
                }
                if let Some(f) = buf.as_chunks::<2>().0.first() {
                    let s = (f[0] - before.0).abs().max((f[1] - before.1).abs());
                    resume_step_max = resume_step_max.max(s);
                }
                m.scan(&buf, false, is_sine, true);
                m.play(&mut dev, &mut buf, &clock, seg.callbacks - 1, seg.rate, false, is_ramp, is_sine);
                m.sine.clear();
            } else {
                m.cur_click = 0.0;
                engine.set_rate(seg.rate);
                m.play(&mut dev, &mut buf, &clock, seg.callbacks, seg.rate, true, is_ramp, is_sine);
                clicks.push((i, m.cur_click));
                if is_sine && seg.callbacks >= 15 {
                    let tail_start = m.sine.len().saturating_sub(4800);
                    let tail = &m.sine[tail_start..];
                    if tail.len() >= 4800 {
                        let hz = measure_hz(&tail.iter().flat_map(|&v| [v, v]).collect::<Vec<_>>(), 48_000);
                        let expect = match mode {
                            SpeedMode::PreservePitch => 440.0,
                            SpeedMode::Resample => 440.0 * seg.rate,
                            SpeedMode::PitchShiftedMicros(p) => 440.0 * f64::from(p) / 1_000_000.0,
                            SpeedMode::PitchShifted(p) => 440.0 * f64::from(p) / 1000.0,
                        };
                        if expect > 0.0 {
                            pitch_err_max = pitch_err_max.max((hz / expect - 1.0).abs());
                        }
                    }
                }
                m.sine.clear();
            }
            if !m.probes.is_empty() {
                worst_settled = worst_settled.max(m.last_drift().abs());
                if is_ramp && m.heard_l.len() > 720 {
                    // The frame at the speakers now was written one output delay
                    // (delay_ms * 48 frames) ago; its ramp value is the heard
                    // music position. This is the drift the player experiences:
                    // notes (judged on the clock) vs the music actually heard.
                    let heard_ms = ramp_ms(m.heard_l[m.heard_l.len() - (delay_ms as usize * 48)]);
                    let clk = m.probes.last().unwrap().1;
                    worst_heard_drift = worst_heard_drift.max((clk - heard_ms).abs());
                }
            }
        }
        let final_rate = plan.last().unwrap().rate;
        m.play(&mut dev, &mut buf, &clock, 30, final_rate, false, is_ramp, is_sine);
        let final_drift = m.last_drift();
        let (t_end, clk) = *m.probes.last().unwrap();
        let mut ramp_final = f64::NAN;
        if is_ramp && m.heard_l.len() > 720 {
            ramp_final = ramp_ms(m.heard_l[m.heard_l.len() - (delay_ms as usize * 48)]);
            worst_heard_drift = worst_heard_drift.max((clk - ramp_final).abs());
        }
        let _ = t_end;
        let worst_click = clicks.iter().map(|c| c.1).fold(0.0f32, f32::max);
        let worst_at = clicks
            .iter()
            .max_by(|a, b| a.1.partial_cmp(&b.1).unwrap())
            .map(|c| format!("change {} ({:.2}x)", c.0, plan[c.0].rate))
            .unwrap_or_default();
        let over = clicks.iter().filter(|c| c.1 > 0.1).count();
        eprintln!(
            "MEASURE {name}: clicks>0.1={over}/{} worst_click={worst_click:.4} ({worst_at}) worst_overall={:.4} \
             longest_silence={} gaps10ms={} final_drift={final_drift:+.3}ms worst_settled_drift={worst_settled:.3}ms \
             ramp_truth_final={ramp_final:.1} clock_final={clk:.1} worst_heard_drift={worst_heard_drift:.3}ms resume_step={resume_step_max:.4} pitch_err={pitch_err_max:.4}",
            clicks.len(),
            m.worst_overall,
            m.longest,
            m.gaps,
        );
        Measure {
            worst_click,
            worst_click_at: worst_at,
            clicks_over: over,
            worst_overall: m.worst_overall,
            longest_silence: m.longest,
            silence_gaps_10ms: m.gaps,
            final_drift,
            worst_settled_drift: worst_settled,
            worst_heard_drift,
            resume_step_max,
            pitch_err_max,
        }
    }

    /// 200 seeded practice-speed changes (0.5x-2.0x, incl. while paused and
    /// back-to-back): no clicks, no gaps, pitch stable, and the clock tracks
    /// the music actually heard to well under 1 ms at every segment end.
    ///
    /// Click threshold: the 440 Hz sine (amplitude 0.5, through the 0.8 track
    /// gain = 0.4) moves at most 0.0230 per sample at 1x and 0.0460 at 2x in
    /// resample mode (pitch follows speed). A single-sample step above 0.1
    /// (-20 dBFS, >2x the fastest natural slope) is an audible click; the
    /// stretcher's splices and a continuous written stream stay at the natural
    /// slope. The ramp's natural step is ~1e-5, so 0.01 is already huge there.
    /// Drift is clock vs heard music (the ramp frame at the speakers), which is
    /// what judging compares notes against; the offset vs the pure rate
    /// integral is the bounded, telescoping buffer-drain term and is printed
    /// but not asserted.
    #[test]
    fn speed_changes_200_no_clicks_no_gaps_no_drift() {
        let runs = [
            measure_speed_run("preserve sine440@44.1k", SpeedMode::PreservePitch, sine_wav(44_100, 440.0, 60), false, true, 15),
            measure_speed_run("preserve ramp44", SpeedMode::PreservePitch, ramp_wav(60), true, false, 15),
            measure_speed_run("resample sine440@44.1k", SpeedMode::Resample, sine_wav(44_100, 440.0, 60), false, true, 15),
            measure_speed_run("resample ramp44", SpeedMode::Resample, ramp_wav(60), true, false, 15),
        ];
        for (idx, m) in runs.iter().enumerate() {
            assert_eq!(m.silence_gaps_10ms, 0, "run {idx}: silence gap while playing");
            assert!(m.longest_silence <= 1, "run {idx}: silent run of {} frames", m.longest_silence);
        }
        // Sine runs (click + pitch): indices 0 and 2.
        for &idx in &[0usize, 2] {
            let m = &runs[idx];
            assert!(m.worst_click < 0.1, "run {idx}: click step {} at {}", m.worst_click, m.worst_click_at);
            assert!(m.pitch_err_max < 0.005, "run {idx}: pitch drifted {:.4}", m.pitch_err_max);
        }
        // Ramp runs (click on the near-silent slope + clock-vs-heard drift).
        for &idx in &[1usize, 3] {
            let m = &runs[idx];
            assert!(m.worst_click < 0.01, "run {idx}: click step {} at {}", m.worst_click, m.worst_click_at);
            assert!(
                m.worst_heard_drift < 1.0,
                "run {idx}: clock drifted {:.3} ms from the heard music after 200 changes",
                m.worst_heard_drift
            );
        }
    }
