//! lazer's `CursorTrail`: the trail of sprites behind the cursor, for the Argon skin (`ArgonCursorTrail`) and the Triangles skin
//! (`OsuCursorContainer.DefaultCursorTrail`).
//!
//! lazer: osu.Game.Rulesets.Osu/UI/Cursor/CursorTrail.cs (`AddTrail`, `addPart`, `Update`, `resetTime`, `TrailDrawNode.Draw`),
//! osu.Game.Rulesets.Osu/Skinning/Argon/ArgonCursorTrail.cs, osu.Game.Rulesets.Osu/UI/Cursor/OsuCursorContainer.cs (`DefaultCursorTrail`,
//! `Update`), osu-framework `Input/InputResampler.cs`, osu.Game resources `Shaders/sh_CursorTrail.vs` (`m_Time` against `g_FadeClock`).
//!
//! The trail keeps lazer's state: 2048 parts in a ring (`parts`, `currentIndex`), each with its place in the node's local space, the
//! fade time at which it ends (`Time = time + 1`, where `time` is the clock in fade durations) and the scale it was made with; a part is
//! added for every point the interpolation puts between two mouse positions (`interval` apart, `Texture.DisplayWidth * CursorScale /
//! 2.5 * IntervalMultiplier`). Each frame the draw node's work is done into the node's `Kind::Quads` quads: for every part that has
//! not run out, the four corners of the texture's rectangle around the part (`TrailDrawNode.Draw`, origin Centre), through the node's
//! matrix, with the vertex colour's alpha times `pow(clamp(part.Time - FadeClock, 0, 1), FadeExponent)` (the vertex shader's
//! `v_Colour`). The renderer then draws them as ordinary textured quads (the fragment shader is `sh_Texture.fs`), in the paint order
//! of the node, with the node's blending (Additive for Argon).
//!
//! The trail's clock is its own: lazer gives it `new FramedClock()`, a stopwatch, so the trail fades in real time (the oracle replaces
//! that clock with its step clock). The host gives the time with [`CursorTrail::update`]; parts are made in the input phase from the
//! values of the last update, as lazer's `OnMouseMove` does.
//!
//! shortcut: a part whose fade factor is 0 (older than one fade duration, which lazer still sends to the shader until two) is not
//! drawn (nothing changes in the frame: alpha 0 adds and blends nothing); `AllowPartRotation` is written (angle in radians) but no
//! skin turns it on; `CursorScale` is 1 (see `cursor.rs`).

use osu_render::{Blend, Corners, UiQuad, UiTexture};
use osu_ui::colour::BlendFactor;
use osu_ui::{v2, NodeId, Texture, Tree, Vec2};

/// lazer: CursorTrail.max_sprites
const MAX_SPRITES: usize = 2048;
/// lazer: CursorTrail.FadeDuration
const FADE_DURATION: f64 = 300.0;
/// lazer: CursorTrail.Update `fade_clock_reset_threshold`
const FADE_CLOCK_RESET_THRESHOLD: f32 = 1_000_000.0;

/// lazer: CursorTrail.TrailPart
#[derive(Clone, Copy)]
struct TrailPart {
    position: Vec2,
    time: f32,
    scale: Vec2,
    /// -1 marks a part that was never made (not drawn)
    invalidation_id: i64,
}

/// framework: Input/InputResampler.cs (`ResampleRawInput` false, as `CursorTrail` makes it).
struct InputResampler {
    last_relevant_position: Option<Vec2>,
    last_actual_position: Option<Vec2>,
    is_raw_input: bool,
}

impl InputResampler {
    /// `AddPosition`: at most one position comes out.
    fn add_position(&mut self, position: Vec2) -> Option<Vec2> {
        // ResampleRawInput is false
        if self.is_raw_input {
            self.last_relevant_position = Some(position);
            self.last_actual_position = Some(position);
            return Some(position);
        }
        // HD if it has fractions
        if position.x - position.x.trunc() != 0.0 {
            self.is_raw_input = true;
        }
        let (Some(relevant), Some(actual)) = (self.last_relevant_position, self.last_actual_position) else {
            self.last_relevant_position = Some(position);
            self.last_actual_position = Some(position);
            return Some(position);
        };
        let diff = position - relevant;
        let distance = length(diff);
        let direction = diff / distance;

        let real_diff = position - actual;
        let real_movement_distance = length(real_diff);
        if real_movement_distance < 1.0 {
            return None;
        }
        self.last_actual_position = Some(position);

        // don't update when it moved less than 10 pixels from the last position in a straight fashion
        // but never update when its less than 2 pixels
        let u = real_diff / real_movement_distance;
        if (distance < 10.0 && direction.x * u.x + direction.y * u.y > 0.7) || distance < 2.0 {
            return None;
        }
        self.last_relevant_position = Some(position);
        Some(position)
    }
}

/// osuTK `Vector2.Length`
fn length(v: Vec2) -> f32 {
    (v.x * v.x + v.y * v.y).sqrt()
}

