#!/bin/bash
# Captures the scripted-input event fixtures (trace + tree + PNG per snapshot) into one folder.
# usage: tools/ui-compare/capture-events.sh <out dir> [oracle exe]
# Run it twice into two folders and compare each pair with `ui_compare.py trace` to prove repeatability.
# Needs DOTNET_ROOT (the project-local .NET 10) for a built oracle exe, as capture-all.sh does.
set -u
O="${1:?out dir}"
X="${2:-${ORACLE_EXE:-V:/cargo-target/ui-shot-bin/lazer-oracle.exe}}"
M="${ORACLE_MAPS:-reference/maps}"
S="$(dirname "$0")/../lazer-oracle/scripts"
export DOTNET_ROOT="${DOTNET_ROOT:-C:/Users/nevi/Documents/osu-rs/.tools/dotnet}"
mkdir -p "$O"
ARGS="${ORACLE_EXTRA:---pixels}"
fail=0
run() { name=$1; shift; "$X" ui-tree "$@" --script "$S/$name.json" $ARGS -o "$O/$name.json" || { echo "FAIL $name"; fail=1; }; }
run pause-events      pause-menu --map "$M/linear.osu" --times 0,400,800,1000,1400,2000,2600,3600
run main-menu-events  main-menu --times 0,1200,2700,3600,3950,4400
run main-menu-quit    main-menu --times 0,1100,1300,2000
# five sets / eight difficulties in the carousel (a set with several difficulties is "a.osu+b.osu")
run song-select-events song-select --map "$M/linear.osu" --times 0,1600,2700,4000,5300,6500,7100 \
  --import-maps "$M/catmull.osu+$M/multi_bpm.osu+$M/stacks.osu,$M/perfect_curve.osu,$M/repeat_sliders.osu+$M/long_hard.osu,$M/snd_vol.osu"
# drag the carousel: left mouse (content, flick, no click), right mouse (absolute scroll); the times are frame times (multiples of 4 ms)
run song-select-drag song-select --map "$M/linear.osu" --times 0,900,1448,1648,2700,3948,4800,6100,6300,6600,8000,8452,8696,9000,9600   --import-maps "$M/catmull.osu+$M/multi_bpm.osu+$M/stacks.osu,$M/perfect_curve.osu,$M/repeat_sliders.osu+$M/long_hard.osu,$M/snd_vol.osu"
# the collection dropdown opened over 14 rows (12 made-up collections): wheel, typed search, Down/Up, PageDown, Home, End, Escape, Enter. The golden
# keeps the dropdown's rows and the sets the carousel shows; the loading layer after a filter finishes in wall time, so the rest of a dump differs between runs
run song-select-dropdown song-select --map "$M/linear.osu" --times 1600,2400,3200,3800,4800,5300,5900,6400,6800,7300,7900,8500,9200,10000,10800,11800,13000,13800,14600,15400,16200 --collections 12 --import-maps "$M/catmull.osu+$M/multi_bpm.osu+$M/stacks.osu,$M/perfect_curve.osu,$M/repeat_sliders.osu+$M/long_hard.osu,$M/snd_vol.osu"
# the list sorted by difficulty (PanelBeatmapStandalone): sort picked by typing, a click, the selected panel's spread hovered, keys, wheel; the times are 2200 ms after each sleep and 700 to 1300 ms after the input
run song-select-sort-difficulty song-select --map "$M/linear.osu" --times 1000,4300,6200,8000,9500,11300,13000 --import-maps "$M/catmull.osu+$M/multi_bpm.osu+$M/stacks.osu,$M/perfect_curve.osu,$M/repeat_sliders.osu+$M/long_hard.osu,$M/snd_vol.osu"
exit $fail
