//! `DrawableGameplayLeaderboard` and its `DrawableGameplayLeaderboardScore`: the in-play leaderboard of the skin's ruleset components.
//!
//! lazer: osu.Game/Screens/Play/HUD/DrawableGameplayLeaderboard.cs, osu.Game/Screens/Play/HUD/DrawableGameplayLeaderboardScore.cs
//!
//! The live row is the player's own (tracked) score, fed by the same values as the score and accuracy counters
//! (`GameplayLeaderboardScore.TotalScore`, `Accuracy`) and, for its combo, the highest combo
//! (`ScoreProcessor.HighestCombo`: the solo provider's `ComboDisplayMode.Highest`), without the rolling the counters add.
//!
//! Live attempts compare against the local scores for the chosen difficulty. A replay can carry its saved row.
//! A host without a leaderboard provider (including the headless reference) retains the unranked "-".
//! The rows move and the board scrolls as lazer's flow and scroll container do, computed here so that a long board needs only
//! the rows near the visible part. As in lazer, a frame's fades and scroll target read the layout and the scroll the frame before left
//! (`Update` runs before the children), and the flow's height follows its rows over `AutoSizeDuration` (half the `LayoutDuration`).
//! shortcut: a new board shows at most `UNFOLD_ROWS` saved rows while they are stacked, so a longer one misses its lower rows until they
//! are a quarter unfolded (the first 30 ms); upgrade when a row costs fewer nodes (21 now, built again by every restart).
//!
//! `avatarLayer.CreateProxy()` (the avatar drawn above the right layer) is left out (osu-ui has
//! no proxy drawables, so the right layer's translucent gradient covers the avatar's right half in the pixel output; it is not part of
//! the oracle's dump), and the avatar is the default guest avatar (`Online/avatar-guest`) as the oracle's offline user has.
//! Upgrade with a proxy node in osu-ui and the online model.

use super::feed::HudSetup;
use super::textures::HudTextures;
use super::util::*;
use crate::button::SHEAR;
use crate::text::init_osu_sprite_text;
use osu_ui::*;

/// Local scores ordered by display score, with accuracy and highest combo.
pub type LocalScores = std::sync::Arc<[(i64, f64, i32)]>;

const PANEL_HEIGHT: f32 = 38.0;
const BOARD_HEIGHT: f32 = 300.0;
const ROW_STEP: f32 = PANEL_HEIGHT + 2.5;
const AVATAR_SIZE: f32 = PANEL_HEIGHT;
const LEFT_PANEL_EXTENSION_WIDTH: f32 = 20.0;
const REGULAR_LEFT_PANEL_WIDTH: f32 = AVATAR_SIZE + AVATAR_SIZE / 2.0;
const EXTENDED_LEFT_PANEL_WIDTH: f32 = REGULAR_LEFT_PANEL_WIDTH + LEFT_PANEL_EXTENSION_WIDTH;
const ACCURACY_COMBO_WIDTH_CUTOFF: f32 = 150.0;
const USERNAME_SCORE_WIDTH_CUTOFF: f32 = 50.0;
const ELASTIC_WIDTH_LENIENCE: f32 = 10.0;
const CORNER_RADIUS: f32 = 10.0;
/// lazer: `panel_transition_duration`, `text_transition_duration`
const PANEL_TRANSITION_DURATION: f64 = 500.0;
const TEXT_TRANSITION_DURATION: f64 = 200.0;
/// `Flow.LayoutDuration`
const LAYOUT_DURATION: f64 = 450.0;
/// `Flow.AutoSizeDuration`, which `LayoutDuration` sets to half of itself (with `LayoutEasing` for its easing).
const AUTO_SIZE_DURATION: f64 = LAYOUT_DURATION / 2.0;
/// The saved rows a new board can show while its rows are still stacked.
const UNFOLD_ROWS: usize = 32;
/// `Scheduler.AddDelayed(sort, 1000, true)`
const SORT_INTERVAL: f64 = 1000.0;

/// `DisplayOrder` (from 0) of saved row `index`, or of the tracked score (`None`), with `above` saved scores over the tracked one.
fn order(index: Option<usize>, above: usize) -> usize {
    index.map_or(above, |i| i + usize::from(i >= above))
}

/// How far a transform of the flow (`LayoutEasing`: `OutQuint`) is.
// framework: Interpolation.cs GenericInterpolation.ValueAt (`Vector2`: float arithmetic)
fn flow_progress(start: f64, duration: f64, now: f64) -> f32 {
    if now >= start + duration {
        return 1.0;
    }
    let current = (now - start).max(0.0) as f32;
    Easing::OutQuint.apply(f64::from(current / duration as f32)) as f32
}

/// The flow's running layout transforms. shortcut: a move starts from the end of the one before (sorts are 1000 ms apart), so a sort
/// less than 450 ms after one that a stall delayed skips the rest of that move; upgrade by keeping the move before if it is ever seen.
#[derive(Clone, Copy, PartialEq)]
struct Motion {
    /// The rows above the tracked score before the last sort. `None`: a new board, every row still at the top of the flow.
    from: Option<usize>,
    above: usize,
    /// Infinite until the flow's first layout.
    start: f64,
    /// `flow_progress` at the last frame.
    progress: f32,
}

impl Motion {
    /// The row's top in the flow.
    fn y(&self, index: Option<usize>) -> f32 {
        let to = order(index, self.above) as f32 * ROW_STEP;
        let from = self.from.map_or(0.0, |above| order(index, above) as f32 * ROW_STEP);
        from + self.progress * (to - from)
    }

    /// The lowest edge of the flow's rows, `saved` of them besides the tracked one.
    fn bottom(&self, saved: usize) -> f32 {
        let tracked = self.y(None);
        saved.checked_sub(1).map_or(tracked, |last| self.y(Some(last)).max(tracked)) + PANEL_HEIGHT
    }
}

/// The flow's automatic height.
#[derive(Clone, Copy)]
struct FlowHeight {
    from: f32,
    to: f32,
    start: f64,
    current: f32,
}

impl FlowHeight {
    fn at_rest(height: f32) -> FlowHeight {
        FlowHeight { from: height, to: height, start: 0.0, current: height }
    }

    /// One frame. Every frame that moves the lowest row starts a new resize from the height reached so far, as in lazer.
    // framework: CompositeDrawable.cs CompositeDrawable.autoSizeResizeTo
    fn update(&mut self, now: f64, bottom: f32) {
        let progress = flow_progress(self.start, AUTO_SIZE_DURATION, now);
        self.current = if progress == 1.0 { self.to } else { self.from + progress * (self.to - self.from) };
        if self.to != bottom {
            *self = FlowHeight { from: self.current, to: bottom, start: now, current: self.current };
        }
    }
}

/// `ScrollContainer.Current` and `Target`
#[derive(Clone, Copy, PartialEq)]
struct Scroll {
    current: f64,
    target: f64,
}

impl Scroll {
    // framework: ScrollContainer.cs ScrollContainer.ScrollableExtent
    fn extent(flow_height: f32) -> f64 {
        f64::from((flow_height - BOARD_HEIGHT).max(0.0))
    }

    /// `ScrollTo(target)`, with `ClampExtension` 0.
    fn to(&mut self, target: f64, extent: f64) {
        self.target = target.min(extent).max(0.0);
    }

