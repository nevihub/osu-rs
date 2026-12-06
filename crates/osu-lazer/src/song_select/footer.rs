//! The song select's footer: `ScreenFooter` with its back button and the mods, random and options buttons.
//!
//! Not in the oracle's `song-select` dump (the footer belongs to `OsuGame`'s screen stack, not to the screen), so this is ported from
//! source only: LEAD for the pixels, STRONG for the numbers (read in the files below).
//!
//! lazer: osu.Game/Screens/Footer/ScreenFooter.cs ScreenFooter.load (layout, `HEIGHT`, spacing, padding)
//! lazer: osu.Game/Screens/Footer/ScreenFooterButton.cs ScreenFooterButton (ctor, `UpdateDisplay`, `Flash`)
//! lazer: osu.Game/Screens/Footer/ScreenBackButton.cs ScreenBackButton.load
//! lazer: osu.Game/Graphics/UserInterface/ShearedButton.cs ShearedButton (ctor, `updateState`, `OnMouseDown`/`OnMouseUp`)
//! lazer: osu.Game/Screens/Select/FooterButtonMods.cs, FooterButtonRandom.cs, FooterButtonOptions.cs (icon, text, accent colour)
//!
//! shortcut: the buttons are at rest from the first frame (`AppearFromLeft` is not ported); `FooterButtonMods` shows the text "Mods"
//! without the selected mods' icons and multiplier (the app's mods are the practice options, not lazer's `Mod` list); the options
//! popover (`FooterButtonOptions.Popover`) is not ported.

use super::screen::{Env, SHEAR};
use super::theme::OverlayColourProvider;
use super::ui::*;
use crate::hover::{add_hover_sounds, HoverSampleSet};
use osu_ui::*;
use std::cell::{Cell, RefCell};
use std::rc::Rc;

/// lazer: ScreenFooter.HEIGHT
pub const HEIGHT: f32 = 50.0;
/// lazer: OsuGame.SCREEN_EDGE_MARGIN
pub const SCREEN_EDGE_MARGIN: f32 = 12.0;
/// lazer: ScreenFooterButton.CORNER_RADIUS, HEIGHT, BUTTON_WIDTH
pub const BUTTON_CORNER_RADIUS: f32 = 10.0;
pub const BUTTON_HEIGHT: f32 = 75.0;
pub const BUTTON_WIDTH: f32 = 116.0;
/// lazer: ScreenBackButton.BUTTON_WIDTH
pub const BACK_BUTTON_WIDTH: f32 = 240.0;
/// lazer: ScreenFooter `padding`
const PADDING: f32 = 60.0;

/// What a click on the footer asks for.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum FooterEvent {
    Back,
    Mods,
    Random,
    /// Right-click or shift-click on the random button: `PreviousRandom`
    PreviousRandom,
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
    pub root: NodeId,
}

pub struct Footer {
    pub root: NodeId,
    /// the screen's buttons (Mods, Random, Options)
    flow: NodeId,
    provider: OverlayColourProvider,
    buttons: Vec<FooterButton>,
    back: BackButton,
    events: Rc<RefCell<Vec<FooterEvent>>>,
}

pub(crate) struct BackButton {
    background: NodeId,
    border: NodeId,
    button_content: NodeId,
    hovered: Rc<Cell<bool>>,
    shown: bool,
}

