//! The small drawables of the mod select overlay: the mod switches (`ModSwitchSmall`, `ModSwitchTiny`) and the mod panel.
//!
//! lazer: osu.Game/Rulesets/UI/ModSwitchSmall.cs ModSwitchSmall, osu.Game/Rulesets/UI/ModSwitchTiny.cs ModSwitchTiny,
//! osu.Game/Overlays/Mods/ModSelectPanel.cs ModSelectPanel, ModPanel.cs ModPanel, IncompatibilityDisplayingModPanel.cs

use super::model::{ModDef, ModType};
use crate::colour::{darken, from_hex, multiply};
use crate::hover::{add_hover_sounds, HoverSampleSet, LastHoverPlayback};
use crate::song_select::theme::OverlayColourProvider;
use crate::song_select::ui::*;
use osu_ui::*;
use std::cell::{Cell, RefCell};
use std::rc::Rc;

/// lazer: ModSelectPanel.CORNER_RADIUS, HEIGHT
pub const PANEL_CORNER_RADIUS: f32 = 7.0;
pub const PANEL_HEIGHT: f32 = 42.0;
/// lazer: OsuGame.SHEAR
pub const SHEAR: f32 = 0.2;
const TRANSITION_DURATION: f64 = 150.0;

/// lazer: `OsuColour.ForModType`
pub fn for_mod_type(ty: ModType) -> Color4 {
    match ty {
        ModType::DifficultyReduction => from_hex("b2ff66"),
        ModType::DifficultyIncrease => from_hex("ff6666"),
        ModType::Automation => from_hex("66ccff"),
        ModType::Conversion => from_hex("8c66ff"),
        ModType::Fun => from_hex("ff66ab"),
        ModType::System => from_hex("ffcc22"),
    }
}

/// framework: Color4Extensions.Lighten
pub fn lighten(c: Color4, amount: f32) -> Color4 {
    multiply(c, 1.0 + amount)
}

/// lazer: `Interpolation.ValueAt<Colour4>(t, Colour4.Black, colour, 0, 1)`: the mix is made in linear space (`ToLinear`, lerp, `ToSRGB`).
// lazer: osu.Framework/Utils/Interpolation.cs Interpolation.ValueAt(Colour4)
fn mix_black(c: Color4, t: f32) -> Color4 {
    let l = c.to_linear();
    Color4::new(l.r * t, l.g * t, l.b * t, 1.0 + t * (c.a - 1.0)).to_srgb()
}

pub fn pad(top: f32, right: f32, bottom: f32, left: f32) -> MarginPadding {
    MarginPadding { top, right, bottom, left }
}

fn fade_colour(tree: &mut Tree, n: NodeId, c: Color4, duration: f64) {
    tree.apply_op(n, Op::FadeColour { colour: ColourInfo::from_color4(c), duration, easing: Easing::OutQuint });
}

/// What the parts need to build themselves.
#[derive(Clone)]
pub struct PartsEnv {
    pub provider: OverlayColourProvider,
    pub circulars: Circulars,
    pub playback: LastHoverPlayback,
    /// `Icons/BeatmapDetails/mod-icon`
    pub mod_icon: Option<Texture>,
    /// The extended background also determines the hidden sprite's aspect ratio.
    pub mod_extender: Option<Texture>,
    /// the `OsuIcon` of each mod, by `ModDef::index`
    pub mod_glyphs: Rc<Vec<Option<Texture>>>,
}

// ---- ModSwitchTiny ----

pub struct TinyNodes {
    pub root: NodeId,
    extended_text: NodeId,
    extended_bg: NodeId,
    background: NodeId,
    acronym: NodeId,
    accent: Color4,
    inactive_bg: Color4,
    inactive_fg: Color4,
}

