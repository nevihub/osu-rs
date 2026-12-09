//! The gameplay input modes lazer decides from the playing state: the Windows-key block, the cursor confinement and
//! the relative-mouse sensitivity. The pure decisions live here (unit-tested); the window owner (`game.rs`) applies
//! them every settle, and the play (`app.rs`) feeds raw movement through [`SensitivityCursor`].

use crate::settings::DisplayMode;

/// Whether the local player is in a play, in a break or paused, or not playing at all.
///
/// lazer: osu.Game/Screens/Play/LocalUserPlayingState.cs LocalUserPlayingState
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LocalUserPlayingState {
    /// Not in gameplay (menus, results, a replay, a passed or failed play).
    NotPlaying,
    /// In a break or paused.
    Break,
    /// Active gameplay.
    Playing,
}

/// The playing state from whether a play is being judged at all and whether it is in a break or paused.
///
/// lazer: osu.Game/Screens/Play/Player.cs Player.updateGameplayState
pub fn local_user_playing_state_of(in_gameplay: bool, in_break: bool) -> LocalUserPlayingState {
    if !in_gameplay {
        LocalUserPlayingState::NotPlaying
    } else if in_break {
        LocalUserPlayingState::Break
    } else {
        LocalUserPlayingState::Playing
    }
}

/// Whether the Windows key is blocked right now: only in active gameplay, only with the setting on, and only while
/// the game window has the focus (a focus loss hands the key back at once).
///
/// lazer: osu.Desktop/Windows/GameplayWinKeyBlocker.cs GameplayWinKeyBlocker.updateBlocking
pub fn win_key_should_block(disable_win_key: bool, window_active: bool, state: LocalUserPlayingState) -> bool {
    window_active && disable_win_key && state == LocalUserPlayingState::Playing
}

/// lazer: osu.Game/Input/OsuConfineMouseMode.cs OsuConfineMouseMode (the settings dropdown, by its index).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OsuConfineMouseMode {
    Never,
    DuringGameplay,
    Always,
}

impl OsuConfineMouseMode {
    pub fn from_index(i: u8) -> Self {
        match i {
            0 => OsuConfineMouseMode::Never,
            2 => OsuConfineMouseMode::Always,
            _ => OsuConfineMouseMode::DuringGameplay,
        }
    }
}

/// The framework's confinement mode.
///
/// lazer: osu-framework/osu.Framework/Input/ConfineMouseMode.cs ConfineMouseMode
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FrameworkConfineMouseMode {
    Never,
    Fullscreen,
    Always,
}

/// The framework confinement from the game's setting, the playing state and the window mode. In exclusive
/// fullscreen, where losing the focus minimises the game, the setting is overridden: the cursor stays confined
/// whenever the window is not windowed.
///
/// lazer: osu.Game/Input/ConfineMouseTracker.cs ConfineMouseTracker.updateConfineMode
pub fn framework_confine_mode(osu_mode: OsuConfineMouseMode, state: LocalUserPlayingState, display: DisplayMode, minimise_on_focus_loss_in_fullscreen: bool) -> FrameworkConfineMouseMode {
    if display == DisplayMode::Fullscreen && minimise_on_focus_loss_in_fullscreen {
        return FrameworkConfineMouseMode::Fullscreen;
    }
    match osu_mode {
        OsuConfineMouseMode::Never => FrameworkConfineMouseMode::Never,
        OsuConfineMouseMode::DuringGameplay => {
            if state == LocalUserPlayingState::Playing {
                FrameworkConfineMouseMode::Always
            } else {
                FrameworkConfineMouseMode::Never
            }
        }
        OsuConfineMouseMode::Always => FrameworkConfineMouseMode::Always,
    }
}

/// Whether the cursor is grabbed (cannot leave the window) under `mode` in a window of `display`.
///
/// lazer: osu-framework/osu.Framework/Platform/SDL3/SDL3Window.Input.cs SDL3Window.updateConfineMode (`Fullscreen`
/// confines whenever the window mode is not Windowed)
pub fn confine_grabs_cursor(mode: FrameworkConfineMouseMode, display: DisplayMode) -> bool {
    match mode {
        FrameworkConfineMouseMode::Never => false,
        FrameworkConfineMouseMode::Fullscreen => display != DisplayMode::Windowed,
        FrameworkConfineMouseMode::Always => true,
    }
}

