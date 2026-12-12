//! `DrawableGameplayLeaderboard` and its `DrawableGameplayLeaderboardScore`: the in-play leaderboard of the skin's ruleset components.
//!
//! lazer: osu.Game/Screens/Play/HUD/DrawableGameplayLeaderboard.cs, osu.Game/Screens/Play/HUD/DrawableGameplayLeaderboardScore.cs
//!
//! Offline there is one row: the player's own (tracked) score, fed by the same values as the score and accuracy counters
//! (`GameplayLeaderboardScore.TotalScore`, `Accuracy`) and, for its combo, the highest combo
//! (`ScoreProcessor.HighestCombo`: the solo provider's `ComboDisplayMode.Highest`), without the rolling the counters add.
//!
//! Shortcuts: only the tracked score exists (no online or replay-cohort rows, so no `ScorePosition`, no sorting and no quit state;
//! the position text is "-" as lazer shows for a score without a position), the panel is in its final state at once (lazer's
//! `FinishTransforms(true)` in `LoadComplete`; a later change of the position would run the 500 ms elastic transitions, not modelled; a
//! change of `Expanded` is: `set_play_state`), `Flow.LayoutDuration = 450` (a slide when rows move, there is one row) is left out, the scroll offset is not
//! modelled (the one row fits `Height = 300`, so lazers scrollbar stays faded out at full height: `OsuScrollbar` below),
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

const PANEL_HEIGHT: f32 = 38.0;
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

/// `DrawableGameplayLeaderboard`
pub struct GameplayLeaderboard {
    pub root: NodeId,
    pub flow: NodeId,
    score: LeaderboardScore,
    /// the scroll container's `OsuScrollbar` (lazers `Scrollbar`, second child of the scroll container)
    scrollbar: NodeId,
    visible: bool,
}

/// `DrawableGameplayLeaderboardScore`
struct LeaderboardScore {
    root: NodeId,
    right_layer: NodeId,
    username: NodeId,
    accuracy_text: NodeId,
    score_text: NodeId,
    combo_text: NodeId,
    /// `scoreComponents`: the username, score, accuracy and combo; it fades with the panel's expansion
    components: NodeId,
    expanded: bool,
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
        let score = LeaderboardScore::add(tree, flow, setup, textures, shear_width);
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
        tree.set_height(root, 300.0);
        let mut leaderboard = GameplayLeaderboard { root, flow, score, scrollbar, visible: false };
        leaderboard.set_visibility(tree, true, true, false);
        leaderboard
    }

    pub fn set_visibility(&mut self, tree: &mut Tree, configured: bool, show_leaderboard: bool, always_shown: bool) {
        // lazer: DrawableGameplayLeaderboard.cs DrawableGameplayLeaderboard.updateState
        let visible = show_leaderboard && (configured || always_shown);
        if self.visible != visible {
            self.visible = visible;
            tree.apply_op(self.flow, Op::FadeTo { alpha: if visible { 1.0 } else { 0.0 }, duration: 100.0, easing: Easing::OutQuint });
        }
    }

    /// lazer: DrawableGameplayLeaderboard.updateState: `expanded.Value = !CollapseDuringGameplay.Value || userPlayingState.Value != Playing ||
    /// holdingForHUD.Value` (`CollapseDuringGameplay` is on by default). `playing` is `LocalUserPlayingState.Playing`: a play that is not a replay,
    /// not paused, not failed and not in a break. `holding_for_hud` is `HoldForHUD`'s key (Control) held.
    pub fn set_play_state(&mut self, tree: &mut Tree, playing: bool, holding_for_hud: bool) {
        self.score.set_expanded(tree, !playing || holding_for_hud);
    }

    /// The tracked score's values (`GameplayLeaderboardScore.TotalScore`, `Accuracy`, `Combo` — the
    /// highest combo, see the file head), before `Tree::update`.
    pub fn update(&mut self, tree: &mut Tree, total_score: i64, accuracy: f64, combo: i32) {
        self.score.set_values(tree, total_score, accuracy, combo);
    }

    /// After `Tree::update`: `DrawableGameplayLeaderboardScore.Update` (the right layer's width follows the drawn width).
    /// Returns whether any property changed.
    pub fn post_update(&mut self, tree: &mut Tree) -> bool {
        self.score.post_update(tree)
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
    fn add(tree: &mut Tree, parent: NodeId, setup: &HudSetup, textures: &HudTextures, shear_width: f32) -> LeaderboardScore {
        // the local user's score is `Tracked`; the panel states of `updatePanelState` for it
        let tracked = true;
        let base = panel_colour(tracked);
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
            right_layer,
            username: username.1,
            accuracy_text: username.2,
            score_text: score_grid.1,
            combo_text: score_grid.2,
            components,
            expanded,
            last_score: None,
            last_accuracy: None,
            last_combo: None,
            last_root_width: None,
            last_layer_width: None,
        };
        me.set_values(tree, 0, 1.0, 0);
        me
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
