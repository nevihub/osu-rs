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
use std::sync::atomic::{AtomicBool, AtomicI32, AtomicU16, AtomicU32, AtomicU64, AtomicU8, Ordering};
use std::sync::{Mutex, OnceLock};

/// What limits the frame rate.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FrameLimit {
    Unlimited,
    Fps(u32),
    VSync,
    Limit2x,
    Limit4x,
    Limit8x,
    VSyncVRR,
}

impl FrameLimit {
    pub const CHOICES: [Self; 9] = [Self::Unlimited, Self::Fps(240), Self::Fps(480), Self::Fps(1000), Self::VSync,
        Self::Limit2x, Self::Limit4x, Self::Limit8x, Self::VSyncVRR];

    /// lazer: FrameSync.cs, in its order.
    const LAZER_CHOICES: [Self; 6] = [Self::VSync, Self::VSyncVRR, Self::Limit2x, Self::Limit4x, Self::Limit8x, Self::Unlimited];

    /// What this edition's dropdown and hotkey offer.
    pub fn choices() -> &'static [Self] {
        if crate::edition::pure() { &Self::LAZER_CHOICES } else { &Self::CHOICES }
    }

    pub(crate) fn choices_with_current(self) -> Vec<Self> {
        let mut choices = Self::choices().to_vec();
        if !choices.contains(&self) {
            choices.push(self);
        }
        choices
    }

    pub(crate) fn labels(choices: &[Self], editing: Option<&FpsEntry>) -> Vec<String> {
        let mut labels: Vec<_> = choices.iter().map(|f| f.label()).collect();
        if !crate::edition::pure() {
            labels.push(editing.map_or_else(|| "Custom FPS...".into(), FpsEntry::label));
        }
        labels
    }

    pub fn label(self) -> String {
        match self {
            // lazer: FrameSync.cs descriptions
            Self::Unlimited if crate::edition::pure() => "Basically unlimited".into(),
            Self::VSyncVRR if crate::edition::pure() => "VSync (VRR low latency)".into(),
            Self::Unlimited => "Unlimited".into(),
            Self::Fps(n) => format!("{n} fps"),
            Self::VSync => "VSync".into(),
            Self::VSyncVRR => "VSync (VRR)".into(),
            Self::Limit2x => "2x refresh rate".into(),
            Self::Limit4x => "4x refresh rate".into(),
            Self::Limit8x => "8x refresh rate".into(),
        }
    }

    // lazer: GameHost.updateFrameSyncMode and setVSyncMode. Single-thread mode
    // shares the draw limiter. The normal (non-benchmark) ceiling is 1000 Hz.
    pub fn cap_at(self, hz: f64) -> Option<f64> {
        let hz = if hz > 0.0 { hz } else { 60.0 };
        let target = match self {
            Self::Unlimited if crate::edition::pure() => 1000.0,
            Self::Unlimited => return None,
            Self::Fps(n) => return Some(f64::from(n)),
            Self::VSync => 1000.0,
            Self::VSyncVRR => (hz * 0.985).min((hz - 2.0).max(0.0)),
            Self::Limit2x => hz * 2.0,
            Self::Limit4x => hz * 4.0,
            Self::Limit8x => hz * 8.0,
        };
        Some(target.min(1000.0))
    }

    // lazer: GameHost.setVSyncMode sets the draw thread's Renderer.VerticalSync.
    pub fn present(self) -> osu_render::PresentPreference {
        use osu_render::PresentPreference::{LowestLatency, Vsync};
        if matches!(self, Self::VSync | Self::VSyncVRR) { Vsync } else { LowestLatency }
    }

    // lazer: FrameSync.cs. "Basically unlimited" uses the framework's 1000 Hz ceiling.
    // The extended edition's own "unlimited" is a fully uncapped play; Pure's has the framework's ceiling.
    pub fn from_lazer(name: &str) -> Option<Self> {
        match name {
            "Unlimited" if crate::edition::pure() => Some(Self::Unlimited),
            "Unlimited" => Some(Self::Fps(1000)),
            _ => Self::PRESETS.iter().find(|(_, s)| *s == name).map(|p| p.0),
        }
    }

    const PRESETS: [(Self, &'static str); 5] = [
        (Self::VSync, "VSync"), (Self::VSyncVRR, "VSyncVRR"), (Self::Limit2x, "Limit2x"),
        (Self::Limit4x, "Limit4x"), (Self::Limit8x, "Limit8x"),
    ];

    fn to_json(self) -> Value {
        match self {
            Self::Unlimited => json!("unlimited"),
            Self::Fps(n) => json!(n),
            Self::VSync => json!("vsync"),
            _ => json!(Self::PRESETS.iter().find(|(v, _)| *v == self).expect("frame preset").1),
        }
    }

    fn from_json(v: &Value) -> Option<Self> {
        match v {
            Value::String(s) if s.eq_ignore_ascii_case("unlimited") => Some(Self::Unlimited),
            Value::String(s) if s.eq_ignore_ascii_case("vsync") => Some(Self::VSync),
            Value::String(s) => Self::from_lazer(s),
            Value::Number(n) => n.as_u64().filter(|n| CUSTOM_FPS.contains(n)).map(|n| Self::Fps(n as u32)),
            _ => None,
        }
    }

    fn bits(self) -> u64 {
        if let Self::Fps(n) = self { FRAME_LIMIT_FPS_TAG | u64::from(n) }
        else { Self::CHOICES.iter().position(|&f| f == self).expect("frame preset") as u64 }
    }

    fn from_bits(b: u64) -> Self {
        if b & FRAME_LIMIT_FPS_TAG != 0 { Self::Fps(b as u32) } else { Self::CHOICES[b as usize] }
    }
}

