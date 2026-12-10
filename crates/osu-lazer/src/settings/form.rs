//! lazer's settings controls (the "Form" family of `osu.Game/Graphics/UserInterfaceV2` and `SettingsItemV2`): control background,
//! caption, switch button, check box, slider bar, dropdown, the revert button and the item shell, ported onto `osu-ui`.
//!
//! lazer: osu.Game/Overlays/Settings/SettingsItemV2.cs, SettingsRevertToDefaultButton.cs, SettingsButtonV2.cs;
//! osu.Game/Graphics/UserInterfaceV2/FormControlBackground.cs, FormFieldCaption.cs, SwitchButton.cs, FormCheckBox.cs,
//! FormSliderBar.cs, FormDropdown.cs
//!
//! shortcut: the controls poll their bindables once per frame (`Pollers`) instead of lazer's `BindValueChanged`; a change shows in
//! the frame it is seen. The slider's number box (typing a value) is built, always hidden, and takes no input; dragging, clicking
//! the bar, the arrow keys and double-clicking the nub (reset) set the value.

use crate::hover::{add_hover_sounds, HoverSampleSet, LastHoverPlayback};
use crate::player_loader::widgets::{Flag, Num};
use crate::song_select::filter_control::osu_text_box;
use crate::song_select::theme::OverlayColourProvider;
use crate::song_select::ui::*;
use crate::text::{add_osu_text_flow, init_osu_sprite_text, osu_text_flow_add_text};
use osu_ui::*;
use std::cell::{Cell, RefCell};
use std::rc::Rc;

/// The per-frame state readers of the controls.
pub type Pollers = Rc<RefCell<Vec<Box<dyn Fn(&mut Tree)>>>>;

/// The glyphs the settings overlay draws.
#[derive(Clone, Default)]
pub struct SettingsGlyphs {
    pub undo: Option<Texture>,
    pub chevron_down: Option<Texture>,
    pub search: Option<Texture>,
    pub osu_logo: Option<Texture>,
    pub times: Option<Texture>,
    pub question_circle: Option<Texture>,
    // the sidebar: lazer's `OsuIcon` of each section (`Icons/<description>`)
    pub general: Option<Texture>,
    pub skin: Option<Texture>,
    pub input: Option<Texture>,
    pub user_interface: Option<Texture>,
    pub gameplay: Option<Texture>,
    pub ruleset_osu: Option<Texture>,
    pub audio: Option<Texture>,
    pub graphics: Option<Texture>,
    pub maintenance: Option<Texture>,
}

impl SettingsGlyphs {
    pub fn load(assets: &std::path::Path) -> SettingsGlyphs {
        let Ok(mut store) = icons::IconStore::load(assets) else { return SettingsGlyphs::default() };
        SettingsGlyphs {
            undo: store.solid('\u{f0e2}'),
            chevron_down: store.solid('\u{f078}'),
            search: store.solid('\u{f002}'),
            osu_logo: store.osu_icon("Logo"),
            times: store.solid(icons::fa::TIMES),
            // lazer: FontAwesome.Solid.QuestionCircle (the hint icon of a `FormFieldCaption`)
            question_circle: store.solid('\u{f059}'),
            // lazer: OsuIcon.Settings, SkinB, Input, UserInterface, GameplayC, Audio, Graphics, Maintenance; OsuRuleset.CreateIcon = RulesetOsu
            general: store.osu_icon("settings"),
            skin: store.osu_icon("skin-b"),
            input: store.osu_icon("input"),
            user_interface: store.osu_icon("user-interface"),
            gameplay: store.osu_icon("gameplay-c"),
            ruleset_osu: store.osu_icon("RulesetOsu"),
            audio: store.osu_icon("audio"),
            graphics: store.osu_icon("graphics"),
            maintenance: store.osu_icon("maintenance"),
        }
    }
}

/// What the builders share.
#[derive(Clone)]
pub struct Sx {
    pub p: OverlayColourProvider,
    pub circulars: Circulars,
    pub playback: LastHoverPlayback,
    pub glyphs: Rc<SettingsGlyphs>,
    pub pollers: Pollers,
    /// The settings items with their search terms (the captions): what the search box filters.
    pub terms: Rc<RefCell<Vec<(NodeId, String)>>>,
}

impl Sx {
    pub fn poll(&self, f: impl Fn(&mut Tree) + 'static) {
        self.pollers.borrow_mut().push(Box::new(f));
    }

    pub fn run_pollers(&self, tree: &mut Tree) {
        // a poller may add pollers (a rebuilt list): run the ones that existed when the frame started
        let n = self.pollers.borrow().len();
        for i in 0..n {
            let p = self.pollers.borrow();
            if let Some(f) = p.get(i) {
                f(tree);
            }
        }
    }
}

pub fn darken(c: Color4, amount: f32) -> Color4 {
    crate::hud::util::darken(c, amount)
}

pub fn fin(tree: &mut Tree, n: NodeId) {
    tree.finish_transforms(n, None);
}

fn rel(tree: &mut Tree, n: NodeId, axes: Axes) -> NodeId {
    tree.set_relative_size_axes(n, axes);
    if axes.has(Axes::X) {
        tree.set_width(n, 1.0);
    }
    if axes.has(Axes::Y) {
        tree.set_height(n, 1.0);
    }
    n
}

pub fn anchor_origin(tree: &mut Tree, n: NodeId, a: Anchor) -> NodeId {
    tree.set_anchor(n, a);
    tree.set_origin(n, a);
    n
}

