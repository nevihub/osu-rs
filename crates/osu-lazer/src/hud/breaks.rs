//! `BreakOverlay` (the "remaining time" display between two parts of a map) with `BreakTracker`'s period logic, `BreakInfo`,
//! `RemainingTimeCounter` and `BreakArrows`.
//!
//! lazer: osu.Game/Screens/Play/BreakOverlay.cs, osu.Game/Screens/Play/BreakTracker.cs, osu.Game/Utils/PeriodTracker.cs,
//! osu.Game/Screens/Play/Break/{BreakInfo,BreakInfoLine,RemainingTimeCounter,BreakArrows,GlowIcon,BlurredIcon}.cs,
//! osu.Game/Graphics/Containers/ParallaxContainer.cs, osu.Game/Graphics/Sprites/GlowingDrawable.cs, osu-framework Counter
//!
//! Shortcuts: the glow and blur of the icons are drawn by osu-render's buffered container (`Node::buffered`); the `BreakTracker.IsBreakTime` bindable has no
//! reader here (the playfield's own break behaviour is not part of the HUD), `scoreProcessor.Rank` is `RankFromScore` of the feed's
//! accuracy and miss count with the `AdjustRank` of Hidden and Flashlight (other rank-adjusting mods are not modelled),
//! `OsuSetting.MenuParallaxScale` is its default 1.

use super::feed::HudSetup;
use super::util::*;
use osu_ui::*;

/// `BreakOverlay.BREAK_FADE_DURATION` (`BreakPeriod.MIN_BREAK_DURATION / 2`)
pub const BREAK_FADE_DURATION: f64 = 650.0 / 2.0;
const REMAINING_TIME_CONTAINER_MAX_SIZE: f32 = 0.3;
const VERTICAL_MARGIN: f32 = 15.0;

const GLOW_ICON_SIZE: f32 = 60.0;
const GLOW_ICON_BLUR_SIGMA: f32 = 10.0;
const GLOW_ICON_FINAL_OFFSET: f32 = 0.22;
const GLOW_ICON_OFFSCREEN_OFFSET: f32 = 0.6;
const BLURRED_ICON_BLUR_SIGMA: f32 = 20.0;
const BLURRED_ICON_SIZE: f32 = 130.0;
const BLURRED_ICON_FINAL_OFFSET: f32 = 0.38;
const BLURRED_ICON_OFFSCREEN_OFFSET: f32 = 0.7;

/// `ScoreRank`
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum ScoreRank {
    D,
    C,
    B,
    A,
    S,
    SH,
    X,
    XH,
}

impl ScoreRank {
    /// The rank's `LocalisableDescription` (`BeatmapsStrings.RankX` ...): "SS" for X.
    pub fn description(self) -> &'static str {
        match self {
            ScoreRank::D => "D",
            ScoreRank::C => "C",
            ScoreRank::B => "B",
            ScoreRank::A => "A",
            ScoreRank::S => "S",
            ScoreRank::SH => "S+",
            ScoreRank::X => "SS",
            ScoreRank::XH => "SS+",
        }
    }
}

/// `OsuScoreProcessor.RankFromScore` followed by the `AdjustRank` of the mods (`ModHidden`, `ModFlashlight`: X to XH, S to SH).
// lazer: osu.Game/Rulesets/Scoring/ScoreProcessor.cs ScoreProcessor.RankFromScore, osu.Game.Rulesets.Osu/Scoring/OsuScoreProcessor.cs RankFromScore
pub fn rank_from_score(accuracy: f64, misses: u32, mods: &[&str]) -> ScoreRank {
    let mut rank = if accuracy == 1.0 {
        ScoreRank::X
    } else if accuracy >= 0.95 {
        ScoreRank::S
    } else if accuracy >= 0.9 {
        ScoreRank::A
    } else if accuracy >= 0.8 {
        ScoreRank::B
    } else if accuracy >= 0.7 {
        ScoreRank::C
    } else {
        ScoreRank::D
    };
    if matches!(rank, ScoreRank::S | ScoreRank::X) && misses > 0 {
        rank = ScoreRank::A;
    }
    if mods.iter().any(|m| matches!(*m, "HD" | "FL")) {
        rank = match rank {
            ScoreRank::X => ScoreRank::XH,
            ScoreRank::S => ScoreRank::SH,
            r => r,
        };
    }
    rank
}

