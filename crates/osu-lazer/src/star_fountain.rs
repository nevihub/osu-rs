//! The star fountains of kiai time: `KiaiGameplayFountains` (the player's, two fountains at the bottom corners) and `KiaiMenuFountains`
//! (the main menu's), with `StarFountain`, its `StarFountainSpewer` (a `ParticleSpewer`) and `StarFountainSounds`.
//!
//! lazer: osu.Game/Screens/Play/KiaiGameplayFountains.cs (`Update`, `Shoot`, `GameplayStarFountainSpewer`),
//! osu.Game/Screens/Menu/KiaiMenuFountains.cs (`Update`, `Shoot`), osu.Game/Screens/Menu/StarFountain.cs (`StarFountain`,
//! `StarFountainSpewer`), osu.Game/Screens/Menu/StarFountainSounds.cs (`Play`), osu.Game/Graphics/ParticleSpewer.cs (`Update`,
//! `spawnParticle`; the draw node is `playfield::particles::blit_particles`).
//!
//! The random numbers come from the process's `RNG` (`crate::rng`), drawn in the order `CreateParticle` draws them.
//!
//! Sounds are not played here: [`KiaiFountains::take_sounds`] hands the host the `SkinnableSound` calls (`Gameplay/fountain-shoot` once, the
//! looping `Gameplay/fountain-loop` with its volume).
//!
//! shortcut: the texture is lazer's own `Menu/fountain-star` for every skin (lazer asks the skin first, `skin.GetTexture`, and a skin with a
//! `star2` answers with that); upgrade when a skin's fountain star matters.
//! shortcut: a volume transform that a later `Play` interrupts is replaced by the new volume at once; the sound nodes are not compared
//! under a fade.

use crate::playfield::particles::{blit_particles, FallingParticle};
use crate::sound::add_skinnable_sound;
use osu_ui::{v2, Anchor, Axes, BlendingParameters, Color4, ColourInfo, Kind, NodeId, Texture, Tree};

/// lazer: StarFountainSpewer.particle_duration_min / max
const PARTICLE_DURATION_MIN: f32 = 300.0;
const PARTICLE_DURATION_MAX: f32 = 1000.0;
/// lazer: StarFountainSpewer.ParticleGravity
const GRAVITY: f32 = 800.0;
/// lazer: StarFountainSounds.shoot_retrigger_delay / loop_fade_duration
const SHOOT_RETRIGGER_DELAY: f64 = 500.0;
const LOOP_FADE_DURATION: f64 = 500.0;
/// `Math.Abs(BeatSyncSource.Clock.CurrentTime - EffectPoint.Time) < 500`
const NEAR_EFFECT_POINT: f64 = 500.0;

/// Which of lazer's two fountain pairs this is.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum FountainKind {
    /// `KiaiGameplayFountains`: `GameplayStarFountain` at 75 px from the corners, 180 particles a second for 400 ms, thrown outwards.
    Gameplay,
    /// `KiaiMenuFountains`: `StarFountain` at 250 px from the corners, 240 a second for 800 ms, a random direction a shot.
    Menu,
}

/// A call lazer makes on the fountains' `SkinnableSound`s.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum FountainSound {
    /// `shootSample.Play()` (`Gameplay/fountain-shoot`)
    Shoot,
    /// `loopSample.Play()` (`Gameplay/fountain-loop`, looping)
    LoopStart,
    /// `loopSample.Volume.Value` changed
    LoopVolume(f32),
    /// `loopSample.Stop()`
    LoopStop,
}

/// lazer: StarFountainSounds
#[derive(Default)]
struct Sounds {
    last_playback: Option<f64>,
    /// `loopSample.RequestedPlaying`
    loop_playing: bool,
    volume: f32,
    /// `loopFadeDelegate` (when it runs)
    fade_at: Option<f64>,
    /// `loopStopDelegate`
    stop_at: Option<f64>,
    /// the running `TransformBindableTo(loopSample.Volume, 0, loop_fade_duration)`: (start time, volume at its start)
    fade: Option<(f64, f32)>,
    out: Vec<FountainSound>,
}

