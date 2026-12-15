//! The practice tools that are not drawing: the section loop, the difficulty nudges and what they rebuild.
//!
//! Nothing here knows about the window; the app calls it and tests drive it with a headless `PlayMode`.

use crate::input::{Judging, SectionStats};
use crate::play::PlayMode;
use crate::sounds::SoundPlan;
use osu_core::{load_playable, HitObjectKind, Mods, PlayableBeatmap};
use std::sync::Arc;

/// How much map time before point A the loop starts again.
pub const LOOP_LEAD_IN_MS: f64 = 1500.0;

/// The practice section between point A and point B, and what the attempts at it came to.
#[derive(Clone, Debug, Default)]
pub struct SectionLoop {
    a: Option<f64>,
    b: Option<f64>,
    lead_in_ms: Option<f64>,
    /// Jumps back made since the section was set.
    pub attempts: u32,
    pub last: Option<SectionStats>,
    pub best: Option<SectionStats>,
}

impl SectionLoop {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn from_points(a: f64, b: f64) -> Self {
        Self { a: Some(a), b: Some(b), ..Self::default() }
    }

    pub fn from_args(args: &crate::args::Args) -> Self {
        let mut section = args.loop_points.map_or_else(Self::new, |(a, b)| Self::from_points(a, b));
        section.lead_in_ms = args.loop_lead_in;
        section
    }

    pub fn a(&self) -> Option<f64> {
        self.a
    }

    pub fn b(&self) -> Option<f64> {
        self.b
    }

    fn forget_attempts(&mut self) {
        self.attempts = 0;
        self.last = None;
        self.best = None;
    }

    /// Point A at `t`. A point B at or before it is dropped.
    pub fn set_a(&mut self, t: f64) {
        self.a = Some(t);
        if self.b.is_some_and(|b| b <= t) {
            self.b = None;
        }
        self.forget_attempts();
    }

    /// Point B at `t`; refused (false) when it would not be after point A.
    pub fn set_b(&mut self, t: f64) -> bool {
        if self.a.is_some_and(|a| t <= a) {
            return false;
        }
        self.b = Some(t);
        self.forget_attempts();
        true
    }

    pub fn clear(&mut self) {
        *self = Self { lead_in_ms: self.lead_in_ms, ..Self::default() };
    }

    /// `(a, b)` once both points are set.
    pub fn range(&self) -> Option<(f64, f64)> {
        Some((self.a?, self.b?))
    }

    /// Start each attempt the requested number of map milliseconds before A, clamped to the map start.
    pub fn target(&self, a: f64, earliest: f64) -> f64 {
        (a - self.lead_in_ms.unwrap_or(LOOP_LEAD_IN_MS)).max(earliest)
    }

    /// Called every frame with the map time. When the play has reached point B this ends the attempt (its numbers
    /// are taken from `judge`, the attempt counter goes up, the best attempt is kept) and returns the map time to
    /// jump back to. The caller does the jump: audio, judge, sounds, replay.
    ///
    /// This takes the attempt at once at point B. A play against the real judge uses [`SectionLoop::check_settled`],
    /// which first waits for the notes just before B to be judged.
    pub fn check(&mut self, t: f64, judge: &dyn Judging, earliest: f64) -> Option<f64> {
        let (a, b) = self.range()?;
        if t < b {
            return None;
        }
        Some(self.end_attempt(a, judge, earliest))
    }

    /// Like [`SectionLoop::check`], but the attempt ends only once every object that starts before point B has its
    /// result (a miss is raised only after the object's miss window, so a note just before B can still be pending
    /// when the clock passes B). A circle or slider head is settled by its own result, a spinner by its end.
    pub fn check_settled(&mut self, t: f64, judge: &dyn Judging, earliest: f64, map: &PlayableBeatmap) -> Option<f64> {
        let (a, b) = self.range()?;
        if t < b || !settled(map, judge, t, b) {
            return None;
        }
        Some(self.end_attempt(a, judge, earliest))
    }

    fn end_attempt(&mut self, a: f64, judge: &dyn Judging, earliest: f64) -> f64 {
        let stats = judge.section_stats();
        self.attempts += 1;
        if stats.judged > 0 {
            self.last = Some(stats);
            if self.best.as_ref().is_none_or(|best| stats.beats(best)) {
                self.best = Some(stats);
            }
        }
        self.target(a, earliest)
    }
}

