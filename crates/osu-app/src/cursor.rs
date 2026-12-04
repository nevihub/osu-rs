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
