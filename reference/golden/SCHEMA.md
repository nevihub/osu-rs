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
  "final": { "combo": 0, "max_combo": 0, "accuracy": 1.0, "total_score": 0 },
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
    "maximum_combo": 0                      // MaximumCombo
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
      "combo": 0,            // ScoreProcessor.Combo right after it
      "health_before": 1.0,  // HealthProcessor.Health just before it (after that pass's drain)
      "health_change": 0.0,  // the processor's own increase for this result (GetHealthIncreaseFor), before clamping to 0..1
      "health": 1.0          // HealthProcessor.Health right after it: clamp(health_before + health_change, 0, 1)
    }
  ]
}
```

The fields `pass`, `total_score`, `combo`, `health_before`, `health_change`, `health`, `pass_health`, `score_setup`, `health_setup` and `would_fail` were added after the first version of the file; everything else is unchanged (readers of the old fields keep working). All numbers are lazer's own, read from its processors in the same run (doubles as the shortest text that reads back exactly). `health_change` is read by calling the health processor's own `GetHealthIncreaseFor` for the result once more (it is idempotent: the combo state only takes minimums), and the oracle stops with an error if `clamp(health_before + health_change)` is not exactly `health`. The oracle also stops if its pass recorder ran before a judgement of the same pass, which would put that judgement's health in the next pass's value. `increase_count` and `increase_sum` come from a second `OsuHealthProcessor` of the oracle's, run over the same map, whose drain rate must equal the real one exactly. Rust readers: parse with serde_json's `float_roundtrip` feature (the default float parser is off by up to 2 ulp, enough to move a slider tail one pass).

## `samples`

Which sounds lazer plays for every hit object and every nested object of the playable beatmap, with the file names lazer asks the skin for. File name `<map>.<mods>.samples.json`; the committed files are made with `NM` because the sounds do not depend on mods (see below). `index` lines up with the `objects` file of the same map. Written by the oracle's `samples` command, read by `crates/osu-core/tests/golden_samples.rs`.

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

Files in `reference/golden/ui/`. lazer's drawable tree (a UI component or a whole screen) at given times, from the oracle command `ui-tree` (README of the oracle: "ui-tree"). Spike status: format may still change; not hash-locked.

```jsonc
{ "schema": 1, "lazer_version": "", "target": "results", "size": [1920, 1080], "step_ms": 4,
  "map_md5": "..." /* or null */, "root": "what was hosted", "wall_ms": 0,   // wall_ms varies per run
  "snapshots": [ { "time": 0, "host_time": 0, "gameplay_time": 0 /* player targets only */, "node_count": 0,
      "nodes": [ { /* one drawable per entry, pre-order = draw order */ } ] } ] }
```

`time` is game-clock ms since the target was loaded and settled (the clock is frozen until then), a multiple of `step_ms` (the first step at or after the requested time). `host_time` is not stable between runs: ignore it. A node:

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
| `texture`, `texture_rect` | `Sprite` (also `Box`, `Circle`): `{name, width, height, scale_adjust}` (the name is empty for the white pixel and for atlas pieces without an asset name) and the texture rectangle drawn |

Non-finite floats (an infinite size) are the strings `"inf"`, `"-inf"`, `"nan"`. Floats are exact (widened to double).

Stable between runs (PROVEN, two fresh runs per target, diffed field by field): bit for bit for `argon-accuracy`, `hud`, `results`, `player-loader`, `pause` and the whole playfield of `player` with the classic skin; with the Argon skin the only differences are the wall-clock "Played on" text of the replay overlay and the layout widths that follow it; `song-select` differs in a few alpha values of beat-synced carets (they follow the real audio track). `texture.name` is always empty: osu-framework never sets `Texture.AssetName`, so the skin lookup name is not in the dump (width and height are); match sprites by owner type, `hit_object` and texture size.

## Comparing

Tests compare integers and strings exactly, times within `1e-6` ms, and positions and sizes within `1e-3` osu! pixels. A test prints the largest difference it saw. Widening a tolerance is a proposal to the orchestrator, with the measured difference.
