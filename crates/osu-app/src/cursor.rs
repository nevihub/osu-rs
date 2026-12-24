//! The auto cursor of watch mode.
//!
//! `// shortcut:` a stand-in until judging and replays arrive. It is a pure function of the time: it sits
//! on a circle at its hit time, rides the slider ball, circles the spinner centre, and glides between
//! objects with a smooth ease during the last 400 ms of the gap. It is not lazer's autoplay (no replay
//! frames, no spline), only something to look at.

use crate::playfield::{spinner_state, Playfield};
use osu_core::HitObjectKind;

const SPINNER_CURSOR_RADIUS: f32 = 50.0;
pub const CENTRE: [f32; 2] = [256.0, 192.0];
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

/// One cursor particle. lazer: ParticleSpewer.FallingParticle.
#[derive(Clone, Copy)]
struct Star {
    start: f64,
    pos: [f32; 2],
    velocity: [f32; 2],
    duration: f32,
    start_angle: f32,
    end_angle: f32,
    end_scale: f32,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Spew {
    None,
    Left,
    Right,
    Omni,
}

/// lazer: ParticleSpewer. A ring of `per_second` particles (a particle lives at most 1 s).
struct Spewer {
    per_second: f64,
    ring: Vec<Option<Star>>,
    next: usize,
    active: bool,
    last_added: Option<f64>,
}

impl Spewer {
    fn new(per_second: usize) -> Self {
        Spewer { per_second: per_second as f64, ring: vec![None; per_second], next: 0, active: false, last_added: None }
    }
}

/// The particles a legacy skin's cursor throws: `star2`, 20 per second while a break is on (thrown sideways by the
/// pressed button) and 60 per second while a slider or spinner of a kiai section is tracked.
///
/// lazer: LegacyCursorParticles, LegacyCursorParticleSpewer, osu.Game ParticleSpewer. The distribution is lazer's;
/// the random numbers are not, and the cursor velocity is sampled per frame, not per mouse event.
// shortcut: `RNG` replaced by a xorshift with a fixed seed; the cursor velocity takes the frame's move (lazer: per
// mouse event, over at least 15 ms); upgrade if the particles ever need to match a recording.
pub struct Stars {
    break_spewer: Spewer,
    kiai_spewer: Spewer,
    cursor: Option<[f32; 2]>,
    total_diff: [f32; 2],
    frame_length: f64,
    velocity: [f32; 2],
    last_t: f64,
    rng: u32,
    /// Window pixels per playfield unit: lazer's particles live in the playfield, whose scale is `Layout::scale`.
    unit: f32,
}

impl Default for Stars {
    fn default() -> Self {
        Stars {
            break_spewer: Spewer::new(20),
            kiai_spewer: Spewer::new(60),
            cursor: None,
            total_diff: [0.0; 2],
            frame_length: 0.0,
            velocity: [0.0; 2],
            last_t: f64::NEG_INFINITY,
            rng: 0x2545_F491,
            unit: 1.0,
        }
    }
}

impl Stars {
    const MIN_DURATION: f32 = 300.0;
    const MAX_DURATION: f32 = 1000.0;
    const GRAVITY: f32 = 240.0;

    /// Window pixels per playfield unit (the velocities and gravity below are in playfield units per second).
    pub fn set_unit(&mut self, unit: f32) {
        self.unit = unit;
    }

    /// Forget every particle; keeps the rings' memory so a restart allocates nothing.
    pub fn clear(&mut self) {
        for sp in [&mut self.break_spewer, &mut self.kiai_spewer] {
            sp.ring.iter_mut().for_each(|p| *p = None);
            sp.next = 0;
            sp.active = false;
            sp.last_added = None;
        }
        self.cursor = None;
        self.total_diff = [0.0; 2];
        self.frame_length = 0.0;
        self.velocity = [0.0; 2];
        self.last_t = f64::NEG_INFINITY;
        self.rng = 0x2545_F491;
    }

    fn random(&mut self, lo: f32, hi: f32) -> f32 {
        self.rng ^= self.rng << 13;
        self.rng ^= self.rng >> 17;
        self.rng ^= self.rng << 5;
        lo + (self.rng >> 8) as f32 / (1u32 << 24) as f32 * (hi - lo)
    }

