//! `PanelBeatmapSet`: the carousel panel of a beatmap set (title, artist, status, difficulty spread; the chevron when expanded).
//!
//! lazer: osu.Game/Screens/Select/PanelBeatmapSet.cs PanelBeatmapSet
//! lazer: osu.Game/Screens/Select/PanelSetBackground.cs PanelSetBackground

use super::data::SetInfo;
use super::panel::*;
use super::panel_background::{build_background, PanelBackground};
use super::ui::*;
use super::widgets::*;
use osu_ui::*;

/// lazer: PanelBeatmapSet.HEIGHT
pub const HEIGHT: f32 = super::carousel::SET_HEIGHT;

pub struct SetPanel {
    pub core: PanelCore,
    /// `PanelSetBackground` (the picture behind the text)
    pub background: PanelBackground,
    chevron_background: NodeId,
    chevron_icon: NodeId,
    title: NodeId,
    artist: NodeId,
    status_pill: StatusPill,
    pub update_button: UpdateButton,
    pub spread: SpreadDisplay,
    expanded_applied: bool,
    /// the spread's items, kept between calls so that a pooled panel's `prepare` allocates nothing
    items: Vec<SpreadItem>,
}

impl SetPanel {
    // lazer: PanelBeatmapSet..ctor, load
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

        let background = build_background(tree, core.content, &provider);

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

        let mut p = SetPanel { core, background, chevron_background, chevron_icon, title, artist, status_pill, update_button, spread, expanded_applied: false, items: Vec::new() };
        PanelCore::keep_updating(tree, p.core.root);
        p.core.load_complete(tree, now);
        // LoadComplete: Expanded.BindValueChanged(_ => onExpanded(), true)
        p.on_expanded(tree);
        p
    }

    /// `PrepareForUse`: the texts, the status and the spread from the set; `set_index` is the set's index in the
    /// caller's list (its background key's set half). The background assignment lands 50 ms later (`assign`).
    /// lazer: PanelBeatmapSet.cs `titleText.Text = new RomanisableString(beatmapSet.Metadata.TitleUnicode, beatmapSet.Metadata.Title)` (and the artist likewise): the localisation preference picks the side.
    #[allow(clippy::too_many_arguments)] // mirrors `PrepareForUse`'s inputs (set, visible difficulties, background key, localisation preference)
    pub fn prepare(&mut self, tree: &mut Tree, now: f64, depth_layer: i32, set: &SetInfo, stars: &[f64], visible: &[bool], set_index: u32, prefer_unicode: bool) {
        self.core.prepare_for_use(tree, now, depth_layer);
        let file = super::panel_background::set_background_file(set);
        self.background.assign(tree, file.map(|file| super::panel_background::BgKey { set: set_index, file }), now);
        self.set_texts(tree, set, prefer_unicode);
        self.status_pill.set_status(tree, set.status);
        self.set_spread(tree, set, stars, visible);
    }

    /// The title and artist texts for the localisation preference (`FrameworkSetting.ShowUnicode` changed): only the two text nodes, no spread or background work.
    pub fn set_texts(&mut self, tree: &mut Tree, set: &SetInfo, prefer_unicode: bool) {
        tree.set_text(self.title, set.display_title(prefer_unicode));
        tree.set_text(self.artist, set.display_artist(prefer_unicode));
    }

    /// The spread after new star ratings (or a new visibility): the same items as `prepare` builds.
    pub fn set_spread(&mut self, tree: &mut Tree, set: &SetInfo, stars: &[f64], visible: &[bool]) {
        self.items.clear();
        self.items.extend(set.difficulties.iter().enumerate().zip(stars).filter(|((_, d), _)| d.rare().ruleset == 0).map(|((i, _), &stars)| SpreadItem { stars, visible: visible.get(i).copied().unwrap_or(true) }));
        self.spread.set_items(tree, &self.items);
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

    /// `PanelSetBackground.Update`/`loadContentIfRequired` for this panel: the picture key to load, once its centre-out delay elapsed.
    pub fn update_background(&mut self, tree: &mut Tree, now: f64, dt: f64, carousel_centre_y: f32, carousel_height: f32, panel_centre_y: f32) -> Option<super::panel_background::BgKey> {
        self.background.update(tree, now, dt, carousel_centre_y, carousel_height, panel_centre_y)
    }

    /// The load callback's sprite joins this panel's background (`PanelBeatmapBackground`).
    pub fn set_picture(&mut self, tree: &mut Tree, texture: Texture, on_screen: bool) {
        self.background.set_picture(tree, texture, on_screen);
    }
}
