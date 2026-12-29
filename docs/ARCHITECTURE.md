# Architecture

How osu-rs maps onto osu!lazer and osu-framework. Every lazer class that was ported is listed in [LAZER-INDEX.md](LAZER-INDEX.md), with links to the Rust code. Ported code carries a `// lazer: <Class.Method>` comment, so the C# can be read next to it.

## Where lazer's projects went

| Lazer project or area | osu-rs crate |
|---|---|
| `osu.Framework` graphics, containers, transforms, input, pooling | [`osu-ui`](../crates/osu-ui/src) |
| `osu.Framework` renderer and texture atlas | [`osu-render`](../crates/osu-render/src) (wgpu) |
| `osu.Framework` audio, `Track`, `Sample` | [`osu-audio`](../crates/osu-audio/src) (WASAPI) |
| `osu.Game/Beatmaps`, `Rulesets.Osu/Objects`, `Beatmaps/ControlPoints`, mods that change objects | [`osu-core`](../crates/osu-core/src) |
| `DrawableHitObject.CheckForResult`, `OsuHitWindows`, `ScoreProcessor`, `HealthProcessor`, `FrameStabilityContainer`, replays | [`osu-judge`](../crates/osu-judge/src) |
| `Rulesets.Osu/Difficulty`, performance | [`osu-pp`](../crates/osu-pp/src) |
| Screens and drawables of `osu.Game` and `Rulesets.Osu` (Argon, Triangles, HUD, song select, mod select, player loader, results, settings, toolbar) | [`osu-lazer`](../crates/osu-lazer/src) |
| Realm library, skins | [`osu-library`](../crates/osu-library/src), [`osu-skin`](../crates/osu-skin/src) (read-only) |
| `OsuGame`, `Player`, the screen flow | [`osu-app`](../crates/osu-app/src) |

[`tools/lazer-oracle`](../tools/lazer-oracle) is C# that runs lazer's own DLLs and writes answers as JSON. The Rust tests compare against those answers ([test criteria](LAZER-PORT.md#checks-a-fixture-passes-only-when-all-three-agree-with-lazer)).

## osu-framework ideas in osu-ui

osu-ui is a small copy of the parts of osu-framework the osu!standard screens need. The behaviour is the framework's; the shape is Rust's.

| osu-framework | osu-ui | What is different |
|---|---|---|
| `Drawable` | `Node` in [node.rs](../crates/osu-ui/src/node.rs) | One struct for every drawable. A `Kind` enum (`Container`, `FillFlow`, `Grid`, `Text`, `Sprite`, ...) picks the behaviour, not a subclass. |
| References between drawables | `NodeId` into the `Tree` arena ([tree.rs](../crates/osu-ui/src/tree.rs)) | Rust has no garbage collector, so drawables are held by index, not by reference. |
| `CompositeDrawable`, `Container`, `AliveChildren` | `children` and `alive` on a `Node` | |
| `FillFlowContainer`, `AutoSizeAxes` | `set_auto_size_axes`, `update_auto_size`, `add_flow_transform` | Flow moves are transforms, as with `LayoutDuration`. |
| `Transform`, `TransformSequence`, `Delay`, `Then`, `Loop`, `Easing` | [transform.rs](../crates/osu-ui/src/transform.rs), [easing.rs](../crates/osu-ui/src/easing.rs) | Same rules, including rewinding. |
| `UpdateSubTree` | `Tree::update`, then `update_subtree` per node | Order: load queued nodes, update transforms, `PrepareForUse`, lifetimes, layout, then children. There is no `UpdateAfterChildren` override; a screen calls its after-children step itself (see `begin_frame` and `finish_frame` in [playfield/mod.rs](../crates/osu-lazer/src/playfield/mod.rs)). |
| `LoadComplete`, `LoadState` | `LoadState` on a `Node`, set by `settle_loaded` | Nodes are built in constructors. There is no `BackgroundDependencyLoader`. |
| `[Resolved]`, `DependencyContainer` | Plain arguments | Each screen takes an `Env` struct with what it needs. |
| `Bindable<T>`, `ValueChanged` | Fields plus explicit calls | A few widgets have `subscribe(handler)`. Settings are one struct changed through `settings::update`. |
| `Scheduler.Add`, `Schedule` | Time-keyed queues where lazer needs one (for example the `OsuLogo` action queue) | |
| `InputManager`, `OnClick`, `OnHover`, `KeyBindingContainer` | `InputManager` in [input.rs](../crates/osu-ui/src/input.rs) | A handler is one closure per node that receives every `UiEvent`. |
| `ScreenStack`, `OnEntering`, `OnExiting` | `enter` and `exit` on each screen struct | The stack itself is a named container plus an enum in [app.rs](../crates/osu-app/src/app.rs). |
| `DrawNode` | `Emitter` in [emit.rs](../crates/osu-ui/src/emit.rs) writes an `osu_render::Scene` | A `Scene` is a flat list of quads, text and paths that osu-render draws in one pass. |
| `DrawablePool<T>` | [pool.rs](../crates/osu-ui/src/pool.rs): `create_pool`, `pool_get`, `pool_return` | |
| `TextureStore`, `TextureAtlas` | [texture.rs](../crates/osu-ui/src/texture.rs), [ui_atlas.rs](../crates/osu-render/src/ui_atlas.rs) | Same 1024 px pages, padding and fill order as lazer's atlas. |
| `SpriteText`, `FontUsage`, `OsuFont` | [text.rs](../crates/osu-ui/src/text.rs) | Glyphs come from lazer's own font files. |
| Clocks, `FramedClock`, `DecouplingFramedClock` | `ClockId` per subtree in osu-ui; the game clock is `Clock` in [clock.rs](../crates/osu-audio/src/clock.rs) | `ReferenceClock` in [replay.rs](../crates/osu-judge/src/replay.rs) reproduces lazer's gameplay clock for the oracle compares. |

