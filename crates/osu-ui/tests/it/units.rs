//! Small checks that need no oracle file: ends of the easing curves, hit-testing, the input queue, lifetime removal,
//! scene emission and the loud failures of what is not ported. (Geometry, flow, autosize, colour, transforms and lifetime
//! against lazer's framework are in `framework_fixtures.rs`.)

use crate::common;

use osu_render::Scene;
use osu_ui::*;

#[test]
fn a_parent_can_finish_its_first_update_before_child_load_complete() {
    let mut tree = Tree::new();
    let parent = tree.add(tree.root(), Kind::Container);
    let child = tree.add(parent, Kind::Container);
    let grandchild = tree.add(child, Kind::Box);
    tree.defer_child_updates(parent, true);
    tree.update();
    tree.update_layout();
    assert!(tree.node(parent).loaded());
    assert_eq!(tree.node(child).load_state, LoadState::Ready);
    assert_eq!(tree.node(grandchild).load_state, LoadState::Ready);
    tree.defer_child_updates(parent, false);
    tree.update();
    assert!(tree.node(child).loaded());
    assert!(tree.node(grandchild).loaded());
}

#[test]
fn a_grid_can_measure_once_while_its_child_keeps_updating() {
    for once in [true, false] {
        let mut tree = Tree::new();
        let grid = tree.add(tree.root(), Kind::Grid);
        tree.set_grid_dimensions(grid, &[Dimension::AUTO_SIZE], &[Dimension::DISTRIBUTED]);
        let content = tree.add_grid_cell(grid, 0, 0, Kind::Box);
        let cell = tree.node(content).parent.unwrap();
        tree.set_height(content, 20.0);
        if once {
            tree.measure_grid_once_per_frame(grid);
        }
        tree.update();
        assert_eq!(tree.draw_size(cell).y, 20.0);
        tree.set_height(content, 26.0);
        tree.update();
        assert_eq!(tree.draw_size(content).y, 26.0);
        assert_eq!(tree.draw_size(cell).y, if once { 20.0 } else { 26.0 });
        tree.set_clock_time(ClockId(0), 4.0);
        tree.update();
        assert_eq!(tree.draw_size(cell).y, 26.0);
    }
}

#[test]
fn deferred_children_keep_the_first_layout_until_the_next_pass() {
    let mut tree = Tree::new();
    let parent = tree.add(tree.root(), Kind::Container);
    let content = tree.add(parent, Kind::Container);
    tree.set_auto_size_axes(content, Axes::Y);
    let child = tree.add(content, Kind::Box);
    tree.set_height(child, 20.0);
    tree.update();
    assert_eq!(tree.draw_size(content).y, 20.0);
    tree.defer_child_updates(parent, true);
    tree.set_height(child, 32.0);
    tree.update();
    assert_eq!(tree.draw_size(content).y, 20.0);
    tree.defer_child_updates(parent, false);
    tree.update();
    assert_eq!(tree.draw_size(content).y, 32.0);
}

#[test]
fn easings_start_at_zero_and_end_at_one() {
    for e in osu_ui::easing::ALL_EASINGS {
        let (a, b) = (e.apply(0.0), e.apply(1.0));
        assert!(a.abs() < 1e-3, "{e:?}(0) = {a}");
        assert!((b - 1.0).abs() < 1e-3, "{e:?}(1) = {b}");
    }
}

