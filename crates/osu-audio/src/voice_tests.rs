//! Tests for hit-sound voices, looping voices, sample loading and conversion, and
//! re-opening the device (all on the fake device).

use std::time::Duration;

use crate::*;

const TAU: f64 = std::f64::consts::TAU;

#[derive(Clone, Copy, Debug)]
enum Fmt {
    U8,
    I16,
    I24,
    I32,
    F32,
    F64,
}

/// A WAV file in memory. `frame(i)` gives the channel values of frame `i` (-1..1).
fn wav(rate: u32, channels: u16, fmt: Fmt, frames: usize, frame: impl Fn(usize) -> Vec<f32>) -> Vec<u8> {
    let bits: u16 = match fmt {
        Fmt::U8 => 8,
        Fmt::I16 => 16,
        Fmt::I24 => 24,
        Fmt::I32 | Fmt::F32 => 32,
        Fmt::F64 => 64,
    };
    let tag: u16 = if matches!(fmt, Fmt::F32 | Fmt::F64) { 3 } else { 1 };
    let align = channels * bits / 8;
    let data_len = frames * usize::from(align);
    let mut out = Vec::new();
    out.extend_from_slice(b"RIFF");
    out.extend_from_slice(&(36 + data_len as u32).to_le_bytes());
    out.extend_from_slice(b"WAVEfmt ");
    out.extend_from_slice(&16u32.to_le_bytes());
    out.extend_from_slice(&tag.to_le_bytes());
    out.extend_from_slice(&channels.to_le_bytes());
    out.extend_from_slice(&rate.to_le_bytes());
    out.extend_from_slice(&(rate * u32::from(align)).to_le_bytes());
    out.extend_from_slice(&align.to_le_bytes());
    out.extend_from_slice(&bits.to_le_bytes());
    out.extend_from_slice(b"data");
    out.extend_from_slice(&(data_len as u32).to_le_bytes());
    for i in 0..frames {
        for v in frame(i) {
            match fmt {
                Fmt::U8 => out.push((v * 127.0 + 128.0).round() as u8),
                Fmt::I16 => out.extend_from_slice(&((v * 32767.0).round() as i16).to_le_bytes()),
                Fmt::I24 => {
                    let n = (v * 8_388_607.0).round() as i32;
                    out.extend_from_slice(&n.to_le_bytes()[..3]);
                }
                Fmt::I32 => {
                    out.extend_from_slice(&((f64::from(v) * 2_147_483_647.0).round() as i32).to_le_bytes())
                }
                Fmt::F32 => out.extend_from_slice(&v.to_le_bytes()),
                Fmt::F64 => out.extend_from_slice(&f64::from(v).to_le_bytes()),
            }
        }
    }
    out
}

fn const_wav(rate: u32, frames: usize, v: f32) -> Vec<u8> {
    wav(rate, 2, Fmt::F32, frames, |_| vec![v, v])
}

fn sine_loop_wav(rate: u32, hz: f64, frames: usize, amp: f32) -> Vec<u8> {
    wav(rate, 2, Fmt::F32, frames, |i| {
        let v = (TAU * hz * i as f64 / f64::from(rate)).sin() as f32 * amp;
        vec![v, v]
    })
}

fn fake(rate: u32, buffer_frames: u32) -> (AudioEngine, FakeAudioDevice) {
    AudioEngine::new_fake(
        AudioConfig::default(),
        FakeDeviceConfig {
            sample_rate: rate,
            channels: 2,
            buffer_frames,
            output_delay: Duration::from_millis(10),
        },
    )
}

/// Pulls `frames` frames (whole callbacks) and returns the interleaved stereo output.
fn render(dev: &mut FakeAudioDevice, frames: usize) -> Vec<f32> {
    let mut out = Vec::new();
    while out.len() < frames * 2 {
        out.extend(dev.step());
    }
    out
}

fn left(buf: &[f32]) -> Vec<f32> {
    buf.as_chunks::<2>().0.iter().map(|f| f[0]).collect()
}

/// Frequency from rising zero crossings.
fn measure_hz(l: &[f32], rate: u32) -> f64 {
    let mut crossings = Vec::new();
    for i in 1..l.len() {
        if l[i - 1] < 0.0 && l[i] >= 0.0 {
            crossings.push(i as f64 - 1.0 + f64::from(-l[i - 1] / (l[i] - l[i - 1])));
        }
    }
    let n = crossings.len();
    assert!(n > 10, "too few crossings: {n}");
    (n - 1) as f64 * f64::from(rate) / (crossings[n - 1] - crossings[0])
}

fn max_step(x: &[f32]) -> f32 {
    x.windows(2).map(|w| (w[1] - w[0]).abs()).fold(0.0, f32::max)
}

fn ref_file(rel: &str) -> Vec<u8> {
    let p = crate::manifest_dir().join("../../reference").join(rel);
    std::fs::read(&p).unwrap_or_else(|e| panic!("test file {} missing: {e}", p.display()))
}

// ---- per-sample concurrency and length -------------------------------------------

#[test]
fn a_dense_pile_of_one_sample_sounds_as_many_copies_as_its_concurrency() {
    // lazer: 6 copies of a sample at once (`OsuGameBase.SAMPLE_CONCURRENCY`); the framework's default is 2
    for (concurrency, expected) in [(None, 6), (Some(DEFAULT_CONCURRENCY), 2), (Some(1), 1)] {
        let (engine, mut dev) = fake(48_000, 480);
        let wav = const_wav(48_000, 48_000, 0.1);
        let id = match concurrency {
            None => engine.load_sample(wav).unwrap(),
            Some(c) => engine.load_sample_with_concurrency(wav, c).unwrap(),
        };
        for _ in 0..20 {
            engine.play_sample(id, 1.0);
        }
        let out = dev.step();
        let level = out[100];
        assert!((level - 0.1 * expected as f32).abs() < 1e-5, "{expected} copies of 0.1 sound together, got {level}");
    }
}

#[test]
fn a_sample_has_the_length_of_its_decoded_file() {
    let ms = AudioEngine::sample_duration_ms(const_wav(48_000, 4_800, 0.5)).unwrap();
    assert!((ms - 100.0).abs() < 1e-6, "{ms}");
    assert!(AudioEngine::sample_duration_ms(vec![1, 2, 3]).is_err());
}

// ---- per-play volume and balance ----------------------------------------------

#[test]
fn per_play_volume_and_balance_are_measured_left_and_right() {
    let (engine, mut dev) = fake(48_000, 480);
    let id = engine.load_sample(const_wav(48_000, 4_800, 0.5)).unwrap();
    // (volume, balance, expected left, expected right)
    let cases = [
        (1.0, 0.0, 0.5, 0.5),
        (0.5, 0.0, 0.25, 0.25),
        (1.0, -1.0, 0.5, 0.0),
        (1.0, 1.0, 0.0, 0.5),
        (1.0, 0.5, 0.25, 0.5),
        (0.4, -0.5, 0.2, 0.1),
        (0.0, 0.0, 0.0, 0.0),
    ];
    for (vol, bal, el, er) in cases {
        assert!(engine.play_sample_with(id, vol, bal));
        let out = dev.step();
        let (l, r) = (out[100], out[101]);
        assert!((l - el).abs() < 1e-6 && (r - er).abs() < 1e-6, "vol {vol} bal {bal}: got {l}/{r}, want {el}/{er}");
        // Let the voice finish.
        render(&mut dev, 5_000);
    }
    // The old call is a centred play.
    engine.play_sample(id, 0.8);
    let out = dev.step();
    assert!((out[10] - 0.4).abs() < 1e-6 && (out[11] - 0.4).abs() < 1e-6);
    // Effects bus and master apply on top.
    render(&mut dev, 5_000);
    engine.set_volumes(0.5, 1.0, 0.5);
    engine.play_sample_with(id, 1.0, 1.0);
    let out = dev.step();
    assert!(out[100].abs() < 1e-6 && (out[101] - 0.125).abs() < 1e-6);
}

