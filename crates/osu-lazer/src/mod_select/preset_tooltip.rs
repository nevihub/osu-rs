//! `ModPresetTooltip` and `ModPresetRow`: the hover tooltip of a mod preset panel and the mod rows shared with `EditPresetPopover`.
//!
//! lazer: osu.Game/Overlays/Mods/ModPresetTooltip.cs, osu.Game/Overlays/Mods/ModPresetRow.cs,
//! osu.Game/Rulesets/Mods/ModExtensions.cs (`AsOrdered`)

use super::model::Mod;
use super::parts::{add_tiny, PartsEnv};
use super::presets::ModPreset;
use crate::song_select::ui::font;
use osu_ui::tooltip::Tooltip;
use osu_ui::*;
use std::any::Any;
use std::rc::Rc;

/// `ModExtensions.AsOrdered`: `mods.OrderBy(m => m.Type).ThenBy(m => m.Acronym)`.
pub(super) fn ordered_mods(mods: &[Mod]) -> Vec<&Mod> {
    let mut out: Vec<&Mod> = mods.iter().collect();
    out.sort_by_key(|m| (m.def.ty as u8, m.def.acronym));
    out
}

/// lazer: `new ModPresetRow(mod)` under `parent`.
pub(super) fn add_mod_preset_row(tree: &mut Tree, parent: NodeId, m: &Mod, env: &PartsEnv) -> NodeId {
    let p = env.provider;
    // `ModPresetRow` is itself the vertical `FillFlowContainer`
    let flow = tree.add(parent, Kind::FillFlow);
    tree.set_type_name(flow, "ModPresetRow");
    tree.set_relative_size_axes(flow, Axes::X);
    tree.set_width(flow, 1.0);
    tree.set_auto_size_axes(flow, Axes::Y);
    tree.set_direction(flow, FillDirection::Vertical);
    tree.set_spacing(flow, v2(5.0, 5.0));
    let root = flow;

    let header = tree.add(flow, Kind::FillFlow);
    tree.set_relative_size_axes(header, Axes::X);
    tree.set_width(header, 1.0);
    tree.set_auto_size_axes(header, Axes::Y);
    tree.set_direction(header, FillDirection::Horizontal);
    tree.set_spacing(header, v2(7.0, 7.0));

    let tiny = add_tiny(tree, header, m.def, env, true);
    tree.set_scale(tiny.root, v2(0.6, 0.6));
    tree.set_anchor(tiny.root, Anchor::CENTRE_LEFT);
    tree.set_origin(tiny.root, Anchor::CENTRE_LEFT);

    let name = text(tree, header, m.def.name, font(Typeface::Torus, 16.0, FontWeight::SemiBold));
    tree.set_anchor(name, Anchor::CENTRE_LEFT);
    tree.set_origin(name, Anchor::CENTRE_LEFT);
    tree.set_colour(name, ColourInfo::from_color4(p.content1()));
    tree.set_use_full_glyph_height(name, false);

    let settings = m.setting_description();
    let settings_box = tree.add(flow, Kind::Container);
    tree.set_relative_size_axes(settings_box, Axes::X);
    tree.set_width(settings_box, 1.0);
    tree.set_auto_size_axes(settings_box, Axes::Y);
    tree.set_padding(settings_box, MarginPadding { left: 10.0, right: 10.0, ..MarginPadding::ZERO });
    tree.set_alpha(settings_box, if settings.is_empty() { 0.0 } else { 1.0 });
    let labels = tree.add_text_flow(settings_box, "TextFlowContainer");
    tree.set_text_flow_auto_size_axes(labels, Axes::BOTH);
    tree.set_colour(labels.outer, ColourInfo::from_color4(p.content2()));
    let values = tree.add_text_flow(settings_box, "TextFlowContainer");
    tree.set_anchor(values.outer, Anchor::TOP_RIGHT);
    tree.set_origin(values.outer, Anchor::TOP_RIGHT);
    tree.set_text_flow_auto_size_axes(values, Axes::BOTH);
    tree.set_text_anchor(values, Anchor::TOP_RIGHT);
    tree.set_colour(values.outer, ColourInfo::from_color4(p.content1()));
    let f = font(Typeface::Torus, 12.0, FontWeight::SemiBold);
    for (i, (k, v)) in settings.iter().enumerate() {
        if i > 0 {
            tree.text_flow_new_line(labels, false);
            tree.text_flow_new_line(values, false);
        }
        // a plain `TextFlowContainer` makes plain `SpriteText`s
        tree.text_flow_add_text(labels, "SpriteText", k, &mut |tree, t| tree.set_font(t, f.clone()));
        tree.text_flow_add_text(values, "SpriteText", v, &mut |tree, t| tree.set_font(t, f.clone()));
    }
    root
}

