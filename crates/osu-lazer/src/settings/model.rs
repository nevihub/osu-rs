//! The settings the overlay shows: bindables (`Bindable<T>` with a default, a disabled flag and a change listener) for the
//! values osu-rs really has, and the change events the host turns into the app's own settings.
//!
//! lazer: osu.Game/Configuration/OsuConfigManager.cs (names and defaults), osu-framework Bindables/Bindable.cs
//!
//! The overlay never talks to the app's settings file. It owns a [`SettingsModel`]; the host fills it with `set_*` (no event) and
//! drains [`SettingsModel::take_changes`] after each frame (one [`SettingChange`] per value the player changed).

use crate::player_loader::widgets::{Flag, Num};
use osu_ui::{InputManager, Tree};
use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::rc::Rc;

type Listener = Box<dyn Fn(usize)>;
type ItemsListener = Box<dyn Fn(&mut Tree, &mut InputManager, &Rc<Choice>)>;

/// A `Bindable<T>` over a list of items (`Dropdown<T>.Current`): the selected index, the default index, and a listener.
pub struct Choice {
    items: RefCell<Vec<String>>,
    value: Cell<usize>,
    default: Cell<usize>,
    pub disabled: Cell<bool>,
    pub(super) menu_open: Rc<Cell<bool>>,
    version: Cell<u64>,
    listener: RefCell<Option<Listener>>,
    items_listener: RefCell<Option<ItemsListener>>,
}

impl Choice {
    pub fn new(items: &[&str], value: usize, default: usize) -> Rc<Choice> {
        Rc::new(Choice {
            items: RefCell::new(items.iter().map(|s| s.to_string()).collect()),
            value: Cell::new(value),
            default: Cell::new(default),
            disabled: Cell::new(false),
            menu_open: Rc::default(),
            version: Cell::new(0),
            listener: RefCell::new(None),
            items_listener: RefCell::new(None),
        })
    }

    pub fn items(&self) -> Vec<String> {
        self.items.borrow().clone()
    }

    pub fn len(&self) -> usize {
        self.items.borrow().len()
    }

    pub fn is_empty(&self) -> bool {
        self.items.borrow().is_empty()
    }

    /// Replaces the item list (`Dropdown.Items = ...`); the selected index is kept when it is still there.
    pub fn set_items(self: &Rc<Self>, tree: &mut Tree, input: &mut InputManager, items: Vec<String>) {
        if *self.items.borrow() == items {
            return;
        }
        let n = items.len();
        *self.items.borrow_mut() = items;
        if self.value.get() >= n {
            self.value.set(0);
        }
        self.version.set(self.version.get() + 1);
        if let Some(listener) = self.items_listener.borrow().as_ref() {
            listener(tree, input, self);
        }
    }

    pub(super) fn on_items_changed(&self, listener: ItemsListener) {
        *self.items_listener.borrow_mut() = Some(listener);
    }

    /// Replaces the item list before the UI is attached (no listener fired).
    pub fn set_items_silent(&self, items: Vec<String>) {
        let n = items.len();
        *self.items.borrow_mut() = items;
        if self.value.get() >= n {
            self.value.set(0);
        }
        self.version.set(self.version.get() + 1);
    }

    pub fn is_menu_open(&self) -> bool {
        self.menu_open.get()
    }

    pub fn get(&self) -> usize {
        self.value.get()
    }

    pub fn text(&self) -> String {
        self.items.borrow().get(self.value.get()).cloned().unwrap_or_default()
    }

    pub fn version(&self) -> u64 {
        self.version.get()
    }

    pub fn is_default(&self) -> bool {
        self.value.get() == self.default.get()
    }

    pub fn set_default_index(&self, i: usize) {
        self.default.set(i);
    }

    pub fn on_change(&self, f: impl Fn(usize) + 'static) {
        *self.listener.borrow_mut() = Some(Box::new(f));
    }

    /// `Bindable<T>.Value = ...`: false when nothing changed.
    pub fn set(&self, v: usize) -> bool {
        if self.disabled.get() || v == self.value.get() || v >= self.len() {
            return false;
        }
        self.value.set(v);
        self.version.set(self.version.get() + 1);
        if let Some(l) = self.listener.borrow().as_ref() {
            l(v);
        }
        true
    }

