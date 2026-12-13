//! Main menu background selection and transition logic.
//!
//! lazer: `osu.Game/Screens/Backgrounds/BackgroundScreenDefault.cs`,
//! `osu.Game/Graphics/Backgrounds/SkinBackground.cs`, `BeatmapBackground.cs`,
//! `osu.Game/Configuration/BackgroundSource.cs`.

use osu_ui::Easing;
use std::path::PathBuf;

/// Number of built-in rotating menu backgrounds (`Menu/menu-background-1..=8`).
///
/// lazer: `BackgroundScreenDefault.background_count`
pub const BACKGROUND_COUNT: u32 = 8;

/// Delay before loading a newly queued main menu background.
///
/// lazer: `BackgroundScreenDefault.Next` (`Scheduler.AddDelayed(..., 500)`)
pub const NEXT_DELAY_MS: f64 = 500.0;

/// Duration of the outgoing background's fade-out when a new one is displayed.
///
/// lazer: `BackgroundScreenDefault.displayNext` (`background?.FadeOut(800, Easing.OutQuint)`)
pub const FADE_OUT_MS: f64 = 800.0;

/// User preference for the main menu background source.
///
/// lazer: `osu.Game/Configuration/BackgroundSource.cs`
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum BackgroundSource {
    #[default]
    Skin = 0,
    Beatmap = 1,
    BeatmapWithStoryboard = 2,
}

impl BackgroundSource {
    /// Converts the stored `Settings::background_source` index (`0..=2`).
    pub fn from_setting(value: u8) -> Self {
        match value {
            1 => Self::Beatmap,
            2 => Self::BeatmapWithStoryboard,
            _ => Self::Skin,
        }
    }
}

/// Whether `class` is one of lazer's built-in skins that use the default background rotation
/// rather than a `SkinBackground`.
///
/// lazer: `BackgroundScreenDefault.createBackground` (`TrianglesSkin`, `ArgonSkin`, `DefaultLegacySkin`, `RetroSkin`)
pub fn is_default_skin_class(class: &str) -> bool {
    let short = class.rsplit('.').next().unwrap_or(class);
    matches!(short, "TrianglesSkin" | "ArgonSkin" | "DefaultLegacySkin" | "RetroSkin")
}

/// Texture name for the fallback/default main menu background.
///
/// lazer: `BackgroundScreenDefault.getBackgroundTextureName`
pub fn default_texture_name(current_display: u32, intro_is_welcome: bool) -> String {
    if intro_is_welcome {
        "Intro/Welcome/menu-background".to_string()
    } else {
        format!("Menu/menu-background-{}", current_display % BACKGROUND_COUNT + 1)
    }
}

/// The offline equivalent of the list in SessionStatics, in the supplied order.
/// With a preloaded list the loader starts at index zero. Only the online request
/// completion would choose a random starting index.
// lazer: SeasonalBackgroundLoader.cs SeasonalBackgroundLoader.LoadNextBackground / shouldShowSeasonal
#[derive(Default, Debug)]
pub struct SeasonalBackgrounds {
    files: Vec<PathBuf>,
    ends_at: u64,
    current: usize,
}

impl SeasonalBackgrounds {
    pub fn new(files: Vec<PathBuf>, ends_at: u64) -> Self {
        Self { files, ends_at, current: 0 }
    }

    /// Modes in the settings dropdown are Always (0), Sometimes (1), Never (2).
    // lazer: SeasonalBackgroundLoader.cs SeasonalBackgroundLoader.LoadNextBackground / isInSeason
    pub fn next_at(&mut self, mode: u8, now: u64) -> Option<MenuBackgroundTarget> {
        if self.files.is_empty() || !(mode == 0 || (mode == 1 && now < self.ends_at)) {
            return None;
        }
        self.current = (self.current + 1) % self.files.len();
        Some(MenuBackgroundTarget::Seasonal { file: self.files[self.current].clone() })
    }
}

/// Resolved background target produced by `BackgroundScreenDefault.createBackground`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum MenuBackgroundTarget {
    /// Built-in rotating background (`Background(getBackgroundTextureName())`).
    Default { texture: String },
    Seasonal { file: PathBuf },
    /// User skin's `menu-background` with fallback to `Default` (`SkinBackground`).
    Skin { skin_key: String, fallback_texture: String },
    /// Current beatmap's picture with fallback to `Default` (`BeatmapBackground`).
    /// Storyboards are out of scope, so `BeatmapWithStoryboard` resolves to this too.
    Beatmap { set: usize, file: String, fallback_texture: String },
}

