//! The player's own settings, kept in our own file (`%APPDATA%\osu-rs\settings.json`, or the file named by the
//! `OSU_RS_SETTINGS` environment variable). lazer's folder is never written.
//!
//! The first time there is no file, the settings are seeded from the user's lazer settings (`framework.ini`,
//! `game.ini` and the skin list of lazer's database or `reference/library/skins.json`, read only, and only the keys named in [`seed_from_lazer`]).
//!
//! The hit keys then come from the user's osu! stable config (`keyOsuLeft`, `keyOsuRight`; read only, `key` lines
//! only, see [`crate::keys`]), and once more for a file written before schema 2.
//!
//! The panel ([`crate::options`]) changes the copy kept here with [`update`]; the window owner applies it
//! (`Settings::apply_to_args` for the next play, `App::apply_settings` for the play that is up).

use crate::args::Args;
use crate::sounds::AudioSettings;
use serde_json::{json, Value};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU16, AtomicU32, AtomicU64, AtomicU8, Ordering};
use std::sync::{Mutex, OnceLock};

/// What limits the frame rate.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum FrameLimit {
    Unlimited,
    /// The frame-rate cap in frames per second.
    Fps(u32),
    /// The display's refresh (needs the swap chain's FIFO mode; chosen when the window opens).
    VSync,
}

impl FrameLimit {
    pub const CHOICES: [FrameLimit; 5] = [FrameLimit::Unlimited, FrameLimit::Fps(240), FrameLimit::Fps(480), FrameLimit::Fps(1000), FrameLimit::VSync];

    pub fn label(self) -> String {
        match self {
            FrameLimit::Unlimited => "Unlimited".into(),
            FrameLimit::Fps(n) => format!("{n} fps"),
            FrameLimit::VSync => "VSync".into(),
        }
    }

    fn to_json(self) -> Value {
        match self {
            FrameLimit::Unlimited => json!("unlimited"),
            FrameLimit::Fps(n) => json!(n),
            FrameLimit::VSync => json!("vsync"),
        }
    }

    fn from_json(v: &Value) -> Option<Self> {
        match v {
            Value::String(s) if s.eq_ignore_ascii_case("unlimited") => Some(FrameLimit::Unlimited),
            Value::String(s) if s.eq_ignore_ascii_case("vsync") => Some(FrameLimit::VSync),
            Value::Number(n) => n.as_u64().filter(|n| (30..=10_000).contains(n)).map(|n| FrameLimit::Fps(n as u32)),
            _ => None,
        }
    }

    fn bits(self) -> u64 {
        match self {
            FrameLimit::Unlimited => FRAME_LIMIT_UNLIMITED,
            FrameLimit::VSync => FRAME_LIMIT_VSYNC,
            FrameLimit::Fps(n) => FRAME_LIMIT_FPS_TAG | u64::from(n),
        }
    }

    fn from_bits(b: u64) -> Self {
        if b == FRAME_LIMIT_VSYNC {
            FrameLimit::VSync
        } else if (b & FRAME_LIMIT_FPS_TAG) != 0 {
            FrameLimit::Fps(b as u32)
        } else {
            FrameLimit::Unlimited
        }
    }
}

const FRAME_LIMIT_UNLIMITED: u64 = 0;
const FRAME_LIMIT_VSYNC: u64 = 1;
const FRAME_LIMIT_FPS_TAG: u64 = 1 << 32;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DisplayMode {
    Windowed,
    /// A window with no border over the whole screen.
    Borderless,
    /// Exclusive fullscreen (the display's mode is switched to the window's size).
    Fullscreen,
}

impl DisplayMode {
    pub const CHOICES: [DisplayMode; 3] = [DisplayMode::Windowed, DisplayMode::Borderless, DisplayMode::Fullscreen];

    pub fn label(self) -> &'static str {
        match self {
            DisplayMode::Windowed => "Windowed",
            DisplayMode::Borderless => "Borderless",
            DisplayMode::Fullscreen => "Fullscreen",
        }
    }

    fn name(self) -> &'static str {
        match self {
            DisplayMode::Windowed => "windowed",
            DisplayMode::Borderless => "borderless",
            DisplayMode::Fullscreen => "fullscreen",
        }
    }

    fn from_name(s: &str) -> Option<Self> {
        Self::CHOICES.into_iter().find(|m| m.name().eq_ignore_ascii_case(s))
    }

    fn bits(self) -> u8 {
        match self {
            DisplayMode::Windowed => 0,
            DisplayMode::Borderless => 1,
            DisplayMode::Fullscreen => 2,
        }
    }

    fn from_bits(b: u8) -> Self {
        match b {
            0 => DisplayMode::Windowed,
            1 => DisplayMode::Borderless,
            _ => DisplayMode::Fullscreen,
        }
    }
}

/// Where the screens, HUD and transitions come from (docs/LAZER-PORT.md, "Three separate choices").
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Presentation {
    /// lazer's rules (the default).
    #[default]
    Lazer,
    /// What was copied from stable earlier: the intro background curve, the results layout and timing, the legacy HUD
    /// positions, the pause and fail screens.
    Stable,
}

/// Which input rules apply: Esc, retry and the key bindings.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Controls {
    /// lazer's default bindings and back rules (the default).
    #[default]
    Lazer,
    /// The user's osu! stable bindings and stable's Esc.
    Stable,
}

macro_rules! lazer_or_stable {
    ($t:ident) => {
        impl $t {
            pub const CHOICES: [$t; 2] = [$t::Lazer, $t::Stable];

            pub fn label(self) -> &'static str {
                match self {
                    $t::Lazer => "Lazer",
                    $t::Stable => "Stable",
                }
            }

            fn name(self) -> &'static str {
                match self {
                    $t::Lazer => "lazer",
                    $t::Stable => "stable",
                }
            }

            fn from_name(s: &str) -> Option<Self> {
                Self::CHOICES.into_iter().find(|m| m.name().eq_ignore_ascii_case(s))
            }

            fn from_bits(b: u8) -> Self {
                if b == 1 { $t::Stable } else { $t::Lazer }
            }

            fn bits(self) -> u8 {
                u8::from(self == $t::Stable)
            }
        }
    };
}
lazer_or_stable!(Presentation);
lazer_or_stable!(Controls);

/// The file format's version. 2: the hit keys were taken from the user's osu! stable once (see [`load_from`]).
pub const SCHEMA: u64 = 2;

