//! The Flashlight mod's state: where the light is, how big, how dim. Drawn by `osu_render::Scene::flashlight` (lazer's
//! `sh_CircularFlashlight.fs`).
//!
//! lazer: osu.Game/Rulesets/Mods/ModFlashlight.cs (`ModFlashlight<T>.Flashlight`: `GetSize`, `GetComboScaleFor`, `BreakTimeScale`,
//! the draw node), osu.Game.Rulesets.Osu/Mods/OsuModFlashlight.cs (`OsuFlashlight`: follow delay, size animation, slider dim, smoothness).
//!

use crate::break_tracker::BREAK_FADE_DURATION;
use osu_render::UiShader;
use osu_ui::{Axes, Color4, ColourInfo, Kind, NodeId, QuadShaders, Tree};

/// lazer: OsuModFlashlight.default_follow_delay
pub const DEFAULT_FOLLOW_DELAY: f64 = 120.0;
/// lazer: OsuModFlashlight.DefaultFlashlightSize
pub const DEFAULT_SIZE: f32 = 125.0;
/// lazer: OsuFlashlight `FlashlightSmoothness = 1.4f`
pub const SMOOTHNESS: f32 = 1.4;
/// lazer: ModFlashlight.BreakTimeScale
const BREAK_TIME_SCALE: f32 = 2.5;
/// lazer: OsuModFlashlight.scale_animation_speed (per ms, in `DefaultFlashlightSize` units)
const SCALE_ANIMATION_SPEED: f64 = 1.875 / 1000.0;
/// What a tracked slider dims the rest of the playfield to (`FlashlightDim`).
const SLIDER_DIM: f32 = 0.8;

/// The settings of the mod.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FlashlightSettings {
    /// `SizeMultiplier`, 0.5 to 2 in steps of 0.1
    pub size_multiplier: f32,
    /// `ComboBasedSize`
    pub combo_based_size: bool,
    /// `FollowDelay` (ms), 120 to 1200 in steps of 120
    pub follow_delay: f64,
}

impl Default for FlashlightSettings {
    fn default() -> Self {
        FlashlightSettings { size_multiplier: 1.0, combo_based_size: true, follow_delay: DEFAULT_FOLLOW_DELAY }
    }
}

/// lazer: ModFlashlight.GetComboScaleFor
pub fn combo_scale(combo: i32) -> f32 {
    if combo >= 200 {
        0.625
    } else if combo >= 100 {
        0.8125
    } else {
        1.0
    }
}

/// A slider that is on the playfield, as the flashlight sees it (`OsuFlashlight.OnSliderUpdate`).
#[derive(Clone, Copy, Debug)]
pub struct LiveSlider {
    pub index: usize,
    pub start_time: f64,
    pub tracking: bool,
}

/// The flashlight's drawable: a black `Box` over the whole parent (`flashlight.RelativeSizeAxes = Axes.Both; flashlight.Colour = Color4.Black`)
/// that draws with the flashlight shader (see [`Flashlight::apply`]). Add it after the playfield and before what draws over the light.
pub fn add_node(tree: &mut Tree, parent: NodeId) -> NodeId {
    let n = tree.add(parent, Kind::Box);
    tree.set_type_name(n, "OsuFlashlight");
    tree.set_relative_size_axes(n, Axes::BOTH);
    tree.set_width(n, 1.0);
    tree.set_height(n, 1.0);
    tree.set_colour(n, ColourInfo::from_color4(Color4::BLACK));
    n
}

/// `OsuFlashlight`.
#[derive(Clone, Debug)]
pub struct Flashlight {
    settings: FlashlightSettings,
    /// `FlashlightPosition`, in window pixels (starts at 0, 0 until the first mouse move)
    position: [f32; 2],
    /// `FlashlightSize.Y`
    size: f32,
    /// the running `TransformTo(FlashlightSize, ...)`: from, to, start time, duration
    size_transform: Option<(f32, f32, f64, f64)>,
    dim: f32,
    combo: i32,
    /// `isBreakTime.Value`
    is_break: bool,
    /// the times the scheduler runs `UpdateFlashlightSize(GetSize())` at (gameplay ms)
    scheduled: Vec<f64>,
    active_slider: Option<usize>,
    last_cursor: Option<[f32; 2]>,
    last_time: Option<f64>,
}

impl Flashlight {
    pub fn new(settings: FlashlightSettings) -> Flashlight {
        let mut f = Flashlight { settings, position: [0.0, 0.0], size: 0.0, size_transform: None, dim: 0.0, combo: 0, is_break: false, scheduled: Vec::new(), active_slider: None, last_cursor: None, last_time: None };
        // the constructor's `FlashlightSize = new Vector2(0, GetSize())`
        f.size = f.get_size();
        f
    }

