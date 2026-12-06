//! The smaller pieces of the main menu screen: the side flashes, the hold-to-exit overlay, the parallax container, the volume scroll.
//!
//! lazer: osu.Game/Screens/Menu/MenuSideFlashes.cs MenuSideFlashes
//! lazer: osu.Game/Screens/Menu/HoldToExitGameOverlay.cs HoldToExitGameOverlay
//! lazer: osu.Game/Overlays/HoldToConfirmOverlay.cs HoldToConfirmOverlay
//! lazer: osu.Game/Graphics/Containers/HoldToConfirmContainer.cs HoldToConfirmContainer
//! lazer: osu.Game/Graphics/Containers/ParallaxContainer.cs ParallaxContainer
//! lazer: osu.Game/Overlays/Volume/ScrollAdjustsVolume.cs ScrollAdjustsVolume

use super::beat::{BeatSource, BeatSynced, NewBeat};
use super::events::{MainMenuEvent, Outbox};
use crate::actions::GlobalAction;
use osu_ui::*;
use std::cell::{Cell, RefCell};
use std::rc::Rc;

// ---- MenuSideFlashes ----

const AMPLITUDE_DEAD_ZONE: f32 = 0.25;
const ALPHA_MULTIPLIER: f32 = (1.0 - AMPLITUDE_DEAD_ZONE) / 0.55;
const KIAI_MULTIPLIER: f32 = (1.0 - AMPLITUDE_DEAD_ZONE * 0.95) / 0.8;
const BOX_FADE_IN_TIME: f64 = 65.0;
const BOX_WIDTH: f32 = 200.0;
const INTENSITY: f32 = 2.0;

/// `MenuSideFlashes`: two additive gradient boxes at the screen's edges that flash on the beat.
#[derive(Clone)]
pub struct SideFlashes(Rc<SideInner>);

struct SideInner {
    root: NodeId,
    left: NodeId,
    right: NodeId,
    beat: RefCell<BeatSynced>,
}

impl SideFlashes {
    pub fn new(tree: &mut Tree, parent: NodeId) -> SideFlashes {
        let root = tree.add(parent, Kind::Container);
        tree.set_type_name(root, "MenuSideFlashes");
        tree.set_relative_size_axes(root, Axes::BOTH);
        tree.set_size(root, v2(1.0, 1.0));
        tree.set_anchor(root, Anchor::CENTRE);
        tree.set_origin(root, Anchor::CENTRE);
        let mk = |tree: &mut Tree, anchor: Anchor, x: f32, left: bool| {
            let b = tree.add(root, Kind::Box);
            tree.set_anchor(b, anchor);
            tree.set_origin(b, anchor);
            tree.set_relative_size_axes(b, Axes::Y);
            tree.set_width(b, BOX_WIDTH * INTENSITY);
            tree.set_height(b, 1.5);
            tree.set_x(b, x);
            tree.set_alpha(b, 0.0);
            tree.set_blending(b, BlendingParameters::ADDITIVE);
            // updateColour: the base colour is `colours.Blue` (66ccff); a linear colour looks better in this case
            let base = Color4::new(0.4, 0.8, 1.0, 1.0);
            let dark = Color4::new(base.r, base.g, base.b, 0.0).to_linear();
            let light = Color4::new(base.r, base.g, base.b, 0.6).to_linear();
            let colour = if left { ColourInfo::gradient_horizontal(SrgbColour(light), SrgbColour(dark)) } else { ColourInfo::gradient_horizontal(SrgbColour(dark), SrgbColour(light)) };
            tree.set_colour(b, colour);
            b
        };
        let left = mk(tree, Anchor::CENTRE_LEFT, -BOX_WIDTH, true);
        let right = mk(tree, Anchor::CENTRE_RIGHT, BOX_WIDTH, false);
        SideFlashes(Rc::new(SideInner { root, left, right, beat: RefCell::new(BeatSynced::new(BOX_FADE_IN_TIME)) }))
    }

    pub fn node(&self) -> NodeId {
        self.0.root
    }

    /// `BeatSyncedContainer.Update`
    pub fn update(&self, tree: &mut Tree, src: &BeatSource, time: f64, rate: f64) {
        let i = &self.0;
        if !tree.node(i.root).is_present() {
            return;
        }
        let beat = i.beat.borrow_mut().update(src, time, rate);
        if let Some(b) = beat {
            tree.begin_delayed_sequence(i.root, b.sequence_delay, true);
            self.on_new_beat(tree, b);
            tree.end_delayed_sequence(i.root, b.sequence_delay, true);
        }
    }

