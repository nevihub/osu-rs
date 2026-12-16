//! What lazer does to the music track around the screens: `MusicController.Duck` (a low-pass and a volume duck, used by the dialog
//! overlay and by song select), the player loader's filters and volume fade, and the hold-to-retry fade.
//!
//! lazer: osu.Game/Overlays/MusicController.cs `Duck`, `DuckMomentarily`, `DuckParameters`; osu.Game/Audio/Effects/AudioFilter.cs,
//! ITransformableFilter.cs `CutoffTo`; osu.Game/Screens/Play/PlayerLoader.cs (`lowPassFilter`, `highPassFilter`, `volumeAdjustment`);
//! osu.Game/Overlays/HoldToConfirmOverlay.cs (`audioVolume`).
//!
//! This module is headless and knows no sound device. lazer's filters and volume adjustments are bindables moved by transforms on the
//! update thread; here they are [`Channel`]s moved by the host's clock (`update(now)`), and the host reads [`TrackFx`] each frame and
//! gives it to the mixer. A transform of a channel starts from the value the channel has when the transform starts, replaces the
//! transforms still pending on it, and (for the integer cutoff) rounds like `Interpolation.ValueAt(int)`: `(int)Math.Round(double)`.
//!
//! Slots (lazer has one `AudioFilter` per user, all on the track mixer): low-pass 0 is `MusicController`'s duck, low-pass 1 the player
//! loader's; high-pass 0 is the player loader's. The fail animation's filters are part of osu-audio's `start_fail_effect`.
//!
//! shortcut: `MusicController.Duck` is skipped while the samples volume is 0 (`sampleVolume.Value == 0`); the host sets that with
//! [`TrackAudio::set_sample_volume`] from the effects volume. Upgrade: nothing, it is lazer's own rule.

use osu_ui::Easing;
use std::collections::VecDeque;

/// lazer: `AudioFilter.MAX_LOWPASS_CUTOFF`
pub const MAX_LOWPASS_CUTOFF: i32 = 22049;
/// lazer: `AudioFilter.getInitialCutoff(HighPass)`
pub const MIN_HIGHPASS_CUTOFF: i32 = 1;

/// A value moved by transforms: lazer's `TransformTo` on one property, with `Then()` sequences.
#[derive(Clone, Debug)]
pub struct Channel {
    value: f64,
    /// A queue: finished transforms leave from the front (`update` runs several frames a second).
    segs: VecDeque<Seg>,
    /// the value is an `int` (`Interpolation.ValueAt(int)` rounds, the start is the rounded current value)
    integer: bool,
}

#[derive(Clone, Copy, Debug)]
struct Seg {
    start: f64,
    end: f64,
    from: Option<f64>,
    to: f64,
    easing: Easing,
}

impl Channel {
    pub fn new(value: f64, integer: bool) -> Channel {
        Channel { value, segs: VecDeque::new(), integer }
    }

    pub fn value(&self) -> f64 {
        self.value
    }

    /// Sets the value at once and drops every transform (a bindable's `Value =`).
    pub fn set(&mut self, value: f64) {
        self.value = value;
        self.segs.clear();
    }

    /// `TransformTo(property, to, duration, easing)` starting at `now`: the pending transforms of the property are replaced.
    pub fn go(&mut self, now: f64, to: f64, duration: f64, easing: Easing) {
        self.segs.clear();
        self.segs.push_back(Seg { start: now, end: now + duration, from: None, to, easing });
    }

    /// `.Then().TransformTo(...)`: starts when the last transform of the property ends.
    pub fn then(&mut self, now: f64, to: f64, duration: f64, easing: Easing) {
        let start = self.segs.back().map_or(now, |s| s.end);
        self.segs.push_back(Seg { start, end: start + duration, from: None, to, easing });
    }

    pub fn is_idle(&self) -> bool {
        self.segs.is_empty()
    }

