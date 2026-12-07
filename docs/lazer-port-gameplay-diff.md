# Gameplay: how our playfield differs from lazer's

First measured pass, 2026-12-05; second pass (rows 6 to 14) the same day. Skin: lazer's classic (`.assets/lazer-classic`, `--skin classic`). Window 1920x1080.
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

- `gameplay_fixture.py` takes ours from the real offscreen path (`osu-app --mute --auto --png-dir D --times T`, lazer's playfield and
  HUD; pixels only, and its frames are over black, so the frame means include lazer's background) after one `--fixture` pass that
  gives the lead-in start and layout; `--painter` makes the old `--fixture` painter ours (no lazer playfield or HUD, but the parts
  and samples compare). Both, then the oracle with `--only-present --trace --pixels`, then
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
| 4 | slider tail circle, dim | tail not dimmed before its hit, wrong ramp | tint 0.765 vs 1.0 (circle 0.189, overlay 0.235), 9 snapshots over the 3 maps; after: one pair at 0.006 (circle 0.005), see below | PROVEN | `Objects/Drawables/DrawableSlider.cs` `DimmablePieces`; `DrawableOsuHitObject.cs` `applyDim`; `osu.Game/Rulesets/Objects/Drawables/DrawableHitObject.cs` `UpdateState` | fixed here, cause LEAD; one mid-ramp pair 1.6/255 off (the tail's ramp starts 3 ms later than the head's at repeat_sliders t=101.87) |
| 5 | spinner, fixed middle tint | white to red in encoded space, lazer in linear light | green 0.741 vs 0.876 (t 44000), 0.071 vs 0.296 (t 45300) | PROVEN | `Skinning/Legacy/LegacyNewStyleSpinner.cs` (`fixedMiddle.FadeColour(Color4.Red, Duration)`) | fixed here |
| 6 | cursor position | no interpolation between replay frames | before: up to 6.98 px (linear 5.93, repeat_sliders 6.98, spinner_heavy 6.63); 21.2 px on a spinner. After: 0.00 px on all 24 snapshots, spinner included | PROVEN | `Replays/OsuFramedReplayInputHandler.cs` (`Interpolation.ValueAt`), `osu.Game/Rulesets/UI/FrameStabilityContainer.cs`, `osu.Game/Replays/FramedReplayInputHandler.cs` `SetFrameFromTime` | fixed (`osu_judge::ReplayStepper`, `Replay::advance`) |
| 7 | cursor spin phase | phase from map time, lazer from the lead-in start | before: -70.8 to -70.9 deg on repeat_sliders (1968 ms * 0.036 deg/ms = 70.85). After: 0.000 deg | PROVEN | `Skinning/Legacy/LegacyCursor.cs` `LoadComplete` (`Spin(REVOLUTION_DURATION)`) | fixed (`Legacy::cursor` takes the lead-in start) |
| 8 | cursor size | press/release a few ms off | before: at most 1.9 px of 107 (1.7 %), 1.3 px and 0.7 px at others (9 pairs over 0.05 px). After: 0.00 px on all 24 | PROVEN, cause PROVEN | `Skinning/Legacy/LegacyCursor.cs` `Expand`/`Contract`, `UI/Cursor/OsuCursorContainer.cs` `OnPressed`/`OnReleased` | fixed (`overlay::CursorExpand`, noted per replay pass) |
| 9 | spinner pieces | no spin fade-out after the first tick | before: spin sprite alpha 1.000 vs 0.197 (t 44000); ours still 0.345 at 45300, lazer none. After: 0.000 | PROVEN | `Skinning/Legacy/LegacySpinner.cs` `UpdateStateTransforms` (`DrawableSpinnerTick`, bonus ticks too: `spin.FadeOut(300)`) | fixed |
| 10 | spinner rotation and rpm | stand-in spin, not the player's rotation | before: disc angles 50.2 / 150.7 / 58.7 deg off (t 44000), 48.7 / 146.2 / 67.5 (t 45300); rpm text 478 vs 403, 474 vs 477; glow alpha 0.809 vs 0.797. After: angles 0.001 deg, rpm text equal, glow alpha 0.000, middle/bottom/top/clear/rpm/spin pieces 0.00 px, tint 0 | PROVEN | `Objects/Drawables/DrawableSpinner.cs`, `Objects/Drawables/Pieces/SpinnerRotationTracker.cs`, `SpinnerSpmCalculator.cs`, `Skinning/Legacy/LegacyNewStyleSpinner.cs` `Update`, `LegacySpinner.cs` | fixed (`play.rs SpinnerState`) |
| 11 | spinner bonus samples | time of ticks | before: 5 of 7 `spinnerbonus` samples +8, -4, -4, +4, +8 ms off. After: 0 ms (132 / 132 samples paired, all times equal) | PROVEN | same as 10 | fixed |
| 12 | slide loop samples | balance at the loop's start | before: 30 of 31 loop starts differ, up to 0.27. After: 30 of 31 equal; 1 differs by 0.01 (row 13) | PROVEN, cause PROVEN | `Objects/Drawables/DrawableSlider.cs:250` (balance set after `Play()`), `DrawablePool` (LIFO) | fixed (pooled-drawable balance model in `sounds/director.rs`) |
| 13 | hit samples | balance on exact rounding ties | 5 of 97 `soft-hitnormal` differ by 0.01 (unchanged); with the slide loop 6 of 167 paired samples on the three maps | PROVEN, cause PROVEN (float32 screen-space ratio, see below) | `Objects/Drawables/DrawableOsuHitObject.cs:151`, `osu.Game/Rulesets/Objects/Drawables/DrawableHitObject.cs:602` | open (`// shortcut:` in `sounds/plan.rs playback_balance`) |
| 14 | spinner loop frequency | ratio | before: 0.4603 vs 0.4543. After: equal (0 pairs differ in frequency) | PROVEN | `Objects/Drawables/DrawableSpinner.cs` (`Update` runs before the rotation tracker's, so the frequency follows the pass before) | fixed |
| 15 | hit judgement particles | one drawable vs 150 sprites | not comparable per node (lazer: one `ParticleExplosion`, alpha 0.01 to 0.91, 180 / 202 px) | - | `osu.Game/Skinning/LegacyJudgementPieceNew.cs`, `osu.Game/Graphics/ParticleExplosion.cs` | check by pixels only |

After the second pass, every paired piece (597 drawn pieces over 24 snapshots, `gameplay_diff.py`, worst per map):

| map | position | size | alpha | tint | angle |
|---|---|---|---|---|---|
| linear | 0.000 px | 0.000 px | 0.0000 | 0.0037 | 0.000 |
| spinner_heavy | 0.000 px | 0.000 px | 0.0000 | 0.0000 | 0.001 deg |
| repeat_sliders | 0.000 px | 0.100 px | 0.0010 | 0.0061 | 0.001 deg |

(1/255 = 0.0039; the tint 0.0037 is the combo colour's HSPA normalisation, 0.0061 is the tail pair of row 4; the 0.100
px and 0.001 are one circle 2 ms into its fade-in.) Slider body radius equal (36.49 / 40.98); body alpha equal to 0.001;
visible ends within 3.6 px (the bodies' vertex lists differ in count, compared by the visible ends only). Samples: same
count, names, volumes, frequencies and times in all three maps (14 / 14, 132 / 132, 21 / 21, every time difference 0 ms);
balance: 161 of 167 equal, 6 differ by 0.01 (row 13).

PNG check (first pass: ours moved 18 px, laid over lazer's background): inside the playfield box the mean abs RGB
difference was 1.6 to 2.2 on linear and spinner_heavy before t=5500 (3.7 at 5500 and 2.5 at 6000, hit explosions, row
15), 0.4 to 1.3 on repeat_sliders, against 0.2 for an empty patch. The second pass did not re-judge this check: the
means `gameplay_diff.py` prints now (playfield mean 36 to 38, circles 3 to 10, empty patch 0.2) are the same before and
after the second pass's changes (the baseline run of this pass printed 37.3 at linear t=5900, the last run 37.3), so
they are not caused by the pieces compared above; their cause was not looked into.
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
(`anim::dim_at`, 195/255 to 1) had the same fault and now runs in linear light too.

Second pass, a further fault of the same family: `SRGBColour.operator *` multiplies two colours in linear light unless
one is white, so a dimmed combo colour is `srgb(lin(combo) * lin(195/255))`, not `combo * 195/255`. Observed on lazer:
combo (0.0734, 0.5065, 1.0417) under the dim draws (0.0448, 0.3812, 0.7971); the product in linear light gives
(0.0447, 0.3811, 0.7978), the encoded product (0.0561, 0.3873, 0.7966). `anim::tinted` / `tinted_by` now do it for the
circle picture and the kiai flash. Circle tint before: 0.0112 (2.9/255, every dimmed circle of a coloured combo); after:
0.0037 at most.

### 6, 7, 8. Cursor

- Position: lazer's `FrameStabilityContainer` runs the playfield in passes (catch-up steps of 1/60 s, a first
  consumption that snaps to the first frame, the handler stepping one replay frame per pass), and
  `FramedReplayInputHandler.SetFrameFromTime` gives the cursor `Interpolation.ValueAt(time, StartFrame, EndFrame)` between
  the two replay frames around the pass time. `osu_judge::ReplayStepper` is that loop (`step(reference, pass)`),
  `Replay::advance` wraps it for the app and the fixture; the judge goldens still use the 16 ms host-step model of
  `run_replay` (unchanged, `golden_judge` passes). Before: 0.0 to 7.0 px on slider and circle maps, 21.2 px at 45300 on the
  spinner (fast circular motion). After: 0.00 px on every snapshot.
- Capture times: the oracle's gameplay clock is 4 ms steps of host time minus 256 plus the lead-in, but after the lead-in
  hand-over (`InterpolatingFramedClock`) it is up to 2 ms off that grid (101.866 for a requested 100). `gameplay_fixture.py`
  now reads the oracle's real gameplay times and re-runs ours with `--times` at exactly those (`fixture.rs schedule`), so
  clock differences no longer show as geometry (ball and follow circle at repeat_sliders t=100: 1.5 / 2.1 px before, 0 now).
- Spin phase: `LegacyCursor` starts `Spin(10000 ms)` in `LoadComplete`, i.e. at the gameplay clock's start (the lead-in);
  `Legacy::cursor` took map time. Zero on linear and spinner_heavy (lead-in start 0), -70.85 deg on repeat_sliders before,
  0.000 deg after (`clock = [t, lead_in_start]`).
- Size: `OsuCursorContainer.OnPressed` calls `Expand` for every press of a button action (`ScaleTo(1)`, then
  `ScaleTo(1.3, 100, Out)`: a press with the other button held starts over) and `OnReleased` calls `Contract`
  (`ScaleTo(1, 100, Out)`) once none is down. The transform starts at the time of the replay frame, not at the drawn frame
  that first shows it (the first pass called the cause LEAD: it is 1 to 4 ms). `overlay::CursorExpand` (in `KeyOverlay`,
  observed per pass) does that. Before: 9 of 24 cursor pairs 0.07 to 1.9 px off; after: all equal.

### 9, 10, 11, 14. Spinner (PROVEN, fixed)

The stand-in spin of `playfield.rs spinner_state` (constant rate, 480 rpm at most) is gone from the drawn spinner:
`play.rs SpinnerState` runs lazer's own chain on the judged rotation, pass by pass.

- Disc and progress: `SpinnerRotationTracker.Update` sets `Rotation = Damp(Rotation, currentRotation, 0.99, |Elapsed|)`
  (`Damp = Lerp(start, final, 1 - base^exp)`, double); `DrawableSpinner.Update` runs before the tracker's `Update` in a pass,
  so the drawn rotation and `Progress` (glow alpha) lag one pass behind the judge's. Disc angles: 50 to 150 deg off before,
  0.001 deg after.
- rpm: `SpinnerSpmCalculator`, a 595 ms window counted from the spinner's alive time (`start - preempt`); rpm text 403 and
  477 equal (478 / 474 before).
- Spin sprite: `LegacySpinner.UpdateStateTransforms` has `case DrawableSpinnerTick`, which also matches bonus ticks, so
  every hit tick runs `spin.FadeOut(300)` from the value the picture has then (a run of ticks stretches the fade, each
  new fade also removes the later transforms, the end fade among them); the result re-adds the fade-in and
  `FadeOutFromOne(min(400, duration))`. `Drawable.IsPresent` needs alpha above 0.0001, so a faded picture is not drawn.
  Alpha 1.000 vs 0.197 (44000) and 0.345 vs absent (45300) before; equal after.
- Glow: `glow.Alpha = Progress` in `Update` overrides its transforms; a bonus tick adds `FlashColour(White, 200)` (colour
  mixed in linear light). 0.809 vs 0.797 before, equal after.
- Bonus samples and the loop: ticks are triggered per completed full spin, normal ones first, then bonus ticks;
  `spinnerbonus` times 0 ms off (5 of 7 off by 4 or 8 ms before). The loop's frequency uses `Progress`, which the body
  `Update` reads before the tracker moved it: frequency 0.4594 on both sides (0.4603 vs 0.4543 before).
- The bonus and rpm texts are `LegacySpriteText`s without `FixedWidth` (only the score and accuracy counters set it): the
  spinner now has its own non-fixed score font (`HudSet::spinner_score`); with the fixed one the rpm text was 1.9 px off.
  Our log of a right-aligned text now notes the centre of the text (it noted the anchor, which made the first pass print
  66 px).

### 12, 13. Sample trace

Names, counts, volumes, frequencies and times equal on all three maps. Balance: 161 of 167 equal.

- Slide loops (row 12, fixed): lazer sets `slidingSample.Balance` after `Play()` (`DrawableSlider.Update`), so the first
  `Play` of a loop traces the balance the drawable had before. The drawables come from a `DrawablePool`, which is a LIFO
  stack: a slider that goes alive takes the drawable the last dead slider left, with its last balance (a fresh one has
  0.000). `sounds/director.rs` keeps that stack (`Slide.alive`, `free_balances`; a slider holds a drawable from its
  alive time to its death, `Judge::holds_drawable`), emits `LoopStart` with the old balance and then `LoopSet` with the
  position's. 30 of 31 starts differed (max 0.27) before; the half the first pass could not explain (the "previous slide's
  last balance") is this pool. `crates/osu-app/tests/it/hitsounds.rs` compares the settled balance (the `LoopSet` of the same update); the
  starting one is checked by the fixture's sample trace.
- Hit samples (row 13, open): `CalculateSamplePlaybackBalance` takes its relative position from float32 screen-space
  quads. At 1920x1080 the playfield rectangle starts at 383.99993896484375 and is 1152.0000610351562 wide (read from the
  oracle), so the exact ties x = 96, 160, 224 (balance -0.075, -0.025 ...) fall just above the tie and round up, where
  `x / 512` in ours is an exact tie and `Math.Round` goes to even. The 5 `soft-hitnormal` differences (13504, 16148,
  21088, 22148, 40500) and the slide loop at 24972 are those ties; no other value differs. Not ported: the float32
  values come from the whole layout chain (`OsuPlayfieldAdjustmentContainer`, `ScalingContainer`, `DrawInfo.ApplyTransform`)
  and differ per window size, so a bit-exact port is its own piece of work. `shortcut:` in `sounds/plan.rs
  playback_balance`; 0.01 on one sample in 28, inaudible.

## One-liners

Applied in `crates/osu-app` (clippy and tests pass): rows 2 to 12 and 14. Row 13 stays open (see above). Not applied,
belongs to another folder:

- Row 1: `crates/osu-render/src/layout.rs`, `Layout::for_window`: `offset[1] += 8.0 * scale` (after the existing `offset`).
  The fixture reads `Layout`, so the next run shows dy 0.

Proposals for other folders from the second pass: none needed. `crates/osu-judge` got two additions the app uses:
`ReplayStepper` (`replay.rs`, with its tests) and `Judge::holds_drawable` (the slider's pooled drawable, `judge.rs`); the
goldens are untouched and pass.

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
- The oracle's gameplay clock is off its 4 ms grid after the lead-in hand-over (repeat_sliders reads 101.866 for a
  requested 100, 408.129 for 408): `gameplay_fixture.py` captures ours at those exact times (a second run of `osu-app
  --fixture` after the oracle's). With `--no-oracle` and an `oracle.json` already in the folder it does the same, so a
  change of ours can be re-measured in two minutes without running lazer again.
- Open: row 13 (balance ties), row 4's one mid-ramp tail pair (0.006 against the 0.0039 tolerance: the tail's ramp starts
  3 ms after the head's at repeat_sliders t=101.87, cause not found), row 15.
- Slider body vertices: lazer's list repeats end points (4 vs our 2); compared by the visible ends only.
- Text pairs compare value and alpha; position of right-aligned text is the anchor on our side.
- Argon, hidden-window pixels of the HUD, the skip button and the background dim are not compared.