/// True when every object that starts before `b` has its result at map time `t`, or can no longer get one that
/// matters: its miss window (a spinner: its end) has passed.
pub fn settled(map: &PlayableBeatmap, judge: &dyn Judging, t: f64, b: f64) -> bool {
    let objs = &map.objects;
    let hi = objs.partition_point(|o| o.start_time < b);
    // Newest first: a pending object is nearly always one of the last before B, so this stops early while it waits.
    objs[..hi].iter().enumerate().rev().all(|(i, o)| {
        if judge.result(i).is_some() {
            return true;
        }
        let until = match o.kind {
            HitObjectKind::Spinner(_) => o.end_time,
            _ => o.start_time + o.hit_windows.map_or(400.0, |w| w.miss),
        };
        t >= until
    })
}

/// Which difficulty value a key changes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Knob {
    Ar,
    Cs,
}

impl Knob {
    pub fn name(self) -> &'static str {
        match self {
            Knob::Ar => "AR",
            Knob::Cs => "CS",
        }
    }
}

/// The mods with `knob` moved by `delta` (to one decimal): an override of the value the map has now.
/// lazer: `OsuModDifficultyAdjust` (AR 0 to 11, CS 0 to 10). Fails for HR and EZ: `osu-core` does not combine them
/// with overrides (lazer lets Difficulty Adjust and HR coexist only as incompatible mods).
pub fn nudged(mods: &Mods, map: &PlayableBeatmap, knob: Knob, delta: f32) -> Result<Mods, String> {
    if mods.hard_rock || mods.easy {
        return Err("AR and CS keys do not work with HR or EZ".into());
    }
    let (now, max) = match knob {
        Knob::Ar => (map.difficulty.ar, 11.0f32),
        Knob::Cs => (map.difficulty.cs, 10.0f32),
    };
    let v = (((now + delta) * 10.0).round() / 10.0).clamp(0.0, max);
    let mut m = *mods;
    match knob {
        Knob::Ar => m.overrides.ar = Some(v),
        Knob::Cs => m.overrides.cs = Some(v),
    }
    m.check().map_err(|e| e.to_string())?;
    Ok(m)
}

/// Builds the map the way loading it with `mods` does.
pub fn build_map(osu_bytes: &[u8], mods: &Mods) -> Result<PlayableBeatmap, String> {
    load_playable(osu_bytes, mods).map_err(|e| format!("cannot load map: {e}"))
}

/// A fresh judge over `map` for a play that goes on at map time `at` (earlier objects are skipped, as after a seek),
/// with the sounds, rate and practice settings of the play it replaces. With `holding`, the given buttons were down
/// at the rebuild and stay held in the fresh judge (no press), as after a seek with keys held.
pub fn fresh_play(map: Arc<PlayableBeatmap>, plan: Option<Arc<SoundPlan>>, at: f64, rate: f64, failure: (bool, osu_judge::FailConditions), section: Option<(f64, f64)>, holding: Option<(bool, bool)>) -> PlayMode {
    let mut play = PlayMode::new(map);
    if let Some(p) = plan {
        play = play.with_sounds(p);
    }
    play.set_rate(rate);
    play.set_enforce_fail(failure.0);
    play.set_fail_conditions(failure.1);
    play.set_section(section);
    match holding {
        Some((left, right)) => play.seek_holding(at, left, right),
        None => play.seek(at),
    }
    play
}

/// The text of a notice after a difficulty change.
pub fn difficulty_text(map: &PlayableBeatmap) -> String {
    let d = &map.difficulty;
    format!("AR {:.1}   CS {:.1}   OD {:.1}   HP {:.1}", d.ar, d.cs, d.od, d.hp)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn points_keep_a_before_b() {
        let mut s = SectionLoop::new();
        s.set_a(10_000.0);
        assert!(!s.set_b(9000.0));
        assert!(s.set_b(20_000.0));
        assert_eq!(s.range(), Some((10_000.0, 20_000.0)));
        s.set_a(25_000.0);
        assert_eq!(s.range(), None);
        assert_eq!(s.target(10_000.0, 0.0), 8500.0);
        assert_eq!(s.target(1000.0, -500.0), -500.0);
    }
}
