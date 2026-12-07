//! `DialogButton`: the big sheared button of the pause, fail and results overlays.
//!
//! lazer: osu.Game/Graphics/UserInterface/DialogButton.cs DialogButton
//! lazer: osu.Game/Screens/Play/GameplayMenuOverlay.cs GameplayMenuOverlay.Button (the subclass the overlays use)
//! framework: osu.Framework/Graphics/Containers/ClickableContainer.cs ClickableContainer.OnClick
//! lazer: osu.Game/Graphics/Containers/OsuClickableContainer.cs OsuClickableContainer (the `HoverClickSounds` and the `content` container)
//!
//! The tree is the one the oracle dumps: `Button > [HoverClickSounds, content > [glow, masked colour container, text]]`. Its state
//! (`State`, `StateChanged`) lives in a `DialogButton` handle that the handlers share; the selection container subscribes to it.

use crate::colour::{darken, opacity};
use crate::hover::{add_hover_sounds, HoverSampleSet, LastHoverPlayback};
use crate::report::Reporter;
use crate::text::add_osu_sprite_text;
use osu_ui::*;
use std::cell::{Cell, RefCell};
use std::rc::Rc;

/// lazer: osu.Game/Graphics/UserInterface/IStateful.cs / SelectionState
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum SelectionState {
    NotSelected,
    Selected,
}

/// lazer: OsuGame.SHEAR
pub const SHEAR: Vec2 = v2(0.2, 0.0);

const IDLE_WIDTH: f32 = 0.8;
const HOVER_WIDTH: f32 = 0.9;
const HOVER_DURATION: f64 = 400.0;
const CLICK_DURATION: f64 = 200.0;

/// `ClickableContainer.Action`: runs when the button is clicked (and enabled). `Reporter` is where it tells the trace what it did.
pub type ButtonAction = Box<dyn FnMut(&mut Tree, &mut dyn Reporter)>;

type StateHandler = Rc<dyn Fn(&mut Tree, SelectionState)>;

/// How the subclass reacts to the mouse (`GameplayMenuOverlay.Button` overrides `OnHover` and `OnMouseMove`).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum ButtonKind {
    /// `DialogButton`: hovering selects it.
    Plain,
    /// `GameplayMenuOverlay.Button`: `OnHover => true` (no selection), moving the mouse over it selects it ("required to ensure keyboard
    /// navigation always starts from an extremity (unless the cursor is moved)").
    GameplayMenu,
}

struct Inner {
    root: NodeId,
    colour_container: NodeId,
    glow_container: NodeId,
    left_glow: NodeId,
    centre_glow: NodeId,
    right_glow: NodeId,
    sprite_text: NodeId,
    state: Cell<SelectionState>,
    subscribers: RefCell<Vec<StateHandler>>,
    click_animating: Cell<bool>,
    /// `LoadComplete` has run (it subscribes `selectionChanged` and binds `Enabled` to `updateColour`)
    loaded: Cell<bool>,
    enabled: Rc<Cell<bool>>,
    button_colour: Cell<Color4>,
    action: RefCell<Option<ButtonAction>>,
}

/// A `DialogButton` in the tree. Cloning gives another handle to the same button.
#[derive(Clone)]
pub struct DialogButton {
    inner: Rc<Inner>,
}

impl DialogButton {
    /// The button's root node (`Button`).
    pub fn node(&self) -> NodeId {
        self.inner.root
    }

    /// `ColourContainer`: the masked, sheared colour box a subclass adds to (`PopupDialogDangerousButton`'s progress box).
    pub fn colour_container(&self) -> NodeId {
        self.inner.colour_container
    }

    /// `DialogButton.State`
    pub fn state(&self) -> SelectionState {
        self.inner.state.get()
    }

    /// `DialogButton.State = value`: `StateChanged` is raised when it changed.
    pub fn set_state(&self, tree: &mut Tree, value: SelectionState) {
        if self.inner.state.get() == value {
            return;
        }
        self.inner.state.set(value);
        self.invoke_state_changed(tree, value);
    }

    /// `StateChanged?.Invoke(state)`: every subscriber, in subscription order.
    pub fn invoke_state_changed(&self, tree: &mut Tree, state: SelectionState) {
        let subs: Vec<StateHandler> = self.inner.subscribers.borrow().clone();
        for s in subs {
            s(tree, state);
        }
    }

    /// `StateChanged += handler`
    pub fn subscribe(&self, handler: impl Fn(&mut Tree, SelectionState) + 'static) {
        self.inner.subscribers.borrow_mut().push(Rc::new(handler));
    }

    /// `ClickableContainer.Enabled`
    pub fn enabled(&self) -> bool {
        self.inner.enabled.get()
    }

