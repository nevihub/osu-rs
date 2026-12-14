# Golden file format

Written by `tools/lazer-oracle`, read by tests in `crates/osu-core`. Both sides follow this file. A change here is a proposal to the orchestrator first.

All numbers are written with full round-trip precision. Times are milliseconds in map time (before any speed change). Positions are osu! pixels (playfield 512 x 384), taken after mods have been applied.

File names: `<map>.<mods>.<kind>.json`, where `<mods>` is `NM` or mod codes joined with `+` in alphabetical order (`DT+HR`), and `<kind>` is `objects` or `autoplay`.

## `objects`

What lazer's playable beatmap holds after conversion, mods, defaults and stacking.

```jsonc
{
  "schema": 1,
  "lazer_version": "2026.1203.0",
  "map_md5": "…",
  "format_version": 14,
  "mods": ["HR"],
  // BeatmapDifficulty after mods
  "difficulty": { "cs": 4.0, "ar": 9.0, "od": 8.0, "hp": 5.0, "slider_multiplier": 1.4, "slider_tick_rate": 1.0 },
  "objects": [
    {
      "index": 0,
      "kind": "circle",              // "circle" | "slider" | "spinner"
      "start_time": 1234.0,
      "end_time": 1234.0,            // GetEndTime()
      "x": 256.0, "y": 192.0,        // Position
      "stack_height": 0,
      "stacked_x": 256.0, "stacked_y": 192.0,   // StackedPosition
      "scale": 0.5,
      "radius": 32.0,                // Radius
      "time_preempt": 600.0,
      "time_fade_in": 400.0,
      "new_combo": true,
      "combo_index": 0,              // ComboIndex
      "combo_index_with_offsets": 0, // ComboIndexWithOffsets
      "index_in_combo": 0,           // IndexInCurrentCombo
      "last_in_combo": false,
      // HitWindows of the object (for a slider: of its head circle). null for spinners.
      "hit_windows": { "great": 0.0, "ok": 0.0, "meh": 0.0, "miss": 0.0 },

      // only when kind == "slider"
      "slider": {
        "distance": 140.0,           // Path.Distance
        "velocity": 0.0,             // Velocity
        "tick_distance": 0.0,        // TickDistance
        "span_count": 1,
        "span_duration": 0.0,
        "end_x": 0.0, "end_y": 0.0,                 // EndPosition
        "stacked_end_x": 0.0, "stacked_end_y": 0.0, // StackedEndPosition
        // Path.GetPathToProgress(0, 1): points relative to the slider's Position
        "path": [[0.0, 0.0], [10.0, 5.0]],
        // Path.PositionAt(p) for p = 0, 0.05, ... 1.0 (21 entries), relative to Position
        "position_at": [[0.0, 0.0, 0.0]],           // [p, x, y]
        // NestedHitObjects in order
        "nested": [
          { "kind": "head", "time": 0.0, "x": 0.0, "y": 0.0, "span_index": 0 }
          // kind: "head" | "tick" | "repeat" | "tail"; x,y = Position (absolute, not stacked)
        ]
      },

      // only when kind == "spinner"
      "spinner": {
        "duration": 0.0,
        "spins_required": 0,
        "maximum_bonus_spins": 0,
        "spins_required_for_bonus": 0
      }
    }
  ]
}
```

## `autoplay`

The replay that lazer's own auto player (`OsuAutoGenerator`) makes for the map.

```jsonc
{
  "schema": 1,
  "lazer_version": "2026.1203.0",
  "map_md5": "…",
  "mods": [],
  "frames": [
    { "time": 0.0, "x": 256.0, "y": 192.0, "left": false, "right": false }
  ]
}
```

## `frames` and `judge`

A `frames` file is a replay in the `autoplay` format, with one extra field `"profile"`. It is made by the oracle's `perturb` command from an `autoplay` file: the same play with seeded mistakes added (late or early clicks, missed clicks, bad aim, dropped sliders, lazy spins). A `judge` file is what lazer's real player decides when it plays those frames.

File names: `<map>.<mods>.<profile>.frames.json` and `<map>.<mods>.<profile>.judge.json`. The profile `auto` means the untouched autoplay frames (no `frames` file is written for it; the `autoplay` file is the input).

```jsonc
{
  "schema": 1,
  "lazer_version": "2026.1203.0",
  "map_md5": "…",
  "mods": [],
  "profile": "auto",
  "final": { "combo": 0, "max_combo": 0, "accuracy": 1.0, "total_score": 0, "classic_score": 0 },
  // The fixed step of the headless host in ms, and every gameplay-clock time at which lazer ran an
  // update pass of the playfield, in order. Lazer judges slider tails, spinner ticks and misses-by-time
  // on these passes, so a replay of the same frames at the same pass times must give the same verdicts.
  "step_ms": 0.0,
  "passes": [0.0],
  // The health processor's health after each pass, parallel to `passes` (same length): after the drain of that
  // pass and after every judgement the pass raised.
  "pass_health": [1.0],
  // What the score processor settled on before play (ScoreProcessor.ApplyBeatmap simulates a perfect play).
  "score_setup": {
    "multiplier": 1.0,                      // the mods' score multiplier (OsuScoreMultiplierCalculatorV2)
    "maximum_base_score": 0.0,              // maximumBaseScore
    "maximum_accuracy_judgement_count": 0,  // maximumAccuracyJudgementCount
    "maximum_combo_portion": 0.0,           // maximumComboPortion
    "maximum_total_score": 0,               // MaximumTotalScore (a perfect play, spinner bonus included)
    "maximum_combo": 0,                     // MaximumCombo
    "max_basic_judgements": 0               // the basic results (not tick, not bonus) among MaximumStatistics: what the classic score needs
  },
  // What the health processor (OsuHealthProcessor) settled on before play (DrainingHealthProcessor.ApplyBeatmap).
  "health_setup": {
    "drain_start_time": 0.0,          // start time of the first object
    "drain_lenience": 0.0,
    "hp": 5.0,                        // the map's HP after mods (Beatmap.Difficulty.DrainRate)
    "target_minimum_health": 0.9,     // the lowest health a perfect play should reach
    "drain_rate": 0.0,                // DrainRate: health lost per ms; found by a binary search over the simulated play
    "gameplay_end_time": 0.0,         // end time of the last object in the list
    "increase_count": 0,              // the health increases the drain-rate search ran over (one per judged thing but spinner ticks)
    "increase_sum": 0.0,              //   their sum, added in order
    "first_increase_time": 0.0,
    "last_increase_time": 0.0,
    "breaks": [[0.0, 0.0]],           // Beatmap.Breaks as [start, end]
    "no_drain_periods": [[0.0, 0.0]]  // the periods without drain, sorted by start: from the end of the last object before a break to the start of the first object after it
  },
  // The first moment lazer's health reached its fail condition, or null. Failing is switched off in the oracle, so the
  // play runs to the end; `judgement` is the position (0-based) in `judgements` of the result that did it, `time` the
  // frame-stable time of its pass. The fail condition is checked at every result except bonus results and IgnoreHit.
  "would_fail": null,
  // every judgement lazer raised, in the order lazer raised it
  "judgements": [
    {
      "index": 0,            // index of the top-level object in the `objects` file
      "nested": null,        // null (the object itself) | "head" | "tick" | "repeat" | "tail" | "spinner_tick"
      "time": 6000.0,        // the judged object's own time
      "time_offset": 0.0,    // lazer's TimeOffset: how early (negative) or late the hit was
      "result": "Great",     // lazer HitResult name
      "max_result": "Great",
      "pass": 0,             // index into `passes` of the pass that raised it
      "total_score": 0,      // ScoreProcessor.TotalScore right after this judgement was applied
      "classic_score": 0,    // ScoreInfoExtensions.GetDisplayScore(ScoringMode.Classic) of the same processor at the same moment
      "combo": 0,            // ScoreProcessor.Combo right after it
      "health_before": 1.0,  // HealthProcessor.Health just before it (after that pass's drain)
      "health_change": 0.0,  // the processor's own increase for this result (GetHealthIncreaseFor), before clamping to 0..1
      "health": 1.0          // HealthProcessor.Health right after it: clamp(health_before + health_change, 0, 1)
    }
  ]
}
```

