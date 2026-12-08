//! The controls of the player loader's settings groups: bindables, `Nub`, `OsuCheckbox`, `RoundedSliderBar`,
//! `RevertToDefaultButton`, `IconButton` and `LoadingLayer`, ported onto `osu-ui`.
//!
//! lazer: osu.Game/Graphics/UserInterface/Nub.cs, OsuCheckbox.cs, RoundedSliderBar.cs, OsuSliderBar.cs, IconButton.cs,
//! LoadingLayer.cs, LoadingSpinner.cs; osu.Game/Overlays/RevertToDefaultButton.cs; osu-framework Graphics/UserInterface/SliderBar.cs,
//! Bindables/BindableNumber.cs
//!
//! shortcut: the bindables are plain cells the controls poll once per frame (lazer's `BindValueChanged` + `Scheduler.AddOnce`); a change is
//! written to the control in the frame it is seen, which is the frame lazer's scheduled update would run it in.

use super::events::{Outbox, PlayerLoaderEvent};
use crate::colour::{multiply, opacity};
use crate::hover::{add_hover_sounds, HoverSampleSet, LastHoverPlayback};
use crate::main_menu::beat::{BeatSource, BeatSynced};
use crate::report::Reporter;
use crate::song_select::theme::{from_hsl, OverlayColourProvider};
use crate::song_select::ui::*;
use crate::text::{add_osu_text_flow, osu_text_flow_add_text};
use osu_ui::*;
use std::cell::{Cell, RefCell};
use std::rc::Rc;

/// `OverlayColourScheme.Purple` (the loader's cached `OverlayColourProvider`)
pub const PURPLE: OverlayColourProvider = OverlayColourProvider { hue: 255 };

/// `OverlayColourProvider.Colour0`
pub fn colour0(p: OverlayColourProvider) -> Color4 {
    from_hsl(p.hue as f32 / 360.0, 1.0, 0.8, 1.0)
}

/// `OverlayColourProvider.Background5` (`getColour(0.1f, 0.15f)`)
pub fn background5(p: OverlayColourProvider) -> Color4 {
    from_hsl(p.hue as f32 / 360.0, 0.1, 0.15, 1.0)
}

/// `OsuColour.Yellow`
pub fn yellow() -> Color4 {
    hex_colour("ffcc22")
}
pub fn yellow_lighter() -> Color4 {
    hex_colour("ffffdd")
}
pub fn yellow_dark() -> Color4 {
    hex_colour("eeaa00")
}
pub fn pink_darker() -> Color4 {
    hex_colour("bb1177")
}

/// framework: Color4Extensions.Lighten
pub fn lighten(c: Color4, amount: f32) -> Color4 {
    multiply(c, 1.0 + amount)
}

// ---- bindables ----

/// A change listener of a bindable.
type Listener<T> = Box<dyn Fn(T)>;

/// A `BindableNumber<T>` (`double` or `float`) with the config's range, default and precision.
pub struct Num {
    value: Cell<f64>,
    default: Cell<f64>,
    min: f64,
    max: f64,
    precision: f64,
    single: bool,
    pub disabled: Cell<bool>,
    version: Cell<u64>,
    listener: RefCell<Option<Listener<f64>>>,
}

impl Num {
    /// `BindableNumber<T>.Precision`
    pub fn precision(&self) -> f64 {
        self.precision
    }

    pub fn new(value: f64, default: f64, min: f64, max: f64, precision: f64, single: bool) -> Rc<Num> {
        // a `float` bindable holds floats: the default is the one the value is compared with
        let (value, default) = if single { (value as f32 as f64, default as f32 as f64) } else { (value, default) };
        Rc::new(Num { value: Cell::new(value), default: Cell::new(default), min, max, precision, single, disabled: Cell::new(false), version: Cell::new(0), listener: RefCell::new(None) })
    }

    pub fn get(&self) -> f64 {
        self.value.get()
    }

    pub fn version(&self) -> u64 {
        self.version.get()
    }

    pub fn is_default(&self) -> bool {
        self.value.get() == self.default.get()
    }

    pub fn default_value(&self) -> f64 {
        self.default.get()
    }

    /// The host changes what "default" is (the app's own default).
    pub fn set_default_value(&self, d: f64) {
        self.default.set(if self.single { d as f32 as f64 } else { d });
    }

    /// The host moves the value with no change event (the value is clamped and rounded as `set`).
    pub fn set_silent(&self, v: f64) {
        let mut v = v.clamp(self.min, self.max);
        if self.precision > 0.0 {
            v = (v / self.precision).round_ties_even() * self.precision;
            v = (v * 1e9).round() / 1e9;
            v = v.clamp(self.min, self.max);
        }
        if self.single {
            v = v as f32 as f64;
        }
        if v != self.value.get() {
            self.value.set(v);
            self.version.set(self.version.get() + 1);
        }
    }

    pub fn min(&self) -> f64 {
        self.min
    }

    pub fn max(&self) -> f64 {
        self.max
    }

    pub fn is_f32(&self) -> bool {
        self.single
    }

    /// Called with the new value whenever it changes (lazer's `ValueChanged`).
    pub fn on_change(&self, f: impl Fn(f64) + 'static) {
        *self.listener.borrow_mut() = Some(Box::new(f));
    }

    /// framework: `BindableNumber<T>.Value` setter: clamped to the range and rounded to the precision (half to even).
    pub fn set(&self, v: f64) -> bool {
        // framework: a disabled bindable refuses a new value
        if self.disabled.get() {
            return false;
        }
        let mut v = v.clamp(self.min, self.max);
        if self.precision > 0.0 {
            v = (v / self.precision).round_ties_even() * self.precision;
            // the framework rounds in decimal: drop the binary noise
            v = (v * 1e9).round() / 1e9;
            v = v.clamp(self.min, self.max);
        }
        if self.single {
            v = v as f32 as f64;
        }
        if v == self.value.get() {
            return false;
        }
        self.value.set(v);
        self.version.set(self.version.get() + 1);
        if let Some(l) = self.listener.borrow().as_ref() {
            l(v);
        }
        true
    }

    pub fn add(&self, d: f64) -> bool {
        self.set(self.value.get() + d)
    }

    pub fn set_default(&self) {
        if !self.disabled.get() {
            self.set(self.default.get());
        }
    }

    /// `BindableNumber<T>.NormalizedValue` (a `float`)
    pub fn normalized(&self) -> f32 {
        let (min, max, v) = (self.min as f32, self.max as f32, self.value.get() as f32);
        if max == min {
            return 0.0;
        }
        (v - min) / (max - min)
    }

    /// `BindableNumber<T>.SetProportional(amount, snap)`
    pub fn set_proportional(&self, amount: f64, snap: f64) {
        let min = self.min;
        let max = self.max;
        let mut value = min + (max - min) * amount;
        if snap > 0.0 {
            value = (value / snap).round_ties_even() * snap;
        }
        self.set(value);
    }
}

