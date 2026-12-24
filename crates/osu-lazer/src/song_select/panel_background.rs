//! `PanelSetBackground`: the picture behind a set (or standalone) panel's text, over the `Background3`→`Background4` gradient and
//! under the black gradient that keeps the text readable. The picture is loaded only once the panel has been updating long enough
//! (nearer the carousel's centre loads sooner, so loads run centre-out), faded in over 400 ms when it lands on screen at once
//! otherwise, and replaced (expired) when the panel is prepared for another set's picture.
//!
//! lazer: osu.Game/Screens/Select/PanelSetBackground.cs PanelSetBackground (`Beatmap`, `Update`/`loadContentIfRequired`,
//! `PanelBeatmapBackground`), PanelBeatmapSet.cs `PrepareForUse` (the background is the working beatmap of the difficulty with the
//! lowest `OnlineID`, assigned 50 ms after preparation), PanelBeatmapStandalone.cs `PrepareForUse` (that difficulty's working
//! beatmap, 50 ms) and `FreeAfterUse` (the beatmap is nulled). Decoded pictures come from the caller: one thread off the frame
//! thread, capped in size and count (see `osu-app`'s panel picture loader); the node here is only shown a finished texture, as
//! lazers `LoadComponentAsync` callback shows it the loaded sprite.

use super::data::{DifficultyInfo, SetInfo};
use super::panel::CORNER_RADIUS;
use super::ui::*;
use osu_ui::*;

/// lazer: `PanelBeatmapSet.PrepareForUse` / `PanelBeatmapStandalone.PrepareForUse`: `Scheduler.AddDelayed(..., 50)`
pub const ASSIGN_DELAY_MS: f64 = 50.0;
/// lazer: `PanelSetBackground.loadContentIfRequired`: `sprite.FadeInFromZero(spriteOnScreen ? 400 : 0, Easing.OutQuint)`
pub const FADE_IN_MS: f64 = 400.0;

/// Which set's picture a panel shows, and the file inside it: the stand-in for lazers background file hash guard
/// (`getBackgroundFileHash`): the same key keeps the loaded picture, another key expires it.
#[derive(Clone, PartialEq, Eq, Hash, Debug)]
pub struct BgKey {
    /// the set's index in the caller's list (the library's set order, as the carousel's model indexes it)
    pub set: u32,
    /// the background file's name inside the set (`BeatmapMetadata.BackgroundFile`)
    pub file: String,
}

/// The file a set panel shows behind its text: the background of the difficulty with the lowest `OnlineID`
/// (`PanelBeatmapSet.PrepareForUse`: `Beatmaps.MinBy(b => b.OnlineID)`), else the first difficulty that has one
/// (the app's wedge picture makes the same fallback).
pub fn set_background_file(set: &SetInfo) -> Option<String> {
    let lowest = set.difficulties.iter().min_by_key(|d| d.rare().online_id);
    lowest.and_then(|d| non_empty(&d.background_file)).or_else(|| set.difficulties.iter().find_map(|d| non_empty(&d.background_file)))
}

/// The file a standalone panel shows: its difficulty's background, else the first difficulty of the set that has one.
pub fn difficulty_background_file(set: &SetInfo, difficulty: &DifficultyInfo) -> Option<String> {
    non_empty(&difficulty.background_file).or_else(|| set.difficulties.iter().find_map(|d| non_empty(&d.background_file)))
}

fn non_empty(s: &str) -> Option<String> {
    (!s.is_empty()).then(|| s.to_string())
}

/// lazer: `PanelSetBackground.loadContentIfRequired`: how long a panel must have been updating before its load starts,
/// `|carouselCentreY - panelCentreY| / carouselHeight * 100` ms (0 at the centre, 50 ms at the top/bottom edge).
/// A carousel with no height yet loads at once.
pub fn load_delay_ms(carousel_centre_y: f32, carousel_height: f32, panel_centre_y: f32) -> f64 {
    if carousel_height <= 0.0 {
        return 0.0;
    }
    ((carousel_centre_y - panel_centre_y).abs() / carousel_height * 100.0) as f64
}

