//! Updates like lazer's: a check on start, a download in the background, a notification, a restart into the new version.
//!
//! Headless: no window, no sound, no GPU. The UI is `osu_lazer::notification`; the glue is `osu_app::updater`. This crate holds the
//! version rules, GitHub's releases JSON, the download with its SHA-256 check, and the two ways to put an update in place (the
//! Inno Setup installer for an installed copy, a file swap for a portable one).
//!
//! lazer: osu.Game/Updater/UpdateManager.cs, osu.Desktop/Updater/VelopackUpdateManager.cs

pub mod http;
pub mod install;
pub mod release;
pub mod updater;
pub mod version;

pub use http::{describe_error, make_agent, ring_tls, user_agent, Agent, AgentConfig, Http, HttpError, UreqHttp};
pub use release::{fetch_release_notes, InstallKind, NotesStatus, Platform, Release, ReleaseNote, ReleaseNotesFetch, Stream, Update};
pub use updater::{default_work_dir, Config, Ready, Status, Updater, RELEASES_URL};
pub use version::{Version, BUILD_VERSION};
