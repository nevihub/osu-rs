//! lazer's screen scaling (`OsuSetting.Scaling`) in the window: the rectangles `osu_lazer::screen_scaling` gives, the frame viewport
//! they set in osu-render (`osu_render::set_view_state`), the pointer mapped into the scaled area, and the preview box.
//!
//! The frame rectangle (`Everything`, `ExcludeOverlays`) is a viewport: every screen lays out for its size (`Renderer::size`) and draws as
//! in a window of that size, and the pointer is translated by the rectangle's corner (`remap`) before any screen sees it, so a click
//! lands where the picture is. The playfield rectangle (`Gameplay`) places only the playfield and the cursor (`Layout::for_rect`); the
//! judging maps the pointer through that same layout (`Renderer::screen_to_playfield`), so the cursor and the hits stay exact in it.
//!
//! lazer: osu.Game/Graphics/Containers/ScalingContainer.cs
use osu_lazer::screen_scaling as ss;
use osu_render::{Scene, ViewState};
use winit::dpi::PhysicalPosition;
use winit::event::WindowEvent;

/// Sets this frame's rectangles from the settings and the animation: call once per frame before the screens lay out.
pub fn update(window: (u32, u32)) {
    let w = [window.0 as f32, window.1 as f32];
    let view = ss::ui_rect(w);
    let state = ViewState { view, play: ss::play_rect(w), backdrop: if view.is_some() { ss::backdrop() } else { None } };
    if state != osu_render::view_state() {
        osu_render::set_view_state(state);
    }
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

/// The preview box of `LayoutSettings.showPreview`: a half-transparent white box of the playfield's rectangle that fades over 1.5 s.
/// Window pixels, drawn above the frame (lazer adds it to the game).
// shortcut: a plain box; lazer's has the container's 10 px rounded corners (`ScalingContainer.corner_radius`), upgrade with a masked quad
pub fn paint_preview(scene: &mut Scene, window: (u32, u32)) {
    let Some((r, a)) = ss::preview([window.0 as f32, window.1 as f32]) else { return };
    scene.set_window_space(true);
    scene.rect([r[0], r[1]], [r[2], r[3]], [1.0, 1.0, 1.0, a]);
    scene.set_window_space(false);
}

#[cfg(test)]
mod tests {
    use super::*;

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
