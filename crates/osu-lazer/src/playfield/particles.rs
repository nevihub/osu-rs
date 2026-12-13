//! The legacy skin's cursor particles: lazer's `ParticleSpewer` and `LegacyCursorParticles` (two spewers of `star2`, one for breaks that
//! the pressed keys steer, one for a tracked slider or spinner in a kiai section).
//!
//! lazer: osu.Game/Graphics/ParticleSpewer.cs (`Update`, `spawnParticle`, `FallingParticle`, `ParticleSpewerDrawNode.Blit`),
//! osu.Game.Rulesets.Osu/Skinning/Legacy/LegacyCursorParticles.cs (`load`, `Update`, `isTracking`, `handleInput`,
//! `LegacyCursorParticleSpewer`). The draw node's work is done into each spewer's `Kind::Quads` leaf (one quad per particle, rotated
//! around its centre, through the node's matrix, with the node's colour times the particle's alpha, additive).
//!
//! The random numbers come from the process's `RNG` (`crate::rng`), drawn in the order `CreateParticle` draws them.
//!
//! shortcut: `Drawable.IsPresent` of a spewer (`Active || particles still alive`) is written as the node's alpha (0 while absent), so a
//! tree dump of an idle spewer is the same as lazer's (an absent node); nothing to upgrade.

use osu_render::{Blend, Corners, UiQuad, UiTexture};
use osu_ui::colour::BlendFactor;
use osu_ui::{v2, Color4, ColourInfo, NodeId, Texture, Tree, Vec2};

/// lazer: LegacyCursorParticleSpewer.particle_duration_min / max
const PARTICLE_DURATION_MIN: f32 = 300.0;
const PARTICLE_DURATION_MAX: f32 = 1000.0;
/// lazer: LegacyCursorParticleSpewer.max_velocity_frame_length
const MAX_VELOCITY_FRAME_LENGTH: f64 = 15.0;
/// lazer: LegacyCursorParticleSpewer.ParticleGravity
const GRAVITY: f32 = 240.0;
/// lazer: `new LegacyCursorParticleSpewer(texture, 20)` (break) and `(texture, 60)` (kiai)
const BREAK_PER_SECOND: usize = 20;
const KIAI_PER_SECOND: usize = 60;

/// lazer: LegacyCursorParticles.SpewDirection
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum SpewDirection {
    None,
    Left,
    Right,
    Omni,
}

/// lazer: ParticleSpewer.FallingParticle (`Duration == 0` is a slot never filled)
#[derive(Clone, Copy, Default, Debug, PartialEq)]
pub struct FallingParticle {
    pub start_time: f32,
    pub start_position: Vec2,
    pub velocity: Vec2,
    pub duration: f32,
    pub start_angle: f32,
    pub end_angle: f32,
    pub end_scale: f32,
}

impl FallingParticle {
    fn progress_at_time(&self, time_since_start: f32) -> f32 {
        (time_since_start / self.duration).clamp(0.0, 1.0)
    }

    pub fn alpha_at_time(&self, time_since_start: f32) -> f32 {
        1.0 - self.progress_at_time(time_since_start)
    }

    pub fn scale_at_time(&self, time_since_start: f32) -> f32 {
        lerp(1.0, f64::from(self.end_scale), f64::from(self.progress_at_time(time_since_start))) as f32
    }

    pub fn angle_at_time(&self, time_since_start: f32) -> f32 {
        lerp(f64::from(self.start_angle), f64::from(self.end_angle), f64::from(self.progress_at_time(time_since_start))) as f32
    }

    pub fn position_at_time(&self, time_since_start: f32, gravity: f32, max_duration: f32) -> Vec2 {
        let progress = self.progress_at_time(time_since_start);
        let current_gravity = v2(0.0, gravity * self.duration / max_duration * progress);
        let v = self.velocity + current_gravity;
        // `StartPosition + (Velocity + currentGravity) * timeSinceStart / maxDuration`
        v2(self.start_position.x + v.x * time_since_start / max_duration, self.start_position.y + v.y * time_since_start / max_duration)
    }
}

/// framework: `Interpolation.Lerp(double, double, double)`
fn lerp(start: f64, end: f64, amount: f64) -> f64 {
    start + (end - start) * amount
}

/// `RNG.NextSingle(minValue, maxValue)`
fn next_single_range(min: f32, max: f32) -> f32 {
    min + crate::rng::next_single() * (max - min)
}

