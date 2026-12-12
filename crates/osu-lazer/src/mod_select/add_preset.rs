//! `AddPresetPopover` and `EditPresetPopover`: the popovers for adding and editing a mod preset.
//!
//! lazer: osu.Game/Overlays/Mods/AddPresetPopover.cs, EditPresetPopover.cs, AddPresetButton.cs,
//! osu.Game/Graphics/UserInterfaceV2/LabelledTextBox.cs, LabelledDrawable.cs (the layout of a labelled box),
//! OsuTextBox.cs (through `text_box_view`), osu.Game/Graphics/UserInterface/ShearedButton.cs
//!
//! The name box has the focus when the popover opens (`ChangeFocus(nameTextBox)`), Tab moves between the boxes (`TabbableContentContainer`),
//! the create/save button is disabled while the name is blank (`string.IsNullOrWhiteSpace`), `GlobalAction.Select` (Enter) triggers it, and the
//! popover hides itself after a create/save. Escape hides it (`Popover.OnKeyDown`, through the popover's own handler).
//!
//! STRONG (read from the source, not compared with an oracle tree: the oracle's mod select has no preset column to click).

use super::model::{Mod, ModType};
use super::parts::{orange0, orange1, pad, PartsEnv};
use super::sheared_button::{ShearedButton, ShearedButtonCfg};
use super::preset_tooltip::{add_mod_preset_row, ordered_mods};
use super::presets::ModPreset;
use crate::colour::from_hex;
use crate::popover::Popover;
use crate::report::{Pending, Reporter};
use crate::results::scroll::Scroll;
use crate::song_select::theme::OverlayColourProvider;
use crate::song_select::ui::*;
use crate::text::{add_osu_text_flow, osu_text_flow_add_text};
use crate::text_box_view::{TextBoxCfg, TextBoxView};
use crate::text_edit::{EditKey, KeyMods};
use osu_ui::*;
use std::cell::{Cell, RefCell};
use std::rc::Rc;

/// lazer: `content_width`
const CONTENT_WIDTH: f32 = 300.0;
/// lazer: LabelledDrawable.CORNER_RADIUS
const CORNER_RADIUS: f32 = 15.0;

/// What a key did to the popover.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum PopoverKey {
    /// Not for the popover.
    Ignored,
    /// Taken (moved the focus or edited the text).
    Handled,
    /// Enter with a name: the create button was triggered.
    Create,
    /// Escape.
    Close,
}

struct Field {
    view: Rc<RefCell<TextBoxView>>,
    root: NodeId,
}

/// Shared name + description `LabelledTextBox` pair for `AddPresetPopover` and `EditPresetPopover`.
struct PresetFields {
    fields: [Field; 2],
    focused: Cell<usize>,
    /// frames left before the name box takes the focus (`ScheduleAfterChildren(() => ChangeFocus(nameTextBox))`)
    focus_in: Cell<u8>,
}

/// `AddPresetPopover`'s parts and state.
pub(crate) struct AddPresetUi {
    fields: PresetFields,
    create_btn: ShearedButton,
}

/// `EditPresetPopover`'s parts and state.
pub(crate) struct EditPresetUi {
    fields: PresetFields,
    scroll: RefCell<Scroll>,
    scroll_content: NodeId,
    rows: RefCell<Vec<NodeId>>,
    use_current_btn: ShearedButton,
    save_btn: ShearedButton,
    saveable_mods: RefCell<Vec<Mod>>,
    parts: PartsEnv,
    original: ModPreset,
}

fn col(c: Color4) -> ColourInfo {
    ColourInfo::from_color4(c)
}

fn rel(tree: &mut Tree, n: NodeId, axes: Axes) {
    tree.set_relative_size_axes(n, axes);
    tree.set_width(n, 1.0);
    tree.set_height(n, 1.0);
}