const CUSTOM_FPS: std::ops::RangeInclusive<u64> = 30..=10_000;

/// Both panels edit the dropdown's last row without changing the live cap until Enter.
#[derive(Default)]
pub(crate) struct FpsEntry(String);

impl FpsEntry {
    fn value(&self) -> Option<FrameLimit> {
        let n = self.0.parse::<u64>().ok()?;
        CUSTOM_FPS.contains(&n).then_some(FrameLimit::Fps(n as u32))
    }

    pub(crate) fn label(&self) -> String {
        if self.value().is_some() {
            format!("{} fps (Enter to save)", self.0)
        } else {
            format!("{}|  (30-10000 fps)", self.0)
        }
    }

    pub(crate) fn type_digits(&mut self, text: &str) {
        if self.0.len() + text.len() <= 5 && text.bytes().all(|b| b.is_ascii_digit()) {
            self.0.push_str(text);
        }
    }

    /// Returns true when editing has ended.
    pub(crate) fn key(&mut self, code: winit::keyboard::KeyCode, text: Option<&str>) -> bool {
        use winit::keyboard::KeyCode;
        match code {
            KeyCode::Escape => return true,
            KeyCode::Enter | KeyCode::NumpadEnter => {
                if let Some(limit) = self.value() {
                    update(|s| s.frame_limit = limit);
                    return true;
                }
            }
            KeyCode::Backspace => { self.0.pop(); }
            _ => {
                if let Some(t) = text {
                    self.type_digits(t);
                }
            }
        }
        false
    }
}

const FRAME_LIMIT_UNLIMITED: u64 = 0;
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
    /// lazer: OsuConfigManager.cs OsuSetting.VolumeInactive, multiplied with the master level.
    pub inactive_volume: f64,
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
    /// lazer: OsuSetting.BlurLevel, independent of the song select check box.
    pub blur: f32,
    pub frame_limit: FrameLimit,
    pub key_left: KeyBinding,
    pub key_right: KeyBinding,
    pub exclusive_audio: bool,
    /// Selected audio output device endpoint ID (`None` = system default).
    pub output_device: Option<String>,
    pub output_device_name: Option<String>,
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
    /// lazer: `OsuRulesetSetting.ReplayClickMarkersEnabled` (default off): the replay analysis overlay's click markers.
    pub replay_click_markers: bool,
    /// lazer: `OsuRulesetSetting.ReplayFrameMarkersEnabled` (default off): the replay analysis overlay's frame markers.
    pub replay_frame_markers: bool,
    /// lazer: `OsuRulesetSetting.ReplayCursorPathEnabled` (default off): the replay analysis overlay's cursor path.
    pub replay_cursor_path: bool,
    /// lazer: `OsuRulesetSetting.ReplayCursorHideEnabled` (default off): the gameplay cursor is hidden while watching a replay.
    pub replay_hide_cursor: bool,
    /// lazer: `OsuRulesetSetting.ReplayAnalysisDisplayLength` (default 800 ms, 200..2000 step 200): how long analysis markers stay.
    pub replay_display_length: i32,
    /// osu-rs practice tool: the slider dev overlay (follow ring, ball, judged end, ticks). Default off.
    pub slider_dev: bool,
    /// osu-rs practice tool: the watched replay's timeline marks (event ticks and the difficulty
    /// graph) on the song progress bar. Default on (it is the reason to open a replay).
    pub replay_timeline_marks: bool,
    /// How long a hold-to-confirm button is held, in ms (lazer: `UIHoldActivationDelay`, default 200).
    pub hold_delay: f64,
    /// The "welcome" voice of the intro (lazer: `MenuVoice`, default on).
    pub menu_voice: bool,
    /// The tip line at the bottom of the main menu (lazer: `OsuSetting.MenuTips`, default on).
    pub menu_tips: bool,
    /// The themed osu! track plays at the menu (lazer: `MenuMusic`, default on); off: a random library beatmap.
    pub menu_music: bool,
    /// Always show the gameplay leaderboard (lazer: GameplayLeaderboard, default on).
    pub gameplay_leaderboard: bool,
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
    /// The beatmap offset is adjusted from the last play on the loader (lazer:
    /// `OsuSetting.AutomaticallyAdjustBeatmapOffset`, default off); `None`: lazer's `game.ini`.
    pub auto_adjust_beatmap_offset: Option<bool>,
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
    /// Include diagnostics when the FPS display is enabled.
    pub full_stats: bool,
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
    /// osu-rs's own (a practice tool): a folder watched for new `.osr` files while
    /// in the menu, read only (see `replay_watch`). `None`: off, the default.
    pub watch_replays: Option<String>,
    /// osu-rs's own (a practice tool): the hit-error readout (UR, last-second UR, mean)
    /// near the timing meter while a replay is watched. Default on.
    pub replay_hit_error_readout: bool,
}

