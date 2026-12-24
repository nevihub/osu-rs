//! lazer's volume overlay: `VolumeOverlay` (the gradient on the left edge with four meters that shows when the volume changes and
//! hides a second after the last change), `VolumeMeter` (the ring with the number, the label, scroll and drag to change it, the
//! acceleration of repeated scrolls, the tick sound) and `MasterVolumeMeter` (the mute button).
//!
//! lazer: osu.Game/Overlays/VolumeOverlay.cs, osu.Game/Overlays/Volume/VolumeMeter.cs, MasterVolumeMeter.cs, MuteButton.cs,
//! ScrollAdjustsVolume.cs; osu.Game/Graphics/Containers/SelectionCycleFillFlowContainer.cs; osu.Framework Bindables/BindableNumber.cs
//! (`Precision` 0.01 rounds in `decimal`, half to even), Graphics/Effects/GlowEffect.cs, BlurEffect.cs.
//!
//! The model (`Model`) holds every rule and runs on a clock the host gives it; the drawables only show it. The host feeds the four values
//! (`set_values`: master, music, effects, hit sounds), asks for [`VolumeOverlay::adjust`] when a global action or a scroll arrives, and
//! drains [`VolumeOverlay::take_events`] (a value the meters changed, the mute button, a sample to play).
//!
//! shortcut: `IBlockGlobalAltScrollVolume` (drawables that keep Alt+scroll for themselves) is not known here, the host passes every Alt+scroll
//! on. The glow of a meter (`GlowEffect`: a blurred copy of the ring drawn in front, additive) is the framework's `BufferedContainer` with the
//! same blur sigma, colour and padding; osu-rs has no oracle capture of the overlay (no fixture shows it), so the pixels are STRONG from the
//! source, not PROVEN. The effect meter has no `VolumeEffect` option in the settings panel (the setting exists and is saved).

use crate::colour::{from_hex, opacity};
use crate::hover::{add_hover_sounds, HoverSampleSet, LastHoverPlayback};
use crate::hud::util::{col, composite, osu_text};
use crate::results::util::centre;
use crate::report::SamplePlay;
use crate::song_select::ui::{circle, fill_box, Circulars};
use crate::track_audio::Channel;
use osu_ui::icons::{add_sprite_icon, IconStore};
use osu_ui::tree::blur_kernel_size;
use osu_ui::*;
use std::cell::RefCell;
use std::path::Path;
use std::rc::Rc;

/// lazer: `VolumeOverlay.offset`
const OFFSET: f32 = 10.0;
/// lazer: `VolumeMeter.transition_length`
const TRANSITION_LENGTH: f64 = 500.0;
/// lazer: `VolumeMeter.adjust_step`
const ADJUST_STEP: f64 = 0.01;
/// lazer: `VolumeMeter.max_acceleration`
const MAX_ACCELERATION: f64 = 5.0;
/// lazer: `VolumeMeter.acceleration_multiplier`
const ACCELERATION_MULTIPLIER: f64 = 1.8;
/// lazer: the acceleration resets 150 ms after the last adjustment
const ACCELERATION_RESET_MS: f64 = 150.0;
/// lazer: `VolumeMeter.playTickSound` `tick_debounce_time`
const TICK_DEBOUNCE_MS: f64 = 30.0;
/// lazer: `VolumeMeter.adjustFromDrag` `mouse_drag_divisor`
const MOUSE_DRAG_DIVISOR: f32 = 200.0;
/// lazer: `VolumeOverlay.schedulePopOut` (`this.Delay(1000)`)
const POP_OUT_DELAY_MS: f64 = 1000.0;
/// `Bindable.Precision`
const PRECISION: f64 = 0.01;
/// lazer: `VolumeOverlay`'s gradient box width
const GRADIENT_WIDTH: f32 = 300.0;
/// lazer: `VolumeMeter.LABEL_SIZE`
const LABEL_SIZE: Vec2 = Vec2 { x: 120.0, y: 20.0 };

/// The four meters, in the overlay's order.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MeterKind {
    /// `audio.Volume`
    Master,
    /// `audio.VolumeTrack`
    Music,
    /// `audio.VolumeSample`
    Effect,
    /// `OsuSetting.HitsoundVolume`
    Hitsound,
}

pub const METERS: [MeterKind; 4] = [MeterKind::Master, MeterKind::Music, MeterKind::Effect, MeterKind::Hitsound];

impl MeterKind {
    /// `AudioSettingsStrings.*Volume.ToUpper()`
    pub fn label(self) -> &'static str {
        match self {
            MeterKind::Master => "MASTER",
            MeterKind::Music => "MUSIC",
            MeterKind::Effect => "EFFECT",
            MeterKind::Hitsound => "HITSOUND",
        }
    }

    /// `new VolumeMeter(name, circleSize, colour)`: 140 for the master meter, 100 for the others
    pub fn circle_size(self) -> f32 {
        if self == MeterKind::Master { 140.0 } else { 100.0 }
    }

    /// `colours.PinkDarker` for the master meter, `colours.BlueDarker` for the others
    pub fn colour(self) -> Color4 {
        if self == MeterKind::Master { from_hex("bb1177") } else { from_hex("2299bb") }
    }

    fn index(self) -> usize {
        METERS.iter().position(|k| *k == self).expect("a meter")
    }
}

/// lazer: `GlobalAction` of the volume (the keys are `Alt+Up`, `Alt+Down`, `Alt+Left`, `Alt+Right` and `Ctrl+F4`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum VolumeAction {
    IncreaseVolume,
    DecreaseVolume,
    NextVolumeMeter,
    PreviousVolumeMeter,
    ToggleMute,
}

/// What the overlay asks of the host.
#[derive(Clone, Debug, PartialEq)]
pub enum VolumeEvent {
    /// A meter's `Bindable.Value` changed (`0..=1`): the host writes it to the setting.
    Value(MeterKind, f64),
    /// `IsMuted` changed.
    Muted(bool),
    /// A sample to play (the hover of a selected meter, the tick of a changing value).
    Sample(SamplePlay),
    /// The overlay hid: the host may save the settings.
    Hidden,
}

// ---------------------------------------------------------------------------------------------------------------------
// the rules

