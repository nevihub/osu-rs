//! The menu cursor as the topmost layer. lazer: `MenuCursorContainer` is a child of `GlobalCursorDisplay`, over the whole game: its
//! overlays, tooltips and the toolbar are all under it.
//!
//! Each lazer screen keeps the cursor sprite in its own tree (the press animation, the drag rotation and the tooltip's placement need it
//! there) but does not draw it: it hands the quad the sprite would draw ([`submit`]) and [`hub::paint`](crate::hub::paint) draws it last,
//! after the toolbar, the settings, the volume and the update overlays, the options panel and the stats overlay ([`paint`]).

use osu_render::{Scene, UiQuad};
use osu_ui::{Anchor, Kind, NodeId, Texture, Tree, Vec2};
use std::cell::{Cell, RefCell};
use winit::event::MouseButton;

/// The cursor sits above every overlay. Track button edges once at the window,
/// even when a different screen receives the release.
#[derive(Default)]
pub(crate) struct Taps {
    held: Vec<MouseButton>,
    path: std::cell::OnceCell<Option<std::path::PathBuf>>,
}

impl Taps {
    pub fn clear(&mut self) {
        self.held.clear();
    }

    // lazer: MenuCursorContainer.cs OnMouseDown / OnMouseUp
    fn edge(&mut self, button: MouseButton, down: bool, visible: bool) -> Option<f64> {
        match (down, self.held.iter().position(|b| *b == button)) {
            (true, None) => {
                self.held.push(button);
                visible.then_some(1.0)
            }
            (false, Some(i)) => {
                self.held.swap_remove(i);
                (visible && self.held.is_empty()).then_some(0.8)
            }
            _ => None,
        }
    }

    pub fn button(&mut self, button: MouseButton, down: bool, visible: bool, engine: Option<&osu_audio::AudioEngine>) {
        let Some(base) = self.edge(button, down, visible) else { return };
        let Some(engine) = engine else { return };
        let fraction = crate::hub::with(|h| h.seen_pointer()[0] / h.window_size[0].max(1.0));
        let tap = osu_lazer::cursor::tap_sample(fraction, base);
        // The audio engine caches UI samples by path. A device switch can replace the engine and its IDs.
        let path = self.path.get_or_init(|| crate::skin::asset_dir().map(|dir| dir.join("Samples.UI.cursor-tap.wav")));
        if let Some(path) = path && let Ok(id) = engine.load_ui_sample(path) {
            engine.play_sample_pitched(id, tap.volume as f32, tap.balance as f32, tap.frequency as f32);
        }
    }
}

/// Window coordinates stay valid across screen scaling changes. Recompute the
/// cursor's local position at draw time even when the mouse has not moved.
pub(crate) struct Sprite {
    content: NodeId,
    node: NodeId,
    drag: osu_lazer::cursor::DragRotation,
    pub pointer: Option<Vec2>,
}

// lazer: osu.Game/Graphics/Cursor/MenuCursorContainer.cs Cursor.load, OnMouseDown, OnMouseUp and IsPresent
impl Sprite {
    pub fn new(tree: &mut Tree, content: NodeId, texture: Option<Texture>) -> Self {
        let node = tree.add(content, Kind::Sprite);
        tree.set_type_name(node, "MenuCursor");
        tree.set_origin(node, Anchor::TOP_LEFT);
        tree.set_texture(node, texture);
        tree.set_alpha(node, 0.0);
        osu_lazer::cursor::hide_menu_cursor_sprite(tree, node);
        Self { content, node, drag: Default::default(), pointer: None }
    }

    pub fn loaded(&self, tree: &Tree) -> bool {
        tree.node(self.node).sprite.as_deref().is_some_and(|sprite| sprite.texture.is_some())
    }

    pub fn moved(&mut self, tree: &mut Tree, pos: Vec2) {
        self.pointer = Some(pos);
        let local = osu_lazer::screen_fx::child_position_at(tree, self.content, pos);
        self.drag.mouse_move(tree, self.node, local);
    }

    pub fn button(&mut self, tree: &mut Tree, down: bool) {
        if !down {
            self.drag.mouse_up(tree, self.node);
        } else if let Some(pos) = self.pointer {
            let local = osu_lazer::screen_fx::child_position_at(tree, self.content, pos);
            self.drag.mouse_down(crate::settings::cursor_rotation(), local);
        }
    }

