//! Gameplay input routing, cursor sensitivity and the handoff to the window cursor.

use super::*;
use crate::rawinput::RawKind;
use winit::event::MouseButton;

/// How long a raw click may wait for the window's copy once the message queue has been emptied. The window never sends
/// one for a click that another window covering ours took.
// shortcut: 10 ms is a guess, upgrade if a trace shows Windows posting the window's copy later than that
const CLICK_WAIT_MS: f64 = 10.0;

/// The raw thread's view of the window's mouse buttons while high precision is off. The window alone decides whether a
/// click counts, where it lands and which overlay takes it. The raw report only says when it happened, so a missing,
/// extra or unmatched report can change a click's time but never lose or double it.
#[derive(Clone, Copy, Debug, Default)]
pub(super) struct WindowClicks {
    /// A raw button change whose window copy has not come: the button, down, and its stamp. Later raw input waits behind it.
    pub(super) waiting: Option<(Button, bool, i64)>,
    /// The stamp of the window's button event being handled.
    pub(super) arrived: Option<i64>,
    /// While the window owns the cursor, an earlier move can be queued behind a draw.
    /// Only CursorMoved may supply its position. Windows can coalesce several reports.
    motion: Option<(i64, [f32; 2])>,
}

enum WindowMoves {
    AwaitPosition,
    Drained,
    Coalesced(usize),
}

fn window_button(button: MouseButton) -> Option<Button> {
    match button {
        MouseButton::Left => Some(Button::MouseLeft),
        MouseButton::Right => Some(Button::MouseRight),
        _ => None,
    }
}

impl App {
    pub(super) fn stamp_time(&self, qpc: i64) -> f64 {
        self.timing.offsets.map_time(self.clock.now_ms_at(self.feed.qpc.instant_of(qpc)), self.rate)
    }

    fn mouse_held(&self, button: Button) -> bool {
        // A window press may still be waiting for its update when the release arrives.
        if self.live_step().is_some()
            && let Some(down) = self.feed.frame_mouse.iter().rev().find_map(|ev| match ev.event.kind {
                InputKind::Button { button: b, down } if b == button => Some(down),
                _ => None,
            })
        {
            return down;
        }
        if button == Button::MouseLeft { self.input.mouse_left } else { self.input.mouse_right }
    }

    /// Both live clocks need the window position before a later hit key, even with mouse buttons disabled.
    fn window_report_expected(&self) -> bool {
        self.play
            && self.watch.replay.is_none()
            && self.screen == PlayPhase::Play
            && !self.pause.flow.paused()
            && !self.pause.flow.waiting()
            && !self.entry.practice.holding
            && (!self.args.lazer_input_timing || self.live_step().is_some())
    }

    /// A press while the button is down (or a release while it is up) was delivered already.
    fn window_click_expected(&self, button: Button, down: bool, client: [f32; 2]) -> bool {
        self.window_report_expected()
            && self.feed.mouse_buttons
            && self.mouse_held(button) != down
            && !(down && crate::input_modes::cursor_outside_window(client, self.sens_bounds()))
    }

    /// The map time of the click the window still has to deliver.
    pub(super) fn waiting_click_time(&self) -> Option<f64> {
        self.feed.sens.clicks.waiting.map(|(_, _, qpc)| self.stamp_time(qpc))
    }

    /// The raw queue is stopped at the first undelivered window report.
    pub(super) fn pending_window_time(&self) -> Option<f64> {
        self.feed.sens.clicks.motion.map(|(qpc, _)| self.stamp_time(qpc)).or_else(|| self.waiting_click_time())
    }

    fn window_move_stamp(&mut self) -> Option<i64> {
        let (first, sample) = self.feed.sens.clicks.motion.take()?;
        let os = self.feed.sens.os;
        if os.seen && sample != os.position
            && let Some((count, stamp)) = self.feed.raw.as_mut()?.queued_window_move(os.position)
        {
            // A key before the delivered position must still see the old cursor.
            self.drain_raw(WindowMoves::Coalesced(count));
            return Some(stamp);
        }
        Some(first)
    }

    /// At the next button or the end of the window queue any undelivered moves were
    /// coalesced or routed elsewhere. Never manufacture a position from a raw packet.
    fn finish_window_moves(&mut self) {
        if self.feed.sens.clicks.motion.take().is_some() {
            self.drain_raw(WindowMoves::Drained);
        }
    }

    /// The raw stamp of the button event the window delivers now, if there is one. The window keeps the order of the
    /// clicks, so an earlier one still waiting was never sent to it.
    pub(super) fn take_window_click(&mut self, button: MouseButton, down: bool) -> Option<i64> {
        let which = window_button(button)?;
        self.finish_window_moves();
        // No raw report waits for a change to the state the play already has (the release of an overlay's click).
        if self.mouse_held(which) == down {
            return None;
        }
        loop {
            let (b, d, qpc) = self.feed.sens.clicks.waiting.take()?;
            if (b, d) == (which, down) {
                return Some(qpc);
            }
            self.drain_raw(WindowMoves::Drained);
        }
    }

    /// An overlay above the play took this button event.
    pub(crate) fn window_click_consumed(&mut self, button: MouseButton, down: bool) {
        self.drain_input();
        self.take_window_click(button, down);
        self.drain_input();
    }

    /// Stops waiting for the window's clicks and judges the raw input behind them: a pause, seek or restart comes next.
    /// Their window copies are then timed when they arrive.
    pub(super) fn settle_window_click(&mut self) {
        self.finish_window_moves();
        while self.feed.sens.clicks.waiting.take().is_some() {
            self.drain_raw(WindowMoves::Drained);
        }
    }

