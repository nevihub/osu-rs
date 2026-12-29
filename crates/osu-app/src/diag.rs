//! The diagnostics log: how the run went, in a file a program can read (stutter, input delay, audio, slow loads).
//!
//! One file per run, `%APPDATA%\osu-rs\diagnostics\run-<YYYYMMDD-HHMMSS>.json` (UTC), one JSON object:
//! `session` (the machine, the window, the audio device, the settings), `plays` (one entry per play), `in_progress`
//! (the play that is paused right now, if any) and `events` (the last [`MAX_EVENTS`] warnings and notes). The file is
//! rewritten whole (temp file, then rename) at the end of each play, at exit and on an export; never while a frame is
//! drawn. The newest [`KEEP_FILES`] files stay.
//!
//! The per-frame part is [`PlayDiag`]: fixed counters and histograms, no allocation. Everything that builds JSON,
//! reads the registry or touches the disk runs at a play's start or end, at pause, or at export.

use serde_json::{json, Map, Value};
use std::cmp::Reverse;
use std::collections::{BinaryHeap, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Mutex;
use std::time::{Duration, Instant};

/// How many warnings and notes are kept (the newest).
pub const MAX_EVENTS: usize = 500;
/// How many run files stay in the folder.
pub const KEEP_FILES: usize = 20;
/// Longest stored event text, in characters.
const MAX_EVENT_CHARS: usize = 400;
/// How many finished plays one run file holds.
const MAX_PLAYS: usize = 200;
/// The sampler thread reads process memory this often during a play.
const MEM_EVERY: Duration = Duration::from_secs(1);

// ---------------------------------------------------------------------------------------------------------------
// Histogram

/// Sub-buckets per octave are `1 << SUB_BITS`: a value is known to about 6 %.
const SUB_BITS: u32 = 4;
/// Largest octave (values up to 2^30 us, about 18 minutes; larger ones land in the last bucket).
const MAX_EXP: u32 = 29;
const BUCKETS: usize = ((MAX_EXP - SUB_BITS + 2) as usize) << SUB_BITS;

/// A fixed-size histogram of durations in microseconds. Values below 16 us are exact, above that the buckets are
/// 1/16 of an octave wide. Recording is a few integer operations and touches no heap.
#[derive(Clone)]
pub struct Hist {
    counts: [u32; BUCKETS],
    n: u64,
    sum_us: u64,
    max_us: u64,
}

impl Default for Hist {
    fn default() -> Self {
        Self { counts: [0; BUCKETS], n: 0, sum_us: 0, max_us: 0 }
    }
}

fn bucket_of(us: u64) -> usize {
    let first = 1u64 << SUB_BITS;
    if us < first {
        return us as usize;
    }
    let e = 63 - us.leading_zeros();
    let idx = (((e - SUB_BITS + 1) as usize) << SUB_BITS) | ((us >> (e - SUB_BITS)) as usize & (first as usize - 1));
    idx.min(BUCKETS - 1)
}

/// The inclusive range of microseconds bucket `idx` holds.
fn bucket_range(idx: usize) -> (u64, u64) {
    let first = 1usize << SUB_BITS;
    if idx < first {
        return (idx as u64, idx as u64);
    }
    let e = (idx >> SUB_BITS) as u32 + SUB_BITS - 1;
    let low = ((first + (idx & (first - 1))) as u64) << (e - SUB_BITS);
    (low, low + (1u64 << (e - SUB_BITS)) - 1)
}

impl Hist {
    pub fn record_us(&mut self, us: u64) {
        let b = bucket_of(us);
        self.counts[b] = self.counts[b].saturating_add(1);
        self.n += 1;
        self.sum_us = self.sum_us.saturating_add(us);
        self.max_us = self.max_us.max(us);
    }

    pub fn record_ms(&mut self, ms: f64) {
        self.record_us((ms.max(0.0) * 1000.0) as u64);
    }

    pub fn count(&self) -> u64 {
        self.n
    }

    pub fn max_ms(&self) -> f64 {
        self.max_us as f64 / 1000.0
    }

    pub fn avg_ms(&self) -> f64 {
        if self.n == 0 { 0.0 } else { self.sum_us as f64 / self.n as f64 / 1000.0 }
    }

    /// The value (ms) at percentile `p` (0..100): the top of the bucket the rank falls in, never above the maximum.
    pub fn percentile_ms(&self, p: f64) -> f64 {
        if self.n == 0 {
            return 0.0;
        }
        let rank = ((p / 100.0 * self.n as f64).ceil() as u64).clamp(1, self.n);
        let mut seen = 0u64;
        for (i, c) in self.counts.iter().enumerate() {
            seen += u64::from(*c);
            if seen >= rank {
                return bucket_range(i).1.min(self.max_us) as f64 / 1000.0;
            }
        }
        self.max_ms()
    }

    /// How many values are at most `ms` (buckets that end by then; a bucket that straddles it is left out).
    pub fn count_le_ms(&self, ms: f64) -> u64 {
        let limit = (ms * 1000.0) as u64;
        self.counts.iter().enumerate().filter(|(i, _)| bucket_range(*i).1 <= limit).map(|(_, c)| u64::from(*c)).sum()
    }

    /// `{count, avg_ms, p50_ms, p95_ms, p99_ms, p99_9_ms, max_ms}`.
    pub fn to_json(&self) -> Value {
        json!({
            "count": self.n,
            "avg_ms": r3(self.avg_ms()),
            "p50_ms": r3(self.percentile_ms(50.0)),
            "p95_ms": r3(self.percentile_ms(95.0)),
            "p99_ms": r3(self.percentile_ms(99.0)),
            "p99_9_ms": r3(self.percentile_ms(99.9)),
            "max_ms": r3(self.max_ms()),
        })
    }
}

/// Rounds to 3 decimals so the file stays short.
fn r3(v: f64) -> f64 {
    if v.is_finite() { (v * 1000.0).round() / 1000.0 } else { 0.0 }
}

// ---------------------------------------------------------------------------------------------------------------
// Per-play counters (the frame path)

/// Frame intervals longer than these (us) are counted: 120 Hz, 60 Hz and 30 Hz frames missed.
const OVER_US: [u64; 3] = [8_333, 16_667, 33_000];
/// The cut points of the small input-delay histogram (ms).
const DELAY_EDGES_MS: [f64; 6] = [0.25, 0.5, 1.0, 2.0, 4.0, 8.0];

pub(crate) const FOOTPRINT_LABEL: &str = if cfg!(target_os = "macos") { "phys_footprint" } else { "private" };

/// Process memory at one moment, in bytes.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Mem {
    pub working_set: u64,
    /// Private bytes on Windows, resident minus shared pages on Linux, physical footprint on macOS.
    pub footprint: u64,
}