fn pad(top: f32, right: f32, bottom: f32, left: f32) -> MarginPadding {
    MarginPadding { top, right, bottom, left }
}

/// `SettingsPanel.CONTENT_PADDING`
pub fn content_padding() -> MarginPadding {
    pad(0.0, 22.0, 0.0, 12.0)
}

/// A `FillFlowContainer` of the settings: relative width, auto height, vertical.
pub fn vflow(tree: &mut Tree, parent: NodeId) -> NodeId {
    let f = tree.add(parent, Kind::FillFlow);
    tree.set_relative_size_axes(f, Axes::X);
    tree.set_auto_size_axes(f, Axes::Y);
    tree.set_direction(f, FillDirection::Vertical);
    f
}

// ---- FormControlBackground ----

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum VisualStyle {
    Normal,
    Disabled,
    Hovered,
    Focused,
}

pub struct Bg {
    pub root: NodeId,
    boxn: NodeId,
    flash: NodeId,
    sounds_enabled: Rc<Cell<bool>>,
    p: OverlayColourProvider,
}

impl Bg {
    /// lazer: FormControlBackground.updateStyle
    pub fn set_style(&self, tree: &mut Tree, style: VisualStyle) {
        self.sounds_enabled.set(style != VisualStyle::Disabled);
        let p = self.p;
        let (colour, border): (ColourInfo, ColourInfo) = match style {
            VisualStyle::Normal => {
                let c = darken(p.background4(), 0.1);
                (col(c), col(c))
            }
            VisualStyle::Disabled => (col(p.background4()), col(p.background4())),
            VisualStyle::Hovered => (gradient_v(p.background5(), p.dark4()), col(p.light4())),
            VisualStyle::Focused => (gradient_v(p.background5(), p.dark3()), col(p.highlight1())),
        };
        // lazer: `this.TransformTo(nameof(BorderColour), ..., 250, OutQuint)` and `box.FadeColour(colour, 250, OutQuint)`
        tree.set_border_colour(self.root, border);
        tree.apply_op(self.boxn, Op::FadeColour { colour, duration: 250.0, easing: Easing::OutQuint });
    }

    /// `FlashOnCommit`
    pub fn flash_on_commit(&self, tree: &mut Tree) {
        let c = self.p.dark2();
        tree.set_colour(self.flash, gradient_v(with_alpha(c, 0.0), c));
        tree.apply_op(self.flash, Op::FadeOutFromOne { duration: 800.0, easing: Easing::OutQuint });
    }
}

pub fn form_control_background(tree: &mut Tree, input: &mut InputManager, sx: &Sx, parent: NodeId) -> Bg {
    let root = named(tree, parent, "FormControlBackground");
    rel(tree, root, Axes::BOTH);
    tree.set_masking(root, true);
    tree.set_corner_radius(root, 5.0);
    tree.set_corner_exponent(root, 2.5);
    tree.set_border_thickness(root, 2.5);
    let boxn = fill_box(tree, root);
    tree.set_colour(boxn, col(Color4::WHITE));
    let flash = fill_box(tree, root);
    tree.set_colour(flash, col(white_a(0.0)));
    let enabled = Rc::new(Cell::new(true));
    add_hover_sounds(tree, input, root, HoverSampleSet::Default, false, sx.playback.clone(), enabled.clone());
    let bg = Bg { root, boxn, flash, sounds_enabled: enabled, p: sx.p };
    bg.set_style(tree, VisualStyle::Normal);
    fin(tree, boxn);
    bg
}

// ---- FormFieldCaption ----

/// A `FormFieldCaption`: the caption text in a text flow, coloured as a whole. Returns the caption's node.
pub fn form_field_caption(tree: &mut Tree, parent: NodeId, text: &str) -> NodeId {
    form_field_caption_hint(tree, parent, text, None, None)
}

/// A `FormFieldCaption` with `TooltipText` (the `HintText` of its control): the question-circle icon `updateDisplay` appends, and the
/// tooltip the caption shows (`IHasTooltip`; the host's `OsuTooltipContainer` displays it).
// lazer: osu.Game/Graphics/UserInterfaceV2/FormFieldCaption.cs FormFieldCaption.updateDisplay, TooltipText
pub fn form_field_caption_hint(tree: &mut Tree, parent: NodeId, text: &str, hint: Option<&str>, question_circle: Option<Texture>) -> NodeId {
    // lazer: a caption is a LocalisableString: it draws the translation in the current language, else itself.
    let text = crate::lang::tr_current(text);
    let hint = hint.map(crate::lang::tr_current);
    let root = named(tree, parent, "FormFieldCaption");
    tree.set_relative_size_axes(root, Axes::X);
    tree.set_width(root, 1.0);
    tree.set_auto_size_axes(root, Axes::Y);
    let flow = add_osu_text_flow(tree, root);
    tree.set_text_flow_auto_size_axes(flow, Axes::Y);
    tree.set_relative_size_axes(flow.outer, Axes::X);
    tree.set_width(flow.outer, 1.0);
    osu_text_flow_add_text(tree, flow, text, &style_caption1(), None);
    if let Some(hint) = hint {
        tree.set_tooltip_text(root, hint);
        // lazer: FormFieldCaption.updateDisplay
        // Use a space to pad the icon drawable, so that it does not have an awkward left margin if it gets pushed to a new line.
        let font = style_caption1();
        tree.text_flow_add_text(flow, "OsuSpriteText", " ", &mut |tree, t| {
            init_osu_sprite_text(tree, t);
            tree.set_font(t, font.clone());
            tree.set_width(t, 5.0);
        });
        let wrapper = tree.text_flow_add_arbitrary_drawable(flow);
        let icon = osu_ui::icons::add_sprite_icon(tree, wrapper, question_circle);
        anchor_origin(tree, icon, Anchor::BOTTOM_LEFT);
        tree.set_size(icon, v2(10.0, 10.0));
        tree.set_y(icon, 1.0);
    }
    root
}

