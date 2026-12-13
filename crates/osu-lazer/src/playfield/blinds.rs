//! The Blinds mod: two panels close in from the sides of the playfield as the health rises, open in breaks and open with the first
//! seconds of the map. Headless: the state and the geometry in window pixels; the host draws the black boxes and the panel pictures.
//!
//! lazer: osu.Game.Rulesets.Osu/Mods/OsuModBlinds.cs OsuModBlinds.DrawableOsuBlinds (`Update`, `LoadComplete`, `enterBreak`, `leaveBreak`,
//! `AnimateClosedness`, `applyAdjustmentCurve`).

use osu_ui::Easing;

/// lazer: DrawableOsuBlinds.leniency
const LENIENCY: f32 = 0.1;
/// lazer: DrawableOsuBlinds.target_clamp
const TARGET_CLAMP: f32 = 1.0;
/// lazer: `BreakPeriod.MIN_BREAK_DURATION`
const MIN_BREAK_DURATION: f64 = 650.0;

/// One `TransformTo` of the closedness multiplier.
#[derive(Clone, Copy, Debug)]
struct Step {
    start: f64,
    to: f32,
    duration: f64,
    easing: Easing,
}

fn value_at(from: f32, step: &Step, t: f64) -> f32 {
    let progress = if step.duration <= 0.0 { 1.0 } else { ((t - step.start) / step.duration).clamp(0.0, 1.0) };
    // lazer: Interpolation.cs Interpolation.ValueAt(float) promotes the endpoints to double.
    (f64::from(from) + step.easing.apply(progress) * (f64::from(step.to) - f64::from(from))) as f32
}

/// The state of the blinds of one play.
pub struct Blinds {
    /// `targetBreakMultiplier`'s transforms (absolute times), in the order they were added
    steps: Vec<Step>,
    /// `easing` (the health the panels follow): the last `AnimateClosedness` and the value it started from
    easing: Option<(Step, f32)>,
    last_health: f64,
}

impl Blinds {
    pub fn for_map(map: &osu_core::PlayableBeatmap) -> Option<Self> {
        map.mods.blinds.then(|| {
            let first = map.objects.first().map(|o| (o.start_time, o.time_preempt));
            Self::new(first, map.breaks.iter().map(|b| (b.start_time, b.end_time)))
        })
    }

    /// A new attempt has full health. Its absolute break schedule stays the same.
    pub fn reset(&mut self) {
        self.easing = None;
        self.last_health = 1.0;
    }

    /// lazer: `LoadComplete`. `first` is the first object's `(StartTime, TimePreempt)`, `breaks` are `(start, end)` of the map's breaks.
    pub fn new(first: Option<(f64, f64)>, breaks: impl IntoIterator<Item = (f64, f64)>) -> Blinds {
        const BREAK_OPEN_EARLY: f64 = 500.0;
        const BREAK_CLOSE_LATE: f64 = 250.0;
        let leave = |start: f64| Step { start, to: 1.0, duration: 2500.0, easing: Easing::OutBounce };
        let enter = |start: f64| Step { start, to: 0.0, duration: 1000.0, easing: Easing::OutSine };
        let mut steps = Vec::new();
        if let Some((start_time, preempt)) = first {
            steps.push(leave(start_time - preempt + BREAK_CLOSE_LATE));
        }
        for (start, end) in breaks {
            let duration = end - start;
            if duration >= MIN_BREAK_DURATION {
                steps.push(enter(start - BREAK_OPEN_EARLY));
                steps.push(leave(start - BREAK_OPEN_EARLY + duration + BREAK_OPEN_EARLY + BREAK_CLOSE_LATE));
            }
        }
        // transforms of one member start in the order of their start times (a stable sort keeps the order of equal ones)
        steps.sort_by(|a, b| a.start.total_cmp(&b.start));
        Blinds { steps, easing: None, last_health: 1.0 }
    }

    /// `targetBreakMultiplier` at `t`: 0 until the first transform starts, each transform starting from what the one before reached.
    pub fn break_multiplier(&self, t: f64) -> f32 {
        let mut value = 0.0f32;
        let mut active: Option<(f32, Step)> = None;
        for s in &self.steps {
            if s.start > t {
                break;
            }
            if let Some((from, prev)) = active {
                value = value_at(from, &prev, s.start);
            }
            active = Some((value, *s));
        }
        match active {
            Some((from, s)) => value_at(from, &s, t),
            None => value,
        }
    }

    /// lazer: OsuModBlinds.cs OsuModBlinds.ApplyToHealthProcessor, DrawableOsuBlinds.AnimateClosedness.
    /// Run on every health update, even if several passes occur before the next draw.
    pub fn observe_health(&mut self, t: f64, health: f64) {
        if health != self.last_health {
            self.last_health = health;
            let from = self.closedness(t);
            self.easing = Some((Step { start: t, to: health as f32, duration: 200.0, easing: Easing::OutQuint }, from));
        }
    }

    fn closedness(&self, t: f64) -> f32 {
        self.easing.map_or(1.0, |(step, from)| value_at(from, &step, t))
    }