/// lazer: `BindableDouble { MinValue = 0, MaxValue = 1, Precision = 0.01 }` as whole hundredths: `Value = x` clamps, then
/// `Math.Round(decimal(x) / 0.01m) * 0.01m` (half to even).
fn to_hundredths(x: f64) -> i32 {
    let x = x.clamp(0.0, 1.0);
    // the decimal division is exact for the doubles a hundredth away; this rounds the double product to 9 digits first
    ((x * 1e9).round() / 1e7).round_ties_even() as i32
}

/// lazer: `Precision.AlmostBigger(double, double)`
fn almost_bigger(a: f64, b: f64) -> bool {
    a > b - 1e-7
}

/// `Math.Sign(double)` as a double
fn sign(x: f64) -> f64 {
    if x > 0.0 {
        1.0
    } else if x < 0.0 {
        -1.0
    } else {
        0.0
    }
}

/// One `VolumeMeter`'s state.
struct Meter {
    kind: MeterKind,
    /// `Bindable.Value` in hundredths
    hundredths: i32,
    /// `scrollAccumulation`
    scroll_accumulation: f64,
    /// `accelerationModifier`
    acceleration: f64,
    /// when `accelerationDebounce` fires
    acceleration_reset_at: Option<f64>,
    /// `dragDelta`
    drag_delta: f32,
    /// `DisplayVolume`, moved by `TransformTo(nameof(DisplayVolume), value, 400, OutQuint)`
    display: Channel,
    /// `displayVolumeInt`
    display_int: Option<i32>,
    /// `sampleLastPlaybackTime`
    last_tick: f64,
    /// `State == Selected`
    selected: bool,
}

impl Meter {
    fn new(kind: MeterKind, value: f64, now: f64) -> Meter {
        let hundredths = to_hundredths(value);
        let mut display = Channel::new(0.0, false);
        // `Bindable.BindValueChanged(..., true)`: the display starts moving from 0
        display.go(now, f64::from(hundredths) / 100.0, 400.0, Easing::OutQuint);
        Meter { kind, hundredths, scroll_accumulation: 0.0, acceleration: 1.0, acceleration_reset_at: None, drag_delta: 0.0, display, display_int: None, last_tick: now, selected: false }
    }

    fn value(&self) -> f64 {
        f64::from(self.hundredths) / 100.0
    }

    /// `Volume = x` (the bindable): returns whether the value changed.
    fn set(&mut self, now: f64, x: f64) -> bool {
        let h = to_hundredths(x);
        if h == self.hundredths {
            return false;
        }
        self.hundredths = h;
        self.display.go(now, self.value(), 400.0, Easing::OutQuint);
        true
    }

    /// lazer: `VolumeMeter.adjust`
    fn adjust(&mut self, now: f64, mut delta: f64, is_precise: bool) -> bool {
        if delta == 0.0 {
            return false;
        }
        // every adjust increment increases the rate at which adjustments happen up to a cutoff; this debounce resets on inactivity
        self.acceleration_reset_at = Some(now + ACCELERATION_RESET_MS);
        delta *= self.acceleration;
        self.acceleration = MAX_ACCELERATION.min(self.acceleration * ACCELERATION_MULTIPLIER);
        let mut changed = false;
        if is_precise {
            self.scroll_accumulation += delta * ADJUST_STEP;
            while almost_bigger(self.scroll_accumulation.abs(), PRECISION) {
                changed |= self.set(now, self.value() + sign(self.scroll_accumulation) * PRECISION);
                self.scroll_accumulation = if self.scroll_accumulation < 0.0 { (self.scroll_accumulation + PRECISION).min(0.0) } else { (self.scroll_accumulation - PRECISION).max(0.0) };
            }
        } else {
            changed |= self.set(now, self.value() + sign(delta) * PRECISION.max((delta * ADJUST_STEP).abs()));
        }
        changed
    }

    /// lazer: `VolumeMeter.adjustFromDrag`
    fn adjust_from_drag(&mut self, now: f64, delta_y: f32) -> bool {
        self.drag_delta += delta_y / MOUSE_DRAG_DIVISOR;
        if self.drag_delta.abs() < 0.01 {
            return false;
        }
        let changed = self.set(now, self.value() - f64::from(self.drag_delta));
        self.drag_delta = 0.0;
        changed
    }
}

/// lazer: `VolumeOverlay` and `SelectionCycleFillFlowContainer`.
struct Model {
    meters: [Meter; 4],
    /// `State.Value == Visible`
    visible: bool,
    /// `selectedIndex`
    selected: Option<usize>,
    /// `IsHovered` of the overlay
    hovered: bool,
    /// when `popOutDelegate` fires
    pop_out_at: Option<f64>,
    /// `IsMuted`
    muted: bool,
    events: Vec<VolumeEvent>,
    /// a `Show()` or `Hide()` that the drawable has to play (`PopIn` / `PopOut`)
    fade: Option<bool>,
}

impl Model {
    fn new(values: [f64; 4], now: f64) -> Model {
        Model {
            meters: [
                Meter::new(MeterKind::Master, values[0], now),
                Meter::new(MeterKind::Music, values[1], now),
                Meter::new(MeterKind::Effect, values[2], now),
                Meter::new(MeterKind::Hitsound, values[3], now),
            ],
            visible: false,
            selected: None,
            hovered: false,
            pop_out_at: None,
            muted: false,
            events: Vec::new(),
            fade: None,
        }
    }

    /// `SelectionCycleFillFlowContainer.setSelected`
    fn set_selected(&mut self, value: Option<usize>) {
        if self.selected == value {
            return;
        }
        if let Some(i) = self.selected {
            self.meters[i].selected = false;
        }
        self.selected = value;
        if let Some(i) = value {
            self.state_selected(i);
        }
    }

    /// `VolumeMeter.State = Selected`: `hoverSample.Play()`
    fn state_selected(&mut self, i: usize) {
        self.meters[i].selected = true;
        // `UI/{HoverSampleSet.Button.GetResourceName()}-hover`
        self.events.push(VolumeEvent::Sample(SamplePlay::new("UI/button-hover")));
    }

    fn select_next(&mut self) {
        let n = match self.selected {
            Some(i) if i + 1 < self.meters.len() => i + 1,
            _ => 0,
        };
        self.set_selected(Some(n));
    }

    fn select_previous(&mut self) {
        let n = match self.selected {
            Some(i) if i > 0 => i - 1,
            _ => self.meters.len() - 1,
        };
        self.set_selected(Some(n));
    }