#[test]
fn trigger_is_mixed_from_the_first_frame_of_the_next_callback() {
    let (engine, mut dev) = fake(48_000, 480);
    let id = engine.load_sample(const_wav(48_000, 4_800, 0.5)).unwrap();
    dev.step();
    for _ in 0..5 {
        engine.play_sample_with(id, 1.0, 0.0);
        let out = dev.step();
        assert!((out[0] - 0.5).abs() < 1e-6, "first frame of the next callback must carry the sound");
        render(&mut dev, 5_000);
    }
    // A play issued while a voice is running starts at frame 0 as well (not at a later offset).
    engine.play_sample_with(id, 1.0, 0.0);
    dev.step();
    engine.play_sample_with(id, 1.0, 0.0);
    let out = dev.step();
    assert!((out[0] - 1.0).abs() < 1e-6, "two voices at frame 0: {}", out[0]);
}

#[test]
fn unknown_sample_ids_and_bad_numbers_are_harmless() {
    let (engine, mut dev) = fake(48_000, 480);
    let id = engine.load_sample(const_wav(48_000, 4_800, 0.5)).unwrap();
    assert!(!engine.play_sample_with(SampleId(77), 1.0, 0.0));
    assert!(engine.start_loop(SampleId(77), 1.0, 0.0, 1.0).is_none());
    engine.play_sample_with(id, f32::NAN, f32::INFINITY);
    let out = dev.step();
    assert!(out.iter().all(|&s| s == 0.0));
}

// ---- voice replacement ----------------------------------------------------------

/// (Loaded with no per-sample limit, so only the global one of `MAX_VOICES` acts.) Each sample is a long constant; each play has its own volume, so the output level
/// tells exactly which voices are still sounding.
#[test]
fn when_voices_are_full_the_oldest_voice_of_the_same_sample_is_replaced() {
    let (engine, mut dev) = fake(48_000, 480);
    let a = engine.load_sample_with_concurrency(const_wav(48_000, 48_000, 0.0002), MAX_VOICES).unwrap();
    let b = engine.load_sample_with_concurrency(const_wav(48_000, 48_000, 0.0002), MAX_VOICES).unwrap();
    let c = engine.load_sample_with_concurrency(const_wav(48_000, 48_000, 0.0002), MAX_VOICES).unwrap();
    let level = |dev: &mut FakeAudioDevice| dev.step()[0] / 0.0002;
    let near = |x: f32, want: f32| (x - want).abs() < want * 1e-3 + 1e-3;

    // B first (volume 1000), then 63 of A with volumes 1..=63: 64 voices, B the oldest.
    engine.play_sample_with(b, 1000.0, 0.0);
    for v in 1..=63 {
        engine.play_sample_with(a, v as f32, 0.0);
    }
    let base = 1000.0 + (1..=63).sum::<i32>() as f32;
    assert!(near(level(&mut dev), base), "64 voices should all sound");

    // Another A (volume 500) takes the place of the oldest A (volume 1), not of B.
    engine.play_sample_with(a, 500.0, 0.0);
    assert!(near(level(&mut dev), base - 1.0 + 500.0), "oldest voice of the same sample must go");

    // A sample with no voice (C) replaces the oldest voice of all: B.
    engine.play_sample_with(c, 7.0, 0.0);
    assert!(near(level(&mut dev), base - 1.0 + 500.0 - 1000.0 + 7.0), "oldest voice overall must go");
}

// ---- looping voices ---------------------------------------------------------------

#[test]
fn loop_has_no_step_at_the_loop_point_nor_at_block_edges() {
    // 100 whole periods of 1 kHz in 4800 frames; blocks of 128 never line up with the loop.
    let (engine, mut dev) = fake(48_000, 128);
    let id = engine.load_sample(sine_loop_wav(48_000, 1000.0, 4_800, 0.5)).unwrap();
    let own = 0.5 * 2.0 * (std::f32::consts::PI / 48.0).sin();
    let h = engine.start_loop(id, 1.0, 0.0, 1.0).unwrap();
    let out = left(&render(&mut dev, 48_000));
    // After the 2 ms fade-in: the loop wrapped 9 times, every step at most the sine's own.
    let body = &out[200..];
    assert!(body.len() > 4_800 * 9);
    let step = max_step(body);
    eprintln!("LOOP ratio 1.0: largest step {step:.5}, the signal's own {own:.5}");
    assert!(step <= own * 1.0001, "step {step} at loop point/block edge exceeds the signal's own {own}");
    // And it is exactly periodic: the loop restarts on the very frame the sample ends.
    for i in 300..4_000 {
        assert!((out[i] - out[i + 4_800]).abs() < 1e-6, "gap at loop point, frame {i}");
    }
    engine.stop_loop(h);
}

#[test]
fn loop_with_a_changing_frequency_ratio_has_no_clicks() {
    let (engine, mut dev) = fake(48_000, 480);
    let id = engine.load_sample(sine_loop_wav(48_000, 1000.0, 4_800, 0.5)).unwrap();
    let own = 0.5 * 2.0 * (std::f32::consts::PI / 48.0).sin();
    let h = engine.start_loop(id, 0.8, 0.0, 1.0).unwrap();
    let mut all = Vec::new();
    // A spinner: the ratio climbs from 1.0 to 2.0 over 2 s in 10 ms updates.
    for k in 0..200 {
        engine.set_loop_ratio(h, 1.0 + k as f32 / 200.0);
        all.extend(left(&dev.step()));
    }
    let step = max_step(&all[200..]);
    eprintln!("LOOP ratio sweep 1..2: largest step {step:.5} (own {own:.5} * 2 * 0.8 = {:.5})", own * 1.6);
    assert!(step <= own * 1.6 * 1.02, "click in a ratio sweep: {step}");
}

#[test]
fn loop_frequency_ratio_sets_the_pitch() {
    for (ratio, hz) in [(0.5f32, 500.0), (0.8, 800.0), (1.0, 1000.0), (1.37, 1370.0), (2.0, 2000.0), (3.0, 3000.0)] {
        let (engine, mut dev) = fake(48_000, 480);
        let id = engine.load_sample(sine_loop_wav(48_000, 1000.0, 4_800, 0.5)).unwrap();
        engine.start_loop(id, 1.0, 0.0, ratio).unwrap();
        let out = left(&render(&mut dev, 48_000));
        let got = measure_hz(&out[2_400..], 48_000);
        eprintln!("LOOP ratio {ratio}: {got:.2} Hz (want {hz})");
        assert!((got / hz - 1.0).abs() < 0.003, "ratio {ratio}: {got} Hz, want {hz}");
    }
    // Set while running, and clamped.
    let (engine, mut dev) = fake(48_000, 480);
    let id = engine.load_sample(sine_loop_wav(48_000, 1000.0, 4_800, 0.5)).unwrap();
    let h = engine.start_loop(id, 1.0, 0.0, 1.0).unwrap();
    render(&mut dev, 4_800);
    engine.set_loop_ratio(h, 2.0);
    render(&mut dev, 960); // one callback to ramp, one to settle
    let got = measure_hz(&left(&render(&mut dev, 24_000)), 48_000);
    assert!((got / 2000.0 - 1.0).abs() < 0.003, "{got}");
    engine.set_loop_ratio(h, 100.0);
    render(&mut dev, 960);
    let got = measure_hz(&left(&render(&mut dev, 24_000)), 48_000);
    assert!((got / (1000.0 * LOOP_MAX_RATIO as f64) - 1.0).abs() < 0.003, "clamped to the maximum: {got}");
}

