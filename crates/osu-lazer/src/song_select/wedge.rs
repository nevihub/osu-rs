//! `BeatmapTitleWedge`: the status pill, the title and artist marquees, the statistics row, and the difficulty display with its star rating,
//! mapper line and count and difficulty bars.
//!
//! lazer: osu.Game/Screens/Select/BeatmapTitleWedge.cs, BeatmapTitleWedge.DifficultyDisplay.cs, BeatmapTitleWedge.DifficultyStatisticsDisplay.cs,
//! osu.Game/Beatmaps/Drawables/BeatmapSetOnlineStatusPill.cs, osu.Game/Overlays/MarqueeContainer.cs
//!
//! shortcut: the clock, metronome and heart glyphs (`OsuIcon`) come from `Glyphs`; the favourite button and the play count are the offline
//! (logged out, no online lookup) state; upgrade with the app's `OsuIcon` store.

use super::data::{DifficultyInfo, SetInfo};
use super::filter_control::{centre, centre_left, col, rel, wedge_background};
use super::screen::{shear_aligning_wrapper, update_shear_aligning, Env, SHEAR};
use super::star::{StarRatingDisplay, StarRatingDisplaySize};
use super::theme::for_star_difficulty;
use super::ui::{fill_box, font, named, sprite_icon, text};
use crate::hover::{add_hover_sounds, HoverSampleSet};
use osu_ui::*;
use std::cell::Cell;
use std::rc::Rc;

/// lazer: SongSelect.WEDGE_CONTENT_MARGIN (`CORNER_RADIUS_HIDE_OFFSET + OsuGame.SCREEN_EDGE_MARGIN`)
pub const WEDGE_CONTENT_MARGIN: f32 = 32.0;
const CORNER_RADIUS: f32 = 10.0;

/// What the wedge shows for the selected beatmap (the working beatmap's metadata and the counts of its objects).
#[derive(Clone, Debug, Default)]
pub struct WedgeData {
    pub title: String,
    pub artist: String,
    pub mapper: String,
    pub difficulty_name: String,
    /// the pill's text (`BeatmapOnlineStatus` description, upper case)
    pub status: String,
    pub length_ms: f64,
    pub bpm: f64,
    pub stars: f64,
    pub circle_size: f32,
    pub approach_rate: f32,
    pub overall_difficulty: f32,
    pub drain_rate: f32,
    pub circles: u32,
    pub sliders: u32,
    pub spinners: u32,
}

impl WedgeData {
    /// lazer: BeatmapTitleWedge.cs `updateDisplay`: `new RomanisableString(metadata.TitleUnicode, metadata.Title)` (and the artist likewise), shown by the localisation preference.
    pub fn from_set(set: &SetInfo, d: &DifficultyInfo, circles: u32, sliders: u32, spinners: u32, prefer_unicode: bool) -> WedgeData {
        WedgeData {
            title: set.display_title(prefer_unicode).to_string(),
            artist: set.display_artist(prefer_unicode).to_string(),
            mapper: set.author_of(d).to_string(),
            difficulty_name: d.name.to_string(),
            status: "UNKNOWN".to_string(),
            length_ms: d.length_ms,
            bpm: d.bpm,
            stars: d.star_rating.unwrap_or(0.0),
            circle_size: d.circle_size,
            approach_rate: d.approach_rate,
            overall_difficulty: d.overall_difficulty,
            drain_rate: d.drain_rate,
            circles,
            sliders,
            spinners,
        }
    }
}

/// One `StatisticDifficulty`: a bar, its label and its value.
struct StatisticBar {
    root: NodeId,
    inner: NodeId,
    fill: NodeId,
    shadow: NodeId,
    label: NodeId,
    value: NodeId,
}

pub struct TitleWedge {
    pub root: NodeId,
    wrappers: Vec<NodeId>,
    title: Marquee,
    artist: Marquee,
    pill_text: NodeId,
    pill_box: NodeId,
    duration: NodeId,
    bpm: NodeId,
    star: StarRatingDisplay,
    difficulty: NodeId,
    mapped_by: NodeId,
    mapper: NodeId,
    counts: Vec<StatisticBar>,
    diffs: Vec<StatisticBar>,
    mods: Vec<crate::mod_select::model::Mod>,
}