    /// The message queue is empty: a click the window should have had by now is not coming.
    pub(super) fn expire_window_click(&mut self) {
        self.finish_window_moves();
        while let Some((_, _, qpc)) = self.feed.sens.clicks.waiting
            && self.feed.qpc.ms_between(qpc, rawinput::qpc_now()) > CLICK_WAIT_MS
        {
            self.feed.sens.clicks.waiting = None;
            self.drain_raw(WindowMoves::Drained);
        }
    }

    pub(super) fn input_path(&self) -> probe::Path {
        if self.feed.raw.is_some() { probe::Path::Raw } else { probe::Path::Winit }
    }

    /// An event winit reported: stamped with the clock now (winit gives no time), or with the raw thread's stamp for a
    /// mouse button. A move the window delivers before a waiting click happened before it.
    pub(super) fn winit_event(&mut self, kind: InputKind) {
        if matches!(kind, InputKind::Move { .. }) && self.screen != PlayPhase::Play && !self.pause.flow.waiting() {
            return;
        }
        let now = self.map_time();
        let stamp = match kind {
            InputKind::Button { button: Button::MouseLeft | Button::MouseRight, .. } =>
                self.feed.sens.clicks.arrived.map(|qpc| (qpc, probe::Path::Raw)),
            InputKind::Move { .. } => self.window_move_stamp().map(|qpc| (qpc, probe::Path::Winit)),
            _ => None,
        };
        let (time_ms, stamp_qpc, path) = match stamp {
            Some((qpc, source)) => (self.stamp_time(qpc), qpc, source),
            None => (self.waiting_click_time().map_or(now, |click| now.min(click)), rawinput::qpc_now(), probe::Path::Winit),
        };
        let ev = TimedInput { time_ms, kind, stamp_qpc };
        self.feed_from(&[ev], path);
        if matches!(stamp, Some((_, probe::Path::Winit))) {
            // Resume the raw keys behind this move without waiting for another window event.
            self.drain_input();
        }
    }

    /// A hit key was rebound (the settings opened during play): the button that was held on the old key never gets its release, so both
    /// hit buttons start released, also across a resume. A key held on the new binding is pressed again to count.
    pub(crate) fn release_hit_buttons(&mut self) {
        if matches!(self.resume.hud_button, Some(Button::Z | Button::X)) {
            self.resume.hud_button = None;
        }
        let t = if self.feed.feeder.fed_to().is_finite() { self.feed.feeder.fed_to() } else { self.map_time() };
        let running = !self.pause.flow.paused() && self.play && self.watch.replay.is_none();
        let was = if running { self.feed.feeder.release_hit_buttons(Some(self.judge.as_mut()), &mut self.input) } else { self.feed.feeder.release_hit_buttons(None, &mut self.input) };
        if was {
            let counting = self.pf.keys_counting(t, self.judge.score_completed());
            // one change of the counter at a time: one call per hit button
            self.key_overlay.observe_counting(&self.input, t, counting);
            self.key_overlay.observe_counting(&self.input, t, counting);
        }
    }

    /// Whether high precision mouse (lazer's relative mode) should be in force now: the raw thread runs for
    /// this play (or, off Windows, winit's relative motion stands in for it), no replay is being watched,
    /// and the retained setting is on. Read live (the toggle takes effect at once, both ways; with no
    /// relative source the winit route stands however the setting reads). On Windows `relative_motion`
    /// is never set, so this is the old value there, word for word.
    // lazer: osu-framework/osu.Framework/Input/Handlers/Mouse/MouseHandler.cs MouseHandler.UseRelativeMode
    pub(crate) fn raw_mode_active(&self) -> bool {
        (self.feed.sens.raw_thread_active || self.feed.sens.os.relative_motion) && self.watch.replay.is_none() && crate::settings::raw_input()
    }

    /// One winit `DeviceEvent::MouseMotion` report off Windows (Linux and macOS), in play or the resume
    /// overlay: the delta, multiplied by the window's scale factor (lazer's SDL3 window does `xrel * Scale`),
    /// accumulates through the shared [`crate::input_modes::SensitivityCursor`] at the retained sensitivity,
    /// seeded and exit/re-entry-judged by the last absolute `CursorMoved` sample — the same maths and the
    /// same confine semantics as a Windows raw report (`sens_move`). While the `Never` exit is latched and no
    /// fresh absolute sample has arrived since (the OS cursor may still be the locked one), the delta is
    /// dropped: outside deltas accumulate nothing, as on Windows. Stamped when the window handles it, like
    /// every winit event (there is no input thread here); the delta itself is the device's own count, never
    /// a difference of absolute samples.
    #[cfg(not(windows))]
    pub(crate) fn winit_relative_motion(&mut self, delta: (f64, f64)) {
        let scale = self.window.as_ref().map_or(1.0, |w| winit_relative_scale(w));
        self.winit_relative_motion_scaled(delta, scale);
    }

    /// The winit relative-motion path with an explicit window scale (`1` when no window is attached in tests).
    #[cfg(not(windows))]
    pub(crate) fn winit_relative_motion_scaled(&mut self, delta: (f64, f64), scale: f32) {
        self.sync_raw_mode();
        if !self.feed.sens.relative || self.watch.replay.is_some() || !self.feed.sens.os.seen {
            return;
        }
        if self.screen != PlayPhase::Play && !self.pause.flow.waiting() {
            return;
        }
        if self.feed.sens.cursor.exited_window() && self.feed.sens.os.generation == self.feed.sens.os.exit_generation {
            return;
        }
        let was_exited = self.feed.sens.cursor.exited_window();
        let d = Some(crate::input_modes::winit_relative_delta(delta, scale));
        let before = self.feed.sens.cursor.virtual_position();
        let shown = self.sens_move(self.feed.sens.os.position, d);
        if self.checks.mouse.active() {
            self.checks.mouse.record(d, before, shown, rawinput::qpc_now());
        }
        if !was_exited && self.feed.sens.cursor.exited_window() {
            self.feed.sens.os.exit_generation = self.feed.sens.os.generation;
        }
        let Some(r) = self.renderer.as_ref() else { return };
        let cursor = r.screen_to_playfield(osu_render::window_to_view(shown));
        self.winit_event(InputKind::Move { cursor });
    }