/// `new ModSwitchTiny(mod)`, loaded and at rest in the inactive (or `active`) state.
pub fn add_tiny(tree: &mut Tree, parent: NodeId, def: &ModDef, env: &PartsEnv, active: bool) -> TinyNodes {
    let accent = for_mod_type(def.ty);
    let p = env.provider;
    let (inactive_bg, inactive_fg) = (p.background5(), p.background2());
    let root = named(tree, parent, "ModSwitchTiny");
    tree.set_auto_size_axes(root, Axes::X);
    tree.set_height(root, 30.0);
    // extended content (shown only when `showExtendedInformation`)
    let extended = named(tree, root, "CircularContainer");
    tree.set_name(extended, "extended content");
    tree.set_width(extended, 100.0 + 15.0);
    tree.set_relative_size_axes(extended, Axes::Y);
    tree.set_height(extended, 1.0);
    tree.set_masking(extended, true);
    tree.set_x(extended, 73.0);
    tree.set_margin(extended, MarginPadding { left: -30.0, ..MarginPadding::ZERO });
    env.circulars.add(extended);
    let extended_bg = fill_box(tree, extended);
    let extended_text = text(tree, extended, "", font(Typeface::Torus, 30.0, FontWeight::Bold));
    tree.set_use_full_glyph_height(extended_text, false);
    tree.set_anchor(extended_text, Anchor::CENTRE);
    tree.set_origin(extended_text, Anchor::CENTRE);
    tree.set_margin(extended_text, MarginPadding { left: 22.5, ..MarginPadding::ZERO });
    tree.set_alpha(extended, 0.0);
    // the switch
    let main = named(tree, root, "CircularContainer");
    tree.set_width(main, 73.0);
    tree.set_relative_size_axes(main, Axes::Y);
    tree.set_height(main, 1.0);
    tree.set_masking(main, true);
    env.circulars.add(main);
    let background = fill_box(tree, main);
    let acronym = text(tree, main, def.acronym, font(Typeface::Venera, 24.0, FontWeight::Black));
    tree.set_shadow(acronym, false);
    tree.set_anchor(acronym, Anchor::CENTRE);
    tree.set_origin(acronym, Anchor::CENTRE);
    tree.set_margin(acronym, MarginPadding { top: 4.0, ..MarginPadding::ZERO });
    let t = TinyNodes { root, extended_text, extended_bg, background, acronym, accent, inactive_bg, inactive_fg };
    t.set_active(tree, active, 0.0);
    t
}

impl TinyNodes {
    /// `updateState` (duration 200 ms from `Active` changes, 0 at load: `FinishTransforms(true)`)
    pub fn set_active(&self, tree: &mut Tree, active: bool, duration: f64) {
        let active_fg = mix_black(self.accent, 0.1);
        let (bg, fg) = if active { (self.accent, active_fg) } else { (self.inactive_bg, self.inactive_fg) };
        if duration == 0.0 {
            tree.set_colour(self.acronym, ColourInfo::from_color4(fg));
            tree.set_colour(self.background, ColourInfo::from_color4(bg));
        } else {
            fade_colour(tree, self.acronym, fg, duration);
            fade_colour(tree, self.background, bg, duration);
        }
        let (ext_text, ext_bg) = if active { (lighten(self.accent, 0.2), darken(self.accent, 2.4)) } else { (self.inactive_bg, darken(self.inactive_bg, 2.8)) };
        tree.set_colour(self.extended_text, ColourInfo::from_color4(ext_text));
        tree.set_colour(self.extended_bg, ColourInfo::from_color4(ext_bg));
    }
}

// ---- ModSwitchSmall ----

pub struct SmallNodes {
    pub root: NodeId,
    background: NodeId,
    icon: Option<NodeId>,
    tiny: TinyNodes,
    accent: Color4,
    inactive_fg: Color4,
    inactive_bg: Color4,
}