#[test]
fn loop_volume_balance_and_fade_on_stop() {
    let (engine, mut dev) = fake(48_000, 480);
    let id = engine.load_sample(const_wav(48_000, 4_800, 0.5)).unwrap();
    let h = engine.start_loop(id, 0.5, -1.0, 1.0).unwrap();
    render(&mut dev, 4_800);
    let out = dev.step();
    assert!((out[100] - 0.25).abs() < 1e-5 && out[101].abs() < 1e-6, "{} {}", out[100], out[101]);
    engine.set_loop_volume(h, 1.0);
    engine.set_loop_balance(h, 1.0);
    dev.step(); // ramp
    let out = dev.step();
    assert!(out[100].abs() < 1e-6 && (out[101] - 0.5).abs() < 1e-5, "{} {}", out[100], out[101]);

    // Stop: the level falls smoothly to zero in about 8 ms; no step is larger than the fade's slope.
    engine.set_loop_balance(h, 0.0);
    dev.step();
    engine.stop_loop(h);
    let out = left(&render(&mut dev, 960));
    let slope = 0.5 / (0.008 * 48_000.0);
    let step = max_step(&out);
    eprintln!("FADE largest step {step:.5}, slope {slope:.5}, ends at {}", out[out.len() - 1]);
    assert!(step <= slope * 1.05, "fade has a step of {step} (slope {slope})");
    assert!(out[0] > 0.45, "fade must start from the playing level, got {}", out[0]);
    let silent_from = out.iter().position(|&x| x == 0.0).expect("fade ends in silence");
    assert!((380..=400).contains(&silent_from), "fade took {silent_from} frames, want ~384 (8 ms)");
    assert!(out[silent_from..].iter().all(|&x| x == 0.0));
    // The handle is stale now, and its slot is free again.
    engine.set_loop_volume(h, 1.0);
    let hs: Vec<_> = (0..MAX_LOOPS).map(|_| engine.start_loop(id, 1.0, 0.0, 1.0)).collect();
    assert!(hs.iter().all(|h| h.is_some()), "all slots must be free after the fade");
    assert!(engine.start_loop(id, 1.0, 0.0, 1.0).is_none(), "only {MAX_LOOPS} loops at once");
    let out = dev.step();
    assert!(out[100] > 0.0);
    engine.set_loop_volume(h, 0.0); // stale: must not touch the loop that took its slot
    dev.step();
    let out = dev.step();
    assert!(out[100] > 0.1, "a stale handle changed a new loop");
}

#[test]
fn stopping_a_loop_before_the_callback_saw_it_and_silent_loops_work() {
    let (engine, mut dev) = fake(48_000, 480);
    let id = engine.load_sample(const_wav(48_000, 4_800, 0.5)).unwrap();
    let h = engine.start_loop(id, 1.0, 0.0, 1.0).unwrap();
    engine.stop_loop(h);
    let out = dev.step();
    assert!(out.iter().all(|&s| s == 0.0), "a loop stopped before it sounded must stay silent");
    for _ in 0..3 {
        let hs: Vec<_> = (0..MAX_LOOPS).map(|_| engine.start_loop(id, 0.1, 0.0, 1.0).unwrap()).collect();
        dev.step();
        for h in hs {
            engine.stop_loop(h);
        }
        render(&mut dev, 960);
    }
    let silent = engine.load_sample(Vec::new()).unwrap();
    let h = engine.start_loop(silent, 1.0, 0.0, 1.0).unwrap();
    assert!(dev.step().iter().all(|&s| s == 0.0));
    engine.stop_loop(h);
    render(&mut dev, 960);
    assert!(engine.start_loop(id, 1.0, 0.0, 1.0).is_some());
}

// ---- sample rate conversion and formats ------------------------------------------------

/// A 0.5 s, 1 kHz tone at `file_rate` played on a `device_rate` device must come out as
/// 1 kHz and last 0.5 s (to within a frame or two).
fn rate_case(file_rate: u32, device_rate: u32) {
    let (engine, mut dev) = fake(device_rate, 480);
    let n = (file_rate / 2) as usize;
    let id = engine.load_sample(sine_loop_wav(file_rate, 1000.0, n, 0.5)).unwrap();
    engine.play_sample(id, 1.0);
    let out = left(&render(&mut dev, device_rate as usize));
    let hz = measure_hz(&out[..out.len() / 2 - 100], device_rate);
    let last = out.iter().rposition(|&x| x.abs() > 1e-4).unwrap() + 1;
    let want = (device_rate / 2) as usize;
    eprintln!("RATE {file_rate} -> {device_rate}: {hz:.2} Hz, {last} frames (want {want})");
    assert!((hz / 1000.0 - 1.0).abs() < 0.002, "{file_rate}->{device_rate}: pitch {hz}");
    assert!(last.abs_diff(want) <= 40, "{file_rate}->{device_rate}: length {last}, want {want}");
}

#[test]
fn samples_keep_pitch_and_length_on_any_device_rate() {
    rate_case(44_100, 48_000);
    rate_case(48_000, 44_100);
    rate_case(22_050, 48_000);
    rate_case(96_000, 48_000);
    rate_case(11_025, 44_100);
    rate_case(48_000, 48_000);
}

#[test]
fn every_wav_format_loads_and_plays_at_the_right_level() {
    // Mono 0.5 -> both channels; stereo L 0.5 / R -0.25.
    for (fmt, tol) in [
        (Fmt::U8, 0.01),
        (Fmt::I16, 1e-4),
        (Fmt::I24, 1e-6),
        (Fmt::I32, 1e-6),
        (Fmt::F32, 1e-7),
        (Fmt::F64, 1e-7),
    ] {
        for rate in [44_100u32, 48_000] {
            let (engine, mut dev) = fake(48_000, 480);
            let mono = engine.load_sample(wav(rate, 1, fmt, 4_410, |_| vec![0.5])).unwrap();
            let stereo = engine.load_sample(wav(rate, 2, fmt, 4_410, |_| vec![0.5, -0.25])).unwrap();
            engine.play_sample(mono, 1.0);
            let out = dev.step();
            assert!((out[200] - 0.5).abs() < tol && (out[201] - 0.5).abs() < tol, "{fmt:?} mono {rate}: {} {}", out[200], out[201]);
            render(&mut dev, 5_000);
            engine.play_sample(stereo, 1.0);
            let out = dev.step();
            assert!((out[200] - 0.5).abs() < tol && (out[201] + 0.25).abs() < tol, "{fmt:?} stereo {rate}: {} {}", out[200], out[201]);
        }
    }
}

#[test]
fn mp3_and_ogg_samples_load_and_make_sound() {
    for rel in [
        "upstream/osu/osu.Game.Tests/Resources/Samples/test-sample.mp3",
        "upstream/osu/osu.Game.Tests/Resources/Samples/test-sample.ogg",
        "upstream/osu/osu.Game.Tests/Resources/Samples/test-sample-cut.mp3",
        "upstream/osu/Templates/Rulesets/ruleset-example/osu.Game.Rulesets.Pippidon/Resources/Samples/Gameplay/normal-hitnormal.mp3",
    ] {
        for device_rate in [44_100, 48_000] {
            let (engine, mut dev) = fake(device_rate, 480);
            let id = engine.load_sample(ref_file(rel)).unwrap_or_else(|e| panic!("{rel}: {e}"));
            engine.play_sample(id, 1.0);
            let out = render(&mut dev, device_rate as usize);
            let peak = out.iter().fold(0.0f32, |a, &x| a.max(x.abs()));
            assert!(peak > 0.01, "{rel} @ {device_rate}: silent (peak {peak})");
        }
    }
}

#[test]
fn empty_and_header_only_files_load_as_silence() {
    let header_only = wav(44_100, 2, Fmt::I16, 0, |_| vec![]);
    assert_eq!(header_only.len(), 44);
    // Header claims audio but the file ends there.
    let mut lying = header_only.clone();
    lying[40..44].copy_from_slice(&1000u32.to_le_bytes());
    let lazer_blank = ref_file("upstream/osu/osu.Game.Tests/Resources/Samples/blank.wav");
    let cases: Vec<(&str, Vec<u8>)> = vec![
        ("0 bytes", Vec::new()),
        ("44-byte header, data 0", header_only),
        ("44-byte header, data size lies", lying),
        ("RIFF/WAVE only", b"RIFF\x04\x00\x00\x00WAVE".to_vec()),
        ("lazer blank.wav", lazer_blank),
    ];
    for (name, bytes) in cases {
        let (engine, mut dev) = fake(48_000, 480);
        let id = engine.load_sample(bytes).unwrap_or_else(|e| panic!("{name}: {e}"));
        assert!(engine.play_sample_with(id, 1.0, 0.0), "{name}");
        assert!(dev.step().iter().all(|&s| s == 0.0), "{name} made sound");
        let h = engine.start_loop(id, 1.0, 0.0, 1.0).expect(name);
        dev.step();
        engine.stop_loop(h);
        render(&mut dev, 960);
    }
    // Garbage that is not audio is still an error.
    let (engine, _dev) = fake(48_000, 480);
    assert!(matches!(engine.load_sample(vec![0x13; 500]), Err(AudioError::Decode(_))));
}

// ---- device loss and re-open ------------------------------------------------------------

