//! What the player loader tells the app, and the state its pieces share.
//!
//! lazer: osu.Game/Screens/Play/PlayerLoader.cs (the screen's effects: `this.Push(player)`, `this.Exit()`, `ApplyToBackground`, the track's
//! volume adjustment, the audio filters), osu.Game/Screens/Play/PlayerSettings/* (the config bindables the groups edit)

use crate::report::{Reporter, SamplePlay};
use std::cell::RefCell;
use std::rc::Rc;

/// What the app does in answer to the player loader.
#[derive(Clone, Debug, PartialEq)]
pub enum PlayerLoaderEvent {
    /// `prepareNewPlayer`: start loading the player now (`LoadComponentAsync(CurrentPlayer)`). The app answers with
    /// `PlayerLoaderScreen::player_loaded` once the map is ready to play.
    PreparePlayer { quick_restart: bool },
    /// `this.Push(consumedPlayer)`: the loader is done, gameplay starts now.
    Ready,
    /// `this.Exit()` (the hold-to-exit button, `Back`, or a player that failed to load): back to the previous screen.
    Back,
    /// `BeatmapOffsetControl.Current` changed (ms, `-50..50` in steps of 0.1): written to the beatmap's user settings and applied live.
    OffsetChanged(f64),
    /// `BeatmapOffsetControl`: the "adjust the global offset" link was clicked (`settings?.ShowAtControl<AudioOffsetAdjustControl>()`).
    OpenGlobalOffset,
    /// `OsuSetting.DimLevel` changed (`0..1`)
    DimChanged(f64),
    /// `OsuSetting.BlurLevel` changed (`0..1`)
    BlurChanged(f64),
    /// `OsuSetting.ShowStoryboard` changed
    ShowStoryboardChanged(bool),
    /// `OsuSetting.BeatmapSkins` changed
    BeatmapSkinsChanged(bool),
    /// `OsuSetting.BeatmapColours` changed
    BeatmapColoursChanged(bool),
    /// `OsuSetting.ComboColourNormalisationAmount` changed (`0..1`)
    ComboColourNormalisationChanged(f32),
    /// `OsuSetting.BeatmapHitsounds` changed
    BeatmapHitsoundsChanged(bool),
    /// `OsuSetting.HitsoundVolume` changed (`0..1`)
    HitsoundVolumeChanged(f64),
    /// `OsuSetting.MouseDisableButtons` changed
    DisableClicksChanged(bool),
    /// `ApplyToBackground(b => ...)`: how the screen wants the beatmap background.
    Background(BackgroundRequest),
    /// `Beatmap.Value.Track` volume adjustment of the loader (`volumeAdjustment`: `1` while the loader is shown, `TransformBindableTo(0,
    /// 300, OutCubic)` when the push begins, removed (`1`) when the loader is suspended or exits). One event per change, the app fades.
    TrackVolume { value: f64, duration: f64, easing: osu_ui::Easing },
    /// `Beatmap.Value.Track.Stop()` (`OnSuspending`: the player is pushed, a period of silence follows)
    TrackStop,
    /// `lowPassFilter.CutoffTo` / `highPassFilter.CutoffTo` (the track mixer's filters; the app applies them or ignores them)
    Filters(crate::track_audio::LoaderFilter),
    /// A sample of lazer's resources (`UI/...`, `Gameplay/restart`) to play.
    Sound(SamplePlay),
    /// `ScrollAdjustsVolume`: the volume overlay's `Adjust(IncreaseVolume, delta, precise)`.
    AdjustVolume { delta: f32, precise: bool },
    /// The loader asks the app to show "Loading paused..." state: the player is ready but the user blocks it (`MetadataInfo.UserBlocked`).
    UserBlocked(bool),
}

/// `ApplyToBackground(...)` requests of `PlayerLoader.Update` / `contentIn` / `BackgroundBrightnessReduction`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum BackgroundRequest {
    /// `b.IgnoreUserSettings.Value = ignore; b.BlurAmount.Value = blur` (`PlayerLoader.Update`: the loader's own blur of 15 and no user
    /// dim, or the user's dim and blur while the visual settings are hovered / on a quick restart)
    Settings { ignore_user_settings: bool, blur: f32 },
    /// `b.FadeColour(colour, duration, easing)`: `Gray(0.8)` (the brightness reduction), `White` (`contentIn`), `Gray(1)`
    Brightness { value: f32, duration: f64, easing: osu_ui::Easing },
}

/// The events a handler or an update produced, until the host takes them.
#[derive(Clone, Default)]
pub struct Outbox {
    events: Rc<RefCell<Vec<PlayerLoaderEvent>>>,
}

impl Outbox {
    pub fn push(&self, e: PlayerLoaderEvent) {
        self.events.borrow_mut().push(e);
    }

    pub fn take(&self) -> Vec<PlayerLoaderEvent> {
        std::mem::take(&mut *self.events.borrow_mut())
    }

    /// `sample.Play()` of `name` at `frequency`: written to the trace and handed to the app.
    pub fn play(&self, rep: &mut dyn Reporter, name: &str, frequency: f64) {
        let mut p = SamplePlay::new(name);
        p.frequency = frequency;
        p.report(rep);
        self.push(PlayerLoaderEvent::Sound(p));
    }
}

