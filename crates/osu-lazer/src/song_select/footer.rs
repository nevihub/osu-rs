//! The song select's footer: `ScreenFooter` with its back button and the mods, random and options buttons.
//!
//! lazer: osu.Game/Screens/Footer/ScreenFooter.cs ScreenFooter.load (layout, `HEIGHT`, spacing, padding)
//! lazer: osu.Game/Screens/Footer/ScreenFooterButton.cs ScreenFooterButton (ctor, `UpdateDisplay`, `Flash`)
//! lazer: osu.Game/Screens/Footer/ScreenBackButton.cs ScreenBackButton.load
//! lazer: osu.Game/Graphics/UserInterface/ShearedButton.cs ShearedButton (ctor, `updateState`, `OnMouseDown`/`OnMouseUp`)
//! lazer: osu.Game/Screens/Select/FooterButtonMods.cs, FooterButtonRandom.cs, FooterButtonOptions.cs (icon, text, accent colour)
//!
//! Checked against the oracle's `song-select-footer` target (`tests/it/song_select_footer.rs`): the tree of the footer with several sets of
//! selected mods. The mods button's display is in `footer_mods.rs`.
//!
//! The buttons' own transforms are ported (`AppearFromBottom` with its `index * 30` ms stagger when the footer shows, and while an
//! overlay such as the mod select is open `DisappearToBottom` / `AppearFromBottom` of the buttons after the overlay's own button).
//! `AppearFromLeft` / `DisappearToRight` (a screen change with `Direction.Horizontal`) are not ported: the song select never uses them.
//!
//! The options popover (`FooterButtonOptions.Popover`) is `options_popover.rs`; the button's tint while it is open (`OverlayState`) is `set_options_popover_visible`.

use super::footer_mods::{ModIconEnv, ModsDisplayNodes};
use super::footer_tooltips::SharedProvider;
use super::screen::{Env, SHEAR};
use super::theme::OverlayColourProvider;
use super::ui::*;
use crate::hover::{add_hover_sounds, HoverSampleSet};
use crate::mod_select::footer::MapInfo;
use crate::mod_select::model::Mod;
use osu_ui::*;
use std::cell::{Cell, RefCell};
use std::path::Path;
use std::rc::Rc;

/// lazer: ScreenFooter.HEIGHT
pub const HEIGHT: f32 = 50.0;
/// lazer: OsuGame.SCREEN_EDGE_MARGIN
pub const SCREEN_EDGE_MARGIN: f32 = 12.0;
/// lazer: ScreenFooterButton.CORNER_RADIUS, HEIGHT, BUTTON_WIDTH
pub const BUTTON_CORNER_RADIUS: f32 = 10.0;
pub const BUTTON_HEIGHT: f32 = 75.0;
pub const BUTTON_WIDTH: f32 = 116.0;
/// lazer: ScreenFooter.transition_duration
const TRANSITION_DURATION: f64 = 500.0;
/// lazer: ScreenFooter.delay_per_button
const DELAY_PER_BUTTON: f64 = 30.0;
/// lazer: `this.Delay(60).Schedule(() => content?.Show())` of ScreenFooter.RegisterActiveOverlayContainer
const OVERLAY_CONTENT_DELAY: f64 = 60.0;
/// lazer: ScreenBackButton.BUTTON_WIDTH
pub const BACK_BUTTON_WIDTH: f32 = 240.0;
/// lazer: ScreenFooter `padding`
const PADDING: f32 = 60.0;

/// What a click on the footer asks for.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum FooterEvent {
    Back,
    Mods,
    /// Right mouse button on the mods button: `RequestDeselectAllMods`
    DeselectMods,
    Random,
    /// Right-click or shift-click on the random button: `PreviousRandom`
    PreviousRandom,
    Options,
}

/// lazer: `OverlayColourScheme.Aquamarine.GetHue()`
const AQUAMARINE_HUE: i32 = 160;

/// Which `ScreenFooterButton` of `SongSelect.CreateFooterButtons`.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum ButtonKind {
    Mods,
    Random,
    Options,
}

/// One `ScreenFooterButton`.
struct FooterButton {
    background_box: NodeId,
    glow_box: NodeId,
    text: NodeId,
    icon: NodeId,
    bar: NodeId,
    flash: NodeId,
    accent: Color4,
    hovered: Rc<Cell<bool>>,
    /// the `hovered` value `UpdateDisplay` last ran for
    shown: bool,
    /// `OverlayState.Value == Visibility.Visible`: the mods button follows the mod select overlay's state (`ScreenFooterButton.Overlay`), the options button its popover's
    overlay_visible: bool,
    /// the `overlay_visible` value `UpdateDisplay` last ran for
    shown_overlay: bool,
    pub root: NodeId,
    /// the mods button's unranked badge, mod display and multiplier
    mods: Option<ModsDisplayNodes>,
    kind: ButtonKind,
    /// `OsuClickableContainer.Content`: what the `Appear...` and `Disappear...` transforms move
    content: NodeId,
    /// `ScreenFooterButton.State == Visibility.Hidden`: its action is ignored
    state_hidden: Rc<Cell<bool>>,
    /// `FooterButtonRandom`'s `TextContainer`, `persistentText`, `randomSpriteText` and `rewindSpriteText`
    random: Option<RandomNodes>,
}

#[derive(Clone, Copy)]
struct RandomNodes {
    text_container: NodeId,
    persistent: NodeId,
    random_text: NodeId,
    rewind_text: NodeId,
}

