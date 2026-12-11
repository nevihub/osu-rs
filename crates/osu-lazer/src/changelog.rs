//! osu-rs's changelog panel: the sliding side panel with the recent releases, opened by the toolbar's changelog button.
//!
//! lazer: osu.Game/Overlays/ChangelogOverlay.cs (`ChangelogOverlay`: `OverlayColourScheme.Purple`, `PopIn` fetches the listing once,
//! `OnPressed` Back hides), osu.Game/Overlays/Changelog/ChangelogHeader.cs (`ChangelogHeaderTitle`), ChangelogListing.cs (a date
//! heading per day, a 2 px `Background6` rule between builds) and ChangelogBuild.cs (the version heading over its entries)
//!
//! The panel itself follows the notification panel's shape (`notification/panel.rs`): a `WIDTH`-wide panel at the right edge,
//! hidden at `x = WIDTH`, sliding in over the purple `Background4`, and scrolled by the wheel in steps of 80 px.
//!
//! shortcut: lazer's overlay is a full-screen wave with a header picture, update-stream tabs and a single-build view over markdown
//! entries; this is one scrolling list of plain-text release bodies (headings and bullets kept, links reduced to their text by
//! `osu_update`), with no per-release page and no drag scrolling. Upgrade when a release needs a page or a link of its own.

use crate::hud::util::osu_text;
use crate::song_select::menu::osu_scroll_container;
use crate::song_select::theme::OverlayColourProvider;
use crate::song_select::ui::{col, fill_box, font, named};
use crate::text::{add_osu_text_flow, osu_text_flow_add_text};
use osu_ui::icons::add_sprite_icon;
use osu_ui::*;
use std::path::Path;

/// The panel's width (the notification panel's 320 is too narrow for release notes).
pub const WIDTH: f32 = 560.0;
/// lazer: `NotificationOverlay.TRANSITION_LENGTH`
const TRANSITION_LENGTH: f64 = 600.0;
/// framework: `ScrollContainer.ScrollDistance`
const SCROLL_DISTANCE: f32 = 80.0;
/// lazer: `OverlayColourScheme.Purple`, the changelog overlay's `OverlayColourProvider`
const PURPLE: OverlayColourProvider = OverlayColourProvider::PURPLE;
/// The horizontal padding of the listing (`WaveOverlayContainer.HORIZONTAL_PADDING` in lazer's listing)
const PADDING: f32 = 20.0;

/// What the panel shows for one release. The host maps its releases onto this (the app's `osu_update::ReleaseNote`s); `date` is
/// `YYYY-MM-DD` (or empty), `body` is already plain text.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ChangelogRelease {
    /// The version (`2026.1210.0-beta`): the heading when there is no name, a sub-line under the name otherwise.
    pub version: String,
    /// The release's title; empty when it has none.
    pub name: String,
    /// The day it came out, `YYYY-MM-DD`.
    pub date: String,
    /// The release notes as plain text, paragraphs separated by blank lines.
    pub body: String,
}

/// Glyphs the panel draws (the header's changelog icon).
#[derive(Clone, Default)]
pub struct ChangelogGlyphs {
    pub changelog: Option<Texture>,
}

impl ChangelogGlyphs {
    /// From the extracted resources in `assets`; a glyph that cannot be read is `None` (the icon keeps its place and draws nothing).
    pub fn load(assets: &Path) -> ChangelogGlyphs {
        let mut s = osu_ui::icons::IconStore::load(assets).ok();
        ChangelogGlyphs { changelog: s.as_mut().and_then(|s| s.osu_icon("changelog-b")) }
    }
}

/// `2026-12-10` -> `10 December 2026` (lazer: ChangelogListing's `dd MMMM yyyy`); anything else is shown as written.
fn format_date(date: &str) -> String {
    let mut it = date.split('-');
    let (Ok(y), Ok(m), Ok(d)) = (it.next().unwrap_or("").parse::<u32>(), it.next().unwrap_or("").parse::<u32>(), it.next().unwrap_or("").parse::<u32>()) else {
        return date.to_string();
    };
    if it.next().is_some() {
        return date.to_string();
    }
    let months = ["January", "February", "March", "April", "May", "June", "July", "August", "September", "October", "November", "December"];
    match months.get(m.wrapping_sub(1) as usize).filter(|_| (1..=12).contains(&m) && (1..=31).contains(&d)) {
        Some(m) => format!("{d} {m} {y}"),
        None => date.to_string(),
    }
}