/// `PeriodTracker` over the breaks with an effect, each ending `BREAK_FADE_DURATION` early (`BreakTracker.Breaks`).
struct PeriodTracker {
    periods: Vec<(f64, f64)>,
    nearest_index: usize,
}

impl PeriodTracker {
    // lazer: osu.Game/Utils/PeriodTracker.cs PeriodTracker.IsInAny
    fn is_in_any(&mut self, time: f64) -> Option<(f64, f64)> {
        if self.periods.is_empty() {
            return None;
        }
        if time > self.periods[self.nearest_index].1 {
            while time > self.periods[self.nearest_index].1 && self.nearest_index < self.periods.len() - 1 {
                self.nearest_index += 1;
            }
        } else {
            while time < self.periods[self.nearest_index].0 && self.nearest_index > 0 {
                self.nearest_index -= 1;
            }
        }
        let nearest = self.periods[self.nearest_index];
        (time >= nearest.0 && time <= nearest.1).then_some(nearest)
    }
}

/// `ParallaxContainer`: the container and its inner `content`.
struct Parallax {
    root: NodeId,
    content: NodeId,
    amount: f32,
}

/// `BreakArrows`: the glowing and the blurred chevrons.
struct BreakArrows {
    parallax: [Parallax; 2],
    left_glow: NodeId,
    right_glow: NodeId,
    left_blurred: NodeId,
    right_blurred: NodeId,
}

pub struct BreakOverlay {
    pub root: NodeId,
    fade: NodeId,
    adjustment_box: NodeId,
    remaining_box: NodeId,
    counter: NodeId,
    counter_text: NodeId,
    info: NodeId,
    accuracy_text: NodeId,
    grade_text: NodeId,
    arrows: BreakArrows,
    tracker: PeriodTracker,
    current: Option<(f64, f64)>,
    /// The latest `Counter.CountTo` run: the absolute start and the value it counts down from.
    count_run: Option<(f64, f64)>,
    count: f64,
    mods: Vec<&'static str>,
    last_accuracy: Option<f64>,
    last_rank: Option<ScoreRank>,
    now: f64,
    elapsed: f64,
}

fn torus(size: f32, weight: FontWeight) -> FontUsage {
    OsuFont::get_font(Typeface::Torus, size, weight, false, false)
}