impl Sounds {
    /// `StarFountainSounds.Play`
    fn play(&mut self, now: f64) {
        self.fade_at = None;
        self.stop_at = None;
        // Only play 'shootSample' if enough time has passed since last `Play()` call.
        if self.last_playback.is_none_or(|l| now - l > SHOOT_RETRIGGER_DELAY) {
            self.last_playback = Some(now);
            self.stop_loop();
            self.out.push(FountainSound::Shoot);
            return;
        }
        self.last_playback = Some(now);
        // Only call `Play()` if `loopSample` is not already playing, to prevent restarting the sample each time.
        if !self.loop_playing {
            self.fade = None;
            self.volume = 1.0;
            self.out.push(FountainSound::LoopVolume(1.0));
            self.loop_playing = true;
            self.out.push(FountainSound::LoopStart);
        }
        // Schedule a volume fadeout, followed by a `Stop()`.
        self.fade_at = Some(now + SHOOT_RETRIGGER_DELAY);
    }

    fn stop_loop(&mut self) {
        if self.loop_playing {
            self.loop_playing = false;
            self.out.push(FountainSound::LoopStop);
        }
    }

    /// The scheduler and the volume transform, on the sounds' clock.
    fn update(&mut self, now: f64) {
        if self.fade_at.is_some_and(|t| now >= t) {
            self.fade_at = None;
            self.fade = Some((now, self.volume));
            self.stop_at = Some(now + LOOP_FADE_DURATION);
        }
        if let Some((start, from)) = self.fade {
            let p = ((now - start) / LOOP_FADE_DURATION).clamp(0.0, 1.0);
            let v = (f64::from(from) * (1.0 - p)) as f32;
            if v != self.volume {
                self.volume = v;
                self.out.push(FountainSound::LoopVolume(v));
            }
            if p >= 1.0 {
                self.fade = None;
            }
        }
        if self.stop_at.is_some_and(|t| now >= t) {
            self.stop_at = None;
            self.stop_loop();
        }
    }
}

/// lazer: ParticleSpewer with StarFountainSpewer's (and GameplayStarFountainSpewer's) particles.
struct Spewer {
    node: NodeId,
    kind: FountainKind,
    particles: Vec<FallingParticle>,
    current_index: usize,
    last_particle_added: Option<f64>,
    time_between_spawns: f64,
    max_duration: f64,
    /// `Active.Value`
    active: bool,
    /// `deactivateDelegate`
    deactivate_at: Option<f64>,
    last_shoot_time: Option<f64>,
    last_shoot_direction: i32,
    /// The spewer's time as of its last update (`Time.Current`), for `IsPresent`.
    time: f64,
}

impl Spewer {
    fn new(node: NodeId, kind: FountainKind) -> Spewer {
        let per_second: usize = match kind {
            FountainKind::Gameplay => 180,
            FountainKind::Menu => 240,
        };
        let max_duration = f64::from(PARTICLE_DURATION_MAX);
        Spewer {
            node,
            kind,
            particles: vec![FallingParticle::default(); per_second * (max_duration / 1000.0).ceil() as usize],
            current_index: 0,
            last_particle_added: None,
            // `1000f / perSecond` is a float division
            time_between_spawns: f64::from(1000.0f32 / per_second as f32),
            max_duration,
            active: false,
            deactivate_at: None,
            last_shoot_time: None,
            last_shoot_direction: 0,
            time: f64::MIN,
        }
    }

    /// `ShootDuration`
    fn shoot_duration(&self) -> f64 {
        match self.kind {
            FountainKind::Gameplay => 400.0,
            FountainKind::Menu => 800.0,
        }
    }

    /// `ParticleSpewer.IsPresent`'s own part
    fn has_active_particles(&self) -> bool {
        self.active || self.last_particle_added.is_some_and(|l| l + self.max_duration > self.time)
    }

    /// `Active.Value = active`: a new activation lets a particle spawn at once (`LoadComplete`'s `BindValueChanged`).
    fn set_active(&mut self, active: bool) {
        if self.active == active {
            return;
        }
        self.active = active;
        if active {
            self.last_particle_added = None;
        }
    }

    /// lazer: StarFountainSpewer.Shoot
    fn shoot(&mut self, now: f64, direction: i32) {
        self.set_active(true);
        self.deactivate_at = Some(now + self.shoot_duration());
        self.last_shoot_time = Some(now);
        self.last_shoot_direction = direction;
    }

    /// `Scheduler.Update` then `ParticleSpewer.Update` at the clock's `now`.
    fn update(&mut self, now: f64) {
        self.time = now;
        if self.deactivate_at.is_some_and(|t| now >= t) {
            self.deactivate_at = None;
            self.set_active(false);
        }
        if !self.active {
            return;
        }
        let Some(last) = self.last_particle_added else {
            self.last_particle_added = Some(now);
            self.spawn_particle();
            return;
        };
        let time_elapsed = now - last;
        // Avoid spawning too many particles if a long amount of time has passed.
        if time_elapsed.abs() > self.max_duration {
            self.last_particle_added = Some(now);
            self.spawn_particle();
            return;
        }
        let mut i = 0;
        while f64::from(i) < time_elapsed / self.time_between_spawns {
            self.last_particle_added = Some(self.last_particle_added.unwrap_or(now) + self.time_between_spawns);
            self.spawn_particle();
            i += 1;
        }
    }