#[test]
fn releasing_a_press_does_not_reach_a_reused_node_slot() {
    use std::{cell::RefCell, rc::Rc};

    let mut tree = Tree::new();
    let root = tree.root();
    tree.set_size(root, v2(100.0, 100.0));
    let add_row = |tree: &mut Tree| {
        let row = tree.add(root, Kind::Box);
        tree.set_size(row, v2(100.0, 100.0));
        tree.set_input(row, InputProps { handle_positional_input: true, ..InputProps::DEFAULT });
        tree.update();
        row
    };

    let old = add_row(&mut tree);
    let mut input = InputManager::new();
    input.set_handler(old, Box::new(|_, _, e| matches!(e.kind, EventKind::MouseDown { .. })));
    input.update(&mut tree, 0.0, &[Input::MouseMove(v2(20.0, 20.0)), Input::MouseButton(MouseButton::Left, true)]);

    tree.remove(old);
    let replacement = add_row(&mut tree);
    assert_eq!(old, replacement);
    let events = Rc::new(RefCell::new(Vec::new()));
    let recorded = events.clone();
    input.set_handler(replacement, Box::new(move |_, _, e| {
        match e.kind {
            EventKind::MouseUp { .. } => recorded.borrow_mut().push("release"),
            EventKind::Click { .. } => recorded.borrow_mut().push("click"),
            _ => return false,
        }
        true
    }));
    input.update(&mut tree, 20.0, &[Input::MouseButton(MouseButton::Left, false)]);
    assert!(events.borrow().is_empty());

    input.update(&mut tree, 400.0, &[Input::MouseButton(MouseButton::Left, true), Input::MouseButton(MouseButton::Left, false)]);
    assert_eq!(*events.borrow(), ["release", "click"]);
}

#[test]
fn contains_follows_rotation_and_scale() {
    let mut tree = Tree::new();
    let root = tree.root();
    tree.set_size(root, v2(400.0, 400.0));
    let b = tree.add(root, Kind::Box);
    tree.set_position(b, v2(100.0, 100.0));
    tree.set_size(b, v2(100.0, 20.0));
    tree.set_origin(b, Anchor::CENTRE);
    tree.set_rotation(b, 90.0);
    tree.update();
    // origin at the centre of the box: it now stands upright around (100, 100)
    assert!(tree.contains(b, v2(100.0, 140.0)));
    assert!(tree.contains(b, v2(100.0, 60.0)));
    assert!(!tree.contains(b, v2(140.0, 100.0)));
    let q = tree.screen_space_draw_quad(b);
    assert!((q.tl.x - 110.0).abs() < 1e-3 && (q.tl.y - 50.0).abs() < 1e-3, "tl {:?}", q.tl);
}

#[test]
fn positional_queue_is_topmost_first_and_respects_masking() {
    let mut tree = Tree::new();
    let root = tree.root();
    tree.set_size(root, v2(200.0, 200.0));
    let masked = tree.add(root, Kind::Container);
    tree.set_size(masked, v2(50.0, 50.0));
    tree.set_masking(masked, true);
    let back = tree.add(masked, Kind::Box);
    tree.set_size(back, v2(100.0, 100.0));
    tree.set_input(back, InputProps { handle_positional_input: true, ..InputProps::DEFAULT });
    let front = tree.add(masked, Kind::Box);
    tree.set_size(front, v2(100.0, 100.0));
    tree.set_input(front, InputProps { handle_positional_input: true, ..InputProps::DEFAULT });
    tree.update();
    let mut queue = Vec::new();
    tree.positional_input_queue(v2(10.0, 10.0), &mut queue);
    assert_eq!(queue, vec![front, back]);
    // outside the masking container nothing under it receives input, even where the boxes are
    tree.positional_input_queue(v2(75.0, 75.0), &mut queue);
    assert!(queue.is_empty());
}