/// lazer: ParticleSpewer with LegacyCursorParticleSpewer's particles and cursor velocity.
pub struct Spewer {
    pub node: NodeId,
    particles: Vec<FallingParticle>,
    current_index: usize,
    last_particle_added: Option<f64>,
    time_between_spawns: f64,
    max_duration: f64,
    /// `Active.Value`
    pub(super) active: bool,
    pub direction: SpewDirection,
    /// `cursorScreenPosition`
    cursor_screen_position: Option<Vec2>,
    cursor_velocity: Vec2,
    velocity_frame_length: f64,
    total_pos_difference: Vec2,
    /// The spewer's time as of its last `update` (`Time.Current`), for `IsPresent`.
    time: f64,
}

impl Spewer {
    fn new(node: NodeId, per_second: usize) -> Spewer {
        let max_duration = f64::from(PARTICLE_DURATION_MAX);
        Spewer {
            node,
            particles: vec![FallingParticle::default(); per_second * (max_duration / 1000.0).ceil() as usize],
            current_index: 0,
            last_particle_added: None,
            // `1000f / perSecond` is a float division
            time_between_spawns: f64::from(1000.0f32 / per_second as f32),
            max_duration,
            active: false,
            direction: SpewDirection::None,
            cursor_screen_position: None,
            cursor_velocity: Vec2::ZERO,
            velocity_frame_length: 0.0,
            total_pos_difference: Vec2::ZERO,
            time: f64::MIN,
        }
    }

    /// `ParticleSpewer.IsPresent`'s own part: `Active.Value || (lastParticleAdded + maxDuration) > Time.Current`
    pub fn has_active_particles(&self) -> bool {
        self.active || self.last_particle_added.is_some_and(|l| l + self.max_duration > self.time)
    }

    /// `Active.Value = active`: the velocity calculation starts over (the ctor's `BindValueChanged`) and a new activation lets a particle
    /// spawn at once (`LoadComplete`'s).
    pub fn set_active(&mut self, active: bool) {
        if self.active == active {
            return;
        }
        self.active = active;
        self.reset_velocity_calculation();
        if active {
            self.last_particle_added = None;
        }
    }

    fn reset_velocity_calculation(&mut self) {
        self.cursor_screen_position = None;
        self.total_pos_difference = Vec2::ZERO;
        self.velocity_frame_length = 0.0;
    }

    /// lazer: LegacyCursorParticleSpewer.OnMouseMove: `screen` is the mouse in screen space, `elapsed_frame_time` the clock's.
    pub fn on_mouse_move(&mut self, screen: Vec2, elapsed_frame_time: f64) {
        let Some(last) = self.cursor_screen_position else {
            self.cursor_screen_position = Some(screen);
            return;
        };
        // calculate cursor velocity.
        self.total_pos_difference = self.total_pos_difference + (screen - last);
        self.cursor_screen_position = Some(screen);
        self.velocity_frame_length += elapsed_frame_time.abs();
        if self.velocity_frame_length > MAX_VELOCITY_FRAME_LENGTH {
            let len = self.velocity_frame_length as f32;
            self.cursor_velocity = v2(self.total_pos_difference.x / len, self.total_pos_difference.y / len);
            self.total_pos_difference = Vec2::ZERO;
            self.velocity_frame_length = 0.0;
        }
    }

    /// lazer: ParticleSpewer.Update at the clock's `time`; `local` turns a screen position into the spewer's local space.
    pub fn update(&mut self, time: f64, local: impl Fn(Vec2) -> Vec2) {
        self.time = time;
        // `CanSpawnParticles`: `base.CanSpawnParticles && cursorScreenPosition.HasValue`
        if !self.active || self.cursor_screen_position.is_none() {
            return;
        }
        let Some(last) = self.last_particle_added else {
            self.last_particle_added = Some(time);
            self.spawn_particle(&local);
            return;
        };
        let time_elapsed = time - last;
        // Avoid spawning too many particles if a long amount of time has passed.
        if time_elapsed.abs() > self.max_duration {
            self.last_particle_added = Some(time);
            self.spawn_particle(&local);
            return;
        }
        let mut i = 0;
        while f64::from(i) < time_elapsed / self.time_between_spawns {
            self.last_particle_added = Some(self.last_particle_added.unwrap_or(time) + self.time_between_spawns);
            self.spawn_particle(&local);
            i += 1;
        }
    }