/// `PanelSetBackground`'s constructor and `load`: the container, its gradient box and the sheared black-gradient flow, and the
/// (not yet loaded) picture slot. The `PanelBeatmapBackground` sprite joins only when a picture arrives, exactly as lazer adds
/// it in the load callback, so a set with no picture keeps the plain gradient tree.
pub(super) fn build_background(tree: &mut Tree, parent: NodeId, provider: &super::theme::OverlayColourProvider) -> PanelBackground {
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
    PanelBackground { container: bg, sprite: None, key: None, pending: None, requested: false, time_since_unpool: 0.0 }
}

/// The state of one panel's `PanelSetBackground`.
pub struct PanelBackground {
    container: NodeId,
    /// the `PanelBeatmapBackground` sprite, once a picture has landed
    sprite: Option<NodeId>,
    /// the key the `Beatmap` setter last took (the picture shown or being loaded)
    key: Option<BgKey>,
    /// a key scheduled by `PrepareForUse`'s delayed assignment, with the time it lands
    pending: Option<(BgKey, f64)>,
    /// a load for `key` has been handed out (lazers non-null `loadCancellation`)
    requested: bool,
    /// ms spent updating since the current key was assigned (`timeSinceUnpool`)
    time_since_unpool: f64,
}

impl PanelBackground {
    pub fn container(&self) -> NodeId {
        self.container
    }

    /// The `PanelBeatmapBackground` sprite, when a picture has landed.
    pub fn sprite(&self) -> Option<NodeId> {
        self.sprite
    }

    /// The key whose picture is shown or being loaded.
    pub fn key(&self) -> Option<&BgKey> {
        self.key.as_ref()
    }

    pub fn has_picture(&self) -> bool {
        self.sprite.is_some()
    }

    /// This panel has asked for `key`'s picture and has not got it yet (`loadContentIfRequired` handed the load out):
    /// a finished texture reaches only the panels that asked, each at its own centre-out trigger — two standalone
    /// panels of one set share a file but load it separately (lazer's `LoadComponentAsync` runs per panel).
    pub fn awaiting_picture(&self, key: &BgKey) -> bool {
        self.key.as_ref() == Some(key) && self.requested && self.sprite.is_none()
    }

    /// `PrepareForUse`'s scheduled assignment (`setBackground.Beatmap = ...` after 50 ms): a new key lands at `now + 50`;
    /// `None` is `FreeAfterUse`'s `Beatmap = null`, applied at once. Re-assigning the key already held is the hash guard: nothing changes.
    pub fn assign(&mut self, tree: &mut Tree, key: Option<BgKey>, now: f64) {
        match key {
            Some(k) => {
                if self.key.as_ref() == Some(&k) && self.pending.is_none() {
                    // the hash guard, unless this panel was pooled with no picture: its earlier load's result was
                    // cached by the caller undelivered, so it must ask again (lazer: `PanelBeatmapSet.FreeAfterUse`
                    // nulls `Beatmap`, cancelling the load; the next assignment starts a fresh one)
                    if self.sprite.is_none() {
                        self.requested = false;
                        self.time_since_unpool = 0.0;
                    }
                    return;
                }
                if self.pending.as_ref().is_some_and(|(p, _)| *p == k) {
                    return;
                }
                self.pending = Some((k, now + ASSIGN_DELAY_MS));
            }
            None => {
                self.pending = None;
                self.apply_key(tree, None);
            }
        }
    }

    /// `PanelBeatmapSet.FreeAfterUse` (`PanelBeatmapSet.cs`): cancels the scheduled retrieval and nulls the beatmap —
    /// keeping a landed picture is our shortcut (the same pixels are reloaded in lazer, faded in again).
    pub fn return_to_pool(&mut self) {
        self.pending = None;
        if self.sprite.is_none() {
            self.requested = false;
            self.time_since_unpool = 0.0;
        }
    }

    /// `PanelBeatmapStandalone.FreeAfterUse` also nulls the beatmap (the sprite expires with it).
    pub fn free_after_use(&mut self, tree: &mut Tree) {
        self.pending = None;
        self.apply_key(tree, None);
    }

    /// Drops the landed sprite during gameplay (freeing its GPU texture lease) while keeping `key` so the panel
    /// re-requests its strip lazily when song select returns.
    pub fn release_picture(&mut self, tree: &mut Tree) {
        self.expire_sprite(tree);
        self.requested = false;
        self.time_since_unpool = 0.0;
    }

