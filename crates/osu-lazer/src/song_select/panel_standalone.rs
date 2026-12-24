//! `PanelBeatmapStandalone`: the carousel panel of one difficulty when the carousel is not grouped by set (sorted by difficulty, or by any
//! other order that mixes the sets): the set's title, artist and status, the difficulty's name, mapper and stars, and its `SpreadDisplay`
//! (the other difficulties of the set as small bars).
//!
//! lazer: osu.Game/Screens/Select/PanelBeatmapStandalone.cs PanelBeatmapStandalone
//! lazer: osu.Game/Screens/Select/PanelBeatmapStandalone.SpreadDisplay.cs PanelBeatmapStandalone.SpreadDisplay
//! lazer: osu.Game/Graphics/UserInterface/OsuAnimatedButton.cs OsuAnimatedButton (hover, click flash, press scale)

use super::data::{DifficultyInfo, SetInfo};
use super::panel::*;
use super::panel_background::{build_background, BgKey, PanelBackground};
use super::panel_beatmap::{fit_icon, ruleset_icon};
use super::star::{StarRatingDisplay, StarRatingDisplaySize};
use super::theme::for_star_difficulty;
use super::ui::*;
use super::widgets::*;
use crate::hover::{HoverSampleSet, LastHoverPlayback};
use osu_ui::*;
use std::cell::Cell;
use std::rc::Rc;

/// lazer: PanelBeatmapStandalone.HEIGHT
pub const HEIGHT: f32 = super::carousel::STANDALONE_HEIGHT;

/// lazer: PanelBeatmapStandalone.SpreadDisplay.transition_duration
const TRANSITION_DURATION: f64 = 200.0;
/// lazer: PanelBeatmapStandalone.SpreadDisplay.updateBeatmap `max_difficulties_total`
const MAX_DIFFICULTIES_TOTAL: i32 = 11;

pub struct StandalonePanel {
    pub core: PanelCore,
    /// `PanelSetBackground` (the picture behind the text)
    pub background: PanelBackground,
    difficulty_icon: NodeId,
    title: NodeId,
    artist: NodeId,
    status_pill: StatusPill,
    pub update_button: UpdateButton,
    difficulty_text: NodeId,
    author_text: NodeId,
    star_rating: StarRatingDisplay,
    spread: StandaloneSpread,
    pub(super) local_rank: LocalRankDisplay,
    main_fill: NodeId,
    background_border: NodeId,
    icon_colour: Option<Color4>,
    /// `AccentColour` of the last `Update`
    shown_accent: Option<Color4>,
    /// the star ratings of the set's other difficulties, ascending (`otherStarDifficulties`), kept for a new star rating of this one
    others: Vec<f64>,
}

