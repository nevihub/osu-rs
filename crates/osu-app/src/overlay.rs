//! The stats overlay (Ctrl+F11): lazer's FPS counter in the bottom right corner, with osu-rs's detail rows in its tooltip while the pointer
//! is over it ([`crate::fps_view`]). Without lazer's fonts it falls back to a plain see-through read-out in the built-in font.
//!
//! Cost: while hidden only [`StatsOverlay::record`] runs (two array writes per frame). While shown the numbers are
//! worked out four times a second and each frame only draws the finished lines; the overlay times its own
//! drawing (`own_ms`, kept for diagnostics but not shown) so the cost is a measured number.

use osu_audio::HitLatency;
use osu_render::{Align, Scene};
use std::time::Instant;

/// How many frames the ring remembers (1 s at 4000 fps).
const RING: usize = 4096;
/// The window the averages and worsts look at.
const WINDOW_S: f64 = 1.0;
/// The numbers are worked out this often.
const REFRESH_S: f64 = 0.25;

#[derive(Clone, Copy, Default)]
struct Rec {
    /// When the frame ended, seconds since the overlay was made.
    at: f64,
    /// Time since the previous frame started, ms.
    interval: f32,
    /// Time the frame's redraw handler took, ms.
    cpu: f32,
}

/// What the audio side reports once per frame ([`crate::hub::feed_audio`]).
#[derive(Clone, Copy, Debug)]
pub struct AudioSample {
    pub output_delay_ms: f64,
    pub period_ms: f64,
    /// The game clock now (ms of music).
    pub clock_ms: f64,
    pub rate: f64,
    pub playing: bool,
    /// Voices sounding now, when the audio crate says (`None`: it does not).
    pub voices: Option<u32>,
    /// Output callbacks that could not fill their buffer in time (`AudioStats::underruns`).
    pub underruns: Option<u64>,
}

