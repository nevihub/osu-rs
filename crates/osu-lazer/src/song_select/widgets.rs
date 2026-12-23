//! The small widgets the panels hold: `OsuAnimatedButton` (the set panel's difficulty spread and update button), the online status pill and
//! the local rank display.
//!
//! lazer: osu.Game/Graphics/UserInterface/OsuAnimatedButton.cs OsuAnimatedButton
//! lazer: osu.Game/Screens/Select/PanelBeatmapSet.SpreadDisplay.cs PanelBeatmapSet.SpreadDisplay
//! lazer: osu.Game/Screens/Select/PanelUpdateBeatmapButton.cs PanelUpdateBeatmapButton
//! lazer: osu.Game/Beatmaps/Drawables/BeatmapSetOnlineStatusPill.cs BeatmapSetOnlineStatusPill
//! lazer: osu.Game/Screens/Select/PanelLocalRankDisplay.cs PanelLocalRankDisplay

use super::data::OnlineStatus;
use super::grouping::ScoreRank;
use crate::results::accuracy::DrawableRank;
use super::theme::{for_star_difficulty, OverlayColourProvider};
use super::ui::*;
use crate::hover::{add_hover_sounds, HoverSampleSet, LastHoverPlayback};
use osu_ui::*;
use std::cell::Cell;
use std::rc::Rc;

/// The nodes of an `OsuAnimatedButton`.
pub struct AnimatedButton {
    pub root: NodeId,
    /// `OsuClickableContainer.Content` (`.1`)
    pub clickable_content: NodeId,
    /// `OsuAnimatedButton.content`: where `Add` puts children
    pub content: NodeId,
    pub hover: NodeId,
    pub enabled: Rc<Cell<bool>>,
}

/// `new OsuAnimatedButton(sampleSet) { AutoSizeAxes = X, Height = height }`, `OsuAnimatedButton.load` and `LoadComplete` done.
pub fn animated_button(tree: &mut Tree, input: &mut InputManager, parent: NodeId, type_name: &'static str, height: f32, sample_set: HoverSampleSet, playback: &LastHoverPlayback) -> AnimatedButton {
    let root = named(tree, parent, type_name);
    let enabled = Rc::new(Cell::new(true));
    // OsuClickableContainer: HoverClickSounds first, then the content container
    add_hover_sounds(tree, input, root, sample_set, true, playback.clone(), enabled.clone());
    let clickable_content = tree.add(root, Kind::Container);
    // AutoSizeAxes = X: Content.RelativeSizeAxes = Both & ~X, Content.AutoSizeAxes = X
    tree.set_auto_size_axes(root, Axes::X);
    tree.set_height(root, height);
    tree.set_relative_size_axes(clickable_content, Axes::Y);
    tree.set_auto_size_axes(clickable_content, Axes::X);
    let content = tree.add(clickable_content, Kind::Container);
    tree.set_origin(content, Anchor::CENTRE);
    tree.set_anchor(content, Anchor::CENTRE);
    tree.set_corner_radius(content, 10.0);
    tree.set_corner_exponent(content, 2.5);
    tree.set_masking(content, true);
    tree.set_edge_effect(content, EdgeEffect { kind: EdgeEffectType::Shadow, radius: 5.0, roundness: 0.0, offset: Vec2::ZERO, colour: black_a(0.04), hollow: false });
    let hover = fill_box(tree, content);
    tree.set_colour(hover, ColourInfo::from_color4(white_a(0.1)));
    tree.set_blending(hover, BlendingParameters::ADDITIVE);
    tree.set_alpha(hover, 0.0);
    // load(): AutoSizeAxes != None -> content.RelativeSizeAxes = Both & ~AutoSizeAxes (Y), content.AutoSizeAxes = X
    tree.set_relative_size_axes(content, Axes::Y);
    tree.set_auto_size_axes(content, Axes::X);
    AnimatedButton { root, clickable_content, content, hover, enabled }
}

/// `BeatmapSetOnlineStatusPill`
pub struct StatusPill {
    pub root: NodeId,
    background: NodeId,
    text: NodeId,
    status: OnlineStatus,
    animated: bool,
    provider: OverlayColourProvider,
}

fn status_text(s: OnlineStatus) -> &'static str {
    match s {
        OnlineStatus::LocallyModified => "LOCALLY MODIFIED",
        OnlineStatus::None => "UNKNOWN",
        OnlineStatus::Graveyard => "GRAVEYARD",
        OnlineStatus::Wip => "WIP",
        OnlineStatus::Pending => "PENDING",
        OnlineStatus::Ranked => "RANKED",
        OnlineStatus::Approved => "APPROVED",
        OnlineStatus::Qualified => "QUALIFIED",
        OnlineStatus::Loved => "LOVED",
    }
}

