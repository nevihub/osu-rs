//! `PopupDialog`, `PopupDialogOkButton` / `PopupDialogCancelButton`, `ConfirmExitDialog` and the `DialogOverlay` that shows them.
//!
//! lazer: osu.Game/Overlays/Dialog/PopupDialog.cs PopupDialog, PopupDialogButton.cs, PopupDialogOkButton.cs, PopupDialogCancelButton.cs
//! lazer: osu.Game/Screens/Menu/ConfirmExitDialog.cs ConfirmExitDialog
//! lazer: osu.Game/Overlays/DialogOverlay.cs DialogOverlay, osu.Game/Graphics/Containers/OsuFocusedOverlayContainer.cs
//! framework: osu.Framework/Graphics/Containers/VisibilityContainer.cs, OverlayContainer.cs, FocusedOverlayContainer.cs
//!
//! lazer: osu.Game/Overlays/Dialog/PopupDialogDangerousButton.cs, DeletionDialog.cs, osu.Game/Graphics/Containers/HoldToConfirmContainer.cs
//! (the hold-to-confirm: STRONG, read in the source; the oracle has no deletion dialog target).
//!
//! Not modelled (`shortcut:`): localisation (the English strings), the music duck of `DialogOverlay.PopIn` (the host gets
//! [`DialogEvent::Duck`]), the focus change of `FocusedOverlayContainer.PopIn` (key input reaches the overlay by its key-binding handler, as
//! lazer's does without a focused drawable), and `BlockNonPositionalInput` of the overlay (every key and every key action is taken by the
//! overlay while it is visible, which has the same effect for the screens under it).

use crate::actions::GlobalAction;
use crate::button::{add_dialog_button, ButtonAction, ButtonKind, DialogButton};
use crate::colour::{from_hex, opacity, OsuColour};
use crate::hover::{HoverSampleSet, LastHoverPlayback};
use crate::report::{Reporter, SamplePlay};
use crate::results::accuracy::Fixups;
use crate::text::{add_osu_text_flow, osu_text_flow_add_text};
use osu_ui::*;
use std::cell::{Cell, RefCell};
use std::rc::Rc;

/// lazer: PopupDialog.ENTER_DURATION / EXIT_DURATION
pub const ENTER_DURATION: f64 = 500.0;
pub const EXIT_DURATION: f64 = 500.0;

const RING_SIZE: f32 = 100.0;
const RING_MINIFIED_SIZE: f32 = 20.0;
/// lazer: DialogOverlay's `dialogContainer.Width`
const DIALOG_WIDTH: f32 = 500.0;

/// What the host does about the overlay (besides what the tree shows).
#[derive(Clone, Debug, PartialEq)]
pub enum DialogEvent {
    /// `DialogOverlay.PopIn`: `musicController.Duck(DuckVolumeTo = 1, 100 ms)`; `false`: the duck is released (`PopOut`).
    Duck(bool),
}

/// Which `PopupDialogButton` subclass.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum PopupButtonKind {
    /// `PopupDialogOkButton`: pink, `HoverSampleSet.DialogOk`
    Ok,
    /// `PopupDialogCancelButton`: blue, `HoverSampleSet.DialogCancel`
    Cancel,
    /// `PopupDialogDangerousButton`: red, `HoverSampleSet.Button`; its action runs after a 500 ms hold (`HoldToConfirmContainer`)
    Dangerous,
}

/// A button as the dialog's `Buttons` setter takes it.
pub struct ButtonSpec {
    pub kind: PopupButtonKind,
    pub text: String,
    /// `PopupDialogButton.Action`
    pub action: Option<ButtonAction>,
    /// `PopupDialogButton.HideDialogOnAction`
    pub hide_dialog_on_action: bool,
}

impl ButtonSpec {
    pub fn new(kind: PopupButtonKind, text: &str, action: Option<ButtonAction>) -> ButtonSpec {
        ButtonSpec { kind, text: text.to_string(), action, hide_dialog_on_action: true }
    }
}

type StateHandler = Rc<dyn Fn(&mut Tree, bool, &mut dyn Reporter)>;

struct DialogInner {
    node: NodeId,
    content: NodeId,
    ring: NodeId,
    icon: NodeId,
    flash_layer: NodeId,
    main_content: NodeId,
    buttons: RefCell<Vec<(DialogButton, PopupButtonKind)>>,
    /// `State.Value == Visibility.Visible`
    visible: Cell<bool>,
    loaded: Cell<bool>,
    action_invoked: Cell<bool>,
    subscribers: RefCell<Vec<StateHandler>>,
    /// The hold-to-confirm of each `PopupDialogDangerousButton`.
    holds: RefCell<Vec<Rc<DangerHold>>>,
}

/// A `PopupDialog` in the tree. Cloning gives another handle to the same dialog.
#[derive(Clone)]
pub struct PopupDialog {
    i: Rc<DialogInner>,
}

fn rel_both(tree: &mut Tree, n: NodeId) {
    tree.set_relative_size_axes(n, Axes::BOTH);
    tree.set_width(n, 1.0);
    tree.set_height(n, 1.0);
}

/// `PopupDialog.Icon`, `HeaderText`, `BodyText` and `Buttons` of a dialog, as its subclass's `load` sets them.
pub struct DialogContent {
    pub type_name: &'static str,
    /// The `SpriteIcon`'s glyph (`FontAwesome.Solid.ExclamationTriangle`, ...).
    pub icon: Option<Texture>,
    pub header: String,
    pub body: String,
    pub buttons: Vec<ButtonSpec>,
}

impl PopupDialog {
    /// The node of the dialog (`ConfirmExitDialog`, ...).
    pub fn node(&self) -> NodeId {
        self.i.node
    }

    /// `State.Value == Visible`
    pub fn is_visible(&self) -> bool {
        self.i.visible.get()
    }

    /// `MainContent`: the container a subclass adds its own content to.
    pub fn main_content(&self) -> NodeId {
        self.i.main_content
    }

    /// `Buttons`
    pub fn buttons(&self) -> Vec<DialogButton> {
        self.i.buttons.borrow().iter().map(|(b, _)| b.clone()).collect()
    }

    /// `Buttons.OfType<PopupDialogOkButton>().FirstOrDefault()`
    pub fn ok_button(&self) -> Option<DialogButton> {
        self.i.buttons.borrow().iter().find(|(_, k)| *k == PopupButtonKind::Ok).map(|(b, _)| b.clone())
    }

