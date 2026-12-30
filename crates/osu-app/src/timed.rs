//! Input events stamped with the map time they physically happened at, and the order they reach the judge in.
//!
//! The raw input thread ([`crate::rawinput`]) stamps each event when Windows reports it. The game thread turns the
//! stamps into map time and gives the events to a [`Feeder`] in time order, between its own frame passes. A frame
//! that was late (a window drag, a hitch) therefore still judges each press at its own time, not at the end of the
//! stall.

use crate::input::{InputFrame, Judging};

/// lazer's `FrameStabilityContainer` catches up in 1/60 s passes and stops stepping when the gap is within 1.2 of
/// them (`osu-judge`: `update_stepped`). A gap this long between two judge passes is stepped through.
const STEP_GAP_MS: f64 = 1000.0 / 60.0 * 1.2;

/// One of the four buttons that hit.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Button {
    Z,
    X,
    MouseLeft,
    MouseRight,
}

/// What happened.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum InputKind {
    Button { button: Button, down: bool },
    /// The cursor is here, in playfield coordinates (osu! pixels).
    Move { cursor: [f32; 2] },
}

/// An input event and the map time it happened at.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TimedInput {
    pub time_ms: f64,
    pub kind: InputKind,
    /// The `QueryPerformanceCounter` value the event was stamped at (0 for events made without a counter).
    pub stamp_qpc: i64,
}

/// Cursor moves closer together than this are judged as the last of them.
pub const MOVE_MERGE_MS: f64 = 0.5;

/// Gives input events and frames to a judge in time order.
///
/// Tracks the map time the judge was last given, so an event that arrives after a stall is first caught up to
/// under the input as it was (the judge steps in 1/60 s passes with the buttons it is handed, so handing it the new
/// state first would press up to one step early) and is then applied at its own time.
#[derive(Clone, Copy, Debug)]
pub struct Feeder {
    fed_to: f64,
    /// Buttons that were already down when the judge started again (restart, seek, resume): the judge is told
    /// they are up until the player lets go, so a held button is held, not a new press. Z, X, left, right.
    masked: [bool; 4],
    /// Gameplay buttons that were held when pausing.
    /// lazer: PassThroughInputManager.syncReleasedInputs
    held_before_pause: [bool; 4],
    /// Hit actions whose confirming resume press is blocked from the judge while any binding of that action is
    /// held (`[left, right]`). With `SimultaneousBindingMode.Unique` a second binding of the same action is not a
    /// new press until every binding is released.
    /// lazer: OsuResumeOverlay.OsuResumeOverlayInputBlocker / OsuInputManager (`SimultaneousBindingMode.Unique`)
    blocked_actions: [bool; 2],
    /// Where the two mouse buttons really are, also while they are switched off for hitting.
    mouse_hw: [bool; 2],
}

impl Default for Feeder {
    fn default() -> Self {
        Self::new()
    }
}

impl Feeder {
    pub const fn new() -> Self {
        Self {
            fed_to: f64::NEG_INFINITY,
            masked: [false; 4],
            held_before_pause: [false; 4],
            blocked_actions: [false; 2],
            mouse_hw: [false; 2],
        }
    }

    /// The judge starts again (restart, seek, a rebuilt map) while `input` has buttons down: they count as
    /// held from before, not as presses, until the player lets go of them.
    pub fn hold_through(&mut self, input: &InputFrame) {
        self.masked = [input.z, input.x, input.mouse_left, input.mouse_right];
        self.held_before_pause = [false; 4];
        self.blocked_actions = [false; 2];
    }

    /// Records which gameplay buttons are held when pausing so they stay held across resume if still held then.
    /// lazer: PassThroughInputManager.syncReleasedInputs, SliderInputManager.updateTracking
    pub fn pause(&mut self, input: &InputFrame) {
        let j = self.judged(input);
        self.held_before_pause = [j.z, j.x, j.mouse_left, j.mouse_right];
    }

    /// Resumes from pause: buttons held before pausing that are still held stay held (even if released and re-pressed
    /// while paused); buttons newly pressed while paused or confirming resume are masked until released.
    /// Syncs the judge's held state at `fed_to` immediately so a later edge at equal time sees released keys,
    /// and returns the pause-filtered input state for syncing the HUD key counter.
    /// lazer: PassThroughInputManager.syncWithParent / syncReleasedInputs
    pub fn resume_from_pause(&mut self, judge: &mut dyn Judging, input: &InputFrame) -> InputFrame {
        let down = [input.z, input.x, input.mouse_left, input.mouse_right];
        for (i, &is_down) in down.iter().enumerate() {
            self.masked[i] = is_down && !self.held_before_pause[i];
        }
        self.held_before_pause = [false; 4];
        let synced = self.judged(input);
        if self.fed_to.is_finite() {
            judge.input(self.fed_to, &synced);
        }
        synced
    }

