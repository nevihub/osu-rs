//! The buttons of the results screen's bottom bar: replay, retry, collection and favourite.
//!
//! lazer: osu.Game/Graphics/UserInterface/OsuAnimatedButton.cs OsuAnimatedButton, GrayButton.cs GrayButton, DownloadButton.cs DownloadButton,
//! LoadingLayer.cs LoadingLayer, osu.Game/Screens/Ranking/ReplayDownloadButton.cs, RetryButton.cs, CollectionButton.cs, FavouriteButton.cs
//!
//! `ReplayDownloadButton` is disabled unless the host says the selected score has a local replay ([`super::screen::ResultsScreen::set_replay_available`]:
//! lazer's `DownloadState.LocallyAvailable`): then it reads "watch replay", its background turns green, the icon moves 8 px left and the
//! check mark grows (`DownloadButton.updateState`); a click is `game.PresentScore(score, Gameplay)`, which here is `ResultsEvent::WatchReplay`.
//! Without a replay it reads "replay unavailable". `HasOnlineReplay` (the "download replay" state) does not exist offline. Exporting the
//! replay is a hotkey of lazer's (`GlobalAction.ExportReplay`), not the button's click; it is not ported.
//!
//! shortcut: the
//! collection button's popover and the favourite button's request are online or database features that this client does not have; both
//! are drawn and play their sounds but do nothing (the favourite button is disabled as it is without a logged in user). Retry works.
//! Upgrade when the app can watch a replay (`ResultsEvent::WatchReplay`) or manage collections.

use super::events::ResultsEvent;
use super::textures::ResultsTextures;
use super::util::*;
use super::Env;
use crate::hover::{add_hover_sounds, HoverSampleSet};
use osu_ui::*;
use std::cell::{Cell, RefCell};
use std::rc::Rc;

/// `OsuAnimatedButton` with its hover and click flash.
pub struct AnimatedButton {
    pub root: NodeId,
    /// the animated button's content container (`Content`)
    pub content: NodeId,
    pub hover: NodeId,
    /// false once the hover layer left the tree (a subclass that sets `Children` replaces `OsuAnimatedButton`'s own content)
    hover_alive: Rc<Cell<bool>>,
    pub enabled: Rc<Cell<bool>>,
    clicks: Rc<RefCell<Vec<()>>>,
    /// frames since `LoadComplete` (`None` before it): the bottom panel is hidden until its fade starts, so the buttons load a frame in
    loaded_frames: Cell<Option<u32>>,
    late: Cell<Late>,
    /// the replay button's check mark
    check: Cell<Option<NodeId>>,
    /// the `LoadingLayer` whose `LoadingSpinnerBeatSyncer` is added when the button loads (the layer's `LoadComplete`)
    syncer: Cell<Option<NodeId>>,
    /// the replay button's background box and icon (`DownloadButton.Background`, `Icon`)
    replay_parts: Cell<Option<(NodeId, NodeId)>>,
    /// `ReplayDownloadButton.State == LocallyAvailable` as the host last said
    replay_local: Cell<bool>,
    /// the local-replay look is what the tweens last went to
    replay_shown: Cell<bool>,
}

/// What a button does a few frames after it loaded (the oracle's request callbacks: the favourite lookup fails offline, the replay
/// tracker reports its state).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Late {
    Nothing,
    /// `Enabled.Value = false` and the dimming that follows
    Disable,
    /// the replay button's `State` change: the check mark scales away
    HideCheck,
}

/// Frames after `LoadComplete` at which the late changes happen (LEAD: read from the oracle's dump, the dim of the favourite button
/// starts 12 ms after the start of the run, the bottom panel loads at 4 ms).
const LATE_FRAMES: u32 = 2;