fn caption_colour(p: OverlayColourProvider, disabled: bool) -> ColourInfo {
    col(if disabled { p.background1() } else { p.content2() })
}

// ---- SwitchButton ----

pub struct Switch {
    pub root: NodeId,
    content: NodeId,
    fill: NodeId,
    shown: Cell<Option<(bool, bool, bool)>>,
    p: OverlayColourProvider,
    registered: Cell<bool>,
}

impl Switch {
    /// A `SwitchButton` in the state `on`: the content is full width when on, three quarters when off (`FinishTransforms`).
    pub fn new(tree: &mut Tree, sx: &Sx, parent: NodeId, on: bool) -> Switch {
        let root = named(tree, parent, "SwitchButton");
        tree.set_size(root, v2(56.0, 16.0));
        let content = tree.add(root, Kind::Container);
        tree.set_type_name(content, "CircularContainer");
        anchor_origin(tree, content, Anchor::CENTRE);
        tree.set_relative_size_axes(content, Axes::BOTH);
        tree.set_size(content, v2(if on { 1.0 } else { 0.75 }, 1.0));
        tree.set_border_colour(content, col(Color4::WHITE));
        tree.set_border_thickness(content, 3.2);
        tree.set_masking(content, true);
        tree.set_corner_exponent(content, 2.5);
        let fill = fill_box(tree, content);
        tree.set_always_present(fill, true);
        let s = Switch { root, content, fill, shown: Cell::new(None), p: sx.p, registered: Cell::new(false) };
        // lazer: a `CircularContainer` writes its corner radius in `Update`
        sx.circulars.add(content);
        s.registered.set(true);
        s
    }

    /// The header switch of an `InputSubsection` that cannot be toggled: drawn in the lighter colour of an on switch that does not expand.
    pub fn set_fixed_colours(&self, tree: &mut Tree, colour: Color4) {
        tree.set_colour(self.fill, col(colour));
        tree.set_border_colour(self.content, col(colour));
        tree.set_input(self.root, InputProps::DEFAULT);
        self.shown.set(Some((false, false, true)));
    }

    /// lazer: SwitchButton.updateState
    pub fn update_state(&self, tree: &mut Tree, on: bool, hovered: bool, disabled: bool, first: bool) {
        let key = (on, hovered, disabled);
        if self.shown.get() == Some(key) {
            return;
        }
        self.shown.set(Some(key));
        let p = self.p;
        let mut fill = with_alpha(p.background5(), 0.0);
        let mut border = p.light4();
        if hovered {
            border = p.highlight1();
        } else if on {
            border = darken(p.highlight1(), 0.1);
        }
        if on {
            fill = border;
        }
        if disabled {
            fill = darken(fill, 0.4);
            border = darken(border, 0.4);
        }
        tree.apply_op(self.fill, Op::FadeColour { colour: col(fill), duration: 250.0, easing: Easing::OutQuint });
        tree.set_border_colour(self.content, col(border));
        if on {
            tree.apply_op(self.content, Op::ResizeWidthTo { width: 1.0, duration: 200.0, easing: Easing::OutElasticQuarter });
        } else {
            tree.apply_op(self.content, Op::ResizeWidthTo { width: 0.75, duration: 120.0, easing: Easing::OutExpo });
        }
        if first {
            fin(tree, self.fill);
            fin(tree, self.content);
        }
    }
}

// ---- SettingsRevertToDefaultButton and the item shell ----

pub struct ItemParts {
    pub item: NodeId,
    /// `Container` that holds the control (the second child of the item's row)
    pub control_holder: NodeId,
}

/// What an item shell reads from its control.
pub struct ItemState {
    pub is_default: Box<dyn Fn() -> bool>,
    pub is_disabled: Box<dyn Fn() -> bool>,
    pub set_default: Box<dyn Fn()>,
    /// `Control.MainDrawHeight`
    pub height: f32,
}