/// `new LoadingSpinner(...)` in its hidden state.
fn loading_spinner(tree: &mut Tree, parent: NodeId, size: f32) -> NodeId {
    let s = named(tree, parent, "LoadingSpinner");
    tree.set_size(s, v2(size, size));
    centre(tree, s);
    tree.set_alpha(s, 0.0);
    let spin = tree.add(s, Kind::Container);
    rel(tree, spin, Axes::BOTH);
    centre(tree, spin);
    tree.set_scale(spin, v2(0.6, 0.6));
    let icon = tree.add(spin, Kind::Container);
    tree.set_type_name(icon, "SpriteIcon");
    rel(tree, icon, Axes::BOTH);
    tree.set_anchor(icon, Anchor::CENTRE);
    let tri_c = tree.add(s, Kind::Container);
    rel(tree, tri_c, Axes::BOTH);
    tree.set_width(tri_c, 0.8);
    tree.set_height(tri_c, 0.8);
    centre(tree, tri_c);
    tree.set_masking(tri_c, true);
    tree.set_corner_radius(tri_c, 20.0);
    let tri = tree.add(tri_c, Kind::Container);
    tree.set_type_name(tri, "TrianglesV2");
    rel(tree, tri, Axes::BOTH);
    centre(tree, tri);
    tree.set_alpha(tri, 0.4);
    tree.set_colour(tri, super::ui::gradient_v(Color4::new(1.0, 1.0, 1.0, 0.0), Color4::new(1.0, 1.0, 1.0, 1.0)));
    let _beat = named(tree, s, "LoadingSpinnerBeatSyncer");
    s
}

/// lazer: BeatmapTitleWedge.Statistic / StatisticPlayCount / FavouriteButton: the icon and the value, with a spinner for a pending lookup.
///
/// `content` is `Some` for the parts every statistic shares; `click` adds the `OsuClickableContainer` of the favourite button.
#[allow(clippy::too_many_arguments)]
fn statistic(tree: &mut Tree, input: &mut InputManager, env: &Env, parent: NodeId, type_name: &'static str, background: bool, left_padding: f32, min_size: f32, spinner: f32, click: bool, icon: Option<Texture>) -> (NodeId, NodeId) {
    let content = env.provider.content2();
    let root = named(tree, parent, type_name);
    tree.set_auto_size_axes(root, Axes::BOTH);
    tree.set_masking(root, true);
    tree.set_corner_radius(root, 5.0);
    if background {
        tree.set_shear(root, SHEAR);
    }
    let holder = if click {
        add_hover_sounds(tree, input, root, HoverSampleSet::Default, true, env.hover_playback.clone(), Rc::new(Cell::new(true)));
        let c = tree.add(root, Kind::Container);
        tree.set_auto_size_axes(c, Axes::BOTH);
        c
    } else {
        root
    };
    let bg = fill_box(tree, holder);
    if click {
        // the favourite button's background is `Color4.Black.Opacity(0.2f)`
        tree.set_colour(bg, col(Color4::new(0.0, 0.0, 0.0, 0.2)));
    } else {
        tree.set_colour(bg, col(Color4::new(0.0, 0.0, 0.0, 1.0)));
        tree.set_alpha(bg, if background { 0.2 } else { 0.0 });
    }
    let flow = tree.add(holder, Kind::FillFlow);
    centre_left(tree, flow);
    tree.set_direction(flow, FillDirection::Horizontal);
    tree.set_auto_size_axes(flow, Axes::BOTH);
    tree.set_spacing(flow, v2(4.0, 0.0));
    tree.set_margin(flow, MarginPadding { left: if background { left_padding } else { 0.0 }, right: if background { 10.0 } else { 0.0 }, top: 5.0, bottom: 5.0 });
    if background {
        tree.set_shear(flow, v2(-SHEAR.x, 0.0));
    }
    if click {
        // HeartIcon: a container around the icon
        let heart = named(tree, flow, "HeartIcon");
        tree.set_size(heart, v2(18.0, 18.0));
        centre_left(tree, heart);
        // lazer: HeartIcon, `Icon = FontAwesome.Regular.Heart` (relative size: the glyph's size is only taken when `Size` is zero)
        let inner = osu_ui::icons::add_sprite_icon(tree, heart, icon);
        rel(tree, inner, Axes::BOTH);
        centre(tree, inner);
    } else {
        let icon = sprite_icon(tree, flow, icon, 18.0);
        centre_left(tree, icon);
        tree.set_colour(icon, col(content));
    }
    let c = tree.add(flow, Kind::Container);
    centre_left(tree, c);
    tree.set_auto_size_axes(c, Axes::X);
    tree.set_height(c, 20.0);
    let _ = loading_spinner(tree, c, spinner);
    let grid = tree.add(c, Kind::Grid);
    centre_left(tree, grid);
    tree.set_auto_size_axes(grid, Axes::BOTH);
    tree.set_grid_dimensions(grid, &[Dimension::AUTO_SIZE], &[Dimension::new(GridSizeMode::AutoSize, 0.0, min_size, f32::MAX)]);
    let cell = tree.add_grid_cell(grid, 0, 0, Kind::Text);
    super::super::text::init_osu_sprite_text(tree, cell);
    tree.set_font(cell, font(Typeface::Torus, 18.0, FontWeight::SemiBold));
    centre(tree, cell);
    tree.set_colour(cell, col(content));
    tree.set_margin(cell, MarginPadding { bottom: 2.0, ..MarginPadding::default() });
    tree.set_always_present(cell, true);
    if click {
        let hover = fill_box(tree, holder);
        tree.set_alpha(hover, 0.0);
        tree.set_colour(hover, col(Color4::new(1.0, 1.0, 1.0, 0.1)));
        tree.set_blending(hover, BlendingParameters::ADDITIVE);
    }
    (root, cell)
}

