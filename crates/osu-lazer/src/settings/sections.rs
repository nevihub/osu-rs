//! The sections of the settings overlay and their subsections, with the controls that read and write osu-rs's real settings.
//!
//! lazer: osu.Game/Overlays/Settings/SettingsSection.cs, SettingsSubsection.cs, Sections/{General,Skin,Input,Gameplay,Audio,Graphics}Section.cs
//! and their subsections. The class names the nodes carry are the oracle's (`tools/lazer-oracle/UiSettingsPanel.cs`), which builds the same
//! subset from lazer's own classes.
//!
//! Left out (nothing in osu-rs to read or write): the User Interface section, Maintenance, Online, the language list (one language: shown
//! disabled), skin rename / export / delete / editor, the HUD, beatmap, mod, layout and renderer details that have no setting here.

use super::dropdown::{dropdown_item, settings_button};
use super::form::*;
use super::model::SettingsModel;
use crate::hover::{add_hover_sounds, HoverSampleSet};
use crate::song_select::ui::*;
use osu_ui::*;
use std::cell::Cell;
use std::rc::Rc;

fn pad(top: f32, right: f32, bottom: f32, left: f32) -> MarginPadding {
    MarginPadding { top, right, bottom, left }
}

/// A vertical `FillFlowContainer` subclass: relative width, auto height.
fn flow_named(tree: &mut Tree, parent: NodeId, type_name: &'static str) -> NodeId {
    let f = vflow(tree, parent);
    tree.set_type_name(f, type_name);
    f
}

/// One section of the panel: the node that is scrolled to, the dim over it, the flow that holds its subsections.
pub struct Section {
    pub root: NodeId,
    pub dim: NodeId,
    pub flow: NodeId,
    pub title: &'static str,
    pub icon: Option<Texture>,
    /// the node of the subsections' headers and items (for the search filter): subsections, in order
    pub subsections: Vec<NodeId>,
    pub header_terms: Vec<String>,
}

/// lazer: SettingsSection (the separator, the padded column with the header and the flow, the dim box).
pub fn section(tree: &mut Tree, sx: &Sx, parent: NodeId, type_name: &'static str, title: &'static str, icon: Option<Texture>) -> Section {
    let root = named(tree, parent, type_name);
    tree.set_relative_size_axes(root, Axes::X);
    tree.set_width(root, 1.0);
    tree.set_auto_size_axes(root, Axes::Y);
    let sep = tree.add(root, Kind::Box);
    tree.set_relative_size_axes(sep, Axes::X);
    tree.set_width(sep, 1.0);
    tree.set_height(sep, 2.0);
    tree.set_colour(sep, col(sx.p.background6()));
    let outer = tree.add(root, Kind::Container);
    tree.set_relative_size_axes(outer, Axes::X);
    tree.set_width(outer, 1.0);
    tree.set_auto_size_axes(outer, Axes::Y);
    tree.set_padding(outer, pad(2.0, 0.0, 0.0, 0.0));
    let inner = tree.add(outer, Kind::Container);
    tree.set_relative_size_axes(inner, Axes::X);
    tree.set_width(inner, 1.0);
    tree.set_auto_size_axes(inner, Axes::Y);
    tree.set_padding(inner, pad(24.0, 0.0, 40.0, 0.0));
    let t = text(tree, inner, title, font(Typeface::TorusAlternate, 30.0, FontWeight::Regular));
    tree.set_margin(t, content_padding());
    let flow = vflow(tree, inner);
    tree.set_margin(flow, pad(36.0, 0.0, 0.0, 0.0));
    tree.set_spacing(flow, v2(0.0, 4.0));
    let dim = fill_box(tree, outer);
    tree.set_colour(dim, col(sx.p.background5()));
    tree.set_alpha(dim, 0.8);
    Section { root, dim, flow, title, icon, subsections: Vec::new(), header_terms: vec![title.to_lowercase()] }
}

