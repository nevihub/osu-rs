# osu-audio

**Owns.** Sound output and the game clock: Windows WASAPI backend and `cpal` fallback, device-free
fake driver for tests, decoding (symphonia), mixer/voices, music/sample transport, speed mode via
`osu-stretch`, fail filters, latency/HUD levels, and the audio-driven `Clock`. Sources are under
[`crates/osu-audio/src`](../../crates/osu-audio/src).

**Dependencies.** May depend on `osu-stretch`, `cpal`, `symphonia`, `windows` (Windows); the manifest
also uses workspace utilities such as `rtrb` and `thiserror`.

**Invariants.**
- The audio callback renders music and hit sounds lock-free and allocation-free; no heap, locks or
  system calls on the realtime thread. `tests/no_alloc.rs` enforces this.
- `Clock::now_ms` is smooth (1000+ Hz reads), strictly monotonic while playing (except on `seek`),
  and accounts for device output delay; interpolation anchors are published wait-free (seqlock).
- Transport commands apply from their issue time so retries/seeks do not phase-shift the clock.
- Lazer behaviour is matched in filters, concurrency (6 hit sample copies), volume adjustments and
  `global_track_volume_adjust = 0.8`; decoder gap handling is checked against BASS fixtures.
- Audio is the master clock: gameplay times are derived from it, not wall-clock frames.

**Upstream files.** `reference/upstream/osu-framework/osu.Framework/Audio/AudioManager.cs`,
`Audio/Track/TrackBass.cs` (BASS_FX tempo/SoundTouch idea and filters),
`Audio/Sample/SampleChannelBass.cs`, `Audio/Sample/SampleStore.cs`, `Audio/BassAmplitudeProcessor.cs`,
`Audio/BassRelativeFrequencyHandler.cs`, `osu.Game/Beatmaps/FramedBeatmapClock.cs`,
`osu.Game/Audio/Effects/AudioFilter.cs`, `osu.Game/Screens/Play/FailAnimationContainer.cs`,
`osu.Game/Overlays/VolumeOverlay.cs`, `osu.Game/OsuGameBase.cs`.

**Tests.** `tests/transport.rs` (monotonic clock with callback jitter, seek/rate/reopen behaviour),
`tests/no_alloc.rs` (counting allocator around callback and game-thread triggers),
`tests/data/*.mp3` + BASS head/seek JSON gap fixtures, `src/tests.rs`, `voice_tests.rs`, and other
inline modules. Use the fake device; never require a real sound card in tests.

**Pitfalls.**
- Any allocation, lock or syscall added in the callback breaks real-time safety and `no_alloc`.
- Do not break monotonic reads around callbacks/seeks; interpolation anchors matter at 1000 Hz reads.
- Keep the fake driver deterministic and its output-delay configurable.
- Windows-only WASAPI paths need `cfg` guards so macOS/Linux still compile; device reopen/failure
  must degrade as lazer/OSU expects.
- Audio offsets must stay in map-time f64 ms; do not mix sample counts and milliseconds.
