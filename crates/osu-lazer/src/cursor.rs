//! `MenuCursorContainer`: the menu cursor's tap samples. Only the sound is ported (the cursor's picture, its press animation and the
//! drag rotation draw nothing the slice checks); the node is full-screen and takes every pointer press first (it comes after the
//! content in `GlobalCursorDisplay`'s children, so the input queue reaches it before the content's drawables).
//!
//! lazer: osu.Game/Graphics/Cursor/MenuCursorContainer.cs MenuCursorContainer.OnMouseDown / OnMouseUp / playTapSample
//! lazer: osu.Game/Graphics/Cursor/GlobalCursorDisplay.cs GlobalCursorDisplay (child order)

use crate::report::SamplePlay;
use crate::rng;
use osu_ui::*;

/// lazer: OsuGameBase.SFX_STEREO_STRENGTH
const SFX_STEREO_STRENGTH: f64 = 0.75;

/// lazer: MenuCursorContainer.playTapSample. `fraction` is `activeCursor.X / DrawWidth`: where the cursor is across the container.
fn play_tap_sample(ctx: &mut HandlerCtx, fraction: f32, base_frequency: f64) {
    const RANDOM_RANGE: f32 = 0.02;
    let mut p = SamplePlay::new("UI/cursor-tap");
    // Scale to [-0.75, 0.75] so that the sample isn't fully panned left or right
    p.balance = (fraction as f64 * 2.0 - 1.0) * SFX_STEREO_STRENGTH;
    // baseFrequency - (random_range / 2f) + RNG.NextDouble(random_range): the range is a float widened to double
    p.frequency = base_frequency - (RANDOM_RANGE / 2.0) as f64 + rng::next_double_max(RANDOM_RANGE as f64);
    p.volume = base_frequency;
    p.report(ctx);
}

/// A `MenuCursorContainer` (visible: `State.Value == Visibility.Visible`) added to `parent`, as large as `parent`.
pub fn add_menu_cursor(tree: &mut Tree, input: &mut InputManager, parent: NodeId) -> NodeId {
    let node = tree.add(parent, Kind::Container);
    tree.set_type_name(node, "MenuCursorContainer");
    tree.set_relative_size_axes(node, Axes::BOTH);
    tree.set_width(node, 1.0);
    tree.set_height(node, 1.0);
    // CursorContainer.ReceivePositionalInputAt => true
    tree.set_input(node, InputProps { handle_positional_input: true, receive_positional_everywhere: true, ..InputProps::DEFAULT });
    input.set_handler(
        node,
        Box::new(move |tree, ctx, ev| {
            // the cursor's x in the container over the container's width (the container is not rotated)
            let q = tree.screen_space_draw_quad(node);
            let fraction = (ev.mouse_position.x - q.tl.x) / (q.tr.x - q.tl.x);
            match &ev.kind {
                EventKind::MouseDown { .. } => play_tap_sample(ctx, fraction, 1.0),
                // `!e.HasAnyButtonPressed`
                EventKind::MouseUp { .. } if ev.mouse_buttons.is_empty() => play_tap_sample(ctx, fraction, 0.8),
                _ => {}
            }
            false
        }),
    );
    node
}
