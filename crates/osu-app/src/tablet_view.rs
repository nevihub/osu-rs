//! Pen / tablet timing: how steadily raw mouse reports arrive and how long a report waits before a game frame uses
//! its cursor position. Shown in the stats overlay (Ctrl+F11) and in the run file's `tablet` object.
//!
//! A pen driver such as OpenTabletDriver injects absolute mouse moves, so the game sees them as raw mouse reports.
//! The raw-input thread stamps each report that moved the cursor with `QueryPerformanceCounter` and drops the stamp
//! into [`RING`] (a fixed array of atomics: no lock, no allocation). The window thread calls [`Tablet::update`]
//! once per frame with the frame's own counter value; it reads the new stamps, and records
//!   * the gap between consecutive reports (a gap over [`IDLE_GAP_MS`] is the pen resting, not a late report, and is skipped),
//!   * the time from each report's stamp to the frame (every report counts: a frame at 144 Hz takes about seven
//!     1000 Hz reports, the oldest of them waited longest).
//!
//! Everything is in fixed-size histograms. Reports stamped after the frame's counter value wait for the next frame.
//!
//! Not measured: the time from the pen to Windows (USB, firmware, driver, OpenTabletDriver).

use crate::diag::Hist;
use serde_json::{json, Value};
use std::sync::atomic::{AtomicU64, Ordering};

/// Reports the ring remembers: one second of an 8 kHz pen.
pub const CAPACITY: usize = 8192;
/// A gap longer than this between two reports is the pen idle (or out of range), not a timing fault.
pub const IDLE_GAP_MS: f64 = 250.0;
/// Shown for a number that has no data.
pub const NO_DATA: &str = "-";

/// The stamps from the raw-input thread to the window thread. One writer, one reader.
pub struct Ring {
    /// `(qpc << 1) | absolute`; slot `n % CAPACITY` holds report number `n`.
    slots: [AtomicU64; CAPACITY],
    /// Reports written so far.
    written: AtomicU64,
}

/// The ring the raw-input thread writes.
pub static RING: Ring = Ring::new();

impl Ring {
    pub const fn new() -> Self {
        Ring { slots: [const { AtomicU64::new(0) }; CAPACITY], written: AtomicU64::new(0) }
    }

    /// A raw mouse report that moved the cursor arrived at counter value `qpc`. `absolute` is
    /// `MOUSE_MOVE_ABSOLUTE`. Raw-input thread only.
    pub fn note(&self, qpc: i64, absolute: bool) {
        let n = self.written.load(Ordering::Relaxed);
        self.slots[(n % CAPACITY as u64) as usize].store(((qpc.max(0) as u64) << 1) | u64::from(absolute), Ordering::Relaxed);
        self.written.store(n + 1, Ordering::Release);
    }
}

impl Default for Ring {
    fn default() -> Self {
        Self::new()
    }
}

/// One stretch of numbers: the last second, or the whole run.
#[derive(Clone, Default)]
struct Win {
    gap: Hist,
    to_game: Hist,
    reports: u64,
    absolute: u64,
    /// Seconds the window covered.
    span: f64,
}

impl Win {
    fn kind(&self) -> &'static str {
        match (self.absolute, self.reports - self.absolute) {
            (0, 0) => NO_DATA,
            (_, 0) => "absolute",
            (0, _) => "relative",
            _ => "mixed",
        }
    }
}

/// The window thread's side: reads the ring, keeps the last second and the run.
pub struct Tablet {
    read: u64,
    prev: Option<u64>,
    lost: u64,
    since: f64,
    cur: Win,
    last: Win,
    run: Win,
}

impl Default for Tablet {
    fn default() -> Self {
        Self { read: 0, prev: None, lost: 0, since: 0.0, cur: Win::default(), last: Win::default(), run: Win::default() }
    }
}