/// lazer: DifficultyStatisticsDisplay with its `StatisticDifficulty` rows.
fn statistic_bar(tree: &mut Tree, parent: NodeId, label: &str, p: &super::theme::OverlayColourProvider) -> StatisticBar {
    let root = named(tree, parent, "StatisticDifficulty");
    tree.set_height(root, 34.0);
    tree.set_width(root, 65.0);
    let flow = tree.add(root, Kind::FillFlow);
    rel(tree, flow, Axes::X);
    tree.set_height(flow, 34.0);
    tree.set_direction(flow, FillDirection::Vertical);
    let bar = tree.add(flow, Kind::Container);
    rel(tree, bar, Axes::X);
    tree.set_height(bar, 2.0);
    let mk = |tree: &mut Tree, c: Color4| {
        let circle = tree.add(bar, Kind::Container);
        tree.set_type_name(circle, "Circle");
        rel(tree, circle, Axes::X);
        tree.set_height(circle, 2.0);
        tree.set_masking(circle, true);
        tree.set_corner_radius(circle, 1.0);
        tree.set_colour(circle, col(c));
        let _ = fill_box(tree, circle);
        circle
    };
    let _bg = mk(tree, Color4::new(0.0, 0.0, 0.0, 1.0));
    let fill = mk(tree, Color4::WHITE);
    let shadow = mk(tree, Color4::new(1.0, 1.0, 1.0, 0.0));
    let label_node = text(tree, flow, label, font(Typeface::Torus, 14.0, FontWeight::SemiBold));
    tree.set_type_name(label_node, "TruncatingSpriteText");
    tree.set_truncate(label_node, true);
    tree.set_margin(label_node, MarginPadding { bottom: 2.0, ..MarginPadding::default() });
    tree.set_colour(label_node, col(p.content2()));
    let vf = tree.add(flow, Kind::FillFlow);
    tree.set_direction(vf, FillDirection::Horizontal);
    tree.set_auto_size_axes(vf, Axes::BOTH);
    let value = text(tree, vf, "", font(Typeface::Torus, 16.0, FontWeight::Regular));
    let icon = tree.add(vf, Kind::Container);
    tree.set_type_name(icon, "SpriteIcon");
    tree.set_size(icon, v2(8.0, 8.0));
    tree.set_alpha(icon, 0.0);
    StatisticBar { root, inner: flow, fill, shadow, label: label_node, value }
}