pub struct CursorTrail {
    /// the `Kind::Quads` node
    node: NodeId,
    texture: Texture,
    /// lazer: `FadeExponent` (ArgonCursorTrail 4, CursorTrail 1.7)
    fade_exponent: f32,
    /// lazer: `IntervalMultiplier` (ArgonCursorTrail 0.4, CursorTrail 1)
    interval_multiplier: f32,
    parts: Box<[TrailPart; MAX_SPRITES]>,
    current_index: usize,
    /// lazer: `timeOffset` (the clock's time at `LoadComplete`; `None` until the first update)
    time_offset: Option<f64>,
    /// the clock's time of the last update (ms), for `resetTime`
    clock_now: f64,
    /// lazer: `time`: the clock in fade durations
    time: f32,
    last_position: Option<Vec2>,
    resampler: InputResampler,
    /// lazer: `NewPartScale` (`OsuCursor.CurrentExpandedScale`, set by `OsuCursorContainer.Update`)
    pub new_part_scale: Vec2,
    /// lazer: `PartRotation` in degrees (applied only with `AllowPartRotation`, which no skin sets)
    pub part_rotation: f32,
    /// lazer: `CursorScale`
    cursor_scale: Vec2,
    /// Draws nothing when false (measurements: the frame without the trail; lazer's trail is always on, `ShowCursorTrail` aside).
    pub enabled: bool,
}

impl CursorTrail {
    /// `node` is the trail's `Kind::Quads` node. `triangles`: `DefaultCursorTrail` (the Triangles skin), else `ArgonCursorTrail`.
    pub fn new(tree: &mut Tree, node: NodeId, texture: Texture, triangles: bool) -> CursorTrail {
        // room for every part's quad: the frame never allocates
        tree.quads_mut(node).reserve(MAX_SPRITES);
        let part = TrailPart { position: Vec2::ZERO, time: 0.0, scale: Vec2::ONE, invalidation_id: -1 };
        CursorTrail {
            node,
            texture,
            fade_exponent: if triangles { 1.7 } else { 4.0 },
            interval_multiplier: if triangles { 1.0 } else { 0.4 },
            parts: vec![part; MAX_SPRITES].into_boxed_slice().try_into().unwrap_or_else(|_| unreachable!("2048 parts")),
            current_index: 0,
            time_offset: None,
            clock_now: 0.0,
            time: 0.0,
            last_position: None,
            resampler: InputResampler { last_relevant_position: None, last_actual_position: None, is_raw_input: false },
            new_part_scale: Vec2::ONE,
            part_rotation: 0.0,
            cursor_scale: Vec2::ONE,
            enabled: true,
        }
    }

    /// lazer: CursorTrail.OnMouseMove -> AddTrail. `screen` is the mouse's position in window pixels of the tree's root.
    pub fn add_trail(&mut self, tree: &Tree, screen: Vec2) {
        // position = ToLocalSpace(position)
        let position = tree.to_local_space(self.node, screen);
        // InterpolateMovements is true
        let Some(last) = self.last_position else {
            self.last_position = Some(position);
            self.resampler.add_position(position);
            return;
        };
        if let Some(pos2) = self.resampler.add_position(position) {
            let pos1 = last;
            let diff = pos2 - pos1;
            let distance = length(diff);
            let direction = diff / distance;

            let interval = self.texture.display_width() * self.cursor_scale.x / 2.5 * self.interval_multiplier;
            // AvoidDrawingNearCursor is false
            let stop_at = distance;

            let mut d = interval;
            while d < stop_at {
                let at = pos1 + direction * d;
                self.last_position = Some(at);
                self.add_part(at);
                d += interval;
            }
        }
    }

    /// lazer: CursorTrail.addPart
    fn add_part(&mut self, local: Vec2) {
        let p = &mut self.parts[self.current_index];
        p.position = local;
        p.time = self.time + 1.0;
        p.scale = self.new_part_scale;
        p.invalidation_id += 1;
        self.current_index = (self.current_index + 1) % MAX_SPRITES;
    }

    /// lazer: CursorTrail.Update (after `LoadComplete`'s `resetTime`): the clock's time (ms) of this frame.
    pub fn update(&mut self, now: f64) {
        self.clock_now = now;
        let offset = *self.time_offset.get_or_insert(now);
        self.time = ((now - offset) / FADE_DURATION) as f32;
        if self.time > FADE_CLOCK_RESET_THRESHOLD {
            self.reset_time();
        }
    }

    /// lazer: CursorTrail.resetTime
    fn reset_time(&mut self) {
        for p in self.parts.iter_mut() {
            p.time -= self.time;
            if p.invalidation_id != -1 {
                p.invalidation_id += 1;
            }
        }
        self.time = 0.0;
        self.time_offset = Some(self.clock_now);
    }