pub struct Footer {
    pub root: NodeId,
    /// `Left footer buttons`
    flow: NodeId,
    provider: OverlayColourProvider,
    /// `provider` for the parts that read it when they are built (tooltips, the mods overflow text); kept equal to it
    shared_provider: SharedProvider,
    /// the `background` box of `ScreenFooter`
    background: NodeId,
    buttons: Vec<FooterButton>,
    back: BackButton,
    events: Rc<RefCell<Vec<FooterEvent>>>,
    /// the time `show` ran: the buttons' `OnLoadComplete` (their `AppearFromBottom`) comes with the next frame
    appear_after: Option<f64>,
    /// `ScreenFooter.ActiveOverlay != null`
    overlay_active: bool,
    /// `temporarilyHiddenLeftButtons`
    hidden_left: Vec<usize>,
    /// `autosizeRestoreDelegate`: when the buttons take their space in the flow again
    restore_at: Option<f64>,
}

fn footer_root(tree: &mut Tree, parent: NodeId, provider: OverlayColourProvider) -> (NodeId, NodeId) {
    let root = named(tree, parent, "ScreenFooter");
    tree.set_skip_masking(root, true);
    tree.set_relative_size_axes(root, Axes::X);
    tree.set_width(root, 1.0);
    tree.set_height(root, HEIGHT);
    tree.set_anchor(root, Anchor::BOTTOM_LEFT);
    tree.set_origin(root, Anchor::BOTTOM_LEFT);
    let background = fill_box(tree, root);
    tree.set_colour(background, ColourInfo::from_color4(provider.background5()));
    (root, background)
}

// lazer: SoloSongSelect.cs PlayerLoader and ScreenFooter.cs ScreenFooter.SetButtons / PopOut
/// Solo gameplay retains the screen footer with just the shared Back button.
pub struct SoloFooter {
    pub root: NodeId,
    back: BackButton,
    events: Rc<RefCell<Vec<FooterEvent>>>,
}

impl SoloFooter {
    pub fn build(tree: &mut Tree, input: &mut InputManager, parent: NodeId, chevron: Option<Texture>, resuming: bool) -> Self {
        let (root, _) = footer_root(tree, parent, OverlayColourProvider::BLUE);
        let events = Rc::default();
        let back = build_back_button(tree, input, root, chevron, Default::default(), Rc::clone(&events));
        if resuming {
            tree.set_y(root, BUTTON_HEIGHT);
            tree.apply_op(root, Op::MoveToY { y: 0.0, duration: TRANSITION_DURATION, easing: Easing::OutQuint });
        }
        Self { root, back, events }
    }

    pub fn update(&mut self, tree: &mut Tree) -> bool {
        self.back.update(tree);
        self.events.borrow_mut().drain(..).any(|e| matches!(e, FooterEvent::Back))
    }

    pub fn hide(&self, tree: &mut Tree) {
        tree.apply_op(self.root, Op::MoveToY { y: BUTTON_HEIGHT, duration: TRANSITION_DURATION, easing: Easing::OutQuint });
        let at_end = tree.delay(self.root, TRANSITION_DURATION);
        tree.seq_append_op(at_end, Op::FadeOut { duration: 0.0, easing: Easing::None });
    }
}

pub(crate) struct BackButton {
    background: NodeId,
    border: NodeId,
    button_content: NodeId,
    hovered: Rc<Cell<bool>>,
    shown: bool,
}

