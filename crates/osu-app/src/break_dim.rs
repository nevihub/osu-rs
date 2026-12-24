//! The background brightness behind a play, with lazer's lightening during breaks (`IsBreakTime`: `Playfield::is_break_time`).

use crate::anim::{out_quad, out_quint};

/// lazer: UserDimContainer.BREAK_LIGHTEN_AMOUNT.
pub const BREAK_LIGHTEN_AMOUNT: f32 = 0.3;
/// lazer: UserDimContainer.BACKGROUND_FADE_DURATION (the colour fades in this time with Easing.OutQuint).
pub const FADE_MS: f64 = 800.0;

/// The dim in force. lazer: UserDimContainer.DimLevel (`max(UserDimLevel - breakLightening, 0)`).
/// lazer: UserDimContainer.cs UserDimContainer.DimLevel, breakLightening
pub fn dim_level(user_dim: f32, lighten: bool, break_time: bool) -> f32 {
    let lightening = if lighten && break_time { BREAK_LIGHTEN_AMOUNT } else { 0.0 };
    (user_dim - lightening).max(0.0)
}

/// Share of the dim not applied yet when play starts (stable's intro look: the picture shows, lightly dimmed).
/// Measured on stable 1080p60, PADORU [AF's Extreme] at 100 % dim: the picture's brightness over a HUD-free region
/// is 0.40 of its full value when play starts.
const INTRO_START: f32 = 0.40;
/// The share left when the first object's approach starts (measured 0.25).
const INTRO_MID: f32 = 0.25;
/// Phase 1, play start to the first object's appearance: `INTRO_START` to `INTRO_MID`, OutQuint over this long
/// (measured: exponential-looking, tau 0.5 s, settled after about 1.3 s).
const INTRO_EASE_MS: f64 = 1300.0;
/// Phase 2, from the first object's appearance (`first_hit - preempt`): the rest fades to 0, OutQuad over this long
/// (measured: 90 % gone after 1.2 s, 98 % after 1.7 s).
const INTRO_FADE_MS: f64 = 1800.0;

/// How much of the user's dim is still held back at map time `t`: 1 is the picture at full brightness, 0 the full
/// dim. `start` is the play's first map time, `first_hit` the first object's time, `preempt` its approach time.
/// Brightness is `(1 - dim) + dim * intro_level(..)`. Not lazer's rule (lazer's PlayerLoader shows the undimmed
/// picture and dims it in an 800 ms fade as the player starts); this is stable's measured curve, which the user wants.
/// shortcut: fitted at 100 % dim only and assumed to scale with the dim; check against stable at 50 %.
pub fn intro_level(t: f64, start: f64, first_hit: f64, preempt: f64) -> f32 {
    let mid_at = first_hit - preempt;
    let phase1 = |t: f64| INTRO_MID + (INTRO_START - INTRO_MID) * (1.0 - out_quint(((t - start) / INTRO_EASE_MS).clamp(0.0, 1.0)) as f32);
    if t < mid_at {
        return phase1(t);
    }
    phase1(mid_at) * (1.0 - out_quad(((t - mid_at) / INTRO_FADE_MS).clamp(0.0, 1.0)) as f32)
}

/// The picture's brightness at `t` for the chosen presentation: stable's measured intro curve, or lazer's (`normal` already starts from
/// white, see [`BreakDim::brightness_from_white`]).
pub fn intro_brightness(p: crate::settings::Presentation, normal: f32, user_dim: f32, t: f64, start: f64, first_hit: f64, preempt: f64) -> f32 {
    match p {
        crate::settings::Presentation::Stable => with_intro(normal, user_dim, intro_level(t, start, first_hit, preempt)),
        crate::settings::Presentation::Lazer => normal,
    }
}

/// Brightness of the picture given the normal fade's `normal` and the intro `level`: the intro only lightens.
pub fn with_intro(normal: f32, user_dim: f32, level: f32) -> f32 {
    normal.max((1.0 - user_dim) + user_dim * level)
}

/// The fading colour of the background container: `FadeColour(Gray(1 - DimLevel), 800, OutQuint)`.
#[derive(Debug, Clone, Default)]
pub struct BreakDim {
    /// `(from, to, since)` of the running fade, brightness 0..1.
    fade: Option<(f32, f32, f64)>,
    /// Lazer's presentation: the colour fades through linear space like the framework's (`Interpolation.ValueAt(Color4)`), set by
    /// [`BreakDim::brightness_from_white`]. Stable's measured curve mixes the brightness as it is.
    linear: bool,
    /// On entry, the outer BackgroundScreenBeatmap tint and its dimContent are separate drawables.
    loader: Option<(f32, f32)>,
}