    /// `Transform.Apply` of every transform that has started, in start order.
    pub fn update(&mut self, now: f64) {
        while let Some(&seg) = self.segs.front() {
            if now < seg.start {
                break;
            }
            let from = seg.from.unwrap_or(self.value);
            if now >= seg.end {
                self.value = seg.to;
                self.segs.pop_front();
                continue;
            }
            self.segs[0].from = Some(from);
            self.value = self.interpolate(now, from, seg);
            break;
        }
    }

    /// lazer: Interpolation `GenericInterpolation.ValueAt(double)` (and `(int)Math.Round` for an `int` property)
    fn interpolate(&self, now: f64, from: f64, seg: Seg) -> f64 {
        let v = if from == seg.to {
            from
        } else {
            let current = now - seg.start;
            let duration = seg.end - seg.start;
            if current == 0.0 {
                from
            } else if duration == 0.0 {
                seg.to
            } else {
                from + seg.easing.apply(current / duration) * (seg.to - from)
            }
        };
        if self.integer { v.round_ties_even() } else { v }
    }
}

/// lazer: `AudioFilter` as the host sees it: an integer cutoff moved by `CutoffTo`.
#[derive(Clone, Debug)]
pub struct FilterCutoff {
    ch: Channel,
    high: bool,
}

impl FilterCutoff {
    pub fn low_pass() -> FilterCutoff {
        FilterCutoff { ch: Channel::new(f64::from(MAX_LOWPASS_CUTOFF), true), high: false }
    }

    pub fn high_pass() -> FilterCutoff {
        FilterCutoff { ch: Channel::new(f64::from(MIN_HIGHPASS_CUTOFF), true), high: true }
    }

    pub fn cutoff(&self) -> i32 {
        self.ch.value() as i32
    }

    /// lazer: `AudioFilter.Cutoff` is `1` / `22049` again once the filter is removed and made anew.
    pub fn reset(&mut self) {
        self.ch = Channel::new(f64::from(if self.high { MIN_HIGHPASS_CUTOFF } else { MAX_LOWPASS_CUTOFF }), true);
    }

    /// lazer: `CutoffTo(cutoff, duration, easing)`
    pub fn cutoff_to(&mut self, now: f64, cutoff: i32, duration: f64, easing: Easing) {
        self.ch.go(now, f64::from(cutoff), duration, easing);
        if duration == 0.0 {
            // a zero-length transform is applied by the update that follows; the host calls `update` at once
            self.ch.update(now);
        }
    }

    /// lazer: `.Then().CutoffTo(...)`
    pub fn then_cutoff_to(&mut self, now: f64, cutoff: i32, duration: f64, easing: Easing) {
        self.ch.then(now, f64::from(cutoff), duration, easing);
        self.ch.update(now);
    }

    pub fn update(&mut self, now: f64) {
        self.ch.update(now);
    }
}

/// lazer: `DuckParameters`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct DuckParameters {
    /// the duration of the ducking transition in milliseconds
    pub duck_duration: f64,
    /// the volume to reach (`0` silent, `1` the original volume)
    pub duck_volume_to: f64,
    /// the low-pass cutoff to reach; `MAX_LOWPASS_CUTOFF` for none
    pub duck_cutoff_to: i32,
    pub duck_easing: Easing,
    pub restore_duration: f64,
    pub restore_easing: Easing,
}

impl Default for DuckParameters {
    fn default() -> DuckParameters {
        DuckParameters { duck_duration: 100.0, duck_volume_to: 0.25, duck_cutoff_to: 300, duck_easing: Easing::Out, restore_duration: 500.0, restore_easing: Easing::In }
    }
}

/// What `DialogOverlay.PopIn`, `ManageCollectionsDialog.PopIn` and the settings of lazer's other dialogs ask for.
// lazer: osu.Game/Overlays/DialogOverlay.cs PopIn
pub fn dialog_duck() -> DuckParameters {
    DuckParameters { duck_volume_to: 1.0, duck_duration: 100.0, restore_duration: 100.0, ..DuckParameters::default() }
}