fn ramp_music(seconds: u32) -> Vec<u8> {
    wav(44_100, 2, Fmt::F32, 44_100 * seconds as usize, |i| {
        let v = i as f32 / 4.0e6;
        vec![v, v]
    })
}

fn ramp_ms(v: f32) -> f64 {
    f64::from(v / crate::mixer::GLOBAL_TRACK_VOLUME_ADJUST) * 4.0e6 / 44.1
}

#[test]
fn reopen_after_device_loss_keeps_music_position_speed_volumes_samples_and_loops() {
    for (outage_ms, new_rate, new_bf) in [(0u64, 48_000u32, 480u32), (300, 44_100, 441), (2_000, 96_000, 256)] {
        let (engine, mut dev) = fake(48_000, 480);
        engine.load_music(ramp_music(60)).unwrap();
        let sample = engine.load_sample(sine_loop_wav(22_050, 1000.0, 11_025, 0.5)).unwrap();
        let slide = engine.load_sample(const_wav(48_000, 4_800, 0.5)).unwrap();
        engine.set_volumes(1.0, 0.5, 0.25);
        engine.set_rate(1.25);
        engine.seek(1_000.0);
        engine.play();
        let clock = engine.clock();
        let h = engine.start_loop(slide, 1.0, 1.0, 1.0).unwrap();
        for _ in 0..100 {
            dev.step();
        }
        let before = clock.now_ms();
        assert!((before - (1_000.0 + 1_250.0)).abs() < 3.0, "setup: {before}");

        // The device goes away.
        dev.fail(StreamError::DeviceLost);
        assert_eq!(engine.stream_error(), Some(StreamError::DeviceLost));
        assert!(dev.step().iter().all(|&s| s == 0.0));
        dev.advance_time(Duration::from_millis(outage_ms));
        let during = clock.now_ms();
        assert!(during >= before, "clock went back during the outage");

        // Re-open on another device (other rate, other period).
        let mut dev2 = engine
            .reopen_fake(FakeDeviceConfig {
                sample_rate: new_rate,
                channels: 2,
                buffer_frames: new_bf,
                output_delay: Duration::from_millis(10),
            })
            .unwrap();
        assert_eq!(engine.stream_error(), None);
        let st = engine.stats();
        assert_eq!((st.sample_rate, st.reopen_count, st.period_frames), (new_rate, 1, new_bf));
        let after = clock.now_ms();
        assert!(after >= during && after - during < 0.01, "clock jumped: {during} -> {after}");
        // The dead device's one silent step took 10 ms of real time, too.
        let want = before + 1.25 * (10 + outage_ms) as f64;
        assert!((after - want).abs() < 3.0, "outage {outage_ms} ms: clock {after}, want {want}");
        assert!(engine.is_playing());

        // It plays again: the music heard is the music at the clock, at the old speed and volume.
        let mut heard = Vec::new();
        let (mut max_err, mut prev) = (0.0f64, after);
        let start_ns = dev2.time_ns();
        for cb in 0..100 {
            let t0 = dev2.time_ns();
            heard.extend(left(&dev2.step()));
            let step_ns = u64::from(new_bf) * 1_000_000_000 / u64::from(new_rate);
            for sub in 1..=4u64 {
                dev2.set_time_ns(t0 + step_ns * sub / 4);
                let now = clock.now_ms();
                assert!(now >= prev, "clock went backwards after re-open (cb {cb}): {prev} -> {now}");
                prev = now;
                let heard_ns = (t0 + step_ns * sub / 4) as i64 - 10_000_000 - start_ns as i64;
                if cb >= 20 && heard_ns > 0 {
                    let o = (heard_ns as f64 * f64::from(new_rate) / 1e9) as usize;
                    // Music (volume 0.5) and the loop (0.25 * 0.5 right only) are both in the left/right;
                    // use the left channel (music only: the loop is panned fully right).
                    max_err = max_err.max((now - ramp_ms(heard[o] / 0.5)).abs());
                }
            }
        }
        eprintln!("REOPEN outage {outage_ms} ms -> {new_rate} Hz: clock {after:.2} (want {want:.2}), max |clock - heard| {max_err:.3} ms");
        assert!(max_err < 2.5, "music at the wrong position after re-open: {max_err} ms");

        // Loop restarted (right channel only, level 0.5 * effects 0.25), at the new rate.
        let out = dev2.step();
        assert!(out[1] > 0.1 && out[0] < 0.3, "loop did not come back: {} {}", out[0], out[1]);
        // The sample was converted again: right pitch and length on the new device.
        engine.stop_loop(h);
        render(&mut dev2, 2_000);
        engine.set_volumes(1.0, 0.0, 1.0);
        engine.play_sample(sample, 1.0);
        let out = left(&render(&mut dev2, new_rate as usize));
        let hz = measure_hz(&out[..out.len() / 2 - 100], new_rate);
        let last = out.iter().rposition(|&x| x.abs() > 1e-4).unwrap() + 1;
        assert!((hz / 1000.0 - 1.0).abs() < 0.003, "sample pitch {hz} on {new_rate}");
        assert!(last.abs_diff((new_rate / 2) as usize) <= 40, "sample length {last} on {new_rate}");
        // The dead device stays dead.
        assert!(dev.is_dead());
    }
}

#[test]
fn reopen_while_paused_keeps_the_position() {
    let (engine, mut dev) = fake(48_000, 480);
    engine.load_music(ramp_music(30)).unwrap();
    engine.seek(5_000.0);
    engine.play();
    for _ in 0..50 {
        dev.step();
    }
    engine.pause();
    let clock = engine.clock();
    let held = clock.now_ms();
    dev.fail(StreamError::DefaultDeviceChanged);
    dev.advance_time(Duration::from_millis(700));
    let mut dev2 = engine.reopen_fake(FakeDeviceConfig::default()).unwrap();
    assert!((clock.now_ms() - held).abs() < 1e-9 && !engine.is_playing());
    assert!(dev2.step().iter().all(|&s| s == 0.0));
    engine.play();
    for _ in 0..10 {
        dev2.step();
    }
    assert!(clock.now_ms() > held + 90.0 && clock.now_ms() < held + 110.0);
}

#[test]
fn real_engine_calls_on_a_fake_engine_fail_loudly_and_recover_is_idle() {
    let (engine, _dev) = fake(48_000, 480);
    assert!(engine.reopen().is_err());
    assert!(engine.recover().is_none());
}

// ---- active voice counts ------------------------------------------------------

#[test]
fn stats_count_active_voices_and_loops() {
    let (engine, mut dev) = fake(48_000, 480);
    let hit = engine.load_sample(const_wav(48_000, 4_800, 0.1)).unwrap();
    let slide = engine.load_sample(sine_loop_wav(48_000, 300.0, 4_800, 0.1)).unwrap();
    render(&mut dev, 480);
    let s = engine.stats();
    assert_eq!((s.active_voices, s.active_loops), (0, 0));

    for _ in 0..3 {
        assert!(engine.play_sample_with(hit, 1.0, 0.0));
    }
    let lp = engine.start_loop(slide, 0.5, 0.0, 1.0).unwrap();
    dev.step();
    let s = engine.stats();
    assert_eq!((s.active_voices, s.active_loops), (3, 1));

    // The hits are 100 ms long: they end, the loop keeps running.
    render(&mut dev, 9_600);
    let s = engine.stats();
    assert_eq!((s.active_voices, s.active_loops), (0, 1));

    engine.stop_loop(lp);
    render(&mut dev, 9_600);
    assert_eq!(engine.stats().active_loops, 0);
}

// ---- streamed music, speed mode switch, clearing samples ------------------------

fn wait_complete(engine: &AudioEngine) -> MusicProgress {
    let t = std::time::Instant::now();
    loop {
        let p = engine.music_progress().expect("music loaded");
        if p.complete || p.error.is_some() {
            return p;
        }
        assert!(t.elapsed() < Duration::from_secs(20), "the background decode did not finish");
        std::thread::sleep(Duration::from_millis(1));
    }
}

fn data_file(name: &str) -> Vec<u8> {
    std::fs::read(format!("{}/tests/data/{name}", crate::manifest_dir().display())).unwrap()
}

