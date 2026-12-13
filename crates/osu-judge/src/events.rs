//! lazer's `HitEvent`s of a play: one per judgement, with the offset, the gameplay rate, the cursor position of a click and
//! the positions of the object and of the one judged before it. The results screen's timing graph, unstable rate and
//! accuracy heatmap read them.
//!
//! lazer: osu.Game/Rulesets/Scoring/HitEvent.cs, ScoreProcessor.ApplyResult / CreateHitEvent (`lastHitObject` is the object of the
//! previous result), osu.Game.Rulesets.Osu/Scoring/OsuScoreProcessor.cs CreateHitEvent (`CursorPositionAtHit` becomes `Position`).

use crate::result::{HitResult, Judgement, NestedKind};
use osu_core::{HitObjectKind, NestedKind as CoreNested, PlayableBeatmap, Vec2};

/// lazer: HitEvent, with the objects reduced to what the osu! ruleset's statistics read from them.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct HitEvent {
    /// `HitEvent.TimeOffset`: positive is late.
    pub time_offset: f64,
    /// `HitEvent.GameplayRate`.
    pub gameplay_rate: f64,
    pub result: HitResult,
    /// `HitEvent.HitObject is HitCircle && !(HitObject is SliderTailCircle)`: a circle, a slider head or a slider repeat (`SliderRepeat` is a
    /// `SliderEndCircle`, a `HitCircle`). The osu! statistics keep these.
    pub timed: bool,
    /// `HitEvent.HitObject.HitWindows != HitWindows.Empty`: a circle or a slider head. A slider repeat has `HitWindows.Empty`
    /// (`SliderEndCircle`), so the timing graph, the average hit error and the unstable rate leave it out.
    pub windows: bool,
    /// `HitEvent.Position`: where the cursor was when the circle was clicked (see [`Judgement::position`]).
    pub position: Option<Vec2>,
    /// `((OsuHitObject)HitObject).StackedEndPosition`
    pub object_end: Vec2,
    /// `((OsuHitObject)LastHitObject).StackedEndPosition`; `None` for the first result of the play (`LastHitObject == null`).
    pub last_object_end: Option<Vec2>,
}

/// `StackedEndPosition` of what a judgement was raised for.
fn stacked_end(map: &PlayableBeatmap, j: &Judgement) -> Vec2 {
    let o = &map.objects[j.index];
    let off = o.stack_offset();
    match (&o.kind, j.nested) {
        (HitObjectKind::Slider(s), Some(NestedKind::Head | NestedKind::Tick | NestedKind::Repeat | NestedKind::Tail)) => {
            let k = j.nested_index.or_else(|| {
                // a judgement parsed from a golden file does not carry the index: find the nested object by kind and time
                let want = match j.nested {
                    Some(NestedKind::Head) => CoreNested::Head,
                    Some(NestedKind::Tick) => CoreNested::Tick,
                    Some(NestedKind::Repeat) => CoreNested::Repeat,
                    _ => CoreNested::Tail,
                };
                s.nested.iter().position(|n| n.kind == want)
            });
            k.map_or(o.position, |k| s.nested[k].position) + off
        }
        // the slider itself ends where it ends
        (HitObjectKind::Slider(s), None) => s.end_position + off,
        // lazer: a SpinnerTick / SpinnerBonusTick is created with no position, so its StackedEndPosition is (0, 0)
        (HitObjectKind::Spinner(_), Some(NestedKind::SpinnerTick)) => Vec2::ZERO,
        // a spinner sits at the centre and is not stacked
        _ => o.position + off,
    }
}

impl Judgement {
    /// lazer: HitEventExtensions.CalculateUnstableRate uses hit circles and slider heads with real hit windows.
    pub fn has_hit_windows(&self, map: &PlayableBeatmap) -> bool {
        matches!((&map.objects[self.index].kind, self.nested), (HitObjectKind::Circle, None) | (HitObjectKind::Slider(_), Some(NestedKind::Head)))
    }
}

/// The events of `judgements` (one play, in the order they were raised).
pub fn hit_events(map: &PlayableBeatmap, judgements: &[Judgement]) -> Vec<HitEvent> {
    let mut out = Vec::with_capacity(judgements.len());
    let mut last: Option<Vec2> = None;

    for j in judgements {
        let end = stacked_end(map, j);
        let windows = j.has_hit_windows(map);
        let timed = windows || j.nested == Some(NestedKind::Repeat);

        out.push(HitEvent { time_offset: j.time_offset, gameplay_rate: j.gameplay_rate, result: j.result, timed, windows, position: j.position, object_end: end, last_object_end: last });
        last = Some(end);
    }

    out
}
