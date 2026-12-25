//! The picture behind the screens: its dim, blur and cross-fade.
//!
//! Not in the oracle's dump (the picture is `BackgroundScreenBeatmap`, a screen of `OsuGame`'s background stack), so the numbers are read
//! in the source (STRONG); the blur itself (the `BufferedContainer` the `Background` puts the picture in, and its two `sh_Blur` passes)
//! is `osu-render`'s buffered container, checked against the framework (`crates/osu-render/tests/it/buffered.rs`, a CPU transcription of
//! the shader), and the `Background`'s own part (the frame buffer's scale and the sigma in it) is `calculate_blur_downscale` and
//! `frame_buffer_blur` below, with the numbers of lazer's source in the tests.
//!
//! lazer: osu.Game/Screens/Select/SongSelect.cs SongSelect.updateBackgroundDim (`IgnoreUserSettings = true`,
//! `DimWhenUserSettingsIgnored = 0.1`, `BlurAmount = 20` when `SongSelectBackgroundBlur` is on; lazer's default is off,
//! osu-rs's own default is on (its settings' choice, pinned against the oracle in `settings_oracle_a`)
//! lazer: osu.Game/Screens/Play/PlayerLoader.cs `BACKGROUND_BLUR = 15`, osu.Game/Screens/Ranking/ResultsScreen.cs `BACKGROUND_BLUR = 10`
//! lazer: osu.Game/Graphics/Containers/UserDimContainer.cs UserDimContainer (`DimContainer` colour = `Colour4.Gray(1 - dim)`)
//! lazer: osu.Game/Screens/Backgrounds/BackgroundScreenBeatmap.cs DimmableBackground.UpdateVisuals (`BlurTo(blurTarget, 800 ms,
//! Easing.OutQuint)`), switchBackground (the new picture fades in over 500 ms)
//! lazer: osu.Game/Graphics/Backgrounds/Background.cs Background.BlurTo, calculateBlurDownscale
//!
//! PROVEN: the picture drawn here equals the oracle's own `Background` (`ui-tree background`, `BlurTo` 0, 10, 15, 20) to 1/255 on a 1920 x 1080
//! window (`osu-app` test `the_background_matches_lazers_blurred_background`, goldens in `reference/golden/ui/background-blur`).
//!
//! PROVEN at two sizes: the sigma is in pixels of the frame buffer as lazer's `BlurSigma` is (`BufferedContainer.DrawNode` takes
//! `Source.BlurSigma` as it is; the frame buffer is the screen-space rectangle times `FrameBufferScale`), so a window that is not 768
//! units high blurs by the same number of pixels, as lazer does. The same test also matches the oracle at 1366 x 768 (goldens
//! `background-blur-768`, and `background-blur-big/{768,1080}` with a 2560 x 1440 picture: mean <= 0.18/255, largest 4).

/// lazer: SongSelect.updateBackgroundDim: `DimWhenUserSettingsIgnored`
pub const DIM: f32 = 0.1;
/// lazer: `BlurAmount.Value` (sigma in game units, at the 1366 x 768 target)
pub const BLUR_AMOUNT: f32 = 20.0;
/// lazer: BackgroundScreenBeatmap: the fade of a new picture
pub const CROSSFADE_MS: f64 = 500.0;
const FADE_OUT_MS: f64 = 250.0;

/// The colour factor of the dimmed picture (`Colour4.Gray(1 - dim)`).
pub fn brightness() -> f32 {
    1.0 - DIM
}

/// lazer: PlayerLoader `BACKGROUND_BLUR`
pub const LOADER_BLUR: f32 = 15.0;
/// lazer: ResultsScreen `BACKGROUND_BLUR`
pub const RESULTS_BLUR: f32 = 10.0;
/// lazer: UserDimContainer `BACKGROUND_FADE_DURATION`, the duration of `BlurTo` in `DimmableBackground.UpdateVisuals`
pub const BLUR_FADE_MS: f64 = 800.0;

/// lazer: BackgroundScreenBeatmap.cs DimmableBackground.blurTarget.
/// Add both amounts before downscaling so the picture is filtered just once.
pub fn blur_target(screen: f32, user_level: f32, ignore_user_settings: bool) -> f32 {
    if ignore_user_settings { screen } else { screen + user_level * 25.0 }
}

/// lazer: Background.calculateBlurDownscale: the factor the frame buffer of a picture blurred by `sigma` is scaled down by, to cut
/// the cost of the blur: a log curve through {1, 1}, {4, 0.75}, {16, 0.5}, {32, 0.25}, in steps of 0.2 (`MathF.Round(.., AwayFromZero)`).
pub fn calculate_blur_downscale(sigma: f32) -> f32 {
    // If we're blurring within one pixel, scaling down will always result in an undesirable loss of quality.
    if sigma <= 1.0 {
        return 1.0;
    }
    let scale = -0.18f32 * (0.004f32 * sigma).ln();
    (scale / 0.2f32).round() * 0.2f32
}

