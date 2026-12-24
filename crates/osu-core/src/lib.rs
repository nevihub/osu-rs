//! Game rules for osu!standard, with no window, sound or GPU. See AGENTS.md.
//!
//! This phase turns an `.osu` file and a set of mods into the objects osu!lazer plays
//! ([`load_playable`]). Every number follows lazer's source; the oracle files in
//! `reference/golden` check it.
#[cfg(test)]
pub(crate) fn manifest_dir() -> std::path::PathBuf {
    std::env::var_os("CARGO_MANIFEST_DIR").map_or_else(|| std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")), std::path::PathBuf::from)
}


mod approx;
mod beat_sync;
mod beatmap;
mod difficulty;
mod dotnet_random;
mod error;
mod generate;
pub mod golden;
mod legacy;
mod mods;
mod path;
mod samples;
mod song;
mod stacking;
pub mod storyboard_start;
mod text;
mod timing;
mod vec2;

pub use approx::{
    b_spline_to_bezier, b_spline_to_piecewise_linear, bezier_to_piecewise_linear, catmull_to_piecewise_linear,
    circular_arc_to_piecewise_linear, linear_to_piecewise_linear, CircularArcProperties,
};
pub use beat_sync::{nightcore_beat_samples, nightcore_events, BeatEvent, BeatSample};
pub use beatmap::{
    load_playable, HitObject, HitObjectKind, Metadata, NestedKind, PlayableBeatmap, Slider, SliderNested, Spinner,
    SpinnerTick, PLAYFIELD_SIZE, TAIL_LENIENCY,
};
pub use difficulty::{
    calculate_scale_from_circle_size, difficulty_range, difficulty_range_int, difficulty_range_of, inverse_difficulty_range,
    Difficulty, DifficultyRange, HitWindows, CLEAR_RPM_RANGE, COMPLETE_RPM_RANGE, OBJECT_RADIUS, PREEMPT_MIN, PREEMPT_RANGE,
};
pub use error::Error;
pub use legacy::BreakPeriod;
pub use dotnet_random::DotNetRandom;
pub use generate::{MirrorMod, MirrorType, RandomMod, TargetPracticeMod};
pub use mods::{fresh_seed, AccuracyChallenge, AccuracyMode, AssistMods, ClassicMod, DifficultyOverrides, FlashlightMod, InputBlock, Mods};
pub use path::{approximate_segment, PathControlPoint, PathType, SliderPath};
pub use samples::{Bank, HitSample, LookupName, LookupNames, SampleClass, SampleName, SamplePoint};
pub use song::{Md5, Rare, SongRow, SongSet};
pub use stacking::STACK_DISTANCE;
pub use text::Text;
pub use timing::{ControlPoints, DifficultyPoint, EffectPoint, TimingPoint, DEFAULT_BEAT_LENGTH};
pub use vec2::Vec2;
