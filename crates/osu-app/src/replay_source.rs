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
use osu_replay::Osr;

/// The `Osr.version` of a recording whose frames hold the buttons the judge effectively pressed: one past lazer's
/// `LegacyScoreEncoder.LATEST_VERSION` (30000019), which no other writer emits. Lazers decoder reads the same fields
/// at any higher version (`LegacyScoreDecoder.Parse` gates fields on `>= 20140721` and `>= 30000001` only, and marks
/// a score legacy below `FIRST_LAZER_VERSION`, so this stays a modern score whose recorded keys are the play).
pub const EFFECTIVE_FRAMES_VERSION: i32 = 30000020;

/// Marks a recording being written: with Relax on its frames hold the synthesized presses, so the file carries
/// [`EFFECTIVE_FRAMES_VERSION`]. A play without Relax records the same buttons either way and keeps the version it
/// always had.
pub fn mark(osr: &mut Osr, relax: bool) {
    if relax {
        osr.version = EFFECTIVE_FRAMES_VERSION;
    }
}

/// Whether the file's frames hold the keys the judge pressed (only osu-rs marks this; see [`mark`]).
pub fn is_effective_recording(osr: &Osr) -> bool {
    osr.version >= EFFECTIVE_FRAMES_VERSION
}

/// The input source a marked recording plays with: [`InputSource::Replay`], whose recorded keys are used as they
/// stand. `None` for everything else, where the caller keeps its previous choice (never reinterpret an old file).
pub fn source_of(osr: &Osr) -> Option<InputSource> {
    if is_effective_recording(osr) {
        Some(InputSource::Replay)
    } else {
        None
    }
}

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

#[cfg(test)]
mod tests {
    use super::*;
    use osu_replay::{ApiMod, SoloScoreInfo, LATEST_VERSION};
    use std::collections::BTreeMap;

    fn osr(version: i32, client_version: &str) -> Osr {
        let mut osr = Osr::new("a".repeat(32).as_str(), "tester");
        osr.version = version;
        osr.info = Some(SoloScoreInfo { client_version: client_version.to_string(), ..SoloScoreInfo::default() });
        osr
    }

    #[test]
    fn only_the_marked_version_is_an_effective_recording() {
        // osu-rs files written before the mark (raw buttons) and lazer's own files share LATEST_VERSION: neither is
        // reinterpreted. The mark is the writer's version past everything lazer emits.
        assert_eq!(source_of(&osr(LATEST_VERSION, "osu-rs")), None);
        assert_eq!(source_of(&osr(LATEST_VERSION, "2026.1203.0")), None);
        assert_eq!(source_of(&osr(osu_replay::FIRST_LAZER_VERSION, "")), None);
        assert_eq!(source_of(&osr(20140721, "")), None);
        assert_eq!(source_of(&osr(EFFECTIVE_FRAMES_VERSION, "osu-rs")), Some(InputSource::Replay));
        assert!(is_effective_recording(&osr(EFFECTIVE_FRAMES_VERSION, "osu-rs")));
        assert!(!is_effective_recording(&osr(LATEST_VERSION, "osu-rs")));
    }

    #[test]
    fn marking_a_recording_changes_only_a_relax_file() {
        let mut plain = Osr::new("a".repeat(32).as_str(), "tester");
        mark(&mut plain, false);
        assert_eq!(plain.version, LATEST_VERSION);
        let mut relax = Osr::new("a".repeat(32).as_str(), "tester");
        mark(&mut relax, true);
        assert_eq!(relax.version, EFFECTIVE_FRAMES_VERSION);
        // the mark survives the file, and only it: the mods read back unchanged
        relax.info = Some(SoloScoreInfo { mods: vec![ApiMod { acronym: "RX".into(), settings: BTreeMap::new() }], ..SoloScoreInfo::default() });
        let again = Osr::decode(&relax.encode().unwrap()).unwrap();
        assert_eq!(source_of(&again), Some(InputSource::Replay));
        assert_eq!(again.info.expect("the file's info").mods[0].acronym, "RX");
    }
}
