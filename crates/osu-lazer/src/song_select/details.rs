//! `BeatmapDetailsArea`: the local scores area under the title wedge.
//!
//! lazer: osu.Game/Screens/Select/BeatmapDetailsArea.cs, BeatmapDetailsArea.Header.cs, BeatmapDetailsArea.WedgeSelector.cs, BeatmapLeaderboardWedge.cs
//!
//! shortcut: only the Ranking tab with the Local scope is built (the config default of the oracle run); the Details tab (`BeatmapMetadataWedge`) and
//! the online scopes are out of scope, so the tab and scope selection do not switch anything yet. The strip under the selected tab is placed
//! directly instead of moving over 300 ms. Local scores are not read (there is no score store yet): the wedge shows its "No records yet!" placeholder.
//! Upgrade when scores exist (`BeatmapLeaderboardScore` rows go under `scores`).

use super::filter_control::{centre, rel, sheared_button, sheared_dropdown, wedge_background, Dropdown, MenuItems};
use super::menu::{context_menu, osu_scroll_container};
use super::screen::{shear_aligning_wrapper, Env, SHEAR};
use super::ui::{circle, col, font, named};
use super::wedge::WEDGE_CONTENT_MARGIN;
use crate::hover::{add_hover_sounds, HoverSampleSet};
use crate::text::{add_osu_text_flow, osu_text_flow_add_text};
use osu_ui::*;
use std::cell::Cell;
use std::rc::Rc;

/// lazer: BeatmapLeaderboardWedge `personal_best_height`
const PERSONAL_BEST_HEIGHT: f32 = 112.0;
/// lazer: BeatmapLeaderboardWedge `scores_scroll_top_padding` / `scores_scroll_left_padding`
const SCORES_SCROLL_TOP_PADDING: f32 = 5.0;
const SCORES_SCROLL_LEFT_PADDING: f32 = 80.0;
/// lazer: BeatmapLeaderboardScore.HEIGHT
const LEADERBOARD_SCORE_HEIGHT: f32 = 50.0;
/// lazer: BeatmapDetailsArea.load `header_height`
const HEADER_HEIGHT: f32 = 35.0;

pub struct DetailsArea {
    pub root: NodeId,
    /// the two `ShearAligningWrapper`s (content, header) the screen's update keeps aligned
    pub wrappers: Vec<NodeId>,
    strip: NodeId,
    ranking_tab: NodeId,
    ranking_text: NodeId,
    dropdowns: Vec<Dropdown>,
}

impl DetailsArea {
    /// lazer: BeatmapDetailsArea.load
    pub fn build(tree: &mut Tree, input: &mut InputManager, parent: NodeId, env: &Env) -> DetailsArea {
        let root = named(tree, parent, "BeatmapDetailsArea");
        tree.set_relative_size_axes(root, Axes::X);

        let header_wrapper = shear_aligning_wrapper(tree, root, Axes::X);
        let header = named(tree, header_wrapper, "Header");
        tree.set_shear(header, v2(-SHEAR.x, 0.0));
        tree.set_relative_size_axes(header, Axes::X);
        tree.set_height(header, HEADER_HEIGHT);
        let (strip, ranking_tab, ranking_text, dropdowns) = build_header(tree, input, header, env);

        let content_wrapper = shear_aligning_wrapper(tree, root, Axes::BOTH);
        tree.change_child_depth(content_wrapper, 1.0);
        let content = tree.add(content_wrapper, Kind::Container);
        tree.set_shear(content, v2(-SHEAR.x, 0.0));
        tree.set_padding(content, MarginPadding { top: HEADER_HEIGHT, ..MarginPadding::default() });
        rel(tree, content, Axes::BOTH);
        build_leaderboard_wedge(tree, content, env);

        DetailsArea { root, wrappers: vec![content_wrapper, header_wrapper], strip, ranking_tab, ranking_text, dropdowns }
    }