fn stat_row(tree: &mut Tree, display: NodeId, labels: &[&str], auto: bool, p: &super::theme::OverlayColourProvider) -> Vec<StatisticBar> {
    tree.set_type_name(display, "DifficultyStatisticsDisplay");
    if auto {
        tree.set_auto_size_axes(display, Axes::BOTH);
    } else {
        tree.set_relative_size_axes(display, Axes::X);
        tree.set_auto_size_axes(display, Axes::Y);
    }
    let flow = tree.add(display, Kind::FillFlow);
    tree.set_direction(flow, FillDirection::Horizontal);
    tree.set_auto_size_axes(flow, Axes::BOTH);
    tree.set_spacing(flow, v2(8.0, 0.0));
    tree.set_always_present(flow, true);
    let bars = labels.iter().map(|l| statistic_bar(tree, flow, l, p)).collect();
    let tiny = tree.add(display, Kind::Grid);
    centre_left(tree, tiny);
    tree.set_auto_size_axes(tiny, Axes::BOTH);
    tree.set_alpha(tiny, 0.0);
    bars
}

/// A shear aligning wrapper around a link: `OsuHoverContainer` with the marquee.
#[allow(clippy::too_many_arguments)]
fn marquee_line(tree: &mut Tree, input: &mut InputManager, env: &Env, wrapper: NodeId, height: f32, margin: MarginPadding, f: FontUsage, value: &str) -> Marquee {
    let c = tree.add(wrapper, Kind::Container);
    rel(tree, c, Axes::X);
    tree.set_height(c, height);
    tree.set_shear(c, v2(-SHEAR.x, 0.0));
    tree.set_margin(c, margin);
    let link = named(tree, c, "OsuHoverContainer");
    rel(tree, link, Axes::X);
    tree.set_auto_size_axes(link, Axes::Y);
    add_hover_sounds(tree, input, link, HoverSampleSet::Default, true, env.hover_playback.clone(), Rc::new(Cell::new(true)));
    let content = tree.add(link, Kind::Container);
    rel(tree, content, Axes::X);
    tree.set_auto_size_axes(content, Axes::Y);
    let marquee = named(tree, content, "MarqueeContainer");
    rel(tree, marquee, Axes::X);
    tree.set_auto_size_axes(marquee, Axes::Y);
    let mflow = tree.add(marquee, Kind::FillFlow);
    tree.set_type_name(mflow, "MarqueeFlow");
    tree.set_direction(mflow, FillDirection::Horizontal);
    tree.set_auto_size_axes(mflow, Axes::BOTH);
    tree.set_spacing(mflow, v2(50.0, 0.0));
    let t = text(tree, mflow, value, f.clone());
    let dup = text(tree, mflow, value, f);
    tree.set_alpha(dup, 0.0);
    Marquee { container: marquee, flow: mflow, main: t, filler: dup, spacing: 50.0, dirty: true, last: None }
}

/// lazer: Overlays/MarqueeContainer (`AllowScrolling` true, `InitialMoveDelay` 1000, `NonOverflowingContentAnchor` TopLeft). `Cached scrollCached`
/// is the `dirty` flag plus the widths it was last evaluated at (`drawSizeLayout` and `RequiredParentSizeToFit` invalidations of the flow).
struct Marquee {
    container: NodeId,
    flow: NodeId,
    main: NodeId,
    filler: NodeId,
    spacing: f32,
    dirty: bool,
    last: Option<(f32, f32)>,
}

impl Marquee {
    /// `CreateContent`: new content, so the scroll is evaluated again.
    fn set_text(&mut self, tree: &mut Tree, value: &str) {
        tree.set_text(self.main, value);
        tree.set_text(self.filler, value);
        self.dirty = true;
    }

