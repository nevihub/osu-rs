    use super::*;


    /// Simulates the engine: one tick per period takes `period` frames from the queue (an underrun when it holds
    /// fewer), then the loop wakes `late` frames' time after the tick and writes what `SharedFill` asks.
    fn simulate(fill: &mut SharedFill, period: u32, ticks: u32, late: impl Fn(u32) -> u32) -> (u32, u32) {
        let mut queued = fill.target();
        let (mut underruns, mut min_wake_padding) = (0u32, u32::MAX);
        for tick in 0..ticks {
            // The engine's tick.
            if queued < period {
                underruns += 1;
                queued = 0;
            } else {
                queued -= period;
            }
            // Wake-ups later than a period miss the next tick(s) before writing.
            let mut missed = late(tick) / period;
            while missed > 0 {
                if queued < period {
                    underruns += 1;
                    queued = 0;
                } else {
                    queued -= period;
                }
                missed -= 1;
            }
            min_wake_padding = min_wake_padding.min(queued);
            let (frames, _) = fill.on_wake(queued);
            queued += frames;
        }
        (underruns, min_wake_padding)
    }

    #[test]
    fn shared_fill_steady_state_queues_one_period_plus_margin() {
        let mut f = SharedFill::new(128, 280);
        assert_eq!((f.margin(), f.target()), (32, 160));
        let (underruns, min_pad) = simulate(&mut f, 128, 5000, |_| 0);
        assert_eq!(underruns, 0);
        assert_eq!(min_pad, 32, "steady state leaves exactly the margin queued at a wake-up");
        assert_eq!(f.margin(), 32, "no growth without a late wake-up");
        // Every steady write is one period.
        let mut g = SharedFill::new(128, 280);
        for _ in 0..20 {
            g.on_wake(32);
        }
        assert_eq!(g.on_wake(32), (128, false));
    }

    #[test]
    fn shared_fill_queues_less_than_the_old_full_buffer() {
        // Old behaviour: wake-up finds buffer - period queued, 152 frames. New: 32.
        let f = SharedFill::new(128, 280);
        assert!(f.target() - 128 < 280 - 128);
    }

    #[test]
    fn shared_fill_ignores_the_warm_up_wakeups() {
        let mut f = SharedFill::new(128, 280);
        for _ in 0..FILL_WARMUP_WAKEUPS {
            let (_, grew) = f.on_wake(0);
            assert!(!grew);
        }
        assert_eq!(f.margin(), 32);
        let (frames, grew) = f.on_wake(0);
        assert!(grew, "an empty buffer after warm-up is a missed period");
        assert_eq!(f.margin(), 152, "back to the old full buffer");
        assert_eq!(frames, 280, "refills the whole buffer");
    }

    #[test]
    fn shared_fill_grows_after_a_late_wakeup_and_never_past_the_buffer() {
        let mut f = SharedFill::new(128, 280);
        // A wake-up 1.5 periods late, now and then.
        let (underruns, _) = simulate(&mut f, 128, 2000, |t| if t % 50 == 49 { 192 } else { 0 });
        assert_eq!(underruns, 1, "only the first late wake-up cannot be predicted; the full buffer rides out the rest");
        assert!(f.margin() > 32, "margin did not grow");
        assert!(f.margin() <= 280 - 128);
        assert!(f.target() <= 280);
        // Grown to the whole buffer, nothing can be written past it.
        for _ in 0..50 {
            let (frames, _) = f.on_wake(0);
            assert!(frames <= 280);
        }
        let (frames, grew) = f.on_wake(10);
        assert!(!grew);
        assert_eq!(f.target(), 280);
        assert!(frames <= 270);
    }

    #[test]
    fn shared_fill_margin_decays_back_to_the_floor_after_a_late_wakeup_and_stable_wakes() {
        let mut f = SharedFill::new(128, 280);
        assert_eq!(f.margin(), 32, "starts at the floor");
        // One wake-up 1.5 periods late: the margin jumps to the full buffer at once.
        let (underruns, _) = simulate(&mut f, 128, 100, |t| if t == 49 { 192 } else { 0 });
        assert_eq!(underruns, 1, "only the first late wake-up cannot be predicted");
        assert_eq!(f.margin(), 152, "a late wake-up grows the margin instantly");
        // Stable wake-ups from here: the margin halves every 512 clean wakes back to the floor,
        // with no underrun on the way down.
        let (underruns, _) = simulate(&mut f, 128, 20_000, |_| 0);
        assert_eq!(underruns, 0, "stable wake-ups never underrun while the margin decays");
        assert_eq!(f.margin(), 32, "the margin decays back to the quarter-period floor");
        // A fresh late wake-up still grows it instantly from the floor.
        let (_, grew) = f.on_wake(0);
        assert!(grew, "growth stays instant after a decay");
        assert_eq!(f.margin(), 152);
    }

    #[test]
    fn shared_fill_with_a_full_margin_acts_like_the_old_loop() {
        // 128-frame period in a 280-frame buffer: margin 152 fills the buffer.
        let f = SharedFill::full(128, 280);
        assert_eq!(f.target(), 280);
        // Buffer no bigger than a period: no room for a margin, so it fills the buffer.
        let mut g = SharedFill::new(480, 480);
        assert_eq!(g.target(), 480);
        assert_eq!(g.on_wake(0), (480, false));
        assert_eq!(g.on_wake(100), (380, false));
    }

    /// On the real default output device (muted: no music, no sounds): what the shared-mode loop queues and the
    /// output delay the clock uses, with the old full-buffer fill and with the new one. Run with
    /// `cargo test -p osu-audio --lib fill_on_real_device -- --ignored --nocapture`.
    #[test]
    #[ignore = "opens the real audio device (silent)"]
    fn fill_on_real_device() {
        use crate::{AudioConfig, AudioEngine};
        // Last two rounds: every core spins, to see whether late wake-ups make the margin grow.
        let stop = Arc::new(std::sync::atomic::AtomicBool::new(false));
        let mut spinners = Vec::new();
        for (round, full) in [true, false, true, false, true, false].into_iter().enumerate() {
            if round == 4 {
                for _ in 0..thread::available_parallelism().map_or(8, |n| n.get()) {
                    let stop = Arc::clone(&stop);
                    spinners.push(thread::spawn(move || {
                        let mut x = 1u64;
                        while !stop.load(Ordering::Relaxed) {
                            x = std::hint::black_box(x.wrapping_mul(6364136223846793005).wrapping_add(1));
                        }
                    }));
                }
            }
            TEST_FULL_FILL.store(full, Ordering::Relaxed);
            let engine = match AudioEngine::new(AudioConfig::default()) {
                Ok(e) => e,
                Err(e) => {
                    println!("no audio device: {e}");
                    return;
                }
            };
            engine.set_volumes(0.0, 0.0, 0.0);
            engine.play();
            std::thread::sleep(std::time::Duration::from_millis(4000));
            let st = engine.stats();
            let rate = f64::from(st.sample_rate);
            println!(
                "{} fill: path {:?}, period {} / buffer {} frames; wake-ups {}, queued at wake-up min {} max {} frames ({:.2}..{:.2} ms), margin grows {}, margin {}; output_delay_ms {:.3}, max callback gap {:.3} ms, stream_error {:?}",
                match (full, round >= 4) {
                    (true, false) => "old full-buffer",
                    (false, false) => "new",
                    (true, true) => "old full-buffer (all cores busy)",
                    (false, true) => "new (all cores busy)",
                },
                st.output_path,
                st.period_frames,
                st.buffer_frames,
                FILL_DIAG.wakeups.load(Ordering::Relaxed),
                FILL_DIAG.min_padding.load(Ordering::Relaxed),
                FILL_DIAG.max_padding.load(Ordering::Relaxed),
                f64::from(FILL_DIAG.min_padding.load(Ordering::Relaxed)) / rate * 1000.0,
                f64::from(FILL_DIAG.max_padding.load(Ordering::Relaxed)) / rate * 1000.0,
                FILL_DIAG.margin_grows.load(Ordering::Relaxed),
                FILL_DIAG.margin.load(Ordering::Relaxed),
                st.output_delay_ms,
                st.max_callback_gap_ms,
                st.stream_error,
            );
            drop(engine);
        }
        stop.store(true, Ordering::Relaxed);
        for t in spinners {
            let _ = t.join();
        }
        TEST_FULL_FILL.store(false, Ordering::Relaxed);
    }

    /// Records the system's own output mix (WASAPI loopback) while a silent engine runs, and prints its level and how
    /// periodic it is at one device period (a buzz at the period shows as a correlation near 1). Run with
    /// `cargo test -p osu-audio --lib loopback_while_silent -- --ignored --nocapture`.
    #[test]
    #[ignore = "opens the real audio device (silent) and records the output mix"]
    fn loopback_while_silent() {
        use crate::{AudioConfig, AudioEngine, BackendPreference};
        use windows::Win32::Media::Audio::{AUDCLNT_SHAREMODE_SHARED, AUDCLNT_STREAMFLAGS_LOOPBACK, IAudioCaptureClient};
        fn capture(ms: u64) -> (Vec<f32>, u16, u32) {
            let _com = ComGuard::init_mta().expect("COM init");
            // SAFETY: test-only COM calls on the default render endpoint, all pointers from the API itself.
            unsafe {
                let en: IMMDeviceEnumerator = CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL).expect("enum");
                let dev = en.GetDefaultAudioEndpoint(eRender, eConsole).expect("device");
                let client: IAudioClient = dev.Activate(CLSCTX_ALL, None).expect("client");
                let mix = client.GetMixFormat().expect("mix");
                let _g = CoTaskMemPtr(mix);
                let (fmt, sfmt) = parse_wave_format(mix).expect("parse");
                assert_eq!(sfmt, WasapiSampleFormat::F32, "mix format {}", fmt.describe());
                let ch = fmt.channels();
                client.Initialize(AUDCLNT_SHAREMODE_SHARED, AUDCLNT_STREAMFLAGS_LOOPBACK, 10_000_000, 0, mix, None).expect("init");
                let cap: IAudioCaptureClient = client.GetService().expect("capture");
                client.Start().expect("start");
                let mut out = Vec::new();
                let end = std::time::Instant::now() + Duration::from_millis(ms);
                while std::time::Instant::now() < end {
                    thread::sleep(Duration::from_millis(5));
                    while cap.GetNextPacketSize().unwrap_or(0) > 0 {
                        let mut data = ptr::null_mut();
                        let mut frames = 0u32;
                        let mut flags = 0u32;
                        cap.GetBuffer(&mut data, &mut frames, &mut flags, None, None).expect("get");
                        let n = frames as usize * usize::from(ch);
                        if flags & AUDCLNT_BUFFERFLAGS_SILENT.0 as u32 != 0 {
                            out.extend(std::iter::repeat_n(0.0, n));
                        } else {
                            out.extend_from_slice(slice::from_raw_parts(data.cast::<f32>(), n));
                        }
                        cap.ReleaseBuffer(frames).expect("release");
                    }
                }
                let _ = client.Stop();
                (out, ch, fmt.sample_rate())
            }
        }
        fn report(label: &str, (buf, ch, rate): (Vec<f32>, u16, u32), period: usize) {
            let l: Vec<f32> = buf.chunks_exact(usize::from(ch)).map(|f| f[0]).skip(rate as usize / 2).collect();
            let rms = (l.iter().map(|x| f64::from(*x).powi(2)).sum::<f64>() / l.len().max(1) as f64).sqrt();
            let peak = l.iter().fold(0.0f32, |m, x| m.max(x.abs()));
            let corr = |lag: usize| {
                let (mut xy, mut xx, mut yy) = (0.0f64, 0.0f64, 0.0f64);
                for i in lag..l.len() {
                    let (a, b) = (f64::from(l[i]), f64::from(l[i - lag]));
                    xy += a * b;
                    xx += a * a;
                    yy += b * b;
                }
                if xx * yy > 0.0 { xy / (xx * yy).sqrt() } else { 0.0 }
            };
            println!(
                "{label}: {} frames at {rate} Hz, rms {:.1} dBFS, peak {peak:.4}, corr at lag {period} = {:.3}, lag {} = {:.3}, lag 192 = {:.3}",
                l.len(),
                20.0 * rms.max(1e-12).log10(),
                corr(period),
                period * 3 / 2,
                corr(period * 3 / 2),
                corr(192),
            );
        }
        report("nothing open", capture(2000), 192);
        // OSU_RS_LOOPBACK_BUSY=1: every core spins meanwhile, like a game drawing as fast as it can
        let stop = Arc::new(std::sync::atomic::AtomicBool::new(false));
        let mut spinners = Vec::new();
        if std::env::var_os("OSU_RS_LOOPBACK_BUSY").is_some() {
            for _ in 0..thread::available_parallelism().map_or(8, |n| n.get()) {
                let stop = Arc::clone(&stop);
                spinners.push(thread::spawn(move || {
                    let mut x = 1u64;
                    while !stop.load(Ordering::Relaxed) {
                        x = std::hint::black_box(x.wrapping_mul(6364136223846793005).wrapping_add(1));
                    }
                }));
            }
        }
        for (label, backend) in [("auto (IAudioClient3 + RAW)", BackendPreference::Auto), ("plain shared", BackendPreference::WasapiShared)] {
            let engine = match AudioEngine::new(AudioConfig { backend, ..AudioConfig::default() }) {
                Ok(e) => e,
                Err(e) => {
                    println!("no audio device: {e}");
                    return;
                }
            };
            engine.set_volumes(0.0, 0.0, 0.0);
            engine.play();
            thread::sleep(Duration::from_millis(300));
            let st = engine.stats();
            let period = st.period_frames as usize;
            println!("{label}: path {:?}, period {} buffer {}", st.output_path, st.period_frames, st.buffer_frames);
            report(label, capture(2500), period.max(1));
            // A quiet 1 kHz tone (amplitude 0.05): what is left after removing the best-fitting 1 kHz sine is noise
            // the output path added (a buzz at the period would show as a correlated residual).
            let rate = st.sample_rate;
            let frames = rate as usize * 3;
            let mut wav = Vec::new();
            wav.extend_from_slice(b"RIFF");
            wav.extend_from_slice(&(36 + frames as u32 * 8).to_le_bytes());
            wav.extend_from_slice(b"WAVEfmt ");
            wav.extend_from_slice(&16u32.to_le_bytes());
            for v in [3u16, 2] { wav.extend_from_slice(&v.to_le_bytes()); }
            for v in [rate, rate * 8] { wav.extend_from_slice(&v.to_le_bytes()); }
            for v in [8u16, 32] { wav.extend_from_slice(&v.to_le_bytes()); }
            wav.extend_from_slice(b"data");
            wav.extend_from_slice(&(frames as u32 * 8).to_le_bytes());
            for i in 0..frames {
                let v = ((std::f64::consts::TAU * 1000.0 * i as f64 / f64::from(rate)).sin() * 0.5) as f32;
                wav.extend_from_slice(&v.to_le_bytes());
                wav.extend_from_slice(&v.to_le_bytes());
            }
            let id = engine.load_sample(wav).expect("tone");
            engine.set_volumes(1.0, 0.0, 0.1);
            let before = engine.stats().underruns;
            engine.play_sample(id, 1.0);
            let (buf, ch, crate_rate) = capture(2500);
            let under = engine.stats().underruns - before;
            let l: Vec<f64> = buf.chunks_exact(usize::from(ch)).map(|f| f64::from(f[0])).collect();
            // the tone's part: frames well inside it (skip the start and the end)
            let start = l.iter().position(|x| x.abs() > 0.01).unwrap_or(0) + crate_rate as usize / 5;
            let body = &l[start.min(l.len())..(start + crate_rate as usize * 3 / 2).min(l.len())];
            let w = std::f64::consts::TAU * 1000.0 / f64::from(crate_rate);
            let (mut ss, mut sc, mut cc, mut ys, mut yc) = (0.0, 0.0, 0.0, 0.0, 0.0);
            for (i, y) in body.iter().enumerate() {
                let (s1, c1) = ((w * i as f64).sin(), (w * i as f64).cos());
                ss += s1 * s1; sc += s1 * c1; cc += c1 * c1; ys += y * s1; yc += y * c1;
            }
            let det = ss * cc - sc * sc;
            let (a, b) = ((ys * cc - yc * sc) / det, (yc * ss - ys * sc) / det);
            let res: Vec<f32> = body.iter().enumerate().map(|(i, y)| (y - a * (w * i as f64).sin() - b * (w * i as f64).cos()) as f32).collect();
            let amp = (a * a + b * b).sqrt();
            let rms = (res.iter().map(|x| f64::from(*x).powi(2)).sum::<f64>() / res.len().max(1) as f64).sqrt();
            println!(
                "{label} tone: {} frames, tone amplitude {amp:.4}, residual rms {:.1} dB below the tone, underruns {under}",
                body.len(),
                20.0 * (amp / std::f64::consts::SQRT_2 / rms.max(1e-12)).log10(),
            );
            let mut inter = Vec::with_capacity(res.len() * usize::from(ch));
            for x in &res { for _ in 0..ch { inter.push(*x); } }
            report(&format!("{label} tone residual"), (inter, ch, crate_rate), period.max(1));
            drop(engine);
        }
        stop.store(true, Ordering::Relaxed);
        for t in spinners {
            let _ = t.join();
        }
    }

    /// Diagnostic test (run manually with `-- --ignored --nocapture`) that prints
    /// raw WASAPI latency/period/padding/clock numbers on the host audio device.
    #[test]
    #[ignore]
    fn inspect_raw_wasapi_metrics() {
        let _com = ComGuard::init_mta().expect("COM init");
        let enumerator: IMMDeviceEnumerator =
            // SAFETY: Standard COM enumerator creation in test.
            unsafe { CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL) }.expect("enum");
        let device =
            // SAFETY: Default render console endpoint.
            unsafe { enumerator.GetDefaultAudioEndpoint(eRender, eConsole) }.expect("device");
        println!("Device: {}", read_device_name(&device));

        // 1. Check IAudioClient3 periods with NONE vs RAW
        for (label, opt) in [
            ("NONE", AUDCLNT_STREAMOPTIONS_NONE),
            ("RAW", AUDCLNT_STREAMOPTIONS_RAW),
        ] {
            // SAFETY: Test activation.
            let c3: IAudioClient3 = unsafe { device.Activate(CLSCTX_ALL, None) }.expect("c3");
            let props = AudioClientProperties {
                cbSize: size_of::<AudioClientProperties>() as u32,
                bIsOffload: FALSE,
                eCategory: AudioCategory_GameEffects,
                Options: opt,
            };
            // SAFETY: Valid props.
            let set_res = unsafe { c3.SetClientProperties(&props) };
            // SAFETY: Mix format.
            let mix = unsafe { c3.GetMixFormat() }.expect("mix");
            let _g = CoTaskMemPtr(mix);
            let (fmt, sfmt) = parse_wave_format(mix).expect("parse");
            let mut def = 0;
            let mut fund = 0;
            let mut min = 0;
            let mut max = 0;
            // SAFETY: Out pointers.
            let per_res = unsafe { c3.GetSharedModeEnginePeriod(mix, &mut def, &mut fund, &mut min, &mut max) };
            println!(
                "IAudioClient3 [{label}]: set_props={set_res:?} fmt={} ({sfmt:?}) period_res={per_res:?} def={def} fund={fund} min={min} max={max}",
                fmt.describe()
            );
            if set_res.is_ok() && per_res.is_ok() {
                // SAFETY: Test init.
                let init_res = unsafe {
                    c3.InitializeSharedAudioStream(AUDCLNT_STREAMFLAGS_EVENTCALLBACK, min, mix, None)
                };
                if init_res.is_ok() {
                    // SAFETY: Initialized.
                    let buf = unsafe { c3.GetBufferSize() }.unwrap_or(0);
                    // SAFETY: Initialized.
                    let lat = unsafe { c3.GetStreamLatency() }.unwrap_or(0);
                    println!(
                        "  -> init OK: buf={buf} ({:.3}ms), GetStreamLatency={lat} ({:.3}ms)",
                        f64::from(buf) / f64::from(fmt.sample_rate()) * 1000.0,
                        lat as f64 / 10_000.0
                    );
                } else {
                    println!("  -> init ERR: {init_res:?}");
                }
            }
        }

        // 2. Check Plain IAudioClient shared GetDevicePeriod / GetBufferSize / GetStreamLatency
        {
            let init = try_open_shared_plain(&device, None, None).expect("plain");
            // SAFETY: Initialized.
            let lat = unsafe { init.audio_client.GetStreamLatency() }.unwrap_or(0);
            println!(
                "PlainShared: rate={} period={} buf={} ({:.3}ms) GetStreamLatency={lat} ({:.3}ms)",
                init.sample_rate,
                init.period_frames,
                init.buffer_frames,
                f64::from(init.buffer_frames) / f64::from(init.sample_rate) * 1000.0,
                lat as f64 / 10_000.0
            );
        }

        // 3. Check Exclusive mode format, buffer, GetStreamLatency
        {
            let init = try_open_exclusive(&device, None).expect("exclusive");
            // SAFETY: Initialized.
            let lat = unsafe { init.audio_client.GetStreamLatency() }.unwrap_or(0);
            println!(
                "Exclusive: rate={} ch={} fmt={:?} period={} buf={} ({:.3}ms) GetStreamLatency={lat} ({:.3}ms)",
                init.sample_rate,
                init.channels,
                init.sample_format,
                init.period_frames,
                init.buffer_frames,
                f64::from(init.buffer_frames) / f64::from(init.sample_rate) * 1000.0,
                lat as f64 / 10_000.0
            );
        }
    }