    pub fn release(&mut self, tree: &mut Tree) {
        self.drag = Default::default();
        tree.clear_transforms(self.node, None);
        tree.set_rotation(self.node, 0.0);
    }

    pub fn place(&mut self, tree: &mut Tree, now: f64, visible: bool) {
        self.place_animated(tree, now, if visible { 1.0 } else { 0.0 }, 1.0);
    }

    pub(crate) fn place_animated(&mut self, tree: &mut Tree, now: f64, alpha: f32, scale_factor: f32) {
        if let Some(pos) = self.pointer {
            let local = osu_lazer::screen_fx::child_position_at(tree, self.content, pos);
            tree.set_position(self.node, local);
        }
        self.drag.tick(now);
        let scale = crate::settings::menu_cursor_size() * 0.15 * self.drag.press_scale();
        tree.set_scale(self.node, Vec2::splat(scale * scale_factor));
        let show = self.pointer.is_some() && crate::screenshot::cursor_visible();
        tree.set_alpha(self.node, if show { alpha } else { 0.0 });
    }

    pub fn quad(&self, tree: &Tree) -> Option<UiQuad> {
        osu_lazer::cursor::menu_cursor_quad(tree, self.node)
    }
}

thread_local! {
    static PENDING: RefCell<[Option<UiQuad>; 2]> = const { RefCell::new([None, None]) };
    /// While an overlay (lazer's settings, the beatmap listing) takes the pointer, the screen under it stops getting moves and its
    /// cursor would stay put: (where the screen last saw the pointer, where it is now). Cleared on the screen's next move.
    static HELD: Cell<Option<([f32; 2], [f32; 2])>> = const { Cell::new(None) };
}

/// An overlay took a pointer move the screen did not see: `screen_last` is where the screen last saw the pointer, `now` where it is.
/// lazer: `MenuCursorContainer` is global, so the cursor follows the mouse over every overlay.
pub fn overlay_moved(screen_last: [f32; 2], now: [f32; 2]) {
    HELD.with(|h| {
        let from = h.get().map_or(screen_last, |(f, _)| f);
        h.set(Some((from, now)));
    });
}

/// How far the pointer went while an overlay held it (zero when none does).
fn held_offset() -> [f32; 2] {
    HELD.with(|h| h.get()).map_or([0.0, 0.0], |(from, now)| [now[0] - from[0], now[1] - from[1]])
}

/// The screen got a pointer move again: its own cursor is where the pointer is.
pub fn screen_moved() {
    HELD.with(|h| h.set(None));
}

/// The quad of this frame's menu cursor in the screen's pixels (`None`: no cursor is shown). A screen calls it each time it draws.
pub fn submit(quad: Option<UiQuad>) {
    submit_layers(quad, None);
}

/// Stable skins can provide an independent centre. Move both over overlays as one cursor.
pub(crate) fn submit_layers(quad: Option<UiQuad>, middle: Option<UiQuad>) {
    PENDING.with(|p| *p.borrow_mut() = [quad, middle]);
}

/// Draws the submitted cursor into `scene` (the topmost scene of the frame) and forgets it. `offset` is where the screens' pixels start in
/// `scene`'s (the frame rectangle's corner when the overlays are drawn over the whole window). Returns whether it drew one.
pub fn paint(scene: &mut Scene, offset: [f32; 2]) -> bool {
    let layers = PENDING.with(|p| p.take());
    if layers[0].is_none() { return false; }
    let held = held_offset();
    let offset = [offset[0] + held[0], offset[1] + held[1]];
    scene.set_window_space(true);
    for mut q in layers.into_iter().flatten() {
        for c in [&mut q.quad.tl, &mut q.quad.tr, &mut q.quad.bl, &mut q.quad.br] {
            c[0] += offset[0];
            c[1] += offset[1];
        }
        scene.ui_quad(&q);
    }
    scene.set_window_space(false);
    true
}

#[cfg(test)]
mod tests {
    include!(concat!(env!("CARGO_MANIFEST_DIR"), "/../../tools/test-support/skip.rs"));
    use super::*;
    use osu_render::{Corners, RenderConfig, Renderer, UiTexture};

