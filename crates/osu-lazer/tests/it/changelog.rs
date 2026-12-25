//! The osu-rs changelog panel (`osu_lazer::changelog`) and the toolbar's changelog button in the grey-offline toolbar,
//! headless: shown/hidden, the release list, the loading and error lines, scrolling, and the button's tooltip and click.
//! This is an osu-rs feature (lazer's changelog is online), so there is no oracle compare here; the app-side fetch is
//! covered in `osu-app`'s `changelog` tests with canned JSON. Skips (and says so) without `.assets/lazer`.

use osu_lazer::changelog::{ChangelogGlyphs, ChangelogOverlay, ChangelogRelease};
use osu_lazer::hover::LastHoverPlayback;
use osu_lazer::main_menu::events::load_fonts;
use osu_lazer::toolbar::{ClockDisplayMode, TimeOfDay, Toolbar, ToolbarEvent, ToolbarGlyphs, ToolbarOptions};
use osu_ui::*;
use std::path::PathBuf;

fn assets() -> Option<PathBuf> {
    let assets = crate::common::manifest_dir().join("../../.assets/lazer");
    if !assets.join("Fonts.Torus.Torus-Regular.bin").exists() {
        skipped!(".assets/lazer has no fonts");
        return None;
    }
    Some(assets)
}

fn release(version: &str, name: &str, date: &str, body: &str) -> ChangelogRelease {
    ChangelogRelease { version: version.to_string(), name: name.to_string(), date: date.to_string(), body: body.to_string() }
}

/// The listing's word fragments (a text flow adds spacer nodes between words) as one readable line.
fn joined(texts: &[String]) -> String {
    texts.join(" ").split_whitespace().collect::<Vec<_>>().join(" ")
}

struct Rig {
    tree: Tree,
    input: InputManager,
    ov: ChangelogOverlay,
    t: f64,
}

impl Rig {
    fn new(assets: &std::path::Path) -> Rig {
        let mut tree = Tree::new();
        tree.set_fonts(load_fonts(assets));
        let root = tree.root();
        tree.set_size(root, v2(1366.0, 768.0));
        let ov = ChangelogOverlay::new(&mut tree, root, ChangelogGlyphs::load(assets));
        Rig { tree, input: InputManager::new(), ov, t: 0.0 }
    }

    fn step(&mut self) {
        self.step_inputs(&[]);
    }

    fn step_inputs(&mut self, inputs: &[Input]) {
        self.t += 16.0;
        self.tree.set_clock_time(ClockId(0), self.t);
        self.input.update(&mut self.tree, self.t, inputs);
        self.tree.update();
    }

    fn settle(&mut self, ms: f64) {
        let end = self.t + ms;
        while self.t < end {
            self.step();
        }
    }
}

#[test]
fn the_panel_lists_releases_with_their_dates_and_notes() {
    let Some(assets) = assets() else { return };
    let mut r = Rig::new(&assets);
    r.ov.set_releases(
        &mut r.tree,
        &[
            release("2026.1210.0-beta", "Winter update", "2026-12-10", "New\n\n- fast select\n- a fix"),
            release("2026.1208.0-beta", "", "2026-12-08", "first notes"),
        ],
    );
    r.settle(100.0);
    assert_eq!(r.ov.release_count(), 2);
    let joined = joined(&r.ov.texts(&r.tree));
    let (name, date, notes, second) = (joined.find("Winter update"), joined.find("10 December 2026"), joined.find("fast select"), joined.find("first notes"));
    assert!(name.is_some() && date.is_some() && notes.is_some() && second.is_some(), "{joined}");
    assert!(name < date && date < notes && notes < second, "newest first, heading then notes: {joined}");
    assert!(joined.contains("2026.1210.0-beta"), "the name's version sits under it: {joined}");
    assert!(joined.contains("8 December 2026"), "{joined}");

    // hidden at the right edge, shown over it, hidden again
    assert!(!r.ov.is_visible());
    assert!(!r.ov.panel_contains(&r.tree, v2(1300.0, 300.0)));
    let t = r.t;
    r.ov.show(&mut r.tree, t);
    r.settle(700.0);
    assert!(r.ov.is_visible());
    assert!(r.ov.panel_contains(&r.tree, v2(1300.0, 300.0)), "over the slid-in panel");
    assert!(!r.ov.panel_contains(&r.tree, v2(100.0, 300.0)), "not over the screen");
    let t = r.t;
    r.ov.toggle(&mut r.tree, t);
    assert!(!r.ov.is_visible(), "toggle hides");
}

