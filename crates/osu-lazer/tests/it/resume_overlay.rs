use osu_lazer::report::Pending;
use osu_lazer::resume::{add_resume_overlay, ResumeOverlay};
use osu_ui::*;
use std::cell::Cell;
use std::rc::Rc;

fn setup() -> (Tree, InputManager, ResumeOverlay, Rc<Cell<u32>>) {
    let mut tree = Tree::new();
    let mut input = InputManager::new();
    let root = tree.root();
    tree.set_size(root, v2(1366.0, 768.0));
    let resumed = Rc::new(Cell::new(0u32));
    let r = resumed.clone();
    let overlay = add_resume_overlay(
        &mut tree,
        &mut input,
        root,
        Box::new(move |_, _| r.set(r.get() + 1)),
    );
    (tree, input, overlay, resumed)
}

fn step(tree: &mut Tree, input: &mut InputManager, overlay: &ResumeOverlay, t: f64, inputs: &[Input]) {
    tree.set_clock_time(ClockId(0), t);
    input.update(tree, t, inputs);
    overlay.pre_update(tree, t);
    tree.update();
    overlay.update_circulars(tree);
    tree.update();
}

#[test]
fn mouse_buttons_inside_and_outside_target() {
    let target = v2(683.0, 384.0);
    for button in [MouseButton::Left, MouseButton::Right] {
        for scale in [0.5_f32, 1.0, 2.0] {
            let (mut tree, mut input, overlay, resumed) = setup();
            overlay.set_cursor_scale(&mut tree, scale);
            overlay.show(&mut tree, target);
            step(&mut tree, &mut input, &overlay, 0.0, &[]);
            assert!(overlay.is_visible());

            // Far outside target
            step(&mut tree, &mut input, &overlay, 16.0, &[Input::MouseMove(v2(20.0, 20.0)), Input::MouseButton(button, true)]);
            step(&mut tree, &mut input, &overlay, 32.0, &[Input::MouseButton(button, false)]);
            assert_eq!(resumed.get(), 0, "{button:?} at (20,20) scale={scale} must not resume");
            assert!(overlay.is_visible());

            // Just outside target (SIZE = 28 -> half = 14; 15 px away is outside regardless of cursor scale)
            let just_outside = target - v2(15.0, 15.0);
            step(&mut tree, &mut input, &overlay, 48.0, &[Input::MouseMove(just_outside), Input::MouseButton(button, true)]);
            step(&mut tree, &mut input, &overlay, 64.0, &[Input::MouseButton(button, false)]);
            assert_eq!(resumed.get(), 0, "{button:?} just outside target scale={scale} must not resume");
            assert!(overlay.is_visible());

            // Middle mouse button inside target must NOT resume
            let just_inside = target - v2(13.0, 13.0);
            step(&mut tree, &mut input, &overlay, 80.0, &[Input::MouseMove(just_inside), Input::MouseButton(MouseButton::Middle, true)]);
            step(&mut tree, &mut input, &overlay, 96.0, &[Input::MouseButton(MouseButton::Middle, false)]);
            assert_eq!(resumed.get(), 0, "Middle click inside target must not resume");
            assert!(overlay.is_visible());

            // Just inside target with Left or Right resumes
            step(&mut tree, &mut input, &overlay, 112.0, &[Input::MouseButton(button, true)]);
            assert_eq!(resumed.get(), 1, "{button:?} just inside target scale={scale} must resume");
            assert!(!overlay.is_visible());
        }
    }
}

#[test]
fn hit_keys_inside_and_outside_target() {
    let target = v2(683.0, 384.0);
    let (mut tree, mut input, overlay, resumed) = setup();
    overlay.show(&mut tree, target);
    step(&mut tree, &mut input, &overlay, 0.0, &[]);

    // Outside target: press() does not resume
    step(&mut tree, &mut input, &overlay, 16.0, &[Input::MouseMove(v2(20.0, 20.0))]);
    let mut p = Pending::default();
    assert!(!overlay.press(&mut tree, &mut p));
    assert_eq!(resumed.get(), 0);
    assert!(overlay.is_visible());

    // Just outside target: press() does not resume
    step(&mut tree, &mut input, &overlay, 32.0, &[Input::MouseMove(target - v2(15.0, 0.0))]);
    assert!(!overlay.press(&mut tree, &mut p));
    assert_eq!(resumed.get(), 0);
    assert!(overlay.is_visible());

    // Inside target: press() resumes
    step(&mut tree, &mut input, &overlay, 48.0, &[Input::MouseMove(target - v2(13.0, 0.0))]);
    assert!(overlay.press(&mut tree, &mut p));
    assert_eq!(resumed.get(), 1);
    assert!(!overlay.is_visible());
}

fn find_ring_and_dot(tree: &Tree, transition_node: NodeId) -> (NodeId, NodeId) {
    // transition -> SkinnableDrawable -> ArgonCursor -> (CircularContainer [ring], Circle [dot])
    let mut stack = vec![transition_node];
    let mut ring = None;
    let mut dot = None;
    while let Some(id) = stack.pop() {
        let n = tree.node(id);
        if n.type_name == Some("CircularContainer") && ring.is_none() {
            ring = Some(id);
        } else if n.type_name == Some("Circle") {
            dot = Some(id);
        }
        stack.extend_from_slice(&tree.node(id).children);
    }
    (ring.expect("ring"), dot.expect("dot"))
}

fn world_width(tree: &Tree, node: NodeId) -> f32 {
    let q = tree.screen_space_draw_quad(node);
    (q.tr.x - q.tl.x).hypot(q.tr.y - q.tl.y)
}

