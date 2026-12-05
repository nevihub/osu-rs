# Gameplay: how our playfield differs from lazer's

First measured pass, 2026-12-05. Skin: lazer's classic (`.assets/lazer-classic`, `--skin classic`). Window 1920x1080.
Every number below comes from a run of lazer's own `player` target (`tools/lazer-oracle`, `ui-tree player`) next to our
`--fixture` run on the same map, paired per hit-object part. Labels: PROVEN = the comparison shows it, STRONG = read in
the lazer source, LEAD = a guess. Paths of lazer files are under `reference/upstream/osu/`.

## How it was measured

```sh
export OSU_APP_EXE=V:/cargo-target/osu-rs-w2/debug/osu-app.exe ORACLE_EXE=<built lazer-oracle.exe> DOTNET_ROOT=<repo>/.tools/dotnet
python tools/ui-compare/gameplay_fixture.py --map reference/maps/linear.osu --skin classic \
    --times 5600,5900,6016,6100,6300,6420,6560,6700 --out <folder>
python tools/ui-compare/gameplay_fixture.py --map reference/maps/spinner_heavy.osu --skin classic \
    --times 4900,5032,5100,5208,5500,6000,44000,45300 --out <folder>
python tools/ui-compare/gameplay_fixture.py --map reference/maps/repeat_sliders.osu --skin classic \
    --times 100,408,560,784,900,1160,1400,1700 --out <folder>
```

- `gameplay_fixture.py` runs `osu-app --fixture` (ours), then the oracle with `--only-present --trace --pixels`, then
  `gameplay_diff.py`. Times are gameplay times; the oracle's clock is `gameplay - lead_in + 256` rounded up to 4 ms
  (PROVEN: `time - gameplay_time` is 256 on every `player` snapshot; the lead-in start is `min(0, first object -
  max(2000, preempt))`, -1968 ms on repeat_sliders).
- Ours: no window, the oracle's 4 ms steps from the lead-in start, one composed frame per step (the cursor's expand
  state lives in the painter between frames, so composing only at capture times gave cursor sizes 30 px off: a fixture
  fault, fixed). The drawing code names what it draws (`crates/osu-app/src/drawlog.rs`); each quad, tint and blend is
  written with the hit object and skin element it belongs to, plus a PNG on black and on white (coverage).
- Pairing: per (object type, start time, layer), nearest centre. Ours is moved by the median offset before the
  per-region PNG check, then laid over lazer's own background frame (oracle time 1000) with lazer's dim factor.
  Empty-patch baseline of that check: 0.2 (mean abs RGB, 0..255).
- Three maps, eight times each (24 snapshots): linear.osu, spinner_heavy.osu, repeat_sliders.osu. Paired: 597 drawn
  pieces (size, alpha, tint, angle, position), 29 slider bodies, 167 samples (14 + 132 + 21).

## Summary

