//! The Triangles skin's HUD components: `DefaultScoreCounter`, `DefaultAccuracyCounter`, `DefaultComboCounter`,
//! `TrianglesPerformancePointsCounter`, `DefaultHealthDisplay`, `DefaultKeyCounterDisplay`.
//!
//! lazer: osu.Game/Screens/Play/HUD/{DefaultScoreCounter, DefaultAccuracyCounter, DefaultComboCounter, ComboCounter,
//! GameplayScoreCounter, GameplayAccuracyCounter, DefaultHealthDisplay, HealthDisplay, DefaultKeyCounter, DefaultKeyCounterDisplay,
//! KeyCounterDisplay, KeyCounter}.cs, osu.Game/Skinning/Triangles/TrianglesPerformancePointsCounter.cs,
//! osu.Game/Graphics/UserInterface/{RollingCounter, ScoreCounter, PercentageCounter}.cs

use super::feed::*;
use super::textures::HudTextures;
use super::util::*;
use osu_judge::HitResult;
use osu_ui::*;

fn blue_lighter() -> Color4 {
    hex("ddffff")
}

fn counter_root(tree: &mut Tree, parent: NodeId, type_name: &'static str) -> NodeId {
    let n = composite(tree, parent, type_name);
    tree.set_auto_size_axes(n, Axes::BOTH);
    tree.set_colour(n, col(blue_lighter()));
    n
}

fn numeric(size: f32, fixed_width: bool) -> FontUsage {
    OsuFont::get_font(Typeface::Venera, size, FontWeight::Bold, false, fixed_width)
}

/// `DefaultScoreCounter` (`ScoreCounter`: 1000 ms, `Easing.Out`; six digits for the standardised mode).
pub struct DefaultScoreCounter {
    pub root: NodeId,
    text: NodeId,
    rolling: Rolling,
    shown: i64,
    /// `RequiredDisplayDigits`: 6 for `ScoringMode.Standardised`, 8 for `Classic`.
    width: usize,
}