fn named(tree: &mut Tree, parent: NodeId, type_name: &'static str) -> NodeId {
    let n = tree.add(parent, Kind::Container);
    tree.set_type_name(n, type_name);
    n
}

fn fill_box(tree: &mut Tree, parent: NodeId) -> NodeId {
    let n = tree.add(parent, Kind::Box);
    tree.set_relative_size_axes(n, Axes::BOTH);
    tree.set_size(n, v2(1.0, 1.0));
    n
}

fn text(tree: &mut Tree, parent: NodeId, s: &str, f: FontUsage) -> NodeId {
    let n = tree.add(parent, Kind::Text);
    crate::text::init_osu_sprite_text(tree, n);
    tree.set_font(n, f);
    tree.set_text(n, s);
    n
}

/// lazer: `ModPresetTooltip`
pub(super) struct ModPresetTooltip {
    root: NodeId,
    content: NodeId,
    description_text: TextFlow,
    parts: PartsEnv,
    rows: Vec<NodeId>,
    last_preset: Option<ModPreset>,
    visible: bool,
}

impl ModPresetTooltip {
    /// lazer: `new ModPresetTooltip(colourProvider)` under `parent`.
    pub(super) fn build(tree: &mut Tree, parent: NodeId, parts: PartsEnv) -> ModPresetTooltip {
        let p = parts.provider;
        let root = named(tree, parent, "ModPresetTooltip");
        tree.set_width(root, 250.0);
        tree.set_auto_size_axes(root, Axes::Y);
        tree.set_masking(root, true);
        tree.set_corner_radius(root, 7.0);
        tree.set_alpha(root, 0.0);

        let bg = fill_box(tree, root);
        tree.set_colour(bg, ColourInfo::from_color4(p.background6()));

        let content = tree.add(root, Kind::FillFlow);
        tree.set_relative_size_axes(content, Axes::X);
        tree.set_width(content, 1.0);
        tree.set_auto_size_axes(content, Axes::Y);
        tree.set_direction(content, FillDirection::Vertical);
        tree.set_padding(content, MarginPadding::all(10.0));
        tree.set_spacing(content, v2(7.0, 7.0));

        let description_text = tree.add_text_flow(content, "TextFlowContainer");
        tree.set_text_flow_auto_size_axes(description_text, Axes::Y);
        tree.set_relative_size_axes(description_text.outer, Axes::X);
        tree.set_width(description_text.outer, 1.0);
        tree.set_margin(description_text.outer, MarginPadding { bottom: 5.0, ..MarginPadding::ZERO });
        tree.set_colour(description_text.outer, ColourInfo::from_color4(p.content1()));

        ModPresetTooltip { root, content, description_text, parts, rows: Vec::new(), last_preset: None, visible: false }
    }
}

impl Tooltip for ModPresetTooltip {
    fn node(&self) -> NodeId {
        self.root
    }

    /// lazer: `ModPresetTooltip.SetContent`
    fn set_content(&mut self, tree: &mut Tree, content: &Rc<dyn Any>) {
        let Some(preset) = content.downcast_ref::<ModPreset>() else { return };
        if self.last_preset.as_ref() == Some(preset) {
            return;
        }
        self.last_preset = Some(preset.clone());

        tree.text_flow_clear(self.description_text);
        if !preset.description.is_empty() {
            tree.set_alpha(self.description_text.outer, 1.0);
            let f = font(Typeface::Torus, 16.0, FontWeight::Regular);
            tree.text_flow_add_text(self.description_text, "SpriteText", &preset.description, &mut |tree, t| tree.set_font(t, f.clone()));
        } else {
            tree.set_alpha(self.description_text.outer, 0.0);
        }

        for row in self.rows.drain(..) {
            tree.remove(row);
        }
        for m in ordered_mods(&preset.mods) {
            self.rows.push(add_mod_preset_row(tree, self.content, m, &self.parts));
        }
    }

    /// `PopIn() => this.FadeIn(200, Easing.OutQuint)`
    fn show(&mut self, tree: &mut Tree) {
        if !self.visible {
            self.visible = true;
            tree.apply_op(self.root, Op::FadeIn { duration: 200.0, easing: Easing::OutQuint });
        }
    }

    /// `PopOut() => this.FadeOut(200, Easing.OutQuint)`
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