    /// The button `GlobalAction.Select` presses: the first `PopupDialogOkButton`, else the first button
    /// (lazer: DialogOverlay.OnPressed).
    fn select_target(&self) -> Option<(DialogButton, PopupButtonKind)> {
        let buttons = self.i.buttons.borrow();
        buttons.iter().find(|(_, k)| *k == PopupButtonKind::Ok).or_else(|| buttons.first()).map(|(b, k)| (b.clone(), *k))
    }

    /// `State.ValueChanged`: the handler gets the new visibility (the dialog overlay's `dialog.State.BindValueChanged`).
    pub fn on_state_changed(&self, f: impl Fn(&mut Tree, bool, &mut dyn Reporter) + 'static) {
        self.i.subscribers.borrow_mut().push(Rc::new(f));
    }

    /// `PopupDialog.Show()` / `Hide()`: `State.Value = ...` (the subscribers run first, then `UpdateState`, as `Bindable.BindValueChanged`
    /// handlers run in subscription order and the visibility container subscribed in `LoadComplete`).
    pub fn set_visible(&self, tree: &mut Tree, value: bool, rep: &mut dyn Reporter) {
        if self.i.visible.get() == value {
            return;
        }
        self.i.visible.set(value);
        let subs: Vec<StateHandler> = self.i.subscribers.borrow().clone();
        for s in subs {
            s(tree, value, rep);
        }
        if self.i.loaded.get() {
            if value {
                self.pop_in(tree);
            } else {
                self.pop_out(tree, rep);
            }
        }
    }

    pub fn show(&self, tree: &mut Tree, rep: &mut dyn Reporter) {
        self.set_visible(tree, true, rep);
    }

    pub fn hide(&self, tree: &mut Tree, rep: &mut dyn Reporter) {
        self.set_visible(tree, false, rep);
    }

    /// `VisibilityContainer.LoadComplete` of a dialog that starts visible: `UpdateState(Visible)` runs `PopIn`.
    pub fn load_complete(&self, tree: &mut Tree) {
        if self.i.loaded.replace(true) {
            return;
        }
        for (b, _) in self.i.buttons.borrow().iter() {
            b.load_complete(tree);
        }
        if self.i.visible.get() {
            self.pop_in(tree);
        }
    }

    /// `PerformOkAction`: clicks the first `PopupDialogOkButton`.
    pub fn perform_ok_action(&self, tree: &mut Tree, rep: &mut dyn Reporter) {
        if let Some(b) = self.ok_button() {
            b.trigger_click(tree, rep);
        }
    }

    /// `Flash()`: the flash layer fades in and out, with the `UI/default-select-disabled` sample.
    pub fn flash(&self, tree: &mut Tree, rep: &mut dyn Reporter) {
        let s = tree.apply_op(self.i.flash_layer, Op::FadeInFromZero { duration: 80.0, easing: Easing::OutQuint });
        tree.seq_append_op(s, Op::FadeOutFromOne { duration: 1500.0, easing: Easing::OutQuint });
        SamplePlay::new("UI/default-select-disabled").report(rep);
    }

    /// `OnKeyDown`: the number keys 1 to 9 (row or keypad) press the button at that index.
    fn on_key_down(&self, tree: &mut Tree, rep: &mut dyn Reporter, key: Key, repeat: bool) -> bool {
        if repeat {
            return false;
        }
        let name = key.name();
        let index = name.strip_prefix("Number").or_else(|| name.strip_prefix("Keypad")).and_then(|d| d.parse::<usize>().ok()).filter(|d| (1..=9).contains(d));
        if let Some(d) = index {
            let target = self.i.buttons.borrow().get(d - 1).map(|(b, k)| (b.clone(), *k));
            if let Some((b, kind)) = target {
                // osu-rs difference (user decision 2026-12-09): keys never press a dangerous dialog button (Enter, Space, 1-9): only the
                // mouse hold deletes. lazer: PopupDialog.OnKeyDown presses the button at once. The key is still handled (return true below).
                if kind != PopupButtonKind::Dangerous {
                    b.trigger_click(tree, rep);
                }
            }
            return true;
        }
        false
    }

    /// One frame of the dangerous buttons' holds (`HoldToConfirmContainer`'s transforms and `Progress` handlers).
    /// A dialog that is no longer visible never advances or fires a hold: hiding it aborts every hold first
    /// (the host may also have aborted it already; `abort` is a no-op outside `Confirm`).
    fn update_holds(&self, tree: &mut Tree, now: f64, rep: &mut dyn Reporter) {
        let holds: Vec<Rc<DangerHold>> = self.i.holds.borrow().clone();
        if !self.i.visible.get() {
            for h in &holds {
                h.abort_all(now);
            }
        }
        for h in holds {
            h.update(tree, now, rep, self.i.visible.get());
        }
    }

    /// Aborts every dangerous hold of this dialog (`HoldToConfirmContainer.AbortConfirm`, the button forgotten
    /// as pressed): the host calls this when the release of the button that started a hold cannot reach this
    /// tree — another overlay (the notification panel, a toast, the toolbar) captured the `MouseUp`, or the
    /// window lost focus while held. Without it the hold would run on and fire the destructive action although
    /// the player let go.
    pub fn abort_danger_holds(&self, now: f64) {
        for h in self.i.holds.borrow().iter() {
            h.abort_all(now);
        }
    }

    /// Whether a dangerous hold is running (`Confirm`): the host watches this to abort a captured release.
    pub fn danger_hold_active(&self) -> bool {
        self.i.holds.borrow().iter().any(|h| h.is_confirming())
    }

    /// lazer: PopupDialog.PopIn
    fn pop_in(&self, tree: &mut Tree) {
        let i = &self.i;
        i.action_invoked.set(false);
        // Reset various animations but only if the dialog animation fully completed
        if tree.node(i.content).alpha == 0.0 {
            tree.apply_op(i.content, Op::ScaleTo { scale: v2(0.7, 0.7), duration: 0.0, easing: Easing::None });
            tree.apply_op(i.ring, Op::ResizeTo { size: v2(RING_MINIFIED_SIZE, RING_MINIFIED_SIZE), duration: 0.0, easing: Easing::None });
            tree.apply_op(i.icon, Op::ScaleTo { scale: v2(0.0, 0.0), duration: 0.0, easing: Easing::None });
        }
        tree.apply_op(i.content, Op::ScaleTo { scale: v2(1.0, 1.0), duration: crate::fast_mode::duration(750.0), easing: Easing::OutElasticHalf });
        tree.apply_op(i.content, Op::FadeIn { duration: crate::fast_mode::duration(ENTER_DURATION), easing: Easing::OutQuint });
        tree.apply_op(i.ring, Op::ResizeTo { size: v2(RING_SIZE, RING_SIZE), duration: crate::fast_mode::duration(ENTER_DURATION * 1.5), easing: Easing::OutQuint });
        let s = tree.delay(i.icon, crate::fast_mode::duration(100.0));
        tree.seq_append_op(s, Op::ScaleTo { scale: v2(1.0, 1.0), duration: crate::fast_mode::duration(ENTER_DURATION * 1.5), easing: Easing::OutQuint });
    }

