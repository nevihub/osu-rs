//! `ModPresetColumn`: the "Personal Presets" column in front of the mod columns, with a `ModPresetPanel` per preset and the add button.
//!
//! lazer: osu.Game/Overlays/Mods/ModPresetColumn.cs, ModPresetPanel.cs, AddPresetButton.cs
//!
//! The add button opens `AddPresetPopover` (`add_preset.rs`), the panel's "Edit..." opens `EditPresetPopover` (`add_preset.rs`), and hovering
//! a panel shows `ModPresetTooltip` (`preset_tooltip.rs`). Presets of lazer's own are read-only so their "Edit..." and "Delete" are greyed out.

use super::model::*;
use super::overlay::{build_column_shell, Column, ModSelectEnv};
use super::parts::*;
use super::preset_tooltip::ModPresetTooltip;
use super::presets::*;
use crate::song_select::context_menu::{ContextMenu, MenuEntry, MenuItemType};
use crate::song_select::menu::build_menu;
use crate::song_select::ui::*;
use osu_ui::tooltip::{TooltipContent, TooltipProvider};
use osu_ui::*;
use std::any::Any;
use std::cell::Cell;
use std::rc::Rc;

/// lazer: ModSelectColumn.WIDTH and ModPresetColumn.contracted_width (`WIDTH - 120`)
const WIDTH: f32 = 320.0;
const CONTRACTED_WIDTH: f32 = WIDTH - 120.0;

/// What the user asked the column for; the overlay applies it to the selection.
#[derive(Clone, Debug, PartialEq)]
pub(super) enum PresetAction {
    /// `ModPresetPanel.Toggle` of the preset at this index of the list
    Toggle(usize),
    /// `AddPresetButton` with mods selected
    Add,
    /// "Edit..." of the menu
    Edit(usize),
    /// "Delete" of the menu
    Delete(usize),
}

#[derive(Clone, Copy)]
enum MenuChoice {
    Edit,
    Delete,
}

struct Entry {
    panel: ModPanel,
}

pub(super) struct PresetColumn {
    pub(super) col: Column,
    parts: PartsEnv,
    entries: Vec<Entry>,
    presets: Vec<ModPreset>,
    add_root: NodeId,
    add_background: NodeId,
    add_text: NodeId,
    add_input: Rc<PanelInput>,
    add_enabled: Cell<Option<bool>>,
    /// `AddPresetButton.Active`: its popover is open
    add_active: Cell<bool>,
    menu: ContextMenu,
    /// the preset the open menu is about
    menu_target: Option<usize>,
    /// what each entry of the open menu does
    menu_actions: Vec<MenuChoice>,
}

impl PresetColumn {
    pub(super) fn build(tree: &mut Tree, input: &mut InputManager, flow: NodeId, menu_parent: NodeId, env: &ModSelectEnv) -> PresetColumn {
        let col = build_column_shell(tree, input, flow, "ModPresetColumn", "Personal Presets", orange1());
        // the column is the first of the flow, and narrow while it has no presets
        tree.set_layout_position(col.dim, -1.0);
        tree.set_width(col.node, CONTRACTED_WIDTH);
        let p = env.parts.provider;
        // AddPresetButton: a sheared toggle button, `Height = ModSelectPanel.HEIGHT`, text "+" at 30
        let add_root = named(tree, col.items, "AddPresetButton");
        tree.set_relative_size_axes(add_root, Axes::X);
        tree.set_width(add_root, 1.0);
        tree.set_height(add_root, PANEL_HEIGHT);
        tree.set_layout_position(add_root, 1.0e9);
        tree.set_input(add_root, InputProps { handle_positional_input: true, ..InputProps::DEFAULT });
        let body = tree.add(add_root, Kind::Container);
        tree.set_relative_size_axes(body, Axes::BOTH);
        tree.set_width(body, 1.0);
        tree.set_height(body, 1.0);
        tree.set_masking(body, true);
        tree.set_corner_radius(body, PANEL_CORNER_RADIUS);
        let add_background = fill_box(tree, body);
        tree.set_colour(add_background, ColourInfo::from_color4(p.background3()));
        let add_text = text(tree, body, "+", font(Typeface::Torus, 30.0, FontWeight::SemiBold));
        tree.set_anchor(add_text, Anchor::CENTRE);
        tree.set_origin(add_text, Anchor::CENTRE);
        tree.set_shear(add_text, v2(-SHEAR, 0.0));
        let add_input = Rc::new(PanelInput::default());
        {
            let st = add_input.clone();
            input.set_handler(
                add_root,
                Box::new(move |_tree, _ctx, ev| match &ev.kind {
                    EventKind::Hover => {
                        st.hovered.set(true);
                        false
                    }
                    EventKind::HoverLost => {
                        st.hovered.set(false);
                        false
                    }
                    EventKind::Click { button: MouseButton::Left, .. } => {
                        st.clicked.set(true);
                        true
                    }
                    _ => false,
                }),
            );
        }
        // the context menu of the panels
        let m = build_menu(tree, menu_parent, "OsuContextMenu", "ItemsFlow", Color4::new(0x22 as f32 / 255.0, 0x30 as f32 / 255.0, 0x34 as f32 / 255.0, 1.0), 5.0, true);
        tree.set_alpha(m.menu, 0.0);
        tree.set_padding(m.items, MarginPadding { top: 4.0, bottom: 4.0, ..MarginPadding::ZERO });
        let menu = ContextMenu::new(tree, input, m);
        PresetColumn { col, parts: env.parts.clone(), entries: Vec::new(), presets: Vec::new(), add_root, add_background, add_text, add_input, add_enabled: Cell::new(None), add_active: Cell::new(false), menu, menu_target: None, menu_actions: Vec::new() }
    }

