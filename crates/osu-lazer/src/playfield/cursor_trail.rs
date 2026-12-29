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
//! that clock with its step clock, which moves once per host frame and stands still across a frame's frame-stable sub-passes:
//! `LegacyCursorTrail.Update` runs on each sub-pass, but `Time.Current` is the host frame's, so a disjoint trail adds at most one
//! part per host frame, at its first pass). The host gives the time with [`CursorTrail::update`]; parts are made in the input phase
//! from the values of the last update, as lazer's `OnMouseMove` does.
//!
//! shortcut: a part whose fade factor is 0 (older than one fade duration, which lazer still sends to the shader until two) is not
//! drawn (nothing changes in the frame: alpha 0 adds and blends nothing); `CursorScale` is 1 (see `cursor.rs`).

use osu_render::{Blend, SpriteGeom, SpritePart, UiSpriteRun, UiTexture};
use osu_ui::colour::BlendFactor;
use osu_ui::{NodeId, Texture, Tree, Vec2};

/// lazer: CursorTrail.max_sprites
const MAX_SPRITES: usize = 2048;
/// lazer: CursorTrail.FadeDuration (the default; `LegacyCursorTrail` overrides it)
const FADE_DURATION: f64 = 300.0;
/// lazer: LegacyCursorTrail.disjoint_trail_time_separation
const DISJOINT_TRAIL_TIME_SEPARATION: f64 = 1000.0 / 60.0;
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

/// What differs between the trails (`ArgonCursorTrail`, `DefaultCursorTrail`, `LegacyCursorTrail`): the virtual members of `CursorTrail`.
#[derive(Clone, Copy, Debug)]
pub struct TrailParams {
    /// `FadeExponent`
    pub fade_exponent: f32,
    /// `IntervalMultiplier`
    pub interval_multiplier: f32,
    /// `FadeDuration`
    pub fade_duration: f64,
    /// `AvoidDrawingNearCursor`
    pub avoid_near_cursor: bool,
    /// `InterpolateMovements`
    pub interpolate: bool,
    /// `LegacyCursorTrail.DisjointTrail`: parts come every 1000 / 60 ms at the last mouse position, not along the movement
    pub disjoint: bool,
    /// `AllowPartRotation`
    pub allow_part_rotation: bool,
    /// `TrailOrigin` as a fraction of the texture
    pub origin: [f32; 2],
}

impl TrailParams {
    /// `ArgonCursorTrail` (`triangles`: `OsuCursorContainer.DefaultCursorTrail`)
    pub fn skinned(triangles: bool) -> TrailParams {
        TrailParams {
            fade_exponent: if triangles { 1.7 } else { 4.0 },
            interval_multiplier: if triangles { 1.0 } else { 0.4 },
            fade_duration: FADE_DURATION,
            avoid_near_cursor: false,
            interpolate: true,
            disjoint: false,
            allow_part_rotation: false,
            origin: [0.5, 0.5],
        }
    }

    /// `LegacyCursorTrail`: `centre` is `CursorCentre`, `rotate` `CursorTrailRotate`.
    // lazer: LegacyCursorTrail.cs (load and the overrides)
    pub fn legacy(disjoint: bool, centre: bool, rotate: bool) -> TrailParams {
        TrailParams {
            fade_exponent: 1.0,
            // Updated from GameplayCursorSize independently of automatic CS scaling.
            interval_multiplier: 1.0,
            fade_duration: if disjoint { 150.0 } else { 500.0 },
            avoid_near_cursor: !disjoint,
            interpolate: !disjoint,
            disjoint,
            allow_part_rotation: rotate,
            // `TrailOrigin = centre ? Centre : TopLeft` for a disjoint trail, else the default Centre
            origin: if disjoint && !centre { [0.0, 0.0] } else { [0.5, 0.5] },
        }
    }
}