/// A physical key: its hardware scan code (the numbers `rawinput` reports) and the label shown for it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct KeyBinding {
    pub scan: u16,
    pub label: String,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Settings {
    /// Notes are this many ms later than the music (lazer: `AudioOffset`).
    pub offset_ms: f64,
    pub master: f32,
    pub music: f32,
    /// lazer: `OsuSetting.HitsoundVolume` (default 0.6): the volume of the gameplay mixer, the hit sounds of a play (`DrawableRuleset`). The
    /// loader's and the settings' "Hitsound" sliders and the volume overlay's fourth meter.
    pub hitsound: f32,
    /// lazer: `VolumeEffect` (`audio.VolumeSample`), the volume of every sample (the volume overlay's effects meter). Not in the options panel.
    pub sample: f32,
    /// A skin's name as in `skins.json`, or `argon`; `None`: no choice, the skin lazer has selected.
    pub skin: Option<String>,
    /// Gameplay cursor size, 1.0 = the skin's own size (lazer: `GameplayCursorSize`).
    pub cursor_size: f32,
    /// How dark the map's picture is behind the playfield: 1.0 is black (lazer: `DimLevel`).
    pub dim: f32,
    pub frame_limit: FrameLimit,
    pub key_left: KeyBinding,
    pub key_right: KeyBinding,
    pub exclusive_audio: bool,
    /// Selected audio output device endpoint ID (`None` = system default).
    pub output_device: Option<String>,
    /// The UI language's culture code (lazer's `FrameworkSetting.Locale`, e.g. "de"; "en" is the default:
    /// lazers `Language` list's first member, the bindable default in `osu_lazer::lang`).
    pub language: String,
    pub raw_input: bool,
    /// The Windows key does nothing during gameplay (lazer: `OsuSetting.GameplayDisableWinKey`, default on).
    pub disable_win_key: bool,
    /// Confine the mouse cursor to the window (lazer: `OsuSetting.ConfineMouseMode` as an index: Never 0,
    /// DuringGameplay 1 (default), Always 2).
    pub confine_mouse: u8,
    /// Relative-mouse sensitivity, 0.1 to 10, default 1 (framework: `MouseHandler.Sensitivity`); applied only with
    /// high precision mouse on.
    pub sensitivity: f64,
    /// The mouse buttons do not hit in play; F10 flips it (lazer: `OsuSetting.MouseDisableButtons`, default off).
    pub disable_mouse_buttons: bool,
    pub display: DisplayMode,
    /// The glow behind each hit judgement (lazer: `HitLighting`, default on; stable: Graphics > Detail settings). osu-rs defaults it off
    /// (user decision 2026-12-09, docs/DECISIONS.md).
    pub hit_lighting: bool,
    /// Scale the gameplay cursor with circle size (lazer: `AutoCursorSize`, off by default).
    pub auto_cursor_size: bool,
    /// The background gets 30 % lighter in breaks (lazer: `LightenDuringBreaks`, default on).
    pub lighten_during_breaks: bool,
    /// Lazer or Stable screens (a file without the field: Lazer).
    pub presentation: Presentation,
    /// Lazer or Stable Esc and key bindings (a file without the field: Lazer).
    pub controls: Controls,
    /// With Presentation=Stable: the play uses stable's rules as lazer models them, the Classic mod (with lazer's default settings) added
    /// to the play's mods and the Classic score display. Off: Stable draws the play, the rules stay lazer's (default on).
    pub stable_rules: bool,
    /// Presentation=Lazer: song select hands over to lazer's player loader (holds about 2.3 s) before the play. Off: the play starts as soon
    /// as it is loaded (default on, as lazer). Instant restarts never go through the loader.
    pub show_loader: bool,
    /// osu-rs's own (user decision 2026-12-09): skip the intro, and make screen changes, song select, overlays, the
    /// player loader's wait and the results count-up instant. Gameplay is unchanged. Default off.
    pub fast_mode: bool,
    /// The main menu's and song select's cursor size, 1.0 = as drawn (lazer: `MenuCursorSize`, 0.5 to 2).
    pub menu_cursor_size: f32,
    /// lazer: `UIScale` (default 1, 0.8 to 1.6): the scaling container of the whole game (`osu_lazer::ui_scale`).
    pub ui_scale: f32,
    /// lazer: `Scaling` (`ScalingMode`: 0 Off, 1 Everything, 2 ExcludeOverlays, 3 Gameplay), `ScalingSizeX/Y` (0.2 to 1, default 0.8),
    /// `ScalingPositionX/Y` (0 to 1, default 0.5), `ScalingBackgroundDim` (0.5 to 1, default 0.9): `osu_lazer::screen_scaling`.
    pub scaling_mode: u8,
    pub scaling_size: [f32; 2],
    pub scaling_pos: [f32; 2],
    pub scaling_dim: f32,
    /// lazer: `AlwaysShowHoldForMenuButton` (default off): the HUD's hold-for-menu button stays visible.
    pub show_hold_button: bool,
    /// lazer: `OsuSetting.KeyOverlay` (lazer's default is off; osu-rs's is on, the player's choice): the HUD's key counter shows in every play, not only a replay.
    pub key_overlay: bool,
    /// lazer: `OsuSetting.ReplaySettingsOverlay` (default on): the replay's playback settings drawer shows; Ctrl+H toggles it.
    pub replay_overlay: bool,
    /// How long a hold-to-confirm button is held, in ms (lazer: `UIHoldActivationDelay`, default 200).
    pub hold_delay: f64,
    /// The "welcome" voice of the intro (lazer: `MenuVoice`, default on).
    pub menu_voice: bool,
    /// The themed osu! track plays at the menu (lazer: `MenuMusic`, default on); off: a random library beatmap.
    pub menu_music: bool,
    /// Always show the gameplay leaderboard (lazer: GameplayLeaderboard, default on).
    pub gameplay_leaderboard: bool,
    /// The star fountains at kiai time in play (lazer: `StarFountains`, default on).
    pub star_fountains: bool,
    /// Song select blurs the map's picture behind it (lazer: `SongSelectBackgroundBlur`; lazer's default is off, osu-rs always blurred it).
    pub song_select_blur: bool,
    /// lazer: `OsuSetting.ShowConvertedBeatmaps` (default on); song select's `FilterCriteria.AllowConvertedBeatmaps`
    pub show_converted_beatmaps: bool,
    /// Saved song select collection filter GUID (`""` for "All beatmaps"; lazer: `OsuConfigManager.cs` `OsuSetting.SongSelectCollectionFilter`).
    pub song_select_collection_filter: String,
    /// Saved song select minimum star difficulty filter (`0.0`..=`10.0`; lazer: `OsuConfigManager.cs` `OsuSetting.DisplayStarsMinimum`).
    pub display_stars_minimum: f64,
    /// Saved song select maximum star difficulty filter (`0.0`..=`10.1`, `10.1` = no limit; lazer: `OsuConfigManager.cs` `OsuSetting.DisplayStarsMaximum`).
    pub display_stars_maximum: f64,
    /// Saved song select sorting mode (lazer's `SortMode` ordinal, default Title = 10; lazer: `OsuConfigManager.cs` `OsuSetting.SongSelectSortingMode`).
    pub song_select_sorting_mode: u8,
    /// Saved song select group mode (lazer's `GroupMode` ordinal, default None = 0; lazer: `OsuConfigManager.cs` `OsuSetting.SongSelectGroupMode`).
    pub song_select_group_mode: u8,
    /// lazer: `ModSelectHotkeyStyle.Classic` (default `Sequential`): the mod select's hotkeys are stable's letters.
    pub mod_hotkeys_classic: bool,
    /// lazer: `ModSelectTextSearchStartsActive` (default on): the mod select's search box has the focus when it opens.
    pub mod_search_active: bool,
    /// The random button picks any beatmap, repeats allowed (lazer: `RandomSelectAlgorithm.Random`); off: never repeats until all were picked.
    pub true_random: bool,
    /// Scores show as stable's classic score (lazer: `OsuSetting.ScoreDisplayMode` is `ScoringMode.Classic`); off: `Standardised`, lazer's default.
    pub classic_score: bool,
    /// Whether the HUD shows during a play (lazer: `OsuSetting.HUDVisibilityMode`: 0 Never, 1 Hide during gameplay, 2 Always; default Always).
    pub hud_visibility: u8,
    /// The left-right spread of hit sounds (lazer: `PositionalHitsoundsLevel`); `None`: the value in lazer's own `game.ini`.
    pub positional: Option<f32>,
    /// The map's own hit sound files take part (lazer: `BeatmapHitsounds`); `None`: lazer's `game.ini`.
    pub beatmap_hitsounds: Option<bool>,
    /// The menu cursor turns while a button is held (lazer: `OsuSetting.CursorRotation`, default on).
    pub cursor_rotation: bool,
    /// The playfield's edges flash red when health is low, and the fail animation flashes (lazer: `FadePlayfieldWhenHealthLow`, default on).
    pub fade_playfield: bool,
    /// The map's own combo colours come before the skin's (lazer: `OsuSetting.BeatmapColours`, default on).
    pub beatmap_colours: bool,
    /// The map's own skin files (pictures, `[General]` and `[Colours]` of its `.osu`) come before the user's skin (lazer: `OsuSetting.BeatmapSkins`, default on).
    pub beatmap_skins: bool,
    /// Esc must be held to pause a play (lazer: `OsuSetting.AlwaysRequireHoldingForPause`, default off).
    pub require_hold: bool,
    /// Wheel does not adjust the volume during gameplay unless it is paused or Alt is held (lazer: `OsuSetting.MouseDisableWheel`, default off).
    pub mouse_disable_wheel: bool,
    /// lazer: `OsuRulesetSetting.SnakingInSliders` (default on).
    pub snaking_in: bool,
    /// lazer: `OsuRulesetSetting.SnakingOutSliders` (default on).
    pub snaking_out: bool,
    /// lazer: `OsuRulesetSetting.HitAnimations` (default on).
    pub hit_animations: bool,
    /// lazer: `OsuRulesetSetting.ShowCursorTrail` (default on).
    pub cursor_trail: bool,
    /// lazer: `OsuRulesetSetting.ShowCursorRipples` (default off).
    pub cursor_ripples: bool,
    /// lazer: `OsuSetting.IncreaseFirstObjectVisibility` (default on).
    pub first_object_vis: bool,
    /// lazer: `OsuSetting.ComboColourNormalisationAmount` (0 to 1, default 0.2).
    pub combo_norm: f32,
    /// The playfield's border (lazer: `OsuRulesetSetting.PlayfieldBorderStyle`): 0 None, 1 Corners, 2 Full.
    pub playfield_border: u8,
    /// The first combo break of a play always makes its sound (lazer: `AlwaysPlayFirstComboBreak`); `None`: lazer's `game.ini`.
    pub first_combo_break: Option<bool>,
    /// Titles, artists and the like show in their original (unicode) language (lazer: framework `ShowUnicode`, default off).
    pub show_unicode: bool,
    /// Look for a newer release when osu-rs starts, and download it in the background (lazer: always, for a deployed build; the
    /// switch is osu-rs's). Off: no web request at all. Default on.
    pub check_updates: bool,
    /// Say once at startup, in one line, when the PC is set up in a way that hurts osu! (Bluetooth sound, integrated GPU, battery). Default on.
    pub startup_tips: bool,
    /// The one-time "exclusive fullscreen gives the most frames" tip has been shown (osu-rs's own). Default off.
    pub fullscreen_tip_seen: bool,
    /// "Browse skins" opens the skin site in a panel inside the game (WebView2); off opens the system browser. Default on.
    pub skin_browser: bool,
    /// The release stream (lazer: `OsuSetting.ReleaseStream`): `true` also offers the `-beta` releases, `false` only the others.
    pub release_beta: bool,
    /// lazer: `OsuSetting.ScreenshotFormat`: `true` saves PNG, `false` JPG (lazer's default, quality 92).
    pub screenshot_png: bool,
    /// Include the menu cursor in captures (lazer: ScreenshotCaptureMenuCursor, default off).
    pub screenshot_cursor: bool,
    /// osu-rs's own: the stats overlay (Ctrl+F11) as an index: 0 detail rows beside the playfield (default), 1 lazer's FPS box with the rows on hover.
    pub stats_style: u8,
    /// osu-rs's own: the white flash ending the Triangles intro as an index: Full (lazer) 0, Dimmed 1 (default, a quarter as bright), Off 2.
    pub intro_flash: u8,
    /// lazer: `OsuSetting.IntroSequence` as an index: Circles 0, Welcome 1, Triangles 2 (default), Random 3.
    pub intro_sequence: u8,
    /// lazer: `OsuSetting.MenuBackgroundSource` as an index: Skin 0 (default), Beatmap 1, BeatmapWithStoryboard 2 (read as Beatmap).
    pub background_source: u8,
    /// lazer: `OsuSetting.SeasonalBackgroundMode` as an index: Always 0, Sometimes 1 (default), Never 2.
    pub seasonal: u8,
    /// The toolbar clock shows 24-hour time (lazer: `Prefer24HourTime`, whose default follows the system culture; osu-rs starts with 24 hours).
    pub prefer_24_hour: bool,
    /// The toolbar clock's look: the `ToolbarClockDisplayMode` name (lazer: `ToolbarClockDisplayMode`, default `Full`).
    pub clock_mode: String,
    /// The beatmap listing may search a beatmap mirror and download maps (osu-rs only; lazer logs in instead). Off: osu-rs makes no network request.
    pub online_downloads: bool,
    /// The mirror's base URL (osu-rs only): change it in the file when the default mirror goes down.
    pub mirror_url: String,
    /// lazer: `OsuSetting.ShowFpsDisplay` (default off): the FPS counter in the bottom right corner.
    pub show_fps: bool,
    /// lazer: `FrameworkSetting.HardwareVideoDecoder` (default on, `Any`): video playback is out of scope, so this
    /// is stored and changes nothing.
    pub hw_video: bool,
    /// lazer: `FrameworkSetting.WindowedSize` (default 1366x768): the window's size in Windowed mode.
    pub windowed_size: [u32; 2],
    /// lazer: `FrameworkSetting.SizeFullscreen` (default the `9999x9999` sentinel, "Default"): the display mode
    /// in Fullscreen.
    pub fullscreen_size: [u32; 2],
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            offset_ms: 0.0,
            // lazer: OsuGame.GetFrameworkConfigDefaults overrides the framework's VolumeUniversal, VolumeMusic and
            // VolumeEffect defaults (1.0 in FrameworkConfigManager) with 0.6; OsuConfigManager defaults HitsoundVolume to 0.6.
            master: 0.6,
            music: 0.6,
            hitsound: 0.6,
            sample: 0.6,
            skin: None,
            cursor_size: 1.0,
            dim: 1.0,
            frame_limit: FrameLimit::Fps(1000), // user decision 2026-12-07 (lazer: 2x refresh)
            key_left: KeyBinding { scan: 0x2C, label: "Z".into() },
            key_right: KeyBinding { scan: 0x2D, label: "X".into() },
            exclusive_audio: false,
            output_device: None,
            language: "en".into(),
            raw_input: true,
            disable_win_key: true,
            confine_mouse: 1,
            sensitivity: 1.0,
            disable_mouse_buttons: false,
            // Like the real osu!: the whole screen, no border.
            // Exclusive, as stable: the frame skips the desktop compositor (PresentMon 2026-12-05, Vulkan, 280 Hz:
            // 0.27 ms present to display, against 7.8 ms borderless).
            display: DisplayMode::Fullscreen,
            hit_lighting: false,
            auto_cursor_size: false,
            lighten_during_breaks: true,
            presentation: Presentation::Lazer,
            controls: Controls::Lazer,
            stable_rules: true,
            show_loader: true,
            fast_mode: false,
            menu_cursor_size: 1.0,
            hold_delay: 200.0,
            ui_scale: 1.0,
            scaling_mode: 0,
            scaling_size: [0.8, 0.8],
            scaling_pos: [0.5, 0.5],
            scaling_dim: 0.9,
            show_hold_button: false,
            key_overlay: true,
            replay_overlay: true,
            menu_voice: true,
            menu_music: true,
            gameplay_leaderboard: true,
            star_fountains: true,
            song_select_blur: false,
            show_converted_beatmaps: true,
            song_select_collection_filter: String::new(),
            display_stars_minimum: 0.0,
            display_stars_maximum: 10.1,
            song_select_sorting_mode: 10,
            song_select_group_mode: 0,
            true_random: false,
            mod_hotkeys_classic: false,
            mod_search_active: true,
            classic_score: false,
            hud_visibility: 2,
            cursor_rotation: true,
            fade_playfield: true,
            snaking_in: true,
            snaking_out: true,
            hit_animations: true,
            cursor_trail: true,
            cursor_ripples: false,
            first_object_vis: true,
            combo_norm: 0.2,
            playfield_border: 0,
            require_hold: false,
            mouse_disable_wheel: false,
            beatmap_colours: true,
            beatmap_skins: true,
            positional: None,
            beatmap_hitsounds: None,
            first_combo_break: None,
            show_unicode: false,
            prefer_24_hour: system_prefers_24_hour(),
            check_updates: true,
            startup_tips: true,
            fullscreen_tip_seen: false,
            skin_browser: true,
            release_beta: true,
            screenshot_png: false,
            screenshot_cursor: false,
            intro_sequence: 2,
            intro_flash: 1,
            stats_style: 0,
            background_source: 0,
            seasonal: 1,
            clock_mode: "Full".into(),
            online_downloads: false,
            mirror_url: osu_mirror::DEFAULT_BASE_URL.into(),
            show_fps: false,
            hw_video: true,
            windowed_size: [1366, 768],
            fullscreen_size: [9999, 9999],
        }
    }
}

fn clamp(v: f64, lo: f64, hi: f64) -> f64 {
    if v.is_finite() {
        v.clamp(lo, hi)
    } else {
        lo
    }
}

impl Settings {
    /// The screen scaling settings as `osu_lazer::screen_scaling` takes them.
    pub fn scaling_config(&self) -> osu_lazer::screen_scaling::Config {
        osu_lazer::screen_scaling::Config {
            mode: osu_lazer::screen_scaling::ScalingMode::from_index(self.scaling_mode as usize),
            size: self.scaling_size,
            pos: self.scaling_pos,
            dim: self.scaling_dim,
        }
    }

    /// The file's content as JSON.
    pub fn to_json(&self) -> Value {
        json!({
            "schema": SCHEMA,
            "offset_ms": self.offset_ms,
            "volume_master": self.master,
            "volume_music": self.music,
            "volume_hitsound": self.hitsound,
            "volume_sample": self.sample,
            "skin": self.skin,
            "cursor_size": self.cursor_size,
            "background_dim": self.dim,
            "frame_limit": self.frame_limit.to_json(),
            "key_left": { "scan": self.key_left.scan, "label": self.key_left.label },
            "key_right": { "scan": self.key_right.scan, "label": self.key_right.label },
            "exclusive_audio": self.exclusive_audio,
            "output_device": self.output_device,
            "language": self.language,
            "raw_input": self.raw_input,
            "gameplay_disable_windows_key": self.disable_win_key,
            "confine_mouse_mode": name_at(&["Never", "DuringGameplay", "Always"], self.confine_mouse),
            "cursor_sensitivity": self.sensitivity,
            "mouse_disable_buttons": self.disable_mouse_buttons,
            "display_mode": self.display.name(),
            "hit_lighting": self.hit_lighting,
            "auto_cursor_size": self.auto_cursor_size,
            "lighten_during_breaks": self.lighten_during_breaks,
            "presentation": self.presentation.name(),
            "controls": self.controls.name(),
            "stable_rules": self.stable_rules,
            "show_player_loader": self.show_loader,
            "fast_mode": self.fast_mode,
            "menu_cursor_size": self.menu_cursor_size,
            "ui_hold_activation_delay": self.hold_delay,
            "ui_scale": self.ui_scale,
            "screen_scaling": SCALING_NAMES[self.scaling_mode.min(3) as usize],
            "scaling_size_x": self.scaling_size[0],
            "scaling_size_y": self.scaling_size[1],
            "scaling_position_x": self.scaling_pos[0],
            "scaling_position_y": self.scaling_pos[1],
            "scaling_background_dim": self.scaling_dim,
            "always_show_hold_for_menu_button": self.show_hold_button,
            "key_overlay": self.key_overlay,
            "replay_settings_overlay": self.replay_overlay,
            "menu_voice": self.menu_voice,
            "menu_music": self.menu_music,
            "gameplay_leaderboard": self.gameplay_leaderboard,
            "star_fountains": self.star_fountains,
            "song_select_background_blur": self.song_select_blur,
            "show_converted_beatmaps": self.show_converted_beatmaps,
            "song_select_collection_filter": self.song_select_collection_filter,
            "display_stars_minimum": self.display_stars_minimum,
            "display_stars_maximum": self.display_stars_maximum,
            "song_select_sorting_mode": self.song_select_sorting_mode,
            "song_select_group_mode": self.song_select_group_mode,
            "random_select_true_random": self.true_random,
            "mod_select_hotkeys_classic": self.mod_hotkeys_classic,
            "mod_select_text_search_starts_active": self.mod_search_active,
            // lazer: game.ini's ScoreDisplayMode, the `ScoringMode` name
            "score_display_mode": if self.classic_score { "Classic" } else { "Standardised" },
            // lazer: game.ini's HUDVisibilityMode, the enum name
            "hud_visibility_mode": HUD_VISIBILITY_NAMES[self.hud_visibility.min(2) as usize],
            "cursor_rotation": self.cursor_rotation,
            "always_require_holding_for_pause": self.require_hold,
            "mouse_disable_wheel": self.mouse_disable_wheel,
            "beatmap_colours": self.beatmap_colours,
            "beatmap_skins": self.beatmap_skins,
            "fade_playfield_when_health_low": self.fade_playfield,
            "snaking_in_sliders": self.snaking_in,
            "snaking_out_sliders": self.snaking_out,
            "hit_animations": self.hit_animations,
            "show_cursor_trail": self.cursor_trail,
            "show_cursor_ripples": self.cursor_ripples,
            "increase_first_object_visibility": self.first_object_vis,
            "combo_colour_normalisation": self.combo_norm,
            "playfield_border_style": PLAYFIELD_BORDER_NAMES[self.playfield_border.min(2) as usize],
            "positional_hitsounds_level": self.positional,
            "beatmap_hitsounds": self.beatmap_hitsounds,
            "always_play_first_combo_break": self.first_combo_break,
            "show_unicode": self.show_unicode,
            "prefer_24_hour_time": self.prefer_24_hour,
            "check_for_updates": self.check_updates,
            "startup_tips": self.startup_tips,
            "fullscreen_tip_seen": self.fullscreen_tip_seen,
            "skin_browser": self.skin_browser,
            "release_stream": if self.release_beta { "Beta" } else { "Release" },
            "screenshot_format": if self.screenshot_png { "Png" } else { "Jpg" },
            "screenshot_cursor": self.screenshot_cursor,
            "stats_overlay_style": name_at(&["Beside", "FpsBox"], self.stats_style),
            "intro_flash": name_at(&["Full", "Dimmed", "Off"], self.intro_flash),
            "intro_sequence": name_at(&["Circles", "Welcome", "Triangles", "Random"], self.intro_sequence),
            "menu_background_source": name_at(&["Skin", "Beatmap", "BeatmapWithStoryboard"], self.background_source),
            "seasonal_background_mode": name_at(&["Always", "Sometimes", "Never"], self.seasonal),
            "toolbar_clock_display_mode": self.clock_mode,
            "online_downloads": self.online_downloads,
            "mirror_url": self.mirror_url,
            "show_fps": self.show_fps,
            "use_hardware_acceleration": self.hw_video,
            "windowed_size": self.windowed_size,
            "size_fullscreen": self.fullscreen_size,
        })
    }

