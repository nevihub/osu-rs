//! The picture behind song select: its dim, blur and cross-fade.
//!
//! Not in the oracle's dump (the picture is `BackgroundScreenBeatmap`, a screen of `OsuGame`'s background stack), so the numbers are read
//! in the source (STRONG) and the look is not compared (LEAD).
//!
//! lazer: osu.Game/Screens/Select/SongSelect.cs SongSelect.updateBackgroundDim (`IgnoreUserSettings = true`,
//! `DimWhenUserSettingsIgnored = 0.1`, `BlurAmount = 20` when `SongSelectBackgroundBlur` is on, which it is by default)
//! lazer: osu.Game/Graphics/Containers/UserDimContainer.cs UserDimContainer (`DimContainer` colour = `Colour4.Gray(1 - dim)`)
//! lazer: osu.Game/Screens/BackgroundScreenBeatmap.cs BackgroundScreenBeatmap.LoadBackground (the new picture fades in over 500 ms)
//!
//! shortcut: lazer blurs on the GPU at the screen's resolution; here the picture is blurred once on a worker thread at a quarter of
//! the window height (a Gaussian whose sigma is lazer's 20 units scaled to that size), then drawn stretched. Upgrade with a GPU blur
//! pass when `osu-render` has one a scene can use.

/// lazer: SongSelect.updateBackgroundDim: `DimWhenUserSettingsIgnored`
pub const DIM: f32 = 0.1;
/// lazer: `BlurAmount.Value` (sigma in game units, at the 1366 x 768 target)
pub const BLUR_AMOUNT: f32 = 20.0;
/// lazer: UserDimContainer `BACKGROUND_FADE_DURATION`-style fade of the dim colour
pub const DIM_FADE_MS: f64 = 800.0;
/// lazer: BackgroundScreenBeatmap: the fade of a new picture
pub const CROSSFADE_MS: f64 = 500.0;

/// The colour factor of the dimmed picture (`Colour4.Gray(1 - dim)`).
pub fn brightness() -> f32 {
    1.0 - DIM
}

/// The size a picture is prepared at (kept in the renderer's slots): 16:9, small enough to upload in one frame.
pub const PREPARED_SIZE: [u32; 2] = [480, 270];

/// The Gaussian sigma in pixels of a picture prepared at `PREPARED_SIZE`: lazer's 20 units at 768 units of height.
pub fn blur_sigma_px() -> f32 {
    BLUR_AMOUNT * PREPARED_SIZE[1] as f32 / 768.0
}

/// Which of two slots shows what, and how opaque: the new picture fades in over the old one.
#[derive(Clone, Copy, Debug, Default)]
pub struct Crossfade {
    /// the slot index of the picture on top (`0` or `1`) and its alpha
    top: usize,
    alpha: f32,
    /// a picture is in `top`
    has_top: bool,
    /// a picture is in the slot below
    has_below: bool,
}

impl Crossfade {
    /// A new picture was uploaded: it goes to the other slot and fades in.
    pub fn show_new(&mut self) -> usize {
        self.has_below = self.has_top;
        self.top = if self.has_top { 1 - self.top } else { 0 };
        self.has_top = true;
        self.alpha = 0.0;
        self.top
    }

    /// The selection has no picture: the picture fades out (shown as the dark backdrop).
    pub fn clear(&mut self) {
        self.has_top = false;
        self.has_below = false;
    }

    pub fn advance(&mut self, dt_ms: f64) {
        self.alpha = (self.alpha + (dt_ms / CROSSFADE_MS) as f32).min(1.0);
    }

    /// `(slot, alpha)` of the pictures to draw, bottom first.
    pub fn layers(&self) -> [Option<(usize, f32)>; 2] {
        let below = (self.has_below && self.alpha < 1.0).then_some((1 - self.top, 1.0));
        let top = self.has_top.then_some((self.top, self.alpha));
        [below, top]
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
        assert_eq!(c.layers(), [None, Some((0, 1.0))]);
        assert_eq!(c.show_new(), 1);
        c.advance(CROSSFADE_MS / 2.0);
        assert_eq!(c.layers(), [Some((0, 1.0)), Some((1, 0.5))]);
        c.advance(CROSSFADE_MS);
        assert_eq!(c.layers(), [None, Some((1, 1.0))]);
    }

    #[test]
    fn the_picture_is_dimmed_to_nine_tenths() {
        assert!((brightness() - 0.9).abs() < 1e-6);
    }
}