/// Whether the cursor should be confined to the window now, all of lazer's chain in one call. osu-rs minimises an
/// exclusive-fullscreen window on focus loss (lazer's `MinimiseOnFocusLossInFullscreen` default on desktop), so the
/// fullscreen override always applies here; the caller passes the window mode it has applied. Confinement also needs
/// the focus: a clip left on after alt-tab would trap the desktop pointer (winit's own refresh only touches the clip
/// while its window is the active one, so it never clears the old one), so losing the focus releases it at once.
pub fn confine_grab_wanted(osu_mode: OsuConfineMouseMode, state: LocalUserPlayingState, display: DisplayMode, focused: bool) -> bool {
    focused && confine_grabs_cursor(framework_confine_mode(osu_mode, state, display, true), display)
}

/// A raw movement scaled by lazer's cursor sensitivity: the delta, times the sensitivity.
///
/// lazer: osu-framework/osu.Framework/Input/Handlers/Mouse/MouseHandler.cs MouseHandler.HandleMouseMoveRelative
/// (`Delta = delta * (float)Sensitivity.Value`)
pub fn scaled_delta(delta: [f32; 2], sensitivity: f64, relative_mode: bool) -> [f32; 2] {
    if !relative_mode {
        return delta;
    }
    let s = (sensitivity.clamp(0.1, 10.0)) as f32;
    [delta[0] * s, delta[1] * s]
}

/// Clamps a cursor position to the window's client size `bounds` (`[width, height]` in pixels), to the last pixel
/// inside each edge, as the framework clamps to `Location + Size - One`.
///
/// lazer: osu-framework/osu.Framework/Input/UserInputManager.cs UserInputManager.HandleInputStateChange
pub fn clamp_cursor_to_window(position: [f32; 2], bounds: Option<[f32; 2]>) -> [f32; 2] {
    match bounds {
        Some([w, h]) if w > 0.0 && h > 0.0 => [position[0].clamp(0.0, (w - 1.0).max(0.0)), position[1].clamp(0.0, (h - 1.0).max(0.0))],
        _ => position,
    }
}

/// The play's cursor under cursor sensitivity. osu-rs reads the OS cursor's absolute position (raw input samples
/// `GetCursorPos`), so with sensitivity on (high precision mouse checked and a sensitivity other than 1) the play
/// keeps its own virtual position: each relative movement adds its raw delta, scaled, to the virtual position,
/// seeded from the OS position when the mode engages, and clamped to the window after every report (lazer's
/// `UserInputManager` clamps the stored mouse position, so scaled overshoot past an edge is forgotten at once
/// instead of having to be undone). An absolute report (a tablet in absolute mode, the winit fallback) is never
/// scaled: it resyncs the virtual position as-is, as lazer's `HandleMouseMove`/`MousePositionAbsoluteInput` does —
/// only `HandleMouseMoveRelative` multiplies by the sensitivity. At sensitivity 1, or with high precision off, the
/// OS position is used as-is (lazer's slider is disabled then, and relative input does not exist).
///
/// lazer: osu-framework/osu.Framework/Input/Handlers/Mouse/MouseHandler.cs MouseHandler.HandleMouseMoveRelative;
/// lazer: osu-framework/osu.Framework/Input/Handlers/Tablet/OpenTabletDriverHandler.cs (absolute pen positions and
/// relative pen deltas are enqueued unscaled)
#[derive(Clone, Copy, Debug, Default)]
pub struct SensitivityCursor {
    virtual_position: Option<[f32; 2]>,
}

impl SensitivityCursor {
    /// Forgets the virtual position: the next movement seeds it from the OS position again (after a pause menu,
    /// a restart or a focus loss moved the OS cursor without the play seeing the deltas).
    pub fn reset(&mut self) {
        self.virtual_position = None;
    }