    /// Settings from JSON; a missing or unusable value keeps `base`'s.
    pub fn from_json(v: &Value, base: &Settings) -> Settings {
        let mut s = base.clone();
        let f = |k: &str| v.get(k).and_then(Value::as_f64);
        if let Some(x) = f("offset_ms") {
            s.offset_ms = clamp(x, -500.0, 500.0);
        }
        if let Some(x) = f("volume_master") {
            s.master = clamp(x, 0.0, 1.0) as f32;
        }
        if let Some(x) = f("volume_music") {
            s.music = clamp(x, 0.0, 1.0) as f32;
        }
        // `volume_effects` is the key of the files from before the hitsound volume had its own name: it meant the hit sounds
        if let Some(x) = f("volume_hitsound").or_else(|| f("volume_effects")) {
            s.hitsound = clamp(x, 0.0, 1.0) as f32;
        }
        if let Some(x) = f("volume_sample") {
            s.sample = clamp(x, 0.0, 1.0) as f32;
        }
        if let Some(k) = v.get("skin") {
            s.skin = k.as_str().filter(|n| !n.is_empty()).map(str::to_string);
        }
        if let Some(x) = f("cursor_size") {
            s.cursor_size = clamp(x, 0.1, 2.0) as f32;
        }
        if let Some(x) = f("background_dim") {
            s.dim = clamp(x, 0.0, 1.0) as f32;
        }
        if let Some(l) = v.get("frame_limit").and_then(FrameLimit::from_json) {
            s.frame_limit = l;
        }
        let key = |k: &str| {
            let o = v.get(k)?;
            let scan = o.get("scan")?.as_u64().filter(|n| (1..=0xFF).contains(n) || *n == u64::from(osu_lazer::settings::model::KeyChoice::UNBOUND_SCAN))? as u16;
            let label = o.get("label")?.as_str()?.to_string();
            Some(KeyBinding { scan, label })
        };
        if let Some(k) = key("key_left") {
            s.key_left = k;
        }
        if let Some(k) = key("key_right") {
            s.key_right = k;
        }
        if let Some(b) = v.get("exclusive_audio").and_then(Value::as_bool) {
            s.exclusive_audio = b;
        }
        if let Some(d) = v.get("output_device").and_then(Value::as_str).filter(|s| !s.is_empty()) {
            s.output_device = Some(d.to_string());
        }
        if let Some(l) = v.get("language").and_then(Value::as_str).filter(|s| !s.is_empty()) {
            s.language = l.to_string();
        }
        if let Some(b) = v.get("raw_input").and_then(Value::as_bool) {
            s.raw_input = b;
        }
        if let Some(b) = v.get("gameplay_disable_windows_key").and_then(Value::as_bool) {
            s.disable_win_key = b;
        }
        if let Some(m) = v.get("confine_mouse_mode").and_then(Value::as_str) {
            s.confine_mouse = ["never", "duringgameplay", "always"].iter().position(|n| m.eq_ignore_ascii_case(n)).unwrap_or(usize::from(s.confine_mouse)) as u8;
        }
        if let Some(x) = f("cursor_sensitivity") {
            s.sensitivity = clamp(x, 0.1, 10.0);
        }
        if let Some(b) = v.get("mouse_disable_buttons").and_then(Value::as_bool) {
            s.disable_mouse_buttons = b;
        }
        if let Some(b) = v.get("auto_cursor_size").and_then(Value::as_bool) {
            s.auto_cursor_size = b;
        }
        if let Some(b) = v.get("hit_lighting").and_then(Value::as_bool) {
            s.hit_lighting = b;
        }
        if let Some(b) = v.get("lighten_during_breaks").and_then(Value::as_bool) {
            s.lighten_during_breaks = b;
        }
        if let Some(m) = v.get("presentation").and_then(Value::as_str).and_then(Presentation::from_name) {
            s.presentation = m;
        }
        if let Some(m) = v.get("controls").and_then(Value::as_str).and_then(Controls::from_name) {
            s.controls = m;
        }
        if let Some(b) = v.get("stable_rules").and_then(Value::as_bool) {
            s.stable_rules = b;
        }
        if let Some(b) = v.get("show_player_loader").and_then(Value::as_bool) {
            s.show_loader = b;
        }
        if let Some(b) = v.get("fast_mode").and_then(Value::as_bool) {
            s.fast_mode = b;
        }
        if let Some(x) = f("menu_cursor_size") {
            s.menu_cursor_size = clamp(x, 0.5, 2.0) as f32;
        }
        if let Some(x) = f("ui_scale") {
            s.ui_scale = clamp(x, 0.8, 1.6) as f32;
        }
        if let Some(m) = v.get("screen_scaling").and_then(Value::as_str) {
            s.scaling_mode = SCALING_NAMES.iter().position(|n| m.eq_ignore_ascii_case(n)).unwrap_or(0) as u8;
        }
        if let Some(x) = f("scaling_size_x") {
            s.scaling_size[0] = clamp(x, 0.2, 1.0) as f32;
        }
        if let Some(x) = f("scaling_size_y") {
            s.scaling_size[1] = clamp(x, 0.2, 1.0) as f32;
        }
        if let Some(x) = f("scaling_position_x") {
            s.scaling_pos[0] = clamp(x, 0.0, 1.0) as f32;
        }
        if let Some(x) = f("scaling_position_y") {
            s.scaling_pos[1] = clamp(x, 0.0, 1.0) as f32;
        }
        if let Some(x) = f("scaling_background_dim") {
            s.scaling_dim = clamp(x, 0.5, 1.0) as f32;
        }
        if let Some(b) = v.get("always_show_hold_for_menu_button").and_then(Value::as_bool) {
            s.show_hold_button = b;
        }
        if let Some(b) = v.get("key_overlay").and_then(Value::as_bool) {
            s.key_overlay = b;
        }
        if let Some(b) = v.get("replay_settings_overlay").and_then(Value::as_bool) {
            s.replay_overlay = b;
        }
        if let Some(x) = f("ui_hold_activation_delay") {
            s.hold_delay = clamp(x, 0.0, 500.0);
        }
        let flag = |k: &str| v.get(k).and_then(Value::as_bool);
        if let Some(b) = flag("menu_voice") {
            s.menu_voice = b;
        }
        if let Some(b) = flag("gameplay_leaderboard") {
            s.gameplay_leaderboard = b;
        }
        if let Some(b) = flag("menu_music") {
            s.menu_music = b;
        }
        if let Some(b) = flag("star_fountains") {
            s.star_fountains = b;
        }
        if let Some(b) = flag("show_unicode") {
            s.show_unicode = b;
        }
        if let Some(b) = flag("prefer_24_hour_time") {
            s.prefer_24_hour = b;
        }
        if let Some(m) = v.get("toolbar_clock_display_mode").and_then(Value::as_str).and_then(osu_lazer::toolbar::ClockDisplayMode::from_name) {
            s.clock_mode = m.name().to_string();
        }
        if let Some(b) = flag("online_downloads") {
            s.online_downloads = b;
        }
        if let Some(u) = v.get("mirror_url").and_then(Value::as_str).map(str::trim).filter(|u| !u.is_empty()) {
            s.mirror_url = u.to_string();
        }
        if let Some(b) = flag("song_select_background_blur") {
            s.song_select_blur = b;
        }
        if let Some(b) = flag("show_converted_beatmaps") {
            s.show_converted_beatmaps = b;
        }
        if let Some(c) = v.get("song_select_collection_filter").and_then(Value::as_str) {
            s.song_select_collection_filter = c.to_string();
        }
        if let Some(m) = v.get("display_stars_minimum").and_then(Value::as_f64).filter(|v| v.is_finite()) {
            s.display_stars_minimum = (m.clamp(0.0, 10.0) * 10.0).round() / 10.0;
        }
        if let Some(m) = v.get("display_stars_maximum").and_then(Value::as_f64).filter(|v| v.is_finite()) {
            s.display_stars_maximum = (m.clamp(0.1, 10.1) * 10.0).round() / 10.0;
        }
        if let Some(m) = v.get("song_select_sorting_mode").and_then(Value::as_u64) {
            s.song_select_sorting_mode = m.min(10) as u8;
        }
        if let Some(m) = v.get("song_select_group_mode").and_then(Value::as_u64) {
            s.song_select_group_mode = m.min(16) as u8;
        }
        if let Some(b) = flag("mod_select_hotkeys_classic") {
            s.mod_hotkeys_classic = b;
        }
        if let Some(b) = flag("mod_select_text_search_starts_active") {
            s.mod_search_active = b;
        }
        if let Some(b) = flag("random_select_true_random") {
            s.true_random = b;
        }
        if let Some(b) = flag("beatmap_colours") {
            s.beatmap_colours = b;
        }
        if let Some(b) = flag("beatmap_skins") {
            s.beatmap_skins = b;
        }
        if let Some(b) = flag("always_require_holding_for_pause") {
            s.require_hold = b;
        }
        if let Some(b) = flag("mouse_disable_wheel") {
            s.mouse_disable_wheel = b;
        }
        if let Some(b) = flag("cursor_rotation") {
            s.cursor_rotation = b;
        }
        if let Some(b) = flag("fade_playfield_when_health_low") {
            s.fade_playfield = b;
        }
        if let Some(b) = flag("snaking_in_sliders") {
            s.snaking_in = b;
        }
        if let Some(b) = flag("snaking_out_sliders") {
            s.snaking_out = b;
        }
        if let Some(b) = flag("hit_animations") {
            s.hit_animations = b;
        }
        if let Some(b) = flag("show_cursor_trail") {
            s.cursor_trail = b;
        }
        if let Some(b) = flag("show_cursor_ripples") {
            s.cursor_ripples = b;
        }
        if let Some(b) = flag("increase_first_object_visibility") {
            s.first_object_vis = b;
        }
        if let Some(n) = v.get("combo_colour_normalisation").and_then(Value::as_f64) {
            s.combo_norm = (n as f32).clamp(0.0, 1.0);
        }
        if let Some(m) = v.get("playfield_border_style").and_then(Value::as_str) {
            s.playfield_border = ["none", "corners", "full"].iter().position(|n| m.eq_ignore_ascii_case(n)).unwrap_or(0) as u8;
        }
        if let Some(m) = v.get("score_display_mode").and_then(Value::as_str) {
            s.classic_score = m.eq_ignore_ascii_case("Classic");
        }
        if let Some(m) = v.get("hud_visibility_mode").and_then(Value::as_str) {
            s.hud_visibility = HUD_VISIBILITY_NAMES.iter().position(|n| m.eq_ignore_ascii_case(n)).unwrap_or(2) as u8;
        }
        if v.get("positional_hitsounds_level").is_some() {
            s.positional = f("positional_hitsounds_level").map(|x| clamp(x, 0.0, 1.0) as f32);
        }
        if v.get("beatmap_hitsounds").is_some() {
            s.beatmap_hitsounds = flag("beatmap_hitsounds");
        }
        if v.get("always_play_first_combo_break").is_some() {
            s.first_combo_break = flag("always_play_first_combo_break");
        }
        if let Some(m) = v.get("display_mode").and_then(Value::as_str).and_then(DisplayMode::from_name) {
            s.display = m;
        }
        if let Some(b) = flag("check_for_updates") {
            s.check_updates = b;
        }
        if let Some(b) = flag("startup_tips") {
            s.startup_tips = b;
        }
        if let Some(b) = flag("fullscreen_tip_seen") {
            s.fullscreen_tip_seen = b;
        }
        if let Some(b) = flag("skin_browser") {
            s.skin_browser = b;
        }
        if let Some(r) = v.get("release_stream").and_then(Value::as_str) {
            s.release_beta = !r.eq_ignore_ascii_case("release");
        }
        let pick = |key: &str, names: &[&str]| {
            let r = v.get(key).and_then(Value::as_str)?;
            names.iter().position(|n| n.eq_ignore_ascii_case(r)).map(|i| i as u8)
        };
        if let Some(b) = flag("screenshot_cursor") {
            s.screenshot_cursor = b;
        }
        if let Some(i) = pick("screenshot_format", &["Jpg", "Png"]) {
            s.screenshot_png = i == 1;
        }
        if let Some(i) = pick("stats_overlay_style", &["Beside", "FpsBox"]) {
            s.stats_style = i;
        }
        if let Some(i) = pick("intro_flash", &["Full", "Dimmed", "Off"]) {
            s.intro_flash = i;
        }
        if let Some(i) = pick("intro_sequence", &["Circles", "Welcome", "Triangles", "Random"]) {
            s.intro_sequence = i;
        }
        if let Some(i) = pick("menu_background_source", &["Skin", "Beatmap", "BeatmapWithStoryboard"]) {
            s.background_source = i;
        }
        if let Some(i) = pick("seasonal_background_mode", &["Always", "Sometimes", "Never"]) {
            s.seasonal = i;
        }
        if let Some(b) = flag("show_fps") {
            s.show_fps = b;
        }
        if let Some(b) = flag("use_hardware_acceleration") {
            s.hw_video = b;
        }
        let size2 = |k: &str| -> Option<[u32; 2]> {
            let a = v.get(k)?.as_array()?;
            if a.len() != 2 {
                return None;
            }
            let w = a[0].as_u64()?;
            let h = a[1].as_u64()?;
            if (16..=16384).contains(&w) && (16..=16384).contains(&h) {
                Some([w as u32, h as u32])
            } else {
                None
            }
        };
        if let Some(sz) = size2("windowed_size") {
            s.windowed_size = sz;
        }
        if let Some(sz) = size2("size_fullscreen") {
            s.fullscreen_size = sz;
        }
        s
    }

