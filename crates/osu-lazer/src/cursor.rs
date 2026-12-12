//! `MenuCursorContainer`: the menu cursor's tap samples and its drag rotation (`DragRotation`; the cursor's picture and its press animation
//! drag rotation draw nothing the slice checks); the node is full-screen and takes every pointer press first (it comes after the
//! content in `GlobalCursorDisplay`'s children, so the input queue reaches it before the content's drawables).
//!
//! lazer: osu.Game/Graphics/Cursor/MenuCursorContainer.cs MenuCursorContainer.OnMouseDown / OnMouseUp / playTapSample
//! lazer: osu.Game/Graphics/Cursor/GlobalCursorDisplay.cs GlobalCursorDisplay (child order)

use crate::report::SamplePlay;
use crate::rng;
use osu_ui::*;

/// lazer: OsuGameBase.SFX_STEREO_STRENGTH (0.6: the oracle's menu-cursor trace plays `UI/cursor-tap` at balance
/// -0.225 for a press at x 600 of 1920, `(600/1920*2-1)*0.6`; golden `ui/menu-cursor/menu-cursor.json`)
const SFX_STEREO_STRENGTH: f64 = 0.6;

/// lazer: MenuCursorContainer.playTapSample. `fraction` is `activeCursor.X / DrawWidth`: where the cursor is across the container.
fn play_tap_sample(ctx: &mut HandlerCtx, fraction: f32, base_frequency: f64) {
    const RANDOM_RANGE: f32 = 0.02;
    let mut p = SamplePlay::new("UI/cursor-tap");
    // Scale to [-0.6, 0.6] so that the sample isn't fully panned left or right
    p.balance = (fraction as f64 * 2.0 - 1.0) * SFX_STEREO_STRENGTH;
    // baseFrequency - (random_range / 2f) + RNG.NextDouble(random_range): the range is a float widened to double
    p.frequency = base_frequency - (RANDOM_RANGE / 2.0) as f64 + rng::next_double_max(RANDOM_RANGE as f64);
    p.volume = base_frequency;
    p.report(ctx);
}

/// Takes the menu cursor sprite `node` out of its tree's own drawing (a transparent colour: its place, size and alpha stay for the tooltip's
/// placement and the press animation) so the window can draw it with [`menu_cursor_quad`] over every overlay and tooltip, as lazer's
/// `MenuCursorContainer` (a child of `GlobalCursorDisplay`) is the topmost layer.
pub fn hide_menu_cursor_sprite(tree: &mut Tree, node: NodeId) {
    tree.set_colour(node, ColourInfo::from_color4(Color4::new(1.0, 1.0, 1.0, 0.0)));
}

