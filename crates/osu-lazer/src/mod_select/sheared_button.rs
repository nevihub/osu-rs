//! `ShearedButton` (and the look of `ShearedToggleButton`): the sheared button of the mod select's footer and popovers, built the way lazer builds
//! it (hover sounds, then `Content` with the background layer, the text container and the click flash), with its colour rules (`updateState`).
//!
//! lazer: osu.Game/Graphics/UserInterface/ShearedButton.cs, ShearedToggleButton.cs

use super::parts::*;
use crate::colour::darken;
use crate::hover::{add_hover_sounds, HoverSampleSet};
use crate::song_select::theme::OverlayColourProvider;
use crate::song_select::ui::*;
use osu_ui::*;
use std::cell::Cell;
use std::rc::Rc;

/// lazer: `ShearedButton.CORNER_RADIUS`, `BORDER_THICKNESS`
const CORNER_RADIUS: f32 = 7.0;
const BORDER_THICKNESS: f32 = 2.0;

/// `DarkerColour`, `LighterColour`, `TextColour`
type Colours = (Option<Color4>, Option<Color4>, Option<Color4>);

pub(super) struct ShearedButtonCfg<'a> {
    /// the node's type name (`ShearedButton`, `AddPresetButton`)
    pub type_name: &'static str,
    pub text: &'a str,
    /// `TextSize` (17 by default)
    pub text_size: f32,
    /// `Shear = OsuGame.SHEAR` (a toggle button of the preset column sets it to zero)
    pub sheared: bool,
    /// `HoverClickSounds` (a `ShearedButton`) or `HoverSounds` (a `ShearedToggleButton`)
    pub click_sounds: bool,
}

pub(super) struct ShearedButton {
    pub root: NodeId,
    content: NodeId,
    layer: NodeId,
    bg: NodeId,
    button_content: NodeId,
    flash: NodeId,
    hovered: Rc<Cell<bool>>,
    clicked: Rc<Cell<bool>>,
    /// `Enabled`, shared with the hover sounds and the click handler
    enabled: Rc<Cell<bool>>,
    provider: OverlayColourProvider,
    /// `DarkerColour`, `LighterColour`, `TextColour` as set by the owner (`null` = the provider's)
    colours: Cell<Colours>,
    shown: Cell<Option<(bool, bool, Colours)>>,
    /// the first `update` is the state the button loads in (its owner set `Enabled` before the button's `LoadComplete`): no fade
    first_is_final: Cell<bool>,
}

fn col(c: Color4) -> ColourInfo {
    ColourInfo::from_color4(c)
}