    fn spawn_particle(&mut self) {
        let mut p = self.create_particle();
        p.start_time = self.last_particle_added.unwrap_or(0.0) as f32;
        self.particles[self.current_index] = p;
        self.current_index = (self.current_index + 1) % self.particles.len();
    }

    /// lazer: StarFountainSpewer.CreateParticle (the object initialiser's draw order)
    fn create_particle(&self) -> FallingParticle {
        let duration = next_single_range(PARTICLE_DURATION_MIN, PARTICLE_DURATION_MAX);
        let start_angle = random_variance(4.0);
        let end_angle = random_variance(2.0);
        let end_scale = 2.2 + random_variance(0.4);
        let vx = self.current_angle();
        let vy = -1400.0 + random_variance(100.0);
        FallingParticle { start_time: 0.0, start_position: v2(0.0, 50.0), velocity: v2(vx, vy), duration, start_angle, end_angle, end_scale }
    }

    /// `GetCurrentAngle`
    fn current_angle(&self) -> f32 {
        match self.kind {
            FountainKind::Gameplay => {
                const X_VELOCITY_FROM_DIRECTION: f32 = 450.0;
                const X_VELOCITY_TO_DIRECTION: f32 = 600.0;
                self.last_shoot_direction as f32 * next_single_range(X_VELOCITY_FROM_DIRECTION, X_VELOCITY_TO_DIRECTION)
            }
            FountainKind::Menu => {
                const X_VELOCITY_RANDOM_VARIANCE: f32 = 60.0;
                const X_VELOCITY_FROM_DIRECTION: f32 = 500.0;
                let since = self.time - self.last_shoot_time.unwrap_or(0.0);
                self.last_shoot_direction as f32 * X_VELOCITY_FROM_DIRECTION * (1.0 - 2.0 * since / self.shoot_duration()) as f32 + random_variance(X_VELOCITY_RANDOM_VARIANCE)
            }
        }
    }
}

/// `RNG.NextSingle(minValue, maxValue)`
fn next_single_range(min: f32, max: f32) -> f32 {
    min + crate::rng::next_single() * (max - min)
}

/// `getRandomVariance`
fn random_variance(variance: f32) -> f32 {
    next_single_range(-variance, variance)
}

/// `KiaiGameplayFountains` or `KiaiMenuFountains`: two fountains and their sounds.
pub struct KiaiFountains {
    pub node: NodeId,
    kind: FountainKind,
    texture: Texture,
    left: Spewer,
    right: Spewer,
    sounds: Sounds,
    is_triggered: bool,
}

impl KiaiFountains {
    /// `load`: the fountains and the `StarFountainSounds` nodes under a new full-size container in `parent`.
    pub fn add(tree: &mut Tree, parent: NodeId, kind: FountainKind, texture: Texture) -> KiaiFountains {
        let (name, fountain_name, spewer_name, x) = match kind {
            FountainKind::Gameplay => ("KiaiGameplayFountains", "GameplayStarFountain", "GameplayStarFountainSpewer", 75.0),
            FountainKind::Menu => ("KiaiMenuFountains", "StarFountain", "StarFountainSpewer", 250.0),
        };
        let node = tree.add(parent, Kind::Container);
        tree.set_type_name(node, name);
        tree.set_relative_size_axes(node, Axes::BOTH);
        tree.set_width(node, 1.0);
        tree.set_height(node, 1.0);
        let fountain = |tree: &mut Tree, anchor: Anchor, x: f32| {
            let f = tree.add(node, Kind::Container);
            tree.set_type_name(f, fountain_name);
            tree.set_anchor(f, anchor);
            tree.set_origin(f, anchor);
            tree.set_x(f, x);
            // the spewer is a Sprite: sized by its texture, additive, absent until it has particles
            let s = tree.add(f, Kind::Quads);
            tree.set_type_name(s, spewer_name);
            tree.set_size(s, v2(texture.display_width(), texture.display_height()));
            tree.set_colour(s, ColourInfo::from_color4(Color4::WHITE));
            tree.set_blending(s, BlendingParameters::ADDITIVE);
            tree.set_alpha(s, 0.0);
            Spewer::new(s, kind)
        };
        let left = fountain(tree, Anchor::BOTTOM_LEFT, x);
        let right = fountain(tree, Anchor::BOTTOM_RIGHT, -x);
        // `StarFountainSounds`: a `CompositeComponent` of the two `SkinnableSound`s
        let sounds = tree.add(node, Kind::Container);
        tree.set_type_name(sounds, "StarFountainSounds");
        add_skinnable_sound(tree, sounds, "Gameplay/fountain-shoot");
        let lp = add_skinnable_sound(tree, sounds, "Gameplay/fountain-loop");
        tree.set_type_name(lp.node, "PausableSkinnableSound");
        KiaiFountains { node, kind, texture, left, right, sounds: Sounds::default(), is_triggered: false }
    }