#[test]
fn streamed_music_plays_the_same_samples_as_a_full_load() {
    let mp3 = data_file("gap_xing_vbr.mp3");
    let (full, mut dev_full) = fake(48_000, 480);
    let info_full = full.load_music(mp3.clone()).unwrap();
    assert!(info_full.complete);

    for start_ms in [0.0, 600.0] {
        let (streamed, mut dev_streamed) = fake(48_000, 480);
        let info = streamed.load_music_streaming(mp3.clone(), start_ms).unwrap();
        // While loading, the length is an estimate; once done it is the exact one.
        assert_eq!(info.sample_rate, info_full.sample_rate);
        let done = wait_complete(&streamed);
        assert!(done.complete && done.error.is_none());
        assert_eq!(done.frames, info_full.frames, "exact length after the load");
        assert_eq!(done.duration_ms, info_full.duration_ms);

        full.seek(0.0);
        streamed.seek(0.0);
        full.play();
        streamed.play();
        let a = render(&mut dev_full, 40_000);
        let b = render(&mut dev_streamed, 40_000);
        assert_eq!(a.iter().map(|x| x.to_bits()).collect::<Vec<_>>(), b.iter().map(|x| x.to_bits()).collect::<Vec<_>>(), "output from a load that started at {start_ms} ms");
        assert!(a.iter().any(|x| x.abs() > 0.01), "the test music is not silent");
        full.pause();
        full.seek(0.0);
        // The full engine plays on for the next round from the start.
        let _ = render(&mut dev_full, 480);
    }
}

/// lazer: WorkingBeatmap.LoadTrack falls back to a virtual (silent) track when the beatmap has no usable
/// audio file; the play runs on that silent clock for the track's length.
#[test]
fn a_virtual_track_is_silent_and_its_clock_runs() {
    let (engine, mut dev) = fake(44_100, 441);
    let music = AudioEngine::decode_virtual_music(2_000.0, 0.0, None);
    assert!(music.is_complete(), "a virtual track knows its length at once");
    assert!((music.duration_ms() - 2_000.0).abs() < 0.1, "length {}", music.duration_ms());
    assert_eq!(music.starts_at_ms(), 0.0);
    let info = engine.install_music(music).unwrap();
    assert!(info.complete);
    assert!((info.duration_ms - 2_000.0).abs() < 0.1, "length {}", info.duration_ms);
    engine.seek(500.0);
    engine.play();
    let out = render(&mut dev, 22_050); // 500 ms of device frames
    assert!(out.iter().all(|&s| s == 0.0), "a virtual track is silent");
    let now = engine.clock().now_ms();
    assert!((850.0..=1_150.0).contains(&now), "the clock ran from the 500 ms seek over 500 ms of frames, at {now:.0} ms");
}

#[test]
fn a_virtual_preview_starts_at_its_point_and_is_bounded() {
    let music = AudioEngine::decode_virtual_music(10_000.0, 3_000.0, Some(2_000.0));
    assert!(music.is_complete());
    assert!((music.starts_at_ms() - 3_000.0).abs() < 0.1, "starts at {}", music.starts_at_ms());
    assert!((music.duration_ms() - 2_000.0).abs() < 0.1, "bounded to {}, got {}", 2_000.0, music.duration_ms());
    let past_the_end = AudioEngine::decode_virtual_music(1_000.0, 5_000.0, None);
    assert_eq!(past_the_end.duration_ms(), 0.0, "nothing is left past the end");
}

#[test]
fn a_preview_head_is_ready_and_plays_like_the_segment_decode() {
    let mp3 = data_file("gap_info_cbr.mp3");
    let seg = AudioEngine::decode_music_segment(mp3.clone(), true, 300.0, 600.0, &|| false).unwrap();
    let prev = AudioEngine::decode_music_preview(mp3, true, 300.0, 50.0, 600.0, &|| false).unwrap();
    assert!((prev.starts_at_ms() - seg.starts_at_ms()).abs() < 1e-9, "same start");
    let (a_engine, mut a_dev) = fake(44_100, 441);
    let (b_engine, mut b_dev) = fake(44_100, 441);
    a_engine.install_music(seg).unwrap();
    b_engine.install_music(prev).unwrap();
    assert!(wait_complete(&b_engine).complete);
    for e in [&a_engine, &b_engine] {
        e.seek(0.0);
        e.play();
    }
    let a = render(&mut a_dev, 22_000);
    let b = render(&mut b_dev, 22_000);
    assert_eq!(a, b);
    assert!(a.iter().any(|x| x.abs() > 0.01));
}

#[test]
fn the_speed_mode_switches_on_a_running_engine() {
    let rate = 48_000;
    let (engine, mut dev) = AudioEngine::new_fake(
        AudioConfig { speed_mode: SpeedMode::Resample, ..AudioConfig::default() },
        FakeDeviceConfig { sample_rate: rate, channels: 2, buffer_frames: 480, output_delay: Duration::from_millis(10) },
    );
    engine.load_music(sine_loop_wav(rate, 1000.0, rate as usize * 20, 0.5)).unwrap();
    let clock = engine.clock();
    engine.set_rate(1.5);
    engine.play();
    let _ = render(&mut dev, 24_000); // settle
    let hz_resampled = measure_hz(&left(&render(&mut dev, 24_000)), rate);
    assert!((hz_resampled - 1500.0).abs() < 15.0, "resampling raises the pitch, got {hz_resampled}");

    let before = clock.now_ms();
    engine.set_speed_mode(SpeedMode::PreservePitch).unwrap();
    assert_eq!(engine.speed_mode(), SpeedMode::PreservePitch);
    assert!((clock.now_ms() - before).abs() < 2.0, "the clock does not jump at the switch");
    let _ = render(&mut dev, 24_000);
    let hz_kept = measure_hz(&left(&render(&mut dev, 24_000)), rate);
    assert!((hz_kept - 1000.0).abs() < 15.0, "the stretcher keeps the pitch, got {hz_kept}");
    assert!(clock.now_ms() > before + 400.0, "playing on");
    assert_eq!(engine.stats().reopen_count, 0, "no device was opened");

    // And back, then a reopen keeps the mode that was set last.
    engine.set_speed_mode(SpeedMode::Resample).unwrap();
    let _ = render(&mut dev, 24_000);
    let hz_again = measure_hz(&left(&render(&mut dev, 24_000)), rate);
    assert!((hz_again - 1500.0).abs() < 15.0, "back to resampling, got {hz_again}");
    let mut dev = engine.reopen_fake(FakeDeviceConfig { sample_rate: rate, channels: 2, buffer_frames: 480, output_delay: Duration::from_millis(10) }).unwrap();
    assert_eq!(engine.speed_mode(), SpeedMode::Resample);
    let _ = render(&mut dev, 24_000);
    let hz_reopened = measure_hz(&left(&render(&mut dev, 24_000)), rate);
    assert!((hz_reopened - 1500.0).abs() < 15.0, "a reopened engine keeps the mode, got {hz_reopened}");
}

#[test]
fn clearing_samples_keeps_the_ones_before() {
    let (engine, mut dev) = fake(48_000, 480);
    let skin_a = engine.load_sample(const_wav(48_000, 480, 0.25)).unwrap();
    let skin_b = engine.load_sample(const_wav(48_000, 480, 0.5)).unwrap();
    let from = engine.sample_count();
    assert_eq!(from, 2);
    let map_a = engine.load_sample(const_wav(48_000, 480, 0.125)).unwrap();
    assert_eq!(engine.sample_count(), 3);
    let _ = render(&mut dev, 480);

    engine.clear_samples_from(from).unwrap();
    assert_eq!(engine.sample_count(), 2);
    assert!(!engine.play_sample_with(map_a, 1.0, 0.0), "a cleared sample cannot be played");
    assert!(engine.play_sample_with(skin_a, 1.0, 0.0));
    let out = render(&mut dev, 480);
    assert!((out[0] - 0.25).abs() < 1e-6, "the skin's sample still plays: {}", out[0]);
    assert!(engine.play_sample_with(skin_b, 1.0, 0.0));
    assert!((render(&mut dev, 480)[0] - 0.5).abs() < 1e-6);

    // The next map reuses the slot, but the previous handle stays invalid.
    let next = engine.load_sample(const_wav(48_000, 480, 0.0625)).unwrap();
    assert_eq!(next.slot(), map_a.slot());
    assert_ne!(next, map_a);
    assert!(!engine.play_sample_with(map_a, 1.0, 0.0));
    assert!(engine.start_loop(map_a, 1.0, 0.0, 1.0).is_none());
    assert!(engine.play_sample_with(next, 1.0, 0.0));
    assert!((render(&mut dev, 480)[0] - 0.0625).abs() < 1e-6);

    // Clearing past the end or twice does nothing; and a full clear leaves an empty bank.
    engine.clear_samples_from(10).unwrap();
    engine.clear_samples_from(0).unwrap();
    engine.clear_samples_from(0).unwrap();
    assert_eq!(engine.sample_count(), 0);
    assert!(!engine.play_sample_with(skin_a, 1.0, 0.0));
    let _ = render(&mut dev, 480);
}

