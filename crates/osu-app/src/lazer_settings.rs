//! Presentation=Lazer: lazer's settings overlay (ported in `osu_lazer::settings`) over whatever screen is up, bound to the app's real
//! [`Settings`]. It replaces the old panel (`options.rs`, kept for Presentation=Stable) wherever the player asks for settings: Ctrl+O, the main
//! menu's gear and song select's Options button (F3).
//!
//! The overlay has its own tree and input manager (it sits above every screen, as lazer's `SettingsOverlay` sits above the screen stack). The
//! window's events reach it first while it is open (`route`); each frame the changes the player made are written to `settings` (`apply_change`),
//! and a change made elsewhere (F10, Alt+Enter, the volume keys) is shown in it.
//!
//! Sounds: the overlay's hover, click and toggle samples (and its pop in and out) are collected from its input manager each frame and played by
//! `hub::feed_audio`, which every screen with an audio engine calls once per frame ([`LazerSettings::play_samples`]).

use crate::sounds::AudioSettings;
use crate::settings::{self, Controls, DisplayMode, FrameLimit, KeyBinding, Presentation, Settings};
use osu_lazer::dialog::{add_dialog_overlay, mass_delete_content, DialogOverlay};
use osu_lazer::hover::LastHoverPlayback;
use osu_lazer::report::Pending;
use osu_lazer::results::accuracy::Fixups;
use osu_lazer::settings::form::SettingsGlyphs;
use osu_lazer::settings::model::{KeyChoice, SettingChange, SettingsModel};
use osu_lazer::settings::panel::{MaintenanceKind, MaintenanceRestore, PanelEvent, PanelOptions, SettingsPanel};
use osu_lazer::song_select::host::{ScaledHost, set_scaling, HostSample};
use osu_render::{FontStore, Scene};
use osu_ui::*;
use std::cell::RefCell;
use std::path::Path;
use std::rc::Rc;
use std::sync::{Mutex, OnceLock, mpsc};
use std::time::Instant;
use winit::event::{ElementState, WindowEvent};
use winit::keyboard::{KeyCode, ModifiersState, PhysicalKey};

/// The window modes of the dropdown, in the order of the model's items.
const MODES: [DisplayMode; 3] = [DisplayMode::Windowed, DisplayMode::Borderless, DisplayMode::Fullscreen];

/// lazer: `LayoutSettings`' fullscreen list starts with this size, shown as "Default" (`ResolutionDropdown.GenerateItemText`).
pub const DEFAULT_RESOLUTION: [u32; 2] = [9999, 9999];

/// The current display's modes, usable bounds and titlebar height, fed by the window owner (`game.rs`)
/// from winit's monitor: `(mode sizes, usable size, top border pixels)`. Empty until a window exists.
static DISPLAY_MODES: Mutex<(Vec<[u32; 2]>, [u32; 2], u32)> = Mutex::new((Vec::new(), [0, 0], 0));

/// Gives the resolution row the monitor's mode sizes and usable bounds (winit `VideoModeHandle::size`).
/// lazer: `LayoutSettings`' fullscreen dropdown is rebuilt for the new display and a stored
/// `SizeFullscreen` it does not offer is reset to its first item ("Default", 9999x9999).
pub fn set_display_modes(modes: Vec<[u32; 2]>, usable: [u32; 2], top_bar: u32) {
    let offered = fullscreen_resolutions(&modes);
    *DISPLAY_MODES.lock().expect("display modes") = (modes, usable, top_bar);
    if !offered.is_empty() {
        let stored = settings::current().fullscreen_size;
        if stored != DEFAULT_RESOLUTION && !offered.contains(&stored) {
            settings::update(|s| s.fullscreen_size = DEFAULT_RESOLUTION);
        }
    }
}

fn display_modes() -> (Vec<[u32; 2]>, [u32; 2], u32) {
    DISPLAY_MODES.lock().expect("display modes").clone()
}

/// The high-precision mode the sensitivity slider follows: `None` in the menus (lazer's rule: the retained
/// `UseRelativeMode` setting), `Some(active)` while a play is up (the mode in force, read live from the
/// retained setting while the raw thread runs, so a mid-play toggle moves the slider at once, both ways).
/// Fed by the window owner every settle (`game.rs` `sync_input_modes`); `i8::MIN` is `None`.
static SENSITIVITY_ACTIVE: std::sync::atomic::AtomicI8 = std::sync::atomic::AtomicI8::new(i8::MIN);

/// Tells the sensitivity slider which high-precision mode to follow (`None` outside a play).
pub fn set_sensitivity_active(active: Option<bool>) {
    SENSITIVITY_ACTIVE.store(active.map_or(i8::MIN, i8::from), std::sync::atomic::Ordering::Relaxed);
}

fn sensitivity_active() -> Option<bool> {
    match SENSITIVITY_ACTIVE.load(std::sync::atomic::Ordering::Relaxed) {
        i8::MIN => None,
        0 => Some(false),
        _ => Some(true),
    }
}

/// Whether the sensitivity slider is greyed: lazer's `MouseSettings.LoadComplete`
/// (`localSensitivity.Disabled = !relativeMode`) on the mode in force — the retained setting in the menus,
/// the live mode during a play (a mid-play toggle greys or frees the slider by the mode actually shaping
/// this play's cursor from here on, in both directions).
fn sensitivity_row_disabled(retained_raw: bool, active: Option<bool>) -> bool {
    !active.unwrap_or(retained_raw)
}

/// lazer: `LayoutSettings`' fullscreen resolutions: the display's modes at least 800x600, largest first
/// (`OrderByDescending(m => Math.Max(m.Size.Height, m.Size.Width))`), duplicates dropped keeping the first.
pub fn fullscreen_resolutions(modes: &[[u32; 2]]) -> Vec<[u32; 2]> {
    let mut out: Vec<[u32; 2]> = Vec::new();
    for m in modes.iter().filter(|m| m[0] >= 800 && m[1] >= 600) {
        if !out.contains(m) {
            out.push(*m);
        }
    }
    out.sort_by_key(|m| std::cmp::Reverse((*m).iter().max().copied().unwrap_or(0)));
    out
}

/// lazer: the windowed resolutions are the fullscreen ones that fit the display's usable bounds; the size in
/// force is always listed (lazer's bindable holds it even when no mode offers it), largest first.
pub fn windowed_resolutions(modes: &[[u32; 2]], usable: [u32; 2], current: [u32; 2]) -> Vec<[u32; 2]> {
    let mut out: Vec<[u32; 2]> = fullscreen_resolutions(modes).into_iter().filter(|m| m[0] <= usable[0] && m[1] <= usable[1]).collect();
    if current != DEFAULT_RESOLUTION && !out.contains(&current) {
        let at = out.iter().position(|m| (*m).iter().max().copied().unwrap_or(0) < current.iter().max().copied().unwrap_or(0)).unwrap_or(out.len());
        out.insert(at, current);
    }
    out
}

/// The resolution row's `(sizes, labels, selected)` for `mode`: fullscreen lists "Default" then the display's
/// modes; windowed lists the sizes that fit, with the window's own size selected.
/// lazer: `LayoutSettings` (`ResolutionDropdown.GenerateItemText`: "Default" for 9999x9999, else `WxH`).
pub fn resolution_items(mode: DisplayMode, modes: &[[u32; 2]], usable: [u32; 2], s: &Settings) -> (Vec<[u32; 2]>, Vec<String>, usize) {
    let label = |sz: [u32; 2]| if sz == DEFAULT_RESOLUTION { "Default".to_string() } else { format!("{}x{}", sz[0], sz[1]) };
    let (sizes, want) = match mode {
        DisplayMode::Fullscreen => {
            let mut v = vec![DEFAULT_RESOLUTION];
            v.extend(fullscreen_resolutions(modes));
            (v, s.fullscreen_size)
        }
        _ => (windowed_resolutions(modes, usable, s.windowed_size), s.windowed_size),
    };
    let labels = sizes.iter().map(|&sz| label(sz)).collect();
    let selected = sizes.iter().position(|&sz| sz == want).unwrap_or(0);
    (sizes, labels, selected)
}

/// Gives the model the resolution row for `mode` from the fed display modes (nothing reported).
fn sync_resolution_items(m: &SettingsModel, mode: DisplayMode, s: &Settings) {
    let (modes, usable, _) = display_modes();
    let (sizes, labels, selected) = resolution_items(mode, &modes, usable, s);
    m.set_resolution_items(sizes, labels, selected);
}

/// Whether a modifier other than the pressed key's own is held: a chord, which is no hit key.
fn chord_of(code: KeyCode, mods: ModifiersState) -> bool {
    let own = |a: KeyCode, b: KeyCode| code == a || code == b;
    (mods.control_key() && !own(KeyCode::ControlLeft, KeyCode::ControlRight))
        || (mods.alt_key() && !own(KeyCode::AltLeft, KeyCode::AltRight))
        || (mods.shift_key() && !own(KeyCode::ShiftLeft, KeyCode::ShiftRight))
        || (mods.super_key() && !own(KeyCode::SuperLeft, KeyCode::SuperRight))
}

/// The hit key a press of `code` makes, as the Stable panel makes it: a plain (not extended) key by its scan code, labelled as that panel
/// labels it. `None` for a key gameplay cannot read (Insert, Delete, Home, End, Page Up and Down, the arrow block, numpad Enter...).
pub fn hit_key_of(code: KeyCode) -> Option<KeyChoice> {
    let scan = settings::scan_of_key(code)?;
    Some(KeyChoice { scan, label: crate::options::key_label(code) })
}

fn choice_of(b: &KeyBinding) -> KeyChoice {
    KeyChoice { scan: b.scan, label: b.label.clone() }
}

fn binding_of(c: &KeyChoice) -> KeyBinding {
    KeyBinding { scan: c.scan, label: c.label.clone() }
}

/// Writes one change the overlay made into `s`. Returns false when the settings refused it (a key the other button has).
pub fn apply_change(s: &mut Settings, change: &SettingChange, skins: &[String], frames: &[FrameLimit]) -> bool {
    apply_change_with_devices(s, change, skins, frames, &[])
}