pub struct CursorTrail {
    /// the `Kind::Quads` node
    node: NodeId,
    params: TrailParams,
    /// `LegacyCursorTrail.currentPosition`: the last mouse position, in window pixels (a disjoint trail only)
    current_position: Option<Vec2>,
    /// `LegacyCursorTrail.lastTrailTime`
    last_trail_time: f64,
    texture: Texture,
    parts: Box<[TrailPart; MAX_SPRITES]>,
    current_index: usize,
    /// lazer: `timeOffset` (the clock's time at `LoadComplete`; `None` until the first update)
    time_offset: Option<f64>,
    /// the clock's time of the last update (ms), for `resetTime`
    clock_now: f64,
    /// lazer: `time`: the clock in fade durations
    time: f32,
    /// Total parts ever added (the ring slot of insertion `k` is `k % MAX_SPRITES`): the live parts are a suffix of the
    /// insertions, so `build_quads` can visit only their ring slots (in index order, as before) instead of all 2048.
    added: u64,
    /// The `time` of the part added last, and whether the parts' times never went backwards in insertion order (the
    /// suffix argument needs it; a backward-going trail clock turns it off for good and every part is visited).
    last_part_time: Option<f32>,
    times_monotonic: bool,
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
    /// `node` is the trail's `Kind::Quads` node.
    pub fn new(_tree: &mut Tree, node: NodeId, texture: Texture, params: TrailParams) -> CursorTrail {
        // room for every part's quad: the frame never allocates
        // (the sprite run takes its room on the first frame)
        let part = TrailPart { position: Vec2::ZERO, time: 0.0, scale: Vec2::ONE, invalidation_id: -1 };
        CursorTrail {
            node,
            params,
            current_position: None,
            last_trail_time: 0.0,
            texture,
            parts: vec![part; MAX_SPRITES].into_boxed_slice().try_into().unwrap_or_else(|_| unreachable!("2048 parts")),
            current_index: 0,
            time_offset: None,
            clock_now: 0.0,
            time: 0.0,
            added: 0,
            last_part_time: None,
            times_monotonic: true,
            last_position: None,
            resampler: InputResampler { last_relevant_position: None, last_actual_position: None, is_raw_input: false },
            new_part_scale: Vec2::ONE,
            part_rotation: 0.0,
            cursor_scale: Vec2::ONE,
            enabled: true,
        }
    }

    /// lazer: CursorTrail.OnMouseMove (`LegacyCursorTrail.OnMouseMove` for a disjoint trail: it only keeps the position). `screen` is the
    /// mouse's position in window pixels of the tree's root.
    /// lazer: `CursorTrail.CursorScale`
    pub fn set_cursor_scale(&mut self, scale: Vec2, user_size: f32) {
        self.cursor_scale = scale;
        // lazer: LegacyCursorTrail.cs LegacyCursorTrail.IntervalMultiplier
        // Only continuous legacy trails leave a gap near the cursor. Disjoint trails use a timer.
        if self.params.avoid_near_cursor {
            self.params.interval_multiplier = 1.0 / user_size.max(1.0);
        }
    }

    pub fn on_mouse_move(&mut self, tree: &Tree, screen: Vec2) {
        if self.params.disjoint {
            // currentPosition = e.ScreenSpaceMousePosition; the base call is blocked, the trail is added from `Update`
            self.current_position = Some(screen);
        } else {
            self.add_trail(tree, screen);
        }
    }

    /// lazer: CursorTrail.AddTrail. `screen` is the mouse's position in window pixels of the tree's root.
    fn add_trail(&mut self, tree: &Tree, screen: Vec2) {
        // position = ToLocalSpace(position)
        let position = tree.to_local_space(self.node, screen);
        if !self.params.interpolate {
            self.last_position = Some(position);
            self.add_part(position);
            return;
        }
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

            let interval = self.texture.display_width() * self.cursor_scale.x / 2.5 * self.params.interval_multiplier;
            let stop_at = distance - if self.params.avoid_near_cursor { interval } else { 0.0 };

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
        if !p.time.is_finite() || self.last_part_time.is_some_and(|last| p.time < last) {
            self.times_monotonic = false;
        }
        self.last_part_time = Some(p.time);
        self.added += 1;
        p.scale = self.new_part_scale;
        p.invalidation_id += 1;
        self.current_index = (self.current_index + 1) % MAX_SPRITES;
    }

