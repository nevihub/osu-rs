//! lazer's `FormDropdown<T>` / `FormEnumDropdown<T>` and the small buttons of the settings sections (`SettingsButtonV2`, the toggleable
//! subsection header).
//!
//! lazer: osu.Game/Graphics/UserInterfaceV2/FormDropdown.cs, osu.Game/Overlays/Settings/SettingsButtonV2.cs,
//! osu.Game/Overlays/Settings/Sections/Input/InputSubsection.cs
//!
//! shortcut: the dropdown's menu is a plain list of rows (no search, no keyboard navigation), it closes on a
//! selection or when a click elsewhere takes the focus.

use super::form::*;
use super::model::Choice;
use crate::hover::{add_hover_sounds, HoverSampleSet};
use crate::song_select::filter_control::osu_text_box;
use crate::song_select::ui::*;
use osu_ui::*;
use std::cell::{Cell, RefCell};
use std::rc::Rc;

fn pad(top: f32, right: f32, bottom: f32, left: f32) -> MarginPadding {
    MarginPadding { top, right, bottom, left }
}

pub(super) fn fill(tree: &mut Tree, n: NodeId) {
    tree.set_relative_size_axes(n, Axes::BOTH);
    tree.set_width(n, 1.0);
    tree.set_height(n, 1.0);
}