impl MenuBackgroundTarget {
    /// Resolves what `BackgroundScreenDefault.createBackground` would show for the current state.
    ///
    /// lazer: `BackgroundScreenDefault.createBackground`
    pub fn resolve(
        source: BackgroundSource,
        skin_key: Option<&str>,
        skin_is_default: bool,
        beatmap: Option<(usize, &str)>,
        current_display: u32,
        intro_is_welcome: bool,
    ) -> Self {
        let fallback_texture = default_texture_name(current_display, intro_is_welcome);
        match source {
            BackgroundSource::Beatmap | BackgroundSource::BeatmapWithStoryboard => {
                if let Some((set, file)) = beatmap {
                    Self::Beatmap {
                        set,
                        file: file.to_string(),
                        fallback_texture,
                    }
                } else {
                    Self::Default { texture: fallback_texture }
                }
            }
            BackgroundSource::Skin => {
                if !skin_is_default && let Some(key) = skin_key {
                    Self::Skin {
                        skin_key: key.to_string(),
                        fallback_texture,
                    }
                } else {
                    Self::Default { texture: fallback_texture }
                }
            }
        }
    }

    /// Whether `self` is equivalent to `other` according to lazer's `Background.Equals` overrides.
    ///
    /// - `SkinBackground`: equal when `skin_key` matches.
    /// - `BeatmapBackground`: equal when `(set, file)` matches.
    /// - `SeasonalBackground`: equal when the picture identifier matches.
    /// - `Default`: the built-in fallback is created after the equality check, so `Next()` always cycles.
    ///
    /// lazer: `SkinBackground.Equals`, `BeatmapBackground.Equals`, `BackgroundScreenDefault.createBackground`
    pub fn is_equivalent(&self, other: &Self) -> bool {
        match (self, other) {
            (Self::Seasonal { file: a }, Self::Seasonal { file: b }) => a == b,
            (Self::Skin { skin_key: a, .. }, Self::Skin { skin_key: b, .. }) => a == b,
            (Self::Beatmap { set: sa, file: fa, .. }, Self::Beatmap { set: sb, file: fb, .. }) => {
                sa == sb && fa == fb
            }
            _ => false,
        }
    }

    /// Fallback texture name (`Menu/menu-background-N` or `Intro/Welcome/menu-background`).
    pub fn fallback_texture(&self) -> &str {
        match self {
            Self::Default { texture } => texture,
            Self::Seasonal { .. } => "Backgrounds/bg1",
            Self::Skin { fallback_texture, .. } | Self::Beatmap { fallback_texture, .. } => fallback_texture,
        }
    }
}

/// Active picture layers for `BackgroundScreenDefault.displayNext`:
/// the newest background sits behind (alpha 1.0) while outgoing backgrounds fade out over 800 ms `OutQuint`.
///
/// lazer: `BackgroundScreenDefault.displayNext`
#[derive(Debug, Default)]
pub struct DefaultFade {
    layers: Vec<FadeLayer>,
    now: f64,
}

#[derive(Debug)]
struct FadeLayer {
    slot: usize,
    leaving_at: Option<f64>,
}

impl FadeLayer {
    fn alpha(&self, now: f64) -> f32 {
        match self.leaving_at {
            Some(at) => {
                let t = ((now - at) / FADE_OUT_MS).clamp(0.0, 1.0);
                (1.0 - Easing::OutQuint.apply(t)) as f32
            }
            None => 1.0,
        }
    }
}

impl DefaultFade {
    /// Adds a new background behind all existing ones and starts fading out the previous active layer.
    pub fn show_new(&mut self) -> usize {
        if let Some(prev) = self.layers.last_mut().filter(|l| l.leaving_at.is_none()) {
            prev.leaving_at = Some(self.now);
        }
        let slot = (0..).find(|&s| self.is_idle(s)).unwrap();
        self.layers.push(FadeLayer { slot, leaving_at: None });
        slot
    }

