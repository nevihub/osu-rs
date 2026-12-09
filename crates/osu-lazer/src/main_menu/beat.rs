//! `BeatSyncedContainer`: the beat detection every beat-synced drawable shares, and the `IBeatSyncProvider` it reads.
//!
//! lazer: osu.Game/Graphics/Containers/BeatSyncedContainer.cs BeatSyncedContainer.Update
//! lazer: osu.Game/Beatmaps/IBeatSyncProvider.cs (the clock, control points and amplitudes of the menu music)
//! lazer: osu.Game/Beatmaps/ControlPoints/TimingControlPoint.cs TimingControlPoint.DEFAULT, EffectControlPoint.DEFAULT
//!
//! The app feeds a [`BeatSource`] each frame from the menu music (its clock, its control points, its output levels); the screens run
//! one [`BeatSynced`] per beat-synced drawable (the logo, the side flashes, every button) and act on the [`NewBeat`] it returns.

/// `TimingControlPoint` (the fields the menu reads). `id` stands for object identity (`ReferenceEquals(TimingPoint, lastTimingPoint)`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TimingPoint {
    pub id: u32,
    pub time: f64,
    pub beat_length: f64,
    /// `TimeSignature.Numerator`
    pub numerator: i32,
    pub omit_first_bar_line: bool,
}

impl TimingPoint {
    /// `TimingControlPoint.DEFAULT`: 1000 ms beats (60 BPM), 4/4, from time 0.
    pub const DEFAULT: TimingPoint = TimingPoint { id: 0, time: 0.0, beat_length: 1000.0, numerator: 4, omit_first_bar_line: false };
}

/// `EffectControlPoint` (the fields the menu reads).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct EffectPoint {
    pub time: f64,
    pub kiai: bool,
}

impl EffectPoint {
    /// `EffectControlPoint.DEFAULT` (`Time` is the `ControlPoint` default 0; PROVEN by `sound-probe`)
    pub const DEFAULT: EffectPoint = EffectPoint { time: 0.0, kiai: false };
}

/// `ChannelAmplitudes` (the maximum and the two channels' peak).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Amplitudes {
    pub maximum: f32,
    pub left: f32,
    pub right: f32,
}

/// What `IBeatSyncProvider` gives a beat-synced drawable in one frame.
#[derive(Clone, Debug)]
pub struct BeatSource {
    /// `Clock.IsRunning`: the music plays. Otherwise drawables beat at the default timing off their own clock.
    pub clock_running: bool,
    /// `Clock.CurrentTime` (ms) and `Clock.Rate`
    pub clock_time: f64,
    pub clock_rate: f64,
    /// `ControlPoints.TimingPointAt`: sorted by time; `None` is a source without control points (the dummy beatmap).
    pub timing_points: Option<Vec<TimingPoint>>,
    pub effect_points: Option<Vec<EffectPoint>>,
    /// `CurrentAmplitudes`
    pub amplitudes: Amplitudes,
    /// `FrequencyAmplitudes` (256 values), what `LogoVisualisation` reads.
    pub frequency_amplitudes: Vec<f32>,
}

impl Default for BeatSource {
    /// No music: a stopped clock.
    fn default() -> BeatSource {
        BeatSource { clock_running: false, clock_time: 0.0, clock_rate: 1.0, timing_points: None, effect_points: None, amplitudes: Amplitudes::default(), frequency_amplitudes: Vec::new() }
    }
}

impl BeatSource {
    /// `ControlPointInfo.TimingPointAt`: the last point at or before `time`, else the first.
    pub fn timing_point_at(&self, time: f64) -> Option<TimingPoint> {
        let pts = self.timing_points.as_ref()?;
        let first = *pts.first()?;
        Some(pts.iter().rev().find(|p| p.time <= time).copied().unwrap_or(first))
    }

    /// `ControlPointInfo.EffectPointAt`: the last point at or before `time`, else the default.
    pub fn effect_point_at(&self, time: f64) -> Option<EffectPoint> {
        let pts = self.effect_points.as_ref()?;
        Some(pts.iter().rev().find(|p| p.time <= time).copied().unwrap_or(EffectPoint::DEFAULT))
    }

    /// `CheckIsKiaiTime`: the effect point at the clock's time is kiai (the clock must run).
    pub fn is_kiai_time(&self) -> bool {
        self.clock_running && self.effect_point_at(self.clock_time).map(|e| e.kiai).unwrap_or(false)
    }
}

/// A beat the container fires.
#[derive(Clone, Copy, Debug)]
pub struct NewBeat {
    pub beat_index: i32,
    pub timing: TimingPoint,
    pub effect: EffectPoint,
    pub amplitudes: Amplitudes,
    /// `BeginDelayedSequence(-TimeSinceLastBeat)`: the offset the `OnNewBeat` animations start at, relative to now (<= 0).
    pub sequence_delay: f64,
}

