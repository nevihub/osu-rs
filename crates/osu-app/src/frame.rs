//! One frame of the game screen: playfield, cursor and HUD.

use crate::cursor::{auto_cursor, Trail};
use crate::hud::{self, HudData, HudInfo};
use crate::input::InputFrame;
use crate::playfield::{DrawCtx, Playfield};
use crate::skin;
use osu_render::Scene;

/// Trail samples of the auto cursor: one every `TRAIL_STEP_MS`, as far back as the trail lives.
const TRAIL_POINTS: usize = 22;
const TRAIL_STEP_MS: f64 = 14.0;
/// How long a hit stays on the hit error bar. lazer: BarHitErrorMeter.JudgementLine (100 ms in, 5 s out).
const ERROR_BAR_MS: f64 = 5100.0;
/// The result panel waits this long after the last object ends.
pub const RESULT_DELAY_MS: f64 = 1000.0;

/// Fills `scene` (cleared first) with everything visible at map time `t`.
pub fn compose(scene: &mut Scene, pf: &mut Playfield, t: f64, input: &InputFrame, trail: &Trail, info: &HudInfo, ctx: &DrawCtx) {
    scene.clear();
    pf.build_scene(scene, t, ctx);
    if input.mouse_seen {
        trail.draw(scene, t, input.cursor);
        skin::cursor(scene, input.cursor);
    } else {
        // shortcut: auto cursor, with a trail sampled from its own past positions.
        let mut prev = auto_cursor(pf, t - TRAIL_POINTS as f64 * TRAIL_STEP_MS);
        for k in 1..=TRAIL_POINTS {
            let age = (TRAIL_POINTS - k) as f64 * TRAIL_STEP_MS;
            let p = auto_cursor(pf, t - age);
            skin::cursor_trail_segment(scene, prev, p, age);
            prev = p;
        }
        skin::cursor(scene, auto_cursor(pf, t));
    }
    let mut errors = std::mem::take(&mut pf.errors);
    ctx.judge.hit_errors(t, ERROR_BAR_MS, &mut errors);
    let data = HudData {
        stats: ctx.judge.stats(t),
        errors: &errors,
        windows: pf.hit_windows(),
        first_hit_ms: pf.first_hit_ms(),
        last_hit_ms: pf.end_ms(),
        // The result screen comes a second after the last object, with the last animations.
        summary: if t >= pf.end_ms() + RESULT_DELAY_MS { ctx.judge.summary() } else { None },
    };
    hud::draw(scene, info, &data, ctx.assets);
    pf.errors = errors;
}