    /// Advances the fade clock by `dt_ms` and removes expired outgoing layers.
    pub fn advance(&mut self, dt_ms: f64) {
        self.now += dt_ms;
        self.layers.retain(|l| l.leaving_at.is_none_or(|at| self.now - at < FADE_OUT_MS + 1.0));
    }

    /// Whether `slot` is no longer used by any live or fading layer.
    pub fn is_idle(&self, slot: usize) -> bool {
        self.layers.iter().all(|l| l.slot != slot)
    }

    /// `(slot, alpha)` in back-to-front draw order (newest/deepest first, outgoing/shallowest on top).
    pub fn layers(&self) -> impl Iterator<Item = (usize, f32)> + '_ {
        self.layers.iter().rev().map(|l| (l.slot, l.alpha(self.now)))
    }
}

/// Debounce queue for `BackgroundScreenDefault.Next` (500 ms delay before loading).
#[derive(Debug, Default)]
pub struct PendingNext {
    target: Option<MenuBackgroundTarget>,
    remaining_ms: f64,
}

impl PendingNext {
    /// Queues `target` after `delay_ms` (replacing any previously queued target).
    pub fn schedule(&mut self, target: MenuBackgroundTarget, delay_ms: f64) {
        self.target = Some(target);
        self.remaining_ms = delay_ms.max(0.0);
    }

    /// Cancels any pending transition.
    pub fn cancel(&mut self) {
        self.target = None;
        self.remaining_ms = 0.0;
    }

    /// Returns the currently pending target, if any.
    pub fn target(&self) -> Option<&MenuBackgroundTarget> {
        self.target.as_ref()
    }