    /// A meter's `State` set from outside (`OnHover`, `OnMouseMove`): `selectionChanged` selects it.
    fn select(&mut self, i: usize) {
        if self.meters[i].selected {
            return;
        }
        self.set_selected(Some(i));
    }

    fn schedule_pop_out(&mut self, now: f64) {
        self.pop_out_at = Some(now + POP_OUT_DELAY_MS);
    }

    /// lazer: `VolumeOverlay.Show`
    fn show(&mut self, now: f64) {
        // Focus on the master meter as a default if previously hidden
        if !self.visible {
            self.set_selected(Some(MeterKind::Master.index()));
        }
        if self.visible {
            self.schedule_pop_out(now);
        }
        if !self.visible {
            self.visible = true;
            self.fade = Some(true);
            // PopIn
            self.schedule_pop_out(now);
        }
    }

    fn hide(&mut self) {
        if self.visible {
            self.visible = false;
            self.fade = Some(false);
            self.events.push(VolumeEvent::Hidden);
        }
    }

    /// A meter's value changed from any source: `volumeMeter.Bindable.ValueChanged += _ => Show()`.
    fn changed(&mut self, now: f64, i: usize) {
        self.events.push(VolumeEvent::Value(self.meters[i].kind, self.meters[i].value()));
        self.show(now);
    }

    fn meter_adjust(&mut self, now: f64, i: usize, delta: f64, precise: bool) {
        if self.meters[i].adjust(now, delta, precise) {
            self.changed(now, i);
        }
    }

    /// lazer: `VolumeOverlay.Adjust`
    fn adjust(&mut self, now: f64, action: VolumeAction, amount: f64, is_precise: bool) -> bool {
        match action {
            VolumeAction::DecreaseVolume | VolumeAction::IncreaseVolume => {
                let sign = if action == VolumeAction::IncreaseVolume { 1.0 } else { -1.0 };
                if !self.visible {
                    self.show(now);
                } else if let Some(i) = self.selected {
                    self.meter_adjust(now, i, sign * amount, is_precise);
                }
                true
            }
            VolumeAction::NextVolumeMeter => {
                if !self.visible {
                    return false;
                }
                self.select_next();
                self.show(now);
                true
            }
            VolumeAction::PreviousVolumeMeter => {
                if !self.visible {
                    return false;
                }
                self.select_previous();
                self.show(now);
                true
            }
            VolumeAction::ToggleMute => {
                self.show(now);
                self.set_muted(now, !self.muted);
                true
            }
        }
    }

    /// `MuteButton.Current` / `IsMuted`: a change shows the overlay (`muteButton.Current.ValueChanged += _ => volumeOverlay.Show()`).
    fn set_muted(&mut self, now: f64, muted: bool) {
        if self.muted == muted {
            return;
        }
        self.muted = muted;
        self.events.push(VolumeEvent::Muted(muted));
        self.show(now);
    }

    /// The clock: acceleration resets, the pop out, the displayed numbers (only while the overlay is present).
    fn update(&mut self, now: f64, present: bool) {
        for m in &mut self.meters {
            if m.acceleration_reset_at.is_some_and(|t| now >= t) {
                m.acceleration_reset_at = None;
                m.acceleration = 1.0;
            }
        }
        if self.pop_out_at.is_some_and(|t| now >= t) {
            self.pop_out_at = None;
            if !self.hovered {
                self.hide();
            }
        }
        if present {
            for i in 0..self.meters.len() {
                self.meters[i].display.update(now);
                let d = self.meters[i].display.value();
                let int = (d * 100.0).round_ties_even() as i32;
                let changed = self.meters[i].display_int != Some(int);
                self.meters[i].display_int = Some(int);
                if changed {
                    self.tick(now, i, d, int);
                }
            }
        }
    }

    /// lazer: `VolumeMeter.playTickSound` (`Scheduler.AddOnce`: the next update)
    fn tick(&mut self, now: f64, i: usize, display: f64, int: i32) {
        // the first value after the load is not a change of the number that anyone hears
        let m = &mut self.meters[i];
        if now - m.last_tick <= TICK_DEBOUNCE_MS {
            return;
        }
        let mut p = SamplePlay::new("UI/notch-tick");
        // channel.Frequency.Value = 0.99f + RNG.NextDouble(0.02f) + displayVolume * 0.1f
        p.frequency = f64::from(0.99f32) + crate::rng::next_double_max(f64::from(0.02f32)) + display * 0.1;
        // intentionally pitched down, even when hitting max.
        if int == 0 || int == 100 {
            p.frequency -= 0.5;
        }
        m.last_tick = now;
        self.events.push(VolumeEvent::Sample(p));
    }
}

// ---------------------------------------------------------------------------------------------------------------------
// the drawables

/// The icons of the mute button.
#[derive(Clone, Default)]
pub struct VolumeGlyphs {
    pub volume_up: Option<Texture>,
    pub volume_mute: Option<Texture>,
}

impl VolumeGlyphs {
    /// FontAwesome from the extracted resources in `assets`; with no fonts there both are missing.
    pub fn load(assets: &Path) -> VolumeGlyphs {
        let Ok(mut store) = IconStore::load(assets) else { return VolumeGlyphs::default() };
        VolumeGlyphs { volume_up: store.solid('\u{f028}'), volume_mute: store.solid('\u{f6a9}') }
    }
}

struct MeterNodes {
    root: NodeId,
    volume_circle: NodeId,
    glow_circle: NodeId,
    text: NodeId,
    max_glow: NodeId,
    selected_glow: NodeId,
    last_max: bool,
    last_int: Option<i32>,
    last_selected: bool,
}

/// lazer's `VolumeOverlay` (its drawable tree plus the model that drives it).
pub struct VolumeOverlay {
    root: NodeId,
    model: Rc<RefCell<Model>>,
    nodes: Vec<MeterNodes>,
    mute_icon: NodeId,
    mute_border: NodeId,
    glyphs: VolumeGlyphs,
    circulars: Circulars,
    last_muted: bool,
}

fn gray1() -> Color4 {
    from_hex("111")
}