    /// `ButtonColour`
    pub fn button_colour(&self) -> Color4 {
        self.inner.button_colour.get()
    }

    /// `ClickableContainer.Action = action` (sets `Enabled`).
    pub fn set_action(&self, tree: &mut Tree, action: Option<ButtonAction>) {
        let some = action.is_some();
        *self.inner.action.borrow_mut() = action;
        self.set_enabled(tree, some);
    }

    fn set_enabled(&self, tree: &mut Tree, value: bool) {
        if self.inner.enabled.get() != value {
            self.inner.enabled.set(value);
            // Enabled.BindValueChanged(_ => updateColour()), bound in LoadComplete
            if self.inner.loaded.get() {
                self.update_colour(tree);
            }
        }
    }

    /// lazer: DialogButton.LoadComplete: `StateChanged += selectionChanged; Enabled.BindValueChanged(_ => updateColour(), true)`. Until
    /// then the button shows the colour `ButtonColour` gave it while it was still disabled (darkened), and ignores state changes.
    pub fn load_complete(&self, tree: &mut Tree) {
        if self.inner.loaded.replace(true) {
            return;
        }
        let b = self.clone();
        self.subscribe(move |tree, s| b.selection_changed(tree, s));
        self.update_colour(tree);
    }

    /// `ButtonColour = colour`
    pub fn set_button_colour(&self, tree: &mut Tree, colour: Color4) {
        self.inner.button_colour.set(colour);
        self.update_colour(tree);
    }

    /// `Text = text`
    pub fn set_text(&self, tree: &mut Tree, text: &str) {
        tree.set_text(self.inner.sprite_text, text);
    }

    /// `DialogButton.TextSize = size` (`spriteText.Font = spriteText.Font.With(size: size)`)
    pub fn set_text_size(&self, tree: &mut Tree, size: f32) {
        let font = tree.node(self.inner.sprite_text).text.as_ref().map(|t| t.font.clone()).unwrap_or_else(OsuFont::default_font);
        tree.set_font(self.inner.sprite_text, font.with_size(size));
    }

    /// `Drawable.TriggerClick()`: the button's own `OnClick` (a click from code, not through the input manager).
    pub fn trigger_click(&self, tree: &mut Tree, rep: &mut dyn Reporter) -> bool {
        self.on_click(tree, rep)
    }

    /// lazer: DialogButton.updateColour
    fn update_colour(&self, tree: &mut Tree) {
        let c = if self.inner.enabled.get() { self.inner.button_colour.get() } else { darken(self.inner.button_colour.get(), 0.8) };
        tree.set_colour(self.inner.colour_container, ColourInfo::from_color4(c));
        // updateGlow
        let col = c;
        let clear = Color4::new(col.r, col.g, col.b, 0.0);
        tree.set_colour(self.inner.left_glow, ColourInfo::gradient_horizontal(SrgbColour(clear), SrgbColour(col)));
        tree.set_colour(self.inner.centre_glow, ColourInfo::from_color4(col));
        tree.set_colour(self.inner.right_glow, ColourInfo::gradient_horizontal(SrgbColour(col), SrgbColour(clear)));
    }

    /// lazer: DialogButton.selectionChanged
    fn selection_changed(&self, tree: &mut Tree, new_state: SelectionState) {
        let i = &self.inner;
        if i.click_animating.get() {
            return;
        }
        let q = Easing::OutQuint;
        if new_state == SelectionState::Selected {
            tree.apply_op(i.sprite_text, Op::SpacingTo { spacing: v2(1.4, 0.0), duration: HOVER_DURATION, easing: q });
            tree.apply_op(i.sprite_text, Op::ScaleTo { scale: v2(1.02, 1.02), duration: HOVER_DURATION, easing: q });
            tree.apply_op(i.colour_container, Op::ResizeWidthTo { width: HOVER_WIDTH, duration: HOVER_DURATION, easing: q });
            tree.apply_op(i.glow_container, Op::ResizeWidthTo { width: HOVER_WIDTH * 1.08, duration: HOVER_DURATION, easing: q });
            tree.apply_op(i.glow_container, Op::FadeIn { duration: HOVER_DURATION, easing: q });
        } else {
            tree.apply_op(i.colour_container, Op::ResizeWidthTo { width: IDLE_WIDTH, duration: HOVER_DURATION / 2.0, easing: q });
            tree.apply_op(i.glow_container, Op::ResizeWidthTo { width: IDLE_WIDTH * 1.08, duration: HOVER_DURATION, easing: q });
            tree.apply_op(i.sprite_text, Op::SpacingTo { spacing: Vec2::ZERO, duration: HOVER_DURATION / 2.0, easing: q });
            tree.apply_op(i.sprite_text, Op::ScaleTo { scale: Vec2::ONE, duration: HOVER_DURATION / 2.0, easing: q });
            tree.apply_op(i.glow_container, Op::FadeOut { duration: HOVER_DURATION / 2.0, easing: q });
        }
    }