/// lazer: `new LabelledTextBox { Label = ... }` (`padded = false`) under `parent`.
fn labelled_text_box(tree: &mut Tree, input: &mut InputManager, parent: NodeId, label: &str, focus: Rc<dyn Fn(&mut Tree)>, p: OverlayColourProvider) -> Field {
    let root = named(tree, parent, "LabelledTextBox");
    tree.set_relative_size_axes(root, Axes::X);
    tree.set_width(root, 1.0);
    tree.set_auto_size_axes(root, Axes::Y);
    tree.set_anchor(root, Anchor::TOP_CENTRE);
    tree.set_origin(root, Anchor::TOP_CENTRE);
    tree.set_corner_radius(root, CORNER_RADIUS);
    tree.set_masking(root, true);
    // `LabelledDrawable`: `colourProvider?.Background4` (the overlay's provider reaches its popovers)
    let bg = fill_box(tree, root);
    rel(tree, bg, Axes::BOTH);
    tree.set_colour(bg, col(p.background4()));
    let flow = tree.add(root, Kind::FillFlow);
    tree.set_relative_size_axes(flow, Axes::X);
    tree.set_width(flow, 1.0);
    tree.set_auto_size_axes(flow, Axes::Y);
    tree.set_direction(flow, FillDirection::Vertical);
    tree.set_padding(flow, pad(0.0, 0.0, 0.0, 15.0));
    tree.set_spacing(flow, v2(0.0, 12.0));
    let grid = tree.add(flow, Kind::Grid);
    tree.set_relative_size_axes(grid, Axes::X);
    tree.set_width(grid, 1.0);
    tree.set_auto_size_axes(grid, Axes::Y);
    tree.set_grid_dimensions(grid, &[Dimension::AUTO_SIZE], &[Dimension::AUTO_SIZE, Dimension::DISTRIBUTED]);
    // the label cell: `OsuTextFlowContainer` with a bold font, `Padding = (Right 20, Vertical 10)`
    let cell = tree.add_grid_cell(grid, 0, 0, Kind::Container);
    let tf = tree.make_text_flow(cell, "OsuTextFlowContainer");
    tree.set_text_flow_auto_size_axes(tf, Axes::BOTH);
    tree.set_anchor(cell, Anchor::CENTRE_LEFT);
    tree.set_origin(cell, Anchor::CENTRE_LEFT);
    tree.set_padding(cell, pad(10.0, 20.0, 10.0, 0.0));
    osu_text_flow_add_text(tree, tf, label, &OsuFont::default_font(), Some(FontWeight::Bold));
    // the box's container: `Anchor = TopRight, Origin = TopRight, RelativeSizeAxes = X, AutoSizeAxes = Y`
    let holder = tree.add_grid_cell(grid, 0, 1, Kind::Container);
    tree.set_relative_size_axes(holder, Axes::X);
    tree.set_width(holder, 1.0);
    tree.set_auto_size_axes(holder, Axes::Y);
    tree.set_anchor(holder, Anchor::TOP_RIGHT);
    tree.set_origin(holder, Anchor::TOP_RIGHT);
    // OsuTextBox: `Height = 40`, `CornerRadius = LabelledDrawable.CORNER_RADIUS`, `BorderColour = Blue`, `CommitOnFocusLost`
    let boxn = named(tree, holder, "OsuTextBox");
    tree.set_relative_size_axes(boxn, Axes::X);
    tree.set_width(boxn, 1.0);
    tree.set_height(boxn, 40.0);
    tree.set_anchor(boxn, Anchor::CENTRE_RIGHT);
    tree.set_origin(boxn, Anchor::CENTRE_RIGHT);
    tree.set_corner_radius(boxn, CORNER_RADIUS);
    tree.set_masking(boxn, true);
    tree.set_border_colour(boxn, col(p.highlight1()));
    let view = TextBoxView::build(
        tree,
        boxn,
        TextBoxCfg {
            // `FontSize` is `TextContainer.DrawSize.Y`: 20 in a box of 40
            font: font(Typeface::Torus, 20.0, FontWeight::Regular),
            font_size: 20.0,
            // `BackgroundUnfocused = Background5`, `BackgroundFocused = Background4`, `BackgroundCommit = Highlight1`, `selectionColour = Background1`,
            // `Placeholder.Colour = Foreground1`
            background: p.background5(),
            background_focused: p.background4(),
            selection_colour: p.background1(),
            commit_colour: p.highlight1(),
            placeholder_text: String::new(),
            placeholder_font: font(Typeface::Torus, 20.0, FontWeight::Regular),
            placeholder_colour: p.foreground1(),
            placeholder_margin: 2.0,
            placeholder_type: None,
            placeholder_tween: false,
            focused: false,
            text_shear: 0.0,
            caret_start_width: 0.0,
        },
    );
    // `LabelledTextBox.OnFocus`: `ChangeFocus(Component)`; a click on the box focuses it, and the framework mouse
    // handling places the caret / selects by drag and double-click
    tree.set_input(boxn, InputProps { handle_positional_input: true, ..InputProps::DEFAULT });
    let view_shared = Rc::new(RefCell::new(view));
    {
        let view = view_shared.clone();
        input.set_handler(
            boxn,
            Box::new(move |tree, ctx, ev| match &ev.kind {
                EventKind::Click { .. } => {
                    focus(tree);
                    true
                }
                EventKind::MouseDown { button: MouseButton::Left, .. } => {
                    // the box swallows the press (as before), but the caret still follows the click point
                    let shift = ev.keys.iter().any(|k| *k == Key::LSHIFT || *k == Key::RSHIFT);
                    let _handled = view.borrow_mut().mouse_down(tree, ev.mouse_position, shift, ev.time, ctx);
                    true
                }
                EventKind::DragStart { button: MouseButton::Left, down_position } => view.borrow_mut().drag_start(down_position.unwrap_or(ev.mouse_position), ev.mouse_position),
                EventKind::Drag { button: MouseButton::Left, .. } => {
                    view.borrow_mut().drag(tree, ev.mouse_position, ctx);
                    true
                }
                EventKind::DoubleClick { button: MouseButton::Left, .. } => view.borrow_mut().double_click(tree, ev.mouse_position, ev.time, ctx),
                EventKind::MouseUp { button: MouseButton::Left, .. } => {
                    view.borrow_mut().mouse_up();
                    false
                }
                // framework: `TextBox.OnFocusLost` finalizes a composition when the click went elsewhere
                EventKind::FocusLost { .. } => {
                    view.borrow_mut().kill_focus(tree);
                    false
                }
                _ => false,
            }),
        );
    }
    // descriptionText: `OsuTextFlowContainer`, `RelativeSizeAxes = X`, `AutoSizeAxes = Y`, `Padding = (Bottom 10)`, `Alpha = 0`
    let desc = add_osu_text_flow(tree, flow);
    tree.set_relative_size_axes(desc.outer, Axes::X);
    tree.set_width(desc.outer, 1.0);
    tree.set_text_flow_auto_size_axes(desc, Axes::Y);
    tree.set_padding(desc.outer, pad(0.0, 0.0, 10.0, 0.0));
    tree.set_alpha(desc.outer, 0.0);
    tree.set_colour(desc.outer, col(from_hex("ffdd55")));
    Field { view: view_shared, root: boxn }
}