impl VolumeOverlay {
    /// `new VolumeOverlay()`, hidden. `values` are the four volumes `0..=1` (master, music, effect, hitsound) at `now`.
    pub fn new(tree: &mut Tree, input: &mut InputManager, parent: NodeId, glyphs: VolumeGlyphs, values: [f64; 4], now: f64) -> VolumeOverlay {
        let model = Rc::new(RefCell::new(Model::new(values, now)));
        let circulars = Circulars::default();
        let root = composite(tree, parent, "VolumeOverlay");
        // AutoSizeAxes = Axes.X; RelativeSizeAxes = Axes.Y
        tree.set_auto_size_axes(root, Axes::X);
        tree.set_relative_size_axes(root, Axes::Y);
        tree.set_height(root, 1.0);
        // a hidden `VisibilityContainer` is not present and takes no input
        tree.set_alpha(root, 0.0);
        tree.set_input(root, InputProps { handle_positional_input: true, propagate_input: false, ..InputProps::DEFAULT });

        let gradient = tree.add(root, Kind::Box);
        tree.set_relative_size_axes(gradient, Axes::Y);
        tree.set_height(gradient, 1.0);
        tree.set_width(gradient, GRADIENT_WIDTH);
        tree.set_colour(gradient, ColourInfo::gradient_horizontal(SrgbColour(opacity(Color4::BLACK, 0.75)), SrgbColour(opacity(Color4::BLACK, 0.0))));

        let outer = tree.add(root, Kind::FillFlow);
        tree.set_direction(outer, FillDirection::Vertical);
        tree.set_auto_size_axes(outer, Axes::BOTH);
        tree.set_anchor(outer, Anchor::CENTRE_LEFT);
        tree.set_origin(outer, Anchor::CENTRE_LEFT);
        tree.set_spacing(outer, v2(0.0, OFFSET));
        tree.set_margin(outer, MarginPadding { left: OFFSET, ..MarginPadding::ZERO });

        let flow = tree.add(outer, Kind::FillFlow);
        tree.set_type_name(flow, "SelectionCycleFillFlowContainer");
        tree.set_direction(flow, FillDirection::Vertical);
        tree.set_auto_size_axes(flow, Axes::BOTH);
        tree.set_anchor(flow, Anchor::CENTRE_LEFT);
        tree.set_origin(flow, Anchor::CENTRE_LEFT);
        tree.set_spacing(flow, v2(0.0, OFFSET));

        let mut nodes = Vec::new();
        let (mut mute_icon, mut mute_border) = (root, root);
        let last_hover = LastHoverPlayback::default();
        for (i, kind) in METERS.into_iter().enumerate() {
            let (n, icon, border) = Self::meter(tree, input, flow, kind, i, &model, &circulars, &glyphs, &last_hover);
            if let Some(icon) = icon {
                mute_icon = icon;
                mute_border = border.expect("mute border");
            }
            nodes.push(n);
        }

        // OnHover / OnMouseMove / OnHoverLost of the overlay
        {
            let m = model.clone();
            input.set_handler(
                root,
                Box::new(move |_tree, _ctx, ev| match &ev.kind {
                    EventKind::MouseMove { .. } => {
                        // keep the scheduled event correctly timed as long as we have movement
                        m.borrow_mut().schedule_pop_out(ev.time);
                        false
                    }
                    EventKind::Hover => {
                        let mut m = m.borrow_mut();
                        m.hovered = true;
                        m.schedule_pop_out(ev.time);
                        true
                    }
                    EventKind::HoverLost => {
                        let mut m = m.borrow_mut();
                        m.hovered = false;
                        m.schedule_pop_out(ev.time);
                        false
                    }
                    _ => false,
                }),
            );
        }
        let mut me = VolumeOverlay { root, model, nodes, mute_icon, mute_border, glyphs, circulars, last_muted: false };
        me.apply_muted(tree, false);
        me
    }