/// lazer: OsuColour.ForBeatmapSetOnlineStatus
pub(crate) fn status_colour(s: OnlineStatus) -> Color4 {
    match s {
        OnlineStatus::None => Color4::new(188.0 / 255.0, 143.0 / 255.0, 143.0 / 255.0, 1.0),
        OnlineStatus::LocallyModified => Color4::new(1.0, 69.0 / 255.0, 0.0, 1.0),
        OnlineStatus::Ranked | OnlineStatus::Approved => hex_colour("b3ff66"),
        OnlineStatus::Loved => hex_colour("ff66ab"),
        OnlineStatus::Qualified => hex_colour("66ccff"),
        OnlineStatus::Pending => hex_colour("ffd966"),
        OnlineStatus::Wip => hex_colour("ff9966"),
        OnlineStatus::Graveyard => Color4::BLACK,
    }
}

impl StatusPill {
    /// `new BeatmapSetOnlineStatusPill { TextSize, Margin, Animated }` (the caller sets the margin and anchors).
    pub fn new(tree: &mut Tree, parent: NodeId, circulars: &Circulars, provider: OverlayColourProvider, text_size: f32, animated: bool) -> StatusPill {
        let root = named(tree, parent, "BeatmapSetOnlineStatusPill");
        tree.set_auto_size_axes(root, Axes::BOTH);
        tree.set_masking(root, true);
        circulars.add(root);
        tree.set_alpha(root, 0.0);
        let background = fill_box(tree, root);
        tree.set_colour(background, ColourInfo::from_color4(Color4::BLACK));
        let t = crate::hud::util::osu_text(tree, root, "", OsuFont::get_font(Typeface::Torus, text_size, FontWeight::Bold, false, false));
        tree.set_anchor(t, Anchor::CENTRE);
        tree.set_origin(t, Anchor::CENTRE);
        // TextPadding = new MarginPadding { Horizontal = 4, Bottom = 1 }
        tree.set_padding(t, MarginPadding { left: 4.0, right: 4.0, top: 0.0, bottom: 1.0 });
        let mut p = StatusPill { root, background, text: t, status: OnlineStatus::None, animated, provider };
        // LoadComplete: updateState, FinishTransforms
        p.update_state(tree);
        tree.finish_transforms(root, None);
        p
    }

    /// `Status = value`
    pub fn set_status(&mut self, tree: &mut Tree, status: OnlineStatus) {
        if self.status == status {
            return;
        }
        self.status = status;
        self.update_state(tree);
    }

    fn update_state(&mut self, tree: &mut Tree) {
        let mut duration = if self.animated { 400.0 } else { 0.0 };
        if self.status == OnlineStatus::None {
            tree.apply_op(self.root, Op::FadeOut { duration, easing: Easing::OutQuint });
            return;
        }
        // The autosize animation on this component is intended to animate horizontal sizing only: the duration applies once there is a size.
        // lazer: osu.Game BeatmapSetOnlineStatusPill.updateState
        if tree.draw_size(self.root).y > 0.0 {
            tree.set_auto_size_duration(self.root, duration as f32);
            tree.set_auto_size_easing(self.root, Easing::OutQuint);
        }
        tree.apply_op(self.root, Op::FadeIn { duration, easing: Easing::OutQuint });
        if tree.node(self.root).alpha == 0.0 {
            duration = 0.0;
        }
        let text_colour = if self.status == OnlineStatus::Graveyard { self.provider.background1() } else { self.provider.background3() };
        tree.apply_op(self.text, Op::FadeColour { colour: ColourInfo::from_color4(text_colour), duration, easing: Easing::OutQuint });
        tree.apply_op(self.background, Op::FadeColour { colour: ColourInfo::from_color4(status_colour(self.status)), duration, easing: Easing::OutQuint });
        tree.set_text(self.text, status_text(self.status));
    }
}

/// lazer: PanelLocalRankDisplay.cs PanelLocalRankDisplay.setRankFromScore
pub struct LocalRankDisplay {
    pub root: NodeId,
    updateable: NodeId,
    shown: Option<(ScoreRank, NodeId)>,
}

impl LocalRankDisplay {
    pub fn new(tree: &mut Tree, parent: NodeId) -> LocalRankDisplay {
        let root = named(tree, parent, "PanelLocalRankDisplay");
        tree.set_auto_size_axes(root, Axes::BOTH);
        let updateable = named(tree, root, "UpdateableRank");
        tree.set_size(updateable, v2(40.0, 20.0));
        tree.set_alpha(updateable, 0.0);
        LocalRankDisplay { root, updateable, shown: None }
    }