    #[test]
    fn tap_each_menu_press_and_only_the_last_release() {
        use MouseButton::{Left, Right};
        let mut taps = Taps::default();
        assert_eq!(taps.edge(Left, true, true), Some(1.0));
        assert_eq!(taps.edge(Right, true, true), Some(1.0));
        assert_eq!(taps.edge(Left, false, true), None);
        assert_eq!(taps.edge(Right, false, true), Some(0.8));
        assert_eq!(taps.edge(Left, true, false), None, "gameplay");
        assert_eq!(taps.edge(Left, false, false), None);
        assert_eq!(taps.edge(Left, true, true), Some(1.0));
        assert_eq!(taps.edge(Left, false, false), None, "click-to-resume target");
        taps.edge(Right, true, true);
        taps.clear();
        assert_eq!(taps.edge(Right, false, true), None, "release after focus loss");
        assert_eq!(taps.edge(Left, true, true), Some(1.0));
        assert_eq!(taps.edge(Left, false, true), Some(0.8));
    }

    fn square(x: f32, y: f32, s: f32, colour: [f32; 4]) -> UiQuad {
        UiQuad::new(UiTexture::White, Corners { tl: [x, y], tr: [x + s, y], bl: [x, y + s], br: [x + s, y + s] }, Corners::splat(colour))
    }

    /// The cursor is drawn over what the frame already holds (the toolbar's tooltip, a settings panel, the stats overlay), whatever order
    /// the screen submitted it in. Needs a GPU adapter.
    #[test]
    fn the_cursor_is_drawn_after_the_tooltip_it_overlaps() {
        let Ok(mut r) = pollster::block_on(Renderer::new_offscreen(64, 64, RenderConfig { background: [0.0, 0.0, 0.0, 1.0], ..Default::default() })) else {
            skipped!("no usable GPU adapter");
            return;
        };
        let mut scene = Scene::new();
        // the screen hands its cursor in first (it draws first), a tooltip (red) over it follows, the window paints the cursor last (green)
        scene.set_window_space(true);
        submit(Some(square(20.0, 20.0, 24.0, [0.0, 1.0, 0.0, 1.0])));
        scene.ui_quad(&square(8.0, 8.0, 40.0, [1.0, 0.0, 0.0, 1.0]));
        scene.set_window_space(false);
        assert!(paint(&mut scene, [0.0, 0.0]));
        r.render(&scene).unwrap();
        let img = r.read_pixels().unwrap();
        let (tooltip, cursor) = (img.get_pixel(12, 12).0, img.get_pixel(30, 30).0);
        assert!(tooltip[0] > 200 && tooltip[1] < 40, "the tooltip shows where the cursor is not: {tooltip:?}");
        assert!(cursor[1] > 200 && cursor[0] < 40, "the cursor is over the tooltip: {cursor:?}");
        assert!(!paint(&mut scene, [0.0, 0.0]), "a cursor is drawn once");
    }

    /// While an overlay holds the pointer the cursor moves by how far the pointer went since the screen last saw it, and stays there
    /// until the screen sees a move of its own.
    #[test]
    fn the_cursor_follows_the_pointer_over_an_overlay() {
        overlay_moved([100.0, 100.0], [110.0, 90.0]);
        overlay_moved([999.0, 999.0], [130.0, 95.0]);
        assert_eq!(held_offset(), [30.0, -5.0], "moved by the pointer's way since the overlay took it");
        screen_moved();
        assert_eq!(held_offset(), [0.0, 0.0], "the screen's own place once it sees moves again");
    }

    /// `hub::paint` and `paint_host` end with the cursor, after the toolbar, the settings, the volume and the stats overlay (the order is
    /// code, so it is read from the source).
    #[test]
    fn the_hub_paints_the_cursor_last() {
        let src = include_str!("hub.rs");
        for f in ["pub fn paint(", "pub fn paint_host("] {
            let body = &src[src.find(f).expect("the function")..];
            let body = &body[..body.find("\n}").expect("its end")];
            let cursor = body.find("paint_cursor(").expect("the cursor is painted");
            for overlay in ["lazer_listing::paint(", "lazer_profile::paint(", "lazer_settings::paint(", "lazer_toolbar::paint(", "lazer_volume::paint(", "updater::paint(", "h.options.paint(", "h.overlay.paint("] {
                let at = body.find(overlay).unwrap_or_else(|| panic!("{f} paints {overlay}"));
                assert!(cursor > at, "{f}: the cursor is drawn after {overlay}");
            }
        }
    }
}