    fn spawn_particle(&mut self, local: &impl Fn(Vec2) -> Vec2) {
        let mut p = self.create_particle(local);
        p.start_time = self.last_particle_added.unwrap_or(0.0) as f32;
        self.particles[self.current_index] = p;
        self.current_index = (self.current_index + 1) % self.particles.len();
    }

    /// lazer: LegacyCursorParticleSpewer.CreateParticle (the object initialiser's draw order)
    fn create_particle(&self, local: &impl Fn(Vec2) -> Vec2) -> FallingParticle {
        let start_position = local(self.cursor_screen_position.unwrap_or(Vec2::ZERO));
        let duration = next_single_range(PARTICLE_DURATION_MIN, PARTICLE_DURATION_MAX);
        let start_angle = (crate::rng::next_double() * 4.0 - 2.0) as f32;
        let end_angle = next_single_range(-2.0, 2.0);
        let end_scale = crate::rng::next_single() * 2.0;
        let velocity = self.velocity();
        FallingParticle { start_time: 0.0, start_position, velocity, duration, start_angle, end_angle, end_scale }
    }

    /// lazer: LegacyCursorParticleSpewer.getVelocity
    fn velocity(&self) -> Vec2 {
        let mut velocity = Vec2::ZERO;
        match self.direction {
            SpewDirection::Left => velocity = v2(next_single_range(-460.0, 0.0), next_single_range(-40.0, 40.0)),
            SpewDirection::Right => velocity = v2(next_single_range(0.0, 460.0), next_single_range(-40.0, 40.0)),
            SpewDirection::Omni => velocity = v2(next_single_range(-460.0, 460.0), next_single_range(-160.0, 160.0)),
            SpewDirection::None => {}
        }
        velocity + v2(self.cursor_velocity.x * 40.0, self.cursor_velocity.y * 40.0)
    }

    /// The particle slots (tests).
    pub fn particles(&self) -> &[FallingParticle] {
        &self.particles
    }
}

/// lazer: LegacyCursorParticles (`breakSpewer`, `kiaiSpewer`)
pub struct CursorParticles {
    texture: Texture,
    pub break_spewer: Spewer,
    pub kiai_spewer: Spewer,
    left: bool,
    right: bool,
    /// `Clock.ElapsedFrameTime` as of the last update
    elapsed: f64,
    last_time: Option<f64>,
    mouse: Option<Vec2>,
}

impl CursorParticles {
    /// `load`: the two spewers' nodes (`Kind::Quads` leaves under `parent`), coloured `colour` (`StarBreakAdditive`). `texture` is `star2`
    /// with `ScaleAdjust` times `STABLE_MAGIC_SCALE_FACTOR`.
    pub fn add(tree: &mut Tree, parent: NodeId, texture: Texture, colour: Color4) -> CursorParticles {
        let mut make = |per_second: usize| {
            // ParticleSpewer is a Sprite: sized by its texture, `Anchor = Origin = Centre`, `Colour = starBreakAdditive`, Additive
            let node = tree.add(parent, osu_ui::Kind::Quads);
            tree.set_type_name(node, "LegacyCursorParticleSpewer");
            tree.set_anchor(node, osu_ui::Anchor::CENTRE);
            tree.set_origin(node, osu_ui::Anchor::CENTRE);
            tree.set_texture(node, Some(texture.clone()));
            tree.set_colour(node, ColourInfo::from_color4(colour));
            tree.set_blending(node, osu_ui::BlendingParameters::ADDITIVE);
            tree.set_alpha(node, 0.0);
            Spewer::new(node, per_second)
        };
        let break_spewer = make(BREAK_PER_SECOND);
        let kiai_spewer = make(KIAI_PER_SECOND);
        CursorParticles { texture, break_spewer, kiai_spewer, left: false, right: false, elapsed: 0.0, last_time: None, mouse: None }
    }

    /// `Active` of the break spewer follows `Player.IsBreakTime`.
    pub fn set_break_time(&mut self, in_break: bool) {
        self.break_spewer.set_active(in_break);
    }

    /// `LegacyCursorParticles.Update`'s result: some alive object of a kiai section is tracked (a slider's `Tracking`, a spinner's
    /// `RotationTracker.Tracking`) while the clock is in a kiai section.
    pub fn set_kiai_tracked(&mut self, tracked: bool) {
        self.kiai_spewer.set_active(tracked);
    }