impl Footer {
    /// `new ScreenFooter` with the song select's buttons (`SongSelect.CreateFooterButtons`), under `parent` (the game's content). The footer
    /// is hidden (an `OverlayContainer` starts hidden): `show` runs its `PopIn`. `assets` is where the mod icons come from.
    pub fn build(tree: &mut Tree, input: &mut InputManager, parent: NodeId, env: &Env, assets: &Path) -> Footer {
        let p = env.provider;
        let events: Rc<RefCell<Vec<FooterEvent>>> = Rc::default();
        let (root, background) = footer_root(tree, parent, p);

        // the grid: `Padding = new MarginPadding { Left = SCREEN_EDGE_MARGIN + ScreenBackButton.BUTTON_WIDTH + padding, Right = SCREEN_EDGE_MARGIN }`
        let grid = tree.add(root, Kind::Grid);
        tree.set_relative_size_axes(grid, Axes::BOTH);
        tree.set_width(grid, 1.0);
        tree.set_height(grid, 1.0);
        tree.set_padding(grid, MarginPadding { top: 0.0, right: SCREEN_EDGE_MARGIN, bottom: 0.0, left: SCREEN_EDGE_MARGIN + BACK_BUTTON_WIDTH + PADDING });
        tree.set_grid_dimensions(grid, &[], &[Dimension::AUTO_SIZE, Dimension::DISTRIBUTED]);
        let flow = tree.add_grid_cell(grid, 0, 0, Kind::FillFlow);
        tree.set_name(flow, "Left footer buttons");
        tree.set_anchor(flow, Anchor::BOTTOM_LEFT);
        tree.set_origin(flow, Anchor::BOTTOM_LEFT);
        tree.set_y(flow, BUTTON_CORNER_RADIUS);
        tree.set_direction(flow, FillDirection::Horizontal);
        tree.set_spacing(flow, v2(7.0, 0.0));
        tree.set_auto_size_axes(flow, Axes::BOTH);
        let slot = tree.add_grid_cell(grid, 0, 1, Kind::Container);
        tree.set_name(slot, "Overlay-provided content");
        tree.set_relative_size_axes(slot, Axes::BOTH);
        tree.set_width(slot, 1.0);
        tree.set_height(slot, 1.0);
        tree.set_y(slot, -SCREEN_EDGE_MARGIN);
        let right = tree.add(root, Kind::FillFlow);
        tree.set_name(right, "Right footer buttons");
        tree.set_anchor(right, Anchor::BOTTOM_RIGHT);
        tree.set_origin(right, Anchor::BOTTOM_RIGHT);
        tree.set_y(right, -SCREEN_EDGE_MARGIN);
        tree.set_direction(right, FillDirection::Horizontal);
        tree.set_spacing(right, v2(7.0, 0.0));
        tree.set_auto_size_axes(right, Axes::BOTH);
        tree.set_padding(right, MarginPadding { right: SCREEN_EDGE_MARGIN, ..MarginPadding::default() });
        let back = back_button(tree, input, root, env, events.clone());
        let hidden_left = tree.add(root, Kind::FillFlow);
        tree.set_name(hidden_left, "Hidden left footer buttons");
        tree.set_margin(hidden_left, MarginPadding { left: SCREEN_EDGE_MARGIN + BACK_BUTTON_WIDTH + PADDING, ..MarginPadding::default() });
        tree.set_y(hidden_left, BUTTON_CORNER_RADIUS);
        tree.set_anchor(hidden_left, Anchor::BOTTOM_LEFT);
        tree.set_origin(hidden_left, Anchor::BOTTOM_LEFT);
        tree.set_direction(hidden_left, FillDirection::Horizontal);
        tree.set_spacing(hidden_left, v2(7.0, 0.0));
        tree.set_auto_size_axes(hidden_left, Axes::BOTH);
        let hidden_right = tree.add(root, Kind::FillFlow);
        tree.set_name(hidden_right, "Hidden right footer buttons");
        tree.set_margin(hidden_right, MarginPadding { bottom: SCREEN_EDGE_MARGIN, right: SCREEN_EDGE_MARGIN, ..MarginPadding::default() });
        tree.set_anchor(hidden_right, Anchor::BOTTOM_RIGHT);
        tree.set_origin(hidden_right, Anchor::BOTTOM_RIGHT);
        tree.set_direction(hidden_right, FillDirection::Horizontal);
        tree.set_spacing(hidden_right, v2(7.0, 0.0));
        tree.set_auto_size_axes(hidden_right, Axes::BOTH);
        let logo = named(tree, root, "LogoTrackingContainer");
        tree.set_relative_size_axes(logo, Axes::BOTH);
        tree.set_width(logo, 1.0);
        tree.set_height(logo, 1.0);
        let facade = named(tree, logo, "InternalFacade");
        tree.set_anchor(facade, Anchor::BOTTOM_RIGHT);
        tree.set_origin(facade, Anchor::CENTRE);
        tree.set_position(facade, v2(-76.0, -36.0));
        // the song select tracks the osu! logo at scale 0.4 (`SongSelect.logo_scale`): `facade.SetSize(Logo.SizeForFlow * Logo.Scale.X)`
        // lazer: osu.Game/Screens/Select/SongSelect.cs LogoArriving, osu.Game/Graphics/Containers/LogoTrackingContainer.cs UpdateAfterChildren
        tree.set_size(facade, v2(512.0 * 0.4, 512.0 * 0.4));

        let shared_provider: SharedProvider = Rc::new(Cell::new(p));
        let mut icons = ModIconEnv::load(assets);
        icons.provider = Some(shared_provider.clone());
        let mut buttons = Vec::new();
        // lazer: FooterButtonMods (ExchangeAlt, Lime1), FooterButtonRandom (Random, Blue1), FooterButtonOptions (Cog, Purple1)
        let spec: [(ButtonKind, &'static str, &str, Option<Texture>, Color4); 3] = [
            (ButtonKind::Mods, "FooterButtonMods", "Mods", env.glyphs.exchange_alt.clone(), hex_colour("b2ff66")),
            (ButtonKind::Random, "FooterButtonRandom", "Random", env.glyphs.random.clone(), hex_colour("66ccff")),
            (ButtonKind::Options, "FooterButtonOptions", "Options", env.glyphs.cog.clone(), hex_colour("8c66ff")),
        ];
        for (kind, type_name, label, icon, accent) in spec {
            let b = footer_button(tree, input, flow, env, kind, type_name, label, icon, accent, &icons);
            let events = events.clone();
            let (hovered, flash, tx, hidden) = (b.hovered.clone(), b.flash, b.root, b.state_hidden.clone());
            // OsuClickableContainer.OnClick (left), ScreenFooterButton.OnHover (UpdateDisplay), the random button's right-button `OnMouseUp` (rewind)
            input.set_handler(
                tx,
                Box::new(move |tree, _ctx, ev| match &ev.kind {
                    EventKind::Hover => {
                        hovered.set(true);
                        true
                    }
                    EventKind::HoverLost => {
                        hovered.set(false);
                        false
                    }
                    EventKind::Click { button: MouseButton::Left, .. } => {
                        // ScreenFooterButton.OnClick: Flash()
                        button_flash(tree, flash);
                        // ScreenFooterButton.Action: `if (State.Value != Visibility.Hidden) value.Invoke()`
                        if hidden.get() {
                            return true;
                        }
                        events.borrow_mut().push(match kind {
                            ButtonKind::Mods => FooterEvent::Mods,
                            ButtonKind::Random => FooterEvent::Random,
                            ButtonKind::Options => FooterEvent::Options,
                        });
                        true
                    }
                    // FooterButtonMods.OnMouseDown: `RequestDeselectAllMods`
                    EventKind::MouseDown { button: MouseButton::Right, .. } if kind == ButtonKind::Mods => {
                        events.borrow_mut().push(FooterEvent::DeselectMods);
                        true
                    }
                    EventKind::MouseUp { button: MouseButton::Right, .. } if kind == ButtonKind::Random => {
                        events.borrow_mut().push(FooterEvent::PreviousRandom);
                        true
                    }
                    EventKind::MouseDown { .. } => true,
                    _ => false,
                }),
            );
            buttons.push(b);
        }
        // the footer starts hidden (`OverlayContainer`: `PopOut` finished): moved down by a button's height, invisible, its buttons faded out
        tree.set_y(root, BUTTON_HEIGHT);
        tree.set_alpha(root, 0.0);
        tree.set_alpha(flow, 0.0);
        Footer { root, flow, provider: p, shared_provider, background, buttons, back, events, appear_after: None, overlay_active: false, hidden_left: Vec::new(), restore_at: None }
    }

    /// `ScreenFooter.PopIn`
    pub fn show(&mut self, tree: &mut Tree) {
        tree.clear_transforms(self.root, Some(osu_ui::Member::Alpha));
        tree.apply_op(self.flow, Op::FadeIn { duration: TRANSITION_DURATION / 4.0, easing: Easing::OutQuint });
        tree.apply_op(self.root, Op::MoveToY { y: 0.0, duration: TRANSITION_DURATION, easing: Easing::OutQuint });
        tree.apply_op(self.root, Op::FadeIn { duration: 0.0, easing: Easing::None });
        // ScreenFooter.SetButtons (direction vertical): `makeButtonAppearFromBottom(button, index)` once the button has loaded
        self.appear_after = Some(tree.time_of(self.root));
    }

    /// lazer: ScreenFooter.PopOut
    pub fn hide(&mut self, tree: &mut Tree) {
        self.appear_after = None;
        tree.apply_op(self.flow, Op::FadeOut { duration: TRANSITION_DURATION, easing: Easing::OutQuint });
        tree.apply_op(self.root, Op::MoveToY { y: BUTTON_HEIGHT, duration: TRANSITION_DURATION, easing: Easing::OutQuint });
        let at_end = tree.delay(self.root, TRANSITION_DURATION);
        tree.seq_append_op(at_end, Op::FadeOut { duration: 0.0, easing: Easing::None });
    }

    /// The selected mods (and the numbers of the selected difficulty) the Mods button shows (`FooterButtonMods.Mods`, `beatmap`).
    pub fn set_mods(&mut self, mods: &[Mod], map: MapInfo) {
        for b in &mut self.buttons {
            if let Some(m) = b.mods.as_mut() {
                m.set_state(mods, map, false);
            }
        }
    }

    /// The mods shown at load time: the first state is applied at once (`LoadComplete`: `FinishTransforms(true)`).
    pub fn set_initial_mods(&mut self, mods: &[Mod], map: MapInfo) {
        for b in &mut self.buttons {
            if let Some(m) = b.mods.as_mut() {
                m.set_state(mods, map, true);
            }
        }
    }

    /// `ScreenFooter.RegisterActiveOverlayContainer`, the part about the buttons: the left buttons after the one that owns the overlay (the
    /// Mods button) are hidden, leave the flow's layout and slide down, all at once (`makeButtonDisappearToBottom(button, 0, 0, false)`).
    /// Returns the delay of the overlay's footer content (`this.Delay(60).Schedule(content.Show)` when any button was hidden).
    pub fn register_active_overlay(&mut self, tree: &mut Tree) -> f64 {
        if self.overlay_active {
            return 0.0;
        }
        // an autosize restore of the previous overlay is run at once, not cancelled
        if self.restore_at.take().is_some() {
            self.restore_autosize(tree);
        }
        self.overlay_active = true;
        // lazer: the Mods button's `OverlayState` is bound to the overlay's `State`, which is Visible from `Show`
        self.set_mods_overlay_visible(true);
        // lazer: ScreenFooter.RegisterActiveOverlayContainer: `updateColourScheme(overlay.ColourProvider.Hue)`
        self.update_colour_scheme(tree, crate::mod_select::overlay::GREEN.hue);
        let target = self.buttons.iter().position(|b| b.kind == ButtonKind::Mods).expect("the mods button");
        self.hidden_left = (target + 1..self.buttons.len()).collect();
        for &i in self.hidden_left.iter().rev() {
            let b = &self.buttons[i];
            b.state_hidden.set(true);
            // `BypassAutoSizeAxes = Axes.X`: the button takes no room in the flow while the overlay's content is there
            tree.set_bypass_auto_size_axes(b.root, Axes::X);
            disappear_to_bottom(tree, b.content, 0.0);
        }
        if self.hidden_left.is_empty() {
            0.0
        } else {
            OVERLAY_CONTENT_DELAY
        }
    }

    /// `ScreenFooter.clearActiveOverlayContainer`, the part about the buttons: they come back from the bottom, and their room in the flow
    /// returns when the overlay's content is gone (`content_end`: its `LatestTransformEndTime`, a time of the tree's clock).
    pub fn clear_active_overlay(&mut self, tree: &mut Tree, content_end: f64) {
        if !self.overlay_active {
            return;
        }
        for i in std::mem::take(&mut self.hidden_left) {
            let b = &self.buttons[i];
            b.state_hidden.set(false);
            appear_from_bottom(tree, b.content, 0.0);
        }
        self.restore_at = Some(content_end);
        self.overlay_active = false;
        self.set_mods_overlay_visible(false);
        // lazer: ScreenFooter.clearActiveOverlayContainer: `updateColourScheme(OverlayColourScheme.Aquamarine.GetHue())` (not back to Blue)
        self.update_colour_scheme(tree, AQUAMARINE_HUE);
    }

    /// lazer: ScreenFooter.updateColourScheme
    fn update_colour_scheme(&mut self, tree: &mut Tree, hue: i32) {
        self.provider.hue = hue;
        self.shared_provider.set(self.provider);
        tree.apply_op(self.background, Op::FadeColour { colour: ColourInfo::from_color4(self.provider.background5()), duration: 150.0, easing: Easing::OutQuint });
        let p = self.provider;
        for b in &mut self.buttons {
            b.shown = b.hovered.get();
            b.shown_overlay = b.overlay_visible;
            update_display(tree, b, &p, b.shown, b.shown_overlay);
        }
    }

    /// lazer: `FooterButtonOptions.Popover.UpdateState`: `footerButton.OverlayState.Value = state.NewValue`. The Options button is tinted
    /// (`ScreenFooterButton.UpdateDisplay` with `OverlayState == Visible`) while its popover is open; the next `update` runs `UpdateDisplay`.
    pub fn set_options_popover_visible(&mut self, visible: bool) {
        for b in self.buttons.iter_mut().filter(|b| b.kind == ButtonKind::Options) {
            b.overlay_visible = visible;
        }
    }

    /// The Options button (`FooterButtonOptions`): the target its popover is shown for.
    pub fn options_button(&self) -> NodeId {
        self.buttons.iter().find(|b| b.kind == ButtonKind::Options).expect("the options button").root
    }

    /// The footer's `OverlayColourProvider` as it is now.
    pub fn provider(&self) -> OverlayColourProvider {
        self.provider
    }

    /// `OverlayState.Value == Visibility.Visible` of the Options button.
    pub fn options_popover_visible(&self) -> bool {
        self.buttons.iter().any(|b| b.kind == ButtonKind::Options && b.overlay_visible)
    }

    fn set_mods_overlay_visible(&mut self, visible: bool) {
        for b in self.buttons.iter_mut().filter(|b| b.kind == ButtonKind::Mods) {
            b.overlay_visible = visible;
        }
    }

    /// `foreach (var button in leftButtonsFlow) button.BypassAutoSizeAxes = Axes.None`
    fn restore_autosize(&mut self, tree: &mut Tree) {
        for b in &self.buttons {
            tree.set_bypass_auto_size_axes(b.root, Axes::NONE);
        }
    }

    /// The clicks since the last call.
    pub fn take_events(&mut self) -> Vec<FooterEvent> {
        std::mem::take(&mut *self.events.borrow_mut())
    }

    /// The hover colours (`UpdateDisplay`, `ShearedButton.updateState`): run when a button's hover state changed. Also the mods button's
    /// `Update`.
    pub fn update(&mut self, tree: &mut Tree) {
        let now = tree.time_of(self.root);
        if self.restore_at.is_some_and(|t| now >= t) {
            self.restore_at = None;
            self.restore_autosize(tree);
        }
        let p = self.provider;
        for b in &mut self.buttons {
            let hovered = b.hovered.get();
            if hovered != b.shown || b.overlay_visible != b.shown_overlay {
                b.shown = hovered;
                b.shown_overlay = b.overlay_visible;
                update_display(tree, b, &p, hovered, b.overlay_visible);
            }
            if let Some(m) = b.mods.as_mut() {
                m.update(tree);
            }
        }
        // `OnLoadComplete` of each button: after `ScreenFooterButton.LoadComplete` (which finishes the transforms, so these must come later)
        if self.appear_after.is_some_and(|t| now > t) && self.buttons.iter().all(|b| b.mods.as_ref().is_none_or(ModsDisplayNodes::loaded)) {
            self.appear_after = None;
            for (i, b) in self.buttons.iter().enumerate() {
                appear_from_bottom(tree, b.content, i as f64 * DELAY_PER_BUTTON);
            }
        }
        self.back.update(tree);
    }
}

impl BackButton {
    fn update(&mut self, tree: &mut Tree) {
        let hovered = self.hovered.get();
        if hovered != self.shown {
            self.shown = hovered;
            let (dark, light) = (hex_colour("DE31AE"), hex_colour("FF86DD"));
            let (dark, light) = if hovered { (lighten(dark, 0.2), lighten(light, 0.2)) } else { (dark, light) };
            let fade = |tree: &mut Tree, n: NodeId, c: ColourInfo| {
                tree.apply_op(n, Op::FadeColour { colour: c, duration: 150.0, easing: Easing::OutQuint });
            };
            fade(tree, self.background, ColourInfo::from_color4(dark));
            fade(tree, self.border, gradient_v(dark, light));
        }
        let _ = self.button_content;
    }
}

impl Footer {

