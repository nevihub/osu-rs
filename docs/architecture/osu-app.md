# osu-app

**Owns.** The game window and composition root: event loop, window/rendering present, raw input and
winit input routing, `App` play session state, frame loop/clock/offset/rate handling, `Feeder`/
`PlayMode` input ordering, drawing choices (lazer playfield/HUD vs legacy painter), scene compose,
screens flow, settings and persistence, overlays, local profile/results wiring, library/menu/skin/
listing glue, updater glue, practice extras, replay playback, diagnostics/offscreen screenshots,
and platform specifics (clipboard, Windows WebView2 skin browser, macOS code). Sources are under
[`crates/osu-app/src`](../../crates/osu-app/src); `build.rs` embeds the Windows icon/version only.

**Dependencies.** May depend on every workspace crate above (`osu-audio`, `osu-core`, `osu-judge`,
`osu-lazer`, `osu-library`, `osu-menu`, `osu-mirror`, `osu-pp`, `osu-practice`, `osu-render`,
`osu-replay`, `osu-skin`, `osu-ui`, `osu-update`); dev `tempfile`. `osu-stretch` is transitive via
`osu-audio`.

**Invariants.**
- App joins rules, sound and drawing; it does not decide hit results (`osu-judge` does), render
  primitives (`osu-render`), or port lazer screens (`osu-lazer`).
- One frame of play: input (Raw Input QPC stamps) -> map time from audio clock + offsets/rate ->
  judging (`Feeder`/`PlayMode`, `Judge::update_stepped`) -> drawables/HUD -> `compose` Scene ->
  `Renderer::render_to` on the same thread that built the frame.
- `App` state is grouped by job in `app/state.rs` (`music`, `sound`, `feed`, `pace`, `results`, ...);
  a new field goes in its group. Per-job code lives in `app/` (`new_play`, `attach`, `frame_loop`,
  `window_events`, `sensitivity`, `keys_overlays`, `play_control`, `outcome`; `kit` is shared across
  plays in one run).
- Lazer behaviour stays one-to-one unless a difference is listed in [DECISIONS.md](../DECISIONS.md)
  or [LAZER-PORT.md](../LAZER-PORT.md) (timing at event stamp, fullscreen default, practice tools,
  no Fun mods, etc.). Quick retry keeps the hold; Esc in replay opens pause, etc.
- Keep user lazer data read-only. Use `--mute` for local launches, fake audio devices in tests, and
  `OSU_RS_SETTINGS` in temp folders so tests never read/write a player's settings.
- Threaded renderer is deleted; frame/submission work stays deterministic and testable. Tests that
  read `reference/` use `reference_file`, not `include_bytes!`.

**Upstream files.** `reference/upstream/osu/osu.Game/OsuGame.cs`, `OsuGameBase.cs`,
`osu.Game/Screens/Play/Player.cs`, `PlayerLoader.cs`, `WorkingBeatmapCache.cs`,
`osu.Game/Screens/Select/SongSelect.cs`, `osu.Game/Screens/Play/FailAnimationContainer.cs`,
`osu.Game/Beatmaps/FramedBeatmapClock.cs`, `osu.Game/Rulesets/Osu/UI/*`,
`osu-framework/osu.Framework/Input/Handlers/Mouse/MouseHandler.cs`, `UserInputManager.cs`, and
`osu-framework` platform/threading pieces where ported. App-only parts (window joining, practice
tools, diagnostics) are original code; ported snippets keep `// lazer:` marks.

**Tests.** `tests/it/` (about 130 modules covering input/timing/pacing, play/replay/practice,
screens/flow, settings, oracle comparisons, audio, diagnostics, stable look, platform input),
`tests/no_alloc.rs`, `tests/common/mod.rs`, `tests/fixtures/`. Tests needing private
`reference/`/`.assets` data are named in `tools/ci/needs-reference-data.txt` (clean CI skips them via
`tools/test-support/skip.rs`). Wall-clock tests need `threads-required = "num-cpus"` overrides in
`.config/nextest.toml`. `tools/differential` covers device/replay scripts.

**Pitfalls.**
- Do not move game rules, judging, rendering, or lazer UI logic into `osu-app`; call the owning crate.
- Put new state in the right job group in `state.rs` and new per-job code in the matching `app/*.rs`
  file rather than growing `app.rs`.
- Keep input timing/idempotence: presses carry event times; replays use recorded timing; retries must
  not phase-shift the clock (audio transport applies at issue time).
- Separate Pure/extended behavior cleanly and preserve ordinary replay frames; check edition tests.
- Do not let clean-checkout tests fail on missing private data: use `reference_file` and update
  `needs-reference-data.txt` for any new test that reads it.
- `build.rs` runs `git` only for release builds (dev hashes would rebuild every commit); the icon
  resource is Windows/MSVC-only and warns when `rc.exe` is absent.
