//! `NoResultsPlaceholder`: shown by the carousel when the filter matches nothing.
//!
//! lazer: osu.Game/Screens/Select/NoResultsPlaceholder.cs

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use super::criteria::FilterCriteria;
use super::ui::{font, named};
use crate::hud::util::osu_text;
use crate::text::osu_text_flow_add_text;
use osu_ui::*;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Action {
    ClearSearch,
    ResetStarDifficulty,
    SearchOnline,
}

type LinkTargets = Rc<RefCell<Vec<(Vec<NodeId>, Action)>>>;

pub struct NoResultsPlaceholder {
    pub root: NodeId,
    icon: NodeId,
    flow: NodeId,
    text_flow: TextFlow,
    shown: bool,
    link_colour: Color4,
    links: LinkTargets,
    pending: Rc<Cell<Option<Action>>>,
}

impl NoResultsPlaceholder {
    /// lazer: NoResultsPlaceholder.load
    pub fn build(tree: &mut Tree, input: &mut InputManager, parent: NodeId, link_colour: Color4) -> NoResultsPlaceholder {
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
        // osu-framework: StartHidden skips Update while hidden, so the flow's auto-size stays at the first child's height (icon 50 + margin 20) until shown.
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
        let links: LinkTargets = Rc::new(RefCell::new(Vec::new()));
        let pending = Rc::new(Cell::new(None));
        let hit_links = Rc::clone(&links);
        let clicked = Rc::clone(&pending);
        let hovered_idx: Rc<Cell<Option<usize>>> = Rc::new(Cell::new(None));
        let hover_col = Color4::WHITE;
        input.set_handler(root, Box::new(move |tree, _, event| {
            let links = hit_links.borrow();
            match event.kind {
                EventKind::MouseMove { .. } | EventKind::Hover => {
                    let hit = links.iter().position(|(nodes, _)| nodes.iter().any(|&n| tree.contains(n, event.mouse_position)));
                    let prev = hovered_idx.get();
                    if hit != prev {
                        if let Some(p) = prev
                            && let Some((nodes, _)) = links.get(p)
                        {
                            for &n in nodes {
                                tree.apply_op(n, Op::FadeColour { colour: ColourInfo::from_color4(link_colour), duration: 200.0, easing: Easing::OutQuint });
                            }
                        }
                        if let Some(h) = hit
                            && let Some((nodes, _)) = links.get(h)
                        {
                            for &n in nodes {
                                tree.apply_op(n, Op::FadeColour { colour: ColourInfo::from_color4(hover_col), duration: 200.0, easing: Easing::OutQuint });
                            }
                        }
                        hovered_idx.set(hit);
                    }
                    hit.is_some()
                }
                EventKind::HoverLost => {
                    if let Some(p) = hovered_idx.take()
                        && let Some((nodes, _)) = links.get(p)
                    {
                        for &n in nodes {
                            tree.apply_op(n, Op::FadeColour { colour: ColourInfo::from_color4(link_colour), duration: 200.0, easing: Easing::OutQuint });
                        }
                    }
                    false
                }
                EventKind::Click { button: MouseButton::Left, .. } => {
                    for (nodes, action) in links.iter() {
                        if nodes.iter().any(|&n| tree.contains(n, event.mouse_position)) {
                            clicked.set(Some(*action));
                            return true;
                        }
                    }
                    false
                }
                _ => false,
            }
        }));
        NoResultsPlaceholder { root, icon, flow, text_flow, shown: false, link_colour, links, pending }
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
        tree.set_input(self.root, InputProps { handle_positional_input: shown, ..InputProps::DEFAULT });
        if shown {
            // a shown placeholder is auto sized again
            tree.set_auto_size_axes(self.flow, Axes::Y);
            tree.apply_op(self.root, Op::FadeTo { alpha: 1.0, duration: 600.0, easing: Easing::OutQuint });
        } else {
            tree.apply_op(self.root, Op::FadeTo { alpha: 0.0, duration: 200.0, easing: Easing::OutQuint });
        }
    }

    pub(super) fn take_action(&self) -> Option<Action> {
        self.pending.take()
    }