    /// A fresh absolute sample while the Linux `Never` exit is latched (see the `CursorMoved` arm):
    /// fed as a zero-delta relative report, so an outside sample stands absolutely and an inside one
    /// reseeds the accumulated cursor — the Windows raw route while exited, from winit's samples.
    #[cfg(not(windows))]
    pub(crate) fn winit_absolute_while_exited(&mut self, os: [f32; 2]) {
        let shown = self.sens_move(os, Some([0.0, 0.0]));
        let Some(r) = self.renderer.as_ref() else { return };
        let cursor = r.screen_to_playfield(osu_render::window_to_view(shown));
        self.winit_event(InputKind::Move { cursor });
    }

    /// Brings the mode in force (`sens.relative`, which the cursor routing reads) in line with
    /// [`App::raw_mode_active`] whenever the retained setting toggled. A flip forgets the virtual cursor:
    /// turning on reseeds from the next report's OS sample (lazer's `absolutePositionReceived` gate),
    /// turning off hands the cursor back to the OS position absolutely (with the host handoff first, when
    /// one is owed). Held buttons are untouched — no synthetic press or release is fed — so a button held
    /// across the toggle stays held in `input`, and its real release lands from whichever source owns the
    /// mouse afterwards; the keyboard hit buttons never change route (the raw thread owns their stamps).
    // lazer: osu-framework/osu.Framework/Input/Handlers/Mouse/MouseHandler.cs MouseHandler.updateRelativeMode
    pub(crate) fn sync_raw_mode(&mut self) {
        let wanted = self.raw_mode_active();
        if wanted != self.feed.sens.relative {
            if !wanted {
                self.hand_off_relative_cursor();
            }
            self.feed.sens.relative = wanted;
            self.feed.sens.clicks = WindowClicks::default();
            self.feed.sens.cursor.reset();
        }
    }

    /// The host-cursor handoff owed when leaving focused relative play (see `hand_off_relative_cursor`):
    /// relative mode in force, in play or the resume overlay, window focused, the play's cursor hidden, the
    /// last report a relative mouse one (an absolute pen report's position is the pen's own and never warps),
    /// and a virtual position stored. `None` otherwise — a focus-loss pause, a visible-cursor replay, the
    /// OS-driven pause menu itself and high precision off never warp.
    // lazer: osu-framework/osu.Framework/Input/Handlers/Mouse/MouseHandler.cs MouseHandler.transferLastPositionToHostCursor
    pub(crate) fn relative_handoff_pending(&self) -> Option<[f32; 2]> {
        if self.feed.sens.relative
            && self.feed.sens.focused
            && self.hides_cursor()
            && (self.screen == PlayPhase::Play || self.pause.flow.waiting())
            && self.feed.sens.cursor.last_was_relative()
        {
            self.feed.sens.cursor.virtual_position()
        } else {
            None
        }
    }

    /// Hands the last virtual position to the physical cursor before the virtual one is cleared, releasing
    /// the cursor clip first so the warp is not clipped back to the window edge. Returns the handed-off
    /// position when one was owed — also with no window attached, so tests can observe the decision; the
    /// warp itself needs the window. The caller clears the virtual cursor after (pause, fail, results).
    pub(crate) fn hand_off_relative_cursor(&mut self) -> Option<[f32; 2]> {
        let pos = self.relative_handoff_pending()?;
        crate::input_modes::release_cursor_clip_now();
        if let Some(hwnd) = self.window.as_ref().and_then(|w| crate::rawinput::window_id(w)) {
            crate::input_modes::warp_cursor_to_client(hwnd, pos, self.sens_bounds());
        }
        Some(pos)
    }

    /// The client size the virtual cursor is kept in, in surface pixels (the raw thread's client samples and
    /// deltas; `window_to_view` translates surface pixels into the view afterwards, so clamping to the view
    /// size here would squash it into a view-sized corner of the surface).
    pub(crate) fn sens_bounds(&self) -> Option<[f32; 2]> {
        self.renderer.as_ref().map(|r| {
            let (w, h) = r.surface_size();
            [w as f32, h as f32]
        })
    }

    /// Whether the user's confine setting grabs the OS cursor in this state (focus aside: the clip itself is
    /// the window owner's; the virtual-cursor clamp semantics only care whether confinement would hold).
    fn sens_confined(&mut self) -> bool {
        let state = self.local_user_playing_state();
        crate::input_modes::confine_grab_wanted(
            crate::input_modes::OsuConfineMouseMode::from_index(crate::settings::confine_mouse_mode()),
            state,
            crate::settings::display_mode(),
            true,
        )
    }

    /// Whether the physical OS cursor must be locked to the window for this play now (lazer's SDL relative
    /// mode, see [`crate::input_modes::relative_lock_wanted`]): relative play or the resume overlay over the
    /// user's confine setting, which `Game::sync_input_modes` ORs in. With Confine `Never` the lock releases
    /// the moment the virtual cursor pushes out, so the user can always leave; it only stops the physical
    /// cursor (faster than the virtual one below 1x) escaping while the drawn cursor is still inside — a
    /// click landing on another window — and at 1.00x it is what keeps the hidden OS cursor on the raw path
    /// the virtual cursor accumulates from. Recomputed every settle, so a pause, an overlay, the end of the
    /// play or a focus loss drops it.
    pub(crate) fn relative_cursor_lock_wanted(&self, focused: bool) -> bool {
        crate::input_modes::relative_lock_wanted(
            self.raw_mode_active() && self.hides_cursor(),
            (self.screen == PlayPhase::Play && !self.pause.flow.paused()) || self.pause.flow.waiting(),
            focused,
            self.feed.sens.cursor.exited_window(),
            self.feed.sens.cursor.last_was_relative(),
        )
    }

