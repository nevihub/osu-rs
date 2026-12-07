//! `OsuLogo`: the big osu! logo of the main menu with its beat pulse, ripple, triangles, hover and click feedback and drag.
//!
//! lazer: osu.Game/Screens/Menu/OsuLogo.cs OsuLogo
//! lazer: osu.Game/Screens/Menu/MenuLogoVisualisation.cs, LogoVisualisation.cs (the bar model; the bars are not drawn, see `Visualisation`)
//!
//! Not ported: `IntroSequence` (the logo's own intro animation: `PlayIntro`, the child `0.0`), the osu!supporter variant of the visualiser.
//! The logo's `MusicController` reads (`CurrentTrack.IsRunning`, `CurrentAmplitudes`) come from the [`BeatSource`] the screen is given.

use super::beat::{BeatSource, BeatSynced, NewBeat};
use super::events::{Assets, Outbox};
use crate::argon::spinner::damp;
use crate::colour::from_hex;
use crate::report::Reporter;
use crate::rng;
use osu_render::{Blend, Corners, UiQuad, UiTexture};
use osu_ui::*;
use std::cell::{Cell, RefCell};
use std::rc::Rc;

const TRANSITION_LENGTH: f64 = 300.0;
/// `OsuLogo.SCALE_ADJUST`
pub const SCALE_ADJUST: f32 = 0.94;
const VISUALIZER_DEFAULT_ALPHA: f32 = 0.5;
const EARLY_ACTIVATION: f64 = 60.0;
const TRIANGLES_PAUSED_VELOCITY: f32 = 0.5;

/// `OsuLogo.Action`: `Func<bool>`, true plays the logo's own click sample.
pub type LogoAction = Rc<dyn Fn(&mut Tree, &mut dyn Reporter) -> bool>;

#[derive(Clone, Copy, Debug)]
enum Task {
    /// `this.Delay(60).Schedule(...)` of `OnNewBeat`: the heartbeat or downbeat sample
    BeatSample { beat_index: i32, numerator: i32 },
    /// the triangles' velocity kick
    TrianglesKick { amplitude_adjust: f32, kiai: bool },
}

/// An action `Schedule`d on the logo (`OsuLogo.AppendAnimatingAction` on a logo that was not run yet).
type Call = Box<dyn FnOnce(&mut Tree, &mut dyn Reporter)>;

struct Inner {
    root: NodeId,
    hover: NodeId,
    bounce: NodeId,
    ripple_container: NodeId,
    ripple: NodeId,
    amplitude: NodeId,
    beat_container: NodeId,
    visualiser: NodeId,
    logo_container: NodeId,
    triangles: NodeId,
    flash: NodeId,
    logo: NodeId,
    impact: NodeId,
    action: RefCell<Option<LogoAction>>,
    beat: RefCell<BeatSynced>,
    last_beat_index: Cell<i32>,
    hovered: Cell<bool>,
    tracking: Cell<bool>,
    tasks: RefCell<Vec<(f64, Task)>>,
    calls: RefCell<Vec<(f64, Call)>>,
    last_time: Cell<Option<f64>>,
    last_click_sample: RefCell<Option<String>>,
    bars: RefCell<Visualisation>,
    /// `OsuLogo.intro`: added by the first [`OsuLogo::play_intro`] (the main menu's logo has none before).
    intro: RefCell<Option<super::intro_circles::IntroSequence>>,
    out: Outbox,
}

/// An `OsuLogo` in the tree. Cloning gives another handle to the same logo.
#[derive(Clone)]
pub struct OsuLogo(Rc<Inner>);

fn rel(tree: &mut Tree, n: NodeId) {
    tree.set_relative_size_axes(n, Axes::BOTH);
    tree.set_size(n, v2(1.0, 1.0));
}

