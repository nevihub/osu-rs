//! The play's state for the Windows-key block and the cursor confinement (`crate::input_modes`).

use super::App;

impl App {
    /// The local user's playing state now, for the Windows-key block and the cursor confinement: active play,
    /// a break or a pause, or not playing (a replay, watch mode, a passed, failed or finished play).
    // lazer: osu.Game/Screens/Play/Player.cs Player.updateGameplayState
    pub(crate) fn local_user_playing_state(&mut self) -> crate::input_modes::LocalUserPlayingState {
        let in_gameplay = self.play && !self.args.auto && self.watch.replay.is_none() && self.fail_at.is_none() && !self.over && !self.judge.is_failed();
        let in_break = self.pause.flow.paused() || self.pause.flow.waiting() || self.pf.break_for_score(self.map_time(), self.judge.score_completed());
        crate::input_modes::local_user_playing_state_of(in_gameplay, in_break)
    }
}