impl StandalonePanel {
    // lazer: PanelBeatmapStandalone..ctor, load
    // shortcut: the key count text stays hidden (osu!standard has one gameplay variant).
    pub fn new(tree: &mut Tree, input: &mut InputManager, env: &PanelEnv, parent: NodeId, id: u32, now: f64) -> StandalonePanel {
        let core = PanelCore::new(tree, input, env, parent, id, "PanelBeatmapStandalone", PanelKind::Standalone, HEIGHT, 20.0);
        let provider = env.provider;

        // Icon = difficultyIcon
        let difficulty_icon = named(tree, core.icon_container, "ConstrainedIconContainer");
        tree.set_size(difficulty_icon, v2(12.0, 12.0));
        tree.set_margin(difficulty_icon, MarginPadding { left: 4.0, right: 3.0, top: 0.0, bottom: 0.0 });
        tree.set_colour(difficulty_icon, ColourInfo::from_color4(provider.background5()));
        let _icon = ruleset_icon(tree, difficulty_icon, env.glyphs.ruleset_osu.clone());

        // Background = backgroundBorder
        let background_border = fill_box(tree, core.background_container);

        let background = build_background(tree, core.content, &provider);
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
        tree.set_padding(main_fill, MarginPadding { bottom: 4.8, ..MarginPadding::default() });
        tree.set_auto_size_axes(main_fill, Axes::BOTH);

        // OsuFont.Style.Heading2 (18) with TorusAlternate Bold; Caption1 (14) SemiBold
        let title = text(tree, main_fill, "", font(Typeface::TorusAlternate, 18.0, FontWeight::Bold));
        let artist = text(tree, main_fill, "", font(Typeface::Torus, 14.0, FontWeight::SemiBold));
        tree.set_padding(artist, MarginPadding { top: -2.0, ..MarginPadding::default() });

        let row = tree.add(main_fill, Kind::FillFlow);
        tree.set_direction(row, FillDirection::Horizontal);
        tree.set_auto_size_axes(row, Axes::BOTH);
        tree.set_padding(row, MarginPadding { top: 2.0, bottom: 2.0, ..MarginPadding::default() });
        let status_pill = StatusPill::new(tree, row, env.circulars, provider, 12.0, false);
        tree.set_origin(status_pill.root, Anchor::BOTTOM_LEFT);
        tree.set_anchor(status_pill.root, Anchor::BOTTOM_LEFT);
        tree.set_margin(status_pill.root, MarginPadding { right: 4.0, ..MarginPadding::default() });
        let update_button = UpdateButton::new(tree, input, row, env.glyphs, env.hover_playback);
        tree.set_scale(update_button.root, v2(0.8, 0.8));
        tree.set_anchor(update_button.root, Anchor::BOTTOM_LEFT);
        tree.set_origin(update_button.root, Anchor::BOTTOM_LEFT);
        tree.set_margin(update_button.root, MarginPadding { right: 4.0, bottom: -1.0, ..MarginPadding::default() });
        // keyCountText: Body SemiBold, hidden
        let key_count = text(tree, row, "", font(Typeface::Torus, 16.0, FontWeight::SemiBold));
        tree.set_anchor(key_count, Anchor::BOTTOM_LEFT);
        tree.set_origin(key_count, Anchor::BOTTOM_LEFT);
        tree.set_alpha(key_count, 0.0);
        let difficulty_text = text(tree, row, "", font(Typeface::Torus, 16.0, FontWeight::SemiBold));
        tree.set_anchor(difficulty_text, Anchor::BOTTOM_LEFT);
        tree.set_origin(difficulty_text, Anchor::BOTTOM_LEFT);
        tree.set_margin(difficulty_text, MarginPadding { right: 3.0, ..MarginPadding::default() });
        let author_text = text(tree, row, "", font(Typeface::Torus, 14.0, FontWeight::SemiBold));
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
        let spread = StandaloneSpread::new(tree, input, bottom, env.glyphs, env.circulars, env.hover_playback);

        let mut p = StandalonePanel {
            core,
            background,
            difficulty_icon,
            title,
            artist,
            status_pill,
            update_button,
            difficulty_text,
            author_text,
            star_rating,
            spread,
            local_rank,
            main_fill,
            background_border,
            icon_colour: None,
            shown_accent: None,
            others: Vec::new(),
        };
        PanelCore::keep_updating(tree, p.core.root);
        p.core.load_complete(tree, now);
        p
    }