/// A `FormDropdown` in a `SettingsItemV2`.
pub fn dropdown_item(tree: &mut Tree, input: &mut InputManager, sx: &Sx, parent: NodeId, type_name: &'static str, caption: &str, choice: Rc<Choice>) -> NodeId {
    let (c1, c2, c3) = (choice.clone(), choice.clone(), choice.clone());
    let parts = settings_item(
        tree,
        input,
        sx,
        parent,
        ItemState { is_default: Box::new(move || c1.is_default()), is_disabled: Box::new(move || c3.disabled.get()), set_default: Box::new(move || c2.set_default()), height: 52.0 },
    );
    sx.terms.borrow_mut().push((parts.item, caption.to_lowercase()));
    let root = named(tree, parts.control_holder, type_name);
    tree.set_relative_size_axes(root, Axes::X);
    tree.set_width(root, 1.0);
    tree.set_auto_size_axes(root, Axes::Y);
    let flow = vflow(tree, root);
    let header = named(tree, flow, "FormDropdownHeader");
    tree.set_relative_size_axes(header, Axes::X);
    tree.set_width(header, 1.0);
    tree.set_height(header, 52.0);
    tree.set_masking(header, true);
    // `DropdownHeader.Background` (not shown: the form header draws its own)
    let hidden_bg = tree.add(header, Kind::Box);
    tree.set_alpha(hidden_bg, 0.0);
    let content = tree.add(header, Kind::Container);
    anchor_origin(tree, content, Anchor::CENTRE_LEFT);
    tree.set_relative_size_axes(content, Axes::X);
    tree.set_width(content, 1.0);
    tree.set_auto_size_axes(content, Axes::Y);
    let bg = Rc::new(form_control_background(tree, input, sx, content));
    let padded = tree.add(content, Kind::Container);
    tree.set_relative_size_axes(padded, Axes::X);
    tree.set_width(padded, 1.0);
    tree.set_auto_size_axes(padded, Axes::Y);
    tree.set_padding(padded, pad(9.0, 9.0, 9.0, 9.0));
    let col_flow = tree.add(padded, Kind::FillFlow);
    tree.set_relative_size_axes(col_flow, Axes::X);
    tree.set_width(col_flow, 1.0);
    tree.set_auto_size_axes(col_flow, Axes::Y);
    tree.set_direction(col_flow, FillDirection::Vertical);
    tree.set_spacing(col_flow, v2(0.0, 4.0));
    let cap = form_field_caption(tree, col_flow, caption);
    let value = text(tree, col_flow, &choice.text(), font(Typeface::Torus, 16.0, FontWeight::Regular));
    tree.set_type_name(value, "TruncatingSpriteText");
    tree.set_relative_size_axes(value, Axes::X);
    tree.set_width(value, 1.0);
    tree.set_truncate(value, true);
    let chevron = sprite_icon(tree, padded, sx.glyphs.chevron_down.clone(), 16.0);
    anchor_origin(tree, chevron, Anchor::BOTTOM_RIGHT);
    tree.set_margin(chevron, pad(0.0, 5.0, 0.0, 0.0));
    // FormDropdownSearchBar: always present and invisible
    let search = named(tree, header, "FormDropdownSearchBar");
    fill(tree, search);
    tree.set_alpha(search, 0.0);
    tree.set_always_present(search, true);
    tree.set_padding(search, pad(0.0, 34.0, 9.0, 9.0));
    let tb_root = tree.add(search, Kind::Container);
    let tb = osu_text_box(tree, tb_root, "InnerTextBox", sx.p.background5(), 16.0, font(Typeface::Torus, 16.0, FontWeight::Regular), "type to search", sx.p.foreground1(), false);
    anchor_origin(tree, tb.root, Anchor::BOTTOM_LEFT);
    tree.set_relative_size_axes(tb.root, Axes::X);
    tree.set_width(tb.root, 1.0);
    tree.set_height(tb.root, 16.0);
    tree.set_corner_radius(tb.root, 0.0);
    tree.set_height(tb.text_container, 1.0);
    tree.set_position(tb.text_container, v2(0.0, 0.0));
    // `FormTextBox.InnerTextBox`: a white (unfocused background) box under the invisible search bar
    if let Some(&b) = tree.node(tb.root).children.first() {
        tree.set_colour(b, col(white_a(0.0)));
    }
    let click = named(tree, header, "ClickHandler");
    fill(tree, click);
    // the menu
    let menu = named(tree, flow, "FormDropdownMenu");
    tree.set_relative_size_axes(menu, Axes::X);
    tree.set_width(menu, 1.0);
    tree.set_auto_size_axes(menu, Axes::Y);
    tree.set_masking(menu, true);
    tree.set_corner_radius(menu, 5.0);
    tree.set_margin(menu, pad(4.0, 0.0, 0.0, 0.0));
    tree.set_alpha(menu, 0.0);
    let menu_bg = fill_box(tree, menu);
    tree.set_colour(menu_bg, col(sx.p.background5()));
    let rows_flow = vflow(tree, menu);
    tree.set_padding(rows_flow, pad(4.0, 4.0, 4.0, 4.0));
    let open = choice.menu_open.clone();
    let hovered = Rc::new(Cell::new(false));
    let rows: Rc<RefCell<Vec<NodeId>>> = Rc::default();
    let rebuild = {
        let (rows, open, p) = (rows.clone(), open.clone(), sx.p);
        move |tree: &mut Tree, input: &mut InputManager, choice: &Rc<Choice>| {
            open.set(false);
            tree.set_alpha(menu, 0.0);
            let mut rows = rows.borrow_mut();
            for hl in rows.drain(..) {
                let row = tree.node(hl).parent.expect("dropdown row");
                input.clear_handler(row);
                tree.remove(row);
            }
            for (i, item) in choice.items().iter().enumerate() {
                let row = named(tree, rows_flow, "DropdownMenuItem");
                tree.set_relative_size_axes(row, Axes::X);
                tree.set_width(row, 1.0);
                tree.set_height(row, 32.0);
                tree.set_masking(row, true);
                tree.set_corner_radius(row, 4.0);
                let hl = fill_box(tree, row);
                tree.set_colour(hl, col(p.dark4()));
                tree.set_alpha(hl, 0.0);
                let t = text(tree, row, item, font(Typeface::Torus, 16.0, FontWeight::Regular));
                tree.set_anchor(t, Anchor::CENTRE_LEFT);
                tree.set_origin(t, Anchor::CENTRE_LEFT);
                tree.set_x(t, 9.0);
                tree.set_input(row, InputProps { handle_positional_input: true, ..InputProps::DEFAULT });
                rows.push(hl);
                let (ch, op) = (choice.clone(), open.clone());
                input.set_handler(
                    row,
                    Box::new(move |tree, ctx, ev| match &ev.kind {
                        EventKind::Hover => {
                            tree.set_alpha(hl, 1.0);
                            true
                        }
                        EventKind::HoverLost => {
                            tree.set_alpha(hl, if ch.get() == i { 0.5 } else { 0.0 });
                            false
                        }
                        EventKind::Click { button: MouseButton::Left, .. } => {
                            if ch.set(i) {
                                ctx.report("sample", "UI/select", &[]);
                            }
                            op.set(false);
                            true
                        }
                        _ => false,
                    }),
                );
            }
        }
    };
    rebuild(tree, input, &choice);
    choice.on_items_changed(Box::new(rebuild));
    // header interaction
    tree.set_input(click, InputProps { handle_positional_input: true, ..InputProps::DEFAULT });
    {
        let (op, ch, hv) = (open.clone(), choice.clone(), hovered.clone());
        input.set_handler(
            click,
            Box::new(move |_tree, ctx, ev| match &ev.kind {
                EventKind::Hover => {
                    hv.set(true);
                    true
                }
                EventKind::HoverLost => {
                    hv.set(false);
                    false
                }
                EventKind::Click { button: MouseButton::Left, .. } => {
                    if !ch.disabled.get() {
                        op.set(!op.get());
                        ctx.report("sample", "UI/default-select", &[]);
                    }
                    true
                }
                _ => false,
            }),
        );
    }
    // lazer: the menu stays open while the pointer is anywhere (a hover handled by a row takes the dropdown's own hover away, so a
    // pointer crossing the gap between header and menu would end it). It closes when a click elsewhere takes the focus (Menu.OnFocusLost).
    tree.set_input(root, InputProps { handle_positional_input: true, accepts_focus: true, ..InputProps::DEFAULT });
    {
        let op = open.clone();
        input.set_handler(
            root,
            Box::new(move |_tree, _ctx, ev| {
                if matches!(ev.kind, EventKind::FocusLost { .. }) {
                    op.set(false);
                }
                false
            }),
        );
    }
    let state: Cell<Option<(u64, bool, bool, bool)>> = Cell::new(None);
    let p = sx.p;
    sx.poll(move |tree| {
        let dis = choice.disabled.get();
        let key = (choice.version(), hovered.get(), open.get(), dis);
        if state.get() == Some(key) {
            return;
        }
        let first = state.get().is_none();
        let changed = state.get().is_some_and(|k| k.0 != key.0);
        state.set(Some(key));
        tree.set_text(value, crate::lang::tr_current(&choice.text()));
        tree.set_colour(cap, col(if dis { p.background1() } else { p.content2() }));
        tree.set_colour(value, col(if dis { p.background1() } else { p.content1() }));
        tree.set_colour(chevron, col(if dis { p.background1() } else { p.content1() }));
        bg.set_style(tree, if dis { VisualStyle::Disabled } else if hovered.get() || open.get() { VisualStyle::Hovered } else { VisualStyle::Normal });
        tree.set_alpha(menu, if open.get() { 1.0 } else { 0.0 });
        if first {
            fin(tree, bg.root);
        }
        if changed {
            bg.flash_on_commit(tree);
        }
        for (i, hl) in rows.borrow().iter().enumerate() {
            tree.set_alpha(*hl, if choice.get() == i { 0.5 } else { 0.0 });
        }
    });
    root
}