#[test]
fn ring_and_dot_scale_over_time_match_lazer_transforms() {
    let (mut tree, mut input, overlay, resumed) = setup();
    let target = v2(683.0, 384.0);
    let transition = overlay.resume_transition_node();
    let (ring, dot) = find_ring_and_dot(&tree, transition);

    // Baseline at rest (scale 1.0)
    step(&mut tree, &mut input, &overlay, 0.0, &[]);
    let base_ring_w = world_width(&tree, ring);
    let base_dot_w = world_width(&tree, dot);
    assert!(base_ring_w > 0.0 && base_dot_w > 0.0);

    // PopIn / Appear: ScaleTo(4).Then().ScaleTo(1, 1000, OutQuint)
    overlay.show(&mut tree, target);
    // `Appear` is a `Schedule`: it runs in the update after the one that follows `Show`
    step(&mut tree, &mut input, &overlay, 0.0, &[]);
    step(&mut tree, &mut input, &overlay, 0.0, &[]);
    let s0 = tree.node(transition).scale.x;
    assert!((s0 - 4.0).abs() < 1e-4, "at t=0 expected 4.0, got {s0}");
    assert!((world_width(&tree, ring) / base_ring_w - 4.0).abs() < 1e-3);
    assert!((world_width(&tree, dot) / base_dot_w - 4.0).abs() < 1e-3);

    // At t = 250 ms: OutQuint(0.25) = 1 - 0.75^5 = 0.7626953125 -> 4 - 3 * 0.7626953125 = 1.7119140625
    step(&mut tree, &mut input, &overlay, 250.0, &[]);
    let expected_250 = 4.0 + (1.0 - 4.0) * (1.0 - 0.75_f32.powi(5));
    let s250 = tree.node(transition).scale.x;
    assert!((s250 - expected_250).abs() < 1e-3, "at t=250 expected {expected_250}, got {s250}");
    assert!((world_width(&tree, ring) / base_ring_w - expected_250).abs() < 1e-2);
    assert!((world_width(&tree, dot) / base_dot_w - expected_250).abs() < 1e-2);

    // At t = 500 ms: OutQuint(0.5) = 1 - 0.5^5 = 0.96875 -> 4 - 3 * 0.96875 = 1.09375
    step(&mut tree, &mut input, &overlay, 500.0, &[]);
    let expected_500 = 4.0 + (1.0 - 4.0) * (1.0 - 0.5_f32.powi(5));
    let s500 = tree.node(transition).scale.x;
    assert!((s500 - expected_500).abs() < 1e-3, "at t=500 expected {expected_500}, got {s500}");

    // At t = 1000 ms: settled to 1.0
    step(&mut tree, &mut input, &overlay, 1000.0, &[]);
    let s1000 = tree.node(transition).scale.x;
    assert!((s1000 - 1.0).abs() < 1e-4, "at t=1000 expected 1.0, got {s1000}");

    // Confirm press: ScaleTo(2, 500, OutQuint)
    step(&mut tree, &mut input, &overlay, 1000.0, &[Input::MouseMove(target), Input::MouseButton(MouseButton::Left, true)]);
    assert_eq!(resumed.get(), 1);

    // At t = 1250 ms (250 ms into 500 ms OutQuint): 1 + (2 - 1) * (1 - 0.5^5) = 1.96875
    step(&mut tree, &mut input, &overlay, 1250.0, &[]);
    let expected_press_250 = 1.0 + (1.0 - 0.5_f32.powi(5));
    let sp250 = tree.node(transition).scale.x;
    assert!((sp250 - expected_press_250).abs() < 1e-3, "at t=1250 expected {expected_press_250}, got {sp250}");
    assert!((world_width(&tree, ring) / base_ring_w - expected_press_250).abs() < 1e-2);
    assert!((world_width(&tree, dot) / base_dot_w - expected_press_250).abs() < 1e-2);

    // At t = 1400 ms (400 ms into 500 ms OutQuint; overlay alpha is 0.2^5 = 0.00032, still present): 1 + (1 - 0.2^5) = 1.99968
    step(&mut tree, &mut input, &overlay, 1400.0, &[]);
    let expected_press_400 = 1.0 + (1.0 - 0.2_f32.powi(5));
    let sp400 = tree.node(transition).scale.x;
    assert!((sp400 - expected_press_400).abs() < 1e-3, "at t=1400 expected {expected_press_400}, got {sp400}");
}

#[test]
fn local_cursor_shows_while_visible_and_hides_on_pop_out() {
    let (mut tree, mut input, overlay, _) = setup();
    let local_root = overlay.local_cursor_root();
    let local_cursor = overlay.local_cursor_node();
    assert_eq!(tree.node(local_root).alpha, 0.0);

    let target = v2(683.0, 384.0);
    overlay.show(&mut tree, target);
    step(&mut tree, &mut input, &overlay, 0.0, &[]);
    assert_eq!(tree.node(local_root).alpha, 1.0);
    // the new `OsuCursorContainer` stays at the origin until its second update (oracle: resume.json at 5004 ms)
    assert_eq!(tree.node(local_cursor).position, Vec2::ZERO);
    step(&mut tree, &mut input, &overlay, 8.0, &[]);

    let moved = v2(400.0, 220.0);
    overlay.set_local_cursor_input(&mut tree, moved, false, false);
    step(&mut tree, &mut input, &overlay, 16.0, &[]);
    assert_eq!(tree.node(local_cursor).position, moved);

    overlay.hide(&mut tree);
    step(&mut tree, &mut input, &overlay, 32.0, &[]);
    assert_eq!(tree.node(local_root).alpha, 0.0);
}