    /// The footer's own node, for the host's layout.
    pub fn height() -> f32 {
        HEIGHT
    }

    /// lazer: FooterButtonRandom.updateText (run by `OnKeyDown` / `OnKeyUp` with `e.ShiftPressed`): the "Rewind" text replaces "Random"
    /// while Shift is held.
    pub fn flash_random_text(&self, tree: &mut Tree, rewind: bool) {
        if let Some(r) = self.buttons.iter().find_map(|b| b.random) {
            tree.set_alpha(r.random_text, if rewind { 0.0 } else { 1.0 });
            tree.set_alpha(r.rewind_text, if rewind { 1.0 } else { 0.0 });
        }
    }

    /// lazer: `ScreenFooterButton.OnClick` -> `Flash()` for a click that is not a left press on the button: the random button's right-button
    /// `OnMouseUp` and its `OnPressed` (F2, Shift+F2) both end in `TriggerClick`.
    pub fn flash_random(&self, tree: &mut Tree) {
        if let Some(b) = self.buttons.iter().find(|b| b.random.is_some()) {
            button_flash(tree, b.flash);
        }
    }

    /// The alpha of the random button's flash layer (tests).
    #[cfg(test)]
    pub(super) fn random_flash_alpha(&self, tree: &Tree) -> f32 {
        self.buttons.iter().find(|b| b.random.is_some()).map_or(0.0, |b| tree.node(b.flash).alpha)
    }