    /// lazer: MarqueeContainer.UpdateAfterChildren
    fn update(&mut self, tree: &mut Tree) {
        let main_w = tree.draw_size(self.main).x;
        let own_w = tree.draw_size(self.container).x;
        if !self.dirty && self.last == Some((main_w, own_w)) {
            return;
        }
        let overflow = main_w - own_w;
        if overflow > 0.0 {
            tree.set_alpha(self.filler, 1.0);
            tree.set_anchor(self.flow, Anchor::TOP_LEFT);
            tree.set_origin(self.flow, Anchor::TOP_LEFT);
            let target = main_w + self.spacing;
            tree.clear_transforms(self.flow, None);
            let s = tree.apply_op(self.flow, Op::MoveToX { x: 0.0, duration: 0.0, easing: Easing::None });
            tree.seq_delay(s, 1000.0);
            tree.seq_append_op(s, Op::MoveToX { x: -target, duration: target as f64 * 1000.0 / 50.0, easing: Easing::None });
            tree.seq_loop(s, 0.0);
        } else {
            tree.set_alpha(self.filler, 0.0);
            tree.clear_transforms(self.flow, None);
            tree.apply_op(self.flow, Op::MoveToX { x: 0.0, duration: 300.0, easing: Easing::OutQuint });
            tree.set_anchor(self.flow, Anchor::TOP_LEFT);
            tree.set_origin(self.flow, Anchor::TOP_LEFT);
        }
        self.dirty = false;
        self.last = Some((main_w, own_w));
    }
}