/// What a `SettingsButtonV2` is: its height (40 by default, 60 for the key binding button), `DangerousSettingsButtonV2`'s pink and whether
/// it has an action (a button with none is `Enabled = false`: `OsuButton` draws it `Color4.Gray` and plays no sounds).
#[derive(Clone, Copy)]
pub struct ButtonOpts {
    pub height: f32,
    pub dangerous: bool,
    pub enabled: bool,
    /// `RelativeSizeAxes = X` width (1 by default)
    pub width: f32,
    /// replaces the `CONTENT_PADDING` the constructor sets
    pub padding: Option<MarginPadding>,
    /// the class name of a button subclass (`RenameSkinButton`)
    pub type_name: Option<&'static str>,
}

impl ButtonOpts {
    pub const NORMAL: ButtonOpts = ButtonOpts { height: 40.0, dangerous: false, enabled: true, width: 1.0, padding: None, type_name: None };
    pub const DANGEROUS: ButtonOpts = ButtonOpts { height: 40.0, dangerous: true, enabled: true, width: 1.0, padding: None, type_name: None };

    pub fn disabled(self) -> ButtonOpts {
        ButtonOpts { enabled: false, ..self }
    }
}

/// lazer: SettingsButtonV2 ("Configure..." and the like): a 60 high button with the triangles background.
pub fn settings_button(tree: &mut Tree, input: &mut InputManager, sx: &Sx, parent: NodeId, label: &str, on_click: Box<dyn Fn()>) -> NodeId {
    settings_button_ex(tree, input, sx, parent, label, ButtonOpts { height: 60.0, ..ButtonOpts::NORMAL }, on_click)
}