impl BreakDim {
    pub fn new() -> Self {
        Self::default()
    }

    // lazer: Player.cs Player.OnEntering and UserDimContainer.cs UserDimContainer.UpdateVisuals
    pub(crate) fn from_loader(tint: f32, content: f32) -> Self {
        Self { loader: Some((tint, content)), ..Self::new() }
    }

    /// Player inherits the loader's picture, or starts from white on a direct launch.
    /// `UserDimContainer.UpdateVisuals` fades to `Gray(1 - DimLevel)` in 800 ms OutQuint.
    /// A break or a settings change retargets that fade on the screen clock.
    // lazer: PlayerLoader.ContentIn (FadeColour White 800 OutQuint), UserDimContainer.UpdateVisuals
    pub fn brightness_from_white(&mut self, t: f64, dim: f32, start: f64) -> f32 {
        self.linear = true;
        if self.fade.is_none() {
            let content = self.loader.map_or(1.0, |(_, content)| content);
            self.fade = Some((content, 1.0 - dim, start.min(t)));
        }
        let content = self.brightness(t, dim);
        if let Some((tint, _)) = self.loader {
            // Player.OnEntering: b.FadeColour(Color4.White, 250). This runs even while
            // the Player itself is invisible and the track is still stopped.
            if t < start + 250.0 {
                return content * fade_grey(tint, 1.0, ((t - start) / 250.0).clamp(0.0, 1.0));
            }
            self.loader = None;
        }
        content
    }

    /// Brightness (0 black, 1 the picture as it is) at map time `t` while the target brightness is `1 - dim`.
    /// The first call, and a call with `t` before the last change (a seek or restart), snap to the target.
    pub fn brightness(&mut self, t: f64, dim: f32) -> f32 {
        let to = 1.0 - dim;
        let (_, cur_to, _) = match self.fade {
            Some(f) if t >= f.2 => f,
            _ => {
                self.fade = Some((to, to, t));
                return to;
            }
        };
        let now = self.content_at(t);
        if (to - cur_to).abs() > 1e-6 {
            self.fade = Some((now, to, t));
        }
        now
    }

    /// Sample the running dim without changing its target when the player yields to results.
    // lazer: UserDimContainer.cs UserDimContainer.UpdateVisuals
    pub(crate) fn content_at(&self, t: f64) -> f32 {
        let Some((from, cur_to, since)) = self.fade else { return 1.0 };
        let progress = out_quint(((t - since) / FADE_MS).clamp(0.0, 1.0)) as f32;
        if self.linear {
            // lazer: `FadeColour(Gray(..), 800, OutQuint)`: osu-framework Interpolation.ValueAt(Color4) mixes in linear space (PROVEN: `break-dim/dim-05.json`)
            fade_grey(from, cur_to, f64::from(progress))
        } else {
            from + (cur_to - from) * progress
        }
    }
}