/// [`apply_change`] with the current output device list (keyed by endpoint ID, index 0 = Default).
pub fn apply_change_with_devices(
    s: &mut Settings,
    change: &SettingChange,
    skins: &[String],
    frames: &[FrameLimit],
    devices: &[osu_audio::OutputDevice],
) -> bool {
    match change {
        SettingChange::MasterVolume(v) => s.master = (*v as f32).clamp(0.0, 1.0),
        SettingChange::InactiveVolume(v) => s.inactive_volume = v.clamp(0.0, 1.0),
        SettingChange::MusicVolume(v) => s.music = (*v as f32).clamp(0.0, 1.0),
        SettingChange::EffectVolume(v) => s.sample = (*v as f32).clamp(0.0, 1.0),
        SettingChange::HitsoundVolume(v) => s.hitsound = (*v as f32).clamp(0.0, 1.0),
        SettingChange::AudioOffset(v) => s.offset_ms = v.clamp(-500.0, 500.0),
        SettingChange::BackgroundDim(v) => s.dim = (*v as f32).clamp(0.0, 1.0),
        SettingChange::CursorSize(v) => s.cursor_size = (*v as f32).clamp(0.1, 2.0),
        SettingChange::LightenDuringBreaks(v) => s.lighten_during_breaks = *v,
        SettingChange::HitLighting(v) => s.hit_lighting = *v,
        SettingChange::HighPrecisionMouse(v) => s.raw_input = *v,
        SettingChange::DisableMouseButtons(v) => s.disable_mouse_buttons = *v,
        SettingChange::ExclusiveAudio(v) => s.exclusive_audio = *v,
        SettingChange::StableRules(v) => s.stable_rules = *v,
        SettingChange::ShowPlayerLoader(v) => s.show_loader = *v,
        SettingChange::FastMode(v) => s.fast_mode = *v,
        SettingChange::WindowMode(i) => {
            if let Some(m) = MODES.get(*i) {
                s.display = *m;
            }
        }
        // lazer: `LayoutSettings`' resolution dropdowns write `FrameworkSetting.WindowedSize` / `SizeFullscreen`;
        // the window owner applies the new size (game.rs `sync_settings`). The windowed pick is clamped into
        // the usable bounds (height minus the titlebar) before it is stored, unless it is the size already
        // stored (`LayoutSettings`' windowed handler returns early then).
        SettingChange::Resolution(size) => match s.display {
            DisplayMode::Fullscreen => s.fullscreen_size = *size,
            DisplayMode::Windowed => {
                if *size != s.windowed_size {
                    let (_, usable, top_bar) = display_modes();
                    if usable != [0, 0] {
                        s.windowed_size = [size[0].min(usable[0]), size[1].min(usable[1].saturating_sub(top_bar))];
                    } else {
                        s.windowed_size = *size;
                    }
                }
            }
            DisplayMode::Borderless => {}
        },
        SettingChange::FrameLimit(i) => {
            if let Some(f) = frames.get(*i) {
                s.frame_limit = *f;
            }
        }
        SettingChange::Skin(i) => {
            if let Some(n) = skins.get(*i) {
                s.skin = Some(n.clone());
            }
        }
        SettingChange::OutputDevice(i) => {
            let selected = devices.get(*i).filter(|d| !d.id.is_empty());
            s.output_device = selected.map(|d| d.id.clone());
            s.output_device_name = selected.map(|d| d.name.clone());
        }
        SettingChange::Language(i) => {
            s.language = osu_lazer::lang::culture(*i).to_string();
            osu_lazer::lang::set_current(*i);
        }
        SettingChange::Presentation(i) => s.presentation = if *i == 0 { Presentation::Lazer } else { Presentation::Stable },
        SettingChange::Controls(i) => s.controls = if *i == 0 { Controls::Lazer } else { Controls::Stable },
        SettingChange::KeyLeft(k) => {
            if !k.is_none() && k.scan == s.key_right.scan {
                return false;
            }
            s.key_left = binding_of(k);
        }
        SettingChange::KeyRight(k) => {
            if !k.is_none() && k.scan == s.key_left.scan {
                return false;
            }
            s.key_right = binding_of(k);
        }
        SettingChange::Flag(key, v) => match *key {
            "show_fps" => s.set_fps_display(usize::from(*v)),
            // lazer: `VideoSettings` maps the check box to `HardwareVideoDecoder.Any` / `.None`. Video playback is
            // out of scope in osu-rs, so this stored value changes nothing in the game.
            "hw_video" => s.hw_video = *v,
            "menu_voice" => s.menu_voice = *v,
            "menu_tips" => s.menu_tips = *v,
            "menu_music" => s.menu_music = *v,
            "leaderboard" => s.gameplay_leaderboard = *v,
            "screenshot_cursor" => s.screenshot_cursor = *v,
            "mod_search_active" => s.mod_search_active = *v,
            "song_select_blur" => s.song_select_blur = *v,
            "show_converted" => s.show_converted_beatmaps = *v,
            "show_unicode" => s.show_unicode = *v,
            "prefer_24_hour" => s.prefer_24_hour = *v,
            "check_updates" => s.check_updates = *v,
            "startup_tips" => s.startup_tips = *v,
            "skin_browser" => s.skin_browser = *v,
            "online_downloads" => s.online_downloads = *v,
            "always_first_combo_break" => s.first_combo_break = Some(*v),
            "beatmap_hitsounds" => s.beatmap_hitsounds = Some(*v),
            "auto_offset" => s.auto_adjust_beatmap_offset = Some(*v),
            "auto_cursor_size" => s.auto_cursor_size = *v,
            "cursor_rotation" => s.cursor_rotation = *v,
            "require_hold" => s.require_hold = *v,
            "mouse_disable_wheel" => s.mouse_disable_wheel = *v,
            "win_key" => s.disable_win_key = *v,
            "beatmap_colours" => s.beatmap_colours = *v,
            "beatmap_skins" => s.beatmap_skins = *v,
            "fade_playfield" => s.fade_playfield = *v,
            "show_hold_button" => s.show_hold_button = *v,
            "key_overlay" => s.key_overlay = *v,
            "replay_overlay" => s.replay_overlay = *v,
            // lazer: ReplayAnalysisSettings binds these to OsuRulesetSetting.Replay* (edited in the replay drawer, not this panel)
            "replay_click_markers" => s.replay_click_markers = *v,
            "replay_frame_markers" => s.replay_frame_markers = *v,
            "replay_cursor_path" => s.replay_cursor_path = *v,
            "replay_hide_cursor" => s.replay_hide_cursor = *v,
            "slider_dev" => s.slider_dev = *v,
            "replay_timeline_marks" => s.replay_timeline_marks = *v,
            "replay_hit_error_readout" => s.replay_hit_error_readout = *v,
            "snaking_in" => s.snaking_in = *v,
            "snaking_out" => s.snaking_out = *v,
            "hit_animations" => s.hit_animations = *v,
            "cursor_trail" => s.cursor_trail = *v,
            "cursor_ripples" => s.cursor_ripples = *v,
            "first_object_vis" => s.first_object_vis = *v,
            // a control of a feature osu-rs does not have is disabled and never reports a change
            other => debug_assert!(false, "no setting behind the flag {other}"),
        },
        SettingChange::Num(key, v) => match *key {
            "blur" => s.blur = (*v as f32).clamp(0.0, 1.0),
            "menu_cursor_size" => s.menu_cursor_size = (*v as f32).clamp(0.5, 2.0),
            "hold_delay" => s.hold_delay = v.clamp(0.0, 500.0),
            "ui_scale" => s.ui_scale = (*v as f32).clamp(0.8, 1.6),
            "scaling_pos_x" => s.scaling_pos[0] = (*v as f32).clamp(0.0, 1.0),
            "scaling_pos_y" => s.scaling_pos[1] = (*v as f32).clamp(0.0, 1.0),
            "scaling_size_x" => s.scaling_size[0] = (*v as f32).clamp(0.2, 1.0),
            "scaling_size_y" => s.scaling_size[1] = (*v as f32).clamp(0.2, 1.0),
            "scaling_dim" => s.scaling_dim = (*v as f32).clamp(0.5, 1.0),
            "combo_norm" => s.combo_norm = (*v as f32).clamp(0.0, 1.0),
            "sensitivity" => s.sensitivity = v.clamp(0.1, 10.0),
            "replay_display_length" => s.replay_display_length = (*v).round().clamp(200.0, 2000.0) as i32,
            "positional" => s.positional = Some((*v as f32).clamp(0.0, 1.0)),
            other => debug_assert!(false, "no setting behind the slider {other}"),
        },
        SettingChange::Choice(key, i) => match *key {
            // lazer: RandomSelectAlgorithm: RandomPermutation (never repeat), Random
            "random_algorithm" => s.true_random = *i == 1,
            // lazer: PlayfieldBorderStyle: None, Corners, Full
            "playfield_border" => s.playfield_border = (*i).min(2) as u8,
            // lazer: ScalingMode: Off, Everything, ExcludeOverlays, Gameplay
            "screen_scaling" => s.scaling_mode = (*i).min(3) as u8,
            // lazer: ModSelectHotkeyStyle: Sequential, Classic
            "hotkey_style" => s.mod_hotkeys_classic = *i == 1,
            // lazer: ScoringMode: Standardised, Classic
            "score_display" => s.classic_score = *i == 1,
            // lazer: HUDVisibilityMode: Never, HideDuringGameplay, Always
            "hud_mode" => s.hud_visibility = (*i).min(2) as u8,
            // lazer: ReleaseStream: Release, Beta
            "release_stream" => s.release_beta = *i == 1,
            // lazer: ScreenshotFormat: Jpg, Png
            "screenshot_format" => s.screenshot_png = *i == 1,
            // osu-rs's own: Details beside the playfield, FPS box (hover for details)
            "fps_display" => s.set_fps_display(*i),
            // lazer: IntroSequence: Circles, Welcome, Triangles, Random
            // osu-rs's own: Full (lazer), Dimmed, Off
            "intro_flash" => s.intro_flash = (*i).min(2) as u8,
            "intro_sequence" => s.intro_sequence = (*i).min(3) as u8,
            // lazer: BackgroundSource: Skin, Beatmap, BeatmapWithStoryboard
            "background_source" => s.background_source = (*i).min(2) as u8,
            // lazer: SeasonalBackgroundMode: Always, Sometimes, Never
            "seasonal" => s.seasonal = (*i).min(2) as u8,
            // lazer: OsuConfineMouseMode: Never, DuringGameplay, Always
            "confine_mouse" => s.confine_mouse = (*i).min(2) as u8,
            other => debug_assert!(false, "no setting behind the dropdown {other}"),
        },
    }
    true
}

/// What lazer's own `game.ini` holds for the sound settings the overlay can override (read once: the file is lazer's, read only).
pub(crate) fn lazer_audio() -> AudioSettings {
    static BASE: OnceLock<AudioSettings> = OnceLock::new();
    *BASE.get_or_init(AudioSettings::load)
}

fn index_of<T: PartialEq>(v: &[T], x: &T) -> usize {
    v.iter().position(|y| y == x).unwrap_or(0)
}

/// Builds the dropdown's device list: `"Default"` first (empty ID), then `real_devices`
/// keyed by endpoint ID (same friendly names stay separate entries).
/// lazer: osu.Game/Overlays/Settings/Sections/Audio/AudioDevicesSettings.cs (`updateItems`)
pub fn output_device_items(real_devices: &[osu_audio::OutputDevice], saved: Option<&str>) -> Vec<osu_audio::OutputDevice> {
    named_devices(real_devices, saved, None)
}

fn named_devices(real_devices: &[osu_audio::OutputDevice], saved: Option<&str>, name: Option<&str>) -> Vec<osu_audio::OutputDevice> {
    let mut out = Vec::with_capacity(2 + real_devices.len());
    out.push(osu_audio::OutputDevice { id: String::new(), name: "Default".into() });
    for d in real_devices {
        if !d.id.is_empty() && !out.iter().any(|existing| existing.id == d.id) {
            out.push(d.clone());
        }
    }
    // lazer: AudioDevicesSettings.updateItems: the preferred device stays listed while it is unplugged, so picking
    // Default is a real change that clears it.
    if let Some(id) = saved.filter(|id| !id.is_empty() && !out.iter().any(|d| d.id == *id)) {
        out.push(osu_audio::OutputDevice { id: id.to_string(), name: name.unwrap_or("Unavailable device").into() });
    }
    out
}

/// Gives the model the values of `s` without telling the host about them (the overlay shows them; nothing changed).
pub fn load_model(m: &SettingsModel, s: &Settings, skins: &[String], frames: &[FrameLimit]) {
    load_model_with_devices(m, s, skins, frames, &named_devices(&[], s.output_device.as_deref(), s.output_device_name.as_deref()));
}

/// [`load_model`] with the current output device list (matched by ID; missing -> Default).
pub fn load_model_with_devices(
    m: &SettingsModel,
    s: &Settings,
    skins: &[String],
    frames: &[FrameLimit],
    devices: &[osu_audio::OutputDevice],
) {
    m.master.set_silent(s.master as f64);
    m.inactive_volume.set_silent(s.inactive_volume);
    m.music.set_silent(s.music as f64);
    m.effects.set_silent(s.sample as f64);
    m.hitsound.set_silent(s.hitsound as f64);
    m.offset.set_silent(s.offset_ms);
    m.dim.set_silent(s.dim as f64);
    m.num("blur").set_silent(s.blur as f64);
    m.cursor_size.set_silent(s.cursor_size as f64);
    m.lighten.set_silent(s.lighten_during_breaks);
    m.hit_lighting.set_silent(s.hit_lighting);
    m.raw_input.set_silent(s.raw_input);
    m.disable_buttons.set_silent(s.disable_mouse_buttons);
    m.exclusive_audio.set_silent(s.exclusive_audio);
    m.stable_rules.set_silent(s.stable_rules);
    m.show_loader.set_silent(s.show_loader);
    m.fast_mode.set_silent(s.fast_mode);
    m.window_mode.set_silent(index_of(&MODES, &s.display));
    sync_resolution_items(m, s.display, s);
    m.frame_limit.set_silent(index_of(frames, &s.frame_limit));
    // shortcut: no skin chosen (`None`: the skin lazer has selected) shows as the first entry
    m.skin.set_silent(s.skin.as_ref().map_or(0, |n| skins.iter().position(|k| k.eq_ignore_ascii_case(n)).unwrap_or(0)));
    let dev_idx = s
        .output_device
        .as_deref()
        .and_then(|id| devices.iter().position(|d| d.id == id))
        .unwrap_or(0);
    m.output_device.set_silent(dev_idx);
    m.set_language_silent(osu_lazer::lang::index_of_culture(&s.language));
    m.presentation.set_silent(if s.presentation == Presentation::Lazer { 0 } else { 1 });
    m.controls.set_silent(if s.controls == Controls::Lazer { 0 } else { 1 });
    *m.key_left.borrow_mut() = choice_of(&s.key_left);
    *m.key_right.borrow_mut() = choice_of(&s.key_right);
    let base = lazer_audio();
    m.flag("show_fps").set_silent(s.show_fps);
    m.flag("hw_video").set_silent(s.hw_video);
    m.flag("menu_voice").set_silent(s.menu_voice);
    m.flag("menu_tips").set_silent(s.menu_tips);
    m.flag("menu_music").set_silent(s.menu_music);
    m.flag("leaderboard").set_silent(s.gameplay_leaderboard);
    m.flag("mod_search_active").set_silent(s.mod_search_active);
    m.choice("hotkey_style").set_silent(usize::from(s.mod_hotkeys_classic));
    m.flag("auto_cursor_size").set_silent(s.auto_cursor_size);
    m.flag("cursor_rotation").set_silent(s.cursor_rotation);
    m.flag("require_hold").set_silent(s.require_hold);
    m.flag("mouse_disable_wheel").set_silent(s.mouse_disable_wheel);
    m.flag("win_key").set_silent(s.disable_win_key);
    m.num("sensitivity").set_silent(s.sensitivity);
    m.choice("confine_mouse").set_silent(usize::from(s.confine_mouse.min(2)));
    m.flag("beatmap_colours").set_silent(s.beatmap_colours);
    m.flag("beatmap_skins").set_silent(s.beatmap_skins);
    m.flag("fade_playfield").set_silent(s.fade_playfield);
    m.choice("playfield_border").set_silent(s.playfield_border.min(2) as usize);
    m.flag("song_select_blur").set_silent(s.song_select_blur);
    m.flag("show_converted").set_silent(s.show_converted_beatmaps);
    m.flag("show_unicode").set_silent(s.show_unicode);
    m.flag("prefer_24_hour").set_silent(s.prefer_24_hour);
    m.flag("check_updates").set_silent(s.check_updates);
    m.flag("startup_tips").set_silent(s.startup_tips);
    m.flag("skin_browser").set_silent(s.skin_browser);
    m.choice("release_stream").set_silent(usize::from(s.release_beta));
    m.choice("screenshot_format").set_silent(usize::from(s.screenshot_png));
    m.flag("screenshot_cursor").set_silent(s.screenshot_cursor);
    m.choice("fps_display").set_silent(s.fps_display());
    m.choice("intro_flash").set_silent(usize::from(s.intro_flash.min(2)));
    m.choice("intro_sequence").set_silent(usize::from(s.intro_sequence));
    m.choice("background_source").set_silent(usize::from(s.background_source));
    m.choice("seasonal").set_silent(usize::from(s.seasonal));
    m.flag("online_downloads").set_silent(s.online_downloads);
    m.flag("always_first_combo_break").set_silent(s.first_combo_break.unwrap_or(base.always_play_first_combo_break));
    m.flag("beatmap_hitsounds").set_silent(s.beatmap_hitsounds.unwrap_or(base.beatmap_hitsounds));
    m.flag("auto_offset").set_silent(s.auto_adjust_beatmap_offset.unwrap_or(base.automatically_adjust_beatmap_offset));
    m.num("menu_cursor_size").set_silent(s.menu_cursor_size as f64);
    m.num("hold_delay").set_silent(s.hold_delay);
    m.num("ui_scale").set_silent(s.ui_scale as f64);
    m.choice("screen_scaling").set_silent(s.scaling_mode.min(3) as usize);
    m.num("scaling_pos_x").set_silent(s.scaling_pos[0] as f64);
    m.num("scaling_pos_y").set_silent(s.scaling_pos[1] as f64);
    m.num("scaling_size_x").set_silent(s.scaling_size[0] as f64);
    m.num("scaling_size_y").set_silent(s.scaling_size[1] as f64);
    m.num("scaling_dim").set_silent(s.scaling_dim as f64);
    m.flag("show_hold_button").set_silent(s.show_hold_button);
    m.flag("key_overlay").set_silent(s.key_overlay);
    m.flag("replay_overlay").set_silent(s.replay_overlay);
    m.flag("slider_dev").set_silent(s.slider_dev);
    m.flag("replay_timeline_marks").set_silent(s.replay_timeline_marks);
    m.flag("replay_hit_error_readout").set_silent(s.replay_hit_error_readout);
    m.flag("snaking_in").set_silent(s.snaking_in);
    m.flag("snaking_out").set_silent(s.snaking_out);
    m.flag("hit_animations").set_silent(s.hit_animations);
    m.flag("cursor_trail").set_silent(s.cursor_trail);
    m.flag("cursor_ripples").set_silent(s.cursor_ripples);
    m.flag("first_object_vis").set_silent(s.first_object_vis);
    m.num("combo_norm").set_silent(s.combo_norm as f64);
    sync_scaling_rows(m, s.scaling_mode.min(3) as usize);
    sync_sensitivity_row(m, s);
    sync_confine_row(m, s);
    m.num("positional").set_silent(s.positional.unwrap_or(base.positional) as f64);
    m.choice("random_algorithm").set_silent(usize::from(s.true_random));
    m.choice("score_display").set_silent(usize::from(s.classic_score));
    m.choice("hud_mode").set_silent(usize::from(s.hud_visibility.min(2)));
}