    /// One frame's `Update` (before `Tree::update`): the container's own `Update` (the kiai check), then the fountains' and the sounds'.
    /// `now` is the fountains' clock (the gameplay clock, the menu screen's clock); `kiai` and `effect_time` are the beat sync source's
    /// effect point at its clock's `track_time`. `enabled` is the `StarFountains` setting (the gameplay container only; the menu has none).
    /// `play_sounds` is false while the window is in the background (the menu does not play then).
    #[allow(clippy::too_many_arguments)]
    pub fn update(&mut self, tree: &mut Tree, now: f64, kiai: bool, effect_time: f64, track_time: f64, enabled: bool, play_sounds: bool) {
        if enabled {
            if kiai && !self.is_triggered {
                let is_near_effect_point = (track_time - effect_time).abs() < NEAR_EFFECT_POINT;
                if is_near_effect_point {
                    self.shoot(now, play_sounds);
                }
            }
            self.is_triggered = kiai;
        }
        self.left.update(now);
        self.right.update(now);
        self.sounds.update(now);
        for s in [&self.left, &self.right] {
            tree.set_alpha(s.node, if s.has_active_particles() { 1.0 } else { 0.0 });
        }
    }

    /// `Shoot`
    pub fn shoot(&mut self, now: f64, play_sounds: bool) {
        match self.kind {
            FountainKind::Gameplay => {
                self.left.shoot(now, 1);
                self.right.shoot(now, -1);
            }
            FountainKind::Menu => match crate::rng::next_int_range(-1, 2) {
                -1 => {
                    self.left.shoot(now, 1);
                    self.right.shoot(now, -1);
                }
                0 => {
                    self.left.shoot(now, 0);
                    self.right.shoot(now, 0);
                }
                _ => {
                    self.left.shoot(now, -1);
                    self.right.shoot(now, 1);
                }
            },
        }
        // Menu: "Don't play SFX when game is in background, as it can be a bit noisy."
        if play_sounds {
            self.sounds.play(now);
        }
    }

    /// The sample calls since the last call.
    pub fn take_sounds(&mut self) -> Vec<FountainSound> {
        std::mem::take(&mut self.sounds.out)
    }

    /// Stops the loop at once (the screen's samples are disabled: `samplePlaybackDisabled`, a pause).
    pub fn stop_sounds(&mut self) {
        self.sounds.fade_at = None;
        self.sounds.stop_at = None;
        self.sounds.fade = None;
        self.sounds.stop_loop();
    }

    /// Whether a fountain has particles alive or is spewing.
    pub fn is_shooting(&self) -> bool {
        self.left.has_active_particles() || self.right.has_active_particles()
    }

    /// `ParticleSpewerDrawNode.Blit` of both spewers (after the frame's update).
    pub fn build_quads(&self, tree: &mut Tree) {
        for s in [&self.left, &self.right] {
            blit_particles(tree, s.node, &self.texture, &s.particles, s.time as f32, GRAVITY, s.max_duration as f32);
        }
    }

    /// The particle slots of the left fountain (tests).
    pub fn left_particles(&self) -> &[FallingParticle] {
        &self.left.particles
    }

    /// The particle slots of the right fountain (tests).
    pub fn right_particles(&self) -> &[FallingParticle] {
        &self.right.particles
    }

    /// Whether the left spewer is spawning (`Active.Value`, tests).
    pub fn left_active(&self) -> bool {
        self.left.active
    }