    /// lazer: PopupDialog.PopOut
    fn pop_out(&self, tree: &mut Tree, rep: &mut dyn Reporter) {
        let i = &self.i;
        if !i.action_invoked.get() {
            // In the case a user did not choose an action before a hide was triggered, press the last button.
            let last = i.buttons.borrow().last().map(|(b, _)| b.clone());
            if let Some(b) = last {
                b.trigger_click(tree, rep);
            }
        }
        tree.apply_op(i.content, Op::ScaleTo { scale: v2(0.7, 0.7), duration: crate::fast_mode::duration(EXIT_DURATION), easing: Easing::Out });
        tree.apply_op(i.content, Op::FadeOut { duration: crate::fast_mode::duration(EXIT_DURATION), easing: Easing::OutQuint });
    }
}

/// `new PopupDialog` subclass loaded into `parent` with its `load` content, visible (`Show()` in the constructor).
fn add_popup_dialog(tree: &mut Tree, input: &mut InputManager, parent: NodeId, content: DialogContent, last_hover_playback: LastHoverPlayback, fixups: &Fixups) -> PopupDialog {
    let colours = OsuColour::new();
    // PopupDialog(): RelativeSizeAxes = X, AutoSizeAxes = Y, Anchor = Origin = Centre
    let node = tree.add(parent, Kind::Container);
    tree.set_type_name(node, content.type_name);
    tree.set_relative_size_axes(node, Axes::X);
    tree.set_width(node, 1.0);
    tree.set_auto_size_axes(node, Axes::Y);
    tree.set_anchor(node, Anchor::CENTRE);
    tree.set_origin(node, Anchor::CENTRE);

    let c = tree.add(node, Kind::Container);
    tree.set_relative_size_axes(c, Axes::X);
    tree.set_width(c, 1.0);
    tree.set_auto_size_axes(c, Axes::Y);
    tree.set_anchor(c, Anchor::CENTRE);
    tree.set_origin(c, Anchor::CENTRE);
    tree.set_masking(c, true);
    tree.set_corner_radius(c, 20.0);
    tree.set_corner_exponent(c, 2.5);
    tree.set_edge_effect(c, EdgeEffect { kind: EdgeEffectType::Shadow, radius: 14.0, roundness: 0.0, offset: Vec2::ZERO, colour: opacity(Color4::BLACK, 0.2), hollow: false });
    tree.set_alpha(c, 0.0);

    // the background
    let bg = tree.add(c, Kind::Container);
    rel_both(tree, bg);
    let b = tree.add(bg, Kind::Box);
    rel_both(tree, b);
    tree.set_colour(b, ColourInfo::from_color4(from_hex("221a21")));
    let tri = tree.add(bg, Kind::Triangles);
    tree.set_type_name(tri, "Triangles");
    rel_both(tree, tri);
    // shortcut: `HideAlphaDiscrepancies` (true in lazer) is off, as in the results screen's rank circle (it scales by an alpha that is 1 here)
    tree.set_triangles_legacy(tri, 4.0, 1.0, false, Axes::NONE, true, Box::new(crate::rng::next_single));
    {
        let st = tree.triangles_mut(tri);
        let lg = st.legacy.as_mut().expect("legacy");
        lg.colour_light = from_hex("271e26");
        lg.colour_dark = from_hex("1e171e");
    }
    let flash_layer = tree.add(bg, Kind::Box);
    tree.set_alpha(flash_layer, 0.0);
    rel_both(tree, flash_layer);
    tree.set_blending(flash_layer, BlendingParameters::ADDITIVE);
    tree.set_colour(flash_layer, ColourInfo::from_color4(from_hex("221a21")));

    // the column
    let col = tree.add(c, Kind::FillFlow);
    tree.set_relative_size_axes(col, Axes::X);
    tree.set_width(col, 1.0);
    tree.set_auto_size_axes(col, Axes::Y);
    tree.set_direction(col, FillDirection::Vertical);
    tree.set_spacing(col, v2(0.0, 10.0));
    tree.set_padding(col, MarginPadding { top: 60.0, bottom: 30.0, ..MarginPadding::ZERO });

    let ring_holder = tree.add(col, Kind::Container);
    tree.set_origin(ring_holder, Anchor::TOP_CENTRE);
    tree.set_anchor(ring_holder, Anchor::TOP_CENTRE);
    tree.set_padding(ring_holder, MarginPadding { bottom: 30.0, ..MarginPadding::ZERO });
    tree.set_size(ring_holder, v2(RING_SIZE, RING_SIZE));
    let ring = tree.add(ring_holder, Kind::Container);
    tree.set_type_name(ring, "CircularContainer");
    fixups.add(ring);
    tree.set_origin(ring, Anchor::CENTRE);
    tree.set_anchor(ring, Anchor::CENTRE);
    tree.set_masking(ring, true);
    tree.set_border_colour(ring, ColourInfo::from_color4(Color4::WHITE));
    tree.set_border_thickness(ring, 5.0);
    let ring_box = tree.add(ring, Kind::Box);
    rel_both(tree, ring_box);
    tree.set_colour(ring_box, ColourInfo::from_color4(opacity(Color4::BLACK, 0.0)));
    let icon = osu_ui::icons::add_sprite_icon(tree, ring, content.icon.clone());
    tree.set_origin(icon, Anchor::CENTRE);
    tree.set_anchor(icon, Anchor::CENTRE);
    tree.set_y(icon, -2.0);
    tree.set_size(icon, v2(50.0, 50.0));

    let text_flow = |tree: &mut Tree, size: f32, centred: bool| {
        let f = add_osu_text_flow(tree, col);
        tree.set_origin(f.outer, Anchor::TOP_CENTRE);
        tree.set_anchor(f.outer, Anchor::TOP_CENTRE);
        tree.set_relative_size_axes(f.outer, Axes::X);
        tree.set_width(f.outer, 1.0);
        tree.set_text_flow_auto_size_axes(f, Axes::Y);
        if centred {
            tree.set_text_anchor(f, Anchor::TOP_CENTRE);
        }
        let _ = size;
        f
    };
    let header = text_flow(tree, 25.0, true);
    tree.set_padding(header.outer, MarginPadding { left: 15.0, right: 15.0, bottom: 10.0, top: 0.0 });
    let body = text_flow(tree, 18.0, false);
    tree.set_padding(body.outer, MarginPadding { left: 15.0, right: 15.0, ..MarginPadding::ZERO });

    let main_content = tree.add(col, Kind::Container);
    tree.set_origin(main_content, Anchor::TOP_CENTRE);
    tree.set_anchor(main_content, Anchor::TOP_CENTRE);
    tree.set_relative_size_axes(main_content, Axes::X);
    tree.set_width(main_content, 1.0);
    tree.set_auto_size_axes(main_content, Axes::Y);

    let buttons_container = tree.add(col, Kind::FillFlow);
    tree.set_anchor(buttons_container, Anchor::TOP_CENTRE);
    tree.set_origin(buttons_container, Anchor::TOP_CENTRE);
    tree.set_relative_size_axes(buttons_container, Axes::X);
    tree.set_width(buttons_container, 1.0);
    tree.set_auto_size_axes(buttons_container, Axes::Y);
    tree.set_direction(buttons_container, FillDirection::Vertical);
    tree.set_spacing(buttons_container, v2(5.0, 5.0));
    tree.set_padding(buttons_container, MarginPadding { top: 30.0, ..MarginPadding::ZERO });

    let dialog = PopupDialog {
        i: Rc::new(DialogInner {
            node,
            content: c,
            ring,
            icon,
            flash_layer,
            main_content,
            buttons: RefCell::new(Vec::new()),
            visible: Cell::new(true),
            loaded: Cell::new(false),
            action_invoked: Cell::new(false),
            subscribers: RefCell::new(Vec::new()),
            holds: RefCell::new(Vec::new()),
        }),
    };

    // HeaderText / BodyText (the flow's default creation parameters give the font size)
    let h_font = OsuFont::default_font().with_size(25.0);
    osu_text_flow_add_text(tree, header, &content.header, &h_font, None);
    let b_font = OsuFont::default_font().with_size(18.0);
    osu_text_flow_add_text(tree, body, &content.body, &b_font, None);
    // `body.TextAnchor = bodyText.Contains('\n') ? TopLeft : TopCentre`
    tree.set_text_anchor(body, if content.body.contains('\n') { Anchor::TOP_LEFT } else { Anchor::TOP_CENTRE });

    // Buttons
    for spec in content.buttons {
        let (sample_set, colour) = match spec.kind {
            PopupButtonKind::Ok => (HoverSampleSet::DialogOk, colours.pink),
            PopupButtonKind::Cancel => (HoverSampleSet::DialogCancel, colours.blue),
            PopupButtonKind::Dangerous => (HoverSampleSet::Button, from_hex("#cc3333")),
        };
        let button = add_dialog_button(tree, input, buttons_container, "PopupDialogButton", ButtonKind::Plain, sample_set, last_hover_playback.clone());
        tree.set_type_name(button.node(), match spec.kind {
            PopupButtonKind::Ok => "PopupDialogOkButton",
            PopupButtonKind::Cancel => "PopupDialogCancelButton",
            PopupButtonKind::Dangerous => "PopupDialogDangerousButton",
        });
        // PopupDialogButton(): Height = 50, TextSize = 18
        tree.set_height(button.node(), 50.0);
        button.set_text_size(tree, 18.0);
        button.set_button_colour(tree, colour);
        button.set_text(tree, &spec.text);
        let mut action = spec.action;
        let hide = spec.hide_dialog_on_action;
        let d = dialog.clone();
        let wrapped: ButtonAction = Box::new(move |tree, rep| {
            // Hide the dialog before running the action (so that code that checks for a dialog does not see the dismissed one).
            if hide {
                d.i.action_invoked.set(true);
                d.hide(tree, rep);
            }
            if let Some(a) = action.as_mut() {
                a(tree, rep);
            }
            if !hide {
                d.i.action_invoked.set(true);
            }
        });
        if spec.kind == PopupButtonKind::Dangerous {
            // lazer: PopupDialogDangerousButton: the hold container's `Action = () => Action()` runs the button's action when the hold completes;
            // a programmatic click (Enter or a number key: `TriggerClick` -> `OnClick` -> `Action`) runs it at once, with no hold and no
            // `dialog-dangerous-select`. The hold container covers the button, so a mouse click never reaches the button's own `OnClick`.
            let shared = Rc::new(RefCell::new(wrapped));
            let for_hold = shared.clone();
            let hold = add_dangerous_hold(tree, input, &button, Box::new(move |tree, rep| (for_hold.borrow_mut())(tree, rep)));
            dialog.i.holds.borrow_mut().push(hold);
            button.set_action(tree, Some(Box::new(move |tree, rep| (shared.borrow_mut())(tree, rep))));
        } else {
            // `b.Action = () => { ... }` is set even when the button had no action: it is then enabled
            button.set_action(tree, Some(wrapped));
        }
        dialog.i.buttons.borrow_mut().push((button, spec.kind));
    }

    // OnKeyDown
    tree.set_input(node, InputProps { handle_non_positional_input: true, ..InputProps::DEFAULT });
    let d = dialog.clone();
    input.set_handler(
        node,
        Box::new(move |tree, ctx, ev| match &ev.kind {
            EventKind::KeyDown { key, repeat } => d.on_key_down(tree, ctx, *key, *repeat),
            _ => false,
        }),
    );
    dialog
}