/// framework: `CompositeDrawable.BuildPositionalInputQueue` returns false at a node whose
/// `ReceivePositionalInputAtSubTree` is false: the node is queued itself, its children are not (lazer's
/// `ModSelectColumn` while inactive, so only its `ColumnDimContainer` is clicked).
#[test]
fn a_blocked_positional_subtree_queues_the_node_but_not_its_children() {
    let mut tree = Tree::new();
    let root = tree.root();
    tree.set_size(root, v2(200.0, 200.0));
    let dim = tree.add(root, Kind::Container);
    tree.set_size(dim, v2(100.0, 100.0));
    tree.set_input(dim, InputProps { handle_positional_input: true, ..InputProps::DEFAULT });
    let column = tree.add(dim, Kind::Container);
    tree.set_size(column, v2(100.0, 100.0));
    tree.set_input(column, InputProps { block_positional_subtree: true, ..InputProps::DEFAULT });
    let panel = tree.add(column, Kind::Box);
    tree.set_size(panel, v2(100.0, 100.0));
    tree.set_input(panel, InputProps { handle_positional_input: true, ..InputProps::DEFAULT });
    tree.update();
    let mut queue = Vec::new();
    tree.positional_input_queue(v2(10.0, 10.0), &mut queue);
    assert_eq!(queue, vec![dim], "the blocked column's panel is not queued, its dim container still is");
    // unblocked, the panel is queued topmost again (above the dim container under it)
    tree.set_input(column, InputProps::DEFAULT);
    tree.positional_input_queue(v2(10.0, 10.0), &mut queue);
    assert_eq!(queue, vec![panel, dim]);
}

#[test]
fn a_child_past_its_lifetime_is_removed_and_a_future_child_waits() {
    let mut tree = Tree::new();
    let root = tree.root();
    let old = tree.add(root, Kind::Box);
    tree.set_lifetime(old, f64::MIN, 100.0);
    let later = tree.add(root, Kind::Box);
    tree.set_lifetime(later, 200.0, f64::MAX);
    for (time, alive, count) in [(0.0, 1, 2), (150.0, 0, 1), (250.0, 1, 1)] {
        tree.set_clock_time(ClockId(0), time);
        tree.update();
        assert_eq!(tree.node(root).alive.len(), alive, "alive at {time}");
        assert_eq!(tree.node(root).children.len(), count, "children at {time}");
    }
}

#[test]
fn a_second_clock_drives_its_subtree() {
    let mut tree = Tree::new();
    let root = tree.root();
    let gameplay = tree.add_clock(1000.0);
    let panel = tree.add(root, Kind::Container);
    tree.set_clock(panel, Some(gameplay));
    let b = tree.add(panel, Kind::Box);
    tree.apply_op(b, Op::FadeTo { alpha: 0.0, duration: 100.0, easing: Easing::None });
    tree.set_clock_time(ClockId(0), 5000.0);
    tree.set_clock_time(gameplay, 1050.0);
    tree.update();
    assert!((tree.node(b).alpha - 0.5).abs() < 1e-6, "alpha {}", tree.node(b).alpha);
}

/// `Spin` is `RotateTo(0).RotateTo(360, d).Loop(0)`. The instant `RotateTo(0)` is applied and removed when it is added (the framework's
/// `RemoveCompletedTransforms`), and the sequence still holds it, so each turn starts from 0 again (framework: `TransformSequence.Loop`).
#[test]
fn a_spin_keeps_turning_after_its_instant_start_was_removed() {
    let mut tree = Tree::new();
    let root = tree.root();
    let b = tree.add(root, Kind::Box);
    tree.set_clock_time(ClockId(0), 1000.0);
    tree.update();
    let s = tree.apply_op(b, Op::RotateTo { rotation: 0.0, duration: 0.0, easing: Easing::None });
    tree.seq_append_op(s, Op::RotateTo { rotation: 360.0, duration: 1000.0, easing: Easing::None });
    tree.seq_loop(s, 0.0);
    for (time, want) in [(1250.0, 90.0), (1999.0, 359.64), (2000.0, 0.0), (2250.0, 90.0), (3500.0, 180.0), (7750.0, 270.0)] {
        tree.set_clock_time(ClockId(0), time);
        tree.update();
        let r = tree.node(b).rotation;
        assert!((r - want).abs() < 0.01, "at {time}: rotation {r}, want {want}");
    }
}

