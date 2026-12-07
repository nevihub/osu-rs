//! lazer's `IntroCircles` intro: the logo plays its own intro animation (`OsuLogo.PlayIntro`): rings, four lines, the word "welcome" and
//! four circles that grow into the logo's disc (`IntroSequence`), while the screen waits 2.9 s and enters the menu.
//!
//! lazer: osu.Game/Screens/Menu/IntroSequence.cs `IntroSequence` (the drawables and `Start`), OsuLogo.cs `OsuLogo.PlayIntro`,
//! IntroCircles.cs `IntroCircles.LogoArriving` (the screen around it: the welcome sample, the track after [`TRACK_START_DELAY`], the
//! menu after [`MENU_DELAY`]; see `osu-app::lazer_menu`)
//!
//! The sequence is a child of the logo (`OsuLogo` adds it as its first child, hidden), so [`play_intro`] adds it to the logo's node on the
//! first call; the main menu's logo has none until then (the oracle's main-menu dumps are pruned of it, `check/mm_subset.py`).

use crate::argon::pieces::{add_circle, update_circulars};
use crate::colour::{color4_bytes, from_hex};
use crate::text::init_osu_sprite_text;
use osu_ui::*;

const LOGO_SIZE: f32 = 460.0;
const LINE_OFFSET: f32 = 80.0;
const CIRCLE_OFFSET: f32 = 250.0;

/// `IntroCircles.TRACK_START_DELAY`
pub const TRACK_START_DELAY: f64 = 600.0;
/// `IntroCircles.delay_for_menu`: the menu is loaded this long after the intro started.
pub const MENU_DELAY: f64 = 2900.0;
/// `OsuLogo.PlayIntro` `length` and `fade`.
const PLAY_INTRO_LENGTH: f64 = 3150.0;
const PLAY_INTRO_FADE: f64 = 200.0;

/// The nodes of an `IntroSequence`.
#[derive(Clone)]
pub struct IntroSequence {
    pub root: NodeId,
    lines: [NodeId; 4],
    small_ring: Ring,
    medium_ring: Ring,
    big_ring: Ring,
    welcome_text: NodeId,
    background_fill: NodeId,
    foreground_fill: NodeId,
    purple: NodeId,
    blue: NodeId,
    yellow: NodeId,
    pink: NodeId,
    /// The `Circle`s and `CircularContainer`s whose corner radius follows their size (`CircularContainer.Update`).
    pub circulars: Vec<NodeId>,
    /// How many frames [`IntroSequence::update_circulars`] ran: the first one's reaches nothing (the sequence's children are updated from the
    /// frame after it became present; PROVEN by the oracle's `intro-circles` at t=0, where every circle still has radius 0).
    frames: std::rc::Rc<std::cell::Cell<u32>>,
}

#[derive(Clone, Copy)]
struct Ring {
    node: NodeId,
    foreground: NodeId,
}

/// `RelativeSizeAxes = Axes.Both` of a drawable that has no parent yet: the size is (1, 1) (the conversion divides by 1).
fn rel(tree: &mut Tree, n: NodeId) {
    tree.set_relative_size_axes(n, Axes::BOTH);
    tree.set_size(n, v2(1.0, 1.0));
}

fn centre(tree: &mut Tree, n: NodeId) {
    tree.set_anchor(n, Anchor::CENTRE);
    tree.set_origin(n, Anchor::CENTRE);
}

/// `Color4.White.Opacity(byte)`
fn white_opacity(a: u8) -> ColourInfo {
    ColourInfo::from_color4(color4_bytes(255, 255, 255, a))
}

/// `new Ring(ringColour, foregroundSize)`: a `Container<Circle>` of no size with the ring's circle and a black foreground.
fn ring(tree: &mut Tree, parent: NodeId, circulars: &mut Vec<NodeId>, colour: Color4, foreground_size: f32) -> Ring {
    let node = tree.add(parent, Kind::Container);
    tree.set_type_name(node, "Ring");
    centre(tree, node);
    let ring_circle = add_circle(tree, node, circulars);
    centre(tree, ring_circle);
    rel(tree, ring_circle);
    tree.set_scale(ring_circle, v2(0.98, 0.98));
    tree.set_colour(ring_circle, ColourInfo::from_color4(colour));
    let foreground = add_circle(tree, node, circulars);
    centre(tree, foreground);
    rel(tree, foreground);
    tree.set_size(foreground, v2(foreground_size, foreground_size));
    tree.set_colour(foreground, ColourInfo::from_color4(Color4::BLACK));
    Ring { node, foreground }
}

