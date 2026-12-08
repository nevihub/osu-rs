//! The sections of the settings overlay and their subsections, with the controls that read and write osu-rs's real settings.
//!
//! lazer: osu.Game/Overlays/Settings/SettingsSection.cs, SettingsSubsection.cs, Sections/{General,Skin,Input,Gameplay,Audio,Graphics}Section.cs
//! and their subsections. The class names the nodes carry are the oracle's (`tools/lazer-oracle/UiSettingsPanel.cs`), which builds the same
//! subset from lazer's own classes.
//!
//! Every control lazer's offline sections show is here. One osu-rs has no feature for is shown disabled (the model's `FLAGS`, `NUMS` and
//! `CHOICES` say which: `available: false`), as lazer draws a bindable that cannot change. Left out: the Online, Account and
//! multiplayer sections, the quick-action subsections of General (the update subsection is there with the app's extras), the `HintText` of every item but "Hit animations" (its icon and tooltip are shown), the hint notes of the mouse and
//! installation items other than the installation one, and the sections of the other rulesets.

use super::dropdown::{dropdown_item, fill, settings_button, settings_button_ex, settings_note, ButtonOpts};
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
    /// `UseSmallerSidebarButton` (the ruleset sections)
    pub small: bool,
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
    Section { root, dim, flow, title, icon, small: false, subsections: Vec::new(), header_terms: vec![title.to_lowercase()] }
}

/// lazer: SettingsSubsection: the header text and the flow of the items. Returns (subsection node, items flow).
pub fn subsection(tree: &mut Tree, sx: &Sx, parent: NodeId, type_name: &'static str, header: &str) -> (NodeId, NodeId) {
    let root = flow_named(tree, parent, type_name);
    if header.is_empty() {
        // lazer: RulesetSettingsSubsection.CreateHeader is `Empty()`
        let e = tree.add(root, Kind::Container);
        tree.set_type_name(e, "EmptyDrawable");
    } else {
        let t = text(tree, root, header, font(Typeface::Torus, 20.0, FontWeight::Regular));
        tree.set_margin(t, pad(11.5, 5.0, 11.5, 5.0));
        tree.set_padding(t, content_padding());
    }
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
    /// the "Open osu! folder" button
    pub open_folder: Rc<dyn Fn()>,
    /// the "Check for updates" button
    pub check_updates: Rc<dyn Fn()>,
    /// the "Browse skins" button (osu-rs extra)
    pub browse_skins: Rc<dyn Fn()>,
    pub clear_downloads: Rc<dyn Fn()>,
}

fn flag(tree: &mut Tree, input: &mut InputManager, sx: &Sx, flow: NodeId, m: &SettingsModel, caption: &str, key: &str) {
    check_box_item(tree, input, sx, flow, caption, m.flag(key));
}

fn num(tree: &mut Tree, input: &mut InputManager, sx: &Sx, flow: NodeId, m: &SettingsModel, (caption, key): (&str, &str), label: SliderLabel) {
    slider_item(tree, input, sx, flow, caption, m.num(key), label);
}

fn choice(tree: &mut Tree, input: &mut InputManager, sx: &Sx, flow: NodeId, m: &SettingsModel, caption: &str, key: &str) {
    dropdown_item(tree, input, sx, flow, "FormEnumDropdown", caption, m.choice(key));
}

/// `SettingsItemV2.Keywords`: more words the search matches the last item built against.
fn keywords(sx: &Sx, words: &[&str]) {
    let mut t = sx.terms.borrow_mut();
    if let Some(last) = t.last_mut() {
        for w in words {
            last.1.push(' ');
            last.1.push_str(&w.to_lowercase());
        }
    }
}

/// A subsection of the section `s`, registered for the search filter. Returns its items' flow.
fn sub(tree: &mut Tree, sx: &Sx, s: &mut Section, type_name: &'static str, header: &str) -> NodeId {
    let (node, flow) = subsection(tree, sx, s.flow, type_name, header);
    s.subsections.push(node);
    flow
}