    /// lazer: ShearAligningWrapper.Update of both wrappers and WedgeSelector.updateDisplay (the strip under the selected tab).
    pub fn update(&mut self, tree: &mut Tree) {
        for w in self.wrappers.clone() {
            super::screen::update_shear_aligning(tree, w);
        }
        for dd in &self.dropdowns {
            dd.update(tree);
        }
        // strip.MoveToX(SelectedTab.Text.ToSpaceOfOtherDrawable(Vector2.Zero, this).X), strip.ResizeWidthTo(SelectedTab.Text.Width)
        let x = tree.node(self.ranking_tab).position.x + tree.node(self.ranking_text).position.x;
        let w = tree.draw_size(self.ranking_text).x;
        tree.set_x(self.strip, x);
        tree.set_width(self.strip, w);
    }
}

/// lazer: BeatmapDetailsArea.Header.load
fn build_header(tree: &mut Tree, input: &mut InputManager, header: NodeId, env: &Env) -> (NodeId, NodeId, NodeId, Vec<Dropdown>) {
    let p = env.provider;
    let pad = tree.add(header, Kind::Container);
    rel(tree, pad, Axes::BOTH);
    tree.set_padding(pad, MarginPadding { left: WEDGE_CONTENT_MARGIN, right: 5.0, ..MarginPadding::default() });

    // WedgeSelector<Selection>(20f)
    let selector = named(tree, pad, "WedgeSelector");
    tree.set_anchor(selector, Anchor::CENTRE_LEFT);
    tree.set_origin(selector, Anchor::CENTRE_LEFT);
    tree.set_size(selector, v2(200.0, 22.0));
    tree.set_margin(selector, MarginPadding { top: 2.0, ..MarginPadding::default() });
    let strip = circle(tree, selector, &env.circulars);
    tree.set_anchor(strip, Anchor::BOTTOM_LEFT);
    tree.set_origin(strip, Anchor::BOTTOM_LEFT);
    tree.set_height(strip, 2.0);
    tree.set_colour(strip, col(p.highlight1()));
    let tabs = tree.add(selector, Kind::FillFlow);
    tree.set_type_name(tabs, "TabFillFlowContainer");
    rel(tree, tabs, Axes::BOTH);
    tree.set_masking(tabs, true);
    tree.set_corner_radius(tabs, 0.0);
    tree.set_direction(tabs, FillDirection::Horizontal);
    tree.set_spacing(tabs, v2(20.0, 0.0));
    let mut ranking = (tabs, tabs);
    for (i, (label, active)) in [("Details", false), ("Ranking", true)].into_iter().enumerate() {
        // WedgeSelector.TabItem
        let item = named(tree, tabs, "TabItem");
        tree.set_auto_size_axes(item, Axes::BOTH);
        let t = tree.add(item, Kind::Text);
        crate::text::init_osu_sprite_text(tree, t);
        centre(tree, t);
        tree.set_text(t, label);
        tree.set_font(t, font(Typeface::Torus, 16.0, if active { FontWeight::SemiBold } else { FontWeight::Regular }));
        tree.set_colour(t, col(if active { p.content1() } else { p.content2() }));
        add_hover_sounds(tree, input, item, HoverSampleSet::TabSelect, false, env.hover_playback.clone(), Rc::new(Cell::new(true)));
        if i == 1 {
            ranking = (item, t);
        }
    }

    // leaderboardControls
    let controls = tree.add(pad, Kind::FillFlow);
    tree.set_anchor(controls, Anchor::CENTRE_RIGHT);
    tree.set_origin(controls, Anchor::CENTRE_RIGHT);
    rel(tree, controls, Axes::X);
    tree.set_height(controls, 30.0);
    tree.set_spacing(controls, v2(5.0, 0.0));
    tree.set_direction(controls, FillDirection::Horizontal);
    tree.set_padding(controls, MarginPadding { left: 258.0, ..MarginPadding::default() });

    // selectedModsToggle
    let toggle_root = tree.add(controls, Kind::Container);
    let toggle = sheared_button(tree, input, toggle_root, env, "Selected Mods", true, false);
    tree.set_anchor(toggle.root, Anchor::CENTRE_RIGHT);
    tree.set_origin(toggle.root, Anchor::CENTRE_RIGHT);
    tree.set_auto_size_axes(toggle.root, Axes::X);
    tree.set_height(toggle.root, 30.0);
    // Eyeballed to make spacing match.
    tree.set_margin(toggle.root, MarginPadding { left: -9.2, ..MarginPadding::default() });
    tree.set_relative_size_axes(toggle.content, Axes::Y);
    tree.set_auto_size_axes(toggle.content, Axes::X);

    // sortDropdown (LeaderboardSortMode: Score, Accuracy, Max Combo, Misses, Date)
    let sort_root = tree.add(controls, Kind::Container);
    let sort = sheared_dropdown(tree, input, sort_root, env, "ShearedDropdown", "Sort", "Score", MenuItems::Sheared(&["Score", "Accuracy", "Max Combo", "Misses", "Date"], 30.0));
    tree.set_anchor(sort_root, Anchor::TOP_RIGHT);
    tree.set_origin(sort_root, Anchor::TOP_RIGHT);
    tree.set_width(sort_root, 0.4);

    // scopeDropdown (BeatmapLeaderboardScope; shortcut: the online scopes are listed but cannot work offline)
    let scope_root = tree.add(controls, Kind::Container);
    let scope = sheared_dropdown(tree, input, scope_root, env, "ScopeDropdown", "Scope", "Local", MenuItems::Sheared(&["Local", "Global", "Country", "Friend", "Team"], 30.0));
    tree.set_anchor(scope_root, Anchor::TOP_RIGHT);
    tree.set_origin(scope_root, Anchor::TOP_RIGHT);
    tree.set_width(scope_root, 0.4);

    (strip, ranking.0, ranking.1, vec![sort, scope])
}