/// A thread that reads the process memory every [`MEM_EVERY`] and keeps the latest and the peak in atomics. Dropping it
/// stops the thread (it wakes at once, reads nothing more and ends).
struct MemSampler {
    shared: std::sync::Arc<MemShared>,
    thread: std::thread::Thread,
}

#[derive(Default)]
struct MemShared {
    working_set: AtomicU64,
    footprint: AtomicU64,
    peak_working_set: AtomicU64,
    peak_footprint: AtomicU64,
    stop: std::sync::atomic::AtomicBool,
}

impl MemSampler {
    fn start(first: Mem) -> Self {
        let shared = std::sync::Arc::new(MemShared::default());
        shared.store(first);
        let theirs = std::sync::Arc::clone(&shared);
        let thread = std::thread::Builder::new()
            .name("osu-rs memory sampler".into())
            .spawn(move || {
                loop {
                    std::thread::park_timeout(MEM_EVERY);
                    if theirs.stop.load(Ordering::Acquire) {
                        break;
                    }
                    if let Some(m) = mem_now() {
                        theirs.store(m);
                    }
                }
            })
            .map(|h| h.thread().clone())
            .unwrap_or_else(|_| std::thread::current());
        Self { shared, thread }
    }

    fn read(&self) -> (Mem, Mem) {
        let s = &self.shared;
        (
            Mem { working_set: s.working_set.load(Ordering::Relaxed), footprint: s.footprint.load(Ordering::Relaxed) },
            Mem { working_set: s.peak_working_set.load(Ordering::Relaxed), footprint: s.peak_footprint.load(Ordering::Relaxed) },
        )
    }
}

impl MemShared {
    fn store(&self, m: Mem) {
        self.working_set.store(m.working_set, Ordering::Relaxed);
        self.footprint.store(m.footprint, Ordering::Relaxed);
        self.peak_working_set.fetch_max(m.working_set, Ordering::Relaxed);
        self.peak_footprint.fetch_max(m.footprint, Ordering::Relaxed);
    }
}

impl Drop for MemSampler {
    fn drop(&mut self) {
        self.shared.stop.store(true, Ordering::Release);
        self.thread.unpark();
    }
}

/// What one play collects while it runs. All fixed size: the frame path calls the small methods and nothing else.
#[derive(Default)]
pub struct PlayDiag {
    /// Time between the starts of two frames (what the player sees as smoothness).
    pub interval: Hist,
    /// Time from the start of a frame (after the swap chain wait) to the return of the present call.
    pub work: Hist,
    /// The part of the frame that updates lazer's playfield (`lazer_field`): the pass over the tree.
    pub field_update: Hist,
    /// The rest of the frame, for the speed budget: lazer's HUD update, `compose` (scene building, lazer's playfield and HUD
    /// emitted into it) and `Renderer::render_to`.
    pub hud_update: Hist,
    pub compose: Hist,
    pub render: Hist,
    /// The parts of `render`: instance building, staging copies, pass recording, submit, present call.
    pub phases: [Hist; 5],
    /// The GPU time of the frame's pass, when `OSU_RS_GPU_TIMING` is set (a frame or two old).
    pub gpu: Hist,
    /// The swap chain's wait at the start of a frame (`Renderer::acquire`), which is not work.
    pub acquire: Hist,
    last_return: Option<Instant>,
    returns: Hist,
    longest: BinaryHeap<Reverse<PresentSpan>>,
    /// The GPU time of each kind of render pass (`osu_render::PassKind`), when GPU timing is on.
    pub gpu_pass: [Hist; osu_render::PASS_KINDS],
    /// Fill numbers of the frames (`FrameStats::fill_px` and the rest): frames counted, then per measure the sum and the largest.
    fill_frames: u64,
    fill: [[u64; 2]; 4],
    surface_px: u64,
    /// Summed over the frames: draw calls, pipeline switches, instances, bytes uploaded, UI quads' share left out.
    pub counts: [u64; 6],
    pub counts_max: [u64; 6],
    /// The frame being drawn: field update, HUD update, compose, render, then the five render phases and the draw calls (us).
    cur: [u32; 10],
    /// Frames whose work passed [`SLOW_US`], newest last (at most [`SLOW_KEEP`]; the first ones are kept).
    slow: Vec<SlowFrame>,
    slow_over: u64,
    /// Raw stamp of a button to the moment the judge got it.
    pub input: Hist,
    /// Raw stamp of a button to the return of the present call of the frame that showed it.
    pub present: Hist,
    /// Raw stamp of a cursor report to the return of the present call of the first frame that showed it.
    pub motion: Hist,
    over: [u64; 3],
    back_count: u64,
    back_worst_ms: f64,
    mem_start: Mem,
    mem_end: Mem,
    peak: Mem,
    /// Reads process memory once a second on its own thread (a system call that does not belong on the frame's thread).
    mem_sampler: Option<MemSampler>,
    cpu_start_ms: f64,
    began: Option<Instant>,
    pub restarts: u32,
    /// [`gate_waits`] when the play began.
    pub gate_base: (u64, f64),
    pub skin_name: Option<String>,
    /// The skin was loaded for this play (`Some(ms)`), or was kept from an earlier one (`None`).
    pub skin_load_ms: Option<f64>,
}

/// A frame whose work took longer than this is listed in the run file with where its time went.
const SLOW_US: u64 = 1000;
const SLOW_KEEP: usize = 64;

/// Ordered by the entire gap, then its sequence number. The phase measurements
/// are from the frame that ended this interval, never from unrelated percentiles.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
struct PresentSpan {
    gap_us: u64,
    sequence: u64,
    outside_us: u64,
    acquire_us: u64,
    work_us: u64,
    parts: [u32; 10],
}

/// One slow frame: when (ms since the play began), its work, then `PlayDiag::cur`.
#[derive(Clone, Copy)]
struct SlowFrame {
    at_ms: f64,
    work_us: u64,
    parts: [u32; 10],
}

impl PlayDiag {
    pub fn field_us(&mut self, us: u64) {
        self.field_update.record_us(us);
        self.cur[0] = us as u32;
    }

