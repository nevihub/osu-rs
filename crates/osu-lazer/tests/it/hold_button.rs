//! The HUD's hold-for-menu button: its ring fills clockwise from 12 o'clock with the hold's progress (`CircularProgress`, the framework's
//! shader), the icon grows, and the button shows only for a hold, a hover with "always show" on, or the fade by the pointer's distance.
//!
//! lazer: osu.Game/Screens/Play/HUD/HoldForMenuButton.cs. The button's tree and ring over a pointer approach, a hover, a hold and the confirm
//! animation are compared with an oracle run in `hold_oracle`; these are the quick checks of the rules.

use std::time::{Duration, Instant};

use osu_lazer::hud::hold::{HoldForMenuButton, HoldFrame};
use osu_render::{RenderConfig, Renderer, Scene};
use osu_ui::*;

const W: f32 = 240.0;
const H: f32 = 200.0;

fn build() -> (Tree, HoldForMenuButton) {
    let mut tree = Tree::new();
    let root = tree.root();
    tree.set_size(root, v2(W, H));
    let holder = tree.add(root, Kind::Container);
    tree.set_relative_size_axes(holder, Axes::BOTH);
    tree.set_width(holder, 1.0);
    tree.set_height(holder, 1.0);
    let flow = tree.add(holder, Kind::FillFlow);
    tree.set_anchor(flow, Anchor::BOTTOM_RIGHT);
    tree.set_origin(flow, Anchor::BOTTOM_RIGHT);
    tree.set_auto_size_axes(flow, Axes::BOTH);
    let mut circulars = Vec::new();
    let hold = HoldForMenuButton::add(&mut tree, flow, &mut circulars);
    for c in circulars {
        tree.set_corner_radius(c, 30.0);
    }
    tree.update();
    (tree, hold)
}

fn centre(hold: &HoldForMenuButton, tree: &Tree) -> Vec2 {
    let r = hold.rect(tree);
    v2(r[0] + r[2] / 2.0, r[1] + r[3] / 2.0)
}

#[test]
fn hidden_until_held_or_hovered_with_always_show() {
    let (mut tree, mut hold) = build();
    let t0 = Instant::now();
    let frame = HoldFrame { hold_delay: 200.0, ..Default::default() };
    hold.update(&mut tree, &frame, t0);
    assert_eq!(tree.node(hold.root).alpha, 0.0, "nothing held, always show off");
    // a hold shows the button whatever the setting
    hold.update(&mut tree, &HoldFrame { progress: 0.3, ..frame }, t0 + Duration::from_millis(16));
    assert_eq!(tree.node(hold.root).alpha, 1.0);
    hold.update(&mut tree, &frame, t0 + Duration::from_millis(32));
    assert_eq!(tree.node(hold.root).alpha, 0.0);
    // always show: far from the button it stays invisible, near it fades in, on it the text fades in too
    let far = HoldFrame { always_show: true, pointer: Some(v2(5.0, 5.0)), ..frame };
    hold.update(&mut tree, &far, t0 + Duration::from_millis(48));
    assert_eq!(tree.node(hold.root).alpha, 0.0, "the pointer is more than 100 units away");
    let c = centre(&hold, &tree);
    let near = HoldFrame { pointer: Some(c + v2(40.0, 0.0)), ..far };
    for i in 0..30 {
        hold.update(&mut tree, &near, t0 + Duration::from_millis(64 + i * 16));
    }
    let a = tree.node(hold.root).alpha;
    assert!(a > 0.5 && a < 1.0, "fades towards 1 - 40/100 = 0.6, got {a}");
    let over = HoldFrame { pointer: Some(c), ..far };
    hold.update(&mut tree, &over, t0 + Duration::from_millis(600));
    assert_eq!(tree.node(hold.root).alpha, 1.0, "hovered");
    // without always show the button takes no pointer: no hover, no hit
    assert!(!hold.hit(&tree, c, false));
    assert!(hold.hit(&tree, c, true));
}

#[test]
fn ring_fills_clockwise_from_the_top_with_the_progress() {
    let (mut tree, mut hold) = build();
    let frame = HoldFrame { progress: 0.5, hold_delay: 200.0, ..Default::default() };
    hold.update(&mut tree, &frame, Instant::now());
    tree.update();
    let cfg = RenderConfig { background: [0.0, 0.0, 0.0, 1.0], ..Default::default() };
    let _one_at_a_time = crate::pixel_lock();
    let Ok(mut renderer) = pollster::block_on(Renderer::new_offscreen(W as u32, H as u32, cfg)) else {
        skipped!("no usable GPU adapter");
        return;
    };
    let mut scene = Scene::new();
    let mut emitter = Emitter::new();
    emitter.emit(&tree, &mut scene, EmitOptions::default());
    renderer.render(&scene).expect("render");
    let img = renderer.read_pixels().expect("pixels");
    let r = hold.rect(&tree);
    let c = (r[0] + r[2] / 2.0, r[1] + r[3] / 2.0);
    // the ring is the outer 5 % of the 60 unit disc (the overlay circle is 0.9 of it): 28.5 units out from the centre
    let at = |dx: f32, dy: f32| {
        let p = img.get_pixel((c.0 + dx) as u32, (c.1 + dy) as u32).0;
        u32::from(p[0]) + u32::from(p[1]) + u32::from(p[2])
    };
    let ring = 28.5 * r[2] / 60.0;
    assert!(at(0.0, -ring) > 300, "12 o'clock is part of the half that is filled");
    assert!(at(ring, 0.0) > 300, "3 o'clock is filled at progress 0.5");
    assert!(at(-ring, 0.0) < at(ring, 0.0) / 2, "9 o'clock is not filled yet");
    assert!(at(4.0, ring) > 300 && at(-4.0, ring) < at(4.0, ring) / 2, "the fill stops at 6 o'clock: the right of it is filled, the left is not");
}
