//! `ScorePanel`: a score as a card, expanded (360 x 586) or contracted (130 x 385), with the animation between the two.
//!
//! lazer: osu.Game/Screens/Ranking/ScorePanel.cs ScorePanel, ScorePanelTrackingContainer.cs ScorePanelTrackingContainer,
//! osu.Game/Screens/Ranking/Contracted/ContractedPanelTopContent.cs, ContractedPanelMiddleContent.cs

use crate::report::SamplePlay;
use super::accuracy::DrawableRank;
use super::data::{HitResultDisplayStatistic, ResultsScore};
use super::expanded::{clickable_username, Avatar, Cover, ExpandedMiddle, ExpandedTop};
use super::util::*;
use super::widgets::*;
use super::Env;
use crate::rng;
use osu_ui::grid::{Dimension, GridSizeMode};
use osu_ui::*;
use std::cell::RefCell;
use std::rc::Rc;

pub const CONTRACTED_WIDTH: f32 = 130.0;
pub const CONTRACTED_HEIGHT: f32 = 385.0;
pub const EXPANDED_WIDTH: f32 = 360.0;
const EXPANDED_HEIGHT: f32 = 586.0;
pub const EXPANDED_TOP_LAYER_HEIGHT: f32 = 53.0;
const CONTRACTED_TOP_LAYER_HEIGHT: f32 = 30.0;
pub const RESIZE_DURATION: f64 = 200.0;
pub const TOP_LAYER_EXPAND_DELAY: f64 = 100.0;
const TOP_LAYER_EXPAND_DURATION: f64 = 200.0;
const CONTENT_FADE_DURATION: f64 = 50.0;

/// lazer: PanelState
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum PanelState {
    Contracted,
    Expanded,
}

/// What a panel's input handler asks of its owner.
#[derive(Clone, Copy, Debug)]
pub enum PanelCmd {
    Click,
}

/// `ContractedPanelTopContent`: the position (`#3`) of the score.
struct ContractedTop {
    root: NodeId,
    #[allow(dead_code)]
    text: NodeId,
}

/// `ContractedPanelMiddleContent`
struct ContractedMiddle {
    root: NodeId,
    avatar: Avatar,
    total: NodeId,
    cover: Cover,
    /// the difficulty icon's circle fill (its colour follows the star rating)
    icon_bg: super::widgets::IconFill,
}

enum TopContent {
    Expanded(super::expanded::ExpandedTop),
    Contracted(ContractedTop),
}

enum MiddleContent {
    Expanded(Box<ExpandedMiddle>),
    Contracted(ContractedMiddle),
}

impl TopContent {
    fn root(&self) -> NodeId {
        match self {
            TopContent::Expanded(t) => t.root,
            TopContent::Contracted(t) => t.root,
        }
    }
}

impl MiddleContent {
    fn update(&mut self, tree: &mut Tree, env: &mut Env, now: f64, stars: f64) {
        match self {
            Self::Expanded(m) => m.update(tree, env, now),
            Self::Contracted(m) => {
                m.avatar.update(tree, env);
                m.cover.update(tree, env.circulars.elapsed());
                m.icon_bg.set(tree, crate::song_select::theme::for_star_difficulty(stars));
            }
        }
    }

    fn root(&self) -> NodeId {
        match self {
            MiddleContent::Expanded(m) => m.root,
            MiddleContent::Contracted(m) => m.root,
        }
    }
}

pub struct ScorePanel {
    /// `ScorePanelTrackingContainer`: the panel's place in the list's flow
    pub tracking: NodeId,
    /// the `ScorePanel`
    pub root: NodeId,
    audio: NodeId,
    /// `AudioContainer`'s wrapped container: `Size` is forwarded to it
    audio_content: NodeId,
    top_layer: NodeId,
    top_bg: NodeId,
    top_content_container: NodeId,
    middle_layer: NodeId,
    middle_bg: NodeId,
    middle_content_container: NodeId,
    #[allow(dead_code)]
    sample_focus: NodeId,
    pub score: Rc<ResultsScore>,
    pub display_with_flair: bool,
    state: PanelState,
    top: Option<TopContent>,
    middle: Option<MiddleContent>,
    fading: Vec<(f64, MiddleContent)>,
    cover: Cover,
    pub score_position: Option<i32>,
    loaded: bool,
    inbox: Rc<RefCell<Vec<PanelCmd>>>,
    /// the panel is in the `ScorePanelTrackingContainer` (not detached)
    pub attached: bool,
}

