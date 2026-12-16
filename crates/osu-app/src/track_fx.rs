//! The track mixer's filters and volume adjustments of lazer, driven by the window's clock and given to the sound engine every frame
//! (`osu_lazer::track_audio` holds the rules: the duck, the player loader's fade and filters, the hold-to-retry fade).
//!
//! The state is process-wide like lazer's `AudioManager.TrackMixer` (one per game): the main menu's dialog, the player loader and the play
//! all reach it, and the window's thread calls [`apply`] once a frame with the engine that plays the music.

use osu_audio::AudioEngine;
use osu_lazer::track_audio::{DuckId, DuckParameters, LoaderFilter, TrackAudio, TrackFx};
use osu_ui::Easing;
use std::cell::RefCell;
use std::sync::OnceLock;
use std::time::Instant;

#[derive(Default)]
struct State {
    audio: TrackAudio,
    dialog_duck: Option<DuckId>,
    /// `VolumeOverlay.IsMuted`
    muted: bool,
    muted_sent: Option<bool>,
    /// what was last given to the engine (nothing is sent while it stays the same)
    sent: Option<TrackFx>,
}

thread_local! {
    static STATE: RefCell<State> = RefCell::new(State::default());
}

/// Milliseconds on the clock the transforms run on.
pub fn now_ms() -> f64 {
    static START: OnceLock<Instant> = OnceLock::new();
    START.get_or_init(Instant::now).elapsed().as_secs_f64() * 1000.0
}

fn with<R>(f: impl FnOnce(&mut TrackAudio, f64) -> R) -> R {
    let now = now_ms();
    STATE.with(|s| f(&mut s.borrow_mut().audio, now))
}

/// `DialogOverlay.PopIn` (`true`: `musicController.Duck(...)`) and `PopOut` (`false`: the operation is disposed).
pub fn dialog_duck(on: bool) {
    let now = now_ms();
    STATE.with(|s| {
        let mut s = s.borrow_mut();
        if on {
            if s.dialog_duck.is_none() {
                let id = s.audio.duck.duck(now, osu_lazer::track_audio::dialog_duck());
                s.dialog_duck = Some(id);
            }
        } else if let Some(id) = s.dialog_duck.take() {
            s.audio.duck.release(id);
        }
    });
}

/// `MasterVolumeMeter.muteAdjustment`: a volume adjustment of 0 on the whole audio manager.
pub fn set_muted(muted: bool) {
    STATE.with(|s| s.borrow_mut().muted = muted);
}

/// lazer: OsuGame.cs OsuGame.updateActiveState, on the same clock as the other audio transforms.
pub fn active_changed(active: bool, inactive_volume: f64) {
    with(|a, now| a.active_changed(now, active, inactive_volume));
}

pub fn master_factor() -> f64 {
    with(|a, now| a.master_factor(now))
}

/// lazer: OsuGame.updateActiveState adjusts master. HoldToConfirmOverlay.load
/// adjusts Audio.Samples and Audio.Tracks, leaving the gameplay store alone.
/// One clock read and one state borrow for both factors (this runs every frame).
pub fn set_volumes(engine: &AudioEngine, s: &crate::sounds::AudioSettings) {
    let now = now_ms();
    let (master, hold) = STATE.with(|st| {
        let a = &mut st.borrow_mut().audio;
        (a.master_factor(now), a.hold_volume())
    });
    engine.set_mix_volumes(s.master * master as f32, s.music, s.effect * hold as f32, s.hitsound);
}

/// `music.DuckMomentarily(delay, parameters)`.
pub fn duck_momentarily(delay_ms: f64, parameters: DuckParameters) {
    with(|a, now| a.duck.duck_momentarily(now, delay_ms, parameters));
}

/// `audio.VolumeSample` (the effects volume): a duck does nothing while it is 0.
pub fn set_sample_volume(v: f64) {
    with(|a, _| a.duck.set_sample_volume(v));
}

/// The player loader's `volumeAdjustment`.
pub fn loader_volume(value: f64, duration: f64, easing: Easing) {
    with(|a, now| a.loader_volume(now, value, duration, easing));
}

/// The player loader's filters.
pub fn loader_filter(request: LoaderFilter) {
    with(|a, now| a.loader_filter(now, request));
}

/// `HoldToConfirmOverlay.audioVolume`: `Some(progress)` while the overlay fills, `None` once it is gone.
/// (No clock read: the value itself carries no time; this runs every frame.)
pub fn set_hold_progress(progress: Option<f64>) {
    STATE.with(|s| s.borrow_mut().audio.set_hold_progress(progress));
}

/// The factor `HoldToConfirmOverlay` leaves for the samples (`1 - progress`).
pub fn hold_volume() -> f64 {
    with(|a, _| a.hold_volume())
}

/// The loader screen is gone and the play replaces it (`PlayerLoader.OnSuspending`): its adjustment and filters are removed.
pub fn loader_suspended() {
    with(|a, now| {
        a.loader_filter(now, LoaderFilter::Remove);
        a.loader_volume(now, 1.0, 0.0, Easing::None);
    });
}

/// Moves the transforms to now and gives the engine what changed.
pub fn apply(engine: &AudioEngine) {
    let now = now_ms();
    STATE.with(|s| {
        let mut s = s.borrow_mut();
        if s.muted_sent != Some(s.muted) {
            s.muted_sent = Some(s.muted);
            engine.set_muted(s.muted);
        }
        s.audio.duck.set_sample_volume(f64::from(crate::settings::sample_volume()));
        s.audio.update(now);
        let fx = s.audio.fx();
        if s.sent == Some(fx) {
            return;
        }
        s.sent = Some(fx);
        for (slot, c) in fx.low_pass.iter().enumerate() {
            engine.set_track_low_pass(slot, *c);
        }
        for (slot, c) in fx.high_pass.iter().enumerate() {
            engine.set_track_high_pass(slot, *c);
        }
        engine.set_track_volume(fx.volume);
    });
}

/// The engine was replaced or re-opened: what it has is not what was sent.
pub fn forget_sent() {
    STATE.with(|s| {
        let mut s = s.borrow_mut();
        s.sent = None;
        s.muted_sent = None;
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_dialog_duck_closes_the_low_pass_and_its_release_opens_it_again() {
        let (engine, _dev) = osu_audio::AudioEngine::new_fake(osu_audio::AudioConfig::default(), osu_audio::FakeDeviceConfig::default());
        forget_sent();
        dialog_duck(true);
        std::thread::sleep(std::time::Duration::from_millis(150));
        apply(&engine);
        let low = STATE.with(|s| s.borrow().audio.fx().low_pass[0]);
        assert_eq!(low, 300);
        dialog_duck(false);
        // restore: scheduled for the next update, then 100 ms
        apply(&engine);
        std::thread::sleep(std::time::Duration::from_millis(150));
        apply(&engine);
        std::thread::sleep(std::time::Duration::from_millis(150));
        apply(&engine);
        let low = STATE.with(|s| s.borrow().audio.fx().low_pass[0]);
        assert_eq!(low, osu_lazer::track_audio::MAX_LOWPASS_CUTOFF);
    }
}