    /// lazer: MenuSideFlashes.OnNewBeat
    fn on_new_beat(&self, tree: &mut Tree, b: NewBeat) {
        let i = &self.0;
        if b.beat_index < 0 {
            return;
        }
        let kiai = b.effect.kiai;
        if if kiai { b.beat_index % 2 == 0 } else { b.beat_index % b.timing.numerator == 0 } {
            self.flash(tree, i.left, b.timing.beat_length, kiai, b.amplitudes.left);
        }
        if if kiai { b.beat_index % 2 == 1 } else { b.beat_index % b.timing.numerator == 0 } {
            self.flash(tree, i.right, b.timing.beat_length, kiai, b.amplitudes.right);
        }
    }

    fn flash(&self, tree: &mut Tree, d: NodeId, beat_length: f64, kiai: bool, channel: f32) {
        let alpha = (0.1 + (channel - AMPLITUDE_DEAD_ZONE) / if kiai { KIAI_MULTIPLIER } else { ALPHA_MULTIPLIER }).clamp(0.1, 1.0);
        let s = tree.apply_op(d, Op::FadeTo { alpha, duration: BOX_FADE_IN_TIME, easing: Easing::None });
        let s = tree.seq_then(s, 0.0);
        tree.seq_append_op(s, Op::FadeOut { duration: beat_length, easing: Easing::In });
    }
}

// ---- HoldToExitGameOverlay ----

/// `HoldToExitGameOverlay`'s final fill (`base(0.7f)`).
const FINAL_FILL_ALPHA: f64 = 0.7;
/// `HoldToConfirmContainer.fadeout_delay`
const FADEOUT_DELAY: f64 = 200.0;

#[derive(Clone, Copy, Debug)]
enum Phase {
    Idle,
    /// `TransformBindableTo(progress, 1, delay * (1 - progress), Easing.Out)` started at `start` from `from`
    Confirm { start: f64, from: f64, duration: f64 },
    /// `TransformBindableTo(progress, progress).Delay(200).TransformBindableTo(progress, 0, 200, InSine)` started at `start`
    Abort { start: f64, value: f64, old: Option<(f64, f64, f64)> },
}

struct HoldInner {
    root: NodeId,
    overlay: NodeId,
    /// `UIHoldActivationDelay`
    delay: Cell<f64>,
    progress: Cell<f64>,
    confirming: Cell<bool>,
    fired: Cell<bool>,
    phase: Cell<Phase>,
    /// the values `Progress` took in the last `update` (each one fired `ValueChanged`)
    values: RefCell<Vec<f64>>,
    /// `Action` ran since the last `take_fired`
    fire: Cell<bool>,
    out: Outbox,
}

/// The `HoldToExitGameOverlay`: hold Back to exit the game.
#[derive(Clone)]
pub struct HoldToExit(Rc<HoldInner>);

impl HoldToExit {
    pub fn new(tree: &mut Tree, input: &mut InputManager, parent: NodeId, out: &Outbox, hold_activation_delay: f64) -> HoldToExit {
        let root = tree.add(parent, Kind::Container);
        tree.set_type_name(root, "HoldToExitGameOverlay");
        tree.set_relative_size_axes(root, Axes::BOTH);
        tree.set_size(root, v2(1.0, 1.0));
        tree.set_always_present(root, true);
        let overlay = tree.add(root, Kind::Box);
        tree.set_alpha(overlay, 0.0);
        tree.set_colour(overlay, ColourInfo::from_color4(Color4::new(0.0, 0.0, 0.0, 1.0)));
        tree.set_relative_size_axes(overlay, Axes::BOTH);
        tree.set_size(overlay, v2(1.0, 1.0));
        tree.set_input(root, InputProps { handle_non_positional_input: true, key_binding_handler: true, ..InputProps::DEFAULT });
        let h = HoldToExit(Rc::new(HoldInner {
            root,
            overlay,
            delay: Cell::new(hold_activation_delay),
            progress: Cell::new(0.0),
            confirming: Cell::new(false),
            fired: Cell::new(false),
            phase: Cell::new(Phase::Idle),
            values: RefCell::new(Vec::new()),
            fire: Cell::new(false),
            out: out.clone(),
        }));
        let me = h.clone();
        input.set_handler(
            root,
            Box::new(move |_tree, _ctx, ev| match &ev.kind {
                // lazer: HoldToExitGameOverlay.OnPressed
                EventKind::KeyBindingPress { action, repeat } => {
                    if *repeat {
                        return false;
                    }
                    if *action == GlobalAction::Back.id() {
                        me.begin_confirm(ev.time);
                        return true;
                    }
                    false
                }
                // lazer: HoldToExitGameOverlay.OnReleased
                EventKind::KeyBindingRelease { action } => {
                    if *action == GlobalAction::Back.id() && !me.0.fired.get() {
                        me.abort_confirm(ev.time);
                    }
                    false
                }
                _ => false,
            }),
        );
        h
    }

    pub fn node(&self) -> NodeId {
        self.0.root
    }

