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
use super::sheared_button::{ShearedButton, ShearedButtonCfg};
use crate::song_select::context_menu::{ContextMenu, MenuEntry, MenuItemType};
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
    add_button: ShearedButton,
    /// `AddPresetButton.Active`: its popover is open
    add_active: Cell<bool>,
    menu: ContextMenu,
    /// the preset the open menu is about
    menu_target: Option<usize>,
    /// what each entry of the open menu does
    menu_actions: Vec<MenuChoice>,
}

impl PresetColumn {
    pub(super) fn build(tree: &mut Tree, input: &mut InputManager, flow: NodeId, menu_parts: crate::song_select::menu::MenuParts, env: &ModSelectEnv) -> PresetColumn {
        let col = build_column_shell(tree, input, flow, "ModPresetColumn", "Personal Presets", orange1());
        // the column is the first of the flow, and narrow while it has no presets
        tree.set_layout_position(col.dim, -1.0);
        tree.set_width(col.node, CONTRACTED_WIDTH);
        // AddPresetButton: a `ShearedToggleButton` (`HoverSounds`), `RelativeSizeAxes = X`, `Height = ModSelectPanel.HEIGHT`, text "+" at 30; the shear is
        // applied at a higher level (`ModPresetColumn`)
        let button = ShearedButton::build(tree, input, col.items, ShearedButtonCfg { type_name: "AddPresetButton", text: "+", text_size: 30.0, sheared: false, click_sounds: false }, &env.parts);
        let add_root = button.root;
        tree.set_relative_size_axes(add_root, Axes::X);
        tree.set_width(add_root, 1.0);
        tree.set_height(add_root, PANEL_HEIGHT);
        tree.set_layout_position(add_root, 1.0e9);
        // the context menu of the panels: the overlay's own `OsuContextMenuContainer.Menu`
        let menu = ContextMenu::new(tree, input, menu_parts);
        PresetColumn { col, parts: env.parts.clone(), entries: Vec::new(), presets: Vec::new(), add_root, add_button: button, add_active: Cell::new(false), menu, menu_target: None, menu_actions: Vec::new() }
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
        // (the menu keeps its items, as lazer's does: the oracle's closed menu still holds the last preset's two)
        if self.menu_target.take().is_some() && self.menu.is_open() {
            self.menu.close(tree);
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
        if self.add_button.take_click(enabled) {
            out.push(PresetAction::Add);
        }
        // `UpdateActiveState`: `DarkerColour = Active ? Orange1 : Background3`, `LighterColour = Active ? Orange0 : Background1`, `TextColour = Active ? Background6 : Content1`
        if self.add_active.get() {
            self.add_button.set_colours(Some(orange1()), Some(orange0()), Some(self.parts.provider.background6()));
        } else {
            self.add_button.set_colours(None, None, None);
        }
        self.add_button.update(tree, enabled);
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