/// A `BindableBool` from the config.
pub struct Flag {
    value: Cell<bool>,
    default: Cell<bool>,
    pub disabled: Cell<bool>,
    version: Cell<u64>,
    listener: RefCell<Option<Listener<bool>>>,
}

impl Flag {
    pub fn new(value: bool, default: bool) -> Rc<Flag> {
        Rc::new(Flag { value: Cell::new(value), default: Cell::new(default), disabled: Cell::new(false), version: Cell::new(0), listener: RefCell::new(None) })
    }

    pub fn get(&self) -> bool {
        self.value.get()
    }

    pub fn is_default(&self) -> bool {
        self.value.get() == self.default.get()
    }

    pub fn default_value(&self) -> bool {
        self.default.get()
    }

    pub fn set_default_value(&self, d: bool) {
        self.default.set(d);
    }

    /// The host moves the value with no change event.
    pub fn set_silent(&self, v: bool) {
        if v != self.value.get() {
            self.value.set(v);
            self.version.set(self.version.get() + 1);
        }
    }

    pub fn version(&self) -> u64 {
        self.version.get()
    }

    pub fn on_change(&self, f: impl Fn(bool) + 'static) {
        *self.listener.borrow_mut() = Some(Box::new(f));
    }

    pub fn set(&self, v: bool) -> bool {
        if self.disabled.get() || v == self.value.get() {
            return false;
        }
        self.value.set(v);
        self.version.set(self.version.get() + 1);
        if let Some(l) = self.listener.borrow().as_ref() {
            l(v);
        }
        true
    }

    pub fn set_default(&self) {
        if !self.disabled.get() {
            self.set(self.default.get());
        }
    }
}

/// What `RevertToDefaultButton` and the controls share of a bindable.
#[derive(Clone)]
pub enum Bound {
    Num(Rc<Num>),
    Flag(Rc<Flag>),
    /// any other bindable (a dropdown's, a number box's)
    Custom(Rc<dyn CustomBound>),
}

/// A bindable that is neither a number nor a flag, for `RevertToDefaultButton`.
pub trait CustomBound {
    fn is_default(&self) -> bool;
    fn disabled(&self) -> bool {
        false
    }
    fn set_default(&self);
}

impl Bound {
    pub fn is_default(&self) -> bool {
        match self {
            Bound::Num(n) => n.is_default(),
            Bound::Flag(f) => f.is_default(),
            Bound::Custom(c) => c.is_default(),
        }
    }

    pub fn disabled(&self) -> bool {
        match self {
            Bound::Num(n) => n.disabled.get(),
            Bound::Flag(f) => f.disabled.get(),
            Bound::Custom(c) => c.disabled(),
        }
    }

    pub fn set_default(&self) {
        match self {
            Bound::Num(n) => n.set_default(),
            Bound::Flag(f) => f.set_default(),
            Bound::Custom(c) => c.set_default(),
        }
    }
}

/// The glyphs the controls draw.
#[derive(Clone, Default)]
pub struct LoaderGlyphs {
    pub undo: Option<Texture>,
    pub bars: Option<Texture>,
    pub circle_notch: Option<Texture>,
    /// `Icons/BeatmapDetails/mod-icon-extender` (`ModIcon.extendedBackground`)
    pub mod_extender: Option<Texture>,
}

impl LoaderGlyphs {
    pub fn load(assets: &std::path::Path) -> LoaderGlyphs {
        let mod_extender = TextureStore::new(assets, "resources", 2.0).get("Icons/BeatmapDetails/mod-icon-extender");
        let Ok(mut store) = icons::IconStore::load(assets) else { return LoaderGlyphs { mod_extender, ..LoaderGlyphs::default() } };
        LoaderGlyphs { undo: store.solid('\u{f0e2}'), bars: store.solid('\u{f0c9}'), circle_notch: store.solid('\u{f1ce}'), mod_extender }
    }
}

/// What the builders share.
#[derive(Clone)]
pub struct Env {
    pub circulars: Circulars,
    pub glyphs: LoaderGlyphs,
    pub playback: LastHoverPlayback,
    pub out: Outbox,
    pub provider: OverlayColourProvider,
}

fn centre(tree: &mut Tree, n: NodeId) {
    tree.set_anchor(n, Anchor::CENTRE);
    tree.set_origin(n, Anchor::CENTRE);
}

fn rel(tree: &mut Tree, n: NodeId, axes: Axes) {
    tree.set_relative_size_axes(n, axes);
    if axes.has(Axes::X) {
        tree.set_width(n, 1.0);
    }
    if axes.has(Axes::Y) {
        tree.set_height(n, 1.0);
    }
}

// ---- Nub ----

const NUB_HEIGHT: f32 = 15.0;
pub const NUB_EXPANDED_SIZE: f32 = 50.0;
const NUB_BORDER_WIDTH: f32 = 3.0;

/// lazer: Nub (the checkbox's and the slider's handle).
pub struct Nub {
    pub root: NodeId,
    main: NodeId,
    fill: NodeId,
    accent: Color4,
    glowing_accent: Color4,
    glow: Color4,
    glowing: bool,
    current: Option<bool>,
}

impl Nub {
    /// `new Nub(expandedSize)` with the Yellow accents of the player settings, `load` done.
    pub fn new(tree: &mut Tree, env: &Env, parent: NodeId, type_name: &'static str) -> Nub {
        let root = tree.add(parent, Kind::Container);
        tree.set_type_name(root, type_name);
        tree.set_size(root, v2(NUB_EXPANDED_SIZE, NUB_HEIGHT));
        let main = tree.add(root, Kind::Container);
        tree.set_type_name(main, "CircularContainer");
        tree.set_border_colour(main, ColourInfo::from_color4(Color4::WHITE));
        tree.set_border_thickness(main, NUB_BORDER_WIDTH);
        tree.set_masking(main, true);
        rel(tree, main, Axes::BOTH);
        tree.set_anchor(main, Anchor::TOP_CENTRE);
        tree.set_origin(main, Anchor::TOP_CENTRE);
        env.circulars.add(main);
        let fill = fill_box(tree, main);
        tree.set_alpha(fill, 0.0);
        tree.set_always_present(fill, true);
        let (accent, glowing_accent, glow) = (yellow(), yellow_lighter(), yellow_dark());
        tree.set_colour(main, ColourInfo::from_color4(accent));
        tree.set_edge_effect(main, EdgeEffect { kind: EdgeEffectType::Glow, radius: 8.0, roundness: 4.0, offset: Vec2::ZERO, colour: opacity(glow, 0.0), hollow: false });
        Nub { root, main, fill, accent, glowing_accent, glow, glowing: false, current: None }
    }

    pub fn main(&self) -> NodeId {
        self.main
    }