## One frame of gameplay

1. **Input.** A Raw Input thread ([rawinput.rs](../crates/osu-app/src/rawinput.rs)) stamps each key and mouse button with the time it happened (QPC) and queues it. Other input comes through winit.
2. **Map time.** `App::frame_at` in [frame_loop.rs](../crates/osu-app/src/app/frame_loop.rs) reads the audio clock and applies offsets and rate. Each queued press gets the map time of the moment it happened, not of the frame.
3. **Judging.** The `Feeder` in [timed.rs](../crates/osu-app/src/timed.rs) hands presses to `PlayMode` ([play.rs](../crates/osu-app/src/play.rs)) in time order. `PlayMode` calls `Judge::update_stepped` in [judge.rs](../crates/osu-judge/src/judge.rs), which runs lazer's frame-stable passes and its hit policy. This is the only place results are decided.
4. **Drawables.** [lazer_field.rs](../crates/osu-app/src/lazer_field.rs) passes the judgements to the osu-lazer `Playfield`, which applies them to the drawables and updates the tree. [lazer_hud.rs](../crates/osu-app/src/lazer_hud.rs) does the same for the HUD.
5. **Scene.** `compose` in [frame.rs](../crates/osu-app/src/frame.rs) clears the `Scene` and adds the background, playfield, HUD and cursor. Overlays (pause, results, settings) are added after it.
6. **Present.** `Renderer::render_to` in [renderer.rs](../crates/osu-render/src/renderer.rs) draws the scene and presents, on the same thread that built the frame.

A running play is the `App` struct in [app.rs](../crates/osu-app/src/app.rs). Its state is grouped by job in [app/state.rs](../crates/osu-app/src/app/state.rs) (`music`, `sound`, `feed`, `pace`, `results`, ...), so a new field goes in the group it belongs to. Its code is in one file per job in [app/](../crates/osu-app/src/app): `new_play` and `attach` start it, `frame_loop` runs it, `window_events`, `sensitivity` and `keys_overlays` take input, `play_control` seeks and restarts, `outcome` ends it. `kit` holds what the plays of one run share.

## Things that look duplicated