    /// The cursor for a movement report: `os` is the OS cursor in window pixels, `raw_delta` the raw report's own
    /// movement for a relative report (`None` for an absolute report). `active` is lazer's relative mode (high
    /// precision mouse on), and `bounds` the window's client size in pixels, when known.
    pub fn apply(&mut self, os: [f32; 2], raw_delta: Option<[f32; 2]>, sensitivity: f64, active: bool, bounds: Option<[f32; 2]>) -> [f32; 2] {
        let s = sensitivity.clamp(0.1, 10.0);
        if !active || s == 1.0 {
            self.virtual_position = None;
            return os;
        }
        let virtual_position = match raw_delta {
            // The OS position already includes this report's movement (the raw thread samples it after the
            // report), so with no virtual position yet the report only seeds it; later reports accumulate.
            Some(d) => match self.virtual_position {
                Some(base) => {
                    let d = scaled_delta(d, s, true);
                    clamp_cursor_to_window([base[0] + d[0], base[1] + d[1]], bounds)
                }
                None => clamp_cursor_to_window(os, bounds),
            },
            None => os,
        };
        self.virtual_position = Some(virtual_position);
        virtual_position
    }

    /// The cursor for a button report, which carries the OS position: the virtual position the movements reached
    /// (the report's own movement arrived just before it), or `os` when sensitivity is not engaged.
    pub fn current_or(&self, os: [f32; 2], sensitivity: f64, active: bool, bounds: Option<[f32; 2]>) -> [f32; 2] {
        if !active || sensitivity.clamp(0.1, 10.0) == 1.0 {
            return os;
        }
        clamp_cursor_to_window(self.virtual_position.unwrap_or(os), bounds)
    }
}

/// The screen-coordinate clip rectangle for a window's client area: the client origin on screen plus its size (the
/// right and bottom edges are exclusive, as `RECT` in `ClipCursor` wants).
pub fn client_clip_rect(origin_on_screen: [i32; 2], client_size: [i32; 2]) -> [i32; 4] {
    [origin_on_screen[0], origin_on_screen[1], origin_on_screen[0] + client_size[0], origin_on_screen[1] + client_size[1]]
}

/// Whether the hook swallows a key press: a Windows key, and only while our window is the foreground window. The
/// foreground check hands the key back at once when something else is in front — an alt-tab, or our own panic dialog
/// pumping messages while the hook is still installed.
pub fn win_key_press_should_be_swallowed(is_win_vk: bool, foreground_is_game_window: bool) -> bool {
    is_win_vk && foreground_is_game_window
}

/// The cursor confinement (clips the OS cursor to the window's client rectangle on Windows). winit's own
/// `CursorGrabMode::Confined` is not used there: with the cursor hidden it clips to a single pixel in the window's
/// centre (winit 0.30 `window_state.rs` `refresh_os_cursor`), which would freeze the absolute OS position the play
/// reads at 1.0x sensitivity; and it only touches the clip while its window is active, so a clip set before a focus
/// loss would stay on and trap the desktop pointer. Here the clip is ours: set to the full client rect while
/// wanted, checked against `GetClipCursor` each settle (so a resize, a move or winit clearing it on a visibility
/// change is repaired), and removed the moment it is not wanted.
#[derive(Clone, Copy, Debug, Default)]
pub struct CursorConfiner {
    confined: bool,
    #[cfg_attr(not(windows), allow(dead_code))]
    rect: Option<[i32; 4]>,
}

impl CursorConfiner {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn is_confined(&self) -> bool {
        self.confined
    }

    /// Records a confinement applied by other means (the non-Windows winit grab in `game.rs`).
    pub fn note_confined(&mut self, confined: bool) {
        self.confined = confined;
    }

    /// Removes the clip on Windows; on other platforms the winit grab is released by the caller.
    pub fn release(&mut self) {
        #[cfg(windows)]
        if self.confined || self.rect.is_some() {
            release_cursor_clip_now();
        }
        self.confined = false;
        self.rect = None;
    }

    /// Clips (`want`) or unclips the cursor. `hwnd` is the game window's handle as an integer.
    #[cfg(windows)]
    pub fn set_confined(&mut self, want: bool, hwnd: Option<isize>) -> bool {
        if !want {
            self.release();
            return true;
        }
        let Some(rect) = hwnd.and_then(client_rect_of) else { return false };
        if current_clip_rect() != Some(rect) && !clip_cursor_to(rect) {
            return false;
        }
        self.confined = true;
        self.rect = Some(rect);
        true
    }

    #[cfg(not(windows))]
    pub fn set_confined(&mut self, want: bool, _hwnd: Option<isize>) -> bool {
        self.confined = want;
        true
    }
}

