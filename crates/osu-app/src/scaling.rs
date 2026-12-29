//! lazer's screen scaling (`OsuSetting.Scaling`) in the window: the rectangles `osu_lazer::screen_scaling` gives, the frame viewport
//! they set in osu-render (`osu_render::set_view_state`), the pointer mapped into the scaled area, and the preview box.
//!
//! The frame rectangle (`Everything`, `ExcludeOverlays`) is a viewport: every screen lays out for its size (`Renderer::size`) and draws as
//! in a window of that size, and the pointer is translated by the rectangle's corner (`remap`) before any screen sees it, so a click
//! lands where the picture is. The playfield rectangle (`Gameplay`) places only the playfield and the cursor (`Layout::for_rect`); the
//! judging maps the pointer through that same layout (`Renderer::screen_to_playfield`), so the cursor and the hits stay exact in it.
//!
//! `ExcludeOverlays` draws the overlays in `Scene::over` (the whole window, the pointer unmapped, see `hub::paint`); the outside of the frame is
//! `Scene::under` (the dimmed `menu-background-N`, `paint_backdrop`); in `Gameplay` the playfield's host container masks to the rectangle
//! with 10 px corners (`lazer_field`).
// The frame has lazer's rounded corners: osu-render draws it into a texture and masks it (`ViewState::corner_radius`).
// shortcut: the old stable-presentation screens read `hub::pointer()` in window pixels under `ExcludeOverlays`.
//!
//! lazer: osu.Game/Graphics/Containers/ScalingContainer.cs
use osu_lazer::screen_scaling as ss;
use osu_render::{Corners, PictureId, Scene, UiQuad, UiTexture, ViewState};
use std::sync::Mutex;
use winit::dpi::PhysicalPosition;
use winit::event::WindowEvent;

/// Sets this frame's rectangles from the settings and the animation: call once per frame before the screens lay out.
pub fn update(window: (u32, u32)) {
    let w = [window.0 as f32, window.1 as f32];
    let r = ss::frame_rects(w);
    let state = view_state_of(w, r.ui, r.play, r.mode, r.corner_radius);
    if state != osu_render::view_state() {
        osu_render::set_view_state(state);
    }
}

/// The renderer's view state for the frame's rectangle `view` with the container's animated `CornerRadius` `radius` (lazer units).
/// The sizable container's `CornerRadius` is in its parent's units: `Everything` is the root (screen pixels); `ExcludeOverlays` lies in the
/// root container's `DrawSizePreservingFillContainer` (PROVEN against the oracle's corner pixels: 10 x 0.9375 at 1280x720, osu-render's
/// `rounded_view` test).
fn view_state_of(w: [f32; 2], view: Option<[f32; 4]>, play: Option<[f32; 4]>, mode: ss::ScalingMode, radius: f32) -> ViewState {
    let units = if mode == ss::ScalingMode::ExcludeOverlays { crate::legacy::hud::hud_scale(w[0], w[1]) } else { 1.0 };
    ViewState { view, play, backdrop: None, corner_radius: if view.is_some() { radius * units } else { 0.0 } }
}

/// A pointer event as the screens see it: positions relative to the frame's rectangle.
pub fn remap(event: WindowEvent) -> WindowEvent {
    remap_with(event, osu_render::view_state().view)
}

fn remap_with(event: WindowEvent, view: Option<[f32; 4]>) -> WindowEvent {
    match (event, view) {
        (WindowEvent::CursorMoved { device_id, position }, Some(v)) => {
            WindowEvent::CursorMoved { device_id, position: PhysicalPosition::new(position.x - v[0] as f64, position.y - v[1] as f64) }
        }
        (e, _) => e,
    }
}

/// The surface pixel of a pointer position [`remap`] gave the screens. Added back in `f64`, so a whole pixel comes back
/// exactly and still equals the raw input thread's.
pub(crate) fn surface_position(position: PhysicalPosition<f64>) -> [f32; 2] {
    let [x, y] = osu_render::view_state().view.map_or([0.0; 2], |v| [f64::from(v[0]), f64::from(v[1])]);
    [(position.x + x) as f32, (position.y + y) as f32]
}

/// The area the lazer playfield fills and where its corner is: the `Gameplay` rectangle while one is set (the HUD stays on the whole window),
/// else the window of the screens (`window`).
pub fn field_area(window: [f32; 2]) -> ([f32; 2], [f32; 2]) {
    match osu_render::view_state().play {
        Some(r) => ([r[2], r[3]], [r[0], r[1]]),
        None => (window, [0.0, 0.0]),
    }
}

/// The playfield's place on the window now: `Layout::for_window` of the screens' `window`, or the `Gameplay` rectangle's layout.
pub fn layout(window: [f32; 2]) -> osu_render::Layout {
    osu_render::current_layout((window[0] as u32, window[1] as u32))
}

/// True while `ExcludeOverlays` has the screens in a rectangle: the toolbar, settings, volume and the other overlays then take the whole
/// window (their own scene, `Scene::over`) and the pointer as the window gives it.
pub fn overlays_unscaled() -> bool {
    ss::mode() == ss::ScalingMode::ExcludeOverlays && osu_render::view_state().view.is_some()
}

/// A copy of a pointer move (or the cursor leaving, which has no position to remap), for the overlays to see in
/// window pixels when the screens' event is remapped.
pub fn copy_pointer(event: &WindowEvent) -> Option<WindowEvent> {
    match event {
        WindowEvent::CursorMoved { device_id, position } => Some(WindowEvent::CursorMoved { device_id: *device_id, position: *position }),
        WindowEvent::CursorLeft { device_id } => Some(WindowEvent::CursorLeft { device_id: *device_id }),
        _ => None,
    }
}