    /// `OsuResumeOverlayInputBlocker.BlockNextPress` for the button that confirmed the resume: its hit action is
    /// blocked from the judge until every binding of that action is released (Unique bindings). An action already
    /// held before the pause is the same held press, not a new one, and is not blocked.
    pub fn block_resume_action(&mut self, button: Button) {
        let (action, bindings) = match button {
            Button::Z | Button::MouseLeft => (0, [0, 2]),
            Button::X | Button::MouseRight => (1, [1, 3]),
        };
        if bindings.iter().any(|&i| self.held_before_pause[i]) {
            return;
        }
        self.blocked_actions[action] = true;
    }

    /// A hit key was rebound: the button held on the old key never gets its release, so both hit buttons (Z and X) start released, in
    /// `input`, in what a restart or a pause was holding through, and (with `judge`, when the play is running) in the judge. Returns
    /// whether either was down.
    pub fn release_hit_buttons(&mut self, judge: Option<&mut dyn Judging>, input: &mut InputFrame) -> bool {
        let was = input.z || input.x || self.masked[0] || self.masked[1] || self.held_before_pause[0] || self.held_before_pause[1];
        input.z = false;
        input.x = false;
        self.masked[0] = false;
        self.masked[1] = false;
        self.held_before_pause[0] = false;
        self.held_before_pause[1] = false;
        if !input.mouse_left {
            self.blocked_actions[0] = false;
        }
        if !input.mouse_right {
            self.blocked_actions[1] = false;
        }
        if was
            && let Some(j) = judge
            && self.fed_to.is_finite()
        {
            let synced = self.judged(input);
            j.input(self.fed_to, &synced);
        }
        was
    }

    /// Clears `held_before_pause` and blocked confirmations (e.g. when focus is lost and held keys are forgotten).
    pub fn clear_held_before_pause(&mut self) {
        self.held_before_pause = [false; 4];
        self.blocked_actions = [false; 2];
    }

    /// Where the mouse buttons really are (left, right), whether or not they hit.
    pub fn mouse_hardware(&self) -> [bool; 2] {
        self.mouse_hw
    }

    /// `input` as the judge is to see it: the hardware state without the buttons held through a restart. A button
    /// that is up again is no longer held through.
    fn judged(&mut self, input: &InputFrame) -> InputFrame {
        let down = [input.z, input.x, input.mouse_left, input.mouse_right];
        let actions_held = [down[0] || down[2], down[1] || down[3]];
        for (blocked, &held) in self.blocked_actions.iter_mut().zip(&actions_held) {
            if *blocked && !held {
                *blocked = false;
            }
        }
        for (m, d) in self.masked.iter_mut().zip(down) {
            *m &= d;
        }
        let mut v = *input;
        v.z &= !self.masked[0];
        v.x &= !self.masked[1];
        v.mouse_left &= !self.masked[2];
        v.mouse_right &= !self.masked[3];
        if self.blocked_actions[0] {
            v.z = false;
            v.mouse_left = false;
        }
        if self.blocked_actions[1] {
            v.x = false;
            v.mouse_right = false;
        }
        v
    }

    /// The judge was reset or moved to another time: earlier times are fine again.
    pub fn reset(&mut self) {
        // The new judge already knows which buttons are held. A pause mask
        // from the previous attempt would hide those buttons until release.
        self.masked = [false; 4];
        self.fed_to = f64::NEG_INFINITY;
        self.held_before_pause = [false; 4];
        self.blocked_actions = [false; 2];
    }

    /// The latest map time given to the judge.
    pub fn fed_to(&self) -> f64 {
        self.fed_to
    }

    pub fn track_input(&mut self, input: &mut InputFrame, kind: InputKind, mouse_buttons: bool) -> bool {
        match kind {
            InputKind::Button { button, down } => {
                match button {
                    Button::MouseLeft => self.mouse_hw[0] = down,
                    Button::MouseRight => self.mouse_hw[1] = down,
                    _ => {}
                }
                let slot = match button {
                    Button::Z => &mut input.z,
                    Button::X => &mut input.x,
                    // lazer: RulesetInputManager.Handle blocks disabled downs, but
                    // still delivers the release of a previously accepted press.
                    Button::MouseLeft if mouse_buttons || !down => &mut input.mouse_left,
                    Button::MouseRight if mouse_buttons || !down => &mut input.mouse_right,
                    _ => return false,
                };
                if *slot == down {
                    return false;
                }
                *slot = down;
            }
            InputKind::Move { cursor } => {
                if input.mouse_seen && input.cursor == cursor {
                    return false;
                }
                input.cursor = cursor;
                input.mouse_seen = true;
            }
        }
        true
    }

    /// Applies `ev` to `input` and judges it at its time (never earlier than the last time given: an event that
    /// the queue delivered a hair late is judged at the time the judge already reached). Returns the time used.
    /// Disabling mouse buttons blocks new presses. Existing holds can still end.
    pub fn event(&mut self, judge: &mut dyn Judging, input: &mut InputFrame, ev: &TimedInput, mouse_buttons: bool) -> Option<f64> {
        self.event_judged(judge, input, ev, mouse_buttons).map(|(t, _)| t)
    }