/// lazer: Background.blurSigma's setter: `(FrameBufferScale, BlurSigma)` of the picture's `BufferedContainer` for `BlurTo(sigma)`.
/// The blur radius of the sigma in the smaller buffer is that sigma times the scale, "to cover the same pixel block".
pub fn frame_buffer_blur(sigma: f32) -> (f32, f32) {
    let scale = calculate_blur_downscale(sigma);
    (scale, sigma * scale)
}

/// lazer: `Background.BlurTo(sigma, 800 ms, OutQuint)`: the sigma of the picture, moving to the target the screen on top asks for.
/// The first target is taken at once (`DimmableBackground.Background`'s setter: `BlurTo(blurTarget, 0)`).
#[derive(Clone, Copy, Debug, Default)]
pub struct BlurAnimation {
    from: f32,
    to: f32,
    elapsed: f64,
    started: bool,
}

impl BlurAnimation {
    /// The screen on top wants `target` (a `BlurAmount`). Asking for what is already the target changes nothing.
    pub fn set_target(&mut self, target: f32) {
        if !self.started {
            *self = BlurAnimation { from: target, to: target, elapsed: BLUR_FADE_MS, started: true };
        } else if target != self.to {
            *self = BlurAnimation { from: self.value(), to: target, elapsed: 0.0, started: true };
        }
    }

    pub fn advance(&mut self, dt_ms: f64) {
        self.elapsed = (self.elapsed + dt_ms).min(BLUR_FADE_MS);
    }

    pub fn settled(&self) -> bool {
        self.elapsed >= BLUR_FADE_MS
    }

    /// The sigma now.
    pub fn value(&self) -> f32 {
        let t = (self.elapsed / BLUR_FADE_MS).clamp(0.0, 1.0);
        let e = osu_ui::Easing::OutQuint.apply(t);
        (f64::from(self.from) + (f64::from(self.to) - f64::from(self.from)) * e) as f32
    }
}

/// Live beatmap pictures in insertion order. Deeper pictures are drawn first.
#[derive(Debug, Default)]
pub struct Crossfade {
    layers: Vec<PictureLayer>,
    now: f64,
}

#[derive(Debug)]
struct PictureLayer {
    slot: usize,
    arrived: f64,
    leaving: Option<(f64, f32)>,
}

impl PictureLayer {
    fn alpha(&self, now: f64) -> f32 {
        if let Some((at, alpha)) = self.leaving {
            alpha * (1.0 - (now - at) / FADE_OUT_MS).max(0.0) as f32
        } else {
            osu_ui::Easing::OutQuint.apply(((now - self.arrived) / CROSSFADE_MS).min(1.0)) as f32
        }
    }
}

// lazer: BackgroundScreenBeatmap.cs BackgroundScreenBeatmap.switchBackground
impl Crossfade {
    pub fn show_new(&mut self) -> usize {
        self.fade_out();
        let slot = (0..).find(|&slot| self.is_idle(slot)).unwrap();
        self.layers.push(PictureLayer { slot, arrived: self.now, leaving: None });
        slot
    }

    pub fn fade_out(&mut self) {
        if let Some(previous) = self.layers.last_mut().filter(|layer| layer.leaving.is_none()) {
            previous.leaving = Some((self.now, previous.alpha(self.now)));
        }
    }

    pub fn advance(&mut self, dt_ms: f64) {
        self.now += dt_ms;
        self.layers.retain(|layer| layer.leaving.is_none_or(|(at, _)| self.now - at < FADE_OUT_MS));
    }

    pub fn is_idle(&self, slot: usize) -> bool {
        self.layers.iter().all(|layer| layer.slot != slot)
    }

    /// (slot, alpha) from deepest (newest) to shallowest (oldest).
    pub fn layers(&self) -> impl Iterator<Item = (usize, f32)> + '_ {
        self.layers.iter().rev().map(|layer| (layer.slot, layer.alpha(self.now)))
    }
}

/// lazer: `ParallaxContainer.DEFAULT_PARALLAX_AMOUNT`
pub const DEFAULT_PARALLAX_AMOUNT: f32 = 0.02;
/// lazer: `Player.BackgroundParallaxAmount`
pub const PLAYER_PARALLAX: f32 = 0.1;
/// lazer: `BackgroundScreen.x_movement_amount`
const X_MOVEMENT_AMOUNT: f32 = 50.0;
/// lazer: `ParallaxContainer.parallax_duration`
const PARALLAX_DURATION: f64 = 100.0;