/// The changelog panel, built hidden at the right edge of `parent`.
pub struct ChangelogOverlay {
    /// The overlay root: anchored top right, `X = WIDTH` while hidden.
    pub root: NodeId,
    main: NodeId,
    scroll_content: NodeId,
    /// The flow the status line and the release entries are added to (rebuilt by the setters).
    entries_flow: NodeId,
    /// The roots currently in `entries_flow`, so a setter can take them out again.
    entries: Vec<NodeId>,
    /// How many of `entries` are releases (a status line is one node and no release).
    release_count: usize,
    visible: bool,
    scroll: f32,
}

impl ChangelogOverlay {
    pub fn new(tree: &mut Tree, parent: NodeId, glyphs: ChangelogGlyphs) -> ChangelogOverlay {
        let p = PURPLE;
        // lazer: NotificationOverlay.load's panel shape, at this panel's width
        let root = named(tree, parent, "ChangelogOverlay");
        tree.set_anchor(root, Anchor::TOP_RIGHT);
        tree.set_origin(root, Anchor::TOP_RIGHT);
        tree.set_relative_size_axes(root, Axes::Y);
        tree.set_height(root, 1.0);
        tree.set_width(root, WIDTH);
        tree.set_position(root, v2(WIDTH, 0.0));
        let main = named(tree, root, "Container");
        tree.set_relative_size_axes(main, Axes::BOTH);
        tree.set_width(main, 1.0);
        tree.set_height(main, 1.0);
        tree.set_masking(main, true);
        tree.set_edge_effect(main, EdgeEffect { kind: EdgeEffectType::Shadow, radius: 10.0, roundness: 0.0, offset: v2(0.0, 0.0), colour: Color4::new(0.0, 0.0, 0.0, 0.0), hollow: true });
        tree.set_alpha(main, 0.0);
        let bg = fill_box(tree, main);
        tree.set_colour(bg, col(p.background4()));
        let (scroll, scroll_content, bar) = osu_scroll_container(tree, main);
        // the bar does not move (see the module shortcut)
        tree.set_alpha(bar, 0.0);
        tree.set_masking(scroll, true);
        let content = tree.add(scroll_content, Kind::FillFlow);
        tree.set_type_name(content, "ChangelogContent");
        tree.set_relative_size_axes(content, Axes::X);
        tree.set_width(content, 1.0);
        tree.set_auto_size_axes(content, Axes::Y);
        tree.set_direction(content, FillDirection::Vertical);
        // the header (ChangelogHeader/ChangelogHeaderTitle): the icon, the title and what this list is
        let header = tree.add(content, Kind::FillFlow);
        tree.set_type_name(header, "ChangelogHeader");
        tree.set_relative_size_axes(header, Axes::X);
        tree.set_width(header, 1.0);
        tree.set_auto_size_axes(header, Axes::Y);
        tree.set_direction(header, FillDirection::Vertical);
        tree.set_padding(header, MarginPadding { left: PADDING, top: 20.0, right: PADDING, bottom: 0.0 });
        let title_row = tree.add(header, Kind::FillFlow);
        tree.set_direction(title_row, FillDirection::Horizontal);
        tree.set_auto_size_axes(title_row, Axes::BOTH);
        tree.set_spacing(title_row, v2(10.0, 0.0));
        let icon = add_sprite_icon(tree, title_row, glyphs.changelog);
        tree.set_anchor(icon, Anchor::CENTRE_LEFT);
        tree.set_origin(icon, Anchor::CENTRE_LEFT);
        tree.set_size(icon, v2(26.0, 26.0));
        let title = osu_text(tree, title_row, "Changelog", font(Typeface::Torus, 28.0, FontWeight::Bold));
        tree.set_anchor(title, Anchor::CENTRE_LEFT);
        tree.set_origin(title, Anchor::CENTRE_LEFT);
        let subtitle = osu_text(tree, header, "recent osu-rs releases", font(Typeface::Torus, 16.0, FontWeight::Regular));
        tree.set_colour(subtitle, col(p.foreground1()));
        tree.set_margin(subtitle, MarginPadding { top: 4.0, ..MarginPadding::default() });
        let entries_flow = tree.add(content, Kind::FillFlow);
        tree.set_type_name(entries_flow, "ChangelogEntries");
        tree.set_relative_size_axes(entries_flow, Axes::X);
        tree.set_width(entries_flow, 1.0);
        tree.set_auto_size_axes(entries_flow, Axes::Y);
        tree.set_direction(entries_flow, FillDirection::Vertical);
        tree.set_padding(entries_flow, MarginPadding { left: PADDING, top: 10.0, right: PADDING, bottom: 30.0 });
        ChangelogOverlay { root, main, scroll_content, entries_flow, entries: Vec::new(), release_count: 0, visible: false, scroll: 0.0 }
    }

