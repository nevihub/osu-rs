//! `MainMenuButton`: one of the sheared buttons of the main menu (and `DailyChallengeButton`, which only differs in its background and a
//! countdown line).
//!
//! lazer: osu.Game/Screens/Menu/MainMenuButton.cs MainMenuButton
//! lazer: osu.Game/Screens/Menu/DailyChallengeButton.cs DailyChallengeButton (the tree; the room it would show needs the online API)
//!
//! The tree is the one the oracle dumps (`MainMenuButton > [background > [backgroundContent, hover layer], content > [text, icon]]`). The
//! button's state (`State`, `ButtonSystemState`) lives in an [`Rc`] the handlers and the system share.
//!
//! lazer has no disabled state for these buttons: the online ones call `loginOverlay.Show()` while offline and `Edit` opens a submenu.
//! The offline client wants the ones it cannot serve greyed out and inert. // shortcut: a disabled button is drawn at alpha 0.5 (its
//! background and content get a half-transparent colour) and ignores hover, click and keys; when to upgrade: if lazer gets a disabled look.

use super::beat::{BeatSource, BeatSynced};
use super::events::{Assets, Outbox};
use crate::report::Reporter;
use crate::text::init_osu_sprite_text;
use osu_ui::*;
use std::cell::{Cell, RefCell};
use std::rc::Rc;

pub const BOUNCE_COMPRESSION: f32 = 0.9;
pub const HOVER_SCALE: f32 = 1.2;
pub const BOUNCE_ROTATION: f32 = 8.0;
/// `ButtonSystem.BUTTON_WIDTH`
pub const BUTTON_WIDTH: f32 = 140.0;
/// `ButtonSystem.WEDGE_WIDTH`
pub const WEDGE_WIDTH: f32 = 20.0;
/// `ButtonArea.BUTTON_AREA_HEIGHT`
pub const BUTTON_AREA_HEIGHT: f32 = 100.0;

/// lazer: ButtonSystemState
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug)]
pub enum ButtonSystemState {
    Exit = 0,
    Initial = 1,
    TopLevel = 2,
    Play = 3,
    Multi = 4,
    Edit = 5,
    EnteringMode = 6,
}

impl ButtonSystemState {
    pub fn name(self) -> &'static str {
        match self {
            ButtonSystemState::Exit => "Exit",
            ButtonSystemState::Initial => "Initial",
            ButtonSystemState::TopLevel => "TopLevel",
            ButtonSystemState::Play => "Play",
            ButtonSystemState::Multi => "Multi",
            ButtonSystemState::Edit => "Edit",
            ButtonSystemState::EnteringMode => "EnteringMode",
        }
    }
}

/// lazer: ButtonState
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum ButtonState {
    Contracted,
    Expanded,
    Exploded,
}

/// Why a button's action runs (`UIEvent`): a click of the mouse (`MouseEvent`) or a key.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct ClickInfo {
    pub mouse: bool,
}

/// `Action<MainMenuButton, UIEvent>`
pub type ClickAction = Rc<dyn Fn(&mut Tree, &mut dyn Reporter, ClickInfo)>;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum ButtonKind {
    Plain,
    /// `DailyChallengeButton`
    DailyChallenge,
}

/// The constructor arguments of a button.
pub struct ButtonSpec {
    pub text: &'static str,
    /// `sampleName`: empty plays `UI/button-select`
    pub sample: &'static str,
    pub icon: Option<Texture>,
    pub colour: Color4,
    pub keys: Vec<Key>,
    /// `Padding`: the content's padding (the wedge)
    pub padding: MarginPadding,
    pub kind: ButtonKind,
    pub visible_min: ButtonSystemState,
    pub visible_max: ButtonSystemState,
}

