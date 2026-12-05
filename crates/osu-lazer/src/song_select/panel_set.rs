//! `PanelBeatmapSet`: the carousel panel of a beatmap set (title, artist, status, difficulty spread; the chevron when expanded).
//!
//! lazer: osu.Game/Screens/Select/PanelBeatmapSet.cs PanelBeatmapSet
//! lazer: osu.Game/Screens/Select/PanelSetBackground.cs PanelSetBackground

use super::data::SetInfo;
use super::panel::*;
use super::ui::*;
use super::widgets::*;
use osu_ui::*;

/// lazer: PanelBeatmapSet.HEIGHT
pub const HEIGHT: f32 = super::carousel::SET_HEIGHT;

pub struct SetPanel {
    pub core: PanelCore,
    chevron_background: NodeId,
    chevron_icon: NodeId,
    title: NodeId,
    artist: NodeId,
    status_pill: StatusPill,
    pub update_button: UpdateButton,
    pub spread: SpreadDisplay,
    expanded_applied: bool,
}

/// `PanelSetBackground`'s constructor and `load` (the picture is not loaded: shortcut, see `SetPanel::new`).
fn set_background(tree: &mut Tree, parent: NodeId, provider: &super::theme::OverlayColourProvider) -> NodeId {
    let bg = named(tree, parent, "PanelSetBackground");
    tree.set_relative_size_axes(bg, Axes::BOTH);
    tree.set_corner_radius(bg, CORNER_RADIUS);
    tree.set_masking(bg, true);
    tree.set_masking_smoothness(bg, 2.0);
    // children are in `Depth` order: higher depth first
    let b = tree.add_with_depth(bg, Kind::Box, 1.0);
    tree.set_relative_size_axes(b, Axes::BOTH);
    tree.set_size(b, v2(1.0, 1.0));
    tree.set_colour(b, gradient_h(provider.background3(), provider.background4()));
    let flow = tree.add_with_depth(bg, Kind::FillFlow, -1.0);
    tree.set_relative_size_axes(flow, Axes::BOTH);
    tree.set_direction(flow, FillDirection::Horizontal);
    // This makes the gradient not be perfectly horizontal, but diagonal at a ~40 degree angle
    tree.set_shear(flow, v2(0.8, 0.0));
    let b1 = fill_box(tree, flow);
    tree.set_colour(b1, ColourInfo::from_color4(black_a(0.5)));
    tree.set_width(b1, 0.4);
    let b2 = fill_box(tree, flow);
    tree.set_colour(b2, gradient_h(black_a(0.5), black_a(0.3)));
    tree.set_width(b2, 0.2);
    let b3 = fill_box(tree, flow);
    tree.set_colour(b3, gradient_h(black_a(0.3), black_a(0.2)));
    // Slightly more than 1.0 in total to account for shear.
    tree.set_width(b3, 0.45);
    bg
}

impl SetPanel {
    // lazer: PanelBeatmapSet..ctor, load
    // shortcut: `PanelSetBackground` never loads the beatmap's picture (the oracle's maps have none); upgrade when the app feeds pictures.
    pub fn new(tree: &mut Tree, input: &mut InputManager, env: &PanelEnv, parent: NodeId, id: u32, now: f64) -> SetPanel {
        let core = PanelCore::new(tree, input, env, parent, id, "PanelBeatmapSet", PanelKind::Set, HEIGHT, 20.0);
        let provider = env.provider;

        // Icon = chevronIcon: Container { Size = (0, 22), Child = SpriteIcon chevron }
        let chevron_icon = tree.add(core.icon_container, Kind::Container);
        tree.set_size(chevron_icon, v2(0.0, 22.0));
        let chevron = sprite_icon(tree, chevron_icon, env.glyphs.chevron_right.clone(), 8.0);
        tree.set_anchor(chevron, Anchor::CENTRE);
        tree.set_origin(chevron, Anchor::CENTRE);
        tree.set_x(chevron, 1.0);
        tree.set_colour(chevron, ColourInfo::from_color4(provider.background5()));

        // Background = chevronBackground
        let chevron_background = fill_box(tree, core.background_container);
        tree.set_colour(chevron_background, ColourInfo::from_color4(Color4::WHITE));
        tree.set_alpha(chevron_background, 0.0);

        let _bg = set_background(tree, core.content, &provider);

        let flow = tree.add(core.content, Kind::FillFlow);
        tree.set_auto_size_axes(flow, Axes::BOTH);
        tree.set_direction(flow, FillDirection::Vertical);
        tree.set_anchor(flow, Anchor::CENTRE_LEFT);
        tree.set_origin(flow, Anchor::CENTRE_LEFT);
        tree.set_padding(flow, MarginPadding { top: 7.5, left: 15.0, bottom: 13.0, right: 0.0 });
        let title = text(tree, flow, "", font(Typeface::TorusAlternate, 22.0, FontWeight::Bold));
        let artist = text(tree, flow, "", font(Typeface::Torus, 16.0, FontWeight::SemiBold));
        let row = tree.add(flow, Kind::FillFlow);
        tree.set_direction(row, FillDirection::Horizontal);
        tree.set_auto_size_axes(row, Axes::BOTH);
        tree.set_margin(row, MarginPadding { top: 4.0, ..MarginPadding::default() });
        let status_pill = StatusPill::new(tree, row, env.circulars, provider, 12.0, false);
        tree.set_origin(status_pill.root, Anchor::CENTRE_LEFT);
        tree.set_anchor(status_pill.root, Anchor::CENTRE_LEFT);
        tree.set_margin(status_pill.root, MarginPadding { right: 5.0, ..MarginPadding::default() });
        let update_button = UpdateButton::new(tree, input, row, env.glyphs, env.hover_playback);
        tree.set_anchor(update_button.root, Anchor::CENTRE_LEFT);
        tree.set_origin(update_button.root, Anchor::CENTRE_LEFT);
        tree.set_margin(update_button.root, MarginPadding { right: 5.0, top: -2.0, ..MarginPadding::default() });
        let spread = SpreadDisplay::new(tree, input, row, env.glyphs, env.circulars, env.hover_playback);

        let mut p = SetPanel { core, chevron_background, chevron_icon, title, artist, status_pill, update_button, spread, expanded_applied: false };
        p.core.load_complete(tree, now);
        // LoadComplete: Expanded.BindValueChanged(_ => onExpanded(), true)
        p.on_expanded(tree);
        p
    }

