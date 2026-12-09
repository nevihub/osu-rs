//! lazer's menu shell: `Menu` (the contents container, its background, the scroll container with the items flow and the scroll bar, the sub menu
//! container) as `OsuContextMenu` and the dropdown menus build it.
//!
//! lazer: osu.Game/Graphics/UserInterface/OsuMenu.cs, osu-framework Graphics/UserInterface/Menu.cs, osu.Game/Graphics/Containers/OsuScrollContainer.cs

use super::screen::Env;
use super::ui::{fill_box, named};
use osu_ui::*;

/// Pieces of a built menu that the owner fills and sizes.
#[derive(Clone, Copy)]
pub struct MenuParts {
    pub menu: NodeId,
    /// the "Our contents" container (`MaskingContainer`)
    pub contents: NodeId,
    pub background: NodeId,
    pub scroll: NodeId,
    /// the scroll container's content (`Container`, rel X, autosize Y)
    pub scroll_content: NodeId,
    /// the items flow (`ItemsContainer`)
    pub items: NodeId,
    pub scrollbar: NodeId,
    /// the "Sub menu container": where `Menu.openSubmenuFor` puts the sub menu
    pub submenu_container: NodeId,
}

/// `OsuScrollContainer` with its scroll bar. lazer: OsuScrollContainer, osu-framework ScrollContainer (vertical).
pub fn osu_scroll_container(tree: &mut Tree, parent: NodeId) -> (NodeId, NodeId, NodeId) {
    let scroll = named(tree, parent, "OsuScrollContainer");
    tree.set_relative_size_axes(scroll, Axes::BOTH);
    let content = tree.add(scroll, Kind::Container);
    tree.set_relative_size_axes(content, Axes::X);
    tree.set_auto_size_axes(content, Axes::Y);
    // OsuScrollbar: Size = 10 (ScrollbarWidth), TopRight, colour #888, additive
    let bar = named(tree, scroll, "OsuScrollbar");
    tree.set_relative_size_axes(bar, Axes::Y);
    tree.set_anchor(bar, Anchor::TOP_RIGHT);
    tree.set_origin(bar, Anchor::TOP_RIGHT);
    tree.set_size(bar, v2(10.0, 10.0));
    // OsuScrollbar: Margin = new MarginPadding { Left = 3, Right = 3 } (vertical)
    tree.set_margin(bar, MarginPadding { left: 3.0, right: 3.0, ..MarginPadding::default() });
    tree.set_masking(bar, true);
    tree.set_corner_radius(bar, 5.0);
    let g = 0x88 as f32 / 255.0;
    tree.set_colour(bar, ColourInfo::from_color4(Color4::new(g, g, g, 1.0)));
    tree.set_blending(bar, BlendingParameters::ADDITIVE);
    let _b = fill_box(tree, bar);
    (scroll, content, bar)
}

/// A `Menu` with the shape the oracle shows for lazer's menus: contents (masking, `corner_radius`, shadow), background box, scroll container,
/// sub menu container.
pub fn build_menu(tree: &mut Tree, parent: NodeId, type_name: &'static str, flow_type: &'static str, bg: Color4, corner_radius: f32, shadow: bool) -> MenuParts {
    let menu = named(tree, parent, type_name);
    let contents = tree.add(menu, Kind::Container);
    tree.set_name(contents, "Our contents");
    tree.set_relative_size_axes(contents, Axes::BOTH);
    tree.set_masking(contents, true);
    tree.set_corner_radius(contents, corner_radius);
    if shadow {
        tree.set_edge_effect(contents, EdgeEffect { kind: EdgeEffectType::Shadow, radius: 4.0, roundness: 0.0, offset: v2(0.0, 0.0), colour: Color4::new(0.0, 0.0, 0.0, 0.1), hollow: false });
    }
    let background = fill_box(tree, contents);
    tree.set_colour(background, ColourInfo::from_color4(bg));
    let (scroll, scroll_content, scrollbar) = osu_scroll_container(tree, contents);
    // the scroll bar of a menu whose content fits is hidden
    tree.set_alpha(scrollbar, 0.0);
    let items = tree.add(scroll_content, Kind::FillFlow);
    tree.set_type_name(items, flow_type);
    tree.set_relative_size_axes(items, Axes::X);
    tree.set_auto_size_axes(items, Axes::Y);
    tree.set_direction(items, FillDirection::Vertical);
    let sub = tree.add(menu, Kind::Container);
    tree.set_name(sub, "Sub menu container");
    // lazer: Menu's `submenuContainer = new Container<Menu> { AutoSizeAxes = Axes.Both }`
    tree.set_auto_size_axes(sub, Axes::BOTH);
    MenuParts { menu, contents, background, scroll, scroll_content, items, scrollbar, submenu_container: sub }
}

/// `OsuContextMenu` as `OsuContextMenuContainer` adds it: hidden, no items.
/// lazer: osu.Game/Graphics/UserInterface/OsuContextMenu.cs
///
/// `hidden`: the menu has run its first update (it faded out); one that sits under a hidden parent has not and keeps alpha 1.
pub fn context_menu(tree: &mut Tree, parent: NodeId, _env: &Env, hidden: bool) -> MenuParts {
    context_menu_shape(tree, parent, hidden)
}

/// `new OsuContextMenu(...)` without the environment (`OsuContextMenu.CreateSubMenu` builds one inside the menu).
pub fn context_menu_shape(tree: &mut Tree, parent: NodeId, hidden: bool) -> MenuParts {
    let m = build_menu(tree, parent, "OsuContextMenu", "ItemsFlow", Color4::new(0x22 as f32 / 255.0, 0x30 as f32 / 255.0, 0x34 as f32 / 255.0, 1.0), 5.0, true);
    if hidden {
        tree.set_alpha(m.menu, 0.0);
    }
    tree.set_padding(m.items, MarginPadding { top: 4.0, bottom: 4.0, ..MarginPadding::default() });
    // The flow and its scroll content are the padding high after the menu loaded; a menu that no update reaches never recomputes them.
    // shortcut: fixed heights instead of the auto size, when the menu has items it lays out as usual
    for n in [m.items, m.scroll_content] {
        tree.set_auto_size_axes(n, Axes::NONE);
        tree.set_height(n, 8.0);
    }
    m
}