struct Inner {
    root: NodeId,
    background: NodeId,
    background_content: NodeId,
    hover_layer: NodeId,
    content: NodeId,
    icon: NodeId,
    kind: ButtonKind,
    base_size: Vec2,
    padding: MarginPadding,
    sample: &'static str,
    keys: Vec<Key>,
    visible_min: Cell<ButtonSystemState>,
    visible_max: Cell<ButtonSystemState>,
    state: Cell<ButtonState>,
    system_state: Cell<ButtonSystemState>,
    contract_style: Cell<i32>,
    rightward: Cell<bool>,
    hovered: Cell<bool>,
    disabled: Cell<bool>,
    /// osu-rs: a greyed button still runs its action when clicked (the app answers with why it is greyed), without sound or flash.
    runs_when_disabled: Cell<bool>,
    /// lazer's `DailyChallengeButton` stays contracted while there is no daily challenge (always, offline).
    stays_contracted: Cell<bool>,
    /// `LoadComplete` ran (the first update that reaches the button, which needs every ancestor present)
    loaded: Cell<bool>,
    beat: RefCell<BeatSynced>,
    action: RefCell<Option<ClickAction>>,
    out: Outbox,
    /// the sample channel of the last click is stopped by `StopSamplePlayback` (only the app can stop a playing sample)
    last_click_sample: RefCell<Option<String>>,
}

/// A `MainMenuButton` in the tree. Cloning gives another handle to the same button.
#[derive(Clone)]
pub struct MainMenuButton(Rc<Inner>);

/// `FinishTransforms(true)`: the transforms of the node and of every descendant jump to their end.
pub fn finish_recursive(tree: &mut Tree, n: NodeId) {
    tree.finish_transforms(n, None);
    let kids = tree.node(n).children.clone();
    for c in kids {
        finish_recursive(tree, c);
    }
}

fn full(tree: &mut Tree, n: NodeId, axes: Axes) {
    tree.set_relative_size_axes(n, axes);
}