/// lazer: SettingsItemV2 (the column with the row of the revert button and the control, and the note).
pub fn settings_item(tree: &mut Tree, input: &mut InputManager, sx: &Sx, parent: NodeId, state: ItemState) -> ItemParts {
    let item = named(tree, parent, "SettingsItemV2");
    tree.set_relative_size_axes(item, Axes::X);
    tree.set_width(item, 1.0);
    tree.set_auto_size_axes(item, Axes::Y);
    let flow = vflow(tree, item);
    tree.set_padding(flow, content_padding());
    let row = tree.add(flow, Kind::Container);
    tree.set_relative_size_axes(row, Axes::X);
    tree.set_width(row, 1.0);
    tree.set_auto_size_axes(row, Axes::Y);
    // the revert button: the framework's `OsuClickableContainer` (HoverClickSounds, then the content)
    let revert = named(tree, row, "SettingsRevertToDefaultButton");
    anchor_origin(tree, revert, Anchor::TOP_RIGHT);
    tree.set_width(revert, 28.0);
    tree.set_height(revert, state.height - 2.0);
    tree.set_masking(revert, true);
    tree.set_corner_radius(revert, 5.0);
    tree.set_corner_exponent(revert, 2.5);
    tree.set_alpha(revert, 0.0);
    let state = Rc::new(state);
    let enabled = Rc::new(Cell::new(true));
    add_hover_sounds(tree, input, revert, HoverSampleSet::Default, true, sx.playback.clone(), enabled);
    let content = tree.add(revert, Kind::Container);
    rel(tree, content, Axes::BOTH);
    let bgbox = fill_box(tree, content);
    tree.set_colour(bgbox, col(sx.p.background3()));
    let icon = sprite_icon(tree, content, sx.glyphs.undo.clone(), 10.0);
    anchor_origin(tree, icon, Anchor::CENTRE);
    tree.set_margin(icon, pad(0.0, 5.0, 0.0, 12.0));
    tree.set_colour(icon, col(sx.p.light1()));
    tree.set_input(revert, InputProps { handle_positional_input: true, accepts_focus: true, ..InputProps::DEFAULT });
    let hovered = Rc::new(Cell::new(false));
    {
        let (st, hov, p) = (state.clone(), hovered.clone(), sx.p);
        input.set_handler(
            revert,
            Box::new(move |tree, _ctx, ev| match &ev.kind {
                EventKind::Hover => {
                    hov.set(true);
                    tree.apply_op(icon, Op::FadeColour { colour: col(p.content2()), duration: 300.0, easing: Easing::OutQuint });
                    tree.apply_op(bgbox, Op::FadeColour { colour: col(p.background2()), duration: 300.0, easing: Easing::OutQuint });
                    false
                }
                EventKind::HoverLost => {
                    hov.set(false);
                    tree.apply_op(icon, Op::FadeColour { colour: col(p.light1()), duration: 300.0, easing: Easing::OutQuint });
                    tree.apply_op(bgbox, Op::FadeColour { colour: col(p.background3()), duration: 300.0, easing: Easing::OutQuint });
                    false
                }
                EventKind::Click { button: MouseButton::Left, .. } => {
                    if !(st.is_disabled)() {
                        (st.set_default)();
                    }
                    true
                }
                _ => false,
            }),
        );
    }
    let holder = tree.add(row, Kind::Container);
    tree.set_relative_size_axes(holder, Axes::X);
    tree.set_width(holder, 1.0);
    tree.set_auto_size_axes(holder, Axes::Y);
    // SettingsNote: not shown (no control here has a note)
    let note = named(tree, flow, "SettingsNote");
    tree.set_relative_size_axes(note, Axes::X);
    tree.set_width(note, 1.0);
    tree.set_auto_size_axes(note, Axes::Y);
    tree.set_alpha(note, 0.0);
    // lazer: `updateDefaultState`: Show() = FadeIn + MoveToX(WIDTH - 10, 200, OutElasticQuarter); Hide() = MoveToX(0, 120, OutExpo), then FadeOut
    let shown: Cell<Option<bool>> = Cell::new(None);
    let st = state.clone();
    sx.poll(move |tree| {
        let show = !(st.is_default)() && !(st.is_disabled)();
        if shown.get() == Some(show) {
            return;
        }
        let first = shown.get().is_none();
        shown.set(Some(show));
        if show {
            tree.apply_op(revert, Op::FadeIn { duration: 0.0, easing: Easing::None });
            tree.apply_op(revert, Op::MoveToX { x: 18.0, duration: 200.0, easing: Easing::OutElasticQuarter });
        } else if !first {
            let m = tree.apply_op(revert, Op::MoveToX { x: 0.0, duration: 120.0, easing: Easing::OutExpo });
            let t = tree.seq_then(m, 0.0);
            tree.seq_append_op(t, Op::FadeOut { duration: 0.0, easing: Easing::None });
        }
        if first {
            fin(tree, revert);
        }
    });
    ItemParts { item, control_holder: holder }
}

// ---- FormCheckBox ----

/// lazer: FormCheckBox in a SettingsItemV2.
pub fn check_box_item(tree: &mut Tree, input: &mut InputManager, sx: &Sx, parent: NodeId, caption: &str, flag: Rc<Flag>) -> NodeId {
    check_box_item_hint(tree, input, sx, parent, caption, None, flag)
}