    /// Advances by `dt_ms` and returns the target once its delay has elapsed.
    pub fn advance(&mut self, dt_ms: f64) -> Option<MenuBackgroundTarget> {
        self.target.as_ref()?;
        self.remaining_ms -= dt_ms;
        if self.remaining_ms <= 0.0 {
            self.remaining_ms = 0.0;
            self.target.take()
        } else {
            None
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn background_source_from_setting_maps_all_values() {
        assert_eq!(BackgroundSource::from_setting(0), BackgroundSource::Skin);
        assert_eq!(BackgroundSource::from_setting(1), BackgroundSource::Beatmap);
        assert_eq!(BackgroundSource::from_setting(2), BackgroundSource::BeatmapWithStoryboard);
        assert_eq!(BackgroundSource::from_setting(99), BackgroundSource::Skin);
    }

    #[test]
    fn default_skin_classes_match_lazer_switch() {
        for cls in [
            "osu.Game.Skinning.TrianglesSkin",
            "osu.Game.Skinning.ArgonSkin",
            "osu.Game.Skinning.DefaultLegacySkin",
            "osu.Game.Skinning.RetroSkin",
        ] {
            assert!(is_default_skin_class(cls), "{cls} should be a default skin");
        }
        assert!(!is_default_skin_class("osu.Game.Skinning.LegacySkin"));
        assert!(!is_default_skin_class("CustomSkin"));
    }

    #[test]
    fn resolve_chooses_right_target_for_each_setting() {
        // Skin + default skin -> Default rotating texture
        let t = MenuBackgroundTarget::resolve(
            BackgroundSource::Skin,
            Some("argon"),
            true,
            Some((3, "bg.jpg")),
            6,
            false,
        );
        assert_eq!(
            t,
            MenuBackgroundTarget::Default {
                texture: "Menu/menu-background-7".into(),
            }
        );

        // Skin + Welcome intro -> Intro/Welcome/menu-background
        let t = MenuBackgroundTarget::resolve(
            BackgroundSource::Skin,
            Some("argon"),
            true,
            None,
            2,
            true,
        );
        assert_eq!(
            t,
            MenuBackgroundTarget::Default {
                texture: "Intro/Welcome/menu-background".into(),
            }
        );

        // Skin + custom skin -> SkinBackground
        let t = MenuBackgroundTarget::resolve(
            BackgroundSource::Skin,
            Some("MySkin"),
            false,
            Some((3, "bg.jpg")),
            0,
            false,
        );
        assert_eq!(
            t,
            MenuBackgroundTarget::Skin {
                skin_key: "MySkin".into(),
                fallback_texture: "Menu/menu-background-1".into(),
            }
        );

        // Beatmap -> BeatmapBackground
        let t = MenuBackgroundTarget::resolve(
            BackgroundSource::Beatmap,
            Some("MySkin"),
            false,
            Some((3, "bg.jpg")),
            0,
            false,
        );
        assert_eq!(
            t,
            MenuBackgroundTarget::Beatmap {
                set: 3,
                file: "bg.jpg".into(),
                fallback_texture: "Menu/menu-background-1".into(),
            }
        );

        // BeatmapWithStoryboard (no storyboard support) -> BeatmapBackground
        let t = MenuBackgroundTarget::resolve(
            BackgroundSource::BeatmapWithStoryboard,
            Some("MySkin"),
            false,
            Some((4, "bg2.png")),
            1,
            false,
        );
        assert_eq!(
            t,
            MenuBackgroundTarget::Beatmap {
                set: 4,
                file: "bg2.png".into(),
                fallback_texture: "Menu/menu-background-2".into(),
            }
        );
    }

    #[test]
    fn equivalence_matches_lazer_equals() {
        let s1 = MenuBackgroundTarget::Skin {
            skin_key: "A".into(),
            fallback_texture: "Menu/menu-background-1".into(),
        };
        let s2 = MenuBackgroundTarget::Skin {
            skin_key: "A".into(),
            fallback_texture: "Menu/menu-background-2".into(),
        };
        let s3 = MenuBackgroundTarget::Skin {
            skin_key: "B".into(),
            fallback_texture: "Menu/menu-background-1".into(),
        };
        assert!(s1.is_equivalent(&s2));
        assert!(!s1.is_equivalent(&s3));

        let b1 = MenuBackgroundTarget::Beatmap {
            set: 1,
            file: "a.jpg".into(),
            fallback_texture: "Menu/menu-background-1".into(),
        };
        let b2 = MenuBackgroundTarget::Beatmap {
            set: 1,
            file: "a.jpg".into(),
            fallback_texture: "Menu/menu-background-2".into(),
        };
        let b3 = MenuBackgroundTarget::Beatmap {
            set: 2,
            file: "b.jpg".into(),
            fallback_texture: "Menu/menu-background-1".into(),
        };
        assert!(b1.is_equivalent(&b2));
        assert!(!b1.is_equivalent(&b3));

        // Default backgrounds are never equivalent (so Next() cycles them)
        let d1 = MenuBackgroundTarget::Default {
            texture: "Menu/menu-background-1".into(),
        };
        let d2 = MenuBackgroundTarget::Default {
            texture: "Menu/menu-background-1".into(),
        };
        assert!(!d1.is_equivalent(&d2));
    }

    #[test]
    fn default_fade_draws_new_behind_and_fades_old_over_800ms_out_quint() {
        let mut fade = DefaultFade::default();
        assert_eq!(fade.show_new(), 0);
        assert_eq!(fade.layers().collect::<Vec<_>>(), [(0, 1.0)]);

        assert_eq!(fade.show_new(), 1);
        // At dt = 0: slot 1 (new) is behind at 1.0, slot 0 (old) is on top at 1.0
        assert_eq!(fade.layers().collect::<Vec<_>>(), [(1, 1.0), (0, 1.0)]);

        fade.advance(400.0);
        let layers = fade.layers().collect::<Vec<_>>();
        assert_eq!(layers[0], (1, 1.0));
        let expected_alpha = (1.0 - Easing::OutQuint.apply(0.5)) as f32;
        assert!((layers[1].1 - expected_alpha).abs() < 1e-6);

        fade.advance(400.0);
        assert_eq!(fade.layers().collect::<Vec<_>>(), [(1, 1.0), (0, 0.0)]);
        fade.advance(1.0);
        assert_eq!(fade.layers().collect::<Vec<_>>(), [(1, 1.0)]);
        assert!(fade.is_idle(0));
    }

    #[test]
    fn pending_next_waits_500ms_and_can_be_cancelled() {
        let mut pending = PendingNext::default();
        let target = MenuBackgroundTarget::Beatmap {
            set: 1,
            file: "bg.jpg".into(),
            fallback_texture: "Menu/menu-background-1".into(),
        };
        pending.schedule(target.clone(), NEXT_DELAY_MS);
        assert!(pending.advance(499.0).is_none());
        assert_eq!(pending.advance(1.0), Some(target));
        assert!(pending.advance(100.0).is_none());
    }
}
