//! The settings the overlay shows: bindables (`Bindable<T>` with a default, a disabled flag and a change listener) for the
//! values osu-rs really has, and the change events the host turns into the app's own settings.
//!
//! lazer: osu.Game/Configuration/OsuConfigManager.cs (names and defaults), osu-framework Bindables/Bindable.cs
//!
//! The overlay never talks to the app's settings file. It owns a [`SettingsModel`]; the host fills it with `set_*` (no event) and
//! drains [`SettingsModel::take_changes`] after each frame (one [`SettingChange`] per value the player changed).

use crate::player_loader::widgets::{Flag, Num};
use std::cell::{Cell, RefCell};
use std::rc::Rc;

type Listener = Box<dyn Fn(usize)>;

/// A `Bindable<T>` over a list of items (`Dropdown<T>.Current`): the selected index, the default index, and a listener.
pub struct Choice {
    items: RefCell<Vec<String>>,
    value: Cell<usize>,
    default: Cell<usize>,
    pub disabled: Cell<bool>,
    version: Cell<u64>,
    listener: RefCell<Option<Listener>>,
}

impl Choice {
    pub fn new(items: &[&str], value: usize, default: usize) -> Rc<Choice> {
        Rc::new(Choice {
            items: RefCell::new(items.iter().map(|s| s.to_string()).collect()),
            value: Cell::new(value),
            default: Cell::new(default),
            disabled: Cell::new(false),
            version: Cell::new(0),
            listener: RefCell::new(None),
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
    pub fn set_items(&self, items: Vec<String>) {
        let n = items.len();
        *self.items.borrow_mut() = items;
        if self.value.get() >= n {
            self.value.set(0);
        }
        self.version.set(self.version.get() + 1);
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
        if v == self.value.get() || v >= self.len() {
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

/// What a value of the model the player changed is: sent to the host once per change.
#[derive(Clone, Debug, PartialEq)]
pub enum SettingChange {
    MasterVolume(f64),
    MusicVolume(f64),
    EffectVolume(f64),
    AudioOffset(f64),
    BackgroundDim(f64),
    CursorSize(f64),
    LightenDuringBreaks(bool),
    HitLighting(bool),
    HighPrecisionMouse(bool),
    DisableMouseButtons(bool),
    ExclusiveAudio(bool),
    ShowPlayerLoader(bool),
    /// The index into [`SettingsModel::window_mode`]'s items.
    WindowMode(usize),
    /// The index into [`SettingsModel::frame_limit`]'s items.
    FrameLimit(usize),
    /// The index into [`SettingsModel::skin`]'s items.
    Skin(usize),
    Presentation(usize),
    Controls(usize),
    /// The osu! ruleset's left and right button.
    KeyLeft(KeyChoice),
    KeyRight(KeyChoice),
}

/// The bindables of the settings overlay.
pub struct SettingsModel {
    /// `AudioManager.Volume`, `VolumeTrack`, `VolumeSample`: 0 to 1, precision 0.01 is not set by lazer (a `BindableDouble` with a range)
    pub master: Rc<Num>,
    pub music: Rc<Num>,
    pub effects: Rc<Num>,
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
    pub show_loader: Rc<Flag>,
    pub window_mode: Rc<Choice>,
    pub frame_limit: Rc<Choice>,
    pub skin: Rc<Choice>,
    pub language: Rc<Choice>,
    pub presentation: Rc<Choice>,
    pub controls: Rc<Choice>,
    pub key_left: Rc<RefCell<KeyChoice>>,
    pub key_right: Rc<RefCell<KeyChoice>>,
    default_keys: (KeyChoice, KeyChoice),
    changes: Rc<RefCell<Vec<SettingChange>>>,
}

impl SettingsModel {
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
        // lazer: AudioManager's volume bindables are `BindableDouble(1) { MinValue = 0, MaxValue = 1 }` (precision: double epsilon)
        SettingsModel {
            master: num(1.0, 0.0, 1.0, 0.0, false, SettingChange::MasterVolume),
            music: num(1.0, 0.0, 1.0, 0.0, false, SettingChange::MusicVolume),
            effects: num(1.0, 0.0, 1.0, 0.0, false, SettingChange::EffectVolume),
            // OsuConfigManager: `AudioOffset` (0, -500, 500), `DimLevel` (0.7, 0, 1, 0.01), `GameplayCursorSize` (1, 0.1f, 2f, 0.01f)
            offset: num(0.0, -500.0, 500.0, 1.0, false, SettingChange::AudioOffset),
            dim: num(0.7, 0.0, 1.0, 0.01, false, SettingChange::BackgroundDim),
            cursor_size: num(1.0, 0.1, 2.0, 0.01, true, SettingChange::CursorSize),
            lighten: flag(true, SettingChange::LightenDuringBreaks),
            hit_lighting: flag(true, SettingChange::HitLighting),
            raw_input: flag(true, SettingChange::HighPrecisionMouse),
            disable_buttons: flag(false, SettingChange::DisableMouseButtons),
            exclusive_audio: flag(false, SettingChange::ExclusiveAudio),
            show_loader: flag(true, SettingChange::ShowPlayerLoader),
            window_mode: choice(&["Windowed", "Borderless", "Fullscreen"], 0, 0, SettingChange::WindowMode),
            frame_limit: choice(frame_limits, 0, 0, SettingChange::FrameLimit),
            skin: choice(skins, 0, 0, SettingChange::Skin),
            language: {
                let l = Choice::new(&["English"], 0, 0);
                l.disabled.set(true);
                l
            },
            presentation: choice(&["Lazer", "Stable"], 0, 0, SettingChange::Presentation),
            controls: choice(&["Lazer", "Stable"], 0, 0, SettingChange::Controls),
            key_left: Rc::new(RefCell::new(default_keys.0.clone())),
            key_right: Rc::new(RefCell::new(default_keys.1.clone())),
            default_keys,
            changes,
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

    /// The changes the player made since the last call, oldest first.
    pub fn take_changes(&self) -> Vec<SettingChange> {
        std::mem::take(&mut *self.changes.borrow_mut())
    }
}