The fields `pass`, `total_score`, `combo`, `health_before`, `health_change`, `health`, `pass_health`, `score_setup`, `health_setup` and `would_fail` were added after the first version of the file; everything else is unchanged (readers of the old fields keep working). `classic_score` (per judgement and in `final`) and `score_setup.max_basic_judgements` were added later, for the classic score display mode. All numbers are lazer's own, read from its processors in the same run (doubles as the shortest text that reads back exactly). `health_change` is read by calling the health processor's own `GetHealthIncreaseFor` for the result once more (it is idempotent: the combo state only takes minimums), and the oracle stops with an error if `clamp(health_before + health_change)` is not exactly `health`. The oracle also stops if its pass recorder ran before a judgement of the same pass, which would put that judgement's health in the next pass's value. `increase_count` and `increase_sum` come from a second `OsuHealthProcessor` of the oracle's, run over the same map, whose drain rate must equal the real one exactly. Rust readers: parse with serde_json's `float_roundtrip` feature (the default float parser is off by up to 2 ulp, enough to move a slider tail one pass).

## `samples`

Which sounds lazer plays for every hit object and every nested object of the playable beatmap, with the file names lazer asks the skin for. File name `<map>.<mods>.samples.json`; the committed files are made with `NM` because the sounds do not depend on mods (see below). `index` lines up with the `objects` file of the same map. Written by the oracle's `samples` command, read by `crates/osu-core/tests/it/golden_samples.rs`.

```jsonc
{
  "schema": 1,
  "lazer_version": "2026.1203.0",
  "map_md5": "…",
  "format_version": 14,
  "mods": [],
  "minimum_volume": 5,           // DrawableHitObject.MINIMUM_SAMPLE_VOLUME: every sound the drawables own plays at max(volume, this) / 100
  "objects": [
    {
      "index": 0,
      "kind": "circle",          // "circle" | "slider" | "spinner"
      "start_time": 32.0, "end_time": 32.0,
      "plays": "on_hit_at_click", // when `samples` plays (words below)
      "samples": [ /* HitObject.Samples, a list of sample objects */ ],

      // only when kind == "slider"
      "node_samples": [[ /* Slider.NodeSamples: one list per node (head, each repeat, tail) */ ]],
      "tail":    { "plays": "at_slider_end_if_tail_hit", "samples": [ /* Slider.TailSamples */ ] },
      "sliding": { "plays": "loop_while_tracking",       "samples": [ /* HitObject.CreateSlidingSamples() */ ] },
      // Slider.NestedHitObjects in order (the same order as `slider.nested` of the objects file)
      "nested": [ { "kind": "head", "time": 32.0, "plays": "on_hit_at_click", "samples": [ /* nested.Samples */ ] } ],
      // kind: "head" | "tick" | "repeat" | "tail"

      // only when kind == "spinner"
      "spinning":  { "plays": "loop_while_spinning",             "samples": [ /* Spinner.CreateSpinningSamples() */ ] },
      "bonus_max": { "plays": "on_extra_spin_after_bonus_ticks", "samples": [ /* SpinnerBonusMaxSampleInfo(CreateHitSampleInfo()) */ ] },
      // Spinner.NestedHitObjects in order; kind: "tick" | "bonus_tick"
      "nested": [ { "kind": "bonus_tick", "time": 0.0, "plays": "on_spin_completed", "samples": [] } ]
    }
  ]
}
```

A sample object holds every field lazer keeps on `HitSampleInfo` and its legacy subclasses:

```jsonc
{
  "name": "hitnormal",     // hitnormal | hitwhistle | hitfinish | hitclap | slidertick | sliderslide | sliderwhistle | spinnerspin | spinnerbonus | spinnerbonus-max
  "bank": "soft",          // normal | soft | drum; a timing point with an undefined sample set number n gives the digits of n
  "suffix": "2",           // string, or null when the sample has none (a custom sample bank of 2 or more)
  "volume": 70,            // integer, not clamped (a timing point's volume is clamped to 0..100 before it is applied)
  "lookup": ["Gameplay/soft-hitnormal2", "Gameplay/soft-hitnormal", "Gameplay/hitnormal"],   // HitSampleInfo.LookupNames, in order
  "class": "legacy",       // "legacy": LegacyHitSampleInfo; "file": FileHitSampleInfo (a per-object file name); "plain": HitSampleInfo
  "custom_bank": 2,        // LegacyHitSampleInfo.CustomSampleBank; null for "plain"
  "layered": false,        // LegacyHitSampleInfo.IsLayered; null for "plain"
  "bank_specified": true,  // LegacyHitSampleInfo.BankSpecified; null for "plain"
  "editor_auto_bank": true,
  "use_beatmap_samples": true,
  "filename": null         // FileHitSampleInfo.Filename, or null
}
```