    /// `PrepareForUse` for difficulty `d` of `set` (`computeStarRating` included: the difficulty cache answers at once here).
    // shortcut: the status of the difficulty (`BeatmapInfo.Status`) is the set's; the difficulty has none of its own in `DifficultyInfo`.
    #[allow(clippy::too_many_arguments)] // mirrors `PrepareForUse`'s inputs (set, difficulty, stars, background key)
    pub fn prepare(&mut self, tree: &mut Tree, now: f64, depth_layer: i32, set: &SetInfo, d: usize, stars: f64, stored: &[f64], set_index: u32, prefer_unicode: bool) {
        self.core.prepare_for_use(tree, now, depth_layer);
        let diff: &DifficultyInfo = &set.difficulties[d];
        // `PrepareForUse`: the background is this beatmap's working beatmap, assigned 50 ms later
        let file = super::panel_background::difficulty_background_file(set, diff);
        self.background.assign(tree, file.map(|file| BgKey { set: set_index, file }), now);
        // lazer: PanelBeatmapStandalone.cs `titleText.Text = new RomanisableString(beatmapSet.Metadata.TitleUnicode, beatmapSet.Metadata.Title)` (and the artist likewise)
        self.set_texts(tree, set, prefer_unicode);
        self.status_pill.set_status(tree, set.status);
        tree.set_text(self.difficulty_text, &diff.name);
        tree.set_text_fmt(self.author_text, format_args!("mapped by {}", set.author_of(diff)));
        self.star_rating.set_current(tree, stars, now);
        // `SpreadDisplay.updateBeatmap`: `Beatmap.Value.BeatmapSet.Beatmaps.Except([Beatmap.Value]).Where(b => b.AllowGameplayWithRuleset(...))`
        // shortcut: osu!standard difficulties only, as `panel_set.rs` (converts of other rulesets are not in the library offline).
        self.others.clear();
        self.others.extend(set.difficulties.iter().enumerate().zip(stored).filter(|((i, o), _)| *i != d && o.rare().ruleset == 0).map(|(_, &stars)| stars));
        self.others.sort_by(f64::total_cmp);
        self.spread.update_beatmap(tree, &self.others, stars);
    }

    /// The title and artist texts for the localisation preference (`FrameworkSetting.ShowUnicode` changed): only the two text nodes.
    pub fn set_texts(&mut self, tree: &mut Tree, set: &SetInfo, prefer_unicode: bool) {
        tree.set_text(self.title, set.display_title(prefer_unicode));
        tree.set_text(self.artist, set.display_artist(prefer_unicode));
    }

    /// A new star rating for the difficulty on show (the app's background rater finished it).
    pub fn set_stars(&mut self, tree: &mut Tree, now: f64, stars: f64) {
        self.star_rating.set_current(tree, stars, now);
        self.spread.update_beatmap(tree, &self.others, stars);
    }

    /// `Selected.BindValueChanged`: `Expanded.Value = s.NewValue` is undone in the same frame by `Carousel.Update`
    /// (`c.Expanded.Value = c.Item.IsExpanded`), so only the spread's `Enabled` follows.
    pub fn set_selected(&mut self, tree: &mut Tree, now: f64, v: bool) {
        self.core.set_selected(tree, now, v);
        self.spread.set_selected(tree, v);
    }

    /// `PanelSetBackground.Update`/`loadContentIfRequired` for this panel: the picture key to load, once its centre-out delay elapsed.
    pub fn update_background(&mut self, tree: &mut Tree, now: f64, dt: f64, carousel_centre_y: f32, carousel_height: f32, panel_centre_y: f32) -> Option<BgKey> {
        self.background.update(tree, now, dt, carousel_centre_y, carousel_height, panel_centre_y)
    }

    /// The load callback's sprite joins this panel's background (`PanelBeatmapBackground`).
    pub fn set_picture(&mut self, tree: &mut Tree, texture: Texture, on_screen: bool) {
        self.background.set_picture(tree, texture, on_screen);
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
            tree.set_colour(self.spread.current, ColourInfo::from_color4(diff_colour));
            tree.set_colour(self.background_border, ColourInfo::from_color4(diff_colour));
        }
        let text_colour = self.star_rating.displayed_difficulty_text_colour();
        if self.icon_colour != Some(text_colour) {
            self.icon_colour = Some(text_colour);
            tree.set_colour(self.difficulty_icon, ColourInfo::from_color4(text_colour));
        }
        fit_icon(tree, self.difficulty_icon);
    }
}

/// `PanelBeatmapStandalone.SpreadDisplay`: an `OsuAnimatedButton` showing where the set's other difficulties lie around this one's stars.
struct StandaloneSpread {
    root: NodeId,
    button: AnimatedButton,
    preceding: NodeId,
    /// `Current`: the circle of this difficulty
    current: NodeId,
    succeeding: NodeId,
    count_text: NodeId,
    icon: NodeId,
    circulars: Circulars,
    hovered: Rc<Cell<bool>>,
    /// The dots are made once and taken out of / put into their flow, so a pooled panel that gets another difficulty allocates nothing.
    pre_pool: Vec<NodeId>,
    suc_pool: Vec<NodeId>,
    pre_used: usize,
    suc_used: usize,
}

