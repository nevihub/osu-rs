//! The custom tooltips of the footer's mods button: `ModTooltip` (a mod icon) and `ModOverflowTooltip` (the "N MODS" overflow text).
//! Both read the footer's `OverlayColourProvider` when `GetCustomTooltip` builds them, so they carry the hue the footer has at that
//! moment (blue, or the mod select's green while it is open): the provider is shared with the footer (`ScreenFooter.updateColourScheme`
//! changes it in place), not copied at build time.
//!
//! lazer: osu.Game/Rulesets/UI/ModTooltip.cs ModTooltip, osu.Game/Rulesets/UI/ModIcon.cs ModIcon.GetCustomTooltip
//! lazer: osu.Game/Screens/Select/FooterButtonMods.cs ModCountText.GetCustomTooltip, ModOverflowTooltip
//! lazer: osu.Game/Screens/Play/HUD/ModFlowDisplay.cs ModFlowDisplay (updateDisplay)
//!
//! shortcut: `ModTooltip`'s settings values are right-aligned in lazer (`TextAnchor = TopRight`); osu-ui's text flow does not lay out a
//! right text anchor yet, so they are left-aligned. Upgrade when `TextFlowContainer` gets the right anchor.

use super::footer::BUTTON_CORNER_RADIUS;
use super::footer_mods::{add_mod_icon, as_ordered, ModIconEnv};
use super::theme::OverlayColourProvider;
use super::ui::*;
use crate::colour::opacity;
use crate::mod_select::model::Mod;
use crate::text::osu_text_flow_add_text;
use osu_ui::tooltip::{CreateTooltip, TooltipContent, TooltipProvider};
use osu_ui::*;
use std::any::Any;
use std::cell::Cell;
use std::rc::Rc;

/// The footer's colour provider, shared so that a tooltip built later reads the hue of that moment.
pub type SharedProvider = Rc<Cell<OverlayColourProvider>>;

/// The tooltip of a mod icon: `IHasCustomTooltip<Mod>` with `TooltipContent = showTooltip ? mod : null`.
pub fn mod_tooltip_provider(m: &Mod, provider: Option<SharedProvider>) -> TooltipProvider {
    let data: Rc<dyn Any> = Rc::new(m.clone());
    let create: CreateTooltip = Rc::new(move |tree, parent| {
        // `new ModTooltip(colourProvider)`; without a provider in the tree: `new OverlayColourProvider(OverlayColourScheme.Aquamarine)`
        let p = provider.as_ref().map_or(OverlayColourProvider::AQUAMARINE, |p| p.get());
        Box::new(ModTooltip::build(tree, parent, p))
    });
    TooltipProvider::new(move || Some(TooltipContent::Custom { kind: "ModTooltip", data: data.clone(), create: create.clone() }))
}

/// The tooltip of the overflow text: `IHasCustomTooltip<IReadOnlyList<Mod>>`, the content being the button's mods. `mods` holds the
/// list; the owner replaces the `Rc` inside when the mods change (a new list object, as lazer's bindable gets).
pub fn overflow_tooltip_provider(mods: Rc<std::cell::RefCell<Rc<dyn Any>>>, provider: SharedProvider, env: ModIconEnv) -> TooltipProvider {
    let create: CreateTooltip = Rc::new(move |tree, parent| {
        // `new ModOverflowTooltip(colourProvider)`
        Box::new(ModOverflowTooltip::build(tree, parent, provider.get(), env.clone()))
    });
    TooltipProvider::new(move || Some(TooltipContent::Custom { kind: "ModOverflowTooltip", data: mods.borrow().clone(), create: create.clone() }))
}

/// A `VisibilityContainer` made visible when it is created: it is not hidden at the start (`StartHidden` is false once `Show` ran), so
/// `PopIn` fades from the alpha it has.
struct Visibility {
    root: NodeId,
    visible: bool,
    in_ms: f64,
    out_ms: f64,
}