/// What song select asks for when it is entered while no music plays: silence at once, restored over 800 ms.
// lazer: osu.Game/Screens/Select/SongSelect.cs OnEntering `music.DuckMomentarily(0, ...)`
pub fn song_select_enter_duck() -> DuckParameters {
    DuckParameters { duck_duration: 0.0, duck_volume_to: 0.0, restore_duration: 800.0, restore_easing: Easing::OutQuint, ..DuckParameters::default() }
}

/// What song select asks for while the no-results placeholder appears (held for 400 ms).
// lazer: osu.Game/Screens/Select/SongSelect.cs updateNoResultsPlaceholder `music.DuckMomentarily(400, ...)`
pub fn no_results_duck() -> DuckParameters {
    DuckParameters { duck_volume_to: 1.0, duck_cutoff_to: 500, duck_duration: 250.0, restore_duration: 2000.0, ..DuckParameters::default() }
}

/// The delay of the no-results duck before it restores.
pub const NO_RESULTS_DUCK_HOLD_MS: f64 = 400.0;

/// Identifies one running duck, what `Duck` returns as `IDisposable`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DuckId(u32);

/// lazer: `MusicController`'s duck state (`duckOperations`, `audioDuckFilter`, `audioDuckVolume`).
#[derive(Clone, Debug)]
pub struct MusicDuck {
    ops: Vec<(DuckId, DuckParameters)>,
    next_id: u32,
    filter: FilterCutoff,
    volume: Channel,
    sample_volume: f64,
    /// `Schedule(...)`: runs on the next `update`
    scheduled: Vec<DuckId>,
    /// `Scheduler.AddDelayed(duckOperation.Dispose, delay)`
    delayed: Vec<(f64, DuckId)>,
    /// Scratch for the delayed ducks that came due in an `update`, kept between calls so `update`
    /// allocates nothing (it runs every frame).
    due: Vec<DuckId>,
    /// a duck that was refused (`sampleVolume == 0`) hands out ids that do nothing
    refused: Vec<DuckId>,
}

impl Default for MusicDuck {
    fn default() -> MusicDuck {
        MusicDuck {
            ops: Vec::new(),
            next_id: 0,
            filter: FilterCutoff::low_pass(),
            volume: Channel::new(1.0, false),
            sample_volume: 1.0,
            scheduled: Vec::new(),
            delayed: Vec::new(),
            due: Vec::new(),
            refused: Vec::new(),
        }
    }
}

impl MusicDuck {
    /// The samples volume (`audio.VolumeSample`): a duck is not applied while it is 0.
    pub fn set_sample_volume(&mut self, v: f64) {
        self.sample_volume = v;
    }

    pub fn cutoff(&self) -> i32 {
        self.filter.cutoff()
    }

    /// The `audioDuckVolume` adjustment.
    pub fn volume(&self) -> f64 {
        self.volume.value()
    }

    pub fn is_ducking(&self) -> bool {
        !self.ops.is_empty()
    }

    /// lazer: `MusicController.Duck`.
    pub fn duck(&mut self, now: f64, parameters: DuckParameters) -> DuckId {
        let id = DuckId(self.next_id);
        self.next_id += 1;
        // Don't duck if samples have no volume, it sounds weird.
        if self.sample_volume == 0.0 {
            self.refused.push(id);
            return id;
        }
        self.ops.push((id, parameters));
        let volume_op = min_by(&self.ops, |p| p.duck_volume_to);
        let low_pass_op = min_by(&self.ops, |p| f64::from(p.duck_cutoff_to));
        self.filter.cutoff_to(now, low_pass_op.duck_cutoff_to, low_pass_op.duck_duration, low_pass_op.duck_easing);
        self.volume.go(now, volume_op.duck_volume_to, volume_op.duck_duration, volume_op.duck_easing);
        if volume_op.duck_duration == 0.0 {
            self.volume.update(now);
        }
        id
    }

