//! The legacy skin's score, accuracy and combo counters.
//!
//! lazer: osu.Game/Skinning/{LegacyScoreCounter, LegacyAccuracyCounter, LegacyDefaultComboCounter, LegacyRollingCounter}.cs,
//! osu.Game/Screens/Play/HUD/{GameplayScoreCounter, GameplayAccuracyCounter}.cs, osu.Game/Graphics/UserInterface/{RollingCounter,
//! ScoreCounter, PercentageCounter}.cs

use super::text::{legacy_sprite_text, LegacyFontStore};
use crate::hud::util::*;
use osu_ui::*;

fn counter_root(tree: &mut Tree, parent: NodeId, type_name: &'static str) -> NodeId {
    let n = composite(tree, parent, type_name);
    tree.set_auto_size_axes(n, Axes::BOTH);
    n
}

/// `LegacyScoreCounter` (`ScoreCounter`: `RollingDuration` 1000, `Easing.Out`; `RequiredDisplayDigits` 6, or 8 for the classic mode).
pub struct LegacyScoreCounter {
    pub root: NodeId,
    pub text: NodeId,
    rolling: Rolling,
    shown: i64,
    width: usize,
}

impl LegacyScoreCounter {
    // lazer: osu.Game/Skinning/LegacyScoreCounter.cs LegacyScoreCounter
    pub fn add(tree: &mut Tree, parent: NodeId, font: &LegacyFontStore) -> LegacyScoreCounter {
        let root = counter_root(tree, parent, "LegacyScoreCounter");
        tree.set_anchor(root, Anchor::TOP_RIGHT);
        tree.set_origin(root, Anchor::TOP_RIGHT);
        tree.set_scale(root, v2(0.96, 0.96));
        tree.set_margin(root, MarginPadding { left: 10.0, right: 10.0, ..MarginPadding::ZERO });
        // CreateSpriteText: `new LegacySpriteText(LegacyFont.Score) { Anchor/Origin = TopRight, FixedWidth = true }`
        let text = legacy_sprite_text(tree, root, font, true);
        tree.set_anchor(text, Anchor::TOP_RIGHT);
        tree.set_origin(text, Anchor::TOP_RIGHT);
        let width = 6;
        tree.set_text_fmt(text, format_args!("{:0w$}", 0, w = width));
        LegacyScoreCounter { root, text, rolling: Rolling::new(0.0, true), shown: 0, width }
    }

    /// `GameplayScoreCounter`'s `scoreDisplayMode` handler (`ScoreCounter.displayDigitsChanged`: the format string is that many zeros).
    pub fn set_required_digits(&mut self, tree: &mut Tree, count: usize) {
        if self.width != count {
            self.width = count;
            tree.set_text_fmt(self.text, format_args!("{:0w$}", self.shown, w = self.width));
        }
    }

    pub fn update(&mut self, tree: &mut Tree, now: f64, at: f64, total_score: i64) {
        self.rolling.set_current(at, now, total_score as f64, 1000.0, Easing::Out);
        let v = self.rolling.displayed(now) as i64;
        if v != self.shown {
            self.shown = v;
            tree.set_text_fmt(self.text, format_args!("{v:0w$}", w = self.width));
        }
    }
}

/// `LegacyAccuracyCounter` (`PercentageCounter`: 375 ms, `OutQuad`).
pub struct LegacyAccuracyCounter {
    pub root: NodeId,
    pub text: NodeId,
    rolling: Rolling,
    shown: f64,
}

impl LegacyAccuracyCounter {
    // lazer: osu.Game/Skinning/LegacyAccuracyCounter.cs LegacyAccuracyCounter
    pub fn add(tree: &mut Tree, parent: NodeId, font: &LegacyFontStore) -> LegacyAccuracyCounter {
        let root = counter_root(tree, parent, "LegacyAccuracyCounter");
        tree.set_anchor(root, Anchor::TOP_RIGHT);
        tree.set_origin(root, Anchor::TOP_RIGHT);
        tree.set_scale(root, v2(0.6 * 0.96, 0.6 * 0.96));
        tree.set_margin(root, MarginPadding { top: 9.0, bottom: 9.0, left: 17.0, right: 17.0 });
        let text = legacy_sprite_text(tree, root, font, true);
        tree.set_anchor(text, Anchor::TOP_RIGHT);
        tree.set_origin(text, Anchor::TOP_RIGHT);
        tree.set_text_fmt(text, format_args!("{}", Accuracy(1.0)));
        LegacyAccuracyCounter { root, text, rolling: Rolling::new(1.0, false), shown: 1.0 }
    }