    /// `onCurrentValueChanged`: the fill, the width and the border follow `filled`.
    pub fn set_current(&mut self, tree: &mut Tree, filled: bool) {
        if self.current == Some(filled) {
            return;
        }
        self.current = Some(filled);
        let duration = 200.0;
        tree.apply_op(self.fill, Op::FadeTo { alpha: if filled { 1.0 } else { 0.0 }, duration, easing: Easing::OutQuint });
        if filled {
            tree.apply_op(self.main, Op::ResizeWidthTo { width: 1.0, duration, easing: Easing::OutElasticHalf });
            tree.apply_op(self.main, Op::BorderThicknessTo { thickness: 8.5, duration, easing: Easing::OutElasticHalf });
        } else {
            tree.apply_op(self.main, Op::ResizeWidthTo { width: 0.75, duration, easing: Easing::OutQuint });
            tree.apply_op(self.main, Op::BorderThicknessTo { thickness: NUB_BORDER_WIDTH, duration, easing: Easing::OutQuint });
        }
    }

    /// `Nub.Glowing`
    pub fn set_glowing(&mut self, tree: &mut Tree, value: bool) {
        self.glowing = value;
        let main = self.main;
        if value {
            let s = tree.apply_op(main, Op::FadeColour { colour: ColourInfo::from_color4(lighten(self.glowing_accent, 0.5)), duration: 40.0, easing: Easing::OutQuint });
            let s = tree.seq_then(s, 0.0);
            tree.seq_append_op(s, Op::FadeColour { colour: ColourInfo::from_color4(self.glowing_accent), duration: 800.0, easing: Easing::OutQuint });
            let s = tree.apply_op(main, Op::FadeEdgeEffectColourTo { colour: opacity(Color4::WHITE, 0.1), duration: 40.0, easing: Easing::OutQuint });
            let s = tree.seq_then(s, 0.0);
            tree.seq_append_op(s, Op::FadeEdgeEffectColourTo { colour: opacity(self.glow, 0.1), duration: 800.0, easing: Easing::OutQuint });
        } else {
            tree.apply_op(main, Op::FadeEdgeEffectColourTo { colour: opacity(self.glow, 0.0), duration: 800.0, easing: Easing::OutQuint });
            tree.apply_op(main, Op::FadeColour { colour: ColourInfo::from_color4(self.accent), duration: 800.0, easing: Easing::OutQuint });
        }
    }

    pub fn glowing(&self) -> bool {
        self.glowing
    }
}

// ---- checkbox ----

/// `PlayerCheckbox` item: the checkbox control (`PlayerCheckboxControl`) of a `SettingsCheckbox`.
pub struct CheckboxControl {
    pub root: NodeId,
    pub nub: Rc<RefCell<Nub>>,
    pub flag: Rc<Flag>,
}

impl CheckboxControl {
    /// `new PlayerCheckboxControl { LabelText = label }` in `parent`, bound to `flag`.
    pub fn new(tree: &mut Tree, input: &mut InputManager, env: &Env, parent: NodeId, label: &str, flag: Rc<Flag>) -> CheckboxControl {
        let root = tree.add(parent, Kind::Container);
        tree.set_type_name(root, "PlayerCheckboxControl");
        tree.set_auto_size_axes(root, Axes::Y);
        tree.set_relative_size_axes(root, Axes::X);
        tree.set_width(root, 1.0);
        tree.set_input(root, InputProps { handle_positional_input: true, ..InputProps::DEFAULT });
        let flow = add_osu_text_flow(tree, root);
        tree.set_text_flow_auto_size_axes(flow, Axes::Y);
        tree.set_relative_size_axes(flow.outer, Axes::X);
        tree.set_width(flow.outer, 1.0);
        tree.set_padding(flow.outer, MarginPadding { right: NUB_EXPANDED_SIZE + 10.0, ..MarginPadding::default() });
        osu_text_flow_add_text(tree, flow, label, &crate::song_select::ui::style_body(), None);
        let nub = Nub::new(tree, env, root, "Nub");
        tree.set_anchor(nub.root, Anchor::CENTRE_RIGHT);
        tree.set_origin(nub.root, Anchor::CENTRE_RIGHT);
        let nub = Rc::new(RefCell::new(nub));
        add_hover_sounds(tree, input, root, HoverSampleSet::Default, false, env.playback.clone(), Rc::new(Cell::new(true)));
        let n = nub.clone();
        let f = flag.clone();
        let out = env.out.clone();
        input.set_handler(
            root,
            Box::new(move |tree, ctx, ev| match &ev.kind {
                EventKind::Hover => {
                    n.borrow_mut().set_glowing(tree, true);
                    false
                }
                EventKind::HoverLost => {
                    n.borrow_mut().set_glowing(tree, false);
                    false
                }
                // framework: Checkbox.OnClick toggles; OsuCheckbox.OnUserChange plays the check sample
                EventKind::Click { .. } => {
                    if f.disabled.get() {
                        return true;
                    }
                    let v = !f.get();
                    f.set(v);
                    n.borrow_mut().set_current(tree, v);
                    let name = if v { "UI/check-on" } else { "UI/check-off" };
                    let p = crate::report::SamplePlay::new(name);
                    p.report(ctx);
                    out.push(PlayerLoaderEvent::Sound(p));
                    true
                }
                _ => false,
            }),
        );
        CheckboxControl { root, nub, flag }
    }

    /// Applies a change of the bindable that did not come from a click.
    pub fn sync(&self, tree: &mut Tree, _now: f64) {
        let v = self.flag.get();
        let mut nub = self.nub.borrow_mut();
        if nub.current != Some(v) {
            nub.set_current(tree, v);
        }
    }

    pub fn update(&self, tree: &mut Tree, now: f64) {
        self.sync(tree, now);
    }
}

// ---- slider bar ----

/// The text a slider's tooltip shows for a value, when it is not the standard one.
type TooltipFormat = Rc<RefCell<Option<Rc<dyn Fn(f64) -> String>>>>;

/// lazer: RoundedSliderBar<T> as `PlayerSliderBar<T>.SliderBar`.
pub struct SliderBar {
    pub root: NodeId,
    pub nub: Rc<RefCell<Nub>>,
    nub_container: NodeId,
    left_box: NodeId,
    right_box: NodeId,
    pub num: Rc<Num>,
    range_padding: f32,
    shown: Cell<Option<u64>>,
    /// lazer: `OsuSliderBar.DisplayAsPercentage` (the tooltip shows 0-1 as 0-100%)
    display_as_percentage: Rc<Cell<bool>>,
    /// a slider that overrides `TooltipText` (the offset slider): the text of the value
    tooltip_format: TooltipFormat,
}

struct SliderState {
    dragging: Cell<bool>,
    hovered: Cell<bool>,
    relative_at_mouse_down: Cell<Option<f32>>,
    handle_click: Cell<bool>,
    keyboard_step: f32,
    sound: crate::slider_sound::SliderSound,
}

