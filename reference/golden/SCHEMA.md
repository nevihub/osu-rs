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
  // every judgement lazer raised, in the order lazer raised it
  "judgements": [
    {
      "index": 0,            // index of the top-level object in the `objects` file
      "nested": null,        // null (the object itself) | "head" | "tick" | "repeat" | "tail" | "spinner_tick"
      "time": 6000.0,        // the judged object's own time
      "time_offset": 0.0,    // lazer's TimeOffset: how early (negative) or late the hit was
      "result": "Great",     // lazer HitResult name
      "max_result": "Great"
    }
  ]
}
```

## Comparing

Tests compare integers and strings exactly, times within `1e-6` ms, and positions and sizes within `1e-3` osu! pixels. A test prints the largest difference it saw. Widening a tolerance is a proposal to the orchestrator, with the measured difference.