/// Where the background screen stack puts a picture that fills its screen: `OsuScreenStack`'s `ParallaxContainer` (its content moves
/// against the mouse and grows by the parallax amount) around the `BackgroundScreen`, which scales itself so its sideways entry
/// never shows an edge.
///
/// lazer: osu.Game/Screens/OsuScreenStack.cs OsuScreenStack.setParallax, osu.Game/Graphics/Containers/ParallaxContainer.cs
/// ParallaxContainer.Update, osu.Game/Screens/BackgroundScreen.cs BackgroundScreen.Update
///
/// PROVEN: both scales against `reference/golden/ui/main-menu-bg` (`BackgroundScreenDefault` 1.0732421875 on a stack 1365.33 units
/// wide, the parallax content 1.02); `osu-app` test `the_background_stack_matches_the_oracles_scales`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BackgroundStack {
    /// the parallax content's position, in UI units
    position: [f32; 2],
    /// the parallax content's scale
    scale: f32,
    /// the clock (ms) of the last `tick`
    clock: Option<f64>,
}

impl Default for BackgroundStack {
    fn default() -> Self {
        Self { position: [0.0; 2], scale: 1.0, clock: None }
    }
}

impl BackgroundStack {
    /// The stack long after a screen with parallax `amount` came on top, the pointer in the middle.
    pub fn settled(amount: f32) -> Self {
        Self { position: [0.0; 2], scale: 1.0 + amount.abs(), clock: None }
    }

    /// The parallax content's scale.
    pub fn scale(&self) -> f32 {
        self.scale
    }

    /// `update` at clock `now` (ms): the elapsed time is the time since the last tick (none on the first).
    pub fn tick(&mut self, now: f64, amount: f32, mouse: Option<[f32; 2]>, window: [f32; 2]) {
        let elapsed = self.clock.map_or(0.0, |last| (now - last).max(0.0));
        self.clock = Some(now);
        self.update(amount, mouse, window, elapsed);
    }

    /// lazer: ParallaxContainer.Update. `amount` is `DEFAULT_PARALLAX_AMOUNT` times the top screen's `BackgroundParallaxAmount`
    /// (`MenuParallaxScale` at its default of 1), `mouse` is in window pixels, `elapsed` the frame's time in ms.
    pub fn update(&mut self, amount: f32, mouse: Option<[f32; 2]>, window: [f32; 2], elapsed: f64) {
        if amount == 0.0 && self.position == [0.0; 2] && self.scale == 1.0 {
            return;
        }
        let k = super::host::ui_scale(osu_ui::v2(window[0], window[1]));
        let mut offset = [0.0f32; 2];
        if let Some(m) = mouse {
            for i in 0..2 {
                let half = window[i] / k / 2.0;
                let rel = m[i] / k - half;
                // lazer: `Math.Sign(x) * Interpolation.Damp(0, 1, 0.999f, Math.Abs(x))`
                let damped = if rel == 0.0 { 0.0 } else { rel.signum() * (1.0 - 0.999f64.powf(rel.abs() as f64)) as f32 };
                offset[i] = damped * half * amount;
            }
        }
        let scale = 1.0 + amount.abs();
        let elapsed = elapsed.clamp(0.0, PARALLAX_DURATION);
        // lazer: `Interpolation.ValueAt(elapsed, from, to, 0, duration, Easing.OutQuint)` unless `Precision.AlmostEquals`
        let ease = |from: f32, to: f32, duration: f64| from + (to - from) * osu_ui::Easing::OutQuint.apply(elapsed / duration) as f32;
        let near = |a: f32, b: f32| (a - b).abs() <= 1e-3;
        if near(self.position[0], offset[0]) && near(self.position[1], offset[1]) {
            self.position = offset;
        } else {
            self.position = [ease(self.position[0], offset[0], PARALLAX_DURATION), ease(self.position[1], offset[1], PARALLAX_DURATION)];
        }
        self.scale = if near(self.scale, scale) { scale } else { ease(self.scale, scale, 1000.0) };
    }