    /// One frame: the cursor is at `pos` (window pixels) at map time `t` with these buttons down; `in_break` is
    /// `Player.IsBreakTime`, `kiai_tracking` that a slider or spinner of a kiai section is tracked now.
    /// lazer: LegacyCursorParticles.cs LegacyCursorParticles.handleInput, LegacyCursorParticleSpewer.OnMouseMove; ParticleSpewer.cs ParticleSpewer.Update
    pub fn update(&mut self, t: f64, pos: [f32; 2], left: bool, right: bool, in_break: bool, kiai_tracking: bool) {
        if t < self.last_t {
            self.clear();
        }
        let dt = if self.last_t.is_finite() { (t - self.last_t).abs() } else { 0.0 };
        self.last_t = t;
        // lazer: handleInput: both buttons spew everywhere, one to its side (the break spewer only).
        let direction = match (left, right) {
            (true, true) => Spew::Omni,
            (true, false) => Spew::Left,
            (false, true) => Spew::Right,
            _ => Spew::None,
        };
        for (kind, active) in [(0, in_break), (1, kiai_tracking)] {
            let sp = if kind == 0 { &mut self.break_spewer } else { &mut self.kiai_spewer };
            if sp.active != active {
                // ParticleSpewer: a spewer that becomes active may spawn at once; the velocity calculation restarts.
                sp.active = active;
                if active {
                    sp.last_added = None;
                }
                self.cursor = None;
                self.total_diff = [0.0; 2];
                self.frame_length = 0.0;
            }
        }
        // lazer: LegacyCursorParticleSpewer.OnMouseMove.
        if let Some(prev) = self.cursor {
            self.total_diff[0] += pos[0] - prev[0];
            self.total_diff[1] += pos[1] - prev[1];
            self.frame_length += dt;
            if self.frame_length > 15.0 {
                let len = self.frame_length as f32;
                self.velocity = [self.total_diff[0] / len, self.total_diff[1] / len];
                self.total_diff = [0.0; 2];
                self.frame_length = 0.0;
            }
        }
        self.cursor = Some(pos);
        for kind in 0..2 {
            let (active, per_second, last) = {
                let sp = if kind == 0 { &self.break_spewer } else { &self.kiai_spewer };
                (sp.active, sp.per_second, sp.last_added)
            };
            if !active {
                continue;
            }
            let between = 1000.0 / per_second;
            let mut times = [0.0f64; 64];
            let mut count = 0;
            match last {
                None => {
                    times[0] = t;
                    count = 1;
                }
                Some(l) if (t - l).abs() > f64::from(Self::MAX_DURATION) => {
                    times[0] = t;
                    count = 1;
                }
                Some(mut l) => {
                    // lazer: `for (i = 0; i < timeElapsed / timeBetweenSpawns; i++)`.
                    let n = ((t - l) / between).ceil().max(0.0) as usize;
                    for _ in 0..n.min(64) {
                        l += between;
                        times[count] = l;
                        count += 1;
                    }
                }
            }
            if count == 0 {
                continue;
            }
            let newest = times[count - 1];
            let dir = if kind == 0 { direction } else { Spew::None };
            for &st in &times[..count] {
                let star = self.create(st, pos, dir);
                let sp = if kind == 0 { &mut self.break_spewer } else { &mut self.kiai_spewer };
                let i = sp.next;
                sp.ring[i] = Some(star);
                sp.next = (i + 1) % sp.ring.len();
            }
            let sp = if kind == 0 { &mut self.break_spewer } else { &mut self.kiai_spewer };
            sp.last_added = Some(newest);
        }
    }

    /// lazer: LegacyCursorParticleSpewer.CreateParticle and getVelocity.
    fn create(&mut self, start: f64, pos: [f32; 2], direction: Spew) -> Star {
        let duration = self.random(Self::MIN_DURATION, Self::MAX_DURATION);
        let start_angle = self.random(-2.0, 2.0);
        let end_angle = self.random(-2.0, 2.0);
        let end_scale = self.random(0.0, 2.0);
        let mut v = match direction {
            Spew::Left => [self.random(-460.0, 0.0), self.random(-40.0, 40.0)],
            Spew::Right => [self.random(0.0, 460.0), self.random(-40.0, 40.0)],
            Spew::Omni => [self.random(-460.0, 460.0), self.random(-160.0, 160.0)],
            Spew::None => [0.0, 0.0],
        };
        v = [v[0] * self.unit, v[1] * self.unit];
        v[0] += self.velocity[0] * 40.0;
        v[1] += self.velocity[1] * 40.0;
        Star { start, pos, velocity: v, duration, start_angle, end_angle, end_scale }
    }