/// lazer: `LayoutSettings.updateScalingModeVisibility` (greyed here, see `osu_lazer::settings::model::scaling_rows_enabled`).
fn sync_scaling_rows(m: &SettingsModel, mode: usize) {
    let (rows, dim) = osu_lazer::settings::model::scaling_rows_enabled(mode);
    for key in ["scaling_pos_x", "scaling_pos_y", "scaling_size_x", "scaling_size_y"] {
        m.num(key).disabled.set(!rows);
    }
    m.num("scaling_dim").disabled.set(!dim);
}

/// lazer: `MouseSettings.LoadComplete` (`localSensitivity.Disabled = !relativeMode`): the sensitivity slider is
/// greyed while high precision mouse is off (the sensitivity then does nothing). During a play the mode in
/// force is the live one (`sensitivity_active`), which a mid-play toggle has already moved; in the menus
/// the retained setting decides, as lazer's bindable does.
fn sync_sensitivity_row(m: &SettingsModel, s: &Settings) {
    m.num("sensitivity").disabled.set(sensitivity_row_disabled(s.raw_input, sensitivity_active()));
}

/// lazer: `MouseSettings.updateConfineMouseModeSettingVisibility`: in exclusive fullscreen, where osu-rs minimises
/// on focus loss as lazer's `MinimiseOnFocusLossInFullscreen` default does, the confine tracker overrides the
/// dropdown, so the row is greyed there.
fn sync_confine_row(m: &SettingsModel, s: &Settings) {
    m.choice("confine_mouse").disabled.set(s.display == DisplayMode::Fullscreen);
}

/// The model the overlay shows: lazer's ranges, osu-rs's own defaults (what the revert buttons put back).
pub fn build_model(s: &Settings, skins: &[String], frames: &[FrameLimit]) -> Rc<SettingsModel> {
    build_model_with_devices(s, skins, frames, &named_devices(&[], s.output_device.as_deref(), s.output_device_name.as_deref()))
}

/// [`build_model`] with an explicit output device list.
pub fn build_model_with_devices(
    s: &Settings,
    skins: &[String],
    frames: &[FrameLimit],
    devices: &[osu_audio::OutputDevice],
) -> Rc<SettingsModel> {
    let d = Settings::default();
    let frame_labels = FrameLimit::labels(frames, None);
    let frame_refs: Vec<&str> = frame_labels.iter().map(String::as_str).collect();
    let skin_refs: Vec<&str> = skins.iter().map(String::as_str).collect();
    let model = Rc::new(SettingsModel::new(&frame_refs, &skin_refs, (choice_of(&d.key_left), choice_of(&d.key_right))));
    model.master.set_default_value(d.master as f64);
    model.inactive_volume.set_default_value(d.inactive_volume);
    model.music.set_default_value(d.music as f64);
    model.effects.set_default_value(d.sample as f64);
    model.hitsound.set_default_value(d.hitsound as f64);
    model.offset.set_default_value(d.offset_ms);
    model.dim.set_default_value(d.dim as f64);
    model.cursor_size.set_default_value(d.cursor_size as f64);
    model.lighten.set_default_value(d.lighten_during_breaks);
    model.hit_lighting.set_default_value(d.hit_lighting);
    model.raw_input.set_default_value(d.raw_input);
    model.disable_buttons.set_default_value(d.disable_mouse_buttons);
    model.exclusive_audio.set_default_value(d.exclusive_audio);
    model.stable_rules.set_default_value(d.stable_rules);
    model.show_loader.set_default_value(d.show_loader);
    model.fast_mode.set_default_value(d.fast_mode);
    model.window_mode.set_default_index(index_of(&MODES, &d.display));
    model.frame_limit.set_default_index(index_of(frames, &d.frame_limit));
    model.skin.set_default_index(0);
    model.output_device.set_default_index(0);
    model.output_device.set_items_silent(devices.iter().map(|d| d.name.clone()).collect());
    // osu-rs blurs song select's picture unless told otherwise (lazer: off); every other default is lazer's (the registry's)
    model.flag("song_select_blur").set_default_value(d.song_select_blur);
    model.flag("win_key").set_default_value(d.disable_win_key);
    model.num("sensitivity").set_default_value(d.sensitivity);
    model.choice("confine_mouse").set_default_index(usize::from(d.confine_mouse));
    load_model_with_devices(&model, s, skins, frames, devices);
    model
}

pub struct LazerSettings {
    tree: Tree,
    input: InputManager,
    panel: SettingsPanel,
    /// lazer's `OsuTooltipContainer`: the settings' hint tooltips
    tooltips: osu_lazer::tooltip::OsuTooltipContainer,
    emitter: Emitter,
    content: NodeId,
    size: Vec2,
    started: Instant,
    #[cfg(test)]
    manual_ms: Option<f64>,
    last_ms: Option<f64>,
    first: bool,
    inputs: Vec<Input>,
    mouse_down: bool,
    /// The hub's window state as of the last `paint` (the real left button, the focus, the
    /// beatmap listing up): read by `frame`'s danger-hold check, which runs inside a hub borrow and so
    /// cannot borrow the hub itself (`hub::with` panics on a second borrow).
    hold_physical_down: bool,
    hold_focused: bool,
    hold_listing_open: bool,
    /// The position and size rows' changes held back while a slider is dragged in `Everything` mode (lazer: `TransferValueOnCommit`).
    deferred: Vec<SettingChange>,
    skins: Vec<String>,
    skin_refresh: Option<mpsc::Receiver<Vec<String>>>,
    pending_skins: Option<Vec<String>>,
    /// The names a panel dropped for a play had: this one's rows until the refresh its open starts is in.
    known_skins: Option<Vec<String>>,
    devices: Vec<osu_audio::OutputDevice>,
    device_refresh: Option<mpsc::Receiver<Vec<osu_audio::OutputDevice>>>,
    pending_devices: Option<Vec<osu_audio::OutputDevice>>,
    frames: Vec<FrameLimit>,
    fps_entry: Option<settings::FpsEntry>,
    /// `settings::generation()` as this overlay left it (a different value: somebody else changed the settings)
    own_generation: u64,
    /// The active-mode override (`sensitivity_active`) as this overlay last synced the sensitivity row from.
    /// The window owner publishes it outside the settings generation, so a change is re-synced every frame
    /// it is seen — otherwise a publish landing after this panel's own generation sync leaves the row stale
    /// until the next unrelated settings change.
    sensitivity_active_seen: Option<bool>,
    /// Changes are in memory but not in the file yet (a slider drag saves when the button comes up).
    changed_since_release: bool,
    /// the samples the input manager reported and the panel's pop in and out, not played yet
    samples: Rc<RefCell<Vec<HostSample>>>,
    bank: crate::lazer_select::SampleBank,
    /// lazer's `DialogOverlay` over the panel: the Maintenance mass-delete confirmations
    /// (`MassDeleteConfirmationDialog`) live here, above the settings (as in `OsuGame`).
    dialogs: DialogOverlay,
    fixups: Fixups,
    /// kinds whose dangerous dialog was held to confirm, waiting to run this frame
    maintenance_confirmed: Rc<RefCell<Vec<MaintenanceKind>>>,
    trash_icon: Option<Texture>,
}

impl LazerSettings {
    /// Builds the overlay (about the cost of the other lazer screens' build: fonts and glyphs are read from `assets`).
    pub fn new(fonts: FontStore, assets: &Path, size: [f32; 2]) -> LazerSettings {
        Self::build(fonts, assets, size, initial_skin_names(), SettingsGlyphs::load(assets))
    }

    fn build(fonts: FontStore, assets: &Path, size: [f32; 2], skins: Vec<String>, glyphs: SettingsGlyphs) -> LazerSettings {
        let size = v2(size[0], size[1]);
        let s = settings::current();
        let frames = s.frame_limit.choices_with_current();
        let devices = named_devices(&[], s.output_device.as_deref(), s.output_device_name.as_deref());
        let model = build_model_with_devices(&s, &skins, &frames, &devices);
        let ScaledHost { mut tree, mut input, content, samples } = ScaledHost::new(fonts, size);
        let panel = SettingsPanel::new(
            &mut tree,
            &mut input,
            content,
            model,
            PanelOptions {
                glyphs,
                version: env!("CARGO_PKG_VERSION").into(),
                app_extras: !crate::edition::pure(),
                playback: LastHoverPlayback::default(),
                shown: false,
            },
        );
        // lazer: OsuGameBase's `OsuTooltipContainer` (the hint tooltips of the settings), over the panel
        let tooltips = osu_lazer::tooltip::OsuTooltipContainer::new(&mut tree, content, None);
        // lazer: the game's `DialogOverlay` sits above the settings overlay: the Maintenance
        // `MassDeleteConfirmationDialog`s are pushed on it (`IDialogOverlay.Push`).
        let dialogs = add_dialog_overlay(&mut tree, &mut input, content);
        // one for every panel built: each load would take the icon a new place in the atlas
        static TRASH: OnceLock<Option<Texture>> = OnceLock::new();
        let trash_icon = TRASH.get_or_init(|| osu_ui::icons::IconStore::load(assets).ok()?.solid('\u{f1f8}')).clone();
        LazerSettings {
            tree,
            input,
            panel,
            tooltips,
            emitter: Emitter::new(),
            content,
            size,
            started: Instant::now(),
            #[cfg(test)]
            manual_ms: None,
            last_ms: None,
            first: true,
            inputs: Vec::new(),
            mouse_down: false,
            hold_physical_down: false,
            hold_focused: true,
            hold_listing_open: false,
            deferred: Vec::new(),
            skins,
            skin_refresh: None,
            pending_skins: None,
            known_skins: None,
            devices,
            device_refresh: None,
            pending_devices: None,
            frames,
            fps_entry: None,
            own_generation: settings::generation(),
            sensitivity_active_seen: sensitivity_active(),
            changed_since_release: false,
            samples,
            bank: crate::lazer_select::SampleBank::new(Some(assets.to_path_buf())),
            dialogs,
            fixups: Fixups::default(),
            maintenance_confirmed: Rc::default(),
            trash_icon,
        }
    }

    /// Plays the sounds the overlay made since the last call (hover, click, toggle, the panel's pop in and out).
    pub fn play_samples(&mut self, engine: &osu_audio::AudioEngine) {
        self.collect_panel_samples();
        let pending = std::mem::take(&mut *self.samples.borrow_mut());
        for s in &pending {
            self.bank.play(engine, s);
        }
    }

    /// The sounds not played yet, taken (what [`play_samples`](Self::play_samples) would play).
    pub fn take_samples(&mut self) -> Vec<HostSample> {
        self.collect_panel_samples();
        std::mem::take(&mut *self.samples.borrow_mut())
    }

    /// The panel's own samples: its pop in and out, and the key samples of the search box.
    fn collect_panel_samples(&mut self) {
        for (name, balance) in self.panel.take_pop_samples() {
            self.samples.borrow_mut().push(HostSample { name: name.to_string(), frequency: 1.0, volume: 1.0, balance });
        }
        for (name, frequency) in self.panel.take_search_samples() {
            self.samples.borrow_mut().push(HostSample { name, frequency, volume: 1.0, balance: 0.0 });
        }
    }

    /// The dialog samples of one frame (pop in/out, the dangerous hold's ticks and select) join the queue
    /// `play_samples` plays.
    fn drain_dialog_samples(&mut self, p: &mut Pending) {
        for s in p.0.drain(..).filter(|e| e.kind == "sample") {
            let get = |k: &str| s.details.iter().find(|(n, _)| n == k).and_then(|(_, v)| v.parse::<f64>().ok());
            self.samples.borrow_mut().push(HostSample { name: s.event.clone(), frequency: get("frequency").unwrap_or(1.0), volume: get("volume").unwrap_or(1.0), balance: get("balance").unwrap_or(0.0) });
        }
        let _ = self.dialogs.take_events();
    }

    /// lazer: `dialogOverlay.Push(new MassDeleteConfirmationDialog(deleteAction, content))`: the dialog over
    /// the panel; `deleteAction` runs only after the dangerous button's hold completes (which keys never do,
    /// by the 2026-12-09 decision), then through [`Self::run_confirmed_maintenance`].
    fn show_maintenance_dialog(&mut self, kind: MaintenanceKind) {
        // Delete ALL skins / scores do not ship (see `MaintenanceKind::shipped`): no dialog is ever shown
        // for them, whatever asks — the button is disabled, the panel drops the event, and this refuses it.
        if !kind.shipped() {
            crate::diag_warn!("maintenance: refused a dialog for a bulk delete that is disabled ({kind:?})");
            return;
        }
        let queue = self.maintenance_confirmed.clone();
        let content = mass_delete_content(self.trash_icon.clone(), kind.delete_body(), Box::new(move |_, _| queue.borrow_mut().push(kind)));
        let dialog = self.dialogs.create_dialog(&mut self.tree, &mut self.input, content, LastHoverPlayback::default(), &self.fixups);
        self.dialogs.push(&dialog);
    }

    /// Runs the deletions whose dialogs were confirmed since the last frame (a hold completing in a frame
    /// whose delete then runs in that same frame, as lazer’s action runs on the hold’s completion).
    fn run_confirmed_maintenance(&mut self) {
        let confirmed: Vec<MaintenanceKind> = std::mem::take(&mut *self.maintenance_confirmed.borrow_mut());
        for kind in confirmed {
            // a kind that does not ship never runs, even if a dialog somehow confirmed it
            // (`maintenance::run_delete` refuses it again at the dispatch)
            if !kind.shipped() {
                crate::diag_warn!("maintenance: refused to run a bulk delete that is disabled ({kind:?})");
                continue;
            }
            match crate::maintenance::run_delete(kind) {
                Ok((_, text)) => self.maintenance_toast(&text),
                Err(e) => {
                    crate::diag_warn!("maintenance: {e}");
                    self.maintenance_toast(&e);
                }
            }
        }
    }

    fn run_maintenance_restore(&mut self, kind: MaintenanceRestore) {
        match crate::maintenance::run_restore(kind) {
            Ok((_, text)) => self.maintenance_toast(&text),
            Err(e) => {
                crate::diag_warn!("maintenance: {e}");
                self.maintenance_toast(&e);
            }
        }
    }

    /// The result toast of a maintenance action (lazer's completion notifications for collections, mod
    /// presets, offsets and videos; the rest get the same toast in osu-rs's words).
    fn maintenance_toast(&mut self, text: &str) {
        crate::updater::post_tip(text, None, [self.size.x, self.size.y]);
    }

    /// Open (taking the input), not merely sliding away.
    pub fn is_open(&self) -> bool {
        self.panel.is_shown()
    }