    pub fn is_visible(&self) -> bool {
        self.visible
    }

    /// `OverlayContainer.PopIn`: the panel slides in from the right.
    pub fn show(&mut self, tree: &mut Tree, _time: f64) {
        if self.visible {
            return;
        }
        self.visible = true;
        tree.apply_op(self.root, Op::MoveToX { x: 0.0, duration: TRANSITION_LENGTH, easing: Easing::OutQuint });
        tree.apply_op(self.main, Op::FadeTo { alpha: 1.0, duration: TRANSITION_LENGTH / 2.0, easing: Easing::OutQuint });
        tree.apply_op(self.main, Op::FadeEdgeEffectTo { alpha: 0.2, duration: 800.0, easing: Easing::Out });
    }

    /// `OverlayContainer.PopOut` (lazer's `OnPressed` Back hides the listing).
    pub fn hide(&mut self, tree: &mut Tree, _time: f64) {
        if !self.visible {
            return;
        }
        self.visible = false;
        tree.apply_op(self.root, Op::MoveToX { x: WIDTH, duration: TRANSITION_LENGTH, easing: Easing::OutQuint });
        tree.apply_op(self.main, Op::FadeTo { alpha: 0.0, duration: TRANSITION_LENGTH / 2.0, easing: Easing::OutQuint });
        tree.apply_op(self.main, Op::FadeEdgeEffectTo { alpha: 0.0, duration: 500.0, easing: Easing::In });
    }

    /// `OverlayContainer.ToggleVisibility` (the toolbar's changelog button).
    pub fn toggle(&mut self, tree: &mut Tree, time: f64) {
        if self.visible {
            self.hide(tree, time);
        } else {
            self.show(tree, time);
        }
    }

    /// The wheel over the panel: a step of 80 per notch, clamped to the content.
    pub fn scroll(&mut self, tree: &mut Tree, notches: f32) {
        let content_h = tree.draw_rectangle(self.scroll_content).h;
        let view_h = tree.draw_rectangle(self.main).h;
        let max = (content_h - view_h).max(0.0);
        self.scroll = (self.scroll + SCROLL_DISTANCE * -notches).clamp(0.0, max);
        tree.set_position(self.scroll_content, v2(0.0, -self.scroll));
    }

    /// How far the panel's content is scrolled (pixels from the top).
    pub fn scroll_offset(&self) -> f32 {
        self.scroll
    }

    /// Whether `screen` is over the shown panel.
    pub fn panel_contains(&self, tree: &Tree, screen: Vec2) -> bool {
        self.visible && tree.contains(self.main, screen)
    }

    /// How many releases the panel lists (0 while a status line shows).
    pub fn release_count(&self) -> usize {
        self.release_count
    }

    fn clear_entries(&mut self, tree: &mut Tree) {
        for n in std::mem::take(&mut self.entries) {
            tree.remove(n);
        }
        self.release_count = 0;
        self.scroll = 0.0;
        tree.set_position(self.scroll_content, v2(0.0, 0.0));
    }

    /// One wrapped plain-text block in `parent` (a release body, a status line): `OsuTextFlowContainer` at the parent's width,
    /// a new paragraph at each newline.
    fn add_text_block(tree: &mut Tree, parent: NodeId, text: &str, font: &FontUsage) {
        let holder = tree.add(parent, Kind::Container);
        tree.set_relative_size_axes(holder, Axes::X);
        tree.set_width(holder, 1.0);
        tree.set_auto_size_axes(holder, Axes::Y);
        let tf = add_osu_text_flow(tree, holder);
        tree.set_relative_size_axes(tf.outer, Axes::X);
        tree.set_width(tf.outer, 1.0);
        tree.set_text_flow_auto_size_axes(tf, Axes::Y);
        for (i, line) in text.split('\n').enumerate() {
            if i > 0 {
                tree.text_flow_new_line(tf, true);
            }
            osu_text_flow_add_text(tree, tf, line, font, Some(FontWeight::Regular));
        }
    }

    fn add_status(&mut self, tree: &mut Tree, text: &str) {
        self.clear_entries(tree);
        let holder = tree.add(self.entries_flow, Kind::Container);
        tree.set_relative_size_axes(holder, Axes::X);
        tree.set_width(holder, 1.0);
        tree.set_auto_size_axes(holder, Axes::Y);
        tree.set_margin(holder, MarginPadding { top: 30.0, ..MarginPadding::default() });
        Self::add_text_block(tree, holder, text, &font(Typeface::Torus, 16.0, FontWeight::Regular));
        self.entries.push(holder);
    }