    /// Disposing the `IDisposable` of `Duck`: the restore runs on the next update (`Schedule`).
    pub fn release(&mut self, id: DuckId) {
        self.scheduled.push(id);
    }

    /// lazer: `MusicController.DuckMomentarily`.
    pub fn duck_momentarily(&mut self, now: f64, delay_until_restore: f64, parameters: DuckParameters) {
        // Don't duck if samples have no volume, it sounds weird.
        if self.sample_volume == 0.0 {
            return;
        }
        let id = self.duck(now, parameters);
        self.delayed.push((now + delay_until_restore, id));
    }

    pub fn update(&mut self, now: f64) {
        // The scheduler runs what was queued before this update, then what is due. The taken lists go
        // back afterwards (drained), so their capacity is reused instead of freed and reallocated;
        // `restore` queues nothing on either list.
        let mut scheduled = std::mem::take(&mut self.scheduled);
        for id in scheduled.drain(..) {
            self.restore(now, id);
        }
        self.scheduled = scheduled;
        let mut delayed = std::mem::take(&mut self.delayed);
        delayed.retain(|&(at, id)| {
            if at <= now {
                self.due.push(id);
                false
            } else {
                true
            }
        });
        self.delayed = delayed;
        self.scheduled.append(&mut self.due);
        self.filter.update(now);
        self.volume.update(now);
    }

    fn restore(&mut self, now: f64, id: DuckId) {
        let Some(i) = self.ops.iter().position(|(d, _)| *d == id) else {
            return;
        };
        let (_, parameters) = self.ops.remove(i);
        let restore_volume = (!self.ops.is_empty()).then(|| min_by(&self.ops, |p| p.duck_volume_to).duck_volume_to);
        let restore_cutoff = (!self.ops.is_empty()).then(|| min_by(&self.ops, |p| f64::from(p.duck_cutoff_to)).duck_cutoff_to);
        // If another duck operation is in the list, restore ducking to its level, else reset back to defaults.
        self.filter.cutoff_to(now, restore_cutoff.unwrap_or(MAX_LOWPASS_CUTOFF), parameters.restore_duration, parameters.restore_easing);
        self.volume.go(now, restore_volume.unwrap_or(1.0), parameters.restore_duration, parameters.restore_easing);
        if parameters.restore_duration == 0.0 {
            self.volume.update(now);
        }
    }
}

/// `duckOperations.MinBy(key)`: the first of the smallest.
fn min_by(ops: &[(DuckId, DuckParameters)], key: impl Fn(&DuckParameters) -> f64) -> DuckParameters {
    let mut best = &ops[0].1;
    for (_, p) in &ops[1..] {
        if key(p) < key(best) {
            best = p;
        }
    }
    *best
}

/// What the host gives the mixer: the cutoffs of the track mixer's filters and the product of the track's volume adjustments.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TrackFx {
    /// low-pass filters: `[MusicController's duck, PlayerLoader's]`
    pub low_pass: [i32; 2],
    /// high-pass filters: `[PlayerLoader's, unused]`
    pub high_pass: [i32; 2],
    pub volume: f32,
}

impl Default for TrackFx {
    fn default() -> TrackFx {
        TrackFx { low_pass: [MAX_LOWPASS_CUTOFF; 2], high_pass: [MIN_HIGHPASS_CUTOFF; 2], volume: 1.0 }
    }
}

/// One request for the player loader's filters (`lowPassFilter` / `highPassFilter`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum LoaderFilter {
    /// `lowPassFilter.CutoffTo(cutoff, duration, easing)`
    LowPass { cutoff: i32, duration: f64, easing: Easing },
    /// `highPassFilter.CutoffTo(cutoff, duration, easing)`
    HighPass { cutoff: i32, duration: f64, easing: Easing },
    /// `.Then().CutoffTo(...)` on the high-pass filter
    ThenHighPass { cutoff: i32, duration: f64, easing: Easing },
    /// `RemoveAndDisposeImmediately()` of both filters
    Remove,
}

