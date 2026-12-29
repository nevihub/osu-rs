//! Judging: turns player input into lazer-exact hit results. Headless. See AGENTS.md.
//!
//! [`Judge`] is the state machine: feed it the cursor and buttons at a time with [`Judge::update`] and it returns
//! the judgements lazer raises, in lazer's order, and keeps combo, accuracy, total score and health. A game loop whose frames
//! can be longer than lazer's frame stability allows (a stall, a song faster than 1x) calls [`Judge::update_stepped`], which runs
//! the catch-up passes lazer would; [`Judge::set_rate`] follows the speed keys. [`run_replay`] plays a list of
//! replay frames through a [`Judge`] the way lazer's replay playback steps time.

#![forbid(unsafe_code)]

pub mod golden;
mod assist;
mod events;
mod health;
mod judge;
mod replay;
mod result;

pub use assist::InputSource;
pub use events::{hit_events, HitEvent};
pub use judge::{Judge, SpinnerView, FOLLOW_AREA};
pub use replay::{playback_inputs, playback_inputs_with_hit_animations, run_recording, run_recording_with_hit_animations, run_replay, run_replay_at, run_replay_at_autopilot, run_replay_at_conditions, run_replay_at_observed, run_replay_autopilot, run_replay_conditions, run_replay_for_playback, run_replay_observed, run_replay_with_source, replay_inputs_at, ReferenceClock, ReplayFrame, ReplayOutcome, ReplayPass, ReplayPasses, ReplayStepper, HOST_STEP_MS, SIXTY_FRAME_TIME};
pub use health::{FailConditions, FailInfo, HealthSetup};
pub use result::{classic_score, score_multiplier, MAX_SCORE, HitResult, Judgement, JudgementScore, NestedKind, ScoreSetup, ScoreState};