/// A `SettingsButtonV2` in a maintenance-style subsection (the items flow is a plain flow of buttons spaced 4 apart).
fn button(tree: &mut Tree, input: &mut InputManager, sx: &Sx, flow: NodeId, label: &str, opts: ButtonOpts) {
    settings_button_ex(tree, input, sx, flow, label, opts, Box::new(|| {}));
}

/// lazer: Sections/Input/TabletSettings.cs (an `InputSubsection` for `ITabletHandler`; `OsuGameBase` adds one per handler, after the mouse's).
/// osu-rs has no tablet driver (decided by the user), so the header's switch is off and disabled and every item is drawn disabled at its default.
// shortcut: lazer with no tablet shows `NoTabletMessage` and hides these items (it hides them with the switch off too); osu-rs shows them greyed out on purpose,
// the area selection is only its `Background5` box (it draws nothing else without a tablet, and its text would divide by zero), and the handler is not ported;
// upgrade when a tablet driver exists
fn tablet_subsection(tree: &mut Tree, input: &mut InputManager, sx: &Sx, s: &mut Section, m: &SettingsModel) {
    let sub = flow_named(tree, s.flow, "TabletSettings");
    s.subsections.push(sub);
    // lazer: InputSubsection.ToggleableHeader (toggleable, handler off): the text is `Foreground1` (`IsToggleable && !Current.Value`)
    let head = named(tree, sub, "ToggleableHeader");
    tree.set_relative_size_axes(head, Axes::X);
    tree.set_width(head, 1.0);
    tree.set_height(head, 41.0);
    tree.set_padding(head, content_padding());
    let sw = Switch::new(tree, sx, head, false);
    anchor_origin(tree, sw.root, Anchor::CENTRE_LEFT);
    tree.set_size(sw.root, v2(15.0, 22.0));
    sw.update_state(tree, false, false, true, true);
    tree.set_input(sw.root, InputProps::DEFAULT);
    // lazer: `TabletSettingsStrings.Tablet` ("Tablet") inside `InputSettingsStrings.Device` ("Device: {0}")
    let ht = text(tree, head, "Device: Tablet", font(Typeface::Torus, 18.0, FontWeight::SemiBold));
    tree.set_colour(ht, col(sx.p.foreground1()));
    // shortcut: the text sits 12 below the header's top where lazer's `ToggleableHeader` puts it (its own layout is not ported)
    tree.set_position(ht, v2(18.0, 11.0));
    // lazer: TabletSettings.FilterTerms adds "area"
    s.header_terms.push("area".into());
    let holder = tree.add(sub, Kind::Container);
    tree.set_relative_size_axes(holder, Axes::X);
    tree.set_width(holder, 1.0);
    tree.set_auto_size_axes(holder, Axes::Y);
    tree.set_margin(holder, pad(4.0, 0.0, 0.0, 0.0));
    let items = vflow(tree, holder);
    tree.set_masking(items, true);
    tree.set_spacing(items, v2(0.0, 4.0));
    // lazer: TabletAreaSelection: `RelativeSizeAxes = X, Height = 300`, `Padding = CONTENT_PADDING`, a masked `Background5` box (corner 5, exponent 2.5)
    let area = named(tree, items, "TabletAreaSelection");
    tree.set_relative_size_axes(area, Axes::X);
    tree.set_width(area, 1.0);
    tree.set_height(area, 300.0);
    tree.set_padding(area, content_padding());
    let boxed = tree.add(area, Kind::Container);
    fill(tree, boxed);
    tree.set_masking(boxed, true);
    tree.set_corner_radius(boxed, 5.0);
    tree.set_corner_exponent(boxed, 2.5);
    let bg = fill_box(tree, boxed);
    tree.set_colour(bg, col(sx.p.background5()));
    // lazer: `DangerousSettingsButtonV2` "Reset to full area", `SettingsButtonV2` "Conform to current game aspect ratio"
    button(tree, input, sx, items, "Reset to full area", ButtonOpts::DANGEROUS.disabled());
    button(tree, input, sx, items, "Conform to current game aspect ratio", ButtonOpts::NORMAL.disabled());
    num(tree, input, sx, items, m, ("X Offset", "tablet_offset_x"), SliderLabel::plain(2));
    num(tree, input, sx, items, m, ("Y Offset", "tablet_offset_y"), SliderLabel::plain(2));
    num(tree, input, sx, items, m, ("Rotation", "tablet_rotation"), SliderLabel::plain(0));
    // lazer: RotationPresetButtons: `Height = 50`, `Padding = CONTENT_PADDING`, four `RotationButton`s (0, 90, 180, 270) with 10 between them
    let presets = named(tree, items, "RotationPresetButtons");
    tree.set_relative_size_axes(presets, Axes::X);
    tree.set_width(presets, 1.0);
    tree.set_height(presets, 50.0);
    tree.set_padding(presets, content_padding());
    let row = tree.add(presets, Kind::FillFlow);
    fill(tree, row);
    tree.set_direction(row, FillDirection::Horizontal);
    for i in 0..4 {
        // a grid of four columns with 10 between them: a quarter each, the gaps taken from the sides (7.5 in all per cell)
        let left = 2.5 * i as f32;
        let cell = tree.add(row, Kind::Container);
        tree.set_relative_size_axes(cell, Axes::BOTH);
        tree.set_size(cell, v2(0.25, 1.0));
        tree.set_padding(cell, pad(0.0, 7.5 - left, 0.0, left));
        let b = named(tree, cell, "RotationButton");
        fill(tree, b);
        tree.set_masking(b, true);
        // RoundedButton: `CornerRadius = Height / 2`; the disabled colour of an `OsuButton`
        tree.set_corner_radius(b, 25.0);
        tree.set_colour(b, col(Color4::new(0.501_960_8, 0.501_960_8, 0.501_960_8, 1.0)));
        let bg = fill_box(tree, b);
        tree.set_colour(bg, col(sx.p.background3()));
        let t = text(tree, b, &format!("{}º", i * 90), font(Typeface::Torus, 16.0, FontWeight::Bold));
        anchor_origin(tree, t, Anchor::CENTRE);
    }
    num(tree, input, sx, items, m, ("Aspect Ratio", "tablet_aspect_ratio"), SliderLabel::plain(2));
    flag(tree, input, sx, items, m, "Lock aspect ratio", "tablet_aspect_lock");
    num(tree, input, sx, items, m, ("Width", "tablet_width"), SliderLabel::plain(2));
    num(tree, input, sx, items, m, ("Height", "tablet_height"), SliderLabel::plain(2));
    num(tree, input, sx, items, m, ("Tip pressure for click", "tablet_pressure"), SliderLabel::percent());
}