impl StandaloneSpread {
    // lazer: PanelBeatmapStandalone.SpreadDisplay..ctor, load
    fn new(tree: &mut Tree, input: &mut InputManager, parent: NodeId, glyphs: &Glyphs, circulars: &Circulars, playback: &LastHoverPlayback) -> StandaloneSpread {
        let b = animated_button(tree, input, parent, "SpreadDisplay", 1.0, HoverSampleSet::Button, playback);
        // RelativeSizeAxes = Y (the height of the flow it is in), AutoSizeAxes = X
        tree.set_relative_size_axes(b.root, Axes::Y);
        tree.set_height(b.root, 1.0);
        tree.set_corner_radius(b.content, 5.0);
        tree.set_origin(b.root, Anchor::CENTRE_LEFT);
        tree.set_anchor(b.root, Anchor::CENTRE_LEFT);
        // OsuAnimatedButton.hover: `HoverColour` is transparent while not interactable (`updateAppearance` at the first `Enabled` bind)
        tree.set_colour(b.hover, ColourInfo::from_color4(Color4::new(1.0, 1.0, 1.0, 0.0)));
        // Enabled = Selected && !scopedBeatmapSet.Disabled: nothing is selected yet
        b.enabled.set(false);

        let outer = tree.add(b.content, Kind::FillFlow);
        tree.set_auto_size_axes(outer, Axes::BOTH);
        tree.set_anchor(outer, Anchor::CENTRE_LEFT);
        tree.set_origin(outer, Anchor::CENTRE_LEFT);
        tree.set_direction(outer, FillDirection::Horizontal);
        tree.set_spacing(outer, v2(5.0, 5.0));
        tree.set_padding(outer, MarginPadding { left: 5.0, right: 5.0, top: 0.0, bottom: 0.0 });
        let dots = tree.add(outer, Kind::FillFlow);
        tree.set_auto_size_axes(dots, Axes::BOTH);
        tree.set_direction(dots, FillDirection::Horizontal);
        tree.set_spacing(dots, v2(2.0, 2.0));
        let preceding = tree.add(dots, Kind::FillFlow);
        tree.set_anchor(preceding, Anchor::CENTRE_LEFT);
        tree.set_origin(preceding, Anchor::CENTRE_LEFT);
        tree.set_auto_size_axes(preceding, Axes::BOTH);
        tree.set_direction(preceding, FillDirection::Horizontal);
        tree.set_spacing(preceding, v2(1.0, 1.0));
        tree.set_alpha(preceding, 0.5);
        let current = circle(tree, dots, circulars);
        tree.set_size(current, v2(7.0, 12.0));
        tree.set_anchor(current, Anchor::CENTRE_LEFT);
        tree.set_origin(current, Anchor::CENTRE_LEFT);
        let succeeding = tree.add(dots, Kind::FillFlow);
        tree.set_anchor(succeeding, Anchor::CENTRE_LEFT);
        tree.set_origin(succeeding, Anchor::CENTRE_LEFT);
        tree.set_auto_size_axes(succeeding, Axes::BOTH);
        tree.set_direction(succeeding, FillDirection::Horizontal);
        tree.set_spacing(succeeding, v2(1.0, 1.0));
        tree.set_alpha(succeeding, 0.5);
        let count_text = text(tree, outer, "", style_caption2());
        tree.set_anchor(count_text, Anchor::CENTRE_LEFT);
        tree.set_origin(count_text, Anchor::CENTRE_LEFT);
        let icon = sprite_icon(tree, outer, glyphs.eye.clone(), 12.0);
        tree.set_anchor(icon, Anchor::CENTRE_LEFT);
        tree.set_origin(icon, Anchor::CENTRE_LEFT);
        tree.set_alpha(icon, 0.0);

        let hovered = Rc::new(Cell::new(false));
        {
            let hovered = hovered.clone();
            let enabled = b.enabled.clone();
            let (hover, content) = (b.hover, b.content);
            input.set_handler(
                b.root,
                Box::new(move |tree, _ctx, ev| match &ev.kind {
                    // OnHover: `updateAppearance()`, then `OsuAnimatedButton.OnHover` fades the hover layer in (enabled or not: this class has
                    // no `Enabled` check, the layer is transparent while not interactable) and returns false (the panel is hovered too)
                    EventKind::Hover => {
                        hovered.set(true);
                        update_appearance(tree, hover, icon, preceding, succeeding, enabled.get());
                        tree.apply_op(hover, Op::FadeIn { duration: 500.0, easing: Easing::OutQuint });
                        false
                    }
                    EventKind::HoverLost => {
                        hovered.set(false);
                        update_appearance(tree, hover, icon, preceding, succeeding, false);
                        tree.apply_op(hover, Op::FadeOut { duration: 500.0, easing: Easing::OutQuint });
                        false
                    }
                    // OnMouseDown: `if (!Enabled.Value) return false;`, then `Content.ScaleTo(ScaleOnMouseDown, 2000, OutQuint)`
                    EventKind::MouseDown { .. } if enabled.get() => {
                        tree.apply_op(content, Op::ScaleTo { scale: v2(0.75, 0.75), duration: 2000.0, easing: Easing::OutQuint });
                        true
                    }
                    EventKind::MouseUp { .. } => {
                        tree.apply_op(content, Op::ScaleTo { scale: v2(1.0, 1.0), duration: 1000.0, easing: Easing::OutElastic });
                        false
                    }
                    // OnClick: `updateAppearance(false)` first (the flash copies the hover colour), then the flash and `Action`
                    // shortcut: `Action` (`songSelect.ScopeToBeatmapSet`) does nothing, the screen has no scoped set; upgrade with the scope.
                    EventKind::Click { .. } if enabled.get() => {
                        update_appearance(tree, hover, icon, preceding, succeeding, false);
                        tree.apply_op(hover, Op::FlashColour { colour: ColourInfo::from_color4(white_a(0.3)), duration: 800.0, easing: Easing::OutQuint });
                        true
                    }
                    _ => false,
                }),
            );
        }
        tree.set_input(b.root, InputProps { handle_positional_input: true, ..InputProps::DEFAULT });
        StandaloneSpread { root: b.root, button: b, preceding, current, succeeding, count_text, icon, circulars: circulars.clone(), hovered, pre_pool: Vec::new(), suc_pool: Vec::new(), pre_used: 0, suc_used: 0 }
    }