impl SliderBar {
    /// `new SliderBar { RelativeSizeAxes = X }` with `Current = num`.
    pub fn new(tree: &mut Tree, input: &mut InputManager, env: &Env, parent: NodeId, type_name: &'static str, num: Rc<Num>, keyboard_step: f32) -> SliderBar {
        let range_padding = NUB_EXPANDED_SIZE / 2.0;
        let root = named(tree, parent, type_name);
        tree.set_relative_size_axes(root, Axes::X);
        tree.set_width(root, 1.0);
        tree.set_height(root, NUB_HEIGHT);
        tree.set_input(root, InputProps { handle_positional_input: true, accepts_focus: true, ..InputProps::DEFAULT });
        let outer = tree.add(root, Kind::Container);
        tree.set_relative_size_axes(outer, Axes::X);
        tree.set_width(outer, 1.0);
        tree.set_auto_size_axes(outer, Axes::Y);
        tree.set_anchor(outer, Anchor::CENTRE_LEFT);
        tree.set_origin(outer, Anchor::CENTRE_LEFT);
        tree.set_padding(outer, MarginPadding { left: 2.0, right: 2.0, ..MarginPadding::default() });
        let main = tree.add(outer, Kind::Container);
        tree.set_type_name(main, "CircularContainer");
        tree.set_relative_size_axes(main, Axes::X);
        tree.set_width(main, 1.0);
        tree.set_auto_size_axes(main, Axes::Y);
        tree.set_anchor(main, Anchor::CENTRE_LEFT);
        tree.set_origin(main, Anchor::CENTRE_LEFT);
        tree.set_masking(main, true);
        tree.set_corner_radius(main, 5.0);
        env.circulars.add(main);
        let left_box = box_node5(tree, main, Anchor::CENTRE_LEFT, yellow());
        let right_box = box_node5(tree, main, Anchor::CENTRE_RIGHT, background5(env.provider));
        let nub_container = tree.add(root, Kind::Container);
        rel(tree, nub_container, Axes::BOTH);
        tree.set_padding(nub_container, MarginPadding { left: range_padding, right: range_padding, ..MarginPadding::default() });
        let mut nub = Nub::new(tree, env, nub_container, "SliderNub");
        tree.set_origin(nub.root, Anchor::TOP_CENTRE);
        tree.set_relative_position_axes(nub.root, Axes::X);
        nub.set_current(tree, true);
        let nub = Rc::new(RefCell::new(nub));
        let enabled = Rc::new(Cell::new(true));
        add_hover_sounds(tree, input, root, HoverSampleSet::Default, true, env.playback.clone(), enabled);
        let state = Rc::new(SliderState {
            dragging: Cell::new(false),
            hovered: Cell::new(false),
            relative_at_mouse_down: Cell::new(None),
            handle_click: Cell::new(false),
            keyboard_step,
            sound: crate::slider_sound::SliderSound::default(),
        });
        let display_as_percentage = Rc::new(Cell::new(false));
        let tooltip_format = TooltipFormat::default();
        // lazer: OsuSliderBar.TooltipText = GetTooltipText(value) = `value.ToStandardFormattedString(MAX_DECIMAL_DIGITS, DisplayAsPercentage)`
        {
            let (num, pct, custom) = (num.clone(), display_as_percentage.clone(), tooltip_format.clone());
            tree.set_tooltip(
                root,
                Some(osu_ui::tooltip::TooltipProvider::new(move || {
                    let v = num.get();
                    let text = match custom.borrow().as_ref() {
                        Some(f) => f(v),
                        None => crate::number_format::to_standard_formatted_string(v, num.is_f32(), false, 5, pct.get()),
                    };
                    Some(osu_ui::tooltip::TooltipContent::Text(text))
                })),
            );
        }
        let bar = SliderBar { root, nub: nub.clone(), nub_container, left_box, right_box, num: num.clone(), range_padding, shown: Cell::new(None), display_as_percentage, tooltip_format };
        bar.wire(input, env, state);
        // SliderNub: OnClick returns true; OnDoubleClick resets to the default
        let n = num.clone();
        let nub_root = nub.borrow().root;
        tree.set_input(nub_root, InputProps { handle_positional_input: true, ..InputProps::DEFAULT });
        input.set_handler(
            nub_root,
            Box::new(move |_tree, _ctx, ev| match &ev.kind {
                EventKind::Click { .. } => true,
                EventKind::DoubleClick { .. } => {
                    n.set_default();
                    true
                }
                _ => false,
            }),
        );
        bar
    }

    /// `DisplayAsPercentage = value`
    pub fn set_display_as_percentage(&self, value: bool) {
        self.display_as_percentage.set(value);
    }

    /// An override of `TooltipText` (lazer: `CustomSliderBar.TooltipText`).
    pub fn set_tooltip_format(&self, f: impl Fn(f64) -> String + 'static) {
        *self.tooltip_format.borrow_mut() = Some(Rc::new(f));
    }