/// A `FormCheckBox` with `HintText`: the caption shows the hint icon and the item's search terms include the hint (`FilterTerms`).
pub fn check_box_item_hint(tree: &mut Tree, input: &mut InputManager, sx: &Sx, parent: NodeId, caption: &str, hint: Option<&str>, flag: Rc<Flag>) -> NodeId {
    let (f1, f2, f3, f4) = (flag.clone(), flag.clone(), flag.clone(), flag.clone());
    let parts = settings_item(
        tree,
        input,
        sx,
        parent,
        ItemState { is_default: Box::new(move || f1.is_default()), is_disabled: Box::new(move || f4.disabled.get()), set_default: Box::new(move || {
            f2.set_default();
        }), height: 34.0 },
    );
    let mut terms = caption.to_lowercase();
    if let Some(h) = hint {
        terms.push(' ');
        terms.push_str(&h.to_lowercase());
    }
    sx.terms.borrow_mut().push((parts.item, terms));
    let root = named(tree, parts.control_holder, "FormCheckBox");
    tree.set_relative_size_axes(root, Axes::X);
    tree.set_width(root, 1.0);
    tree.set_auto_size_axes(root, Axes::Y);
    let bg = Rc::new(form_control_background(tree, input, sx, root));
    let content = tree.add(root, Kind::Container);
    tree.set_relative_size_axes(content, Axes::X);
    tree.set_width(content, 1.0);
    tree.set_auto_size_axes(content, Axes::Y);
    tree.set_padding(content, pad(9.0, 9.0, 9.0, 9.0));
    let holder = tree.add(content, Kind::Container);
    anchor_origin(tree, holder, Anchor::CENTRE_LEFT);
    tree.set_relative_size_axes(holder, Axes::X);
    tree.set_width(holder, 1.0);
    tree.set_auto_size_axes(holder, Axes::Y);
    tree.set_padding(holder, pad(0.0, 61.0, 0.0, 0.0));
    let cap = form_field_caption_hint(tree, holder, caption, hint, sx.glyphs.question_circle.clone());
    let sw =Rc::new(Switch::new(tree, sx, content, flag.get()));
    anchor_origin(tree, sw.root, Anchor::CENTRE_RIGHT);
    tree.set_input(root, InputProps { handle_positional_input: true, ..InputProps::DEFAULT });
    let hovered = Rc::new(Cell::new(false));
    {
        let (h, f) = (hovered.clone(), f3.clone());
        let ctx_flag = flag.clone();
        let sw2 = sw.clone();
        input.set_handler(
            root,
            Box::new(move |_tree, ctx, ev| match &ev.kind {
                EventKind::Hover => {
                    h.set(true);
                    true
                }
                EventKind::HoverLost => {
                    h.set(false);
                    false
                }
                EventKind::Click { button: MouseButton::Left, .. } => {
                    // OnClick: switchButton.TriggerClick (a user change: the check sample); a disabled bindable stays as it is
                    if !f.disabled.get() {
                        let v = !f.get();
                        f.set(v);
                        ctx.report("sample", if v { "UI/check-on" } else { "UI/check-off" }, &[]);
                    }
                    let _ = (&ctx_flag, &sw2);
                    true
                }
                _ => false,
            }),
        );
    }
    let shown: Cell<Option<(u64, bool, bool)>> = Cell::new(None);
    let first = Cell::new(true);
    sx.poll(move |tree| {
        let dis = flag.disabled.get();
        let key = (flag.version(), hovered.get(), dis);
        if shown.get() == Some(key) {
            return;
        }
        let was = shown.get();
        shown.set(Some(key));
        let is_first = first.replace(false);
        sw.update_state(tree, flag.get(), hovered.get(), dis, is_first);
        tree.set_colour(cap, caption_colour(bg_p(&bg), dis));
        bg.set_style(tree, if dis { VisualStyle::Disabled } else if hovered.get() { VisualStyle::Hovered } else { VisualStyle::Normal });
        if is_first {
            fin(tree, bg.root);
        }
        if was.is_some_and(|(v, _, _)| v != key.0) {
            bg.flash_on_commit(tree);
        }
    });
    root
}

fn bg_p(bg: &Bg) -> OverlayColourProvider {
    bg.p
}

// ---- FormSliderBar ----

pub struct SliderLabel {
    pub format: Box<dyn Fn(f64) -> String>,
    /// the text of the number box (`ToStandardFormattedString`, percent without the sign)
    pub number_text: Box<dyn Fn(f64) -> String>,
}

impl SliderLabel {
    pub fn plain(decimals: usize) -> SliderLabel {
        SliderLabel { format: Box::new(move |v| fmt_num(v, decimals)), number_text: Box::new(move |v| fmt_num(v, decimals)) }
    }

    pub fn percent() -> SliderLabel {
        SliderLabel { format: Box::new(|v| format!("{}%", fmt_num(v * 100.0, 0))), number_text: Box::new(|v| fmt_num(v * 100.0, 0)) }
    }

    /// `v => v == 0 ? CommonStrings.Disabled : FormSliderBar<float>.DefaultLabelFormat(v, true)`
    pub fn percent_or_disabled() -> SliderLabel {
        SliderLabel {
            format: Box::new(|v| if v == 0.0 { crate::lang::tr_current("Disabled").to_string() } else { format!("{}%", fmt_num(v * 100.0, 0)) }),
            number_text: Box::new(|v| fmt_num(v * 100.0, 0)),
        }
    }

    pub fn with_unit(unit: &'static str, decimals: usize) -> SliderLabel {
        SliderLabel { format: Box::new(move |v| format!("{}{unit}", fmt_num(v, decimals))), number_text: Box::new(move |v| fmt_num(v, decimals)) }
    }
}

/// `value.ToStandardFormattedString(maxDecimalDigits)`: at most `decimals` digits, no trailing zeros
pub fn fmt_num(v: f64, decimals: usize) -> String {
    let s = format!("{:.*}", decimals, v);
    if s.contains('.') {
        s.trim_end_matches('0').trim_end_matches('.').to_string()
    } else {
        s
    }
}

const NUB_WIDTH: f32 = 10.0;

