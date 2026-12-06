//! The Flashlight mod's state: where the light is, how big, how dim. Drawn by `osu_render::Scene::flashlight` (lazer's
//! `sh_CircularFlashlight.fs`).
//!
//! lazer: osu.Game/Rulesets/Mods/ModFlashlight.cs (`ModFlashlight<T>.Flashlight`: `GetSize`, `GetComboScaleFor`, `BreakTimeScale`,
//! the draw node), osu.Game.Rulesets.Osu/Mods/OsuModFlashlight.cs (`OsuFlashlight`: follow delay, size animation, slider dim, smoothness).
//!
//! // shortcut: lazer moves the light in `OnMouseMove` with `Clock.ElapsedFrameTime` of the gameplay clock, once per mouse event; here it
//! moves once per frame in which the cursor moved, with the gameplay time since the last frame. The same for any frame rate that has
//! one mouse event per frame (a replay's interpolated cursor); a real mouse that reports faster than the frame rate would move the light
//! faster in lazer. Upgrade when the host feeds every mouse event.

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
/// lazer: BreakOverlay.BREAK_FADE_DURATION (`BreakPeriod.MIN_BREAK_DURATION / 2`)
const BREAK_FADE_DURATION: f64 = 650.0 / 2.0;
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

/// `Player.IsBreakTime` at gameplay time `t`, what `ModFlashlight.Flashlight.isBreakTime` is bound to.
/// `breaks`: the beatmap's `(StartTime, EndTime)` pairs; `gameplay_start`: `DrawableOsuRuleset.GameplayStartTime`; `completed_at`: when
/// `ScoreProcessor.HasCompleted` turns true.
///
/// lazer: osu.Game/Screens/Play/BreakTracker.cs (`Breaks` set, `updateBreakTime`), osu.Game/Beatmaps/Timing/BreakPeriod.cs `HasEffect`,
/// osu.Game/Utils/PeriodTracker.cs `IsInAny`, osu.Game.Rulesets.Osu/UI/DrawableOsuRuleset.cs `GameplayStartTime`
pub fn is_break_time(t: f64, breaks: impl IntoIterator<Item = (f64, f64)>, gameplay_start: f64, completed_at: f64) -> bool {
    // BreakPeriod.MIN_BREAK_DURATION; BreakOverlay.BREAK_FADE_DURATION
    for (start, end) in breaks {
        // `b.HasEffect` (a break of 650 ms or more) -> `Period(b.StartTime, b.EndTime - BREAK_FADE_DURATION)`, both ends inside
        if end - start >= 650.0 && t >= start && t <= end - BREAK_FADE_DURATION {
            return true;
        }
    }
    t < gameplay_start || t >= completed_at
}

/// `DrawableOsuRuleset.GameplayStartTime`: the first object's start minus `Math.Max(2000, TimePreempt)` (0 without objects).
pub fn gameplay_start_time(first: Option<(f64, f64)>) -> f64 {
    first.map_or(0.0, |(start, preempt)| start - preempt.max(2000.0))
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
    break_time: bool,
    /// the break state that `GetSize` sees: leaving a break takes effect `BREAK_FADE_DURATION` later
    pending_break_exit: Option<f64>,
    active_slider: Option<usize>,
    last_cursor: Option<[f32; 2]>,
    last_time: Option<f64>,
}