impl OsuLogo {
    /// `new OsuLogo { Alpha = 0 }` added to `parent` (with `RelativePositionAxes = Both`, as `OsuGame` has it), loaded.
    pub fn new(tree: &mut Tree, input: &mut InputManager, parent: NodeId, assets: &mut Assets, out: &Outbox) -> OsuLogo {
        let root = tree.add(parent, Kind::Container);
        tree.set_type_name(root, "OsuLogo");
        tree.set_origin(root, Anchor::CENTRE);
        tree.set_auto_size_axes(root, Axes::BOTH);
        tree.set_relative_position_axes(root, Axes::BOTH);
        tree.set_alpha(root, 0.0);

        let hover = tree.add(root, Kind::Container);
        tree.set_auto_size_axes(hover, Axes::BOTH);
        let bounce = tree.add(hover, Kind::Container);
        tree.set_auto_size_axes(bounce, Axes::BOTH);

        let ripple_container = tree.add(bounce, Kind::Container);
        tree.set_anchor(ripple_container, Anchor::CENTRE);
        tree.set_origin(ripple_container, Anchor::CENTRE);
        rel(tree, ripple_container);
        let ripple = tree.add(ripple_container, Kind::Sprite);
        tree.set_anchor(ripple, Anchor::CENTRE);
        tree.set_origin(ripple, Anchor::CENTRE);
        tree.set_blending(ripple, BlendingParameters::ADDITIVE);
        tree.set_alpha(ripple, 0.0);

        let amplitude = tree.add(bounce, Kind::Container);
        tree.set_auto_size_axes(amplitude, Axes::BOTH);
        let beat_container = tree.add(amplitude, Kind::Container);
        tree.set_auto_size_axes(beat_container, Axes::BOTH);

        // MenuLogoVisualisation: a drawable that draws the bars (see `Visualisation`); no children
        let visualiser = tree.add(beat_container, Kind::Quads);
        tree.set_type_name(visualiser, "MenuLogoVisualisation");
        tree.set_relative_size_axes(visualiser, Axes::BOTH);
        tree.set_origin(visualiser, Anchor::CENTRE);
        tree.set_anchor(visualiser, Anchor::CENTRE);
        tree.set_alpha(visualiser, VISUALIZER_DEFAULT_ALPHA);
        // lazer: LogoVisualisation ctor, `Blending = BlendingParameters.Additive`
        tree.set_blending(visualiser, BlendingParameters::ADDITIVE);
        tree.set_size(visualiser, v2(SCALE_ADJUST, SCALE_ADJUST));

        let elements = tree.add(beat_container, Kind::Container);
        tree.set_auto_size_axes(elements, Axes::BOTH);
        let logo_container = tree.add(elements, Kind::Container);
        tree.set_type_name(logo_container, "CircularContainer");
        tree.set_anchor(logo_container, Anchor::CENTRE);
        tree.set_origin(logo_container, Anchor::CENTRE);
        rel(tree, logo_container);
        tree.set_scale(logo_container, v2(SCALE_ADJUST, SCALE_ADJUST));
        tree.set_masking(logo_container, true);
        let colour_and_triangles = tree.add(logo_container, Kind::Container);
        rel(tree, colour_and_triangles);
        tree.set_anchor(colour_and_triangles, Anchor::CENTRE);
        tree.set_origin(colour_and_triangles, Anchor::CENTRE);
        let fill = tree.add(colour_and_triangles, Kind::Box);
        rel(tree, fill);
        tree.set_colour(fill, ColourInfo::gradient_vertical(SrgbColour(from_hex("ff66ab")), SrgbColour(from_hex("cc5289"))));
        let triangles = tree.add(colour_and_triangles, Kind::Triangles);
        tree.set_anchor(triangles, Anchor::CENTRE);
        tree.set_origin(triangles, Anchor::CENTRE);
        {
            let st = tree.triangles_mut(triangles);
            st.thickness = 0.009;
            st.scale_adjust = 3.0;
            st.spawn_ratio = 1.4;
        }
        tree.set_triangles_rng(triangles, Box::new(rng::next_single));
        tree.set_colour(triangles, ColourInfo::gradient_vertical(SrgbColour(from_hex("ff66ab")), SrgbColour(from_hex("b6346f"))));
        tree.set_relative_size_axes(triangles, Axes::BOTH);
        tree.set_size(triangles, v2(1.0, 1.0));
        let flash = tree.add(logo_container, Kind::Box);
        rel(tree, flash);
        tree.set_blending(flash, BlendingParameters::ADDITIVE);
        tree.set_colour(flash, ColourInfo::from_color4(Color4::WHITE));
        tree.set_alpha(flash, 0.0);

        let logo = tree.add(elements, Kind::Sprite);
        tree.set_anchor(logo, Anchor::CENTRE);
        tree.set_origin(logo, Anchor::CENTRE);
        let impact = tree.add(beat_container, Kind::Container);
        tree.set_type_name(impact, "CircularContainer");
        tree.set_anchor(impact, Anchor::CENTRE);
        tree.set_origin(impact, Anchor::CENTRE);
        tree.set_alpha(impact, 0.0);
        tree.set_border_colour(impact, ColourInfo::from_color4(Color4::WHITE));
        rel(tree, impact);
        tree.set_border_thickness(impact, 10.0);
        tree.set_masking(impact, true);
        let ib = tree.add(impact, Kind::Box);
        rel(tree, ib);
        tree.set_always_present(ib, true);
        tree.set_alpha(ib, 0.0);

        // load(): the logo texture and the ripple's
        let tex = assets.texture("Menu/logo");
        tree.set_texture(logo, tex.clone());
        tree.set_texture(ripple, tex);

        let inner = Rc::new(Inner {
            root,
            hover,
            bounce,
            ripple_container,
            ripple,
            amplitude,
            beat_container,
            visualiser,
            logo_container,
            triangles,
            flash,
            logo,
            impact,
            action: RefCell::new(None),
            beat: RefCell::new(BeatSynced::new(EARLY_ACTIVATION)),
            last_beat_index: Cell::new(0),
            hovered: Cell::new(false),
            tracking: Cell::new(false),
            tasks: RefCell::new(Vec::new()),
            calls: RefCell::new(Vec::new()),
            last_time: Cell::new(None),
            last_click_sample: RefCell::new(None),
            bars: RefCell::new(Visualisation::new()),
            intro: RefCell::new(None),
            out: out.clone(),
        });
        let logo = OsuLogo(inner);
        logo.attach_handlers(tree, input);
        logo
    }