    /// Whether a raw mouse-button report at client position `os` is let through on the high-precision route
    /// (the drain drops raw mouse copies before this gate while high precision is off, where winit's
    /// window-routed buttons — captured drags included — own the mouse; keyboard Z/X never reach the gate's
    /// refusal). A press whose physical cursor is outside the client area (the title bar, the borders, past
    /// an edge after the `Never` exit) is refused — lazer's `UserInputManager` outside rule — and leaves
    /// `pointer` alone in the drain. Releases always pass, so a button held from inside lands its release
    /// wherever the cursor has wandered; their judge-side state is unchanged. A press after an absolute
    /// (tablet) report keeps the tablet route, as before.
    // lazer: osu-framework/osu.Framework/Input/UserInputManager.cs UserInputManager.HandleInputStateChange
    pub(crate) fn raw_mouse_scope_accepted(&mut self, button: Button, down: bool, os: [f32; 2]) -> bool {
        self.sync_raw_mode();
        if !matches!(button, Button::MouseLeft | Button::MouseRight) {
            return true;
        }
        !(down
            && crate::input_modes::mouse_press_outside_ignored(os, self.sens_bounds(), self.feed.sens.relative, self.feed.sens.cursor.last_was_relative(), true))
    }

    /// The drawn cursor (playfield pixels: `input.cursor` in play, the resume overlay's local cursor while
    /// `resume_wait`, which never overwrites the frozen gameplay cursor) as a point in window surface pixels
    /// under the renderer's layout now — after a resize, the place in the new window the cursor is drawn at.
    fn sens_drawn_surface_position(&self) -> Option<[f32; 2]> {
        let r = self.renderer.as_ref()?;
        if !self.input.mouse_seen {
            return None;
        }
        let drawn = if self.pause.flow.waiting() { self.resume.cursor.unwrap_or(self.input.cursor) } else { self.input.cursor };
        let view = r.playfield_to_screen(drawn);
        let origin = osu_render::view_state().view.map(|v| [v[0], v[1]]).unwrap_or([0.0, 0.0]);
        Some([view[0] + origin[0], view[1] + origin[1]])
    }

    /// Rebases the virtual cursor onto the drawn cursor when the window size changed since the last report:
    /// the stored position was kept in the old window's pixels, and a stationary tap (or the next movement)
    /// must continue from where the cursor is drawn — `input.cursor` never changed across the resize —
    /// never from the hidden physical cursor's sample, which reseeding would judge at a different place
    /// than the drawn one. Only a relative mouse's seeded position (or its `Never` exit, whose latch the
    /// rebase preserves) rebases; anything else, an absolute pen included, forgets to the OS sample. `pointer` follows at once, so every
    /// window-space hit-test judges the drawn place from the resize on. Returns whether it rebased.
    pub(crate) fn sens_rebase_if_bounds_changed(&mut self, bounds: Option<[f32; 2]>, confined: bool) -> bool {
        if !self.feed.sens.relative || !self.feed.sens.cursor.bounds_changed(bounds) {
            if !self.feed.sens.relative {
                self.feed.sens.cursor.note_bounds(bounds);
            }
            return false;
        }
        // An absolute pen never rebases: its position is the OS cursor's own, so forgetting the stored one
        // lets a tap before the pen moves again judge at its fresh OS sample.
        if !self.feed.sens.cursor.last_was_relative() || (self.feed.sens.cursor.virtual_position().is_none() && !self.feed.sens.cursor.exited_window()) {
            self.feed.sens.cursor.note_bounds(bounds);
            return false;
        }
        let Some(pos) = self.sens_drawn_surface_position() else {
            self.feed.sens.cursor.note_bounds(bounds);
            return false;
        };
        let pos = if confined { crate::input_modes::clamp_cursor_to_window(pos, bounds) } else { pos };
        self.feed.sens.cursor.rebase(pos, bounds);
        self.pointer = osu_render::window_to_view(pos);
        true
    }

    /// The resize entry point's rebase (see [`App::sens_rebase_if_bounds_changed`]): the window's own size
    /// just changed, so a seeded virtual cursor rebases onto the drawn cursor at the new geometry before
    /// any stationary tap can judge elsewhere.
    pub(crate) fn sens_rebase_for_resize(&mut self, bounds: Option<[f32; 2]>) {
        self.sync_raw_mode();
        let confined = self.feed.sens.relative && self.sens_confined();
        self.sens_rebase_if_bounds_changed(bounds, confined);
    }

    /// The pointer carried over from the screen before this play (song select, the loader), in view pixels
    /// like [`App::pointer`]: the hub's pointer, which the window owner records on every `CursorMoved` on
    /// whatever screen is up. In raw surface pixels while the overlays are unscaled (the hub's space then),
    /// so the view origin comes back off. `None` until a move crossed the window (`[-1, -1]`).
    fn carried_view_pointer(&self) -> Option<[f32; 2]> {
        let p = crate::hub::with(|h| h.pointer);
        if p == [-1.0, -1.0] || p == [0.0, 0.0] {
            return None;
        }
        if crate::scaling::overlays_unscaled() {
            let origin = osu_render::view_state().view.map(|v| [v[0], v[1]]).unwrap_or([0.0, 0.0]);
            Some([p[0] - origin[0], p[1] - origin[1]])
        } else {
            Some(p)
        }
    }