impl MainMenuButton {
    /// `new MainMenuButton(text, sampleName, symbol, colour, clickAction, keys) { Padding }` (`DailyChallengeButton` for `kind`), added
    /// to `parent`, `LoadComplete` done.
    pub fn new(tree: &mut Tree, input: &mut InputManager, parent: NodeId, spec: ButtonSpec, out: &Outbox) -> MainMenuButton {
        let root = tree.add(parent, Kind::Container);
        tree.set_type_name(root, if spec.kind == ButtonKind::DailyChallenge { "DailyChallengeButton" } else { "MainMenuButton" });
        tree.set_auto_size_axes(root, Axes::BOTH);
        tree.set_alpha(root, 0.0);
        // BaseSize: the daily challenge's is wider
        let base_size = if spec.kind == ButtonKind::DailyChallenge { v2(BUTTON_WIDTH * 1.3, BUTTON_AREA_HEIGHT) } else { v2(BUTTON_WIDTH, BUTTON_AREA_HEIGHT) };

        // background (always present: the box needs to be there for the flow's size)
        let background = tree.add(root, Kind::Container);
        tree.set_always_present(background, true);
        tree.set_masking(background, true);
        tree.set_masking_smoothness(background, 2.0);
        tree.set_edge_effect(background, EdgeEffect { kind: EdgeEffectType::Shadow, radius: 8.0, roundness: 5.0, offset: Vec2::ZERO, colour: Color4::new(0.0, 0.0, 0.0, 0.2), hollow: false });
        tree.set_anchor(background, Anchor::CENTRE);
        tree.set_origin(background, Anchor::CENTRE);
        // CreateBackground
        let background_content = match spec.kind {
            ButtonKind::Plain => {
                let c = tree.add(background, Kind::Container);
                let b = tree.add(c, Kind::Box);
                tree.set_edge_smoothness(b, v2(1.5, 0.0));
                full(tree, b, Axes::BOTH);
                tree.set_size(b, v2(1.0, 1.0));
                tree.set_colour(b, ColourInfo::from_color4(spec.colour));
                c
            }
            ButtonKind::DailyChallenge => {
                let c = tree.add(background, Kind::Container);
                tree.set_type_name(c, "BufferedContainer");
                tree.set_buffered(c, Some(Buffered::default()));
                // UpdateableOnlineBeatmapSetCover with no online info: its placeholder box
                let cover = tree.add(c, Kind::Container);
                tree.set_type_name(cover, "UpdateableOnlineBeatmapSetCover");
                tree.set_relative_size_axes(cover, Axes::Y);
                tree.set_anchor(cover, Anchor::CENTRE);
                tree.set_origin(cover, Anchor::CENTRE);
                tree.set_relative_position_axes(cover, Axes::BOTH);
                let placeholder = tree.add(cover, Kind::Box);
                full(tree, placeholder, Axes::BOTH);
                tree.set_size(placeholder, v2(1.0, 1.0));
                // lazer: UpdateableOnlineBeatmapSetCover.ctor Box { Colour = OsuColour.Gray(0.2f) }
                tree.set_colour(placeholder, ColourInfo::from_color4(Color4::new(0.2, 0.2, 0.2, 1.0)));
                let g = tree.add(c, Kind::Box);
                full(tree, g, Axes::BOTH);
                tree.set_size(g, v2(1.0, 1.0));
                let a = spec.colour;
                tree.set_colour(g, ColourInfo::gradient_vertical(SrgbColour(Color4::new(a.r, a.g, a.b, 0.2)), SrgbColour(a)));
                tree.set_blending(g, BlendingParameters::ADDITIVE);
                let b = tree.add(c, Kind::Box);
                full(tree, b, Axes::BOTH);
                tree.set_size(b, v2(1.0, 1.0));
                tree.set_colour(b, ColourInfo::from_color4(Color4::new(a.r, a.g, a.b, 0.7)));
                c
            }
        };
        full(tree, background_content, Axes::Y);
        tree.set_height(background_content, 1.0);
        tree.set_anchor(background_content, Anchor::CENTRE);
        tree.set_origin(background_content, Anchor::CENTRE);
        let hover_layer = tree.add_with_depth(background, Kind::Box, f32::MIN);
        tree.set_edge_smoothness(hover_layer, v2(1.5, 0.0));
        full(tree, hover_layer, Axes::BOTH);
        tree.set_size(hover_layer, v2(1.0, 1.0));
        tree.set_blending(hover_layer, BlendingParameters::ADDITIVE);
        tree.set_colour(hover_layer, ColourInfo::from_color4(Color4::WHITE));
        tree.set_alpha(hover_layer, 0.0);

        // content: label and icon
        let content = tree.add(root, Kind::Container);
        full(tree, content, Axes::BOTH);
        tree.set_size(content, v2(1.0, 1.0));
        tree.set_anchor(content, Anchor::CENTRE);
        tree.set_origin(content, Anchor::CENTRE);
        tree.set_padding(content, spec.padding);
        let text = tree.add(content, Kind::Text);
        init_osu_sprite_text(tree, text);
        tree.set_allow_multiline(text, false);
        tree.set_anchor(text, Anchor::BOTTOM_CENTRE);
        tree.set_origin(text, Anchor::BOTTOM_CENTRE);
        tree.set_margin(text, MarginPadding { left: -3.0, right: 0.0, top: 0.0, bottom: 7.0 });
        tree.set_text(text, spec.text);
        let icon = osu_ui::icons::add_sprite_icon(tree, content, spec.icon.clone());
        // shortcut: `SpriteIcon.Shadow = true` (a dark copy of the glyph behind it) is not drawn: osu-ui has no icon shadow; upgrade when it has
        tree.set_anchor(icon, Anchor::CENTRE);
        tree.set_origin(icon, Anchor::CENTRE);
        tree.set_size(icon, v2(32.0, 32.0));
        tree.set_margin(icon, MarginPadding { left: 0.0, right: 0.0, top: -4.0, bottom: 0.0 });
        if spec.kind == ButtonKind::DailyChallenge {
            // Content.Add(countdown): OsuSpriteText, 12 pt, hidden until a room has an end date
            let countdown = tree.add(content, Kind::Text);
            init_osu_sprite_text(tree, countdown);
            tree.set_allow_multiline(countdown, false);
            tree.set_anchor(countdown, Anchor::BOTTOM_CENTRE);
            tree.set_origin(countdown, Anchor::BOTTOM_CENTRE);
            tree.set_margin(countdown, MarginPadding { left: -3.0, right: 0.0, top: 0.0, bottom: 22.0 });
            tree.set_font(countdown, OsuFont::default_font().with_size(12.0));
            tree.set_alpha(countdown, 0.0);
        }

        let inner = Rc::new(Inner {
            root,
            background,
            background_content,
            hover_layer,
            content,
            icon,
            kind: spec.kind,
            base_size,
            padding: spec.padding,
            sample: spec.sample,
            keys: spec.keys,
            visible_min: Cell::new(spec.visible_min),
            visible_max: Cell::new(spec.visible_max),
            state: Cell::new(ButtonState::Contracted),
            system_state: Cell::new(ButtonSystemState::Exit),
            contract_style: Cell::new(0),
            rightward: Cell::new(false),
            hovered: Cell::new(false),
            disabled: Cell::new(false),
            runs_when_disabled: Cell::new(false),
            stays_contracted: Cell::new(false),
            loaded: Cell::new(false),
            beat: RefCell::new(BeatSynced::new(0.0)),
            action: RefCell::new(None),
            out: out.clone(),
            last_click_sample: RefCell::new(None),
        });
        let button = MainMenuButton(inner);
        button.attach_handlers(tree, input);
        button
    }