    pub fn hud_us(&mut self, us: u64) {
        self.hud_update.record_us(us);
        self.cur[1] = us as u32;
    }

    pub fn compose_us(&mut self, us: u64) {
        self.compose.record_us(us);
        self.cur[2] = us as u32;
    }

    pub fn render_us(&mut self, us: u64) {
        self.render.record_us(us);
        self.cur[3] = us as u32;
    }

    /// The play starts drawing: the baseline of memory and CPU time.
    pub fn begin(&mut self) {
        self.slow.reserve_exact(SLOW_KEEP);
        self.longest.reserve_exact(SLOW_KEEP);
        self.began = Some(Instant::now());
        self.gate_base = gate_waits();
        self.cpu_start_ms = process_cpu_ms().unwrap_or(0.0);
        let m = mem_now().unwrap_or_default();
        self.mem_start = m;
        self.mem_end = m;
        self.peak = m;
        self.mem_sampler = Some(MemSampler::start(m));
    }

    /// One frame's interval since the last frame.
    pub fn frame_interval(&mut self, d: Duration) {
        let us = d.as_micros() as u64;
        self.interval.record_us(us);
        for (c, t) in self.over.iter_mut().zip(OVER_US) {
            if us > t {
                *c += 1;
            }
        }
    }

    /// An occluded or non-drawable window breaks the sequence.
    pub fn skip_present(&mut self) {
        self.last_return = None;
        self.cur = [0; 10];
    }

    /// Measure the CPU return from render_to immediately after queue.present.
    /// This cannot tell us when the compositor showed the frame.
    pub fn render_return(&mut self, entered: Instant, work: Instant, returned: Instant, s: &osu_render::FrameStats) {
        if !s.presented {
            return self.skip_present();
        }
        let Some(prev) = self.last_return.replace(returned) else { return };
        let gap_us = (returned - prev).as_micros() as u64;
        self.returns.record_us(gap_us);
        let full = self.longest.len() == SLOW_KEEP;
        if full && self.longest.peek().is_some_and(|Reverse(row)| row.gap_us >= gap_us) {
            return;
        }
        let row = Reverse(PresentSpan {
            gap_us, sequence: self.returns.count(),
            outside_us: (entered - prev).as_micros() as u64,
            acquire_us: s.acquire_time.as_micros() as u64,
            work_us: (returned - work).as_micros() as u64,
            parts: self.cur,
        });
        if full {
            *self.longest.peek_mut().unwrap() = row;
        } else {
            self.longest.push(row);
        }
    }

    /// One frame's `render_to` split (`FrameStats::phases`) and counts.
    pub fn render_phases(&mut self, s: &osu_render::FrameStats) {
        let p = &s.phases;
        let c = [u64::from(s.draw_calls), u64::from(s.pipeline_switches), u64::from(s.instances), s.bytes_uploaded, u64::from(s.ui_set_switches), u64::from(s.shape_set_switches)];
        for ((t, m), v) in self.counts.iter_mut().zip(self.counts_max.iter_mut()).zip(c) {
            *t += v;
            *m = (*m).max(v);
        }
        for (i, (h, d)) in self.phases.iter_mut().zip([p.build, p.upload, p.encode, p.submit, p.present]).enumerate() {
            h.record_us(d.as_micros() as u64);
            self.cur[4 + i] = d.as_micros() as u32;
        }
        self.cur[9] = s.draw_calls;
        self.acquire.record_us(s.acquire_time.as_micros() as u64);
        if let Some(g) = s.gpu_time {
            self.gpu.record_us(g.as_micros() as u64);
            for (h, ns) in self.gpu_pass.iter_mut().zip(s.gpu_pass_ns) {
                h.record_us(ns / 1000);
            }
        }
        if s.target_px > 0 {
            self.fill_frames += 1;
            self.surface_px = s.target_px;
            for (f, v) in self.fill.iter_mut().zip([s.fill_px, s.pass_px, u64::from(s.big_quads), s.big_quad_px]) {
                f[0] += v;
                f[1] = f[1].max(v);
            }
        }
    }

    pub fn frame_work(&mut self, d: Duration) {
        let us = d.as_micros() as u64;
        self.work.record_us(us);
        if us > SLOW_US {
            self.slow_over += 1;
            if self.slow.len() < SLOW_KEEP {
                let at_ms = self.began.map_or(0.0, |b| b.elapsed().as_secs_f64() * 1000.0);
                self.slow.push(SlowFrame { at_ms, work_us: us, parts: self.cur });
            }
        }
        self.cur = [0; 10];
    }

    pub fn clock_back(&mut self, ms: f64) {
        self.back_count += 1;
        self.back_worst_ms = self.back_worst_ms.max(ms);
    }

    /// Takes over what the sampler thread has read (atomic loads; no system call).
    pub fn tick_mem(&mut self, _now: Instant) {
        if let Some(m) = &self.mem_sampler {
            let (last, peak) = m.read();
            self.mem_end = last;
            self.peak.working_set = self.peak.working_set.max(peak.working_set);
            self.peak.footprint = self.peak.footprint.max(peak.footprint);
        }
    }