    fn wire(&self, input: &mut InputManager, env: &Env, state: Rc<SliderState>) {
        let num = self.num.clone();
        let nub = self.nub.clone();
        let root = self.root;
        let range_padding = self.range_padding;
        let out = env.out.clone();
        let out_keys = env.out.clone();
        let step = state.keyboard_step;
        // framework: SliderBar.handleMouseInput + onUserChange (OsuSliderBar plays the notch sample)
        let apply = move |tree: &mut Tree, ctx: &mut HandlerCtx, st: &SliderState, num: &Rc<Num>, mouse: Vec2, down: Option<Vec2>, shift: bool, time: f64| {
            let local = tree.to_local_space(root, mouse);
            let width = tree.draw_size(root).x;
            let usable = width - 2.0 * range_padding;
            let mut x = local.x - range_padding;
            if let (Some(rel), Some(d)) = (st.relative_at_mouse_down.get(), down) {
                let dl = tree.to_local_space(root, d);
                x = rel * usable + (local.x - dl.x);
            }
            num.set_proportional((x / usable) as f64, if shift { step as f64 } else { 0.0 });
            play_notch(ctx, &out, st, num, time);
        };
        let st = state.clone();
        let num2 = num.clone();
        let nub2 = nub.clone();
        input.set_handler(
            root,
            Box::new(move |tree, ctx, ev| match &ev.kind {
                EventKind::Hover => {
                    st.hovered.set(true);
                    if !num2.disabled.get() {
                        nub2.borrow_mut().set_glowing(tree, true);
                    }
                    false
                }
                EventKind::HoverLost => {
                    st.hovered.set(false);
                    if !st.dragging.get() {
                        nub2.borrow_mut().set_glowing(tree, false);
                    }
                    false
                }
                EventKind::MouseDown { button: MouseButton::Left, .. } => {
                    if num2.disabled.get() {
                        return false;
                    }
                    if st.dragging.get() {
                        return true;
                    }
                    // RoundedSliderBar.ShouldHandleAsRelativeDrag: the press is on the nub
                    let nub_root = nub2.borrow().root;
                    if tree.receive_positional_input_at(nub_root, ev.mouse_position) {
                        let (min, max, val) = (num2.min() as f32, num2.max() as f32, num2.get() as f32);
                        st.relative_at_mouse_down.set(Some((val - min) / (max - min)));
                        st.handle_click.set(false);
                    } else {
                        st.handle_click.set(true);
                        st.relative_at_mouse_down.set(None);
                    }
                    true
                }
                EventKind::Click { button: MouseButton::Left, .. } => {
                    if st.handle_click.get() && !num2.disabled.get() {
                        apply(tree, ctx, &st, &num2, ev.mouse_position, None, ev.keys.iter().any(|k| *k == Key::LSHIFT || *k == Key::RSHIFT), ev.time);
                    }
                    true
                }
                EventKind::DragStart { button: MouseButton::Left, down_position } => {
                    if num2.disabled.get() {
                        return false;
                    }
                    if let Some(d) = down_position {
                        let diff = *d - ev.mouse_position;
                        if diff.x.abs() < diff.y.abs() {
                            st.handle_click.set(false);
                            return false;
                        }
                    }
                    st.dragging.set(true);
                    ctx.change_focus(Some(root));
                    apply(tree, ctx, &st, &num2, ev.mouse_position, *down_position, ev.keys.iter().any(|k| *k == Key::LSHIFT || *k == Key::RSHIFT), ev.time);
                    true
                }
                EventKind::Drag { down_position, .. } => {
                    if !num2.disabled.get() {
                        apply(tree, ctx, &st, &num2, ev.mouse_position, *down_position, ev.keys.iter().any(|k| *k == Key::LSHIFT || *k == Key::RSHIFT), ev.time);
                    }
                    false
                }
                EventKind::DragEnd { .. } => {
                    st.dragging.set(false);
                    if !st.hovered.get() {
                        nub2.borrow_mut().set_glowing(tree, false);
                    }
                    false
                }
                EventKind::KeyDown { key, .. } => {
                    if num2.disabled.get() || !st.hovered.get() {
                        return false;
                    }
                    let name = key.name();
                    let range = (num2.max() - num2.min()) as f32;
                    let s = (if step != 0.0 { step } else { range / 20.0 }) as f64;
                    match name {
                        "Right" => {
                            num2.add(s);
                        }
                        "Left" => {
                            num2.add(-s);
                        }
                        _ => return false,
                    }
                    play_notch(ctx, &out_keys, &st, &num2, ev.time);
                    true
                }
                _ => false,
            }),
        );
    }

    /// `Scheduler.AddOnce(updateValue)` and the per-frame parts of `RoundedSliderBar` (`Update`).
    pub fn update(&self, tree: &mut Tree, _now: f64) {
        // Update: nubContainer.Padding = Horizontal RangePadding (already there)
        let v = self.num.version();
        if self.shown.get() != Some(v) {
            self.shown.set(Some(v));
            // UpdateValue: Nub.MoveToX(value, 250, OutQuint)
            tree.apply_op(self.nub.borrow().root, Op::MoveToX { x: self.num.normalized(), duration: 250.0, easing: Easing::OutQuint });
        }
        let dis = self.num.disabled.get();
        tree.set_alpha(self.root, if dis { 0.3 } else { 1.0 });
    }

    /// `UpdateAfterChildren`: the boxes' widths follow the nub.
    pub fn update_after_children(&self, tree: &mut Tree) {
        let nub = self.nub.borrow().root;
        let dp = tree.draw_position(nub).x;
        let dw = tree.draw_size(nub).x;
        let width = tree.draw_size(self.root).x;
        let l = (self.range_padding + dp - dw / 2.0).clamp(0.0, width.max(0.0));
        let r = (width - dp - self.range_padding - dw / 2.0).clamp(0.0, width.max(0.0));
        tree.set_scale(self.left_box, v2(l, 1.0));
        tree.set_scale(self.right_box, v2(r, 1.0));
        let _ = self.nub_container;
    }
}

/// Plays and forwards the adjusting sample for loader and mod-setting sliders.
fn play_notch(ctx: &mut HandlerCtx, out: &Outbox, st: &SliderState, num: &Rc<Num>, time: f64) {
    if let Some(sample) = st.sound.adjust(time, num.get(), num.normalized()) {
        sample.report(ctx);
        out.push(PlayerLoaderEvent::Sound(sample));
    }
}

/// A `Box { Height = 5, RelativeSizeAxes = None }` of the rounded bar.
fn box_node5(tree: &mut Tree, parent: NodeId, anchor: Anchor, colour: Color4) -> NodeId {
    let b = crate::hud::util::box_node(tree, parent);
    tree.set_size(b, v2(1.0, 5.0));
    // lazer: RoundedSliderBar `EdgeSmoothness = new Vector2(0, 0.5f)`
    tree.set_edge_smoothness(b, v2(0.0, 0.5));
    tree.set_anchor(b, anchor);
    tree.set_origin(b, anchor);
    tree.set_colour(b, ColourInfo::from_color4(colour));
    b
}

// ---- RevertToDefaultButton ----

/// lazer: RevertToDefaultButton<T>
pub struct RevertButton {
    pub root: NodeId,
    /// the `Container` the circle and the icon go in, when the button's first update has run
    content: NodeId,
    icon: Cell<NodeId>,
    circle: Cell<NodeId>,
    built: Cell<bool>,
    glyph: Option<Texture>,
    bound: Bound,
    /// `isDisplayed`
    displayed: Cell<Option<bool>>,
    enabled: Rc<Cell<bool>>,
    hovered: Rc<Cell<bool>>,
    provider: OverlayColourProvider,
    /// `Scheduler.HasPendingTasks`
    version: Cell<u64>,
}

impl RevertButton {
    pub fn new(tree: &mut Tree, input: &mut InputManager, env: &Env, parent: NodeId, bound: Bound) -> RevertButton {
        let root = named(tree, parent, "RevertToDefaultButton");
        tree.set_size(root, v2(14.0, 14.0));
        centre(tree, root);
        // `LoadComplete`: updateState (the value is the default) and FinishTransforms
        tree.set_alpha(root, 0.0);
        let enabled = Rc::new(Cell::new(true));
        add_hover_sounds(tree, input, root, HoverSampleSet::Default, true, env.playback.clone(), enabled.clone());
        let content = tree.add(root, Kind::Container);
        rel(tree, content, Axes::BOTH);
        tree.set_input(root, InputProps { handle_positional_input: true, accepts_focus: true, ..InputProps::DEFAULT });
        let hovered = Rc::new(Cell::new(false));
        let b = bound.clone();
        let h = hovered.clone();
        let en = enabled.clone();
        input.set_handler(
            root,
            Box::new(move |_tree, _ctx, ev| match &ev.kind {
                EventKind::Hover => {
                    h.set(true);
                    false
                }
                EventKind::HoverLost => {
                    h.set(false);
                    false
                }
                EventKind::Click { .. } => {
                    if en.get() && !b.disabled() {
                        b.set_default();
                    }
                    true
                }
                _ => false,
            }),
        );
        RevertButton {
            root,
            content,
            icon: Cell::new(root),
            circle: Cell::new(root),
            built: Cell::new(false),
            glyph: env.glyphs.undo.clone(),
            bound,
            displayed: Cell::new(None),
            enabled,
            hovered,
            provider: env.provider,
            version: Cell::new(u64::MAX),
        }
    }

