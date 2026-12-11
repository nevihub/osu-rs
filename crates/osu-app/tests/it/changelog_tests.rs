//! The changelog panel's unit tests. Included as `mod tests` from `src/changelog.rs` by `#[path]`, so they run in the lib
//! test binary exactly as they did inline (paths and names unchanged); the file lives outside `src/` per the bloat-budget
//! cleanup (only its `src/` lines count).

use super::*;
use osu_update::HttpError;
use std::io::Write;
use std::time::Instant;

/// The listing's texts, top to bottom.
fn test_texts() -> Vec<String> {
    with(|st| st.ui.as_ref().map_or_else(Vec::new, |ui| ui.overlay.texts(&ui.tree)))
}

/// Seeds the session cache (no network anywhere near them).
fn test_seed_cache(notes: Vec<ReleaseNote>) {
    with(|st| st.cache = Some(notes));
}

/// Seeds a running fetch over `http` (tests feed canned JSON through it).
fn test_start_fetch(http: Arc<dyn osu_update::Http>) {
    with(|st| {
        st.cache = None;
        st.fetch = Some(ReleaseNotesFetch::start(http, RELEASES_URL.to_string()));
    });
}

fn note(tag: &str, name: &str, date: &str, body: &str) -> ReleaseNote {
    ReleaseNote { version: osu_update::Version::parse(tag).unwrap(), tag: tag.to_string(), name: name.to_string(), date: date.to_string(), body: body.to_string(), prerelease: true }
}

fn assets_ready() -> bool {
    crate::skin::asset_dir().is_some_and(|a| crate::lazer_select::read_fonts(&a).is_ok())
}

/// The listing's word fragments as one readable line (a text flow adds spacer nodes between words).
fn flat() -> String {
    test_texts().join(" ").split_whitespace().collect::<Vec<_>>().join(" ")
}

struct CannedWeb(Result<String, u16>);

impl osu_update::Http for CannedWeb {
    fn get_text(&self, _: &str, _: u64) -> Result<String, HttpError> {
        self.0.clone().map_err(HttpError::Status)
    }
    fn download(&self, _: &str, _: &mut dyn Write, _: &mut dyn FnMut(u64, Option<u64>) -> bool) -> Result<(), HttpError> {
        Err(HttpError::Status(404))
    }
}

const CANNED: &str = r#"[
    {"tag_name":"2026.1208.0-beta","name":"Second","published_at":"2026-12-08T00:00:00Z","body":"Fixes\n\n- a fix","prerelease":true,"assets":[]},
    {"tag_name":"2026.1210.0-beta","name":"Winter update","published_at":"2026-12-10T00:00:00Z","body":"New\n\n- **fast** select","prerelease":true,"assets":[]}
]"#;

#[test]
fn opening_shows_the_cached_releases_newest_first() {
    if !assets_ready() {
        return;
    }
    test_seed_cache(vec![note("2026.1210.0-beta", "Winter update", "2026-12-10", "New\n\n- fast select"), note("2026.1208.0-beta", "", "2026-12-08", "a fix")]);
    assert!(panel_input(PanelEvent::Toggle));
    assert!(is_open());
    let texts = test_texts();
    let joined = flat();
    assert!(joined.contains("Winter update"), "{joined}");
    assert!(joined.contains("10 December 2026"), "{joined}");
    assert!(joined.contains("2026.1210.0-beta"), "{joined}");
    assert!(joined.contains("fast select"), "{joined}");
    assert!(texts.iter().position(|t| t == "Winter update") < texts.iter().position(|t| t == "2026.1208.0-beta"), "newest first: {joined}");
    assert!(panel_input(PanelEvent::Toggle), "the button again closes");
    assert!(!is_open());
}

#[test]
fn escape_and_an_outside_click_close_and_the_wheel_scrolls() {
    if !assets_ready() {
        return;
    }
    test_seed_cache(vec![note("2026.1210.0-beta", "", "2026-12-10", &"line of notes\n".repeat(60))]);
    assert!(panel_input(PanelEvent::Toggle));
    // let the slide-in finish and the layout settle, as a running game would
    for _ in 0..40 {
        paint(&mut Scene::new(), (1920, 1080));
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
    assert!(panel_input(PanelEvent::Scroll([1900.0, 100.0], -3.0)), "the wheel is the panel's while shown");
    assert!(panel_scroll() > 0.0, "scrolled");
    assert!(panel_input(PanelEvent::Back));
    assert!(!is_open(), "Escape closes");
    assert!(!panel_input(PanelEvent::Back), "Escape when closed is not the panel's");

    assert!(panel_input(PanelEvent::Toggle));
    assert!(panel_input(PanelEvent::Down([10.0, 100.0])), "a press outside is taken");
    assert!(panel_input(PanelEvent::Up([10.0, 100.0])));
    assert!(!is_open(), "a click outside closes on the release");
}

#[test]
fn a_background_fetch_fills_the_panel_and_is_then_cached() {
    if !assets_ready() {
        return;
    }
    test_start_fetch(Arc::new(CannedWeb(Ok(CANNED.to_string()))));
    assert!(panel_input(PanelEvent::Toggle));
    assert!(is_open());
    let t = Instant::now();
    while test_texts().iter().all(|x| x != "Winter update") && t.elapsed().as_secs() < 10 {
        paint(&mut Scene::new(), (1920, 1080));
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    let joined = flat();
    assert!(joined.contains("Winter update") && joined.contains("10 December 2026"), "{joined}");
    assert!(joined.contains("- a fix"), "{joined}");
    // closed and reopened: the cache shows at once, with no new fetch
    assert!(panel_input(PanelEvent::Toggle));
    assert!(panel_input(PanelEvent::Toggle));
    assert!(test_texts().iter().any(|x| x == "Winter update"));
}

#[test]
fn a_failed_fetch_shows_the_error_line() {
    if !assets_ready() {
        return;
    }
    test_start_fetch(Arc::new(CannedWeb(Err(404))));
    assert!(panel_input(PanelEvent::Toggle));
    let t = Instant::now();
    while !flat().contains(TEXT_ERROR) && t.elapsed().as_secs() < 10 {
        paint(&mut Scene::new(), (1920, 1080));
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    assert!(flat().contains(TEXT_ERROR), "{}", flat());
}

#[test]
fn toggling_is_refused_while_a_play_runs() {
    set_activation_disabled(true);
    assert!(panel_input(PanelEvent::Toggle), "the key is the panel's");
    assert!(!is_open());
    set_activation_disabled(false);
}