    /// The play's numbers as JSON (the caller adds what map, mods and result it knows).
    pub fn to_json(&self) -> Map<String, Value> {
        let mem_end = mem_now().unwrap_or(self.mem_end);
        let peak_ws = self.peak.working_set.max(mem_end.working_set);
        let peak_footprint = self.peak.footprint.max(mem_end.footprint);
        let wall_ms = self.began.map_or(0.0, |b| b.elapsed().as_secs_f64() * 1000.0);
        let cpu_ms = (process_cpu_ms().unwrap_or(0.0) - self.cpu_start_ms).max(0.0);
        let mb = |b: u64| r3(b as f64 / (1024.0 * 1024.0));
        let cumulative: Map<String, Value> = DELAY_EDGES_MS.iter().map(|e| (format!("{e}"), json!(self.input.count_le_ms(*e)))).collect();
        let mut m = Map::new();
        m.insert("wall_ms".into(), json!(r3(wall_ms)));
        m.insert("cpu_ms".into(), json!(r3(cpu_ms)));
        m.insert("frames".into(), json!(self.interval.count() + 1));
        m.insert("frame_interval".into(), self.interval.to_json());
        m.insert("frame_interval_over".into(), json!({ "8_3_ms": self.over[0], "16_7_ms": self.over[1], "33_ms": self.over[2] }));
        m.insert("frame_work".into(), self.work.to_json());
        if self.returns.count() > 0 {
            m.insert("present_return_interval".into(), self.returns.to_json());
            let rows: Vec<_> = self.longest.clone().into_sorted_vec().into_iter().map(|Reverse(r)| {
                let p = r.parts;
                json!({
                    "sequence": r.sequence, "gap_us": r.gap_us, "outside_frame_us": r.outside_us,
                    "acquire_us": r.acquire_us, "work_us": r.work_us,
                    "before_work_us": r.gap_us.saturating_sub(r.outside_us + r.acquire_us + r.work_us),
                    "field_us": p[0], "hud_us": p[1], "compose_us": p[2], "render_us": p[3],
                    "build_us": p[4], "upload_us": p[5], "encode_us": p[6], "submit_us": p[7],
                    "present_us": p[8], "draws": p[9],
                })
            }).collect();
            m.insert("longest_present_intervals".into(), Value::Array(rows));
        }
        if self.field_update.count() > 0 {
            m.insert("field_update".into(), self.field_update.to_json());
        }
        if self.hud_update.count() > 0 {
            m.insert("hud_update".into(), self.hud_update.to_json());
        }
        m.insert("compose".into(), self.compose.to_json());
        m.insert("render".into(), self.render.to_json());
        if self.phases[0].count() > 0 {
            let names = ["build", "upload", "encode", "submit", "present"];
            m.insert("render_phases".into(), Value::Object(names.iter().zip(&self.phases).map(|(n, h)| ((*n).to_string(), h.to_json())).collect()));
            m.insert("acquire_wait".into(), self.acquire.to_json());
            if self.gpu.count() > 0 {
                m.insert("gpu_time".into(), self.gpu.to_json());
                let names = osu_render::PassKind::NAMES;
                m.insert("gpu_pass_time".into(), Value::Object(names.iter().zip(&self.gpu_pass).filter(|(_, h)| h.max_ms() > 0.0).map(|(n, h)| ((*n).to_string(), h.to_json())).collect()));
            } else {
                m.insert("gpu_time_note".into(), json!("not measured: GPU timing is off (set OSU_RS_GPU_TIMING=1 or open the stats overlay with Ctrl+F11) or the adapter has no timestamp queries (see session gfx.gpu_timestamps_supported)"));
            }
            if self.fill_frames > 0 {
                let (n, area) = (self.fill_frames as f64, self.surface_px.max(1) as f64);
                let f = |i: usize| json!({ "avg": r3(self.fill[i][0] as f64 / n / area), "max": r3(self.fill[i][1] as f64 / area) });
                m.insert(
                    "gpu_fill".into(),
                    json!({
                        "note": "in surface areas: quads = summed area of the shape and UI quads drawn (slider meshes not counted); passes = clears of the window and container buffers plus blur passes; big = quads covering half a target or more",
                        "surface_px": self.surface_px,
                        "quads_x_surface": f(0),
                        "passes_x_surface": f(1),
                        "big_quads": { "avg": r3(self.fill[2][0] as f64 / n), "max": self.fill[2][1] },
                        "big_quads_x_surface": f(3),
                    }),
                );
            }
            let n = self.phases[0].count().max(1) as f64;
            let counts: Map<String, Value> = ["draw_calls", "pipeline_switches", "instances", "bytes_uploaded", "ui_set_switches", "shape_set_switches"]
                .iter()
                .enumerate()
                .map(|(i, k)| ((*k).to_string(), json!({ "avg": r3(self.counts[i] as f64 / n), "max": self.counts_max[i] })))
                .collect();
            m.insert("render_counts".into(), Value::Object(counts));
            let rows: Vec<Value> = self
                .slow
                .iter()
                .map(|f| {
                    let p = &f.parts;
                    json!({ "at_ms": r3(f.at_ms), "work_us": f.work_us, "field": p[0], "hud": p[1], "compose": p[2], "render": p[3],
                            "build": p[4], "upload": p[5], "encode": p[6], "submit": p[7], "present": p[8], "draws": p[9] })
                })
                .collect();
            m.insert("slow_frames".into(), json!({ "threshold_us": SLOW_US, "count": self.slow_over, "first": rows }));
        }
        let mut input = self.input.to_json();
        input["cumulative_count_le_ms"] = Value::Object(cumulative);
        m.insert("input_delay".into(), input);
        m.insert("input_to_present".into(), self.present.to_json());
        m.insert("motion_to_present".into(), self.motion.to_json());
        m.insert("tablet".into(), crate::hub::tablet_json());
        m.insert("clock_backwards".into(), json!({ "count": self.back_count, "worst_ms": r3(self.back_worst_ms) }));
        m.insert(
            "memory_mb".into(),
            json!({
                "working_set_start": mb(self.mem_start.working_set),
                "working_set_end": mb(mem_end.working_set),
                "working_set_peak": mb(peak_ws),
                (format!("{FOOTPRINT_LABEL}_start")): mb(self.mem_start.footprint),
                (format!("{FOOTPRINT_LABEL}_end")): mb(mem_end.footprint),
                (format!("{FOOTPRINT_LABEL}_peak")): mb(peak_footprint),
            }),
        );
        m.insert("restarts".into(), json!(self.restarts));
        let g = osu_render::gpu_memory();
        m.insert(
            "gpu_memory_mb".into(),
            json!({
                "note": "counted by osu-render from the sizes it asks for, at the end of the play; the swap chain's images (about 3 of the surface) and the driver's own use are not in it",
                "total": mb(g.total()),
                "ui_atlas_pages": mb(g.ui_pages),
                "image_pages": mb(g.image_pages),
                "glyph_atlas": mb(g.glyph_atlas),
                "pictures": mb(g.pictures),
                "container_buffers": mb(g.frame_buffers),
                "depth_stencil": mb(g.depth),
                "offscreen_target": mb(g.target),
                "instance_and_mesh_buffers": mb(g.buffers),
            }),
        );
        m
    }
}

// ---------------------------------------------------------------------------------------------------------------
// Global state: session, finished plays, events

struct Event {
    t_ms: f64,
    level: &'static str,
    kind: String,
    msg: String,
}

struct State {
    session: Option<Map<String, Value>>,
    plays: Vec<Value>,
    live: Option<Value>,
    events: VecDeque<Event>,
    events_dropped: u64,
    dir: Option<PathBuf>,
    file_name: String,
    stages: Option<Map<String, Value>>,
}

impl State {
    const fn new() -> Self {
        Self { session: None, plays: Vec::new(), live: None, events: VecDeque::new(), events_dropped: 0, dir: None, file_name: String::new(), stages: None }
    }