    /// `Selected.BindValueChanged(_ => updateEnabled())` and `Enabled.BindValueChanged(_ => updateAppearance())`
    fn set_selected(&mut self, tree: &mut Tree, selected: bool) {
        if self.button.enabled.get() == selected {
            return;
        }
        self.button.enabled.set(selected);
        update_appearance(tree, self.button.hover, self.icon, self.preceding, self.succeeding, selected && self.hovered.get());
    }

    /// `updateBeatmap`: the dots of the other difficulties (`others`, ascending) around `stars`.
    fn update_beatmap(&mut self, tree: &mut Tree, others: &[f64], stars: f64) {
        for (pool, used) in [(&self.pre_pool, &mut self.pre_used), (&self.suc_pool, &mut self.suc_used)] {
            for &c in &pool[..*used] {
                tree.detach(c);
            }
            *used = 0;
        }
        let n = others.len() as i32;
        tree.apply_op(self.root, Op::FadeTo { alpha: if n > 0 { 1.0 } else { 0.0 }, duration: TRANSITION_DURATION, easing: Easing::OutQuint });
        if n == 0 {
            return;
        }
        let (start, end) = if n <= MAX_DIFFICULTIES_TOTAL {
            (0, n - 1)
        } else {
            let mut start = binary_search(others, stars);
            if start < 0 {
                start = !start - 1;
            }
            let start = (start - MAX_DIFFICULTIES_TOTAL / 2).clamp(0, n - 1);
            (start, (start + MAX_DIFFICULTIES_TOTAL).clamp(0, n - 1))
        };
        for i in start..=end {
            let other = others[i as usize];
            let before = other < stars;
            let (flow, pool, used) = if before { (self.preceding, &mut self.pre_pool, &mut self.pre_used) } else { (self.succeeding, &mut self.suc_pool, &mut self.suc_used) };
            let c = match pool.get(*used) {
                Some(&c) => {
                    tree.attach(flow, c);
                    c
                }
                None => {
                    let c = circle(tree, flow, &self.circulars);
                    tree.set_size(c, v2(5.0, 10.0));
                    tree.set_anchor(c, Anchor::CENTRE_LEFT);
                    tree.set_origin(c, Anchor::CENTRE_LEFT);
                    pool.push(c);
                    c
                }
            };
            *used += 1;
            tree.set_alpha(c, 1.0);
            tree.set_colour(c, ColourInfo::from_color4(for_star_difficulty(other)));
            tree.set_layout_position(c, other as f32);
        }
        let not_shown = n - (self.pre_used + self.suc_used) as i32;
        tree.set_alpha(self.count_text, if not_shown > 0 { 1.0 } else { 0.0 });
        tree.set_text_fmt(self.count_text, format_args!("+{not_shown}"));
        if start > 0 {
            for i in 0..self.pre_used {
                tree.set_alpha(self.pre_pool[i], (1.0 + 4.0 * (i + 1) as f32 / self.pre_used as f32) / 5.0);
            }
        }
        if end < n - 1 {
            for i in 0..self.suc_used {
                tree.set_alpha(self.suc_pool[i], (1.0 + 4.0 * (self.suc_used - i) as f32 / self.suc_used as f32) / 5.0);
            }
        }
    }
}