    fn attach_handlers(&self, tree: &mut Tree, input: &mut InputManager) {
        let i = &self.0;
        // ReceivePositionalInputAt => logoContainer.ReceivePositionalInputAt; HandlePositionalInput needs Alpha > 0.2
        tree.set_hit_test(i.root, HitTest::Delegate(i.logo_container));
        tree.set_input(i.root, InputProps { handle_positional_input: false, drag_blocks_click: false, ..InputProps::DEFAULT });
        let l = self.clone();
        input.set_handler(
            i.root,
            Box::new(move |tree, ctx, ev| {
                let i = &l.0;
                match &ev.kind {
                    EventKind::MouseDown { button, .. } => {
                        if *button == MouseButton::Left {
                            tree.apply_op(i.bounce, Op::ScaleTo { scale: v2(0.9, 0.9), duration: 1000.0, easing: Easing::Out });
                        }
                        true
                    }
                    EventKind::MouseUp { button, .. } => {
                        if *button == MouseButton::Left {
                            tree.apply_op(i.bounce, Op::ScaleTo { scale: v2(1.0, 1.0), duration: 500.0, easing: Easing::OutElastic });
                        }
                        false
                    }
                    EventKind::Click { .. } => {
                        l.click(tree, ctx);
                        true
                    }
                    EventKind::Hover => {
                        i.hovered.set(true);
                        if i.action.borrow().is_some() {
                            tree.apply_op(i.hover, Op::ScaleTo { scale: v2(1.1, 1.1), duration: 500.0, easing: Easing::OutElastic });
                        }
                        true
                    }
                    EventKind::HoverLost => {
                        i.hovered.set(false);
                        tree.apply_op(i.hover, Op::ScaleTo { scale: v2(1.0, 1.0), duration: 500.0, easing: Easing::OutElastic });
                        false
                    }
                    EventKind::DragStart { .. } => true,
                    EventKind::Drag { down_position, .. } => {
                        // the local position of the mouse and of where it went down
                        let now = tree.to_local_space(i.root, ev.mouse_position);
                        let down = down_position.map(|d| tree.to_local_space(i.root, d)).unwrap_or(now);
                        let mut change = now - down;
                        let len = (change.x * change.x + change.y * change.y).sqrt();
                        // diminish the drag distance as we go further to simulate "rubber band" feeling
                        change = change * if len <= 0.0 { 0.0 } else { len.powf(0.6) / len };
                        tree.apply_op(i.bounce, Op::MoveTo { position: change, duration: 0.0, easing: Easing::None });
                        true
                    }
                    EventKind::DragEnd { .. } => {
                        tree.apply_op(i.bounce, Op::MoveTo { position: Vec2::ZERO, duration: 800.0, easing: Easing::OutElastic });
                        false
                    }
                    _ => false,
                }
            }),
        );
    }