    /// Seeds a live play's cursor before its first pass, where the mouse already is: this play's own tracked
    /// pointer if a move reached it, else the pointer carried over from song select and the loader (the
    /// moves made there went to those screens, and a new play has seen none of them — seeding from its own
    /// pointer alone left the cursor at the playfield centre until the play's first move landed and it
    /// jumped to the mouse), else the playfield centre when no pointer has been seen at all. Only until a
    /// real move arrives (`mouse_seen` gates it).
    // lazer: osu-framework/osu.Framework/Input/Handlers/Mouse/MouseHandler.cs (the mouse position persists
    /// across screens; `absolutePositionReceived` stays set once a move arrived), osu.Game/Screens/Play/
    /// Player.cs (the gameplay cursor starts at that position)
    pub(crate) fn seed_live_cursor(&mut self) {
        if self.input.mouse_seen || !self.play || self.args.auto || self.screen != PlayPhase::Play {
            return;
        }
        if self.pointer == [0.0, 0.0]
            && let Some(p) = self.carried_view_pointer()
        {
            self.pointer = p;
        }
        let at = match self.renderer.as_ref() {
            Some(r) if self.pointer != [0.0, 0.0] => r.screen_to_playfield(self.pointer),
            _ => crate::cursor::CENTRE,
        };
        self.input.seed_pointer(at);
    }

    /// One raw movement report's cursor in window (surface) pixels. In relative mode `pointer` follows the
    /// returned virtual cursor, so every window-space hit-test (Skip, hold-to-quit, the resume target, the
    /// HUD hold frame) judges where the play's cursor is drawn; with high precision off the raw relative
    /// reports never reach here (winit owns the mouse) and an absolute report passes through as the OS sample.
    // lazer: osu-framework/osu.Framework/Input/Handlers/Mouse/MouseHandler.cs MouseHandler.HandleMouseMoveRelative / HandleMouseMove
    pub(crate) fn sens_move(&mut self, os: [f32; 2], delta: Option<[f32; 2]>) -> [f32; 2] {
        self.sync_raw_mode();
        let engaged = self.feed.sens.relative;
        let confined = engaged && self.sens_confined();
        let bounds = self.sens_bounds();
        self.sens_rebase_if_bounds_changed(bounds, confined);
        let was_exited = self.feed.sens.cursor.exited_window();
        let v = self.feed.sens.cursor.apply(os, delta, crate::settings::cursor_sensitivity(), engaged, bounds, confined);
        if engaged {
            self.pointer = osu_render::window_to_view(v);
        }
        // The relative-mode exit hands its scaled outside position to the host cursor (lazer's
        // `transferLastPositionToHostCursor`), so the physical cursor continues from where the drawn one
        // left the window — the clip (the confine setting's, or the relative lock's) comes off first, or
        // it would clip the warp back to the edge.
        let became_exited = !was_exited && self.feed.sens.cursor.exited_window();
        let in_relative_play = (self.screen == PlayPhase::Play && !self.pause.flow.paused()) || self.pause.flow.waiting();
        if crate::input_modes::exit_handoff_wanted(became_exited, delta.is_some(), in_relative_play, self.feed.sens.focused, self.hides_cursor()) {
            crate::input_modes::release_cursor_clip_now();
            if let Some(hwnd) = self.window.as_ref().and_then(|w| crate::rawinput::window_id(w)) {
                crate::input_modes::warp_cursor_to_client(hwnd, v, bounds);
            }
        }
        v
    }

    /// The cursor a button report judges at, in window pixels: the virtual position the movements reached
    /// (a keyboard press carries the OS position but no movement of its own; a mouse press's own move arrived
    /// just before it in the queue). A bounds change since the last report rebases the virtual position onto
    /// the drawn cursor first (see `sens_rebase_if_bounds_changed`), so a stationary tap right after a
    /// resize judges where the cursor is drawn, not at the hidden physical cursor's sample.
    pub(crate) fn sens_current(&mut self, os: [f32; 2]) -> [f32; 2] {
        self.sync_raw_mode();
        let engaged = self.feed.sens.relative;
        let bounds = self.sens_bounds();
        let confined = engaged && self.sens_confined();
        self.sens_rebase_if_bounds_changed(bounds, confined);
        let v = self.feed.sens.cursor.current_or(os, engaged, bounds);
        if engaged {
            self.pointer = osu_render::window_to_view(v);
        }
        v
    }

    /// Takes every event the raw input thread has queued and judges it at its own time, in order. Ownership:
    /// the keyboard hit buttons are always judged from here (their stamps are the thread's reason to run);
    /// mouse buttons and relative moves are judged from here only while high precision mouse is in force —
    /// with it off, winit's window-routed mouse moves and buttons own the mouse (`CursorMoved` /
    /// `handle_winit_mouse_input`), including captured drags, and a raw button only gives the window's copy its
    /// time (see [`WindowClicks`]): what comes after it stays queued until that copy arrives. Absolute tablet reports are unscaled
    /// when high precision is on.
    pub(super) fn drain_input(&mut self) {
        self.drain_raw(WindowMoves::AwaitPosition);
    }