impl DefaultScoreCounter {
    pub fn add(tree: &mut Tree, parent: NodeId) -> DefaultScoreCounter {
        let root = counter_root(tree, parent, "DefaultScoreCounter");
        let text = osu_text(tree, root, "000000", numeric(40.0, true));
        tree.set_anchor(root, Anchor::TOP_CENTRE);
        tree.set_origin(root, Anchor::TOP_CENTRE);
        DefaultScoreCounter { root, text, rolling: Rolling::new(0.0, true), shown: 0, width: 6 }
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

/// `DefaultAccuracyCounter` (`PercentageCounter`: 375 ms, `OutQuad`).
pub struct DefaultAccuracyCounter {
    pub root: NodeId,
    text: NodeId,
    rolling: Rolling,
    shown: f64,
}

impl DefaultAccuracyCounter {
    pub fn add(tree: &mut Tree, parent: NodeId) -> DefaultAccuracyCounter {
        let root = counter_root(tree, parent, "DefaultAccuracyCounter");
        let text = osu_text(tree, root, &format_accuracy(1.0), numeric(20.0, true));
        DefaultAccuracyCounter { root, text, rolling: Rolling::new(1.0, false), shown: 1.0 }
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

/// `DefaultComboCounter` (`RollingDuration` is the `RollingCounter` default, 0: the value follows at once).
pub struct DefaultComboCounter {
    pub root: NodeId,
    text: NodeId,
    rolling: Rolling,
    shown: i32,
}

impl DefaultComboCounter {
    pub fn add(tree: &mut Tree, parent: NodeId) -> DefaultComboCounter {
        let root = counter_root(tree, parent, "DefaultComboCounter");
        let text = osu_text(tree, root, "0x", numeric(20.0, false));
        DefaultComboCounter { root, text, rolling: Rolling::new(0.0, true), shown: 0 }
    }

    pub fn update(&mut self, tree: &mut Tree, now: f64, at: f64, combo: i32) {
        self.rolling.set_current(at, now, f64::from(combo), 0.0, Easing::OutQuad);
        let v = self.rolling.displayed(now) as i32;
        if v != self.shown {
            self.shown = v;
            tree.set_text_fmt(self.text, format_args!("{v}x"));
        }
    }
}

/// `TrianglesPerformancePointsCounter` (proportional rolling, 500 ms; the text dims while the attributes are not valid).
pub struct TrianglesPerformancePointsCounter {
    pub root: NodeId,
    component: NodeId,
    text: NodeId,
    rolling: Rolling,
    shown: i32,
    valid: bool,
}

impl TrianglesPerformancePointsCounter {
    const ALPHA_WHEN_INVALID: f32 = 0.3;

    pub fn add(tree: &mut Tree, parent: NodeId) -> TrianglesPerformancePointsCounter {
        let root = counter_root(tree, parent, "TrianglesPerformancePointsCounter");
        // `TextComponent { Alpha = alpha_when_invalid }`
        let component = composite(tree, root, "TextComponent");
        tree.set_auto_size_axes(component, Axes::BOTH);
        let flow = tree.add(component, Kind::FillFlow);
        tree.set_auto_size_axes(flow, Axes::BOTH);
        tree.set_spacing(flow, v2(2.0, 2.0));
        let text = osu_text(tree, flow, "0", numeric(16.0, true));
        tree.set_anchor(text, Anchor::BOTTOM_LEFT);
        tree.set_origin(text, Anchor::BOTTOM_LEFT);
        let pp = osu_text(tree, flow, "pp", numeric(8.0, false));
        tree.set_anchor(pp, Anchor::BOTTOM_LEFT);
        tree.set_origin(pp, Anchor::BOTTOM_LEFT);
        tree.set_padding(pp, MarginPadding { bottom: 1.5, ..MarginPadding::ZERO });
        tree.set_alpha(component, Self::ALPHA_WHEN_INVALID);
        TrianglesPerformancePointsCounter { root, component, text, rolling: Rolling::new(0.0, true), shown: 0, valid: false }
    }

    pub fn update(&mut self, tree: &mut Tree, now: f64, pp: Option<f64>) {
        let valid = pp.is_some();
        if valid != self.valid {
            self.valid = valid;
            tree.apply_op(self.component, Op::FadeTo { alpha: if valid { 1.0 } else { Self::ALPHA_WHEN_INVALID }, duration: 1000.0, easing: Easing::OutQuint });
        }
        let target = pp.map(|p| p.round()).unwrap_or(self.rolling.current);
        self.rolling.set_current(now, now, target, 500.0, Easing::OutQuad);
        let v = self.rolling.displayed(now) as i32;
        if v != self.shown {
            self.shown = v;
            tree.set_text_fmt(self.text, format_args!("{v}"));
        }
    }
}

// ---- health -----------------------------------------------------------------------------------------------------------------

const BASE_GLOW_OPACITY: f32 = 0.6;
const GLOW_MAX_HITS: f32 = 8.0;
const GLOW_FADE_DELAY: f64 = 100.0;
const GLOW_FADE_TIME: f64 = 500.0;
const INCREASE_DELAY: f64 = 150.0;

fn blue_darker() -> Color4 {
    hex("2299bb")
}

/// `DefaultHealthDisplay` on `HealthDisplay`.
pub struct DefaultHealthDisplay {
    pub root: NodeId,
    fill: NodeId,
    // HealthDisplay
    loaded: bool,
    last_time: f64,
    current: f64,
    last_value: f64,
    initial_health: f64,
    initial_next: Option<f64>,
    current_tween: ScalarTween,
    /// `Scheduler.AddOnce(Flash)` from an initial-animation step: runs on the next frame's scheduler pass.
    flash_queued: bool,
    /// A hit judgement this frame asked for `Flash` (run this frame).
    flash_judgement: bool,
    /// `fill.EdgeEffect.Colour`
    glow: TransformedValue,
}

impl DefaultHealthDisplay {
    pub fn add(tree: &mut Tree, parent: NodeId) -> DefaultHealthDisplay {
        const PADDING: f32 = 20.0;
        const BAR_HEIGHT: f32 = 5.0;
        let root = composite(tree, parent, "DefaultHealthDisplay");
        let inner = composite(tree, root, "Container");
        let back = box_node(tree, inner);
        fill_parent(tree, back);
        tree.set_colour(back, col(Color4::BLACK));
        let fill = composite(tree, inner, "Container");
        let fill_box = box_node(tree, fill);
        fill_parent(tree, fill_box);
        fill_parent(tree, fill);
        tree.set_size(fill, v2(0.0, 1.0));
        tree.set_masking(fill, true);
        tree.set_anchor(inner, Anchor::CENTRE_LEFT);
        tree.set_origin(inner, Anchor::CENTRE_LEFT);
        fill_parent(tree, inner);
        tree.set_padding(inner, MarginPadding { top: PADDING, bottom: PADDING, ..MarginPadding::ZERO });
        tree.set_relative_size_axes(root, Axes::X);
        tree.set_size(root, v2(1.0, BAR_HEIGHT + PADDING * 2.0));
        // load: `AccentColour = BlueLighter`, `GlowColour = BlueDarker`
        tree.set_colour(fill, col(blue_lighter()));
        let glow = TransformedValue::new(BASE_GLOW_OPACITY);
        let me = DefaultHealthDisplay {
            root,
            fill,
            loaded: false,
            last_time: 0.0,
            current: 0.0,
            last_value: 0.0,
            initial_health: 0.0,
            initial_next: None,
            current_tween: ScalarTween::default(),
            flash_queued: false,
            flash_judgement: false,
            glow,
        };
        me.write_glow(tree);
        me
    }

    fn write_glow(&self, tree: &mut Tree) {
        tree.set_edge_effect(self.fill, EdgeEffect { kind: EdgeEffectType::Glow, radius: 8.0, roundness: 4.0, offset: Vec2::ZERO, colour: with_alpha(blue_darker(), self.glow.value()), hollow: false });
    }

    /// `HealthDisplay.Update`, the scheduler and transforms that run before it, and `DefaultHealthDisplay.Update`.
    pub fn update(&mut self, tree: &mut Tree, frame: &HudFrame) {
        let now = frame.time;
        let health = frame.state.health;
        if !self.loaded {
            // HealthDisplay.LoadComplete
            self.loaded = true;
            self.last_time = now;
            self.initial_health = health;
            if self.current < health {
                self.initial_next = Some(now + INCREASE_DELAY);
            } else {
                self.current = health;
            }
        }
        let elapsed = now - self.last_time;
        self.last_time = now;
        self.glow.set_time(now);

        // UpdateSubTree: `UpdateTransforms()` (the `Current` tween), then the scheduler, then `Update()`
        if let Some(v) = self.current_tween.value(now) {
            self.current = v;
        }
        // The initial step's `Scheduler.AddOnce(Flash)` from the previous frame runs in this frame's scheduler pass
        // (see health.rs); a judgement's runs this frame
        let flash_now = std::mem::take(&mut self.flash_queued);

        // HealthDisplay.onNewJudgement
        for j in frame.judgements {
            if j.result.is_hit() && j.result != HitResult::IgnoreHit {
                self.flash_judgement = true;
            }
        }
        // the scheduler: lazer: HealthDisplay.startInitialAnimation
        if let Some(t) = self.initial_next
            && t <= now
        {
            let mut next = t + INCREASE_DELAY;
            if next < now {
                next = now + INCREASE_DELAY;
            }
            self.initial_next = Some(next);
            let new_value = (self.current + 0.05f32 as f64).min(health);
            self.current_tween.start_deferred(now, self.current, new_value, INCREASE_DELAY, Easing::None);
            self.flash_queued = true;
            if new_value >= health {
                self.finish_initial_animation();
            }
        }
        if flash_now || self.flash_judgement {
            self.flash_judgement = false;
            self.flash(now);
        }
        // the fill's own transforms (a child: updated after the display's `Update`; here before the width is read)
        self.glow.update();

        // HealthDisplay.Update
        if self.initial_next.is_none() || health != self.initial_health {
            self.current = health;
            if self.initial_next.is_some() {
                self.finish_initial_animation();
            }
        }
        if (self.last_value - self.current).abs() > 0.001 {
            self.last_value = self.current;
        }

        // DefaultHealthDisplay.Update: `fill.Width = Interpolation.ValueAt(Math.Clamp(Clock.ElapsedFrameTime, 0, 200), fill.Width,
        // (float)Current.Value, 0, 200, Easing.OutQuint)`
        let width = tree.node(self.fill).size.x;
        let w = value_at_f32(elapsed.clamp(0.0, 200.0), width, self.current as f32, 0.0, 200.0, Easing::OutQuint);
        tree.set_width(self.fill, w);
        self.write_glow(tree);
    }

    fn finish_initial_animation(&mut self) {
        if self.initial_next.is_none() {
            return;
        }
        self.initial_next = None;
        if let Some(v) = self.current_tween.finish() {
            self.current = v;
        }
    }

    // lazer: DefaultHealthDisplay.Flash
    fn flash(&mut self, now: f64) {
        let _ = now;
        let peak = (self.glow.value() + (1.0 - BASE_GLOW_OPACITY) / GLOW_MAX_HITS).min(1.0);
        self.glow.fade_then(peak, 50.0, Easing::OutQuint, GLOW_FADE_DELAY, (BASE_GLOW_OPACITY, GLOW_FADE_TIME, Easing::OutQuint));
    }
}

/// `Interpolation.ValueAt(double, float, float, double, double, Easing)`
fn value_at_f32(time: f64, v1: f32, v2: f32, start: f64, end: f64, easing: Easing) -> f32 {
    if v1 == v2 {
        return v1;
    }
    let current = time - start;
    let duration = end - start;
    if current == 0.0 {
        return v1;
    }
    if duration == 0.0 {
        return v2;
    }
    let t = easing.apply(current / duration);
    (f64::from(v1) + t * (f64::from(v2) - f64::from(v1))) as f32
}

// ---- key counters ---------------------------------------------------------------------------------------------------------

const KEY_FADE_TIME: f64 = 80.0;
const TRIGGER_NAMES: [&str; 3] = ["B1", "B2", "B3"];

struct DefaultKeyCounter {
    glow: NodeId,
    text_layer: NodeId,
    count_text: NodeId,
    shown_count: i32,
    active: bool,
    started: bool,
}

pub struct DefaultKeyCounterDisplay {
    pub root: NodeId,
    counters: Vec<DefaultKeyCounter>,
}

fn key_down_text_colour() -> Color4 {
    // Color4.DarkGray
    rgba(169, 169, 169, 255)
}

impl DefaultKeyCounterDisplay {
    /// `visible` is `AlwaysVisible || ConfigVisibility` (replay or key overlay).
    pub fn add(tree: &mut Tree, parent: NodeId, textures: &HudTextures, visible: bool) -> DefaultKeyCounterDisplay {
        let root = composite(tree, parent, "DefaultKeyCounterDisplay");
        let content = composite(tree, root, "Container");
        tree.set_auto_size_axes(content, Axes::BOTH);
        let flow = tree.add(content, Kind::FillFlow);
        tree.set_direction(flow, FillDirection::Horizontal);
        tree.set_auto_size_axes(flow, Axes::BOTH);
        let mut counters = Vec::new();
        for name in TRIGGER_NAMES {
            counters.push(add_key_counter(tree, flow, textures, name));
        }
        tree.set_alpha(content, 0.0);
        tree.set_auto_size_axes(root, Axes::BOTH);
        // UpdateVisibility: `Content.FadeTo(visible ? 1 : 0, 100)`, `Content.AlwaysPresent = visible`
        tree.apply_op(content, Op::FadeTo { alpha: if visible { 1.0 } else { 0.0 }, duration: 100.0, easing: Easing::None });
        tree.set_always_present(content, visible);
        DefaultKeyCounterDisplay { root, counters }
    }

    pub fn update(&mut self, tree: &mut Tree, keys: &[KeyState; 3]) {
        for (c, k) in self.counters.iter_mut().zip(keys) {
            if !c.started {
                c.started = true;
                c.shown_count = k.count;
                tree.set_text_fmt(c.count_text, format_args!("{}", Thousands(i64::from(k.count))));
                if k.down {
                    c.set_active(tree, true);
                }
                continue;
            }
            if k.count != c.shown_count {
                c.shown_count = k.count;
                tree.set_text_fmt(c.count_text, format_args!("{}", Thousands(i64::from(k.count))));
            }
            if k.down != c.active {
                c.set_active(tree, k.down);
            }
        }
    }
}

impl DefaultKeyCounter {
    // lazer: DefaultKeyCounter.updateGlowSprite
    fn set_active(&mut self, tree: &mut Tree, show: bool) {
        self.active = show;
        let alpha = f64::from(tree.node(self.glow).alpha);
        if show {
            let remaining = KEY_FADE_TIME * (1.0 - alpha);
            tree.apply_op(self.glow, Op::FadeIn { duration: remaining, easing: Easing::OutQuint });
            tree.apply_op(self.text_layer, Op::FadeColour { colour: col(key_down_text_colour()), duration: remaining, easing: Easing::OutQuint });
        } else {
            let remaining = 8.0 * KEY_FADE_TIME * alpha;
            tree.apply_op(self.glow, Op::FadeOut { duration: remaining, easing: Easing::OutQuint });
            tree.apply_op(self.text_layer, Op::FadeColour { colour: col(Color4::WHITE), duration: remaining, easing: Easing::OutQuint });
        }
    }
}

// lazer: DefaultKeyCounter.load
fn add_key_counter(tree: &mut Tree, parent: NodeId, textures: &HudTextures, name: &str) -> DefaultKeyCounter {
    let node = composite(tree, parent, "DefaultKeyCounter");
    let button = tree.add(node, Kind::Sprite);
    tree.set_texture(button, textures.key_up.clone());
    tree.set_anchor(button, Anchor::CENTRE);
    tree.set_origin(button, Anchor::CENTRE);
    let glow = tree.add(node, Kind::Sprite);
    tree.set_texture(glow, textures.key_glow.clone());
    tree.set_anchor(glow, Anchor::CENTRE);
    tree.set_origin(glow, Anchor::CENTRE);
    tree.set_alpha(glow, 0.0);
    let text_layer = composite(tree, node, "Container");
    tree.set_anchor(text_layer, Anchor::CENTRE);
    tree.set_origin(text_layer, Anchor::CENTRE);
    let label = osu_text(tree, text_layer, name, numeric(12.0, false));
    tree.set_anchor(label, Anchor::CENTRE);
    tree.set_origin(label, Anchor::CENTRE);
    tree.set_relative_position_axes(label, Axes::BOTH);
    tree.set_position(label, v2(0.0, -0.25));
    tree.set_colour(label, col(Color4::WHITE));
    let count_text = osu_text(tree, text_layer, "0", OsuFont::default_font());
    tree.set_anchor(count_text, Anchor::CENTRE);
    tree.set_origin(count_text, Anchor::CENTRE);
    tree.set_relative_position_axes(count_text, Axes::BOTH);
    tree.set_position(count_text, v2(0.0, 0.25));
    tree.set_colour(count_text, col(Color4::WHITE));
    fill_parent(tree, text_layer);
    // `Height = buttonSprite.DrawHeight; Width = buttonSprite.DrawWidth`
    let d = tree.draw_size(button);
    tree.set_size(node, d);
    DefaultKeyCounter { glow, text_layer, count_text, shown_count: 0, active: false, started: false }
}