    /// `elapsed` ms towards the target, with the default `DistanceDecayJump`.
    // framework: ScrollContainer.cs ScrollContainer.updatePosition (with `ClampExtension` 0 its clamping force only clamps the target)
    fn update(&mut self, extent: f64, elapsed: f64) {
        if self.current > extent {
            self.to(self.target, extent);
        }
        self.current = self.target + (self.current - self.target) * (-0.01 * elapsed).exp();
        if (self.current - self.target).abs() <= 1e-7 {
            self.current = self.target;
        }
    }
}

/// What the rows' colours follow from: the layout and the scroll position the frame before left, and the new scroll target.
#[derive(Clone, Copy, PartialEq)]
struct Fade {
    layout: Motion,
    scroll: f64,
    requires_scroll: bool,
    at_start: bool,
    at_end: bool,
}

impl Fade {
    fn colour(&self, index: Option<usize>) -> ColourInfo {
        if self.requires_scroll { edge_fade(self.layout.y(index), self.scroll, self.at_start, self.at_end) } else { col(Color4::WHITE) }
    }
}

/// The colour of a row whose top is at `y` in a flow that needs scrolling: it fades towards an edge that hides more rows.
// lazer: DrawableGameplayLeaderboard.cs DrawableGameplayLeaderboard.Update
fn edge_fade(y: f32, scroll: f64, at_start: bool, at_end: bool) -> ColourInfo {
    let fade_bottom = (scroll + f64::from(BOARD_HEIGHT)) as f32 - if at_end { 0.0 } else { PANEL_HEIGHT };
    let fade_top = (scroll + f64::from(PANEL_HEIGHT)) as f32 - if at_start { PANEL_HEIGHT } else { 0.0 };
    let bottom = y + PANEL_HEIGHT;
    // Opacities below 0 are kept: they set the gradient's slope, as they do in lazer's vertices.
    let gradient = |top: f32, bottom: f32| vertical(Color4::WHITE, top.min(1.0), Color4::WHITE, bottom.min(1.0));
    let (top_fade, bottom_fade) = (y <= fade_top, bottom >= fade_bottom);
    if !top_fade && !bottom_fade {
        col(Color4::WHITE)
    } else if y > fade_bottom + PANEL_HEIGHT || bottom < fade_top - PANEL_HEIGHT {
        col(with_alpha(Color4::WHITE, 0.0))
    } else if bottom_fade {
        gradient(1.0 - (y - fade_bottom) / PANEL_HEIGHT, 1.0 - (bottom - fade_bottom) / PANEL_HEIGHT)
    } else {
        gradient(1.0 - (fade_top - y) / PANEL_HEIGHT, 1.0 - (fade_top - bottom) / PANEL_HEIGHT)
    }
}

/// `DrawableGameplayLeaderboard`
pub struct GameplayLeaderboard {
    pub root: NodeId,
    /// The flow, holding the tracked row; it sits at that row's place.
    pub flow: NodeId,
    content: NodeId,
    /// The other rows of the flow, drawn under the tracked one (which lazer adds last).
    rows: Option<NodeId>,
    score: LeaderboardScore,
    /// Rows for the saved scores near the visible part: saved score `i` uses row `i % saved.len()` once the board has unfolded.
    saved: Vec<LeaderboardScore>,
    /// The rows of `saved` that stay once the board has unfolded.
    window: usize,
    /// Holds the rows only an unfolding board needs.
    unfold_rows: Option<NodeId>,
    local: Option<LocalScores>,
    motion: Motion,
    height: FlowHeight,
    scroll: Scroll,
    next_sort: f64,
    last_time: Option<f64>,
    /// What the rows were last placed and coloured for.
    drawn: Option<(Motion, f64, Fade)>,
    /// the scroll container's `OsuScrollbar` (lazers `Scrollbar`, second child of the scroll container)
    scrollbar: NodeId,
    visible: bool,
}

/// `DrawableGameplayLeaderboardScore`
struct LeaderboardScore {
    root: NodeId,
    position: NodeId,
    panel: NodeId,
    left_layer: NodeId,
    left_gradient: NodeId,
    right_gradient: NodeId,
    right_layer: NodeId,
    username: NodeId,
    accuracy_text: NodeId,
    score_text: NodeId,
    combo_text: NodeId,
    /// `scoreComponents`: the username, score, accuracy and combo; it fades with the panel's expansion
    components: NodeId,
    expanded: bool,
    /// The saved score's index (0 for the tracked row) and the `DisplayOrder` this row last showed.
    shown: Option<(usize, usize)>,
    last_score: Option<i64>,
    last_accuracy: Option<f64>,
    last_combo: Option<i32>,
    last_root_width: Option<f32>,
    /// the right layer's width and the cut-off alphas seen by the last `post_update`
    last_layer_width: Option<f32>,
}

fn torus(size: f32, weight: FontWeight) -> FontUsage {
    OsuFont::get_font(Typeface::Torus, size, weight, false, false)
}

/// `OsuColour.Orange2`, `Blue4` (the colours of a tracked and of an other score)
fn panel_colour(tracked: bool) -> Color4 {
    if tracked {
        hex("ebc247")
    } else {
        hex("2e576b")
    }
}

/// `setPanelColour`: the gradients of the three layers.
fn vertical(top: Color4, a_top: f32, bottom: Color4, a_bottom: f32) -> ColourInfo {
    ColourInfo::gradient_vertical(SrgbColour(with_alpha(top, a_top)), SrgbColour(with_alpha(bottom, a_bottom)))
}

impl GameplayLeaderboard {
    /// `new DrawableGameplayLeaderboard()` with the player's score in it, loaded, in `parent`.
    pub fn add(tree: &mut Tree, parent: NodeId, setup: &HudSetup, textures: &HudTextures) -> GameplayLeaderboard {
        // Extra lenience is applied so the scores don't get cut off from the left due to elastic easing transforms.
        let shear_width = PANEL_HEIGHT * SHEAR.x;
        let x_offset = shear_width + ELASTIC_WIDTH_LENIENCE;

        let root = composite(tree, parent, "DrawableGameplayLeaderboard");
        let scroll = composite(tree, root, "InputDisabledScrollContainer");
        tree.set_masking(scroll, true);
        // the scroll container's content: `RelativeSizeAxes = X`, auto size Y
        let content = composite(tree, scroll, "Container");
        let flow = tree.add(content, Kind::FillFlow);
        let score = LeaderboardScore::add(tree, flow, setup, textures, shear_width, true);
        tree.set_direction(flow, FillDirection::Vertical);
        tree.set_spacing(flow, v2(2.5, 2.5));
        tree.set_relative_size_axes(flow, Axes::X);
        tree.set_x(flow, x_offset);
        tree.set_auto_size_axes(flow, Axes::Y);
        tree.set_alpha(flow, 0.0);
        tree.set_relative_size_axes(content, Axes::X);
        tree.set_auto_size_axes(content, Axes::Y);
        // lazer: OsuScrollContainer.OsuScrollbar (the ScrollbarContainer of the InputDisabledScrollContainer): anchored
        // TopRight with 3 px margins, width 10 (`SCROLL_BAR_WIDTH`), RelativeSizeAxes Y, additive, corner radius 5, its
        // Box filling it; colour `OsuColour.Gray8` (#888). The one row fits the 300 height, so ScrollContainer fades it
        // out (200 ms) and ResizeTo clamps its height to the full height (Size (10, 1) with relative Y).
        let scrollbar = composite(tree, scroll, "OsuScrollbar");
        tree.set_anchor(scrollbar, Anchor::TOP_RIGHT);
        tree.set_origin(scrollbar, Anchor::TOP_RIGHT);
        tree.set_relative_size_axes(scrollbar, Axes::Y);
        tree.set_size(scrollbar, v2(10.0, 1.0));
        tree.set_margin(scrollbar, MarginPadding { left: 3.0, right: 3.0, ..MarginPadding::ZERO });
        tree.set_colour(scrollbar, col(hex("888888")));
        tree.set_alpha(scrollbar, 0.0);
        tree.set_blending(scrollbar, BlendingParameters::ADDITIVE);
        tree.set_masking(scrollbar, true);
        tree.set_corner_radius(scrollbar, 5.0);
        let scrollbar_box = box_node(tree, scrollbar);
        fill_parent(tree, scrollbar_box);
        fill_parent(tree, scroll);
        tree.set_width(root, 260.0 + x_offset);
        tree.set_height(root, BOARD_HEIGHT);
        let mut leaderboard = GameplayLeaderboard { root, flow, content, rows: None, score, saved: Vec::new(), window: 0, unfold_rows: None, local: None, motion: Motion { from: None, above: 0, start: f64::INFINITY, progress: 0.0 }, height: FlowHeight::at_rest(0.0), scroll: Scroll { current: 0.0, target: 0.0 }, next_sort: 0.0, last_time: None, drawn: None, scrollbar, visible: false };
        leaderboard.set_visibility(tree, true, true, false);
        leaderboard
    }