/// lazer: a `ShearedButton { Anchor = TopRight, Origin = TopRight, Width = content_width, Text = ..., DarkerColour, LighterColour, TextColour }`
fn build_sheared_button(tree: &mut Tree, input: &mut InputManager, parent: NodeId, label_text: &str, dark: Color4, light: Color4, parts: &PartsEnv) -> ShearedButton {
    let btn = ShearedButton::build(tree, input, parent, ShearedButtonCfg { type_name: "ShearedButton", text: label_text, text_size: 17.0, sheared: true, click_sounds: true }, parts);
    tree.set_width(btn.root, CONTENT_WIDTH);
    tree.set_anchor(btn.root, Anchor::TOP_RIGHT);
    tree.set_origin(btn.root, Anchor::TOP_RIGHT);
    btn.set_colours(Some(dark), Some(light), Some(parts.provider.background6()));
    btn.first_update_is_final();
    btn
}

impl PresetFields {
    fn build<T: 'static>(tree: &mut Tree, input: &mut InputManager, flow: NodeId, slot: &Rc<RefCell<Option<Rc<T>>>>, get_fields: fn(&T) -> &PresetFields, (initial_name, initial_desc): (&str, &str), p: OverlayColourProvider) -> PresetFields {
        let focus_on = |i: usize| -> Rc<dyn Fn(&mut Tree)> {
            let slot = slot.clone();
            Rc::new(move |tree: &mut Tree| {
                if let Some(ui) = slot.borrow().as_ref() {
                    get_fields(ui).focus(tree, i);
                }
            })
        };
        let name = labelled_text_box(tree, input, flow, "Name", focus_on(0), p);
        let desc = labelled_text_box(tree, input, flow, "Description", focus_on(1), p);
        if !initial_name.is_empty() {
            name.view.borrow_mut().set_text(tree, initial_name, &mut Pending::default());
        }
        if !initial_desc.is_empty() {
            desc.view.borrow_mut().set_text(tree, initial_desc, &mut Pending::default());
        }
        PresetFields { fields: [name, desc], focused: Cell::new(0), focus_in: Cell::new(0) }
    }

    /// `ChangeFocus(box)`: the box that had the focus commits (`CommitOnFocusLost`).
    fn focus(&self, tree: &mut Tree, i: usize) {
        let old = self.focused.get();
        if old != i {
            self.fields[old].view.borrow_mut().kill_focus(tree);
        }
        self.focused.set(i);
        self.fields[i].view.borrow_mut().take_focus(tree);
    }

    fn name(&self) -> String {
        self.fields[0].view.borrow().text().to_string()
    }

    fn description(&self) -> String {
        self.fields[1].view.borrow().text().to_string()
    }

    /// `!string.IsNullOrWhiteSpace(name)`.
    fn can_save(&self) -> bool {
        !self.name().trim().is_empty()
    }

    fn type_text(&self, tree: &mut Tree, s: &str, to: &mut dyn Reporter) {
        self.fields[self.focused.get()].view.borrow_mut().insert(tree, s, to);
    }

    /// One IME event for the focused field.
    fn ime(&self, tree: &mut Tree, event: &ImeEvent, to: &mut dyn Reporter) {
        self.fields[self.focused.get()].view.borrow_mut().ime(tree, event, to);
    }

    /// The IME candidate-window rectangle of the focused field.
    fn ime_rect(&self, tree: &Tree) -> Option<(Vec2, Vec2)> {
        self.fields[self.focused.get()].view.borrow().ime_rect(tree)
    }

    fn key_down(&self, tree: &mut Tree, key: Option<Key>, edit: Option<EditKey>, mods: KeyMods, to: &mut dyn Reporter) -> PopoverKey {
        match key {
            Some(Key::ESCAPE) => return PopoverKey::Close,
            Some(Key::TAB) => {
                // TextBox.OnKeyDown: Tab moves to the next (Shift: the previous) tabbable box; with two boxes both are the other one
                let other = 1 - self.focused.get();
                self.focus(tree, other);
                return PopoverKey::Handled;
            }
            Some(Key::ENTER) => {
                return if self.can_save() { PopoverKey::Create } else { PopoverKey::Handled };
            }
            _ => {}
        }
        if let Some(e) = edit
            && self.fields[self.focused.get()].view.borrow_mut().edit_key(tree, e, mods, to).0
        {
            return PopoverKey::Handled;
        }
        // a text key is the focused box's (the text arrives with `type_text`)
        if key.is_some_and(|k| k.name().len() == 1 || k.name() == "Space" || k.name().starts_with("Number")) {
            return PopoverKey::Handled;
        }
        PopoverKey::Ignored
    }

    fn update(&self, tree: &mut Tree, now: f64) {
        match self.focus_in.get() {
            0 => {}
            1 => {
                self.focus_in.set(0);
                self.focus(tree, 0);
            }
            n => self.focus_in.set(n - 1),
        }
        for f in &self.fields {
            let focused = f.view.borrow().has_focus();
            tree.set_border_thickness(f.root, if focused { 3.0 } else { 0.0 });
            f.view.borrow_mut().update(tree, now);
        }
    }

    fn update_after_children(&self, tree: &mut Tree) {
        for f in &self.fields {
            f.view.borrow_mut().update_after_children(tree);
        }
    }
}

