#!/bin/bash
# Captures lazer's Player (autoplay, 4 ms steps) with the file skin "classic" (lazer's DefaultLegacySkin) into
# reference/golden/ui/legacy-playfield: the same maps and snapshot times as argon-playfield / triangles-playfield.
# Run from the repo root:  bash crates/osu-lazer/check/capture_legacy_playfield.sh [<out dir>] [<dotnet root>] [--pixels]
# Two fresh runs must be equal (apart from wall_ms): pass another <out dir> for the second run and compare each pair with
# python -I crates/osu-lazer/check/same_dump.py A.json B.json
O="${1:-reference/golden/ui/legacy-playfield}"
export DOTNET_ROOT="${2:-C:/Users/nevi/Documents/osu-rs/.tools/dotnet}"
PIX="${3:-}"
X=${ORACLE:-tools/lazer-oracle/bin/lazer-oracle.exe}
M=reference/maps
mkdir -p "$O"
run() { name=$1; shift; "$X" ui-tree player --only-present --step-ms 4 --skin classic --size 1920x1080 $PIX "$@" -o "$O/$name.json" 2>&1 | tail -2; }
run linear   --map $M/linear.osu          --times 5856,6156,6272,6356,6556,6676,6816,6956
run repeat   --map $M/repeat_sliders.osu  --times 2324,2632,2784,3008,3124,3384,3624,3924
run spinner  --map $M/spinner_heavy.osu   --times 5156,5356,5756,6256,44156,44256,44800,45556
# slider ticks (catmull.osu: the slider at 6275 has a tick at about 6575), gameplay time + 256
run ticks    --map $M/catmull.osu         --times 6156,6556,6756,6856,6956,7156
echo done