impl TitleWedge {
    pub fn build(tree: &mut Tree, input: &mut InputManager, parent: NodeId, env: &Env) -> TitleWedge {
        let p = env.provider;
        let root = named(tree, parent, "BeatmapTitleWedge");
        rel(tree, root, Axes::X);
        tree.set_auto_size_axes(root, Axes::Y);
        tree.set_masking(root, true);
        tree.set_corner_radius(root, CORNER_RADIUS);
        wedge_background(tree, root, &p, false);
        let flow = tree.add(root, Kind::FillFlow);
        rel(tree, flow, Axes::X);
        tree.set_auto_size_axes(flow, Axes::Y);
        tree.set_direction(flow, FillDirection::Vertical);
        tree.set_padding(flow, MarginPadding { top: WEDGE_CONTENT_MARGIN, left: WEDGE_CONTENT_MARGIN, ..MarginPadding::default() });
        tree.set_spacing(flow, v2(0.0, 4.0));
        let mut wrappers = Vec::new();

        // the status pill
        let w = shear_aligning_wrapper(tree, flow, Axes::NONE);
        wrappers.push(w);
        let pill = named(tree, w, "BeatmapSetOnlineStatusPill");
        tree.set_auto_size_axes(pill, Axes::BOTH);
        tree.set_shear(pill, v2(-SHEAR.x, 0.0));
        tree.set_masking(pill, true);
        tree.set_corner_radius(pill, 8.0);
        let pill_box = fill_box(tree, pill);
        tree.set_colour(pill_box, col(Color4::new(0.737, 0.561, 0.561, 1.0)));
        let pill_text = text(tree, pill, "", font(Typeface::Torus, 14.0, FontWeight::Bold));
        centre(tree, pill_text);
        tree.set_colour(pill_text, col(p.background3()));
        tree.set_padding(pill_text, MarginPadding { left: 6.0, right: 6.0, top: 1.0, bottom: 1.0 });

        // title and artist
        let w = shear_aligning_wrapper(tree, flow, Axes::X);
        wrappers.push(w);
        let title = marquee_line(tree, input, env, w, 32.0, MarginPadding { bottom: -4.0, ..MarginPadding::default() }, font(Typeface::TorusAlternate, 32.0, FontWeight::Regular), "");
        let w = shear_aligning_wrapper(tree, flow, Axes::X);
        wrappers.push(w);
        let artist = marquee_line(tree, input, env, w, 18.0, MarginPadding { left: 1.0, ..MarginPadding::default() }, font(Typeface::Torus, 18.0, FontWeight::SemiBold), "");

        // the statistics
        let w = shear_aligning_wrapper(tree, flow, Axes::NONE);
        wrappers.push(w);
        let stats = tree.add(w, Kind::FillFlow);
        tree.set_direction(stats, FillDirection::Horizontal);
        tree.set_auto_size_axes(stats, Axes::X);
        tree.set_height(stats, 30.0);
        tree.set_spacing(stats, v2(2.0, 0.0));
        tree.set_shear(stats, v2(-SHEAR.x, 0.0));
        let (play, play_text) = statistic(tree, input, env, stats, "StatisticPlayCount", true, WEDGE_CONTENT_MARGIN, 50.0, 14.0, false, env.glyphs.play.clone());
        tree.set_margin(play, MarginPadding { left: -WEDGE_CONTENT_MARGIN, ..MarginPadding::default() });
        tree.set_text(play_text, "-");
        let (_fav, fav_text) = statistic(tree, input, env, stats, "FavouriteButton", true, 10.0, 25.0, 12.0, true, env.glyphs.heart_regular.clone());
        tree.set_text(fav_text, "-");
        let (_len, duration) = statistic(tree, input, env, stats, "Statistic", false, 10.0, 0.0, 14.0, false, env.glyphs.clock.clone());
        let (bpm_root, bpm) = statistic(tree, input, env, stats, "Statistic", false, 10.0, 0.0, 14.0, false, env.glyphs.metronome.clone());
        tree.set_margin(bpm_root, MarginPadding { left: 5.0, ..MarginPadding::default() });

        // the difficulty display
        let w = shear_aligning_wrapper(tree, flow, Axes::X);
        wrappers.push(w);
        let dw = tree.add(w, Kind::Container);
        rel(tree, dw, Axes::X);
        tree.set_auto_size_axes(dw, Axes::Y);
        tree.set_margin(dw, MarginPadding { left: -WEDGE_CONTENT_MARGIN, ..MarginPadding::default() });
        tree.set_padding(dw, MarginPadding { right: -WEDGE_CONTENT_MARGIN, ..MarginPadding::default() });
        tree.set_shear(dw, v2(-SHEAR.x, 0.0));
        let dd = named(tree, dw, "DifficultyDisplay");
        rel(tree, dd, Axes::X);
        tree.set_auto_size_axes(dd, Axes::Y);
        tree.set_masking(dd, true);
        tree.set_corner_radius(dd, 10.0);
        tree.set_shear(dd, SHEAR);
        wedge_background(tree, dd, &p, false);
        let dflow = tree.add(dd, Kind::FillFlow);
        rel(tree, dflow, Axes::X);
        tree.set_auto_size_axes(dflow, Axes::Y);
        tree.set_direction(dflow, FillDirection::Vertical);
        wrappers.push(w);

        // rating and name
        let w1 = shear_aligning_wrapper(tree, dflow, Axes::X);
        wrappers.push(w1);
        let rn = tree.add(w1, Kind::Grid);
        rel(tree, rn, Axes::X);
        tree.set_height(rn, 20.0);
        tree.set_shear(rn, v2(-SHEAR.x, 0.0));
        tree.set_always_present(rn, true);
        tree.set_margin(rn, MarginPadding { top: 5.0, bottom: 5.0, ..MarginPadding::default() });
        tree.set_padding(rn, MarginPadding { left: WEDGE_CONTENT_MARGIN, ..MarginPadding::default() });
        tree.set_grid_dimensions(rn, &[Dimension::AUTO_SIZE], &[Dimension::AUTO_SIZE, Dimension::with_mode(GridSizeMode::Absolute, 6.0), Dimension::DISTRIBUTED]);
        let c0 = tree.add_grid_cell(rn, 0, 0, Kind::Container);
        let star = StarRatingDisplay::init(tree, c0, &env.glyphs, &env.circulars, StarRatingDisplaySize::Regular, true);
        centre_left(tree, star.root);
        let c1 = tree.add_grid_cell(rn, 0, 1, Kind::Container);
        tree.set_type_name(c1, "EmptyDrawable");
        let name_line = tree.add_grid_cell(rn, 0, 2, Kind::FillFlow);
        centre_left(tree, name_line);
        rel(tree, name_line, Axes::X);
        tree.set_auto_size_axes(name_line, Axes::Y);
        tree.set_direction(name_line, FillDirection::Horizontal);
        tree.set_margin(name_line, MarginPadding { bottom: 2.0, ..MarginPadding::default() });
        let difficulty = text(tree, name_line, "", font(Typeface::Torus, 16.0, FontWeight::SemiBold));
        tree.set_type_name(difficulty, "TruncatingSpriteText");
        tree.set_truncate(difficulty, true);
        tree.set_anchor(difficulty, Anchor::BOTTOM_LEFT);
        tree.set_origin(difficulty, Anchor::BOTTOM_LEFT);
        let by = text(tree, name_line, " mapped by ", font(Typeface::Torus, 16.0, FontWeight::Regular));
        tree.set_anchor(by, Anchor::BOTTOM_LEFT);
        tree.set_origin(by, Anchor::BOTTOM_LEFT);
        let link = named(tree, name_line, "MapperLinkContainer");
        tree.set_auto_size_axes(link, Axes::BOTH);
        tree.set_anchor(link, Anchor::BOTTOM_LEFT);
        tree.set_origin(link, Anchor::BOTTOM_LEFT);
        add_hover_sounds(tree, input, link, HoverSampleSet::Default, true, env.hover_playback.clone(), Rc::new(Cell::new(true)));
        let lc = tree.add(link, Kind::Container);
        tree.set_auto_size_axes(lc, Axes::BOTH);
        tree.set_colour(lc, col(Color4::new(0.65, 0.783, 0.85, 1.0)));
        let mapper = text(tree, lc, "", font(Typeface::Torus, 16.0, FontWeight::SemiBold));
        tree.set_type_name(mapper, "TruncatingSpriteText");
        tree.set_truncate(mapper, true);

        // the bars
        let w2 = shear_aligning_wrapper(tree, dflow, Axes::X);
        wrappers.push(w2);
        let outer = tree.add(w2, Kind::Container);
        rel(tree, outer, Axes::X);
        tree.set_height(outer, 53.0);
        tree.set_padding(outer, MarginPadding { bottom: 2.0, right: 2.0, ..MarginPadding::default() });
        tree.set_shear(outer, v2(-SHEAR.x, 0.0));
        let panel = tree.add(outer, Kind::Container);
        rel(tree, panel, Axes::X);
        tree.set_auto_size_axes(panel, Axes::Y);
        tree.set_masking(panel, true);
        tree.set_corner_radius(panel, 8.0);
        tree.set_shear(panel, SHEAR);
        let pb = fill_box(tree, panel);
        let b5 = p.background5();
        tree.set_colour(pb, col(Color4::new(b5.r, b5.g, b5.b, 0.8)));
        let grid = tree.add(panel, Kind::Grid);
        rel(tree, grid, Axes::X);
        tree.set_auto_size_axes(grid, Axes::Y);
        tree.set_padding(grid, MarginPadding { left: WEDGE_CONTENT_MARGIN, right: 20.0, top: 7.5, bottom: 7.5 });
        tree.set_shear(grid, v2(-SHEAR.x, 0.0));
        tree.set_grid_dimensions(grid, &[Dimension::AUTO_SIZE], &[Dimension::DISTRIBUTED, Dimension::with_mode(GridSizeMode::Absolute, 30.0), Dimension::AUTO_SIZE]);
        let g0 = tree.add_grid_cell(grid, 0, 0, Kind::Container);
        let counts = stat_row(tree, g0, &["Circles", "Sliders", "Spinners"], false, &p);
        let g1 = tree.add_grid_cell(grid, 0, 1, Kind::Container);
        tree.set_type_name(g1, "EmptyDrawable");
        let g2 = tree.add_grid_cell(grid, 0, 2, Kind::Container);
        let diffs = stat_row(tree, g2, &["Circle Size", "Approach Rate", "Accuracy", "HP Drain"], true, &p);

        TitleWedge { root, wrappers, title, artist, pill_text, pill_box, duration, bpm, star, difficulty, mapped_by: by, mapper, counts, diffs, mods: Vec::new() }
    }