    /// The add button (the popover's target).
    pub(super) fn add_node(&self) -> NodeId {
        self.add_root
    }

    /// A panel's root node (the edit popover's target).
    pub(super) fn panel_node(&self, index: usize) -> Option<NodeId> {
        self.entries.get(index).map(|e| e.panel.root)
    }

    /// `AddPresetButton.UpdateActiveState` colours: `Orange1` / `Orange0` while the popover is open.
    pub(super) fn set_add_active(&self, active: bool) {
        self.add_active.set(active);
    }

    pub(super) fn presets(&self) -> &[ModPreset] {
        &self.presets
    }

    /// lazer: ModPresetPanel.cs ModPresetPanel.getFilterTerms; SearchContainer.matchSubTree.
    pub(super) fn filter(&mut self, tree: &mut Tree, terms: &[&str]) {
        for (entry, preset) in self.entries.iter_mut().zip(&self.presets) {
            let filter = preset.filter_terms();
            let visible = terms.iter().all(|term| filter.iter().any(|value| value.to_lowercase().contains(&term.to_lowercase())));
            entry.panel.set_visible(tree, visible);
        }
    }

    /// `asyncLoadPanels`: the panels for `presets` (best loaded at once here), the column wide when there are any.
    pub(super) fn set_presets(&mut self, tree: &mut Tree, input: &mut InputManager, presets: Vec<ModPreset>) {
        // Drop any command that still points into the outgoing list.
        if self.menu_target.take().is_some() {
            self.menu.take_chosen();
            self.menu.show(tree, input, Vec2::ZERO, &[]);
            self.menu.update(tree);
        }
        for e in self.entries.drain(..) {
            tree.remove(e.panel.root);
        }
        for (i, p) in presets.iter().enumerate() {
            let panel = add_preset_panel(tree, input, self.col.items, &p.name, &p.description, (i < 10).then_some((i + 1) % 10), &self.parts);
            let data: Rc<dyn Any> = Rc::new(p.clone());
            let parts = self.parts.clone();
            let create: osu_ui::tooltip::CreateTooltip = Rc::new(move |tree, parent| Box::new(ModPresetTooltip::build(tree, parent, parts.clone())));
            tree.set_tooltip(panel.root, Some(TooltipProvider::new(move || Some(TooltipContent::Custom { kind: "ModPresetTooltip", data: data.clone(), create: create.clone() }))));
            self.entries.push(Entry { panel });
        }
        let width = if presets.is_empty() { CONTRACTED_WIDTH } else { WIDTH };
        tree.apply_op(self.col.node, Op::ResizeWidthTo { width, duration: 200.0, easing: Easing::OutQuint });
        self.presets = presets;
    }

    /// The preset behind a number key (`toggleKeys`).
    pub(super) fn key_action(&self, index: usize) -> Option<PresetAction> {
        (index < self.presets.len()).then_some(PresetAction::Toggle(index))
    }

    /// One frame: the panels' looks for `selected`, the add button, and the clicks and menu choices since the last frame.
    pub(super) fn update(&mut self, tree: &mut Tree, input: &mut InputManager, selected: &[Mod]) -> Vec<PresetAction> {
        let mut out = Vec::new();
        for (i, e) in self.entries.iter_mut().enumerate() {
            let active = self.presets[i].matches(selected);
            e.panel.update(tree, active, false);
            if e.panel.input.clicked.replace(false) {
                out.push(PresetAction::Toggle(i));
            }
            if let Some(at) = e.panel.input.right_down.take() {
                let own = self.presets[i].source == PresetSource::Own;
                let entries = vec![MenuEntry::new("Edit...", MenuItemType::Highlighted, own), MenuEntry::new("Delete", MenuItemType::Destructive, own)];
                self.menu_actions = vec![MenuChoice::Edit, MenuChoice::Delete];
                self.menu_target = Some(i);
                self.menu.show(tree, input, at, &entries);
            }
        }
        if let Some(chosen) = self.menu.take_chosen()
            && let (Some(action), Some(i)) = (self.menu_actions.get(chosen), self.menu_target)
        {
            match action {
                MenuChoice::Edit => out.push(PresetAction::Edit(i)),
                MenuChoice::Delete => out.push(PresetAction::Delete(i)),
            }
        }
        self.menu.update(tree);
        // AddPresetButton: `Enabled.Value = mods.Any()`
        let enabled = selected.iter().any(|m| m.def.ty != ModType::System);
        if self.add_input.clicked.replace(false) && enabled {
            out.push(PresetAction::Add);
        }
        if self.add_enabled.get() != Some(enabled) {
            self.add_enabled.set(Some(enabled));
            tree.set_alpha(self.add_root, if enabled { 1.0 } else { 0.5 });
        }
        let p = self.parts.provider;
        let active = self.add_active.get();
        // `DarkerColour = Active ? Orange1 : Background3`, `LighterColour = Active ? Orange0 : Background1`, `TextColour = Active ? Background6 : Content1`
        let bg = if active {
            orange1()
        } else if enabled && self.add_input.hovered.get() {
            p.background1()
        } else {
            p.background3()
        };
        tree.set_colour(self.add_background, ColourInfo::from_color4(bg));
        tree.set_colour(self.add_text, ColourInfo::from_color4(if active { p.background6() } else { p.content1() }));
        out
    }
}

/// The selection after a toggle of `preset` (`ModPresetPanel.Toggle`).
pub(super) fn toggled(preset: &ModPreset, selected: &[Mod]) -> Vec<Mod> {
    if preset.matches(selected) {
        mods_after_deselecting(preset, selected)
    } else {
        mods_after_selecting(preset, selected)
    }
}