/// `List<double>.BinarySearch(value)`: the index of a match, else the complement of the index of the next larger element.
fn binary_search(list: &[f64], value: f64) -> i32 {
    let (mut lo, mut hi) = (0i32, list.len() as i32 - 1);
    while lo <= hi {
        let i = lo + ((hi - lo) >> 1);
        match list[i as usize].total_cmp(&value) {
            std::cmp::Ordering::Equal => return i,
            std::cmp::Ordering::Less => lo = i + 1,
            std::cmp::Ordering::Greater => hi = i - 1,
        }
    }
    !lo
}

/// `SpreadDisplay.updateAppearance`: `isInteractable = Enabled.Value && IsHovered`
fn update_appearance(tree: &mut Tree, hover: NodeId, icon: NodeId, preceding: NodeId, succeeding: NodeId, interactable: bool) {
    let c = if interactable { white_a(0.1) } else { Color4::new(1.0, 1.0, 1.0, 0.0) };
    tree.set_colour(hover, ColourInfo::from_color4(c));
    let flows = if interactable { 1.0 } else { 0.5 };
    tree.apply_op(preceding, Op::FadeTo { alpha: flows, duration: TRANSITION_DURATION, easing: Easing::OutQuint });
    tree.apply_op(succeeding, Op::FadeTo { alpha: flows, duration: TRANSITION_DURATION, easing: Easing::OutQuint });
    tree.apply_op(icon, Op::FadeTo { alpha: if interactable { 1.0 } else { 0.0 }, duration: TRANSITION_DURATION, easing: Easing::OutQuint });
}

#[cfg(test)]
mod tests {
    use super::binary_search;

    #[test]
    fn binary_search_is_dotnets() {
        let v = [1.0, 2.0, 3.0, 4.0];
        assert_eq!(binary_search(&v, 3.0), 2);
        // not found: the complement of the next larger index
        assert_eq!(binary_search(&v, 2.5), !2);
        assert_eq!(binary_search(&v, 0.5), !0);
        assert_eq!(binary_search(&v, 9.0), !4);
        assert_eq!(binary_search(&[], 1.0), !0);
    }
}