    /// The geometry at `t`, in window pixels. `playfield` is the `(left, right)` x of the playfield's quad, `width` the window width.
    ///
    /// lazer: `DrawableOsuBlinds.Update` (the playfield is not rotated here, the `Precision.AlmostEquals(restrictTo.Rotation, 0)` branch).
    pub fn layout(&self, t: f64, playfield: (f32, f32), width: f32) -> BlindsLayout {
        let easing = self.closedness(t);
        let gap = easing.clamp(0.0, TARGET_CLAMP) * self.break_multiplier(t);
        // lagrange polinominal for (0,0) (0.6,0.4) (1,1) should make a good curve
        let curve = 0.6 * gap * gap + 0.4 * gap;
        let (mut start, mut end) = playfield;
        let raw = end - start;
        start -= raw * LENIENCY * 0.5;
        end += raw * LENIENCY * 0.5;
        let half = (end - start) * 0.5 * curve;
        BlindsLayout { black_left_width: start + half, black_right_width: width - end + half, panel_left_x: start + half, panel_right_x: end - half, bg_left_x: start, bg_right_x: end }
    }
}

/// Where the parts of the blinds are (window pixels along x).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BlindsLayout {
    /// the black box from the left edge, and the one from the right edge
    pub black_left_width: f32,
    pub black_right_width: f32,
    /// the moving panels: the left one ends (its right edge) at `panel_left_x`, the right one starts at `panel_right_x`
    pub panel_left_x: f32,
    pub panel_right_x: f32,
    /// the grey panels behind them, fixed at the playfield's edges (plus the leniency)
    pub bg_left_x: f32,
    pub bg_right_x: f32,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn closes_after_the_first_object_appears_and_opens_in_a_break() {
        let b = Blinds::new(Some((5000.0, 1200.0)), [(20_000.0, 30_000.0)]);
        // open until 250 ms after the first object appears (3800 ms)
        assert_eq!(b.break_multiplier(4000.0), 0.0);
        // OutBounce reaches 1 at the end of its 2500 ms
        assert!((b.break_multiplier(4050.0 + 2500.0) - 1.0).abs() < 1e-6);
        assert!((b.break_multiplier(19_000.0) - 1.0).abs() < 1e-6);
        // the break opens the blinds from 500 ms before it (1000 ms, OutSine), and they stay open until its end plus 250 ms
        assert!(b.break_multiplier(19_500.0 + 1000.0).abs() < 1e-6);
        assert!(b.break_multiplier(29_000.0).abs() < 1e-6);
        assert!((b.break_multiplier(30_750.0 + 2500.0) - 1.0).abs() < 1e-6);
    }

    /// The oracle's `ui-tree player --map linear.osu --mods BL` (golden `reference/golden/ui/mods-bl/linear.json`, 1920x1080, playfield
    /// 384..1536 px): at gameplay time 2744 the blinds are open (black boxes 326.4 px), and at 6244 ms the left box is 643.5 px wide,
    /// which is a gap of 0.6395: the `OutBounce` of 728 ms into the 2500 ms that start 250 ms after the first object appears (0.6413)
    /// times a health of about 0.997 (inferred, the dump has no health: the tolerance is that guess).
    #[test]
    fn matches_the_oracle_geometry() {
        let mut b = Blinds::new(Some((6016.0, 750.0)), []);
        let l = b.layout(2744.0, (384.0, 1536.0), 1920.0);
        assert!((l.black_left_width - 326.4).abs() < 0.05 && (l.panel_right_x - 1593.6).abs() < 0.05 && (l.black_right_width - 326.4).abs() < 0.05, "{l:?}");
        assert!((b.break_multiplier(6244.0) - 0.6413).abs() < 0.001);
        b.observe_health(6000.0, 0.997);
        let l = b.layout(6244.0, (384.0, 1536.0), 1920.0);
        assert!((l.black_left_width - 643.5).abs() < 0.5, "{l:?}");
    }

    #[test]
    fn short_breaks_have_no_effect() {
        let b = Blinds::new(None, [(1000.0, 1600.0)]);
        assert_eq!(b.break_multiplier(1200.0), 0.0);
    }

    #[test]
    fn the_panels_meet_at_the_centre_at_full_health_and_closed() {
        let mut b = Blinds::new(Some((0.0, 0.0)), []);
        let l = b.layout(10_000.0, (400.0, 1200.0), 1920.0);
        // `gap` 1: curve 1, the panels cover half the (widened) playfield each
        assert!((l.panel_left_x - 800.0).abs() < 1e-3 && (l.panel_right_x - 800.0).abs() < 1e-3, "{l:?}");
        assert!(l.bg_left_x < 400.0 && l.bg_right_x > 1200.0);
        // health 0: open
        b.observe_health(10_600.0, 0.0);
        let l = b.layout(10_900.0, (400.0, 1200.0), 1920.0);
        assert!((l.panel_left_x - l.bg_left_x).abs() < 1e-3, "{l:?}");
    }
}