    /// The particles alive at `t` as `(position, scale, angle in radians, alpha)`.
    /// lazer: FallingParticle.PositionAtTime / ScaleAtTime / AngleAtTime / AlphaAtTime.
    pub fn alive(&self, t: f64) -> impl Iterator<Item = ([f32; 2], f32, f32, f32)> + '_ {
        self.break_spewer.ring.iter().chain(self.kiai_spewer.ring.iter()).flatten().filter_map(move |p| {
            let since = (t - p.start) as f32;
            if since < 0.0 {
                return None;
            }
            let progress = (since / p.duration).clamp(0.0, 1.0);
            let alpha = 1.0 - progress;
            if alpha <= 0.0 {
                return None;
            }
            let gravity = Self::GRAVITY * self.unit * p.duration / Self::MAX_DURATION * progress;
            let k = since / Self::MAX_DURATION;
            let pos = [p.pos[0] + p.velocity[0] * k, p.pos[1] + (p.velocity[1] + gravity) * k];
            let scale = 1.0 + (p.end_scale - 1.0) * progress;
            let angle = p.start_angle + (p.end_angle - p.start_angle) * progress;
            Some((pos, scale, angle, alpha))
        })
    }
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
pub const ARGON_INTERVAL: f32 = 10.0 / 2.5 * 0.4;

/// The Argon trail's spacing at a cursor scale (lazer: `CursorTrail.CursorScale`, `OsuCursor.CalculateCursorScale`).
pub fn argon_interval(cursor_scale: f32) -> f32 {
    ARGON_INTERVAL * cursor_scale
}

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
    /// lazer: InputResampler.cs InputResampler.AddPosition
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
    /// `(map time, position, scale factor at the moment the part was made)`.
    /// lazer: `CursorTrail.addPart` stores `NewPartScale` on each part (`OsuCursor.CurrentExpandedScale`).
    points: std::collections::VecDeque<(f64, [f32; 2], f32)>,
    mode: TrailMode,
    /// How long a part lives, ms. lazer: `FadeDuration`.
    life_ms: f64,
    last_position: Option<[f32; 2]>,
    resampler: Resampler,
    /// Disjoint mode: where the cursor is and when a part was last made.
    current: Option<[f32; 2]>,
    last_part_t: f64,
    /// The legacy skin's cursor particles (`star2`), updated and drawn with the cursor.
    stars: std::cell::RefCell<Stars>,
    /// Map time of the last press that Alternate or Single Tap blocked: the cursor flashes red from then.
    flash_at: Option<f64>,
}

/// lazer: `InputBlockingMod.flash_duration`
const FLASH_MS: f64 = 1000.0;

/// The colour the cursor is multiplied by at map time `t`, `at` ms after... `flash_at` being the last blocked press:
/// `ruleset.Cursor.FlashColour(Colour4.Red, 1000, Easing.OutQuint)` is red at once, then fades back to white (the cursor's colour).
// lazer: InputBlockingMod.checkCorrectAction, TransformableExtensions.FlashColour
pub fn flash_tint(t: f64, flash_at: Option<f64>) -> [f32; 3] {
    match flash_at {
        Some(at) if (0.0..FLASH_MS).contains(&(t - at)) => {
            let p = (t - at) / FLASH_MS;
            // Easing.OutQuint: 1 - (1 - p)^5
            let k = (1.0 - (1.0 - p).powi(5)) as f32;
            [1.0, k, k]
        }
        _ => [1.0; 3],
    }
}

impl Default for Trail {
    fn default() -> Self {
        Trail {
            // Reserved once: the deque holds a bounded part count in steady play.
            points: std::collections::VecDeque::with_capacity(1024),
            mode: TrailMode::Spaced { interval: ARGON_INTERVAL, avoid_near_cursor: false },
            life_ms: 300.0,
            last_position: None,
            resampler: Resampler::default(),
            current: None,
            last_part_t: f64::NEG_INFINITY,
            stars: Default::default(),
            flash_at: None,
        }
    }
}