    fn push_event(&mut self, level: &'static str, kind: &str, msg: &str) {
        if self.events.len() >= MAX_EVENTS {
            self.events.pop_front();
            self.events_dropped += 1;
        }
        let msg: String = msg.chars().take(MAX_EVENT_CHARS).collect();
        self.events.push_back(Event { t_ms: crate::hub::since_start_ms(), level, kind: kind.to_string(), msg });
    }

    fn to_json(&self, settings: Value) -> Value {
        let mut session = self.session.clone().unwrap_or_default();
        session.insert("uptime_ms".into(), json!(r3(crate::hub::since_start_ms())));
        session.insert("settings".into(), settings);
        let events: Vec<Value> = self.events.iter().map(|e| json!({ "t_ms": r3(e.t_ms), "level": e.level, "kind": e.kind, "msg": e.msg })).collect();
        json!({
            "schema": 1,
            "session": Value::Object(session),
            "plays": self.plays,
            "in_progress": self.live,
            "events": events,
            "events_dropped": self.events_dropped,
        })
    }
}

static STATE: Mutex<State> = Mutex::new(State::new());

fn state() -> std::sync::MutexGuard<'static, State> {
    STATE.lock().unwrap_or_else(|p| p.into_inner())
}

/// Times the music clock waited for the decode: how many, and the total in microseconds.
static GATE_WAITS: AtomicU64 = AtomicU64::new(0);
static GATE_WAIT_US: AtomicU64 = AtomicU64::new(0);

/// The music clock waited `ms` for the decode (see `music_gate`).
pub fn note_gate_wait(ms: f64) {
    GATE_WAITS.fetch_add(1, Ordering::Relaxed);
    GATE_WAIT_US.fetch_add((ms.max(0.0) * 1000.0) as u64, Ordering::Relaxed);
}

/// (count, total ms) of the gate waits so far in the run; a play takes the difference to its start.
pub fn gate_waits() -> (u64, f64) {
    (GATE_WAITS.load(Ordering::Relaxed), GATE_WAIT_US.load(Ordering::Relaxed) as f64 / 1000.0)
}

/// `%APPDATA%\osu-rs\diagnostics` (or the folder `OSU_RS_DIAG_DIR` names).
pub fn dir() -> Option<PathBuf> {
    if let Some(p) = std::env::var_os("OSU_RS_DIAG_DIR") {
        return Some(PathBuf::from(p));
    }
    crate::paths::app_data_dir().map(|d| d.join("diagnostics"))
}

/// Starts the log for this run: the machine's facts and the file name. Call once, early in `main`. Without it
/// nothing is ever written (offscreen runs and tests do not call it).
pub fn init() {
    start_mem_log();
    init_in(dir());
}

/// [`init`] with the folder named (tests).
fn init_in(dir: Option<PathBuf>) {
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap_or_default();
    let (y, mo, d, h, mi, s) = utc_parts(now.as_secs());
    let mut m = Map::new();
    m.insert("app".into(), json!({ "name": "osu-rs", "version": env!("CARGO_PKG_VERSION"), "git": env!("OSU_RS_GIT") }));
    m.insert("started_utc".into(), json!(format!("{y:04}-{mo:02}-{d:02}T{h:02}:{mi:02}:{s:02}Z")));
    m.insert("os".into(), json!(os_version()));
    m.insert("cpu".into(), json!({ "name": cpu_name(), "logical_cores": std::thread::available_parallelism().map_or(0, |n| n.get()) }));
    m.insert("ram_mb".into(), json!(total_ram_mb()));
    let mut st = state();
    st.session = Some(m);
    st.dir = dir;
    st.file_name = format!("run-{y:04}{mo:02}{d:02}-{h:02}{mi:02}{s:02}.json");
}

/// Adds `key: value` to the session part (`gfx`, `window`, `audio`, `first_menu_frame_ms`, ...).
/// The window's size changed (startup, fullscreen switch, Alt+Enter): the log keeps the newest size, and whether it
/// covers the whole monitor (`monitor_width`/`monitor_height`, set at startup).
pub fn window_resized(width: u32, height: u32) {
    if let Some(Some(Value::Object(w))) = state().session.as_mut().map(|m| m.get_mut("window")) {
        let covers = w.get("monitor_width").and_then(Value::as_u64) == Some(u64::from(width)) && w.get("monitor_height").and_then(Value::as_u64) == Some(u64::from(height));
        w.insert("width".into(), width.into());
        w.insert("height".into(), height.into());
        w.insert("covers_monitor".into(), covers.into());
    }
}

pub fn session_set(key: &str, value: Value) {
    if let Some(m) = state().session.as_mut() {
        m.insert(key.to_string(), value);
    }
}

/// A named load step of the play being started (`map_loaded_ms`, `play_prepared_ms`, ...), in ms after the pick.
pub fn load_stage(name: &str, ms: f64) {
    state().stages.get_or_insert_with(Map::new).insert(name.to_string(), json!(r3(ms)));
}

/// A menu pick starts a new play's load steps.
pub fn load_begin() {
    state().stages = None;
}

/// The load steps noted since the pick.
pub fn load_stages() -> Value {
    Value::Object(state().stages.clone().unwrap_or_default())
}

/// A note for the event list (not printed).
pub fn info(kind: &str, msg: impl AsRef<str>) {
    state().push_event("info", kind, msg.as_ref());
}

/// A warning: printed to stderr as `eprintln!` did, and kept in the event list.
pub fn warn(msg: impl AsRef<str>) {
    let msg = msg.as_ref();
    crate::errsay!("{msg}");
    state().push_event("warn", "warning", msg);
}

/// `eprintln!` that also lands in the diagnostics event list.
#[macro_export]
macro_rules! diag_warn {
    ($($arg:tt)*) => { $crate::diag::warn(format!($($arg)*)) };
}

/// A finished play's record goes into the run.
pub fn end_play(record: Value) {
    let mut st = state();
    st.live = None;
    if st.plays.len() >= MAX_PLAYS {
        st.plays.remove(0);
    }
    st.plays.push(record);
}

/// The play that is paused or showing its results, for an export made meanwhile (`None` clears it).
pub fn set_live(record: Option<Value>) {
    state().live = record;
}

/// Writes the run file (temp file, then rename) and trims old ones. A failure is a warning, never fatal.
pub fn flush() {
    if let Err(e) = flush_inner() {
        warn(format!("diagnostics: not written: {e}"));
    }
}