/// lazer: SettingsSubsection: the header text and the flow of the items. Returns (subsection node, items flow).
pub fn subsection(tree: &mut Tree, sx: &Sx, parent: NodeId, type_name: &'static str, header: &str) -> (NodeId, NodeId) {
    let root = flow_named(tree, parent, type_name);
    let t = text(tree, root, header, font(Typeface::Torus, 20.0, FontWeight::Regular));
    tree.set_margin(t, pad(11.5, 5.0, 11.5, 5.0));
    tree.set_padding(t, content_padding());
    let holder = tree.add(root, Kind::Container);
    tree.set_relative_size_axes(holder, Axes::X);
    tree.set_width(holder, 1.0);
    tree.set_auto_size_axes(holder, Axes::Y);
    tree.set_margin(holder, pad(4.0, 0.0, 0.0, 0.0));
    let flow = vflow(tree, holder);
    tree.set_spacing(flow, v2(0.0, 4.0));
    let _ = sx;
    (root, flow)
}

/// What the sections need from the host.
pub struct SectionCtx<'a> {
    pub model: &'a Rc<SettingsModel>,
    /// osu-rs's own settings with no lazer counterpart (presentation, controls, player loader, exclusive audio)
    pub app_extras: bool,
    /// opens the key binding sub-panel
    pub open_keys: Rc<dyn Fn()>,
}