// ---- PopupDialogDangerousButton ----------------------------------------------------------------------------------------------------

/// lazer: PopupDialogDangerousButton.DangerousConfirmContainer.HoldActivationDelay
pub const DANGEROUS_DELAY: f64 = 500.0;
/// lazer: HoldToConfirmContainer.AbortConfirm: the progress holds 200 ms, then falls to 0 over 200 ms.
const ABORT_HOLD: f64 = 200.0;
const ABORT_FADE: f64 = 200.0;
/// lazer: DangerousConfirmContainer: ticks at least this far apart.
const TICK_GAP: f64 = 40.0;

#[derive(Clone, Copy, Debug, PartialEq)]
enum HoldPhase {
    Idle,
    /// `TransformBindableTo(Progress, 1, delay * (1 - p), Easing.Out)`
    Confirm { start: f64, p0: f64 },
    /// the `Delay(200)` of `AbortConfirm`
    Wait { start: f64, p0: f64 },
    /// `TransformBindableTo(Progress, 0, 200, Easing.InSine)`
    Fade { start: f64, p0: f64 },
}

/// lazer: osu.Game/Graphics/Containers/HoldToConfirmContainer.cs with PopupDialogDangerousButton's tick and select samples.
struct DangerHold {
    phase: Cell<HoldPhase>,
    progress: Cell<f64>,
    /// `fired` (`AllowMultipleFires` is false)
    fired: Cell<bool>,
    last_tick: Cell<f64>,
    /// lazer: `mouseDown` of `DangerousConfirmContainer`
    mouse_down: Cell<bool>,
    /// `progressBox`
    bar: NodeId,
    action: RefCell<Option<ButtonAction>>,
}