pub struct StatsOverlay {
    shown: bool,
    epoch: Instant,
    ring: Vec<Rec>,
    head: usize,
    len: usize,
    last_start: Option<Instant>,
    // Input delay (raw-input stamp to judge), ms, over the current and the previous second.
    in_sum: f64,
    in_max: f64,
    in_n: u32,
    in_prev: Option<(f64, f64, u32)>,
    in_since: f64,
    // The audio side.
    audio: Option<AudioSample>,
    /// The key press to hit sound breakdown and when it was last taken (`hit_latency_due`).
    hit: Option<HitLatency>,
    hit_at: f64,
    drift_prev: Option<(f64, f64)>,
    drift_first: Option<(f64, f64)>,
    drift_worst: f64,
    drift_rate_per_s: f64,
    /// Memory, MB (working set), and when it was last asked.
    mem_mb: Option<f64>,
    gpu_ms: Option<f64>,
    mem_at: f64,
    /// The pen rows (`tablet_view`), rebuilt each frame by the hub while shown.
    pen: Vec<(&'static str, String)>,
    // The text shown.
    lines: Vec<(&'static str, String)>,
    refreshed_at: f64,
    /// Time of the last paint, ms; averaged into `own_ms`.
    own_ms: f64,
    own_samples: u32,
    own_sum: f64,
    /// lazer's FPS counter, built the first time the overlay is drawn (`None` without lazer's fonts: the plain read-out is drawn)
    view: Option<crate::fps_view::FpsView>,
    view_tried: bool,
}

impl Default for StatsOverlay {
    fn default() -> Self {
        StatsOverlay {
            shown: false,
            epoch: Instant::now(),
            ring: vec![Rec::default(); RING],
            head: 0,
            len: 0,
            last_start: None,
            in_sum: 0.0,
            in_max: 0.0,
            in_n: 0,
            in_prev: None,
            in_since: 0.0,
            audio: None,
            hit: None,
            hit_at: -10.0,
            drift_prev: None,
            drift_first: None,
            drift_worst: 0.0,
            drift_rate_per_s: 0.0,
            mem_mb: None,
            gpu_ms: None,
            mem_at: -10.0,
            pen: Vec::new(),
            lines: Vec::new(),
            refreshed_at: -10.0,
            own_ms: 0.0,
            own_samples: 0,
            own_sum: 0.0,
            view: None,
            view_tried: false,
        }
    }
}

/// The working set of this process in MB.
#[cfg(windows)]
pub fn working_set_mb() -> Option<f64> {
    use windows::Win32::System::ProcessStatus::{GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS};
    use windows::Win32::System::Threading::GetCurrentProcess;
    let mut c = PROCESS_MEMORY_COUNTERS { cb: std::mem::size_of::<PROCESS_MEMORY_COUNTERS>() as u32, ..Default::default() };
    // SAFETY: `c` is a PROCESS_MEMORY_COUNTERS whose `cb` holds its size; GetCurrentProcess is a pseudo handle that needs no closing.
    unsafe { GetProcessMemoryInfo(GetCurrentProcess(), &mut c, c.cb) }.ok()?;
    Some(c.WorkingSetSize as f64 / (1024.0 * 1024.0))
}

#[cfg(not(windows))]
pub fn working_set_mb() -> Option<f64> {
    None
}

impl StatsOverlay {
    pub fn visible(&self) -> bool {
        self.shown
    }

    pub fn toggle(&mut self) {
        self.shown = !self.shown;
        if self.shown {
            self.refreshed_at = -10.0;
            self.mem_at = -10.0;
        }
    }

    pub fn set_visible(&mut self, v: bool) {
        if v != self.shown {
            self.toggle();
        }
    }

    fn now_s(&self) -> f64 {
        self.epoch.elapsed().as_secs_f64()
    }

    /// One drawn frame: the redraw handler ran from `start` to `end`. Runs whether or not the overlay is shown.
    pub fn record(&mut self, start: Instant, end: Instant) {
        let interval = self.last_start.map_or(0.0, |p| (start - p).as_secs_f64() * 1000.0) as f32;
        self.last_start = Some(start);
        self.ring[self.head] = Rec { at: (end - self.epoch).as_secs_f64(), interval, cpu: (end - start).as_secs_f64() as f32 * 1000.0 };
        self.head = (self.head + 1) % RING;
        self.len = (self.len + 1).min(RING);
    }

    /// A button was judged this many ms after its raw-input stamp.
    pub fn input_delay(&mut self, ms: f64) {
        if !self.shown {
            return;
        }
        self.in_sum += ms;
        self.in_max = self.in_max.max(ms);
        self.in_n += 1;
    }

    /// The pen timing rows, as `Tablet::overlay_rows` gives them.
    pub fn pen_rows(&mut self, rows: Vec<(&'static str, String)>) {
        self.pen = rows;
    }

    /// The GPU time of the last timed frame (render pass, from timestamp queries).
    pub fn gpu(&mut self, ms: Option<f64>) {
        if self.shown && ms.is_some() {
            self.gpu_ms = ms;
        }
    }

    /// The audio side this frame. Only does the drift arithmetic (a few flops); cheap.
    pub fn audio(&mut self, a: AudioSample) {
        if !self.shown {
            return;
        }
        let now = self.now_s();
        if let Some((pt, pc)) = self.drift_prev {
            let wall_ms = (now - pt) * 1000.0;
            let step = a.clock_ms - pc;
            let err = step - wall_ms * a.rate;
            // A seek, a pause, a speed change or a stall is not drift.
            let steady = a.playing && self.audio.is_some_and(|p| p.playing && (p.rate - a.rate).abs() < 1e-9) && wall_ms < 250.0 && err.abs() < 30.0;
            if steady {
                self.drift_worst = self.drift_worst.max(err.abs());
                if self.drift_first.is_none() {
                    self.drift_first = Some((now, a.clock_ms));
                }
            } else {
                self.drift_first = None;
            }
        }
        self.drift_prev = Some((now, a.clock_ms));
        // The slope over the last stretch: how far the clock has gone off a steady timer per second.
        if let Some((ft, fc)) = self.drift_first {
            let wall = now - ft;
            if wall >= 0.5 {
                self.drift_rate_per_s = (a.clock_ms - fc - wall * 1000.0 * a.rate) / wall;
                if wall >= 5.0 {
                    self.drift_first = Some((now, a.clock_ms));
                }
            }
        }
        self.audio = Some(a);
    }

    /// Whether the breakdown should be fetched again (the lines are rebuilt this often; taking it scans histograms).
    pub fn hit_latency_due(&self) -> bool {
        self.shown && self.now_s() - self.hit_at >= REFRESH_S
    }

    /// The audio latency breakdown, as fetched after [`hit_latency_due`](Self::hit_latency_due).
    pub fn hit_latency(&mut self, h: HitLatency) {
        self.hit_at = self.now_s();
        self.hit = Some(h);
    }

    fn window(&self, now: f64) -> (u32, f64, f64, f64, f64) {
        let (mut n, mut sum_i, mut worst_i, mut sum_c, mut worst_c) = (0u32, 0.0f64, 0.0f64, 0.0f64, 0.0f64);
        for k in 0..self.len {
            let r = self.ring[(self.head + RING - 1 - k) % RING];
            if now - r.at > WINDOW_S {
                break;
            }
            // The first frame has no interval.
            if r.interval > 0.0 {
                n += 1;
                sum_i += f64::from(r.interval);
                worst_i = worst_i.max(f64::from(r.interval));
            }
            sum_c += f64::from(r.cpu);
            worst_c = worst_c.max(f64::from(r.cpu));
        }
        (n, sum_i, worst_i, sum_c, worst_c)
    }

    fn refresh(&mut self, now: f64) {
        let (n, sum_i, worst_i, sum_c, _worst_c) = self.window(now);
        let mut lines: Vec<(&'static str, String)> = Vec::with_capacity(10);
        if n > 0 {
            let avg = sum_i / f64::from(n);
            lines.push(("FPS", format!("{:.0}", 1000.0 / avg.max(1e-6))));
            lines.push(("Frame avg / max", format!("{avg:.2} / {worst_i:.2} ms")));
            lines.push(("CPU per frame", format!("{:.3} ms", sum_c / f64::from(n))));
        } else {
            lines.push(("FPS", "-".into()));
            lines.push(("Frame avg / max", "-".into()));
            lines.push(("CPU per frame", "-".into()));
        }
        lines.push(("GPU per frame", self.gpu_ms.map_or("n/a".into(), |g| format!("{g:.3} ms"))));
        if now - self.mem_at >= 1.0 {
            self.mem_mb = working_set_mb();
            self.mem_at = now;
        }
        lines.push(("Memory", self.mem_mb.map_or("n/a".into(), |m| format!("{m:.0} MB"))));
        match self.audio {
            Some(a) => {
                lines.push(("Audio delay / period", format!("{:.1} / {:.1} ms", a.output_delay_ms, a.period_ms)));
                lines.push(("Clock drift", format!("{:+.2} ms/s", self.drift_rate_per_s)));
                lines.push(("  jitter", format!("{:.2} ms", self.drift_worst)));
                lines.push(("Sound voices", a.voices.map_or("n/a".into(), |v| v.to_string())));
                lines.push(("audio: underruns", a.underruns.map_or("n/a".into(), |v| v.to_string())));
            }
            None => {
                lines.push(("Audio delay / period", "-".into()));
                lines.push(("Clock drift", "-".into()));
                lines.push(("  jitter", "-".into()));
                lines.push(("Sound voices", "-".into()));
                lines.push(("audio: underruns", "-".into()));
            }
        }
        // The audio latency, key press to hit sound.
        if let Some(h) = &self.hit {
            lines.extend(crate::latency_view::overlay_rows(h));
        }
        // The input delay is a second long: the finished second, or the one in progress before there is one.
        if now - self.in_since >= WINDOW_S {
            self.in_prev = (self.in_n > 0).then_some((self.in_sum, self.in_max, self.in_n));
            self.in_sum = 0.0;
            self.in_max = 0.0;
            self.in_n = 0;
            self.in_since = now;
        }
        let shown = if self.in_n > 0 { Some((self.in_sum, self.in_max, self.in_n)) } else { self.in_prev };
        lines.push((
            "Input delay avg / max",
            shown.map_or("-".into(), |(s, m, c)| format!("{:.2} / {:.2} ms", s / f64::from(c), m)),
        ));
        lines.extend(self.pen.iter().cloned());
        if self.own_samples > 0 {
            self.own_ms = self.own_sum / f64::from(self.own_samples);
            self.own_sum = 0.0;
            self.own_samples = 0;
        }
        self.lines = lines;
        self.refreshed_at = now;
    }

    /// The rows of the counter's tooltip: the read-out's lines, the labels without the indent of the sub-rows.
    fn tooltip_rows(&self) -> Vec<(String, String)> {
        self.lines.iter().map(|(label, value)| (if label.starts_with(' ') { format!("Clock {}", label.trim_start()) } else { (*label).to_string() }, value.clone())).collect()
    }

    /// Draws the read-out in the bottom right corner of a window of `size` pixels: lazer's FPS counter and its tooltip box when
    /// lazer's fonts are there, else plain lines.
    pub fn paint(&mut self, scene: &mut Scene, size: (u32, u32), pointer: [f32; 2]) {
        let t0 = Instant::now();
        let now = self.now_s();
        if now - self.refreshed_at >= REFRESH_S {
            self.refresh(now);
        }
        if !self.view_tried {
            self.view_tried = true;
            self.view = crate::fps_view::FpsView::build(size);
        }
        if self.view.is_some() {
            let (n, sum_i, _, _, _) = self.window(now);
            let latest = self.ring[(self.head + RING - 1) % RING].interval;
            let measured = crate::fps_view::Measured { frame_ms: f64::from(latest), fps: if n > 0 { 1000.0 / (sum_i / f64::from(n)).max(1e-6) } else { 0.0 } };
            let rows = if self.view.as_ref().is_some_and(|v| v.hovers(pointer)) { self.tooltip_rows() } else { Vec::new() };
            let aim = crate::fps_view::aim_hz(crate::settings::frame_limit());
            if let Some(v) = self.view.as_mut() {
                v.paint(scene, size, measured, aim, &rows, pointer);
            }
            self.own_sum += t0.elapsed().as_secs_f64() * 1000.0;
            self.own_samples += 1;
            return;
        }
        // Fit the panel into the space right of where circles can reach (the playfield plus a circle radius at CS 3),
        // so it covers no object; text shrinks to at most 0.75 of its size to fit, and below that (a narrow window)
        // the panel keeps that size and overlaps the field.
        let (sw, sh) = (size.0 as f32, size.1 as f32);
        let u = crate::legacy::hud::hud_scale(sw, sh);
        let field = osu_render::Layout::for_window(sw, sh);
        let reach = field.offset[0] + (512.0 + 64.0 * 0.64) * field.scale;
        let room = sw - reach - 2.0 * 5.0 * u;
        let chars = |f: fn(&(&'static str, String)) -> usize| self.lines.iter().map(f).max().unwrap_or(0) as f32;
        let em = chars(|l| l.0.len()) + chars(|l| l.1.chars().count()) + 2.0;
        let want = |k: f32| em * 15.0 * k * 0.55 + 16.0 * k;
        let base = (sh / 1080.0).clamp(0.8, 2.0);
        let k = base * (room / want(base)).clamp(0.75, 1.0);
        let px = 15.0 * k;
        let line = px * 1.3;
        let pad = 8.0 * k;
        // A small gap starts each group (frame, audio, hit sound, input).
        let gap = px * 0.6;
        let gaps = self.lines.iter().filter(|(l, _)| group_start(l)).count() as f32;
        let w = want(k);
        let h = self.lines.len() as f32 * line + gaps * gap + pad * 2.0 - (line - px);
        // lazer: OsuGame.cs `fpsCounter`: Anchor and Origin BottomRight, Margin 5 (units; STRONG).
        let x = size.0 as f32 - w - 5.0 * u;
        let y = size.1 as f32 - h - 5.0 * u;
        scene.set_window_space(true);
        scene.rect([x, y], [w, h], [0.0, 0.0, 0.0, 0.72]);
        let mut cy = y + pad;
        for (label, value) in &self.lines {
            if group_start(label) {
                cy += gap;
            }
            // Sub-rows (indented labels) are dimmer so the group's main row stands out.
            let sub = label.starts_with(' ');
            let (lc, vc) = if sub { ([0.6, 0.7, 0.8, 0.8], [0.85, 0.85, 0.85, 0.85]) } else { ([0.78, 0.9, 1.0, 0.95], [1.0, 1.0, 1.0, 0.95]) };
            scene.text([x + pad, cy], px, lc, Align::Left, label);
            scene.text([x + w - pad, cy], px, vc, Align::Right, value);
            cy += line;
        }
        scene.set_window_space(false);
        self.own_sum += t0.elapsed().as_secs_f64() * 1000.0;
        self.own_samples += 1;
    }
}

/// The first row of each group after the first, which gets a small gap above it.
fn group_start(label: &str) -> bool {
    matches!(label, "Audio delay / period" | "Hit sound" | "Hit sound avg / p99" | "Input delay avg / max" | "Pen reports/s")
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    #[test]
    fn averages_the_last_second() {
        let mut o = StatsOverlay::default();
        let t0 = Instant::now();
        for i in 0..100u32 {
            let s = t0 + Duration::from_millis(i as u64 * 2);
            o.record(s, s + Duration::from_micros(300));
        }
        let (n, sum, worst, cpu, _) = o.window(o.now_s().max(0.0) + 0.0);
        assert!(n >= 90, "{n}");
        assert!((sum / f64::from(n) - 2.0).abs() < 0.05);
        assert!((worst - 2.0).abs() < 0.05);
        assert!((cpu / f64::from(n + 1) - 0.3).abs() < 0.05);
    }

    #[test]
    fn hidden_overlay_keeps_no_input_numbers() {
        let mut o = StatsOverlay::default();
        o.input_delay(3.0);
        assert_eq!(o.in_n, 0);
        o.toggle();
        o.input_delay(3.0);
        o.input_delay(1.0);
        assert_eq!((o.in_n, o.in_max), (2, 3.0));
    }

    #[test]
    fn drift_ignores_seeks_and_measures_a_steady_clock() {
        let mut o = StatsOverlay::default();
        o.toggle();
        let a = |clock_ms: f64| AudioSample { output_delay_ms: 9.0, period_ms: 3.0, clock_ms, rate: 1.0, playing: true, voices: None, underruns: None };
        o.audio(a(0.0));
        std::thread::sleep(Duration::from_millis(20));
        o.audio(a(20.0));
        o.audio(a(5000.0));
        assert!(o.drift_first.is_none(), "a seek restarts the measurement");
        assert!(o.drift_worst < 30.0);
    }
}
