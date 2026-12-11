# Stable menu and loader timings, measured from the walkthrough recording

Source: `.assets/stable-ref/stable-walkthrough.mp4` (1920x1080, 7 min, default skin, the owner's install).
Frames extracted to `/tmp/menu-frames` (survey at 1 fps, measurement segments at native rate scaled to
960x540). No frames are committed.

**Frame rate.** Container says 24.89 fps average / 30 tbr; per-frame PTS in the segments measured here step
at 1/30 s with occasional dropped frames (e.g. PTS 16.100 -> 16.167). All timings below treat the stream as
30 fps and are quoted to about +/-1 frame (+/-33 ms). Times are video times in seconds.

**Event map (1 fps survey).** Main menu closed 0-18, open 19-24, closed 25-27, open 28-33, closed 34-48,
open 49-51; black at 52; song select from 53; play start at about 105.7. The menu's top line reads
"osu! has been running for 02:11" near t=0, so the recording starts long after launch: **no startup is
captured**, and every later open/close is a click on the cookie (cursor seen on the cookie at the clicks).

## Main menu open and close slides

Cookie centre measured on a scanline 85 px (half scale) above centre, clear of the "osu!" text:
closed centre x=480, open x=345 (960 scale), travel 135 px = 270 design px. Both centres match the
already-measured `COOKIE_CLOSED_X`/`COOKIE_OPEN_X` in `crates/osu-app/src/stable_main.rs`.

| Event | Video time | Duration | Shape |
|---|---|---|---|
| Click-open #1 | first moved frame 18.567, settled 18.967-19.000 | about 430 ms | ease-out: centre 480 -> 452 (1st frame) -> 414 -> 381 -> 363 -> 348 -> 345 |
| Click-open #2 | moving by 27.967, settled 28.233 | about 430 ms (start blurred by the cursor over the cookie, 27.80-27.93) | same |
| Click-close #1 | first moved frame 24.567, settled about 26.37 | about 1830 ms | ease-out: about a third travelled by 330 ms, decelerating tail to 480 |
| Click-close #2 | first moved frame 33.967, settled about 35.8 | about 1830 ms | same |

PROVEN-from-frames: open about 430 ms, close about 1830 ms, both ease-out (about 75-80 % of travel by the
halfway frame on open; close about 33 % at 330 ms). The asymmetry is real in both pairs: stable opens fast
and shuts slowly. Applied: `INTRO_SLIDE_MS` 700 -> 430, new `CLOSE_SLIDE_MS` 1830, easing smoothstep ->
ease-out-quadratic; clicking the cookie now toggles (`toggle_cookie`) instead of only opening.

**Startup hold: LEAD (unmeasured).** No launch in the recording, so the 1500 ms hold stays a `shortcut:` in
code. It is also unobservable whether the auto-open on a fresh launch uses the same 430 ms (assumed).

**Bars during the slide.** The bars' right edge reaches its rest position (x=769 at half scale) at the same
moment the cookie settles (18.9 on open #1; 28.23 on open #2). During the slide the right edge lags its rest
position by at most about 200 design px mid-travel, so the bars mostly appear by the cookie uncovering them,
not by travelling far: applied bar offset `(1-open)*520` -> `*300` design px. LEAD (two edge samples, other
edges hidden behind the cookie).

**Background dim.** A static background patch (top-left, same skin picture, open vs shut within seconds)
keeps about 66 % brightness with the bars open: dim alpha about 0.34. Applied `0.45` -> `0.35` (times open).
PROVEN-from-frames (single patch; second patch contaminated by the slideshow crossfade, which changes the
menu picture about every 30 s independently of open/shut).

## Cookie beat pulse

Pink-disc chord width (two scanlines, above and below the text, agreeing exactly) over the open segment
19.0-24.5: a sawtooth of period 10 frames = 333 ms. Radius rises steadily from rest (about 178.5 px at half
scale) to about 182.9 px over the whole period, then snaps back in one frame. Autocorrelation peaks at lags
10, 20, 30 frames (0.76, 0.76, 0.70). Amplitude: +2.5 % of radius over rest.

PROVEN-from-frames for this segment: period = the menu track's beat (333 ms here; the track's identity/BPM
is not in the recording), amplitude +2.5 %, shape linear rise then snap-back — the reverse of our old
exponential decay from the beat. Applied: `pulse_scale` = `1 + 0.025 * since_beat/beat` (clamped). Whether
the snap or the peak marks stable's beat is indistinguishable from frames; the rise-then-snap shape is
applied as measured.

## Buttons: hover and click

- **Hover (PROVEN-from-frames):** a hovered bar (Play seen hovered at t=24-ish in the survey and at
  28.2 native) turns bright pink (sampled about (240,110,160) against the purple (110,90,175) at rest) and
  shows a tooltip line under its label ("Enjoy some beat-clicking action!"). Its height is unchanged
  (54 px at half scale against 55 px for the unhovered bars) and its label keeps its size. Applied: hover
  draws the pink gradient, no growth, no label boost; the old 1.05x1.08 hover growth is removed. The
  tooltip text is still not drawn (existing shortcut; the other bars' tooltip lines were not captured).
- **Click flash: none found.** On the Play click (about t=52.2, segment b) and the Solo click (about
  t=52.28) the bar mean is flat until the fade begins; there is no white flash frame. LEAD beyond these two
  clicks (a 1-frame flash at 30 fps could hide between samples).
- **Play is not song select.** Clicking Play swaps the bars to a submenu — Solo / Multi / Back (seen fully
  out at t=52.3) — and Solo then starts the fade to song select. PROVEN-from-frames. Our client goes
  Play -> song select directly; the submenu belongs to the screen flow (`menu_screen.rs`, not this
  worker's files) and is proposed in the report, not implemented here. Multiplayer stays OUT of scope; a
  Solo/Back submenu would fit.
- Note: the recording's menu has four bars (Play, Edit, Options, Exit; no Multiplayer while a guest). Our
  three stacked bars intentionally omit Edit; their tops are unchanged by this work.

## Menu -> song select transition

From the Solo click at about t=52.28 (segment b, native frames): fade to black over about 200 ms
(whole-frame mean 87 -> 0 between 52.267 and 52.467), black for about 230 ms (52.467-52.70; this includes
the select screen appearing, difficulty calculation still running), fade in from about t=52.70 reaching the
song-select mean by about t=53.1, with the set panels still sliding in from the right after that.
PROVEN-from-frames (one instance). Implemented where? Not in this worker's files: the fade belongs to the
screen flow (`enter_select` in `menu_screen.rs`); proposed in the report with these numbers.

## Song select -> play: there is no loader (when the map is ready)

One clean play start is captured (segment L1, native frames from t=102): the user clicks the Wave Island
Easy difficulty at about t=105.74. First moved frame 105.767. The set panels slide off to the right
(right-side panel fraction 0.50 -> 0.09 between 105.767 and 106.000, about 230 ms) while a star sparkle
trail wipes across and the selected map's background zooms from the preview to fullscreen; the first hit
object's approach circle is already visible by about t=105.9-106.1 and the gameplay background then dims
from bright to the play dim over about 2 s (whole-frame mean about 90 at 105.8 falling to about 37 by
108.0 — that ramp is the gameplay intro dim, owned by `break_dim.rs`, noted here only).

**No loading screen appears in any frame between the click and gameplay**: no black, no ring, no text.
PROVEN-from-frames for a ready/cached map. Consequences applied here: `LOADER_MIN_MS` 600 -> 230 (the
measured wipe length). A screen fade-in for the loader was tried and removed: the loader render test draws
the first frame fully shown, and stable's fades belong to the screen flow (see the menu-to-select proposal). The loader's drawn look (dimmed picture, turning ring, map name) remains a `shortcut:` from
memory: what stable shows while a map is genuinely still loading (uncached, storyboard) is
**LEAD — unmeasured**, no such moment occurs in either recording segment examined.

## Song select motion (proposal material for osu-menu)

- Arrival: panels slide in from the right behind the about-400 ms fade-in (seen at t=52.9-53.3).
- Departure: panels slide off right in about 230 ms (above).
- Panel expand on select and scroll easing: seen only in finished states in the segments captured here
  (the selected set stands expanded, e.g. Wave Island at t=105.7); the expand/scroll animations themselves
  were not isolated before this worker's time ran out. LEAD. Proposal: capture one selection change and one
  scroll at native rate and measure the panel-height and scroll-offset curves before changing osu-menu.

## What changed in code

`crates/osu-app/src/stable_main.rs`: open 430 ms / close 1830 ms ease-out slides with a click-toggle
(`toggle_cookie`), bar slide offset 300 design px, background dim 0.35, pulse linear +2.5 % per beat,
hover pink without growth, loader minimum 230 ms; unit tests updated/added.
`crates/osu-app/src/menu_screen/stable_impl.rs`: cookie click toggles instead of only opening.
Startup hold remains 1500 ms as a labelled shortcut (no launch captured).