    fn drain_raw(&mut self, moves: WindowMoves) {
        // Before the raw-less early return: a high-precision toggle takes effect here, at the top of every
        // drain, with or without a raw thread.
        self.sync_raw_mode();
        if crate::settings::take_hit_keys_rebound() {
            self.release_hit_buttons();
        }
        let Some(raw) = self.feed.raw.as_mut() else { return };
        if raw.is_empty() {
            return;
        }
        let mut events = std::mem::take(&mut self.feed.events);
        // At most DRAIN_BATCH entries per round, and a button can add two (its position, then itself), so the buffer
        // never grows; a longer queue is fed in several rounds, in order.
        let mut remaining = match moves {
            WindowMoves::Coalesced(count) => count,
            _ => usize::MAX,
        };
        let mut done = false;
        while !done {
            events.clear();
            while events.len() + 2 <= DRAIN_BATCH {
                if remaining == 0 || self.feed.sens.clicks.waiting.is_some() || self.feed.sens.clicks.motion.is_some() {
                    done = true;
                    break;
                }
                let Some(e) = self.feed.raw.as_mut().and_then(RawInput::pop) else {
                    done = true;
                    break;
                };
                remaining -= 1;
                let time_ms = self.timing.offsets.map_time(self.clock.now_ms_at(self.feed.qpc.instant_of(e.qpc)), self.rate);
                let in_play_or_resume = self.screen == PlayPhase::Play || self.pause.flow.waiting();
                let kind = match e.kind {
                    RawKind::Button { button, down, client } => {
                        let os = [client[0] as f32, client[1] as f32];
                        let is_mouse = matches!(button, Button::MouseLeft | Button::MouseRight);
                        // Raw input carries physical buttons; Windows swaps only window messages for a left-handed
                        // mouse, so map to the logical button on both mouse routes (high precision on and off).
                        let button = if is_mouse { rawinput::logical_button(button) } else { button };
                        // With high precision off the mouse buttons are winit's (see above); judging a raw copy
                        // here would double every press. Keep raw keyboard timing in either mode.
                        if is_mouse && !self.feed.sens.relative {
                            if self.window_click_expected(button, down, os) {
                                self.feed.sens.clicks.waiting = Some((button, down, e.qpc));
                            }
                            continue;
                        }
                        // The notification panel blocks the play's input, hit keys and mouse alike:
                        // a click it took must not reach the judge or the resume target below it.
                        // Feed real releases to clear any holds that started before the panel opened.
                        if down && crate::updater::panel_visible() {
                            continue;
                        }
                        // A press registered outside the client area (title bar, borders, past an edge on
                        // the `Never` exit) never reaches the judge, and leaves `pointer` alone; releases
                        // always pass, and Z/X are keyboard buttons, never gated (see
                        // `raw_mouse_scope_accepted`). The raw thread queued this press's own movement
                        // report just before it, so the route classification it set is this press's.
                        if is_mouse && !self.raw_mouse_scope_accepted(button, down, os) {
                            continue;
                        }
                        // Under high precision mouse the press judges at the virtual cursor (and `pointer`
                        // follows it first, so the hold-to-quit hit-test below judges where the cursor is
                        // drawn); an absolute report's position stands as sampled.
                        // High precision off: the window owns the cursor, so a key press (the only raw
                        // button that reaches here then) moves nothing and judges at the last
                        // window-routed position, as on main — its OS sample may lie on the title bar
                        // or the desktop, where the window never routed the cursor.
                        let shown = (in_play_or_resume && self.feed.sens.relative).then(|| self.sens_current(os));
                        if is_mouse && down {
                            let window_point = shown.unwrap_or(os);
                            let overlay_point = if crate::scaling::overlays_unscaled() {
                                window_point
                            } else {
                                osu_render::window_to_view(window_point)
                            };
                            if crate::lazer_volume::press_over_present(overlay_point) {
                                continue;
                            }
                        }
                        if hold_mouse_event(self.lazer_hud.as_ref(), self.screen == PlayPhase::Play, self.pointer, &mut self.holds.pause, &mut self.holds.mouse, (self.input.mouse_left, self.input.mouse_right), self.start.elapsed().as_secs_f64() * 1000.0, button, down) {
                            continue;
                        }
                        // Relative play judges at the virtual cursor. With winit owning the mouse, keep the
                        // last window-routed position, even if a key was pressed over the desktop.
                        if let Some(shown) = shown && let Some(r) = self.renderer.as_ref() {
                            let cursor = r.screen_to_playfield(osu_render::window_to_view(shown));
                            events.push(TimedInput { time_ms, kind: InputKind::Move { cursor }, stamp_qpc: e.qpc });
                        }
                        InputKind::Button { button, down }
                    }
                    // The menus use winit's pointer; only the play and resume overlay judge the cursor from here.
                    RawKind::Move { client, delta } if !in_play_or_resume || !self.feed.sens.relative => {
                        // lazer: MouseHandler queues moves independently of the draw thread.
                        // Wait for the window's authoritative position before a later key.
                        // The raw thread also emits a zero-delta position for a click alone.
                        if matches!(moves, WindowMoves::AwaitPosition) && !self.feed.sens.relative && delta != Some([0, 0])
                            && (!self.feed.sens.os.seen || client != self.feed.sens.os.position)
                            && self.window_report_expected()
                            && !crate::input_modes::cursor_outside_window(client, self.sens_bounds())
                        {
                            self.feed.sens.clicks.motion = Some((e.qpc, client));
                        }
                        continue;
                    }
                    RawKind::Move { client, delta } => {
                        let prev_pointer = self.pointer;
                        let d = delta.map(|d| [d[0] as f32, d[1] as f32]);
                        let before = self.feed.sens.cursor.virtual_position();
                        let shown = self.sens_move(client, d);
                        self.checks.mouse.record(d, before, shown, e.qpc);
                        let Some(r) = self.renderer.as_ref() else { continue };
                        let cursor = r.screen_to_playfield(osu_render::window_to_view(shown));
                        if crate::motion_early_redraw::enabled()
                            && self.pointer != prev_pointer
                        {
                            let eligible = self.early_redraw_eligible(self.args.active_cap());
                            if eligible && crate::motion_early_redraw::adaptive() {
                                self.pace.early_redraw.observe_report(self.feed.qpc.instant_of(e.qpc));
                            }
                            self.pace.early_redraw.note_raw_motion(eligible);
                        }
                        InputKind::Move { cursor }
                    }
                };
                events.push(TimedInput { time_ms, kind, stamp_qpc: e.qpc });
            }
            self.feed_events(&events);
        }
        self.feed.events = events;
    }