fn build_popover_shell(tree: &mut Tree, parent: NodeId, type_name: &'static str, p: OverlayColourProvider) -> (Popover, NodeId) {
    // OsuPopover: `colourProvider?.Background4 ?? colours.GreySeaFoamDarker`, content padding 20
    let popover = Popover::build(tree, parent, type_name, MarginPadding::all(20.0), p.background4());
    // `Body.BorderThickness = 3; Body.BorderColour = Orange1`
    tree.set_border_thickness(popover.body, 3.0);
    tree.set_border_colour(popover.body, col(from_hex("ffd966")));
    let flow = tree.add(popover.content, Kind::FillFlow);
    tree.set_type_name(flow, "FillFlowContainer");
    tree.set_width(flow, CONTENT_WIDTH);
    tree.set_auto_size_axes(flow, Axes::Y);
    tree.set_direction(flow, FillDirection::Vertical);
    tree.set_spacing(flow, v2(7.0, 7.0));
    (popover, flow)
}

fn build_button_flow(tree: &mut Tree, flow: NodeId) -> NodeId {
    let button_flow = tree.add(flow, Kind::FillFlow);
    tree.set_anchor(button_flow, Anchor::TOP_CENTRE);
    tree.set_origin(button_flow, Anchor::TOP_CENTRE);
    tree.set_auto_size_axes(button_flow, Axes::BOTH);
    tree.set_spacing(button_flow, v2(7.0, 7.0));
    tree.set_direction(button_flow, FillDirection::Vertical);
    button_flow
}

