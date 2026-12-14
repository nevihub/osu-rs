//! Which keys a replay file's frames hold, and what the judge that plays it must do with them.
//!
//! lazer: `OsuModRelax.ApplyToPlayer`. With Relax on and no replay, `AllowGameplayInputs = false` and Relax presses
//! through the input manager (`PressHandler.HandlePress` applies a `ReplayState` to the current state), so lazers
//! `ReplayRecorder` records the synthesized presses: a lazer Relax replay's frames hold the keys the judge pressed,
//! and playback (`hasReplay && !legacyReplay`) presses nothing over them. A legacy (stable) score's frames carry no
//! presses with Relax on, so Relax presses by itself over them (`LegacyReplayPressHandler`).
//!
//! osu-rs recorded the player's raw buttons instead, so a saved Relax play could judge differently on playback.
//! Recordings osu-rs writes now hold the judge's effective buttons for a Relax play (see `play.rs`), marked below.
//! Everything unmarked — every file written before the mark, lazer's files, stable's, and the keyless JSON traces —
//! is never reinterpreted: [`source_of`] returns `None` and each caller keeps the source it chose before.

use osu_judge::InputSource;

pub use osu_practice::replay_source::{is_effective_recording, mark, source_of, EFFECTIVE_FRAMES_VERSION};

/// Puts a playback's judge on a replay's input source: the marked file's own ([`source_of`]), or, for an unmarked
/// one, exactly the choice the caller made before marked recordings existed (`replaying`).
pub fn apply(play: &mut crate::play::PlayMode, source: Option<InputSource>, replaying: bool) {
    match source {
        Some(source) => play.set_replay_source(source),
        None => play.set_replaying(replaying),
    }
}

/// A rebuilt judge (a difficulty change while watching) on the same input source the replaced one had, so a replay
/// keeps playing its recorded keys instead of falling back to live input. `source` is the replay's own mark.
pub fn reapplied(mut play: crate::play::PlayMode, source: Option<Option<InputSource>>, replaying: bool) -> crate::play::PlayMode {
    apply(&mut play, source.flatten(), replaying);
    play
}

