# Stable fail, pause, resume and results timings, measured from the owner's recordings

Source recordings (not in git, stable art): `.assets/stable-ref/stable-pause-and-results.mp4`
(360 s), `stable-play-and-results.mp4` (300 s), `stable-walkthrough.mp4` (420 s), all
1920x1080. Container time base is 30 fps (`tbr` 30, 15360 tbn); average frame rates are
24.36 / 23.38 / 24.89 fps, so a native extraction at 30 frames/s contains duplicate
frames. Frame indices below are container frames at 30/s (`frame: index`, `t = pts`);
durations carry ±1 container frame (±33 ms) plus duplicate-frame uncertainty.
Extraction (ffmpeg from `imageio-ffmpeg`, no system ffmpeg): 2 fps thumbnails of all
three videos for a timeline scan, then native-rate 640x360 around each event.
Frames were kept in `/tmp/fail-resume` and are not committed.

Labels: PROVEN-from-frames = read off the frames below; LEAD = a guess or a proxy.

## Fail (two events measured the same way)

Events: `stable-pause-and-results.mp4` at t≈42.8-44.3 s (extracted from 40 s) and
`stable-play-and-results.mp4` at t≈98.0-99.4 s (extracted from 96 s). Both are an idle
player (score 0) whose health ran out. A third fail in the walkthrough (t≈196 s and its
repeat at t≈418 s) is the same footage; it was not extracted natively.

Two phases, PROVEN-from-frames:

1. **Slow + fade (≈1.0-1.1 s).** Per-frame image difference (mean absolute change,
   objects region) decays from ~2.5 to ~0.2 over the phase (pr: f84 t=42.80 → f116
   t=43.87; pl: f60 t=98.00 → f92 t=99.07). Objects grey out and fade where they are:
   a slider head stays in the same place from pr f0080 to f0102 while its alpha and
   colour wash out; no falling/tumbling objects were seen. The background strip
   (left 140 px of the 640-wide frame) is constant through this phase in both events
   (mean brightness 21.6, saturation proxy 19.0, unchanged frame to frame).
   - Duration ≈ 1000-1100 ms: PROVEN-from-frames (±33 ms).
   - Music: the recordings have **no audio stream** (video only), so the pitch/speed
     curve cannot be read from audio. The motion decay above is the visual proxy:
     the game clock appears to run down to a stop over the same ~1 s. Curve shape
     (linear vs eased) is LEAD.
2. **Dim + buttons (≈0.25-0.45 s).** The background then drops over ~7-8 container
   frames (pr f117-124, t=43.90-44.13; pl f95-103, t=99.17-99.43): background mean
   21.6 → 4.4 (ratio 0.20, i.e. a black overlay of alpha ≈0.80 on the gameplay dim),
   saturation proxy 19.0 → 3.7 at the same ratio. The Retry / Back to Menu buttons
   and the "Press F1/F2" lines fade in over the same frames (pr f118 buttons at roughly
   a third of full alpha, full by f122-130, t≈44.1-44.3). Duration ≈ 300 ms: LEAD
   (bracketed 230-430 ms by the two events).

Note: during phase 1 the HUD score/accuracy read 0 / 0.00% in these frames, but the
player had hit nothing all play, so that is not claimed as a fail effect.

## Pause and resume

**No pause menu and no resume event exists in any of the three recordings.**
PROVEN-from-frames (absence): the 2 fps scan of all three videos shows menus, mods
overlays, gameplay, replay watching, fails and results, but never the pause menu; the
green Continue button signature (09-pause.png) does not appear in any thumbnail
(true hits were green sliders). Every gameplay→menu exit inspected natively
(pr t=16-22 s, wt t=128-134 s) is a replay ending or a fade through black to song
select, with no pause frames. The pause look itself is known only from the still
`.assets/stable-ref/09-pause.png` (Continue/Retry/Back to Menu over the dimmed frozen
play, HUD still visible behind the dim).

So, labelled honestly:

- Pause menu fade-in time: **not measured** (no frames). Any constant is LEAD.
- Resume (countdown? click-the-cursor marker? duration?): **not measured**. The
  recordings cannot confirm or deny a countdown. The implementation below adds a
  2000 ms stable-only countdown (2, 1) as a `shortcut:` LEAD so the checklist row has
  a mechanism and one constant to correct when the owner records a stable pause.