    pub fn node(&self) -> NodeId {
        self.0.root
    }

    pub fn set_action(&self, action: Option<LogoAction>) {
        *self.0.action.borrow_mut() = action;
    }

    pub fn action(&self) -> Option<LogoAction> {
        self.0.action.borrow().clone()
    }

    pub fn is_tracking(&self) -> bool {
        self.0.tracking.get()
    }

    pub fn set_tracking(&self, v: bool) {
        self.0.tracking.set(v);
    }

    /// lazer: `OsuLogo.PlayIntro` (called by `IntroCircles.LogoArriving`): the disc hides for 3.15 s while the intro sequence runs.
    pub fn play_intro(&self, tree: &mut Tree) {
        let i = &self.0;
        let existing = i.intro.borrow().clone();
        let seq = super::intro_circles::play_intro(tree, i.root, i.hover, existing);
        *i.intro.borrow_mut() = Some(seq);
    }

    /// `SizeForFlow`: the logo sprite's size through the scales of its bounce and hover containers (not its own scale).
    pub fn size_for_flow(&self, tree: &Tree) -> f32 {
        let i = &self.0;
        let logo = tree.node(i.logo);
        if logo.sprite.is_none() {
            return 0.0;
        }
        tree.draw_size(i.logo).x * logo.scale.x * tree.node(i.bounce).scale.x * tree.node(i.hover).scale.x
    }

    /// `OnClick`: the flash, the action, the click sample.
    fn click(&self, tree: &mut Tree, rep: &mut dyn Reporter) {
        let i = &self.0;
        tree.clear_transforms(i.flash, None);
        tree.set_alpha(i.flash, 0.4);
        tree.apply_op(i.flash, Op::FadeOut { duration: 1500.0, easing: Easing::OutExpo });
        let action = i.action.borrow().clone();
        if let Some(a) = action
            && a(tree, rep)
        {
            *i.last_click_sample.borrow_mut() = Some("Menu/osu-logo-select".to_string());
            i.out.play(rep, "Menu/osu-logo-select", 1.0);
        }
    }

    /// `TriggerClick()`
    pub fn trigger_click(&self, tree: &mut Tree, rep: &mut dyn Reporter) {
        self.click(tree, rep);
    }

    /// `Impact()`
    pub fn impact(&self, tree: &mut Tree) {
        let i = &self.0;
        tree.apply_op(i.impact, Op::FadeOutFromOne { duration: 250.0, easing: Easing::In });
        tree.apply_op(i.impact, Op::ScaleTo { scale: v2(SCALE_ADJUST, SCALE_ADJUST), duration: 0.0, easing: Easing::None });
        tree.apply_op(i.impact, Op::ScaleTo { scale: v2(1.12, 1.12), duration: 250.0, easing: Easing::None });
    }

    /// `StopSamplePlayback`: the app stops this sample if it still plays.
    pub fn take_playing_sample(&self) -> Option<String> {
        self.0.last_click_sample.borrow_mut().take()
    }