    #[allow(clippy::too_many_arguments)]
    fn meter(tree: &mut Tree, input: &mut InputManager, parent: NodeId, kind: MeterKind, index: usize, model: &Rc<RefCell<Model>>, circulars: &Circulars, glyphs: &VolumeGlyphs, last_hover: &LastHoverPlayback) -> (MeterNodes, Option<NodeId>, Option<NodeId>) {
        let cs = kind.circle_size();
        let meter_colour = kind.colour();
        let background = gray1();
        let root = composite(tree, parent, if kind == MeterKind::Master { "MasterVolumeMeter" } else { "VolumeMeter" });
        tree.set_auto_size_axes(root, Axes::BOTH);
        tree.set_input(root, InputProps { handle_positional_input: true, ..InputProps::DEFAULT });

        let c = composite(tree, root, "Container");
        tree.set_size(c, v2(cs, cs));
        let buffered = composite(tree, c, "BufferedContainer");
        tree.set_relative_size_axes(buffered, Axes::BOTH);
        tree.set_buffered(buffered, Some(Buffered::default()));

        const PROGRESS_START_RADIUS: f32 = 0.75;
        const PROGRESS_SIZE: f32 = 0.03;
        const PROGRESS_END_RADIUS: f32 = PROGRESS_START_RADIUS + PROGRESS_SIZE;
        const BLUR_AMOUNT: f32 = 5.0;

        let back = circle(tree, buffered, circulars);
        tree.set_relative_size_axes(back, Axes::BOTH);
        tree.set_colour(back, col(background));

        let cc = composite(tree, buffered, "CircularContainer");
        circulars.add(cc);
        tree.set_masking(cc, true);
        centre(tree, cc);
        tree.set_relative_size_axes(cc, Axes::BOTH);
        tree.set_size(cc, v2(PROGRESS_END_RADIUS, PROGRESS_END_RADIUS));
        let bg_progress = tree.add(cc, Kind::CircularProgress);
        centre(tree, bg_progress);
        tree.set_relative_size_axes(bg_progress, Axes::BOTH);
        tree.set_size(bg_progress, v2(1.0, 1.0));
        tree.set_rotation(bg_progress, 180.0);
        tree.set_colour(bg_progress, col(background));
        tree.set_progress(bg_progress, 0.75);
        let covers = composite(tree, cc, "Container");
        centre(tree, covers);
        tree.set_relative_size_axes(covers, Axes::BOTH);
        tree.set_rotation(covers, 180.0);
        let volume_circle = tree.add(covers, Kind::CircularProgress);
        tree.set_relative_size_axes(volume_circle, Axes::BOTH);
        tree.set_size(volume_circle, v2(1.0, 1.0));

        let inner = circle(tree, buffered, circulars);
        tree.set_relative_size_axes(inner, Axes::BOTH);
        centre(tree, inner);
        tree.set_size(inner, v2(PROGRESS_START_RADIUS, PROGRESS_START_RADIUS));
        tree.set_colour(inner, col(background));

        let glow_container = composite(tree, buffered, "Container");
        centre(tree, glow_container);
        tree.set_relative_size_axes(glow_container, Axes::BOTH);
        let glow_size = PROGRESS_START_RADIUS + PROGRESS_SIZE / 1.5;
        tree.set_size(glow_container, v2(glow_size, glow_size));
        tree.set_rotation(glow_container, 180.0);
        let k = -(blur_kernel_size(BLUR_AMOUNT) as f32);
        tree.set_padding(glow_container, MarginPadding::all(k));
        // `.WithEffect(new GlowEffect { Colour = meterColour, BlurSigma = 5, Strength = 5, PadExtent = true })`
        let wrapper = composite(tree, glow_container, "BufferedContainer");
        tree.set_relative_size_axes(wrapper, Axes::BOTH);
        tree.set_size(wrapper, v2(1.0, 1.0));
        tree.set_padding(wrapper, MarginPadding::all(blur_kernel_size(BLUR_AMOUNT) as f32));
        tree.set_buffered(wrapper, Some(glow_effect(BLUR_AMOUNT, opacity(meter_colour, 5.0))));
        let glow_circle = tree.add(wrapper, Kind::CircularProgress);
        tree.set_relative_size_axes(glow_circle, Axes::BOTH);
        tree.set_size(glow_circle, v2(1.0, 1.0));
        tree.set_inner_radius(glow_circle, PROGRESS_SIZE * 0.8);

        let selected_glow = composite(tree, c, "CircularContainer");
        circulars.add(selected_glow);
        tree.set_masking(selected_glow, true);
        tree.set_relative_size_axes(selected_glow, Axes::BOTH);
        tree.set_alpha(selected_glow, 0.0);
        tree.set_edge_effect(selected_glow, EdgeEffect { kind: EdgeEffectType::Glow, colour: opacity(meter_colour, 0.1), radius: 10.0, ..EdgeEffect::default() });
        let b = fill_box(tree, selected_glow);
        tree.set_alpha(b, 0.0);
        tree.set_always_present(b, true);

        // `maxGlow = (text = new OsuSpriteText {...}).WithEffect(new GlowEffect { Colour = Transparent, PadExtent = true })`
        let max_glow = composite(tree, c, "BufferedContainer");
        centre(tree, max_glow);
        tree.set_auto_size_axes(max_glow, Axes::BOTH);
        tree.set_padding(max_glow, MarginPadding::all(blur_kernel_size(5.0) as f32));
        tree.set_buffered(max_glow, Some(glow_effect(5.0, Color4::new(0.0, 0.0, 0.0, 0.0))));
        let text = osu_text(tree, max_glow, "0", OsuFont::numeric().with_size(0.16 * cs));
        centre(tree, text);

        // the label
        let label = composite(tree, root, "Container");
        tree.set_size(label, LABEL_SIZE);
        tree.set_auto_size_axes(label, Axes::X);
        tree.set_masking(label, true);
        tree.set_corner_radius(label, 10.0);
        tree.set_margin(label, MarginPadding { left: cs + 10.0, ..MarginPadding::ZERO });
        tree.set_origin(label, Anchor::CENTRE_LEFT);
        tree.set_anchor(label, Anchor::CENTRE_LEFT);
        let lb = fill_box(tree, label);
        tree.set_colour(lb, col(background));
        let name = osu_text(tree, label, kind.label(), crate::results::util::torus(16.0, FontWeight::Bold));
        centre(tree, name);
        tree.set_margin(name, MarginPadding { left: 32.0, right: 32.0, ..MarginPadding::ZERO });

        // input of the meter
        {
            let m = model.clone();
            input.set_handler(
                root,
                Box::new(move |_tree, _ctx, ev| match &ev.kind {
                    // handle to prevent drawables behind from potentially receiving the mouse down
                    EventKind::MouseDown { .. } => true,
                    EventKind::DragStart { .. } => {
                        let mut m = m.borrow_mut();
                        // `dragDelta = 0; adjustFromDrag(e.Delta)`: the start of a drag carries no movement of its own here
                        m.meters[index].drag_delta = 0.0;
                        true
                    }
                    EventKind::Drag { last, .. } => {
                        let mut m = m.borrow_mut();
                        let dy = ev.mouse_position.y - last.y;
                        if m.meters[index].adjust_from_drag(ev.time, dy) {
                            m.changed(ev.time, index);
                        }
                        true
                    }
                    EventKind::Scroll { delta, precise } => {
                        m.borrow_mut().meter_adjust(ev.time, index, f64::from(delta.y), *precise);
                        true
                    }
                    EventKind::MouseMove { .. } => {
                        m.borrow_mut().select(index);
                        false
                    }
                    EventKind::Hover => {
                        m.borrow_mut().select(index);
                        false
                    }
                    _ => false,
                }),
            );
        }

        // the mute button of the master meter
        let (mut icon_out, mut border_out) = (None, None);
        if kind == MeterKind::Master {
            let button = composite(tree, root, "MuteButton");
            tree.set_anchor(button, Anchor::CENTRE_LEFT);
            tree.set_origin(button, Anchor::CENTRE);
            tree.set_blending(button, BlendingParameters::ADDITIVE);
            tree.set_position(button, v2(cs / 2.0, cs * 0.23));
            tree.set_size(button, v2(30.0, 30.0));
            tree.set_input(button, InputProps { handle_positional_input: true, ..InputProps::DEFAULT });
            let content = composite(tree, button, "Container");
            tree.set_anchor(content, Anchor::CENTRE);
            tree.set_origin(content, Anchor::CENTRE);
            tree.set_relative_size_axes(content, Axes::BOTH);
            tree.set_masking(content, true);
            tree.set_corner_radius(content, 15.0);
            tree.set_corner_exponent(content, 2.0);
            // lazer: MuteButton : OsuButton — the icon and border are added to the button, which lands them in OsuButton's
            // Content (after its Background, in draw order before its empty SpriteText and the hover/flash boxes at
            // Depth MinValue), and OsuButton adds its HoverClickSounds beside the Content.
            let bgb = tree.add_with_depth(content, Kind::Box, f32::MAX);
            tree.set_relative_size_axes(bgb, Axes::BOTH);
            tree.set_size(bgb, v2(1.0, 1.0));
            tree.set_anchor(bgb, Anchor::CENTRE);
            tree.set_origin(bgb, Anchor::CENTRE);
            tree.set_colour(bgb, col(gray1()));
            let icon = add_sprite_icon(tree, content, glyphs.volume_up.clone());
            centre(tree, icon);
            let border = composite(tree, content, "CircularContainer");
            circulars.add(border);
            tree.set_relative_size_axes(border, Axes::BOTH);
            tree.set_masking(border, true);
            tree.set_border_thickness(border, 3.0);
            tree.set_border_colour(border, col(gray1()));
            let ib = fill_box(tree, border);
            tree.set_alpha(ib, 0.0);
            tree.set_always_present(ib, true);
            let sprite_text = tree.add(content, Kind::Text);
            tree.set_type_name(sprite_text, "OsuSpriteText");
            crate::text::init_osu_sprite_text(tree, sprite_text);
            tree.set_text(sprite_text, "");
            tree.set_anchor(sprite_text, Anchor::CENTRE);
            tree.set_origin(sprite_text, Anchor::CENTRE);
            let hover_box = tree.add_with_depth(content, Kind::Box, f32::MIN);
            tree.set_relative_size_axes(hover_box, Axes::BOTH);
            tree.set_size(hover_box, v2(1.0, 1.0));
            tree.set_alpha(hover_box, 0.0);
            tree.set_anchor(hover_box, Anchor::CENTRE);
            tree.set_origin(hover_box, Anchor::CENTRE);
            tree.set_colour(hover_box, col(Color4::WHITE));
            tree.set_blending(hover_box, BlendingParameters::ADDITIVE);
            let flash = tree.add_with_depth(content, Kind::Box, f32::MIN);
            tree.set_relative_size_axes(flash, Axes::BOTH);
            tree.set_size(flash, v2(1.0, 1.0));
            tree.set_alpha(flash, 0.0);
            tree.set_colour(flash, col(opacity(Color4::WHITE, 0.5)));
            tree.set_blending(flash, BlendingParameters::ADDITIVE);
            add_hover_sounds(tree, input, button, HoverSampleSet::Button, true, last_hover.clone(), std::rc::Rc::new(std::cell::Cell::new(true)));
            let m = model.clone();
            input.set_handler(
                button,
                Box::new(move |tree, _ctx, ev| match &ev.kind {
                    EventKind::Click { .. } => {
                        let mut m = m.borrow_mut();
                        let muted = !m.muted;
                        m.set_muted(ev.time, muted);
                        true
                    }
                    EventKind::MouseDown { .. } => true,
                    EventKind::Hover => {
                        // lazer: MuteButton.cs MuteButton.OnHover (`PinkLight`)
                        tree.transform_to(border, Member::BorderColour, Value::Colour(col(from_hex("ff99cc"))), 500.0, Easing::OutQuint);
                        false
                    }
                    EventKind::HoverLost => {
                        // lazer: MuteButton.cs MuteButton.OnHoverLost
                        tree.transform_to(border, Member::BorderColour, Value::Colour(col(gray1())), 500.0, Easing::OutQuint);
                        false
                    }
                    _ => false,
                }),
            );
            icon_out = Some(icon);
            border_out = Some(border);
        }
        (MeterNodes { root, volume_circle, glow_circle, text, max_glow, selected_glow, last_max: false, last_int: None, last_selected: false }, icon_out, border_out)
    }