    /// Whether a button press confirms the resume target: only clicks no overlay took. While the
    /// Notifications panel shows it owns the screen's presses — the window route consumes their winit
    /// copies already, but the raw thread's copies arrive at `feed_events`, so the target itself must
    /// refuse while the panel is up.
    pub(super) fn resume_button_confirmed(&mut self, button: Button, down: bool) -> bool {
        if crate::updater::panel_visible() {
            return false;
        }
        if let Some(m) = self.overlays.menus.as_mut() {
            return m.resume_button(button, down, self.feed.mouse_buttons);
        }
        let held = match button {
            Button::Z => self.input.z,
            Button::X => self.input.x,
            Button::MouseLeft => self.input.mouse_left || !self.feed.mouse_buttons,
            Button::MouseRight => self.input.mouse_right || !self.feed.mouse_buttons,
        };
        down && !held && self.renderer.as_ref().is_some_and(|r| {
            let (w, h) = r.size();
            let v = crate::screens::View::new(w as f32, h as f32);
            crate::screens::resume_hit(&v, r.playfield_to_screen(self.input.cursor), self.pointer)
        })
    }

    pub(super) fn pointer_in_client_area(&self) -> bool {
        let [x, y] = self.pointer;
        if x < 0.0 || y < 0.0 {
            return false;
        }
        self.renderer.as_ref().is_none_or(|r| {
            let (w, h) = r.size();
            x < w as f32 && y < h as f32
        })
    }

    /// A view-space point (`self.pointer`) as the excluded overlays' hit-tests read it: the raw surface
    /// point while overlays are unscaled, the view point otherwise — the same space the hub pointer and
    /// [`crate::lazer_volume::press_over_present`] use.
    pub(super) fn overlay_point(&self, view_point: [f32; 2]) -> [f32; 2] {
        if crate::scaling::overlays_unscaled() {
            let origin = osu_render::view_state().view.map(|v| [v[0], v[1]]).unwrap_or([0.0, 0.0]);
            [view_point[0] + origin[0], view_point[1] + origin[1]]
        } else {
            view_point
        }
    }

    /// The drawn cursor in hub-pointer space while relative play (or the resume overlay) owns the
    /// pointer: the window owner's overlays (volume, notifications, toolbar) hit-test where the play's
    /// cursor is drawn, not where the locked physical cursor sits. `None` on every other route, where
    /// the OS pointer stands.
    /// [`App::drawn_hub_pointer`] with the raw queue drained first, so the window owner routes an event
    /// to the overlays at the cursor as drawn at that event, not at the last frame's.
    pub(crate) fn drawn_pointer_now(&mut self) -> Option<[f32; 2]> {
        self.drain_input();
        self.drawn_hub_pointer()
    }

    pub(crate) fn drawn_hub_pointer(&self) -> Option<[f32; 2]> {
        let in_relative_play = (self.screen == PlayPhase::Play && !self.pause.flow.paused()) || self.pause.flow.waiting();
        (self.feed.sens.relative && in_relative_play).then(|| self.overlay_point(self.pointer))
    }

    /// Whether the replay settings drawer (or its cog button) takes a click at `p` (window
    /// pixels): the drawer's own overlap test, so a click on the drawer never also seeks the
    /// timeline under it.
    pub(super) fn drawer_takes_click(&self, p: [f32; 2]) -> bool {
        self.watch.menus.as_ref().is_some_and(|m| m.contains(p))
    }

    pub(super) fn handle_winit_mouse_input(&mut self, button: MouseButton, down: bool, raw_mouse_active: bool) {
        let Some(which) = window_button(button) else { return };
        // With high precision on, the window route hit-tests the volume overlay at the hub (physical)
        // pointer, which relative mode has locked away from the drawn cursor — so its copy of a click
        // over the overlay can still arrive here. Consume it at the drawn cursor instead: a click the
        // overlay took never reaches Skip, the pause menus or the results back button below.
        if down && (raw_mouse_active || self.feed.sens.relative) && crate::lazer_volume::press_over_present(self.overlay_point(self.pointer)) {
            return;
        }
        if which == Button::MouseLeft && down {
            if self.resume.left_down_balance > 0
                && self.resume.left_down_at.is_some_and(|at| at.elapsed() > std::time::Duration::from_millis(250))
            {
                self.resume.left_down_balance = 0;
                self.resume.left_down_at = None;
            }
            if raw_mouse_active && self.pause.flow.waiting() {
                self.resume.left_down_balance -= 1;
                if self.resume.left_down_balance <= 0 {
                    self.resume.left_down_at = None;
                }
            } else if self.resume.left_down_balance > 0 {
                self.resume.left_down_balance -= 1;
                if self.resume.left_down_balance <= 0 {
                    self.resume.left_down_at = None;
                }
                return;
            }
        }
        if let Some(m) = self.watch.menus.as_mut() {
            m.mouse_button(
                match button {
                    MouseButton::Left => osu_ui::MouseButton::Left,
                    MouseButton::Right => osu_ui::MouseButton::Right,
                    _ => osu_ui::MouseButton::Middle,
                },
                down,
            );
        }
        if down && which == Button::MouseLeft && self.screen == PlayPhase::Pause
            && let Some(size) = self.renderer.as_ref().map(|r| r.size())
            && self.click_adjustment(size)
        {
            return;
        }
        let lazer_up = self.lazer_overlay_up();
        if lazer_up && !self.pause.flow.waiting() && let Some(m) = self.overlays.menus.as_mut() {
            m.mouse_button(
                match button {
                    MouseButton::Left => osu_ui::MouseButton::Left,
                    MouseButton::Right => osu_ui::MouseButton::Right,
                    _ => osu_ui::MouseButton::Middle,
                },
                down,
            );
        }
        // The button state follows the hardware on every screen (a release while a menu is up must not be
        // lost). While high precision mouse is in force the raw thread reports the buttons; otherwise winit's
        // copies judge here — including a release of a button pressed before a mid-play toggle, so nothing
        // held across the toggle sticks.
        if !raw_mouse_active
            && !hold_mouse_event(self.lazer_hud.as_ref(), self.screen == PlayPhase::Play, self.pointer, &mut self.holds.pause, &mut self.holds.mouse, (self.input.mouse_left, self.input.mouse_right), self.start.elapsed().as_secs_f64() * 1000.0, which, down)
        {
            self.winit_event(InputKind::Button { button: which, down });
            if which == Button::MouseLeft && down && self.resume.left_down_balance > 0 {
                self.resume.left_down_balance -= 1;
                if self.resume.left_down_balance <= 0 {
                    self.resume.left_down_at = None;
                }
                return;
            }
        }
        // lazer: `SkipOverlay`'s button: a click on it skips the intro (the same skip as the skip key)
        if down && which == Button::MouseLeft && self.screen == PlayPhase::Play && self.lazer_hud.as_ref().is_some_and(|h| h.skip_button_hit(self.pointer)) {
            self.skip_intro();
        }
        // osu-rs practice tool: a click on the replay timeline marks seeks there (snapped to a
        // tick), unless the replay settings drawer (or its cog) takes the click: where the
        // drawer opens over the bar's right end, the drawer wins.
        if down && which == Button::MouseLeft && self.screen == PlayPhase::Play && self.watch.replay.is_some() && !self.drawer_takes_click(self.pointer) && let Some(to) = self.lazer_hud.as_ref().and_then(|h| h.timeline_seek_time(self.pointer)).or_else(|| self.pf.stable_tools.as_ref().and_then(|t| t.timeline_seek_time(self.pointer))) {
            self.seek_to(to);
        }
        if down && which == Button::MouseLeft && self.screen != PlayPhase::Play && !self.pause.flow.waiting() && !lazer_up {
            self.menu_click();
        }
    }
}