fn expanded_top_colour() -> ColourInfo {
    ColourInfo::gradient_vertical(SrgbColour(hex("#444")), SrgbColour(hex("#333")))
}

fn expanded_middle_colour() -> ColourInfo {
    ColourInfo::gradient_vertical(SrgbColour(hex("#555")), SrgbColour(hex("#333")))
}

fn contracted_colour() -> ColourInfo {
    col(hex("#353535"))
}

impl ScorePanel {
    /// `new ScorePanel(score, isNewLocalScore)` with its tracking container, added to `flow`.
    pub fn new(tree: &mut Tree, env: &mut Env, flow_node: NodeId, score: Rc<ResultsScore>, is_new_local_score: bool) -> ScorePanel {
        // ScorePanelList.AddScore: `trackingContainer { Anchor = Centre, Origin = Centre }.Hide()`
        let tracking = class(tree, flow_node, "ScorePanelTrackingContainer");
        centre(tree, tracking);
        tree.set_alpha(tracking, 0.0);
        let root = class(tree, tracking, "ScorePanel");
        anchor_origin(tree, root, Anchor::CENTRE_LEFT);

        // load()
        let audio = class(tree, root, "AudioContainer");
        centre(tree, audio);
        tree.set_size(audio, v2(40.0, 40.0));
        tree.set_y(audio, 20.0);
        // AudioContainer's content container
        let content = container(tree, audio);
        tree.set_size(content, v2(40.0, 40.0));

        let top_layer = container(tree, content);
        tree.set_name(top_layer, "Top layer");
        tree.set_relative_size_axes(top_layer, Axes::X);
        tree.set_alpha(top_layer, 0.0);
        tree.set_height(top_layer, 120.0);
        let top_clip = container(tree, top_layer);
        rel_both(tree, top_clip);
        tree.set_corner_radius(top_clip, 20.0);
        tree.set_corner_exponent(top_clip, 2.5);
        tree.set_masking(top_clip, true);
        let top_bg = fill_box(tree, top_clip);
        let top_content_container = container(tree, top_layer);
        rel_both(tree, top_content_container);

        let middle_layer = container(tree, content);
        tree.set_name(middle_layer, "Middle layer");
        rel_both(tree, middle_layer);
        let middle_clip = container(tree, middle_layer);
        rel_both(tree, middle_clip);
        tree.set_corner_radius(middle_clip, 20.0);
        tree.set_corner_exponent(middle_clip, 2.5);
        tree.set_masking(middle_clip, true);
        let middle_bg = fill_box(tree, middle_clip);
        let cover = Cover::new(tree, middle_clip);
        let middle_content_container = container(tree, middle_layer);
        rel_both(tree, middle_content_container);

        let sample_focus = drawable_sample(tree, content, "Results/score-panel-focus");

        let inbox: Rc<RefCell<Vec<PanelCmd>>> = Rc::default();
        {
            let sink = inbox.clone();
            tree.set_input(root, InputProps { handle_positional_input: true, ..InputProps::DEFAULT });
            env.input.set_handler(
                root,
                Box::new(move |_tree, _ctx, e| match e.kind {
                    EventKind::Click { .. } => {
                        sink.borrow_mut().push(PanelCmd::Click);
                        true
                    }
                    _ => false,
                }),
            );
        }
        let position = score.position;
        ScorePanel {
            tracking,
            root,
            audio,
            audio_content: content,
            top_layer,
            top_bg,
            top_content_container,
            middle_layer,
            middle_bg,
            middle_content_container,
            sample_focus,
            score,
            display_with_flair: is_new_local_score,
            state: PanelState::Contracted,
            top: None,
            middle: None,
            fading: Vec::new(),
            cover,
            score_position: position,
            loaded: false,
            inbox,
            attached: true,
        }
    }

    pub(super) fn set_total_score(&mut self, tree: &mut Tree, now: f64, total: i64) {
        if self.score.total_score == total {
            return;
        }
        Rc::make_mut(&mut self.score).total_score = total;
        match self.middle.as_mut() {
            Some(MiddleContent::Expanded(middle)) => middle.set_score(tree, now, Rc::clone(&self.score)),
            Some(MiddleContent::Contracted(middle)) => tree.set_text(middle.total, &thousands(total)),
            None => {}
        }
    }

