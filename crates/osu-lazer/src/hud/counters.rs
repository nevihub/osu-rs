//! The Argon HUD counters: score, accuracy, combo and performance points.
//!
//! lazer: osu.Game/Screens/Play/HUD/{ArgonScoreCounter, GameplayScoreCounter, ArgonAccuracyCounter, GameplayAccuracyCounter,
//! ArgonComboCounter, ComboCounter, ArgonPerformancePointsCounter, PerformancePointsCounter}.cs,
//! osu.Game/Graphics/UserInterface/{RollingCounter, ScoreCounter, PercentageCounter}.cs
//!
//! Each counter owns a `Rolling` (`RollingCounter.DisplayedCount` and its `TransformTo`) and rewrites its text when the displayed value
//! changes. The tree nodes are the classes' own: the root is the counter (a `Container` with `AutoSizeAxes = Both`), its child the
//! text component.

use super::counter_text::{CounterStores, CounterText};
use super::util::*;
use osu_ui::*;

/// `RollingDuration` of every Argon counter.
const ROLLING_DURATION: f64 = 250.0;

fn counter_root(tree: &mut Tree, parent: NodeId, type_name: &'static str) -> NodeId {
    let n = composite(tree, parent, type_name);
    tree.set_auto_size_axes(n, Axes::BOTH);
    n
}

fn digits(mut c: i64) -> usize {
    let mut d = 1;
    while {
        c /= 10;
        c > 0
    } {
        d += 1;
    }
    d
}

/// `ArgonScoreCounter`
pub struct ScoreCounter {
    pub root: NodeId,
    pub text: CounterText,
    rolling: Rolling,
    shown: i64,
    /// `RequiredDisplayDigits` (6 for `ScoringMode.Standardised`)
    required_digits: usize,
}

impl ScoreCounter {
    pub fn add(tree: &mut Tree, parent: NodeId, stores: CounterStores) -> ScoreCounter {
        let root = counter_root(tree, parent, "ArgonScoreCounter");
        // `ArgonScoreCounter.CreateText`: ArgonScoreTextComponent(Anchor.TopRight, "SCORE"), ShowLabel = false (ArgonSkin sets it)
        let mut text = CounterText::add(tree, root, Anchor::TOP_RIGHT, Some("SCORE"), stores, 0.25, false);
        tree.set_type_name(text.root, "ArgonScoreTextComponent");
        text.set_text(tree, "0");
        let required_digits = 6;
        text.set_wireframe_len(tree, required_digits.max(1));
        ScoreCounter { root, text, rolling: Rolling::new(0.0, true), shown: 0, required_digits }
    }

    /// `GameplayScoreCounter`'s `scoreDisplayMode` handler: `RequiredDisplayDigits` is 6 for `Standardised`, 8 for `Classic`.
    pub fn set_required_digits(&mut self, tree: &mut Tree, count: usize) {
        if self.required_digits != count {
            self.required_digits = count;
            // ArgonScoreCounter.updateWireframe (the RequiredDisplayDigits handler)
            let n = self.required_digits.max(digits(self.shown));
            self.text.set_wireframe_len(tree, n);
        }
    }

    /// One frame: `Current.Value` (the processor's display score) and the clock's time.
    pub fn update(&mut self, tree: &mut Tree, now: f64, at: f64, total_score: i64) {
        // lazer: ScoreCounter: RollingEasing = Easing.Out, RollingDuration 250 (ArgonScoreCounter)
        self.rolling.set_current(at, now, total_score as f64, ROLLING_DURATION, Easing::Out);
        let v = self.rolling.displayed(now) as i64;
        if v != self.shown {
            self.shown = v;
            self.text.set_text_fmt(tree, format_args!("{v}"));
            // ArgonScoreCounter.updateWireframe
            let n = self.required_digits.max(digits(v));
            self.text.set_wireframe_len(tree, n);
        }
    }
}