    /// What `fps_cap` of the play's arguments is for this frame limit.
    pub fn fps_cap(&self) -> Option<f64> {
        match self.frame_limit {
            FrameLimit::Fps(n) => Some(f64::from(n)),
            _ => None,
        }
    }

    /// The command line wins: a setting only fills in what the command line left at its default.
    pub fn apply_to_args(&self, a: &mut Args) {
        // The settings' offset is the global offset (seeded from lazer's), not the per-run `--offset`.
        a.global_offset = Some(self.offset_ms);
        a.volume = a.volume.or(Some(self.master));
        a.music_volume = a.music_volume.or(Some(self.music));
        // `--effects-volume` stays both volumes for the run, as before; the settings keep them apart (lazer: HitsoundVolume, VolumeEffect)
        a.hitsound_volume = a.hitsound_volume.or(a.effects_volume).or(Some(self.hitsound));
        a.effects_volume = a.effects_volume.or(Some(self.sample));
        if a.fps_cap.is_none() {
            a.fps_cap = self.fps_cap();
        }
        if a.skin.is_none() {
            a.skin = self.skin.clone();
        }
        a.exclusive_in_play |= self.exclusive_audio;
        // `raw_input` (high precision mouse) is deliberately not folded in: the raw thread also stamps the
        // keyboard hit buttons, so it runs for every live play (unless `--no-raw-input` was given, a replay
        // is watched, or it failed to start) and the play owns the mouse by the live high-precision setting
        // instead (see `App::sync_raw_mode`).
    }
}

// ---- seeding from lazer ----------------------------------------------------------------------------------------

fn ini_value<'a>(text: &'a str, key: &str) -> Option<&'a str> {
    text.lines().find_map(|l| {
        let (k, v) = l.split_once('=')?;
        (k.trim() == key).then(|| v.trim())
    })
}

/// The selected skin's name in lazer's database in `dir` (read only), else in `skins.json`, if either is there.
fn lazer_skin_name(dir: &Path) -> Option<String> {
    let index = crate::lazer_db::skin_index_in(Some(dir)).ok()?;
    index.selected().map(|s| s.name.clone())
}

/// Our settings with the values lazer has for them. Reads only these keys: `VolumeUniversal`, `VolumeMusic`,
/// `VolumeEffect`, `HitsoundVolume` (through [`AudioSettings`]), `FrameSync`, `WindowMode` (framework.ini),
/// `AudioOffset`, `GameplayCursorSize`, `DimLevel`, `HitLighting`, `LightenDuringBreaks`, `GameplayDisableWinKey`,
/// `ConfineMouseMode` (game.ini) and the selected skin's name.
pub fn seed_from_lazer(dir: &Path, skin: Option<String>) -> Settings {
    // game.ini holds a login token: only the keys below are streamed out of it (osu-library's allowlisted reader), never the file
    let mut framework_keys = AudioSettings::FRAMEWORK_KEYS.to_vec();
    framework_keys.extend(["FrameSync", "WindowMode", "WindowedSize", "SizeFullscreen", "HardwareVideoDecoder"]);
    let mut game_keys = AudioSettings::GAME_KEYS.to_vec();
    game_keys.extend(["AudioOffset", "GameplayCursorSize", "DimLevel", "HitLighting", "LightenDuringBreaks", "ShowFpsDisplay", "GameplayDisableWinKey", "ConfineMouseMode"]);
    let framework = osu_library::read_ini_allowlisted(&dir.join("framework.ini"), &framework_keys);
    let game = osu_library::read_ini_allowlisted(&dir.join("game.ini"), &game_keys);
    let a = AudioSettings::from_text(&framework, &game);
    // a volume lazer's files do not name keeps our default, lazer's own (`OsuGame.GetFrameworkConfigDefaults`: 0.6),
    // not `AudioSettings`' framework-only fallback of 1.0
    let d = Settings::default();
    let master = if ini_value(&framework, "VolumeUniversal").is_some() { a.master } else { d.master };
    let music = if ini_value(&framework, "VolumeMusic").is_some() { a.music } else { d.music };
    let mut s = Settings { master, music, hitsound: a.hitsound, skin, ..d };
    let num = |t: &str, k: &str| ini_value(t, k).and_then(|v| v.parse::<f64>().ok());
    if let Some(x) = num(&game, "AudioOffset") {
        s.offset_ms = clamp(x, -500.0, 500.0);
    }
    if let Some(x) = num(&game, "GameplayCursorSize") {
        s.cursor_size = clamp(x, 0.1, 2.0) as f32;
    }
    if let Some(x) = num(&game, "DimLevel") {
        s.dim = clamp(x, 0.0, 1.0) as f32;
    }
    if let Some(v) = ini_value(&game, "HitLighting") {
        s.hit_lighting = v.eq_ignore_ascii_case("true");
    }
    if let Some(v) = ini_value(&game, "LightenDuringBreaks") {
        s.lighten_during_breaks = v.eq_ignore_ascii_case("true");
    }
    if let Some(v) = ini_value(&game, "GameplayDisableWinKey") {
        s.disable_win_key = v.eq_ignore_ascii_case("true");
    }
    if let Some(v) = ini_value(&game, "ConfineMouseMode") {
        s.confine_mouse = if v.eq_ignore_ascii_case("Never") {
            0
        } else if v.eq_ignore_ascii_case("Always") {
            2
        } else {
            1
        };
    }
    match ini_value(&framework, "FrameSync") {
        // lazer: `VSync`, `Limit2x`, `Limit4x`, `Limit8x` (multiples of the refresh rate), `Unlimited`.
        Some("VSync") => s.frame_limit = FrameLimit::VSync,
        Some("Unlimited") => s.frame_limit = FrameLimit::Unlimited,
        Some(_) => s.frame_limit = FrameLimit::Fps(480),
        None => {}
    }
    match ini_value(&framework, "WindowMode") {
        Some("Fullscreen") => s.display = DisplayMode::Fullscreen,
        Some("Borderless") => s.display = DisplayMode::Borderless,
        Some("Windowed") => s.display = DisplayMode::Windowed,
        _ => {}
    }
    // lazer: `FrameworkSetting.WindowedSize` / `SizeFullscreen` are written `1366x768` in framework.ini
    let size_ini = |k: &str| -> Option<[u32; 2]> {
        let v = ini_value(&framework, k)?;
        let (w, h) = v.split_once('x')?;
        Some([w.trim().parse().ok()?, h.trim().parse().ok()?])
    };
    if let Some(sz) = size_ini("WindowedSize") {
        s.windowed_size = sz;
    }
    if let Some(sz) = size_ini("SizeFullscreen") {
        s.fullscreen_size = sz;
    }
    if let Some(v) = ini_value(&framework, "HardwareVideoDecoder") {
        s.hw_video = !v.eq_ignore_ascii_case("None");
    }
    if let Some(v) = ini_value(&game, "ShowFpsDisplay") {
        s.show_fps = v.eq_ignore_ascii_case("true");
    }
    s
}

// ---- the file -------------------------------------------------------------------------------------------------

/// A settings file set by tests instead of the `OSU_RS_SETTINGS` environment variable (tests must not mutate
/// the process environment). Read by [`file_path`] before the environment variable.
static SETTINGS_FILE_FOR_TESTS: Mutex<Option<PathBuf>> = Mutex::new(None);

/// Sets the settings file [`file_path`] reports. Call before the settings are first read in this process (the
/// live copy is loaded once, as with the environment variable).
pub fn set_file_for_tests(path: impl Into<PathBuf>) {
    *SETTINGS_FILE_FOR_TESTS.lock().expect("settings file lock") = Some(path.into());
}

/// Where the settings file is.
pub fn file_path() -> Option<PathBuf> {
    if let Some(p) = SETTINGS_FILE_FOR_TESTS.lock().expect("settings file lock").clone() {
        return Some(p);
    }
    if let Some(p) = std::env::var_os("OSU_RS_SETTINGS") {
        return Some(PathBuf::from(p));
    }
    // Test and example builds (cargo puts them in `deps` and `examples`) never use the player's file: a test that
    // loaded it and saved later wrote back stale values over what the player had just changed in the game.
    if built_for_tests() {
        return None;
    }
    crate::paths::app_data_dir().map(|d| d.join("settings.json"))
}

/// Whether this program is a cargo test or example binary (its folder is `deps` or `examples`).
pub(crate) fn built_for_tests() -> bool {
    cfg!(test)
        || std::env::current_exe().ok().and_then(|e| e.parent().and_then(|d| d.file_name()).map(|n| n == "deps" || n == "examples")).unwrap_or(false)
}

/// The hit keys of stable's config file `cfg` (`keyOsuLeft`, `keyOsuRight`; only `key` lines are read, see
/// [`crate::keys`]). A side whose key name cannot be mapped keeps `s`'s value and a warning is printed.
fn seed_keys_from_stable(s: &mut Settings, cfg: &Path) {
    let pairs = crate::keys::read_key_lines(cfg);
    seed_keys_from_pairs(s, &pairs);
}

fn seed_keys_from_pairs(s: &mut Settings, pairs: &[(String, String)]) {
    for (name, slot) in [("keyOsuLeft", &mut s.key_left), ("keyOsuRight", &mut s.key_right)] {
        let Some((_, value)) = pairs.iter().find(|(k, _)| k == name) else { continue };
        match crate::keys::binding_of_name(value) {
            Some(b) => *slot = b,
            None => crate::diag_warn!("settings: stable's {name} is {value:?}, which cannot be mapped to a key; keeping {}", slot.label),
        }
    }
}

/// Preserves the unreadable bytes of `path` at `<name>.bad` (`<name>.bad-2`, ... when those exist), so
/// starting from the defaults never destroys what may still be recoverable by hand: a rename when that
/// works, else a copy of `bytes` written with `create_new`. Returns where the bytes now are.
fn preserve_bad_file(path: &Path, bytes: &[u8]) -> Option<PathBuf> {
    use std::io::Write as _;
    let name = path.file_name()?.to_string_lossy().into_owned();
    let mut n = 1u32;
    while n <= 100 {
        let to = path.with_file_name(if n == 1 { format!("{name}.bad") } else { format!("{name}.bad-{n}") });
        n += 1;
        match std::fs::OpenOptions::new().write(true).create_new(true).open(&to) {
            Ok(mut f) => {
                if f.write_all(bytes).and_then(|()| f.sync_all()).is_ok() {
                    return Some(to);
                }
                drop(f);
                let _ = std::fs::remove_file(&to);
                return None;
            }
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(_) => return None,
        }
    }
    None
}

/// The settings in `path`, or (no file) seeded from lazer's folder, then the hit keys from stable's config file
/// `stable_cfg` (stable wins: the player plays stable-style), and written to `path`.
///
/// A file older than [`SCHEMA`] 2 gets the hit keys from stable's file once (it was seeded from lazer's keys before);
/// that is written back so it happens once. Without a stable file the migration waits for a run that has one.
///
/// A file that is there but cannot be read as settings (torn, truncated, not text) is preserved aside at
/// `<name>.bad` (see [`preserve_bad_file`]) before the defaults are seeded and saved over `path`; if the
/// bytes cannot be preserved, or the file cannot be read at all, `path` is left untouched and the seeded
/// settings are returned without saving, so unreadable data is never overwritten.
pub fn load_from(path: &Path, lazer_dir: Option<&Path>, stable_cfg: Option<&Path>) -> Settings {
    // Set when unreadable data is at `path` and could not be preserved aside: the seeded settings below are
    // then kept in memory only, and `path` is not written.
    let mut leave_alone = false;
    match std::fs::read(path) {
        Ok(bytes) => {
            let parsed = std::str::from_utf8(&bytes)
                .map_err(|e| e.to_string())
                .and_then(|text| serde_json::from_str::<Value>(text).map_err(|e| e.to_string()));
            match parsed {
                Ok(v) => {
                    let mut base = Settings::default();
                    if (v.get("hit_lighting").is_none() || v.get("lighten_during_breaks").is_none())
                        && let Some(d) = lazer_dir.filter(|d| d.is_dir())
                    {
                        // Written before the setting existed: lazer's value, read only.
                        let seeded = seed_from_lazer(d, None);
                        base.hit_lighting = seeded.hit_lighting;
                        base.lighten_during_breaks = seeded.lighten_during_breaks;
                    }
                    let mut s = Settings::from_json(&v, &base);
                    if v.get("schema").and_then(Value::as_u64).unwrap_or(1) < SCHEMA
                        && let Some(cfg) = stable_cfg.filter(|c| c.is_file())
                    {
                        seed_keys_from_stable(&mut s, cfg);
                        if let Err(e) = save_to(path, &s) {
                            crate::diag_warn!("settings: {e}");
                        }
                    }
                    return s;
                }
                Err(why) => crate::diag_warn!("settings: {} is not readable ({why}); starting from the defaults", path.display()),
            }
        }
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
        Err(e) => {
            crate::diag_warn!("settings: cannot read {} ({e}); leaving it untouched and starting from the defaults without saving", path.display());
            leave_alone = true;
        }
    }
    let mut s = match lazer_dir.filter(|d| d.is_dir()) {
        Some(d) => seed_from_lazer(d, lazer_skin_name(d)),
        None => Settings::default(),
    };
    if let Some(cfg) = stable_cfg.filter(|c| c.is_file()) {
        seed_keys_from_stable(&mut s, cfg);
    }
    if !leave_alone
        && let Err(e) = save_to(path, &s)
    {
        crate::diag_warn!("settings: {e}");
    }
    s
}

pub fn save_to(path: &Path, s: &Settings) -> Result<(), String> {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir).map_err(|e| format!("cannot create {}: {e}", dir.display()))?;
    }
    // A later in-session save must protect the original just as a save during loading does.
    match std::fs::read(path) {
        Ok(bytes) if serde_json::from_slice::<Value>(&bytes).is_err() => {
            let backup = preserve_bad_file(path, &bytes)
                .ok_or_else(|| format!("cannot preserve {}; leaving the existing file untouched", path.display()))?;
            crate::diag_warn!("settings: saved a copy of unreadable settings to {}", backup.display());
        }
        Ok(_) => {}
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
        Err(e) => return Err(format!("cannot read {}; leaving the existing file untouched ({e})", path.display())),
    }
    let text = serde_json::to_string_pretty(&s.to_json()).map_err(|e| e.to_string())?;
    // Written to a side file and renamed, so a crash never leaves half a file.
    let tmp = path.with_extension("json.tmp");
    std::fs::write(&tmp, text).map_err(|e| format!("cannot write {}: {e}", tmp.display()))?;
    std::fs::rename(&tmp, path).map_err(|e| format!("cannot replace {}: {e}", path.display()))
}

