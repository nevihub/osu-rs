//! lazer: `OsuSetting.Scaling` (`ScalingMode`), `ScalingSizeX/Y`, `ScalingPositionX/Y`, `ScalingBackgroundDim` as `ScalingContainer`
//! applies them: a container whose target mode equals the setting moves and resizes its content to a rectangle of the screen over 500 ms
//! OutQuart (`updateSize`), and the settings' sliders show a white preview box for 1.5 s in `Gameplay` mode (`LayoutSettings.showPreview`).
//!
//! The values are the settings'; the host sets them (`set`, `set_animated`) and asks for the rectangles (`ui_rect`, `play_rect`) in window
//! pixels when it builds a frame. No rectangle (None) means the whole window.
//!
//! Which container takes which mode (lazer: `OsuGame` builds `ScalingContainer(Everything)` around the game, `ScalingContainer(ExcludeOverlays)`
//! around the screen stack, `Player.createGameplayComponents` a `ScalingContainer(Gameplay)` around the ruleset):
//! - `Everything`: the whole frame.
//! - `ExcludeOverlays`: the screens. The host draws the overlays (toolbar, settings, volume) in a scene of their own over the whole window
//!   (`osu_render::Scene::over`).
//! - `Gameplay`: the playfield and the cursor (not the HUD, which lies in `createOverlayComponents`).
use std::sync::Mutex;
use std::sync::atomic::{AtomicU8, Ordering};
use std::time::Instant;

use osu_ui::Easing;

/// `ScalingContainer.TRANSITION_DURATION`
const DURATION_MS: f64 = 500.0;
/// `ScalingContainer.corner_radius`: the corners of a scaled container
pub const CORNER_RADIUS: f32 = 10.0;
/// `LayoutSettings.showPreview`: `preview.FadeOutFromOne(1500)`
pub const PREVIEW_MS: f64 = 1500.0;

/// lazer: osu.Game/Configuration/ScalingMode.cs
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum ScalingMode {
    #[default]
    Off,
    Everything,
    ExcludeOverlays,
    Gameplay,
}

impl ScalingMode {
    pub fn from_index(i: usize) -> Self {
        match i {
            1 => Self::Everything,
            2 => Self::ExcludeOverlays,
            3 => Self::Gameplay,
            _ => Self::Off,
        }
    }

    pub fn index(self) -> usize {
        self as usize
    }
}

/// The five scaling settings.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Config {
    pub mode: ScalingMode,
    /// `ScalingSizeX`, `ScalingSizeY` (0.2 to 1, default 0.8)
    pub size: [f32; 2],
    /// `ScalingPositionX`, `ScalingPositionY` (0 to 1, default 0.5)
    pub pos: [f32; 2],
    /// `ScalingBackgroundDim` (0.5 to 1, default 0.9)
    pub dim: f32,
}

impl Default for Config {
    fn default() -> Self {
        Self { mode: ScalingMode::Off, size: [0.8, 0.8], pos: [0.5, 0.5], dim: 0.9 }
    }
}

impl Config {
    /// The values as `OsuConfigManager`'s bindables hold them: clamped to their range and rounded to their `Precision` of 0.01
    /// (PROVEN: the oracle with `--scaling-rect 0.2,0.1,0.6,0.7`, position y 0.1 / 0.3 = 0.3333, puts the rectangle at y = 71.28 = 0.33 * 0.3 * 720).
    // lazer: osu.Game/Configuration/OsuConfigManager.cs (ScalingSizeX/Y, ScalingPositionX/Y, ScalingBackgroundDim), osu.Framework BindableNumber.Precision
    pub fn clamped(mut self) -> Self {
        let precise = |v: f32, min: f32, max: f32| ((v.clamp(min, max) as f64 / 0.01).round() * 0.01) as f32;
        for v in &mut self.size {
            *v = precise(*v, 0.2, 1.0);
        }
        for v in &mut self.pos {
            *v = precise(*v, 0.0, 1.0);
        }
        self.dim = precise(self.dim, 0.5, 1.0);
        self
    }

    /// `ScalingContainer.updateSize`'s `targetRect` for a container of `target`: the user's rectangle (position times the free space, then
    /// size) in screen fractions when the setting equals the container's mode, the whole screen otherwise. `None` target: always the user's.
    // lazer: osu.Game/Graphics/Containers/ScalingContainer.cs ScalingContainer.updateSize
    pub fn target_rect(&self, target: Option<ScalingMode>) -> [f32; 4] {
        if target.is_none() || target == Some(self.mode) {
            let pos = [self.pos[0] * (1.0 - self.size[0]), self.pos[1] * (1.0 - self.size[1])];
            [pos[0], pos[1], self.size[0], self.size[1]]
        } else {
            [0.0, 0.0, 1.0, 1.0]
        }
    }