/// lazer: FormSliderBar<T> in a SettingsItemV2.
pub fn slider_item(tree: &mut Tree, input: &mut InputManager, sx: &Sx, parent: NodeId, caption: &str, num: Rc<Num>, label: SliderLabel) -> NodeId {
    let (n1, n2, n3) = (num.clone(), num.clone(), num.clone());
    let parts = settings_item(
        tree,
        input,
        sx,
        parent,
        ItemState { is_default: Box::new(move || n1.is_default()), is_disabled: Box::new(move || n3.disabled.get()), set_default: Box::new(move || {
            n2.set_default();
        }), height: 52.0 },
    );
    sx.terms.borrow_mut().push((parts.item, caption.to_lowercase()));
    let root = named(tree, parts.control_holder, "FormSliderBar");
    tree.set_relative_size_axes(root, Axes::X);
    tree.set_width(root, 1.0);
    tree.set_auto_size_axes(root, Axes::Y);
    let bg = Rc::new(form_control_background(tree, input, sx, root));
    let content = tree.add(root, Kind::Container);
    tree.set_relative_size_axes(content, Axes::X);
    tree.set_width(content, 1.0);
    tree.set_auto_size_axes(content, Axes::Y);
    tree.set_padding(content, pad(5.0, 5.0, 5.0, 9.0));
    // the caption column
    let colu = tree.add(content, Kind::FillFlow);
    tree.set_relative_size_axes(colu, Axes::X);
    tree.set_width(colu, 0.5);
    tree.set_auto_size_axes(colu, Axes::Y);
    tree.set_direction(colu, FillDirection::Vertical);
    tree.set_spacing(colu, v2(0.0, 4.0));
    tree.set_padding(colu, pad(4.0, 10.0, 4.0, 0.0));
    let cap = form_field_caption(tree, colu, caption);
    let value_row = tree.add(colu, Kind::Container);
    tree.set_relative_size_axes(value_row, Axes::X);
    tree.set_width(value_row, 1.0);
    tree.set_auto_size_axes(value_row, Axes::Y);
    // the number box (InnerNumberBox): always present, invisible; its text is the value one character per `FallingDownContainer`
    let nb_root = tree.add(value_row, Kind::Container);
    let tb = osu_text_box(tree, nb_root, "InnerNumberBox", sx.p.background5(), 16.0, font(Typeface::Torus, 16.0, FontWeight::Regular), "", sx.p.foreground1(), false);
    rel(tree, tb.root, Axes::X);
    tree.set_height(tb.root, 16.0);
    tree.set_corner_radius(tb.root, 0.0);
    tree.set_alpha(tb.root, 0.0);
    tree.set_always_present(tb.root, true);
    tree.set_alpha(tb.placeholder, 0.0);
    tree.set_position(tb.text_container, v2(0.0, 0.0));
    tree.set_height(tb.text_container, 1.0);
    if let Some(&b) = tree.node(tb.root).children.first() {
        tree.set_colour(b, col(white_a(0.0)));
    }
    let number_flow = tb.text_flow;
    let tb_root_node = tb.root;
    let value_label = text(tree, value_row, "", font(Typeface::Torus, 16.0, FontWeight::Regular));
    tree.set_type_name(value_label, "TruncatingSpriteText");
    tree.set_relative_size_axes(value_label, Axes::X);
    tree.set_width(value_label, 1.0);
    tree.set_truncate(value_label, true);
    tree.set_padding(value_label, pad(0.0, 5.0, 0.0, 0.0));
    // InnerSlider
    let slider = named(tree, content, "InnerSlider");
    anchor_origin(tree, slider, Anchor::CENTRE_RIGHT);
    tree.set_relative_size_axes(slider, Axes::X);
    tree.set_width(slider, 0.5);
    tree.set_height(slider, 40.0);
    tree.set_input(slider, InputProps { handle_positional_input: true, accepts_focus: true, ..InputProps::DEFAULT });
    let boxes = tree.add(slider, Kind::Container);
    rel(tree, boxes, Axes::BOTH);
    tree.set_masking(boxes, true);
    tree.set_corner_radius(boxes, 5.0);
    let left_box = fill_box(tree, boxes);
    anchor_origin(tree, left_box, Anchor::CENTRE_LEFT);
    let right_box = fill_box(tree, boxes);
    anchor_origin(tree, right_box, Anchor::CENTRE_RIGHT);
    tree.set_colour(right_box, col(sx.p.background5()));
    let nub_holder = tree.add(slider, Kind::Container);
    rel(tree, nub_holder, Axes::BOTH);
    tree.set_padding(nub_holder, pad(0.0, NUB_WIDTH / 2.0, 0.0, NUB_WIDTH / 2.0));
    let nub = named(tree, nub_holder, "InnerSliderNub");
    tree.set_masking(nub, true);
    tree.set_corner_exponent(nub, 2.5);
    tree.set_width(nub, NUB_WIDTH);
    tree.set_relative_size_axes(nub, Axes::Y);
    tree.set_height(nub, 1.0);
    tree.set_relative_position_axes(nub, Axes::X);
    tree.set_origin(nub, Anchor::TOP_CENTRE);
    let nub_box = fill_box(tree, nub);
    let _ = nub_box;
    sx.circulars.add(nub);
    let default_line = circle(tree, nub_holder, &sx.circulars);
    tree.set_anchor(default_line, Anchor::CENTRE_LEFT);
    tree.set_origin(default_line, Anchor::CENTRE);
    tree.set_colour(default_line, col(sx.p.content2()));
    tree.set_blending(default_line, BlendingParameters::ADDITIVE);
    tree.set_alpha(default_line, 0.3);
    tree.set_size(default_line, v2(4.0, 4.0));
    tree.set_relative_position_axes(default_line, Axes::X);

    // state
    let hovered = Rc::new(Cell::new(false));
    let dragging = Rc::new(Cell::new(false));
    let slider_hot = Rc::new(Cell::new(false));
    let rel_at_down: Rc<Cell<Option<f32>>> = Rc::new(Cell::new(None));
    let handle_click = Rc::new(Cell::new(false));
    {
        let h = hovered.clone();
        tree.set_input(root, InputProps { handle_positional_input: true, ..InputProps::DEFAULT });
        input.set_handler(
            root,
            Box::new(move |_tree, _ctx, ev| match &ev.kind {
                EventKind::Hover => {
                    h.set(true);
                    true
                }
                EventKind::HoverLost => {
                    h.set(false);
                    false
                }
                EventKind::Click { .. } => true,
                _ => false,
            }),
        );
    }
    // the nub: a click is handled so that a double click arrives, which resets to default
    {
        let n = num.clone();
        tree.set_input(nub, InputProps { handle_positional_input: true, ..InputProps::DEFAULT });
        input.set_handler(
            nub,
            Box::new(move |_tree, _ctx, ev| match &ev.kind {
                EventKind::Click { .. } => true,
                EventKind::DoubleClick { .. } => {
                    n.set_default();
                    true
                }
                _ => false,
            }),
        );
    }
    let range_padding = NUB_WIDTH / 2.0;
    {
        let (n, hot, drag, rad, hc) = (num.clone(), slider_hot.clone(), dragging.clone(), rel_at_down.clone(), handle_click.clone());
        let sound = crate::slider_sound::SliderSound::default();
        let apply = move |tree: &mut Tree, ctx: &mut HandlerCtx, n: &Rc<Num>, ev: &UiEvent, down: Option<Vec2>, rad: Option<f32>| {
            let local = tree.to_local_space(slider, ev.mouse_position);
            let width = tree.draw_size(slider).x;
            let usable = width - 2.0 * range_padding;
            let mut x = local.x - range_padding;
            if let (Some(r), Some(d)) = (rad, down) {
                let dl = tree.to_local_space(slider, d);
                x = r * usable + (local.x - dl.x);
            }
            n.set_proportional((x / usable) as f64, 0.0);
            if !n.disabled.get() && let Some(sample) = sound.adjust(ev.time, n.get(), n.normalized()) {
                sample.report(ctx);
            }
        };
        input.set_handler(
            slider,
            Box::new(move |tree, ctx, ev| {
                match &ev.kind {
                    EventKind::Hover => {
                        hot.set(true);
                        false
                    }
                    EventKind::HoverLost => {
                        hot.set(false);
                        false
                    }
                    EventKind::MouseDown { button: MouseButton::Left, .. } => {
                        if drag.get() {
                            return true;
                        }
                        if tree.receive_positional_input_at(nub, ev.mouse_position) {
                            let (min, max, val) = (n.min() as f32, n.max() as f32, n.get() as f32);
                            rad.set(Some((val - min) / (max - min)));
                            hc.set(false);
                        } else {
                            hc.set(true);
                            rad.set(None);
                        }
                        true
                    }
                    EventKind::Click { button: MouseButton::Left, .. } => {
                        if hc.get() {
                            apply(tree, ctx, &n, ev, None, None);
                        }
                        true
                    }
                    EventKind::DragStart { button: MouseButton::Left, down_position } => {
                        if let Some(d) = down_position {
                            let diff = *d - ev.mouse_position;
                            if diff.x.abs() < diff.y.abs() {
                                hc.set(false);
                                return false;
                            }
                        }
                        drag.set(true);
                        ctx.change_focus(Some(slider));
                        apply(tree, ctx, &n, ev, *down_position, rad.get());
                        true
                    }
                    EventKind::Drag { down_position, .. } => {
                        apply(tree, ctx, &n, ev, *down_position, rad.get());
                        false
                    }
                    EventKind::DragEnd { .. } => {
                        drag.set(false);
                        false
                    }
                    EventKind::KeyDown { key, .. } => {
                        if !hot.get() {
                            return false;
                        }
                        let s = (n.max() - n.min()) / 20.0;
                        match key.name() {
                            "Right" => n.add(s),
                            "Left" => n.add(-s),
                            _ => return false,
                        };
                        true
                    }
                    _ => false,
                }
            }),
        );
    }
    // state polling: value, hover and drag
    let label = Rc::new(label);
    set_value_texts(tree, value_label, number_flow, &label, num.get());
    // lazer: OsuSliderBar.TooltipText (FormSliderBar.InnerSlider: `TooltipFormat`, which is `LabelFormat` unless given): the value in the label's format
    {
        let (label, num) = (label.clone(), num.clone());
        tree.set_tooltip(slider, Some(osu_ui::tooltip::TooltipProvider::new(move || Some(osu_ui::tooltip::TooltipContent::Text((label.format)(num.get()))))));
    }
    // (value version, hovered, dragging, slider hot, disabled)
    #[allow(clippy::type_complexity)]
    let state_key: Cell<Option<(u64, bool, bool, bool, bool)>> = Cell::new(None);
    let first = Cell::new(true);
    let p = sx.p;
    sx.poll(move |tree| {
        let dis = num.disabled.get();
        let key = (num.version(), hovered.get(), dragging.get(), slider_hot.get(), dis);
        if state_key.get() == Some(key) {
            return;
        }
        let was = state_key.get();
        state_key.set(Some(key));
        let is_first = first.replace(false);
        let v = num.get();
        // value text, number box characters (the first ones were made with the control)
        if !is_first {
            set_value_texts(tree, value_label, number_flow, &label, v);
        }
        // lazer: `updateState` colours
        let lit = hovered.get() || slider_hot.get() || dragging.get();
        tree.set_colour(cap, col(if dis { p.background1() } else { p.content2() }));
        tree.set_colour(value_label, col(if dis { p.background1() } else { p.content1() }));
        // the number box is hidden (`TextBox.Alpha = 0`), but its colour follows the state too
        tree.set_colour(tb_root_node, col(if dis { p.background1() } else { Color4::WHITE }));
        bg.set_style(tree, if dis { VisualStyle::Disabled } else if lit { VisualStyle::Hovered } else { VisualStyle::Normal });
        let (mut nub_colour, line_colour) = if slider_hot.get() || dragging.get() { (p.highlight1(), crate::hud::util::darken(p.content1(), -0.4)) } else { (darken(p.highlight1(), 0.1), p.content2()) };
        let mut left_colour = p.light4();
        if dis {
            nub_colour = darken(nub_colour, 0.4);
            left_colour = darken(left_colour, 0.4);
        }
        tree.apply_op(left_box, Op::FadeColour { colour: col(left_colour), duration: 250.0, easing: Easing::OutQuint });
        tree.apply_op(nub, Op::FadeColour { colour: col(nub_colour), duration: 250.0, easing: Easing::OutQuint });
        tree.apply_op(default_line, Op::FadeColour { colour: col(line_colour), duration: 250.0, easing: Easing::OutQuint });
        // UpdateValue: the nub moves, the left box follows it, the default marker grows when the value is not the default
        let norm = num.normalized();
        if was.map(|k| k.0) != Some(key.0) {
            tree.apply_op(nub, Op::MoveToX { x: norm, duration: 250.0, easing: Easing::OutElasticQuarter });
            let d = num.default_value();
            let dn = ((d - num.min()) / (num.max() - num.min())) as f32;
            tree.set_x(default_line, dn);
            tree.apply_op(default_line, Op::ResizeHeightTo { height: if num.is_default() { 28.0 } else { 6.0 }, duration: 250.0, easing: Easing::OutElasticQuarter });
            if was.is_some() {
                bg.flash_on_commit(tree);
            }
        }
        if is_first {
            fin(tree, bg.root);
            fin(tree, nub);
            fin(tree, left_box);
            fin(tree, default_line);
        }
    });
    // the left box is the nub's position plus the range padding, as a fraction of the slider (the framework's `RoundedSliderBar` does the same for the
    // `Nub`); drawn each frame from the nub's own position so the elastic move carries it
    let nub_pos = nub;
    sx.poll(move |tree| {
        let w = tree.draw_size(slider).x;
        if w <= 0.0 {
            return;
        }
        let x = tree.node(nub_pos).position.x;
        let frac = ((x * (w - 2.0 * range_padding)) + range_padding) / w;
        tree.set_width(left_box, frac.clamp(0.0, 1.0));
        tree.set_width(right_box, (1.0 - frac).clamp(0.0, 1.0));
    });
    root
}