    /// `initialSize => BaseSize + Padding.Total`
    fn initial_size(&self) -> Vec2 {
        self.0.base_size + self.0.padding.total()
    }

    /// `Drawable.UpdateSubTree` reached the button: `LoadComplete` runs once.
    pub fn ensure_loaded(&self, tree: &mut Tree) {
        if !self.0.loaded.replace(true) {
            self.load_complete(tree);
        }
    }

    /// lazer: MainMenuButton.LoadComplete
    fn load_complete(&self, tree: &mut Tree) {
        let i = &self.0;
        let initial = self.initial_size();
        tree.set_shear(i.background, v2(WEDGE_WIDTH / initial.y, 0.0));
        tree.set_width(i.background_content, 2.0 * initial.x);
        tree.set_shear(i.background_content, v2(-(WEDGE_WIDTH / initial.y), 0.0));
        self.animate_state(tree);
        // `FinishTransforms(true)`
        finish_recursive(tree, i.root);
        tree.set_always_present(i.root, i.state.get() == ButtonState::Expanded);
        let n = i.content;
        let _ = n;
    }

    fn attach_handlers(&self, tree: &mut Tree, input: &mut InputManager) {
        let i = &self.0;
        // ReceivePositionalInputAt => background.ReceivePositionalInputAt
        tree.set_hit_test(i.root, HitTest::Delegate(i.background));
        tree.set_input(i.root, InputProps { handle_positional_input: false, handle_non_positional_input: false, ..InputProps::DEFAULT });
        let b = self.clone();
        input.set_handler(
            i.root,
            Box::new(move |tree, ctx, ev| match &ev.kind {
                EventKind::Hover => b.on_hover(tree, ctx),
                EventKind::HoverLost => {
                    b.on_hover_lost(tree);
                    false
                }
                EventKind::MouseDown { .. } => {
                    if !b.0.disabled.get() {
                        tree.apply_op(b.0.hover_layer, Op::FadeTo { alpha: 0.1, duration: 1000.0, easing: Easing::OutQuint });
                    }
                    false
                }
                EventKind::MouseUp { .. } => {
                    if !b.0.disabled.get() {
                        tree.apply_op(b.0.hover_layer, Op::FadeTo { alpha: 0.0, duration: 1000.0, easing: Easing::OutQuint });
                    }
                    false
                }
                EventKind::Click { .. } => {
                    b.trigger(tree, ctx, ClickInfo { mouse: true });
                    true
                }
                EventKind::KeyDown { key, repeat } => {
                    // OnKeyDown: no repeats, no modifiers held
                    if *repeat || ev.keys.iter().any(|k| k.is_modifier() && !(*k == *key)) {
                        return false;
                    }
                    if b.0.keys.contains(key) {
                        b.trigger(tree, ctx, ClickInfo { mouse: false });
                        return true;
                    }
                    false
                }
                _ => false,
            }),
        );
    }

    pub fn node(&self) -> NodeId {
        self.0.root
    }

    /// `Action` of the click
    pub fn set_action(&self, action: ClickAction) {
        *self.0.action.borrow_mut() = Some(action);
    }