    pub fn progress(&self) -> f64 {
        self.0.progress.get()
    }

    /// The player changed `UIHoldActivationDelay` (a hold already under way finishes at the old length).
    pub fn set_delay(&self, ms: f64) {
        self.0.delay.set(ms);
    }

    pub fn delay(&self) -> f64 {
        self.0.delay.get()
    }

    pub fn fired(&self) -> bool {
        self.0.fired.get()
    }

    /// The values `Progress` took in the last `update` (each one a `ValueChanged`), oldest first.
    pub fn take_values(&self) -> Vec<f64> {
        std::mem::take(&mut *self.0.values.borrow_mut())
    }

    /// `Action` ran (a full hold)
    pub fn take_fired(&self) -> bool {
        self.0.fire.replace(false)
    }

    /// lazer: HoldToConfirmContainer.BeginConfirm (`AllowMultipleFires` is true for this overlay)
    fn begin_confirm(&self, time: f64) {
        let i = &self.0;
        if i.confirming.get() {
            return;
        }
        i.confirming.set(true);
        let from = i.progress.get();
        i.phase.set(Phase::Confirm { start: time, from, duration: i.delay.get() * (1.0 - from) });
    }

    /// lazer: HoldToExitGameOverlay.Abort / HoldToConfirmContainer.AbortConfirm
    pub fn abort(&self, time: f64) {
        self.abort_confirm(time);
    }

    fn abort_confirm(&self, time: f64) {
        let i = &self.0;
        if !i.confirming.get() {
            return;
        }
        i.confirming.set(false);
        i.fired.set(false);
        // the running confirm transform is still applied in the frame of the abort, before the new one
        let old = match i.phase.get() {
            Phase::Confirm { start, from, duration } => Some((start, from, duration)),
            _ => None,
        };
        i.phase.set(Phase::Abort { start: time, value: i.progress.get(), old });
    }

    fn set_progress(&self, tree: &mut Tree, v: f64) {
        let i = &self.0;
        if i.progress.get() == v {
            return;
        }
        i.progress.set(v);
        i.values.borrow_mut().push(v);
        // HoldToConfirmOverlay: `Progress.ValueChanged`
        let target = v * FINAL_FILL_ALPHA;
        i.out.set_global_volume(1.0 - target);
        i.out.push(MainMenuEvent::HoldVolume(1.0 - target));
        tree.set_alpha(i.overlay, target as f32);
    }

    /// One frame: the progress transform.
    pub fn update(&self, tree: &mut Tree, time: f64) {
        let i = &self.0;
        match i.phase.get() {
            Phase::Idle => {}
            Phase::Confirm { start, from, duration } => {
                let v = confirm_value(time, start, from, duration);
                self.set_progress(tree, v);
                if time >= start + duration && !i.fired.get() {
                    // `OnComplete(_ => Confirm())`
                    i.fired.set(true);
                    i.fire.set(true);
                }
            }
            Phase::Abort { start, value, old } => {
                if let Some((s, f, d)) = old {
                    let v = confirm_value(time, s, f, d);
                    self.set_progress(tree, v);
                    i.phase.set(Phase::Abort { start, value, old: None });
                }
                let v = if time < start + FADEOUT_DELAY {
                    value
                } else if time < start + FADEOUT_DELAY + FADEOUT_DELAY {
                    let x = (time - start - FADEOUT_DELAY) / FADEOUT_DELAY;
                    value + (0.0 - value) * Easing::InSine.apply(x)
                } else {
                    0.0
                };
                self.set_progress(tree, v);
                if time >= start + FADEOUT_DELAY * 2.0 {
                    i.phase.set(Phase::Idle);
                }
            }
        }
    }
}

fn confirm_value(time: f64, start: f64, from: f64, duration: f64) -> f64 {
    if time >= start + duration {
        return 1.0;
    }
    let x = ((time - start) / duration).clamp(0.0, 1.0);
    from + (1.0 - from) * Easing::Out.apply(x)
}

// ---- ParallaxContainer ----

const PARALLAX_DURATION: f64 = 100.0;
/// `OsuSetting.MenuParallaxScale` default
const PARALLAX_SCALE: f32 = 1.0;

/// `ParallaxContainer`: a container whose content moves a little against the mouse.
#[derive(Clone)]
pub struct Parallax {
    pub root: NodeId,
    pub content: NodeId,
    amount: f32,
}

impl Parallax {
    pub fn new(tree: &mut Tree, parent: NodeId, amount: f32) -> Parallax {
        let root = tree.add(parent, Kind::Container);
        tree.set_type_name(root, "ParallaxContainer");
        tree.set_relative_size_axes(root, Axes::BOTH);
        tree.set_size(root, v2(1.0, 1.0));
        let content = tree.add(root, Kind::Container);
        tree.set_relative_size_axes(content, Axes::BOTH);
        tree.set_size(content, v2(1.0, 1.0));
        tree.set_anchor(content, Anchor::CENTRE);
        tree.set_origin(content, Anchor::CENTRE);
        Parallax { root, content, amount }
    }

