#!/bin/bash
# Captures lazer's failing live play (`ui-tree fail`: a TestPlayer with no input on linear.osu, Argon skin, 4 ms steps)
# tree only (no pixels), into reference/golden/fail-drop: snapshots at host 7000..16000 ms. The track slows with the
# fail (gameplay time stalls at 8589 ms), so the snapshots' recorded gameplay_time is what a compare must use: the
# hit objects' drop/shrink and the container fade run on the gameplay clock from the fail time (7352 ms), which the
# container alpha gives at every mid-fade snapshot.
# Run from the repo root:  bash crates/osu-lazer/check/capture_fail_drop.sh [<dotnet root>] [<out dir>]
# ORACLE=<path> picks the oracle binary (it needs an absolute --map path).
export DOTNET_ROOT="${1:-C:/Users/nevi/Documents/osu-rs/.tools/dotnet}"
O="${2:-reference/golden/fail-drop}"
mkdir -p "$O"
timeout 300 "${ORACLE:-tools/lazer-oracle/bin/lazer-oracle.exe}" ui-tree fail --only-present \
  --map "$(pwd -W)/reference/maps/linear.osu" --skin argon --size 1920x1080 --step-ms 4 \
  --times 7000,7600,7800,8000,8500,9000,10000,12000,16000 -o "$O/fail-drop.json" 2>&1 | tail -2
echo done