/// Removes any cursor clip this process set, unconditionally (a panic dialog must be able to move the pointer
/// anywhere). No-op off Windows.
pub fn release_cursor_clip_now() {
    #[cfg(windows)]
    {
        // SAFETY: a null rect removes the clip (Microsoft: ClipCursor with a null lprc releases the clipping region).
        let _ = unsafe { windows::Win32::UI::WindowsAndMessaging::ClipCursor(None) };
    }
    #[cfg(not(windows))]
    {
    }
}

#[cfg(windows)]
fn clip_cursor_to(rect: [i32; 4]) -> bool {
    use windows::Win32::Foundation::RECT;
    let r = RECT { left: rect[0], top: rect[1], right: rect[2], bottom: rect[3] };
    // SAFETY: `r` is a valid RECT for the call.
    unsafe { windows::Win32::UI::WindowsAndMessaging::ClipCursor(Some(&r)) }.is_ok()
}

#[cfg(windows)]
fn current_clip_rect() -> Option<[i32; 4]> {
    use windows::Win32::Foundation::RECT;
    let mut r = RECT::default();
    // SAFETY: `r` is a valid, writable RECT.
    unsafe { windows::Win32::UI::WindowsAndMessaging::GetClipCursor(&mut r) }.ok()?;
    Some([r.left, r.top, r.right, r.bottom])
}

#[cfg(windows)]
fn client_rect_of(hwnd: isize) -> Option<[i32; 4]> {
    use windows::Win32::Foundation::{HWND, POINT, RECT};
    use windows::Win32::Graphics::Gdi::ClientToScreen;
    let hwnd = HWND(hwnd as *mut _);
    if hwnd.0.is_null() {
        return None;
    }
    let mut r = RECT::default();
    // SAFETY: `hwnd` is the game window's handle and `r` a writable RECT. A stale handle makes the call fail.
    unsafe { windows::Win32::UI::WindowsAndMessaging::GetClientRect(hwnd, &mut r) }.ok()?;
    let mut origin = POINT { x: r.left, y: r.top };
    // SAFETY: `origin` is a valid POINT in client coordinates on `hwnd`.
    if !unsafe { ClientToScreen(hwnd, &mut origin) }.as_bool() {
        return None;
    }
    Some(client_clip_rect([origin.x, origin.y], [r.right - r.left, r.bottom - r.top]))
}

/// Whether a virtual-key code is a Windows key (either side).
pub fn is_win_key_vk(vk: u32) -> bool {
    vk == 0x5B || vk == 0x5C
}

/// Whether a keyboard message is a key down or up of any kind (the range lazer's hook swallows in).
pub fn is_keyboard_message(wparam: usize) -> bool {
    (256..=261).contains(&wparam)
}

/// Whether a keyboard message is a key release (`WM_KEYUP` or `WM_SYSKEYUP`).
pub fn is_key_up_message(wparam: usize) -> bool {
    wparam == 0x101 || wparam == 0x105
}

/// Whether the hook swallows one Windows-key message. A press is swallowed while the game window is in front, and
/// `swallowed_down` remembers it; a release is swallowed only when its press was, so a Windows key held down before
/// the block started (a break, the menu) is released to Windows too and never stays held there.
/// osu-rs addition: lazer's hook swallows the release whatever happened to the press.
pub fn win_key_message_swallowed(is_up: bool, foreground_is_game_window: bool, swallowed_down: &mut bool) -> bool {
    if is_up {
        std::mem::take(swallowed_down)
    } else {
        *swallowed_down = win_key_press_should_be_swallowed(true, foreground_is_game_window);
        *swallowed_down
    }
}

#[cfg(windows)]
mod win_key {
    use super::{is_key_up_message, is_keyboard_message, is_win_key_vk, win_key_message_swallowed};
    use std::sync::atomic::{AtomicBool, AtomicIsize, Ordering};
    use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
    use windows::Win32::UI::WindowsAndMessaging::{
        CallNextHookEx, GetForegroundWindow, SetWindowsHookExW, UnhookWindowsHookEx, KBDLLHOOKSTRUCT, HHOOK, WH_KEYBOARD_LL,
    };

    /// The installed hook handle (0 when not blocking), kept process-wide so a panic handler can remove the hook
    /// without reaching the blocker's owner.
    static HOOK: AtomicIsize = AtomicIsize::new(0);
    /// The game window's handle (0 when unknown), for the hook's foreground check.
    static GAME_HWND: AtomicIsize = AtomicIsize::new(0);
    /// Whether the hook swallowed the last press of the left and the right Windows key (their releases follow it).
    static SWALLOWED_DOWN: [AtomicBool; 2] = [AtomicBool::new(false), AtomicBool::new(false)];

