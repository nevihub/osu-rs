//! lazer's `IntroWelcome` intro: a black disc with the "welcome to osu!" picture grows out of the dark for 2.1 s over the visualiser, then
//! the logo shows and the menu is entered. (`IntroWelcome.WelcomeIntroSequence`.)
//!
//! lazer: osu.Game/Screens/Menu/IntroWelcome.cs `IntroWelcome.WelcomeIntroSequence` (the drawables and their timeline), `IntroWelcome.LogoArriving`
//! (the screen around it: the voice and piano samples, the track, the logo and the menu after [`STEP_TWO_MS`]; see `osu-app::lazer_menu`)
//!
//! The sequence runs on its own clock like the triangles' ([`IntroWelcome::set_time`]).
//!
//! shortcut: the visualiser has no bars: lazer feeds it the piano sample's amplitude (`LogoVisualisation.AddAmplitudeSource(reverbChannel)`),
//! which the host has no reading of; the node is there with its blending and colour. Upgrade with a sample amplitude from the audio engine.

use super::events::Assets;
use super::intro::IntroEvent;
use crate::argon::pieces::{add_circle, update_circulars};
use crate::colour::color4_bytes;
use osu_ui::*;
use std::cell::{Cell, RefCell};
use std::rc::Rc;

/// `IntroWelcome.delay_step_two`: the sequence's length, and when the logo shows and the menu loads.
pub const STEP_TWO_MS: f64 = 2142.0;
/// `OsuLogo.SCALE_ADJUST`
const SCALE_ADJUST: f32 = 0.94;

struct Inner {
    root: NodeId,
    clock: ClockId,
    scale_container: NodeId,
    welcome_text: NodeId,
    circulars: RefCell<Vec<NodeId>>,
    time: Cell<f64>,
    finished: Cell<bool>,
}

/// `WelcomeIntroSequence` in the tree. Cloning gives another handle to the same sequence.
#[derive(Clone)]
pub struct IntroWelcome(Rc<Inner>);

impl IntroWelcome {
    /// `new WelcomeIntroSequence { RelativeSizeAxes = Both }` added to `parent` and loaded.
    pub fn build(tree: &mut Tree, parent: NodeId, assets: &mut Assets) -> IntroWelcome {
        let root = tree.add(parent, Kind::Container);
        tree.set_type_name(root, "WelcomeIntroSequence");
        // `load()`: Origin = Anchor = Centre; the host's initializer then sets `RelativeSizeAxes = Both`
        tree.set_origin(root, Anchor::CENTRE);
        tree.set_anchor(root, Anchor::CENTRE);
        tree.set_relative_size_axes(root, Axes::BOTH);
        let clock = tree.add_clock(0.0);
        tree.set_clock(root, Some(clock));
        let mut circulars = Vec::new();

        let scale_container = tree.add(root, Kind::Container);
        tree.set_auto_size_axes(scale_container, Axes::BOTH);
        tree.set_anchor(scale_container, Anchor::CENTRE);
        tree.set_origin(scale_container, Anchor::CENTRE);

        // LogoVisualisation { RelativeSizeAxes = Both, Anchor/Origin = Centre, Colour = Color4.DarkBlue, Size = SCALE_ADJUST }
        let vis = tree.add(scale_container, Kind::Quads);
        tree.set_type_name(vis, "LogoVisualisation");
        tree.set_relative_size_axes(vis, Axes::BOTH);
        tree.set_anchor(vis, Anchor::CENTRE);
        tree.set_origin(vis, Anchor::CENTRE);
        tree.set_colour(vis, ColourInfo::from_color4(color4_bytes(0, 0, 139, 255)));
        tree.set_size(vis, v2(SCALE_ADJUST, SCALE_ADJUST));
        // lazer: LogoVisualisation ctor, `Blending = BlendingParameters.Additive`
        tree.set_blending(vis, BlendingParameters::ADDITIVE);

        // Circle { Anchor/Origin = Centre, Size = 480, Colour = Black }
        let circle = add_circle(tree, scale_container, &mut circulars);
        tree.set_anchor(circle, Anchor::CENTRE);
        tree.set_origin(circle, Anchor::CENTRE);
        tree.set_size(circle, v2(480.0, 480.0));
        tree.set_colour(circle, ColourInfo::from_color4(Color4::BLACK));

        // `new Sprite { Texture = textures.Get(@"Intro/Welcome/welcome_text") }` (the supporter's `SkinnableSprite` is not used offline)
        let welcome_text = tree.add(scale_container, Kind::Sprite);
        tree.set_texture(welcome_text, assets.texture("Intro/Welcome/welcome_text"));
        tree.set_anchor(welcome_text, Anchor::CENTRE);
        tree.set_origin(welcome_text, Anchor::CENTRE);

        IntroWelcome(Rc::new(Inner { root, clock, scale_container, welcome_text, circulars: RefCell::new(circulars), time: Cell::new(0.0), finished: Cell::new(false) }))
    }

    pub fn node(&self) -> NodeId {
        self.0.root
    }

    /// The sequence's clock: milliseconds since it started.
    pub fn set_time(&self, tree: &mut Tree, ms: f64) {
        self.0.time.set(ms);
        tree.set_clock_time(self.0.clock, ms);
    }

    /// lazer: `WelcomeIntroSequence.LoadComplete`
    pub fn start(&self, tree: &mut Tree) {
        let i = &*self.0;
        let seq = tree.begin_absolute_sequence(i.root, 0.0, true);
        // scaleContainer.ScaleTo(0.9f).ScaleTo(1, delay_step_two).OnComplete(_ => Expire())
        let s = tree.apply_op(i.scale_container, Op::ScaleTo { scale: v2(0.9, 0.9), duration: 0.0, easing: Easing::None });
        let s = tree.seq_append_op(s, Op::ScaleTo { scale: v2(1.0, 1.0), duration: STEP_TWO_MS, easing: Easing::None });
        let root = i.root;
        tree.seq_on_complete(s, move |tree, _| {
            tree.apply_op(root, Op::Expire { calculate_lifetime_start: false });
        });
        // scaleContainer.FadeInFromZero(1800)
        tree.apply_op(i.scale_container, Op::FadeInFromZero { duration: 1800.0, easing: Easing::None });
        // welcomeText.ScaleTo(new Vector2(1, 0)).ScaleTo(Vector2.One, 400, Easing.Out)
        let s = tree.apply_op(i.welcome_text, Op::ScaleTo { scale: v2(1.0, 0.0), duration: 0.0, easing: Easing::None });
        tree.seq_append_op(s, Op::ScaleTo { scale: v2(1.0, 1.0), duration: 400.0, easing: Easing::Out });
        tree.end_absolute_sequence(seq);
    }

    /// After the frame's `Tree::update`: `CircularContainer.Update`, and the end of the screen's `delay_step_two` wait. Returns `true`
    /// when the tree changed and needs another `Tree::update`.
    pub fn after_update(&self, tree: &mut Tree, events: &mut Vec<IntroEvent>) -> bool {
        let i = &*self.0;
        update_circulars(tree, &i.circulars.borrow());
        if !i.finished.get() && i.time.get() >= STEP_TWO_MS {
            i.finished.set(true);
            events.push(IntroEvent::Finished);
        }
        false
    }
}