impl Flashlight {
    pub fn new(settings: FlashlightSettings) -> Flashlight {
        let mut f = Flashlight { settings, position: [0.0, 0.0], size: 0.0, size_transform: None, dim: 0.0, combo: 0, break_time: false, pending_break_exit: None, active_slider: None, last_cursor: None, last_time: None };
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
        if self.break_time {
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

    /// lazer: OsuFlashlight.UpdateFlashlightSize: the size moves to `size` linearly at a fixed speed.
    fn update_size(&mut self, now: f64, size: f32) {
        let relative_delta = f64::from((self.size - size).abs()) / f64::from(DEFAULT_SIZE);
        let duration = relative_delta / SCALE_ANIMATION_SPEED;
        self.size_transform = Some((self.size, size, now, duration));
        self.advance_size(now);
    }

    fn advance_size(&mut self, now: f64) {
        if let Some((from, to, start, duration)) = self.size_transform {
            if duration <= 0.0 || now >= start + duration {
                self.size = to;
                self.size_transform = None;
            } else {
                let t = ((now - start) / duration) as f32;
                self.size = from + (to - from) * t;
            }
        }
    }

    /// One frame. `now`: the gameplay time (ms); `cursor`: the cursor on the screen (window pixels); `combo`: the score's combo;
    /// `in_break`: `Player.IsBreakTime`; `sliders`: the sliders on the playfield, later objects first (the order they update in).
    pub fn update(&mut self, now: f64, cursor: [f32; 2], combo: i32, in_break: bool, sliders: &[LiveSlider]) {
        self.update_with_events(now, cursor, combo, in_break, sliders, 1);
    }

    /// `update` for a frame that had `mouse_events` mouse events (each moves the light once, see the module docs).
    pub fn update_with_events(&mut self, now: f64, cursor: [f32; 2], combo: i32, in_break: bool, sliders: &[LiveSlider], mouse_events: u32) {
        // The clock went back (a seek): lazer's transforms and scheduled size updates belong to the time they were made at, so a running
        // animation or a waiting break exit is settled where the clock now is.
        // shortcut: lazer rewinds the transform sequence with the clock; here the light snaps to the size of the new moment.
        let jumped_back = self.last_time.is_some_and(|t| now < t);
        if jumped_back {
            self.size_transform = None;
            self.pending_break_exit = None;
            self.break_time = in_break;
        }
        // Combo.ValueChanged => UpdateFlashlightSize(GetSize())
        let mut size_changed = false;
        if combo != self.combo {
            self.combo = combo;
            size_changed = true;
        }
        // isBreakTime.BindValueChanged: entering a break resizes at once, leaving it `BREAK_FADE_DURATION` later
        if in_break {
            self.pending_break_exit = None;
            if !self.break_time {
                self.break_time = true;
                size_changed = true;
            }
        } else if self.break_time {
            let at = *self.pending_break_exit.get_or_insert(now + BREAK_FADE_DURATION);
            if now >= at {
                self.break_time = false;
                self.pending_break_exit = None;
                size_changed = true;
            }
        }
        if jumped_back {
            self.size = self.get_size();
            self.size_transform = None;
        } else if size_changed {
            let target = self.get_size();
            self.update_size(now, target);
        } else {
            self.advance_size(now);
        }

        // OnMouseMove: `Interpolation.ValueAt(min(|ElapsedFrameTime|, followDelay), position, destination, 0, followDelay, Easing.Out)`
        if self.last_cursor != Some(cursor) {
            let elapsed = self.last_time.map_or(0.0, |t| (now - t).abs()).min(self.settings.follow_delay);
            let t = elapsed / self.settings.follow_delay;
            // Easing.Out is OutQuad
            let k = (t * (2.0 - t)).clamp(0.0, 1.0) as f32;
            if elapsed != 0.0 {
                for _ in 0..mouse_events.max(1) {
                    self.position = [self.position[0] + (cursor[0] - self.position[0]) * k, self.position[1] + (cursor[1] - self.position[1]) * k];
                }
            }
            self.last_cursor = Some(cursor);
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
        assert!((f64::from(f.position()[0]) - 100.0 * k).abs() < 1e-3, "{:?}", f.position());
        // a stopped cursor leaves the light where it is
        let p = f.position();
        f.update(8.0, [100.0, 0.0], 0, false, &[]);
        assert_eq!(f.position(), p);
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
    fn a_seek_back_settles_the_light_where_it_is() {
        let mut f = Flashlight::new(FlashlightSettings::default());
        f.update(10_000.0, [30.0, 40.0], 0, true, &[]);
        f.update(10_100.0, [30.0, 40.0], 0, true, &[]);
        assert!(f.size() > 125.0 && f.size() < 312.5, "still growing: {}", f.size());
        // the clock went back and out of the break: the size is the one of that moment, the position stays
        let p = f.position();
        f.update(500.0, [30.0, 40.0], 0, false, &[]);
        assert_eq!(f.size(), 125.0);
        assert_eq!(f.position(), p);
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
}