    pub fn settings(&self) -> FlashlightSettings {
        self.settings
    }

    /// lazer: Flashlight.GetSize
    pub fn get_size(&self) -> f32 {
        let mut size = DEFAULT_SIZE * self.settings.size_multiplier;
        if self.is_break {
            size *= BREAK_TIME_SCALE;
        } else if self.settings.combo_based_size {
            size *= combo_scale(self.combo);
        }
        size
    }

    /// The light's radius now (`FlashlightSize.Y`, the length of the shader's `flashlightSize`) in osu! pixels.
    pub fn size(&self) -> f32 {
        self.size
    }

    pub fn position(&self) -> [f32; 2] {
        self.position
    }

    pub fn dim(&self) -> f32 {
        self.dim
    }

    /// lazer: OsuFlashlight.UpdateFlashlightSize: `TransformTo(FlashlightSize, size, duration)`. The duration is taken from the size the
    /// property had when the caller ran (for a scheduled task, `Drawable.UpdateSubTree` has already applied the frame's transforms);
    /// the start value is read when the transform first applies (the old transform is applied to the new one's start first,
    /// `TargetGroupingTransformTracker.UpdateTransforms`), and an old transform that starts later than now (the clock went back) is
    /// removed by `AddTransform`.
    fn update_size(&mut self, now: f64, size: f32) {
        let relative_delta = f64::from((self.size - size).abs() / DEFAULT_SIZE);
        let duration = relative_delta / SCALE_ANIMATION_SPEED;
        if self.size_transform.is_some_and(|(_, _, start, _)| start > now) {
            self.size_transform = None;
        }
        self.advance_size(now);
        self.size_transform = Some((self.size, size, now, duration));
        self.advance_size(now);
    }

    /// The tracker's update: a transform that has not started (the clock went back before it) waits. Transforms of a drawable that
    /// removes its completed ones (the default) are not rewound, so what the clock going back did not undo stays as it was.
    fn advance_size(&mut self, now: f64) {
        if let Some((from, to, start, duration)) = self.size_transform {
            if now < start {
                return;
            }
            if duration <= 0.0 || now >= start + duration {
                self.size = to;
                self.size_transform = None;
            } else {
                let t = ((now - start) / duration) as f32;
                self.size = from + (to - from) * t;
            }
        }
    }

    /// lazer: OsuFlashlight.OnMouseMove: the light moves toward `destination` (a mouse position in window pixels) by
    /// `Interpolation.ValueAt(min(|ElapsedFrameTime|, followDelay), position, destination, 0, followDelay, Easing.Out)`.
    pub fn on_mouse_move(&mut self, elapsed_frame_time: f64, destination: [f32; 2]) {
        let follow_delay = self.settings.follow_delay;
        let elapsed = elapsed_frame_time.abs().min(follow_delay);
        let t = elapsed / follow_delay;
        // Easing.Out is OutQuad
        let k = (t * (2.0 - t)).clamp(0.0, 1.0) as f32;
        self.position = [self.position[0] + (destination[0] - self.position[0]) * k, self.position[1] + (destination[1] - self.position[1]) * k];
    }

    /// A frame with the cursor position but no event list, including an auto cursor.
    pub fn update(&mut self, now: f64, cursor: [f32; 2], combo: i32, in_break: bool, sliders: &[LiveSlider]) {
        self.update_with_passes(now, [(now, cursor)], combo, in_break, sliders);
    }

    /// lazer: FrameStabilityContainer.UpdateSubTree. Each replay pass has its own elapsed
    /// time, even if several happened in a single redraw.
    pub fn update_with_passes(&mut self, now: f64, passes: impl IntoIterator<Item = (f64, [f32; 2])>, combo: i32, in_break: bool, sliders: &[LiveSlider]) {
        let mut previous = self.last_time;
        for (time, cursor) in passes {
            let moved = (self.last_cursor != Some(cursor)).then_some(cursor);
            self.follow(previous.map_or(0.0, |t| time - t), moved);
            previous = Some(time);
        }
        // A replay can stop short of the host clock. The next elapsed time starts at its last pass.
        self.update_state(previous.unwrap_or(now), combo, in_break, sliders);
    }

    /// Live inputs in order, all sharing this frame's elapsed time.
    pub fn update_with_moves(&mut self, now: f64, moves: impl IntoIterator<Item = [f32; 2]>, combo: i32, in_break: bool, sliders: &[LiveSlider]) {
        self.follow(self.last_time.map_or(0.0, |t| now - t), moves);
        self.update_state(now, combo, in_break, sliders);
    }