#[test]
fn loading_error_and_empty_replace_the_list() {
    let Some(assets) = assets() else { return };
    let mut r = Rig::new(&assets);
    r.ov.set_loading(&mut r.tree);
    assert_eq!(joined(&r.ov.texts(&r.tree)), "Loading releases...");
    assert_eq!(r.ov.release_count(), 0);
    r.ov.set_error(&mut r.tree, "Could not load releases. Check your connection and try again.");
    let text = joined(&r.ov.texts(&r.tree));
    assert!(text.contains("Could not load releases"), "{text}");
    assert!(!text.contains("Loading"), "{text}");
    r.ov.set_releases(&mut r.tree, &[]);
    assert_eq!(joined(&r.ov.texts(&r.tree)), "No releases yet.");
    r.ov.set_releases(&mut r.tree, &[release("2026.1210.0-beta", "", "2026-12-10", "notes")]);
    r.settle(50.0);
    assert_eq!(r.ov.release_count(), 1);
    assert!(joined(&r.ov.texts(&r.tree)).contains("notes"));
}

#[test]
fn the_wheel_scrolls_and_clamps() {
    let Some(assets) = assets() else { return };
    let mut r = Rig::new(&assets);
    let long = "line of notes\n".repeat(50);
    r.ov.set_releases(
        &mut r.tree,
        &[release("2026.1210.0-beta", "", "2026-12-10", &long), release("2026.1208.0-beta", "", "2026-12-08", &long), release("2026.1206.0-beta", "", "2026-12-06", &long)],
    );
    r.settle(200.0);
    let t = r.t;
    r.ov.show(&mut r.tree, t);
    r.settle(700.0);
    r.ov.scroll(&mut r.tree, -5.0);
    let scrolled = r.ov.scroll_offset();
    assert!(scrolled > 0.0, "the wheel moved the content");
    r.ov.scroll(&mut r.tree, -1000.0);
    let maxed = r.ov.scroll_offset();
    assert!(maxed > scrolled, "a huge wheel turn reaches the end");
    r.ov.scroll(&mut r.tree, -1000.0);
    assert_eq!(r.ov.scroll_offset(), maxed, "clamped at the end, not past it");
    r.ov.scroll(&mut r.tree, 1000.0);
    assert_eq!(r.ov.scroll_offset(), 0.0, "back at the top");
}

struct ToolbarRig {
    tree: Tree,
    input: InputManager,
    toolbar: Toolbar,
    t: f64,
}

fn toolbar_rig(assets: &std::path::Path, grey_offline: bool) -> ToolbarRig {
    toolbar_rig_with(assets, grey_offline, true)
}

fn toolbar_rig_with(assets: &std::path::Path, grey_offline: bool, own_pages: bool) -> ToolbarRig {
    let mut tree = Tree::new();
    tree.set_fonts(load_fonts(assets));
    let root = tree.root();
    tree.set_size(root, v2(1920.0, 1080.0));
    let mut input = InputManager::new();
    let toolbar = Toolbar::new(
        &mut tree,
        &mut input,
        root,
        ToolbarOptions {
            glyphs: ToolbarGlyphs { home: None, settings: None, news: None, changelog: None, wiki: None, ranking: None, beatmap: None, chat: None, global: None, music: None, notification: None, ruleset_osu: None, guest_avatar: None },
            playback: LastHoverPlayback::default(),
            grey_offline,
            prefer_24_hour: true,
            display_mode: ClockDisplayMode::Full,
            show_hotkeys: true,
            own_pages,
        },
    );
    ToolbarRig { tree, input, toolbar, t: 0.0 }
}

impl ToolbarRig {
    fn step(&mut self, inputs: &[Input]) {
        self.t += 16.0;
        self.tree.set_clock_time(ClockId(0), self.t);
        self.input.update(&mut self.tree, self.t, inputs);
        self.toolbar.update(&mut self.tree, TimeOfDay { hour: 12, minute: 0, second: 0 }, self.t);
        self.tree.update();
    }

    fn settle(&mut self, ms: f64) {
        let end = self.t + ms;
        while self.t < end {
            self.step(&[]);
        }
    }

    fn find_centre(&self, class: &str) -> Vec2 {
        let mut stack = vec![self.tree.root()];
        while let Some(n) = stack.pop() {
            let node = self.tree.node(n);
            if node.type_name == Some(class) {
                let q = self.tree.screen_space_draw_quad(n);
                return v2((q.tl.x + q.br.x) / 2.0, (q.tl.y + q.br.y) / 2.0);
            }
            stack.extend(node.children.iter().copied());
        }
        panic!("no {class}");
    }

    /// The alpha of the overlay-open background (the additive `ff0542` box) under the button of `class`.
    fn state_alpha(&self, class: &str) -> f32 {
        let mut stack = vec![self.tree.root()];
        while let Some(n) = stack.pop() {
            let node = self.tree.node(n);
            if node.type_name == Some(class) {
                let mut inner = vec![n];
                while let Some(m) = inner.pop() {
                    let c = self.tree.node(m);
                    let k = c.colour.tl.0;
                    if c.blending == BlendingParameters::ADDITIVE && (k.r - 1.0).abs() < 0.01 && (k.g - 5.0 / 255.0).abs() < 0.01 {
                        return c.alpha;
                    }
                    inner.extend(c.children.iter().copied());
                }
            }
            stack.extend(node.children.iter().copied());
        }
        panic!("no {class} state background");
    }