    /// Only the title and artist marquees (the localisation preference changed; the rest of the wedge is untouched).
    pub fn set_title_text(&mut self, tree: &mut Tree, title: &str, artist: &str) {
        self.title.set_text(tree, title);
        self.artist.set_text(tree, artist);
    }

    /// lazer: BeatmapTitleWedge.updateDisplay and the difficulty display's `updateDisplay`.
    pub(super) fn set_mods(&mut self, mods: &[crate::mod_select::model::Mod]) {
        mods.clone_into(&mut self.mods);
    }

    pub fn set_beatmap(&mut self, tree: &mut Tree, d: &WedgeData, now: f64) {
        self.title.set_text(tree, &d.title);
        self.artist.set_text(tree, &d.artist);
        tree.set_text(self.pill_text, &d.status);
        // lazer: BeatmapTitleWedge.UpdateDisplay and OsuRuleset.GetBeatmapAttributesForDisplay.
        // Keep the source data unmodified so star updates and mod removal never compound the rate.
        let rate = crate::mod_select::model::rate_of(&self.mods).unwrap_or(1.0);
        tree.set_text(self.duration, &format_length(d.length_ms / rate));
        tree.set_text(self.bpm, &format!("{}", (d.bpm * rate).round_ties_even() as i64));
        tree.set_text(self.difficulty, &d.difficulty_name);
        tree.set_text(self.mapper, &d.mapper);
        self.star.set_current(tree, d.stars, now);
        let accent = if d.stars >= super::theme::STAR_DIFFICULTY_DEFINED_COLOUR_CUTOFF as f64 {
            super::theme::for_star_difficulty_text(d.stars)
        } else {
            for_star_difficulty(d.stars)
        };
        tree.set_colour(self.difficulty, col(accent));
        tree.set_colour(self.mapped_by, col(accent));
        // lazer: the counts are bars of the object counts over the biggest of the three (spinners at least a tenth)
        let counts = [d.circles, d.sliders, d.spinners];
        let total: u32 = counts.iter().sum();
        for (b, c) in self.counts.iter().zip(counts) {
            tree.set_text(b.value, &c.to_string());
            let frac = if total == 0 { 0.0 } else { (c as f32 / total as f32).max(0.1) };
            set_bar(tree, b, frac, accent);
        }
        let map = crate::mod_select::footer::MapInfo {
            stars: d.stars, bpm: d.bpm, cs: d.circle_size, ar: d.approach_rate, od: d.overall_difficulty, hp: d.drain_rate,
        };
        let attrs = crate::mod_select::attributes::beatmap_attributes(&map, &self.mods);
        for (b, a) in self.diffs.iter().zip(attrs) {
            use crate::mod_select::{model::ModType, parts::for_mod_type};
            let v = a.adjusted as f32;
            let colour = if (a.adjusted - a.original).abs() < 0.01 {
                Color4::WHITE
            } else if a.adjusted > a.original {
                for_mod_type(ModType::DifficultyIncrease)
            } else {
                for_mod_type(ModType::DifficultyReduction)
            };
            tree.set_colour(b.value, col(colour));
            tree.set_text(b.value, &format_stat(v));
            set_bar(tree, b, (v / 10.0).clamp(0.0, 1.0), accent);
        }
        let _ = self.pill_box;
    }