// ---- the live copy ----------------------------------------------------------------------------------------------

static CURRENT: OnceLock<Mutex<Settings>> = OnceLock::new();
/// Counts changes, so a reader can tell cheaply whether it has to look again.
static GENERATION: AtomicU64 = AtomicU64::new(0);
static SCAN_LEFT: AtomicU16 = AtomicU16::new(0x2C);
static SCAN_RIGHT: AtomicU16 = AtomicU16::new(0x2D);
/// Set when a publish moved a hit key (to another key or to none): the play lets go of both hit buttons at its next look.
static HIT_KEYS_REBOUND: AtomicBool = AtomicBool::new(false);
/// The background dim as f32 bits (1.0): read every frame by the play's scene, so it is lock-free.
static DIM: AtomicU32 = AtomicU32::new(0x3F80_0000);

/// `lighten_during_breaks` as an atomic: read every frame.
static LIGHTEN: AtomicBool = AtomicBool::new(true);
/// `Presentation` and `Controls` as bits (0 Lazer, 1 Stable): read every frame and on every key.
static PRESENTATION: AtomicU8 = AtomicU8::new(0);
static CONTROLS: AtomicU8 = AtomicU8::new(0);
static STABLE_RULES: AtomicBool = AtomicBool::new(true);
/// Fast mode (osu-rs's own): read by the menu screens and the play's entry/exit at once.
static FAST_MODE: AtomicBool = AtomicBool::new(false);
/// The menu settings that screens read every frame (or per sound): menu cursor size (f32 bits), hold delay (f64 bits), and the flags.
static MENU_CURSOR: AtomicU32 = AtomicU32::new(0x3F80_0000);
static HOLD_DELAY: AtomicU64 = AtomicU64::new(0x4069_0000_0000_0000);
static MENU_VOICE: AtomicBool = AtomicBool::new(true);
static MENU_MUSIC: AtomicBool = AtomicBool::new(true);
static GAMEPLAY_LEADERBOARD: AtomicBool = AtomicBool::new(true);
static INTRO_SEQUENCE: AtomicU32 = AtomicU32::new(2);
static BACKGROUND_SOURCE: AtomicU32 = AtomicU32::new(0);
static INTRO_FLASH: AtomicU32 = AtomicU32::new(1);
static STATS_STYLE: AtomicU32 = AtomicU32::new(0);
static STAR_FOUNTAINS: AtomicBool = AtomicBool::new(true);
static SONG_BLUR: AtomicBool = AtomicBool::new(true);
static SHOW_UNICODE: AtomicBool = AtomicBool::new(false);
static PREFER_24: AtomicBool = AtomicBool::new(true);
static TRUE_RANDOM: AtomicBool = AtomicBool::new(false);
static CLASSIC_SCORE: AtomicBool = AtomicBool::new(false);
/// lazer: `HUDVisibilityMode` names (the `HUDVisibilityMode` setting in the file).
pub const HUD_VISIBILITY_NAMES: [&str; 3] = ["Never", "HideDuringGameplay", "Always"];
static HUD_VISIBILITY: AtomicU32 = AtomicU32::new(2);
/// lazer: `ScalingMode` names (the `Scaling` setting in the file).
pub const SCALING_NAMES: [&str; 4] = ["Off", "Everything", "ExcludeOverlays", "Gameplay"];

const PLAYFIELD_BORDER_NAMES: [&str; 3] = ["None", "Corners", "Full"];
static BEATMAP_COLOURS: AtomicBool = AtomicBool::new(true);
static BEATMAP_SKINS: AtomicBool = AtomicBool::new(true);
static REQUIRE_HOLD: AtomicBool = AtomicBool::new(false);
static MOUSE_DISABLE_WHEEL: AtomicBool = AtomicBool::new(false);
static SHOW_HOLD_BUTTON: AtomicBool = AtomicBool::new(false);
static KEY_OVERLAY: AtomicBool = AtomicBool::new(true);
static REPLAY_OVERLAY: AtomicBool = AtomicBool::new(true);
static CURSOR_ROTATION: AtomicBool = AtomicBool::new(true);
/// lazer: `OsuSetting.ShowFpsDisplay`: read by the hub's paint every frame.
static SHOW_FPS: AtomicBool = AtomicBool::new(false);
static FADE_PLAYFIELD: AtomicBool = AtomicBool::new(true);
static PLAYFIELD_BORDER: AtomicU32 = AtomicU32::new(0);
/// `FrameLimit` encoded via `FrameLimit::bits`: read every menu frame and on the frame-limit hotkey.
static SAMPLE_VOLUME: AtomicU32 = AtomicU32::new(0x3F80_0000);
static HITSOUND_VOLUME: AtomicU32 = AtomicU32::new(0x3F19_999A);
static FRAME_LIMIT: AtomicU64 = AtomicU64::new(FRAME_LIMIT_UNLIMITED);
/// The input modes the window owner reads every settle: high precision mouse, the Windows-key block, the confine
/// mode (index) and the cursor sensitivity (f64 bits).
static RAW_INPUT: AtomicBool = AtomicBool::new(true);
static DISABLE_WIN_KEY: AtomicBool = AtomicBool::new(true);
/// `display` as bits (0 Windowed, 1 Borderless, 2 Fullscreen, the `Settings::default`): read on every raw
/// mouse report while confining the cursor, so it must not copy the whole settings to be read.
static DISPLAY_MODE: AtomicU8 = AtomicU8::new(2);
static CONFINE_MOUSE: AtomicU32 = AtomicU32::new(1);
static SENSITIVITY: AtomicU64 = AtomicU64::new(0x3FF0_0000_0000_0000);

/// The name at `i` (the last one for an index past the end).
fn name_at<'a>(names: &[&'a str], i: u8) -> &'a str {
    names[usize::from(i).min(names.len() - 1)]
}

/// Copies the values the lock-free readers use.
fn publish(s: &Settings) {
    let left_moved = SCAN_LEFT.swap(s.key_left.scan, Ordering::Relaxed) != s.key_left.scan;
    let right_moved = SCAN_RIGHT.swap(s.key_right.scan, Ordering::Relaxed) != s.key_right.scan;
    if left_moved || right_moved {
        HIT_KEYS_REBOUND.store(true, Ordering::Relaxed);
    }
    DIM.store(s.dim.to_bits(), Ordering::Relaxed);
    LIGHTEN.store(s.lighten_during_breaks, Ordering::Relaxed);
    PRESENTATION.store(s.presentation.bits(), Ordering::Relaxed);
    CONTROLS.store(s.controls.bits(), Ordering::Relaxed);
    STABLE_RULES.store(s.stable_rules, Ordering::Relaxed);
    FAST_MODE.store(s.fast_mode, Ordering::Relaxed);
    osu_lazer::fast_mode::set(s.fast_mode);
    MENU_CURSOR.store(s.menu_cursor_size.to_bits(), Ordering::Relaxed);
    HOLD_DELAY.store(s.hold_delay.to_bits(), Ordering::Relaxed);
    osu_lazer::mod_select::overlay::set_global_hotkey_style(if s.mod_hotkeys_classic {
        osu_lazer::mod_select::overlay::ModSelectHotkeyStyle::Classic
    } else {
        osu_lazer::mod_select::overlay::ModSelectHotkeyStyle::Sequential
    });
    osu_lazer::mod_select::overlay::set_global_text_search_starts_active(s.mod_search_active);
    MENU_VOICE.store(s.menu_voice, Ordering::Relaxed);
    MENU_MUSIC.store(s.menu_music, Ordering::Relaxed);
    GAMEPLAY_LEADERBOARD.store(s.gameplay_leaderboard, Ordering::Relaxed);
    INTRO_FLASH.store(u32::from(s.intro_flash), Ordering::Relaxed);
    INTRO_SEQUENCE.store(u32::from(s.intro_sequence), Ordering::Relaxed);
    BACKGROUND_SOURCE.store(u32::from(s.background_source), Ordering::Relaxed);
    STATS_STYLE.store(u32::from(s.stats_style), Ordering::Relaxed);
    STAR_FOUNTAINS.store(s.star_fountains, Ordering::Relaxed);
    SONG_BLUR.store(s.song_select_blur, Ordering::Relaxed);
    SHOW_UNICODE.store(s.show_unicode, Ordering::Relaxed);
    PREFER_24.store(s.prefer_24_hour, Ordering::Relaxed);
    TRUE_RANDOM.store(s.true_random, Ordering::Relaxed);
    CLASSIC_SCORE.store(s.classic_score, Ordering::Relaxed);
    HUD_VISIBILITY.store(u32::from(s.hud_visibility.min(2)), Ordering::Relaxed);
    CURSOR_ROTATION.store(s.cursor_rotation, Ordering::Relaxed);
    SHOW_FPS.store(s.show_fps, Ordering::Relaxed);
    REQUIRE_HOLD.store(s.require_hold, Ordering::Relaxed);
    MOUSE_DISABLE_WHEEL.store(s.mouse_disable_wheel, Ordering::Relaxed);
    SHOW_HOLD_BUTTON.store(s.show_hold_button, Ordering::Relaxed);
    KEY_OVERLAY.store(s.key_overlay, Ordering::Relaxed);
    REPLAY_OVERLAY.store(s.replay_overlay, Ordering::Relaxed);
    BEATMAP_COLOURS.store(s.beatmap_colours, Ordering::Relaxed);
    BEATMAP_SKINS.store(s.beatmap_skins, Ordering::Relaxed);
    FADE_PLAYFIELD.store(s.fade_playfield, Ordering::Relaxed);
    PLAYFIELD_BORDER.store(s.playfield_border as u32, Ordering::Relaxed);
    FRAME_LIMIT.store(s.frame_limit.bits(), Ordering::Relaxed);
    RAW_INPUT.store(s.raw_input, Ordering::Relaxed);
    DISABLE_WIN_KEY.store(s.disable_win_key, Ordering::Relaxed);
    DISPLAY_MODE.store(s.display.bits(), Ordering::Relaxed);
    CONFINE_MOUSE.store(u32::from(s.confine_mouse.min(2)), Ordering::Relaxed);
    SENSITIVITY.store(s.sensitivity.clamp(0.1, 10.0).to_bits(), Ordering::Relaxed);
    SAMPLE_VOLUME.store(s.sample.to_bits(), Ordering::Relaxed);
    HITSOUND_VOLUME.store(s.hitsound.to_bits(), Ordering::Relaxed);
    online_switch().store(s.online_downloads, Ordering::Relaxed);
}

/// lazer's `HitsoundVolume` now (the play follows it live).
pub fn hitsound_volume() -> f32 {
    let _ = cell();
    f32::from_bits(HITSOUND_VOLUME.load(Ordering::Relaxed))
}

/// lazer's `VolumeEffect` now (the gain of the engine's effects bus).
pub fn sample_volume() -> f32 {
    let _ = cell();
    f32::from_bits(SAMPLE_VOLUME.load(Ordering::Relaxed))
}

/// The "online downloads" setting as the switch the mirror client reads at every request (see `osu_mirror::Mirror`).
pub fn online_switch() -> &'static std::sync::Arc<AtomicBool> {
    static SWITCH: OnceLock<std::sync::Arc<AtomicBool>> = OnceLock::new();
    SWITCH.get_or_init(|| std::sync::Arc::new(AtomicBool::new(false)))
}

fn cell() -> &'static Mutex<Settings> {
    CURRENT.get_or_init(|| {
        let s = match file_path() {
            Some(p) => load_from(&p, AudioSettings::lazer_dir().as_deref(), crate::keys::stable_cfg().as_deref()),
            None => Settings::default(),
        };
        publish(&s);
        osu_lazer::ui_scale::set(s.ui_scale);
        osu_lazer::screen_scaling::set(s.scaling_config());
        Mutex::new(s)
    })
}

/// A copy of the settings in force.
pub fn current() -> Settings {
    cell().lock().expect("settings lock").clone()
}

pub fn generation() -> u64 {
    GENERATION.load(Ordering::Relaxed)
}

/// Tells a reader whether the live settings changed since it last looked, without locking or copying them: one
/// atomic load per call while nothing changed.
#[derive(Debug)]
pub struct Watcher {
    seen: u64,
}

impl Watcher {
    /// Starts out up to date: the settings as they are now count as seen.
    pub fn new() -> Self {
        Watcher { seen: generation() }
    }

    /// `Some(copy)` once after each change, `None` while nothing changed (no allocation, no lock).
    pub fn poll(&mut self) -> Option<Settings> {
        let g = generation();
        if g == self.seen {
            return None;
        }
        // Read before copying: a change made in between is seen on the next call.
        self.seen = g;
        Some(current())
    }
}

impl Default for Watcher {
    fn default() -> Self {
        Self::new()
    }
}

/// Changes the settings (the panel calls this) and writes the file.
pub fn update(f: impl FnOnce(&mut Settings)) -> Settings {
    let s = update_live(f);
    save_now();
    s
}

/// Writes the settings file with the current values.
pub fn save_now() {
    let g = cell().lock().expect("settings lock");
    // Tests change the live copy only: no test writes a settings file, whatever `OSU_RS_SETTINGS` says.
    if built_for_tests() {
        return;
    }
    if let Some(p) = file_path()
        && let Err(e) = save_to(&p, &g)
    {
        crate::diag_warn!("settings: {e}");
    }
}

/// Changes the settings in memory only (values, `GENERATION` and the atomics move at once, so the change is heard
/// and seen live); the file is written by `save_now`. A slider drag uses this and saves on release.
pub fn update_live(f: impl FnOnce(&mut Settings)) -> Settings {
    let mut g = cell().lock().expect("settings lock");
    f(&mut g);
    publish(&g);
    // lazer: ScalingContainer animates a changed UIScale (500 ms OutQuart)
    osu_lazer::ui_scale::set_animated(g.ui_scale);
    osu_lazer::screen_scaling::set_animated(g.scaling_config());
    GENERATION.fetch_add(1, Ordering::Relaxed);
    g.clone()
}

/// The background dim now (1.0: black behind the playfield). Starts the settings (file read) on the first call.
pub fn dim() -> f32 {
    let _ = cell();
    f32::from_bits(DIM.load(Ordering::Relaxed))
}