    pub fn update(&mut self, tree: &mut Tree, now: f64, at: f64, accuracy: f64) {
        self.rolling.set_current(at, now, accuracy, 375.0, Easing::OutQuad);
        let v = self.rolling.displayed(now);
        if v != self.shown {
            self.shown = v;
            tree.set_text_fmt(self.text, format_args!("{}", Accuracy(v)));
        }
    }
}

const BIG_POP_OUT_DURATION: f64 = 300.0;
const SMALL_POP_OUT_DURATION: f64 = 100.0;
const FADE_OUT_DURATION: f64 = 100.0;
/// "Duration in milliseconds for the counter roll-up animation for each element."
const ROLLING_DURATION: f64 = 20.0;

/// `TransformTo(nameof(DisplayedCount), value, duration)` on an `int`: from what is shown when it starts, no easing.
#[derive(Clone, Copy, Debug, Default)]
struct CountTransform {
    from: i32,
    to: i32,
    start: f64,
    end: f64,
    active: bool,
}

impl CountTransform {
    fn begin(&mut self, now: f64, from: i32, to: i32, duration: f64) {
        *self = CountTransform { from, to, start: now, end: now + duration, active: true };
    }

    /// The value at `now`, and whether the transform still runs after it.
    fn value(&mut self, now: f64) -> Option<i32> {
        if !self.active {
            return None;
        }
        if now >= self.end {
            self.active = false;
            return Some(self.to);
        }
        let t = (now - self.start) / (self.end - self.start);
        Some(round_half_even(f64::from(self.from) + t * f64::from(self.to - self.from)) as i32)
    }

    fn finish(&mut self) -> Option<i32> {
        if self.active {
            self.active = false;
            Some(self.to)
        } else {
            None
        }
    }
}

/// `LegacyDefaultComboCounter`: the "103x" counter with a pop-out of the new count and a small bump of the displayed one.
///
/// A combo that changes by more than one between two frames is handled as one change (lazer runs the handler once per judgement).
pub struct LegacyComboCounter {
    pub root: NodeId,
    counter_container: NodeId,
    pop_out: NodeId,
    displayed_text: NodeId,
    /// `Current.Value`
    current: i32,
    previous_value: i32,
    displayed_count: i32,
    is_rolling: bool,
    scheduled_pop_out_id: u32,
    /// `Scheduler.AddDelayed(scheduledPopOutSmall(id), 160)`: the time and the id.
    scheduled: Option<(f64, u32)>,
    roll: CountTransform,
    /// The text being formatted (kept so a frame allocates nothing).
    text: String,
}

impl LegacyComboCounter {
    // lazer: osu.Game/Skinning/LegacyDefaultComboCounter.cs LegacyDefaultComboCounter (the constructor, LoadComplete, updateLayout)
    pub fn add(tree: &mut Tree, parent: NodeId, font: &LegacyFontStore) -> LegacyComboCounter {
        let root = counter_root(tree, parent, "LegacyDefaultComboCounter");
        tree.set_anchor(root, Anchor::BOTTOM_LEFT);
        tree.set_origin(root, Anchor::BOTTOM_LEFT);
        tree.set_margin(root, MarginPadding::all(10.0));
        tree.set_scale(root, v2(1.28, 1.28));
        let counter_container = composite(tree, root, "Container");
        tree.set_always_present(counter_container, true);
        let pop_out = legacy_sprite_text(tree, counter_container, font, false);
        tree.set_alpha(pop_out, 0.0);
        tree.set_blending(pop_out, BlendingParameters::ADDITIVE);
        tree.set_anchor(pop_out, Anchor::BOTTOM_LEFT);
        tree.set_bypass_auto_size_axes(pop_out, Axes::BOTH);
        let displayed_text = legacy_sprite_text(tree, counter_container, font, false);
        tree.set_alpha(displayed_text, 0.0);
        tree.set_always_present(displayed_text, true);
        tree.set_anchor(displayed_text, Anchor::BOTTOM_LEFT);
        tree.set_bypass_auto_size_axes(displayed_text, Axes::BOTH);

        let mut me = LegacyComboCounter { root, counter_container, pop_out, displayed_text, current: 0, previous_value: 0, displayed_count: 0, is_rolling: false, scheduled_pop_out_id: 0, scheduled: None, roll: CountTransform::default(), text: String::new() };
        // LoadComplete
        tree.set_text(displayed_text, &format_count(0));
        tree.set_text(pop_out, &format_count(0));
        // `Current.BindValueChanged(combo => updateCount(combo.NewValue == 0), true)`: the first call, `IsLoaded` already
        me.update_count(tree, 0.0, true);
        me.update_layout(tree);
        me
    }

