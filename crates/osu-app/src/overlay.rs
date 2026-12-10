//! The stats overlay (Ctrl+F11), in one of two styles (`Settings::stats_style`). Default: osu-rs's detail rows always shown, small, beside the
//! playfield and never over it ([`place_beside`]). Other: lazer's FPS counter in the bottom right corner, with the rows in its tooltip while
//! the pointer is over it ([`crate::fps_view`]). Without lazer's fonts the second style falls back to the first's read-out.
//!
//! Cost: while hidden only [`StatsOverlay::record`] runs (two array writes per frame). While shown the numbers are
//! worked out four times a second and each frame only draws the finished lines; the overlay times its own
//! drawing (`own_ms`, kept for diagnostics but not shown) so the cost is a measured number.

use osu_audio::{CallbackDuration, HitLatency};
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
    /// The sound output in use: shared or exclusive (`AudioStats::output_path`), `None` when not known.
    pub exclusive: Option<bool>,
    /// How long the callbacks took (p50/p95/max shown), when the audio crate says (`None`: it does not).
    pub callback_duration: Option<CallbackDuration>,
    /// Source reads the callback missed (`AudioStats::missing_source_reads`), when known.
    pub missing_source_reads: Option<u64>,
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
    /// Widest label plus widest value of `lines` in characters, and how many rows start a group (worked out when the lines are).
    em: f32,
    gaps: usize,
    refreshed_at: f64,
    /// Time of the last paint, ms; averaged into `own_ms`.
    own_ms: f64,
    own_samples: u32,
    own_sum: f64,
    /// lazer's FPS counter, built the first time the overlay is drawn (`None` without lazer's fonts: the plain read-out is drawn)
    view: Option<crate::fps_view::FpsView>,
    view_tried: bool,
    /// the detail rows in lazer's tooltip look (`None` without lazer's fonts: the plain rows are drawn)
    details: Option<crate::fps_view::DetailsView>,
    details_tried: bool,
    /// `lines` as the tooltip's rows, made when the lines are
    tip_rows: Vec<(String, String)>,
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
            em: 0.0,
            gaps: 0,
            refreshed_at: -10.0,
            own_ms: 0.0,
            own_samples: 0,
            own_sum: 0.0,
            view: None,
            view_tried: false,
            details: None,
            details_tried: false,
            tip_rows: Vec::new(),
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
                lines.push(("Audio output", a.exclusive.map_or("n/a", |e| if e { "exclusive" } else { "shared" }).into()));
                lines.push(("Clock drift", format!("{:+.2} ms/s", self.drift_rate_per_s)));
                lines.push(("  jitter", format!("{:.2} ms", self.drift_worst)));
                lines.push(("Sound voices", a.voices.map_or("n/a".into(), |v| v.to_string())));
                lines.push(("audio: underruns", a.underruns.map_or("n/a".into(), |v| v.to_string())));
                lines.push(("Callback p50/p95/max", a.callback_duration.map_or("n/a".into(), |d| format!("{} / {} / {:.3} ms", crate::latency_view::pct_ms(d.p50), crate::latency_view::pct_ms(d.p95), d.max_ms))));
                lines.push(("Missing source reads", a.missing_source_reads.map_or("n/a".into(), |v| v.to_string())));
            }
            None => {
                lines.push(("Audio delay / period", "-".into()));
                lines.push(("Clock drift", "-".into()));
                lines.push(("  jitter", "-".into()));
                lines.push(("Sound voices", "-".into()));
                lines.push(("audio: underruns", "-".into()));
                lines.push(("Callback p50/p95/max", "-".into()));
                lines.push(("Missing source reads", "-".into()));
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
        let widest = |f: fn(&(&'static str, String)) -> usize| lines.iter().map(f).max().unwrap_or(0) as f32;
        self.em = widest(|l| l.0.len()) + widest(|l| l.1.chars().count()) + 2.0;
        self.gaps = lines.iter().filter(|(l, _)| group_start(l)).count();
        self.lines = lines;
        self.tip_rows = self.tooltip_rows();
        self.refreshed_at = now;
    }

    /// The rows of the counter's tooltip: the read-out's lines, the labels without the indent of the sub-rows.
    fn tooltip_rows(&self) -> Vec<(String, String)> {
        self.lines.iter().map(|(label, value)| (if label.starts_with(' ') { format!("Clock {}", label.trim_start()) } else { (*label).to_string() }, value.clone())).collect()
    }

    /// Draws lazer's FPS counter (`OsuSetting.ShowFpsDisplay`) alone in the bottom right corner, fed the same
    /// measured frame times the stats overlay reads; hover shows its thread rows as lazer's `FPSCounterTooltip`
    /// formats them. Nothing is built or drawn while the setting is off (the hub checks it first).
    /// lazer: osu.Game/Graphics/UserInterface/FPSCounter.cs FPSCounter (IHasCustomTooltip), FPSCounterTooltip.cs Update
    pub fn paint_fps_counter(&mut self, scene: &mut Scene, size: (u32, u32), pointer: [f32; 2]) {
        let now = self.now_s();
        if !self.view_tried {
            self.view_tried = true;
            self.view = crate::fps_view::FpsView::build(size);
        }
        let (n, sum_i, _, _, _) = self.window(now);
        let Some(v) = self.view.as_mut() else { return };
        let latest = f64::from(self.ring[(self.head + RING - 1) % RING].interval);
        let fps = if n > 0 { 1000.0 / (sum_i / f64::from(n)).max(1e-6) } else { 0.0 };
        let measured = crate::fps_view::Measured { frame_ms: latest, fps };
        let aim = crate::fps_view::aim_hz(crate::settings::frame_limit());
        // lazer: FPSCounterTooltip.Update: "{fps:0}{maximum} fps ({elapsed:0.00} ms)", maximum = "/{aim,4}" while
        // throttling (or "/   ∞" past 10000 Hz). osu-rs has one frame loop, so Draw and Update read the same numbers.
        let row = |fps: f64, frame: f64| {
            let maximum = if aim > 0.0 && aim < 10000.0 { format!("/{aim:>4.0}") } else { "/   ∞".to_string() };
            format!("{fps:.0}{maximum} fps ({frame:.2} ms)")
        };
        let rows: Vec<(String, String)> = if v.hovers(pointer) {
            vec![("Draw".into(), row(fps, latest)), ("Update".into(), row(fps, latest))]
        } else {
            Vec::new()
        };
        v.paint(scene, size, measured, aim, &rows, pointer);
    }

    /// Draws the read-out in the bottom right corner of a window of `size` pixels: lazer's FPS counter and its tooltip box when
    /// lazer's fonts are there, else plain lines.
    pub fn paint(&mut self, scene: &mut Scene, size: (u32, u32), pointer: [f32; 2]) {
        let t0 = Instant::now();
        let now = self.now_s();
        if now - self.refreshed_at >= REFRESH_S {
            self.refresh(now);
        }
        let box_style = !crate::settings::stats_beside();
        if box_style && !self.view_tried {
            self.view_tried = true;
            self.view = crate::fps_view::FpsView::build(size);
        }
        if box_style && self.view.is_some() {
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
        // The detail rows beside the playfield (the default style; also what shows when lazer's fonts are missing).
        let (sw, sh) = (size.0 as f32, size.1 as f32);
        let u = crate::legacy::hud::hud_scale(sw, sh);
        let (field, origin) = playfield_rect(size);
        if !self.details_tried {
            self.details_tried = true;
            self.details = crate::fps_view::DetailsView::build(size);
        }
        if let Some(d) = self.details.as_mut() {
            d.set_rows(&self.tip_rows);
            let n = d.natural();
            // lazer's tooltip is drawn at 16 px text; this box is smaller, so it takes less room than the plain rows did
            let p = place_box([sw, sh], field, origin, u, [n[0] * DETAILS_SCALE, n[1] * DETAILS_SCALE], pointer);
            d.paint(scene, size, [p.rect[0], p.rect[1]], p.k * DETAILS_SCALE);
            self.own_sum += t0.elapsed().as_secs_f64() * 1000.0;
            self.own_samples += 1;
            return;
        }
        let p = place_beside([sw, sh], field, origin, u, self.em, self.lines.len(), self.gaps, pointer);
        let k = p.k;
        let px = 15.0 * k;
        let line = px * 1.3;
        let pad = 8.0 * k;
        let gap = px * 0.6;
        let [x, y, w, h] = p.rect;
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

/// How much smaller than lazer's tooltip the detail box is drawn (before the window-size scaling of [`place_box`]).
const DETAILS_SCALE: f32 = 1.0;

/// Where the detail box goes and how big its text is.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Placement {
    /// x, y, width, height in window pixels
    pub rect: [f32; 4],
    /// the text scale (1 is 15 px)
    pub k: f32,
}

/// The playfield's rectangle (x, y, w, h) in the pixels of the scene the overlay draws, as the next frame places it (screen scaling
/// included), and the corner of the frame the overlay's own scene starts at.
fn playfield_rect(size: (u32, u32)) -> ([f32; 4], [f32; 2]) {
    let l = osu_render::current_layout(size);
    // `ExcludeOverlays` draws the overlay over the whole window while the playfield lies in the frame
    let origin = match osu_render::view_state().view {
        Some(v) if crate::scaling::overlays_unscaled() => [v[0], v[1]],
        _ => [0.0, 0.0],
    };
    ([l.offset[0], l.offset[1], 512.0 * l.scale, 384.0 * l.scale], origin)
}

/// Whether the play's HUD is the classic one (its key counter is on the side, so the detail box needs no lift).
static CLASSIC_HUD: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

pub fn set_classic_hud(on: bool) {
    CLASSIC_HUD.store(on, std::sync::atomic::Ordering::Relaxed);
}

/// The box for `rows` rows (`em` characters wide, `gaps` group gaps) in a window of `win` pixels with the playfield at `field`
/// (x, y, w, h; `origin` is added to put it in window pixels), `u` lazer's UI scale at this size.
///
/// Right of the playfield past where circles reach (the field plus a circle radius at CS 3), at the window's bottom right as lazer's FPS
/// counter; the text shrinks to 0.75 of its size to fit the room, and the left side is tried if the right has none. Failing that the box
/// may come as near as the playfield's own edge (circles at the very edge can lie under it). With no room on either side the box keeps that size and goes in the window corner furthest from the pointer (the bottom right while the pointer
/// is outside the window), overlapping the playfield.
// shortcut: a window with no room beside the field (4:3 and narrower) overlaps it in the corner; when the player asks for a better fit.
#[allow(clippy::too_many_arguments)]
pub fn place_beside(win: [f32; 2], field: [f32; 4], origin: [f32; 2], u: f32, em: f32, rows: usize, gaps: usize, pointer: [f32; 2]) -> Placement {
    place_box(win, field, origin, u, [em * 15.0 * 0.55 + 16.0, rows as f32 * 19.5 + gaps as f32 * 9.0 + 11.5], pointer)
}

/// [`place_beside`] for a box of `size` pixels at k = 1 (it grows and shrinks in proportion with k).
pub fn place_box(win: [f32; 2], field: [f32; 4], origin: [f32; 2], u: f32, size: [f32; 2], pointer: [f32; 2]) -> Placement {
    let m = 5.0 * u;
    let want = |k: f32| size[0] * k;
    let high = |k: f32| size[1] * k;
    let base = (win[1] / 1080.0).clamp(0.8, 2.0);
    let reach = 64.0 * 0.64 * (field[2] / 512.0);
    let by_height = ((win[1] - 2.0 * m) / high(1.0)).min(base);
    let fit = |room: f32| (base * (room / want(base)).min(1.0)).min(by_height);
    let min = (0.75 * base).min(by_height);
    // above the HUD's key counter and song progress in the bottom right (they reach about 160 px up at 1080 p), never off the top; the classic HUD's key counter is on the side, so there it sits in the corner
    let lift = if CLASSIC_HUD.load(std::sync::atomic::Ordering::Relaxed) { 0.0 } else { 160.0 * (win[1] / 1080.0) };
    let at = |k: f32, x: f32| Placement { rect: [x, (win[1] - high(k) - m - lift).max(m), want(k), high(k)], k };
    // first clear of the strip circles reach into, then (a narrower window) only clear of the playfield itself
    for margin in [reach, 0.0] {
        let left_edge = origin[0] + field[0] - margin;
        let right_edge = origin[0] + field[0] + field[2] + margin;
        let (kr, kl) = (fit(win[0] - right_edge - 2.0 * m), fit(left_edge - 2.0 * m));
        if kr >= min && kr > 0.0 {
            return at(kr, win[0] - want(kr) - m);
        }
        if kl >= min && kl > 0.0 {
            return at(kl, m);
        }
    }
    // no room beside the field: the window corner furthest from the pointer
    let (w, h) = (want(min), high(min));
    let corners = [[m, m], [win[0] - w - m, m], [m, win[1] - h - m], [win[0] - w - m, win[1] - h - m]];
    let best = if pointer[0] < 0.0 || pointer[1] < 0.0 {
        3
    } else {
        let dist = |c: &[f32; 2]| (c[0] + w / 2.0 - pointer[0]).powi(2) + (c[1] + h / 2.0 - pointer[1]).powi(2);
        (0..4).fold(3, |b, i| if dist(&corners[i]) > dist(&corners[b]) + 1e-3 { i } else { b })
    };
    Placement { rect: [corners[best][0], corners[best][1], w, h], k: min }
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

    fn field_of(w: f32, h: f32) -> [f32; 4] {
        let l = osu_render::Layout::for_window(w, h);
        [l.offset[0], l.offset[1], 512.0 * l.scale, 384.0 * l.scale]
    }

    /// The box never overlaps the playfield, nor the strip circles reach into, where a window leaves room beside it; the text keeps
    /// at least 0.75 of its size; the box lies in the window.
    #[test]
    fn beside_box_clears_the_playfield() {
        // the longest read-out: every group with the hit sound and pen rows
        let (em, rows, gaps) = (40.0, 28, 5);
        for (w, h) in [(1920.0f32, 1080.0f32), (1280.0, 720.0), (1600.0, 900.0), (2560.0, 1440.0), (3840.0, 2160.0), (1366.0, 768.0), (1920.0, 1200.0), (2560.0, 1080.0)] {
            let f = field_of(w, h);
            let u = crate::legacy::hud::hud_scale(w, h);
            let p = place_beside([w, h], f, [0.0, 0.0], u, em, rows, gaps, [w / 2.0, h / 2.0]);
            let [x, y, bw, bh] = p.rect;
            let overlaps = x < f[0] + f[2] && x + bw > f[0] && y < f[1] + f[3] && y + bh > f[1];
            assert!(!overlaps, "{w}x{h}: box {:?} over the playfield {f:?}", p.rect);
            let reach = 64.0 * 0.64 * (f[2] / 512.0);
            // the small and the 16:10 windows have room beside the field but not past the circles' reach
            if h >= 900.0 && w / h > 1.7 {
                assert!(x >= f[0] + f[2] + reach - 0.01 || x + bw <= f[0] - reach + 0.01, "{w}x{h}: box {:?} in the strip circles reach into", p.rect);
            }
            assert!(x >= 0.0 && y >= 0.0 && x + bw <= w && y + bh <= h, "{w}x{h}: box {:?} outside the window", p.rect);
            let base = (h / 1080.0).clamp(0.8, 2.0);
            assert!(p.k >= 0.75 * base - 1e-4, "{w}x{h}: text shrank to {}", p.k);
        }
    }

    #[test]
    fn a_window_without_room_uses_the_corner_furthest_from_the_pointer() {
        let (w, h) = (800.0f32, 600.0f32);
        let f = field_of(w, h);
        let u = crate::legacy::hud::hud_scale(w, h);
        let at = |pointer| place_beside([w, h], f, [0.0, 0.0], u, 40.0, 24, 5, pointer).rect;
        let (tl, br) = (at([w - 5.0, h - 5.0]), at([5.0, 5.0]));
        assert!(tl[0] < 20.0 && tl[1] < 20.0, "pointer bottom right: the box goes top left, got {tl:?}");
        assert!(br[0] + br[2] / 2.0 > w / 2.0 && br[1] + br[3] / 2.0 > h / 2.0, "pointer top left: the box goes bottom right, got {br:?}");
        // no pointer in the window yet: the bottom right
        let none = at([-1.0, -1.0]);
        assert!(none[0] + none[2] / 2.0 > w / 2.0 && none[1] + none[3] / 2.0 > h / 2.0);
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
        let a = |clock_ms: f64| AudioSample { output_delay_ms: 9.0, period_ms: 3.0, clock_ms, rate: 1.0, playing: true, voices: None, underruns: None, exclusive: None, callback_duration: None, missing_source_reads: None };
        o.audio(a(0.0));
        std::thread::sleep(Duration::from_millis(20));
        o.audio(a(20.0));
        o.audio(a(5000.0));
        assert!(o.drift_first.is_none(), "a seek restarts the measurement");
        assert!(o.drift_worst < 30.0);
    }
}