    /// Open or still sliding: drawn.
    pub fn visible(&self) -> bool {
        self.panel.is_visible(&self.tree)
    }

    /// Whether the panel can be dropped: gone from the screen with nothing left to apply.
    fn idle(&self) -> bool {
        !self.visible() && !self.mouse_down && self.deferred.is_empty() && !self.dialogs.is_visible() && self.maintenance_confirmed.borrow().is_empty()
    }

    fn restore(&mut self, kept: Kept) {
        self.skin_refresh = kept.skin_refresh;
        self.pending_skins = kept.pending_skins;
        self.known_skins = Some(kept.skins);
        self.panel.model.output_device.set_items(&mut self.tree, &mut self.input, kept.devices.iter().map(|d| d.name.clone()).collect());
        self.devices = kept.devices;
        self.device_refresh = kept.device_refresh;
        self.pending_devices = kept.pending_devices;
        self.bank = kept.bank;
        self.panel.restore_view(&mut self.tree, &kept.search, kept.scroll);
    }

    fn prepare_open(&mut self) {
        if self.skin_refresh.is_none() && self.pending_skins.is_none() {
            self.skin_refresh = take_warm_skin_refresh().or_else(start_skin_refresh);
        }
        if let Some(known) = self.known_skins.take() && self.pending_skins.is_none() {
            self.pending_skins = Some(known);
        }
        if self.device_refresh.is_none() && self.pending_devices.is_none() {
            self.device_refresh = start_device_refresh();
        }
        // Materialize the skin choice list now, before the panel shows: the rows are built only here (and by
        // `apply_pending_skins` while the panel is open), never for the hidden panel at startup.
        self.drain_pending_skins();
        self.materialize_pending_skins();
        self.apply_pending_devices();
        self.reload_values();
        // The hidden panel does not tick. Start PopIn on the current clock, even after a long wait.
        self.tree.set_clock_time(ClockId(0), self.now());
    }

    pub fn open(&mut self) {
        if self.is_open() {
            return;
        }
        self.prepare_open();
        self.panel.show(&mut self.tree);
    }

    /// `SettingsOverlay.ShowAtControl<AudioOffsetAdjustControl>()`
    pub fn open_at_offset(&mut self) {
        if !self.is_open() {
            self.prepare_open();
        }
        self.panel.show_at_offset(&mut self.tree);
    }

    /// Aborts a running dangerous hold (a captured `MouseUp`, focus loss, a modal overlay over the
    /// dialog): the hold's progress fades, nothing is deleted, and this tree's idea of the button is
    /// cleared with a synthetic release queued for the next input update.
    fn abort_danger_holds(&mut self) {
        if !self.dialogs.danger_hold_active() {
            return;
        }
        let t = self.tree.clock_time(ClockId(0));
        self.dialogs.abort_current_danger_holds(t);
        self.mouse_down = false;
        self.inputs.push(Input::MouseButton(MouseButton::Left, false));
    }

    pub fn close(&mut self) {
        self.abort_danger_holds();
        if self.dialogs.is_visible() {
            // the panel closing dismisses a maintenance dialog with it (its cancel button, no deletion)
            let mut p = Pending::default();
            self.dialogs.hide(&mut self.tree, &mut self.input, &mut p);
            self.drain_dialog_samples(&mut p);
        }
        self.panel.hide(&mut self.tree);
    }

    pub fn toggle(&mut self) {
        if self.is_open() {
            self.close();
        } else {
            self.open();
        }
    }

    pub fn resize(&mut self, w: f32, h: f32) {
        let size = v2(w, h);
        if size == self.size {
            return;
        }
        self.size = size;
        let root = self.tree.root();
        self.tree.set_size(root, size);
        set_scaling(&mut self.tree, self.content, size);
    }

    /// Imports supply the next list. Keep the rows and indices stable while the Skin menu is open.
    pub fn refresh_skins(&mut self, names: Vec<String>) {
        self.skin_refresh = None;
        self.pending_skins = Some(names);
    }

    fn apply_pending_skins(&mut self) {
        if self.is_open() && self.panel.model.skin.is_menu_open() {
            return;
        }
        self.drain_pending_skins();
        // Hidden panel: retain the names in `pending_skins` (just strings) and build no dropdown rows. The rows
        // materialize in `prepare_open`, before the panel is shown, so opening, the dropdown and its labels are
        // unchanged while startup never builds the (possibly hundreds of) hidden skin rows.
        if !self.is_open() {
            return;
        }
        self.materialize_pending_skins();
    }

    /// Takes a finished skin-name refresh into `pending_skins` without building any rows.
    fn drain_pending_skins(&mut self) {
        use mpsc::TryRecvError;
        if let Some(refresh) = &self.skin_refresh {
            match refresh.try_recv() {
                Ok(names) => self.refresh_skins(names),
                Err(TryRecvError::Disconnected) => self.skin_refresh = None,
                Err(TryRecvError::Empty) => {}
            }
        }
    }

    /// Builds the skin dropdown rows for the pending names (`Choice::set_items` rebuilds the menu rows) and
    /// selects the saved skin. Runs only at settings preparation or while the panel is open.
    fn materialize_pending_skins(&mut self) {
        if let Some(names) = self.pending_skins.take() {
            let skin = &self.panel.model.skin;
            let index = settings::current().skin.as_ref().and_then(|name| names.iter().position(|item| item.eq_ignore_ascii_case(name)));
            skin.set_items(&mut self.tree, &mut self.input, names.clone());
            skin.set_silent(index.unwrap_or(0));
            self.skins = names;
        }
    }

    /// Replaces the output device dropdown items (e.g. after background enumeration or in tests).
    pub fn refresh_output_devices(&mut self, real_devices: Vec<osu_audio::OutputDevice>) {
        self.device_refresh = None;
        self.pending_devices = Some(real_devices);
    }

    /// Current items shown in the output device dropdown (for tests).
    #[cfg(test)]
    pub fn output_device_items(&self) -> Vec<String> {
        self.panel.model.output_device.items()
    }

    fn apply_pending_devices(&mut self) {
        use mpsc::TryRecvError;
        if self.is_open() && self.panel.model.output_device.is_menu_open() {
            return;
        }
        if let Some(refresh) = &self.device_refresh {
            match refresh.try_recv() {
                Ok(devices) => self.refresh_output_devices(devices),
                Err(TryRecvError::Disconnected) => self.device_refresh = None,
                Err(TryRecvError::Empty) => {}
            }
        }
        if let Some(real_devices) = self.pending_devices.take() {
            let s = settings::current();
            let saved = s.output_device;
            let devices = named_devices(&real_devices, saved.as_deref(), s.output_device_name.as_deref());
            let index = saved
                .as_deref()
                .and_then(|id| devices.iter().position(|d| d.id == id))
                .unwrap_or(0);
            self.panel
                .model
                .output_device
                .set_items(&mut self.tree, &mut self.input, devices.iter().map(|d| d.name.clone()).collect());
            self.panel.model.output_device.set_silent(index);
            self.devices = devices;
        }
    }

    fn refresh_frame_labels(&mut self) {
        let labels = FrameLimit::labels(&self.frames, self.fps_entry.as_ref());
        self.panel.model.frame_limit.set_items(&mut self.tree, &mut self.input, labels);
    }

    fn reload_values(&mut self) {
        self.fps_entry = None;
        let s = settings::current();
        self.frames = s.frame_limit.choices_with_current();
        self.refresh_frame_labels();
        load_model_with_devices(&self.panel.model, &s, &self.skins, &self.frames, &self.devices);
        self.own_generation = settings::generation();
    }

    // ---- input (window pixels) ----

    pub fn mouse_move(&mut self, p: [f32; 2]) {
        self.inputs.push(Input::MouseMove(v2(p[0], p[1])));
    }

    /// The cursor left the window: hover clears (framework: `UserInputManager.HandleHoverEvents` with `CursorInWindow` false).
    pub fn mouse_leave(&mut self) {
        self.inputs.push(Input::CursorLeft);
    }

    /// A press outside the panel closes it (lazer: the dismiss container); it does not reach the screen below.
    pub fn mouse_button(&mut self, b: MouseButton, down: bool, at: [f32; 2]) {
        if down && self.fps_entry.is_some() {
            self.reload_values();
        }
        // while a maintenance dialog is up it takes the clicks (a press and release outside it dismisses
        // the dialog by the overlay's own rule); the panel does not close underneath it
        if down && b == MouseButton::Left && !self.dialogs.is_visible() && !self.panel.contains(&self.tree, v2(at[0], at[1])) {
            self.close();
            return;
        }
        if b == MouseButton::Left {
            self.mouse_down = down;
            // The hub's physical-button state is recorded by the window owner from the raw event
            // before routing (`game.rs hub_event`): this runs inside a hub borrow,
            // so borrowing the hub here panics.
        }
        self.inputs.push(Input::MouseButton(b, down));
    }

    pub fn scroll(&mut self, notches: f32) {
        self.scroll_delta(v2(0.0, notches), false);
    }

    /// A wheel movement on both axes (a touchpad's sideways swipe included).
    pub fn scroll_delta(&mut self, delta: Vec2, precise: bool) {
        self.inputs.push(Input::Scroll { delta, precise });
    }

    /// A key went down (`text` is what it types; `chord`: another modifier than the key's own is held). A key row that waits takes the key
    /// as the hit key (lazer: `KeyBindingRow.OnKeyDown`); Escape goes back one step; Backspace and typed text go to the search box.
    pub fn key_down(&mut self, code: KeyCode, text: Option<&str>, ctrl: bool, chord: bool) {
        // a maintenance dialog takes every key while it is shown (lazer: `BlockNonPositionalInput`):
        // Escape goes back, Enter/Space and the number keys never press its dangerous button
        if self.dialogs.is_visible() {
            if let Some(k) = crate::lazer_menu::ui_key(code) {
                let mut p = Pending::default();
                self.dialogs.key_down(&mut self.tree, &mut p, k);
                self.drain_dialog_samples(&mut p);
            }
            return;
        }
        if let Some(entry) = &mut self.fps_entry {
            if entry.key(code, text.filter(|_| !ctrl)) {
                self.reload_values();
            } else {
                self.refresh_frame_labels();
            }
            return;
        }
        if self.panel.keys.is_listening() {
            if code == KeyCode::Escape {
                self.panel.keys.cancel();
            } else if self.panel.keys.is_waiting_for_key() {
                match hit_key_of(code) {
                    // a chord is not a key of its own: lazer's row takes the whole combination, a hit key is one key
                    _ if chord => self.panel.keys.reject("A hit key is one key: release the modifiers."),
                    // Space skips the intro and ` retries (gameplay reads hit keys first), and Alt starts Alt+Tab
                    _ if matches!(code, KeyCode::Space | KeyCode::Backquote | KeyCode::AltLeft | KeyCode::AltRight) => {
                        self.panel.keys.reject("That key has its own job in play: pick another.")
                    }
                    Some(choice) => {
                        self.panel.keys.press(choice);
                    }
                    None => self.panel.keys.reject("That key cannot be used for hitting (extended keys are not supported)."),
                }
            }
            return;
        }
        if code == KeyCode::Escape {
            self.panel.escape(&mut self.tree);
            return;
        }
        if !ctrl {
            if code == KeyCode::Backspace {
                self.panel.backspace(&mut self.tree);
                return;
            }
            if let Some(t) = text.filter(|t| t.chars().all(|c| !c.is_control())) {
                self.panel.type_text(&mut self.tree, t);
            }
        }
        if let Some(k) = crate::lazer_menu::ui_key(code) {
            self.inputs.push(Input::Key(k, true));
            self.inputs.push(Input::Key(k, false));
        }
    }

    /// One IME event for the search box.
    pub fn ime(&mut self, event: &osu_ui::ImeEvent) {
        if let Some(entry) = &mut self.fps_entry {
            if let osu_ui::ImeEvent::Commit(text) = event {
                entry.type_digits(text);
                self.refresh_frame_labels();
            }
            return;
        }
        self.panel.ime(&mut self.tree, event);
    }

    // ---- frames ----

    fn now(&self) -> f64 {
        #[cfg(test)]
        if let Some(t) = self.manual_ms {
            return t;
        }
        self.started.elapsed().as_secs_f64() * 1000.0
    }

    /// One frame at the wall clock; writes what the player changed to the settings.
    pub fn frame(&mut self) {
        let t = self.now();
        let dt = self.last_ms.map_or(0.0, |l| (t - l).max(0.0));
        self.last_ms = Some(t);
        self.tree.set_clock_time(ClockId(0), t);
        // lazer: `overlayOffsetContainer.Padding.Top = toolbarOffset`: the panel sits below the toolbar
        let inset = osu_lazer::screen_fx::layout().top_inset;
        osu_lazer::ui_scale::refresh(&mut self.tree, self.content);
        self.tree.set_padding(self.content, MarginPadding { left: 0.0, top: inset, right: 0.0, bottom: 0.0 });
        if self.first {
            self.first = false;
            self.tree.update();
        }
        self.apply_pending_skins();
        self.apply_pending_devices();
        let inputs = std::mem::take(&mut self.inputs);
        self.input.update(&mut self.tree, t, &inputs);
        self.tooltips.update(&mut self.tree, &self.input, t);
        self.panel.update(&mut self.tree);
        self.tree.update();
        if self.panel.update_after_children(&mut self.tree, dt) {
            self.tree.update();
        }
        // The real event path for a hold's release: overlays above the settings (the notification panel
        // first) capture `MouseUp`s, so this tree may never learn the button came up — the hold would run
        // on and delete. Abort against the window's own state instead (recorded by the window owner
        // before routing): button physically up, window unfocused, or a modal overlay (notification
        // panel, beatmap listing) now covering the dialog. Checked before the dialogs tick this frame,
        // so a captured release can never be the frame the hold completes in.
        if self.dialogs.danger_hold_active()
            && (!self.hold_physical_down || !self.hold_focused || crate::updater::panel_visible() || self.hold_listing_open)
        {
            self.abort_danger_holds();
        }
        {
            let mut p = Pending::default();
            self.dialogs.update(&mut self.tree, &mut self.input, &mut p);
            self.drain_dialog_samples(&mut p);
            self.fixups.update(&mut self.tree);
            self.tree.update();
        }
        self.apply_changes();
        self.run_confirmed_maintenance();
        self.apply_pending_skins();
        self.apply_pending_devices();
        for e in self.panel.take_events() {
            match e {
                // lazer: the Installation section's "Open osu! folder" shows osu-rs's own data folder (settings, caches, offsets) in Explorer
                PanelEvent::OpenFolder => {
                    if let Err(e) = crate::options::open_folder() {
                        crate::diag_warn!("settings: {e}");
                    }
                }
                PanelEvent::CheckForUpdates => crate::updater::check_now(),
                // osu-rs extra: the window thread opens the browser window at its next event (it owns the game window)
                PanelEvent::BrowseSkins => crate::skin_browser::request(),
                PanelEvent::ClearDownloads => crate::skin_browser::request_clear(),
                // lazer: BeatmapSettings/SkinSettings/ScoreSettings/... push a MassDeleteConfirmationDialog;
                // the deletion runs only when its dangerous button is held to confirm (see `run_confirmed_maintenance`)
                PanelEvent::MaintenanceDelete(kind) => self.show_maintenance_dialog(kind),
                // lazer: the restore buttons run at once, with no dialog
                PanelEvent::MaintenanceRestore(kind) => self.run_maintenance_restore(kind),
                PanelEvent::CloseRequested => self.close(),
            }
        }
        if settings::generation() != self.own_generation {
            // somebody else changed the settings (F10, Alt+Enter, the volume keys): show it
            let s = settings::current();
            load_model_with_devices(&self.panel.model, &s, &self.skins, &self.frames, &self.devices);
            if self.fps_entry.is_some() {
                self.panel.model.frame_limit.set_silent(self.frames.len());
            }
            self.own_generation = settings::generation();
        }
        // The window owner publishes the mode in force (`set_sensitivity_active`) outside the settings
        // generation, every settle of its own. When that publish lands after this panel last synced (its
        // generation sync above, or its own toggle's `apply_changes`), the row would stay stale until the
        // next unrelated settings change — so a changed applied mode re-syncs the row here, whichever
        // order the two landed in, both directions. With no raw thread the published mode is `Some(false)`
        // and the row stays greyed however the retained setting reads.
        let active = sensitivity_active();
        if active != self.sensitivity_active_seen {
            self.sensitivity_active_seen = active;
            let s = settings::current();
            sync_sensitivity_row(&self.panel.model, &s);
        }
        if self.changed_since_release && !self.mouse_down {
            settings::save_now();
            self.changed_since_release = false;
        }
    }