impl AddPresetUi {
    /// `new AddPresetPopover(button)` under `parent` (the container's dismiss layer): the popover and its state.
    pub(super) fn build(tree: &mut Tree, input: &mut InputManager, parent: NodeId, parts: &PartsEnv) -> (Popover, Rc<AddPresetUi>) {
        let (popover, flow) = build_popover_shell(tree, parent, "AddPresetPopover", parts.provider);
        let slot: Rc<RefCell<Option<Rc<AddPresetUi>>>> = Rc::default();
        let fields = PresetFields::build(tree, input, flow, &slot, |u| &u.fields, ("", ""), parts.provider);
        let button_flow = build_button_flow(tree, flow);
        let create_btn = build_sheared_button(tree, input, button_flow, "Add preset", orange1(), orange0(), parts);
        let ui = Rc::new(AddPresetUi { fields, create_btn });
        *slot.borrow_mut() = Some(ui.clone());
        // the owner's `ScheduleAfterChildren(() => ChangeFocus(nameTextBox))`
        // shortcut: two frames after the popover shows (the oracle's first `DisplayAt` lands 4 ms after ours at one), when lazer's order is read
        ui.fields.focus_in.set(2);
        (popover, ui)
    }

    /// The typed name (`nameTextBox.Current.Value`).
    pub(super) fn name(&self) -> String {
        self.fields.name()
    }

    pub(super) fn description(&self) -> String {
        self.fields.description()
    }

