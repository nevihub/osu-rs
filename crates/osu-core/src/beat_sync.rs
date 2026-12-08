//! The beats lazer's `BeatSyncedContainer` fires, as a list of times, for the two mods that play a sound on the beat: Nightcore's
//! drum pattern and Target Practice's metronome.
//!
//! lazer: osu.Game/Graphics/Containers/BeatSyncedContainer.cs (`Update`), osu.Game/Rulesets/Mods/ModNightcore.cs
//! (`NightcoreBeatContainer`), MetronomeBeat.cs.
//!
//! lazer fires a beat in the first frame after its time, so a beat is a point in track time here and the game plays it when the
//! clock passes it: the result does not depend on the frame rate. STRONG (read from the source; no oracle output, the sounds are
//! frame events).

use crate::timing::{ControlPoints, TimingPoint};

/// Which sound a beat plays.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum BeatSample {
    /// `Gameplay/nightcore-hat`
    NightcoreHat,
    /// `Gameplay/nightcore-clap`
    NightcoreClap,
    /// `Gameplay/nightcore-kick`
    NightcoreKick,
    /// `Gameplay/nightcore-finish`
    NightcoreFinish,
    /// `Gameplay/catch-banana`, at frequency 1 on the first beat of a bar and 0.5 on the others.
    Metronome { accent: bool },
}

/// One beat: when the sound starts.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct BeatEvent {
    pub time: f64,
    pub sample: BeatSample,
}

struct Beat {
    time: f64,
    index: i64,
    timing: TimingPoint,
}

/// lazer: BeatSyncedContainer.Update's beat index, as the beats between `from` and `until` (track ms). `divisor` is the container's
/// `Divisor`, 50 ms its `MinimumBeatLength`.
fn beats(cp: &ControlPoints, divisor: i32, from: f64, until: f64) -> Vec<Beat> {
    let mut points: Vec<TimingPoint> = cp.timing_points().to_vec();
    if points.is_empty() {
        points.push(TimingPoint::DEFAULT);
    }
    let mut out = Vec::new();
    for (i, tp) in points.iter().enumerate() {
        // the first point also rules the time before it
        let start = if i == 0 { f64::NEG_INFINITY } else { tp.time };
        let end = points.get(i + 1).map_or(f64::INFINITY, |n| n.time);
        let mut beat_length = tp.beat_length / divisor as f64;
        while beat_length < 50.0 {
            beat_length *= 2.0;
        }
        let lo = start.max(from);
        let hi = end.min(until);
        if lo >= hi {
            continue;
        }
        let omit = i64::from(tp.omit_first_bar_line);
        let mut k = ((lo - tp.time) / beat_length).ceil() as i64;
        loop {
            let time = tp.time + k as f64 * beat_length;
            if time >= hi {
                break;
            }
            if time >= lo {
                out.push(Beat { time, index: k - omit, timing: *tp });
            }
            k += 1;
        }
    }
    out
}

/// lazer: NightcoreBeatContainer.OnNewBeat / playBeatFor for every beat from `from` to `until` (the hats only when `playHats`:
/// the map's slider tick rate is a multiple of 2).
pub fn nightcore_events(cp: &ControlPoints, slider_tick_rate: f64, from: f64, until: f64) -> Vec<BeatEvent> {
    let mut out = Vec::new();
    // lazer: NightcoreBeatContainer.lastBeat (starts at -1)
    let mut last_beat = -1i64;
    for b in beats(cp, 2, from, until) {
        // lazer plays from the first beat of the segment the play began in; beats with a negative index never play
        if b.index < 0 {
            continue;
        }
        // lazer: playBeatFor `if (lastBeat == beatIndex) return;`: the first beat of a new timing point has index 0 again, so it is silent
        // when the beat before it (of the old point) had index 0 too (proven on multi_bpm.osu at 8285 ms)
        if b.index == last_beat {
            continue;
        }
        last_beat = b.index;
        out.extend(nightcore_beat_samples(b.index, b.timing, slider_tick_rate).map(|sample| BeatEvent { time: b.time, sample }));
    }
    out
}

/// lazer: osu.Game/Rulesets/Mods/ModNightcore.cs NightcoreBeatContainer.playBeatFor
pub fn nightcore_beat_samples(beat_index: i64, timing: TimingPoint, slider_tick_rate: f64) -> impl Iterator<Item = BeatSample> {
    let beats_per_bar = i64::from(timing.time_signature);
    let segment_length = beats_per_bar * 2 * 4;
    let beat_in_segment = beat_index % segment_length;
    let finish = (beat_in_segment == 0 && (beat_index > 0 || !timing.omit_first_bar_line)).then_some(BeatSample::NightcoreFinish);
    let hat = ((slider_tick_rate % 2.0).abs() <= 1e-3).then_some(BeatSample::NightcoreHat);
    let drum = match beats_per_bar {
        3 => match beat_in_segment % 6 {
            0 => Some(BeatSample::NightcoreKick),
            3 => Some(BeatSample::NightcoreClap),
            _ => hat,
        },
        4 => match beat_in_segment % 4 {
            0 => Some(BeatSample::NightcoreKick),
            2 => Some(BeatSample::NightcoreClap),
            _ => hat,
        },
        _ => None,
    };
    [finish, drum].into_iter().flatten()
}

/// lazer: MetronomeBeat.OnNewBeat: a tick on every beat from one measure before the first object.
pub fn metronome_events(cp: &ControlPoints, first_hit_time: f64, until: f64) -> Vec<BeatEvent> {
    let mut out = Vec::new();
    for b in beats(cp, 1, first_hit_time - 600_000.0, until) {
        let time_signature = i64::from(b.timing.time_signature);
        // play metronome from one measure before the first object
        if b.time < first_hit_time - b.timing.beat_length * time_signature as f64 {
            continue;
        }
        out.push(BeatEvent { time: b.time, sample: BeatSample::Metronome { accent: b.index % time_signature == 0 } });
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cp(beat_length: f64) -> ControlPoints {
        let mut c = ControlPoints::default();
        c.add_timing(TimingPoint { time: 1000.0, beat_length, time_signature: 4, omit_first_bar_line: false });
        c
    }

    #[test]
    fn nightcore_plays_a_bar_of_kick_hat_clap_hat_at_two_beats_per_beat() {
        let ev = nightcore_events(&cp(500.0), 2.0, 1000.0, 2000.0);
        // beats every 250 ms from 1000: finish + kick, hat, clap, hat
        let kinds: Vec<_> = ev.iter().map(|e| (e.time, e.sample)).collect();
        assert_eq!(kinds[0], (1000.0, BeatSample::NightcoreFinish));
        assert_eq!(kinds[1], (1000.0, BeatSample::NightcoreKick));
        assert_eq!(kinds[2], (1250.0, BeatSample::NightcoreHat));
        assert_eq!(kinds[3], (1500.0, BeatSample::NightcoreClap));
        // an odd tick rate plays no hats
        assert!(nightcore_events(&cp(500.0), 1.0, 1000.0, 2000.0).iter().all(|e| e.sample != BeatSample::NightcoreHat));
    }

    #[test]
    fn the_metronome_starts_a_measure_before_the_first_object() {
        let ev = metronome_events(&cp(500.0), 5000.0, 6000.0);
        assert_eq!(ev[0].time, 3000.0);
        assert_eq!(ev[0].sample, BeatSample::Metronome { accent: true });
        assert_eq!(ev[1].sample, BeatSample::Metronome { accent: false });
    }
}
