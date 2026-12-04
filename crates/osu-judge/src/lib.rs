//! Judging: turns player input into lazer-exact hit results. Headless. See AGENTS.md.
//!
//! [`Judge`] is the state machine: feed it the cursor and buttons at a time with [`Judge::update`] and it returns
//! the judgements lazer raises, in lazer's order, and keeps combo, accuracy, total score and health. [`run_replay`] plays a list of
//! replay frames through a [`Judge`] the way lazer's replay playback steps time.

pub mod golden;
mod health;
mod judge;
mod replay;
mod result;

pub use judge::{Judge, SpinnerView, FOLLOW_AREA};
pub use replay::{run_replay, run_replay_at, run_replay_observed, replay_inputs_at, ReferenceClock, ReplayFrame, ReplayOutcome, HOST_STEP_MS, SIXTY_FRAME_TIME};
pub use health::{FailInfo, HealthSetup};
pub use result::{score_multiplier, HitResult, Judgement, NestedKind, ScoreSetup, ScoreState};
