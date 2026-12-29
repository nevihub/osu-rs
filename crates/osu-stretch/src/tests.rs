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
fn overlap_fades_each_interleaved_channel_with_the_same_frame_weight() {
    for channels in [1, 2, 3, 6] {
        let mut st = Stretcher::new(44_100, channels);
        let hop = st.hop_frames();
        let input = (0..2 * hop * channels)
            .map(|i| (i as f32 - 250.0) / 4096.0)
            .collect::<Vec<_>>();
        let mut out = vec![0.0; hop * channels];
        let (first, second) = input.split_at(hop * channels);
        let mut pos = 0;
        st.process(&mut |buf| {
            buf.copy_from_slice(&input[pos..pos + buf.len()]);
            pos += buf.len();
            buf.len() / channels
        }, &mut out);
        assert_eq!(out, first);
        for (i, &sample) in second.iter().enumerate() {
            assert_eq!(st.tail[i], (1.0 - st.rise[i / channels]) * sample);
        }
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

// ---- Sharp hits (transient handling) -----------------------------------------

/// Silence with a 5-frame click (0.8, both channels) centred on frame `k * period`.
fn click_input(secs: f64, period: usize) -> Vec<f32> {
    let n = (secs * SR as f64) as usize;
    let mut m = vec![0.0f32; n];
    let mut k = 1;
    while k * period + 3 < n {
        for j in 0..5 {
            m[k * period - 2 + j] = 0.8;
        }
        k += 1;
    }
    to_stereo(&m)
}

#[derive(Default, Debug)]
struct ClickStats {
    errors_ms: Vec<f64>,
    dropped: usize,
    doubled: usize,
}

impl ClickStats {
    fn mean(&self) -> f64 {
        self.errors_ms.iter().sum::<f64>() / self.errors_ms.len() as f64
    }
    fn worst(&self) -> f64 {
        self.errors_ms.iter().fold(0.0f64, |a, &e| a.max(e.abs()))
    }
}

/// Where each input click (centre `k * period`) comes out: its energy centroid
/// against the straight line `output = input / rate`, whether any is missing,
/// whether any has a second peak (>= 20 % of the main one, >= 2 ms away).
fn click_stats(out_l: &[f32], rate: f64, period: usize, first_s: f64, last_s: f64) -> ClickStats {
    let n = out_l.len();
    let mut pre = vec![0.0f64; n + 1];
    for i in 0..n {
        pre[i + 1] = pre[i] + f64::from(out_l[i]).powi(2);
    }
    let w = 48usize; // 1 ms boxcar
    let smv: Vec<f64> = (0..n).map(|i| pre[(i + w).min(n)] - pre[i]).collect();
    let sm = |i: usize| smv[i];
    let mut st = ClickStats::default();
    let mut k = 1usize;
    loop {
        let exp = (k * period) as f64 + 0.5;
        let exp_out = exp / rate;
        k += 1;
        if exp_out / (SR as f64) < first_s {
            continue;
        }
        if exp_out / (SR as f64) > last_s {
            break;
        }
        let c = exp_out as usize;
        let (lo, hi) = (c - 1920, (c + 1920).min(n - w));
        let (mut best, mut at) = (0.0, lo);
        for i in lo..hi {
            if sm(i) > best {
                best = sm(i);
                at = i;
            }
        }
        if best < 0.05 {
            st.dropped += 1;
            continue;
        }
        let echo = (lo..hi).any(|j| {
            sm(j) >= 0.2 * best
                && j.abs_diff(at) >= 96
                && (j.saturating_sub(96)..=(j + 96).min(n - w)).all(|q| sm(q) <= sm(j))
        });
        if echo {
            st.doubled += 1;
        }
        let (mut num, mut den) = (0.0, 0.0);
        for (j, &x) in out_l.iter().enumerate().take(c + 1920).skip(c - 1920) {
            let v = f64::from(x).powi(2);
            num += v * (j as f64 + 0.5);
            den += v;
        }
        st.errors_ms.push((num / den - exp_out) / SR as f64 * 1000.0);
    }
    st
}

fn left(out: &[f32]) -> Vec<f32> {
    out.chunks(2).map(|f| f[0]).collect()
}

#[test]
fn clicks_come_out_once_and_on_time() {
    // Several click spacings so the clicks fall on every part of a hop and a window.
    let periods = [11_025usize, 10_465, 10_000, 9_871, 12_347];
    for &rate in &[0.5, 0.75, 1.25, 1.5, 2.0] {
        let mut all = ClickStats::default();
        for &period in &periods {
            let input = click_input(11.0, period);
            let n_out = (9.0 / rate * SR as f64) as usize;
            let mut st = Stretcher::new(SR, 2);
            st.set_rate(rate);
            let (out, _) = run(&mut st, &input, 2, n_out, 480);
            let s = click_stats(&left(&out), rate, period, 1.5, 8.0 / rate);
            all.dropped += s.dropped;
            all.doubled += s.doubled;
            all.errors_ms.extend(s.errors_ms);
        }
        eprintln!(
            "CLICKS rate {rate}: {} clicks, mean {:+.3} ms, worst {:.3} ms, dropped {}, doubled {}",
            all.errors_ms.len() + all.dropped,
            all.mean(),
            all.worst(),
            all.dropped,
            all.doubled
        );
        assert!(all.errors_ms.len() > 100, "too few clicks measured");
        assert_eq!(all.dropped, 0, "rate {rate}: clicks lost");
        assert_eq!(all.doubled, 0, "rate {rate}: clicks doubled");
        assert!(all.mean().abs() <= 0.5, "rate {rate}: mean error {} ms", all.mean());
        assert!(all.worst() <= 2.0, "rate {rate}: worst error {} ms", all.worst());
    }
}

#[test]
fn clicks_without_transient_handling_are_damaged() {
    // The same test with the handling switched off must show the old faults,
    // so the test above is known to be able to fail.
    let input = click_input(11.0, 10_000);
    let mut bad = 0;
    for &rate in &[0.5, 2.0] {
        let n_out = (9.0 / rate * SR as f64) as usize;
        let mut st = Stretcher::new(SR, 2);
        st.set_transients(false);
        st.set_rate(rate);
        let (out, _) = run(&mut st, &input, 2, n_out, 480);
        let s = click_stats(&left(&out), rate, 10_000, 1.5, 8.0 / rate);
        bad += s.dropped + s.doubled;
    }
    assert!(bad > 10, "expected the old faults without transient handling, got {bad}");
}

#[test]
fn rate_one_with_clicks_is_still_bit_exact() {
    let input = click_input(4.0, 9_871);
    let mut st = Stretcher::new(SR, 2);
    let (out, _) = run(&mut st, &input, 2, 100_000, 333);
    assert_eq!(&out[..], &input[..200_000]);
}

/// Tone plus clicks against the same tone alone through the same stretcher.
#[test]
fn tone_stays_steady_around_clicks() {
    for &(freq, rate) in &[(220.0, 0.5), (220.0, 0.75), (220.0, 1.25), (440.0, 1.5), (220.0, 2.0), (1000.0, 0.75), (1000.0, 1.5)] {
        let tone = sine(freq, 8.0, 0.2);
        let period = 10_465usize;
        let mut mixed = tone.clone();
        let mut k = 1;
        while k * period + 3 < mixed.len() {
            for j in 0..5 {
                mixed[k * period - 2 + j] += 0.7;
            }
            k += 1;
        }
        let n_out = (6.0 / rate * SR as f64) as usize;
        let mut a = Stretcher::new(SR, 2);
        a.set_rate(rate);
        let (control, _) = run(&mut a, &to_stereo(&tone), 2, n_out, 480);
        let mut b = Stretcher::new(SR, 2);
        b.set_rate(rate);
        let (out, _) = run(&mut b, &to_stereo(&mixed), 2, n_out, 480);
        let (control, out) = (left(&control), left(&out));
        // Silence a +-0.7 ms zone around every click in both, then compare.
        let mut zone = vec![false; out.len()];
        let mut j = 1;
        loop {
            let c = ((j * period) as f64 / rate) as usize;
            if c + 40 >= out.len() {
                break;
            }
            for z in &mut zone[c - 34..c + 34] {
                *z = true;
            }
            j += 1;
        }
        let (mut worst_db, mut worst_step) = (0.0f64, 0.0f32);
        let tone_step = 0.2 * 2.0 * PI as f32 * freq as f32 / SR as f32;
        let win = 240; // 5 ms
        let first = 6000;
        let mut i = first;
        while i + win < out.len() - 6000 {
            let (mut eo, mut ec) = (0.0f64, 0.0f64);
            for q in i..i + win {
                if !zone[q] {
                    eo += f64::from(out[q]).powi(2);
                    ec += f64::from(control[q]).powi(2);
                }
            }
            if ec > 0.0 {
                worst_db = worst_db.max((10.0 * (eo / ec).log10()).abs());
            }
            i += 48;
        }
        for q in first..out.len() - 6000 {
            if !zone[q] && !zone[q + 1] {
                worst_step = worst_step.max((out[q + 1] - out[q]).abs());
            }
        }
        eprintln!("TONE {freq} Hz rate {rate}: worst level change {worst_db:.2} dB, worst step {:.4} (tone allows {:.4})", worst_step, tone_step);
        assert!(worst_db < 1.0, "{freq} Hz rate {rate}: level moved {worst_db} dB");
        assert!(worst_step < 1.5 * tone_step + 0.002, "{freq} Hz rate {rate}: a click at a join, step {worst_step}");
    }
}

#[test]
fn heard_position_follows_the_sound() {
    let input = to_stereo(&sine(300.0, 6.0, 0.4));
    for &rate in &[0.6, 1.0, 1.7] {
        let mut st = Stretcher::new(SR, 2);
        st.set_rate(rate);
        assert_eq!(st.heard_position(), 0.0);
        let mut src = Src { data: &input, ch: 2, pos: 0 };
        let mut out = vec![0.0f32; 2 * 100];
        let mut total = 0usize;
        for _ in 0..400 {
            st.process(&mut |b| src.read(b), &mut out);
            total += 100;
            let heard = st.heard_position();
            let line = st.straight_position();
            // Inside one block both stay near the straight line.
            assert!((heard - total as f64 * rate).abs() < 0.015 * SR as f64, "rate {rate}: heard {heard} at {total}");
            assert!((line - total as f64 * rate).abs() < 0.012 * SR as f64 * rate.max(1.0), "rate {rate}: line {line} at {total}");
            assert!((heard + 1.0 - st.source_position()).abs() < 0.012 * SR as f64 * (1.0 + 1.0 / rate), "heard and playhead apart");
        }
    }
    assert_eq!(Stretcher::new(SR, 2).hop_frames(), 480);
}

/// A loud tone under the clicks: the hit may not land on the tone's peaks and
/// push the output past what the input held, and the tone may not drop out.
#[test]
fn loud_sound_under_clicks_does_not_overshoot_or_drop_out() {
    for &rate in &[0.5, 0.75, 1.5, 2.0] {
        let tone = sine(330.0, 8.0, 0.6);
        let period = 10_465usize;
        let mut mixed = tone.clone();
        let mut k = 1;
        while k * period + 3 < mixed.len() {
            for j in 0..5 {
                mixed[k * period - 2 + j] += 0.4;
            }
            k += 1;
        }
        let peak_in = mixed.iter().fold(0.0f32, |m, v| m.max(v.abs()));
        let n_out = (6.0 / rate * SR as f64) as usize;
        let mut st = Stretcher::new(SR, 2);
        st.set_rate(rate);
        let (out, _) = run(&mut st, &to_stereo(&mixed), 2, n_out, 480);
        let out = left(&out);
        let peak = out[6000..].iter().fold(0.0f32, |m, v| m.max(v.abs()));
        assert!(peak <= peak_in * 1.02, "rate {rate}: output peak {peak} above input peak {peak_in}");
        // 5 ms windows of the output hold at least a third of the tone's power.
        let want = 0.6f64 * 0.6 / 2.0;
        let mut i = 6000;
        let mut worst = f64::INFINITY;
        while i + 240 < out.len() - 6000 {
            let e: f64 = out[i..i + 240].iter().map(|&v| f64::from(v).powi(2)).sum::<f64>() / 240.0;
            worst = worst.min(e / want);
            i += 48;
        }
        eprintln!("LOUD rate {rate}: peak {peak:.3} (input {peak_in:.3}), weakest 5 ms window {worst:.2} of the tone power");
        assert!(worst > 0.33, "rate {rate}: tone dropped to {worst}");
    }
}

// ---- No allocation in `process` ----------------------------------------------

mod alloc_count {
    use std::alloc::{GlobalAlloc, Layout, System};
    use std::cell::Cell;
    use std::sync::atomic::{AtomicUsize, Ordering};

    pub static COUNT: AtomicUsize = AtomicUsize::new(0);
    thread_local! { pub static ARMED: Cell<bool> = const { Cell::new(false) }; }

    pub struct Counting;
    // SAFETY: forwards every allocation to the system allocator unchanged and only bumps a counter while armed.
    unsafe impl GlobalAlloc for Counting {
        unsafe fn alloc(&self, l: Layout) -> *mut u8 {
            if ARMED.with(Cell::get) {
                COUNT.fetch_add(1, Ordering::SeqCst);
            }
            // SAFETY: the caller upholds `GlobalAlloc::alloc`'s contract; forward the request unchanged.
            unsafe { System.alloc(l) }
        }
        unsafe fn dealloc(&self, p: *mut u8, l: Layout) {
            // SAFETY: the caller passes a live allocation from this allocator for `l`; forward the free unchanged.
            unsafe { System.dealloc(p, l) }
        }
        unsafe fn realloc(&self, p: *mut u8, l: Layout, n: usize) -> *mut u8 {
            if ARMED.with(Cell::get) {
                COUNT.fetch_add(1, Ordering::SeqCst);
            }
            // SAFETY: the caller upholds `GlobalAlloc::realloc`'s contract; forward the resize unchanged.
            unsafe { System.realloc(p, l, n) }
        }
    }
}

#[global_allocator]
static COUNTING: alloc_count::Counting = alloc_count::Counting;

#[test]
fn process_does_not_allocate() {
    use std::sync::atomic::Ordering;
    let mut m = sine(200.0, 8.0, 0.2);
    let mut k = 1;
    while k * 10_465 + 3 < m.len() {
        for j in 0..5 {
            m[k * 10_465 - 2 + j] += 0.7;
        }
        k += 1;
    }
    let input = to_stereo(&m);
    let mut st = Stretcher::new(SR, 2);
    let mut src = Src { data: &input, ch: 2, pos: 0 };
    let mut out = vec![0.0f32; 2 * 480];
    alloc_count::COUNT.store(0, Ordering::SeqCst);
    alloc_count::ARMED.with(|a| a.set(true));
    for blk in 0..600 {
        st.set_rate([0.5, 0.75, 1.0, 1.5, 2.0][blk / 120]);
        st.process(&mut |b| src.read(b), &mut out);
        let _ = (st.heard_position(), st.straight_position());
    }
    st.reset();
    alloc_count::ARMED.with(|a| a.set(false));
    assert_eq!(alloc_count::COUNT.load(Ordering::SeqCst), 0, "process allocated");
}

#[test]
fn sample_rates_8_44k_96k_192k_and_mid_hole_disable_work() {
    for &sr in &[192_000u32, 96_000, 44_100, 8_000] {
        // 1. Place a loud onset right before the end of hop 0's read (`win = 2 * hop`)
        //    so at 192 kHz `open_hole` opens with fewer than `rout` frames filled, then
        //    switch rate to 1.0 or transients off while the hole is open.
        for disable_via_rate in [true, false] {
            let mut st = Stretcher::new(sr, 2);
            st.set_rate(1.5);
            let win = 2 * st.hop_frames();
            let n = sr as usize;
            let mut mono = vec![0.0f32; n];
            // Dense noise before a loud kick so `duck == true`.
            let mut rng = 0x1234_5678u32;
            for s in &mut mono {
                rng = rng.wrapping_mul(1664525).wrapping_add(1013904223);
                *s = ((rng >> 16) as f32 / 32768.0 - 1.0) * 0.02;
            }
            // Test both `win - 55` (hits the old hard-coded 48-frame wait at 192 kHz)
            // and `win - (sr/1000 + 8)` (hits an open hole at every sample rate).
            for onset in [win.saturating_sub(55), win.saturating_sub(sr as usize / 1000 + 8)] {
                if onset <= st.ls + st.ll + st.pre {
                    continue;
                }
                let mut m = mono.clone();
                for j in 0..(sr as usize / 2000).max(4) {
                    if onset + j < m.len() {
                        m[onset + j] += 0.9;
                    }
                }
                let input = to_stereo(&m);
                let mut st = Stretcher::new(sr, 2);
                st.set_rate(1.5);
                let mut src = Src { data: &input, ch: 2, pos: 0 };
                let mut out = vec![0.0f32; 2 * st.hop_frames()];
                st.process(&mut |b| src.read(b), &mut out);
                if disable_via_rate {
                    st.set_rate(1.0);
                } else {
                    st.set_transients(false);
                }
                for _ in 0..8 {
                    st.process(&mut |b| src.read(b), &mut out);
                    assert!(out.iter().all(|v| v.is_finite()));
                }
            }
        }

        // 2. Tone + clicks at each sample rate: verify `judge_hole` fits the continuation
        //    (doesn't always bail out due to hard-coded 48-frame wait).
        let secs = 2.0;
        let n = (secs * sr as f64) as usize;
        let period = (sr as f64 * 0.05) as usize; // click every 50 ms
        let mut mono = vec![0.0f32; n];
        for (i, s) in mono.iter_mut().enumerate() {
            *s = 0.15 * (2.0 * PI * 300.0 * i as f64 / sr as f64).sin() as f32;
        }
        let mut k = 1;
        while k * period + 5 < n {
            for j in 0..5 {
                mono[k * period + j] += 0.7;
            }
            k += 1;
        }
        let input = to_stereo(&mono);
        let mut st = Stretcher::new(sr, 2);
        st.set_rate(1.5);
        let mut src = Src { data: &input, ch: 2, pos: 0 };
        let hop = st.hop_frames();
        let mut out = vec![0.0f32; hop * 2];
        let mut saw_non_duck = false;
        for _ in 0..60 {
            st.process(&mut |b| src.read(b), &mut out);
            if st.segs.iter().any(|g| g.used && !g.duck) {
                saw_non_duck = true;
            }
        }
        assert!(
            saw_non_duck,
            "sr {sr}: steady tone + click never judged as non-ducking (judge_hole failed)"
        );
    }
}

#[test]
fn output_follows_straight_position_after_rate_steps() {
    let scale = 1e-7f64;
    let secs = 12.0;
    let n = (secs * SR as f64) as usize;
    let input: Vec<f32> = (0..n)
        .flat_map(|i| {
            let v = (i as f64 * scale) as f32;
            [v, v]
        })
        .collect();

    let measure_fresh = |rate: f64| -> f64 {
        let mut st = Stretcher::new(SR, 2);
        st.set_rate(rate);
        let mut src = Src { data: &input, ch: 2, pos: 0 };
        let mut out = vec![0.0f32; 2];
        let mut max_ms = 0.0f64;
        for f in 0..(SR as usize / 2) {
            st.process(&mut |b| src.read(b), &mut out);
            if f >= st.hop_frames() * 2 {
                let actual = f64::from(out[0]) / scale;
                let err_ms = (actual - st.straight_position()).abs() / f64::from(SR) * 1000.0;
                max_ms = max_ms.max(err_ms);
            }
        }
        max_ms
    };

    let fresh_025 = measure_fresh(0.25);
    let fresh_300 = measure_fresh(3.0);
    let fresh_050 = measure_fresh(0.5);
    let fresh_100 = measure_fresh(1.0);
    let fresh_101 = measure_fresh(1.01);
    eprintln!(
        "FRESH bounds (ms): 0.25={fresh_025:.2}, 0.50={fresh_050:.2}, 1.00={fresh_100:.2}, 1.01={fresh_101:.2}, 3.00={fresh_300:.2}"
    );

    let mut st = Stretcher::new(SR, 2);
    let mut src = Src { data: &input, ch: 2, pos: 0 };
    let mut out = vec![0.0f32; 2];
    let steps = [
        (3.0, fresh_300),
        (0.25, fresh_025),
        (3.0, fresh_300),
        (1.0, fresh_100),
        (3.0, fresh_300),
        (1.01, fresh_101),
        (0.25, fresh_025),
        (0.5, fresh_050),
    ];
    for &(rate, fresh_bound) in &steps {
        st.set_rate(rate);
        let mut max_ms = 0.0f64;
        let settle = st.hop_frames() * 2;
        for f in 0..(SR as usize / 4) {
            st.process(&mut |b| src.read(b), &mut out);
            if f >= settle {
                let actual = f64::from(out[0]) / scale;
                let err_ms = (actual - st.straight_position()).abs() / f64::from(SR) * 1000.0;
                max_ms = max_ms.max(err_ms);
            }
        }
        let limit = fresh_bound + 0.5;
        eprintln!("STEP to rate {rate}: max |actual - straight| = {max_ms:.2} ms (limit {limit:.2} ms)");
        assert!(
            max_ms <= limit,
            "after stepping to rate {rate}, output is {max_ms:.2} ms off straight_position (fresh bound {fresh_bound:.2} ms)"
        );
    }
}

#[test]
fn switch_from_stretched_to_exact_does_not_jump_positions() {
    let n = 12 * SR as usize;
    let input: Vec<f32> = (0..n)
        .flat_map(|i| {
            let v = 0.3 * (2.0 * PI * 220.0 * i as f64 / SR as f64).sin() as f32 + 0.1 * ((i * 7919) % 101) as f32 / 101.0;
            [v, v]
        })
        .collect();
    for rate in [0.5, 0.8, 1.3, 2.0] {
        let mut st = Stretcher::new(SR, 2);
        let mut src = Src { data: &input, ch: 2, pos: 0 };
        let mut out = vec![0.0f32; 2];
        st.set_rate(rate);
        for _ in 0..SR as usize / 2 {
            st.process(&mut |b| src.read(b), &mut out);
        }
        st.set_rate(1.0);
        let (mut ps, mut ph) = (st.straight_position(), st.heard_position());
        let (mut worst_s, mut worst_h) = (0.0f64, 0.0f64);
        for _ in 0..SR as usize / 4 {
            st.process(&mut |b| src.read(b), &mut out);
            let (s, h) = (st.straight_position(), st.heard_position());
            // The rest of the old block still moves at the old rate; after that it moves at 1.0 (slewed for a block).
            let d = s - ps;
            worst_s = worst_s.max((d - 1.0).abs().min((d - rate).abs()));
            let d = h - ph;
            worst_h = worst_h.max((d - 1.0).abs().min((d - rate).abs()));
            ps = s;
            ph = h;
        }
        // One output frame moves a position by about one frame; a jump is of the order of the splice search (192 frames).
        assert!(worst_s < 0.75, "rate {rate}: straight_position jumped by {worst_s} frames");
        assert!(worst_h < 1.5, "rate {rate}: heard_position jumped by {worst_h} frames");
    }
}

#[test]
fn heard_position_tracks_the_straight_line_across_rate_jumps() {
    // Ramp input: value = frame / 4e6, so the output value reads the heard position.
    struct Src { next: usize, total: usize }
    let mut st = Stretcher::new(48_000, 1);
    let hop = st.hop_frames();
    let mut src = Src { next: 0, total: 48_000 * 30 };
    let mut read = |buf: &mut [f32]| -> usize {
        let n = buf.len();
        for v in buf.iter_mut() {
            *v = if src.next < src.total { src.next as f32 / 4.0e6 } else { 0.0 };
            src.next += 1;
        }
        n
    };
    let mut out = vec![0.0f32; hop];
    let ms_per_frame = 1000.0 / 48_000.0;
    // (rate, hops): warm at 1.0, jump to 2.0, back down to 0.55, up to 1.85, back to 1.0
    for &(rate, hops) in &[(1.0f64, 30usize), (2.0, 20), (0.55, 20), (1.85, 20), (1.0, 30), (0.5, 20)] {
        st.set_rate(rate);
        let mut worst_hs = 0.0f64;
        let mut worst_out = 0.0f64;
        for _h in 0..hops {
            st.process(&mut read, &mut out);
            let heard_ms = st.heard_position() * ms_per_frame;
            let straight_ms = st.straight_position() * ms_per_frame;
            let out_ms = out[hop - 1] as f64 * 4.0e6 * ms_per_frame;
            let hs = heard_ms - straight_ms;
            worst_hs = worst_hs.max(hs.abs());
            worst_out = worst_out.max((out_ms - straight_ms).abs());
        }
        // The sustained sound stays on the straight line (sharp hits pass
        // through exactly on it), across every jump including the first hop.
        assert!(worst_hs < 0.1, "rate {rate}: heard wandered {worst_hs:.3} ms off the straight line");
        assert!(worst_out < 0.1, "rate {rate}: output wandered {worst_out:.3} ms off the straight line");
    }
}