    /// lazer: FooterButtonRandom `Action` when `rewindSearch` is set: a copy of the "Rewind" text falls and fades out over 500 ms while the
    /// persistent text fades in from zero.
    pub fn rewind_action(&self, tree: &mut Tree) {
        const FADE_TIME: f64 = 500.0;
        let Some(r) = self.buttons.iter().find_map(|b| b.random) else { return };
        let falling = text(tree, r.text_container, "Rewind", font(Typeface::TorusAlternate, 16.0, FontWeight::Regular));
        tree.set_alpha(falling, 0.0);
        tree.set_always_present(falling, true);
        tree.set_anchor(falling, Anchor::BOTTOM_CENTRE);
        tree.set_origin(falling, Anchor::BOTTOM_CENTRE);
        tree.apply_op(falling, Op::FadeOutFromOne { duration: FADE_TIME, easing: Easing::In });
        let s = tree.apply_op(falling, Op::MoveTo { position: v2(0.0, 0.0), duration: 0.0, easing: Easing::None });
        tree.seq_append_op(s, Op::MoveTo { position: v2(0.0, 10.0), duration: FADE_TIME, easing: Easing::In });
        tree.expire(falling, false);
        tree.apply_op(r.persistent, Op::FadeInFromZero { duration: FADE_TIME, easing: Easing::In });
    }
}

/// lazer: ScreenFooterButton.AppearFromBottom
fn appear_from_bottom(tree: &mut Tree, content: NodeId, delay: f64) {
    tree.finish_transforms(content, None);
    let s = tree.apply_op(content, Op::MoveToY { y: 100.0, duration: 0.0, easing: Easing::None });
    let s = tree.seq_append_op(s, Op::FadeOut { duration: 0.0, easing: Easing::None });
    let s = tree.seq_delay(s, delay);
    let s = tree.seq_append_op(s, Op::MoveToY { y: 0.0, duration: 240.0, easing: Easing::OutCubic });
    tree.seq_append_op(s, Op::FadeIn { duration: 240.0, easing: Easing::OutCubic });
}

/// lazer: ScreenFooterButton.DisappearToBottom (without `expire`: the buttons of an overlay come back)
fn disappear_to_bottom(tree: &mut Tree, content: NodeId, delay: f64) {
    tree.finish_transforms(content, None);
    let s = tree.delay(content, delay);
    let s = tree.seq_append_op(s, Op::FadeOut { duration: 240.0, easing: Easing::InOutCubic });
    tree.seq_append_op(s, Op::MoveToY { y: 100.0, duration: 240.0, easing: Easing::InOutCubic });
}

/// framework: Color4Extensions.Lighten
fn lighten(c: Color4, amount: f32) -> Color4 {
    crate::colour::multiply(c, 1.0 + amount)
}

// lazer: ScreenFooterButton.UpdateDisplay
fn update_display(tree: &mut Tree, b: &FooterButton, p: &OverlayColourProvider, hovered: bool, overlay_visible: bool) {
    let mut background = if overlay_visible { b.accent } else { p.background3() };
    let text = if overlay_visible { p.background6() } else { p.content1() };
    let accent = if overlay_visible { p.background6() } else { b.accent };
    if hovered {
        background = lighten(background, 0.2);
    }
    let fade = |tree: &mut Tree, n: NodeId, c: ColourInfo| {
        tree.apply_op(n, Op::FadeColour { colour: c, duration: 150.0, easing: Easing::OutQuint });
    };
    fade(tree, b.background_box, ColourInfo::from_color4(background));
    fade(tree, b.text, ColourInfo::from_color4(text));
    fade(tree, b.icon, ColourInfo::from_color4(accent));
    fade(tree, b.bar, ColourInfo::from_color4(accent));
    fade(tree, b.glow_box, gradient_v(with_alpha(b.accent, 0.0), with_alpha(b.accent, 0.2)));
}

/// `new ScreenFooterButton` of a song select button (`FooterButtonMods`, `FooterButtonRandom`, `FooterButtonOptions`): the constructor's
/// tree and the subclass' `load`, `LoadComplete`'s first `UpdateDisplay` already applied (no transitions yet).
#[allow(clippy::too_many_arguments)]
fn footer_button(tree: &mut Tree, input: &mut InputManager, parent: NodeId, env: &Env, kind: ButtonKind, type_name: &'static str, label: &str, icon_glyph: Option<Texture>, accent: Color4, icons: &ModIconEnv) -> FooterButton {
    let p = env.provider;
    let root = named(tree, parent, type_name);
    tree.set_size(root, v2(BUTTON_WIDTH, BUTTON_HEIGHT));
    let enabled = Rc::new(Cell::new(true));
    add_hover_sounds(tree, input, root, HoverSampleSet::Default, true, env.hover_playback.clone(), enabled);
    // OsuClickableContainer's `Content`
    let content = tree.add(root, Kind::Container);
    tree.set_relative_size_axes(content, Axes::BOTH);
    tree.set_width(content, 1.0);
    tree.set_height(content, 1.0);
    let sheared = tree.add(content, Kind::Container);
    tree.set_relative_size_axes(sheared, Axes::BOTH);
    tree.set_shear(sheared, SHEAR);
    tree.set_masking(sheared, true);
    tree.set_corner_radius(sheared, BUTTON_CORNER_RADIUS);
    tree.set_edge_effect(sheared, EdgeEffect { kind: EdgeEffectType::Shadow, radius: 4.0, roundness: 0.0, offset: v2(0.0, 2.0), colour: black_a(0.25), hollow: false });
    let background_box = fill_box(tree, sheared);
    tree.set_colour(background_box, ColourInfo::from_color4(p.background3()));
    let glow_box = fill_box(tree, sheared);
    tree.set_colour(glow_box, gradient_v(with_alpha(accent, 0.0), with_alpha(accent, 0.2)));
    // elements that are not sheared
    let unsheared = tree.add(sheared, Kind::Container);
    tree.set_relative_size_axes(unsheared, Axes::BOTH);
    tree.set_anchor(unsheared, Anchor::CENTRE_LEFT);
    tree.set_origin(unsheared, Anchor::CENTRE_LEFT);
    tree.set_shear(unsheared, v2(-SHEAR.x, 0.0));
    let text_container = tree.add(unsheared, Kind::Container);
    tree.set_anchor(text_container, Anchor::TOP_CENTRE);
    tree.set_origin(text_container, Anchor::TOP_CENTRE);
    tree.set_y(text_container, 35.0);
    tree.set_auto_size_axes(text_container, Axes::BOTH);
    // `Text` is set by FooterButtonMods and FooterButtonOptions; FooterButtonRandom adds its own text in `load`
    let mut random = None;
    let text_node = text(tree, text_container, if kind == ButtonKind::Random { "" } else { label }, font(Typeface::TorusAlternate, 16.0, FontWeight::Regular));
    tree.set_always_present(text_node, true);
    tree.set_colour(text_node, ColourInfo::from_color4(p.content1()));
    if kind == ButtonKind::Random {
        // persistentText: the "Random" and the (hidden) "Rewind" text
        let persistent = tree.add(text_container, Kind::Container);
        tree.set_anchor(persistent, Anchor::CENTRE);
        tree.set_origin(persistent, Anchor::CENTRE);
        tree.set_always_present(persistent, true);
        tree.set_auto_size_axes(persistent, Axes::BOTH);
        let make = |tree: &mut Tree, s: &str, alpha: f32| {
            let t = text(tree, persistent, s, font(Typeface::TorusAlternate, 16.0, FontWeight::Regular));
            tree.set_always_present(t, true);
            tree.set_anchor(t, Anchor::TOP_CENTRE);
            tree.set_origin(t, Anchor::TOP_CENTRE);
            tree.set_alpha(t, alpha);
            t
        };
        let (random_text, rewind_text) = (make(tree, "Random", 1.0), make(tree, "Rewind", 0.0));
        random = Some(RandomNodes { text_container, persistent, random_text, rewind_text });
    }
    let icon = sprite_icon(tree, unsheared, icon_glyph, 16.0);
    tree.set_y(icon, 10.0);
    tree.set_anchor(icon, Anchor::TOP_CENTRE);
    tree.set_origin(icon, Anchor::TOP_CENTRE);
    tree.set_colour(icon, ColourInfo::from_color4(accent));
    let bar_container = tree.add(sheared, Kind::Container);
    tree.set_shear(bar_container, v2(-SHEAR.x, 0.0));
    tree.set_anchor(bar_container, Anchor::BOTTOM_CENTRE);
    tree.set_origin(bar_container, Anchor::CENTRE);
    tree.set_y(bar_container, -BUTTON_CORNER_RADIUS);
    tree.set_size(bar_container, v2(100.0, 5.0));
    tree.set_masking(bar_container, true);
    tree.set_corner_radius(bar_container, 3.0);
    let bar = fill_box(tree, bar_container);
    tree.set_colour(bar, ColourInfo::from_color4(accent));
    let flash = fill_box(tree, sheared);
    tree.set_colour(flash, ColourInfo::from_color4(white_a(0.9)));
    tree.set_blending(flash, BlendingParameters::ADDITIVE);
    tree.set_alpha(flash, 0.0);

    // FooterButtonMods.load: the unranked badge and the bar with the mods, behind the button's content
    let mods = (kind == ButtonKind::Mods).then(|| ModsDisplayNodes::build(tree, input, root, content, icons.provider.clone().expect("the footer shares its colour provider"), icons.clone()));

    // hover tracking and the click flash (`Flash`: FadeOutFromOne 800 OutQuint); the hit area is the sheared content
    let hovered = Rc::new(Cell::new(false));
    tree.set_input(root, InputProps { handle_positional_input: true, ..InputProps::DEFAULT });
    FooterButton { background_box, glow_box, text: text_node, icon, bar, flash, accent, hovered, shown: false, overlay_visible: false, shown_overlay: false, root, mods, kind, content, state_hidden: Rc::new(Cell::new(false)), random }
}

/// `ScreenBackButton` (a `ShearedButton`, 240 x 50, pink).
pub(crate) fn back_button(tree: &mut Tree, input: &mut InputManager, parent: NodeId, env: &Env, events: Rc<RefCell<Vec<FooterEvent>>>) -> BackButton {
    build_back_button(tree, input, parent, env.glyphs.chevron_left.clone(), env.hover_playback.clone(), events)
}

fn build_back_button(tree: &mut Tree, input: &mut InputManager, parent: NodeId, chevron: Option<Texture>, hover: crate::hover::LastHoverPlayback, events: Rc<RefCell<Vec<FooterEvent>>>) -> BackButton {
    let root = named(tree, parent, "ScreenBackButton");
    tree.set_size(root, v2(BACK_BUTTON_WIDTH, HEIGHT));
    tree.set_anchor(root, Anchor::BOTTOM_LEFT);
    tree.set_origin(root, Anchor::BOTTOM_LEFT);
    tree.set_margin(root, MarginPadding { left: SCREEN_EDGE_MARGIN, bottom: SCREEN_EDGE_MARGIN, ..MarginPadding::default() });
    tree.set_shear(root, SHEAR);
    let enabled = Rc::new(Cell::new(true));
    add_hover_sounds(tree, input, root, HoverSampleSet::Default, true, hover, enabled);
    // `Content` (anchor and origin centre, corner radius 7, masking) holds the layers
    let content = tree.add(root, Kind::Container);
    tree.set_relative_size_axes(content, Axes::BOTH);
    tree.set_anchor(content, Anchor::CENTRE);
    tree.set_origin(content, Anchor::CENTRE);
    tree.set_corner_radius(content, 7.0);
    tree.set_masking(content, true);
    let (dark, light) = (hex_colour("DE31AE"), hex_colour("FF86DD"));
    let layer = tree.add(content, Kind::Container);
    tree.set_relative_size_axes(layer, Axes::BOTH);
    tree.set_corner_radius(layer, 7.0);
    tree.set_masking(layer, true);
    tree.set_border_thickness(layer, 2.0);
    tree.set_border_colour(layer, gradient_v(dark, light));
    let background = fill_box(tree, layer);
    tree.set_colour(background, ColourInfo::from_color4(dark));
    let button_content = tree.add(content, Kind::Container);
    tree.set_anchor(button_content, Anchor::CENTRE);
    tree.set_origin(button_content, Anchor::CENTRE);
    tree.set_auto_size_axes(button_content, Axes::BOTH);
    tree.set_shear(button_content, v2(-SHEAR.x, 0.0));
    // ScreenBackButton.load: a flow with the chevron (17) and "Back" (TorusAlternate 17), spacing 20, X = -10
    let flow = tree.add(button_content, Kind::FillFlow);
    tree.set_direction(flow, FillDirection::Horizontal);
    tree.set_spacing(flow, v2(20.0, 0.0));
    tree.set_relative_size_axes(flow, Axes::BOTH);
    tree.set_width(flow, 1.0);
    tree.set_height(flow, 1.0);
    tree.set_x(flow, -10.0);
    let chevron = sprite_icon(tree, flow, chevron, 17.0);
    tree.set_anchor(chevron, Anchor::CENTRE);
    tree.set_origin(chevron, Anchor::CENTRE);
    let label = text(tree, flow, "Back", font(Typeface::TorusAlternate, 17.0, FontWeight::Regular));
    tree.set_use_full_glyph_height(label, false);
    tree.set_anchor(label, Anchor::CENTRE);
    tree.set_origin(label, Anchor::CENTRE);
    let flash = fill_box(tree, content);
    tree.set_colour(flash, ColourInfo::from_color4(white_a(0.9)));
    tree.set_blending(flash, BlendingParameters::ADDITIVE);
    tree.set_alpha(flash, 0.0);
    // ScreenBackButton.ReceivePositionalInputAt: the corner of the screen also clicks it
    tree.set_input(root, InputProps { handle_positional_input: true, ..InputProps::DEFAULT });
    tree.set_hit_test(root, HitTest::Inflated { target: None, margin: MarginPadding { left: SCREEN_EDGE_MARGIN * 2.0, bottom: SCREEN_EDGE_MARGIN * 2.0, ..MarginPadding::default() } });
    let hovered = Rc::new(Cell::new(false));
    let h = hovered.clone();
    input.set_handler(
        root,
        Box::new(move |tree, _ctx, ev| match &ev.kind {
            EventKind::Hover => {
                h.set(true);
                true
            }
            EventKind::HoverLost => {
                h.set(false);
                false
            }
            // ShearedButton.OnMouseDown / OnMouseUp: the content shrinks while held
            EventKind::MouseDown { .. } => {
                tree.apply_op(content, Op::ScaleTo { scale: v2(0.9, 0.9), duration: 2000.0, easing: Easing::OutQuint });
                true
            }
            EventKind::MouseUp { .. } => {
                tree.apply_op(content, Op::ScaleTo { scale: v2(1.0, 1.0), duration: 1000.0, easing: Easing::OutElastic });
                false
            }
            EventKind::Click { .. } => {
                tree.apply_op(flash, Op::FadeOutFromOne { duration: 800.0, easing: Easing::OutQuint });
                events.borrow_mut().push(FooterEvent::Back);
                true
            }
            _ => false,
        }),
    );
    BackButton { background, border: layer, button_content, hovered, shown: false }
}

/// The footer buttons hover and flash handlers (installed after the click handler of `Footer::build` took the node: one handler per node, so
/// the click handler there also does the hover work through this).
pub fn button_flash(tree: &mut Tree, flash: NodeId) {
    tree.apply_op(flash, Op::FadeOutFromOne { duration: 800.0, easing: Easing::OutQuint });
}

#[cfg(test)]
mod tests {
    use super::*;

