#!/bin/bash
# Captures lazer's Player (autoplay) with pixels for the HUD check, into reference/golden/ui/hud: Argon and Triangles skins on linear.osu,
# the Argon skin on spinner_heavy.osu around its break (81.6 s - 97.0 s), at 1920x1080 and 1280x720.
# Run from the repo root:  bash crates/osu-lazer/check/capture_hud.sh [<dotnet root>]
# Then:  python -I crates/osu-lazer/check/hud_subset.py <golden json> <out json>   (prunes to HUDOverlay / BreakOverlay / SkipOverlay)
export DOTNET_ROOT="${1:-C:/Users/nevi/Documents/osu-rs/.tools/dotnet}"
O=reference/golden/ui/hud
X=${ORACLE:-tools/lazer-oracle/bin/lazer-oracle.exe}
M=reference/maps
mkdir -p $O
run() { name=$1; shift; [ -f "$O/$name.json" ] || { "$X" ui-tree player --only-present --pixels "$@" -o "$O/$name.json" 2>&1 | tail -2; }; }
LIN=1000,2000,6300,6500,6700,9000,15000,30000
BRK=2000,81000,82200,83000,90000,96500,97100,97800
for s in "1080 1920x1080" "720 1280x720"; do
  set -- $s
  run linear-argon-$1      --map $M/linear.osu --skin argon --times $LIN --size $2
  run linear-triangles-$1  --map $M/linear.osu --skin triangles --times $LIN --size $2
  run linear-classic-$1    --map $M/linear.osu --skin classic --times $LIN --size $2
  run spinner-argon-$1    --map $M/spinner_heavy.osu --skin argon --times $BRK --size $2
done
echo done