    /// `formatCount`
    fn format_count(&mut self, count: i32) -> &str {
        use std::fmt::Write;
        self.text.clear();
        let _ = write!(self.text, "{count}x");
        &self.text
    }

    // lazer: LegacyDefaultComboCounter.updateLayout
    fn update_layout(&mut self, tree: &mut Tree) {
        const FONT_HEIGHT_RATIO: f32 = 0.625;
        const VERTICAL_OFFSET: f32 = 9.0;
        tree.flush_text();
        let h = tree.node(self.displayed_text).size.y;
        tree.set_origin_position(self.displayed_text, v2(0.0, FONT_HEIGHT_RATIO * h + VERTICAL_OFFSET));
        tree.set_position(self.displayed_text, v2(0.0, -(1.0 - FONT_HEIGHT_RATIO) * h + VERTICAL_OFFSET));
        let h = tree.node(self.pop_out).size.y;
        // In stable, the bigger pop out scales a bit to the left
        tree.set_origin_position(self.pop_out, v2(3.0, FONT_HEIGHT_RATIO * h + VERTICAL_OFFSET));
        tree.set_position(self.pop_out, v2(0.0, -(1.0 - FONT_HEIGHT_RATIO) * h + VERTICAL_OFFSET));
        let size = tree.node(self.displayed_text).size;
        tree.set_size(self.counter_container, size);
    }

    /// One frame: the processor's combo, then what the HUD's update does with the scheduler and the `DisplayedCount` transform.
    pub fn update(&mut self, tree: &mut Tree, now: f64, combo: i32) {
        if combo != self.current {
            self.current = combo;
            self.update_count(tree, now, combo == 0);
        }
        // UpdateSubTree: the transforms (`DisplayedCount`), then the scheduler
        if let Some(v) = self.roll.value(now) {
            self.set_displayed_count(tree, now, v);
        }
        if let Some((at, id)) = self.scheduled
            && at <= now
        {
            self.scheduled = None;
            // scheduledPopOutSmall: "Too late; scheduled task invalidated"
            if id == self.scheduled_pop_out_id {
                let next = self.displayed_count + 1;
                self.set_displayed_count(tree, now, next);
            }
        }
    }

    // lazer: LegacyDefaultComboCounter.updateCount
    fn update_count(&mut self, tree: &mut Tree, now: f64, rolling: bool) {
        let prev = self.previous_value;
        self.previous_value = self.current;
        if !rolling {
            if let Some(v) = self.roll.finish() {
                self.set_displayed_count(tree, now, v);
            }
            self.is_rolling = false;
            self.set_displayed_count(tree, now, prev);
            if prev + 1 == self.current {
                self.on_count_increment(tree, now, prev, self.current);
            } else {
                self.on_count_change(tree, self.current, now);
            }
        } else {
            self.on_count_rolling(tree, now, self.displayed_count, self.current);
            self.is_rolling = true;
        }
    }

    /// The `DisplayedCount` setter.
    // lazer: LegacyDefaultComboCounter.DisplayedCount
    fn set_displayed_count(&mut self, tree: &mut Tree, now: f64, value: i32) {
        if self.displayed_count == value {
            return;
        }
        if self.is_rolling {
            self.on_displayed_count_rolling(tree, value);
        } else if self.displayed_count + 1 == value {
            self.on_displayed_count_increment(tree, now, value);
        } else {
            self.on_displayed_count_change(tree, value);
        }
        self.displayed_count = value;
    }

    fn transform_pop_out(&mut self, tree: &mut Tree, new_value: i32) {
        tree.set_text(self.pop_out, self.format_count(new_value));
        let s = tree.apply_op(self.pop_out, Op::ScaleTo { scale: v2(1.56, 1.56), duration: 0.0, easing: Easing::None });
        tree.seq_append_op(s, Op::ScaleTo { scale: v2(1.0, 1.0), duration: BIG_POP_OUT_DURATION, easing: Easing::None });
        let s = tree.apply_op(self.pop_out, Op::FadeTo { alpha: 0.6, duration: 0.0, easing: Easing::None });
        tree.seq_append_op(s, Op::FadeOut { duration: BIG_POP_OUT_DURATION, easing: Easing::None });
    }