    pub fn note_game_window(hwnd: Option<isize>) {
        GAME_HWND.store(hwnd.unwrap_or(0), Ordering::Relaxed);
    }

    /// Removes the hook right now (called before a panic dialog pumps messages, so the dialog's owner can use
    /// the Windows key; the next `set_blocked(true)` installs it again).
    pub fn disable_win_key_blocking_now() {
        release_hook();
    }

    fn release_hook() {
        let h = HOOK.swap(0, Ordering::AcqRel);
        if h != 0 {
            // SAFETY: `h` is a hook this module installed and has not removed yet (the swap took it out).
            let _ = unsafe { UnhookWindowsHookEx(HHOOK(h as *mut _)) };
        }
    }

    fn foreground_is_game_window() -> bool {
        let hwnd = GAME_HWND.load(Ordering::Relaxed);
        if hwnd == 0 {
            // No window recorded (the game records it every settle before blocking): keep the old behaviour.
            return true;
        }
        // SAFETY: no arguments; returns the foreground window's handle (possibly null).
        let foreground = unsafe { GetForegroundWindow() };
        foreground == HWND(hwnd as *mut _)
    }

    /// Lazer's low-level keyboard hook: a Windows key press or release is swallowed (returns 1) instead of opening
    /// the Start menu, but only while our window is in front; everything else goes to the next hook.
    ///
    /// lazer: osu.Desktop/Windows/WindowsKey.cs WindowsKey.lowLevelKeyboardProc
    unsafe extern "system" fn low_level_keyboard_proc(code: i32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
        if code == 0 && is_keyboard_message(wparam.0) {
            // SAFETY: for a keyboard message `lparam` points at the KBDLLHOOKSTRUCT Windows filled in.
            let vk = unsafe { (*(lparam.0 as *const KBDLLHOOKSTRUCT)).vkCode };
            if is_win_key_vk(vk) {
                let slot = &SWALLOWED_DOWN[usize::from(vk == 0x5C)];
                let mut swallowed_down = slot.load(Ordering::Relaxed);
                let swallow = win_key_message_swallowed(is_key_up_message(wparam.0), foreground_is_game_window(), &mut swallowed_down);
                slot.store(swallowed_down, Ordering::Relaxed);
                if swallow {
                    return LRESULT(1);
                }
            }
        }
        // SAFETY: forwards Windows' own arguments, unchanged.
        unsafe { CallNextHookEx(None, code, wparam, lparam) }
    }

    /// The installed hook, if blocking: installed only while blocked, removed the moment it is not (and on drop,
    /// so the game never leaves a hook behind). The handle itself lives in [`HOOK`] so the panic handler can
    /// take it out from anywhere.
    ///
    /// lazer: osu.Desktop/Windows/WindowsKey.cs WindowsKey.Disable / WindowsKey.Enable
    pub struct WinKeyBlocker {
        blocked: bool,
    }

    impl WinKeyBlocker {
        pub fn new() -> Self {
            WinKeyBlocker { blocked: false }
        }

        pub fn is_blocked(&self) -> bool {
            self.blocked
        }

        /// Installs the hook while `blocked`, removes it otherwise. A refusal is reported and leaves the key working.
        pub fn set_blocked(&mut self, blocked: bool) {
            if blocked && HOOK.load(Ordering::Acquire) == 0 {
                // A fresh hook has swallowed no press yet: a release of a key held before it goes to Windows.
                SWALLOWED_DOWN.iter().for_each(|d| d.store(false, Ordering::Relaxed));
                // SAFETY: `low_level_keyboard_proc` is a plain function pointer (no captured state); a null module
                // asks for the module of the running executable, as lazer's `Marshal.GetHINSTANCE` does.
                match unsafe { SetWindowsHookExW(WH_KEYBOARD_LL, Some(low_level_keyboard_proc), None, 0) } {
                    Ok(h) if !h.0.is_null() => HOOK.store(h.0 as isize, Ordering::Release),
                    Ok(_) => crate::diag_warn!("input: the Windows-key hook came back null; the Windows key is not blocked"),
                    Err(e) => crate::diag_warn!("input: installing the Windows-key hook failed ({e}); the Windows key is not blocked"),
                }
            } else if !blocked {
                release_hook();
            }
            self.blocked = blocked && HOOK.load(Ordering::Acquire) != 0;
        }
    }

