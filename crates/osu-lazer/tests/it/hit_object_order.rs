//! The draw order of the hit object container: lazer: osu.Game/Rulesets/UI/HitObjectContainer.cs `HitObjectContainer.Compare`
//! (`yObj.StartTime.CompareTo(xObj.StartTime)`, then `CompositeDrawable.CompareReverseChildID`). The list is drawn first to last, so an
//! earlier object is later in the list (in front), and of two objects on one time the one added first is in front.
//! The drawables are built in code, with no map file or asset. STRONG (read in the source at the commit of `reference/upstream.lock`).

use osu_lazer::hit_object_order::{compare, HitObjectOrder};
use osu_ui::*;
use std::cmp::Ordering;

/// A container with objects `(name, start time)` added in the given order (as the lifetime manager adds them); returns their names
/// in draw order, first drawn first.
fn draw_order(objects: &[(&'static str, f64)]) -> Vec<&'static str> {
    let mut tree = Tree::new();
    let root = tree.root();
    let container = tree.add(root, Kind::Container);
    let mut order = HitObjectOrder::new(container);
    let mut names = Vec::new();
    for (name, start) in objects {
        let n = tree.add(container, Kind::Container);
        tree.set_type_name(n, name);
        names.push((n, *name));
        order.added(&mut tree, n, *start);
    }
    tree.node(container).children.iter().map(|c| names.iter().find(|(n, _)| n == c).expect("a child we added").1).collect()
}

#[test]
fn compare_puts_earlier_objects_last_and_reverses_child_ids_on_a_tie() {
    assert_eq!(compare(1000.0, 1, 2000.0, 2), Ordering::Greater, "x starts earlier: after y");
    assert_eq!(compare(2000.0, 1, 1000.0, 2), Ordering::Less);
    assert_eq!(compare(1000.0, 1, 1000.0, 2), Ordering::Greater, "a tie: the lower child id comes later in the list");
    assert_eq!(compare(1000.0, 2, 1000.0, 1), Ordering::Less);
    assert_eq!(compare(1000.0, 5, 1000.0, 5), Ordering::Equal);
}

#[test]
fn two_circles_on_one_time_the_one_added_first_is_drawn_in_front() {
    // `CompareReverseChildID`: the later child id is first in the list, so drawn behind
    assert_eq!(draw_order(&[("A", 1000.0), ("B", 1000.0)]), ["B", "A"]);
    assert_eq!(draw_order(&[("B", 1000.0), ("A", 1000.0)]), ["A", "B"]);
}

#[test]
fn three_stacked_circles_on_one_time_are_drawn_last_added_first() {
    assert_eq!(draw_order(&[("A", 500.0), ("B", 500.0), ("C", 500.0)]), ["C", "B", "A"]);
}

#[test]
fn objects_on_other_times_keep_the_start_time_order_around_a_tie() {
    // start time first (later starts behind), the child id only breaks the tie: D starts later than the tied pair, E earlier
    assert_eq!(draw_order(&[("A", 500.0), ("B", 500.0), ("E", 200.0), ("D", 900.0)]), ["D", "B", "A", "E"]);
    // an object added late that starts in the middle of the earlier ones is inserted by its time, not appended
    assert_eq!(draw_order(&[("A", 100.0), ("C", 300.0), ("B", 200.0)]), ["C", "B", "A"]);
}

#[test]
fn a_slider_and_a_circle_on_one_time_follow_the_same_rule() {
    // lazer compares hit objects, not their kind: the slider added first is in front of the circle added second, and the other way round
    assert_eq!(draw_order(&[("DrawableSlider", 1500.0), ("DrawableHitCircle", 1500.0)]), ["DrawableHitCircle", "DrawableSlider"]);
    assert_eq!(draw_order(&[("DrawableHitCircle", 1500.0), ("DrawableSlider", 1500.0)]), ["DrawableSlider", "DrawableHitCircle"]);
}

#[test]
fn a_removed_drawable_leaves_the_order_and_a_reused_node_id_counts_once() {
    let mut tree = Tree::new();
    let root = tree.root();
    let container = tree.add(root, Kind::Container);
    let mut order = HitObjectOrder::new(container);
    let a = tree.add(container, Kind::Container);
    order.added(&mut tree, a, 100.0);
    let b = tree.add(container, Kind::Container);
    order.added(&mut tree, b, 100.0);
    tree.remove(a);
    let c = tree.add(container, Kind::Container);
    order.added(&mut tree, c, 100.0);
    let kids = tree.node(container).children.clone();
    assert!(kids.len() == 2 && kids.contains(&b) && kids.contains(&c) && kids[0] == c, "the newest of the tie is behind: {kids:?}");
}
