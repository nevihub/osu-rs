//! The executable selects its edition before settings, paths or background workers start.
//! It cannot be changed by a saved profile, command line or environment variable.
use crate::settings::{Controls, FrameLimit, Presentation, Settings};
use std::sync::OnceLock;

static PURE: OnceLock<bool> = OnceLock::new();

pub fn start_pure() {
    PURE.set(true).expect("edition already selected");
}

pub fn pure() -> bool {
    #[cfg(test)]
    if TEST_PURE.get() {
        return true;
    }
    *PURE.get_or_init(|| false)
}

#[cfg(test)]
thread_local!(static TEST_PURE: std::cell::Cell<bool> = const { std::cell::Cell::new(false) });

/// Makes the calling test's thread Pure until dropped. The process-wide choice can be made only once.
#[cfg(test)]
pub(crate) struct TestPure;

#[cfg(test)]
impl TestPure {
    pub(crate) fn start() -> Self {
        TEST_PURE.set(true);
        Self
    }
}

#[cfg(test)]
impl Drop for TestPure {
    fn drop(&mut self) {
        TEST_PURE.set(false);
    }
}

/// The window title.
pub(crate) fn title() -> &'static str {
    if pure() { "osu-pure" } else { "osu-rs" }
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
    s.replay_hit_error_readout = false;
    s.full_stats = false;
    // lazer has no fixed rates. A profile from before its list was enforced keeps the nearest choice.
    if let FrameLimit::Fps(n) = s.frame_limit {
        s.frame_limit = if n >= 1000 { FrameLimit::Unlimited } else { FrameLimit::Limit2x };
    }
    s.watch_replays = None;
    s.online_downloads = false;
    s.skin_browser = false;
    s.startup_tips = false;
    s.intro_flash = 0;
    // No public update channel exists yet. Never replace this binary with the extended build.
    s.check_updates = false;
}