impl AnimatedButton {
    /// `new OsuAnimatedButton()` of the class `type_name`, added to `parent`.
    pub fn new(tree: &mut Tree, env: &mut Env, parent: NodeId, type_name: &'static str) -> AnimatedButton {
        let root = class(tree, parent, type_name);
        let enabled = Rc::new(Cell::new(true));
        add_hover_sounds(tree, env.input, root, HoverSampleSet::Button, true, env.hover.clone(), enabled.clone());
        // OsuClickableContainer.Content
        let outer = container(tree, root);
        rel_both(tree, outer);
        let content = container(tree, outer);
        centre(tree, content);
        rel_both(tree, content);
        tree.set_corner_radius(content, 10.0);
        tree.set_corner_exponent(content, 2.5);
        tree.set_masking(content, true);
        tree.set_edge_effect(content, EdgeEffect { kind: EdgeEffectType::Shadow, radius: 5.0, colour: Color4::new(0.0, 0.0, 0.0, 0.04), ..EdgeEffect::default() });
        let hover = fill_box(tree, content);
        tree.set_colour(hover, col(Color4::new(1.0, 1.0, 1.0, 0.1)));
        tree.set_blending(hover, BlendingParameters::ADDITIVE);
        tree.set_alpha(hover, 0.0);

        let clicks: Rc<RefCell<Vec<()>>> = Rc::default();
        let hover_alive = Rc::new(Cell::new(true));
        {
            let alive = hover_alive.clone();
            let sink = clicks.clone();
            let en = enabled.clone();
            tree.set_input(root, InputProps { handle_positional_input: true, ..InputProps::DEFAULT });
            env.input.set_handler(
                root,
                Box::new(move |tree, _ctx, e| match e.kind {
                    // OnHover: hover.FadeIn(500, OutQuint)
                    EventKind::Hover => {
                        if alive.get() {
                            tree.apply_op(hover, Op::FadeIn { duration: 500.0, easing: Easing::OutQuint });
                        }
                        false
                    }
                    EventKind::HoverLost => {
                        if alive.get() {
                            tree.apply_op(hover, Op::FadeOut { duration: 500.0, easing: Easing::OutQuint });
                        }
                        false
                    }
                    // OnMouseDown: Content.ScaleTo(0.75, 2000, OutQuint)
                    EventKind::MouseDown { .. } => {
                        tree.apply_op(content, Op::ScaleTo { scale: v2(0.75, 0.75), duration: 2000.0, easing: Easing::OutQuint });
                        true
                    }
                    EventKind::MouseUp { .. } => {
                        tree.apply_op(content, Op::ScaleTo { scale: v2(1.0, 1.0), duration: 1000.0, easing: Easing::OutElastic });
                        false
                    }
                    EventKind::Click { .. } => {
                        // OnClick: hover.FlashColour(FlashColour, 800, OutQuint)
                        if alive.get() {
                            tree.apply_op(hover, Op::FlashColour { colour: col(Color4::new(1.0, 1.0, 1.0, 0.3)), duration: 800.0, easing: Easing::OutQuint });
                        }
                        if en.get() {
                            sink.borrow_mut().push(());
                        }
                        true
                    }
                    _ => false,
                }),
            );
        }
        AnimatedButton { root, content, hover, hover_alive, enabled, clicks, loaded_frames: Cell::new(None), late: Cell::new(Late::Nothing), check: Cell::new(None), syncer: Cell::new(None), replay_parts: Cell::new(None), replay_local: Cell::new(false), replay_shown: Cell::new(false) }
    }

    /// `Children = ...` on the button: the content's own children (the hover layer) are cleared before the subclass's are added.
    fn replace_children(&self, tree: &mut Tree) {
        if self.hover_alive.replace(false) {
            tree.remove(self.hover);
        }
    }

    /// `OsuAnimatedButton.LoadComplete`: `Enabled.BindValueChanged(... content.FadeColour(DimColour, 200, OutQuint), true)`, `FinishTransforms(true)`.
    fn load_complete(&self, tree: &mut Tree) {
        self.dim(tree);
        super::widgets::finish_tree(tree, self.root);
    }

    fn dim(&self, tree: &mut Tree) {
        let dim = if self.enabled.get() { Color4::WHITE } else { gray_byte(0x99) };
        tree.apply_op(self.content, Op::FadeColour { colour: col(dim), duration: 200.0, easing: Easing::OutQuint });
    }

