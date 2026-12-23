//! `ReplayPasses` (the pass iterator with a host step) against the copy of the pass generation that `osu-lazer/src/playfield/replay.rs`
//! carried (kept here as `Old*`, times only), and against `run_replay` at the default step.
//! Both time models apply the platform offset after interpolation, as in lazer's FramedBeatmapClock.

use osu_core::{load_playable, Mods};
use osu_judge::{golden, run_replay, ReferenceClock, ReplayFrame, ReplayPasses, HOST_STEP_MS, SIXTY_FRAME_TIME};
use std::path::PathBuf;
use std::sync::Arc;

fn root() -> PathBuf {
    crate::manifest_dir().join("../..")
}

struct OldClock {
    step: f64,
    time: f64,
    started: bool,
    source: Option<f64>,
}

impl OldClock {
    fn next_time(&mut self) -> f64 {
        if !self.started {
            self.started = true;
        } else if let Some(source) = &mut self.source {
            *source += self.step;
            let current = self.time + self.step;
            let amount = 1.0 - 0.5_f64.powf(self.step / 80.0);
            self.time = (current + (*source - current) * amount).max(self.time);
        } else {
            self.time += self.step;
        }
        // lazer: DecouplingFramedClock.ProcessFrame hands over at raw track time zero.
        if self.source.is_none() && self.time >= 0.0 {
            self.source = Some(self.time - self.step);
        }
        self.time + 15.0
    }
}

struct OldDriver {
    frames: Vec<ReplayFrame>,
    index: isize,
    current: f64,
    clock: OldClock,
    gameplay_start: f64,
    reference: f64,
    manual: f64,
    started: bool,
    done: bool,
}

impl OldDriver {
    fn ft(&self, i: isize) -> f64 {
        if i < 0 {
            f64::NEG_INFINITY
        } else if i as usize >= self.frames.len() {
            f64::INFINITY
        } else {
            self.frames[i as usize].time
        }
    }

    fn set(&mut self, mut time: f64) -> f64 {
        let (s, e) = (self.ft(self.index), self.ft(self.index + 1));
        if e <= time {
            time = e;
            self.index += 1;
        } else if time < s && self.current == s {
            self.index -= 1;
        }
        self.current = time.clamp(self.ft(self.index), self.ft(self.index + 1));
        self.current
    }

    fn next(&mut self) -> (f64, f64) {
        if !self.started {
            self.started = true;
            self.reference = self.clock.next_time();
            self.manual = self.set(self.reference);
            self.done = true;
            return (self.manual, self.reference);
        }
        if self.done {
            self.reference = self.clock.next_time();
        }
        let mut proposed = self.reference;
        if self.manual < self.gameplay_start {
            proposed = self.gameplay_start.min(proposed);
        } else if (self.manual - proposed).abs() > SIXTY_FRAME_TIME * 1.2 {
            proposed = if proposed > self.manual { proposed.min(self.manual + SIXTY_FRAME_TIME) } else { proposed.max(self.manual - SIXTY_FRAME_TIME) };
        }
        let time = self.set(proposed);
        self.manual = time;
        self.done = time == self.reference;
        (time, self.reference)
    }
}

fn load(name: &str) -> (Arc<osu_core::PlayableBeatmap>, Vec<ReplayFrame>) {
    let map = std::fs::read(root().join(format!("reference/maps/{name}.osu"))).expect("reference map");
    let playable = Arc::new(load_playable(&map, &Mods::none()).expect("map"));
    let doc: serde_json::Value = serde_json::from_slice(&std::fs::read(root().join(format!("reference/golden/{name}.NM.autoplay.json"))).expect("autoplay golden")).expect("json");
    (playable, golden::parse_frames(&doc).expect("frames").frames)
}

#[test]
fn four_ms_passes_equal_the_playfield_driver_with_offset_after_interpolation() {
    for name in ["linear", "repeat_sliders"] {
        let (map, frames) = load(name);
        let first = &map.objects[0];
        let mut old = OldDriver {
            frames: frames.clone(),
            index: -1,
            current: f64::NEG_INFINITY,
            clock: OldClock { step: 4.0, time: (first.start_time - 2000.0).min(0.0) - 15.0, started: false, source: None },
            gameplay_start: first.start_time - 2000.0,
            reference: 0.0,
            manual: 0.0,
            started: false,
            done: true,
        };
        let new = ReplayPasses::new(&frames, first.start_time, first.time_preempt, 4.0);
        let mut n = 0;
        for p in new.take(20_000) {
            let (t, r) = old.next();
            assert_eq!((p.time, p.reference), (t, r), "{name} pass {n}");
            assert_eq!(p.input.time, t);
            n += 1;
        }
        assert!(n == 20_000 && old.manual > 10_000.0, "{name}: only reached {}", old.manual);
    }
}

#[test]
fn default_step_passes_equal_run_replay() {
    for name in ["linear", "repeat_sliders", "spinner_heavy"] {
        let (map, frames) = load(name);
        let out = run_replay(Arc::clone(&map), &frames);
        let first = &map.objects[0];
        let new: Vec<f64> = ReplayPasses::new(&frames, first.start_time, first.time_preempt, HOST_STEP_MS).take(out.passes.len()).map(|p| p.time).collect();
        assert_eq!(new, out.passes, "{name}");
    }
}

/// The derived hand-over at rate 1 and a 16 ms host step: the decoupled time (the final time minus the
/// 15 ms platform offset at rate 1) reaches 0, so the source starts at the first pass at or after 15 ms.
fn counting_clock(first: f64, n: usize) -> Vec<f64> {
    let (mut time, mut source) = ((first - 2000.0).min(0.0) - 15.0, None::<f64>);
    let mut out = Vec::new();
    for i in 0..n {
        if i > 0 {
            if let Some(s) = &mut source {
                *s += 16.0;
                let cur = time + 16.0;
                let amount = 1.0 - 0.5_f64.powf(16.0 / 80.0);
                time = (cur + (*s - cur) * amount).max(time);
            } else {
                time += 16.0;
            }
        }
        if source.is_none() && time >= 0.0 {
            source = Some(time - 16.0);
        }
        out.push(time + 15.0);
    }
    out
}

#[test]
fn the_16_ms_clock_hands_over_on_the_first_non_negative_track_time() {
    for k in 0..400 {
        let first = 1000.0 + k as f64 * 7.3;
        let mut c = ReferenceClock::new(first);
        let new: Vec<f64> = (0..300).map(|_| c.next_time()).collect();
        assert_eq!(new, counting_clock(first, 300), "first object at {first}");
    }
    for first in [0.0, 16.0, 173.0, 1984.0, 2000.0, 2016.0, 2015.5] {
        let mut c = ReferenceClock::new(first);
        let new: Vec<f64> = (0..300).map(|_| c.next_time()).collect();
        assert_eq!(new, counting_clock(first, 300), "first object at {first}");
    }
}

