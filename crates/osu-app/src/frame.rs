//! One frame of the game screen: playfield, cursor and HUD.

use crate::cursor::auto_cursor;
use crate::hud::{self, HudInfo};
use crate::input::InputFrame;
use crate::playfield::Playfield;
use osu_render::Scene;

const CURSOR_RADIUS: f32 = 12.0;
const TRAIL_POINTS: usize = 8;
const TRAIL_STEP_MS: f64 = 14.0;

/// Fills `scene` (cleared first) with everything visible at map time `t`.
pub fn compose(scene: &mut Scene, pf: &mut Playfield, t: f64, input: &InputFrame, info: &HudInfo) {
    scene.clear();
    pf.build_scene(scene, t);
    if input.mouse_seen {
        scene.cursor(input.cursor, CURSOR_RADIUS);
    } else {
        // shortcut: auto cursor, with a trail sampled from its own past positions.
        let mut trail = [[0.0f32; 3]; TRAIL_POINTS];
        for (k, slot) in trail.iter_mut().enumerate() {
            let back = (TRAIL_POINTS - k) as f64;
            let p = auto_cursor(pf, t - back * TRAIL_STEP_MS);
            *slot = [p[0], p[1], 0.5 * (k + 1) as f32 / TRAIL_POINTS as f32];
        }
        scene.cursor_trail(&trail, 8.0);
        scene.cursor(auto_cursor(pf, t), CURSOR_RADIUS);
    }
    hud::draw(scene, info);
}