    /// The host moves the value without raising a change.
    pub fn set_silent(&self, v: usize) {
        if v < self.len() && v != self.value.get() {
            self.value.set(v);
            self.version.set(self.version.get() + 1);
        }
    }

    pub fn set_default(&self) {
        if !self.disabled.get() {
            self.set(self.default.get());
        }
    }
}

/// A physical key a binding can use: the hardware scan code and the label shown for it (the app's `KeyBinding`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct KeyChoice {
    pub scan: u16,
    pub label: String,
}

impl KeyChoice {
    /// The scan code of a binding that has no key (lazer: `KeyCombination` of `InputKey.None`). No physical key reports it, so
    /// gameplay never matches it; it is not one of the 1..=0xFF codes of real keys.
    pub const UNBOUND_SCAN: u16 = 0xFFFF;

    /// A binding with no key.
    pub fn none() -> KeyChoice {
        KeyChoice { scan: Self::UNBOUND_SCAN, label: "None".into() }
    }

    pub fn is_none(&self) -> bool {
        self.scan == Self::UNBOUND_SCAN
    }
}

/// What a value of the model the player changed is: sent to the host once per change.
#[derive(Clone, Debug, PartialEq)]
pub enum SettingChange {
    MasterVolume(f64),
    InactiveVolume(f64),
    MusicVolume(f64),
    EffectVolume(f64),
    /// lazer: `OsuSetting.HitsoundVolume`.
    HitsoundVolume(f64),
    AudioOffset(f64),
    BackgroundDim(f64),
    CursorSize(f64),
    LightenDuringBreaks(bool),
    HitLighting(bool),
    HighPrecisionMouse(bool),
    DisableMouseButtons(bool),
    ExclusiveAudio(bool),
    StableRules(bool),
    ShowPlayerLoader(bool),
    /// osu-rs's own fast mode (no lazer counterpart; shown only with `app_extras`).
    FastMode(bool),
    /// The index into [`SettingsModel::window_mode`]'s items.
    WindowMode(usize),
    /// lazer: `LayoutSettings`' resolution dropdowns (`FrameworkSetting.WindowedSize` / `SizeFullscreen`):
    /// the picked size, `[9999, 9999]` for the fullscreen "Default" entry.
    Resolution([u32; 2]),
    /// The index into [`SettingsModel::frame_limit`]'s items.
    FrameLimit(usize),
    /// The index into [`SettingsModel::skin`]'s items.
    Skin(usize),
    /// The index into [`SettingsModel::output_device`]'s items (`0` = Default).
    OutputDevice(usize),
    /// The index into [`SettingsModel::language`]'s items (lazer's `Language` enum order; also the language
    /// of [`crate::lang`]'s lookup, which the host keeps in step).
    Language(usize),
    Presentation(usize),
    Controls(usize),
    /// The osu! ruleset's left and right button.
    KeyLeft(KeyChoice),
    KeyRight(KeyChoice),
    /// A setting of [`FLAGS`] (by its key).
    Flag(&'static str, bool),
    /// A setting of [`NUMS`].
    Num(&'static str, f64),
    /// A setting of [`CHOICES`]: the index into its items.
    Choice(&'static str, usize),
}

static SYSTEM_24_HOUR: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(true);

/// lazer: `OsuConfigManager`: `SetDefault(OsuSetting.Prefer24HourTime, !CultureInfoHelper.SystemCulture.DateTimeFormat.ShortTimePattern.Contains(@"tt"))`.
/// The 24-hour default of a system whose short time pattern is `pattern` (`h:mm tt` is 12-hour, `HH:mm` is 24-hour).
// lazer: osu.Game/Configuration/OsuConfigManager.cs OsuConfigManager.InitialiseDefaults
pub fn prefers_24_hour_for_pattern(pattern: &str) -> bool {
    !pattern.contains("tt")
}

/// The host tells the settings model the system's default (it reads the OS's short time pattern); the panel's revert arrow goes back to it.
pub fn set_system_prefers_24_hour(v: bool) {
    SYSTEM_24_HOUR.store(v, std::sync::atomic::Ordering::Relaxed);
}

pub fn system_prefers_24_hour() -> bool {
    SYSTEM_24_HOUR.load(std::sync::atomic::Ordering::Relaxed)
}

/// A check box setting of lazer's: its key, lazer's default, and whether osu-rs has the feature behind it. A control whose feature is
/// missing is shown disabled (lazer's own look for a bindable that cannot change) and never reports a change.
pub struct FlagSpec {
    pub key: &'static str,
    /// `OsuConfigManager` / `OsuRulesetConfigManager`'s default (what the oracle shows)
    pub default: bool,
    pub available: bool,
}

/// A slider setting: key, lazer's default, range, step, `float` (true) or `double`, and whether osu-rs has the feature.
pub struct NumSpec {
    pub key: &'static str,
    pub default: f64,
    pub min: f64,
    pub max: f64,
    pub precision: f64,
    pub single: bool,
    pub available: bool,
}

/// A dropdown setting: key, the items as lazer's enum descriptions show them, lazer's default index, and whether osu-rs has the feature.
pub struct ChoiceSpec {
    pub key: &'static str,
    pub items: &'static [&'static str],
    pub default: usize,
    pub available: bool,
}

const fn flag_spec(key: &'static str, default: bool, available: bool) -> FlagSpec {
    FlagSpec { key, default, available }
}

const fn num_spec(key: &'static str, default: f64, min: f64, max: f64, precision: f64, single: bool, available: bool) -> NumSpec {
    NumSpec { key, default, min, max, precision, single, available }
}

const fn choice_spec(key: &'static str, items: &'static [&'static str], default: usize, available: bool) -> ChoiceSpec {
    ChoiceSpec { key, items, default, available }
}

// lazer: OsuConfigManager.InitialiseDefaults, OsuRulesetConfigManager.InitialiseDefaults (the defaults and ranges).
//
// `available: false` is osu-rs's list of what it has no feature for; tools/lazer-oracle/UiSettingsSections.cs disables the same controls
// (`Oracle.Off`), so the two panels draw them alike. Each line says what is missing.
pub const FLAGS: &[FlagSpec] = &[
    // General > Language. `FrameworkSetting.ShowUnicode` (song select, now playing and results show the unicode titles) and
    // `OsuSetting.Prefer24HourTime` (the toolbar clock). lazer's default follows the system culture (`system_prefers_24_hour`, set by the host;
    // the default below is only what a host that never sets it gets).
    flag_spec("show_unicode", false, true),
    flag_spec("prefer_24_hour", true, true),
    // osu-rs: the update check at start (lazer checks whenever it is a deployed build; there is no switch)
    flag_spec("check_updates", true, true),
    // osu-rs: the startup tips (Bluetooth sound, integrated GPU, battery); shown only with `app_extras`
    flag_spec("startup_tips", true, true),
    // osu-rs: the skin browser opens inside the game (WebView2) instead of the system browser; shown only with `app_extras`
    flag_spec("skin_browser", true, true),
    // MenuCursorContainer: turns while a button is held
    flag_spec("cursor_rotation", true, true),
    // MenuTipDisplay (`ShowNextTip` fades the panel out over 100 ms when off)
    flag_spec("menu_tips", true, true),
    // IntroScreen: the welcome voice sample
    flag_spec("menu_voice", true, true),
    // the intro's music theme (osu! theme tracks) is not in the resources osu-rs reads
    flag_spec("menu_music", true, true),
    // lazer: `ShowConvertedBeatmaps` -> `FilterCriteria.AllowConvertedBeatmaps`. Only osu! maps are listed and nothing converts into osu!
    // (`AllowGameplayWithRuleset`), so the switch changes no list here and stays greyed out (the oracle's panel golden has it off, `Oracle.Off`);
    // a saved value still reaches the filter (`SongSelectHost::set_show_converts`).
    flag_spec("show_converted", true, false),
    // the mod select overlay's search box takes the focus when it opens (not modelled)
    flag_spec("mod_search_active", true, true),
    // SongSelect: the picture behind is blurred
    flag_spec("song_select_blur", false, true),
    // ComboEffects
    flag_spec("always_first_combo_break", true, true),
    // FailingLayer and the fail animation's red flash
    flag_spec("fade_playfield", true, true),
    // BeatmapSkins: the map's own pictures and settings (the player reads it); storyboards are out of scope
    flag_spec("beatmap_skins", true, true),
    flag_spec("beatmap_colours", true, true),
    // BeatmapSkinProvidingContainer: the map's own hit sound files
    flag_spec("beatmap_hitsounds", true, true),
    flag_spec("storyboard", true, false),
    // lazer: `OsuSetting.ReplaySettingsOverlay`: the replay's playback drawer
    flag_spec("replay_overlay", true, true),
    // lazer: `OsuSetting.KeyOverlay` (default off in lazer; osu-rs's default is on, the player's choice): the key counter shows in every play
    flag_spec("key_overlay", true, true),
    // osu-rs practice tool: the slider dev overlay; shown only with `app_extras`
    flag_spec("slider_dev", false, true),
    // osu-rs practice tool: the watched replay's timeline marks on the song progress bar; shown only with `app_extras`
    flag_spec("replay_timeline_marks", true, true),
    // osu-rs practice tool: the watched replay's hit-error readout beside the playfield; shown only with `app_extras`
    flag_spec("replay_hit_error_readout", true, true),
    flag_spec("leaderboard", true, true),
    // HoldForMenuButton.HoldButton: Esc or the HUD button has to be held for the hold delay
    flag_spec("require_hold", false, true),
    flag_spec("show_hold_button", false, true),
    flag_spec("health_when_cant_fail", true, false),
    flag_spec("auto_cursor_size", false, true),
    // there is no touch input
    flag_spec("cursor_during_touch", false, false),
    // while playing (not paused, a break or a replay), focused: a low-level keyboard hook takes the Windows key
    flag_spec("win_key", true, true),
    // the first-object visibility of Hidden is fixed on
    flag_spec("first_object_vis", true, true),
    // GameplayScrollWheelHandling: the play's wheel adjusts the volume unless this is on (then only while paused, or with Alt)
    flag_spec("mouse_disable_wheel", false, true),
    // the beatmap offset is adjusted from the last play on the loader (`BeatmapOffsetControl`)
    flag_spec("auto_offset", false, true),
    // osu-rs plays through its own engine: no BASS legacy mode
    flag_spec("legacy_audio", false, false),
    // lazer: `FrameworkSetting.HardwareVideoDecoder` (default on, `Any`): video is out of scope, so osu-rs stores the
    // choice and it changes nothing (see `apply_change` in osu-app)
    flag_spec("hw_video", true, true),
    // the menu cursor is the system cursor, which is never in the captured frame (osu-rs does not draw lazer's menu cursor picture)
    flag_spec("screenshot_cursor", false, true),
    // lazer: `OsuSetting.ShowFpsDisplay`: the FPS counter in the bottom right corner (the stats overlay, Ctrl+F11, is osu-rs's own and stays)
    flag_spec("show_fps", false, true),
    // lazer: ReplayAnalysisSettings / OsuRulesetSetting.Replay* (all off by default; the replay drawer's analysis group edits them)
    flag_spec("replay_click_markers", false, true),
    flag_spec("replay_frame_markers", false, true),
    flag_spec("replay_cursor_path", false, true),
    flag_spec("replay_hide_cursor", false, true),
    // OsuRulesetSetting: the playfield's options are fixed at lazer's defaults
    flag_spec("snaking_in", true, true),
    flag_spec("snaking_out", true, true),
    flag_spec("hit_animations", true, true),
    flag_spec("cursor_trail", true, true),
    flag_spec("cursor_ripples", false, true),
    // osu-rs: lazer has no such setting (it logs in). Off: osu-rs makes no network request. Shown only with `app_extras`.
    flag_spec("online_downloads", false, true),
];

pub const NUMS: &[NumSpec] = &[
    // MenuCursorContainer
    num_spec("menu_cursor_size", 1.0, 0.5, 2.0, 0.01, true, true),
    // the menu pictures do not move with the pointer
    num_spec("parallax", 1.0, 0.0, 2.0, 0.1, true, false),
    // HoldToConfirmContainer
    num_spec("hold_delay", 200.0, 0.0, 500.0, 50.0, false, true),
    // DrawableHitObject.CalculateSamplePlaybackBalance
    num_spec("positional", 0.2, 0.0, 1.0, 0.01, true, true),
    num_spec("blur", 0.0, 0.0, 1.0, 0.01, false, true),
    num_spec("combo_norm", 0.2, 0.0, 1.0, 0.01, true, true),
    // lazer: MouseHandler.cs MouseHandler.Sensitivity
    num_spec("sensitivity", 1.0, 0.1, 10.0, 0.01, false, true),
    // lazer: `UIScale` (1, 0.8, 1.6, 0.01), `osu_lazer::ui_scale`
    num_spec("ui_scale", 1.0, 0.8, 1.6, 0.01, true, true),
    // `ScalingPositionX/Y` (0 to 1, 0.5), `ScalingSizeX/Y` (0.2 to 1, 0.8), `ScalingBackgroundDim` (0.5 to 1, 0.9), step 0.01: osu-rs's rows only
    num_spec("scaling_pos_x", 0.5, 0.0, 1.0, 0.01, true, true),
    num_spec("scaling_pos_y", 0.5, 0.0, 1.0, 0.01, true, true),
    num_spec("scaling_size_x", 0.8, 0.2, 1.0, 0.01, true, true),
    num_spec("scaling_size_y", 0.8, 0.2, 1.0, 0.01, true, true),
    num_spec("scaling_dim", 0.9, 0.5, 1.0, 0.01, true, true),
    // lazer: ReplayAnalysisSettings.DisplayLength (200..2000, default 800, precision 200, an int)
    num_spec("replay_display_length", 800.0, 200.0, 2000.0, 200.0, false, true),
];

pub const FPS_DISPLAY: &[&str] = &["Off", "Minimal", "Full"];

pub const CHOICES: &[ChoiceSpec] = &[
    // osu-rs's own (app_extras only): the stats overlay
    choice_spec("fps_display", FPS_DISPLAY, 0, true),
    // osu-rs's own (app_extras only): the white flash that ends the Triangles intro
    choice_spec("intro_flash", &["Full (lazer)", "Dimmed", "Off"], 1, true),
    choice_spec("intro_sequence", &["Circles", "Welcome", "Triangles", "Random"], 2, true),
    choice_spec("background_source", &["Skin", "Beatmap", "Beatmap (with storyboard / video)"], 0, true),
    choice_spec("seasonal", &["Always", "Sometimes", "Never"], 1, true),
    // BeatmapCarousel.NextRandom
    // General > Updates. lazer: `ReleaseStream` (Lazer, Tachyon); osu-rs's releases are the stable ones, or those and the betas
    choice_spec("release_stream", &["Release", "Beta"], 1, true),
    choice_spec("random_algorithm", &["Never repeat", "True random"], 0, true),
    choice_spec("hotkey_style", &["Sequential", "Classic"], 0, true),
    choice_spec("score_display", &["Standardised", "Classic"], 0, true),
    choice_spec("hud_mode", &["Never", "Hide during gameplay", "Always"], 2, true),
    choice_spec("confine_mouse", &["Never", "During Gameplay", "Always"], 1, true),
    choice_spec("screen_scaling", &["Off", "Everything", "Excluding overlays", "Gameplay"], 0, true),
    choice_spec("threading", &["Single thread", "Multithreaded"], 1, false),
    choice_spec("screenshot_format", &["JPG (web-friendly)", "PNG (lossless)"], 0, true),
    choice_spec("audio_device", &["Default"], 0, false),
    choice_spec("playfield_border", &["None", "Corners", "Full"], 0, true),
];

/// lazer: `LayoutSettings.updateScalingModeVisibility`: the rows shown with the mode (0 Off, 1 Everything, 2 ExcludeOverlays, 3 Gameplay).
/// osu-rs greys the rows lazer hides: the position and size rows while Off, the dim row unless the mode is Everything or ExcludeOverlays.
pub fn scaling_rows_enabled(mode: usize) -> (bool, bool) {
    (mode != 0, mode == 1 || mode == 2)
}

/// The bindables of the settings overlay.
pub struct SettingsModel {
    /// `AudioManager.Volume`, `VolumeTrack`, `VolumeSample` bound to the framework config: 0 to 1, precision 0.01, default 0.6
    pub master: Rc<Num>,
    pub inactive_volume: Rc<Num>,
    pub music: Rc<Num>,
    pub effects: Rc<Num>,
    pub hitsound: Rc<Num>,
    /// `OsuSetting.AudioOffset`: -500 to 500 ms
    pub offset: Rc<Num>,
    /// `OsuSetting.DimLevel`: 0 to 1 (precision 0.01)
    pub dim: Rc<Num>,
    /// `OsuSetting.GameplayCursorSize`: 0.1 to 2 (a `float`, precision 0.01)
    pub cursor_size: Rc<Num>,
    pub lighten: Rc<Flag>,
    pub hit_lighting: Rc<Flag>,
    pub raw_input: Rc<Flag>,
    pub disable_buttons: Rc<Flag>,
    pub exclusive_audio: Rc<Flag>,
    pub stable_rules: Rc<Flag>,
    pub show_loader: Rc<Flag>,
    pub fast_mode: Rc<Flag>,
    pub window_mode: Rc<Choice>,
    /// lazer: `LayoutSettings`' `ResolutionDropdown`s: one row here (the host swaps the items with the screen
    /// mode: the windowed sizes, or "Default" plus the display's modes in fullscreen). Empty until the host
    /// has a monitor's modes, and the panel then builds no row.
    pub resolution: Rc<Choice>,
    resolution_sizes: Rc<RefCell<Vec<[u32; 2]>>>,
    pub frame_limit: Rc<Choice>,
    pub skin: Rc<Choice>,
    pub output_device: Rc<Choice>,
    pub output_device_restart_note: Rc<Flag>,
    pub language: Rc<Choice>,
    pub presentation: Rc<Choice>,
    pub controls: Rc<Choice>,
    pub key_left: Rc<RefCell<KeyChoice>>,
    pub key_right: Rc<RefCell<KeyChoice>>,
    default_keys: (KeyChoice, KeyChoice),
    changes: Rc<RefCell<Vec<SettingChange>>>,
    flags: HashMap<&'static str, Rc<Flag>>,
    nums: HashMap<&'static str, Rc<Num>>,
    choices: HashMap<&'static str, Rc<Choice>>,
}

impl SettingsModel {
    /// Whether osu-rs has the feature behind the check box `key`: the panel leaves a setting out when it has not.
    pub fn flag_available(&self, key: &str) -> bool {
        FLAGS.iter().find(|f| f.key == key).unwrap_or_else(|| panic!("no flag setting {key}")).available
    }

    /// As [`SettingsModel::flag_available`], for a slider.
    pub fn num_available(&self, key: &str) -> bool {
        NUMS.iter().find(|n| n.key == key).unwrap_or_else(|| panic!("no number setting {key}")).available
    }

    /// As [`SettingsModel::flag_available`], for a dropdown.
    pub fn choice_available(&self, key: &str) -> bool {
        CHOICES.iter().find(|c| c.key == key).unwrap_or_else(|| panic!("no choice setting {key}")).available
    }

    /// The check box setting `key` of [`FLAGS`].
    pub fn flag(&self, key: &str) -> Rc<Flag> {
        self.flags.get(key).unwrap_or_else(|| panic!("no flag setting {key}")).clone()
    }

    /// The slider setting `key` of [`NUMS`].
    pub fn num(&self, key: &str) -> Rc<Num> {
        self.nums.get(key).unwrap_or_else(|| panic!("no number setting {key}")).clone()
    }

    /// The dropdown setting `key` of [`CHOICES`].
    pub fn choice(&self, key: &str) -> Rc<Choice> {
        self.choices.get(key).unwrap_or_else(|| panic!("no choice setting {key}")).clone()
    }

    /// A model with lazer's ranges and the given defaults. The host then sets the values the player has.
    ///
    /// `frame_limits` and `skins` are the item texts of the dropdowns (the host's choices), `defaults` the app's default values.
    pub fn new(frame_limits: &[&str], skins: &[&str], default_keys: (KeyChoice, KeyChoice)) -> SettingsModel {
        let changes: Rc<RefCell<Vec<SettingChange>>> = Rc::default();
        let num = |value: f64, min: f64, max: f64, precision: f64, single: bool, make: fn(f64) -> SettingChange| {
            let n = Num::new(value, value, min, max, precision, single);
            let c = changes.clone();
            n.on_change(move |v| c.borrow_mut().push(make(v)));
            n
        };
        let flag = |value: bool, make: fn(bool) -> SettingChange| {
            let f = Flag::new(value, value);
            let c = changes.clone();
            f.on_change(move |v| c.borrow_mut().push(make(v)));
            f
        };
        let choice = |items: &[&str], value: usize, default: usize, make: fn(usize) -> SettingChange| {
            let ch = Choice::new(items, value, default);
            let c = changes.clone();
            ch.on_change(move |v| c.borrow_mut().push(make(v)));
            ch
        };
        let mut flags = HashMap::new();
        for f in FLAGS {
            let default = if f.key == "prefer_24_hour" { system_prefers_24_hour() } else { f.default };
            let b = Flag::new(default, default);
            b.disabled.set(!f.available);
            let (c, key) = (changes.clone(), f.key);
            b.on_change(move |v| c.borrow_mut().push(SettingChange::Flag(key, v)));
            flags.insert(f.key, b);
        }
        let mut nums = HashMap::new();
        for n in NUMS {
            let b = Num::new(n.default, n.default, n.min, n.max, n.precision, n.single);
            b.disabled.set(!n.available);
            let (c, key) = (changes.clone(), n.key);
            b.on_change(move |v| c.borrow_mut().push(SettingChange::Num(key, v)));
            nums.insert(n.key, b);
        }
        let mut choices = HashMap::new();
        for ch in CHOICES {
            let b = Choice::new(ch.items, ch.default, ch.default);
            b.disabled.set(!ch.available);
            let (c, key) = (changes.clone(), ch.key);
            b.on_change(move |v| c.borrow_mut().push(SettingChange::Choice(key, v)));
            choices.insert(ch.key, b);
        }
        // lazer: AudioManager's volume bindables bound to the framework config (`BindWith`, which copies its range and precision:
        // 0 to 1, precision 0.01), whose defaults the game overrides to 0.6 (`OsuGame.GetFrameworkConfigDefaults`:
        // VolumeUniversal/VolumeMusic/VolumeEffect). The host sets the player's values over these.
        let resolution_sizes: Rc<RefCell<Vec<[u32; 2]>>> = Rc::default();
        SettingsModel {
            master: num(0.6, 0.0, 1.0, 0.01, false, SettingChange::MasterVolume),
            // lazer: OsuConfigManager.cs InitialiseDefaults, OsuSetting.VolumeInactive.
            inactive_volume: num(0.25, 0.0, 1.0, 0.01, false, SettingChange::InactiveVolume),
            music: num(0.6, 0.0, 1.0, 0.01, false, SettingChange::MusicVolume),
            effects: num(0.6, 0.0, 1.0, 0.01, false, SettingChange::EffectVolume),
            // OsuConfigManager: `HitsoundVolume` (0.6, 0, 1, 0.01)
            hitsound: num(0.6, 0.0, 1.0, 0.01, false, SettingChange::HitsoundVolume),
            // OsuConfigManager: `AudioOffset` (0, -500, 500), `DimLevel` (0.7, 0, 1, 0.01), `GameplayCursorSize` (1, 0.1f, 2f, 0.01f)
            offset: num(0.0, -500.0, 500.0, 1.0, false, SettingChange::AudioOffset),
            dim: num(0.7, 0.0, 1.0, 0.01, false, SettingChange::BackgroundDim),
            cursor_size: num(1.0, 0.1, 2.0, 0.01, true, SettingChange::CursorSize),
            lighten: flag(true, SettingChange::LightenDuringBreaks),
            hit_lighting: flag(true, SettingChange::HitLighting),
            raw_input: flag(true, SettingChange::HighPrecisionMouse),
            disable_buttons: flag(false, SettingChange::DisableMouseButtons),
            exclusive_audio: flag(false, SettingChange::ExclusiveAudio),
            stable_rules: flag(true, SettingChange::StableRules),
            show_loader: flag(true, SettingChange::ShowPlayerLoader),
            fast_mode: flag(false, SettingChange::FastMode),
            window_mode: choice(&["Windowed", "Borderless", "Fullscreen"], 0, 0, SettingChange::WindowMode),
            resolution: {
                let r = Choice::new(&[], 0, 0);
                r.disabled.set(true);
                let (sizes, c) = (resolution_sizes.clone(), changes.clone());
                r.on_change(move |i| {
                    let size = sizes.borrow().get(i).copied().unwrap_or([9999, 9999]);
                    c.borrow_mut().push(SettingChange::Resolution(size));
                });
                r
            },
            resolution_sizes,
            frame_limit: choice(frame_limits, 0, 0, SettingChange::FrameLimit),
            skin: choice(skins, 0, 0, SettingChange::Skin),
            output_device: choice(&["Default"], 0, 0, SettingChange::OutputDevice),
            output_device_restart_note: Flag::new(false, false),
            // lazer: LanguageSettings' FormEnumDropdown<Language>: every enum member's description, default en.
            language: choice(
                &crate::lang::languages().iter().map(|l| l.description).collect::<Vec<_>>(),
                crate::lang::default_language(),
                crate::lang::default_language(),
                SettingChange::Language,
            ),
            presentation: choice(&["Lazer", "Stable"], 0, 0, SettingChange::Presentation),
            controls: choice(&["Lazer", "Stable"], 0, 0, SettingChange::Controls),
            key_left: Rc::new(RefCell::new(default_keys.0.clone())),
            key_right: Rc::new(RefCell::new(default_keys.1.clone())),
            default_keys,
            changes,
            flags,
            nums,
            choices,
        }
    }

    /// The default key of the left and right button.
    pub fn default_keys(&self) -> &(KeyChoice, KeyChoice) {
        &self.default_keys
    }

    /// The player moved a key binding (the key binding rows call this).
    pub fn push_key_change(&self, left: bool, key: KeyChoice) {
        let slot = if left { &self.key_left } else { &self.key_right };
        if *slot.borrow() == key {
            return;
        }
        *slot.borrow_mut() = key.clone();
        self.changes.borrow_mut().push(if left { SettingChange::KeyLeft(key) } else { SettingChange::KeyRight(key) });
    }

    /// The host gives the resolution row its items (lazer's `ResolutionDropdown` lists): `sizes` parallel to
    /// `labels`, `selected` the index of the size in force. No change is reported.
    /// The host gives the model the saved language (index into [`crate::lang::languages`]): the dropdown
    /// shows it selected and the lookup draws in it. No change is reported.
    pub fn set_language_silent(&self, index: usize) {
        self.language.set_silent(index);
        crate::lang::set_current(index);
    }

    pub fn set_resolution_items(&self, sizes: Vec<[u32; 2]>, labels: Vec<String>, selected: usize) {
        *self.resolution_sizes.borrow_mut() = sizes;
        self.resolution.set_items_silent(labels);
        self.resolution.set_silent(selected);
        self.resolution.set_default_index(selected);
        self.resolution.disabled.set(self.resolution.len() <= 1);
    }

    /// The changes the player made since the last call, oldest first.
    pub fn take_changes(&self) -> Vec<SettingChange> {
        std::mem::take(&mut *self.changes.borrow_mut())
    }
}