    fn apply_changes(&mut self) {
        let mut changes = self.panel.model.take_changes();
        changes.retain(|change| {
            if matches!(change, SettingChange::FrameLimit(i) if *i == self.frames.len()) {
                self.fps_entry = Some(settings::FpsEntry::default());
                self.refresh_frame_labels();
                return false;
            }
            true
        });
        // lazer: LayoutSettings.updateScalingModeVisibility: `slider.TransferValueOnCommit = scalingMode.Value == ScalingMode.Everything` for the
        // position and size rows, so the scaled screen (and this panel in it) does not move under the dragged slider; the value goes on release
        if self.mouse_down && settings::current().scaling_mode == 1 {
            let is_row = |c: &SettingChange| matches!(c, SettingChange::Num(k, _) if matches!(*k, "scaling_pos_x" | "scaling_pos_y" | "scaling_size_x" | "scaling_size_y"));
            let (held, rest): (Vec<_>, Vec<_>) = changes.into_iter().partition(is_row);
            self.deferred.extend(held);
            changes = rest;
        } else if !self.mouse_down && !self.deferred.is_empty() {
            changes.splice(0..0, std::mem::take(&mut self.deferred));
        }
        if changes.is_empty() {
            return;
        }
        let mut refused = false;
        let (skins, frames, devices) = (&self.skins, &self.frames, &self.devices);
        settings::update_live(|s| {
            for c in &changes {
                refused |= !apply_change_with_devices(s, c, skins, frames, devices);
            }
        });
        // An output-device pick needs no restart note: the window owner reopens the device live
        // (`game.rs` `sync_settings` calls `AudioEngine::set_output_device`, lazers `AudioDevice` change).
        self.own_generation = settings::generation();
        self.changed_since_release = true;
        let cur = settings::current();
        let mode = cur.scaling_mode.min(3) as usize;
        sync_scaling_rows(&self.panel.model, mode);
        // lazer: `LayoutSettings` swaps the resolution list with the screen mode (the windowed sizes, or
        // "Default" plus the display's modes in fullscreen)
        if changes.iter().any(|c| matches!(c, SettingChange::WindowMode(_))) {
            let s = settings::current();
            sync_resolution_items(&self.panel.model, s.display, &s);
        }
        sync_sensitivity_row(&self.panel.model, &cur);
        sync_confine_row(&self.panel.model, &cur);
        // lazer: LayoutSettings.bindPreviewEvent: the position and size sliders show the preview box in Gameplay mode
        if changes.iter().any(|c| matches!(c, SettingChange::Num(k, _) if k.starts_with("scaling_") && *k != "scaling_dim")) {
            osu_lazer::screen_scaling::show_preview();
        }
        if refused {
            // a key that the other button has: the row shows the key in force again
            let s = settings::current();
            *self.panel.model.key_left.borrow_mut() = choice_of(&s.key_left);
            *self.panel.model.key_right.borrow_mut() = choice_of(&s.key_right);
        }
    }

    /// Appends the overlay's drawing to `scene` in window pixels.
    pub fn draw(&mut self, scene: &mut Scene) {
        scene.set_window_space(true);
        self.emitter.emit(&self.tree, scene, EmitOptions::default());
        scene.set_window_space(false);
    }
}

// ---- the hub's copy and the window's events ----

/// The settings search box's IME candidate-window rectangle (window pixels), if it has the focus.
pub fn ime_rect() -> Option<(osu_ui::Vec2, osu_ui::Vec2)> {
    crate::hub::with(|h| {
        let l = h.lazer_options.as_ref()?;
        if l.is_open() { l.panel.ime_rect(&l.tree) } else { None }
    })
}

/// Whether the settings overlay is up and taking input (the old panel is `hub.options.is_open()`).
pub fn is_open() -> bool {
    crate::hub::with(|h| h.lazer_options.as_ref().is_some_and(LazerSettings::is_open))
}

/// A key binding row of the settings is waiting for its key: every key, the screenshot key too, is the binding. The conflict
/// question takes no key, so the screenshot key works while it is open.
pub fn is_listening_for_key() -> bool {
    crate::hub::with(|h| h.lazer_options.as_ref().is_some_and(|l| l.panel.keys.is_waiting_for_key()))
}

struct SettingsAssets {
    path: std::path::PathBuf,
    fonts: std::sync::Mutex<Option<FontStore>>,
    glyphs: SettingsGlyphs,
}

impl SettingsAssets {
    fn take_fonts(&self) -> Result<FontStore, String> {
        let warmed = self.fonts.lock().unwrap_or_else(|e| e.into_inner()).take();
        warmed.map_or_else(|| crate::lazer_select::read_fonts(&self.path), Ok)
    }
}

static SETTINGS_ASSETS: OnceLock<Result<SettingsAssets, String>> = OnceLock::new();
static WARM_SKINS: Mutex<Option<mpsc::Receiver<Vec<String>>>> = Mutex::new(None);

fn take_warm_skin_refresh() -> Option<mpsc::Receiver<Vec<String>>> {
    WARM_SKINS.lock().unwrap_or_else(|e| e.into_inner()).take()
}

fn start_skin_refresh() -> Option<mpsc::Receiver<Vec<String>>> {
    let (send, recv) = mpsc::channel();
    match std::thread::Builder::new().name("lazer-skin-names".into()).spawn(move || {
        let _ = send.send(settings::skin_names());
        // Another skin may be picked next: what a play let go is read here, not then.
        crate::lazer_db::restore_skin_files();
    }) {
        Ok(_) => Some(recv),
        Err(e) => {
            crate::diag_warn!("skin names worker: {e}");
            None
        }
    }
}

fn start_device_refresh() -> Option<mpsc::Receiver<Vec<osu_audio::OutputDevice>>> {
    let (send, recv) = mpsc::channel();
    match std::thread::Builder::new().name("lazer-audio-devices".into()).spawn(move || {
        let _ = send.send(osu_audio::list_output_device_entries());
    }) {
        Ok(_) => Some(recv),
        Err(e) => {
            crate::diag_warn!("audio devices worker: {e}");
            None
        }
    }
}

fn initial_skin_names() -> Vec<String> {
    let mut names = vec!["argon".to_string()];
    if let Some(name) = settings::current().skin.filter(|name| !name.eq_ignore_ascii_case("argon")) {
        names.push(name);
    }
    names
}

fn load_assets() -> Result<SettingsAssets, String> {
    let path = crate::skin::asset_dir().ok_or("no .assets/lazer folder")?;
    let fonts = crate::lazer_select::read_fonts(&path)?;
    let glyphs = SettingsGlyphs::load(&path);
    Ok(SettingsAssets { path, fonts: Mutex::new(Some(fonts)), glyphs })
}

pub fn warm_up() {
    *WARM_SKINS.lock().unwrap_or_else(|e| e.into_inner()) = start_skin_refresh();
    std::thread::Builder::new().name("lazer-settings-assets".into()).spawn(|| {
        SETTINGS_ASSETS.get_or_init(load_assets);
    }).ok();
}

fn build_panel(size: [f32; 2], assets: &SettingsAssets) -> Result<(), String> {
    let fonts = assets.take_fonts()?;
    let (imported, kept) = crate::hub::with(|h| (h.pending_skin_names.take(), h.kept_options.take()));
    let mut built = LazerSettings::build(fonts, &assets.path, size, initial_skin_names(), assets.glyphs.clone());
    match kept {
        Some(kept) => built.restore(kept),
        None => built.skin_refresh = take_warm_skin_refresh(),
    }
    if let Some(names) = imported {
        built.refresh_skins(names);
    }
    // Do not apply the names here: that built every hidden skin-dropdown row at startup. They stay in
    // `pending_skins` (or the warm receiver) and materialize in `prepare_open` when settings is first opened.
    built.tree.update();
    built.tree.shrink_to_fit();
    crate::hub::with(|h| h.lazer_options = Some(built));
    Ok(())
}

fn ensure(size: [f32; 2]) -> bool {
    if crate::hub::with(|h| h.lazer_options.is_some()) {
        return true;
    }
    let result = match SETTINGS_ASSETS.get() {
        Some(Ok(assets)) => build_panel(size, assets),
        Some(Err(e)) => Err(e.clone()),
        None => load_assets().and_then(|assets| build_panel(size, &assets)),
    };
    match result {
        Ok(()) => true,
        Err(e) => {
            crate::diag_warn!("lazer settings unavailable, the old panel is shown: {e}");
            false
        }
    }
}

/// Ctrl+O, the menu's gear, song select's Options: opens or closes the overlay. False: it is not available (the old panel should be used).
pub fn toggle(window: [f32; 2]) -> bool {
    if !ensure(window) {
        return false;
    }
    crate::hub::with(|h| {
        if let Some(l) = h.lazer_options.as_mut() {
            l.resize(window[0], window[1]);
            l.toggle();
        }
    });
    true
}

/// Opens the settings overlay scrolled to the global Audio offset control (`SettingsOverlay.ShowAtControl<AudioOffsetAdjustControl>()`).
pub fn open_at_offset(window: [f32; 2]) -> bool {
    if !ensure(window) {
        return false;
    }
    crate::hub::with(|h| {
        if let Some(l) = h.lazer_options.as_mut() {
            l.resize(window[0], window[1]);
            l.open_at_offset();
        }
    });
    true
}

/// What the player left in a panel that was dropped for a play. The settings themselves live in `settings`.
pub(crate) struct Kept {
    search: String,
    scroll: f64,
    skins: Vec<String>,
    skin_refresh: Option<mpsc::Receiver<Vec<String>>>,
    pending_skins: Option<Vec<String>>,
    devices: Vec<osu_audio::OutputDevice>,
    device_refresh: Option<mpsc::Receiver<Vec<osu_audio::OutputDevice>>>,
    pending_devices: Option<Vec<osu_audio::OutputDevice>>,
    bank: crate::lazer_select::SampleBank,
}

/// Drops the closed panel for a play (about 7 MB). The next open builds it again ([`ensure`]), not the attach after the play.
pub fn rest() {
    crate::hub::with(|h| {
        let Some(l) = h.lazer_options.take_if(|l| l.idle()) else { return };
        if l.changed_since_release {
            settings::save_now();
        }
        h.kept_options = Some(Kept {
            search: l.panel.search_text(),
            scroll: l.panel.scroll_position(),
            skins: l.skins,
            skin_refresh: l.skin_refresh,
            pending_skins: l.pending_skins,
            devices: l.devices,
            device_refresh: l.device_refresh,
            pending_devices: l.pending_devices,
            bank: l.bank,
        });
    });
}

/// Finishes warming Settings at attach, before the first frame: the build itself (tens of ms) must not land
/// on a presented frame. Called again at every attach; built once. When the warmed assets are not ready yet
/// it does nothing and the first open builds instead ([`ensure`]).
pub fn prepare_panel(window: (u32, u32)) {
    if let Some(Ok(assets)) = SETTINGS_ASSETS.get()
        && !crate::hub::with(|h| h.lazer_options.is_some() || h.kept_options.is_some())
    {
        let _ = build_panel([window.0 as f32, window.1 as f32], assets);
    }
}

/// [`prepare_panel`] on the start-up's window thread while it waits for the library anyway: builds the panel once its assets are in,
/// and gives up when `library_ready` says so first (the attach builds it then). The size is the default window's, like the main
/// menu's: opening the panel sets the real one.
pub fn prepare_panel_until(library_ready: impl Fn() -> bool) {
    if crate::settings::presentation() != crate::settings::Presentation::Lazer {
        return;
    }
    while !assets_ready() {
        if library_ready() || SETTINGS_ASSETS.get().is_some() {
            return;
        }
        std::thread::sleep(std::time::Duration::from_millis(1));
    }
    prepare_panel((1280, 720));
    crate::say!("startup: settings panel built at {:.0} ms", crate::hub::since_start_ms());
}

/// Whether the warmed assets are in.
pub(crate) fn assets_ready() -> bool {
    matches!(SETTINGS_ASSETS.get(), Some(Ok(_)))
}

/// Draws the overlay on top of `scene` (a frame costs nothing while it is closed and gone).
pub fn paint(scene: &mut Scene, window: (u32, u32)) {
    crate::hub::with(|h| {
        if let Some(l) = h.lazer_options.as_mut().filter(|l| l.visible()) {
            // `frame` runs inside this borrow: hand it the hub state it needs as fields.
            l.hold_physical_down = h.mouse_left_down;
            l.hold_focused = h.window_focused;
            l.hold_listing_open = h.lazer_listing.as_ref().is_some_and(crate::lazer_listing::LazerListing::is_open);
            l.resize(window.0 as f32, window.1 as f32);
            l.frame();
            l.draw(scene);
        }
    });
}