    pub fn state(&self) -> ButtonState {
        self.0.state.get()
    }

    pub fn set_visible_state(&self, state: ButtonSystemState) {
        self.0.visible_min.set(state);
        self.0.visible_max.set(state);
    }

    /// Greys the button out and makes it inert (see the module docs).
    pub fn set_disabled(&self, tree: &mut Tree, disabled: bool) {
        let i = &self.0;
        if i.disabled.get() == disabled {
            return;
        }
        i.disabled.set(disabled);
        let c = if disabled { Color4::new(1.0, 1.0, 1.0, 0.5) } else { Color4::WHITE };
        tree.set_colour(i.background, ColourInfo::from_color4(c));
        tree.set_colour(i.content, ColourInfo::from_color4(c));
    }

    /// osu-rs: see the field `runs_when_disabled`.
    pub fn set_runs_when_disabled(&self, v: bool) {
        self.0.runs_when_disabled.set(v);
    }

    pub fn disabled(&self) -> bool {
        self.0.disabled.get()
    }

    /// lazer's `DailyChallengeButton.UpdateState`: `info.Value == null` keeps the button contracted. The offline client only does that to
    /// compare with the oracle (it shows the button greyed instead).
    pub fn set_stays_contracted(&self, tree: &mut Tree, v: bool) {
        self.0.stays_contracted.set(v);
        self.update_state(tree);
    }

    pub fn hovered(&self) -> bool {
        self.0.hovered.get()
    }

    /// lazer: MainMenuButton.OnHover
    fn on_hover(&self, tree: &mut Tree, ctx: &mut dyn Reporter) -> bool {
        let i = &self.0;
        i.hovered.set(true);
        if i.disabled.get() || i.state.get() != ButtonState::Expanded {
            return true;
        }
        let duration = i.beat.borrow().time_until_next_beat;
        tree.clear_transforms(i.icon, None);
        let rot = if i.rightward.get() { -BOUNCE_ROTATION } else { BOUNCE_ROTATION };
        tree.apply_op(i.icon, Op::RotateTo { rotation: rot, duration, easing: Easing::InOutSine });
        tree.apply_op(i.icon, Op::ScaleTo { scale: v2(HOVER_SCALE, HOVER_SCALE * BOUNCE_COMPRESSION), duration, easing: Easing::Out });
        i.out.play(ctx, "Menu/button-hover", 1.0);
        tree.apply_op(i.background, Op::ResizeTo { size: self.initial_size() * v2(1.5, 1.0), duration: 500.0, easing: Easing::OutElastic });
        true
    }

    /// lazer: MainMenuButton.OnHoverLost
    fn on_hover_lost(&self, tree: &mut Tree) {
        let i = &self.0;
        i.hovered.set(false);
        if i.disabled.get() {
            return;
        }
        tree.clear_transforms(i.icon, None);
        tree.apply_op(i.icon, Op::RotateTo { rotation: 0.0, duration: 500.0, easing: Easing::Out });
        tree.apply_op(i.icon, Op::MoveTo { position: Vec2::ZERO, duration: 500.0, easing: Easing::Out });
        tree.apply_op(i.icon, Op::ScaleTo { scale: Vec2::ONE, duration: 200.0, easing: Easing::Out });
        if i.state.get() == ButtonState::Expanded {
            tree.apply_op(i.background, Op::ResizeTo { size: self.initial_size(), duration: 500.0, easing: Easing::OutElastic });
        }
    }

    /// lazer: MainMenuButton.trigger
    pub fn trigger(&self, tree: &mut Tree, rep: &mut dyn Reporter, info: ClickInfo) {
        let i = &self.0;
        if i.disabled.get() {
            if i.runs_when_disabled.get()
                && let Some(a) = i.action.borrow().clone()
            {
                a(tree, rep, info);
            }
            return;
        }
        let name = if i.sample.is_empty() { "UI/button-select".to_string() } else { format!("Menu/{}", i.sample) };
        i.out.play(rep, &name, 1.0);
        *i.last_click_sample.borrow_mut() = Some(name);
        let action = i.action.borrow().clone();
        if let Some(a) = action {
            a(tree, rep, info);
        }
        self.flash_hover_layer(tree);
    }