/// What the screen shows of the beatmap being loaded (`IWorkingBeatmap.BeatmapInfo` and `Metadata`).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct LoaderBeatmap {
    /// `RomanisableString(metadata.TitleUnicode, metadata.Title)`, already chosen by the user's "prefer unicode" setting
    pub title: String,
    /// `RomanisableString(metadata.ArtistUnicode, metadata.Artist)`
    pub artist: String,
    /// `BeatmapInfo.DifficultyName`
    pub difficulty_name: String,
    /// `metadata.Source` (empty shows `-`)
    pub source: String,
    /// `metadata.Author.Username` (empty shows `-`)
    pub mapper: String,
    /// `BeatmapInfo.StarRating`-like value the `BeatmapDifficultyCache` gives (`StarDifficulty.Stars`)
    pub stars: f64,
    /// `Beatmap.EpilepsyWarning`
    pub epilepsy_warning: bool,
    /// `BeatmapInfo.Status`: the loved / qualified disclaimers
    pub status: BeatmapStatus,
    /// The mods in the metadata display (`ModDisplay`), with each mod's extended information and
    /// non-default-settings marker (`ModIcon.updateExtendedInformation`), e.g. an `AT` icon.
    pub mods: Vec<crate::hud::mods::HudMod<'static>>,
}

/// `BeatmapOnlineStatus` as the loader uses it: only Loved and Qualified add a disclaimer.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum BeatmapStatus {
    #[default]
    Other,
    Loved,
    Qualified,
}

/// The values of the settings the groups show (`OsuConfigManager` defaults of lazer).
#[derive(Clone, Debug, PartialEq)]
pub struct LoaderSettings {
    pub dim: f64,
    pub blur: f64,
    pub show_storyboard: bool,
    pub beatmap_skins: bool,
    pub beatmap_colours: bool,
    pub combo_colour_normalisation: f32,
    pub beatmap_hitsounds: bool,
    pub hitsound_volume: f64,
    pub disable_clicks: bool,
    /// the beatmap's `UserSettings.Offset` (ms)
    pub offset: f64,
    /// `OsuSetting.AutomaticallyAdjustBeatmapOffset`
    pub auto_adjust_offset: bool,
    /// lazer: `SessionStatics.LastAppliedOffsetScore`, as the set of reference-score ids whose
    /// suggested offset was already applied (by the automatic adjustment or the calibrate button):
    /// `BeatmapOffsetControl.scoreChanged` ignores such a score, so a later loader of the same play
    /// cannot apply it twice. Shared (cloned) across the loaders of one session by the app; a fresh
    /// set per `LoaderSettings::default()`.
    pub applied_offset_scores: Rc<std::cell::RefCell<std::collections::HashSet<u64>>>,
}

impl Default for LoaderSettings {
    /// lazer: OsuConfigManager.InitialiseDefaults
    fn default() -> LoaderSettings {
        LoaderSettings {
            dim: 0.7,
            blur: 0.0,
            show_storyboard: true,
            beatmap_skins: true,
            beatmap_colours: true,
            combo_colour_normalisation: 0.2,
            beatmap_hitsounds: true,
            hitsound_volume: 0.6,
            disable_clicks: false,
            offset: 0.0,
            auto_adjust_offset: false,
            applied_offset_scores: Rc::new(std::cell::RefCell::new(std::collections::HashSet::new())),
        }
    }
}

/// How the app wants the screen built (the host state `PlayerLoader` reads).
#[derive(Clone, Copy, Debug)]
pub struct LoaderConfig {
    /// `Player.AllowUserExit`: with a way out by Back the hold-to-exit button stays hidden (lazer's `holdForMenuExitButton`)
    pub allow_user_exit: bool,
    /// `WindowShouldBeActiveForGameplayStart` (`host.IsActive`): the app says in `LoaderInput` whether the window is active
    pub require_active_window: bool,
    /// `OsuSetting.UIHoldActivationDelay` (ms)
    pub hold_activation_delay: f64,
    /// `Player.AllowCriticalSettingsAdjustment`: false disables the offset slider (a replay or a spectated play)
    pub allow_offset_adjust: bool,
    /// `PlayerLoader.QuickRestart` (the loader is built for a quick retry: no fade-in, the content comes after the black layer)
    pub quick_restart: bool,
    /// The player returned to this loader for a retry, so its initial wait has already elapsed.
    pub resuming: bool,
    /// SoloSongSelect supplies its own loader. Scores open the legacy ReplayPlayerLoader.
    pub replay: bool,
    /// Skip the loader's waiting entirely (the optional practice path, see the report): the player is loaded in the same frame and
    /// pushed as soon as it is ready. Not lazer behaviour; false matches lazer.
    pub skip_waiting: bool,
    /// Fast mode (osu-rs's own): the loader still shows, but it asks for the play at once, has no minimum display
    /// time and pushes it with no fade as soon as it is loaded. False matches lazer.
    pub fast: bool,
}

impl Default for LoaderConfig {
    fn default() -> LoaderConfig {
        LoaderConfig { allow_user_exit: true, require_active_window: true, hold_activation_delay: 200.0, allow_offset_adjust: true, quick_restart: false, resuming: false, replay: false, skip_waiting: false, fast: false }
    }
}