    /// `ScalingContainer.requiresBackgroundVisible`
    pub fn requires_background(&self) -> bool {
        matches!(self.mode, ScalingMode::Everything | ScalingMode::ExcludeOverlays) && (self.size[0] != 1.0 || self.size[1] != 1.0) && self.dim < 1.0
    }
}

#[derive(Clone, Copy)]
struct Anim {
    from: [f32; 4],
    to: [f32; 4],
    start: Option<Instant>,
    /// the corner radius when the move began (`CornerRadius` is transformed from where it is)
    radius_from: f32,
}

impl Anim {
    const fn new() -> Self {
        Anim { from: [0.0, 0.0, 1.0, 1.0], to: [0.0, 0.0, 1.0, 1.0], start: None, radius_from: 0.0 }
    }

    fn shown(&self) -> [f32; 4] {
        match self.start {
            Some(t) => {
                let p = Easing::OutQuart.apply((t.elapsed().as_secs_f64() * 1000.0 / DURATION_MS).min(1.0)) as f32;
                let mut r = self.to;
                for (k, v) in r.iter_mut().enumerate() {
                    *v = self.from[k] + (self.to[k] - self.from[k]) * p;
                }
                r
            }
            None => self.to,
        }
    }

    /// `sizableContainer.CornerRadius`: 10 while the rectangle is not the whole screen (`requiresMasking`), moved there with OutQuart, and back
    /// to 0 with no easing when the rectangle returns to the whole screen.
    // lazer: ScalingContainer.updateSize (`TransformTo(nameof(CornerRadius), requiresMasking ? corner_radius : 0, ..., requiresMasking ? OutQuart : None)`)
    fn radius(&self) -> f32 {
        let target = if is_full(self.to) { 0.0 } else { CORNER_RADIUS };
        match self.start {
            Some(t) => {
                let x = (t.elapsed().as_secs_f64() * 1000.0 / DURATION_MS).min(1.0);
                let p = if target > 0.0 { Easing::OutQuart.apply(x) } else { x } as f32;
                self.radius_from + (target - self.radius_from) * p
            }
            None => target,
        }
    }

    fn go(&mut self, to: [f32; 4], animated: bool) {
        if to == self.to && (animated || self.start.is_none()) {
            return;
        }
        self.radius_from = if animated { self.radius() } else { 0.0 };
        self.from = if animated { self.shown() } else { to };
        self.to = to;
        self.start = animated.then(Instant::now);
    }
}

struct State {
    config: Config,
    /// the `Everything` / `ExcludeOverlays` container (the frame)
    ui: Anim,
    /// the `Gameplay` container (the playfield)
    play: Anim,
    /// when the preview box was last asked for
    preview: Option<Instant>,
    bg: BgFade,
}

/// The background stack of the top `ScalingContainer`: shown while `requires_background`, faded in and out over 500 ms.
#[derive(Clone, Copy)]
struct BgFade {
    on: bool,
    /// when `on` last changed, and the stack's alpha then
    since: Option<(Instant, f32)>,
    /// when the `ScalingBackgroundScreen` was first made (it fades in from zero over 4 s, once)
    born: Option<Instant>,
}

static STATE: Mutex<State> = Mutex::new(State {
    config: Config { mode: ScalingMode::Off, size: [0.8, 0.8], pos: [0.5, 0.5], dim: 0.9 },
    ui: Anim::new(),
    play: Anim::new(),
    preview: None,
    bg: BgFade { on: false, since: None, born: None },
});

/// The setting's mode as a number, so that asking for it takes no lock (the window asks several times a frame).
static MODE: AtomicU8 = AtomicU8::new(0);

fn store_mode(m: ScalingMode) {
    MODE.store(m as u8, Ordering::Relaxed);
}

/// The mode now (`config().mode` without the lock).
pub fn mode() -> ScalingMode {
    match MODE.load(Ordering::Relaxed) {
        1 => ScalingMode::Everything,
        2 => ScalingMode::ExcludeOverlays,
        3 => ScalingMode::Gameplay,
        _ => ScalingMode::Off,
    }
}

/// One frame's rectangles and mode, read under a single lock (`ui_rect`, `play_rect`, `ui_corner_radius` and `config().mode` together).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FrameRects {
    pub mode: ScalingMode,
    pub ui: Option<[f32; 4]>,
    pub play: Option<[f32; 4]>,
    pub corner_radius: f32,
}