/// The state of one `BeatSyncedContainer`.
#[derive(Clone, Debug)]
pub struct BeatSynced {
    last_beat: i32,
    last_timing_id: Option<u32>,
    /// `EarlyActivationMilliseconds`
    pub early_activation: f64,
    /// `Divisor`
    pub divisor: i32,
    /// `MinimumBeatLength`
    pub minimum_beat_length: f64,
    /// `AllowMistimedEventFiring`
    pub allow_mistimed_event_firing: bool,
    pub time_until_next_beat: f64,
    pub time_since_last_beat: f64,
    pub timing: TimingPoint,
    pub effect: EffectPoint,
    pub is_beat_synced_with_track: bool,
    pub is_kiai_time: bool,
}

/// `BeatSyncedContainer.MISTIMED_ALLOWANCE`
pub const MISTIMED_ALLOWANCE: f64 = 16.0;

impl BeatSynced {
    pub fn new(early_activation: f64) -> BeatSynced {
        BeatSynced {
            last_beat: 0,
            last_timing_id: None,
            early_activation,
            divisor: 1,
            minimum_beat_length: 50.0,
            allow_mistimed_event_firing: true,
            time_until_next_beat: 0.0,
            time_since_last_beat: 0.0,
            timing: TimingPoint::DEFAULT,
            effect: EffectPoint::DEFAULT,
            is_beat_synced_with_track: false,
            is_kiai_time: false,
        }
    }

    /// `BeatSyncedContainer.Update`. `own_time` and `own_rate` are the drawable's `Clock.CurrentTime` and `Clock.Rate`.
    pub fn update(&mut self, src: &BeatSource, own_time: f64, own_rate: f64) -> Option<NewBeat> {
        self.is_beat_synced_with_track = src.clock_running;
        let current_track_time;
        if self.is_beat_synced_with_track {
            let mut early = self.early_activation;
            // the early adjustment follows the track's rate when this drawable's own clock has none
            if own_rate > 0.0 {
                early *= src.clock_rate / own_rate;
            }
            current_track_time = src.clock_time + early;
            self.timing = src.timing_point_at(current_track_time).unwrap_or(TimingPoint::DEFAULT);
            self.effect = src.effect_point_at(current_track_time).unwrap_or(EffectPoint::DEFAULT);
        } else {
            // the beat syncing clock is paused: an idle animation off this drawable's own time
            current_track_time = own_time + self.early_activation;
            self.timing = TimingPoint::DEFAULT;
            self.effect = EffectPoint::DEFAULT;
        }
        let mut beat_length = self.timing.beat_length / self.divisor as f64;
        while beat_length < self.minimum_beat_length {
            beat_length *= 2.0;
        }
        let mut beat_index = ((current_track_time - self.timing.time) / beat_length) as i32 - i32::from(self.timing.omit_first_bar_line);
        // the beats before the start of the first control point are off by 1
        if current_track_time < self.timing.time {
            beat_index -= 1;
        }
        // C# `%` on doubles keeps the dividend's sign
        self.time_until_next_beat = (self.timing.time - current_track_time) % beat_length;
        if self.time_until_next_beat <= 0.0 {
            self.time_until_next_beat += beat_length;
        }
        self.time_since_last_beat = beat_length - self.time_until_next_beat;
        if Some(self.timing.id) == self.last_timing_id && beat_index == self.last_beat {
            return None;
        }
        let fired = if self.allow_mistimed_event_firing || self.time_since_last_beat.abs() < MISTIMED_ALLOWANCE {
            Some(NewBeat { beat_index, timing: self.timing, effect: self.effect, amplitudes: src.amplitudes, sequence_delay: -self.time_since_last_beat })
        } else {
            None
        };
        self.last_beat = beat_index;
        self.last_timing_id = Some(self.timing.id);
        self.is_kiai_time = self.effect.kiai;
        fired
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Without music a drawable beats every second off its own clock, the first beat at the first update.
    #[test]
    fn idle_beats_follow_the_own_clock() {
        let src = BeatSource::default();
        let mut b = BeatSynced::new(60.0);
        let first = b.update(&src, 0.0, 1.0).expect("the first update fires beat 0");
        assert_eq!(first.beat_index, 0);
        assert!(b.update(&src, 100.0, 1.0).is_none());
        // 940 ms + 60 ms early = 1000: beat 1, `time_since_last_beat` 0
        let n = b.update(&src, 940.0, 1.0).expect("beat 1");
        assert_eq!(n.beat_index, 1);
        assert_eq!(n.sequence_delay, 0.0);
    }

    #[test]
    fn music_beats_use_the_control_points() {
        let tp = TimingPoint { id: 1, time: 500.0, beat_length: 400.0, numerator: 3, omit_first_bar_line: false };
        let src = BeatSource { clock_running: true, clock_time: 1000.0, clock_rate: 1.0, timing_points: Some(vec![tp]), effect_points: Some(vec![]), ..Default::default() };
        let mut b = BeatSynced::new(0.0);
        let n = b.update(&src, 0.0, 1.0).expect("a beat");
        assert_eq!(n.beat_index, 1);
        assert_eq!(n.timing.numerator, 3);
        // 1000 - 500 = 500 = 1.25 beats: 100 ms since the last beat
        assert!((n.sequence_delay + 100.0).abs() < 1e-9);
    }
}