    /// lazer: CursorTrail.Update (after `LoadComplete`'s `resetTime`): the clock's time (ms) of this frame.
    pub fn update(&mut self, tree: &Tree, now: f64) {
        self.clock_now = now;
        // lazer: LegacyCursorTrail.lastTrailTime starts at 0 on the trail's own clock, which starts at its construction; the clock
        // handed in here starts at the play's first frame (the harness's gameplay clock can start well below 0), so anchor the
        // disjoint separation there instead of at the absolute 0.
        let offset = *self.time_offset.get_or_insert_with(|| {
            self.last_trail_time = now;
            now
        });
        self.time = ((now - offset) / self.params.fade_duration) as f32;
        if self.time > FADE_CLOCK_RESET_THRESHOLD {
            self.reset_time();
        }
        // LegacyCursorTrail.Update: a disjoint trail adds a part at the last position every 1000 / 60 ms
        if self.params.disjoint
            && let Some(p) = self.current_position
            && now - self.last_trail_time >= DISJOINT_TRAIL_TIME_SEPARATION
        {
            self.last_trail_time = now;
            self.add_trail(tree, p);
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
        // every part shifted by the same amount, so the insertion order of the times stands
        if let Some(last) = self.last_part_time {
            self.last_part_time = Some(last - self.time);
        }
        self.time = 0.0;
        self.time_offset = Some(self.clock_now);
    }

    /// lazer: `TrailDrawNode.ApplyState` and `Draw`: the parts that have not run out, as the node's sprite run (the renderer forms the quads;
    /// `SpriteGeom::corners` is `TrailDrawNode.Draw`'s corner arithmetic). Call it after the frame's update, with the node's `DrawInfo`
    /// and `DrawColourInfo` final.
    pub fn build_quads(&self, tree: &mut Tree) {
        let di = tree.draw_info(self.node);
        let ci = tree.draw_colour_info(self.node);
        let blend = if ci.blending.destination == BlendFactor::One { Blend::Additive } else { Blend::Alpha };
        let colours = [ci.colour.bl.0.to_array(), ci.colour.br.0.to_array(), ci.colour.tr.0.to_array(), ci.colour.tl.0.to_array()];
        // lazer: CursorTrail.cs TrailDrawNode.ApplyState `angle = AllowPartRotation ? float.DegreesToRadians(PartRotation) : 0`, Draw `MathF.Sin/Cos`
        // .NET's float.DegreesToRadians multiplies by the precomputed (PI / 180) factor.
        let angle = if self.params.allow_part_rotation { self.part_rotation * (std::f32::consts::PI / 180.0) } else { 0.0 };
        let (sin, cos) = (angle.sin(), angle.cos());
        let geom = SpriteGeom {
            texture: UiTexture::Image(self.texture.image()),
            matrix: di.matrix.r,
            size: [self.texture.display_width(), self.texture.display_height()],
            origin: self.params.origin,
            cursor_scale: [self.cursor_scale.x, self.cursor_scale.y],
            colours,
            blend,
            sin,
            cos,
        };
        let time = self.time;
        let exponent = self.params.fade_exponent;
        let slot = tree.sprite_run_mut(self.node);
        let run = slot.get_or_insert_with(|| Box::new(UiSpriteRun { geom, parts: Vec::with_capacity(MAX_SPRITES) }));
        run.geom = geom;
        run.parts.clear();
        if !self.enabled {
            return;
        }
        // The parts that can be drawn are a suffix of the insertions (their times never went backwards, and a part is
        // skipped when `part.time <= time`, where `fade <= 0`): visit only their ring slots, in index order as the full
        // scan did. The per-part checks below are unchanged, so every live part is judged identically.
        let mut ranges = [(0usize, MAX_SPRITES), (0usize, 0usize)];
        if self.times_monotonic && time.is_finite() && self.added > 0 {
            let first_kept = self.added.saturating_sub(MAX_SPRITES as u64);
            // first insertion in [first_kept, added) whose fade is nonzero (`part.time > time`)
            let (mut lo, mut hi) = (first_kept, self.added);
            while lo < hi {
                let mid = lo + (hi - lo) / 2;
                if self.parts[(mid % MAX_SPRITES as u64) as usize].time > time {
                    hi = mid;
                } else {
                    lo = mid + 1;
                }
            }
            let len = (self.added - lo) as usize;
            let start = (lo % MAX_SPRITES as u64) as usize;
            ranges = if start + len <= MAX_SPRITES {
                [(start, start + len), (0, 0)]
            } else {
                [(0, start + len - MAX_SPRITES), (start, MAX_SPRITES)]
            };
        }
        for &(from, to) in &ranges {
            for part in &self.parts[from..to] {
                if part.invalidation_id == -1 {
                    continue;
                }
                if time - part.time >= 1.0 {
                    continue;
                }
                // sh_CursorTrail.vs: v_Colour = vec4(m_Colour.rgb, m_Colour.a * pow(clamp(m_Time - g_FadeClock, 0.0, 1.0), g_FadeExponent))
                let fade = fade_pow((part.time - time).clamp(0.0, 1.0), exponent);
                if fade <= 0.0 {
                    continue;
                }
                run.parts.push(SpritePart { position: [part.position.x, part.position.y], scale: [part.scale.x, part.scale.y], fade });
            }
        }
    }

    /// How many parts are drawn this frame (tests).
    pub fn drawn(&self, tree: &Tree) -> usize {
        tree.node(self.node).sprite_run.as_ref().map_or(0, |r| r.parts.len())
    }
}

/// `pow(x, exponent)` of the vertex shader, which the GPU computes to a few ulp anyway. Argon's exponent 4 (the common case, 750 parts
/// a frame) is two multiplications instead of a `powf` call.
// shortcut: x^4 as (x*x)*(x*x) differs from a correctly rounded `powf` by at most 2 ulp, far below the 8-bit alpha it feeds; upgrade: never
#[inline]
fn fade_pow(x: f32, exponent: f32) -> f32 {
    if exponent == 4.0 {
        let x2 = x * x;
        x2 * x2
    } else {
        x.powf(exponent)
    }
}

/// lazer: CursorTrail.TrailDrawNode.rotateAround (the sprite run's `SpriteGeom::corners` does it inline; kept to check that)
#[cfg(test)]
fn rotate_around(input: Vec2, origin: Vec2, sin: f32, cos: f32) -> Vec2 {
    use osu_ui::v2;
    let x_translated = input.x - origin.x;
    let y_translated = input.y - origin.y;
    v2(x_translated * cos - y_translated * sin, x_translated * sin + y_translated * cos) + origin
}

#[cfg(test)]
mod tests {
    use super::*;
    use osu_ui::v2;

