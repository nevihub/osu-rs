# Stable screen transitions and the song-select wipe, measured frame by frame

Sources (stable's own art, never committed): `.assets/stable-ref/stable-walkthrough.mp4` (1920x1080,
420 s) and `.assets/stable-ref/stable-play-and-results.mp4` (1920x1080, 300 s), the owner's install.
A third recording (`stable-pause-and-results.mp4`) was surveyed at 1 fps; it contains no
menu <-> song-select change.

**Method.** Segments were extracted at native rate to a temp folder (`ffmpeg -ss <start> -i <file>
-t <len> -vf scale=960:540,showinfo -fps_mode passthrough`, half scale = 2 design px per px).
Frame numbers below are the extracted segment's 0-based frame index `n`; each frame's time is its
showinfo PTS (absolute video time = segment start + PTS). The walkthrough's PTS steps at 1/30 s
with occasional dropped frames (a 66 ms step = one frame the recorder dropped); the
play-and-results recording is similar but with more 66 ms steps. Global frame number on the 30 fps
grid is about `PTS * 30`. Times are therefore good to about +/-1 frame (+/-33 ms), worse where a
66 ms step falls inside a measured span (noted per segment). Distances at half scale are doubled
to design px (1920x1080).

**Survey (1 fps, whole-video means).** Walkthrough: main menu 0-51 s, black at 52 s, song select
from 53 s; plays starting about 77, 105.7, 165, 348, 364 s; fail screen idle from 190 s, black at
344 s, song select at 345 s. Play-and-results: song select at 0 s, plays at about 9, 66, 265 s,
black at 73 s then song select at 74 s (segment D below). Pause-and-results: no main-menu return.

## The fade: menu -> song select (walkthrough, segment A: start 51.000 s)

The Solo click falls between frame 37 (last full frame) and frame 38. Fade-out alpha is
`1 - whole-frame mean / frame-37 mean`:

| frame n | video time | mean | black alpha |
|---|---|---|---|
| 37 | 52.233 | 87.9 | 0.00 |
| 38 | 52.267 | 65.8 | 0.25 |
| 39 | 52.300 | 50.8 | 0.42 |
| 40 | 52.333 | 35.3 | 0.60 |
| 41 | 52.367 | 19.0 | 0.78 |
| 42 | 52.400 | 4.4 | 0.95 |
| 43 | 52.433 | 0.0 | 1.00 (first pure-black frame) |

Alpha rises about 0.17-0.18 per 33 ms frame: a linear fade of about 190-200 ms total (the first
sampled frame already reads 0.25, so the click was up to one frame before frame 38; the table is
the honest resolution). Frames 43-49 are pure black (7 frames, 52.433-52.633); frame 50
(52.667) is the first fade-in frame. The black hold (fade-out completion instant to fade-in start
instant) is bounded by (200, 267] ms; 7 black frames at 30 fps is the usual way to quote it:
**about 230 ms**.

Fade-in alpha is `1 - patch mean / settled patch mean` on a static background patch
(x 20-320, y 160-420 at half scale; settled = frame 90; the patch plateaus at 0.89 of the settled
frame, so visibility below is normalised by that plateau):

| frame n | video time | visibility (raw) | visibility (normalised) |
|---|---|---|---|
| 49 | 52.633 | 0.000 | 0.00 |
| 50 | 52.667 | 0.178 | 0.20 |
| 51 | 52.700 | 0.258 | 0.29 |
| 52 | 52.733 | 0.325 | 0.37 |
| 53 | 52.767 | 0.364 | 0.41 |
| 54 | 52.800 | 0.403 | 0.45 |
| 55 | 52.833 | 0.499 | 0.56 |
| 56 | 52.867 | 0.558 | 0.63 |
| 57 | 52.900 | 0.653 | 0.73 |
| 58 | 52.933 | 0.727 | 0.82 |
| 59 | 52.967 | 0.835 | 0.94 |
| 60 | 53.000 | 0.883 | 0.99 |
| 61 | 53.033 | 0.915 | 1.03 (settled) |

About 400 ms from the first fade-in frame to settled (366 ms of frame times plus the start offset
inside frame 49-50), roughly linear; frames 57-59 are slightly inflated by the star-sparkle trail
crossing the patch's right edge. The first frame's 0.20 visibility with the previous frame pure
black is finer than a 30 fps recording can resolve (exposure/pts jitter); do not over-fit it.