#[test]
fn clearing_and_reusing_a_sample_slot_cuts_voices_loops_and_queued_hits() {
    let (engine, mut dev) = fake(48_000, 480);
    let old = engine.load_sample(const_wav(48_000, 4_800, 0.125)).unwrap();
    let loop_handle = engine.start_loop(old, 1.0, 0.0, 1.0).unwrap();
    assert!(engine.play_sample_with(old, 1.0, 0.0));
    assert!(render(&mut dev, 480).iter().any(|&v| v > 0.125));
    assert_eq!(engine.stats().active_loops, 1);
    assert!(engine.play_sample_with(old, 1.0, 0.0));
    let pending_loop = engine.start_loop(old, 1.0, 0.0, 1.0).unwrap();

    engine.clear_samples_from(0).unwrap();
    let replacement = engine.load_sample(const_wav(48_000, 4_800, 0.25)).unwrap();
    assert_eq!(replacement.slot(), old.slot());
    assert_eq!(engine.loaded_sample_duration_ms(old), None);
    assert_eq!(engine.loaded_sample_duration_ms(replacement), Some(100.0));
    assert!(render(&mut dev, 480).iter().all(|&v| v == 0.0));
    assert_eq!(engine.stats().active_voices, 0);
    assert_eq!(engine.stats().active_loops, 0);
    assert!(engine.shared.loops.live(loop_handle.slot, loop_handle.generation).is_none());
    assert!(engine.shared.loops.live(pending_loop.slot, pending_loop.generation).is_none());
    assert!(engine.play_sample_with(replacement, 1.0, 0.0));
    assert!(render(&mut dev, 480).iter().all(|&v| (v - 0.25).abs() < 1e-6));
}

// ---- key press to hit sound latency breakdown ---------------------------------------

#[test]
fn hit_latency_splits_a_keyed_hit_into_input_game_mix_and_device() {
    let (engine, mut dev) = fake(48_000, 480);
    let from = engine.start_hit_trace();
    let id = engine.load_sample(const_wav(48_000, 4_800, 0.5)).unwrap();
    dev.step();
    let freq = qpc_freq();
    let ms = |v: f64| (v * freq as f64 / 1000.0) as i64;
    let delay_ms = 10.0; // `fake`'s output delay
    for _ in 0..50 {
        // Synthetic stamps: the key was stamped 4 ms ago and the game saw it 1.5 ms ago.
        let now = qpc_now();
        let stamps = HitStamps { input_qpc: now - ms(4.0), seen_qpc: now - ms(1.5) };
        assert!(engine.play_sample_timed(id, 1.0, 0.0, stamps));
        std::thread::sleep(Duration::from_millis(2));
        dev.step();
        render(&mut dev, 5_000);
    }
    // And one hit nobody pressed a key for: autoplay's shape (the timed path with zero stamps) still counts
    // as a gameplay hit sound, in the all-hits series but not the keyed parts.
    assert!(engine.play_sample_timed(id, 1.0, 0.0, HitStamps::default()));
    dev.step();
    let h = engine.hit_latency();
    assert_eq!((h.hits, h.keyed), (51, 50));
    let trace = engine.hit_trace_since(from);
    assert_eq!((trace.hits.len(), trace.unavailable), (50, 0));
    for hit in trace.hits {
        assert!(hit.stamps.input_qpc < hit.stamps.seen_qpc);
        assert!(hit.stamps.seen_qpc <= hit.queued_qpc && hit.queued_qpc <= hit.rendered_qpc);
        assert_eq!(hit.device_ns, 10_000_000);
    }
    assert_eq!((h.attempted_hitsounds, h.dropped_hitsounds()), (51, 0));
    // A plain one-shot (the metronome/UI shape) is not a gameplay hit sound: it neither attempts nor records.
    assert!(engine.play_sample_with(id, 1.0, 0.0));
    dev.step();
    let h = engine.hit_latency();
    assert_eq!((h.hits, h.attempted_hitsounds), (51, 51));
    // input is exactly seen - input: 2.5 ms (to the tick).
    assert!((h.input.mean_ms - 2.5).abs() < 0.001 && (h.input.max_ms - 2.5).abs() < 0.001, "{h:?}");
    // game: from `seen` 1.5 ms ago to the push, at least 1.5 ms.
    assert!(h.game.mean_ms >= 1.5 && h.game.mean_ms < 50.0, "{h:?}");
    // mix: the 2 ms sleep before the callback took the trigger.
    assert!(h.mix.mean_ms >= 1.9 && h.mix.mean_ms < 50.0, "{h:?}");
    assert!((h.device.mean_ms - delay_ms).abs() < 1e-3, "device {} want {delay_ms}", h.device.mean_ms);
    let sum = h.input.mean_ms + h.game.mean_ms + h.mix.mean_ms + h.device.mean_ms;
    assert!((sum - h.total.mean_ms).abs() < 0.001, "the parts add up to the total");
    assert!(h.total.p99_ms >= h.total.mean_ms * 0.99 && h.total.p99_ms <= h.total.max_ms + 1e-9);
    assert_eq!(h.mix_all.n, 51);
}

// ---- pitched one-shots ---------------------------------------------------------------

#[test]
fn a_pitched_one_shot_plays_at_the_ratio_in_pitch_and_length() {
    // 440 Hz, 0.5 s. Ratio 1.5: 660 Hz in a third less time; ratio 0.5: 220 Hz for twice as long.
    let (engine, mut dev) = fake(48_000, 480);
    let id = engine.load_sample(sine_loop_wav(48_000, 440.0, 24_000, 0.5)).unwrap();
    dev.step();
    for (ratio, hz, frames) in [(1.5f32, 660.0, 16_000usize), (0.5, 220.0, 48_000), (2.0, 880.0, 12_000)] {
        assert!(engine.play_sample_pitched(id, 1.0, 0.0, ratio));
        let out = left(&render(&mut dev, frames + 4_800));
        let sounding = out.iter().rposition(|s| s.abs() > 1e-4).unwrap() + 1;
        assert!(sounding.abs_diff(frames) <= 3, "ratio {ratio}: sounded for {sounding} frames, want {frames}");
        let got = measure_hz(&out[..frames - 50], 48_000);
        assert!((got - hz).abs() < hz * 0.002, "ratio {ratio}: {got} Hz, want {hz}");
        // the resampled sine is smooth across the 480-frame callbacks (no restart, no gap)
        let ideal = 0.5 * 2.0 * std::f32::consts::PI * hz as f32 / 48_000.0;
        // (the first frames and the last ones hold the sample edge, which bends the curve a little)
        let ms = max_step(&out[4..frames - 8]);
        assert!(ms < ideal * 1.02, "ratio {ratio}: steps {ms} vs {ideal}");
    }
    assert_eq!(engine.stats().active_voices, 0, "a finished pitched voice is dropped");
}

