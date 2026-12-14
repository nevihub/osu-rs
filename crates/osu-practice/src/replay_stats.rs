//! The pure practice choices over a replay's [`ReplayAnalysis`]: mistake seeks, "practice
//! this", and the hit-error readout line. The holder that owns the analysis on its thread and
//! paints the readout is the app's (`osu_app::replay_stats`); everything here is plain
//! functions over the analysis.

use crate::replay_analysis::{EventKind, HitErrorStats, ReplayAnalysis};

/// How far before a mistake the seek lands, so the approach is seen.
pub const SEEK_LEAD_MS: f64 = 1000.0;

/// Whether `kind` is a mistake the seek keys stop at without Shift.
pub fn is_mistake(kind: EventKind) -> bool {
    matches!(kind, EventKind::Miss | EventKind::SliderBreak)
}

/// The map time the next/previous-mistake key seeks to: 1000 ms before the next (strictly
/// after `t`) or previous (strictly before `t`) mistake, including Meh and Ok when
/// `include_small` (Shift held), never below `earliest` (the caller passes the play's
/// lead-in, the bound the practice seek already uses). `None` at the last/first mistake.
pub fn mistake_seek_target(a: &ReplayAnalysis, t: f64, forward: bool, include_small: bool, earliest: f64) -> Option<f64> {
    const MISTAKES: [EventKind; 2] = [EventKind::Miss, EventKind::SliderBreak];
    const ALL: [EventKind; 4] = [EventKind::Miss, EventKind::SliderBreak, EventKind::Meh, EventKind::Ok];
    let kinds: &[EventKind] = if include_small { &ALL } else { &MISTAKES };
    let event = if forward { a.next_event_after(t, kinds) } else { a.prev_event_before(t, kinds) }?;
    Some((event.time - SEEK_LEAD_MS).max(earliest))
}

/// The practice section of the mistake nearest `t`: the last mistake at or before `t`, else
/// the next one after it. `None` when the play has no mistake.
pub fn practice_section_for(a: &ReplayAnalysis, t: f64) -> Option<(f64, f64)> {
    let event = a.events().iter().rev().find(|e| e.time <= t && is_mistake(e.kind)).or_else(|| a.events().iter().find(|e| e.time > t && is_mistake(e.kind)))?;
    Some(a.practice_section(event.time))
}

/// The readout line: global UR and mean over every hit up to now, and the UR of the last
/// second. A missing number (no hit yet, or no hit inside the last second) is a dash.
pub fn readout_text(global: &HitErrorStats, local: &HitErrorStats) -> String {
    let ur = |s: &HitErrorStats| s.unstable_rate.map_or_else(|| "-".to_string(), |u| format!("{u:.1}"));
    let mean = global.mean_ms.map_or_else(|| "-".to_string(), |m| format!("{m:+.1} ms"));
    format!("UR {} (last 1 s {}) · mean {mean}", ur(global), ur(local))
}