impl Tablet {
    /// Takes the reports stamped up to `frame_qpc` (the frame's counter value when it read input). `ticks_per_ms`
    /// is the counter's frequency over 1000, `now_s` any steady clock in seconds (it rolls the one-second window).
    /// The only allocation-free work per frame: a few loads and histogram increments per report.
    pub fn update(&mut self, ring: &Ring, frame_qpc: i64, ticks_per_ms: f64, now_s: f64) {
        let written = ring.written.load(Ordering::Acquire);
        if written - self.read > CAPACITY as u64 {
            self.lost += written - CAPACITY as u64 - self.read;
            self.read = written - CAPACITY as u64;
            self.prev = None;
        }
        let frame = frame_qpc.max(0) as u64;
        while self.read < written {
            let v = ring.slots[(self.read % CAPACITY as u64) as usize].load(Ordering::Relaxed);
            let (stamp, absolute) = (v >> 1, v & 1 == 1);
            if stamp > frame {
                break;
            }
            // The writer lapped the slot while it was read: that report is gone.
            if ring.written.load(Ordering::Acquire) - self.read > CAPACITY as u64 {
                self.lost += 1;
                self.read += 1;
                self.prev = None;
                continue;
            }
            self.read += 1;
            let gap_ms = self.prev.map(|p| stamp.saturating_sub(p) as f64 / ticks_per_ms);
            self.prev = Some(stamp);
            let wait_ms = (frame - stamp) as f64 / ticks_per_ms;
            for w in [&mut self.cur, &mut self.run] {
                w.reports += 1;
                w.absolute += u64::from(absolute);
                w.to_game.record_ms(wait_ms);
                if let Some(g) = gap_ms.filter(|g| *g <= IDLE_GAP_MS) {
                    w.gap.record_ms(g);
                }
            }
        }
        if now_s - self.since >= 1.0 {
            self.cur.span = now_s - self.since;
            self.last = std::mem::take(&mut self.cur);
            self.since = now_s;
        }
        self.cur.span = now_s - self.since;
        self.run.span = now_s;
    }

    /// The window the rows read: the second in progress once it is half done, else the one before it.
    fn shown(&self) -> &Win {
        if self.cur.span >= 0.5 { &self.cur } else { &self.last }
    }

    /// The overlay rows: the first is the start of a group (see `overlay::group_start`).
    pub fn overlay_rows(&self) -> Vec<(&'static str, String)> {
        let w = self.shown();
        if w.reports == 0 || w.span <= 0.0 {
            return vec![("Pen reports/s", NO_DATA.into())];
        }
        let two = |h: &Hist, a: fn(&Hist) -> f64, b: fn(&Hist) -> f64| {
            if h.count() == 0 { NO_DATA.to_string() } else { format!("{:.2} / {:.2} ms", a(h), b(h)) }
        };
        vec![
            ("Pen reports/s", format!("{:.0}", w.reports as f64 / w.span)),
            ("  gap avg / max", two(&w.gap, Hist::avg_ms, Hist::max_ms)),
            ("  gap p99", if w.gap.count() == 0 { NO_DATA.into() } else { format!("{:.2} ms", w.gap.percentile_ms(99.0)) }),
            ("  to game avg / max", two(&w.to_game, Hist::avg_ms, Hist::max_ms)),
            ("  report type", w.kind().into()),
        ]
    }

    /// The `tablet` object of the run file: the whole run so far.
    pub fn to_json(&self) -> Value {
        let stat = |h: &Hist| json!({ "count": h.count(), "avg_ms": r3(h.avg_ms()), "p99_ms": r3(h.percentile_ms(99.0)), "max_ms": r3(h.max_ms()) });
        json!({
            "note": "Raw mouse reports that moved the cursor, as the raw-input thread saw them (QPC stamps). gap = time between consecutive reports (gaps over 250 ms, the pen resting, are left out); report_to_game = time from a report's stamp to the game frame that read input after it (every report counts, so a frame that takes several reports counts each one's wait). report_type: absolute when the reports carry MOUSE_MOVE_ABSOLUTE (OpenTabletDriver in Absolute mode). The time from the pen to Windows (pen firmware, USB, driver, OpenTabletDriver) is NOT included. Cumulative over the run so far.",
            "reports": self.run.reports,
            "reports_lost": self.lost,
            "report_type": self.run.kind(),
            "gap_ms": stat(&self.run.gap),
            "report_to_game_ms": stat(&self.run.to_game),
        })
    }
}