    /// `createButton.Enabled.Value`: `!string.IsNullOrWhiteSpace(name)`.
    pub(super) fn can_create(&self) -> bool {
        self.fields.can_save()
    }

    /// A click on the create button since the last call.
    pub(super) fn take_create_click(&self) -> bool {
        self.create_btn.take_click(self.can_create())
    }

    /// `TextBox.OnTextInput` of the focused box.
    pub(super) fn type_text(&self, tree: &mut Tree, s: &str, to: &mut dyn Reporter) {
        self.fields.type_text(tree, s, to);
    }

    /// One IME event for the focused box.
    pub(super) fn ime(&self, tree: &mut Tree, event: &ImeEvent, to: &mut dyn Reporter) {
        self.fields.ime(tree, event, to);
    }

    /// The IME candidate-window rectangle of the focused box.
    pub(super) fn ime_rect(&self, tree: &Tree) -> Option<(Vec2, Vec2)> {
        self.fields.ime_rect(tree)
    }

    /// One key: Tab (`TabbableContentContainer`), Enter (`GlobalAction.Select`: `createButton.TriggerClick()`), Escape, and the text editing keys.
    pub(super) fn key_down(&self, tree: &mut Tree, key: Option<Key>, edit: Option<EditKey>, mods: KeyMods, to: &mut dyn Reporter) -> PopoverKey {
        self.fields.key_down(tree, key, edit, mods, to)
    }

    /// `Update`: the boxes' carets and focus looks, the create button's enabled and hover colours.
    pub(super) fn update(&self, tree: &mut Tree, now: f64) {
        self.fields.update(tree, now);
        self.create_btn.update(tree, self.can_create());
    }

    pub(super) fn update_after_children(&self, tree: &mut Tree) {
        self.fields.update_after_children(tree);
    }
}

impl EditPresetUi {
    /// `new EditPresetPopover(preset)` under `parent`: the popover and its state.
    pub(super) fn build(tree: &mut Tree, input: &mut InputManager, parent: NodeId, preset: ModPreset, parts: &PartsEnv) -> (Popover, Rc<EditPresetUi>) {
        let (popover, flow) = build_popover_shell(tree, parent, "EditPresetPopover", parts.provider);
        let slot: Rc<RefCell<Option<Rc<EditPresetUi>>>> = Rc::default();
        let fields = PresetFields::build(tree, input, flow, &slot, |u| &u.fields, (&preset.name, &preset.description), parts.provider);

        // lazer: Container { RelativeSizeAxes = X, Height = 100, CornerRadius = 10, Masking = true }
        let mods_box = tree.add(flow, Kind::Container);
        tree.set_relative_size_axes(mods_box, Axes::X);
        tree.set_width(mods_box, 1.0);
        tree.set_height(mods_box, 100.0);
        tree.set_corner_radius(mods_box, 10.0);
        tree.set_masking(mods_box, true);
        let bg = fill_box(tree, mods_box);
        tree.set_colour(bg, col(parts.provider.background5()));
        let scroll = Scroll::new(tree, input, mods_box, "OsuScrollContainer", false);
        rel(tree, scroll.root, Axes::BOTH);
        tree.set_padding(scroll.root, MarginPadding::all(7.0));
        let scroll_content = tree.add(scroll.content, Kind::FillFlow);
        tree.set_relative_size_axes(scroll_content, Axes::X);
        tree.set_width(scroll_content, 1.0);
        tree.set_auto_size_axes(scroll_content, Axes::Y);
        tree.set_direction(scroll_content, FillDirection::Vertical);
        tree.set_padding(scroll_content, MarginPadding::all(7.0));
        tree.set_spacing(scroll_content, v2(7.0, 7.0));

        let button_flow = build_button_flow(tree, flow);
        let use_current_btn = build_sheared_button(tree, input, button_flow, "Use current mods", from_hex("66ccff"), from_hex("99ddff"), parts);
        let save_btn = build_sheared_button(tree, input, button_flow, "Save", orange1(), orange0(), parts);

        let saveable_mods = preset.mods.clone();
        let ui = Rc::new(EditPresetUi {
            fields,
            scroll: RefCell::new(scroll),
            scroll_content,
            rows: RefCell::new(Vec::new()),
            use_current_btn,
            save_btn,
            saveable_mods: RefCell::new(saveable_mods),
            parts: parts.clone(),
            original: preset,
        });
        ui.rebuild_rows(tree);
        *slot.borrow_mut() = Some(ui.clone());
        // the owner's `ScheduleAfterChildren(() => ChangeFocus(nameTextBox))` (see the note in `AddPresetUi::build`)
        ui.fields.focus_in.set(2);
        (popover, ui)
    }