    /// The visualiser's bars, `bars_per_visualiser` amplitudes in 0..1 (see [`Visualisation`]).
    pub fn bars(&self) -> Vec<f32> {
        self.0.bars.borrow().amplitudes.to_vec()
    }

    /// lazer: OsuLogo.AppendAnimatingAction(action, waitForPrevious: true) on a logo with no transforms: `Schedule`d, so it runs in the logo's
    /// next update at or after `at` (and the logo is present until it did: `IsPresent => base.IsPresent || Scheduler.HasPendingTasks`).
    pub fn schedule(&self, at: f64, f: impl FnOnce(&mut Tree, &mut dyn Reporter) + 'static) {
        self.0.calls.borrow_mut().push((at, Box::new(f)));
    }

    /// `Scheduler.HasPendingTasks`
    pub fn has_pending(&self) -> bool {
        !self.0.tasks.borrow().is_empty() || !self.0.calls.borrow().is_empty()
    }

    /// lazer: OsuLogo.HandlePositionalInput (`base.HandlePositionalInput && Alpha > 0.2f`), a live property: call after `Tree::update`.
    pub fn refresh_input(&self, tree: &mut Tree) {
        let i = &self.0;
        let want = tree.node(i.root).alpha > 0.2;
        let cur = tree.node(i.root).input;
        if cur.handle_positional_input != want {
            tree.set_input(i.root, InputProps { handle_positional_input: want, ..cur });
        }
    }

    /// One frame: `BeatSyncedContainer.Update` and `OsuLogo.Update`, the scheduled tasks.
    pub fn update(&self, tree: &mut Tree, src: &BeatSource, rep: &mut dyn Reporter, time: f64, rate: f64) {
        let i = &self.0;
        let elapsed = i.last_time.get().map(|l| time - l).unwrap_or(0.0).max(0.0);
        i.last_time.set(Some(time));
        // IsPresent => base.IsPresent || Scheduler.HasPendingTasks
        let pending = self.has_pending();
        let present_override = pending;
        if tree.node(i.root).always_present != present_override {
            tree.set_always_present(i.root, present_override);
        }
        if !tree.node(i.root).is_present() {
            return;
        }
        // the scheduler: the actions scheduled by the screen, then the logo's own tasks due now
        loop {
            let due = {
                let mut c = i.calls.borrow_mut();
                c.iter().position(|(at, _)| *at <= time).map(|k| c.remove(k).1)
            };
            let Some(call) = due else { break };
            call(tree, rep);
        }
        loop {
            let due = {
                let mut t = i.tasks.borrow_mut();
                t.iter().position(|(at, _)| *at <= time).map(|k| t.remove(k).1)
            };
            let Some(task) = due else { break };
            self.run_task(tree, rep, task);
        }
        let beat = i.beat.borrow_mut().update(src, time, rate);
        if let Some(b) = beat {
            tree.begin_delayed_sequence(i.root, b.sequence_delay, true);
            self.on_new_beat(tree, b, time);
            tree.end_delayed_sequence(i.root, b.sequence_delay, true);
        }
        // OsuLogo.Update
        let track_running = src.clock_running;
        let vel = tree.triangles_mut(i.triangles).velocity;
        let kiai = i.beat.borrow().is_kiai_time;
        if track_running {
            let max_amplitude = if i.last_beat_index.get() >= 0 { src.amplitudes.maximum } else { 0.0 };
            let s = tree.node(i.amplitude).scale.x;
            let v = damp(s as f64, (1.0 - (max_amplitude - 0.4).max(0.0) * 0.04) as f64, 0.9, elapsed) as f32;
            tree.set_scale(i.amplitude, v2(v, v));
            let target = TRIANGLES_PAUSED_VELOCITY * if kiai { 4.0 } else { 2.0 };
            tree.triangles_mut(i.triangles).velocity = damp(vel as f64, target as f64, 0.995, elapsed) as f32;
        } else {
            tree.triangles_mut(i.triangles).velocity = damp(vel as f64, TRIANGLES_PAUSED_VELOCITY as f64, 0.9, elapsed) as f32;
        }
        // CircularContainer.Update (not while the logo is hidden: `Drawable.UpdateSubTree` skips what is not present, so the intro's hidden disc
        // keeps its radius; the radius comes from the size of the last layout, the frame's update comes after)
        crate::argon::pieces::update_circulars(tree, &[i.logo_container, i.impact]);
        if let Some(intro) = i.intro.borrow().as_ref() {
            intro.update_circulars(tree);
        }
        i.bars.borrow_mut().update(src, &[], time, elapsed);
        // `IsPresent` is a live property: the tasks that ran no longer make the logo present
        let pending = self.has_pending();
        if tree.node(i.root).always_present != pending {
            tree.set_always_present(i.root, pending);
        }
    }

