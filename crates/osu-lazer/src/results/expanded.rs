//! The contents of an expanded score panel: the top (avatar and name) and the middle (metadata, the accuracy circle, the score, the
//! difficulty and the statistics).
//!
//! lazer: osu.Game/Screens/Ranking/Expanded/ExpandedPanelTopContent.cs ExpandedPanelTopContent,
//! osu.Game/Screens/Ranking/Expanded/ExpandedPanelMiddleContent.cs ExpandedPanelMiddleContent (+ ClickableMetadata),
//! osu.Game/Screens/Ranking/Expanded/TotalScoreCounter.cs TotalScoreCounter, osu.Game/Screens/Ranking/Expanded/PlayedOnText.cs PlayedOnText,
//! osu.Game/Users/Drawables/UpdateableAvatar.cs UpdateableAvatar, ClickableAvatar.cs, ClickableUsername.cs

use super::accuracy::{AccuracyCircle, ACCURACY_TRANSFORM_DELAY, ACCURACY_TRANSFORM_DURATION, ACCURACY_TRANSFORM_EASING};
use super::counter::{CountFormat, RollingCounter};
use super::data::{is_basic_result, ResultsScore};
use super::statistics::StatisticDisplay;
use super::util::*;
use super::widgets::*;
use super::Env;
use crate::hover::{add_hover_sounds, HoverSampleSet};
use crate::song_select::star::{StarRatingDisplay, StarRatingDisplaySize};
use crate::song_select::theme::for_star_difficulty;
use crate::text::{add_osu_text_flow, osu_text_flow_add_text};
use osu_ui::*;
use std::cell::Cell;
use std::rc::Rc;

/// `UpdateableAvatar` with a `ClickableAvatar` that loads 200 ms after it is first on screen.
/// With no online user the `DrawableAvatar` shows `Online/avatar-guest` (the oracle's dumps of the results screen have it under the
/// `ClickableAvatar`'s content).
pub struct Avatar {
    pub root: NodeId,
    load: Option<DelayedLoad>,
    pending_image: Option<NodeId>,
}

impl Avatar {
    /// `new UpdateableAvatar(user) { Size = size, CornerRadius = 20, CornerExponent = 2.5, Masking = true }`
    pub fn new(tree: &mut Tree, parent: NodeId, size: f32) -> Avatar {
        let root = class(tree, parent, "UpdateableAvatar");
        tree.set_size(root, v2(size, size));
        tree.set_masking(root, true);
        tree.set_corner_radius(root, 20.0);
        tree.set_corner_exponent(root, 2.5);
        Avatar { root, load: None, pending_image: None }
    }

    pub fn update(&mut self, tree: &mut Tree, env: &mut Env) {
        if self.load.is_none() {
            if !tree.node(self.root).loaded() {
                return;
            }
            // framework: ModelBackedDrawable.cs ModelBackedDrawable.LoadComplete schedules updateDrawable.
            self.load = Some(DelayedLoad::new(tree, self.root, "DelayedLoadWrapper", 200.0));
        }
        let load = self.load.as_mut().expect("wrapper");
        if load.update(tree, env.circulars.elapsed()) == Delayed::Complete {
            // ClickableAvatar { RelativeSizeAxes = Both } (an `OsuClickableContainer`: HoverClickSounds and its content container)
            let c = class(tree, load.wrapper, "ClickableAvatar");
            tree.set_relative_size_axes(c, Axes::BOTH);
            add_hover_sounds(tree, env.input, c, HoverSampleSet::Default, true, env.hover.clone(), Rc::new(Cell::new(true)));
            let content = container(tree, c);
            tree.set_relative_size_axes(content, Axes::BOTH);
            self.pending_image = Some(content);
        } else if let Some(content) = self.pending_image.take() {
            // lazer: ClickableAvatar.cs ClickableAvatar.load adds its image through LoadComponentAsync.
            // `DrawableAvatar`: `RelativeSizeAxes = Both, FillMode = Fit, Anchor = Origin = Centre` with the guest picture
            let a = tree.add(content, Kind::Sprite);
            tree.set_type_name(a, "DrawableAvatar");
            tree.set_texture(a, env.textures.avatar_guest.clone());
            tree.set_relative_size_axes(a, Axes::BOTH);
            // Its fraction is set before parenting in DrawableAvatar's constructor. Setting
            // RelativeSizeAxes on a parented sprite would preserve the source texture size.
            tree.set_size(a, v2(1.0, 1.0));
            anchor_origin(tree, a, Anchor::CENTRE);
            tree.set_fill_mode(a, FillMode::Fit);
            // lazer: DrawableAvatar.LoadComplete `this.FadeInFromZero(300, Easing.OutQuint)`
            tree.apply_op(a, Op::FadeInFromZero { duration: 300.0, easing: Easing::OutQuint });
        }
    }
}