impl Footer {
    /// `new ScreenFooter` with the song select's buttons (`SongSelect.CreateFooterButtons`), under `parent` (the game's content).
    pub fn build(tree: &mut Tree, input: &mut InputManager, parent: NodeId, env: &Env) -> Footer {
        let p = env.provider;
        let events: Rc<RefCell<Vec<FooterEvent>>> = Rc::default();
        let root = named(tree, parent, "ScreenFooter");
        tree.set_relative_size_axes(root, Axes::X);
        tree.set_height(root, HEIGHT);
        tree.set_anchor(root, Anchor::BOTTOM_LEFT);
        tree.set_origin(root, Anchor::BOTTOM_LEFT);
        let background = fill_box(tree, root);
        tree.set_colour(background, ColourInfo::from_color4(p.background5()));

        // the left buttons: the grid's first column starts after the back button and the padding
        let flow = tree.add(root, Kind::FillFlow);
        tree.set_anchor(flow, Anchor::BOTTOM_LEFT);
        tree.set_origin(flow, Anchor::BOTTOM_LEFT);
        tree.set_position(flow, v2(SCREEN_EDGE_MARGIN + BACK_BUTTON_WIDTH + PADDING, BUTTON_CORNER_RADIUS));
        tree.set_direction(flow, FillDirection::Horizontal);
        tree.set_spacing(flow, v2(7.0, 0.0));
        tree.set_auto_size_axes(flow, Axes::BOTH);

        let mut buttons = Vec::new();
        // lazer: FooterButtonMods (ExchangeAlt, Lime1), FooterButtonRandom (Random, Blue1), FooterButtonOptions (Cog, Purple1)
        let spec: [(&str, Option<Texture>, Color4); 3] = [
            ("Mods", env.glyphs.exchange_alt.clone(), hex_colour("b2ff66")),
            ("Random", env.glyphs.random.clone(), hex_colour("66ccff")),
            ("Options", env.glyphs.cog.clone(), hex_colour("8c66ff")),
        ];
        for (i, (label, icon, accent)) in spec.into_iter().enumerate() {
            let b = footer_button(tree, input, flow, env, label, icon, accent);
            let events = events.clone();
            let (hovered, flash, tx) = (b.hovered.clone(), b.flash, b.root);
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
                        events.borrow_mut().push(match i {
                            0 => FooterEvent::Mods,
                            1 => FooterEvent::Random,
                            _ => FooterEvent::Options,
                        });
                        true
                    }
                    EventKind::MouseUp { button: MouseButton::Right, .. } if i == 1 => {
                        events.borrow_mut().push(FooterEvent::PreviousRandom);
                        true
                    }
                    EventKind::MouseDown { .. } => true,
                    _ => false,
                }),
            );
            buttons.push(b);
        }
        let back = back_button(tree, input, root, env, events.clone());
        Footer { root, flow, provider: p, buttons, back, events }
    }

    /// `ScreenFooter.SetButtons` while an overlay shows its own content: the screen's buttons leave (hidden) or come back.
    // shortcut: the buttons fade (200 ms) instead of lazer's slide down with the staggered `FooterButton` transitions
    pub fn set_buttons_hidden(&mut self, tree: &mut Tree, hidden: bool) {
        tree.apply_op(self.flow, Op::FadeTo { alpha: if hidden { 0.0 } else { 1.0 }, duration: 200.0, easing: Easing::OutQuint });
    }

    /// The clicks since the last call.
    pub fn take_events(&mut self) -> Vec<FooterEvent> {
        std::mem::take(&mut *self.events.borrow_mut())
    }

    /// The hover colours (`UpdateDisplay`, `ShearedButton.updateState`): run when a button's hover state changed.
    pub fn update(&mut self, tree: &mut Tree) {
        let p = self.provider;
        for b in &mut self.buttons {
            let hovered = b.hovered.get();
            if hovered == b.shown {
                continue;
            }
            b.shown = hovered;
            update_display(tree, b, &p, hovered);
        }
        let hovered = self.back.hovered.get();
        if hovered != self.back.shown {
            self.back.shown = hovered;
            let (dark, light) = (hex_colour("DE31AE"), hex_colour("FF86DD"));
            let (dark, light) = if hovered { (lighten(dark, 0.2), lighten(light, 0.2)) } else { (dark, light) };
            let fade = |tree: &mut Tree, n: NodeId, c: ColourInfo| {
                tree.apply_op(n, Op::FadeColour { colour: c, duration: 150.0, easing: Easing::OutQuint });
            };
            fade(tree, self.back.background, ColourInfo::from_color4(dark));
            fade(tree, self.back.border, gradient_v(dark, light));
        }
        let _ = self.back.button_content;
    }

    /// The footer's own node, for the host's layout.
    pub fn height() -> f32 {
        HEIGHT
    }

    /// Every node under the footer is hit-testable through the tree; this is for the host's `mouse over the footer` test.
    pub fn buttons_count(&self) -> usize {
        self.buttons.len()
    }

    pub fn flash_random_text(&self, _tree: &mut Tree, _rewind: bool) {
        // shortcut: `FooterButtonRandom.updateText` (the shift-held "Rewind" text) is not ported
    }
}