impl BreakOverlay {
    /// `new BreakOverlay(scoreProcessor) { Clock = FrameStableClock, BreakTracker = ... }`, loaded, in `parent`.
    pub fn add(tree: &mut Tree, parent: NodeId, setup: &HudSetup, clock: ClockId, circulars: &mut Vec<NodeId>) -> BreakOverlay {
        let root = composite(tree, parent, "BreakOverlay");
        tree.set_clock(root, Some(clock));
        // RemoveCompletedTransforms => false (inherited by the children added below)
        tree.set_remove_completed_transforms(root, false);

        let fade = composite(tree, root, "Container");
        tree.set_alpha(fade, 0.0);

        // the glow behind the display
        let glow = composite(tree, fade, "CircularContainer");
        tree.set_anchor(glow, Anchor::CENTRE);
        tree.set_origin(glow, Anchor::CENTRE);
        tree.set_masking(glow, true);
        tree.set_edge_effect(
            glow,
            EdgeEffect { kind: EdgeEffectType::Shadow, radius: 260.0, roundness: 12.0, offset: Vec2::ZERO, colour: with_alpha(gray(0.2), 0.8), hollow: false },
        );
        let glow_box = box_node(tree, glow);
        tree.set_alpha(glow_box, 0.0);
        tree.set_always_present(glow_box, true);
        fill_parent(tree, glow_box);
        tree.set_width(glow, 80.0);
        tree.set_height(glow, 4.0);
        circulars.push(glow);

        // remainingTimeAdjustmentBox { remainingTimeBox = new Circle }
        let adjustment_box = composite(tree, fade, "Container");
        let remaining_box = circle(tree, adjustment_box, circulars);
        tree.set_anchor(remaining_box, Anchor::CENTRE);
        tree.set_origin(remaining_box, Anchor::CENTRE);
        tree.set_relative_size_axes(remaining_box, Axes::X);
        tree.set_height(remaining_box, 8.0);
        tree.set_anchor(adjustment_box, Anchor::CENTRE);
        tree.set_origin(adjustment_box, Anchor::CENTRE);
        tree.set_auto_size_axes(adjustment_box, Axes::Y);
        tree.set_relative_size_axes(adjustment_box, Axes::X);
        tree.set_width(adjustment_box, 0.0);

        // remainingTimeCounter
        let counter = composite(tree, fade, "RemainingTimeCounter");
        // `Font = OsuFont.Numeric.With(size: 33)`
        let counter_text = osu_text(tree, counter, "", OsuFont::get_font(Typeface::Venera, 33.0, FontWeight::Bold, false, false));
        tree.set_anchor(counter_text, Anchor::CENTRE);
        tree.set_origin(counter_text, Anchor::CENTRE);
        tree.set_auto_size_axes(counter, Axes::BOTH);
        tree.set_anchor(counter, Anchor::CENTRE);
        tree.set_origin(counter, Anchor::BOTTOM_CENTRE);
        tree.set_y(counter, -VERTICAL_MARGIN);

        // info
        let info = composite(tree, fade, "BreakInfo");
        let flow = tree.add(info, Kind::FillFlow);
        let title = osu_text(tree, flow, "CURRENT PROGRESS", torus(15.0, FontWeight::Bold));
        tree.set_anchor(title, Anchor::TOP_CENTRE);
        tree.set_origin(title, Anchor::TOP_CENTRE);
        let lines = tree.add(flow, Kind::FillFlow);
        let (_, accuracy_text) = break_info_line(tree, lines, "PercentageBreakInfoLine", "Accuracy");
        let (_, grade_text) = break_info_line(tree, lines, "BreakInfoLine", "Grade");
        tree.set_auto_size_axes(lines, Axes::BOTH);
        tree.set_origin(lines, Anchor::TOP_CENTRE);
        tree.set_anchor(lines, Anchor::TOP_CENTRE);
        tree.set_direction(lines, FillDirection::Vertical);
        tree.set_direction(flow, FillDirection::Vertical);
        tree.set_spacing(flow, v2(5.0, 5.0));
        tree.set_auto_size_axes(info, Axes::BOTH);
        tree.set_anchor(info, Anchor::CENTRE);
        tree.set_origin(info, Anchor::TOP_CENTRE);
        tree.set_y(info, VERTICAL_MARGIN);

        // breakArrows
        let arrows = break_arrows(tree, fade);
        fill_parent(tree, fade);
        fill_parent(tree, root);

        // BreakTracker.Breaks: the breaks that have an effect, shortened by the fade
        let periods = setup.breaks.iter().filter(|b| b.1 - b.0 >= 650.0).map(|b| (b.0, b.1 - BREAK_FADE_DURATION)).collect::<Vec<_>>();
        let mut periods = periods;
        periods.sort_by(|a, b| a.0.total_cmp(&b.0));
        BreakOverlay {
            root,
            fade,
            adjustment_box,
            remaining_box,
            counter,
            counter_text,
            info,
            accuracy_text,
            grade_text,
            arrows,
            tracker: PeriodTracker { periods, nearest_index: 0 },
            current: None,
            count_run: None,
            count: 0.0,
            mods: setup.mods.clone(),
            last_accuracy: None,
            last_rank: None,
            now: 0.0,
            elapsed: 0.0,
        }
    }

    /// `BreakTracker.Update` and the bindings of `BreakOverlay` (before `Tree::update`): the current period, its display transforms, the
    /// counter and the info lines.
    pub fn pre_update(&mut self, tree: &mut Tree, now: f64, elapsed: f64, accuracy: f64, misses: u32) {
        self.now = now;
        self.elapsed = elapsed;
        // BreakTracker.updateBreakTime
        let found = self.tracker.is_in_any(now);
        if found != self.current {
            self.current = found;
            if let Some(b) = found {
                self.update_display(tree, b);
            }
        }
        // Counter.Count (a transform run from the period's start) and `RemainingTimeCounter.OnCountChanged`
        let count = match self.count_run {
            Some((start, total)) if now >= start => {
                let current = now - start;
                if current == 0.0 {
                    total
                } else {
                    total + (current / total).min(1.0) * (0.0 - total)
                }
            }
            _ => 0.0,
        };
        if count != self.count {
            self.count = count;
            tree.set_text_fmt(self.counter_text, format_args!("{}", (count / 1000.0).ceil() as i64));
        }
        // `info.AccuracyDisplay.Current.BindTo(scoreProcessor.Accuracy)`, `GradeDisplay.Current` to `Rank`
        if self.last_accuracy != Some(accuracy) {
            self.last_accuracy = Some(accuracy);
            tree.set_text_fmt(self.accuracy_text, format_args!("{}", Accuracy(accuracy)));
        }
        let rank = rank_from_score(accuracy, misses, &self.mods);
        if self.last_rank != Some(rank) {
            self.last_rank = Some(rank);
            tree.set_text(self.grade_text, rank.description());
        }
    }