/// lazer: BeatmapLeaderboardWedge.load with no scores: the empty scroll, the hidden personal best, the "No records yet!" placeholder and the hidden loading layer.
fn build_leaderboard_wedge(tree: &mut Tree, parent: NodeId, env: &Env) {
    let p = env.provider;
    let wedge = named(tree, parent, "BeatmapLeaderboardWedge");
    rel(tree, wedge, Axes::BOTH);
    let ctx = named(tree, wedge, "OsuContextMenuContainer");
    rel(tree, ctx, Axes::BOTH);
    let content = tree.add(ctx, Kind::Container);
    rel(tree, content, Axes::BOTH);

    // scoresScroll: ScrollbarVisible = false, Shear = OsuGame.SHEAR
    let (scroll, scroll_content, bar) = osu_scroll_container(tree, content);
    tree.set_shear(scroll, SHEAR);
    tree.set_masking(scroll, true);
    tree.set_corner_radius(scroll, 0.0);
    // ScrollbarVisible = false; the bar has been sized to the visible share of the content (all of it)
    tree.set_alpha(bar, 0.0);
    tree.set_size(bar, v2(10.0, 1.0));
    let scores = tree.add(scroll_content, Kind::Container);
    rel(tree, scores, Axes::X);
    tree.set_auto_size_axes(scores, Axes::Y);
    tree.set_padding(scores, MarginPadding { top: SCORES_SCROLL_TOP_PADDING, left: SCORES_SCROLL_LEFT_PADDING, bottom: LEADERBOARD_SCORE_HEIGHT * 3.0, ..MarginPadding::default() });

    // personalBestDisplay: hidden until the user has a score
    let pb = tree.add(content, Kind::Container);
    tree.set_anchor(pb, Anchor::BOTTOM_LEFT);
    tree.set_origin(pb, Anchor::BOTTOM_LEFT);
    rel(tree, pb, Axes::X);
    tree.set_height(pb, PERSONAL_BEST_HEIGHT);
    tree.set_shear(pb, SHEAR);
    tree.set_margin(pb, MarginPadding { left: -40.0, ..MarginPadding::default() });
    tree.set_corner_radius(pb, 10.0);
    tree.set_masking(pb, true);
    tree.set_position(pb, v2(-100.0, 1.0));
    tree.set_alpha(pb, 0.0);
    let _bg = wedge_background(tree, pb, &p, false);
    let pb_ctx = named(tree, pb, "OsuContextMenuContainer");
    tree.set_shear(pb_ctx, v2(-SHEAR.x, 0.0));
    rel(tree, pb_ctx, Axes::BOTH);
    let pb_content = tree.add(pb_ctx, Kind::Container);
    rel(tree, pb_content, Axes::BOTH);
    let pb_inner = tree.add(pb_content, Kind::Container);
    rel(tree, pb_inner, Axes::X);
    tree.set_auto_size_axes(pb_inner, Axes::Y);
    tree.set_padding(pb_inner, MarginPadding { top: 5.0, bottom: 5.0, left: 70.0, right: 10.0 });
    // The hidden personal best has laid out once: the padding plus the score container's margin. shortcut: fixed height, when it shows scores it is auto sized again
    tree.set_auto_size_axes(pb_inner, Axes::NONE);
    tree.set_height(pb_inner, 30.0);
    let pb_text = crate::hud::util::osu_text(tree, pb_inner, "", font(Typeface::Torus, 14.0, FontWeight::SemiBold));
    tree.set_colour(pb_text, col(p.content2()));
    let pb_score = tree.add(pb_inner, Kind::Container);
    rel(tree, pb_score, Axes::X);
    tree.set_auto_size_axes(pb_score, Axes::Y);
    tree.set_margin(pb_score, MarginPadding { top: 20.0, ..MarginPadding::default() });
    let _ = context_menu(tree, pb_ctx, env, false);

    // placeholderContainer with the MessagePlaceholder for "No records yet!"
    let ph_container = tree.add(content, Kind::Container);
    centre(tree, ph_container);
    rel(tree, ph_container, Axes::BOTH);
    message_placeholder(tree, ph_container, "No records yet!");

    // loading: hidden (StartHidden)
    let loading = named(tree, content, "LoadingLayer");
    rel(tree, loading, Axes::BOTH);
    centre(tree, loading);
    tree.set_alpha(loading, 0.0);

    let _ = context_menu(tree, ctx, env, true);
}

