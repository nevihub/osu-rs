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
//! - `ExcludeOverlays`: the screens. // shortcut: osu-app composes the screens and the overlays (toolbar, settings, volume) in one `Scene`,
//!   and a viewport covers a whole scene, so the overlays scale with the screens as in `Everything`; upgrade with a per-batch viewport in osu-render.
//! - `Gameplay`: the playfield and the cursor (not the HUD, which lies in `createOverlayComponents`).
use std::sync::Mutex;
use std::time::Instant;

use osu_ui::Easing;

/// `ScalingContainer.TRANSITION_DURATION`
const DURATION_MS: f64 = 500.0;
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
    pub fn clamped(mut self) -> Self {
        for v in &mut self.size {
            *v = v.clamp(0.2, 1.0);
        }
        for v in &mut self.pos {
            *v = v.clamp(0.0, 1.0);
        }
        self.dim = self.dim.clamp(0.5, 1.0);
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
}

impl Anim {
    const fn new() -> Self {
        Anim { from: [0.0, 0.0, 1.0, 1.0], to: [0.0, 0.0, 1.0, 1.0], start: None }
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

    fn go(&mut self, to: [f32; 4], animated: bool) {
        if to == self.to && (animated || self.start.is_none()) {
            return;
        }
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
}

static STATE: Mutex<State> = Mutex::new(State { config: Config { mode: ScalingMode::Off, size: [0.8, 0.8], pos: [0.5, 0.5], dim: 0.9 }, ui: Anim::new(), play: Anim::new(), preview: None });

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
    retarget(&mut s, false);
}

/// The player changes a setting: the rectangles move to the new target over 500 ms OutQuart, from where they are now.
// lazer: ScalingContainer.updateSize (MoveTo, ResizeTo: 500, OutQuart)
pub fn set_animated(c: Config) {
    let mut s = lock();
    let c = c.clamped();
    let changed = c != s.config;
    s.config = c;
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
    [(r[0] * window[0]).round(), (r[1] * window[1]).round(), (r[2] * window[0]).round().max(1.0), (r[3] * window[1]).round().max(1.0)]
}

fn is_full(r: [f32; 4]) -> bool {
    r == [0.0, 0.0, 1.0, 1.0]
}

/// The rectangle of the frame in window pixels, or `None` while it fills the window (`Everything`, `ExcludeOverlays`).
pub fn ui_rect(window: [f32; 2]) -> Option<[f32; 4]> {
    let r = lock().ui.shown();
    (!is_full(r)).then(|| px(r, window))
}

/// The rectangle of the playfield in window pixels, or `None` while it fills the window (`Gameplay`).
pub fn play_rect(window: [f32; 2]) -> Option<[f32; 4]> {
    let r = lock().play.shown();
    (!is_full(r)).then(|| px(r, window))
}

/// The outside of the frame's rectangle: `ScalingContainer`'s background stack is the default menu background in `Colour = Gray(1 - dim)`
/// (`Color4.Black` with `FadeColour(OsuColour.Gray(1.0f - dim))`), faded in over 500 ms. Premultiplied rgba, or `None` while no background shows.
// shortcut: lazer draws `BackgroundScreenDefault` (a picture or triangles) there, osu-rs a flat colour of what that picture averages to
// (the default triangles background is near black, so the colour is dark): upgrade by drawing the menu background outside the rectangle.
pub fn backdrop() -> Option<[f32; 4]> {
    let s = lock();
    let c = s.config;
    if !c.requires_background() {
        return None;
    }
    // the fade from the screen's own: the rectangle has left the full window
    let g = (1.0 - c.dim) * 0.1;
    Some([g, g, g, 1.0])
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
        assert_eq!(r, [10.0, 10.0, 80.0, 80.0]);
        assert!(a > 0.45 && a <= 0.5, "{a}");
        set(Config::default());
    }
}