/// Whether the background is lightened in breaks (lazer: `LightenDuringBreaks`).
pub fn lighten_during_breaks() -> bool {
    let _ = cell();
    LIGHTEN.load(Ordering::Relaxed)
}

/// The presentation choice now. Starts the settings (file read) on the first call.
pub fn presentation() -> Presentation {
    let _ = cell();
    Presentation::from_bits(PRESENTATION.load(Ordering::Relaxed))
}

/// The controls choice now. Starts the settings (file read) on the first call.
pub fn controls() -> Controls {
    let _ = cell();
    Controls::from_bits(CONTROLS.load(Ordering::Relaxed))
}

/// The scan code of the left key (Z unless rebound). Lock-free: the raw input thread reads it.
pub fn scan_left() -> u16 {
    SCAN_LEFT.load(Ordering::Relaxed)
}

pub fn scan_right() -> u16 {
    SCAN_RIGHT.load(Ordering::Relaxed)
}

/// Whether a hit key was rebound since the last call (and forgets it). The game thread asks once a frame: a button that was held when its
/// key moved never gets its release from the old key, so the play lets go of both.
pub fn take_hit_keys_rebound() -> bool {
    HIT_KEYS_REBOUND.swap(false, Ordering::Relaxed)
}

/// The scan code of a winit key, when it is a plain (not extended) key a binding can use.
pub fn scan_of_key(key: winit::keyboard::KeyCode) -> Option<u16> {
    #[cfg(not(windows))]
    use winit::keyboard::KeyCode;
    #[cfg(not(target_os = "macos"))]
    use winit::platform::scancode::PhysicalKeyExtScancode;
    // The extended keys (the navigation cluster, the arrows, numpad Enter, right Ctrl/Alt) have scan codes
    // past 0xFF on Windows, so the filter below refuses them there and stable's panel cannot take them either.
    // Linux winit reports evdev codes for them, which happen to fit a byte; refuse the same set here so the
    // accepted hit keys (and settings files) are the same on every platform.
    #[cfg(not(windows))]
    if matches!(
        key,
        KeyCode::Insert
            | KeyCode::Delete
            | KeyCode::Home
            | KeyCode::End
            | KeyCode::PageUp
            | KeyCode::PageDown
            | KeyCode::NumpadEnter
            | KeyCode::ArrowUp
            | KeyCode::ArrowDown
            | KeyCode::ArrowLeft
            | KeyCode::ArrowRight
            | KeyCode::ControlRight
            | KeyCode::AltRight
    ) {
        return None;
    }
    // winit's macOS scancodes are Apple virtual keycodes (Z = 6, A = 0), not the set-1 codes the settings file and
    // the defaults store (Z = 0x2C): translate to that canonical set (the Windows/Linux values) so a binding means
    // the same key on every platform. The extended keys were refused above; the rest mirror winit's Windows table.
    #[cfg(target_os = "macos")]
    let macos = {
        use winit::keyboard::KeyCode::*;
        Some(match key {
            Escape => 0x01, Digit1 => 0x02, Digit2 => 0x03, Digit3 => 0x04, Digit4 => 0x05, Digit5 => 0x06, Digit6 => 0x07, Digit7 => 0x08,
            Digit8 => 0x09, Digit9 => 0x0A, Digit0 => 0x0B, Minus => 0x0C, Equal => 0x0D, Backspace => 0x0E, Tab => 0x0F, KeyQ => 0x10,
            KeyW => 0x11, KeyE => 0x12, KeyR => 0x13, KeyT => 0x14, KeyY => 0x15, KeyU => 0x16, KeyI => 0x17, KeyO => 0x18, KeyP => 0x19,
            BracketLeft => 0x1A, BracketRight => 0x1B, Enter => 0x1C, ControlLeft => 0x1D, KeyA => 0x1E, KeyS => 0x1F, KeyD => 0x20,
            KeyF => 0x21, KeyG => 0x22, KeyH => 0x23, KeyJ => 0x24, KeyK => 0x25, KeyL => 0x26, Semicolon => 0x27, Quote => 0x28,
            Backquote => 0x29, ShiftLeft => 0x2A, Backslash => 0x2B, KeyZ => 0x2C, KeyX => 0x2D, KeyC => 0x2E, KeyV => 0x2F, KeyB => 0x30,
            KeyN => 0x31, KeyM => 0x32, Comma => 0x33, Period => 0x34, Slash => 0x35, ShiftRight => 0x36, NumpadMultiply => 0x37, AltLeft => 0x38,
            Space => 0x39, CapsLock => 0x3A, F1 => 0x3B, F2 => 0x3C, F3 => 0x3D, F4 => 0x3E, F5 => 0x3F, F6 => 0x40, F7 => 0x41, F8 => 0x42,
            F9 => 0x43, F10 => 0x44, Pause => 0x45, ScrollLock => 0x46, Numpad7 => 0x47, Numpad8 => 0x48, Numpad9 => 0x49, NumpadSubtract => 0x4A,
            Numpad4 => 0x4B, Numpad5 => 0x4C, Numpad6 => 0x4D, NumpadAdd => 0x4E, Numpad1 => 0x4F, Numpad2 => 0x50, Numpad3 => 0x51,
            Numpad0 => 0x52, NumpadDecimal => 0x53, IntlBackslash => 0x56, F11 => 0x57, F12 => 0x58, NumpadEqual => 0x59, F13 => 0x64,
            F14 => 0x65, F15 => 0x66, F16 => 0x67, F17 => 0x68, F18 => 0x69, F19 => 0x6A, F20 => 0x6B, F21 => 0x6C, F22 => 0x6D, F23 => 0x6E,
            F24 => 0x76, IntlRo => 0x73, IntlYen => 0x7D,
            _ => return None,
        })
    };
    #[cfg(target_os = "macos")]
    return macos;
    #[cfg(not(target_os = "macos"))]
    {
        let s = winit::keyboard::PhysicalKey::Code(key).to_scancode()?;
        (1..=0xFF).contains(&s).then_some(s as u16)
    }
}

/// Which button a winit key is, under the current bindings: `Some(false)` left, `Some(true)` right.
pub fn button_of_key(key: winit::keyboard::KeyCode) -> Option<bool> {
    let scan = scan_of_key(key)?;
    if scan == scan_left() {
        Some(false)
    } else if scan == scan_right() {
        Some(true)
    } else {
        None
    }
}

/// The skin names the player can pick: `argon`, then every skin of lazer's database (else of `skins.json`).
pub fn skin_names() -> Vec<String> {
    // "argon" is lazer's Argon skin; the built-in list's `osu! "argon" (2022)` is the same skin, so it is not listed twice.
    const BUILTIN_ARGON: &str = "osu! \"argon\" (2022)";
    let mut out = vec!["argon".to_string()];
    for name in crate::lazer_db::skin_names().into_iter().chain(crate::own_skins::names()) {
        if name != BUILTIN_ARGON && !out.contains(&name) {
            out.push(name);
        }
    }
    out
}

/// Whether online downloads (the beatmap listing) are on. Starts the settings on the first call.
pub fn online_downloads() -> bool {
    let _ = cell();
    online_switch().load(Ordering::Relaxed)
}

/// The menus' cursor size now (lazer: `MenuCursorSize`). Starts the settings on the first call.
pub fn menu_cursor_size() -> f32 {
    let _ = cell();
    f32::from_bits(MENU_CURSOR.load(Ordering::Relaxed))
}

/// How long a hold-to-confirm button is held, in ms (lazer: `UIHoldActivationDelay`).
pub fn hold_delay() -> f64 {
    let _ = cell();
    f64::from_bits(HOLD_DELAY.load(Ordering::Relaxed))
}

/// The frame-rate limit setting now. Starts the settings on the first call.
pub fn frame_limit() -> FrameLimit {
    let _ = cell();
    FrameLimit::from_bits(FRAME_LIMIT.load(Ordering::Relaxed))
}

/// Whether high precision (raw) mouse is on (framework: `MouseHandler.UseRelativeMode`).
pub fn raw_input() -> bool {
    let _ = cell();
    RAW_INPUT.load(Ordering::Relaxed)
}

/// Whether the Windows key is disabled during gameplay (lazer: `OsuSetting.GameplayDisableWinKey`).
pub fn disable_win_key() -> bool {
    let _ = cell();
    DISABLE_WIN_KEY.load(Ordering::Relaxed)
}

/// The display mode now. Starts the settings (file read) on the first call; lock-free after that, for the
/// per-report cursor-confinement read.
pub fn display_mode() -> DisplayMode {
    let _ = cell();
    DisplayMode::from_bits(DISPLAY_MODE.load(Ordering::Relaxed))
}

/// The confine-mouse mode index now: Never 0, DuringGameplay 1, Always 2 (lazer: `OsuSetting.ConfineMouseMode`).
pub fn confine_mouse_mode() -> u8 {
    let _ = cell();
    CONFINE_MOUSE.load(Ordering::Relaxed) as u8
}

/// The cursor sensitivity now (framework: `MouseHandler.Sensitivity`, 0.1 to 10, default 1).
pub fn cursor_sensitivity() -> f64 {
    let _ = cell();
    f64::from_bits(SENSITIVITY.load(Ordering::Relaxed)).clamp(0.1, 10.0)
}

/// Whether the star fountains shoot at kiai time in play (lazer: `StarFountains`).
pub fn star_fountains() -> bool {
    let _ = cell();
    STAR_FOUNTAINS.load(Ordering::Relaxed)
}

pub fn gameplay_leaderboard() -> bool {
    let _ = cell();
    GAMEPLAY_LEADERBOARD.load(Ordering::Relaxed)
}

/// Whether the menu plays the themed track (lazer: `MenuMusic`).
pub fn menu_music() -> bool {
    let _ = cell();
    MENU_MUSIC.load(Ordering::Relaxed)
}

/// The Triangles intro's closing flash (osu-rs's own): Full (lazer) 0, Dimmed 1, Off 2.
pub fn intro_flash() -> u8 {
    let _ = cell();
    INTRO_FLASH.load(Ordering::Relaxed) as u8
}

/// The intro the game starts with (lazer: `IntroSequence`): Circles 0, Welcome 1, Triangles 2, Random 3.
pub fn intro_sequence() -> u8 {
    let _ = cell();
    INTRO_SEQUENCE.load(Ordering::Relaxed) as u8
}

/// The main menu background source (lazer: `OsuSetting.MenuBackgroundSource`): Skin 0, Beatmap 1, BeatmapWithStoryboard 2.
pub fn background_source() -> u8 {
    let _ = cell();
    BACKGROUND_SOURCE.load(Ordering::Relaxed) as u8
}

/// Whether the stats overlay shows its detail rows beside the playfield (the default) rather than as lazer's FPS box with the rows on hover.
pub fn stats_beside() -> bool {
    let _ = cell();
    STATS_STYLE.load(Ordering::Relaxed) == 0
}

/// Whether lazer's FPS counter shows (lazer: `OsuSetting.ShowFpsDisplay`).
pub fn show_fps_display() -> bool {
    let _ = cell();
    SHOW_FPS.load(Ordering::Relaxed)
}

/// Whether the intro plays its welcome voice (lazer: `MenuVoice`).
pub fn menu_voice() -> bool {
    let _ = cell();
    MENU_VOICE.load(Ordering::Relaxed)
}

/// Whether song select blurs the picture behind it (lazer: `SongSelectBackgroundBlur`).
pub fn song_select_blur() -> bool {
    let _ = cell();
    SONG_BLUR.load(Ordering::Relaxed)
}

/// Whether song select lists converted beatmaps (lazer: `ShowConvertedBeatmaps`, default on).
pub fn show_converted_beatmaps() -> bool {
    cell().lock().expect("settings lock").show_converted_beatmaps
}

/// The saved song select collection filter GUID (`""` for "All beatmaps"; lazer: `OsuSetting.SongSelectCollectionFilter`).
pub fn song_select_collection_filter() -> String {
    cell().lock().expect("settings lock").song_select_collection_filter.clone()
}

/// The saved song select sorting mode (lazer's `SortMode` ordinal, default Title = 10; lazer: `OsuSetting.SongSelectSortingMode`).
pub fn song_select_sorting_mode() -> u8 {
    cell().lock().expect("settings lock").song_select_sorting_mode
}

/// The saved song select group mode (lazer's `GroupMode` ordinal, default None = 0; lazer: `OsuSetting.SongSelectGroupMode`).
pub fn song_select_group_mode() -> u8 {
    cell().lock().expect("settings lock").song_select_group_mode
}

/// The saved song select star difficulty bounds (`(min, max)`, defaults `(0.0, 10.1)`; lazer: `OsuSetting.DisplayStarsMinimum` / `DisplayStarsMaximum`).
pub fn display_stars_bounds() -> (f64, f64) {
    let s = cell().lock().expect("settings lock");
    (s.display_stars_minimum, s.display_stars_maximum)
}

/// Whether titles and artists show in their original language (lazer: framework `ShowUnicode`).
pub fn show_unicode() -> bool {
    let _ = cell();
    SHOW_UNICODE.load(Ordering::Relaxed)
}

/// lazer's default of `Prefer24HourTime`: the system culture's short time pattern has no `tt` (AM/PM). Read once from the OS
/// (`GetLocaleInfoEx(LOCALE_NAME_USER_DEFAULT, LOCALE_SSHORTTIME)`); 24-hour where it cannot be read (shortcut: non-Windows has no lookup).
// lazer: osu.Game/Configuration/OsuConfigManager.cs OsuConfigManager.InitialiseDefaults
pub fn system_prefers_24_hour() -> bool {
    static V: OnceLock<bool> = OnceLock::new();
    *V.get_or_init(|| {
        let v = short_time_pattern().is_none_or(|p| osu_lazer::settings::model::prefers_24_hour_for_pattern(&p));
        osu_lazer::settings::model::set_system_prefers_24_hour(v);
        v
    })
}

#[cfg(windows)]
fn short_time_pattern() -> Option<String> {
    use windows::core::PCWSTR;
    // LOCALE_SSHORTTIME = 0x79; a null name is the user's locale (LOCALE_NAME_USER_DEFAULT)
    const LOCALE_SSHORTTIME: u32 = 0x79;
    let mut buf = [0u16; 80];
    // SAFETY: the buffer is valid for its length; the name pointer is null (the user default).
    let n = unsafe { windows::Win32::Globalization::GetLocaleInfoEx(PCWSTR::null(), LOCALE_SSHORTTIME, Some(&mut buf)) };
    (n > 1).then(|| String::from_utf16_lossy(&buf[..n as usize - 1]))
}