    fn apply_muted(&mut self, tree: &mut Tree, muted: bool) {
        self.last_muted = muted;
        // `icon.Icon = muted ? VolumeMute : VolumeUp; icon.Size = muted ? 12 : 16; icon.Margin.Right = muted ? 2 : 0`
        let glyph = if muted { self.glyphs.volume_mute.clone() } else { self.glyphs.volume_up.clone() };
        tree.set_texture(self.mute_icon, glyph);
        let s = if muted { 12.0 } else { 16.0 };
        tree.set_size(self.mute_icon, v2(s, s));
        tree.set_margin(self.mute_icon, MarginPadding { right: if muted { 2.0 } else { 0.0 }, ..MarginPadding::ZERO });
    }

    /// The mute button's ring.
    pub fn mute_border(&self) -> NodeId {
        self.mute_border
    }

    pub fn root(&self) -> NodeId {
        self.root
    }

    /// `VolumeOverlay.State.Value == Visible`
    pub fn is_visible(&self) -> bool {
        self.model.borrow().visible
    }

    /// Whether anything of the overlay is on the screen (shown, or fading out).
    pub fn is_present(&self, tree: &Tree) -> bool {
        self.model.borrow().visible || tree.node(self.root).alpha > 0.0
    }

    /// `IsMuted`
    pub fn is_muted(&self) -> bool {
        self.model.borrow().muted
    }

    /// Which meter is selected.
    pub fn selected(&self) -> Option<MeterKind> {
        self.model.borrow().selected.map(|i| METERS[i])
    }

    /// The value of a meter (`Bindable.Value`).
    pub fn value(&self, kind: MeterKind) -> f64 {
        self.model.borrow().meters[kind.index()].value()
    }

    /// The bindables changed elsewhere (the settings panel): a changed value shows the overlay, like `Bindable.ValueChanged`.
    pub fn set_values(&mut self, values: [f64; 4], now: f64) {
        let mut m = self.model.borrow_mut();
        for (i, v) in values.into_iter().enumerate() {
            if m.meters[i].set(now, v) {
                // the host knows this value already: no `Value` event
                m.show(now);
            }
        }
    }

    /// `VolumeOverlay.Adjust(action, amount, isPrecise)`: whether it was handled.
    pub fn adjust(&mut self, action: VolumeAction, amount: f64, is_precise: bool, now: f64) -> bool {
        self.model.borrow_mut().adjust(now, action, amount, is_precise)
    }

    /// `Show()`
    pub fn show(&mut self, now: f64) {
        self.model.borrow_mut().show(now);
    }

    /// Whether a screen position is over the overlay (it takes the pointer there while it shows).
    pub fn contains(&self, tree: &Tree, p: Vec2) -> bool {
        self.model.borrow().visible && tree.contains(self.root, p)
    }

    pub fn take_events(&mut self) -> Vec<VolumeEvent> {
        std::mem::take(&mut self.model.borrow_mut().events)
    }