    /// The score's star rating arrived after the panel was built (the host calculates the played score's in the background): the stored
    /// rating the panel shows is replaced, expanded and contracted alike.
    pub(super) fn set_stars(&mut self, tree: &mut Tree, now: f64, stars: f64) {
        if self.score.beatmap.stars == stars {
            return;
        }
        Rc::make_mut(&mut self.score).beatmap.stars = stars;
        match self.middle.as_mut() {
            Some(MiddleContent::Expanded(middle)) => middle.set_stars(tree, now, Rc::clone(&self.score)),
            Some(MiddleContent::Contracted(middle)) => middle.icon_bg.set(tree, crate::song_select::theme::for_star_difficulty(stars)),
            None => {}
        }
    }

    pub fn state(&self) -> PanelState {
        self.state
    }

    pub fn is_loaded(&self) -> bool {
        self.loaded
    }

    /// `ScorePanel.State = value`. `changed` tells the list the panel was expanded (`StateChanged`).
    pub fn set_state(&mut self, tree: &mut Tree, env: &mut Env, value: PanelState, now: f64) -> bool {
        if self.state == value {
            return false;
        }
        self.state = value;
        if self.loaded {
            self.update_state(tree, env, now);
            if value == PanelState::Expanded {
                self.play_appear_sample(tree, env);
            }
        }
        true
    }

    fn play_appear_sample(&self, tree: &Tree, env: &mut Env) {
        // channel.Frequency.Value = 0.99 + RNG.NextDouble(0.2)
        let f = 0.99 + rng::next_double_max(0.2);
        let mut p = SamplePlay::new("Results/score-panel-focus");
        p.frequency = f;
        p.balance = self.stereo_balance(tree);
        env.out.play_sample(env.rep, p);
    }

    /// `audioContent.Balance.Value` of `Update`: the panel's place across the game's width, as lazer's
    /// `(Math.Clamp(ScreenSpaceDrawQuad.Centre.X / game.ScreenSpaceDrawQuad.Width, -1, 1) * 2 - 1) * SFX_STEREO_STRENGTH`.
    // lazer: osu.Game/Screens/Ranking/ScorePanel.cs ScorePanel.Update; osu.Game/OsuGameBase.cs SFX_STEREO_STRENGTH
    pub fn stereo_balance(&self, tree: &Tree) -> f64 {
        const SFX_STEREO_STRENGTH: f32 = 0.6;
        let q = tree.screen_space_draw_quad(self.root);
        let centre_x = (q.tl.x + q.br.x) / 2.0;
        let game = tree.screen_space_draw_quad(tree.root()).width();
        f64::from(((centre_x / game).clamp(-1.0, 1.0) * 2.0 - 1.0) * SFX_STEREO_STRENGTH)
    }

    /// `ScorePanel.Size = size` (the tracking container follows)
    fn set_panel_size(&mut self, tree: &mut Tree, size: Vec2) {
        tree.set_size(self.root, size);
        tree.set_size(self.tracking, size);
    }