    // lazer: osu.Framework/Input/InputManager.cs InputManager.Update sends the pending moves,
    // then one extra MouseMoveEvent to OsuFlashlight (IRequireHighFrequencyMousePosition)
    // while the cursor is valid, including frames where it stayed still.
    fn follow(&mut self, elapsed: f64, moves: impl IntoIterator<Item = [f32; 2]>) {
        for m in moves {
            if elapsed != 0.0 {
                self.on_mouse_move(elapsed, m);
            }
            self.last_cursor = Some(m);
        }
        if elapsed != 0.0 && let Some(destination) = self.last_cursor {
            self.on_mouse_move(elapsed, destination);
        }
    }

    fn update_state(&mut self, now: f64, combo: i32, in_break: bool, sliders: &[LiveSlider]) {
        match self.last_time {
            // LoadComplete: `isBreakTime.BindTo(player.IsBreakTime)` (no change event) and `UpdateFlashlightSize(GetSize())`
            None => {
                self.combo = combo;
                self.is_break = in_break;
                let target = self.get_size();
                self.update_size(now, target);
            }
            Some(_) => {
                // Combo.ValueChanged => UpdateFlashlightSize(GetSize())
                if combo != self.combo {
                    self.combo = combo;
                    let target = self.get_size();
                    self.update_size(now, target);
                }
                // isBreakTime.BindValueChanged: `Scheduler.AddDelayed(() => UpdateFlashlightSize(GetSize()), delay)`, a delay of
                // `BREAK_FADE_DURATION` when leaving the break (it exits before the time in the .osu, see `BreakTracker.Breaks_set`)
                if in_break != self.is_break {
                    self.is_break = in_break;
                    self.scheduled.push(now + if in_break { 0.0 } else { BREAK_FADE_DURATION });
                }
                // Drawable.UpdateSubTree applies this frame's transforms before Scheduler.Update runs the tasks that are due, in
                // order of their time. One that was scheduled before the clock went back waits for the clock to reach it again.
                if self.scheduled.iter().any(|&at| at <= now) {
                    self.advance_size(now);
                    let due = self.scheduled.iter().filter(|&&at| at <= now).count();
                    self.scheduled.retain(|&at| at > now);
                    for _ in 0..due {
                        let target = self.get_size();
                        self.update_size(now, target);
                    }
                }
                self.advance_size(now);
            }
        }
        self.last_time = Some(now);

        // OnSliderUpdate for every slider on the playfield
        for s in sliders {
            if s.tracking {
                self.active_slider = Some(s.index);
            }
            let active = self.active_slider.and_then(|a| sliders.iter().find(|x| x.index == a));
            self.dim = if active.is_some_and(|a| now >= a.start_time && a.tracking) { SLIDER_DIM } else { 0.0 };
        }
        // `activeSlider.IsInUse` is false once its drawable went
        if self.active_slider.is_some_and(|a| !sliders.iter().any(|s| s.index == a)) {
            self.active_slider = None;
        }
    }

    /// The shader's block for this frame (`FlashlightDrawNode.ApplyState`): `playfield_scale` is the window pixels of one osu! pixel (the
    /// scale of the playfield's draw info, `flashlightSize = FlashlightSize * drawInfoScale`).
    pub fn shader(&self, playfield_scale: f32) -> UiShader {
        UiShader::Flashlight { position: self.position, radius: self.size * playfield_scale, dim: self.dim, smoothness: SMOOTHNESS }
    }