    /// lazer: LegacyCursorParticles.handleInput (the break spewer's `Direction`)
    pub fn set_keys(&mut self, left: bool, right: bool) {
        if (left, right) == (self.left, self.right) {
            return;
        }
        self.left = left;
        self.right = right;
        self.break_spewer.direction = match (left, right) {
            (true, true) => SpewDirection::Omni,
            (true, false) => SpewDirection::Left,
            (false, true) => SpewDirection::Right,
            (false, false) => SpewDirection::None,
        };
    }

    /// lazer: LegacyCursorParticleSpewer.OnMouseMove reads the current
    /// frame-stable clock elapsed, including any replay sub-frame.
    pub fn begin_input(&mut self, time: f64) {
        self.elapsed = self.last_time.map_or(0.0, |l| time - l);
        self.last_time = Some(time);
    }

    /// `OnMouseMove` of both spewers (`IRequireHighFrequencyMousePosition`): `screen` in screen space.
    pub fn on_mouse_move(&mut self, screen: Vec2) {
        self.mouse = Some(screen);
        // lazer: ParticleSpewer.IsPresent excludes idle spewers from InputManager's
        // positional queue. They must not accumulate velocity before their first activation.
        for s in [&mut self.break_spewer, &mut self.kiai_spewer] {
            if s.has_active_particles() {
                s.on_mouse_move(screen, self.elapsed);
            }
        }
    }

    /// lazer: InputManager.Update sends IRequireHighFrequencyMousePosition
    /// one last event after all real moves, before LegacyCursorParticles.Update
    /// activates or stops the kiai spewer for this frame.
    pub fn finish_input(&mut self) {
        if let Some(screen) = self.mouse {
            self.on_mouse_move(screen);
        }
    }

    /// `ParticleSpewer.Update` of both, at the gameplay clock's `time`, before the tree's update.
    pub fn update(&mut self, tree: &mut Tree, time: f64) {
        for s in [&mut self.break_spewer, &mut self.kiai_spewer] {
            let node = s.node;
            s.update(time, |p| tree.to_local_space(node, p));
        }
        for s in [&self.break_spewer, &self.kiai_spewer] {
            tree.set_alpha(s.node, if s.has_active_particles() { 1.0 } else { 0.0 });
        }
    }

    /// `ParticleSpewerDrawNode.Blit`: the quads of the particles that have not run out, into each spewer's node (after the frame's update).
    pub fn build_quads(&self, tree: &mut Tree) {
        let time = self.last_time.unwrap_or(0.0);
        for s in [&self.break_spewer, &self.kiai_spewer] {
            blit_particles(tree, s.node, &self.texture, &s.particles, time as f32, GRAVITY, s.max_duration as f32);
        }
    }
}