    impl Default for WinKeyBlocker {
        fn default() -> Self {
            Self::new()
        }
    }

    impl Drop for WinKeyBlocker {
        fn drop(&mut self) {
            if self.blocked {
                release_hook();
                self.blocked = false;
            }
        }
    }
}

#[cfg(not(windows))]
mod win_key {
    pub fn note_game_window(_hwnd: Option<isize>) {}

    pub fn disable_win_key_blocking_now() {}

    /// There is no Windows key to block off Windows (lazer adds the setting's row on Windows only).
    pub struct WinKeyBlocker {
        blocked: bool,
    }

    impl WinKeyBlocker {
        pub fn new() -> Self {
            WinKeyBlocker { blocked: false }
        }
        pub fn is_blocked(&self) -> bool {
            self.blocked
        }
        pub fn set_blocked(&mut self, blocked: bool) {
            self.blocked = blocked;
        }
    }

    impl Default for WinKeyBlocker {
        fn default() -> Self {
            WinKeyBlocker::new()
        }
    }
}

pub use win_key::{WinKeyBlocker, disable_win_key_blocking_now, note_game_window};

#[cfg(test)]
mod tests {
    use super::*;
    use LocalUserPlayingState::{Break, NotPlaying, Playing};

    #[test]
    fn a_windows_key_release_is_swallowed_only_after_its_press_was() {
        // held before the block started: the press reached Windows, so the release must too
        let mut down = false;
        assert!(!win_key_message_swallowed(true, true, &mut down));
        // pressed and released while blocked in front: both swallowed
        assert!(win_key_message_swallowed(false, true, &mut down));
        assert!(win_key_message_swallowed(true, true, &mut down));
        assert!(!down);
        // pressed while another window is in front: both pass
        assert!(!win_key_message_swallowed(false, false, &mut down));
        assert!(!win_key_message_swallowed(true, true, &mut down));
        // swallowed press, focus moves away before the release: the release is still swallowed (Windows never saw the press)
        assert!(win_key_message_swallowed(false, true, &mut down));
        assert!(win_key_message_swallowed(true, false, &mut down));
        assert!(is_key_up_message(0x101) && is_key_up_message(0x105) && !is_key_up_message(0x100));
    }

    #[test]
    fn the_windows_key_is_blocked_only_while_playing_focused_with_the_setting_on() {
        // lazer: GameplayWinKeyBlocker.updateBlocking (`isActive && disableWinKey && Playing`)
        for state in [Playing, Break, NotPlaying] {
            for setting in [true, false] {
                for active in [true, false] {
                    assert_eq!(win_key_should_block(setting, active, state), setting && active && state == Playing, "{setting} {active} {state:?}");
                }
            }
        }
        assert!(is_win_key_vk(0x5B) && is_win_key_vk(0x5C), "both Windows keys");
        assert!(!is_win_key_vk(0x14), "not Caps Lock");
        assert!(is_keyboard_message(256) && is_keyboard_message(261) && !is_keyboard_message(262), "the key message range");
        // The hook swallows a Windows key only while our window is in front (a panic dialog or another app in
        // front gets the key back), and never swallows any other key.
        assert!(win_key_press_should_be_swallowed(true, true));
        assert!(!win_key_press_should_be_swallowed(true, false), "another window in front: the key is handed back");
        assert!(!win_key_press_should_be_swallowed(false, true));
        assert!(!win_key_press_should_be_swallowed(false, false));
    }

    #[test]
    fn the_playing_state_is_break_when_paused_or_in_a_break() {
        // lazer: Player.updateGameplayState
        assert_eq!(local_user_playing_state_of(true, false), Playing);
        assert_eq!(local_user_playing_state_of(true, true), Break, "a break or the pause");
        assert_eq!(local_user_playing_state_of(false, false), NotPlaying);
        assert_eq!(local_user_playing_state_of(false, true), NotPlaying, "a replay or a finished play is never Break");
    }