    /// Whether the right spewer is spawning (`Active.Value`, tests).
    pub fn right_active(&self) -> bool {
        self.right.active
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn spewer(kind: FountainKind) -> Spewer {
        let mut tree = Tree::new();
        let root = tree.root();
        let node = tree.add(root, Kind::Quads);
        Spewer::new(node, kind)
    }

    #[test]
    fn a_gameplay_shot_lasts_400_ms_and_throws_outwards() {
        crate::rng::reseed(crate::rng::ORACLE_SEED);
        let mut s = spewer(FountainKind::Gameplay);
        s.shoot(1000.0, 1);
        s.update(1000.0);
        s.update(1100.0);
        let made: Vec<FallingParticle> = s.particles.iter().copied().filter(|p| p.duration != 0.0).collect();
        // 180 a second: 5.555 ms apart; the first at 1000, then `i < 100 / 5.555` (18 or 19 more, the float division decides)
        assert!((19..=20).contains(&made.len()), "{}", made.len());
        for p in &made {
            assert!(p.velocity.x >= 450.0 && p.velocity.x < 600.0, "{}", p.velocity.x);
            assert!(p.velocity.y >= -1500.0 && p.velocity.y < -1300.0);
            assert_eq!(p.start_position, v2(0.0, 50.0));
        }
        s.update(1399.0);
        assert!(s.active);
        s.update(1400.0);
        assert!(!s.active, "ShootDuration 400");
        assert!(s.has_active_particles());
        s.update(2500.0);
        assert!(!s.has_active_particles());
    }

    #[test]
    fn a_menu_shot_slows_its_sideways_throw() {
        crate::rng::reseed(crate::rng::ORACLE_SEED);
        let mut s = spewer(FountainKind::Menu);
        s.shoot(0.0, 1);
        s.update(0.0);
        s.update(400.0);
        // the throw is 500 * (1 - 2 * t / 800) +- 60: at t = 0 it is 500, at 400 ms it is 0
        let first = s.particles[0];
        assert!(first.velocity.x > 440.0 && first.velocity.x < 560.0, "{}", first.velocity.x);
        let last = s.particles.iter().rev().find(|p| p.duration != 0.0).unwrap();
        assert!(last.velocity.x.abs() <= 60.0, "{}", last.velocity.x);
    }

    #[test]
    fn the_sounds_shoot_once_then_loop_and_fade() {
        let mut s = Sounds::default();
        s.play(1000.0);
        assert_eq!(std::mem::take(&mut s.out), vec![FountainSound::Shoot]);
        // within 500 ms of the last play: the loop starts
        s.play(1200.0);
        assert_eq!(std::mem::take(&mut s.out), vec![FountainSound::LoopVolume(1.0), FountainSound::LoopStart]);
        // another play keeps the loop and moves the fade out
        s.play(1400.0);
        assert!(s.out.is_empty());
        s.update(1800.0);
        assert!(s.out.is_empty());
        s.update(1900.0);
        s.update(2150.0);
        assert!(s.out.contains(&FountainSound::LoopVolume(0.5)), "{:?}", s.out);
        s.update(2400.0);
        assert_eq!(s.out.last(), Some(&FountainSound::LoopStop));
        s.out.clear();
        // a play more than 500 ms after the last one shoots again
        s.play(5000.0);
        assert_eq!(std::mem::take(&mut s.out), vec![FountainSound::Shoot]);
    }

    #[test]
    fn the_container_shoots_once_per_kiai_section_near_its_effect_point() {
        let mut tree = Tree::new();
        let root = tree.root();
        let tex = Texture::from_rgba("t", "resources", vec![255; 4 * 4], 2, 2, 2.0).expect("texture");
        let mut f = KiaiFountains::add(&mut tree, root, FountainKind::Gameplay, tex);
        // far from the effect point (a seek into a kiai section): no shot
        f.update(&mut tree, 10_000.0, true, 1000.0, 10_000.0, true, true);
        assert!(!f.is_shooting());
        f.update(&mut tree, 10_100.0, false, 1000.0, 10_100.0, true, true);
        // the section starts: one shot, the next frames of it do not shoot again
        f.update(&mut tree, 20_000.0, true, 20_000.0, 20_000.0, true, true);
        assert!(f.is_shooting());
        assert_eq!(f.take_sounds(), vec![FountainSound::Shoot]);
        f.update(&mut tree, 20_016.0, true, 20_000.0, 20_016.0, true, true);
        assert!(f.take_sounds().is_empty());
        // the setting off: nothing shoots (and the trigger does not move)
        f.update(&mut tree, 30_000.0, false, 30_000.0, 30_000.0, true, true);
        f.update(&mut tree, 40_000.0, true, 40_000.0, 40_000.0, false, true);
        assert!(f.take_sounds().is_empty());
    }
}