/// lazer: ParticleSpewer.ParticleSpewerDrawNode.Blit: the quads of `particles` at `current_time`, into `node`'s `Kind::Quads` leaf (cleared
/// first; nothing while the node is not present). Shared by the cursor particles and the star fountains.
pub(crate) fn blit_particles(tree: &mut Tree, node: NodeId, texture: &Texture, particles: &[FallingParticle], current_time: f32, gravity: f32, max_duration: f32) {
    let present = tree.node(node).is_present();
    tree.quads_mut(node).clear();
    // nothing to draw: the draw and colour info below are not needed
    if !present || !particles.iter().any(|p| p.duration != 0.0) {
        return;
    }
    let di = tree.draw_info(node);
    let ci = tree.draw_colour_info(node);
    let blend = if ci.blending.destination == BlendFactor::One { Blend::Additive } else { Blend::Alpha };
    let (w, h) = (texture.display_width(), texture.display_height());
    let quads = tree.quads_mut(node);
    for p in particles {
        if p.duration == 0.0 {
            continue;
        }
        let time_since_start = current_time - p.start_time;
        // ignore particles from the future (a seek in a replay)
        if time_since_start < 0.0 {
            continue;
        }
        let alpha = p.alpha_at_time(time_since_start);
        if alpha <= 0.0 {
            continue;
        }
        let pos = p.position_at_time(time_since_start, gravity, max_duration);
        let scale = p.scale_at_time(time_since_start);
        let angle = p.angle_at_time(time_since_start);
        let (width, height) = (w * scale, h * scale);
        let (left, top) = (pos.x - width / 2.0, pos.y - height / 2.0);
        let centre = v2(left + width / 2.0, top + height / 2.0);
        let (cos, sin) = (angle.cos(), angle.sin());
        let at = |x: f32, y: f32| {
            let rx = centre.x + (x - centre.x) * cos + (y - centre.y) * sin;
            let ry = centre.y + (y - centre.y) * cos - (x - centre.x) * sin;
            let w = di.matrix.transform(v2(rx, ry));
            [w.x, w.y]
        };
        let colour = ci.colour.multiply_alpha(alpha);
        let colours = Corners { bl: colour.bl.0.to_array(), br: colour.br.0.to_array(), tr: colour.tr.0.to_array(), tl: colour.tl.0.to_array() };
        let mut q = UiQuad::new(
            UiTexture::Image(texture.image()),
            Corners { tl: at(left, top), tr: at(left + width, top), bl: at(left, top + height), br: at(left + width, top + height) },
            colours,
        );
        q.blend = blend;
        quads.push(q);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn spewer(per_second: usize) -> Spewer {
        let mut tree = Tree::new();
        let root = tree.root();
        let node = tree.add(root, osu_ui::Kind::Quads);
        Spewer::new(node, per_second)
    }

    #[test]
    fn particle_curves_are_lazers() {
        let p = FallingParticle { start_time: 0.0, start_position: v2(10.0, 20.0), velocity: v2(100.0, -50.0), duration: 500.0, start_angle: 1.0, end_angle: -1.0, end_scale: 0.5 };
        assert_eq!(p.alpha_at_time(250.0), 0.5);
        assert_eq!(p.alpha_at_time(900.0), 0.0, "past its duration");
        assert_eq!(p.scale_at_time(250.0), 0.75);
        assert_eq!(p.angle_at_time(250.0), 0.0);
        // gravity 240 * duration / maxDuration * progress = 240 * 0.5 * 0.5 = 60 on y: (100, 10) * 250 / 1000
        let pos = p.position_at_time(250.0, GRAVITY, 1000.0);
        assert_eq!((pos.x, pos.y), (10.0 + 25.0, 20.0 + 2.5));
    }

    #[test]
    fn spawns_at_the_rate_and_waits_for_a_mouse_move() {
        crate::rng::reseed(crate::rng::ORACLE_SEED);
        let mut s = spewer(20);
        s.set_active(true);
        s.update(1000.0, |p| p);
        assert!(s.particles().iter().all(|p| p.duration == 0.0), "no cursor position yet: nothing spawns");
        s.on_mouse_move(v2(5.0, 6.0), 16.0);
        s.update(1000.0, |p| p);
        let first = s.particles()[0];
        assert!(first.duration >= 300.0 && first.duration < 1000.0);
        assert_eq!((first.start_position.x, first.start_position.y, first.start_time), (5.0, 6.0, 1000.0));
        // 20 per second: 50 ms apart; `i < timeElapsed / timeBetweenSpawns` is true for i = 0, 1, 2 at 120 ms: three more (1050, 1100, 1150)
        s.update(1120.0, |p| p);
        let made: Vec<f32> = s.particles().iter().filter(|p| p.duration != 0.0).map(|p| p.start_time).collect();
        assert_eq!(made, vec![1000.0, 1050.0, 1100.0, 1150.0]);
        assert!(s.has_active_particles());
        s.set_active(false);
        assert!(s.has_active_particles(), "the particles still fall");
        s.update(2200.0, |p| p);
        assert!(!s.has_active_particles());
    }

    #[test]
    fn velocity_follows_the_cursor_and_the_keys() {
        crate::rng::reseed(crate::rng::ORACLE_SEED);
        let mut s = spewer(20);
        s.set_active(true);
        s.on_mouse_move(v2(0.0, 0.0), 8.0);
        s.on_mouse_move(v2(8.0, 0.0), 8.0);
        assert_eq!(s.cursor_velocity, Vec2::ZERO, "8 ms is not past the 15 ms frame length");
        s.on_mouse_move(v2(16.0, 0.0), 8.0);
        // 16 px over 16 ms
        assert_eq!(s.cursor_velocity, v2(1.0, 0.0));
        s.direction = SpewDirection::Left;
        let v = s.velocity();
        assert!(v.x >= -460.0 + 40.0 && v.x < 40.0 && v.y >= -40.0 && v.y < 80.0);
        // a state change starts the calculation over
        s.set_active(false);
        assert!(s.cursor_screen_position.is_none());
    }
}