/// The value label and the characters of the (hidden) number box, one `FallingDownContainer` each.
fn set_value_texts(tree: &mut Tree, value_label: NodeId, number_flow: NodeId, label: &SliderLabel, v: f64) {
    tree.set_text(value_label, &(label.format)(v));
    let kids: Vec<NodeId> = tree.node(number_flow).children.clone();
    for k in kids {
        tree.remove(k);
    }
    for ch in (label.number_text)(v).chars() {
        let c = tree.add(number_flow, Kind::Container);
        tree.set_type_name(c, "FallingDownContainer");
        tree.set_auto_size_axes(c, Axes::BOTH);
        crate::hud::util::osu_text(tree, c, &ch.to_string(), font(Typeface::Torus, 16.0, FontWeight::Regular));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn settings_drag_ticks_only_for_a_new_sounded_value_after_30_ms() {
        let mut tree = Tree::new();
        let root = tree.root();
        tree.set_size(root, v2(800.0, 100.0));
        let mut input = InputManager::new();
        let sx = Sx {
            p: OverlayColourProvider::BLUE,
            circulars: Circulars::default(),
            playback: Default::default(),
            glyphs: Default::default(),
            pollers: Default::default(),
            terms: Default::default(),
        };
        let num = Num::new(0.0, 0.0, 0.0, 100.0, 1.0, false);
        let form = slider_item(&mut tree, &mut input, &sx, root, "Test", num.clone(), SliderLabel::plain(0));
        sx.run_pollers(&mut tree);
        tree.update();
        let slider = tree.node(form).children.iter().flat_map(|&node| &tree.node(node).children).copied().find(|&node| tree.node(node).type_name == Some("InnerSlider")).unwrap();
        let at = |portion| Input::MouseMove(tree.to_screen_space(slider, v2(tree.draw_size(slider).x * portion, 20.0)));
        let [start, first, second, third, near_second] = [0.2, 0.35, 0.55, 0.75, 0.5501].map(at);
        let ticks = Rc::new(Cell::new(0));
        let count = ticks.clone();
        input.set_sink(move |trace| {
            if trace.kind == "sample" && trace.event == "UI/notch-tick" {
                count.set(count.get() + 1);
            }
        });
        input.update(&mut tree, 90.0, &[start, Input::MouseButton(MouseButton::Left, true)]);
        input.update(&mut tree, 100.0, &[first]);
        let sounded_value = num.get();
        assert_eq!(ticks.get(), 1);
        input.update(&mut tree, 130.0, &[second]);
        assert_ne!(num.get(), sounded_value);
        assert_eq!(ticks.get(), 1);
        input.update(&mut tree, 140.0, &[first]);
        assert_eq!(num.get(), sounded_value);
        assert_eq!(ticks.get(), 1);
        input.update(&mut tree, 141.0, &[third]);
        assert_eq!(ticks.get(), 2);
        input.update(&mut tree, 145.0, &[second]);
        let unsounded_value = num.get();
        assert_eq!(ticks.get(), 2);
        input.update(&mut tree, 175.0, &[near_second]);
        assert_eq!(num.get(), unsounded_value);
        assert_eq!(ticks.get(), 3);
    }
}