fn flush_inner() -> Result<Option<PathBuf>, String> {
    // The settings lock is taken before ours: a settings warning holds theirs and then wants ours.
    let settings = settings_json();
    let (dir, name, json) = {
        let st = state();
        let Some(dir) = st.dir.clone() else { return Ok(None) };
        (dir, st.file_name.clone(), st.to_json(settings))
    };
    let path = dir.join(&name);
    write_atomic(&path, &serde_json::to_vec_pretty(&json).map_err(|e| e.to_string())?)?;
    trim_files(&dir, KEEP_FILES);
    Ok(Some(path))
}

/// Writes the run file, copies it to `latest.json` and returns that path. `Err` says why nothing was exported.
pub fn export() -> Result<PathBuf, String> {
    let Some(run) = flush_inner()? else { return Err("diagnostics are not on in this run".into()) };
    let latest = run.with_file_name("latest.json");
    let bytes = std::fs::read(&run).map_err(|e| format!("cannot read {}: {e}", run.display()))?;
    write_atomic(&latest, &bytes)?;
    info("export", format!("exported to {}", latest.display()));
    Ok(latest)
}

/// Exports, shows the path through `show` and opens Explorer on the file; the one thing the key and the options
/// button both do.
pub fn export_and_reveal(show: impl FnOnce(String)) {
    match export() {
        Ok(p) => {
            reveal(&p);
            show(format!("Diagnostics exported to {}", p.display()));
        }
        Err(e) => {
            warn(format!("diagnostics: export failed: {e}"));
            show(format!("Diagnostics export failed: {e}"));
        }
    }
}

/// Opens the file manager with `path` selected (Explorer on Windows; `xdg-open` on its folder elsewhere, which
/// cannot select the file). Failing to is no loss.
pub fn reveal(path: &Path) {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        let _ = std::process::Command::new("explorer.exe").raw_arg(format!("/select,\"{}\"", path.display())).spawn();
    }
    #[cfg(not(windows))]
    {
        let folder = path.parent().unwrap_or(path);
        let program = if cfg!(target_os = "macos") { "open" } else { "xdg-open" };
        let _ = std::process::Command::new(program).arg(folder).spawn();
    }
}

fn write_atomic(path: &Path, bytes: &[u8]) -> Result<(), String> {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir).map_err(|e| format!("cannot create {}: {e}", dir.display()))?;
    }
    let tmp = path.with_extension("json.tmp");
    std::fs::write(&tmp, bytes).map_err(|e| format!("cannot write {}: {e}", tmp.display()))?;
    std::fs::rename(&tmp, path).map_err(|e| format!("cannot replace {}: {e}", path.display()))
}

/// Keeps the newest `keep` files named `run-*.json` (the names sort by time) and deletes the rest.
pub fn trim_files(dir: &Path, keep: usize) {
    let Ok(rd) = std::fs::read_dir(dir) else { return };
    let mut names: Vec<String> = rd.flatten().map(|e| e.file_name().to_string_lossy().into_owned()).filter(|n| n.starts_with("run-") && n.ends_with(".json")).collect();
    names.sort();
    let extra = names.len().saturating_sub(keep);
    for n in names.into_iter().take(extra) {
        let _ = std::fs::remove_file(dir.join(n));
    }
}

fn settings_json() -> Value {
    let s = crate::settings::current();
    json!({
        "frame_limit": s.frame_limit.label(),
        "display_mode": s.display.label(),
        "offset_ms": s.offset_ms,
        "volume": { "master": r3(f64::from(s.master)), "music": r3(f64::from(s.music)), "effects": r3(f64::from(s.hitsound)) },
        "dim": r3(f64::from(s.dim)),
        "skin": s.skin,
        "cursor_size": r3(f64::from(s.cursor_size)),
        "exclusive_audio": s.exclusive_audio,
        "fast_mode": s.fast_mode,
        "raw_input": s.raw_input,
        "hit_lighting": s.hit_lighting,
    })
}

/// Unix seconds to a UTC calendar date and time of day (Howard Hinnant's days-to-civil algorithm).
pub fn utc_parts(unix_secs: u64) -> (i64, u32, u32, u32, u32, u32) {
    let days = (unix_secs / 86_400) as i64;
    let rem = (unix_secs % 86_400) as u32;
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let m = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    let y = yoe + era * 400 + i64::from(m <= 2);
    (y, m, d, rem / 3600, rem % 3600 / 60, rem % 60)
}

// ---------------------------------------------------------------------------------------------------------------
// Machine facts (Windows)

#[cfg(windows)]
fn reg_string(sub: &str, name: &str) -> Option<String> {
    crate::stable::reg_string(windows::Win32::System::Registry::HKEY_LOCAL_MACHINE, sub, Some(name)).map(|s| s.trim().to_string())
}

#[cfg(windows)]
fn os_version() -> String {
    let k = r"SOFTWARE\Microsoft\Windows NT\CurrentVersion";
    let part = |n: &str| reg_string(k, n).unwrap_or_default();
    let (name, build) = (part("ProductName"), part("CurrentBuildNumber"));
    // The registry still says "Windows 10" on Windows 11 (builds from 22000).
    let name = if build.parse::<u32>().is_ok_and(|b| b >= 22_000) { name.replacen("Windows 10", "Windows 11", 1) } else { name };
    format!("{name} {} (build {build})", part("DisplayVersion")).replace("  ", " ")
}

#[cfg(windows)]
fn cpu_name() -> String {
    reg_string(r"HARDWARE\DESCRIPTION\System\CentralProcessor\0", "ProcessorNameString").unwrap_or_default()
}

#[cfg(windows)]
fn total_ram_mb() -> u64 {
    use windows::Win32::System::SystemInformation::{GlobalMemoryStatusEx, MEMORYSTATUSEX};
    let mut m = MEMORYSTATUSEX { dwLength: std::mem::size_of::<MEMORYSTATUSEX>() as u32, ..Default::default() };
    // SAFETY: `m` is a MEMORYSTATUSEX whose `dwLength` holds its size.
    if unsafe { GlobalMemoryStatusEx(&mut m) }.is_ok() { m.ullTotalPhys / (1024 * 1024) } else { 0 }
}