    #[test]
    fn confinement_follows_the_setting_and_the_playing_state() {
        let d = DisplayMode::Windowed;
        // Never: free in every state.
        for state in [Playing, Break, NotPlaying] {
            assert!(!confine_grab_wanted(OsuConfineMouseMode::Never, state, d, true), "Never {state:?}");
            assert!(confine_grab_wanted(OsuConfineMouseMode::Always, state, d, true), "Always {state:?}");
        }
        // During Gameplay: confined only in active play (not in a break or paused, not in the menus).
        assert!(confine_grab_wanted(OsuConfineMouseMode::DuringGameplay, Playing, d, true));
        assert!(!confine_grab_wanted(OsuConfineMouseMode::DuringGameplay, Break, d, true));
        assert!(!confine_grab_wanted(OsuConfineMouseMode::DuringGameplay, NotPlaying, d, true));
        // No focus, no confinement in any mode: a clip left on after alt-tab would trap the desktop pointer.
        for mode in [OsuConfineMouseMode::Never, OsuConfineMouseMode::DuringGameplay, OsuConfineMouseMode::Always] {
            for state in [Playing, Break, NotPlaying] {
                assert!(!confine_grab_wanted(mode, state, d, false), "unfocused {mode:?} {state:?}");
                assert!(!confine_grab_wanted(mode, state, DisplayMode::Fullscreen, false), "unfocused fullscreen override {mode:?} {state:?}");
            }
        }
        // The clip we set ourselves covers the whole client area on screen, not winit's 1x1 centre point.
        assert_eq!(client_clip_rect([100, 50], [800, 600]), [100, 50, 900, 650]);
        assert_eq!(client_clip_rect([-800, 0], [1920, 1080]), [-800, 0, 1120, 1080], "a monitor left of the primary");
        assert_eq!(OsuConfineMouseMode::from_index(0), OsuConfineMouseMode::Never);
        assert_eq!(OsuConfineMouseMode::from_index(1), OsuConfineMouseMode::DuringGameplay);
        assert_eq!(OsuConfineMouseMode::from_index(2), OsuConfineMouseMode::Always);
        assert_eq!(OsuConfineMouseMode::from_index(9), OsuConfineMouseMode::DuringGameplay);
    }

    #[test]
    fn exclusive_fullscreen_overrides_the_confine_setting() {
        // lazer: ConfineMouseTracker.updateConfineMode: exclusive fullscreen with minimise-on-focus-loss confines
        // whenever the window is not windowed, whatever the setting says (and the row is greyed there).
        for state in [Playing, Break, NotPlaying] {
            assert!(confine_grab_wanted(OsuConfineMouseMode::Never, state, DisplayMode::Fullscreen, true), "override {state:?}");
        }
        // Borderless is lazer's WindowMode.Fullscreen? No: it is its own mode, so the setting still decides there.
        assert!(!confine_grab_wanted(OsuConfineMouseMode::Never, Playing, DisplayMode::Borderless, true));
        assert!(confine_grab_wanted(OsuConfineMouseMode::DuringGameplay, Playing, DisplayMode::Borderless, true));
        // Without the override the framework's Fullscreen mode itself confines only outside Windowed.
        assert_eq!(framework_confine_mode(OsuConfineMouseMode::Never, Playing, DisplayMode::Fullscreen, false), FrameworkConfineMouseMode::Never);
        assert!(confine_grabs_cursor(FrameworkConfineMouseMode::Fullscreen, DisplayMode::Borderless));
        assert!(!confine_grabs_cursor(FrameworkConfineMouseMode::Fullscreen, DisplayMode::Windowed));
    }

