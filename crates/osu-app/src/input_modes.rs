//! The gameplay input modes lazer decides from the playing state: the Windows-key block, the cursor confinement and
//! the relative-mouse sensitivity. The pure decisions live here (unit-tested); the window owner (`game.rs`) applies
//! them every settle, and the play (`app.rs`) feeds raw movement through [`SensitivityCursor`].

use crate::settings::DisplayMode;

/// Map supported window buttons consistently across screens and overlays.
pub(crate) fn ui_button(button: winit::event::MouseButton) -> Option<osu_ui::MouseButton> {
    use winit::event::MouseButton;
    match button {
        MouseButton::Left => Some(osu_ui::MouseButton::Left),
        MouseButton::Right => Some(osu_ui::MouseButton::Right),
        MouseButton::Middle => Some(osu_ui::MouseButton::Middle),
        _ => None,
    }
}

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

/// A winit `DeviceEvent::MouseMotion` delta (`f64`, unspecified units) as the surface-pixel delta
/// [`SensitivityCursor::apply`] accumulates. On Linux winit reports XI2 raw motion on X11 and
/// `zwp_relative_pointer_v1` relative motion on Wayland, both in device counts like the Windows raw
/// reports feed, so the conversion is the plain cast the raw thread's `i32` delta gets — the shared
/// scaling above then applies lazer's sensitivity exactly as on Windows.
// lazer: osu-framework/osu.Framework/Input/Handlers/Mouse/MouseHandler.cs MouseHandler.HandleMouseMoveRelative
pub fn winit_relative_delta(delta: (f64, f64)) -> [f32; 2] {
    [delta.0 as f32, delta.1 as f32]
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

/// Whether `position` in window (surface) pixels is outside a window of `bounds` (`[width, height]`), lazer's
/// `positionOutsideWindow` (`MouseHandler.FeedbackMousePositionChange`: `< 0` or `>= Size`). No bounds, no outside.
///
/// lazer: osu-framework/osu.Framework/Input/Handlers/Mouse/MouseHandler.cs MouseHandler.FeedbackMousePositionChange
pub fn cursor_outside_window(position: [f32; 2], bounds: Option<[f32; 2]>) -> bool {
    match bounds {
        Some([w, h]) if w > 0.0 && h > 0.0 => position[0] < 0.0 || position[1] < 0.0 || position[0] >= w || position[1] >= h,
        _ => false,
    }
}

/// Whether the physical OS cursor must be locked to the window for relative-mode play, lazer's SDL relative mode
/// (`SDL3Window.Input.cs` `RelativeMouseMode`: "will lock the mouse to the window") as gated by
/// `MouseHandler.updateRelativeMode` (enabled, `UseRelativeMode`, an absolute position received, cursor captured,
/// cursor hidden) and released by `FeedbackMousePositionChange` when the position leaves the window while the
/// cursor is not confined by the user's setting. `engaged` is relative mode in force (high precision mouse
/// on with the raw thread running, at every sensitivity including 1: lazer's `HandleMouseMoveRelative` queues the
/// scaled delta whatever the value, and relative mode does not turn off at 1). `in_relative_play` is active play
/// or the resume overlay (not the OS-driven pause menu); `exited` is latched by [`SensitivityCursor`] when the
/// virtual position leaves the window under Confine `Never`; `last_relative` keeps absolute reports (a tablet)
/// on their existing route — before the seeding report there is no absolute position to work from yet. Focus is
/// the caller's (the window owner releases the clip the moment focus is lost).
///
/// lazer: osu-framework/osu.Framework/Input/Handlers/Mouse/MouseHandler.cs MouseHandler.updateRelativeMode, MouseHandler.FeedbackMousePositionChange;
/// lazer: osu-framework/osu.Framework/Platform/SDL3/SDL3Window.Input.cs SDL3Window.RelativeMouseMode
pub fn relative_lock_wanted(engaged: bool, in_relative_play: bool, focused: bool, exited: bool, last_relative: bool) -> bool {
    engaged && in_relative_play && focused && !exited && last_relative
}

/// Whether a mouse-button press is ignored because the physical cursor is outside the window's client area:
/// in relative play while a relative mouse report owns the cursor (`UserInputManager.HandleInputStateChange`:
/// "presses registered when the mouse pointer is outside the window are ignored"; releases are not, and
/// keyboard hit buttons are not mouse buttons), and on the absolute raw route (high precision off), where
/// winit's window-scoped mouse events would never reach the play from the title bar or borders at all — the
/// raw thread, which reports machine-wide while our window is merely foreground, must not accept them
/// either. An absolute (tablet) report while relative mode is engaged keeps its existing route. No bounds
/// known, no client scope to judge by. The raw thread queues a movement report (same client position)
/// ahead of every mouse button, so `last_relative` classifies the press's own report in the drain.
///
/// lazer: osu-framework/osu.Framework/Input/UserInputManager.cs UserInputManager.HandleInputStateChange
pub fn mouse_press_outside_ignored(os: [f32; 2], bounds: Option<[f32; 2]>, engaged: bool, last_relative: bool, mouse_button: bool) -> bool {
    mouse_button && (!engaged || last_relative) && cursor_outside_window(os, bounds)
}

/// Whether the relative-mode exit hands its scaled outside position to the host (OS) cursor, as lazer's
/// `MouseHandler.FeedbackMousePositionChange` -> `transferLastPositionToHostCursor` does
/// (`window.UpdateMousePosition(lastPosition)`): only on the transition into the exited state, only for a
/// relative mouse report (an absolute pen report never warps — its position is the OS-side device's own),
/// only in relative play (active play or the resume overlay — never under a visible pause/settings UI,
/// where the OS cursor is the user's), only while the window is focused, and only while the cursor is
/// hidden (the play's own). The caller releases the cursor clip before warping, so the warp is not clipped
/// back to the window edge.
///
/// lazer: osu-framework/osu.Framework/Input/Handlers/Mouse/MouseHandler.cs MouseHandler.FeedbackMousePositionChange, MouseHandler.transferLastPositionToHostCursor
pub fn exit_handoff_wanted(became_exited: bool, relative_report: bool, in_relative_play: bool, focused: bool, cursor_hidden: bool) -> bool {
    became_exited && relative_report && in_relative_play && focused && cursor_hidden
}

/// The whole pixel a client point warps the OS cursor to, keeping its side of the window: a point past the
/// left or top edge rounds outward (`-0.25` is pixel `-1`, never `0` — rounded back inside, a stationary
/// click there would read as a re-entry and lock the cursor again), a point inside stays inside, and one
/// at or past the right or bottom edge is already outside when rounded.
pub fn client_warp_pixel(client: [f32; 2], bounds: Option<[f32; 2]>) -> [i32; 2] {
    let axis = |c: f32, size: Option<f32>| match size {
        _ if c < 0.0 => c.floor() as i32,
        Some(s) if s > 0.0 && c < s => (c.round() as i32).min(s.ceil() as i32 - 1),
        _ => c.round() as i32,
    };
    [axis(client[0], bounds.map(|b| b[0])), axis(client[1], bounds.map(|b| b[1]))]
}

/// Moves the OS cursor to a point in the game window's client pixels (which may lie outside the window),
/// converting through `ClientToScreen`. `false` when there is no such window, the conversion fails, or off
/// Windows. The caller releases any cursor clip first, so the warp is not clipped back to the window edge.
/// `bounds` is the client size, which keeps the warped pixel on the point's side of the edge
/// ([`client_warp_pixel`]).
pub fn warp_cursor_to_client(hwnd: isize, client: [f32; 2], bounds: Option<[f32; 2]>) -> bool {
    #[cfg(windows)]
    {
        use windows::Win32::Foundation::{HWND, POINT};
        use windows::Win32::Graphics::Gdi::ClientToScreen;
        use windows::Win32::UI::WindowsAndMessaging::SetCursorPos;
        let hwnd = HWND(hwnd as *mut _);
        if hwnd.0.is_null() {
            return false;
        }
        let [x, y] = client_warp_pixel(client, bounds);
        let mut p = POINT { x, y };
        // SAFETY: `hwnd` is the game window's handle and `p` a writable POINT in its client coordinates
        // (outside the client area is fine for `ClientToScreen`). A stale handle makes the call fail.
        if !unsafe { ClientToScreen(hwnd, &mut p) }.as_bool() {
            return false;
        }
        // SAFETY: plain screen coordinates for `SetCursorPos`; a point off the virtual screen fails cleanly.
        unsafe { SetCursorPos(p.x, p.y) }.is_ok()
    }
    #[cfg(not(windows))]
    {
        let _ = (hwnd, client, bounds);
        false
    }
}

/// The play's cursor under high precision mouse (lazer's relative mode). The raw thread samples the OS cursor
/// (`GetCursorPos`) and carries each report's own delta; while relative mode is in force the play keeps its own
/// virtual position in window (surface) pixels: each relative report adds its raw delta, scaled by the
/// sensitivity, to the virtual position — at every sensitivity, 1.00x included, because lazer's
/// `HandleMouseMoveRelative` queues `delta * Sensitivity` whatever the value, so one 0.01 step cannot switch
/// the Windows-acceleration path on. The first report seeds from the OS sample (which already includes that
/// report's movement). While the user's confine setting grabs the OS cursor, each candidate clamps to the
/// window with the overshoot forgotten at once (lazer's `UserInputManager` clamps the stored position while
/// confined). Unconfined, fractional positions inside the window stand as accumulated (clamping them to the
/// last pixel would strand repeated sub-pixel steps at the edge); the first candidate that leaves the window
/// ends relative tracking instead (`MouseHandler.FeedbackMousePositionChange` drops `RelativeMouseMode` and
/// hands the scaled outside position to the host cursor): that report retains its fractional outside
/// candidate, and from the next report the cursor follows the OS position absolutely, accumulating nothing,
/// until the OS cursor is seen back inside, where the virtual position reseeds from that actual position —
/// outside deltas are never accumulated, so re-entry cannot drift. An absolute report (a tablet) is never
/// scaled: it resyncs the virtual position as-is (clamped only while confined) and ends any exit. With high
/// precision off the OS position stands as-is and nothing is stored.
///
/// A resized window rebases the stored position: it was kept in the old window's pixels, so a bounds change
/// forgets it at this layer — the app layer rebases the virtual position onto the drawn cursor at the new
/// geometry first (see `App::sens_rebase_if_bounds_changed`), and only a position nobody rebased reseeds
/// from the OS sample on the next report.
///
/// lazer: osu-framework/osu.Framework/Input/Handlers/Mouse/MouseHandler.cs MouseHandler.HandleMouseMoveRelative,
/// MouseHandler.HandleMouseMove, MouseHandler.FeedbackMousePositionChange, MouseHandler.transferLastPositionToHostCursor;
/// lazer: osu-framework/osu.Framework/Input/StateChanges/MousePositionRelativeInput.cs MousePositionRelativeInput.Apply;
/// lazer: osu-framework/osu.Framework/Input/UserInputManager.cs UserInputManager.HandleInputStateChange;
/// lazer: osu-framework/osu.Framework/Input/Handlers/Tablet/OpenTabletDriverHandler.cs (absolute pen positions
/// are enqueued unscaled)
#[derive(Clone, Copy, Debug, Default)]
pub struct SensitivityCursor {
    virtual_position: Option<[f32; 2]>,
    /// Latched when the virtual position leaves the window under Confine `Never` (lazer's
    /// `FeedbackMousePositionChange` exit): while latched no relative delta accumulates and the cursor follows
    /// the OS position absolutely. Cleared when the OS cursor is seen back inside (the reseed), by an absolute
    /// report, or by a reset/bounds change. Never latched while the user confines the cursor (the framework
    /// only exits unconfined).
    exited: bool,
    /// Whether the last report fed here was a relative mouse report (not an absolute tablet report, and not a
    /// high-precision-off passthrough). Only relative reports diverge the physical cursor from the virtual one,
    /// so only they may hand the virtual position to the host cursor.
    last_relative: bool,
    /// The client size (surface pixels) the last report was judged against.
    last_bounds: Option<[f32; 2]>,
}

impl SensitivityCursor {
    /// Forgets the virtual position: the next movement seeds it from the OS position again (after a pause menu
    /// or a focus loss moved the OS cursor without the play seeing the deltas; the play's own segments — a
    /// Quick Retry, a seek — do not call this, so the drawn cursor carries over). The last-seen bounds stay:
    /// they only decide whether the next report's geometry changed.
    pub fn reset(&mut self) {
        self.virtual_position = None;
        self.exited = false;
        self.last_relative = false;
    }

    /// The stored virtual position, if one has been seeded (none before the first report, after a reset, or
    /// during the `Never` exit, whose position the caller already handed to the host cursor).
    pub fn virtual_position(&self) -> Option<[f32; 2]> {
        self.virtual_position
    }

    /// Whether the virtual position has left the window under Confine `Never` and relative tracking has not
    /// reseeded yet.
    pub fn exited_window(&self) -> bool {
        self.exited
    }

    /// Whether the last report fed here was a relative mouse report.
    pub fn last_was_relative(&self) -> bool {
        self.last_relative
    }

    /// Whether `bounds` is a known client size different from the last report's. `mut` counterpart is
    /// [`Self::note_bounds`]; a `&self` check is what lets the app layer rebase onto the drawn cursor before
    /// a stationary tap consults the stored position (see `current_or`).
    pub fn bounds_changed(&self, bounds: Option<[f32; 2]>) -> bool {
        bounds.is_some_and(|b| self.last_bounds.is_some_and(|prev| prev != b))
    }

    /// Records the client size now in force. On an actual change (both sizes known and different) the stored
    /// virtual position is forgotten — it was kept in the old window's pixels. Returns whether it changed.
    pub fn note_bounds(&mut self, bounds: Option<[f32; 2]>) -> bool {
        let changed = self.bounds_changed(bounds);
        if bounds.is_some() {
            self.last_bounds = bounds;
        }
        if changed {
            self.virtual_position = None;
            self.exited = false;
            self.last_relative = false;
        }
        changed
    }

    /// Rebases the stored position onto `position` (in the new window's surface pixels; the app layer passes
    /// the drawn cursor's place there after a resize) and records `bounds` as in force, so the next report
    /// accumulates from that place instead of reseeding from the OS sample. The exited latch is preserved:
    /// while exited the next reports still follow the OS position absolutely and reseed on re-entry.
    pub fn rebase(&mut self, position: [f32; 2], bounds: Option<[f32; 2]>) {
        self.virtual_position = Some(position);
        if bounds.is_some() {
            self.last_bounds = bounds;
        }
    }

    /// The cursor for a movement report: `os` is the OS cursor in window pixels, `raw_delta` the raw report's
    /// own movement for a relative report (`None` for an absolute report). `active` is relative mode in force,
    /// `bounds` the window's client size in surface pixels when known, and `confined` whether the user's
    /// confine setting grabs the OS cursor in this state.
    pub fn apply(&mut self, os: [f32; 2], raw_delta: Option<[f32; 2]>, sensitivity: f64, active: bool, bounds: Option<[f32; 2]>, confined: bool) -> [f32; 2] {
        self.note_bounds(bounds);
        if !active {
            self.virtual_position = None;
            self.exited = false;
            self.last_relative = false;
            return os;
        }
        let Some(d) = raw_delta else {
            // Absolute (tablet): resync unscaled, never accumulated, and end any exit; clamped only while confined.
            self.exited = false;
            self.last_relative = false;
            let v = if confined { clamp_cursor_to_window(os, bounds) } else { os };
            self.virtual_position = Some(v);
            return v;
        };
        self.last_relative = true;
        if self.exited && confined {
            // Confining again (a setting change) ends the exit; the report below reseeds from `os`.
            self.exited = false;
            self.virtual_position = None;
        }
        if self.exited {
            // Absolute tracking while outside (the `Never` exit): follow the OS sample, accumulate nothing, so
            // movement out there cannot drift the virtual position. Seen back inside, reseed from the actual
            // re-entry position (this report's own delta is already inside `os`, which the raw thread sampled
            // after it) and accumulate from there.
            if cursor_outside_window(os, bounds) {
                return os;
            }
            let v = clamp_cursor_to_window(os, bounds);
            self.virtual_position = Some(v);
            self.exited = false;
            return v;
        }
        match self.virtual_position {
            // The OS sample already includes this report's movement (the raw thread samples it after the
            // report), so with no virtual position yet the report only seeds it; later reports accumulate.
            // Seeding from outside the window under `Never` exits at once, as a pushed-out candidate does below.
            None => {
                self.exited = !confined && cursor_outside_window(os, bounds);
                if self.exited {
                    return os;
                }
                let v = clamp_cursor_to_window(os, bounds);
                self.virtual_position = Some(v);
                v
            }
            Some(base) => {
                let d = scaled_delta(d, sensitivity, true);
                let candidate = [base[0] + d[0], base[1] + d[1]];
                if !confined && cursor_outside_window(candidate, bounds) {
                    // The exit (`FeedbackMousePositionChange`): this report retains the scaled candidate
                    // outside the window — unclamped, as the framework stores the reported position and
                    // hands exactly it to the host cursor when relative mode drops — and tracking ends:
                    // from the next report the cursor follows the OS position absolutely. The caller
                    // performs that handoff warp (see `exit_handoff_wanted`); this type stays headless.
                    self.exited = true;
                    self.virtual_position = None;
                    return candidate;
                }
                // Confined: clamp and forget overshoot. Unconfined: retain fractional positions.
                let v = if confined { clamp_cursor_to_window(candidate, bounds) } else { candidate };
                self.virtual_position = Some(v);
                v
            }
        }
    }

    /// The cursor a button report judges at, which carries the OS position: the virtual position the movements
    /// reached (a keyboard press has no movement of its own), returned as stored — `apply` already clamped it
    /// while confined, and unconfined positions stand unclamped; it is never re-clamped here. `os` stands when
    /// relative mode is off, nothing has seeded yet (the `Never` exit follows the OS position absolutely, so
    /// a press out there judges at the OS sample), or the window resized since the position was stored and
    /// nobody rebased it onto the drawn cursor.
    pub fn current_or(&self, os: [f32; 2], active: bool, bounds: Option<[f32; 2]>) -> [f32; 2] {
        if !active || self.bounds_changed(bounds) {
            return os;
        }
        self.virtual_position.unwrap_or(os)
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
    /// The grab the non-Windows path last failed to apply (X11 cannot), so it is retried only when the want changes.
    pub grab_failed_for: Option<bool>,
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
        self.grab_failed_for = None;
    }

    /// Removes the clip on Windows; on other platforms the winit grab is released by the caller.
    pub fn release(&mut self) {
        #[cfg(windows)]
        if self.confined || self.rect.is_some() {
            release_cursor_clip_now();
        }
        self.confined = false;
        self.grab_failed_for = None;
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
    /// Review finding 5: a fractional exit past the left or top edge (x = -0.25) must warp the physical
    /// cursor outside the client area, not round it back inside, where a stationary click would count as a
    /// re-entry; inside positions (the pause handoff) stay inside.
    #[test]
    fn the_exit_warp_lands_outside_the_window_for_a_fractional_exit() {
        let b = Some([800.0, 600.0]);
        for c in [[-0.25, 100.0], [100.0, -0.4], [800.25, 100.0], [100.0, 600.0], [-0.25, -0.25], [-3.5, 700.2]] {
            let p = super::client_warp_pixel(c, b);
            assert!(super::cursor_outside_window([p[0] as f32, p[1] as f32], b), "{c:?} warped to {p:?}, inside the window");
        }
        for c in [[0.0, 0.0], [0.4, 599.6], [799.6, 100.5], [410.0, 280.0]] {
            let p = super::client_warp_pixel(c, b);
            assert!(!super::cursor_outside_window([p[0] as f32, p[1] as f32], b), "{c:?} warped to {p:?}, outside the window");
        }
        assert_eq!(super::client_warp_pixel([810.0, 280.0], b), [810, 280], "the golden exit candidate is unchanged");
    }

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
        assert_eq!(scaled_delta([10.0, -4.0], 1.0, true), [10.0, -4.0], "at 1.00x the relative delta passes *1, still raw");

        let bounds = Some([800.0, 600.0]);
        let confined = true;
        let mut c = SensitivityCursor::default();
        // Seeds from the OS position, then accumulates the scaled raw deltas (the OS sample is far off at
        // [999, 999] from here on: the virtual cursor must not be pulled back to it).
        assert_eq!(c.apply([100.0, 100.0], Some([0.0, 0.0]), 2.0, true, bounds, confined), [100.0, 100.0]);
        assert_eq!(c.apply([999.0, 999.0], Some([5.0, -2.0]), 2.0, true, bounds, confined), [110.0, 96.0]);
        assert_eq!(c.apply([999.0, 999.0], Some([5.0, -2.0]), 2.0, true, bounds, confined), [120.0, 92.0]);
        assert!(c.last_was_relative());
        // A button judges at the virtual position, not at the OS sample.
        assert_eq!(c.current_or([999.0, 999.0], true, bounds), [120.0, 92.0]);
        // While confined, overshoot past an edge clamps and is forgotten: the next report starts from the edge
        // (lazer's UserInputManager clamps the stored position while confined).
        assert_eq!(c.apply([999.0, 999.0], Some([1000.0, -1000.0]), 2.0, true, bounds, confined), [799.0, 0.0]);
        assert_eq!(c.apply([999.0, 999.0], Some([-5.0, 5.0]), 2.0, true, bounds, confined), [789.0, 10.0], "back inside at once, no overshoot to undo");
        assert_eq!(c.current_or([999.0, 999.0], true, bounds), [789.0, 10.0]);

        // At 1.00x relative mode still accumulates raw deltas (an unscaled *1): sensitivity 1 and 1.01 take the
        // same raw path, and the far-off OS sample does not pull the virtual position back to itself.
        c.reset();
        assert_eq!(c.apply([100.0, 100.0], Some([0.0, 0.0]), 1.0, true, bounds, confined), [100.0, 100.0], "seeded");
        assert_eq!(c.apply([999.0, 999.0], Some([5.0, -2.0]), 1.0, true, bounds, confined), [105.0, 98.0], "1.00x: the raw delta accumulated");
        assert_eq!(c.current_or([999.0, 999.0], true, bounds), [105.0, 98.0], "a button at 1.00x judges at the virtual position too");
        assert_eq!(c.apply([999.0, 999.0], Some([1.0, -1.0]), 1.01, true, bounds, confined), [106.01, 96.99], "1.01x steps on the same path");

        // High precision off: the OS cursor stands as-is whatever the sensitivity, and nothing is stored.
        c.reset();
        assert_eq!(c.apply([40.0, 50.0], Some([9.0, 9.0]), 1.0, false, bounds, confined), [40.0, 50.0]);
        assert_eq!(c.apply([40.0, 50.0], Some([9.0, 9.0]), 2.0, false, bounds, confined), [40.0, 50.0]);
        assert_eq!(c.current_or([40.0, 50.0], false, bounds), [40.0, 50.0]);
        assert!(!c.last_was_relative() && c.virtual_position().is_none());

        // Unconfined: fractional positions inside the window stand — repeated 0.5px steps at 0.5x reach the
        // last pixel (799) instead of sticking there — and the first candidate that leaves the window is the
        // `Never` exit: retained once, fractional and unclamped (the host-handoff target), then absolute
        // tracking follows the OS sample, accumulating nothing, until re-entry reseeds from the actual
        // re-entry position.
        let never = false;
        c.reset();
        assert_eq!(c.apply([798.0, 300.0], Some([0.0, 0.0]), 0.5, true, bounds, never), [798.0, 300.0], "seed");
        for want in [798.5, 799.0, 799.5] {
            assert_eq!(c.apply([0.0, 0.0], Some([1.0, 0.0]), 0.5, true, bounds, never), [want, 300.0], "0.5px steps are never stranded at 799");
        }
        assert_eq!(c.apply([0.0, 0.0], Some([1.0, 0.0]), 0.5, true, bounds, never), [800.0, 300.0], "the exit report retains the scaled candidate outside");
        assert!(c.exited_window() && c.virtual_position().is_none(), "relative tracking has ended");
        assert_eq!(c.apply([850.0, 300.0], Some([10.0, 0.0]), 0.5, true, bounds, never), [850.0, 300.0], "while exited the OS sample stands as-is, nothing accumulates");
        assert_eq!(c.apply([860.0, 300.0], Some([-100.0, 0.0]), 0.5, true, bounds, never), [860.0, 300.0], "outside deltas cannot drift the cursor back");
        assert!(c.exited_window());
        assert_eq!(c.current_or([860.0, 300.0], true, bounds), [860.0, 300.0], "a button while exited judges at the OS sample");
        assert_eq!(c.apply([790.0, 300.0], Some([10.0, 0.0]), 0.5, true, bounds, never), [790.0, 300.0], "re-entry reseeds from the actual OS position");
        assert!(!c.exited_window());
        assert_eq!(c.apply([999.0, 999.0], Some([5.0, 0.0]), 0.5, true, bounds, never), [792.5, 300.0], "and accumulates from the reseed");
        // Seeding from outside under `Never` exits at once.
        c.reset();
        assert_eq!(c.apply([900.0, 300.0], Some([0.0, 0.0]), 0.5, true, bounds, never), [900.0, 300.0]);
        assert!(c.exited_window() && c.virtual_position().is_none());

        // An absolute report (a tablet) is never scaled: it resyncs as-is (clamped only while confined),
        // whatever the sensitivity, and ends the relative route.
        c.reset();
        assert_eq!(c.apply([10.0, 10.0], Some([0.0, 0.0]), 2.0, true, bounds, confined), [10.0, 10.0], "seeded");
        assert_eq!(c.apply([11.0, 12.0], None, 2.0, true, bounds, confined), [11.0, 12.0], "absolute: the position itself, unscaled");
        assert!(!c.last_was_relative());
        assert_eq!(c.current_or([0.0, 0.0], true, bounds), [11.0, 12.0], "the absolute resync is the stored position");
        assert_eq!(c.apply([11.0, 12.0], Some([5.0, 0.0]), 2.0, true, bounds, confined), [21.0, 12.0], "a relative report after it scales from there");
        assert_eq!(c.apply([900.0, -5.0], None, 2.0, true, bounds, never), [900.0, -5.0], "unconfined absolute resync stands unclamped");
        c.reset();
        assert_eq!(c.apply([7.0, 8.0], Some([3.0, 3.0]), 2.0, true, bounds, confined), [7.0, 8.0], "after a reset the position seeds again");
        // Without known bounds nothing is clamped.
        assert_eq!(c.apply([7.0, 8.0], Some([1000.0, 0.0]), 2.0, true, None, never), [2007.0, 8.0]);
    }

    /// The Linux route feeds the same cursor through [`winit_relative_delta`] (winit's `MouseMotion`
    /// `f64` delta) that the Windows raw thread feeds through its `i32` delta: seeding, scaling at
    /// every sensitivity and the confined clamp agree step for step with
    /// `sensitivity_scales_raw_deltas_only_in_relative_mode`, whatever the OS sample parked at.
    #[test]
    fn winit_relative_deltas_drive_the_shared_cursor_like_windows_raw_deltas() {
        assert_eq!(winit_relative_delta((5.0, -2.0)), [5.0, -2.0]);
        assert_eq!(winit_relative_delta((0.5, -0.25)), [0.5, -0.25]);
        let bounds = Some([800.0, 600.0]);
        let mut c = SensitivityCursor::default();
        // Seed report (delta already in the OS position), then scaled accumulation at 2x.
        assert_eq!(c.apply([100.0, 100.0], Some(winit_relative_delta((0.0, 0.0))), 2.0, true, bounds, true), [100.0, 100.0]);
        assert_eq!(c.apply([999.0, 999.0], Some(winit_relative_delta((5.0, -2.0))), 2.0, true, bounds, true), [110.0, 96.0]);
        assert_eq!(c.current_or([999.0, 999.0], true, bounds), [110.0, 96.0], "a button judges at the virtual position");
        // Confined overshoot clamps and is forgotten, as on the Windows route.
        assert_eq!(c.apply([999.0, 999.0], Some(winit_relative_delta((1000.0, -1000.0))), 2.0, true, bounds, true), [799.0, 0.0]);
        // At 0.5x repeated fractional deltas step 0.5px and are never stranded at an edge pixel.
        c.reset();
        assert_eq!(c.apply([798.0, 300.0], Some(winit_relative_delta((0.0, 0.0))), 0.5, true, bounds, false), [798.0, 300.0]);
        for want in [798.5, 799.0, 799.5, 800.0] {
            assert_eq!(c.apply([0.0, 0.0], Some(winit_relative_delta((1.0, 0.0))), 0.5, true, bounds, false), [want, 300.0]);
        }
        assert!(c.exited_window(), "the candidate that left under Confine Never ends relative tracking, as on Windows");
    }

    #[test]
    fn a_resized_window_rebases_the_virtual_cursor_before_any_stationary_tap() {
        // Alt+Enter / fullscreen to a smaller window: the virtual position was kept in the old window's pixels.
        // At this layer a bounds change forgets it — a tap with no movement in between judges at its own OS
        // sample, never at the stale place, and the next movement reseeds there. (The app layer rebases onto
        // the drawn cursor first on the real resize/stationary-tap paths; see `sens_rebase_if_bounds_changed`.)
        let big = Some([800.0, 600.0]);
        let small = Some([400.0, 300.0]);
        let mut c = SensitivityCursor::default();
        assert_eq!(c.apply([100.0, 100.0], Some([0.0, 0.0]), 2.0, true, big, true), [100.0, 100.0], "seeded in the big window");
        assert_eq!(c.apply([999.0, 999.0], Some([25.0, 0.0]), 2.0, true, big, true), [150.0, 100.0], "accumulated, far from the hidden OS cursor");
        assert!(!c.note_bounds(big), "the same size is no change");
        assert_eq!(c.current_or([37.0, 42.0], true, small), [37.0, 42.0], "a stationary tap after the resize judges at its own OS sample");
        assert_eq!(c.apply([37.0, 42.0], Some([10.0, 0.0]), 2.0, true, small, true), [37.0, 42.0], "the first report at the new size reseeds (its delta is already in the OS sample)");
        assert_eq!(c.apply([999.0, 999.0], Some([5.0, 0.0]), 2.0, true, small, true), [47.0, 42.0], "and accumulates from the reseed");
        assert!(c.note_bounds(big), "back to the big size is a change again");
        assert_eq!(c.current_or([37.0, 42.0], true, big), [37.0, 42.0]);
        assert!(!c.note_bounds(None), "unknown bounds never count as a change");
    }

    #[test]
    fn confine_never_exit_lock_and_outside_press_predicates() {
        let bounds = Some([800.0, 600.0]);
        // Outside is `< 0` or `>= Size` on either axis (lazer's `positionOutsideWindow`); no bounds, no outside.
        assert!(cursor_outside_window([800.0, 300.0], bounds));
        assert!(cursor_outside_window([-0.5, 300.0], bounds));
        assert!(cursor_outside_window([300.0, 600.0], bounds));
        assert!(!cursor_outside_window([799.5, 599.5], bounds));
        assert!(!cursor_outside_window([900.0, 300.0], None));
        // The physical lock holds only engaged, in relative play, focused, not exited, on a relative report.
        assert!(relative_lock_wanted(true, true, true, false, true));
        assert!(!relative_lock_wanted(false, true, true, false, true), "high precision off");
        assert!(!relative_lock_wanted(true, false, true, false, true), "the OS-driven pause menu");
        assert!(!relative_lock_wanted(true, true, false, false, true), "focus loss");
        assert!(!relative_lock_wanted(true, true, true, true, true), "the `Never` exit releases it");
        assert!(!relative_lock_wanted(true, true, true, false, false), "an absolute (tablet) report, and nothing seeded yet");
        // Outside presses are refused on the relative route and the absolute route; inside presses, the
        // tablet route while engaged, and non-mouse buttons (Z/X) always pass.
        assert!(mouse_press_outside_ignored([900.0, 300.0], bounds, true, true, true));
        assert!(mouse_press_outside_ignored([400.0, -12.0], bounds, false, false, true), "title bar, absolute route");
        assert!(!mouse_press_outside_ignored([900.0, 300.0], bounds, true, false, true), "tablet route while engaged");
        assert!(!mouse_press_outside_ignored([900.0, 300.0], bounds, true, true, false), "not a mouse button");
        assert!(!mouse_press_outside_ignored([100.0, 100.0], bounds, true, true, true), "inside");
        // The exit handoff warps only on the transition, only for a relative report, only focused relative
        // play with the cursor hidden.
        assert!(exit_handoff_wanted(true, true, true, true, true));
        assert!(!exit_handoff_wanted(false, true, true, true, true), "not the transition");
        assert!(!exit_handoff_wanted(true, false, true, true, true), "an absolute pen report never warps");
        assert!(!exit_handoff_wanted(true, true, false, true, true), "not in relative play");
        assert!(!exit_handoff_wanted(true, true, true, false, true), "focus loss never warps");
        assert!(!exit_handoff_wanted(true, true, true, true, false), "a visible cursor is the user's");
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
