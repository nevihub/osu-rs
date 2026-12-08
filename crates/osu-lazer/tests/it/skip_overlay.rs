//! The on-screen Skip button (`SkipOverlay`): it hides a second after it loads, a pointer move shows it again, a pointer over its strip keeps it
//! shown, and a click on the strip is a press of the button while the play is before its skippable period ends.
//!
//! lazer: osu.Game/Screens/Play/SkipOverlay.cs SkipOverlay.OnMouseMove, FadeContainer.TriggerShow. The overlay's tree against the oracle's is
//! `hud_pixels::skip_overlay_matches_oracle_while_it_fades`.

use osu_lazer::hud::skip::SkipOverlay;
use osu_ui::*;

struct Rig {
    tree: Tree,
    skip: SkipOverlay,
    clock: ClockId,
    now: f64,
    cursor: Vec2,
}

impl Rig {
    /// A 1920x1080 window; the first object's lead is at 10 s, so the skippable period (and the button) runs to 9 s.
    fn new() -> Rig {
        let mut tree = Tree::new();
        let root = tree.root();
        tree.set_size(root, v2(1920.0, 1080.0));
        let clock = tree.add_clock(0.0);
        let mut circulars = Vec::new();
        let skip = SkipOverlay::add(&mut tree, root, 10_000.0, 0.0, 0.0, clock, &mut circulars).expect("there is time to skip");
        let mut rig = Rig { tree, skip, clock, now: 0.0, cursor: v2(0.0, 0.0) };
        rig.run(0.0);
        rig
    }

    /// Frames of 16 ms up to `to` with the cursor where it is.
    fn run(&mut self, to: f64) {
        loop {
            self.now = (self.now + 16.0).min(to.max(self.now));
            self.tree.set_clock_time(self.clock, self.now);
            self.skip.pre_update(&mut self.tree, self.now, 16.0, self.cursor);
            self.tree.update();
            self.skip.post_update(&mut self.tree);
            if self.now >= to {
                break;
            }
        }
    }

    fn alpha(&self) -> f32 {
        let button_container = self.tree.node(self.skip.root).children[0];
        let fading = self.tree.node(button_container).children[0];
        self.tree.node(fading).alpha
    }

    fn strip(&self) -> Vec2 {
        v2(960.0, 756.0)
    }
}

#[test]
fn it_hides_after_a_second_and_a_pointer_move_shows_it_again() {
    let mut r = Rig::new();
    r.run(500.0);
    assert!(r.alpha() > 0.99, "shown when it loads: {}", r.alpha());
    r.run(3000.0);
    assert!(r.alpha() < 0.05, "faded out after its second: {}", r.alpha());
    // the pointer moves (far from the strip): it comes back, and goes again a second later
    r.cursor = v2(300.0, 200.0);
    r.run(3016.0 + 800.0);
    assert!(r.alpha() > 0.95, "shown by the move: {}", r.alpha());
    r.run(6000.0);
    assert!(r.alpha() < 0.05, "hidden again: {}", r.alpha());
}

#[test]
fn a_pointer_over_the_strip_keeps_it_shown() {
    let mut r = Rig::new();
    r.run(3000.0);
    r.cursor = r.strip();
    r.run(3016.0);
    r.cursor = r.strip() + v2(5.0, 0.0);
    r.run(6000.0);
    assert!(r.alpha() > 0.99, "hovered: {}", r.alpha());
}

#[test]
fn a_click_on_the_strip_presses_the_button_only_in_the_skip_period() {
    let mut r = Rig::new();
    r.run(100.0);
    assert!(r.skip.hit(&r.tree, r.strip()), "on the strip");
    assert!(!r.skip.hit(&r.tree, v2(960.0, 100.0)), "above it");
    // faded out: the container still takes the pointer (`FadeContainer.IsPresent`)
    r.run(3000.0);
    assert!(r.skip.hit(&r.tree, r.strip()));
    // past the skippable period (first object at 10 s minus 1 s of minimum skip time) the button is disabled
    r.run(9500.0);
    assert!(!r.skip.hit(&r.tree, r.strip()), "the period is over");
}