/// The window's events while the overlay is open: it takes every pointer and key event (Ctrl+O and the other global keys excepted).
/// Returns true when the event is used up.
pub fn route(event: &WindowEvent, mods: ModifiersState) -> bool {
    if !is_open() {
        return false;
    }
    crate::hub::with(|h| {
        let pointer = h.pointer;
        let Some(l) = h.lazer_options.as_mut() else { return false };
        match event {
            WindowEvent::CursorMoved { position, .. } => {
                let p = [position.x as f32, position.y as f32];
                h.pointer = p;
                l.mouse_move(p);
                true
            }
            WindowEvent::Focused(false) => {
                // alt-tab (or a click into another window) while a dialog hold runs: the release may
                // happen outside this window and never arrive, so abort now (the frame check would too)
                l.abort_danger_holds();
                false
            }
            WindowEvent::CursorLeft { .. } => {
                l.mouse_leave();
                // not used up: the screen under the overlay hears the cursor leave too (framework `HandleHoverEvents`
                // follows `CursorInWindow` for every input manager), so its hover does not come back stale on close
                false
            }
            WindowEvent::MouseInput { state, button, .. } => {
                if let Some(b) = crate::input_modes::ui_button(*button) {
                    l.mouse_button(b, *state == ElementState::Pressed, pointer);
                }
                true
            }
            WindowEvent::MouseWheel { delta, .. } => {
                let (delta, precise) = crate::scroll_input::from_winit(delta);
                l.scroll_delta(delta, precise);
                true
            }
            WindowEvent::Ime(ime) => {
                l.ime(&crate::game::ime_event_of(ime));
                true
            }
            WindowEvent::KeyboardInput { event: ke, .. } => {
                let PhysicalKey::Code(code) = ke.physical_key else { return true };
                // the global keys the window owner handles first
                if (code == KeyCode::KeyO && mods.control_key()) || (code == KeyCode::F11 && mods.control_key()) {
                    return false;
                }
                if ke.state == ElementState::Pressed {
                    l.key_down(code, ke.text.as_ref().map(|t| t.as_str()), mods.control_key(), chord_of(code, mods));
                }
                true
            }
            _ => false,
        }
    })
}


#[cfg(test)]
mod tests {
    use super::*;

    fn model_for(s: &Settings) -> (Rc<SettingsModel>, Vec<String>, Vec<FrameLimit>) {
        let skins = vec!["argon".to_string(), "Classic".to_string()];
        let frames = s.frame_limit.choices_with_current();
        (build_model(s, &skins, &frames), skins, frames)
    }

    /// What the overlay's controls write goes to the `Settings` struct, value for value.
    #[test]
    fn a_change_made_in_the_overlay_reaches_the_settings() {
        let mut s = Settings::default();
        let (m, skins, frames) = model_for(&s);
        m.music.set(0.4);
        m.offset.set(-12.0);
        m.dim.set(0.25);
        m.hit_lighting.set(true);
        m.window_mode.set(1);
        m.frame_limit.set(4);
        m.skin.set(1);
        m.controls.set(1);
        m.push_key_change(true, KeyChoice { scan: 0x2f, label: "V".into() });
        let changes = m.take_changes();
        assert_eq!(changes.len(), 9);
        for c in &changes {
            assert!(apply_change(&mut s, c, &skins, &frames), "{c:?}");
        }
        assert_eq!(s.music, 0.4);
        assert_eq!(s.offset_ms, -12.0);
        assert_eq!(s.dim, 0.25);
        assert!(s.hit_lighting);
        assert_eq!(s.display, DisplayMode::Borderless);
        assert_eq!(s.frame_limit, FrameLimit::VSync);
        assert_eq!(s.skin.as_deref(), Some("Classic"));
        assert_eq!(s.controls, Controls::Stable);
        assert_eq!((s.key_left.scan, s.key_left.label.as_str()), (0x2f, "V"));
        // nothing else moved
        let d = Settings::default();
        assert_eq!((s.master, s.hitsound, s.key_right.clone(), s.presentation), (d.master, d.hitsound, d.key_right, d.presentation));
    }

    /// The osu! ruleset rows, the combo colour slider and the visual impairment row are real settings: they reach `Settings`, are enabled in the
    /// overlay (osu-rs has the feature behind them) and survive the settings file.
    #[test]
    fn gameplay_rows_write_settings_and_are_enabled() {
        let mut s = Settings::default();
        let (m, skins, frames) = model_for(&s);
        for key in ["snaking_in", "snaking_out", "hit_animations", "cursor_trail", "first_object_vis"] {
            assert!(!m.flag(key).disabled.get(), "{key} is enabled");
            m.flag(key).set(false);
        }
        assert!(!m.num("combo_norm").disabled.get());
        m.num("combo_norm").set(0.65);
        let changes = m.take_changes();
        assert_eq!(changes.len(), 6);
        for c in &changes {
            assert!(apply_change(&mut s, c, &skins, &frames), "{c:?}");
        }
        assert_eq!((s.snaking_in, s.snaking_out, s.hit_animations, s.cursor_trail, s.first_object_vis), (false, false, false, false, false));
        assert!((s.combo_norm - 0.65).abs() < 1e-6);
        let back = Settings::from_json(&s.to_json(), &Settings::default());
        assert_eq!((back.snaking_in, back.snaking_out, back.hit_animations, back.cursor_trail, back.first_object_vis), (false, false, false, false, false));
        assert!((back.combo_norm - 0.65).abs() < 1e-6);
    }

    #[test]
    fn fps_display_migrates_the_counter_and_keeps_diagnostics_exclusive() {
        for style in ["Beside", "FpsBox"] {
            for on in [false, true] {
                let old = serde_json::json!({"show_fps": on, "stats_overlay_style": style});
                let s = Settings::from_json(&old, &Settings::default());
                assert_eq!(s.fps_display(), usize::from(on));
            }
        }
        let mut s = Settings::default();
        let (m, skins, frames) = model_for(&s);
        let row = m.choice("fps_display");
        assert_eq!(row.get(), 0);
        let old = settings::current();
        for i in [1, 2, 0] {
            row.set(i);
            let changes = m.take_changes();
            assert_eq!(changes, vec![SettingChange::Choice("fps_display", i)]);
            assert!(apply_change(&mut s, &changes[0], &skins, &frames));
            s = Settings::from_json(&s.to_json(), &Settings::default());
            assert_eq!(s.fps_display(), i);
            assert_eq!(model_for(&s).0.choice("fps_display").get(), i);
            settings::update_live(|live| live.set_fps_display(i));
            assert_eq!(settings::show_fps_display(), i == 1);
            assert_eq!(crate::overlay::StatsOverlay::default().visible(), i == 2);
        }
        settings::update_live(|live| *live = old);
    }

    /// The replay hit-error readout row (osu-rs extra): on by default, enabled, writes its
    /// setting, survives the settings file, and a saved off shows in a fresh model.
    #[test]
    fn replay_hit_error_readout_row_writes_its_setting() {
        let mut s = Settings::default();
        assert!(s.replay_hit_error_readout, "on by default");
        let (m, skins, frames) = model_for(&s);
        let row = m.flag("replay_hit_error_readout");
        assert!(!row.disabled.get(), "osu-rs has the readout");
        assert!(row.get() && row.is_default(), "the model opens on");
        row.set(false);
        assert_eq!(m.take_changes(), vec![SettingChange::Flag("replay_hit_error_readout", false)]);
        assert!(apply_change(&mut s, &SettingChange::Flag("replay_hit_error_readout", false), &skins, &frames));
        assert!(!s.replay_hit_error_readout);
        assert!(!Settings::from_json(&s.to_json(), &Settings::default()).replay_hit_error_readout, "saved off");
        let (m2, ..) = model_for(&s);
        assert!(!m2.flag("replay_hit_error_readout").get(), "a saved off shows off");
    }

    /// The overlay opens on the settings in force.
    #[test]
    fn the_model_shows_the_settings_and_makes_no_change_doing_so() {
        let s = Settings {
            master: 0.3,
            key_right: KeyBinding { scan: 0x2e, label: "C".into() },
            frame_limit: FrameLimit::Fps(144),
            skin: Some("classic".into()),
            ..Settings::default()
        };
        let (m, _, frames) = model_for(&s);
        // the volume bindable carries lazer's config precision (0.01), so the panel holds 0.3 exactly, not the f32 widening
        assert!((m.master.get() - 0.3).abs() < 1e-9);
        assert_eq!(m.key_right.borrow().label, "C");
        assert_eq!(frames.last(), Some(&FrameLimit::Fps(144)));
        assert_eq!(m.frame_limit.text(), "144 fps");
        assert_eq!(m.frame_limit.items().last().unwrap(), "Custom FPS...");
        assert_eq!(m.skin.get(), 1, "the skin is found by name, any case");
        assert!(m.take_changes().is_empty());
    }

    #[test]
    fn both_buttons_cannot_share_a_key() {
        let mut s = Settings::default();
        let right = s.key_right.clone();
        assert!(!apply_change(&mut s, &SettingChange::KeyLeft(choice_of(&right)), &[], &[]));
        assert_eq!(s.key_left, Settings::default().key_left);
    }

    /// The revert buttons put back the app's own defaults, not lazer's (the app's background dim is 1.0).
    #[test]
    fn defaults_are_the_apps() {
        let (m, ..) = model_for(&Settings::default());
        assert!(m.dim.is_default());
        assert_eq!(m.dim.get(), Settings::default().dim as f64);
        m.dim.set(0.5);
        assert!(!m.dim.is_default());
        m.dim.set_default();
        assert_eq!(m.take_changes().last(), Some(&SettingChange::BackgroundDim(Settings::default().dim as f64)));
    }

    /// Each control of the User Interface, Gameplay, Audio and Input sections that osu-rs has a feature for writes its own field.
    #[test]
    fn the_new_controls_write_their_settings() {
        let mut s = Settings::default();
        let (m, skins, frames) = model_for(&s);
        m.num("menu_cursor_size").set(1.5);
        m.num("hold_delay").set(450.0);
        m.num("positional").set(0.7);
        m.flag("menu_voice").set(false);
        m.flag("song_select_blur").set(false);
        // these start at what the user's lazer `game.ini` holds: flip whatever it is
        let (combo, hits, auto) = (m.flag("always_first_combo_break"), m.flag("beatmap_hitsounds"), m.flag("auto_offset"));
        let (combo_was, hits_was, auto_was) = (combo.get(), hits.get(), auto.get());
        combo.set(!combo_was);
        hits.set(!hits_was);
        auto.set(!auto_was);
        m.choice("random_algorithm").set(1);
        m.choice("score_display").set(1);
        for c in m.take_changes() {
            assert!(apply_change(&mut s, &c, &skins, &frames), "{c:?}");
        }
        assert_eq!((s.menu_cursor_size, s.hold_delay, s.positional), (1.5, 450.0, Some(0.7)));
        assert!(!s.menu_voice && !s.song_select_blur && s.true_random && s.classic_score);
        assert_eq!((s.first_combo_break, s.beatmap_hitsounds, s.auto_adjust_beatmap_offset), (Some(!combo_was), Some(!hits_was), Some(!auto_was)));
        // the model shows them again after a reload
        let (m2, ..) = model_for(&s);
        assert_eq!((m2.num("menu_cursor_size").get(), m2.num("hold_delay").get(), m2.num("positional").get()), (1.5, 450.0, 0.7f32 as f64));
        assert!(!m2.flag("menu_voice").get() && !m2.flag("song_select_blur").get());
        assert_eq!((m2.flag("always_first_combo_break").get(), m2.flag("beatmap_hitsounds").get(), m2.flag("auto_offset").get()), (!combo_was, !hits_was, !auto_was));
        assert_eq!(m2.choice("random_algorithm").get(), 1);
        assert_eq!(m2.choice("score_display").get(), 1);
        assert!(m2.take_changes().is_empty());
    }

    /// The key overlay (lazer: `OsuSetting.KeyOverlay`, default off there) is on by default here, is wired, and settings saved without it get the
    /// new default.
    #[test]
    fn the_key_overlay_is_on_by_default_and_wired() {
        let s = Settings::default();
        assert!(s.key_overlay);
        let (m, skins, frames) = model_for(&s);
        let f = m.flag("key_overlay");
        assert!(f.get() && !f.disabled.get());
        assert!(f.set(false));
        let mut s2 = s.clone();
        for c in m.take_changes() {
            assert!(apply_change(&mut s2, &c, &skins, &frames));
        }
        assert!(!s2.key_overlay);
        let back = Settings::from_json(&s2.to_json(), &Settings::default());
        assert!(!back.key_overlay, "the choice is saved");
        let old = Settings::from_json(&serde_json::json!({"volume_master": 0.5}), &Settings::default());
        assert!(old.key_overlay, "saved settings without the key take the new default");
        assert!(!model_for(&back).0.flag("key_overlay").get());
    }

    /// `OsuSetting.ReplaySettingsOverlay` (default on): its panel row is live, the choice is saved under its own key, and the replay's overlay
    /// follows it (the overlay's fade is compared against lazer in osu-lazer's `replay_overlay.rs`).
    #[test]
    fn the_replay_settings_overlay_setting_is_wired() {
        let s = Settings::default();
        assert!(s.replay_overlay);
        let (m, skins, frames) = model_for(&s);
        let f = m.flag("replay_overlay");
        assert!(f.get() && !f.disabled.get());
        assert!(f.set(false));
        let mut s2 = s.clone();
        for c in m.take_changes() {
            assert!(apply_change(&mut s2, &c, &skins, &frames));
        }
        assert!(!s2.replay_overlay);
        let json = s2.to_json();
        assert_eq!(json["replay_settings_overlay"], false);
        let back = Settings::from_json(&json, &Settings::default());
        assert!(!back.replay_overlay, "the choice is saved");
        assert!(!model_for(&back).0.flag("replay_overlay").get());
        let old = Settings::from_json(&serde_json::json!({"volume_master": 0.5}), &Settings::default());
        assert!(old.replay_overlay, "saved settings without the key take lazer's default");
    }

    /// A control of a feature osu-rs lacks shows disabled and cannot change anything.
    #[test]
    fn controls_without_a_feature_are_disabled() {
        let (m, ..) = model_for(&Settings::default());
        assert!(!m.flag("menu_tips").disabled.get(), "Menu tips is wired now (MenuTipDisplay)");
        assert!(!m.num("ui_scale").disabled.get() && m.num("ui_scale").set(1.2));
        assert!(!m.choice("hud_mode").disabled.get(), "the HUD visibility mode is wired now");
        // the gameplay settings that are wired now: they are enabled and apply_change stores them
        for key in ["cursor_rotation", "fade_playfield", "require_hold", "beatmap_colours", "mouse_disable_wheel", "leaderboard"] {
            assert!(!m.flag(key).disabled.get(), "{key}");
        }
        assert!(!m.choice("playfield_border").disabled.get());
        let mut s = Settings::default();
        for (key, v) in [("cursor_rotation", false), ("fade_playfield", false), ("require_hold", true), ("beatmap_colours", false), ("menu_tips", false)] {
            assert!(apply_change(&mut s, &SettingChange::Flag(key, v), &[], &[]));
        }
        assert!(apply_change(&mut s, &SettingChange::Choice("playfield_border", 2), &[], &[]));
        assert_eq!((s.cursor_rotation, s.fade_playfield, s.require_hold, s.beatmap_colours, s.playfield_border, s.menu_tips), (false, false, true, false, 2, false));
        assert_eq!(m.take_changes().len(), 1, "only the UI scale (now wired) reported a change");
        // the ones that are wired are enabled
        assert!(!m.flag("menu_voice").disabled.get() && !m.num("hold_delay").disabled.get() && !m.choice("random_algorithm").disabled.get());
        assert!(!m.choice("score_display").disabled.get());
    }

