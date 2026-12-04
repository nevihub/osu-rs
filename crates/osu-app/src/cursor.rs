//! The auto cursor of watch mode.
//!
//! `// shortcut:` a stand-in until judging and replays arrive. It is a pure function of the time: it sits
//! on a circle at its hit time, rides the slider ball, circles the spinner centre, and glides between
//! objects with a smooth ease during the last 400 ms of the gap. It is not lazer's autoplay (no replay
//! frames, no spline), only something to look at.

use crate::playfield::{spinner_state, Playfield};
use osu_core::HitObjectKind;

const SPINNER_CURSOR_RADIUS: f32 = 50.0;
const CENTRE: [f32; 2] = [256.0, 192.0];
const GLIDE_MS: f64 = 400.0;

fn smooth(x: f64) -> f64 {
    let x = x.clamp(0.0, 1.0);
    x * x * (3.0 - 2.0 * x)
}

fn lerp(a: [f32; 2], b: [f32; 2], k: f64) -> [f32; 2] {
    let k = k as f32;
    [a[0] + (b[0] - a[0]) * k, a[1] + (b[1] - a[1]) * k]
}

/// Position of the object's own cursor path at `t` (within its time range).
fn inside(pf: &Playfield, i: usize, t: f64) -> [f32; 2] {
    let o = &pf.map.objects[i];
    match &o.kind {
        HitObjectKind::Circle => pf.object_pos(i),
        HitObjectKind::Slider(s) => pf.ball_pos(i, s, t),
        HitObjectKind::Spinner(sp) => {
            let (rot, _) = spinner_state(o, sp, t);
            let c = pf.object_pos(i);
            [c[0] + SPINNER_CURSOR_RADIUS * rot.cos() as f32, c[1] + SPINNER_CURSOR_RADIUS * rot.sin() as f32]
        }
    }
}

/// Cursor position in playfield coordinates at map time `t`.
pub fn auto_cursor(pf: &Playfield, t: f64) -> [f32; 2] {
    let objs = &pf.map.objects;
    if objs.is_empty() {
        return CENTRE;
    }
    let next = objs.partition_point(|o| o.start_time <= t);
    if next == 0 {
        let o = &objs[0];
        let k = smooth((t - (o.start_time - GLIDE_MS)) / GLIDE_MS);
        return lerp(CENTRE, inside(pf, 0, o.start_time), k);
    }
    let prev = next - 1;
    let po = &objs[prev];
    if t < po.end_time || next == objs.len() {
        return inside(pf, prev, t.min(po.end_time));
    }
    let from = inside(pf, prev, po.end_time);
    let no = &objs[next];
    let to = inside(pf, next, no.start_time);
    let glide = GLIDE_MS.min(no.start_time - po.end_time);
    lerp(from, to, smooth((t - (no.start_time - glide)) / glide.max(1.0)))
}

/// Most trail parts alive at once. lazer: CursorTrail.max_sprites.
const MAX_PARTS: usize = 2048;

/// How trail parts are laid down.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum TrailMode {
    /// lazer: CursorTrail with `InterpolateMovements`: a part every `interval` playfield units along the path
    /// (`Texture.DisplayWidth * CursorScale / 2.5 * IntervalMultiplier`), however many mouse events came.
    Spaced {
        interval: f32,
        /// lazer: `AvoidDrawingNearCursor`: no part in the last `interval` before the cursor.
        avoid_near_cursor: bool,
    },
    /// lazer: LegacyCursorTrail with `DisjointTrail`: one part at the cursor every 1000 / 60 ms.
    Disjoint,
}

/// lazer: ArgonCursorTrail: a 10 px dot, `IntervalMultiplier` 0.4, cursor scale 1.
// shortcut: the Argon cursor scale is taken as 1 (lazer: the gameplay cursor size); upgrade with the cursor size setting.
pub const ARGON_INTERVAL: f32 = 10.0 / 2.5 * 0.4;

/// The part of lazer's InputResampler this trail needs: it drops moves of under 2 px and short straight ones, and
/// passes every position once the input has fractions (it does: positions are in playfield units).
/// lazer: osu.Framework/Input/InputResampler.cs AddPosition (`ResampleRawInput` false).
#[derive(Default)]
struct Resampler {
    last_relevant: Option<[f32; 2]>,
    last_actual: Option<[f32; 2]>,
    raw: bool,
}