/// Builds the sections into `parent` (the `SearchContainer`) in lazer's order.
pub fn build_sections(tree: &mut Tree, input: &mut InputManager, sx: &Sx, parent: NodeId, c: &SectionCtx) -> Vec<Section> {
    let m: &SettingsModel = c.model;
    let g = sx.glyphs.clone();
    let mut out = Vec::new();

    // General
    {
        let mut s = section(tree, sx, parent, "OracleGeneralSection", "General", g.general.clone());
        // lazer: QuickActionSettings. Each button leads to something osu-rs has not (the setup wizard, lazer's web pages, the issue tracker, a log export):
        // shown, disabled.
        let flow = sub(tree, sx, &mut s, "QuickActionSettings", "Quick Actions");
        for label in ["Run setup wizard...", "Learn more about lazer", "Report an issue", "Export logs"] {
            settings_button_ex(tree, input, sx, flow, label, ButtonOpts::NORMAL.disabled(), Box::new(|| {}));
        }
        // lazer: LanguageSettings. osu-rs ships English only; the two switches are what `ShowUnicode` and `Prefer24HourTime` change.
        let flow = sub(tree, sx, &mut s, "OracleLanguageSettings", "Language");
        dropdown_item(tree, input, sx, flow, "FormEnumDropdown", "Language", m.language.clone());
        flag(tree, input, sx, flow, m, "Prefer metadata in original language", "show_unicode");
        flag(tree, input, sx, flow, m, "Prefer 24-hour time display", "prefer_24_hour");
        // lazer: UpdateSettings (between the language and the installation): the release stream and the check button. The check box is osu-rs's:
        // it switches the check at start off, and with it off osu-rs makes no web request at all. Only with the app's own extras: the oracle's
        // panel is an offline build with no update manager.
        if c.app_extras {
            let flow = sub(tree, sx, &mut s, "UpdateSettings", "Updates");
            choice(tree, input, sx, flow, m, "Release stream", "release_stream");
            keywords(sx, &["version"]);
            flag(tree, input, sx, flow, m, "Check for updates when osu-rs starts", "check_updates");
            // osu-rs: lazer has no such setting; this row exists only with app_extras, so the oracle compares never see it
            flag(tree, input, sx, flow, m, "Startup tips (osu-rs extra)", "startup_tips");
            let check = c.check_updates.clone();
            settings_button_ex(tree, input, sx, flow, "Check for updates", ButtonOpts::NORMAL, Box::new(move || check()));
        }
        // lazer: InstallationSettings. "Change folder location" would move the library: osu-rs only reads lazer's, so it stays disabled.
        let flow = sub(tree, sx, &mut s, "OracleInstallationSettings", "Installation");
        let open = c.open_folder.clone();
        settings_button_ex(tree, input, sx, flow, "Open osu! folder", ButtonOpts::NORMAL, Box::new(move || open()));
        keywords(sx, &["logs", "files", "access", "directory"]);
        settings_button_ex(tree, input, sx, flow, "Change folder location...", ButtonOpts::DANGEROUS.disabled(), Box::new(|| {}));
        settings_note(tree, sx, flow, "Move your current data to a new folder, or point osu! to backed-up data at an existing location.");
        if c.app_extras {
            let flow = sub(tree, sx, &mut s, "OsuRsPresentationSettings", "osu-rs");
            dropdown_item(tree, input, sx, flow, "FormDropdown", "Presentation", m.presentation.clone());
            dropdown_item(tree, input, sx, flow, "FormDropdown", "Controls", m.controls.clone());
            check_box_item_hint(tree, input, sx, flow, "Stable rules", Some("With Presentation Stable: play with the Classic mod and the Classic score."), m.stable_rules.clone());
            // osu-rs: the beatmap listing. Off (the default): osu-rs makes no network request at all.
            check_box_item_hint(
                tree,
                input,
                sx,
                flow,
                "Online beatmap downloads",
                Some("Lets the beatmap listing search a beatmap mirror and download maps. Off: osu-rs never connects to the internet."),
                m.flag("online_downloads"),
            );
            keywords(sx, &["browse", "download", "mirror", "beatmap listing", "internet", "network"]);
        }
        out.push(s);
    }
    // Skin
    {
        let mut s = section(tree, sx, parent, "OracleSkinSection", "Skin", g.skin.clone());
        let group = flow_named(tree, s.flow, "SettingsFilterableGroup");
        tree.set_spacing(group, v2(0.0, 4.0));
        s.subsections.push(group);
        dropdown_item(tree, input, sx, group, "FormDropdown", "Current skin", m.skin.clone());
        // lazer: SkinSection's rename / export / delete buttons act on the current skin when it is not a protected one; osu-rs reads skins only
        let row = tree.add(group, Kind::FillFlow);
        tree.set_relative_size_axes(row, Axes::X);
        tree.set_auto_size_axes(row, Axes::Y);
        tree.set_direction(row, FillDirection::Horizontal);
        tree.set_padding(row, content_padding());
        let third = 1.0 / 3.0;
        let b = |left: f32, right: f32, name: &'static str, dangerous: bool| ButtonOpts { width: third, padding: Some(pad(0.0, right, 0.0, left)), type_name: Some(name), dangerous, ..ButtonOpts::NORMAL.disabled() };
        settings_button_ex(tree, input, sx, row, "Rename...", b(0.0, 2.5, "RenameSkinButton", false), Box::new(|| {}));
        settings_button_ex(tree, input, sx, row, "Export", b(2.5, 2.5, "ExportSkinButton", false), Box::new(|| {}));
        settings_button_ex(tree, input, sx, row, "Delete", b(2.5, 0.0, "DeleteSkinButton", true), Box::new(|| {}));
        // osu-rs: lazer has no skin listing; both rows exist only with app_extras, so the oracle compares never see them
        if c.app_extras {
            let browse = c.browse_skins.clone();
            settings_button_ex(tree, input, sx, group, "Browse skins", ButtonOpts::NORMAL, Box::new(move || browse()));
            keywords(sx, &["download", "osk", "internet", "listing"]);
            let clear = c.clear_downloads.clone();
            settings_button_ex(tree, input, sx, group, "Clear downloaded skins", ButtonOpts::NORMAL, Box::new(move || clear()));
            keywords(sx, &["download", "osk", "delete", "clean"]);
            flag(tree, input, sx, group, m, "Browse skins inside the game (osu-rs extra)", "skin_browser");
        }
        out.push(s);
    }
    // Input
    {
        let mut s = section(tree, sx, parent, "OracleInputSection", "Input", g.input.clone());
        let flow = sub(tree, sx, &mut s, "BindingSettings", "Shortcuts and gameplay bindings");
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
        keywords(sx, &["raw", "input", "relative", "cursor", "sensitivity", "speed", "velocity"]);
        num(tree, input, sx, items, m, ("Cursor sensitivity", "sensitivity"), SliderLabel::with_unit("x", 2));
        keywords(sx, &["speed", "velocity"]);
        choice(tree, input, sx, items, m, "Confine mouse cursor to window", "confine_mouse");
        flag(tree, input, sx, items, m, "Disable mouse wheel adjusting volume during gameplay", "mouse_disable_wheel");
        check_box_item(tree, input, sx, items, "Disable clicks during gameplay", m.disable_buttons.clone());
        // osu-rs: lazer adds this subsection once per tablet handler; the oracle has none (its tablet state hides every item below), so the oracle compares never see it
        if c.app_extras {
            tablet_subsection(tree, input, sx, &mut s, m);
        }
        out.push(s);
    }
    // User Interface
    {
        let mut s = section(tree, sx, parent, "OracleUserInterfaceSection", "User Interface", g.user_interface.clone());
        let flow = sub(tree, sx, &mut s, "OracleUiGeneral", "General");
        flag(tree, input, sx, flow, m, "Rotate cursor when dragging", "cursor_rotation");
        keywords(sx, &["spin"]);
        num(tree, input, sx, flow, m, ("Menu cursor size", "menu_cursor_size"), SliderLabel::with_unit("x", 2));
        num(tree, input, sx, flow, m, ("Parallax", "parallax"), SliderLabel::percent_or_disabled());
        num(tree, input, sx, flow, m, ("Hold-to-confirm activation time", "hold_delay"), SliderLabel::with_unit(" ms", 0));
        keywords(sx, &["delay"]);
        let flow = sub(tree, sx, &mut s, "OracleUiMainMenu", "Main Menu");
        flag(tree, input, sx, flow, m, "Menu tips", "menu_tips");
        flag(tree, input, sx, flow, m, "Interface voices", "menu_voice");
        keywords(sx, &["intro", "welcome"]);
        flag(tree, input, sx, flow, m, "osu! music theme", "menu_music");
        keywords(sx, &["intro", "welcome"]);
        choice(tree, input, sx, flow, m, "Intro sequence", "intro_sequence");
        // osu-rs: lazer has no such setting; this row exists only with app_extras, so the oracle compares never see it
        if c.app_extras {
            choice(tree, input, sx, flow, m, "Intro flash (osu-rs extra)", "intro_flash");
            keywords(sx, &["intro", "flash", "white", "bright", "eyes"]);
        }
        choice(tree, input, sx, flow, m, "Background source", "background_source");
        choice(tree, input, sx, flow, m, "Seasonal backgrounds", "seasonal");
        let flow = sub(tree, sx, &mut s, "OracleUiSongSelect", "Song Select");
        flag(tree, input, sx, flow, m, "Show converted beatmaps", "show_converted");
        keywords(sx, &["converts", "converted"]);
        choice(tree, input, sx, flow, m, "Random selection algorithm", "random_algorithm");
        choice(tree, input, sx, flow, m, "Mod select hotkey style", "hotkey_style");
        flag(tree, input, sx, flow, m, "Automatically focus search text box in mod select", "mod_search_active");
        flag(tree, input, sx, flow, m, "Background blur", "song_select_blur");
        out.push(s);
    }
    // Gameplay
    {
        let mut s = section(tree, sx, parent, "OracleGameplaySection", "Gameplay", g.gameplay.clone());
        let flow = sub(tree, sx, &mut s, "OracleGameplayGeneral", "General");
        choice(tree, input, sx, flow, m, "Score display mode", "score_display");
        keywords(sx, &["scoring"]);
        check_box_item(tree, input, sx, flow, "Hit lighting", m.hit_lighting.clone());
        flag(tree, input, sx, flow, m, "Star fountains", "star_fountains");
        if c.app_extras {
            check_box_item(tree, input, sx, flow, "Show player loader", m.show_loader.clone());
        }
        let flow = sub(tree, sx, &mut s, "OracleGameplayAudio", "Audio");
        num(tree, input, sx, flow, m, ("Hitsound stereo separation", "positional"), SliderLabel::percent_or_disabled());
        keywords(sx, &["positional", "balance"]);
        flag(tree, input, sx, flow, m, "Always play first combo break sound", "always_first_combo_break");
        let flow = sub(tree, sx, &mut s, "OracleGameplayBackground", "Background");
        slider_item(tree, input, sx, flow, "Background dim", m.dim.clone(), SliderLabel::percent());
        num(tree, input, sx, flow, m, ("Background blur", "blur"), SliderLabel::percent());
        check_box_item(tree, input, sx, flow, "Lighten playfield during breaks", m.lighten.clone());
        keywords(sx, &["dim", "level"]);
        flag(tree, input, sx, flow, m, "Fade playfield to red when health is low", "fade_playfield");
        let flow = sub(tree, sx, &mut s, "OracleGameplayBeatmap", "Beatmap");
        flag(tree, input, sx, flow, m, "Beatmap skins", "beatmap_skins");
        flag(tree, input, sx, flow, m, "Beatmap colours", "beatmap_colours");
        keywords(sx, &["combo", "override", "color"]);
        flag(tree, input, sx, flow, m, "Beatmap hitsounds", "beatmap_hitsounds");
        keywords(sx, &["samples", "override"]);
        flag(tree, input, sx, flow, m, "Storyboard / video", "storyboard");
        num(tree, input, sx, flow, m, ("Combo colour normalisation", "combo_norm"), SliderLabel::percent());
        keywords(sx, &["color"]);
        let flow = sub(tree, sx, &mut s, "OracleGameplayHud", "HUD");
        choice(tree, input, sx, flow, m, "HUD overlay visibility mode", "hud_mode");
        flag(tree, input, sx, flow, m, "Show replay settings overlay", "replay_overlay");
        keywords(sx, &["hide"]);
        flag(tree, input, sx, flow, m, "Always show key overlay", "key_overlay");
        keywords(sx, &["counter"]);
        flag(tree, input, sx, flow, m, "Always show gameplay leaderboard", "leaderboard");
        flag(tree, input, sx, flow, m, "Require holding key to pause gameplay", "require_hold");
        flag(tree, input, sx, flow, m, "Always show hold for menu button", "show_hold_button");
        flag(tree, input, sx, flow, m, "Show health display even when you can't fail", "health_when_cant_fail");
        keywords(sx, &["hp", "bar"]);
        let flow = sub(tree, sx, &mut s, "OracleGameplayInput", "Input");
        slider_item(tree, input, sx, flow, "Gameplay cursor size", m.cursor_size.clone(), SliderLabel::with_unit("x", 2));
        flag(tree, input, sx, flow, m, "Adjust gameplay cursor size based on current beatmap", "auto_cursor_size");
        keywords(sx, &["cs"]);
        flag(tree, input, sx, flow, m, "Show gameplay cursor during touch input", "cursor_during_touch");
        keywords(sx, &["touchscreen"]);
        flag(tree, input, sx, flow, m, "Disable Windows key during gameplay", "win_key");
        let flow = sub(tree, sx, &mut s, "OracleGameplayMods", "Mods");
        flag(tree, input, sx, flow, m, "Increase first object visibility on visual impairment mods", "first_object_vis");
        keywords(sx, &["approach", "circle", "hidden", "mod"]);
        out.push(s);
    }
    // the osu! ruleset (lazer's RulesetSection: a smaller sidebar button)
    {
        let mut s = section(tree, sx, parent, "OracleRulesetSection", "osu!", g.ruleset_osu.clone());
        s.small = true;
        let flow = sub(tree, sx, &mut s, "OsuSettingsSubsection", "");
        flag(tree, input, sx, flow, m, "Snaking in sliders", "snaking_in");
        flag(tree, input, sx, flow, m, "Snaking out sliders", "snaking_out");
        // lazer: RulesetSettingsStrings.HitAnimationsOsuTooltip, the `HintText` of the check box
        check_box_item_hint(tree, input, sx, flow, "Hit animations", Some("When enabled, hit circles will play an animation when hit. When disabled, they will disappear almost immediately."), m.flag("hit_animations"));
        flag(tree, input, sx, flow, m, "Cursor trail", "cursor_trail");
        flag(tree, input, sx, flow, m, "Cursor ripples", "cursor_ripples");
        choice(tree, input, sx, flow, m, "Playfield border style", "playfield_border");
        out.push(s);
    }
    // Audio
    {
        let mut s = section(tree, sx, parent, "OracleAudioSection", "Audio", g.audio.clone());
        s.header_terms.push("sound".into());
        let flow = sub(tree, sx, &mut s, "OracleAudioDevices", "Devices");
        dropdown_item(tree, input, sx, flow, "DeviceDropdown", "Output device", m.choice("audio_device"));
        keywords(sx, &["speaker", "headphone", "output"]);
        flag(tree, input, sx, flow, m, "Use legacy audio mode", "legacy_audio");
        keywords(sx, &["wasapi", "latency", "exclusive", "legacy", "experimental"]);
        let flow = sub(tree, sx, &mut s, "OracleVolumeSettings", "Volume");
        slider_item(tree, input, sx, flow, "Master", m.master.clone(), SliderLabel::percent());
        slider_item(tree, input, sx, flow, "Music", m.music.clone(), SliderLabel::percent());
        slider_item(tree, input, sx, flow, "Effect", m.effects.clone(), SliderLabel::percent());
        slider_item(tree, input, sx, flow, "Hitsound", m.hitsound.clone(), SliderLabel::percent());
        let flow = sub(tree, sx, &mut s, "OracleOffsetSettings", "Offset Adjustment");
        slider_item(tree, input, sx, flow, "Audio offset", m.offset.clone(), SliderLabel::with_unit(" ms", 0));
        flag(tree, input, sx, flow, m, "Adjust beatmap offset automatically", "auto_offset");
        if c.app_extras {
            let flow = sub(tree, sx, &mut s, "OsuRsDeviceSettings", "Device");
            check_box_item(tree, input, sx, flow, "Exclusive audio mode", m.exclusive_audio.clone());
        }
        out.push(s);
    }
    // Graphics
    {
        let mut s = section(tree, sx, parent, "OracleGraphicsSection", "Graphics", g.graphics.clone());
        let flow = sub(tree, sx, &mut s, "OracleLayoutSettings", "Layout");
        dropdown_item(tree, input, sx, flow, "FormDropdown", "Screen mode", m.window_mode.clone());
        num(tree, input, sx, flow, m, ("UI scaling", "ui_scale"), SliderLabel::with_unit("x", 2));
        keywords(sx, &["scale", "letterbox"]);
        choice(tree, input, sx, flow, m, "Screen scaling", "screen_scaling");
        keywords(sx, &["scale", "letterbox"]);
        // lazer: `scalingSettings` (a flow that is hidden while the mode is Off, with `CanBeShown` per item). The panel is built once, so osu-rs's
        // rows are always there and greyed while lazer would hide them (`sync_scaling_rows`); the oracle's panel has none of them.
        if c.app_extras {
            for (caption, key) in [
                ("Horizontal position", "scaling_pos_x"),
                ("Vertical position", "scaling_pos_y"),
                ("Horizontal scale", "scaling_size_x"),
                ("Vertical scale", "scaling_size_y"),
                ("Background dim", "scaling_dim"),
            ] {
                num(tree, input, sx, flow, m, (caption, key), SliderLabel::percent());
                keywords(sx, &["screen", "scaling"]);
            }
        }
        let flow = sub(tree, sx, &mut s, "OracleRendererSettings", "Renderer");
        dropdown_item(tree, input, sx, flow, "FormEnumDropdown", "Frame limiter", m.frame_limit.clone());
        keywords(sx, &["fps", "framerate"]);
        choice(tree, input, sx, flow, m, "Threading mode", "threading");
        flag(tree, input, sx, flow, m, "Show FPS", "show_fps");
        keywords(sx, &["framerate", "counter"]);
        // osu-rs: lazer has no such setting; this row exists only with app_extras, so the oracle compares never see it
        if c.app_extras {
            check_box_item_hint(tree, input, sx, flow, "Render thread", Some("Needs a restart to take effect."), m.render_thread.clone());
            choice(tree, input, sx, flow, m, "Stats overlay style (osu-rs extra)", "stats_style");
            keywords(sx, &["fps", "stats", "counter", "overlay"]);
        }
        let flow = sub(tree, sx, &mut s, "OracleVideoSettings", "Video Playback");
        flag(tree, input, sx, flow, m, "Use hardware acceleration", "hw_video");
        let flow = sub(tree, sx, &mut s, "OracleScreenshotSettings", "Screenshots");
        choice(tree, input, sx, flow, m, "Screenshot format", "screenshot_format");
        flag(tree, input, sx, flow, m, "Show menu cursor in screenshots", "screenshot_cursor");
        out.push(s);
    }
    // Maintenance: lazer's buttons run its importer, deleters and restorers on the lazer database, which osu-rs only reads
    {
        let mut s = section(tree, sx, parent, "OracleMaintenanceSection", "Maintenance", g.maintenance.clone());
        let off = ButtonOpts::NORMAL.disabled();
        let off_danger = ButtonOpts::DANGEROUS.disabled();
        let flow = sub(tree, sx, &mut s, "OracleMaintenanceGeneral", "General");
        button(tree, input, sx, flow, "Import files...", off);
        let flow = sub(tree, sx, &mut s, "OracleMaintenanceBeatmaps", "Beatmaps");
        button(tree, input, sx, flow, "Delete ALL beatmaps", off_danger);
        button(tree, input, sx, flow, "Delete ALL beatmap videos", off_danger);
        button(tree, input, sx, flow, "Reset ALL beatmap offsets", off_danger);
        button(tree, input, sx, flow, "Restore all hidden difficulties", off);
        button(tree, input, sx, flow, "Restore all recently deleted beatmaps", off);
        let flow = sub(tree, sx, &mut s, "OracleMaintenanceSkins", "Skins");
        button(tree, input, sx, flow, "Delete ALL skins", off_danger);
        let flow = sub(tree, sx, &mut s, "OracleMaintenanceCollections", "Collections");
        button(tree, input, sx, flow, "Delete ALL collections", off_danger);
        let flow = sub(tree, sx, &mut s, "OracleMaintenanceScores", "Scores");
        button(tree, input, sx, flow, "Delete ALL scores", off_danger);
        let flow = sub(tree, sx, &mut s, "OracleMaintenanceModPresets", "Mod presets");
        button(tree, input, sx, flow, "Delete ALL mod presets", off_danger);
        button(tree, input, sx, flow, "Restore all recently deleted mod presets", off);
        out.push(s);
    }
    out
}