    /// One frame at `now` (the tree's clock time): the model's clock, then what it shows.
    pub fn update(&mut self, tree: &mut Tree, input: &mut InputManager, now: f64) {
        let _ = input;
        let present = self.is_present(tree);
        let fade = {
            let mut m = self.model.borrow_mut();
            m.update(now, present);
            m.fade.take()
        };
        match fade {
            // PopIn: `ClearTransforms(); this.FadeIn(100)`
            Some(true) => {
                tree.clear_transforms(self.root, None);
                tree.apply_op(self.root, Op::FadeIn { duration: 100.0, easing: Easing::None });
                tree.set_input(self.root, InputProps { handle_positional_input: true, propagate_input: true, ..InputProps::DEFAULT });
            }
            // PopOut: `this.FadeOut(100)`
            Some(false) => {
                tree.apply_op(self.root, Op::FadeOut { duration: 100.0, easing: Easing::None });
                tree.set_input(self.root, InputProps { handle_positional_input: true, propagate_input: false, ..InputProps::DEFAULT });
            }
            None => {}
        }
        let (muted, shown): (bool, Vec<(f64, bool)>) = {
            let m = self.model.borrow();
            (m.muted, m.meters.iter().map(|x| (x.display.value(), x.selected)).collect())
        };
        if muted != self.last_muted {
            self.apply_muted(tree, muted);
        }
        for (i, (display, selected)) in shown.into_iter().enumerate() {
            let kind = METERS[i];
            let n = &mut self.nodes[i];
            // `DisplayVolume`
            let int = (display * 100.0).round_ties_even() as i32;
            let max = display >= f64::from(0.995f32);
            if n.last_int != Some(int) || n.last_max != max {
                n.last_int = Some(int);
                if max {
                    tree.set_text(n.text, "MAX");
                    tree.set_buffered(n.max_glow, Some(glow_effect(5.0, opacity(kind.colour(), 2.0))));
                } else {
                    tree.set_text_fmt(n.text, format_args!("{int}"));
                    if n.last_max {
                        tree.set_buffered(n.max_glow, Some(glow_effect(5.0, Color4::new(0.0, 0.0, 0.0, 0.0))));
                    }
                }
                n.last_max = max;
                tree.set_progress(n.volume_circle, display * 0.75);
                tree.set_progress(n.glow_circle, display * 0.75);
            }
            if selected != n.last_selected {
                n.last_selected = selected;
                if selected {
                    tree.apply_op(n.root, Op::ScaleTo { scale: v2(1.04, 1.04), duration: TRANSITION_LENGTH, easing: Easing::OutExpo });
                    tree.apply_op(n.selected_glow, Op::FadeIn { duration: TRANSITION_LENGTH, easing: Easing::OutExpo });
                } else {
                    tree.apply_op(n.root, Op::ScaleTo { scale: v2(1.0, 1.0), duration: TRANSITION_LENGTH, easing: Easing::OutExpo });
                    tree.apply_op(n.selected_glow, Op::FadeOut { duration: TRANSITION_LENGTH, easing: Easing::OutExpo });
                }
            }
        }
        self.circulars.update(tree);
    }

    /// The nodes of a meter's root, for tests and the host's hit test.
    pub fn meter_root(&self, kind: MeterKind) -> NodeId {
        self.nodes[kind.index()].root
    }

    /// The text node of a meter's number.
    pub fn meter_text(&self, kind: MeterKind) -> NodeId {
        self.nodes[kind.index()].text
    }
}