## Two more instances of the same fade

Fail screen -> song select (walkthrough, segment C: start 342.000 s; this recording span drops
frames often, 38 gaps > 50 ms in 5 s, so bounds are wider). Fade-out whole-frame alpha
(ref frame 50): f50 (344.200) 0.00, f51 (344.267) 0.06, f52 (344.300) 0.26, f53 (344.333) 0.75,
f54 (344.400) 1.00 — black in about 200 ms. Frames 54-58 are black (f58 at 344.567 still alpha
0.998 on the static patch); f59 (344.633) is the first fade-in frame (visibility 0.11 raw). Hold
bounded (167, 300] ms, midpoint about 230 ms. Fade-in (static patch, plateau about 0.87):
0.11 (344.633), 0.18, 0.30, 0.43, 0.50, 0.59, 0.66, 0.71, 0.80 (345.000), 0.83, 0.84, 0.86, 0.87
(345.167) — settled at about 460-530 ms after the first fade-in frame (irregular frame steps).

Replay play -> song select (play-and-results, segment D: start 71.000 s). Fade-out (ref frame 48):
f48 (73.300) play full, f49 (73.333) alpha 0.15, f50 (73.367) 0.40, f51 (73.400) 0.58,
f52 (73.467) 0.86, f53 (73.500) 1.00 — about 200 ms. Frames 53-56 black (73.500-73.667);
f57 (73.700) first fade-in frame. Hold bounded (167, 233] ms, midpoint about 200 ms. Fade-in
static patch reaches its plateau (raw 0.86) at f70-71 (74.233-74.267), about 430-470 ms after
f57.

**Adopted numbers** (all three instances inside the bounds): fade-out **200 ms** linear, black
hold **230 ms**, fade-in **400 ms** linear; total 830 ms. Curve shape: linear within the
+/-1-frame resolution of every instance; no ease was measurable above that noise.

Song select -> main menu (back) has **no captured instance** in any of the three recordings (the
walkthrough never returns to the menu after 53 s; the others open on song select). It gets the
same fade in our client: **LEAD** (assumed from the three measured screen changes, all of which
use this fade in both directions they occur).

## Song select -> play: no fade, no loader (walkthrough, segment B: start 104.000 s)

Last rest frame: f47 (105.700), panels at rest, mean 81.8. First changed frame f48 (105.733,
mean 90.0): the background is already the zoomed gameplay picture, a star-sparkle trail crosses
the middle, and every panel's body left edge has moved right by the same 233 half-scale px
(466 design px). Then, all panels together (body-left offset, half-scale px):

| frame n | video time | offset (design px) |
|---|---|---|
| 47 | 105.700 | 0 |
| 48 | 105.733 | +466 |
| 49 | 105.767 | +536 |
| 50 | 105.800 | +602 |
| 51 | 105.833 | +652 |
| 52 | 105.867 | +694 |
| 53 | 105.900 | bodies off the right edge (thumbnails still a sliver) |
| 57 | 106.033 | panels gone |

Increments per frame: +70, +66, +50, +42 design px (decelerating). No black frame, no loading
screen, no ring: **PROVEN-from-frames for a ready/cached map** (same conclusion as the earlier
`stable-menu-timings.md` pass). Caveat on the start instant: a dropped recorder frame sits at
105.633 (the f45->f46 step is 66 ms), and best fits (ease-out quad: T=335 ms, travel 721 design
px, rmse 2.0 half-scale px; exp-approach: tau 90 ms, travel 752, rmse 4.7) want the animation
started about 105.60-105.65, i.e. 2-3 frames before the first *shown* moved frame — the start
time is uncertain by that much, so the honest summary is the earlier reading: **the wipe off
takes about 230 ms from the click** (first moved frame 105.733 to gone by about 106.0). Our
client uses that duration with an ease-out slide to the arrival wipe distance; see below.

## The panels' slide in: a common exponential offset, no stagger

Arrival was tracked on six panel bands (3 pink set panels, the white selected panel, 2 blue
difficulty panels; the bottom-right band is the cookie, not a panel) by each band's body left
edge (first x with 7 consecutive panel-colour px at the band's middle row — the same colour rule
as `crates/osu-app/tests/it/stable_song_select.rs`). Every band's offset agrees within about
3 half-scale px (6 design px) at every measurable frame in all three arrivals: **one common
offset for the whole list, 0 ms of per-panel stagger**. The rest stagger (panels bend away from
the focus line) is the separate geometry in `geo::panel_x`, unchanged.