- **Two playfield painters.** The lazer playfield ([osu-lazer/src/playfield](../crates/osu-lazer/src/playfield)) is used for Argon and Triangles. An older painter ([osu-app/src/playfield.rs](../crates/osu-app/src/playfield.rs) and [osu-app/src/legacy](../crates/osu-app/src/legacy)) draws legacy skins until those are ported; `lazer_field::choose` picks one. Both get their results from the same judge.
- **`CheckForResult` in several files.** Only [judge.rs](../crates/osu-judge/src/judge.rs) decides results. The copies in the painters only start the shake animation. `HitCircleScene` in [argon/scene.rs](../crates/osu-lazer/src/argon/scene.rs) is a one-circle test scene used only by tests and an example.
- **Two song lists.** [osu-menu](../crates/osu-menu/src) is the stable-style list, kept for the stable look. Lazer's song select is in [osu-lazer/src/song_select](../crates/osu-lazer/src/song_select).

## Where osu-rs differs from lazer on purpose

- **Hit timing.** A hit is judged at the time the key went down, not the frame that saw it. This one is on by default; everything else below is off by default or is not there at all.
- **Exclusive fullscreen by default**, to cut display latency. Borderless is a setting.
- **Not ported:** anything online, multiplayer, the editor, storyboards, video, other rulesets, and the Fun mods.
- **Practice tools** (speed, seek, section loop, AR and CS during play) are additions, listed in the README.

## Making lazer's answers repeat

Comparing against lazer needs lazer's answers to repeat exactly from run to run. A headless lazer run did not repeat in these places, and the oracle handles each one:

| What varied between runs | Cause | What the oracle does |
|---|---|---|
| Times of slider tails, spinner ticks and misses by timeout, on a busy PC | `FrameStabilityContainer` stops catching up after `max_catchup_milliseconds` (10 ms) of real time, so the cut falls on different passes in different runs | Runs a copy of `osu.Game.dll` with the limit raised ([LazerPatch.cs](../tools/lazer-oracle/LazerPatch.cs)) |
| The step of a headless frame | `HeadlessGameHost`'s clock falls back to real elapsed time when one of its threads has not run a frame since the last read | A host whose clock moves one fixed step per frame (`SteppedHost` in [JudgeCommand.cs](../tools/lazer-oracle/JudgeCommand.cs)) |
| Gameplay time, by up to a few ms | `InterpolatingFramedClock` keeps its own real-time stopwatch | Replaces that stopwatch with the fixed-step clock |
| Sound played from a headless run | Choosing the "No sound" device still opened the default output device on this PC | Mutes its own Windows audio session ([Silence.cs](../tools/lazer-oracle/Silence.cs)) |

With these in place, two fresh runs give the same JSON and the same screenshot bytes for every screen the oracle captures, except one beat-synced alpha on song select ([SCHEMA.md](../reference/golden/SCHEMA.md), "Run-to-run identity").

The oracle drives real lazer screens with scripted input on a fixed-step clock, and writes the whole drawable tree, an event trace (input, samples, screen changes) and screenshots at chosen times. See [tools/lazer-oracle/README.md](../tools/lazer-oracle/README.md).

## Names that differ

Most Rust types keep lazer's class name. Where a name was shortened, the `// lazer:` comment above it gives the original. The common ones:

| Rust | Lazer |
|---|---|
| `TimingPoint`, `DifficultyPoint`, `EffectPoint` | `TimingControlPoint`, `DifficultyControlPoint`, `EffectControlPoint` |
| `Difficulty` | `BeatmapDifficulty` |
| `HitSample`, `Bank` | `HitSampleInfo`, `LegacySampleBank` |
| `SliderEvent` | `SliderEventDescriptor` |
| `ReferenceClock`, `ReplayStepper`, `FrameCursor` | `MasterGameplayClockContainer`, `FrameStabilityContainer`, `FramedReplayInputHandler` |
| `SongSelectScreen` | `SongSelect` |
| `SettingsGroup`, `OffsetControl` | `PlayerSettingsGroup`, `BeatmapOffsetControl` |

## Rust for C# readers

- `f32` is `float` and `f64` is `double`. The port uses the same one lazer does, so results match to the last digit.
- `Option<T>` is a nullable value; `Box<dyn Trait>` is an interface reference.
- A closure (`|x| ...`) is a lambda; event handlers are closures.
- `todo!("...")` stops the program at a missing piece instead of guessing.
- `// shortcut: <limit>` marks a known gap in the port, with when to fix it.
- Tests for a crate live in its `tests/it` folder. `cargo test -p osu-judge --tests` runs one crate's tests.

## Layout and owners

