//! Unit tests for the framework behaviour the playfield port added to `osu-ui`: the `Path` drawable (vertex bounds as
//! `osu.Framework.Graphics.Lines.Path`), the load state a node reports until `UpdateSubTree` reached it (`ever_alive`,
//! `dump::lifetime_state`) and `Tree::slot_count`.

use osu_ui::dump::lifetime_state;
use osu_ui::*;

#[test]
fn path_vertex_bounds_always_include_the_origin() {
    let mut tree = Tree::new();
    let root = tree.root();
    let p = tree.add(root, Kind::Path);
    // an empty path has an empty box
    assert!(tree.path(p).is_none());
    tree.set_path_radius(p, 10.0);
    tree.set_path_vertices(p, &[]);
    let b = tree.path(p).expect("state").vertex_bounds();
    assert_eq!((b.x, b.y, b.w, b.h), (0.0, 0.0, 0.0, 0.0));
    // vertices that are all right of and below the origin still reach back to it (the radius only widens the far sides)
    tree.set_path_vertices(p, &[v2(100.0, 50.0), v2(120.0, 80.0)]);
    let b = tree.path(p).expect("state").vertex_bounds();
    assert_eq!((b.x, b.y), (0.0, 0.0));
    assert_eq!((b.w, b.h), (130.0, 90.0));
    // vertices to the left of the origin move the corner: the radius widens that side, too
    tree.set_path_vertices(p, &[v2(-30.0, 5.0)]);
    let b = tree.path(p).expect("state").vertex_bounds();
    assert_eq!((b.x, b.y, b.w, b.h), (-40.0, -5.0, 40.0, 20.0));
    // Path.PositionInBoundingBox(Vector2.Zero) is minus the top left corner
    let pos = tree.path(p).expect("state").position_in_bounding_box(v2(0.0, 0.0));
    assert_eq!((pos.x, pos.y), (40.0, 5.0));
}

#[test]
fn path_range_and_colours_invalidate_only_on_change() {
    let mut tree = Tree::new();
    let root = tree.root();
    let p = tree.add(root, Kind::Path);
    tree.set_path_range(p, 0.25, 0.75);
    assert_eq!(tree.path(p).expect("state").range, [0.25, 0.75]);
    tree.set_path_range(p, 0.25, 0.75);
    assert_eq!(tree.path(p).expect("state").range, [0.25, 0.75]);
    tree.set_path_colours(p, Color4::WHITE, Color4::WHITE, 0.2);
    assert_eq!(tree.path(p).expect("state").border_portion, 0.2);
}

#[test]
fn a_node_is_ready_until_its_lifetime_has_begun() {
    let mut tree = Tree::new();
    tree.set_clock_time(ClockId(0), 0.0);
    let root = tree.root();
    let parent = tree.add(root, Kind::Container);
    tree.set_lifetime(parent, 100.0, 200.0);
    let child = tree.add(parent, Kind::Container);
    tree.update();
    // never alive: loaded but not updated yet, and so is everything under it (the child's own lifetime is unbounded, so it counts as alive)
    assert_eq!(lifetime_state(&tree, parent), ("Ready", false));
    assert_eq!(lifetime_state(&tree, child), ("Ready", true));
    assert!(!tree.node(parent).ever_alive);
    tree.set_clock_time(ClockId(0), 150.0);
    tree.update();
    assert_eq!(lifetime_state(&tree, parent), ("Loaded", true));
    assert_eq!(lifetime_state(&tree, child), ("Loaded", true));
    assert!(tree.node(parent).ever_alive);
}

#[test]
fn slot_count_covers_every_node_id() {
    let mut tree = Tree::new();
    let root = tree.root();
    let a = tree.add(root, Kind::Container);
    let b = tree.add(a, Kind::Container);
    assert!(tree.slot_count() >= tree.node_count());
    assert!(tree.slot_count() > b.0 as usize);
    for i in 0..tree.slot_count() as u32 {
        let _ = tree.node(NodeId(i));
    }
}

#[test]
fn a_texture_over_a_registered_picture_keeps_its_size_and_names() {
    let image = osu_render::register_ui_image(vec![255; 4 * 4 * 6], 4, 6).expect("a small picture registers");
    let t = Texture::from_image("FontAwesome-Solid/angle-right", "fonts", image, 40, 60, 100.0);
    // the size is the glyph's pixel size, not the registered picture's (a font page holds many glyphs)
    assert_eq!((t.width(), t.height()), (40, 60));
    assert_eq!(t.image(), image);
}