/// `AccuracyHeatmap.GridPoint.IsPresent => Count > 0`: present or not whatever the alpha is.
#[test]
fn a_presence_override_replaces_the_alpha_rule() {
    let mut tree = Tree::new();
    let root = tree.root();
    let b = tree.add(root, Kind::Box);
    tree.update();
    assert!(tree.node(b).is_present());
    tree.set_presence_override(b, Some(false));
    assert!(!tree.node(b).is_present(), "alpha 1 but not present");
    tree.set_alpha(b, 0.0);
    tree.set_presence_override(b, Some(true));
    assert!(tree.node(b).is_present(), "alpha 0 but present");
    tree.set_presence_override(b, None);
    assert!(!tree.node(b).is_present());
    // a node that is not present is not drawn
    tree.set_alpha(b, 1.0);
    tree.set_size(b, v2(10.0, 10.0));
    tree.set_presence_override(b, Some(false));
    tree.update();
    let mut scene = Scene::new();
    Emitter::new().emit(&tree, &mut scene, EmitOptions::default());
    assert_eq!(scene.len(), 0);
}

#[test]
fn box_emits_one_rotated_rectangle_in_window_pixels() {
    let mut tree = Tree::new();
    let root = tree.root();
    let b = tree.add(root, Kind::Box);
    tree.set_position(b, v2(10.0, 20.0));
    tree.set_size(b, v2(30.0, 40.0));
    tree.set_rotation(b, 30.0);
    tree.update();
    let mut scene = Scene::new();
    let stats = Emitter::new().emit(&tree, &mut scene, EmitOptions { strict: true });
    assert_eq!((scene.len(), stats.quads), (1, 1));
}

#[test]
fn a_gradient_is_four_vertex_colours() {
    let mut tree = Tree::new();
    let root = tree.root();
    let b = tree.add(root, Kind::Box);
    tree.set_size(b, v2(30.0, 40.0));
    tree.set_colour(b, ColourInfo::gradient_horizontal(SrgbColour(Color4::WHITE), SrgbColour(Color4::BLACK)));
    tree.update();
    let mut rec = common::Recorder::default();
    Emitter::new().emit_cached_to(&tree, &mut rec);
    assert_eq!(rec.0.len(), 1);
    assert!(rec.0[0].contains("tl: [1.0, 1.0, 1.0, 1.0]") && rec.0[0].contains("tr: [0.0, 0.0, 0.0, 1.0]"), "{}", rec.0[0]);
    Emitter::new().emit(&tree, &mut Scene::new(), EmitOptions { strict: true });
}

#[test]
#[should_panic(expected = "only Mixture, Additive and None exist")]
fn strict_emit_stops_at_a_blending_the_scene_lacks() {
    let mut tree = Tree::new();
    let root = tree.root();
    let b = tree.add(root, Kind::Box);
    tree.set_size(b, v2(30.0, 40.0));
    tree.set_blending(b, BlendingParameters { source: osu_ui::colour::BlendFactor::Zero, destination: osu_ui::colour::BlendFactor::SrcAlpha, ..BlendingParameters::MIXTURE });
    tree.update();
    Emitter::new().emit(&tree, &mut Scene::new(), EmitOptions { strict: true });
}

#[test]
fn blending_none_is_a_scene_blend_not_a_stop() {
    let mut tree = Tree::new();
    let root = tree.root();
    let b = tree.add(root, Kind::Box);
    tree.set_size(b, v2(30.0, 40.0));
    tree.set_blending(b, BlendingParameters::NONE);
    tree.update();
    Emitter::new().emit(&tree, &mut Scene::new(), EmitOptions { strict: true });
}