/// `ArgonAccuracyCounter`
pub struct AccuracyCounter {
    pub root: NodeId,
    pub whole: CounterText,
    pub fraction: CounterText,
    pub percent: CounterText,
    rolling: Rolling,
    shown: f64,
    shown_parts: Option<(&'static str, i64, i64)>,
}

impl AccuracyCounter {
    pub fn add(tree: &mut Tree, parent: NodeId, stores: CounterStores) -> AccuracyCounter {
        let root = counter_root(tree, parent, "ArgonAccuracyCounter");
        let text = composite(tree, root, "ArgonAccuracyTextComponent");
        tree.set_auto_size_axes(text, Axes::BOTH);
        let flow = tree.add(text, Kind::FillFlow);
        tree.set_direction(flow, FillDirection::Horizontal);
        tree.set_auto_size_axes(flow, Axes::BOTH);
        let holder = composite(tree, flow, "Container");
        tree.set_auto_size_axes(holder, Axes::BOTH);
        let mut whole = CounterText::add(tree, holder, Anchor::TOP_RIGHT, Some("ACCURACY"), stores, 0.25, true);
        whole.set_wireframe_template(tree, "###");
        let mut fraction = CounterText::add(tree, flow, Anchor::TOP_LEFT, None, stores, 0.25, false);
        fraction.set_wireframe_template(tree, ".##");
        tree.set_scale(fraction.root, v2(0.5, 0.5));
        let mut percent = CounterText::add(tree, flow, Anchor::TOP_LEFT, None, stores, 0.25, false);
        percent.set_text(tree, "%");
        percent.set_wireframe_template(tree, "#");
        // ArgonAccuracyTextComponent.LoadComplete: ShowLabel.BindValueChanged
        let show_label = true;
        tree.set_margin(fraction.root, MarginPadding { top: if show_label { 12.0 * 2.0 + 4.0 } else { 4.0 }, ..MarginPadding::ZERO });
        tree.set_margin(percent.root, MarginPadding { top: if show_label { 12.0 } else { 0.0 }, ..MarginPadding::ZERO });
        let mut me = AccuracyCounter { root, whole, fraction, percent, rolling: Rolling::new(1.0, false), shown: f64::NAN, shown_parts: None };
        me.write(tree, 1.0);
        me
    }

    fn write(&mut self, tree: &mut Tree, v: f64) {
        // ArgonAccuracyTextComponent.Text: "100.00%" -> "100" and ".00"
        self.shown = v;
        let parts = accuracy_parts(v);
        if self.shown_parts == Some(parts) {
            return;
        }
        self.shown_parts = Some(parts);
        let (sign, whole, frac) = parts;
        self.whole.set_text_fmt(tree, format_args!("{sign}{whole}"));
        self.fraction.set_text_fmt(tree, format_args!(".{frac:02}"));
    }

    pub fn update(&mut self, tree: &mut Tree, now: f64, at: f64, accuracy: f64) {
        // PercentageCounter: RollingDuration 375 in the base class, 250 in ArgonAccuracyCounter; easing OutQuad
        self.rolling.set_current(at, now, accuracy, ROLLING_DURATION, Easing::OutQuad);
        let v = self.rolling.displayed(now);
        if v != self.shown {
            self.write(tree, v);
        }
    }
}

/// `ArgonComboCounter`
pub struct ComboCounter {
    pub root: NodeId,
    pub text: CounterText,
    rolling: Rolling,
    shown: i32,
    last_combo: i32,
    started: bool,
}

impl ComboCounter {
    pub fn add(tree: &mut Tree, parent: NodeId, stores: CounterStores) -> ComboCounter {
        let root = counter_root(tree, parent, "ArgonComboCounter");
        let mut text = CounterText::add(tree, root, Anchor::TOP_LEFT, Some("COMBO"), stores, 0.25, true);
        text.set_text(tree, "0x");
        text.set_wireframe_len(tree, 2);
        ComboCounter { root, text, rolling: Rolling::new(0.0, true), shown: 0, last_combo: 0, started: false }
    }

    /// `ArgonComboCounter.load`'s `Current.BindValueChanged`: the number container pops, a miss flashes the text red.
    fn on_combo_changed(&mut self, tree: &mut Tree, old: i32, new: i32) {
        let was_increase = new > old;
        let was_miss = old > 1 && new == 0;
        let sx = tree.node(self.text.number_container).scale.x;
        let new_scale = (sx * if was_increase { 1.1 } else { 0.8 }).clamp(0.6, 1.4);
        let duration = if was_miss { 2000.0 } else { 500.0 };
        tree.apply_op(self.text.number_container, Op::ScaleTo { scale: v2(new_scale, new_scale), duration: 0.0, easing: Easing::None });
        let s = tree.apply_op(self.text.number_container, Op::ScaleTo { scale: v2(1.0, 1.0), duration, easing: Easing::OutQuint });
        let _ = s;
        if was_miss {
            tree.apply_op(self.text.root, Op::FlashColour { colour: col(Color4::new(1.0, 0.0, 0.0, 1.0)), duration, easing: Easing::OutQuint });
        }
    }

