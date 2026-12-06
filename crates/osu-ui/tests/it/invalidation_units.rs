//! Targeted checks of the invalidation caches that the random test does not reach: depth changes, a second clock, emitting
//! without an update in between, a hidden subtree coming back, a parent changing under a gradient colour.

use crate::common;

use osu_render::Scene;
use osu_ui::*;

fn boxed(tree: &mut Tree, parent: NodeId, x: f32) -> NodeId {
    let b = tree.add(parent, Kind::Box);
    tree.set_size(b, v2(10.0, 10.0));
    tree.set_position(b, v2(x, 0.0));
    b
}

#[test]
fn depth_change_reorders_the_walk_and_keeps_the_caches() {
    let mut tree = Tree::new();
    let root = tree.root();
    let a = boxed(&mut tree, root, 0.0);
    let _b = boxed(&mut tree, root, 20.0);
    tree.update();
    common::assert_caches_and_emit(&tree, "before");
    tree.change_child_depth(a, -1.0);
    tree.update();
    common::assert_caches_and_emit(&tree, "after");
    let mut rec = common::Recorder::default();
    Emitter::new().emit_cached_to(&tree, &mut rec);
    assert!(rec.0[0].contains("tl: [20.0, 0.0]"), "the box at x = 20 draws first now: {:?}", rec.0);
}

#[test]
fn emit_without_update_still_draws_the_current_properties() {
    let mut tree = Tree::new();
    let root = tree.root();
    let a = boxed(&mut tree, root, 0.0);
    tree.update();
    assert!(tree.is_refreshed());
    tree.set_position(a, v2(100.0, 0.0));
    assert!(!tree.is_refreshed(), "a setter leaves a refresh pending");
    let mut scene = Scene::new();
    let stats = Emitter::new().emit(&tree, &mut scene, EmitOptions::default());
    assert_eq!((stats.quads, scene.len()), (1, 1));
    // the fallback computes from the properties: the same commands as after a refresh
    let (mut slow, mut fast) = (common::Recorder::default(), common::Recorder::default());
    Emitter::new().emit_reference_to(&tree, &mut slow, EmitOptions::default());
    tree.refresh();
    Emitter::new().emit_cached_to(&tree, &mut fast);
    assert_eq!(slow.0, fast.0);
    assert!(slow.0[0].contains("tl: [100.0, 0.0]"), "{:?}", slow.0);
}

#[test]
fn a_second_clock_with_lifetimes_keeps_the_caches() {
    let mut tree = Tree::new();
    let root = tree.root();
    let clock = tree.add_clock(0.0);
    let holder = tree.add(root, Kind::Container);
    tree.set_clock(holder, Some(clock));
    let a = boxed(&mut tree, holder, 0.0);
    tree.set_lifetime(a, 100.0, 200.0);
    let b = boxed(&mut tree, holder, 30.0);
    tree.apply_op(b, Op::MoveTo { position: v2(90.0, 0.0), duration: 100.0, easing: Easing::None });
    for t in [0.0, 50.0, 120.0, 150.0, 230.0, 10.0, 130.0] {
        tree.set_clock_time(clock, t);
        tree.update();
        common::assert_caches_and_emit(&tree, &format!("t={t}"));
    }
    // `a` was removed when the second clock passed its end (230), and does not come back when the clock goes back
    let mut rec = common::Recorder::default();
    Emitter::new().emit_cached_to(&tree, &mut rec);
    assert_eq!(rec.0.len(), 1, "{:?}", rec.0);
}

#[test]
fn a_hidden_subtree_comes_back_with_fresh_geometry() {
    let mut tree = Tree::new();
    let root = tree.root();
    let group = tree.add(root, Kind::Container);
    let a = boxed(&mut tree, group, 0.0);
    tree.set_alpha(group, 0.0);
    tree.update();
    // everything below moves while it is hidden
    tree.set_position(group, v2(50.0, 50.0));
    tree.set_position(a, v2(7.0, 0.0));
    tree.set_rotation(group, 30.0);
    tree.update();
    tree.set_alpha(group, 1.0);
    tree.update();
    common::assert_caches_and_emit(&tree, "back");
    let mut rec = common::Recorder::default();
    Emitter::new().emit_cached_to(&tree, &mut rec);
    assert_eq!(rec.0.len(), 1);
}

#[test]
fn a_gradient_parent_follows_its_children_moving() {
    let mut tree = Tree::new();
    let root = tree.root();
    tree.set_size(root, v2(100.0, 100.0));
    let group = tree.add(root, Kind::Container);
    tree.set_size(group, v2(100.0, 100.0));
    tree.set_colour(group, ColourInfo::gradient_horizontal(SrgbColour(Color4::WHITE), SrgbColour(Color4::BLACK)));
    let a = boxed(&mut tree, group, 0.0);
    tree.update();
    common::assert_caches_and_emit(&tree, "start");
    tree.set_position(a, v2(80.0, 0.0));
    tree.update();
    common::assert_caches_and_emit(&tree, "moved");
    tree.set_size(group, v2(50.0, 100.0));
    tree.update();
    common::assert_caches_and_emit(&tree, "parent resized");
}

#[test]
fn an_idle_tree_has_no_work_and_a_frame_changes_nothing() {
    let mut tree = Tree::new();
    let root = tree.root();
    for i in 0..50 {
        boxed(&mut tree, root, i as f32);
    }
    tree.update();
    let mut first = common::Recorder::default();
    Emitter::new().emit_cached_to(&tree, &mut first);
    for t in 1..10 {
        tree.set_clock_time(ClockId(0), t as f64 * 16.0);
        tree.update();
        assert!(tree.is_refreshed());
    }
    let mut again = common::Recorder::default();
    Emitter::new().emit_cached_to(&tree, &mut again);
    assert_eq!(first.0, again.0);
}