    /// After `Tree::update`: `BreakOverlay.Update` and the `ParallaxContainer`s' `Update` (which run while the display is present).
    pub fn post_update(&mut self, tree: &mut Tree, cursor: Vec2) {
        // lazer: BreakOverlay.Update
        let target = match self.current {
            None => 0.0,
            // remainingTimeForCurrentPeriod: `(float)Math.Max(0, (End - Time.Current - BREAK_FADE_DURATION) / Duration)`
            Some((start, end)) => f64::from(((end - self.now - BREAK_FADE_DURATION) / (end - start)).max(0.0) as f32),
        };
        let w = f64::from(tree.node(self.remaining_box).size.x);
        tree.set_width(self.remaining_box, damp_continuously(w, target, 40.0, self.elapsed.abs()) as f32);
        let dw = tree.draw_size(self.remaining_box).x;
        tree.set_height(self.remaining_box, dw.min(8.0));

        if tree.node(self.fade).is_present() {
            for p in &self.arrows.parallax {
                parallax_update(tree, p, cursor, self.elapsed);
            }
        }
    }

    // lazer: BreakOverlay.updateDisplay
    fn update_display(&mut self, tree: &mut Tree, b: (f64, f64)) {
        let duration = b.1 - b.0;
        let seq = tree.begin_absolute_sequence(self.root, b.0, true);
        tree.apply_op(self.fade, Op::FadeIn { duration: BREAK_FADE_DURATION, easing: Easing::None });
        self.arrows.show(tree, BREAK_FADE_DURATION);

        let s = tree.apply_op(self.adjustment_box, Op::ResizeWidthTo { width: REMAINING_TIME_CONTAINER_MAX_SIZE, duration: BREAK_FADE_DURATION, easing: Easing::OutQuint });
        let s = tree.seq_delay(s, duration);
        tree.seq_append_op(s, Op::ResizeWidthTo { width: 0.0, duration: 0.0, easing: Easing::None });

        // remainingTimeCounter.CountTo(b.Duration + BREAK_FADE_DURATION).CountTo(0, b.Duration + BREAK_FADE_DURATION)
        self.count_run = Some((b.0, duration + BREAK_FADE_DURATION));

        let s = tree.apply_op(self.counter, Op::MoveToX { x: -50.0, duration: 0.0, easing: Easing::None });
        tree.seq_append_op(s, Op::MoveToX { x: 0.0, duration: BREAK_FADE_DURATION, easing: Easing::OutQuint });
        let s = tree.apply_op(self.info, Op::MoveToX { x: 50.0, duration: 0.0, easing: Easing::None });
        tree.seq_append_op(s, Op::MoveToX { x: 0.0, duration: BREAK_FADE_DURATION, easing: Easing::OutQuint });

        tree.begin_delayed_sequence(self.root, duration, true);
        tree.apply_op(self.fade, Op::FadeOut { duration: BREAK_FADE_DURATION, easing: Easing::None });
        self.arrows.hide(tree, BREAK_FADE_DURATION);
        tree.end_delayed_sequence(self.root, duration, true);
        tree.end_absolute_sequence(seq);
    }
}

/// One `BreakInfoLine` (name and value texts) in `parent`: the line and its value text.
fn break_info_line(tree: &mut Tree, parent: NodeId, type_name: &'static str, name: &str) -> (NodeId, NodeId) {
    let line = composite(tree, parent, type_name);
    let name_text = osu_text(tree, line, name, torus(17.0, FontWeight::Regular));
    tree.set_anchor(name_text, Anchor::CENTRE);
    tree.set_origin(name_text, Anchor::CENTRE_RIGHT);
    tree.set_margin(name_text, MarginPadding { right: 2.0, ..MarginPadding::ZERO });
    tree.set_colour(name_text, col(hex("ffcc22")));
    let value_text = osu_text(tree, line, "-", torus(17.0, FontWeight::Bold));
    tree.set_anchor(value_text, Anchor::CENTRE);
    tree.set_origin(value_text, Anchor::CENTRE_LEFT);
    tree.set_margin(value_text, MarginPadding { left: 2.0, ..MarginPadding::ZERO });
    tree.set_colour(value_text, col(hex("ffdd55")));
    tree.set_auto_size_axes(line, Axes::Y);
    (line, value_text)
}

