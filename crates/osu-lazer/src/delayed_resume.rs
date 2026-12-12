//! `DelayedResumeOverlay`: after Continue, the play waits out a 2 s countdown (3, 2, 1, go) instead of asking for a click on the
//! orange cursor, and resumes exactly when the count reaches zero.
//!
//! lazer: osu.Game/Screens/Play/DelayedResumeOverlay.cs DelayedResumeOverlay (the whole countdown),
//! osu.Game/Screens/Play/ResumeOverlay.cs ResumeOverlay (the base: the (empty) message, `ReceivePositionalInputAt`)
//! lazer: osu.Game.Rulesets.Osu/UI/DrawableOsuRuleset.cs DrawableOsuRuleset.CreateResumeOverlay (Autopilot and Touch Device
//! pick this overlay, scaled 0.65; every other osu! play gets `OsuResumeOverlay`)
//!
//! Labels: PROVEN against `reference/golden/resume/resume-delayed.json` (`tests/it/delayed_resume_oracle.rs`: the whole subtree
//! at 17 times, the `Gameplay/resume-countdown` samples and the gameplay clock staying stopped until the count reaches zero).

use crate::button::ButtonAction;
use crate::colour::OsuColour;
use crate::report::{Reporter, SamplePlay};
use crate::song_select::theme::OverlayColourProvider;
use crate::text::init_osu_sprite_text;
use osu_ui::*;
use std::cell::{Cell, RefCell};
use std::rc::Rc;

/// lazer: DelayedResumeOverlay.outer_size
const OUTER_SIZE: f32 = 200.0;
/// lazer: DelayedResumeOverlay.inner_size
const INNER_SIZE: f32 = 150.0;
/// lazer: DelayedResumeOverlay.progress_stroke_width
const PROGRESS_STROKE_WIDTH: f32 = 7.0;
/// lazer: DelayedResumeOverlay.progress_size (`inner_size + progress_stroke_width / 2`)
const PROGRESS_SIZE: f32 = INNER_SIZE + PROGRESS_STROKE_WIDTH / 2.0;
/// lazer: DelayedResumeOverlay.countdown_time (ms)
const COUNTDOWN_TIME: f64 = 2000.0;
/// lazer: DelayedResumeOverlay.total_count
const TOTAL_COUNT: i32 = 3;
/// lazer: DelayedResumeOverlay.load (`audio.Samples.Get(@"Gameplay/resume-countdown")`)
const COUNTDOWN_SAMPLE: &str = "Gameplay/resume-countdown";

struct Inner {
    node: NodeId,
    /// `outerContent`
    outer: NodeId,
    /// `innerContent`
    inner_content: NodeId,
    /// `countdownBackground`
    background: NodeId,
    /// `countdownComponents`
    components: NodeId,
    /// `countdownProgress`
    progress: NodeId,
    /// `countdownText`
    text: NodeId,
    /// the `Circle`s whose `CircularContainer.Update` sets the corner radius each frame
    circulars: Vec<NodeId>,
    /// `State.Value == Visible`
    visible: Cell<bool>,
    /// `countdownComplete`
    complete: Cell<bool>,
    /// `countdownCount`
    count: Cell<Option<i32>>,
    /// `countdownStartTime`
    start: Cell<f64>,
    /// frames for which the circles' `CircularContainer.Update` has not run yet after `Show` (the oracle has their corner
    /// radius at 0 at the first two snapshots after the show, 5004 ms included)
    circulars_delay: Cell<u8>,
    /// `ResumeAction`
    on_resume: RefCell<ButtonAction>,
}

/// A `DelayedResumeOverlay` in the tree. Cloning gives another handle to the same overlay.
#[derive(Clone)]
pub struct DelayedResumeOverlay {
    i: Rc<Inner>,
}

impl DelayedResumeOverlay {
    pub fn node(&self) -> NodeId {
        self.i.node
    }

    pub fn outer_node(&self) -> NodeId {
        self.i.outer
    }

    pub fn inner_content_node(&self) -> NodeId {
        self.i.inner_content
    }

    pub fn background_node(&self) -> NodeId {
        self.i.background
    }

    pub fn components_node(&self) -> NodeId {
        self.i.components
    }

    pub fn progress_node(&self) -> NodeId {
        self.i.progress
    }

    pub fn text_node(&self) -> NodeId {
        self.i.text
    }

    /// `State.Value == Visible`
    pub fn is_visible(&self) -> bool {
        self.i.visible.get()
    }

    /// `countdownComplete`
    pub fn is_complete(&self) -> bool {
        self.i.complete.get()
    }