impl IntroSequence {
    /// `new IntroSequence()` loaded into `parent` (the logo): `RelativeSizeAxes = Both`, `Alpha = 0`, `Scale = 0.5`. It is the logo's first
    /// child (`intro` comes before `logoHoverContainer`).
    pub fn build(tree: &mut Tree, parent: NodeId) -> IntroSequence {
        let root = tree.add_with_depth(parent, Kind::Container, 1.0);
        tree.set_type_name(root, "IntroSequence");
        rel(tree, root);
        tree.set_alpha(root, 0.0);
        let mut circulars = Vec::new();

        // lines = new Container<Box> { Anchor/Origin = Centre, AutoSizeAxes = Both, ... }
        let lines_container = tree.add(root, Kind::Container);
        centre(tree, lines_container);
        tree.set_auto_size_axes(lines_container, Axes::BOTH);
        // (origin, position, rotation, colour) of lineTopLeft, lineTopRight, lineBottomLeft, lineBottomRight
        let line_specs = [
            (Anchor::CENTRE_LEFT, v2(-LINE_OFFSET, -LINE_OFFSET), 45.0, 180u8),
            (Anchor::CENTRE_RIGHT, v2(LINE_OFFSET, -LINE_OFFSET), -45.0, 80),
            (Anchor::CENTRE_LEFT, v2(-LINE_OFFSET, LINE_OFFSET), -45.0, 230),
            (Anchor::CENTRE_RIGHT, v2(LINE_OFFSET, LINE_OFFSET), 45.0, 130),
        ];
        let mut lines = [lines_container; 4];
        for (k, (origin, pos, rotation, a)) in line_specs.into_iter().enumerate() {
            let b = tree.add(lines_container, Kind::Box);
            tree.set_origin(b, origin);
            tree.set_anchor(b, Anchor::CENTRE);
            tree.set_position(b, pos);
            tree.set_rotation(b, rotation);
            tree.set_colour(b, white_opacity(a));
            lines[k] = b;
        }

        let big_ring = ring(tree, root, &mut circulars, from_hex("B6C5E9"), 0.85);
        let medium_ring = ring(tree, root, &mut circulars, color4_bytes(255, 255, 255, 130), 0.7);
        let small_ring = ring(tree, root, &mut circulars, Color4::WHITE, 0.6);

        // welcomeText
        let welcome_text = tree.add(root, Kind::Text);
        init_osu_sprite_text(tree, welcome_text);
        centre(tree, welcome_text);
        tree.set_text(welcome_text, "welcome");
        tree.set_padding(welcome_text, MarginPadding { bottom: 10.0, ..MarginPadding::ZERO });
        tree.set_font(welcome_text, OsuFont::get_font(Typeface::Torus, 42.0, FontWeight::Light, false, false));
        tree.set_alpha(welcome_text, 0.0);
        tree.set_spacing(welcome_text, v2(5.0, 5.0));

        // new CircularContainer { Anchor/Origin = Centre, Size = logo_size, Masking = true, Children = { backgroundFill, foregroundFill } }
        let disc = tree.add(root, Kind::Container);
        tree.set_type_name(disc, "CircularContainer");
        centre(tree, disc);
        tree.set_size(disc, v2(LOGO_SIZE, LOGO_SIZE));
        tree.set_masking(disc, true);
        circulars.push(disc);
        let background_fill = tree.add(disc, Kind::Box);
        centre(tree, background_fill);
        rel(tree, background_fill);
        tree.set_height(background_fill, 0.0);
        tree.set_colour(background_fill, ColourInfo::from_color4(color4_bytes(0xC6, 0xD8, 0xFF, 160)));
        let foreground_fill = tree.add(disc, Kind::Box);
        centre(tree, foreground_fill);
        tree.set_size(foreground_fill, v2(0.0, 0.0));
        rel(tree, foreground_fill);
        tree.set_width(foreground_fill, 0.0);
        tree.set_colour(foreground_fill, ColourInfo::from_color4(Color4::WHITE));

        // the four circles
        let mut circle = |tree: &mut Tree, origin: Anchor, pos: Vec2, hex: &str| {
            let c = add_circle(tree, root, &mut circulars);
            tree.set_anchor(c, Anchor::CENTRE);
            tree.set_origin(c, origin);
            tree.set_position(c, pos);
            tree.set_colour(c, ColourInfo::from_color4(from_hex(hex)));
            c
        };
        let purple = circle(tree, Anchor::TOP_CENTRE, v2(0.0, CIRCLE_OFFSET), "AA92FF");
        let blue = circle(tree, Anchor::CENTRE_RIGHT, v2(-CIRCLE_OFFSET, 0.0), "8FE5FE");
        let yellow = circle(tree, Anchor::BOTTOM_CENTRE, v2(0.0, -CIRCLE_OFFSET), "FFD64C");
        let pink = circle(tree, Anchor::CENTRE_LEFT, v2(CIRCLE_OFFSET, 0.0), "e967a1");

        // foreach (var line in lines) { line.Size = (105, 1.5); line.Alpha = 0 }
        for &l in &lines {
            tree.set_size(l, v2(105.0, 1.5));
            tree.set_alpha(l, 0.0);
        }
        tree.set_scale(root, v2(0.5, 0.5));

        IntroSequence { root, lines, small_ring, medium_ring, big_ring, welcome_text, background_fill, foreground_fill, purple, blue, yellow, pink, circulars, frames: Default::default() }
    }

