# osu-stretch

**Owns.** Pitch-preserving music speed change: a pure-Rust WSOLA stretcher with transient/onset
separation, used by `osu-audio` for rate changes. Source is
[`crates/osu-stretch/src/lib.rs`](../../crates/osu-stretch/src/lib.rs).

**Dependencies.** None (no workspace or third-party crates).

**Invariants.**
- Pure math: no sound device, files, threads, locks, or system calls.
- Nothing allocates after `Stretcher::new`; `Stretcher::process` is realtime-safe.
- Rate 1.0 is exact pass-through (the algorithm is skipped); at other rates output length follows
  `input = rate * output`, and a transient's first sharp sample lands on the output frame that formula
  gives.
- Frames are input frames since the last `reset`; positions are reset consistently on seek/rate
  changes.
- Known shortcut/design note: this is not lazer's BASS_FX/SoundTouch code; it is a local WSOLA with
  Hann 50% overlap, 20 ms windows and ~5 ms transient holes/overlays.

**Upstream files.** `reference/upstream/osu-framework/osu.Framework/Audio/Track/TrackBass.cs` (lazer
gets tempo from BASS_FX, whose stream is SoundTouch/WSOLA) is the behaviour being approximated;
`osu.Game/Beatmaps/FramedBeatmapClock` and track rate handling show where rate is applied.

**Tests.** Inline `src/tests.rs` (no separate integration binary); run `cargo test -p osu-stretch`.
They cover pass-through, rate changes, window/overlap behaviour, transient preservation, clipping
bounds and reset.

**Pitfalls.**
- Do not add an early allocation or temporary Vec inside `process`; audio's `no_alloc` test will fail.
- Keep rate 1.0 bit-exact; the app relies on unchanged audio when speed is normal.
- Preserve transient alignment and the no-clipping rule (continuation vs fade-out choice); clicks at
  drum hits or dropped notes are player-visible.
- Be careful with channel interleaving and frame indexing; wrong stride shifts all output.
