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
  tooltip text is drawn since 2026-12-11 (Play's wording and place measured, see the row-swap section
  below; the other bars' lines were not captured and are plain wordings marked `shortcut:` in code).
- **Click flash: none found.** On the Play click (about t=52.2, segment b) and the Solo click (about
  t=52.28) the bar mean is flat until the fade begins; there is no white flash frame. LEAD beyond these two
  clicks (a 1-frame flash at 30 fps could hide between samples).
- **Play is not song select.** Clicking Play swaps the bars to a submenu — Solo / Multi / Back (seen fully
  out at t=52.3) — and Solo then starts the fade to song select. PROVEN-from-frames. Implemented since
  2026-12-11 (see the row-swap section below): Play swaps rows, Solo selects, Back/Esc swaps back, and
  Multi is drawn greyed and inert (multiplayer stays OUT of scope).
- Note: the recording's menu has four bars (Play, Edit, Options, Exit; no Multiplayer while a guest). Our
  three stacked bars intentionally omit Edit; their tops are unchanged by this work.

## Play row swap, submenu geometry and tooltips (measured 2026-12-11)

Frames from `stable-walkthrough.mp4` extracted with ffmpeg (after `-i`, so the seek is accurate) to
`/tmp/stable-menu-frames2` at 30 fps (960x540 crops) and full size where noted; nothing is committed.
Event times below are video times; the stream is treated as 30 fps (+/-1 frame = +/-33 ms) as above.

**The one Play click in the recording is at about t=50.8, not 52.2** (the earlier estimate came from a
seek before `-i`). Frames f_085 (t=50.800) still show the first row unchanged; f_086 (50.833) is the first
frame with both rows; the new row's Solo-only strip (y 192-202 at half scale, between Play's bottom and
Edit's top) reaches its settled colour by f_088 (50.900), while the old row's Play-only strip
(y 135-160) ghosts until f_090 (50.967) and is background by f_091 (51.000). So the swap spans about
five frames — **about 170 ms in total, a cross-fade (both rows at their final places from the first
fade frame; no measurable slide: the Solo band's right edge moves 745 -> 759 px at half scale over the
fade, which is the bars' arc shape at the two rows' different heights, and the labels sit at their
final x throughout)**. The fade-in finishes sooner than the fade-out (new row full in about 3 frames,
old label gone in about 5). Applied as a symmetric ease-out-quadratic cross-fade over a measured
`ROW_SWAP_MS` of 170 ms — the cookie slide's easing shape, but **not** its 430 ms length: the frames
show the swap is far quicker than the cookie opening. (The return swap, Back/Esc -> first row, is
never clicked in the recording — the player goes Solo -> song select at t=52.27 — so it is applied
symmetrically: LEAD.)

**Submenu geometry.** Purple runs at x=1400 on a settled full-size frame (t=51.2) start at
y=335/481/626, i.e. bar tops **336/482/628** in the 1920x1080 design (the 146 px pitch, 118 px tall
bars, half a pitch below Play's 262): the three bars are centred on the menu (block centre 541),
where our first row (262/408/554, no Edit slot) is not. Label ink starts at x=1116..1119 for
Solo/Multi/Back, the same left edge as the first row's labels (1115 with our `BUTTON_X` 990 + 125
offset, already correct). Right edges at the bars' mid-heights: Solo 1513, Multi 1541, Back 1513 —
the same arc as the first row's bars, left in place. Applied: `SUB_BUTTON_TOPS` 336/482/628, the
same 300 px slide-out-from-behind-the-cookie offset as the first row while the cookie itself slides.
Note the recording's player is a Guest, and stable still draws Multi as a normal purple bar there;
ours greys it (multiplayer is out of scope) instead of omitting it, so the row keeps stable's shape.

**Tooltips.** A full-video 1 fps scan for a pink bar finds exactly one hovered bar in the whole
recording: Play, hovered through about t=28-34 (cursor on its label). No other bar — Options, Exit,
Edit, Solo, Multi or Back — is ever hovered in any frame, so only Play's wording is visible:

- Play: **"Enjoy some beat-clicking action!"** (PROVEN-from-frames, t=29.0 full-size frame).
- All other bars: wording **not seen in any capture**; ours are written plainly in code and marked
  `// shortcut: wording not seen in captures, check against stable` (Options "Change the settings",
  Exit "Quit osu!", Solo "Play a beatmap on your own", Multi "Playing with others is not available",
  Back "Back to the main menu").

Tooltip place and size, measured on that t=29.0 frame (1920x1080): the tooltip ink spans
x=1157..1459, y=348..375 inside the hovered bar (top 262, bottom 380, centre 321). The unhovered
Play label's ink starts at x=1115 with its cap top at y=288; hovered, the label's ink starts at
x=1156 with cap top y=276 — the label shifts **+41 px right and -12 px up** to make room, and the
tooltip's left edge aligns with the shifted label's. The tooltip's capitals' middle sits about
**42 px below the bar's centre**; its ink is about 28 px tall (ascenders to descenders) for
32 characters. Applied: on hover the label shifts by (+41, -12) design px, the tooltip is drawn at
the shifted label's x, 42 px below the bar centre, at 26 px (design), `W::Light`. The hovered bar's
pink sampled (195,77,129) at (1300,300) in this compressed frame (the earlier half-scale sample was
about (240,110,160)); the existing pink gradient stops are unchanged.

**Esc/Enter.** No Esc or Enter on the menu is captured (the recording's menu navigation at the Play
click has the cursor resting on the cookie, so even its input is unseen). Applied from the task:
Esc on the Solo row goes back to the first row (like Back), Esc on the first row does nothing, Enter
acts as Play then as Solo once the bars are out. LEAD for all three.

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

2026-12-11: `crates/osu-app/src/stable_main.rs` gains the second row — `MenuRow`/`SubButton` (Solo,
greyed Multi, Back at the measured 336/482/628 tops), a 170 ms ease-out row cross-fade in `Layout`
(`row`/`row_blend`, `ROW_SWAP_MS`), row-aware `hit_bar`, hover tooltips (`MainButton::tooltip`,
`SubButton::tooltip`; Play's wording and the (+41,-12)/+42 px hover layout measured above, the rest
`shortcut:` plain wordings), and `StableMain::open_play_row`/`back_to_main_row`/`press_escape`.
`crates/osu-app/src/menu_screen/stable_impl.rs`: Play swaps rows, Solo selects (resetting to the first
row for the return), Back/Esc swap back, Enter works as Play then Solo, greyed Multi does nothing.
Unit tests in `stable_main.rs` and `menu_screen/tests.rs` (`stable_main_menu_buttons_and_esc`) cover
the swap timing, the mid-swap reversal, the settled-row hits, the submenu geometry and every bar's
tooltip line.
