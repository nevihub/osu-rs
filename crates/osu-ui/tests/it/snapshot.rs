//! `Tree::snapshot_subtree` / `restore_subtree`: a subtree that was moved by transforms and by setters goes back to what it was.

use osu_ui::*;

fn dump_of(tree: &Tree, root: NodeId) -> Vec<String> {
    let mut lines = Vec::new();
    osu_ui::dump::dump(tree, root, &mut lines);
    lines
}

fn build(tree: &mut Tree) -> (NodeId, NodeId, NodeId, NodeId) {
    let root = tree.root();
    let top = tree.add(root, Kind::Container);
    tree.set_size(top, v2(100.0, 100.0));
    let b = tree.add(top, Kind::Box);
    tree.set_size(b, v2(10.0, 10.0));
    let arc = tree.add(top, Kind::CircularProgress);
    tree.set_size(arc, v2(20.0, 20.0));
    tree.set_progress(arc, 0.25);
    let late = tree.add(top, Kind::Container);
    (top, b, arc, late)
}

#[test]
fn restore_returns_values_and_clears_transforms() {
    let mut tree = Tree::new();
    let (top, b, arc, _) = build(&mut tree);
    tree.update();
    let before = dump_of(&tree, top);
    let snap = tree.snapshot_subtree(top);
    assert_eq!(snap.len(), 4);

    tree.set_position(b, v2(5.0, 6.0));
    tree.set_alpha(b, 0.3);
    tree.set_rotation(b, 40.0);
    tree.set_colour(b, ColourInfo::from_color4(Color4::new(1.0, 0.0, 0.0, 1.0)));
    tree.set_progress(arc, 0.9);
    tree.set_inner_radius(arc, 0.5);
    tree.set_lifetime(b, 10.0, 20.0);
    tree.apply_op(b, Op::MoveTo { position: v2(50.0, 50.0), duration: 100.0, easing: Easing::None });
    tree.apply_op(top, Op::FadeTo { alpha: 0.5, duration: 100.0, easing: Easing::None });
    tree.update();
    assert_ne!(dump_of(&tree, top), before);

    tree.restore_subtree(&snap);
    assert!(tree.node(b).trackers.iter().all(|t| t.transforms.is_empty()), "the transforms are gone");
    tree.update();
    assert_eq!(dump_of(&tree, top), before);
    assert_eq!(tree.node(b).lifetime_start, f64::MIN);
    assert_eq!(tree.node(arc).circular.as_deref().expect("arc").progress, 0.25);
}

#[test]
fn restore_leaves_nodes_added_after_the_snapshot_alone() {
    let mut tree = Tree::new();
    let (top, _, _, late) = build(&mut tree);
    tree.update();
    let snap = tree.snapshot_subtree(top);
    let extra = tree.add(late, Kind::Box);
    tree.set_alpha(extra, 0.5);
    tree.restore_subtree(&snap);
    assert_eq!(tree.node(extra).alpha, 0.5);
}

#[test]
fn restore_is_repeatable_and_keeps_the_caches_consistent() {
    let mut tree = Tree::new();
    let (top, b, _, _) = build(&mut tree);
    tree.update();
    let snap = tree.snapshot_subtree(top);
    for k in 0..3 {
        tree.set_position(b, v2(k as f32, 1.0));
        tree.apply_op(b, Op::FadeTo { alpha: 0.1, duration: 50.0, easing: Easing::None });
        tree.update();
        tree.restore_subtree(&snap);
        tree.update();
        tree.check_caches().expect("caches after restore");
        assert_eq!(tree.node(b).position, Vec2::ZERO);
        assert_eq!(tree.node(b).alpha, 1.0);
    }
}
