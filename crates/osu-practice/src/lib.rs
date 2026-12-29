//! Practice tools' headless data: replay analysis, the replay stats choices over it, the replay
//! folder watcher and the CLI replay report. No window, sound or GPU: everything here reads
//! replay files and beatmap bytes and returns plain data the app draws or prints.

#![forbid(unsafe_code)]

pub mod api_mods;
pub mod practice_report;
pub mod replay_analysis;
pub mod replay_setup;
pub mod replay_source;
pub mod replay_stats;
pub mod replay_watch;
pub mod section_acc;
pub mod watch_thread;