/// lazer: MessagePlaceholder (a `Placeholder`: an `OsuTextFlowContainer`) with its exclamation icon and the message.
fn message_placeholder(tree: &mut Tree, parent: NodeId, message: &str) -> TextFlow {
    let flow = add_osu_text_flow(tree, parent);
    tree.set_type_name(flow.outer, "MessagePlaceholder");
    centre(tree, flow.outer);
    tree.set_padding(flow.outer, MarginPadding { left: 20.0, right: 20.0, top: 20.0, bottom: 20.0 });
    tree.set_relative_size_axes(flow.outer, Axes::X);
    tree.set_width(flow.outer, 1.0);
    tree.set_text_flow_auto_size_axes(flow, Axes::Y);
    tree.set_text_anchor(flow, Anchor::TOP_CENTRE);
    let f = font(Typeface::Torus, 22.0, FontWeight::Regular);
    // AddIcon(FontAwesome.Solid.ExclamationCircle, cp => cp.Padding = new MarginPadding { Right = 10 })
    let icon = osu_text_flow_add_text(tree, flow, "\u{f06a}", &f, None);
    for n in icon {
        tree.set_padding(n, MarginPadding { right: 10.0, ..MarginPadding::default() });
    }
    osu_text_flow_add_text(tree, flow, message, &f, None);
    flow
}