#[test]
fn masking_edge_effects_and_shear_are_drawn_not_approximated() {
    let mut tree = Tree::new();
    let root = tree.root();
    let c = tree.add(root, Kind::Container);
    tree.set_masking(c, true);
    tree.set_corner_radius(c, 8.0);
    tree.set_edge_effect(c, EdgeEffect { kind: EdgeEffectType::Shadow, radius: 4.0, ..EdgeEffect::default() });
    let b = tree.add(c, Kind::Box);
    tree.set_size(b, v2(30.0, 40.0));
    tree.set_shear(b, v2(0.3, 0.0));
    tree.update();
    let mut rec = common::Recorder::default();
    let stats = Emitter::new().emit_cached_to(&tree, &mut rec);
    assert_eq!((stats.masks, stats.edge_effects, stats.quads, stats.blend_approximated), (1, 1, 1, 0));
    assert_eq!(rec.0.len(), 3, "mask, quad, unmask: {:?}", rec.0);
    assert!(rec.0[0].starts_with("mask ") && rec.0[2] == "unmask");
}

#[test]
fn animated_layout_moves_children_over_the_layout_duration() {
    let mut tree = Tree::new();
    let root = tree.root();
    tree.set_size(root, v2(400.0, 400.0));
    let f = tree.add(root, Kind::FillFlow);
    tree.set_direction(f, FillDirection::Vertical);
    tree.set_size(f, v2(100.0, 200.0));
    tree.set_layout_duration(f, 200.0);
    let a = tree.add(f, Kind::Box);
    tree.set_size(a, v2(10.0, 30.0));
    let b = tree.add(f, Kind::Box);
    tree.set_size(b, v2(10.0, 30.0));
    tree.update();
    // the layout puts `b` at y = 30; it is a transform of 200 ms now, not a write
    assert_eq!(tree.node(b).position.y, 0.0);
    tree.set_clock_time(ClockId(0), 100.0);
    tree.update();
    let mid = tree.node(b).position.y;
    assert!(mid > 0.0 && mid < 30.0, "{mid}");
    tree.set_clock_time(ClockId(0), 300.0);
    tree.update();
    assert_eq!(tree.node(b).position.y, 30.0);
}

#[test]
fn dump_has_the_oracle_line_shape() {
    let mut tree = Tree::new();
    let root = tree.root();
    tree.set_size(root, v2(100.0, 100.0));
    let t = tree.add(root, Kind::Text);
    tree.set_text(t, "hi \"there\"");
    tree.update();
    let mut lines = Vec::new();
    dump::dump(&tree, root, &mut lines);
    assert_eq!(lines.len(), 2);
    assert!(lines[0].starts_with("{\"path\":\"0\",\"depth\":0,\"type\":\"Container\""), "{}", lines[0]);
    assert!(lines[1].contains("\"path\":\"0.0\"") && lines[1].contains("\"type\":\"SpriteText\"") && lines[1].contains("\"text\":\"hi \\\"there\\\"\""), "{}", lines[1]);
}

#[test]
fn blur_kernel_size_of_the_glow_sigma_is_21() {
    // PROVEN by the oracle's HUD dump (break arrows: GlowingDrawable inflates its quad by 21 px at sigma 10), osu.Framework Blur.KernelSize
    assert_eq!(osu_ui::tree::blur_kernel_size(10.0), 21);
    assert_eq!(osu_ui::tree::blur_kernel_size(0.0), 0);
}

#[test]
fn glowing_buffered_node_inflates_its_quad_and_draws_children_in_white() {
    let mut tree = Tree::new();
    let root = tree.root();
    tree.set_size(root, v2(400.0, 400.0));
    let c = tree.add(root, Kind::Container);
    tree.set_position(c, v2(100.0, 100.0));
    tree.set_size(c, v2(50.0, 20.0));
    tree.set_buffered(c, Some(Buffered { blur_sigma: v2(10.0, 10.0), glow: true, ..Default::default() }));
    let child = tree.add(c, Kind::Box);
    tree.set_size(child, v2(10.0, 10.0));
    tree.set_colour(c, ColourInfo::from_color4(Color4::new(1.0, 0.0, 0.0, 1.0)));
    tree.update();
    let q = tree.screen_space_draw_quad(c);
    assert!((q.tl.x - 79.0).abs() < 1e-3 && (q.tl.y - 79.0).abs() < 1e-3, "tl {:?}", q.tl);
    assert!((q.br.x - 171.0).abs() < 1e-3 && (q.br.y - 141.0).abs() < 1e-3, "br {:?}", q.br);
    // BufferedContainer.DrawColourInfo is white: the children do not inherit the container's colour
    let ci = tree.draw_colour_info(child);
    assert_eq!(ci.colour, ColourInfo::WHITE);
}