    /// lazer: `IntroSequence.Start(length)`
    pub fn start(&self, tree: &mut Tree, length: f64) {
        let this = self.root;
        let resize = |tree: &mut Tree, n: NodeId, size: f32, duration: f64, easing: Easing| {
            tree.apply_op(n, Op::ResizeTo { size: v2(size, size), duration, easing })
        };
        resize(tree, self.small_ring.node, LOGO_SIZE * 0.086, 400.0, Easing::InOutQuint);
        resize(tree, self.medium_ring.node, 130.0, 340.0, Easing::OutQuad);
        resize(tree, self.medium_ring.foreground, 1.0, 880.0, Easing::Out);

        // `remainingTime()` reads the sequence's `TransformDelay`: the sum of the `BeginDelayedSequence`s open at the call
        let mut delay = 0.0f64;
        let begin = |tree: &mut Tree, delay: &mut f64, by: f64| {
            tree.begin_delayed_sequence(this, by, true);
            *delay += by;
        };
        let end = |tree: &mut Tree, delay: &mut f64, by: f64| {
            tree.end_delayed_sequence(this, by, true);
            *delay -= by;
        };

        begin(tree, &mut delay, 250.0);
        {
            let remaining = |delay: f64| length - delay;
            tree.apply_op(self.welcome_text, Op::FadeIn { duration: 700.0, easing: Easing::None });
            tree.apply_op(self.welcome_text, Op::SpacingTo { spacing: v2(20.0, 0.0), duration: remaining(delay), easing: Easing::Out });

            const LINE_DURATION: f64 = 700.0;
            const LINE_RESIZE: f64 = 150.0;
            for &line in &self.lines {
                let s = tree.apply_op(line, Op::FadeIn { duration: 40.0, easing: Easing::None });
                tree.seq_append_op(s, Op::ResizeWidthTo { width: 0.0, duration: LINE_DURATION - LINE_RESIZE, easing: Easing::OutQuint });
            }
            const LINE_END_OFFSET: f32 = 120.0;
            resize_foreground(tree, self.small_ring.foreground, LINE_DURATION);
            let s = tree.delay(self.small_ring.node, 400.0);
            tree.seq_append_op(s, Op::FadeColour { colour: ColourInfo::from_color4(Color4::BLACK), duration: 300.0, easing: Easing::None });
            let to = |sx: f32, sy: f32| v2(sx * LINE_END_OFFSET, sy * LINE_END_OFFSET);
            for (line, p) in self.lines.iter().zip([to(-1.0, -1.0), to(1.0, -1.0), to(-1.0, 1.0), to(1.0, 1.0)]) {
                tree.apply_op(*line, Op::MoveTo { position: p, duration: LINE_DURATION, easing: Easing::OutQuint });
            }

            begin(tree, &mut delay, length * 0.56);
            {
                resize(tree, self.big_ring.node, LOGO_SIZE, 500.0, Easing::InOutQuint);
                let s = tree.delay(self.big_ring.foreground, 250.0);
                tree.seq_append_op(s, Op::ResizeTo { size: v2(1.0, 1.0), duration: 850.0, easing: Easing::OutQuint });

                begin(tree, &mut delay, 250.0);
                {
                    let r = remaining(delay);
                    tree.apply_op(self.background_fill, Op::ResizeHeightTo { height: 1.0, duration: r, easing: Easing::InOutQuart });
                    tree.apply_op(self.background_fill, Op::RotateTo { rotation: -90.0, duration: r, easing: Easing::InOutQuart });

                    begin(tree, &mut delay, 50.0);
                    {
                        let r = remaining(delay);
                        tree.apply_op(self.foreground_fill, Op::ResizeWidthTo { width: 1.0, duration: r, easing: Easing::InOutQuart });
                        tree.apply_op(self.foreground_fill, Op::RotateTo { rotation: -90.0, duration: r, easing: Easing::InOutQuart });
                    }
                    end(tree, &mut delay, 50.0);

                    tree.apply_op(this, Op::ScaleTo { scale: v2(1.0, 1.0), duration: remaining(delay), easing: Easing::InOutCubic });

                    let circle_size = LOGO_SIZE * 0.9;
                    const ROTATION_DELAY: f64 = 110.0;
                    const APPEAR_DELAY: f64 = 80.0;
                    let grow = |tree: &mut Tree, delay: f64, n: NodeId, move_op: Op| {
                        let r = remaining(delay);
                        tree.apply_op(n, move_op);
                        let s = tree.delay(n, ROTATION_DELAY);
                        tree.seq_append_op(s, Op::RotateTo { rotation: -180.0, duration: r - ROTATION_DELAY, easing: Easing::InOutQuart });
                        resize(tree, n, circle_size, r, Easing::InOutQuart);
                    };
                    let r = remaining(delay);
                    grow(tree, delay, self.purple, Op::MoveToY { y: circle_size / 2.0, duration: r, easing: Easing::InOutQuart });

                    begin(tree, &mut delay, APPEAR_DELAY);
                    let r = remaining(delay);
                    grow(tree, delay, self.yellow, Op::MoveToY { y: -circle_size / 2.0, duration: r, easing: Easing::InOutQuart });

                    begin(tree, &mut delay, APPEAR_DELAY);
                    let r = remaining(delay);
                    grow(tree, delay, self.blue, Op::MoveToX { x: -circle_size / 2.0, duration: r, easing: Easing::InOutQuart });

                    begin(tree, &mut delay, APPEAR_DELAY);
                    let r = remaining(delay);
                    grow(tree, delay, self.pink, Op::MoveToX { x: circle_size / 2.0, duration: r, easing: Easing::InOutQuart });
                    end(tree, &mut delay, APPEAR_DELAY);
                    end(tree, &mut delay, APPEAR_DELAY);
                    end(tree, &mut delay, APPEAR_DELAY);
                }
                end(tree, &mut delay, 250.0);
            }
            end(tree, &mut delay, length * 0.56);
        }
        end(tree, &mut delay, 250.0);
    }