/// Builds the sections into `parent` (the `SearchContainer`) in lazer's order.
pub fn build_sections(tree: &mut Tree, input: &mut InputManager, sx: &Sx, parent: NodeId, c: &SectionCtx) -> Vec<Section> {
    let m = c.model;
    let g = sx.glyphs.clone();
    let mut out = Vec::new();

    // General
    {
        let mut s = section(tree, sx, parent, "OracleGeneralSection", "General", g.cog.clone());
        let (sub, flow) = subsection(tree, sx, s.flow, "OracleLanguageSettings", "Language");
        s.subsections.push(sub);
        dropdown_item(tree, input, sx, flow, "FormEnumDropdown", "Language", m.language.clone());
        if c.app_extras {
            let (sub, flow) = subsection(tree, sx, s.flow, "OsuRsPresentationSettings", "osu-rs");
            s.subsections.push(sub);
            dropdown_item(tree, input, sx, flow, "FormDropdown", "Presentation", m.presentation.clone());
            dropdown_item(tree, input, sx, flow, "FormDropdown", "Controls", m.controls.clone());
        }
        out.push(s);
    }
    // Skin
    {
        let mut s = section(tree, sx, parent, "OracleSkinSection", "Skin", g.paint_brush.clone());
        let group = flow_named(tree, s.flow, "SettingsFilterableGroup");
        tree.set_spacing(group, v2(0.0, 4.0));
        s.subsections.push(group);
        dropdown_item(tree, input, sx, group, "FormDropdown", "Current skin", m.skin.clone());
        out.push(s);
    }
    // Input
    {
        let mut s = section(tree, sx, parent, "OracleInputSection", "Input", g.keyboard.clone());
        let (sub, flow) = subsection(tree, sx, s.flow, "BindingSettings", "Shortcuts and gameplay bindings");
        s.subsections.push(sub);
        let open = c.open_keys.clone();
        settings_button(tree, input, sx, flow, "Configure...", Box::new(move || open()));
        s.header_terms.push("shortcuts and gameplay bindings".into());
        s.header_terms.push("keybindings".into());
        // InputSubsection (mouse): the toggleable header and the items; osu-rs has one mouse, so the header shows the switch disabled
        let mouse = flow_named(tree, s.flow, "OracleMouseSettings");
        s.subsections.push(mouse);
        let head = named(tree, mouse, "ToggleableHeader");
        tree.set_relative_size_axes(head, Axes::X);
        tree.set_width(head, 1.0);
        tree.set_height(head, 41.0);
        tree.set_padding(head, content_padding());
        let sw = Switch::new(tree, sx, head, false);
        anchor_origin(tree, sw.root, Anchor::CENTRE_LEFT);
        tree.set_size(sw.root, v2(15.0, 22.0));
        sw.update_state(tree, false, false, true, true);
        sw.set_fixed_colours(tree, Color4::new(0.357_142_84, 0.259_740_23, 0.649_350_65, 1.0));
        let ht = text(tree, head, "Device: Mouse", font(Typeface::Torus, 18.0, FontWeight::SemiBold));
        // shortcut: the text sits 12 below the header's top where lazer's `ToggleableHeader` puts it (its own layout is not ported)
        tree.set_position(ht, v2(18.0, 11.0));
        add_hover_sounds(tree, input, head, HoverSampleSet::Default, false, sx.playback.clone(), Rc::new(Cell::new(true)));
        let holder = tree.add(mouse, Kind::Container);
        tree.set_relative_size_axes(holder, Axes::X);
        tree.set_width(holder, 1.0);
        tree.set_auto_size_axes(holder, Axes::Y);
        tree.set_margin(holder, pad(4.0, 0.0, 0.0, 0.0));
        let items = vflow(tree, holder);
        tree.set_masking(items, true);
        tree.set_spacing(items, v2(0.0, 4.0));
        check_box_item(tree, input, sx, items, "High precision mouse", m.raw_input.clone());
        check_box_item(tree, input, sx, items, "Disable clicks during gameplay", m.disable_buttons.clone());
        out.push(s);
    }
    // Gameplay
    {
        let mut s = section(tree, sx, parent, "OracleGameplaySection", "Gameplay", g.gamepad.clone());
        let (sub, flow) = subsection(tree, sx, s.flow, "OracleGameplayGeneral", "General");
        s.subsections.push(sub);
        check_box_item(tree, input, sx, flow, "Hit lighting", m.hit_lighting.clone());
        if c.app_extras {
            check_box_item(tree, input, sx, flow, "Show player loader", m.show_loader.clone());
        }
        let (sub, flow) = subsection(tree, sx, s.flow, "OracleGameplayBackground", "Background");
        s.subsections.push(sub);
        slider_item(tree, input, sx, flow, "Background dim", m.dim.clone(), SliderLabel::percent());
        check_box_item(tree, input, sx, flow, "Lighten playfield during breaks", m.lighten.clone());
        let (sub, flow) = subsection(tree, sx, s.flow, "OracleGameplayInput", "Input");
        s.subsections.push(sub);
        slider_item(tree, input, sx, flow, "Gameplay cursor size", m.cursor_size.clone(), SliderLabel::with_unit("x", 2));
        out.push(s);
    }
    // Audio
    {
        let mut s = section(tree, sx, parent, "OracleAudioSection", "Audio", g.volume_up.clone());
        let (sub, flow) = subsection(tree, sx, s.flow, "OracleVolumeSettings", "Volume");
        s.subsections.push(sub);
        slider_item(tree, input, sx, flow, "Master", m.master.clone(), SliderLabel::percent());
        slider_item(tree, input, sx, flow, "Music", m.music.clone(), SliderLabel::percent());
        slider_item(tree, input, sx, flow, "Effect", m.effects.clone(), SliderLabel::percent());
        let (sub, flow) = subsection(tree, sx, s.flow, "OracleOffsetSettings", "Offset Adjustment");
        s.subsections.push(sub);
        slider_item(tree, input, sx, flow, "Audio offset", m.offset.clone(), SliderLabel::with_unit(" ms", 0));
        if c.app_extras {
            let (sub, flow) = subsection(tree, sx, s.flow, "OsuRsDeviceSettings", "Device");
            s.subsections.push(sub);
            check_box_item(tree, input, sx, flow, "Exclusive audio mode", m.exclusive_audio.clone());
        }
        out.push(s);
    }
    // Graphics
    {
        let mut s = section(tree, sx, parent, "OracleGraphicsSection", "Graphics", g.desktop.clone());
        let (sub, flow) = subsection(tree, sx, s.flow, "OracleLayoutSettings", "Layout");
        s.subsections.push(sub);
        dropdown_item(tree, input, sx, flow, "FormDropdown", "Screen mode", m.window_mode.clone());
        let (sub, flow) = subsection(tree, sx, s.flow, "OracleRendererSettings", "Renderer");
        s.subsections.push(sub);
        dropdown_item(tree, input, sx, flow, "FormEnumDropdown", "Frame limiter", m.frame_limit.clone());
        out.push(s);
    }
    out
}