/// `new ClickableUsername(user)`
pub fn clickable_username(tree: &mut Tree, env: &mut Env, parent: NodeId, username: &str) -> NodeId {
    let (root, content) = hover_container(tree, env.input, &env.hover, parent, "ClickableUsername");
    text(tree, content, username, torus(16.0, FontWeight::SemiBold));
    anchor_origin(tree, root, Anchor::TOP_CENTRE);
    root
}

/// `ExpandedPanelTopContent`
pub struct ExpandedTop {
    pub root: NodeId,
    avatar: Avatar,
    play_appearance_sound: bool,
    loaded: bool,
}

impl ExpandedTop {
    pub fn new(tree: &mut Tree, env: &mut Env, parent: NodeId, score: &ResultsScore, play_appearance_sound: bool) -> ExpandedTop {
        let root = class(tree, parent, "ExpandedPanelTopContent");
        tree.set_anchor(root, Anchor::TOP_CENTRE);
        tree.set_origin(root, Anchor::CENTRE);
        tree.set_auto_size_axes(root, Axes::BOTH);
        let f = flow(tree, root, FillDirection::Vertical, Axes::BOTH);
        let avatar = Avatar::new(tree, f, 80.0);
        anchor_origin(tree, avatar.root, Anchor::TOP_CENTRE);
        clickable_username(tree, env, f, &score.username);
        ExpandedTop { root, avatar, play_appearance_sound, loaded: false }
    }

    /// `LoadComplete` and the per-frame update.
    pub fn update(&mut self, tree: &mut Tree, env: &mut Env) {
        if !self.loaded && tree.node(self.root).loaded() {
            self.loaded = true;
            if self.play_appearance_sound {
                env.out.play(env.rep, "Results/score-panel-top-appear", 1.0);
            }
        }
        if self.loaded {
            self.avatar.update(tree, env);
        }
    }
}

/// `TotalScoreCounter`
struct TotalScoreCounter {
    counter: RollingCounter,
    play_samples: bool,
    sample: NodeId,
}

fn total_score_counter(tree: &mut Tree, parent: NodeId, play_samples: bool) -> TotalScoreCounter {
    let counter = RollingCounter::new(
        tree,
        parent,
        "TotalScoreCounter",
        torus(60.0, FontWeight::Light).with_fixed_width(true),
        v2(-5.0, 0.0),
        CountFormat::Thousands,
        ACCURACY_TRANSFORM_DURATION,
        ACCURACY_TRANSFORM_EASING,
        true,
    );
    // Todo: AutoSize X removed here due to https://github.com/ppy/osu-framework/issues/3369
    tree.set_auto_size_axes(counter.root, Axes::Y);
    tree.set_relative_size_axes(counter.root, Axes::X);
    anchor_origin(tree, counter.text, Anchor::TOP_CENTRE);
    let sample = drawable_sample(tree, counter.root, "Results/score-tick-lesser");
    tree.set_margin(counter.root, MarginPadding { bottom: 5.0, ..MarginPadding::ZERO });
    tree.set_alpha(counter.root, 0.0);
    tree.set_always_present(counter.root, true);
    TotalScoreCounter { counter, play_samples, sample }
}