impl Default for Settings {
    fn default() -> Self {
        let mut s = Self {
            offset_ms: 0.0,
            // lazer: OsuGame.GetFrameworkConfigDefaults overrides the framework's VolumeUniversal, VolumeMusic and
            // VolumeEffect defaults (1.0 in FrameworkConfigManager) with 0.6; OsuConfigManager defaults HitsoundVolume to 0.6.
            master: 0.6,
            inactive_volume: 0.25,
            music: 0.6,
            hitsound: 0.6,
            sample: 0.6,
            skin: None,
            cursor_size: 1.0,
            dim: 1.0,
            blur: 0.0,
            frame_limit: FrameLimit::Fps(1000), // user decision 2026-12-07 (lazer: 2x refresh)
            key_left: KeyBinding { scan: 0x2C, label: "Z".into() },
            key_right: KeyBinding { scan: 0x2D, label: "X".into() },
            exclusive_audio: false,
            output_device: None,
            output_device_name: None,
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
            replay_click_markers: false,
            replay_frame_markers: false,
            replay_cursor_path: false,
            replay_hide_cursor: false,
            replay_display_length: 800,
            slider_dev: false,
            replay_timeline_marks: true,
            menu_voice: true,
            menu_tips: true,
            menu_music: true,
            gameplay_leaderboard: true,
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
            auto_adjust_beatmap_offset: None,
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
            full_stats: false,
            background_source: 0,
            seasonal: 1,
            clock_mode: "Full".into(),
            online_downloads: false,
            mirror_url: osu_mirror::DEFAULT_BASE_URL.into(),
            show_fps: false,
            hw_video: true,
            windowed_size: [1366, 768],
            fullscreen_size: [9999, 9999],
            watch_replays: None,
            replay_hit_error_readout: true,
        };
        if crate::edition::pure() {
            // lazer: FrameworkConfigManager.cs FrameworkConfigManager.InitialiseDefaults
            s.frame_limit = FrameLimit::Limit2x;
            s.display = DisplayMode::Windowed;
            // lazer: OsuConfigManager.cs OsuConfigManager.InitialiseDefaults
            s.dim = 0.7;
            s.hit_lighting = true;
            s.key_overlay = false;
        }
        crate::edition::constrain(&mut s);
        s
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
    /// Index in osu_lazer::settings::model::FPS_DISPLAY, shared by both settings panels.
    pub fn fps_display(&self) -> usize {
        if !self.show_fps { 0 } else if self.full_stats { 2 } else { 1 }
    }

    pub fn set_fps_display(&mut self, index: usize) {
        self.show_fps = matches!(index, 1 | 2);
        self.full_stats = index == 2;
    }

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
            "volume_inactive": self.inactive_volume,
            "volume_music": self.music,
            "volume_hitsound": self.hitsound,
            "volume_sample": self.sample,
            "skin": self.skin,
            "cursor_size": self.cursor_size,
            "background_dim": self.dim,
            "background_blur": self.blur,
            "frame_limit": self.frame_limit.to_json(),
            "key_left": { "scan": self.key_left.scan, "label": self.key_left.label },
            "key_right": { "scan": self.key_right.scan, "label": self.key_right.label },
            "exclusive_audio": self.exclusive_audio,
            "output_device": self.output_device,
            "output_device_name": self.output_device_name,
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
            "replay_click_markers_enabled": self.replay_click_markers,
            "replay_frame_markers_enabled": self.replay_frame_markers,
            "replay_cursor_path_enabled": self.replay_cursor_path,
            "replay_cursor_hide_enabled": self.replay_hide_cursor,
            "replay_analysis_display_length": self.replay_display_length,
            "slider_dev": self.slider_dev,
            "replay_timeline_marks": self.replay_timeline_marks,
            "menu_voice": self.menu_voice,
            "menu_tips": self.menu_tips,
            "menu_music": self.menu_music,
            "gameplay_leaderboard": self.gameplay_leaderboard,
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
            "automatically_adjust_beatmap_offset": self.auto_adjust_beatmap_offset,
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
            "full_stats": self.show_fps && self.full_stats,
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
            "watch_replays_folder": self.watch_replays,
            "replay_hit_error_readout": self.replay_hit_error_readout,
        })
    }

    /// Settings from JSON; a missing or unusable value keeps `base`'s.
    pub fn from_json(v: &Value, base: &Settings) -> Settings {
        let mut s = base.clone();
        let flag = |k: &str| v.get(k).and_then(Value::as_bool);
        let f = |k: &str| v.get(k).and_then(Value::as_f64);
        if let Some(x) = f("offset_ms") {
            s.offset_ms = clamp(x, -500.0, 500.0);
        }
        if let Some(x) = f("volume_master") {
            s.master = clamp(x, 0.0, 1.0) as f32;
        }
        if let Some(x) = f("volume_inactive") {
            s.inactive_volume = clamp(x, 0.0, 1.0);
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
        if let Some(x) = f("background_blur") {
            s.blur = clamp(x, 0.0, 1.0) as f32;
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
        s.exclusive_audio = flag("exclusive_audio").unwrap_or(s.exclusive_audio);
        if let Some(d) = v.get("output_device").and_then(Value::as_str).filter(|s| !s.is_empty()) {
            s.output_device = Some(d.to_string());
            s.output_device_name = v.get("output_device_name").and_then(Value::as_str).filter(|n| !n.is_empty()).map(str::to_owned);
        }
        if let Some(l) = v.get("language").and_then(Value::as_str).filter(|s| !s.is_empty()) {
            s.language = l.to_string();
        }
        s.raw_input = flag("raw_input").unwrap_or(s.raw_input);
        s.disable_win_key = flag("gameplay_disable_windows_key").unwrap_or(s.disable_win_key);
        if let Some(m) = v.get("confine_mouse_mode").and_then(Value::as_str) {
            s.confine_mouse = ["never", "duringgameplay", "always"].iter().position(|n| m.eq_ignore_ascii_case(n)).unwrap_or(usize::from(s.confine_mouse)) as u8;
        }
        if let Some(x) = f("cursor_sensitivity") {
            s.sensitivity = clamp(x, 0.1, 10.0);
        }
        s.disable_mouse_buttons = flag("mouse_disable_buttons").unwrap_or(s.disable_mouse_buttons);
        s.auto_cursor_size = flag("auto_cursor_size").unwrap_or(s.auto_cursor_size);
        s.hit_lighting = flag("hit_lighting").unwrap_or(s.hit_lighting);
        s.lighten_during_breaks = flag("lighten_during_breaks").unwrap_or(s.lighten_during_breaks);
        if let Some(m) = v.get("presentation").and_then(Value::as_str).and_then(Presentation::from_name) {
            s.presentation = m;
        }
        if let Some(m) = v.get("controls").and_then(Value::as_str).and_then(Controls::from_name) {
            s.controls = m;
        }
        s.stable_rules = flag("stable_rules").unwrap_or(s.stable_rules);
        s.show_loader = flag("show_player_loader").unwrap_or(s.show_loader);
        s.fast_mode = flag("fast_mode").unwrap_or(s.fast_mode);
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
        s.show_hold_button = flag("always_show_hold_for_menu_button").unwrap_or(s.show_hold_button);
        s.key_overlay = flag("key_overlay").unwrap_or(s.key_overlay);
        s.replay_overlay = flag("replay_settings_overlay").unwrap_or(s.replay_overlay);
        s.replay_click_markers = flag("replay_click_markers_enabled").unwrap_or(s.replay_click_markers);
        s.replay_frame_markers = flag("replay_frame_markers_enabled").unwrap_or(s.replay_frame_markers);
        s.replay_cursor_path = flag("replay_cursor_path_enabled").unwrap_or(s.replay_cursor_path);
        s.replay_hide_cursor = flag("replay_cursor_hide_enabled").unwrap_or(s.replay_hide_cursor);
        if let Some(x) = f("replay_analysis_display_length") {
            // lazer: the BindableInt's range and precision (200..2000, step 200, half to even via the model's rounding)
            let v = (x.clamp(200.0, 2000.0) / 200.0).round_ties_even() * 200.0;
            s.replay_display_length = v.clamp(200.0, 2000.0) as i32;
        }
        s.slider_dev = flag("slider_dev").unwrap_or(s.slider_dev);
        s.replay_timeline_marks = flag("replay_timeline_marks").unwrap_or(s.replay_timeline_marks);
        if let Some(x) = f("ui_hold_activation_delay") {
            s.hold_delay = clamp(x, 0.0, 500.0);
        }
        s.menu_voice = flag("menu_voice").unwrap_or(s.menu_voice);
        s.menu_tips = flag("menu_tips").unwrap_or(s.menu_tips);
        s.gameplay_leaderboard = flag("gameplay_leaderboard").unwrap_or(s.gameplay_leaderboard);
        s.menu_music = flag("menu_music").unwrap_or(s.menu_music);
        s.show_unicode = flag("show_unicode").unwrap_or(s.show_unicode);
        s.prefer_24_hour = flag("prefer_24_hour_time").unwrap_or(s.prefer_24_hour);
        if let Some(m) = v.get("toolbar_clock_display_mode").and_then(Value::as_str).and_then(osu_lazer::toolbar::ClockDisplayMode::from_name) {
            s.clock_mode = m.name().to_string();
        }
        s.online_downloads = flag("online_downloads").unwrap_or(s.online_downloads);
        if let Some(u) = v.get("mirror_url").and_then(Value::as_str).map(str::trim).filter(|u| !u.is_empty()) {
            s.mirror_url = u.to_string();
        }
        s.song_select_blur = flag("song_select_background_blur").unwrap_or(s.song_select_blur);
        s.show_converted_beatmaps = flag("show_converted_beatmaps").unwrap_or(s.show_converted_beatmaps);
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
        s.mod_hotkeys_classic = flag("mod_select_hotkeys_classic").unwrap_or(s.mod_hotkeys_classic);
        s.mod_search_active = flag("mod_select_text_search_starts_active").unwrap_or(s.mod_search_active);
        s.true_random = flag("random_select_true_random").unwrap_or(s.true_random);
        s.beatmap_colours = flag("beatmap_colours").unwrap_or(s.beatmap_colours);
        s.beatmap_skins = flag("beatmap_skins").unwrap_or(s.beatmap_skins);
        s.require_hold = flag("always_require_holding_for_pause").unwrap_or(s.require_hold);
        s.mouse_disable_wheel = flag("mouse_disable_wheel").unwrap_or(s.mouse_disable_wheel);
        s.cursor_rotation = flag("cursor_rotation").unwrap_or(s.cursor_rotation);
        s.fade_playfield = flag("fade_playfield_when_health_low").unwrap_or(s.fade_playfield);
        s.snaking_in = flag("snaking_in_sliders").unwrap_or(s.snaking_in);
        s.snaking_out = flag("snaking_out_sliders").unwrap_or(s.snaking_out);
        s.hit_animations = flag("hit_animations").unwrap_or(s.hit_animations);
        s.cursor_trail = flag("show_cursor_trail").unwrap_or(s.cursor_trail);
        s.cursor_ripples = flag("show_cursor_ripples").unwrap_or(s.cursor_ripples);
        s.first_object_vis = flag("increase_first_object_visibility").unwrap_or(s.first_object_vis);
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
        if v.get("automatically_adjust_beatmap_offset").is_some() {
            s.auto_adjust_beatmap_offset = flag("automatically_adjust_beatmap_offset");
        }
        if v.get("always_play_first_combo_break").is_some() {
            s.first_combo_break = flag("always_play_first_combo_break");
        }
        if let Some(m) = v.get("display_mode").and_then(Value::as_str).and_then(DisplayMode::from_name) {
            s.display = m;
        }
        s.check_updates = flag("check_for_updates").unwrap_or(s.check_updates);
        s.startup_tips = flag("startup_tips").unwrap_or(s.startup_tips);
        s.fullscreen_tip_seen = flag("fullscreen_tip_seen").unwrap_or(s.fullscreen_tip_seen);
        s.skin_browser = flag("skin_browser").unwrap_or(s.skin_browser);
        if let Some(r) = v.get("release_stream").and_then(Value::as_str) {
            s.release_beta = !r.eq_ignore_ascii_case("release");
        }
        let pick = |key: &str, names: &[&str]| {
            let r = v.get(key).and_then(Value::as_str)?;
            names.iter().position(|n| n.eq_ignore_ascii_case(r)).map(|i| i as u8)
        };
        s.screenshot_cursor = flag("screenshot_cursor").unwrap_or(s.screenshot_cursor);
        if let Some(i) = pick("screenshot_format", &["Jpg", "Png"]) {
            s.screenshot_png = i == 1;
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
        s.show_fps = flag("show_fps").unwrap_or(s.show_fps);
        // The old stats_overlay_style only styled a temporary overlay. It never enabled it.
        s.full_stats = s.show_fps && flag("full_stats").unwrap_or(false);
        s.hw_video = flag("use_hardware_acceleration").unwrap_or(s.hw_video);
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
        if let Some(k) = v.get("watch_replays_folder") {
            s.watch_replays = k.as_str().filter(|n| !n.is_empty()).map(str::to_string);
        }
        s.replay_hit_error_readout = flag("replay_hit_error_readout").unwrap_or(s.replay_hit_error_readout);
        crate::edition::constrain(&mut s);
        s
    }

    /// What `fps_cap` of the play's arguments is for this frame limit.
    pub fn fps_cap(&self) -> Option<f64> {
        self.frame_limit.cap_at(crate::fps_view::monitor_hz())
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
        // `--watch-replays` wins over the saved folder, as the skin does.
        if a.watch_replays.is_none() {
            a.watch_replays = self.watch_replays.as_ref().map(PathBuf::from);
        }
        a.exclusive_in_play |= self.exclusive_audio;
        a.slider_dev |= self.slider_dev;
        if a.slider_dev {
            SLIDER_DEV.store(true, Ordering::Relaxed);
        }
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
/// `ConfineMouseMode` (game.ini) and the selected skin's name. Pure also imports gameplay
/// preferences and the mouse handler once. Later launches use the player's own saved choices.
pub fn seed_from_lazer(dir: &Path, skin: Option<String>) -> Settings {
    // lazer: OsuConfigManager.cs OsuConfigManager.InitialiseDefaults
    let mut d = Settings::default();
    let play_flags = [
        ("MouseDisableButtons", &mut d.disable_mouse_buttons),
        ("MouseDisableWheel", &mut d.mouse_disable_wheel),
        ("AutoCursorSize", &mut d.auto_cursor_size),
        ("CursorRotation", &mut d.cursor_rotation),
        ("BeatmapSkins", &mut d.beatmap_skins),
        ("BeatmapColours", &mut d.beatmap_colours),
        ("FadePlayfieldWhenHealthLow", &mut d.fade_playfield),
        ("KeyOverlay", &mut d.key_overlay),
        ("GameplayLeaderboard", &mut d.gameplay_leaderboard),
        ("IncreaseFirstObjectVisibility", &mut d.first_object_vis),
        ("AlwaysRequireHoldingForPause", &mut d.require_hold),
        ("ReplaySettingsOverlay", &mut d.replay_overlay),
    ];
    // game.ini holds a login token: only the keys below are streamed out of it (osu-library's allowlisted reader), never the file
    let mut framework_keys = AudioSettings::FRAMEWORK_KEYS.to_vec();
    framework_keys.extend(["FrameSync", "WindowMode", "WindowedSize", "SizeFullscreen", "HardwareVideoDecoder"]);
    let mut game_keys = AudioSettings::GAME_KEYS.to_vec();
    if crate::edition::pure() {
        game_keys.extend(play_flags.iter().map(|(key, _)| *key));
        game_keys.extend(["MenuCursorSize", "UIHoldActivationDelay"]);
    }
    game_keys.extend(["VolumeInactive", "AudioOffset", "GameplayCursorSize", "DimLevel", "HitLighting", "LightenDuringBreaks", "ShowFpsDisplay", "GameplayDisableWinKey", "ConfineMouseMode", "MenuTips"]);
    let framework = osu_library::read_ini_allowlisted(&dir.join("framework.ini"), &framework_keys);
    let game = osu_library::read_ini_allowlisted(&dir.join("game.ini"), &game_keys);
    let a = AudioSettings::from_text(&framework, &game);
    if crate::edition::pure() {
        for (key, target) in play_flags {
            if let Some(value) = ini_value(&game, key)
                && let Ok(flag) = value.to_ascii_lowercase().parse::<bool>()
            {
                *target = flag;
            }
        }
        // lazer: MouseHandler.cs MouseHandler.UseRelativeMode / Sensitivity
        if let Ok(bytes) = std::fs::read(dir.join("input.json"))
            && let Ok(input) = serde_json::from_slice::<Value>(&bytes)
            && let Some(handlers) = input["InputHandlers"].as_array()
            && let Some(mouse) = handlers.iter().find(|h| h["Description"] == "Mouse")
        {
            d.raw_input = mouse["UseRelativeMode"].as_bool().unwrap_or(d.raw_input);
            if let Some(v) = mouse["Sensitivity"].as_f64() {
                d.sensitivity = clamp(v, 0.1, 10.0);
            }
        }
    }
    // Missing volumes keep OsuGame.GetFrameworkConfigDefaults (0.6).
    let master = if ini_value(&framework, "VolumeUniversal").is_some() { a.master } else { d.master };
    let music = if ini_value(&framework, "VolumeMusic").is_some() { a.music } else { d.music };
    let mut s = Settings { master, music, hitsound: a.hitsound, skin, ..d };
    let num = |t: &str, k: &str| ini_value(t, k).and_then(|v| v.parse::<f64>().ok());
    if let Some(x) = num(&game, "MenuCursorSize").filter(|x| x.is_finite()) {
        s.menu_cursor_size = clamp(x, 0.5, 2.0) as f32;
    }
    if let Some(x) = num(&game, "UIHoldActivationDelay").filter(|x| x.is_finite()) {
        s.hold_delay = clamp(x, 0.0, 500.0);
    }
    if let Some(x) = num(&game, "VolumeInactive").filter(|x| x.is_finite()) {
        s.inactive_volume = clamp(x, 0.0, 1.0);
    }
    if let Some(x) = num(&game, "AudioOffset") {
        s.offset_ms = clamp(x, -500.0, 500.0);
    }
    if let Some(x) = num(&game, "GameplayCursorSize") {
        s.cursor_size = clamp(x, 0.1, 2.0) as f32;
    }
    if let Some(x) = num(&game, "DimLevel") {
        s.dim = clamp(x, 0.0, 1.0) as f32;
    }
    if let Some(x) = num(&game, "BlurLevel").filter(|x| x.is_finite()) {
        s.blur = clamp(x, 0.0, 1.0) as f32;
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
    if let Some(limit) = ini_value(&framework, "FrameSync").and_then(FrameLimit::from_lazer) {
        s.frame_limit = limit;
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
    if let Some(v) = ini_value(&game, "MenuTips") {
        s.menu_tips = v.eq_ignore_ascii_case("true");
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
    if !crate::edition::pure() && let Some(p) = std::env::var_os("OSU_RS_SETTINGS") {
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
    let stable_cfg = stable_cfg.filter(|_| !crate::edition::pure());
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
static BLUR: AtomicU32 = AtomicU32::new(0);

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
static MENU_TIPS: AtomicBool = AtomicBool::new(true);
static MENU_MUSIC: AtomicBool = AtomicBool::new(true);
static HIT_ANIMATIONS: AtomicBool = AtomicBool::new(true);
static GAMEPLAY_LEADERBOARD: AtomicBool = AtomicBool::new(true);
static INTRO_SEQUENCE: AtomicU32 = AtomicU32::new(2);
static INTRO_FLASH: AtomicU32 = AtomicU32::new(1);
static FPS_DISPLAY: AtomicU32 = AtomicU32::new(0);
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
static REPLAY_CLICK_MARKERS: AtomicBool = AtomicBool::new(false);
static REPLAY_FRAME_MARKERS: AtomicBool = AtomicBool::new(false);
static REPLAY_CURSOR_PATH: AtomicBool = AtomicBool::new(false);
static REPLAY_HIDE_CURSOR: AtomicBool = AtomicBool::new(false);
static REPLAY_DISPLAY_LENGTH: AtomicI32 = AtomicI32::new(800);
static SLIDER_DEV: AtomicBool = AtomicBool::new(false);
static REPLAY_TIMELINE_MARKS: AtomicBool = AtomicBool::new(true);
static CURSOR_ROTATION: AtomicBool = AtomicBool::new(true);
/// lazer: `OsuSetting.ShowFpsDisplay`: read by the hub's paint every frame.
static FADE_PLAYFIELD: AtomicBool = AtomicBool::new(true);
static PLAYFIELD_BORDER: AtomicU32 = AtomicU32::new(0);
/// `VolumeEffect` is also used to decide whether the music should duck.
static SAMPLE_VOLUME: AtomicU32 = AtomicU32::new(0x3F80_0000);
/// `FrameLimit` encoded via `FrameLimit::bits`: read every menu frame and on the frame-limit hotkey.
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
/// osu-rs's own: the replay hit-error readout near the timing meter (default on).
static REPLAY_HIT_ERROR_READOUT: AtomicBool = AtomicBool::new(true);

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
    BLUR.store(s.blur.to_bits(), Ordering::Relaxed);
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
    MENU_TIPS.store(s.menu_tips, Ordering::Relaxed);
    MENU_MUSIC.store(s.menu_music, Ordering::Relaxed);
    HIT_ANIMATIONS.store(s.hit_animations, Ordering::Relaxed);
    GAMEPLAY_LEADERBOARD.store(s.gameplay_leaderboard, Ordering::Relaxed);
    INTRO_FLASH.store(u32::from(s.intro_flash), Ordering::Relaxed);
    INTRO_SEQUENCE.store(u32::from(s.intro_sequence), Ordering::Relaxed);
    FPS_DISPLAY.store(s.fps_display() as u32, Ordering::Relaxed);
    SONG_BLUR.store(s.song_select_blur, Ordering::Relaxed);
    SHOW_UNICODE.store(s.show_unicode, Ordering::Relaxed);
    PREFER_24.store(s.prefer_24_hour, Ordering::Relaxed);
    TRUE_RANDOM.store(s.true_random, Ordering::Relaxed);
    CLASSIC_SCORE.store(s.classic_score, Ordering::Relaxed);
    HUD_VISIBILITY.store(u32::from(s.hud_visibility.min(2)), Ordering::Relaxed);
    CURSOR_ROTATION.store(s.cursor_rotation, Ordering::Relaxed);
    REQUIRE_HOLD.store(s.require_hold, Ordering::Relaxed);
    MOUSE_DISABLE_WHEEL.store(s.mouse_disable_wheel, Ordering::Relaxed);
    SHOW_HOLD_BUTTON.store(s.show_hold_button, Ordering::Relaxed);
    KEY_OVERLAY.store(s.key_overlay, Ordering::Relaxed);
    REPLAY_OVERLAY.store(s.replay_overlay, Ordering::Relaxed);
    REPLAY_CLICK_MARKERS.store(s.replay_click_markers, Ordering::Relaxed);
    REPLAY_FRAME_MARKERS.store(s.replay_frame_markers, Ordering::Relaxed);
    REPLAY_CURSOR_PATH.store(s.replay_cursor_path, Ordering::Relaxed);
    REPLAY_HIDE_CURSOR.store(s.replay_hide_cursor, Ordering::Relaxed);
    REPLAY_DISPLAY_LENGTH.store(s.replay_display_length, Ordering::Relaxed);
    SLIDER_DEV.store(s.slider_dev, Ordering::Relaxed);
    REPLAY_TIMELINE_MARKS.store(s.replay_timeline_marks, Ordering::Relaxed);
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
    REPLAY_HIT_ERROR_READOUT.store(s.replay_hit_error_readout, Ordering::Relaxed);
    SAMPLE_VOLUME.store(s.sample.to_bits(), Ordering::Relaxed);
    online_switch().store(s.online_downloads, Ordering::Relaxed);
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
    // Tests change the live copy only: no test writes a settings file, whatever `OSU_RS_SETTINGS` says.
    if built_for_tests() {
        return;
    }
    // Loading (including first-run migration) already handles generation zero. Serialize writers
    // separately so disk I/O never holds the mutex used by live settings readers.
    static SAVED: Mutex<u64> = Mutex::new(0);
    let mut saved = SAVED.lock().expect("settings writer");
    let (revision, snapshot) = {
        let live = cell().lock().expect("settings lock");
        let revision = generation();
        if revision == *saved {
            return;
        }
        (revision, live.clone())
    };
    if let Some(p) = file_path() {
        match save_to(&p, &snapshot) {
            Ok(()) => *saved = revision,
            Err(e) => crate::diag_warn!("settings: {e}"),
        }
    }
}

/// Changes the settings in memory only (values, `GENERATION` and the atomics move at once, so the change is heard
/// and seen live); the file is written by `save_now`. A slider drag uses this and saves on release.
pub fn update_live(f: impl FnOnce(&mut Settings)) -> Settings {
    let mut g = cell().lock().expect("settings lock");
    f(&mut g);
    crate::edition::constrain(&mut g);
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

pub fn blur() -> f32 {
    let _ = cell();
    f32::from_bits(BLUR.load(Ordering::Relaxed))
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

/// Read the saved value for a command-line practice report. Initialising the
/// live settings here could create, migrate or repair the player's file.
pub fn saved_hit_animations() -> bool {
    file_path().and_then(|p| std::fs::read(p).ok())
        .and_then(|bytes| serde_json::from_slice::<Value>(&bytes).ok())
        .and_then(|value| value.get("hit_animations").and_then(Value::as_bool))
        .unwrap_or_else(|| Settings::default().hit_animations)
}

pub(crate) fn hit_animations() -> bool {
    let _ = cell();
    HIT_ANIMATIONS.load(Ordering::Relaxed)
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

/// Read the menu's picture preferences together, without cloning unrelated settings each frame.
pub(crate) fn menu_background() -> (u8, u8, Option<String>) {
    let s = cell().lock().expect("settings lock");
    (s.background_source, s.seasonal, s.skin.clone())
}

pub fn full_stats() -> bool {
    let _ = cell();
    FPS_DISPLAY.load(Ordering::Relaxed) == 2
}

/// Whether lazer's FPS counter shows (lazer: `OsuSetting.ShowFpsDisplay`).
pub fn show_fps_display() -> bool {
    let _ = cell();
    FPS_DISPLAY.load(Ordering::Relaxed) == 1
}

/// Whether the intro plays its welcome voice (lazer: `MenuVoice`).
pub fn menu_voice() -> bool {
    let _ = cell();
    MENU_VOICE.load(Ordering::Relaxed)
}

/// Whether the main menu shows its tip line (lazer: `OsuSetting.MenuTips`).
pub fn menu_tips() -> bool {
    let _ = cell();
    MENU_TIPS.load(Ordering::Relaxed)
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

/// osu-rs practice tool: the slider dev overlay is on.
pub fn slider_dev() -> bool {
    let _ = cell();
    SLIDER_DEV.load(Ordering::Relaxed)
}

/// osu-rs practice tool: the watched replay's timeline marks are on (default on).
pub fn replay_timeline_marks() -> bool {
    let _ = cell();
    REPLAY_TIMELINE_MARKS.load(Ordering::Relaxed)
}

/// lazer: `OsuSetting.ReplaySettingsOverlay` (default on): the replay's settings drawer shows.
pub fn replay_overlay() -> bool {
    let _ = cell();
    REPLAY_OVERLAY.load(Ordering::Relaxed)
}

/// lazer: `OsuRulesetSetting.ReplayClickMarkersEnabled` (default off).
pub fn replay_click_markers() -> bool {
    let _ = cell();
    REPLAY_CLICK_MARKERS.load(Ordering::Relaxed)
}

/// lazer: `OsuRulesetSetting.ReplayFrameMarkersEnabled` (default off).
pub fn replay_frame_markers() -> bool {
    let _ = cell();
    REPLAY_FRAME_MARKERS.load(Ordering::Relaxed)
}

/// lazer: `OsuRulesetSetting.ReplayCursorPathEnabled` (default off).
pub fn replay_cursor_path() -> bool {
    let _ = cell();
    REPLAY_CURSOR_PATH.load(Ordering::Relaxed)
}

/// lazer: `OsuRulesetSetting.ReplayCursorHideEnabled` (default off).
pub fn replay_hide_cursor() -> bool {
    let _ = cell();
    REPLAY_HIDE_CURSOR.load(Ordering::Relaxed)
}

/// lazer: `OsuRulesetSetting.ReplayAnalysisDisplayLength` (default 800 ms).
pub fn replay_display_length() -> i32 {
    let _ = cell();
    REPLAY_DISPLAY_LENGTH.load(Ordering::Relaxed)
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

/// osu-rs's own (a practice tool): the replay hit-error readout near the timing meter is on.
pub fn replay_hit_error_readout() -> bool {
    let _ = cell();
    REPLAY_HIT_ERROR_READOUT.load(Ordering::Relaxed)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn custom_fps_requires_a_valid_number_and_confirmation() {
        use winit::keyboard::KeyCode::*;
        let mut entry = super::FpsEntry::default();
        assert!(!entry.key(Digit2, Some("29")));
        assert!(!entry.key(Enter, None));
        entry.key(Backspace, None);
        entry.key(KeyA, Some("a"));
        entry.key(Digit4, Some("400"));
        assert_eq!(entry.value(), Some(super::FrameLimit::Fps(2400)));
        assert!(entry.key(Escape, None));
        for n in [30, 10000, 10001] {
            let entry = super::FpsEntry(n.to_string());
            assert_eq!(entry.value().is_some(), n <= 10000);
        }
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
    fn replay_hit_error_readout_defaults_on_and_round_trips() {
        assert!(Settings::default().replay_hit_error_readout);
        let s = Settings { replay_hit_error_readout: false, ..Settings::default() };
        assert_eq!(s.to_json()["replay_hit_error_readout"], false);
        assert!(!Settings::from_json(&s.to_json(), &Settings::default()).replay_hit_error_readout);
        // a file without it (written by an older build) keeps the default, on
        assert!(Settings::from_json(&json!({"volume_master": 0.5}), &Settings::default()).replay_hit_error_readout);
        let _ = current(); // start the live cell (its first publish would overwrite the atomic below)
        publish(&s);
        assert!(!replay_hit_error_readout());
        publish(&Settings::default());
        assert!(replay_hit_error_readout());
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
}