    /// lazer: `TrailDrawNode.ApplyState` and `Draw`: the quads of the parts that have not run out, in the node's `Kind::Quads` list.
    /// Call it after the frame's update, with the node's `DrawInfo` and `DrawColourInfo` final.
    pub fn build_quads(&self, tree: &mut Tree) {
        let di = tree.draw_info(self.node);
        let ci = tree.draw_colour_info(self.node);
        let blend = if ci.blending.destination == BlendFactor::One { Blend::Additive } else { Blend::Alpha };
        let colours = [ci.colour.bl.0.to_array(), ci.colour.br.0.to_array(), ci.colour.tr.0.to_array(), ci.colour.tl.0.to_array()];
        let image = UiTexture::Image(self.texture.image());
        let (width, height) = (self.texture.display_width(), self.texture.display_height());
        // originPosition: TrailOrigin is Centre
        let origin = v2(0.5, 0.5);
        // AllowPartRotation is false: angle 0
        let (sin, cos) = (0.0f32.sin(), 0.0f32.cos());
        let time = self.time;
        let exponent = self.fade_exponent;
        let cursor_scale = self.cursor_scale;
        let quads = tree.quads_mut(self.node);
        quads.clear();
        if !self.enabled {
            return;
        }
        for part in self.parts.iter() {
            if part.invalidation_id == -1 {
                continue;
            }
            if time - part.time >= 1.0 {
                continue;
            }
            // sh_CursorTrail.vs: v_Colour = vec4(m_Colour.rgb, m_Colour.a * pow(clamp(m_Time - g_FadeClock, 0.0, 1.0), g_FadeExponent))
            let fade = (part.time - time).clamp(0.0, 1.0).powf(exponent);
            if fade <= 0.0 {
                continue;
            }
            let p = part.position;
            let corner = |x: f32, y: f32| {
                let local = rotate_around(v2(x, y), p, sin, cos);
                let w = di.matrix.transform(local);
                [w.x, w.y]
            };
            let left = p.x - width * origin.x * part.scale.x * cursor_scale.x;
            let right = p.x + width * (1.0 - origin.x) * part.scale.x * cursor_scale.x;
            let bottom = p.y + height * (1.0 - origin.y) * part.scale.y * cursor_scale.y;
            let top = p.y - height * origin.y * part.scale.y * cursor_scale.y;
            let faded = |c: [f32; 4]| [c[0], c[1], c[2], c[3] * fade];
            let mut q = UiQuad::new(
                image,
                Corners { bl: corner(left, bottom), br: corner(right, bottom), tr: corner(right, top), tl: corner(left, top) },
                Corners { bl: faded(colours[0]), br: faded(colours[1]), tr: faded(colours[2]), tl: faded(colours[3]) },
            );
            // TexturePosition is the texture's rectangle (`GetTextureRect`: the whole picture)
            q.texture_coords = Some([0.0, 0.0, 1.0, 1.0]);
            q.blend = blend;
            quads.push(q);
        }
    }

    /// How many parts are drawn this frame (tests).
    pub fn drawn(&self, tree: &Tree) -> usize {
        tree.node(self.node).quads.len()
    }
}

/// lazer: CursorTrail.TrailDrawNode.rotateAround
fn rotate_around(input: Vec2, origin: Vec2, sin: f32, cos: f32) -> Vec2 {
    let x_translated = input.x - origin.x;
    let y_translated = input.y - origin.y;
    v2(x_translated * cos - y_translated * sin, x_translated * sin + y_translated * cos) + origin
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resampler_keeps_the_corners_of_a_path() {
        let mut r = InputResampler { last_relevant_position: None, last_actual_position: None, is_raw_input: false };
        // whole numbers: the first position comes out, then only moves of 2 px or more that are not a short straight step
        assert_eq!(r.add_position(v2(0.0, 0.0)), Some(v2(0.0, 0.0)));
        assert_eq!(r.add_position(v2(1.0, 0.0)), None);
        assert_eq!(r.add_position(v2(3.0, 0.0)), None);
        assert_eq!(r.add_position(v2(20.0, 0.0)), Some(v2(20.0, 0.0)));
        // a fraction makes the input raw (this very call still goes through the checks: less than one pixel moved), then every
        // position comes out
        assert_eq!(r.add_position(v2(20.5, 0.0)), None);
        assert_eq!(r.add_position(v2(20.6, 0.0)), Some(v2(20.6, 0.0)));
    }

    #[test]
    fn part_alpha_follows_the_vertex_shader() {
        // an age of a quarter of the fade duration, Argon's exponent 4: (1 - 0.25)^4
        let part_time = 1.0f32;
        let now = 0.25f32;
        let fade = (part_time - now).clamp(0.0, 1.0).powf(4.0);
        assert!((fade - 0.31640625).abs() < 1e-6);
        // past the duration: 0
        assert_eq!((part_time - 1.5f32).clamp(0.0, 1.0).powf(4.0), 0.0);
    }
}