/// Working set and private bytes of this process.
#[cfg(windows)]
pub fn mem_now() -> Option<Mem> {
    use windows::Win32::System::ProcessStatus::{GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS, PROCESS_MEMORY_COUNTERS_EX};
    use windows::Win32::System::Threading::GetCurrentProcess;
    let mut c = PROCESS_MEMORY_COUNTERS_EX { cb: std::mem::size_of::<PROCESS_MEMORY_COUNTERS_EX>() as u32, ..Default::default() };
    // SAFETY: PROCESS_MEMORY_COUNTERS_EX starts with the fields of PROCESS_MEMORY_COUNTERS and `cb` holds its size,
    // so the call fills the longer struct; GetCurrentProcess is a pseudo handle that needs no closing.
    unsafe { GetProcessMemoryInfo(GetCurrentProcess(), (&mut c as *mut PROCESS_MEMORY_COUNTERS_EX).cast::<PROCESS_MEMORY_COUNTERS>(), c.cb) }.ok()?;
    Some(Mem { working_set: c.WorkingSetSize as u64, footprint: c.PrivateUsage as u64 })
}

/// Bytes this process has asked the disk (or the file cache) to read so far.
#[cfg(windows)]
pub fn io_read_bytes() -> Option<u64> {
    use windows::Win32::System::Threading::{GetCurrentProcess, GetProcessIoCounters, IO_COUNTERS};
    let mut c = IO_COUNTERS::default();
    // SAFETY: one out-value; the pseudo handle needs no closing.
    unsafe { GetProcessIoCounters(GetCurrentProcess(), &mut c) }.ok()?;
    Some(c.ReadTransferCount)
}
#[cfg(target_os = "linux")]
pub fn io_read_bytes() -> Option<u64> {
    let text = std::fs::read_to_string("/proc/self/io").ok()?;
    text.lines().find_map(|l| l.strip_prefix("read_bytes:")).and_then(|v| v.trim().parse().ok())
}
#[cfg(not(any(windows, target_os = "linux", target_os = "macos")))]
pub fn io_read_bytes() -> Option<u64> {
    None
}

/// `OSU_RS_MEM_LOG=1`: from the start of the run, a line on stderr every 3 s with the memory, the disk reads and the GPU memory (for
/// finding what holds memory or reads, in any screen).
fn start_mem_log() {
    if std::env::var_os("OSU_RS_MEM_LOG").is_none() {
        return;
    }
    let _ = std::thread::Builder::new().name("osu-rs memory log".into()).spawn(|| {
        let t = std::time::Instant::now();
        loop {
            std::thread::sleep(Duration::from_secs(3));
            if let Some(m) = mem_now() {
                let _ = std::io::Write::write_fmt(&mut std::io::stderr(), format_args!("t {:.0}s ", t.elapsed().as_secs_f64()));
                log_mem_line(m);
            }
        }
    });
}

/// The `OSU_RS_MEM_LOG` line: working set, process memory footprint, bytes read since start and the GPU memory by kind, in MB.
fn log_mem_line(m: Mem) {
    let mb = |b: u64| b as f64 / (1024.0 * 1024.0);
    let g = osu_render::gpu_memory();
    crate::errsay!(
        "mem: ws {:.0} {FOOTPRINT_LABEL} {:.0} read {:.1} | gpu {:.0} (ui pages {:.0}, image pages {:.0}, glyphs {:.0}, pictures {:.0}, frame buffers {:.0}, depth {:.0}, target {:.0}, buffers {:.0})",
        mb(m.working_set), mb(m.footprint), mb(io_read_bytes().unwrap_or(0)), mb(g.total()), mb(g.ui_pages), mb(g.image_pages), mb(g.glyph_atlas), mb(g.pictures), mb(g.frame_buffers), mb(g.depth), mb(g.target), mb(g.buffers)
    );
}

/// CPU time (user plus kernel) this process has used, in ms.
#[cfg(windows)]
pub fn process_cpu_ms() -> Option<f64> {
    use windows::Win32::Foundation::FILETIME;
    use windows::Win32::System::Threading::{GetCurrentProcess, GetProcessTimes};
    let (mut c, mut e, mut k, mut u) = (FILETIME::default(), FILETIME::default(), FILETIME::default(), FILETIME::default());
    // SAFETY: four FILETIME out-values; the pseudo handle needs no closing.
    unsafe { GetProcessTimes(GetCurrentProcess(), &mut c, &mut e, &mut k, &mut u) }.ok()?;
    let t = |f: FILETIME| ((u64::from(f.dwHighDateTime) << 32) | u64::from(f.dwLowDateTime)) as f64 / 10_000.0;
    Some(t(k) + t(u))
}

#[cfg(target_os = "linux")]
fn os_version() -> String {
    std::fs::read_to_string("/etc/os-release")
        .ok()
        .and_then(|t| t.lines().find_map(|l| l.strip_prefix("PRETTY_NAME=")).map(|v| v.trim().trim_matches('"').to_string()))
        .unwrap_or_else(|| "Linux".to_string())
}
#[cfg(target_os = "linux")]
fn cpu_name() -> String {
    std::fs::read_to_string("/proc/cpuinfo")
        .ok()
        .and_then(|t| t.lines().find_map(|l| l.strip_prefix("model name")).and_then(|l| l.split(':').nth(1)).map(|v| v.trim().to_string()))
        .unwrap_or_default()
}
#[cfg(target_os = "linux")]
fn total_ram_mb() -> u64 {
    std::fs::read_to_string("/proc/meminfo")
        .ok()
        .and_then(|t| t.lines().find_map(|l| l.strip_prefix("MemTotal:")).and_then(|l| l.split_whitespace().next()).and_then(|v| v.parse::<u64>().ok()))
        .map(|kb| kb / 1024)
        .unwrap_or(0)
}
#[cfg(target_os = "linux")]
pub fn mem_now() -> Option<Mem> {
    // /proc/self/statm: total, resident, shared pages; the page size from sysconf.
    unsafe extern "C" {
        fn sysconf(name: i32) -> i64;
    }
    // SAFETY: `sysconf` is a thread-safe libc query with no pointer arguments.
    let page = unsafe { sysconf(30) }; // _SC_PAGESIZE on Linux/glibc
    if page <= 0 {
        return None;
    }
    let text = std::fs::read_to_string("/proc/self/statm").ok()?;
    let mut f = text.split_whitespace().filter_map(|v| v.parse::<u64>().ok());
    let _total = f.next()?;
    let resident = f.next()? * page as u64;
    let shared = f.next()? * page as u64;
    Some(Mem { working_set: resident, footprint: resident.saturating_sub(shared) })
}
#[cfg(target_os = "linux")]
pub fn process_cpu_ms() -> Option<f64> {
    unsafe extern "C" {
        fn sysconf(name: i32) -> i64;
    }
    // SAFETY: `sysconf` is a thread-safe libc query with no pointer arguments.
    let ticks = unsafe { sysconf(2) }; // _SC_CLK_TCK on Linux/glibc
    if ticks <= 0 {
        return None;
    }
    let text = std::fs::read_to_string("/proc/self/stat").ok()?;
    let after = text.rsplit(')').nth(1)?;
    let fields: Vec<&str> = after.split_whitespace().collect();
    // fields[0] is state (field 3 overall); utime is field 14, stime field 15.
    let utime: u64 = fields.get(11)?.parse().ok()?;
    let stime: u64 = fields.get(12)?.parse().ok()?;
    Some((utime + stime) as f64 * 1000.0 / ticks as f64)
}

