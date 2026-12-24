//! Watch mode's player: generated perfect input, played through the real judge like a recorded replay, so that
//! the score, the health and the sounds are what a flawless play makes.
//!
//! The generator is lazer's own: `OsuAutoGenerator` and `OsuAutoGeneratorBase` (the cursor eases to each object after
//! a "reaction time", the button alternates once objects come closer than 266 ms and while a slider or spinner still
//! holds the other one, keys lift 50 ms after an object ends and frames come every 1/60 s).

use crate::offscreen::Replay;
use osu_core::{HitObject, HitObjectKind, PlayableBeatmap};
use osu_judge::ReplayFrame;
use std::sync::Arc;

/// lazer: `AutoGenerator.KEY_UP_DELAY`.
const KEY_UP_DELAY: f64 = 50.0;
/// lazer: `OsuAutoGenerator.MIN_FRAME_SEPARATION_FOR_ALTERNATING`.
const MIN_FRAME_SEPARATION_FOR_ALTERNATING: f64 = 266.0;
/// lazer: `OsuAutoGeneratorBase.SPIN_RADIUS` and `SPINNER_CENTRE` (the playfield's base size halved).
const SPIN_RADIUS: f32 = 50.0;
const SPINNER_CENTRE: [f32; 2] = [256.0, 192.0];
/// lazer: 0.05 rad/ms (~477 rpm, as stable).
const RADS_PER_MS: f32 = 0.05;

#[derive(Clone, Copy, PartialEq, Debug)]
enum Act {
    Left,
    Right,
}

impl Act {
    fn other(self) -> Act {
        match self {
            Act::Left => Act::Right,
            Act::Right => Act::Left,
        }
    }
}

/// An `OsuReplayFrame` (at most one action) or an `OsuKeyUpReplayFrame` (`key_up`, no action).
/// lazer: OsuReplayFrame.cs OsuReplayFrame, OsuAutoGenerator.cs OsuAutoGenerator.OsuKeyUpReplayFrame
#[derive(Clone, Copy, Debug)]
struct Fr {
    time: f64,
    pos: [f32; 2],
    act: Option<Act>,
    key_up: bool,
}

#[derive(Clone, Copy)]
enum Easing {
    In,
    Out,
}

/// lazer: `Interpolation.ValueAt` for a `Vector2` with the quad easings (`Easing.In`, `Easing.Out`).
fn value_at(time: f64, v1: [f32; 2], v2: [f32; 2], start_time: f64, end_time: f64, easing: Easing) -> [f32; 2] {
    let current = (time - start_time) as f32;
    let duration = (end_time - start_time) as f32;
    if duration == 0.0 || current == 0.0 {
        return v1;
    }
    let x = f64::from(current / duration);
    let t = match easing {
        Easing::In => osu_ui::Easing::In,
        Easing::Out => osu_ui::Easing::Out,
    }
    .apply(x) as f32;
    [v1[0] + t * (v2[0] - v1[0]), v1[1] + t * (v2[1] - v1[1])]
}

struct Generator<'a> {
    map: &'a PlayableBeatmap,
    frames: Vec<Fr>,
    /// Even: left button, odd: right.
    button_index: i32,
    /// Speed of the song (`ApplyModsToRate`).
    rate: f64,
}

