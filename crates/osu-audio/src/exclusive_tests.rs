//! A refused exclusive device: the engine falls back to shared mode and says why (and off Windows, where there is no
//! exclusive mode, it always does).
use super::*;
use std::sync::{atomic::AtomicU64, Arc};

/// Opener that refuses the exclusive device with `err` and opens a device-free "shared" one otherwise.
fn refusing_opener(err: &'static str) -> impl Fn(&AudioConfig, &Shared) -> Result<Streams, AudioError> {
    move |cfg, sh| {
        if cfg.exclusive {
            return Err(AudioError::ExclusiveMode(err.to_string()));
        }
        let dev = FakeDeviceConfig::default();
        let (_device, info, tx, rx) = AudioEngine::fake_stream(cfg, sh, &Arc::new(AtomicU64::new(0)), &dev);
        Ok((OutputBackend::Fake, info, tx, rx))
    }
}

#[test]
fn a_refused_exclusive_device_falls_back_to_shared_and_says_why() {
    for code in [
        "exclusive mode is disabled for this device in Windows Sound settings (AUDCLNT_E_EXCLUSIVE_MODE_NOT_ALLOWED) [0x88890004]",
        "device is already in exclusive use by another application (AUDCLNT_E_DEVICE_IN_USE) [0x8889000A]",
    ] {
        let engine = AudioEngine::new_with(AudioConfig { exclusive: true, ..AudioConfig::default() }, refusing_opener(code)).expect("shared opens");
        assert!(!engine.exclusive(), "the engine is in shared mode");
        let why = engine.exclusive_refused().expect("the refusal is reported");
        assert!(why.contains(code), "{why}");
        let reason = engine.stats().fallback_reason.expect("stats carry it too");
        assert!(reason.contains("using shared mode") && reason.contains(code), "{reason}");
    }
    // not asked for: no refusal, no fallback
    let engine = AudioEngine::new_with(AudioConfig::default(), refusing_opener("x")).expect("opens");
    assert!(engine.exclusive_refused().is_none());
    assert!(engine.stats().fallback_reason.is_none());
    // no device at all stays an error (the caller decides: silent engine)
    let none = AudioEngine::new_with(AudioConfig { exclusive: true, ..AudioConfig::default() }, |_, _| Err(AudioError::NoOutputDevice));
    assert!(matches!(none, Err(AudioError::NoOutputDevice)));
}

#[cfg(not(windows))]
#[test]
fn exclusive_is_refused_and_falls_back_to_shared_off_windows() {
    let engine = AudioEngine::new_with(
        AudioConfig { exclusive: true, ..AudioConfig::default() },
        refusing_opener("exclusive audio mode is not available on this platform (no WASAPI): shared output is used instead"),
    )
    .expect("shared opens off Windows");
    assert!(!engine.exclusive(), "the engine is in shared mode");
    let why = engine.exclusive_refused().expect("the refusal is reported");
    assert!(why.contains("not available on this platform"), "{why}");
}