    /// The circle and the icon: lazer adds them in the button's own load, after the button's children were made alive, so they are
    /// born not alive and, while the button is hidden, never reached by an update (the oracle dumps them `Ready`, not alive, with the
    /// geometry they were first laid out with). Here they are added in the first update, which has the same effect in osu-ui.
    pub fn late_build(&self, tree: &mut Tree) {
        if self.built.get() {
            return;
        }
        self.built.set(true);
        // not registered with `circulars`: the circle is never updated (`Circle.Update` sets its corner radius), so it keeps radius 0
        let circle = tree.add(self.content, Kind::Container);
        tree.set_type_name(circle, "Circle");
        tree.set_masking(circle, true);
        fill_box(tree, circle);
        rel(tree, circle, Axes::BOTH);
        centre(tree, circle);
        tree.set_colour(circle, ColourInfo::from_color4(self.provider.background3()));
        let icon = sprite_icon(tree, self.content, self.glyph.clone(), 8.0);
        centre(tree, icon);
        tree.set_colour(icon, ColourInfo::from_color4(colour0(self.provider)));
        self.circle.set(circle);
        self.icon.set(icon);
    }

    /// `updateState` and `updateHover`, run when the value changed or the hover did.
    pub fn update(&self, tree: &mut Tree, hover_seen: &Cell<bool>) {
        if !self.built.get() {
            return;
        }
        let disabled = self.bound.disabled();
        let displayed = !self.bound.is_default();
        let hovered = self.hovered.get();
        let changed = self.displayed.get() != Some(displayed) || self.enabled.get() == disabled || hover_seen.get() != hovered;
        if !changed {
            return;
        }
        hover_seen.set(hovered);
        if self.displayed.get() != Some(displayed) || self.enabled.get() == disabled {
            self.enabled.set(!disabled);
            self.displayed.set(Some(displayed));
            self.update_hover(tree);
            if !displayed {
                tree.apply_op(self.root, Op::FadeTo { alpha: 0.0, duration: 200.0, easing: Easing::OutQuint });
            } else if disabled {
                tree.apply_op(self.root, Op::FadeTo { alpha: 0.2, duration: 200.0, easing: Easing::OutQuint });
            } else {
                let s = tree.apply_op(self.icon.get(), Op::RotateTo { rotation: 150.0, duration: 0.0, easing: Easing::None });
                tree.seq_then(s, 0.0);
                tree.apply_op(self.icon.get(), Op::RotateTo { rotation: 0.0, duration: 400.0, easing: Easing::OutQuint });
                tree.apply_op(self.icon.get(), Op::ScaleTo { scale: v2(0.7, 0.7), duration: 0.0, easing: Easing::None });
                tree.apply_op(self.icon.get(), Op::ScaleTo { scale: v2(1.0, 1.0), duration: 400.0, easing: Easing::OutQuint });
                tree.apply_op(self.root, Op::FadeTo { alpha: 1.0, duration: 200.0, easing: Easing::OutQuint });
            }
        } else {
            self.update_hover(tree);
        }
        let _ = self.version.get();
    }

    fn update_hover(&self, tree: &mut Tree) {
        let p = self.provider;
        if self.hovered.get() && self.enabled.get() {
            tree.apply_op(self.icon.get(), Op::RotateTo { rotation: -40.0, duration: 500.0, easing: Easing::OutQuint });
            tree.apply_op(self.icon.get(), Op::FadeColour { colour: ColourInfo::from_color4(p.light1()), duration: 300.0, easing: Easing::OutQuint });
            tree.apply_op(self.circle.get(), Op::FadeColour { colour: ColourInfo::from_color4(p.background2()), duration: 300.0, easing: Easing::OutQuint });
            tree.apply_op(self.root, Op::ScaleTo { scale: v2(1.2, 1.2), duration: 300.0, easing: Easing::OutQuint });
        } else {
            tree.apply_op(self.icon.get(), Op::RotateTo { rotation: 0.0, duration: 100.0, easing: Easing::OutQuint });
            tree.apply_op(self.icon.get(), Op::FadeColour { colour: ColourInfo::from_color4(colour0(p)), duration: 100.0, easing: Easing::OutQuint });
            tree.apply_op(self.circle.get(), Op::FadeColour { colour: ColourInfo::from_color4(p.background3()), duration: 100.0, easing: Easing::OutQuint });
            tree.apply_op(self.root, Op::ScaleTo { scale: v2(1.0, 1.0), duration: 100.0, easing: Easing::OutQuint });
        }
    }
}

// ---- SettingsItem ----

/// The parts every `SettingsItem<T>` has: the default-value indicator column and the flow that holds the control (and the label).
pub struct ItemShell {
    pub root: NodeId,
    pub flow: NodeId,
    pub revert: RevertButton,
    /// the value of `RevertToDefaultButton`'s last hover as seen by `update`
    hover_seen: Cell<bool>,
}

impl ItemShell {
    /// `SettingsItem<T>`'s constructor and `load`. `indicator_height` is what `updateLayout` found at load (the label's height, or the
    /// control's before its text was laid out).
    pub fn new(tree: &mut Tree, input: &mut InputManager, env: &Env, parent: NodeId, type_name: &'static str, bound: Bound, indicator_height: f32) -> ItemShell {
        let root = named(tree, parent, type_name);
        tree.set_relative_size_axes(root, Axes::X);
        tree.set_width(root, 1.0);
        tree.set_auto_size_axes(root, Axes::Y);
        tree.set_padding(root, MarginPadding { right: 20.0, ..MarginPadding::default() });
        let indicator = tree.add(root, Kind::Container);
        tree.set_width(indicator, 20.0);
        tree.set_height(indicator, indicator_height);
        let revert = RevertButton::new(tree, input, env, indicator, bound);
        let holder = tree.add(root, Kind::Container);
        tree.set_relative_size_axes(holder, Axes::X);
        tree.set_width(holder, 1.0);
        tree.set_auto_size_axes(holder, Axes::Y);
        tree.set_padding(holder, MarginPadding { left: 20.0, ..MarginPadding::default() });
        let flow = tree.add(holder, Kind::FillFlow);
        tree.set_relative_size_axes(flow, Axes::X);
        tree.set_width(flow, 1.0);
        tree.set_auto_size_axes(flow, Axes::Y);
        tree.set_spacing(flow, v2(0.0, 5.0));
        ItemShell { root, flow, revert, hover_seen: Cell::new(false) }
    }