impl BreakArrows {
    // lazer: BreakArrows.Show
    fn show(&self, tree: &mut Tree, duration: f64) {
        let mv = |tree: &mut Tree, n: NodeId, x: f32| {
            tree.apply_op(n, Op::MoveToX { x, duration, easing: Easing::OutQuint });
        };
        mv(tree, self.left_glow, -GLOW_ICON_FINAL_OFFSET);
        mv(tree, self.right_glow, GLOW_ICON_FINAL_OFFSET);
        mv(tree, self.left_blurred, -BLURRED_ICON_FINAL_OFFSET);
        mv(tree, self.right_blurred, BLURRED_ICON_FINAL_OFFSET);
    }

    // lazer: BreakArrows.Hide
    fn hide(&self, tree: &mut Tree, duration: f64) {
        let mv = |tree: &mut Tree, n: NodeId, x: f32| {
            tree.apply_op(n, Op::MoveToX { x, duration, easing: Easing::OutQuint });
        };
        mv(tree, self.left_glow, -GLOW_ICON_OFFSCREEN_OFFSET);
        mv(tree, self.right_glow, GLOW_ICON_OFFSCREEN_OFFSET);
        mv(tree, self.left_blurred, -BLURRED_ICON_OFFSCREEN_OFFSET);
        mv(tree, self.right_blurred, BLURRED_ICON_OFFSCREEN_OFFSET);
    }
}

/// `new ParallaxContainer { ParallaxAmount = amount }`: the container with its `content` (children go there).
fn parallax(tree: &mut Tree, parent: NodeId, amount: f32) -> Parallax {
    let root = composite(tree, parent, "ParallaxContainer");
    let content = composite(tree, root, "Container");
    tree.set_anchor(content, Anchor::CENTRE);
    tree.set_origin(content, Anchor::CENTRE);
    fill_parent(tree, content);
    fill_parent(tree, root);
    Parallax { root, content, amount }
}

/// `GlowIcon` / `BlurredIcon`: a `GlowingDrawable` (a buffered container) around a chevron `SpriteIcon`.
#[allow(clippy::too_many_arguments)]
fn glow_icon(tree: &mut Tree, parent: NodeId, type_name: &'static str, anchor_right: bool, x: f32, size: f32, sigma: f32, alpha: f32) -> NodeId {
    let n = composite(tree, parent, type_name);
    // lazer: BreakArrows: the left icons are `ChevronRight`, the right ones `ChevronLeft`
    let icon = sprite_icon(tree, n, size, if anchor_right { Icon::ChevronRight } else { Icon::ChevronLeft });
    tree.set_anchor(icon, Anchor::CENTRE);
    tree.set_origin(icon, Anchor::CENTRE);
    // lazer: GlowingDrawable (cachedFrameBuffer, DrawOriginal, GlowColour = EffectColour with the background the same colour at alpha 0), GlowIcon.load
    // (GlowColour = OsuColour.BlueLighter), BlurredIcon (EffectBlending Additive, DrawOriginal false)
    let glow = hex("ddffff");
    let blurred = type_name == "BlurredIcon";
    tree.set_buffered(
        n,
        Some(Buffered {
            blur_sigma: v2(sigma, sigma),
            glow: true,
            cached: true,
            draw_original: !blurred,
            effect_colour: ColourInfo::from_color4(glow),
            effect_blending: if blurred { BlendingParameters::ADDITIVE } else { BlendingParameters::INHERIT },
            background_colour: Color4::new(glow.r, glow.g, glow.b, 0.0),
            ..Default::default()
        }),
    );
    tree.set_auto_size_axes(n, Axes::BOTH);
    tree.set_relative_position_axes(n, Axes::X);
    tree.set_anchor(n, Anchor::CENTRE);
    tree.set_origin(n, if anchor_right { Anchor::CENTRE_RIGHT } else { Anchor::CENTRE_LEFT });
    tree.set_x(n, x);
    tree.set_alpha(n, alpha);
    n
}