    /// `Easing.OutCubic` and `Easing.InOutCubic` of the framework, at `p` in 0..1.
    fn out_cubic(p: f64) -> f64 {
        let q = p - 1.0;
        q * q * q + 1.0
    }
    fn in_out_cubic(p: f64) -> f64 {
        if p < 0.5 {
            4.0 * p * p * p
        } else {
            let q = p - 1.0;
            1.0 + 4.0 * q * q * q
        }
    }

    fn setup() -> (Tree, NodeId) {
        let mut t = Tree::new();
        let root = t.root();
        let n = t.add(root, Kind::Container);
        t.set_clock_time(ClockId(0), 1000.0);
        t.update();
        (t, n)
    }

    fn at(t: &mut Tree, time: f64) {
        t.set_clock_time(ClockId(0), time);
        t.update();
    }

    /// PROVEN for the song select's entry (oracle `nm-appear` golden): `AppearFromBottom(delay)`: the content jumps to y 100 and alpha 0 at
    /// once, waits `delay`, then moves to 0 and fades in over 240 ms with OutCubic. With no delay too: the instant start values come first.
    #[test]
    fn appear_from_bottom_waits_then_slides_up_with_out_cubic() {
        for delay in [0.0, 30.0, 60.0] {
            let (mut t, n) = setup();
            appear_from_bottom(&mut t, n, delay);
            at(&mut t, 1000.0);
            assert_eq!((t.node(n).position.y, t.node(n).alpha), (100.0, 0.0), "delay {delay}: at the start");
            for dt in [delay, delay + 12.0, delay + 100.0, delay + 240.0] {
                at(&mut t, 1000.0 + dt);
                let p = ((dt - delay) / 240.0).clamp(0.0, 1.0);
                let e = out_cubic(p);
                assert!((t.node(n).position.y as f64 - 100.0 * (1.0 - e)).abs() < 1e-3, "delay {delay} y at +{dt}: {}", t.node(n).position.y);
                assert!((t.node(n).alpha as f64 - e).abs() < 1e-3, "delay {delay} alpha at +{dt}: {}", t.node(n).alpha);
            }
        }
    }

    /// STRONG (ScreenFooterButton.DisappearToBottom): after `delay` the content fades out and moves down 100 together over 240 ms,
    /// InOutCubic; before that nothing moves.
    #[test]
    fn disappear_to_bottom_fades_and_moves_down_with_in_out_cubic() {
        let (mut t, n) = setup();
        disappear_to_bottom(&mut t, n, 60.0);
        at(&mut t, 1050.0);
        assert_eq!((t.node(n).position.y, t.node(n).alpha), (0.0, 1.0));
        for dt in [60.0, 100.0, 180.0, 300.0, 500.0] {
            at(&mut t, 1000.0 + dt);
            let e = in_out_cubic(((dt - 60.0) / 240.0).clamp(0.0, 1.0));
            assert!((t.node(n).position.y as f64 - 100.0 * e).abs() < 1e-3, "y at +{dt}: {}", t.node(n).position.y);
            assert!((t.node(n).alpha as f64 - (1.0 - e)).abs() < 1e-3, "alpha at +{dt}: {}", t.node(n).alpha);
        }
    }
}