impl Trail {
    /// The cursor particles, for the legacy cursor to update and draw.
    pub fn stars(&self) -> std::cell::RefMut<'_, Stars> {
        self.stars.borrow_mut()
    }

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
        self.stars.borrow_mut().clear();
        self.flash_at = None;
    }

    /// A press was blocked at map time `at` (Alternate, Single Tap): the cursor flashes red.
    pub fn flash(&mut self, at: f64) {
        self.flash_at = Some(at);
    }

    /// The tint of the cursor at map time `t` (see [`flash_tint`]).
    pub fn tint(&self, t: f64) -> [f32; 3] {
        flash_tint(t, self.flash_at)
    }

    /// The cursor is at `pos` at map time `t` (a mouse event or a frame), its expanded scale then being `scale`
    /// (lazer's `NewPartScale`, stored on every part made now). A time that goes backwards (a seek) starts a new trail.
    /// lazer: CursorTrail.cs CursorTrail.AddTrail; LegacyCursorTrail.cs LegacyCursorTrail.Update
    pub fn push(&mut self, t: f64, pos: [f32; 2], scale: f32) {
        if self.points.back().is_some_and(|&(last_t, _, _)| t < last_t) || t < self.last_part_t {
            self.clear();
        }
        match self.mode {
            TrailMode::Disjoint => {
                self.current = Some(pos);
                // lazer: LegacyCursorTrail.Update, `disjoint_trail_time_separation`.
                if t - self.last_part_t >= 1000.0 / 60.0 {
                    self.last_part_t = t;
                    self.add_part(t, pos, scale);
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
                        self.add_part(t, last, scale);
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

    /// lazer: CursorTrail.cs CursorTrail.addPart
    fn add_part(&mut self, t: f64, pos: [f32; 2], scale: f32) {
        if self.points.len() == MAX_PARTS {
            self.points.pop_front();
        }
        self.points.push_back((t, pos, scale));
    }

    /// How many parts are alive.
    pub fn len(&self) -> usize {
        self.points.len()
    }

    pub fn is_empty(&self) -> bool {
        self.points.is_empty()
    }

    /// The trail points as `(map time, position, scale when made)`, oldest first.
    pub fn points(&self) -> impl Iterator<Item = (f64, [f32; 2], f32)> + '_ {
        self.points.iter().copied()
    }

    /// Draws the trail as it looks at map time `t`, ending at `now_pos`.
    pub fn draw(&self, scene: &mut osu_render::Scene, t: f64, now_pos: [f32; 2]) {
        let mut prev: Option<[f32; 2]> = None;
        for &(pt, p, _) in &self.points {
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

    #[test]
    fn a_blocked_press_flashes_the_cursor_red_and_back_over_a_second() {
        // lazer: FlashColour(Red, 1000, OutQuint): red at once, white again after the second, nothing before the press
        assert_eq!(flash_tint(5000.0, Some(5000.0)), [1.0, 0.0, 0.0]);
        assert_eq!(flash_tint(6000.0, Some(5000.0)), [1.0; 3]);
        assert_eq!(flash_tint(4000.0, Some(5000.0)), [1.0; 3]);
        assert_eq!(flash_tint(5000.0, None), [1.0; 3]);
        let mid = flash_tint(5100.0, Some(5000.0));
        assert!(mid[1] > 0.4 && mid[1] < 1.0 && mid[1] == mid[2], "{mid:?}");
        let mut t = Trail::new();
        t.flash(10.0);
        assert_eq!(t.tint(10.0), [1.0, 0.0, 0.0]);
        t.clear();
        assert_eq!(t.tint(10.0), [1.0; 3]);
    }

    /// An 8 kHz mouse (an event every 0.125 ms) sweeping across the playfield and back for two seconds; returns the
    /// most parts alive at once and how many events were fed.
    fn feed(trail: &mut Trail) -> (usize, usize) {
        let (mut most, mut events) = (0, 0);
        for i in 0..16_000 {
            let t = f64::from(i) * 0.125;
            // 256 units each way per 500 ms, with fractions (a real mouse in playfield units has them).
            let phase = (t / 500.0) % 2.0;
            let x = 40.0 + 256.0 * if phase < 1.0 { phase } else { 2.0 - phase } as f32 + 0.37;
            trail.push(t, [x, 120.0 + 0.61 * x], 1.0);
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
            t.push(f64::from(i), [100.5, 100.5], 1.0);
        }
        assert!(t.is_empty());
        for i in 0..50 {
            t.push(1000.0 + f64::from(i), [100.5 + 3.0 * i as f32, 100.5], 1.0);
        }
        assert!(!t.is_empty());
        t.push(10.0, [0.5, 0.5], 1.0);
        assert!(t.is_empty(), "a time that goes backwards starts a new trail");
    }

    #[test]
    fn a_part_keeps_the_scale_it_was_made_with() {
        // lazer: CursorTrail.addPart stores NewPartScale on the part; later (contracted) parts do not resize it.
        let mut t = Trail::new();
        t.set_mode(TrailMode::Spaced { interval: 4.0, avoid_near_cursor: false }, 1000.0);
        t.push(0.0, [0.5, 0.5], 1.0);
        t.push(10.0, [20.5, 0.5], 1.3);
        t.push(20.0, [40.5, 0.5], 1.0);
        let scales: Vec<f32> = t.points().map(|p| p.2).collect();
        assert!(scales.contains(&1.3), "{scales:?}");
        assert_eq!(scales.first(), Some(&1.3), "the first parts were made while pressed: {scales:?}");
        assert_eq!(scales.last(), Some(&1.0), "the last parts were made released: {scales:?}");
    }

    #[test]
    fn parts_are_spaced_by_the_interval() {
        let mut t = Trail::new();
        t.set_mode(TrailMode::Spaced { interval: 4.0, avoid_near_cursor: false }, 300.0);
        for i in 0..200 {
            t.push(f64::from(i), [10.5 + i as f32 * 0.5, 50.5], 1.0);
        }
        let pts: Vec<_> = t.points().collect();
        assert!(pts.len() > 10);
        for w in pts.windows(2) {
            let d = (w[1].1[0] - w[0].1[0]).hypot(w[1].1[1] - w[0].1[1]);
            assert!((d - 4.0).abs() < 1.0, "spacing {d}");
        }
    }
}