    fn run_task(&self, tree: &mut Tree, rep: &mut dyn Reporter, task: Task) {
        let i = &self.0;
        match task {
            Task::BeatSample { beat_index, numerator } => {
                if beat_index % numerator == 0 {
                    i.out.play(rep, "Menu/osu-logo-downbeat", 1.0);
                } else {
                    // BeatSampleVariance 0.1: `1 - variance / 2 + RNG.NextDouble(variance)`
                    let f = 1.0 - 0.1 / 2.0 + rng::next_double_max(0.1);
                    i.out.play(rep, "Menu/osu-logo-heartbeat", f);
                }
            }
            Task::TrianglesKick { amplitude_adjust, kiai } => {
                tree.triangles_mut(i.triangles).velocity += amplitude_adjust * if kiai { 6.0 } else { 3.0 };
            }
        }
    }

    /// lazer: OsuLogo.OnNewBeat
    fn on_new_beat(&self, tree: &mut Tree, b: NewBeat, now: f64) {
        let i = &self.0;
        i.last_beat_index.set(b.beat_index);
        let beat_length = b.timing.beat_length;
        let amplitude_adjust = (0.4 + b.amplitudes.maximum).min(1.0);
        if b.beat_index < 0 {
            return;
        }
        // the animations start at the beat (`BeginDelayedSequence(-TimeSinceLastBeat)`), the scheduled tasks 60 ms later
        let at = now + b.sequence_delay + EARLY_ACTIVATION;
        if i.action.borrow().is_some() && i.hovered.get() {
            i.tasks.borrow_mut().push((at, Task::BeatSample { beat_index: b.beat_index, numerator: b.timing.numerator }));
        }
        let s = tree.apply_op(i.beat_container, Op::ScaleTo { scale: v2(1.0 - 0.02 * amplitude_adjust, 1.0 - 0.02 * amplitude_adjust), duration: EARLY_ACTIVATION, easing: Easing::Out });
        let s = tree.seq_then(s, 0.0);
        tree.seq_append_op(s, Op::ScaleTo { scale: v2(1.0, 1.0), duration: beat_length * 2.0, easing: Easing::OutQuint });

        tree.clear_transforms(i.ripple, None);
        let amp_scale = tree.node(i.amplitude).scale;
        tree.apply_op(i.ripple, Op::ScaleTo { scale: amp_scale, duration: 0.0, easing: Easing::None });
        tree.apply_op(i.ripple, Op::ScaleTo { scale: amp_scale * (1.0 + 0.04 * amplitude_adjust), duration: beat_length, easing: Easing::OutQuint });
        let s = tree.apply_op(i.ripple, Op::FadeTo { alpha: 0.15 * amplitude_adjust, duration: 0.0, easing: Easing::None });
        tree.seq_append_op(s, Op::FadeOut { duration: beat_length, easing: Easing::OutQuint });

        if b.effect.kiai && tree.node(i.flash).alpha < 0.4 {
            tree.clear_transforms(i.flash, None);
            let s = tree.apply_op(i.flash, Op::FadeTo { alpha: 0.2 * amplitude_adjust, duration: EARLY_ACTIVATION, easing: Easing::Out });
            let s = tree.seq_then(s, 0.0);
            tree.seq_append_op(s, Op::FadeOut { duration: beat_length, easing: Easing::None });

            tree.clear_transforms(i.visualiser, None);
            let s = tree.apply_op(i.visualiser, Op::FadeTo { alpha: VISUALIZER_DEFAULT_ALPHA * 1.8 * amplitude_adjust, duration: EARLY_ACTIVATION, easing: Easing::Out });
            let s = tree.seq_then(s, 0.0);
            tree.seq_append_op(s, Op::FadeTo { alpha: VISUALIZER_DEFAULT_ALPHA, duration: beat_length, easing: Easing::None });
        }
        i.tasks.borrow_mut().push((at, Task::TrianglesKick { amplitude_adjust, kiai: b.effect.kiai }));
    }