See the [subsystem guides](architecture/README.md) and [generated dependency and test map](architecture/MAP.md).
The replay integration tests also use osu-core and osu-library. These two dependencies are restricted to tests by the architecture check.

Each worker owns one folder and edits only that folder. A change you need in another folder goes in your report as a proposal.

| Folder | Job | May depend on |
|---|---|---|
| `crates/osu-core` | Game rules. Headless: runs with no window, sound or GPU. | `rosu-map`, `md5`, `serde_json` |
| `crates/osu-audio` | Sound output and the game clock. | `osu-stretch`, `cpal`, `symphonia`, `windows` (Windows) |
| `crates/osu-render` | Draws a `Scene` (a list of shapes). Knows no game rules. | `wgpu`, `winit`, `bytemuck`, `fontdue`, `image`, `pollster` |
| `crates/osu-judge` | Hit judging, combo, accuracy. Headless. Matches lazer's judge files. | `osu-core`, `serde_json` |
| `crates/osu-stretch` | Speed change that keeps pitch. Pure maths, no sound device. | nothing |
| `crates/osu-library` | Finds maps in the user's lazer library (read-only) and in `.osz` files. | `osu-core`, `osu-pp`, `zip`, `serde_json`, `md5`, `windows-sys` (Windows) |
| `crates/osu-skin` | Reads a lazer skin: files, `skin.ini`, images, sounds. No drawing. | `image`, `zip`, `serde_json`, `sha2` |
| `crates/osu-ui` | A small retained layer copied from osu-framework (drawables, layout, transforms, easing, hit-testing) that writes a `Scene`; lazer screens are ported onto it. Checked against `framework-fixtures` oracle output. | `osu-render`, `image` |
| `crates/osu-lazer` | Lazer's game-side UI and gameplay drawables ported onto `osu-ui` (pause overlay, dialog buttons, Argon pieces, ...). Headless; checked with tree, event and pixel compares against the oracle. | `osu-ui`, `osu-render`, `osu-core`, `osu-judge`, `image`, `memchr`, `icu_collator` |
| `crates/osu-menu` | The song menu: search, list, pick. Builds a `Scene`; no window, no sound. | `osu-render`, `osu-library`, `fontdue`, `memchr`, `image` |
| `crates/osu-pp` | Star rating and performance points (pp) for osu!standard. Headless: reads `.osu` bytes, no window, no sound, no files. | `osu-core` |
| `crates/osu-replay` | Reads and writes lazer `.osr` replay files. Headless. | `osu-judge`, `lzma-rust2`, `serde_json` |
| `crates/osu-update` | Update checks against GitHub releases, download with SHA-256 check, install or portable swap. Also owns the program's one TLS setup (`ring_tls`). Headless. | `ureq`, `rustls`, `zip`, `sha2`, `serde_json` |
| `crates/osu-mirror` | The beatmap mirror client behind the beatmap listing: search and direct `.osz` download, no osu! login. Headless. | `osu-update`, `ureq`, `serde_json` |
| `crates/osu-practice` | Practice tools' headless data: replay analysis, replay folder watcher, replay report. Headless. | `osu-core`, `osu-judge`, `osu-replay`, `osu-pp`, `osu-library`, `serde_json` |
| `crates/osu-app` | The window. Joins rules, sound and drawing. | every crate above |
| `tools/lazer-oracle` | C# program that runs lazer's own code and prints its answers as JSON. | lazer NuGet packages |
| `reference/golden` | Oracle answers. Format: `reference/golden/SCHEMA.md`. | |
| `reference/maps` | Test maps copied from the user's library. | |
| `reference/upstream` | Read-only source of lazer, osu-framework, taiko-rs, rosu-map. Versions: `reference/upstream.lock`. | |

## Credits

osu-rs includes MIT-licensed code from [osu!lazer](https://github.com/ppy/osu) and [osu-framework](https://github.com/ppy/osu-framework) by ppy Pty Ltd, [taiko-rs](https://github.com/Lynerrr/taiko-rs) and [rosu-map](https://github.com/MaxOhn/rosu-map). See the [licence notices](../LICENSES).

The [lazer source index](LAZER-INDEX.md) maps individual upstream files to their Rust counterparts. The [port checklist](PORT-CHECKLIST.md) tracks the areas covered by tests against lazer.