#[cfg(not(windows))]
fn short_time_pattern() -> Option<String> {
    None
}

/// Whether the toolbar clock shows 24-hour time (lazer: `Prefer24HourTime`).
pub fn prefer_24_hour() -> bool {
    let _ = cell();
    PREFER_24.load(Ordering::Relaxed)
}

/// Whether the random button picks any map (lazer: `RandomSelectAlgorithm.Random`) instead of never repeating.
pub fn true_random() -> bool {
    let _ = cell();
    TRUE_RANDOM.load(Ordering::Relaxed)
}

/// lazer: `OsuSetting.BeatmapColours` (the map's combo colours before the skin's).
pub fn beatmap_colours() -> bool {
    let _ = cell();
    BEATMAP_COLOURS.load(Ordering::Relaxed)
}

/// lazer: `OsuSetting.BeatmapSkins` (the map's own pictures and settings before the user's skin).
pub fn beatmap_skins() -> bool {
    let _ = cell();
    BEATMAP_SKINS.load(Ordering::Relaxed)
}

/// lazer: `OsuSetting.AlwaysRequireHoldingForPause`.
/// lazer: `OsuSetting.KeyOverlay` (osu-rs's default: on): the key counter shows in every play.
pub fn key_overlay() -> bool {
    let _ = cell();
    KEY_OVERLAY.load(Ordering::Relaxed)
}

/// lazer: `OsuSetting.ReplaySettingsOverlay` (default on): the replay's settings drawer shows.
pub fn replay_overlay() -> bool {
    let _ = cell();
    REPLAY_OVERLAY.load(Ordering::Relaxed)
}

/// lazer: `AlwaysShowHoldForMenuButton`
pub fn show_hold_button() -> bool {
    let _ = cell();
    SHOW_HOLD_BUTTON.load(Ordering::Relaxed)
}

/// lazer: `OsuSetting.MouseDisableWheel`.
pub fn mouse_disable_wheel() -> bool {
    let _ = cell();
    MOUSE_DISABLE_WHEEL.load(Ordering::Relaxed)
}

pub fn require_hold() -> bool {
    let _ = cell();
    REQUIRE_HOLD.load(Ordering::Relaxed)
}

/// lazer: `OsuSetting.CursorRotation` (the menu cursor turns while a button is held).
pub fn cursor_rotation() -> bool {
    let _ = cell();
    CURSOR_ROTATION.load(Ordering::Relaxed)
}

/// lazer: `OsuSetting.FadePlayfieldWhenHealthLow`.
pub fn fade_playfield() -> bool {
    let _ = cell();
    FADE_PLAYFIELD.load(Ordering::Relaxed)
}

/// lazer: `OsuRulesetSetting.PlayfieldBorderStyle`: 0 None, 1 Corners, 2 Full.
pub fn playfield_border() -> u8 {
    let _ = cell();
    PLAYFIELD_BORDER.load(Ordering::Relaxed) as u8
}

/// lazer: `OsuSetting.ScoreDisplayMode` is `ScoringMode.Classic` (read by the HUD, the results screen and the song select scores).
/// Presentation Stable with "Stable rules" on shows the Classic score, whatever the score display setting says.
pub fn classic_score() -> bool {
    let _ = cell();
    stable_rules() || CLASSIC_SCORE.load(Ordering::Relaxed)
}

/// Whether the HUD hides during a play (lazer: `OsuSetting.HUDVisibilityMode`: 0 Never, 1 Hide during gameplay, 2 Always).
pub fn hud_visibility() -> u8 {
    let _ = cell();
    HUD_VISIBILITY.load(Ordering::Relaxed) as u8
}

/// Whether fast mode is on (osu-rs's own; starts the settings on the first call).
pub fn fast_mode() -> bool {
    let _ = cell();
    FAST_MODE.load(Ordering::Relaxed)
}

/// Whether the play uses stable's rules: Presentation=Stable and the "Stable rules" setting on (the Classic mod is added to the play's
/// mods, the score display is Classic).
pub fn stable_rules() -> bool {
    let _ = cell();
    PRESENTATION.load(Ordering::Relaxed) == Presentation::Stable.bits() && STABLE_RULES.load(Ordering::Relaxed)
}