    /// The end of `MainMenuButton.trigger`: `boxHoverLayer.ClearTransforms(); Alpha = 0.9f; FadeOut(800, Easing.OutExpo)`.
    pub fn flash_hover_layer(&self, tree: &mut Tree) {
        let i = &self.0;
        tree.clear_transforms(i.hover_layer, None);
        tree.set_alpha(i.hover_layer, 0.9);
        tree.apply_op(i.hover_layer, Op::FadeOut { duration: 800.0, easing: Easing::OutExpo });
    }

    /// `TriggerClick()` (a programmatic click: the event of a mouse click).
    pub fn trigger_click(&self, tree: &mut Tree, rep: &mut dyn Reporter) {
        self.trigger(tree, rep, ClickInfo { mouse: true });
    }

    /// `StopSamplePlayback`: the app stops this sample if it still plays.
    pub fn take_playing_sample(&self) -> Option<String> {
        self.0.last_click_sample.borrow_mut().take()
    }

    /// `ButtonSystemState = value`
    pub fn set_button_system_state(&self, tree: &mut Tree, value: ButtonSystemState) {
        let i = &self.0;
        if i.system_state.get() == value {
            return;
        }
        i.system_state.set(value);
        self.update_state(tree);
    }

    /// lazer: MainMenuButton.UpdateState (and `DailyChallengeButton.UpdateState`)
    fn update_state(&self, tree: &mut Tree) {
        let i = &self.0;
        if i.kind == ButtonKind::DailyChallenge && i.stays_contracted.get() {
            i.contract_style.set(0);
            self.set_state(tree, ButtonState::Contracted);
            return;
        }
        i.contract_style.set(0);
        let s = i.system_state.get();
        match s {
            ButtonSystemState::Initial => self.set_state(tree, ButtonState::Contracted),
            ButtonSystemState::EnteringMode => {
                i.contract_style.set(1);
                self.set_state(tree, ButtonState::Contracted);
            }
            _ => {
                if s <= i.visible_max.get() && s >= i.visible_min.get() {
                    self.set_state(tree, ButtonState::Expanded);
                } else if s < i.visible_min.get() {
                    self.set_state(tree, ButtonState::Contracted);
                } else {
                    self.set_state(tree, ButtonState::Exploded);
                }
            }
        }
    }

    fn set_state(&self, tree: &mut Tree, value: ButtonState) {
        let i = &self.0;
        if i.state.get() == value {
            return;
        }
        i.state.set(value);
        tree.set_always_present(i.root, value == ButtonState::Expanded);
        self.animate_state(tree);
    }

    /// lazer: MainMenuButton.animateState
    fn animate_state(&self, tree: &mut Tree) {
        let i = &self.0;
        let initial = self.initial_size();
        match i.state.get() {
            ButtonState::Contracted => {
                if i.contract_style.get() == 1 {
                    tree.apply_op(i.background, Op::ResizeTo { size: initial * v2(0.0, 1.0), duration: 400.0, easing: Easing::InSine });
                    tree.apply_op(i.root, Op::FadeOut { duration: 800.0, easing: Easing::None });
                } else {
                    tree.apply_op(i.background, Op::ResizeTo { size: initial * v2(0.0, 1.0), duration: 500.0, easing: Easing::OutExpo });
                    tree.apply_op(i.root, Op::FadeOut { duration: 500.0, easing: Easing::None });
                }
            }
            ButtonState::Expanded => {
                let expand_duration = 500.0;
                tree.apply_op(i.background, Op::ResizeTo { size: initial, duration: expand_duration, easing: Easing::OutExpo });
                tree.apply_op(i.root, Op::FadeIn { duration: expand_duration / 6.0, easing: Easing::None });
            }
            ButtonState::Exploded => {
                let explode_duration = 200.0;
                tree.apply_op(i.background, Op::ResizeTo { size: initial * v2(2.0, 1.0), duration: explode_duration, easing: Easing::OutExpo });
                tree.apply_op(i.root, Op::FadeOut { duration: explode_duration / 4.0 * 3.0, easing: Easing::None });
            }
        }
    }