    /// The `Beatmap` setter's body: a different background file cancels the load, expires the sprite and restarts the
    /// unpool clock; the same file leaves everything as it is.
    fn apply_key(&mut self, tree: &mut Tree, key: Option<BgKey>) {
        if self.key == key {
            return;
        }
        self.key = key;
        self.requested = false;
        self.expire_sprite(tree);
        self.time_since_unpool = 0.0;
    }

    fn expire_sprite(&mut self, tree: &mut Tree) {
        if let Some(s) = self.sprite.take() {
            tree.remove(s);
        }
    }

    /// `PanelSetBackground.Update` → `loadContentIfRequired`: returns the key to load when the centre-out delay has elapsed.
    /// `dt` is the frame's elapsed ms; the centres are screen-space Y of the carousel and of this panel.
    pub fn update(&mut self, tree: &mut Tree, now: f64, dt: f64, carousel_centre_y: f32, carousel_height: f32, panel_centre_y: f32) -> Option<BgKey> {
        if self.pending.as_ref().is_some_and(|(_, at)| now >= *at) {
            let (k, _) = self.pending.take().unwrap();
            self.apply_key(tree, Some(k));
        }
        let key = self.key.as_ref()?;
        if self.requested {
            return None;
        }
        self.time_since_unpool += dt;
        if self.time_since_unpool <= load_delay_ms(carousel_centre_y, carousel_height, panel_centre_y) {
            return None;
        }
        self.requested = true;
        Some(key.clone())
    }