impl DangerHold {
    fn begin(&self, now: f64) {
        // lazer: HoldToConfirmContainer.BeginConfirm: no effect while already confirming
        if self.fired.get() || matches!(self.phase.get(), HoldPhase::Confirm { .. }) {
            return;
        }
        self.phase.set(HoldPhase::Confirm { start: now, p0: self.progress.get() });
    }

    fn abort(&self, now: f64) {
        if self.fired.get() {
            return;
        }
        if matches!(self.phase.get(), HoldPhase::Confirm { .. }) {
            self.phase.set(HoldPhase::Wait { start: now, p0: self.progress.get() });
        }
    }

    /// `abort`, and forget the press: coming back over the button while still (or again) holding the mouse
    /// must not resume the hold, only a fresh `MouseDown` begins one again.
    fn abort_all(&self, now: f64) {
        self.abort(now);
        self.mouse_down.set(false);
    }

    fn is_confirming(&self) -> bool {
        matches!(self.phase.get(), HoldPhase::Confirm { .. })
    }

    fn set_progress(&self, tree: &mut Tree, p: f64, now: f64, rep: &mut dyn Reporter) {
        let old = self.progress.get();
        self.progress.set(p);
        tree.set_width(self.bar, p as f32);
        // lazer: PopupDialogDangerousButton.cs DangerousConfirmContainer.progressChanged: a rise or no fall of the value (the bindable only
        // fires on a change), at least 40 ms after the last tick
        if p > old && now - self.last_tick.get() >= TICK_GAP {
            self.last_tick.set(now);
            let mut s = SamplePlay::new("UI/dialog-dangerous-tick");
            s.frequency = 1.0 + p;
            s.volume = 0.1 + p / 2.0;
            s.report(rep);
        }
    }

    fn update(&self, tree: &mut Tree, now: f64, rep: &mut dyn Reporter, dialog_visible: bool) {
        // The firing guards, checked every frame on top of the events: a hold advances and fires only while
        // its dialog is visible and the press that began it is still forgotten-as-down nowhere. A `MouseUp`
        // that reached the hold clears `mouse_down` (its handler aborts first, so this is the second line);
        // a `MouseUp` captured by another overlay cannot clear it — that path aborts through
        // [`PopupDialog::abort_danger_holds`] from the host, which reads the window's real button state.
        if !dialog_visible {
            self.abort_all(now);
        }
        match self.phase.get() {
            HoldPhase::Idle => {}
            HoldPhase::Confirm { start, p0 } => {
                if !self.mouse_down.get() {
                    self.abort(now);
                    return;
                }
                let d = DANGEROUS_DELAY * (1.0 - p0);
                let f = if d <= 0.0 { 1.0 } else { ((now - start) / d).clamp(0.0, 1.0) };
                let p = p0 + (1.0 - p0) * Easing::Out.apply(f);
                self.set_progress(tree, p, now, rep);
                if f >= 1.0 {
                    self.phase.set(HoldPhase::Idle);
                    self.fired.set(true);
                    SamplePlay::new("UI/dialog-dangerous-select").report(rep);
                    let taken = self.action.borrow_mut().take();
                    if let Some(mut a) = taken {
                        a(tree, rep);
                        *self.action.borrow_mut() = Some(a);
                    }
                }
            }
            HoldPhase::Wait { start, p0 } => {
                if now - start >= ABORT_HOLD {
                    self.phase.set(HoldPhase::Fade { start: start + ABORT_HOLD, p0 });
                    self.update(tree, now, rep, dialog_visible);
                }
            }
            HoldPhase::Fade { start, p0 } => {
                let f = ((now - start) / ABORT_FADE).clamp(0.0, 1.0);
                self.set_progress(tree, p0 * (1.0 - Easing::InSine.apply(f)), now, rep);
                if f >= 1.0 {
                    self.phase.set(HoldPhase::Idle);
                }
            }
        }
    }
}

/// lazer: PopupDialogDangerousButton.load: the additive progress box in the colour container and the `DangerousConfirmContainer` over the button.
fn add_dangerous_hold(tree: &mut Tree, input: &mut InputManager, button: &DialogButton, action: ButtonAction) -> Rc<DangerHold> {
    let bar = tree.add(button.colour_container(), Kind::Box);
    tree.set_relative_size_axes(bar, Axes::BOTH);
    tree.set_width(bar, 0.0);
    tree.set_height(bar, 1.0);
    tree.set_blending(bar, BlendingParameters::ADDITIVE);
    // lazer: PopupDialogDangerousButton.load: `progressBox` sets no Colour (white)
    let confirm = tree.add(button.node(), Kind::Container);
    tree.set_type_name(confirm, "DangerousConfirmContainer");
    rel_both(tree, confirm);
    tree.set_input(confirm, InputProps { handle_positional_input: true, ..InputProps::DEFAULT });
    let hold = Rc::new(DangerHold { phase: Cell::new(HoldPhase::Idle), progress: Cell::new(0.0), fired: Cell::new(false), last_tick: Cell::new(f64::NEG_INFINITY), mouse_down: Cell::new(false), bar, action: RefCell::new(Some(action)) });
    let h = hold.clone();
    input.set_handler(
        confirm,
        Box::new(move |tree, _ctx, ev| match &ev.kind {
            // lazer: PopupDialogDangerousButton.cs DangerousConfirmContainer.OnMouseDown / OnMouseUp / OnHover / OnHoverLost
            EventKind::MouseDown { button: MouseButton::Left, .. } => {
                h.begin(tree.clock_time(ClockId(0)));
                h.mouse_down.set(true);
                true
            }
            EventKind::MouseUp { button: MouseButton::Left, .. } => {
                h.abort(tree.clock_time(ClockId(0)));
                h.mouse_down.set(false);
                false
            }
            EventKind::Hover => {
                if h.mouse_down.get() {
                    h.begin(tree.clock_time(ClockId(0)));
                }
                false
            }
            EventKind::HoverLost => {
                if h.mouse_down.get() {
                    h.abort(tree.clock_time(ClockId(0)));
                }
                false
            }
            // focus leaving the button (another overlay in this tree took it) aborts like a release:
            // the hold must never complete behind a different focused drawable
            EventKind::FocusLost { .. } => {
                h.abort_all(tree.clock_time(ClockId(0)));
                false
            }
            _ => false,
        }),
    );
    hold
}