    /// The screenshot format and the two background choices are wired to the settings (lazer: `ScreenshotFormat`, `MenuBackgroundSource`,
    /// `SeasonalBackgroundMode`), plus the menu cursor in screenshots.
    #[test]
    fn screenshot_and_background_choices_are_wired() {
        let (m, skins, frames) = model_for(&Settings::default());
        for key in ["screenshot_format", "background_source", "seasonal"] {
            assert!(!m.choice(key).disabled.get(), "{key}");
        }
        assert!(!m.choice("intro_sequence").disabled.get() && !m.flag("menu_music").disabled.get() && !m.flag("screenshot_cursor").disabled.get());
        assert!(m.flag("screenshot_cursor").set(true));
        assert!(m.choice("screenshot_format").set(1) && m.choice("background_source").set(2) && m.choice("seasonal").set(0));
        let mut s = Settings::default();
        for c in m.take_changes() {
            assert!(apply_change(&mut s, &c, &skins, &frames));
        }
        assert!(s.screenshot_cursor && s.screenshot_png && s.background_source == 2 && s.seasonal == 0);
    }


    /// The overlay's pop in and pop out sounds are handed to the host, panned left as lazer's `SettingsPanel` does (skipped without `.assets/lazer`).
    #[test]
    fn opening_and_closing_make_their_sounds() {
        let Some(assets) = crate::skin::asset_dir() else { return };
        let Ok(fonts) = crate::lazer_select::read_fonts(&assets) else { return };
        let mut l = LazerSettings::new(fonts, &assets, [1920.0, 1080.0]);
        l.tree.update();
        l.started -= std::time::Duration::from_secs(10);
        assert!(l.take_samples().is_empty(), "building plays nothing");
        l.open();
        let opened_at = l.tree.clock_time(ClockId(0));
        assert!(opened_at >= 10_000.0);
        assert!(l.tree.latest_transform_end_time(l.panel.root) > opened_at);
        let opened = l.take_samples();
        assert_eq!(opened.iter().map(|s| (s.name.as_str(), s.balance)).collect::<Vec<_>>(), vec![("UI/settings-pop-in", -0.6)]);
        l.close();
        let closed = l.take_samples();
        assert_eq!(closed.iter().map(|s| (s.name.as_str(), s.balance)).collect::<Vec<_>>(), vec![("UI/overlay-pop-out", -0.6)]);
        assert!(l.take_samples().is_empty());
    }

    /// A slider at its default shows no revert button: the `float` settings compare as floats.
    /// Exclusive audio mode is osu-rs's own extra (lazer's panel has no such row: its WASAPI switch is the
    /// legacy-audio box, proven in `settings_oracle_b.rs`): off by default, the overlay's box writes the
    /// setting, and the setting turns the play's exclusive output on.
    #[test]
    fn exclusive_audio_mode_is_off_and_writes_through() {
        let mut s = Settings::default();
        assert!(!s.exclusive_audio, "off by default");
        let (m, skins, frames) = model_for(&s);
        assert!(!m.exclusive_audio.get() && !m.exclusive_audio.default_value(), "the box starts off, at its default");
        apply_change(&mut s, &SettingChange::ExclusiveAudio(true), &skins, &frames);
        assert!(s.exclusive_audio, "the box writes the setting");
        let mut args = crate::args::parse(std::iter::empty::<String>()).unwrap();
        s.apply_to_args(&mut args);
        assert!(args.exclusive_in_play, "the play then switches to exclusive output");
        // and the model shows a saved on again, without reporting a change
        let (m2, _, _) = model_for(&s);
        assert!(m2.exclusive_audio.get());
        assert!(m2.take_changes().is_empty());
    }

    #[test]
    fn a_float_slider_at_its_default_is_default() {
        let s = Settings { positional: Some(0.2), menu_cursor_size: 1.0, hold_delay: 200.0, ..Settings::default() };
        let (m, ..) = model_for(&s);
        assert!(m.num("positional").is_default());
        assert!(m.num("menu_cursor_size").is_default());
        assert!(m.num("hold_delay").is_default());
    }

    /// The song-select blur keeps osu-rs's own default (on), lazer's is off.
    #[test]
    fn the_blur_default_is_the_apps() {
        let (m, ..) = model_for(&Settings::default());
        assert!(!m.flag("song_select_blur").get() && m.flag("song_select_blur").is_default());
    }

    fn all_nodes(l: &LazerSettings) -> Vec<NodeId> {
        let mut out = Vec::new();
        let mut stack = vec![l.tree.root()];
        while let Some(n) = stack.pop() {
            out.push(n);
            stack.extend(l.tree.node(n).children.iter().copied());
        }
        out
    }

    fn present_with_name(l: &LazerSettings, name: &str) -> Vec<(NodeId, Vec2)> {
        let win = l.size;
        all_nodes(l)
            .into_iter()
            .filter(|n| l.tree.node(*n).type_name == Some(name) || l.tree.node(*n).name == name)
            .filter_map(|n| {
                let mut p = Some(n);
                while let Some(c) = p {
                    if !l.tree.node(c).is_present() {
                        return None;
                    }
                    p = l.tree.node(c).parent;
                }
                let r = l.tree.screen_space_draw_quad(n).aabb_float();
                let c = v2(r.x + r.w / 2.0, r.y + r.h / 2.0);
                (r.w > 1.0 && r.h > 1.0 && c.x > 0.0 && c.y > 0.0 && c.x < win.x && c.y < win.y).then_some((n, c))
            })
            .collect()
    }

    fn frames(l: &mut LazerSettings, n: usize) {
        for _ in 0..n {
            l.manual_ms = Some(l.now() + 17.0);
            l.frame();
        }
    }

    fn has_label(tree: &Tree, id: NodeId, label: &str) -> bool {
        let node = tree.node(id);
        node.text.as_ref().is_some_and(|t| t.text == label)
            || node.children.iter().any(|child| has_label(tree, *child, label))
    }
    fn position(l: &LazerSettings, name: &str, label: &str) -> Option<Vec2> {
        present_with_name(l, name).into_iter().find(|(id, _)| has_label(&l.tree, *id, label)).map(|(_, p)| p)
    }
    fn click(l: &mut LazerSettings, p: Vec2) {
        l.mouse_move([p.x, p.y]);
        l.frame();
        l.mouse_button(MouseButton::Left, true, [p.x, p.y]);
        l.frame();
        l.mouse_button(MouseButton::Left, false, [p.x, p.y]);
        l.frame();
    }

    #[test]
    fn custom_fps_edits_the_dropdown_and_only_enter_changes_the_cap() {
        let assets = crate::skin::asset_dir().expect("assets");
        let fonts = crate::lazer_select::read_fonts(&assets).unwrap();
        let mut l = LazerSettings::new(fonts, &assets, [1920.0, 1080.0]);
        let original = settings::frame_limit();
        l.open();
        frames(&mut l, 60);
        l.mouse_move([300.0, 500.0]);
        frames(&mut l, 2);
        for _ in 0..24 {
            if position(&l, "FormDropdownHeader", &original.label()).is_some_and(|p| p.y < 550.0) {
                break;
            }
            l.scroll(-3.0);
            frames(&mut l, 40);
        }
        for code in [KeyCode::Escape, KeyCode::Enter] {
            frames(&mut l, 30);
            let header = position(&l, "FormDropdownHeader", &original.label()).expect("frame limiter");
            click(&mut l, header);
            frames(&mut l, 30);
            assert!(l.panel.model.frame_limit.is_menu_open(), "{code:?} at {header:?}");
            let custom = position(&l, "DropdownMenuItem", "Custom FPS...").expect("custom option");
            click(&mut l, custom);
            for (key, digit) in [(KeyCode::Digit1, "1"), (KeyCode::Digit6, "6"), (KeyCode::Digit5, "5"), (KeyCode::Digit0, "0")] {
                l.key_down(key, Some(digit), false, false);
            }
            frames(&mut l, 1);
            assert!(l.panel.model.frame_limit.text().contains("1650"));
            assert_eq!(settings::frame_limit(), original);
            l.key_down(code, None, false, false);
            frames(&mut l, 1);
            let expected = if code == KeyCode::Enter { FrameLimit::Fps(1650) } else { original };
            assert_eq!(settings::frame_limit(), expected);
            assert_eq!(l.panel.model.frame_limit.text(), expected.label());
        }
        settings::update_live(|s| s.frame_limit = original);
    }

    #[test]
    fn late_skin_names_keep_open_rows_and_rebuild_labels_and_clicks_on_reopen() {
        let assets = crate::skin::asset_dir().expect("assets");
        let mut l = LazerSettings::build(
            crate::lazer_select::read_fonts(&assets).unwrap(),
            &assets,
            [1920.0, 1080.0],
            vec!["argon".into(), "Zulu".into()],
            SettingsGlyphs::load(&assets),
        );
        settings::update_live(|s| s.skin = None);

        let show_dropdown = |l: &mut LazerSettings| {
            l.open();
            frames(l, 32);
            l.panel.scroll_to_section_now(&mut l.tree, 1);
            l.frame();
            let header = position(l, "FormDropdownHeader", &l.panel.model.skin.text()).expect("skin header");
            click(l, header);
        };

        let (send, recv) = mpsc::channel();
        l.skin_refresh = Some(recv);
        show_dropdown(&mut l);
        assert!(l.panel.model.skin.is_menu_open());
        send.send(vec!["argon".into(), "Alpha".into(), "Zulu".into()]).unwrap();
        l.frame();
        assert_eq!(l.panel.model.skin.items(), ["argon", "Zulu"]);
        assert!(position(&l, "DropdownMenuItem", "Alpha").is_none());
        let zulu = position(&l, "DropdownMenuItem", "Zulu").expect("original Zulu row");
        click(&mut l, zulu);
        assert_eq!(settings::current().skin.as_deref(), Some("Zulu"));

        assert!(l.is_open());
        let header = position(&l, "FormDropdownHeader", &l.panel.model.skin.text()).unwrap();
        click(&mut l, header);
        assert_eq!(l.panel.model.skin.items(), ["argon", "Alpha", "Zulu"]);
        assert_eq!(l.panel.model.skin.text(), "Zulu");
        let alpha = position(&l, "DropdownMenuItem", "Alpha").expect("new Alpha row");
        let zulu = position(&l, "DropdownMenuItem", "Zulu").expect("rebuilt Zulu row");
        assert!(alpha.y < zulu.y);
        click(&mut l, alpha);
        assert_eq!(settings::current().skin.as_deref(), Some("Alpha"));
        l.refresh_skins(vec!["argon".into(), "Alpha".into(), "Zulu".into(), "Imported".into()]);
        let header = position(&l, "FormDropdownHeader", &l.panel.model.skin.text()).unwrap();
        click(&mut l, header);
        assert!(position(&l, "DropdownMenuItem", "Imported").is_some());
        let zulu = position(&l, "DropdownMenuItem", "Zulu").unwrap();
        click(&mut l, zulu);
        assert_eq!(settings::current().skin.as_deref(), Some("Zulu"));
    }

    /// Startup builds no hidden skin rows: full names wait in `pending_skins` (imported or drained from the warm
    /// refresh while closed) and materialize at `prepare_open`, with the saved skin's label intact.
    #[test]
    fn hidden_skin_rows_are_not_built_until_settings_open() {
        fn non_audio_dropdown_rows(l: &LazerSettings) -> usize {
            all_nodes(l)
                .iter()
                .filter(|n| {
                    let node = l.tree.node(**n);
                    node.type_name == Some("DropdownMenuItem") || node.name == "DropdownMenuItem"
                })
                .count() - l.output_device_items().len()
        }
        let assets = crate::skin::asset_dir().expect("assets");
        settings::update_live(|s| {
            s.skin = None;
            s.output_device = None;
        });
        let mut l = LazerSettings::build(
            crate::lazer_select::read_fonts(&assets).unwrap(),
            &assets,
            [1920.0, 1080.0],
            vec!["argon".into(), "Zulu".into()],
            SettingsGlyphs::load(&assets),
        );
        let initial_rows = non_audio_dropdown_rows(&l);
        let names: Vec<String> = std::iter::once("argon".to_string())
            .chain((0..59).map(|i| format!("skin-{i:02}")))
            .collect();
        // The startup path: names arrived (imported at build, or the warm refresh finished) and a tree update ran.
        l.refresh_skins(names.clone());
        l.tree.update();
        assert_eq!(non_audio_dropdown_rows(&l), initial_rows, "hidden skin rows were built at startup");
        assert_eq!(l.panel.model.skin.items(), ["argon", "Zulu"]);
        // A frame's pending-skin drain while closed retains the names but still builds nothing.
        l.apply_pending_skins();
        assert_eq!(non_audio_dropdown_rows(&l), initial_rows);
        assert_eq!(l.panel.model.skin.items(), ["argon", "Zulu"]);
        assert!(l.pending_skins.is_some());

        settings::update_live(|s| s.skin = Some("Skin-42".into()));
        // Opening also drains audio devices. Simulate two arriving on the first open and
        // disappearing on the second so the test never depends on host enumeration timing.
        l.refresh_output_devices(vec![
            osu_audio::OutputDevice { id: "a".into(), name: "Speaker A".into() },
            osu_audio::OutputDevice { id: "b".into(), name: "Speaker B".into() },
        ]);
        l.open();
        assert_eq!(l.output_device_items(), ["Default", "Speaker A", "Speaker B"]);
        assert_eq!(l.panel.model.skin.items(), names);
        assert_eq!(l.panel.model.skin.text(), "skin-42");
        assert_eq!(non_audio_dropdown_rows(&l), initial_rows - 2 + names.len());

        // The warm-refresh path while closed behaves the same: drained to pending, built only on the next open.
        l.close();
        let (send, recv) = mpsc::channel();
        l.skin_refresh = Some(recv);
        send.send(vec!["argon".into(), "Alpha".into(), "Zulu".into()]).unwrap();
        let open_rows = non_audio_dropdown_rows(&l);
        l.apply_pending_skins();
        assert_eq!(non_audio_dropdown_rows(&l), open_rows);
        assert_eq!(l.panel.model.skin.items(), names);
        settings::update_live(|s| s.skin = None);
        l.refresh_output_devices(Vec::new());
        l.open();
        assert_eq!(l.output_device_items(), ["Default"]);
        assert_eq!(l.panel.model.skin.items(), ["argon", "Alpha", "Zulu"]);
        assert_eq!(l.panel.model.skin.text(), "argon");
        assert_eq!(non_audio_dropdown_rows(&l), open_rows - names.len() + 3);
    }