    pub fn update(&self, tree: &mut Tree) {
        self.revert.update(tree, &self.hover_seen);
    }
}

/// `OsuSpriteText` label of a settings item, inserted before the control (`FlowContent.Insert(-1, labelText)`).
pub fn item_label(tree: &mut Tree, flow: NodeId, text_s: &str) -> NodeId {
    let l = text(tree, flow, text_s, style_body());
    tree.set_layout_position(l, -1.0);
    l
}

// ---- IconButton ----

/// lazer: IconButton (an `OsuAnimatedButton` with a 30 x 30 size and an 18 x 18 icon).
pub struct IconButton {
    pub root: NodeId,
    pub icon: NodeId,
    pub clicked: Rc<Cell<bool>>,
    /// The left button is down on it (a `repeating` button; `RepeatingButtonBehaviour.OnMouseDown` / `OnMouseUp`).
    pub held: Rc<Cell<bool>>,
    /// `IsHovered`
    pub hovered: Rc<Cell<bool>>,
}

impl IconButton {
    pub fn new(tree: &mut Tree, input: &mut InputManager, env: &Env, parent: NodeId, glyph: Option<Texture>) -> IconButton {
        IconButton::build(tree, input, env, parent, glyph, false)
    }

    /// An `IconButton` with a `RepeatingButtonBehaviour` child: the press is tracked in `held` and a click is not reported
    /// (the owner repeats the action itself, see `osu_lazer::replay_overlay::RepeatState`).
    pub fn new_repeating(tree: &mut Tree, input: &mut InputManager, env: &Env, parent: NodeId, glyph: Option<Texture>) -> IconButton {
        IconButton::build(tree, input, env, parent, glyph, true)
    }

    fn build(tree: &mut Tree, input: &mut InputManager, env: &Env, parent: NodeId, glyph: Option<Texture>, repeating: bool) -> IconButton {
        let root = named(tree, parent, "IconButton");
        tree.set_size(root, v2(30.0, 30.0));
        add_hover_sounds(tree, input, root, HoverSampleSet::Default, true, env.playback.clone(), Rc::new(Cell::new(true)));
        let clickable = tree.add(root, Kind::Container);
        rel(tree, clickable, Axes::BOTH);
        let content = tree.add(clickable, Kind::Container);
        rel(tree, content, Axes::BOTH);
        centre(tree, content);
        tree.set_corner_radius(content, 10.0);
        tree.set_corner_exponent(content, 2.5);
        tree.set_masking(content, true);
        tree.set_edge_effect(content, EdgeEffect { kind: EdgeEffectType::Shadow, radius: 5.0, roundness: 0.0, offset: Vec2::ZERO, colour: black_a(0.04), hollow: false });
        let hover = fill_box(tree, content);
        tree.set_colour(hover, ColourInfo::from_color4(white_a(0.1)));
        tree.set_blending(hover, BlendingParameters::ADDITIVE);
        tree.set_alpha(hover, 0.0);
        let icon = sprite_icon(tree, content, glyph, 18.0);
        centre(tree, icon);
        tree.set_input(root, InputProps { handle_positional_input: true, ..InputProps::DEFAULT });
        let clicked = Rc::new(Cell::new(false));
        let c = clicked.clone();
        let held = Rc::new(Cell::new(false));
        let hovered = Rc::new(Cell::new(false));
        let (h, hv) = (held.clone(), hovered.clone());
        input.set_handler(
            root,
            Box::new(move |tree, _ctx, ev| match &ev.kind {
                EventKind::Hover => {
                    hv.set(true);
                    tree.apply_op(icon, Op::FadeColour { colour: ColourInfo::from_color4(Color4::WHITE), duration: 500.0, easing: Easing::OutQuint });
                    tree.apply_op(hover, Op::FadeTo { alpha: 1.0, duration: 500.0, easing: Easing::OutQuint });
                    true
                }
                EventKind::HoverLost => {
                    hv.set(false);
                    tree.apply_op(hover, Op::FadeTo { alpha: 0.0, duration: 500.0, easing: Easing::OutQuint });
                    false
                }
                // RepeatingButtonBehaviour.OnMouseDown returns true; OnMouseUp ends the repeat
                EventKind::MouseDown { button: MouseButton::Left, .. } if repeating => {
                    h.set(true);
                    true
                }
                EventKind::MouseUp { button: MouseButton::Left, .. } if repeating => {
                    h.set(false);
                    false
                }
                EventKind::Click { .. } if !repeating => {
                    c.set(true);
                    true
                }
                EventKind::Click { .. } => true,
                _ => false,
            }),
        );
        IconButton { root, icon, clicked, held, hovered }
    }
}

// ---- LoadingLayer ----

/// lazer: LoadingLayer (`dimBackground`, no input blocking) with its `LoadingSpinner` animations.
pub struct LoadingLayer {
    pub root: NodeId,
    main: NodeId,
    triangles: NodeId,
    spinner: NodeId,
    beat: BeatSynced,
    target_rotation: f32,
    /// the spinner is shown (`State`)
    visible: bool,
    loaded: bool,
    shown_at_load: bool,
}

const SPIN_DURATION: f64 = 3150.0;
const TRANSITION_DURATION: f64 = 500.0;

impl LoadingLayer {
    /// `new LoadingLayer(dimBackground: true)`. `shown` is `Loading = true` before the first update.
    pub fn new(tree: &mut Tree, env: &Env, parent: NodeId, shown: bool) -> LoadingLayer {
        let root = named(tree, parent, "LoadingLayer");
        rel(tree, root, Axes::BOTH);
        centre(tree, root);
        // StartHidden
        tree.set_alpha(root, 0.0);
        let dim = tree.add_with_depth(root, Kind::Box, f32::MAX);
        tree.set_relative_size_axes(dim, Axes::BOTH);
        tree.set_size(dim, v2(1.0, 1.0));
        tree.set_colour(dim, ColourInfo::from_color4(Color4::BLACK));
        tree.set_alpha(dim, 0.5);
        let main = tree.add(root, Kind::Container);
        centre(tree, main);
        tree.set_masking(main, true);
        tree.set_corner_radius(main, 20.0);
        tree.set_size(main, v2(1.0, 1.0));
        tree.set_scale(main, v2(0.6, 0.6));
        let b = fill_box(tree, main);
        tree.set_colour(b, ColourInfo::from_color4(Color4::BLACK));
        tree.set_alpha(b, 0.7);
        let triangles = tree.add(main, Kind::Triangles);
        rel(tree, triangles, Axes::BOTH);
        centre(tree, triangles);
        tree.set_colour(triangles, ColourInfo::from_color4(Color4::BLACK));
        tree.set_alpha(triangles, 0.2);
        {
            let st = tree.triangles_mut(triangles);
            st.scale_adjust = 0.4;
            st.velocity = 0.8;
            st.spawn_ratio = 2.0;
        }
        tree.set_triangles_rng(triangles, Box::new(crate::rng::next_single));
        let spinner = sprite_icon(tree, main, env.glyphs.circle_notch.clone(), 1.0);
        rel(tree, spinner, Axes::BOTH);
        tree.set_anchor(spinner, Anchor::CENTRE);
        tree.set_origin(spinner, Anchor::CUSTOM);
        tree.set_scale(spinner, v2(0.6, 0.6));
        // LoadingSpinnerBeatSyncer (AllowMistimedEventFiring = false) is added in `load_complete`
        let mut beat = BeatSynced::new(0.0);
        beat.allow_mistimed_event_firing = false;
        LoadingLayer { root, main, triangles, spinner, beat, target_rotation: 0.0, visible: shown, loaded: false, shown_at_load: shown }
    }