// ---- ConfirmExitDialog ------------------------------------------------------------------------------------------------------------

/// `new ConfirmExitDialog(onConfirm, onCancel)` content: no ongoing operations (`notifications.HasOngoingOperations` is false: this
/// client has no notifications), so the body is the last-chance text and the buttons are the Ok and Cancel pair.
pub fn confirm_exit_content(icon: Option<Texture>, on_confirm: ButtonAction, on_cancel: Option<ButtonAction>) -> DialogContent {
    DialogContent {
        type_name: "ConfirmExitDialog",
        icon,
        // DialogStrings.ConfirmExitHeaderText / ConfirmDialogBodyText / ConfirmExitOkButton / ConfirmExitCancelButton
        header: "Are you sure you want to exit osu!?".into(),
        body: "Last chance to turn back".into(),
        buttons: vec![
            ButtonSpec::new(PopupButtonKind::Ok, "Let me out!", Some(on_confirm)),
            ButtonSpec::new(PopupButtonKind::Cancel, "Just a little more...", on_cancel),
        ],
    }
}

// ---- DeletionDialog -----------------------------------------------------------------------------------------------------------------

/// lazer: osu.Game/Overlays/Dialog/DeletionDialog.cs DeletionDialog (a `PopupDialog` with `FontAwesome.Solid.Trash`, the header
/// 'Are you sure you want to delete the following:' and the buttons 'Yes. Go for it.' (dangerous, runs `DeleteAction` after a hold) and
/// 'No! Abort mission'). `LocalScoreDeleteDialog` and `BeatmapClearScoresDialog` only set the body text.
pub fn deletion_dialog_content(type_name: &'static str, icon: Option<Texture>, body: &str, on_confirm: ButtonAction, on_cancel: Option<ButtonAction>) -> DialogContent {
    DialogContent {
        type_name,
        icon,
        header: "Are you sure you want to delete the following:".into(),
        body: body.to_string(),
        buttons: vec![
            ButtonSpec::new(PopupButtonKind::Dangerous, "Yes. Go for it.", Some(on_confirm)),
            ButtonSpec::new(PopupButtonKind::Cancel, "No! Abort mission", on_cancel),
        ],
    }
}

/// lazer: osu.Game/Overlays/Settings/Sections/Maintenance/MassDeleteConfirmationDialog.cs MassDeleteConfirmationDialog
/// (a `DangerousActionDialog`: the header `DialogStrings.CautionHeaderText`, the trash icon, the dangerous
/// `DialogStrings.Confirm` and cancel `DialogStrings.Cancel` buttons; `BodyText` is the caller's
/// `DeleteConfirmationContentStrings` text).
pub fn mass_delete_content(icon: Option<Texture>, body: &str, on_confirm: ButtonAction) -> DialogContent {
    DialogContent {
        type_name: "MassDeleteConfirmationDialog",
        icon,
        header: "Caution".into(),
        body: body.to_string(),
        buttons: vec![
            ButtonSpec::new(PopupButtonKind::Dangerous, "Yes. Go for it.", Some(on_confirm)),
            ButtonSpec::new(PopupButtonKind::Cancel, "No! Abort mission", None),
        ],
    }
}

/// lazer: LocalScoreDeleteDialog: `BodyText = $"{score.User} ({score.DisplayAccuracy}, {score.Rank})"`.
pub fn local_score_delete_content(icon: Option<Texture>, user: &str, accuracy: &str, rank: &str, on_confirm: ButtonAction) -> DialogContent {
    deletion_dialog_content("LocalScoreDeleteDialog", icon, &format!("{user} ({accuracy}, {rank})"), on_confirm, None)
}

/// lazer: BeatmapInfoExtensions.cs BeatmapInfoExtensions.GetDisplayTitle and BeatmapMetadataInfoExtensions.cs GetDisplayTitle:
/// `{artist} - {title} ({author}) [{difficulty}]`, with "unknown artist" / "unknown title" for empty fields and no author or version part
/// when those are empty.
pub fn beatmap_display_title(artist: &str, title: &str, author: &str, difficulty: &str) -> String {
    let author = if author.is_empty() { String::new() } else { format!(" ({author})") };
    let artist = if artist.is_empty() { "unknown artist" } else { artist };
    let title = if title.is_empty() { "unknown title" } else { title };
    let version = if difficulty.is_empty() { String::new() } else { format!("[{difficulty}]") };
    format!("{artist} - {title}{author} {version}").trim().to_string()
}

/// lazer: DeleteCollectionDialog: `BodyText = $"{collection.Name} ({CommonStrings.BeatmapsCount(count)})"`
/// (the oracle's invariant culture reads the plural as "2 beatmap", as its `ItemsCount` does).
pub fn delete_collection_content(icon: Option<Texture>, name: &str, beatmap_count: usize, on_confirm: ButtonAction) -> DialogContent {
    deletion_dialog_content("DeleteCollectionDialog", icon, &format!("{name} ({beatmap_count} beatmap)"), on_confirm, None)
}

/// lazer: BeatmapClearScoresDialog: `BodyText = $@"All local scores on {beatmapInfo.GetDisplayTitle()}"`.
pub fn beatmap_clear_scores_content(icon: Option<Texture>, title: &str, on_confirm: ButtonAction) -> DialogContent {
    deletion_dialog_content("BeatmapClearScoresDialog", icon, &format!("All local scores on {title}"), on_confirm, None)
}

// ---- DialogOverlay -----------------------------------------------------------------------------------------------------------------

struct OverlayInner {
    node: NodeId,
    dim_layer: NodeId,
    dialog_container: NodeId,
    /// `State.Value == Visible`
    visible: Cell<bool>,
    loaded: Cell<bool>,
    current: RefCell<Option<PopupDialog>>,
    /// `Schedule(() => ...)` of `Push`: dialogs to add on the next update.
    scheduled: RefCell<Vec<(PopupDialog, Option<PopupDialog>)>>,
    /// Dialogs whose `Delay(EXIT_DURATION).Expire()` is pending: removed from the tree once their time has passed.
    events: RefCell<Vec<DialogEvent>>,
    /// Dialogs that were added and wait for their `LoadComplete` (the first update of the next frame).
    loading: RefCell<Vec<PopupDialog>>,
    /// lazer: `DialogOverlay.closeOnMouseUp`
    close_on_mouse_up: Cell<bool>,
}

/// A `DialogOverlay` in the tree. Cloning gives another handle to the same overlay.
#[derive(Clone)]
pub struct DialogOverlay {
    i: Rc<OverlayInner>,
}