impl Resampler {
    fn add(&mut self, p: [f32; 2]) -> Option<[f32; 2]> {
        if self.raw {
            self.last_relevant = Some(p);
            self.last_actual = Some(p);
            return Some(p);
        }
        if p[0].fract() != 0.0 {
            self.raw = true;
        }
        let (Some(rel), Some(act)) = (self.last_relevant, self.last_actual) else {
            self.last_relevant = Some(p);
            self.last_actual = Some(p);
            return Some(p);
        };
        let diff = [p[0] - rel[0], p[1] - rel[1]];
        let distance = diff[0].hypot(diff[1]);
        let real = [p[0] - act[0], p[1] - act[1]];
        let real_len = real[0].hypot(real[1]);
        if real_len < 1.0 {
            return None;
        }
        self.last_actual = Some(p);
        let dot = (diff[0] / distance) * (real[0] / real_len) + (diff[1] / distance) * (real[1] / real_len);
        if (distance < 10.0 && dot > 0.7) || distance < 2.0 {
            return None;
        }
        self.last_relevant = Some(p);
        Some(p)
    }
}

/// The path the real mouse took lately, for the cursor trail: parts laid down the way lazer's `CursorTrail` does,
/// with the map time each was made at. However many mouse events arrive (a 8 kHz mouse sends many per frame), the
/// parts are spaced by the trail's interval, so their number is bounded by the path length, and by `MAX_PARTS`.
pub struct Trail {
    points: std::collections::VecDeque<(f64, [f32; 2])>,
    mode: TrailMode,
    /// How long a part lives, ms. lazer: `FadeDuration`.
    life_ms: f64,
    last_position: Option<[f32; 2]>,
    resampler: Resampler,
    /// Disjoint mode: where the cursor is and when a part was last made.
    current: Option<[f32; 2]>,
    last_part_t: f64,
}

impl Default for Trail {
    fn default() -> Self {
        Trail {
            points: Default::default(),
            mode: TrailMode::Spaced { interval: ARGON_INTERVAL, avoid_near_cursor: false },
            life_ms: 300.0,
            last_position: None,
            resampler: Resampler::default(),
            current: None,
            last_part_t: f64::NEG_INFINITY,
        }
    }
}

impl Trail {
    pub fn new() -> Self {
        Self::default()
    }

    /// Chooses how parts are laid down and how long they live (the skin decides both). Starts a new trail.
    pub fn set_mode(&mut self, mode: TrailMode, life_ms: f64) {
        self.mode = mode;
        self.life_ms = life_ms;
        self.clear();
    }

    pub fn mode(&self) -> TrailMode {
        self.mode
    }

    pub fn clear(&mut self) {
        self.points.clear();
        self.last_position = None;
        self.resampler = Resampler::default();
        self.current = None;
        self.last_part_t = f64::NEG_INFINITY;
    }

    /// The cursor is at `pos` at map time `t` (a mouse event or a frame). A time that goes backwards (a seek)
    /// starts a new trail.
    pub fn push(&mut self, t: f64, pos: [f32; 2]) {
        if self.points.back().is_some_and(|&(last_t, _)| t < last_t) || t < self.last_part_t {
            self.clear();
        }
        match self.mode {
            TrailMode::Disjoint => {
                self.current = Some(pos);
                // lazer: LegacyCursorTrail.Update, `disjoint_trail_time_separation`.
                if t - self.last_part_t >= 1000.0 / 60.0 {
                    self.last_part_t = t;
                    self.add_part(t, pos);
                }
            }
            TrailMode::Spaced { interval, avoid_near_cursor } => {
                // lazer: CursorTrail.AddTrail.
                let interval = interval.max(0.05);
                let Some(mut last) = self.last_position else {
                    self.last_position = Some(pos);
                    self.resampler.add(pos);
                    return;
                };
                if let Some(p2) = self.resampler.add(pos) {
                    let diff = [p2[0] - last[0], p2[1] - last[1]];
                    let distance = diff[0].hypot(diff[1]);
                    let dir = [diff[0] / distance, diff[1] / distance];
                    let stop_at = distance - if avoid_near_cursor { interval } else { 0.0 };
                    let origin = last;
                    let mut d = interval;
                    while d < stop_at {
                        last = [origin[0] + dir[0] * d, origin[1] + dir[1] * d];
                        self.add_part(t, last);
                        d += interval;
                    }
                    self.last_position = Some(last);
                }
            }
        }
        while self.points.front().is_some_and(|p| t - p.0 > self.life_ms) {
            self.points.pop_front();
        }
    }

    fn add_part(&mut self, t: f64, pos: [f32; 2]) {
        if self.points.len() == MAX_PARTS {
            self.points.pop_front();
        }
        self.points.push_back((t, pos));
    }