/// Presentation=Stable with "Stable rules" on (`on`): the play uses stable's rules as lazer models them, so the Classic mod with lazer's
/// default settings joins the play's mods, unless the play has the mod already (its own settings stay).
pub fn with_stable_rules(mods: &mut osu_core::Mods, on: bool) {
    if on && mods.classic.is_none() {
        mods.classic = Some(osu_core::ClassicMod::default());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_overlay_settings_survive_the_file() {
        let s = Settings {
            menu_cursor_size: 1.8,
            hold_delay: 350.0,
            menu_voice: false,
            song_select_blur: false,
            show_converted_beatmaps: false,
            song_select_collection_filter: "11111111-2222-3333-4444-555555555555".into(),
            display_stars_minimum: 3.4,
            display_stars_maximum: 6.7,
            true_random: true,
            classic_score: true,
            positional: Some(0.6),
            beatmap_hitsounds: Some(false),
            first_combo_break: Some(false),
            ..Settings::default()
        };
        let back = Settings::from_json(&s.to_json(), &Settings::default());
        assert_eq!((back.menu_cursor_size, back.hold_delay, back.positional), (1.8, 350.0, Some(0.6)));
        assert!(!back.menu_voice && !back.song_select_blur && back.true_random && back.classic_score);
        assert!(!back.show_converted_beatmaps);
        assert_eq!(back.song_select_collection_filter, "11111111-2222-3333-4444-555555555555");
        assert_eq!((back.display_stars_minimum, back.display_stars_maximum), (3.4, 6.7));
        assert_eq!(s.to_json()["score_display_mode"], "Classic");
        assert_eq!((back.beatmap_hitsounds, back.first_combo_break), (Some(false), Some(false)));
        // a file without them (written by an older build) keeps the defaults; `null` means lazer's value
        let old = Settings::from_json(&serde_json::json!({"volume_master": 0.5}), &Settings::default());
        assert_eq!((old.menu_cursor_size, old.hold_delay, old.positional, old.menu_voice), (1.0, 200.0, None, true));
        assert!(!old.classic_score, "lazer's default is Standardised");
        // out-of-range values are clamped
        let wild = Settings::from_json(&serde_json::json!({"menu_cursor_size": 9.0, "ui_hold_activation_delay": -5.0}), &Settings::default());
        assert_eq!((wild.menu_cursor_size, wild.hold_delay), (2.0, 0.0));
    }

    /// lazer: `OsuGame.GetFrameworkConfigDefaults` sets `VolumeUniversal`, `VolumeMusic` and `VolumeEffect` to 0.6, and
    /// `OsuConfigManager.InitialiseDefaults` sets `HitsoundVolume` to 0.6.
    #[test]
    fn volume_defaults_are_lazers() {
        let d = Settings::default();
        assert_eq!((d.master, d.music, d.hitsound, d.sample), (0.6, 0.6, 0.6, 0.6));
        // Only the defaults change: a saved value stays as it is.
        let old = Settings::from_json(&json!({"volume_master": 0.5, "volume_music": 0.4, "volume_hitsound": 0.3, "volume_sample": 0.2}), &d);
        assert_eq!((old.master, old.music, old.hitsound, old.sample), (0.5, 0.4, 0.3, 0.2));
    }

    /// lazer: `OsuConfigManager.InitialiseDefaults` defaults `SongSelectSortingMode` to `SortMode.Title` and
    /// `SongSelectGroupMode` to `GroupMode.None`; the stored numbers are the enums' ordinals.
    #[test]
    fn song_select_sort_and_group_modes_default_and_round_trip() {
        let d = Settings::default();
        assert_eq!((d.song_select_sorting_mode, d.song_select_group_mode), (10, 0));
        let s = Settings { song_select_sorting_mode: 6, song_select_group_mode: 4, ..Settings::default() };
        let back = Settings::from_json(&s.to_json(), &Settings::default());
        assert_eq!((back.song_select_sorting_mode, back.song_select_group_mode), (6, 4));
        // A file without them keeps the defaults; out-of-range numbers clamp to the enums' ranges.
        let old = Settings::from_json(&json!({"song_select_sorting_mode": 99, "song_select_group_mode": 99}), &d);
        assert_eq!((old.song_select_sorting_mode, old.song_select_group_mode), (10, 16));
    }

    #[test]
    fn json_round_trip() {
        let s = Settings {
            offset_ms: -12.5,
            skin: Some("My skin".into()),
            frame_limit: FrameLimit::Fps(480),
            display: DisplayMode::Windowed,
            key_left: KeyBinding { scan: 0x1E, label: "A".into() },
            raw_input: false,
            disable_mouse_buttons: false,
            ..Settings::default()
        };
        assert_eq!(Settings::from_json(&s.to_json(), &Settings::default()), s);
    }

    /// The intro flash dims by default, and each choice survives a save and load under its name.
    #[test]
    fn intro_flash_defaults_to_dimmed_and_round_trips() {
        assert_eq!(Settings::default().intro_flash, 1);
        assert_eq!(Settings::default().to_json()["intro_flash"], "Dimmed");
        for (i, name) in ["Full", "Dimmed", "Off"].iter().enumerate() {
            let s = Settings { intro_flash: i as u8, ..Settings::default() };
            assert_eq!(s.to_json()["intro_flash"], *name);
            assert_eq!(Settings::from_json(&s.to_json(), &Settings::default()), s);
        }
    }

    /// The gameplay settings of lazer's defaults (cursor rotation, red fade, no border, map colours, no hold) and a file with them changed.
    #[test]
    fn gameplay_settings_default_and_round_trip() {
        let d = Settings::default();
        assert_eq!((d.cursor_rotation, d.fade_playfield, d.playfield_border, d.require_hold, d.beatmap_colours), (true, true, 0, false, true));
        let s = Settings { cursor_rotation: false, fade_playfield: false, playfield_border: 2, require_hold: true, beatmap_colours: false, ..Settings::default() };
        assert_eq!(Settings::from_json(&s.to_json(), &Settings::default()), s);
        let named = Settings::from_json(&serde_json::json!({"playfield_border_style": "corners"}), &Settings::default());
        assert_eq!(named.playfield_border, 1);
    }

    #[test]
    fn presentation_and_controls_default_to_lazer_and_round_trip() {
        let d = Settings::default();
        assert_eq!((d.presentation, d.controls), (Presentation::Lazer, Controls::Lazer));
        let s = Settings { presentation: Presentation::Stable, controls: Controls::Stable, ..Settings::default() };
        let back = Settings::from_json(&s.to_json(), &Settings::default());
        assert_eq!((back.presentation, back.controls), (Presentation::Stable, Controls::Stable));
        assert_eq!(Presentation::from_bits(Presentation::Stable.bits()), Presentation::Stable);
        assert_eq!(Controls::from_bits(0), Controls::Lazer);
    }

    /// The lock-free display-mode read (per raw mouse report) follows a live change at once, with no
    /// settings copy: the atomic published by `update_live` is what `display_mode` reads.
    #[test]
    fn display_mode_read_follows_a_live_change() {
        let saved = current().display;
        assert_eq!(display_mode(), saved);
        update_live(|s| s.display = DisplayMode::Windowed);
        assert_eq!(display_mode(), DisplayMode::Windowed);
        update_live(|s| s.display = DisplayMode::Borderless);
        assert_eq!(display_mode(), DisplayMode::Borderless);
        update_live(|s| s.display = saved);
        assert_eq!(display_mode(), saved);
        for mode in DisplayMode::CHOICES {
            assert_eq!(DisplayMode::from_bits(mode.bits()), mode);
        }
    }

    #[test]
    fn stable_rules_default_on_and_round_trip() {
        assert!(Settings::default().stable_rules);
        let s = Settings { presentation: Presentation::Stable, stable_rules: false, ..Settings::default() };
        let back = Settings::from_json(&s.to_json(), &Settings::default());
        assert!(!back.stable_rules && back.presentation == Presentation::Stable);
        // a file without the field (written by an older build) keeps the default, on
        let old = Settings::from_json(&json!({"presentation": "stable"}), &Settings::default());
        assert!(old.stable_rules);
        let on = Settings::from_json(&Settings::default().to_json(), &Settings::default());
        assert!(on.stable_rules);
    }

    #[test]
    fn fast_mode_defaults_off_and_round_trips() {
        assert!(!Settings::default().fast_mode);
        let s = Settings { fast_mode: true, ..Settings::default() };
        assert_eq!(s.to_json()["fast_mode"], true);
        let back = Settings::from_json(&s.to_json(), &Settings::default());
        assert!(back.fast_mode);
        // a file without it (written by an older build) keeps the default, off
        let old = Settings::from_json(&json!({"volume_master": 0.5}), &Settings::default());
        assert!(!old.fast_mode);
        // publishing carries it to the live readers at once (the app's own `fast_mode()` getter is the same atomic load)
        publish(&s);
        assert!(osu_lazer::fast_mode::is_on());
        publish(&Settings::default());
        assert!(!osu_lazer::fast_mode::is_on());
    }

    #[test]
    fn an_old_file_without_the_choices_loads_as_lazer() {
        let out = tempfile::tempdir().unwrap();
        let file = out.path().join("settings.json");
        std::fs::write(&file, r#"{"schema": 2, "volume_master": 0.3}"#).unwrap();
        let s = load_from(&file, None, None);
        assert_eq!((s.presentation, s.controls), (Presentation::Lazer, Controls::Lazer));
        assert_eq!(s.master, 0.3);
        // An unknown value keeps the default too.
        let v = json!({"presentation": "bogus", "controls": 3});
        let s = Settings::from_json(&v, &Settings::default());
        assert_eq!((s.presentation, s.controls), (Presentation::Lazer, Controls::Lazer));
    }

    #[test]
    fn bad_values_keep_the_base() {
        let v = json!({"volume_master": "loud", "cursor_size": 99.0, "frame_limit": 3, "key_left": {"scan": 0xE01C, "label": "x"}});
        let s = Settings::from_json(&v, &Settings::default());
        assert_eq!(s.master, 0.6);
        assert_eq!(s.cursor_size, 2.0);
        assert_eq!(s.frame_limit, Settings::default().frame_limit);
        assert_eq!(s.key_left.scan, 0x2C);
    }

    #[test]
    fn seeds_from_lazer_files_and_writes_our_own() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("framework.ini"), "VolumeUniversal = 0.2\nVolumeMusic = 0.28\nVolumeEffect = 1.0\nFrameSync = VSync\nWindowMode = Fullscreen\n").unwrap();
        std::fs::write(dir.path().join("game.ini"), "AudioOffset = -5.5\nGameplayCursorSize = 0.69\nDimLevel = 0.8\nLightenDuringBreaks = False\nToken = SECRET\n").unwrap();
        let out = tempfile::tempdir().unwrap();
        let file = out.path().join("sub").join("settings.json");
        let s = load_from(&file, Some(dir.path()), None);
        assert_eq!((s.master, s.music), (0.2, 0.28));
        assert_eq!(s.offset_ms, -5.5);
        assert_eq!(s.cursor_size, 0.69);
        assert_eq!(s.dim, 0.8);
        assert!(!s.lighten_during_breaks);
        assert_eq!(s.frame_limit, FrameLimit::VSync);
        assert_eq!(s.display, DisplayMode::Fullscreen);
        let text = std::fs::read_to_string(&file).unwrap();
        assert!(!text.contains("SECRET"));
        // The second load reads our file, not lazer's.
        assert_eq!(load_from(&file, None, None), s);
    }

    #[test]
    fn a_file_without_the_lighten_key_takes_lazers_value() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("game.ini"), "LightenDuringBreaks = False\n").unwrap();
        let out = tempfile::tempdir().unwrap();
        let file = out.path().join("settings.json");
        std::fs::write(&file, r#"{"background_dim": 0.5}"#).unwrap();
        let s = load_from(&file, Some(dir.path()), None);
        assert!(!s.lighten_during_breaks);
        assert_eq!(s.dim, 0.5);
        // A file that has the key keeps its own value.
        std::fs::write(&file, r#"{"lighten_during_breaks": true}"#).unwrap();
        assert!(load_from(&file, Some(dir.path()), None).lighten_during_breaks);
    }

    fn fake_stable(dir: &Path, left: &str) -> PathBuf {
        let p = dir.join("osu!.me.cfg");
        std::fs::write(&p, format!("Username = me\nPassword = secret\nkeyOsuLeft = {left}\nkeyOsuRight = B\nkeyPause = Escape\n")).unwrap();
        p
    }

    /// A file main wrote (the hit keys with their scan codes and labels, nothing about a cleared key) loads as it always did, whatever the
    /// key: the semicolon, the ISO backslash 0x56, a plain letter.
    #[test]
    fn a_file_written_by_main_loads_unchanged() {
        let d = Settings::default();
        for (scan, label) in [(0x27u16, "Semicolon"), (0x56, "IntlBackslash"), (0x2C, "Z")] {
            let v = json!({"schema": 2, "key_left": {"scan": scan, "label": label}, "key_right": {"scan": 0x2D, "label": "X"}});
            let s = Settings::from_json(&v, &d);
            assert_eq!((s.key_left.scan, s.key_left.label.as_str()), (scan, label));
            assert_eq!(s.key_right, d.key_right);
        }
        // a code no key has is still refused, as main refuses it
        let v = json!({"key_left": {"scan": 0xE01C, "label": "x"}, "key_right": {"scan": 0, "label": "x"}});
        let s = Settings::from_json(&v, &d);
        assert_eq!((s.key_left.clone(), s.key_right.clone()), (d.key_left.clone(), d.key_right.clone()));
    }

    /// A cleared hit key is written and read back (its scan is the one no key has), and the lock-free readers see no key for it.
    #[test]
    fn a_cleared_hit_key_is_kept_and_matches_no_key() {
        let s = Settings { key_right: KeyBinding { scan: osu_lazer::settings::model::KeyChoice::UNBOUND_SCAN, label: "None".into() }, ..Settings::default() };
        let back = Settings::from_json(&s.to_json(), &Settings::default());
        assert_eq!(back.key_right, s.key_right);
        publish(&back);
        assert_eq!(scan_right(), osu_lazer::settings::model::KeyChoice::UNBOUND_SCAN);
        for code in [winit::keyboard::KeyCode::KeyZ, winit::keyboard::KeyCode::KeyX, winit::keyboard::KeyCode::Semicolon] {
            assert_ne!(scan_of_key(code), Some(scan_right()));
        }
        assert_eq!(button_of_key(winit::keyboard::KeyCode::KeyX), None);
    }

    /// Moving a hit key is told to the game thread once; publishing the same keys again says nothing.
    #[test]
    fn rebinding_a_hit_key_is_reported_once() {
        let mut s = Settings::default();
        publish(&s);
        take_hit_keys_rebound();
        publish(&s);
        assert!(!take_hit_keys_rebound());
        s.key_left = KeyBinding { scan: 0x27, label: "Semicolon".into() };
        publish(&s);
        assert!(take_hit_keys_rebound());
        assert!(!take_hit_keys_rebound());
    }

    #[test]
    fn a_new_file_takes_the_hit_keys_from_stable() {
        let st = tempfile::tempdir().unwrap();
        let cfg = fake_stable(st.path(), "V");
        let out = tempfile::tempdir().unwrap();
        let file = out.path().join("settings.json");
        let s = load_from(&file, None, Some(&cfg));
        assert_eq!((s.key_left.scan, s.key_left.label.as_str()), (0x2F, "V"));
        assert_eq!((s.key_right.scan, s.key_right.label.as_str()), (0x30, "B"));
        let text = std::fs::read_to_string(&file).unwrap();
        assert!(!text.contains("secret") && !text.contains("Password") && !text.contains("Username"), "{text}");
        assert!(text.contains("\"schema\": 2"));
        // Read again: our file now, stable not needed.
        assert_eq!(load_from(&file, None, None), s);
    }

    #[test]
    fn an_older_file_is_migrated_to_stables_keys_once() {
        let st = tempfile::tempdir().unwrap();
        let cfg = fake_stable(st.path(), "V");
        let out = tempfile::tempdir().unwrap();
        let file = out.path().join("settings.json");
        // The user's file as lazer seeded it: C and X, schema 1, and a volume that must survive.
        std::fs::write(&file, r#"{"schema": 1, "volume_master": 0.3, "key_left": {"scan": 46, "label": "C"}, "key_right": {"scan": 45, "label": "X"}}"#).unwrap();
        let s = load_from(&file, None, Some(&cfg));
        assert_eq!((s.key_left.label.as_str(), s.key_right.label.as_str()), ("V", "B"));
        assert_eq!(s.master, 0.3);
        // It was written back as schema 2, so a key the player changes afterwards is kept.
        let mut mine = s.clone();
        mine.key_left = KeyBinding { scan: 0x1E, label: "A".into() };
        save_to(&file, &mine).unwrap();
        let again = load_from(&file, None, Some(&cfg));
        assert_eq!(again.key_left.label, "A");
    }

    #[test]
    fn the_migration_waits_when_stable_is_not_there_and_unknown_names_keep_the_key() {
        let out = tempfile::tempdir().unwrap();
        let file = out.path().join("settings.json");
        std::fs::write(&file, r#"{"key_left": {"scan": 46, "label": "C"}}"#).unwrap();
        let s = load_from(&file, None, None);
        assert_eq!(s.key_left.label, "C");
        assert!(!std::fs::read_to_string(&file).unwrap().contains("schema"), "not rewritten, so it migrates later");
        let st = tempfile::tempdir().unwrap();
        let cfg = fake_stable(st.path(), "Nonsense");
        let s = load_from(&file, None, Some(&cfg));
        assert_eq!(s.key_left.label, "C", "an unknown name keeps the current key");
        assert_eq!(s.key_right.label, "B");
    }

    /// A truncated settings file is not replaced by the defaults: its bytes wait at `<name>.bad` (recoverable
    /// by hand), the defaults are saved at the path, and the next load reads them.
    #[test]
    fn a_corrupt_settings_file_keeps_its_bytes_aside() {
        let out = tempfile::tempdir().unwrap();
        let file = out.path().join("settings.json");
        let torn = br#"{"schema": 2, "volume_master": 0.25, "skin": "Mi"#;
        std::fs::write(&file, torn).unwrap();
        let s = load_from(&file, None, None);
        assert_eq!(s.master, Settings::default().master, "the defaults, not the torn 0.25");
        assert_eq!(std::fs::read(file.with_file_name("settings.json.bad")).unwrap().as_slice(), torn.as_slice(), "the corrupt bytes survive aside");
        assert_eq!(load_from(&file, None, None), s, "the saved defaults load next time");
    }

    /// Bytes that are not even text take the same path: preserved aside, defaults saved.
    #[test]
    fn a_non_text_settings_file_keeps_its_bytes_aside() {
        let out = tempfile::tempdir().unwrap();
        let file = out.path().join("settings.json");
        let junk = [0xFFu8, 0xFE, 0x00, 0x41];
        std::fs::write(&file, junk).unwrap();
        let s = load_from(&file, None, None);
        assert_eq!(s, Settings::default());
        assert_eq!(std::fs::read(file.with_file_name("settings.json.bad")).unwrap().as_slice(), junk.as_slice());
        // an existing .bad is kept, the new bytes go to the next free name
        std::fs::write(&file, junk).unwrap();
        load_from(&file, None, None);
        assert_eq!(std::fs::read(file.with_file_name("settings.json.bad-2")).unwrap().as_slice(), junk.as_slice());
        assert_eq!(std::fs::read(file.with_file_name("settings.json.bad")).unwrap().as_slice(), junk.as_slice());
    }

    #[test]
    fn saving_preserves_corrupt_settings_or_leaves_the_original_in_place() {
        let out = tempfile::tempdir().unwrap();
        let path = out.path().join("settings.json");
        let corrupt = b"{invalid settings";
        std::fs::write(&path, corrupt).unwrap();
        save_to(&path, &Settings::default()).unwrap();
        assert_eq!(std::fs::read(path.with_file_name("settings.json.bad")).unwrap(), corrupt);

        for n in 2..=100 {
            std::fs::write(path.with_file_name(format!("settings.json.bad-{n}")), b"older backup").unwrap();
        }
        std::fs::write(&path, corrupt).unwrap();
        assert!(save_to(&path, &Settings::default()).is_err());
        assert_eq!(std::fs::read(&path).unwrap(), corrupt);
    }

    /// A path that cannot be read at all (here: a folder where the file should be) is left untouched: the
    /// defaults come back in memory only and nothing is written over it.
    #[test]
    fn an_unreadable_settings_path_is_left_untouched() {
        let out = tempfile::tempdir().unwrap();
        let file = out.path().join("settings.json");
        std::fs::create_dir(&file).unwrap();
        let s = load_from(&file, None, None);
        assert_eq!(s, Settings::default());
        assert!(file.is_dir(), "the folder is still there");
        assert!(std::fs::read_dir(&file).unwrap().next().is_none(), "nothing was written into it");
    }

    #[test]
    fn command_line_wins() {
        let mut a = crate::args::parse(["--offset".to_string(), "7".to_string(), "--volume".to_string(), "0.5".to_string()].into_iter()).unwrap();
        let s = Settings { offset_ms: 3.0, master: 0.9, music: 0.4, frame_limit: FrameLimit::Fps(240), ..Settings::default() };
        s.apply_to_args(&mut a);
        assert_eq!(a.offset, 7.0);
        assert_eq!(a.volume, Some(0.5));
        assert_eq!(a.music_volume, Some(0.4));
        assert_eq!(a.fps_cap, Some(240.0));
    }

    #[test]
    fn prefer_24_hour_default_follows_the_system_pattern_and_a_saved_choice_wins() {
        use osu_lazer::settings::model::prefers_24_hour_for_pattern as p;
        // lazer: `!ShortTimePattern.Contains("tt")`: en-US "h:mm tt" is 12-hour, en-GB/de-DE "HH:mm" and "H:mm" are 24-hour
        assert!(!p("h:mm tt") && !p("hh:mm tt") && p("HH:mm") && p("H:mm"));
        // a fresh Settings takes the system's value; a saved choice (either way) is kept
        let sys = system_prefers_24_hour();
        assert_eq!(Settings::default().prefer_24_hour, sys);
        for saved in [true, false] {
            let s = Settings { prefer_24_hour: saved, ..Settings::default() };
            assert_eq!(Settings::from_json(&s.to_json(), &Settings::default()).prefer_24_hour, saved);
        }
        // the panel's revert default is the system's too
        let m = osu_lazer::settings::model::SettingsModel::new(&["a"], &["b"], (osu_lazer::settings::model::KeyChoice::none(), osu_lazer::settings::model::KeyChoice::none()));
        assert_eq!(m.flag("prefer_24_hour").get(), sys);
        assert!(m.flag("prefer_24_hour").is_default());
    }

    /// lazer defaults: the Windows key is disabled in play, the cursor is confined during gameplay, sensitivity 1;
    /// each survives the file (the confine mode under its enum name) and old files keep the defaults.
    #[test]
    fn the_input_modes_default_to_lazers_and_round_trip() {
        let d = Settings::default();
        assert_eq!((d.disable_win_key, d.confine_mouse, d.sensitivity), (true, 1, 1.0));
        let s = Settings { disable_win_key: false, confine_mouse: 2, sensitivity: 2.5, ..Settings::default() };
        assert_eq!(Settings::from_json(&s.to_json(), &d), s);
        assert_eq!(s.to_json()["confine_mouse_mode"], "Always");
        let old = Settings::from_json(&json!({"confine_mouse_mode": "never", "cursor_sensitivity": 99.0}), &d);
        assert_eq!((old.confine_mouse, old.sensitivity, old.disable_win_key), (0, 10.0, true));
        let absent = Settings::from_json(&json!({"volume_master": 0.5}), &d);
        assert_eq!((absent.confine_mouse, absent.sensitivity, absent.disable_win_key), (1, 1.0, true));
    }

    #[test]
    fn a_settings_file_with_a_removed_key_still_loads() {
        // The threaded-renderer key was removed (2026-12-09): old files that still carry it must load fine (it is ignored).
        let key = ["render", "_thread"].concat();
        let mut v = serde_json::json!({ "schema": 2, "volume_master": 0.5 });
        v.as_object_mut().unwrap().insert(key.clone(), serde_json::Value::Bool(true));
        let out = tempfile::tempdir().unwrap();
        let file = out.path().join("settings.json");
        std::fs::write(&file, v.to_string()).unwrap();
        let s = load_from(&file, None, None);
        assert_eq!(s.master, 0.5);
        // and saving writes no such key back out
        save_to(&file, &s).unwrap();
        let text = std::fs::read_to_string(&file).unwrap();
        assert!(!text.contains(&key), "the removed key is not written again: {text}");
    }
}