    /// The non-animated UpdateableRank changes immediately, including when a panel is reused.
    pub(super) fn set_rank(&mut self, tree: &mut Tree, rank: Option<ScoreRank>) {
        if self.shown.map(|(r, _)| r) == rank {
            return;
        }
        if let Some((_, old)) = self.shown.take() {
            tree.detach(old);
            tree.dispose(old);
        }
        tree.set_alpha(self.updateable, if rank.is_some() { 1.0 } else { 0.0 });
        self.shown = rank.map(|r| (r, DrawableRank::fixed(tree, self.updateable, r).root));
    }

    /// `HasRank`
    pub fn has_rank(&self) -> bool {
        self.shown.is_some()
    }
}

#[test]
fn local_rank_releases_its_space_when_the_panel_is_reused() {
    let mut tree = Tree::new();
    let parent = tree.root();
    tree.set_size(parent, v2(320.0, 120.0));
    let mut display = LocalRankDisplay::new(&mut tree, parent);
    tree.update();
    assert!(!display.has_rank());
    assert_eq!(tree.draw_size(display.root), Vec2::ZERO);
    display.set_rank(&mut tree, Some(ScoreRank::A));
    tree.update();
    let first = tree.node_count();
    assert!(display.has_rank());
    assert_eq!(tree.draw_size(display.root), v2(40.0, 20.0));
    for rank in [ScoreRank::A, ScoreRank::XH, ScoreRank::D, ScoreRank::S] {
        display.set_rank(&mut tree, Some(rank));
        tree.update();
        assert_eq!(display.shown.unwrap().0, rank);
        assert_eq!(tree.node(display.updateable).children.len(), 1);
        assert_eq!(tree.node_count(), first);
    }
    display.set_rank(&mut tree, None);
    tree.update();
    assert!(!display.has_rank());
    assert!(tree.node(display.updateable).children.is_empty());
    assert_eq!(tree.draw_size(display.root), Vec2::ZERO);
}

/// `PanelUpdateBeatmapButton` (hidden: every set of the library is up to date offline).
pub struct UpdateButton {
    pub root: NodeId,
}

impl UpdateButton {
    pub fn new(tree: &mut Tree, input: &mut InputManager, parent: NodeId, glyphs: &Glyphs, playback: &LastHoverPlayback) -> UpdateButton {
        let b = animated_button(tree, input, parent, "PanelUpdateBeatmapButton", 22.0, HoverSampleSet::Button, playback);
        // Content.Anchor = Content.Origin = Centre
        let progress = fill_box(tree, b.content);
        tree.set_colour(progress, ColourInfo::from_color4(Color4::WHITE));
        tree.set_alpha(progress, 0.2);
        tree.set_blending(progress, BlendingParameters::ADDITIVE);
        tree.set_width(progress, 0.0);
        let flow = tree.add(b.content, Kind::FillFlow);
        tree.set_padding(flow, MarginPadding { left: 5.0, right: 5.0, top: 3.0, bottom: 3.0 });
        tree.set_auto_size_axes(flow, Axes::BOTH);
        tree.set_direction(flow, FillDirection::Horizontal);
        tree.set_spacing(flow, v2(4.0, 4.0));
        let c = tree.add(flow, Kind::Container);
        tree.set_size(c, v2(12.0, 12.0));
        tree.set_anchor(c, Anchor::CENTRE_LEFT);
        tree.set_origin(c, Anchor::CENTRE_LEFT);
        let icon = sprite_icon(tree, c, glyphs.question_circle.clone(), 12.0);
        tree.set_anchor(icon, Anchor::CENTRE);
        tree.set_origin(icon, Anchor::CENTRE);
        let t = crate::hud::util::osu_text(tree, flow, "Update", font(Typeface::Torus, 16.0, FontWeight::SemiBold));
        tree.set_anchor(t, Anchor::CENTRE_LEFT);
        tree.set_origin(t, Anchor::CENTRE_LEFT);
        // beatmapChanged(): Alpha = AllBeatmapsUpToDate ? 0 : 1
        tree.set_alpha(b.root, 0.0);
        UpdateButton { root: b.root }
    }
}

/// One difficulty of the spread: its star rating and whether the filter shows it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SpreadItem {
    pub stars: f64,
    pub visible: bool,
}