    /// lazer: ParallaxContainer.Update. `mouse` is the screen-space mouse position, `elapsed` the frame time.
    pub fn update(&self, tree: &mut Tree, mouse: Option<Vec2>, elapsed: f64) {
        let amount = self.amount * PARALLAX_SCALE;
        let pos = tree.node(self.content).position;
        let scale_now = tree.node(self.content).scale;
        if amount == 0.0 && pos == Vec2::ZERO && scale_now == Vec2::ONE {
            return;
        }
        let mut offset = Vec2::ZERO;
        let scale = v2(1.0 + amount.abs(), 1.0 + amount.abs());
        if let Some(m) = mouse {
            let size_div2 = tree.draw_size(self.root) * 0.5;
            let mut rel = tree.to_local_space(self.root, m) - size_div2;
            // lazer: Interpolation.Damp(0, 1, 0.999, |x|)
            let damp = |x: f32| (x.signum() * (1.0 - 0.999f64.powf(x.abs() as f64)) as f32) * if x == 0.0 { 0.0 } else { 1.0 };
            rel.x = damp(rel.x);
            rel.y = damp(rel.y);
            offset = rel * size_div2 * amount;
        }
        let elapsed = elapsed.clamp(0.0, PARALLAX_DURATION);
        let almost = |a: Vec2, b: Vec2| (a.x - b.x).abs() <= 1e-3 && (a.y - b.y).abs() <= 1e-3;
        let value_at = |from: Vec2, to: Vec2, end: f64| -> Vec2 {
            if from == to || elapsed == 0.0 {
                return from;
            }
            let t = (elapsed / end).clamp(0.0, 1.0);
            let e = Easing::OutQuint.apply(t) as f32;
            from + (to - from) * e
        };
        let new_pos = if almost(pos, offset) { offset } else { value_at(pos, offset, PARALLAX_DURATION) };
        let new_scale = if almost(scale_now, scale) { scale } else { value_at(scale_now, scale, 1000.0) };
        if new_pos != pos {
            tree.set_position(self.content, new_pos);
        }
        if new_scale != scale_now {
            tree.set_scale(self.content, new_scale);
        }
    }
}

// ---- ScrollAdjustsVolume ----

/// `ScrollAdjustsVolume`: scrolling anywhere asks the app to adjust the volume.
pub fn add_scroll_adjusts_volume(tree: &mut Tree, input: &mut InputManager, parent: NodeId, out: &Outbox) -> NodeId {
    let n = tree.add(parent, Kind::Container);
    tree.set_type_name(n, "ScrollAdjustsVolume");
    tree.set_relative_size_axes(n, Axes::BOTH);
    tree.set_size(n, v2(1.0, 1.0));
    tree.set_input(n, InputProps { handle_positional_input: true, ..InputProps::DEFAULT });
    let out = out.clone();
    input.set_handler(
        n,
        Box::new(move |_tree, _ctx, ev| match &ev.kind {
            EventKind::Scroll { delta, precise } => {
                if delta.y == 0.0 {
                    return false;
                }
                out.push(MainMenuEvent::AdjustVolume { delta: delta.y, precise: *precise });
                true
            }
            _ => false,
        }),
    );
    n
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The hold fills along `Easing.Out` over the activation delay and fires at the end (the oracle's `main-menu-quit` probes).
    #[test]
    fn confirm_follows_out_easing() {
        assert!((confirm_value(1020.0, 1000.0, 0.0, 200.0) - 0.19).abs() < 1e-12);
        assert!((confirm_value(1100.0, 1000.0, 0.0, 200.0) - 0.75).abs() < 1e-12);
        assert_eq!(confirm_value(1200.0, 1000.0, 0.0, 200.0), 1.0);
    }

    #[test]
    fn a_short_hold_fades_back() {
        let mut tree = Tree::new();
        let mut input = InputManager::new();
        let root = tree.root();
        let out = Outbox::default();
        let h = HoldToExit::new(&mut tree, &mut input, root, &out, 200.0);
        h.begin_confirm(0.0);
        h.update(&mut tree, 100.0);
        assert!((h.progress() - 0.75).abs() < 1e-12);
        h.abort_confirm(100.0);
        h.update(&mut tree, 100.0);
        h.update(&mut tree, 300.0);
        assert!((h.progress() - 0.75).abs() < 1e-9 || h.progress() < 0.75);
        h.update(&mut tree, 600.0);
        assert_eq!(h.progress(), 0.0);
        assert!(!h.fired());
    }
}