impl Visibility {
    fn show(&mut self, tree: &mut Tree) {
        if !self.visible {
            self.visible = true;
            tree.apply_op(self.root, Op::FadeIn { duration: self.in_ms, easing: Easing::OutQuint });
        }
    }
    fn hide(&mut self, tree: &mut Tree) {
        if self.visible {
            self.visible = false;
            tree.apply_op(self.root, Op::FadeOut { duration: self.out_ms, easing: Easing::OutQuint });
        }
    }
}

/// lazer: ModTooltip
pub struct ModTooltip {
    vis: Visibility,
    name: NodeId,
    labels: TextFlow,
    values: TextFlow,
    displayed: Option<Vec<(String, String)>>,
}

impl ModTooltip {
    fn build(tree: &mut Tree, parent: NodeId, p: OverlayColourProvider) -> ModTooltip {
        let root = named(tree, parent, "ModTooltip");
        tree.set_auto_size_axes(root, Axes::BOTH);
        tree.set_corner_radius(root, 7.0);
        tree.set_masking(root, true);
        tree.set_edge_effect(root, EdgeEffect { kind: EdgeEffectType::Shadow, radius: 10.0, roundness: 0.0, offset: Vec2::ZERO, colour: opacity(Color4::BLACK, 0.2), hollow: false });
        let bg = fill_box(tree, root);
        tree.set_colour(bg, col(p.background6()));
        let outer = tree.add(root, Kind::FillFlow);
        tree.set_auto_size_axes(outer, Axes::BOTH);
        tree.set_direction(outer, FillDirection::Horizontal);
        tree.set_padding(outer, MarginPadding::all(10.0));
        tree.set_spacing(outer, v2(20.0, 0.0));
        let left = tree.add(outer, Kind::FillFlow);
        tree.set_anchor(left, Anchor::BOTTOM_LEFT);
        tree.set_origin(left, Anchor::BOTTOM_LEFT);
        tree.set_auto_size_axes(left, Axes::BOTH);
        tree.set_direction(left, FillDirection::Vertical);
        tree.set_spacing(left, v2(0.0, 5.0));
        let name = text(tree, left, "", font(Typeface::Torus, 16.0, FontWeight::SemiBold));
        tree.set_colour(name, col(p.content1()));
        tree.set_use_full_glyph_height(name, false);
        let labels = tree.add_text_flow(left, "TextFlowContainer");
        tree.set_text_flow_auto_size_axes(labels, Axes::BOTH);
        tree.set_colour(labels.outer, col(p.content2()));
        let values = tree.add_text_flow(outer, "TextFlowContainer");
        tree.set_anchor(values.outer, Anchor::BOTTOM_LEFT);
        tree.set_origin(values.outer, Anchor::BOTTOM_LEFT);
        tree.set_text_flow_auto_size_axes(values, Axes::BOTH);
        tree.set_colour(values.outer, col(p.content1()));
        ModTooltip { vis: Visibility { root, visible: false, in_ms: 300.0, out_ms: 300.0 }, name, labels, values, displayed: None }
    }
}

impl Tooltip for ModTooltip {
    fn node(&self) -> NodeId {
        self.vis.root
    }

    /// lazer: ModTooltip.SetContent
    fn set_content(&mut self, tree: &mut Tree, content: &Rc<dyn Any>) {
        let Some(m) = content.downcast_ref::<Mod>() else { return };
        tree.set_text(self.name, m.def.name);
        let settings: Vec<(String, String)> = m.setting_description().into_iter().map(|(a, b)| (a.to_string(), b)).collect();
        if self.displayed.as_ref() != Some(&settings) {
            tree.text_flow_clear(self.labels);
            tree.text_flow_clear(self.values);
            let f = font(Typeface::Torus, 12.0, FontWeight::SemiBold);
            for (label, value) in &settings {
                osu_text_flow_add_text(tree, self.labels, label, &f, None);
                tree.text_flow_new_line(self.labels, false);
                osu_text_flow_add_text(tree, self.values, value, &f, None);
                tree.text_flow_new_line(self.values, false);
            }
            // settingsLabelsFlow.Show() / Hide()
            let a = if settings.is_empty() { 0.0 } else { 1.0 };
            tree.set_alpha(self.labels.outer, a);
            tree.set_alpha(self.values.outer, a);
            self.displayed = Some(settings);
        }
    }