#[test]
fn ratio_one_is_the_plain_play_and_bad_ratios_are_clamped() {
    let sine = sine_loop_wav(48_000, 440.0, 4_800, 0.5);
    let plain = {
        let (engine, mut dev) = fake(48_000, 480);
        let id = engine.load_sample(sine.clone()).unwrap();
        engine.play_sample_with(id, 0.7, -0.3);
        render(&mut dev, 4_800)
    };
    let (engine, mut dev) = fake(48_000, 480);
    let id = engine.load_sample(sine).unwrap();
    engine.play_sample_pitched(id, 0.7, -0.3, 1.0);
    assert_eq!(render(&mut dev, 4_800), plain, "ratio 1.0 must be bit-identical to the plain play");
    // NaN and infinity play at 1.0; 0, negative and huge ratios are clamped to 0.25 and 4.0 (never a stuck voice)
    for (r, frames) in [(f32::NAN, 4_800usize), (0.0, 19_200), (-3.0, 19_200), (100.0, 1_200), (f32::INFINITY, 4_800)] {
        engine.play_sample_pitched(id, 1.0, 0.0, r);
        let out = left(&render(&mut dev, 20_000));
        let sounding = out.iter().rposition(|s| s.abs() > 1e-4).map_or(0, |p| p + 1);
        assert!(sounding.abs_diff(frames) <= 4, "ratio {r}: {sounding} frames, want {frames}");
    }
    assert!(!engine.play_sample_pitched(SampleId(77), 1.0, 0.0, 1.2));
}

#[test]
fn pitched_voices_replace_like_plain_ones_when_the_bank_is_full() {
    let (engine, mut dev) = fake(48_000, 480);
    let id = engine.load_sample_with_concurrency(const_wav(48_000, 48_000, 0.001), MAX_VOICES).unwrap();
    for i in 0..(64 + 10) {
        assert!(engine.play_sample_pitched(id, 1.0, 0.0, 0.9 + (i % 5) as f32 * 0.05));
    }
    dev.step();
    assert_eq!(engine.stats().active_voices, 64);
}

// ---- the music's levels ----------------------------------------------------------------

#[test]
fn music_levels_follow_the_playing_music_and_empty_when_it_stops() {
    let (engine, mut dev) = fake(48_000, 480);
    let mut lv = MusicLevels::default();
    engine.music_levels(&mut lv);
    assert!(!lv.active, "no music: Empty");
    // 48 kHz, 18.75 kHz/512 ... a sine exactly on bin 32 (3000 Hz), 0.5 left and 0.25 right
    let bin_hz = 48_000.0 / FFT_SIZE as f64;
    let hz = 32.0 * bin_hz;
    let music = wav(48_000, 2, Fmt::F32, 48_000, |i| {
        let v = (TAU * hz * i as f64 / 48_000.0).sin() as f32;
        vec![v * 0.5, v * 0.25]
    });
    engine.load_music(music).unwrap();
    for _ in 0..10 {
        dev.step();
    }
    engine.music_levels(&mut lv);
    assert!(!lv.active, "loaded but paused: Empty");
    engine.play();
    for _ in 0..10 {
        dev.step();
    }
    engine.music_levels(&mut lv);
    assert!(lv.active);
    assert!((lv.left - 0.5).abs() < 0.01 && (lv.right - 0.25).abs() < 0.01, "peaks {} {}", lv.left, lv.right);
    assert_eq!(lv.maximum(), lv.left);
    let top = lv.frequency.iter().enumerate().max_by(|a, b| a.1.total_cmp(b.1)).unwrap();
    assert_eq!(top.0, 32);
    assert!((top.1 - 0.375).abs() < 0.01, "mixed channels: (0.5 + 0.25) / 2, got {}", top.1);
    // the music volume does not change the levels (they are taken before it)
    engine.set_volumes(1.0, 0.0, 1.0);
    for _ in 0..10 {
        dev.step();
    }
    engine.music_levels(&mut lv);
    assert!((lv.left - 0.5).abs() < 0.01);
    engine.pause();
    dev.step();
    engine.music_levels(&mut lv);
    assert_eq!(lv, MusicLevels::default());
}

#[test]
fn a_watched_voice_reads_its_spectrum_at_the_mixer_position_and_zero_after_it_ends() {
    let (engine, mut dev) = fake(48_000, 480);
    let bin_hz = 48_000.0 / FFT_SIZE as f64;
    // 100 ms (4 800 frames) of a sine on bin 40, then 100 ms of one on bin 90, as one sample
    let (hz_a, hz_b) = (40.0 * bin_hz, 90.0 * bin_hz);
    let file = wav(48_000, 2, Fmt::F32, 9_600, |i| {
        let hz = if i < 4_800 { hz_a } else { hz_b };
        let v = (TAU * hz * i as f64 / 48_000.0).sin() as f32 * 0.5;
        vec![v, v]
    });
    let id = engine.load_sample(file).unwrap();
    let other = engine.load_sample(const_wav(48_000, 9_600, 0.3)).unwrap();
    let top = |lv: &MusicLevels| lv.frequency.iter().enumerate().max_by(|a, b| a.1.total_cmp(b.1)).map(|(k, v)| (k, *v)).unwrap();
    let mut lv = MusicLevels::default();
    engine.sample_levels(&mut lv);
    assert!(!lv.active, "nothing watched, nothing playing");
    engine.watch_sample(Some(id));
    dev.step();
    assert!(engine.play_sample_with(id, 0.2, 0.0));
    assert!(engine.play_sample_with(other, 1.0, 0.0));
    // 480-frame callbacks: after 6 of them the voice has played 2 880 frames (first callback starts it)
    for _ in 0..7 {
        dev.step();
    }
    engine.sample_levels(&mut lv);
    assert!(lv.active);
    let (k, v) = top(&lv);
    assert_eq!(k, 40, "first half");
    assert!((v - 0.5).abs() < 0.02, "level before the voice volume: {v}");
    assert!((lv.left - 0.5).abs() < 0.01, "peak {}", lv.left);
    for _ in 0..8 {
        dev.step();
    }
    engine.sample_levels(&mut lv);
    assert_eq!(top(&lv).0, 90, "second half: the levels follow the voice position");
    for _ in 0..8 {
        dev.step();
    }
    engine.sample_levels(&mut lv);
    assert_eq!(lv, MusicLevels::default(), "the voice ended");
    // another sample's voice is not tapped, and no watch reads empty
    assert!(engine.play_sample_with(other, 1.0, 0.0));
    dev.step();
    dev.step();
    engine.sample_levels(&mut lv);
    assert!(!lv.active);
    engine.watch_sample(None);
    assert!(engine.play_sample_with(id, 1.0, 0.0));
    dev.step();
    dev.step();
    engine.sample_levels(&mut lv);
    assert!(!lv.active);
}

// ---- windowed music: the same samples as a full load, through seeks, loops and rates ------------------------

/// Noise-like stereo (every frame different, so a wrong or missing frame shows).
fn noise_music(seconds: u32) -> Vec<u8> {
    wav(44_100, 2, Fmt::F32, 44_100 * seconds as usize, |i| {
        let h = |k: u64| {
            let mut x = (i as u64).wrapping_mul(0x9e37_79b9_7f4a_7c15).wrapping_add(k);
            x ^= x >> 29;
            x = x.wrapping_mul(0xbf58_476d_1ce4_e5b9);
            x ^= x >> 32;
            ((x & 0xffff) as f32 / 32768.0 - 1.0) * 0.5
        };
        vec![h(1), h(2)]
    })
}

fn settle_music(engine: &AudioEngine) {
    let buf = engine.lock().music.clone().expect("music loaded");
    let t = std::time::Instant::now();
    while !buf.settled() {
        assert!(t.elapsed() < Duration::from_secs(20), "the window did not fill");
        std::thread::sleep(Duration::from_millis(1));
    }
}