    /// The `Circle`s' `CircularContainer.Update`; call after `Tree::update` each frame the overlay is up.
    pub fn update_circulars(&self, tree: &mut Tree) {
        let delay = self.i.circulars_delay.get();
        if delay > 0 {
            self.i.circulars_delay.set(delay - 1);
            return;
        }
        crate::argon::pieces::update_circulars(tree, &self.i.circulars);
    }

    /// `RequestResume` + `Show()`: `PopIn` at time `t` (the tree's clock must stand at `t`).
    // lazer: DelayedResumeOverlay.PopIn
    pub fn show(&self, tree: &mut Tree, t: f64) {
        let i = &self.i;
        if i.visible.get() {
            return;
        }
        i.visible.set(true);
        let mut input = tree.node(i.node).input;
        input.propagate_input = true;
        tree.set_input(i.node, input);
        // a faded-out overlay (alpha 0) must be present for its fade-in to run, and starts it at alpha 0 exactly as lazer's does
        tree.set_presence_override(i.node, Some(true));
        // this.FadeIn() (instant)
        tree.apply_op(i.node, Op::FadeIn { duration: 0.0, easing: Easing::None });

        // outerContent.FadeIn().ScaleTo(Vector2.Zero).Then().ScaleTo(Vector2.One, 200, Easing.OutQuint)
        let s = tree.apply_op(i.outer, Op::FadeIn { duration: 0.0, easing: Easing::None });
        tree.seq_append_op(s, Op::ScaleTo { scale: v2(0.0, 0.0), duration: 0.0, easing: Easing::None });
        tree.seq_then(s, 0.0);
        tree.seq_append_op(s, Op::ScaleTo { scale: v2(1.0, 1.0), duration: 200.0, easing: Easing::OutQuint });

        // innerContent.FadeIn().ScaleTo(Vector2.Zero).Then().ScaleTo(Vector2.One, 400, Easing.OutElasticHalf)
        let s = tree.apply_op(i.inner_content, Op::FadeIn { duration: 0.0, easing: Easing::None });
        tree.seq_append_op(s, Op::ScaleTo { scale: v2(0.0, 0.0), duration: 0.0, easing: Easing::None });
        tree.seq_then(s, 0.0);
        tree.seq_append_op(s, Op::ScaleTo { scale: v2(1.0, 1.0), duration: 400.0, easing: Easing::OutElasticHalf });

        // countdownComponents.FadeOut().Delay(50).FadeTo(1, 100)
        let s = tree.apply_op(i.components, Op::FadeOut { duration: 0.0, easing: Easing::None });
        tree.seq_delay(s, 50.0);
        tree.seq_append_op(s, Op::FadeTo { alpha: 1.0, duration: 100.0, easing: Easing::None });

        tree.set_progress(i.progress, 0.0);

        // countdownBackground.FadeIn() / countdownText.FadeIn() / countdownText.Text = string.Empty
        tree.apply_op(i.background, Op::FadeIn { duration: 0.0, easing: Easing::None });
        tree.apply_op(i.text, Op::FadeIn { duration: 0.0, easing: Easing::None });
        tree.set_text(i.text, "");

        // countdownProgress.FadeIn().ScaleTo(1)
        let s = tree.apply_op(i.progress, Op::FadeIn { duration: 0.0, easing: Easing::None });
        tree.seq_append_op(s, Op::ScaleTo { scale: v2(1.0, 1.0), duration: 0.0, easing: Easing::None });

        i.complete.set(false);
        i.count.set(None);
        i.start.set(t + 200.0);
        i.circulars_delay.set(2);
    }

    /// `CancelResume` / `Hide()` (and `Resume()`'s own hide): `PopOut`.
    // lazer: DelayedResumeOverlay.PopOut
    pub fn hide(&self, tree: &mut Tree) {
        let i = &self.i;
        if !i.visible.get() {
            return;
        }
        i.visible.set(false);
        let mut input = tree.node(i.node).input;
        input.propagate_input = false;
        tree.set_input(i.node, input);
        tree.set_presence_override(i.node, None);

        // this.Delay(300).FadeOut() (the fade itself is instant)
        let s = tree.delay(i.node, 300.0);
        tree.seq_append_op(s, Op::FadeOut { duration: 0.0, easing: Easing::None });

        tree.apply_op(i.outer, Op::FadeOut { duration: 0.0, easing: Easing::None });
        tree.apply_op(i.background, Op::FadeOut { duration: 0.0, easing: Easing::None });
        tree.apply_op(i.text, Op::FadeOut { duration: 0.0, easing: Easing::None });

        if i.complete.get() {
            // countdownProgress.ScaleTo(2f, 300, Easing.OutQuint) and .FadeOut(300, Easing.OutQuint), in parallel
            tree.apply_op(i.progress, Op::ScaleTo { scale: v2(2.0, 2.0), duration: 300.0, easing: Easing::OutQuint });
            tree.apply_op(i.progress, Op::FadeOut { duration: 300.0, easing: Easing::OutQuint });
        } else {
            tree.apply_op(i.progress, Op::FadeOut { duration: 0.0, easing: Easing::None });
        }
    }