    pub(super) fn original(&self) -> &ModPreset {
        &self.original
    }

    pub(super) fn name(&self) -> String {
        self.fields.name()
    }

    pub(super) fn description(&self) -> String {
        self.fields.description()
    }

    pub(super) fn mods(&self) -> Vec<Mod> {
        self.saveable_mods.borrow().clone()
    }

    pub(super) fn can_save(&self) -> bool {
        self.fields.can_save()
    }

    pub(super) fn take_save_click(&self) -> bool {
        self.save_btn.take_click(self.can_save())
    }

    /// `EditPresetPopover.checkSelectedModsDiffersFromSaved`
    fn use_current_enabled(&self, selected: &[Mod]) -> bool {
        if selected.is_empty() {
            return false;
        }
        let current: Vec<&Mod> = selected.iter().filter(|m| m.def.ty != ModType::System).collect();
        let saved = self.saveable_mods.borrow();
        !(saved.len() == current.len() && saved.iter().all(|m| current.contains(&m)))
    }

    fn rebuild_rows(&self, tree: &mut Tree) {
        for r in self.rows.borrow_mut().drain(..) {
            tree.remove(r);
        }
        let saved = self.saveable_mods.borrow();
        let mut rows = self.rows.borrow_mut();
        for m in ordered_mods(&saved) {
            rows.push(add_mod_preset_row(tree, self.scroll_content, m, &self.parts));
        }
    }

    pub(super) fn type_text(&self, tree: &mut Tree, s: &str, to: &mut dyn Reporter) {
        self.fields.type_text(tree, s, to);
    }

    /// One IME event for the focused box.
    pub(super) fn ime(&self, tree: &mut Tree, event: &ImeEvent, to: &mut dyn Reporter) {
        self.fields.ime(tree, event, to);
    }

    /// The IME candidate-window rectangle of the focused box.
    pub(super) fn ime_rect(&self, tree: &Tree) -> Option<(Vec2, Vec2)> {
        self.fields.ime_rect(tree)
    }

    pub(super) fn key_down(&self, tree: &mut Tree, key: Option<Key>, edit: Option<EditKey>, mods: KeyMods, to: &mut dyn Reporter) -> PopoverKey {
        self.fields.key_down(tree, key, edit, mods, to)
    }

    pub(super) fn update(&self, tree: &mut Tree, now: f64, elapsed: f64, selected: &[Mod]) {
        self.fields.update(tree, now);
        let mut use_current_enabled = self.use_current_enabled(selected);
        if self.use_current_btn.take_click(use_current_enabled) {
            // `EditPresetPopover.useCurrentMods`
            let next: Vec<Mod> = selected.iter().filter(|m| m.def.ty != ModType::System).cloned().collect();
            *self.saveable_mods.borrow_mut() = next;
            self.rebuild_rows(tree);
            use_current_enabled = self.use_current_enabled(selected);
        }
        self.use_current_btn.update(tree, use_current_enabled);
        self.save_btn.update(tree, self.can_save());
        self.scroll.borrow_mut().update_after_children(tree, elapsed);
    }

    pub(super) fn update_after_children(&self, tree: &mut Tree) {
        self.fields.update_after_children(tree);
    }
}