/// framework: Color4Extensions.Lighten
fn lighten(c: Color4, amount: f32) -> Color4 {
    crate::colour::multiply(c, 1.0 + amount)
}

fn update_display(tree: &mut Tree, b: &FooterButton, p: &OverlayColourProvider, hovered: bool) {
    let mut background = p.background3();
    if hovered {
        background = lighten(background, 0.2);
    }
    let fade = |tree: &mut Tree, n: NodeId, c: ColourInfo| {
        tree.apply_op(n, Op::FadeColour { colour: c, duration: 150.0, easing: Easing::OutQuint });
    };
    fade(tree, b.background_box, ColourInfo::from_color4(background));
    fade(tree, b.text, ColourInfo::from_color4(p.content1()));
    fade(tree, b.icon, ColourInfo::from_color4(b.accent));
    fade(tree, b.bar, ColourInfo::from_color4(b.accent));
    fade(tree, b.glow_box, gradient_v(with_alpha(b.accent, 0.0), with_alpha(b.accent, 0.2)));
}

/// `new ScreenFooterButton`: the constructor's tree, `LoadComplete`'s first `UpdateDisplay` already applied (no transitions yet).
fn footer_button(tree: &mut Tree, input: &mut InputManager, parent: NodeId, env: &Env, label: &str, icon_glyph: Option<Texture>, accent: Color4) -> FooterButton {
    let p = env.provider;
    let root = named(tree, parent, "ScreenFooterButton");
    tree.set_size(root, v2(BUTTON_WIDTH, BUTTON_HEIGHT));
    let enabled = Rc::new(Cell::new(true));
    add_hover_sounds(tree, input, root, HoverSampleSet::Default, true, env.hover_playback.clone(), enabled);
    let sheared = tree.add(root, Kind::Container);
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
    let text_node = text(tree, text_container, label, font(Typeface::TorusAlternate, 16.0, FontWeight::Regular));
    tree.set_always_present(text_node, true);
    tree.set_colour(text_node, ColourInfo::from_color4(p.content1()));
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

    // hover tracking and the click flash (`Flash`: FadeOutFromOne 800 OutQuint); the hit area is the sheared content
    let hovered = Rc::new(Cell::new(false));
    tree.set_input(root, InputProps { handle_positional_input: true, ..InputProps::DEFAULT });
    FooterButton { background_box, glow_box, text: text_node, icon, bar, flash, accent, hovered, shown: false, root }
}

/// `ScreenBackButton` (a `ShearedButton`, 240 x 50, pink).
pub(crate) fn back_button(tree: &mut Tree, input: &mut InputManager, parent: NodeId, env: &Env, events: Rc<RefCell<Vec<FooterEvent>>>) -> BackButton {
    let root = named(tree, parent, "ScreenBackButton");
    tree.set_size(root, v2(BACK_BUTTON_WIDTH, HEIGHT));
    tree.set_anchor(root, Anchor::BOTTOM_LEFT);
    tree.set_origin(root, Anchor::BOTTOM_LEFT);
    tree.set_margin(root, MarginPadding { left: SCREEN_EDGE_MARGIN, bottom: SCREEN_EDGE_MARGIN, ..MarginPadding::default() });
    tree.set_shear(root, SHEAR);
    let enabled = Rc::new(Cell::new(true));
    add_hover_sounds(tree, input, root, HoverSampleSet::Default, true, env.hover_playback.clone(), enabled);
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
    tree.set_auto_size_axes(flow, Axes::BOTH);
    tree.set_x(flow, -10.0);
    let chevron = sprite_icon(tree, flow, env.glyphs.chevron_left.clone(), 17.0);
    tree.set_anchor(chevron, Anchor::CENTRE);
    tree.set_origin(chevron, Anchor::CENTRE);
    let label = text(tree, flow, "Back", font(Typeface::TorusAlternate, 17.0, FontWeight::Regular));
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