// lazer: BreakArrows.BreakArrows
fn break_arrows(tree: &mut Tree, parent: NodeId) -> BreakArrows {
    let root = composite(tree, parent, "BreakArrows");
    let glow = parallax(tree, root, -0.01);
    let left_glow = glow_icon(tree, glow.content, "GlowIcon", true, -GLOW_ICON_OFFSCREEN_OFFSET, GLOW_ICON_SIZE, GLOW_ICON_BLUR_SIGMA, 1.0);
    let right_glow = glow_icon(tree, glow.content, "GlowIcon", false, GLOW_ICON_OFFSCREEN_OFFSET, GLOW_ICON_SIZE, GLOW_ICON_BLUR_SIGMA, 1.0);
    let blurred = parallax(tree, root, -0.02);
    let left_blurred = glow_icon(tree, blurred.content, "BlurredIcon", true, -BLURRED_ICON_OFFSCREEN_OFFSET, BLURRED_ICON_SIZE, BLURRED_ICON_BLUR_SIGMA, 0.7);
    let right_blurred = glow_icon(tree, blurred.content, "BlurredIcon", false, BLURRED_ICON_OFFSCREEN_OFFSET, BLURRED_ICON_SIZE, BLURRED_ICON_BLUR_SIGMA, 0.7);
    fill_parent(tree, root);
    tree.set_anchor(root, Anchor::CENTRE);
    tree.set_origin(root, Anchor::CENTRE);
    BreakArrows { parallax: [glow, blurred], left_glow, right_glow, left_blurred, right_blurred }
}

/// `Vector2 ValueAt(double time, Vector2 val1, Vector2 val2, double startTime, double endTime, Easing)` of the framework's `Interpolation`.
// lazer: osu-framework Interpolation.GenericInterpolation.ValueAt(Vector2)
fn value_at_v2(time: f64, val1: Vec2, val2: Vec2, start: f64, end: f64, easing: Easing) -> Vec2 {
    let current = (time - start) as f32;
    let duration = (end - start) as f32;
    if duration == 0.0 || current == 0.0 {
        return val1;
    }
    let t = easing.apply(f64::from(current / duration)) as f32;
    v2(val1.x + t * (val2.x - val1.x), val1.y + t * (val2.y - val1.y))
}

/// `Precision.AlmostEquals(Vector2, Vector2)` (`FLOAT_EPSILON` 1e-3)
fn almost_equals(a: Vec2, b: Vec2) -> bool {
    (a.x - b.x).abs() <= 1e-3 && (a.y - b.y).abs() <= 1e-3
}

// lazer: ParallaxContainer.Update (`OsuSetting.MenuParallaxScale` at its default of 1)
fn parallax_update(tree: &mut Tree, p: &Parallax, cursor: Vec2, elapsed_frame_time: f64) {
    let amount = p.amount;
    let content_pos = tree.node(p.content).position;
    let content_scale = tree.node(p.content).scale;
    if amount == 0.0 && content_pos == Vec2::ZERO && content_scale == Vec2::ONE {
        return;
    }
    let scale = v2(1.0 + amount.abs(), 1.0 + amount.abs());
    let draw_size = tree.draw_size(p.root);
    let size_div2 = v2(draw_size.x / 2.0, draw_size.y / 2.0);
    let local = tree.to_local_space(p.root, cursor);
    let relative = v2(local.x - size_div2.x, local.y - size_div2.y);
    const BASE_FACTOR: f64 = 0.999;
    let damp = |v: f32| -> f32 {
        let sign = if v > 0.0 {
            1.0
        } else if v < 0.0 {
            -1.0
        } else {
            0.0
        };
        // Interpolation.Damp(0, 1, base, |v|) = Lerp(0, 1, 1 - Math.Pow(base, |v|))
        (sign * (0.0 + (1.0 - 0.0) * (1.0 - BASE_FACTOR.powf(f64::from(v.abs()))))) as f32
    };
    let rel = v2(damp(relative.x), damp(relative.y));
    let offset = v2(rel.x * size_div2.x * amount, rel.y * size_div2.y * amount);
    let elapsed = elapsed_frame_time.clamp(0.0, 100.0);
    let pos = if almost_equals(content_pos, offset) { offset } else { value_at_v2(elapsed, content_pos, offset, 0.0, 100.0, Easing::OutQuint) };
    let sc = if almost_equals(content_scale, scale) { scale } else { value_at_v2(elapsed, content_scale, scale, 0.0, 1000.0, Easing::OutQuint) };
    tree.set_position(p.content, pos);
    tree.set_scale(p.content, sc);
}