Segment A arrival (fade-in starts at f50, 52.667; offsets in half-scale px, median of bands;
early frames are unmeasurable because the fade dilutes the panel colours below the classifier,
and the first visible sliver at f54-55 is already about 260-330 half-scale px out):

| frame n | video time | offset (half px) | frame n | video time | offset (half px) |
|---|---|---|---|---|---|
| 58 | 52.933 | 221 | 72 | 53.400 | 51 |
| 59 | 52.967 | 186 | 75 | 53.500 | 37 |
| 61 | 53.033 | 155 | 80 | 53.667 | 22 |
| 64 | 53.133 | 112 | 85 | 53.833 | 12 |
| 66 | 53.200 | 88 | 90 | 54.000 | 8 |
| 68 | 53.267 | 73 | 95 | 54.200 | 4 |
| 70 | 53.333 | 58 | 109 | 54.700 | 1 |

A log fit over frames 64-95 (fade complete there, classifier stable) is an almost perfect
exponential: **tau = 328 ms, offset at the fade-in's first frame = 456 half-scale px (912 design
px), rmse 1.0 half-scale px**. At the fade-in's first frame f50 no panel is on screen at all
(checked visually), which needs an offset above about 445 half-scale px — consistent.

The other two arrivals fit the same shape (reliable points only):

| segment | tau | offset at fade-in start | rmse | notes |
|---|---|---|---|---|
| A menu -> select | 328 ms | 912 design px | 1.0 half px | table above |
| C fail -> select | 299 ms | 932 design px | 2.9 half px | dx: 103 half at 345.033, 62 at 345.200, 34 at 345.400, 18 at 345.600, 6 at 345.900 (fade-in start about 344.600) |
| D replay -> select | 291 ms | 876 design px | 2.5 half px | dx: 104 half at 74.100, 56 at 74.300, 29 at 74.500, 16 at 74.700, 5 at 75.000 (fade-in start 73.700) |

Halving time tau*ln2 is 202-227 ms in all three. **Adopted: start offset 900 design px,
tau 300 ms** — inside every fit. The offset at the 400 ms fade-in mark is then
900*e^(-400/300) = 237 design px (measured 208-238 across the three). The tail is long and
real: offsets of 2-4 design px are still measurable at about 1.7 s after the fade-in starts;
our slide snaps to 0 below 1 px (about 2.0 s).

The departure slide (segment B above) uses the same distance in our client: measured panels are
gone once the offset passes about 870 design px (thumbnail left edge off the right edge), and
the arrival start offset (876-932) is exactly that scale. Ours: ease-out quadratic to 900 design
px over the measured 230 ms.

## What the client does with these numbers

- `crates/osu-app/src/app/stable_transition.rs`: `FADE_OUT_MS` 200, `BLACK_HOLD_MS` 230,
  `FADE_IN_MS` 400, linear `black_alpha_at`; unit tests pin the curve, the draw switch at
  430 ms, and the arriving-select start.
- `crates/osu-menu/src/geo.rs`: `WIPE_PX` 900, `WIPE_TAU_MS` 300, `WIPE_OUT_MS` 230;
  `wipe_in_offset` (exponential), `wipe_out_offset` (ease-out quad); unit tests pin both.
- `crates/osu-menu/src/menu.rs` + `draw.rs`: one common offset added to every row's x (and to
  the hit tests), driven by `begin_wipe_in` / `begin_wipe_out` clocks advanced by `dt`.
- `crates/osu-app/src/menu_screen.rs` (+ `stable_impl.rs`): the fade runs only under
  Presentation=Stable (fast mode skips it, as it skips lazer's fades); on a play pick the
  panels wipe out during the loader's first 230 ms instead of showing the loader screen (the
  loader screen remains for a load that outlasts the wipe — stable's slow-load look is still
  unmeasured, the existing `shortcut:` in `stable_main.rs`).

Not measured here: select -> main menu (LEAD, same fade assumed), what stable draws while a map
is genuinely still loading (no such moment in the recordings), and whether the wipe-in also
runs when returning from the results screen (the play -> select instance D goes replay ->
select; results -> select in stable was not isolated — our client wipes in on every stable
arrival at song select).
