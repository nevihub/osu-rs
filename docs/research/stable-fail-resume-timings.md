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