| # | Part | Difference | Size | Label | lazer source | Status |
|---|---|---|---|---|---|---|
| 1 | whole playfield | everything sits 18 px higher in ours | dy -18.00 px, dx 0.00, on every layer of every map | PROVEN | `osu.Game.Rulesets.Osu/UI/OsuPlayfieldAdjustmentContainer.cs` `ScalingContainer.Update`, `UI/DrawableOsuRuleset.cs:68` | fixed (osu-render `Layout::for_window`) |
| 2 | slider end circles, repeat index > 0 | fade-in 98 ms instead of none | alpha 0.851 vs 1.000 at 6100; not drawn at 6016 | PROVEN | `Objects/SliderEndCircle.cs` `ApplyDefaultsToSelf`; `Objects/Drawables/DrawableOsuHitObject.cs` `ApplyRepeatFadeIn` | fixed here |
| 3 | slider ball (classic) | drawn for 240 ms after the slider's end | alpha 0.55 / 0.64 / 0.61 / 0.21 / 0.77 where lazer draws none (5 snapshots; 9 more are paired and equal) | PROVEN | `Skinning/Legacy/LegacySliderBall.cs` `updateStateTransforms` (`FadeOut()` at `HitStateUpdateTime`) | fixed here |
| 4 | slider tail circle, dim | tail not dimmed before its hit, wrong ramp | tint 0.765 vs 1.0 (circle 0.189, overlay 0.235), 9 snapshots over the 3 maps | PROVEN | `Objects/Drawables/DrawableSlider.cs` `DimmablePieces`; `DrawableOsuHitObject.cs` `applyDim`; `osu.Game/Rulesets/Objects/Drawables/DrawableHitObject.cs` `UpdateState` | fixed here, cause LEAD |
| 5 | spinner, fixed middle tint | white to red in encoded space, lazer in linear light | green 0.741 vs 0.876 (t 44000), 0.071 vs 0.296 (t 45300) | PROVEN | `Skinning/Legacy/LegacyNewStyleSpinner.cs` (`fixedMiddle.FadeColour(Color4.Red, Duration)`) | fixed here |
| 6 | cursor position | no interpolation between replay frames | up to 6.98 px (linear 5.93, repeat_sliders 6.98, spinner_heavy 6.63); 21.2 px on a spinner | PROVEN / STRONG | `Replays/OsuFramedReplayInputHandler.cs` (`Interpolation.ValueAt`) | open |
| 7 | cursor spin phase | phase from map time, lazer from the lead-in start | -70.8 to -70.9 deg on repeat_sliders (1968 ms * 0.036 deg/ms = 70.85) | PROVEN | `Skinning/Legacy/LegacyCursor.cs` `LoadComplete` (`Spin(REVOLUTION_DURATION)`) | open |
| 8 | cursor size | press/release a few ms off | at most 1.9 px of 107 (1.7 %), 1.3 px and 0.7 px at others | PROVEN, cause LEAD | `Skinning/Legacy/LegacyCursor.cs` `Expand`/`Contract` | open |
| 9 | spinner pieces | no spin fade-out after the first tick | spin sprite alpha 1.000 vs 0.197 (t 44000); ours still 0.345 at 45300, lazer none | PROVEN | `Skinning/Legacy/LegacySpinner.cs` `UpdateStateTransforms` (`DrawableSpinnerTick`: `spin.FadeOut(300)`) | open |
| 10 | spinner rotation and rpm | stand-in spin, not the player's rotation | disc angles 50.2 / 150.7 / 58.7 deg off (t 44000), 48.7 / 146.2 / 67.5 (t 45300); rpm text 478 vs 403, 474 vs 477; glow alpha 0.809 vs 0.797 | PROVEN | `Objects/Drawables/DrawableSpinner.cs`, `Objects/Drawables/Pieces/SpinnerRotationTracker.cs`, `Skinning/Legacy/LegacyNewStyleSpinner.cs` `Update` | open (`shortcut:` in `playfield.rs spinner_state`) |
| 11 | spinner bonus samples | time of ticks | 5 of 7 `spinnerbonus` samples are +8, -4, -4, +4, +8 ms off | PROVEN | same as 10 | open (follows 10) |
| 12 | slide loop samples | balance at the loop's start | 30 of 31 loop starts differ, up to 0.27 | PROVEN, cause STRONG | `Objects/Drawables/DrawableSlider.cs:250` (balance set after `Play()`) | open |
| 13 | hit samples | balance on exact rounding ties | 5 of 97 `soft-hitnormal` differ by 0.01 | PROVEN, cause LEAD | `Objects/Drawables/DrawableOsuHitObject.cs:151`, `osu.Game/Rulesets/Objects/Drawables/DrawableHitObject.cs:602` | open |
| 14 | spinner loop frequency | ratio | 0.4603 vs 0.4543 | PROVEN | `Objects/Drawables/DrawableSpinner.cs` (spinning sample modulation) | open (follows 10) |
| 15 | hit judgement particles | one drawable vs 150 sprites | not comparable per node (lazer: one `ParticleExplosion`, alpha 0.01 to 0.91, 180 / 202 px) | - | `osu.Game/Skinning/LegacyJudgementPieceNew.cs`, `osu.Game/Graphics/ParticleExplosion.cs` | check by pixels only |

Everything else paired: sizes of circle, overlay, approach, arrow, ball, follow circle, follow point, judgement,
lighting (ratio within 1.010, the worst is the t=100 clock case below, the rest 1.000), alpha (max 0.016; 0.026 on a
number), tint (max 0.013 after the fixes), angle 0.
Slider body radius equal (36.49 / 40.98); body alpha equal to 0.001; visible ends within 3.6 px (one body, 12 ms before
its end; a 1.6 px one at repeat_sliders t=100 is the clock difference below). Samples: same count, names, volumes and
frequencies in all three maps (14 / 14, 132 / 132, 21 / 21); trace times equal except row 11.