impl DialogOverlay {
    pub fn node(&self) -> NodeId {
        self.i.node
    }

    /// `State.Value == Visible`
    pub fn is_visible(&self) -> bool {
        self.i.visible.get()
    }

    /// `CurrentDialog`
    pub fn current_dialog(&self) -> Option<PopupDialog> {
        self.i.current.borrow().clone()
    }

    /// Aborts the current dialog's dangerous holds (see [`PopupDialog::abort_danger_holds`]): the host calls
    /// this when the release that would abort a hold cannot reach this tree (another overlay captured the
    /// `MouseUp`, the window lost focus, a modal overlay came up over the dialog).
    pub fn abort_current_danger_holds(&self, now: f64) {
        if let Some(d) = self.i.current.borrow().clone() {
            d.abort_danger_holds(now);
        }
    }

    /// Whether the current dialog has a dangerous hold running: the host watches this against the window's
    /// real button and focus state, which this tree may never be told about.
    pub fn danger_hold_active(&self) -> bool {
        self.i.current.borrow().as_ref().is_some_and(|d| d.danger_hold_active())
    }

    /// What the host has to do (the music duck); drains the queue.
    pub fn take_events(&self) -> Vec<DialogEvent> {
        std::mem::take(&mut *self.i.events.borrow_mut())
    }

    /// `new <dialog>` (a `PopupDialog` subclass): built under the overlay's dialog container, where `Push` adds it.
    // shortcut: lazer adds the dialog to `dialogContainer` in the scheduled part of `Push`; here it is a child from its construction (with
    // alpha 0 and no loading until the push), which only shows in the tree for the frame between the two.
    pub fn create_dialog(&self, tree: &mut Tree, input: &mut InputManager, content: DialogContent, last_hover_playback: LastHoverPlayback, fixups: &Fixups) -> PopupDialog {
        add_popup_dialog(tree, input, self.i.dialog_container, content, last_hover_playback, fixups)
    }

    /// `Push(dialog)`: `CurrentDialog` changes at once; the dialog is added on the next [`DialogOverlay::update`] (`Schedule`).
    pub fn push(&self, dialog: &PopupDialog) {
        if self.i.current.borrow().as_ref().is_some_and(|c| c.node() == dialog.node()) || !dialog.is_visible() {
            return;
        }
        let last = self.i.current.replace(Some(dialog.clone()));
        self.i.scheduled.borrow_mut().push((dialog.clone(), last));
    }

    /// `IsPresent`: `Scheduler.HasPendingTasks || dialogContainer.Children.Count > 0`.
    fn refresh_presence(&self, tree: &mut Tree) {
        let present = !self.i.scheduled.borrow().is_empty() || !tree.node(self.i.dialog_container).children.is_empty();
        tree.set_always_present(self.i.node, present);
        // lazer: VisibilityContainer.IsPresent is false while hidden even though the overlay's own alpha stays 1 (only the dim
        // layer fades); PROVEN by the oracle dialog dumps at 2400 ms, where the empty DialogOverlay is not present.
        tree.set_presence_override(self.i.node, if present { None } else { Some(false) });
    }

    /// One frame, before `Tree::update`: the scheduled pushes run, the dialogs added the frame before complete loading.
    pub fn update(&self, tree: &mut Tree, input: &mut InputManager, rep: &mut dyn Reporter) {
        let scheduled: Vec<(PopupDialog, Option<PopupDialog>)> = std::mem::take(&mut *self.i.scheduled.borrow_mut());
        for (dialog, last) in scheduled {
            // if any existing dialog is being displayed, dismiss it before showing a new one.
            if let Some(l) = last {
                l.hide(tree, rep);
            }
            // if the new dialog is hidden before added to the dialogContainer, bypass any further operations.
            if !dialog.is_visible() {
                self.dismiss(tree, &dialog, rep);
                continue;
            }
            self.set_visible(tree, input, true, rep);
            let me = self.clone();
            let d2 = dialog.clone();
            dialog.on_state_changed(move |tree, visible, rep| {
                if visible {
                    return;
                }
                // Trigger the demise of the dialog as soon as it hides.
                let s = tree.delay(d2.node(), EXIT_DURATION);
                tree.seq_append_op(s, Op::Expire { calculate_lifetime_start: false });
                me.dismiss(tree, &d2, rep);
            });
            self.i.loading.borrow_mut().push(dialog);
        }
        // the dialogs just added complete loading in the same frame (`UpdateSubTree` reaches the new child after the overlay's own update)
        let loading: Vec<PopupDialog> = std::mem::take(&mut *self.i.loading.borrow_mut());
        for d in loading {
            d.load_complete(tree);
        }
        let current = self.i.current.borrow().clone();
        if let Some(c) = current {
            c.update_holds(tree, tree.clock_time(ClockId(0)), rep);
        }
        self.refresh_presence(tree);
    }

    /// lazer: DialogOverlay.Push.dismiss
    fn dismiss(&self, tree: &mut Tree, dialog: &PopupDialog, rep: &mut dyn Reporter) {
        let is_current = self.i.current.borrow().as_ref().is_some_and(|c| c.node() == dialog.node());
        if !is_current {
            return;
        }
        // Handle the case where the dialog is the currently displayed dialog: the overlay itself is hidden too.
        self.i.current.replace(None);
        self.set_visible_inner(tree, false, rep);
    }

    /// `Show()` / `Hide()`
    pub fn set_visible(&self, tree: &mut Tree, _input: &mut InputManager, value: bool, rep: &mut dyn Reporter) {
        let _ = _input;
        self.set_visible_inner(tree, value, rep);
    }

    fn set_visible_inner(&self, tree: &mut Tree, value: bool, rep: &mut dyn Reporter) {
        let i = &self.i;
        if i.visible.get() == value {
            return;
        }
        i.visible.set(value);
        let mut input = tree.node(i.node).input;
        input.propagate_input = value;
        tree.set_input(i.node, input);
        if !i.loaded.get() {
            return;
        }
        // OsuFocusedOverlayContainer.UpdateState: the sample, then the container's PopIn / PopOut
        if value {
            SamplePlay::new("UI/dialog-pop-in").report(rep);
            // DialogOverlay.PopIn
            i.events.borrow_mut().push(DialogEvent::Duck(true));
            tree.apply_op(i.dim_layer, Op::FadeTo { alpha: 0.5, duration: crate::fast_mode::duration(ENTER_DURATION), easing: Easing::OutQuint });
        } else {
            SamplePlay::new("UI/dialog-pop-out").report(rep);
            // hiding the overlay aborts a running hold at once: it must not complete (and fire) while the
            // dialog is on its way out, whatever the press is still doing
            self.abort_current_danger_holds(tree.clock_time(ClockId(0)));
            // DialogOverlay.PopOut
            i.events.borrow_mut().push(DialogEvent::Duck(false));
            // PopOut gets called initially, but we only want to hide dialog when we have been loaded and are present.
            let current = i.current.borrow().clone();
            if let Some(c) = current
                && c.is_visible()
            {
                c.hide(tree, rep);
            }
            tree.apply_op(i.dim_layer, Op::FadeOut { duration: crate::fast_mode::duration(EXIT_DURATION), easing: Easing::OutQuint });
        }
    }