    // lazer: NoResultsPlaceholder.cs NoResultsPlaceholder.updateText
    pub(super) fn set_filter(&mut self, tree: &mut Tree, filter: &FilterCriteria, library_empty: bool) {
        // this.ScaleTo(0.9f).ScaleTo(1f, 1000, Easing.OutQuint)
        tree.set_scale(self.root, v2(0.9, 0.9));
        tree.apply_op(self.root, Op::ScaleTo { scale: v2(1.0, 1.0), duration: 1000.0, easing: Easing::OutQuint });
        // textFlow.FadeInFromZero(800, Easing.OutQuint)
        tree.set_alpha(self.text_flow.outer, 0.0);
        tree.apply_op(self.text_flow.outer, Op::FadeTo { alpha: 1.0, duration: 800.0, easing: Easing::OutQuint });
        self.links.borrow_mut().clear();
        tree.text_flow_clear(self.text_flow);
        let f = font(Typeface::Torus, 16.0, FontWeight::Regular);
        let add_text = |tree: &mut Tree, text: &str| osu_text_flow_add_text(tree, self.text_flow, text, &f, None);
        if library_empty {
            add_text(tree, "\u{2022} Drop .osz beatmap files on this window to import them.");
            tree.text_flow_new_line(self.text_flow, false);
            add_text(tree, "\u{2022} Or turn on \"Online beatmap downloads\" in settings (Ctrl+O) and use Browse.");
            return;
        }

        add_text(tree, "No beatmaps match your filter criteria!");
        tree.text_flow_new_line(self.text_flow, true);
        let add_suggestion = |tree: &mut Tree, label: &str, details: &str, action| {
            tree.text_flow_new_line(self.text_flow, false);
            add_text(tree, "\u{2022} Try ");
            let nodes = add_text(tree, label);
            for &node in &nodes {
                tree.set_colour(node, ColourInfo::from_color4(self.link_colour));
            }
            self.links.borrow_mut().push((nodes, action));
            add_text(tree, details);
        };
        if !filter.search_text().is_empty() {
            add_suggestion(tree, "clearing", " your current search criteria.", Action::ClearSearch);
        }
        let user_stars = &filter.user_star_difficulty;
        if user_stars.has_filter() {
            let lower = user_stars.min.unwrap_or_default();
            let upper = user_stars.max.map_or_else(|| "\u{221e}".to_owned(), |upper| format!("{upper:.1}"));
            add_suggestion(tree, "removing", &format!(" the {lower:.1} - {upper} star difficulty filter."), Action::ResetStarDifficulty);
        }
        if !filter.search_text().is_empty() {
            add_suggestion(tree, "searching online", &format!(" for \"{}\".", filter.search_text()), Action::SearchOnline);
        }
    }

    #[allow(dead_code)]
    fn parts(&self) -> (NodeId, NodeId, TextFlow) {
        (self.icon, self.flow, self.text_flow)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn offline_suggestions_dispatch_only_their_own_action() {
        let mut tree = Tree::new();
        let mut input = InputManager::new();
        let root = tree.root();
        tree.set_size(root, v2(800.0, 600.0));
        let link_colour = Color4::new(0.65, 0.78, 0.85, 1.0);
        let mut placeholder = NoResultsPlaceholder::build(&mut tree, &mut input, root, link_colour);
        let mut filter = FilterCriteria::new();
        filter.apply_queries("unmatched");
        filter.user_star_difficulty.min = Some(9.0);
        placeholder.set_filter(&mut tree, &filter, false);
        placeholder.set_shown(&mut tree, true);
        let links = placeholder.links.borrow().clone();
        assert_eq!(links.len(), 3);
        for (nodes, _) in &links {
            for &node in nodes {
                tree.set_size(node, v2(60.0, 20.0));
            }
        }
        let mut t = 1000.0;
        tree.set_clock_time(ClockId(0), t);
        tree.update();
        for ((nodes, _), expected) in links.into_iter().zip([Action::ClearSearch, Action::ResetStarDifficulty, Action::SearchOnline]) {
            let at = tree.to_screen_space(nodes[0], v2(1.0, 1.0));
            input.update(&mut tree, t, &[Input::MouseMove(at), Input::MouseButton(MouseButton::Left, true), Input::MouseButton(MouseButton::Left, false)]);
            assert_eq!(placeholder.take_action(), Some(expected));
            // hover highlights the link text to white
            t += 200.0;
            tree.set_clock_time(ClockId(0), t);
            tree.update();
            assert_eq!(tree.node(nodes[0]).colour.tl, SrgbColour(Color4::WHITE));
        }

        filter.apply_queries("stars>9");
        filter.user_star_difficulty = Default::default();
        placeholder.set_filter(&mut tree, &filter, false);
        assert!(placeholder.links.borrow().is_empty(), "a typed star query is separate from the user star bounds");
    }
}
