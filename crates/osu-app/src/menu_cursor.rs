//! The menu cursor as the topmost layer. lazer: `MenuCursorContainer` is a child of `GlobalCursorDisplay`, over the whole game: its
//! overlays, tooltips and the toolbar are all under it.
//!
//! Each lazer screen keeps the cursor sprite in its own tree (the press animation, the drag rotation and the tooltip's placement need it
//! there) but does not draw it: it hands the quad the sprite would draw ([`submit`]) and [`hub::paint`](crate::hub::paint) draws it last,
//! after the toolbar, the settings, the volume and the update overlays, the options panel and the stats overlay ([`paint`]).

use osu_render::{Scene, UiQuad};
use std::cell::RefCell;

thread_local! {
    static PENDING: RefCell<Option<UiQuad>> = const { RefCell::new(None) };
}

/// The quad of this frame's menu cursor in the screen's pixels (`None`: no cursor is shown). A screen calls it each time it draws.
pub fn submit(quad: Option<UiQuad>) {
    PENDING.with(|p| *p.borrow_mut() = quad);
}

/// Draws the submitted cursor into `scene` (the topmost scene of the frame) and forgets it. `offset` is where the screens' pixels start in
/// `scene`'s (the frame rectangle's corner when the overlays are drawn over the whole window). Returns whether it drew one.
pub fn paint(scene: &mut Scene, offset: [f32; 2]) -> bool {
    let Some(mut q) = PENDING.with(|p| p.borrow_mut().take()) else { return false };
    for c in [&mut q.quad.tl, &mut q.quad.tr, &mut q.quad.bl, &mut q.quad.br] {
        c[0] += offset[0];
        c[1] += offset[1];
    }
    scene.set_window_space(true);
    scene.ui_quad(&q);
    scene.set_window_space(false);
    true
}

#[cfg(test)]
mod tests {
    include!(concat!(env!("CARGO_MANIFEST_DIR"), "/../../tools/test-support/skip.rs"));
    use super::*;
    use osu_render::{Corners, RenderConfig, Renderer, UiTexture};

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

    /// `hub::paint` and `paint_host` end with the cursor, after the toolbar, the settings, the volume and the stats overlay (the order is
    /// code, so it is read from the source).
    #[test]
    fn the_hub_paints_the_cursor_last() {
        let src = include_str!("hub.rs");
        for f in ["pub fn paint(", "pub fn paint_host("] {
            let body = &src[src.find(f).expect("the function")..];
            let body = &body[..body.find("\n}").expect("its end")];
            let cursor = body.find("paint_cursor(").expect("the cursor is painted");
            for overlay in ["lazer_listing::paint(", "lazer_settings::paint(", "lazer_toolbar::paint(", "lazer_volume::paint(", "updater::paint(", "h.options.paint(", "h.overlay.paint("] {
                let at = body.find(overlay).unwrap_or_else(|| panic!("{f} paints {overlay}"));
                assert!(cursor > at, "{f}: the cursor is drawn after {overlay}");
            }
        }
    }
}