    #[test]
    fn continuous_legacy_spacing_uses_user_size_and_keeps_turns() {
        let mut tree = Tree::new();
        let node = tree.add(tree.root(), osu_ui::Kind::Quads);
        let texture = Texture::from_rgba("cursortrail", "test", vec![255; 40], 10, 1, 1.0).unwrap();
        let mut trail = CursorTrail::new(&mut tree, node, texture, TrailParams::legacy(false, true, false));
        // Automatic sizing brings a 2x cursor down to 1x, so parts are 10 / 2.5 / 2 = 2 units apart.
        trail.set_cursor_scale(Vec2::ONE, 2.0);
        for p in [v2(0.5, 0.0), v2(12.5, 0.0), v2(12.5, 12.0)] {
            trail.on_mouse_move(&tree, p);
        }
        assert_eq!(trail.parts[0].position, v2(2.5, 0.0));
        assert_eq!(trail.parts[3].position, v2(8.5, 0.0));
        assert!(trail.parts[4].position.y > 0.0);
        trail.set_cursor_scale(Vec2::ONE, 0.69);
        assert_eq!(trail.params.interval_multiplier, 1.0);
        trail.params = TrailParams::skinned(false);
        trail.set_cursor_scale(Vec2::ONE, 2.0);
        assert_eq!(trail.params.interval_multiplier, 0.4);
    }