/// `ScalingContainer.ScalingBackgroundScreen` (a `BackgroundScreenDefault`: `Textures/Menu/menu-background-N`, N picked at random once):
/// the picture over the whole window, at the grey level and opacity `osu_lazer::screen_scaling::backdrop` gives, in `scene.under`, behind
/// the scaled frame. `create` uploads the picture the first time.
// lazer: osu.Game/Graphics/Containers/ScalingContainer.cs, osu.Game/Screens/Menu/BackgroundScreenDefault.cs
pub fn paint_backdrop(scene: &mut Scene, window: (u32, u32), create: impl FnOnce(&[u8], u32, u32) -> Option<PictureId>) {
    static PICTURE: Mutex<Option<(PictureId, [u32; 2])>> = Mutex::new(None);
    if osu_render::view_state().view.is_none() {
        return;
    }
    let Some((grey, alpha)) = ss::backdrop() else { return };
    let mut slot = PICTURE.lock().unwrap_or_else(|e| e.into_inner());
    if slot.is_none() {
        let Some(assets) = crate::skin::asset_dir() else { return };
        let display = osu_lazer::rng::next_int_range(0, 8) as u32;
        let Some((px, size)) = crate::lazer_select::menu_background_picture(&assets, display) else { return };
        let Some(id) = create(&px, size[0], size[1]) else { return };
        *slot = Some((id, size));
    }
    let Some((id, size)) = *slot else { return };
    let (w, h) = (window.0 as f32, window.1 as f32);
    let (pw, ph) = (size[0] as f32, size[1] as f32);
    // `FillMode.Fill`: the picture covers the window, cut at the sides that overflow
    let k = (w / pw).max(h / ph);
    let (vis_w, vis_h) = (w / k, h / k);
    let under = scene.under_scene();
    under.set_window_space(true);
    under.rect([0.0, 0.0], [w, h], [0.0, 0.0, 0.0, 1.0]);
    let rect = Corners { tl: [0.0, 0.0], tr: [w, 0.0], bl: [0.0, h], br: [w, h] };
    let mut q = UiQuad::new(UiTexture::Picture(id), rect, Corners::splat([grey, grey, grey, alpha]));
    q.texture_rect = Some([(pw - vis_w) / 2.0 / pw, (ph - vis_h) / 2.0 / ph, vis_w / pw, vis_h / ph]);
    q.blend = osu_render::Blend::Alpha;
    under.ui_quad(&q);
}

/// The preview box of `LayoutSettings.showPreview`: a half-transparent white box of the playfield's rectangle that fades over 1.5 s, with the
/// `ScalingContainer`'s 10 px rounded corners. Window pixels, drawn above the frame (lazer adds it to the game).
// lazer: osu.Game/Overlays/Settings/Sections/Graphics/LayoutSettings.cs showPreview, ScalingContainer.corner_radius
pub fn paint_preview(scene: &mut Scene, window: (u32, u32)) {
    let Some((r, a)) = ss::preview([window.0 as f32, window.1 as f32]) else { return };
    scene.set_window_space(true);
    let (c, size) = ([r[0] + r[2] / 2.0, r[1] + r[3] / 2.0], [r[2], r[3]]);
    scene.pill(c, size, 0.0, ss::CORNER_RADIUS, [1.0, 1.0, 1.0, a], 0.0, [0.0; 4], 0.0, 0.0, osu_render::Blend::Alpha);
    scene.set_window_space(false);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_frame_corner_radius_is_in_the_containers_parent_units() {
        let rect = Some([256.0, 108.0, 768.0, 504.0]);
        let radius = |mode, view| view_state_of([1280.0, 720.0], view, None, mode, ss::CORNER_RADIUS).corner_radius;
        assert_eq!(radius(ss::ScalingMode::Everything, rect), 10.0);
        assert_eq!(radius(ss::ScalingMode::ExcludeOverlays, rect), 10.0 * 0.9375);
        assert_eq!(radius(ss::ScalingMode::Everything, None), 0.0, "a frame that fills the window is not masked");
    }

    #[test]
    fn the_cursor_leaving_is_copied_for_the_overlays_too() {
        // `ExcludeOverlays`: the overlays see the window's pointer (copy_pointer), the screens the remapped one; a
        // leave has no position to remap, so both copies are the leave itself.
        let id = winit::event::DeviceId::dummy();
        let left = WindowEvent::CursorLeft { device_id: id };
        assert!(matches!(copy_pointer(&left), Some(WindowEvent::CursorLeft { .. })), "the overlays never hear the cursor left");
        assert!(matches!(remap_with(left, Some([20.0, 10.0, 400.0, 300.0])), WindowEvent::CursorLeft { .. }));
    }

    #[test]
    fn pointer_moves_into_the_view_only_while_one_is_set() {
        let id = winit::event::DeviceId::dummy();
        let moved = |e: WindowEvent| match e {
            WindowEvent::CursorMoved { position, .. } => [position.x, position.y],
            _ => unreachable!(),
        };
        let at = || WindowEvent::CursorMoved { device_id: id, position: PhysicalPosition::new(100.0, 50.0) };
        assert_eq!(moved(remap_with(at(), None)), [100.0, 50.0]);
        assert_eq!(moved(remap_with(at(), Some([20.0, 10.0, 400.0, 300.0]))), [80.0, 40.0]);
    }
}
