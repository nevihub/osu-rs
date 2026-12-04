//! Watch mode's player: generated perfect input, played through the real judge like a recorded replay, so that
//! the score, the health and the sounds are what a flawless play makes.

use crate::offscreen::Replay;
use osu_core::{HitObjectKind, PlayableBeatmap};
use std::sync::Arc;
use osu_judge::ReplayFrame;

/// Generated perfect input: the cursor goes to each object in turn and clicks it on time; sliders are held and
/// followed; spinners are spun fast.
pub fn perfect_frames(map: &PlayableBeatmap) -> Vec<ReplayFrame> {
    let mut frames = Vec::new();
    let first = map.objects.first().map_or(0.0, |o| o.start_time);
    let last = map.objects.iter().map(|o| o.end_time).fold(0.0, f64::max);
    let mut t = first - 300.0;
    let mut next = 0usize;
    while t <= last + 300.0 {
        while next < map.objects.len() && map.objects[next].end_time + 12.0 < t {
            next += 1;
        }
        let (x, y, down) = match map.objects.get(next) {
            None => (256.0, 192.0, false),
            Some(o) => match &o.kind {
                HitObjectKind::Circle => {
                    let p = o.stacked_position();
                    (p.x, p.y, t >= o.start_time && t < o.start_time + 40.0)
                }
                HitObjectKind::Slider(s) => {
                    let p = if t < o.start_time { o.stacked_position() } else { o.stacked_position() + s.position_at_time(t) };
                    (p.x, p.y, t >= o.start_time && t <= o.end_time + 4.0)
                }
                HitObjectKind::Spinner(_) => {
                    let a = ((t - o.start_time).max(0.0) * 0.1) as f32;
                    (256.0 + 90.0 * a.cos(), 192.0 + 90.0 * a.sin(), t >= o.start_time)
                }
            },
        };
        frames.push(ReplayFrame { time: t, x, y, left: down, right: false });
        t += 4.0;
    }
    frames
}

/// What watch mode plays: the perfect input of [`perfect_frames`] as a replay for the judge.
pub fn replay(map: &Arc<PlayableBeatmap>) -> Replay {
    Replay::from_frames(map, &perfect_frames(map))
}