impl Generator<'_> {
    /// lazer: `GetFrameDelay`.
    fn frame_delay(&self) -> f64 {
        1000.0 / 60.0 * self.rate
    }

    /// lazer: `FindInsertionIndex`: after every frame that is not later.
    fn insertion_index(&self, time: f64) -> usize {
        self.frames.partition_point(|f| f.time <= time)
    }

    /// lazer: OsuAutoGeneratorBase.cs OsuAutoGeneratorBase.AddFrameToReplay
    fn add(&mut self, f: Fr) {
        let i = self.insertion_index(f.time);
        self.frames.insert(i, f);
    }

    /// lazer: OsuAutoGenerator.cs OsuAutoGenerator.Generate
    fn generate(&mut self) {
        let Some(first) = self.map.objects.first() else { return };
        self.button_index = 0;
        self.add(Fr { time: first.start_time - 1500.0, pos: [256.0, 500.0], act: None, key_up: false });
        let map = self.map;
        for h in &map.objects {
            self.add_hit_object_replay(h);
        }
    }

    /// lazer: OsuAutoGenerator.cs OsuAutoGenerator.addHitObjectReplay
    fn add_hit_object_replay(&mut self, h: &HitObject) {
        let sp = h.stacked_position();
        let mut start_position = [sp.x, sp.y];
        let mut easing = Easing::Out;
        let mut spinner_direction = -1.0f32;
        if let HitObjectKind::Spinner(s) = &h.kind {
            // Spinners with 0 spins required complete by themselves.
            if s.spins_required == 0 {
                return;
            }
            let prev = self.frames.last().expect("the first frame").pos;
            (start_position, spinner_direction) = calc_spinner_start(prev);
            let off = [SPINNER_CENTRE[0] - prev[0], SPINNER_CENTRE[1] - prev[1]];
            if off[0].hypot(off[1]) > SPIN_RADIUS {
                // Moving in from outside: do not ease out, so the spin starts as the cursor arrives.
                easing = Easing::In;
            }
        }
        if !self.frames.is_empty() {
            self.move_to_hit_object(h, start_position, easing);
        }
        self.add_click_frames(h, start_position, spinner_direction);
    }

    /// lazer: OsuAutoGenerator.cs OsuAutoGenerator.moveToHitObject, getReactionTime
    fn move_to_hit_object(&mut self, h: &HitObject, target: [f32; 2], easing: Easing) {
        let last_now = *self.frames.last().expect("a frame");
        // Wait until auto could "see and react" to the next note (the reaction time is 100 ms of song time).
        let wait_time = h.start_time - (h.time_preempt - 100.0 * self.rate).max(0.0);
        let mut has_waited = false;
        if wait_time > last_now.time {
            self.add(Fr { time: wait_time, pos: last_now.pos, act: last_now.act, key_up: false });
            has_waited = true;
        }
        let last = *self.frames.last().expect("a frame");
        let time_difference = (h.start_time - last.time) / self.rate;
        if time_difference >= 0.0 {
            // A key-up frame with no wait before it starts the eased movement at once.
            if self.frames.len() >= 2 && last.key_up && !has_waited {
                let ll = self.frames[self.frames.len() - 2];
                let p = value_at(last.time, last.pos, target, ll.time, h.start_time, easing);
                self.frames.last_mut().expect("a frame").pos = p;
            }
            let last_position = self.frames.last().expect("a frame").pos;
            let mut time = last.time + self.frame_delay();
            while time < h.start_time {
                let p = value_at(time, last_position, target, last.time, h.start_time, easing);
                self.add(Fr { time: time.trunc(), pos: p, act: last.act, key_up: false });
                time += self.frame_delay();
            }
        }
        // Alternate once the gap is too small (faster than ~225 BPM).
        if (0.0..MIN_FRAME_SEPARATION_FOR_ALTERNATING).contains(&time_difference) {
            self.button_index += 1;
        } else {
            self.button_index = 0;
        }
    }

    /// lazer: OsuAutoGenerator.cs OsuAutoGenerator.addHitObjectClickFrames
    fn add_click_frames(&mut self, h: &HitObject, start_position: [f32; 2], spinner_direction: f32) {
        let mut action = if self.button_index % 2 == 0 { Act::Left } else { Act::Right };
        let mut start_frame = Fr { time: h.start_time, pos: start_position, act: Some(action), key_up: false };
        let end_delay = if h.is_spinner() { 1.0 } else { 0.0 };
        let ep = h.stacked_end_position();
        let end_frame = Fr { time: h.end_time + KEY_UP_DELAY + end_delay, pos: [ep.x, ep.y], act: None, key_up: true };

        // The previous frame, not the next one.
        let index = self.insertion_index(start_frame.time) as isize - 1;
        // If the previous frame has a button pressed, force alternation; frames ahead take the new button.
        if index >= 0 {
            let index = index as usize;
            let previous = self.frames[index].act;
            if previous.is_some() {
                if previous == Some(action) {
                    action = action.other();
                    start_frame.act = Some(action);
                }
                // The most recent slider or spinner is followed: frames that fall inside it are dropped.
                let end_index = self.insertion_index(end_frame.time);
                if index + 1 < self.frames.len() {
                    let n = end_index.saturating_sub(index + 1);
                    self.frames.drain(index + 1..index + 1 + n);
                }
                // Keep holding the other button from here on; frames that let go are left alone.
                let len = self.frames.len();
                for (j, frame) in self.frames.iter_mut().enumerate().skip(index + 1) {
                    if j < len - 1 || frame.act == previous {
                        frame.act = Some(action);
                    }
                }
            }
        }
        self.add(start_frame);

        match &h.kind {
            HitObjectKind::Spinner(_) => {
                let diff = [start_position[0] - SPINNER_CENTRE[0], start_position[1] - SPINNER_CENTRE[1]];
                let radius = diff[0].hypot(diff[1]);
                let mut angle = if radius == 0.0 { 0.0 } else { diff[1].atan2(diff[0]) };
                let mut previous = h.start_time;
                let mut next = h.start_time + self.frame_delay();
                while next < h.end_time {
                    let t = (next - previous) / self.rate * f64::from(spinner_direction);
                    angle += t as f32 * RADS_PER_MS;
                    let pos = circle_position(angle);
                    self.add(Fr { time: next.trunc(), pos, act: Some(action), key_up: false });
                    previous = next;
                    next += self.frame_delay();
                }
                let t = (h.end_time - previous) / self.rate * f64::from(spinner_direction);
                angle += t as f32 * RADS_PER_MS;
                let pos = circle_position(angle);
                self.add(Fr { time: h.end_time, pos, act: Some(action), key_up: false });
                self.finish(Fr { pos, ..end_frame });
            }
            HitObjectKind::Slider(s) => {
                let base = h.stacked_position();
                let duration = h.end_time - h.start_time;
                let mut j = self.frame_delay();
                while j < duration {
                    let p = s.position_at_time(h.start_time + j);
                    self.add(Fr { time: h.start_time + j, pos: [base.x + p.x, base.y + p.y], act: Some(action), key_up: false });
                    j += self.frame_delay();
                }
                self.add(Fr { time: h.end_time, pos: end_frame.pos, act: Some(action), key_up: false });
                self.finish(end_frame);
            }
            HitObjectKind::Circle => self.finish(end_frame),
        }
    }

    /// Lets go of the button only at the end of the replay: if something goes on after this object, the button
    /// stays pressed for it.
    /// lazer: OsuAutoGenerator.cs OsuAutoGenerator.addHitObjectClickFrames (its last step)
    fn finish(&mut self, end_frame: Fr) {
        if self.frames.last().is_some_and(|f| f.time <= end_frame.time) {
            self.add(end_frame);
        }
    }
}

