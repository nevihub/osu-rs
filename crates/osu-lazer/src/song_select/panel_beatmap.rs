//! `PanelBeatmap`: the carousel panel of one difficulty of the expanded set.
//!
//! lazer: osu.Game/Screens/Select/PanelBeatmap.cs PanelBeatmap

use super::data::{DifficultyInfo, SetInfo};
use super::panel::*;
use super::star::{StarCounter, StarRatingDisplay, StarRatingDisplaySize};
use super::ui::*;
use super::widgets::LocalRankDisplay;
use osu_ui::*;

/// lazer: PanelBeatmap.HEIGHT
pub const HEIGHT: f32 = super::carousel::BEATMAP_HEIGHT;

pub struct BeatmapPanel {
    pub core: PanelCore,
    star_counter: StarCounter,
    difficulty_icon: NodeId,
    difficulty_text: NodeId,
    author_text: NodeId,
    star_rating: StarRatingDisplay,
    pub(super) local_rank: LocalRankDisplay,
    main_fill: NodeId,
    background_border: NodeId,
    background_tint: NodeId,
    triangles: NodeId,
    icon_colour: Option<Color4>,
    /// `AccentColour` of the last `Update` (`AccentColour != diffColour`)
    shown_accent: Option<Color4>,
}

/// The ruleset icon of the difficulty: `OsuRuleset.CreateIcon()` is a `SpriteIcon` with the `ruleset-osu` glyph (90 x 90).
pub fn ruleset_icon(tree: &mut Tree, parent: NodeId, glyph: Option<osu_ui::Texture>) -> NodeId {
    sprite_icon(tree, parent, glyph, 90.0)
}

impl BeatmapPanel {
    // lazer: PanelBeatmap..ctor, load
    pub fn new(tree: &mut Tree, input: &mut InputManager, env: &PanelEnv, parent: NodeId, id: u32, now: f64) -> BeatmapPanel {
        let core = PanelCore::new(tree, input, env, parent, id, "PanelBeatmap", PanelKind::Beatmap, HEIGHT, 60.0);
        let provider = env.provider;

        // Icon = difficultyIcon
        let difficulty_icon = named(tree, core.icon_container, "ConstrainedIconContainer");
        tree.set_size(difficulty_icon, v2(9.0, 9.0));
        tree.set_margin(difficulty_icon, MarginPadding { left: 2.5, right: 1.5, top: 0.0, bottom: 0.0 });
        tree.set_colour(difficulty_icon, ColourInfo::from_color4(provider.background5()));
        let _icon = ruleset_icon(tree, difficulty_icon, env.glyphs.ruleset_osu.clone());

        // Background = backgroundBorder
        let background_border = fill_box(tree, core.background_container);

        let bg = fill_box(tree, core.content);
        tree.set_colour(bg, gradient_h(provider.background3(), provider.background4()));
        let background_tint = fill_box(tree, core.content);
        let triangles = tree.add(core.content, Kind::Triangles);
        tree.set_relative_size_axes(triangles, Axes::BOTH);
        {
            let st = tree.triangles_mut(triangles);
            st.scale_adjust = 1.2;
            st.thickness = 0.01;
            st.velocity = 0.3;
        }
        tree.set_triangles_rng(triangles, Box::new(crate::rng::next_single));

        let outer = tree.add(core.content, Kind::FillFlow);
        tree.set_auto_size_axes(outer, Axes::BOTH);
        tree.set_anchor(outer, Anchor::CENTRE_LEFT);
        tree.set_origin(outer, Anchor::CENTRE_LEFT);
        tree.set_spacing(outer, v2(5.0, 5.0));
        tree.set_margin(outer, MarginPadding { left: 6.5, ..MarginPadding::default() });
        tree.set_direction(outer, FillDirection::Horizontal);

        let local_rank = LocalRankDisplay::new(tree, outer);
        tree.set_scale(local_rank.root, v2(0.8, 0.8));
        tree.set_origin(local_rank.root, Anchor::CENTRE_LEFT);
        tree.set_anchor(local_rank.root, Anchor::CENTRE_LEFT);

        let main_fill = tree.add(outer, Kind::FillFlow);
        tree.set_anchor(main_fill, Anchor::CENTRE_LEFT);
        tree.set_origin(main_fill, Anchor::CENTRE_LEFT);
        tree.set_direction(main_fill, FillDirection::Vertical);
        tree.set_auto_size_axes(main_fill, Axes::BOTH);
        tree.set_padding(main_fill, MarginPadding { bottom: 3.5, ..MarginPadding::default() });

        let top = tree.add(main_fill, Kind::FillFlow);
        tree.set_direction(top, FillDirection::Horizontal);
        tree.set_auto_size_axes(top, Axes::BOTH);
        tree.set_padding(top, MarginPadding { bottom: 4.0, ..MarginPadding::default() });
        let semibold = |size| font(Typeface::Torus, size, FontWeight::SemiBold);
        let variant = text(tree, top, "", semibold(16.0));
        tree.set_anchor(variant, Anchor::BOTTOM_LEFT);
        tree.set_origin(variant, Anchor::BOTTOM_LEFT);
        tree.set_alpha(variant, 0.0);
        let difficulty_text = text(tree, top, "", semibold(16.0));
        tree.set_anchor(difficulty_text, Anchor::BOTTOM_LEFT);
        tree.set_origin(difficulty_text, Anchor::BOTTOM_LEFT);
        tree.set_margin(difficulty_text, MarginPadding { right: 3.0, ..MarginPadding::default() });
        let author_text = text(tree, top, "", semibold(14.0));
        tree.set_colour(author_text, ColourInfo::from_color4(provider.content2()));
        tree.set_anchor(author_text, Anchor::BOTTOM_LEFT);
        tree.set_origin(author_text, Anchor::BOTTOM_LEFT);

        let bottom = tree.add(main_fill, Kind::FillFlow);
        tree.set_direction(bottom, FillDirection::Horizontal);
        tree.set_spacing(bottom, v2(3.0, 3.0));
        tree.set_auto_size_axes(bottom, Axes::BOTH);
        let star_rating = StarRatingDisplay::new(tree, bottom, env.glyphs, env.circulars, StarRatingDisplaySize::Small, true);
        tree.set_origin(star_rating.root, Anchor::CENTRE_LEFT);
        tree.set_anchor(star_rating.root, Anchor::CENTRE_LEFT);
        tree.set_scale(star_rating.root, v2(0.875, 0.875));
        let star_counter = StarCounter::new(tree, bottom, env.glyphs);
        tree.set_anchor(star_counter.root, Anchor::CENTRE_LEFT);
        tree.set_origin(star_counter.root, Anchor::CENTRE_LEFT);
        tree.set_scale(star_counter.root, v2(0.4, 0.4));

        let mut p = BeatmapPanel {
            core,
            star_counter,
            difficulty_icon,
            difficulty_text,
            author_text,
            star_rating,
            local_rank,
            main_fill,
            background_border,
            background_tint,
            triangles,
            icon_colour: None,
            shown_accent: None,
        };
        PanelCore::keep_updating(tree, p.core.root);
        p.core.load_complete(tree, now);
        p
    }