/// Everything that changes the track: the duck, the player loader's filters and volume, the hold-to-retry fade.
#[derive(Clone, Debug)]
pub struct TrackAudio {
    pub duck: MusicDuck,
    loader_low: FilterCutoff,
    loader_high: FilterCutoff,
    loader_volume: Channel,
    inactive_fade: Option<Channel>,
    /// `HoldToConfirmOverlay.audioVolume` (`1 - progress`)
    hold_volume: f64,
}

impl Default for TrackAudio {
    fn default() -> TrackAudio {
        TrackAudio {
            duck: MusicDuck::default(),
            loader_low: FilterCutoff::low_pass(),
            loader_high: FilterCutoff::high_pass(),
            loader_volume: Channel::new(1.0, false),
            inactive_fade: None,
            hold_volume: 1.0,
        }
    }
}

impl TrackAudio {
    /// lazer: osu.Game/OsuGame.cs OsuGame.updateActiveState. The initial binding starts at zero.
    /// A focus change during a fade takes over at the current gain.
    pub fn active_changed(&mut self, now: f64, active: bool, inactive_volume: f64) {
        let fade = self.inactive_fade.get_or_insert_with(|| Channel::new(0.0, false));
        fade.update(now);
        let (target, duration) = if active { (1.0, 400.0) } else { (inactive_volume, 4000.0) };
        fade.go(now, target, duration, Easing::OutQuint);
    }

    /// lazer: OsuGame.Audio.AddAdjustment(AdjustableProperty.Volume, inactiveVolumeFade).
    /// This scales all buses. A headless run has no window binding.
    pub fn master_factor(&mut self, now: f64) -> f64 {
        let Some(fade) = &mut self.inactive_fade else { return 1.0 };
        fade.update(now);
        fade.value()
    }

    /// `volumeAdjustment` of the player loader: `TransformBindableTo(volumeAdjustment, value, duration, easing)` (a zero duration is the
    /// adjustment being added at `1` or removed).
    pub fn loader_volume(&mut self, now: f64, value: f64, duration: f64, easing: Easing) {
        self.loader_volume.go(now, value, duration, easing);
        if duration == 0.0 {
            self.loader_volume.update(now);
        }
    }

    /// The player loader's filter requests.
    pub fn loader_filter(&mut self, now: f64, request: LoaderFilter) {
        match request {
            LoaderFilter::LowPass { cutoff, duration, easing } => self.loader_low.cutoff_to(now, cutoff, duration, easing),
            LoaderFilter::HighPass { cutoff, duration, easing } => self.loader_high.cutoff_to(now, cutoff, duration, easing),
            LoaderFilter::ThenHighPass { cutoff, duration, easing } => self.loader_high.then_cutoff_to(now, cutoff, duration, easing),
            LoaderFilter::Remove => {
                self.loader_low.reset();
                self.loader_high.reset();
            }
        }
    }

    /// `HoldToConfirmOverlay`: `audioVolume.Value = 1 - progress * finalFillAlpha`; `None` removes the adjustment.
    pub fn set_hold_progress(&mut self, progress: Option<f64>) {
        self.hold_volume = progress.map_or(1.0, |p| 1.0 - p);
    }

    pub fn update(&mut self, now: f64) {
        self.duck.update(now);
        self.loader_low.update(now);
        self.loader_high.update(now);
        self.loader_volume.update(now);
    }

    /// The track's state now.
    pub fn fx(&self) -> TrackFx {
        TrackFx {
            low_pass: [self.duck.cutoff(), self.loader_low.cutoff()],
            high_pass: [self.loader_high.cutoff(), MIN_HIGHPASS_CUTOFF],
            volume: (self.duck.volume() * self.loader_volume.value() * self.hold_volume) as f32,
        }
    }

