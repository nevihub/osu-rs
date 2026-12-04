//! The player's input as of the latest frame. Judging reads this next phase.

/// Everything the judge needs from the player for one frame. Collected by the window loop.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct InputFrame {
    /// Latest mouse position in playfield coordinates (osu! pixels). Meaningful when `mouse_seen`.
    pub cursor: [f32; 2],
    /// True once the mouse has moved over the window; until then the auto cursor is shown.
    pub mouse_seen: bool,
    pub z: bool,
    pub x: bool,
    pub mouse_left: bool,
    pub mouse_right: bool,
}

impl InputFrame {
    /// True while any of the four hit buttons is down.
    pub fn any_button(&self) -> bool {
        self.z || self.x || self.mouse_left || self.mouse_right
    }
}

/// The place where judging plugs in. Called once per frame with the audio time and the latest input.
/// Watch mode has nothing to judge.
pub trait Judging {
    fn frame(&mut self, time_ms: f64, input: &InputFrame);
}

/// Watch mode: the game plays itself and every object counts as hit exactly on time (see `playfield`).
pub struct WatchMode;

impl Judging for WatchMode {
    fn frame(&mut self, _time_ms: f64, _input: &InputFrame) {}
}