/// The class that shows `score` in the middle of an expanded panel.
pub struct ExpandedMiddle {
    pub root: NodeId,
    score: Rc<ResultsScore>,
    with_flair: bool,
    pub circle: AccuracyCircle,
    score_counter: TotalScoreCounter,
    stats: Vec<StatisticDisplay>,
    stats_rows: NodeId,
    star: StarRatingDisplay,
    /// the difficulty icon's circle fill (its colour follows the star rating)
    icon_bg: IconFill,
    started: bool,
    circle_loaded: bool,
    mod_flow: Option<NodeId>,
    last_displayed: i64,
    /// `PlayedOnText` and the text it sets in `LoadComplete`
    played_on: Option<(NodeId, String)>,
    star_applied: bool,
}

/// `CoverBackground` (a `ModelBackedDrawable` of a `DelayedLoadUnloadWrapper` of a `Cover`).
pub struct Cover {
    pub root: NodeId,
    load: Option<DelayedLoad>,
    cover: Option<NodeId>,
    stage: u8,
}

impl Cover {
    pub fn new(tree: &mut Tree, parent: NodeId) -> Cover {
        let root = class(tree, parent, "CoverBackground");
        tree.set_relative_size_axes(root, Axes::BOTH);
        tree.set_colour(root, ColourInfo::gradient_vertical(SrgbColour(with_alpha(Color4::WHITE, 0.5)), SrgbColour(with_alpha(hex("#444"), 0.0))));
        Cover { root, load: None, cover: None, stage: 0 }
    }

    pub fn update(&mut self, tree: &mut Tree, elapsed: f64) {
        match self.stage {
            0 => {
                if !tree.node(self.root).loaded() {
                    return;
                }
                let load = self.load.get_or_insert_with(|| DelayedLoad::new(tree, self.root, "DelayedLoadUnloadWrapper", 300.0));
                if load.update(tree, elapsed) == Delayed::Complete {
                    let w = load.wrapper;
                    // the content (`Cover`) is added to the wrapper by the load; its `LoadComplete` is the next frame
                    let cover = class(tree, w, "Cover");
                    tree.set_relative_size_axes(cover, Axes::BOTH);
                    // lazer sets `RelativeSizeAxes = Both` in the constructor (before parenting, so the fraction stays 1);
                    // ours is created already parented, mid-layout, so the conversion can pick up a stale parent factor
                    tree.set_size(cover, v2(1.0, 1.0));
                    tree.set_scale(cover, v2(1.0, 1.0));
                    tree.set_alpha(cover, 0.0);
                    let b = fill_box(tree, cover);
                    tree.set_colour(b, ColourInfo::gradient_vertical(SrgbColour(with_alpha(Color4::BLACK, 0.1)), SrgbColour(with_alpha(Color4::BLACK, 0.75))));
                    self.cover = Some(cover);
                    self.stage = 1;
                }
            }
            1 => {
                // Cover.LoadComplete: FadeInFromZero(400)
                if let Some(c) = self.cover {
                    tree.apply_op(c, Op::FadeInFromZero { duration: 400.0, easing: Easing::None });
                }
                self.stage = 2;
            }
            _ => {}
        }
    }
}

