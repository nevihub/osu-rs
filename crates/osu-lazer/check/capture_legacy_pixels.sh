#!/bin/bash
# Captures lazer's Player (autoplay, 4 ms steps, file skin "classic" = DefaultLegacySkin) WITH PIXELS, playfield only (no HUD, no
# background), into reference/golden/ui/legacy-pixels-a (and -b for the identity check): slider bodies, balls, follow circles, repeat
# arrows, spinners and kiai-flashing circles over black. The oracle window is hidden.
# Run from the repo root:  bash crates/osu-lazer/check/capture_legacy_pixels.sh <a|b> [<dotnet root>]
# Then:  python -I tools/ui-compare/ui_compare.py dirs reference/golden/ui/legacy-pixels-a reference/golden/ui/legacy-pixels-b
export DOTNET_ROOT="${2:-C:/Users/nevi/Documents/osu-rs/.tools/dotnet}"
X=${ORACLE:-tools/lazer-oracle/bin/lazer-oracle.exe}
M=reference/maps
O=reference/golden/ui/legacy-pixels-${1:-a}
mkdir -p "$O"
run() { name=$1; shift; "$X" ui-tree player --only-present --step-ms 4 --skin classic --size 1920x1080 --pixels --playfield-only "$@" -o "$O/$name.json" 2>&1 | tail -2; }
run linear   --map $M/linear.osu         --times 5856,6156,6272,6356,6556,6676,6816,6956
run repeat   --map $M/repeat_sliders.osu --times 2324,2632,2784,3008,3124,3384,3624,3924
run spinner  --map $M/spinner_heavy.osu  --times 43900,44156,44256,44800,45556
run ticks    --map $M/catmull.osu        --times 6156,6556,6756,6856,6956,7156
# kiai (linear.osu: kiai from 58516, beat length 394.7): gameplay 58300 (before it), 58560, 58640, 58900, 59000 (59016, 59300 and 59456 left out: the cursor trail and its stars are random); the
# flash starts on a beat and fades over beat length - 80 ms
run kiai     --setting StarFountains=off --map $M/linear.osu         --times 58556,58816,58896,59156,59256
echo done