#[cfg(target_os = "macos")]
mod macos;
#[cfg(target_os = "macos")]
pub use macos::{io_read_bytes, mem_now, process_cpu_ms};
#[cfg(target_os = "macos")]
use macos::{cpu_name, os_version, total_ram_mb};

#[cfg(not(any(windows, target_os = "linux", target_os = "macos")))]
fn os_version() -> String {
    String::new()
}
#[cfg(not(any(windows, target_os = "linux", target_os = "macos")))]
fn cpu_name() -> String {
    String::new()
}
#[cfg(not(any(windows, target_os = "linux", target_os = "macos")))]
fn total_ram_mb() -> u64 {
    0
}
#[cfg(not(any(windows, target_os = "linux", target_os = "macos")))]
pub fn mem_now() -> Option<Mem> {
    None
}
#[cfg(not(any(windows, target_os = "linux", target_os = "macos")))]
pub fn process_cpu_ms() -> Option<f64> {
    None
}

/// One line of the GPU memory by kind and the last frame's fill numbers (`OSU_RS_GPU_REPORT=1` in an offscreen run).
pub fn gpu_report_line(s: &osu_render::FrameStats, size: (u32, u32)) -> String {
    let m = osu_render::gpu_memory();
    let mb = |b: u64| b as f64 / (1024.0 * 1024.0);
    let area = f64::from(size.0) * f64::from(size.1);
    format!(
        "gpu: memory {:.1} MB (ui pages {:.1}, image pages {:.1}, glyph atlas {:.1}, pictures {:.1}, frame buffers {:.1}, depth {:.1}, target {:.1}, buffers {:.1}); fill {:.2}x quads + {:.2}x passes of {}x{}, {} big quads ({:.2}x), {} draws, {} instances",
        mb(m.total()),
        mb(m.ui_pages),
        mb(m.image_pages),
        mb(m.glyph_atlas),
        mb(m.pictures),
        mb(m.frame_buffers),
        mb(m.depth),
        mb(m.target),
        mb(m.buffers),
        s.fill_px as f64 / area,
        s.pass_px as f64 / area,
        size.0,
        size.1,
        s.big_quads,
        s.big_quad_px as f64 / area,
        s.draw_calls,
        s.instances
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn buckets_cover_their_values() {
        for us in [0u64, 1, 15, 16, 17, 31, 32, 100, 999, 8_333, 16_667, 1_000_000, 123_456_789] {
            let (lo, hi) = bucket_range(bucket_of(us));
            assert!(lo <= us && us <= hi, "{us} not in {lo}..={hi}");
        }
    }

    #[test]
    fn the_json_has_its_top_level_keys_and_events_are_capped() {
        let mut st = State::new();
        for i in 0..(MAX_EVENTS + 7) {
            st.push_event("warn", "warning", &format!("w{i}"));
        }
        st.plays.push(json!({ "outcome": "quit" }));
        let v = st.to_json(json!({}));
        for k in ["schema", "session", "plays", "in_progress", "events", "events_dropped"] {
            assert!(v.get(k).is_some(), "missing {k}");
        }
        assert_eq!(v["events"].as_array().unwrap().len(), MAX_EVENTS);
        assert_eq!(v["events_dropped"], 7);
        assert_eq!(v["events"][0]["msg"], "w7");
        assert!(v["session"].get("settings").is_some());
        let play = PlayDiag::default().to_json();
        for k in ["frame_interval", "frame_interval_over", "frame_work", "input_delay", "clock_backwards", "memory_mb", "cpu_ms", "wall_ms"] {
            assert!(play.contains_key(k), "play lacks {k}");
        }
    }

    #[test]
    fn a_file_is_written_whole_and_replaced() {
        let d = tempfile::tempdir().unwrap();
        let p = d.path().join("sub").join("run-1.json");
        write_atomic(&p, b"{\"a\":1}").unwrap();
        write_atomic(&p, b"{\"a\":2}").unwrap();
        assert_eq!(std::fs::read_to_string(&p).unwrap(), "{\"a\":2}");
        assert!(!p.with_extension("json.tmp").exists());
    }

    #[test]
    fn an_export_writes_the_run_file_and_latest() {
        let d = tempfile::tempdir().unwrap();
        init_in(Some(d.path().join("diagnostics")));
        let mut p = PlayDiag::default();
        p.begin();
        p.frame_interval(Duration::from_millis(5));
        let mut record = p.to_json();
        record.insert("outcome".into(), json!("quit"));
        end_play(Value::Object(record));
        info("test", "a note");
        let latest = export().unwrap();
        assert_eq!(latest.file_name().unwrap(), "latest.json");
        let v: Value = serde_json::from_slice(&std::fs::read(&latest).unwrap()).unwrap();
        for k in ["schema", "session", "plays", "events"] {
            assert!(v.get(k).is_some(), "missing {k}");
        }
        assert!(v["session"]["app"]["version"].is_string());
        assert!(v["session"]["started_utc"].as_str().unwrap().ends_with('Z'));
        assert!(v["plays"][0]["frame_interval"]["count"] == 1);
        let runs: Vec<_> = std::fs::read_dir(latest.parent().unwrap()).unwrap().flatten().filter(|e| e.file_name().to_string_lossy().starts_with("run-")).collect();
        assert_eq!(runs.len(), 1);
    }

    #[test]
    fn long_event_text_is_cut() {
        let mut st = State::new();
        st.push_event("info", "k", &"x".repeat(5000));
        assert_eq!(st.events[0].msg.chars().count(), MAX_EVENT_CHARS);
    }
}
