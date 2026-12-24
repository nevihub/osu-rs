//! The executable selects its edition before settings, paths or background workers start.
//! It cannot be changed by a saved profile, command line or environment variable.
use crate::settings::{Controls, Presentation, Settings};
use std::sync::OnceLock;

static PURE: OnceLock<bool> = OnceLock::new();

pub fn start_pure() {
    PURE.set(true).expect("edition already selected");
}

pub fn pure() -> bool {
    *PURE.get_or_init(|| false)
}

pub(crate) fn folder() -> &'static str {
    if pure() { "osu-rs-pure" } else { "osu-rs" }
}

/// Apply on load and live edits, before publishing the settings to other threads.
pub(crate) fn constrain(s: &mut Settings) {
    if !pure() {
        return;
    }
    s.presentation = Presentation::Lazer;
    s.controls = Controls::Lazer;
    s.stable_rules = false;
    s.fast_mode = false;
    s.show_loader = true;
    s.slider_dev = false;
    s.replay_timeline_marks = false;
    s.watch_replays = None;
    s.online_downloads = false;
    s.skin_browser = false;
    s.startup_tips = false;
    s.intro_flash = 0;
    // No public update channel exists yet. Never replace this binary with the extended build.
    s.check_updates = false;
}