    #[test]
    fn sensitivity_scales_raw_deltas_only_in_relative_mode() {
        // lazer: MouseHandler.HandleMouseMoveRelative (`delta * Sensitivity`), gated on UseRelativeMode.
        assert_eq!(scaled_delta([10.0, -4.0], 2.5, true), [25.0, -10.0]);
        assert_eq!(scaled_delta([10.0, -4.0], 2.5, false), [10.0, -4.0], "high precision off: no scaling");
        assert_eq!(scaled_delta([3.0, 3.0], 99.0, true), [30.0, 30.0], "the slider's range caps the scale");

        let bounds = Some([800.0, 600.0]);
        let mut c = SensitivityCursor::default();
        // Seeds from the OS position, then accumulates the scaled raw deltas (the OS cursor goes its own way).
        assert_eq!(c.apply([100.0, 100.0], Some([0.0, 0.0]), 2.0, true, bounds), [100.0, 100.0]);
        assert_eq!(c.apply([100.0, 100.0], Some([5.0, -2.0]), 2.0, true, bounds), [110.0, 96.0]);
        assert_eq!(c.apply([100.0, 100.0], Some([5.0, -2.0]), 2.0, true, bounds), [120.0, 92.0]);
        // A button judges at the virtual position, not at the OS one.
        assert_eq!(c.current_or([100.0, 100.0], 2.0, true, bounds), [120.0, 92.0]);
        // Overshoot past an edge is clamped and forgotten: the next relative report starts from the edge, not from
        // the overshoot (lazer's UserInputManager clamps the stored mouse position after every report).
        assert_eq!(c.apply([100.0, 100.0], Some([1000.0, -1000.0]), 2.0, true, bounds), [799.0, 0.0]);
        assert_eq!(c.apply([100.0, 100.0], Some([-5.0, 5.0]), 2.0, true, bounds), [789.0, 10.0], "back inside at once, no overshoot to undo");
        assert_eq!(c.current_or([100.0, 100.0], 2.0, true, bounds), [789.0, 10.0]);
        // Sensitivity 1 and high precision off both read the OS cursor as-is.
        assert_eq!(c.apply([40.0, 50.0], Some([9.0, 9.0]), 1.0, true, bounds), [40.0, 50.0]);
        assert_eq!(c.apply([40.0, 50.0], Some([9.0, 9.0]), 2.0, false, bounds), [40.0, 50.0]);
        assert_eq!(c.current_or([40.0, 50.0], 2.0, false, bounds), [40.0, 50.0]);
        // An absolute report (no raw delta: a tablet in absolute mode, the winit fallback) is never scaled: it
        // resyncs the virtual position as-is, whatever the sensitivity (only relative deltas are scaled).
        assert_eq!(c.apply([10.0, 10.0], Some([1.0, 1.0]), 2.0, true, bounds), [10.0, 10.0], "reseeded after the passthrough reports");
        assert_eq!(c.apply([11.0, 12.0], None, 2.0, true, bounds), [11.0, 12.0], "absolute: the position itself, unscaled and not accumulated");
        assert_eq!(c.current_or([0.0, 0.0], 2.0, true, bounds), [11.0, 12.0], "the absolute resync is the stored position");
        assert_eq!(c.apply([11.0, 12.0], Some([5.0, 0.0]), 2.0, true, bounds), [21.0, 12.0], "a relative report after it scales from there");
        c.reset();
        assert_eq!(c.apply([7.0, 8.0], Some([3.0, 3.0]), 2.0, true, bounds), [7.0, 8.0], "after a reset the position seeds again");
        // Without known bounds nothing is clamped (the old behaviour).
        assert_eq!(c.apply([7.0, 8.0], Some([1000.0, 0.0]), 2.0, true, None), [2007.0, 8.0]);
    }

    /// The hook installs while blocking and comes back off at once (Windows only; the predicate above is what the
    /// hook proc swallows with).
    #[cfg(windows)]
    #[test]
    fn the_windows_key_hook_installs_and_releases() {
        let mut blocker = WinKeyBlocker::new();
        assert!(!blocker.is_blocked());
        blocker.set_blocked(true);
        assert!(blocker.is_blocked(), "the hook installed");
        blocker.set_blocked(false);
        assert!(!blocker.is_blocked(), "the hook released");
        blocker.set_blocked(false);
        assert!(!blocker.is_blocked(), "releasing twice is harmless");
        // The panic handler's way out: blocking off from anywhere, then on again when asked.
        blocker.set_blocked(true);
        assert!(blocker.is_blocked());
        disable_win_key_blocking_now();
        blocker.set_blocked(true);
        assert!(blocker.is_blocked(), "reinstalls after the panic handler took it out");
        blocker.set_blocked(false);
        assert!(!blocker.is_blocked());
        // The cursor clip comes off the same way, and confining with no window does nothing.
        release_cursor_clip_now();
        let mut confiner = CursorConfiner::new();
        assert!(!confiner.set_confined(true, None), "no window, no clip");
        assert!(!confiner.is_confined());
        assert!(confiner.set_confined(false, None));
        confiner.release();
    }
}