    pub fn update(&mut self, tree: &mut Tree, now: f64, at: f64, combo: i32) {
        if !self.started {
            // the handler is bound in `load`, before the first value arrives from the processor: no pop for the initial value
            self.started = true;
            self.last_combo = combo;
        } else if combo != self.last_combo {
            let old = self.last_combo;
            self.last_combo = combo;
            self.on_combo_changed(tree, old, combo);
        }
        // ComboCounter.GetProportionalDuration is unused: IsRollingProportional is false
        self.rolling.set_current(at, now, combo as f64, ROLLING_DURATION, Easing::OutQuad);
        let v = self.rolling.displayed(now) as i32;
        if v != self.shown {
            self.shown = v;
            self.text.set_text_fmt(tree, format_args!("{v}x"));
            // ArgonComboCounter.getDigitsRequiredForDisplayCount: DisplayXSymbol -> 2 + further digits
            let n = 1 + digits(v as i64);
            self.text.set_wireframe_len(tree, n);
        }
    }
}

/// osu-rs practice extra: a watched replay's global unstable rate and mean hit error (ms) as two
/// Argon-style counters side by side (`UR`, `MEAN`), in the look of [`PerformancePointsCounter`]
/// (`ArgonCounterTextComponent` label over segmented digits). Lazer's `argon-counter` glyph store
/// has digits and a dot but no sign glyphs, so the mean's sign rides on its label (`MEAN +` when
/// late, `MEAN -` when early) and the digits are its magnitude; `None` (no hit yet) shows `0.0`.
pub struct HitErrorReadout {
    pub root: NodeId,
    pub ur: CounterText,
    pub mean: CounterText,
    shown: Option<(String, String, bool)>,
}

impl HitErrorReadout {
    pub fn add(tree: &mut Tree, parent: NodeId, stores: CounterStores) -> HitErrorReadout {
        let root = composite(tree, parent, "ReplayHitErrorReadout");
        tree.set_auto_size_axes(root, Axes::BOTH);
        let flow = tree.add(root, Kind::FillFlow);
        tree.set_direction(flow, FillDirection::Horizontal);
        tree.set_auto_size_axes(flow, Axes::BOTH);
        tree.set_spacing(flow, v2(18.0, 0.0));
        let mut ur = CounterText::add(tree, flow, Anchor::TOP_LEFT, Some("UR"), stores, 0.25, true);
        ur.set_text(tree, "0.0");
        ur.set_wireframe_len(tree, 3);
        let mut mean = CounterText::add(tree, flow, Anchor::TOP_LEFT, Some("MEAN +"), stores, 0.25, true);
        mean.set_text(tree, "0.0");
        mean.set_wireframe_len(tree, 3);
        HitErrorReadout { root, ur, mean, shown: None }
    }

    /// Shows global `ur` and `mean` hit error (ms, positive is late); `None` shows `0.0`.
    pub fn set(&mut self, tree: &mut Tree, ur: Option<f64>, mean: Option<f64>) {
        let ur_s = ur.map_or_else(|| "0.0".to_string(), |u| format!("{u:.1}"));
        let late = mean.is_none_or(|m| m >= 0.0);
        let mean_s = mean.map_or_else(|| "0.0".to_string(), |m| format!("{:.1}", m.abs()));
        let key = (ur_s.clone(), mean_s.clone(), late);
        if self.shown.as_ref() == Some(&key) {
            return;
        }
        self.shown = Some(key);
        self.ur.set_text(tree, &ur_s);
        self.ur.set_wireframe_len(tree, ur_s.chars().count());
        self.mean.set_text(tree, &mean_s);
        self.mean.set_wireframe_len(tree, mean_s.chars().count());
        tree.set_text(self.mean.label, if late { "MEAN +" } else { "MEAN -" });
    }
}

/// `ArgonPerformancePointsCounter`
pub struct PerformancePointsCounter {
    pub root: NodeId,
    pub text: CounterText,
    rolling: Rolling,
    shown: i32,
    valid: bool,
}

impl PerformancePointsCounter {
    const ALPHA_WHEN_INVALID: f32 = 0.3;

    pub fn add(tree: &mut Tree, parent: NodeId, stores: CounterStores) -> PerformancePointsCounter {
        let root = counter_root(tree, parent, "ArgonPerformancePointsCounter");
        let mut text = CounterText::add(tree, root, Anchor::TOP_RIGHT, Some("PP"), stores, 0.25, true);
        text.set_text(tree, "0");
        text.set_wireframe_len(tree, 3);
        // `IsValid` starts false; the first judgement of a map with attributes sets it. lazer's counter has the 0.3 alpha only after
        // `IsValid` went true and false again, because the setter returns early when the value is unchanged.
        PerformancePointsCounter { root, text, rolling: Rolling::new(0.0, true), shown: 0, valid: false }
    }

    /// `pp`: `None` while the host has no value.
    pub fn update(&mut self, tree: &mut Tree, now: f64, pp: Option<f64>) {
        let valid = pp.is_some();
        if valid != self.valid {
            self.valid = valid;
            tree.apply_op(self.text.root, Op::FadeTo { alpha: if valid { 1.0 } else { Self::ALPHA_WHEN_INVALID }, duration: 1000.0, easing: Easing::OutQuint });
        }
        // `(int)Math.Round(..., MidpointRounding.AwayFromZero)`
        let target = pp.map(|p| p.round()).unwrap_or(self.rolling.current);
        self.rolling.set_current(now, now, target, ROLLING_DURATION, Easing::OutQuad);
        let v = self.rolling.displayed(now) as i32;
        if v != self.shown {
            self.shown = v;
            self.text.set_text_fmt(tree, format_args!("{v}"));
            // ArgonPerformancePointsCounter.updateWireframe: at least 3 digits
            self.text.set_wireframe_len(tree, 3.max(digits(v as i64)));
        }
    }
}