    /// `ScorePanel.updateState`
    fn update_state(&mut self, tree: &mut Tree, env: &mut Env, now: f64) {
        let first_load = self.top.is_none();
        // topLayerContent?.FadeOut(content_fade_duration).Expire()
        if let Some(top) = self.top.take() {
            env.circulars.forget_subtree(tree, top.root());
            let s = tree.apply_op(top.root(), Op::FadeOut { duration: CONTENT_FADE_DURATION, easing: Easing::None });
            tree.seq_append_op(s, Op::Expire { calculate_lifetime_start: false });
        }
        // lazer: ScorePanel.cs ScorePanel.updateState. FadeOut().Expire() leaves the old
        // rolling counters and badges updating alongside the replacement until the fade ends.
        if let Some(old) = self.middle.take() {
            tree.apply_op(old.root(), Op::FadeOut { duration: CONTENT_FADE_DURATION, easing: Easing::None });
            self.fading.push((now + CONTENT_FADE_DURATION, old));
        }
        let size;
        match self.state {
            PanelState::Expanded => {
                size = v2(EXPANDED_WIDTH, EXPANDED_HEIGHT);
                self.set_panel_size(tree, size);
                tree.apply_op(self.top_bg, Op::FadeColour { colour: expanded_top_colour(), duration: RESIZE_DURATION, easing: Easing::OutQuint });
                tree.apply_op(self.middle_bg, Op::FadeColour { colour: expanded_middle_colour(), duration: RESIZE_DURATION, easing: Easing::OutQuint });
                let top = ExpandedTop::new(tree, env, self.top_content_container, &self.score, first_load);
                tree.set_alpha(top.root, 0.0);
                self.top = Some(TopContent::Expanded(top));
                let mid = ExpandedMiddle::new(tree, env, self.middle_content_container, self.score.clone(), self.display_with_flair);
                tree.set_alpha(mid.root, 0.0);
                self.middle = Some(MiddleContent::Expanded(Box::new(mid)));
                // only the first expanded display should happen with flair.
                self.display_with_flair = false;
            }
            PanelState::Contracted => {
                size = v2(CONTRACTED_WIDTH, CONTRACTED_HEIGHT);
                self.set_panel_size(tree, size);
                tree.apply_op(self.top_bg, Op::FadeColour { colour: contracted_colour(), duration: RESIZE_DURATION, easing: Easing::OutQuint });
                tree.apply_op(self.middle_bg, Op::FadeColour { colour: contracted_colour(), duration: RESIZE_DURATION, easing: Easing::OutQuint });
                let top = contracted_top(tree, self.top_content_container, self.score_position);
                tree.set_alpha(top.root, 0.0);
                self.top = Some(TopContent::Contracted(top));
                let mid = contracted_middle(tree, env, self.middle_content_container, &self.score);
                tree.set_alpha(mid.root, 0.0);
                self.middle = Some(MiddleContent::Contracted(mid));
            }
        }
        tree.apply_op(self.audio, Op::ResizeTo { size, duration: RESIZE_DURATION, easing: Easing::OutQuint });
        tree.apply_op(self.audio_content, Op::ResizeTo { size, duration: RESIZE_DURATION, easing: Easing::OutQuint });

        let top_layer_expanded = tree.node(self.top_layer).position.y < 0.0;
        // If the top layer was already expanded, then we don't need to wait for the resize
        let delay = if top_layer_expanded { 0.0 } else { RESIZE_DURATION + TOP_LAYER_EXPAND_DELAY };
        tree.begin_delayed_sequence(self.root, delay, true);
        tree.apply_op(self.top_layer, Op::FadeIn { duration: 0.0, easing: Easing::None });
        let half = match self.state {
            PanelState::Expanded => EXPANDED_TOP_LAYER_HEIGHT / 2.0,
            PanelState::Contracted => CONTRACTED_TOP_LAYER_HEIGHT / 2.0,
        };
        tree.apply_op(self.top_layer, Op::MoveToY { y: -half, duration: TOP_LAYER_EXPAND_DURATION, easing: Easing::OutQuint });
        tree.apply_op(self.middle_layer, Op::MoveToY { y: half, duration: TOP_LAYER_EXPAND_DURATION, easing: Easing::OutQuint });
        if let Some(t) = &self.top {
            tree.apply_op(t.root(), Op::FadeIn { duration: CONTENT_FADE_DURATION, easing: Easing::None });
        }
        if let Some(m) = &self.middle {
            tree.apply_op(m.root(), Op::FadeIn { duration: CONTENT_FADE_DURATION, easing: Easing::None });
        }
        tree.end_delayed_sequence(self.root, delay, true);
        let _ = now;
    }