    /// lazer: StarRatingDisplay's animation, ShearAligningWrapper.Update, DifficultyStatisticsDisplay.updateStatisticsSizing.
    pub fn update(&mut self, tree: &mut Tree, now: f64) {
        self.star.update(tree, now);
        self.title.update(tree);
        self.artist.update(tree);
        for &wrapper in &self.wrappers {
            update_shear_aligning(tree, wrapper);
        }
        for bars in [&self.counts, &self.diffs] {
            let width = bars.iter().map(|b| tree.draw_size(b.label).x).fold(65.0f32, f32::max);
            for b in bars.iter() {
                if tree.node(b.root).size.x != width {
                    tree.set_width(b.root, width);
                }
            }
        }
    }
}

fn set_bar(tree: &mut Tree, b: &StatisticBar, frac: f32, accent: Color4) {
    tree.set_width(b.fill, frac);
    tree.set_width(b.shadow, frac);
    tree.set_colour(b.fill, col(accent));
    let _ = b.inner;
}

fn format_stat(v: f32) -> String {
    // `ToLocalisableString("0.##")`
    let s = format!("{:.2}", v);
    let s = s.trim_end_matches('0').trim_end_matches('.').to_string();
    if s.is_empty() { "0".to_string() } else { s }
}

fn format_length(ms: f64) -> String {
    // lazer: `TimeSpan.FromMilliseconds(length).ToFormattedDuration()` (mm:ss, with hours when over an hour)
    let total = (ms / 1000.0).trunc() as i64;
    let (h, m, s) = (total / 3600, (total / 60) % 60, total % 60);
    if h > 0 { format!("{h}:{m:02}:{s:02}") } else { format!("{m:02}:{s:02}") }
}