    /// The hold-to-retry volume, which lazer applies to the samples as well as the track.
    pub fn hold_volume(&self) -> f64 {
        self.hold_volume
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_default_duck_follows_out_easing_to_300_hz_and_a_quarter_volume() {
        let mut d = MusicDuck::default();
        d.update(0.0);
        let id = d.duck(0.0, DuckParameters::default());
        // Out: t * (2 - t) at 50 / 100 = 0.75; 22049 + (300 - 22049) * 0.75 = 5737.25
        d.update(50.0);
        assert_eq!(d.cutoff(), 5737);
        assert!((d.volume() - (1.0 + (0.25 - 1.0) * 0.75)).abs() < 1e-12);
        d.update(100.0);
        assert_eq!(d.cutoff(), 300);
        assert_eq!(d.volume(), 0.25);
        d.release(id);
        // the restore is scheduled: it starts in the next update, which is at 150
        d.update(150.0);
        assert_eq!(d.cutoff(), 300);
        // In: t * t at 250 / 500 = 0.25; 300 + 21749 * 0.25 = 5737.25
        d.update(400.0);
        assert_eq!(d.cutoff(), 5737);
        assert!((d.volume() - (0.25 + 0.75 * 0.25)).abs() < 1e-12);
        d.update(650.0);
        assert_eq!(d.cutoff(), MAX_LOWPASS_CUTOFF);
        assert_eq!(d.volume(), 1.0);
        assert!(!d.is_ducking());
    }

    #[test]
    fn the_dialog_duck_keeps_the_volume_and_closes_the_low_pass_in_100_ms() {
        let mut d = MusicDuck::default();
        let id = d.duck(10.0, dialog_duck());
        d.update(10.0);
        d.update(60.0);
        assert_eq!(d.volume(), 1.0);
        assert_eq!(d.cutoff(), 5737);
        d.update(110.0);
        assert_eq!(d.cutoff(), 300);
        d.release(id);
        d.update(200.0);
        // In over 100 ms: t = 0.5 -> 0.25 at 250
        d.update(250.0);
        assert_eq!(d.cutoff(), 5737);
        d.update(300.0);
        assert_eq!(d.cutoff(), MAX_LOWPASS_CUTOFF);
    }

    #[test]
    fn two_ducks_use_the_lowest_level_of_each_and_restore_to_the_other() {
        let mut d = MusicDuck::default();
        let a = d.duck(0.0, DuckParameters { duck_volume_to: 0.5, duck_cutoff_to: 1000, ..DuckParameters::default() });
        let b = d.duck(0.0, DuckParameters { duck_volume_to: 0.1, duck_cutoff_to: 2000, duck_duration: 0.0, ..DuckParameters::default() });
        d.update(1000.0);
        // volume: the second (0.1); cutoff: the first (1000) with its own duration and easing
        assert_eq!(d.volume(), 0.1);
        assert_eq!(d.cutoff(), 1000);
        d.release(b);
        d.update(1001.0);
        d.update(2000.0);
        // restores to the first duck's level, with the second's restore duration
        assert_eq!(d.volume(), 0.5);
        assert_eq!(d.cutoff(), 1000);
        d.release(a);
        d.update(2001.0);
        d.update(3000.0);
        assert_eq!(d.volume(), 1.0);
        assert_eq!(d.cutoff(), MAX_LOWPASS_CUTOFF);
    }

    #[test]
    fn a_release_of_an_unknown_or_released_duck_does_nothing() {
        let mut d = MusicDuck::default();
        let id = d.duck(0.0, DuckParameters::default());
        d.release(id);
        d.release(id);
        d.update(10.0);
        d.update(20.0);
        d.update(1000.0);
        assert_eq!(d.cutoff(), MAX_LOWPASS_CUTOFF);
    }

    #[test]
    fn no_duck_while_the_samples_are_silent() {
        let mut d = MusicDuck::default();
        d.set_sample_volume(0.0);
        let id = d.duck(0.0, DuckParameters::default());
        d.duck_momentarily(0.0, 100.0, DuckParameters::default());
        d.update(50.0);
        assert!(!d.is_ducking());
        assert_eq!(d.cutoff(), MAX_LOWPASS_CUTOFF);
        assert_eq!(d.volume(), 1.0);
        d.release(id);
        d.update(60.0);
        assert_eq!(d.volume(), 1.0);
    }

    #[test]
    fn song_select_enter_is_silent_at_once_and_comes_back_over_800_ms_out_quint() {
        let mut d = MusicDuck::default();
        d.duck_momentarily(0.0, 0.0, song_select_enter_duck());
        assert_eq!(d.volume(), 0.0);
        // the delayed dispose fires in the first update, its restore starts in the next
        d.update(16.0);
        assert_eq!(d.volume(), 0.0);
        d.update(32.0);
        // restore starts at 32: OutQuint at 400 / 800 = 1 - (0.5)^5 = 0.96875, at 432
        d.update(432.0);
        assert!((d.volume() - 0.96875).abs() < 1e-12, "{}", d.volume());
        d.update(832.0);
        assert_eq!(d.volume(), 1.0);
    }

    #[test]
    fn the_no_results_duck_lowers_the_cutoff_to_500_and_holds_it_400_ms() {
        let mut d = MusicDuck::default();
        d.duck_momentarily(0.0, NO_RESULTS_DUCK_HOLD_MS, no_results_duck());
        d.update(250.0);
        assert_eq!(d.cutoff(), 500);
        assert_eq!(d.volume(), 1.0);
        d.update(399.0);
        assert_eq!(d.cutoff(), 500);
        d.update(400.0);
        // restore starts in the next update (410): In over 2000 ms
        d.update(410.0);
        d.update(1410.0);
        // t = 0.5 -> 0.25: 500 + 21549 * 0.25 = 5887.25
        assert_eq!(d.cutoff(), 5887);
        d.update(2410.0);
        assert_eq!(d.cutoff(), MAX_LOWPASS_CUTOFF);
    }

    #[test]
    fn a_cutoff_transform_starts_from_the_rounded_current_value() {
        let mut f = FilterCutoff::low_pass();
        f.cutoff_to(0.0, 1000, 650.0, Easing::OutQuint);
        f.update(0.0);
        // OutQuint at 0.5: 0.96875; 22049 + (1000 - 22049) * 0.96875 = 1,... = 22049 - 20380.1... (the value is rounded to an int)
        f.update(325.0);
        let expected = (22049.0f64 + (1000.0 - 22049.0) * 0.96875).round_ties_even() as i32;
        assert_eq!(f.cutoff(), expected);
        f.update(650.0);
        assert_eq!(f.cutoff(), 1000);
    }

    #[test]
    fn the_loader_high_pass_goes_to_300_at_once_then_to_0_in_1250_ms() {
        let mut t = TrackAudio::default();
        t.loader_filter(0.0, LoaderFilter::HighPass { cutoff: 300, duration: 0.0, easing: Easing::None });
        t.loader_filter(0.0, LoaderFilter::ThenHighPass { cutoff: 0, duration: 1250.0, easing: Easing::None });
        t.update(0.0);
        assert_eq!(t.fx().high_pass[0], 300);
        t.update(625.0);
        assert_eq!(t.fx().high_pass[0], 150);
        t.update(1250.0);
        assert_eq!(t.fx().high_pass[0], 0);
    }

    #[test]
    fn the_loader_fade_and_the_hold_fade_multiply_the_duck() {
        let mut t = TrackAudio::default();
        t.loader_volume(0.0, 0.0, 300.0, Easing::OutCubic);
        t.update(0.0);
        t.update(150.0);
        // OutCubic at 0.5: 0.875 -> 1 - 0.875
        assert!((f64::from(t.fx().volume) - 0.125).abs() < 1e-6);
        t.set_hold_progress(Some(0.5));
        assert!((f64::from(t.fx().volume) - 0.0625).abs() < 1e-6);
        t.set_hold_progress(None);
        t.loader_filter(150.0, LoaderFilter::Remove);
        assert_eq!(t.fx().low_pass, [MAX_LOWPASS_CUTOFF; 2]);
    }
}