    fn show(&mut self, tree: &mut Tree) {
        self.vis.show(tree);
    }

    fn hide(&mut self, tree: &mut Tree) {
        self.vis.hide(tree);
    }

    fn move_to(&mut self, tree: &mut Tree, pos: Vec2, _elapsed: f64) {
        tree.set_position(self.vis.root, pos);
    }
}

/// lazer: ModCountText.ModOverflowTooltip
pub struct ModOverflowTooltip {
    vis: Visibility,
    flow: NodeId,
    env: ModIconEnv,
    shown: Option<Rc<dyn Any>>,
}

impl ModOverflowTooltip {
    fn build(tree: &mut Tree, parent: NodeId, p: OverlayColourProvider, env: ModIconEnv) -> ModOverflowTooltip {
        let root = named(tree, parent, "ModOverflowTooltip");
        tree.set_auto_size_axes(root, Axes::BOTH);
        tree.set_corner_radius(root, BUTTON_CORNER_RADIUS);
        tree.set_masking(root, true);
        let bg = fill_box(tree, root);
        tree.set_colour(bg, col(p.background5()));
        // ModFlowDisplay: `ReverseChildIDFillFlowContainer` with `FillDirection.Full`
        let flow = tree.add(root, Kind::FillFlow);
        tree.set_type_name(flow, "ModFlowDisplay");
        tree.set_direction(flow, FillDirection::Full);
        tree.set_auto_size_axes(flow, Axes::BOTH);
        tree.set_maximum_size(flow, v2(400.0, 0.0));
        tree.set_margin(flow, MarginPadding { top: 2.0, bottom: 2.0, left: 10.0, right: 10.0 });
        tree.set_scale(flow, v2(0.6, 0.6));
        // ModFlowDisplay.LoadComplete: `this.FadeInFromZero(1000, Easing.OutQuint)`
        tree.apply_op(flow, Op::FadeInFromZero { duration: 1000.0, easing: Easing::OutQuint });
        ModOverflowTooltip { vis: Visibility { root, visible: false, in_ms: 240.0, out_ms: 240.0 }, flow, env, shown: None }
    }
}

impl Tooltip for ModOverflowTooltip {
    fn node(&self) -> NodeId {
        self.vis.root
    }

    /// lazer: ModOverflowTooltip.SetContent: `extendedModDisplay.Current.Value = content` (the display rebuilds when the list is another object)
    fn set_content(&mut self, tree: &mut Tree, content: &Rc<dyn Any>) {
        if self.shown.as_ref().is_some_and(|s| Rc::ptr_eq(s, content)) {
            return;
        }
        self.shown = Some(content.clone());
        let Some(mods) = content.downcast_ref::<Vec<Mod>>() else { return };
        // ModFlowDisplay.updateDisplay: `Clear()`, `Spacing = (0, -12)`, a `ModIcon` (scale 0.6, top centre) per mod of `AsOrdered()`
        for c in tree.node(self.flow).children.clone() {
            tree.remove(c);
        }
        tree.set_spacing(self.flow, v2(0.0, -12.0));
        for (i, m) in as_ordered(mods).into_iter().enumerate() {
            let icon = add_mod_icon(tree, self.flow, m, &self.env, true);
            tree.set_scale(icon, v2(0.6, 0.6));
            tree.set_anchor(icon, Anchor::TOP_CENTRE);
            tree.set_origin(icon, Anchor::TOP_CENTRE);
            // ReverseChildIDFillFlowContainer: the later a child was added the earlier it is laid out
            tree.change_child_depth(icon, i as f32);
        }
    }

    fn show(&mut self, tree: &mut Tree) {
        self.vis.show(tree);
    }

    fn hide(&mut self, tree: &mut Tree) {
        self.vis.hide(tree);
    }

    fn move_to(&mut self, tree: &mut Tree, pos: Vec2, _elapsed: f64) {
        tree.set_position(self.vis.root, pos);
    }
}