/// The window scale factor osu-framework's SDL3 window applies to mouse deltas (`Scale = drawableW / w`).
/// Wayland and macOS back the window in physical pixels while `window.scale_factor()` is the backing scale;
/// the X11 backend of SDL3 sizes its window and drawable in the same X11 pixels, so its Scale stays 1 even
/// when Xft.dpi gives winit a larger logical scale factor.
#[cfg(not(windows))]
fn winit_relative_scale(window: &winit::window::Window) -> f32 {
    use winit::raw_window_handle::{HasWindowHandle, RawWindowHandle};
    match window.window_handle().ok().map(|h| h.as_raw()) {
        Some(RawWindowHandle::Xlib(_) | RawWindowHandle::Xcb(_)) => 1.0,
        _ => window.scale_factor() as f32,
    }
}

/// The last absolute OS cursor position (winit's `CursorMoved`, window surface pixels): the seed and the
/// exit/re-entry sample of the Linux relative route (`DeviceEvent::MouseMotion`: XI2 raw motion on X11,
/// `zwp_relative_pointer_v1` on Wayland). Recorded on every platform, read only off Windows.
#[derive(Clone, Copy, Debug, Default)]
#[cfg_attr(windows, allow(dead_code))]
pub(super) struct OsCursor {
    /// Linux only: winit's `DeviceEvent::MouseMotion` is this play's relative source, standing in for the
    /// raw thread (a live play without `--no-raw-input`), behind the same setting. Always false on Windows.
    pub(super) relative_motion: bool,
    pub(super) position: [f32; 2],
    /// Whether any `CursorMoved` has been seen this play: before it the relative route has no seed.
    pub(super) seen: bool,
    /// `CursorMoved` reports seen; `exit_generation` snapshots it when the `Never` exit latches, so deltas
    /// while exited but before a fresh absolute report (the still-locked sample) are not a re-entry.
    pub(super) generation: u64,
    pub(super) exit_generation: u64,
}

impl OsCursor {
    pub(super) fn for_play(no_raw_thread_live_play: bool) -> Self {
        OsCursor { relative_motion: cfg!(not(windows)) && no_raw_thread_live_play, ..Default::default() }
    }

    pub(super) fn note(&mut self, position: [f32; 2]) {
        (self.position, self.seen, self.generation) = (position, true, self.generation.wrapping_add(1));
    }
}

impl App {
    /// Linux relative mode after the Confine `Never` exit: tracking is absolute again until re-entry (the
    /// lock has released, so `CursorMoved` samples are fresh), fed as a zero-delta relative report.
    #[cfg_attr(windows, allow(unused_variables))]
    pub(super) fn os_cursor_after_exit(&mut self, position: [f32; 2]) {
        #[cfg(not(windows))]
        if self.feed.sens.relative && self.feed.sens.os.relative_motion && self.feed.sens.cursor.exited_window() && self.play && self.watch.replay.is_none() {
            self.winit_absolute_while_exited(position);
        }
    }
}

impl Default for SensState {
    fn default() -> Self {
        SensState { cursor: Default::default(), relative: false, raw_thread_active: false, clicks: WindowClicks::default(), os: OsCursor::default(), focused: true }
    }
}

impl SensState {
    /// The mouse ownership at the load boundary. Off Windows a live play without a raw thread takes winit's
    /// relative motion instead, behind the same setting.
    pub(super) fn for_play(raw_thread: bool, live_play: bool) -> Self {
        let os = OsCursor::for_play(!raw_thread && live_play);
        SensState { relative: (raw_thread || os.relative_motion) && crate::settings::raw_input(), raw_thread_active: raw_thread, os, ..SensState::default() }
    }
}