/// `UpdateSubTreeMasking() => false` (`ScreenFooter`): nothing below the node is ever evaluated, even when a descendant is invalidated on its own.
#[test]
fn skipped_masking_subtree_is_never_masked_away() {
    let mut tree = Tree::new();
    let root = tree.root();
    tree.set_size(root, v2(400.0, 400.0));
    let top = tree.add(root, Kind::Container);
    tree.set_skip_masking(top, true);
    let row = tree.add(top, Kind::Container);
    tree.set_masking(row, true);
    tree.set_position(row, v2(1000.0, 1000.0));
    tree.set_size(row, v2(100.0, 20.0));
    let b = tree.add(row, Kind::Box);
    tree.set_size(b, v2(10.0, 10.0));
    tree.update();
    tree.set_alpha(row, 0.0);
    tree.update();
    tree.set_alpha(row, 1.0);
    tree.update();
    assert!(!tree.is_masked_away(top) && !tree.is_masked_away(row), "far outside the screen, yet never evaluated");
    assert!(tree.is_updated(b));
}

/// The menu flow can cross the edge while the logo facade is still moving.
#[test]
fn masking_uses_the_last_layout_of_a_frame() {
    let mut tree = Tree::new();
    let root = tree.root();
    tree.set_size(root, v2(400.0, 200.0));
    let button = tree.add(root, Kind::Container);
    tree.set_masking(button, true);
    tree.set_size(button, v2(100.0, 40.0));
    let child = tree.add(button, Kind::Box);
    tree.update();
    tree.transform_to(child, Member::Alpha, Value::F32(0.5), 100.0, Easing::None);
    tree.set_clock_time(ClockId(0), 40.0);
    tree.set_position(button, v2(405.0, 0.0));
    tree.update_layout();
    assert!(tree.is_updated(child), "a provisional position cannot suspend the child");
    tree.set_position(button, v2(381.0, 0.0));
    tree.update_layout();
    tree.update_masking();
    assert!(!tree.is_masked_away(button));
    tree.set_clock_time(ClockId(0), 50.0);
    tree.set_position(button, v2(410.0, 0.0));
    tree.update();
    assert!((tree.node(child).alpha - 0.75).abs() < 1e-6);
    assert!(tree.is_masked_away(button));
    tree.set_clock_time(ClockId(0), 60.0);
    tree.update();
    assert!((tree.node(child).alpha - 0.75).abs() < 1e-6, "a fully hidden button freezes next frame");
}

/// The masking flag of a composite that was not present when the pass reached it is recomputed once it becomes present, and a masking
/// ancestor that grows reaches children whose own geometry did not change (`UpdateSubTreeMasking` compares every child's `lastMaskingBounds`
/// each frame); the child's own children update again.
#[test]
fn masked_away_flag_follows_a_growing_masking_ancestor() {
    let mut tree = Tree::new();
    let root = tree.root();
    tree.set_size(root, v2(400.0, 400.0));
    let top = tree.add(root, Kind::Container);
    tree.set_alpha(top, 0.0);
    let menu = tree.add(top, Kind::Container);
    tree.set_masking(menu, true);
    tree.set_size(menu, v2(100.0, 0.0));
    let mid = tree.add(menu, Kind::Container);
    let row = tree.add(mid, Kind::Container);
    tree.set_masking(row, true);
    tree.set_position(row, v2(0.0, 10.0));
    tree.set_size(row, v2(100.0, 20.0));
    let b = tree.add(row, Kind::Box);
    tree.set_size(b, v2(10.0, 10.0));
    tree.update();
    tree.update();
    // the menu grows while `top` is not present; then `top` fades in
    tree.set_height(menu, 50.0);
    tree.update();
    tree.set_alpha(top, 1.0);
    tree.update();
    assert!(!tree.is_masked_away(row), "the row is inside the grown menu");
    tree.transform_to(b, Member::Alpha, Value::F32(0.5), 100.0, Easing::None);
    tree.update();
    assert!(tree.is_updated(b));
    tree.set_height(menu, 0.0);
    tree.update();
    assert!(tree.is_masked_away(row), "and masked away again when the menu shrinks");
}