/// `new ModSwitchSmall(mod)` at `scale` (the panel's `HEIGHT / DEFAULT_SIZE`).
pub fn add_small(tree: &mut Tree, parent: NodeId, def: &ModDef, env: &PartsEnv, active: bool) -> SmallNodes {
    let accent = for_mod_type(def.ty);
    let p = env.provider;
    let root = named(tree, parent, "ModSwitchSmall");
    tree.set_size(root, v2(60.0, 60.0));
    let background = tree.add(root, Kind::Sprite);
    tree.set_relative_size_axes(background, Axes::BOTH);
    tree.set_size(background, v2(1.0, 1.0));
    tree.set_fill_mode(background, FillMode::Fit);
    tree.set_texture(background, env.mod_icon.clone());
    tree.set_anchor(background, Anchor::CENTRE);
    tree.set_origin(background, Anchor::CENTRE);
    let flow = tree.add(root, Kind::FillFlow);
    tree.set_auto_size_axes(flow, Axes::BOTH);
    tree.set_anchor(flow, Anchor::CENTRE);
    tree.set_origin(flow, Anchor::CENTRE);
    tree.set_direction(flow, FillDirection::Vertical);
    let tiny = add_tiny(tree, flow, def, env, active);
    tree.set_anchor(tiny.root, Anchor::TOP_CENTRE);
    tree.set_origin(tiny.root, Anchor::TOP_CENTRE);
    tree.set_scale(tiny.root, v2(0.6, 0.6));
    // `mod.Icon != null`: the glyph in front of the tiny switch (`Insert(-1, ...)`), and the tiny switch shrinks
    let icon = env.mod_glyphs.get(def.index()).and_then(|g| g.clone()).map(|g| {
        let n = osu_ui::icons::add_sprite_icon(tree, flow, Some(g));
        tree.set_size(n, v2(37.0, 26.0));
        tree.set_anchor(n, Anchor::TOP_CENTRE);
        tree.set_origin(n, Anchor::TOP_CENTRE);
        tree.set_margin(n, MarginPadding { top: -1.0, ..MarginPadding::ZERO });
        tree.set_layout_position(n, -1.0);
        tree.set_scale(tiny.root, v2(0.3, 0.3));
        n
    });
    let s = SmallNodes { root, background, icon, tiny, accent, inactive_fg: p.background5(), inactive_bg: p.background2() };
    s.set_active(tree, active, 0.0);
    s
}

impl SmallNodes {
    pub fn set_active(&self, tree: &mut Tree, active: bool, duration: f64) {
        let (fg, bg) = if active { (self.accent, mix_black(self.accent, 0.1)) } else { (self.inactive_fg, self.inactive_bg) };
        if duration == 0.0 {
            if let Some(i) = self.icon {
                tree.set_colour(i, ColourInfo::from_color4(fg));
            }
            tree.set_colour(self.background, ColourInfo::from_color4(bg));
        } else {
            if let Some(i) = self.icon {
                fade_colour(tree, i, fg, duration);
            }
            fade_colour(tree, self.background, bg, duration);
        }
        self.tiny.set_active(tree, active, duration);
    }
}

// ---- the panel ----

/// The input state of a panel the handler writes and `update` reads.
#[derive(Default)]
pub struct PanelInput {
    pub hovered: Cell<bool>,
    pub mouse_down: Cell<bool>,
    /// set by a left click, taken by the overlay
    pub clicked: Cell<bool>,
    /// where a right mouse button went down on the panel (a preset panel's context menu), taken by the overlay
    pub right_down: Cell<Option<Vec2>>,
}

/// The colours and widths `UpdateState` aims for.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct PanelLook {
    pub active: bool,
    pub incompatible: bool,
    pub hovered: bool,
    pub mouse_down: bool,
}

pub struct ModPanel {
    pub root: NodeId,
    /// `None` for a preset panel (`ModPresetPanel`)
    pub def: Option<&'static ModDef>,
    /// the width of the switch at rest and while active (`IdleSwitchWidth`, `ExpandedSwitchWidth`)
    idle_w: f32,
    expanded_w: f32,
    /// a preset panel's shortcut number (`ModPresetPanel.shortcutKeyText`)
    shortcut: Option<NodeId>,
    pub input: Rc<PanelInput>,
    content: NodeId,
    background: NodeId,
    switch_container: NodeId,
    main_content: NodeId,
    text_background: NodeId,
    text_flow: NodeId,
    small: Option<SmallNodes>,
    accent: Color4,
    provider: OverlayColourProvider,
    shown: Option<PanelLook>,
    /// the text of the switch's extended content (`Mod.ExtendedIconInformation`), as last set
    extended: String,
    /// `ModState.Visible` (`MatchingTextFilter && ValidForSelection`)
    pub visible: bool,
    preselected: bool,
}