/// `PanelBeatmapSet.SpreadDisplay`
pub struct SpreadDisplay {
    pub root: NodeId,
    button: AnimatedButton,
    flow: NodeId,
    icon: NodeId,
    glyphs: Glyphs,
    circulars: Circulars,
    expanded: bool,
    hovered: Rc<Cell<bool>>,
    items: Vec<SpreadItem>,
    /// The flow's children are made once and taken out of / put back into the flow (`detach` / `attach`), so a pooled panel that gets
    /// another set allocates nothing: the ruleset icon, the circles made so far, the two overflow counters, and what is in the flow now.
    ruleset_icon: Option<NodeId>,
    circle_pool: Vec<NodeId>,
    overflow: [Option<NodeId>; 2],
    in_flow: Vec<NodeId>,
    sorted: Vec<SpreadItem>,
}

impl SpreadDisplay {
    pub fn new(tree: &mut Tree, input: &mut InputManager, parent: NodeId, glyphs: &Glyphs, circulars: &Circulars, playback: &LastHoverPlayback) -> SpreadDisplay {
        let b = animated_button(tree, input, parent, "SpreadDisplay", 14.0, HoverSampleSet::Button, playback);
        tree.set_corner_radius(b.content, 5.0);
        // OsuAnimatedButton.hover: HoverColour = Transparent while not interactable
        tree.set_colour(b.hover, ColourInfo::from_color4(Color4::new(1.0, 1.0, 1.0, 0.0)));
        tree.set_anchor(b.root, Anchor::CENTRE_LEFT);
        tree.set_origin(b.root, Anchor::CENTRE_LEFT);
        let outer = tree.add(b.content, Kind::FillFlow);
        tree.set_auto_size_axes(outer, Axes::X);
        tree.set_relative_size_axes(outer, Axes::Y);
        tree.set_anchor(outer, Anchor::CENTRE_LEFT);
        tree.set_origin(outer, Anchor::CENTRE_LEFT);
        tree.set_direction(outer, FillDirection::Horizontal);
        tree.set_spacing(outer, v2(5.0, 5.0));
        tree.set_padding(outer, MarginPadding { left: 5.0, right: 5.0, top: 0.0, bottom: 0.0 });
        let flow = tree.add(outer, Kind::FillFlow);
        tree.set_auto_size_axes(flow, Axes::X);
        tree.set_relative_size_axes(flow, Axes::Y);
        tree.set_direction(flow, FillDirection::Horizontal);
        tree.set_spacing(flow, v2(1.0, 1.0));
        let icon = sprite_icon(tree, outer, glyphs.eye.clone(), 12.0);
        tree.set_anchor(icon, Anchor::CENTRE_LEFT);
        tree.set_origin(icon, Anchor::CENTRE_LEFT);
        tree.set_alpha(icon, 0.0);
        let hovered = Rc::new(Cell::new(false));
        {
            let hovered = hovered.clone();
            let enabled = b.enabled.clone();
            let (hover, icon) = (b.hover, icon);
            input.set_handler(
                b.root,
                Box::new(move |tree, _ctx, ev| match &ev.kind {
                    EventKind::Hover => {
                        hovered.set(true);
                        update_appearance(tree, hover, icon, enabled.get() && true);
                        if !enabled.get() {
                            return false;
                        }
                        tree.apply_op(hover, Op::FadeIn { duration: 500.0, easing: Easing::OutQuint });
                        true
                    }
                    EventKind::HoverLost => {
                        hovered.set(false);
                        update_appearance(tree, hover, icon, false);
                        if enabled.get() {
                            tree.apply_op(hover, Op::FadeOut { duration: 500.0, easing: Easing::OutQuint });
                        }
                        false
                    }
                    _ => false,
                }),
            );
        }
        tree.set_input(b.root, InputProps { handle_positional_input: true, ..InputProps::DEFAULT });
        SpreadDisplay { root: b.root, button: b, flow, icon, glyphs: glyphs.clone(), circulars: circulars.clone(), expanded: false, hovered, items: Vec::new(), ruleset_icon: None, circle_pool: Vec::new(), overflow: [None, None], in_flow: Vec::new(), sorted: Vec::new() }
    }

    /// `Expanded.Value = ...` (`updateEnabled`)
    pub fn set_expanded(&mut self, tree: &mut Tree, value: bool) {
        self.expanded = value;
        // Enabled = Expanded && scoped beatmap set not disabled && nothing scoped
        self.button.enabled.set(value);
        let _ = tree;
    }

