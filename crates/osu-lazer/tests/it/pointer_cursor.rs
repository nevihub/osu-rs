//! The menu cursor is drawn where the pointer is, also while the toolbar pushes the screen down: the node that follows the pointer
//! has its top-left on the pointer and is the node the input manager hovers there (a release build drew it one toolbar height low,
//! so a button had to be clicked below the drawn cursor).
//!
//! framework: CompositeDrawable.ChildOffset (a child's position counts from the parent's padded corner)

use osu_lazer::screen_fx::{self, ScreenLayout};
use osu_lazer::song_select::host::scaling_content;
use osu_ui::*;

fn follows_the_pointer(window: Vec2, top_inset: f32, shift_px: f32) {
    screen_fx::set_layout(ScreenLayout { top_inset, shift_px, grey: 1.0 });
    let mut tree = Tree::new();
    let mut input = InputManager::new();
    let root = tree.root();
    tree.set_size(root, window);
    let content = scaling_content(&mut tree, root);
    screen_fx::apply_layout(&mut tree, content);
    let cursor = tree.add(content, Kind::Container);
    tree.set_origin(cursor, Anchor::TOP_LEFT);
    tree.set_size(cursor, v2(20.0, 30.0));
    tree.set_input(cursor, InputProps { handle_positional_input: true, ..InputProps::DEFAULT });
    tree.update();
    for pointer in [v2(300.0, 200.0), v2(960.0, 540.0), v2(window.x - 60.0, window.y - 60.0)] {
        tree.set_position(cursor, screen_fx::child_position_at(&tree, content, pointer));
        tree.update();
        let tip = tree.to_screen_space(cursor, Vec2::ZERO);
        assert!((tip.x - pointer.x).abs() < 0.01 && (tip.y - pointer.y).abs() < 0.01, "cursor top-left {tip:?} is not at the pointer {pointer:?} (inset {top_inset}, shift {shift_px})");
        // the node drawn under the pointer is the one the input manager hovers there
        input.update(&mut tree, 0.0, &[Input::MouseMove(pointer + v2(1.0, 1.0))]);
        assert!(tree.contains(cursor, pointer + v2(1.0, 1.0)), "the cursor node is not under the pointer");
    }
    screen_fx::set_layout(ScreenLayout::default());
}

#[test]
fn cursor_is_at_the_pointer_without_the_toolbar() {
    follows_the_pointer(v2(1920.0, 1080.0), 0.0, 0.0);
}

#[test]
fn cursor_is_at_the_pointer_under_the_toolbar() {
    // lazer's toolbar is 40 units high: 56 px at 1920x1080
    follows_the_pointer(v2(1920.0, 1080.0), 40.0, 0.0);
    follows_the_pointer(v2(1366.0, 768.0), 40.0, 0.0);
}

#[test]
fn cursor_is_at_the_pointer_with_a_side_overlay_open() {
    follows_the_pointer(v2(1920.0, 1080.0), 40.0, 120.0);
}
