use super::*;

const SR: u32 = 48_000;

fn sine(freq: f64, secs: f64, amp: f32) -> Vec<f32> {
    let n = (secs * SR as f64) as usize;
    (0..n)
        .map(|i| amp * (2.0 * PI * freq * i as f64 / SR as f64).sin() as f32)
        .collect()
}

fn to_stereo(m: &[f32]) -> Vec<f32> {
    m.iter().flat_map(|&v| [v, v]).collect()
}

/// Source that hands out `data` (interleaved) and reports its own position.
struct Src<'a> {
    data: &'a [f32],
    ch: usize,
    pos: usize, // frames
}

impl Src<'_> {
    fn read(&mut self, buf: &mut [f32]) -> usize {
        let want = buf.len() / self.ch;
        let have = self.data.len() / self.ch - self.pos;
        let n = want.min(have);
        buf[..n * self.ch].copy_from_slice(&self.data[self.pos * self.ch..(self.pos + n) * self.ch]);
        self.pos += n;
        n
    }
}

/// Runs the stretcher in `block`-frame blocks until `n_out` frames are made.
/// Returns output and the total consumed (summed from return values).
fn run(st: &mut Stretcher, input: &[f32], ch: usize, n_out: usize, block: usize) -> (Vec<f32>, usize) {
    let mut src = Src { data: input, ch, pos: 0 };
    let mut out = vec![0.0f32; n_out * ch];
    let mut consumed = 0;
    let mut f = 0;
    while f < n_out {
        let b = block.min(n_out - f);
        consumed += st.process(&mut |buf| src.read(buf), &mut out[f * ch..(f + b) * ch]);
        f += b;
    }
    assert_eq!(consumed, src.pos, "return values must match what the source gave");
    (out, consumed)
}

/// Frequency from positive-going zero crossings, with sub-sample interpolation.
fn crossing_freq(x: &[f32]) -> f64 {
    let mut first = None;
    let mut last = 0.0;
    let mut count = 0usize;
    for i in 1..x.len() {
        if x[i - 1] < 0.0 && x[i] >= 0.0 {
            let t = i as f64 - 1.0 + (-x[i - 1] as f64) / (x[i] as f64 - x[i - 1] as f64);
            if first.is_none() {
                first = Some(t);
            }
            last = t;
            count += 1;
        }
    }
    (count as f64 - 1.0) * SR as f64 / (last - first.unwrap())
}

#[test]
fn sine_keeps_frequency_and_length() {
    for &rate in &[0.5, 0.75, 1.5, 2.0] {
        for &freq in &[110.0, 440.0, 3000.0] {
            let input = to_stereo(&sine(freq, 6.0, 0.5));
            let n_out = (3.0 / rate * SR as f64) as usize; // input used: 3 s
            let mut st = Stretcher::new(SR, 2);
            st.set_rate(rate);
            let (out, consumed) = run(&mut st, &input, 2, n_out, 480);
            // Frequency, skipping the first and last 0.25 s.
            let left: Vec<f32> = out.chunks(2).map(|f| f[0]).collect();
            let s = SR as usize / 4;
            let f = crossing_freq(&left[s..left.len() - s]);
            let err = (f / freq - 1.0).abs();
            assert!(err < 0.01, "rate {rate} freq {freq}: measured {f}, err {err}");
            // Length: music position heard vs frames of output, within one block.
            let heard = st.source_position();
            let expect = n_out as f64 * rate;
            assert!(
                (heard - expect).abs() < 480.0 * rate + 1.0,
                "rate {rate}: music position {heard} vs expected {expect}"
            );
            assert!(consumed as f64 >= heard);
            assert!(
                consumed as f64 - heard <= st.latency_frames() as f64,
                "read-ahead {} exceeds latency bound {}",
                consumed as f64 - heard,
                st.latency_frames()
            );
        }
    }
}

#[test]
fn rate_one_is_bit_exact() {
    let mut input = to_stereo(&sine(440.0, 1.0, 0.7));
    for (i, v) in input.iter_mut().enumerate() {
        *v += 0.1 * ((i * 7919 % 1000) as f32 / 1000.0 - 0.5);
    }
    let mut st = Stretcher::new(SR, 2);
    st.set_rate(1.0);
    let n_out = 40_000;
    let (out, _) = run(&mut st, &input, 2, n_out, 333);
    for i in 0..n_out * 2 {
        assert_eq!(out[i], input[i], "sample {i}");
    }
}

#[test]
fn consumed_count_adds_up_over_long_run() {
    let input = to_stereo(&sine(220.0, 30.0, 0.3));
    let mut st = Stretcher::new(SR, 2);
    let mut src = Src { data: &input, ch: 2, pos: 0 };
    let mut out = vec![0.0f32; 2 * 477];
    let mut sum = 0usize;
    for blk in 0..2000 {
        st.set_rate(0.4 + (blk % 17) as f64 * 0.13);
        sum += st.process(&mut |b| src.read(b), &mut out);
        assert_eq!(sum, src.pos, "block {blk}");
        assert_eq!(sum as u64, st.consumed_total());
    }
    // Source position stays within the read-ahead bound all along.
    assert!(st.source_position() <= sum as f64);
    assert!(sum as f64 - st.source_position() <= st.latency_frames() as f64);
}

