//! What a component tells the event trace: a sample it played, an overlay it showed. The trace has the shape of the oracle's `trace`
//! array (reference/golden/SCHEMA.md, "Events"); the harness (`slice.rs`) turns the entries into its JSON lines.
//!
//! A handler reports through its `HandlerCtx` (so the entry sits behind the event that caused it); code outside the input manager (a
//! screen's own update) reports through `Pending`, which the host flushes to the manager.

use crate::rng;
use osu_ui::HandlerCtx;

/// Where a component writes its trace entries.
pub trait Reporter {
    fn report(&mut self, kind: &str, event: &str, details: &[(&str, String)]);
}

impl Reporter for HandlerCtx {
    fn report(&mut self, kind: &str, event: &str, details: &[(&str, String)]) {
        HandlerCtx::report(self, kind, event, details);
    }
}

/// Entries made outside an input handler, kept until the host passes them to the input manager.
#[derive(Default)]
pub struct Pending(pub Vec<PendingEntry>);

/// One entry of `Pending`.
pub struct PendingEntry {
    pub kind: String,
    pub event: String,
    /// `(field, value)`, values formatted as JSON.
    pub details: Vec<(String, String)>,
}

impl Reporter for Pending {
    fn report(&mut self, kind: &str, event: &str, details: &[(&str, String)]) {
        self.0.push(PendingEntry { kind: kind.to_string(), event: event.to_string(), details: details.iter().map(|(k, v)| (k.to_string(), v.clone())).collect() });
    }
}

/// One `SampleChannel.Play` as the oracle's trace records it (`UiTrace.samplePlayPrefix`): the aggregate adjustments at the moment of
/// the call.
#[derive(Clone, Debug, PartialEq)]
pub struct SamplePlay {
    pub name: String,
    pub store: &'static str,
    pub volume: f64,
    pub balance: f64,
    pub frequency: f64,
    pub looping: bool,
    pub global_volume: f64,
}

impl SamplePlay {
    /// A play of a resources-store sample at full volume.
    pub fn new(name: &str) -> SamplePlay {
        SamplePlay { name: name.to_string(), store: "resources", volume: 1.0, balance: 0.0, frequency: 1.0, looping: false, global_volume: 1.0 }
    }

    pub fn report(&self, to: &mut dyn Reporter) {
        to.report(
            "sample",
            &self.name,
            &[
                ("store", format!("\"{}\"", self.store)),
                ("volume", self.volume.to_string()),
                ("balance", self.balance.to_string()),
                ("frequency", self.frequency.to_string()),
                ("looping", self.looping.to_string()),
                ("global_volume", self.global_volume.to_string()),
            ],
        );
    }
}

/// lazer: osu.Game/Screens/OsuScreen.cs OsuScreen.load `sampleExit`: the sound of leaving a screen with Back.
pub const SCREEN_BACK: &str = "UI/screen-back";

/// lazer: osu.Game/Screens/Select/SoloSongSelect.cs SoloSongSelect.load `sampleConfirmSelection`: the sound of starting a map.
pub const CONFIRM_SELECTION: &str = "SongSelect/confirm-selection";

/// lazer: osu.Game/Screens/OsuScreen.cs OsuScreen.OnExiting: `sampleExit?.Play()`. The caller has checked `ValidForResume && PlayExitSound`
/// and that this screen is the last one of the exit sequence.
pub fn screen_back() -> SamplePlay {
    SamplePlay::new(SCREEN_BACK)
}

/// lazer: osu.Game/Audio/SamplePlaybackHelper.cs SamplePlaybackHelper.PlayWithRandomPitch: `RNG.NextDouble(1 - v, 1 + v)` as the channel's
/// frequency, then Play.
pub fn play_with_random_pitch(name: &str, pitch_variation: f64, to: &mut dyn Reporter) {
    let mut p = SamplePlay::new(name);
    p.frequency = rng::next_double_range(1.0 - pitch_variation, 1.0 + pitch_variation);
    p.report(to);
}