pub fn frame_rects(window: [f32; 2]) -> FrameRects {
    let s = lock();
    let (ui, play) = (s.ui.shown(), s.play.shown());
    FrameRects {
        mode: s.config.mode,
        ui: (!is_full(ui)).then(|| px(ui, window)),
        play: (!is_full(play)).then(|| [play[0] * window[0], play[1] * window[1], (play[2] * window[0]).max(1.0), (play[3] * window[1]).max(1.0)]),
        corner_radius: s.ui.radius(),
    }
}

fn lock() -> std::sync::MutexGuard<'static, State> {
    STATE.lock().unwrap_or_else(|e| e.into_inner())
}

fn retarget(s: &mut State, animated: bool) {
    let c = s.config;
    // the two containers that scale the frame use the same rectangle while their mode is the setting
    let ui = match c.mode {
        ScalingMode::Everything | ScalingMode::ExcludeOverlays => c.target_rect(Some(c.mode)),
        _ => [0.0, 0.0, 1.0, 1.0],
    };
    s.ui.go(ui, animated);
    s.play.go(c.target_rect(Some(ScalingMode::Gameplay)), animated);
}

/// The settings' values, taken at once (start up, tests).
pub fn set(c: Config) {
    let mut s = lock();
    s.config = c.clamped();
    store_mode(s.config.mode);
    retarget(&mut s, false);
}

/// The player changes a setting: the rectangles move to the new target over 500 ms OutQuart, from where they are now.
// lazer: ScalingContainer.updateSize (MoveTo, ResizeTo: 500, OutQuart)
pub fn set_animated(c: Config) {
    let mut s = lock();
    let c = c.clamped();
    let changed = c != s.config;
    s.config = c;
    store_mode(c.mode);
    if changed {
        retarget(&mut s, true);
    }
}

pub fn config() -> Config {
    lock().config
}

/// The preview box is asked for (a position or size slider moved in `Gameplay` mode).
// lazer: osu.Game/Overlays/Settings/Sections/Graphics/LayoutSettings.cs LayoutSettings.bindPreviewEvent, showPreview
pub fn show_preview() {
    let mut s = lock();
    if s.config.mode == ScalingMode::Gameplay {
        s.preview = Some(Instant::now());
    }
}

fn px(r: [f32; 4], window: [f32; 2]) -> [f32; 4] {
    // not rounded to whole pixels: lazer lays the sizable container out at its float rectangle (the renderer takes the fraction)
    [r[0] * window[0], r[1] * window[1], (r[2] * window[0]).max(1.0), (r[3] * window[1]).max(1.0)]
}

fn is_full(r: [f32; 4]) -> bool {
    r == [0.0, 0.0, 1.0, 1.0]
}

/// The rectangle of the frame in window pixels, or `None` while it fills the window (`Everything`, `ExcludeOverlays`).
pub fn ui_rect(window: [f32; 2]) -> Option<[f32; 4]> {
    let r = lock().ui.shown();
    (!is_full(r)).then(|| px(r, window))
}

/// The corner radius of the frame's rectangle now (`ui_rect`): lazer's masking while the rectangle is not the whole screen, 0 otherwise.
pub fn ui_corner_radius() -> f32 {
    lock().ui.radius()
}

/// The rectangle of the playfield in window pixels, or `None` while it fills the window (`Gameplay`).
pub fn play_rect(window: [f32; 2]) -> Option<[f32; 4]> {
    let r = lock().play.shown();
    // not rounded to whole pixels: the playfield's layout and mask take any rectangle (lazer: the container's float rectangle)
    (!is_full(r)).then(|| [r[0] * window[0], r[1] * window[1], (r[2] * window[0]).max(1.0), (r[3] * window[1]).max(1.0)])
}