    /// `ScorePanel.LoadComplete`, the content updates and the commands of the panel's input handler. Returns whether the panel was clicked
    /// (`OnClick`: a contracted panel expands, an expanded one asks for `PostExpandAction`).
    pub fn update(&mut self, tree: &mut Tree, env: &mut Env, now: f64) -> PanelClick {
        let mut click = PanelClick::None;
        if !self.loaded && tree.node(self.root).loaded() {
            self.loaded = true;
            self.update_state(tree, env, now);
            tree.finish_transforms(self.top_bg, Some(Member::Colour));
            tree.finish_transforms(self.middle_bg, Some(Member::Colour));
        }
        let cmds: Vec<PanelCmd> = self.inbox.borrow_mut().drain(..).collect();
        for c in cmds {
            match c {
                PanelCmd::Click => {
                    if self.state == PanelState::Contracted {
                        click = PanelClick::Expand;
                    } else {
                        click = PanelClick::PostExpand;
                    }
                }
            }
        }
        if self.loaded {
            self.cover.update(tree, env.circulars.elapsed());
            if let Some(TopContent::Expanded(t)) = &mut self.top {
                t.update(tree, env);
            }
            self.fading.retain_mut(|(until, content)| {
                if now < *until {
                    content.update(tree, env, now, self.score.beatmap.stars);
                    true
                } else {
                    // Release layout callbacks before a new widget can reuse any of these ids.
                    env.circulars.forget_subtree(tree, content.root());
                    tree.remove(content.root());
                    false
                }
            });
            if let Some(content) = &mut self.middle {
                content.update(tree, env, now, self.score.beatmap.stars);
            }
        }
        click
    }
}

/// What a click on the panel asks of the list.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum PanelClick {
    None,
    /// `State = Expanded`
    Expand,
    /// `PostExpandAction`
    PostExpand,
}

/// `new ContractedPanelTopContent { ScorePosition = ... }`
fn contracted_top(tree: &mut Tree, parent: NodeId, position: Option<i32>) -> ContractedTop {
    let root = class(tree, parent, "ContractedPanelTopContent");
    rel_both(tree, root);
    let t = text(tree, root, &position.map(|p| format!("#{p}")).unwrap_or_default(), default_font(18.0, FontWeight::Bold));
    anchor_origin(tree, t, Anchor::TOP_CENTRE);
    tree.set_y(t, 6.0);
    ContractedTop { root, text: t }
}