    /// `Update`'s countdown work at time `t`: fill the ring, step the number, play the sample, and at zero `Resume()`
    /// (the `ResumeAction` first, then the hide). Nothing else asks it anything: no click or key skips the countdown
    /// (only `Hide()` from a fresh pause does, through the host).
    // lazer: DelayedResumeOverlay.Update / updateCountdown
    pub fn update(&self, tree: &mut Tree, t: f64, reporter: &mut dyn Reporter) {
        let i = &self.i;
        if !i.visible.get() || i.complete.get() || t < i.start.get() {
            return;
        }

        let start = i.start.get();
        // Math.Clamp((Time.Current - countdownStartTime) / countdown_time, 0, countdown_time)
        let amount = ((t - start) / COUNTDOWN_TIME).clamp(0.0, COUNTDOWN_TIME);
        let new_count = (TOTAL_COUNT - (amount * TOTAL_COUNT as f64).floor() as i32).clamp(0, TOTAL_COUNT);

        tree.set_progress(i.progress, amount);
        let scale_x = tree.node(i.progress).scale.x;
        tree.set_inner_radius(i.progress, PROGRESS_STROKE_WIDTH / PROGRESS_SIZE / scale_x);

        tree.set_alpha(i.node, 0.2 + 0.8 * new_count as f32 / TOTAL_COUNT as f32);

        if i.count.get() != Some(new_count) {
            if new_count > 0 {
                tree.set_text(i.text, new_count.max(1).to_string().as_str());
                // countdownText.ScaleTo(0.25f).Then().ScaleTo(1, 200, Easing.OutQuint)
                let s = tree.apply_op(i.text, Op::ScaleTo { scale: v2(0.25, 0.25), duration: 0.0, easing: Easing::None });
                tree.seq_then(s, 0.0);
                tree.seq_append_op(s, Op::ScaleTo { scale: v2(1.0, 1.0), duration: 200.0, easing: Easing::OutQuint });

                // outerContent.Delay(25).Then().ScaleTo(1.05f, 100).Then().ScaleTo(1f, 200, Easing.Out)
                let s = tree.delay(i.outer, 25.0);
                tree.seq_append_op(s, Op::ScaleTo { scale: v2(1.05, 1.05), duration: 100.0, easing: Easing::None });
                tree.seq_then(s, 0.0);
                tree.seq_append_op(s, Op::ScaleTo { scale: v2(1.0, 1.0), duration: 200.0, easing: Easing::Out });

                // countdownBackground.FlashColour(colourProvider.Background3, 400, Easing.Out)
                tree.apply_op(i.background, Op::FlashColour { colour: ColourInfo::from_color4(OverlayColourProvider::PURPLE.background3()), duration: 400.0, easing: Easing::Out });
            }

            // chan.Frequency.Value = newCount == 0 ? 0.5f : 1; chan.Play()
            let mut sample = SamplePlay::new(COUNTDOWN_SAMPLE);
            sample.frequency = if new_count == 0 { 0.5 } else { 1.0 };
            sample.report(reporter);
        }

        i.count.set(Some(new_count));

        if new_count == 0 {
            i.complete.set(true);
            // Resume(): ResumeAction?.Invoke(), then Hide()
            (i.on_resume.borrow_mut())(tree, reporter);
            self.hide(tree);
        }
    }
}