    /// Gives `node` (made by [`add_node`]) this frame's shader.
    pub fn apply(&self, shaders: &mut QuadShaders, node: NodeId, playfield_scale: f32) {
        shaders.set(node, Some(self.shader(playfield_scale)));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_size_follows_the_combo() {
        let mut f = Flashlight::new(FlashlightSettings::default());
        assert_eq!(f.size(), 125.0);
        f.update(0.0, [10.0, 10.0], 100, false, &[]);
        // 125 -> 101.5625 at 0.1875 relative size per 100 ms
        f.update(50.0, [10.0, 10.0], 100, false, &[]);
        assert!((f.size() - (125.0 - 23.4375 / 2.0)).abs() < 1e-3, "{}", f.size());
        f.update(200.0, [10.0, 10.0], 100, false, &[]);
        assert_eq!(f.size(), 101.5625);
        f.update(300.0, [10.0, 10.0], 200, false, &[]);
        f.update(2000.0, [10.0, 10.0], 200, false, &[]);
        assert_eq!(f.size(), 78.125);
    }

    #[test]
    fn a_fixed_size_ignores_the_combo() {
        let mut f = Flashlight::new(FlashlightSettings { size_multiplier: 1.5, combo_based_size: false, ..FlashlightSettings::default() });
        f.update(0.0, [0.0, 0.0], 300, false, &[]);
        f.update(5000.0, [0.0, 0.0], 300, false, &[]);
        assert_eq!(f.size(), 187.5);
    }

    #[test]
    fn the_light_follows_the_cursor_with_a_delay() {
        let mut f = Flashlight::new(FlashlightSettings::default());
        f.update(0.0, [0.0, 0.0], 0, false, &[]);
        f.update(4.0, [100.0, 0.0], 0, false, &[]);
        // 4 ms of 120: t = 1/30, OutQuad = t * (2 - t)
        let k = (1.0f64 / 30.0) * (2.0 - 1.0 / 30.0);
        // One cursor change and one high-frequency callback, then only the latter.
        let expected = |n: i32| 100.0 * (1.0 - (1.0 - k).powi(n));
        assert!((f64::from(f.position()[0]) - expected(2)).abs() < 1e-3);
        f.update(8.0, [100.0, 0.0], 0, false, &[]);
        assert!((f64::from(f.position()[0]) - expected(3)).abs() < 1e-3);
    }

    #[test]
    fn a_tracked_slider_dims_the_playfield() {
        let mut f = Flashlight::new(FlashlightSettings::default());
        let s = LiveSlider { index: 3, start_time: 1000.0, tracking: true };
        f.update(900.0, [0.0, 0.0], 0, false, &[s]);
        assert_eq!(f.dim(), 0.0);
        f.update(1100.0, [0.0, 0.0], 0, false, &[s]);
        assert_eq!(f.dim(), 0.8);
        f.update(1200.0, [0.0, 0.0], 0, false, &[LiveSlider { tracking: false, ..s }]);
        assert_eq!(f.dim(), 0.0);
    }

    #[test]
    fn seeking_back_preserves_size_and_snaps_to_the_stationary_cursor() {
        let mut f = Flashlight::new(FlashlightSettings::default());
        f.update(10_000.0, [30.0, 40.0], 0, true, &[]);
        f.update(10_100.0, [30.0, 40.0], 0, true, &[]);
        let mid = f.size();
        assert!(mid > 125.0 && mid < 312.5, "still growing: {mid}");
        // the clock went back and out of the break: the transform of the later time waits, nothing rewinds the size, the exit is delayed
        assert_ne!(f.position(), [30.0, 40.0]);
        f.update(500.0, [30.0, 40.0], 0, false, &[]);
        assert_eq!(f.size(), mid);
        assert_eq!(f.position(), [30.0, 40.0]);
        f.update(500.0 + BREAK_FADE_DURATION - 1.0, [30.0, 40.0], 0, false, &[]);
        assert_eq!(f.size(), mid, "the exit task is not due");
        // the exit runs: a new transform replaces the waiting one
        f.update(500.0 + BREAK_FADE_DURATION, [30.0, 40.0], 0, false, &[]);
        f.update(20_000.0, [30.0, 40.0], 0, false, &[]);
        assert_eq!(f.size(), 125.0);
    }

    #[test]
    fn a_task_scheduled_before_a_seek_back_waits_for_the_clock() {
        let mut f = Flashlight::new(FlashlightSettings::default());
        f.update(0.0, [0.0, 0.0], 0, true, &[]);
        f.update(5_000.0, [0.0, 0.0], 0, true, &[]);
        assert_eq!(f.size(), 312.5);
        // leaves the break at 5100: the task is due at 5100 + the fade; the clock goes back to 3000 before that and the break comes back
        f.update(5_100.0, [0.0, 0.0], 0, false, &[]);
        f.update(3_000.0, [0.0, 0.0], 0, true, &[]);
        assert_eq!(f.size(), 312.5);
        // the old task is still queued: it fires when the clock passes it, and `GetSize` then says what the break state is now
        f.update(5_100.0 + BREAK_FADE_DURATION, [0.0, 0.0], 0, true, &[]);
        f.update(30_000.0, [0.0, 0.0], 0, true, &[]);
        assert_eq!(f.size(), 312.5);
    }

    #[test]
    fn each_mouse_event_moves_the_light_with_the_frames_elapsed_time() {
        let mut a = Flashlight::new(FlashlightSettings::default());
        let mut b = Flashlight::new(FlashlightSettings::default());
        a.update_with_moves(0.0, [], 0, false, &[]);
        b.update_with_moves(0.0, [], 0, false, &[]);
        a.update_with_moves(8.0, [[100.0, 0.0], [100.0, 50.0]], 0, false, &[]);
        b.on_mouse_move(8.0, [100.0, 0.0]);
        b.on_mouse_move(8.0, [100.0, 50.0]);
        // plus the one high-frequency callback at the frame's last position
        b.on_mouse_move(8.0, [100.0, 50.0]);
        assert_eq!(a.position(), b.position());
        // a second event of the frame moves it further than one event does (one move + high-frequency)
        let mut c = Flashlight::new(FlashlightSettings::default());
        c.update_with_moves(0.0, [], 0, false, &[]);
        c.update_with_moves(8.0, [[100.0, 0.0]], 0, false, &[]);
        assert!(a.position()[0] > c.position()[0]);
        // the elapsed time is capped at the follow delay and its sign is ignored
        let mut d = Flashlight::new(FlashlightSettings::default());
        d.on_mouse_move(-1000.0, [100.0, 0.0]);
        assert_eq!(d.position(), [100.0, 0.0]);
    }

    #[test]
    fn a_stationary_frame_still_damps_toward_the_last_position() {
        let mut f = Flashlight::new(FlashlightSettings::default());
        // no move seen yet: the high-frequency callback does not exist
        f.update_with_moves(0.0, [], 0, false, &[]);
        f.update_with_moves(8.0, [], 0, false, &[]);
        assert_eq!(f.position(), [0.0, 0.0]);
        // a frame at the same time has no elapsed time: the move is recorded, nothing moves yet
        f.update_with_moves(8.0, [[100.0, 50.0]], 0, false, &[]);
        assert_eq!(f.position(), [0.0, 0.0]);
        // a frame with no moves still gets the one high-frequency move (8 ms of 120: t = 1/15, OutQuad)
        f.update_with_moves(16.0, [], 0, false, &[]);
        let k = (1.0f64 / 15.0) * (2.0 - 1.0 / 15.0);
        assert!((f64::from(f.position()[0]) - 100.0 * k).abs() < 1e-3, "{:?}", f.position());
        let p = f.position();
        f.update_with_moves(24.0, [], 0, false, &[]);
        assert!(f.position()[0] > p[0] && f.position()[1] > p[1], "{p:?} -> {:?}", f.position());
    }

    #[test]
    fn the_size_animation_takes_its_duration_from_the_size_of_the_last_update() {
        // 125 -> 101.5625 is 0.1875 of the default size at 1.875 per second: 100 ms
        let mut f = Flashlight::new(FlashlightSettings::default());
        f.update(0.0, [0.0, 0.0], 0, false, &[]);
        f.update(1000.0, [0.0, 0.0], 100, false, &[]);
        f.update(1099.0, [0.0, 0.0], 100, false, &[]);
        assert!(f.size() > 101.5625, "{}", f.size());
        f.update(1100.0, [0.0, 0.0], 100, false, &[]);
        assert_eq!(f.size(), 101.5625);
    }

    #[test]
    fn a_break_grows_the_light_and_leaving_it_waits() {
        let mut f = Flashlight::new(FlashlightSettings::default());
        f.update(0.0, [0.0, 0.0], 0, true, &[]);
        f.update(10_000.0, [0.0, 0.0], 0, true, &[]);
        assert_eq!(f.size(), 312.5);
        f.update(10_100.0, [0.0, 0.0], 0, false, &[]);
        f.update(10_200.0, [0.0, 0.0], 0, false, &[]);
        assert_eq!(f.size(), 312.5, "still waiting");
        f.update(10_500.0, [0.0, 0.0], 0, false, &[]);
        f.update(20_000.0, [0.0, 0.0], 0, false, &[]);
        assert_eq!(f.size(), 125.0);
    }

    #[test]
    fn leaving_a_short_break_shrinks_from_the_size_at_the_scheduled_time() {
        // Probe: a 700 ms valid break at 1000 (actual map end 1700), combo 200, 25 ms steps, false exit at 1375. The delay of
        // BREAK_FADE_DURATION runs the shrink at 1700; lazer's UpdateTransforms has grown the light to 242.1875 by then, so the
        // 242.1875 -> 78.125 shrink lasts 700 ms. Reading the size from the previous step (236.328125) gave 675 ms and 78.125 at 2375.
        let mut f = Flashlight::new(FlashlightSettings::default());
        let mut t = 0.0;
        while t <= 2375.0 {
            let in_break = (1000.0..1375.0).contains(&t);
            f.update(t, [0.0, 0.0], 200, in_break, &[]);
            if t == 1700.0 {
                assert_eq!(f.size(), 242.1875);
            }
            t += 25.0;
        }
        assert_eq!(f.size(), 83.984375);
    }
}