/// A track shorter than one chunk, and a zero-length (header-only) track, through the engine: load, play,
/// seek and loop restart. The empty file is a clear load error; the header-only one is silence. Neither
/// panics nor spins.
#[test]
fn short_and_empty_music_through_the_engine_loads_plays_seeks_and_loops() {
    // Resample mode: the pitch stretcher holds back tens of ms before it first sounds, which would hide
    // a 100-frame track (2 ms) entirely.
    let (engine, mut dev) = AudioEngine::new_fake(
        AudioConfig { speed_mode: SpeedMode::Resample, ..AudioConfig::default() },
        FakeDeviceConfig { sample_rate: 44_100, channels: 2, buffer_frames: 441, output_delay: Duration::from_millis(10) },
    );
    engine.load_music_streaming(const_wav(44_100, 4_800, 0.5), 0.0).unwrap();
    let done = wait_complete(&engine);
    assert!(done.complete && done.error.is_none() && done.frames == 4_800, "{done:?}");
    engine.play();
    let out = render(&mut dev, 4_800);
    assert!(out.iter().any(|&s| s.abs() > 0.01), "the 4800 frames sound");
    engine.seek(0.0); // loop restart
    let out = render(&mut dev, 4_800);
    assert!(out.iter().any(|&s| s.abs() > 0.01), "after the restart the 4800 frames sound again");

    let (engine, mut dev) = fake(44_100, 441);
    engine.load_music_streaming(wav(44_100, 2, Fmt::F32, 0, |_| vec![]), 0.0).unwrap();
    let done = wait_complete(&engine);
    assert!(done.complete && done.error.is_none() && done.frames == 0, "{done:?}");
    engine.play();
    assert!(render(&mut dev, 4_800).iter().all(|&s| s == 0.0), "a zero-length track is silent");
    engine.seek(1_000.0);
    assert!(render(&mut dev, 4_800).iter().all(|&s| s == 0.0));
    engine.seek(0.0);
    assert!(render(&mut dev, 4_800).iter().all(|&s| s == 0.0));
    assert!(engine.load_music_streaming(Vec::new(), 0.0).is_err(), "zero bytes is a load error");
}

fn resident_music_chunks(engine: &AudioEngine) -> usize {
    engine.lock().music.clone().expect("music loaded").resident_chunks()
}

#[test]
fn windowed_music_plays_the_same_samples_as_a_full_load_through_seeks_loops_and_rates() {
    let wavbytes = noise_music(70);
    for mode in [SpeedMode::PreservePitch, SpeedMode::Resample] {
        for load_start in [0.0, 40_000.0] {
            let cfg = AudioConfig { speed_mode: mode, ..AudioConfig::default() };
            let dev_cfg = FakeDeviceConfig { sample_rate: 48_000, channels: 2, buffer_frames: 480, output_delay: Duration::from_millis(10) };
            let (full, mut dev_full) = AudioEngine::new_fake(cfg.clone(), dev_cfg.clone());
            let (win, mut dev_win) = AudioEngine::new_fake(cfg, dev_cfg);
            full.load_music(wavbytes.clone()).unwrap();
            win.load_music_streaming(wavbytes.clone(), load_start).unwrap();
            let done = wait_complete(&win);
            assert!(done.complete && done.error.is_none());
            assert_eq!(done.frames, 44_100 * 70, "exact length once the first decode is over");

            let mut step = 0;
            let mut check = |what: &str, frames: usize, dev_full: &mut FakeAudioDevice, dev_win: &mut FakeAudioDevice| {
                let a = render(dev_full, frames);
                let b = render(dev_win, frames);
                step += 1;
                assert_eq!(a.len(), b.len());
                let first_diff = a.iter().zip(&b).position(|(x, y)| x.to_bits() != y.to_bits());
                if let Some(d) = first_diff {
                    eprintln!("first diff at {d}: full {:?} windowed {:?}; windowed zeros {}", &a[d..d + 4], &b[d..d + 4], b.iter().filter(|x| **x == 0.0).count());
                }
                assert_eq!(first_diff, None, "{mode:?} load_start={load_start} step {step} ({what}): output differs at sample {first_diff:?}");
                assert!(a.iter().any(|x| x.abs() > 0.01), "{what}: the test music is not silent");
            };
            let both = |f: &dyn Fn(&AudioEngine)| {
                f(&full);
                f(&win);
            };

            both(&|e| e.seek(0.0));
            both(&|e| e.play());
            // `prepare_seek` only guarantees the target's chunk and the next one; this render needs nearly
            // three chunks, and the fake device renders them in a tight loop with no pacing for the worker
            // to decode chunk 2 in (a real device gives it 0.7 s of playing time). Wait for the window.
            settle_music(&win);
            check("from the front", 48_000, &mut dev_full, &mut dev_win);
            // far forward, out of the window: the seek waits for the audio, which plays at once
            both(&|e| e.seek(35_000.0));
            check("far jump, played at once", 4_800, &mut dev_full, &mut dev_win);
            settle_music(&win);
            check("far jump, settled", 96_000, &mut dev_full, &mut dev_win);
            // a practice seek back inside the window (10 s behind is kept)
            both(&|e| e.seek(29_000.0));
            check("short seek back", 24_000, &mut dev_full, &mut dev_win);
            both(&|e| e.set_rate(1.5));
            // At 1.5x this render plays 1.5 s of music: past what the seek guaranteed, so wait for the
            // window ahead of the playhead (see "from the front").
            settle_music(&win);
            check("speed 1.5", 48_000, &mut dev_full, &mut dev_win);
            settle_music(&win);
            // back to near the start, outside the window of 38 s
            both(&|e| e.seek(12_000.0));
            check("far jump back at 1.5x", 4_800, &mut dev_full, &mut dev_win);
            settle_music(&win);
            check("settled at 1.5x", 48_000, &mut dev_full, &mut dev_win);
            both(&|e| e.set_rate(0.75));
            both(&|e| e.seek(66_000.0));
            // (the playhead moves when the sound thread has run once; a fake device runs only when it is asked to)
            check("seek near the end", 480, &mut dev_full, &mut dev_win);
            settle_music(&win);
            // to the end of the track (silence after it) at 0.75x
            check("to the end", 48_000 * 8, &mut dev_full, &mut dev_win);
            // a loop restart: the front, then the start of the load, then a section start
            both(&|e| e.set_rate(1.0));
            both(&|e| e.seek(0.0));
            check("loop restart at the front", 9_600, &mut dev_full, &mut dev_win);
            settle_music(&win);
            both(&|e| e.seek(load_start));
            check("restart at the load's start", 9_600, &mut dev_full, &mut dev_win);
            settle_music(&win);
            both(&|e| e.seek(50_000.0));
            check("section start", 9_600, &mut dev_full, &mut dev_win);
            settle_music(&win);
            // the memory is the window and a few pinned places, not the track: 70 s are 189 chunks of 0.37 s
            let held = resident_music_chunks(&win);
            assert!(held < 100, "{held} chunks held of the track's 189");
        }
    }
}

#[test]
fn a_windowed_preview_stretch_plays_like_the_segment_decode_through_a_loop() {
    let mp3 = data_file("gap_info_cbr.mp3");
    let seg = AudioEngine::decode_music_segment(mp3.clone(), true, 300.0, 3_600_000.0, &|| false).unwrap();
    let prev = AudioEngine::decode_music_preview(mp3, true, 300.0, 50.0, 3_600_000.0, &|| false).unwrap();
    let (a_engine, mut a_dev) = fake(44_100, 441);
    let (b_engine, mut b_dev) = fake(44_100, 441);
    a_engine.install_music(seg).unwrap();
    b_engine.install_music(prev).unwrap();
    assert!(wait_complete(&b_engine).complete);
    for e in [&a_engine, &b_engine] {
        e.seek(0.0);
        e.play();
    }
    let a = render(&mut a_dev, 22_000);
    let b = render(&mut b_dev, 22_000);
    assert_eq!(a, b);
    // the menu loops the preview: seek to 0 again and again
    for _ in 0..3 {
        for e in [&a_engine, &b_engine] {
            e.seek(0.0);
        }
        let a = render(&mut a_dev, 4_410);
        let b = render(&mut b_dev, 4_410);
        assert_eq!(a, b);
        assert!(a.iter().any(|x| x.abs() > 0.01));
    }
}

#[test]
fn hit_sounds_do_not_depend_on_the_device_block_size() {
    // A 4 ms device period (192 frames) must give the same samples as a 100 ms one: no artefact at block edges,
    // with and without resampling (a 250 Hz buzz at a 192-frame period was reported; it is not the mixer).
    for rate in [48_000u32, 44_100] {
        let mut outs = Vec::new();
        for block in [192u32, 4_800] {
            let (engine, mut dev) = fake(48_000, block);
            let id = engine.load_sample(sine_loop_wav(rate, 1000.0, rate as usize, 0.5)).unwrap();
            engine.play_sample(id, 1.0);
            outs.push(left(&render(&mut dev, 38_400))[..38_400].to_vec());
        }
        let d = outs[0].iter().zip(&outs[1]).map(|(a, b)| (a - b).abs()).fold(0.0f32, f32::max);
        assert_eq!(d, 0.0, "source rate {rate}: blocks of 192 and 4800 frames differ by {d}");
    }
}