    /// The fetch is running: one status line.
    pub fn set_loading(&mut self, tree: &mut Tree) {
        self.add_status(tree, "Loading releases...");
    }

    /// The fetch failed (offline is the usual reason): the host's one error line.
    pub fn set_error(&mut self, tree: &mut Tree, message: &str) {
        self.add_status(tree, message);
    }

    /// The releases, newest first as given: a date heading, the version (and name), and the notes, over a rule between releases.
    pub fn set_releases(&mut self, tree: &mut Tree, releases: &[ChangelogRelease]) {
        self.clear_entries(tree);
        if releases.is_empty() {
            self.add_status(tree, "No releases yet.");
            return;
        }
        let p = PURPLE;
        for (i, r) in releases.iter().enumerate() {
            let entry = tree.add(self.entries_flow, Kind::FillFlow);
            tree.set_relative_size_axes(entry, Axes::X);
            tree.set_width(entry, 1.0);
            tree.set_auto_size_axes(entry, Axes::Y);
            tree.set_direction(entry, FillDirection::Vertical);
            if i > 0 {
                // ChangelogListing: a 2 px Background6 rule, 30 above the next build
                let rule = tree.add(entry, Kind::Box);
                tree.set_relative_size_axes(rule, Axes::X);
                tree.set_width(rule, 1.0);
                tree.set_height(rule, 2.0);
                tree.set_colour(rule, col(p.background6()));
                tree.set_margin(rule, MarginPadding { top: 30.0, bottom: 20.0, left: 0.0, right: 0.0 });
            } else {
                tree.set_margin(entry, MarginPadding { top: 20.0, ..MarginPadding::default() });
            }
            let date = format_date(&r.date);
            let heading = tree.add(entry, Kind::FillFlow);
            tree.set_direction(heading, FillDirection::Horizontal);
            tree.set_auto_size_axes(heading, Axes::BOTH);
            tree.set_spacing(heading, v2(12.0, 0.0));
            let heading_text = if r.name.is_empty() { &r.version } else { &r.name };
            let title = osu_text(tree, heading, heading_text, font(Typeface::Torus, 20.0, FontWeight::Bold));
            tree.set_anchor(title, Anchor::CENTRE_LEFT);
            tree.set_origin(title, Anchor::CENTRE_LEFT);
            if !date.is_empty() {
                let d = osu_text(tree, heading, &date, font(Typeface::Torus, 16.0, FontWeight::Regular));
                tree.set_anchor(d, Anchor::CENTRE_LEFT);
                tree.set_origin(d, Anchor::CENTRE_LEFT);
                tree.set_colour(d, col(p.foreground1()));
            }
            if !r.name.is_empty() && r.name != r.version {
                // ChangelogBuild's header pairs the name with the version; here the version sits under the name
                let v = osu_text(tree, entry, &r.version, font(Typeface::Torus, 15.0, FontWeight::Light));
                tree.set_colour(v, col(p.content2()));
                tree.set_margin(v, MarginPadding { top: 2.0, ..MarginPadding::default() });
            }
            if !r.body.is_empty() {
                let body = tree.add(entry, Kind::Container);
                tree.set_relative_size_axes(body, Axes::X);
                tree.set_width(body, 1.0);
                tree.set_auto_size_axes(body, Axes::Y);
                tree.set_margin(body, MarginPadding { top: 10.0, ..MarginPadding::default() });
                Self::add_text_block(tree, body, &r.body, &font(Typeface::Torus, 16.0, FontWeight::Regular));
            }
            self.entries.push(entry);
        }
        self.release_count = releases.len();
    }

    /// The texts in the listing (under the header), top to bottom (for the tests).
    pub fn texts(&self, tree: &Tree) -> Vec<String> {
        let mut out = Vec::new();
        let mut stack = vec![self.entries_flow];
        while let Some(n) = stack.pop() {
            let nd = tree.node(n);
            if let Some(t) = &nd.text {
                out.push(t.text.clone());
            }
            stack.extend(nd.children.iter().rev().copied());
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dates_read_like_the_listing() {
        assert_eq!(format_date("2026-12-10"), "10 December 2026");
        assert_eq!(format_date("2026-01-06"), "6 January 2026");
        assert_eq!(format_date(""), "");
        assert_eq!(format_date("2026-13-40"), "2026-13-40", "an impossible month is shown as written");
        assert_eq!(format_date("someday"), "someday");
    }
}