/// lazer: `CirclePosition(angle, SPIN_RADIUS)` around the spinner centre.
fn circle_position(angle: f32) -> [f32; 2] {
    let (a, r) = (f64::from(angle), f64::from(SPIN_RADIUS));
    [SPINNER_CENTRE[0] + (a.cos() * r) as f32, SPINNER_CENTRE[1] + (a.sin() * r) as f32]
}

/// lazer: `calcSpinnerStartPosAndDirection` (including its use of the already turned x).
fn calc_spinner_start(prev: [f32; 2]) -> ([f32; 2], f32) {
    let mut off = [SPINNER_CENTRE[0] - prev[0], SPINNER_CENTRE[1] - prev[1]];
    let dist = off[0].hypot(off[1]);
    let to_tangent = (dist * dist - SPIN_RADIUS * SPIN_RADIUS).sqrt();
    if dist > SPIN_RADIUS {
        let angle = (SPIN_RADIUS / dist).asin();
        let direction = if angle > 0.0 { -1.0 } else { 1.0 };
        off[0] = off[0] * angle.cos() - off[1] * angle.sin();
        off[1] = off[0] * angle.sin() + off[1] * angle.cos();
        let len = off[0].hypot(off[1]);
        let scale = to_tangent / len;
        ([prev[0] + off[0] * scale, prev[1] + off[1] * scale], direction)
    } else if dist > 0.0 {
        let k = SPIN_RADIUS / dist;
        ([SPINNER_CENTRE[0] - off[0] * k, SPINNER_CENTRE[1] - off[1] * k], 1.0)
    } else {
        ([SPINNER_CENTRE[0], SPINNER_CENTRE[1] - SPIN_RADIUS], 1.0)
    }
}

/// Generated perfect input: lazer's `OsuAutoGenerator` over `map` (at the map's speed mods). The left button
/// of a frame is the left action, the right button the right action.
pub fn perfect_frames(map: &PlayableBeatmap) -> Vec<ReplayFrame> {
    let mut g = Generator { map, frames: Vec::new(), button_index: 0, rate: map.mods.rate };
    g.generate();
    g.frames
        .iter()
        .map(|f| ReplayFrame { time: f.time, x: f.pos[0], y: f.pos[1], left: f.act == Some(Act::Left), right: f.act == Some(Act::Right) })
        .collect()
}

/// What watch mode plays: the perfect input of [`perfect_frames`] as a replay for the judge.
pub fn replay(map: &Arc<PlayableBeatmap>) -> Replay {
    Replay::from_frames(map, &perfect_frames(map))
}