    /// lazer: MainMenuButton.HandlePositionalInput / HandleNonPositionalInput (properties, read when input is handled: call after `Tree::update`)
    pub fn refresh_input(&self, tree: &mut Tree) {
        let i = &self.0;
        let width = tree.node(i.background).size.x;
        let initial = self.initial_size();
        let state = i.state.get();
        let positional = state != ButtonState::Exploded && width / initial.x >= 0.8;
        let non_positional = state == ButtonState::Expanded;
        let cur = tree.node(i.root).input;
        if cur.handle_positional_input != positional || cur.handle_non_positional_input != non_positional {
            tree.set_input(i.root, InputProps { handle_positional_input: positional, handle_non_positional_input: non_positional, ..cur });
        }
    }

    /// lazer: MainMenuButton.Update (the content's alpha follows the background's width); then the beat (`BeatSyncedContainer.Update`, `OnNewBeat`).
    pub fn update(&self, tree: &mut Tree, src: &BeatSource, time: f64, rate: f64) {
        let i = &self.0;
        self.ensure_loaded(tree);
        let width = tree.node(i.background).size.x;
        let initial = self.initial_size();
        // the button is only updated while it is present
        if !tree.node(i.root).is_present() {
            return;
        }
        // lazer: MainMenuButton.Update (not run while the button is not present, so content keeps alpha 1)
        let a = ((width / initial.x - 0.5) / 0.3).clamp(0.0, 1.0);
        tree.set_alpha(i.content, a);
        let beat = i.beat.borrow_mut().update(src, time, rate);
        if let Some(b) = beat {
            tree.begin_delayed_sequence(i.root, b.sequence_delay, true);
            self.on_new_beat(tree, b.timing.beat_length);
            tree.end_delayed_sequence(i.root, b.sequence_delay, true);
        }
    }

    /// lazer: MainMenuButton.OnNewBeat
    fn on_new_beat(&self, tree: &mut Tree, beat_length: f64) {
        let i = &self.0;
        if !i.hovered.get() || i.disabled.get() {
            return;
        }
        let duration = beat_length / 2.0;
        let rot = if i.rightward.get() { BOUNCE_ROTATION } else { -BOUNCE_ROTATION };
        tree.apply_op(i.icon, Op::RotateTo { rotation: rot, duration: duration * 2.0, easing: Easing::InOutSine });
        let s = tree.apply_op(i.icon, Op::MoveToY { y: -10.0, duration, easing: Easing::Out });
        tree.seq_append_op(s, Op::ScaleTo { scale: v2(HOVER_SCALE, HOVER_SCALE), duration, easing: Easing::Out });
        let s = tree.seq_then(s, 0.0);
        tree.seq_append_op(s, Op::MoveToY { y: 0.0, duration, easing: Easing::In });
        tree.seq_append_op(s, Op::ScaleTo { scale: v2(HOVER_SCALE, HOVER_SCALE * BOUNCE_COMPRESSION), duration, easing: Easing::In });
        i.rightward.set(!i.rightward.get());
    }
}

/// `MainMenuButton` spec shortcuts used by the system.
pub fn spec(text: &'static str, sample: &'static str, icon: Option<Texture>, colour: Color4, keys: &[&str], padding: MarginPadding) -> ButtonSpec {
    ButtonSpec {
        text,
        sample,
        icon,
        colour,
        keys: keys.iter().map(|k| Key::parse(k)).collect(),
        padding,
        kind: ButtonKind::Plain,
        visible_min: ButtonSystemState::TopLevel,
        visible_max: ButtonSystemState::TopLevel,
    }
}

/// Convenience for the icons: an `OsuIcon` or `FontAwesome.Solid` glyph.
pub enum IconRef {
    Osu(&'static str),
    Solid(char),
}

impl IconRef {
    pub fn texture(&self, assets: &mut Assets) -> Option<Texture> {
        match self {
            IconRef::Osu(d) => assets.osu_icon(d),
            IconRef::Solid(c) => assets.solid(*c),
        }
    }
}