## Results entrance (one event)

`stable-pause-and-results.mp4` t≈339 s (extracted from 337 s; a replay's outro):

- The map picture's post-play undim finishes at t≈338.4-338.9 (mean brightness
  plateau 64.3). The last object (spinner bonus) ends at t≈336.3.
- Fade to black: t=339.20-339.40 (f66-72), ≈200 ms. PROVEN-from-frames.
- Black hold: t≈339.40-339.50, ≈100 ms (1-3 distinct frames). PROVEN-from-frames (±33 ms).
- Results fade-in: t=339.50-340.00, full-brightness plateau (mean 105) from t=340.0.
  The whole screen fades together; the panel is already in its final place at the
  first visible frame (f78). ≈500 ms: PROVEN-from-frames (±~100 ms).

Against the existing constants in `crates/osu-app/src/screens.rs` (measured earlier
from a different recording, PADORU): `FADE_OUT_MS` 200 ✓, `BLACK_HOLD_MS` 140
(measured here ≈100, within quantisation), `FADE_IN_MS` 400 (measured here ≈500,
±100 ms LEAD difference), and `FADE_OUT_AT_MS` 2950 after the last object (here:
fade-out starts ≈2900 ms after the last object, ✓ within quantisation).
`stable-play-and-results.mp4` ends at 300 s still in gameplay, so it holds no results.

## Numbers used by the implementation

| Constant | Value | Label |
|---|---|---|
| `STABLE_FAIL_SLOW_MS` | 1000 ms | PROVEN-from-frames duration (1000-1100 ms in both events); curve LEAD |
| `STABLE_FAIL_FADE_MS` | 300 ms | LEAD (bracketed 230-430 ms) |
| `STABLE_PAUSE_FADE_MS` | 300 ms | LEAD (no pause in recordings) |
| `STABLE_RESUME_DELAY_MS` | 2000 ms | LEAD (no resume in recordings) |

## Follow-up measurements (2026-12-11, second pass)

Native-rate 640x360 extractions again (`pr2` from 40 s, `pl2` from 96 s, `res2` from 337 s), this time with
`showinfo` in the same ffmpeg run, so every file has its container `pts_time` and display duration. Times
below are container seconds; frame i is the i-th output file of its extraction.

### Fail dim + buttons: a linear 300 ms ramp, PROVEN-from-frames

Tracked per frame: a background sky pixel at (150, 60) (constant (9, 31, 38) through the run-down in both
events) and the Retry button's interior at (250, 187) (full colour (217, 128, 0)).

- `pr2`: last undimmed frame f92 (t=43.900 is f92's own pts; the ramp's first partial frame is f93 at
  t=43.933, sky (8, 26, 31), Retry (55, 30, 3)); then sky G 22, 18, 16, 11.9, 8.7 at t=43.967, 44.033, 44.067,
  44.100, 44.133 and the final (0, 5, 5) at t=44.200. Least-squares line through the button alphas
  (0.24, 0.37, 0.49, 0.62, 0.76, 0.88, 1.00) and through the dim alphas (0.19, 0.35, 0.50, 0.58, 0.73, 0.86,
  1.00) both give a ramp of about 300-310 ms starting at t≈43.86. Final sky ratio 5/31≈0.16 in G (5/38≈0.13
  in B): a black overlay of alpha ≈0.80-0.85, so the coded 0.80 stands.
- `pl2`: same shape — sky G 26, 24.8, 20, 16, 11, 8 at t=99.100-99.300, full at t=99.333; Retry alphas
  0.19, 0.28, 0.40, 0.60, 0.80, 0.88, 1.00 over the same frames. Ramp ≈290-300 ms from t≈99.04.

Residuals from a straight line are within ±0.07 of alpha (one container frame of exposure), so: linear,
300 ms. Implemented as `FAIL_SCREEN_FADE_MS` (300) in `screens.rs`, driven from the fail stamp in
`app/stable_fail.rs`. It replaces the LEAD row above; the earlier 230-430 ms bracket was the same two
events read by frame count alone.