    /// `CircularContainer.Update` of every circle of the sequence: call after the frame's `Tree::update`.
    pub fn update_circulars(&self, tree: &mut Tree) {
        let n = self.frames.get();
        self.frames.set(n + 1);
        if n > 0 {
            update_circulars(tree, &self.circulars);
        }
    }
}

/// `smallRing.Foreground.ResizeTo(1, line_duration, Easing.OutQuint)`
fn resize_foreground(tree: &mut Tree, foreground: NodeId, duration: f64) {
    tree.apply_op(foreground, Op::ResizeTo { size: v2(1.0, 1.0), duration, easing: Easing::OutQuint });
}

/// lazer: `OsuLogo.PlayIntro`: the logo's disc hides for `length`, the sequence shows, runs, and hides again.
///
/// `hover` is the logo's `logoHoverContainer`; `existing` the sequence when the logo played the intro before.
// shortcut: `IntroSequence.Start` of a sequence that ran before restarts it (`FinishTransforms(true)`, `load()` again); a second call adds
// its transforms to the first one's. The game plays the intro once per run, upgrade when a screen replays it.
pub fn play_intro(tree: &mut Tree, logo_root: NodeId, hover: NodeId, existing: Option<IntroSequence>) -> IntroSequence {
    const LENGTH: f64 = PLAY_INTRO_LENGTH;
    const FADE: f64 = PLAY_INTRO_FADE;
    // logoHoverContainer.FadeOut().Delay(length).FadeIn(fade)
    let s = tree.apply_op(hover, Op::FadeOut { duration: 0.0, easing: Easing::None });
    let s = tree.seq_delay(s, LENGTH);
    tree.seq_append_op(s, Op::FadeIn { duration: FADE, easing: Easing::None });
    let intro = existing.unwrap_or_else(|| IntroSequence::build(tree, logo_root));
    // intro.Show(); intro.Start(length); intro.Delay(length + fade).FadeOut()
    tree.apply_op(intro.root, Op::FadeIn { duration: 0.0, easing: Easing::None });
    intro.start(tree, LENGTH);
    let s = tree.delay(intro.root, LENGTH + FADE);
    tree.seq_append_op(s, Op::FadeOut { duration: 0.0, easing: Easing::None });
    intro
}