    /// The rectangle `[x, y, w, h]` in window pixels that a picture filling the background screen covers.
    pub fn rect(&self, window: [f32; 2]) -> [f32; 4] {
        let k = super::host::ui_scale(osu_ui::v2(window[0], window[1]));
        // lazer: BackgroundScreen.Update `Scale = new Vector2(1 + x_movement_amount / DrawSize.X * 2)`
        let s = self.scale * (1.0 + X_MOVEMENT_AMOUNT / (window[0] / k) * 2.0);
        let (w, h) = (window[0] * s, window[1] * s);
        [(window[0] - w) / 2.0 + self.position[0] * k, (window[1] - h) / 2.0 + self.position[1] * k, w, h]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_new_picture_fades_in_over_the_old_one() {
        let mut c = Crossfade::default();
        assert_eq!(c.show_new(), 0);
        c.advance(CROSSFADE_MS);
        assert_eq!(c.layers().collect::<Vec<_>>(), [(0, 1.0)]);
        assert_eq!(c.show_new(), 1);
        c.advance(125.0);
        assert_eq!(c.layers().collect::<Vec<_>>(), [(1, 0.7626953), (0, 0.5)]);
        c.advance(125.0);
        assert_eq!(c.layers().collect::<Vec<_>>(), [(1, 0.96875)]);
        c.advance(CROSSFADE_MS);
        assert_eq!(c.layers().collect::<Vec<_>>(), [(1, 1.0)]);
    }

    #[test]
    fn rapid_changes_keep_each_outgoing_picture_until_its_own_fade_finishes() {
        let mut c = Crossfade::default();
        assert_eq!(c.show_new(), 0);
        c.advance(500.0);
        assert_eq!(c.show_new(), 1);
        c.advance(125.0);
        assert_eq!(c.show_new(), 2);
        c.advance(62.5);
        assert_eq!(c.layers().collect::<Vec<_>>(), [(2, 0.48709106), (1, 0.5720215), (0, 0.25)]);
        c.advance(62.5);
        assert!(c.is_idle(0) && !c.is_idle(1));
    }

    /// The numbers of `calculateBlurDownscale`'s own comment: the curve passes {1, 1}, {4, 0.75}, {16, 0.5}, {32, 0.25} before the
    /// rounding to steps of 0.2, so each of those sigmas lands on the nearest step (1 and below: no scaling).
    #[test]
    fn the_downscale_follows_lazers_log_curve_in_steps_of_a_fifth() {
        assert_eq!(calculate_blur_downscale(0.0), 1.0);
        assert_eq!(calculate_blur_downscale(1.0), 1.0);
        let steps: Vec<(f32, f32)> = [(2.0, 0.8), (4.0, 0.8), (10.0, 0.6), (15.0, 0.6), (16.0, 0.4), (20.0, 0.4), (32.0, 0.4), (64.0, 0.2)].to_vec();
        for (sigma, want) in steps {
            let got = calculate_blur_downscale(sigma);
            assert!((got - want).abs() < 1e-5, "sigma {sigma}: {got}, lazer's formula gives {want}");
        }
    }

    /// The three blurs of the screens: song select 20, the loader 15, results 10.
    #[test]
    fn the_buffer_blur_of_each_screen() {
        for (sigma, scale) in [(BLUR_AMOUNT, 0.4), (LOADER_BLUR, 0.6), (RESULTS_BLUR, 0.6)] {
            let (s, fb) = frame_buffer_blur(sigma);
            assert!((s - scale).abs() < 1e-5, "{sigma}: scale {s}");
            assert!((fb - sigma * scale).abs() < 1e-4, "{sigma}: sigma in the buffer {fb}");
        }
    }

    #[test]
    fn the_blur_moves_to_its_target_over_800_ms() {
        let mut b = BlurAnimation::default();
        b.set_target(20.0);
        assert_eq!(b.value(), 20.0, "the first target is taken at once");
        b.set_target(15.0);
        assert_eq!(b.value(), 20.0);
        b.advance(BLUR_FADE_MS / 2.0);
        // OutQuint at half: 1 - 0.5^5
        let want = 20.0 + (15.0 - 20.0) * (1.0 - 0.5f32.powi(5));
        assert!((b.value() - want).abs() < 1e-4, "{} vs {want}", b.value());
        b.advance(BLUR_FADE_MS);
        assert_eq!(b.value(), 15.0);
        // a new target half way starts from where the blur is
        b.set_target(0.0);
        b.advance(100.0);
        let v = b.value();
        b.set_target(10.0);
        assert_eq!(b.value(), v);
    }

    #[test]
    fn the_slot_below_is_idle_once_the_fade_is_done() {
        let mut c = Crossfade::default();
        c.show_new();
        assert!(c.is_idle(1) && !c.is_idle(0));
        c.advance(CROSSFADE_MS);
        c.show_new();
        assert!(!c.is_idle(0), "fading out under the new picture");
        c.advance(CROSSFADE_MS);
        assert!(c.is_idle(0) && !c.is_idle(1));
        c.fade_out();
        c.advance(FADE_OUT_MS);
        assert!(c.is_idle(0) && c.is_idle(1));
    }

    #[test]
    fn the_picture_is_dimmed_to_nine_tenths() {
        assert!((brightness() - 0.9).abs() < 1e-6);
    }
}