/// The outside of the frame's rectangle: `ScalingContainer`'s background stack, the default menu background (`BackgroundScreenDefault`, drawn
/// by the host: `Textures/Menu/menu-background-N`) with `Colour = Gray(1 - dim)` (it starts as `Color4.Black` and `FadeColour`s over 500 ms
/// OutQuint), the stack faded in or out over 500 ms (`FadeIn`, `FadeOut`) and the screen inside it `FadeInFromZero(4000, OutQuint)` once.
/// `Some((grey, alpha))` while it shows: the picture is drawn with the colour `grey` and the opacity `alpha`.
// lazer: osu.Game/Graphics/Containers/ScalingContainer.cs ScalingContainer.updateSize, ScalingBackgroundScreen.OnEntering
pub fn backdrop() -> Option<(f32, f32)> {
    let mut s = lock();
    let want = s.config.requires_background();
    let dim = s.config.dim;
    let now = Instant::now();
    let stack = |bg: &BgFade| -> f32 {
        let Some((t, from)) = bg.since else { return if bg.on { 1.0 } else { 0.0 } };
        let p = ((now - t).as_secs_f64() * 1000.0 / DURATION_MS).min(1.0) as f32;
        if bg.on {
            from + (1.0 - from) * p
        } else {
            from * (1.0 - p)
        }
    };
    if want != s.bg.on {
        let from = stack(&s.bg);
        s.bg.on = want;
        s.bg.since = Some((now, from));
        if want && s.bg.born.is_none() {
            s.bg.born = Some(now);
        }
    }
    let alpha = stack(&s.bg);
    if alpha <= 0.0 {
        return None;
    }
    let born = s.bg.born.unwrap_or(now);
    let screen = Easing::OutQuint.apply(((now - born).as_secs_f64() * 1000.0 / 4000.0).min(1.0)) as f32;
    let since_on = s.bg.since.map_or(1.0, |(t, _)| ((now - t).as_secs_f64() * 1000.0 / DURATION_MS).min(1.0));
    let grey = (1.0 - dim) * if s.bg.on { Easing::OutQuint.apply(since_on) as f32 } else { 1.0 };
    Some((grey, alpha * screen))
}

/// The preview box: its rectangle (the user's, a `ScalingContainer` with no target mode) in window pixels and its alpha (a white `Box` of
/// alpha 0.5 inside `FadeOutFromOne(1500)`), while it shows.
pub fn preview(window: [f32; 2]) -> Option<([f32; 4], f32)> {
    let mut s = lock();
    let t = s.preview?;
    let ms = t.elapsed().as_secs_f64() * 1000.0;
    if ms >= PREVIEW_MS {
        s.preview = None;
        return None;
    }
    let r = s.config.target_rect(None);
    Some((px(r, window), 0.5 * (1.0 - (ms / PREVIEW_MS) as f32)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rectangles_follow_updatesize() {
        let c = Config { mode: ScalingMode::Gameplay, size: [0.5, 0.8], pos: [0.0, 1.0], dim: 0.9 };
        // position 0 puts the box on the left edge, position 1 on the bottom edge (pos times the free space)
        assert_eq!(c.target_rect(Some(ScalingMode::Gameplay)), [0.0, 1.0 - 0.8f32, 0.5, 0.8]);
        assert_eq!(c.target_rect(Some(ScalingMode::Everything)), [0.0, 0.0, 1.0, 1.0]);
        assert_eq!(c.target_rect(None), [0.0, 1.0 - 0.8f32, 0.5, 0.8]);
        assert!(!c.requires_background());
        let e = Config { mode: ScalingMode::Everything, ..c };
        assert!(e.requires_background());
        assert!(!Config { size: [1.0, 1.0], ..e }.requires_background());
        assert!(!Config { dim: 1.0, ..e }.requires_background());
    }

    #[test]
    fn modes_pick_their_container_animate_and_preview() {
        let g = Config { mode: ScalingMode::Gameplay, size: [0.5, 0.5], pos: [0.5, 0.5], dim: 0.9 };
        set(g);
        assert_eq!(ui_rect([1000.0, 800.0]), None);
        assert_eq!(play_rect([1000.0, 800.0]), Some([250.0, 200.0, 500.0, 400.0]));
        set(Config { mode: ScalingMode::Everything, ..g });
        assert_eq!(play_rect([1000.0, 800.0]), None);
        assert_eq!(ui_rect([1000.0, 800.0]), Some([250.0, 200.0, 500.0, 400.0]));
        // a live change starts where the rectangle is and takes 500 ms
        set_animated(Config { mode: ScalingMode::Off, ..g });
        let r = ui_rect([1000.0, 800.0]).expect("still moving");
        assert!(r[2] >= 500.0 && r[2] < 1000.0 || r[2] == 500.0, "starts from the old rectangle: {r:?}");
        set(Config::default());
        assert_eq!(ui_rect([1000.0, 800.0]), None);
        assert_eq!(play_rect([1000.0, 800.0]), None);
        // the preview shows only in Gameplay mode (the state is process-wide, so this stays in one test)
        show_preview();
        assert_eq!(preview([100.0, 100.0]), None);
        set(Config { mode: ScalingMode::Gameplay, ..Config::default() });
        show_preview();
        let (r, a) = preview([100.0, 100.0]).expect("shown");
        assert!(r.iter().zip([10.0, 10.0, 80.0, 80.0]).all(|(a, b)| (a - b).abs() < 1e-4), "{r:?}");
        assert!(a > 0.45 && a <= 0.5, "{a}");
        set(Config::default());
    }
}