    /// `Show()` / `Hide()`
    pub fn set_visible(&mut self, tree: &mut Tree, visible: bool) {
        if self.visible == visible && self.loaded {
            return;
        }
        self.visible = visible;
        if self.loaded {
            self.apply_state(tree);
        }
    }

    fn apply_state(&mut self, tree: &mut Tree) {
        let alpha = tree.node(self.root).alpha;
        if self.visible {
            // PopIn
            if alpha < 0.5 {
                self.target_rotation = 0.0;
                tree.apply_op(self.main, Op::RotateTo { rotation: 0.0, duration: 0.0, easing: Easing::None });
            }
            tree.apply_op(self.main, Op::ScaleTo { scale: v2(1.0, 1.0), duration: TRANSITION_DURATION, easing: Easing::OutQuint });
            let s = tree.apply_op(self.root, Op::FadeTo { alpha: 0.01, duration: 50.0, easing: Easing::None });
            let s = tree.seq_then(s, 0.0);
            tree.seq_append_op(s, Op::FadeIn { duration: TRANSITION_DURATION, easing: Easing::OutQuint });
        } else {
            // PopOut
            tree.apply_op(self.main, Op::ScaleTo { scale: v2(0.6, 0.6), duration: TRANSITION_DURATION, easing: Easing::OutQuint });
            tree.apply_op(self.root, Op::FadeOut { duration: TRANSITION_DURATION / 2.0, easing: Easing::OutQuint });
        }
    }

    /// `LoadComplete` (the first update while the layer's parent is present): the spinner spins and the beat syncer is added.
    pub fn load_complete(&mut self, tree: &mut Tree) {
        if self.loaded {
            return;
        }
        self.loaded = true;
        named(tree, self.root, "LoadingSpinnerBeatSyncer");
        // VisibilityContainer.LoadComplete: the state decides (a layer shown before load starts with PopIn)
        if self.shown_at_load {
            self.apply_state(tree);
        }
        // spinner.Spin(3150, Clockwise): RotateTo(0).RotateTo(360, duration).Loop()
        let s = tree.apply_op(self.spinner, Op::RotateTo { rotation: 0.0, duration: 0.0, easing: Easing::None });
        tree.seq_loop_ops(s, 0.0, None, &[Op::RotateTo { rotation: 360.0, duration: SPIN_DURATION, easing: Easing::None }]);
    }

    /// `Update` and `UpdateAfterChildren` of the layer and its beat syncer. `own_time` is the syncer's clock.
    pub fn update(&mut self, tree: &mut Tree, src: &BeatSource, own_time: f64, rep: &mut dyn Reporter) {
        let _ = rep;
        if !self.loaded {
            return;
        }
        // LoadingLayer.Update: MainContents.Size = clamp(min(DrawWidth, DrawHeight) * 0.25, 20, 80)
        let ds = tree.draw_size(self.root);
        let size = (ds.x.min(ds.y) * 0.25).clamp(20.0, 80.0);
        tree.set_size(self.main, v2(size, size));
        if let Some(nb) = self.beat.update(src, own_time, 1.0) {
            // OnNewBeat: beatLength doubles until it is at least 600 and beats are skipped to align
            let mut beat_length = nb.timing.beat_length;
            let mut per_step = 1;
            while beat_length < 600.0 {
                beat_length *= 2.0;
                per_step *= 2;
            }
            self.beat.early_activation = beat_length / 3.0;
            if nb.beat_index % per_step == 0 {
                self.target_rotation += 90.0;
                // `using (BeginDelayedSequence(-TimeSinceLastBeat))` delays the syncer only (not recursive): the rotation starts now
                tree.apply_op(self.main, Op::RotateTo { rotation: self.target_rotation, duration: beat_length, easing: Easing::InOutQuart });
            }
        }
    }

    /// `UpdateAfterChildren`: the spinner's origin, the box's corner radius and the triangles' counter rotation.
    pub fn update_after_children(&mut self, tree: &mut Tree) {
        if !self.loaded {
            return;
        }
        let ds = tree.draw_size(self.spinner);
        tree.set_origin_position(self.spinner, ds * 0.496_333_33_f32);
        let w = tree.draw_size(self.main).x;
        tree.set_corner_radius(self.main, w / 4.0);
        let r = tree.node(self.main).rotation;
        tree.set_rotation(self.triangles, -r);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn loader_and_mod_slider_default_fields_suppress_early_and_zero_adjustments() {
        let mut tree = Tree::new();
        let root = tree.root();
        tree.set_size(root, v2(200.0, 100.0));
        let mut input = InputManager::new();
        let env = Env {
            circulars: Circulars::default(),
            glyphs: LoaderGlyphs::default(),
            playback: Default::default(),
            out: Outbox::default(),
            provider: OverlayColourProvider::BLUE,
        };
        let num = Num::new(50.0, 50.0, 0.0, 100.0, 1.0, false);
        let bar = SliderBar::new(&mut tree, &mut input, &env, root, "ModSliderBar", num.clone(), 0.0);
        bar.update(&mut tree, 0.0);
        tree.update();
        let at = |x| Input::MouseMove(tree.to_screen_space(bar.root, v2(x, 5.0)));
        let [start, early, zero, late] = [40.0, 65.0, -110.0, 145.0].map(at);
        input.update(&mut tree, 10.0, &[start, Input::MouseButton(MouseButton::Left, true)]);
        input.update(&mut tree, 30.0, &[early]);
        assert_ne!(num.get(), 50.0);
        assert!(env.out.take().is_empty());
        input.update(&mut tree, 80.0, &[zero]);
        assert_eq!(num.get(), 0.0);
        assert!(env.out.take().is_empty());
        input.update(&mut tree, 90.0, &[late]);
        assert!(matches!(env.out.take().as_slice(), [PlayerLoaderEvent::Sound(_)]));
    }
}