// lazer: Interpolation.cs ValueAt(Color4) mixes in linear space.
pub(crate) fn fade_grey(from: f32, to: f32, progress: f64) -> f32 {
    let grey = |v: f32| osu_ui::Color4::new(v, v, v, 1.0);
    osu_ui::colour::lerp_color4(progress, grey(from), grey(to), 0.0, 1.0, |x| x).r
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A grey fade the way the framework mixes it: `p` of the way from `from` to `to` through linear space.
    fn mix(from: f32, to: f32, p: f32) -> f32 {
        let c = |v: f32| osu_ui::Color4::new(v, v, v, 1.0);
        osu_ui::colour::lerp_color4(f64::from(p), c(from), c(to), 0.0, 1.0, |x| x).r
    }

    #[test]
    fn player_inherits_both_loader_fades_before_the_first_audio_sample() {
        let mut b = BreakDim::from_loader(0.8, 0.6);
        assert_eq!(b.brightness_from_white(0.0, 1.0, 0.0), 0.8 * 0.6);
        for t in [125.0, 250.0, 400.0, 800.0] {
            let tint = mix(0.8, 1.0, (t / 250.0_f64).min(1.0) as f32);
            let content = mix(0.6, 0.0, out_quint(t / 800.0) as f32);
            assert!((b.brightness_from_white(t, 1.0, 0.0) - tint * content).abs() < 1e-6);
        }
    }

    #[test]
    fn intro_curve_matches_the_measured_stable_shape() {
        // PADORU: first object 1011 ms, preempt 555 ms, play starts at -989 ms.
        let (s, f, p) = (-989.0, 1011.0, 555.0);
        assert!((intro_level(s, s, f, p) - 0.40).abs() < 1e-6);
        assert!((intro_level(f - p, s, f, p) - 0.25).abs() < 0.01);
        // 1.2 s into the final fade it is nearly gone (measured 2.6 of 25).
        let v = intro_level(f - p + 1230.0, s, f, p);
        assert!(v < 0.04, "{v}");
        assert_eq!(intro_level(f - p + 1800.0, s, f, p), 0.0);
        assert_eq!(intro_level(1e9, s, f, p), 0.0);
        let mut prev = 1.0;
        for i in 0..400 {
            let v = intro_level(s + i as f64 * 15.0, s, f, p);
            assert!(v <= prev + 1e-6);
            prev = v;
        }
        assert!((with_intro(0.0, 1.0, 0.4) - 0.4).abs() < 1e-6);
        assert_eq!(with_intro(1.0, 0.0, 0.0), 1.0);
        assert_eq!(with_intro(0.3, 0.7, 0.0), 0.3);
    }

    #[test]
    fn stable_presentation_keeps_the_measured_intro() {
        let (s, f, p) = (-989.0, 1011.0, 555.0);
        for t in [s, -500.0, f - p, f, f + 3000.0] {
            let want = with_intro(0.1, 1.0, intro_level(t, s, f, p));
            assert_eq!(intro_brightness(crate::settings::Presentation::Stable, 0.1, 1.0, t, s, f, p), want);
        }
    }

    #[test]
    fn lazer_intro_starts_undimmed_and_fades_to_the_dim_in_800_ms_at_any_dim() {
        for dim in [0.2f32, 0.5, 0.8, 1.0] {
            let mut b = BreakDim::new();
            let start = -989.0;
            assert_eq!(b.brightness_from_white(start, dim, start), 1.0);
            let mid = b.brightness_from_white(start + 400.0, dim, start);
            let to = 1.0 - dim;
            assert!((mid - mix(1.0, to, out_quint(0.5) as f32)).abs() < 1e-6, "dim {dim}: {mid}");
            assert!((b.brightness_from_white(start + 800.0, dim, start) - to).abs() < 1e-6);
            assert!((b.brightness_from_white(5000.0, dim, start) - to).abs() < 1e-6);
        }
    }

    #[test]
    fn lazer_break_lightening_retargets_the_running_fade_at_any_dim() {
        for user_dim in [0.2f32, 0.5, 0.8, 1.0] {
            let mut b = BreakDim::new();
            let start = 0.0;
            let normal = dim_level(user_dim, true, false);
            b.brightness_from_white(start, normal, start);
            // a break begins 300 ms in: the target moves to the lightened dim, from where the colour is
            let at_300 = mix(1.0, 1.0 - normal, out_quint(300.0 / 800.0) as f32);
            let lightened = dim_level(user_dim, true, true);
            let v = b.brightness_from_white(300.0, lightened, start);
            assert!((v - at_300).abs() < 1e-6, "dim {user_dim}: {v} vs {at_300}");
            let later = b.brightness_from_white(500.0, lightened, start);
            let want = mix(at_300, 1.0 - lightened, out_quint(200.0 / 800.0) as f32);
            assert!((later - want).abs() < 1e-6, "dim {user_dim}: {later} vs {want}");
            // the lightening is the full 0.3 only when the dim has that much to give
            assert!((normal - lightened - user_dim.min(0.3)).abs() < 1e-6);
        }
    }

    #[test]
    fn dim_level_lightens_only_in_breaks() {
        assert!((dim_level(1.0, true, true) - 0.7).abs() < 1e-6);
        assert_eq!(dim_level(1.0, true, false), 1.0);
        assert_eq!(dim_level(1.0, false, true), 1.0);
        assert_eq!(dim_level(0.2, true, true), 0.0);
    }

    #[test]
    fn fade_runs_800_ms_out_quint_and_seek_snaps() {
        let mut b = BreakDim::new();
        assert_eq!(b.brightness(0.0, 1.0), 0.0);
        // Break starts at 1000: target brightness 0.3.
        assert_eq!(b.brightness(1000.0, 0.7), 0.0);
        let mid = b.brightness(1400.0, 0.7);
        assert!((mid - 0.3 * out_quint(0.5) as f32).abs() < 1e-5, "{mid}");
        assert!((b.brightness(1800.0, 0.7) - 0.3).abs() < 1e-5);
        assert!((b.brightness(5000.0, 0.7) - 0.3).abs() < 1e-6);
        // Break ends mid-way: fades back from where it was.
        let a = b.brightness(6000.0, 1.0);
        assert!((a - 0.3).abs() < 1e-6);
        // A seek back snaps.
        assert_eq!(b.brightness(100.0, 1.0), 0.0);
    }
}