#[test]
fn stationary_pointer_refreshes_on_hover_and_focus_changes() {
    let mut tree = Tree::new();
    let root = tree.root();
    tree.set_size(root, v2(200.0, 100.0));
    let first = tree.add(root, Kind::Box);
    let second = tree.add(root, Kind::Box);
    let props = InputProps {
        handle_positional_input: true,
        handle_non_positional_input: true,
        accepts_focus: true,
        ..InputProps::DEFAULT
    };
    for id in [first, second] {
        tree.set_size(id, v2(30.0, 30.0));
        tree.set_input(id, props);
    }
    tree.set_x(second, 60.0);
    tree.update();

    let events = std::rc::Rc::new(std::cell::RefCell::new(Vec::new()));
    let mut input = InputManager::new();
    for id in [first, second] {
        let events = events.clone();
        input.set_handler(id, Box::new(move |_, _, e| {
            events.borrow_mut().push((id, e.kind.name()));
            true
        }));
    }

    input.update(&mut tree, 1.0, &[Input::MouseMove(v2(15.0, 15.0))]);
    events.borrow_mut().clear();
    input.update(&mut tree, 2.0, &[]);
    assert!(events.borrow().is_empty());
    assert_eq!(input.hovered(), [first]);
    assert_eq!(input.focused(), None);

    tree.set_x(second, 0.0);
    tree.set_input(second, InputProps { requests_focus: true, ..props });
    tree.update();
    input.update(&mut tree, 3.0, &[]);
    assert_eq!(*events.borrow(), [(second, "Hover"), (first, "HoverLost"), (second, "Focus")]);
    assert_eq!(input.focused(), Some(second));

    let active = std::rc::Rc::new(std::cell::Cell::new(true));
    let hit = tree.register_hit_fn({
        let active = active.clone();
        move |_, _, _| active.get()
    });
    tree.set_hit_test(second, HitTest::Custom(hit));
    input.update(&mut tree, 4.0, &[]);
    events.borrow_mut().clear();
    active.set(false);
    input.update(&mut tree, 5.0, &[]);
    assert_eq!(*events.borrow(), [(first, "Hover"), (second, "HoverLost")]);

    tree.remove(second);
    input.update(&mut tree, 6.0, &[]);
    assert_eq!(input.focused(), None);
    assert_eq!(input.hovered(), [first]);
}

#[test]
fn stationary_pointer_refreshes_when_a_delegated_target_is_attached() {
    let mut tree = Tree::new();
    let root = tree.root();
    tree.set_size(root, v2(200.0, 100.0));
    let parent = tree.add(root, Kind::Container);
    tree.set_x(parent, 60.0);
    let target = tree.new_detached(Kind::Box);
    tree.set_size(target, v2(30.0, 30.0));
    let delegate = tree.add(root, Kind::Box);
    tree.set_input(delegate, InputProps { handle_positional_input: true, ..InputProps::DEFAULT });
    tree.set_hit_test(delegate, HitTest::Delegate(target));
    tree.update();

    let mut input = InputManager::new();
    input.update(&mut tree, 1.0, &[Input::MouseMove(v2(65.0, 15.0))]);
    assert!(input.hovered().is_empty());

    tree.attach(parent, target);
    // An attached delegate target changes coordinates even before its parent checks child lifetime.
    assert!(tree.receive_positional_input_at(delegate, v2(65.0, 15.0)));
    input.update(&mut tree, 2.0, &[]);
    assert_eq!(input.hovered(), [delegate]);

    tree.set_padding(parent, MarginPadding { left: 40.0, ..MarginPadding::ZERO });
    input.update(&mut tree, 3.0, &[]);
    assert!(input.hovered().is_empty(), "the target moved while it was outside the alive list");

    tree.set_padding(parent, MarginPadding::ZERO);
    input.update(&mut tree, 4.0, &[]);
    assert_eq!(input.hovered(), [delegate]);

    tree.detach(target);
    input.update(&mut tree, 5.0, &[]);
    assert!(input.hovered().is_empty());
}

