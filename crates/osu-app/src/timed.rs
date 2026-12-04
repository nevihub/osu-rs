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
}

impl Default for Feeder {
    fn default() -> Self {
        Self::new()
    }
}

impl Feeder {
    pub const fn new() -> Self {
        Self { fed_to: f64::NEG_INFINITY }
    }

    /// The judge was reset or moved to another time: earlier times are fine again.
    pub fn reset(&mut self) {
        self.fed_to = f64::NEG_INFINITY;
    }

    /// The latest map time given to the judge.
    pub fn fed_to(&self) -> f64 {
        self.fed_to
    }

    /// Applies `ev` to `input` and judges it at its time (never earlier than the last time given: an event that
    /// the queue delivered a hair late is judged at the time the judge already reached). Returns the time used.
    /// A mouse button event does nothing when `mouse_buttons` is false.
    pub fn event(&mut self, judge: &mut dyn Judging, input: &mut InputFrame, ev: &TimedInput, mouse_buttons: bool) -> Option<f64> {
        let t = ev.time_ms.max(self.fed_to);
        let before = *input;
        match ev.kind {
            InputKind::Button { button, down } => {
                let slot = match button {
                    Button::Z => &mut input.z,
                    Button::X => &mut input.x,
                    Button::MouseLeft if mouse_buttons => &mut input.mouse_left,
                    Button::MouseRight if mouse_buttons => &mut input.mouse_right,
                    _ => return None,
                };
                if *slot == down {
                    return None;
                }
                *slot = down;
            }
            InputKind::Move { cursor } => {
                if input.mouse_seen && input.cursor == cursor {
                    return None;
                }
                input.cursor = cursor;
                input.mouse_seen = true;
            }
        }
        let after = *input;
        if self.fed_to.is_finite() && t - self.fed_to > STEP_GAP_MS {
            // The long way up to `t` is walked with the input as it was before the event.
            judge.input(t, &before);
        }
        judge.input(t, &after);
        self.fed_to = t;
        Some(t)
    }

    /// Gives `events` (oldest first) to the judge with [`Feeder::event`]. A burst of cursor moves less than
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
            if let Some(t) = this.event(judge, input, ev, mouse_buttons) {
                after(judge, input, ev, t);
            }
        };
        for ev in events {
            if matches!(ev.kind, InputKind::Move { .. }) {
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

    /// A frame pass at map time `t` with the current input.
    pub fn frame(&mut self, judge: &mut dyn Judging, input: &InputFrame, t: f64) {
        judge.frame(t, input);
        self.fed_to = self.fed_to.max(t);
    }
}