    /// The window route (`route`) and `paint` call into the panel inside a hub borrow: a left click
    /// inside the panel and the frame after it must not borrow the hub a second time (it panicked
    /// the game: "RefCell already borrowed" at the first click on any settings control).
    #[test]
    fn a_click_inside_the_panel_under_a_hub_borrow_does_not_panic() {
        let assets = crate::skin::asset_dir().expect("assets");
        let fonts = crate::lazer_select::read_fonts(&assets).expect("fonts");
        let mut l = LazerSettings::new(fonts, &assets, [1920.0, 1080.0]);
        l.open();
        frames(&mut l, 3);
        crate::hub::with(|h| {
            h.mouse_left_down = true;
            l.hold_physical_down = h.mouse_left_down;
            l.hold_focused = h.window_focused;
            l.hold_listing_open = h.lazer_listing.as_ref().is_some_and(crate::lazer_listing::LazerListing::is_open);
            l.mouse_move([300.0, 540.0]);
            l.mouse_button(MouseButton::Left, true, [300.0, 540.0]);
            l.frame();
            h.mouse_left_down = false;
            l.hold_physical_down = h.mouse_left_down;
            l.mouse_button(MouseButton::Left, false, [300.0, 540.0]);
            l.frame();
        });
    }

    /// Real pointer path: move onto a dropdown header, click to open, glide to a menu row, click: the choice changes and is applied.
    #[test]
    fn clicking_a_dropdown_row_chooses_it() {
        let assets = crate::skin::asset_dir().expect("assets");
        let count = {
            let fonts = crate::lazer_select::read_fonts(&assets).expect("fonts");
            let mut l = LazerSettings::new(fonts, &assets, [1920.0, 1080.0]);
            l.open();
            frames(&mut l, 60);
            l.mouse_move([300.0, 500.0]);
            frames(&mut l, 2);
            l.scroll(-6.0);
            frames(&mut l, 60);
            present_with_name(&l, "FormDropdownHeader").len()
        };
        assert!(count > 0, "no dropdown on screen");
        let mut chosen = 0;
        for which in 0..count {
            // one dropdown per overlay: a fresh overlay each time, so one test cannot disturb the next
            let fonts = crate::lazer_select::read_fonts(&assets).expect("fonts");
            let mut l = LazerSettings::new(fonts, &assets, [1920.0, 1080.0]);
            l.open();
            frames(&mut l, 60);
            l.mouse_move([300.0, 500.0]);
            frames(&mut l, 2);
            l.scroll(-6.0);
            frames(&mut l, 60);
            let (_, hc) = present_with_name(&l, "FormDropdownHeader")[which];
            l.mouse_move([hc.x, hc.y]);
            frames(&mut l, 3);
            l.mouse_button(MouseButton::Left, true, [hc.x, hc.y]);
            frames(&mut l, 1);
            l.mouse_button(MouseButton::Left, false, [hc.x, hc.y]);
            frames(&mut l, 3);
            let rows = present_with_name(&l, "DropdownMenuItem");
            eprintln!("dropdown {which} at {hc:?}: {} rows present after the open click", rows.len());
            if rows.is_empty() {
                let (h, _) = present_with_name(&l, "FormDropdownHeader")[which];
                let root = l.tree.node(l.tree.node(h).parent.unwrap()).parent.unwrap();
                eprintln!("  no menu: root {} children {}", l.tree.node(root).name, l.tree.node(root).children.len());
                continue;
            }
            let rc = rows.iter().map(|r| r.1).filter(|c| c.y > hc.y).max_by(|a, b| a.y.total_cmp(&b.y)).expect("row below");
            let before = settings::generation();
            // glide in steps, a frame between each, as a mouse does
            let steps = 10;
            for k in 1..=steps {
                let f = k as f32 / steps as f32;
                l.mouse_move([hc.x + (rc.x - hc.x) * f, hc.y + (rc.y - hc.y) * f]);
                frames(&mut l, 1);
            }
            let still = present_with_name(&l, "DropdownMenuItem").len();
            frames(&mut l, 3);
            l.mouse_button(MouseButton::Left, true, [rc.x, rc.y]);
            frames(&mut l, 1);
            l.mouse_button(MouseButton::Left, false, [rc.x, rc.y]);
            frames(&mut l, 3);
            let changed = settings::generation() != before;
            eprintln!("  glided to {rc:?}: menu rows still present {still}, changed: {changed}");
            chosen += usize::from(changed);
        }
        assert!(chosen >= 2, "dropdowns that took a click on their row: {chosen}");
    }

    /// The lazer panel takes the keys the Stable panel takes (any plain scan code, the ISO backslash and the semicolon too) and none it
    /// cannot read: the extended keys have scan codes past 0xFF.
    #[test]
    fn the_hit_keys_are_the_ones_the_stable_panel_takes() {
        for code in [KeyCode::KeyZ, KeyCode::Semicolon, KeyCode::IntlBackslash, KeyCode::Digit1, KeyCode::Space, KeyCode::Tab, KeyCode::F9, KeyCode::ShiftLeft, KeyCode::Numpad1, KeyCode::Comma] {
            let c = hit_key_of(code).unwrap_or_else(|| panic!("{code:?} is refused"));
            assert_eq!(Some(c.scan), settings::scan_of_key(code), "{code:?}");
            assert_eq!(c.label, crate::options::key_label(code));
        }
        assert_eq!(hit_key_of(KeyCode::IntlBackslash).map(|c| c.scan), Some(0x56));
        for code in [KeyCode::Insert, KeyCode::Delete, KeyCode::Home, KeyCode::End, KeyCode::PageUp, KeyCode::PageDown, KeyCode::NumpadEnter, KeyCode::ArrowUp, KeyCode::ControlRight, KeyCode::AltRight] {
            assert!(hit_key_of(code).is_none(), "{code:?} is accepted");
        }
    }

    #[test]
    fn a_chord_is_not_a_hit_key() {
        assert!(chord_of(KeyCode::KeyZ, ModifiersState::CONTROL));
        assert!(chord_of(KeyCode::KeyZ, ModifiersState::SHIFT | ModifiersState::ALT));
        assert!(!chord_of(KeyCode::KeyZ, ModifiersState::empty()));
        // a modifier key is its own modifier, not a chord
        assert!(!chord_of(KeyCode::ShiftLeft, ModifiersState::SHIFT));
        assert!(chord_of(KeyCode::ShiftLeft, ModifiersState::SHIFT | ModifiersState::CONTROL));
    }

    /// "Apply new" of the conflict question: the other hit key is cleared first, then this one takes the key. A cleared key is kept, shown
    /// and written to the settings, and no key matches it.
    #[test]
    fn a_cleared_hit_key_and_a_swap_reach_the_settings() {
        let mut s = Settings::default();
        let (z, x) = (s.key_left.clone(), s.key_right.clone());
        for c in [SettingChange::KeyRight(KeyChoice::none()), SettingChange::KeyLeft(choice_of(&x))] {
            assert!(apply_change(&mut s, &c, &[], &[]));
        }
        assert_eq!((s.key_left.scan, s.key_right.scan), (x.scan, KeyChoice::UNBOUND_SCAN));
        // both buttons cleared are not "the same key"
        assert!(apply_change(&mut s, &SettingChange::KeyLeft(KeyChoice::none()), &[], &[]));
        assert!(apply_change(&mut s, &SettingChange::KeyRight(choice_of(&z)), &[], &[]));
        let back = Settings::from_json(&s.to_json(), &Settings::default());
        assert_eq!((back.key_left.scan, back.key_right.scan), (KeyChoice::UNBOUND_SCAN, z.scan));
    }

    #[test]
    fn screen_scaling_and_the_hold_button_are_settings() {
        let frames = FrameLimit::VSync.choices_with_current();
        let m = build_model(&Settings::default(), &[], &frames);
        for key in ["scaling_pos_x", "scaling_pos_y", "scaling_size_x", "scaling_size_y", "scaling_dim"] {
            assert!(m.num(key).disabled.get(), "{key} waits for a mode other than Off");
        }
        assert!(!m.choice("screen_scaling").disabled.get() && !m.flag("show_hold_button").disabled.get());
        let mut s = Settings::default();
        for c in [
            SettingChange::Choice("screen_scaling", 3),
            SettingChange::Num("scaling_size_x", 0.5),
            SettingChange::Num("scaling_size_y", 0.1),
            SettingChange::Num("scaling_pos_x", 0.25),
            SettingChange::Num("scaling_dim", 0.2),
            SettingChange::Flag("show_hold_button", true),
        ] {
            assert!(apply_change(&mut s, &c, &[], &frames));
        }
        assert_eq!((s.scaling_mode, s.scaling_size, s.scaling_pos, s.scaling_dim, s.show_hold_button), (3, [0.5, 0.2], [0.25, 0.5], 0.5, true), "sliders keep lazer's ranges");
        // the file holds them under lazer's names and reads them back
        let back = Settings::from_json(&s.to_json(), &Settings::default());
        assert_eq!((back.scaling_mode, back.scaling_size, back.scaling_pos, back.scaling_dim, back.show_hold_button), (3, [0.5, 0.2], [0.25, 0.5], 0.5, true));
        let c = back.scaling_config();
        assert_eq!(c.mode, osu_lazer::screen_scaling::ScalingMode::Gameplay);
        // the rows follow the mode (lazer: updateScalingModeVisibility)
        sync_scaling_rows(&m, 1);
        assert!(!m.num("scaling_pos_x").disabled.get() && !m.num("scaling_dim").disabled.get());
        sync_scaling_rows(&m, 3);
        assert!(!m.num("scaling_pos_x").disabled.get() && m.num("scaling_dim").disabled.get());
    }

    #[test]
    fn output_device_dropdown_lists_default_first_and_keeps_same_name_endpoints_apart() {
        let real = vec![
            osu_audio::OutputDevice { id: "{0.0.0.00000000}.{1111}".into(), name: "Speakers".into() },
            osu_audio::OutputDevice { id: "{0.0.0.00000000}.{2222}".into(), name: "Speakers".into() },
        ];
        let items = output_device_items(&real, None);
        assert_eq!(items.len(), 3);
        assert_eq!(items[0].name, "Default");
        assert!(items[0].id.is_empty());
        assert_eq!(items[1].name, "Speakers");
        assert_eq!(items[2].name, "Speakers");
        assert_ne!(items[1].id, items[2].id);

        let frames = FrameLimit::VSync.choices_with_current();
        let mut s = Settings::default();
        assert!(apply_change_with_devices(&mut s, &SettingChange::OutputDevice(2), &[], &frames, &items));
        assert_eq!(s.output_device.as_deref(), Some("{0.0.0.00000000}.{2222}"));
        let loaded = Settings::from_json(&s.to_json(), &Settings::default());
        assert_eq!(named_devices(&[], loaded.output_device.as_deref(), loaded.output_device_name.as_deref())[1].name, "Speakers");
        let m = build_model_with_devices(&s, &[], &frames, &items);
        assert_eq!(m.output_device.get(), 2);
        assert!(apply_change_with_devices(&mut s, &SettingChange::OutputDevice(0), &[], &frames, &items));
        assert_eq!(s.output_device, None);
    }

    #[test]
    fn an_unplugged_saved_device_stays_listed_so_default_clears_it() {
        let real = vec![osu_audio::OutputDevice { id: "{0.0.0.00000000}.{1111}".into(), name: "Speakers".into() }];
        let saved = "{0.0.0.00000000}.{9999}";
        let items = output_device_items(&real, Some(saved));
        assert_eq!(items.len(), 3);
        assert_eq!(items[2].id, saved);
        // a saved device that is plugged in is not listed twice
        assert_eq!(output_device_items(&real, Some("{0.0.0.00000000}.{1111}")).len(), 2);

        let frames = FrameLimit::VSync.choices_with_current();
        let s = Settings { output_device: Some(saved.into()), ..Settings::default() };
        let m = build_model_with_devices(&s, &[], &frames, &items);
        assert_eq!(m.output_device.get(), 2, "the unplugged device shows as the pick, not as Default");
        let mut s = s;
        assert!(apply_change_with_devices(&mut s, &SettingChange::OutputDevice(0), &[], &frames, &items));
        assert_eq!(s.output_device, None);
    }

    #[test]
    fn fast_mode_check_box_defaults_off_and_applies() {
        let frames = FrameLimit::VSync.choices_with_current();
        let mut s = Settings::default();
        let m = build_model(&s, &[], &frames);
        assert!(!m.fast_mode.get() && m.fast_mode.is_default(), "off by default, as the setting is");
        assert!(apply_change(&mut s, &SettingChange::FastMode(true), &[], &frames));
        assert!(s.fast_mode);
        load_model(&m, &s, &[], &frames);
        assert!(m.fast_mode.get());
        assert!(apply_change(&mut s, &SettingChange::FastMode(false), &[], &frames));
        assert!(!s.fast_mode);
    }

    #[test]
    fn settings_file_from_main_loads_unchanged() {
        let from_main = serde_json::json!({
            "volume_master": 0.75,
            "exclusive_audio": true,
            "frame_limit": "VSync"
        });
        let loaded = Settings::from_json(&from_main, &Settings::default());
        assert_eq!(loaded.output_device, None);
        assert_eq!(loaded.master, 0.75);
        assert!(loaded.exclusive_audio);
        assert_eq!(loaded.frame_limit, FrameLimit::VSync);
    }

    /// Bug f: the sensitivity row follows the high-precision mode in force during a play, not only the
    /// retained setting — with no raw thread (or the toggle just flipped mid-play) the row greys/frees
    /// by what actually shapes this play's cursor, both directions. In the menus the retained setting
    /// decides, as lazer's bindable does.
    #[test]
    fn sensitivity_row_follows_the_mode_in_force_during_a_play() {
        assert!(sensitivity_row_disabled(true, Some(false)), "retained on but no raw thread: greyed");
        assert!(!sensitivity_row_disabled(true, Some(true)), "in force: free");
        assert!(sensitivity_row_disabled(false, Some(false)), "off in force: greyed");
        assert!(sensitivity_row_disabled(false, None), "menus, retained off: greyed");
        assert!(!sensitivity_row_disabled(true, None), "menus, retained on: free");

        // The published mode drives the row a loaded model syncs from, at once.
        let s = Settings::default();
        let m = build_model(&s, &[], &[]);
        set_sensitivity_active(Some(false));
        sync_sensitivity_row(&m, &s);
        assert!(m.num("sensitivity").disabled.get(), "published inactive greys the row at once");
        set_sensitivity_active(Some(true));
        sync_sensitivity_row(&m, &s);
        assert!(!m.num("sensitivity").disabled.get(), "published active frees the row at once");
        set_sensitivity_active(None);
    }
}

#[cfg(test)]
#[path = "../tests/it/settings_rest_tests.rs"]
mod rest_tests;