/// framework: `UserInputManager.HandleHoverEvents => Host.Window?.CursorInWindow.Value` and
/// `InputManager.updateHoverEvents` (new drawables are not hovered while the cursor is out of the window; previously
/// hovered ones lose hover). Before the first mouse move the cursor counts as in the window at the origin, as the
/// framework's `MouseState` starts valid (the framework fixtures hover their container at t=0 with no move).
#[test]
fn cursor_leaving_the_window_clears_hover() {
    let mut tree = Tree::new();
    let root = tree.root();
    tree.set_size(root, v2(200.0, 100.0));
    let button = tree.add(root, Kind::Box);
    tree.set_size(button, v2(30.0, 30.0));
    tree.set_input(button, InputProps { handle_positional_input: true, ..InputProps::DEFAULT });
    tree.update();

    let events = std::rc::Rc::new(std::cell::RefCell::new(Vec::new()));
    let mut input = InputManager::new();
    let recorded = events.clone();
    input.set_handler(button, Box::new(move |_, _, e| {
        recorded.borrow_mut().push(e.kind.name());
        true
    }));

    // no mouse move yet: the button under the origin is hovered, as in the framework (valid position at the origin)
    input.update(&mut tree, 1.0, &[]);
    assert_eq!(input.hovered(), [button], "hovered before the first mouse move");
    assert_eq!(*events.borrow(), ["Hover"]);
    events.borrow_mut().clear();

    input.update(&mut tree, 2.0, &[Input::MouseMove(v2(15.0, 15.0))]);
    assert_eq!(input.hovered(), [button]);
    assert!(tree.node(button).input.is_hovered);
    events.borrow_mut().clear();

    // the cursor leaves the window: hover is lost at once and stays lost
    input.update(&mut tree, 3.0, &[Input::CursorLeft]);
    assert!(input.hovered().is_empty(), "still hovered after CursorLeft: {:?}", input.hovered());
    assert!(!input.state.mouse_position_valid);
    assert!(!input.state.cursor_in_window);
    assert!(!tree.node(button).input.is_hovered);
    assert_eq!(*events.borrow(), ["HoverLost"]);
    events.borrow_mut().clear();
    input.update(&mut tree, 4.0, &[]);
    assert!(input.hovered().is_empty());
    assert!(events.borrow().is_empty(), "hover rebuilt at the last position after CursorLeft: {:?}", events.borrow());

    // coming back re-hovers
    input.update(&mut tree, 5.0, &[Input::MouseMove(v2(15.0, 15.0))]);
    assert_eq!(input.hovered(), [button]);
    assert_eq!(*events.borrow(), ["MouseMove", "Hover"]);
}

/// A tree that is done with is freed a part at a time, everything its nodes and transforms hold with it.
#[test]
fn a_tree_can_be_freed_in_parts() {
    let mut tree = Tree::new();
    let nodes: Vec<_> = (0..149).map(|_| tree.add(tree.root(), Kind::Box)).collect(); // 150 with the root
    for node in nodes { tree.apply_op(node, Op::FadeTo { alpha: 0.0, duration: 1000.0, easing: Easing::None }); }
    tree.update();
    assert_eq!([(); 4].map(|()| tree.free_some(64)), [true, true, false, false]);
}