    /// Once per frame: `LoadComplete` when the button first loads, then the late changes.
    pub fn update(&self, tree: &mut Tree) {
        match self.loaded_frames.get() {
            None => {
                if tree.node(self.root).loaded() {
                    if let Some(layer) = self.syncer.get() {
                        class(tree, layer, "LoadingSpinnerBeatSyncer");
                    }
                    self.load_complete(tree);
                    self.loaded_frames.set(Some(0));
                    // the favourite lookup fails in the frame the button loads (LEAD: the dim of the oracle's dump started 2 frames
                    // before the replay tracker's state change)
                    if self.late.get() == Late::Disable {
                        self.enabled.set(false);
                        self.dim(tree);
                    }
                }
            }
            Some(n) => {
                self.loaded_frames.set(Some(n + 1));
                if n + 1 == LATE_FRAMES {
                    match self.late.get() {
                        Late::Nothing => {}
                        Late::Disable => {}
                        Late::HideCheck => {
                            if self.replay_local.get() {
                                self.show_replay(tree, true);
                            } else if let Some(c) = self.check.get() {
                                tree.apply_op(c, Op::ScaleTo { scale: v2(0.0, 0.0), duration: 500.0, easing: Easing::InOutExpo });
                            }
                        }
                    }
                }
            }
        }
    }

    /// `Enabled.Value` set after the button loaded: the dimming follows (`OsuAnimatedButton`'s `Enabled.BindValueChanged`).
    pub fn set_enabled(&self, tree: &mut Tree, enabled: bool) {
        self.enabled.set(enabled);
        if self.loaded_frames.get().is_some() {
            self.dim(tree);
        }
    }

    /// `ReplayDownloadButton.updateState` and the `DownloadState` change behind it: the replay of the selected score is (not) a local one.
    pub fn set_replay_local(&self, tree: &mut Tree, local: bool) {
        self.set_enabled(tree, local);
        self.replay_local.set(local);
        // `ReplayAvailability.Local` / `NotAvailable`
        tree.set_tooltip_text(self.root, if local { "watch replay" } else { "replay unavailable" });
        // before the tracker's first state change the late step above does it
        if self.loaded_frames.get().is_some_and(|n| n >= LATE_FRAMES) {
            self.show_replay(tree, local);
        }
    }

    /// `DownloadButton.updateState`: `LocallyAvailable` (Green, icon at -8, check mark at 13) or `NotDownloaded` (Gray4, icon at 0, no check mark).
    fn show_replay(&self, tree: &mut Tree, local: bool) {
        let (Some((bg, icon)), Some(check)) = (self.replay_parts.get(), self.check.get()) else { return };
        if self.replay_shown.replace(local) == local {
            return;
        }
        let (colour, x, size) = if local { (hex("#88b300"), -8.0, 13.0) } else { (gray_byte(0x44), 0.0, 0.0) };
        tree.apply_op(bg, Op::FadeColour { colour: col(colour), duration: 500.0, easing: Easing::InOutExpo });
        tree.apply_op(icon, Op::MoveToX { x, duration: 500.0, easing: Easing::InOutExpo });
        tree.apply_op(check, Op::ScaleTo { scale: v2(size, size), duration: 500.0, easing: Easing::InOutExpo });
    }

    /// lazer: `ReplayDownloadButton.OnPressed` (`GlobalAction.SaveReplay`) -> `button.TriggerClick()`: a click of
    /// the button without the pointer (its flash and, when enabled, its action: here the recorded click the
    /// screen reads, which watches the replay when the replay is a local one).
    pub fn trigger_click(&self, tree: &mut Tree) {
        if !self.enabled.get() {
            return;
        }
        if self.hover_alive.get() {
            tree.apply_op(self.hover, Op::FlashColour { colour: col(Color4::new(1.0, 1.0, 1.0, 0.3)), duration: 800.0, easing: Easing::OutQuint });
        }
        self.clicks.borrow_mut().push(());
    }

    pub fn take_clicks(&self) -> usize {
        let mut c = self.clicks.borrow_mut();
        let n = c.len();
        c.clear();
        n
    }
}