    /// How many parts are alive.
    pub fn len(&self) -> usize {
        self.points.len()
    }

    pub fn is_empty(&self) -> bool {
        self.points.is_empty()
    }

    /// The trail points as `(map time, position)`, oldest first.
    pub fn points(&self) -> impl Iterator<Item = (f64, [f32; 2])> + '_ {
        self.points.iter().copied()
    }

    /// Draws the trail as it looks at map time `t`, ending at `now_pos`.
    pub fn draw(&self, scene: &mut osu_render::Scene, t: f64, now_pos: [f32; 2]) {
        let mut prev: Option<[f32; 2]> = None;
        for &(pt, p) in &self.points {
            if let Some(a) = prev {
                crate::skin::cursor_trail_segment(scene, a, p, t - pt);
            }
            prev = Some(p);
        }
        if let Some(a) = prev {
            crate::skin::cursor_trail_segment(scene, a, now_pos, 0.0);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// An 8 kHz mouse (an event every 0.125 ms) sweeping across the playfield and back for two seconds; returns the
    /// most parts alive at once and how many events were fed.
    fn feed(trail: &mut Trail) -> (usize, usize) {
        let (mut most, mut events) = (0, 0);
        for i in 0..16_000 {
            let t = f64::from(i) * 0.125;
            // 256 units each way per 500 ms, with fractions (a real mouse in playfield units has them).
            let phase = (t / 500.0) % 2.0;
            let x = 40.0 + 256.0 * if phase < 1.0 { phase } else { 2.0 - phase } as f32 + 0.37;
            trail.push(t, [x, 120.0 + 0.61 * x]);
            events += 1;
            most = most.max(trail.len());
        }
        (most, events)
    }

    #[test]
    fn argon_trail_is_bounded_on_an_8_khz_mouse() {
        let mut t = Trail::new();
        let (most, events) = feed(&mut t);
        // 300 ms of the fastest motion: 256 units per 500 ms along x, 1.17x that along the path, 1.6 units apart.
        let bound = (0.3 * 256.0 / 0.5 * 1.17 / f64::from(ARGON_INTERVAL)).ceil() as usize + 2;
        println!("8 kHz feed: {events} events, at most {most} parts alive (bound {bound}; one per event would be {})", (300.0 / 0.125) as usize);
        assert!(most <= bound, "{most} > {bound}");
        assert!(most < 2400 / 4, "far fewer parts than events");
    }

    #[test]
    fn legacy_trails_are_bounded_on_an_8_khz_mouse() {
        let mut smooth = Trail::new();
        smooth.set_mode(TrailMode::Spaced { interval: 128.0 / 2.5, avoid_near_cursor: true }, 500.0);
        let (most, _) = feed(&mut smooth);
        let bound = (0.5_f64 * 256.0 / 0.5 * 1.17 / (128.0 / 2.5)).ceil() as usize + 2;
        println!("smooth legacy trail: at most {most} parts (bound {bound})");
        assert!(most <= bound, "{most} > {bound}");

        let mut disjoint = Trail::new();
        disjoint.set_mode(TrailMode::Disjoint, 150.0);
        let (most, _) = feed(&mut disjoint);
        println!("disjoint legacy trail: at most {most} parts");
        assert!(most <= 10, "{most}");
    }

    #[test]
    fn a_stationary_cursor_makes_no_parts_and_a_seek_starts_over() {
        let mut t = Trail::new();
        for i in 0..1000 {
            t.push(f64::from(i), [100.5, 100.5]);
        }
        assert!(t.is_empty());
        for i in 0..50 {
            t.push(1000.0 + f64::from(i), [100.5 + 3.0 * i as f32, 100.5]);
        }
        assert!(!t.is_empty());
        t.push(10.0, [0.5, 0.5]);
        assert!(t.is_empty(), "a time that goes backwards starts a new trail");
    }

    #[test]
    fn parts_are_spaced_by_the_interval() {
        let mut t = Trail::new();
        t.set_mode(TrailMode::Spaced { interval: 4.0, avoid_near_cursor: false }, 300.0);
        for i in 0..200 {
            t.push(f64::from(i), [10.5 + i as f32 * 0.5, 50.5]);
        }
        let pts: Vec<_> = t.points().collect();
        assert!(pts.len() > 10);
        for w in pts.windows(2) {
            let d = (w[1].1[0] - w[0].1[0]).hypot(w[1].1[1] - w[0].1[1]);
            assert!((d - 4.0).abs() < 1.0, "spacing {d}");
        }
    }
}