/// lazer: `SettingsPanel.CONTENT_PADDING` container holding a `SettingsNote` (what `InstallationSettings` does): the note's text on a
/// `Dark2` rounded box. `Margin.Top = -ITEM_SPACING_V2` pulls it up to the button above.
pub fn settings_note(tree: &mut Tree, sx: &Sx, parent: NodeId, message: &str) -> NodeId {
    let message = crate::lang::tr_current(message);
    let holder = tree.add(parent, Kind::Container);
    tree.set_relative_size_axes(holder, Axes::X);
    tree.set_width(holder, 1.0);
    tree.set_auto_size_axes(holder, Axes::Y);
    tree.set_padding(holder, content_padding());
    let note = named(tree, holder, "SettingsNote");
    tree.set_relative_size_axes(note, Axes::X);
    tree.set_width(note, 1.0);
    tree.set_auto_size_axes(note, Axes::Y);
    tree.set_margin(note, pad(-4.0, 0.0, 0.0, 0.0));
    let outer = tree.add(note, Kind::Container);
    tree.set_relative_size_axes(outer, Axes::X);
    tree.set_width(outer, 1.0);
    tree.set_auto_size_axes(outer, Axes::Y);
    tree.set_padding(outer, pad(4.0, 0.0, 0.0, 0.0));
    let boxed = tree.add(outer, Kind::Container);
    tree.set_relative_size_axes(boxed, Axes::X);
    tree.set_width(boxed, 1.0);
    tree.set_auto_size_axes(boxed, Axes::Y);
    tree.set_masking(boxed, true);
    tree.set_corner_radius(boxed, 5.0);
    tree.set_corner_exponent(boxed, 2.5);
    let bg = fill_box(tree, boxed);
    tree.set_colour(bg, col(sx.p.dark2()));
    let flow = crate::text::add_osu_text_flow(tree, boxed);
    tree.set_text_flow_auto_size_axes(flow, Axes::Y);
    tree.set_relative_size_axes(flow.outer, Axes::X);
    tree.set_width(flow.outer, 1.0);
    tree.set_padding(flow.outer, pad(8.0, 8.0, 8.0, 8.0));
    tree.set_colour(flow.outer, col(sx.p.content2()));
    crate::text::osu_text_flow_add_text(tree, flow, message, &style_caption1(), Some(FontWeight::SemiBold));
    holder
}

/// `SettingsButtonV2` / `DangerousSettingsButtonV2` with the given options.
pub fn settings_button_ex(tree: &mut Tree, input: &mut InputManager, sx: &Sx, parent: NodeId, label: &str, opts: ButtonOpts, on_click: Box<dyn Fn()>) -> NodeId {
    let root = named(tree, parent, opts.type_name.unwrap_or(if opts.dangerous { "DangerousSettingsButtonV2" } else { "SettingsButtonV2" }));
    tree.set_relative_size_axes(root, Axes::X);
    tree.set_width(root, opts.width);
    tree.set_height(root, opts.height);
    tree.set_padding(root, opts.padding.unwrap_or_else(content_padding));
    if !opts.enabled {
        // lazer: OsuButton `Colour = Enabled.Value ? Color4.White : Color4.Gray`
        tree.set_colour(root, col(Color4::new(0.501_960_8, 0.501_960_8, 0.501_960_8, 1.0)));
    }
    let c = tree.add(root, Kind::Container);
    anchor_origin(tree, c, Anchor::CENTRE);
    fill(tree, c);
    tree.set_masking(c, true);
    tree.set_corner_radius(c, 5.0);
    tree.set_corner_exponent(c, 2.5);
    // `SettingsButtonV2`: `Colour3`, the triangles a fifth lighter at the top; `DangerousSettingsButtonV2`: `Pink3`
    let colour = if opts.dangerous { Color4::new(0.8, 0.2, 0.470_588_25, 1.0) } else { crate::song_select::theme::from_hsl(sx.p.hue as f32 / 360.0, 0.6, 0.5, 1.0) };
    let base = colour;
    let b = tree.add(c, Kind::Box);
    anchor_origin(tree, b, Anchor::CENTRE);
    tree.set_relative_size_axes(b, Axes::BOTH);
    tree.set_size(b, v2(1.0, 1.0));
    tree.set_colour(b, col(base));
    let tri = tree.add(c, Kind::Triangles);
    tree.set_type_name(tri, "TrianglesV2");
    tree.set_relative_size_axes(tri, Axes::BOTH);
    tree.set_triangles_rng(tri, Box::new(crate::rng::next_single));
    tree.set_colour(tri, gradient_v(crate::player_loader::widgets::lighten(base, 0.2), base));
    let t = text(tree, c, label, font(Typeface::Torus, 16.0, FontWeight::Bold));
    anchor_origin(tree, t, Anchor::CENTRE);
    add_hover_sounds(tree, input, root, HoverSampleSet::Button, true, sx.playback.clone(), Rc::new(Cell::new(opts.enabled)));
    tree.set_input(root, InputProps { handle_positional_input: true, ..InputProps::DEFAULT });
    let on_click = Rc::new(on_click);
    let enabled = opts.enabled;
    input.set_handler(
        root,
        Box::new(move |tree, _ctx, ev| match &ev.kind {
            EventKind::Hover => {
                tree.apply_op(b, Op::FadeColour { colour: col(crate::player_loader::widgets::lighten(base, 0.1)), duration: 200.0, easing: Easing::OutQuint });
                true
            }
            EventKind::HoverLost => {
                tree.apply_op(b, Op::FadeColour { colour: col(base), duration: 200.0, easing: Easing::OutQuint });
                false
            }
            EventKind::Click { button: MouseButton::Left, .. } => {
                if enabled {
                    on_click();
                }
                true
            }
            _ => false,
        }),
    );
    root
}
