//! The mod panel's description and incompatible mods. Ported from osu!lazer (ppy Pty Ltd, MIT).
//! lazer: ModButtonTooltip.cs ModButtonTooltip and IncompatibilityDisplayingTooltip.cs IncompatibilityDisplayingTooltip

use super::model::{Mod, ModDef};
use super::parts::{pad, PartsEnv};
use crate::song_select::footer_mods::{ModDisplay, ModIconEnv};
use crate::song_select::theme::OverlayColourProvider;
use crate::song_select::ui::{fill_box, named, style_body, text};
use osu_ui::tooltip::{CreateTooltip, Tooltip, TooltipContent, TooltipProvider};
use osu_ui::*;
use std::any::Any;
use std::rc::Rc;

const KIND: &str = "IncompatibilityDisplayingTooltip";

// lazer: IncompatibilityDisplayingModPanel.cs IncompatibilityDisplayingModPanel.GetCustomTooltip
pub(super) fn provider(def: &'static ModDef, parts: &PartsEnv) -> TooltipProvider {
    let data: Rc<dyn Any> = Rc::new(def);
    let colours = parts.provider;
    // The displayed mods are fresh instances with default settings, so only the base icon and glyph are visible.
    let icons = ModIconEnv { background: parts.mod_icon.clone(), extender: parts.mod_extender.clone(), glyphs: parts.mod_glyphs.clone(), ..Default::default() };
    let create: CreateTooltip = Rc::new(move |tree, parent| Box::new(ModButtonTooltip::build(tree, parent, colours, icons.clone())));
    TooltipProvider::new(move || Some(TooltipContent::Custom { kind: KIND, data: data.clone(), create: create.clone() }))
}

struct ModButtonTooltip {
    root: NodeId,
    description: NodeId,
    compatibility: NodeId,
    icons: ModDisplay,
    last_mod: Option<&'static str>,
    visible: bool,
}

impl ModButtonTooltip {
    fn build(tree: &mut Tree, parent: NodeId, colours: OverlayColourProvider, icons: ModIconEnv) -> Self {
        let root = named(tree, parent, KIND);
        tree.set_auto_size_axes(root, Axes::BOTH);
        tree.set_masking(root, true);
        tree.set_corner_radius(root, 5.0);
        tree.set_alpha(root, 0.0);
        let bg = fill_box(tree, root);
        tree.set_colour(bg, ColourInfo::from_color4(colours.background6()));
        let flow = tree.add(root, Kind::FillFlow);
        tree.set_auto_size_axes(flow, Axes::BOTH);
        tree.set_direction(flow, FillDirection::Vertical);
        tree.set_padding(flow, pad(5.0, 10.0, 5.0, 10.0));
        let description = text(tree, flow, "", style_body());
        tree.set_colour(description, ColourInfo::from_color4(colours.content1()));
        let compatibility = text(tree, flow, "", style_body());
        tree.set_margin(compatibility, MarginPadding { top: 5.0, ..MarginPadding::ZERO });
        tree.set_colour(compatibility, ColourInfo::from_color4(colours.content2()));
        let icons = ModDisplay::expanded(tree, flow, icons);
        tree.set_scale(icons.root, Vec2::splat(0.7));
        Self { root, description, compatibility, icons, last_mod: None, visible: false }
    }
}

impl Tooltip for ModButtonTooltip {
    fn node(&self) -> NodeId {
        self.root
    }

    // lazer: IncompatibilityDisplayingTooltip.cs IncompatibilityDisplayingTooltip.UpdateDisplay
    fn set_content(&mut self, tree: &mut Tree, content: &Rc<dyn Any>) {
        let Some(&def) = content.downcast_ref::<&'static ModDef>() else { return };
        if self.last_mod == Some(def.acronym) {
            return;
        }
        self.last_mod = Some(def.acronym);
        tree.set_text(self.description, crate::lang::tr_current(def.description));
        // The table expands incompatible types against the ruleset's entire mod list, including variants.
        let mods: Vec<_> = ModDef::all().iter()
            .filter(|m| m.acronym != def.acronym && def.incompatible.contains(&m.acronym))
            .map(Mod::new)
            .collect();
        tree.set_text(self.compatibility, if mods.is_empty() { "Compatible with all mods" } else { "Incompatible with:" });
        self.icons.set_mods(tree, &mods);
    }

    fn show(&mut self, tree: &mut Tree) {
        if !self.visible {
            self.visible = true;
            tree.apply_op(self.root, Op::FadeIn { duration: 200.0, easing: Easing::OutQuint });
        }
    }

    fn hide(&mut self, tree: &mut Tree) {
        if self.visible {
            self.visible = false;
            tree.apply_op(self.root, Op::FadeOut { duration: 200.0, easing: Easing::OutQuint });
        }
    }

    fn move_to(&mut self, tree: &mut Tree, pos: Vec2, _elapsed: f64) {
        tree.set_position(self.root, pos);
    }
}