/// `new IncompatibilityDisplayingModPanel(mod)`, loaded, in the idle state.
pub fn add_panel(tree: &mut Tree, input: &mut InputManager, parent: NodeId, def: &'static ModDef, env: &PartsEnv) -> ModPanel {
    let panel = add_panel_with(tree, input, parent, PanelSpec { def: Some(def), type_name: "IncompatibilityDisplayingModPanel", title: def.name, description: def.description, accent: for_mod_type(def.ty), idle_w: 54.0, expanded_w: 70.0, shortcut: None }, env);
    tree.set_tooltip(panel.root, Some(super::button_tooltip::provider(def, env)));
    panel
}

/// lazer: OsuColour.Orange1 (the accent of the preset column and its panels)
pub fn orange1() -> Color4 {
    from_hex("ffd966")
}

/// lazer: OsuColour.Orange0
pub fn orange0() -> Color4 {
    from_hex("ffe699")
}

/// `new ModPresetPanel(preset) { Index = index }`, loaded, in the idle state: orange, a 24 wide switch showing the shortcut number.
pub fn add_preset_panel(tree: &mut Tree, input: &mut InputManager, parent: NodeId, title: &str, description: &str, index: Option<usize>, env: &PartsEnv) -> ModPanel {
    add_panel_with(tree, input, parent, PanelSpec { def: None, type_name: "ModPresetPanel", title, description, accent: orange1(), idle_w: 24.0, expanded_w: 40.0, shortcut: Some(index) }, env)
}

pub struct PanelSpec<'a> {
    pub def: Option<&'static ModDef>,
    pub type_name: &'static str,
    pub title: &'a str,
    pub description: &'a str,
    pub accent: Color4,
    pub idle_w: f32,
    pub expanded_w: f32,
    /// a preset panel: `Some(index)` (the number shown, when it has one)
    pub shortcut: Option<Option<usize>>,
}