    /// lazer: DialogButton.OnClick + ClickableContainer.OnClick. Returns `true` (the click is handled).
    fn on_click(&self, tree: &mut Tree, rep: &mut dyn Reporter) -> bool {
        let i = &self.inner;
        if i.enabled.get() {
            let flash = tree.add(i.colour_container, Kind::Box);
            tree.set_relative_size_axes(flash, Axes::BOTH);
            tree.set_width(flash, 1.0);
            tree.set_height(flash, 1.0);
            tree.set_colour(flash, ColourInfo::from_color4(i.button_colour.get()));
            tree.set_blending(flash, BlendingParameters::ADDITIVE);
            tree.set_alpha(flash, 0.05);
            let s = tree.apply_op(flash, Op::FadeOutFromOne { duration: 100.0, easing: Easing::None });
            tree.seq_append_op(s, Op::Expire { calculate_lifetime_start: false });

            i.click_animating.set(true);
            let width = tree.node(i.colour_container).size.x * 1.05;
            let s = tree.apply_op(i.colour_container, Op::ResizeWidthTo { width, duration: 100.0, easing: Easing::OutQuint });
            let me = self.clone();
            tree.seq_on_complete(s, move |tree, _| {
                me.inner.click_animating.set(false);
                let st = me.inner.state.get();
                me.invoke_state_changed(tree, st);
            });
        }
        // ClickableContainer.OnClick
        if i.enabled.get() {
            // the action may be replaced while it runs: take it out for the call
            let taken = i.action.borrow_mut().take();
            if let Some(mut a) = taken {
                a(tree, rep);
                let mut slot = i.action.borrow_mut();
                if slot.is_none() {
                    *slot = Some(a);
                }
            }
        }
        true
    }
}