fn r3(v: f64) -> f64 {
    if v.is_finite() { (v * 1000.0).round() / 1000.0 } else { 0.0 }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 10 MHz counter, like QPC on Windows: 10_000 ticks per ms.
    const TPMS: f64 = 10_000.0;
    fn t(ms: f64) -> i64 {
        (ms * TPMS) as i64
    }

    /// A second of a 1000 Hz stream with one 8 ms gap, read by 7 ms frames.
    fn run_1000hz() -> Tablet {
        let ring = Ring::new();
        let mut tab = Tablet::default();
        let mut stamps = vec![];
        let mut at: f64 = 1.0;
        while at < 1000.0 {
            stamps.push(at);
            at += if (at - 500.0).abs() < 0.5 { 8.0 } else { 1.0 };
        }
        let mut next = 0;
        let mut frame = 7.0;
        while frame <= 1000.0 {
            while next < stamps.len() && stamps[next] <= frame + 0.5 {
                ring.note(t(stamps[next]), true);
                next += 1;
            }
            tab.update(&ring, t(frame), TPMS, frame / 1000.0);
            frame += 7.0;
        }
        tab.update(&ring, t(1001.0), TPMS, 1.001);
        tab
    }

    #[test]
    fn a_1000hz_stream_with_one_8ms_gap() {
        let tab = run_1000hz();
        let rows = tab.overlay_rows();
        assert_eq!(rows[0].0, "Pen reports/s");
        let rate: f64 = rows[0].1.parse().unwrap();
        assert!((rate - 1000.0).abs() < 20.0, "{rate}");
        assert_eq!(tab.run.gap.max_ms(), 8.0);
        assert!(tab.run.gap.avg_ms() > 1.0 && tab.run.gap.avg_ms() < 1.02);
        assert!(tab.run.to_game.max_ms() <= 7.5 && tab.run.to_game.max_ms() > 5.0, "{}", tab.run.to_game.max_ms());
        assert_eq!(rows[1].0, "  gap avg / max");
        assert!(rows[1].1.ends_with(" / 8.00 ms"), "{}", rows[1].1);
        assert_eq!(rows[4].1, "absolute");
        assert!(rows.iter().all(|(a, b)| a.is_ascii() && b.is_ascii()));
        let j = tab.to_json();
        assert_eq!(j["gap_ms"]["max_ms"], 8.0);
        assert_eq!(j["report_type"], "absolute");
        assert_eq!(j["reports_lost"], 0);
        assert!(j["note"].as_str().unwrap().contains("NOT included"));
        assert_eq!(j["reports"], tab.run.reports);
    }

    #[test]
    fn a_133hz_stream_reads_about_7_5_ms_gaps() {
        let ring = Ring::new();
        let mut tab = Tablet::default();
        for i in 0..133 {
            let at = 1.0 + f64::from(i) * 1000.0 / 133.0;
            ring.note(t(at), false);
            tab.update(&ring, t(at + 2.0), TPMS, at / 1000.0);
        }
        tab.update(&ring, t(1100.0), TPMS, 1.001);
        let rows = tab.overlay_rows();
        let rate: f64 = rows[0].1.parse().unwrap();
        assert!((rate - 133.0).abs() < 3.0, "{rate}");
        assert!((tab.run.gap.avg_ms() - 7.52).abs() < 0.02);
        assert!((tab.run.to_game.avg_ms() - 2.0).abs() < 0.01);
        assert_eq!(rows[4].1, "relative");
    }

    #[test]
    fn no_reports_shows_dashes_and_idle_gaps_are_skipped() {
        let tab = Tablet::default();
        assert_eq!(tab.overlay_rows(), vec![("Pen reports/s", NO_DATA.to_string())]);
        assert_eq!(tab.to_json()["reports"], 0);
        let ring = Ring::new();
        let mut tab = Tablet::default();
        ring.note(t(1.0), true);
        ring.note(t(5000.0), true);
        tab.update(&ring, t(6000.0), TPMS, 6.0);
        assert_eq!(tab.run.reports, 2);
        assert_eq!(tab.run.gap.count(), 0);
        // After a quiet second the rows go back to "-".
        tab.update(&ring, t(8000.0), TPMS, 8.0);
        tab.update(&ring, t(9000.0), TPMS, 9.1);
        assert_eq!(tab.overlay_rows()[0].1, NO_DATA);
    }

    #[test]
    fn a_report_stamped_after_the_frame_waits_for_the_next() {
        let ring = Ring::new();
        let mut tab = Tablet::default();
        ring.note(t(10.0), true);
        tab.update(&ring, t(9.0), TPMS, 0.1);
        assert_eq!(tab.run.reports, 0);
        tab.update(&ring, t(12.0), TPMS, 0.2);
        assert_eq!(tab.run.reports, 1);
        assert_eq!(tab.run.to_game.max_ms(), 2.0);
    }

    #[test]
    fn a_full_ring_counts_what_was_lost() {
        let ring = Ring::new();
        let mut tab = Tablet::default();
        for i in 0..(CAPACITY as i64 + 10) {
            ring.note(i + 1, true);
        }
        tab.update(&ring, 1_000_000, TPMS, 0.1);
        assert_eq!(tab.to_json()["reports_lost"], 10);
        assert_eq!(tab.run.reports, CAPACITY as u64);
    }
}