/// `GrayButton`: a background box and a 13 x 13 icon in the animated button's content.
fn gray_button(tree: &mut Tree, env: &mut Env, parent: NodeId, type_name: &'static str, icon: Option<Texture>, size: Vec2, colour: Color4) -> (AnimatedButton, NodeId, NodeId) {
    let b = AnimatedButton::new(tree, env, parent, type_name);
    if size == v2(1.0, 1.0) {
        // `RelativeSizeAxes = Axes.Both`: made relative before it has a size (the setter would convert an absolute one)
        rel_both(tree, b.root);
    }
    tree.set_size(b.root, size);
    // Background { Colour = colours.Gray4, Depth = float.MaxValue }
    let bg = tree.add_with_depth(b.content, Kind::Box, f32::MAX);
    rel_both(tree, bg);
    tree.set_size(bg, v2(1.0, 1.0));
    tree.set_colour(bg, col(colour));
    let ic = osu_ui::icons::add_sprite_icon(tree, b.content, icon);
    centre(tree, ic);
    tree.set_size(ic, v2(13.0, 13.0));
    (b, bg, ic)
}

/// `new ReplayDownloadButton(score) { Width = 300 }`
pub fn replay_download_button(tree: &mut Tree, env: &mut Env, parent: NodeId, width: f32) -> AnimatedButton {
    let root = class(tree, parent, "ReplayDownloadButton");
    tree.set_size(root, v2(width, 30.0));
    let shake = class(tree, root, "ShakeContainer");
    rel_both(tree, shake);
    let (b, bg, ic) = gray_button(tree, env, shake, "DownloadButton", env.textures.download.clone(), v2(1.0, 1.0), gray_byte(0x44));
    b.replay_parts.set(Some((bg, ic)));
    // the check mark: `Size = Vector2.Zero`, `X = 8`
    // shortcut: `Size = Vector2.Zero` leaves the glyph's fitted size (0.9 x 0.7, read from the oracle's dump); it is scaled to 13 when the replay is local
    let check = osu_ui::icons::add_sprite_icon(tree, b.content, env.textures.check.clone());
    centre(tree, check);
    tree.set_size(check, v2(0.9, 0.7));
    tree.set_x(check, 8.0);
    class(tree, root, "ScoreDownloadTracker");
    // replayAvailability is `NotAvailable`: `button.Enabled.Value = false`, and the tracker's state hides the check mark
    b.enabled.set(false);
    tree.set_tooltip_text(b.root, "replay unavailable");
    b.check.set(Some(check));
    b.late.set(Late::HideCheck);
    b
}

/// `new RetryButton { Width = 300 }`
pub struct RetryButton {
    pub button: AnimatedButton,
}

impl RetryButton {
    /// `replay_player`: the button follows a `ReplayPlayer`.
    pub fn new(tree: &mut Tree, env: &mut Env, parent: NodeId, width: f32, replay_player: bool) -> RetryButton {
        let b = AnimatedButton::new(tree, env, parent, "RetryButton");
        tree.set_size(b.root, v2(width, 30.0));
        // `Children = new Drawable[] { background, icon }` replaces the hover layer
        b.replace_children(tree);
        let bg = tree.add_with_depth(b.content, Kind::Box, f32::MAX);
        rel_both(tree, bg);
        tree.set_size(bg, v2(1.0, 1.0));
        // colours.Green (lazer: OsuColour.Green = 88b300; GreenLight is b3d944)
        tree.set_colour(bg, col(hex("#88b300")));
        let ic = osu_ui::icons::add_sprite_icon(tree, b.content, env.textures.redo.clone());
        centre(tree, ic);
        tree.set_size(ic, v2(13.0, 13.0));
        // lazer: RetryButton.cs RetryButton.load: `TooltipText = player is ReplayPlayer ? "replay" : "retry"`
        tree.set_tooltip_text(b.root, if replay_player { "replay" } else { "retry" });
        RetryButton { button: b }
    }

