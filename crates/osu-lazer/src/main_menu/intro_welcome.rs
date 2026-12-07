//! lazer's `IntroWelcome` intro: a black disc with the "welcome to osu!" picture grows out of the dark for 2.1 s over the visualiser, then
//! the logo shows and the menu is entered. (`IntroWelcome.WelcomeIntroSequence`.)
//!
//! lazer: osu.Game/Screens/Menu/IntroWelcome.cs `IntroWelcome.WelcomeIntroSequence` (the drawables and their timeline), `IntroWelcome.LogoArriving`
//! (the screen around it: the voice and piano samples, the track, the logo and the menu after [`STEP_TWO_MS`]; see `osu-app::lazer_menu`)
//!
//! The sequence runs on its own clock like the triangles' ([`IntroWelcome::set_time`]).
//!
//! The visualiser draws the bars as the menu logo's does (`logo::build_visualiser_quads`). Its amplitudes are the beat source's bins (the intro's
//! track: not playing yet, so zeros) plus the piano sample's channel (`LogoVisualisation.AddAmplitudeSource(reverbChannel)`), which the host
//! gives with [`IntroWelcome::set_sample_bins`]. PROVEN against the oracle's `intro-welcome-vis` (a fixed spectrum on that source): the amplitudes
//! and the pixels of the bars.

use super::beat::BeatSource;
use super::events::Assets;
use super::intro::IntroEvent;
use super::logo::{build_visualiser_quads, Visualisation};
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
    visualiser: NodeId,
    bars: RefCell<Visualisation>,
    /// `Time.Elapsed` of the visualiser: the clock's time at its last update
    last_update: Cell<Option<f64>>,
    /// The bins of the piano sample's channel (`reverbChannel.CurrentAmplitudes.FrequencyAmplitudes`), the host's, empty before it plays.
    sample_bins: RefCell<Vec<f32>>,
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

        IntroWelcome(Rc::new(Inner { root, clock, scale_container, visualiser: vis, bars: RefCell::new(Visualisation::new()), last_update: Cell::new(None), sample_bins: RefCell::new(Vec::new()), welcome_text, circulars: RefCell::new(circulars), time: Cell::new(0.0), finished: Cell::new(false) }))
    }

    pub fn node(&self) -> NodeId {
        self.0.root
    }

    /// The piano sample's frequency bins now (256 values, or empty while it does not play): lazer's `reverbChannel` amplitude source.
    pub fn set_sample_bins(&self, bins: &[f32]) {
        let mut b = self.0.sample_bins.borrow_mut();
        b.clear();
        b.extend_from_slice(bins);
    }

    /// The bars' amplitudes (`LogoVisualisation.frequencyAmplitudes`, the first 200).
    pub fn bars(&self) -> Vec<f32> {
        self.0.bars.borrow().amplitudes.to_vec()
    }

    /// `LogoVisualisation.Update` and its 50 ms scheduler: call after the frame's `Tree::update`. Nothing runs while the visualiser is not
    /// updated (`Drawable.UpdateSubTree` skips a subtree that is not present: the sequence's container fades in from alpha 0, so its first
    /// update is the frame after the one that started the fade). PROVEN by the amplitudes of the oracle's `intro-welcome-vis` at 100 ms.
    pub fn update_visualiser(&self, tree: &Tree, src: &BeatSource, time: f64) {
        let i = &*self.0;
        if !tree.node(i.scale_container).is_present() {
            return;
        }
        let elapsed = i.last_update.get().map(|l| time - l).unwrap_or(0.0).max(0.0);
        i.last_update.set(Some(time));
        i.bars.borrow_mut().update(src, &i.sample_bins.borrow(), time, elapsed);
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
        // the visualiser's draw node reads the final layout
        build_visualiser_quads(tree, i.visualiser, &i.bars.borrow().amplitudes);
        false
    }
}