/// `new GlowEffect { Colour = colour (already multiplied by Strength), BlurSigma = sigma, PadExtent = true }`: a `BufferedContainer` that draws
/// a blurred copy in front, additively, and the original.
fn glow_effect(sigma: f32, effect_colour: Color4) -> Buffered {
    Buffered {
        blur_sigma: v2(sigma, sigma),
        draw_original: true,
        effect_in_front: true,
        effect_colour: col(effect_colour),
        effect_blending: BlendingParameters::ADDITIVE,
        ..Buffered::default()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn meter(value: f64) -> Meter {
        Meter::new(MeterKind::Music, value, 0.0)
    }

    #[test]
    fn the_bindable_rounds_to_hundredths_half_to_even() {
        assert_eq!(to_hundredths(0.5), 50);
        assert_eq!(to_hundredths(0.504), 50);
        assert_eq!(to_hundredths(0.506), 51);
        // 0.005 / 0.01 = 0.5 -> 0 (even); 0.015 / 0.01 = 1.5 -> 2
        assert_eq!(to_hundredths(0.005), 0);
        assert_eq!(to_hundredths(0.015), 2);
        assert_eq!(to_hundredths(-1.0), 0);
        assert_eq!(to_hundredths(7.0), 100);
    }

    #[test]
    fn a_scroll_step_is_a_hundredth_per_unit_of_delta() {
        let mut m = meter(0.5);
        // not precise: Math.Sign(delta) * Math.Max(0.01, |delta * 0.01|): a delta of 1 is one hundredth, 10 is ten hundredths
        m.adjust(0.0, 1.0, false);
        assert_eq!(m.hundredths, 51);
        // the second scroll within 150 ms is multiplied by 1.8: 1 * 1.8 -> 0.018 -> rounds to 2 hundredths from 51 (53)
        m.adjust(10.0, 1.0, false);
        assert_eq!(m.hundredths, 53);
        // then 3.24, 5.832 -> capped at 5
        m.adjust(20.0, 1.0, false);
        assert_eq!(m.hundredths, 56);
        m.adjust(30.0, 1.0, false);
        // 5 * 0.01 from 56
        assert_eq!(m.hundredths, 61);
        m.adjust(40.0, 1.0, false);
        assert_eq!(m.hundredths, 66);
        // the acceleration is capped at 5
        assert_eq!(m.acceleration, 5.0);
    }

    #[test]
    fn the_acceleration_resets_150_ms_after_the_last_scroll() {
        let mut model = Model::new([0.5; 4], 0.0);
        model.meter_adjust(0.0, 1, 1.0, false);
        assert!(model.meters[1].acceleration > 1.0);
        model.update(149.0, false);
        assert!(model.meters[1].acceleration > 1.0);
        model.update(150.0, false);
        assert_eq!(model.meters[1].acceleration, 1.0);
    }

    #[test]
    fn a_precise_scroll_collects_until_a_hundredth() {
        let mut m = meter(0.5);
        // 0.3 * 0.01 = 0.003 per event: nothing until the sum reaches 0.01 (the fourth: 0.012)
        for t in [0.0, 1000.0, 2000.0] {
            // (the acceleration resets by the model's clock after 150 ms)
            m.acceleration = 1.0;
            assert!(!m.adjust(t, 0.3, true));
            assert_eq!(m.hundredths, 50);
        }
        m.acceleration = 1.0;
        assert!(m.adjust(3000.0, 0.3, true));
        assert_eq!(m.hundredths, 51);
        assert!((m.scroll_accumulation - 0.002).abs() < 1e-12);
    }

    #[test]
    fn a_drag_moves_a_hundredth_per_two_pixels() {
        let mut m = meter(0.5);
        // dragging up (negative y) raises the volume: 4 px / 200 = 0.02
        assert!(!m.adjust_from_drag(0.0, -1.0));
        assert!(m.adjust_from_drag(0.0, -3.0));
        assert_eq!(m.hundredths, 52);
        assert_eq!(m.drag_delta, 0.0);
    }

    #[test]
    fn the_overlay_shows_on_the_first_key_and_adjusts_on_the_next() {
        let mut m = Model::new([0.5, 0.5, 0.5, 0.5], 0.0);
        // hidden: IncreaseVolume only shows it, and selects the master meter
        assert!(m.adjust(0.0, VolumeAction::IncreaseVolume, 1.0, false));
        assert!(m.visible);
        assert_eq!(m.selected, Some(0));
        assert_eq!(m.meters[0].hundredths, 50);
        assert!(m.adjust(10.0, VolumeAction::IncreaseVolume, 1.0, false));
        assert_eq!(m.meters[0].hundredths, 51);
        assert!(m.events.contains(&VolumeEvent::Value(MeterKind::Master, 0.51)));
        // Alt+Right: the next meter
        assert!(m.adjust(20.0, VolumeAction::NextVolumeMeter, 1.0, false));
        assert_eq!(m.selected, Some(1));
        // wraps
        m.set_selected(Some(3));
        m.select_next();
        assert_eq!(m.selected, Some(0));
        m.select_previous();
        assert_eq!(m.selected, Some(3));
        // hidden: the meter keys do nothing
        let mut h = Model::new([0.5; 4], 0.0);
        assert!(!h.adjust(0.0, VolumeAction::NextVolumeMeter, 1.0, false));
    }

    #[test]
    fn the_overlay_hides_one_second_after_the_last_change_unless_hovered() {
        let mut m = Model::new([0.5; 4], 0.0);
        m.show(100.0);
        m.update(1099.0, true);
        assert!(m.visible);
        m.meter_adjust(1099.0, 0, 1.0, false);
        m.update(2000.0, true);
        assert!(m.visible);
        m.update(2099.0, true);
        assert!(!m.visible);
        assert!(m.events.contains(&VolumeEvent::Hidden));
        // hovered when the delay ends: it stays
        m.show(3000.0);
        m.hovered = true;
        m.update(4000.0, true);
        assert!(m.visible);
        // the hover is lost: a new delay
        m.hovered = false;
        m.schedule_pop_out(4100.0);
        m.update(5100.0, true);
        assert!(!m.visible);
    }

    #[test]
    fn the_display_follows_the_value_in_400_ms_out_quint_and_ticks() {
        let mut m = Model::new([0.5; 4], 0.0);
        // the first reveal: the display runs up from 0 (400 ms), ticking at most every 30 ms
        m.show(0.0);
        m.update(100.0, true);
        let d = m.meters[0].display.value();
        // OutQuint at 0.25: 1 - 0.75^5 = 0.7627...; 0.5 * 0.7627 = 0.3813
        assert!((d - 0.5 * (1.0 - 0.75f64.powi(5))).abs() < 1e-9, "{d}");
        let ticks = m.events.iter().filter(|e| matches!(e, VolumeEvent::Sample(p) if p.name == "UI/notch-tick")).count();
        assert!(ticks >= 1);
        m.update(400.0, true);
        assert_eq!(m.meters[0].display.value(), 0.5);
        // a tick at 100: frequency 0.99 + [0, 0.02) + 0.381 * 0.1
        let f = m.events.iter().find_map(|e| match e {
            VolumeEvent::Sample(p) if p.name == "UI/notch-tick" => Some(p.frequency),
            _ => None,
        });
        let f = f.expect("a tick");
        assert!(f > 0.99 + 0.038 && f < 1.03 + 0.038, "{f}");
    }

    #[test]
    fn ticks_at_the_ends_are_pitched_down_by_half() {
        let mut m = Model::new([0.0; 4], 0.0);
        m.show(0.0);
        m.meter_adjust(100.0, 1, 1.0, false);
        // down to 0 from 1 hundredth
        m.meters[1].set(1000.0, 0.01);
        m.update(1000.0, true);
        m.events.clear();
        m.meters[1].set(2000.0, 0.0);
        m.update(2000.0, true);
        m.update(2400.0, true);
        let f = m.events.iter().find_map(|e| match e {
            VolumeEvent::Sample(p) if p.name == "UI/notch-tick" => Some(p.frequency),
            _ => None,
        });
        // at 0 the pitch is 0.99 + [0, 0.02) + 0 - 0.5
        let f = f.expect("a tick at 0");
        assert!(f > 0.48 && f < 0.52, "{f}");
    }

    #[test]
    fn selecting_a_meter_plays_the_hover_sound_once() {
        let mut m = Model::new([0.5; 4], 0.0);
        m.select(2);
        m.select(2);
        let hovers = m.events.iter().filter(|e| matches!(e, VolumeEvent::Sample(p) if p.name == "UI/button-hover")).count();
        assert_eq!(hovers, 1);
        assert_eq!(m.selected, Some(2));
        assert!(m.meters[2].selected);
        m.select(1);
        assert!(!m.meters[2].selected);
    }

    #[test]
    fn mute_toggles_and_shows_the_overlay() {
        let mut m = Model::new([0.5; 4], 0.0);
        assert!(m.adjust(0.0, VolumeAction::ToggleMute, 1.0, false));
        assert!(m.muted);
        assert!(m.visible);
        assert!(m.events.contains(&VolumeEvent::Muted(true)));
        assert!(m.adjust(10.0, VolumeAction::ToggleMute, 1.0, false));
        assert!(!m.muted);
    }
}