`plays` words (STRONG: read in lazer's drawables, not an oracle output; the objects do not hold them). "Hit" means the judgement result is not a miss (a Meh counts).

| word | meaning |
|---|---|
| `on_hit_at_click` | plays once, at the moment the hit is judged (the click), only when the circle or slider head is hit |
| `on_tick_hit` | plays at the tick's own time when it is judged a hit (the slider is tracked then) |
| `on_repeat_hit` | the same for a repeat |
| `at_slider_end_if_tail_hit` | `DrawableSlider` plays these when the slider ends, only if its tail was hit; the tail circle itself has none |
| `loop_while_tracking` | loops from the slider's start time for as long as the slider is tracked |
| `on_spinner_hit_at_end` | plays when the spinner is judged at its end time with a hit result (Great, Ok or Meh) |
| `loop_while_spinning` | loops while the player is spinning, fades out when not; its frequency follows the spin progress |
| `on_spin_completed` | plays when the player completes the full spin that judges this bonus tick, not at the tick's time |
| `on_extra_spin_after_bonus_ticks` | plays on each full spin after every tick has been judged |
| `never_direct` | nothing plays from this entry (a slider's own samples feed the sliding, tick and tail sounds; the tail circle and plain spinner ticks have no sound) |

Mods: for the 16 maps in `reference/maps` and the mod sets HR+DT, EZ+HT and HD, every `samples` list, node list and nested list of a slider is identical to the NM one. PROVEN: the only difference is the number of spinner ticks, which follows OD (SpinsRequired). The committed files are made without mods.

Tests compare every field exactly, lookup names in order; times (`start_time`, `end_time`, `time`, which only line the file up with `objects`) within `1e-6`. The Rust side does not write `plays`.

## `ui-tree`

Files in `reference/golden/ui/` (gitignored). lazer's drawable tree (a UI component or a whole screen) at given times, from the oracle command `ui-tree` (README of the oracle: "ui-tree"), and with `--pixels` one PNG of the real frame per snapshot, drawn by lazer on a real GPU. Spike status: format may still change; not hash-locked.

```jsonc
{ "schema": 1, "lazer_version": "", "target": "results", "size": [1920, 1080], "step_ms": 4,
  "map_md5": "..." /* or null */, "root": "what was hosted", "wall_ms": 0,   // wall_ms varies per run
  "renderer": "Veldrid/Direct3D11", "window": "hidden, client 1920x1080",   // only with --pixels
  "snapshots": [ { "time": 0, "host_time": 0, "gameplay_time": 0 /* player targets only */, "png": "hud.t0.png" /* --pixels only */, "node_count": 0,
      "nodes": [ { /* one drawable per entry, pre-order = draw order */ } ] } ] }
```

`time` is game-clock ms since the target was loaded and settled (the clock is frozen until then), a multiple of `step_ms` (the first step at or after the requested time). `host_time` is not stable between runs: ignore it. `png` (with `--pixels`): the frame of that snapshot, `<json name without .json>.t<requested time>.png` next to the JSON, RGB 8 bit, the window's client size (1920x1080 by default), alpha forced to 255. It is read back from the swap chain in the draw frame that draws exactly the tree that was dumped (the host runs single-threaded, one update frame then one draw frame, and the capture fails the run if an update frame came in between). Everything on screen is in it, not only the dumped subtree (a `hud` dump covers only the HUD, its PNG shows the whole screen). A node:

| Field | Meaning |
|---|---|
| `path` | `"0.3.1"`: index of each ancestor in its parent's draw-ordered child list. The key to compare a node by. |
| `depth`, `type`, `name` | nesting depth, C# class name without generics, `Drawable.Name` (only when set) |
| `load_state`, `present`, `alive`, `always_present` | `present` = lazer's `IsPresent` (alpha > 0 or always present); a node that is not present is not drawn. A node not yet loaded has only `path`, `depth`, `type`, `load_state`. |
| `alpha`, `z` | own `Alpha`, own `Depth` |
| `quad` | `ScreenSpaceDrawQuad` in window pixels, 8 numbers: TL, TR, BR, BL as x,y. This is where the drawable ends up (parents' position, scale, rotation, anchors, padding all applied) |
| `draw_size` | `DrawSize` in the drawable's own units (UI units: 1365.33 x 768 for a 1920x1080 window at UI scale 1) |
| `position`, `size`, `anchor`, `origin`, `scale`, `rotation`, `shear`, `relative_size_axes`, `relative_position_axes`, `fill_mode` | local layout inputs; `scale`, `rotation`, `shear`, `fill_mode` and the two axes are left out at their default |
| `draw_colour` | the colour it draws with (own colour times every parent's, alpha included): `[r,g,b,a]` sRGB 0..1, or `{tl,tr,bl,br}` for a gradient |
| `colour` | own `Colour`, only when not white |
| `blending` | `Source/Destination/RGBEquation` of the blending in force, e.g. `SrcAlpha/OneMinusSrcAlpha/Add` (normal alpha) |
| `masking`, `corner_radius`, `corner_exponent`, `masking_smoothness`, `border_thickness`, `border_colour` | containers that clip (and round) their children |
| `edge_effect` | `{type, radius, roundness, offset, colour, hollow}`: shadow or glow around a container |
| `buffered` | `{blur_sigma, grayscale}` of a `BufferedContainer` (blur, grayscale of everything under it) |
| `hit_object` | on a `DrawableHitObject` (circle, slider, head, tail, repeat, tick, spinner): `{type, start_time, combo_index, index_in_combo, state, result}`: the semantic identity, match by `(type, start_time)` instead of by path |
| `path_radius`, `path_vertices` | on a slider body (`Path`): radius and the flat vertex list `[x0,y0,x1,y1,..]` in the path's own pixels |
| `padding` | `[top, right, bottom, left]`, containers only |
| `text`, `font`, `shadow`, `spacing`, `multiline`, `truncate` | `SpriteText`: the text as shown, `{family, weight, size, italics, fixed_width}` |
| `texture`, `texture_rect` | `Sprite` (also `Box`, `Circle`): `{name, store, width, height, scale_adjust}` and the texture rectangle drawn. `name` is the name the store was asked for (`Gameplay/osu/approachcircle`, a skin file name such as `hitcircle`), `store` is who served it: `resources` (lazer's resource store), `resources/large` (its large-texture store: avatars, backgrounds) or `skin:<skin name>` (`(fallback)` appended when the skin is not the selected one). Both are empty for textures made in code (white pixel, glyph pages, gradients) and for cropped pieces (`Texture.Crop`). Found from the stores' own caches at dump time, see `TextureNames.cs` |

Non-finite floats (an infinite size) are the strings `"inf"`, `"-inf"`, `"nan"`. Floats are exact (widened to double).

The `player` target adds one member to every snapshot (`UiPlayerProbe.cs`; absent in goldens made before 2026-12-05; the `fail` target writes it too since 2026-12-08, and `health` and `failing_layer` are only in goldens made after that): `"player": {"health": 0.0..1.0 /* HealthProcessor.Health */, "failing_layer": {"elapsed_frame_time": ms, "current": health} /* the HUD's FailingLayer, when it exists; its `Clock.ElapsedFrameTime` and `Current`; added 2026-12-08 */, "is_break_time": bool, "break_period": [start, end] | null, "flashlight": {"size": [0, radius], "position": [x, y], "dim": 0.8} /* only with --mods FL */}`. `is_break_time` is `Player.IsBreakTime`, `break_period` the `BreakTracker.CurrentPeriod` (the break shortened by `BREAK_FADE_DURATION`, null outside), the flashlight members are `FlashlightSize.Y` in osu! pixels, `FlashlightPosition` in the flashlight's own space (768 units high at 1080p; multiply by height/768 for window pixels) and `FlashlightDim`.

Two more snapshot members (`ResultsOracle.cs`, added 2026-12-09): the `results` target with `ORACLE_RESULTS_IMPORT=1` or `ORACLE_RESULTS_LOCAL=1` writes `"pp_chart": {"texts": [...], "bars": [...]}` (null until the performance breakdown chart exists; its `OsuSpriteText` texts in tree order and every `Bar.Length`), and the `player-loader` target always writes `"track": {"volume": double, "low_pass": {"cutoff": int, "attached": bool} | null, "high_pass": {"cutoff": int, "attached": bool} | null}` (`PlayerLoader`'s `volumeAdjustment` value and both audio filters, by reflection; null once lazer removed the filter). Goldens made before 2026-12-09 have neither.

Run-to-run identity (PROVEN, 3 fresh runs of the same command, 2026-12-05, `python -I tools/ui-compare/ui_compare.py dirs`): with `--pixels` all of `hud` (argon), `pause`, `results`, `player` (classic and argon, with and without a spinner), `fail`, `player-loader`, `main-menu`, `main-menu-top` give the same JSON (exact floats, all fields except `wall_ms` and `host_time`) and the same PNG bytes in every snapshot. `song-select`: same tree except the alpha of the beat-synced `PulsatingBox` (0.40183 against 0.40102, a one-frame, 4 ms, difference in when its beat started) and PNGs that differ by at most 1/255 in about 5000 pixels of the carousel panels.

What had to be pinned to get there (each was found by a diff between two runs): the date of every made-up score and replay (`Played on` text of the replay overlay, results screen) is fixed to 2026-12-04 12:00 UTC; `osu.Framework.Utils.RNG` (argon judgement particles, skip button and menu triangles) is reseeded with a fixed seed (`ORACLE_NO_SEED=1` turns it off); lazer's `CursorTrail` fades with a real-time stopwatch clock of its own, which is replaced by the host's step clock (the trail is not a node: only the pixels showed it); screens are pushed 5 frames after the game finished loading (a screen loaded earlier asked for `RulesetConfigCache` before it had its configs: seen only with the GPU host); the track of the map in `song-select` is a stepped track. `main-menu` runs with a dummy API object, so no news banner or tip is fetched from the internet.

### PNG frames, window and renderer

`--pixels` uses osu-framework's own SDL3 window with the Veldrid renderer pinned to Direct3D11 (`--renderer vulkan|gl` possible, not used for goldens: pixels differ between backends), execution mode single-thread, frame limiter off, no input handlers, no sound device, the same stepped game clock as the headless host. `--window hidden` (default) creates the window hidden, lets the framework show it after its first drawn frame and hides it again at once: the window is visible for one frame (measured: at most one 20 ms sample, `tools/ui-compare/window-probe.ps1`) and then hidden for the rest of the run while it still renders, swaps and reads back normally. `--window visible` keeps it up. The client area is exactly `--size` (the window with its border is 1936x1119 at -8,-31 for 1920x1080 on the dev PC). Pixels are from the GPU of the machine they were made on: golden PNGs are only comparable with PNGs made on the same GPU and driver (LEAD: other GPUs may differ in the last bit of anti-aliased edges).

### Events: scripted input and the trace (`--script`, `--trace`)

Files in `reference/golden/ui/events/` (gitignored), made by `tools/ui-compare/capture-events.sh`. `ui-tree --script <input.json>` (or `--trace` alone) drives a target with timestamped input and adds an ordered event trace to the dump. Fixtures (scripts in `tools/lazer-oracle/scripts/`): `pause-events` (target `pause-menu`: hover Continue, Retry, Quit with the mouse, Up/Down selection, click Continue), `main-menu-events` (click the logo, hover the buttons, Escape back, a hold of Escape let go after 100 ms), `main-menu-quit` (a full hold of Escape: the quit is started), `song-select-events` (wheel and Down/Up/Right/Left in the carousel, click a set, Enter pushes `PlayerLoader`). `song-select-drag` (drag the carousel with the left mouse button: the content follows, a release while moving flicks on, `drag_start` is taken by the `ScrollContainer`, no `click`; right mouse over a set panel does nothing, right mouse elsewhere scrolls to the pointer; two fresh runs identical, trees and PNGs; `crates/osu-lazer/tests/it/song_select_drag.rs` compares the panels' places). Key bindings are lazer's defaults (the oracle's temp realm is fresh).

**Input script** (`--script file.json`): `{ "schema": 1, "events": [ {...}, ... ] }`, `//` comments and trailing commas allowed, `note` is free text. Every event has `t` (ms of game time since the target was loaded, the same clock as `time` of the snapshots; an event is injected in the first update frame at or after `t`) and `type`:

| `type` | Fields | What is injected |
|---|---|---|
| `move` | `x`,`y` (window pixels) or `to` (C# class name, matched through base classes; the `nth` (default 0) loaded, alive, visible one, searched under the dumped root first, then in the whole game) with optional `offset: [dx,dy]` from its centre | absolute mouse position |
| `mouse_down`, `mouse_up`, `click` | `button`: `left` (default), `right`, `middle`, `button1`, `button2` | a button press, release, or both in the same frame |
| `key_down`, `key_up`, `key` | `key`: an `osuTK.Input.Key` name (`Escape`, `Enter`, `Down`, `A`, `ControlLeft`, ...) | `key` is down and up in the same frame |
| `scroll` | `dx`, `dy` (notches), `precise` | wheel |
| `text` | `text` | text typed into the focused text box |

An unknown type, key or button, a `to` that finds nothing, or an event not injected by the end of the run, fails the run. The events go through the real input path of osu-framework: a handler in the root `UserInputManager` (`InputHandler.PendingInputs`), so hover, focus, key bindings, `HoverSounds` and drag all run as lazer runs them; the host pretends the window is active and the cursor inside it. PROVEN (the traces below).

**Trace**: top-level `trace_version: 1`, `input_script` (file name), `script` (the script's events, as read), `trace` (array). Entries are in the order lazer produced them; every one has `t` (game ms, as `time` of the snapshots, step resolution 4 ms) and `kind`:

| `kind` | Fields | Meaning |
|---|---|---|
| `input` | `input` (`move`,`click`,`key`,`scroll`,...), `x`,`y` / `key` / `button` / `dx`,`dy` / `text`, `script_t` | an injected input, with the scripted time |
| `event` | `event` (`hover`, `hover_lost`, `mouse_down`, `mouse_up`, `click`, `double_click`, `drag_start`, `drag_end`, `scroll`, `key_down`, `key_up`, `focus`, `focus_lost`), `drawable`, `pos`, `button`, `key`, `repeat`, `delta`, `precise`, `handled` | a UI event delivered to a drawable by `Drawable.TriggerEvent`. Kept when it was handled or when the drawable is in the dumped tree (framework-container noise is dropped). `HoverSounds` and `Button` hovers are here. |
| `action` | `container` (`GlobalAction` or `OsuAction`), `action`, `phase` (`pressed`, `released`), `repeat`, `handled_by` (pressed only) | a key binding as lazer resolved it, and which drawable took the press |
| `sample` | `name` (the lookup, e.g. `UI/button-hover`), `store` (`resources`, `skin:<name>/<field>`, `other#n`), `volume`, `balance`, `frequency`, `looping`, `global_volume` | one `SampleChannel.Play`: `volume`, `balance`, `frequency` are the aggregate adjustments of the sample at that moment (the bindable values with their parents' multipliers), `global_volume` the audio manager's samples volume |
| `screen` | `change` (`push`, `entered`, `exit`), `screen`, `from` / `to` | `ScreenStack` push (synchronous), the pushed screen finishing its load, exit |
| `overlay` | `state` (`visible`, `hidden`), `drawable` | a `VisibilityContainer` (overlays: pause, results, fail, song-select wedges) changing `State` |
| `state` | `name`, `value`, `drawable` | `beatmap` (the working beatmap changed), `button_system` (main menu state) |
| `probe` | `name`, `value`, `drawable` | a value sampled when it changes: `selected_button` (index of the selected pause button, -1 none), `gameplay_paused` (1 while the gameplay clock is stopped), `hold_progress` (the hold-to-quit overlay's progress 0..1, every change) |

A drawable identity is `{type, name?, path?, ancestors: [up to 3 class names, nearest first]}`; `path` is relative to the dump root as in the snapshots (absent for drawables outside the dumped tree).

What is pinned so two fresh runs give the same trace: the clock is frozen while a pushed screen loads (its async load runs in wall time); the beatmap clock's real-time stopwatch (`InterpolatingFramedClock`: carousel panels, caret, logo beats read it) is replaced by the host's step clock; every beatmap's track is a stepped track (`WorkingBeatmap.LoadTrack`); the mouse is "in the window". Hooks are read-only Harmony patches (`Lib.Harmony 2.4.3`) on `SampleChannel.Play`, `Drawable.TriggerEvent`, `KeyBindingContainer.PropagatePressed/Released` and `VisibilityContainer`; a hook that fails stops the run.

Labels. PROVEN (two fresh runs of every fixture, `ui_compare.py dirs`: trace, all tree fields and every PNG byte identical; `song-select-events` three runs): the traces and trees repeat. PROVEN: the planted errors in "Comparing" are caught. STRONG (read in the source, not compared to another run of lazer): the trace covers every sample, because every lazer sample plays through `SampleChannel.Play`. LEAD: `song-select` content that loads asynchronously after a beatmap change (the details wedge animates in when its async load finishes, in wall time) is not repeatable in the first 150 to 500 ms after the change (seen at 148 ms and at 152 ms: `quad` of a `ShearAligningWrapper` off by 0.25 px); the snapshot times of `song-select-events` are at least 650 ms after any change. The trace itself is not affected (it repeated in every run). Defect of the older `pause` target: its `PauseOverlay` is never shown (the autoplay replay refuses `Player.Pause()`, `pause.json` has the overlay at alpha 0); use `pause-menu`, a live `TestPlayer`.

### `results-graph` (`results-graph/graph.json`)

Made by the oracle target `results-graph` (`UiTreeCommand.cs`): lazer's `HitEventTimingDistributionGraph` alone (800x150 at 100,100) over `catmull.osu`'s synthetic hit events (the `--hit-events` set), at 1920x1080, snapshots at 0, 100, 200, 300, 400 and 1000 ms (step 4 ms; capture script `crates/osu-lazer/check/capture_results_graph.sh`). The target keeps its own `ready` (`Loaded && settled`): the bars are created by a scheduled task after the graph loads, and their 300 ms OutQuint fill-in (`Bar.LoadComplete`'s scheduled `updateMetrics`) grows on the stepped clock, so the growth itself is compared - in the full results screen it starts when the panel's async content lands (wall time) and only the settled heights repeat. Two fresh runs are identical apart from `wall_ms`/`host_time` (`same_dump.py`). Test: `crates/osu-lazer/tests/it/results_graph.rs` (the whole graph subtree at every snapshot, nothing cut). The `player`/`hud` targets also honour `ORACLE_HIDE_REPLAY_OVERLAY=1` (the `ReplayOverlay` kept present at alpha 0), used by the classic-skin `hud-only` capture so its pixel compare can include the mod display region the overlay's scrolling message crosses.

### `fps-counter` (`ui/fps-counter/fps-counter.json`)

Made by the oracle command `fps-counter` (`tools/lazer-oracle/FpsCounterCommand.cs`, the `fps-counter` target of `UiTreeCommand.cs`): lazer's `FPSCounter` (`OsuSetting.ShowFpsDisplay` on, anchored BottomRight with margin 5 as `OsuGame` places it) with `FPSCounterTooltip` above it, at 1920x1080, snapshots at 0, 1000 and 3000 ms (step 4 ms). Two fresh runs agree on every field except the run-varying ones: the two counter texts (`26 ms`, `64 fps` in the kept run) and the colours and widths they make (the counter's `quad`/`size`, its background's and texts' `draw_colour`, the main content's `alpha` between 0.7 and 1), and the tooltip's number fragments under `0.1.2` — all read the host threads' real clocks, which the stepped host does not drive. The thread names (`Input`, `Audio`, `Update`, `Draw`) and every other node's fields repeat. Test: `crates/osu-lazer/tests/it/fps_counter.rs` (feeds the counter the kept run's numbers and compares the tree, including those texts).

## Comparing

`tools/ui-compare/ui_compare.py` (run `python -I`, Pillow and numpy):

| Command | What it does |
|---|---|
| `tree A.json B.json` | layout and state check per snapshot. Nodes are matched by hit-object identity (`class/hit object type@start time`, with the path inside the object) or else by path. Compares, within the contract's tolerances: `quad`, `texture_rect`, `path_vertices` (0.5 px at 1920 wide, scaled with the width), `alpha` and `draw_colour`/`colour`/`border_colour` (1/255), exact `text`, `font`, `shadow`, `masking` and its `corner_radius` / `border_thickness` / `corner_exponent` (the clip), `blending`, `present`, `load_state`, texture size, name and store, `hit_object.state/result`, class name (`--ignore-type` when comparing another implementation), the paint order of the present nodes, and nodes only on one side. `--local` adds position, size, scale, padding, draw size. Not-present nodes are only checked for presence. |
| `png A.png B.png [--dump A.json --snap N] [--region NAME=SPEC ...] [--auto-depth D]` | pixel check by named region: the whole frame, regions given as `x0,y0,x1,y1` or `@path:`/`@type:`/`@name:` (bounding box of that node's quad in the dump), and with `--auto-depth D` every present node up to depth D larger than 2500 px2. Per region: mean abs difference over RGB (fails above 2/255) and the edge-tolerant maximum: a pixel's difference is the smaller of its difference to the other image's 3x3 neighbourhood, taken both ways, so a difference that a 1 px shift explains does not count; fails above 8/255 (`--pixel-tol`). |
| `pair A.json B.json` | both for every snapshot (PNG names from the dumps, regions from A) |
| `dirs FOLDER_A FOLDER_B` | one line per target for two capture folders: tree identity (with `--local` fields), exact PNG identity, and for event dumps the trace (all tolerances 0) |
| `trace A.json B.json [--kinds input,event,sample,action,screen,overlay,probe,state] [--time-tol 1] [--unit-tol 1e-6] [--freq-tol 1e-6] [--value-tol 1e-6] [--ignore-path]` | event-trace check (see "Events"). Entries are aligned with a sequence diff on everything that must match exactly (kind, drawable identity, sample name, store, looping, action, phase, screen, state text, ...), so a dropped, extra or reordered entry is named; aligned entries are compared on `t` and `script_t` (`--time-tol` ms), `x`,`y`,`pos` (0.5 px), `volume`,`balance`,`global_volume` (`--unit-tol`), `frequency` (`--freq-tol`: raise it where the pitch is random), probe `value` (`--value-tol`). `--ignore-path` drops drawable paths and ancestors (comparing with another implementation); `--kinds` limits the check to some kinds. |

Exit code 0 pass, 1 fail. `tools/ui-compare/capture-all.sh <folder>` makes the standard set of dumps and PNGs; `tools/ui-compare/prove.sh <run1 dump> <snapshot> <run2 dump> <work folder>` plants a 2 px move, a changed glyph, an alpha change of 0.05 and a moved clip in a copy of a real dump and PNG (`plant.py`) and checks that each fails and that the untouched pair of two fresh runs passes.

Event traces: `tools/ui-compare/capture-events.sh <folder>` makes the four event fixtures; `tools/ui-compare/prove-trace.sh <run1 dump> <run2 dump> <work folder>` plants errors in a copy of the second run's trace (`plant_trace.py`: dropped sample, swapped order, 5 ms shift, wrong volume, extra sample, wrong action, wrong drawable, wrong probe value) and checks that each fails against the first run, and that the untouched pair and a 0.5 ms shift pass.

Tests (rule golden files) compare integers and strings exactly, times within `1e-6` ms, and positions and sizes within `1e-3` osu! pixels. A test prints the largest difference it saw. Widening a tolerance is a proposal to the orchestrator, with the measured difference.

## perf (`<map>.perf.json`)

Oracle command `perf <map.osu>`: lazer's `OsuPerformanceCalculator` on made-up scores. `cases[]`: `name` (`<mods>.<shape>`), `mods`, the score (`accuracy`, `max_combo`, `great`, `ok`, `meh`, `miss`, `slider_tail_hit`, `large_tick_miss`), `performance` and `perfect` (the perfect play of the same mods): `aim`, `speed`, `accuracy`, `flashlight`, `reading`, `effective_miss_count`, `combo_based_estimated_miss_count`, `aim_estimated_slider_breaks`, `speed_estimated_slider_breaks`, `speed_deviation` (null without a successful hit), `total`.

## pp-mods (`pp-mods/<map>.pp-mods.json`)

Oracle command `pp-mods <map.osu>`: lazer's difficulty and performance calculators for every osu!standard mod, alone and combined (`PpModsCommand.CASES`, 167 mod sets: every mod of lazer's osu! ruleset, Fun and System mods included, so the files show which ones change nothing; Relax, Autopilot, Touch Device, Magnetised, Deflate, Blinds, Traceable, the map mods and the rate mods in combinations). `cases[]`: `name` (the mod set, tokens joined by `+`, settings after `:` as the oracle takes them), `mods` (`acronym` and the `settings` that differ from the defaults, as `APIMod` writes them), `clock_rate`, the difficulty attributes as in `stars` (`star_rating`, `max_combo`, `aim`, `speed`, `flashlight` (null without Flashlight), `reading`, `slider_factor`, the counts), `perfect` (the performance of the perfect play, as in `perf`) and `scores[]` (shapes `perfect`, `few_misses`, `messy`: `accuracy`, `max_combo`, `great`, `ok`, `meh`, `miss`, `slider_tail_hit`, `large_tick_miss`, `performance`). Random and Target Practice carry a seed. Written by `make-golden.ps1 -Stage pp-mods` into `golden/pp-mods/` (git ignores golden folders). Test: `crates/osu-pp/tests/pp_mods_golden.rs` (difficulty within 1e-12, performance within 1e-9, relative).

## pp-state (`<map>.pp-state.json`)

Oracle command `pp-state <map.osu>`: what lazer's pp counter shows. For 15 mod sets (Classic ones among them) and the first N objects of the map (N = 1, 3, 10%, 50%, 100%), the difficulty attributes after N objects (`DifficultyCalculator.CalculateTimed`, as `PerformancePointsCounter` reads them) and `OsuPerformanceCalculator` on made-up scores of those N objects (shapes `perfect`, `fc_oks`, `late_break`, `few_misses`, `messy`; a new calculator per score). Classic sets also get scores with a `legacy_total_score` (made up around the score a play would have at its max combo, so the legacy score miss calculator takes each of its branches). `cases[]`: `name` (`<mods>.<N>.<shape>[.legacy<score>]`), `mods` (acronyms), `objects` (N), the score (`accuracy`, `max_combo`, `great`, `ok`, `meh`, `miss`, `slider_tail_hit`, `large_tick_miss`, `legacy_total_score` or null), `difficulty` (the attributes after N objects: `star_rating`, `max_combo`, the object counts, the skill ratings and counts, `slider_factor`, the top weighted slider factors, `nested_score_per_object`, `legacy_score_base_multiplier`, `maximum_legacy_combo_score`; `flashlight_difficulty` null without Flashlight) and `performance` (as in `perf`, plus `score_based_estimated_miss_count`, null unless the legacy score miss calculator ran). A number JSON cannot hold is written as the text `NaN`, `Infinity` or `-Infinity`.

## results-heatmap (`<map>.results-heatmap.json`)

Made by `tools/lazer-oracle/scripts/make-results-heatmap-golden.py` from `ui-tree results --hit-events`: `points[]` (the heatmap points somebody hit: `row`, `column`, `type`, `alpha`, `colour`) and `chart_texts` (the breakdown chart's texts).

## string-compare (`string-compare/string-compare.json`)

Oracle command `string-compare <strings.txt>`: the sign of `Comparer<string>.Default.Compare` (the tie-break of song select's groups, `BeatmapCarouselFilterGrouping`: `.ThenBy(g => g.Group.Title.ToString())`) for every pair of the lines of `string-compare/strings.txt` (397 strings: hand-made cases of accents, symbols, digits, kana, CJK, full width and mixed case, and the titles, artists, creators and sources of the maps in `reference/maps` and of lazer's test resources; made by `tools/lazer-oracle/make_string_list.py`, never from the player's library). Fields: `culture` (the system culture the framework gives the thread, `en-US` here), `globalization_invariant_mode` (`false`: the oracle's own runtimeconfig turns globalization off, which would make every culture compare ordinal; the stage runs it with a copy that leaves it on), `compare_info_version`, `strings[]`, `matrix[i]` (a string of one character per string j: `-`, `0` or `1`, the sign of the comparison of string i against string j) and `matrix_invariant` (the same on `CultureInfo.InvariantCulture`; identical to `matrix` on en-US). Written by `make-golden.ps1 -Stage string-compare`. The result depends on the PC's ICU, so make it again on another machine before trusting it there. Test: `crates/osu-lazer/tests/it/grouping_collation.rs` (every pair).

## settings-a (`settings-a/settings-a.json`)

Oracle command `settings-a -o <out.json>` (`tools/lazer-oracle/SettingsACommand.cs`): the first half of the Settings overlay rows from lazer's own config managers over an empty temp storage (every value is the `InitialiseDefaults` default). `settings[]`: one line per control — `id` (osu-rs's settings-model key), `lazer` (the config lookup, or `MouseHandler.UseRelativeMode` / `MouseHandler.Sensitivity`), `caption` (the section's label), `control` (`checkbox`, `slider`, `dropdown` or `size`), `default` (bool, number, enum name or `[width, height]`), for a slider `number_kind` (`float` or `double`, with the float widened to double), `min`, `max` and `precision`, and for a dropdown `options[]` (`value` enum name, `text` the dropdown's item text). `hw_video`'s `default` is the VideoPlayback check box (on unless the decoder default is `None`, also written as `decoder_default`). Test: `crates/osu-app/tests/it/settings_oracle_a.rs`.

`cursor_sensitivity` records the real framework mouse and pen input classes. `trajectories[].steps[]` gives the unscaled `raw_delta_x/y`, scaled `input_delta_x/y`, and cursor `pos_x/y` at 1.00×, 1.01× and 2.00×. `absolute` and `pen_absolute` record absolute positions. `bindable`, `precision_probes` and `live_change` show the live setting and its quantization.

`window_exit_reentry` records the real mouse handler initialized against a fake window of the given `width` and `height`. Each step records the window's relative mode, applied inputs, cursor position, and host-cursor handoffs as `warp_x/y`. It exercises leaving and re-entering the window and the live High precision toggle. SDL event delivery and Windows cursor warping are simulated by the fake window.

## converted-filter (`converted-filter/converted-filter.json`)

Oracle command `converted-filter <maps folder> -o <out.json>` (`tools/lazer-oracle/ConvertedBeatmapsCommand.cs`): lazer's real `BeatmapCarouselFilterMatching.CheckCriteriaMatch` with only `Ruleset` and `AllowConvertedBeatmaps` set, over every `.osu` in the folder (decoded by lazer's `Decoder`; `entries[]` header: `id`, `kind` (`file`/`synthetic`), `ruleset`, `online_id`, `difficulty_name`, `md5`) plus synthetic taiko/catch/mania entries. `cases[]`: `selected_ruleset`, `selected_online_id`, `allow_converted_beatmaps`, `visible[]` (entry ids in entry order; two fresh runs byte-identical). Test: `crates/osu-lazer/tests/it/converted_filter_oracle.rs`.

## win-key-blocker (`win-key-blocker/win-key-blocker.json`)

Oracle command `win-key-blocker -o <out.json>` (`tools/lazer-oracle/WinKeyBlockerCommand.cs`): lazer's real `GameplayWinKeyBlocker.updateBlocking`, compiled verbatim from the pinned upstream source (the `osu.Desktop` exe assembly is not in the `ppy.osu.Game` NuGet), wired by its private `load` over a stub `ILocalUserPlayInfo`, a real `OsuConfigManager` bindable and a headless host's `IsActive`, with the `WindowsKey` hook stubbed to a recorder and the input scheduler pumped by hand. `steps[]`: `label`, `playing_state`, `in_gameplay`, `in_break`, `window_active`, `disable_win_key_setting`, `last_action` (`disable`/`enable`), `blocked`, `pumped`, `disable_calls_total`, `enable_calls_total` (two fresh runs byte-identical). Test: `crates/osu-app/tests/it/win_key_oracle.rs`.

## high-precision-mouse (`high-precision-mouse/high-precision-mouse.json`)

Oracle command `high-precision-mouse -o <out.json>` (`tools/lazer-oracle/HighPrecisionMouseCommand.cs`): the real framework `MouseHandler` initialised on a fake ISDLWindow (800x600, active, cursor Hidden), drained inputs applied to a real `InputState`. `steps[]`: `action`, `sensitivity`, `use_relative_mode`, `window_relative_mouse_mode`, `window_mouse_auto_capture`, `raw_delta_x/y` (relative steps), `inputs[]` (`kind`, `input_x/y` or `input_delta_x/y`, `event_raised`), `host_cursor_warps_since_previous_step[]` (`warp_x/y`), `pos_x/y` (two fresh runs byte-identical). UserInputManager's confinement clamp is not exercised. Test: `crates/osu-app/tests/it/high_precision_mouse_oracle.rs`.

## language-strings (`language-strings/language-strings.json`, `settings-de-panel.json`)

Oracle commands `language-strings --keys <keys.txt> -o <out.json>` and `language-panel <culture> -o <out.json>` (`tools/lazer-oracle/LanguageStringsCommand.cs`). `language-strings.json` (two byte-identical runs): for every lookup of `tools/lazer-oracle/scripts/language-keys.txt` (`lookup<TAB>english fallback`, made by `scripts/make_language_keys.py` from lazer's `*Strings.cs` files for the settings panel's and song select's namespaces), lazers translated string in every `Language` enum value. Fields: `lazer_version`, `method` (`store` when run with globalization on, where lazers `ResourceManagerLocalisationStore` answers directly; `satellite` in the oracle's normal invariant-globalization build, where the same lookup is read from the ppy.osu.Game.Resources satellite assemblies' manifest resources, the files the store probes), `default_language` / `default_index` (lazers `Bindable<Language>()` default, `en`/0), `languages[]` (`index`, enum `code`, culture code, dropdown `description`, in enum order) and `strings[]` (`lookup`, `english` fallback, `values` by culture code, `null` where lazer has no translation: the caller falls back to the English text per string, and the `en` values are always `null`). `settings-de-panel.json` (two runs identical apart from `wall_ms`/`host_time`): `ui-tree settings --only-present --times 3000 --size 1920x1080` with the thread culture de-DE (`language-panel de`, globalization on, the `de` satellite next to `osu.Game.Resources.dll`); in this capture lazers form captions, slider labels and header draw German while its section/subsection headers and `SettingsButtonV2` texts still draw English (they bound before the culture landed) and its language dropdown is the disabled bindable fixed at English. The Rust table `crates/osu-lazer/src/lang_data.rs` is generated from `language-strings.json` by `scripts/make_language_data.py` (where lookups sharing one English text translate differently in a language, that language's slot is empty and keeps English; `{0}` format strings are left out and keep English). Test: `crates/osu-lazer/tests/it/language_de.rs`.

## positional-balance (`positional-balance/positional-balance.json`)

Oracle command `positional-balance -o <out.json>` (`tools/lazer-oracle/PositionalBalanceCommand.cs`): `DrawableHitObject.CalculateSamplePlaybackBalance` at `OsuSetting.PositionalHitsoundsLevel` 0, 0.2, 0.7 and 1 (floats) over playback positions 0..1 (floats widened to double): `cases[]` (`level`, `position`, `balance`; two fresh runs byte-identical). Test: `crates/osu-app/tests/it/positional_balance.rs` (`playback_balance(level, position * 512)` compared per case). The menu-cursor goldens with `CursorRotation` off and `MenuCursorSize` 0.5 are `ui/menu-cursor/rotation-off.json` and `ui/menu-cursor/size-05.json` (oracle `ui-tree menu-cursor` with `ORACLE_CURSOR_ROTATION=off` / `ORACLE_MENU_CURSOR_SIZE=0.5`, see `MainMenuCursorTarget.cs`); test: `crates/osu-app/tests/it/main_menu_oracle_cursor.rs`.

## maintenance (`maintenance/maintenance.json`)

Oracle command `maintenance <mapA.osu> <mapB.osu> -o <out.json>` (`tools/lazer-oracle/MaintenanceCommand.cs`, two fresh runs byte-identical): lazers `OsuGameBase` in a headless host over a scratch realm, seeded with a fixed set - set A imported from mapA with two dummy video files (`a-first.mp4`, `b-second.mp4`), set B from mapB, one skin imported from an `.osk` named after its `skin.ini` Name ("Oracle Skin"), two scores on set A's difficulty (dates 2024-01-02T03:04:05Z and +1 day, totals 1234567 and 987654), collections "Fav" (set A's md5) and "Practice" (empty, fixed GUIDs ...001/...002), mod presets "HR farm" ([HR]) and "HD play" ([HD, DT]), set B's difficulty hidden, per-beatmap offsets 12.5 (A) and -3 (B). It then runs, in order: `BeatmapManager.RestoreAll`, `DeleteAllVideos`, `ResetAllOffsets`, `Delete`, `DeleteAllVideos`, `UndeleteAll`, `DeleteAllVideos`, `CollectionsSettings.deleteAllCollections` (void; invoked by reflection), `ModPresetSettings.deleteAllModPresets` twice, `undeleteModPresets` twice, `SkinManager.Delete`, `ScoreManager.Delete`. Fields: `maps` (the two md5s), `dialog_bodies` (every `DeleteConfirmationContentStrings` value, lazers `MassDeleteConfirmationDialog` text) and `steps[]`, one per action (`seed` first, no action): `action`, `count` (items that changed, from the realm state before/after), `lazer_notification` (the notification text lazers posted through the managers' `PostNotification`, or `null` - RestoreAll posts none; for collections/presets, whose text goes through the notification overlay this host does not provide, lazers own `MaintenanceSettingsStrings` value for the result) and `state`, the seeded items only: `sets_visible[]` (`key` "a"/"b", `difficulties[]` (`md5`, `hidden`, `offset_ms`), `videos[]` file names still in the set), `sets_pending[]` (keys), `skins_visible`/`skins_pending` (names), `scores_visible`/`scores_pending` (ids `<difficulty md5>:<date ms>:<total score>`), `collections[]` (`name`, `md5s`), `presets_visible`/`presets_pending[]` (`name`, `mods` acronyms). Test: `crates/osu-app/tests/it/maintenance_oracle.rs` builds the same fixed set as osu-rs's own files, runs the shipped maintenance functions in the same order and compares `count` and `state` exactly (numbers as exact f64, no tolerance) after every shipped action, and the dialog bodies' first line. Deliberate divergences the test asserts instead of matching: notification texts carry osu-rs's own-data scope wording/counts where lazers has none (the golden keeps lazers texts), the hidden-restore count (osu-rs's own sets have no hidden marker; the state after matches), and `delete_skins`/`delete_scores`, which osu-rs ships disabled (user decision 2026-12-09): the golden records lazer soft-deleting them, the test asserts `run_delete` refuses both and changes nothing.

## break-fail-audio (`break-fail/break-fail-audio.json`)

Oracle command `break-fail-audio <map.osu> -o <out.json>` (`tools/lazer-oracle/BreakFailAudioCommand.cs`): what lazer does to the sound when a play fails, pauses and is held to retry, with no host and no wall time. Header: `duration_ms` (`FailAnimationContainer.duration`), `track_freq_initial` and `fail_volume` (its `trackFreq`/`volumeAdjustment` bindables, read from a constructed container), `filter_q` (an `AudioFilter`'s `fQ`, a float widened to double), `lowpass_initial`/`highpass_initial` (`AudioFilter.getInitialCutoff`), `lowpass_target`/`highpass_target` (300, the cutoffs `FailAnimationContainer.Start` asks for), `max_lowpass_cutoff`, `transition_ms` (`GameplayMenuOverlay.TRANSITION_DURATION`), `hold_delay_default_ms` (`OsuSetting.UIHoldActivationDelay` over a temp storage), `dangerous_hold_ms`, `release_hold_ms` (200, `AbortConfirm`'s delay), `fadeout_delay_ms`, `final_fill_alpha` (`HoldToConfirmOverlay`'s, from a constructed `HotkeyRetryOverlay`), `released_at_ms`, `progress_at_release` and `repress_level`. `probes[]` (`name`, `t`, `value`): `fail_frequency` (1 to 0 linear over the duration), `fail_lowpass_cutoff` (OutCubic to 300 over the duration), held at their end values past it; `pause_loop_volume_in`/`pause_loop_volume_out` (InQuint in / OutQuad out over the transition, from and to 1); `retry_progress` (Out over the hold delay), `retry_progress_after_release` (the level at a release halfway through the delay, held `release_hold_ms`, then draining InSine over `fadeout_delay_ms`), `retry_audio_volume_after_release` (`1 - progress * final_fill_alpha`) and `retry_progress_repress` (from the mid-drain level, Out over the rest of the delay). Every value is lazer's own `Interpolation.ValueAt` evaluated with the transforms' easings and spans. The sample names and play times are in the hosted traces (`ui/events/esc-fail.json`, `ui/events/esc-pause.json`), not here. Test: `crates/osu-app/tests/it/break_fail_oracle_audio.rs`.