pub fn add_panel_with(tree: &mut Tree, input: &mut InputManager, parent: NodeId, spec: PanelSpec, env: &PartsEnv) -> ModPanel {
    let PanelSpec { def, type_name, title: title_text, description: desc_text, accent, idle_w, expanded_w, shortcut: shortcut_spec } = spec;
    let p = env.provider;
    let root = named(tree, parent, type_name);
    tree.set_relative_size_axes(root, Axes::X);
    tree.set_width(root, 1.0);
    tree.set_height(root, PANEL_HEIGHT);
    tree.set_input(root, InputProps { handle_positional_input: true, ..InputProps::DEFAULT });
    add_hover_sounds(tree, input, root, HoverSampleSet::Default, false, env.playback.clone(), Rc::new(Cell::new(true)));
    // `Content` of the clickable container
    let content = tree.add(root, Kind::Container);
    tree.set_relative_size_axes(content, Axes::BOTH);
    tree.set_masking(content, true);
    tree.set_corner_radius(content, PANEL_CORNER_RADIUS);
    tree.set_border_thickness(content, 2.0);
    let background = fill_box(tree, content);
    let switch_container = tree.add(content, Kind::Container);
    tree.set_relative_size_axes(switch_container, Axes::Y);
    tree.set_height(switch_container, 1.0);
    tree.set_width(switch_container, idle_w);
    let small = def.map(|def| {
        let small = add_small(tree, switch_container, def, env, false);
        tree.set_anchor(small.root, Anchor::CENTRE);
        tree.set_origin(small.root, Anchor::CENTRE);
        tree.set_shear(small.root, v2(-SHEAR, 0.0));
        tree.set_scale(small.root, v2(PANEL_HEIGHT / 60.0, PANEL_HEIGHT / 60.0));
        small
    });
    // ModPresetPanel: `SwitchContainer.Child = shortcutKeyText` (Heading2, un-sheared, Alpha 0.4 while idle)
    let shortcut = shortcut_spec.flatten().map(|i| {
        let t = text(tree, switch_container, &i.to_string(), font(Typeface::TorusAlternate, 18.0, FontWeight::SemiBold));
        tree.set_anchor(t, Anchor::CENTRE);
        tree.set_origin(t, Anchor::CENTRE);
        tree.set_shear(t, v2(-SHEAR, 0.0));
        tree.set_margin(t, MarginPadding::all(10.0));
        tree.set_alpha(t, 0.4);
        t
    });
    let main_content = tree.add(content, Kind::Container);
    tree.set_relative_size_axes(main_content, Axes::BOTH);
    tree.set_padding(main_content, pad(0.0, PANEL_CORNER_RADIUS, 0.0, idle_w));
    let inner = tree.add(main_content, Kind::Container);
    tree.set_relative_size_axes(inner, Axes::BOTH);
    tree.set_masking(inner, true);
    tree.set_corner_radius(inner, PANEL_CORNER_RADIUS);
    let text_background = fill_box(tree, inner);
    let text_flow = tree.add(inner, Kind::FillFlow);
    tree.set_relative_size_axes(text_flow, Axes::BOTH);
    tree.set_padding(text_flow, pad(4.0, 17.5, 4.0, 17.5));
    tree.set_direction(text_flow, FillDirection::Vertical);
    let title = text(tree, text_flow, title_text, font(Typeface::TorusAlternate, 18.0, FontWeight::SemiBold));
    truncating(tree, title);
    tree.set_margin(title, MarginPadding { left: -18.0 * SHEAR, ..MarginPadding::ZERO });
    let desc = text(tree, text_flow, desc_text, font(Typeface::Torus, 12.0, FontWeight::Regular));
    truncating(tree, desc);
    let input_state = Rc::new(PanelInput::default());
    {
        let st = input_state.clone();
        input.set_handler(
            root,
            Box::new(move |_tree, _ctx, ev| match &ev.kind {
                EventKind::Hover => {
                    st.hovered.set(true);
                    false
                }
                EventKind::HoverLost => {
                    st.hovered.set(false);
                    false
                }
                EventKind::MouseDown { button: MouseButton::Left, .. } => {
                    st.mouse_down.set(true);
                    false
                }
                EventKind::MouseDown { button: MouseButton::Right, down_position } => {
                    st.right_down.set(*down_position);
                    false
                }
                EventKind::MouseUp { .. } => {
                    st.mouse_down.set(false);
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
    let mut panel = ModPanel { root, def, idle_w, expanded_w, shortcut, input: input_state, content, background, switch_container, main_content, text_background, text_flow, small, accent, provider: p, shown: None, extended: String::new(), visible: true, preselected: false };
    panel.apply(tree, PanelLook { active: false, incompatible: false, hovered: false, mouse_down: false }, 0.0);
    panel
}

/// `new TruncatingSpriteText { RelativeSizeAxes = X, Shear = -SHEAR }`
fn truncating(tree: &mut Tree, t: NodeId) {
    tree.set_type_name(t, "TruncatingSpriteText");
    tree.set_relative_size_axes(t, Axes::X);
    tree.set_width(t, 1.0);
    tree.set_shear(t, v2(-SHEAR, 0.0));
    tree.set_truncate(t, true);
}

impl ModPanel {
    /// lazer: ModPanel.updateFilterState: `this.FadeTo(Visible ? 1 : 0)`
    pub fn set_visible(&mut self, tree: &mut Tree, visible: bool) {
        if self.visible != visible {
            self.visible = visible;
            tree.apply_op(self.root, Op::FadeTo { alpha: if visible { 1.0 } else { 0.0 }, duration: 0.0, easing: Easing::None });
        }
    }

    /// lazer: `ModSwitchTiny.updateExtendedInformation`: the extended content's text follows the mod's `ExtendedIconInformation` (the content itself stays
    /// hidden in a panel, `showExtendedInformation` is false there).
    pub fn set_extended_information(&mut self, tree: &mut Tree, text: &str) {
        if self.extended == text {
            return;
        }
        self.extended = text.to_string();
        if let Some(small) = &self.small {
            tree.set_text(small.tiny.extended_text, text);
        }
    }

    pub fn is_preselected(&self) -> bool {
        self.preselected
    }

    /// lazer: ModPanel `Preselected.BindValueChanged`: a hollow glow of the accent colour around the content.
    pub fn set_preselected(&mut self, tree: &mut Tree, on: bool) {
        if self.preselected == on {
            return;
        }
        self.preselected = on;
        let effect = if on {
            EdgeEffect { kind: EdgeEffectType::Glow, radius: 2.0, roundness: 0.0, offset: Vec2::ZERO, colour: self.accent, hollow: true }
        } else {
            EdgeEffect::default()
        };
        tree.set_edge_effect(self.content, effect);
    }

    /// The look the input state and `active` ask for; applies `UpdateState` when it changed.
    pub fn update(&mut self, tree: &mut Tree, active: bool, incompatible: bool) {
        let look = PanelLook { active, incompatible, hovered: self.input.hovered.get(), mouse_down: self.input.mouse_down.get() };
        if self.shown != Some(look) {
            self.apply(tree, look, TRANSITION_DURATION);
        }
    }

    /// lazer: ModSelectPanel.UpdateState, IncompatibilityDisplayingModPanel.UpdateState
    fn apply(&mut self, tree: &mut Tree, look: PanelLook, duration: f64) {
        let p = self.provider;
        let (idle_w, expanded_w) = (self.idle_w, self.expanded_w);
        let mut target_w = if look.active { expanded_w } else { idle_w };
        let mut duration = duration;
        let mut bg = if look.incompatible {
            p.background6()
        } else if look.active {
            darken(self.accent, 0.3)
        } else {
            p.background3()
        };
        let mut fg = if look.incompatible {
            p.background5()
        } else if look.active {
            self.accent
        } else {
            p.background2()
        };
        let text = if look.active { p.background6() } else { Color4::WHITE };
        if look.hovered {
            bg = lighten(bg, 0.1);
            fg = lighten(fg, 0.1);
        }
        if look.mouse_down {
            target_w = idle_w + (expanded_w - idle_w) * 0.5;
            duration *= 4.0;
        }
        let was = self.shown;
        self.shown = Some(look);
        let gradient = ColourInfo::gradient_vertical(SrgbColour(bg), SrgbColour(fg));
        if duration == 0.0 {
            tree.set_border_colour(self.content, gradient);
            tree.set_colour(self.background, ColourInfo::from_color4(bg));
            tree.set_width(self.switch_container, target_w);
            tree.set_padding(self.main_content, pad(0.0, PANEL_CORNER_RADIUS, 0.0, target_w));
            tree.set_colour(self.text_background, ColourInfo::from_color4(fg));
            tree.set_colour(self.text_flow, ColourInfo::from_color4(text));
        } else {
            // lazer: ModSelectPanel.cs ModSelectPanel.UpdateState
            tree.transform_to(self.content, Member::BorderColour, Value::Colour(gradient), duration, Easing::OutQuint);
            fade_colour(tree, self.background, bg, duration);
            tree.apply_op(self.switch_container, Op::ResizeWidthTo { width: target_w, duration, easing: Easing::OutQuint });
            tree.apply_op(self.main_content, Op::PaddingTo { padding: pad(0.0, PANEL_CORNER_RADIUS, 0.0, target_w), duration, easing: Easing::OutQuint });
            fade_colour(tree, self.text_background, fg, duration);
            fade_colour(tree, self.text_flow, text, duration);
        }
        // IncompatibilityDisplayingModPanel: `SwitchContainer.FadeColour(incompatible ? Gray : White)`
        let switch = if look.incompatible { Color4::new(0.5, 0.5, 0.5, 1.0) } else { Color4::WHITE };
        if duration == 0.0 {
            tree.set_colour(self.switch_container, ColourInfo::from_color4(switch));
        } else {
            fade_colour(tree, self.switch_container, switch, TRANSITION_DURATION);
        }
        if was.map(|w| w.active) != Some(look.active) {
            if let Some(small) = &self.small {
                small.set_active(tree, look.active, if duration == 0.0 { 0.0 } else { 200.0 });
            }
            // `shortcutKeyText?.FadeTo(active ? 1 : 0.4f, TRANSITION_DURATION, Easing.OutQuint)`
            if let Some(t) = self.shortcut {
                tree.apply_op(t, Op::FadeTo { alpha: if look.active { 1.0 } else { 0.4 }, duration: if duration == 0.0 { 0.0 } else { TRANSITION_DURATION }, easing: Easing::OutQuint });
            }
        }
    }
}

/// A shared queue of what the parts report.
pub type Shared<T> = Rc<RefCell<T>>;