    /// lazer: SoloGameplayLeaderboardProvider.cs SoloGameplayLeaderboardProvider.LoadComplete
    /// Called once when attaching the HUD. A complete local list (even an empty one) gives the player a rank.
    pub fn set_local_scores(&mut self, tree: &mut Tree, setup: &HudSetup, textures: &HudTextures, scores: LocalScores) {
        debug_assert!(self.local.is_none());
        debug_assert!(scores.windows(2).all(|w| w[0].0 >= w[1].0));
        // An edge of a panel can be visible at both ends of the scroll container, and a row can be one place from its own.
        let capacity = (BOARD_HEIGHT / ROW_STEP).ceil() as usize + 2;
        let rows = tree.add_with_depth(self.content, Kind::Container, 1.0);
        tree.set_relative_size_axes(rows, Axes::X);
        tree.set_size(rows, v2(1.0, BOARD_HEIGHT));
        tree.set_x(rows, tree.node(self.flow).position.x);
        tree.set_alpha(rows, 0.0);
        if self.visible {
            tree.apply_op(rows, Op::FadeTo { alpha: 1.0, duration: 100.0, easing: Easing::OutQuint });
        }
        let count = scores.len().min(UNFOLD_ROWS);
        let mut parent = rows;
        self.saved = Vec::with_capacity(count);
        for i in 0..count {
            if i == capacity {
                parent = tree.add(rows, Kind::Container);
                tree.set_relative_size_axes(parent, Axes::X);
                tree.set_size(parent, v2(1.0, BOARD_HEIGHT));
                self.unfold_rows = Some(parent);
            }
            self.saved.push(LeaderboardScore::add(tree, parent, setup, textures, PANEL_HEIGHT * SHEAR.x, false));
        }
        self.window = count.min(capacity);
        self.rows = Some(rows);
        self.local = Some(scores);
    }

    /// One frame of the provider's sort, the flow's layout transforms and the scroll container.
    // lazer: SoloGameplayLeaderboardProvider.cs SoloGameplayLeaderboardProvider.sort
    // lazer: DrawableGameplayLeaderboard.cs DrawableGameplayLeaderboard.Update, sort
    fn update_positions(&mut self, tree: &mut Tree, total: i64) {
        let Some(scores) = &self.local else { return };
        let now = tree.time_of(self.flow);
        // Local score has the last tiebreaker, including against more than one tied score.
        let above = scores.partition_point(|&(s, _, _)| s >= total);
        // `Update` comes before the flow's transforms and layout: it sees the rows where the last frame left them.
        let mut layout = self.motion;
        let mut settle = false;
        let elapsed = match self.last_time.replace(now) {
            Some(last) if now >= last => {
                // framework: ScheduledDelegate.cs ScheduledDelegate.SetNextExecution: a repeat keeps its phase, also after a stall
                if now >= self.next_sort {
                    self.next_sort += ((now - self.next_sort) / SORT_INTERVAL).floor() * SORT_INTERVAL + SORT_INTERVAL;
                    if above != self.motion.above {
                        self.motion = Motion { from: Some(self.motion.above), above, start: now, progress: 0.0 };
                    }
                }
                // framework: CompositeDrawable.cs CompositeDrawable.UpdateSubTree: the flow is first laid out in the frame after the one
                // that starts its fade-in, as nothing under a drawable of alpha 0 updates.
                if self.motion.start == f64::INFINITY && now > last {
                    self.motion.start = now;
                }
                now - last
            }
            last => {
                // A play starts with every row at the top. A HUD rebuilt by a seek (osu-rs) already has a score: it starts at rest.
                settle = last.is_some() || total != 0;
                let (start, progress) = if settle { (f64::NEG_INFINITY, 1.0) } else { (f64::INFINITY, 0.0) };
                self.motion = Motion { from: settle.then_some(above), above, start, progress };
                self.height = FlowHeight::at_rest(if settle { self.motion.bottom(scores.len()) } else { 0.0 });
                self.scroll = Scroll { current: 0.0, target: 0.0 };
                self.next_sort = now + SORT_INTERVAL;
                layout = self.motion;
                0.0
            }
        };

        let extent = Scroll::extent(self.height.current);
        let requires_scroll = self.height.current > BOARD_HEIGHT;
        if requires_scroll {
            self.scroll.to(f64::from(layout.y(None)) + f64::from(PANEL_HEIGHT / 2.0) - f64::from(BOARD_HEIGHT / 2.0), extent);
            if settle {
                self.scroll.current = self.scroll.target;
            }
        }
        // framework: ScrollContainer.cs ScrollContainer.IsScrolledToStart, IsScrolledToEnd (`Precision.FLOAT_EPSILON`)
        let lenience = f64::from(1e-3f32);
        let fade = Fade { layout, scroll: self.scroll.current, requires_scroll, at_start: 0.0 > self.scroll.target - lenience, at_end: self.scroll.target > extent - lenience };

        // the children: the flow's transforms and height, then the scroll container
        self.motion.progress = flow_progress(self.motion.start, LAYOUT_DURATION, now);
        // the height starts with the flow's first layout, not in the frame that starts its fade-in
        if self.motion.start != f64::INFINITY {
            self.height.update(now, self.motion.bottom(scores.len()));
        }
        self.scroll.update(Scroll::extent(self.height.current), elapsed);

        // At rest nothing below changes.
        let motion = self.motion;
        let drawn = Some((motion, self.scroll.current, fade));
        if self.drawn == drawn {
            return;
        }
        self.drawn = drawn;
        let scroll = self.scroll.current as f32;

        self.score.set_rank(tree, 0, motion.above, true);
        tree.set_y(self.flow, motion.y(None) - scroll);
        tree.set_colour(self.score.root, fade.colour(None));

        let unfolding = motion.from.is_none() && motion.progress < 1.0;
        if !unfolding && let Some(extra) = self.unfold_rows.take() {
            tree.set_alpha(extra, 0.0);
            self.saved.truncate(self.window);
        }
        let count = self.saved.len();
        if count == 0 {
            return;
        }
        // The first row whose lowest place reaches into the board. Rows are all at the top while a new board unfolds.
        let spread = if motion.from.is_none() { motion.progress } else { 1.0 };
        let first = (((scroll - PANEL_HEIGHT) / (ROW_STEP * spread)).floor() as usize).min(scores.len() - count);
        for index in first..first + count {
            // A row keeps its nodes (and their running transforms) for as long as it is near the board. Unfolding rows overlap, so
            // theirs are in drawing order.
            let row = &mut self.saved[if unfolding { index - first } else { index % count }];
            let (score, accuracy, combo) = scores[index];
            row.set_values(tree, score, accuracy, combo);
            row.set_rank(tree, index, order(Some(index), motion.above), false);
            tree.set_y(row.root, motion.y(Some(index)) - scroll);
            tree.set_colour(row.root, fade.colour(Some(index)));
        }
    }