impl ShearedButton {
    /// `new ShearedButton { ... }` under `parent`; the caller sets size, anchor and position of `root`.
    pub(super) fn build(tree: &mut Tree, input: &mut InputManager, parent: NodeId, cfg: ShearedButtonCfg, env: &PartsEnv) -> ShearedButton {
        let root = named(tree, parent, cfg.type_name);
        tree.set_height(root, 50.0);
        if cfg.sheared {
            tree.set_shear(root, v2(SHEAR, 0.0));
        }
        let enabled = Rc::new(Cell::new(true));
        add_hover_sounds(tree, input, root, HoverSampleSet::Default, cfg.click_sounds, env.playback.clone(), enabled.clone());
        // `Content`: centred, rounded, masking; the button's children are added to it
        let content = tree.add(root, Kind::Container);
        tree.set_relative_size_axes(content, Axes::BOTH);
        tree.set_width(content, 1.0);
        tree.set_height(content, 1.0);
        tree.set_anchor(content, Anchor::CENTRE);
        tree.set_origin(content, Anchor::CENTRE);
        tree.set_corner_radius(content, CORNER_RADIUS);
        tree.set_masking(content, true);
        let layer = tree.add(content, Kind::Container);
        tree.set_relative_size_axes(layer, Axes::BOTH);
        tree.set_width(layer, 1.0);
        tree.set_height(layer, 1.0);
        tree.set_corner_radius(layer, CORNER_RADIUS);
        tree.set_masking(layer, true);
        tree.set_border_thickness(layer, BORDER_THICKNESS);
        let bg = fill_box(tree, layer);
        let button_content = tree.add(content, Kind::Container);
        tree.set_anchor(button_content, Anchor::CENTRE);
        tree.set_origin(button_content, Anchor::CENTRE);
        tree.set_auto_size_axes(button_content, Axes::BOTH);
        tree.set_shear(button_content, v2(-SHEAR, 0.0));
        let label = text(tree, button_content, cfg.text, font(Typeface::TorusAlternate, cfg.text_size, FontWeight::Regular));
        tree.set_margin(label, MarginPadding { left: 15.0, right: 15.0, ..MarginPadding::ZERO });
        let flash = fill_box(tree, content);
        tree.set_colour(flash, col(Color4::new(1.0, 1.0, 1.0, 0.9)));
        tree.set_blending(flash, BlendingParameters::ADDITIVE);
        tree.set_alpha(flash, 0.0);
        let hovered = Rc::new(Cell::new(false));
        let clicked = Rc::new(Cell::new(false));
        tree.set_input(root, InputProps { handle_positional_input: true, ..InputProps::DEFAULT });
        {
            let (h, c, e) = (hovered.clone(), clicked.clone(), enabled.clone());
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
                    EventKind::MouseDown { .. } => {
                        tree.apply_op(content, Op::ScaleTo { scale: v2(0.9, 0.9), duration: 2000.0, easing: Easing::OutQuint });
                        true
                    }
                    EventKind::MouseUp { .. } => {
                        tree.apply_op(content, Op::ScaleTo { scale: v2(1.0, 1.0), duration: 1000.0, easing: Easing::OutElastic });
                        false
                    }
                    EventKind::Click { .. } => {
                        // `if (Enabled.Value) flashLayer.FadeOutFromOne(800, Easing.OutQuint)`
                        if e.get() {
                            tree.apply_op(flash, Op::FadeOutFromOne { duration: 800.0, easing: Easing::OutQuint });
                        }
                        c.set(true);
                        true
                    }
                    _ => false,
                }),
            );
        }
        let b = ShearedButton { root, content, layer, bg, button_content, flash, hovered, clicked, enabled, provider: env.provider, colours: Cell::new((None, None, None)), shown: Cell::new(None), first_is_final: Cell::new(false) };
        // `LoadComplete`: `updateState(); FinishTransforms(true)`
        b.apply(tree, true, true);
        b
    }

    /// `DarkerColour`, `LighterColour` and `TextColour` (`None` = the provider's Background3, Background1 and Content1).
    pub(super) fn set_colours(&self, dark: Option<Color4>, light: Option<Color4>, text: Option<Color4>) {
        self.colours.set((dark, light, text));
    }

    /// The owner sets `Enabled` (and the colours) before the button's `LoadComplete` (a popover's `load`): the first state is the final one.
    pub(super) fn first_update_is_final(&self) {
        self.first_is_final.set(true);
    }

    /// `Enabled.Value` and the frame's hover: `updateState` when either changed.
    pub(super) fn update(&self, tree: &mut Tree, enabled: bool) {
        let first = self.first_is_final.replace(false);
        self.apply(tree, enabled, first);
    }

    fn apply(&self, tree: &mut Tree, enabled: bool, first: bool) {
        self.enabled.set(enabled);
        let hovered = self.hovered.get();
        let colours = self.colours.get();
        if !first && self.shown.get() == Some((enabled, hovered, colours)) {
            return;
        }
        self.shown.set(Some((enabled, hovered, colours)));
        let p = self.provider;
        let mut dark = colours.0.unwrap_or_else(|| p.background3());
        let mut light = colours.1.unwrap_or_else(|| p.background1());
        let mut content = colours.2.unwrap_or_else(|| p.content1());
        if !enabled {
            dark = darken(dark, 1.0);
            light = darken(light, 1.0);
        } else if hovered {
            dark = lighten(dark, 0.2);
            light = lighten(light, 0.2);
        }
        if !enabled {
            content = Color4::new(content.r, content.g, content.b, 0.6);
        }
        let d = if first { 0.0 } else { 150.0 };
        let fade = |tree: &mut Tree, n: NodeId, c: ColourInfo| {
            if d == 0.0 {
                tree.set_colour(n, c);
            } else {
                tree.apply_op(n, Op::FadeColour { colour: c, duration: d, easing: Easing::OutQuint });
            }
        };
        fade(tree, self.bg, col(dark));
        if first {
            tree.set_border_colour(self.layer, ColourInfo::gradient_vertical(SrgbColour(dark), SrgbColour(light)));
        } else {
            tree.transform_to(self.layer, Member::BorderColour, Value::Colour(ColourInfo::gradient_vertical(SrgbColour(dark), SrgbColour(light))), d, Easing::OutQuint);
        }
        fade(tree, self.button_content, col(content));
        let _ = (self.content, self.flash);
    }

    /// A click since the last call, while enabled.
    pub(super) fn take_click(&self, enabled: bool) -> bool {
        self.clicked.replace(false) && enabled
    }
}