impl ExpandedMiddle {
    pub fn new(tree: &mut Tree, env: &mut Env, parent: NodeId, score: Rc<ResultsScore>, with_flair: bool) -> ExpandedMiddle {
        let root = class(tree, parent, "ExpandedPanelMiddleContent");
        rel_both(tree, root);
        tree.set_masking(root, true);
        const PADDING: f32 = 10.0;
        tree.set_padding(root, MarginPadding::all(PADDING));

        let beatmap = &score.beatmap;
        let mut stats: Vec<StatisticDisplay> = Vec::new();

        let main = flow(tree, root, FillDirection::Vertical, Axes::NONE);
        rel_both(tree, main);
        tree.set_spacing(main, v2(20.0, 20.0));

        // metadata, the circle, the score, the difficulty
        let upper = flow(tree, main, FillDirection::Vertical, Axes::Y);
        anchor_origin(tree, upper, Anchor::TOP_CENTRE);
        tree.set_relative_size_axes(upper, Axes::X);

        let (meta, meta_content) = hover_container(tree, env.input, &env.hover, upper, "ClickableMetadata");
        anchor_origin(tree, meta, Anchor::TOP_CENTRE);
        let meta_flow = flow(tree, meta_content, FillDirection::Vertical, Axes::BOTH);
        let max_width = super::panel::EXPANDED_WIDTH - PADDING * 2.0;
        let title = crate::text::preferred_text(&beatmap.title_unicode, &beatmap.title, env.config.prefer_unicode);
        let artist = crate::text::preferred_text(&beatmap.artist_unicode, &beatmap.artist, env.config.prefer_unicode);
        for (s, size) in [(title, 20.0), (artist, 14.0)] {
            let t = truncating_text(tree, meta_flow, s, torus(size, FontWeight::SemiBold), max_width);
            anchor_origin(tree, t, Anchor::TOP_CENTRE);
        }

        let circle_holder = container(tree, upper);
        anchor_origin(tree, circle_holder, Anchor::TOP_CENTRE);
        tree.set_margin(circle_holder, MarginPadding { top: 40.0, ..MarginPadding::ZERO });
        tree.set_relative_size_axes(circle_holder, Axes::X);
        tree.set_height(circle_holder, 230.0);
        let circle = AccuracyCircle::new(tree, circle_holder, &score, with_flair, env.circulars);

        let score_counter = total_score_counter(tree, upper, !with_flair);

        let difficulty_row = flow(tree, upper, FillDirection::Horizontal, Axes::BOTH);
        anchor_origin(tree, difficulty_row, Anchor::TOP_CENTRE);
        tree.set_spacing(difficulty_row, v2(5.0, 0.0));
        let star = StarRatingDisplay::new(tree, difficulty_row, &env.textures.glyphs, env.circulars, StarRatingDisplaySize::Regular, false);
        anchor_origin(tree, star.root, Anchor::CENTRE_LEFT);
        // `LoadComplete` applies the value: until the display is first updated it shows no text and the colours of a new drawable
        reset_star_display(tree, env.circulars, &star);
        let (icon, icon_bg) = difficulty_icon(tree, difficulty_row, env.circulars, env.textures, 20.0, for_star_difficulty(beatmap.stars));
        anchor_origin(tree, icon, Anchor::CENTRE_LEFT);
        let (mods, mod_flow) = mod_display(tree, difficulty_row);
        anchor_origin(tree, mods, Anchor::CENTRE_LEFT);

        let name_flow = flow(tree, upper, FillDirection::Vertical, Axes::BOTH);
        anchor_origin(tree, name_flow, Anchor::TOP_CENTRE);
        let diff = truncating_text(tree, name_flow, &beatmap.difficulty_name, torus(16.0, FontWeight::SemiBold), max_width);
        anchor_origin(tree, diff, Anchor::TOP_CENTRE);
        let creator = add_osu_text_flow(tree, name_flow);
        anchor_origin(tree, creator.outer, Anchor::TOP_CENTRE);
        tree.set_text_flow_auto_size_axes(creator, Axes::BOTH);
        let font12 = torus(12.0, FontWeight::Regular);
        if !beatmap.creator.is_empty() {
            osu_text_flow_add_text(tree, creator, "mapped by ", &font12, None);
            osu_text_flow_add_text(tree, creator, &beatmap.creator, &font12, Some(FontWeight::SemiBold));
        }

        // the statistics
        let lower = flow(tree, main, FillDirection::Vertical, Axes::Y);
        tree.set_relative_size_axes(lower, Axes::X);
        tree.set_spacing(lower, v2(0.0, 5.0));
        let grid_row = |tree: &mut Tree| {
            let g = tree.add(lower, Kind::Grid);
            tree.set_relative_size_axes(g, Axes::X);
            tree.set_auto_size_axes(g, Axes::Y);
            tree.set_grid_dimensions(g, &[osu_ui::grid::Dimension::AUTO_SIZE], &[]);
            g
        };
        let g1 = grid_row(tree);
        let a = tree.add_grid_cell(g1, 0, 0, Kind::Container);
        stats.push(StatisticDisplay::accuracy(tree, a, score.accuracy));
        let c = tree.add_grid_cell(g1, 0, 1, Kind::Container);
        stats.push(StatisticDisplay::combo(tree, c, score.max_combo, score.maximum_achievable_combo()));
        let p = tree.add_grid_cell(g1, 0, 2, Kind::Container);
        stats.push(StatisticDisplay::performance(tree, p, &score));
        let display = score.statistics_for_display();
        for basic in [true, false] {
            let g = grid_row(tree);
            for (col_i, r) in display.iter().filter(|r| is_basic_result(r.result) == basic).enumerate() {
                let cell = tree.add_grid_cell(g, 0, col_i, Kind::Container);
                stats.push(StatisticDisplay::hit_result(tree, cell, r));
            }
        }
        // the header pills are `CircularContainer`s
        for s in &stats {
            let flow = tree.node(s.root).children[0];
            let pill = tree.node(flow).children[0];
            env.circulars.add_on_draw(pill);
        }
        let mut played_on = None;
        if let Some(date) = score.date {
            // the text is set by `prefer24HourTime.BindValueChanged(_ => updateDisplay(), true)` in `LoadComplete`
            let t = text(tree, root, "", default_font(10.0, FontWeight::SemiBold));
            tree.set_type_name(t, "PlayedOnText");
            anchor_origin(tree, t, Anchor::BOTTOM_CENTRE);
            played_on = Some((t, format!("Played on {}", date.format(env.config.prefer_24_hour))));
        }

        ExpandedMiddle { root, score, with_flair, mod_flow: Some(mod_flow), circle, score_counter, stats, stats_rows: lower, star, icon_bg, started: false, circle_loaded: false, last_displayed: 0, played_on, star_applied: false }
    }