    /// `Triangles = value` / `Ripple = value` are not used by the main menu.
    #[allow(dead_code)]
    fn transition_length() -> f64 {
        TRANSITION_LENGTH
    }

    /// lazer: `LogoVisualisation.VisualisationDrawNode.Draw`: the quads of the bars in window pixels, in the visualiser's `Kind::Quads` list.
    /// Call it after the frame's last `Tree::update`, with the node's `DrawInfo` and `DrawColourInfo` final.
    pub fn build_bars(&self, tree: &mut Tree) {
        let i = &self.0;
        let amplitudes = i.bars.borrow().amplitudes;
        build_visualiser_quads(tree, i.visualiser, &amplitudes);
    }

    /// The nodes the screen needs to place and show the logo.
    pub fn ripple_container(&self) -> NodeId {
        self.0.ripple_container
    }
}

/// `LogoVisualisation`: the bars' amplitudes (200 bars, five rounds around the circle in the drawing).
///
/// The model (the 50 ms amplitude sampling, the decay, the kiai halving) is `Visualisation::update`; the draw node's quads are made by
/// [`OsuLogo::build_bars`] into the node's `Kind::Quads` list.
pub struct Visualisation {
    pub amplitudes: [f32; BARS],
    index_offset: usize,
    next_update: Option<f64>,
}

pub const BARS: usize = 200;
/// `LogoVisualisation.visualiser_rounds`
const VISUALISER_ROUNDS: usize = 5;
/// `LogoVisualisation.bar_length`
const BAR_LENGTH: f32 = 600.0;
/// `LogoVisualisation.amplitude_dead_zone`
const AMPLITUDE_DEAD_ZONE: f32 = 1.0 / BAR_LENGTH;
const INDEX_CHANGE: usize = 5;
const DECAY_PER_MILLISECOND: f32 = 0.0024;
const TIME_BETWEEN_UPDATES: f64 = 50.0;

impl Visualisation {
    pub(crate) fn new() -> Visualisation {
        Visualisation { amplitudes: [0.0; BARS], index_offset: 0, next_update: None }
    }

    /// lazer: LogoVisualisation.updateAmplitudes (every 50 ms) and Update (the decay)
    /// `extra`: the bins of the amplitude sources added with `AddAmplitudeSource` (the welcome intro's piano), summed after the beat source's.
    pub(crate) fn update(&mut self, src: &BeatSource, extra: &[f32], time: f64, elapsed: f64) {
        let next = *self.next_update.get_or_insert(time + TIME_BETWEEN_UPDATES);
        if time >= next {
            // lazer: ScheduledDelegate.RunTaskInternal: the next execution is a period after this one's scheduled time; with
            // PerformRepeatCatchUpExecutions = false a time already past moves to a period after now
            let mut following = next + TIME_BETWEEN_UPDATES;
            if following < time {
                following = time + TIME_BETWEEN_UPDATES;
            }
            self.next_update = Some(following);
            let kiai_multiplier = if src.is_kiai_time() { 1.0 } else { 0.5 };
            for i in 0..BARS {
                let k = (i + self.index_offset) % BARS;
                // `temporalAmplitudes[k]`: zeroed, the beat source's bin added, then each source's
                let temporal = src.frequency_amplitudes.get(k).copied().unwrap_or(0.0) + extra.get(k).copied().unwrap_or(0.0);
                let target = temporal * kiai_multiplier;
                if target > self.amplitudes[i] {
                    self.amplitudes[i] = target;
                }
            }
            self.index_offset = (self.index_offset + INDEX_CHANGE) % BARS;
        }
        let decay = elapsed as f32 * DECAY_PER_MILLISECOND;
        for a in self.amplitudes.iter_mut() {
            *a -= decay * (*a + 0.03);
            if *a < 0.0 {
                *a = 0.0;
            }
        }
    }
}

