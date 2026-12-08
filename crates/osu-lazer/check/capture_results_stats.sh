#!/bin/bash
# Captures lazer's results screen (`ui-tree results --hit-events`: the made-up score's synthetic hit events over catmull.osu) into
# reference/golden/results-stats: the statistics panel (rows "Results: statistics panel" and "hit error distribution graph"). The panel
# opens when Enter is pressed at 1500 ms (script.json); the snapshots follow its fade-in and the graph's bars growing.
# Run from the repo root:  bash crates/osu-lazer/check/capture_results_stats.sh [<out dir>] [<dotnet root>]
# Two fresh runs must be equal (apart from wall_ms): python -I crates/osu-lazer/check/same_dump.py A/catmull.json B/catmull.json
O="${1:-reference/golden/results-stats}"
export DOTNET_ROOT="${2:-C:/Users/nevi/Documents/osu-rs/.tools/dotnet}"
X=${ORACLE:-V:/cargo-target/osu-rs-w1-oracle/lazer-oracle.exe}
mkdir -p "$O"
echo '{"events":[{"t":1500,"type":"key","key":"Enter"}]}' > "$O/script.json"
P=$(cd "$O" && pwd -W)
"$X" ui-tree results --step-ms 4 --map "$(pwd -W)/reference/maps/catmull.osu" --size 1920x1080 --hit-events --script "$P/script.json" \
  --times 1900,2000,2400,5000 -o "$P/catmull.json" 2>&1 | tail -2
echo done