    /// `PrepareForUse` (`computeStarRating` included: the difficulty cache answers at once here).
    pub fn prepare(&mut self, tree: &mut Tree, now: f64, depth_layer: i32, set: &SetInfo, diff: &DifficultyInfo, stars: f64) {
        self.core.prepare_for_use(tree, now, depth_layer);
        tree.set_text(self.difficulty_text, &diff.name);
        tree.set_text_fmt(self.author_text, format_args!("mapped by {}", set.author_of(diff)));
        self.star_rating.set_current(tree, stars, now);
        self.star_counter.set_current(tree, stars as f32);
    }

    /// A new star rating for the difficulty on show (the app's background rater finished it).
    pub fn set_stars(&mut self, tree: &mut Tree, now: f64, stars: f64) {
        self.star_rating.set_current(tree, stars, now);
        self.star_counter.set_current(tree, stars as f32);
    }

    pub fn update(&mut self, tree: &mut Tree, now: f64) {
        self.core.update(tree, now);
        self.star_rating.update(tree, now);

        // Dirty hack to make sure we don't take up spacing in parent fill flow when not displaying a rank.
        let scale_x = tree.node(self.star_rating.root).scale.x;
        let left = 1.0 / scale_x * if self.local_rank.has_rank() { 0.0 } else { -3.0 };
        let mut m = tree.node(self.main_fill).margin;
        if m.left != left {
            m.left = left;
            tree.set_margin(self.main_fill, m);
        }

        let diff_colour = self.star_rating.displayed_difficulty_colour();
        if self.shown_accent != Some(diff_colour) {
            self.shown_accent = Some(diff_colour);
            self.core.set_accent(tree, now, Some(diff_colour));
            tree.set_colour(self.star_counter.root, ColourInfo::from_color4(diff_colour));
            tree.set_colour(self.background_border, ColourInfo::from_color4(diff_colour));
            tree.set_colour(self.background_tint, gradient_h(with_alpha(diff_colour, 0.25), with_alpha(diff_colour, 0.0)));
            tree.set_colour(self.triangles, gradient_v(with_alpha(diff_colour, 0.25), with_alpha(diff_colour, 0.0)));
        }
        let text_colour = self.star_rating.displayed_difficulty_text_colour();
        if self.icon_colour != Some(text_colour) {
            self.icon_colour = Some(text_colour);
            tree.set_colour(self.difficulty_icon, ColourInfo::from_color4(text_colour));
        }
        fit_icon(tree, self.difficulty_icon);
    }
}

/// `ConstrainedIconContainer.Update`: the icon is scaled to fit the container.
pub(super) fn fit_icon(tree: &mut Tree, container: NodeId) {
    let ds = tree.draw_size(container);
    if let Some(&child) = tree.node(container).children.first() {
        let cs = tree.draw_size(child);
        if cs.x > 0.0 {
            let fit = (ds.x / cs.x).min(ds.y / cs.y);
            tree.set_scale(child, v2(fit, fit));
            tree.set_anchor(child, Anchor::CENTRE);
            tree.set_origin(child, Anchor::CENTRE);
        }
    }
}