    fn click_button(&mut self, class: &str) {
        let at = self.find_centre(class);
        self.step(&[Input::MouseMove(at)]);
        self.step(&[Input::MouseButton(MouseButton::Left, true)]);
        self.step(&[Input::MouseButton(MouseButton::Left, false)]);
        self.settle(50.0);
    }

    fn all_texts(&self) -> Vec<String> {
        let mut out = Vec::new();
        let mut stack = vec![self.tree.root()];
        while let Some(n) = stack.pop() {
            let node = self.tree.node(n);
            if let Some(t) = &node.text {
                out.push(t.text.clone());
            }
            stack.extend(node.children.iter().copied());
        }
        out
    }
}

#[test]
fn the_grey_offline_changelog_button_is_osu_rs_and_clickable() {
    let Some(assets) = assets() else { return };
    let mut r = toolbar_rig(&assets, true);
    r.toolbar.show(&mut r.tree);
    r.settle(700.0);
    let texts = r.all_texts();
    assert!(texts.iter().any(|t| t == "track recent osu-rs updates"), "the osu-rs tooltip: {texts:?}");
    assert!(!texts.iter().any(|t| t == "track recent dev updates in the osu! ecosystem"), "{texts:?}");
    r.click_button("ToolbarChangelogButton");
    assert_eq!(r.toolbar.take_events(), vec![ToolbarEvent::ToggleChangelog]);
}

/// The Pure edition: both buttons are greyed like the other online ones and do nothing.
#[test]
fn without_own_pages_the_changelog_and_user_buttons_are_grey_and_silent() {
    let Some(assets) = assets() else { return };
    let mut r = toolbar_rig_with(&assets, true, false);
    r.toolbar.show(&mut r.tree);
    r.settle(700.0);
    let texts = r.all_texts();
    assert!(!texts.iter().any(|t| t == "track recent osu-rs updates"), "{texts:?}");
    r.click_button("ToolbarChangelogButton");
    r.click_button("ToolbarUserButton");
    assert_eq!(r.toolbar.take_events(), vec![]);
}

#[test]
fn the_oracle_changelog_button_keeps_lazers_text_and_silence() {
    let Some(assets) = assets() else { return };
    let mut r = toolbar_rig(&assets, false);
    r.toolbar.show(&mut r.tree);
    r.settle(700.0);
    let texts = r.all_texts();
    assert!(texts.iter().any(|t| t == "track recent dev updates in the osu! ecosystem"), "{texts:?}");
    assert!(!texts.iter().any(|t| t == "track recent osu-rs updates"), "{texts:?}");
    r.click_button("ToolbarChangelogButton");
    assert!(!r.toolbar.take_events().contains(&ToolbarEvent::ToggleChangelog), "the oracle path reports nothing");
}

#[test]
fn the_grey_offline_user_button_is_live_and_reports_the_profile_toggle() {
    let Some(assets) = assets() else { return };
    let mut r = toolbar_rig(&assets, true);
    r.toolbar.show(&mut r.tree);
    r.settle(700.0);
    r.click_button("ToolbarUserButton");
    assert_eq!(r.toolbar.take_events(), vec![ToolbarEvent::ToggleProfile]);
    r.click_button("ToolbarUserButton");
    assert_eq!(r.toolbar.take_events(), vec![ToolbarEvent::ToggleProfile], "every click reports; the host decides open or close");
}

#[test]
fn the_oracle_user_button_reports_nothing() {
    let Some(assets) = assets() else { return };
    let mut r = toolbar_rig(&assets, false);
    r.toolbar.show(&mut r.tree);
    r.settle(700.0);
    r.click_button("ToolbarUserButton");
    assert!(!r.toolbar.take_events().contains(&ToolbarEvent::ToggleProfile), "lazer's own login popover is not ours");
}

#[test]
fn the_user_button_lights_while_the_profile_page_is_open() {
    let Some(assets) = assets() else { return };
    let mut r = toolbar_rig(&assets, true);
    r.toolbar.show(&mut r.tree);
    r.settle(700.0);
    assert!(r.state_alpha("ToolbarUserButton") < 0.01);
    r.toolbar.set_profile_open(&mut r.tree, true);
    r.settle(400.0);
    let a = r.state_alpha("ToolbarUserButton");
    assert!(a > 0.9, "the overlay-open background fades in: {a}");
    r.toolbar.set_profile_open(&mut r.tree, false);
    r.settle(400.0);
    assert!(r.state_alpha("ToolbarUserButton") < 0.1);
}