/// `new DelayedResumeOverlay()` added to `parent`, scaled as `new DelayedResumeOverlay { Scale = 0.65 }` does it for osu!
/// (the only scale lazer's osu! ruleset gives it); `on_resume` is the `ResumeAction`. The overlay starts hidden, in the
/// finished state of its initial `PopOut` (`VisibilityContainer.LoadAsyncComplete`).
pub fn add_delayed_resume_overlay(tree: &mut Tree, input: &mut InputManager, parent: NodeId, on_resume: ButtonAction) -> DelayedResumeOverlay {
    let provider = OverlayColourProvider::PURPLE;
    let node = tree.add(parent, Kind::Container);
    tree.set_type_name(node, "DelayedResumeOverlay");
    tree.set_relative_size_axes(node, Axes::BOTH);
    tree.set_width(node, 1.0);
    tree.set_height(node, 1.0);
    tree.set_anchor(node, Anchor::CENTRE);
    tree.set_origin(node, Anchor::CENTRE);
    // lazer: DrawableOsuRuleset.CreateResumeOverlay: new DelayedResumeOverlay { Scale = new Vector2(0.65f) }
    tree.set_scale(node, v2(0.65, 0.65));
    tree.set_alpha(node, 0.0);

    // ResumeOverlay.load: the message (DelayedResumeOverlay.Message is string.Empty)
    let colours = OsuColour::new();
    let message = tree.add(node, Kind::Text);
    init_osu_sprite_text(tree, message);
    tree.set_text(message, "");
    tree.set_font(message, OsuFont::get_font(Typeface::Torus, 30.0, FontWeight::Regular, false, false));
    tree.set_relative_position_axes(message, Axes::BOTH);
    tree.set_y(message, 0.4);
    tree.set_spacing(message, v2(5.0, 0.0));
    tree.set_origin(message, Anchor::TOP_CENTRE);
    tree.set_anchor(message, Anchor::TOP_CENTRE);
    tree.set_colour(message, ColourInfo::from_color4(colours.yellow));
    tree.set_shadow_colour(message, Color4::new(0.0, 0.0, 0.0, 0.25));

    let mut circulars: Vec<NodeId> = Vec::new();

    // outerContent: a Circle of outer_size in Background6, centred
    let outer = crate::argon::pieces::add_circle(tree, node, &mut circulars);
    tree.set_anchor(outer, Anchor::CENTRE);
    tree.set_origin(outer, Anchor::CENTRE);
    tree.set_size(outer, v2(OUTER_SIZE, OUTER_SIZE));
    tree.set_colour(outer, ColourInfo::from_color4(provider.background6()));
    tree.set_alpha(outer, 0.0);

    // innerContent: a centred container over the whole overlay
    let inner_content = tree.add(node, Kind::Container);
    tree.set_anchor(inner_content, Anchor::CENTRE);
    tree.set_origin(inner_content, Anchor::CENTRE);
    tree.set_relative_size_axes(inner_content, Axes::BOTH);

    // countdownBackground: a Circle of inner_size in Background4, centred
    let background = crate::argon::pieces::add_circle(tree, inner_content, &mut circulars);
    tree.set_anchor(background, Anchor::CENTRE);
    tree.set_origin(background, Anchor::CENTRE);
    tree.set_size(background, v2(INNER_SIZE, INNER_SIZE));
    tree.set_colour(background, ColourInfo::from_color4(provider.background4()));
    tree.set_alpha(background, 0.0);

    // countdownComponents: a container over innerContent holding the ring and the number
    let components = tree.add(inner_content, Kind::Container);
    tree.set_relative_size_axes(components, Axes::BOTH);

    // countdownProgress: CircularProgress of progress_size, RoundedCaps, the ring's stroke as its inner radius
    let progress = tree.add(components, Kind::CircularProgress);
    tree.set_anchor(progress, Anchor::CENTRE);
    tree.set_origin(progress, Anchor::CENTRE);
    tree.set_size(progress, v2(PROGRESS_SIZE, PROGRESS_SIZE));
    tree.set_inner_radius(progress, PROGRESS_STROKE_WIDTH / PROGRESS_SIZE);
    tree.set_rounded_caps(progress, true);
    tree.set_alpha(progress, 0.0);

    // countdownText: OsuSpriteText, Torus 70 Light, UseFullGlyphHeight = false, AlwaysPresent = true
    let text = tree.add(components, Kind::Text);
    init_osu_sprite_text(tree, text);
    tree.set_anchor(text, Anchor::CENTRE);
    tree.set_origin(text, Anchor::CENTRE);
    tree.set_use_full_glyph_height(text, false);
    tree.set_always_present(text, true);
    tree.set_font(text, OsuFont::get_font(Typeface::Torus, 70.0, FontWeight::Light, false, false));
    tree.set_alpha(text, 0.0);

    let overlay = DelayedResumeOverlay {
        i: Rc::new(Inner {
            node,
            outer,
            inner_content,
            background,
            components,
            progress,
            text,
            circulars,
            visible: Cell::new(false),
            complete: Cell::new(false),
            count: Cell::new(None),
            start: Cell::new(0.0),
            circulars_delay: Cell::new(0),
            on_resume: RefCell::new(on_resume),
        }),
    };

    // ResumeOverlay.ReceivePositionalInputAt => true (the overlay takes the pointer while it is up, as OsuResumeOverlay's
    // root does); VisibilityContainer: no input while hidden
    tree.set_input(node, InputProps { handle_positional_input: true, receive_positional_everywhere: true, propagate_input: false, ..InputProps::DEFAULT });
    input.set_handler(
        node,
        Box::new(move |_, _, ev| matches!(ev.kind, EventKind::Hover | EventKind::MouseDown { .. } | EventKind::MouseUp { .. })),
    );
    overlay
}