    /// `PrepareForUse`: the texts, the status and the spread from the set.
    pub fn prepare(&mut self, tree: &mut Tree, now: f64, depth_layer: i32, set: &SetInfo, visible: &[bool]) {
        self.core.prepare_for_use(tree, now, depth_layer);
        tree.set_text(self.title, &set.title);
        tree.set_text(self.artist, &set.artist);
        self.status_pill.set_status(tree, set.status);
        let items: Vec<SpreadItem> =
            set.difficulties.iter().enumerate().filter(|(_, d)| d.ruleset == 0).map(|(i, d)| SpreadItem { stars: d.star_rating, visible: visible.get(i).copied().unwrap_or(true) }).collect();
        self.spread.set_items(tree, &items);
        self.spread.set_expanded(tree, self.core.expanded);
    }

    /// The spread after new star ratings (or a new visibility): the same items as `prepare` builds.
    pub fn set_spread(&mut self, tree: &mut Tree, set: &SetInfo, visible: &[bool]) {
        let items: Vec<SpreadItem> =
            set.difficulties.iter().enumerate().filter(|(_, d)| d.ruleset == 0).map(|(i, d)| SpreadItem { stars: d.star_rating, visible: visible.get(i).copied().unwrap_or(true) }).collect();
        self.spread.set_items(tree, &items);
        self.spread.set_expanded(tree, self.core.expanded);
    }

    pub fn set_expanded(&mut self, tree: &mut Tree, now: f64, v: bool) {
        let before = self.core.expanded;
        self.core.set_expanded(tree, now, v);
        if before != v {
            self.on_expanded(tree);
        }
    }

    /// `PanelBeatmapSet.onExpanded`
    fn on_expanded(&mut self, tree: &mut Tree) {
        self.expanded_applied = self.core.expanded;
        if self.core.expanded {
            tree.apply_op(self.chevron_background, Op::FadeIn { duration: DURATION / 2.0, easing: Easing::OutQuint });
            tree.apply_op(self.chevron_icon, Op::ResizeWidthTo { width: 18.0, duration: DURATION * 1.5, easing: Easing::OutElasticQuarter });
            tree.apply_op(self.chevron_icon, Op::FadeTo { alpha: 1.0, duration: DURATION, easing: Easing::OutQuint });
        } else {
            tree.apply_op(self.chevron_background, Op::FadeOut { duration: DURATION, easing: Easing::OutQuint });
            tree.apply_op(self.chevron_icon, Op::ResizeWidthTo { width: 0.0, duration: DURATION, easing: Easing::OutQuint });
            tree.apply_op(self.chevron_icon, Op::FadeTo { alpha: 0.0, duration: DURATION, easing: Easing::OutQuint });
        }
        self.spread.set_expanded(tree, self.core.expanded);
    }

    pub fn update(&mut self, tree: &mut Tree, now: f64) {
        self.core.update(tree, now);
    }
}