/// The quad `node` (the menu cursor sprite) draws in window pixels, white at the node's own alpha: `None` while it is not shown. After
/// `Tree::update`, so the geometry is current.
pub fn menu_cursor_quad(tree: &Tree, node: NodeId) -> Option<osu_render::UiQuad> {
    let n = tree.node(node);
    let texture = n.sprite.as_deref()?.texture.as_ref()?;
    let size = tree.draw_size(node);
    if n.alpha <= 0.0 || size.x <= 0.0 || size.y <= 0.0 {
        return None;
    }
    let di = tree.draw_info(node);
    let at = |x: f32, y: f32| {
        let p = di.matrix.transform(v2(x, y));
        [p.x, p.y]
    };
    let c = [1.0, 1.0, 1.0, n.alpha];
    let mut q = osu_render::UiQuad::new(
        osu_render::UiTexture::Image(texture.image()),
        osu_render::Corners { tl: at(0.0, 0.0), tr: at(size.x, 0.0), bl: at(0.0, size.y), br: at(size.x, size.y) },
        osu_render::Corners::splat(c),
    );
    q.blend = osu_render::Blend::Alpha;
    Some(q)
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

/// `MenuCursorContainer.DragRotationState`
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DragRotationState {
    NotDragging,
    DragStarted,
    Rotating,
}

/// The menu cursor's spin while a button is held (`OsuSetting.CursorRotation`): the press point is the centre, and the cursor turns to
/// face where the pointer went from it. The host feeds it the pointer in the cursor's parent space (the units the cursor's position is
/// in) and the button events, and it turns the cursor node.
///
/// lazer: osu.Game/Graphics/Cursor/MenuCursorContainer.cs MenuCursorContainer (`Update`, `OnMouseMove`, `OnMouseDown`, `OnMouseUp`)
// shortcut: PopIn / PopOut do not reset the rotation (the host never hides the cursor with a state change), upgrade with a cursor that hides
pub struct DragRotation {
    state: DragRotationState,
    position_mouse_down: Vec2,
    last_move_position: Vec2,
    /// the mouse buttons held (`e.HasAnyButtonPressed`)
    held: u32,
    /// the clock of the last `tick`
    last_tick: Option<f64>,
    /// `MenuCursorContainer.OnMouseDown`: `activeCursor.Scale = Vector2.One`, then `ScaleTo(0.90f, 800, OutQuint)`;
    /// on release `ScaleTo(1, 500, OutElastic)`. The host multiplies its cursor scale by this factor.
    press_scale: f32,
    press_anim: Option<(f64, f32, f32, f64, Easing)>,
    last_held: u32,
}

impl Default for DragRotation {
    fn default() -> Self {
        DragRotation { state: DragRotationState::NotDragging, position_mouse_down: Vec2::ZERO, last_move_position: Vec2::ZERO, held: 0, last_tick: None, press_scale: 1.0, press_anim: None, last_held: 0 }
    }
}

impl DragRotation {
    pub fn state(&self) -> DragRotationState {
        self.state
    }

    /// `Update` at the host's clock `now` (ms): the frame time is the difference to the last call.
    pub fn tick(&mut self, now: f64) {
        let elapsed = self.last_tick.map_or(0.0, |l| (now - l).max(0.0));
        self.last_tick = Some(now);
        self.update(elapsed);
        // the press shrink: a press seen since the last tick starts it (from 1, as lazer resets the scale first);
        // the release springs back from wherever it had reached
        if self.held > self.last_held {
            self.press_scale = 1.0;
            self.press_anim = Some((now, 1.0, 0.9, 800.0, Easing::OutQuint));
        } else if self.held == 0 && self.last_held > 0 {
            self.press_anim = Some((now, self.press_scale, 1.0, 500.0, Easing::OutElastic));
        }
        self.last_held = self.held;
        if let Some((start, from, to, duration, easing)) = self.press_anim {
            let x = ((now - start) / duration).clamp(0.0, 1.0);
            self.press_scale = (f64::from(from) + (f64::from(to) - f64::from(from)) * easing.apply(x)) as f32;
        }
    }

    /// The press animation's scale factor now (`OnMouseDown`/`OnMouseUp` above): 1 normally, 0.9 held down.
    pub fn press_scale(&self) -> f32 {
        self.press_scale
    }

    /// `MenuCursorContainer.Update`: the centre floats toward the pointer once it is more than 60 away. `elapsed` is the frame's ms.
    pub fn update(&mut self, elapsed: f64) {
        if self.state != DragRotationState::NotDragging && self.position_mouse_down.distance(self.last_move_position) > 60.0 {
            // Interpolation.ValueAt(0.04f, positionMouseDown, lastMovePosition, 0, Clock.ElapsedFrameTime): the Vector2 overload, in floats
            let current = 0.04f32;
            let duration = elapsed as f32;
            if !(duration == 0.0 || current == 0.0) {
                let t = current / duration;
                self.position_mouse_down = self.position_mouse_down + (self.last_move_position - self.position_mouse_down) * t;
            }
        }
    }

    /// `OnMouseMove`: `pos` is the pointer in the cursor's parent space.
    pub fn mouse_move(&mut self, tree: &mut Tree, cursor: NodeId, pos: Vec2) {
        if self.state == DragRotationState::NotDragging {
            return;
        }
        self.last_move_position = pos;
        let distance = pos.distance(self.position_mouse_down);
        // don't start rotating until we're moved a minimum distance away from the mouse down location
        if self.state == DragRotationState::DragStarted && distance > 80.0 {
            self.state = DragRotationState::Rotating;
        }
        // don't rotate when distance is zero to avoid NaN
        if self.state == DragRotationState::Rotating && distance > 0.0 {
            let offset = pos - self.position_mouse_down;
            let mut degrees = (-offset.x).atan2(offset.y).to_degrees() + 24.3;
            let rotation = tree.node(cursor).rotation;
            // always rotate in the direction of least distance
            let mut diff = (degrees - rotation) % 360.0;
            if diff < -180.0 {
                diff += 360.0;
            }
            if diff > 180.0 {
                diff -= 360.0;
            }
            degrees = rotation + diff;
            tree.apply_op(cursor, Op::RotateTo { rotation: degrees, duration: 120.0, easing: Easing::OutQuint });
        }
    }

    /// `OnMouseDown` (the rotation part): `enabled` is `CursorRotation`.
    pub fn mouse_down(&mut self, enabled: bool, pos: Vec2) {
        self.held += 1;
        // if cursor is already rotating don't reset its rotate origin
        if enabled && self.state != DragRotationState::Rotating {
            self.state = DragRotationState::DragStarted;
            self.position_mouse_down = pos;
            // lazer: the high-frequency mouse position has `lastMovePosition` at the press point by now; without
            // it the centre would float toward the stale last move (the origin before the first drag move)
            self.last_move_position = pos;
        }
    }

    /// `OnMouseUp` (the rotation part): the cursor springs back when no button is left.
    pub fn mouse_up(&mut self, tree: &mut Tree, cursor: NodeId) {
        self.held = self.held.saturating_sub(1);
        if self.held == 0 && self.state != DragRotationState::NotDragging {
            let rotation = tree.node(cursor).rotation;
            let duration = 400.0 * (0.5 + f64::from((rotation / 960.0).abs()));
            tree.apply_op(cursor, Op::RotateTo { rotation: 0.0, duration, easing: Easing::OutElasticQuarter });
            self.state = DragRotationState::NotDragging;
        }
    }
}

#[cfg(test)]
mod drag_tests {
    use super::*;

    fn cursor_in_tree() -> (Tree, ClockId, NodeId) {
        let mut tree = Tree::new();
        let clock = tree.add_clock(0.0);
        let root = tree.root();
        let n = tree.add(root, Kind::Container);
        tree.set_clock(n, Some(clock));
        (tree, clock, n)
    }

    /// lazer: MenuCursorContainer.OnMouseMove: no rotation under 80 away from the press, then it faces the pointer (`atan2(-x, y) + 24.3`).
    #[test]
    fn rotates_after_a_drag_of_80() {
        let (mut tree, clock, c) = cursor_in_tree();
        let mut d = DragRotation::default();
        d.mouse_down(true, v2(100.0, 100.0));
        assert_eq!(d.state(), DragRotationState::DragStarted);
        d.mouse_move(&mut tree, c, v2(100.0, 150.0));
        assert_eq!(d.state(), DragRotationState::DragStarted);
        d.mouse_move(&mut tree, c, v2(100.0, 300.0));
        assert_eq!(d.state(), DragRotationState::Rotating);
        tree.set_clock_time(clock, 200.0);
        tree.update();
        assert!((tree.node(c).rotation - 24.3).abs() < 1e-3, "{}", tree.node(c).rotation);
        // the pointer to the right of the press: atan2(-100, 0) = -90 degrees, plus 24.3
        d.mouse_move(&mut tree, c, v2(200.0, 100.0));
        tree.set_clock_time(clock, 400.0);
        tree.update();
        assert!((tree.node(c).rotation - (24.3 - 90.0 - 0.0)).abs() < 1e-2 || (tree.node(c).rotation - (24.3 + 270.0)).abs() < 1e-2);
        // the button comes up: the cursor springs back to 0
        d.mouse_up(&mut tree, c);
        assert_eq!(d.state(), DragRotationState::NotDragging);
        tree.set_clock_time(clock, 3000.0);
        tree.update();
        assert!(tree.node(c).rotation.abs() < 1e-3);
    }

    /// `CursorRotation` off: pressing does not start a drag. Two buttons: the cursor stays until both are up.
    #[test]
    fn setting_off_and_two_buttons() {
        let (mut tree, _, c) = cursor_in_tree();
        let mut d = DragRotation::default();
        d.mouse_down(false, v2(0.0, 0.0));
        d.mouse_move(&mut tree, c, v2(500.0, 500.0));
        assert_eq!(d.state(), DragRotationState::NotDragging);
        let mut d = DragRotation::default();
        d.mouse_down(true, v2(0.0, 0.0));
        d.mouse_down(true, v2(0.0, 0.0));
        d.mouse_up(&mut tree, c);
        assert_eq!(d.state(), DragRotationState::DragStarted);
        d.mouse_up(&mut tree, c);
        assert_eq!(d.state(), DragRotationState::NotDragging);
    }

    /// `Update`: the centre moves toward the pointer by `0.04 / elapsed` of the way once it is more than 60 away.
    #[test]
    fn centre_floats() {
        let (mut tree, _, c) = cursor_in_tree();
        let mut d = DragRotation::default();
        d.mouse_down(true, v2(0.0, 0.0));
        d.mouse_move(&mut tree, c, v2(0.0, 70.0));
        d.update(16.0);
        assert!((d.position_mouse_down.y - 70.0 * (0.04 / 16.0)).abs() < 1e-5);
    }
}