    fn transform_no_pop_out(&mut self, tree: &mut Tree, new_value: i32) {
        tree.set_text(self.displayed_text, self.format_count(new_value));
        tree.flush_text();
        let size = tree.node(self.displayed_text).size;
        tree.set_size(self.counter_container, size);
        tree.apply_op(self.displayed_text, Op::ScaleTo { scale: v2(1.0, 1.0), duration: 0.0, easing: Easing::None });
    }

    fn transform_pop_out_small(&mut self, tree: &mut Tree, new_value: i32) {
        tree.set_text(self.displayed_text, self.format_count(new_value));
        tree.flush_text();
        let size = tree.node(self.displayed_text).size;
        tree.set_size(self.counter_container, size);
        let s = tree.apply_op(self.displayed_text, Op::ScaleTo { scale: v2(1.0, 1.0), duration: 0.0, easing: Easing::None });
        let s = tree.seq_then(s, 0.0);
        let s = tree.seq_append_op(s, Op::ScaleTo { scale: v2(1.1, 1.1), duration: SMALL_POP_OUT_DURATION / 2.0, easing: Easing::In });
        let s = tree.seq_then(s, 0.0);
        tree.seq_append_op(s, Op::ScaleTo { scale: v2(1.0, 1.0), duration: SMALL_POP_OUT_DURATION / 2.0, easing: Easing::Out });
    }

    fn on_count_increment(&mut self, tree: &mut Tree, now: f64, current_value: i32, new_value: i32) {
        self.scheduled_pop_out_id += 1;
        if self.displayed_count < current_value {
            let next = self.displayed_count + 1;
            self.set_displayed_count(tree, now, next);
        }
        // `Show()`: `this.FadeIn()`
        tree.apply_op(self.displayed_text, Op::FadeIn { duration: 0.0, easing: Easing::None });
        self.transform_pop_out(tree, new_value);
        // `Scheduler.AddDelayed(..., big_pop_out_duration - 140)`
        self.scheduled = Some((now + BIG_POP_OUT_DURATION - 140.0, self.scheduled_pop_out_id));
    }

    fn on_count_rolling(&mut self, tree: &mut Tree, now: f64, current_value: i32, new_value: i32) {
        self.scheduled_pop_out_id += 1;
        // Hides displayed count if was increasing from 0 to 1 but didn't finish
        if current_value == 0 && new_value == 0 {
            tree.apply_op(self.displayed_text, Op::FadeOut { duration: FADE_OUT_DURATION, easing: Easing::None });
        }
        // transformRoll: `this.TransformTo(DisplayedCount, newValue, |difference| * rolling_duration)`
        let difference = f64::from((current_value - new_value).abs());
        self.roll.begin(now, current_value, new_value, difference * ROLLING_DURATION);
    }

    fn on_count_change(&mut self, tree: &mut Tree, new_value: i32, now: f64) {
        self.scheduled_pop_out_id += 1;
        if new_value == 0 {
            // `FadeOut()`: duration 0
            tree.apply_op(self.displayed_text, Op::FadeOut { duration: 0.0, easing: Easing::None });
        }
        self.set_displayed_count(tree, now, new_value);
    }

    fn on_displayed_count_rolling(&mut self, tree: &mut Tree, new_value: i32) {
        if new_value == 0 {
            tree.apply_op(self.displayed_text, Op::FadeOut { duration: FADE_OUT_DURATION, easing: Easing::None });
        } else {
            tree.apply_op(self.displayed_text, Op::FadeIn { duration: 0.0, easing: Easing::None });
        }
        self.transform_no_pop_out(tree, new_value);
    }

    fn on_displayed_count_change(&mut self, tree: &mut Tree, new_value: i32) {
        tree.apply_op(self.displayed_text, Op::FadeTo { alpha: if new_value == 0 { 0.0 } else { 1.0 }, duration: 0.0, easing: Easing::None });
        self.transform_no_pop_out(tree, new_value);
    }

    fn on_displayed_count_increment(&mut self, tree: &mut Tree, _now: f64, new_value: i32) {
        tree.apply_op(self.displayed_text, Op::FadeIn { duration: 0.0, easing: Easing::None });
        self.transform_pop_out_small(tree, new_value);
    }
}

/// `formatCount`
fn format_count(count: i32) -> String {
    format!("{count}x")
}