#[test]
fn rate_change_has_no_click() {
    let input = to_stereo(&sine(300.0, 20.0, 0.5));
    let mut st = Stretcher::new(SR, 2);
    let mut src = Src { data: &input, ch: 2, pos: 0 };
    let mut out = vec![0.0f32; 2 * 480];
    let mut all = Vec::new();
    for blk in 0..800 {
        // Jump the rate hard every 50 blocks.
        st.set_rate(if (blk / 50) % 2 == 0 { 0.6 } else { 1.8 });
        st.process(&mut |b| src.read(b), &mut out);
        all.extend(out.chunks(2).map(|f| f[0]));
    }
    // A 300 Hz sine of amplitude 0.5 never moves more than this per sample.
    let max_step = 0.5 * 2.0 * PI as f32 * 300.0 / SR as f32;
    let worst = all[2000..]
        .windows(2)
        .map(|w| (w[1] - w[0]).abs())
        .fold(0.0f32, f32::max);
    assert!(worst < 2.0 * max_step, "largest step {worst}, sine allows {max_step}");
}

#[test]
fn reset_leaves_no_sound() {
    let loud = to_stereo(&sine(1000.0, 3.0, 0.9));
    let mut st = Stretcher::new(SR, 2);
    st.set_rate(0.7);
    let mut src = Src { data: &loud, ch: 2, pos: 0 };
    let mut out = vec![0.0f32; 2 * 480];
    for _ in 0..20 {
        st.process(&mut |b| src.read(b), &mut out);
    }
    st.reset();
    assert_eq!(st.consumed_total(), 0);
    let silence = vec![0.0f32; 2 * SR as usize];
    let (out, _) = run(&mut st, &silence, 2, 24_000, 480);
    assert!(out.iter().all(|&v| v == 0.0), "sound survived reset");
}

#[test]
fn clicks_land_at_stretched_times() {
    // A click every 250 ms: a 2 ms Hann-shaped burst of a 2 kHz tone.
    let secs = 8.0;
    let n = (secs * SR as f64) as usize;
    let mut m = vec![0.0f32; n];
    let burst = (0.002 * SR as f64) as usize;
    let times: Vec<f64> = (1..30).map(|k| 0.2531 * k as f64 + 0.0123).collect();
    for &t in &times {
        let s = (t * SR as f64) as usize;
        for i in 0..burst {
            let w = 0.5 * (1.0 - (2.0 * PI * i as f64 / burst as f64).cos());
            m[s + i] += (0.8 * w * (2.0 * PI * 2000.0 * i as f64 / SR as f64).sin()) as f32;
        }
    }
    let input = to_stereo(&m);
    for &rate in &[0.5, 0.75, 1.5, 2.0] {
        let n_out = (6.0 / rate * SR as f64) as usize;
        let mut st = Stretcher::new(SR, 2);
        st.set_rate(rate);
        let (out, _) = run(&mut st, &input, 2, n_out, 480);
        let mono: Vec<f32> = out.chunks(2).map(|f| f[0]).collect();
        let mut worst = 0.0f64;
        let mut checked = 0;
        for &t in &times {
            let expect = (t + burst as f64 / 2.0 / SR as f64) / rate; // seconds in output
            if expect < 0.3 || expect > 6.0 / rate - 0.3 {
                continue;
            }
            // Energy centroid within +/- 60 ms of the expected time.
            let c = (expect * SR as f64) as usize;
            let (a, b) = (c - 2880, c + 2880);
            let (mut sw, mut s) = (0.0f64, 0.0f64);
            for (i, &v) in mono.iter().enumerate().take(b).skip(a) {
                let e = (v as f64).powi(2);
                sw += e * i as f64;
                s += e;
            }
            assert!(s > 0.0, "rate {rate}: click at {t} vanished");
            let centroid = sw / s / SR as f64;
            let err = (centroid - expect).abs();
            worst = worst.max(err);
            checked += 1;
        }
        assert!(checked > 10);
        eprintln!("rate {rate}: worst click centroid error {:.2} ms", worst * 1000.0);
        assert!(worst < 0.005, "rate {rate}: click timing error {} ms", worst * 1000.0);
    }
}

#[test]
fn mono_and_odd_block_sizes_work() {
    let input = sine(500.0, 4.0, 0.4);
    let mut st = Stretcher::new(SR, 1);
    st.set_rate(1.25);
    let (out, _) = run(&mut st, &input, 1, 60_000, 1);
    let f = crossing_freq(&out[10_000..50_000]);
    assert!((f / 500.0 - 1.0).abs() < 0.01, "{f}");
}

#[test]
fn end_of_music_gives_silence_and_counts_only_real_frames() {
    let input = to_stereo(&sine(440.0, 0.5, 0.5));
    let mut st = Stretcher::new(SR, 2);
    st.set_rate(1.5);
    let (out, consumed) = run(&mut st, &input, 2, 80_000, 480);
    assert_eq!(consumed, input.len() / 2);
    assert!(out[2 * 70_000..].iter().all(|&v| v == 0.0));
}

#[test]
fn rate_is_clamped() {
    let mut st = Stretcher::new(SR, 2);
    st.set_rate(10.0);
    assert_eq!(st.rate(), MAX_RATE);
    st.set_rate(0.0);
    assert_eq!(st.rate(), MIN_RATE);
    st.set_rate(f64::NAN);
    assert_eq!(st.rate(), MIN_RATE);
}
