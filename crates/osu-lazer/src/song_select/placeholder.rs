//! `NoResultsPlaceholder`: shown by the carousel when the filter matches nothing.
//!
//! lazer: osu.Game/Screens/Select/NoResultsPlaceholder.cs

use super::criteria::FilterCriteria;
use super::screen::Env;
use super::ui::{font, named};
use crate::hud::util::osu_text;
use crate::text::osu_text_flow_add_text;
use osu_ui::*;

pub struct NoResultsPlaceholder {
    pub root: NodeId,
    icon: NodeId,
    flow: NodeId,
    text_flow: TextFlow,
    shown: bool,
    /// the lines `updateText` writes for the current criteria
    pub lines: Vec<String>,
}

impl NoResultsPlaceholder {
    /// lazer: NoResultsPlaceholder.load
    pub fn build(tree: &mut Tree, _input: &mut InputManager, parent: NodeId, _env: &Env) -> NoResultsPlaceholder {
        let root = named(tree, parent, "NoResultsPlaceholder");
        tree.set_relative_size_axes(root, Axes::BOTH);
        tree.set_anchor(root, Anchor::CENTRE);
        tree.set_origin(root, Anchor::CENTRE);
        // StartHidden
        tree.set_alpha(root, 0.0);
        let flow = tree.add(root, Kind::FillFlow);
        tree.set_direction(flow, FillDirection::Vertical);
        tree.set_anchor(flow, Anchor::CENTRE);
        tree.set_origin(flow, Anchor::CENTRE);
        tree.set_width(flow, 300.0);
        // The placeholder starts hidden, so no update ran after the flow got its second child: its auto size was last computed with the icon holder alone.
        // shortcut: fixed height of the first layout (icon 50 + margin 20) instead of the auto size, when the placeholder is shown it is auto sized again
        tree.set_height(flow, 70.0);
        let icon_box = tree.add(flow, Kind::Container);
        tree.set_anchor(icon_box, Anchor::TOP_CENTRE);
        tree.set_origin(icon_box, Anchor::TOP_CENTRE);
        tree.set_margin(icon_box, MarginPadding { top: 10.0, left: 10.0, right: 10.0, bottom: 10.0 });
        tree.set_size(icon_box, v2(50.0, 50.0));
        let icon = named(tree, icon_box, "GhostIcon");
        tree.set_relative_size_axes(icon, Axes::BOTH);
        // OsuFont.Style.Title: Torus-Alternate 32 Regular
        let title = osu_text(tree, flow, "No matching beatmaps", font(Typeface::TorusAlternate, 32.0, FontWeight::Regular));
        tree.set_anchor(title, Anchor::TOP_CENTRE);
        tree.set_origin(title, Anchor::TOP_CENTRE);
        let text_flow = tree.add_text_flow(flow, "LinkFlowContainer");
        tree.set_alpha(text_flow.outer, 0.0);
        tree.set_always_present(text_flow.outer, true);
        tree.set_anchor(text_flow.outer, Anchor::TOP_CENTRE);
        tree.set_origin(text_flow.outer, Anchor::TOP_CENTRE);
        tree.set_padding(text_flow.outer, MarginPadding { top: 20.0, ..MarginPadding::default() });
        tree.set_relative_size_axes(text_flow.outer, Axes::X);
        tree.set_text_flow_auto_size_axes(text_flow, Axes::Y);
        tree.set_type_name(text_flow.inner, "LinkFlow");
        NoResultsPlaceholder { root, icon, flow, text_flow, shown: false, lines: Vec::new() }
    }

    pub fn is_shown(&self) -> bool {
        self.shown
    }

    /// lazer: VisibilityContainer.State = Visible / Hidden (`PopIn` fades in over 600 ms, `PopOut` out over 200 ms)
    pub fn set_shown(&mut self, tree: &mut Tree, shown: bool) {
        if self.shown == shown {
            return;
        }
        self.shown = shown;
        if shown {
            // a shown placeholder is auto sized again
            tree.set_auto_size_axes(self.flow, Axes::Y);
            tree.apply_op(self.root, Op::FadeTo { alpha: 1.0, duration: 600.0, easing: Easing::OutQuint });
        } else {
            tree.apply_op(self.root, Op::FadeTo { alpha: 0.0, duration: 200.0, easing: Easing::OutQuint });
        }
    }

    /// lazer: NoResultsPlaceholder.updateText for the local library: the bounce, the fade of the text and the lines for the criteria.
    ///
    /// shortcut: the links ("clearing", "removing", "enabling", "searching online") are plain text, the bullet point is a "\u{2022} " word instead of the
    /// `FontAwesome.Solid.Circle` icon, and the first run setup suggestion is left out (no overlay); upgrade with a link sprite and the icon glyph.
    /// `library_empty`: the library holds no beatmap set at all (lazer: `beatmaps.QueryBeatmapSet(...) == null`).
    pub fn set_filter(&mut self, tree: &mut Tree, filter: &FilterCriteria, library_empty: bool) {
        self.lines.clear();
        if library_empty {
            // lazer: "Consider running the \"First Run Setup\" to download or import some beatmaps!"
            // shortcut: lazer links to its First Run Setup overlay (online, not ported); the line names this client's drag and drop instead, replace if an import screen is ported
            self.lines.push(String::new());
            self.lines.push("\u{2022} Drop .osz beatmap files on this window to import them.".to_string());
        } else {
            self.lines.push("No beatmaps match your current filter criteria.".to_string());
            self.lines.push(String::new());
            if !filter.search_text().is_empty() {
                self.lines.push("\u{2022} Try clearing your current search criteria.".to_string());
            }
        }
        if !filter.search_text().is_empty() {
            self.lines.push(format!("\u{2022} Try searching online for \"{}\".", filter.search_text()));
        }
        // this.ScaleTo(0.9f).ScaleTo(1f, 1000, Easing.OutQuint)
        tree.set_scale(self.root, v2(0.9, 0.9));
        tree.apply_op(self.root, Op::ScaleTo { scale: v2(1.0, 1.0), duration: 1000.0, easing: Easing::OutQuint });
        // textFlow.FadeInFromZero(800, Easing.OutQuint)
        tree.set_alpha(self.text_flow.outer, 0.0);
        tree.apply_op(self.text_flow.outer, Op::FadeTo { alpha: 1.0, duration: 800.0, easing: Easing::OutQuint });
        tree.text_flow_clear(self.text_flow);
        let f = font(Typeface::Torus, 16.0, FontWeight::Regular);
        for (i, line) in self.lines.clone().iter().enumerate() {
            if i > 0 {
                tree.text_flow_new_line(self.text_flow, true);
            }
            if !line.is_empty() {
                osu_text_flow_add_text(tree, self.text_flow, line, &f, None);
            }
        }
    }

    #[allow(dead_code)]
    fn parts(&self) -> (NodeId, NodeId, TextFlow) {
        (self.icon, self.flow, self.text_flow)
    }
}
