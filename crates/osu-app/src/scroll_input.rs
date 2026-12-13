//! A winit wheel movement as osu-ui's `Input::Scroll`: both axes, and whether it was precise.
//!
//! framework: osu.Framework/Platform/SDL2/SDL2Window.Input.cs handleMouseWheelEvent (and the
//! SDL3 twin): a touchpad's pixel deltas (`preciseX`/`preciseY`) go through as a `Vector2`
//! with `IsPrecise`, a wheel's line deltas as whole notches; the framework scales neither.
//! winit already negates a tilt-right wheel into a negative `X` (its `WM_MOUSEHWHEEL`
//! handling), the same sign the framework's SDL path ends up with, so both axes pass through
//! unchanged, as the vertical axis always has here. Pixels are scaled by the 40 px-per-notch
//! this app has always used for a touchpad's vertical movement, now on both axes.

use osu_ui::Vec2;
use winit::event::MouseScrollDelta;

/// Pixels of a touchpad movement that make one notch of scroll.
pub const PIXELS_PER_NOTCH: f64 = 40.0;

/// The wheel movement as `(delta, precise)` for `Input::Scroll`, in notches, each axis with
/// the sign the vertical axis has always had here (a notch up is positive `Y`; a tilt right
/// arrives from winit as a negative `X`, the framework's sign for scrolling right).
pub fn from_winit(delta: &MouseScrollDelta) -> (Vec2, bool) {
    match *delta {
        MouseScrollDelta::LineDelta(x, y) => (Vec2 { x, y }, false),
        MouseScrollDelta::PixelDelta(p) => (Vec2 { x: (p.x / PIXELS_PER_NOTCH) as f32, y: (p.y / PIXELS_PER_NOTCH) as f32 }, true),
    }
}

/// lazer: MouseScrollRelativeInput.cs MouseScrollRelativeInput.Apply. Shift redirects a
/// vertical wheel to the horizontal axis before any overlay or gameplay handler sees it.
pub fn apply_shift(delta: &mut MouseScrollDelta, shift: bool) {
    if shift && let MouseScrollDelta::LineDelta(0.0, y) = *delta {
        *delta = MouseScrollDelta::LineDelta(y, 0.0);
    }
}

/// lazer: ScrollAdjustsVolume.cs ScrollAdjustsVolume.OnScroll, global handler.
pub fn alt_volume(mods: winit::keyboard::ModifiersState) -> bool {
    mods.alt_key() && !mods.control_key() && !mods.shift_key() && !mods.super_key()
}

/// lazer: GameplayScrollWheelHandling.cs GameplayScrollWheelHandling.OnScroll. The
/// global overlay has already consumed Alt+scroll before this listener is reached.
pub fn gameplay_volume(y: f32, paused: bool, disabled: bool) -> bool {
    y != 0.0 && (paused || !disabled)
}

#[cfg(test)]
mod tests {
    use super::*;
    use winit::dpi::PhysicalPosition;

    #[test]
    fn a_line_wheel_keeps_both_axes_and_is_not_precise() {
        // a tilt right arrives already negated by winit, a notch up is positive Y
        assert_eq!(from_winit(&MouseScrollDelta::LineDelta(-1.0, 0.0)), (Vec2 { x: -1.0, y: 0.0 }, false));
        assert_eq!(from_winit(&MouseScrollDelta::LineDelta(0.0, -2.0)), (Vec2 { x: 0.0, y: -2.0 }, false));
        assert_eq!(from_winit(&MouseScrollDelta::LineDelta(0.5, 1.5)), (Vec2 { x: 0.5, y: 1.5 }, false));
    }

    #[test]
    fn a_touchpad_swipe_is_precise_pixels_scaled_on_both_axes() {
        // 80 px right and 40px down of finger movement is two notches right, one down
        let d = MouseScrollDelta::PixelDelta(PhysicalPosition { x: 80.0, y: 40.0 });
        assert_eq!(from_winit(&d), (Vec2 { x: 2.0, y: 1.0 }, true));
        let d = MouseScrollDelta::PixelDelta(PhysicalPosition { x: -20.0, y: -120.0 });
        assert_eq!(from_winit(&d), (Vec2 { x: -0.5, y: -3.0 }, true));
    }
}