PNG check (ours moved 18 px, laid over lazer's background): inside the playfield box the mean abs RGB difference is
1.6 to 2.2 on linear and spinner_heavy before t=5500 (3.7 at 5500 and 2.5 at 6000, hit explosions, row 15), 0.4 to 1.3
on repeat_sliders, against 0.2 for an empty patch.
Whole frame 7.7 to 10.1: lazer draws HUD pieces we do not (the skip button; out of scope). A thin outline of every
circle differs in the 4x difference image (sub-pixel resampling), no shape or position difference is visible. The
spinner frames (t 44000 and 45300) are not usable by pixels: the full-screen spinner pieces and lazer's different
background dim put the empty patch at 16 and 9.

## By part

### 1. Playfield offset (PROVEN)

`OsuPlayfieldAdjustmentContainer.ScalingContainer.Update` sets `Position = (0, 8 * Scale.X)` when `PlayfieldShift` is
on, and `DrawableOsuRuleset.CreatePlayfieldAdjustmentContainer` turns it on (`AlignWithStoryboard = true`). At 1920x1080
that is 8 * 2.25 = 18.00 px, which is exactly the median dy of every layer in every run (-18.00). Our
`osu_render::Layout::for_window` centres the 512x384 field without it. One line in `crates/osu-render/src/layout.rs`:
`offset[1] += 8.0 * scale` (`to_playfield` follows, so the mouse maps right). It belongs to osu-render: proposal.

### 2. Slider end circles, repeat index > 0 (PROVEN, fixed)

lazer gives those `TimeFadeIn = 0` (`SliderEndCircle.ApplyDefaultsToSelf`), so `ApplyRepeatFadeIn` shows them at once
at `start - 2 * span`. We faded them in over `min(slider fade, span)`. `playfield.rs end_piece` now uses 0.

### 3. Slider ball, classic skin (PROVEN, fixed)

`LegacySliderBall` fades in and out instantly (`FadeIn()` at the slider's start, `FadeOut()` at `HitStateUpdateTime`);
the argon ball fades over 200 / 50 ms. We drew the classic ball with the slider's 240 ms fade-out. `Legacy::ball` now
takes `ball_on` (false from the end time); the follow circle keeps its own fade.

### 4. Slider tail circle dim (PROVEN, cause LEAD, fixed as observed)

lazer lists the tail piece in `DrawableSlider.DimmablePieces` (repeats are dimmed as a container with the slider's own
ramp, white from `start - 300`). Observed on the oracle (`linear.osu` every 40 ms 5700..6560, `repeat_sliders.osu` every
6 ms 520..616):

- tail with one span (index 0): the slider's ramp (195/255 to white over `start - 400 .. start - 300`), e.g. 0.803 at
  6420 for the tail at 7002 of the slider at 6805;
- tail with index > 0 (3-span slider at 6016, tail at 6312.05): 0.765 until its hit, white from 6340;
- every tail: 0.765 again from `start - 36` until its own time (repeat_sliders tail at 594.5: white at 556, 0.765 from
  564 to 596, white at 600).

`end_piece` reproduces all three. The cause of the last one is not found (LEAD: something re-applies the dim 36 ms before
the tail, `LegacyLastTickOffset` is 36). A tail that is missed is taken as white (`shortcut:`), not measured.

### 5. Colour fades run in linear light (PROVEN, fixed for the spinner)

The framework interpolates colours in linear light: lazer's fixed spinner middle is green 0.876 and 0.296 where progress
is 0.259 and 0.929, and `srgb(1 - progress)` gives 0.876 and 0.296; ours (naive) 0.741 and 0.071. The dim ramp
(`anim::dim_at`, 195/255 to 1) has the same fault, at most 0.010 in tint (LEAD, not fixed; it would change a tested
function).

### 6, 7, 8. Cursor

- Position: lazer's replay handler interpolates between two replay frames (`OsuFramedReplayInputHandler`); we hold the
  last frame. After the 18 px shift: 0.0 to 7.0 px on slider and circle maps; 21.2 px at 45300 on the spinner (circular
  motion, fast).
- Spin phase: `LegacyCursor` starts `Spin(10000 ms)` in `LoadComplete`, i.e. at the gameplay clock's start (the lead-in);
  `Legacy::cursor` uses map time. Zero on linear and spinner_heavy (lead-in start 0), -70.85 deg on repeat_sliders.
- Size: expand to 1.3 over 100 ms (Out) on press, back on release; the median ratio is 1.000, and the worst pairs are 0.7
  to 1.9 px of about 107 where a press or release is a few ms off (LEAD: our auto presses and releases differ from
  `OsuAutoGenerator` by a few ms).

### 9, 10, 11, 14. Spinner

All spinner differences follow from the stand-in spin in `playfield.rs spinner_state` (`shortcut:` already there: it
spins at a constant rate, finishing at 70 % of the duration, 480 rpm at most) instead of `SpinnerRotationTracker` driven
by the autoplay's circular motion:

- disc angles differ by 50 to 150 degrees (rotation is state, not a style difference);
- rpm text 478 vs 403 (44000) and 474 vs 477 (45300); lazer's counter is `SpinnerSpmCalculator` over real rotation;
- `LegacySpinner` fades the `spin` sprite out 300 ms after the first `DrawableSpinnerTick` hit, and fades it at the end
  over `min(400, duration)`; we only do the end fade (alpha 1.000 vs 0.197 at 44000, 0.345 vs absent at 45300);
- glow alpha is `Progress` (0.809 vs 0.797);
- bonus ticks: 5 of 7 `spinnerbonus` samples are early or late by 4 or 8 ms (one 4 ms step is 4 ms); the spin loop's
  frequency 0.4603 vs 0.4543 follows `Progress`.

The rpm text position matches (right edge 1140 px, top 1008 = 990 + 18); only the value differs. The first comparison
printed 66 px for it: our record is the anchor point, lazer's the quad centre of a right-aligned text (comparator limit).

### 12, 13. Sample trace

Names, counts, volumes and frequencies equal. Balance:

- Slide loops: lazer sets `slidingSample.Balance` after `Play()` (`DrawableSlider.Update`), so its trace carries the
  value from before: exactly 0.000 in 10 of the 30 differing starts (the first loop of a map), the previous slide's last
  balance otherwise (LEAD for that half). We start with the current position. Audibly irrelevant (one
  frame) but it is why 30 of 31 starts differ (max 0.27). STRONG for the cause, PROVEN for the numbers.
- 5 of 97 `soft-hitnormal` differ by 0.01: lazer computes the balance from float screen-space positions and `Math.Round(x, 2)`
  (banker's) decides ties like -0.075 differently from our exact x/512 (LEAD).

## One-liners

Applied in `crates/osu-app` (clippy and tests pass): rows 2, 3, 4, 5. Not applied, belongs to another folder:

- Row 1: `crates/osu-render/src/layout.rs`, `Layout::for_window`: `offset[1] += 8.0 * scale` (after the existing `offset`).
  The fixture reads `Layout`, so the next run shows dy 0.

Not one-liners, ranked by how much they show: row 10 (spinner state, needs the player's rotation), row 6 (interpolate
the replay's cursor between frames in `offscreen.rs`/`autoplay.rs`), row 9 (spin fade on first tick), row 7 (cursor
phase from the lead-in start: needs the start passed into `Legacy::cursor`), row 12.

## Argon: what lazer shows (recorded, not compared)

`ui-tree player --skin argon`, 1920x1080, same three maps and times (`runs/*-argon/oracle.json`, scratch only). At
1080p, hit object 288 px (`DrawableHitCircle` box), then:

- hit circle: `HitReceptor` 164.2, `ArgonMainCirclePiece` 164.2 with `Circle`/`Box` pairs of 162.9, 141.6, 113.3, 84.9
  (outer gradient, outer fill, inner gradient, inner fill), `CircularContainer` + `KiaiFlash` 164.2, `OsuSpriteText`
  number (font height 66.7, width 21 to 33), `RingPiece` on slider heads, `ProxyableSkinnableDrawable` approach circle
  (627.3 at alpha 0.054 early in the preempt);
- slider: `ArgonSliderBody` (`DrawableSliderPath`, radius as classic); head is the hit circle above; tail is an empty
  `DrawableSliderTail` (no piece drawn); repeat: `ArgonReverseArrow` 164.2 with `Circle` 52 to 66.7 x 26 to 33,
  `Box`, `SpriteIcon` 20.8 to 26.7, and a `Sprite[Gameplay/osu/repeat-edge-piece]` 141.6;
- spinner (44000): `DrawableSpinner` 1152x864; its pieces were not examined.

Our app has no argon recording (`--fixture` needs the legacy painters); step 4 of the port starts from these records.

## Limits of this pass

- The oracle's `player` target has no mods: a mod run is not comparable. `--mods` is passed to ours only.
- The fixture has no input script: it plays the autoplay replay (or `--replay`).
- repeat_sliders at t=100: lazer's gameplay clock reads 101.866 while ours is 100 (0.13 ms off at 408, 0.04 at 560), so
  1.5 px of ball and 2.1 px of follow circle there are the clock, not drawing. The first snapshot after
  a negative lead-in is not exact.
- Slider body vertices: lazer's list repeats end points (4 vs our 2); compared by the visible ends only.
- Text pairs compare value and alpha; position of right-aligned text is the anchor on our side.
- Argon, hidden-window pixels of the HUD, the skip button and the background dim are not compared.