    pub fn hide(&self, tree: &mut Tree, input: &mut InputManager, rep: &mut dyn Reporter) {
        self.set_visible(tree, input, false, rep);
    }

    /// lazer: DialogOverlay.OnPressed (over `OsuFocusedOverlayContainer.OnPressed`): `Select` clicks the Ok button, else the first one;
    /// `Back` hides the overlay (which presses the last button of the dialog); every other action is blocked.
    fn on_pressed(&self, tree: &mut Tree, ctx: &mut dyn Reporter, action: u32, repeat: bool) -> bool {
        if repeat {
            return false;
        }
        match GlobalAction::ALL.into_iter().find(|a| a.id() == action) {
            Some(GlobalAction::Select) => {
                let current = self.i.current.borrow().clone();
                if let Some(d) = current {
                    // osu-rs difference (user decision 2026-12-09): keys never press a dangerous dialog button (Enter, Space, 1-9): only the
                    // mouse hold deletes. lazer: DialogOverlay.OnPressed clicks the first button at once when there is no Ok button. Still
                    // handled (true below), so the key does not fall through to the screen below.
                    if let Some((b, kind)) = d.select_target()
                        && kind != PopupButtonKind::Dangerous
                    {
                        b.trigger_click(tree, ctx);
                    }
                }
                true
            }
            Some(GlobalAction::Back) => {
                self.set_visible_inner(tree, false, ctx);
                true
            }
            // BlockNonPositionalInput
            _ => true,
        }
    }

    /// A host without lazer's key-binding container (`GlobalActionContainer`): Escape is `Back`, Enter and Space are `Select`, the number
    /// keys press the button at that index (`PopupDialog.OnKeyDown`). Every key is blocked while the overlay is visible.
    pub fn key_down(&self, tree: &mut Tree, rep: &mut dyn Reporter, key: Key) -> bool {
        if !self.is_visible() {
            return false;
        }
        let action = match key.name() {
            "Escape" => Some(GlobalAction::Back),
            "Enter" | "Space" => Some(GlobalAction::Select),
            _ => None,
        };
        match action {
            Some(a) => self.on_pressed(tree, rep, a.id(), false),
            None => {
                let current = self.i.current.borrow().clone();
                if let Some(d) = current {
                    d.on_key_down(tree, rep, key, false);
                }
                true
            }
        }
    }

    /// `LoadComplete`: `OverlayActivationMode` is `All`, so nothing hides the overlay; it starts hidden (`PopOut` + `FinishTransforms`).
    pub fn load_complete(&self) {
        self.i.loaded.set(true);
    }
}

/// `new DialogOverlay()` added to `parent` (it starts hidden: the dim layer is faded out and the overlay takes no input).
pub fn add_dialog_overlay(tree: &mut Tree, input: &mut InputManager, parent: NodeId) -> DialogOverlay {
    let node = tree.add(parent, Kind::Container);
    tree.set_type_name(node, "DialogOverlay");
    rel_both(tree, node);
    let child = tree.add(node, Kind::Container);
    rel_both(tree, child);
    let dim_layer = tree.add(child, Kind::Box);
    rel_both(tree, dim_layer);
    tree.set_colour(dim_layer, ColourInfo::from_color4(Color4::BLACK));
    // the constructor's `Alpha = 0.5f`; `LoadAsyncComplete` runs `PopOut` and finishes its transforms
    tree.set_alpha(dim_layer, 0.0);
    let dialog_container = tree.add(child, Kind::Container);
    tree.set_anchor(dialog_container, Anchor::CENTRE);
    tree.set_origin(dialog_container, Anchor::CENTRE);
    tree.set_auto_size_axes(dialog_container, Axes::Y);
    tree.set_width(dialog_container, DIALOG_WIDTH);

    // OverlayContainer: hidden overlays take no input; a visible one blocks positional input everywhere (`BlockPositionalInput`,
    // `ReceivePositionalInputAt` true through `BlockScreenWideMouse`)
    tree.set_input(
        node,
        InputProps {
            handle_positional_input: true,
            handle_non_positional_input: true,
            key_binding_handler: true,
            drag_blocks_click: false,
            receive_positional_everywhere: true,
            propagate_input: false,
            ..InputProps::DEFAULT
        },
    );
    let overlay = DialogOverlay {
        i: Rc::new(OverlayInner {
            node,
            dim_layer,
            dialog_container,
            visible: Cell::new(false),
            loaded: Cell::new(false),
            current: RefCell::new(None),
            scheduled: RefCell::new(Vec::new()),
            events: RefCell::new(Vec::new()),
            loading: RefCell::new(Vec::new()),
            close_on_mouse_up: Cell::new(false),
        }),
    };
    let o = overlay.clone();
    input.set_handler(
        node,
        Box::new(move |tree, ctx, ev| match &ev.kind {
            // lazer: DialogOverlay.cs DialogOverlay.OnMouseDown / OnMouseUp: a press and release both outside the dialog hide the overlay
            // (PopOut then presses the dialog's last button)
            EventKind::MouseDown { .. } => {
                o.i.close_on_mouse_up.set(!tree.receive_positional_input_at(o.i.dialog_container, ev.mouse_position));
                true
            }
            EventKind::MouseUp { .. } => {
                if o.i.close_on_mouse_up.get() && !tree.receive_positional_input_at(o.i.dialog_container, ev.mouse_position) {
                    o.set_visible_inner(tree, false, ctx);
                }
                false
            }
            EventKind::Hover | EventKind::MouseMove { .. } | EventKind::Click { .. } => true,
            EventKind::Scroll { .. } => true,
            EventKind::KeyDown { .. } | EventKind::KeyUp { .. } => true,
            EventKind::KeyBindingPress { action, repeat } => o.on_pressed(tree, ctx, *action, *repeat),
            _ => false,
        }),
    );
    // the presence rule: not present until something is scheduled or shown
    tree.set_always_present(node, false);
    overlay.load_complete();
    overlay
}