    pub fn set_visibility(&mut self, tree: &mut Tree, configured: bool, show_leaderboard: bool, always_shown: bool) {
        // lazer: DrawableGameplayLeaderboard.cs DrawableGameplayLeaderboard.updateState
        let visible = show_leaderboard && (configured || always_shown);
        if self.visible != visible {
            self.visible = visible;
            // prevents weird delay in the flow correctly appearing when toggling the leaderboard on
            if tree.node(self.flow).alpha < 1.0 {
                self.scroll = Scroll { current: 0.0, target: 0.0 };
            }
            for node in std::iter::once(self.flow).chain(self.rows) {
                tree.apply_op(node, Op::FadeTo { alpha: if visible { 1.0 } else { 0.0 }, duration: 100.0, easing: Easing::OutQuint });
            }
        }
    }

    /// lazer: DrawableGameplayLeaderboard.updateState: `expanded.Value = !CollapseDuringGameplay.Value || userPlayingState.Value != Playing ||
    /// holdingForHUD.Value` (`CollapseDuringGameplay` is on by default). `playing` is `LocalUserPlayingState.Playing`: a play that is not a replay,
    /// not paused, not failed and not in a break. `holding_for_hud` is `HoldForHUD`'s key (Control) held.
    pub fn set_play_state(&mut self, tree: &mut Tree, playing: bool, holding_for_hud: bool) {
        self.score.set_expanded(tree, !playing || holding_for_hud);
        for saved in &mut self.saved {
            saved.set_expanded(tree, !playing || holding_for_hud);
        }
    }

    /// The tracked score's values (`GameplayLeaderboardScore.TotalScore`, `Accuracy`, `Combo` — the
    /// highest combo, see the file head), before `Tree::update`.
    pub fn update(&mut self, tree: &mut Tree, total_score: i64, accuracy: f64, combo: i32) {
        self.score.set_values(tree, total_score, accuracy, combo);
        self.update_positions(tree, total_score);
    }

    /// After `Tree::update`: `DrawableGameplayLeaderboardScore.Update` (the right layer's width follows the drawn width).
    /// Returns whether any property changed.
    pub fn post_update(&mut self, tree: &mut Tree) -> bool {
        let mut changed = self.score.post_update(tree);
        for saved in &mut self.saved {
            changed |= saved.post_update(tree);
        }
        changed
    }

    /// The tracked score's right layer: its width is the panel's expansion (19 collapsed, the rest of the row expanded).
    pub fn right_layer(&self) -> NodeId {
        self.score.right_layer
    }

    /// The tracked score's text components: they fade with the panel's expansion.
    pub fn score_components(&self) -> NodeId {
        self.score.components
    }

    /// The scroll container's scrollbar node (hidden while the row fits, as in lazer).
    pub fn scrollbar(&self) -> NodeId {
        self.scrollbar
    }
}

impl LeaderboardScore {
    // lazer: DrawableGameplayLeaderboardScore.load
    fn add(tree: &mut Tree, parent: NodeId, setup: &HudSetup, textures: &HudTextures, shear_width: f32, tracked: bool) -> LeaderboardScore {
        // the local user's score is `Tracked`; the panel states of `updatePanelState` for it
        let base = if tracked { panel_colour(true) } else { hex("99eb47") };
        let expanded = setup.replay_loaded;

        let root = composite(tree, parent, "DrawableGameplayLeaderboardScore");
        let panel = tree.add(root, Kind::FillFlow);

        // leftLayer
        let left_layer = composite(tree, panel, "Container");
        let left_gradient = box_node(tree, left_layer);
        fill_parent(tree, left_gradient);
        tree.set_colour(left_gradient, vertical(base, 0.2, base, 0.5));
        let position_holder = composite(tree, left_layer, "Container");
        tree.set_anchor(position_holder, Anchor::TOP_RIGHT);
        tree.set_origin(position_holder, Anchor::TOP_RIGHT);
        let position_text = osu_text(tree, position_holder, "-", torus(14.0, FontWeight::SemiBold));
        tree.set_anchor(position_text, Anchor::CENTRE);
        tree.set_origin(position_text, Anchor::CENTRE);
        tree.set_shear(position_text, v2(-SHEAR.x, 0.0));
        tree.set_width(position_holder, REGULAR_LEFT_PANEL_WIDTH);
        tree.set_padding(position_holder, MarginPadding { right: AVATAR_SIZE / 2.0 - shear_width / 2.0, ..MarginPadding::ZERO });
        tree.set_relative_size_axes(position_holder, Axes::Y);
        tree.set_relative_size_axes(left_layer, Axes::Y);

        // avatarLayer
        let avatar_layer = composite(tree, panel, "Container");
        let avatar_clip = composite(tree, avatar_layer, "Container");
        tree.set_corner_radius(avatar_clip, CORNER_RADIUS);
        tree.set_masking(avatar_clip, true);
        let score_avatar = composite(tree, avatar_clip, "ScoreAvatar");
        // ScoreAvatar.load: the placeholder box, faded out once the avatar has loaded (`FadeOut(300, InQuint)`)
        let placeholder = box_node(tree, score_avatar);
        fill_parent(tree, placeholder);
        tree.set_colour(placeholder, col(gray(0.1)));
        tree.set_alpha(placeholder, 0.0);
        let avatar = tree.add(score_avatar, Kind::Sprite);
        tree.set_type_name(avatar, "DrawableAvatar");
        tree.set_texture(avatar, textures.avatar_guest.clone());
        tree.set_anchor(avatar, Anchor::CENTRE);
        tree.set_origin(avatar, Anchor::CENTRE);
        fill_parent(tree, avatar);
        tree.set_fill_mode(avatar, FillMode::Fit);
        tree.set_anchor(score_avatar, Anchor::CENTRE);
        tree.set_origin(score_avatar, Anchor::CENTRE);
        tree.set_shear(score_avatar, v2(-SHEAR.x, 0.0));
        tree.set_scale(score_avatar, v2(1.1, 1.1));
        fill_parent(tree, score_avatar);
        fill_parent(tree, avatar_clip);
        tree.set_size(avatar_layer, v2(AVATAR_SIZE, AVATAR_SIZE));
        tree.set_padding(avatar_layer, MarginPadding::all(1.3));
        tree.set_margin(avatar_layer, MarginPadding { left: -AVATAR_SIZE / 2.0, ..MarginPadding::ZERO });

        // rightLayer
        let right_layer = composite(tree, panel, "Container");
        let right_gradient = box_node(tree, right_layer);
        fill_parent(tree, right_gradient);
        tree.set_colour(right_gradient, vertical(base, 0.1, base, 0.3));
        let components = composite(tree, right_layer, "Container");
        let username = grid_row(tree, components, false, ("TruncatingSpriteText", torus(14.0, FontWeight::SemiBold)), ("OsuSpriteText", torus(12.0, FontWeight::SemiBold)));
        let score_grid = grid_row(tree, components, true, ("TruncatingSpriteText", torus(16.0, FontWeight::Regular)), ("OsuSpriteText", torus(12.0, FontWeight::SemiBold)));
        tree.set_anchor(score_grid.1, Anchor::BOTTOM_LEFT);
        tree.set_origin(score_grid.1, Anchor::BOTTOM_LEFT);
        tree.set_anchor(score_grid.2, Anchor::BOTTOM_RIGHT);
        tree.set_origin(score_grid.2, Anchor::BOTTOM_RIGHT);
        fill_parent(tree, components);
        tree.set_padding(components, MarginPadding { left: AVATAR_SIZE / 2.0 + 4.0, right: 20.0, top: 5.0, bottom: 5.0 });
        tree.set_shear(components, v2(-SHEAR.x, 0.0));
        tree.set_relative_size_axes(right_layer, Axes::Y);
        tree.set_margin(right_layer, MarginPadding { left: -AVATAR_SIZE / 2.0, ..MarginPadding::ZERO });

        // onExpanded (final state at load): the right layer's width is `computeRightLayerWidth()` in `Update`, or half an avatar
        if expanded {
            tree.set_width(right_layer, 0.0);
        } else {
            tree.set_width(right_layer, AVATAR_SIZE / 2.0);
            tree.set_alpha(components, 0.0);
        }

        // updatePanelState (final state): a tracked score extends the left layer and sits at the panel's origin
        tree.set_width(left_layer, EXTENDED_LEFT_PANEL_WIDTH);
        tree.set_x(panel, 0.0);
        tree.set_corner_radius(panel, CORNER_RADIUS);
        tree.set_border_thickness(panel, 2.0);
        tree.set_border_colour(panel, vertical(base, 0.2, base, 1.0));
        tree.set_masking(panel, true);
        tree.set_auto_size_axes(panel, Axes::X);
        tree.set_relative_size_axes(panel, Axes::Y);

        tree.set_relative_size_axes(root, Axes::X);
        tree.set_height(root, PANEL_HEIGHT);
        tree.set_shear(root, SHEAR);

        // the initial texts (LoadComplete binds): the score and combo at 0, the accuracy at 100%
        tree.set_text(username.1, setup_username(setup));
        let mut me = LeaderboardScore {
            root,
            position: position_text,
            panel,
            left_layer,
            left_gradient,
            right_gradient,
            right_layer,
            username: username.1,
            accuracy_text: username.2,
            score_text: score_grid.1,
            combo_text: score_grid.2,
            components,
            expanded,
            shown: None,
            last_score: None,
            last_accuracy: None,
            last_combo: None,
            last_root_width: None,
            last_layer_width: None,
        };
        me.set_values(tree, 0, 1.0, 0);
        me
    }