    /// `BeatmapSet.Value = set` / `VisibleBeatmaps` changed: rebuilds the circles (`updateBeatmapSet`).
    pub fn set_items(&mut self, tree: &mut Tree, items: &[SpreadItem]) {
        if self.items == items {
            return;
        }
        self.items.clear();
        self.items.extend_from_slice(items);
        // everything that is in the flow leaves it (the nodes are kept for the next set)
        for &node in &self.in_flow {
            tree.detach(node);
        }
        self.in_flow.clear();
        let n = items.len();
        tree.apply_op(self.root, Op::FadeTo { alpha: if n > 0 { 1.0 } else { 0.0 }, duration: 200.0, easing: Easing::OutQuint });
        if n == 0 {
            return;
        }
        const MAX_BEFORE_COLLAPSING: usize = 12;
        let visible_count = items.iter().filter(|i| i.visible).count();
        let show_visible = visible_count <= MAX_BEFORE_COLLAPSING;
        let show_hidden = n <= MAX_BEFORE_COLLAPSING;
        // one ruleset (osu!standard): its icon, then the difficulties ordered by star rating
        let icon = match self.ruleset_icon {
            Some(icon) => {
                tree.attach(self.flow, icon);
                icon
            }
            None => {
                let icon = sprite_icon(tree, self.flow, self.glyphs.ruleset_osu.clone().or_else(|| self.glyphs.question_circle.clone()), 14.0);
                tree.set_anchor(icon, Anchor::CENTRE_LEFT);
                tree.set_origin(icon, Anchor::CENTRE_LEFT);
                self.ruleset_icon = Some(icon);
                icon
            }
        };
        self.in_flow.push(icon);
        let mut sorted = std::mem::take(&mut self.sorted);
        sorted.clear();
        sorted.extend_from_slice(items);
        sorted.sort_by(|a, b| a.stars.partial_cmp(&b.stars).unwrap_or(std::cmp::Ordering::Equal));
        let (mut overflow_visible, mut overflow_hidden) = (0, 0);
        let mut last_visible: Option<bool> = None;
        let mut used = 0;
        for it in &sorted {
            if (it.visible && show_visible) || (!it.visible && show_hidden) {
                let c = match self.circle_pool.get(used) {
                    Some(&c) => {
                        tree.attach(self.flow, c);
                        c
                    }
                    None => {
                        let c = circle(tree, self.flow, &self.circulars);
                        tree.set_anchor(c, Anchor::CENTRE_LEFT);
                        tree.set_origin(c, Anchor::CENTRE_LEFT);
                        self.circle_pool.push(c);
                        c
                    }
                };
                used += 1;
                self.in_flow.push(c);
                tree.set_size(c, if it.visible { v2(7.0, 12.0) } else { v2(5.0, 10.0) });
                tree.set_alpha(c, if it.visible { 1.0 } else { 0.5 });
                tree.set_colour(c, ColourInfo::from_color4(for_star_difficulty(it.stars)));
                let left = if last_visible.is_some() && last_visible != Some(it.visible) { 1.0 } else { 0.0 };
                tree.set_margin(c, MarginPadding { left, right: 0.0, top: 0.0, bottom: 0.0 });
                last_visible = Some(it.visible);
            } else if it.visible {
                overflow_visible += 1;
            } else {
                overflow_hidden += 1;
            }
        }
        self.sorted = sorted;
        for (slot, count) in [(0usize, overflow_visible), (1, overflow_hidden)] {
            if count == 0 {
                continue;
            }
            let t = match self.overflow[slot] {
                Some(t) => {
                    tree.attach(self.flow, t);
                    t
                }
                None => {
                    let t = text(tree, self.flow, "", style_caption2());
                    tree.set_anchor(t, Anchor::CENTRE_LEFT);
                    tree.set_origin(t, Anchor::CENTRE_LEFT);
                    if slot == 1 {
                        tree.set_alpha(t, 0.7);
                    }
                    self.overflow[slot] = Some(t);
                    t
                }
            };
            self.in_flow.push(t);
            if slot == 0 {
                tree.set_text_fmt(t, format_args!("{count}"));
            } else {
                tree.set_text_fmt(t, format_args!("+{count}"));
            }
        }
    }

    pub fn hovered(&self) -> bool {
        self.hovered.get()
    }

    pub fn icon(&self) -> NodeId {
        self.icon
    }
}

/// `SpreadDisplay.updateAppearance`
fn update_appearance(tree: &mut Tree, hover: NodeId, icon: NodeId, interactable: bool) {
    let c = if interactable { white_a(0.1) } else { Color4::new(1.0, 1.0, 1.0, 0.0) };
    tree.set_colour(hover, ColourInfo::from_color4(c));
    tree.apply_op(icon, Op::FadeTo { alpha: if interactable { 1.0 } else { 0.0 }, duration: 200.0, easing: Easing::OutQuint });
}