    /// The corners the sprite run forms are the ones `TrailDrawNode.Draw` computes, to the last digit.
    #[test]
    fn sprite_corners_are_the_draw_nodes_corners() {
        let matrix = [[1.37, 0.011, 0.0], [-0.013, 1.37, 0.0], [412.3, 77.7, 1.0]];
        let geom = SpriteGeom {
            texture: UiTexture::White,
            matrix,
            size: [21.0, 21.0],
            origin: [0.5, 0.5],
            cursor_scale: [0.93, 0.93],
            colours: [[1.0; 4]; 4],
            blend: Blend::Alpha,
            sin: 0.0,
            cos: 1.0,
        };
        let m = osu_ui::Matrix3 { r: matrix };
        let (sin, cos) = (0.0f32.sin(), 0.0f32.cos());
        for k in 0..2000 {
            let f = k as f32;
            let part = SpritePart { position: [f * 0.37 - 100.1, f * 0.91 + 3.3], scale: [1.0 + f * 0.001, 1.2 - f * 0.0003], fade: 0.5 };
            let p = v2(part.position[0], part.position[1]);
            let [bl, br, tr, tl] = geom.corners(&part);
            let (w, h) = (21.0f32, 21.0f32);
            let (cs, sc) = (0.93f32, v2(part.scale[0], part.scale[1]));
            let left = p.x - w * 0.5 * sc.x * cs;
            let right = p.x + w * (1.0 - 0.5) * sc.x * cs;
            let bottom = p.y + h * (1.0 - 0.5) * sc.y * cs;
            let top = p.y - h * 0.5 * sc.y * cs;
            let corner = |x: f32, y: f32| {
                let w = m.transform(rotate_around(v2(x, y), p, sin, cos));
                [w.x, w.y]
            };
            assert_eq!([bl, br, tr, tl], [corner(left, bottom), corner(right, bottom), corner(right, top), corner(left, top)], "part {k}");
        }
    }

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

    /// lazer: `LegacyCursorTrail.Update` adds a part when `Time.Current - lastTrailTime >= 1000 / 60` (at most one per
    /// update, at the last mouse position): a 250 Hz path stamps every fifth frame, a higher refresh does not add extra
    /// stamps, and a long frame gap adds one stamp at the current position rather than a burst along it.
    #[test]
    fn disjoint_legacy_trail_stamps_once_per_separation_across_high_refresh_and_a_frame_gap() {
        let mut tree = Tree::new();
        let root = tree.root();
        let node = tree.add(root, osu_ui::Kind::Quads);
        let texture = Texture::from_rgba("cursortrail", "test", vec![255; 40], 10, 1, 1.0).unwrap();
        let mut trail = CursorTrail::new(&mut tree, node, texture, TrailParams::legacy(true, true, true));
        trail.update(&tree, 0.0);
        assert_eq!(trail.parts[0].invalidation_id, -1);

        trail.on_mouse_move(&tree, v2(10.0, 20.0));
        for t in [4.0, 8.0, 12.0, 16.0] {
            trail.update(&tree, t);
        }
        assert_eq!(trail.added, 0, "nothing before 1000 / 60 ms");
        trail.update(&tree, 20.0);
        assert_eq!(trail.added, 1);

        // LegacyCursorTrail.Update: 20 + 1000 / 60 falls between 36 and 37 ms.
        for k in 21..=36 {
            trail.update(&tree, k as f64);
            assert_eq!(trail.added, 1);
        }
        trail.update(&tree, 37.0);
        assert_eq!(trail.added, 2);
        trail.update(&tree, 40.0);
        assert_eq!(trail.added, 2);

        // A 100 ms frame gap: one stamp at the latest position, no parts along the skipped path.
        trail.on_mouse_move(&tree, v2(110.0, 20.0));
        trail.update(&tree, 140.0);
        assert_eq!(trail.added, 3);
        let last = (trail.current_index + MAX_SPRITES - 1) % MAX_SPRITES;
        assert_eq!(trail.parts[last].position, v2(110.0, 20.0));

        trail.on_mouse_move(&tree, v2(210.0, 20.0));
        trail.update(&tree, 141.0);
        assert_eq!(trail.added, 3, "the timer restarted at the gap's stamp");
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

    #[test]
    fn the_quick_fourth_power_is_a_powf_to_a_few_ulp() {
        for k in 0..=1000 {
            let x = k as f32 / 1000.0;
            let (a, b) = (fade_pow(x, 4.0), x.powf(4.0));
            assert!((a - b).abs() <= 2.0 * f32::EPSILON * b.max(f32::MIN_POSITIVE), "{x}: {a} vs {b}");
        }
        assert_eq!(fade_pow(0.37, 1.7), 0.37f32.powf(1.7));
    }
}