    // lazer: DrawableGameplayLeaderboardScore.cs DrawableGameplayLeaderboardScore.updatePanelState, setPanelColour
    fn set_rank(&mut self, tree: &mut Tree, index: usize, order: usize, tracked: bool) {
        if self.shown == Some((index, order)) {
            return;
        }
        // a row that takes over another score starts in its final state, as a new one does (`LoadComplete`: `FinishTransforms(true)`)
        let animate = self.shown.replace((index, order)).is_some_and(|(i, _)| i == index);
        tree.set_text_fmt(self.position, format_args!("#{}", order + 1));
        let base = if order == 0 { hex("99eb47") } else { panel_colour(tracked) };
        tree.set_colour(self.left_gradient, vertical(base, 0.2, base, 0.5));
        tree.set_colour(self.right_gradient, vertical(base, 0.1, base, 0.3));
        tree.set_border_colour(self.panel, vertical(base, 0.2, base, 1.0));
        let extended = tracked || order == 0;
        let width = if extended { EXTENDED_LEFT_PANEL_WIDTH } else { REGULAR_LEFT_PANEL_WIDTH };
        let x = if extended { 0.0 } else { LEFT_PANEL_EXTENSION_WIDTH };
        if animate {
            tree.apply_op(self.panel, Op::MoveToX { x, duration: PANEL_TRANSITION_DURATION, easing: Easing::OutElastic });
            tree.apply_op(self.left_layer, Op::ResizeWidthTo { width, duration: PANEL_TRANSITION_DURATION, easing: Easing::OutElastic });
        } else {
            tree.clear_transforms(self.panel, Some(Member::X));
            tree.clear_transforms(self.left_layer, Some(Member::Width));
            tree.set_x(self.panel, x);
            tree.set_width(self.left_layer, width);
        }
    }

    fn set_values(&mut self, tree: &mut Tree, total_score: i64, accuracy: f64, combo: i32) {
        if self.last_score != Some(total_score) {
            self.last_score = Some(total_score);
            tree.set_text_fmt(self.score_text, format_args!("{}", Thousands(total_score)));
        }
        if self.last_accuracy != Some(accuracy) {
            self.last_accuracy = Some(accuracy);
            tree.set_text_fmt(self.accuracy_text, format_args!("{}", Accuracy(accuracy)));
        }
        if self.last_combo != Some(combo) {
            self.last_combo = Some(combo);
            tree.set_text_fmt(self.combo_text, format_args!("{combo}x"));
        }
    }

    // lazer: DrawableGameplayLeaderboardScore.onExpanded
    fn set_expanded(&mut self, tree: &mut Tree, expanded: bool) {
        if self.expanded == expanded {
            return;
        }
        self.expanded = expanded;
        if expanded {
            let width = self.last_root_width.map_or(0.0, compute_right_layer_width);
            tree.apply_op(self.right_layer, Op::ResizeWidthTo { width, duration: PANEL_TRANSITION_DURATION, easing: Easing::OutQuint });
            tree.apply_op(self.components, Op::FadeIn { duration: PANEL_TRANSITION_DURATION, easing: Easing::OutQuint });
        } else {
            tree.apply_op(self.right_layer, Op::ResizeWidthTo { width: AVATAR_SIZE / 2.0, duration: PANEL_TRANSITION_DURATION, easing: Easing::OutQuint });
            tree.apply_op(self.components, Op::FadeOut { duration: TEXT_TRANSITION_DURATION, easing: Easing::OutQuint });
        }
    }

    // lazer: DrawableGameplayLeaderboardScore.Update
    fn post_update(&mut self, tree: &mut Tree) -> bool {
        let root_w = tree.draw_size(self.root).x;
        let mut changed = false;
        if self.last_root_width != Some(root_w) {
            self.last_root_width = Some(root_w);
            if self.expanded {
                // `rightLayer.ClearTransforms(targetMember: nameof(Width)); rightLayer.Width = computeRightLayerWidth()`
                tree.clear_transforms(self.right_layer, Some(Member::Width));
                tree.set_width(self.right_layer, compute_right_layer_width(root_w));
            }
            changed = true;
        }
        let width = tree.node(self.right_layer).size.x;
        if self.last_layer_width != Some(width) {
            self.last_layer_width = Some(width);
            changed = true;
        }
        let show_accuracy_and_combo = width >= ACCURACY_COMBO_WIDTH_CUTOFF;
        let show_username_and_score = width >= USERNAME_SCORE_WIDTH_CUTOFF;
        for (node, show) in [(self.accuracy_text, show_accuracy_and_combo), (self.combo_text, show_accuracy_and_combo), (self.username, show_username_and_score), (self.score_text, show_username_and_score)] {
            let alpha = if show { 1.0 } else { 0.0 };
            if tree.node(node).alpha != alpha {
                tree.set_alpha(node, alpha);
                changed = true;
            }
        }
        changed
    }
}

