//! lazer's `FormDropdown<T>` / `FormEnumDropdown<T>` and the small buttons of the settings sections (`SettingsButtonV2`, the toggleable
//! subsection header).
//!
//! lazer: osu.Game/Graphics/UserInterfaceV2/FormDropdown.cs, osu.Game/Overlays/Settings/SettingsButtonV2.cs,
//! osu.Game/Overlays/Settings/Sections/Input/InputSubsection.cs
//!
//! shortcut: the dropdown's menu is a plain list of rows (no search, no keyboard navigation), built once with the dropdown; it closes when
//! the pointer leaves the dropdown.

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

fn fill(tree: &mut Tree, n: NodeId) {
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
    let open = Rc::new(Cell::new(false));
    let hovered = Rc::new(Cell::new(false));
    let rows: Rc<RefCell<Vec<NodeId>>> = Rc::default();
    for (i, item) in choice.items().iter().enumerate() {
        let row = named(tree, rows_flow, "DropdownMenuItem");
        tree.set_relative_size_axes(row, Axes::X);
        tree.set_width(row, 1.0);
        tree.set_height(row, 32.0);
        tree.set_masking(row, true);
        tree.set_corner_radius(row, 4.0);
        let hl = fill_box(tree, row);
        tree.set_colour(hl, col(sx.p.dark4()));
        tree.set_alpha(hl, 0.0);
        let t = text(tree, row, item, font(Typeface::Torus, 16.0, FontWeight::Regular));
        tree.set_anchor(t, Anchor::CENTRE_LEFT);
        tree.set_origin(t, Anchor::CENTRE_LEFT);
        tree.set_x(t, 9.0);
        tree.set_input(row, InputProps { handle_positional_input: true, ..InputProps::DEFAULT });
        rows.borrow_mut().push(hl);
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
    tree.set_input(root, InputProps { handle_positional_input: true, ..InputProps::DEFAULT });
    {
        let op = open.clone();
        input.set_handler(
            root,
            Box::new(move |_tree, _ctx, ev| {
                if matches!(ev.kind, EventKind::HoverLost) {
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
        tree.set_text(value, &choice.text());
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

/// lazer: SettingsButtonV2 ("Configure..." and the like): a 60 high button with the triangles background.
pub fn settings_button(tree: &mut Tree, input: &mut InputManager, sx: &Sx, parent: NodeId, label: &str, on_click: Box<dyn Fn()>) -> NodeId {
    let root = named(tree, parent, "SettingsButtonV2");
    tree.set_relative_size_axes(root, Axes::X);
    tree.set_width(root, 1.0);
    tree.set_height(root, 60.0);
    tree.set_padding(root, content_padding());
    let c = tree.add(root, Kind::Container);
    anchor_origin(tree, c, Anchor::CENTRE);
    fill(tree, c);
    tree.set_masking(c, true);
    tree.set_corner_radius(c, 5.0);
    tree.set_corner_exponent(c, 2.5);
    // `SettingsButtonV2`: `Colour3`, the triangles a fifth lighter at the top
    let colour = crate::song_select::theme::from_hsl(sx.p.hue as f32 / 360.0, 0.6, 0.5, 1.0);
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
    add_hover_sounds(tree, input, root, HoverSampleSet::Button, true, sx.playback.clone(), Rc::new(Cell::new(true)));
    tree.set_input(root, InputProps { handle_positional_input: true, ..InputProps::DEFAULT });
    let on_click = Rc::new(on_click);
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
                on_click();
                true
            }
            _ => false,
        }),
    );
    root
}