    /// `ExpandedPanelMiddleContent.LoadComplete`'s scheduled task, which runs after the children's update once the content is present: the
    /// counters and statistics appear one after the other, and without flair everything jumps to its end.
    fn start(&mut self, tree: &mut Tree, env: &mut Env, now: f64) {
        self.started = true;
        // using (BeginDelayedSequence(ACCURACY_TRANSFORM_DELAY))
        let base = ACCURACY_TRANSFORM_DELAY;
        let cr = self.score_counter.counter.root;
        tree.begin_delayed_sequence(cr, base, true);
        tree.apply_op(cr, Op::FadeIn { duration: 0.0, easing: Easing::None });
        tree.end_delayed_sequence(cr, base, true);
        // scoreCounter.Current = scoreManager.GetBindableTotalScore(score)
        self.score_counter.counter.set_current(now, now + base, self.score.total_score as f64);
        let mut delay = 0.0;
        for stat in self.stats.iter_mut() {
            stat.appear(tree, now, base + delay);
            delay += 200.0;
        }
        // Fast mode jumps to the end too: final numbers and the rank at once, no count-up or reveal.
        if !self.with_flair || crate::fast_mode::is_on() {
            // lazer: ExpandedPanelMiddleContent.cs LoadComplete schedules FinishTransforms
            // after the grid measured its rows. The new counter sizes affect the next pass.
            env.circulars.resume_next_frame(tree, self.stats_rows);
            self.finish(tree, env, now);
        }
    }