/// `new DialogButton(sampleSet)` (or its `GameplayMenuOverlay.Button` subclass, which the dump calls `type_name`) added to `parent`.
///
/// The properties the overlay sets (`Text`, `ButtonColour`, `Origin`, `Anchor`, `Height`, `Action`) are the caller's to set on the
/// returned handle and node, in the order of the object initialiser (the colour is recomputed on each).
#[allow(clippy::too_many_arguments)]
pub fn add_dialog_button(tree: &mut Tree, input: &mut InputManager, parent: NodeId, type_name: &'static str, kind: ButtonKind, sample_set: HoverSampleSet, last_playback: LastHoverPlayback) -> DialogButton {
    // OsuClickableContainer / ClickableContainer: Enabled is false until an Action is set
    let enabled = Rc::new(Cell::new(false));
    let root = tree.add(parent, Kind::Container);
    tree.set_type_name(root, type_name);
    // DialogButton(): RelativeSizeAxes = Axes.X
    tree.set_relative_size_axes(root, Axes::X);
    tree.set_width(root, 1.0);

    // OsuClickableContainer.load: AddRangeInternal [samples, content]
    add_hover_sounds(tree, input, root, sample_set, true, last_playback, enabled.clone());
    let content = tree.add(root, Kind::Container);
    tree.set_relative_size_axes(content, Axes::BOTH);
    tree.set_width(content, 1.0);
    tree.set_height(content, 1.0);

    // glowContainer
    let glow_container = tree.add(content, Kind::Container);
    tree.set_origin(glow_container, Anchor::CENTRE);
    tree.set_anchor(glow_container, Anchor::CENTRE);
    tree.set_relative_size_axes(glow_container, Axes::BOTH);
    tree.set_shear(glow_container, SHEAR);
    tree.set_width(glow_container, IDLE_WIDTH);
    tree.set_alpha(glow_container, 0.0);
    let glow_box = |tree: &mut Tree, origin: Anchor, width: f32| {
        let b = tree.add(glow_container, Kind::Box);
        tree.set_relative_size_axes(b, Axes::BOTH);
        tree.set_origin(b, origin);
        tree.set_anchor(b, origin);
        tree.set_width(b, width);
        tree.set_height(b, 1.0);
        b
    };
    let left_glow = glow_box(tree, Anchor::TOP_LEFT, 0.125);
    let centre_glow = glow_box(tree, Anchor::CENTRE, 0.75);
    let right_glow = glow_box(tree, Anchor::TOP_RIGHT, 0.125);

    // the masking container around the colour container
    let outer = tree.add(content, Kind::Container);
    tree.set_relative_size_axes(outer, Axes::BOTH);
    tree.set_origin(outer, Anchor::CENTRE);
    tree.set_anchor(outer, Anchor::CENTRE);
    tree.set_masking(outer, true);

    // ColourContainer
    let colour_container = tree.add(outer, Kind::Container);
    tree.set_corner_radius(colour_container, 5.0);
    tree.set_relative_size_axes(colour_container, Axes::BOTH);
    tree.set_origin(colour_container, Anchor::CENTRE);
    tree.set_anchor(colour_container, Anchor::CENTRE);
    tree.set_width(colour_container, IDLE_WIDTH);
    tree.set_masking(colour_container, true);
    tree.set_edge_effect(colour_container, EdgeEffect { kind: EdgeEffectType::Shadow, radius: 6.0, roundness: 0.0, offset: Vec2::ZERO, colour: opacity(Color4::BLACK, 0.05), hollow: false });
    // Colour = ButtonColour (still the default Color4: transparent black)
    tree.set_colour(colour_container, ColourInfo::from_color4(Color4::new(0.0, 0.0, 0.0, 0.0)));
    tree.set_shear(colour_container, SHEAR);

    let bg = tree.add(colour_container, Kind::Box);
    tree.set_edge_smoothness(bg, v2(2.0, 0.0));
    tree.set_relative_size_axes(bg, Axes::BOTH);
    // (a new `Box { RelativeSizeAxes = Both }` has no parent when the axes are set: its relative size is 1)
    tree.set_width(bg, 1.0);
    tree.set_height(bg, 1.0);

    let tri_mask = tree.add(colour_container, Kind::Container);
    tree.set_relative_size_axes(tri_mask, Axes::BOTH);
    tree.set_masking(tri_mask, true);
    tree.set_masking_smoothness(tri_mask, 0.0);
    let tri = tree.add(tri_mask, Kind::Triangles);
    tree.set_relative_size_axes(tri, Axes::BOTH);
    tree.set_alpha(tri, 0.1);
    {
        let st = tree.triangles_mut(tri);
        st.velocity = 0.7;
        st.clamp_axes = Axes::Y;
    }
    // TrianglesV2 draws its numbers from the framework's static `RNG`
    tree.set_triangles_rng(tri, Box::new(crate::rng::next_single));
    tree.set_blending(tri, BlendingParameters::ADDITIVE);
    tree.set_shear(tri, v2(-SHEAR.x, -SHEAR.y));

    // spriteText
    let sprite_text = add_osu_sprite_text(tree, content);
    tree.set_anchor(sprite_text, Anchor::CENTRE);
    tree.set_origin(sprite_text, Anchor::CENTRE);
    tree.set_font(sprite_text, OsuFont::get_font(Typeface::Torus, 28.0, FontWeight::Bold, false, false));
    tree.set_shadow(sprite_text, true);
    tree.set_shadow_colour(sprite_text, Color4::new(0.0, 0.0, 0.0, 0.1));
    tree.set_colour(sprite_text, ColourInfo::from_color4(Color4::WHITE));

    let button = DialogButton {
        inner: Rc::new(Inner {
            root,
            colour_container,
            glow_container,
            left_glow,
            centre_glow,
            right_glow,
            sprite_text,
            state: Cell::new(SelectionState::NotSelected),
            subscribers: RefCell::new(Vec::new()),
            click_animating: Cell::new(false),
            loaded: Cell::new(false),
            enabled,
            button_colour: Cell::new(Color4::new(0.0, 0.0, 0.0, 0.0)),
            action: RefCell::new(None),
        }),
    };

    // the handlers of the root
    tree.set_input(root, InputProps { handle_positional_input: true, ..InputProps::DEFAULT });
    let b = button.clone();
    input.set_handler(
        root,
        Box::new(move |tree, ctx, ev| match &ev.kind {
            EventKind::Hover => {
                if kind == ButtonKind::Plain {
                    // DialogButton.OnHover
                    b.set_state(tree, SelectionState::Selected);
                }
                true
            }
            EventKind::HoverLost => {
                b.set_state(tree, SelectionState::NotSelected);
                false
            }
            EventKind::MouseMove { .. } => {
                if kind == ButtonKind::GameplayMenu {
                    b.set_state(tree, SelectionState::Selected);
                }
                false
            }
            EventKind::MouseDown { .. } => {
                tree.apply_op(b.inner.colour_container, Op::ResizeWidthTo { width: HOVER_WIDTH * 0.98, duration: CLICK_DURATION * 4.0, easing: Easing::OutQuad });
                false
            }
            EventKind::MouseUp { .. } => {
                if b.state() == SelectionState::Selected {
                    tree.apply_op(b.inner.colour_container, Op::ResizeWidthTo { width: HOVER_WIDTH, duration: CLICK_DURATION, easing: Easing::In });
                }
                false
            }
            EventKind::Click { .. } => b.on_click(tree, ctx),
            _ => false,
        }),
    );
    button
}