    fn event_judged(&mut self, judge: &mut dyn Judging, input: &mut InputFrame, ev: &TimedInput, mouse_buttons: bool) -> Option<(f64, InputFrame)> {
        let t = ev.time_ms.max(self.fed_to);
        let before = self.judged(input);
        if !self.track_input(input, ev.kind, mouse_buttons) {
            return None;
        }
        let after = self.judged(input);
        // A press is first caught up to under the input as it was, however short the way: what runs out before `t` (a note whose
        // window ended a hair earlier) is missed before the press, whichever frame schedule the pass at `t` came from, so the
        // press goes to the note it hit and not to one that was already over. A longer way is stepped through with the same input.
        // lazer: FrameStabilityContainer.UpdateSubTree runs the passes up to the clock before an input reaches a drawable; its
        // hit policy (OsuHitObjectHitPolicy) then sees the objects that had expired by `Time.Current`.
        if self.fed_to.is_finite() && t > self.fed_to {
            // A later move or release must not decide an earlier slider part.
            // A report exactly on the part still owns that instant.
            while let Some(at) = judge.field_judge().and_then(osu_judge::Judge::next_slider_sample)
                && self.fed_to < at && at < t
            {
                judge.input(at, &before);
                self.fed_to = at;
            }
            if matches!(ev.kind, InputKind::Button { down: true, .. }) {
                judge.input(t, &before);
            } else if t - self.fed_to > STEP_GAP_MS {
                judge.catch_up_before(t, &before);
            }
        }
        judge.input(t, &after);
        self.fed_to = t;
        Some((t, after))
    }

    /// lazer: InputManager.Update processes every report before the playfield updates.
    /// Keep the report's original time for diagnostics. A held-through button is still masked.
    pub(crate) fn before_update(
        &mut self,
        judge: &mut dyn Judging,
        input: &mut InputFrame,
        events: &[TimedInput],
        mouse_buttons: bool,
        mut after: impl FnMut(&mut dyn Judging, &InputFrame, &TimedInput, f64),
    ) {
        debug_assert!(self.fed_to.is_finite());
        for ev in events {
            if self.track_input(input, ev.kind, mouse_buttons) {
                let state = self.judged(input);
                judge.before_update(self.fed_to, &state);
                after(judge, &state, ev, self.fed_to);
            }
        }
    }

    /// Gives `events` (oldest first) to the judge with [`Feeder::event`]. Pure preserves all changed positions.
    /// In the extended client a burst of cursor moves less than
    /// [`MOVE_MERGE_MS`] apart is judged as its last position (the first of the burst and every later one at least
    /// that far from the last one judged are kept), so an 8 kHz mouse does not turn a stall into thousands of passes.
    /// `after` is called for each event that changed the input, with the judge, the input after the event and the time
    /// the event was judged at.
    pub fn run(
        &mut self,
        judge: &mut dyn Judging,
        input: &mut InputFrame,
        events: &[TimedInput],
        mouse_buttons: bool,
        mut after: impl FnMut(&mut dyn Judging, &InputFrame, &TimedInput, f64),
    ) {
        let mut last_move = f64::NEG_INFINITY;
        let mut held: Option<&TimedInput> = None;
        let mut one = |this: &mut Self, judge: &mut dyn Judging, input: &mut InputFrame, ev: &TimedInput| {
            if let Some((t, judged)) = this.event_judged(judge, input, ev, mouse_buttons) {
                after(judge, &judged, ev, t);
            }
        };
        // lazer: InputManager.cs GetPendingInputs and Update apply each accepted position in order.
        let merge_moves = !crate::edition::pure();
        for ev in events {
            if merge_moves && matches!(ev.kind, InputKind::Move { .. }) {
                if ev.time_ms - last_move >= MOVE_MERGE_MS {
                    held = None;
                    last_move = ev.time_ms;
                    one(self, judge, input, ev);
                } else {
                    held = Some(ev);
                }
            } else {
                if let Some(h) = held.take() {
                    one(self, judge, input, h);
                }
                one(self, judge, input, ev);
            }
        }
        if let Some(h) = held {
            one(self, judge, input, h);
        }
    }

    /// The window still owes us the position or button change at `t`.
    pub(crate) fn frame_before(&mut self, judge: &mut dyn Judging, input: &InputFrame, t: f64) {
        if t.next_down() > self.fed_to {
            let view = self.judged(input);
            judge.catch_up_before(t, &view);
            self.fed_to = t.next_down();
        }
    }

    /// A frame pass at map time `t` with the current input.
    pub fn frame(&mut self, judge: &mut dyn Judging, input: &InputFrame, t: f64) {
        let view = self.judged(input);
        judge.frame(t, &view);
        self.fed_to = self.fed_to.max(t);
    }
}