    /// The load callback (`LoadComponentAsync`'s `s => { AddInternal(sprite = s); sprite.FadeInFromZero(...) }`): the
    /// `PanelBeatmapBackground` sprite (`FillMode.Fill`, centred) joins the container over the gradient box and under the black
    /// gradient flow (lazers sprite depth 0), and fades in from zero over 400 ms `OutQuint` — at once when it landed off screen.
    pub fn set_picture(&mut self, tree: &mut Tree, texture: Texture, on_screen: bool) {
        self.expire_sprite(tree);
        let s = tree.add_with_depth(self.container, Kind::Sprite, 0.0);
        tree.set_type_name(s, "PanelBeatmapBackground");
        tree.set_relative_size_axes(s, Axes::BOTH);
        tree.set_anchor(s, Anchor::CENTRE);
        tree.set_origin(s, Anchor::CENTRE);
        tree.set_fill_mode(s, FillMode::Fill);
        tree.set_texture(s, Some(texture));
        tree.apply_op(s, Op::FadeInFromZero { duration: if on_screen { FADE_IN_MS } else { 0.0 }, easing: Easing::OutQuint });
        self.sprite = Some(s);
        self.requested = true;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn load_delay_is_centre_out() {
        // centre: no wait; edge: 50 ms; twice the carousel away: 100 ms; no height: no wait
        assert_eq!(load_delay_ms(400.0, 800.0, 400.0), 0.0);
        assert_eq!(load_delay_ms(400.0, 800.0, 0.0), 50.0);
        assert_eq!(load_delay_ms(400.0, 800.0, 800.0), 50.0);
        assert_eq!(load_delay_ms(400.0, 800.0, 1200.0), 100.0);
        assert_eq!(load_delay_ms(400.0, 0.0, 0.0), 0.0);
    }

    #[test]
    fn set_background_file_prefers_lowest_online_id() {
        use std::sync::Arc;
        let mut set = SetInfo::new(1, "t", "a", "c");
        let d1 = DifficultyInfo { rare: Some(Box::new(osu_core::Rare { online_id: 100, ..Default::default() })), background_file: "late.jpg".into(), ..DifficultyInfo::default() };
        let d2 = DifficultyInfo { rare: Some(Box::new(osu_core::Rare { online_id: 5, ..Default::default() })), background_file: "early.jpg".into(), ..DifficultyInfo::default() };
        set.difficulties = vec![d1, d2].into();
        assert_eq!(set_background_file(&set).as_deref(), Some("early.jpg"));
        // the lowest-id difficulty has no picture: the first that has one
        Arc::make_mut(&mut set.difficulties)[1].background_file = "".into();
        assert_eq!(set_background_file(&set).as_deref(), Some("late.jpg"));
        Arc::make_mut(&mut set.difficulties)[0].background_file = "".into();
        assert_eq!(set_background_file(&set), None);
        let none = SetInfo::new(2, "t", "a", "c");
        assert_eq!(set_background_file(&none), None);
        assert_eq!(difficulty_background_file(&none, &DifficultyInfo::default()), None);
    }

    fn bg_with(key: Option<BgKey>) -> (Tree, PanelBackground) {
        let mut tree = Tree::default();
        let root = tree.add(tree.root(), Kind::Container);
        let mut b = build_background(&mut tree, root, &super::super::theme::OverlayColourProvider::BLUE);
        if let Some(k) = key {
            b.assign(&mut tree, Some(k), 1000.0);
        }
        (tree, b)
    }

    const CENTRE: (f32, f32, f32) = (400.0, 800.0, 400.0);

    #[test]
    fn assignment_lands_after_50ms_then_loads() {
        let (mut tree, mut b) = bg_with(Some(BgKey { set: 3, file: "bg.jpg".into() }));
        // before 50 ms: nothing assigned, no load
        assert!(b.key().is_none());
        assert!(b.update(&mut tree, 1049.0, 16.0, CENTRE.0, CENTRE.1, CENTRE.2).is_none());
        // at 50 ms the key lands; the centre delay is 0, so the same update hands the load out
        let got = b.update(&mut tree, 1050.0, 16.0, CENTRE.0, CENTRE.1, CENTRE.2);
        assert_eq!(got, Some(BgKey { set: 3, file: "bg.jpg".into() }));
        // and only once: the load is in progress
        assert!(b.update(&mut tree, 1066.0, 16.0, CENTRE.0, CENTRE.1, CENTRE.2).is_none());
    }

    #[test]
    fn edge_panel_waits_its_delay() {
        let (mut tree, mut b) = bg_with(Some(BgKey { set: 3, file: "bg.jpg".into() }));
        // panel at the carousel's bottom edge: 50 ms of updating after the assignment
        assert!(b.update(&mut tree, 1050.0, 16.0, 400.0, 800.0, 800.0).is_none()); // 16 ms
        assert!(b.update(&mut tree, 1066.0, 16.0, 400.0, 800.0, 800.0).is_none()); // 32 ms
        assert!(b.update(&mut tree, 1082.0, 16.0, 400.0, 800.0, 800.0).is_none()); // 48 ms
        assert!(b.update(&mut tree, 1098.0, 16.0, 400.0, 800.0, 800.0).is_some()); // 64 ms > 50 ms
    }

    #[test]
    fn new_key_expires_the_sprite_and_restarts() {
        let (mut tree, mut b) = bg_with(Some(BgKey { set: 3, file: "bg.jpg".into() }));
        let _ = b.update(&mut tree, 1050.0, 16.0, CENTRE.0, CENTRE.1, CENTRE.2);
        let tex = Texture::from_rgba_large("bg.jpg", "test", vec![255, 0, 0, 255], 1, 1, 1.0).unwrap();
        b.set_picture(&mut tree, tex, true);
        let sprite = b.sprite().unwrap();
        assert!(tree.node(b.container()).children.contains(&sprite));
        // the same key keeps the picture (lazers file-hash guard)
        b.assign(&mut tree, Some(BgKey { set: 3, file: "bg.jpg".into() }), 2000.0);
        let _ = b.update(&mut tree, 3000.0, 16.0, CENTRE.0, CENTRE.1, CENTRE.2);
        assert_eq!(b.sprite(), Some(sprite));
        // another key: the sprite goes, the load is handed out again after the assignment
        b.assign(&mut tree, Some(BgKey { set: 4, file: "other.jpg".into() }), 4000.0);
        assert!(b.update(&mut tree, 4049.0, 16.0, CENTRE.0, CENTRE.1, CENTRE.2).is_none());
        assert_eq!(b.sprite(), Some(sprite)); // the old picture stays until the new assignment lands
        let got = b.update(&mut tree, 4050.0, 16.0, CENTRE.0, CENTRE.1, CENTRE.2);
        assert_eq!(got.map(|k| k.set), Some(4));
        assert!(b.sprite().is_none());
        assert!(!tree.node(b.container()).children.contains(&sprite));
    }

    #[test]
    fn a_picture_reaches_only_the_panel_that_asked() {
        // two panels of one set share a key (two standalone difficulties): the first asks at 56 ms, the second at 72 ms
        // (PROVEN by reference/golden/ui/panel-bg/standalone.json); the finished picture reaches the first only, and the
        // second fades in from its own request, not from the first panel's load
        let key = BgKey { set: 1, file: "panel-bg.png".into() };
        let (mut tree, mut a) = bg_with(Some(key.clone()));
        let root = tree.root();
        let mut b = build_background(&mut tree, root, &super::super::theme::OverlayColourProvider::BLUE);
        b.assign(&mut tree, Some(key.clone()), 1000.0);
        assert!(!a.awaiting_picture(&key) && !b.awaiting_picture(&key));
        assert_eq!(a.update(&mut tree, 1050.0, 16.0, CENTRE.0, CENTRE.1, CENTRE.2), Some(key.clone()));
        assert!(a.awaiting_picture(&key));
        assert!(!b.awaiting_picture(&key), "the second panel has not asked yet");
        let tex = Texture::from_rgba_large("panel-bg.png", "test", vec![255, 0, 0, 255], 1, 1, 1.0).unwrap();
        a.set_picture(&mut tree, tex, true);
        assert!(!a.awaiting_picture(&key), "the first panel has its picture");
        assert!(!b.awaiting_picture(&key) && !b.has_picture());
        assert_eq!(b.update(&mut tree, 1072.0, 16.0, CENTRE.0, CENTRE.1, CENTRE.2), Some(key.clone()));
        assert!(b.awaiting_picture(&key), "the second panel asks on its own trigger");
    }

    #[test]
    fn reused_panel_without_a_picture_asks_again() {
        // a set panel asked for its picture, was pooled before it landed (the finished texture is cached by the
        // caller, undelivered: no live panel awaited it), and is prepared for the same set again: it must ask again
        // (lazer: `PanelBeatmapSet.FreeAfterUse` nulls `Beatmap` — cancelling the load — and the next assignment
        // starts a fresh one; the cached texture then answers at once)
        let key = BgKey { set: 3, file: "bg.jpg".into() };
        let (mut tree, mut b) = bg_with(Some(key.clone()));
        assert_eq!(b.update(&mut tree, 1050.0, 16.0, CENTRE.0, CENTRE.1, CENTRE.2), Some(key.clone()));
        assert!(b.awaiting_picture(&key));
        b.assign(&mut tree, Some(key.clone()), 2000.0);
        assert_eq!(b.update(&mut tree, 2050.0, 16.0, CENTRE.0, CENTRE.1, CENTRE.2), Some(key.clone()), "the reused panel re-asks for its picture");
        // with a picture already showing, the same assignment is still the hash guard: nothing is re-asked
        let tex = Texture::from_rgba_large("bg.jpg", "test", vec![255, 0, 0, 255], 1, 1, 1.0).unwrap();
        b.set_picture(&mut tree, tex, true);
        b.assign(&mut tree, Some(key.clone()), 3000.0);
        assert!(b.update(&mut tree, 3050.0, 16.0, CENTRE.0, CENTRE.1, CENTRE.2).is_none(), "a panel with its picture does not re-ask");
    }

    #[test]
    fn picture_sprite_is_fill_and_fades_in() {
        let (mut tree, mut b) = bg_with(Some(BgKey { set: 3, file: "bg.jpg".into() }));
        let _ = b.update(&mut tree, 1050.0, 16.0, CENTRE.0, CENTRE.1, CENTRE.2);
        assert!(b.sprite().is_none());
        let tex = Texture::from_rgba_large("bg.jpg", "test", vec![0, 255, 0, 255], 1, 1, 1.0).unwrap();
        b.set_picture(&mut tree, tex, true);
        let s = b.sprite().unwrap();
        let n = tree.node(s);
        assert_eq!(n.kind, Kind::Sprite);
        assert_eq!(n.fill_mode, FillMode::Fill);
        assert_eq!(n.anchor, Anchor::CENTRE);
        assert_eq!(n.origin, Anchor::CENTRE);
        assert_eq!(n.relative_size_axes, Axes::BOTH);
        assert!(n.sprite.as_ref().is_some_and(|s| s.texture.is_some()));
        // depth 0: over the Depth=1 gradient box, under the Depth=-1 black flow
        assert_eq!(n.depth, 0.0);
        // freed again at the null assignment
        b.free_after_use(&mut tree);
        assert!(b.sprite().is_none());
        assert!(b.key().is_none());
    }
}