### Fail grey: saturation falls to about 0.8 by mid-run-down, PROVEN-from-frames to p≈0.5

For two interior pixels of the frozen slider body in each event (pr2 (240, 170) and (255, 150); pl2 the
same pixels of the same map), with the background taken from the last pre-dim frame at the same pixel:
the excess colour `E = C - bg` splits into a luminance part (mean of E) and a chroma part (max-min of E).
A pure alpha fade scales both together; their ratio `s` is the colour's remaining saturation.

- pr2 bodyA: `s` = 1.00 at t=42.300 (its peak), 0.87 at t=42.467, 0.81 at t=42.600, 0.84 at t=42.800,
  0.85 at t=42.867 while the luminance excess falls 55 → 36. (Later frames are contaminated by the ball
  and the slider's own end.)
- pl2 bodyA: `s` = 1.00 at t=97.500, 0.84 at t=97.600, 0.80 at t=97.800, 0.78 at t=98.000, 0.85-0.97 at
  t=98.033-98.267 while the luminance excess falls 55 → 29.

So `s(p) ≈ 1 - 0.45·p` with p the run-down progress (both events agree within ±0.06 to p≈0.5); extrapolated
to the stop, `s ≈ 0.55`. Implemented exactly so: object accent colours are desaturated toward their mean
luminance by `0.55 + 0.45·fail_alpha` in `playfield.rs` (`fail_colour`), beside the existing alpha fade.
The endpoint 0.55 is extrapolated (PROVEN to p≈0.5, LEAD past it); approach-ring pixels showed a faster
fall (blue excess over luminance roughly halved during the stall), so one ramp for all pieces is a
simplification. The background does not grey (the sky pixel above is constant through the run-down).

### Results fade-in: a linear 445 ms ramp, PROVEN-from-frames

Whole-frame mean brightness of `res2`, against the plateau 103.7 it settles at: 4.2% at t=339.533,
18.2% at 339.567, then 26.2, 33.5, 40.7, 48.0, 59.7 (t=339.767, after a missing container frame), 70.9,
79.1, 86.5, 94.5, 99.3% at t=339.933. A least-squares line through the middle points fits with residuals
within ±0.011 (one point -0.033): duration 445 ms, from t=339.486 to t=339.931. The same fit on the fade
to black (t=339.167-339.300) gives 180 ms against the coded 200 ms — the method reads that known ramp
10% short, so the fade-in is 445-490 ms by the same correction. `FADE_IN_MS` is now 450 (the uncorrected
fit, rounded); the earlier PADORU recording read about 400. Black between the two ramps: 339.331 to
339.486 ≈ 155 ms (±33 ms), against the coded `BLACK_HOLD_MS` 140 — left as is.

### Pause: still no frames

A fresh 2 fps scan of both videos this pass (green-Continue signature in the button band; the strongest
hit, 1721 of 5600 band pixels, is a green slider in gameplay, checked by eye) again finds no pause menu
and no resume. The pause fade-in therefore remains a LEAD: `PAUSE_SCREEN_FADE_MS` reuses the results
`FADE_IN_MS` (450 ms). The fail's 300 ms above was measured, and pause and fail screens share their dim
and buttons in stable, so 300 ms is the other candidate when a pause is finally recorded.

### Numbers used by the implementation (updated)

| Constant | Value | Label |
|---|---|---|
| `STABLE_FAIL_SLOW_MS` | 1000 ms | PROVEN-from-frames duration (1000-1100 ms in both events); curve LEAD |
| `FAIL_SCREEN_FADE_MS` (`screens.rs`) | 300 ms | PROVEN-from-frames: linear ramp fit in both events (290-310 ms) |
| `FADE_IN_MS` (`screens.rs`, results black overlay) | 450 ms | PROVEN-from-frames fit 445 ms (method reads 10% short on the fade-out, so 445-490); earlier recording ≈400 |
| `PAUSE_SCREEN_FADE_MS` | 450 ms (= `FADE_IN_MS`) | LEAD (no pause in any recording) |
| fail grey saturation | 1 → 0.55 over the run-down | PROVEN to progress ≈0.5 (`s ≈ 1 - 0.45p`, both events); endpoint extrapolated |
| `BLACK_HOLD_MS` | 140 ms (unchanged) | measured here ≈155 ms ±33 — within one container frame |

## 2026-12-14 follow-up with a recorded pause and resume

These observations supersede the earlier guesses about a countdown, stationary objects and a one-second total fail. Both new videos in `.assets/stable-ref/2026-12-14` start paused on Wave Island [Easy]. They have 1920×1080 H.264 video only, at 25.50 and 27.35 average fps respectively. The older `stable-pause-and-results.mp4` also has no audio stream. Read presentation timestamps with `ffprobe -v error -show_entries frame=pts_time -of csv=p=0 FILE` and decode in that order with `ffmpeg -i FILE -vf scale=480:270 -fps_mode passthrough -f rawvideo -pix_fmt rgb24 -`. Coordinates below refer to 1080p unless indicated. Timestamps are observations on a 1/30 s grid. Repeated frames and gaps make the actual transition times less certain.

| Observation (seconds) | 25-resume-fail | 28-resume-off-target-fail |
|---|---:|---:|
| Last Continue / first target | 1.567 / 1.600 | 1.300 / 1.333 |
| Health bar white restored | 2.033 | 1.700 |
| Last prompt / first pointer at target | 4.333 / 4.367 | 6.433 / 6.467 |
| Last nonempty / first visibly empty health bar | 6.933 / 6.967 | 8.200 / 8.233 |
| Last visible falling objects, approximately | 10.167 | 10.833 |
| First visible Retry / settled Retry | 10.467 / 10.767 | 11.033 / 11.367 |

**Resume, PROVEN from frames.** The slider stays frozen with the instruction panel for about 2.77 and 5.13 seconds. In 28 the pointer stays over the slider, far from the target, through the attempted off-target resume. Play continues when the pointer reaches the target, with no countdown. The video has no input log to time the individual button presses. The target centres in stills 26 and 29 are (720,650) and (650,530). The bright outer diameter is about 94 px. The instruction is the skin's `unpause` picture at 1080/768 scale, centred at (960,540). Its orange border spans x 693–1226 and y 477–602. In 28 the outer glow sampled immediately left of the ring over 2.05–6.33 s has a dominant frequency near 0.97 Hz. The 47 px click radius, the 1 Hz pulse shape and the 420 ms remaining undim after Continue are approximations. No break resume was recorded.

**Dim, PROVEN from stills for this state.** In the frozen pair 24 and 26 the white health bar at (75,25) changes from 51 to 255 and the white patch of the background at (1440,80) from 10 to 50. Pause applies 80% black. A centred cover of the 1024×768 BG.jpg at 20% brightness matches 29 over x 1450–1829, y 125–949 with mean absolute channel error 0.41. The map has no break periods, neither clip includes an intro, and neither shows the 50% dim setting. This measures the steady play and pause dim only.

**Fail motion, PROVEN from frames.** At quarter resolution the left end of the HP bar at (4,6) drops from red 131 to 56 in 25 and 181 to 72 in 28. Retry at (188,140) rises from red 5 to 90 in 25. In 28 the first change at 10.967 is only 4 to 6, then 58 at 11.033. It settles at 218 and 217. The earlier 300 ms fade still fits. The empty-bar-to-button intervals are 3500 and 2800 ms, including the uncertainty between an empty display and the actual fail. Use 3000 ms for the sweep as a LEAD. The old 1000 ms measured the tail of the motion. Neither the rate curve nor the pitch can be established here.

The fourth slider head and its reverse arrow separate. At x 240 in 480×270 frames, correlate the blue excess over a pre-button background frame with a disc of radius 20 and an outer ring out to 22. In 25 the head centre falls from y 141 at 7.100 to 192 at 7.933, and the arrow from 106 at 8.167 to 142 at 9.100 and 204 at 10.000. In 28 the arrow moves from 111 at 9.300 to 158 at 10.200 and 204 at 10.833. Both bodies tip as they fade. With progress p from the empty bar to first dim, least-squares arrow displacement in 1080p pixels fits 104p + 509p² and 171p + 392p² (RMS residual 11 and 9 px). The implementation uses 140p + 450p², a faster separate head path and a slower rotating body. Body rotation, the common grey ramp, the precise fail stamp and the application of these trajectories to other maps are LEAD.
