#!/bin/bash
# Captures lazer's Player (target fail: a live play with no input, Argon skin, 4 ms steps) while the scripts press Escape
# (tools/lazer-oracle/scripts/esc-pause.json, esc-fail.json) into reference/golden/ui/events/esc-pause.json and esc-fail.json: the snapshots'
# gameplay_time shows the clock stopping and running again, and the trace the overlays' show and hide and the screen exit.
# Run from the repo root:  bash crates/osu-lazer/check/capture_esc.sh [<out dir>] [<dotnet root>]
# Two fresh runs must be equal apart from wall_ms: python -I crates/osu-lazer/check/same_dump.py A B
O="${1:-reference/golden/ui/events}"
export DOTNET_ROOT="${2:-C:/Users/nevi/Documents/osu-rs/.tools/dotnet}"
X=${ORACLE:-tools/lazer-oracle/bin/lazer-oracle.exe}
M="$(pwd -W)/reference/maps/linear.osu"
mkdir -p "$O"
"$X" ui-tree fail --only-present --max-depth 3 --map "$M" --skin argon --step-ms 4 --script tools/lazer-oracle/scripts/esc-pause.json \
  --times 900,1100,1500,1700,2100,2300,2700,2900,3100 --size 1920x1080 -o "$O/esc-pause.json" 2>&1 | tail -2
"$X" ui-tree fail --only-present --max-depth 3 --map "$M" --skin argon --step-ms 4 --script tools/lazer-oracle/scripts/esc-fail.json \
  --times 7000,7900,8100,9000,10000,10300,11900,12100,13000 --size 1920x1080 -o "$O/esc-fail.json" 2>&1 | tail -2
echo done