    pub fn update(&self, tree: &mut Tree, env: &mut Env) {
        self.button.update(tree);
        if self.button.take_clicks() > 0 {
            env.out.push(ResultsEvent::Retry);
        }
    }
}

/// `new CollectionButton(beatmapInfo)`
pub fn collection_button(tree: &mut Tree, env: &mut Env, parent: NodeId) -> AnimatedButton {
    let (b, _bg, _ic) = gray_button(tree, env, parent, "CollectionButton", env.textures.book.clone(), v2(75.0, 30.0), gray_byte(0x44));
    b
}

/// `new FavouriteButton(beatmapSet)`
pub fn favourite_button(tree: &mut Tree, env: &mut Env, parent: NodeId) -> AnimatedButton {
    let (b, _bg, _ic) = gray_button(tree, env, parent, "FavouriteButton", env.textures.heart_regular.clone(), v2(75.0, 30.0), gray_byte(0x44));
    // Add(loading = new LoadingLayer(true, false))
    let layer = loading_layer(tree, b.content);
    b.syncer.set(Some(layer));
    // the beatmap set request fails offline: `Enabled.Value = false`
    b.late.set(Late::Disable);
    b
}

/// `new LoadingSpinner(withBox, ...)` hidden, as in `LoadingLayer`.
fn loading_layer(tree: &mut Tree, parent: NodeId) -> NodeId {
    let l = class(tree, parent, "LoadingLayer");
    centre(tree, l);
    rel_both(tree, l);
    tree.set_alpha(l, 0.0);
    let bg = fill_box(tree, l);
    tree.set_colour(bg, col(Color4::BLACK));
    tree.set_alpha(bg, 0.5);
    // its `LoadingSpinnerBeatSyncer` comes with the button's load (see `AnimatedButton::syncer`)
    spinner_parts(tree, l, false);
    // `MainContents.RelativeSizeAxes = Axes.None`: its size stays (1, 1); `Update` would set it but a hidden layer is not updated
    let main = tree.node(l).children[1];
    tree.set_relative_size_axes(main, Axes::NONE);
    tree.set_size(main, v2(1.0, 1.0));
    l
}

/// The inside of a `LoadingSpinner`: the spinning icon and the triangles, and the beat syncer.
pub fn spinner_parts(tree: &mut Tree, s: NodeId, beat_syncer: bool) {
    let spin = class(tree, s, "Container");
    rel_both(tree, spin);
    centre(tree, spin);
    tree.set_scale(spin, v2(0.6, 0.6));
    let icon = class(tree, spin, "SpriteIcon");
    rel_both(tree, icon);
    tree.set_anchor(icon, Anchor::CENTRE);
    let tri_c = class(tree, s, "Container");
    rel_both(tree, tri_c);
    tree.set_width(tri_c, 0.8);
    tree.set_height(tri_c, 0.8);
    centre(tree, tri_c);
    tree.set_masking(tri_c, true);
    tree.set_corner_radius(tri_c, 20.0);
    let tri = class(tree, tri_c, "TrianglesV2");
    rel_both(tree, tri);
    centre(tree, tri);
    tree.set_alpha(tri, 0.4);
    tree.set_colour(tri, ColourInfo::gradient_vertical(SrgbColour(Color4::new(1.0, 1.0, 1.0, 0.0)), SrgbColour(Color4::new(1.0, 1.0, 1.0, 1.0))));
    // the oracle's `LoadingLayer` has a beat syncer in its spinner, a bare `LoadingSpinner` of the statistics panel has none
    if beat_syncer {
        class(tree, s, "LoadingSpinnerBeatSyncer");
    }
}

/// `new LoadingSpinner()` in its hidden state, `size` x `size`.
pub fn loading_spinner(tree: &mut Tree, parent: NodeId, size: f32) -> NodeId {
    let s = class(tree, parent, "LoadingSpinner");
    tree.set_size(s, v2(size, size));
    centre(tree, s);
    tree.set_alpha(s, 0.0);
    spinner_parts(tree, s, false);
    s
}

#[allow(dead_code)]
fn unused(_: &ResultsTextures) {}