/// `computeRightLayerWidth`: `Math.Max(0, DrawWidth - extended_left_panel_width - avatar_size / 2)`
fn compute_right_layer_width(draw_width: f32) -> f32 {
    (draw_width - EXTENDED_LEFT_PANEL_WIDTH - AVATAR_SIZE / 2.0).max(0.0)
}

/// The text of the username: the oracle's replay user is "Autoplay".
fn setup_username(setup: &HudSetup) -> &str {
    &setup.username
}

/// One `GridContainer { RelativeSizeAxes = X, AutoSizeAxes = Y, columns = [Dimension(), AutoSize], rows = [AutoSize] }` holding a
/// left text (relative X, anchored bottom-left) and a right text, in `parent`. Returns the grid and the two texts.
fn grid_row(tree: &mut Tree, parent: NodeId, bottom_anchored: bool, left: (&'static str, FontUsage), right: (&'static str, FontUsage)) -> (NodeId, NodeId, NodeId) {
    let grid = tree.add(parent, Kind::Grid);
    tree.set_grid_dimensions(grid, &[Dimension::AUTO_SIZE], &[Dimension::DISTRIBUTED, Dimension::AUTO_SIZE]);
    let l = tree.add_grid_cell(grid, 0, 0, Kind::Text);
    init_osu_sprite_text(tree, l);
    tree.set_type_name(l, left.0);
    tree.set_truncate(l, left.0 == "TruncatingSpriteText");
    tree.set_font(l, left.1);
    tree.set_anchor(l, Anchor::BOTTOM_LEFT);
    tree.set_origin(l, Anchor::BOTTOM_LEFT);
    tree.set_relative_size_axes(l, Axes::X);
    let r = tree.add_grid_cell(grid, 0, 1, Kind::Text);
    init_osu_sprite_text(tree, r);
    tree.set_type_name(r, right.0);
    tree.set_font(r, right.1);
    tree.set_anchor(r, Anchor::BOTTOM_LEFT);
    tree.set_origin(r, Anchor::BOTTOM_LEFT);
    tree.set_relative_size_axes(grid, Axes::X);
    tree.set_auto_size_axes(grid, Axes::Y);
    if bottom_anchored {
        tree.set_anchor(grid, Anchor::BOTTOM_LEFT);
        tree.set_origin(grid, Anchor::BOTTOM_LEFT);
    }
    (grid, l, r)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn frame(tree: &mut Tree, board: &mut GameplayLeaderboard, at: f64) {
        tree.set_clock_time(ClockId(0), at);
        tree.update();
        if board.post_update(tree) {
            tree.update();
        }
    }

    #[test]
    fn saved_score_and_rejudged_replay_trade_positions() {
        let mut tree = Tree::new();
        let root = tree.root();
        tree.set_size(root, v2(1366.0, 768.0));
        let setup = HudSetup { replay_loaded: true, ..HudSetup::default() };
        let textures = HudTextures::default();
        let mut board = GameplayLeaderboard::add(&mut tree, root, &setup, &textures);
        board.set_local_scores(&mut tree, &setup, &textures, vec![(500, 0.9, 25)].into());
        board.update(&mut tree, 0, 1.0, 0);
        for (total, position) in [(10, "#2"), (500, "#2"), (501, "#1"), (0, "#2")] {
            tree.set_clock_time(ClockId(0), tree.clock_time(ClockId(0)) + 1000.0);
            board.update(&mut tree, total, 1.0, 12);
            assert_eq!(tree.node(board.score.position).text.as_ref().unwrap().text, position);
            assert_eq!(board.saved[0].last_score, Some(500));
        }
    }

    #[test]
    fn local_positions_count_ties_and_refresh_once_a_second() {
        let mut tree = Tree::new();
        let root = tree.root();
        tree.set_size(root, v2(1366.0, 768.0));
        let setup = HudSetup::default();
        let textures = HudTextures::default();
        for saved in [vec![], vec![600, 500, 500], (1..=80).rev().map(|s| s * 100).collect()] {
            let mut board = GameplayLeaderboard::add(&mut tree, root, &setup, &textures);
            tree.set_clock_time(ClockId(0), 0.0);
            let rows = saved.iter().map(|&s| (s, 0.9, 25)).collect::<Vec<_>>();
            board.set_local_scores(&mut tree, &setup, &textures, rows.into());
            board.update(&mut tree, 0, 1.0, 0);
            assert_eq!(board.motion.above, saved.len());
            assert!(board.window <= 10);
            for (ms, score, ranked_score) in [(999.0, 500, 0), (1000.0, 500, 500), (1800.0, 501, 500), (2000.0, 501, 501), (3000.0, 9000, 9000)] {
                tree.set_clock_time(ClockId(0), ms);
                board.update(&mut tree, score, 1.0, 12);
                tree.update();
                let above = saved.iter().filter(|&&s| s >= ranked_score).count();
                assert_eq!(board.motion.above, above);
                assert_eq!(tree.node(board.score.position).text.as_ref().unwrap().text, format!("#{}", above + 1));
                for row in &board.saved {
                    let (index, shown) = row.shown.unwrap();
                    assert_eq!(row.last_score, Some(saved[index]));
                    assert_eq!(shown, index + usize::from(index >= above));
                }
            }
        }
    }

    fn long_board(tree: &mut Tree, count: i64) -> GameplayLeaderboard {
        let root = tree.root();
        tree.set_size(root, v2(1366.0, 768.0));
        let (setup, textures) = (HudSetup::default(), HudTextures::default());
        let mut board = GameplayLeaderboard::add(tree, root, &setup, &textures);
        board.set_local_scores(tree, &setup, &textures, (1..=count).rev().map(|s| (s * 100, 0.9, 25)).collect::<Vec<_>>().into());
        board
    }

    fn at(tree: &mut Tree, board: &mut GameplayLeaderboard, ms: f64, total: i64) {
        tree.set_clock_time(ClockId(0), ms);
        board.update(tree, total, 1.0, 0);
    }

    /// The rows' tops in the board by score, for the rows that show in it.
    fn visible_rows(tree: &Tree, board: &GameplayLeaderboard) -> Vec<(i64, f32)> {
        let mut rows: Vec<_> = board.saved.iter().map(|r| (r.last_score.unwrap(), tree.node(r.root).position.y)).filter(|&(_, y)| y > -PANEL_HEIGHT && y < BOARD_HEIGHT).collect();
        rows.sort_by_key(|&(score, _)| -score);
        rows
    }

    /// Frames every `step` ms after `from` up to `to`.
    fn run(tree: &mut Tree, board: &mut GameplayLeaderboard, from: f64, to: f64, step: f64, total: i64) {
        let mut ms = from + step;
        while ms <= to {
            at(tree, board, ms, total);
            ms += step;
        }
    }

    /// The rows and the height are those of osu-ui's port of `FillFlowContainer`, with all its rows and set up as the board's.
    #[test]
    fn rows_and_height_follow_the_frameworks_flow_container() {
        let mut tree = Tree::new();
        let mut board = long_board(&mut tree, 20);
        let mut reference = Tree::new();
        let root = reference.root();
        let flow = reference.add(root, Kind::FillFlow);
        reference.set_direction(flow, FillDirection::Vertical);
        reference.set_spacing(flow, v2(2.5, 2.5));
        reference.set_auto_size_axes(flow, Axes::Y);
        reference.set_layout_duration(flow, LAYOUT_DURATION as f32);
        reference.set_layout_easing(flow, Easing::OutQuint);
        reference.set_alpha(flow, 0.0);
        let rows: Vec<_> = (0..21)
            .map(|i| {
                let row = reference.add(flow, Kind::Container);
                reference.set_size(row, v2(10.0, PANEL_HEIGHT));
                reference.set_layout_position(row, i as f32);
                row
            })
            .collect();
        reference.apply_op(flow, Op::FadeTo { alpha: 1.0, duration: 100.0, easing: Easing::OutQuint });
        let (mut ms, mut above, mut eased, mut dipped) = (0.0, 20, false, false);
        for i in 0..700 {
            // uneven frames, as a real play's
            ms += if i == 0 { 0.0 } else { [4.0, 7.0, 1.0, 16.0][i % 4] };
            let total = if ms < 1500.0 { 0 } else { 550 };
            at(&mut tree, &mut board, ms, total);
            if board.motion.above != above {
                above = board.motion.above;
                for (i, &row) in rows.iter().enumerate() {
                    reference.set_layout_position(row, order((i < 20).then_some(i), above) as f32);
                }
            }
            reference.set_clock_time(ClockId(0), ms);
            reference.update();
            for (i, &row) in rows.iter().enumerate() {
                let (y, want) = (board.motion.y((i < 20).then_some(i)), reference.node(row).position.y);
                assert!((y - want).abs() < 1e-3, "row {i} at {ms}: {y}, the flow has {want}");
            }
            let want = reference.node(flow).size.y;
            assert!((board.height.current - want).abs() < 1e-3, "height at {ms}: {}, the flow has {want}", board.height.current);
            eased |= board.motion.bottom(20) - want > 50.0;
            dipped |= ms > 2000.0 && want < 20.0 * ROW_STEP + PANEL_HEIGHT - 1.0;
        }
        assert_eq!(above, 15);
        assert!(eased && dipped, "the height lags the rows while they unfold, and dips while the last ones trade places");
        assert_eq!(board.height.current, 20.0 * ROW_STEP + PANEL_HEIGHT);
    }

    /// lazer: `DrawableGameplayLeaderboard.Update` runs before its children's transforms and the scroll container's `UpdateAfterChildren`.
    #[test]
    fn fades_and_the_scroll_target_read_the_layout_of_the_frame_before() {
        let mut tree = Tree::new();
        let mut board = long_board(&mut tree, 80);
        at(&mut tree, &mut board, 0.0, 0);
        run(&mut tree, &mut board, 0.0, 2990.0, 10.0, 0);
        let rest = 77.0 * ROW_STEP + PANEL_HEIGHT / 2.0 - BOARD_HEIGHT / 2.0;
        let (mut moved, mut faded) = (0, 0);
        for frame in 0..60 {
            let (seen, height, scroll) = (board.motion, board.height.current, board.scroll.current);
            at(&mut tree, &mut board, 3000.0 + f64::from(frame) * 10.0, 350);
            let extent = f64::from(height - BOARD_HEIGHT);
            let target = (f64::from(seen.y(None)) + 19.0 - 150.0).min(extent);
            // the scroll container clamps the target again only when the height's change leaves the scroll out of bounds
            let extent_now = f64::from(board.height.current - BOARD_HEIGHT);
            let clamped = if scroll > extent_now { target.min(extent_now) } else { target };
            assert_eq!(board.scroll.target, clamped, "frame {frame}");
            moved += usize::from(seen.y(None) != board.motion.y(None));
            for row in &board.saved {
                let index = row.shown.unwrap().0;
                let want = edge_fade(seen.y(Some(index)), scroll, false, target > extent - 1e-3);
                assert_eq!(tree.node(row.root).colour, want, "row {index} in frame {frame}");
                faded += usize::from(want != edge_fade(board.motion.y(Some(index)), board.scroll.current, false, target > extent - 1e-3));
            }
        }
        assert!(moved > 20 && faded > 20, "{moved} moves, {faded} fades that differ from this frame's layout");
        // framework: ScrollContainer.cs ScrollContainer.scrollTo: the row's middle would need 9.5 more than the list's end allows
        run(&mut tree, &mut board, 3590.0, 3990.0, 10.0, 350);
        let end = 80.0 * ROW_STEP + PANEL_HEIGHT - BOARD_HEIGHT;
        assert!(rest > end);
        assert_eq!(board.scroll.target, f64::from(end));
    }

    #[test]
    fn a_long_new_board_unfolds_with_all_its_rows() {
        for saved in [30usize, 80] {
            let mut tree = Tree::new();
            let mut board = long_board(&mut tree, saved as i64);
            at(&mut tree, &mut board, 0.0, 0);
            assert_eq!(board.saved.len(), saved.min(UNFOLD_ROWS));
            for ms in 1..=600 {
                let ms = f64::from(ms);
                at(&mut tree, &mut board, ms, 0);
                // more than 32 rows fit in the board of a longer list for its first 30 ms
                if saved > UNFOLD_ROWS && ms < 31.0 {
                    continue;
                }
                let scroll = board.scroll.current as f32;
                let expected: Vec<_> = (0..saved).map(|i| ((saved - i) as i64 * 100, board.motion.y(Some(i)) - scroll)).filter(|&(_, y)| y > -PANEL_HEIGHT && y < BOARD_HEIGHT).collect();
                assert_eq!(visible_rows(&tree, &board), expected, "{saved} rows at {ms}");
                if board.motion.progress < 1.0 {
                    assert!(board.saved.windows(2).all(|w| w[0].last_score > w[1].last_score), "a lower row is drawn over the one above it");
                }
            }
            assert_eq!(board.saved.len(), 10, "only the rows near the board stay");
            let rows = board.rows.unwrap();
            assert_eq!(tree.node(*tree.node(rows).children.last().unwrap()).alpha, 0.0);
        }
    }

    /// framework: `ScrollContainer.updatePosition` with `DistanceDecayJump` 0.01, `FlowContainer`'s 450 ms OutQuint.
    #[test]
    fn a_long_board_scrolls_and_its_rows_slide_to_the_new_rank() {
        let mut tree = Tree::new();
        let mut board = long_board(&mut tree, 80);
        at(&mut tree, &mut board, 0.0, 0);
        assert_eq!((board.scroll.current, tree.node(board.flow).position.y), (0.0, 0.0), "a new board starts at its top");
        run(&mut tree, &mut board, 0.0, 800.0, 10.0, 0);
        let extent = f64::from(80.0 * ROW_STEP + PANEL_HEIGHT - BOARD_HEIGHT);
        assert!(board.scroll.current > extent * 0.9 && board.scroll.current < extent, "{} of {extent}", board.scroll.current);
        run(&mut tree, &mut board, 800.0, 2990.0, 10.0, 0);
        assert_eq!(board.scroll.current, extent);
        assert_eq!(tree.node(board.flow).position.y, BOARD_HEIGHT - PANEL_HEIGHT, "the player's row rests at the bottom");

        // three rows overtaken at the sort of 3000 ms
        at(&mut tree, &mut board, 3000.0, 350);
        assert_eq!(tree.node(board.flow).position.y, BOARD_HEIGHT - PANEL_HEIGHT, "the move starts from where the row was");
        let before = visible_rows(&tree, &board);
        at(&mut tree, &mut board, 3045.0, 350);
        // 1 + (0.1 - 1)^5 of the way
        let progress = 1.0 - 0.9f32.powi(5);
        let y = tree.node(board.flow).position.y + board.scroll.current as f32;
        assert!((y - (80.0 - 3.0 * progress) * ROW_STEP).abs() < 1e-2, "{y}");
        for (score, y) in visible_rows(&tree, &board) {
            let Some(&(_, old)) = before.iter().find(|r| r.0 == score) else { continue };
            assert!((y - old).abs() <= ROW_STEP, "row {score} jumped from {old} to {y}");
        }
        run(&mut tree, &mut board, 3045.0, 3985.0, 10.0, 350);
        assert_eq!(tree.node(board.flow).position.y, 77.0 * ROW_STEP - board.scroll.current as f32);
    }

    #[test]
    fn a_scrolling_board_always_has_its_visible_rows() {
        let mut tree = Tree::new();
        let mut board = long_board(&mut tree, 80);
        at(&mut tree, &mut board, 0.0, 0);
        run(&mut tree, &mut board, 0.0, 1990.0, 10.0, 0);
        at(&mut tree, &mut board, 2000.0, 8050);
        for frame in 0..200 {
            at(&mut tree, &mut board, 2000.0 + f64::from(frame) * 4.0, 8050);
            let expected: Vec<_> = (0..80).map(|i| ((80 - i as i64) * 100, board.motion.y(Some(i)) - board.scroll.current as f32)).filter(|&(_, y)| y > -PANEL_HEIGHT && y < BOARD_HEIGHT).collect();
            assert_eq!(visible_rows(&tree, &board), expected, "frame {frame}");
        }
    }

    /// framework: `ScheduledDelegate.SetNextExecution`: the repeats stay on the 1000 ms grid of the first sort, late frames or not.
    #[test]
    fn the_sort_keeps_its_phase_after_a_stall() {
        let mut tree = Tree::new();
        let mut board = long_board(&mut tree, 80);
        for (ms, total, above) in [(200.0, 0, 80), (1199.0, 150, 80), (1207.0, 150, 79), (2199.0, 250, 79), (4700.0, 350, 77), (5199.0, 450, 77), (5201.0, 450, 76)] {
            at(&mut tree, &mut board, ms, total);
            assert_eq!(board.motion.above, above, "at {ms}");
        }
    }

    #[test]
    fn a_board_rebuilt_with_a_score_starts_at_rest() {
        let mut tree = Tree::new();
        let mut board = long_board(&mut tree, 80);
        at(&mut tree, &mut board, 9000.0, 4050);
        assert_eq!(board.motion.above, 40);
        assert_eq!(tree.node(board.flow).position.y, (BOARD_HEIGHT - PANEL_HEIGHT) / 2.0);
    }

    #[test]
    fn rows_fade_only_towards_an_edge_with_more_rows() {
        let alphas = |c: ColourInfo| (c.tl.0.a, c.bl.0.a);
        assert_eq!(alphas(edge_fade(0.0, 0.0, true, false)), (1.0, 1.0));
        assert_eq!(alphas(edge_fade(100.0, 0.0, true, false)), (1.0, 1.0));
        // the last whole panel above a bottom edge fades out over its height, and the one half past the edge goes on at the same slope
        assert_eq!(alphas(edge_fade(262.0, 0.0, true, false)), (1.0, 0.0));
        assert_eq!(alphas(edge_fade(281.0, 0.0, true, false)), (0.5, -0.5));
        assert_eq!(alphas(edge_fade(100.0, 100.0, false, true)), (0.0, 1.0));
        assert_eq!(alphas(edge_fade(362.0, 100.0, false, true)), (1.0, 1.0));
    }

    fn score_alpha(tree: &Tree, board: &GameplayLeaderboard) -> f32 {
        tree.node(board.score.score_text).alpha
    }

    /// lazer: DrawableGameplayLeaderboard.updateState: the panel is expanded (the score shows) unless a play is running, and Control
    /// (HoldForHUD) expands it again; the panel animates between the states over 500 ms.
    #[test]
    fn the_score_shows_when_not_playing_or_holding_control_and_hides_in_active_play() {
        let mut tree = Tree::new();
        let root = tree.root();
        tree.set_size(root, v2(1366.0, 768.0));
        let mut board = GameplayLeaderboard::add(&mut tree, root, &HudSetup::default(), &HudTextures::default());
        // two frames to lay the panel out
        frame(&mut tree, &mut board, 0.0);
        let mut t = 16.0;
        frame(&mut tree, &mut board, t);
        assert_eq!(score_alpha(&tree, &board), 0.0, "an active play starts collapsed: avatar and position only");

        for (playing, holding, shows) in [(false, false, true), (true, false, false), (true, true, true), (true, false, false)] {
            board.set_play_state(&mut tree, playing, holding);
            // mid-transition the panel is neither
            t += 100.0;
            frame(&mut tree, &mut board, t);
            t += 700.0;
            frame(&mut tree, &mut board, t);
            assert_eq!(score_alpha(&tree, &board) == 1.0, shows, "playing {playing}, holding {holding}");
            let width = tree.node(board.score.right_layer).size.x;
            if shows {
                assert!(width >= USERNAME_SCORE_WIDTH_CUTOFF, "right layer {width}");
            } else {
                assert_eq!(width, AVATAR_SIZE / 2.0);
            }
        }
    }

    /// lazer: `GameplayLeaderboardScore` in the solo provider is built with
    /// `ComboDisplayMode.Highest`, so its `Combo` binds to `ScoreProcessor.HighestCombo`:
    /// the value the HUD hands the leaderboard is the highest combo, shown as-is.
    #[test]
    fn the_tracked_score_shows_the_combo_it_is_handed() {
        let mut tree = Tree::new();
        let root = tree.root();
        tree.set_size(root, v2(1366.0, 768.0));
        let mut board = GameplayLeaderboard::add(&mut tree, root, &HudSetup::default(), &HudTextures::default());
        board.update(&mut tree, 123_456, 1.0, 123);
        tree.update();
        let shown = tree.node(board.score.combo_text).text.as_ref().map(|t| t.text.as_str());
        assert_eq!(shown, Some("123x"));
    }

    #[test]
    fn the_right_layer_grows_over_500_ms() {
        let mut tree = Tree::new();
        let root = tree.root();
        tree.set_size(root, v2(1366.0, 768.0));
        let mut board = GameplayLeaderboard::add(&mut tree, root, &HudSetup::default(), &HudTextures::default());
        frame(&mut tree, &mut board, 0.0);
        frame(&mut tree, &mut board, 16.0);
        board.set_play_state(&mut tree, false, false);
        frame(&mut tree, &mut board, 116.0);
        let early = tree.node(board.score.right_layer).size.x;
        frame(&mut tree, &mut board, 716.0);
        let done = tree.node(board.score.right_layer).size.x;
        assert!(early > AVATAR_SIZE / 2.0 && early < done, "{early} < {done}");
    }
}