/// lazer: `LogoVisualisation.VisualisationDrawNode.Draw`: the quads of the bars in window pixels, in the `Kind::Quads` list of `visualiser` (the
/// logo's `MenuLogoVisualisation` or the welcome intro's `LogoVisualisation`). Call it after the frame's last `Tree::update`, with the node's
/// `DrawInfo` and `DrawColourInfo` final.
pub(crate) fn build_visualiser_quads(tree: &mut Tree, visualiser: NodeId, amplitudes: &[f32; BARS]) {
    let di = tree.draw_info(visualiser);
    let ci = tree.draw_colour_info(visualiser);
    // Assuming the logo is a circle, we don't need a second dimension.
    let size = tree.draw_size(visualiser).x;
    // `Vector2 inflation = DrawInfo.MatrixInverse.ExtractScale().Xy`
    let scale = di.inverse.extract_scale();
    let inflation = [scale[0], scale[1]];
    let mut colour = ci.colour;
    // `colourInfo.ApplyChild(transparent_white)`: Color4.White.Opacity(0.2f)
    colour.apply_child(ColourInfo::from_color4(Color4::new(1.0, 1.0, 1.0, 0.2)));
    let blend = if ci.blending.destination == osu_ui::colour::BlendFactor::One { Blend::Additive } else { Blend::Alpha };
    let corner_colours = Corners { bl: colour.bl.0.to_array(), br: colour.br.0.to_array(), tr: colour.tr.0.to_array(), tl: colour.tl.0.to_array() };
    let quads = tree.quads_mut(visualiser);
    quads.clear();
    let deg = std::f32::consts::PI / 180.0;
    // `barSize.X`: the chord of one bar's angle
    let bar_width = size * (2.0 * (1.0 - (360.0f32 / BARS as f32 * deg).cos())).sqrt() / 2.0;
    for j in 0..VISUALISER_ROUNDS {
        for (n, &amplitude) in amplitudes.iter().enumerate() {
            if amplitude < AMPLITUDE_DEAD_ZONE {
                continue;
            }
            let rotation = (n as f32 / BARS as f32 * 360.0 + (j * 360) as f32 / VISUALISER_ROUNDS as f32) * deg;
            let (rotation_sin, rotation_cos) = (rotation.sin(), rotation.cos());
            // taking the cos and sin to the 0..1 range
            let position = v2(rotation_cos / 2.0 + 0.5, rotation_sin / 2.0 + 0.5) * size;
            let bar_length = BAR_LENGTH * amplitude;
            // the distance between the position and the sides of the bar
            let bottom_offset = v2(-rotation_sin * bar_width / 2.0, rotation_cos * bar_width / 2.0);
            // the distance between the bottom side of the bar and the top side
            let amplitude_offset = v2(rotation_cos * bar_length, rotation_sin * bar_length);
            let at = |p: Vec2| {
                let w = di.matrix.transform(p);
                [w.x, w.y]
            };
            let tl = position - bottom_offset;
            let bl = position + bottom_offset;
            let mut q = UiQuad::new(
                UiTexture::White,
                Corners { tl: at(tl), tr: at(tl + amplitude_offset), bl: at(bl), br: at(bl + amplitude_offset) },
                corner_colours,
            );
            // barSize by itself will make it smooth more in the X axis than in the Y axis, this reverts that: `Vector2.Divide(inflation, barSize.Yx)`
            q.inflation_percentage = [inflation[0] / bar_length, inflation[1] / bar_width];
            q.blend = blend;
            quads.push(q);
        }
    }
}