    /// `FinishTransforms(true)`
    fn finish(&mut self, tree: &mut Tree, env: &mut Env, now: f64) {
        finish_tree(tree, self.root);
        self.circle.finish(tree);
        for s in self.stats.iter_mut() {
            // framework: CompositeDrawable.Size resolves the counter's new text on
            // demand, even before the grid measures its rows again next frame.
            let counter = s.counters();
            counter.finish(tree);
            tree.settle_auto_size(counter.root);
        }
        self.score_counter.counter.finish(tree);
        // TotalScoreCounter.DisplayedCount: a tick sample plays when the count changes and the debounce rate (100 ms after the
        // transforms finished) has passed since the last one
        let shown = self.score.total_score;
        if self.score_counter.play_samples && shown != self.last_displayed && now > 100.0 {
            env.out.play(env.rep, "Results/score-tick-lesser", 1.0);
        }
        self.last_displayed = shown;
        let _ = self.score_counter.sample;
    }

    /// `LoadComplete` of the circle and the scheduled task, then the per-frame values.
    pub fn update(&mut self, tree: &mut Tree, env: &mut Env, now: f64) {
        if let Some(f) = self.mod_flow && tree.node(f).loaded() {
            load_mod_display(tree, f, env.textures, &self.score.mods);
            self.mod_flow = None;
        }
        if !self.star_applied && is_updated(tree, self.star.root) {
            self.star_applied = true;
            self.star.set_current(tree, self.score.beatmap.stars, now);
            // the icon's fill got the rating the panel was built with on its first update; a rating that arrived since wins here
            self.icon_bg.set(tree, for_star_difficulty(self.score.beatmap.stars));
        }
        let ready = self.played_on.as_ref().filter(|(t, _)| tree.node(*t).loaded()).map(|(t, s)| (*t, s.clone()));
        if let Some((t, s)) = ready {
            tree.set_text(t, &s);
            self.played_on = None;
        }
        if !self.circle_loaded && tree.node(self.circle.root).loaded() {
            self.circle_loaded = true;
            self.circle.load_complete(tree, now);
        }
        for s in &mut self.stats {
            s.update_late(tree);
        }
        if !self.started && self.circle_loaded && tree.node(self.root).is_present() {
            self.start(tree, env, now);
        }
        if self.circle_loaded {
            self.circle.update(tree, env.out, env.rep, now);
        }
        self.score_counter.counter.update(tree, now);
        for s in self.stats.iter_mut() {
            s.counters().update(tree, now);
        }
    }

    pub(super) fn set_score(&mut self, tree: &mut Tree, now: f64, score: Rc<ResultsScore>) {
        self.score = score;
        if self.started {
            let total = self.score.total_score;
            self.score_counter.counter.set_current(now, now, total as f64);
            self.score_counter.counter.finish(tree);
            self.last_displayed = total;
        }
    }

    /// A star rating that arrived after the panel was built: only the star display and the icon change; the score
    /// count-up keeps running.
    pub fn set_stars(&mut self, tree: &mut Tree, now: f64, score: Rc<ResultsScore>) {
        self.score = score;
        let stars = self.score.beatmap.stars;
        self.icon_bg.set(tree, for_star_difficulty(stars));
        if self.star_applied {
            self.star.set_current(tree, stars, now);
        }
    }

}

/// A `StarRatingDisplay` as it is before `LoadComplete`: white, without text.
fn reset_star_display(tree: &mut Tree, circulars: &super::accuracy::Fixups, star: &StarRatingDisplay) {
    let circular = tree.node(star.root).children[0];
    // its radius follows its size only while it is updated (the display registered it with the ungated list)
    circulars.forget_subtree(tree, circular);
    circulars.add_on_draw(circular);
    let background = tree.node(circular).children[0];
    let grid = tree.node(circular).children[1];
    tree.set_colour(background, ColourInfo::WHITE);
    for cell in tree.node(grid).children.clone() {
        for part in tree.node(cell).children.clone() {
            tree.set_colour(part, ColourInfo::WHITE);
            if tree.node(part).kind == Kind::Text {
                tree.set_text(part, "");
            }
        }
    }
}