/// `new ContractedPanelMiddleContent(score)`
fn contracted_middle(tree: &mut Tree, env: &mut Env, parent: NodeId, score: &ResultsScore) -> ContractedMiddle {
    let root = class(tree, parent, "ContractedPanelMiddleContent");
    rel_both(tree, root);
    let grid = tree.add(root, Kind::Grid);
    rel_both(tree, grid);
    tree.set_grid_dimensions(grid, &[Dimension::DISTRIBUTED, Dimension::with_mode(GridSizeMode::Absolute, 45.0)], &[]);

    let card = tree.add_grid_cell(grid, 0, 0, Kind::Container);
    rel_both(tree, card);
    tree.set_masking(card, true);
    tree.set_corner_exponent(card, 2.5);
    tree.set_corner_radius(card, 20.0);
    tree.set_edge_effect(card, EdgeEffect { kind: EdgeEffectType::Shadow, radius: 1.0, offset: v2(0.0, 2.0), colour: Color4::new(0.0, 0.0, 0.0, 0.25), ..EdgeEffect::default() });
    let b = fill_box(tree, card);
    tree.set_colour(b, col(hex("444")));
    // `CoverBackground` over the card (its delayed load is driven by `update`, as the expanded cover's is)
    let cover = Cover::new(tree, card);
    let f = flow(tree, card, FillDirection::Vertical, Axes::NONE);
    rel_both(tree, f);
    tree.set_padding(f, MarginPadding::all(10.0));
    tree.set_spacing(f, v2(0.0, 10.0));
    let avatar = Avatar::new(tree, f, 110.0);
    anchor_origin(tree, avatar.root, Anchor::TOP_CENTRE);
    tree.set_edge_effect(avatar.root, EdgeEffect { kind: EdgeEffectType::Shadow, radius: 8.0, offset: v2(0.0, 1.0), colour: Color4::new(0.0, 0.0, 0.0, 0.15), ..EdgeEffect::default() });
    clickable_username(tree, env, f, &score.username);

    let create_statistic = |tree: &mut Tree, parent: NodeId, key: &str, value: &str| {
        let c = container(tree, parent);
        tree.set_relative_size_axes(c, Axes::X);
        tree.set_auto_size_axes(c, Axes::Y);
        let k = text(tree, c, &to_title(key), default_font(12.0, FontWeight::SemiBold));
        anchor_origin(tree, k, Anchor::CENTRE_LEFT);
        let v = text(tree, c, value, default_font(12.0, FontWeight::SemiBold));
        anchor_origin(tree, v, Anchor::CENTRE_RIGHT);
        tree.set_colour(v, col(hex("#FFDD55")));
    };
    let hits = flow(tree, f, FillDirection::Vertical, Axes::Y);
    tree.set_relative_size_axes(hits, Axes::X);
    tree.set_spacing(hits, v2(0.0, 5.0));
    for r in score.statistics_for_display().iter().filter(|s| !is_bonus(s)) {
        let value = match r.max_count {
            None => format!("{}", r.count),
            Some(m) => format!("{}/{}", r.count, m),
        };
        create_statistic(tree, hits, r.display_name, &value);
    }
    let totals = flow(tree, f, FillDirection::Vertical, Axes::Y);
    tree.set_relative_size_axes(totals, Axes::X);
    tree.set_margin(totals, MarginPadding { top: 10.0, ..MarginPadding::ZERO });
    tree.set_spacing(totals, v2(0.0, 5.0));
    create_statistic(tree, totals, "max combo", &format!("x{}", score.max_combo));
    create_statistic(tree, totals, "accuracy", &crate::hud::util::format_accuracy(score.accuracy));

    let icons = flow(tree, f, FillDirection::Full, Axes::Y);
    anchor_origin(tree, icons, Anchor::TOP_CENTRE);
    tree.set_relative_size_axes(icons, Axes::X);
    tree.set_spacing(icons, v2(3.0, 3.0));
    let (di, icon_bg) = difficulty_icon(tree, icons, env.circulars, env.textures, 20.0, crate::song_select::theme::for_star_difficulty(score.beatmap.stars));
    anchor_origin(tree, di, Anchor::TOP_CENTRE);
    tree.set_margin(di, MarginPadding { right: 2.0, ..MarginPadding::ZERO });
    // lazer: ContractedPanelMiddleContent: `score.Mods.AsOrdered().Select(m => new ModIcon(m) { TopCentre, Scale 0.3, Margin.Top = -6 })`
    let ordered: Vec<&str> = score.mods.iter().map(String::as_str).collect();
    for acronym in crate::hud::mods::as_ordered(&ordered) {
        let mi = crate::results::widgets::mod_icon(tree, icons, env.textures, acronym, score.configured_mod(acronym));
        anchor_origin(tree, mi, Anchor::TOP_CENTRE);
        tree.set_scale(mi, v2(0.3, 0.3));
        tree.set_margin(mi, MarginPadding { top: -6.0, ..MarginPadding::ZERO });
    }

    // the score and the rank
    let low = tree.add_grid_cell(grid, 1, 0, Kind::Grid);
    rel_both(tree, low);
    tree.set_padding(low, MarginPadding { top: 5.0, bottom: 5.0, ..MarginPadding::ZERO });
    tree.set_grid_dimensions(low, &[Dimension::AUTO_SIZE], &[]);
    let st = tree.add_grid_cell(low, 0, 0, Kind::Text);
    crate::text::init_osu_sprite_text(tree, st);
    tree.set_text(st, &thousands(score.total_score));
    tree.set_font(st, default_font(20.0, FontWeight::Medium).with_fixed_width(true));
    tree.set_spacing(st, v2(-1.0, 0.0));
    centre(tree, st);
    let rc = tree.add_grid_cell(low, 1, 0, Kind::Container);
    rel_both(tree, rc);
    tree.set_padding(rc, MarginPadding { top: 2.0, ..MarginPadding::ZERO });
    let rank = DrawableRank::new(tree, rc, score.rank, env.circulars);
    centre(tree, rank.root);
    ContractedMiddle { root, avatar, total: st, cover, icon_bg }
}

fn is_bonus(s: &HitResultDisplayStatistic) -> bool {
    matches!(s.result, osu_judge::HitResult::LargeBonus | osu_judge::HitResult::SmallBonus)
}

/// `LocalisableString.ToTitle()`
fn to_title(s: &str) -> String {
    s.split(' ')
        .map(|w| {
            let mut c = w.chars();
            match c.next() {
                Some(f) => f.to_uppercase().collect::<String>() + c.as_str(),
                None => String::new(),
            }
        })
        .collect::<Vec<_>>()
        .join(" ")
}
